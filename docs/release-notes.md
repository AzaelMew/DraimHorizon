## DraimHorizon 1.0.1 preparation

The owner requested an initial limited test prerelease. Its Sunrise preview
temporarily disables unported native features; see [test instructions and the
feature checklist](test-prerelease.md). The default full migration remains
separate and is not install-ready. The test release is published only after the
exact preview package passes SDK compilation and staged-client checks.

The full Sunrise migration now includes public claim memory, background cache
loads/coalesced writes, exact write acknowledgements and bounded exit retries.
It remains disabled in Test Preview 1 while native memory ownership and claim
observations are completed; it is not part of that preview's advertised features.

The Sunrise minimap now chooses its cave layer underground in every dimension, not only the Nether, by reading the sky light at the player's head from the public chunk snapshot. Unlit snapshots and missing chunks keep the surface layer.

Sunrise **J → Points** lists saved waypoints with their dimension and coordinates.
Choose **Here** to open a new point at the current position, or click a saved row
to edit its name, decimal X/Y/Z, color and marker kind. Use Tab/Shift+Tab between
fields, the usual selection/clipboard keys, Enter to save and Esc to cancel.
Invalid values and failed saves keep the draft and previous data. Delete
requires confirmation and rechecks the exact displayed record and account/world.
The existing store and 64-point server limit are retained; unavailable storage
cannot be overwritten from this page. Existing IDs and dimensions are preserved.
The native quick-access waypoint popup remains separate migration work.

Sunrise **J → Helpers → Protect glow berries** cancels accidental cave-vine
mining and harvesting through the public interaction event. The existing switch
is off by default. Sneaking deliberately bypasses protection, and an entity
under the crosshair keeps its normal interaction. Protection reads the current
block and suppresses the cancelled swing. Container clickthrough remains separate
migration work. Saved helper switches take effect immediately after a successful
write; an older background read cannot undo the choice.

Sunrise's public **J → Helpers** page exposes Auto Totem and hotbar refill using
their existing saved switches. Controls wait for a current settings snapshot;
after a save, an older background read cannot reactivate a disabled helper. The
six menu tabs wrap on compact GUIs, with chat controls kept inside the viewport.

Sunrise Auto Totem and hotbar refill now use public client ticks and normal menu
swaps. Both stay off until enabled. Refill watches only the last item of a stack,
keeps its three-second window and observes the inventory after the totem swap,
so that move cannot invent a previously observed last item. Screens,
account/world/menu changes and disabling the mod discard observations. Auto Eat,
Auto Tools and Auto Click retain their independent input migration gates.

Show Invisible Entities is removed from Sunrise, including its menu control and
native rendering modules. Horizon retains the feature. Existing preferences are
preserved; Sunrise does not read or write this setting.

Sunrise chat input reserves translation-button space through public widget
bounds on initialization and resize. The main input is selected separately from
the bed button; applying the layout twice does not move it again.

Sunrise nickname completion uses the complete session-owned roster for supported
player-name commands. Native ChatScreen still owns selection, Tab cycling and
the caret. Search mode, command restrictions, session changes and a stopped
bridge discard the mod's suggestions. The native SDK probe now compiles the
private chat-state reader as well as the frame and screen-update hooks.

Friends search and relay discovery use the complete server-listed player roster
from the guarded native bridge, including players beyond the first 80 Tab rows.
It refreshes every 200 ms and expires after 500 ms. At most 2048 valid profiles
are accepted; an unavailable or oversized roster uses an explicitly labelled
partial public list. This metadata never replaces pinned peer-key verification.

Sunrise chat and request cards now own their public rendering paths. Chat stays
hidden with F1 unless its input screen is open, and Chat Hidden still hides it
while typing. Capture and command-intent observers remain separate migration
work; nickname preparation and input layout use the replacements described above.

Sunrise teleport/trade cards and pending answers now expire on account, server
or world changes. The public auto-trust sender remains disconnected until typed
`/untrust` can preserve manual revocations; the existing native controller is
retained for its remaining migration. No stored grants or preferences change.

Sunrise inventory search uses public screen input and ItemPart decorations. It keeps the search box, Ctrl-F, Unicode editing, clipboard, result counts and item borders, and excludes commerce and mod screens. Search focus and captured clicks belong to the exact menu/account/world; queries persist between menus only within that account and world. This adapter does not move items or replace manual sorting.

Sunrise hides the vanilla scoreboard sidebar through its public HUD-layer event. The shared policy preserves Custom Sidebar and Hide Server Sidebar preferences; only the exact vanilla layer is cancelled. Settings reads run on one bounded background worker and refresh within two seconds. Custom server cards keep their separate renderer pending the HUD migration.

The Sunrise minimap checks the current account, server, world epoch and dimension before drawing cached terrain or marks. Missing player reads clear the transient cache; failed texture uploads cannot display a previous world's image. Long coordinate text stays within its chip and screen bounds.

