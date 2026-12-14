# Spike: `finish_render_frame` bridge on Sunrise Dev 814d486

This spike tests whether one per-frame mixin can carry the shared controllers' game-state reads and operations now that most `ClientGame` methods are not replaceable on 814d486. It is a standalone package (`frame_bridge_spike`), separate from DraimHorizon's `.smod`. Its result does not count as package acceptance for DraimHorizon.

## Result

| Question | Answer | Evidence |
| --- | --- | --- |
| Is a mixin on `finish_render_frame` accepted? | Yes | `cargo sunrise-mod check` exited 0 with the 814d486 SDK tool. |
| Does it compile against the pinned build? | Yes | `cargo sunrise-mod build` exited 0 and printed `Function replacement: 1 functions patched by 1 mixins, without rebuilding the game`. The patched `sunrise_patched_client_gameplay` rlib, `libmod_frame_bridge_spike.so` and the `.smod` were all produced. |
| Can support modules sit beside it? | Yes | `fbs_bridge` mounted in `native_hooks/render_frame_post_client.rs` and `fbs_ops` mounted in `client_side.rs` both compile into the patched crate. |
| Can a `pub(in crate::game::client_side)` operation be called? | Yes, from a module mounted in `client_side.rs` | `fbs_ops::unattended` calls `send_unattended_command`. |
| Public crate tests | 2 passed | `cargo test` (session binding, validation, bounds and re-entry included) |
| Live run | **Not done** | The frame/tick counters and the `ordered` check are compiled but were not observed in a running client. |

Target: `sunrise_client_gameplay::game::native_hooks::render_frame_post::crate::game::ClientGame<'_>::finish_render_frame`, kind `HEAD`, not cancellable. The SDK lists it as replaceable in `build-data/functions.json`.

## Shape that keeps the existing order

```text
render_and_flip
  render()
  finish_render_frame(elapsed)
    [HEAD helper] fbs_bridge::frame(&mut ClientGame, elapsed)
        peek frame_partial_ticks (never take)   -> owned Snapshot -> mod crate
        take one queued op from the mod crate    -> run it, lock released
    frame_partial_ticks.take()                   (unchanged)
    native_render_frame_post(...)                (unchanged: public render_frame_post sees the
                                                  same partial ticks; the spike counts matches)
  native_flip_frame()
```

- **No `ClientGame` pointer is retained.** The helper's `&mut ClientGame` lives for one call. The mod crate receives only owned `Copy` data (`Snapshot`). The mod crate cannot name game types anyway, because calls only go from module to crate.
- **Partial ticks are untouched.** The helper reads `client.extras.frame_partial_ticks` by value, falling back to the same `frame_partial_ticks()` computation the body uses. It never calls `take()`, so `native_render_frame_post` still receives this frame's sample.
- **No lock is held during operations.** Operations are dequeued under the crate's lock, and the lock is released before the game call. This matters because `send_unattended_command` re-enters every mod's command hook, the same freeze class fixed in 0.45.1.
- **Operations are bound to their session.** Each queued command carries the generation of the session it was queued in. Public `client_tick_pre` reports the remote server and account scope and whether the mod is on; any change, and `client_level_unload`, ends the generation and clears the queue. At execution the bridge passes the game's own `client.remote.is_some()`, and nothing runs without a connection. Commands are validated: no leading slash, no control characters, at most 255 UTF-16 units. The queue holds at most 4. Diagnostics log only whether the send happened, never the command text. The test `commands_are_validated_bounded_and_bound_to_their_session` covers this.

## Frame cadence and game ticks

From the client frame loop in `game_client.rs` (~2020–2060) and `client_tick_steps.rs`, each event-loop iteration runs in this order:

1. `update_world` or `poll_remote`.
2. `clock.advance` → `client_tick_steps(steps)`: 0..N ticks, each firing `client_tick_pre`. Ticks fire while paused and in menus.
3. `extras_frame`, mouse look, flight.
4. `render_and_flip` → **bridge**, only when `framerate_limit() != 0`.

Consequences for controllers:

