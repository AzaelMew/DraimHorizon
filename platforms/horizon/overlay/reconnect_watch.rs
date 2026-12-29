use crate::game::{
    Game, claim_borders as claims, claim_borders_komitools::Switch,
    claim_borders_komitools_view as komi, claim_borders_reconnect as policy,
};
use horizon_client::{
    last_server::{DisconnectKind, LastDisconnect},
    multiplayer::Screen,
    reconnect::{self, Tracker},
    title::Mode,
};
use std::{sync::Mutex, time::Instant};

struct State {
    tracker: Option<Tracker>,
    name: String,
    lan: bool,
    joined: Option<Instant>,
    handled: bool,
}
static STATE: Mutex<State> = Mutex::new(State {
    tracker: None,
    name: String::new(),
    lan: false,
    joined: None,
    handled: false,
});

fn refused_by_key(last: &LastDisconnect, key: Option<&str>) -> bool {
    key.is_none()
        && last.kind == DisconnectKind::Kicked
        && reconnect::allowed(&last.reason, None, false)
}

pub(crate) fn follow(game: &mut Game<'_>) {
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let state = &mut *state;
    if let Some(remote) = game.remote.as_ref() {
        if state.name != remote.session.name {
            state.name.clone_from(&remote.session.name);
        }
        state.lan = game.last_server.lan();
        if state.joined.is_none() && game.player.is_some() {
            state.joined = Some(Instant::now());
        }
    }
    let Some(last) = game.last_server.last_disconnect() else {
        state.handled = false;
        return;
    };
    if state.handled {
        return;
    }
    if last.kind == DisconnectKind::UserQuit || !game.native_on(claims::ID) {
        state.handled = true;
        state.tracker = None;
        state.joined = None;
        return;
    }
    let last = last.clone();
    let every_minute = komi::on(game, Switch::Reconnect);
    let automatic = game.settings.extras.auto_reconnect;
    let Some(Mode::Multiplayer(Screen::Disconnected { reason, retry, .. })) =
        game.title.as_mut().map(|title| &mut title.mode)
    else {
        return;
    };
    state.handled = true;
    let joined = state.joined.take();
    let key = reason.translation_key();
    let refused = refused_by_key(&last, key);
    let persistent = every_minute && !refused && policy::persistent(&last.reason, key);
    let allowed = automatic && !refused && policy::allowed(&last.reason, key);
    let Some(address) = last.address.filter(|_| persistent || allowed) else {
        state.tracker = None;
        *retry = None;
        return;
    };
    let now = Instant::now();
    let tracker = state.tracker.get_or_insert_default();
    tracker.connecting(&address, &state.name, state.lan);
    if let Some(at) = joined {
        tracker.joined(at);
    }
    let mut plan = tracker.ended("Connection lost", None, false, now);
    if persistent {
        if plan.is_none() {
            tracker.connecting(&address, &state.name, state.lan);
            plan = tracker.ended("Connection lost", None, false, now);
        }
        if let Some(plan) = plan.as_mut() {
            plan.at = now + komi::INTERVAL;
        }
        komi::scheduled();
    }
    *retry = plan;
}
