// SPDX-License-Identifier: MIT
//! Map to strip: a band of faces laid along one strip of a texture, as a trim sheet is used. U runs on along the band, one
//! repeat every `repeat_ft` feet, carried face to face across their shared edges as the band would unfold (so it bends
//! round corners with no jump); V spans the strip's rows across each face, from the strip's v0 at the face's lower side to
//! v1 at its upper side (flip turns it over). Reads unmirrored from outside: u right, v up as one looks at a face.

use crate::companion::surface::surface_of;
use crate::companion::{Text, UvLayer};
use crate::format::errors::SohError;
use crate::given::{plural, MeshFace};
use crate::js::json::string_value;
use crate::js::jsnum::{js_max, js_min, to_js_string};
use crate::js::map::JsMap;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{field, quoted, units_of, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::charts::{face_edges, face_geom, face_keys, pos_key, ChartFace, Edge};
use crate::texture::pack_islands::option_flag;
use crate::texture::surface_state::{write_shown, FaceAt, WriteFacesChange};
use crate::texture::uv::{resolve_selection, UvSelection};
use crate::texture::uv_edits::{pinned_faces_of, pinned_note};
use crate::vec3::{cross, dot, length_hypot, mid, scale, sub, unit_div_over, Vec2, Vec3};
use crate::wire::Value;
use std::collections::HashMap;
use std::sync::Arc;

const STRIP: &str = "can't map to a strip";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("stripUV", |a, _| {
        let strip = a.typed(1, "strip")?;
        let opts = a.typed_or_default(2, "opts")?;
        Ok(Arc::new(StripUV { sel: crate::texture::uv::given_selection(a.value(0)?), strip, opts }))
    });
}

/// A strip of a texture: its rows as V in the texture's own 0 to 1, and the feet one repeat covers along U.
#[derive(Clone)]
pub struct StripSpec {
    pub texture: Text,
    pub v: Vec2,
    pub repeat_ft: f64,
}

#[derive(Clone, Copy, Default)]
pub struct StripUVOpts {
    pub flip: bool,
    pub along: Option<Vec3>,
}

fn unit(a: &Vec3) -> Option<Vec3> {
    unit_div_over(a, length_hypot(a), 1e-12)
}

/// `v` made square to `n` (in the plane `n` faces).
fn in_plane(v: &Vec3, n: &Vec3) -> Vec3 {
    sub(v, &scale(n, dot(v, n)))
}

/// A face to lay: a stored one, or all the stored ones that the user sees as one.
#[derive(Clone)]
pub struct StripFace {
    pub mesh: Arc<Mesh>,
    /// Ascending.
    pub stored: Vec<u32>,
    /// It as one face, with its outline.
    pub item: ChartFace,
}

impl StripFace {
    /// `stored`: one or more faces of `mesh`.
    pub fn new(mesh: &Arc<Mesh>, stored: Vec<u32>) -> StripFace {
        let chart = |mesh: &Arc<Mesh>, face: u32| {
            let f = (&**mesh, face);
            let keys = face_keys(f);
            ChartFace { face: MeshFace { mesh: mesh.clone(), face }, g: face_geom(f), edges: face_edges(f, None), keys, size: 0.0 }
        };
        let item = match stored[..] {
            [one] => chart(mesh, one),
            _ => {
                let mut b = MeshBuilder::new(stored.iter().map(|f| mesh.tris(*f).len()).sum(), 1);
                for c in stored.iter().flat_map(|f| mesh.corners(*f)) {
                    b.corner(*mesh.shape.pos.view().at(c), *mesh.nrm.view().at(c), mesh.uv.at(c), &[0]);
                }
                b.face(3, mesh.attr(stored[0]), &[], None);
                chart(&b.finish(None), 0)
            }
        };
        StripFace { mesh: mesh.clone(), stored, item }
    }

    /// Its corners, stored face after stored face.
    pub fn corners(&self) -> impl Iterator<Item = &Vec3> + Clone {
        let pos = self.mesh.shape.pos.view();
        self.stored.iter().flat_map(move |f| pos.iter_of(self.mesh.corners(*f)))
    }

    /// A list of a value a corner, by stored face.
    pub fn apart<T>(&self, all: Vec<T>) -> Vec<(u32, Vec<T>)> {
        let mut all = all.into_iter();
        self.stored.iter().map(|f| (*f, all.by_ref().take(self.mesh.corners(*f).len()).collect())).collect()
    }
}

/// Where a face meets face `j`: two points of the edge they share.
#[derive(Clone, Copy)]
pub struct Meet {
    pub j: usize,
    pub a: Vec3,
    pub b: Vec3,
}

