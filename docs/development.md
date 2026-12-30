# Build and change Drydock

This page is for persons who build Drydock from its source or change it. To use Drydock, start with the [README](../README.md).

## Build and start the app

You must have Node 22 or newer.

```bash
npm ci                 # Install dependencies.
npm run app            # Build the app and open it. Pass a .SoH path to open a design directly.
npm run app:build      # Build the app only.
npm run typecheck      # Type-check all workspaces.
```

If a sibling checkout of [ShadowVolt/drydock-mods](https://github.com/ShadowVolt/drydock-mods) is present at `../drydock-mods` or `../w2-mods-outline` (or pointed to by `DRYDOCK_MODS_REPO`), `npm run app:build` also runs:

- `packages/app/scripts/bundle-mod-docs.mjs` — syncs the offline Mod Authoring Guide (`README.md` + `docs/*.md`) into `packages/app/resources/mod-docs/` and `dist/about/mod-docs/`.
- `packages/app/scripts/bundle-mod-loader.mjs` — copies `drydockmods.dll` and `libdrydockmods.so` from `hook/build/plugins/generic/` into `packages/app/resources/mod-loader/` (gitignored) and `dist/mod-loader/`, writing `loader.json` with the app version, API version (`[1, 2]`), and SHA-256 hashes.

When no sibling mods repo is present, both scripts skip source sync gracefully so standalone builds still succeed (reusing committed `packages/app/resources/mod-docs/` and `packages/app/mods/`).

The repository has the core as a finished WebAssembly module. You need the Rust tools only if you change the core. Refer to [Build the core](core.md#build-the-core).

The repository contains the textures and pictures of the game, in `packages/core-rs/assets/textures` and `packages/core-rs/assets/pictures`. They add approximately 40 MB to a clone.

## Tests

```bash
npm test                                   # The unit tests of all the packages.
npm run test:perf                          # The time budgets of the app.
npm run test:smoke -w @drydock-soh/app     # The smoke test. Build the app first.
```

Some tests use the game source or sample designs. These tests look for them in `resources/`. This folder is not in the repository. If a file is not there, its tests fail, and the message tells which file is missing. For more data, refer to [Testing](testing.md).

## Packages for Windows and Linux

```bash
npm run dist:win -w @drydock-soh/app       # Windows: an installer and a .zip
npm run dist:linux -w @drydock-soh/app     # Linux: an AppImage and a .tar.gz
```

The files go in `packages/app/release/`:

| File | Description |
|---|---|
| `Drydock-<version>-setup.exe` | The Windows installer. It installs for one user, without an administrator. The first time it asks for the folder, and offers `%LOCALAPPDATA%\Programs\drydock`. An update stays in that folder. For a silent install, use `/S /D=<folder>` |
| `Drydock-<version>-win.zip` | The same app without an installer |
| `Drydock-<version>-linux.AppImage` | The Linux app in one file |
| `Drydock-<version>-linux.tar.gz` | The same app as a folder |
| `Drydock.mcpb` | The extension for the Claude desktop app (`dist:win` only) |

- Make each package on its own operating system.
- Use a checkout with its own `npm ci`, and let the install scripts run. On Linux, one of them compiles `node-pty`, which the Claude pane uses.
- The packages are not signed. If electron-builder looks for a signing certificate, set `CSC_IDENTITY_AUTO_DISCOVERY=false`.
- At the first build of an installer, electron-builder gets NSIS from GitHub.
- The installer script is our own, `packages/app/build/installer.nsi`. Do not use a macro from the templates of electron-builder in it: they put a plug-in with an LGPL license in the installer.

## Release files

`packages/app/scripts/release.mjs` makes the files of a release. It uploads nothing.

```bash
cd packages/app
node scripts/release.mjs package              # The packages of this system. It refuses changes that are not committed.
node scripts/release.mjs files --key <file>   # The checksums, the list of the newest version and their signatures.
node scripts/release.mjs new-key --to <file>  # A new signing key. Only the owner of the project does this.
```

Put the packages of the two systems in one `release` folder before you use `files`. Also copy the file `packaged-<system>.json`, which `package` writes. Set `DRYDOCK_MODS_REPO` when running `package` on both Windows and Linux so both installers bundle `drydockmods.dll` and `libdrydockmods.so` in `dist/mod-loader/`. `files` refuses a package that `package` did not build from the same commit, with the same `RELEASES` and `UPDATE_KEY`. If not, the script could sign an app that can never update itself. To try updates with a server on your own computer, add `--try`. Keep the key outside of all repositories. The script refuses a key that is in one.

`SHA256SUMS` has a signature too, `SHA256SUMS.sig`. The updater does not use it. It is for persons who download a `.zip` or `.tar.gz` file. To examine it with OpenSSL 3, put the text of `UPDATE_KEY` in the file `key.txt`:

```bash
base64 -d key.txt > key.der
base64 -d SHA256SUMS.sig > sums.sig
openssl pkeyutl -verify -rawin -pubin -keyform DER -inkey key.der -in SHA256SUMS -sigfile sums.sig
sha256sum --check --ignore-missing SHA256SUMS
```

The app gets the list and its signature from the address in `RELEASES`, and examines them with the key in `UPDATE_KEY`. Both are in `packages/app/src/main/update.ts`. While `RELEASES` is empty, the app asks nothing. For what the user sees, refer to [Privacy](../README.md#download).

## Claude from a checkout

To connect Claude Code to the app:

1. Open Drydock.
2. Select Help › Connect AI Assistant….
3. Do the steps in the dialog box.

To use Claude on design files without the app, add the standalone server:

```bash
claude mcp add drydock-files -- node <path to checkout>/packages/mcp/bin/drydock-mcp.mjs --root <your ship project folder>
```

Use only one server in a session. The two servers have the same tools. For more, refer to [Claude tools](claude-tools.md).

## Repository layout

| Path | Description |
|---|---|
| `packages/core-rs` | The core library, in Rust, built to WebAssembly. The other packages use its curated API (`packages/core-rs/src/api`). The textures, pictures, icons, models, bodies and fonts are in `packages/core-rs/assets`. |
| `packages/app` | The Electron desktop app, including bundled signed kit mods (`packages/app/mods/`), synced mod authoring docs (`packages/app/resources/mod-docs/`), and gitignored staged loader binaries (`packages/app/resources/mod-loader/`). |
| `packages/tools` | The Claude tools, which the app and the MCP server use, and the `soh` command line. |
| `packages/mcp` | The standalone MCP server (`drydock-files`). |
| `packages/zlib-wasm`, `packages/zstd-wasm` | The compressors of the game, built to WebAssembly. |
| `docs/` | User guides, modding guides, and developer documentation ([index](README.md)). |

## Known limits

- The first change to Wireframe calculates the edges of all parts in the background. This takes about half a second for a part of 50,000 triangles. The calls of Claude and the previews of tools wait for it. Drydock keeps the edges until a part changes.
- Usually each tab has its own renderer. When memory is short, Electron can put tabs in one renderer. A crash then reloads all the tabs in it.
- The background worker completes each preview that it starts, for example Subdivide at level 4 on a large part. A newer request replaces only the request that waits. The calls of Claude wait behind the preview.
- The refusals of the fillet show their words, but no Use button.

## Developer pages

- [Core](core.md): how the core in Rust and the app work together, and how to build the core.
- [Add to the core](add-to-the-core.md): how to add a function, an edit or a check.
- [Core library](library.md): the checks, the import, the hull tools and the `soh` command line.
- [Testing](testing.md): the test groups.
- [Parity check](parity-check.md): the render parity check in the smoke test of the app.

## Licenses

- The code of this project is under the MIT license. Refer to [LICENSE](../LICENSE).
- Some parts of the core (`packages/core-rs`), the app and the tools are ported from the Shores of Hazeron source. These parts also have the Shores of Hazeron License.
- Some mathematical functions of the core are ported from LLVM libc, CORE-MATH and V8, under their own licenses.
- `packages/zstd-wasm` holds zstd, under the BSD 3-Clause license. `packages/zlib-wasm` holds zlib, and the core holds zlib-rs, under the zlib license. The core also holds zune-jpeg and zune-core, under the MIT, Apache 2.0 or zlib license.
- The fonts in `packages/core-rs/assets/fonts` are under the SIL Open Font License 1.1.
- The library textures, pictures, models and bodies in `packages/core-rs/assets` are copies of the files in the official Shores of Hazeron repository. They are not changed. They are under the license of that repository. A copy of that license is with them.
- Drydock's furniture set (`packages/core-rs/assets/furniture`) is under CC0 1.0.
- The general icons of the app are from Lucide, under the ISC license. Some of these icons are from Feather, under the MIT license. The icons and their license are in `packages/app/src/renderer/icons`.
- Bundled OpenShores mod loader binaries and signed kit mods from [ShadowVolt/drydock-mods](https://github.com/ShadowVolt/drydock-mods) include MinHook and HDE 32/64 under the BSD 2-Clause license; see section 17 of [NOTICE](../NOTICE).

For all the details and the full notices, refer to [NOTICE](../NOTICE).

If you add a dependency, the build examines its license. The build stops if the license is not on the list in `packages/app/scripts/third-party-notices.ts`.
