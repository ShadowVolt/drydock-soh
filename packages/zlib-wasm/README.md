# @drydock-soh/zlib-wasm

zlib 1.3.2's compressor, built from zlib's own C source to WebAssembly, for one job: the size figures that the game makes
with zlib. The game's client links vanilla zlib 1.3.2 (`zlib1.dll`), and this package gives the same bytes. The Rust core
(`packages/core-rs`) asks for these sizes through its loader. Drydock saves files with another compressor, zlib-rs, whose
streams every reader opens but whose sizes are not the game's.

- `zlibSize(src, level)`: the length of the stream that `compress2` makes at that level (-1, which is 6, or 1 to 9). The
  stream is not kept.
- `zlibCompress(src, level)`: the stream itself.
- `qCompress(src, level)`: what Qt's `qCompress` gives: the length in 4 bytes, then the stream. For an empty input it is 4
  zero bytes with no stream, where `compress2` alone gives 8 bytes.
- `zlibVersion()`, `ZLIB_VERSION` ('1.3.2') and `ZLIB_WASM_SHA256`, the sha256 of `zlib.wasm`, which the tests pin.

A level that is not listed, 0 among them, is refused. The module is compiled and instantiated synchronously the first time
it is used, then kept. The input goes through a buffer of 256 KB and the output through one of 64 KB (`build/shim.c`), so
the module's memory stays at 2 MB for an input of any size. `zlibSize` keeps the last input of 4 MB or more, with a copy of
that memory for each 4 MB of it, and starts the next one at the last copy before the first byte that changed. The package uses only the `WebAssembly` global, with no DOM or
Node. A page's main thread refuses a synchronous compile of this size, so call it only from workers and tools.

## Compared with the game's library

On 2026-12-22 every stream was compared, by its length and sha256, with the one that the client's own `zlib1.dll` makes
(1.3.2, md5 `1c04dec1f4b3a6779f8aa10e5b8e079e`; `compress2` in one call):

| Payloads | Level 6 | Level 9 |
|---|---|---|
| 117 designs: 10 samples and 107 of the game's blueprints (165 MB) | 117 of 117 equal | 117 of 117 equal |
| 5,289 pictures' unpacked data (25 MB) | 5,289 of 5,289 | 5,289 of 5,289 |
| 347 made-up payloads, from 0 bytes to 120 MB (508 MB) | 347 of 347 | 347 of 347 |

The seconds, on one machine, for the 104 MB of the 10 sample designs: 1.6 at level 6 and 4.7 at level 9. The client's
library takes 1.7 and 4.5.

`test/zlib-wasm.test.ts` keeps ten small payloads with the client's lengths and hashes at both levels, and four old figures
from the game's own packer.

## What it is built from

- The source: `zlib-1.3.2.tar.xz` from zlib's GitHub release, unchanged, checked against the sha256 that the game's
  Windows toolchain pins (MXE's `zlib.mk`: `d7a0654783a4da529d1bb793b7ad9c3318020af77667bcae35f95d0e42a792f3`).
- Only the compressor: `deflate.c`, `trees.c`, `adler32.c`, `crc32.c` and `zutil.c`, with `build/shim.c`, which is ours.
- Two of zlib's own switches: `NO_GZIP` (no gzip wrapper) and `LIT_MEM` (about 5% faster). SIMD, `-O2` and
  `UNALIGNED_OK` were tried and gained nothing more.
- The toolchain: Emscripten 3.1.74, the official image pinned by its digest in `build/build.sh`, the one that
  `packages/zstd-wasm` uses. Its one import is Emscripten's memory-growth notice, which the package answers with nothing.

The build is reproducible: two builds give the same bytes. Built on
2026-12-22: 34,280 bytes, sha256 `e8c5ace2813aa436e2968a9677fb4a7f0e34939279312e5e08f67be6cb9b457b`.

## Rebuilding it

Installs and tests never need the toolchain: `zlib.wasm` and the module that embeds it (`src/zlib-wasm.bytes.ts`) are
committed. To rebuild, run `build/build.sh` in the image that it names.

## License

zlib is used under the zlib License, kept unchanged in `LICENSE`. The package's own scripts, C and TypeScript are under the
same license. See the repository's NOTICE, item 14.
