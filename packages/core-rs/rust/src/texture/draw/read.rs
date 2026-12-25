// SPDX-License-Identifier: MIT
//! Reads drawPicture's list of steps: checks every field, turns lengths into pixels, moves spacings to ones that come out
//! whole where the picture repeats, and refuses what would take too long or hold too much before anything is drawn.

use super::fields::{Form as NoiseForm, Lines, NoiseField, Profile, Show, Threads};
use super::filters::{Levels, Warp};
use super::shapes::{Form, Place, Shapes};
use super::{Color, Frame, Kind, Mask, Paint, Picture, Step};
use crate::companion::surface_paint::BLENDS;
use crate::companion::Blend;
use crate::format::errors::SohError;
use crate::format::header::IMAGE_WRITE_LIMIT_PX;
use crate::js::json::Map;
use crate::js::jsmath::{cos, hypot2, sin};
use crate::js::jsnum::to_js_string;
use crate::model::args::{field, is_int};
use crate::texture::noise::{MAX_OCTAVES, MAX_SEED, OCTAVES};
use crate::wire::Value;

type Res<T> = Result<T, SohError>;

/// The most steps, points of a shape, places of one, and shapes a step draws.
const MAX_STEPS: usize = 100;
const MAX_POINTS: usize = 500;
const MAX_SHAPES: f64 = 200_000.0;
/// The most a call may take, in nanoseconds as reckoned below: some eight seconds. The figures a pixel are reasoned from what
/// each step does, not measured; twenty steps of soft noise at 2048 x 2048 come to about four seconds by them.
const MAX_WORK: f64 = 8e9;
/// The most pixels of grays kept at once for later steps: eight of 2048 x 2048, 128 MB.
const MAX_KEPT: f64 = 8.0 * 2048.0 * 2048.0;

const COMMON: &[&str] = &["kind", "name", "color", "ramp", "blend", "opacity", "mask"];
const SHAPE: &[&str] = &["shape", "size", "corner", "points", "width", "closed", "outline", "turn", "soft", "seed"];
/// Each kind and the fields that are its own.
const KINDS: [(&str, &[&str]); 10] = [
    ("fill", &[]),
    ("gradient", &["from", "to", "round"]),
    ("noise", &["size", "form", "octaves", "seed"]),
    ("lines", &["spacing", "width", "angle", "profile", "shift", "soft", "vary", "seed"]),
    ("threads", &["spacing", "width", "over", "under", "shift", "show", "soft", "vary", "seed"]),
    ("shape", &["at", "every", "shift", "vary"]),
    ("scatter", &["count", "grow", "tone", "where"]),
    ("blur", &["of", "by"]),
    ("levels", &["of", "from", "to", "middle"]),
    ("warp", &["of", "by", "size", "octaves", "seed"]),
];

fn list(names: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    names.into_iter().map(|n| n.as_ref().to_owned()).collect::<Vec<_>>().join(", ")
}

/// `n` numbers, each finite.
fn numbers(v: &Value, n: std::ops::RangeInclusive<usize>) -> Option<Vec<f64>> {
    let Value::List(l) = v else { return None };
    let all: Option<Vec<f64>> = l.iter().map(|x| if let Value::Num(x) = x { Some(*x).filter(|x| x.is_finite()) } else { None }).collect();
    all.filter(|l| n.contains(&l.len()))
}

fn pair(v: &Value) -> Option<[f64; 2]> {
    numbers(v, 2..=2).map(|l| [l[0], l[1]])
}

/// The fields of one object, and the words in front of a refusal of one.
struct Given<'a> {
    m: &'a Map,
    place: String,
    /// Pixels to one of the caller's lengths, and what those are.
    unit: f64,
    unit_name: &'static str,
}

impl<'a> Given<'a> {
    fn refuse<T>(&self, why: impl std::fmt::Display) -> Res<T> {
        Err(SohError::new(format!("{}: {why}. Nothing was drawn", self.place)))
    }

