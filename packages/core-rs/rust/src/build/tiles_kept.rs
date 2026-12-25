// SPDX-License-Identifier: MIT
//! A resize keeps the size of the default tiles: a face that still wears the look a new part has (build/fresh_look.rs), at exactly that
//! size, is laid anew when an edit stretches it, so its picture goes on instead of being stretched. What the user unwrapped, painted, placed
//! or gave a picture never is, and neither is a face from before that look, whose texture spans it once.
//!
//! The texture stays where it was: a face goes on from its corners that didn't move, and faces of one wall from the same corner, so that no
//! seam comes between them. One that only went somewhere else, or was turned, is left as it is.
//!
//! The page draws a drag by the same rule (packages/app/src/renderer/view/live-tiles.ts); `tiled_faces` tells it which faces.
//!
//! Prior art: Valve's Hammer and TrenchBroom call it texture lock, and have a second switch for a brush that is scaled.

use crate::build::fresh_look::{flat_attr, plain_attr, CEILING, FLOOR, HULL_SLOT, TILE_FT};
use crate::companion::Companion;
use crate::format::design::Design;
use crate::format::geometry::decode_face_attr;
use crate::format::header::masked_tex_index;
use crate::format::part_types::{HULL, MESH, ROOM};
use crate::format::parts::{Part, PartId};
use crate::geometry::normals::Welder;
use crate::js::jsnum::fround;
use crate::mesh::{Columns, Mesh};
use crate::model::commands::{no_scale, replace_parts, with_mesh};
use crate::model::mat4::{apply_vector, Mat4};
use crate::texture::surface_state::has_image;
use crate::vec3::{cross, dot, length_hypot, sub, unit_div_over, Moved, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// How far off the size a tile may be, as a share, and how far off its place, in tiles: what the file's 32 bits leave open.
const SAME: f64 = 1e-3;
const SAME_WAY: f64 = 1.0 - 1e-6;

/// How a face's texture lies: uv = uv0 + ((p - p0)·gu, (p - p0)·gv).
#[derive(Clone, Copy)]
struct Lie {
    n: Vec3,
    p0: Vec3,
    uv0: Vec2,
    gu: Vec3,
    gv: Vec3,
}

impl Lie {
    fn of([a, b, c]: [&Vec3; 3], [ua, ub, uc]: [Vec2; 3]) -> Option<Lie> {
        let (e1, e2) = (sub(b, a), sub(c, a));
        let nn = cross(&e1, &e2);
        let n = unit_div_over(&nn, length_hypot(&nn), 1e-9)?;
        let (g11, g12, g22) = (dot(&e1, &e1), dot(&e1, &e2), dot(&e2, &e2));
        let det = g11 * g22 - g12 * g12;
        let grad = |k: usize| -> Vec3 {
            let (d1, d2) = (ub[k] - ua[k], uc[k] - ua[k]);
            let (x, y) = ((d1 * g22 - d2 * g12) / det, (d2 * g11 - d1 * g12) / det);
            std::array::from_fn(|i| e1[i] * x + e2[i] * y)
        };
        Some(Lie { n, p0: *a, uv0: ua, gu: grad(0), gv: grad(1) })
    }

    fn at(&self, p: &Vec3) -> Vec2 {
        let e = sub(p, &self.p0);
        [self.uv0[0] + dot(&e, &self.gu), self.uv0[1] + dot(&e, &self.gv)]
    }

    /// Upright tiles of the default size, not stretched or skewed.
    fn exact(&self) -> bool {
        let square = |g: &Vec3| (length_hypot(g) * TILE_FT - 1.0).abs() <= SAME;
        square(&self.gu) && square(&self.gv) && (dot(&self.gu, &self.gv) * TILE_FT * TILE_FT).abs() <= SAME
    }

    /// How a whole face lies; None when its triangles don't lie alike.
    fn of_face(m: &Mesh, f: u32) -> Option<Lie> {
        let pos = m.shape.pos.view();
        let one = |t: u32| Lie::of(pos.tri(t), [0, 1, 2].map(|k| m.uv.at(t * 3 + k)));
        let area = |t: u32| {
            let [a, b, c] = pos.tri(t);
            length_hypot(&cross(&sub(b, a), &sub(c, a)))
        };
        let most = m.tris(f).max_by(|a, b| area(*a).total_cmp(&area(*b)))?;
        let lie = one(most)?;
        let alike = |t: u32| one(t).is_none_or(|l| dot(&l.n, &lie.n) >= SAME_WAY) && (0..3).all(|k| {
            let (is, want) = (m.uv.at(t * 3 + k), lie.at(pos.at(t * 3 + k)));
            (is[0] - want[0]).abs() <= SAME && (is[1] - want[1]).abs() <= SAME
        });
        m.tris(f).all(alike).then_some(lie)
    }

    /// The same for faces of one plane whose texture is one: their tiles go on in each other.
    fn sheet(&self) -> [i64; 8] {
        let zero = self.at(&[0.0; 3]);
        let r = |x: f64, by: f64| (x * by).round() as i64;
        [r(self.n[0], 1e3), r(self.n[1], 1e3), r(self.n[2], 1e3), r(dot(&self.n, &self.p0), 1e2), r(self.gv[0], 1e3), r(self.gv[1], 1e3), r(self.gv[2], 1e3), r(zero[0] + 7.0 * zero[1], 1e2)]
    }

    /// The same texture for a plane that looks along `n`, its up brought there by `turned`, with `uv` at `p`.
    fn laid(&self, n: Vec3, up: Vec3, p: Vec3, uv: Vec2) -> Option<Lie> {
        let off = dot(&up, &n);
        let up: Vec3 = std::array::from_fn(|i| up[i] - n[i] * off);
        let up = unit_div_over(&up, length_hypot(&up), 1e-9)?;
        let side = if dot(&self.gu, &cross(&self.gv, &self.n)) < 0.0 { -1.0 } else { 1.0 };
        let across = cross(&up, &n);
        Some(Lie { n, p0: p, uv0: uv, gu: across.map(|x| x * side / TILE_FT), gv: up.map(|x| x / TILE_FT) })
    }
}

/// `v` turned the shortest way that brings the unit vector `a` to `b`; None when they look opposite ways.
fn turned(v: &Vec3, a: &Vec3, b: &Vec3) -> Option<Vec3> {
    let (w, c) = (cross(a, b), dot(a, b));
    if c < -0.999 {
        return None;
    }
    let (x, y) = (cross(&w, v), cross(&w, &cross(&w, v)));
    Some(std::array::from_fn(|i| v[i] + x[i] + y[i] / (1.0 + c)))
}

/// How an edit moved a part's corners.
pub(crate) enum Went<'a> {
    By(&'a Mat4),
    /// Those that moved; the rest stayed.
    Points(&'a [Moved]),
}

/// Whether anything the texture list keeps is of this part: its seams, pins, and faces with a finish or texels of their own.
fn kept_by_hand(c: &Companion, id: PartId) -> bool {
    let Some(s) = &c.surface else { return false };
    s.seams.iter().flat_map(|l| l.iter()).any(|x| x.on_mesh.part == id)
        || s.uv_pins.iter().flat_map(|l| l.iter()).any(|x| x.on_mesh.part == id)
        || s.detail.iter().flat_map(|l| l.iter()).any(|x| x.face.on_mesh.part == id)
        || s.own_texels.iter().flat_map(|l| l.iter()).any(|x| x.on_mesh.part == id)
}

/// Whether a face's attributes are a new part's, and its slot still shows the picture it began with.
fn plain(d: &Design, attr: &[u8]) -> bool {
    let Ok(a) = decode_face_attr(attr) else { return false };
    let slot = masked_tex_index(a.tex_index);
    // Plain shows no tiles, but has them for the texture that is put on it.
    if attr == &flat_attr()[..] {
        return true;
    }
    let slots = &d.head.header.slots;
    let begins = if slot <= HULL_SLOT { !has_image(&slots[usize::from(slot)]) } else { [&FLOOR, &CEILING].iter().any(|p| p.shows_on(d, slot)) };
    let bare = attr == &plain_attr(slot)[..] || slot == 0 && crate::format::geometry::encode_face_attr(&crate::format::geometry::FaceAttr { tex_index: Some(0), ..Default::default() }) == attr;
    begins && bare
}

/// The faces of a part that wear the default at its own size, and how it lies on each.
fn lies(d: &Design, c: &Companion, p: &Part) -> Vec<(u32, Lie)> {
    let Some(m) = crate::build::crew_spots::own_mesh(p).filter(|_| matches!(p.ty, HULL | MESH | ROOM) && !kept_by_hand(c, p.id)) else { return vec![] };
    let shown: Vec<bool> = (0..m.attrs.blocks()).map(|b| plain(d, m.attrs.block(b))).collect();
    if !shown.contains(&true) {
        return vec![];
    }
    (0..m.faces()).filter(|f| shown[m.attrs.block_of(*f)]).filter_map(|f| Some((f, Lie::of_face(m, f).filter(Lie::exact)?))).collect()
}

/// The parts among `ids` whose tiles a scale keeps: not the whole ship's, which grows with all that is on it; not a placed prop's or a
/// linked copy's, which are their library's or each other's still; and not a room's, which is made again from its record.
fn scaled_alone(d: &Design, c: &Companion, ids: &[PartId]) -> Vec<PartId> {
    let asked: HashSet<PartId> = ids.iter().copied().collect();
    if asked.len() > 1 && d.parts.iter().all(|p| asked.contains(&p.id)) {
        return vec![];
    }
    let mut others: HashSet<PartId> = c.links.values().flat_map(|g| g.parts.iter().map(|p| p.id)).collect();
    others.extend(c.props.iter().flat_map(|p| p.placed.values()).flat_map(|x| x.parts.iter().map(|p| p.id)));
    if let Some(e) = &c.rooms {
        others.extend(e.rooms.values().flat_map(|r| &r.parts).chain(e.links.values().flat_map(|l| &l.parts)).filter_map(|p| p.part));
    }
    let mut out: Vec<PartId> = asked.into_iter().filter(|id| !others.contains(id)).collect();
    out.sort_unstable();
    out
}

/// The faces of the parts `ids` whose tiles keep their size, for the page: when the parts are scaled whole, or have points moved.
pub fn tiled_faces(d: &Design, c: &Companion, ids: &[PartId], scaled: bool) -> Vec<(PartId, Vec<u32>)> {
    let of = if scaled { scaled_alone(d, c, ids) } else { ids.to_vec() };
    let one = |id: &PartId| Some((*id, lies(d, c, d.parts.held(*id)?).into_iter().map(|x| x.0).collect::<Vec<u32>>()));
    of.iter().filter_map(one).filter(|x| !x.1.is_empty()).collect()
}

/// A face as it is after the edit: the corners it had with where they are, and the sheet of its texture.
struct Now {
    face: u32,
    n: Vec3,
    sheet: usize,
    corners: Vec<(Vec3, Vec3)>,
}

/// The first of some corners in the texture's own order: its left and lower one.
fn first<'a>(l: &Lie, of: impl Iterator<Item = &'a (Vec3, Vec3)>) -> Option<(Vec3, Vec3)> {
    let key = |p: &Vec3| {
        let uv = l.at(p);
        [((uv[0] + uv[1]) / SAME).round(), p[0], p[1], p[2]]
    };
    of.min_by(|a, b| key(&a.0).iter().zip(&key(&b.0)).map(|(x, y)| x.total_cmp(y)).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)).copied()
}

