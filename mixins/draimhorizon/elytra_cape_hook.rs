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
    {
        return core::ops::ControlFlow::Continue(());
    }
    let stack = m
        .extra
        .slot_stack(horizon_items::equipment::CHEST)
        .filter(|s| chest == Some(&*s.item));
    game.wings_geometry(
        chest,
        stack,
        None,
        false,
        horizon_client::mobs::render::base_transform(m, partial, camera),
        m.extra.elytra.angles(partial),
        m.extra.crouching,
        light,
        game.wings_overlay(stack),
        out,
    );
    core::ops::ControlFlow::Break(())
}
