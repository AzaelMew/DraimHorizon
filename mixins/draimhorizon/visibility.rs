// Render-only selection; no entity metadata or active effects are modified.
pub fn enabled(mod_on: bool, experiments_accepted: bool, setting: Option<&str>) -> bool {
    mod_on && experiments_accepted && setting == Some("true")
}

pub fn reveal(shared_flag: bool, potion: bool, removed: bool, camera: bool) -> bool {
    (shared_flag || potion) && !removed && !camera
}

pub fn hides_own_body(invisible: bool, patting: bool, enabled: impl FnOnce() -> bool) -> bool {
    invisible && !(patting && enabled())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invisible_player_sees_its_own_pat_only_with_the_setting_on() {
        assert!(!hides_own_body(true, true, || true));
        assert!(hides_own_body(true, true, || false));
        assert!(hides_own_body(true, false, || true));
        assert!(!hides_own_body(false, true, || true));
        assert!(!hides_own_body(false, false, || false));
    }

    #[test]
    fn disabled_mod_and_missing_or_false_settings_never_reveal_entities() {
        for setting in [None, Some("false"), Some("invalid"), Some("true")] {
            assert!(!enabled(false, true, setting));
            assert!(!enabled(true, false, setting));
        }
        assert!(!enabled(true, true, None));
        assert!(!enabled(true, true, Some("false")));
        assert!(enabled(true, true, Some("true")));
    }

    #[test]
    fn reveal_handles_metadata_and_potions_without_duplicating_visible_bodies() {
        assert!(!reveal(false, false, false, false));
        assert!(reveal(true, false, false, false));
        assert!(reveal(false, true, false, false));
        assert!(reveal(true, true, false, false));
        for (flag, potion) in [(true, false), (false, true), (true, true)] {
            assert!(!reveal(flag, potion, true, false));
            assert!(!reveal(flag, potion, false, true));
        }
    }
}
