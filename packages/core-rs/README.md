# @drydock-soh/core-rs

Drydock's core in Rust (`rust/`, a 4-crate workspace: `drydock_js`, `drydock_engine`, `drydock_preview`, and the root
`drydock_core`), built to one WebAssembly module, `core-rs.wasm`, with its TypeScript loader and its api (`src/`). The
app's workers and page, the Claude tools, the standalone server and the `soh` command line run on it. `docs/core.md`
tells how these parts work together and how to build a module for daily work, and `docs/add-to-the-core.md` how to add
an edit, a question or a check. This page has the details of the package itself.

| Read | For |
|---|---|
| `SWITCH.md` | The rules between TypeScript and the module: handles, identity, patches, a save, a crash |
| `rust/src/OUTLINE.md` | How the Rust code writes numbers, options, refusals and lists, and where each small helper is |

There is no wasm-bindgen and no generated glue: the module has plain exports over its linear memory.

## The boundary

The api (`src/api/index.ts`) is what callers use. Below it, `src/api/core.ts` keeps the one instance that a thread has, and
the loader (`src/loader.ts`) calls the module's ops by name. An argument and a result are values in the wire format.

```ts
import { loadCoreSync, loadCore } from '@drydock-soh/core-rs';
const core = loadCoreSync();        // Node and workers; `await loadCore()` compiles asynchronously, as a page must
core.call('kernels.planArrangement', words);
core.ported();                      // every op's name, sorted
```

- Each load makes a new instance with its own memory, and memory never shrinks. The compiled module is kept for the next
  load. A host that needs a new instance calls `restart()`, and everything made before it is dead.
- A value is `null`, a boolean, a number, a string, a bigint (64 bits), a `Uint8Array`, `Float32Array`,
  `Float64Array`, `Uint16Array`, `Uint32Array` or `Int32Array`, a list, a `Map` or a `Set` of values, or a plain object of values.
  Every bit of a number crosses: -0 and NaN too. An object keeps JavaScript's key order. A list, a `Map` and a `Set`
  can also hold `undefined` (`Value::Undef` in Rust). Lists, maps, sets and objects nest at most 128 deep. Every
  string crosses unchanged: one with a lone surrogate (a QString can hold one) goes as its UTF-16 units, in a value or
  a key, and is `Value::Wtf16` (or `json::Key::Wtf16`) in Rust. The loader refuses anything else before the call, with
  a TypeError that says where the value is. Like `JSON.stringify`, it leaves out a property that is `undefined`.
- Typed arrays in a result are copies, never views into the module's memory. The loader's own views of the memory are
  made again after every call that can grow it, as growth replaces the memory's buffer.
- A refusal comes back as core's `SohError`, with the same message and `suggest`. A fault of the call (an op the
  module doesn't have, an argument of the wrong shape) is an `Error` whose name is its kind.
- A panic traps the module. The loader throws an `Error` with the panic's message, and the instance can't be used
  again: load a new one.

The wire format is in `rust/src/wire.rs`, and the exports are in `rust/src/boundary.rs`, the only file of the crate
with `unsafe` code. The module imports four functions. `env.zlib_size(ptr, len, level)` and
`env.zstd_size(ptr, len, level)` give the compressed size of bytes in its memory, or 0 when the compressor fails. The loader
answers them with the game's own compressors, `@drydock-soh/zlib-wasm` (zlib 1.3.2) and `@drydock-soh/zstd-wasm` (zstd
1.5.7), each made on its first use. Saved files are packed with zlib-rs, in the crate; its bytes are not the game's, so
it makes no figure. `env.file_size(folder, name, len)` and `env.file_take(at)` give the files that the core draws with: the
textures, pictures, icons and fonts. `src/host-files.ts` reads them from `packages/core-rs/assets`, and in the app from a copy
beside the bundles. A page has none.

Each part of the crate adds its ops to the table in `rust/src/ops.rs`. An op name added twice traps the module when it
loads.

## Memory

The module grows its memory in steps of 64 MiB or more, because one growth costs time in proportion to the whole memory.
`core.reserve(bytes)` makes room for a large job in one growth. `core.liveBytes()` is how many bytes are allocated now;
`core.memoryBytes()` is the size of the memory, which never goes down.

