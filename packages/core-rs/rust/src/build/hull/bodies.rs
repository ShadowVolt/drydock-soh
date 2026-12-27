// SPDX-License-Identifier: MIT
//! What stands on a drawn form goes along with it: plates, blocks and rows of ribs, each closed body by itself.
//!
//! - **What stands on a form:** a body of a Hull or Mesh part that touches its skin from outside or comes within 5 cm of it, is no larger than the form, and
//!   is of no room, door, gear or turret. Or what the user set (`setStandsOn`), which goes before that. A form stands on a form only when it was set, and
//!   then it moves as a whole with everything on it; a circle is refused. A body on two forms goes with the one that more of its points lie on. Nothing
//!   of it is kept but what was set: an edit asks the ship as it finds it.
//! - **A part that keeps its points, lines and areas** (build/body) carries what stands on it as a form does, and is called one here. While none of its lines bends
//!   it stands on what it touches too, as a whole, if it holds less than a tenth of that; once one does, only on what was set, which the edit that bent it sees to (`stood_on`).
//! - **A body is a loose piece of a part's faces.** A placed prop is one body, whatever its parts are.
//! - **A body moves as a whole:** every place where it stands goes with the triangle under it, at its height over it, and the body takes the turn and the
//!   shift that bring it nearest to them all. Where the skin under it is off by more than 2 cm then, its points follow the skin one by one and keep
//!   their height over it.
//! - **A form moved, turned or scaled whole** takes along what stands on it by the same matrix, but for what is moved in the same step itself. So it makes
//!   no difference whether a plate was picked with its form.
//! - **It runs inside `follow_overlays`,** before the lines are bound, once a wrapper and in previews too. So lines on a plate go with the plate, and what
//!   the companion keeps of a part goes as for a line: `Followed.rigid` for one moved whole, `Followed.moved` for one whose points went.
//!
//! The skin's triangles, their cells and frames are overlay_follow.rs's.

use super::deform::tri_distance;
use super::join::loose_pieces;
use super::kernel::{closest_on_tri, signed_volume, triangles_meet};
use super::overlay_follow::{
    always_follows, apart_from, box_of, boxes_apart, host_tris, hulls_in, laid_on, mark, marks_of, motion_by_points, normal_on, placed, plane_weights, put, tris_in, AfterHost, BoxArea, FollowedMoved, HostTri, Places,
    Tri, TriCells,
};
use crate::build::prop_overrides::{list_ids, one};
use crate::build::tiles_kept::{scaled_tiles_kept, tiles_kept, Went};
use crate::build::body::make::{carries, stands_by_itself};
use crate::companion::drawings::{drawing_of, with_stands_on, StandsOn};
use crate::companion::drop::{link_part_ids, room_part_ids};
use crate::companion::folding::out_of;
use crate::companion::links::group_key_of;
use crate::companion::{Companion, CompanionKey, LinkGroup, OverlayMode, PlacedProp};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::{part_faces as own_mesh, tri_collapsed};
use crate::geometry::relight::relight_around;
use crate::geometry::voids::open_edges;
use crate::interior::keep::made_of;
use crate::interior::kept::MeshKept;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::FromValue;
use crate::model::body_common::describe_part;
use crate::model::change::{ChangeEvent, NoteWarning};
use crate::model::commands::{is_identity, replace_geometry, transform_parts, ReplaceGeometryOpts};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::HullMotion;
use crate::model::mat4::{apply_point, invert_affine, multiply, Mat4};
use crate::model::transform::transform_faces;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, cross, dot, length, scale, sub, unit_div_over, Moved, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setStandsOn", |a, _| Ok(Arc::new(SetStandsOn { part: a.id(0)?, on: a.typed_or_none(1, "setStandsOn: on")? })));
}

/// A body this near to a form's skin stands on it: 5 cm..
const NEAR_FT: f64 = 0.05 * FEET_PER_METER;
/// A body whose skin is off by more than this goes point by point: 2 cm..
const FITS_FT: f64 = 0.02 * FEET_PER_METER;
/// A body with nothing further out than this over the skin is inside the form: 3 mm..
const OUTSIDE_FT: f64 = 0.003 * FEET_PER_METER;
/// Where the skin was cut anew, the place under a body is looked for this far round where the old one went: 1 m..
const LOST_FT: f64 = FEET_PER_METER;
/// The triangles this near to a point are found by cells; for one further off all of them are asked..
const CELLS_FT: f64 = 1.0;
/// A loose piece whose vertices all stay within this distance of a form's skin hugs it (covers ribs up to 1 ft thick even diagonally across a 90° hull corner, while excluding protruding 3D solids).
const HUG_FT: f64 = 1.5;
/// Triangles whose distance to a point differs by less than this share the place nearest to it..
const SHARED_FT: f64 = 1e-3;
/// A part that keeps its lines is a piece on another when it holds less than this share of what that one does.
const PIECE: f64 = 0.1;
/// Two bodies of one part whose surfaces and volumes differ by no more than this share are alike.
const ALIKE: f64 = 0.2;
/// The most points of a body asked for a place that is far off.
const FEW: usize = 64;
/// Linked copies whose points are nearer than this to where their first one has them are alike.
const SAME_SHAPE_FT: f64 = 0.005;

// ------------------------------------------------------------------ what a part was set to stand on

/// A form's id, or 'none'.
impl FromValue for StandsOn {
    fn from_value(v: &Value, place: &str) -> Result<StandsOn, SohError> {
        match v {
            Value::Num(_) => PartId::from_value(v, place).map(StandsOn::Form),
            Value::Str(s) if s == "none" => Ok(StandsOn::Nothing),
            _ => Err(crate::api::plain::must_be(place, "a form's part id, 'none', or null for what it touches")),
        }
    }
}

/// Says what a part stands on, in place of what it touches. Its linked copies follow: each stands on the form's copy on its own side, or on the form
/// itself where that has none.
#[derive(Clone)]
pub struct SetStandsOn {
    pub part: PartId,
    /// None: what it touches, again.
    pub on: Option<StandsOn>,
}

impl SetStandsOn {
    /// Why it can't be, or nothing.
    fn check(&self, d: &Arc<Design>, c: &Arc<Companion>) -> Result<(), SohError> {
        let part = self.part;
        let refuse = |why: String| Err(SohError::new(format!("can't set what part {part} stands on: {why}")));
        let Some(p) = d.parts.held(part) else { return refuse(format!("there is no part {part}")) };
        if body_mesh(p).is_none() {
            return refuse(format!("{} isn't a Hull or Mesh part, and only those go along with a form", describe_part(p)));
        }
        let Some(StandsOn::Form(on)) = self.on else { return Ok(()) };
        if on == part {
            return refuse("it can't stand on itself".into());
        }
        if d.parts.held(on).is_none() {
            return refuse(format!("there is no part {on}"));
        }
        if !is_form(c, on) {
            return refuse(format!("part {on} keeps neither sections nor points and edges, and only a part that does takes along what stands on it"));
        }
        if spoken_for(c).contains(&part) || out_of(c, part).is_some() {
            return refuse("it belongs to a room, a door or landing gear, and goes along with that".into());
        }
        if always_follows(marks_of(c), p) {
            return refuse("it is lettering or panel lines, which follow the hull under them by themselves".into());
        }
        // Up from the form: whatever that stands on, and so on.
        let mut at = on;
        let mut seen = BTreeSet::from([at]);
        while let Some(StandsOn::Form(next)) = set_on(c, at) {
            if next == part {
                return refuse(format!("part {on} stands on part {part} already, by itself or by way of others, and the two would push each other round"));
            }
            if !seen.insert(next) {
                break;
            }
            at = next;
        }
        Ok(())
    }

    /// The part and its linked copies, each with what it stands on.
    fn all(&self, c: &Companion) -> Result<Vec<(PartId, Option<StandsOn>)>, SohError> {
        let group = |id: PartId| -> Option<&LinkGroup> { c.links.get(&group_key_of(&c.links, id)?) };
        let of = |g: &LinkGroup, id: PartId| g.parts.iter().find(|p| p.id == id).map(|p| p.matrix);
        let mut out = vec![(self.part, self.on)];
        let Some((mine, m)) = group(self.part).and_then(|g| Some((g, of(g, self.part)?))) else { return Ok(out) };
        for p in mine.parts.iter().filter(|p| p.id != self.part) {
            let on = match self.on {
                Some(StandsOn::Form(f)) => {
                    // The way from the part to this copy, taken from the form.
                    let to = match group(f).and_then(|g| Some((g, of(g, f)?))) {
                        Some((g, at)) => {
                            let to = multiply(&multiply(&p.matrix, &invert_affine(&m)?), &at);
                            g.parts.iter().find(|x| x.matrix.iter().zip(&to).all(|(a, b)| (a - b).abs() <= SAME_SHAPE_FT)).map(|x| x.id)
                        }
                        None => None,
                    };
                    Some(StandsOn::Form(to.unwrap_or(f)))
                }
                on => on,
            };
            out.push((p.id, on.filter(|on| *on != StandsOn::Form(p.id))));
        }
        Ok(out)
    }
}

