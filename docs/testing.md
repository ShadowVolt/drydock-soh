# Testing

## Test fixtures

Some tests depend on external files that are not checked into git. Place them in `resources/` (gitignored) or override their paths via environment variables:

| Fixtures | Default path | Environment variable |
|---|---|---|
| Sample ships (such as `Normandy.SoH`) | `resources/` | `SOH_SAMPLES` |
| Archive blueprint designs | `resources/Shores-of-Hazeron-v.7b2/Blueprints` | `SOH_FIXTURES` |
| Game source trees | `resources/Shores-of-Hazeron-v.7b2` and `resources/OpenShoresMain` | — |

Most tests fail loudly with the missing filename when a fixture is absent; a few skip themselves with an explanation in their test name. Always check the skipped count after a run.

New fixture-based tests should load files through `tools/test/files.ts`, whose `itWith` helper fails when a required file is missing.

Bundled game textures and pictures live in the repository (see [Renders](library.md#renders)), so their tests always run.

## Running tests

Run these commands from the repository root:

| Command | Purpose |
|---|---|
| `npm test` | Runs unit tests across all Vitest projects: `repo`, `zlib-wasm`, `zstd-wasm`, `core-rs`, `tools`, `mcp`, and `app`. |
| `npm test -w @drydock-soh/tools` | Runs unit tests for a single package. |
| `npm run test:perf` | Runs app performance time budgets ([Time budgets](#time-budgets)). |
| `npm run test:smoke -w @drydock-soh/app` | Runs the Electron smoke test suite ([Smoke test](#smoke-test)). |
| `cargo test --workspace --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked` | Runs Rust crate unit tests across all four workspace crates (not invoked by any `npm` script). |

To target a single file or test name pattern, run `npx vitest` inside the package directory:

```bash
cd packages/tools
npx vitest run test/edits.test.ts
npx vitest run test/edits.test.ts -t "part of a name"
```

The `npm` test scripts invoke Vitest at low process priority with 4 workers (`tools/vitest-low.mjs`) to keep your workstation responsive. Pass `-- --maxWorkers=8` to override the worker count.

`vitest.config.ts` registers a `repo` project for `tools/test/**/*.test.ts`; `tools/test/` currently holds shared test helpers (no `*.test.ts` files).

### Interpreting results

A green exit code alone is not sufficient proof. Always inspect:

- **Executed test count** — confirm a filter didn't match zero tests.
- **Skipped test count** — check which fixtures were missing.
- **Active WASM module** — confirm TypeScript tests actually loaded your rebuilt module (see [Rust core](#rust-core)).

When reporting a test run, include the executed count, skipped count, commit hash, and WASM module tested.

## Rust core

The core engine is written in Rust and compiled to WebAssembly ([Core](core.md)). Four layers cover it:

- **Rust crate tests** (`cargo test`) exercise individual functions and rules directly in Rust.
- **`core-rs` Vitest project** validates the WASM module, loader, curated API, file formats, size checks, and polygon-fill pixel accuracy.
- **`tools`, `mcp`, and `app` Vitest projects** test user-facing behavior through the WASM module.
- **Smoke test** exercises the full Electron app end to end.

**Module under test.** TypeScript tests load the committed `packages/core-rs/core-rs.wasm` unless `SOH_CORE_WASM` points to another binary. Some tests also load `packages/core-rs/core-rs-harness.wasm`, which exposes extra comparison ops. After editing Rust code, build a [quick module](core.md#quick-module) and set `SOH_CORE_WASM`—otherwise TypeScript tests silently pass against the old committed binary.

| Check | Command |
|---|---|
| Compile check | `cargo check --workspace --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked` |
| Single Rust module | `cargo test -p drydock_engine --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked model::history` |
| Clippy lint | `cargo clippy --workspace --manifest-path packages/core-rs/rust/Cargo.toml --offline --locked --all-targets -- -D warnings` |
| MCP tools against custom WASM | `npm test -w @drydock-soh/tools` (with `SOH_CORE_WASM` set) |
| Full Electron app | `npm run test:smoke -w @drydock-soh/app` |

### Polygon fill

`packages/core-rs/test/fill.test.ts` compares the polygon fill and one-pixel pen rasterizer against stored reference pixels painted by the game client's Qt library. The reference data lives in `packages/core-rs/test/fixtures/fill-pixels.br` (see the test header for provenance). Because those reference pixels cannot be regenerated, do not alter the test shapes in `packages/core-rs/test/fill-shapes.ts`.

## Smoke test

The smoke test launches the built desktop app and drives it like a user. Build first:

```bash
npm run app:build
npm run test:smoke -w @drydock-soh/app
```

It runs whichever build you created last. When testing Rust changes, build a quick module, set `SOH_CORE_WASM`, rebuild the app, and keep `SOH_CORE_WASM` exported while running the smoke test.

| File in `packages/app/test/smoke` | Coverage |
|---|---|
| `app.smoke.test.ts` | Windows, files, edits, and app tools |
| `interior.smoke.test.ts` | Interior tab workflows |
| `panel-keys.smoke.test.ts` | Keyboard focus restoration after using panel controls |
| `platforms.smoke.test.ts` | Hull-interior room creation and platforms with independent gravity |
| `preview.smoke.test.ts` | Preview mode |
| `rooms-by-hand.smoke.test.ts` | Interactive pointer-and-key room building, undo, and Preview walkability |
| `view-probe.smoke.test.ts` | Standalone probe app (does not load the full built app) |

Filter by test-title substring (there is no `-t` flag, and filters do not match filenames):

```bash
npm run test:smoke -w @drydock-soh/app -- interior
npm run test:smoke -w @drydock-soh/app -- "surface paint"
```

Layer tests start with `surface paint` and `paint layers`; non-square image tests start with `surface sizes`.

| Environment variable | Effect |
|---|---|
| `DRYDOCK_SMOKE_RUNS=<1-8>` | Number of smoke-test worker runs executed in parallel by `packages/app/scripts/smoke.mjs` (default `4`). |
| `DRYDOCK_SMOKE_HIDDEN=1` | Runs windows offscreen with no taskbar entry, using synthetic focus and pointer input so your desktop stays undisturbed. `view-probe` tests require real focus and are skipped in hidden mode. |
| `DRYDOCK_SHOTS=<folder>` | Saves screenshots from supported smoke tests into `<folder>`. |
| `INTERIOR_SHOTS=<folder>` | Saves screenshots from interior, platforms, and rooms-by-hand smoke tests into `<folder>`. |
| `DRYDOCK_PARITY_GPU=1` | Enables the GPU half of the render parity check ([Parity check](parity-check.md)). |

Smoke tests launch the app with `DRYDOCK_CHECK_BUFFERS=1`, causing the document worker to log any message carrying slices from a larger shared buffer; any logged warning fails the test. You can also set this variable during manual runs.

## Systems, Finalize, and the game library

- The Systems end-to-end gate test (`systems-*-gate.test.ts` in `packages/tools/test/`) exercises complete user workflows through MCP tools on a freshly built ship: swapping bay and shield-station modules, undo/redo, save/reopen, checking `list_crew_roles` before and after walling off the helm from its berth, placing console and door props twice each from a temporary prop library (verifying ties, notes, checks, and crew rows), moving a turret's gun and gunner spot with `move_turret_piece`, and running Finalize. Each scenario runs in its own temporary directory.
- No test talks to the live game client. Library tests substitute a fake hook in a temporary directory (`packages/app/test/helpers/fake-hook.ts`).
- Systems tab smoke tests begin with `systems` and likewise use the fake hook when saving to the library.

## Time budgets

Performance budget tests (`*.perf.test.ts`) fail if an operation exceeds its time threshold. Run them on a cool, idle development machine against the release WASM module (quick modules are slower):

```bash
npm run test:perf                  # All suites, sequentially (one file at a time).
npm run test:perf -- sheet-view    # Single suite.
```

| File in `packages/app/test` | Benchmark |
|---|---|
| `box-through.perf.test.ts` | Box selection through 5,000 parts |
| `door-panel.perf.test.ts` | Initial values for the door panel |
| `interior-hover.perf.test.ts` | Pointer hover hit-testing over 200 rooms (4 ms frame budget) |
| `open-texture.perf.test.ts` | Open-texture view, strip lighting, and hit-testing on 45,000 triangles and 15 textures |
| `outliner-rows.perf.test.ts` | Outliner rows for 5,000 parts |
| `scene-outliner.perf.test.ts` | Unified Scene Outliner lazy expansion and row bounds on 5,000 parts / 500 rooms |
| `sheet-view.perf.test.ts` | Source view rendering and live opacity adjustments |
| `systems.perf.test.ts` | Systems panel query, Crew section update, and hovered module preview on the largest community designs |
| `wire.perf.test.ts` | Wireframe edge extraction for a 50,000-triangle part |

## Timeouts

Default test timeouts are 30 s in `tools`, `mcp`, and `app`, and 120 s in `core-rs`. If a test sits close to its limit and flakes under load, split it into smaller cases while keeping all assertions.
