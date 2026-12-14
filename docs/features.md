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

**Friends keep their place** — If a friend's relay key changes (reinstall, new PC, reset data folder) the mod re-pins the new key automatically when the relay shows a single identity for that account, the old key is gone and the same nickname is on the game server's player list. You get a chat notice; remove the friend if it was unexpected. A friend who lost the friendship is invited once and only has to accept. Ambiguous cases are left untouched and shown as "Key changed".

**Important players** — **J → Friends → Important** adds a player by exact name, offline included, and gives them a colour. Press the colour chip beside the **Colour** field for a full picker: a saturation/brightness square, a hue bar, a live `#RRGGBB` readout and a preview, plus eight presets and Done / Cancel [Esc]. Dragging previews the colour and **Done** stores it; a saved player is recoloured then, while a new name keeps the colour until **Save**. You can also click one of the eight swatches or type a `#RRGGBB` value, and the colour paints that player's name in chat while their messages stay visible with global chat off. Friends are always important and need no rule.

**Show invisible entities** — After accepting experimental features, enable **J → QOL → Survival → Show invisible entities** to see invisible players and mobs locally. Off by default. This can violate server rules and lead to a ban; experimental consent does not grant server permission. Models use normal depth testing and view range, not a through-wall overlay. Potion timers, server gameplay and other players' views do not change; the client cannot reveal entities the server does not send. Invisible armour stands and item frames are left alone.

## Items and trading

![Auction catalogue with search and purchase confirmation](showcase/trading.svg)
![Inventory search, sorting and click-through](showcase/inventory.svg)

## Baritone

Every Baritone job shares one route planner. A task waits instead of stopping when it has nothing to do, keeps running when you take damage, and resumes after a restart when Auto Resume is on.

![Shared route planner: slabs, doors, ladders, gap jumps, drops, elytra and swimming](showcase/navigation.svg)
![Mining trees, ores and blocks under water](showcase/mining.svg)
![Farm field split into crop quadrants with harvest, seed and bone meal chests](showcase/farm.svg)
![Tunnel, bridge and drain jobs](showcase/construction.svg)
![Schematic ghost blocks and preview editor keys](showcase/schematics.svg)

**Storage sorter** — Open **J → Experimental → Automation → Sorting**. Like a copper golem, it takes items from an input container and carries each one to the container meant for it:

1. A container with an item frame showing that item. A frame on either half of a double chest labels the whole chest.
2. An unframed container already holding that item when it was last opened.
3. The overflow container, if one is set.
4. With **Empty ones** on, the nearest empty unframed container.

Anything else stays in the input. Mark the storage zone with **Corner 1** and **Corner 2** at its opposite corners (up to 128×128 blocks and 24 levels). Aim at a container and press **Input** (up to four) or **Overflow**. **Sort now** empties the inputs once. **Watch** checks them again every 30 seconds. **Survey** opens every container it has not seen yet, to learn its contents. The same actions are available as `/dsort pos1|pos2|input|overflow|start|watch|survey|stop|empty|status|clear`.

While you are near the storage, the sorter indexes its containers and the item frames within 24 blocks and saves them per world. A large storage therefore does not need reopening each round. Only items taken from an input are carried off; items already in your inventory stay there. Full containers are skipped, and items with nowhere to go are returned to the input.

## QOL and interface

**Auto Eat** — Open **J → QOL → Survival → Allowed foods** and select food-item tiles, just like mining targets. Only selected foods may be eaten; the list starts empty. Auto Eat waits until a food's entire hunger value fits (steak restores 8 points, so it waits until hunger is 12/20 or lower). Smaller selected snacks can be eaten sooner. Saturation does not affect this check; risky and reserved foods remain excluded.

![Auto Eat, Auto Totem, Auto Fill, Auto Tools, Auto Click, Auto Resume, Human Look and shulker peek](showcase/helpers.svg)
![Zoom, interface customization and opt-in features](showcase/customize.svg)

**Managed relay** — Clients automatically use the project's relay after joining a game server. **J → Settings → Network** shows status, retry, disconnect and auto-connect. Existing private relay files are retained for rollback, but their endpoint and token are not used by the managed connection. The former private Shared DeepL fallback is disabled; personal DeepL keys remain available.

**Compatibility** — Friends' telemetry requires the relay and both clients to use the mod. Seed Map predicts generation and can differ from modified or previously generated terrain. Baritone acts only through normal client input; the server stays the authority and can refuse any action. Player-supplied text remains unchanged by interface localization.