- The bridge runs **after** the same iteration's ticks. State written by a tick (public `client_tick_pre`) is visible to the bridge in the same iteration, so an operation a tick queues runs within that iteration. The bridge cannot run *inside* a tick.
- Ticks fire at 20 Hz. The bridge fires once per rendered frame: anywhere from 0 to many frames per tick. At high FPS most frames have no tick. At low FPS several ticks share one bridge call. Anything counted in ticks (timeouts, retry spacing, the 1 s chat part spacing) must stay keyed to `client_tick_pre` or wall-clock time, not to bridge calls.
- The bridge stops when nothing renders: it is skipped when `framerate_limit()` returns 0, and it slows with the inactivity/minimized frame limiter. Ticks keep running in that case. Work that must continue in the background must not depend on the bridge alone.
- `finish_render_frame` also runs for frames the renderer skipped (device lost), and on the title screen with no world. The snapshot's `remote` and `player` fields gate world-dependent work.
- A failed `render()` (any error other than device loss) returns before `finish_render_frame`, so that frame has no bridge call.

## What the bridge can reach

Visibility depends on where the support module is mounted. A module beside the target (`native_hooks::render_frame_post`) sees `pub` and `pub(in crate::game)` items. A module mounted in `client_side.rs` also sees `pub(in crate::game::client_side)` items.

| Shared-controller use (count of `game.<x>` in `mixins/draimhorizon`) | 814d486 location | Visible from |
| --- | --- | --- |
| `world` (61), `res` (60), `selected` (45), `player` (36), `yaw`/`pitch` (39/34), `pack` (27), `inventory` (20), `ticks` (17), `level`, `options`, `dim`, `clock` | `common.*`, `pub` | either module |
| `remote` (55), `screen` (76), `gui` (36), `settings` (29), `title` (14), `clipboard` (14), `keys` (10), `modifiers` (28), `focused` (6), `integrated` | `client.*`, `pub` | either module |
| `extras` (7), e.g. `frame_partial_ticks` | `client.extras`, `pub(in crate::game)` | either module |
| `send_chat`, `chat_abilities`, `draw_item`, `gui_scale`, `frame_partial_ticks()` | `pub(in crate::game)` methods | either module |
| `send_unattended_command` | `pub(in crate::game::client_side)` | the `client_side.rs` module only (proven here) |
| `remote_menu_ops`, `menu_ops`, `remote_menu`, `remote_menu_title`, `stack_in`, `eye_position`, `handle_chat_input`, `screen_over_playing` | `pub` methods | either module |
| `ui` (47) | `common.ui`, `pub` | either module |

Not covered, and not to be moved onto the bridge:

- **Drawing.** The bridge runs after `render()`, so a `HudBatch` filled here is never shown. HUD, screens and chat cards still need the public `render_gui_post` / `screen_render_post` canvas. Data a draw needs can come from the previous bridge snapshot, at most one frame old.
- **Cancellation or interception.** Input, chat, commands and packets have to be cancelled at their own moment. Use the public `client_chat_received`, `client_chat`, `register_client_commands`, `input_key` and `client_packet` hooks. A frame-late observation cannot cancel anything.
- **Tick-exact control**, such as navigation/mining input steering. That needs `movement_input_update` / `client_tick_*` public hooks, not a post-render callback.
- `native_*` helpers that DraimHorizon implements itself in `platforms/sunrise/overlay/sunrise_platform.rs` currently target `Game`. They would have to be re-hosted as a trait on `ClientGame` inside a support module. The spike did not do this.

## Remaining limits

- **No live run.** The `ordered` counter would show that the HEAD runs before the same frame's public `render_frame_post`, and the frame/tick counts would show cadence. Both are compiled and logged to stderr every 600 frames, but neither was observed in a running client.
- **Only one operation was proven.** `send_unattended_command` compiled. Every other read or operation in the table is a visibility reading of the 814d486 source, not a compile or test.
- **The full package is unchanged.** DraimHorizon's `.smod` still fails the SDK gate with 64 mixin rows and 209 module destinations at `8eac54d`. This spike leaves those rows and gates alone.

## Reproduce

```sh
cd platforms/sunrise/spikes/frame-bridge
# SDK tool from the sdk-814d486a… release (tools/sunrise.py smod-check --fetch puts it in .local/sdk-814d486/tool/)
cargo-sunrise-mod sunrise-mod check     # fetches .sunrise/sdk, validates, compiles native code
cargo-sunrise-mod sunrise-mod build     # Function replacement: 1 functions patched by 1 mixins …
cargo test
```

Run on Linux (rust 1.99.1, as the SDK pins it). The checks above ran on that toolchain.
