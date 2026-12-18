# DraimHorizons agent instructions

Keep the public README and artwork in English.
Finish authorized tasks through verified artifacts and preserve unrelated work.
Use skills and subagents only when explicitly requested by the user.

## Start from current sources

- Check Git status, DraimHorizon remote main and release tags. Preserve local changes before updating.
- Read relevant symbols and bounded ranges with rg. Source and compatibility.json take precedence over old prose.
- This is a native Rust mod for Horizon. Bundle ID is draimhorizon. Distribution name is DraimHorizon. Version 1.0.0 uses the launcher ID for settings and launcher data. Keep the legacy claim_borders directory migration in data_storage.rs and the separate config/claim_borders storage for relay identity and relationships. Release artifacts: the flat `.hmod` (Horizon) and `.smod` (Sunrise) from `tools/package_flat.py horizon|sunrise`, each `tools/sunrise.py smod`'s project for that platform (`DRAIM_TARGET=horizon|sunrise`; the shared bundle is written against the older Horizon source and `platforms/<platform>` translates it). The `.hnmod` route was removed: current launchers refuse it. Sunrise publication is paused: release.yml builds, checks and publishes only the `.hmod`; `sunrise-compatibility.yml` stays available through workflow_dispatch.
- Always use the latest **official Horizon Nightly release**: https://github.com/horizon-rust/horizon/releases/tag/nightly. Never select Horizon main, a nightly/build branch or the stable releases/latest endpoint as the target. A Nightly can include selected PRs, so its source may differ from main.
- Resolve the official nightly tag to its full source commit SHA (peel annotated tags); keep that exact tested SHA and source hashes in compatibility.json with horizon_channel = nightly. Do not put a mutable tag or branch in horizon_revision.
- Before every task and release run python tools/compatibility.py. If the published Nightly differs, run python tools/compatibility.py --update --horizon PATH, refresh `platforms/horizon/targets.toml` (`DRAIM_TARGET=horizon python tools/sunrise.py freeze --sunrise TREE`), adapt the hooks, check the `.hmod` with `smod-check --fetch` and compile the real client with `DRAIM_TARGET=horizon python tools/sunrise.py stage --sunrise PATH --check`. Never publish with a stale Nightly pin or silently fall back to main. Keep the independent horizon-mixins pin verified too.
- Use the existing toolchain. Keep Windows file operations within checked paths, use -LiteralPath and UTF-8, and preserve system configuration.

## Navigation

| Path | Responsibility |
| --- | --- |
| Cargo.toml / Cargo.lock | Runtime crate and pinned dependencies |
| src/lib.rs | Pure modules shared by tests and native injection |
| mixins/draimhorizon/horizon-mixin.toml | Module wiring and hook definitions |
| mixins/draimhorizon/runtime.rs | Mod identity, version and verified claim state |
| client.rs / menu.rs / menu_view.rs | Client lifecycle, menu actions and rendering |
| chat_feed.rs / chat_view.rs / chat_archive.rs | Classification, layout and local history |
| relay_client/src/translation.rs / outgoing_view.rs | Background providers and signed outgoing chat |
| claim_map.rs / map_backend.rs / map_history.rs / map_view.rs | Minimap, explored map and persistence |
| seed_map.rs / seed_view.rs | Seed prediction, POIs and found markers |
| economy*.rs / inventory*.rs / waypoint*.rs | Trading, item tools and waypoints |
| relay/ | Independently deployed Python WebSocket service |
| tools/version.py | Synchronized mod version manager |
| tools/sunrise.py / tools/package_flat.py | Per-platform bundle generation (`DRAIM_TARGET`), source stage, SDK check and `.hmod`/`.smod` packaging |
| platforms/horizon, platforms/sunrise | Hook retargets, overlays and mod-crate entry per platform |
| tools/package_relay.py | Portable relay archive without secrets |
| .github/workflows/ | Runtime, native-client and publication checks |

Unprefixed Rust paths in the table are relative to mixins/draimhorizon/.

## Version every task

Every completed task that changes tracked content must increment the mod version,
including small fixes, README edits, AGENTS edits and build/configuration changes.
Increment once per task and keep that version while fixing its checks.
Combine changes under the highest applicable category.

The format is major.minor.patch.

| Change | Command | Example |
| --- | --- | --- |
| Fix, tuning, documentation or maintenance | python tools/version.py bump patch | 0.23.0 → 0.23.1 |
| New user-facing capability or substantial feature update | python tools/version.py bump minor | 0.23.1 → 0.24.0 |
| Major product release explicitly requested by the owner | python tools/version.py bump major | 0.24.0 → 1.0.0 |

- Start from the current remote release. Never reuse or move a published tag.
- The manager updates Cargo.toml, the root package in Cargo.lock, horizon-mixin.toml and runtime.rs together. Run python tools/version.py check before packaging.
- Add a concrete CHANGELOG.md entry and replace docs/release-notes.md with notes for this task. Preserve historical entries.
- Manifest versions, artifact names, release titles and the v<version> tag must agree.
- Relay service version is separate, in relay/dhrelay/__init__.py. Bump it when deployed relay behavior changes and update its healthcheck tests.
- `.github/workflows/auto-version.yml` raises the patch version of a same-repository pull request that did not change it, with a stub CHANGELOG entry and release note taken from the title. Replace the stub with concrete text; do not rely on it for minor or major changes.
- Bumping a version does not authorize commit, push, release or deployment. Perform those when requested. A release task includes monitoring CI and checking published assets.

