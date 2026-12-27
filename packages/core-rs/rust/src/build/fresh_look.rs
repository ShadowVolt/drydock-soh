// SPDX-License-Identifier: MIT
//! What a new part looks like before anybody has textured it: the same feet a tile on every face, upright, and a picture made for its place.
//! Which slots those are is decided here and nowhere else.
//!
//! The size is the game's own: its unwrap dialogs begin with 2 of the user's units (OpenShoresMain@ae5f268
//! src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:56, 386-390), which are meters unless the user chose others
//! (OpenShoresMain@ae5f268 src/lib/client/core/auclientglobal.cpp:329). The pictures are those of the game's default palette
//! (OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:4083-4102), which every new ship has: they add nothing to the file.
//!
//! Prior art: level editors (Hammer, TrenchBroom) lay a new block by its size in the world, not by its faces, so that a tile is as large on
//! one wall as on the next. Round shapes are laid by the length along their curve, with whole tiles round them, so no seam shows.

use crate::format::binary::QColor;
use crate::format::design::Design;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::header::LIBRARY_TEXTURE_COUNT;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::tri_normal;
use crate::interior::surfaces::texture_axes;
use crate::js::jsmath::{atan2, hypot2};
use crate::js::jsnum::{fround, js_max, js_min, js_round};
use crate::mesh::{Columns, Hint, Mesh, MeshBuilder};
use crate::vec3::{dot, sub, Vec2, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;

/// Feet a tile.
pub const TILE_FT: f64 = 2.0 * FEET_PER_METER;

/// A slot, and the library picture it has in a new ship.
#[derive(Clone, Copy)]
pub struct Picture {
    pub slot: u8,
    pub library: u16,
}

/// Tile Metal and Ceiling Metal. Walls stay on slot 0, Wall Metal, as any face that names no slot.
pub const FLOOR: Picture = Picture { slot: 5, library: 44 };
pub const CEILING: Picture = Picture { slot: 4, library: 37 };
/// Shows the hull material's own plating, unless it holds a picture.
pub const HULL_SLOT: u8 = 1;

impl Picture {
    pub fn shows_on(&self, d: &Design, slot: u8) -> bool {
        d.head.header.slots.get(usize::from(slot)).is_some_and(|s| s.image.is_none() && s.tex_lib_id < LIBRARY_TEXTURE_COUNT && s.tex_lib_id == self.library)
    }

    /// The slot new faces go on: its own while the ship has the picture there, else 0.
    pub fn slot_in(&self, d: &Design) -> u8 {
        if self.shows_on(d, self.slot) { self.slot } else { 0 }
    }
}

/// The attributes of a plain face on a slot.
pub fn plain_attr(slot: u8) -> Vec<u8> {
    encode_face_attr(&FaceAttr { tex_index: (slot != 0).then_some(slot), ..FaceAttr::default() })
}

/// Plain: one flat color and no texture to be seen, still lit. It is paint at full strength, which the game mixes over the texture before it
/// lights the face (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/Sc.f.glsl, "Apply paint"), so it takes no slot.
/// Each channel is one step off a color of 8 bits, which is all a color picker gives: so a face says by itself that this is Drydock's gray and
/// not a color that somebody chose.
pub const PLAIN: QColor = QColor { spec: 1, a: 0xffff, r: PLAIN_LEVEL, g: PLAIN_LEVEL, b: PLAIN_LEVEL, pad: 0 };
/// The same gray in 8 bits.
pub const PLAIN_GRAY: u8 = 168;
const PLAIN_LEVEL: u16 = PLAIN_GRAY as u16 * 257 + 1;

/// The attributes of a new face that is Plain.
pub fn flat_attr() -> Vec<u8> {
    encode_face_attr(&FaceAttr { paint: Some(PLAIN), ..FaceAttr::default() })
}

/// Whether a face is Plain, whatever else was set on it since.
pub fn is_plain(a: &FaceAttr) -> bool {
    a.paint == Some(PLAIN) && a.color_theme.is_none_or(|t| t >= crate::texture::finish::THEME_COUNT)
}

/// Whether a face shows nothing of how its texture lies on it: it names none, and paint at full strength covers what the game puts there (`PLAIN`). A finish and an
/// effect are looked at by the UVs, so a face with one of them shows them.
pub fn hides_uvs(a: &FaceAttr) -> bool {
    let no_finish = a.color_theme.is_none_or(|t| t >= crate::texture::finish::THEME_COUNT);
    no_finish && a.surface_effect.is_none() && a.tex_index.is_none_or(|t| t == 0) && a.paint.as_ref().is_some_and(|p| p.a == u16::MAX)
}

/// A mesh with every face Plain, its UVs as they are.
pub fn all_plain(m: &Arc<Mesh>) -> Arc<Mesh> {
    let attr = flat_attr();
    let mut c = Columns::of(m);
    c.set_attrs((0..m.faces()).map(|f| (f, &attr[..])));
    c.finish(Some(m))
}

/// Bare faces (no texture, paint, or color theme) made Plain, leaving already-textured or painted faces as they are.
pub fn bare_plain(m: &Arc<Mesh>) -> Arc<Mesh> {
    // A block that can't be read is left for whoever reads it next to refuse.
    let bare = |f: u32| decode_face_attr(m.attr(f)).is_ok_and(|a| a.tex_index.is_none() && a.paint.is_none() && a.color_theme.is_none());
    if !(0..m.faces()).any(bare) {
        return m.clone();
    }
    let on = |f: u32| decode_face_attr(m.attr(f)).map(|a| encode_face_attr(&FaceAttr { paint: Some(PLAIN), ..a })).unwrap_or_else(|_| m.attr(f).to_vec());
    let new: Vec<Vec<u8>> = (0..m.faces()).map(|f| if bare(f) { on(f) } else { m.attr(f).to_vec() }).collect();
    let mut c = Columns::of(m);
    c.set_attrs(new.iter().enumerate().map(|(f, a)| (f as u32, &a[..])));
    c.finish(Some(m))
}

/// A new Hull part's faces: those that name no texture start on the hull material. A plain one shows none, and stays off it. Not where the user put a picture in its slot.
pub fn on_hull_material(d: &Design, m: &Arc<Mesh>) -> Arc<Mesh> {
    if d.head.header.slots[usize::from(HULL_SLOT)].image.is_some() {
        return m.clone();
    }
    // A block that can't be read is left for whoever reads it next to refuse.
    let bare = |f: u32| decode_face_attr(m.attr(f)).is_ok_and(|a| a.tex_index.is_none() && !is_plain(&a));
    if !(0..m.faces()).any(bare) {
        return m.clone();
    }
    let on = |f: u32| decode_face_attr(m.attr(f)).map(|a| encode_face_attr(&FaceAttr { tex_index: Some(HULL_SLOT), ..a })).unwrap_or_else(|_| m.attr(f).to_vec());
    let new: Vec<Vec<u8>> = (0..m.faces()).map(|f| if bare(f) { on(f) } else { m.attr(f).to_vec() }).collect();
    let mut c = Columns::of(m);
    c.set_attrs(new.iter().enumerate().map(|(f, a)| (f as u32, &a[..])));
    c.finish(Some(m))
}

/// The same faces with other UVs, corner by corner, and other attributes where `attr` gives some.
pub(crate) fn with_look<'a>(m: &Mesh, uv: impl Fn(u32, u32) -> Vec2, attr: impl Fn(u32) -> Option<&'a [u8]>) -> Arc<Mesh> {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        for c in m.corners(f) {
            b.corner(*pos.at(c), *nrm.at(c), uv(f, c).map(fround), m.trailer(c));
        }
        b.face(m.kind(f), attr(f).unwrap_or(m.attr(f)), m.face_edges(f), m.hint(f));
        b.as_in(m, f);
    }
    b.finish(None)
}

