//! Cancel decorative cave-vine interactions before ordinary attack/use, preserving entity picks.
use mod_api::{ClientHost, CrosshairTarget, Flow, InteractionKey, InteractionKeyMappingTriggeredEvent};

fn apply(key: InteractionKey, cancelled: bool, swing_hand: &mut bool, enabled: bool,
    sneaking: Option<bool>, block: Option<&str>) -> Flow {
    if cancelled || sneaking != Some(false) { return Flow::Continue; }
    let button = match key { InteractionKey::Attack => 0, InteractionKey::Use => 1, _ => 2 };
    let name = block.unwrap_or_default().split('[').next().unwrap_or_default();
    if !crate::block_protection::cancel(enabled, false, button, name) { return Flow::Continue; }
    *swing_hand = false;
    Flow::Cancel
}

pub fn interaction(host: &dyn ClientHost, event: &mut InteractionKeyMappingTriggeredEvent) -> Flow {
    if event.cancelled || !host.on("draimhorizon") { return Flow::Continue; }
    let Some([_, _, true]) = crate::public_inventory_helpers::settings(host) else { return Flow::Continue; };
    let Some(CrosshairTarget::Block { pos, .. }) = host.crosshair_target() else { return Flow::Continue; };
    let Some(player) = host.local_player() else { return Flow::Continue; };
    let sneaking = player.is_secondary_use_active(host);
    // The committed pick can outlive an earlier action in this tick. Re-read the live block,
    // just as native protection does, instead of protecting its stale extracted state.
    let block = player.level(host).and_then(|level| level.block_state(host, [pos.x, pos.y, pos.z]))
        .and_then(|state| host.block_state_string(state));
    apply(event.key, event.cancelled, &mut event.swing_hand, true, sneaking, block.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn attack_and_use_cancel_without_a_swing() {
        for key in [InteractionKey::Attack, InteractionKey::Use] {
            for block in ["minecraft:cave_vines[berries=false,age=7]", "minecraft:cave_vines_plant[berries=true]"] {
                let mut swing = true;
                assert!(matches!(apply(key, false, &mut swing, true, Some(false), Some(block)), Flow::Cancel));
                assert!(!swing);
            }
        }
    }

    #[test]
    fn bypass_disabled_missing_entity_or_changed_block_preserves_vanilla() {
        for (enabled, sneak, block) in [
            (false, Some(false), Some("minecraft:cave_vines")),
            (true, Some(true), Some("minecraft:cave_vines")),
            (true, None, Some("minecraft:cave_vines")),
            (true, Some(false), None),
            (true, Some(false), Some("minecraft:air")),
            (true, Some(false), Some("minecraft:stone")),
        ] {
            let mut swing = true;
            assert!(matches!(apply(InteractionKey::Use, false, &mut swing, enabled, sneak, block), Flow::Continue));
            assert!(swing);
        }
        let mut swing = true;
        assert!(matches!(apply(InteractionKey::PickBlock, false, &mut swing, true, Some(false), Some("minecraft:cave_vines")), Flow::Continue));
        assert!(swing);
    }

    #[test]
    fn an_earlier_cancellation_is_never_rewritten() {
        let mut swing = true;
        assert!(matches!(apply(InteractionKey::Attack, true, &mut swing, true, Some(false), Some("minecraft:cave_vines")), Flow::Continue));
        assert!(swing);
    }
}