    /// A field, null going for left out.
    fn get(&self, k: &str) -> Option<&'a Value> {
        field(self.m, k).filter(|v| **v != Value::Null)
    }

    fn read<T>(&self, k: &str, what: &str, read: impl FnOnce(&Value) -> Option<T>) -> Res<Option<T>> {
        match self.get(k) {
            None => Ok(None),
            Some(v) => match read(v) {
                Some(x) => Ok(Some(x)),
                None => self.refuse(format_args!("{k} is {what}")),
            },
        }
    }

    fn need<T>(&self, k: &str, what: &str, read: impl FnOnce(&Value) -> Option<T>) -> Res<T> {
        match self.read(k, what, read)? {
            Some(x) => Ok(x),
            None => self.refuse(format_args!("{k} is needed: {what}")),
        }
    }

    fn within(&self, k: &str, lo: f64, hi: f64, or: f64) -> Res<f64> {
        let what = format!("a number from {} to {}", to_js_string(lo), to_js_string(hi));
        Ok(self.read(k, &what, |v| matches!(v, Value::Num(x) if (lo..=hi).contains(x)).then(|| number(v)))?.unwrap_or(or))
    }

    fn whole(&self, k: &str, lo: f64, hi: f64, or: f64) -> Res<u32> {
        let what = format!("a whole number from {} to {}", to_js_string(lo), to_js_string(hi));
        Ok(self.read(k, &what, |v| is_int(Some(v), lo, hi))?.unwrap_or(or) as u32)
    }

    fn yes(&self, k: &str) -> Res<bool> {
        Ok(self.read(k, "true or false", |v| if let Value::Bool(b) = v { Some(*b) } else { None })?.unwrap_or(false))
    }

    fn one_of<T: Copy>(&self, k: &str, words: &[(&str, T)]) -> Res<Option<T>> {
        let what = format!("one of {}", list(words.iter().map(|w| w.0)));
        self.read(k, &what, |v| if let Value::Str(s) = v { words.iter().find(|w| w.0 == s).map(|w| w.1) } else { None })
    }

    /// A length of 0 or more, in pixels.
    fn length(&self, k: &str) -> Res<Option<f64>> {
        self.read(k, &format!("a length in {}, 0 or more", self.unit_name), |v| Some(number(v)).filter(|x| *x >= 0.0 && x.is_finite())).map(|l| l.map(|x| x * self.unit))
    }

    /// A number for both ways, or one for each, in pixels.
    fn both(&self, k: &str, more: &str) -> Res<Option<[f64; 2]>> {
        let read = |v: &Value| if let Value::Num(x) = v { Some([*x, *x]) } else { pair(v) };
        let what = format!("a length in {}, or two of them in a list{more}", self.unit_name);
        Ok(self.read(k, &what, |v| read(v).filter(|l| l.iter().all(|x| *x >= 0.0 && x.is_finite())))?.map(|l| l.map(|x| x * self.unit)))
    }

    /// How far a step reaches: `by`, a few times the picture's longer side at most. Past that nothing more would be seen, and a blur
    /// adds up as many pixels at each row's start.
    fn reach(&self, f: &Frame) -> Res<Option<[f64; 2]>> {
        const MOST: usize = 4;
        let most = (MOST * f.w.max(f.h)) as f64;
        match self.both("by", ": across and down")? {
            Some(by) if by.iter().any(|x| *x > most) => self.refuse(format_args!("by is at most {MOST} times the picture's longer side, {} {} here", to_js_string(most / self.unit), self.unit_name)),
            by => Ok(by),
        }
    }

    fn point(&self, k: &str) -> Res<[f64; 2]> {
        Ok(self.need(k, &format!("a place [x, y] in {} from the top left corner", self.unit_name), pair)?.map(|x| x * self.unit))
    }

    fn range(&self, k: &str, lo: f64, hi: f64, or: [f64; 2]) -> Res<[f64; 2]> {
        let what = format!("[least, most], each from {} to {}", to_js_string(lo), to_js_string(hi));
        Ok(self.read(k, &what, |v| pair(v).filter(|r| r[0] <= r[1] && r[0] >= lo && r[1] <= hi))?.unwrap_or(or))
    }

    fn seed(&self) -> Res<u32> {
        self.whole("seed", 0.0, MAX_SEED, 1.0)
    }

    fn octaves(&self, or: f64) -> Res<u32> {
        self.whole("octaves", 1.0, MAX_OCTAVES, or)
    }

    fn told(&self, px: f64) -> String {
        format!("{} {}", to_js_string((px / self.unit * 1000.0).round() / 1000.0), self.unit_name)
    }
}

fn number(v: &Value) -> f64 {
    if let Value::Num(x) = v { *x } else { f64::NAN }
}

fn color(v: &Value) -> Option<Color> {
    let l = numbers(v, 3..=4)?;
    l.iter().all(|x| (0.0..=255.0).contains(x)).then(|| [0, 1, 2, 3].map(|k| l.get(k).map_or(1.0, |x| (*x / 255.0) as f32)))
}

const COLOR: &str = "[red, green, blue] or [red, green, blue, alpha], each from 0 to 255";

