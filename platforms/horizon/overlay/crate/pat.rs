//! Third-person pat arms. The game thread publishes one pose per animated player entity each
//! frame; the mod's `set_player_pose` listener blends the patting arm towards it.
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

pub fn player_arm(arms: &[Arm], local: bool, entity: u32) -> Option<Arm> {
    arms.iter()
        .find(|a| (a.model.join == 0) == local && (local || a.model.entity == entity))
        .copied()
}

pub fn arm_of(local: bool, entity: u32) -> Option<Arm> {
    if !ANY.load(Ordering::Acquire) {
        return None;
    }
    let arms = ARMS.lock().unwrap_or_else(|e| e.into_inner());
    player_arm(&arms, local, entity)
}

pub fn blend(from: [f32; 3], arm: Arm) -> [f32; 3] {
    let mirror = if arm.left == Some(true) { -1.0 } else { 1.0 };
    let [x, y, z] = arm.rotation;
    let goal = [x, y * mirror, z * mirror];
    let weight = arm.weight.clamp(0.0, 1.0);
    std::array::from_fn(|i| from[i] + (goal[i] - from[i]) * weight)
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

    #[test]
    fn a_player_is_told_apart_from_the_own_model_and_other_ids() {
        let own = arm(0, -2.0);
        let other = Arm {
            model: Model {
                entity: 9,
                join: 73,
            },
            ..arm(73, -1.0)
        };
        for arms in [[own, other], [other, own]] {
            assert_eq!(player_arm(&arms, true, 512), Some(own));
            assert_eq!(player_arm(&arms, false, 9), Some(other));
            assert_eq!(player_arm(&arms, false, 0), None);
        }
        assert_eq!(player_arm(&[other], true, 9), None);
    }

    #[test]
    fn the_arm_moves_from_the_game_pose_to_the_pat_and_mirrors_for_the_left() {
        let pat = |weight, left| Arm {
            left: Some(left),
            weight,
            rotation: [-2.0, 0.5, 0.2],
            ..arm(1, 0.0)
        };
        let near = |a: [f32; 3], b: [f32; 3]| (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6);
        let walking = [0.4, 0.1, 0.0];
        assert!(near(blend(walking, pat(0.0, false)), walking));
        assert!(near(blend(walking, pat(1.0, false)), [-2.0, 0.5, 0.2]));
        assert!(near(blend(walking, pat(1.0, true)), [-2.0, -0.5, -0.2]));
        assert!(near(blend(walking, pat(0.5, false)), [-0.8, 0.3, 0.1]));
    }
}
