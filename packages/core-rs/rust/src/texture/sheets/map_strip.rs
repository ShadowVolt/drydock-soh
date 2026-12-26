// SPDX-License-Identifier: MIT
//! Faces put on a strip of a trim sheet: laid along it as a band that runs on from part to part (mapToStrip), or as the UV islands they
//! are, moved onto it (snapToStrip).

use super::bands::{selections, TrimKind, Trim, Trims};
use super::best::runs_of;
use super::steps::Steps;
use super::trim::{short, written};
use crate::build::hull::faces::{faces_of, whole_faces};
use crate::build::hull::knife::{KnifeCut, KnifeLine, KnifeView};
use crate::build::hull::welded_view::welded_view;
use crate::companion::surface::surface_of;
use crate::companion::{Companion, SurfaceEntry, SurfaceTexture, Text, UvLayer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::ROOM;
use crate::format::parts::{PartId, StateId};
use crate::given::{plural, MeshFace};
use crate::js::jsnum::{js_max, js_min};
use crate::js::json::Map;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::args::{field, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::texture::charts::{degenerate, face_geom, pos_key, ChartFace};
use crate::texture::islands::{islands_of, IslandsOfO};
use crate::texture::pack_islands::{extent_of, option_flag};
use crate::texture::strip_uv::{across_of, carried, first_along, unfold, whole_edges_met, Meet, StripFace, Unfolded};
use crate::texture::surface_state::{image_aspect, meshes_of, option_sources, slot_of_face, with_entry, FaceAt, SurfaceSources, WriteFacesChange};
use crate::texture::textures::{ApplySource, ApplyTexture, ApplyTextureOptions, ApplyTextureOptionsProjection};
use crate::texture::tjoin::t_joins;
use crate::texture::uv::{given_selection, resolve_selection, MeshSelection, UvSelection, UvSelectionInclude};
use crate::texture::uv_edits::{picked_corners, pinned_faces_of, pinned_note, seams_of, uvs_on, UvTarget};
use crate::vec3::{cross, dot, length_hypot, mid, scale, sub, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub fn register(makers: &mut Makers) {
    makers.own("mapToStrip", |a, _| {
        let faces = given_selection(a.value(0)?);
        let (texture, strip) = (a.typed(1, "texture")?, a.typed(2, "strip")?);
        let opts = a.value(3)?.unwrap_or_else(|| Value::Obj(Map::new()));
        let sources = if let Value::Obj(m) = &opts { option_sources(m, "opts")? } else { None };
        Ok(Arc::new(MapToStrip { faces, texture, strip, opts: MapStripOptions::from_value(&opts, "opts")?, sources }))
    });
    makers.own("snapToStrip", |a, _| {
        let target = UvTarget::read(a.value(0)?.as_ref(), SNAP)?;
        Ok(Arc::new(SnapToStrip { target, texture: a.typed(1, "texture")?, strip: a.typed(2, "strip")? }))
    });
}

const MAP: &str = "can't map to the strip";
const SNAP: &str = "can't snap to the strip";

/// `why` without its full stop.
fn refuse(what: &str, why: impl std::fmt::Display) -> SohError {
    SohError::new(format!("{what}: {why}. Nothing was changed."))
}

// ------------------------------------------------------------------ the strip

/// A strip or a piece of a trim sheet.
#[derive(Clone, Copy)]
pub(super) struct Target<'a> {
    pub sheet: &'a Trims,
    pub at: usize,
}

impl<'a> Target<'a> {
    fn find(sheet: &'a Trims, strip: &Text, what: &str) -> Result<Target<'a>, SohError> {
        if let Some(why) = sheet.trouble() {
            return Err(refuse(what, why));
        }
        let Some(at) = sheet.find(strip) else {
            let all: Vec<String> = sheet.all.iter().map(|s| format!("{} ({})", s.name, s.id)).collect();
            return Err(refuse(what, format_args!("{} has no strip {strip}. Its strips are {}", sheet.t.name, all.join(", "))));
        };
        Ok(Target { sheet, at })
    }

    pub fn strip(&self) -> &'a Trim {
        &self.sheet.all[self.at]
    }
}

/// Texture `texture` as a trim sheet that faces can be laid on.
pub(super) fn sheet_for(d: &Arc<Design>, c: &Arc<Companion>, texture: &Text, what: &str) -> Result<(Arc<SurfaceEntry>, Trims), SohError> {
    let entry = surface_of(d, c)?;
    let sheet = Trims::of(d, &entry, texture).map_err(|why| refuse(what, why))?;
    Ok((entry, sheet))
}

/// The faces with their new UVs, on the sheet's slot. A sheet on no slot yet gets one with them; with none free the refusal asks for
/// room, and the runner makes it.
pub(super) fn put(d: &Arc<Design>, c: &Arc<Companion>, was: &Arc<SurfaceEntry>, t: &SurfaceTexture, laid: Vec<WriteFacesChange>, said: Vec<String>, sources: Option<&SurfaceSources>) -> Result<Made<'static>, SohError> {
    let mut notes = vec![];
    let (mut design, mut entry) = (d.clone(), was.clone());
    if t.place.is_none() {
        let sel = selections(laid.iter().map(|x| ((x.at.part, x.at.state), vec![x.at.face]))).into_iter().map(|s| UvSelection { include: Some(UvSelectionInclude::All), ..s });
        let keep = ApplyTextureOptions { projection: Some(ApplyTextureOptionsProjection::Keep), sources: sources.cloned(), ..ApplyTextureOptions::default() };
        let on = ApplyTexture::new(sel.collect(), ApplySource::Id(t.id.clone()), keep)?.on(d, c)?;
        // That the faces kept their UVs is true only until they are laid, below.
        notes.extend(on.told.notes.into_iter().filter(|n| !n.contains(" kept ")));
        (design, entry) = (on.design, on.entry.unwrap_or(entry));
    }
    let place = entry.textures.iter().find(|x| x.id == t.id).and_then(|t| t.place);
    let slot = place.filter(|p| p.rect.is_none()).ok_or_else(|| SohError::new(format!("{} got no slot of its own, which strips need. Nothing was changed.", t.name)))?.slot as u8;
    let laid: Vec<WriteFacesChange> = laid.into_iter().map(|x| WriteFacesChange { slot: Some(slot), ..x }).collect();
    let (design, after) = written(&design, &entry, &laid)?;
    notes.extend(said);
    let made = Made::new(design, ChangeEvent::unknown().with_notes(notes));
    Ok(if Arc::ptr_eq(&after, was) { made } else { made.recording(move |c, _| Ok(with_entry(&c, &after))) })
}

/// The faces of a selection's mesh that may be laid: whole as the user sees them, without those whose island holds a pinned corner
/// (their number) and those of no area.
pub(super) fn free_faces(m: &MeshSelection, c: &Companion) -> Result<(Vec<u32>, usize), SohError> {
    let picked: Vec<u32> = whole_faces(&m.faces, &m.picked).into_iter().filter(|f| degenerate((&m.faces, *f), &face_geom((&m.faces, *f))).is_none()).collect();
    let held = pinned_faces_of(&MeshSelection { picked: picked.clone(), ..m.clone() }, UvLayer::Base, c)?;
    let free = by_number(&m.faces, &picked).into_iter().filter(|g| !g.iter().any(|f| held.has(f))).flatten().collect::<Vec<u32>>();
    let kept = picked.len() - free.len();
    Ok((free, kept))
}

/// `faces` by what the user sees as one, in the order of the first of each.
pub(super) fn by_number(m: &Arc<Mesh>, faces: &[u32]) -> Vec<Vec<u32>> {
    let seen = faces_of(welded_view(m));
    let mut by: JsMap<u32, Vec<u32>> = JsMap::new();
    faces.iter().for_each(|f| by.get_or_set(seen.of(*f).map_or(*f, |x| x.number), Vec::new).push(*f));
    by.into_entries().map(|e| e.1).collect()
}

pub(super) fn skipped_note(sel: &[MeshSelection]) -> Option<String> {
    let all: Vec<&String> = sel.iter().flat_map(|m| &m.skipped).map(|s| &s.why).collect();
    let why: JsSet<&String> = all.iter().copied().collect();
    let one = all.len() == 1;
    (!all.is_empty()).then(|| format!("{} left as {}: {}.", plural(all.len() as f64, "face", "faces"), if one { "it was" } else { "they were" }, why.iter().map(|w| w.as_str()).collect::<Vec<_>>().join("; ")))
}

// ------------------------------------------------------------------ mapToStrip

named! {
    /// How large a strip is laid.
    pub enum Lay {
        /// Over the whole height of the faces, and along as large as it is in feet.
        Fit = "fit",
        /// Over the whole height, and as much larger along: one size a band, so round things stay round.
        Proportions = "proportions",
        /// As large as it is, everywhere.
        True = "true",
        /// At the scale given, as another face lies (`placement_of`).
        Like = "like",
    }
}

/// How large a face shows its texture, and how high on the strip.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct StripScale {
    /// Px of the sheet to a foot, along the strip and across it.
    pub along: f64,
    pub across: f64,
    /// Px from the strip's bottom to the face's lower side.
    pub up: f64,
}
named! {
    /// Which part of a strip a lower face shows at true size.
    pub enum LayFrom { Bottom = "bottom", Middle = "middle", Top = "top" }
}

named! {
    /// How a strip laid in proportion goes over faces that aren't as high all along.
    pub enum Taper {
        /// Edge to edge while its size changes by no more than `MOST_CHANGE`, else straight.
        Auto = "auto",
        /// Straight along one side, at one size; the other side cuts it.
        Straight = "straight",
        /// Its lines run along both sides.
        Both = "both",
    }
}

#[derive(Clone, Copy)]
pub struct MapStripOptions {
    /// Turned half round, so its top is below. Never mirrored.
    pub flip: bool,
    /// It runs up where it would run along.
    pub turn: bool,
    pub along: Option<Vec3>,
    pub lay: Lay,
    pub from: LayFrom,
    /// At true size: cut faces that are taller than the strip into rows of its height. Without it they are refused.
    pub cut: bool,
    pub taper: Taper,
    /// With `Lay::Like`, and never without it.
    pub scale: Option<StripScale>,
}

impl Default for MapStripOptions {
    fn default() -> Self {
        MapStripOptions { flip: false, turn: false, along: None, lay: Lay::Fit, from: LayFrom::Bottom, cut: false, taper: Taper::Auto, scale: None }
    }
}

/// mapToStrip(faces, texture, strip, { flip?, turn?, along?, keepProportions? }): the faces laid along strip `strip` (its id) of the trim
/// sheet `texture`, as one step. Faces that meet, of whatever part, make a band the strip runs on along without a jump, round corners
/// too; it runs on from faces beside them that are on the strip already. Across, the strip covers each face from side to side, and faces
/// whose lines between are hidden as the one they are. Each state of a door, of landing gear, a lift or a turret is laid by itself.
/// Without `along`, it runs the band's long way with its top up; a wall panel by itself that is about as high as the strip takes it level. An island with a pinned corner stays as it is.
#[derive(Clone)]
pub struct MapToStrip {
    pub faces: Vec<UvSelection>,
    pub texture: Text,
    pub strip: Text,
    pub opts: MapStripOptions,
    /// PNGs by texture id, for a picture that is on no slot yet.
    pub sources: Option<SurfaceSources>,
}

/// The faces that are taller than a strip at true size.
#[derive(Clone)]
pub struct TooTall {
    pub strip_ft: f64,
    /// The tallest of them; 0 without any.
    pub tallest_ft: f64,
    pub faces: Vec<UvSelection>,
}

/// Which of `faces` mapToStrip at true size would refuse without `cut`. A piece is laid once and never cut to: those are the faces larger
/// than it either way.
pub fn too_tall(d: &Arc<Design>, c: &Arc<Companion>, faces: &[UvSelection], texture: &Text, strip: &Text, o: &MapStripOptions) -> Result<TooTall, SohError> {
    const WHAT: &str = "tooTall";
    let (_, sheet) = sheet_for(d, c, texture, WHAT)?;
    let t = Target::find(&sheet, strip, WHAT)?;
    let o = MapStripOptions { lay: if o.lay == Lay::Like { Lay::Like } else { Lay::True }, ..*o };
    check_lay(&t, &o, WHAT)?;
    let g = Gathered::of(d, &resolve_selection(d, faces, WHAT)?, c)?;
    let mut told = Told::default();
    g.lay(&t, &OnSheet::of(d, &sheet, &g.stored())?, &o, &mut told);
    let tallest_ft = told.tall.iter().map(|x| x.ft).fold(0.0, js_max);
    Ok(TooTall { strip_ft: height_at(&t, &o), tallest_ft, faces: selections(told.tall.into_iter().map(|x| (x.of, x.stored))) })
}

/// Where faces are: a part, and its state when it has states.
pub(super) type Owner = (PartId, Option<StateId>);

/// One picked face, as the user sees it, and whose it is.
#[derive(Clone)]
pub(super) struct Picked {
    pub of: Owner,
    pub face: StripFace,
    /// The way along of the face it was cut from: rows one above another would run up otherwise, their long way.
    pub way: Option<Vec3>,
    /// It is of a Room part: the walls of a room go on beyond an opening that parts them.
    pub wall: bool,
}

/// The faces of a selection that may be laid: those of parts without states together, each state by itself.
pub(super) struct Gathered {
    pub groups: Vec<(Option<Owner>, Vec<Picked>)>,
    /// How many are left for a pinned corner.
    pub kept: usize,
}

impl Gathered {
    pub fn of(d: &Design, sel: &[MeshSelection], c: &Companion) -> Result<Gathered, SohError> {
        let mut groups: JsMap<Option<Owner>, Vec<Picked>> = JsMap::new();
        let mut kept = 0;
        for m in sel {
            let (free, held) = free_faces(m, c)?;
            kept += held;
            let of = (m.part, m.state);
            let wall = d.parts.held(m.part).is_some_and(|p| p.ty == ROOM);
            let its = by_number(&m.faces, &free).into_iter().map(|stored| Picked { of, face: StripFace::new(&m.faces, stored), way: None, wall });
            groups.get_or_set(m.state.map(|_| of), Vec::new).extend(its);
        }
        Ok(Gathered { groups: groups.into_entries().filter(|g| !g.1.is_empty()).collect(), kept })
    }

    /// Every stored face of them.
    pub fn stored(&self) -> HashSet<(Owner, u32)> {
        self.groups.iter().flat_map(|g| &g.1).flat_map(|x| x.face.stored.iter().map(|f| (x.of, *f))).collect()
    }

    fn lay(&self, t: &Target, on: &OnSheet, o: &MapStripOptions, told: &mut Told) -> Vec<WriteFacesChange> {
        self.groups.iter().flat_map(|(of, picked)| lay(t, on, *of, picked, None, o, told)).collect()
    }
}

/// A face that is too large for a strip at the size asked.
#[derive(Clone)]
pub(super) struct Tall {
    pub of: Owner,
    pub stored: Vec<u32>,
    /// Its height, or for a piece the side that is too long.
    pub ft: f64,
    /// Up the strip on it, and how far it reaches that way.
    pub across: Vec3,
    pub reach: Vec2,
}

/// What the laying found out, for the notes.
#[derive(Default)]
pub(super) struct Told {
    pub faces: usize,
    /// Faces whose height is far from the strip's: how many, and the height of the largest.
    odd: usize,
    odd_height: f64,
    odd_area: f64,
    /// Faces that lie one above another across the strip.
    stacked: HashSet<(usize, usize)>,
    /// Places where the strip doesn't meet itself along: the largest jump in feet, and where.
    jumps: usize,
    jump: Option<(f64, Vec3, PartId, PartId)>,
    /// Edges where it steps up or down.
    steps: usize,
    ran_on: bool,
    pub tall: Vec<Tall>,
    /// The walls laid so far.
    walls: Vec<OnWall>,
    /// Each face's way along as it unfolded, by its first stored face.
    pub ways: HashMap<(Owner, u32), Vec3>,
}

/// A room's wall as it was laid on strip `at`: a place `x` feet along is `u + x / repeat` of the sheet.
struct OnWall {
    of: Owner,
    at: usize,
    normal: Vec3,
    /// How far out its plane is.
    out: f64,
    along: Vec3,
    u: f64,
    repeat: f64,
    /// From where to where it goes along, and up.
    reach: [Vec2; 2],
}

