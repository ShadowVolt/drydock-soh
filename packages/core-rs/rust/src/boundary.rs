// SPDX-License-Identifier: MIT
//! The boundary: the module's exports and imports, and the only `unsafe` code in the crate (lib.rs denies it
//! everywhere else). The host (src/index.ts) talks to the module through plain exports over its linear memory:
//!
//! 1. `dd_abi()` once at load: the layout version of these exports. It also builds the op table, so an op name
//!    registered twice traps here, at load.
//! 2. `dd_alloc(len)`: room for the call's input, 8-aligned; 0 when memory can't grow. The host writes the op's name
//!    (UTF-8) and, at the next multiple of 8, the argument (wire.rs), and frees both with `dd_free(ptr, len)` after the
//!    call.
//! 3. `dd_call(op_ptr, op_len, in_ptr, in_len)`: runs the op, keeps its result and returns a handle to it (never 0).
//! 4. `dd_result_ptr(h)`, `dd_result_len(h)`: where the result's envelope (wire.rs) is, 8-aligned, and how long; the
//!    host copies it out, then `dd_result_free(h)`.
//!
//! A panic traps the module (panic = "abort"); the hook below first keeps its message, which the host reads with
//! `dd_panic_ptr()` and `dd_panic_len()` to say what failed. An instance that trapped is not used again.
//!
//! Memory: every allocation goes through `Steps` below, which grows the module's memory in steps of 64 MiB or more, so
//! a growth (which costs time in proportion to the whole memory) is rare. `dd_reserve(bytes)` makes room for a large
//! job in one growth, and `dd_live()` is how many bytes are allocated now (the memory's own size never goes down).
//! A request that can't be had is a trap, so what reads a file asks `room_for` first, and refuses the file. A design stops
//! growing at `MEMORY_STOP`, in words: see `Bound::stop` and `within_stop`.
//!
//! The imports, the game's own compressors on the host's side: `env.zstd_size(ptr, len, level) -> u32` (packages/zstd-wasm,
//! zstd 1.5.7) and `env.zlib_size(ptr, len, level) -> u32` (packages/zlib-wasm, zlib 1.3.2), each the compressed size of
//! `len` bytes at `ptr` at that level, or 0 when the compressor fails. And two for the files the core draws with:
//! `env.file_size(folder, name, name_len) -> i32`, the size of a bundled file the host can read, or -1, and
//! `env.file_take(at)`, which writes that file's bytes there.

#![allow(unsafe_code)]

/// The layout version of the exports below; src/index.ts checks it.
pub const ABI: u32 = 2;

// ------------------------------------------------------------------ memory

use crate::mesh::{Col, Val};
use crate::wire::SohError;
use std::alloc::{GlobalAlloc, Layout, System};
use std::mem::MaybeUninit;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;

/// The least the memory grows by.
const STEP: usize = 64 << 20;
/// What a request may need beyond its own size: headers, alignment, and free room lost between blocks.
const MARGIN: usize = 4 << 20;

static LIVE: AtomicUsize = AtomicUsize::new(0);
/// The last request of the running call that couldn't be had, in bytes; 0 for none. The standard library ends the module
/// after most of those without a panic, so without this the host would have only the trap's own words.
static REFUSED: AtomicUsize = AtomicUsize::new(0);

/// The most a design may take, whatever it is made of: 512 MiB short of the 4 GiB a module's memory can have, for what a
/// call needs on the way. An op that makes a design bigger is refused in words (`out_of_memory`) when that much is live
/// before it starts, or when what it made would pass it, and then nothing has changed. Undo, saves and questions go on: they
/// may use the rest. Past the checks, a request that fails ends the instance (SWITCH.md, "Out of memory").
pub const MEMORY_STOP: u64 = 7 << 29;

/// The refusal of an op that would take the design past `MEMORY_STOP`: the words a file that is too big gets, with a kind of
/// its own, which the loader throws as a refusal all the same.
#[cold]
pub fn out_of_memory() -> SohError {
    SohError { kind: "OutOfMemory", ..crate::format::errors::too_large() }
}

