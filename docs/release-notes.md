## DraimHorizon 1.3.3 preparation

- Clear cached own claims on disconnect and account or server changes.
- When Sunrise Auto Tools switches slots after the game's carried-slot update, defer the break start to the next tick.

### Sunrise without /ah and /market

The Sunrise build no longer includes the market tools: the economy book, background
market queries, the commerce screen, the market HUD and the Trades key. Horizon keeps
them. Saved economy preferences are unchanged, so the custom Tab list, sidebar hiding
and quiet command replies keep their settings.

### Sunrise native callbacks

Two retained native callbacks are retired: the commerce inventory override and the
single-player clickthrough path, which Sunrise never calls because single player uses
the same packet client as a server.

Typed chat commands are now read from the chat input on Enter: typed whispers go
through the outgoing translator, typed teleport, trust and `/claims` commands reach
their public handlers, auto-trust runs on the public path and `/claimborders` actions
work. The keypad Enter key is recognised.

### Sunrise-only removals

The Sunrise public API cannot replace four features, so the Sunrise build drops them:
chat validation-error capture, remote clickthrough, the villager trade click and
action-bar claim observations. Horizon keeps them.

### Sunrise chat capture

The client's own chat notices now reach the chat feed through a public chat hook, so the
three native chat capture callbacks are retired.

### Sunrise claim commands

A typed `/claim` or `/unclaim` updates the saved claim record once the server confirms
the chunk. Observed land from `/claim info` is not collected on Sunrise yet.

### Sunrise server cards and Tab list

The custom sidebar cards (FPS, TPS, online, playtime, balance and the richest players)
and the custom Tab list (pages, ping, friends first and friend distances) now draw on
Sunrise, together with the server tick rate. The cards stack beside the minimap.

### Sunrise 3D claim borders

Opt-in 3D claim borders for your own and friends' claims now draw on Sunrise. Inventory
search outlines come from the public item decorations and the visible menu slots.

### Sunrise inventory sorting

The sort, top-up, restock and move-all buttons, middle-click sorting and the sort editor
now work on Sunrise with the same saved settings. Clicks are ordinary pickups, checked
against the slot rules before they are sent and stopped if the contents change. Storage
buttons appear after you open a chest, barrel, shulker box, hopper, dispenser, dropper or
storage vehicle yourself, or after you allow a server menu in the editor.

### Sunrise ore highlight

The ore highlight now works on Sunrise in loaded chunks. Turn it on in the Experiments tab of
the J menu, choose the ores there and toggle it with the ore key. Seed-based prediction of
unloaded ores is not available on Sunrise.

### Sunrise package without native blockers

Features the public Sunrise API cannot carry are now off on Sunrise only: schematics, claim
observations from other players' land, the Seed Map, extra map layers and map art, map
waypoint editing and the native J menu screens. The public J menu, map, minimap and HUD stay.
The list is tracked in [issue #97](https://github.com/DraimCiDo/DraimHorizon/issues/97). Horizon is unchanged.