impl Op for SetStandsOn {
    fn label(&self) -> String {
        match self.on {
            Some(StandsOn::Form(on)) => format!("Stand part {} on part {on}", self.part),
            Some(StandsOn::Nothing) => format!("Stand part {} on nothing", self.part),
            None => format!("Stand part {} on what it touches", self.part),
        }
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.check(before.design(), before.companion())?;
        let all = self.all(before.companion())?;
        let told = ChangeEvent::companion(vec![CompanionKey::Drawings]);
        Ok(Made::new(before.design().clone(), told).recording(move |c, _| all.into_iter().try_fold(c, |c, (part, on)| with_stands_on(&c, part, on))))
    }
}

/// What the user set for a part.
fn set_on(c: &Companion, part: PartId) -> Option<StandsOn> {
    c.drawings.as_ref()?.stands_on.get(&part).copied()
}

// ------------------------------------------------------------------ a form's skin

/// A skin's triangles, to ask which of them is nearest to a point.
struct Skin {
    tris: Vec<HostTri>,
    cells: TriCells,
    area: BoxArea,
    /// Their corners, each once.
    points: Vec<Vec3>,
}

/// The place of a skin that is nearest to a point: the triangles that share it, and how far it is.
#[derive(Clone)]
struct Near {
    on: Vec<u32>,
    off: f64,
}

fn key(p: &Vec3) -> [u64; 3] {
    p.map(|x| (x + 0.0).to_bits())
}

/// Points, each once, in the order they are met.
fn once<'p>(points: impl Iterator<Item = &'p Vec3>) -> Vec<Vec3> {
    let mut seen = HashSet::new();
    points.filter(|p| seen.insert(key(p))).copied().collect()
}

impl Skin {
    fn over(tris: Vec<HostTri>) -> Skin {
        let points = once(tris.iter().flat_map(|t| &t.tri));
        Skin { cells: TriCells::new(&tris, CELLS_FT), area: box_of(&points.iter().collect::<Vec<_>>()), points, tris }
    }

    /// The place nearest to `p`, no further than `up_to` from it; with `facing`, among the triangles that look that way.
    fn near(&self, p: &Vec3, facing: Option<&Vec3>, up_to: f64) -> Option<Near> {
        let looks = |i: &u32| facing.is_none_or(|n| dot(n, &self.tris[*i as usize].n) > 0.0);
        let mut room = vec![];
        let close = self.cells.near(p, &mut room).iter().copied().filter(|i| looks(i));
        let found = self.among(p, close, up_to.min(CELLS_FT));
        if found.is_some() || up_to <= CELLS_FT { found } else { self.among(p, (0..self.tris.len() as u32).filter(|i| looks(i)), up_to) }
    }

    fn among(&self, p: &Vec3, which: impl Iterator<Item = u32>, up_to: f64) -> Option<Near> {
        let (mut off, mut on) = (up_to, vec![]);
        for i in which {
            let t = &self.tris[i as usize].tri;
            if apart_from(p, t, off + SHARED_FT) {
                continue;
            }
            let d = length(&sub(p, &closest_on_tri(p, t)));
            if d <= off + SHARED_FT {
                off = off.min(d);
                on.push((i, d));
            }
        }
        on.retain(|x| x.1 <= off + SHARED_FT);
        (!on.is_empty()).then(|| Near { on: on.into_iter().map(|x| x.0).collect(), off })
    }

    /// How far `p` is over the skin at the place nearest to it, under 0 beneath it. At an edge the triangle that `p` is furthest over or beneath
    /// says which: of the others one may see it from its back.
    fn height(&self, p: &Vec3, at: &Near) -> f64 {
        let over = |i: &u32| {
            let t = &self.tris[*i as usize];
            dot(&sub(p, &t.tri[0]), &t.n)
        };
        let most = at.on.iter().map(over).fold(0.0, |a: f64, b| if b.abs() > a.abs() { b } else { a });
        if most < 0.0 { -at.off } else { at.off }
    }
}

// ------------------------------------------------------------------ the bodies

/// A loose piece of a part's faces.
struct Piece {
    faces: Vec<u32>,
    points: Vec<Vec3>,
    area: BoxArea,
}

/// By the part's faces: each edit asks it of every part near the form it changes.
static PIECES: MeshKept<Arc<Vec<Piece>>> = MeshKept::new(20_000);

fn pieces_of(m: &Arc<Mesh>) -> Result<Arc<Vec<Piece>>, SohError> {
    PIECES.get_or(m, 0, || {
        let pos = m.shape.pos.view();
        let one = |faces: Vec<u32>| {
            let points = once(faces.iter().flat_map(|f| pos.iter_of(m.corners(*f))));
            Piece { area: box_of(&points.iter().collect::<Vec<_>>()), points, faces }
        };
        Ok(Arc::new(loose_pieces(m)?.into_iter().map(one).collect()))
    })
}

/// The surface and the volume of each piece of a part; None for one that isn't closed.
static SIZES: MeshKept<Arc<Vec<Option<[f64; 2]>>>> = MeshKept::new(20_000);

fn sizes_of(m: &Arc<Mesh>) -> Result<Arc<Vec<Option<[f64; 2]>>>, SohError> {
    SIZES.get_or(m, 0, || {
        let size = |p: &Piece| {
            let own = faces_of(m, &p.faces);
            let surface = own.shape.pos.view().tris().map(|[a, b, c]| length(&cross(&sub(b, a), &sub(c, a))) / 2.0).sum();
            let volume = signed_volume(&own);
            (volume > 0.0 && open_edges(&own).is_empty()).then_some([surface, volume])
        };
        Ok(Arc::new(pieces_of(m)?.iter().map(size).collect()))
    })
}

/// Some faces of a mesh, as they are.
fn faces_of(m: &Mesh, faces: &[u32]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(faces.iter().map(|f| m.tris(*f).len()).sum(), faces.len());
    faces.iter().for_each(|f| {
        b.copy_face(m, *f);
    });
    b.finish(None)
}

/// What moves as one.
#[derive(Clone)]
enum Moves {
    /// A piece of a part, by its place among them.
    Piece(PartId, usize),
    /// Whole parts: a form that was set to stand on another, or a placed prop. They never bend.
    Parts(Vec<PartId>),
}

struct Body {
    is: Moves,
    points: Vec<Vec3>,
    area: BoxArea,
}

/// The faces a part may stand on a form with; None for what isn't a Hull or Mesh part.
pub(super) fn body_mesh(p: &Part) -> Option<&Arc<Mesh>> {
    own_mesh(p).filter(|m| matches!(p.ty, HULL | MESH) && m.faces() > 0)
}

fn is_form(c: &Companion, id: PartId) -> bool {
    drawing_of(c, id).is_some_and(|x| carries(&x.drawing))
}

/// A form that stands on another only when it was set to: one with sections, or with a line that bends.
fn stays_put(c: &Companion, id: PartId) -> bool {
    drawing_of(c, id).is_some_and(|x| carries(&x.drawing) && !stands_by_itself(&x.drawing))
}

/// The parts of rooms and their doors, and those that a door of a room is cut in: such a wall stays where its door is.
pub(super) fn spoken_for(c: &Companion) -> HashSet<PartId> {
    let Some(e) = &c.rooms else { return HashSet::new() };
    let rooms = e.rooms.values().flat_map(|r| room_part_ids(r).filter(|id| !r.belongs.remove.contains(id)));
    let links = e.links.values().flat_map(|l| link_part_ids(l).chain(made_of(l).cuts.iter().map(|c| c.part)).collect::<Vec<_>>());
    rooms.chain(links).collect()
}

/// A ship, asked for what stands on its forms.
struct Ship<'a> {
    d: &'a Arc<Design>,
    c: &'a Arc<Companion>,
    forms: BTreeSet<PartId>,
    skins: HashMap<PartId, Rc<Skin>>,
    /// Those that were set to stand on a form that was asked about, but stay where their room or their door is.
    held: BTreeSet<PartId>,
}

/// A body, the form it stands on, and the place under each of its points, where one is near.
struct Standing {
    body: Body,
    on: PartId,
    feet: Vec<Option<Near>>,
}

