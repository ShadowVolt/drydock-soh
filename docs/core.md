# Core

The core is the part of Drydock that knows what a design is. It reads and writes `.SoH` files, holds the open design with its undo history, does the edits, runs the checks and draws the renders. It is written in Rust and compiled to one WebAssembly module.

This page tells how the parts work together, what happens when the core fails, and how to build the core. To change the core, refer to [Add to the core](add-to-the-core.md). To test it, refer to [Testing](testing.md#rust-core). To use its functions from a script, refer to [Core library](library.md).

## Parts and languages

| Part | Language | Location |
|---|---|---|
| The core: file format, document and undo, companion, edits, geometry, checks, textures, renders, import and export | Rust | `packages/core-rs/rust/src/` |
| The boundary: the exports of the module, and the only `unsafe` code | Rust | `packages/core-rs/rust/src/boundary.rs` |
| The loader and the wire format | TypeScript | `packages/core-rs/src/loader.ts`, `packages/core-rs/src/wire.ts` |
| The api: the functions that the app, the tools and scripts call | TypeScript, over the module | `packages/core-rs/src/api/` |
| The app: windows, view, panels and files | TypeScript | `packages/app` |
| The tools for Claude, and the `soh` command line | TypeScript | `packages/tools` |
| The standalone MCP server | TypeScript | `packages/mcp` |

The constants of the api, for example the limits and the texts of the guide, stay in TypeScript (`packages/core-rs/src/api/constants.ts`, `packages/core-rs/src/api/tables.ts`). A page can thus read them before the module is loaded. A test compares the constants that Rust also has with those of Rust (`packages/core-rs/test/api-constants.test.ts`).

## Window, workers and module

Each tab of the app has three places that run the core. Each one has its own instance of the module, with its own memory.

| Place | Contents | Work |
|---|---|---|
| The document worker (`packages/app/src/worker/doc-worker.ts`) | The document: the design, its companion and the undo history | Does each edit, undo and redo, the tool calls of Claude, the start and the end of a save |
| The page (`packages/app/src/renderer/worker-host.ts`) | A copy of the design | Draws the view and answers its own questions, for example what is under the pointer |
| The check worker (`packages/app/src/worker/check-worker.ts`) | A copy of the design | Runs the checks |

**Document owner.** The document worker owns the document. No other place changes it. A change goes this way:

1. The page or Claude asks the document worker for an edit.
2. The core in the worker does the edit. It gives a record of the change and a patch. The patch is bytes. It holds only what is different.
3. The page and the check worker put the patch into their copies.
4. The page draws again only what the record names. The check worker runs the checks and sends the result.

If a copy does not agree with a patch, the page asks for the whole design again.

The main process of the app also has an instance of its own, for small jobs that need no open design, for example to make a new prop library.

Three long jobs run in a thread of their own, so that the worker can continue to answer: the check with the exact compressed size (`packages/app/src/worker/exact-checks.ts`), the pass of Finalize (`packages/app/src/worker/finalize-run.ts`), and the seams of a part with more than 12,000 triangles (`packages/app/src/worker/seams-run.ts`).

The first check after a change uses an estimate of the compressed size. The check with the exact size comes after it only when the exact size can change the answer (`exactCanMatter`). Finalize always uses the exact size.

The standalone server and the command line have no window. They run the module in their own Node process.

### Ops, handles and patches

- The loader calls the module by the name of an **op**, for example `doc.edit`. Arguments and answers cross as bytes in the wire format (`packages/core-rs/rust/src/wire.rs`).
- A design in TypeScript is a **handle**: an object that stands for a design in the module. Its fields are read from the module when you read them. If you read each part of a large design in a loop, that is slow. Ask a question of the core instead.
- A **question** is an op that reads a design and gives a small answer. The page asks its questions through `questions` (`packages/core-rs/src/api/questions.ts`).

`packages/core-rs/SWITCH.md` holds the exact rules: who frees a handle, when two objects are the same, what is in a patch, and the steps of a save.

## Failures

**Refusal.** A refusal is not a failure. When an edit is not possible, the core refuses it in words, and the design stays as it was. The same is true for a file that is too large for the memory. When a design takes 3.5 GiB in the module, the core refuses an edit that makes it larger. Nothing is lost. Undo and save continue to work.

**Failure.** This is an error in the core itself. The instance of the module is then of no more use. What happens next depends on the place:

| Place | Response | Kept | Lost |
|---|---|---|---|
| The document worker | It starts a new worker, and opens the design that the page holds | The design, with its companion and its unsaved paint | The undo history. It starts again. |
| The page | It starts the module of the page again, and asks the worker for the design | The design and the undo history | Nothing |
| The check worker | It answers that check with the reason. The next change starts a new core. | The design and the undo history | Nothing |
| The main process | It writes the error to its log. The next job starts a new core (`packages/app/src/main/core-again.ts`). | The design and the undo history | The job that was running |

The status bar tells the user about the first two. If the document worker stops more than three times in one minute, Drydock does not start it again for that tab. If the core of the page fails three times in one minute, the view stays stopped. The status bar continues to say this, and the user can still save.

When the core of the document worker fails, main writes `core-failure.json` in the settings folder. This file holds the words of the error and what was asked of the design since it was opened: at most 2,000 requests, with at most 32 MiB of files and pictures. Use it to make the failure happen again. The file holds data of the user's design, so ask the user before you put it in a public report. Each new failure replaces the file.

## Build the core

You need the Rust tools only when you change the Rust code. The two built modules are in the repository, and `npm ci` does not build them.

### Tools

| Tool | Version | Use |
|---|---|---|
| Rust, with `cargo` | 1.100.1 | All builds. Install it with rustup. |
| The target `wasm32-unknown-unknown` | Of the same Rust | All builds |
| clippy | Of the same Rust | The lint of the crate |
| Node | 22 or newer | The build scripts |

```bash
rustup toolchain install 1.100.1 --component clippy --target wasm32-unknown-unknown
rustup override set 1.100.1        # In the root of the checkout: this folder then uses this version.
```

On Windows, the toolchain `1.100.1-x86_64-pc-windows-gnu` works. The build script takes `cargo` from `.cargo/bin` in your home folder, or from the `CARGO` variable. It prints the version that it uses. It does not refuse a different version, so read that line.

The crate has three dependencies: `zlib-rs` 0.6.10, and `zune-jpeg` 0.5.19 with its `zune-core` 0.5.6, which read JPEG pictures. Their source is in `packages/core-rs/rust/vendor/`, so a build downloads nothing.

### Quick module

1. Build a module into a file of your own. The `target` folder is not in git.

   ```bash
   node packages/core-rs/build/local.mjs --loop --out packages/core-rs/rust/target/mine.wasm
   ```

2. Give the full path of the file in `SOH_CORE_WASM`. The tests, the tools, the command line and the build of the app then use it in place of the committed module.

   ```bash
   export SOH_CORE_WASM="$PWD/packages/core-rs/rust/target/mine.wasm"
   npm run app
   ```

Drydock's answers with a quick module are the same as with the release module. Only its speed is different. There are two quick builds:

- `--loop` compiles again only what changed. Use it while you work. The module is slow.
- `--merge` takes some minutes to build. Its first check takes about 5 to 7 % more time than that of the release module, and other work, for example decimate, up to half more. Use it when you try the app for a longer time.

Do not measure speed with a quick module, and do not commit one. A packaged app must use the committed module. When `SOH_CORE_WASM` is set, the build of the app prints a warning.

Do not forget the variable. If you change the Rust code and do not set it, all tests in TypeScript use the committed module, which does not have your change.

### Release module

The release module is `packages/core-rs/core-rs.wasm`. It is the one that users get. The Rust core is organized as a 4-crate Cargo workspace (`drydock_js`, `drydock_engine`, `drydock_preview`, and `drydock_core`) compiled with 16 LLVM codegen units and then optimized with pinned Binaryen `wasm-opt -O1` (`packages/core-rs/build/wasm-opt.mjs`), cutting clean build time from ~19 min to ~5 min (and incremental release rebuilds to ~1 min for edits in `api/` or `preview/`), shrinking gzipped size by ~18%, and running 1.7x to 2.3x faster than a single codegen unit.

Install the pinned Binaryen binary once per machine (verified by SHA-256; normal builds stay offline):

```bash
node packages/core-rs/build/wasm-opt.mjs install
```

Build the release module alone (for app releases) or both modules (when harness ops also change):

```bash
node packages/core-rs/build/local.mjs          # Release core-rs.wasm only, plus hashes.
node packages/core-rs/build/local.mjs --both   # Also rebuilds core-rs-harness.wasm.
```

Commit the rebuilt module(s) together with `packages/core-rs/src/core-rs.bytes.ts`. `packages/core-rs/README.md` has all the options of the build, the cache and the profiles.

The release module of 2026-12-22 has 21,852,562 bytes. Compressed with `gzip -9`, it has 7,771,816 bytes.

The table gives the speed of an earlier module of the same day, which had 16,575,764 bytes. Each time is the median of five rounds, in milliseconds, measured with Node 23.4 on an Intel Core i7-10750H. Nothing else used the computer. Each round starts with a new instance of the module.

| Design | Open | First check | Check after one edit | Save |
|---|---|---|---|---|
| AEC Starseeker (1,236 parts) | 56 | 996 | 341 | 167 |
| Normandy (707 parts) | 42 | 419 | 228 | 106 |

### Module scan

Each build script that gives out a module first runs `packages/core-rs/build/scan.mjs` on it. The scan refuses a module in which the compiler copied a method of the memory allocator into another function.

The reason is a fault in the compiler. If it makes such a copy, it can take the size that the allocator keeps before each block for a value that nobody wrote. Then the module stops when it frees that block, or it loses the memory. Tests can miss this, because it depends on how the compiler arranged the code. The scan reads the finished module and finds each copy.

If the scan refuses your module:

1. Make sure that the allocator's methods in `packages/core-rs/rust/src/boundary.rs` still have `#[inline(never)]`.
2. Make sure that no profile in `packages/core-rs/rust/Cargo.toml` turns on link-time optimization (`lto`).
3. To see the names of the functions, refer to "The scan of each module" in `packages/core-rs/README.md`.

## Reasons for Rust

- **Memory.** A mesh is a few columns of numbers. In TypeScript, each corner and each face would be an object, and a design at the size limit of the game would take much more memory than the game itself uses for it.
- **Time.** The checks run after each edit, also on a large ship.
- **One result everywhere.** The core rounds its numbers in the same way on each computer.