/// `now`, the faces of part `id` of the ship `d` after an edit, with the default tiles that it stretched at their size again.
pub(crate) fn tiles_kept(d: &Design, c: &Companion, id: PartId, now: &Arc<Mesh>, went: &Went) -> Arc<Mesh> {
    let Some((part, was)) = d.parts.held(id).and_then(|p| Some((p, crate::build::crew_spots::own_mesh(p)?))) else { return now.clone() };
    let of = lies(d, c, part);
    if of.is_empty() || now.faces() == 0 {
        return now.clone();
    }
    let mut sheets: Vec<Lie> = vec![];
    let mut sheet_of: HashMap<u32, usize> = HashMap::new();
    let mut known: HashMap<[i64; 8], usize> = HashMap::new();
    for (f, l) in &of {
        let s = *known.entry(l.sheet()).or_insert_with(|| {
            sheets.push(*l);
            sheets.len() - 1
        });
        sheet_of.insert(*f, s);
    }
    let after = match went {
        Went::By(_) => by_number(was, now, &sheet_of),
        Went::Points(moves) => by_place(was, now, &sheet_of, moves),
    };
    let up = |l: &Lie, n: &Vec3| match went {
        Went::By(m) => Some(apply_vector(m, &l.gv)),
        Went::Points(_) => turned(&l.gv, &l.n, n),
    };
    let moved = matches!(went, Went::By(_));
    let stayed = |x: &&(Vec3, Vec3)| !moved && x.0 == x.1;
    // Where each sheet goes on from: a corner that stayed, else its first.
    let from: Vec<Option<(Vec3, Vec3)>> = sheets.iter().enumerate().map(|(i, l)| {
        let all = || after.iter().filter(|x| x.sheet == i).flat_map(|x| x.corners.iter());
        first(l, all().filter(stayed)).or_else(|| first(l, all()))
    }).collect();
    let mut new: Vec<(u32, Vec2)> = vec![];
    for x in &after {
        // Moved or turned as it was, it takes its texture along.
        if Lie::of_face(now, x.face).is_some_and(|l| l.exact()) {
            continue;
        }
        let l = &sheets[x.sheet];
        let flat = moved || dot(&l.n, &x.n) >= SAME_WAY;
        let own = || first(l, x.corners.iter().filter(stayed)).or_else(|| first(l, x.corners.iter()));
        let Some((p, q)) = (if flat { from[x.sheet] } else { own() }) else { continue };
        let Some(lie) = up(l, &x.n).and_then(|up| l.laid(x.n, up, q, l.at(&p))) else { continue };
        let pos = now.shape.pos.view();
        new.extend(now.corners(x.face).map(|c| (c, lie.at(pos.at(c)).map(fround))));
    }
    if new.is_empty() {
        return now.clone();
    }
    let mut c = Columns::of(now);
    c.uv = now.uv.set(new.into_iter());
    c.finish(Some(now))
}

