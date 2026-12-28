fn komitools_reconnect_ended(
    game: &mut crate::game::Game<'_>,
    reason: &str,
    key: Option<&str>,
    by: sunrise_hooks::connection::By,
) -> core::ops::ControlFlow<()> {
    crate::game::claim_borders_komitools_reconnect::ended(game, reason, key, by)
}
