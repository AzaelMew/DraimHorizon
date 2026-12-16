## DraimHorizon 1.3.2 preparation

### Sunrise without /ah and /market

The Sunrise build no longer includes the market tools: the economy book, background
market queries, the commerce screen, the market HUD and the Trades key. Horizon keeps
them. Saved economy preferences are unchanged, so the custom Tab list, sidebar hiding
and quiet command replies keep their settings.

### Sunrise native callbacks

Two retained native callbacks are retired: the commerce inventory override and the
single-player clickthrough path, which Sunrise never calls because single player uses
the same packet client as a server. The full package still has 30 native callbacks to
replace; see `platforms/sunrise/dev-migration.md`.