A request for memory that fails traps the module. So code that reads a file does not believe a length in it before the
bytes are there, and it asks `boundary::room_for` before a job whose size the file decides. When there is no room, the
file is refused in words and the instance goes on. A payload gets room as it is inflated. If a small file gives far more
bytes than designs do, the module first inflates it to its end and keeps nothing, and it reads the start of the design
before it gives the rest more room. An edit that would take a design past 3.5 GiB (`boundary::MEMORY_STOP`) is refused in the same words, and nothing changes.
`test/hostile.test.ts` holds these rules on the module itself, because a build for
the PC has 64-bit addresses and hides the faults.

## Designs

What the module keeps between calls has a handle: a design, a companion, a state (the two together) or a document with its
history (`rust/src/handles.rs`). The other ops take the handle. Who frees it is in SWITCH.md. Only the four designs asked
of last keep the answers worked out on them, for example those of a check, so a handle that JavaScript lets go late costs
little. `format.load({ bytes })` and `format.close(handle)` are the plain way in, for files that the api refuses, such as
buildings.

## Two modules

- `core-rs.wasm`, the module the app and tools use, read from its file (SWITCH.md, "The module's file").
- `core-rs-harness.wasm`, built with the crate's `harness` feature: the same ops, and more that only
  this package's tests call (`rust/src/harness.rs`). `loadCore({ harness: true })` reads it from its file, in Node only, and refuses a file whose
  sha256 isn't the one `src/core-rs.bytes.ts` pins.

## The kernels

- `planArrangement(polys)`: the plan arrangement of room outlines, for the room builder. Each outline is a simple
  polygon with an integer id, its corners in thousandths of a foot (the grid of the stored record), either way round.
  It gives every face of the arrangement of their edges that lies inside at least one outline, with the sorted ids that
  cover it, and those faces joined into regions wherever two faces with the same cover share an edge. Each face or
  region is a list of loops of grid corners: the outline counterclockwise first, then its holes clockwise.

What each result keeps, whatever the input:

- Every corner is on the grid. Crossings of two edges are rounded half up to the nearest grid point.
- Loops are simple and have positive area. Edges never cross, and no corner lies on the middle of an edge: neighbors
  share their corners exactly, so a shell built from the faces has no T-junctions.
- No edge enters the grid cell (one step square, centered on the corner) of a corner it doesn't end at. So no face is
  thinner than half a step at any corner, and features of the input under a grid step fold away.
- The faces tile the snapped outlines' union. Where every crossing is on the grid (axis-aligned rooms, for example),
  that is the input's union exactly.

The method is iterated snap rounding, then a sweep (`rust/src/kernels/`):

1. Snap rounding (Hobby, "Practical segment intersection with finite precision output", CGTA 13(4), 1999; Guibas and
   Marimont, "Rounding arrangements dynamically", IJCGA 8(2), 1998). A grid cell is hot when it holds an input corner
   or the crossing of two input edges. Each edge becomes the path through the centers of the hot cells it meets, in
   order. A cell is half open (it holds its lower and left sides), so each point of the plane is in one cell.
2. Iterated snap rounding (Halperin and Packer, "Iterated snap rounding", CGTA 23(2), 2002). Each piece of a path that
   meets a hot cell other than its two ends' is bent through that cell's center too, until no piece does. This is what
   stops a corner from sitting a hair from another edge, which plain snap rounding allows.
3. The pieces are merged, each once, with each outline's winding along it. A piece that no outline crosses on balance
   (a spike that folded onto itself) is dropped.
4. A sweep from left to right finds the faces. In each strip between two neighboring x where pieces start or end, the
   pieces are in a fixed order, and each gap between two of them is part of one face. A union-find joins gaps across
   the line between strips wherever that line is open. A face's windings follow from the face below it, so each
   face's cover is known with no point location and no hole assignment.
5. Each face's boundary is walked with the usual rule for faces of a plane graph (at each corner, turn to the first
   edge clockwise from the way back). A walk that passes a corner twice is cut there into simple loops.

