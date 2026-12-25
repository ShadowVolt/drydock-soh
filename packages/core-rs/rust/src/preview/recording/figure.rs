// SPDX-License-Identifier: MIT
//! The game's own body as it is drawn (a recorder of the game code (not in this repository)), and ours held against it: its measures, its bones and its skin.
//! ```text
//! figure 1
//! by OpenShoresMain@063e763
//! dna <the 24 bytes in hex> <male> <left-handed> <suit|uniform>
//! measure <pose> <middle over feet> <eye 3> <head 3>          the head level, at the beat's start
//! bones <pose> <seconds> <burden> <head tilt> <61 bones of 12: three rows of four>
//! skin <triangles> <see-through: 0 or 1> <piece>
//! corner <place 3> <normal 3> <u> <v> <shine> <top: 0 or 1> <4 bones> <4 weights>     three a triangle; an f32's bits in 8 hex digits
//! ```
//! Its bones stand about the waist in every pose, before the game moves one who lies to their head (DaCreature::CGOffset), and its triangles are clockwise; ours are neither, so theirs are turned to ours here.
//! For some bodies the game's own bones are no numbers (an angle out of a side too long); those are passed over.

use super::{Parted, Words};
use crate::figure::bones::{Posed, Skeleton, HEADS};
use crate::figure::skin3::figure_of;
use crate::figure::{Outfit, BONES};
use crate::format::errors::SohError;
use crate::preview::body::Pose;
use crate::preview::character::{Character, Dna, DNA_BYTES};
use crate::preview::figure::measures;
use std::collections::HashMap;

/// Place 3, normal 3, u, v, shine, top, then bone and weight four times.
pub type Corner = [f32; 18];

pub struct Recorded {
    pub who: Character,
    pub wears: Outfit,
    pub measured: Vec<(usize, Pose, [f64; 7])>,
    pub bones: Vec<(usize, Posed, Vec<f64>)>,
    pub skins: Vec<(usize, bool, String, Vec<Corner>)>,
}

/// Feet, and shares. The game works its bones out in f64 with angles in f32; ours may round elsewhere.
pub const SAME_BODY: f64 = 1e-4;

fn short(w: &mut Words) -> Result<f32, SohError> {
    let s = w.word()?;
    Some(s).filter(|s| s.len() == 8).and_then(|s| u32::from_str_radix(s, 16).ok()).map(f32::from_bits).ok_or_else(|| w.wrong(&format!("\"{s}\" isn't 8 hex digits")))
}

/// One that is no number is kept as such.
fn bone(w: &mut Words) -> Result<f64, SohError> {
    let s = w.of.clone().next().unwrap_or_default();
    match u64::from_str_radix(s, 16).map(f64::from_bits) {
        Ok(x) if s.len() == 16 && x.is_nan() => {
            w.word()?;
            Ok(x)
        }
        _ => w.number(),
    }
}