/// For each face, those it shares a whole edge with, and the edge as the face has it.
pub fn whole_edges_met(faces: &[StripFace]) -> Vec<Vec<Meet>> {
    let mut by_edge: JsMap<&str, Vec<(usize, &Edge)>> = JsMap::new();
    for (i, f) in faces.iter().enumerate() {
        f.item.edges.iter().for_each(|e| by_edge.get_or_set(&e.key, Vec::new).push((i, e)));
    }
    let mut nb: Vec<Vec<Meet>> = vec![vec![]; faces.len()];
    for list in by_edge.values() {
        for (i, e) in list {
            nb[*i].extend(list.iter().filter(|(j, _)| j != i).map(|(j, _)| Meet { j: *j, a: e.a, b: e.b }));
        }
    }
    nb
}

/// The way along for the first face of a band: `along` in its plane, else toward the band's farthest face, else its longest edge.
pub fn first_along(faces: &[StripFace], first: usize, group: &[usize], along: Option<&Vec3>) -> Vec3 {
    let g = &faces[first].item.g;
    if let Some(a) = along.and_then(|a| unit(&in_plane(a, &g.normal))) {
        return a;
    }
    let (mut best, mut far) = (None, 0.0);
    for j in group {
        let d = in_plane(&sub(&faces[*j].item.g.centroid, &g.centroid), &g.normal);
        let l = length_hypot(&d);
        if l > far + 1e-9 {
            (far, best) = (l, Some(d));
        }
    }
    if let Some(a) = best.and_then(|b| unit(&b)) {
        return a;
    }
    let (mut long, mut ll) = ([1.0, 0.0, 0.0], 0.0);
    for e in &faces[first].item.edges {
        let d = sub(&e.b, &e.a);
        if length_hypot(&d) > ll + 1e-9 {
            (ll, long) = (length_hypot(&d), d);
        }
    }
    unit(&in_plane(&long, &g.normal)).unwrap_or([1.0, 0.0, 0.0])
}

/// Faces unfolded along their bands.
pub struct Unfolded {
    /// Each face's way along.
    pub along: Vec<Vec3>,
    /// What to add to `dot(place, along) / repeat_ft` for a place's U on that face: 0 at its band's start.
    pub offset: Vec<f64>,
    /// The faces that hang together, a list a band, its first face the lowest.
    pub bands: Vec<Vec<usize>>,
}

/// The length of a face's sides that run along `a`, and whether it has two of them, one across from the other.
fn sides_along(f: &StripFace, a: &Vec3) -> (f64, bool) {
    let across = cross(&f.item.g.normal, a);
    let (mut sum, mut lo, mut hi) = (0.0, f64::INFINITY, f64::NEG_INFINITY);
    for e in &f.item.edges {
        let d = sub(&e.b, &e.a);
        let l = length_hypot(&d);
        if dot(&d, a).abs() > 0.996 * l {
            sum += l;
            let at = dot(&e.a, &across);
            (lo, hi) = (js_min(lo, at), js_max(hi, at));
        }
    }
    (sum, hi - lo > 1e-3)
}

/// The way along carried from face `i`, where it is `a`, over the edge `m` into the next face, and whether it turned a corner there: None
/// for an edge of no length.
///
/// The part along the edge is kept and the part square to it turned into the next face's plane, as the two unfold. `corners`: where two
/// pieces of a frame meet at a miter, the strip turns with them instead. Such an edge is oblique to it, and the next face has two sides that
/// run the turned way, and hardly any the other.
pub fn carried(faces: &[StripFace], i: usize, a: &Vec3, m: &Meet, corners: bool) -> Option<(Vec3, bool)> {
    let e = unit(&sub(&m.b, &m.a))?;
    let (al, be) = (dot(a, &e), dot(a, &cross(&faces[i].item.g.normal, &e)));
    let t = cross(&faces[m.j].item.g.normal, &e);
    let to = |al: f64| unit(&[al * e[0] + be * t[0], al * e[1] + be * t[1], al * e[2] + be * t[2]]);
    let on = to(al)?;
    if corners && al.abs() > 0.3 && be.abs() > 0.3 {
        if let Some(turned) = to(-al) {
            let ((mine, both), (other, _)) = (sides_along(&faces[m.j], &turned), sides_along(&faces[m.j], &on));
            if both && mine > 3.0 * other {
                return Some((turned, true));
            }
        }
    }
    Some((on, false))
}

