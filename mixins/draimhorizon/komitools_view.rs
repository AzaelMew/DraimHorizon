use crate::game::{
    Game, claim_borders as claims, claim_borders_chest_peek_view as chests,
    claim_borders_crystal_aura_view as aura, claim_borders_komitools::*,
    claim_borders_typing_view as typing,
};
use claim_borders_relay_client::translation::Language;
use std::sync::Mutex;

static HELD: Mutex<Option<String>> = Mutex::new(None);
fn language() -> Language {
    crate::game::claim_borders_chat_view::current_language()
}
fn setting(game: &Game<'_>, key: &str) -> Option<String> {
    game.native_setting(claims::SETTINGS_ID, key)
}
fn save(game: &Game<'_>, key: &str, on: bool) {
    game.native_set_setting(claims::SETTINGS_ID, key, if on { "true" } else { "false" });
}
fn consent(game: &Game<'_>) -> bool {
    setting(game, "experiments_accepted").as_deref() == Some("true")
}
pub(crate) fn on(game: &Game<'_>, switch: Switch) -> bool {
    game.native_on(claims::ID)
        && switch.read(setting(game, switch.key()).as_deref())
        && (!switch.needs_consent() || consent(game))
}
pub(super) fn level(game: &Game<'_>, level: Level) -> u8 {
    level.read(setting(game, level.key()).as_deref())
}
pub(super) fn snapshot(game: &Game<'_>) -> Snapshot {
    Snapshot::read(
        |key| setting(game, key),
        Bind::ALL.map(|b| key_name(&game.native_mod_key(claims::ID, b.id(), Bind::UNBOUND))),
    )
}
pub(super) fn set(game: &mut Game<'_>, switch: Switch, on: bool) {
    save(game, switch.key(), on);
    match switch {
        Switch::Esp => chests::rescan(),
        Switch::Aura => aura::stop(),
        Switch::ShareTyping if !on => typing::stop(game),
        Switch::ShowTyping if !on => typing::hide(),
        _ => {}
    }
}
pub(super) fn step(game: &Game<'_>, which: Level, direction: i8) {
    let value = which.step(level(game, which), direction);
    game.native_set_setting(claims::SETTINGS_ID, which.key(), &value.to_string());
    if which == Level::EspRadius {
        chests::rescan();
    }
}
pub(super) fn bind(game: &mut Game<'_>, bind: Bind, key: Option<&str>) {
    game.native_set_mod_key(claims::ID, bind.id(), Some(key.unwrap_or(Bind::UNBOUND)));
}
pub(super) fn key(game: &mut Game<'_>, key: &str, pressed: bool) {
    if key == Bind::UNBOUND {
        return;
    }
    let first = {
        let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
        if pressed {
            held.replace(key.to_owned()).as_deref() != Some(key)
        } else {
            if held.as_deref() == Some(key) {
                *held = None;
            }
            false
        }
    };
    if !first || !game.native_playing() || !game.native_on(claims::ID) {
        return;
    }
    for bind in Bind::ALL {
        if game.native_mod_key(claims::ID, bind.id(), Bind::UNBOUND) != key {
            continue;
        }
        let switch = bind.switch();
        let name = bind.name();
        if switch.needs_consent() && !consent(game) {
            let text = match language() {
                Language::Russian => {
                    format!("[KomiTools] Сначала включите {name} в J → KomiTools.")
                }
                Language::English => {
                    format!("[KomiTools] First switch {name} on in J → KomiTools.")
                }
            };
            game.native_chat(&text);
            continue;
        }
        let turned_on = !on(game, switch);
        set(game, switch, turned_on);
        let state = match (turned_on, language()) {
            (true, Language::Russian) => "вкл.",
            (false, Language::Russian) => "выкл.",
            (true, Language::English) => "on",
            (false, Language::English) => "off",
        };
        game.native_chat(&format!("[KomiTools] {name}: {state}"));
    }
}
pub(super) fn reset() {
    aura::reset();
    chests::reset();
    typing::reset();
}
pub(super) fn tick(game: &mut Game<'_>) {
    if game.player.is_none() || game.remote.is_none() || !game.native_on(claims::ID) {
        return;
    }
    aura::tick(game);
    chests::tick(game);
    typing::tick(game);
}
