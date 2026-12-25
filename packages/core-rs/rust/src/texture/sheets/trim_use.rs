// SPDX-License-Identifier: MIT
//! What each strip and piece of a texture is used for on the ship: how much of it, on what, in which rooms and how it is laid. Asked by a
//! page once for a design and a texture (`trimUse`). The rules are in SHEETS.md.

use super::bands::{capital, shared_trouble, shown_of, On, Shown, TrimKind, Trims};
use super::face_islands::{islands_by, meetings, outlines, Edge, Meetings};
use super::propose::{guess, guess_kept, guess_of, Found};
use super::trim::EDGE;
use crate::build::rooms::group_text;
use crate::companion::surface::surface_of;
use crate::companion::surface_paint::stack_of;
use crate::companion::surface_trim::{unread_trim, TrimBands};
use crate::companion::{Companion, SurfaceEntry, SurfaceTexture, Text};
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::part_types::{DOOR, LIFT, ROOM_VOID, TURRET};
use crate::format::parts::{part_type_name, Part, PartBody, PartId, StateId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::movement::height_above_floor;
use crate::geometry::state::landed_state;
use crate::interior::contents::owners;
use crate::interior::part_places::part_places;
use crate::js::jsnum::{js_max, js_min};
use crate::mesh::Mesh;
use crate::model::bodies::in_ship;
use crate::model::state_parts::{DOOR_CLOSED, LIFT_CAR};
use crate::render::lighting::Look;
use crate::render::own_textures::is_own_textured;
use crate::render::scene::{drawn_meshes, on_a_ship, turret_states};
use crate::texture::charts::face_geom;
use crate::texture::image_size::shown_size;
use crate::texture::surface_state::{faces_by_slot, in_rect, place_is_stale, FaceAt};
use crate::vec3::{add, add_scaled, box_of, cross, dot, length_hypot, scale, sub, Bounds, Vec2, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

named! {
    /// What a face is on the ship.
    pub enum FaceKind {
        Walls = "walls",
        Floors = "floors",
        Ceilings = "ceilings",
        Slopes = "slopes",
        Tops = "tops",
        Doors = "doors",
        Furniture = "furniture",
        Other = "other",
    }
}
named! {
    /// Where the strips are from: the notes, or found from the faces.
    pub enum UseFrom {
        Notes = "notes",
        Faces = "faces",
    }
}

/// Areas are in square feet, everywhere here.
#[derive(Clone, PartialEq, Debug)]
pub struct KindArea {
    pub kind: FaceKind,
    pub area: f64,
}
#[derive(Clone, PartialEq, Debug)]
pub struct RoomArea {
    /// Its place in `TrimUse::rooms`.
    pub room: usize,
    pub area: f64,
}
/// Shares of the area: at the sheet's own scale, even at another, stretched.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Laid {
    pub true_size: f64,
    pub even: f64,
    pub stretched: f64,
}

/// What a strip or piece is used for. A door's faces count once, as it stands closed.
#[derive(Clone, PartialEq, Debug)]
pub struct PlaceUse {
    pub id: Text,
    pub name: Text,
    pub kind: TrimKind,
    /// x, y, width, height in px of `TrimUse::size`.
    pub rect: [u16; 4],
    pub faces: usize,
    pub parts: usize,
    pub doors: usize,
    pub area: f64,
    /// Largest first.
    pub kinds: Vec<KindArea>,
    /// Largest first. A door is in none.
    pub rooms: Vec<RoomArea>,
    pub laid: Laid,
    /// How far its faces reach across it, in feet, at 10, 50 and 90% of the area.
    pub across: [f64; 3],
    /// The share of the area that faces up or down, within 45 degrees, whatever it is of: over half, and that reach is a width.
    pub flat: f64,
    /// Px a foot along it and across it, at the middle of the area.
    pub scale: [f64; 2],
}

/// A texture's strips and pieces with what they are used for, and its faces one by one.
#[derive(Clone, PartialEq, Debug)]
pub struct TrimUse {
    pub from: UseFrom,
    /// It counts as a trim sheet: strips in the notes, or `propose::SHEET_STRIPS` found.
    pub sheet: bool,
    pub drawn: bool,
    /// The picture of its slot; on none, that of its layers, or 1 x 1 where it has none and nobody knows.
    pub size: [u16; 2],
    pub px_per_ft: Option<f64>,
    pub faces: usize,
    pub parts: usize,
    pub area: f64,
    /// Strips by row, then pieces by row and column.
    pub places: Vec<PlaceUse>,
    pub rooms: Vec<Text>,
    /// Rows no face shows: the first and how many.
    pub unused: Vec<[usize; 2]>,
    pub problem: Option<String>,
    /// Four numbers a face as the user sees one: its place in `places` or -1, its island, its room or -1, 1 where the view shows its state.
    pub face_rows: Arc<[i32]>,
    /// Four numbers a stored face: its part, its state or -1, its number in the part, the face it is of.
    pub stored_rows: Arc<[i32]>,
    /// The edges of the faces in the state the view shows, in the order of the faces: both ends in feet (6 an edge), the same ends as UVs
    /// (4), and its face, the face in the same plane across it or -1, 1 where the picture runs on across it (3).
    pub edge_at: Arc<[f32]>,
    pub edge_uv: Arc<[f32]>,
    pub edge_of: Arc<[i32]>,
}

// ------------------------------------------------------------------ which faces count

/// The state whose faces count: a door's closed one when it stores one, a lift's car, else the state the part is stored in. None for a part
/// without states. (A turret's states are its pieces, and more than one of them counts: `counts`.)
pub(crate) fn counted_state(p: &Part) -> Option<StateId> {
    let PartBody::State(s) = &p.body else { return None };
    let has = |st: StateId| s.meshes.iter().any(|m| m.state == st && m.mesh.faces() > 0);
    Some(match p.ty {
        DOOR if has(DOOR_CLOSED) => DOOR_CLOSED,
        LIFT if has(LIFT_CAR) => LIFT_CAR,
        _ => s.current,
    })
}

/// Whether the faces of part `p` in this state count. A door's, landing gear's and a lift's are the same ones in many positions, of which
/// one counts. A turret's base, gun and screen are different faces, seen together.
pub(crate) fn counts(p: &Part, state: Option<StateId>) -> bool {
    match (&p.body, state) {
        (PartBody::State(s), Some(st)) if p.ty == TURRET => turret_states(&s.meshes.iter().map(|m| m.state).collect::<Vec<_>>(), s.current).contains(&st),
        (_, state) => state == counted_state(p),
    }
}

/// Those of `faces`, stored ones on slot `slot`, that show its texture on a finished ship. The others are of walked spaces, barriers, jigs
/// and the like, which nobody sees, or show a picture of the game's own in place of slot 0, as a station's screen does.
pub(crate) fn on_ships(d: &Design, slot: u16, faces: &[FaceAt]) -> Vec<FaceAt> {
    let mut last = (None, false);
    let shows = |id: PartId| d.parts.held(id).is_some_and(|p| on_a_ship(p) && !(slot == 0 && is_own_textured(p.ty, &Look::Flight)));
    let one = |x: &&FaceAt| {
        if last.0 != Some(x.part) {
            last = (Some(x.part), shows(x.part));
        }
        last.1
    };
    faces.iter().filter(one).cloned().collect()
}

/// How much of the ship these stored faces cover, in square feet: each part's in one position, as `counts` has it.
pub(crate) fn area_of_faces<'a>(d: &Design, faces: impl IntoIterator<Item = &'a FaceAt>) -> f64 {
    let mut last = (None, false);
    let mut sum = 0.0;
    for x in faces {
        if last.0 != Some((x.part, x.state)) {
            last = (Some((x.part, x.state)), d.parts.held(x.part).is_some_and(|p| counts(p, x.state)));
        }
        if last.1 {
            sum += face_geom((&x.f.mesh, x.f.face)).area;
        }
    }
    sum
}

