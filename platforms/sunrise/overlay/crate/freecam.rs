//! KomiTools free camera on the typed API. While it is on, the render camera leaves the player:
//! the mouse turns the camera instead of the player, the movement keys fly it (forward and back
//! along the look, left and right sideways, jump up, sneak down, sprint faster), and the attack,
//! use and pick keys do nothing. The player stands still where it was, seen from outside. Only
//! the picture moves: the server still sees the player where it stands.
//!
//! The switch, its key and the speed live in the game side's KomiTools settings; its frame hook
//! hands them here with `sync` every frame.
use mod_api::{CameraType, ClientHost, InteractionKey, MovementKeys};
use std::sync::Mutex;
use std::time::Instant;

/// Speed with sprint held, as a multiple of the chosen speed.
pub const SPRINT: f64 = 2.5;
/// The longest step one frame may take (seconds): a stall does not throw the camera away.
const MAX_STEP: f64 = 0.1;

struct State {
    /// The KomiTools switch, from the game side.
    wanted: bool,
    /// Blocks per second.
    speed: f64,
    /// The camera is free (wanted, and in a world).
    active: bool,
    /// Where the camera is; `None` until the first frame takes the camera's own position.
    position: Option<[f64; 3]>,
    /// The camera's look in degrees (vanilla yaw and pitch); taken from the camera at the start.
    yaw: f32,
    pitch: f32,
    angles_taken: bool,
    /// The movement keys as the player holds them (kept from the player).
    keys: MovementKeys,
    last: Option<Instant>,
    /// The perspective before the camera was freed, put back after.
    previous: Option<CameraType>,
    /// The world was left with the camera free: the game side switches it off.
    switch_off: bool,
}
static STATE: Mutex<State> = Mutex::new(State {
    wanted: false,
    speed: 10.0,
    active: false,
    position: None,
    yaw: 0.0,
    pitch: 0.0,
    angles_taken: false,
    keys: MovementKeys {
        forward: false,
        backward: false,
        left: false,
        right: false,
        jump: false,
        sneak: false,
        sprint: false,
    },
    last: None,
    previous: None,
    switch_off: false,
});
fn state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// The game side's frame hook: the KomiTools switch and speed (blocks per second). True when the
/// game side should switch the camera off (the world was left with it on).
pub fn sync(wanted: bool, speed: u8) -> bool {
    state(|s| {
        s.speed = f64::from(speed.max(1));
        if !wanted {
            s.switch_off = false;
        }
        s.wanted = wanted && !s.switch_off;
        s.switch_off
    })
}
/// Whether the camera is free now.
pub fn active() -> bool {
    state(|s| s.active)
}

/// Each client tick: frees the camera or gives it back.
pub fn tick(host: &dyn ClientHost) {
    let in_world = host.local_player().is_some();
    let back = state(|s| {
        let now = s.wanted && in_world;
        if now && !s.active {
            s.active = true;
            s.position = None;
            s.angles_taken = false;
            s.keys = MovementKeys::default();
            s.last = None;
            s.previous = Some(host.camera_type());
            None
        } else if !now && s.active {
            s.active = false;
            s.position = None;
            s.keys = MovementKeys::default();
            s.previous.take()
        } else {
            None
        }
    });
    if let Some(previous) = back {
        host.set_camera_type(previous);
    }
}
/// The world was left: the camera is given back and the switch goes off.
pub fn level_unload() {
    state(|s| {
        if s.active || s.wanted {
            s.switch_off = true;
        }
        s.active = false;
        s.wanted = false;
        s.position = None;
        s.previous = None;
    });
}

