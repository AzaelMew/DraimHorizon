fn draim_reconnect_watch(game: &mut crate::game::Game<'_>) {
    crate::game::claim_borders_reconnect_watch::follow(game);
}