// ------------------------------------------------------------------ the strips

/// The strips and pieces a texture has, and where they are from.
struct Strips {
    from: UseFrom,
    /// It counts as a trim sheet.
    sheet: bool,
    /// None for a plain picture.
    trims: Option<Trims>,
    problem: Option<String>,
}

/// Those of the notes, else those that `guess` finds for the picture in a slot of this size. A texture that shares its slot with others has
/// none, and says why.
fn strips_of(d: &Design, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, guess: impl FnOnce(u16, Vec2) -> Arc<TrimBands>) -> Strips {
    let slots = &d.head.header.slots;
    let place = t.place.filter(|_| !place_is_stale(t, slots));
    let sentence = |why: String| Some(format!("{}.", capital(&why)));
    let none = |from, problem| Strips { from, sheet: false, trims: None, problem };
    let own = Trims::of(d, entry, &t.id);
    if let Some(why) = place.and_then(|_| shared_trouble(t)) {
        return none(if own.is_ok() { UseFrom::Notes } else { UseFrom::Faces }, sentence(why));
    }
    match (own, place) {
        (Ok(s), _) => Strips { from: UseFrom::Notes, sheet: true, trims: Some(s), problem: None },
        // An edit would lose what this version can't read, so nothing else is offered in its place.
        (Err(why), _) if unread_trim(t) => none(UseFrom::Notes, sentence(why)),
        (_, None) => none(UseFrom::Faces, None),
        (_, Some(p)) => {
            let b = guess(p.slot, shown_size(slots.get(usize::from(p.slot)), p.slot as u8));
            let found = Found::of(&b);
            Strips { from: UseFrom::Faces, sheet: found == Found::Sheet, trims: (found != Found::Nothing).then(|| Trims::marked(d, t, &b)), problem: None }
        }
    }
}

/// How many strips and how many pieces texture `t` has, as trimUse gives them, and whether they were found from the faces. `faces`: the
/// stored ones on its slot, as `on_ships` gives them.
pub(crate) fn strips_and_pieces(d: &Design, entry: &Arc<SurfaceEntry>, t: &SurfaceTexture, faces: &[FaceAt]) -> (usize, usize, bool) {
    let s = strips_of(d, entry, t, |slot, size| guess_of(d, slot, size, faces));
    let Some(trims) = s.trims else { return (0, 0, false) };
    let pieces = trims.all.iter().filter(|x| x.kind == TrimKind::Piece).count();
    (trims.all.len() - pieces, pieces, s.from == UseFrom::Faces)
}

// ------------------------------------------------------------------ what a face is

const WHAT: &str = "can't measure what the strips are used for";

/// A piece of furniture: higher and lower than this, no longer than the third, and in no direction thinner than the last. In feet.
const LOW: f64 = 0.15 * FEET_PER_METER;
const HIGH: f64 = 1.5 * FEET_PER_METER;
const LONG: f64 = 2.2 * FEET_PER_METER;
const THIN: f64 = 0.25 * FEET_PER_METER;
/// People stand on a face when a point this far over it is over a floor, no further than the second from it.
const LOOK_FT: f64 = 1.5;
const FLOOR_FT: f64 = 2.25;
/// The cosine of 45 degrees, for what faces up or down, and that of 60, which is the sine of 30, for what stands upright.
const LEVEL: f64 = std::f64::consts::FRAC_1_SQRT_2;
const UPRIGHT: f64 = 0.5;
/// Two faces are in one plane when their directions agree to this cosine.
const ONE_PLANE: f64 = 0.995;
/// Two sizes that differ by no more than this are one, but for what rounding leaves.
const SAME_SIZE: f64 = 0.08 + 1e-9;
/// Runs of unused rows this long are told of, on a picture 2048 px high, and in proportion on others; never shorter ones than the second.
const UNUSED: f64 = 60.0 / 2048.0;
const LEAST_UNUSED: usize = 4;

/// A part whose box, over the faces that count, is that of a thing standing free: a console, a seat, a table.
fn is_furniture(p: &Part) -> bool {
    let meshes = match &p.body {
        PartBody::State(s) => s.meshes.iter().filter(|m| counts(p, Some(m.state))).map(|m| &m.mesh).collect::<Vec<_>>(),
        _ => p.meshes().collect(),
    };
    let Some(Bounds { min, max }) = box_of(meshes.into_iter().flat_map(|m| m.shape.pos.view().iter())) else { return false };
    let [x, y, z]: Vec3 = std::array::from_fn(|k| max[k] - min[k]);
    z > LOW && z < HIGH && js_max(x, y) < LONG && js_min(x, y) > THIN
}

/// Each triangle of a face on the ship.
fn tris(f: &Shown) -> impl Iterator<Item = [&Vec3; 3]> {
    f.stored.iter().flat_map(|n| f.mesh.shape.pos.view().tris_of(f.mesh.tris(*n)))
}

/// The way a face points, as those see it who can see it, by its own triangles: its stored normals may point anywhere. The game winds
/// clockwise, so it is against the cross product. None for one without an area, or whose triangles cancel out.
fn direction(f: &Shown) -> Option<Vec3> {
    let n = tris(f).fold([0.0; 3], |n, [a, b, c]| sub(&n, &cross(&sub(b, a), &sub(c, a))));
    let l = length_hypot(&n);
    (l > 1e-9 && l.is_finite()).then(|| scale(&n, 1.0 / l))
}