Nickname completion uses each client's own render-crate callback. The Sunrise SDK registry probe now compiles this adapter alongside the native frame bridge; complete shipping-package validation remains mandatory.

- Remove the entire Baritone tab and Experiments > Automation, including navigation, automatic mining/building, farm/drain/storage jobs and their input hooks, commands and hotkeys. Preserve existing saved data.
- Keep Auto Eat, Auto Tools and Auto Click. Replace the former Controls helper category with Auto Click only; remove Auto Resume and Human Look.
- Keep manual schematic loading, previews, editing, materials, layers, capture, sharing, verification and map art; remove only Build. Keep nickname suggestions independent of the retired bot handler.

The managed relay is deployed on port 9443 with verified TLS, signed authentication, encrypted bidirectional routing and realm isolation using ephemeral protocol clients. Targeted certificate renewal passed its simulation. Operator validation/rollback instructions are in `relay/DEPLOY-MANAGED.md`. Deployment archives include templates but exclude local environment files and certificate keys. Actual cross-client gameplay acceptance is still pending.

The Sunrise public adapter now includes a recorded GUI canvas, chat cards, account/server-scoped chat history, incoming translation and queued outgoing translation through the public host. Capture and reply handlers recheck the session before use. Translated text that begins a split packet with a slash stays chat text; it cannot execute as a command. Full package and launcher acceptance are still required.

Right-clicking the chat direction button opens the public translation-language editor. Closing it returns to the actual chat parent with its input preserved. Save applies the selected directions and source policy; Cancel or Escape discards the draft. Account/server changes also discard an open draft.

Both packages use `wss://relay-horizon.draimcido.net:9443/v1/relay` automatically after joining a game server, unless auto-connect was disabled. Network settings show connection status, retry, disconnect and auto-connect; players do not enter an address or token. Local identities, contacts, friendships and consent settings keep their existing storage. The former private relay settings file is retained for rollback and its credentials are not forwarded. Private Shared DeepL fallback is disabled; personal DeepL keys remain usable.

The shared session-host boundary separates relay identity, player-list reads and local notices from the concrete game receiver. Sunrise public ticks now drive relay auto-connect, transport events, friend consent and paced status delivery through the same controller as Horizon. Party, friend and waypoint commands have public executors. Account/server ownership is checked before command dispatch and before accepting a newly created transport. Public lifecycle events invalidate transient state on session changes.

Sunrise's public J menu has Friends, Requests, Find Player, Network and Chat pages. It supports sending, accepting and declining invitations, revoking friendship, relay retry/disconnect/auto-connect and chat translation preferences. A confirmation shows the selected player's code and sharing terms. Actions retain the displayed UUID/key and fail if the list, identity or account/server state changed. Search prefers the complete bridge roster described above and labels the public 80-row fallback as partial. Other menu sections and feature-frame adapters remain in progress. Actual launcher and live friendship checks are still required.

Native package generation now places support modules in the pinned SDK's split gameplay sources. Shared rows, platform overlay rows and the synthetic relay module use the same explicit ownership mapping. The independent SDK-catalog regression checks every emitted module destination. All 200 obsolete destination diagnostics are resolved; this establishes placement only, not compilation of the remaining native adapters.

Missing-hook diagnostics show same-name SDK candidates and explain explicit SDK refusals. A candidate is not an automatic replacement: its signature and behavior still require verification.

The approved native frame bridge now has a production foundation: it publishes owned player/frame samples and accepts at most four deferred commands, each limited to 255 UTF-16 units and a 500 ms lifetime. It checks the actual mod enable state, account, server and world epoch before execution, and holds no lock while calling game command hooks. Original frame partial ticks and event dispatch remain intact. The SDK registry probe includes this one implemented adapter and its two support modules; it does not replace full package validation. Other feature controllers still require their event-specific adapters.

The outgoing direction button now uses only its public screen event, and the retired automation camera lease is removed. Other chat callbacks still include teleport, claim and completion observers and remain pending.

HUD world markers and the live minimap now run on Sunrise's public path. The minimap reads terrain from the public chunk snapshots (no native hook), keeps the native look and colours, paints own and friends' claims, and shows waypoints, friends and coordinates. Cave detection now works outside the Nether too. Mobs, the last-death marker and claim memory/observations are not drawn yet, and the full-screen map is not ported.

This is preparation work, not an installable public release. The Sunrise adapter still has 39 unsupported native hook rows. Those callbacks include gameplay behavior beyond the public J/Friends menu and cannot be removed without losing features. Horizon Nightly `7ec3f5b` passed SDK validation and staged compilation at the preceding menu revision; changes require current-head verification. See `platforms/sunrise/dev-migration.md` for the current blockers.
