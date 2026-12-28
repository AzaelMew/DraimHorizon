use crate::game::{
    Game, baritone, claim_borders_client as client, claim_borders_komitools::Switch,
    claim_borders_komitools_view as komi, claim_borders_overlay as overlay,
    claim_borders_typing::*, claim_borders_ui_view as ui,
};
use claim_borders_relay_client::translation::Language;
use horizon_client::hud::HudBatch;
use std::{
    cell::RefCell,
    collections::HashMap,
    time::{Duration, Instant},
};
const SEND_EVERY: Duration = Duration::from_millis(250);
const KEEPALIVE: Duration = Duration::from_secs(2);
const EXPIRE: Duration = Duration::from_secs(5);
const MAX_BUBBLES: usize = 16;
#[derive(Default)]
struct State {
    draft: Draft,
    sent: Option<(String, Instant)>,
    bubbles: HashMap<u128, (String, String, Instant)>,
}
thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

pub(super) fn reset() {
    state(|s| *s = State::default());
}
pub(super) fn hide() {
    state(|s| s.bubbles.clear());
}
pub(super) fn stop(game: &mut Game<'_>) {
    if state(|s| s.sent.take()).is_some() {
        client::send_to_friends(game, &encode(&Typing::Stopped));
    }
}

pub(super) fn tick(game: &mut Game<'_>) {
    let now = Instant::now();
    state(|s| {
        s.bubbles
            .retain(|_, (_, _, at)| now.saturating_duration_since(*at) < EXPIRE)
    });
    if !komi::on(game, Switch::ShareTyping) {
        return;
    }
    let draft = (game.screen == crate::game::Screen::Chat)
        .then(|| game.ui.chat_screen.as_ref().map(|s| s.input.value.clone()))
        .flatten()
        .unwrap_or_default();
    let prefix = if !draft.is_empty() && baritone::enabled(game) {
        baritone::chat_prefix(game)
    } else {
        Some(String::new())
    };
    let draft = prefix.and_then(|prefix| state(|s| s.draft.share(&draft, &prefix)));
    let Some(text) = draft else {
        stop(game);
        return;
    };
    let due = state(|s| match &s.sent {
        None => true,
        Some((last, at)) => {
            let since = now.saturating_duration_since(*at);
            (since >= SEND_EVERY && *last != text) || since >= KEEPALIVE
        }
    });
    if due {
        client::send_to_friends(game, &encode(&Typing::Text(text.clone())));
        state(|s| s.sent = Some((text, now)));
    }
}

pub(super) fn receive(uuid: u128, name: &str, body: &str) {
    let Some(typing) = decode(body) else {
        return;
    };
    state(|s| match typing {
        Typing::Stopped => {
            s.bubbles.remove(&uuid);
        }
        Typing::Text(text) => {
            s.bubbles
                .insert(uuid, (name.to_owned(), text, Instant::now()));
        }
    });
}

pub(super) fn hud(game: &Game<'_>, batch: &mut HudBatch) {
    if game.title.is_some() || game.ui.hide_gui || !komi::on(game, Switch::ShowTyping) {
        return;
    }
    let bubbles: Vec<(u128, String, String)> = state(|s| {
        s.bubbles
            .iter()
            .take(MAX_BUBBLES)
            .map(|(uuid, (name, text, _))| (*uuid, name.clone(), text.clone()))
            .collect()
    });
    if bubbles.is_empty() {
        return;
    }
    let Some((camera, yaw, pitch, fov)) = game.locator_camera else {
        return;
    };
    let viewport = [batch.width, batch.height];
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let dots = ["", ".", "..", "..."][(millis / 400 % 4) as usize];
    let typing = match crate::game::claim_borders_chat_view::current_language() {
        Language::Russian => "пишет",
        Language::English => "typing",
    };
    for (uuid, name, text) in bubbles {
        let Some(pos) = client::entity_position(game, uuid) else {
            continue;
        };
        let Some([x, y]) = overlay::project(
            camera,
            yaw,
            pitch,
            fov,
            viewport,
            [pos[0], pos[1] + 2.75, pos[2]],
        ) else {
            continue;
        };
        let max = (batch.width * 0.4).clamp(80.0, 220.0);
        let title = format!("{name} {typing}{dots}");
        let line = tail_that_fits(&text, |t| game.native_text_width(t) <= max);
        let width = game
            .native_text_width(&title)
            .max(game.native_text_width(&line))
            + 8.0;
        let height = 24.0;
        let left = (x - width / 2.0).clamp(1.0, (batch.width - width - 1.0).max(1.0));
        let top = (y - height).clamp(1.0, (batch.height - height - 1.0).max(1.0));
        ui::fill(game, batch, [left, top, width, height], 0xc8101820);
        ui::fill(game, batch, [left, top + height, width, 1.0], 0xff77c7ef);
        ui::text(
            game,
            batch,
            &title,
            [left + 4.0, top + 2.0],
            0x77c7ef,
            false,
        );
        ui::text(
            game,
            batch,
            &line,
            [left + 4.0, top + 13.0],
            0xffffff,
            false,
        );
    }
}