pub fn read_figure(text: &str) -> Result<Recorded, SohError> {
    let mut r = Recorded { who: Character::DEFAULT_HUMAN, wears: Outfit::Uniform, measured: vec![], bones: vec![], skins: vec![] };
    for (i, whole) in text.lines().enumerate() {
        let mut w = Words { line: i + 1, of: whole.split('#').next().unwrap_or_default().split_ascii_whitespace() };
        match w.of.next() {
            None => continue,
            Some("figure") if w.whole::<u32>()? == 1 => {}
            Some("by") => continue,
            Some("dna") => {
                let hex = w.word()?;
                let mut b = [0u8; DNA_BYTES];
                for (k, b) in b.iter_mut().enumerate() {
                    *b = hex.get(k * 2..k * 2 + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).ok_or_else(|| w.wrong("the DNA isn't 24 bytes"))?;
                }
                r.who = Character { dna: Dna::of_bytes(&b), male: w.flag()?, left_handed: w.flag()? };
                let s = w.word()?;
                r.wears = Outfit::from_name(s).ok_or_else(|| w.wrong(&format!("nobody wears \"{s}\"")))?;
            }
            Some("measure") => {
                let (pose, mut m) = (w.pose()?, [0.0; 7]);
                for x in &mut m {
                    *x = w.number()?;
                }
                r.measured.push((i + 1, pose, m));
            }
            Some("bones") => {
                let p = Posed { pose: w.pose()?, seconds: w.number()?, burden: w.number()? as f32, head: w.number()? as f32, turn: 0.0 };
                let all = (0..BONES * 12).map(|_| bone(&mut w)).collect::<Result<_, _>>()?;
                r.bones.push((i + 1, p, all));
            }
            Some("skin") => {
                let count: usize = w.whole()?;
                r.skins.push((i + 1, w.flag()?, w.word()?.to_owned(), Vec::with_capacity(count * 3)));
            }
            Some("corner") => {
                let mut c: Corner = [0.0; 18];
                for (k, x) in c.iter_mut().enumerate() {
                    *x = if (9..14).contains(&k) { w.whole::<u8>()?.into() } else { short(&mut w)? };
                }
                r.skins.last_mut().ok_or_else(|| w.wrong("a corner of no skin"))?.3.push(c);
            }
            Some("end") => break,
            Some(x) => return Err(w.wrong(&format!("\"{x}\" begins no line"))),
        }
        w.end()?;
    }
    Ok(r)
}

fn differs(line: usize, what: impl Fn(usize) -> String, theirs: &[f64], ours: &[f64]) -> Option<Parted> {
    let (k, theirs, ours) = super::differ(theirs, ours, SAME_BODY)?;
    Some(Parted { line, tick: None, what: what(k), theirs, ours, all_of_ours: String::new() })
}