impl OnWall {
    /// How far a face of the same wall is from it, with nothing but an opening between them: on one plane, at one height, and along the same way at one size.
    fn gap_to(&self, x: &OnWall) -> Option<f64> {
        const ONE_PLANE_FT: f64 = 0.02;
        let one = self.of == x.of && self.at == x.at && dot(&self.normal, &x.normal) > FLAT && (self.out - x.out).abs() < ONE_PLANE_FT;
        let alike = dot(&self.along, &x.along) > FLAT && (self.repeat / x.repeat - 1.0).abs() < 0.01;
        let apart = |[a, b]: [Vec2; 2]| js_max(b[0] - a[1], a[0] - b[1]);
        (one && alike && apart([self.reach[1], x.reach[1]]) < 0.0).then(|| js_max(0.0, apart([self.reach[0], x.reach[0]])))
    }
}

/// A stored face that lies on a strip already.
struct Beside {
    of: Owner,
    mesh: Arc<Mesh>,
    face: u32,
    at: usize,
    lo: Vec3,
    hi: Vec3,
    uvs: Vec<Vec2>,
}

/// The faces that lie on the strips of a sheet already, for those laid now to run on from.
pub(super) struct OnSheet(Vec<Beside>);

impl OnSheet {
    /// `skip`: those that are laid now.
    pub fn of(d: &Arc<Design>, sheet: &Trims, skip: &HashSet<(Owner, u32)>) -> Result<OnSheet, SohError> {
        let Some(place) = sheet.t.place else { return Ok(OnSheet(vec![])) };
        let mut out = vec![];
        let held = d.parts.iter().enumerate().filter(|(i, p)| d.parts.place_of(p.id) == Some(*i as u32)).map(|(_, p)| p);
        for p in held {
            for (state, m) in meshes_of(p).into_iter().flatten() {
                for f in 0..m.faces() {
                    if u16::from(slot_of_face((m, f))?) != place.slot || skip.contains(&((p.id, state), f)) {
                        continue;
                    }
                    let uvs = uvs_on(m, f, UvLayer::Base);
                    let Some(on) = sheet.on(uvs.iter()).filter(|on| on.whole && sheet.all[on.at].kind == TrimKind::Strip) else { continue };
                    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
                    for q in m.shape.pos.view().iter_of(m.corners(f)) {
                        (lo, hi) = (std::array::from_fn(|k| js_min(lo[k], q[k])), std::array::from_fn(|k| js_max(hi[k], q[k])));
                    }
                    out.push(Beside { of: (p.id, state), mesh: m.clone(), face: f, at: on.at, lo, hi, uvs });
                }
            }
        }
        Ok(OnSheet(out))
    }

    /// Those that `near` may meet, each with its strip and UVs: in the box round it, of the parts or the state it is of.
    pub fn near(&self, of: Option<Owner>, near: &[&StripFace]) -> Vec<(StripFace, usize, &Vec<Vec2>)> {
        const REACH: f64 = 0.01;
        let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
        for p in near.iter().flat_map(|x| x.corners()) {
            for k in 0..3 {
                (lo[k], hi[k]) = (js_min(lo[k], p[k] - REACH), js_max(hi[k], p[k] + REACH));
            }
        }
        let ours = |x: &&Beside| of.map_or(x.of.1.is_none(), |o| o == x.of) && (0..3).all(|k| x.hi[k] >= lo[k] && x.lo[k] <= hi[k]);
        self.0.iter().filter(ours).map(|x| (StripFace::new(&x.mesh, vec![x.face]), x.at, &x.uvs)).collect()
    }
}

/// Where faces meet: across whole edges, and where an edge of one part runs past the corners of the next one's.
pub(super) fn meets(all: &[StripFace]) -> Vec<Vec<Meet>> {
    let mut met = whole_edges_met(all);
    let items: Vec<ChartFace> = all.iter().map(|f| f.item.clone()).collect();
    for j in t_joins(&items, false) {
        met[j.i].push(Meet { j: j.j, a: j.a, b: j.b });
        met[j.j].push(Meet { j: j.i, a: j.a, b: j.b });
    }
    met
}

/// Faces steeper than this, by how far up their normals point, are walls.
pub(super) const UPRIGHT: f64 = 0.7;

/// A strip runs up a wall panel by itself, which is its long way, unless the panel's height needs this much less stretching than its width.
const NEARER: f64 = 1.25;

/// The way along for the first face of a group: a strip's as `first_along`, a piece's level on a wall, so that it stands upright. `height`:
/// the strip's, where its feet are known: a panel by itself that is about as high goes level under it, however narrow it is. So does one that is
/// about square.
fn start_way(faces: &[StripFace], s: usize, group: &[usize], kind: TrimKind, along: Option<&Vec3>, height: Option<f64>) -> Vec3 {
    let n = &faces[s].item.g.normal;
    if kind == TrimKind::Piece && along.is_none() && n[2].abs() < UPRIGHT {
        let a = cross(&[0.0, 0.0, 1.0], n);
        return scale(&a, 1.0 / length_hypot(&a));
    }
    let long = first_along(faces, s, group, along);
    if along.is_none() && group.len() == 1 && n[2].abs() < UPRIGHT && long[2].abs() > UPRIGHT {
        let level = cross(&long, n);
        let high = |a: &Vec3| {
            let [lo, hi] = across_of(&faces[s], a).1;
            js_max(hi - lo, 1e-9)
        };
        let nearer = height.is_some_and(|h| (high(&long) / h).ln().abs() > (high(&level) / h).ln().abs() + NEARER.ln());
        // About square, it has no long way of its own.
        if nearer || high(&level) < high(&long) * NEARER {
            return level;
        }
    }
    long
}

/// The way along the longest side of face `s`, when it is a piece of a frame: the strip turns a corner at an edge it shares.
fn frame_way(faces: &[StripFace], nb: &[Vec<Meet>], s: usize) -> Option<Vec3> {
    let l = first_along(faces, s, &[s], None);
    nb[s].iter().any(|m| carried(faces, s, &l, m, true).is_some_and(|x| x.1)).then_some(l)
}

/// The way along that a face laid by itself gets.
pub(super) fn lone_way(f: &StripFace, kind: TrimKind, height: Option<f64>, flip: bool, turn: bool) -> Vec3 {
    let mut a = start_way(std::slice::from_ref(f), 0, &[0], kind, None, height);
    if turn {
        a = cross(&f.item.g.normal, &a);
    }
    let down = across_of(f, &a).0[2] < -1e-6;
    if down != flip { scale(&a, -1.0) } else { a }
}

/// Half round: a band the other way along, and so the other way up.
fn turn_band(all: &[StripFace], band: &[usize], along: &mut [Vec3], offset: &mut [f64]) {
    let mut lo = f64::INFINITY;
    for i in band {
        (along[*i], offset[*i]) = (scale(&along[*i], -1.0), -offset[*i]);
        lo = all[*i].corners().fold(lo, |lo, p| js_min(lo, dot(p, &along[*i]) + offset[*i]));
    }
    band.iter().for_each(|i| offset[*i] -= lo);
}

/// Whether the strip turns a corner between face `i` and the one it meets at `m`.
fn turns(all: &[StripFace], un: &Unfolded, i: usize, m: &Meet) -> bool {
    carried(all, i, &un.along[i], m, false).is_some_and(|(on, _)| dot(&on, &un.along[m.j]).abs() < 0.9)
}

/// A band with its top up, unless the way along was given, and then turned over when that is asked.
fn set_band(all: &[StripFace], nb: &[Vec<Meet>], band: &[usize], un: &mut Unfolded, o: &MapStripOptions) {
    let area = |i: usize| all[i].item.g.area;
    let whole: f64 = band.iter().map(|i| area(*i)).sum();
    let framed = band.iter().any(|i| nb[*i].iter().any(|m| turns(all, un, *i, m)));
    let up: f64 = if framed {
        // Round a frame the strip's top is outward, all the way.
        let middle: Vec3 = std::array::from_fn(|k| band.iter().map(|i| area(*i) * all[*i].item.g.centroid[k]).sum::<f64>() / whole);
        band.iter().map(|i| area(*i) * dot(&across_of(&all[*i], &un.along[*i]).0, &sub(&all[*i].item.g.centroid, &middle))).sum()
    } else {
        band.iter().map(|i| area(*i) * across_of(&all[*i], &un.along[*i]).0[2]).sum()
    };
    if o.along.is_none() && up < -1e-6 * whole {
        turn_band(all, band, &mut un.along, &mut un.offset);
    }
    if o.flip {
        turn_band(all, band, &mut un.along, &mut un.offset);
    }
}

/// How V runs up a face: `lo` to `lo + h` feet along `across` is `v`, kept inside `ends`.
#[derive(Clone)]
struct Level {
    across: Vec3,
    lo: f64,
    h: f64,
    v: Vec2,
    ends: Vec2,
    /// For a strip that follows both sides of the face: the way along, and the sides.
    sides: Option<(Vec3, Outline)>,
}

impl Level {
    fn raw(&self, p: &Vec3) -> f64 {
        let y = dot(p, &self.across);
        let (lo, h) = match &self.sides {
            Some((along, o)) => o.at(dot(p, along)).map_or((self.lo, self.h), |[lo, hi]| (lo, hi - lo)),
            None => (self.lo, self.h),
        };
        let share = if h > 1e-9 { (y - lo) / h } else { 0.0 };
        self.v[0] + (self.v[1] - self.v[0]) * share
    }

    fn at(&self, p: &Vec3) -> f64 {
        self.raw(p).clamp(self.ends[0], self.ends[1])
    }

    /// The V of a face's corners. Corners at one place take one height: the first one's.
    fn of(&self, f: &StripFace) -> Vec<f64> {
        let mut keyed: HashMap<String, f64> = HashMap::new();
        f.corners().map(|p| *keyed.entry(pos_key(p)).or_insert_with(|| self.at(p))).collect()
    }
}

/// A face's edges by how far along and up their ends are: all of them, and those that run along it below and above.
#[derive(Clone, Default)]
struct Outline {
    all: Vec<[Vec2; 2]>,
    low: Vec<[Vec2; 2]>,
    high: Vec<[Vec2; 2]>,
}

impl Outline {
    /// Its lower and its upper side at `x` along. Past the end of a side that side goes on straight: a face whose ends are slanted has
    /// corners there, where its outline alone is no more than a point.
    fn at(&self, x: f64) -> Option<Vec2> {
        let side = |edges: &[[Vec2; 2]]| {
            let past = |[a, b]: &[Vec2; 2]| js_max(0.0, js_max(js_min(a[0], b[0]) - x, x - js_max(a[0], b[0])));
            let [a, b] = edges.iter().min_by(|a, b| past(a).total_cmp(&past(b)))?;
            Some(a[1] + (b[1] - a[1]) * (x - a[0]) / (b[0] - a[0]))
        };
        side(&self.low).zip(side(&self.high)).map(|(lo, hi)| [lo, hi]).or_else(|| reach_at(&self.all, x))
    }
}

/// How far up an outline reaches at `x` along, its lowest and highest there.
fn reach_at(edges: &[[Vec2; 2]], x: f64) -> Option<Vec2> {
    const NEAR: f64 = 1e-6;
    let mut out = [f64::INFINITY, f64::NEG_INFINITY];
    for [a, b] in edges {
        let (a, b) = if a[0] <= b[0] { (a, b) } else { (b, a) };
        if x < a[0] - NEAR || x > b[0] + NEAR {
            continue;
        }
        let ys = if b[0] - a[0] <= NEAR { [a[1], b[1]] } else { [a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0); 2] };
        out = [js_min(out[0], js_min(ys[0], ys[1])), js_max(out[1], js_max(ys[0], ys[1]))];
    }
    (out[0] <= out[1]).then_some(out)
}

/// The most the size of a strip may change along a run whose both sides it follows, in proportion. Past it, it goes straight.
pub(super) const MOST_CHANGE: f64 = 1.15;
/// An edge this near the way along, by the cosine, is a side of the strip: 30 degrees.
const SIDE: f64 = 0.866;

/// A face's sides along `a`: the longest lower and the longest upper one, each as a way and its length.
struct Sides {
    low: Option<(Vec3, f64)>,
    high: Option<(Vec3, f64)>,
    /// The least and the most it is high over the stretch that has both.
    heights: Option<Vec2>,
    /// It has a hole or a step, such as a doorway: its sides are no lines that a strip could follow.
    cut_up: bool,
    outline: Outline,
}

impl Sides {
    /// The way along of one side, or of the other where the face has only that; in the face's plane.
    fn way(&self, top: bool, n: &Vec3) -> Option<Vec3> {
        let (first, second) = if top { (self.high, self.low) } else { (self.low, self.high) };
        let way = first.or(second)?.0;
        let way = sub(&way, &scale(n, dot(&way, n)));
        Some(scale(&way, 1.0 / length_hypot(&way)))
    }

    /// The same of the longer side.
    fn longer(&self, n: &Vec3) -> Option<Vec3> {
        let long = |x: Option<(Vec3, f64)>| x.map_or(0.0, |x| x.1);
        self.way(long(self.high) > long(self.low) * 1.001, n)
    }
}

/// Way `a` turned to run along the longer of the face's sides that it goes with.
pub(super) fn straight(f: &StripFace, a: &Vec3) -> Vec3 {
    sides_of(f, a).longer(&f.item.g.normal).unwrap_or(*a)
}

/// The edge of a face nearest to way `a`, as a way, where one is within 45 degrees of it.
fn nearest_edge(f: &StripFace, a: &Vec3) -> Option<Vec3> {
    let ways = f.item.edges.iter().map(|e| sub(&e.b, &e.a)).filter(|d| length_hypot(d) > 1e-9).map(|d| scale(&d, dot(&d, a).signum() / length_hypot(&d)));
    ways.max_by(|x, y| dot(x, a).total_cmp(&dot(y, a))).filter(|d| dot(d, a) > 0.7)
}

fn flat_edges(f: &StripFace, along: &Vec3, across: &Vec3) -> Vec<[Vec2; 2]> {
    f.item.edges.iter().map(|e| [&e.a, &e.b].map(|p| [dot(p, along), dot(p, across)])).collect()
}

fn sides_of(f: &StripFace, a: &Vec3) -> Sides {
    let (across, [lo, hi]) = across_of(f, a);
    let flat = flat_edges(f, a, &across);
    let mut out = Sides { low: None, high: None, heights: None, cut_up: false, outline: Outline::default() };
    let mut span = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for (e, [p, q]) in f.item.edges.iter().zip(&flat) {
        let d = sub(&e.b, &e.a);
        let l = length_hypot(&d);
        if l < 1e-9 || dot(&d, a).abs() < SIDE * l {
            continue;
        }
        let way = scale(&d, dot(&d, a).signum() / l);
        let middle = (p[0] + q[0]) / 2.0;
        // Lower or upper by what the face has across from it.
        let y = (p[1] + q[1]) / 2.0;
        out.cut_up |= reach_at(&flat, middle).is_some_and(|[a, b]| js_min(y - a, b - y) > 0.01 * (hi - lo));
        let up = reach_at(&flat, middle).is_some_and(|[a, b]| if b - a > 1e-6 { (p[1] + q[1]) / 2.0 - a > b - (p[1] + q[1]) / 2.0 } else { p[1] + q[1] > lo + hi });
        if up { &mut out.outline.high } else { &mut out.outline.low }.push([*p, *q]);
        let (side, k) = if up { (&mut out.high, 1) } else { (&mut out.low, 0) };
        if side.is_none_or(|x| l > x.1 + 1e-9) {
            *side = Some((way, l));
        }
        span[k] = [js_min(span[k][0], js_min(p[0], q[0])), js_max(span[k][1], js_max(p[0], q[0]))];
    }
    let (from, to) = (js_max(span[0][0], span[1][0]), js_min(span[0][1], span[1][1]));
    if from <= to {
        // Just beside every corner: over a doorway a wall is only as high as its lintel.
        const BESIDE: f64 = 1e-3;
        let high = |x: f64| reach_at(&flat, x.clamp(from, to)).map(|[a, b]| b - a);
        for x in flat.iter().map(|e| e[0][0]).filter(|x| (from..=to).contains(x)) {
            let (Some(a), Some(b)) = (high(x - BESIDE), high(x + BESIDE)) else { continue };
            out.cut_up |= x - BESIDE > from && x + BESIDE < to && (a - b).abs() > 0.02 * (hi - lo);
            out.heights = Some(out.heights.map_or([js_min(a, b), js_max(a, b)], |[l, h]| [js_min(l, js_min(a, b)), js_max(h, js_max(a, b))]));
        }
    }
    out.outline.all = flat;
    out
}

/// A face that is this much higher at one place than at another has no height to go by.
const ODD: f64 = 1.5;
/// With more than this share of it in such faces, a flat place is laid as the one it is.
const IN_PIECES: f64 = 0.3;

fn is_odd(f: &StripFace) -> bool {
    let way = first_along(std::slice::from_ref(f), 0, &[0], None);
    sides_of(f, &way).heights.is_none_or(|[lo, hi]| hi > lo * ODD)
}

