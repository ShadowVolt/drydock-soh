// SPDX-License-Identifier: MIT
//! The two noises by the game's own code (a recorder of the game code (not in this repository): `noise-96.rgba` and `blue-64.gray`, bytes without a head), held against ours, byte for byte. `DRYDOCK_PLANETS` names the folder.

use super::super::said::{self, Said};
use super::*;

/// `place`: of a byte's number in the file.
fn compare(end: &str, ours: &[u8], place: impl Fn(usize) -> String) -> Said {
    let (name, path) = said::files(end).remove(0);
    let theirs = std::fs::read(path).unwrap();
    let mut said = Said::new(&name);
    said.hold(|| "its size".to_owned(), "the size", theirs.len() as f64, ours.len() as f64, 0.0);
    for (k, (a, b)) in theirs.iter().zip(ours).enumerate() {
        said.hold(|| place(k), "a byte", f64::from(*a), f64::from(*b), 0.0);
    }
    said
}

#[test]
fn the_noises_are_the_games() {
    const N: usize = NOISE_SIDE;
    const B: usize = BLUE_SIDE;
    let cells = compare("noise-96.rgba", &cloud_noise(), |k| format!("x {}, y {}, z {}, channel {}", k / 4 % N, k / 4 / N % N, k / 4 / N / N, k % 4));
    let blue = compare("blue-64.gray", &blue_noise(), |k| format!("x {}, y {}", k % B, k / B));
    said::finish(&[cells, blue]);
}
