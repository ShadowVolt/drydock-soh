// SPDX-License-Identifier: MIT
//! Which parts own the pixels of a picture (render/pixel-owners.ts).

use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The parts that own one or more image pixels, ascending.
pub fn pixel_owners(surface: &[i32], big_w: u32, ss: u32) -> Vec<i32> {
    let (w, ss) = (big_w as usize, ss as usize);
    let counted = |x: usize, y: usize| {
        let i = y * w + x;
        let s = surface[i];
        s < 0 || (x > 0 && surface[i - 1] == s) || (x + 1 < w && surface[i + 1] == s) || (y > 0 && surface[i - w] == s) || (y + 1 < w && surface[i + w] == s)
    };
    let mut parts: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
    let mut block: Vec<i32> = Vec::with_capacity(ss * ss);
    for y in (0..w).step_by(ss) {
        for x in (0..w).step_by(ss) {
            // The pixel's counted samples, with how many times each part (or the sky) is seen there.
            block.clear();
            for sy in y..y + ss {
                block.extend((x..x + ss).filter(|&sx| counted(sx, sy)).map(|sx| surface[sy * w + sx]));
            }
            let times = |s: i32| block.iter().filter(|b| **b == s).count();
            let best = block.iter().map(|s| times(*s)).max().unwrap_or(0);
            parts.extend(block.iter().filter(|s| **s >= 0 && times(**s) == best));
        }
    }
    parts.into_iter().collect()
}
