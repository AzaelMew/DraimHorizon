//! Spike: the game-side frame bridge hands an owned snapshot to the public crate, and the public
//! hooks compare frame cadence with client ticks.
use mod_api::{
    self, ClientHost, ClientLevelUnloadEvent, ClientTickPreEvent, Hooks, RenderFramePostEvent,
};

/// The spike's `sunrise-mod.toml` id.
const ID: &str = "frame_bridge_spike";
use std::{collections::VecDeque, sync::Mutex};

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

/// Commands the public side asks the bridge to send, bound to the session they were queued in.
/// A session change, unload or the mod being switched off drops them; the bridge also drops them
/// when the game has no remote connection at execution time.
struct Commands {
    scope: Option<String>,
    generation: u64,
    enabled: bool,
    queue: VecDeque<(u64, String)>,
}

static COMMANDS: Mutex<Commands> = Mutex::new(Commands {
    scope: None,
    generation: 0,
    enabled: false,
    queue: VecDeque::new(),
});
pub const COMMAND_LIMIT: usize = 4;
/// A command's text after its slash fits one 256-unit chat packet.
pub const COMMAND_UNITS: usize = 255;

fn commands<T>(f: impl FnOnce(&mut Commands) -> T) -> T {
    f(&mut COMMANDS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// A command's text without its slash: nonempty, one line of printable characters, within a packet.
pub fn valid_command(command: &str) -> bool {
    !command.is_empty()
        && !command.starts_with('/')
        && !command.chars().any(char::is_control)
        && command.encode_utf16().count() <= COMMAND_UNITS
}

/// Public hooks report the current session (`None` off a server) and whether the mod is on.
/// A change ends the generation, so nothing queued for the old session runs in the new one.
pub fn observe(scope: Option<String>, enabled: bool) {
    commands(|c| {
        if c.scope != scope || c.enabled != enabled {
            c.scope = scope;
            c.enabled = enabled;
            c.generation = c.generation.wrapping_add(1);
            c.queue.clear();
        }
    });
}

/// The level went away: drop everything queued and wait for the next session.
pub fn session_ended() {
    observe(None, commands(|c| c.enabled));
}

pub fn queue_command(command: &str) -> bool {
    commands(|c| {
        if !valid_command(command)
            || !c.enabled
            || c.scope.is_none()
            || c.queue.len() >= COMMAND_LIMIT
        {
            return false;
        }
        c.queue.push_back((c.generation, command.to_owned()));
        true
    })
}

/// The bridge takes one command per frame; `connected` is the game's own view of the remote
/// session at execution time. The lock is released before the send.
pub fn take_command(connected: bool) -> Option<String> {
    commands(|c| {
        if !connected || !c.enabled || c.scope.is_none() {
            c.queue.clear();
            return None;
        }
        while let Some((generation, command)) = c.queue.pop_front() {
            if generation == c.generation {
                return Some(command);
            }
        }
        None
    })
}

/// Only the outcome is logged: a command can carry a player's own text.
pub fn command_done(sent: bool) {
    eprintln!("[frame_bridge_spike] command sent={sent}");
}

/// The remote server and account, as the mod's per-session state keys them.
fn session_scope(host: &dyn ClientHost) -> Option<String> {
    let server = host.client_session().client_server()?;
    let address = server.address?;
    if server.integrated_local || address.is_empty() {
        return None;
    }
    let uuid = host.local_player()?.uuid();
    Some(format!("{}#{uuid:032x}", address.to_ascii_lowercase()))
}

#[derive(Default)]
struct Mod;

#[mod_api::sunrise_mod]
impl Hooks for Mod {
    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        cadence(|c| c.ticks += 1);
        observe(session_scope(&*host), host.on(ID));
    }

    fn client_level_unload(&self, _: &mut dyn ClientHost, _: &mut ClientLevelUnloadEvent<'_>) {
        session_ended();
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
    fn commands_are_validated_bounded_and_bound_to_their_session() {
        observe(Some("play.example#1".into()), true);
        assert!(!queue_command("/double slash"));
        assert!(!queue_command("two\nlines"));
        assert!(!queue_command(&"x".repeat(COMMAND_UNITS + 1)));
        assert!((0..COMMAND_LIMIT).all(|i| queue_command(&format!("c{i}"))));
        assert!(!queue_command("overflow"));
        assert_eq!(take_command(true).as_deref(), Some("c0"));
        // A re-entrant hook queueing while the bridge handles a command does not deadlock.
        assert!(queue_command("again"));
        // A new session drops what the old one queued.
        observe(Some("other.example#1".into()), true);
        assert_eq!(take_command(true), None);
        // So does the game reporting no connection at execution time.
        assert!(queue_command("late"));
        assert_eq!(take_command(false), None);
        assert!(queue_command("after unload"));
        session_ended();
        assert_eq!(take_command(true), None);
        // And the mod being switched off.
        observe(Some("other.example#1".into()), true);
        assert!(queue_command("disabled"));
        observe(Some("other.example#1".into()), false);
        assert!(!queue_command("disabled"));
        assert_eq!(take_command(true), None);
    }
}
