// SPDX-License-Identifier: MIT
//! What the page draws of a body and picks on, packed, and what the column says of a pick.

use super::curve::curve;
use super::cutters::shape_of;
use super::from_mesh::found;
use super::make::{picked, picked_on};
use super::net::{pair, placed, Net, Picked};
use super::patch::kind_of;
use super::skin::{skin, Skin};
use crate::build::hull::edits::editable_part;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::fold::{fitted_plane, FACE_FLAT_FT};
use crate::build::hull::select::{resolve_faces, EdgeRef, FaceSelector};
use crate::build::hull::welded_view::welded_view;
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::geometry::rasterise::fuzzy_eq;
use crate::interior::body_room::net_shown;
use crate::interior::cuts::whole_of;
use crate::model::edit::State;
use crate::vec3::{sub, Vec3};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// A body as the page draws it (packages/core-rs/src/api/bodies.ts `BodyView`), in the ship. Lists that go together are in the record's order, and an index into one is
/// the place in it, not an id.
pub struct BodyView {
    /// Three corners a triangle, three numbers a corner, wound as a part's faces are.
    pub positions: Arc<[f32]>,
    pub normals: Arc<[f32]>,
    /// For each triangle, the index of its area.
    pub area: Arc<[u32]>,
    pub point_ids: Arc<[u32]>,
    /// Three numbers a point.
    pub points: Arc<[f64]>,
    pub line_ids: Arc<[u32]>,
    /// Two a line: the indices of its points.
    pub ends: Arc<[u32]>,
    /// For each line 1 where it is hard (`Net::is_hard`), 0 where it is soft.
    pub hard: Arc<[u8]>,
    /// The lines as they are drawn, one after another: three numbers a place, from the first end to the second.
    pub curves: Arc<[f64]>,
    /// Where each line begins in `curves`, in places, and the end of the last.
    pub curve_from: Arc<[u32]>,
    pub area_ids: Arc<[u32]>,
    /// The areas' rings one after another: the indices of their points.
    pub rings: Arc<[u32]>,
    /// Where each area begins in `rings`, and the end of the last.
    pub ring_from: Arc<[u32]>,
}

/// What a body looks like, or a cutter kept in one: no design, no steps, no holes. The page asks it every frame of a drag.
pub fn body_view(b: &BodyDrawing) -> Result<BodyView, SohError> {
    let b = placed(b)?;
    let net = Net::of(&b)?;
    let Skin { faces, of, lines } = skin(&b)?;
    let place = |ids: Vec<u32>| -> HashMap<u32, u32> { ids.into_iter().enumerate().map(|(i, id)| (id, i as u32)).collect() };
    let (points, areas) = (place(b.points.iter().map(|p| p.id).collect()), place(b.areas.iter().map(|a| a.id).collect()));
    // The net was looked through: what a line or a ring names is there.
    let point = |id: &u32| points.get(id).copied().unwrap_or(0);
    let area = of.iter().enumerate().flat_map(|(f, x)| {
        let at = areas.get(&x.area).copied().unwrap_or(0);
        faces.tris(f as u32).map(move |_| at)
    });
    let floats = |l: &mut dyn Iterator<Item = &Vec3>| -> Arc<[f32]> { l.flatten().map(|x| *x as f32).collect() };
    let from = |sizes: &mut dyn Iterator<Item = usize>| -> Arc<[u32]> {
        let mut at = 0;
        std::iter::once(0).chain(sizes.map(|n| {
            at += n as u32;
            at
        })).collect()
    };
    let (positions, normals) = (floats(&mut faces.shape.pos.view().iter()), floats(&mut faces.nrm.view().iter()));
    Ok(BodyView {
        positions,
        normals,
        area: area.collect(),
        point_ids: b.points.iter().map(|p| p.id).collect(),
        points: b.points.iter().flat_map(|p| p.at).collect(),
        line_ids: b.lines.iter().map(|l| l.id).collect(),
        ends: b.lines.iter().flat_map(|l| l.ends).map(|p| point(&p)).collect(),
        hard: b.lines.iter().map(|l| u8::from(net.is_hard(l.id))).collect(),
        curves: lines.iter().flat_map(|l| l.1.iter().flatten().copied()).collect(),
        curve_from: from(&mut lines.iter().map(|l| l.1.len())),
        area_ids: b.areas.iter().map(|a| a.id).collect(),
        rings: b.areas.iter().flat_map(|a| a.ring.iter().map(point)).collect(),
        ring_from: from(&mut b.areas.iter().map(|a| a.ring.len())),
    })
}

/// What holds for all of a pick, or that it doesn't.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Said<T> {
    All(T),
    Mixed,
}