/// Which way is up where a mesh is laid.
#[derive(Clone, Copy, PartialEq)]
pub enum Up {
    Y,
    Z,
}

impl Up {
    /// A point or direction in axes whose z is up.
    fn turned(self, [x, y, z]: Vec3) -> Vec3 {
        if self == Up::Z { [x, y, z] } else { [x, -z, y] }
    }
}

/// The UVs of a flat mesh by its size: each face in its own plane, upright on walls and slopes, the tiles beginning at the mesh's left and
/// lower side as one looks at the face. So a shape has the same look wherever it stands.
fn flat_uvs(m: &Mesh, up: Up, feet: f64) -> Vec<Vec2> {
    let pos = m.shape.pos.view();
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in pos.iter() {
        let p = up.turned(*p);
        for k in 0..3 {
            (lo[k], hi[k]) = (js_min(lo[k], p[k]), js_max(hi[k], p[k]));
        }
    }
    let least = |way: &Vec3| (0..3).map(|k| way[k] * if way[k] < 0.0 { hi[k] } else { lo[k] }).sum::<f64>();
    let mut out = vec![[0.0; 2]; m.corners_len()];
    for f in 0..m.faces() {
        let Some(n) = pos.tris_of(m.tris(f)).map(|t| tri_normal(&t.map(|p| up.turned(*p)))).find(|n| dot(n, n) > 0.5) else { continue };
        let axes = texture_axes(&n);
        let from = axes.map(|a| least(&a));
        for c in m.corners(f) {
            let p = up.turned(*pos.at(c));
            out[c as usize] = [0, 1].map(|k| (dot(&p, &axes[k]) - from[k]) / feet);
        }
    }
    out
}

