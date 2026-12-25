// SPDX-License-Identifier: MIT
//! What the page draws: the arrays `partGeometry` makes today (app/src/renderer/view/ship-scene.ts), number for number,
//! and the wire and the welded view beside them.
//!
//! **The drawing arrays.** Triangles in groups by look, the looks in the order they first appear, each group's triangles in
//! the order of the faces. A triangle (a, b, c) is given as (a, c, b). One whose corners aren't three finite points is left
//! out. All f32, and a copy of its own the caller keeps:
//! ```text
//! position 3  a corner's place             normal   3  the stored one at length 1; the drawn side's flat one where it is 0
//! uv       2  Base layer                   paint    4  r, g, b, how much (paint_of_attr)
//! glow     3  corner_glow                  shine    2  shine, reflectivity
//! effectUv 2, effectInt 1                  corner_effect; 0, 0 and 1 for a face that shows no effect
//! drawnToFace i32, drawnToTri i32          by drawn triangle: its face in the list drawn, and its place among that face's
//! triCounts u32                            by face of that list: all its stored triangles, drawn or not
//! ```
//! A group's `start` and `count` are in corners. Two faces are of one group when slot, opacity, glow, `own` and effect are
//! the same. The list drawn is `viewFaces`' (app/src/shared/view-faces.ts, which moves here): not the stored list.

use super::{ops, On};
use crate::api::plain_out::plain;
use crate::boundary::Fill;
use crate::build::hull::elements::{topology as welded, MeshElements, MeshTopology};
use crate::build::hull::faces::flat_surface as surface_of;
use crate::build::hull::falloff::distances;
use crate::build::hull::fold::folds_ahead;
use crate::build::hull::knife::{knife_lines, knife_ways, KnifeOn};
use crate::build::hull::slide::{rails_of, SlideKind};
use crate::format::design::Design;
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::format::part_types::{DOOR, LANDING_GEAR, SKETCH, TURRET};
use crate::format::parts::{Part, PartId, PartKind, StateId};
use crate::js::jsmath::hypot3;
use crate::mesh::{Attrs, Mesh, V3};
use crate::model::bodies::in_ship;
use crate::model::commands::{effect_intensity_of, effect_uv_of, faces_of};
use crate::model::state_parts::decode_state_meshes;
use crate::ops::Ops;
use crate::render::effect_clock::{effect_image, EffectDesign, EffectState, EFFECT_CLOCK_START};
use crate::render::face_colours::{designer_faces, FaceColorOptions};
use crate::render::hull_states::HULL_EFFECT;
use crate::render::lighting::Look;
use crate::render::own_image::{drawn_in_designer, sketch_path};
use crate::render::own_textures::is_own_textured;
use crate::render::scene::{corner_glow, designer_state, draw_groups, finite_tri, preview_state, solid_faces, DoorsShown};
use crate::render::theme::{face_paint, theme_rgb};
use crate::vec3::Vec3;
use crate::model::args::FromValue;
use crate::wire::{SohError, Value};
use std::collections::HashMap;
use std::sync::Arc;

pub fn register(ops: &mut Ops) {
    ops!(ops,
        "draw.list" => list,
        "draw.part" => part,
        "draw.faces" => faces,
        "draw.toPoint" => to_point,
        "draw.wire" => wire,
        "draw.topology" => topology,
        "draw.folds" => folds,
        "draw.flatSurface" => flat_surface,
        "draw.slide" => slide,
        "draw.reach" => reach,
        "draw.knife" => knife,
    );
}