/// The way along of `group`, faces that hang together, when they are one flat place cut up without rows: a wall in wedges round an arch, a cap
/// in slices. Each by itself would show the strip in a size of its own.
pub(super) fn flat_place(all: &[StripFace], group: &[usize]) -> Option<Vec3> {
    let area = |i: &usize| all[*i].item.g.area;
    let largest = *group.iter().max_by(|a, b| area(a).total_cmp(&area(b)).then(b.cmp(a)))?;
    let n = &all[largest].item.g.normal;
    if group.len() < 2 || group.iter().any(|i| dot(&all[*i].item.g.normal, n) <= FLAT) {
        return None;
    }
    let odd: f64 = group.iter().filter(|i| is_odd(&all[**i])).map(area).sum();
    if odd <= IN_PIECES * group.iter().map(area).sum::<f64>() {
        return None;
    }
    if n[2].abs() < UPRIGHT {
        let a = cross(&[0.0, 0.0, 1.0], n);
        return Some(scale(&a, 1.0 / length_hypot(&a)));
    }
    Some(first_along(all, largest, &[largest], None))
}

/// How a band lies: how V runs up each face, and what one width of the sheet covers along it.
struct Lie {
    level: HashMap<usize, Level>,
    repeat: f64,
    /// Each face has its own straight way along, so that shared edges meet at their middle.
    apart: bool,
    /// All faces lie at one level: the strip goes once over them all.
    level_all: bool,
}

/// How far up each face of a band reaches, by its place in the band.
type Reach = HashMap<usize, (Vec3, Vec2)>;

/// How much higher each face's own zero lies than the band's, carried over the edges as the band unfolds, and how far the band reaches.
fn lifted(nb: &[Vec<Meet>], band: &[usize], reach: &Reach) -> (HashMap<usize, f64>, Vec2) {
    let mut lift: HashMap<usize, f64> = HashMap::from([(band[0], 0.0)]);
    let mut order = vec![band[0]];
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        k += 1;
        for m in &nb[i] {
            if !lift.contains_key(&m.j) {
                let at = mid(&m.a, &m.b);
                lift.insert(m.j, dot(&at, &reach[&i].0) + lift[&i] - dot(&at, &reach[&m.j].0));
                order.push(m.j);
            }
        }
    }
    let of = band.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |b, i| {
        let [lo, hi] = reach[i].1.map(|x| x + lift.get(i).copied().unwrap_or(0.0));
        [js_min(b[0], lo), js_max(b[1], hi)]
    });
    (lift, of)
}

/// A band laid at one size both ways: each face straight along its lower or its upper side, whichever is the longer over the band, so that a
/// row of a cone or a nose doesn't drift off. The band has one size. It is that of its highest face, where the others show less of the strip;
/// or where all are about as high, that of their mean height by area, and the strip follows both sides.
fn evenly(t: &Target, all: &[StripFace], nb: &[Vec<Meet>], band: &[usize], un: &mut Unfolded, o: &MapStripOptions) -> Lie {
    let own_size = matches!(o.lay, Lay::True | Lay::Like);
    let strip = t.strip();
    let area = |i: usize| all[i].item.g.area;
    // From face to face, each straight along its longer side before the next takes its way from it: unfolded as one, a cone's row bends away
    // from its sides the further it goes round.
    let mut sides: HashMap<usize, Sides> = HashMap::new();
    let start = band[0];
    un.along[start] = nearest_edge(&all[start], &un.along[start]).unwrap_or(un.along[start]);
    let mut met = HashSet::from([start]);
    let mut order = vec![start];
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        k += 1;
        let its = sides_of(&all[i], &un.along[i]);
        let way = its.longer(&all[i].item.g.normal).unwrap_or(un.along[i]);
        sides.insert(i, its);
        for m in &nb[i] {
            if met.insert(m.j) {
                un.along[m.j] = carried(all, i, &way, m, true).map_or(un.along[m.j], |x| x.0);
                order.push(m.j);
            }
        }
    }
    let length = |high: bool| band.iter().filter_map(|i| if high { sides[i].high } else { sides[i].low }).map(|x| x.1).sum::<f64>();
    let top = if own_size { o.from == LayFrom::Top && o.scale.is_none() } else { length(true) > length(false) * 1.001 };
    for i in band {
        un.along[*i] = sides[i].way(top, &all[*i].item.g.normal).unwrap_or(un.along[*i]);
    }
    // U runs on at the middle of every shared edge.
    let mut done = HashSet::from([band[0]]);
    un.offset[band[0]] = 0.0;
    let mut order = vec![band[0]];
    let mut k = 0;
    while k < order.len() {
        let i = order[k];
        k += 1;
        for m in &nb[i] {
            if done.insert(m.j) {
                let at = mid(&m.a, &m.b);
                un.offset[m.j] = dot(&at, &un.along[i]) + un.offset[i] - dot(&at, &un.along[m.j]);
                order.push(m.j);
            }
        }
    }
    let lo = band.iter().flat_map(|i| all[*i].corners().map(|p| dot(p, &un.along[*i]) + un.offset[*i]).collect::<Vec<_>>()).fold(f64::INFINITY, js_min);
    band.iter().for_each(|i| un.offset[*i] -= lo);
    // ---- the size
    let reach: Reach = band.iter().map(|i| (*i, across_of(&all[*i], &un.along[*i]))).collect();
    let highest = reach.values().map(|(_, [lo, hi])| hi - lo).fold(1e-9, js_max);
    let ends: Option<Vec<Vec2>> = band.iter().map(|i| sides[i].heights).collect();
    let change = ends.map_or(f64::INFINITY, |l| {
        let (lo, hi) = l.iter().flatten().fold((f64::INFINITY, 0.0), |(lo, hi), h| (js_min(lo, *h), js_max(hi, *h)));
        if lo > 1e-9 { hi / lo } else { f64::INFINITY }
    });
    let both = !own_size && band.iter().all(|i| !sides[i].cut_up) && (o.taper == Taper::Both || o.taper == Taper::Auto && change <= MOST_CHANGE);
    let covers = if own_size {
        js_max(height_at(t, o), if highest <= height_at(t, o) * AS_HIGH { highest } else { 0.0 })
    } else if both {
        let mean = |i: usize| sides[&i].heights.map_or_else(|| reach[&i].1[1] - reach[&i].1[0], |[a, b]| (a + b) / 2.0);
        js_max(1e-9, band.iter().map(|i| area(*i) * mean(*i)).sum::<f64>() / band.iter().map(|i| area(*i)).sum::<f64>())
    } else {
        highest
    };
    let repeat = o.scale.map_or(if own_size { strip.repeat } else { strip.repeat * covers / strip.height }, |s| t.sheet.size[0] / s.along);
    let ends = t.sheet.inner_v(t.at);
    // The pieces over and under an opening are lower than the wall: where no face reaches past the highest, all lie at its level.
    let (lift, whole) = lifted(nb, band, &reach);
    let level_all = !both && whole[1] - whole[0] <= covers * AS_HIGH;
    let one = |i: &usize| {
        let (across, [lo, hi]) = reach[i];
        let [lo, hi] = if level_all { whole.map(|x| x - lift.get(i).copied().unwrap_or(0.0)) } else { [lo, hi] };
        if both {
            let along = un.along[*i];
            return (*i, Level { across, lo, h: hi - lo, v: ends, ends, sides: Some((along, sides_of(&all[*i], &along).outline)) });
        }
        let from = match o.scale {
            Some(s) => js_max(hi - covers, js_min(lo, lo - s.up / s.across)),
            None if own_size && o.from == LayFrom::Middle => (lo + hi - covers) / 2.0,
            None if top => hi - covers,
            None => lo,
        };
        (*i, Level { across, lo: from, h: covers, v: t.sheet.v(t.at), ends, sides: None })
    };
    Lie { level: band.iter().map(one).collect(), repeat, apart: true, level_all }
}

/// Corners of faces that meet, each pair at one UV halfway between theirs where they lie less than this share of the strip's height apart:
/// what a row round a cone leaves open at its edges.
const CLOSE: f64 = 0.15;

/// Closes such edges: `uvs` by face, each by corner.
fn closed(all: &[StripFace], nb: &[Vec<Meet>], band: &[usize], uvs: &mut HashMap<usize, Vec<Vec2>>, un: &Unfolded, lie: &Lie, high: f64) {
    let near = [CLOSE * high / lie.repeat, CLOSE];
    let keys: HashMap<usize, Vec<String>> = band.iter().map(|i| (*i, all[*i].corners().map(pos_key).collect())).collect();
    for i in band {
        for m in nb[*i].iter().filter(|m| m.j > *i && !turns(all, un, *i, m)) {
            for end in [&m.a, &m.b] {
                let k = pos_key(end);
                let at = |j: &usize| keys[j].iter().position(|x| *x == k);
                let (Some(a), Some(b)) = (at(i), at(&m.j)) else { continue };
                let (p, q) = (uvs[i][a], uvs[&m.j][b]);
                if p == q || (p[0] - q[0]).abs() > near[0] || (p[1] - q[1]).abs() > near[1] {
                    continue;
                }
                let to = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
                for j in [i, &m.j] {
                    if let Some(l) = uvs.get_mut(j) {
                        keys[j].iter().zip(l.iter_mut()).filter(|(x, _)| **x == k).for_each(|(_, uv)| *uv = to);
                    }
                }
            }
        }
    }
}

/// A face this much taller than a strip at true size is as high as it: rounding, and what nobody sees.
pub(super) const AS_HIGH: f64 = 1.01;

/// The feet that a strip's height covers at true size, or at the scale given.
pub(super) fn height_at(t: &Target, o: &MapStripOptions) -> f64 {
    o.scale.map_or(t.strip().height, |s| t.strip().rect[3] / s.across)
}

/// The levels of the faces of a band that is laid at a size of its own: all from one height where the strip is as high as the band, else each
/// from its own.
fn levels(t: &Target, all: &[StripFace], nb: &[Vec<Meet>], band: &[usize], along: &[Vec3], o: &MapStripOptions) -> HashMap<usize, Level> {
    let h = height_at(t, o);
    let reach: Reach = band.iter().map(|i| (*i, across_of(&all[*i], &along[*i]))).collect();
    let (lift, all_of) = lifted(nb, band, &reach);
    let together = all_of[1] - all_of[0] <= h * AS_HIGH;
    let one = |i: &usize| {
        let (across, own) = reach[i];
        let lift = if together { lift.get(i).copied().unwrap_or(0.0) } else { 0.0 };
        let [lo, hi] = if together { all_of } else { own };
        let h = js_max(h, hi - lo);
        let from = match (o.scale, o.from) {
            (Some(s), _) => js_max(hi - h, js_min(lo, lo - s.up / s.across)),
            (None, LayFrom::Bottom) => lo,
            (None, LayFrom::Middle) => (lo + hi - h) / 2.0,
            (None, LayFrom::Top) => hi - h,
        };
        (*i, Level { across, lo: from - lift, h, v: t.sheet.v(t.at), ends: t.sheet.inner_v(t.at), sides: None })
    };
    band.iter().map(one).collect()
}

/// How a strip is laid: at full height where its px a foot aren't known goes in proportion.
fn lay_of(t: &Target, o: &MapStripOptions) -> Lay {
    if o.lay == Lay::Fit && t.sheet.px_per_ft.is_none() { Lay::Proportions } else { o.lay }
}

/// Refuses a way of laying that the strip can't have.
pub(super) fn check_lay(t: &Target, o: &MapStripOptions, what: &str) -> Result<(), SohError> {
    let (name, strip) = (&t.sheet.t.name, t.strip());
    if strip.kind == TrimKind::Pictures {
        return Err(refuse(what, format_args!("{} is a row of pictures, which don't repeat. Put faces on it with snapToStrip, or fit them to one of its pictures", strip.name)));
    }
    if o.lay == Lay::True && t.sheet.px_per_ft.is_none() {
        return Err(refuse(what, format_args!("Drydock doesn't know how many px of {name} make a foot, which true size needs. Set it with the strips first")));
    }
    Ok(())
}

fn uv_change(x: &Picked, uvs: Vec<Vec2>) -> impl Iterator<Item = WriteFacesChange> + '_ {
    x.face.apart(uvs).into_iter().map(|(face, uvs)| WriteFacesChange { at: FaceAt { part: x.of.0, state: x.of.1, face, f: MeshFace { mesh: x.face.mesh.clone(), face } }, slot: None, uvs: Some(uvs) })
}

