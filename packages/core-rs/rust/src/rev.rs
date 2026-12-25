// SPDX-License-Identifier: MIT
//! Identity: `Rev` stands for the TypeScript core's `===` on designs, part lists and parts (data-layout.md, section 3).
//!
//! - A function gives back its input (the same `Arc`) exactly where the oracle returns its input object, and mints a new
//!   `Rev` wherever the oracle builds a new object, even when every byte is the same.
//! - Equal `Rev`s mean equal content. An undone state comes back with the `Rev`s it had.
//! - A `Rev` belongs to the instance that minted it: it never goes into a file, a patch or another instance.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct Rev(pub u64);

static NEXT: AtomicU64 = AtomicU64::new(1);

impl Rev {
    /// A number no other object of this instance has.
    pub fn mint() -> Rev {
        Rev(NEXT.fetch_add(1, Relaxed))
    }

    /// The number as JavaScript holds it, for a label or a cache key beside this instance. It stays under 2^53, where
    /// every whole number is a double: past it two objects would read as one, so that is a trap.
    pub fn as_number(self) -> f64 {
        assert!(self.0 < 1 << 53, "more objects made than JavaScript can number");
        self.0 as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_is_new_and_later_ones_are_greater() {
        let (a, b) = (Rev::mint(), Rev::mint());
        assert!(a < b && a.as_number() < b.as_number());
    }

    #[test]
    #[should_panic(expected = "more objects made")]
    fn a_number_javascript_cannot_hold_traps() {
        Rev(1 << 53).as_number();
    }
}