pub struct OnAsk {
    pub on: On,
}
/// A part as the view draws it; with `state`, a door's, gear's, lift's or turret's mesh of that state (`stateShownFaces`).
pub struct DrawAsk {
    pub on: On,
    pub part: PartId,
    pub state: Option<StateId>,
}
/// Faces of no design: a loft's preview.
pub struct FacesAsk {
    pub faces: Arc<Mesh>,
    pub slots: Vec<u8>,
}
pub struct DrawArrays {
    pub position: Arc<[f32]>,
    pub normal: Arc<[f32]>,
    pub uv: Arc<[f32]>,
    pub paint: Arc<[f32]>,
    pub glow: Arc<[f32]>,
    pub shine: Arc<[f32]>,
    pub effect_uv: Arc<[f32]>,
    pub effect_int: Arc<[f32]>,
    pub drawn_to_face: Arc<[i32]>,
    pub drawn_to_tri: Arc<[i32]>,
    pub tri_counts: Arc<[u32]>,
    pub groups: Vec<DrawGroup>,
    /// How many faces show a color of the theme.
    pub themed: u32,
}
pub struct DrawGroup {
    pub start: u32,
    pub count: u32,
    pub slot: u8,
    pub opacity: f64,
    /// 1 for a face drawn fully lit.
    pub glow: f64,
    /// The part's own picture covers it: the page has the picture's key (`ownPicture`).
    pub own: bool,
    /// The surface effect it shows a frame of, 0 for none.
    pub effect: u32,
}
/// app/src/shared/wire-edges.ts WireEdges.
pub struct WireEdges {
    pub ends: Arc<[u32]>,
    pub faces: Arc<[i32]>,
}
/// app/src/shared/packed-topology.ts PackedTopology, of the part's own stored faces (edit mode's), a lift's where its stop has them.
pub struct PackedTopology {
    pub part: PartId,
    pub points: Arc<[f64]>,
    pub edges: Arc<[u32]>,
    pub face_starts: Arc<[u32]>,
    pub face_ids: Arc<[u32]>,
    pub corner_starts: Arc<[u32]>,
    pub triangles: Arc<[u32]>,
    /// For each stored face, the number of the face it is of.
    pub face: Arc<[u32]>,
    /// The faces' loops end to end, by point: loop k is of the face numbered `loop_faces[k]`, from `loop_starts[k]` on. A face's
    /// outer loop comes first, then its holes.
    pub loop_faces: Arc<[u32]>,
    pub loop_starts: Arc<[u32]>,
    pub loop_points: Arc<[u32]>,
    /// The edges inside faces, two points each.
    pub inner: Arc<[u32]>,
}
/// Points, edges or faces of a part that a drag is about to move: what `moveElements` takes.
pub struct FoldsAsk {
    pub on: On,
    pub part: PartId,
    pub elements: Value,
}
/// The faces that fold as soon as those leave their plane, in the points of `draw.topology`.
pub struct FoldsShown {
    /// Their numbers, ascending.
    pub faces: Arc<[u32]>,
    /// The creases, two points each.
    pub creases: Arc<[u32]>,
    /// The triangles each is then cut into, three points each: those of face k from triangle `starts[k]` on.
    pub starts: Arc<[u32]>,
    pub triangles: Arc<[u32]>,
}
pub struct SurfaceAsk {
    pub on: On,
    pub part: PartId,
    /// Any stored face of it.
    pub face: u32,
}
/// Points or edges about to slide, and which way is ahead (`slideElements`' `side`).
pub struct SlideAsk {
    pub on: On,
    pub part: PartId,
    pub elements: Value,
    pub side: Option<Vec3>,
}
/// Where they can go, in the points of `draw.topology`: each point on straight rails that begin where it is.
pub struct SlideShown {
    /// Edges have two rails a point, the side of factors above 0 first; one that ends where it begins leads nowhere. Points have
    /// one for each of their edges.
    pub edges: bool,
    /// The points that slide, ascending.
    pub points: Arc<[u32]>,
    /// The rails of point k run from `starts[k]` on.
    pub starts: Arc<[u32]>,
    /// By rail, where it ends: three numbers.
    pub to: Arc<[f64]>,
    /// By rail, the point it ends in; -1 for a place inside a face.
    pub ends: Arc<[i32]>,
    /// The place in `points` of the one `even` measures by.
    pub first: u32,
}
/// Points, edges or faces that proportional editing starts from.
pub struct ReachAsk {
    pub on: On,
    pub part: PartId,
    pub elements: Value,
    /// Over the surface, not through space.
    pub connected: bool,
}
/// A line of the knife, or several, that may not be finished.
pub struct KnifeAsk {
    pub on: On,
    pub part: PartId,
    /// What `knifeCut` takes: { lines }.
    pub cut: Value,
}
/// The lines as they run over the surface.
pub struct KnifeShown {
    /// Three numbers a place, line after line: line k's from place `starts[k]` on.
    pub places: Arc<[f64]>,
    pub starts: Arc<[u32]>,
    /// By place, what it is on: 0 a point of the part, 1 an edge, 2 inside a face.
    pub on: Arc<[u8]>,
    /// By place, whether the way on from it parts a face. 0 for a loose end, and for a line's last place.
    pub cuts: Arc<[u8]>,
    /// Where a line can't go on, if anywhere: the edit would refuse. The ways end there.
    pub stop: Option<KnifeStopShown>,
}
pub struct KnifeStopShown {
    pub line: u32,
    /// The point of that line it had passed last.
    pub after: u32,
    pub at: Vec3,
    /// In words for the user.
    pub why: String,
}
plain! {
    SlideAsk { on, part, elements, side }
    SlideShown { edges, points, starts, to, ends, first }
    ReachAsk { on, part, elements, connected }
    KnifeAsk { on, part, cut }
    KnifeShown { places, starts, on, cuts, stop }
    KnifeStopShown { line, after, at, why }
    OnAsk { on }
    DrawAsk { on, part, state }
    FacesAsk { faces, slots }
    DrawArrays { position, normal, uv, paint, glow, shine, effect_uv, effect_int, drawn_to_face, drawn_to_tri, tri_counts, groups, themed }
    DrawGroup { start, count, slot, opacity, glow, own, effect }
    WireEdges { ends, faces }
    PackedTopology { part, points, edges, face_starts, face_ids, corner_starts, triangles, face, loop_faces, loop_starts, loop_points, inner }
    FoldsAsk { on, part, elements }
    FoldsShown { faces, creases, starts, triangles }
    SurfaceAsk { on, part, face }
}