/// `faces` unfolded: faces joined across shared edges (`nb`) make a band; its first face takes the way `first` gives it, and each next
/// face the way along carried across the edge it shares, so that U runs on at every shared edge. `corners`: a strip turns at the miters of a
/// frame (`carried`), where U runs on at the middle of the edge.
pub fn unfold(faces: &[StripFace], nb: &[Vec<Meet>], repeat_ft: f64, corners: bool, first: &dyn Fn(usize, &[usize]) -> Vec3) -> Unfolded {
    let n = faces.len();
    let mut along_of: Vec<Option<Vec3>> = vec![None; n];
    let mut offset = vec![0.0; n];
    let mut bands = vec![];
    let u_at = |along: &Vec3, offset: f64, p: &Vec3| dot(p, along) / repeat_ft + offset;
    for s in 0..n {
        if along_of[s].is_some() {
            continue;
        }
        // The band of face s: every face joined to it.
        let mut group = vec![s];
        let mut seen = vec![false; n];
        seen[s] = true;
        let mut k = 0;
        while k < group.len() {
            for m in &nb[group[k]] {
                if !seen[m.j] {
                    seen[m.j] = true;
                    group.push(m.j);
                }
            }
            k += 1;
        }
        along_of[s] = Some(first(s, &group));
        let mut order = vec![s];
        k = 0;
        while k < order.len() {
            let i = order[k];
            k += 1;
            let Some(a) = along_of[i] else { continue };
            for m in &nb[i] {
                if along_of[m.j].is_some() {
                    continue;
                }
                let (next, turned) = carried(faces, i, &a, m, corners).unwrap_or((a, false));
                along_of[m.j] = Some(next);
                let at = if turned { mid(&m.a, &m.b) } else { m.a };
                offset[m.j] = u_at(&a, offset[i], &at) - dot(&at, &next) / repeat_ft;
                order.push(m.j);
            }
        }
        // From 0 at the band's start.
        let mut lo = f64::INFINITY;
        for i in &group {
            let Some(a) = along_of[*i] else { continue };
            lo = faces[*i].corners().fold(lo, |lo, p| js_min(lo, u_at(&a, offset[*i], p)));
        }
        group.iter().for_each(|i| offset[*i] -= lo);
        bands.push(group);
    }
    Unfolded { along: along_of.into_iter().map(|a| a.unwrap_or([1.0, 0.0, 0.0])).collect(), offset, bands }
}

/// Up a face as one looks at it, with `along` running right (normal x along), and how far the face reaches that way.
pub fn across_of(f: &StripFace, along: &Vec3) -> (Vec3, [f64; 2]) {
    let across = unit(&cross(&f.item.g.normal, along)).unwrap_or([0.0, 0.0, 1.0]);
    let (lo, hi) = f.corners().map(|p| dot(p, &across)).fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), c| (js_min(lo, c), js_max(hi, c)));
    (across, [lo, hi])
}

/// How far up the face each corner lies, 0 to 1. Corners at one place take one height: the first one's.
pub fn heights_of(f: &StripFace, along: &Vec3) -> Vec<f64> {
    let (across, [lo, hi]) = across_of(f, along);
    let mut keyed: HashMap<String, f64> = HashMap::new();
    f.corners().map(|p| *keyed.entry(pos_key(p)).or_insert_with(|| if hi - lo > 1e-12 { (dot(p, &across) - lo) / (hi - lo) } else { 0.0 })).collect()
}

/// Each face's corner UVs (tris order) for `faces` of one mesh, laid as a strip: faces joined across shared edges make a
/// band; its first face (the lowest) takes `along` (or the band's long way), and each next face the way along carried
/// across the edge it shares, as the band unfolds; u = feet along over `repeat_ft`, joined at every shared edge, from 0 at
/// the band's start; v from v[0] to v[1] across each face (its lower side v[0], flip: v[1]). Faces of one group, whose inner lines
/// are hidden, are one face: the strip lies once over all of it.
pub fn strip_layout(m: &Arc<Mesh>, faces: &[u32], v: &Vec2, repeat_ft: f64, o: &StripUVOpts) -> Vec<Vec<Vec2>> {
    let mut groups: JsMap<u32, Vec<u32>> = JsMap::new();
    faces.iter().for_each(|f| groups.get_or_set(m.group_of(*f), Vec::new).push(*f));
    let units: Vec<StripFace> = groups.into_entries().map(|(_, stored)| StripFace::new(m, stored)).collect();
    let u = unfold(&units, &whole_edges_met(&units), repeat_ft, false, &|s, group| first_along(&units, s, group, o.along.as_ref()));
    let [v0, v1] = if o.flip { [v[1], v[0]] } else { *v };
    let mut out: HashMap<u32, Vec<Vec2>> = HashMap::new();
    for (i, f) in units.iter().enumerate() {
        let uvs = f.corners().zip(heights_of(f, &u.along[i])).map(|(p, t)| [dot(p, &u.along[i]) / repeat_ft + u.offset[i], v0 + (v1 - v0) * t]).collect();
        out.extend(f.apart(uvs));
    }
    faces.iter().map(|f| out.get(f).cloned().unwrap_or_default()).collect()
}

