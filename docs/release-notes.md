## DraimHorizon 1.0.1 preparation

The first shared session-host boundary separates relay identity, player-list reads and local notices from the concrete game receiver. Sunrise's public tick and level-unload events now invalidate transient hand-render state across account/server changes. Public API compilation has its own CI check; full social/menu dispatch migration is still pending.

Native package preflight now checks support-module destinations against the pinned SDK's actual gameplay files. It recognizes the split Sunrise gameplay crates and rejects obsolete destinations before invoking the native compiler.

Missing-hook diagnostics show same-name SDK candidates and explain explicit SDK refusals. A candidate is not an automatic replacement: its signature and behavior still require verification.

This is preparation work, not an installable public release. The Sunrise adapter still has unsupported native targets and obsolete module destinations. The refreshed Horizon Nightly pin `7ec3f5b` requires SDK validation and staged compilation before release. See `platforms/sunrise/dev-migration.md` for the current blockers.