impl<'a> Ship<'a> {
    fn of(d: &'a Arc<Design>, c: &'a Arc<Companion>) -> Ship<'a> {
        let forms = if c.drawings.is_none() { BTreeSet::new() } else { d.parts.iter().filter(|p| body_mesh(p).is_some() && is_form(c, p.id)).map(|p| p.id).collect() };
        Ship { d, c, forms, skins: HashMap::new(), held: BTreeSet::new() }
    }

    fn skin(&mut self, form: PartId) -> Rc<Skin> {
        let d = self.d;
        self.skins.entry(form).or_insert_with(|| Rc::new(Skin::over(host_tris(d, [form], None)))).clone()
    }

    fn area(&self, form: PartId) -> Option<BoxArea> {
        self.d.parts.held(form).and_then(|p| own_mesh(p)).and_then(|m| crate::checks::report::box_of_faces(m)).map(|b| BoxArea { lo: b.min, hi: b.max })
    }

    /// The body that some whole parts are.
    fn whole(&self, parts: Vec<PartId>) -> Body {
        let meshes = parts.iter().filter_map(|id| self.d.parts.held(*id)).filter_map(|p| body_mesh(p));
        let points = once(meshes.flat_map(|m| m.shape.pos.view().iter()));
        Body { area: box_of(&points.iter().collect::<Vec<_>>()), points, is: Moves::Parts(parts) }
    }

    fn pieces(&self, p: &Part) -> Result<Vec<Body>, SohError> {
        let Some(m) = body_mesh(p) else { return Ok(vec![]) };
        let one = |(n, x): (usize, &Piece)| Body { is: Moves::Piece(p.id, n), points: x.points.clone(), area: x.area.clone() };
        Ok(pieces_of(m)?.iter().enumerate().map(one).collect())
    }

    /// The bodies that stand on one of the forms `asked`, but for the parts that `but` names.
    fn standing(&mut self, asked: &[PartId], but: &HashSet<PartId>) -> Result<Vec<Standing>, SohError> {
        let (d, c) = (self.d, self.c);
        let marks = marks_of(c);
        let taken = spoken_for(c);
        let (hulls, on): (Vec<PartId>, HashSet<PartId>) = (hulls_in(d), asked.iter().copied().collect());
        let areas: Vec<BoxArea> = asked.iter().filter_map(|f| self.area(*f)).collect();
        let free = |id: PartId| !but.contains(&id) && !taken.contains(&id) && out_of(c, id).is_none();
        // The rooms of a prop that is a saved room go by themselves.
        let placed = c.props.iter().flat_map(|p| p.placed.values()).filter(|p| p.room.is_none());
        let of_prop: HashMap<PartId, &PlacedProp> = placed.flat_map(|p| p.parts.iter().map(move |x| (x.id, p))).collect();
        // Those near enough by a part, or with a part that the user set.
        let mut props: BTreeMap<PartId, &PlacedProp> = BTreeMap::new();
        // Those the user set, each with its form, and those that stand where they touch.
        let (mut set, mut found): (Vec<(Body, PartId)>, Vec<Body>) = (vec![], vec![]);
        for p in d.parts.iter() {
            let Some(m) = body_mesh(p) else { continue };
            // Whether it is a form, and whether it is one that touching another says nothing of.
            let (form, was_set) = (self.forms.contains(&p.id), set_on(c, p.id));
            let firm = || form && stays_put(c, p.id);
            let set_here = matches!(was_set, Some(StandsOn::Form(f)) if on.contains(&f) && f != p.id);
            if !free(p.id) {
                if set_here && !but.contains(&p.id) {
                    self.held.insert(p.id);
                }
                continue;
            }
            let prop = of_prop.get(&p.id).filter(|_| !firm());
            match was_set {
                Some(StandsOn::Form(f)) => {
                    match prop {
                        _ if !set_here => {}
                        Some(prop) => drop(props.insert(prop.parts[0].id, prop)),
                        None => {
                            let bodies = if form { vec![self.whole(vec![p.id])] } else { self.pieces(p)? };
                            set.extend(bodies.into_iter().map(|b| (b, f)));
                        }
                    }
                    continue;
                }
                Some(StandsOn::Nothing) => continue,
                None if firm() => continue,
                None => {}
            }
            let close = crate::checks::report::box_of_faces(m).is_some_and(|b| areas.iter().any(|a| !boxes_apart(a, &b.min, &b.max, NEAR_FT)));
            // Lettering and lines follow by themselves, and one marked never to follow stands on nothing.
            if !close || always_follows(marks, p) || mark(marks, p.id) == Some(OverlayMode::Never) || p.ty == MESH && laid_on(d, c, p.id, &hulls, &on).is_some() {
                continue;
            }
            match prop {
                Some(prop) => drop(props.insert(prop.parts[0].id, prop)),
                // One that keeps its lines goes as a whole, or it would no longer be as they have it.
                None if form => found.push(self.whole(vec![p.id])),
                None => found.extend(self.pieces(p)?),
            }
        }
        for prop in props.values() {
            let ids: Vec<PartId> = prop.parts.iter().map(|x| x.id).filter(|id| d.parts.held(*id).is_some()).collect();
            let sets: Vec<StandsOn> = ids.iter().filter_map(|id| set_on(c, *id)).collect();
            if sets.contains(&StandsOn::Nothing) || !ids.iter().all(|id| free(*id) && !stays_put(c, *id)) {
                continue;
            }
            let form = sets.iter().find_map(|s| if let StandsOn::Form(f) = s { Some(*f) } else { None });
            match form {
                Some(f) if on.contains(&f) => set.push((self.whole(ids), f)),
                Some(_) => {}
                None => found.push(self.whole(ids)),
            }
        }
        let mut out = vec![];
        for (body, on) in set {
            let skin = self.skin(on);
            let feet = body.points.iter().map(|p| skin.near(p, None, HUG_FT)).collect();
            out.push(Standing { body, on, feet });
        }
        for body in found {
            if let Some((on, feet)) = self.touched(&body, &on) {
                out.push(Standing { body, on, feet });
            }
        }
        Ok(out)
    }

    /// Whether a body is too large beside form `f` to be a piece on it: two shapes of like size never carry each other.
    fn is_a_match(&self, b: &Body, f: PartId) -> bool {
        let holds = |id: PartId| self.d.parts.held(id).and_then(|p| body_mesh(p)).map_or(0.0, |m| signed_volume(m).abs());
        let form_vol = holds(f);
        match &b.is {
            Moves::Parts(ids) => ids.iter().any(|id| self.forms.contains(id)) && ids.iter().map(|id| holds(*id)).sum::<f64>() >= PIECE * form_vol,
            Moves::Piece(id, n) => {
                if !(form_vol > 0.0) {
                    return false;
                }
                let piece_vol = self
                    .d
                    .parts
                    .held(*id)
                    .and_then(|p| body_mesh(p))
                    .and_then(|m| sizes_of(m).ok()?.get(*n).copied().flatten())
                    .map_or(0.0, |[_, v]| v);
                piece_vol >= PIECE * form_vol
            }
        }
    }

    /// The form that a body stands on by itself, when that is one of `asked`: of several the one that more of its points lie on, then the nearer one.
    fn touched(&mut self, b: &Body, asked: &HashSet<PartId>) -> Option<(PartId, Vec<Option<Near>>)> {
        let close = |s: &Ship<'_>, f: PartId| s.area(f).is_some_and(|a| !boxes_apart(&a, &b.area.lo, &b.area.hi, NEAR_FT));
        if !asked.iter().any(|f| close(self, *f)) {
            return None;
        }
        // Not on itself, where it is a form too.
        let own = |f: PartId| matches!(&b.is, Moves::Parts(ids) if ids.contains(&f));
        let near: Vec<PartId> = self.forms.iter().copied().filter(|f| !own(*f) && close(self, *f)).collect();
        let mut best: Option<(PartId, Touch)> = None;
        for f in near {
            let skin = self.skin(f);
            if self.is_a_match(b, f) {
                continue;
            }
            let Some(t) = touch(self.d, b, &skin) else { continue };
            if best.as_ref().is_none_or(|(_, x)| t.points > x.points || t.points == x.points && t.off < x.off) {
                best = Some((f, t));
            }
        }
        best.filter(|(f, _)| asked.contains(f)).map(|(f, t)| (f, t.feet))
    }
}

/// How a body touches a skin.
struct Touch {
    feet: Vec<Option<Near>>,
    /// How many of its points are near enough, and how near the nearest is.
    points: usize,
    off: f64,
}

fn room_in(b: &BoxArea) -> f64 {
    (0..3).map(|k| b.hi[k] - b.lo[k]).product()
}

/// Whether a body stands on a skin by itself, and how: it comes near it, isn't all inside, and isn't the larger of the two, as the ship's body would be
/// for a pylon drawn on it.
fn touch(d: &Design, b: &Body, skin: &Skin) -> Option<Touch> {
    if skin.tris.is_empty() || boxes_apart(&skin.area, &b.area.lo, &b.area.hi, NEAR_FT) || room_in(&b.area) > room_in(&skin.area) {
        return None;
    }
    let feet: Vec<Option<Near>> = b.points.iter().map(|p| skin.near(p, None, HUG_FT)).collect();
    // A loose piece not explicitly bound via setStandsOn only auto-stands on a form when every point hugs its skin (within HUG_FT):
    // a neighboring 3D solid (nacelle, bow, frame-loft, primitive block) that merely touches a loft along a seam stays independent.
    if matches!(b.is, Moves::Piece(..)) && feet.iter().any(Option::is_none) {
        return None;
    }
    let near = || feet.iter().flatten().map(|n| n.off).filter(|x| *x <= NEAR_FT);
    if near().next().is_none() && !comes_near(d, b, skin) {
        return None;
    }
    let over = |p: &Vec3, n: &Near| skin.height(p, n) > OUTSIDE_FT;
    let outside = b.points.iter().zip(&feet).any(|(p, n)| n.as_ref().is_some_and(|n| over(p, n)))
        || some(b.points.iter().zip(&feet).filter(|x| x.1.is_none()).map(|x| x.0)).iter().any(|p| skin.near(p, None, f64::INFINITY).is_some_and(|n| over(p, &n)));
    let (points, off) = (near().count(), near().fold(NEAR_FT, f64::min));
    outside.then_some(Touch { feet, points, off })
}