Why this method: the input is already on a grid, and the room builder needs faces that share corners exactly. Snap
rounding is the standard way to keep an arrangement on a fixed grid with no crossings. The iterated form adds the
half-step clearance that the prior art's pitfall (slivers below a grid step) asks for. Clipper2 (Angus Johnson,
https://angusj.com/clipper2/Docs/Robustness.htm) works on an integer grid too but leaves small residual
self-intersections and drops near-zero pieces silently; only its ideas were used, none of its code.

Known limit: iterated snap rounding can move an edge further than plain snap rounding does (Halperin and Packer note
the drift; Packer, "Iterated snap rounding with bounded drift", CGTA 40(3), 2008, bounds it). On the tests' 2,000 cases
every sample point two steps or more from an input edge has the reference's cover.

The kernel uses integers only: no floating point at all. Corners are at most 2^30 in size, so a difference fits 31 bits,
and every predicate (orientation, a crossing's rounding, where a segment enters a cell, the order of two pieces in a
strip) is an exact product in i128. Sorting uses total orders on integers. The result is the same on every machine,
and a hash test pins it (`test/plan-arrangement.test.ts`).

The kernel came from the `@drydock-soh/kernels-wasm` package, which this package replaces. Its code moved unchanged
but for its paths, four lines clippy asked to have written another way, and the index's shift choice made a function
of its own (`shift_for` in `snap.rs`) for a test. The results are the same (the pinned hash). Its own allocator went:
the crate uses std's.

## The polygon fill and the pen

`rust/src/geometry/fill.rs` fills polygons and draws one-pixel lines on pictures of one bit a pixel (`Bits`), for the
silhouettes and the volume count. It gives the same pixels as the game's painter (`test/fill.test.ts`), and is our own: it was
written from that painter's behavior alone, and the rules it found are at the top of the file. The game strokes a triangle
as one path of two lines, so use `stroke_cosmetic_path` for it; two calls of `stroke_cosmetic` give other pixels where the
lines meet.

## Numbers

The plan's float rules hold for every part of the crate (`test/target-features.test.ts`): f64 where TypeScript uses
numbers, f32 where it uses `Math.fround` or `Float32Array`, no fused multiply-add outside `rust/src/js`, no fast-math
and no relaxed SIMD. The module is built with wasm's 128-bit SIMD (`+simd128`, in `rust/.cargo/config.toml`, the one
place the build flags are). Node 22, the Linux machine's Node and Chromium (so Electron's page and workers) all run it.

`rust/src/js` holds JavaScript's rules for numbers, text and strings:

- `jsnum.rs`: number text (`String(x)`, `toFixed`, `toPrecision` and the others) and text to number, equal to the
  engine's for every input.
- `jsmath.rs`: the 13 transcendental `Math` functions (`sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`,
  `log`, `log2`, `log10`, `cbrt`, `pow` and `**`). Each one gives the correctly rounded result: the double nearest the
  exact value. ECMAScript does not fix the last bit of these functions, and Node and Electron give different bits
  for up to 8% of inputs. A correctly rounded result is the same on all engines and machines. The code is a port of
  LLVM libc (Apache-2.0 WITH LLVM-exception, see `rust/src/js/jsmath/LICENSE.LLVM.txt`) and, for `atan2`, of
  CORE-MATH (MIT). `hypot` is V8's algorithm, which the two engines share (BSD-3-Clause, see `rust/src/js/LICENSE.V8.txt`).
- `jsstr.rs`: string order and length by UTF-16 units, and case mapping. `json.rs`: JSON text and key order.

`test/js-rules.test.ts` checks the 13 against
an independent BigInt reference (`tools/js-rules/cr-ref.mjs`) and against CORE-MATH's hard cases
(`tools/js-rules/worst-cases.json`).

## Licenses

The crate's crates are vendored in `rust/vendor/` (`zlib-rs`, the DEFLATE of the .SoH container, and `zune-jpeg` with its `zune-core`, the reader of JPEG pictures) and listed in `rust/LICENSES.json` with their license
expressions. `test/licenses.test.ts` checks every crate in `rust/Cargo.lock` against them: MIT, BSD, Apache or Zlib
only (Zlib since 2026-12-21). To add one, add it to `rust/Cargo.toml`, run
`cargo vendor --versioned-dirs --locked` in `rust/`, and add its row.

## Building it

Installs and tests never need the toolchain: both modules and `src/core-rs.bytes.ts` are committed.

There are three builds of the main module:

