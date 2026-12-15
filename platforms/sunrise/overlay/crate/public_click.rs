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
}

impl Controller {
    fn new(owner: (u128, u64), held: bool) -> Self {
        Self {
            choice: Choice { owner, enabled: false, right: false, rate: autoclick::DEFAULT_RATE },
            clock: Clicker::new(), start: Instant::now(), held,
        }
    }

    fn change(&mut self, expected: Choice, change: Change) -> bool {
        if self.choice != expected { return false; }
        match change {
            Change::Toggle => self.choice.enabled = !expected.enabled,
            Change::Button => self.choice.right = !expected.right,
            Change::Rate => {
                let next = autoclick::next_rate(expected.rate);
                // The final native choice is a held button, not a series of discrete clicks.
                self.choice.rate = if usize::from(next) + 1 == autoclick::RATES.len() { 0 } else { next };
            }
        }
        self.clock.reset();
        true
    }

    fn pulse(&mut self, playing: bool, held: bool, now: u64) -> Option<bool> {
        let edge = held && !self.held;
        self.held = held;
        if playing && edge { self.change(self.choice, Change::Toggle); }
        if !playing || !self.choice.enabled {
            self.clock.reset();
            return None;
        }
        self.clock.tick(now, autoclick::rate(self.choice.rate)).1.then_some(self.choice.right)
    }
}

static STATE: Mutex<Option<Controller>> = Mutex::new(None);

fn owner(host: &dyn ClientHost) -> Option<(u128, u64)> {
    if !crate::TEST_PREVIEW || !host.on(ID) { return None; }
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
    let Some(current) = owner(host) else { reset(); return; };
    let held = host.mod_key_mapping(ID, "autoclick").ok()
        .and_then(|key| key.is_down(host).ok()).unwrap_or(false);
    let active = playing(host);
    let pulse = {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.as_ref().is_none_or(|s| s.choice.owner != current) {
            *state = Some(Controller::new(current, held));
        }
        state.as_mut().and_then(|s| s.pulse(active, held, s.start.elapsed().as_millis() as u64))
    };
    if let Some(right) = pulse && owner(host) == Some(current) && playing(host) {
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
            assert!(autoclick::rate(c.choice.rate) < 20);
        }
    }
}
