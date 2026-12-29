// Server panel preferences and the scoreboard rows shown by the custom sidebar.
use crate::game::{
    Game, claim_borders as claims, claim_borders_client as client, claim_borders_economy as model,
};
use std::{
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};
#[derive(Default)]
struct State {
    scope: String,
    pref: model::Preferences,
    sidebar: Vec<(String, String)>,
    last_frame: u64,
}
fn state<T>(f: impl FnOnce(&mut State) -> T) -> T {
    static S: OnceLock<Mutex<State>> = OnceLock::new();
    f(&mut S
        .get_or_init(|| Mutex::new(State::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner()))
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub(super) fn read<T>(f: impl FnOnce(&model::Preferences, &[(String, String)]) -> T) -> T {
    state(|s| f(&s.pref, &s.sidebar))
}
pub(super) fn reset() {
    state(|s| *s = State::default());
}
/// The "Hide routine command replies" preference.
pub(super) fn quiet_enabled() -> bool {
    state(|s| s.pref.flag("quiet"))
}
pub(super) fn configure(game: &Game<'_>, key: &str, dir: i64) {
    let raw = state(|s| {
        s.pref.adjust(key, dir);
        s.pref.encode()
    });
    game.native_set_setting(claims::SETTINGS_ID, "economy", &raw);
}
pub(super) fn frame(game: &Game<'_>) {
    if !game.native_on(claims::ID) || !client::on_horizon(game) {
        reset();
        return;
    }
    let Some((scope, _)) = client::scope(game) else {
        return;
    };
    let now = now();
    if state(|s| s.scope != scope) {
        let pref = game
            .native_setting(claims::SETTINGS_ID, "economy")
            .and_then(|r| model::Preferences::decode(&r).ok())
            .unwrap_or_default();
        state(|s| {
            *s = State {
                scope,
                pref,
                ..State::default()
            }
        });
    }
    if state(|s| now.saturating_sub(s.last_frame) < 200) {
        return;
    }
    let sidebar = crate::game::scoreboard::claim_borders_economy_sidebar::read(game);
    state(|s| {
        s.last_frame = now;
        s.sidebar = sidebar;
    });
}
