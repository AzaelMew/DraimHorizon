//! Own claims on the public Sunrise path: the mod's background `/claims` on Horizon SMP, its
//! reply parsed into the claim state and hidden through the same bounded reply window as on
//! Horizon (`claim_replies`). The public API has no hook for commands the player types, so a
//! typed `/claims` cannot cancel the window or request a parse; that gap is recorded in
//! dev-migration.md rather than guessed from chat text.
use crate::{claim_replies, economy, runtime};
use mod_api::ClientHost;
use std::sync::atomic::{AtomicBool, Ordering};

/// The Economy "hide routine command replies" preference, read once per refresh.
static QUIET: AtomicBool = AtomicBool::new(true);

fn read_quiet(host: &dyn ClientHost) -> bool {
    let path = crate::data_storage::settings_data_dir(|| {
        host.instance_dir()
            .join("sunrise-mods/.sunrise-mod-data")
            .join(runtime::SETTINGS_ID)
    })
    .join("economy");
    let preferences = std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| economy::Preferences::decode(raw.trim()).ok())
        .unwrap_or_default();
    preferences.flag("quiet")
}

/// The Economy "hide routine command replies" preference as last read.
pub fn quiet() -> bool {
    QUIET.load(Ordering::Relaxed)
}

/// The once-per-connection refresh on Horizon SMP. Returns the send error to show, if any.
pub fn refresh(host: &mut dyn ClientHost, scope: Option<&str>) -> Option<String> {
    if let Some(scope) = scope {
        claim_replies::bind(scope);
    }
    QUIET.store(read_quiet(&*host), Ordering::Relaxed);
    runtime::with_state(|s| s.begin_refresh());
    let mut due = true;
    let mut error = None;
    // `send` runs with the window unlocked: the command path runs every mod's hooks.
    claim_replies::refresh(&mut due, || match host.send_chat("/claims") {
        Ok(()) => true,
        Err(e) => {
            error = Some(e);
            false
        }
    });
    error
}

/// A server line before anything else sees it: a complete claims list answering the pending
/// refresh becomes the claim state, and the reply window remembers it.
pub fn observe(system: bool, line: &str) {
    if system {
        runtime::with_state(|s| s.receive_chat(line));
        claim_replies::on_server_line(line);
    }
}

/// A message about to be shown. Every shown message spends the window; true hides the
/// automatic refresh's own list, which is always a server line.
pub fn deliver(system: bool, line: &str) -> bool {
    let hide = claim_replies::on_shown_line(line, QUIET.load(Ordering::Relaxed));
    system && hide
}

/// The connection ended: no reply attribution carries over.
pub fn leave() {
    claim_replies::leave();
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "Your chunks (2 of 10): overworld at x 0 z 0; overworld at x 16 z 0";

    #[test]
    fn the_automatic_list_becomes_the_claim_state_and_is_hidden_only_when_quiet() {
        leave();
        runtime::with_state(|s| s.begin_refresh());
        assert!(claim_replies::arm());
        QUIET.store(true, Ordering::Relaxed);
        observe(true, LIST);
        assert_eq!(runtime::with_state(|s| s.count()), 2);
        assert!(deliver(true, LIST), "the automatic reply is hidden");
        // Every shown message spends the window: once it is used up, a list is shown.
        assert!(!deliver(true, "Welcome back"));
        observe(true, LIST);
        assert!(!deliver(true, LIST));
        // A player's line is never hidden, even when it repeats the list.
        leave();
        assert!(claim_replies::arm());
        observe(false, LIST);
        assert!(!deliver(false, LIST));
        // Without the quiet preference the list is still parsed, but shown.
        leave();
        runtime::with_state(|s| s.begin_refresh());
        assert!(claim_replies::arm());
        QUIET.store(false, Ordering::Relaxed);
        observe(true, LIST);
        assert_eq!(runtime::with_state(|s| s.count()), 2);
        assert!(!deliver(true, LIST));
        QUIET.store(true, Ordering::Relaxed);
        leave();
        runtime::with_state(|s| s.clear());
    }
}
