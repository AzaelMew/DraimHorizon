//! Cancel decorative cave-vine interactions before ordinary attack/use, preserving entity picks.
use mod_api::{ClientHost, CrosshairTarget, Flow, InteractionKey, InteractionKeyMappingTriggeredEvent};

fn apply(event: &mut InteractionKeyMappingTriggeredEvent, enabled: bool,
    sneaking: Option<bool>, block: Option<&str>) -> Flow {
    if event.cancelled || sneaking != Some(false) { return Flow::Continue; }
    let button = match event.key { InteractionKey::Attack => 0, InteractionKey::Use => 1, _ => 2 };
    let name = block.unwrap_or_default().split('[').next().unwrap_or_default();
    if !crate::block_protection::cancel(enabled, false, button, name) { return Flow::Continue; }
    event.swing_hand = false;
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
    apply(event, true, sneaking, block.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{Hand, InteractionAttempt};
    fn event(key: InteractionKey, hand: Hand, attempt: InteractionAttempt) -> InteractionKeyMappingTriggeredEvent {
        InteractionKeyMappingTriggeredEvent { key, hand, attempt, swing_hand: true, cancelled: false }
    }

    #[test]
    fn attacks_and_both_hands_of_use_cancel_without_a_swing() {
        for key in [InteractionKey::Attack, InteractionKey::Use] {
            for hand in [Hand::Main, Hand::Off] {
                for attempt in [InteractionAttempt::Press, InteractionAttempt::Held] {
                    for block in ["minecraft:cave_vines[berries=false,age=7]", "minecraft:cave_vines_plant[berries=true]"] {
                        let mut e = event(key, hand, attempt);
                        assert!(matches!(apply(&mut e, true, Some(false), Some(block)), Flow::Cancel));
                        assert!(!e.swing_hand);
                    }
                }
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
            let mut e = event(InteractionKey::Use, Hand::Main, InteractionAttempt::Press);
            assert!(matches!(apply(&mut e, enabled, sneak, block), Flow::Continue));
            assert!(e.swing_hand && !e.cancelled);
        }
        let mut pick = event(InteractionKey::PickBlock, Hand::Main, InteractionAttempt::Press);
        assert!(matches!(apply(&mut pick, true, Some(false), Some("minecraft:cave_vines")), Flow::Continue));
        assert!(pick.swing_hand);
    }

    #[test]
    fn an_earlier_cancellation_is_never_rewritten() {
        let mut e = event(InteractionKey::Attack, Hand::Main, InteractionAttempt::Held);
        e.cancelled = true;
        assert!(matches!(apply(&mut e, true, Some(false), Some("minecraft:cave_vines")), Flow::Continue));
        assert!(e.cancelled && e.swing_hand);
    }
}