/// What the column shows of a pick. None for what the pick has none of.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Reading {
    pub corner: Option<Said<bool>>,
    pub straight: Option<Said<bool>>,
    pub hard: Option<Said<bool>>,
    /// The steps that were typed, the same for all picked lines.
    pub steps: Option<u16>,
    /// Of one line: its handles, as ways from its ends, whether they were set or are the rules'.
    pub handles: Option<[Vec3; 2]>,
    /// The name of an `AreaKind`.
    pub shape: Option<Said<&'static str>>,
    /// Whether one of the areas picked is two triangles that can part the other way.
    pub turns: bool,
    /// Whether they do so already. None where none of them turns.
    pub turned: Option<Said<bool>>,
    pub plain_lines: bool,
    /// Of the whole body, before anything is cut from it.
    pub triangles: u32,
}

/// What they all are, or that they aren't the same. None of none.
fn said<T: PartialEq>(mut all: impl Iterator<Item = T>) -> Option<Said<T>> {
    let first = all.next()?;
    Some(if all.all(|x| x == first) { Said::All(first) } else { Said::Mixed })
}

/// The areas that are two triangles, and could part the other way: of four sides with a line each, not level, and one step each way. `skin`: the body's.
fn turning(net: &Net, areas: &[u32], skin: Option<&Skin>) -> Vec<u32> {
    let bent = |a: u32| {
        let ring: Vec<Vec3> = net.area(a).map_or(vec![], |a| a.ring.iter().map(|p| net.at(*p)).collect());
        ring.len() == 4 && fitted_plane(&ring).is_none_or(|p| p.off > FACE_FLAT_FT)
    };
    let two = |a: u32| skin.is_none_or(|s| s.of.iter().enumerate().filter(|(_, x)| x.area == a).map(|(f, _)| s.faces.tris(f as u32).len()).sum::<usize>() == 2);
    areas.iter().copied().filter(|a| bent(*a) && two(*a)).collect()
}

/// The skin of a body, for what hangs on how finely it is divided; None for one whose lines are all straight and in one step, as those of an older part are: each of
/// its areas is parted once from corner to corner, and an older part has thousands.
fn divided(b: &BodyDrawing) -> Result<Option<Skin>, SohError> {
    if b.lines.iter().all(|l| l.straight && l.steps.is_none_or(|n| n == 1)) { Ok(None) } else { skin(b).map(Some) }
}

/// The picked areas whose two triangles can part the other way.
pub(super) fn turnable(b: &BodyDrawing, areas: &[u32]) -> Result<Vec<u32>, SohError> {
    Ok(turning(&Net::of(b)?, areas, divided(b)?.as_ref()))
}

/// What a pick on a net is, for the column: the net of the body as it is in the ship.
pub fn reading(net: &Net, pick: &Picked) -> Result<Reading, SohError> {
    let b = net.body;
    let skin = divided(b)?;
    let lines = || pick.lines.iter().filter_map(|l| net.line_by(*l));
    let turns = turning(net, &pick.areas, skin.as_ref());
    let steps = match said(lines().map(|l| l.steps)) {
        Some(Said::All(n)) => n,
        _ => None,
    };
    let handles = match &pick.lines[..] {
        [one] => net.line_by(*one).map(|l| {
            let c = curve(net, l.id, l.ends[0]);
            [sub(&c[1], &c[0]), sub(&c[2], &c[3])]
        }),
        _ => None,
    };
    let triangles = skin.map_or_else(|| ring_triangles(b), |s| (s.faces.corners_len() / 3) as u32);
    Ok(Reading {
        corner: said(pick.points.iter().filter_map(|p| net.point(*p)).map(|p| p.corner)),
        straight: said(lines().map(|l| l.straight)),
        hard: said(lines().map(|l| net.is_hard(l.id))),
        steps,
        handles,
        shape: said(pick.areas.iter().map(|a| kind_of(net, *a).name())),
        turns: !turns.is_empty(),
        turned: said(turns.iter().filter_map(|a| net.area(*a)).map(|a| a.turned)),
        plain_lines: b.plain_lines,
        triangles,
    })
}

