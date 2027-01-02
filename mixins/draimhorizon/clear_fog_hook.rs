fn draim_clear_fog(
    game: &crate::game::Game<'_>,
    kind: horizon_client::fog::FogType,
    fog: &mut horizon_client::fog::FogData,
) {
    crate::game::claim_borders_clear_fog_view::thin(game, kind, fog);
}
