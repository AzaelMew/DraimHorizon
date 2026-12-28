fn komitools_reconnect_follow(
    game: &mut crate::game::Game<'_>,
) -> core::ops::ControlFlow<Result<()>> {
    crate::game::claim_borders_komitools_reconnect::follow(game)
}