fn ramp(v: &Value) -> Option<Vec<(f32, Color)>> {
    let Value::List(l) = v else { return None };
    let stops: Option<Vec<(f32, Color)>> = l
        .iter()
        .map(|s| match s {
            Value::List(s) if s.len() == 2 => Some((Some(number(&s[0])).filter(|t| (0.0..=1.0).contains(t))? as f32, color(&s[1])?)),
            _ => None,
        })
        .collect();
    stops.filter(|s| (2..=32).contains(&s.len()) && s.windows(2).all(|w| w[0].0 < w[1].0))
}

/// The steps read so far, by name.
struct Named(Vec<Option<String>>);

impl Named {
    fn find(&self, g: &Given<'_>, k: &str, v: &Value) -> Res<usize> {
        if let Value::Str(s) = v {
            if let Some(i) = self.0.iter().position(|n| n.as_deref() == Some(s)) {
                return Ok(i);
            }
            let names = list(self.0.iter().flatten());
            return g.refuse(format_args!("{k} names \"{s}\", and no step before this one has that name{}", if names.is_empty() { String::new() } else { format!(" (there are {names})") }));
        }
        g.refuse(format_args!("{k} is the name of an earlier step"))
    }

    fn masks(&self, g: &Given<'_>) -> Res<Vec<Mask>> {
        let one = |v: &Value| match v {
            Value::Obj(m) => {
                if let Some((k, _)) = m.iter().find(|(k, _)| *k != "step" && *k != "invert") {
                    return g.refuse(format_args!("a mask is a step's name, or {{ step, invert }}; it has no field {}", k.as_str().unwrap_or("of that name")));
                }
                let inner = Given { m, place: format!("{}: mask", g.place), ..*g };
                Ok(Mask { step: self.find(g, "mask", field(m, "step").unwrap_or(&Value::Null))?, invert: inner.yes("invert")? })
            }
            v => Ok(Mask { step: self.find(g, "mask", v)?, invert: false }),
        };
        match g.get("mask") {
            None => Ok(vec![]),
            Some(Value::List(l)) if l.len() > 8 => g.refuse("a step takes at most 8 masks"),
            Some(Value::List(l)) => l.iter().map(one).collect(),
            Some(v) => Ok(vec![one(v)?]),
        }
    }
}

/// drawPicture's `picture`: { width, height, pxPerFt?, repeats?, steps }.
pub fn read_picture(v: &Value) -> Res<Picture> {
    let Value::Obj(m) = v else { return Err(SohError::new("drawPicture: the picture is { width, height, pxPerFt?, repeats?, steps }")) };
    let mut g = Given { m, place: "drawPicture".to_owned(), unit: 1.0, unit_name: "pixels" };
    const FIELDS: [&str; 5] = ["width", "height", "pxPerFt", "repeats", "steps"];
    if let Some((k, _)) = m.iter().find(|(k, _)| !FIELDS.iter().any(|f| *k == f)) {
        return g.refuse(format_args!("a picture has no field {}; it has {}", k.as_str().unwrap_or("of that name"), list(FIELDS)));
    }
    let most = f64::from(IMAGE_WRITE_LIMIT_PX);
    let side = |k: &str| g.need(k, &format!("a whole number of pixels from 1 to {IMAGE_WRITE_LIMIT_PX}"), |v| is_int(Some(v), 1.0, most));
    let (w, h) = (side("width")? as usize, side("height")? as usize);
    let wrap = g
        .read("repeats", "true, 'across', 'down' or false", |v| match v {
            Value::Bool(b) => Some([*b, *b]),
            Value::Str(s) if s == "across" => Some([true, false]),
            Value::Str(s) if s == "down" => Some([false, true]),
            _ => None,
        })?
        .unwrap_or([true, true]);
    if let Some(px) = g.read("pxPerFt", "the pixels to a foot, a number over 0, at most 100000", |v| Some(number(v)).filter(|x| *x > 0.0 && *x <= 1e5))? {
        (g.unit, g.unit_name) = (px / 12.0, "inches");
    }
    let frame = Frame { w, h, wrap };
    let Some(Value::List(steps)) = g.get("steps") else { return g.refuse("steps is the list of what to draw, from the bottom up") };
    if steps.is_empty() || steps.len() > MAX_STEPS {
        return g.refuse(format_args!("a picture takes 1 to {MAX_STEPS} steps, not {}", steps.len()));
    }
    let mut named = Named(vec![]);
    let mut out: Vec<Step> = vec![];
    let mut notes = vec![];
    for (n, v) in steps.iter().enumerate() {
        let place = format!("drawPicture: step {}", n + 1);
        let Value::Obj(m) = v else { return Err(SohError::new(format!("{place} is an object, like {{ kind: 'fill', color: [90, 90, 90] }}. Nothing was drawn"))) };
        let s = Given { m, place, ..g };
        let (step, name) = read_step(s, &frame, &named, &mut notes)?;
        let mut uses: Vec<usize> = step.masks.iter().map(|m| m.step).collect();
        match &step.kind {
            Kind::Blur { of, .. } | Kind::Levels { of, .. } | Kind::Warp { of, .. } => uses.extend(*of),
            Kind::Shapes(k) => uses.extend(k.place.standing_on()),
            _ => {}
        }
        uses.into_iter().for_each(|u| out[u].last_use = Some(n));
        out.push(step);
        named.0.push(name);
    }
    if let Some(n) = out.iter().position(|s| s.paint.is_none() && s.last_use.is_none() && !on_picture(&s.kind)) {
        return Err(SohError::new(format!("drawPicture: step {} has no color and no ramp, and no later step uses it, so it would do nothing. Nothing was drawn", n + 1)));
    }
    let picture = Picture { frame, steps: out, notes };
    refuse_too_much(&picture)?;
    Ok(picture)
}

