// SPDX-License-Identifier: MIT
//! A layer's mask worked out from the ship's shape: rules, one after another, each a place on the ship said in feet (near an
//! edge, between two heights, facing a way, on a set of faces), and noise that eats into what they give. Only the recipe is
//! kept; texture/paint/shape_mask.rs draws it whenever the sheet is drawn, so it follows the shape. A mask says where a
//! layer shows, and nothing in one is a light or a shadow.
//!
//! In the file: `{ rules: [...], noise?, faces? }`, in the place of `{ file }` and `{ faces }`. A Drydock that doesn't know
//! it keeps the whole stack as it was read, and shows the last committed sheet.

use super::given::{has_other_keys, list, num, nums, obj, one_of, plain_num_list, str_value, word, Out};
use super::surface_uv::{read_face, write_face};
use super::types::{FaceOwn, LayerMask};
use crate::js::json::Map;
use crate::js::jsnum::to_js_string;
use crate::model::args::{is_int, quoted};
use crate::model::mat4::{apply_point, apply_vector, determinant3, Mat4};
use crate::texture::noise::MAX_SEED;
use crate::vec3::{length, Vec3};
use crate::wire::Value;

/// How a rule goes with what the rules before it give.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MaskHow {
    /// Where both are.
    Both,
    /// Where either is.
    Either,
    /// Where the others are, and this one isn't. As the first rule: everywhere it isn't.
    Not,
}

/// What a height is counted from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MaskOver {
    /// The ship's own zero.
    Ship,
    /// The floor of the room a face is in. A face in no room is at no height.
    Floor,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MaskToward {
    Up,
    Down,
    /// A direction in the ship, of any length.
    Way(Vec3),
}

/// Where a rule holds. Each `fade` lies inside: the rule ends where its other numbers say, and is whole `fade` short of there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MaskBy {
    /// Within `within` feet of an edge whose two faces turn by more than `sharper` degrees, outward (`outer`) or into a corner.
    Edge { outer: bool, within: f64, fade: f64, sharper: f64 },
    /// Between two heights in feet; at least one is there.
    Height { from: Option<f64>, to: Option<f64>, over: MaskOver, fade: f64 },
    /// Where the surface faces a way, within `within` degrees.
    Facing { toward: MaskToward, within: f64, fade: f64 },
    /// On the mask's own faces (`ShapeMask::faces`).
    Faces,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MaskRule {
    pub how: MaskHow,
    pub by: MaskBy,
}

/// Noise that eats into a mask from its borders: `size` feet a blotch, `amount` of its reach at most (0 to 1).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct MaskNoise {
    pub size: f64,
    pub amount: f64,
    pub seed: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ShapeMask {
    /// At least one.
    pub rules: Vec<MaskRule>,
    pub noise: Option<MaskNoise>,
    /// The faces of the one rule that is by faces; there exactly when that rule is.
    pub faces: Option<Vec<FaceOwn>>,
}

impl LayerMask {
    /// The set of faces a mask names, whichever kind it is.
    pub fn faces(&self) -> Option<&Vec<FaceOwn>> {
        match self {
            LayerMask::Faces(f) => Some(f),
            LayerMask::Shape(s) => s.faces.as_ref(),
            LayerMask::File { .. } => None,
        }
    }

    /// The same mask on another set of faces; one that names none stays as it is.
    #[must_use]
    pub fn with_faces(&self, faces: Vec<FaceOwn>) -> LayerMask {
        match self {
            LayerMask::Faces(_) => LayerMask::Faces(faces),
            LayerMask::Shape(s) if s.faces.is_some() => LayerMask::Shape(ShapeMask { faces: Some(faces), ..s.clone() }),
            _ => self.clone(),
        }
    }
}

/// The most rules in a mask, and the farthest a rule reaches, in feet.
pub const MAX_RULES: usize = 16;
pub const MAX_REACH_FT: f64 = 100.0;
/// The least a distance can be, in feet.
const LEAST_FT: f64 = 0.001;
const FAR_FT: f64 = 1e6;
/// What is meant when a field is left out.
pub const SHARPER_DEG: f64 = 30.0;
const HEIGHT_FADE_FT: f64 = 0.5;
const FACING_WITHIN_DEG: f64 = 60.0;
const FACING_FADE_DEG: f64 = 20.0;
const NOISE_AMOUNT: f64 = 0.5;

