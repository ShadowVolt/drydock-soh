// SPDX-License-Identifier: MIT
//! The strips and pieces marked on a finished picture (`SurfaceTexture.trim`; texture/sheets/SHEETS.md, "A finished picture as a trim
//! sheet"). A sheet that Drydock draws has its strips in its recipe instead (surface_sheets.rs).
//!
//! In the file it is the texture's own key `trim`: `{ size, pxPerFt?, bands: [{ id, name, top, bottom }], boxes?: [{ id, name, rect }] }`.
//! A Drydock that doesn't know the key keeps it. One with a key this version doesn't know, or of a wrong shape, stays as it was read and
//! can't be changed here.

use super::given::{has_other_keys, list, number_after, num_list, obj, text, text_value, Out};
use super::rec::Text;
use super::surface_sheets::{between, full};
use super::types::SurfaceTexture;
use crate::js::jsnum::js_round;
use crate::model::args::is_int;
use crate::planned::Makers;
use crate::wire::Value;
use std::collections::HashSet;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const TRIM_KEY: &str = "trim";
/// The most strips, and the most pieces, one picture may have.
pub const MOST_MARKED: usize = 256;

/// A strip: rows `top` to `bottom` (not in it) from the picture's top, its whole width, repeating along U.
#[derive(Clone, PartialEq, Debug)]
pub struct TrimBand {
    pub id: Text,
    pub name: Text,
    pub top: u16,
    pub bottom: u16,
}

/// A piece, laid once: x, y, w, h from the top left. It may lie on a strip.
#[derive(Clone, PartialEq, Debug)]
pub struct TrimBox {
    pub id: Text,
    pub name: Text,
    pub rect: [u16; 4],
}

#[derive(Clone, PartialEq, Debug)]
pub struct TrimBands {
    /// The size of the picture that the px are counted in. Only the shares of it matter: a slot may hold the picture smaller.
    pub size: [u16; 2],
    /// Where known.
    pub px_per_ft: Option<f64>,
    /// Top to bottom; none overlaps another.
    pub bands: Vec<TrimBand>,
    pub boxes: Vec<TrimBox>,
}

impl TrimBands {
    /// The same on a picture of another size: whole px, each at least one.
    pub fn at(&self, size: [u16; 2]) -> TrimBands {
        let along = |from: u16, to: u16, k: usize| {
            let on = |x: u16| js_round(f64::from(x) * f64::from(size[k]) / f64::from(self.size[k])) as u16;
            let a = on(from).min(size[k].saturating_sub(1));
            (a, on(to).max(a + 1).min(size[k].max(1)))
        };
        let mut bands: Vec<TrimBand> = vec![];
        for b in &self.bands {
            let (top, bottom) = along(b.top, b.bottom, 1);
            // On a much lower picture two may come to lie on one row.
            let top = top.max(bands.last().map_or(0, |b| b.bottom));
            if top < bottom {
                bands.push(TrimBand { top, bottom, ..b.clone() });
            }
        }
        let boxes = self.boxes.iter().map(|b| {
            let [x, y, w, h] = b.rect;
            let ((x0, x1), (y0, y1)) = (along(x, x + w, 0), along(y, y + h, 1));
            TrimBox { rect: [x0, y0, x1 - x0, y1 - y0], ..b.clone() }
        });
        let taller = f64::from(size[1]) / f64::from(self.size[1]);
        TrimBands { size, px_per_ft: self.px_per_ft.map(|d| d * taller), bands, boxes: boxes.collect() }
    }

    /// Whether a picture of `size` has the shape of the one these are counted in, to a px.
    pub fn same_shape(&self, size: [u16; 2]) -> bool {
        let [[w, h], [a, b]] = [self.size, size].map(|s| s.map(f64::from));
        (w * b - a * h).abs() <= w.max(a).max(h).max(b)
    }
}

/// The number of an id like `band-3`; 0 for anything else.
pub fn marked_number(id: &Text) -> f64 {
    let n = |p| number_after(id.as_str()?, p);
    n("band-").or_else(|| n("box-")).unwrap_or(0.0)
}