/// One group of faces that may hang together, laid: each stored face's UVs. Faces too tall for the size asked are only told of. `way`: the way
/// along of the first face, found before, where the options give none.
pub(super) fn lay(t: &Target, on: &OnSheet, of: Option<Owner>, picked: &[Picked], way: Option<&Vec3>, o: &MapStripOptions, told: &mut Told) -> Vec<WriteFacesChange> {
    if t.strip().kind == TrimKind::Piece {
        return lay_piece(t, picked, way, o, told);
    }
    let n = picked.len();
    let beside: Vec<_> = on.near(of, &picked.iter().map(|x| &x.face).collect::<Vec<_>>()).into_iter().filter(|x| x.1 == t.at).collect();
    let all: Vec<StripFace> = picked.iter().map(|x| x.face.clone()).chain(beside.iter().map(|x| x.0.clone())).collect();
    let met = meets(&all);
    let nb: Vec<Vec<Meet>> = met[..n].iter().map(|l| l.iter().filter(|m| m.j < n).copied().collect()).collect();
    let (strip, v, how) = (t.strip(), t.sheet.inner_v(t.at), lay_of(t, o));
    let own_size = matches!(how, Lay::True | Lay::Like);
    let first = |s: usize, group: &[usize]| {
        if let Some(a) = picked[s].way {
            return a;
        }
        // On from a face that is on the strip already: straight over the edge between them, where that edge runs across the strip. A face
        // narrower than it is high would run up otherwise.
        let on = || {
            met[s].iter().filter(|m| m.j >= n).find_map(|m| {
                let (old, _, uvs) = &beside[m.j - n];
                let (p, q) = (uv_at(old, uvs, &m.a)?, uv_at(old, uvs, &m.b)?);
                // In feet of the strip, as a short edge along it spans little of U too.
                let (long, high) = ((p[0] - q[0]).abs() * strip.repeat, (p[1] - q[1]).abs() / (v[1] - v[0]) * strip.height);
                (long <= 0.1 * high).then(|| cross(&all[s].item.g.normal, &sub(&m.b, &m.a)))
            })
        };
        let a = start_way(&all[..n], s, group, strip.kind, o.along.or(way.copied()).or_else(on).or_else(|| frame_way(&all[..n], &nb, s)).as_ref(), t.sheet.px_per_ft.map(|_| strip.height));
        if o.turn { cross(&all[s].item.g.normal, &a) } else { a }
    };
    // In feet.
    let mut un = unfold(&all[..n], &nb, 1.0, true, &first);
    if o.cut {
        told.ways.extend(picked.iter().zip(&un.along).map(|(x, a)| ((x.of, x.face.stored[0]), *a)));
    }
    let mut out = vec![];
    for band in std::mem::take(&mut un.bands) {
        let area = |i: usize| all[i].item.g.area;
        let place = flat_place(&all[..n], &band).filter(|_| o.along.is_none() && matches!(how, Lay::Fit | Lay::Proportions));
        if let Some(a) = place {
            for i in &band {
                (un.along[*i], un.offset[*i]) = (if o.turn { cross(&all[*i].item.g.normal, &a) } else { a }, 0.0);
            }
        }
        set_band(&all[..n], &nb, &band, &mut un, o);
        let tall = |along: &[Vec3], i: usize| {
            let [lo, hi] = across_of(&all[i], &along[i]).1;
            hi - lo
        };
        if own_size {
            let h = height_at(t, o);
            for i in band.iter().filter(|i| tall(&un.along, **i) > h * AS_HIGH) {
                let (across, reach) = across_of(&all[*i], &un.along[*i]);
                told.tall.push(Tall { of: picked[*i].of, stored: all[*i].stored.clone(), ft: reach[1] - reach[0], across, reach });
            }
        }
        // Rows one above another keep one level at a size of their own, where the strip is as high as they are together.
        let rows = band.iter().any(|i| nb[*i].iter().any(|m| dot(&sub(&m.b, &m.a), &un.along[*i]).abs() > 0.9 * length_hypot(&sub(&m.b, &m.a))));
        let lie_of = |un: &mut Unfolded| -> Lie {
            let repeat = o.scale.map_or(strip.repeat, |s| t.sheet.size[0] / s.along);
            if place.is_some() {
                let across = across_of(&all[band[0]], &un.along[band[0]]).0;
                let [lo, hi] = band.iter().flat_map(|i| all[*i].corners()).map(|p| dot(p, &across)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], y| [js_min(lo, y), js_max(hi, y)]);
                let level = Level { across, lo, h: hi - lo, v: t.sheet.v(t.at), ends: v, sides: None };
                let repeat = if how == Lay::Proportions { strip.repeat * (hi - lo) / strip.height } else { repeat };
                return Lie { level: band.iter().map(|i| (*i, level.clone())).collect(), repeat, apart: false, level_all: true };
            }
            if own_size && rows {
                return Lie { level: levels(t, &all[..n], &nb, &band, &un.along, o), repeat, apart: false, level_all: false };
            }
            if own_size || how == Lay::Proportions {
                return evenly(t, &all[..n], &nb, &band, un, &MapStripOptions { lay: how, ..*o });
            }
            let one = |i: &usize| {
                let (across, [lo, hi]) = across_of(&all[*i], &un.along[*i]);
                (*i, Level { across, lo, h: hi - lo, v, ends: v, sides: None })
            };
            Lie { level: band.iter().map(one).collect(), repeat, apart: false, level_all: false }
        };
        let mut lie = lie_of(&mut un);
        // Rows beside rows, a whole hull: each run by itself, with a size of its own, or one face that lies askew would set it for all.
        if how == Lay::Proportions && !lie.level_all && o.along.is_none() && (rows || band.iter().any(|i| is_odd(&all[*i]))) {
            let its: Vec<Picked> = band.iter().map(|i| picked[*i].clone()).collect();
            let faces: Vec<StripFace> = its.iter().map(|x| x.face.clone()).collect();
            let runs = runs_of(&faces, &meets(&faces), &|_| true);
            if runs.len() > 1 {
                for run in runs {
                    let its: Vec<Picked> = run.faces.iter().map(|i| its[*i].clone()).collect();
                    out.extend(lay(t, on, of, &its, run.way.as_ref(), o, told));
                }
                continue;
            }
        }
        // ---- on from what lies beside it
        let same = |a: f64, b: f64, by: f64| (a - b).abs() <= by;
        let spot = |lie: &Lie, un: &Unfolded, i: usize, p: &Vec3| [(dot(p, &un.along[i]) + un.offset[i]) / lie.repeat, lie.level[&i].at(p)];
        let (mut shift, mut joined) = (0.0, false);
        let sides: Vec<(usize, Meet)> = band.iter().flat_map(|i| met[*i].iter().filter(|m| m.j >= n).map(|m| (*i, *m))).collect();
        for (i, m) in sides {
            let (old, _, uvs) = &beside[m.j - n];
            let (Some(p), Some(q)) = (uv_at(old, uvs, &m.a), uv_at(old, uvs, &m.b)) else { continue };
            let by = 0.1 * (v[1] - v[0]);
            // At a size of its own a band goes on at the height its neighbor has.
            let rise = |a: Vec2| if own_size { p[1] - a[1] } else { 0.0 };
            let fits = |a: Vec2, b: Vec2| same(q[0] - p[0], b[0] - a[0], 0.02) && same(p[1], a[1] + rise(a), by) && same(q[1], b[1] + rise(a), by);
            let ends = |lie: &Lie, un: &Unfolded| (spot(lie, un, i, &m.a), spot(lie, un, i, &m.b));
            let (mut a, mut b) = ends(&lie, &un);
            if !fits(a, b) {
                if o.along.is_some() || o.flip || o.turn {
                    continue;
                }
                // They may run the other way.
                turn_band(&all[..n], &band, &mut un.along, &mut un.offset);
                lie = lie_of(&mut un);
                (a, b) = ends(&lie, &un);
                if !fits(a, b) {
                    turn_band(&all[..n], &band, &mut un.along, &mut un.offset);
                    lie = lie_of(&mut un);
                    continue;
                }
            }
            shift = p[0] - a[0];
            let up = rise(a);
            let room = lie.level.iter().all(|(i, l)| all[*i].corners().all(|p| (l.ends[0] - by * 0.1..=l.ends[1] + by * 0.1).contains(&(l.raw(p) + up))));
            if up != 0.0 && room {
                lie.level.values_mut().for_each(|l| l.v = l.v.map(|x| x + up));
            }
            told.ran_on = true;
            joined = true;
            break;
        }
        // ---- on beyond an opening as high as the wall, which leaves two faces that meet nowhere: as if the wall were there
        let own: Vec<OnWall> = band.iter().filter(|i| picked[**i].wall && all[**i].item.g.normal[2].abs() < UPRIGHT).map(|i| {
            let (f, along) = (&all[*i], un.along[*i]);
            let up = across_of(f, &along).1;
            let normal = f.item.g.normal;
            let [lo, hi] = f.corners().map(|p| dot(p, &along)).fold([f64::INFINITY, f64::NEG_INFINITY], |[lo, hi], x| [js_min(lo, x), js_max(hi, x)]);
            OnWall { of: picked[*i].of, at: t.at, normal, out: dot(&f.item.g.centroid, &normal), along, u: un.offset[*i] / lie.repeat, repeat: lie.repeat, reach: [[lo, hi], up] }
        }).collect();
        if !joined {
            let near = own.iter().flat_map(|x| told.walls.iter().filter_map(move |y| Some((y.gap_to(x)?, x, y))));
            if let Some((_, x, y)) = near.min_by(|a, b| a.0.total_cmp(&b.0)) {
                // At the end that is nearer to the other.
                let end = if x.reach[0][0] >= y.reach[0][1] { x.reach[0][0] } else { x.reach[0][1] };
                shift = (end / y.repeat + y.u) - (end / x.repeat + x.u);
            }
        }
        told.walls.extend(own.into_iter().map(|x| OnWall { u: x.u + shift, ..x }));
        // ---- what to say of it
        // In proportion the band has one size, whatever the height of a face.
        let drawn = (how == Lay::Proportions).then(|| strip.height * lie.repeat / strip.repeat);
        for i in &band {
            let h = drawn.unwrap_or_else(|| tall(&un.along, *i));
            told.faces += 1;
            if !own_size && t.sheet.px_per_ft.is_some() && (h / strip.height - 1.0).abs() > 0.25 {
                told.odd += 1;
                if area(*i) > told.odd_area {
                    (told.odd_area, told.odd_height) = (area(*i), h);
                }
            }
            for m in nb[*i].iter().filter(|m| m.j > *i) {
                let e = sub(&m.b, &m.a);
                let along = (dot(&e, &un.along[*i]) / js_max(length_hypot(&e), 1e-12)).abs() > 0.9;
                if along && !lie.level_all {
                    told.stacked.extend([(picked[*i].of.0 .0 as usize, all[*i].stored[0] as usize), (picked[m.j].of.0 .0 as usize, all[m.j].stored[0] as usize)]);
                }
                // Round a corner the strip runs on at the middle of the miter alone.
                let ends = if lie.apart || turns(&all[..n], &un, *i, m) { [mid(&m.a, &m.b); 2] } else { [m.a, m.b] };
                let off = ends.map(|p| {
                    let (a, b) = (spot(&lie, &un, *i, &p), spot(&lie, &un, m.j, &p));
                    [(a[0] - b[0] - (a[0] - b[0]).round()).abs(), (a[1] - b[1]).abs()]
                });
                let (jump, step) = (js_max(off[0][0], off[1][0]), js_max(off[0][1], off[1][1]));
                if jump > 0.01 {
                    told.jumps += 1;
                    if told.jump.is_none_or(|(most, ..)| jump * lie.repeat > most) {
                        told.jump = Some((jump * lie.repeat, m.a, picked[*i].of.0, picked[m.j].of.0));
                    }
                }
                if !along && step > 0.02 * (v[1] - v[0]) {
                    told.steps += 1;
                }
            }
        }
        // ---- the UVs
        let mut uvs: HashMap<usize, Vec<Vec2>> = HashMap::new();
        for i in &band {
            let (f, along) = (&all[*i], &un.along[*i]);
            uvs.insert(*i, f.corners().zip(lie.level[i].of(f)).map(|(p, v)| [(dot(p, along) + un.offset[*i]) / lie.repeat + shift, v]).collect());
        }
        if lie.apart {
            let high = band.iter().map(|i| tall(&un.along, *i)).fold(0.0, js_max);
            closed(&all[..n], &nb, &band, &mut uvs, &un, &lie, high);
        }
        for i in &band {
            out.extend(uv_change(&picked[*i], uvs.remove(i).unwrap_or_default()));
        }
    }
    out
}

/// How nearly two faces lie in one plane to show a piece together: about a degree.
pub(super) const FLAT: f64 = 0.9998;

/// The same for a piece, which is laid once on each flat group of faces that hang together, and never past its edges.
fn lay_piece(t: &Target, picked: &[Picked], way: Option<&Vec3>, o: &MapStripOptions, told: &mut Told) -> Vec<WriteFacesChange> {
    let all: Vec<StripFace> = picked.iter().map(|x| x.face.clone()).collect();
    let normal = |i: usize| &all[i].item.g.normal;
    let nb: Vec<Vec<Meet>> = meets(&all).into_iter().enumerate().map(|(i, l)| l.into_iter().filter(|m| dot(normal(i), normal(m.j)) > FLAT).collect()).collect();
    let first = |s: usize, group: &[usize]| {
        let a = start_way(&all, s, group, TrimKind::Piece, o.along.as_ref().or(way), None);
        if o.turn { cross(normal(s), &a) } else { a }
    };
    let mut un = unfold(&all, &nb, 1.0, false, &first);
    let ([_, _, w, h], size) = (t.strip().rect, t.sheet.size);
    let (iu, iv) = (t.sheet.inner_u(t.at), t.sheet.inner_v(t.at));
    let mut out = vec![];
    for band in std::mem::take(&mut un.bands) {
        set_band(&all, &nb, &band, &mut un, o);
        // One plane, so one way up; the group's box on it.
        let (along, across) = (un.along[band[0]], across_of(&all[band[0]], &un.along[band[0]]).0);
        let flat = |p: &Vec3| [dot(p, &along), dot(p, &across)];
        let [[x0, x1], [y0, y1]] = band.iter().flat_map(|i| all[*i].corners()).map(flat).fold([[f64::INFINITY, f64::NEG_INFINITY]; 2], |b, p| std::array::from_fn(|k| [js_min(b[k][0], p[k]), js_max(b[k][1], p[k])]));
        let (wide, high) = (js_max(x1 - x0, 1e-9), js_max(y1 - y0, 1e-9));
        let px = match (o.lay, o.scale) {
            (_, Some(s)) => [s.along, s.across],
            (Lay::True, _) => [t.sheet.px_per_ft.unwrap_or(1.0); 2],
            (Lay::Proportions, _) => [js_min(w / wide, h / high); 2],
            _ => [w / wide, h / high],
        };
        let past = [wide * px[0] / w, high * px[1] / h];
        if past.iter().any(|x| *x > AS_HIGH) {
            let ft = if past[0] > past[1] { wide } else { high };
            told.tall.extend(band.iter().map(|i| Tall { of: picked[*i].of, stored: all[*i].stored.clone(), ft, across, reach: [y0, y1] }));
        }
        // The shares of the sheet it covers, in the middle of the piece, or where it was asked.
        let (du, dv) = (wide * px[0] / size[0], high * px[1] / size[1]);
        let [low, top] = t.sheet.v(t.at);
        let v = match (o.lay, o.scale, o.from) {
            (_, Some(s), _) => js_max(low, js_min(top - dv, low + s.up / size[1])),
            (Lay::True, _, LayFrom::Bottom) => low,
            (Lay::True, _, LayFrom::Top) => top - dv,
            _ => (low + top - dv) / 2.0,
        };
        let u = (t.sheet.u(t.at)[0] + t.sheet.u(t.at)[1] - du) / 2.0;
        told.faces += band.len();
        for i in &band {
            let on = |p: &Vec3| {
                let [x, y] = flat(p);
                [(u + (x - x0) / wide * du).clamp(iu[0], iu[1]), (v + (y - y0) / high * dv).clamp(iv[0], iv[1])]
            };
            out.extend(uv_change(&picked[*i], all[*i].corners().map(on).collect()));
        }
    }
    out
}

// ------------------------------------------------------------------ faces cut to a strip's height

/// Faces with their UVs, as a step of an edit that cut them first.
pub(super) struct PutLaid {
    pub texture: Text,
    pub laid: Vec<WriteFacesChange>,
    pub said: Vec<String>,
    pub sources: Option<SurfaceSources>,
}

impl Op for PutLaid {
    fn label(&self) -> String {
        "Lay faces".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (entry, sheet) = sheet_for(before.design(), before.companion(), &self.texture, MAP)?;
        put(before.design(), before.companion(), &entry, &sheet.t, self.laid.clone(), self.said.clone(), self.sources.as_ref())
    }
}

/// The lines over a face that part it into rows `h` feet high from its lower side.
fn row_lines(f: &StripFace, x: &Tall, h: f64) -> Vec<KnifeLine> {
    let n = f.item.g.normal;
    let along = cross(&x.across, &n);
    let rows = ((x.reach[1] - x.reach[0]) / h - (AS_HIGH - 1.0)).ceil() as usize;
    let mut out = vec![];
    for k in 1..rows.max(1) {
        let at = x.reach[0] + k as f64 * h;
        let mut met: Vec<Vec3> = vec![];
        for e in &f.item.edges {
            // From the lower end, so that two faces have one point where they share the edge.
            let (a, b) = if dot(&e.a, &x.across) <= dot(&e.b, &x.across) { (&e.a, &e.b) } else { (&e.b, &e.a) };
            let (lo, hi) = (dot(a, &x.across), dot(b, &x.across));
            if lo <= at && at < hi {
                let s = (at - lo) / (hi - lo);
                met.push(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * s));
            }
        }
        met.sort_by(|a, b| dot(a, &along).total_cmp(&dot(b, &along)));
        out.extend(met.as_chunks::<2>().0.iter().map(|[a, b]| KnifeLine { points: vec![*a, *b], from: KnifeView::Along(scale(&n, -1.0)), project: false }));
    }
    out
}

/// Cuts faces into rows as high as their strips, each with its height, by the knife: what it keeps of a part, this keeps.
pub(super) fn cut_rows(steps: &mut Steps, tall: &[(&Tall, f64)], what: &str) -> Result<(), SohError> {
    let mut by: JsMap<PartId, Vec<KnifeLine>> = JsMap::new();
    for (x, h) in tall {
        let (part, state) = x.of;
        if state.is_some() {
            return Err(refuse(what, format_args!("part {part} has faces taller than the strip, and a part with states can't be cut. Lay it to fit, or leave it out")));
        }
        let mesh = steps.state().design().parts.held(part).and_then(|p| meshes_of(p)?.into_iter().next().map(|m| m.1.clone()));
        let mesh = mesh.ok_or_else(|| refuse(what, format_args!("part {part} has no faces to cut")))?;
        by.get_or_set(part, Vec::new).extend(row_lines(&StripFace::new(&mesh, x.stored.clone()), x, *h));
    }
    for (id, lines) in by.into_entries().filter(|x| !x.1.is_empty()) {
        steps.run(Arc::new(KnifeCut { id, lines }))?;
    }
    Ok(())
}

/// What `picked` are in `d`, after the knife went over their parts: every face that lies on one of them, with the way along that one had.
pub(super) fn pieces_of(d: &Arc<Design>, picked: &[Picked], ways: &HashMap<(Owner, u32), Vec3>) -> Result<Vec<Picked>, SohError> {
    let way_of = |x: &Picked| ways.get(&(x.of, x.face.stored[0])).copied();
    let mut by: JsMap<Owner, Vec<&Picked>> = JsMap::new();
    picked.iter().for_each(|x| by.get_or_set(x.of, Vec::new).push(x));
    let mut out = vec![];
    for (of, was) in by.into_entries() {
        let now = d.parts.held(of.0).and_then(|p| meshes_of(p)).and_then(|l| l.into_iter().find(|(state, _)| *state == of.1)).map(|m| m.1.clone());
        let Some(now) = now.filter(|m| was.iter().any(|x| !Arc::ptr_eq(m, &x.face.mesh))) else {
            out.extend(was.into_iter().map(|x| Picked { way: way_of(x), ..x.clone() }));
            continue;
        };
        // The triangles they had, each with its box.
        let tris: Vec<([Vec3; 3], &Picked)> = was.iter().flat_map(|x| x.face.corners().copied().collect::<Vec<_>>().as_chunks::<3>().0.to_vec().into_iter().map(|t| (t, *x))).collect();
        let on = |p: &Vec3, n: &Vec3| tris.iter().find(|(t, x)| dot(n, &x.face.item.g.normal) > FLAT && holds(t, &x.face.item.g.normal, p)).map(|x| x.1);
        let every: Vec<u32> = (0..now.faces()).filter(|f| degenerate((&now, *f), &face_geom((&now, *f))).is_none()).collect();
        for stored in by_number(&now, &every) {
            let f = StripFace::new(&now, stored);
            let corners: Vec<Vec3> = f.corners().copied().collect();
            let size = |t: &[Vec3; 3]| length_hypot(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])));
            let Some(t) = corners.as_chunks::<3>().0.iter().max_by(|a, b| size(a).total_cmp(&size(b))) else { continue };
            let middle = std::array::from_fn(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            if let Some(x) = on(&middle, &f.item.g.normal) {
                out.push(Picked { of, face: f, way: way_of(x), wall: x.wall });
            }
        }
    }
    Ok(out)
}

