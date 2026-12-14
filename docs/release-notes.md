## DraimHorizon 1.0.1 preparation

The managed relay is deployed on port 9443 with verified TLS, signed authentication, encrypted bidirectional routing and realm isolation using ephemeral protocol clients. Targeted certificate renewal passed its simulation. Operator validation/rollback instructions are in `relay/DEPLOY-MANAGED.md`. Deployment archives include templates but exclude local environment files and certificate keys. Actual cross-client gameplay acceptance is still pending.

The Sunrise public adapter now includes a recorded GUI canvas, chat cards, account/server-scoped chat history, incoming translation and queued outgoing translation through the public host. Capture and reply handlers recheck the session before use. Translated text that begins a split packet with a slash stays chat text; it cannot execute as a command. Full package and launcher acceptance are still required.

Right-clicking the chat direction button opens the public translation-language editor. Closing it returns to the actual chat parent with its input preserved. Save applies the selected directions and source policy; Cancel or Escape discards the draft. Account/server changes also discard an open draft.

Both packages use `wss://relay-horizon.draimcido.net:9443/v1/relay` automatically after joining a game server, unless auto-connect was disabled. Network settings show connection status, retry, disconnect and auto-connect; players do not enter an address or token. Local identities, contacts, friendships and consent settings keep their existing storage. The former private relay settings file is retained for rollback and its credentials are not forwarded. Private Shared DeepL fallback is disabled; personal DeepL keys remain usable.

The shared session-host boundary separates relay identity, player-list reads and local notices from the concrete game receiver. Sunrise public ticks now drive relay auto-connect, transport events, friend consent and paced status delivery through the same controller as Horizon. Party, friend and waypoint commands have public executors. Account/server ownership is checked before command dispatch and before accepting a newly created transport. Public lifecycle events invalidate transient state on session changes.

Sunrise's public J menu has Friends, Requests, Find Player, Network and Chat pages. It supports sending, accepting and declining invitations, revoking friendship, relay retry/disconnect/auto-connect and chat translation preferences. A confirmation shows the selected player's code and sharing terms. Actions retain the displayed UUID/key and fail if the list, identity or account/server state changed. Search uses the public server list's maximum 80 rows; complete large-server discovery is still blocked. Other menu sections and feature-frame adapters remain in progress. Actual launcher and live friendship checks are still required.

Native package preflight now checks support-module destinations against the pinned SDK's actual gameplay files. It recognizes the split Sunrise gameplay crates and rejects obsolete destinations before invoking the native compiler.

Missing-hook diagnostics show same-name SDK candidates and explain explicit SDK refusals. A candidate is not an automatic replacement: its signature and behavior still require verification.

This is preparation work, not an installable public release. The Sunrise adapter still has unsupported native targets and obsolete module destinations. The refreshed Horizon Nightly pin `7ec3f5b` requires SDK validation and staged compilation before release. See `platforms/sunrise/dev-migration.md` for the current blockers.