/// Whether a step changes the picture so far, in place of making a gray.
fn on_picture(k: &Kind) -> bool {
    matches!(k, Kind::Blur { of: None, .. } | Kind::Levels { of: None, .. } | Kind::Warp { of: None, .. })
}

fn read_step(mut s: Given<'_>, f: &Frame, named: &Named, notes: &mut Vec<String>) -> Res<(Step, Option<String>)> {
    let Some((kind, own)) = (if let Some(Value::Str(k)) = s.get("kind") { KINDS.iter().find(|x| x.0 == k) } else { None }) else {
        return s.refuse(format_args!("kind is one of {}", list(KINDS.iter().map(|k| k.0))));
    };
    s.place = format!("{} ({kind})", s.place);
    let more: &[&str] = if matches!(*kind, "shape" | "scatter") { SHAPE } else { &[] };
    if let Some((k, _)) = s.m.iter().find(|(k, _)| !COMMON.iter().chain(*own).chain(more).any(|f| *k == f)) {
        return s.refuse(format_args!("it has no field {}; its own are {}, and every step's {}", k.as_str().unwrap_or("of that name"), if own.is_empty() { "none".to_owned() } else { list(own.iter().chain(more)) }, list(COMMON)));
    }
    let name = s.read("name", "a text of 1 to 60 characters", |v| if let Value::Str(t) = v { Some(t.clone()).filter(|t| (1..=60).contains(&t.chars().count())) } else { None })?;
    if let Some(n) = name.as_ref().filter(|n| named.0.iter().flatten().any(|m| m == *n)) {
        return s.refuse(format_args!("an earlier step is named \"{n}\" already"));
    }
    let of = s.get("of").map(|v| named.find(&s, "of", v)).transpose()?;
    let kind = match *kind {
        "fill" => Kind::Fill,
        "gradient" => gradient(&s, f)?,
        "noise" => {
            let form = s.one_of("form", &[("soft", NoiseForm::Soft), ("ridges", NoiseForm::Ridges), ("cells", NoiseForm::Cells), ("edges", NoiseForm::Edges)])?.unwrap_or(NoiseForm::Soft);
            if matches!(form, NoiseForm::Cells | NoiseForm::Edges) && s.get("octaves").is_some() {
                return s.refuse("octaves is for the forms soft and ridges");
            }
            let (step, per) = lattice(&s, f, notes)?;
            Kind::Noise(NoiseField { form, step, per, octaves: s.octaves(f64::from(OCTAVES))?, seed: s.seed()? })
        }
        "lines" => lines(&s, f, notes)?,
        "threads" => threads(&s, f, notes)?,
        "shape" | "scatter" => shapes(&s, f, named, *kind == "scatter", notes)?,
        "blur" => match s.reach(f)? {
            Some(by) => Kind::Blur { of, by },
            None => return s.refuse(format_args!("by is needed: how far an edge spreads, a length in {}, or [across, down]", s.unit_name)),
        },
        "levels" => {
            let ends = |k: &str| s.read(k, "[dark, light], each from 0 to 1", |v| pair(v).filter(|r| r.iter().all(|x| (0.0..=1.0).contains(x))));
            let from = ends("from")?.unwrap_or([0.0, 1.0]);
            if from[0] > from[1] {
                return s.refuse("from is [dark, light], the smaller first; to turn dark and light round, turn to round: [1, 0]");
            }
            Kind::Levels { of, levels: Levels::new(from, ends("to")?.unwrap_or([0.0, 1.0]), s.within("middle", 0.05, 20.0, 1.0)?) }
        }
        _ => {
            let Some(by) = s.reach(f)? else { return s.refuse(format_args!("by is needed: the furthest a place is moved, a length in {}, or [across, down]", s.unit_name)) };
            let (step, per) = lattice(&s, f, notes)?;
            Kind::Warp { of, warp: Warp { by: by.map(|b| b as f32), step, per, octaves: s.octaves(1.0)?, seed: s.seed()? } }
        }
    };
    let (flat, stops) = (s.read("color", COLOR, color)?, s.read("ramp", &format!("a list of 2 to 32 places and colors, [[0, color], ..., [1, color]], the places from 0 to 1 and rising; a color is {COLOR}"), ramp)?);
    let blend = s.one_of("blend", &BLENDS)?;
    if on_picture(&kind) && (flat.is_some() || stops.is_some() || blend.is_some() || name.is_some()) {
        return s.refuse("without of it changes the picture so far, so it takes no color, ramp, blend or name; to change a step's gray, name that step in of");
    }
    let paint = match (flat, stops) {
        (Some(_), Some(_)) => return s.refuse("give color or ramp, not both"),
        (Some(c), None) => Some(Paint::Color(c)),
        (None, Some(r)) => Some(Paint::Ramp(r)),
        (None, None) if name.is_none() && !on_picture(&kind) => return s.refuse("it has no color and no ramp, so nothing of it would show; give it one, or a name for later steps to use it by"),
        (None, None) => None,
    };
    let step = Step { kind, last_use: None, paint, blend: blend.unwrap_or(Blend::Normal), opacity: s.within("opacity", 0.0, 1.0, 1.0)? as f32, masks: named.masks(&s)? };
    Ok((step, name))
}