/// Whether `p` lies on triangle `t`, which faces `n`, whichever way round it is stored: the game winds clockwise.
fn holds(t: &[Vec3; 3], n: &Vec3, p: &Vec3) -> bool {
    const OFF_FT: f64 = 0.005;
    let way = dot(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0])), n).signum();
    dot(&sub(p, &t[0]), n).abs() <= OFF_FT
        && (0..3).all(|k| {
            let e = sub(&t[(k + 1) % 3], &t[k]);
            way * dot(&cross(&e, &sub(p, &t[k])), n) >= -1e-6 * length_hypot(&e)
        })
}

/// The refusal of faces that a strip is too small for.
pub(super) fn tall_refusal(t: &Target, o: &MapStripOptions, tall: &[Tall], what: &str) -> SohError {
    let (strip, ft) = (t.strip(), tall.iter().map(|x| x.ft).fold(0.0, js_max));
    let n = plural(tall.len() as f64, "face is", "faces are");
    if strip.kind == TrimKind::Piece {
        return refuse(what, format_args!("at this size {n} larger than {}, a piece that is laid once: up to {} ft. Lay it to fit, or take a larger piece", strip.name, short(ft)));
    }
    refuse(what, format_args!("at this size {} is {} ft high, and {n} taller, up to {} ft. With cut: true they are cut into rows as high as the strip", strip.name, short(height_at(t, o)), short(ft)))
}

pub(super) fn notes(t: &Target, o: &MapStripOptions, told: &Told) -> Vec<String> {
    let (strip, name) = (t.strip(), &t.sheet.t.name);
    let faces = plural(told.faces as f64, "face", "faces");
    if strip.kind == TrimKind::Piece {
        return vec![format!("{faces} laid on {} of {name}, once on each flat place{}.", strip.name, if o.flip { ", upside down" } else { "" })];
    }
    let known = t.sheet.px_per_ft.is_some();
    let again = if strip.plain || !known { String::new() } else { format!(", which comes again every {} ft", short(o.scale.map_or(strip.repeat, |s| t.sheet.size[0] / s.along))) };
    let again = if lay_of(t, o) == Lay::Proportions { String::new() } else { again };
    let mut out = vec![format!("{faces} laid along {} of {name}{again}{}{}.", strip.name, if o.flip { ", upside down" } else { "" }, if told.ran_on { ", on from the faces beside them" } else { "" })];
    if told.odd > 0 {
        let (h, times) = (told.odd_height, told.odd_height / strip.height);
        let far = |s: &Trim| (h / s.height).ln().abs();
        let near = t.sheet.all.iter().filter(|s| s.kind == TrimKind::Strip).min_by(|a, b| far(a).total_cmp(&far(b))).filter(|s| s.id != strip.id);
        let kept = lay_of(t, o) == Lay::Proportions;
        let drawn = if kept { "The strip is made larger or smaller to fit, evenly" } else { "The strip is stretched to fit across them, not along" };
        let round = if !kept && !strip.plain { ", so round holes turn oval. keepProportions keeps them round" } else { "" };
        let better = near.map_or(String::new(), |s| format!(" {} ({}, {} ft) is nearer in height.", s.name, s.id, short(s.height)));
        out.push(format!("{} another height than the strip: {} ft against {} ft, {} times. {drawn}{round}.{better}", plural(told.odd as f64, "face has", "faces have"), short(h), short(strip.height), short(times)));
    }
    if !told.stacked.is_empty() && !matches!(o.lay, Lay::True | Lay::Like) {
        out.push(format!("{} faces lie side by side across the strip, so each shows all of it. For one strip over them all, join them into one face first, or lay one row at a time.", told.stacked.len()));
    }
    if let Some((ft, [x, y, z], a, b)) = told.jump.filter(|_| !strip.plain) {
        let of = if a == b { format!("on part {a}") } else { format!("where part {a} meets part {b}") };
        let more = if told.jumps > 1 { format!(", and at {}", plural((told.jumps - 1) as f64, "more edge", "more edges")) } else { String::new() };
        let ft = if known || o.scale.is_some() { format!("{} ft", short(ft)) } else { "part of its width".to_owned() };
        out.push(format!("The way round isn't a whole number of repeats, so the strip jumps by {ft} {of}, at {}, {}, {} ft{more}.", short(x), short(y), short(z)));
    }
    if told.steps > 0 {
        out.push(format!("At {} the strip steps up or down, as the faces there reach unequally far across it.", plural(told.steps as f64, "edge", "edges")));
    }
    out
}

/// A stored face's UV at a place on it.
fn uv_at(f: &StripFace, uvs: &[Vec2], p: &Vec3) -> Option<Vec2> {
    let at: Vec<&Vec3> = f.corners().collect();
    let area = |t: usize| length_hypot(&cross(&sub(at[t + 1], at[t]), &sub(at[t + 2], at[t])));
    let t = (0..at.len() / 3).map(|t| t * 3).max_by(|a, b| area(*a).total_cmp(&area(*b)))?;
    let (e, g, w) = (sub(at[t + 1], at[t]), sub(at[t + 2], at[t]), sub(p, at[t]));
    let (ee, eg, gg, we, wg) = (dot(&e, &e), dot(&e, &g), dot(&g, &g), dot(&w, &e), dot(&w, &g));
    let den = ee * gg - eg * eg;
    if den <= 0.0 {
        return None;
    }
    let (r, s) = ((we * gg - wg * eg) / den, (wg * ee - we * eg) / den);
    let uv: Vec2 = std::array::from_fn(|k| uvs[t][k] + r * (uvs[t + 1][k] - uvs[t][k]) + s * (uvs[t + 2][k] - uvs[t][k]));
    uv.iter().all(|x| x.is_finite()).then_some(uv)
}

impl Op for MapToStrip {
    fn label(&self) -> String {
        "Map to strip".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, o) = (before.design(), before.companion(), &self.opts);
        let (entry, sheet) = sheet_for(d, c, &self.texture, MAP)?;
        let t = Target::find(&sheet, &self.strip, MAP)?;
        check_lay(&t, o, MAP)?;
        let sel = resolve_selection(d, &self.faces, MAP)?;
        let g = Gathered::of(d, &sel, c)?;
        let mut told = Told::default();
        let laid = g.lay(&t, &OnSheet::of(d, &sheet, &g.stored())?, o, &mut told);
        let left = skipped_note(&sel);
        if laid.is_empty() {
            let why = if g.kept > 0 { Some(pinned_note(g.kept)) } else { left };
            return Err(refuse(MAP, format_args!("the selection holds no face to lay{}", why.map_or(String::new(), |w| format!(" ({})", w.trim_end_matches('.'))))));
        }
        if !told.tall.is_empty() {
            if o.cut && t.strip().kind == TrimKind::Strip {
                let mut steps = Steps::begin(before);
                cut_rows(&mut steps, &told.tall.iter().map(|x| (x, height_at(&t, o))).collect::<Vec<_>>(), MAP)?;
                let now = steps.state().design().clone();
                let mut g = g;
                for (_, picked) in &mut g.groups {
                    *picked = pieces_of(&now, picked, &told.ways)?;
                }
                let mut told = Told::default();
                let laid = g.lay(&t, &OnSheet::of(&now, &sheet, &g.stored())?, o, &mut told);
                let mut said = notes(&t, o, &told);
                said.extend((g.kept > 0).then(|| pinned_note(g.kept)));
                said.extend(left);
                steps.run(Arc::new(PutLaid { texture: self.texture.clone(), laid, said, sources: self.sources.clone() }))?;
                return Ok(steps.finish());
            }
            return Err(tall_refusal(&t, o, &told.tall, MAP));
        }
        let mut said = notes(&t, o, &told);
        said.extend((g.kept > 0).then(|| pinned_note(g.kept)));
        said.extend(left);
        put(d, c, &entry, &sheet.t, laid, said, self.sources.as_ref())
    }
}

/// The options that maps share, from the fields of `m`.
pub(super) fn read_map_options(m: &Map, what: &str) -> Result<MapStripOptions, SohError> {
    let flag = |k: &str| Ok::<bool, SohError>(option_flag(m, k, what)?.unwrap_or(false));
    let along = field(m, "along").map(|v| <[f64; 3]>::from_value(v, "along").ok().filter(|a| length_hypot(a) > 1e-9).ok_or_else(|| refuse(what, "along is a direction [x, y, z]"))).transpose()?;
    let word = |k: &str| field(m, k).map(|v| if let Value::Str(s) = v { s.as_str() } else { "" });
    let lay = word("lay").map(|s| Lay::from_name(s).ok_or_else(|| refuse(what, "lay is 'fit', 'proportions', 'true' or 'like'"))).transpose()?;
    let from = word("from").map(|s| LayFrom::from_name(s).ok_or_else(|| refuse(what, "from is 'bottom', 'middle' or 'top'"))).transpose()?;
    // The older name of one of them.
    let kept = flag("keepProportions")?;
    if kept && lay.is_some_and(|l| l != Lay::Proportions) {
        return Err(refuse(what, "keepProportions is the same as lay: 'proportions', so give lay alone"));
    }
    let lay = if kept { Lay::Proportions } else { lay.unwrap_or(Lay::Fit) };
    let taper = word("taper").map(|s| Taper::from_name(s).ok_or_else(|| refuse(what, "taper is 'auto', 'straight' or 'both'"))).transpose()?;
    let scale = field(m, "scale").map(|v| {
        let Value::Obj(s) = v else { return None };
        let n = |k: &str| if let Some(Value::Num(x)) = field(s, k) { Some(*x).filter(|x| x.is_finite()) } else { None };
        Some(StripScale { along: n("along").filter(|x| *x > 0.0)?, across: n("across").filter(|x| *x > 0.0)?, up: n("up").unwrap_or(0.0) })
    });
    let scale = scale.map(|s| s.ok_or_else(|| refuse(what, "scale is { along, across, up? }: px to a foot along the strip and across it, and px from its bottom"))).transpose()?;
    if scale.is_some() != (lay == Lay::Like) {
        return Err(refuse(what, "lay: 'like' and scale go together, as placementOf gives them"));
    }
    Ok(MapStripOptions { scale, taper: taper.unwrap_or(Taper::Auto), flip: flag("flip")?, turn: flag("turn")?, along, lay, from: from.unwrap_or(LayFrom::Bottom), cut: flag("cut")? })
}

impl FromValue for MapStripOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(m) = v else { return Err(refuse(MAP, "the options are { flip?, turn?, along?, lay?, from?, cut? }")) };
        read_map_options(m, MAP)
    }
}

// ------------------------------------------------------------------ snapToStrip

/// snapToStrip(target, texture, strip): the UV islands of the target (faces, islands by id, or the faces of corners) moved onto the strip,
/// each made larger or smaller evenly until it fills the strip from side to side, as one step. Nothing in them turns or stretches. An
/// island with a pinned corner stays.
#[derive(Clone)]
pub struct SnapToStrip {
    pub target: UvTarget,
    pub texture: Text,
    pub strip: Text,
}

impl SnapToStrip {
    /// How much wider than high one step of U is than one of V where an island lies now, in feet of the strip it is on, or in px of its
    /// picture.
    fn shape(&self, d: &Arc<Design>, entry: &Arc<SurfaceEntry>, mesh: &Arc<Mesh>, face: u32, uvs: &[Vec2]) -> Result<f64, SohError> {
        let slot = u16::from(slot_of_face((mesh, face))?);
        let of = entry.textures.iter().find(|x| x.place.is_some_and(|p| p.slot == slot && p.rect.is_none()));
        if let Some(own) = of.and_then(|x| Trims::of(d, entry, &x.id).ok()) {
            if let Some(s) = own.on(uvs.iter()).map(|on| &own.all[on.at]) {
                return Ok(s.repeat / (s.height * own.size[1] / s.rect[3]));
            }
        }
        image_aspect(d, (mesh, face))
    }
}

impl Op for SnapToStrip {
    fn label(&self) -> String {
        "Snap to strip".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        let (entry, sheet) = sheet_for(d, c, &self.texture, SNAP)?;
        let t = Target::find(&sheet, &self.strip, SNAP)?;
        let ([v0, v1], [left, right]) = (sheet.inner_v(t.at), sheet.inner_u(t.at));
        let mut laid = vec![];
        let (mut kept, mut flat, mut islands) = (0, 0, 0);
        let mut sel = vec![];
        for p in picked_corners(d, c, &self.target, UvLayer::Base, SNAP, None)? {
            let m = MeshSelection { picked: p.corners.keys().copied().collect(), ..p.m };
            let (mut free, held) = free_faces(&m, c)?;
            free.sort_unstable();
            kept += held;
            let m = MeshSelection { picked: free, ..m };
            let groups = islands_of(std::slice::from_ref(&m), UvLayer::Base, seams_of(c), &IslandsOfO { groups_only: Some(true), join_cleared: None })?;
            for group in groups.into_iter().flat_map(|x| x.groups) {
                let its: Vec<(u32, Vec<Vec2>)> = group.iter().map(|f| (*f, uvs_on(&m.faces, *f, UvLayer::Base))).collect();
                let every: Vec<Vec2> = its.iter().flat_map(|x| x.1.iter().copied()).collect();
                let [u0, low, u1, high] = extent_of(every.iter().copied());
                // One with no height fills nothing, however large it is made (a flat color's).
                if !(high - low > 1e-9 && u0.is_finite()) {
                    flat += its.len();
                    continue;
                }
                // Feet of the strip for a step of V now.
                let k = t.strip().height / (high - low);
                let wide = self.shape(d, &entry, &m.faces, group[0], &every)? * k / t.strip().repeat;
                let (mut fit, mut from) = (1.0, 0.0);
                if t.strip().kind == TrimKind::Piece {
                    // A piece ends at its sides too: the island is as large as fits it both ways, in its middle.
                    fit = js_min(1.0, (right - left) / js_max((u1 - u0) * wide, 1e-12));
                    from = (left + right - (u1 - u0) * wide * fit) / 2.0;
                }
                let up = (v1 - v0) * (1.0 - fit) / 2.0;
                let to = |p: &Vec2| [from + (p[0] - u0) * wide * fit, v0 + up + (v1 - v0) * fit * ((p[1] - low) / (high - low))];
                islands += 1;
                laid.extend(its.iter().map(|(face, uvs)| WriteFacesChange {
                    at: FaceAt { part: m.part, state: m.state, face: *face, f: MeshFace { mesh: m.faces.clone(), face: *face } },
                    slot: None,
                    uvs: Some(uvs.iter().map(to).collect()),
                }));
            }
            sel.push(m);
        }
        let flat = (flat > 0).then(|| format!("{} no height in UV, so there is nothing to fit to the strip. Map {} to it instead.", plural(flat as f64, "face has", "faces have"), if flat == 1 { "it" } else { "them" }));
        if laid.is_empty() {
            let why = if kept > 0 { Some(pinned_note(kept)) } else { flat };
            return Err(refuse(SNAP, format_args!("the target holds no island to move{}", why.map_or(String::new(), |w| format!(" ({})", w.trim_end_matches('.'))))));
        }
        let mut notes = vec![format!("{} on {} of {} now, each as wide as its shape makes it.", plural(f64::from(islands), "UV island lies", "UV islands lie"), t.strip().name, sheet.t.name)];
        notes.extend((kept > 0).then(|| pinned_note(kept)));
        notes.extend(flat);
        notes.extend(skipped_note(&sel));
        put(d, c, &entry, &sheet.t, laid, notes, None)
    }
}

#[cfg(test)]
mod tests {
    use super::super::trim::tests::recipe;
    use super::super::trim::trim_layout;
    use super::*;
    use crate::companion::surface_sheets::{Recipe, TrimRecipe};
    use crate::companion::{Blend, Depth, LayerKind, PaintLayer, PaintStack, SurfaceTexture, TexturePlace, TextureSource};
    use crate::format::header::Stored;
    use crate::format::part_types::MESH;
    use crate::format::parts::{Part, PartBody};
    use crate::given::{FacesOrAll, OrAuto};
    use crate::mesh::MeshBuilder;
    use crate::model::edit::{run, Edit};
    use crate::model::testing::{design, mesh_of, plain};
    use crate::texture::image::{Image, PngOptions};
    use crate::texture::slots::with_slots;