/// Refuses while more than `MEMORY_STOP` is live. A host build (cargo test) has no such end.
pub fn within_stop() -> Result<(), SohError> {
    if cfg!(target_arch = "wasm32") && live_bytes() as u64 > MEMORY_STOP { Err(out_of_memory()) } else { Ok(()) }
}

/// The bytes allocated now.
pub fn live_bytes() -> usize {
    LIVE.load(Relaxed)
}

/// The memory's size. A host build (cargo test) has no memory of its own to grow, so nothing here ever takes a step.
#[cfg(target_arch = "wasm32")]
pub fn memory_bytes() -> usize {
    // All 65,536 pages are one byte more than a usize holds.
    core::arch::wasm32::memory_size(0).saturating_mul(1 << 16)
}
#[cfg(not(target_arch = "wasm32"))]
pub fn memory_bytes() -> usize {
    usize::MAX
}

/// The standard allocator, with the live bytes counted and the memory grown in large steps.
struct Steps;

#[global_allocator]
static ALLOCATOR: Steps = Steps;

/// Whether a request of `n` bytes beside `live` ones may not fit in a memory of `size`.
fn needs_step(live: usize, n: usize, size: usize) -> bool {
    live.saturating_add(n).saturating_add(MARGIN) > size
}

/// Takes a block of `n` bytes and gives it back, so the allocator owns the room. When it can't be had nothing happens,
/// and this says so: the request that asked for it decides.
fn own(n: usize) -> bool {
    let Ok(l) = Layout::from_size_align(n.max(1), 16) else { return false };
    // SAFETY: the layout has a nonzero size; the block is given back at once with the layout it was taken with, and
    // nothing reads it.
    unsafe {
        let p = System.alloc(l);
        if !p.is_null() {
            System.dealloc(p, l);
        }
        !p.is_null()
    }
}

impl Steps {
    /// One request of `n` bytes, by the standard allocator's own function, with room made before it when it may not
    /// fit, and a whole step after it when memory grew all the same (its free room lay in pieces too small). `held` is
    /// the size of a block that `LIVE` no longer counts and that stays until its content has moved to the new one.
    #[inline]
    fn request(held: usize, n: usize, f: impl FnOnce() -> *mut u8) -> *mut u8 {
        let size = memory_bytes();
        if needs_step(live_bytes().saturating_add(held), n, size) {
            own(n.saturating_add(STEP));
        }
        let size = memory_bytes();
        let p = f();
        if memory_bytes() != size {
            own(STEP);
        }
        if p.is_null() {
            REFUSED.store(n.max(1), Relaxed);
        }
        p
    }
}

// SAFETY: every method passes its arguments on to the standard allocator's method of the same name and gives back what
// that gives; the blocks `own` takes are its own and are given back before it returns.
//
// `#[inline(never)]` on all four is needed for right code, not for speed. Outside this impl, LLVM takes a block that
// `__rust_alloc` gives as one that holds nothing yet. The allocator keeps each block's size in the 4 bytes before it. When
// `dealloc` is inlined where a block is made and freed, but the longer `alloc` is not, LLVM sees that size read from a
// block that holds nothing, takes any value for it, and the free traps ("psize >= size + min_overhead"). That needs no
// link-time optimizing, only such a function. Out of line, no caller sees the read. A plain wrapper that only forwards
// fails the same way (rustc 1.100.1, LLVM 23.1.5), so the fault is the compiler's; LLVM's work on it, still open:
// https://github.com/llvm/llvm-project/pull/228048 (an allocator and its deallocator "inlined asymmetrically").
// Before taking these off, build this module with `lto = "fat"` and open a design.
//
// `dealloc` and `realloc` write `LIVE` before the standard allocator reads the size of the block they are given, and that
// order has to stay. build/scan.mjs finds an inlined copy of a method by its write to `LIVE`. In a copy that the fault
// above has spoiled, all that follows the read may be gone, so a write that came after it would not be there to find.
unsafe impl GlobalAlloc for Steps {
    #[inline(never)]
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = Steps::request(0, l.size(), || unsafe { System.alloc(l) });
        if !p.is_null() {
            LIVE.fetch_add(l.size(), Relaxed);
        }
        p
    }

    #[inline(never)]
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = Steps::request(0, l.size(), || unsafe { System.alloc_zeroed(l) });
        if !p.is_null() {
            LIVE.fetch_add(l.size(), Relaxed);
        }
        p
    }

    #[inline(never)]
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        // In the harness module what is freed reads as NaN, so a view kept over it shows.
        #[cfg(feature = "harness")]
        unsafe {
            std::ptr::write_bytes(p, 0xff, l.size());
        }
        LIVE.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }

    #[inline(never)]
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        LIVE.fetch_sub(l.size(), Relaxed);
        let q = if n > l.size() { Steps::request(l.size(), n, || unsafe { System.realloc(p, l, n) }) } else { unsafe { System.realloc(p, l, n) } };
        // When it can't be had, the old block stays as it was.
        LIVE.fetch_add(if q.is_null() { l.size() } else { n }, Relaxed);
        q
    }
}

