// SPDX-License-Identifier: MIT
//! What the readers of the planets' recordings share (land_look/, weather/, cloud_noise/): the folder, its lines, the worlds a recorder of the game code (not in this repository) asked (its world.cpp, `s_Kinds`), and what a file's numbers came to.

use super::land_look::Wanted;
use super::world::{AirKind, Rolled, Zone, ROLLED};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// `DRYDOCK_PLANETS`: the folder of the game's answers.
pub fn folder() -> PathBuf {
    PathBuf::from(std::env::var("DRYDOCK_PLANETS").expect("DRYDOCK_PLANETS names no folder, so nothing was compared"))
}

/// Its files of a kind, by the end of their names, in order. None is a failure.
pub fn files(end: &str) -> Vec<(String, PathBuf)> {
    let folder = folder();
    let listed = std::fs::read_dir(&folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display()));
    let mut found: Vec<_> = listed.map(|e| e.unwrap().path()).filter_map(|p| Some((p.file_name()?.to_str()?.to_owned(), p))).filter(|(name, _)| name.ends_with(end)).collect();
    found.sort();
    assert!(!found.is_empty(), "no *{end} in {}, so nothing was compared", folder.display());
    found
}

/// The lines of an answer, each by its number and words. Its head is kept but for `by`.
pub fn lines(text: &str) -> impl Iterator<Item = (usize, Vec<&str>)> {
    text.lines().enumerate().map(|(k, l)| (k + 1, l.split_ascii_whitespace().collect::<Vec<_>>())).filter(|(_, words)| words.first().is_some_and(|w| *w != "by"))
}

/// Words that are all numbers, `least` of them or more.
pub fn numbers(file: &str, line: usize, words: &[&str], least: usize) -> Vec<f64> {
    let of: Vec<f64> = words.iter().map(|w| w.parse().unwrap_or_else(|_| panic!("{file} line {line}: \"{w}\" isn't a number"))).collect();
    assert!(of.len() >= least, "{file} line {line}: {} numbers, {least} at least were to come", of.len());
    of
}

/// The world of a `planet` line (its name left out): radius, zone, air, kind of air, water. None for one Drydock has no way to be: penumbral, or with air that no plant of ours breathes.
pub fn world(of: &[f64]) -> Option<Rolled> {
    let zone = *[Zone::Inferno, Zone::Inner, Zone::Habitable, Zone::Outer, Zone::Frigid].get(of[1] as usize)?;
    let air_kind = *[AirKind::Standard, AirKind::Tainted].get(of[3] as usize)?;
    Some(Rolled { name: "recorded", radius: of[0] as u32, zone, air: of[2] as u32, air_kind, water: of[4] as u32, style: None, craters: 0, look: Wanted::default(), ..ROLLED[0] })
}

struct Off {
    many: usize,
    far: f64,
    first: String,
}

/// What a file's numbers came to.
pub struct Said {
    file: String,
    compared: usize,
    /// The largest difference of any number, also of those near enough.
    largest: f64,
    /// Those too far off, by what they were.
    off: BTreeMap<&'static str, Off>,
}

impl Said {
    pub fn new(file: &str) -> Said {
        Said { file: file.to_owned(), compared: 0, largest: 0.0, off: BTreeMap::new() }
    }
    /// `place`: where this number is, asked only of the first one that is off.
    pub fn hold(&mut self, place: impl FnOnce() -> String, what: &'static str, theirs: f64, ours: f64, within: f64) {
        self.compared += 1;
        // Not a number is off without end, unless both are.
        let apart = if theirs == ours || (theirs.is_nan() && ours.is_nan()) { 0.0 } else { (theirs - ours).abs() };
        let apart = if apart.is_nan() { f64::INFINITY } else { apart };
        self.largest = self.largest.max(apart);
        if apart > within {
            let off = self.off.entry(what).or_insert_with(|| Off { many: 0, far: 0.0, first: format!("{}: theirs {theirs}, ours {ours}", place()) });
            off.many += 1;
            off.far = off.far.max(apart);
        }
    }
    /// A list of numbers. One of another length is a difference of its own, and as much as both have is held.
    pub fn hold_all<T: Copy + Into<f64>>(&mut self, place: impl Fn() -> String, what: &'static str, theirs: &[f64], ours: &[T], within: f64) {
        if theirs.len() != ours.len() {
            self.hold(|| format!("{}, how many of {what}", place()), "a length", theirs.len() as f64, ours.len() as f64, 0.0);
        }
        for (k, (a, b)) in theirs.iter().zip(ours).enumerate() {
            self.hold(|| format!("{}, number {k}", place()), what, *a, (*b).into(), within);
        }
    }
}

/// Says what every file came to, then fails if any was off or had nothing to compare.
pub fn finish(all: &[Said]) {
    let mut wrong = vec![];
    for said in all {
        println!("{}: {} numbers compared, the largest difference {:e}", said.file, said.compared, said.largest);
        if said.compared == 0 {
            wrong.push(format!("{}: nothing was compared", said.file));
        }
        wrong.extend(said.off.iter().map(|(what, o)| format!("{}: {what} is off {} times, by {:e} at most; first at {}", said.file, o.many, o.far, o.first)));
    }
    assert!(!all.is_empty(), "nothing was compared");
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
