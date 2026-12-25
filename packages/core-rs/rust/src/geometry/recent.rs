// SPDX-License-Identifier: MIT
//! What a memo is made of when its answer has a key or can refuse. The original's RecentCache (geometry/recent.ts) kept
//! the last few answers of an object in a map beside it; here they sit in the object's own memo, as `Keyed`.

use crate::planned::Makers;
use crate::wire::SohError;
use std::sync::{Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The last MAX answers, newest first, each found by what it was made from. Nothing is made while it is locked.
pub struct Keyed<K, V, const MAX: usize> {
    held: Mutex<Vec<(K, V)>>,
}

impl<K, V, const MAX: usize> Default for Keyed<K, V, MAX> {
    fn default() -> Self {
        Keyed { held: Mutex::new(Vec::new()) }
    }
}

impl<K, V: Clone, const MAX: usize> Keyed<K, V, MAX> {
    /// The newest answer whose key `is` accepts.
    pub fn find(&self, mut is: impl FnMut(&K) -> bool) -> Option<V> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|(k, _)| is(k)).map(|(_, v)| v.clone())
    }

    pub fn set(&self, k: K, v: V) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.truncate(MAX.saturating_sub(1));
        held.insert(0, (k, v));
    }

    /// The answer for a key, made when it isn't there.
    pub fn get_or(&self, k: K, make: impl FnOnce() -> V) -> V
    where
        K: PartialEq,
    {
        if let Some(v) = self.find(|x| *x == k) {
            return v;
        }
        let v = make();
        self.set(k, v.clone());
        v
    }

    /// The same for an answer that can refuse; a refusal is not kept.
    pub fn get_or_try(&self, k: K, make: impl FnOnce() -> Result<V, SohError>) -> Result<V, SohError>
    where
        K: PartialEq,
    {
        if let Some(v) = self.find(|x| *x == k) {
            return Ok(v);
        }
        let v = make()?;
        self.set(k, v.clone());
        Ok(v)
    }
}

/// A `OnceLock`'s answer, made when it isn't there; a refusal is not kept.
pub fn once<T>(cell: &OnceLock<T>, make: impl FnOnce() -> Result<T, SohError>) -> Result<&T, SohError> {
    if let Some(x) = cell.get() {
        return Ok(x);
    }
    let x = make()?;
    Ok(cell.get_or_init(|| x))
}