const HOWS: [(&str, MaskHow); 3] = [("both", MaskHow::Both), ("either", MaskHow::Either), ("not", MaskHow::Not)];
const OVERS: [(&str, MaskOver); 2] = [("ship", MaskOver::Ship), ("floor", MaskOver::Floor)];

/// A number of a rule from `lo` to `hi`, or `other` when it is left out.
fn within_of(m: &Map, k: &str, lo: f64, hi: f64, unit: &str, other: Option<f64>) -> Result<f64, String> {
    match m.get(k) {
        None | Some(Value::Undef) => other.ok_or_else(|| format!("it needs `{k}`, in {unit}")),
        v => num(v).filter(|x| (lo..=hi).contains(x)).map(|x| x + 0.0).ok_or_else(|| format!("`{k}` is a number of {unit} from {} to {}", to_js_string(lo), to_js_string(hi))),
    }
}

fn read_rule(v: &Value) -> Result<MaskRule, String> {
    let m = obj(v).ok_or("a rule is { kind, how?, ... }")?;
    let how = match m.get("how") {
        None | Some(Value::Undef) => MaskHow::Both,
        v => one_of(v, &HOWS).ok_or("`how` is 'both', 'either' or 'not'")?,
    };
    let Some(Value::Str(kind)) = m.get("kind") else { return Err("its `kind` is 'outer-edge', 'inner-corner', 'height', 'facing' or 'faces'".to_owned()) };
    let (by, known): (MaskBy, &[&str]) = match kind.as_str() {
        "outer-edge" | "inner-corner" => {
            let within = within_of(m, "within", LEAST_FT, MAX_REACH_FT, "feet", None)?;
            let fade = within_of(m, "fade", 0.0, within, "feet", Some(within))?;
            (MaskBy::Edge { outer: kind == "outer-edge", within, fade, sharper: within_of(m, "sharper", 1.0, 179.0, "degrees", Some(SHARPER_DEG))? }, &["within", "fade", "sharper"])
        }
        "height" => {
            let end = |k: &str| match m.get(k) {
                None | Some(Value::Undef | Value::Null) => Ok(None),
                _ => within_of(m, k, -FAR_FT, FAR_FT, "feet", None).map(Some),
            };
            let (from, to) = (end("from")?, end("to")?);
            match (from, to) {
                (None, None) => return Err("a height needs `from`, `to` or both, in feet".to_owned()),
                (Some(a), Some(b)) if a >= b => return Err("the height `from` is below the height `to`".to_owned()),
                _ => {}
            }
            let over = match m.get("over") {
                None | Some(Value::Undef) => MaskOver::Ship,
                v => one_of(v, &OVERS).ok_or("`over` is 'ship' or 'floor'")?,
            };
            (MaskBy::Height { from, to, over, fade: within_of(m, "fade", 0.0, MAX_REACH_FT, "feet", Some(HEIGHT_FADE_FT))? }, &["from", "to", "over", "fade"])
        }
        "facing" => {
            let toward = match m.get("toward") {
                Some(Value::Str(s)) if s == "up" => MaskToward::Up,
                Some(Value::Str(s)) if s == "down" => MaskToward::Down,
                v => nums::<3>(v).filter(|w| length(w) > 1e-6).map(MaskToward::Way).ok_or("`toward` is 'up', 'down' or a direction [x, y, z]")?,
            };
            let within = within_of(m, "within", 1.0, 180.0, "degrees", Some(FACING_WITHIN_DEG))?;
            (MaskBy::Facing { toward, within, fade: within_of(m, "fade", 0.0, within, "degrees", Some(FACING_FADE_DEG.min(within)))? }, &["toward", "within", "fade"])
        }
        "faces" => (MaskBy::Faces, &[]),
        _ => return Err(format!("its `kind` is 'outer-edge', 'inner-corner', 'height', 'facing' or 'faces', not {}", quoted(m.get("kind")))),
    };
    if let Some((k, _)) = m.iter().find(|(k, _)| !["kind", "how"].iter().chain(known).any(|n| *k == n)) {
        return Err(format!("a rule by '{kind}' has no field `{k}`"));
    }
    Ok(MaskRule { how, by })
}

