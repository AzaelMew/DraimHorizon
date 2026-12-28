fn draimhorizons_own_invisible(value: bool, game: &crate::game::Game<'_>) -> bool {
    crate::game::claim_borders_visibility_view::hides_own_body(game, value)
}