/// The ids of the parts the view draws, in file order (`drawnParts`).
pub fn list(a: OnAsk) -> Result<Arc<[u32]>, SohError> {
    let d = a.on.0.design();
    let mut out = vec![];
    for p in d.parts.iter() {
        // Of two parts with one id the game holds the last.
        if d.parts.held(p.id).is_some_and(|q| Arc::ptr_eq(p, q)) && is_drawn(d, p)? {
            out.push(u32::from(p.id.0));
        }
    }
    Ok(out.into())
}

/// None for a part that draws nothing. A part whose faces hold no triangle that can be drawn gives arrays with no group.
pub fn part(a: DrawAsk) -> Result<Option<DrawArrays>, SohError> {
    shown_of(&a)?.map(|s| arrays(&s)).transpose()
}

pub fn faces(a: FacesAsk) -> Result<DrawArrays, SohError> {
    if a.slots.len() != a.faces.faces() as usize {
        return Err(SohError::arg(format!("{} faces are drawn with a slot each, not {}", a.faces.faces(), a.slots.len())));
    }
    arrays(&Shown { faces: a.faces, slots: Some(a.slots), own: None, lit: None, ship: None })
}

/// By drawn corner, its welded point in the view of the list drawn. Apart from the arrays, as it welds the part.
pub fn to_point(a: DrawAsk) -> Result<Option<Arc<[i32]>>, SohError> {
    shown_of(&a)?.map(|s| points_of(&s)).transpose()
}

pub(super) fn points_of(s: &Shown) -> Result<Arc<[i32]>, SohError> {
    let (plan, t) = (Plan::of(s)?, welded(&s.faces));
    let corners = plan.face.iter().zip(&plan.tri).flat_map(|(f, k)| {
        let [a, b, c] = t.corners[*f as usize][*k as usize];
        [a as i32, c as i32, b as i32]
    });
    Ok(corners.collect())
}

pub fn wire(a: DrawAsk) -> Result<Option<WireEdges>, SohError> {
    Ok(shown_of(&a)?.map(|s| wire_of(&s.faces, welded(&s.faces))))
}

pub fn topology(a: DrawAsk) -> Result<Option<PackedTopology>, SohError> {
    let d = a.on.0.design();
    let Some(p) = d.parts.held(a.part) else { return Ok(None) };
    let faces = match a.state {
        Some(st) => state_mesh(p, st).cloned(),
        None if p.kind() == PartKind::Path => None,
        None => Some(in_ship(p, &faces_of(d, a.part, None)?)).filter(|m| m.faces() > 0),
    };
    Ok(faces.map(|m| packed(a.part, welded(&m))))
}