/// `movement_input_update`: the keys move the camera, not the player.
pub fn movement(input: &mut mod_api::MovementInput) {
    state(|s| {
        if !s.active {
            return;
        }
        s.keys = input.key_presses;
        input.move_vector = [0.0, 0.0];
        input.key_presses = MovementKeys::default();
    });
}
/// `player_turn`: the mouse turns the camera, not the player (`1.0` is `0.15` degrees).
pub fn turn(x: &mut f64, y: &mut f64) {
    state(|s| {
        if !s.active || !s.angles_taken {
            return;
        }
        s.yaw += (*x * 0.15) as f32;
        s.pitch = (s.pitch + (*y * 0.15) as f32).clamp(-90.0, 90.0);
        *x = 0.0;
        *y = 0.0;
    });
}
/// `compute_camera_angles`: the camera's own look, seen from behind the player's place.
pub fn angles(host: &dyn ClientHost, yaw: &mut f32, pitch: &mut f32, roll: &mut f32) {
    let free = state(|s| {
        if !s.active {
            return false;
        }
        if !s.angles_taken {
            s.yaw = *yaw;
            s.pitch = *pitch;
            s.angles_taken = true;
        }
        *yaw = s.yaw;
        *pitch = s.pitch;
        *roll = 0.0;
        true
    });
    // Third person, so the player's own body is drawn where it stands.
    if free && host.camera_type() != CameraType::ThirdPersonBack {
        host.set_camera_type(CameraType::ThirdPersonBack);
    }
}
/// `camera_position`: the camera where it has flown to.
pub fn position(position: &mut mod_api::CameraPosition) {
    let at = state(|s| {
        if !s.active {
            return None;
        }
        let now = Instant::now();
        let dt = s
            .last
            .map_or(0.0, |last| now.duration_since(last).as_secs_f64().min(MAX_STEP));
        s.last = Some(now);
        let start = *s.position.get_or_insert_with(|| position.coordinates());
        let speed = s.speed * if s.keys.sprint { SPRINT } else { 1.0 };
        let next = step(start, s.yaw, s.pitch, s.keys, speed * dt);
        s.position = Some(next);
        Some(next)
    });
    if let Some([x, y, z]) = at {
        let _ = position.set([Some(x), Some(y), Some(z)]);
    }
}
/// `interaction_key_mapping_triggered`: attack, use and pick do nothing while the camera is free.
pub fn blocks(key: InteractionKey) -> bool {
    let _ = key;
    active()
}

/// One move of `distance` blocks from `at`, looking at `yaw` and `pitch` (degrees, vanilla: yaw 0
/// looks to +Z, pitch 90 looks down) with `keys` held. Opposite keys cancel; a diagonal is not
/// faster than a straight move.
pub fn step(at: [f64; 3], yaw: f32, pitch: f32, keys: MovementKeys, distance: f64) -> [f64; 3] {
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    let look = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()];
    let left = [yaw.cos(), 0.0, yaw.sin()];
    let axis = |plus: bool, minus: bool| f64::from(i8::from(plus) - i8::from(minus));
    let (f, l, u) = (
        axis(keys.forward, keys.backward),
        axis(keys.left, keys.right),
        axis(keys.jump, keys.sneak),
    );
    let mut d = [0, 1, 2].map(|k| look[k] * f + left[k] * l);
    d[1] += u;
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    if length < 1e-9 {
        return at;
    }
    [0, 1, 2].map(|k| at[k] + d[k] / length * distance)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn keys(f: impl FnOnce(&mut MovementKeys)) -> MovementKeys {
        let mut k = MovementKeys::default();
        f(&mut k);
        k
    }
    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        (0..3).all(|k| (a[k] - b[k]).abs() < 1e-9)
    }
    #[test]
    fn the_camera_flies_along_the_look_and_up_and_down() {
        let forward = keys(|k| k.forward = true);
        // Yaw 0 looks to +Z, yaw 90 to -X; pitch 90 looks down.
        assert!(near(step([0.0; 3], 0.0, 0.0, forward, 2.0), [0.0, 0.0, 2.0]));
        assert!(near(step([0.0; 3], 90.0, 0.0, forward, 1.0), [-1.0, 0.0, 0.0]));
        assert!(near(step([0.0; 3], 0.0, 90.0, forward, 1.0), [0.0, -1.0, 0.0]));
        assert!(near(step([0.0; 3], 0.0, 0.0, keys(|k| k.left = true), 1.0), [1.0, 0.0, 0.0]));
        assert!(near(step([0.0; 3], 0.0, 0.0, keys(|k| k.jump = true), 1.0), [0.0, 1.0, 0.0]));
        assert!(near(step([0.0; 3], 0.0, 0.0, keys(|k| k.sneak = true), 1.0), [0.0, -1.0, 0.0]));
        // Opposite keys cancel; a diagonal keeps the speed.
        let both = keys(|k| {
            k.forward = true;
            k.backward = true;
        });
        assert!(near(step([1.0, 2.0, 3.0], 0.0, 0.0, both, 5.0), [1.0, 2.0, 3.0]));
        let diagonal = keys(|k| {
            k.forward = true;
            k.left = true;
        });
        let [x, y, z] = step([0.0; 3], 0.0, 0.0, diagonal, 1.0);
        assert!(((x * x + y * y + z * z).sqrt() - 1.0).abs() < 1e-9);
    }
    #[test]
    fn leaving_the_world_switches_it_off_until_switched_on_again() {
        assert!(!sync(true, 10));
        level_unload();
        assert!(sync(true, 10));
        assert!(!sync(false, 10));
        assert!(!sync(true, 10));
        sync(false, 10);
    }
}