## Icons

- All project interface and documentation pictograms must use official Lucide icons: https://lucide.dev/icons/.
- Reuse ui_style::Icon and tools/update_lucide.py; do not draw substitutes or use Unicode icon glyphs. Keep Lucide attribution with the bundle.
- Minecraft item textures, player heads and user images are content, not interface pictograms.

## Mod identity migration

- Version 0.25.0 changes launcher ID from claim_borders to draimhorizon. The official launcher filters updates by the old ID, so this upgrade requires removing the old mod and reinstalling from GitHub. Do not promise an in-place update across this rename.
- Keep native_setting/native_set_setting on SETTINGS_ID, use draim_data_dir for launcher data, and keep activation/screens/key registrations on ID. Version 1.0.0 moves the old launcher data directory on first access if the new one is absent. Custom bindings and activation state use the new ID and may need setting again.

## Implementation contracts

- Reuse existing types, entry points and patterns. Keep changes focused and readable. Add dependencies only for a concrete need.
- Keep network requests, disk scans and expensive generation off the render/game thread. Bound queues, timeouts, caches and geometry.
- Preserve old preferences, chat archives, waypoints and explored terrain. Recheck account/server/dimension identity before applying async results.
- Preserve signed chat and command behavior. Translation changes message text and must never execute a translated message as a command.
- Keep original text, detected source language and translation target separate. A language switch must not show a cached result for the wrong target.
- Cover RU/EN labels, settings, errors and tooltips. Preserve player names, commands, coordinates and user-authored content.
- Reserve badge/control space before wrapping or truncating. Check compact padding, multiline text, minimum GUI size, clipping, fading and click targets.
- Live minimap slices follow exact player height. Saved explored-map bands and Seed Map use their own cache policies.
- Keep 3D claim borders opt-in. Gameplay authority stays on the server.
- Treat sender names and UUID metadata as untrusted. Friendship and telemetry consent stay bound to pinned peer identities.
- Personal DeepL keys stay local. Shared keys stay on the relay. Keep credentials out of source, artifacts, logs, screenshots and diagnostics.
- Shared translation requires relay-token authentication and bounded requests. Translation text reaches the relay and provider. Party message routing remains encrypted.
- Never commit game assets, extracted upstream code, saves, build output, credentials or signing keys.

## Verification and delivery

- Rust changes require python tools/version.py check, cargo fmt --all --check, rustfmt --edition 2024 --check mixins/draimhorizon/*.rs, cargo clippy --workspace --all-targets --locked -- -D warnings and cargo test --workspace --locked.
- Add regression tests for meaningful behavior, not implementation duplication.
- Native adapters require applying official pinned mixins and checking the real Horizon client. Validate the legacy bundle with cargo horizon-mod check <artifact> --json, and the flat packages with the launchers' own package reader (tools/package_check).
- Relay changes require its Python tests and relevant integration checks. Exclude real .env files from deployment archives and use portable archive paths.
- README describes implemented behavior. Inspect rendered artwork for readable text and clipping. Identify diagrams and screenshots accurately.
- Check original command exit codes. Fix failures before publication. Repeat a passed check only after new changes or unresolved evidence.
- Distinguish unit tests, native compilation, provider smoke tests and live SMP checks. Report unavailable or unsuccessful checks.
- During authorized deployments, preserve .env, local Compose ports, TLS and client identities. Verify health and version afterwards.
- Finish with concise results, version, usable artifact/release link, checks and material limitations.

## Farming and schematics

- `farming.rs` defines crops; `schematic.rs` parses bounded NBT; `schematic_files.rs` performs background file/GZip work; `workshop_view.rs` coordinates jobs through existing navigation/mining/construction drivers.
- Preserve mature-only harvesting, seed checks, level farm routes, dry placement validation and server acknowledgement gates. Never silently demolish schematic conflicts or synthesize direct interaction packets.
- Keep disk/decompression work off game/render threads and recheck scope before applying worker results. Keep material requirements and NBT exclusions explicit.
- Native support modules cannot reference external include/path sources, even in cfg(test). Put binary fixture import tests in `tests/schematic_import.rs`; use the authored fixture generator and never add extracted game assets.

<!-- ai-rules:start -->
## Working rules

- Reply in the owner's language, minimal: result only, no narration, recap or filler.
- Code, commits, PRs and repo files are in English. Never write comments or docstrings in code.
- Read only what the task needs: search symbols with rg, read bounded ranges, skip vendored, build, generated and large asset files, and open no docs unrelated to the task.
- Code task: change code and its tests only. Docs task: change docs only.
- Smallest complete change: no refactors, extra features or unrequested abstractions.
- Never guess APIs, signatures or commands; verify them in the repository. Run the project's checks after changes, report only failures, never call unrun checks verified.
- Commits: author and committer `DraimCiDo <53317146+DraimCiDo@users.noreply.github.com>`, set in repository-local config only. No AI attribution, `Co-authored-by`, session links or "Generated with/by" lines in commits, PRs or comments; CI guard rejects them.
- Ask before: merge, release or deploy, destructive operations, new dependencies, schema or saved-data format changes.
<!-- ai-rules:end -->