/// `asked` pixels moved to a length that goes into `side` a whole number of times, a multiple of `by`: how many times, and
/// the length.
fn whole_times(side: usize, asked: f64, by: u32) -> (u32, f64) {
    let side = side as f64;
    let n = (side / asked / f64::from(by)).round().max(1.0) * f64::from(by);
    (n as u32, side / n)
}

/// Says that a length was moved, when that is over 2%.
fn moved(s: &Given<'_>, what: &str, asked: f64, got: f64, notes: &mut Vec<String>) {
    if (got / asked - 1.0).abs() > 0.02 {
        let at = s.place.trim_start_matches("drawPicture: ");
        notes.push(format!("{at}: {what} is {} and not {}, so that it comes out whole and the picture repeats.", s.told(got), s.told(asked)));
    }
}

const WAYS: [&str; 2] = ["across", "down"];

/// A noise's `size`: cells to a pixel, and after how many it comes round.
fn lattice(s: &Given<'_>, f: &Frame, notes: &mut Vec<String>) -> Res<([f64; 2], [u32; 2])> {
    let Some(size) = s.both("size", ": across and down")? else { return s.refuse(format_args!("size is needed: how large a blotch is, a length in {}, or [across, down]", s.unit_name)) };
    if size.iter().any(|x| *x < 1.0) {
        return s.refuse(format_args!("size is under a pixel; the least here is {}", s.told(1.0)));
    }
    let (mut step, mut per) = ([0.0; 2], [0; 2]);
    for k in 0..2 {
        if f.wrap[k] {
            let (n, got) = whole_times(f.side(k), size[k], 1);
            // A blotch longer than the picture is one that runs all the way: that is what was asked for, as far as it goes.
            if size[k] < f.side(k) as f64 {
                moved(s, &format!("size {}", WAYS[k]), size[k], got, notes);
            }
            (step[k], per[k]) = (1.0 / got, n);
        } else {
            step[k] = 1.0 / size[k];
        }
    }
    Ok((step, per))
}

