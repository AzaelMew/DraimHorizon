use crate::game::{
    Game, claim_borders as claims,
    claim_borders_clear_fog::{ClearFog, thinned},
};
use horizon_client::fog::{FogData, FogType};

const FAR: [f32; 2] = [1e9, 2e9];
const CLOUDS: f32 = 2048.0;

fn on(game: &Game<'_>, fog: ClearFog) -> bool {
    ClearFog::read(
        game.native_setting(claims::SETTINGS_ID, fog.key())
            .as_deref(),
    )
}
pub(super) fn switches(game: &Game<'_>) -> [bool; 3] {
    ClearFog::ALL.map(|fog| on(game, fog))
}
pub(super) fn set(game: &Game<'_>, fog: ClearFog, on: bool) {
    game.native_set_setting(
        claims::SETTINGS_ID,
        fog.key(),
        if on { "true" } else { "false" },
    );
}
pub(super) fn surface(game: &Game<'_>, kind: &mut FogType) {
    if *kind == FogType::Lava && game.native_on(claims::ID) && on(game, ClearFog::Lava) {
        *kind = FogType::Atmospheric;
    }
}
pub(super) fn thin(game: &Game<'_>, kind: FogType, fog: &mut FogData) {
    let in_water = kind == FogType::Water;
    if !in_water && kind != FogType::Atmospheric {
        return;
    }
    let impaired = ["blindness", "darkness"]
        .iter()
        .any(|effect| game.potions.effects.get(*effect).is_some())
        || (!in_water && game.boss_overlay.should_create_world_fog());
    let Some(cleared) = thinned(in_water, game.dim.id(), impaired) else {
        return;
    };
    if !game.native_on(claims::ID) || !on(game, cleared) {
        return;
    }
    [fog.environmental_start, fog.environmental_end] = FAR;
    if in_water {
        fog.sky_end = fog.render_distance_end;
        fog.cloud_end = CLOUDS;
    }
}
