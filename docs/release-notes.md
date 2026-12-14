## DraimHorizon 1.0.1 preparation

The managed relay deployment candidate includes isolated Compose/TLS configuration on port 9443 and operator validation/rollback instructions in `relay/DEPLOY-MANAGED.md`. It has not been deployed to the owner's host. Deployment archives include templates but exclude local environment files and certificate keys.

Both packages use `wss://relay-horizon.draimcido.net:9443/v1/relay` automatically after joining a game server, unless auto-connect was disabled. Network settings show connection status, retry, disconnect and auto-connect; players do not enter an address or token. Local identities, contacts, friendships and consent settings keep their existing storage. The former private relay settings file is retained for rollback and its credentials are not forwarded. Private Shared DeepL fallback is disabled; personal DeepL keys remain usable.

The first shared session-host boundary separates relay identity, player-list reads and local notices from the concrete game receiver. Sunrise's public tick and level-unload events now invalidate transient hand-render state across account/server changes. Public API compilation has its own CI check; full social/menu dispatch migration is still pending.

Native package preflight now checks support-module destinations against the pinned SDK's actual gameplay files. It recognizes the split Sunrise gameplay crates and rejects obsolete destinations before invoking the native compiler.

Missing-hook diagnostics show same-name SDK candidates and explain explicit SDK refusals. A candidate is not an automatic replacement: its signature and behavior still require verification.

This is preparation work, not an installable public release. The Sunrise adapter still has unsupported native targets and obsolete module destinations. The refreshed Horizon Nightly pin `7ec3f5b` requires SDK validation and staged compilation before release. See `platforms/sunrise/dev-migration.md` for the current blockers.
