fn draim_clear_lava(game: &crate::game::Game<'_>, kind: &mut horizon_client::fog::FogType) {
    crate::game::claim_borders_clear_fog_view::surface(game, kind);
}
