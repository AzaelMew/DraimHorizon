fn claim_borders_tick(game: &mut crate::game::Game<'_>) {
    crate::game::claim_borders_client::tick(game);
    crate::game::claim_borders_schematic_ghosts::tick(game);
    crate::game::claim_borders_schematic_capture::tick(game);
    crate::game::claim_borders_schematic_verify::tick(game);
}
