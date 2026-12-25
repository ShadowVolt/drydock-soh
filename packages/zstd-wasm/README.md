# @drydock-soh/zstd-wasm

zstd 1.5.7's compressor, built from zstd's own C source to WebAssembly, for one job: the game's blueprint v2 size
check (`packages/core-rs/rust/src/checks/blueprint_v2.rs`). The game compresses a design with zstd 1.5.7 to judge its size
(OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:291-299), so Drydock runs the same release, called the same
way, and its figure is the game's own: in plain Node, on the Linux machine, in the tools and in the app's workers alike.

- `zstdCompress(src, level)`: `ZSTD_compress(dst, ZSTD_compressBound(n), src, n, level)`, the frame as the game makes
  it. Throws on a zstd error, naming it.
- `zstdSize(src, level)`: the length of that frame alone, which is not copied out of the module.
- `zstdVersionNumber()`: the module's `ZSTD_versionNumber()`, 10507.
- `ZSTD_VERSION` ('1.5.7') and `ZSTD_WASM_SHA256`, the sha256 of `zstd.wasm`, which the tests pin.

The module is compiled and instantiated synchronously the first time it is used, then kept, with its memory (level 19
on a 16 MB payload grows it to a few hundred MB, and WebAssembly memory never shrinks). A page's main thread refuses a
synchronous compile of this size, so the app calls it only from its workers: the page reads the figure from the check
result. It uses only the `WebAssembly` global, with no DOM or Node.

## What it is built from

- The source: `zstd-1.5.7.tar.gz` from zstd's GitHub release, checked against the sha256 the game's Dockerfiles pin
  (`eb33e51f49a15e023950cd7825ca74a4a2b43db8354825ac24fc1b7ee09e6fa3`; OpenShoresMain@1c4a45c
  docker/linux/Dockerfile:23-24, docker/windows/Dockerfile:70-71).
- Only the compressor: `lib/common/*.c` and `lib/compress/*.c`; no decompressor, legacy formats or dictionary builder.
  Single-threaded, as the game's static library is.
- The game's build flags where they apply (docker/linux/Dockerfile:27-29): `ZSTD_NO_ASM=1`, `ZSTD_LEGACY_SUPPORT=0`,
  `ZSTD_TRACE=0`. `ZSTD_MULTITHREAD` is left undefined: zstd tests it with `#ifdef`, so defining it as 0 would turn
  threads on.
- The toolchain: Emscripten 3.1.74, the official `emscripten/emsdk:3.1.74` image pinned by its digest in
  `build/build.sh`, as a standalone module (`-sSTANDALONE_WASM --no-entry`, `-O3 -flto`), with memory growth up to
  2 GB. Its one import is Emscripten's memory-growth notice, which the package answers with nothing.

The build is reproducible: the source date is fixed and the build paths are mapped away, and two builds give the same bytes. Built on 2026-12-14: 360,778 bytes, sha256
`46e21b5d84f9f39fcd73ac10eab5cf514d460ceb538f3c3692174036c03b1b07`.

## Rebuilding it

Installs and tests never need the toolchain: `zstd.wasm` and the module that embeds it (`src/zstd-wasm.bytes.ts`) are
committed. To rebuild, run `build/build.sh` in the image that it names.

## Why it lives here

This check is zstd's only use in Drydock, so the package stays in this repository for good rather than as a project
of its own.

## Licence

zstd is dual-licensed; it is used here under its BSD licence, kept unchanged in `LICENSE`. The package's own scripts
and TypeScript are under the same licence. See the repository's NOTICE, item 9.
