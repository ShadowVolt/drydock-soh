#!/bin/bash
# SPDX-License-Identifier: BSD-3-Clause
# Builds zstd 1.5.7's compressor to a standalone WebAssembly module. Runs inside the Emscripten image named below (the script that starts it
# starts it there); the folder given holds zstd-1.5.7.tar.gz, and the module is written to <folder>/<out>/zstd.wasm.
# Usage: build.sh <folder> <out>
# The sources and flags follow the game's own static zstd build (OpenShoresMain@1c4a45c docker/linux/Dockerfile:23-33):
# the same tarball by its sha256, ZSTD_NO_ASM, no legacy formats, no dictionary builder, no tracing. Only the
# compressor is built (lib/common and lib/compress), single-threaded as the game's static library is (ZSTD_MULTITHREAD
# is left undefined: zstd tests it with #ifdef, so even -DZSTD_MULTITHREAD=0 would turn threads on). ZSTD_NO_ASM is the
# game's make variable; given here as a define it changes nothing, as the compressor has no assembly. The build is
# reproducible: the source date is fixed and the build paths are mapped away, so two builds give the same bytes
# (the script that starts it checks that).
set -euo pipefail

# The toolchain image, pinned by its digest (the script that starts it reads this line; it filled the digest in on its first pull).
EMSDK_IMAGE=emscripten/emsdk:3.1.74@sha256:af45409f3199d88db4b1b03af0098532c8fb33a375ac257463eeb0a622870d06
ZSTD_SHA256=eb33e51f49a15e023950cd7825ca74a4a2b43db8354825ac24fc1b7ee09e6fa3

dir=${1:?usage: build.sh <folder> <out>}
out=${2:?usage: build.sh <folder> <out>}
cd "$dir"
echo "$ZSTD_SHA256  zstd-1.5.7.tar.gz" | sha256sum -c -
src=$(mktemp -d "$dir/src.XXXX")
tar -xzf zstd-1.5.7.tar.gz -C "$src" --strip-components=1
mkdir -p "$out"

export SOURCE_DATE_EPOCH=0
cd "$src/lib"
emcc --version | head -n 1
# shellcheck disable=SC2046
emcc -O3 -flto -sSTANDALONE_WASM --no-entry \
  -sALLOW_MEMORY_GROWTH=1 -sMAXIMUM_MEMORY=2GB \
  -sEXPORTED_FUNCTIONS=_ZSTD_compress,_ZSTD_compressBound,_ZSTD_isError,_ZSTD_getErrorName,_ZSTD_versionNumber,_malloc,_free \
  -DZSTD_NO_ASM=1 -DZSTD_LEGACY_SUPPORT=0 -DZSTD_TRACE=0 \
  -ffile-prefix-map="$src"=/zstd-1.5.7 \
  $(ls common/*.c compress/*.c | LC_ALL=C sort) \
  -o "$dir/$out/zstd.wasm"
cd "$dir"
rm -rf "$src"
sha256sum "$out/zstd.wasm"