/// Asked once, when a drag starts. None for a part that is gone or has no faces.
pub fn folds(a: FoldsAsk) -> Result<Option<FoldsShown>, SohError> {
    let Some(m) = own_faces(&a.on, a.part)? else { return Ok(None) };
    let what = format!("can't move points of part {}", a.part);
    let r = folds_ahead(&m, &MeshElements::from_value(&a.elements, &what)?, &what)?;
    let mut starts = vec![0];
    starts.extend(r.iter().scan(0, |n, f| {
        *n += f.tris.len() as u32;
        Some(*n)
    }));
    Ok(Some(FoldsShown {
        faces: r.iter().map(|f| f.face).collect(),
        creases: r.iter().flat_map(|f| f.creases.as_flattened()).copied().collect(),
        starts: starts.into(),
        triangles: r.iter().flat_map(|f| f.tris.as_flattened()).copied().collect(),
    }))
}

/// The double click: the stored faces of the flat surface a face lies in, over paint and texture borders.
pub fn flat_surface(a: SurfaceAsk) -> Result<Option<Arc<[u32]>>, SohError> {
    let Some(m) = own_faces(&a.on, a.part)? else { return Ok(None) };
    if a.face >= m.faces() {
        return Err(SohError::arg(format!("part {} has no face {}", a.part, a.face)));
    }
    Ok(Some(surface_of(&m, a.face).into()))
}

/// The rails of a slide. Asked when it starts, and for points again whenever the pick changes. None for a part that is gone or
/// has no faces, as the two below.
pub fn slide(a: SlideAsk) -> Result<Option<SlideShown>, SohError> {
    let Some(m) = own_faces(&a.on, a.part)? else { return Ok(None) };
    let what = format!("can't slide points of part {}", a.part);
    let r = rails_of(&m, &MeshElements::from_value(&a.elements, &what)?, a.side.as_ref(), &what)?;
    let mut starts = vec![0];
    starts.extend(r.rails.iter().scan(0, |n, l| {
        *n += l.len() as u32;
        Some(*n)
    }));
    let rails = || r.rails.iter().flatten();
    Ok(Some(SlideShown {
        edges: r.kind == SlideKind::Edges,
        points: r.points.into(),
        starts: starts.into(),
        to: rails().flat_map(|l| l.to).collect(),
        ends: rails().map(|l| l.end.map_or(-1, |p| p as i32)).collect(),
        first: r.first as u32,
    }))
}

/// By point of `draw.topology`, how far it is from the nearest one named, in feet; infinite where nothing leads. Asked once,
/// when a drag starts: the reach and the shape of the falloff are the page's to weigh by.
pub fn reach(a: ReachAsk) -> Result<Option<Arc<[f64]>>, SohError> {
    let Some(m) = own_faces(&a.on, a.part)? else { return Ok(None) };
    let what = format!("can't move points of part {}", a.part);
    Ok(Some(distances(&m, &MeshElements::from_value(&a.elements, &what)?, a.connected, &what)?.into()))
}

/// How the knife's lines run. For the line under the pointer the page asks with that one alone.
pub fn knife(a: KnifeAsk) -> Result<Option<KnifeShown>, SohError> {
    let Some(m) = own_faces(&a.on, a.part)? else { return Ok(None) };
    let what = format!("can't cut with the knife in part {}", a.part);
    let r = knife_ways(&m, &knife_lines(&a.cut, &what)?, &what)?;
    let mut starts = vec![0];
    starts.extend(r.ways.iter().scan(0, |n, w| {
        *n += w.places.len() as u32;
        Some(*n)
    }));
    let places = || r.ways.iter().flat_map(|w| &w.places);
    let kind = |on: KnifeOn| match on {
        KnifeOn::Point(_) => 0,
        KnifeOn::Edge(_) => 1,
        KnifeOn::Face(_) => 2,
    };
    Ok(Some(KnifeShown {
        places: places().flat_map(|p| p.at).collect(),
        starts: starts.into(),
        on: places().map(|p| kind(p.on)).collect(),
        cuts: r.ways.iter().flat_map(|w| (0..w.places.len()).map(|i| u8::from(w.cuts.get(i) == Some(&true)))).collect(),
        stop: r.stop.map(|s| KnifeStopShown { line: s.line as u32, after: s.after as u32, at: s.at, why: s.why }),
    }))
}

