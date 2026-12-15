# DraimHorizon 1.0.1 — Test Preview 1

This is the first limited prerelease for owner testing. The Sunrise package
contains the migrated public features and two implemented native adapters.
Unported native features are temporarily disabled in this package. Their source,
preferences and saved data remain for continued development. This is separate
from acceptance of the full Sunrise migration.

## Install

Use the `.smod` with Sunrise Dev `814d486a73389a36d02a4e5b1e04e43edd13a439`.
The `.hmod` targets official Horizon Nightly
`7ec3f5b46c2cd06bff377e8080bffef3e7edff19` and retains Horizon's existing features.
Install only the artifact for your client, replacing an older DraimHorizon copy.
Keep a backup of your instance and mod data before testing. The old launcher ID
`claim_borders` requires removing that old mod and installing `draimhorizon`.

Both files and their SHA-256 files belong to this same tested commit. They are
manual test downloads; this prerelease does not register or approve a Discover
listing. Normal relay auto-connect uses the existing project endpoint; personal
provider keys and stored contacts remain local.

## Enabled for Sunrise testing

- J menu: Friends, Requests, Find Player, Network, Chat, Helpers and Points.
- Existing relay connection, party/friend commands and identity-bound consent.
- Waypoint list, create/edit/delete, decimal coordinates, colors and marker kinds;
  selection/clipboard keys, Tab, Enter and Escape. Failed saves retain old data.
- Public chat display, translation preferences, registered `/r` and `/reply`,
  request cards, sidebar, nickname suggestions and inventory text search.
- Live minimap and world waypoint/friend markers, coordinates and public cave
  detection. Large-server roster fallback is labelled partial if the native
  snapshot is unavailable.
- Auto Totem, last-item hotbar refill and glow-berry protection using existing
  saved switches. Zoom uses its existing binding. J opens the menu.

## Temporarily disabled or incomplete on Sunrise

- Auto Eat, Auto Tools and Auto Click; other unported gameplay inputs.
- Full-screen/explored/seed map tools, POIs, mob and last-death markers.
- Manual schematics, capture/verification/sharing/map-art interfaces and editors.
- Inventory sorting/editing, commerce/trading tools and container clickthrough.
- Native quick waypoint popup/key X; use J → Points instead.
- Claim memory/observations, automatic trust and remaining feature relay families.
- Pat controls/third-person synchronization and native custom HUD/TPS tools.
- Typed `/msg`, `/tell` and `/w` do not use outgoing translation. Typed command
  intent and some request-card dismissal are not yet observable through this API.
- Later mod item decorations outside visible inventory slots are not complete.

Unported key mappings are omitted from this preview. Existing values are retained,
so temporarily disabling an implementation never rewrites those preferences.
The owner-approved permanent removals (Baritone/automation/building and Sunrise's
Show Invisible Entities) remain removed as documented separately.

## Test checklist

1. Start the pinned client, join a remote server and open J. Check compact GUI
   sizes and Russian/English labels; check that a disconnect or account/world
   change invalidates an open editor and pending actions.
2. In Points, create a marker, change decimal X/Y/Z, name, color and kind, save,
   reopen, cancel an edit, and confirm deletion. Check reload persistence and map
   marker placement. Check clipboard editing and an intentionally invalid value.
3. Check relay status, friend request/accept/decline/remove, sharing consent and
   reconnect with a second client. A matching name must not replace a pinned key.
4. Check chat history/drawing, language preferences, nickname suggestions, zoom,
   minimap cave behavior, inventory search and each enabled helper independently.
5. Report the client revision, mod version, steps, expected/actual result and
   relevant redacted logs. Mark disabled items as unavailable, rather than as
   passed tests. Real launcher/gameplay acceptance begins with this prerelease.