fn kind_of(d: &Arc<Design>, f: &Shown, way: Option<Vec3>) -> Result<FaceKind, SohError> {
    let Some([_, _, up]) = way else { return Ok(FaceKind::Other) };
    if up <= -LEVEL {
        return Ok(FaceKind::Ceilings);
    }
    if up.abs() <= UPRIGHT {
        return Ok(FaceKind::Walls);
    }
    if up < LEVEL {
        return Ok(FaceKind::Slopes);
    }
    let area = |[a, b, c]: &[&Vec3; 3]| length_hypot(&cross(&sub(b, a), &sub(c, a)));
    let Some([a, b, c]) = tris(f).max_by(|a, b| area(a).total_cmp(&area(b))) else { return Ok(FaceKind::Other) };
    let middle = scale(&add(&add(a, b), c), 1.0 / 3.0);
    let h = guarded(|| height_above_floor(d, &add_scaled(&middle, &[0.0, 0.0, 1.0], LOOK_FT), landed_state(), None), 0.0)?;
    Ok(if h > 0.0 && h < FLOOR_FT { FaceKind::Floors } else { FaceKind::Tops })
}

/// The room each of these parts is in, by the name the user knows it by: the notes' room, then a walked space of the part's own group name,
/// then where the part stands (interior/part_places.rs), then its group name, then its type's.
fn rooms_of(d: &Arc<Design>, c: &Arc<Companion>, parts: &HashSet<PartId>) -> Result<HashMap<PartId, Text>, SohError> {
    let owned = owners(d, c)?;
    let placed: HashMap<PartId, Text> = part_places(d, c)?.into_iter().filter(|x| parts.contains(&x.part)).filter_map(|x| Some((x.part, x.room?))).collect();
    let walked: HashSet<String> = d.parts.iter().filter(|p| p.ty == ROOM_VOID).map(|p| group_text(p)).filter(|g| !g.is_empty()).collect();
    let one = |id: &PartId| {
        let p = d.parts.held(*id)?;
        let kept = owned.get(id).and_then(|(key, _)| Some(c.rooms.as_ref()?.rooms.get(key)?.name.clone()));
        let group = Some(group_text(p)).filter(|g| !g.is_empty());
        let name = kept.or_else(|| group.as_ref().filter(|g| walked.contains(*g)).map(|g| g.as_str().into()));
        let name = name.or_else(|| placed.get(id).cloned()).or_else(|| group.map(Into::into));
        Some((*id, name.unwrap_or_else(|| part_type_name(p.ty).into())))
    };
    Ok(parts.iter().filter_map(one).collect())
}

// ------------------------------------------------------------------ how it is laid

/// Px a foot along and across the picture on a triangle, and its area. None for one without an area.
fn sizes([a, b, c]: [&Vec3; 3], uv: &[Vec2; 3], size: Vec2) -> Option<([f64; 2], f64)> {
    let (e, g) = (sub(b, a), sub(c, a));
    let (ee, eg, gg) = (dot(&e, &e), dot(&e, &g), dot(&g, &g));
    let den = ee * gg - eg * eg;
    if !(den > 1e-12 && den.is_finite()) {
        return None;
    }
    let one = |k: usize| {
        let (p, q) = (uv[1][k] - uv[0][k], uv[2][k] - uv[0][k]);
        let (x, y) = ((p * gg - q * eg) / den, (q * ee - p * eg) / den);
        js_max(0.0, x * x * ee + 2.0 * x * y * eg + y * y * gg).sqrt() * size[k]
    };
    let px = [one(0), one(1)];
    px.iter().all(|x| x.is_finite()).then(|| (px, den.sqrt() / 2.0))
}

/// The value up to which `share` of the weight goes, of `[value, weight]`; 0 for none.
fn at_share(l: &mut [Vec2], share: f64) -> f64 {
    l.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (all, mut sum) = (l.iter().map(|x| x[1]).sum::<f64>(), 0.0);
    let hit = l.iter().find(|x| {
        sum += x[1];
        sum >= all * share * (1.0 - 1e-12)
    });
    hit.map_or(0.0, |x| x[0])
}

/// What is added up for one strip or piece, over the faces that count.
#[derive(Default)]
struct Sum {
    faces: usize,
    parts: HashSet<PartId>,
    doors: HashSet<PartId>,
    area: f64,
    flat: f64,
    kinds: Vec<KindArea>,
    rooms: Vec<RoomArea>,
    /// Areas: of all triangles, of those at the sheet's own scale, and of those even at another.
    laid: [f64; 3],
    /// `[value, area]`: how far a face reaches across, and px a foot along and across.
    across: Vec<Vec2>,
    px: [Vec<Vec2>; 2],
}

impl Sum {
    /// The triangles of face `f`. `own`: px a foot along and across this strip at its own size, where that is known.
    fn lay(&mut self, f: &Shown, size: Vec2, own: [f64; 2], known: bool) {
        let (mut high, mut area) = (0.0, 0.0);
        let mut rows = [f64::INFINITY, f64::NEG_INFINITY];
        for (n, uvs) in f.stored.iter().zip(&f.uvs) {
            for (at, uv) in f.mesh.shape.pos.view().tris_of(f.mesh.tris(*n)).zip(uvs.as_chunks::<3>().0) {
                uv.iter().for_each(|p| rows = [js_min(rows[0], p[1] * size[1]), js_max(rows[1], p[1] * size[1])]);
                let Some((px, a)) = sizes(at, uv, size) else { continue };
                (high, area) = (high + px[1] * a, area + a);
                (0..2).for_each(|k| self.px[k].push([px[k], a]));
                let [x, y] = [px[0] / own[0], px[1] / own[1]];
                let same = |r: f64| (r - 1.0).abs() <= SAME_SIZE;
                self.laid[0] += a;
                if x > 0.0 && same(y / x) {
                    self.laid[if known && same(x) && same(y) { 1 } else { 2 }] += a;
                }
            }
        }
        let reach = (rows[1] - rows[0]) * area / high;
        if high > 0.0 && reach.is_finite() {
            self.across.push([reach, area]);
        }
    }

    fn given(mut self, id: Text, name: Text, kind: TrimKind, rect: [f64; 4]) -> PlaceUse {
        self.kinds.sort_by(|a, b| b.area.total_cmp(&a.area));
        self.rooms.sort_by(|a, b| b.area.total_cmp(&a.area));
        let [all, true_size, even] = self.laid;
        let share = |x: f64| if all > 0.0 { x / all } else { 0.0 };
        PlaceUse {
            id,
            name,
            kind,
            rect: rect.map(|x| x as u16),
            faces: self.faces,
            parts: self.parts.len(),
            doors: self.doors.len(),
            area: self.area,
            kinds: self.kinds,
            rooms: self.rooms,
            laid: Laid { true_size: share(true_size), even: share(even), stretched: share(js_max(0.0, all - true_size - even)) },
            across: [0.1, 0.5, 0.9].map(|s| at_share(&mut self.across, s)),
            flat: if self.area > 0.0 { self.flat / self.area } else { 0.0 },
            scale: self.px.each_mut().map(|l| at_share(l, 0.5)),
        }
    }
}

