use std::{io::ErrorKind, path::PathBuf, sync::OnceLock};

const LEGACY_SETTINGS_ID: &str = "claim_borders";

/// Resolve this instance's data directory before loading settings or other files.
pub fn settings_data_dir(current: impl FnOnce() -> PathBuf) -> PathBuf {
    static DATA_DIR: OnceLock<PathBuf> = OnceLock::new();
    DATA_DIR
        .get_or_init(|| migrate_settings_data(current()))
        .clone()
}

fn migrate_settings_data(current: PathBuf) -> PathBuf {
    // When the new directory is present it owns subsequent writes. Keeping an
    // older directory separate also avoids resurrecting files deleted after upgrading.
    let legacy = current.with_file_name(LEGACY_SETTINGS_ID);
    if !matches!(std::fs::symlink_metadata(&current), Err(e) if e.kind() == ErrorKind::NotFound)
        || !legacy.is_dir()
    {
        return current;
    }
    // Both names share a parent. A same-filesystem rename keeps credentials'
    // permissions and moves the whole profile before any of its files are opened.
    if std::fs::rename(&legacy, &current).is_ok() || current.is_dir() {
        current
    } else {
        legacy
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_data_migration_moves_legacy_profiles_without_overwriting_new_ones() {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("dh-profile-{}-{nonce}", std::process::id()));
        let current = root.join("draimhorizon");
        let legacy = root.join(LEGACY_SETTINGS_ID);
        assert_eq!(migrate_settings_data(current.clone()), current);
        assert!(!root.exists(), "a fresh profile remains lazy");

        std::fs::create_dir_all(legacy.join("schematics")).unwrap();
        std::fs::write(legacy.join("pat_notify"), "false").unwrap();
        std::fs::write(legacy.join("schematics").join("example"), b"player data").unwrap();
        assert_eq!(migrate_settings_data(current.clone()), current);
        assert!(!legacy.exists());
        assert_eq!(std::fs::read(current.join("pat_notify")).unwrap(), b"false");
        assert_eq!(
            std::fs::read(current.join("schematics").join("example")).unwrap(),
            b"player data"
        );

        std::fs::create_dir(&legacy).unwrap();
        std::fs::write(legacy.join("pat_notify"), "true").unwrap();
        assert_eq!(migrate_settings_data(current.clone()), current);
        assert_eq!(std::fs::read(current.join("pat_notify")).unwrap(), b"false");
        assert_eq!(std::fs::read(legacy.join("pat_notify")).unwrap(), b"true");
        std::fs::remove_dir_all(root).unwrap();
    }
}