/// stripUV(faces, strip, opts?): lays the picked faces along one strip of a texture (StripSpec: the texture's id, the
/// strip's rows as V, the feet one repeat covers along U) and puts them on its slot, as one undo step: strip_layout,
/// part by part (each state of a door its own). The texture must repeat and have a slot of its own: a strip runs on
/// along U, past the texture's edge, which a picture (never tiled) or a piece of a sheet can't. One not yet on any
/// faces is refused too: apply it first. An island holding a pinned corner stays as it lies.
#[derive(Clone)]
pub struct StripUV {
    pub sel: Vec<UvSelection>,
    pub strip: StripSpec,
    pub opts: StripUVOpts,
}

impl Op for StripUV {
    fn label(&self) -> String {
        "Map to strip".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let refuse = |m: String| Err(SohError::new(format!("{STRIP}: {m} Nothing was changed.")));
        let (d, c, strip) = (before.design(), before.companion(), &self.strip);
        let entry = surface_of(d, c)?;
        let Some(t) = entry.textures.iter().find(|x| x.id == strip.texture) else {
            return refuse(format!("there is no texture {}.", quoted(Some(&string_value(&strip.texture.to_units())))));
        };
        let name = &t.name;
        let Some(place) = &t.place else { return refuse(format!("{name} isn't on any faces yet, so it has no slot; apply it first.")) };
        if !t.repeats {
            return refuse(format!("{name} is a picture, and a strip runs on along U past its edge; a picture is never tiled. Make it a Surface first."));
        }
        if place.rect.is_some() {
            return refuse(format!("{name} is a piece of the sheet in slot {}, and a strip runs on along U past its rect; give it a slot of its own first.", place.slot));
        }
        let mut changes: Vec<WriteFacesChange> = vec![];
        let mut kept = 0;
        for m in resolve_selection(d, &self.sel, STRIP)? {
            // An island holding a pinned corner stays as it lies.
            let held = pinned_faces_of(&m, UvLayer::Base, c)?;
            let picked: Vec<u32> = m.picked.iter().copied().filter(|i| !held.has(i)).collect();
            kept += m.picked.len() - picked.len();
            let uvs = strip_layout(&m.faces, &picked, &strip.v, strip.repeat_ft, &self.opts);
            for (face, uvs) in picked.into_iter().zip(uvs) {
                let at = FaceAt { part: m.part, state: m.state, face, f: MeshFace { mesh: m.faces.clone(), face } };
                changes.push(WriteFacesChange { at, slot: Some(place.slot as u8), uvs: Some(uvs) });
            }
        }
        if changes.is_empty() {
            let held = if kept > 0 { format!(" ({})", pinned_note(kept)) } else { String::new() };
            return refuse(format!("the selection holds no face to lay{held}."));
        }
        let mut notes = if kept > 0 { vec![pinned_note(kept)] } else { vec![] };
        notes.push(format!(
            "{} laid along {name}'s strip from v {} to {}{}, one repeat every {} ft, on slot {}.",
            plural(changes.len() as f64, "face", "faces"), to_js_string(strip.v[0]), to_js_string(strip.v[1]), if self.opts.flip { ", upside down" } else { "" }, to_js_string(strip.repeat_ft), place.slot
        ));
        Ok(Made::new(write_shown(d, &changes)?, ChangeEvent::unknown().with_notes(notes)))
    }
}

impl FromValue for StripSpec {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{STRIP}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("the strip is { texture, v: [v0, v1], repeatFt }")) };
        let texture = m.get("texture").and_then(units_of).map(|u| Text::from_units(&u)).ok_or_else(|| refuse("texture is a texture id, like tex-3"))?;
        let rows = m.get("v").and_then(|v| <[f64; 2]>::from_value(v, "v").ok()).filter(|v| v[0] != v[1]);
        let v = rows.ok_or_else(|| refuse("v is the strip's rows [v0, v1], two different numbers"))?;
        match m.get("repeatFt") {
            Some(Value::Num(ft)) if ft.is_finite() && *ft > 0.0 => Ok(StripSpec { texture, v, repeat_ft: *ft }),
            _ => Err(refuse("repeatFt is the feet one repeat covers, above 0")),
        }
    }
}

impl FromValue for StripUVOpts {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{STRIP}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("the options are { flip?, along? }")) };
        let flip = option_flag(m, "flip", STRIP)?.unwrap_or(false);
        let direction = |v: &Value| <[f64; 3]>::from_value(v, "along").ok().filter(|a| length_hypot(a) > 1e-9).ok_or_else(|| refuse("along is a direction [x, y, z]"));
        Ok(StripUVOpts { flip, along: field(m, "along").map(direction).transpose()? })
    }
}