/// Makes room for `n` bytes in one growth, before a job that will take about that many: opening, importing, saving.
pub fn reserve(n: usize) {
    if live_bytes().saturating_add(n) > memory_bytes() {
        own(n);
    }
}

/// The most bytes that may be live, for what reads a file (`Bound`). In the module alone: a host build (cargo test) has
/// the machine's own memory, and its tests share one count of live bytes, so there `room_left` has no end.
static MOST_LIVE: AtomicUsize = AtomicUsize::new(usize::MAX);

/// While it lives, `room_for` allows `more` bytes over what was live when it was made, and no more than before.
pub use drydock_engine::runtime::Bound;

fn enter_bound(more: usize) -> usize {
    let before = MOST_LIVE.load(Relaxed);
    MOST_LIVE.store(before.min(live_bytes().saturating_add(more)), Relaxed);
    before
}

fn enter_stop() -> usize {
    let before = MOST_LIVE.load(Relaxed);
    MOST_LIVE.store(before.min(usize::try_from(MEMORY_STOP).unwrap_or(usize::MAX)), Relaxed);
    before
}

fn leave_bound(prev: usize) {
    MOST_LIVE.store(prev, Relaxed);
}

/// Wires `drydock_engine`'s safe runtime hooks to this crate's allocator and host imports (idempotent).
pub(crate) fn install_hooks() {
    drydock_engine::runtime::install(drydock_engine::runtime::HostHooks {
        live_bytes,
        memory_bytes,
        room_for,
        room_left,
        reserve,
        within_stop,
        out_of_memory,
        host_file,
        zstd_size,
        zlib_size,
        enter_bound,
        enter_stop,
        leave_bound,
    });
}

/// The bytes that may still be allocated: up to the 4 GiB of a 32-bit memory, or to the `Bound`.
pub fn room_left() -> usize {
    if cfg!(not(target_arch = "wasm32")) {
        return usize::MAX;
    }
    MOST_LIVE.load(Relaxed).saturating_sub(live_bytes())
}

/// Whether `n` bytes, and then `later` more, can be had: asked before a job whose size a file decides, as a request that
/// fails is a trap. Memory grows by `n` when it must; `later` is looked at only where memory is near its end. In a
/// host build it is yes.
pub fn room_for(n: usize, later: usize) -> bool {
    if cfg!(not(target_arch = "wasm32")) {
        return true;
    }
    let all = n.saturating_add(later).saturating_add(MARGIN);
    if all > room_left() {
        return false;
    }
    let (live, size) = (live_bytes(), memory_bytes());
    if size.checked_add(all).and_then(|s| s.checked_add(2 * STEP)).is_none() {
        // Near the end the free room may lie in pieces, and no growth makes up for it: only a block taken tells.
        return own(all);
    }
    !needs_step(live, n, size) || own(n.saturating_add(STEP)) || own(n.saturating_add(MARGIN))
}

