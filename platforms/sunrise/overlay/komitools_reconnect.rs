use crate::game::{
    Game, claim_borders_komitools::Switch, claim_borders_komitools_view as komi,
    claim_borders_reconnect as policy,
};
use claim_borders_relay_client::translation::Language;
use core::ops::ControlFlow;
use std::{sync::Mutex, time::Instant};
use sunrise_client::{multiplayer, title::Mode};
use sunrise_hooks::connection::{By, Ended, Retry, Server};

struct Plan {
    server: Server,
    at: Instant,
}
struct State {
    plan: Option<Plan>,
    attempts: usize,
}
static STATE: Mutex<State> = Mutex::new(State {
    plan: None,
    attempts: 0,
});
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}
fn wait_line(seconds: u64, attempt: usize) -> String {
    match crate::game::claim_borders_chat_view::current_language() {
        Language::Russian => {
            format!("KomiTools: повторное подключение через {seconds} с (попытка {attempt})")
        }
        Language::English => format!("KomiTools: reconnecting in {seconds} s (attempt {attempt})"),
    }
}
fn cancel() {
    state(|s| {
        s.plan = None;
        s.attempts = 0;
    });
    komi::cancelled();
}
pub(crate) fn joined() {
    state(|s| {
        s.plan = None;
        s.attempts = 0;
    });
}
pub(crate) fn ended(
    game: &mut Game<'_>,
    reason: &str,
    key: Option<&str>,
    by: By,
) -> ControlFlow<()> {
    if !game.connection_open {
        return ControlFlow::Continue(());
    }
    let server = game
        .last_connection
        .clone()
        .filter(|_| by != By::Client && komi::on(game, Switch::Reconnect))
        .filter(|_| policy::persistent(reason, key));
    let Some(server) = server else {
        cancel();
        return ControlFlow::Continue(());
    };
    game.connection_open = false;
    sunrise_hooks::engine::ended(&Ended::new(reason, key, by));
    let attempt = state(|s| {
        s.attempts = s.attempts.saturating_add(1);
        s.plan = Some(Plan {
            server,
            at: Instant::now() + komi::INTERVAL,
        });
        s.attempts
    });
    komi::scheduled();
    game.pending_retry = Some(Retry::Wait(wait_line(komi::INTERVAL.as_secs(), attempt)));
    ControlFlow::Break(())
}
pub(crate) fn follow(game: &mut Game<'_>) -> ControlFlow<sunrise_client::Result<()>> {
    if state(|s| s.plan.is_none()) {
        return ControlFlow::Continue(());
    }
    let slot = match game.title.as_mut().map(|t| &mut t.mode) {
        Some(Mode::Multiplayer(multiplayer::Screen::Disconnected { retry, .. })) => retry,
        _ => return ControlFlow::Continue(()),
    };
    if slot.is_none() {
        cancel();
        return ControlFlow::Continue(());
    }
    let now = Instant::now();
    let due = state(|s| {
        let at = s.plan.as_ref()?.at;
        if now >= at {
            return s.plan.take().map(|plan| plan.server);
        }
        let left = at.saturating_duration_since(now).as_secs() + 1;
        *slot = Some(wait_line(left, s.attempts));
        None
    });
    match due {
        Some(server) => {
            game.retry_due = Some(server);
            ControlFlow::Continue(())
        }
        None => ControlFlow::Break(Ok(())),
    }
}