fn gradient(s: &Given<'_>, f: &Frame) -> Res<Kind> {
    let (from, to, round) = (s.point("from")?, s.point("to")?, s.yes("round")?);
    if from == to {
        return s.refuse("from and to are the same place");
    }
    if let Some(k) = (0..2).find(|k| !round && f.wrap[*k] && (from[*k] - to[*k]).abs() > 1e-9) {
        return s.refuse(format_args!(
            "a straight gradient that runs {} would show a seam where the picture repeats. Say repeats: {}, or use lines with one spacing over the whole side and the profile 'round'",
            WAYS[k],
            if f.wrap[1 - k] { format!("'{}'", WAYS[1 - k]) } else { "false".to_owned() }
        ));
    }
    Ok(Kind::Gradient { from, to, round })
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

fn lines(s: &Given<'_>, f: &Frame, notes: &mut Vec<String>) -> Res<Kind> {
    let Some(spacing) = s.length("spacing")? else { return s.refuse(format_args!("spacing is needed: from one line's middle to the next, a length in {}", s.unit_name)) };
    if spacing < 2.0 {
        return s.refuse(format_args!("spacing is under two pixels; the least here is {}", s.told(2.0)));
    }
    let angle = s.within("angle", -360.0, 360.0, 0.0)?;
    // At right angles to the lines: right angles exactly, so that lines along a side stay along it.
    let normal = if angle % 180.0 == 0.0 { [0.0, 1.0] } else if angle % 90.0 == 0.0 { [1.0, 0.0] } else { let a = angle.to_radians(); [-sin(a), cos(a)] };
    let mut per_px = normal.map(|n| n / spacing);
    let mut counts = [0i32; 2];
    if f.wrap[0] || f.wrap[1] {
        for k in (0..2).filter(|k| f.wrap[*k]) {
            counts[k] = (per_px[k] * f.side(k) as f64).round() as i32;
        }
        // Lines further apart than the picture is long: one, along the side they cross most.
        let most = usize::from((per_px[1] * f.h as f64).abs() >= (per_px[0] * f.w as f64).abs());
        if counts == [0, 0] && f.wrap[most] {
            counts[most] = if per_px[most] < 0.0 { -1 } else { 1 };
        }
        for k in (0..2).filter(|k| f.wrap[*k]) {
            per_px[k] = f64::from(counts[k]) / f.side(k) as f64;
        }
        if per_px == [0.0, 0.0] {
            return s.refuse("the lines are too far apart for one to come round. Use a smaller spacing");
        }
    }
    let got = 1.0 / hypot2(per_px[0], per_px[1]);
    moved(s, "spacing", spacing, got, notes);
    let now = [per_px[0] * got, per_px[1] * got];
    if normal[0] * now[0] + normal[1] * now[1] < 0.9994 {
        notes.push(format!("{}: the lines are turned a little, so that they meet themselves where the picture repeats.", s.place.trim_start_matches("drawPicture: ")));
    }
    let profile = s.one_of("profile", &[("flat", Profile::Flat), ("round", Profile::Round), ("ramp", Profile::Ramp)])?.unwrap_or(Profile::Flat);
    let width = s.length("width")?.unwrap_or(if profile == Profile::Flat { got * 0.5 } else { got }).min(got);
    if width <= 0.0 {
        return s.refuse("width is over 0");
    }
    Ok(Kind::Lines(Lines {
        per_px,
        width: width as f32,
        shift: s.read("shift", &format!("a length in {}", s.unit_name), |v| Some(number(v)).filter(|x| x.is_finite()))?.unwrap_or(0.0) * s.unit / got,
        profile,
        soft: s.length("soft")?.unwrap_or(0.0) as f32,
        vary: s.within("vary", 0.0, 1.0, 0.0)? as f32,
        seed: s.seed()?,
        same: gcd(counts[0].unsigned_abs(), counts[1].unsigned_abs()),
    }))
}

fn threads(s: &Given<'_>, f: &Frame, notes: &mut Vec<String>) -> Res<Kind> {
    const PAIR: &str = ": of the threads that run down, and of those that run across";
    let Some(asked) = s.both("spacing", PAIR)? else { return s.refuse(format_args!("spacing is needed: from one thread's middle to the next, a length in {}, or [of those that run down, of those that run across]", s.unit_name)) };
    let (over, under) = (s.whole("over", 1.0, 32.0, 1.0)?, s.whole("under", 1.0, 32.0, 1.0)?);
    let shift = s.whole("shift", 0.0, 63.0, 1.0)?;
    let whole = over + under;
    // After how many threads each way the crossings are the same again.
    let same = [whole, whole / gcd(whole, shift % whole)];
    let mut spacing = asked;
    for k in 0..2 {
        if f.wrap[k] && asked[k] > 0.0 {
            spacing[k] = whole_times(f.side(k), asked[k], same[k]).1;
            moved(s, ["spacing of the threads that run down", "spacing of the threads that run across"][k], asked[k], spacing[k], notes);
        }
        if spacing[k] < 2.0 {
            return s.refuse(format_args!("the threads would be {} apart, and under two pixels ({}) they can't be told apart. Make the picture larger or the spacing wider", s.told(spacing[k]), s.told(2.0)));
        }
    }
    let width = s.both("width", PAIR)?.unwrap_or(spacing.map(|x| x * 0.9));
    if width.contains(&0.0) {
        return s.refuse("width is over 0");
    }
    Ok(Kind::Threads(Threads {
        spacing,
        width: [0, 1].map(|k| width[k].min(spacing[k]) as f32),
        over,
        under,
        shift,
        show: s.one_of("show", &[("both", Show::Both), ("down", Show::Down), ("across", Show::Across)])?.unwrap_or(Show::Both),
        soft: s.length("soft")?.unwrap_or(0.0) as f32,
        vary: s.within("vary", 0.0, 1.0, 0.0)? as f32,
        seed: s.seed()?,
    }))
}

fn shapes(s: &Given<'_>, f: &Frame, named: &Named, scatter: bool, notes: &mut Vec<String>) -> Res<Kind> {
    #[derive(Clone, Copy, PartialEq)]
    enum Is {
        Box,
        Ellipse,
        Polygon,
        Path,
    }
    let is = s.need("shape", "'box', 'ellipse', 'polygon' or 'path'", |v| match v {
        Value::Str(t) => [("box", Is::Box), ("ellipse", Is::Ellipse), ("polygon", Is::Polygon), ("path", Is::Path)].iter().find(|w| w.0 == t).map(|w| w.1),
        _ => None,
    })?;
    let sized = matches!(is, Is::Box | Is::Ellipse);
    let stray = [("size", sized), ("corner", is == Is::Box), ("points", !sized), ("width", is == Is::Path), ("closed", is == Is::Path)];
    if let Some((k, _)) = stray.iter().find(|(k, fits)| !fits && s.get(k).is_some()) {
        return s.refuse(format_args!("{k} isn't for this shape: size is for a box or an ellipse, corner for a box, points for a polygon or a path, width and closed for a path"));
    }
    let form = if sized {
        let Some(size) = s.both("size", ": width and height")?.filter(|l| !l.contains(&0.0)) else { return s.refuse(format_args!("size is needed: [width, height] in {}, each over 0", s.unit_name)) };
        let half = size.map(|x| x * 0.5);
        if is == Is::Box { Form::Box { half, corner: s.length("corner")?.unwrap_or(0.0).min(half[0]).min(half[1]) } } else { Form::Ellipse { half } }
    } else {
        let least = if is == Is::Polygon { 3 } else { 2 };
        let what = format!("a list of {least} to {MAX_POINTS} places [x, y] in {}, from the shape's own place", s.unit_name);
        let points = s.need("points", &what, |v| if let Value::List(l) = v { l.iter().map(pair).collect::<Option<Vec<_>>>().filter(|l| (least..=MAX_POINTS).contains(&l.len())) } else { None })?;
        let points = points.into_iter().map(|p| p.map(|x| x * s.unit)).collect();
        if is == Is::Polygon {
            Form::Polygon(points)
        } else {
            let Some(width) = s.length("width")?.filter(|w| *w > 0.0) else { return s.refuse(format_args!("width is needed: how wide the path is, a length in {} over 0", s.unit_name)) };
            Form::Path { points, width, closed: s.yes("closed")? }
        }
    };
    let outline = s.length("outline")?;
    if outline == Some(0.0) {
        return s.refuse("outline is over 0; leave it out for the whole shape");
    }
    let mut turn = 0.0;
    let place = if scatter {
        let turned = s.read("turn", "[least, most] in degrees, or one number", |v| if let Value::Num(x) = v { Some([*x, *x]) } else { pair(v) }.filter(|r| r[0] <= r[1] && r.iter().all(|x| x.abs() <= 3600.0)))?;
        if s.get("count").is_none() {
            return s.refuse("count is needed: how many shapes");
        }
        Place::Strewn {
            count: s.whole("count", 1.0, MAX_SHAPES, 1.0)?,
            grow: s.range("grow", 0.01, 100.0, [1.0, 1.0])?,
            turn: turned.unwrap_or([0.0, 0.0]),
            tone: s.range("tone", 0.0, 1.0, [1.0, 1.0])?,
            standing_on: s.get("where").map(|v| named.find(s, "where", v)).transpose()?,
        }
    } else {
        turn = s.within("turn", -3600.0, 3600.0, 0.0)?;
        let vary = s.within("vary", 0.0, 1.0, 0.0)?;
        let every = s.both("every", ": across and down")?;
        if every.is_some() == s.get("at").is_some() {
            return s.refuse("give at (a place, or a list of places) or every (a grid's spacing, [across, down])");
        }
        match every {
            Some(every) => grid(s, f, every, vary, notes)?,
            None => {
                if s.get("shift").is_some() {
                    return s.refuse("shift is for a grid (every)");
                }
                let what = format!("a place [x, y] in {} from the top left corner, or a list of them", s.unit_name);
                let places = s.need("at", &what, |v| {
                    pair(v).map(|p| vec![p]).or_else(|| if let Value::List(l) = v { l.iter().map(pair).collect::<Option<Vec<_>>>().filter(|l| !l.is_empty()) } else { None })
                })?;
                Place::At { places: places.into_iter().map(|p| p.map(|x| x * s.unit)).collect(), vary }
            }
        }
    };
    let count = place.count().0;
    if count > MAX_SHAPES {
        return s.refuse(format_args!("it would draw {} shapes; one step draws at most {}. Space them further apart", to_js_string(count), to_js_string(MAX_SHAPES)));
    }
    Ok(Kind::Shapes(Shapes { form, outline, soft: s.length("soft")?.unwrap_or(0.0), turn, place, seed: s.seed()? }))
}

fn grid(s: &Given<'_>, f: &Frame, every: [f64; 2], vary: f64, notes: &mut Vec<String>) -> Res<Place> {
    if every.iter().any(|x| *x < 1.0) {
        return s.refuse(format_args!("every is under a pixel; the least here is {}", s.told(1.0)));
    }
    let shift = s.read("shift", &format!("a length in {}", s.unit_name), |v| Some(number(v)).filter(|x| x.is_finite()))?.unwrap_or(0.0) * s.unit;
    let (mut counts, mut step) = ([0; 2], every);
    for k in 0..2 {
        if f.wrap[k] {
            // Moved rows come in twos.
            (counts[k], step[k]) = whole_times(f.side(k), every[k], if k == 1 && shift != 0.0 { 2 } else { 1 });
            moved(s, &format!("every {}", WAYS[k]), every[k], step[k], notes);
        } else {
            counts[k] = (f.side(k) as f64 / every[k]).ceil() as u32;
        }
    }
    let mut shift = shift % step[0];
    if shift != 0.0 {
        if f.wrap[0] {
            shift *= step[0] / every[0];
        } else {
            // A row moved right leaves a place free at its start, so it begins one place further left.
            shift = shift.rem_euclid(step[0]) - step[0];
            counts[0] += 1;
        }
    }
    Ok(Place::Grid { counts, step, shift, vary })
}

/// What a step takes, in nanoseconds as reckoned from what it does at a pixel.
fn work_of(k: &Kind, px: f64) -> f64 {
    // The picture so far has four channels.
    let of = |of: &Option<usize>, one: f64| if of.is_some() { one } else { one * 4.0 };
    match k {
        Kind::Fill => px,
        Kind::Gradient { .. } => px * 8.0,
        Kind::Noise(n) => px * if matches!(n.form, NoiseForm::Soft | NoiseForm::Ridges) { 4.0 + 10.0 * f64::from(n.octaves) } else { 45.0 },
        Kind::Lines(_) => px * 15.0,
        Kind::Threads(_) => px * 15.0,
        Kind::Shapes(s) => px * 2.0 + s.work() * 8.0,
        Kind::Blur { of: o, .. } => px * of(o, 25.0),
        Kind::Levels { of: o, .. } => px * of(o, 4.0),
        Kind::Warp { of: o, warp } => px * (20.0 + 20.0 * f64::from(warp.octaves) + of(o, 5.0)),
    }
}

fn refuse_too_much(p: &Picture) -> Res<()> {
    let px = p.frame.pixels() as f64;
    // Laying it on, with its masks.
    let takes = |s: &Step| work_of(&s.kind, px) + px * (if s.paint.is_some() { 12.0 } else { 2.0 } + 2.0 * s.masks.len() as f64);
    let all: f64 = p.steps.iter().map(takes).sum();
    if all > MAX_WORK {
        let (n, most) = p.steps.iter().map(takes).enumerate().fold((0, 0.0), |a, b| if b.1 > a.1 { b } else { a });
        let what = match p.steps[n].kind {
            Kind::Shapes(_) => "fewer or smaller shapes there",
            Kind::Noise(_) | Kind::Warp { .. } => "fewer octaves there",
            _ => "fewer steps",
        };
        return Err(SohError::new(format!(
            "drawPicture: this is about {:.1} times the work one call may do; step {} alone takes {:.0}% of it. Make the picture smaller ({} x {} now), or ask for {what}. Nothing was drawn",
            all / MAX_WORK,
            n + 1,
            100.0 * most / all,
            p.frame.w,
            p.frame.h
        )));
    }
    let held = |n: usize| p.steps[..=n].iter().enumerate().filter(|(i, s)| s.last_use.is_some_and(|l| l >= n && *i <= n)).count() as f64;
    let most = (0..p.steps.len()).map(held).fold(0.0, f64::max);
    if most * px > MAX_KEPT {
        return Err(SohError::new(format!(
            "drawPicture: {most} named steps would be kept at once for later ones, and at {} x {} px at most {} can be. Make the picture smaller, or put the steps that use a name nearer to it. Nothing was drawn",
            p.frame.w,
            p.frame.h,
            (MAX_KEPT / px).floor()
        )));
    }
    Ok(())
}