/// A shared slice being written for the first time, one value after another, straight into the allocation it ends up
/// in. `Fill::new(n)` with the right count writes each value once: no zeros first, no copy after. With another count it
/// still gives the right slice, by copies. Nothing in it can be read before `done`.
///
/// Why its unsafe code is sound. `to` comes from the one `&mut` that `Arc::get_mut` gives, and stays good for reads and
/// writes of `cap` values as long as three things hold, which every method keeps:
/// - `buf` is alive and not given away: it is private, never cloned, and moving a `Fill` moves the pointer, not the block.
/// - Between `new` and `done` nothing goes through `buf`, not even to ask its length: a reference to the block made after
///   `to` would end `to`'s right to write there (the aliasing rules). So `cap` holds the length.
/// - `len <= cap`, and the first `len` values are written.
///
/// `done` is the one place that uses `buf` again. It takes the `Fill` by value, so no write can come after.
pub struct Fill<T: Copy> {
    buf: Arc<[MaybeUninit<T>]>,
    /// Where `buf`'s values start.
    to: *mut MaybeUninit<T>,
    /// How many values `buf` has room for.
    cap: usize,
    /// How many are written.
    len: usize,
}

impl<T: Copy> Fill<T> {
    pub fn new(count: usize) -> Fill<T> {
        let mut buf = Arc::<[T]>::new_uninit_slice(count);
        let to = Arc::get_mut(&mut buf).map_or(std::ptr::null_mut(), |b| b.as_mut_ptr());
        Fill { buf, to, cap: count, len: 0 }
    }

    /// The values written so far.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[cold]
    fn grow(&mut self, by: usize) {
        let mut next = Fill::new((self.cap * 2).max(self.len + by).max(24));
        // SAFETY: the first `len` values at `to` are written, and `next` is another block, with room for more than `len`.
        unsafe { std::ptr::copy_nonoverlapping(self.to, next.to, self.len) };
        next.len = self.len;
        *self = next;
    }

    #[inline(always)]
    pub fn push(&mut self, v: T) {
        if self.len == self.cap {
            self.grow(1);
        }
        // SAFETY: len < cap, so the place is inside the block, and `to` may write there (see `Fill`).
        unsafe { (*self.to.add(self.len)).write(v) };
        self.len += 1;
    }

    pub fn extend_from_slice(&mut self, s: &[T]) {
        if s.len() > self.cap - self.len {
            self.grow(s.len());
        }
        // SAFETY: there is room for `s` after the first `len` values, and `s` is no part of the block, as nothing gives a
        // reference to it before `done`.
        unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), self.to.add(self.len).cast::<T>(), s.len()) };
        self.len += s.len();
    }

    /// The values written, as a slice of exactly their number.
    pub fn done(self) -> Arc<[T]> {
        if self.len == self.cap {
            // SAFETY: all `cap` values, the whole of `buf`, are written, and `to` is not used again.
            unsafe { self.buf.assume_init() }
        } else {
            // SAFETY: the first `len` values at `to` are written, and `buf` is alive and unchanged while the slice is.
            Arc::from(unsafe { std::slice::from_raw_parts(self.to.cast::<T>(), self.len) })
        }
    }
}

// ------------------------------------------------------------------ numbers as their bytes

/// A column's values as their own bytes, for a patch (api/ops/mirror.rs). `Col::read` is the way back.
pub fn col_bytes<T: Val>(c: &Col<T>) -> &[u8] {
    let (at, n) = c.span();
    // SAFETY: `span` gives the start and the size of the column's own slice, whose address it exposed; the slice is alive
    // and unchanged while `c` is borrowed. A `Val` is an array of f64s or f32s (the trait is sealed), so it has no padding
    // and every byte is initialized. An empty slice's address is not null.
    unsafe { std::slice::from_raw_parts(at as *const u8, n as usize) }
}

