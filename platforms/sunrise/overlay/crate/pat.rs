//! Third-person pat arms. The game thread publishes one pose per animated player entity each
//! frame; the public humanoid listener blends the patting arm towards it.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

// Pose identities shared by the native model pass and standalone regression tests.
// The local third-person model is unjoined; remote mobs have a process-unique join
// sequence. A server entity id alone cannot distinguish the two (both can be zero).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Model {
    pub entity: u32,
    pub join: u64,
}

/// The patting arm of one exact model, not every entity with the same server id.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    pub model: Model,
    /// `None`: the model's own main arm.
    pub left: Option<bool>,
    /// 0 keeps the vanilla pose, 1 replaces the arm's rotation.
    pub weight: f32,
    /// Right-arm x, y, z rotation in radians; y and z are mirrored for a left arm.
    pub rotation: [f32; 3],
}

pub fn select(arms: &[Arm], model: Model) -> Option<Arm> {
    arms.iter().find(|a| a.model == model).copied()
}

const MAX: usize = 16;
static ANY: AtomicBool = AtomicBool::new(false);
static ARMS: Mutex<Vec<Arm>> = Mutex::new(Vec::new());

/// Replaces the published poses; an empty list stops every pat arm at once.
pub fn publish(arms: &[Arm]) {
    let mut published = ARMS.lock().unwrap_or_else(|e| e.into_inner());
    published.clear();
    published.extend(
        arms.iter()
            .filter(|a| a.weight.is_finite() && a.rotation.iter().all(|r| r.is_finite()))
            .take(MAX)
            .copied(),
    );
    ANY.store(!published.is_empty(), Ordering::Release);
}

/// The published arm of one model, if any.
pub fn pose_for(entity: u32, join: u64) -> Option<Arm> {
    if !ANY.load(Ordering::Acquire) {
        return None;
    }
    let arms = ARMS.try_lock().ok()?;
    select(&arms, Model { entity, join })
}

// The local model is unjoined and uses zero even when its network id differs.
// Screen previews and other humanoids must never consume a stale player selection.
thread_local! {
    static DRAW: std::cell::Cell<Option<Model>> = const { std::cell::Cell::new(None) };
}

fn player_model(arms: &[Arm], id: u32, local: bool) -> Option<Model> {
    let mut matching = arms.iter().map(|a| a.model).filter(|m| {
        if local { m.entity == 0 && m.join == 0 } else { m.entity == id && m.join != 0 }
    });
    let model = matching.next()?;
    matching.next().is_none().then_some(model)
}

pub fn begin_player(id: u32, local: bool) {
    let selected = if ANY.load(Ordering::Acquire) {
        ARMS.try_lock().ok().and_then(|arms| player_model(&arms, id, local))
    } else { None };
    DRAW.set(selected);
}

pub fn end_player() { DRAW.set(None); }

pub fn end_frame() {
    end_player();
    if ANY.load(Ordering::Acquire) { publish(&[]); }
}

fn blend(mut current: [f32; 3], arm: Arm, left: bool) -> [f32; 3] {
    let mirror = if left { -1.0 } else { 1.0 };
    for (i, value) in current.iter_mut().enumerate() {
        let target = arm.rotation[i] * if i == 0 { 1.0 } else { mirror };
        *value += (target - *value) * arm.weight.clamp(0.0, 1.0);
    }
    current
}

pub fn humanoid(event: &mut mod_api::HumanoidSetupAnimEvent<'_>) {
    if event.entity_type != "minecraft:player" { return; }
    let Some(model) = DRAW.take() else { return; };
    if model.entity != event.entity_id { return; }
    let Some(arm) = pose_for(model.entity, model.join) else { return; };
    let left = arm.left.unwrap_or(event.humanoid.main_arm_left);
    let part = if left { mod_api::HumanoidPart::LeftArm } else { mod_api::HumanoidPart::RightArm };
    if let Some([_, current]) = event.parts.get(part) {
        let _ = event.parts.set_rotation(part, blend(current, arm, left));
    }
}

const SEEN_MAX: usize = 128;
static SEEN: Mutex<Vec<(String, u32)>> = Mutex::new(Vec::new());

/// A player model drawn this session: its profile name and entity id, newest first.
pub fn record(name: &str, id: u32) {
    let Ok(mut seen) = SEEN.try_lock() else {
        return;
    };
    if seen.first().is_some_and(|(n, i)| *i == id && n == name) {
        return;
    }
    seen.retain(|(n, _)| !n.eq_ignore_ascii_case(name));
    seen.insert(0, (name.to_owned(), id));
    seen.truncate(SEEN_MAX);
}

/// The entity id of the last drawn model of a player.
pub fn seen(name: &str) -> Option<u32> {
    SEEN.lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, id)| *id)
}