/// All that isn't the same: the first number of each pose's measures, of each set of bones, and of the skin.
pub fn compare_figure(r: &Recorded) -> Result<Vec<Parted>, SohError> {
    let mut out = vec![];
    let m = measures(&r.who, r.wears == Outfit::Suit);
    for (line, pose, theirs) in &r.measured {
        let p = &m.poses[*pose as usize];
        let ours = [&[f64::from(p.middle_over_feet)][..], &p.eye, &p.head].concat();
        out.extend(differs(*line, |k| format!("{}: number {k} of middle, eye, head", pose.name()), theirs, &ours));
    }
    let s = Skeleton::of(&r.who, r.wears);
    for (line, p, theirs) in &r.bones {
        let ours: Vec<f64> = s.bones(p).iter().flatten().map(|x| f64::from(*x)).collect();
        let mut theirs = theirs.clone();
        if p.pose.origin_at_head() {
            let rest = s.rest();
            // The head one looks out of: the right one of two, or the left-handed's left.
            let m = &theirs[HEADS[usize::from(rest.heads > 1 && !r.who.left_handed)] * 12..][..12];
            let head: Vec<f64> = (0..3).map(|i| (0..3).map(|k| m[i * 4 + k] * rest.head[k]).sum::<f64>() + m[i * 4 + 3]).collect();
            theirs.chunks_exact_mut(12).for_each(|b| (0..3).for_each(|i| b[i * 4 + 3] -= head[i]));
        }
        theirs.iter_mut().zip(&ours).filter(|(t, _)| t.is_nan()).for_each(|(t, o)| *t = *o);
        out.extend(differs(*line, |k| format!("{p:?}: bone {}, number {}", k / 12, k % 12), &theirs, &ours));
    }
    if r.skins.is_empty() {
        return Ok(out);
    }
    // Turned from clockwise.
    let theirs: Vec<[Corner; 3]> = r.skins.iter().flat_map(|s| s.3.chunks_exact(3).map(|t| [t[0], t[2], t[1]])).collect();
    let ours: Vec<[Corner; 3]> = figure_of(&r.who, r.wears)?
        .skins
        .iter()
        .flat_map(|s| {
            let corner = move |i: u32| -> Corner {
                let i = i as usize;
                let (p, n, t, b, w) = (s.pos[i], s.normal[i], s.uv[i], s.bone[i].map(f32::from), s.weight[i]);
                [p[0], p[1], p[2], n[0], n[1], n[2], t[0], t[1], s.shine[i], s.top[i], b[0], b[1], b[2], b[3], w[0], w[1], w[2], w[3]]
            };
            s.faces.iter().map(move |f| f.map(corner))
        })
        .collect();
    let line = r.skins[0].0;
    out.extend(differs(line, |_| "triangles of the skin".into(), &[theirs.len() as f64], &[ours.len() as f64]));
    // How the triangles are shared out among skins is ours to choose, and so are their order and the corner each begins with. Every one of theirs takes one of ours with its middle at the same place, the same in all if there is one.
    let cell = |t: &[Corner; 3], k: usize| (f64::from(t[0][k] + t[1][k] + t[2][k]) / 3.0 * 100.0).floor() as i64;
    let mut near: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    ours.iter().enumerate().for_each(|(i, t)| near.entry([0, 1, 2].map(|k| cell(t, k))).or_default().push(i));
    let mut taken = vec![false; ours.len()];
    let flat = |t: &[Corner; 3], from: usize| (0..3).flat_map(|c| t[(from + c) % 3]).map(f64::from).collect::<Vec<f64>>();
    let mut wrong = vec![];
    for a in &theirs {
        let (at, whole) = ([0, 1, 2].map(|k| cell(a, k)), flat(a, 0));
        let around = (0..27).filter_map(|n| near.get(&[at[0] + n % 3 - 1, at[1] + n / 3 % 3 - 1, at[2] + n / 9 - 1])).flatten().copied();
        let best = around
            .filter(|i| !taken[*i])
            .flat_map(|i| (0..3).map(move |from| (i, from)))
            .map(|(i, from)| (flat(&ours[i], from).iter().zip(&whole).filter(|(x, y)| !matches!((*x - *y).abs(), d if d <= SAME_BODY)).count(), i, from))
            .min();
        match best {
            None => wrong.push(Parted { line, tick: None, what: format!("no triangle of ours near {:?}", &a[0][..3]), theirs: 1.0, ours: 0.0, all_of_ours: String::new() }),
            Some((count, i, from)) => {
                taken[i] = true;
                if count > 0 {
                    wrong.extend(differs(line, |k| format!("triangle near {:?}: {count} numbers, first corner {}, number {}", &a[0][..3], k / 18, k % 18), &whole, &flat(&ours[i], from)));
                }
            }
        }
    }
    let count = wrong.len();
    out.extend(wrong.into_iter().take(20).map(|p| Parted { all_of_ours: format!("one of {count} triangles that differ"), ..p }));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_is_read() {
        let corner = format!("corner{} 1{}{}", " 3f800000".repeat(9), " 7".repeat(4), " 3e800000".repeat(4));
        let bones = " 1.0".repeat(BONES * 12);
        assert!(read_figure("figure 1\nby hand\ndna 650d 0 0 suit\n").is_err());
        let r = read_figure(&format!("figure 1\ndna 650d8092801071168277586a54460582a254c27256141400 1 0 suit\nmeasure stand 3 0 1 2 0 0 1\nbones stand 0.5 1.0 0.0{bones}\nskin 1 1 :data/x\n{corner}\n{corner}\n{corner}\nend\n")).unwrap();
        assert_eq!((r.who, r.wears, r.bones[0].1.seconds), (Character::DEFAULT_HUMAN, Outfit::Suit, 0.5));
        assert_eq!((r.skins[0].3.len(), r.skins[0].3[2][9], r.skins[0].3[2][13], r.skins[0].3[2][17]), (3, 1.0, 7.0, 0.25));
    }
}
