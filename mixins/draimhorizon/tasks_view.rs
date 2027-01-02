use crate::game::{
    Game, claim_borders as claims, claim_borders_client as client,
    claim_borders_server_ui as cards, claim_borders_task_text as text,
};
use claim_borders_relay_client::{
    task_client::{Command, TaskClient},
    translation::Language,
};
use horizon_client::hud::HudBatch;
use std::{cell::RefCell, sync::Arc};

const SERVER: &str = "https://tasks.azael.moe";
const ENABLED: &str = "clan_tasks";
const NOTIFY: &str = "clan_tasks_notify";
const ADDRESS: &str = "tasks_api_url";

thread_local! {
    static CLIENT: RefCell<Option<(u128, TaskClient)>> = const { RefCell::new(None) };
}
fn language() -> Language {
    crate::game::claim_borders_chat_view::current_language()
}
fn setting(game: &Game<'_>, key: &str) -> Option<String> {
    game.native_setting(claims::SETTINGS_ID, key)
}
fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
fn enabled(game: &Game<'_>) -> bool {
    game.native_on(claims::ID) && setting(game, ENABLED).as_deref() != Some("false")
}
fn notify(game: &Game<'_>) -> bool {
    setting(game, NOTIFY).as_deref() != Some("false")
}
pub(super) fn enable(game: &Game<'_>, on: bool) {
    game.native_set_setting(
        claims::SETTINGS_ID,
        ENABLED,
        if on { "true" } else { "false" },
    );
}
pub(super) fn set_notify(game: &Game<'_>, on: bool) {
    game.native_set_setting(
        claims::SETTINGS_ID,
        NOTIFY,
        if on { "true" } else { "false" },
    );
}
pub(super) fn reset() {
    CLIENT.with(|c| c.borrow_mut().take());
}
pub(super) fn send(command: Command) -> bool {
    CLIENT.with(|c| c.borrow().as_ref().is_some_and(|(_, c)| c.send(command)))
}
pub(super) fn snapshot(game: &Game<'_>) -> text::Info {
    let view = CLIENT.with(|c| c.borrow().as_ref().map(|(_, c)| c.view()));
    text::Info {
        enabled: enabled(game),
        online: view.is_some(),
        notify: notify(game),
        now: now(),
        view: view.unwrap_or_default(),
    }
}
pub(super) fn frame(game: &mut Game<'_>) {
    let account = (enabled(game) && client::on_horizon(game))
        .then(|| game.remote.as_ref().map(|r| r.profile()))
        .flatten();
    let running = CLIENT.with(|c| c.borrow().as_ref().map(|(account, _)| *account));
    if running != account {
        reset();
        if let Some(account) = account {
            let url = setting(game, ADDRESS)
                .map(|url| url.trim().trim_end_matches('/').to_owned())
                .filter(|url| !url.is_empty())
                .unwrap_or_else(|| SERVER.into());
            let path = game
                .native_data_dir(claims::SETTINGS_ID)
                .join(format!("tasks-{account:032x}.json"));
            CLIENT.with(|c| *c.borrow_mut() = Some((account, TaskClient::start(url, path))));
        }
    }
    let news = CLIENT.with(|c| c.borrow().as_ref().map(|(_, c)| c.take_news()));
    if let Some(news) = news.filter(|news| !news.is_empty())
        && notify(game)
    {
        for line in text::news(language(), &news) {
            game.native_chat(&line);
        }
    }
}
pub(super) fn hud(
    game: &Game<'_>,
    batch: &mut HudBatch,
    corners: &mut horizon_client::extras_hud::Corners,
) {
    let view: Option<Arc<_>> = CLIENT.with(|c| c.borrow().as_ref().map(|(_, c)| c.view()));
    if let Some(view) = view
        && let Some(task) = view.pinned_task()
    {
        let language = language();
        cards::task_card(
            game,
            batch,
            corners,
            &text::title(language, task),
            text::hud(language, now(), task),
        );
    }
}