/// Why these can't be on a picture, as the end of a sentence.
pub fn bands_trouble(t: &TrimBands) -> Option<String> {
    if t.bands.len() > MOST_MARKED || t.boxes.len() > MOST_MARKED {
        return Some(format!("a picture has at most {MOST_MARKED} strips and as many pieces"));
    }
    let [w, h] = t.size.map(u32::from);
    let mut ids = HashSet::new();
    if let Some(id) = t.bands.iter().map(|b| &b.id).chain(t.boxes.iter().map(|b| &b.id)).find(|id| !ids.insert(*id)) {
        return Some(format!("two of them have the id {id}"));
    }
    if let Some(b) = t.bands.iter().find(|b| b.top >= b.bottom || u32::from(b.bottom) > h) {
        return Some(format!("the strip {} runs from row {} to {}, on a picture {h} px high", b.name, b.top, b.bottom));
    }
    if let Some(p) = t.bands.windows(2).find(|p| p[1].top < p[0].bottom) {
        return Some(format!("the strips {} and {} overlap", p[0].name, p[1].name));
    }
    let past = |r: &[u16; 4]| r[2] == 0 || r[3] == 0 || u32::from(r[0]) + u32::from(r[2]) > w || u32::from(r[1]) + u32::from(r[3]) > h;
    t.boxes.iter().find(|b| past(&b.rect)).map(|b| format!("the piece {} doesn't lie on the picture, which is {w} x {h} px", b.name))
}

/// The value of the key, or why it is none, as the end of a sentence.
pub fn read_trim_bands(v: &Value) -> Result<TrimBands, String> {
    const FORM: &str = "the strips of a picture are { size, pxPerFt?, bands: [{ id, name, top, bottom }], boxes?: [{ id, name, rect }] }";
    let read = || {
        let px = |v: Option<&Value>| is_int(v, 0.0, 65535.0).map(|x| x as u16);
        let m = obj(v).filter(|m| !has_other_keys(m, &["size", "pxPerFt", "bands", "boxes"]))?;
        let size = match list(m.get("size"))? {
            [w, h] => [px(Some(w)).filter(|x| *x > 0)?, px(Some(h)).filter(|x| *x > 0)?],
            _ => return None,
        };
        let px_per_ft = match m.get("pxPerFt") {
            None => None,
            v => Some(between(v, 0.001, 100_000.0)?),
        };
        let own = |m: &crate::js::json::Map| Some((text(m.get("id")).filter(|t| marked_number(t) > 0.0)?, full(m.get("name"))?));
        let band = |v: &Value| {
            let m = obj(v).filter(|m| !has_other_keys(m, &["id", "name", "top", "bottom"]))?;
            let (id, name) = own(m)?;
            Some(TrimBand { id, name, top: px(m.get("top"))?, bottom: px(m.get("bottom"))? })
        };
        let piece = |v: &Value| {
            let m = obj(v).filter(|m| !has_other_keys(m, &["id", "name", "rect"]))?;
            let (id, name) = own(m)?;
            let rect: Vec<u16> = list(m.get("rect"))?.iter().map(|v| px(Some(v))).collect::<Option<_>>()?;
            Some(TrimBox { id, name, rect: rect.try_into().ok()? })
        };
        let mut bands: Vec<TrimBand> = list(m.get("bands"))?.iter().map(band).collect::<Option<_>>()?;
        bands.sort_by_key(|b| b.top);
        let boxes = match m.get("boxes") {
            None => vec![],
            v => list(v)?.iter().map(piece).collect::<Option<_>>()?,
        };
        Some(TrimBands { size, px_per_ft, bands, boxes })
    };
    let t = read().ok_or(FORM)?;
    bands_trouble(&t).map_or(Ok(t), Err)
}

