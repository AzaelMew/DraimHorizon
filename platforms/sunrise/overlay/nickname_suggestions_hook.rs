fn claim_borders_nickname_suggestions(screen: &mut ChatScreen, m: &Measure) -> std::ops::ControlFlow<()> {
    // Player names for the commands that take one, filtered by the text the screen holds right now. The
    // list is built and shown in this update; any other input, or no match, takes the vanilla update.
    mod_draimhorizon::typed_commands::observe(
        &screen.input.value,
        screen.abilities.send_commands,
        screen.abilities.send_messages,
    );
    let input = &screen.input;
    if screen.layout == SuggestLayout::CHAT && screen.abilities.send_commands
        && input.cursor == input.value.chars().count()
        && input.highlight == input.cursor
        && !(screen.keep_suggestions && screen.suggestions.is_some())
    {
        if let Some((start, names)) = mod_draimhorizon::suggest::nicknames(&input.value) {
            let end = input.value.len();
            screen.parse = None;
            screen.suggestions = None;
            screen.input.suggestion = None;
            screen.usage.clear();
            screen.awaiting = None;
            screen.request = None;
            let list = names
                .into_iter()
                .map(|text| Suggestion {
                    range: (start, end),
                    text,
                    tooltip: None,
                    int_value: None,
                })
                .collect();
            screen.pending = Some((start, list));
            screen.usage_width = 0;
            screen.usage_position = 0;
            if screen.allow_suggestions && screen.auto_suggestions {
                screen.show_suggestions(m, false);
            }
            return std::ops::ControlFlow::Break(());
        }
    }
    std::ops::ControlFlow::Continue(())
}
