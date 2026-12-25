// SPDX-License-Identifier: MIT
//! The game's dice (g_Au.Dice()), seeded, so that the same start and the same wishes give the same crew; or the game's own throws out of a recording.

#[derive(Clone, Debug)]
pub struct Dice {
    state: u64,
    /// Throws to give before any of its own, the next one last.
    given: Vec<i32>,
}

impl Dice {
    pub fn seeded(seed: u64) -> Dice {
        Dice { state: seed, given: vec![] }
    }
    /// What `roll` is to answer, in order.
    pub fn given(mut throws: Vec<i32>) -> Dice {
        throws.reverse();
        Dice { state: 0, given: throws }
    }
    /// Roll(count, sides, add): the sum of `count` throws of 1 to `sides`, and `add`.
    pub fn roll(&mut self, count: u32, sides: u32, add: i32) -> i32 {
        if let Some(x) = self.given.pop() {
            return x;
        }
        (0..count).map(|_| (self.next() % u64::from(sides.max(1))) as i32 + 1).sum::<i32>() + add
    }
    /// SplitMix64.
    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.state ^ (self.state >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
}