pub fn forget() {
    SEEN.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

// The render callback sees the player's UUID, but no private game state.
static HAND: Mutex<Option<(u128, bool, crate::patting::Pose)>> = Mutex::new(None);

pub fn publish_hand(pose: Option<(u128, bool, crate::patting::Pose)>) {
    *HAND.lock().unwrap_or_else(|e| e.into_inner()) = pose;
}

pub fn render_hand(render: &mut mod_api::HandRender<'_>) {
    if render.hand != mod_api::Hand::Main {
        return;
    }
    let Some((_, left, pose)) = HAND
        .try_lock()
        .ok()
        .and_then(|hand| hand.filter(|(player, _, _)| *player == render.player))
    else {
        return;
    };
    let [x, y, z] = &mut render.translation;
    let [pitch, yaw, roll] = &mut render.rotation;
    crate::patting::apply_hand_pose(pose, left, [x, y, z, pitch, yaw, roll, &mut render.scale]);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arm(join: u64, rotation: f32) -> Arm {
        Arm {
            model: Model { entity: 0, join },
            left: None,
            weight: 1.0,
            rotation: [rotation, 0.0, 0.0],
        }
    }

    #[test]
    fn a_player_name_maps_to_its_latest_drawn_entity() {
        forget();
        record("Alex", 7);
        record("Sam", 8);
        record("alex", 9);
        assert_eq!(seen("ALEX"), Some(9));
        assert_eq!(seen("Sam"), Some(8));
        for id in 0..200 {
            record(&format!("P{id}"), id);
        }
        assert_eq!(seen("Sam"), None);
        forget();
        assert_eq!(seen("P199"), None);
    }

    #[test]
    fn first_person_pose_only_affects_the_matching_players_main_hand() {
        let mut render = mod_api::HandRender {
            player: 10,
            player_entity_id: 1,
            hand: mod_api::Hand::Main,
            stack: None,
            partial: 0.0,
            interpolated_pitch: 0.0,
            swing: 0.0,
            equip: 0.0,
            packed_light: 0,
            translation: [0.0; 3],
            rotation: [0.0; 3],
            scale: 1.0,
        };
        let pose = crate::patting::Pose {
            raise: 1.0,
            tap: 0.0,
        };
        publish_hand(Some((20, true, pose)));
        render_hand(&mut render);
        assert_eq!(render.rotation, [0.0; 3]);

        render.player = 20;
        render.hand = mod_api::Hand::Off;
        render_hand(&mut render);
        assert_eq!(render.rotation, [0.0; 3]);

        render.hand = mod_api::Hand::Main;
        render_hand(&mut render);
        assert_eq!(render.rotation, [26.0, -18.0, 0.0]);
        assert_eq!(render.scale, 1.0);

        publish_hand(None);
        render_hand(&mut render);
        assert_eq!(render.rotation, [26.0, -18.0, 0.0]);
    }

    #[test]
    fn player_pre_distinguishes_local_zero_and_rejects_ambiguous_remote_ids() {
        let local = arm(0, -2.0);
        let remote = arm(73, -1.0);
        let both = [local, remote];
        assert_eq!(player_model(&both, 55, true), Some(local.model));
        assert_eq!(player_model(&both, 0, false), Some(remote.model));
        assert_eq!(player_model(&both, 55, false), None);
        assert_eq!(player_model(&[remote, arm(74, 0.0)], 0, false), None);
    }

    #[test]
    fn blending_mirrors_only_yaw_and_roll_and_preserves_partial_rotation() {
        let pose = Arm { rotation: [2.0, 4.0, 6.0], weight: 0.5, ..arm(1, 0.0) };
        assert_eq!(blend([2.0; 3], pose, true), [2.0, -1.0, -2.0]);
        assert_eq!(blend([2.0; 3], pose, false), [2.0, 3.0, 4.0]);
    }

    #[test]
    fn local_and_remote_entity_zero_never_share_a_pose() {
        let local = arm(0, -2.0);
        let remote = arm(73, -1.0);
        assert_eq!(select(&[local], remote.model), None);
        assert_eq!(select(&[remote], local.model), None);
        for arms in [[local, remote], [remote, local]] {
            assert_eq!(select(&arms, local.model), Some(local));
            assert_eq!(select(&arms, remote.model), Some(remote));
        }
    }

    #[test]
    fn reused_server_ids_do_not_inherit_a_departed_models_pose() {
        let departed = arm(73, -1.0);
        assert_eq!(
            select(
                &[departed],
                Model {
                    entity: 0,
                    join: 74
                }
            ),
            None
        );
        assert_eq!(
            select(
                &[departed],
                Model {
                    entity: 1,
                    join: 73
                }
            ),
            None
        );
    }
}
