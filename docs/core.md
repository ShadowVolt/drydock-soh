# Core

The core is the engine behind Drydock. Written in Rust and compiled to WebAssembly, it parses and writes `.SoH` files, stores the open design and undo history, executes edits, runs checks, and renders previews.

This page covers how the core integrates with the app, how it handles refusals and failures, and how to build it. To extend the core, see [Add to the core](add-to-the-core.md). To run its tests, see [Testing](testing.md#rust-core). To call it from scripts or the CLI, see [Core library](library.md).

## Architecture and languages

| Component | Language | Location |
|---|---|---|
| Core engine: file format, document and undo history, companion data, edits, geometry, checks, textures, rendering, import/export | Rust (4-crate workspace in `packages/core-rs/rust/Cargo.toml`: root `drydock_core` plus `crates/js`, `crates/engine`, `crates/preview`) | `packages/core-rs/rust/src/` |
| FFI boundary: module exports and the only allowed `unsafe` code | Rust | `packages/core-rs/rust/src/boundary.rs` |
| WASM loader and binary wire protocol | TypeScript | `packages/core-rs/src/loader.ts`, `packages/core-rs/src/wire.ts` |
| Curated API used by the app, tools, and scripts | TypeScript (over WASM) | `packages/core-rs/src/api/` |
| Desktop app: windows, viewport, panels, file dialogs | TypeScript | `packages/app` |
| MCP tools and the `soh` CLI | TypeScript | `packages/tools` |
| Standalone MCP server | TypeScript | `packages/mcp` |

Shared API constants—such as limits and guide text—live in TypeScript (`packages/core-rs/src/api/constants.ts`, `packages/core-rs/src/api/tables.ts`) so UI pages can read them before loading WASM. `packages/core-rs/test/api-constants.test.ts` checks that constants duplicated in Rust match exactly.

## Process, workers, and WASM instances

Each app tab runs three isolated WebAssembly instances, each using separate linear memory:

| Host | State | Responsibility |
|---|---|---|
| Document worker (`packages/app/src/worker/doc-worker.ts`) | Authoritative document: design, companion data, and undo history | Applies edits, undo/redo, MCP tool calls, and save begin/commit steps |
| Renderer page (`packages/app/src/renderer/worker-host.ts`) | Mirror copy of the design | Draws the viewport and answers local queries such as picking |
| Check worker (`packages/app/src/worker/check-worker.ts`) | Mirror copy of the design | Runs design checks |

**Single document owner.** Only the document worker mutates the document:

1. The renderer or Claude requests an edit from the document worker.
2. The worker's core executes the edit and emits a change record plus a compact binary patch containing only what changed.
3. The renderer and check worker apply that patch to their mirror copies.
4. The renderer redraws only the items listed in the change record, while the check worker re-runs checks and reports updated results.

If a mirror fails to stay in sync with a patch, the renderer requests a full snapshot of the design.

The Electron main process also maintains a small core instance for design-independent tasks such as creating a new prop library.

Six long-running operations execute on dedicated worker threads so the check and document workers stay responsive:

- **Spawned by `check-worker.ts`:** exact compressed-size checks (`packages/app/src/worker/exact-checks.ts`).
- **Spawned by `doc-worker.ts`:** Finalize (`packages/app/src/worker/finalize-run.ts`), seam detection on parts exceeding 12,000 triangles (`packages/app/src/worker/seams-run.ts`), walkable-space fitting (`packages/app/src/worker/fit-run.ts`), turret arc sweeps (`packages/app/src/worker/sweep-run.ts`), and `draw_picture` runs of 2,000,000 pixel-steps or more (`packages/app/src/worker/draw-run.ts`).

The initial check after an edit uses a fast compressed-size estimate. The exact compressed-size check runs afterward only when the exact value could change the outcome (`exactCanMatter`). Finalize always computes the exact size.

The standalone MCP server and `soh` CLI have no window and run a single core instance directly in their Node.js process.

### Ops, handles, and patches

- The loader invokes module entry points by **op** name (for example, `doc.edit`). Inputs and outputs cross the boundary as binary payloads in the wire format (`packages/core-rs/rust/src/wire.rs`).
- A design in TypeScript is a **handle** referencing data inside WASM memory. Accessing fields reads lazily across the boundary, so iterating over every part of a large ship in TypeScript is slow—use a core question instead.
- A **question** is a read-only op that computes and returns a compact answer. The renderer issues queries through `questions` (`packages/core-rs/src/api/questions.ts`).

See `packages/core-rs/SWITCH.md` for exact ownership rules, handle lifetimes, object identity, patch contents, and save sequencing.

## Refusals and failures

**Refusal.** Refusals are normal, recoverable outcomes. When an edit is invalid or would push design memory in the module past 3.5 GiB, the core returns a clear explanation and leaves the design untouched. Undo and save continue to work normally.

**Failure.** A failure is an internal error (such as a trap or panic) inside the core itself, rendering that WASM instance unusable. Recovery depends on where the failure occurs:

| Host | Recovery | Preserved | Lost |
|---|---|---|---|
| Document worker | Spawns a fresh worker and reloads the design snapshot held by the renderer | Design, companion data, and unsaved paint | Undo history (resets) |
| Renderer page | Reinitializes its core instance and fetches the design from the document worker | Design and undo history | Nothing |
| Check worker | Reports the failure reason for that check and restarts the core on the next edit | Design and undo history | Nothing |
| Main process | Logs the error and restarts the core on the next job (`packages/app/src/main/core-again.ts`) | Design and undo history | Only the interrupted job |

The status bar notifies the user after document-worker or renderer restarts. If the document worker crashes more than three times in a minute, Drydock stops restarting it for that tab. If the renderer core fails three times in a minute, the viewport stays paused while saving remains available.

When the document worker's core fails, the main process writes `core-failure.json` to the settings folder. It records the error message and up to 2,000 requests (capped at 32 MiB of files and images) made since the design was opened so the crash can be reproduced. Because it contains design data, ask the user before sharing it publicly. Each new failure overwrites the previous file.

## Build the core

You only need Rust if you modify the core's Rust source. The repository commits both compiled WASM modules, and `npm ci` does not rebuild them.

### Tools

| Tool | Version | Purpose |
|---|---|---|
| Rust + `cargo` | `1.100.1` | All Rust builds (install via `rustup`) |
| `wasm32-unknown-unknown` target | Matching Rust version | WebAssembly compilation |
| `clippy` | Matching Rust version | Linting |
| Node.js | 22 or newer | Build scripts |

```bash
rustup toolchain install 1.100.1 --component clippy --target wasm32-unknown-unknown
rustup override set 1.100.1        # Pin the toolchain for this checkout.
```

On Windows, `1.100.1-x86_64-pc-windows-gnu` works well. The build script locates `cargo` in `~/.cargo/bin` or via the `CARGO` environment variable, and prints the version it invokes without rejecting mismatches—check that output line.

All three Rust dependencies are vendored under `packages/core-rs/rust/vendor/` (`zlib-rs` 0.6.10, `zune-jpeg` 0.5.19, and `zune-core` 0.5.6 for JPEG decoding), so builds require no network access.

### Quick module

1. Compile a local module outside git (`target/` is gitignored):

   ```bash
   node packages/core-rs/build/local.mjs --loop --out packages/core-rs/rust/target/mine.wasm
   ```

2. Point `SOH_CORE_WASM` to its absolute path so tests, tools, the CLI, and app builds load it instead of the committed module:

   ```bash
   export SOH_CORE_WASM="$PWD/packages/core-rs/rust/target/mine.wasm"
   npm run app
   ```

Quick modules produce identical results to the release module; only performance differs. Two profiles are available:

- `--loop` — fast incremental rebuilds while iterating (`opt-level = 1`, `codegen-units = 64`); noticeably slower at runtime.
- `--merge` — compiles with `[profile.merge]` (same `opt-level = 3` and `codegen-units = 16` as `[profile.release]`) and skips Binaryen `wasm-opt -O1` (as does `--no-wasm-opt`) for faster local iteration. Good for longer interactive testing.

Never benchmark with a quick module or commit one. Packaged releases must use the committed module, and app builds warn whenever `SOH_CORE_WASM` is set.

Remember to export `SOH_CORE_WASM` after changing Rust code—otherwise TypeScript tests silently execute the committed module without your changes.

### Release module

Users run `packages/core-rs/core-rs.wasm`. The Rust core is split across a 4-crate Cargo workspace (`drydock_js`, `drydock_engine`, `drydock_preview`, and `drydock_core`) compiled with 16 LLVM codegen units and post-processed with pinned Binaryen `wasm-opt -O1` (`packages/core-rs/build/wasm-opt.mjs`). This cuts clean builds from ~19 minutes to ~5 minutes (incremental release rebuilds for `api/` or `preview/` edits take ~1 minute), shrinks gzipped output by ~18%, and runs 1.7×–2.3× faster than a single codegen unit.

Install the pinned Binaryen binary once per machine (SHA-256 verified; normal builds stay offline):

```bash
node packages/core-rs/build/wasm-opt.mjs install
```

Build the release module alone, or rebuild both release and harness modules when harness ops change:

```bash
node packages/core-rs/build/local.mjs          # Release core-rs.wasm only, plus hashes.
node packages/core-rs/build/local.mjs --both   # Also rebuilds core-rs-harness.wasm.
```

Commit the rebuilt `.wasm` module(s) alongside `packages/core-rs/src/core-rs.bytes.ts`. See `packages/core-rs/README.md` for full build flags, caching, and profile details.

The committed WebAssembly modules are `packages/core-rs/core-rs.wasm` (`32,854,946` bytes, ~32.85 MB) and `packages/core-rs/core-rs-harness.wasm` (`39,516,737` bytes, ~39.52 MB).

Median timings (in milliseconds) for an earlier 16,575,764-byte module from 2026-12-22—5 rounds each on Node 23.4, Intel Core i7-10750H, idle machine, fresh module instance per round:

| Design | Open | First check | Check after one edit | Save |
|---|---|---|---|---|
| AEC Starseeker (1,236 parts) | 56 | 996 | 341 | 167 |
| Normandy (707 parts) | 42 | 419 | 228 | 106 |

### Module scan

`packages/core-rs/build/local.mjs` records allocator-writer indices via `writers()`, passes `--no-inline` through `wasm-opt`, and runs `packages/core-rs/build/scan.mjs` to reject any binary where the compiler inlined an allocator method into another function. Note that `packages/core-rs/build/build.sh` does not run `scan.mjs` or pass `--no-inline`.

This guards against a compiler codegen bug: inlined allocator methods can misread the block-size header before an allocation, causing traps or memory leaks on free. Because that bug depends on code layout, tests can miss it; the static scan catches every occurrence.

If the scan rejects your build:

1. Verify allocator methods in `packages/core-rs/rust/src/boundary.rs` still carry `#[inline(never)]`.
2. Verify no profile in `packages/core-rs/rust/Cargo.toml` enables link-time optimization (`lto`).
3. Inspect the offending function names using the instructions in "The scan of each module" in `packages/core-rs/README.md`.

## Why Rust

- **Memory efficiency.** Meshes use compact columnar arrays instead of per-vertex/per-face JS objects, keeping designs at the game's memory ceiling well below JS heap overhead.
- **Speed.** Checks execute after every edit, including on large ships.
- **Cross-platform determinism.** Math routines round identically across operating systems and CPUs.
