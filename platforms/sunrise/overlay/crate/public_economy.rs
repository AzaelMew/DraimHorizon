//! Public vanilla-sidebar suppression; custom cards retain their independent renderer.
use crate::economy::Preferences;
use mod_api::ClientHost;
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock, mpsc},
    time::{Duration, Instant},
};

const ID: &str = "draimhorizon";
const SIDEBAR: &str = "minecraft:scoreboard_sidebar";
const SETTINGS_LIMIT: u64 = 8192;
const REFRESH: Duration = Duration::from_secs(2);

#[derive(Default)]
struct State {
    path: Option<PathBuf>,
    preferences: Preferences,
    checked: Option<Instant>,
    worker: Option<(PathBuf, mpsc::Receiver<Preferences>)>,
}

fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    f(&mut STATE.get_or_init(|| Mutex::new(State::default()))
        .lock().unwrap_or_else(|e| e.into_inner()))
}

fn read_preferences_from(reader: impl Read) -> Preferences {
    let mut raw = String::new();
    if reader.take(SETTINGS_LIMIT + 1).read_to_string(&mut raw).is_err()
        || raw.len() > SETTINGS_LIMIT as usize {
        return Preferences::default();
    }
    Preferences::decode(raw.trim()).unwrap_or_default()
}

fn read_preferences(path: &Path) -> Preferences {
    std::fs::File::open(path).map(read_preferences_from).unwrap_or_default()
}

impl State {
    fn observe(&mut self, path: PathBuf) {
        if self.path.as_ref() != Some(&path) {
            self.path = Some(path);
            self.preferences = Preferences::default();
            self.checked = None;
            // A previous instance's read may finish, but cannot update this instance.
            // Keep at most one worker alive even if the instance changes repeatedly.
        }
    }

    fn poll(&mut self) {
        let Some((path, receiver)) = &self.worker else { return; };
        match receiver.try_recv() {
            Ok(preferences) => {
                if self.path.as_ref() == Some(path) {
                    self.preferences = preferences;
                }
                self.worker = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => self.worker = None,
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Refresh from the same existing settings file, with disk reads on one bounded worker.
pub fn tick(host: &dyn ClientHost) {
    if !host.on(ID) { return; }
    let path = crate::data_storage::settings_data_dir(|| {
        host.instance_dir().join("sunrise-mods/.sunrise-mod-data").join(ID)
    }).join("economy");
    state(|s| {
        s.observe(path.clone());
        s.poll();
        if s.worker.is_some() || s.checked.is_some_and(|at| at.elapsed() < REFRESH) { return; }
        let (sender, receiver) = mpsc::sync_channel(1);
        let worker_path = path.clone();
        if std::thread::Builder::new().name("draimhorizon-economy-settings".into())
            .spawn(move || { let _ = sender.send(read_preferences(&worker_path)); }).is_ok() {
            s.worker = Some((path, receiver));
        }
        s.checked = Some(Instant::now());
    });
}

pub fn preferences() -> Preferences {
    state(|s| s.preferences.clone())
}

fn suppress(mod_on: bool, layer: &str, preferences: &Preferences) -> bool {
    layer == SIDEBAR && preferences.hide_sidebar(mod_on)
}

/// No file or network reads during drawing, and no cancellation of another HUD layer.
pub fn gui_layer(host: &dyn ClientHost, layer: &str) -> bool {
    if layer != SIDEBAR || !host.on(ID) { return false; }
    state(|s| suppress(true, layer, &s.preferences))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_keeps_unrelated_layers_and_disabled_owners() {
        let preferences = Preferences::default();
        assert!(suppress(true, SIDEBAR, &preferences));
        assert!(!suppress(false, SIDEBAR, &preferences));
        for layer in ["minecraft:chat", "minecraft:tab_list", "other:scoreboard_sidebar"] {
            assert!(!suppress(true, layer, &preferences));
        }
        for custom in [0, 1] {
            for enabled in [0, 1] {
                for hidden in [0, 1] {
                    let raw = format!(r#"{{"schema":1,"values":{{"custom_sidebar":{custom},"enabled":{enabled},"hide_sidebar":{hidden}}}}}"#);
                    let p = Preferences::decode(&raw).unwrap();
                    assert_eq!(suppress(true, SIDEBAR, &p), custom == 1 || (enabled == 1 && hidden == 1));
                }
            }
        }
    }

    #[test]
    fn a_delayed_settings_read_cannot_cross_instance_paths() {
        let mut state = State::default();
        state.observe(PathBuf::from("old/economy"));
        let (sender, receiver) = mpsc::sync_channel(1);
        state.worker = Some((PathBuf::from("old/economy"), receiver));
        state.observe(PathBuf::from("new/economy"));
        sender.send(Preferences::decode(r#"{"schema":1,"values":{"custom_sidebar":0}}"#).unwrap()).unwrap();
        state.poll();
        assert!(state.preferences.flag("custom_sidebar"));
        assert!(state.worker.is_none());
    }

    #[test]
    fn settings_reads_are_bounded_and_preserve_the_existing_decoder() {
        let valid = br#"{"schema":1,"values":{"custom_sidebar":0}}"#;
        assert!(!read_preferences_from(&valid[..]).flag("custom_sidebar"));
        let mut oversized = valid.to_vec();
        oversized.resize(16_384, b' ');
        let mut reader = std::io::Cursor::new(oversized);
        assert!(read_preferences_from(&mut reader).flag("custom_sidebar"));
        assert_eq!(reader.position(), SETTINGS_LIMIT + 1);
        assert!(read_preferences_from(&b"invalid json"[..]).flag("custom_sidebar"));
    }
}
