// SPDX-License-Identifier: MIT
//! Answers kept for a room's record, so a drag works out again only the rooms it touched.
//!
//! A record never changes: an edit puts a new `Arc` in its place. So an answer that depends on the record alone, in the
//! room's own frame, holds while that `Arc` does, whatever moves in the ship. A room that is only moved gets a new record
//! too; `carry` hands its answers on when nothing but its frame differs.

use crate::companion::RoomRecord;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::vec3::Vec3;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// What an answer is kept under: the record's address, and what else was asked (a turn per patch, a cell size), as bits.
type Under = (usize, u64);
type Held<K, T> = HashMap<Under, (Weak<K>, T)>;

/// A `static` beside the function whose answers it keeps. `Weak` holds the record's address, so no other record can take it.
pub struct Kept<K, T> {
    most: usize,
    held: Mutex<Option<Held<K, T>>>,
}

pub type RoomKept<T> = Kept<RoomRecord, T>;
/// The same for a part's faces, which never change either: what hangs on their shape alone holds while the part keeps them.
pub type MeshKept<T> = Kept<Mesh, T>;

impl<K, T: Clone> Kept<K, T> {
    pub const fn new(most: usize) -> Kept<K, T> {
        Kept { most, held: Mutex::new(None) }
    }

    /// The answer for a record, or the one `make` gives, which is kept. A refusal is not. `make` may ask for others.
    pub fn get_or(&self, r: &Arc<K>, asked: u64, make: impl FnOnce() -> Result<T, SohError>) -> Result<T, SohError> {
        let under = (Arc::as_ptr(r) as usize, asked);
        if let Some(v) = self.with(|h| h.get(&under).map(|x| x.1.clone())) {
            return Ok(v);
        }
        let v = make()?;
        self.with(|h| {
            // What a record or a part that is gone had is of no use to anybody, and may be large.
            h.retain(|_, (r, _)| r.strong_count() > 0);
            if h.len() >= self.most {
                h.clear();
            }
            h.insert(under, (Arc::downgrade(r), v.clone()));
        });
        Ok(v)
    }

    /// The answers for `from` held for `to` as well: a record that says the same in the room's own frame.
    pub fn carry(&self, from: &Arc<K>, to: &Arc<K>) {
        let (a, b) = (Arc::as_ptr(from) as usize, Arc::as_ptr(to) as usize);
        self.with(|h| {
            let same: Vec<_> = h.iter().filter(|(k, _)| k.0 == a).map(|(k, v)| ((b, k.1), (Arc::downgrade(to), v.1.clone()))).collect();
            h.extend(same);
        });
    }

    fn with<R>(&self, f: impl FnOnce(&mut Held<K, T>) -> R) -> R {
        f(self.held.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(HashMap::new))
    }
}

/// A 64-bit hash of numbers (FNV-1a).
pub(super) struct Print(pub u64);

impl Print {
    pub fn new() -> Print {
        Print(0xcbf2_9ce4_8422_2325)
    }

    pub fn put(&mut self, x: f64) {
        for b in x.to_bits().to_le_bytes() {
            self.0 = (self.0 ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }

    /// A place in a room's frame, to the millionth of a foot: what moved with its room has the same place there but for rounding.
    pub fn near(&mut self, p: &Vec3) {
        // Adding 0 makes one of its two zeros.
        p.iter().for_each(|x| self.put((x * 1e6).round() + 0.0));
    }
}

/// Answers kept under a `Print` alone, for what is made anew at every step of a drag and is still the same.
pub(super) struct PrintKept<T> {
    most: usize,
    held: Mutex<Option<HashMap<u64, T>>>,
}

impl<T: Clone> PrintKept<T> {
    pub const fn new(most: usize) -> PrintKept<T> {
        PrintKept { most, held: Mutex::new(None) }
    }

    pub fn get_or(&self, print: u64, make: impl FnOnce() -> Result<T, SohError>) -> Result<T, SohError> {
        let held = || self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(v) = held().as_ref().and_then(|h| h.get(&print).cloned()) {
            return Ok(v);
        }
        let v = make()?;
        let mut h = held();
        let h = h.get_or_insert_with(HashMap::new);
        if h.len() >= self.most {
            h.clear();
        }
        h.insert(print, v.clone());
        Ok(v)
    }
}
