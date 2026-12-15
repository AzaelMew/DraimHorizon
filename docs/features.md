# Feature guide

Detailed controls and behavior of the existing adapters. Sunrise Dev support is being migrated for 1.0.0.

[Installation and compatibility](../README.md)

## World

![Explored map and live minimap instructions](showcase/maps.svg)
![Seed Map instructions](showcase/seed-map.svg)

## Chat and people

![Chat features and original-language badges](showcase/chat.svg)

Real in-game chat examples, with normal and compact spacing. Sample player text keeps its original language.

![Normal chat in game](showcase/chat-normal.png)
![Compact chat in game](showcase/chat-compact.png)

![Translation directions and DeepL setup](showcase/translation.svg)
![Friends, Important players and waypoints](showcase/friends.svg)

**Patting** — Aim at a player within 3 blocks and press **K** (rebindable under Options → Mods → Settings) for two gentle pats. Your own arm moves at once. A player running DraimHorizon on the same relay sees your arm move too (Sunrise; not yet on Horizon), plus an optional "*name* patted you" line. **J → Settings → General** sets who may pat you (friends only by default, everyone or nobody) and turns that line on or off. Patting is cosmetic only: it sends no attack, item use or chat. Players without the mod see nothing.

**Friends keep their place** — Changing the relay endpoint preserves local identity files and saved friendships. A different peer key is shown as "Key changed" and is not trusted automatically, even when its UUID and nickname match a friend on the server. Verify the changed identity through a trusted channel, then remove and re-add the friend with mutual acceptance. Reconnecting with the same pinned key retains existing consent.

**Important players** — **J → Friends → Important** adds a player by exact name, offline included, and gives them a colour. Press the colour chip beside the **Colour** field for a full picker: a saturation/brightness square, a hue bar, a live `#RRGGBB` readout and a preview, plus eight presets and Done / Cancel [Esc]. Dragging previews the colour and **Done** stores it; a saved player is recoloured then, while a new name keeps the colour until **Save**. You can also click one of the eight swatches or type a `#RRGGBB` value, and the colour paints that player's name in chat while their messages stay visible with global chat off. Friends are always important and need no rule.

**Show invisible entities (Horizon only)** — After accepting experimental features, enable **J → QOL → Survival → Show invisible entities** to see invisible players and mobs locally. Off by default. This can violate server rules and lead to a ban; experimental consent does not grant server permission. Models use normal depth testing and view range, not a through-wall overlay. Potion timers, server gameplay and other players' views do not change; the client cannot reveal entities the server does not send. Invisible armour stands and item frames are left alone. Sunrise omits this feature and its control; existing saved preferences are preserved.

## Items and trading

![Auction catalogue with search and purchase confirmation](showcase/trading.svg)
![Inventory search, sorting and click-through](showcase/inventory.svg)

## Manual schematics

Use **J → Schematics** to open the folder, refresh or choose files, place a ghost preview, move it by XYZ, rotate or mirror it, move it to the player, look at it, hide it, remove it, inspect materials and layers, capture a selection, verify blocks, share previews and prepare map art. Building is manual; there is no Build action.

The Baritone tab and **Experiments → Automation** are removed. Navigation, automatic mining, building, farm/drain/sorting jobs, resume and human-look automation are no longer available. Existing saved files are retained.

## QOL and interface

**Auto Eat** — Open **J → QOL → Survival → Allowed foods** and select food-item tiles. Only selected foods may be eaten; the list starts empty. Auto Eat waits until a food's entire hunger value fits (steak restores 8 points, so it waits until hunger is 12/20 or lower). Smaller selected snacks can be eaten sooner. Saturation does not affect this check; risky and reserved foods remain excluded.

**Auto Tools** keeps the selected tool suited to the block you break. **J → QOL → Auto Click** retains its switch, left/right button and click rate. Auto Totem, Auto Fill, shulker peek and manual inventory sorting remain available. The old Controls category, Auto Resume and Human Look are removed.
![Zoom, interface customization and opt-in features](showcase/customize.svg)

**Managed relay** — Clients automatically use the project's relay after joining a game server. **J → Settings → Network** shows status, retry, disconnect and auto-connect. Existing private relay files are retained for rollback, but their endpoint and token are not used by the managed connection. The former private Shared DeepL fallback is disabled; personal DeepL keys remain available.

**Compatibility** — Friends' telemetry requires the relay and both clients to use the mod. Seed Map predicts generation and can differ from modified or previously generated terrain. Player-supplied text remains unchanged by interface localization.