/// The same for whole numbers.
pub fn u32_bytes(a: &[u32]) -> &[u8] {
    // SAFETY: u32s have no padding, u8 has no alignment needs, and the slice borrows `a`.
    unsafe { std::slice::from_raw_parts(a.as_ptr().cast::<u8>(), size_of_val(a)) }
}

// ------------------------------------------------------------------ calls

/// Bytes on an 8-byte boundary: the result buffers, so the host can read their typed arrays through views.
pub struct AlignedBuf {
    words: Vec<u64>,
    len: usize,
}

impl AlignedBuf {
    /// `len` zero bytes.
    pub fn zeroed(len: usize) -> AlignedBuf {
        AlignedBuf { words: vec![0; len.div_ceil(8)], len }
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn as_bytes(&self) -> &[u8] {
        // SAFETY: `words` holds at least `len` initialized bytes (len.div_ceil(8) u64s); u8 has no alignment needs and
        // every bit pattern is a valid u8; the slice borrows `self`, so the Vec can't move or change meanwhile.
        unsafe { std::slice::from_raw_parts(self.words.as_ptr().cast::<u8>(), self.len) }
    }

    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as in as_bytes, and the borrow is unique, as `&mut self` is.
        unsafe { std::slice::from_raw_parts_mut(self.words.as_mut_ptr().cast::<u8>(), self.len) }
    }

    /// Where the bytes start in memory.
    pub fn as_ptr(&self) -> *const u8 {
        self.words.as_ptr().cast::<u8>()
    }
}

/// How long the game's zstd 1.5.7 makes the frame of `bytes` at the level, by the host's `env.zstd_size`; None when it
/// fails. A host build (cargo test) has no host to ask, and refuses by name.
pub fn zstd_size(bytes: &[u8], level: i32) -> Result<Option<usize>, SohError> {
    #[cfg(target_arch = "wasm32")]
    {
        #[link(wasm_import_module = "env")]
        extern "C" {
            #[link_name = "zstd_size"]
            fn host_zstd_size(ptr: u32, len: u32, level: i32) -> u32;
        }
        // SAFETY: the host reads `len` bytes at `ptr` from this module's memory during the call and keeps no reference;
        // the slice is alive and unchanged for the call.
        Ok(made(unsafe { host_zstd_size(bytes.as_ptr() as u32, bytes.len() as u32, level) }))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (bytes, level);
        Err(no_host("zstd 1.5.7"))
    }
}

/// How long the game's zlib 1.3.2 makes the stream of `bytes` at the level (1 to 9), by the host's `env.zlib_size`; None
/// when it fails. A host build refuses by name, as zstd_size does.
pub fn zlib_size(bytes: &[u8], level: i32) -> Result<Option<usize>, SohError> {
    #[cfg(target_arch = "wasm32")]
    {
        #[link(wasm_import_module = "env")]
        extern "C" {
            #[link_name = "zlib_size"]
            fn host_zlib_size(ptr: u32, len: u32, level: i32) -> u32;
        }
        // SAFETY: as in zstd_size.
        Ok(made(unsafe { host_zlib_size(bytes.as_ptr() as u32, bytes.len() as u32, level) }))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (bytes, level);
        Err(no_host("zlib 1.3.2"))
    }
}

/// The bytes of file `name` in the host's folder of that number (render/library.rs), None when it has none to give. A host
/// build has none.
pub fn host_file(folder: u32, name: &str) -> Option<Vec<u8>> {
    #[cfg(target_arch = "wasm32")]
    {
        #[link(wasm_import_module = "env")]
        extern "C" {
            #[link_name = "file_size"]
            fn host_file_size(folder: u32, name: u32, len: u32) -> i32;
            #[link_name = "file_take"]
            fn host_file_take(at: u32);
        }
        // SAFETY: the host reads the name's bytes during the call and keeps no reference.
        let size = usize::try_from(unsafe { host_file_size(folder, name.as_ptr() as u32, name.len() as u32) }).ok()?;
        if !room_for(size, 0) {
            return None;
        }
        let mut out = vec![0u8; size];
        // SAFETY: the host writes the file it was just asked for, which is exactly `size` bytes, during the call.
        unsafe { host_file_take(out.as_mut_ptr() as u32) };
        Some(out)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = (folder, name);
        None
    }
}

