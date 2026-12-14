# DraimHorizon

Maps, friends, chat, trading tools and automation for Horizon SMP, with native packages for **Horizon** and **Sunrise**.

Open the mod menu with **J**. Use **M** for the map, **B** for trading tools and **X** for a waypoint.

[Published releases](https://github.com/DraimCiDo/DraimHorizon/releases) · [Feature guide](docs/features.md) · [Changelog](CHANGELOG.md) · [Report a problem](https://github.com/DraimCiDo/DraimHorizon/issues)

## Preparing 1.0.1

The public release is being prepared in [PR #94](https://github.com/DraimCiDo/DraimHorizon/pull/94). The branch targets the following exact game builds.

| Client | Target | Package | Verification so far |
| --- | --- | --- | --- |
| Horizon | Official Nightly `7ec3f5b46c2cd06bff377e8080bffef3e7edff19` | `.hmod` | Refreshed pin; SDK validation and staged compilation are pending. The previous Nightly `f1bb66f` accepted 77 hooks and compiled with the mod applied. |
| Sunrise | Dev `814d486a73389a36d02a4e5b1e04e43edd13a439` | `.smod` | The public API crate compiles and passes 32 tests in CI, including session boundaries. The complete package still needs migration to the Dev gameplay crates and hooks. |

Both packages are derived from the same mod sources. Before publication, CI compares the pins in `compatibility.json` with the latest official Horizon Nightly and latest published Sunrise Dev. A client update requires a package validated for that build.

The release checklist also covers the project's relay, the Friends interface, installation and upgrade tests, and the Sunrise listing. This branch uses the managed endpoint automatically; production availability and complete cross-client operation still need verification.

## Install a published version

1. Open a release and read its supported game build. Choose Horizon's `.hmod` or Sunrise's `.smod`.
2. In your launcher, use **Mods → Add from GitHub** with that release's link. Use **Discover** for a Sunrise release once it has been approved and listed.
3. Rebuild native mods in the launcher, then start the matching game build.
4. Join your server and press **J**. The launcher can rebind the mod's controls.

The release notes specify the game revision and installation requirements for that version. A launcher building a native mod can take several minutes on first install.

## What you can do

- Explore with the live minimap, saved world map, waypoints and Seed Map.
- Connect with friends, exchange positions and share map information through the relay.
- Read chat with filtering, translation, history and important-player colors.
- Browse trading tools, search inventory items and preview shulker contents.
- Use navigation, farming, construction and schematic tools from the mod menu.

The detailed guide includes illustrated controls and feature-specific limits. Gameplay actions remain subject to server permissions and rules. Experimental features require an explicit choice in the menu.

![In-game chat with language badges and message cards](docs/showcase/chat-normal.png)

[Features and controls](docs/features.md) · [Navigation](docs/navigation.md) · [Construction](docs/construction.md) · [Farming and schematics](docs/automation.md) · [Chat translation](docs/chat-translation.md)

## Friends and relay

Open **J → Friends** to manage friends. Compatible clients automatically use the project-operated `wss://relay-horizon.draimcido.net:9443/v1/relay` after joining a game server, unless auto-connect was disabled. **J → Settings → Network** shows connection status, retry, disconnect and auto-connect controls. No address or access token is required from players.

Relay peer identities use local cryptographic keys. Nicknames and UUIDs in relay certificates are self-claimed. A changed key is blocked until you verify and re-add the friend; matching account metadata does not transfer trust. Verify a new friend's key code through a trusted channel. Review the recipient and sharing settings before exchanging data.

Party message contents are end-to-end encrypted. The operator can observe connection metadata, including IP addresses, peer identities, realms and traffic destinations. The current service keeps presence and queues in memory. A restart clears those queues and clients reconnect automatically.

The former private-relay Shared DeepL fallback is disabled for this migration. Personal DeepL keys remain local and usable. Existing private relay settings, including their token, stay in the original file for rollback and are not sent to the managed endpoint. Relay identity files, contacts, friendships and sharing preferences retain their existing paths and formats.

[Relay operation and data handling](relay/README.md) · [Protocol](relay/PROTOCOL.md)

## Update and keep your data

Version 1.0.0 uses `draimhorizon` for launcher settings and data. On first access, it moves the legacy `claim_borders` directory when the new directory is absent. If both directories exist, it uses `draimhorizon` and leaves the older directory available. Shared config files, including relay identities, contacts and friend lists, remain under `config/claim_borders`.

For an installation from before 0.25.0, remove the old `claim_borders` mod entry in the launcher and install DraimHorizon. Launcher activation and custom bindings may need setting again. Back up your instance's config and mod data before updating.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| The launcher refuses the package or native build fails | Confirm the package matches your exact game build. Include the native build log in your report. |
| The mod menu does not open | Confirm the mod is enabled, join a world and check the menu key binding. |
| A friend is unavailable | Check relay status under J → Settings → Network, mutual acceptance and that both players are on the intended game server. Retry after an outage. |
| Relay connection was interrupted | Read the status in Network settings. The client retries automatically. |
| Settings appear different after an upgrade | Check whether both launcher data directories exist. Include the previous mod version in your report. |

Report the mod version, client name, game build, operating system and steps to reproduce. Remove tokens, provider keys and private player data from attached logs.

## Development

The shared mod sources are in `mixins/draimhorizon`. Platform adapters live in `platforms/horizon` and `platforms/sunrise`.

```sh
python tools/compatibility.py --strict-sunrise
python tools/version.py check
python tools/package_flat.py horizon
python tools/package_flat.py sunrise
```

Generated packages are written to `target/`. SDK checks and source staging are documented in the platform guides.

[Horizon adapter](platforms/horizon/README.md) · [Sunrise adapter](platforms/sunrise/README.md) · [Development checks](docs/development.md)