    /// A wall from x0 to x1, z0 to z1, seen from -y, as two loose triangles.
    fn wall(id: u16, [x0, x1]: Vec2, [z0, z1]: Vec2) -> Arc<Part> {
        let mut b = MeshBuilder::new(2, 2);
        for t in [[[x0, z0], [x0, z1], [x1, z1]], [[x1, z1], [x1, z0], [x0, z0]]] {
            t.iter().for_each(|[x, z]| b.corner([*x, 0.0, *z], [0.0, -1.0, 0.0], [0.0, 0.0], &[0]));
            b.face(1, &[0], &[], None);
        }
        Arc::new(plain(id, MESH, 0x11, PartBody::List { mesh: b.finish(None), suffix: [].into() }))
    }

    /// These parts and a trim sheet on slot 3.
    fn ship(parts: Vec<Arc<Part>>, r: &TrimRecipe) -> State {
        let l = trim_layout(r, r.px_per_ft).unwrap();
        let png = Image::new(f64::from(l.size[0]), f64::from(l.size[1]), None).unwrap().to_png(&PngOptions::default()).unwrap();
        let d = with_slots(&design(parts), |s| s[3].image = Some(Stored::new(&png))).unwrap();
        let layer = PaintLayer {
            id: "layer-1".into(), name: "Strips".into(), kind: LayerKind::Strips, visible: true, opacity: 1.0, blend: Blend::Normal, mask: None,
            file: None, sha256: None, fill: None, recipe: Some(Recipe::Strips(r.clone())), extra: None,
        };
        let stack = PaintStack { size: l.size, layers: vec![layer], committed: None, planned_bytes: None, as_read: None, extra: None };
        let t = SurfaceTexture {
            id: "tex-1".into(), name: "Kit".into(), source: TextureSource::Stack("stack-1".into()), depth: Depth::Auto, dither: false, repeats: true, place: Some(TexturePlace { slot: 3, rect: None }),
            crop: None, source_hash: None, pictures: None, from: None, trim: None, game: None, no_source: false, extra: None,
        };
        let surface = SurfaceEntry { textures: Arc::new(vec![t]), stacks: Some(Arc::new([(Text::from("stack-1"), Arc::new(stack))].into_iter().collect())), ..SurfaceEntry::default() };
        State::new(d, Arc::new(Companion { surface: Some(Arc::new(surface)), ..Companion::default() }))
    }