/// A size the host gave: 0 is a failure, as no stream and no frame is empty.
#[cfg(target_arch = "wasm32")]
fn made(size: u32) -> Option<usize> {
    (size != 0).then_some(size as usize)
}

#[cfg(not(target_arch = "wasm32"))]
fn no_host(what: &str) -> SohError {
    SohError::new(format!("{what} runs only beside the WebAssembly module, whose host has it"))
}

#[cfg(target_arch = "wasm32")]
mod exports {
    use super::{AlignedBuf, ABI};
    use std::alloc::{alloc, dealloc, Layout};
    use std::cell::RefCell;

    thread_local! {
        /// The results the host hasn't freed yet: handle h is slot h - 1.
        static RESULTS: RefCell<Vec<Option<AlignedBuf>>> = const { RefCell::new(Vec::new()) };
        /// The last panic's message, for the host to read after the trap.
        static PANIC: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    }

    fn layout(len: u32) -> Option<Layout> {
        Layout::from_size_align(len.max(1) as usize, 8).ok()
    }

    /// The bytes at ptr, len in this module's memory (none when len is 0).
    ///
    /// SAFETY: the host gives a range it wrote within an allocation of dd_alloc, alive until it frees it after the call.
    unsafe fn bytes<'a>(ptr: u32, len: u32) -> &'a [u8] {
        if len == 0 {
            &[]
        } else {
            std::slice::from_raw_parts(ptr as usize as *const u8, len as usize)
        }
    }

    #[no_mangle]
    pub extern "C" fn dd_abi() -> u32 {
        std::panic::set_hook(Box::new(|info| {
            let text = info.to_string().into_bytes();
            PANIC.with(|p| {
                if let Ok(mut p) = p.try_borrow_mut() {
                    *p = text;
                }
            });
        }));
        let _ = crate::ops::table();
        super::install_hooks();
        ABI
    }

    #[no_mangle]
    pub extern "C" fn dd_alloc(len: u32) -> u32 {
        match layout(len) {
            // SAFETY: the layout has a nonzero size; a null result (memory can't grow) is returned as 0.
            Some(l) => unsafe { alloc(l) as usize as u32 },
            None => 0,
        }
    }

    #[no_mangle]
    pub extern "C" fn dd_free(ptr: u32, len: u32) {
        if ptr == 0 {
            return;
        }
        if let Some(l) = layout(len) {
            // SAFETY: the host frees each dd_alloc result once, with the len it asked for, so the layout is the one
            // it was allocated with.
            unsafe { dealloc(ptr as usize as *mut u8, l) }
        }
    }

    #[no_mangle]
    pub extern "C" fn dd_reserve(n: u32) {
        super::reserve(n as usize);
    }

    #[no_mangle]
    pub extern "C" fn dd_live() -> u32 {
        super::live_bytes() as u32
    }

    #[no_mangle]
    pub extern "C" fn dd_call(op_ptr: u32, op_len: u32, in_ptr: u32, in_len: u32) -> u32 {
        super::REFUSED.store(0, super::Relaxed);
        // SAFETY: see `bytes`; both ranges are the host's, written before this call.
        let (op, input) = unsafe { (bytes(op_ptr, op_len), bytes(in_ptr, in_len)) };
        let result = match std::str::from_utf8(op) {
            Ok(op) => crate::ops::call(op, input),
            Err(_) => crate::ops::call("", &[]),
        };
        RESULTS.with(|r| {
            let mut r = r.borrow_mut();
            let slot = match r.iter().position(Option::is_none) {
                Some(i) => {
                    r[i] = Some(result);
                    i
                }
                None => {
                    r.push(Some(result));
                    r.len() - 1
                }
            };
            slot as u32 + 1
        })
    }