/// The same for what a caller names of a part of the ship, or, with `step`, of the body it was cut with there. A part without a net is read by its faces, and one whose
/// faces no net can be made of says what it costs and nothing else.
pub fn reading_of(s: &State, part: PartId, e: &MeshElements, step: Option<u32>) -> Result<Reading, SohError> {
    const WHAT: &str = "bodyReading";
    if let Some(step) = step {
        let Some(b) = shape_of(s.companion(), part, step) else { return Err(SohError::new(format!("{WHAT}: part {part} keeps no such cutter"))) };
        let b = placed(&b)?;
        let net = Net::of(&b)?;
        return Ok(as_named(&net, e, reading(&net, &picked_on(&net, e)?)?));
    }
    if let Some(b) = net_shown(s, part)? {
        let b = placed(&b)?;
        let net = Net::of(&b)?;
        return Ok(as_named(&net, e, reading(&net, &picked(s, part, &net, e)?)?));
    }
    let faces = editable_part(s.design(), part, WHAT)?;
    // As the edits would make its net: with the holes of its doors and windows closed.
    let whole = whole_of(s, part)?.unwrap_or_else(|| faces.clone());
    let alone = Reading { triangles: (faces.corners_len() / 3) as u32, ..Reading::default() };
    let Ok(made) = found(&whole) else { return Ok(alone) };
    // By the table that came with the net, so that thousands of faces needn't be looked for on its skin.
    let areas = match e {
        MeshElements::FaceSelector(sel) if Arc::ptr_eq(&whole, faces) && !matches!(sel, FaceSelector::Areas { .. }) => {
            let named = resolve_faces(&welded_view(faces).m, faces, sel, WHAT)?;
            let mut areas: Vec<u32> = named.iter().flat_map(|f| &made.of[*f as usize]).copied().collect();
            areas.sort_unstable();
            areas.dedup();
            Some(areas)
        }
        _ => None,
    };
    let pick_on = |net: &Net| match (&areas, e) {
        (Some(areas), _) => Ok(Picked { areas: areas.clone(), ..Picked::default() }),
        (None, MeshElements::Points { .. } | MeshElements::Edges { .. }) => picked_on(net, e),
        (None, e) => picked(s, part, net, e),
    };
    // A click on an older part asks about a few of its thousands of areas: those and what touches them say all of it.
    if let Some(few) = around(&made.net, e, areas.as_deref()) {
        if let Ok(net) = Net::of(&few) {
            if let Ok(pick) = pick_on(&net) {
                return Ok(Reading { triangles: ring_triangles(&made.net), ..as_named(&net, e, reading(&net, &pick)?) });
            }
        }
    }
    let Ok(net) = Net::of(&made.net) else { return Ok(alone) };
    Ok(as_named(&net, e, reading(&net, &pick_on(&net)?)?))
}

/// What a body of straight lines costs: each area is parted from corner to corner.
fn ring_triangles(b: &BodyDrawing) -> u32 {
    b.areas.iter().map(|a| a.ring.len() - 2).sum::<usize>() as u32
}

/// The part of a net of straight lines that a pick is about: the areas at its points, with their lines. None where all of the net is needed to find what is named.
/// `areas`: those picked, if faces were.
fn around(b: &BodyDrawing, e: &MeshElements, areas: Option<&[u32]>) -> Option<BodyDrawing> {
    let named: HashSet<u32> = match (areas, e) {
        (Some(areas), _) => {
            let areas: HashSet<u32> = areas.iter().copied().collect();
            b.areas.iter().filter(|a| areas.contains(&a.id)).flat_map(|a| &a.ring).copied().collect()
        }
        (None, e) => {
            let places: Vec<&Vec3> = match e {
                MeshElements::Points { points } => points.iter().collect(),
                MeshElements::Edges { edges } => edges.iter().map(|e| if let EdgeRef::AB { a, b } = e { Some([a, b]) } else { None }).collect::<Option<Vec<_>>>()?.into_iter().flatten().collect(),
                MeshElements::FaceSelector(_) => return None,
            };
            // More than a few, and looking for them takes longer than the whole.
            if places.len() > 64 {
                return None;
            }
            b.points.iter().filter(|p| places.iter().any(|q| fuzzy_eq(&p.at, q))).map(|p| p.id).collect()
        }
    };
    let kept: Vec<_> = b.areas.iter().filter(|a| a.ring.iter().any(|p| named.contains(p))).cloned().collect();
    if kept.len() * 2 > b.areas.len() {
        return None;
    }
    let sides: HashSet<[u32; 2]> = kept.iter().flat_map(|a| (0..a.ring.len()).map(|k| pair(a.ring[k], a.ring[(k + 1) % a.ring.len()]))).collect();
    let points: HashSet<u32> = kept.iter().flat_map(|a| &a.ring).copied().collect();
    Some(BodyDrawing {
        frame: b.frame,
        points: b.points.iter().filter(|p| points.contains(&p.id)).copied().collect(),
        lines: b.lines.iter().filter(|l| points.contains(&l.ends[0]) && sides.contains(&pair(l.ends[0], l.ends[1]))).copied().collect(),
        areas: kept,
        plain_lines: b.plain_lines,
        next: b.next,
        ..BodyDrawing::empty()
    })
}

/// The handles of a line named by its ends, the first for the end that was named first, as setLines takes them.
fn as_named(net: &Net, e: &MeshElements, mut r: Reading) -> Reading {
    if let (MeshElements::Edges { edges }, Some([p, q])) = (e, r.handles) {
        if let [EdgeRef::AB { a, b }] = &edges[..] {
            let first = net.body.lines.iter().find(|l| {
                let [x, y] = l.ends.map(|p| net.at(p));
                fuzzy_eq(&x, b) && fuzzy_eq(&y, a)
            });
            if first.is_some() {
                r.handles = Some([q, p]);
            }
        }
    }
    r
}