/// A few of some points, evenly.
fn some<'p>(points: impl Iterator<Item = &'p Vec3>) -> Vec<&'p Vec3> {
    let all: Vec<&Vec3> = points.collect();
    let step = all.len().div_ceil(FEW).max(1);
    all.into_iter().step_by(step).collect()
}

/// The triangles of a body.
fn tris_of(d: &Design, b: &Body) -> Vec<Tri> {
    let of = |id: &PartId| d.parts.held(*id).and_then(|p| body_mesh(p));
    match &b.is {
        Moves::Piece(id, n) => {
            let Some(m) = of(id) else { return vec![] };
            let pos = m.shape.pos.view();
            let faces = pieces_of(m).ok().and_then(|l| l.get(*n).map(|x| x.faces.clone())).unwrap_or_default();
            faces.iter().flat_map(|f| pos.tris_of(m.tris(*f))).map(|t| t.map(|p| *p)).collect()
        }
        Moves::Parts(ids) => ids.iter().filter_map(of).flat_map(|m| m.shape.pos.view().tris().map(|t| t.map(|p| *p)).collect::<Vec<_>>()).collect(),
    }
}

/// The triangles of the bodies that stand on the parts `on`, each as if it were a form, but for those of the parts `but`. For lying.rs.
pub(super) fn tris_standing_on(d: &Arc<Design>, c: &Arc<Companion>, on: &[PartId], but: &HashSet<PartId>) -> Result<Vec<Tri>, SohError> {
    let mut ship = Ship::of(d, c);
    ship.forms.extend(on);
    let but = but.iter().chain(on).copied().collect();
    Ok(ship.standing(on, &but)?.iter().flat_map(|s| tris_of(d, &s.body)).collect())
}

/// Whether a body comes near a skin with a face or an edge alone, no point of it being near: a beam across a ridge.
fn comes_near(d: &Design, b: &Body, skin: &Skin) -> bool {
    let under: Vec<(&Tri, BoxArea)> = skin.tris.iter().map(|t| (&t.tri, box_of(&[&t.tri[0], &t.tri[1], &t.tri[2]]))).filter(|(_, a)| !boxes_apart(a, &b.area.lo, &b.area.hi, NEAR_FT)).collect();
    !under.is_empty()
        && tris_of(d, b).iter().any(|t| {
            let own = box_of(&[&t[0], &t[1], &t[2]]);
            under.iter().any(|(s, a)| !boxes_apart(a, &own.lo, &own.hi, NEAR_FT) && (tri_distance(t, s) <= NEAR_FT || triangles_meet(t, s)))
        })
}

// ------------------------------------------------------------------ where they go

/// What an edit did to a form's skin.
struct Change {
    /// The form keeps points, lines and areas, whose tools pull an area out from between its neighbors.
    net: bool,
    was: Rc<Skin>,
    moved: Places<Vec3>,
    after: AfterHost,
    now: Skin,
    /// Round the triangles that it moved.
    region: BoxArea,
}

/// Where a body goes.
enum Goes {
    /// Nothing under it moved.
    Stays,
    /// The skin it stood on is gone.
    Lost,
    Whole { by: Mat4, fits: bool },
    /// Each of its points for itself.
    Bent(Vec<Vec3>),
}

/// How often the planes round an edge are gone through for the point that keeps its height over each.
const ROUNDS: usize = 24;

impl Change {
    fn read(net: bool, was: Rc<Skin>, points: &[[Vec3; 2]], after: AfterHost) -> Change {
        let mut out = Change { net, was, moved: Places::went(points), now: Skin::over(after.tris.clone()), after, region: BoxArea::none() };
        let mut region = BoxArea::none();
        for t in &out.was.tris {
            // One that is named may stay where it is: the skin beside it is parted another way then.
            if t.tri.iter().any(|p| out.moved.get(p).is_some()) {
                t.tri.iter().for_each(|p| region.grow(p));
            }
        }
        out.region = region;
        out
    }

    /// Where the edit took a triangle's corners.
    fn carried(&self, t: &Tri) -> Tri {
        t.map(|p| self.moved.get(&p).unwrap_or(p))
    }

    /// The place `w` of triangle `t` after the edit, and the way out of the skin there. Where the triangle is gone (another diagonal, a section more, a
    /// hole), it is read from the skin that is there now, flat on beyond its triangle as the old one was read.
    fn place(&self, t: &HostTri, w: &Vec3) -> Option<(Vec3, Vec3)> {
        let now = self.carried(&t.tri);
        let foot = placed(&now, w, &[0.0; 3], 0.0);
        if let Some(out) = self.after.at(&now) {
            return Some((foot, normal_on(&now, t.side, out.as_ref())?));
        }
        // On a body it is still where it was: the edit moved a point that it shares with faces that went elsewhere, as at the rim of one that was pulled out.
        if let Some(out) = self.after.at(&t.tri).filter(|_| self.net) {
            return Some((placed(&t.tri, w, &[0.0; 3], 0.0), normal_on(&t.tri, t.side, out.as_ref())?));
        }
        let n = normal_on(&now, t.side, None)?;
        let near = self.now.near(&foot, Some(&n), LOST_FT)?;
        let flattest = near.on.iter().map(|i| &self.now.tris[*i as usize]).max_by(|a, b| dot(&a.n, &n).total_cmp(&dot(&b.n, &n)))?;
        Some((add_scaled(&foot, &flattest.n, dot(&sub(&flattest.tri[0], &foot), &flattest.n)), flattest.n))
    }

    /// Where the skin takes `p`, whose nearest place is `at`: over each triangle there on the same spot at the same height. Over an edge that is one
    /// point for all the faces that meet in it, so that a rib's mitre stays a mitre when the edge's angle changes. None where the skin is gone.
    fn takes(&self, p: &Vec3, at: &Near) -> Option<Vec3> {
        let mut planes: Vec<(Vec3, f64)> = vec![];
        let mut targets: Vec<Vec3> = vec![];
        let mut sum = [0.0; 3];
        for i in &at.on {
            let t = &self.was.tris[*i as usize];
            let h = dot(&sub(p, &t.tri[0]), &t.n);
            let Some((foot, n)) = self.place(t, &plane_weights(&t.tri, p)) else { continue };
            let target = add_scaled(&foot, &n, h);
            sum = add(&sum, &target);
            targets.push(target);
            planes.push((n, dot(&n, &foot) + h));
        }
        if planes.is_empty() {
            return None;
        }
        let avg = scale(&sum, 1.0 / planes.len() as f64);
        let mut q = avg;
        if planes.len() > 1 {
            for (n, level) in (0..ROUNDS).flat_map(|_| &planes) {
                q = add_scaled(&q, n, level - dot(n, &q));
            }
            let spread = targets.iter().map(|pt| length(&sub(pt, &avg))).fold(0.0, f64::max);
            if !q.iter().all(|x| x.is_finite()) || length(&sub(&q, &avg)) > 8.0 * (spread + at.off + CELLS_FT) {
                q = avg;
            }
        }
        Some(q)
    }

    /// The axes of each triangle at a place, before the edit and after it.
    fn axes<'s>(&'s self, at: &'s Near) -> impl Iterator<Item = [[Vec3; 3]; 2]> + 's {
        at.on.iter().map(|i| &self.was.tris[*i as usize]).filter_map(|t| turned_axes(t, &self.carried(&t.tri)))
    }

    /// Where a body goes that stands at `at`: points of it, each with its place on the skin.
    fn goes(&self, d: &Design, b: &Body, feet: &[Option<Near>], at: &[(Vec3, Near)]) -> Goes {
        // Over what the edit left as it was.
        if !(self.region.lo[0] <= self.region.hi[0]) || boxes_apart(&self.region, &b.area.lo, &b.area.hi, LOST_FT) {
            return Goes::Stays;
        }
        let went: Vec<(Vec3, Vec3)> = at.iter().filter_map(|(p, n)| Some((*p, self.takes(p, n)?))).collect();
        if went.is_empty() || 2 * went.len() < at.len() {
            return Goes::Lost;
        }
        let axes: Vec<[[Vec3; 3]; 2]> = at.iter().flat_map(|(_, n)| self.axes(n)).collect();
        let by = nearest_move(&went, &axes);
        let fits = at.iter().all(|(p, n)| self.keeps_height(p, n, &by));
        if fits || !can_bend(b, feet) {
            let fits = fits && self.lies_flat(d, b, at, &by);
            return if fits && is_identity(&by) { Goes::Stays } else { Goes::Whole { by, fits } };
        }
        let to = |(p, n): (&Vec3, &Option<Near>)| n.as_ref().and_then(|n| self.takes(p, n)).unwrap_or_else(|| apply_point(&by, p));
        let to: Vec<Vec3> = b.points.iter().zip(feet).map(to).collect();
        if still_solid(&tris_of(d, b), &b.points, &to) { Goes::Bent(to) } else { Goes::Whole { by, fits: false } }
    }

