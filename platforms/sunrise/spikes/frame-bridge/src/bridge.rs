// Game-side half of the bridge. It borrows the ClientGame only for this call: everything handed to
// the mod crate is an owned snapshot, so no reference or raw pointer outlives the frame.

/// Read-only sample of this frame, then one queued operation. `frame_partial_ticks` is peeked,
/// never taken: the target's own body takes it right after this helper and dispatches
/// native_render_frame_post with it.
pub fn frame(game: &mut crate::game::ClientGame<'_>, elapsed: ::std::time::Duration) {
    let (world_partial_tick, partial_tick) = game
        .client
        .extras
        .frame_partial_ticks
        .unwrap_or_else(|| game.frame_partial_ticks());
    mod_frame_bridge_spike::record(mod_frame_bridge_spike::Snapshot {
        elapsed_micros: elapsed.as_micros() as u64,
        world_partial_tick,
        partial_tick,
        remote: game.client.remote.is_some(),
        player: game.common.player.is_some(),
        gui_scale: game.gui_scale(),
    });
    // Operations the shared controllers queue run here, on the game thread, with no lock held:
    // send_unattended_command re-enters every mod's command hook.
    // The game's own connection state is rechecked at execution: no remote, nothing runs.
    if let Some(command) = mod_frame_bridge_spike::take_command(game.client.remote.is_some()) {
        let sent = crate::game::client_side::fbs_ops::unattended(game, &command);
        mod_frame_bridge_spike::command_done(sent);
    }
}
