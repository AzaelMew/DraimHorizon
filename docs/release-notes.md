## DraimHorizon 1.3.2 preparation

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
search outlines come only from the public item decorations, so items that a content mod
registers after DraimHorizon are not outlined. The full package still has 17 native
callbacks to replace; see `platforms/sunrise/dev-migration.md`.
