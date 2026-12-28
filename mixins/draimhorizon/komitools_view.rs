use crate::game::{
    Game, claim_borders as claims, claim_borders_chest_peek_view as chests,
    claim_borders_client as client, claim_borders_crystal_aura_view as aura,
    claim_borders_komitools::*, claim_borders_typing_view as typing,
};
use claim_borders_relay_client::translation::Language;
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
pub(crate) const INTERVAL: Duration = Duration::from_secs(60);
const DISMISS_FOR: Duration = Duration::from_secs(20);
const PENDING_FOR: Duration = Duration::from_secs(180);
const CLOSE_EVERY: u8 = 5;
const HEALTH_GRACE_TICKS: u32 = 60;

struct State {
    last_health: Option<f32>,
    logging_out: bool,
    activation_shown: bool,
    world_ticks: u32,
    pending: Option<Instant>,
    dismiss_until: Option<Instant>,
    cooldown: u8,
    held: Option<String>,
}
static STATE: Mutex<State> = Mutex::new(State {
    last_health: None,
    logging_out: false,
    activation_shown: false,
    world_ticks: 0,
    pending: None,
    dismiss_until: None,
    cooldown: 0,
    held: None,
});
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}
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
pub(super) fn trigger(game: &Game<'_>, trigger: Trigger) -> bool {
    setting(game, trigger.key()).as_deref() == Some("true")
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
        Switch::Reconnect if !on => cancelled(),
        Switch::Esp => chests::rescan(),
        Switch::Aura => aura::stop(),
        Switch::ShareTyping if !on => typing::stop(game),
        Switch::ShowTyping if !on => typing::hide(),
        _ => {}
    }
}
pub(super) fn set_trigger(game: &Game<'_>, trigger: Trigger, on: bool) {
    save(game, trigger.key(), on);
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
    let first = state(|s| {
        if pressed {
            s.held.replace(key.to_owned()).as_deref() != Some(key)
        } else {
            if s.held.as_deref() == Some(key) {
                s.held = None;
            }
            false
        }
    });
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
pub(crate) fn scheduled() {
    state(|s| s.pending = Some(Instant::now()));
}
pub(crate) fn cancelled() {
    state(|s| {
        s.pending = None;
        s.dismiss_until = None;
    });
}
pub(super) fn reset() {
    aura::reset();
    chests::reset();
    typing::reset();
}
pub(super) fn tick(game: &mut Game<'_>) {
    if game.player.is_none() || game.remote.is_none() {
        state(|s| {
            s.last_health = None;
            s.logging_out = false;
            s.activation_shown = false;
            s.world_ticks = 0;
        });
        return;
    }
    if !game.native_on(claims::ID) {
        return;
    }
    aura::tick(game);
    if auto_logout(game) {
        return;
    }
    dismiss_windows(game);
    chests::tick(game);
    typing::tick(game);
}
fn dismiss_windows(game: &mut Game<'_>) {
    let now = Instant::now();
    let on = on(game, Switch::Reconnect);
    let close = state(|s| {
        if let Some(at) = s.pending.take()
            && on
            && now.saturating_duration_since(at) < PENDING_FOR
        {
            s.dismiss_until = Some(now + DISMISS_FOR);
            s.cooldown = 0;
        }
        match s.dismiss_until {
            Some(until) if on && now < until => {
                let ready = s.cooldown == 0;
                s.cooldown = s.cooldown.saturating_sub(1);
                ready
            }
            _ => {
                s.dismiss_until = None;
                false
            }
        }
    });
    if !close {
        return;
    }
    let closed = if game.command_prompt.is_some() {
        game.answer_command_prompt(false);
        true
    } else if game.dialog_open() {
        let _ = game.dialog_key(winit::keyboard::KeyCode::Escape, None, None);
        true
    } else {
        game.close_screen()
    };
    if closed {
        state(|s| s.cooldown = CLOSE_EVERY);
    }
}
fn landing_y(game: &Game<'_>, [x, y, z]: [i32; 3]) -> Option<i32> {
    (y - 512..y).rev().find(|&below| {
        let name = &game.res.facts().get(game.world.block(x, below, z)).name;
        !crate::game::claim_borders_crystal_aura::air(name)
    })
}
fn others(game: &Game<'_>) -> Vec<Other> {
    let Some(remote) = game.remote.as_ref() else {
        return Vec::new();
    };
    let own = remote.player_entity(remote.profile());
    let friends: Vec<u32> = client::friend_ids()
        .into_iter()
        .filter_map(|(uuid, _)| remote.player_entity(uuid))
        .collect();
    game.mobs
        .iter()
        .filter(|m| !m.removed && &*m.kind.id == "minecraft:player")
        .filter(|m| Some(m.id) != own && !friends.contains(&m.id))
        .map(|m| Other {
            position: [m.position.x, m.position.y, m.position.z],
            motion: [
                m.position.x - m.previous.x,
                m.position.y - m.previous.y,
                m.position.z - m.previous.z,
            ],
            mace: m.extra.main_hand_id() == Some("minecraft:mace"),
            gliding: m.extra.fall_flying,
        })
        .collect()
}
fn log_out(game: &mut Game<'_>, why: &str) {
    let reconnecting = on(game, Switch::Reconnect);
    if reconnecting {
        set(game, Switch::Reconnect, false);
    }
    state(|s| s.logging_out = true);
    let reason = match (language(), reconnecting) {
        (Language::Russian, true) => {
            format!("Авто-выход KomiTools: {why} (авто-реконнект выключен)")
        }
        (Language::Russian, false) => format!("Авто-выход KomiTools: {why}"),
        (Language::English, true) => {
            format!("KomiTools auto logout: {why} (auto reconnect switched off)")
        }
        (Language::English, false) => format!("KomiTools auto logout: {why}"),
    };
    if game
        .disconnect(Some(horizon_client::text::Text::literal(reason)))
        .is_err()
    {
        state(|s| s.logging_out = false);
    }
}
fn fall_reason(game: &Game<'_>, me: [f64; 3], blocks: f64) -> Option<(String, String)> {
    let p = game.player.as_ref()?;
    let fall = Fall {
        distance: p.fall_distance,
        velocity: p.velocity.y,
        on_ground: p.ground.on_ground,
        gliding: p.fall_flying,
        elytra: game.armor[1]
            .as_ref()
            .is_some_and(|s| &*s.item == "minecraft:elytra"),
    };
    if !fall.too_far(blocks) {
        return None;
    }
    let block = me.map(|c| c.floor() as i32);
    let [x, y, z] = block;
    let dimension = game.dim.id();
    let water = landing_y(game, block).map(|ground| ground + 1);
    let why = match (language(), water) {
        (Language::Russian, Some(water)) => format!(
            "падение {:.0} бл. на {x} {y} {z} ({dimension}), вода нужна на {x} {water} {z}; координаты скопированы",
            fall.distance
        ),
        (Language::Russian, None) => format!(
            "падение {:.0} бл. на {x} {y} {z} ({dimension}); координаты скопированы",
            fall.distance
        ),
        (Language::English, Some(water)) => format!(
            "falling {:.0} blocks at {x} {y} {z} in {dimension}, water needed at {x} {water} {z}; coordinates copied",
            fall.distance
        ),
        (Language::English, None) => format!(
            "falling {:.0} blocks at {x} {y} {z} in {dimension}; coordinates copied",
            fall.distance
        ),
    };
    Some((why, format!("{x} {y} {z} {dimension}")))
}
fn player_reason(game: &Game<'_>, me: [f64; 3]) -> Option<String> {
    let radius = |t: Trigger| trigger(game, t).then(|| f64::from(level(game, Level::Trigger(t))));
    let (mace, elytra, stranger) = (
        radius(Trigger::Mace),
        radius(Trigger::Elytra),
        radius(Trigger::Stranger),
    );
    if mace.is_none() && elytra.is_none() && stranger.is_none() {
        return None;
    }
    let l = language();
    others(game).iter().find_map(|o| {
        if mace.is_some_and(|r| o.mace_threat(me, r)) {
            Some(l.text(
                "игрок с булавой падает сверху",
                "player with a mace falling from above",
            ))
        } else if elytra.is_some_and(|r| o.elytra_threat(me, r)) {
            Some(l.text(
                "игрок летит на вас на элитрах",
                "player on an elytra flying at you",
            ))
        } else if stranger.is_some_and(|r| o.near(me, r)) {
            Some(l.text("рядом чужой игрок", "player who is not a friend nearby"))
        } else {
            None
        }
        .map(str::to_owned)
    })
}
fn auto_logout(game: &mut Game<'_>) -> bool {
    let Some((health, position)) = game
        .player
        .as_ref()
        .map(|p| (p.health.health(), p.position))
    else {
        return false;
    };
    let shown = game.item_activation.active().is_some();
    let (previous, settled, popped, leaving) = state(|s| {
        s.world_ticks = s.world_ticks.saturating_add(1);
        (
            s.last_health.replace(health),
            s.world_ticks > HEALTH_GRACE_TICKS,
            !std::mem::replace(&mut s.activation_shown, shown) && shown,
            s.logging_out,
        )
    });
    if leaving {
        return true;
    }
    if game.creative || game.spectator() {
        return false;
    }
    let me = [position.x, position.y, position.z];
    let limit = |t: Trigger| f64::from(level(game, Level::Trigger(t)));
    let threat = aura::take_threat();
    let mut copied = None;
    let why = if popped && trigger(game, Trigger::Totem) {
        Some(
            language()
                .text("сработал тотем бессмертия", "totem of undying used")
                .to_owned(),
        )
    } else if trigger(game, Trigger::Fall)
        && let Some((why, coordinates)) = fall_reason(game, me, limit(Trigger::Fall))
    {
        copied = Some(coordinates);
        Some(why)
    } else if settled
        && trigger(game, Trigger::Health)
        && should_log_out(previous, health, limit(Trigger::Health) as f32)
    {
        Some(match language() {
            Language::Russian => format!("здоровье {health:.1} HP"),
            Language::English => format!("health {health:.1} HP"),
        })
    } else {
        player_reason(game, me).or(threat.filter(|_| trigger(game, Trigger::Explosive)))
    };
    let Some(why) = why else {
        return false;
    };
    if let Some(text) = copied {
        use horizon_client::clipboard::Clipboard as _;
        game.clipboard.set(&text);
    }
    log_out(game, &why);
    true
}