fn read_noise(v: &Value) -> Result<MaskNoise, String> {
    let m = obj(v).filter(|m| !has_other_keys(m, &["size", "amount", "seed"])).ok_or("a mask's noise is { size, amount?, seed? }")?;
    let seed = match m.get("seed") {
        None | Some(Value::Undef) => 1.0,
        v => is_int(v, 0.0, MAX_SEED).ok_or_else(|| format!("the noise's `seed` is a whole number from 0 to {MAX_SEED}"))?,
    };
    let of = |why: String| format!("the mask's noise: {why}");
    Ok(MaskNoise { size: within_of(m, "size", 0.01, 1000.0, "feet", None).map_err(of)?, amount: within_of(m, "amount", 0.0, 1.0, "parts of one", Some(NOISE_AMOUNT)).map_err(of)?, seed: seed as u32 })
}

/// A mask by the ship's shape, from the object that has its `rules`; why it isn't one as the end of a sentence.
pub(crate) fn read_shape_mask(m: &Map) -> Result<ShapeMask, String> {
    if has_other_keys(m, &["rules", "noise", "faces"]) {
        return Err("a mask by the ship's shape is { rules, noise?, faces? }".to_owned());
    }
    let rules = list(m.get("rules")).filter(|l| !l.is_empty() && l.len() <= MAX_RULES).ok_or_else(|| format!("a mask's `rules` are a list of 1 to {MAX_RULES}"))?;
    let rules = rules.iter().enumerate().map(|(i, r)| read_rule(r).map_err(|why| format!("rule {} of the mask: {why}", i + 1))).collect::<Result<Vec<_>, _>>()?;
    let faces = match m.get("faces") {
        None | Some(Value::Undef) => None,
        v => Some(list(v).ok_or("a mask's `faces` are a list")?.iter().map(|f| read_face(f).map_err(|why| format!("one of its mask's faces can't be read: {why}"))).collect::<Result<Vec<_>, _>>()?),
    };
    let by_faces = rules.iter().filter(|r| r.by == MaskBy::Faces).count();
    if by_faces > 1 {
        return Err("a mask has one rule by 'faces' at most: put all the faces in it".to_owned());
    }
    if (by_faces == 1) != faces.is_some() {
        return Err("a rule by 'faces' and the mask's list of `faces` go together: one is there without the other".to_owned());
    }
    let noise = match m.get("noise") {
        None | Some(Value::Undef | Value::Null) => None,
        Some(v) => Some(read_noise(v)?),
    };
    Ok(ShapeMask { rules, noise, faces })
}

fn write_rule(r: &MaskRule) -> Value {
    let kind = match r.by {
        MaskBy::Edge { outer: true, .. } => "outer-edge",
        MaskBy::Edge { .. } => "inner-corner",
        MaskBy::Height { .. } => "height",
        MaskBy::Facing { .. } => "facing",
        MaskBy::Faces => "faces",
    };
    let out = Out::new().put("kind", str_value(kind)).put("how", word(r.how, &HOWS));
    let n = Value::Num;
    match r.by {
        MaskBy::Edge { within, fade, sharper, .. } => out.put("within", n(within)).put("fade", n(fade)).put("sharper", n(sharper)),
        MaskBy::Height { from, to, over, fade } => out.maybe("from", from.map(n)).maybe("to", to.map(n)).put("over", word(over, &OVERS)).put("fade", n(fade)),
        MaskBy::Facing { toward, within, fade } => {
            let toward = match toward {
                MaskToward::Up => str_value("up"),
                MaskToward::Down => str_value("down"),
                MaskToward::Way(w) => plain_num_list(&w),
            };
            out.put("toward", toward).put("within", n(within)).put("fade", n(fade))
        }
        MaskBy::Faces => out,
    }
    .done()
}

pub(crate) fn write_shape_mask(s: &ShapeMask) -> Value {
    let noise = s.noise.map(|x| Out::new().put("size", Value::Num(x.size)).put("amount", Value::Num(x.amount)).put("seed", Value::Num(f64::from(x.seed))).done());
    Out::new()
        .put("rules", Value::List(s.rules.iter().map(write_rule).collect()))
        .maybe("noise", noise)
        .maybe("faces", s.faces.as_ref().map(|f| Value::List(f.iter().map(write_face).collect())))
        .done()
}