/// The direction a flat face looks; None for one bent or without area.
fn looks(m: &Mesh, f: u32) -> Option<Vec3> {
    let pos = m.shape.pos.view();
    let one = |t: u32| {
        let [a, b, c] = pos.tri(t);
        let n = cross(&sub(b, a), &sub(c, a));
        unit_div_over(&n, length_hypot(&n), 1e-9)
    };
    let n = m.tris(f).find_map(one)?;
    m.tris(f).filter_map(one).all(|x| dot(&x, &n) >= SAME_WAY).then_some(n)
}

/// A part moved whole keeps its faces and their order.
fn by_number(was: &Mesh, now: &Mesh, sheet_of: &HashMap<u32, usize>) -> Vec<Now> {
    let (p, q) = (was.shape.pos.view(), now.shape.pos.view());
    let one = |f: u32| {
        let sheet = *sheet_of.get(&f)?;
        Some(Now { face: f, n: looks(now, f)?, sheet, corners: was.corners(f).zip(now.corners(f)).map(|(a, b)| (*p.at(a), *q.at(b))).collect() })
    };
    (0..was.faces().min(now.faces())).filter_map(one).collect()
}

/// Faces after points of the part moved: known again by the corners their triangles had. One cut anew isn't found, nor is a new one.
fn by_place(was: &Mesh, now: &Mesh, sheet_of: &HashMap<u32, usize>, moves: &[Moved]) -> Vec<Now> {
    let (pos, new) = (was.shape.pos.view(), now.shape.pos.view());
    let mut places = Welder::new();
    let mut tris: HashMap<[u32; 3], u32> = HashMap::new();
    let sorted = |mut k: [u32; 3]| {
        k.sort_unstable();
        k
    };
    for f in 0..was.faces() {
        for t in was.tris(f) {
            tris.insert(sorted(pos.tri(t).map(|p| places.id(p))), f);
        }
    }
    let mut landed = Welder::new();
    let mut back: HashMap<u32, Vec3> = HashMap::new();
    for m in moves {
        back.entry(landed.id(&m.to)).or_insert(m.from);
    }
    // Where a corner was: a place that a point came to had that one, and any other has the point it always had.
    let had = |q: &Vec3| landed.find(q).and_then(|i| back.get(&i)).copied().unwrap_or(*q);
    let one = |f: u32| {
        let mut sheet = None;
        for t in now.tris(f) {
            let k = new.tri(t).map(|q| places.find(&had(q)));
            let s = *sheet_of.get(tris.get(&sorted([k[0]?, k[1]?, k[2]?]))?)?;
            if *sheet.get_or_insert(s) != s {
                return None;
            }
        }
        let n = looks(now, f)?;
        let corner = |c: u32| {
            let q = *new.at(c);
            let p = had(&q);
            // One that a hair's move brought back is one that stayed.
            if length_hypot(&sub(&p, &q)) < 1e-9 { (q, q) } else { (p, q) }
        };
        Some(Now { face: f, n, sheet: sheet?, corners: now.corners(f).map(corner).collect() })
    };
    (0..now.faces()).filter_map(one).collect()
}

