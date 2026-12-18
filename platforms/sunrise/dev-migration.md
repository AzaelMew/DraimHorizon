# Sunrise Dev migration evidence

The published Dev source and SDK are pinned to `814d486a73389a36d02a4e5b1e04e43edd13a439`.
The package is not ready for installation. Generating a `.smod` archive does not establish native compatibility.

## Module ownership

The previous prefix-only preflight accepted 214 module destinations that do not exist in this SDK.
The SDK's `functions.json` lists actual source files under each crate's `modules` table.
Use that catalog for destination validation; the patch builder accepts indexed gameplay sources,
including `sunrise-gameplay-common`, `sunrise-gameplay` and `sunrise-client-gameplay`.
An arbitrary file in another indexed crate is not a gameplay destination.

The current generator resolves all 200 obsolete destinations. The shared `module_file` map
now also applies to platform overlay rows and the relay module synthesized during packaging;
previously only shared manifest rows used it. Every generated module destination passes the
pinned SDK file catalog, independently of the still-failing complete hook acceptance test.
Extension-trait paths for the client remote and agent follow their actual logical modules.
These are placement checks; existing native adapter bodies still need compilation after the
unsupported entry points have been replaced.

The source mixin index has a separate limitation: it will not traverse an unresolved
`cfg(feature = "client")` module even when Cargo just compiled it. The source-stage copy now
specializes that exact condition only for gameplay packages whose original `compiler-artifact`
messages prove the feature was enabled. Other cfg conditions and original source files are
preserved; conflicting build records fail closed. This does not change the SDK function catalog
or grant any replacement slot to the full shipping package.

The source stage also pastes local Rust includes in all split gameplay crates. The SDK indexes
the physical `render_frame_post_client.rs` include, whereas the source mixin tool sees its expanded
owner, `cut_merged_render_frame_post.rs`. The bridge declares that source-stage destination explicitly;
its shipping SDK destination is retained and the stage-only property is never emitted in manifests.

| Previous destination | Current source evidence |
| --- | --- |
| `sunrise-client/src/game.rs` | `sunrise-client-gameplay/src/game.rs`, defining `ClientGame` |
| `game/interface/extras.rs` | `sunrise-client-gameplay`, logical module `game::client_side::extras` |
| `game/interface/scoreboard/mod.rs` | `sunrise-client-gameplay`, logical module `game::server_side::scoreboard` |
| `game/network/remote/mod.rs` | Shared remote data lives in `sunrise-gameplay-common`; client session code lives in `sunrise-client-gameplay` at `game/network/remote/mod_client.rs` |
| `game/runtime/agent/mod.rs` | `sunrise-client-gameplay`, logical module `game::client_side::agent` |

Moving files alone is insufficient. Support modules currently refer to the former `Game` receiver,
client-crate root imports and fields now owned by different gameplay components. Remote modules must
be assigned according to the state and methods they use, rather than a filename suffix.

## Lifecycle and menu boundaries