    /// Whether `p` is as high over the new skin, moved by `by`, as it was over the old.
    fn keeps_height(&self, p: &Vec3, at: &Near, by: &Mat4) -> bool {
        let (h, q) = (self.was.height(p, at), apply_point(by, p));
        let on_skin = self.now.near(&q, None, h.abs() + FITS_FT).is_some_and(|n| (self.now.height(&q, &n) - h).abs() <= FITS_FT);
        if !on_skin {
            return false;
        }
        // Over a corner or crease where multiple planes meet, rigid motion must keep `p` at its height over each plane,
        // not just slide into a single surviving wall while leaving the other plane feet behind.
        at.on.iter().all(|i| {
            let t = &self.was.tris[*i as usize];
            let hi = dot(&sub(p, &t.tri[0]), &t.n);
            self.place(t, &plane_weights(&t.tri, p)).is_some_and(|(foot, n)| (dot(&sub(&q, &foot), &n) - hi).abs() <= FITS_FT)
        })
    }

    /// Whether the skin under a body, between the places it stands at, has the shape it had: no edge came up under a plate that has no point there.
    fn lies_flat(&self, d: &Design, b: &Body, at: &[(Vec3, Near)], by: &Mat4) -> bool {
        let Ok(back) = invert_affine(by) else { return true };
        let round = box_of(&at.iter().map(|x| &x.0).collect::<Vec<_>>());
        let inside = |p: &Vec3| !boxes_apart(&round, p, p, FITS_FT);
        let tris = std::cell::OnceCell::new();
        // Whether the skin at this place of the ship before the edit is under the body.
        let under = |p: &Vec3| tris.get_or_init(|| tris_of(d, b)).iter().any(|t| !apart_from(p, t, NEAR_FT) && length(&sub(p, &closest_on_tri(p, t))) <= NEAR_FT);
        let old = self.was.points.iter().filter(|p| inside(p)).filter(|p| self.now.near(&apply_point(by, p), None, FITS_FT).is_none()).any(under);
        let new = |p: &Vec3| {
            let q = apply_point(&back, p);
            if !inside(&q) || self.was.near(&q, None, FITS_FT).is_some() {
                return false;
            }
            // Where it was before it came up or went down.
            let foot = self.was.near(&q, None, LOST_FT).map(|n| closest_on_tri(&q, &self.was.tris[n.on[0] as usize].tri));
            foot.is_some_and(|f| under(&f))
        };
        !old && !self.now.points.iter().any(new)
    }
}

/// A form's skin before a change and after it, for what is done to it again at the same place (steps.rs).
pub(super) struct SkinWays(Change);

impl SkinWays {
    /// `ways`: where the points of `was` went.
    pub(super) fn between(was: &Mesh, now: &Mesh, ways: &[[Vec3; 2]]) -> SkinWays {
        SkinWays(Change::read(false, Rc::new(Skin::over(tris_in(was))), ways, AfterHost::over(tris_in(now))))
    }

    /// The turn and shift that the skin nearest to `p` went by. None where there is no skin any more.
    pub(super) fn at(&self, p: &Vec3) -> Option<Mat4> {
        let near = self.0.was.near(p, None, f64::INFINITY)?;
        let foot = closest_on_tri(p, &self.0.was.tris[near.on[0] as usize].tri);
        let to = self.0.takes(&foot, &near)?;
        Some(nearest_move(&[(foot, to)], &self.0.axes(&near).collect::<Vec<_>>()))
    }
}

/// The places a body stands at: its points that are on the skin or beneath it, and those no more than 5 cm further from it than the nearest.
fn stands_at(b: &Body, feet: &[Option<Near>], skin: &Skin) -> Vec<(Vec3, Near)> {
    let mut near: Vec<(Vec3, Near)> = b.points.iter().zip(feet).filter_map(|(p, n)| Some((*p, n.clone()?))).collect();
    if near.is_empty() {
        near = some(b.points.iter()).into_iter().filter_map(|p| Some((*p, skin.near(p, None, f64::INFINITY)?))).collect();
    }
    let least = near.iter().map(|x| x.1.off).fold(f64::INFINITY, f64::min);
    near.retain(|(p, n)| n.off <= least + NEAR_FT || skin.height(p, n) < 0.0);
    near
}

/// The axes of a triangle, x along its first side and z out of it, and what became of them at `now`: turned with the triangle, whatever it was
/// stretched by. None for one that has no area any more.
fn turned_axes(t: &HostTri, now: &Tri) -> Option<[[Vec3; 3]; 2]> {
    let side = sub(&t.tri[1], &t.tri[0]);
    let x = unit_div_over(&side, length(&side), 1e-9)?;
    let y = cross(&t.n, &x);
    let n = normal_on(now, t.side, None)?;
    let image = |v: &Vec3| sub(&placed(now, &plane_weights(&t.tri, &add(&t.tri[0], v)), &[0.0; 3], 0.0), &now[0]);
    let (gx, gy) = (image(&x), image(&y));
    let u = unit_div_over(&gx, length(&gx), 1e-9)?;
    let v = cross(&n, &u);
    // The turn in the plane that is nearest to what the two went to.
    let (c, s) = (dot(&gx, &u) + dot(&gy, &v), dot(&gx, &v) - dot(&gy, &u));
    let l = (c * c + s * s).sqrt();
    if !(l > 1e-9) {
        return None;
    }
    let (c, s) = (c / l, s / l);
    Some([[x, y, t.n], [add(&scale(&u, c), &scale(&v, s)), add(&scale(&v, c), &scale(&u, -s)), n]])
}

type Turn = [Vec3; 3];