/// The runs of rows that none of these faces shows, repeats counted in. A strip that Drydock draws has an edge round it that no face shows,
/// and which isn't free for another.
fn unused_rows(all: &[Shown], trims: &Trims) -> Vec<[usize; 2]> {
    let h = trims.size[1] as usize;
    let mut shown = vec![false; h];
    let mut mark = |from: f64, to: f64| {
        if !(from.is_finite() && to.is_finite()) {
            return;
        }
        // What an f32 is off by is no row.
        let (from, to) = ((from + 1e-3).floor() as i64, (to - 1e-3).ceil() as i64);
        (from..to.min(from.saturating_add(h as i64))).for_each(|y| shown[y.rem_euclid(h as i64) as usize] = true);
    };
    for f in all {
        let [lo, hi] = f.all_uvs().fold([f64::INFINITY, f64::NEG_INFINITY], |r, p| [js_min(r[0], (1.0 - p[1]) * trims.size[1]), js_max(r[1], (1.0 - p[1]) * trims.size[1])]);
        mark(lo, hi);
    }
    if trims.drawn.is_some() {
        for s in &trims.all {
            let [_, y, _, high] = s.rect;
            mark(js_max(0.0, y - EDGE), y);
            mark(y + high, js_min(h as f64, y + high + EDGE));
        }
    }
    let least = LEAST_UNUSED.max((UNUSED * h as f64).round() as usize);
    let mut out = vec![];
    let mut y = 0;
    for run in shown.chunk_by(|a, b| a == b) {
        if !run[0] && run.len() >= least {
            out.push([y, run.len()]);
        }
        y += run.len();
    }
    out
}

// ------------------------------------------------------------------ the question

/// The states of a part that the view shows, as the designer draws it; a part without states has the one, None. Empty for one it doesn't draw.
fn seen_states(d: &Arc<Design>, part: PartId) -> Result<Vec<Option<StateId>>, SohError> {
    Ok(drawn_meshes(d, part)?.into_iter().map(|x| x.0).collect())
}

/// trimUse(d, c, texture): refuses a texture that isn't in the list.
pub fn trim_use(d: &Arc<Design>, c: &Arc<Companion>, texture: &Text) -> Result<TrimUse, SohError> {
    let entry = surface_of(d, c)?;
    let Some(t) = entry.textures.iter().find(|t| t.id == *texture) else { return Err(SohError::new(format!("there is no texture {texture}."))) };
    let slots = &d.head.header.slots;
    let place = t.place.filter(|_| !place_is_stale(t, slots));
    let slot_size = place.map(|p| shown_size(slots.get(usize::from(p.slot)), p.slot as u8));
    let mut all = vec![];
    if let (Some(p), Some([w, h])) = (place, slot_size) {
        let mut faces = on_ships(d, p.slot, &faces_by_slot(d, WHAT)?[usize::from(p.slot)]);
        if let Some(r) = p.rect {
            faces.retain(|x| in_rect(x, &r.map(f64::from), w, h));
        }
        all = shown_of(&faces);
    }
    where_the_ship_has_them(d, &mut all);

    let edges = outlines(&all);
    let met = meetings(&all, &edges);
    // Without a slot there are no faces, and so no islands. A new display has its layers' size already.
    let picture = slot_size.or_else(|| Some(stack_of(&entry, t)?.size.map(f64::from))).unwrap_or([1.0; 2]);
    let islands = islands_by(all.len(), &edges, &met, picture);
    let strips = strips_of(d, &entry, t, |slot, size| guess_kept(d, slot, size, all.iter().map(|f| f.part), || guess(&all, &islands, size)));
    let size = strips.trims.as_ref().map_or(picture, |s| s.size);

    // The strips by row, then the pieces, and where each went.
    let trims = strips.trims.as_ref().map_or(&[][..], |s| &s.all);
    let mut order: Vec<usize> = (0..trims.len()).collect();
    order.sort_by_key(|i| (trims[*i].kind == TrimKind::Piece, trims[*i].rect[1] as u32, trims[*i].rect[0] as u32));
    let mut place_of = vec![0; trims.len()];
    order.iter().enumerate().for_each(|(k, i)| place_of[*i] = k);

    let ids: HashSet<PartId> = all.iter().map(|f| f.part).collect();
    let part = |id: PartId| d.parts.held(id);
    let is_door = |id: PartId| part(id).is_some_and(|p| p.ty == DOOR);
    let names = rooms_of(d, c, &ids.iter().copied().filter(|id| !is_door(*id)).collect())?;
    let furniture: HashSet<PartId> = ids.iter().copied().filter(|id| part(*id).is_some_and(|p| is_furniture(p))).collect();
    let seen: HashMap<PartId, Vec<Option<StateId>>> = ids.iter().map(|id| Ok((*id, seen_states(d, *id)?))).collect::<Result<_, SohError>>()?;
    let areas: Vec<f64> = all.iter().map(|f| f.stored.iter().map(|n| face_geom((&f.mesh, *n)).area).sum()).collect();
    let counted: Vec<bool> = all.iter().map(|f| part(f.part).is_some_and(|p| counts(p, f.state))).collect();
    let shown: Vec<bool> = all.iter().map(|f| seen[&f.part].contains(&f.state)).collect();
    let ways: Vec<Option<Vec3>> = all.iter().map(direction).collect();

    // The rooms, that with most of the texture first.
    let mut by_room: HashMap<&Text, f64> = HashMap::new();
    for (i, f) in all.iter().enumerate().filter(|x| counted[x.0]) {
        if let Some(name) = names.get(&f.part) {
            *by_room.entry(name).or_default() += areas[i];
        }
    }
    let mut rooms: Vec<(&Text, f64)> = by_room.into_iter().filter(|x| x.1 > 0.0).collect();
    rooms.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
    let room_at: HashMap<&Text, usize> = rooms.iter().enumerate().map(|(i, x)| (x.0, i)).collect();

    let mut sums: Vec<Sum> = trims.iter().map(|_| Sum::default()).collect();
    let mut face_rows = Vec::with_capacity(all.len() * 4);
    let mut stored_rows = vec![];
    for (i, f) in all.iter().enumerate() {
        let on = strips.trims.as_ref().and_then(|s| s.on(f.all_uvs())).filter(On::counts).map(|on| (&trims[on.at], place_of[on.at]));
        let room = names.get(&f.part).and_then(|n| room_at.get(n)).copied();
        let number = |x: Option<usize>| x.map_or(-1, |x| x as i32);
        face_rows.extend([number(on.map(|x| x.1)), islands[i] as i32, number(room), i32::from(shown[i])]);
        stored_rows.extend(f.stored.iter().flat_map(|n| [i32::from(f.part.0), f.state.map_or(-1, |s| i32::from(s.0)), *n as i32, i as i32]));
        let Some((strip, at)) = on.filter(|_| counted[i]) else { continue };
        let s = &mut sums[at];
        s.faces += 1;
        s.area += areas[i];
        s.flat += if ways[i].is_some_and(|w| w[2].abs() >= LEVEL) { areas[i] } else { 0.0 };
        s.parts.insert(f.part);
        let kind = if is_door(f.part) {
            s.doors.insert(f.part);
            FaceKind::Doors
        } else if furniture.contains(&f.part) {
            FaceKind::Furniture
        } else {
            kind_of(d, f, ways[i])?
        };
        match s.kinds.iter_mut().find(|k| k.kind == kind) {
            Some(k) => k.area += areas[i],
            None => s.kinds.push(KindArea { kind, area: areas[i] }),
        }
        if let Some(room) = room {
            match s.rooms.iter_mut().find(|r| r.room == room) {
                Some(r) => r.area += areas[i],
                None => s.rooms.push(RoomArea { room, area: areas[i] }),
            }
        }
        // Its own size: a drawn strip with a pattern may have another along than across. Where the scale isn't known, both are the same.
        s.lay(f, size, [size[0] / strip.repeat, strip.rect[3] / strip.height], strips.trims.as_ref().is_some_and(|s| s.px_per_ft.is_some()));
    }

    let lines = lines_of(&edges, &met, &shown, &ways, picture);
    let counting = || all.iter().zip(&counted).filter(|x| *x.1).map(|x| x.0);
    Ok(TrimUse {
        from: strips.from,
        sheet: strips.sheet,
        drawn: strips.trims.as_ref().is_some_and(|s| s.drawn.is_some()),
        size: size.map(|x| x as u16),
        px_per_ft: strips.trims.as_ref().and_then(|s| s.px_per_ft),
        faces: counting().count(),
        parts: counting().map(|f| f.part).collect::<HashSet<_>>().len(),
        area: areas.iter().zip(&counted).filter(|x| *x.1).map(|x| x.0).sum(),
        places: order.iter().zip(sums).map(|(i, s)| s.given(trims[*i].id.clone(), trims[*i].name.clone(), trims[*i].kind, trims[*i].rect)).collect(),
        rooms: rooms.into_iter().map(|x| x.0.clone()).collect(),
        unused: strips.trims.as_ref().filter(|_| strips.sheet).map_or(vec![], |s| unused_rows(&all, s)),
        problem: strips.problem,
        face_rows: face_rows.into(),
        stored_rows: stored_rows.into(),
        edge_at: lines.at.into(),
        edge_uv: lines.uv.into(),
        edge_of: lines.of.into(),
    })
}

