use sunrise_client::mobs::render::RenderDataSource;

struct Revealed<'a, 'game>(&'a crate::game::Game<'game>);
impl RenderDataSource for Revealed<'_, '_> {
    fn mob_data(&self) -> &sunrise_client::mobs::MobData {
        self.0.res.mob_data()
    }
    fn humanoid_setup(&self) -> Option<&dyn sunrise_client::mobs::anim::HumanoidSetup> {
        RenderDataSource::humanoid_setup(self.0)
    }
}

// Draws a body the normal renderer skips for its invisibility effect, opaque like Horizon does.
// The normal model pass early-outs on `is_invisible` (and draws a spectator body translucent), so
// the borrowed entity is cloned with those two flags cleared for this one draw; the real entity,
// its effects and its server metadata stay untouched.
pub fn render(
    mob: &sunrise_client::mobs::Mob,
    alpha: f32,
    camera: glam::DVec3,
    atlas: sunrise_client::mobs::render::Atlas<'_>,
    light: u32,
    game: &crate::game::Game<'_>,
    out: &mut Vec<sunrise_client::mesher::Vertex>,
) {
    let mut shown = mob.clone();
    shown.invisible = false;
    shown.extra.spectator = false;
    let data = Revealed(game);
    sunrise_client::mobs::render::render(&shown, alpha, camera, atlas, light, &data, out);
}
