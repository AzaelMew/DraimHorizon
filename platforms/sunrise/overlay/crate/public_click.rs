//! Preview pulses use the normal key queue. Never take ownership of a held mapping.
use crate::autoclick::{self, Clicker};
use mod_api::ClientHost;
use std::sync::Mutex;
use std::time::Instant;

const ID: &str = "draimhorizon";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Choice {
    owner: (u128, u64),
    pub enabled: bool,
    pub right: bool,
    pub rate: u8,
}

#[derive(Clone, Copy)]
pub enum Change { Toggle, Button, Rate }

struct Controller {
    choice: Choice,
    clock: Clicker,
    start: Instant,
    held: bool,
    down: bool,
}

impl Controller {
    fn new(owner: (u128, u64), held: bool) -> Self {
        Self {
            choice: Choice { owner, enabled: false, right: false, rate: autoclick::DEFAULT_RATE },
            clock: Clicker::new(), start: Instant::now(), held, down: false,
        }
    }

    fn change(&mut self, expected: Choice, change: Change) -> bool {
        if self.choice != expected { return false; }
        match change {
            Change::Toggle => self.choice.enabled = !expected.enabled,
            Change::Button => self.choice.right = !expected.right,
            Change::Rate => {
                let next = autoclick::next_rate(expected.rate);
                self.choice.rate = next;
            }
        }
        self.clock.reset();
        self.down = false;
        true
    }

    fn pulse(&mut self, playing: bool, held: bool, now: u64) -> Option<bool> {
        let edge = held && !self.held;
        self.held = held;
        if playing && edge { self.change(self.choice, Change::Toggle); }
        if !playing || !self.choice.enabled {
            self.clock.reset();
            self.down = false;
            return None;
        }
        let (down, starts) = self.clock.tick(now, autoclick::rate(self.choice.rate));
        self.down = down;
        starts.then_some(self.choice.right)
    }
}

static STATE: Mutex<Option<Controller>> = Mutex::new(None);
static OWNED: Mutex<Option<((u128, u64), bool)>> = Mutex::new(None);

pub fn release(host: &mut dyn ClientHost) {
    let owned = OWNED.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((expected, right)) = owned {
        let actual = host.local_player().map(|p| (p.uuid(), p.entity().epoch().get()));
        let physical = host.vanilla_key_mapping(if right { "key.use" } else { "key.attack" })
            .ok().and_then(|k| k.physical_down(host).ok()).unwrap_or(true);
        if actual == Some(expected) && !physical {
            let _ = crate::public_player_helpers::button_down(host, right, false);
        }
    }
}
pub fn suspend(host: &mut dyn ClientHost) {
    release(host);
    if let Some(s) = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        s.clock.reset(); s.down = false;
    }
}
pub fn frame(host: &mut dyn ClientHost) {
    if !host.on(ID) || !playing(host) || crate::public_player_helpers::busy() { suspend(host); }
}

fn owner(host: &dyn ClientHost) -> Option<(u128, u64)> {
    if !host.on(ID) { return None; }
    let player = host.local_player()?;
    Some((player.uuid(), player.entity().epoch().get()))
}

pub fn reset() { *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None; }

pub fn choice(host: &dyn ClientHost) -> Option<Choice> {
    let current = owner(host)?;
    STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        .map(|s| s.choice).filter(|c| c.owner == current)
}

pub fn change(host: &dyn ClientHost, expected: Choice, change: Change) -> bool {
    owner(host) == Some(expected.owner) && STATE.lock().unwrap_or_else(|e| e.into_inner())
        .as_mut().is_some_and(|s| s.change(expected, change))
}

fn playing(host: &dyn ClientHost) -> bool {
    host.playing() && host.window_focused() && host.is_mouse_grabbed()
        && !host.is_paused() && !host.reload_overlay_visible()
        && host.mod_screen().is_none() && host.observed_screen_id().is_none()
}

pub fn tick(host: &mut dyn ClientHost) {
    let Some(current) = owner(host) else { suspend(host); reset(); return; };
    let held = host.mod_key_mapping(ID, "autoclick").ok()
        .and_then(|key| key.is_down(host).ok()).unwrap_or(false);
    let active = playing(host) && !crate::public_player_helpers::busy();
    let pulse = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.as_ref().is_none_or(|s| s.choice.owner != current) {
            *state = Some(Controller::new(current, held));
        }
        state.as_mut().and_then(|s| s.pulse(active, held, s.start.elapsed().as_millis() as u64))
    };
    let desired = STATE.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
        .and_then(|s| (active && s.down).then_some((s.choice.owner, s.choice.right)));
    let previous = *OWNED.lock().unwrap_or_else(|e| e.into_inner());
    if previous != desired {
        release(host);
        if let Some((own, right)) = desired && owner(host) == Some(own)
            && crate::public_player_helpers::button_down(host, right, true) {
            *OWNED.lock().unwrap_or_else(|e| e.into_inner()) = Some((own, right));
        }
    }
    if let Some(right) = pulse && owner(host) == Some(current) && active {
        crate::click_press::press(host, right);
    }
}

#[cfg(test)]
pub fn sample() -> Choice { Controller::new((1, 2), false).choice }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn held_key_and_screen_transitions_do_not_replay_clicks() {
        let mut c = Controller::new((1, 2), true);
        assert_eq!(c.pulse(true, true, 0), None);
        assert_eq!(c.pulse(true, false, 1), None);
        assert_eq!(c.pulse(true, true, 2), Some(false));
        assert_eq!(c.pulse(true, true, 20), None);
        assert_eq!(c.pulse(false, false, 900), None);
        assert_eq!(c.pulse(false, true, 1000), None);
        assert_eq!(c.pulse(true, true, 3000), Some(false));
        assert_eq!(c.pulse(true, true, 3001), None);
    }

    #[test]
    fn stale_menu_actions_cannot_switch_button_or_enable_a_new_world() {
        let mut c = Controller::new((1, 2), false);
        let before = c.choice;
        assert!(c.change(before, Change::Button));
        assert!(!c.change(before, Change::Toggle));
        let mut other = Controller::new((1, 3), false);
        assert!(!other.change(before, Change::Toggle));
        for _ in 0..24 {
            c.change(c.choice, Change::Rate);
            assert!(autoclick::rate(c.choice.rate) <= 20);
        }
    }

    #[test]
    fn hold_mode_stays_down_without_bursting_and_suspends_at_screens() {
        let mut c = Controller::new((1, 2), false);
        c.choice.enabled = true;
        c.choice.rate = (autoclick::RATES.len() - 1) as u8;
        assert_eq!(c.pulse(true, false, 0), Some(false));
        assert!(c.down);
        assert_eq!(c.pulse(true, false, 1), None);
        assert!(c.down);
        assert_eq!(c.pulse(true, false, 900), Some(false));
        assert_eq!(c.pulse(true, false, 901), None);
        c.pulse(false, false, 902);
        assert!(!c.down);
    }
}
