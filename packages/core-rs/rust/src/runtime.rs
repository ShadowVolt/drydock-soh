// SPDX-License-Identifier: MIT
//! Safe runtime hooks bridging `drydock_engine` to `drydock_core`'s `boundary.rs` (the only file with `unsafe`).
//! In host tests inside `drydock_engine` or `drydock_preview`, defaults match the non-wasm host behavior.

use crate::wire::SohError;
use std::sync::OnceLock;

/// The most a design may take, whatever it is made of: 512 MiB short of the 4 GiB a module's memory can have.
pub const MEMORY_STOP: u64 = 7 << 29;

/// Host/allocator callbacks installed by `drydock_core::boundary` at module start.
#[derive(Clone, Copy)]
pub struct HostHooks {
    pub live_bytes: fn() -> usize,
    pub memory_bytes: fn() -> usize,
    pub room_for: fn(usize, usize) -> bool,
    pub room_left: fn() -> usize,
    pub reserve: fn(usize),
    pub within_stop: fn() -> Result<(), SohError>,
    pub out_of_memory: fn() -> SohError,
    pub host_file: fn(u32, &str) -> Option<Vec<u8>>,
    pub zstd_size: fn(&[u8], i32) -> Result<Option<usize>, SohError>,
    pub zlib_size: fn(&[u8], i32) -> Result<Option<usize>, SohError>,
    pub enter_bound: fn(usize) -> usize,
    pub enter_stop: fn() -> usize,
    pub leave_bound: fn(usize),
}

static HOOKS: OnceLock<HostHooks> = OnceLock::new();

fn default_live_bytes() -> usize {
    0
}
fn default_memory_bytes() -> usize {
    usize::MAX
}
fn default_room_for(_n: usize, _later: usize) -> bool {
    true
}
fn default_room_left() -> usize {
    usize::MAX
}
fn default_reserve(_n: usize) {}
fn default_within_stop() -> Result<(), SohError> {
    Ok(())
}
fn default_out_of_memory() -> SohError {
    SohError { kind: "OutOfMemory", ..crate::format::errors::too_large() }
}
fn default_host_file(_folder: u32, _name: &str) -> Option<Vec<u8>> {
    None
}
fn default_zstd_size(_bytes: &[u8], _level: i32) -> Result<Option<usize>, SohError> {
    Err(SohError::new("zstd 1.5.7 runs only beside the WebAssembly module, whose host has it"))
}
fn default_zlib_size(_bytes: &[u8], _level: i32) -> Result<Option<usize>, SohError> {
    Err(SohError::new("zlib 1.3.2 runs only beside the WebAssembly module, whose host has it"))
}
fn default_enter_bound(_more: usize) -> usize {
    usize::MAX
}
fn default_enter_stop() -> usize {
    usize::MAX
}
fn default_leave_bound(_prev: usize) {}

const DEFAULTS: HostHooks = HostHooks {
    live_bytes: default_live_bytes,
    memory_bytes: default_memory_bytes,
    room_for: default_room_for,
    room_left: default_room_left,
    reserve: default_reserve,
    within_stop: default_within_stop,
    out_of_memory: default_out_of_memory,
    host_file: default_host_file,
    zstd_size: default_zstd_size,
    zlib_size: default_zlib_size,
    enter_bound: default_enter_bound,
    enter_stop: default_enter_stop,
    leave_bound: default_leave_bound,
};

/// Installs `drydock_core`'s real allocator and host import callbacks (idempotent).
pub fn install(hooks: HostHooks) {
    let _ = HOOKS.set(hooks);
}

#[inline]
fn hooks() -> &'static HostHooks {
    HOOKS.get().unwrap_or(&DEFAULTS)
}

#[cold]
pub fn out_of_memory() -> SohError {
    (hooks().out_of_memory)()
}

pub fn within_stop() -> Result<(), SohError> {
    (hooks().within_stop)()
}

pub fn live_bytes() -> usize {
    (hooks().live_bytes)()
}

pub fn memory_bytes() -> usize {
    (hooks().memory_bytes)()
}

pub fn reserve(n: usize) {
    (hooks().reserve)(n);
}

pub fn room_left() -> usize {
    (hooks().room_left)()
}

pub fn room_for(n: usize, later: usize) -> bool {
    (hooks().room_for)(n, later)
}

pub fn zstd_size(bytes: &[u8], level: i32) -> Result<Option<usize>, SohError> {
    (hooks().zstd_size)(bytes, level)
}

pub fn zlib_size(bytes: &[u8], level: i32) -> Result<Option<usize>, SohError> {
    (hooks().zlib_size)(bytes, level)
}

pub fn host_file(folder: u32, name: &str) -> Option<Vec<u8>> {
    (hooks().host_file)(folder, name)
}

/// While it lives, `room_for` allows `more` bytes over what was live when it was made, and no more than before.
pub struct Bound(usize);

impl Bound {
    pub fn new(more: usize) -> Bound {
        Bound((hooks().enter_bound)(more))
    }

    /// While it lives, what reads a file or a patch is refused where it would pass `MEMORY_STOP`.
    pub fn stop() -> Bound {
        Bound((hooks().enter_stop)())
    }
}

impl Drop for Bound {
    fn drop(&mut self) {
        (hooks().leave_bound)(self.0);
    }
}
