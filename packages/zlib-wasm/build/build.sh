#!/bin/bash
# SPDX-License-Identifier: Zlib
# Builds zlib 1.3.2's compressor to a standalone WebAssembly module. Runs inside the Emscripten image named below
# (the script that starts it starts it there); the folder given holds zlib-1.3.2.tar.xz and shim.c, and the module is written to
# <folder>/<out>/zlib.wasm.
# Usage: build.sh <folder> <out>
# The source is the release the game's Windows client is built with, by the same sha256: MXE's zlib.mk pins it, at the
# MXE commit of the game's docker/windows/Dockerfile (OpenShoresMain@063e763). It is used unchanged. The flags change
# no output: NO_GZIP leaves out the gzip wrapper, which nothing here asks for, and LIT_MEM keeps the literals and the
# distances in two buffers (about 5% faster). SIMD, -O2 and UNALIGNED_OK gained nothing more. The build is reproducible:
# the source date is fixed and the build paths are mapped away, so two builds give the same bytes (the script that starts it checks that).
set -euo pipefail

# The toolchain image, pinned by its digest (the script that starts it reads this line): the one packages/zstd-wasm is built with.
EMSDK_IMAGE=emscripten/emsdk:3.1.74@sha256:af45409f3199d88db4b1b03af0098532c8fb33a375ac257463eeb0a622870d06
ZLIB_SHA256=d7a0654783a4da529d1bb793b7ad9c3318020af77667bcae35f95d0e42a792f3

dir=${1:?usage: build.sh <folder> <out>}
out=${2:?usage: build.sh <folder> <out>}
cd "$dir"
echo "$ZLIB_SHA256  zlib-1.3.2.tar.xz" | sha256sum -c -
src=$(mktemp -d "$dir/src.XXXX")
tar -xJf zlib-1.3.2.tar.xz -C "$src" --strip-components=1
cp shim.c "$src/shim.c"
mkdir -p "$out"

export SOURCE_DATE_EPOCH=0
cd "$src"
emcc --version | head -n 1
emcc -O3 -flto -mbulk-memory -sSTANDALONE_WASM --no-entry \
  -sINITIAL_MEMORY=2MB -sSTACK_SIZE=65536 -sALLOW_MEMORY_GROWTH=1 -sMAXIMUM_MEMORY=16MB \
  -sEXPORTED_FUNCTIONS=_zw_in,_zw_out,_zw_in_size,_zw_out_size,_zw_start,_zw_give,_zw_run,_zw_end,_zlibVersion \
  -DNO_GZIP -DLIT_MEM -I. \
  -ffile-prefix-map="$src"=/zlib-1.3.2 \
  shim.c adler32.c crc32.c deflate.c trees.c zutil.c \
  -o "$dir/$out/zlib.wasm"
cd "$dir"
rm -rf "$src"
sha256sum "$out/zlib.wasm"
