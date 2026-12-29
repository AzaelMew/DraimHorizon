fn komitools_elytra(
    game: &crate::game::Game<'_>,
    m: &horizon_client::mobs::Mob,
    chest: Option<&str>,
    camera: glam::DVec3,
    partial: f32,
    light: u32,
    out: &mut Vec<horizon_client_render::render_geometry::Vertex>,
) -> core::ops::ControlFlow<()> {
    if m.cape.is_none()
        || !crate::game::claim_borders_komitools_view::on(
            game,
            crate::game::claim_borders_komitools::Switch::Elytra,
        )
        || horizon_client::mobs::stock_layer_mask::hidden_stock_layers()
            .contains(mod_api::StockLayer::Wings)
    {
        return core::ops::ControlFlow::Continue(());
    }
    let stack = m
        .extra
        .slot_stack(horizon_items::equipment::CHEST)
        .filter(|s| chest == Some(&*s.item));
    let mut base = horizon_client::mobs::render::base_transform(m, partial, camera);
    if let Some(upper) = horizon_client::mobs::render::upper_body(m, game.res.mob_data()) {
        base *= upper;
    }
    let wearer = Wearer {
        cape: None,
        baby: false,
        angles: m.extra.elytra.angles(partial),
        crouching: m.extra.crouching,
    };
    game.worn_wings_geometry(m, partial, chest, stack, wearer, base, light, out);
    core::ops::ControlFlow::Break(())
}