The original migration baseline had 64 mixin rows absent from the SDK's replaceable-function index.
After the approved Sunrise-only removals and implemented public replacements, no rejected rows remain.
On 2026-12-16 the owner decided that every feature the public API cannot carry is disabled on Sunrise only
and tracked in [issue #97](https://github.com/DraimCiDo/DraimHorizon/issues/97). The last rows, `social-tick`,
`social-hud`, `menu-open`, `menu-frame`, `menu-render`, `menu-mouse-true`, `menu-mouse-false`, `menu-scroll`,
`menu-key`, `menu-char`, `menu-mouse` and `claim-map-image`, are dropped in `platform.d/native-only-removed.toml`
and `minimap.toml`. The public tick, screens and key mappings already own the J menu, map, minimap, HUD markers,
relay, sidebar cards, ore highlight and keys; schematics, claim observations, native map extras and the native
J menu screens are disabled. The public J menu replaces the Seed tab with Experiments.
Every Sunrise profile now ships only the native rows selected in `preview.toml` (`frame-bridge`,
`chat-nickname-suggestions` and their three modules); the shared native game modules and the inline relay
module stay Horizon-only, since the launcher check compiles every shipped module and nothing public calls them.
The owner removed the /ah and /market tools from Sunrise on 2026-12-16, retiring `live-commerce-inventory`;
economy preferences remain for the custom Tab list, sidebar hiding and quiet replies. `clickthrough-local`
is retired because the Sunrise client never calls `use_item_as_player`: single player uses the remote path.
Typed commands are observed through the existing `update_command_info` HEAD (the chat input and its
abilities) and the public Enter key edge, which retires `outgoing-translation`: typed `/msg`, `/tell` and
`/w` go through the public outgoing translator, and typed teleport, trust and `/claims` commands reach their
public owners. Auto-trust now runs on the public tick and chat path, and `/claimborders` actions are public.
On 2026-12-16 the owner removed from Sunrise only the four features the public API cannot replace:
validation-error capture (`chat-capture-error`), remote clickthrough (`clickthrough-remote`), the villager
trade click (`villager-trade-click`) and action-bar claim observations (`claim-actionbar-observation`).
Client chat notices are captured by `chat-local`, a HEAD on the replaceable `Chat::add`, which retires
`chat`, `chat-capture` and `chat-capture-player`: server and player lines reach `public_chat::received`.
Typed `/claim` and `/unclaim` are remembered by `public_claims_memory::typed` until the server confirms
the chunk, so `command` is retired with every typed command owned publicly. `claim-break-evidence` is
retired with the action-bar denials it pairs with. Observed land from `/claim info` has no public owner yet.
`public_server_ui` draws the sidebar cards (render_gui_post), the custom Tab list (the `tab_list` layer,
pages through `input_key`) and samples the tick rate from `client_packet` `set_time` plus the public clock,
retiring `server-tps-packets` and `custom-tab`. Friend distances use relay snapshots, since client code has
no entity lookup by UUID.
`public_claim_borders` submits the opt-in claim cages through `submit_custom_geometry`.
`public_ore` scans owned `chunk().snapshot()` sections on a worker thread for the enabled ores and submits
through-wall outlines in the same callback, retiring `render`. The Experiments tab of the public menu edits the
saved `ore_experiment` settings. The owner removed seed prediction from Sunrise on 2026-12-16: the client has no
public world generator, so the highlight covers loaded chunks only. `inventory-search-highlight` is retired: the public `ItemPart`
decorations outline matches, and the screen draw outlines visible slots of unregistered content-mod items.
`public_pat` owns the pat gesture: the `pat` key mapping, the crosshair player (matched by name in the tab
list), relay pat frames (`deliver_feature`) and per-frame arm poses. Remote arms and sender distance use the
entity id recorded for a player name in `render_player_pre`. The quick waypoint key opens the public editor.
`public_inventory_sort` owns the inventory tools: buttons and the editor in `screen_render_post`, input through
the screen hooks, and runs on the client tick with `MenuRef::click` pickups over `slot_kinds` player and storage
slots, prechecked with `slot_gives` and `slot_holds`. Storage provenance pairs the Use interaction target
(block or storage vehicle) with the opened menu kind, retiring `inventory-open`, `inventory-entity`,
`inventory-block` and `inventory-tools-below-items`. The editor omits the frame and sign rows, since Sunrise
has no clickthrough.
The Options entry uses a registered `open_menu` toggle consumed by the public tick. This replaces `menu-options-click`.
The same-name moved functions below are explicitly refused, not merely missing from the old crate.
Paths here omit the common `sunrise_client_gameplay::game` prefix and the SDK receiver spelling
`crate::game::ClientGame` for readability.

| Boundary | Moved module | SDK refusal | Public event to investigate |
| --- | --- | --- | --- |
| Connect | `client_side::remote_client::connection` | `impl` compiled only under `cfg` | Client connection / level lifecycle events |
| Disconnect | `client_side::remote_client::session` | `impl` compiled only under `cfg` | `client_level_unload` |
| Social tick | `native_hooks::client_tick_pre` | `impl` compiled only under `cfg` | `client_tick_pre` |
| Menu key | `native_hooks::input_key` | `impl` compiled only under `cfg` | Registered keys and public input events |
| Screen drawing | `native_hooks::base` | No replacement slot | `screen_render_post` |
| HUD drawing | `native_hooks::render_gui_post` | `impl` compiled only under `cfg` | `render_gui_post` |

Same-name candidates are diagnostic evidence, not equivalent replacements. Do not remove failed
rows, weaken the SDK gate or retarget to a different function merely to make validation pass.

Public login and logout callbacks invalidate the shared session. Full-profile game helpers
register the existing reset body before touching native controllers. The disabled frame
fallback can also drain that cleanup if the host stops dispatching mod events.
Player Pre selects a local or remote model for the public humanoid pose listener.
The SDK copy of the indexed simulation setup cannot access three private functions.
Pat gesture production still belongs to the pending frame controller.

The dropped rows carried these native behaviors; re-enabling one needs a public replacement first:

| Legacy callback | Native behavior disabled on Sunrise |
| --- | --- |
| `social-tick` (`tick.rs`) | Schematic ghosts, capture and verification; the relay tick is public |
| `social-hud` | Schematic HUD; minimap, markers and sidebar cards are public |
| `menu-open`, `menu-mouse` | Native map and J menu keys; public key mappings open the public screens |
| `menu-frame` | Old key-default migration and native frame controllers; their public counterparts run on the public frame |
| `menu-render` and screen input rows | Native J menu tabs (Map and claims, Schematics, Trading), native map, waypoint popup and settings screen |
| `claim-map-image` | Native map backend images, Seed Map, mob/death layer and map art |

The approved `finish_render_frame` bridge can supply owned snapshots and deferred operations,
but it cannot replace cancellation, pre-render drawing or tick-exact input. Its separate spike
does not validate the full package. The production foundation now lives in `overlay/native_bridge`
and `overlay/crate/frame_bridge.rs`: it independently reads enable/account/server/world epoch at
execution, peeks the original partial ticks, expires commands/samples after 500 ms and releases its
lock before game calls. Its explicit native rows are compiled in the isolated registry probe;
the retained legacy rows remain in the full package gate. Public screen, input, chat and packet callbacks must retain
the corresponding behavior; missing handlers cannot be hidden by dropping their native rows.

## Chat row audit

The five chat rows were audited against the pinned public API. None can be retired yet;
each stays in the full package gate with the gap below.

| Row | Public candidate | Exact gap |
| --- | --- | --- |
| `chat` (`add_chat_line` HEAD) | `client_chat_received` | Its server-line consumers are native controllers with no public owner: the economy book and routine-reply window (`economy_client::server`), auto-trust grant replies (`auto_trust_view::server`) and claim-observation replies (`claim_observations_view::server`). Their drivers sit behind refused `social-tick`, menu, `claim-break-evidence` and `claim-actionbar-observation` rows. Own-claim state and claim memory already have public owners. |
| `chat-capture` (`add_chat_line`) | `client_chat_received` | `client_chat_received` does not report lines the client adds itself (`ChatSource::Client`), so `capture_local` cannot be fed. `NetworkClientHost` exposes no chat-history read. The economy, auto-trust and observation `deliver` windows have the same missing owners as `chat`. |
| `chat-capture-player` (`chat_received` RETURN) | `client_chat_received` with `system = false` | Feed capture, global-off hiding and the claim-reply window are covered. Player lines also advance the native economy, auto-trust and observation reply windows; retiring this row while `chat` remains would desynchronize those windows. |
| `chat-capture-error` (`show_queued_chat` HEAD) | none | `client_chat_received` excludes validation errors. `client_packet` exposes only the packet id for non-custom packets, and no other hook reports `chat.validation_error` lines. |
| `outgoing-translation` (`handle_chat_input` HEAD) | `client_chat` | `client_chat` does not run for commands, so typed `/msg`, `/tell` and `/w` are not seen. `client_packet_send` exposes only the packet id of `chat_command`. Screen key events and `ScreenView` expose no chat input text. A registered client `/msg` cannot forward: a client executor never forwards its command, and its own `send_chat("/msg …")` re-enters the same submission chain and fails locally. |

Upstream needs, in order of reach: a client-line and validation-error variant of
`client_chat_received`, an outgoing-command hook with the command text before signing
(cancellable, with a replacement), or a read of the chat screen input on submit. The
economy, auto-trust and observation reply windows move with their controllers' public ports.

## Next implementation boundary

The public J Waypoints page supplies a bounded server-scoped list, a create-here
form, full name/coordinate/color/kind editing and confirmed removal. The editor
uses the shared live store and its candidate-save-before-replace contract;
removal still uses the existing `/wp` controller. Mutations check the exact
account/server/session/world owner and complete displayed record. A changed
point, unavailable store or full 64-point list cannot be bypassed by a stale UI
action. IDs and existing dimensions survive edits; invalid input or failed saves
retain the draft and previous store. Public screen events provide selection,
clipboard, Tab navigation, Enter and Escape. The native quick-access popup remains
migration work, so the generic menu/input acceptance gates are still required.

Glow-berry protection uses public `interaction_key_mapping_triggered` cancellation
before attack/use. It shares the pure Horizon policy, skips entity/missing picks,
reads the live block from the local player's level instead of the extracted pick
state, and preserves semantic sneak bypass. Both hands and press/held attempts
use the same policy; a cancelled action suppresses its swing. The existing
`protect_glow_berries` file is read by the bounded manual-helper settings worker
and exposed in J Helpers. Successful menu writes commit their known value to the
current instance cache and advance its read revision; older worker results are
refused. Only the duplicate native protection call/body is removed on Sunrise.
The two clickthrough acceptance rows and their container interaction/provenance
logic remain required. This slice does not implement container retargeting.

Auto Totem and hotbar refill use public client ticks and `MenuRef::click` Swap
operations, preserving the existing opt-in settings, totem priority, 350 ms swap
gap and three-second last-item refill window. A single bounded settings worker
reads the existing files; no schema or paths change. The controller checks the
exact account/world epoch/menu, the 46-slot player layout and matching inventory
contents, then rechecks the owner and contents immediately before the normal
predicted click without holding its mutex. Screens/unload/owner changes clear
observations; the native frame bridge also clears them while the mod is disabled,
when public listeners may stop. The generated native helper now retains only
Auto Tools and its independent Auto Click code. No input acceptance row is
retired: Auto Eat, Tools/Click and manual schematic keys still need their own
verified event boundaries.

The public J menu exposes these two migrated helpers through the same saved
boolean files. Its settings snapshot is tied to the instance path and a read
revision: successful saves invalidate older in-flight reads before another helper
can act. Controls are unavailable until a current read finishes. The six tabs
wrap to two rows on compact GUIs; chat's five controls adapt their spacing to
remain inside the viewport. Auto Eat and Auto Tools still require native input callbacks.

Preview Auto Click uses the shared pulse clock and vanilla attack/use queues at
1–15 clicks per second. It starts disabled, rejects stale settings and resets
on unload, account/world change and disabled frames. It does not own held keys.
The native input hooks still handle hold mode and saved preferences in the full profile.

The public explored map projects saved waypoint icons and the player through
the same view transform. Pins use the current session scope and selected dimension.
On orderly shutdown the public client_stopping event drains public map and chat
workers as well as the original five native stores. Logout clears session state
without losing the registered final flush. Crash exits may skip client_stopping.

The owner removed Show Invisible Entities from Sunrise on 2026-12-15. Its
`visibility-models` row, three renderer/policy modules and menu control are
omitted only on Sunrise; Horizon and saved preferences are preserved. The
shared legacy model shape remains for compatibility, but Sunrise does not read
or write that setting. An unexpected internal action returns a localized error.

The removed renderer had no verified public replacement on the pinned build.
`creatures_client::living_draw::ClientGame::living_geometry` evaluates
`LivingVisibility::skips` before `mod_render_pre`, so `render_living_pre` never
sees an ordinary invisible mob. `LivingVisibility::of` and
`ClientGame::other_creature_geometry` are explicitly refused by the SDK (no
replacement slot); `living_geometry` is also refused. A render-state modifier
runs later and cannot restore a body skipped there. Server-side
`living_visibility` changes targeting visibility, not model drawing. The owner
chose removal rather than changing the renderer-only contract. No live flags,
effects, depth testing or camera/culling rules were changed as a workaround.

Nickname preparation no longer needs `chat_key_code`: the native frame bridge
publishes full-roster names through a small child of the chat module, where it
can check private chat-search state and command permission. The existing
`ChatScreen::update_command_info` hook computes matches from its current input;
native Tab/navigation remains intact. Idle, non-draft inputs refresh through
the screen's public edit callback without changing text/caret/selection; a
visible list is left alone. Unsupported commands never use that refresh path.
Names are owner-bound and expire after 500 ms; public frame-pre also refreshes
the bridge's account/server/world owner. The registry probe compiles both native
hooks and all three supporting modules. The chat-input layout helper's other
job is replaced by public screen initialization and `ScreenWidgets::set_bounds`:
it reserves the same translation-button space, keeps the main input separate
from other children, and is reapplied to the new initialization after resize.
Capture rows remain required.

The approved native frame bridge also reads `Remote.listed` and resolves every
listed UUID through `Remote.tab_players`. This is the same membership source as
the native `remote_tab_players`, without its skin work or the GUI's 80-row cap.
Reads are limited to once per 200 ms, at most 2048 valid profiles, and an owned
snapshot expires after 500 ms or any account/server/world change. Missing entries
or invalid/oversized lists are refused rather than silently truncated. Public
session initialization, relay discovery, Friends search and chat heads prefer
this list. The public Tab fallback remains explicitly partial in the Find page.
Key pins and consent remain independent of server-supplied names and UUIDs.

The legacy `chat-cards` helper only drew the modern feed and teleport/trade
request cards. Those now run through `gui_layer_pre` and `render_gui_post` with
public canvas rendering. The feed respects modern-off, Chat visibility and F1
(except an actively open chat screen), with player messages excluded in
commands-only mode. Capture remains separate retained work; nickname preparation
and input layout now have the independent replacements described above.

The public auto-trust sender and its acknowledgement observer are not connected
to Hooks. The pinned API bypasses `client_chat` for slash commands, while a
registered client command consumes rather than forwards `/untrust`. Running
the new sender would lose the native controller's manual revocation protection
and create a second writer of its cache. Native auto-trust and command handling
remain authoritative and mandatory migration work; no setting or grants are
changed by this gate.

Teleport/trade cards are scoped to exact UUID, server address and world epoch.
Session changes discard cards, hit targets and answers. The answer queue holds
at most four commands for 500 ms, and each send rechecks the live owner without
holding the state mutex. Rendering snapshots the model before host-backed font
reads.

Inventory search uses public screen render/input/closing callbacks and item-scoped
decorations registered from the startup item registry. Its existing pure input,
sort and preference models remain shared with native adapters through re-exports.
Only the old search controller's calls are removed from generated generic helpers;
inventory sorting, commerce and the remaining screen handlers stay active. Menu
generation, player UUID and world epoch guard focus, query reuse and captured
clicks. No container writes are introduced. The frozen startup registry contains
only builtin items: later content-mod items use visible live menu slot boxes for
their borders instead. Hidden/covered slots are never painted by this fallback.
Recipe-book icons for later content-mod items outside the menu have no global
decoration listener in the pinned API and remain an explicit acceptance gap.
The native decoration acceptance row and module are retained until that gap is
closed. Generic helpers no longer call the old input controller twice; retaining
the SDK row is a mandatory completion gate, not a claim that the old native body
already compiles on Dev.

`economy-hide-sidebar` is replaced by public `gui_layer_pre` for the exact
`minecraft:scoreboard_sidebar` layer. Native and public paths use the same
`economy::Preferences::hide_sidebar` policy and saved decoder. A single background
worker reads at most 8193 bytes and refreshes the existing `economy` setting within
two seconds; a previous instance's result cannot update the new instance. This
replacement suppresses only vanilla drawing. `server_ui::sidebar` and its custom
cards remain under the independent `social-hud` port and must not be retired here.

The first interface is implemented in `client_host.rs`: remote session metadata, player-list reads
and local notices. Horizon's relay helpers now use it. `client_state.rs` owns the shared
process-local state; Sunrise moves its pure models into the mod crate and re-exports the same
types to native adapters. Public session transitions/unload now discard that transport state,
not just the hand-render cache. Public tick initializes the existing account/realm storage through
`config_dir` and an owner-bound `relay_autoconnect` setting. A refused/corrupt store remains disabled
without replacement. Persisted files and scope/path spelling are unchanged. Shared `relay_dispatch`
now supplies transport event processing, auto-connect, consent/status delivery and party/friend/waypoint
commands. The public J menu supplies Friends, Requests, Find Player, Network and Chat pages, stable
UUID/key-bound actions and a child translation editor. Other menu sections remain unported. Sunrise implements the session boundary with public
`ClientSession`/`ClientTabList` reads and `chat_line`; public tick and level-unload events clear
transient state on session changes. Complete package and live-client acceptance remain blocked.

Own claims use the public path: the per-connection `/claims` refresh on Horizon SMP goes through
`send_chat`, `client_chat_received` parses a complete reply into the claim state, and the shared
`claim_replies` window hides only the automatic list when the Economy quiet preference is on.
The pinned API has no hook for commands the player types (they run the local dispatcher, not
`client_chat`) and no read of the chat input field, so a typed `/claims` neither cancels the
window nor requests a parse there. Teleport/trade request cards are drawn from `render_gui_post`
and answered from the chat screen; for the same reason a typed `/tpaccept` or `/trade accept`
does not remove its card, which expires after 60 s. Typed `/msg`, `/tell` and `/w`
also bypass the public outgoing translation hook; the registered `/r` path is
distinct. The native outgoing gate remains required. The public auto-trust sender and
acknowledgement observer remain disconnected until typed manual revocations are
observable, as explained above.

Claim memory runs on the public tick: it loads `land-<hash>.json` for the remote
account/server scope, restores cached own claims, asks once for the background
`/claims` reply when nothing is cached, updates the record from complete server
claim lists and exchanges `[DHC1]` pages with the exact single-session peer code
listed on the server for the live host owner, through the shared directory and
relay helpers (the native view's tick hook is still refused, so only this path
writes the cache on Sunrise). Loads and coalesced saves run on one bounded
worker; jobs and results carry the account, world epoch, server, path, scope
and a fresh generation, so a stale or failed result never touches another
instance. Each tick adopts the live instance before applying completed disk
results, and rechecks the live host owner before restoring claims or sending
the initial refresh. A failed or unaccepted live save keeps its latest snapshot
pending with backed-off retry and an explicit warning. A scope exit queues its
latest snapshot in a bounded exit queue coalesced by exact path/scope (at most
4 distinct scopes): the snapshot stays tracked until the worker confirms the
write, failed exit saves retry with bounded 1-30 s backoff and explicit
diagnostics, and a re-entered path waits to enqueue its Load until that exit
snapshot is confirmed, so the loaded cache cannot predate it. Every save
attempt carries its own write id: active and exiting records accept only the
result of the exact snapshot attempt they dispatched, so an earlier active
save's Ok or Err cannot confirm or release a newer exiting snapshot with the
same scope tag. If four distinct
scopes already occupy the exit queue, the oldest is evicted with an explicit
diagnostic; this policy does not retain every snapshot.

The old native `claim_memory` controller/storage remains compiled in the full
package. Its tick hook is refused, so only the public path runs on Sunrise
today, but that refusal is not a permanent writer-ownership solution: native
memory readers/writers need a shared ownership shim before full native
acceptance. The remaining map and input gates stay retained. Typed
`/claim` and `/unclaim` update the directory on the server's confirmation, and
a typed `/claims` reply is never hidden. Single player has no remote scope in this adapter, the public
minimap still draws own claims only (stored other owners' claims are not yet
drawn), and claim observations remain unported and incomplete (cached-book
exchange alone is not parity).

The pinned public `ClientTabList::visit_entries` contract exposes at most the 80 drawn rows.
That alone cannot establish a complete current-server roster on larger servers;
the verified native bridge now provides the preferred roster, with the bounds and
expiry described above. The adapter waits if the local UUID's name is unavailable;
it does not invent an identity or substitute a display nickname.

Move lifecycle, menu/input and social/relay dispatch onto public `Hooks` and `ClientHost` operations.
That requires separating these shared controllers from their concrete `Game` field access, while
keeping Horizon's adapter and persisted identity/consent data intact. Check each required host
operation against the pinned API; record unavailable operations rather than implementing a no-op.
Map/HUD, chat, inventory and gameplay follow only after those paths work.

Validate the complete package with the SDK and compile the staged client in Linux CI. Native
compilation and live launcher checks remain required after the adapter is implemented.
