//! The same three-second manual-camera lease as the shared navigation adapter.
//! The public player_turn event writes it; every native task reads this one owner.
use std::{sync::Mutex, time::{Duration, Instant}};

const LEND: Duration = Duration::from_secs(3);

#[derive(Default)]
struct Lease(Option<Instant>);

impl Lease {
    fn turn(&mut self, x: f64, y: f64, now: Instant) {
        if x != 0.0 || y != 0.0 { self.0 = Some(now); }
    }

    fn active(&self, now: Instant) -> bool {
        self.0.is_some_and(|at| now.saturating_duration_since(at) < LEND)
    }
}

static LOOK: Mutex<Lease> = Mutex::new(Lease(None));

pub fn turn(x: f64, y: f64) {
    LOOK.lock().unwrap_or_else(|e| e.into_inner()).turn(x, y, Instant::now());
}

pub fn player_looked() { turn(1.0, 0.0); }

pub fn mouse_has_camera() -> bool {
    LOOK.lock().unwrap_or_else(|e| e.into_inner()).active(Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_turn_does_not_take_the_camera_and_each_real_turn_renews_it() {
        let now = Instant::now();
        let mut lease = Lease::default();
        lease.turn(0.0, 0.0, now);
        assert!(!lease.active(now));
        lease.turn(0.0, 0.1, now);
        assert!(lease.active(now + Duration::from_secs(2)));
        assert!(!lease.active(now + LEND));
        lease.turn(-0.2, 0.0, now + LEND);
        lease.turn(0.0, 0.0, now + Duration::from_secs(5));
        assert!(lease.active(now + Duration::from_secs(5)));
        assert!(!lease.active(now + Duration::from_secs(6)));
    }
}