/// The faces `draw.topology` numbers.
fn own_faces(on: &On, part: PartId) -> Result<Option<Arc<Mesh>>, SohError> {
    let d = on.0.design();
    let Some(p) = d.parts.held(part).filter(|p| p.kind() != PartKind::Path) else { return Ok(None) };
    Ok(Some(in_ship(p, &faces_of(d, part, None)?)).filter(|m| m.faces() > 0))
}

// ------------------------------------------------------------------ which faces are drawn

/// Faces as the view draws them. Left out: each face's own slot, and no face own or lit.
pub(super) struct Shown {
    pub(super) faces: Arc<Mesh>,
    slots: Option<Vec<u8>>,
    /// The part's own picture covers the face.
    own: Option<Vec<bool>>,
    /// The face draws at full self-illumination whatever it stores.
    lit: Option<Vec<bool>>,
    /// Drawn as a ship draws it, not as the designer does.
    pub(super) ship: Option<OnShip>,
}

/// How a ship draws a part, beside its faces (render/scene.rs `face_look`).
#[derive(Clone, Copy)]
pub(super) struct OnShip {
    /// It has a picture of its own.
    pub(super) own: bool,
    /// Its picture shines by itself.
    pub(super) bright: bool,
    /// A station: its picture whole on every face, whatever they store.
    pub(super) bare: bool,
}

impl Shown {
    pub(super) fn on_ship(faces: Arc<Mesh>, how: OnShip) -> Shown {
        Shown { faces, slots: None, own: None, lit: None, ship: Some(how) }
    }
}

/// The state parts the view draws as the designer does, whole: a turret's base and gun, then its own pass; a door's and
/// landing gear's stored mesh.
fn designer_whole(ty: u8) -> bool {
    matches!(ty, TURRET | DOOR | LANDING_GEAR)
}

/// What a ship draws of a part, where the view goes by that: None for a part only the designer draws, or draws in its way.
fn ship_faces(p: &Arc<Part>) -> Result<Option<Arc<Mesh>>, SohError> {
    if designer_whole(p.ty) { Ok(None) } else { solid_faces(p, preview_state(), true, &DoorsShown::new()) }
}

/// Whether `view_faces` gives something, without making its lists.
pub(super) fn is_drawn(d: &Arc<Design>, p: &Arc<Part>) -> Result<bool, SohError> {
    if !drawn_in_designer(d, p.id) {
        return Ok(false);
    }
    if ship_faces(p)?.is_some() {
        return Ok(true);
    }
    let Some(faces) = solid_faces(p, designer_state(), false, &DoorsShown::new())? else { return Ok(false) };
    Ok(draw_groups(p, &faces, false)?.iter().any(|g| g.faces.corners_len() > 0))
}

