#!/bin/bash
# SPDX-License-Identifier: MIT
# Builds Drydock's core (../rust) to its two WebAssembly modules, core-rs.wasm and core-rs-harness.wasm (the `harness`
# feature). Runs inside the image the scripts that start it make from the official Rust image named below, with the
# wasm32 target and clippy added; the folder given holds the crate as rust/, and the modules are written to
# <folder>/<out>/. With --merge the main one is built under the profile `merge` (rust/Cargo.toml) and called
# core-rs-merge.wasm. With --check it first runs the crate's tests and clippy (the box's `rust` project).
# Usage: build.sh <folder> <out> [--check] [--merge]
# The crate is copied to /core and built there, so its paths in the module are the same in every build, and the
# local build (local.mjs) maps its own to them. No crates are fetched (vendored only; --offline --locked). The target
# features come from rust/.cargo/config.toml alone (this adds path remaps only). The build is reproducible:
# the profiles are Cargo.toml's, symbols are stripped, every path is mapped to a fixed one.
set -euo pipefail

# The toolchain image, pinned by its digest (the scripts that start it read this line).
RUST_IMAGE=rust:1.100.1-slim-bookworm@sha256:47145dcd375f5f2a29b245a79009b5a341c6001cf42e9bff5f5e5ab9f4abf16a

dir=${1:?usage: build.sh <folder> <out> [--check] [--merge]}
out=${2:?usage: build.sh <folder> <out> [--check] [--merge]}
check=; main=release; name=core-rs.wasm
for a in "${@:3}"; do
  case "$a" in --check) check=1 ;; --merge) main=merge; name=core-rs-merge.wasm ;; *) echo "build.sh: no option $a" >&2; exit 2 ;; esac
done
rm -rf /core
mkdir -p /core "$dir/$out"
cp -r "$dir/rust/." /core/
rm -rf /core/target
export SOURCE_DATE_EPOCH=0
export CARGO_TARGET_DIR=/core/target
export CARGO_INCREMENTAL=0
# Any of these would replace or add to config.toml's rustflags.
unset RUSTFLAGS CARGO_ENCODED_RUSTFLAGS CARGO_BUILD_RUSTFLAGS CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS
home=${CARGO_HOME:-/usr/local/cargo}
sysroot=$(rustc --print sysroot)
remaps="'--remap-path-prefix=/core=/core','--remap-path-prefix=$home=/cargo','--remap-path-prefix=$sysroot=/rustc'"
rustc --version
cd /core
if [[ -n "$check" ]]; then
  echo "== cargo test"
  cargo test --offline --locked
  cargo test --offline --locked --features harness
  echo "== cargo clippy"
  cargo clippy --offline --locked --all-targets -- -D warnings
  cargo clippy --offline --locked --all-targets --features harness -- -D warnings
  cargo clippy --offline --locked --target wasm32-unknown-unknown --features harness -- -D warnings
fi
echo "== cargo build"
# `cargo rustc --crate-type cdylib`, not `cargo build`: local.mjs says why. The two side by side: each profile has a
# target folder of its own, so neither waits for the other.
build() {
  cargo rustc --lib --crate-type cdylib --profile "$1" --offline --locked --target wasm32-unknown-unknown "${@:3}" \
    --config "target.wasm32-unknown-unknown.rustflags=[$remaps]"
  cp "$CARGO_TARGET_DIR/wasm32-unknown-unknown/$1/drydock_core.wasm" "$dir/$out/$2"
}
build $main $name & a=$!
build harness core-rs-harness.wasm --features harness & b=$!
wait $a
wait $b
cd "$dir"
sha256sum "$out/$name" "$out/core-rs-harness.wasm"