/// The ship `after` the parts `ids` of `before` were moved by `m`, with the default tiles of those it scaled at their size.
pub(crate) fn scaled_tiles_kept(before: &Design, c: &Companion, after: &Arc<Design>, ids: &[PartId], m: &Mat4) -> Arc<Design> {
    let row = |i: usize| [m[4 * i], m[4 * i + 1], m[4 * i + 2]];
    // A mirror leaves each corner its texture, and so does one that scales as well.
    if no_scale(m) || dot(&cross(&row(0), &row(1)), &row(2)) <= 0.0 {
        return after.clone();
    }
    let one = |id: PartId| {
        let p = after.parts.held(id)?;
        let mesh = crate::build::crew_spots::own_mesh(p)?;
        let new = tiles_kept(before, c, id, mesh, &Went::By(m));
        (!Arc::ptr_eq(&new, mesh)).then(|| Arc::new(with_mesh(p, new)))
    };
    let parts: Vec<Arc<Part>> = scaled_alone(before, c, ids).into_iter().filter_map(one).collect();
    if parts.is_empty() { after.clone() } else { replace_parts(after, &parts) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::edit::State;
    use crate::interior::proof::{after, edits_of, empty_ship};

    fn go(s: &State, edits: &str) -> State {
        after(s, edits_of(&format!("[{edits}]"))).unwrap_or_else(|e| panic!("{}", e.message))
    }

    const BOX: &str = r#"{"op":"addPartOfType","args":["Hull",{"faces":{"shapes":[{"shape":"box","args":[[0,0,0],[10,20,8]]}]}}]}"#;

    fn mesh(s: &State, id: u16) -> Arc<Mesh> {
        s.design().parts.held(PartId(id)).unwrap().meshes().next().unwrap().clone()
    }

    fn hull(s: &State) -> u16 {
        s.design().parts.iter().find(|p| p.ty == HULL).unwrap().id.0
    }

    /// Every face at the default's size, and the UV at a corner of the face that looks along `n`.
    fn uv_at(s: &State, n: Vec3, p: Vec3) -> Vec2 {
        let m = mesh(s, hull(s));
        for f in 0..m.faces() {
            assert!(Lie::of_face(&m, f).is_some_and(|l| l.exact()), "face {f} is stretched");
        }
        let f = (0..m.faces()).find(|f| dot(&looks(&m, *f).unwrap(), &n).abs() > 0.999 && m.corners(*f).any(|c| *m.shape.pos.view().at(c) == p)).unwrap();
        m.uv.at(m.corners(f).find(|c| *m.shape.pos.view().at(*c) == p).unwrap())
    }

    #[test]
    fn a_scaled_box_has_more_tiles_not_larger_ones() {
        let s = go(&empty_ship().unwrap(), &format!("{BOX},{}", BOX.replace("[0,0,0],[10,20,8]", "[50,0,0],[60,9,9]")));
        let id = hull(&s);
        let top = uv_at(&s, [0.0, 0.0, 1.0], [0.0, 0.0, 8.0]);
        let by = |s: &State, m: &str| go(s, &format!(r#"{{"op":"transformParts","args":[[{id}],{m}]}}"#));
        let large = by(&s, "[1.6,0,0,0, 0,3,0,0, 0,0,1,0, 0,0,0,1]");
        assert_eq!(uv_at(&large, [0.0, 0.0, 1.0], [0.0, 0.0, 8.0]), top);
        // Turned and scaled in one.
        let turned = by(&s, "[0,-3,0,0, 1.6,0,0,0, 0,0,1,0, 0,0,0,1]");
        assert_eq!(uv_at(&turned, [0.0, 0.0, 1.0], [0.0, 0.0, 8.0]), top);
        // The whole ship keeps its looks.
        let whole = go(&s, r#"{"op":"scaleShip","args":[2]}"#);
        let m = mesh(&whole, id);
        assert!((0..m.faces()).all(|f| !Lie::of_face(&m, f).unwrap().exact()));
    }

    #[test]
    fn a_wall_moved_leaves_the_texture_in_its_place() {
        let s = go(&empty_ship().unwrap(), BOX);
        let id = hull(&s);
        let up = [0.0, 0.0, 1.0];
        let still = uv_at(&s, up, [0.0, 0.0, 8.0]);
        // The side at x = 10, by its corners; the near end's corners stay.
        let points = "[[10,0,0],[10,20,0],[10,0,8],[10,20,8]]";
        let long = go(&s, &format!(r#"{{"op":"moveElements","args":[{id},{{"points":{points}}},[1,0,0,7, 0,1,0,0, 0,0,1,0, 0,0,0,1]]}}"#));
        assert_eq!(uv_at(&long, up, [0.0, 0.0, 8.0]), still);
        // The other end: the texture stays at x = 10.
        let was = uv_at(&s, up, [10.0, 20.0, 8.0]);
        let near = points.replace("[10,", "[0,");
        let long = go(&s, &format!(r#"{{"op":"moveElements","args":[{id},{{"points":{near}}},[1,0,0,-7, 0,1,0,0, 0,0,1,0, 0,0,0,1]]}}"#));
        assert_eq!(uv_at(&long, up, [10.0, 20.0, 8.0]), was);
        // One edge raised and one corner moved: slopes and triangles have the size as well.
        for one in ["[[10,0,8],[10,20,8]]", "[[10,20,8]]"] {
            let bent = go(&s, &format!(r#"{{"op":"moveElements","args":[{id},{{"points":{one}}},[1,0,0,2, 0,1,0,0, 0,0,1,5, 0,0,0,1]]}}"#));
            let _ = uv_at(&bent, [0.0, 0.0, -1.0], [0.0, 0.0, 0.0]);
        }
        // Pulled: the sides slide with it.
        let m = mesh(&s, id);
        let top = (0..m.faces()).find(|f| looks(&m, *f).unwrap()[2].abs() > 0.9 && m.shape.pos.view().at(m.corners(*f).start)[2] == 8.0).unwrap();
        let tall = go(&s, &format!(r#"{{"op":"pushPull","args":[{id},{{"faces":[{top}]}},{{"distance":6}}]}}"#));
        let _ = uv_at(&tall, [0.0, 0.0, -1.0], [0.0, 0.0, 0.0]);
    }

    #[test]
    fn what_the_user_laid_or_painted_is_stretched_as_before() {
        let s = go(&empty_ship().unwrap(), BOX);
        let id = hull(&s);
        let long = r#",{"op":"moveElements","args":[ID,{"points":[[10,0,0],[10,20,0],[10,0,8],[10,20,8]]},[1,0,0,7, 0,1,0,0, 0,0,1,0, 0,0,0,1]]}"#.replace("ID", &id.to_string());
        let scale = format!(r#"{{"op":"transformUV","args":[[{{"part":{id}}}],{{"scale":[2,2]}}]}}"#);
        let paint = format!(r#"{{"op":"setFaceAttributes","args":[{id},"all",{{"texIndex":3}}]}}"#);
        for mine in [&scale, &paint] {
            let was = mesh(&go(&s, mine), id);
            let now = mesh(&go(&s, &format!("{mine}{long}")), id);
            let uvs = |m: &Mesh| (0..m.corners_len() as u32).map(|c| m.uv.at(c)).collect::<Vec<_>>();
            assert_eq!(uvs(&was), uvs(&now));
        }
    }
}
