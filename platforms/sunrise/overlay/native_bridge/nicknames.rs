// Mounted inside the chat module to read its private search state without changing the screen.
pub(in crate::game) fn publish(
    game: &mut crate::game::ClientGame<'_>,
    owner: Option<&mod_draimhorizon::frame_bridge::Scope>,
) {
    let allowed = game.chat_abilities().send_commands
        && game.client.chat_ui.chat_search_aside.is_none();
    let Some(owner) = owner.filter(|_| allowed) else {
        mod_draimhorizon::suggest::reset();
        return;
    };
    mod_draimhorizon::suggest::publish(owner.clone(), mod_draimhorizon::frame_bridge::roster_for(owner));
    // Keep names ready when the main chat is first constructed, including a saved draft.
    // The lower hook also checks its CHAT layout and current command permission.
    if game.client.screen != sunrise_gameplay_common::game::Screen::Chat { return; }
    let m = sunrise_client::screen_draw::Measure(&game.client.gui.atlas.font);
    let commands = sunrise_client::chat::Commands {
        dispatcher: super::chat_tree(&game.client.remote),
        registries: &game.common.ui.registries,
    };
    if let Some(screen) = game.client.chat_ui.chat_screen.as_mut() {
        refresh(screen, &m, &commands);
    }
}

fn refresh(screen: &mut sunrise_client::chat::ChatScreen,
    m: &sunrise_client::screen_draw::Measure<'_>, c: &sunrise_client::chat::Commands<'_>) {
    type Query = (String, usize, usize, u64);
    static LAST: std::sync::Mutex<Option<Query>> = std::sync::Mutex::new(None);
    let query = (screen.input.value.clone(), screen.input.cursor,
        screen.input.highlight, mod_draimhorizon::suggest::revision());
    let changed = {
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if last.as_ref() == Some(&query) { false } else { *last = Some(query); true }
    };
    // Never edit a draft or a list the user is navigating. A no-op edit uses the
    // screen's public refresh path without changing its text, caret or selection.
    // Unsupported commands never enter it, so no extra server requests are sent.
    if changed && !screen.is_draft() && !screen.suggestions_visible()
        && screen.input.cursor == screen.input.value.chars().count()
        && screen.input.highlight == screen.input.cursor
        && mod_draimhorizon::suggest::nicknames(&screen.input.value).is_some()
    { screen.edit_input(m, c, |_| {}); }
}