pub fn laid_flat(m: &Mesh, up: Up, feet: f64) -> Arc<Mesh> {
    let uvs = flat_uvs(m, up, feet);
    with_look(m, |_, c| uvs[c as usize], |_| None)
}

/// Faces that name no texture, put on a slot.
pub fn on_slot(m: &Arc<Mesh>, slot: u8) -> Arc<Mesh> {
    let attr = plain_attr(slot);
    with_look(m, |_, c| m.uv.at(c), |f| (m.attr(f) == [0]).then_some(&attr[..]))
}

/// A polygon's corners laid as a flat face is.
pub fn laid_polygon(p: &[Vec3], n: &Vec3) -> Vec<Vec2> {
    let axes = texture_axes(n);
    let from = axes.map(|a| p.iter().fold(f64::INFINITY, |m, q| js_min(m, dot(q, &a))));
    p.iter().map(|q| [0, 1].map(|k| fround((dot(q, &axes[k]) - from[k]) / TILE_FT))).collect()
}

/// How many whole tiles go round a length, at least one.
pub fn tiles_round(length_ft: f64) -> f64 {
    js_max(1.0, js_round(length_ft / TILE_FT))
}

/// A place on a turned shape's profile, in millionths of a foot: from the axis, and along it.
type Spot = [i64; 2];

fn spot(q: Vec2) -> Spot {
    q.map(|x| (x * 1e6).round() as i64)
}

fn feet(s: Spot) -> Vec2 {
    s.map(|x| x as f64 / 1e6)
}

/// One ring of a turned shape's faces: the edge of the profile that makes it, and how far along the curve that begins.
struct Row {
    from: Spot,
    to: Spot,
    begins: f64,
}

impl Row {
    fn has(&self, s: Spot) -> bool {
        self.from == s || self.to == s
    }

    fn long(&self) -> f64 {
        let (a, b) = (feet(self.from), feet(self.to));
        hypot2(b[0] - a[0], b[1] - a[1])
    }
}

/// How the rows' lengths become tiles, for each run of rows that go on in one another: from the lower end up, and with whole tiles
/// where a run comes back to its beginning (a ring's tube).
fn tiles_along(rows: &mut [Row]) -> Vec<Box<dyn Fn(f64) -> f64>> {
    let mut out: Vec<Box<dyn Fn(f64) -> f64>> = vec![];
    let mut i = 0;
    while i < rows.len() {
        let mut j = i;
        while j + 1 < rows.len() && (rows[j].has(rows[j + 1].from) || rows[j].has(rows[j + 1].to)) {
            j += 1;
        }
        // The first begins at the end that the next one hasn't.
        let turned = if j > i { rows[i + 1].has(rows[i].from) } else { [rows[i].to[1], rows[i].to[0]] < [rows[i].from[1], rows[i].from[0]] };
        let mut at = if turned { rows[i].to } else { rows[i].from };
        let start = at;
        let mut far = 0.0;
        for r in &mut rows[i..=j] {
            if r.from != at {
                std::mem::swap(&mut r.from, &mut r.to);
            }
            r.begins = far;
            far += r.long();
            at = r.to;
        }
        let round = j > i + 1 && at == start;
        let down = !round && at[1] < start[1];
        for _ in i..=j {
            out.push(if round { Box::new(move |x| x / far * tiles_round(far)) } else if down { Box::new(move |x| (far - x) / TILE_FT) } else { Box::new(|x| x / TILE_FT) });
        }
        i = j + 1;
    }
    out
}

