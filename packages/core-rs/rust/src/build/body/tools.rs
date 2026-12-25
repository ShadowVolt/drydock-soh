// SPDX-License-Identifier: MIT
//! The one way from an edit to a tool on a net. An op says by `Op::on_net` what it does to points, lines and areas, and `run` here does it: for the ship (`in_ship`,
//! the first line of the op's own `run`), and for the page, which has the net alone and draws a drag with it (`after`). So a drag shows what the edit will make.
//!
//! - **A tool works on the body as it is in the ship** (`net::placed`): places, ways and distances are the ship's, and a ring goes round counterclockwise from
//!   outside, on a mirrored copy too. What it didn't touch is in the record to the bit when it comes back.
//! - **It gets what was picked as a `Pick`:** on a body that is kept alike on both sides, the mirror image with it. withSymmetry says so (`Cx::alike`) and doesn't
//!   mirror the part itself then, as that would part every area across the middle (`both_halves`).
//! - **It names no part.** Its refusals and notes are bare sentences ("2 areas went out by 0.50 m"); what comes in front is put there here and by `make::remade`.
//! - **What a tool refuses,** and an edit that has no way on a net, changes nothing.

use super::draft::Draft;
use super::make::{body_here, picked, picked_on, remade, settled};
use super::net::{placed, unplaced, unstretched, Net, Pick, Picked};
use super::tools_build::{bevelled, bridged, inset, pushed, sharper, Rim};
use super::tools_cut::{cut_by_knife, cut_by_loop, dissolved};
use super::tools_move::{deleted, extruded, merged, merged_near, moved, slid};
use super::ways::{areas_set, lines_set, points_set, AreaWay, LineWay, PointWay};
use super::went::Changed;
use crate::build::hull::bevel::common::BevelOptions;
use crate::build::hull::bevel::select::EdgeSelector;
use crate::build::hull::bridge::BridgeOptions;
use crate::build::hull::edits::BridgeEnd;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::inset::InsetOptions;
use crate::build::hull::knife::KnifeLine;
use crate::build::hull::loop_cut::LoopCutOptions;
use crate::build::hull::merge::MergeAt;
use crate::build::hull::move_elements::MoveOptions;
use crate::build::hull::push_pull::PushPullOptions;
use crate::build::hull::select::{EdgeRef, FaceSelector};
use crate::build::hull::slide::SlideOptions;
use crate::build::hull::steps::CUT;
use crate::build::hull::symmetry::{Symmetry, SymmetryLink};
use crate::companion::body::BodyDrawing;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::model::edit::{Budget, Cx, Edit, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::model::op_table::Side;
use crate::vec3::{distance, Vec3};
use crate::wire::Value;

/// What an op does to a net.
pub enum OnNet<'a> {
    /// It has no way on one.
    Nothing,
    Tool(Tool<'a>),
    /// A wrapper: its own edits, and the parts that are kept alike on both sides while they run.
    Each { edits: &'a [Edit], alike: &'a [SymmetryLink] },
}

/// The tools, each with what its edit was given.
pub enum Tool<'a> {
    Move { elements: &'a MeshElements, by: &'a Mat4, o: &'a MoveOptions },
    Slide { elements: &'a MeshElements, o: &'a SlideOptions },
    Merge { elements: &'a MeshElements, at: MergeAt },
    MergeNear { elements: Option<&'a MeshElements>, distance_ft: f64 },
    Delete { elements: &'a MeshElements },
    Extrude { elements: &'a MeshElements, offset: &'a Vec3 },
    LoopCut { edge: &'a EdgeRef, o: &'a LoopCutOptions },
    Knife { lines: &'a [KnifeLine] },
    Dissolve { elements: &'a MeshElements },
    PushPull { region: &'a FaceSelector, o: &'a PushPullOptions },
    Inset { region: &'a FaceSelector, o: &'a InsetOptions },
    Bevel { edges: &'a EdgeSelector, o: &'a BevelOptions },
    Bridge { ends: [&'a BridgeEnd; 2], o: &'a BridgeOptions },
    Points { elements: &'a MeshElements, to: PointWay },
    Lines { elements: &'a MeshElements, to: LineWay },
    Areas { elements: &'a MeshElements, to: AreaWay },
    PlainLines(bool),
}

/// Finds what a caller named on a net: `make::picked` in the ship, `make::picked_on` for a net alone.
type Find<'f> = dyn Fn(&Net, &MeshElements) -> Result<Picked, SohError> + 'f;

/// What a tool makes of a body. `alike`: the plane about which it is kept the same on both sides. The refusal is the tool's own words.
pub fn run(b: &BodyDrawing, tool: &Tool<'_>, find: &Find<'_>, alike: Option<&Symmetry>) -> Result<Changed, SohError> {
    let Some(own) = unstretched(b)? else { return run_on(b, tool, find, alike) };
    let x = run_on(&own, tool, find, alike)?;
    // What changes nothing leaves the record as it was.
    let nothing = BodyDrawing { next: own.next, ..x.to.clone() } == own;
    Ok(if nothing { Changed { to: b.clone(), ..x } } else { x })
}

fn run_on(b: &BodyDrawing, tool: &Tool<'_>, find: &Find<'_>, alike: Option<&Symmetry>) -> Result<Changed, SohError> {
    let here = placed(b)?;
    let net = Net::of(&here)?;
    // What was picked and has no mirror image is changed on its own side alone.
    let lone = std::cell::Cell::new(false);
    let paired = |p: Picked| {
        let p = Pick::of(&net, p, alike);
        let (own, image) = (&p.own, &p.image);
        if alike.is_some() && (own.points.len() > image.points.len() || own.lines.len() > image.lines.len() || own.areas.len() > image.areas.len()) {
            lone.set(true);
        }
        p
    };
    let pick = |e: &MeshElements| -> Result<Pick, SohError> { Ok(paired(find(&net, e)?)) };
    let faces = |r: &FaceSelector| pick(&MeshElements::FaceSelector(r.clone()));
    let one_line = |e: &EdgeRef| -> Result<(Pick, u32), SohError> {
        let picked = pick(&MeshElements::Edges { edges: vec![e.clone()] })?;
        let line = [&picked.own, &picked.middle].iter().find_map(|p| p.lines.first()).and_then(|l| net.line_by(*l));
        let Some(line) = line else { return Err(SohError::new("there is no edge there")) };
        let from = first_end(&net, line.ends, e);
        Ok((picked, from))
    };
    let x = match *tool {
        Tool::Move { elements, by, o } => moved(&here, &pick(elements)?, by, o),
        Tool::Slide { elements, o } => slid(&here, &pick(elements)?, o),
        Tool::Merge { elements, at } => merged(&here, &pick(elements)?, at),
        Tool::MergeNear { elements, distance_ft } => {
            // Without elements every point of it, so that a body that is kept alike stays so.
            let every = || paired(Picked { points: here.points.iter().map(|p| p.id).collect(), ..Picked::default() });
            merged_near(&here, Some(&elements.map_or_else(|| Ok(every()), &pick)?), distance_ft)
        }
        Tool::Delete { elements } => deleted(&here, &pick(elements)?),
        Tool::Extrude { elements, offset } => extruded(&here, &pick(elements)?, offset),
        Tool::LoopCut { edge, o } => {
            let (picked, from) = one_line(edge)?;
            cut_by_loop(&here, &picked, from, o)
        }
        Tool::Knife { lines } => cut_by_knife(&here, lines, alike.map(super::net::mirror_of).as_ref()),
        Tool::Dissolve { elements } => dissolved(&here, &pick(elements)?),
        Tool::PushPull { region, o } => pushed(&here, &faces(region)?, o),
        Tool::Inset { region, o } => inset(&here, &faces(region)?, o),
        Tool::Bevel { edges, o } => {
            let picked = match edges {
                EdgeSelector::Edges { edges } => pick(&MeshElements::Edges { edges: edges.clone() })?,
                EdgeSelector::SharperThanDeg { sharper_than_deg, within } => paired(Picked { lines: sharper(&net, *sharper_than_deg, within.as_ref())?, ..Picked::default() }),
            };
            bevelled(&here, &picked, o)
        }
        Tool::Bridge { ends: [a, b], o } => {
            let end = |e: &BridgeEnd| -> Result<Rim, SohError> {
                Ok(match e {
                    BridgeEnd::Region { region, .. } => Rim::Areas(find(&net, &MeshElements::FaceSelector(region.clone()))?.areas),
                    BridgeEnd::Opening { opening, .. } => Rim::Opening(find(&net, &MeshElements::Edges { edges: vec![opening.clone()] })?.lines),
                })
            };
            bridged(&here, &[end(a)?, end(b)?], o, alike.map(super::net::mirror_of).as_ref())
        }
        Tool::Points { elements, to } => points_set(&here, &pick(elements)?, to),
        Tool::Lines { elements, to } => {
            let mut to = to;
            if let (Some(Some([p, q])), MeshElements::Edges { edges }) = (to.handles, elements) {
                let [edge] = &edges[..] else { return Err(SohError::new("handles are set for one edge at a time")) };
                let (picked, from) = one_line(edge)?;
                let line = [&picked.own, &picked.middle].iter().find_map(|x| x.lines.first()).and_then(|l| net.line_by(*l));
                if line.is_some_and(|l| l.ends[0] != from) {
                    to.handles = Some(Some([q, p]));
                }
            }
            lines_set(&here, &pick(elements)?, to)
        }
        Tool::Areas { elements, to } => areas_set(&here, &pick(elements)?, to),
        Tool::PlainLines(on) => {
            let mut draft = Draft::of(&here);
            draft.to.plain_lines = on;
            return Ok(Changed { to: unplaced(draft.done().to, b)?, ..Changed::plain(b.clone(), vec![]) });
        }
    }?;
    let mut x = settled(&here, x)?;
    if lone.get() {
        x.notes.push("some of what was selected has no counterpart on the other side, so it changed on this side alone. Symmetrize makes both sides alike, but its curves go".to_owned());
    }
    Ok(Changed { to: unplaced(x.to, b)?, ..x })
}

/// The end of a line that a caller named first.
fn first_end(net: &Net, ends: [u32; 2], e: &EdgeRef) -> u32 {
    let to = match e {
        EdgeRef::AB { a, .. } => a,
        EdgeRef::Near { near } => near,
    };
    let [p, q] = ends;
    if distance(&net.at(q), to) < distance(&net.at(p), to) { q } else { p }
}

// ------------------------------------------------------------------ in the ship

fn in_front(what: &str, e: SohError) -> SohError {
    SohError { message: format!("{what}: {}", e.message), ..e }
}

/// What `op` does to part `part` when that is a body: the first line of the op's `run`. None where the part has no net, and for an op that has no way on one:
/// the old way runs then, on the part's faces, unchanged. `what` begins each refusal.
pub fn in_ship<'a>(op: &dyn Op, part: PartId, before: &'a State, cx: &Cx, what: &str) -> Result<Option<Made<'a>>, SohError> {
    let OnNet::Tool(tool) = op.on_net() else { return Ok(None) };
    let Some(b) = body_here(before, part) else { return Ok(None) };
    done(&b, &tool, part, before, cx, what).map(Some)
}

/// The same for an edit that a part without a net gets one for: `new` makes it.
pub fn on_the_net<'a>(op: &dyn Op, part: PartId, before: &'a State, cx: &Cx, what: &str, new: impl FnOnce() -> Result<BodyDrawing, SohError>) -> Result<Made<'a>, SohError> {
    let OnNet::Tool(tool) = op.on_net() else { return Err(SohError::new(format!("{what}: this edit has no way on a body"))) };
    let b = match body_here(before, part) {
        Some(b) => b,
        None => new()?,
    };
    done(&b, &tool, part, before, cx, what)
}

fn done<'a>(b: &BodyDrawing, tool: &Tool<'_>, part: PartId, before: &'a State, cx: &Cx, what: &str) -> Result<Made<'a>, SohError> {
    let find = |net: &Net, e: &MeshElements| picked(before, part, net, e);
    let x = run(b, tool, &find, cx.alike(part)).map_err(|e| in_front(what, e))?;
    remade(before, part, b, x).map_err(|e| in_front(what, e))
}

/// Whether the edits in a withSymmetry did both halves of part `part` themselves, on its net, so that the wrapper has nothing to mirror. `after`: the ship they
/// left. One that has no way on a net among them, such as a cut, and the wrapper makes the part whole as it always did. But a room's walls are never made whole from
/// outside, as they are made from its record: a cut does both sides there itself (interior/body_room.rs `cut_room`).
pub fn both_halves(edits: &[Edit], after: &State, part: PartId) -> bool {
    fn all(edits: &[Edit], room: bool) -> bool {
        edits.iter().all(|e| match e.on_net() {
            OnNet::Nothing => room && e.row().is_some_and(|r| matches!(r.name, CUT | "roomToBody")),
            OnNet::Tool(_) => true,
            OnNet::Each { edits, .. } => all(edits, room),
        })
    }
    if crate::interior::body_room::room_of_net(after.companion(), part).is_some() {
        return all(edits, true);
    }
    // In this order: a body whose cut is played again to see whether it is as its net has it comes here with that very cut, and would be asked again without end.
    all(edits, false) && body_here(after, part).is_some()
}

// ------------------------------------------------------------------ in the page

/// A net after an edit, by the very code that the ship's edit runs. `edit`: `{ op, args }`, or the wrappers of handEdits round it, with a plane to keep both sides alike
/// about. The part it names is taken to be this net. Refused for an edit that has no way on a net.
pub fn after(b: &BodyDrawing, edit: Value) -> Result<BodyDrawing, SohError> {
    let edit = Edit::read(edit, Side::Design, &mut Budget::default())?;
    each(b.clone(), std::slice::from_ref(&edit), None)
}

fn each(mut b: BodyDrawing, edits: &[Edit], alike: Option<&Symmetry>) -> Result<BodyDrawing, SohError> {
    for e in edits {
        b = match e.on_net() {
            OnNet::Tool(tool) => run(&b, &tool, &picked_on, alike)?.to,
            OnNet::Each { edits, alike: links } => {
                let own = links.iter().find(|l| l.twin.is_none()).map(|l| &l.s);
                each(b, edits, own.or(alike))?
            }
            OnNet::Nothing => return Err(SohError::new(format!("{} doesn't work on the points, edges and faces of a body", e.row().map_or("this edit", |r| r.name)))),
        };
    }
    Ok(b)
}