/// The turn and the shift that bring places nearest to where they went. The axes at each count as places a tenth as far off as the body reaches, so
/// that a body on one point, or on a line, turns with the skin as well.
fn nearest_move(went: &[(Vec3, Vec3)], axes: &[[[Vec3; 3]; 2]]) -> Mat4 {
    let mean = |f: &dyn Fn(&(Vec3, Vec3)) -> Vec3| scale(&went.iter().fold([0.0; 3], |a, x| add(&a, &f(x))), 1.0 / went.len() as f64);
    let (from, to) = (mean(&|x| x.0), mean(&|x| x.1));
    // Rows by where they went, columns by where they were.
    let mut a: Turn = [[0.0; 3]; 3];
    let mut pair = |q: &Vec3, p: &Vec3, w: f64| (0..3).for_each(|r| (0..3).for_each(|k| a[r][k] += w * q[r] * p[k]));
    let mut spread = 0.0;
    for (p, q) in went {
        let (p, q) = (sub(p, &from), sub(q, &to));
        spread += dot(&p, &p);
        pair(&q, &p, 1.0);
    }
    let w = 0.01 * (spread / went.len() as f64 + 1e-4) * went.len() as f64 / axes.len().max(1) as f64;
    axes.iter().for_each(|[was, now]| (0..3).for_each(|k| pair(&now[k], &was[k], w)));
    let r = nearest_turn(&a).unwrap_or([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let shift: Vec3 = std::array::from_fn(|k| to[k] - dot(&r[k], &from));
    clean(&[r[0][0], r[0][1], r[0][2], shift[0], r[1][0], r[1][1], r[1][2], shift[1], r[2][0], r[2][1], r[2][2], shift[2], 0.0, 0.0, 0.0, 1.0])
}

/// The turn nearest to a matrix, by Newton's steps toward its orthogonal part; None for one that mirrors or has none.
fn nearest_turn(a: &Turn) -> Option<Turn> {
    let size = a.iter().map(|r| dot(r, r)).sum::<f64>().sqrt();
    if !(size > 0.0 && size.is_finite()) {
        return None;
    }
    let mut x: Turn = a.map(|r| scale(&r, 1.0 / size));
    for _ in 0..100 {
        // Its inverse, transposed: the crossed rows over the determinant.
        let c = [cross(&x[1], &x[2]), cross(&x[2], &x[0]), cross(&x[0], &x[1])];
        let det = dot(&x[0], &c[0]);
        if !(det > 1e-15) {
            return None;
        }
        let next: Turn = std::array::from_fn(|r| scale(&add(&x[r], &scale(&c[r], 1.0 / det)), 0.5));
        let step = (0..3).map(|r| length(&sub(&next[r], &x[r]))).fold(0.0, f64::max);
        x = next;
        if step < 1e-14 {
            return Some(x);
        }
    }
    None
}

/// A move without the rounding of having been worked out, so that one that only shifts a part leaves its normals and its mirror plane as they are.
fn clean(m: &Mat4) -> Mat4 {
    std::array::from_fn(|i| {
        let near = if i % 4 == 3 { 0.0 } else { m[i].round() };
        if (m[i] - near).abs() < 1e-9 { near + 0.0 } else { m[i] }
    })
}

/// Whether a body may be bent point by point to follow the skin: only a loose piece whose vertices all hug the skin (within HUG_FT).
/// Thick or protruding 3D solids and whole parts (`Moves::Parts`) never bend vertex-by-vertex.
fn can_bend(b: &Body, feet: &[Option<Near>]) -> bool {
    matches!(b.is, Moves::Piece(..)) && feet.iter().all(Option::is_some)
}

/// Whether triangles still are what they were with their points gone to `to`: all finite, none without an area, and the solid not inside out.
fn still_solid(tris: &[Tri], points: &[Vec3], to: &[Vec3]) -> bool {
    if to.iter().any(|p| !p.iter().all(|x| x.is_finite())) {
        return false;
    }
    let at: HashMap<[u64; 3], Vec3> = points.iter().zip(to).map(|(p, q)| (key(p), *q)).collect();
    let volume = |t: &Tri, o: &Vec3| dot(&sub(&t[0], o), &cross(&sub(&t[1], o), &sub(&t[2], o)));
    let (mut was, mut is) = (0.0, 0.0);
    for t in tris {
        let now = t.map(|p| at.get(&key(&p)).copied().unwrap_or(p));
        if tri_collapsed(&now) && !tri_collapsed(t) {
            return false;
        }
        was += volume(t, &tris[0][0]);
        is += volume(&now, &to[0]);
    }
    was == 0.0 || (was > 0.0) == (is > 0.0)
}

// ------------------------------------------------------------------ the follow

/// What went along with the forms an edit changed.
pub(super) struct Along {
    pub design: Arc<Design>,
    /// How they moved, for the lines on them.
    pub motions: Vec<HullMotion>,
    pub moved: Vec<FollowedMoved>,
    /// Those moved whole, and by what.
    pub rigid: Vec<(PartId, Mat4)>,
    pub notes: Vec<String>,
    /// What couldn't go along: one, with its parts.
    pub warnings: Vec<NoteWarning>,
}

/// What an edit did to a form.
#[derive(Clone)]
enum Way {
    Whole(Mat4),
    Points(Vec<[Vec3; 2]>),
}

/// The bodies that need a word, by what became of them, each by its part and its number there.
#[derive(Default)]
struct Told {
    bent: BTreeSet<(PartId, usize)>,
    lost: BTreeSet<(PartId, usize)>,
    unfit: BTreeSet<(PartId, usize)>,
    /// Parts that stay with their room or their door, whatever the user set.
    held: BTreeSet<PartId>,
    /// Linked copies that have two shapes now.
    unlike: BTreeSet<PartId>,
    /// The forms they stood on.
    forms: BTreeSet<PartId>,
}

/// How a piece of a part goes.
enum How {
    By(Mat4),
    To(Vec<Vec3>),
}

/// Moves what stands on the forms that `motions` changed from `before` to `after`. `c`: the companion with the drawings. None when nothing stands on
/// them, or no form changed.
pub(super) fn bodies_along(before: &Arc<Design>, after: &Arc<Design>, c: &Arc<Companion>, motions: &[HullMotion]) -> Result<Option<Along>, SohError> {
    if c.drawings.is_none() {
        return Ok(None);
    }
    let mut ship = Ship::of(before, c);
    let mut changed: BTreeMap<PartId, Way> = BTreeMap::new();
    for m in motions.iter().filter(|m| ship.forms.contains(&m.part())) {
        match motion_by_points(m, before, after) {
            HullMotion::Rigid { part, m } => drop(changed.insert(part, Way::Whole(m))),
            HullMotion::Moved { part, points } if !points.is_empty() => drop(changed.insert(part, Way::Points(points))),
            // Made again with nothing said of its points, as by a cut: the skin that is left is where it was.
            m => drop(changed.remove(&m.part())),
        }
    }
    // What the step moves itself is where the user wants it.
    let mut own: HashSet<PartId> = motions.iter().map(HullMotion::part).collect();
    let mut goes: BTreeMap<PartId, BTreeMap<usize, How>> = BTreeMap::new();
    let mut whole: Vec<(PartId, Mat4)> = vec![];
    let mut told = Told::default();
    while !changed.is_empty() {
        let asked: Vec<PartId> = changed.keys().copied().collect();
        let mut skins: HashMap<PartId, Change> = HashMap::new();
        for (form, way) in &changed {
            if let Way::Points(points) = way {
                skins.insert(*form, Change::read(drawing_of(c, *form).is_some_and(|x| x.body().is_some()), ship.skin(*form), points, AfterHost::read(after, *form)));
            }
        }
        // Forms that stand on these go next, with what stands on them.
        let mut next: BTreeMap<PartId, Way> = BTreeMap::new();
        for s in ship.standing(&asked, &own)? {
            let to = match (&changed[&s.on], skins.get(&s.on)) {
                (Way::Whole(m), _) => Goes::Whole { by: *m, fits: true },
                (_, Some(change)) => {
                    let at = stands_at(&s.body, &s.feet, &change.was);
                    change.goes(before, &s.body, &s.feet, &at)
                }
                _ => continue,
            };
            // A prop or a form is named as one.
            let names = match &s.body.is {
                Moves::Piece(id, n) => (*id, *n),
                Moves::Parts(ids) => (ids[0], 0),
            };
            let by = match to {
                Goes::Stays => continue,
                Goes::Lost => {
                    told.lost.insert(names);
                    told.forms.insert(s.on);
                    continue;
                }
                Goes::Bent(to) => {
                    told.bent.insert(names);
                    told.forms.insert(s.on);
                    goes.entry(names.0).or_default().insert(names.1, How::To(to));
                    continue;
                }
                Goes::Whole { by, fits } => {
                    let form = matches!(&s.body.is, Moves::Parts(ids) if stays_put(c, ids[0]));
                    if !fits && !form {
                        told.unfit.insert(names);
                        told.forms.insert(s.on);
                    }
                    by
                }
            };
            match s.body.is {
                _ if is_identity(&by) => {}
                Moves::Piece(id, n) => drop(goes.entry(id).or_default().insert(n, How::By(by))),
                Moves::Parts(ids) => {
                    for id in ids {
                        whole.push((id, by));
                        if ship.forms.contains(&id) {
                            next.insert(id, Way::Whole(by));
                        }
                    }
                }
            }
        }
        own.extend(asked);
        changed = next;
        // A form that stands on two of these by a record nobody could make goes once.
        changed.retain(|id, _| !own.contains(id));
    }
    let mut out = Along { design: after.clone(), motions: vec![], moved: vec![], rigid: vec![], notes: vec![], warnings: vec![] };
    let lines_whole = motions.iter().any(|m| matches!(m, HullMotion::Rigid { .. }));
    for (id, how) in goes {
        let Some(m) = before.parts.held(id).and_then(|p| body_mesh(p)) else { continue };
        let all = pieces_of(m)?;
        match one_way(&how, all.len()) {
            Some(by) => whole.push((id, by)),
            None => remade(before, c, &mut out, id, &all, how)?,
        }
    }
    for (id, by) in whole {
        moved_whole(before, c, &mut out, id, &by, lines_whole)?;
    }
    told.held = std::mem::take(&mut ship.held);
    told.unlike = unlike(c, &out)?;
    out.moved.sort_by_key(|m| m.part);
    told.say(&mut out);
    Ok((!out.moved.is_empty() || !out.warnings.is_empty()).then_some(out))
}

/// The one matrix that all pieces of a part go by, but for rounding; None when they go apart, or some stay.
fn one_way(how: &BTreeMap<usize, How>, pieces: usize) -> Option<Mat4> {
    let mut all = how.values().map(|h| if let How::By(m) = h { Some(m) } else { None });
    let first = all.next()??;
    let same = |m: Option<&Mat4>| m.is_some_and(|m| m.iter().zip(first).all(|(a, b)| (a - b).abs() <= 1e-9));
    (how.len() == pieces && all.all(same)).then_some(*first)
}

/// Part `id` moved whole. `rigid`: the lines are read for a move of whole hulls; else by its points, as the form's are.
fn moved_whole(before: &Arc<Design>, c: &Companion, out: &mut Along, id: PartId, by: &Mat4, rigid: bool) -> Result<(), SohError> {
    let design = transform_parts(&out.design, &[id], by)?.0;
    out.design = scaled_tiles_kept(before, c, &design, &[id], by);
    let mesh = before.parts.held(id).and_then(|p| own_mesh(p));
    out.motions.extend(match mesh {
        _ if rigid => Some(HullMotion::Rigid { part: id, m: *by }),
        Some(m) => Some(HullMotion::Moved { part: id, points: once(m.shape.pos.view().iter()).iter().map(|p| [*p, apply_point(by, p)]).collect() }),
        // A lamp of a prop has no faces that a line could lie on.
        None => None,
    });
    out.moved.push(FollowedMoved { part: id, faces: mesh.map_or(0.0, |m| f64::from(m.faces())) });
    out.rigid.push((id, *by));
    Ok(())
}

/// Part `id` with some of its pieces gone elsewhere, every face in its place.
fn remade(before: &Arc<Design>, c: &Companion, out: &mut Along, id: PartId, all: &[Piece], how: BTreeMap<usize, How>) -> Result<(), SohError> {
    // As the edit left it: it may have been painted in the same step.
    let was = before.parts.held(id).and_then(|p| own_mesh(p));
    let Some(m) = out.design.parts.held(id).and_then(|p| own_mesh(p)).filter(|m| was.is_some_and(|w| w.shape.topo.start == m.shape.topo.start)).cloned() else { return Ok(()) };
    let mut from: Vec<Option<(usize, u32)>> = vec![None; m.faces() as usize];
    let (mut made, mut moved): (Vec<Arc<Mesh>>, Vec<Moved>) = (vec![], vec![]);
    for (n, how) in how {
        let Some(piece) = all.get(n) else { continue };
        let own = faces_of(&m, &piece.faces);
        let (new, to) = match how {
            How::By(by) => (transform_faces(&own, &by)?, piece.points.iter().map(|p| apply_point(&by, p)).collect::<Vec<_>>()),
            How::To(to) => {
                let went: Vec<[Vec3; 2]> = piece.points.iter().zip(&to).map(|(p, q)| [*p, *q]).collect();
                let (next, shifts, _) = put(&own, &own, &Places::went(&went), None, false);
                (relight_around(&own, &next, &shifts)?, to)
            }
        };
        piece.faces.iter().zip(0..).for_each(|(f, k)| from[*f as usize] = Some((made.len(), k)));
        moved.extend(piece.points.iter().zip(&to).filter(|(p, q)| p != q).map(|(p, q)| Moved { from: *p, to: *q }));
        made.push(new);
    }
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for (f, from) in (0..).zip(&from) {
        match from {
            Some((n, k)) => b.copy_face(&made[*n], *k),
            None => b.copy_face(&m, f),
        };
    }
    let mesh = tiles_kept(before, c, id, &b.finish(None), &Went::Points(&moved));
    out.design = replace_geometry(&out.design, id, &mesh, &ReplaceGeometryOpts::default())?.0;
    out.motions.push(HullMotion::Moved { part: id, points: moved.iter().map(|x| [x.from, x.to]).collect() });
    out.moved.push(FollowedMoved { part: id, faces: from.iter().flatten().count() as f64 });
    Ok(())
}

/// The linked copies among what went along that don't have the shape of the others any more: only some of them stand on what moved.
fn unlike(c: &Companion, out: &Along) -> Result<BTreeSet<PartId>, SohError> {
    let mut found = BTreeSet::new();
    let reshaped: HashSet<PartId> = out.moved.iter().map(|m| m.part).filter(|id| out.rigid.iter().all(|r| r.0 != *id)).collect();
    let mesh = |id: PartId| out.design.parts.held(id).and_then(|p| own_mesh(p));
    for g in c.links.values() {
        let Some((src, m)) = g.parts.iter().filter(|p| reshaped.contains(&p.id)).find_map(|p| Some((p, mesh(p.id)?))) else { continue };
        let back = invert_affine(&src.matrix)?;
        for p in g.parts.iter().filter(|p| p.id != src.id) {
            let Some(own) = mesh(p.id) else { continue };
            let as_first = transform_faces(m, &multiply(&p.matrix, &back))?;
            let (a, b) = (as_first.shape.pos.view(), own.shape.pos.view());
            if own.corners_len() != m.corners_len() || a.iter().zip(b.iter()).any(|(p, q)| length(&sub(p, q)) > SAME_SHAPE_FT) {
                found.extend([src.id, p.id]);
            }
        }
    }
    Ok(found)
}

impl Told {
    /// "3 pieces of parts 4 and 9".
    fn count(of: &BTreeSet<(PartId, usize)>) -> String {
        let ids: Vec<PartId> = of.iter().map(|x| x.0).collect::<BTreeSet<_>>().into_iter().collect();
        format!("{} {} of {} {}", of.len(), if of.len() == 1 { "piece" } else { "pieces" }, one(&ids, "part", "parts"), list_ids(&ids))
    }

    /// Puts what the user is told in `out`: a note of what was bent, and one warning of what couldn't go along.
    fn say(&self, out: &mut Along) {
        let forms: Vec<PartId> = self.forms.iter().copied().collect();
        let form = format!("{} {}", one(&forms, "part", "parts"), list_ids(&forms));
        let word = |n: usize, a: &'static str, b: &'static str| if n == 1 { a } else { b };
        if !self.bent.is_empty() {
            let n = self.bent.len();
            out.notes.push(format!("The skin of {form} went more than 2 cm off {}, so {} bent to it and {} height over it.", Told::count(&self.bent), word(n, "it was", "they were"), word(n, "keeps its", "keep their")));
        }
        let mut why = vec![];
        if !self.lost.is_empty() {
            let n = self.lost.len();
            why.push(format!("{} stayed where {}, as the hull under {} is gone", Told::count(&self.lost), word(n, "it was", "they were"), word(n, "it", "them")));
        }
        if !self.unfit.is_empty() {
            why.push(format!("the hull under {} has another shape now, and {} flat on it", Told::count(&self.unfit), word(self.unfit.len(), "it no longer lies", "they no longer lie")));
        }
        if !self.held.is_empty() {
            let ids: Vec<PartId> = self.held.iter().copied().collect();
            why.push(format!("{} {} stayed where {}, with the room or the door that {} to", one(&ids, "part", "parts"), list_ids(&ids), word(ids.len(), "it is", "they are"), word(ids.len(), "it belongs", "they belong")));
        }
        if !self.unlike.is_empty() {
            let ids: Vec<PartId> = self.unlike.iter().copied().collect();
            why.push(format!("parts {} are linked copies and no longer alike, as not all of them stand on what changed: the next change to one gives its shape to the others", list_ids(&ids)));
        }
        if why.is_empty() {
            return;
        }
        let parts: BTreeSet<PartId> = self.lost.iter().chain(&self.unfit).map(|x| x.0).chain(self.unlike.iter().copied()).chain(self.held.iter().copied()).collect();
        let parts: Vec<PartId> = parts.into_iter().collect();
        let short = format!("{} {} couldn't quite follow the hull", one(&parts, "Part", "Parts"), list_ids(&parts));
        out.warnings.push(NoteWarning { note: format!("Not everything went along with the hull: {}.", why.join("; ")), short, parts: Some(parts) });
    }
}

// ------------------------------------------------------------------ for the card

/// What stands on a form, for its card.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct StandsOnForm {
    /// Closed bodies: single ones, those in a row of three or more alike, and what is neither.
    pub plates: u32,
    pub ribs: u32,
    pub others: u32,
    /// The parts they are of, ascending.
    pub parts: Vec<PartId>,
}

/// What stands on form `form` and would go along when it changes. Of a linked copy: what stands on this one.
pub fn stands_on_form(d: &Arc<Design>, c: &Arc<Companion>, form: PartId) -> Result<StandsOnForm, SohError> {
    let mut ship = Ship::of(d, c);
    let (mut out, mut parts) = (StandsOnForm::default(), BTreeSet::new());
    if !ship.forms.contains(&form) {
        return Ok(out);
    }
    let mut pieces: BTreeMap<PartId, Vec<usize>> = BTreeMap::new();
    for s in ship.standing(&[form], &HashSet::from([form]))? {
        match s.body.is {
            Moves::Piece(id, n) => pieces.entry(id).or_default().push(n),
            Moves::Parts(ids) => {
                out.others += 1;
                parts.extend(ids);
            }
        }
    }
    for (id, on) in pieces {
        parts.insert(id);
        let Some(m) = d.parts.held(id).and_then(|p| body_mesh(p)) else { continue };
        let sizes = sizes_of(m)?;
        let size = |n: &usize| sizes.get(*n).copied().flatten();
        let alike = |a: &[f64; 2], b: &[f64; 2]| (0..2).all(|k| (a[k] - b[k]).abs() <= ALIKE * a[k].max(b[k]));
        for n in &on {
            match size(n) {
                None => out.others += 1,
                Some(a) if on.iter().filter_map(size).filter(|b| alike(&a, b)).count() >= 3 => out.ribs += 1,
                Some(_) => out.plates += 1,
            }
        }
    }
    out.parts = parts.into_iter().collect();
    Ok(out)
}

/// The form that part `part` stands on as the ship is, by what was set or by what it touches; None for one that stands on nothing.
pub(crate) fn stood_on(s: &State, part: PartId) -> Result<Option<PartId>, SohError> {
    let (d, c) = (s.design(), s.companion());
    match set_on(c, part) {
        Some(StandsOn::Form(f)) => return Ok(Some(f)),
        Some(StandsOn::Nothing) => return Ok(None),
        None => {}
    }
    let mut ship = Ship::of(d, c);
    let others: Vec<PartId> = ship.forms.iter().copied().filter(|f| *f != part).collect();
    // One of several pieces that stand apart goes by the first.
    Ok(ship.standing(&others, &HashSet::new())?.into_iter().find(|x| matches!(&x.body.is, Moves::Parts(ids) if ids.contains(&part)) || matches!(x.body.is, Moves::Piece(id, _) if id == part)).map(|x| x.on))
}

/// The runner's seam from before the follow was written: what stands on a form goes along inside `follow_overlays` (`bodies_along`), so nothing is left
/// to do here.
pub fn follow_bodies(_before: &Arc<Design>, _after: &Arc<Design>, _c: &Arc<Companion>, _motions: &[HullMotion], _told: &ChangeEvent) -> Result<Option<AlongSeam>, SohError> {
    Ok(None)
}

/// What `follow_bodies` would give.
pub struct AlongSeam {
    pub design: Arc<Design>,
    pub told: ChangeEvent,
    pub motions: Vec<HullMotion>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::edits::{AddSectionLoft, HullPartOptions, HullPartOptionsType};
    use crate::build::hull::frames::Frame;
    use crate::build::hull::loft::{LoftCommon, LoftForm, LoftFrame, LoftSection, SectionLoftSpec};
    use crate::build::hull::profiles::ProfileSpec;
    use crate::companion::Axis;
    use crate::interior::proof::empty_ship;
    use crate::model::edit::{run, Edit};

    fn apply_op(s: &State, op: impl Op + 'static) -> State {
        run(&Edit::internal(Arc::new(op)), s, &mut Cx::default()).unwrap().state
    }

    fn rect_profile(w: f64, h: f64) -> ProfileSpec {
        ProfileSpec::Vec2s(vec![[-w, -h], [w, -h], [w, h], [-w, h]])
    }

    #[test]
    fn replacing_axis_loft_leaves_touching_solid_hull_neighbors_unwarped() {
        let s = empty_ship().unwrap();
        // 1. Primary hull: axis loft along Y (10 x 20 x 6 ft, x in [-5, 5], y in [0, 20], z in [-3, 3]).
        let s = apply_op(
            &s,
            AddSectionLoft {
                spec: SectionLoftSpec {
                    common: LoftCommon::default(),
                    form: LoftForm::Axis {
                        axis: Axis::Y,
                        sections: vec![
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 0.0 },
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 10.0 },
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 20.0 },
                        ],
                    },
                },
                opts: HullPartOptions { ty: Some(HullPartOptionsType::Hull), ..Default::default() },
            },
        );
        let hull_id = s.design().parts.iter().last().unwrap().id;

        // 2. Touching frame-lofted closed solid Hull neighbor (form == false, volume < 10% of main hull,
        //    protruding 3 ft out from the starboard side x = 5.0 to x = 8.0).
        let s = apply_op(
            &s,
            AddSectionLoft {
                spec: SectionLoftSpec {
                    common: LoftCommon::default(),
                    form: LoftForm::Frames(vec![
                        LoftFrame {
                            frame: Frame { origin: [5.0, 8.0, 0.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, 1.0] },
                            profile: rect_profile(2.0, 1.5),
                        },
                        LoftFrame {
                            frame: Frame { origin: [8.0, 8.0, 0.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, 1.0] },
                            profile: rect_profile(1.5, 1.0),
                        },
                    ]),
                },
                opts: HullPartOptions { ty: Some(HullPartOptionsType::Hull), ..Default::default() },
            },
        );
        let pod_id = s.design().parts.iter().last().unwrap().id;

        // 3. Touching larger frame-lofted closed solid Hull neighbor (>= 10% of main hull volume, touching y = 20).
        let s = apply_op(
            &s,
            AddSectionLoft {
                spec: SectionLoftSpec {
                    common: LoftCommon::default(),
                    form: LoftForm::Frames(vec![
                        LoftFrame {
                            frame: Frame { origin: [0.0, 20.0, 0.0], u: [0.0, 0.0, 1.0], v: [1.0, 0.0, 0.0] },
                            profile: rect_profile(3.0, 4.5),
                        },
                        LoftFrame {
                            frame: Frame { origin: [0.0, 26.0, 0.0], u: [0.0, 0.0, 1.0], v: [1.0, 0.0, 0.0] },
                            profile: rect_profile(2.0, 3.0),
                        },
                    ]),
                },
                opts: HullPartOptions { ty: Some(HullPartOptionsType::Hull), ..Default::default() },
            },
        );
        let bow_id = s.design().parts.iter().last().unwrap().id;

        // Neither touching closed solid Hull should be auto-claimed as standing on the axis loft.
        let on = stands_on_form(s.design(), s.companion(), hull_id).unwrap();
        assert!(!on.parts.contains(&pod_id) && !on.parts.contains(&bow_id), "unexpected standing parts: {:?}", on.parts);

        let before_pod = own_mesh(s.design().parts.held(pod_id).unwrap()).unwrap().clone();
        let before_bow = own_mesh(s.design().parts.held(bow_id).unwrap()).unwrap().clone();

        // Replace the axis loft with a reshaped cross-section (tapered & taller at midsection).
        let after = apply_op(
            &s,
            AddSectionLoft {
                spec: SectionLoftSpec {
                    common: LoftCommon::default(),
                    form: LoftForm::Axis {
                        axis: Axis::Y,
                        sections: vec![
                            LoftSection { profile: rect_profile(3.0, 4.0), at: 0.0 },
                            LoftSection { profile: rect_profile(5.0, 7.0), at: 10.0 },
                            LoftSection { profile: rect_profile(2.5, 4.5), at: 20.0 },
                        ],
                    },
                },
                opts: HullPartOptions { ty: Some(HullPartOptionsType::Hull), replace: Some(hull_id), ..Default::default() },
            },
        );

        for (id, before) in [(pod_id, before_pod), (bow_id, before_bow)] {
            let now = own_mesh(after.design().parts.held(id).unwrap()).unwrap();
            assert!(Arc::ptr_eq(&before, now), "neighbor Hull part {id} should be untouched");
            assert_eq!(before.shape.pos.view().iter().copied().collect::<Vec<_>>(), now.shape.pos.view().iter().copied().collect::<Vec<_>>());
            assert_eq!(before.nrm.view().iter().copied().collect::<Vec<_>>(), now.nrm.view().iter().copied().collect::<Vec<_>>());
            assert!(signed_volume(now) > 0.0, "neighbor Hull part {id} volume must stay positive");
        }
    }

    #[test]
    fn explicit_stands_on_protruding_solid_moves_rigidly_without_bending() {
        let s = empty_ship().unwrap();
        let s = apply_op(
            &s,
            AddSectionLoft {
                spec: SectionLoftSpec {
                    common: LoftCommon::default(),
                    form: LoftForm::Axis {
                        axis: Axis::Y,
                        sections: vec![
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 0.0 },
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 10.0 },
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 20.0 },
                        ],
                    },
                },
                opts: HullPartOptions { ty: Some(HullPartOptionsType::Hull), ..Default::default() },
            },
        );
        let hull_id = s.design().parts.iter().last().unwrap().id;
        let s = apply_op(
            &s,
            AddSectionLoft {
                spec: SectionLoftSpec {
                    common: LoftCommon::default(),
                    form: LoftForm::Frames(vec![
                        LoftFrame {
                            frame: Frame { origin: [5.0, 10.0, 0.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, 1.0] },
                            profile: rect_profile(1.5, 1.0),
                        },
                        LoftFrame {
                            frame: Frame { origin: [8.0, 10.0, 0.0], u: [0.0, 1.0, 0.0], v: [0.0, 0.0, 1.0] },
                            profile: rect_profile(1.5, 1.0),
                        },
                    ]),
                },
                opts: HullPartOptions { ty: Some(HullPartOptionsType::Hull), ..Default::default() },
            },
        );
        let pod_id = s.design().parts.iter().last().unwrap().id;
        // Explicitly attach the protruding solid via setStandsOn.
        let s = apply_op(&s, SetStandsOn { part: pod_id, on: Some(StandsOn::Form(hull_id)) });
        let before_pts: Vec<Vec3> = own_mesh(s.design().parts.held(pod_id).unwrap()).unwrap().shape.pos.view().iter().copied().collect();
        let before_vol = signed_volume(own_mesh(s.design().parts.held(pod_id).unwrap()).unwrap());

        // Reshape the loft so the skin bends strongly where the pod touches it.
        let after = apply_op(
            &s,
            AddSectionLoft {
                spec: SectionLoftSpec {
                    common: LoftCommon::default(),
                    form: LoftForm::Axis {
                        axis: Axis::Y,
                        sections: vec![
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 0.0 },
                            LoftSection { profile: rect_profile(5.0, 8.0), at: 10.0 },
                            LoftSection { profile: rect_profile(3.0, 5.0), at: 20.0 },
                        ],
                    },
                },
                opts: HullPartOptions { ty: Some(HullPartOptionsType::Hull), replace: Some(hull_id), ..Default::default() },
            },
        );
        let now_mesh = own_mesh(after.design().parts.held(pod_id).unwrap()).unwrap();
        let now_pts: Vec<Vec3> = now_mesh.shape.pos.view().iter().copied().collect();
        // Shape must stay rigid (pairwise distances preserved, positive volume, no vertex ripped).
        for i in 0..before_pts.len() {
            for j in 0..i {
                let d0 = length(&sub(&before_pts[i], &before_pts[j]));
                let d1 = length(&sub(&now_pts[i], &now_pts[j]));
                assert!((d0 - d1).abs() < 1e-5, "protruding solid warped: distance {d0} -> {d1}");
            }
        }
        assert!((signed_volume(now_mesh) - before_vol).abs() < 1e-3);
    }
}
