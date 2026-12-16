## DraimHorizon 1.3.1 preparation

### Sunrise chat gates

The full Sunrise package still keeps its five chat callbacks. The public chat events
do not report client-added lines, validation errors or typed private-message commands,
and the economy, auto-trust and claim-observation reply windows have no public owner yet.
`platforms/sunrise/dev-migration.md` lists the exact gap for each callback. Chat behavior
is unchanged on both clients.

### Sunrise Auto Eat and Auto Tools

Sunrise uses public input, inventory and item-component APIs for these helpers.
The test preview provides the installable package; the full profile still needs
the remaining native adapters to compile.
Enter `/horizonhelpers` for help. They require experimental-feature consent, recorded by
`/horizonhelpers accept`. Review the help before accepting. They can select items, swap
inventory slots and hold use while eating.

Hold a safe food and enter `/horizonhelpers food add`, then `/horizonhelpers eat on`.
Repeat food add for each allowed food. Use `food remove` with that food in hand or
`food clear` to clear the list. An empty list never permits arbitrary food.
`/horizonhelpers heal on` enables eating to heal when the health bar is below maximum.

Use `/horizonhelpers tools on` for Auto Tools. `holding on` restricts the trigger to
holding a pickaxe, axe or shovel. `inventory on` permits predicted swaps from the
main inventory. Use `off` instead of `on` to disable any switch.
Settings use the existing files. Auto Eat yields to manual use, attack, slot
changes, screens, pause and lost focus. It restores the original slot only while
the food remains selected. Auto Tools uses the current pick and the game's own
tool-for-drops check. Full native input migration still includes manual schematic
keys and remains a separate acceptance gate.

The published [1.0.1 Test Preview 1](https://github.com/DraimCiDo/DraimHorizon/releases/tag/v1.0.1) is unchanged. This branch continues the Sunrise migration; these new changes are not a new published release.

### Sunrise settings and navigation

Open Options → Mods → DraimHorizon settings or use the gear in J to change language and reach Chat, Helpers and Network. J opens Friends directly. Wider screens use a sidebar and compact screens keep two rows of tabs. The public client shutdown event gives the explored-map worker up to three seconds to finish pending writes.

### Sunrise preview Auto Click

In J → Helpers choose left or right click, a pace from 1 to 15 clicks per second,
or hold mode. Turn it on there or bind Auto Click in Controls. It starts off in
each world. A screen, pause, resource reload or lost focus suspends the mapping.
Auto Eat has priority. Choices remain session-local; saved native settings are retained.

### Sunrise schematic keys

Use `/horizonschematic` to list existing saved previews for the current server and
dimension. Use `/horizonschematic 1` to select the first listed preview. This
selects an existing placement; loading and rendering new schematics still require
their remaining adapters.

Bind the schematic keys in Controls. Insert toggles visibility, Delete removes the
selected preview, Home rotates it, End moves it to the player, arrows nudge it
relative to the camera, Page Up moves up (Shift moves down), and Page Down moves
down. Movement affects shown previews only. Each press acts once. Existing
placement files and mirror axes are preserved. Edits save in the background;
failed saves leave the live placement unchanged.

### Explore the Sunrise map

Press **M** while playing on a server to open the explored map. Drag or use WASD or the arrow keys to pan, scroll to zoom, press **C** to recenter, **Tab** to cycle saved dimensions and **Esc** to close. Reopening requests a fresh image even at the same coordinates.

New surface terrain comes from the enabled minimap with Remember enabled. The viewer uses existing atlas files and can read saved cave bands. Saved waypoint icons follow the selected dimension and reveal names on hover. Recording new cave bands, single-player viewing, claim overlays, and seed prediction on this screen remain unavailable.

### Enter the world's seed explicitly

Seed Map no longer contains a built-in world seed. Open the native Seed Map to enter a signed 64-bit integer; zero is a valid seed. Empty input disables prediction. Clicking the Seed Map header reopens the entry form. Invalid input keeps the current seed. The seed belongs to the current account/server session and is cleared by session reset; it is not guessed, filled from legacy defaults or written to a new settings format.

Sunrise exposes the same session selection in **J → World seed**. Enter the number and choose **Apply / clear**. Empty input clears it. The public Sunrise prediction renderer is still being ported: configuring a seed does not claim that the disabled generator is restored. The retained native worker receives the selected seed and scopes its replies to it. Changing the seed cancels old work, clears the image and replaces the engine inside that same bounded worker; rapid edits never spawn a thread per seed. Structure placement uses that same seed. Found-POI files keep their existing seed-specific paths and format and are not deleted; no found marks are loaded or exchanged without an explicit seed.

Experimental ore prediction uses the same explicit seed selection. Without it, prediction waits for input; clearing or changing it cancels old work, clears predicted marks and invalidates the generator cache. Ordinary loaded-chunk highlighting does not require a seed.

### Pinned Sunrise native-route join workaround

On Sunrise Dev `814d486`, installing TP1 activated the built-in GeckoLib library in the owner's native profile. GeckoLib declares required client animation payloads that Horizon SMP does not advertise. The client refused the join with `incompatible payload geckolib:block_entity_anim_trigger (Play): Missing`, local declaration present, peer absent.

For a profile that does not use GeckoLib-dependent content, disable **GeckoLib** with the normal Mods switch, or set `mod.geckolib:false` in the instance's `sunrise-mods.txt` while the game is closed, then restart the same native TP1 build. The owner confirmed successful entry after this change. Preserve other lines and back up the file. DraimHorizon does not depend on GeckoLib; its package and all protocol/schema admission checks remain unchanged. A profile containing mods that require GeckoLib needs compatible client/server content instead of this workaround. This is a startup-profile workaround, not a bypass or a general GeckoLib networking fix.

### Verification and remaining work

Minimap texture ownership now follows the upload result: refused images stay hidden, an unknown allocation is recreated and successful stale-session allocations are released. Live resource/device recovery still needs gameplay testing.

The public Sunrise minimap now reads loaded chunks through the client-capable `Host::chunk` API. Its previous `LevelRef::chunk_ref` call was server-only: terrain scans returned no snapshots even though compass, coordinates and marker overlays worked. The same correction applies to sky-light reads for automatic cave-layer selection. Owner retesting of terrain and cave changes remains required with the updated package; this is a runtime API-side correction, not an accepted rendering limitation.

Sunrise's open chat screen draws focused vanilla history separately from the HUD layer. The modern-chat adapter now moves only that history outside the viewport with the public chat placement event. The input and widgets keep their normal positions; disabling modern chat or the mod keeps vanilla placement. Owner verification of the overlapping-history fix remains required after installing the updated package.

The Horizon ghost-frame adapter now passes the actual frame's `WorldLook` instead of leaving the required field out. This addresses the owner's native launcher E0063 build error. Source checks also compile `horizon-mod-render`, which contains that adapter and is outside the main client's build graph. Native launcher acceptance is recorded separately from manifest-index validation.

Current-head Actions will check the shared runtime/model, public Sunrise API, native registry route, complete limited-preview SDK package and actual Horizon client. Full Sunrise still retains its 38 unsupported callback gates; seed generation and other disabled native tools need complete public adapters before re-enabling. No merge, release, relay host, upstream issue or Discover change is included in this continuation.