    fn map(s: &State, parts: &[u16], opts: MapStripOptions) -> (State, Vec<String>) {
        let faces = parts.iter().map(|id| UvSelection { part: PartId(*id), faces: FacesOrAll::These(vec![0]), state: None, include: None, fault: None }).collect();
        let e = Edit::internal(Arc::new(MapToStrip { faces, texture: "tex-1".into(), strip: "strip-1".into(), opts, sources: None }));
        let done = run(&e, s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message));
        (done.state, done.told.notes)
    }

    /// The U and V of a part at a place.
    fn at(s: &State, part: u16, x: f64, z: f64) -> Vec2 {
        let m = mesh_of(s.design().parts.held(PartId(part)).unwrap());
        let c = (0..m.corners_len() as u32).find(|c| *m.shape.pos.view().at(*c) == [x, 0.0, z]).unwrap();
        m.uv.at(c)
    }

    #[test]
    fn a_wall_of_several_parts_runs_on_and_a_face_laid_later_joins_it() {
        let r = recipe(&[(2.5, Some(0.5)), (5.0, None)], OrAuto::Auto);
        let s = ship(vec![wall(1, [0.0, 3.0], [0.0, 2.5]), wall(2, [3.0, 7.2], [0.0, 2.5]), wall(3, [7.2, 9.0], [0.0, 2.5])], &r);
        let l = trim_layout(&r, 32.0).unwrap();
        let (row, near) = (l.rows.values().next().copied().unwrap(), |a: Vec2, b: Vec2| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5);
        // One stored face named takes the whole face along.
        let (s, notes) = map(&s, &[1, 2], MapStripOptions::default());
        let [v0, v1] = row.v(l.size[1]);
        assert!(notes[0].starts_with("2 faces"), "{notes:?}");
        assert!(near(at(&s, 1, 3.0, 0.0), at(&s, 2, 3.0, 0.0)) && near(at(&s, 1, 3.0, 2.5), at(&s, 2, 3.0, 2.5)));
        assert!((at(&s, 1, 0.0, 0.0)[1] - v0).abs() < 1e-5 && (at(&s, 1, 0.0, 2.5)[1] - v1).abs() < 1e-5, "its top is up");
        assert!(((at(&s, 2, 7.2, 0.0)[0] - at(&s, 1, 0.0, 0.0)[0]).abs() - 7.2 / row.repeat_ft).abs() < 1e-5);
        let (s, _) = map(&s, &[3], MapStripOptions::default());
        assert!(near(at(&s, 2, 7.2, 0.0), at(&s, 3, 7.2, 0.0)) && near(at(&s, 2, 7.2, 2.5), at(&s, 3, 7.2, 2.5)));
    }

    #[test]
    fn a_face_twice_as_high_is_told_and_keeps_its_proportions_when_asked() {
        let r = recipe(&[(2.5, Some(0.5)), (5.0, None)], OrAuto::Auto);
        let s = ship(vec![wall(1, [0.0, 4.0], [0.0, 5.0])], &r);
        let wide = |s: &State| (at(s, 1, 4.0, 0.0)[0] - at(s, 1, 0.0, 0.0)[0]).abs();
        let along = Some([1.0, 0.0, 0.0]);
        let (plain, notes) = map(&s, &[1], MapStripOptions { along, ..MapStripOptions::default() });
        assert!(notes.iter().any(|n| n.contains("strip-2") && n.contains("keepProportions")), "{notes:?}");
        let (kept, _) = map(&s, &[1], MapStripOptions { along, lay: Lay::Proportions, ..MapStripOptions::default() });
        assert!((wide(&plain) - 2.0 * wide(&kept)).abs() < 1e-5);
        // Upside down is half round, never a mirror image.
        let (over, _) = map(&s, &[1], MapStripOptions { along, flip: true, ..MapStripOptions::default() });
        let way = |s: &State| [at(s, 1, 4.0, 0.0)[0] > at(s, 1, 0.0, 0.0)[0], at(s, 1, 0.0, 5.0)[1] > at(s, 1, 0.0, 0.0)[1]];
        assert_eq!((way(&plain), way(&over)), ([true, true], [false, false]));
    }

    // ------------------------------------------------------------------ the picture's strips

    use super::super::bands::{placement_of, strips_of_faces, trim_of};
    use super::super::best::{best_strips, strip_run, BestOptions, MapToBest};
    use super::super::picture_bands::{RefitStrip, SetTrimBands, Was};
    use crate::companion::surface_trim::{TrimBand, TrimBands, TrimBox};
    use crate::given::StateOrAll;

    /// A part of flat faces, each an outline that starts at a corner it can be fanned from, seen from where it runs counterclockwise and stored clockwise, as the game winds.
    fn faces(id: u16, outlines: &[&[Vec3]]) -> Arc<Part> {
        let mut b = MeshBuilder::new(8, 8);
        for l in outlines {
            let n = cross(&sub(&l[1], &l[0]), &sub(&l[2], &l[0]));
            let n = scale(&n, 1.0 / length_hypot(&n));
            (1..l.len() - 1).for_each(|k| [l[0], l[k + 1], l[k]].iter().for_each(|p| b.corner(*p, n, [0.0, 0.0], &[0])));
            b.face(3, &[0], &[], None);
        }
        Arc::new(plain(id, MESH, 0x11, PartBody::List { mesh: b.finish(None), suffix: [].into() }))
    }

    /// Strips of 256, 128 and 64 px on a picture of 256 x 512 at 32 px a foot, so 8, 4 and 2 ft high, and a vent of 2 x 2 ft.
    fn marked() -> TrimBands {
        let band = |n: u16, top, bottom| TrimBand { id: format!("band-{n}").into(), name: format!("Strip {n}").into(), top, bottom };
        let vent = TrimBox { id: "box-4".into(), name: "Vent".into(), rect: [96, 448, 64, 64] };
        TrimBands { size: [256, 512], px_per_ft: Some(32.0), bands: vec![band(1, 0, 256), band(2, 256, 384), band(3, 384, 448)], boxes: vec![vent] }
    }

    /// These parts and a finished picture on slot 3.
    fn pictured(parts: Vec<Arc<Part>>, trim: Option<TrimBands>) -> State {
        let png = Image::new(256.0, 512.0, None).unwrap().to_png(&PngOptions::default()).unwrap();
        let d = with_slots(&design(parts), |s| s[3].image = Some(Stored::new(&png))).unwrap();
        let t = SurfaceTexture {
            id: "tex-1".into(), name: "Kit".into(), source: TextureSource::Slot(3), depth: Depth::Auto, dither: false, repeats: true, place: Some(TexturePlace { slot: 3, rect: None }),
            crop: None, source_hash: None, pictures: None, from: None, trim: trim.map(Arc::new), game: None, no_source: false, extra: None,
        };
        let surface = SurfaceEntry { textures: Arc::new(vec![t]), ..SurfaceEntry::default() };
        State::new(d, Arc::new(Companion { surface: Some(Arc::new(surface)), ..Companion::default() }))
    }

    fn picks(parts: &[u16]) -> Vec<UvSelection> {
        parts.iter().map(|id| UvSelection { part: PartId(*id), faces: FacesOrAll::All, state: None, include: Some(UvSelectionInclude::All), fault: None }).collect()
    }

    fn step(s: &State, op: Arc<dyn Op>) -> Result<(State, Vec<String>), String> {
        run(&Edit::internal(op), s, &mut Cx::default()).map(|x| (x.state, x.told.notes)).map_err(|e| e.message)
    }

    fn on(s: &State, parts: &[u16], strip: &str, opts: MapStripOptions) -> Result<(State, Vec<String>), String> {
        step(s, Arc::new(MapToStrip { faces: picks(parts), texture: "tex-1".into(), strip: strip.into(), opts, sources: None }))
    }

    const EVEN: MapStripOptions = MapStripOptions { flip: false, turn: false, along: None, lay: Lay::Proportions, from: LayFrom::Bottom, cut: false, taper: Taper::Auto, scale: None };

    fn mesh_at(s: &State, part: u16) -> Arc<Mesh> {
        mesh_of(s.design().parts.held(PartId(part)).unwrap()).clone()
    }

    /// The px a foot along and across the strip of each face, by its largest triangle, and how far from square to each other they are.
    fn scales(s: &State, part: u16, size: Vec2) -> Vec<[f64; 3]> {
        let m = mesh_at(s, part);
        let one = |f: u32| {
            let uvs = uvs_on(&m, f, UvLayer::Base);
            let [u, v] = super::super::bands::growth(&StripFace::new(&m, vec![f]), &uvs).unwrap();
            [length_hypot(&u) * size[0], length_hypot(&v) * size[1], (dot(&u, &v) / length_hypot(&u) / length_hypot(&v)).abs()]
        };
        (0..m.faces()).map(one).collect()
    }

    /// The V of a part's corners at a place.
    fn v_at(s: &State, part: u16, p: Vec3) -> f64 {
        let m = mesh_at(s, part);
        let near = |c: &u32| length_hypot(&sub(m.shape.pos.view().at(*c), &p)) < 1e-4;
        m.uv.at((0..m.corners_len() as u32).find(near).unwrap())[1]
    }

    const PX: Vec2 = [256.0, 512.0];

    #[test]
    fn a_square_stays_square_on_a_tall_wall_and_the_strip_stays_inside_its_edges() {
        for (s, strip, size) in [
            (pictured(vec![faces(1, &[&[[0.0, 0.0, 0.0], [9.0, 0.0, 0.0], [9.0, 0.0, 12.0], [0.0, 0.0, 12.0]]])], Some(marked())), "band-2", PX),
            (ship(vec![faces(1, &[&[[0.0, 0.0, 0.0], [9.0, 0.0, 0.0], [9.0, 0.0, 12.0], [0.0, 0.0, 12.0]]])], &recipe(&[(2.5, Some(0.5)), (5.0, None)], OrAuto::Auto)), "strip-1", [0.0; 2]),
        ] {
            let (s, _) = on(&s, &[1], strip, EVEN).unwrap();
            // A drawn sheet is as wide as it covers in feet and as high as its strip.
            let size = if size[0] > 0.0 { size } else {
                let r = recipe(&[(2.5, Some(0.5)), (5.0, None)], OrAuto::Auto);
                let l = trim_layout(&r, 32.0).unwrap();
                let row = l.rows.values().next().unwrap();
                [row.repeat_ft, 2.5 * f64::from(l.size[1]) / f64::from(row.h)]
            };
            let [along, across, skew] = scales(&s, 1, size)[0];
            assert!((along / across - 1.0).abs() < 0.02 && skew < 1e-3, "{strip}: {along} {across} {skew}");
        }
        // Wider than high, as a face by itself takes the strip along its longest side.
        let s = pictured(vec![faces(1, &[&[[0.0, 0.0, 0.0], [14.0, 0.0, 0.0], [14.0, 0.0, 12.0], [0.0, 0.0, 12.0]]])], Some(marked()));
        let (s, _) = on(&s, &[1], "band-2", EVEN).unwrap();
        // Rows 256 to 384 of 512, half a texel in.
        assert!((v_at(&s, 1, [0.0, 0.0, 0.0]) - (0.25 + 0.5 / 512.0)).abs() < 1e-6 && (v_at(&s, 1, [0.0, 0.0, 12.0]) - (0.5 - 0.5 / 512.0)).abs() < 1e-6);
    }

    #[test]
    fn a_strip_goes_straight_on_a_face_that_tapers_much_and_along_both_sides_of_one_that_hardly_does() {
        let nose = |high: f64| pictured(vec![faces(1, &[&[[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, high], [0.0, 0.0, 4.0]]])], Some(marked()));
        let (s, _) = on(&nose(1.0), &[1], "band-2", EVEN).unwrap();
        let [along, across, skew] = scales(&s, 1, PX)[0];
        assert!((along / across - 1.0).abs() < 0.02 && skew < 1e-3, "{along} {across} {skew}");
        // Straight along the longer side, the slanted one, whose ends show one row.
        assert!((v_at(&s, 1, [0.0, 0.0, 4.0]) - v_at(&s, 1, [10.0, 0.0, 1.0])).abs() < 1e-4);
        let ends = [0.25 + 0.5 / 512.0, 0.5 - 0.5 / 512.0];
        let edges = |s: &State, high: f64| [v_at(s, 1, [0.0, 0.0, 0.0]), v_at(s, 1, [10.0, 0.0, 0.0]), v_at(s, 1, [0.0, 0.0, 4.0]), v_at(s, 1, [10.0, 0.0, high])];
        let both = |v: [f64; 4]| v.iter().zip([ends[0], ends[0], ends[1], ends[1]]).all(|(a, b)| (a - b).abs() < 1e-5);
        let (slight, _) = on(&nose(3.7), &[1], "band-2", EVEN).unwrap();
        assert!(both(edges(&slight, 3.7)), "{:?}", edges(&slight, 3.7));
        // By hand, either way.
        let (asked, _) = on(&nose(1.0), &[1], "band-2", MapStripOptions { taper: Taper::Both, ..EVEN }).unwrap();
        assert!(both(edges(&asked, 1.0)));
        let (straight, _) = on(&nose(3.7), &[1], "band-2", MapStripOptions { taper: Taper::Straight, ..EVEN }).unwrap();
        assert!(!both(edges(&straight, 3.7)));
    }

    /// A row round a cone, its faces 3 ft high: joined at every edge but the last, and nowhere more than a little off square.
    #[test]
    fn a_row_round_a_loft_runs_on_and_stays_square() {
        let p = |k: usize, r: f64, z: f64| {
            let a = k as f64 * std::f64::consts::TAU / 16.0;
            [r * a.cos(), r * a.sin(), z]
        };
        let rows: Vec<Vec<Vec3>> = (0..12).map(|k| vec![p(k, 10.0, 0.0), p(k + 1, 10.0, 0.0), p(k + 1, 9.4, 3.0), p(k, 9.4, 3.0)]).collect();
        let s = pictured(vec![faces(1, &rows.iter().map(|l| &l[..]).collect::<Vec<_>>())], Some(marked()));
        let (s, notes) = on(&s, &[1], "band-2", EVEN).unwrap();
        for [along, across, skew] in scales(&s, 1, PX) {
            assert!((along / across - 1.0).abs() < 0.08 && skew < 0.08, "{along} {across} {skew}");
        }
        let m = mesh_at(&s, 1);
        let uv = |f: u32, p: &Vec3| m.corners(f).find(|c| length_hypot(&sub(m.shape.pos.view().at(*c), p)) < 1e-4).map(|c| m.uv.at(c)).unwrap();
        for k in 0..11 {
            for q in [p(k + 1, 10.0, 0.0), p(k + 1, 9.4, 3.0)] {
                let (a, b) = (uv(k as u32, &q), uv(k as u32 + 1, &q));
                assert!((a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5, "edge {k}: {a:?} {b:?} {notes:?}");
            }
        }
    }

    /// A closed tube of three rows with its caps in one pick: every strake lies along it at its own width, none by another's size.
    #[test]
    fn a_whole_hull_in_one_map_lies_strake_by_strake() {
        let p = |k: usize, r: f64, y: f64| {
            let a = k as f64 * std::f64::consts::TAU / 16.0;
            [r * a.cos(), y, r * a.sin()]
        };
        let rings = [(4.0, 0.0), (5.0, 12.0), (4.3, 24.0), (2.2, 32.0)];
        let mut l: Vec<Vec<Vec3>> = rings.windows(2).flat_map(|w| (0..16).map(move |k| vec![p(k, w[0].0, w[0].1), p(k, w[1].0, w[1].1), p(k + 1, w[1].0, w[1].1), p(k + 1, w[0].0, w[0].1)])).collect();
        l.push((0..16).map(|k| p(k, 4.0, 0.0)).collect());
        l.push((0..16).rev().map(|k| p(k, 2.2, 32.0)).collect());
        let s = pictured(vec![faces(1, &l.iter().map(|l| &l[..]).collect::<Vec<_>>())], Some(marked()));
        let (s, _) = on(&s, &[1], "band-2", EVEN).unwrap();
        for (i, [along, across, skew]) in scales(&s, 1, PX).into_iter().take(48).enumerate() {
            assert!((along / across - 1.0).abs() < 0.25 && skew < 0.25 && along > 40.0, "{i}: {along} {across} {skew}");
        }
        // Pick Run takes a strake from end to end, over the ring where it is widest.
        for f in [0, 16, 32, 20] {
            let run = strip_run(s.design(), s.companion(), &[UvSelection { faces: FacesOrAll::These(vec![f]), ..picks(&[1]).remove(0) }]).unwrap();
            assert!(matches!(&run[0].faces, FacesOrAll::These(l) if *l == [f % 16, f % 16 + 16, f % 16 + 32]), "{f}: {:?}", run[0].faces);
        }
    }

    /// Four mitered pieces round an opening, as a loop in one pick: each runs along its long side, and the strip's top is outward all the way.
    #[test]
    fn a_mitered_frame_turns_its_corners() {
        let (o, i) = ([[0.0, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 0.0, 6.0], [0.0, 0.0, 6.0]], [[1.0, 0.0, 1.0], [7.0, 0.0, 1.0], [7.0, 0.0, 5.0], [1.0, 0.0, 5.0]]);
        let pieces: Vec<[Vec3; 4]> = (0..4).map(|k| [o[k], o[(k + 1) % 4], i[(k + 1) % 4], i[k]]).collect();
        let part = || faces(1, &pieces.iter().map(|l| &l[..]).collect::<Vec<_>>());
        let drawn = recipe(&[(2.5, Some(0.5)), (5.0, None)], OrAuto::Auto);
        for (s, strip) in [(pictured(vec![part()], Some(marked())), "band-3"), (ship(vec![part()], &drawn), "strip-1")] {
            for lay in [Lay::Proportions, Lay::Fit] {
                let (s, notes) = on(&s, &[1], strip, MapStripOptions { lay, ..EVEN }).unwrap();
                let inside = i.map(|p| v_at(&s, 1, p));
                let outside = o.map(|p| v_at(&s, 1, p));
                let same = |l: &[f64; 4]| l.iter().all(|v| (v - l[0]).abs() < 1e-5);
                assert!(same(&inside) && same(&outside) && outside[0] > inside[0], "{strip} {inside:?} {outside:?} {notes:?}");
                assert!(notes.iter().all(|n| !n.contains("jumps") || strip == "band-3"), "{notes:?}");
            }
        }
    }

    #[test]
    fn at_true_size_a_taller_face_is_refused_with_both_heights_and_cut_on_a_yes() {
        let wall = || faces(1, &[&[[0.0, 0.0, 0.0], [12.0, 0.0, 0.0], [12.0, 0.0, 10.0], [0.0, 0.0, 10.0]]]);
        let s = pictured(vec![wall(), faces(2, &[&[[20.0, 0.0, 0.0], [29.0, 0.0, 0.0], [29.0, 0.0, 3.0], [20.0, 0.0, 3.0]]])], Some(marked()));
        let o = MapStripOptions { lay: Lay::True, ..EVEN };
        let why = on(&s, &[1, 2], "band-2", o).err().unwrap();
        assert!(why.contains("4 ft") && why.contains("10 ft"), "{why}");
        let tall = too_tall(s.design(), s.companion(), &picks(&[1, 2]), &"tex-1".into(), &"band-2".into(), &o).unwrap();
        assert_eq!((tall.strip_ft, tall.tallest_ft, tall.faces.len(), tall.faces[0].part), (4.0, 10.0, 1, PartId(1)));
        let (cut, _) = on(&s, &[1, 2], "band-2", MapStripOptions { cut: true, ..o }).unwrap();
        let m = mesh_at(&cut, 1);
        let all: Vec<u32> = (0..m.faces()).collect();
        assert_eq!(by_number(&m, &all).len(), 3);
        for part in [1, 2] {
            for [along, across, _] in scales(&cut, part, PX) {
                assert!((along - 32.0).abs() < 0.2 && (across - 32.0).abs() < 0.26, "{along} {across}");
            }
        }
        // A narrow panel as high as the strip takes it level; one that is as wide as the strip is high takes it upward.
        let s = pictured(vec![faces(1, &[&[[0.0, 0.0, 0.0], [1.5, 0.0, 0.0], [1.5, 0.0, 4.0], [0.0, 0.0, 4.0]]]), faces(2, &[&[[9.0, 0.0, 0.0], [12.6, 0.0, 0.0], [12.6, 0.0, 9.0], [9.0, 0.0, 9.0]]])], Some(marked()));
        let (s, _) = on(&s, &[1, 2], "band-2", EVEN).unwrap();
        let level = |part, x: f64, high: f64| (v_at(&s, part, [x, 0.0, 0.0]) - v_at(&s, part, [x, 0.0, high])).abs() > 0.2;
        assert_eq!([level(1, 0.0, 4.0), level(2, 9.0, 9.0)], [true, false]);
        // One that is about square takes it level.
        let square = pictured(vec![faces(1, &[&[[8.0, 0.0, 0.0], [8.0, 0.0, 8.2], [0.0, 0.0, 8.2], [0.0, 0.0, 0.0]]])], Some(marked()));
        let (square, _) = on(&square, &[1], "band-3", EVEN).unwrap();
        assert!((v_at(&square, 1, [0.0, 0.0, 0.0]) - v_at(&square, 1, [8.0, 0.0, 0.0])).abs() < 1e-5);
        // The lower face shows the strip from its bottom.
        assert!((v_at(&cut, 2, [20.0, 0.0, 3.0]) - (0.25 + 96.0 / 512.0)).abs() < 1e-5);
    }

    #[test]
    fn a_piece_is_laid_once_on_each_flat_place_and_never_past_its_edges() {
        // Two faces of one plane, and one round the corner.
        let s = pictured(vec![faces(1, &[&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [1.0, 0.0, 3.0], [0.0, 0.0, 3.0]], &[[1.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 0.0, 3.0], [1.0, 0.0, 3.0]], &[[3.0, 0.0, 0.0], [3.0, 2.0, 0.0], [3.0, 2.0, 3.0], [3.0, 0.0, 3.0]]])], Some(marked()));
        for lay in [Lay::Fit, Lay::Proportions] {
            let (s, _) = on(&s, &[1], "box-4", MapStripOptions { lay, ..EVEN }).unwrap();
            let m = mesh_at(&s, 1);
            let uvs: Vec<Vec2> = (0..m.corners_len() as u32).map(|c| m.uv.at(c)).collect();
            assert!(uvs.iter().all(|[u, v]| (96.0 / 256.0..=160.0 / 256.0).contains(u) && (0.0..=64.0 / 512.0).contains(v)), "{uvs:?}");
            // One picture over the first two.
            let shared = |f: u32| m.corners(f).find(|c| length_hypot(&sub(m.shape.pos.view().at(*c), &[1.0, 0.0, 3.0])) < 1e-6).map(|c| m.uv.at(c)[0]).unwrap();
            assert!((shared(0) - shared(1)).abs() < 1e-6);
        }
    }

    /// The pieces over and under an opening carry the wall's level on, and the message is of the one size they all have.
    #[test]
    fn a_wall_round_an_opening_lies_at_one_level() {
        let w = |x0: f64, x1: f64, z0: f64, z1: f64| [[x0, 0.0, z0], [x1, 0.0, z0], [x1, 0.0, z1], [x0, 0.0, z1]];
        let wall = [w(0.0, 9.0, 0.0, 8.0), w(9.0, 15.0, 0.0, 2.0), w(9.0, 15.0, 6.0, 8.0), w(15.0, 24.0, 0.0, 8.0)];
        let s = pictured(vec![faces(1, &wall.iter().map(|l| &l[..]).collect::<Vec<_>>())], Some(marked()));
        let (laid, notes) = on(&s, &[1], "band-1", EVEN).unwrap();
        for ([_, _, z], v) in [[9.0, 0.0, 0.0], [9.0, 0.0, 2.0], [9.0, 0.0, 6.0], [15.0, 0.0, 6.0], [15.0, 0.0, 8.0]].map(|p| (p, v_at(&laid, 1, p))) {
            assert!((v - (0.5 + z / 16.0)).abs() < 1.1 / 512.0, "{z}: {v}");
        }
        let m = mesh_at(&laid, 1);
        let over = m.corners(2).map(|c| m.uv.at(c)[1]).fold(1.0, js_min);
        assert!(over > 0.8, "the piece over the opening shows the strip's top: {over}");
        assert!(notes.iter().all(|n| !n.contains("another height") && !n.contains("side by side") && !n.contains("steps")), "{notes:?}");
        // And they are one run, from whichever one begins.
        for f in [0, 1, 2] {
            let run = strip_run(s.design(), s.companion(), &[UvSelection { faces: FacesOrAll::These(vec![f]), ..picks(&[1]).remove(0) }]).unwrap();
            assert!(matches!(&run[0].faces, FacesOrAll::These(l) if l.len() == 4), "{f}");
        }
    }

    /// Of one face, as a room's wall is stored: the lintel is no lower side to follow, nor is a window's.
    #[test]
    fn a_wall_with_a_doorway_or_a_window_in_it_lies_straight() {
        let door: &[Vec3] = &[[0.0, 0.0, 6.0], [0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [6.0, 0.0, 6.0]];
        let (over, right): (&[Vec3], &[Vec3]) = (&[[0.0, 0.0, 6.0], [16.0, 0.0, 6.0], [16.0, 0.0, 8.0], [0.0, 0.0, 8.0]], &[[10.0, 0.0, 0.0], [16.0, 0.0, 0.0], [16.0, 0.0, 6.0], [10.0, 0.0, 6.0]]);
        let sill: &[Vec3] = &[[6.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 2.0], [6.0, 0.0, 2.0]];
        for outlines in [vec![door, over, right], vec![door, over, right, sill]] {
            let part = faces(1, &outlines);
            // One face with all their triangles.
            let m = mesh_of(&part);
            let mut b = MeshBuilder::new(8, 1);
            m.corners(0).chain((1..m.faces()).flat_map(|f| m.corners(f))).for_each(|c| b.corner(*m.shape.pos.view().at(c), *m.nrm.view().at(c), [0.0, 0.0], &[0]));
            b.face(3, &[0], &[], None);
            let s = pictured(vec![Arc::new(plain(1, MESH, 0x11, PartBody::List { mesh: b.finish(None), suffix: [].into() }))], Some(marked()));
            for taper in [Taper::Auto, Taper::Both] {
                let (s, _) = on(&s, &[1], "band-1", MapStripOptions { taper, ..EVEN }).unwrap();
                for p in [[0.0, 0.0, 0.0], [6.0, 0.0, 0.0], [6.0, 0.0, 6.0], [10.0, 0.0, 6.0], [16.0, 0.0, 6.0], [16.0, 0.0, 8.0]] {
                    let v = v_at(&s, 1, p);
                    assert!((v - (0.5 + p[2] / 16.0)).abs() < 1.1 / 512.0, "{p:?}: {v}");
                }
            }
        }
    }

    /// An opening as high as the wall leaves two faces that meet nowhere. In a room the strip is on the second where it would be with the wall between; other parts begin anew, as before.
    #[test]
    fn a_rooms_wall_goes_on_beyond_an_opening_of_its_whole_height() {
        let w = |x0: f64, x1: f64| [[x0, 0.0, 0.0], [x1, 0.0, 0.0], [x1, 0.0, 8.0], [x0, 0.0, 8.0]];
        let part = faces(1, &[&w(0.0, 9.0), &w(14.0, 24.0), &w(27.0, 30.0)]);
        let as_type = |ty: u8| Arc::new(plain(1, ty, 0x11, part.body.clone()));
        let u_at = |s: &State, x: f64| {
            let m = mesh_at(s, 1);
            let c = (0..m.corners_len() as u32).find(|c| length_hypot(&sub(m.shape.pos.view().at(*c), &[x, 0.0, 0.0])) < 1e-6).unwrap();
            m.uv.at(c)[0]
        };
        // 256 px at 32 a foot: once every 8 ft.
        for lay in [Lay::Proportions, Lay::Fit, Lay::True] {
            let (s, _) = on(&pictured(vec![as_type(ROOM)], Some(marked())), &[1], "band-1", MapStripOptions { lay, ..EVEN }).unwrap();
            for [p, q] in [[0.0, 9.0], [9.0, 14.0], [24.0, 27.0]] {
                assert!(((u_at(&s, q) - u_at(&s, p)).abs() - (q - p) / 8.0).abs() < 1e-4, "{} {p} to {q}: {} {}", lay.name(), u_at(&s, p), u_at(&s, q));
            }
        }
        let (s, _) = on(&pictured(vec![as_type(MESH)], Some(marked())), &[1], "band-1", EVEN).unwrap();
        assert!((u_at(&s, 14.0) - u_at(&s, 0.0)).abs() < 1e-5);
    }

    /// Rooms as Drydock makes them, with the trim sheet on slot 3.
    fn with_sheet(edits: &str) -> State {
        use crate::interior::proof::{after, edits_of, empty_ship};
        let s = after(&empty_ship().unwrap(), edits_of(edits)).unwrap_or_else(|e| panic!("{}", e.message));
        let sheet = pictured(vec![], Some(marked()));
        let image = sheet.design().head.header.slots[3].image.clone();
        State::new(with_slots(s.design(), |s| s[3].image = image).unwrap(), Arc::new(Companion { surface: sheet.companion().surface.clone(), ..(**s.companion()).clone() }))
    }

    /// The upright faces of a ship's Room parts.
    fn walls_of(s: &State) -> Vec<UvSelection> {
        let rooms = s.design().parts.iter().filter(|p| p.ty == ROOM);
        rooms.map(|p| {
            let m = mesh_of(p);
            let list = (0..m.faces()).filter(|f| face_geom((m, *f)).normal[2].abs() < 0.3).collect();
            UvSelection { part: p.id, faces: FacesOrAll::These(list), state: None, include: Some(UvSelectionInclude::All), fault: None }
        }).collect()
    }

    /// Each place at the walls' foot or head with the U and V that the faces there have.
    fn at_places(s: &State) -> Vec<(Vec3, Vec<Vec2>)> {
        let mut out: Vec<(Vec3, Vec<Vec2>)> = vec![];
        for x in walls_of(s) {
            let (m, FacesOrAll::These(l)) = (mesh_at(s, x.part.0), &x.faces) else { continue };
            for c in l.iter().flat_map(|f| m.corners(*f)) {
                let (p, uv) = (*m.shape.pos.view().at(c), m.uv.at(c));
                match out.iter_mut().find(|x| length_hypot(&sub(&x.0, &p)) < 1e-3) {
                    Some(x) => x.1.push(uv),
                    None => out.push((p, vec![uv])),
                }
            }
        }
        out
    }

    /// How many places there are where the strip doesn't meet itself.
    fn jumps(s: &State) -> usize {
        let off = |a: &Vec2, b: &Vec2| ((a[0] - b[0]) - (a[0] - b[0]).round()).abs().max((a[1] - b[1]).abs());
        at_places(s).iter().filter(|(_, l)| l.iter().any(|x| off(x, &l[0]) > 2e-3)).count()
    }

    #[test]
    fn a_strip_runs_round_a_rooms_corners_and_a_hallways_bend_at_one_scale_and_stays_when_they_are_reshaped() {
        let made = |shape: &str| format!(r#"[{{"op":"makeRoom","args":[{shape},{{"name":"Store"}}]}}]"#);
        let boxed = made(r#"{"starter":"box","size":[14,10,8]}"#);
        let bent = r#"[{"op":"addCorridor","args":[{"run":{"start":[0,0,0],"legs":[{"id":"l1","to":[0,20,0]},{"id":"l2","to":[12,32,0],"bulge":-0.41421356},{"id":"l3","to":[30,32,0]}],"closed":false,"width":6.5,"height":8},"name":"Way"}]}]"#;
        for (what, edits, seams) in [("a room", boxed.as_str(), 2), ("a hallway", bent, 2)] {
            let s = with_sheet(edits);
            let (s, notes) = step(&s, Arc::new(MapToStrip { faces: walls_of(&s), texture: "tex-1".into(), strip: "band-1".into(), opts: EVEN, sources: None })).unwrap();
            // Round and back to where it began it meets itself by chance alone: there, at foot and head, it may jump.
            assert!(jumps(&s) <= seams, "{what}: {} places, {notes:?}", jumps(&s));
            let feet = |s: &State| at_places(s).iter().filter(|x| x.0[2].abs() < 1e-3).flat_map(|x| x.1.clone()).map(|uv| uv[1]).collect::<Vec<_>>();
            assert!(feet(&s).iter().all(|v| (v - 0.5).abs() < 2e-3), "{what}: its foot is the strip's: {:?}", feet(&s));
            if what == "a room" {
                let wider = crate::interior::proof::after(&s, crate::interior::proof::edits_of(r#"[{"op":"resizeRoom","args":["room-1","p1.1",3]}]"#)).unwrap_or_else(|e| panic!("{}", e.message));
                assert!(feet(&wider).len() >= 8 && feet(&wider).iter().all(|v| (v - 0.5).abs() < 2e-3), "{:?}", feet(&wider));
                for x in walls_of(&wider) {
                    let (m, FacesOrAll::These(l)) = (mesh_at(&wider, x.part.0), &x.faces) else { continue };
                    assert!(l.iter().all(|f| slot_of_face((&m, *f)).unwrap() == 3), "every wall still has it");
                }
            }
        }
    }

    /// Wedges round an arch are one wall, and rows of planks of one width all take one strip.
    #[test]
    fn a_flat_place_in_wedges_is_laid_as_one_and_rows_alike_take_one_strip() {
        let arch = |k: usize| {
            let a = k as f64 * std::f64::consts::PI / 8.0;
            ([8.0 - 5.0 * a.cos(), 0.0, 5.0 * a.sin()], [[0.0, 0.0, 0.0], [0.0, 0.0, 4.0], [0.0, 0.0, 8.0], [5.0, 0.0, 8.0], [8.0, 0.0, 8.0], [11.0, 0.0, 8.0], [16.0, 0.0, 8.0], [16.0, 0.0, 4.0], [16.0, 0.0, 0.0]][k])
        };
        let wedges: Vec<[Vec3; 4]> = (0..8).map(|k| (arch(k), arch(k + 1))).map(|((a, b), (c, d))| [a, c, d, b]).collect();
        // Planks 2 ft wide, with a gap between them, so that none is beside another: strips of 2 ft and of 1.9 ft fit.
        let planks: Vec<[Vec3; 4]> = (0..12).map(|k| f64::from(k) * 2.5).map(|x| [[x, 20.0, 0.0], [x + 2.0, 20.0, 0.0], [x + 2.0, 40.0, 0.0], [x, 40.0, 0.0]]).collect();
        let list = |l: &[[Vec3; 4]]| l.iter().map(|x| x.to_vec()).collect::<Vec<_>>();
        let (w, l) = (list(&wedges), list(&planks));
        let mut bands = marked();
        bands.bands.push(TrimBand { id: "band-5".into(), name: "Strip 5".into(), top: 448, bottom: 509 });
        bands.boxes.clear();
        let s = pictured(vec![faces(1, &w.iter().map(|l| &l[..]).collect::<Vec<_>>()), faces(2, &l.iter().map(|l| &l[..]).collect::<Vec<_>>())], Some(bands));
        let best = |part, attempt| best_strips(s.design(), s.companion(), &picks(&[part]), &"tex-1".into(), &BestOptions { attempt, ..BestOptions::default() }).unwrap();
        let used = |part, attempt| best(part, attempt).strips.iter().map(|x| (x.strip.to_string(), x.faces)).collect::<Vec<_>>();
        assert_eq!(used(1, 0), [("band-1".to_owned(), 8)]);
        let (one, other) = (used(2, 0), used(2, 1));
        assert!(one.len() == 1 && one[0].1 == 12 && other.len() == 1 && one != other, "{one:?} {other:?}");
        let by_best = step(&s, Arc::new(MapToBest { faces: picks(&[1]), texture: "tex-1".into(), opts: BestOptions::default(), sources: None })).unwrap().0;
        for s in [by_best, on(&s, &[1], "band-1", EVEN).unwrap().0] {
            for p in (0..9).map(|k| arch(k).0) {
                let v = v_at(&s, 1, p);
                assert!((v - (0.5 + p[2] / 16.0)).abs() < 1.1 / 512.0, "{p:?}: {v}");
            }
        }
    }

    fn room() -> State {
        // Four walls 8 ft high round a floor of 12 x 9, seen from inside, a skirting of 2 ft on another part, and a face no strip is near.
        let c = [[0.0, 0.0], [12.0, 0.0], [12.0, 9.0], [0.0, 9.0]];
        let wall = |k: usize| {
            let ([ax, ay], [bx, by]) = (c[(k + 1) % 4], c[k]);
            vec![[ax, ay, 0.0], [bx, by, 0.0], [bx, by, 8.0], [ax, ay, 8.0]]
        };
        let walls: Vec<Vec<Vec3>> = (0..4).map(wall).collect();
        let parts = vec![
            faces(1, &walls[..2].iter().map(|l| &l[..]).collect::<Vec<_>>()),
            faces(2, &walls[2..].iter().map(|l| &l[..]).collect::<Vec<_>>()),
            faces(3, &[&[[0.0, 0.0, 0.0], [12.0, 0.0, 0.0], [12.0, 9.0, 0.0], [0.0, 9.0, 0.0]]]),
            faces(4, &[&[[40.0, 0.0, 0.0], [70.0, 0.0, 0.0], [70.0, 0.0, 30.0], [40.0, 0.0, 30.0]]]),
            faces(5, &[&[[80.0, 0.0, 0.0], [82.1, 0.0, 0.0], [82.1, 0.0, 2.0], [80.0, 0.0, 2.0]]]),
        ];
        pictured(parts, Some(marked()))
    }

    #[test]
    fn a_room_takes_one_strip_round_its_corners_and_what_nothing_fits_stays() {
        let s = room();
        let best = |o: &BestOptions| best_strips(s.design(), s.companion(), &picks(&[1, 2, 3, 4]), &"tex-1".into(), o).unwrap();
        let b = best(&BestOptions::default());
        // The walls and the floor, 9 ft wide, on the 8 ft strip.
        assert_eq!((b.faces, b.strips.iter().map(|x| (x.strip.to_string(), x.faces)).collect::<Vec<_>>()), (5, vec![("band-1".to_owned(), 5)]));
        assert_eq!(b.none.iter().map(|x| x.part).collect::<Vec<_>>(), [PartId(4)]);
        let (after, notes) = step(&s, Arc::new(MapToBest { faces: picks(&[1, 2, 3, 4]), texture: "tex-1".into(), opts: BestOptions::default(), sources: None })).unwrap();
        assert!(notes[0].starts_with("5 faces laid on 1 strip") && notes.iter().any(|n| n.contains("1 face fits no strip") && n.contains("repeats")), "{notes:?}");
        // Round three of the corners without a jump.
        let m = [mesh_at(&after, 1), mesh_at(&after, 2)];
        let us = |p: Vec3| m.iter().flat_map(|m| (0..m.corners_len() as u32).filter(|c| length_hypot(&sub(m.shape.pos.view().at(*c), &p)) < 1e-6).map(|c| m.uv.at(c)[0]).collect::<Vec<_>>()).collect::<Vec<f64>>();
        let joined = [[0.0, 0.0], [12.0, 0.0], [12.0, 9.0], [0.0, 9.0]].iter().filter(|[x, y]| us([*x, *y, 0.0]).windows(2).all(|p| (p[0] - p[1]).abs() < 1e-4)).count();
        assert_eq!(joined, 3);
        // A run picked by one of its faces.
        let one = UvSelection { faces: FacesOrAll::These(vec![0]), ..picks(&[1]).remove(0) };
        let run = strip_run(s.design(), s.companion(), &[one]).unwrap();
        assert_eq!(run.iter().map(|x| if let FacesOrAll::These(l) = &x.faces { (x.part.0, l.len()) } else { (0, 0) }).collect::<Vec<_>>(), [(1, 2), (2, 2)]);
    }

    #[test]
    fn another_attempt_gives_another_choice_and_the_same_one_the_same() {
        let s = room();
        let choice = |attempt| {
            let b = best_strips(s.design(), s.companion(), &picks(&[5]), &"tex-1".into(), &BestOptions { attempt, ..BestOptions::default() }).unwrap();
            assert!(b.others);
            b.strips[0].strip.to_string()
        };
        // 2.1 x 2 ft: the strip of 2 ft and the vent.
        assert_ne!(choice(0), choice(1));
        assert_eq!((choice(0), choice(1)), (choice(2), choice(3)));
        let only = best_strips(s.design(), s.companion(), &picks(&[5]), &"tex-1".into(), &BestOptions { strips: Some(vec!["box-4".into()]), ..BestOptions::default() }).unwrap();
        assert!(!only.others && only.strips[0].strip == "box-4");
    }

    #[test]
    fn a_face_laid_is_read_back_and_another_laid_like_it() {
        let wall = |id, x: f64, high: f64| faces(id, &[&[[x, 0.0, 0.0], [x + 9.0, 0.0, 0.0], [x + 9.0, 0.0, high], [x, 0.0, high]]]);
        let s = pictured(vec![wall(1, 0.0, 4.4), wall(2, 20.0, 3.0)], Some(marked()));
        let read = |s: &State, part: u16| placement_of(s.design(), s.companion(), &picks(&[part])[0]).unwrap().unwrap();
        for (lay, flip, turn) in [(Lay::Fit, false, false), (Lay::Proportions, true, false), (Lay::Proportions, false, true), (Lay::Proportions, true, true)] {
            let (s, _) = on(&s, &[1], "band-2", MapStripOptions { lay, flip, turn, ..EVEN }).unwrap();
            let p = read(&s, 1);
            assert_eq!((p.strip.map(|t| t.to_string()), p.lay, p.flip, p.turn), (Some("band-2".to_owned()), Some(lay), flip, turn));
        }
        // As on the mirrored half of a ship: U runs backward, and its top is up all the same.
        let mirrored = {
            let (s, _) = on(&s, &[1], "band-2", EVEN).unwrap();
            let m = mesh_at(&s, 1);
            let laid = (0..m.faces()).map(|f| WriteFacesChange { at: FaceAt { part: PartId(1), state: None, face: f, f: MeshFace { mesh: m.clone(), face: f } }, slot: None, uvs: Some(uvs_on(&m, f, UvLayer::Base).iter().map(|p| [-p[0], p[1]]).collect()) }).collect();
            step(&s, Arc::new(PutLaid { texture: "tex-1".into(), laid, said: vec![], sources: None })).unwrap().0
        };
        let p = read(&mirrored, 1);
        assert_eq!((p.lay, p.flip, p.turn), (Some(Lay::Proportions), false, false));
        let scale = StripScale { along: 40.0, across: 30.0, up: 6.0 };
        let like = MapStripOptions { lay: Lay::Like, scale: Some(scale), ..EVEN };
        let (s, _) = on(&s, &[2], "band-2", like).unwrap();
        let p = read(&s, 2);
        assert!(p.lay.is_none() && (p.scale.along - 40.0).abs() < 0.01 && (p.scale.across - 30.0).abs() < 0.01 && (p.scale.up - 6.0).abs() < 0.01, "{p:?}");
    }

    #[test]
    fn strips_are_marked_counted_moved_and_their_faces_fitted_again() {
        let s = pictured(vec![faces(1, &[&[[0.0, 0.0, 0.0], [9.0, 0.0, 0.0], [9.0, 0.0, 4.0], [0.0, 0.0, 4.0]]])], None);
        assert!(trim_of(s.design(), s.companion(), &"tex-1".into()).unwrap().is_none());
        assert!(on(&s, &[1], "band-1", EVEN).is_err());
        let set = |s: &State, bands: &str| {
            let v = crate::js::json::parse(bands).unwrap();
            step(s, Arc::new(SetTrimBands { texture: "tex-1".into(), bands: (v != Value::Null).then(|| super::super::picture_bands::BandsInput::read(&v).unwrap()) }))
        };
        let (s, _) = set(&s, r#"{"size":[256,512],"pxPerFt":32,"bands":[{"name":"Low","top":256,"bottom":384},{"name":"High","top":0,"bottom":256}]}"#).unwrap();
        let info = |s: &State| trim_of(s.design(), s.companion(), &"tex-1".into()).unwrap().unwrap();
        assert_eq!(info(&s).strips.iter().map(|x| (x.id.to_string(), x.rect, x.height_ft)).collect::<Vec<_>>(), [("band-2".to_owned(), [0, 0, 256, 256], Some(8.0)), ("band-1".to_owned(), [0, 256, 256, 128], Some(4.0))]);
        let (s, _) = on(&s, &[1], "band-1", EVEN).unwrap();
        let at = |s: &State| strips_of_faces(s.design(), s.companion(), &picks(&[1])).unwrap().remove(0).strip.map(|t| t.to_string());
        assert_eq!(at(&s).as_deref(), Some("band-1"));
        let (moved, notes) = set(&s, r#"{"size":[256,512],"bands":[{"id":"band-1","name":"Low","top":272,"bottom":400}]}"#).unwrap();
        assert!(notes.iter().any(|n| n.contains("1 face lies")), "{notes:?}");
        // No UV moved, and the px a foot are kept.
        assert_eq!(v_at(&moved, 1, [0.0, 0.0, 4.0]), v_at(&s, 1, [0.0, 0.0, 4.0]));
        assert_eq!((info(&moved).px_per_ft, info(&moved).strips[0].faces, info(&moved).strips[0].off), (Some(32.0), 1, 1));
        for was in [Was(Some([0, 256, 256, 128])), Was(None)] {
            let (fitted, _) = step(&moved, Arc::new(RefitStrip { texture: "tex-1".into(), strip: "band-1".into(), was })).unwrap();
            assert!((v_at(&fitted, 1, [0.0, 0.0, 0.0]) - (112.5 / 512.0)).abs() < 1e-5 && (v_at(&fitted, 1, [0.0, 0.0, 4.0]) - 239.5 / 512.0).abs() < 1e-5);
        }
        let (plain, _) = set(&moved, "null").unwrap();
        assert!(trim_of(plain.design(), plain.companion(), &"tex-1".into()).unwrap().is_none());
        assert!(set(&s, r#"{"size":[256,256],"bands":[{"name":"A","top":0,"bottom":9}]}"#).is_err(), "another shape than the picture's");
        let _ = StateOrAll::All;
    }

    /// The strips go with their picture into another design.
    #[test]
    fn strips_go_along_with_a_paste() {
        use crate::build::carry_stacks::{carry_stacks, Sheets};
        let s = pictured(vec![faces(1, &[&[[0.0, 0.0, 0.0], [9.0, 0.0, 0.0], [9.0, 0.0, 4.0], [0.0, 0.0, 4.0]]])], Some(marked()));
        let (s, _) = on(&s, &[1], "band-2", EVEN).unwrap();
        let part = s.design().parts.held(PartId(1)).unwrap();
        let sheets = Sheets::of(s.design(), s.companion(), None, &[part]).unwrap();
        assert!(!sheets.is_empty() && sheets.alone(&[PartId(1)]).is_some_and(|e| e.textures.len() == 1));
        let bare = Arc::new(Companion::default());
        let there = carry_stacks(s.design(), &bare, &sheets, &[]).unwrap();
        let t = there.surface.as_ref().unwrap().textures.iter().find(|t| t.place.is_some_and(|p| p.slot == 3)).unwrap().clone();
        assert_eq!(t.trim.as_deref(), Some(&marked()));
    }
}