/// The mask after the whole ship went by `m`: its distances grow with it, a height goes where that height went, and a
/// direction turns. Up and down stay up and down. The faces are moved by those who move every mark on a face.
pub(crate) fn moved_mask(s: &ShapeMask, m: &Mat4) -> ShapeMask {
    let grown = crate::js::jsmath::cbrt(determinant3(m).abs());
    let by = if grown.is_finite() && grown > 0.0 { grown } else { 1.0 };
    let ft = |x: f64| (x * by).clamp(LEAST_FT, MAX_REACH_FT);
    let fade_ft = |x: f64| (x * by).min(MAX_REACH_FT);
    let up_at = |z: f64| apply_point(m, &[0.0, 0.0, z])[2].clamp(-FAR_FT, FAR_FT);
    let rule = |r: &MaskRule| {
        let by = match r.by {
            MaskBy::Edge { outer, within, fade, sharper } => MaskBy::Edge { outer, within: ft(within), fade: fade_ft(fade).min(ft(within)), sharper },
            MaskBy::Height { from, to, over: MaskOver::Floor, fade } => MaskBy::Height { from: from.map(|x| x * by), to: to.map(|x| x * by), over: MaskOver::Floor, fade: fade_ft(fade) },
            MaskBy::Height { from, to, over, fade } => {
                let (a, b) = (from.map(up_at), to.map(up_at));
                // Upside down, what was under a height is over it.
                let turned = up_at(1.0) < up_at(0.0);
                let (from, to) = if turned { (b, a) } else { (a, b) };
                let level = matches!((from, to), (Some(a), Some(b)) if a >= b);
                if level { r.by } else { MaskBy::Height { from, to, over, fade: fade_ft(fade) } }
            }
            MaskBy::Facing { toward: MaskToward::Way(w), within, fade } => {
                let to = apply_vector(m, &w);
                MaskBy::Facing { toward: MaskToward::Way(if length(&to) > 1e-6 { to } else { w }), within, fade }
            }
            x => x,
        };
        MaskRule { how: r.how, by }
    };
    let noise = s.noise.map(|n| MaskNoise { size: (n.size * by).clamp(0.01, 1000.0), ..n });
    ShapeMask { rules: s.rules.iter().map(rule).collect(), noise, faces: s.faces.clone() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::js::json::{parse, stringify};
    use crate::model::mat4::identity;

    fn read(s: &str) -> Result<ShapeMask, String> {
        let v = parse(s).unwrap();
        read_shape_mask(obj(&v).unwrap())
    }

    #[test]
    fn a_mask_reads_back_as_it_was_written() {
        let m = read(r#"{"rules":[{"kind":"outer-edge","within":0.3},{"kind":"height","how":"not","to":2,"over":"floor"},{"kind":"facing","how":"either","toward":[0,1,0]}],"noise":{"size":0.5}}"#).unwrap();
        assert_eq!(m.rules[0].by, MaskBy::Edge { outer: true, within: 0.3, fade: 0.3, sharper: SHARPER_DEG });
        assert_eq!(read(&stringify(&write_shape_mask(&m), None)).unwrap(), m);
    }

    #[test]
    fn what_makes_no_sense_is_refused() {
        for (s, why) in [
            (r#"{"rules":[]}"#, "1 to 16"),
            (r#"{"rules":[{"kind":"outer-edge"}]}"#, "needs `within`"),
            (r#"{"rules":[{"kind":"height"}]}"#, "`from`, `to` or both"),
            (r#"{"rules":[{"kind":"height","from":2,"to":1}]}"#, "below"),
            (r#"{"rules":[{"kind":"faces"}]}"#, "go together"),
            (r#"{"rules":[{"kind":"facing","toward":"up","sharper":3}]}"#, "no field `sharper`"),
        ] {
            assert!(read(s).unwrap_err().contains(why), "{s}");
        }
    }

    #[test]
    fn a_ship_twice_as_large_has_masks_twice_as_wide() {
        let mut m = identity();
        [m[0], m[5], m[10]] = [2.0; 3];
        let s = read(r#"{"rules":[{"kind":"inner-corner","within":0.5,"fade":0.25},{"kind":"height","from":1,"to":3}],"noise":{"size":1}}"#).unwrap();
        let t = moved_mask(&s, &m);
        assert_eq!(t.rules[0].by, MaskBy::Edge { outer: false, within: 1.0, fade: 0.5, sharper: SHARPER_DEG });
        assert_eq!(t.rules[1].by, MaskBy::Height { from: Some(2.0), to: Some(6.0), over: MaskOver::Ship, fade: 1.0 });
        assert_eq!(t.noise.unwrap().size, 2.0);
    }
}