/// A new shape's faces by its size: what was turned round an axis by the length along its curve, with whole tiles round it and what seam
/// there is at the back, and every other face flat.
pub fn laid_shape(m: &Arc<Mesh>) -> Arc<Mesh> {
    let mut uvs = flat_uvs(m, Up::Z, TILE_FT);
    let around = (0..m.faces()).filter_map(|f| if let Some(Hint::Around { axis, center, .. }) = m.hint(f) { Some((f, axis, center)) } else { None }).collect::<Vec<_>>();
    if let Some((_, axis, _)) = around.first() {
        // The axis is one of the ship's own, and the two others go round it in turn (build/shapes.rs `on_axis`).
        let k = (0..3).fold(0, |b, k| if axis[k].abs() > axis[b].abs() { k } else { b });
        let pos = m.shape.pos.view();
        // From the axis, along it, and the angle.
        let place = |c: u32, center: &Vec3| {
            let q = sub(pos.at(c), center);
            let (x, y) = (q[(k + 1) % 3], q[(k + 2) % 3]);
            ([hypot2(x, y), q[k]], atan2(y, x))
        };
        let mut rows: Vec<Row> = vec![];
        let mut row_of = vec![];
        let mut widest: f64 = 0.0;
        for (f, _, center) in &around {
            let mut ends: Vec<Spot> = vec![];
            for c in m.corners(*f) {
                let q = place(c, center).0;
                widest = widest.max(q[0]);
                if !ends.contains(&spot(q)) {
                    ends.push(spot(q));
                }
            }
            let (a, b) = (ends[0], *ends.get(1).unwrap_or(&ends[0]));
            if !rows.last().is_some_and(|r| r.has(a) && r.has(b)) {
                rows.push(Row { from: a, to: b, begins: 0.0 });
            }
            row_of.push(rows.len() - 1);
        }
        let along = tiles_along(&mut rows);
        // What each face covers of the turn, from its first corner off the axis; all of the first row's together say whether it closes.
        let wrap = |a: f64| a - 2.0 * PI * js_round(a / (2.0 * PI));
        let off_axis = |q: &Vec2| q[0] > 1e-6;
        let span = |f: u32, center: &Vec3| {
            let on: Vec<f64> = m.corners(f).map(|c| place(c, center)).filter(|x| off_axis(&x.0)).map(|x| x.1).collect();
            let base = on.first().copied().unwrap_or(0.0);
            let (lo, hi) = on.iter().fold((0.0, 0.0), |(lo, hi), a| (js_min(lo, wrap(a - base)), js_max(hi, wrap(a - base))));
            (base, lo, hi)
        };
        let turn: f64 = around.iter().zip(&row_of).filter(|(_, r)| **r == 0).map(|((f, _, c), _)| span(*f, c)).map(|(_, lo, hi)| hi - lo).sum();
        // A bent four-sided face is two, so a row may count twice.
        let round = 2.0 * PI * widest;
        let tiles = if turn > 2.0 * PI - 1e-3 { tiles_round(round) } else { round / TILE_FT };
        const BACK: f64 = -PI / 2.0;
        for ((f, _, center), r) in around.iter().zip(&row_of) {
            let (base, lo, hi) = span(*f, center);
            // The whole face on one side of the seam.
            let mid = (base + (lo + hi) / 2.0 - BACK).rem_euclid(2.0 * PI);
            let row = &rows[*r];
            for c in m.corners(*f) {
                let (q, a) = place(c, center);
                let a = if off_axis(&q) { mid + wrap(a - base) - (lo + hi) / 2.0 } else { mid };
                let at = row.begins + if spot(q) == row.to { row.long() } else { 0.0 };
                uvs[c as usize] = [a / (2.0 * PI) * tiles, along[*r](at)];
            }
        }
    }
    with_look(m, |_, c| uvs[c as usize], |_| None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::room_owned::laid_of;
    use crate::build::shapes::{box_, cylinder, sphere, torus, ShadingOpts};
    use crate::format::new_design::new_design;
    use crate::vec3::length_hypot;

    /// Feet a tile across and up of each triangle.
    fn feet_a_tile(m: &Mesh) -> Vec<Vec2> {
        (0..m.faces()).flat_map(|f| laid_of(m, f)).map(|l| [1.0 / length_hypot(&l.gu), 1.0 / length_hypot(&l.gv)]).collect()
    }

    #[test]
    fn every_face_of_a_box_has_the_same_feet_a_tile_and_begins_at_its_corner() {
        let m = laid_shape(&box_(&[-5.0, -20.0, -4.0], &[5.0, 20.0, 4.0]).unwrap());
        assert!(feet_a_tile(&m).iter().flatten().all(|x| (x - TILE_FT).abs() < 1e-3));
        let least = (0..m.corners_len() as u32).fold([1.0f64; 2], |l, c| [0, 1].map(|k| l[k].min(m.uv.at(c)[k])));
        assert_eq!(least, [0.0, 0.0]);
        // The same wherever it stands.
        let far = laid_shape(&box_(&[95.0, 80.0, 6.0], &[105.0, 120.0, 14.0]).unwrap());
        assert!((0..m.corners_len() as u32).all(|c| (0..2).all(|k| (m.uv.at(c)[k] - far.uv.at(c)[k]).abs() < 1e-5)));
    }

    #[test]
    fn round_shapes_have_whole_tiles_round_and_even_ones_along() {
        let o = ShadingOpts::default();
        let (r, h) = (5.0, 10.0);
        let across = 2.0 * PI * r / tiles_round(2.0 * PI * r);
        let m = laid_shape(&cylinder(&[1.0, 2.0, 3.0], r, h, Some(48.0), &o).unwrap());
        for (f, x) in (0..m.faces()).flat_map(|f| laid_of(&m, f).map(move |l| (f, [1.0 / length_hypot(&l.gu), 1.0 / length_hypot(&l.gv)]))) {
            let want = if matches!(m.hint(f), Some(Hint::Around { .. })) { across } else { TILE_FT };
            assert!((x[0] - want).abs() < 0.02 && (x[1] - TILE_FT).abs() < 1e-3, "face {f}: {x:?}");
        }
        // Neighbors meet but for whole tiles, all the way round, and a ball and a ring go on from row to row.
        for m in [m, laid_shape(&sphere(&[0.0; 3], 6.0, Some(24.0), Some(12.0), &o).unwrap()), laid_shape(&torus(&[0.0; 3], 9.0, 3.0, Some(24.0), Some(12.0), &o).unwrap())] {
            let mut at: std::collections::HashMap<[i64; 3], Vec<Vec2>> = Default::default();
            for f in (0..m.faces()).filter(|f| matches!(m.hint(*f), Some(Hint::Around { .. }))) {
                for c in m.corners(f) {
                    at.entry(m.shape.pos.view().at(c).map(|x| (x * 1e4).round() as i64)).or_default().push(m.uv.at(c));
                }
            }
            let near = |a: f64, b: f64| { let d = a - b; (d - d.round()).abs() < 1e-3 };
            // At a pole every facet has the middle of its own.
            let poles = at.values().filter(|l| l.iter().any(|q| !near(q[0], l[0][0]))).count();
            assert!(poles <= 2);
            assert!(at.values().all(|l| l.iter().all(|q| near(q[1], l[0][1]))));
        }
    }

    #[test]
    fn hull_faces_without_a_texture_start_on_the_hull_material() {
        let d = new_design(crate::format::design::DesignType::Spacecraft, None).unwrap();
        let m = on_hull_material(&d, &box_(&[0.0; 3], &[1.0; 3]).unwrap());
        assert!((0..m.faces()).all(|f| decode_face_attr(m.attr(f)).unwrap().tex_index == Some(1)));
        // One that names slot 0 stays on it.
        let named = with_look(&m, |_, c| m.uv.at(c), |_| Some(&[2, 0]));
        assert!(Arc::ptr_eq(&on_hull_material(&d, &named), &named));
        assert_eq!((FLOOR.slot_in(&d), CEILING.slot_in(&d)), (5, 4));
        let plain = all_plain(&m);
        assert!(Arc::ptr_eq(&on_hull_material(&d, &plain), &plain));
    }

    #[test]
    fn plain_is_no_color_that_a_picker_gives() {
        assert!(PLAIN.r % 257 != 0 && (f64::from(PLAIN.r) / 257.0).round() == f64::from(PLAIN_GRAY));
        assert!(is_plain(&decode_face_attr(&flat_attr()).unwrap()));
        let picked = u16::from(PLAIN_GRAY) * 257;
        assert!(!is_plain(&FaceAttr { paint: Some(QColor { r: picked, g: picked, b: picked, ..PLAIN }), ..FaceAttr::default() }));
        assert!(!is_plain(&FaceAttr { paint: Some(QColor { a: 0x8000, ..PLAIN }), ..FaceAttr::default() }));
    }

    #[test]
    fn bare_plain_paints_only_bare_faces() {
        let m = box_(&[0.0; 3], &[1.0; 3]).unwrap();
        let plain = bare_plain(&m);
        assert!((0..plain.faces()).all(|f| is_plain(&decode_face_attr(plain.attr(f)).unwrap())));
        // A face that already names a texture slot stays untouched.
        let textured = with_look(&m, |_, c| m.uv.at(c), |_| Some(&[2, 1]));
        assert!(Arc::ptr_eq(&bare_plain(&textured), &textured));
    }
}
