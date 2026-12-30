# Build and Change Drydock

This guide is for contributors building Drydock from source or modifying its code. If you just want to use the app, start with the [README](../README.md).

## Build and start the app

Requires Node.js 22 or newer.

```bash
npm ci                 # Install dependencies.
npm run app            # Build and launch the app. Pass a .SoH path to open a design directly.
npm run app:build      # Build the app without launching it.
npm run typecheck      # Type-check all workspaces.
```

If you have a sibling checkout of [ShadowVolt/drydock-mods](https://github.com/ShadowVolt/drydock-mods) at ../drydock-mods (or configured via `DRYDOCK_MODS_REPO`), `npm run app:build` also runs two sync scripts:

- `packages/app/scripts/bundle-mod-docs.mjs` — syncs the offline Mod Authoring Guide (`README.md` and `docs/*.md`) into the bundled mod-docs folder under `packages/app/` and `dist/about/mod-docs/`.
- `packages/app/scripts/bundle-mod-loader.mjs` — copies `drydockmods.dll` and `libdrydockmods.so` from `hook/build/plugins/generic/` into the gitignored staged mod-loader folder under `packages/app/` and `dist/mod-loader/`, writing the loader.json metadata sidecar with the app version, API version (`[1, 3]`), and SHA-256 hashes.

When no sibling mods repository is present, both scripts skip source syncing gracefully so standalone builds still succeed using the committed mod docs and `packages/app/mods/`.

The repository includes the prebuilt Rust core WebAssembly modules (~69 MiB total: `core-rs.wasm` and `core-rs-harness.wasm`). You only need the Rust toolchain if you edit the core itself; see [Build the core](core.md#build-the-core). Core package scripts include `npm run build:local -w @drydock-soh/core-rs` (`node build/local.mjs`) and `npm run embed -w @drydock-soh/core-rs` (`node build/embed.mjs`).

Bundled assets in `packages/core-rs/assets/` total roughly 111 MiB (`bodies` ~70.5 MiB, `textures` ~31.6 MiB, `pictures` ~6.4 MiB, plus `fonts`, `models`, `icons`, and `furniture` ~2.7 MiB), alongside the ~69 MiB of committed WASM binaries.

## Tests

```bash
npm test                                   # Unit tests across all packages.
npm run test:perf                          # App performance time budgets.
npm run test:smoke -w @drydock-soh/app     # Electron smoke test (build the app first).
```

Some tests require the game source or sample ship designs, which they look for under `resources/`. That directory is not committed to the repository. If a required file is missing, the test fails with a message naming the file. See [Testing](testing.md) for setup details.

## Packaging for Windows and Linux

```bash
npm run dist:win -w @drydock-soh/app              # Windows installer and .zip
npm run dist:linux -w @drydock-soh/app            # Linux AppImage and .tar.gz
npm run dist:linux:appimage -w @drydock-soh/app   # Linux AppImage only
```

Packaged artifacts are written to `packages/app/release/`:

| File | Description |
|---|---|
| `Drydock-<version>-setup.exe` | Per-user Windows installer (no administrator required). Prompts for an install folder on first install (defaulting to `%LOCALAPPDATA%\Programs\drydock`) and reuses it on updates. Supports silent install via `/S /D=<folder>`. |
| `Drydock-<version>-win.zip` | Portable Windows archive (same app without an installer). |
| `Drydock-<version>-linux.AppImage` | Single-file Linux AppImage. |
| `Drydock-<version>-linux.tar.gz` | Portable Linux tarball. |
| `Drydock.mcpb` | Claude Desktop extension bundle (`dist:win` only; intermediate output lives under `packages/app/dist/`). |

Build notes:

- Build each platform package on its native operating system.
- Use a dedicated checkout with a clean `npm ci` and allow install scripts to run. On Linux, native compilation builds `node-pty` for the integrated Claude pane.
- Packages are unsigned. If `electron-builder` searches for a signing certificate, set `CSC_IDENTITY_AUTO_DISCOVERY=false`.
- The first installer build downloads NSIS from GitHub.
- `packages/app/build/installer.nsi` is a custom NSIS script. Avoid using macros from `electron-builder` templates, because they pull in an LGPL-licensed plugin.

## Release files

`packages/app/scripts/release.mjs` (also wrapped by `npm run release:files -w @drydock-soh/app`) generates release artifacts and checksums locally without uploading anything.

```bash
cd packages/app
node scripts/release.mjs package              # Build packages for the current OS (rejects uncommitted changes).
node scripts/release.mjs files --key <file>   # Generate checksums, latest-version manifest, and signatures.
node scripts/release.mjs new-key --to <file>  # Generate a new signing key (project owner only).
```

Before running `files`, copy both operating systems' packages and their `packaged-<system>.json` manifests into a single `release` directory. Set `DRYDOCK_MODS_REPO` when running `package` on both Windows and Linux so both bundles include `drydockmods.dll` and `libdrydockmods.so` in `dist/mod-loader/`.

`files` rejects any package not produced by `package` from the same commit, `RELEASES` URL, and `UPDATE_KEY` to prevent signing builds that cannot auto-update. Pass `--try` when testing updates against a local server. Store the signing key outside all git repositories—the script refuses keys located inside a repo.

`files` also produces `SHA256SUMS.sig` alongside `SHA256SUMS`. The in-app updater does not use it, but users downloading `.zip` or `.tar.gz` archives can verify downloads with OpenSSL 3 after saving the `UPDATE_KEY` string to `key.txt`:

```bash
base64 -d key.txt > key.der
base64 -d SHA256SUMS.sig > sums.sig
openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey key.der -in SHA256SUMS -sigfile sums.sig
sha256sum --check --ignore-missing SHA256SUMS
```

The updater fetches the manifest and signature from `RELEASES` and verifies them against `UPDATE_KEY` (both defined in `packages/app/src/main/update.ts`). When `RELEASES` is empty, the app makes no network requests. See [Download](../README.md#download) for user-facing privacy details.

## Connecting Claude from a checkout

To connect Claude Code to the running desktop app:

1. Launch Drydock.
2. Open **Help › Connect AI Assistant…**.
3. Follow the steps in the dialog.

To let Claude work directly on design files without running the app, register the standalone MCP server:

```bash
claude mcp add drydock-files -- node <path to checkout>/packages/mcp/bin/drydock-mcp.mjs --root <your ship project folder>
```

Enable only one server per session. The in-app `drydock` server exposes 311 unique tools (adding the launcher's startup tool, `get_selection`, the 4 mod authoring tools, and the 4 game library tools), whereas standalone `drydock-files` exposes 301 unique tools (the file and core tools plus `request_file_access`, omitting `get_selection`, the 4 mod authoring tools, the 4 game library tools, and the launcher's startup tool, and refusing `add_reference_from_url`). See [AI Assistant & MCP Tools](claude-tools.md) for the full reference.

## Repository layout

| Path | Description |
|---|---|
| `packages/core-rs` | Rust core library compiled to WebAssembly, exposing a curated TypeScript API at `packages/core-rs/src/api`. Game textures, pictures, icons, models, bodies, and fonts live in `packages/core-rs/assets`. |
| `packages/app` | Electron desktop app, including bundled signed kit mods (`packages/app/mods/`), the synced mod-docs folder, and the gitignored staged mod-loader folder. |
| `packages/tools` | Shared MCP tools (used by both the app and the standalone server) and the `soh` CLI. |
| `packages/mcp` | Standalone MCP server (`drydock-files`). |
| `packages/zlib-wasm`, `packages/zstd-wasm` | Game compression codecs compiled to WebAssembly. |
| `docs/` | User guides, modding guides, and developer documentation ([index](README.md)). |

## Known limits

- The first switch to Wireframe computes all part edges in the background (~0.5 seconds for a 50,000-triangle part). MCP calls and tool previews wait for this pass; edges stay cached until a part changes.
- Tabs normally run in separate renderer processes. Under memory pressure, Electron may share a renderer across tabs, so a crash reloads every tab in that renderer.
- Once the background worker starts a preview (for example, Subdivide at level 4 on a large part), it runs to completion. Newer requests only replace queued ones, and MCP calls wait behind the active preview.
- Fillet refusals display their explanatory message without a **Use** button.

## Developer docs

- [Core](core.md) — Rust/WebAssembly architecture, worker model, failure recovery, and core builds.
- [Add to the core](add-to-the-core.md) — step-by-step guide to adding edits, queries, and checks.
- [Core library](library.md) — checks, mesh import, hull tools, and the `soh` CLI.
- [Testing](testing.md) — test suites, fixtures, smoke tests, and time budgets.
- [Parity check](parity-check.md) — viewport-vs-core render parity verification.

## Licenses

- Drydock's original code is licensed under the MIT License ([LICENSE](../LICENSE)).
- Portions of `packages/core-rs`, `packages/app`, and `packages/tools` are ported from the Shores of Hazeron source and are also subject to the Shores of Hazeron License.
- Selected math routines in the core are ported from LLVM libc, CORE-MATH, and V8 under their respective licenses.
- `packages/zstd-wasm` bundles zstd (BSD 3-Clause). `packages/zlib-wasm` bundles zlib, and the core bundles zlib-rs (zlib License). The core also bundles zune-jpeg and zune-core (MIT, Apache 2.0, or zlib).
- Fonts in `packages/core-rs/assets/fonts` use the SIL Open Font License 1.1.
- Library textures, pictures, models, and bodies in `packages/core-rs/assets` are unmodified copies from the official Shores of Hazeron repository under that repository's license (included alongside the files).
- Drydock's furniture set (`packages/core-rs/assets/furniture`) is licensed under CC0 1.0.
- General UI icons come from Lucide (ISC), with some originating from Feather (MIT), documented in `packages/app/src/renderer/icons`.
- Bundled OpenShores mod loader binaries and signed kit mods from [ShadowVolt/drydock-mods](https://github.com/ShadowVolt/drydock-mods) include MinHook and HDE 32/64 under the BSD 2-Clause license; see section 17 of [NOTICE](../NOTICE).

See [NOTICE](../NOTICE) for full notices and attribution. Every build verifies newly added dependency licenses and fails if a license is not allow-listed in `packages/app/scripts/third-party-notices.ts`.