/// `viewFaces` (app/src/shared/view-faces.ts): what the view draws of a part, as the game's designer draws it. None for a
/// part the designer leaves out or that draws nothing. A part a ship draws keeps a ship's faces, which are the designer's
/// too; a turret, a door and landing gear take the designer's whole (AuScStatePart::RenderTriangles, OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:10530-10537), and so does a part only the designer draws. A Sketch's slot-0 faces are
/// own whether or not its image can be read.
pub(super) fn view_faces(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Shown>, SohError> {
    if !drawn_in_designer(d, p.id) {
        return Ok(None);
    }
    let ship = ship_faces(p)?;
    // Only a part with a picture of its own has faces that are own or lit: the others need no second look at every face.
    let designer = if ship.is_none() || is_own_textured(p.ty, &Look::Edit) { designer_faces(d, p.id, &FaceColorOptions::default())? } else { None };
    Ok(match (ship, designer) {
        (Some(faces), designer) => {
            let (own, lit) = designer.filter(|x| Arc::ptr_eq(&x.faces, &faces)).map(|x| (x.own, x.lit)).unzip();
            Some(Shown { faces, slots: None, own, lit, ship: None })
        }
        // A list with no triangle (a door stored in a state it has no mesh for) draws nothing.
        (None, Some(x)) if x.faces.corners_len() > 0 => {
            let own = if p.ty == SKETCH && sketch_path(d, p.id).is_some() { x.slots.iter().map(|s| *s == 0).collect() } else { x.own };
            Some(Shown { faces: x.faces, slots: None, own: Some(own), lit: Some(x.lit), ship: None })
        }
        _ => None,
    })
}

/// A state part's mesh of a state; None when it stores none, has no states or doesn't decode.
fn state_mesh(p: &Part, st: StateId) -> Option<&Arc<Mesh>> {
    if p.kind() != PartKind::State {
        return None;
    }
    decode_state_meshes(p).ok()??.meshes.iter().find(|m| m.state == st).map(|m| &m.mesh)
}

fn shown_of(a: &DrawAsk) -> Result<Option<Shown>, SohError> {
    let d = a.on.0.design();
    let Some(p) = d.parts.held(a.part) else { return Ok(None) };
    match a.state {
        Some(st) => Ok(state_mesh(p, st).map(|m| Shown { faces: m.clone(), slots: None, own: None, lit: None, ship: None })),
        None => view_faces(d, p),
    }
}

// ------------------------------------------------------------------ the arrays

/// What an attribute block says of how its faces are drawn.
#[derive(Clone, Copy)]
struct Block {
    slot: u8,
    opacity: f64,
    glow: f64,
    effect: u32,
    paint: [f32; 4],
    polish: [f32; 2],
    themed: bool,
}

/// Each block of a mesh read once, however many faces have it.
fn blocks(a: &Attrs, ship: Option<OnShip>) -> Result<Vec<Block>, SohError> {
    let theme = theme_rgb(None)?;
    let bare = ship.is_some_and(|s| s.bare);
    let of = |n: usize| {
        let a = decode_face_attr(a.block(n))?;
        let paint = face_paint(a.color_theme, a.paint.as_ref().filter(|_| !bare), &theme);
        let effect = a.surface_effect.unwrap_or(0);
        // One the designer shows a frame of; not the hull's (31), nor a number past the game's. A ship shows the hull's too.
        let shows = effect_image(f64::from(effect), EffectState::High, &EFFECT_CLOCK_START, 0.0, &EffectDesign::default()).is_some() || (ship.is_some() && effect == HULL_EFFECT);
        Ok(Block {
            slot: shown_slot(a.tex_index),
            opacity: if bare { 1.0 } else { a.opacity.map_or(1.0, f64::from) },
            glow: a.self_illumination.map_or(0.0, f64::from),
            effect: if shows && !bare { u32::from(effect) } else { 0 },
            paint: paint.map(|x| x as f32),
            polish: [a.shine.unwrap_or(0.0), a.reflectivity.unwrap_or(0.0)],
            themed: paint[3] > 0.0 && a.color_theme.is_some_and(|t| usize::from(t) < theme.len()),
        })
    };
    (0..a.blocks()).map(of).collect()
}

/// A number as JavaScript writes it, for telling looks apart: -0 is 0, and every NaN is one.
fn same_text(x: f64) -> u64 {
    if x.is_nan() { f64::NAN.to_bits() } else { (x + 0.0).to_bits() }
}

/// Which triangles are drawn, in the order they are drawn in.
struct Plan {
    blocks: Vec<Block>,
    groups: Vec<DrawGroup>,
    /// By drawn triangle: its face, and its place among that face's.
    face: Vec<i32>,
    tri: Vec<i32>,
    themed: u32,
}

const NO_GROUP: u32 = u32::MAX;

impl Plan {
    fn of(s: &Shown) -> Result<Plan, SohError> {
        let (m, pos) = (&s.faces, s.faces.shape.pos.view());
        let blocks = blocks(&m.attrs, s.ship)?;
        let on = |list: &Option<Vec<bool>>, f: u32| list.as_ref().is_some_and(|l| l[f as usize]);
        let (mut groups, mut themed): (Vec<DrawGroup>, u32) = (vec![], 0);
        let mut by_look = HashMap::new();
        let mut last = None;
        let mut group_of = vec![NO_GROUP; m.faces() as usize];
        for f in 0..m.faces() {
            let n = pos.tris_of(m.tris(f)).filter(|t| finite_tri(*t)).count() as u32;
            if n == 0 {
                continue;
            }
            let b = &blocks[m.attrs.block_of(f)];
            let slot = s.slots.as_ref().map_or(b.slot, |l| l[f as usize]);
            let (own, lit) = match s.ship {
                Some(o) => (o.own && (slot == 0 || o.bare), o.own && o.bright),
                None => (on(&s.own, f), on(&s.lit, f)),
            };
            let glow = if lit { 1.0 } else { b.glow };
            let look = (slot, same_text(b.opacity), same_text(glow), own, b.effect);
            let g = match last {
                Some((l, g)) if l == look => g,
                _ => *by_look.entry(look).or_insert_with(|| {
                    groups.push(DrawGroup { start: 0, count: 0, slot, opacity: b.opacity, glow, own, effect: b.effect });
                    groups.len() - 1
                }),
            };
            last = Some((look, g));
            groups[g].count += 3 * n;
            group_of[f as usize] = g as u32;
            themed += u32::from(b.themed);
        }
        let mut start = 0;
        for g in &mut groups {
            g.start = start;
            start += g.count;
        }
        // Where the next triangle of each group goes.
        let mut next: Vec<usize> = groups.iter().map(|g| g.start as usize / 3).collect();
        let (mut face, mut tri) = (vec![0; start as usize / 3], vec![0; start as usize / 3]);
        for (f, &g) in group_of.iter().enumerate().filter(|(_, g)| **g != NO_GROUP) {
            for (k, _) in pos.tris_of(m.tris(f as u32)).enumerate().filter(|(_, t)| finite_tri(*t)) {
                let at = &mut next[g as usize];
                face[*at] = f as i32;
                tri[*at] = k as i32;
                *at += 1;
            }
        }
        Ok(Plan { blocks, groups, face, tri, themed })
    }
}

/// The unit normal of the side of a triangle the game draws (app/src/shared/drawn-triangles.ts drawnNormal): its corners
/// run clockwise seen from there, so (c - a) x (b - a). No area gives zeros.
fn drawn_normal([a, b, c]: [&V3; 3]) -> Vec3 {
    let (e1, e2) = ([c[0] - a[0], c[1] - a[1], c[2] - a[2]], [b[0] - a[0], b[1] - a[1], b[2] - a[2]]);
    let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    let l = hypot3(n[0], n[1], n[2]);
    if l > 0.0 { n.map(|x| x / l) } else { n }
}

pub(super) fn arrays(s: &Shown) -> Result<DrawArrays, SohError> {
    let plan = Plan::of(s)?;
    let m = &s.faces;
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let corners = 3 * plan.face.len();
    let floats = |each: usize| Fill::<f32>::new(corners * each);
    let (mut position, mut normal, mut uv, mut paint) = (floats(3), floats(3), floats(2), floats(4));
    let (mut glow, mut shine, mut effect_uv, mut effect_int) = (floats(3), floats(2), floats(2), floats(1));
    for g in &plan.groups {
        for k in g.start as usize / 3..(g.start + g.count) as usize / 3 {
            let f = plan.face[k] as u32;
            let t = m.tris(f).start + plan.tri[k] as u32;
            let b = &plan.blocks[m.attrs.block_of(f)];
            let q = pos.tri(t);
            let mut flat = None;
            for i in [0usize, 2, 1] {
                let c = 3 * t + i as u32;
                position.extend_from_slice(&q[i].map(|x| x as f32));
                let n = nrm.at(c);
                let l = hypot3(n[0], n[1], n[2]);
                let n = if l > 1e-9 && l.is_finite() { n.map(|x| x / l) } else { *flat.get_or_insert_with(|| drawn_normal(q)) };
                normal.extend_from_slice(&n.map(|x| x as f32));
                uv.extend_from_slice(&m.uv.at(c).map(|x| x as f32));
                paint.extend_from_slice(&b.paint);
                shine.extend_from_slice(&b.polish);
                let x = m.trailer(c);
                glow.extend_from_slice(&if s.ship.is_some_and(|o| o.bare) { [0.0; 3] } else { corner_glow(x)?.map(|x| x as f32) });
                // A face with no effect needs neither its place nor its strength.
                if g.effect != 0 {
                    effect_uv.extend_from_slice(&effect_uv_of(x).map(|x| x as f32));
                    effect_int.push(effect_intensity_of(x) as f32);
                } else {
                    effect_uv.extend_from_slice(&[0.0; 2]);
                    effect_int.push(1.0);
                }
            }
        }
    }
    Ok(DrawArrays {
        position: position.done(),
        normal: normal.done(),
        uv: uv.done(),
        paint: paint.done(),
        glow: glow.done(),
        shine: shine.done(),
        effect_uv: effect_uv.done(),
        effect_int: effect_int.done(),
        drawn_to_face: plan.face.into(),
        drawn_to_tri: plan.tri.into(),
        tri_counts: (0..m.faces()).map(|f| m.tris(f).len() as u32).collect(),
        groups: plan.groups,
        themed: plan.themed,
    })
}

// ------------------------------------------------------------------ the welded view

/// `wireOfTopology` (app/src/shared/wire-edges.ts): each edge's two ends, each as the first drawable corner at that point
/// (3 times the stored triangle, counted over all faces, and the corner), and the two faces that use it: -1 for none, -2 in
/// the second place for more than two. An edge with an end no drawable triangle holds is left out.
fn wire_of(m: &Mesh, t: &MeshTopology) -> WireEdges {
    let n = t.points.len();
    let mut first = vec![None; n];
    // The topology has every stored triangle, in order.
    for (k, (c, q)) in t.corners.iter().flatten().zip(m.shape.pos.view().tris()).enumerate() {
        if finite_tri(q) {
            for (j, p) in c.iter().enumerate() {
                first[*p as usize].get_or_insert((3 * k + j) as u32);
            }
        }
    }
    // The edges by their lower end, to find the one a triangle's side lies on.
    let ends = |e: &[u32; 2]| (e[0].min(e[1]) as usize, e[0].max(e[1]));
    let mut from = vec![0u32; n + 1];
    for e in &t.edges {
        from[ends(e).0 + 1] += 1;
    }
    for p in 0..n {
        from[p + 1] += from[p];
    }
    let mut next = from.clone();
    let mut at = vec![(0u32, 0u32); t.edges.len()];
    for (i, e) in t.edges.iter().enumerate() {
        let (lo, hi) = ends(e);
        at[next[lo] as usize] = (hi, i as u32);
        next[lo] += 1;
    }
    let mut users = vec![[-1i32; 2]; t.edges.len()];
    for (f, tris) in t.corners.iter().enumerate() {
        let f = f as i32;
        for c in tris {
            for j in 0..3 {
                let (lo, hi) = ends(&[c[j], c[(j + 1) % 3]]);
                let Some((_, e)) = at[from[lo] as usize..from[lo + 1] as usize].iter().find(|x| x.0 == hi) else { continue };
                let u = &mut users[*e as usize];
                if u[0] == -1 {
                    u[0] = f;
                } else if u[0] != f && u[1] != f {
                    u[1] = if u[1] == -1 { f } else { -2 };
                }
            }
        }
    }
    let (mut out, mut used) = (vec![], vec![]);
    for (e, u) in t.edges.iter().zip(&users) {
        if let (Some(a), Some(b)) = (first[e[0] as usize], first[e[1] as usize]) {
            out.extend([a, b]);
            used.extend(u);
        }
    }
    WireEdges { ends: out.into(), faces: used.into() }
}

/// `packTopology` (app/src/shared/packed-topology.ts).
fn packed(part: PartId, t: &MeshTopology) -> PackedTopology {
    /// Where each list starts in all of them end to end, and one more for the end.
    fn starts<'a, T: 'a>(lists: impl IntoIterator<Item = &'a Vec<T>>) -> Arc<[u32]> {
        let mut at = 0;
        let mut out = vec![0];
        for l in lists {
            at += l.len() as u32;
            out.push(at);
        }
        out.into()
    }
    PackedTopology {
        part,
        points: t.points.as_flattened().into(),
        edges: t.edges.as_flattened().into(),
        face_starts: starts(&t.faces),
        face_ids: t.faces.iter().flatten().copied().collect(),
        corner_starts: starts(&t.corners),
        triangles: t.corners.iter().flatten().flatten().copied().collect(),
        face: t.face.clone().into(),
        loop_faces: t.outlines.iter().flat_map(|(f, loops)| loops.iter().map(move |_| *f)).collect(),
        loop_starts: starts(t.outlines.iter().flat_map(|o| &o.1)),
        loop_points: t.outlines.iter().flat_map(|o| &o.1).flatten().copied().collect(),
        inner: t.inner.as_flattened().into(),
    }
}