    fn with_result<T>(h: u32, f: impl FnOnce(&AlignedBuf) -> T) -> Option<T> {
        RESULTS.with(|r| r.borrow().get((h as usize).wrapping_sub(1)).and_then(Option::as_ref).map(f))
    }

    #[no_mangle]
    pub extern "C" fn dd_result_ptr(h: u32) -> u32 {
        with_result(h, |b| b.as_ptr() as usize as u32).unwrap_or(0)
    }

    #[no_mangle]
    pub extern "C" fn dd_result_len(h: u32) -> u32 {
        with_result(h, |b| b.len() as u32).unwrap_or(0)
    }

    #[no_mangle]
    pub extern "C" fn dd_result_free(h: u32) {
        RESULTS.with(|r| {
            if let Some(slot) = r.borrow_mut().get_mut((h as usize).wrapping_sub(1)) {
                *slot = None;
            }
        });
    }

    /// One of the transcendental Math functions by number (crate::js::jsmath::by_id), doubles in and out with no wire:
    /// the harness module's, for a test of them.
    #[cfg(feature = "harness")]
    #[no_mangle]
    pub extern "C" fn dd_math(id: u32, x: f64, y: f64) -> f64 {
        crate::js::jsmath::by_id(id, x, y)
    }

    /// What to say after a trap: the panic's message, or, with none, that a request for memory failed in this call.
    fn last_words(f: impl Fn(&[u8]) -> u32) -> u32 {
        const FULL: &[u8] = b"the module's memory is full";
        PANIC.with(|p| match p.try_borrow() {
            Ok(p) if !p.is_empty() => f(&p),
            _ if super::REFUSED.load(super::Relaxed) > 0 => f(FULL),
            _ => 0,
        })
    }

    #[no_mangle]
    pub extern "C" fn dd_panic_ptr() -> u32 {
        last_words(|w| w.as_ptr() as usize as u32)
    }

    #[no_mangle]
    pub extern "C" fn dd_panic_len() -> u32 {
        last_words(|w| w.len() as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_taken_only_when_the_free_room_may_be_too_small() {
        let mib = 1 << 20;
        assert!(!needs_step(10 * mib, 2 * mib, 16 * mib));
        assert!(needs_step(10 * mib, 2 * mib + 1, 16 * mib));
        assert!(needs_step(usize::MAX - 5, 10, usize::MAX - 1));
        // A host build never steps.
        assert!(!needs_step(1 << 40, 1 << 30, memory_bytes()));
    }

    #[test]
    fn a_fill_gives_what_was_written_whatever_count_it_was_given() {
        for count in [0, 1, 5, 24, 25, 100, 1000] {
            let mut f = Fill::new(count);
            assert!(f.is_empty());
            for i in 0..50u64 {
                f.push([i, !i]);
            }
            f.extend_from_slice(&[[7, 7]; 50]);
            f.extend_from_slice(&[]);
            assert_eq!(f.len(), 100);
            let a = f.done();
            assert_eq!(a.len(), 100, "given {count}");
            assert!((0..50).all(|i| a[i as usize] == [i, !i]) && a[50..].iter().all(|x| *x == [7, 7]));
        }
        assert_eq!(Fill::<f64>::new(9).done().len(), 0);
        // With the right count the slice is the allocation it was written in.
        let mut f = Fill::new(3);
        let at = f.to as usize;
        f.extend_from_slice(&[1u32, 2, 3]);
        assert_eq!(f.done().as_ptr() as usize, at);
    }

    #[test]
    fn aligned_buffers_start_on_8_and_hold_their_length() {
        for len in [0, 1, 7, 8, 9, 1000] {
            let mut b = AlignedBuf::zeroed(len);
            assert_eq!(b.len(), len);
            assert_eq!(b.as_ptr() as usize % 8, 0);
            assert!(b.as_bytes().iter().all(|&x| x == 0));
            for (i, x) in b.as_bytes_mut().iter_mut().enumerate() {
                *x = i as u8;
            }
            assert!(b.as_bytes().iter().enumerate().all(|(i, &x)| x == i as u8));
        }
    }
}