- **`release`**, the module that is committed and that users get. It compiles the 4-crate workspace (`drydock_js`,
  `drydock_engine`, `drydock_preview`, `drydock_core`) with 16 codegen units and runs pinned Binaryen `wasm-opt -O1`
  (`build/wasm-opt.mjs`), taking about 5 minutes clean (about 1 minute for incremental edits in `api/` or `preview/`)
  instead of ~19 minutes, shrinking gzipped size by ~18%, and running 1.7–2.3x faster than a single codegen unit. Run
  `node build/wasm-opt.mjs install` once per machine. Build it alone for a release with `node build/local.mjs`, or with
  the harness module using `node build/local.mjs --both`.
- **`merge`**, for work that needs only the answers of the core. It has 16 codegen units and takes about 2 minutes.
  The answers are the same. A first check takes about 5 to 7 % more time, and other work, such as decimating or laying out UVs, up to half more. On this machine, with Rust 1.100.1 from rustup
  (`~/.cargo/bin/cargo`, or `$CARGO`): `node build/local.mjs --merge --out <file>`. Then set `SOH_CORE_WASM=<file>` for the
  tests or the tools.
- **`loop`**, for a module that you use while you work: `node build/local.mjs --loop --out <file>`. It compiles again only
  what changed. The answers are the same, and the module is slower.

`node build/local.mjs --harness` builds the harness module, `core-rs-harness.wasm`. `node build/local.mjs --both` builds
the two committed modules on this machine, and writes `src/core-rs.bytes.ts`. That takes about 18 minutes or more.

`build/build.sh` runs in the official `rust:1.100.1-slim-bookworm` image, pinned by its digest in `build/build.sh`, with
the wasm32 target and clippy added once into a local image named after it and the first 12 digits of its digest
(`drydock-core-rust:1.100.1-slim-bookworm-47145dcd375f`, so a new digest makes a new image). The build is
`--offline --locked`, with symbols stripped and every path that could reach the module mapped to a fixed one (`/core`,
`/cargo`, `/rustc`). The local build maps its own paths to the same ones.

The profiles are in `rust/Cargo.toml`: `release` and `merge` for the main module, `harness` for the harness module, and `loop` for a
module that lives a minute. The scripts build the crate as a `cdylib` alone. With its `rlib` in the same build, rustc
compiles every public function of the crate, called or not. All profiles leave out link-time optimizing, and must. A module
built with it trapped when it opened a design. The cause was a compiler fault, which the global allocator's methods avoid
because they are never inlined (`rust/src/boundary.rs` says why). `test/core-rs.test.ts` opens and saves a design with
both committed modules.

### The scan of each module

`build/scan.mjs` looks at each module that a build script gives out. It fails a module in which the compiler put a copy of
one of the allocator's methods into another function, because such a copy can make a free trap. The scan reads the module
itself, so it works for every profile, with or without names. It takes less than a second. To see the names of the
functions it finds, build with `--config profile.release.strip=false` and run `node build/scan.mjs <module>`.

### Modules built before

A build takes its module from a cache when the same build was made before. `build/cache.mjs` makes a fingerprint of all
that decides the result: every file in `rust/` but `target/`, the build scripts, the compiler and its standard library,
the target, the features, the profile, the path remaps, the environment, and cargo configs from outside the crate. A
build with another fingerprint is made for real. `test/build-cache.test.ts` changes each of these and sees the cache
miss. A kept module whose sha256 is not the one written with it is thrown away.

On this machine the cache is `core-rs-cache` in the repository's git folder, so all worktrees share it. It holds the 24
modules last used. `--fresh` builds even so.

## Threads

The module is single-threaded. A host that must go on answering during a long job runs the job in a thread of its own, with
an instance of its own: `coreModule()` gives the compiled module, and `useCoreSync(module)` takes it there, so the second
thread neither reads nor compiles.

## License

MIT, as the repository. The files in `rust/src/js/jsmath/` that port LLVM libc are also under the Apache License v2.0
with LLVM Exceptions (their SPDX headers say so), and `atan2.rs` keeps CORE-MATH's MIT notice. `hypot` in `jsmath.rs` and `to_radix_string` in `jsnum.rs` follow V8's source and also carry its BSD-3-Clause license. See NOTICE.