pub fn write_trim_bands(t: &TrimBands) -> Value {
    let wide = |x: &[u16]| num_list(&x.iter().map(|x| f64::from(*x)).collect::<Vec<_>>());
    let n = |x: u16| Value::Num(f64::from(x));
    let band = |b: &TrimBand| Out::new().put("id", text_value(&b.id)).put("name", text_value(&b.name)).put("top", n(b.top)).put("bottom", n(b.bottom)).done();
    let piece = |b: &TrimBox| Out::new().put("id", text_value(&b.id)).put("name", text_value(&b.name)).put("rect", wide(&b.rect)).done();
    let boxes = (!t.boxes.is_empty()).then(|| Value::List(t.boxes.iter().map(piece).collect()));
    Out::new().put("size", wide(&t.size)).maybe("pxPerFt", t.px_per_ft.map(Value::Num)).put("bands", Value::List(t.bands.iter().map(band).collect())).maybe("boxes", boxes).done()
}

/// Whether the file holds something under the key that this version can't read: an edit would lose it.
pub fn unread_trim(t: &SurfaceTexture) -> bool {
    t.trim.is_none() && t.extra.as_ref().is_some_and(|x| x.get(TRIM_KEY).is_some())
}

/// The strips of `t` once its picture is one of `size`, and what to say of them. A picture of the same shape keeps them as they are;
/// on one of another shape each keeps its share, so the faces still lie on their strips.
pub fn trim_on(t: &SurfaceTexture, size: [u16; 2]) -> (Option<Arc<TrimBands>>, Option<String>) {
    match &t.trim {
        Some(b) if !b.same_shape(size) => {
            let [[w, h], [a, z]] = [b.size, size];
            (Some(Arc::new(b.at(size))), Some(format!("The strips of {} were marked on a picture of {w} x {h} px and are scaled to this one of {a} x {z}. Check where they lie.", t.name)))
        }
        x => (x.clone(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn band(n: u16, top: u16, bottom: u16) -> TrimBand {
        TrimBand { id: format!("band-{n}").into(), name: format!("Strip {n}").into(), top, bottom }
    }

    fn two() -> TrimBands {
        let vent = TrimBox { id: "box-3".into(), name: "Vent".into(), rect: [16, 0, 32, 32] };
        TrimBands { size: [128, 256], px_per_ft: Some(32.0), bands: vec![band(1, 0, 64), band(2, 64, 255)], boxes: vec![vent] }
    }

    #[test]
    fn what_is_written_reads_the_same_and_a_newer_key_is_not_read() {
        let v = write_trim_bands(&two());
        assert_eq!(read_trim_bands(&v), Ok(two()));
        let Value::Obj(mut m) = v else { panic!() };
        m.insert("newer".to_owned(), Value::Bool(true));
        assert!(read_trim_bands(&Value::Obj(m)).is_err());
    }

    #[test]
    fn strips_that_overlap_or_leave_the_picture_are_no_strips() {
        let with = |bands| bands_trouble(&TrimBands { bands, ..two() });
        assert_eq!(with(vec![band(1, 0, 64), band(2, 64, 256)]), None);
        assert!(with(vec![band(1, 0, 65), band(2, 64, 256)]).is_some_and(|w| w.contains("overlap")));
        assert!(with(vec![band(1, 0, 257)]).is_some() && with(vec![band(1, 9, 9)]).is_some());
        assert!(with(vec![band(1, 0, 9), band(1, 9, 20)]).is_some_and(|w| w.contains("band-1")));
    }

    #[test]
    fn a_picture_of_another_shape_scales_them_and_one_of_the_same_does_not() {
        assert!(two().same_shape([64, 128]) && two().same_shape([256, 512]) && !two().same_shape([128, 128]));
        let t = two().at([256, 128]);
        assert_eq!((t.bands[0].bottom, t.bands[1].top, t.bands[1].bottom, t.boxes[0].rect, t.px_per_ft), (32, 32, 128, [32, 0, 64, 16], Some(16.0)));
        assert_eq!(bands_trouble(&two().at([1, 1])), None);
    }
}
