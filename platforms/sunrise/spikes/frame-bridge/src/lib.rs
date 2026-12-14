//! Spike: the game-side frame bridge hands an owned snapshot to the public crate, and the public
//! hooks compare frame cadence with client ticks.
use mod_api::{self, ClientHost, ClientTickPreEvent, Hooks, RenderFramePostEvent};
use std::sync::Mutex;

/// What the bridge reads from `ClientGame` once per frame. Plain owned data only.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub elapsed_micros: u64,
    pub world_partial_tick: f32,
    pub partial_tick: f32,
    pub remote: bool,
    pub player: bool,
    pub gui_scale: Option<u32>,
}

#[derive(Default)]
struct Cadence {
    frames: u64,
    ticks: u64,
    /// Frames whose bridge snapshot was published before that frame's public render_frame_post.
    ordered: u64,
    pending: Option<Snapshot>,
    last: Option<Snapshot>,
    reported_at_frame: u64,
}

static CADENCE: Mutex<Cadence> = Mutex::new(Cadence {
    frames: 0,
    ticks: 0,
    ordered: 0,
    pending: None,
    last: None,
    reported_at_frame: 0,
});

fn cadence<T>(f: impl FnOnce(&mut Cadence) -> T) -> T {
    f(&mut CADENCE.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Called by the game-side bridge, once per frame, from the HEAD of `finish_render_frame`.
pub fn record(snapshot: Snapshot) {
    cadence(|c| {
        c.frames += 1;
        c.pending = Some(snapshot);
    });
}

/// Commands the public side asks the bridge to send. Bounded: a full queue refuses.
static COMMANDS: Mutex<Vec<String>> = Mutex::new(Vec::new());
const COMMAND_LIMIT: usize = 4;

pub fn queue_command(command: &str) -> bool {
    let mut queue = COMMANDS.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() >= COMMAND_LIMIT {
        return false;
    }
    queue.push(command.to_owned());
    true
}

/// The bridge takes one command per frame. The lock is released before the send.
pub fn take_command() -> Option<String> {
    let mut queue = COMMANDS.lock().unwrap_or_else(|e| e.into_inner());
    (!queue.is_empty()).then(|| queue.remove(0))
}

pub fn command_done(command: &str, sent: bool) {
    eprintln!("[frame_bridge_spike] /{command}: sent={sent}");
}

#[derive(Default)]
struct Mod;

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn client_tick_pre(&self, _: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        cadence(|c| c.ticks += 1);
    }

    fn render_frame_post(&self, _: &mut dyn ClientHost, event: &mut RenderFramePostEvent) {
        let report = cadence(|c| {
            if let Some(snapshot) = c.pending.take() {
                // The same frame's partial ticks prove the HEAD ran before this dispatch.
                if snapshot.partial_tick == event.partial_tick
                    && snapshot.world_partial_tick == event.world_partial_tick
                {
                    c.ordered += 1;
                }
                c.last = Some(snapshot);
            }
            (c.frames - c.reported_at_frame >= 600).then(|| {
                c.reported_at_frame = c.frames;
                (c.frames, c.ticks, c.ordered, c.last)
            })
        });
        if let Some((frames, ticks, ordered, last)) = report {
            eprintln!(
                "[frame_bridge_spike] frames={frames} ticks={ticks} ordered={ordered} last={last:?}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_is_owned_plain_data() {
        fn assert_static<T: 'static + Send + Copy>() {}
        assert_static::<Snapshot>();
    }

    #[test]
    fn commands_are_bounded_fifo_and_taken_without_holding_the_lock() {
        assert!((0..COMMAND_LIMIT).all(|i| queue_command(&format!("c{i}"))));
        assert!(!queue_command("overflow"));
        let first = take_command();
        assert_eq!(first.as_deref(), Some("c0"));
        // A re-entrant hook queueing while the bridge handles a command must not deadlock.
        assert!(queue_command("again"));
        while take_command().is_some() {}
    }
}
