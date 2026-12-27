# Testing

## Test files

Some tests read files that are not in the repository. Put them in `resources/`, which git ignores, or name their folder in a variable:

| Files | Location | Variable |
|---|---|---|
| Sample ships, for example `Normandy.SoH` | `resources/` | `SOH_SAMPLES` |
| The designs of the game's source archive | `resources/Shores-of-Hazeron-v.7b2/Blueprints` | `SOH_FIXTURES` |
| The game's source | `resources/Shores-of-Hazeron-v.7b2` and `resources/OpenShoresMain` | None |

If a file is not there, most of the tests that need it fail, and the message gives the name of the file. Some tests skip themselves, and their name says why. Thus look at the number of skipped tests after a run.

A new test finds these files through `tools/test/files.ts`. Its `itWith` makes a test that fails if a file is missing.

The textures and pictures of the game are in the repository ([Renders](library.md#renders)), so their tests always run.

## Run the tests

Run these commands from the root of the repository.

| Command | Description |
|---|---|
| `npm test` | The unit tests of all the packages: the vitest projects `repo`, `zlib-wasm`, `zstd-wasm`, `core-rs`, `tools`, `mcp` and `app`. |
| `npm test -w @drydock-soh/tools` | The unit tests of one package. |
| `npm run test:perf` | The time budgets of the app ([Time budgets](#time-budgets)). |
| `npm run test:smoke -w @drydock-soh/app` | The app itself ([Smoke test](#smoke-test)). |
| `cargo test --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked` | The tests of the Rust crate. No `npm` command runs them. |

To run one file, or the tests with a text in their name, use `npx vitest` in the folder of the package:

```bash
cd packages/tools
npx vitest run test/edits.test.ts
npx vitest run test/edits.test.ts -t "part of a name"
```

The `npm` commands run vitest at a low priority with 4 workers (`tools/vitest-low.mjs`), so that you can continue to use the computer. If you add `-- --maxWorkers=8`, that number replaces the 4.

The `repo` project is in `tools/test`. It examines the repository itself: the citations of the game's source.

### Read the counts

**Green runs.** A green run is not a proof by itself. Look at these things:

- **Number of tests.** A filter can match nothing.
- **Number of skipped tests**, and the names of the files that were missing.
- **Module.** The tests can run on a module that does not have your change. Refer to [Rust core](#rust-core).

When you report a run, give the number of tests that ran and that were skipped, the commit and the module.

## Rust core

The core is written in Rust and compiled to a WebAssembly module ([Core](core.md)). These tests look at it:

- **Crate tests** (`cargo test`) test one function or one rule in Rust.
- **`core-rs` project.** It tests the module, its loader and its api. It also holds the tests that compare the core with the game: the formats of the files, the size check, and the pixels of the polygon fill.
- **`tools`, `mcp` and `app` projects.** They test what a user gets. They run on the module.
- **Smoke test.** It runs the app.

**Module under test.** The tests in TypeScript use the committed module, `packages/core-rs/core-rs.wasm`, or the file that `SOH_CORE_WASM` names. Some tests also use `packages/core-rs/core-rs-harness.wasm`, a second module with more ops for tests. If you changed the Rust code, first build [a quick module](core.md#quick-module). If you do not, the tests test the old code and pass.

| Check | Command |
|---|---|
| Compilation of the Rust code | `cargo check --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked` |
| Tests of one Rust file | `cargo test --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked model::history` |
| Lint | `cargo clippy --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked --all-targets -- -D warnings` |
| Claude's tools on your module | `npm test -w @drydock-soh/tools`, with `SOH_CORE_WASM` |
| The app, with its windows and files | `npm run test:smoke -w @drydock-soh/app` |

### Polygon fill

`packages/core-rs/test/fill.test.ts` compares the polygon fill and the one-pixel pen with stored pixels, and with images that the Qt library in the game client painted. `packages/core-rs/test/fixtures/fill-pixels.br` has the stored pixels. The top of the test tells where they come from. They cannot be made again, so do not change the shapes in `packages/core-rs/test/fill-shapes.ts`.

## Smoke test

The smoke test opens the built app and uses it as a user does. Build the app first:

```bash
npm run app:build
npm run test:smoke -w @drydock-soh/app
```

It runs the app that you built last. Thus, after a change in the Rust code, build a quick module, set `SOH_CORE_WASM`, build the app again, and keep the variable set for the test.

| File in `packages/app/test/smoke` | Description |
|---|---|
| `app.smoke.test.ts` | The windows, the files, the edits and the tools of the app. |
| `interior.smoke.test.ts` | The Interior tab. |
| `panel-keys.smoke.test.ts` | Who has the keys after a control of a panel was used. |
| `preview.smoke.test.ts` | Preview. |
| `view-probe.smoke.test.ts` | A small probe app. It does not use the built app. |

To run one file, give a part of its name. To run some cases only, give a part of their names:

```bash
npm run test:smoke -w @drydock-soh/app -- interior
npm run test:smoke -w @drydock-soh/app -- -t "surface paint"
```

The cases for layers start with `surface paint` and `paint layers`. The case for images that are not square starts with `surface sizes`.

| Variable | Description |
|---|---|
| `DRYDOCK_SMOKE_HIDDEN=1` | The windows open and draw as always, but you cannot see them, and they do not show in the taskbar. They take neither the focus nor the mouse of the PC: the test uses a replacement for the two. The cases of `view-probe` need the real focus, so a hidden run skips them. |
| `DRYDOCK_SHOTS=<folder>` | Many cases put their screenshots in this folder. |
| `DRYDOCK_PARITY_GPU=1` | The GPU part of the render parity check ([Parity check](parity-check.md)). |

The smoke test starts the app with `DRYDOCK_CHECK_BUFFERS=1`. The document worker then logs each event that it sends with bytes from a larger shared buffer, and the test fails if the log has such a line. You can also set this variable when you start the app yourself.

## Systems, Finalize and the game library

- `packages/tools/test/systems-s2-gate.test.ts` is the gate for the first part of Systems S2. It does the jobs of a user through the tools that Claude has, on a ship that it builds. It swaps the module of a bay and of a shield station, does undo and redo, saves and opens the design again. It reads `list_crew_roles` before and after a barrier walls off the helm from its berth. It places a console prop and a door prop two times each, from a prop library that it writes, and examines the ties, the notes, the checks and the crew rows. It moves the gun of a turret and then the gunner's place with `move_turret_piece`. It finalizes the ship with its turret and its props. Each job works in its own temporary folder.
- No test communicates with the game. The library tests use a fake library hook in a temporary folder (`packages/app/test/helpers/fake-hook.ts`).
- The app's smoke test has cases for the Systems tab. Their names start with `systems`. When a smoke case saves to the library, it also uses the fake hook.

## Time budgets

A time budget (`*.perf.test.ts`) fails when an operation takes more than its limit. Run the budgets on the main machine, when it is cool and does nothing else, with the release module: a quick module is slower.

```bash
npm run test:perf                  # All, one file at a time.
npm run test:perf -- sheet-view    # One file.
```

| File in `packages/app/test` | Description |
|---|---|
| `box-through.perf.test.ts` | Box select through 5,000 parts. |
| `door-panel.perf.test.ts` | The start values of the door panel. |
| `outliner-rows.perf.test.ts` | The rows of the Outliner for 5,000 parts. |
| `sheet-view.perf.test.ts` | The Source view, and the view while the opacity changes. |
| `systems.perf.test.ts` | The Systems answer, the Crew section after it, and the preview of a module under the pointer, on the largest community designs. |
| `wire.perf.test.ts` | The wireframe of a part with 50,000 triangles. |

## Long tests

A test has a time limit: 30 s in `tools`, `mcp` and `app`, and 120 s in `core-rs`. A test near its limit fails when the computer is busy. Divide such a test into more cases, and keep all its checks.