/// A lift's faces stand in the file where its stops are counted from: these are put where the ship has them.
fn where_the_ship_has_them(d: &Design, all: &mut [Shown]) {
    let mut moved: HashMap<(PartId, Option<StateId>), Arc<Mesh>> = HashMap::new();
    for f in all {
        if let Some(p) = d.parts.held(f.part).filter(|p| p.ty == LIFT) {
            f.mesh = moved.entry((f.part, f.state)).or_insert_with(|| in_ship(p, &f.mesh)).clone();
        }
    }
}

/// `TrimUse::edge_at`, `edge_uv` and `edge_of`.
struct Lines {
    at: Vec<f32>,
    uv: Vec<f32>,
    of: Vec<i32>,
}

/// The edges of the faces the view shows. `met`: the edges that lie on one another (face_islands.rs).
fn lines_of(edges: &[Edge], met: &Meetings, shown: &[bool], ways: &[Option<Vec3>], size: Vec2) -> Lines {
    let flat = |a: usize, b: usize| ways[a].zip(ways[b]).is_some_and(|(a, b)| dot(&a, &b) >= ONE_PLANE);
    let mut out = Lines { at: vec![], uv: vec![], of: vec![] };
    for (i, e) in edges.iter().enumerate().filter(|x| shown[x.1.face]) {
        let across = met.others(i).map(|j| &edges[j]).filter(|o| o.face != e.face && shown[o.face] && flat(e.face, o.face)).map(|o| (o.face, e.runs_on(o, size)));
        // Of several, one on which the picture runs on, and of equal ones the first.
        let beside = across.min_by_key(|x| (!x.1, x.0));
        out.at.extend(e.at.as_flattened().iter().map(|x| *x as f32));
        out.uv.extend(e.uv.as_flattened().iter().map(|x| *x as f32));
        out.of.extend([e.face as i32, beside.map_or(-1, |b| b.0 as i32), i32::from(beside.is_some_and(|b| b.1))]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::testing::{door, quads, ship, wall, with_pieces, with_strips, Quad};
    use super::*;
    use crate::companion::{PaintStack, TextureSource};
    use crate::format::build::box_faces;
    use crate::format::part_types::MESH;
    use crate::model::testing::plain;

    fn near2(x: f64) -> f64 {
        (x * 100.0).round() / 100.0
    }

    fn shares(u: &TrimUse) -> Vec<[f64; 3]> {
        u.places.iter().map(|p| [p.laid.true_size, p.laid.even, p.laid.stretched].map(near2)).collect()
    }

    fn kinds(p: &PlaceUse) -> Vec<(FaceKind, f64)> {
        p.kinds.iter().map(|k| (k.kind, near2(k.area))).collect()
    }

    /// The faces of `face_rows`: place, island, room and whether the view shows it.
    fn faces(u: &TrimUse) -> &[[i32; 4]] {
        u.face_rows.as_chunks::<4>().0
    }

    fn walked(id: u16, group: &str, lo: Vec3, hi: Vec3) -> Arc<Part> {
        let mut p = plain(id, ROOM_VOID, 0x11, PartBody::List { mesh: box_faces(&lo, &hi), suffix: [0, 0].into() });
        p.header.group = Some(group.encode_utf16().collect());
        Arc::new(p)
    }

    const SHEET: Vec2 = [64.0, 256.0];

    /// 64 x 256 px at 16 px a foot, with strips of 4, 2, 1 and 9 ft: a wall of 10 x 4 ft at true size on the first (160 px along, 64 up),
    /// one of 8 x 4 ft even at 8 px a foot on the second (64 along, 32 up), and one of 6 x 2 ft on the third at 16 along (96 px) and 8 up
    /// (16 px). So 40, 32 and 12 square feet, and no face on the rows from 112 on.
    #[test]
    fn a_sheet_of_four_strips_is_measured() {
        let one = |id, at, w, h, columns, rows| quads(id, MESH, "", &[wall(at, w, h, SHEET, columns, rows)]);
        let parts = vec![one(1, [0.0; 3], 10.0, 4.0, [0.0, 160.0], [0.0, 64.0]), one(2, [20.0, 0.0, 0.0], 8.0, 4.0, [0.0, 64.0], [64.0, 96.0]), one(3, [40.0, 0.0, 0.0], 6.0, 2.0, [0.0, 96.0], [96.0, 112.0])];
        let (d, _, t) = ship(parts, SHEET);
        let c = with_strips(&d, [64, 256], Some(16.0), &[[0, 64], [64, 96], [96, 112], [112, 256]], &[]);
        let u = trim_use(&d, &c, &t).unwrap();
        assert_eq!(u.places.iter().map(|p| near2(p.area)).collect::<Vec<_>>(), [40.0, 32.0, 12.0, 0.0]);
        assert_eq!(shares(&u), [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, 0.0]]);
        assert_eq!(u.places.iter().map(|p| p.across.map(near2)).collect::<Vec<_>>(), [[4.0; 3], [4.0; 3], [2.0; 3], [0.0; 3]]);
        assert_eq!(u.places[2].scale.map(near2), [16.0, 8.0]);
        assert_eq!((u.sheet, u.unused.clone(), near2(u.area)), (true, vec![[112, 144]], 84.0));
        assert_eq!((u.from, u.drawn, u.size, u.px_per_ft, u.faces, u.parts), (UseFrom::Notes, false, [64, 256], Some(16.0), 3, 3));
        assert_eq!(kinds(&u.places[0]), [(FaceKind::Walls, 40.0)]);
        assert_eq!(faces(&u).iter().map(|f| [f[0], f[3]]).collect::<Vec<_>>(), [[0, 1], [1, 1], [2, 1]]);
        assert_eq!(u.stored_rows.as_chunks::<4>().0, [[1, -1, 0, 0], [2, -1, 0, 1], [3, -1, 0, 2]]);
    }

    /// A door of 11 states that stands open, one panel of 3 x 7 ft in each: 21 square feet, not 231. The view shows the open one.
    #[test]
    fn a_door_counts_once_as_it_stands_closed() {
        let states: Vec<u8> = (0..=10).collect();
        let (d, _, t) = ship(vec![door(1, "", 10, &states, &[wall([0.0; 3], 3.0, 7.0, SHEET, [0.0, 48.0], [0.0, 112.0])])], SHEET);
        let u = trim_use(&d, &with_strips(&d, [64, 256], None, &[[0, 112]], &[]), &t).unwrap();
        let p = &u.places[0];
        assert_eq!((u.faces, u.parts, near2(u.area)), (1, 1, 21.0));
        assert_eq!((p.faces, p.doors, near2(p.area), kinds(p), p.rooms.len()), (1, 1, 21.0, vec![(FaceKind::Doors, 21.0)], 0));
        assert_eq!(faces(&u).len(), 11);
        assert_eq!(faces(&u).iter().map(|f| f[3]).sum::<i32>(), 1);
        let shown = u.stored_rows.as_chunks::<4>().0.iter().find(|r| faces(&u)[r[3] as usize][3] == 1).unwrap();
        assert_eq!((shown[1], u.edge_of.len()), (10, 4 * 3));
        // One that stores no closed state counts as it stands.
        let (d, _, t) = ship(vec![door(1, "", 10, &[5, 10], &[wall([0.0; 3], 3.0, 7.0, SHEET, [0.0, 48.0], [0.0, 112.0])])], SHEET);
        assert_eq!(near2(trim_use(&d, &Arc::default(), &t).unwrap().area), 21.0);
        assert_eq!(counted_state(d.parts.held(PartId(1)).unwrap()), Some(StateId(10)));
    }

    const SCREENS: Vec2 = [256.0, 256.0];

    /// A wall over the whole width of the picture and past it, on these rows.
    fn along(id: u16, rows: Vec2) -> Arc<Part> {
        quads(id, MESH, "", &[wall([f64::from(id) * 40.0, 0.0, 0.0], 30.0, 4.0, SCREENS, [0.0, 300.0], rows)])
    }

    /// A display of 5 x 4 ft on columns 20 to 100 of these rows.
    fn display(id: u16, rows: Vec2) -> Arc<Part> {
        quads(id, MESH, "", &[wall([f64::from(id) * 40.0, 0.0, 0.0], 5.0, 4.0, SCREENS, [20.0, 100.0], rows)])
    }

    #[test]
    fn a_guess_with_three_strips_and_a_display_laid_twice() {
        let parts = vec![along(1, [0.0, 40.0]), along(2, [50.0, 90.0]), along(3, [100.0, 140.0]), display(4, [160.0, 220.0]), display(5, [160.0, 220.0])];
        let (d, c, t) = ship(parts, SCREENS);
        let u = trim_use(&d, &c, &t).unwrap();
        assert_eq!((u.from, u.sheet), (UseFrom::Faces, true));
        use TrimKind::{Piece, Strip};
        assert_eq!(u.places.iter().map(|p| (p.kind, p.rect)).collect::<Vec<_>>(), [(Strip, [0, 0, 256, 40]), (Strip, [0, 50, 256, 40]), (Strip, [0, 100, 256, 40]), (Piece, [20, 160, 80, 60])]);
        let f = faces(&u);
        assert_eq!((u.places[3].faces, f[3][0], f[4][0]), (2, 3, 3));
        assert_ne!(f[3][1], f[4][1]);
    }

    #[test]
    fn fewer_than_three_found_strips_are_a_picture() {
        let (d, c, t) = ship(vec![along(1, [0.0, 40.0]), along(2, [50.0, 90.0]), display(3, [160.0, 220.0])], SCREENS);
        let u = trim_use(&d, &c, &t).unwrap();
        assert!(!u.sheet && u.places.is_empty() && u.unused.is_empty() && u.faces == 3);
        assert!(faces(&u).iter().all(|f| f[0] == -1));
        let (d, c, t) = ship(vec![display(1, [10.0, 70.0]), display(2, [100.0, 160.0])], SCREENS);
        let u = trim_use(&d, &c, &t).unwrap();
        assert_eq!((u.sheet, u.places.iter().map(|p| p.kind).collect::<Vec<_>>()), (false, vec![TrimKind::Piece; 2]));
    }

    /// Each face is 10 x 10 ft on a strip of its own, 32 rows high. What a face leans is told from upright: 0 a wall, 90 straight up.
    #[test]
    fn faces_are_told_apart_by_the_way_they_point() {
        let leaning = |id: u16, degrees: f64| {
            let (n, x) = (f64::from(id - 1) * 32.0, f64::from(id) * 40.0);
            let (s, c) = degrees.to_radians().sin_cos();
            let (_, uv) = wall([0.0; 3], 1.0, 1.0, SHEET, [0.0, 32.0], [n, n + 32.0]);
            // Along x, and up the face: their cross product points `degrees` over -y.
            let up = [0.0, 10.0 * s, 10.0 * c];
            let at = [[x, 0.0, 20.0], [x + 10.0, 0.0, 20.0], [x + 10.0, up[1], 20.0 + up[2]], [x, up[1], 20.0 + up[2]]];
            quads(id, MESH, "", &[(at, uv)])
        };
        // A box of 2 x 2 x 3 ft, by its front and its top.
        let (front, (_, uv)) = (wall([300.0, 0.0, 0.0], 2.0, 3.0, SHEET, [0.0, 20.0], [192.0, 224.0]), wall([0.0; 3], 1.0, 1.0, SHEET, [20.0, 40.0], [192.0, 224.0]));
        let top: Quad = ([[300.0, 0.0, 3.0], [302.0, 0.0, 3.0], [302.0, 2.0, 3.0], [300.0, 2.0, 3.0]], uv);
        // Straight down is -90, so -50 is a ceiling tilted 40 degrees. The sixth lies on the bottom of the walked space.
        let parts = vec![
            leaning(1, -50.0), leaning(2, 25.0), leaning(3, 37.0), leaning(4, -37.0), leaning(5, 90.0), leaning(6, 90.0), quads(7, MESH, "", &[front, top]),
            walked(9, "", [239.0, -1.0, 20.0], [251.0, 11.0, 30.0]),
        ];
        let (d, _, t) = ship(parts, SHEET);
        let rows: Vec<[u16; 2]> = (0..8).map(|i| [i * 32, i * 32 + 32]).collect();
        let u = trim_use(&d, &with_strips(&d, [64, 256], None, &rows, &[]), &t).unwrap();
        use FaceKind::{Ceilings, Floors, Furniture, Slopes, Tops, Walls};
        let one = |k| vec![(k, 100.0)];
        assert_eq!(u.places.iter().map(kinds).collect::<Vec<_>>(), [one(Ceilings), one(Walls), one(Slopes), one(Slopes), one(Tops), one(Floors), vec![(Furniture, 10.0)], vec![]]);
        assert_eq!(u.places.iter().map(|p| near2(p.flat)).collect::<Vec<_>>(), [1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.4, 0.0]);
        // Nobody sees the walked space, whatever slot its faces name.
        assert_eq!((u.faces, near2(u.area)), (8, 610.0));
    }

    /// A table of 6 x 2.5 ft, by its top (15 square feet) and one end (2.5 x 2.4 ft, so 6), with the strip across the top's length. It is
    /// furniture as it is 2.4 ft high, and the 6 ft its faces reach are a width. A locker 5 ft high, over 1.5 m, is no furniture.
    #[test]
    fn a_long_table_reaches_far_and_lies_flat() {
        let (_, uv) = wall([0.0; 3], 1.0, 1.0, SHEET, [0.0, 40.0], [0.0, 64.0]);
        // Its first edge, along the strip, is the short one.
        let top: Quad = ([[6.0, 0.0, 2.4], [6.0, 2.5, 2.4], [0.0, 2.5, 2.4], [0.0, 0.0, 2.4]], uv);
        let end = |x: f64, high: f64, rows| ([[x, 2.5, 0.0], [x, 0.0, 0.0], [x, 0.0, high], [x, 2.5, high]], wall([0.0; 3], 1.0, 1.0, SHEET, [0.0, 40.0], rows).1);
        let locker = [end(20.0, 5.0, [64.0, 128.0]), wall([20.0, 0.0, 0.0], 2.0, 5.0, SHEET, [0.0, 40.0], [64.0, 128.0])];
        let (d, _, t) = ship(vec![quads(1, MESH, "", &[top, end(0.0, 2.4, [0.0, 64.0])]), quads(2, MESH, "", &locker)], SHEET);
        let u = trim_use(&d, &with_strips(&d, [64, 256], None, &[[0, 64], [64, 128]], &[]), &t).unwrap();
        let p = &u.places[0];
        assert_eq!((kinds(p), near2(p.across[1]), near2(p.flat)), (vec![(FaceKind::Furniture, 21.0)], 6.0, near2(15.0 / 21.0)));
        assert_eq!((kinds(&u.places[1]), u.places[1].flat), (vec![(FaceKind::Walls, 22.5)], 0.0));
    }

    /// "Galley" is walked. A wall of that name stands outside it (40 square feet), an unnamed one inside (16), and one elsewhere (10).
    #[test]
    fn rooms_go_by_the_builders_names_first() {
        let on = |id, group, at, w, h| quads(id, MESH, group, &[wall(at, w, h, SHEET, [0.0, 64.0], [0.0, 64.0])]);
        let parts = vec![walked(1, "Galley", [0.0; 3], [10.0, 10.0, 8.0]), on(2, "Galley", [50.0, 0.0, 0.0], 10.0, 4.0), on(3, "", [2.0, 5.0, 2.0], 4.0, 4.0), on(4, "", [100.0, 0.0, 0.0], 5.0, 2.0)];
        let (d, _, t) = ship(parts, SHEET);
        let u = trim_use(&d, &with_strips(&d, [64, 256], None, &[[0, 64]], &[]), &t).unwrap();
        assert_eq!(u.rooms, ["Galley", part_type_name(MESH)]);
        assert_eq!(u.places[0].rooms.iter().map(|r| (r.room, near2(r.area))).collect::<Vec<_>>(), [(0, 56.0), (1, 10.0)]);
        assert_eq!(faces(&u).iter().map(|f| f[2]).collect::<Vec<_>>(), [0, 0, 1]);
    }

    /// Two textures side by side on one picture of 128 x 64 px, a wall of 10 x 4 ft on the left one and one of 5 x 2 on the right.
    #[test]
    fn a_texture_on_a_shared_sheet_counts_its_own_faces() {
        let size = [128.0, 64.0];
        let parts = vec![quads(1, MESH, "", &[wall([0.0; 3], 10.0, 4.0, size, [0.0, 64.0], [0.0, 64.0])]), quads(2, MESH, "", &[wall([20.0, 0.0, 0.0], 5.0, 2.0, size, [66.0, 126.0], [2.0, 62.0])])];
        let (d, _, _) = ship(parts, size);
        let c = with_pieces(&d, &[[0, 0, 64, 64], [64, 0, 64, 64]]);
        let of = |id: &str| trim_use(&d, &c, &id.into()).unwrap();
        for (id, part, area) in [("tex-1", 1, 40.0), ("tex-2", 2, 10.0)] {
            let u = of(id);
            assert_eq!((near2(u.area), u.faces, u.stored_rows[0], u.sheet, u.places.len(), u.size), (area, 1, part, false, 0, [128, 64]), "{id}");
            assert!(u.problem.is_some_and(|p| p.ends_with("strips need a slot of their own.")));
        }
    }

    #[test]
    fn a_sheet_no_face_shows_has_no_figures() {
        let (d, _, t) = ship(vec![], SHEET);
        let u = trim_use(&d, &with_strips(&d, [64, 256], Some(16.0), &[[0, 64], [64, 256]], &[[8, 8, 16, 16]]), &t).unwrap();
        assert_eq!(u.places.len(), 3);
        for p in &u.places {
            let all = [p.area, p.laid.true_size, p.laid.even, p.laid.stretched, p.across[0], p.across[1], p.across[2], p.flat, p.scale[0], p.scale[1]];
            assert_eq!((all, p.faces, p.parts, p.doors, p.kinds.len(), p.rooms.len()), ([0.0; 10], 0, 0, 0, 0, 0));
        }
        assert_eq!((u.sheet, u.area, u.faces, u.unused, u.face_rows.len(), u.edge_at.len()), (true, 0.0, 0, vec![[0, 256]], 0, 0));
    }

    /// The two walls of face_islands.rs: 8 edges, of which the one they share is there from both sides.
    #[test]
    fn edges_know_their_neighbor_and_where_the_picture_runs_on() {
        let size = [64.0, 64.0];
        let one = |id, x: f64, columns| quads(id, MESH, "", &[wall([x, 0.0, 0.0], 4.0, 4.0, size, columns, [0.0, 64.0])]);
        let (d, c, t) = ship(vec![one(1, 0.0, [0.0, 64.0]), one(2, 4.0, [64.0, 128.0])], size);
        let u = trim_use(&d, &c, &t).unwrap();
        let of = u.edge_of.as_chunks::<3>().0;
        assert_eq!((of.len(), u.edge_at.len(), u.edge_uv.len()), (8, 8 * 6, 8 * 4));
        assert_eq!(of.iter().filter(|e| e[1] >= 0).collect::<Vec<_>>(), [&[0, 1, 1], &[1, 0, 1]]);
        assert!(of.iter().all(|e| (e[1] >= 0) == (e[2] == 1)));
        // At x = 4, and at u = 1.
        for (i, _) in of.iter().enumerate().filter(|x| x.1[1] >= 0) {
            assert_eq!([u.edge_at[i * 6], u.edge_at[i * 6 + 3], u.edge_uv[i * 4], u.edge_uv[i * 4 + 2]], [4.0, 4.0, 1.0, 1.0]);
        }
        // Where the picture starts anew they are still in one plane.
        let (d, c, t) = ship(vec![one(1, 0.0, [0.0, 64.0]), one(2, 4.0, [0.0, 64.0])], size);
        let u = trim_use(&d, &c, &t).unwrap();
        assert_eq!(u.edge_of.as_chunks::<3>().0.iter().filter(|e| e[1] >= 0).collect::<Vec<_>>(), [&[0, 1, 0], &[1, 0, 0]]);
    }

    /// A new display is on no slot until a face shows it.
    #[test]
    fn a_texture_on_no_slot_is_as_large_as_its_layers() {
        let (d, c, _) = ship(vec![], SHEET);
        let list = surface_of(&d, &c).unwrap();
        let on_none = |id: &str, source| SurfaceTexture { id: id.into(), source, place: None, ..list.textures[0].clone() };
        let textures = vec![on_none("tex-1", TextureSource::Stack("stack-1".into())), on_none("tex-2", TextureSource::Stack("stack-9".into()))];
        let stack = PaintStack { size: [320, 200], layers: vec![], committed: None, planned_bytes: None, as_read: None, extra: None };
        let stacks = Some(Arc::new([(Text::from("stack-1"), Arc::new(stack))].into_iter().collect()));
        let c = Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { textures: Arc::new(textures), stacks, ..(*list).clone() })), ..Companion::default() });
        let size = |id: &str| trim_use(&d, &c, &id.into()).unwrap().size;
        assert_eq!([size("tex-1"), size("tex-2")], [[320, 200], [1, 1]]);
    }

    #[test]
    fn a_texture_that_isnt_in_the_list_is_refused() {
        let (d, c, _) = ship(vec![], SHEET);
        assert_eq!(trim_use(&d, &c, &"tex-99".into()).err().map(|e| e.message), Some("there is no texture tex-99.".to_owned()));
    }

    /// A real ship's interior sheet: what its 22 strips cover in square meters, measured apart from the core. Reported by hand:
    /// `-- --ignored --nocapture`. Strips 12 and 17 were first measured without some faces that lie on them: those of five parts that reach
    /// 7 rows over the edge of strip 12, so 82% of them is on it, and the narrow ones in the middle of strip 17.
    #[test]
    #[ignore = "needs DRYDOCK_SAMPLES"]
    fn a_real_ships_strips_cover_what_was_measured() {
        const M2: [f64; 22] = [130.64, 144.94, 15.82, 11.42, 126.98, 42.82, 9.94, 8.31, 73.15, 41.96, 37.03, 83.32, 19.11, 10.49, 6.88, 7.61, 0.71, 0.08, 1.65, 8.78, 3.48, 6.81];
        let folder = std::env::var("DRYDOCK_SAMPLES").expect("DRYDOCK_SAMPLES names the folder of sample ships; without it nothing was compared");
        let data = std::fs::read(std::path::Path::new(&folder).join("Normandy.SoH")).unwrap();
        let d = crate::format::design::decode_design(&crate::format::container::unpack_file(&data).unwrap().0).unwrap();
        let c = Arc::new(Companion::default());
        let t = surface_of(&d, &c).unwrap().textures.iter().find(|t| t.place.is_some_and(|p| p.slot == 2)).unwrap().id.clone();
        let from = std::time::Instant::now();
        let u = trim_use(&d, &c, &t).unwrap();
        let took = from.elapsed();
        println!("{} faces, {} parts, {took:?}; rooms: {}", u.faces, u.parts, u.rooms.iter().map(ToString::to_string).collect::<Vec<_>>().join(", "));
        for (p, want) in u.places.iter().zip(M2) {
            println!("{:>8.2} m2, wanted {want:>7.2}; {:?} laid {:?} across {:?}", p.area / FEET_PER_METER.powi(2), kinds(p), p.laid, p.across.map(|x| near2(x / FEET_PER_METER)));
        }
        assert_eq!(u.places.len(), 22);
        let of = |(i, (p, want)): (usize, (&PlaceUse, f64))| (i + 1, near2(p.area / FEET_PER_METER.powi(2)), want);
        let off: Vec<_> = u.places.iter().zip(M2).enumerate().map(of).filter(|(_, is, want)| (is - want).abs() > js_max(0.01, want * 0.001) + 1e-9).collect();
        assert!(off.is_empty(), "strip, its area and the one wanted: {off:?}");
        // One table, 0.74 m high and 1.83 m long, whose top the strip lies across.
        let table = &u.places[18];
        assert!(table.kinds.len() == 1 && table.kinds[0].kind == FaceKind::Furniture && near2(table.across[1] / FEET_PER_METER) == 1.72 && table.flat > 0.85, "{table:?}");
        assert!(cfg!(debug_assertions) || took.as_millis() < 500, "{took:?}");
    }
}
