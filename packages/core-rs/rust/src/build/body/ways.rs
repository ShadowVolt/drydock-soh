// SPDX-License-Identifier: MIT
//! What points, lines and areas are, set by the user: Runs On and Corner; Straight, Curved, Soft, Hard, Steps and handles; Flat, One Way, Smooth and Turn Diagonal; and
//! New Lines Are Straight. The first of these edits on a part without a net makes one from its faces (from_mesh.rs). A part drawn with Loft or from an outline has none and
//! gets none.
//!
//! - **Smooth** makes the lines of the picked areas curved, those between two picked areas soft, and their points run on. The rim keeps hard and soft.
//! - **One Way** makes the pair of lines that runs in the direction `across` straight and the others curved.
//! - **Flat** makes all straight and moves the points onto the area's mean plane, along the planes of the flat areas beside it. It refuses, naming the area, where
//!   one of those would have to leave its plane. Areas picked together that run into each other on soft lines come into one plane, others each into its own. A line
//!   that bends within the plane, as round the end of a cylinder, keeps its bend.
//! - **Smooth with `round`** moves the points inside the pick too, onto a dome over its rim (`rounded`). The rim, points on hard lines and the end's length stay. Areas that are
//!   smooth already keep the hard lines among them.
//! - **Where nothing can bend,** because every line ends at a hard corner, the edit is made and a note says what to pick as well.
//! - **What touches no point moves none.** A line that was held by handles of its own (`draft::held`) is left to the rules again by Curved. Smooth and One Way
//!   leave what is as they say already, handles and inner points too.

use super::curve::{at, curve, is_straight};
use super::draft::{edges_held, let_go};
use super::from_mesh::{light_across, net_of};
use super::make::body_here;
use super::net::{pair, placed, way_by, Net, Pick, Picked};
use super::patch::{kind_of, AreaKind};
use super::patch::Surfaces;
use super::surface::Surface;
use super::tools::{on_the_net, OnNet, Tool};
use super::view::turnable;
use super::went::Changed;
use crate::build::hull::edits::editable_part;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::fold::fitted_plane;
use crate::build::hull::select::point_arg;
use crate::build::hull::welded_view::welded_view;
use crate::companion::body::{BodyDrawing, BodyLine, Print, MOST_STEPS};
use crate::companion::drawings::{drawing_of, with_drawing, Drawing};
use crate::companion::{Companion, CompanionKey};
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH, WINDOW};
use crate::format::parts::PartId;
use crate::geometry::normals::{Welder, SMOOTH_CREASE_DEG};
use crate::geometry::relight::cos_same;
use crate::interior::cuts::whole_of;
use crate::js::jsmath::{atan2, cos, pow, sin};
use crate::js::json::Map;
use crate::mesh::Mesh;
use crate::model::args::{is_int, quoted, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::apply_point;
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{add, add_scaled, clamp, cross, distance, dot, length, lerp, newell, scale, sub, unit_across, unit_recip_or_zero as unit, Vec2, Vec3};
use crate::wire::Value;
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("setPoints", |a, _| {
        let part = a.id(0)?;
        let what = format!("can't change points of part {part}");
        Ok(Arc::new(SetPoints { part, elements: a.typed(1, &what)?, to: a.typed(2, &what)? }))
    });
    makers.own("setLines", |a, _| {
        let part = a.id(0)?;
        let what = format!("can't change edges of part {part}");
        Ok(Arc::new(SetLines { part, elements: a.typed(1, &what)?, to: a.typed(2, &what)? }))
    });
    makers.own("setAreas", |a, _| {
        let part = a.id(0)?;
        let what = format!("can't change faces of part {part}");
        Ok(Arc::new(SetAreas { part, elements: a.typed(1, &what)?, to: a.typed(2, &what)? }))
    });
    makers.own("setBody", |a, _| {
        let part = a.id(0)?;
        Ok(Arc::new(SetBody { part, to: a.typed(1, &format!("can't change the edges of part {part}"))? }))
    });
}

// ------------------------------------------------------------------ what a caller asks for

/// `{ corner }`: whether lines end at a point or run on through it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct PointWay {
    pub corner: bool,
}

/// `{ straight?, hard?, handles?, steps? }`. What is None stays as it is.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct LineWay {
    pub straight: Option<bool>,
    pub hard: Option<bool>,
    /// The ways from the ends to the handles, in the ship. The caller gives the first for the end that it names first; `tools::run` puts them in the line's own order.
    /// `Some(None)` leaves them to the rules.
    pub handles: Option<Option<[Vec3; 2]>>,
    /// `Some(None)`: as many as the bend asks for.
    pub steps: Option<Option<u16>>,
}

named! {
    pub enum AreaShape {
        Flat = "flat",
        OneWay = "oneWay",
        Smooth = "smooth",
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum AreaWay {
    /// `across`, for one way alone: the direction in the ship in which the area is straight across.
    Shape { shape: AreaShape, across: Option<Vec3> },
    /// Smooth, and that far of the way from the points as they are, 0, to the roundest shape over the pick's rim, 1.
    Round(f64),
    Turned(bool),
}

/// `{ plainLines }` or `{ fromFaces: true }`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum BodyWay {
    /// New Lines Are Straight.
    PlainLines(bool),
    /// Keep It as It Is: the net is made again from the part's faces, for one that was changed elsewhere.
    FromFaces,
}

fn no<T>(place: &str, why: String) -> Result<T, SohError> {
    Err(SohError::new(format!("{place}: {why}")))
}

/// The bag's fields, of these names alone.
fn bag<'v>(v: &'v Value, names: &[&str], place: &str) -> Result<&'v Map, SohError> {
    check_options(Some(v), names, "what to set", place, &[], None)?;
    if let Value::Obj(m) = v { Ok(m) } else { no(place, format!("say what to set, as an object with {}", names.join(", "))) }
}

/// A word that may be left out.
fn flag(m: &Map, k: &str, place: &str) -> Result<Option<bool>, SohError> {
    match m.get(k) {
        None | Some(Value::Undef | Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        v => no(place, format!("{k} must be true or false, got {}", quoted(v))),
    }
}

impl FromValue for PointWay {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        match flag(bag(v, &["corner"], place)?, "corner", place)? {
            Some(corner) => Ok(PointWay { corner }),
            None => no(place, "say corner, true or false".to_owned()),
        }
    }
}

impl FromValue for LineWay {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let m = bag(v, &["straight", "hard", "handles", "steps"], place)?;
        let handles = match m.get("handles") {
            None | Some(Value::Undef) => None,
            Some(Value::Null) => Some(None),
            Some(Value::List(l)) if l.len() == 2 => Some(Some([point_arg(&l[0], "a handle", place)?, point_arg(&l[1], "a handle", place)?])),
            v => return no(place, format!("handles must be two ways [x, y, z], one from each end, or null for those the edges find by themselves, got {}", quoted(v))),
        };
        let steps = match m.get("steps") {
            None | Some(Value::Undef) => None,
            Some(Value::Null) => Some(None),
            v => match is_int(v, 1.0, f64::from(MOST_STEPS)) {
                Some(n) => Some(Some(n as u16)),
                None => return no(place, format!("steps must be a whole number from 1 to {MOST_STEPS}, or null for as many as the bend asks for, got {}", quoted(v))),
            },
        };
        let out = LineWay { straight: flag(m, "straight", place)?, hard: flag(m, "hard", place)?, handles, steps };
        if out == LineWay::default() { no(place, "say at least one of straight, hard, handles and steps".to_owned()) } else { Ok(out) }
    }
}

impl FromValue for AreaWay {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let m = bag(v, &["shape", "across", "round", "turned"], place)?;
        let shape = match m.get("shape") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(Value::Str(s)) if AreaShape::from_name(s).is_some() => AreaShape::from_name(s),
            v => return no(place, format!("shape must be 'flat', 'oneWay' or 'smooth', got {}", quoted(v))),
        };
        let across = match m.get("across") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(v) => Some(point_arg(v, "across", place)?),
        };
        let round = match m.get("round") {
            None | Some(Value::Undef | Value::Null) => None,
            Some(Value::Num(r)) if (0.0..=1.0).contains(r) => Some(*r),
            v => return no(place, format!("round must be a number from 0 to 1, got {}", quoted(v))),
        };
        if let Some(r) = round {
            return match (shape, across, flag(m, "turned", place)?) {
                (Some(AreaShape::Smooth), None, None) => Ok(AreaWay::Round(r)),
                _ => no(place, "round is for 'smooth' alone".to_owned()),
            };
        }
        match (shape, flag(m, "turned", place)?) {
            (Some(AreaShape::OneWay), None) if across.is_none_or(|a| a == [0.0; 3]) => no(place, "'oneWay' needs across, the direction in which it is to be straight".to_owned()),
            (Some(shape), None) if across.is_none() || shape == AreaShape::OneWay => Ok(AreaWay::Shape { shape, across }),
            (Some(_), None) => no(place, "across is for 'oneWay' alone".to_owned()),
            (None, Some(turned)) if across.is_none() => Ok(AreaWay::Turned(turned)),
            _ => no(place, "say either shape or turned".to_owned()),
        }
    }
}

impl FromValue for BodyWay {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let m = bag(v, &["plainLines", "fromFaces"], place)?;
        match (flag(m, "plainLines", place)?, flag(m, "fromFaces", place)?) {
            (Some(on), None) => Ok(BodyWay::PlainLines(on)),
            (None, Some(true)) => Ok(BodyWay::FromFaces),
            _ => no(place, "say either plainLines, true or false, or fromFaces: true".to_owned()),
        }
    }
}

// ------------------------------------------------------------------ the edits

/// A net for a part that has none, from its faces with the holes of its doors and windows closed: `make::remade` cuts those again. Refused for a part that Loft drew and
/// for a piece with an outline, changed by hand since or not: a net would take the place of what they were drawn with.
fn new_net(before: &State, part: PartId, what: &str) -> Result<BodyDrawing, SohError> {
    let faces = editable_part(before.design(), part, what)?;
    if !before.design().parts.held(part).is_some_and(|p| [HULL, MESH, WINDOW].contains(&p.ty)) {
        return no(what, "only a Hull, Mesh or Window part keeps points, edges and faces".to_owned());
    }
    match drawing_of(before.companion(), part).as_ref().map(|x| &*x.drawing) {
        Some(Drawing::Form(_)) => return no(what, "it was drawn with Loft, and its sections make its edges. Change those instead".to_owned()),
        Some(Drawing::Body(_)) | None => {}
    }
    let whole = whole_of(before, part)?;
    net_of(whole.as_ref().unwrap_or(faces)).map_err(|e| SohError::new(format!("{what}: {}", e.message)))
}

/// Runs On and Corner.
#[derive(Clone)]
pub struct SetPoints {
    pub part: PartId,
    pub elements: MeshElements,
    pub to: PointWay,
}

/// Straight, Curved, Soft, Hard, Steps and the handles. Lines named by points are those between them, by areas those round them.
#[derive(Clone)]
pub struct SetLines {
    pub part: PartId,
    pub elements: MeshElements,
    pub to: LineWay,
}

/// Flat, One Way, Smooth and Turn Diagonal.
#[derive(Clone)]
pub struct SetAreas {
    pub part: PartId,
    pub elements: MeshElements,
    pub to: AreaWay,
}

/// New Lines Are Straight, and Keep It as It Is.
#[derive(Clone)]
pub struct SetBody {
    pub part: PartId,
    pub to: BodyWay,
}

impl Op for SetPoints {
    fn label(&self) -> String {
        if self.to.corner { "Corner" } else { "Continuous" }.to_owned()
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Points { elements: &self.elements, to: self.to })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = format!("can't change points of part {}", self.part);
        on_the_net(self, self.part, before, cx, &what, || new_net(before, self.part, &what))
    }
}

impl Op for SetLines {
    fn label(&self) -> String {
        match self.to {
            LineWay { handles: Some(_), .. } => "Bend Edge",
            LineWay { straight: Some(true), .. } => "Straight",
            LineWay { straight: Some(false), .. } => "Curved",
            LineWay { hard: Some(true), .. } => "Hard",
            LineWay { hard: Some(false), .. } => "Soft",
            _ => "Steps",
        }
        .to_owned()
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Lines { elements: &self.elements, to: self.to })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = format!("can't change edges of part {}", self.part);
        on_the_net(self, self.part, before, cx, &what, || new_net(before, self.part, &what))
    }
}

impl Op for SetAreas {
    fn label(&self) -> String {
        match self.to {
            AreaWay::Shape { shape: AreaShape::Flat, .. } => "Flat",
            AreaWay::Shape { shape: AreaShape::OneWay, .. } => "Single Curve",
            AreaWay::Shape { shape: AreaShape::Smooth, .. } => "Smooth",
            AreaWay::Round(_) => "Round",
            AreaWay::Turned(_) => "Turn Diagonal",
        }
        .to_owned()
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Areas { elements: &self.elements, to: self.to })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = format!("can't change faces of part {}", self.part);
        on_the_net(self, self.part, before, cx, &what, || new_net(before, self.part, &what))
    }
}

impl Op for SetBody {
    fn label(&self) -> String {
        match self.to {
            BodyWay::PlainLines(_) => "Straight new edges",
            BodyWay::FromFaces => "Keep Current Shape",
        }
        .to_owned()
    }

    fn on_net(&self) -> OnNet<'_> {
        match self.to {
            BodyWay::PlainLines(on) => OnNet::Tool(Tool::PlainLines(on)),
            BodyWay::FromFaces => OnNet::Nothing,
        }
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = format!("can't change the edges of part {}", self.part);
        if self.to == BodyWay::FromFaces {
            // The faces stay as they are: only the record is written, and the steps in it go, as they are plain faces now.
            let mut b = new_net(before, self.part, &what)?;
            if let Some(was) = drawing_of(before.companion(), self.part).and_then(|x| x.body()) {
                b.plain_lines = was.plain_lines;
            }
            b.print = Print::Made;
            let part = self.part;
            let made = Made::new(before.design().clone(), ChangeEvent::companion(vec![CompanionKey::Drawings]));
            return Ok(made.recording(move |c, _| with_drawing(&c, part, Some(Drawing::Body(b)))));
        }
        on_the_net(self, self.part, before, cx, &what, || new_net(before, self.part, &what))
    }
}

// ------------------------------------------------------------------ on a net

/// Each once, in the record's order.
fn in_order(all: impl Iterator<Item = u32>, has: impl Fn(&u32) -> bool) -> Vec<u32> {
    all.filter(|id| has(id)).collect()
}

/// The points a pick names: those picked, the ends of its lines, those round its areas.
fn points_in(net: &Net, p: &Picked) -> Vec<u32> {
    let mut all: HashSet<u32> = p.points.iter().copied().collect();
    all.extend(p.lines.iter().filter_map(|l| net.line_by(*l)).flat_map(|l| l.ends));
    all.extend(p.areas.iter().filter_map(|a| net.area(*a)).flat_map(|a| &a.ring));
    in_order(net.body.points.iter().map(|p| p.id), |id| all.contains(id))
}

/// The lines a pick names: those picked, those between its points, those round its areas.
fn lines_in(net: &Net, p: &Picked) -> Vec<u32> {
    let points: HashSet<u32> = p.points.iter().copied().collect();
    let mut all: HashSet<u32> = p.lines.iter().copied().collect();
    all.extend(p.areas.iter().flat_map(|a| net.lines_of(*a)));
    all.extend(net.body.lines.iter().filter(|l| l.ends.iter().all(|p| points.contains(p))).map(|l| l.id));
    in_order(net.body.lines.iter().map(|l| l.id), |id| all.contains(id))
}

/// The areas a pick names: those picked, and those all of whose points or lines are.
fn areas_in(net: &Net, p: &Picked) -> Vec<u32> {
    let (points, lines, areas): (HashSet<u32>, HashSet<u32>, HashSet<u32>) = (p.points.iter().copied().collect(), p.lines.iter().copied().collect(), p.areas.iter().copied().collect());
    let round = |a: &u32| net.area(*a).is_some_and(|a| a.ring.iter().all(|p| points.contains(p)));
    in_order(net.body.areas.iter().map(|a| a.id), |id| areas.contains(id) || (!points.is_empty() && round(id)) || (!lines.is_empty() && net.lines_of(*id).iter().all(|l| lines.contains(l))))
}

fn refuse<T>(why: impl Into<String>) -> Result<T, SohError> {
    Err(SohError::new(why))
}

/// The picked points made corners, or run on through.
pub fn points_set(b: &BodyDrawing, pick: &Pick, to: PointWay) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let points = points_in(&net, &pick.all());
    if points.is_empty() {
        return refuse("no point is selected");
    }
    let named: HashSet<u32> = points.iter().copied().collect();
    let mut out = b.clone();
    out.points.iter_mut().filter(|p| named.contains(&p.id)).for_each(|p| p.corner = to.corner);
    // A curve kept beside a cut would take no notice.
    let changed: HashSet<u32> = net.body.points.iter().filter(|p| named.contains(&p.id) && p.corner != to.corner).map(|p| p.id).collect();
    let_go(&mut out, |l| l.ends.iter().any(|p| changed.contains(p)));
    let mut notes = vec![];
    if !to.corner {
        let now = Net::of(&out)?;
        let hard = |p: &u32| now.lines_at(*p).iter().filter(|l| now.is_hard(**l)).count();
        if points.iter().all(|p| hard(p) > 2) {
            notes.push(format!("edges still end there, as more than two hard edges meet at {}. Make all but two of them soft", if points.len() == 1 { "the point" } else { "each of the points" }));
        }
    }
    Ok(Changed::plain(out, notes))
}

/// The picked lines straight or curved, hard or soft, with handles or steps. Handles on the other side of a body that is kept alike are the mirror's.
pub fn lines_set(b: &BodyDrawing, pick: &Pick, to: LineWay) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let lines = lines_in(&net, &pick.all());
    if lines.is_empty() {
        return refuse(if pick.all().points.is_empty() { "no edge is selected" } else { "there is no edge between the points selected. Select both ends of one" });
    }
    let named: HashSet<u32> = lines.iter().copied().collect();
    let mut notes = vec![];
    let mut out = b.clone();
    if let Some(hard) = to.hard {
        let changed: HashSet<u32> = net.body.lines.iter().filter(|l| named.contains(&l.id) && l.hard != hard).flat_map(|l| l.ends).collect();
        out.lines.iter_mut().filter(|l| named.contains(&l.id)).for_each(|l| l.hard = hard);
        // What runs on through its ends is another thing now. The soft lines there go by the rules, so that Soft and Hard take each other back; the edges stay as they ran.
        let_go(&mut out, |l| l.ends.iter().any(|p| changed.contains(p)));
        if hard && !changed.is_empty() {
            edges_held(&net, &mut out)?;
        }
        if !hard && lines.iter().all(|l| net.beside(*l).len() < 2) {
            notes.push("they look hard still, as an edge on an open rim has nothing to run into on its other side".to_owned());
        }
    }
    let bent: HashMap<u32, [Vec3; 2]> = match to.handles {
        Some(Some(h)) => handles_for(&net, pick, h)?.into_iter().collect(),
        _ => HashMap::new(),
    };
    for l in out.lines.iter_mut().filter(|l| named.contains(&l.id)) {
        if let Some(straight) = to.straight {
            (l.straight, l.handles) = (straight, None);
        }
        match to.handles {
            Some(None) => l.handles = None,
            Some(Some(_)) if to.straight != Some(true) => (l.straight, l.handles, l.held) = (false, bent.get(&l.id).copied(), false),
            _ => {}
        }
        if let Some(steps) = to.steps {
            l.steps = steps;
        }
    }
    if to.straight == Some(false) && bent.is_empty() {
        let now = Net::of(&out)?;
        if lines.iter().all(|l| ends_hard(&now, *l)) {
            let marked = lines.iter().filter_map(|l| now.line_by(*l)).flat_map(|l| l.ends).all(|p| now.point(p).is_some_and(|p| p.corner));
            notes.push(if marked {
                "nothing bends yet, as the edges selected end at points marked Corner. Select those points and set them to Continuous".to_owned()
            } else {
                "nothing bends yet, as the edges selected end at hard corners. Select the edges that meet them there as well and make them soft".to_owned()
            });
        }
    }
    Ok(Changed::plain(out, notes))
}

/// Whether a line has nothing to run on into at either end, and never will as things are: a point marked corner, or one where hard lines meet.
fn ends_hard(net: &Net, line: u32) -> bool {
    let stops = |p: &u32| net.runs_on(line, *p).is_none() && (net.point(*p).is_some_and(|p| p.corner) || net.lines_at(*p).iter().any(|l| net.is_hard(*l)));
    net.line_by(line).is_some_and(|l| l.ends.iter().all(stops))
}

/// The handles of the one line that is picked, and of its mirror image. A line that is its own image keeps both halves alike: in the plane its handles stay in it, and
/// across it the end that was changed says how the other goes.
fn handles_for(net: &Net, pick: &Pick, h: [Vec3; 2]) -> Result<Vec<(u32, [Vec3; 2])>, SohError> {
    let both = Picked { lines: [&pick.own.lines[..], &pick.middle.lines[..]].concat(), ..Picked::default() };
    let ([line], true) = (&both.lines[..], pick.own.points.is_empty() && pick.own.areas.is_empty()) else { return refuse("handles are set for one edge at a time") };
    let Some(l) = net.line_by(*line) else { return refuse("no edge is selected") };
    let Some(m) = &pick.across else { return Ok(vec![(l.id, h)]) };
    let there = h.map(|v| way_by(m, &v));
    // Whether the image of its first end is nearer to the second end of `o`.
    let other_way = |o: &BodyLine| {
        let p = apply_point(m, &net.at(l.ends[0]));
        distance(&p, &net.at(o.ends[1])) < distance(&p, &net.at(o.ends[0]))
    };
    if pick.own.lines.is_empty() {
        let half = |a: &Vec3, b: &Vec3| lerp(a, b, 0.5);
        if !other_way(l) {
            return Ok(vec![(l.id, [half(&h[0], &there[0]), half(&h[1], &there[1])])]);
        }
        let c = curve(net, l.id, l.ends[0]);
        let was = [sub(&c[1], &c[0]), sub(&c[2], &c[3])];
        let changed = [0, 1].map(|k| distance(&h[k], &was[k]) > 1e-9);
        return Ok(vec![(l.id, match changed {
            [true, false] => [h[0], there[0]],
            [false, true] => [there[1], h[1]],
            _ => [half(&h[0], &there[1]), half(&h[1], &there[0])],
        })]);
    }
    let mut out = vec![(l.id, h)];
    if let Some(o) = pick.image.lines.first().and_then(|o| net.line_by(*o)) {
        out.push((o.id, if other_way(o) { [there[1], there[0]] } else { there }));
    }
    Ok(out)
}

/// The picked areas flat, one way or smooth, or their triangles parted the other way.
pub fn areas_set(b: &BodyDrawing, pick: &Pick, to: AreaWay) -> Result<Changed, SohError> {
    let net = Net::of(b)?;
    let areas = areas_in(&net, &pick.all());
    if areas.is_empty() {
        return refuse("no face is selected");
    }
    match to {
        AreaWay::Turned(on) => {
            let turn: HashSet<u32> = turnable(b, &areas)?.into_iter().collect();
            if turn.is_empty() {
                return refuse("only a face that is two triangles has a diagonal to turn, and none of those selected is");
            }
            let mut out = b.clone();
            out.areas.iter_mut().filter(|a| turn.contains(&a.id)).for_each(|a| a.turned = on);
            Ok(Changed::plain(out, vec![]))
        }
        AreaWay::Shape { shape: AreaShape::Flat, .. } => Ok(Changed::plain(flat(&net, &areas)?, vec![])),
        AreaWay::Shape { shape: AreaShape::OneWay, across } => {
            let out = one_way(&net, pick, &areas, &across.unwrap_or_default())?;
            let notes = nothing_bends(&out, &areas, "Select the faces beside it as well, and make the edges between them soft")?;
            Ok(Changed::plain(out, notes))
        }
        AreaWay::Round(r) => {
            // What is smooth already keeps the hard lines in it: their points are to stay.
            if areas.iter().all(|a| kind_of(&net, *a) == AreaKind::Smooth) {
                return rounded(&net, &areas, r);
            }
            let out = smooth(&net, &areas);
            rounded(&Net::of(&out)?, &areas, r)
        }
        AreaWay::Shape { shape: AreaShape::Smooth, .. } => {
            let out = smooth(&net, &areas);
            let picked: HashSet<u32> = areas.iter().copied().collect();
            let mut beside: Vec<u32> = areas.iter().flat_map(|a| net.lines_of(*a)).flat_map(|l| net.beside(l)).copied().filter(|a| !picked.contains(a)).collect();
            beside.sort_unstable();
            beside.dedup();
            let what = match beside.len() {
                0 => "An open rim counts as hard".to_owned(),
                1 => "Select the face beside it as well".to_owned(),
                n => format!("Select the {n} faces beside it as well"),
            };
            let notes = nothing_bends(&out, &areas, &what)?;
            Ok(Changed::plain(out, notes))
        }
    }
}

/// The note for areas that are flat all the same after they were told to bend. `what`: what to pick as well.
fn nothing_bends(b: &BodyDrawing, areas: &[u32], what: &str) -> Result<Vec<String>, SohError> {
    let net = Net::of(b)?;
    if !areas.iter().all(|a| kind_of(&net, *a) == AreaKind::Flat) {
        return Ok(vec![]);
    }
    // Everything in line and level, but free to bend, as beside a ring that was just cut. The round rim of a cylinder's end bends as far as it can already.
    let free = areas.iter().flat_map(|a| net.lines_of(*a)).any(|l| !ends_hard(&net, l) && is_straight(&net, l));
    Ok(vec![if free {
        "nothing bends yet, as all of it lies in one plane. It will as soon as one of its points is moved".to_owned()
    } else {
        format!("nothing bends yet, as its edges are hard or end at hard corners. {what}")
    }])
}

fn smooth(net: &Net, areas: &[u32]) -> BodyDrawing {
    let picked: HashSet<u32> = areas.iter().copied().collect();
    // Between two picked areas.
    let inside = |l: u32| net.beside(l).len() == 2 && net.beside(l).iter().all(|a| picked.contains(a));
    let named: HashSet<u32> = areas.iter().flat_map(|a| net.lines_of(*a)).collect();
    let mut out = net.body.clone();
    let mut opened = HashSet::new();
    for p in out.points.iter_mut().filter(|p| p.corner && net.lines_at(p.id).iter().all(|l| inside(*l))) {
        p.corner = false;
        opened.insert(p.id);
    }
    let (mut changed, mut softened) = (HashSet::new(), HashSet::new());
    for l in out.lines.iter_mut().filter(|l| named.contains(&l.id)) {
        let soften = inside(l.id) && l.hard;
        if l.straight || soften || l.ends.iter().any(|p| opened.contains(p)) {
            (l.straight, l.hard, l.handles) = (false, l.hard && !soften, None);
            changed.insert(l.id);
            if soften {
                softened.extend(l.ends);
            }
        }
    }
    let_go(&mut out, |l| l.ends.iter().any(|p| softened.contains(p)));
    left_to_the_rules(net, &mut out, &picked, &changed);
    out
}

/// What a cut kept of an area's old patch goes with the lines it was made for.
fn left_to_the_rules(net: &Net, b: &mut BodyDrawing, areas: &HashSet<u32>, changed: &HashSet<u32>) {
    for a in b.areas.iter_mut().filter(|a| a.inner.is_some() && areas.contains(&a.id)) {
        if net.lines_of(a.id).iter().any(|l| changed.contains(l)) {
            a.inner = None;
        }
    }
}

/// Less than this of a side's length along the direction asked for, and it doesn't run that way.
const RUNS_THAT_WAY: f64 = 0.1;

fn one_way(net: &Net, pick: &Pick, areas: &[u32], across: &Vec3) -> Result<BodyDrawing, SohError> {
    let image: HashSet<u32> = areas_in(net, &pick.image).into_iter().collect();
    let own: HashSet<u32> = areas_in(net, &pick.own).into_iter().collect();
    let (mut straight, mut curved) = (HashSet::new(), HashSet::new());
    for area in areas {
        let (sides, at) = (net.sides(*area), net.corners(*area).iter().map(|p| net.at(*p)).collect::<Vec<_>>());
        if sides.len() == 3 && kind_of(net, *area) == AreaKind::OneWay {
            // A cone's side: straight to its tip as it is.
            continue;
        }
        let [a, b, c, d] = at[..] else {
            return refuse(format!("face {area} has {} side{}, and one that bends one way takes four", sides.len(), if sides.len() == 1 { "" } else { "s" }));
        };
        let way = match &pick.across {
            Some(m) if image.contains(area) && !own.contains(area) => unit(&way_by(m, across)),
            _ => unit(across),
        };
        // The mean way of each pair of sides that lie across from each other.
        let runs = [add(&sub(&b, &a), &sub(&c, &d)), add(&sub(&c, &b), &sub(&d, &a))].map(|v| dot(&unit(&v), &way).abs());
        if runs[0].max(runs[1]) < RUNS_THAT_WAY {
            return refuse(format!("face {area} has no edges that run that way. Choose the other direction, or select it by itself"));
        }
        let k = usize::from(runs[1] > runs[0]);
        straight.extend([k, k + 2].iter().flat_map(|k| &sides[*k]).copied());
        curved.extend([1 - k, 3 - k].iter().flat_map(|k| &sides[*k]).copied());
    }
    let mut out = net.body.clone();
    let mut changed = HashSet::new();
    for l in &mut out.lines {
        // One that is across for one area and along for another has to be straight for the first.
        let to = if straight.contains(&l.id) { true } else if curved.contains(&l.id) { false } else { continue };
        if l.straight != to {
            (l.straight, l.handles) = (to, None);
            changed.insert(l.id);
        }
    }
    left_to_the_rules(net, &mut out, &areas.iter().copied().collect(), &changed);
    Ok(out)
}

// ------------------------------------------------------------------ round

/// How full the dome is: 2 is an ellipse. A little more, as the areas between its lines lie flatter than the lines do.
const FULL: f64 = 2.5;
/// The end's length is kept to this share of it.
const LENGTH_KEPT: f64 = 1e-3;
/// Places along each side of an area at which its farthest one is looked for.
const LOOKS: u32 = 10;

/// What the free points of a pick move onto. `ball` leads ways into the space where it is a ball of 1, `out` back.
enum Dome {
    /// Over a rim, `h` high.
    End { c: Vec3, up: Vec3, x: Vec3, y: Vec3, rim: Vec<[Vec3; 2]>, girth: Vec3, wide: f64, low: f64, h: f64 },
    /// A body without a rim: the ellipsoid in its box, where the curves are made.
    Whole { c: Vec3, half: Vec3 },
}

impl Dome {
    /// How far out over the rim's plane, and how high.
    fn flat(&self, p: &Vec3) -> (Vec2, f64) {
        let Dome::End { c, up, x, y, .. } = self else { return ([0.0; 2], 0.0) };
        let d = sub(p, c);
        ([dot(&d, x), dot(&d, y)], dot(&d, up))
    }

    fn ball(&self, net: &Net, v: &Vec3) -> Vec3 {
        match self {
            Dome::Whole { half, .. } => {
                let v = net.made_way(v);
                std::array::from_fn(|k| v[k] / half[k])
            }
            Dome::End { up, x, y, girth: [a, b, d], wide, low, h, .. } => {
                let (p, q) = (dot(v, x), dot(v, y));
                [(a * p + b * q) / wide, d * q / wide, dot(v, up) / (h * (1.0 - low))]
            }
        }
    }

    fn out(&self, net: &Net, v: &Vec3) -> Vec3 {
        match self {
            Dome::Whole { half, .. } => net.out_way(&std::array::from_fn(|k| v[k] * half[k])),
            Dome::End { up, x, y, girth: [a, b, d], wide, low, h, .. } => {
                let q = v[1] * wide / d;
                let p = (v[0] * wide - b * q) / a;
                add_scaled(&add_scaled(&scale(x, p), y, q), up, v[2] * h * (1.0 - low))
            }
        }
    }

    /// Where a way out from the middle, of length 1, meets the rim: how far out and how high.
    fn rim_at(&self, d: Vec2) -> (f64, f64) {
        let Dome::End { rim, .. } = self else { return (1.0, 0.0) };
        let mut best = (0.0, 0.0);
        for [p, q] in rim {
            let (sx, sy) = (q[0] - p[0], q[1] - p[1]);
            let by = sx * d[1] - sy * d[0];
            if by.abs() < 1e-12 {
                continue;
            }
            let (t, s) = ((sx * p[1] - sy * p[0]) / by, (d[0] * p[1] - d[1] * p[0]) / by);
            if (-1e-9..=1.0 + 1e-9).contains(&s) && t > best.0 {
                best = (t, p[2] + s * (q[2] - p[2]));
            }
        }
        best
    }

    /// The place on an end's dome out along `d` and as steep as `[out, up]`.
    fn place(&self, d: Vec2, [x, y]: Vec2) -> Vec3 {
        let Dome::End { c, up, x: ex, y: ey, girth: [a, b, g], wide, low, h, .. } = self else { return [0.0; 3] };
        let (far, base) = self.rim_at(d);
        // The rim's own shape goes over into a round one toward the tip.
        let round = 1.0 / length(&[a * d[0] + b * d[1], g * d[1], 0.0]);
        let f = pow(pow(x.abs(), FULL) + pow(y.abs(), FULL), -1.0 / FULL);
        let k = low + y * f * (1.0 - low);
        let high = k.max(0.0);
        let still = (1.0 - high * high).max(0.0);
        let r = x * f * wide * (round + (far - round) * still * still);
        add_scaled(&add_scaled(&add_scaled(c, ex, r * d[0]), ey, r * d[1]), up, base * (1.0 - high) + k * h)
    }

    /// Which way out a place lies, and how steeply up. `top`: how high counts as the tip.
    fn seen(&self, p: &Vec3, top: f64) -> Option<(Vec2, Vec2)> {
        let Dome::End { girth: [a, b, g], wide, low, .. } = self else { return None };
        let (d, high) = self.flat(p);
        let l = length(&[d[0], d[1], 0.0]);
        if l < 1e-9 * top {
            return None;
        }
        let u = [d[0] / l, d[1] / l];
        let base = self.rim_at(u).1;
        let share = clamp((high - base) / (top - base).max(0.05 * top), 0.0, 1.0);
        let v = unit(&[length(&[a * d[0] + b * d[1], g * d[1], 0.0]) / wide, (share - low) / (1.0 - low), 0.0]);
        Some((u, [v[0], v[1]]))
    }

    /// The place on the dome over `p`, and the way it faces there, as a ball's.
    fn over(&self, net: &Net, p: &Vec3, top: f64) -> (Vec3, Vec3) {
        match self {
            Dome::Whole { c, .. } => {
                let n = unit(&self.ball(net, &sub(p, c)));
                (add(c, &self.out(net, &n)), n)
            }
            Dome::End { c, up, h, .. } => match self.seen(p, top) {
                None => (add_scaled(c, up, *h), [0.0, 0.0, 1.0]),
                Some((d, e)) => (self.place(d, e), self.faces(net, d, e)),
            },
        }
    }

    fn faces(&self, net: &Net, d: Vec2, e: Vec2) -> Vec3 {
        const BY: f64 = 0.02;
        if e[0] < 1e-6 {
            return [0.0, 0.0, 1.0];
        }
        let turned = |v: Vec2, by: f64| [v[0] * cos(by) - v[1] * sin(by), v[0] * sin(by) + v[1] * cos(by)];
        let up = turned(e, BY);
        let round = sub(&self.place(turned(d, BY), e), &self.place(turned(d, -BY), e));
        let rise = sub(&self.place(d, if up[0] > 0.0 { up } else { [0.0, 1.0] }), &self.place(d, turned(e, -BY)));
        unit(&cross(&self.ball(net, &round), &self.ball(net, &rise)))
    }
}

/// Free points that hang together, and what is round them.
struct Free {
    points: Vec<u32>,
    areas: Vec<u32>,
    /// The lines of those areas that lie between one of them and something else.
    rim: Vec<u32>,
}

fn free_in(net: &Net, picked: &[u32]) -> Vec<Free> {
    let inside: HashSet<u32> = picked.iter().copied().collect();
    let soft = |l: &u32| !net.is_hard(*l) && net.beside(*l).iter().all(|a| inside.contains(a));
    let free = |p: u32| net.point(p).is_some_and(|x| !x.corner) && net.lines_at(p).iter().all(soft);
    let mut seen = HashSet::new();
    let mut out = vec![];
    for first in points_in(net, &Picked { areas: picked.to_vec(), ..Picked::default() }) {
        if !free(first) || !seen.insert(first) {
            continue;
        }
        let (mut points, mut areas) = (vec![first], vec![]);
        let mut i = 0;
        while i < points.len() {
            for a in net.areas_at(points[i]) {
                if !areas.contains(&a) {
                    areas.push(a);
                    points.extend(net.area(a).into_iter().flat_map(|a| &a.ring).copied().filter(|p| free(*p) && seen.insert(*p)));
                }
            }
            i += 1;
        }
        let lines: HashSet<u32> = areas.iter().flat_map(|a| net.lines_of(*a)).collect();
        let rim = in_order(net.body.lines.iter().map(|l| l.id), |l| lines.contains(l) && net.beside(*l).iter().filter(|a| areas.contains(a)).count() == 1);
        out.push(Free { points, areas, rim });
    }
    out
}

/// Places all over the skin of areas, dense enough to say how far it reaches.
fn reach(net: &Net, areas: &[u32]) -> Result<Vec<Vec3>, SohError> {
    let all = Surfaces::of(net);
    let mut out = vec![];
    for a in areas {
        let s = Surface::one(&all, *a)?;
        let share = |k: u32| f64::from(k) / f64::from(LOOKS);
        if s.is_plane() {
            for l in net.lines_of(*a).into_iter().filter_map(|l| net.line_by(l)) {
                let c = curve(net, l.id, l.ends[0]);
                out.extend((0..=LOOKS).map(|k| at(&c, share(k))));
            }
        } else {
            out.extend((0..=LOOKS).flat_map(|u| (0..=LOOKS).map(move |v| [u, v])).map(|uv| s.at(uv.map(share))));
        }
    }
    Ok(out)
}

/// How far places lie apart along each way where the curves are made.
fn sizes(net: &Net, places: &[Vec3]) -> [Vec3; 2] {
    let m = net.body.shaped.and_then(|m| crate::model::mat4::invert_affine(&m).ok());
    let mut out = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for p in places {
        let p = m.as_ref().map_or(*p, |m| apply_point(m, p));
        for k in 0..3 {
            out[0][k] = out[0][k].min(p[k]);
            out[1][k] = out[1][k].max(p[k]);
        }
    }
    out
}

/// The dome over a rim, with the height of the tip by the skin and by the points. None where the rim goes round no end: a band with two rims, or one in no order.
fn end_over(net: &Net, f: &Free) -> Result<Option<(Dome, f64, f64)>, SohError> {
    let ends: Vec<[u32; 2]> = f.rim.iter().filter_map(|l| net.line_by(*l)).map(|l| l.ends).collect();
    // One ring that closes on itself.
    let (mut at, mut ring) = (ends[0][1], vec![ends[0][0]]);
    let mut left: Vec<[u32; 2]> = ends[1..].to_vec();
    while let Some(k) = left.iter().position(|e| e.contains(&at)) {
        let e = left.swap_remove(k);
        ring.push(at);
        at = if e[0] == at { e[1] } else { e[0] };
    }
    if !left.is_empty() || at != ring[0] {
        return Ok(None);
    }
    let whole = ends.iter().map(|[p, q]| distance(&net.at(*p), &net.at(*q))).sum::<f64>();
    let c = ends.iter().fold([0.0; 3], |s, [p, q]| {
        let (p, q) = (net.at(*p), net.at(*q));
        add_scaled(&s, &lerp(&p, &q, 0.5), distance(&p, &q) / whole)
    });
    // What the areas enclose together: by the rim alone, however the points inside lie.
    let way = f.areas.iter().filter_map(|a| net.area(*a)).fold([0.0; 3], |s, a| add(&s, &newell(&a.ring.iter().map(|p| sub(&net.at(*p), &c)).collect::<Vec<_>>())));
    let mut up = unit(&way);
    let places = reach(net, &f.areas)?;
    let tip = |up: &Vec3| places.iter().map(|p| dot(&sub(p, &c), up)).fold(0.0, f64::max);
    // A dent goes inward.
    let dent = scale(&up, -1.0);
    if tip(&dent) > tip(&up) {
        up = dent;
    }
    let h = tip(&up);
    let x = unit_across(&up);
    let y = cross(&up, &x);
    let mut dome = Dome::End { c, up, x, y, rim: vec![], girth: [1.0, 0.0, 1.0], wide: 1.0, low: 0.0, h };
    let on = |p: u32| {
        let (d, high) = dome.flat(&net.at(p));
        [d[0], d[1], high]
    };
    let lines: Vec<[Vec3; 2]> = (0..ring.len()).map(|k| [on(ring[k]), on(ring[(k + 1) % ring.len()])]).collect();
    let round: f64 = lines.iter().map(|[p, q]| atan2(p[0] * q[1] - p[1] * q[0], p[0] * q[0] + p[1] * q[1])).sum();
    if up == [0.0; 3] || h < 1e-3 * whole || (round.abs() - 2.0 * PI).abs() > 1e-6 {
        return Ok(None);
    }
    // Its girth as an ellipse, as large as it goes inside.
    let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
    let along = |n: u32| lines.iter().flat_map(move |[p, q]| (0..=n).map(move |k| (lerp(p, q, f64::from(k) / f64::from(n)), distance(p, q))));
    for (p, l) in along(8) {
        xx += l * p[0] * p[0];
        xy += l * p[0] * p[1];
        yy += l * p[1] * p[1];
    }
    let by = xx * yy - xy * xy;
    let a = (yy / by).sqrt();
    let b = -xy / by / a;
    let d = (xx / by - b * b).sqrt();
    let least = along(16).map(|(p, _)| length(&[a * p[0] + b * p[1], d * p[1], 0.0])).fold(f64::INFINITY, f64::min);
    let tips: Vec<Vec3> = f.points.iter().map(|p| on(*p)).collect();
    let top = tips.iter().map(|p| p[2]).fold(0.0, f64::max);
    if let Dome::End { rim, girth, .. } = &mut dome {
        (*rim, *girth) = (lines, [a / least, b / least, d / least]);
    }
    // Wider than its rim it stays so. Else it goes on as the skin comes in at the rim.
    let out = |p: &Vec3| {
        let l = length(&[p[0], p[1], 0.0]);
        if l > 1e-9 * h { l / dome.rim_at([p[0] / l, p[1] / l]).0 } else { 0.0 }
    };
    let most = tips.iter().map(out).fold(0.0, f64::max);
    let share = if most > 1.0 + 1e-9 {
        (1.0 - 1.0 / (most * most)).sqrt()
    } else {
        let mut slopes = vec![];
        for p in &ring {
            for l in net.lines_at(*p).iter().filter(|l| !net.beside(**l).iter().any(|a| f.areas.contains(a))).filter_map(|l| net.line_by(*l)) {
                let from = net.at(if l.ends[0] == *p { l.ends[1] } else { l.ends[0] });
                let (d, far) = (dome.flat(&net.at(*p)).0, dome.flat(&from));
                let rise = dome.flat(&net.at(*p)).1 - far.1;
                let l2 = d[0] * d[0] + d[1] * d[1];
                if rise > 1e-9 * h && l2 > 0.0 {
                    slopes.push(((d[0] - far.0[0]) * d[0] + (d[1] - far.0[1]) * d[1]) / l2 / rise * h);
                }
            }
        }
        let g = clamp(slopes.iter().sum::<f64>() / slopes.len().max(1) as f64, -0.4, 0.0);
        g / (1.0 + g)
    };
    if let Dome::End { wide, low, .. } = &mut dome {
        (*wide, *low) = (1.0 / (1.0 - share * share).sqrt(), share / (1.0 + share));
    }
    Ok(Some((dome, h, if top > 0.0 { top } else { h })))
}

/// The points and lines of `f` moved the share `r` of the way onto `dome`. `top`: how high the points reach now.
fn onto(net: &Net, f: &Free, dome: &Dome, top: f64, r: f64) -> BodyDrawing {
    let goes: HashMap<u32, (Vec3, Vec3)> = f.points.iter().map(|p| (*p, dome.over(net, &net.at(*p), top))).collect();
    let place = |p: u32| goes.get(&p).map_or_else(|| net.at(p), |g| g.0);
    let chord = |l: &BodyLine, from: u32| dome.ball(net, &sub(&place(if l.ends[0] == from { l.ends[1] } else { l.ends[0] }), &place(from)));
    let mut out = net.body.clone();
    out.points.iter_mut().filter(|p| goes.contains_key(&p.id)).for_each(|p| p.at = lerp(&p.at, &place(p.id), r));
    for l in out.lines.iter_mut().filter(|l| l.ends.iter().any(|p| goes.contains_key(p))) {
        let was = curve(net, l.id, l.ends[0]);
        let now = [sub(&was[1], &was[0]), sub(&was[2], &was[3])];
        let mut to = [0, 1].map(|k| {
            let (p, d) = (l.ends[k], chord(l, l.ends[k]));
            let on = net.runs_on(l.id, p).and_then(|n| net.line_by(n));
            let along = |v: &Vec3, n: &Vec3| unit(&add_scaled(v, n, -dot(v, n)));
            let way = match (goes.get(&p), on) {
                // Two that run on into each other leave in opposite ways.
                (Some((_, n)), Some(next)) => along(&sub(&unit(&d), &unit(&chord(next, p))), n),
                (Some((_, n)), None) => along(&d, n),
                // At the rim as it left before, so that what lies outside keeps its shape.
                (None, Some(_)) => unit(&dome.ball(net, &now[k])),
                (None, None) => along(&d, &dome.over(net, &net.at(p), top).1),
            };
            let far = length(&d);
            scale(&way, far / (3.0 * ((1.0 + dot(&way, &d) / far) / 2.0).max(0.5)))
        });
        // As long as it takes for the line's middle to lie on the dome.
        let mid = lerp(&place(l.ends[0]), &place(l.ends[1]), 0.5);
        let bow = scale(&add(&to[0], &to[1]), 3.0 / 8.0);
        if length(&bow) > 1e-3 * length(&to[0]) {
            let h = if let Dome::End { h, .. } = dome { *h } else { 1.0 };
            let off = dome.ball(net, &sub(&dome.over(net, &mid, h).0, &mid));
            let by = clamp(dot(&off, &bow) / dot(&bow, &bow), 0.1, 1.4);
            to = to.map(|v| scale(&v, by));
        }
        (l.straight, l.held) = (false, true);
        l.handles = Some([0, 1].map(|k| lerp(&now[k], &dome.out(net, &to[k]), r)));
    }
    // What a cut kept of the old patches goes by as much.
    out.areas.iter_mut().filter(|a| f.areas.contains(&a.id)).for_each(|a| a.inner = a.inner.filter(|_| r < 1.0).map(|i| i.map(|v| scale(&v, 1.0 - r))));
    out
}

/// The points inside the picked areas moved the share `r` of the way to the roundest shape over their rim. The farthest place of the skin stays as far out as it was: the
/// dome is made as high as that takes.
fn rounded(net: &Net, areas: &[u32], r: f64) -> Result<Changed, SohError> {
    let mut out = net.body.clone();
    if r <= 0.0 {
        return Ok(Changed::plain(out, vec![]));
    }
    let all = free_in(net, areas);
    let mut stays = all.is_empty();
    for f in &all {
        let to = if f.rim.is_empty() { Some(whole_round(net, f, r)?) } else { end_round(net, f, r)? };
        let Some(to) = to else {
            stays = true;
            continue;
        };
        // Pieces that hang together share no free point, so each takes its own.
        let (points, own): (HashSet<u32>, HashSet<u32>) = (f.points.iter().copied().collect(), f.areas.iter().copied().collect());
        out.points.iter_mut().zip(to.points).filter(|(p, _)| points.contains(&p.id)).for_each(|(p, t)| *p = t);
        out.lines.iter_mut().zip(to.lines).filter(|(l, _)| l.ends.iter().any(|p| points.contains(p))).for_each(|(l, t)| *l = t);
        out.areas.iter_mut().zip(to.areas).filter(|(a, _)| own.contains(&a.id)).for_each(|(a, t)| *a = t);
    }
    let notes = if stays { vec!["some of it didn't get rounder. Round moves the points inside the selection, so select an end together with the faces around it".to_owned()] } else { vec![] };
    Ok(Changed::plain(out, notes))
}

fn end_round(net: &Net, f: &Free, r: f64) -> Result<Option<BodyDrawing>, SohError> {
    let Some((mut dome, tip, top)) = end_over(net, f)? else { return Ok(None) };
    let mut made = |high: f64| -> Result<(BodyDrawing, f64), SohError> {
        if let Dome::End { h, .. } = &mut dome {
            *h = high;
        }
        let to = onto(net, f, &dome, top, r);
        let far = reach(&Net::of(&to)?, &f.areas)?.iter().map(|p| dome.flat(p).1).fold(0.0, f64::max);
        Ok((to, far - tip))
    };
    let mut from = tip;
    let (mut to, mut off) = made(from)?;
    // What is halfway there follows the height by its share only.
    let mut next = from - off / r;
    for _ in 0..8 {
        if off.abs() <= LENGTH_KEPT * tip {
            break;
        }
        next = clamp(next, 0.25 * tip, 4.0 * tip);
        let (t, o) = made(next)?;
        let step = if o == off { 0.0 } else { o * (next - from) / (o - off) };
        (from, next) = (next, next - step);
        if o.abs() < off.abs() || o.abs() <= LENGTH_KEPT * tip {
            to = t;
        }
        off = o;
    }
    Ok(Some(to))
}

fn whole_round(net: &Net, f: &Free, r: f64) -> Result<BodyDrawing, SohError> {
    let [lo, hi] = sizes(net, &reach(net, &f.areas)?);
    let want = sub(&hi, &lo);
    let mut half = scale(&want, 0.5);
    let c = net.out(&lerp(&lo, &hi, 0.5));
    let mut to = net.body.clone();
    for _ in 0..8 {
        to = onto(net, f, &Dome::Whole { c, half }, 1.0, r);
        let [lo, hi] = sizes(net, &reach(&Net::of(&to)?, &f.areas)?);
        let off: Vec3 = std::array::from_fn(|k| hi[k] - lo[k] - want[k]);
        if (0..3).all(|k| off[k].abs() <= LENGTH_KEPT * want[k]) {
            break;
        }
        half = std::array::from_fn(|k| clamp(half[k] - 0.5 * off[k] / r, 0.125 * want[k], 2.0 * want[k]));
    }
    Ok(to)
}

// ------------------------------------------------------------------ flat

/// Nearer to a plane than this is in it.
const IN_PLANE: f64 = 1e-9;
/// A point goes to a plane along the planes of the flat areas beside it, but not where the way there is more than four times as far as straight down.
const LEAST_WAY: f64 = 0.25;

/// A plane that a point has to come into, or has to stay in.
struct Level {
    n: Vec3,
    at: Vec3,
    /// The area to name.
    area: u32,
}

impl Level {
    fn above(&self, p: &Vec3) -> f64 {
        dot(&sub(p, &self.at), &self.n)
    }
}

/// The mean plane of areas: through the middle of their points, square to what they enclose together.
fn mean_plane(net: &Net, areas: &[u32]) -> Result<Level, SohError> {
    let rings: Vec<Vec<Vec3>> = areas.iter().filter_map(|a| net.area(*a)).map(|a| a.ring.iter().map(|p| net.at(*p)).collect()).collect();
    let points = points_in(net, &Picked { areas: areas.to_vec(), ..Picked::default() });
    let middle = scale(&points.iter().fold([0.0; 3], |s, p| add(&s, &net.at(*p))), 1.0 / points.len() as f64);
    // From the middle, so that far from the origin the sums keep their digits.
    let ways: Vec<Vec3> = rings.iter().map(|r| newell(&r.iter().map(|p| sub(p, &middle)).collect::<Vec<_>>())).collect();
    let n = unit(&ways.iter().fold([0.0; 3], |s, v| add(&s, v)));
    if n == [0.0; 3] || ways.iter().any(|v| dot(&unit(v), &n) < 0.5) {
        return refuse(if areas.len() == 1 { format!("face {} encloses nothing, so there is no plane for it", areas[0]) } else { "the faces selected face too many ways to lie in one plane. Select fewer of them".to_owned() });
    }
    Ok(Level { n, at: middle, area: areas[0] })
}

/// The picked areas parted into those that run into each other on soft lines.
fn on_soft_lines(net: &Net, areas: &[u32]) -> Vec<Vec<u32>> {
    let picked: HashSet<u32> = areas.iter().copied().collect();
    let mut seen = HashSet::new();
    let mut out = vec![];
    for first in areas {
        if !seen.insert(*first) {
            continue;
        }
        let mut group = vec![*first];
        let mut i = 0;
        while i < group.len() {
            for l in net.lines_of(group[i]).into_iter().filter(|l| !net.is_hard(*l)) {
                for a in net.beside(l).iter().filter(|a| picked.contains(a)) {
                    if seen.insert(*a) {
                        group.push(*a);
                    }
                }
            }
            i += 1;
        }
        out.push(group);
    }
    out
}

fn flat(net: &Net, areas: &[u32]) -> Result<BodyDrawing, SohError> {
    let mut goes: Vec<(Level, Vec<u32>)> = vec![];
    for g in on_soft_lines(net, areas) {
        goes.push((mean_plane(net, &g)?, g));
    }
    // By point: the planes it is to come into, and the flat areas it is a point of, whose planes it has to stay in.
    let mut into: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut moving: HashSet<u32> = HashSet::new();
    for (i, (to, group)) in goes.iter().enumerate() {
        let points = points_in(net, &Picked { areas: group.clone(), ..Picked::default() });
        if points.iter().all(|p| to.above(&net.at(*p)).abs() <= IN_PLANE) {
            continue;
        }
        moving.extend(group);
        points.into_iter().for_each(|p| into.entry(p).or_default().push(i));
    }
    let mut out = net.body.clone();
    let mut stays: HashMap<u32, Option<Level>> = HashMap::new();
    for p in &mut out.points {
        let Some(to) = into.get(&p.id) else { continue };
        let mut keep = vec![];
        for a in net.areas_at(p.id).into_iter().filter(|a| !moving.contains(a)) {
            if stays.entry(a).or_insert_with(|| flat_beside(net, a)).is_some() {
                keep.push(a);
            }
        }
        let keep: Vec<&Level> = keep.iter().filter_map(|a| stays[a].as_ref()).collect();
        p.at = brought(&p.at, &keep, &to.iter().map(|i| &goes[*i].0).collect::<Vec<_>>())?;
    }
    // Straight now, but for what bends in the plane itself.
    let plane_of: HashMap<u32, usize> = goes.iter().enumerate().flat_map(|(i, g)| g.1.iter().map(move |a| (*a, i))).collect();
    out.areas.iter_mut().filter(|a| plane_of.contains_key(&a.id)).for_each(|a| a.inner = None);
    loop {
        let now = Net::of(&out)?;
        let leaves = |l: &BodyLine, i: usize| curve(&now, l.id, l.ends[0]).iter().any(|p| goes[i].0.above(p).abs() > IN_PLANE);
        let mut to: HashSet<u32> = HashSet::new();
        for (a, i) in areas.iter().filter_map(|a| Some((a, *plane_of.get(a)?))) {
            to.extend(now.lines_of(*a).into_iter().filter_map(|l| now.line_by(l)).filter(|l| !l.straight && (is_straight(&now, l.id) || leaves(l, i))).map(|l| l.id));
        }
        if to.is_empty() {
            return Ok(out);
        }
        out.lines.iter_mut().filter(|l| to.contains(&l.id)).for_each(|l| (l.straight, l.handles) = (true, None));
    }
}

/// The plane of a flat area that isn't picked. None for one that isn't flat, and for a triangle of straight lines, which stays flat wherever its points go.
fn flat_beside(net: &Net, area: u32) -> Option<Level> {
    let ring: Vec<Vec3> = net.area(area)?.ring.iter().map(|p| net.at(*p)).collect();
    if (ring.len() == 3 && net.lines_of(area).iter().all(|l| is_straight(net, *l))) || kind_of(net, area) != AreaKind::Flat {
        return None;
    }
    Some(Level { n: fitted_plane(&ring)?.n, at: ring[0], area })
}

/// A point brought into planes while it stays in others, by the shortest way there is.
fn brought(p: &Vec3, stays: &[&Level], into: &[&Level]) -> Result<Vec3, SohError> {
    // The directions that are taken: unit ones, square to each other.
    let mut taken: Vec<Vec3> = vec![];
    let left = |n: &Vec3, taken: &[Vec3]| taken.iter().fold(*n, |v, t| add_scaled(&v, t, -dot(t, n)));
    for s in stays {
        let n = left(&s.n, &taken);
        if length(&n) > 1e-6 {
            taken.push(unit(&n));
        }
    }
    let mut at = *p;
    for (i, t) in into.iter().enumerate() {
        let far = t.above(&at);
        let n = left(&t.n, &taken);
        let l = length(&n);
        if l < LEAST_WAY {
            if far.abs() <= IN_PLANE {
                continue;
            }
            // The one that is in the way most.
            let turn = |s: &Level| dot(&s.n, &t.n).abs();
            let most = stays.iter().chain(&into[..i]).max_by(|a, b| turn(a).total_cmp(&turn(b)));
            return refuse(match most {
                Some(s) if stays.iter().any(|x| x.area == s.area) => format!("face {} beside it is flat, and would lose a point out of its plane. Select that face as well, or move the point first", s.area),
                Some(s) => format!("faces {} and {} can't both be flat with the points they share. Select one of them, or make the edge between them soft", s.area, t.area),
                None => format!("face {} has no plane", t.area),
            });
        }
        at = add_scaled(&at, &n, -far / (l * l));
        taken.push(scale(&n, 1.0 / l));
    }
    Ok(at)
}

// ------------------------------------------------------------------ new lines

/// New lines settled once, as they come into being: hard where their two areas meet at more than 40 degrees (geometry/normals.rs `SMOOTH_CREASE_DEG`), measured
/// in the ship, soft otherwise. Tools that know better, as push-pull does of its rims, say so themselves and don't ask.
pub fn settle_new(b: BodyDrawing, lines: &[u32]) -> Result<BodyDrawing, SohError> {
    let least = cos(SMOOTH_CREASE_DEG * PI / 180.0) - 1e-12;
    let hard: HashMap<u32, bool> = {
        let net = Net::of(&b)?;
        let turns = |l: &u32| match net.beside(*l) {
            [a, c] => dot(&faces_beside(&net, *a, *l), &faces_beside(&net, *c, *l)) < least,
            _ => false,
        };
        lines.iter().map(|l| (*l, turns(l))).collect()
    };
    let mut b = b;
    b.lines.iter_mut().for_each(|l| l.hard = hard.get(&l.id).copied().unwrap_or(l.hard));
    Ok(b)
}

/// Whether hard and soft differ in the light alone for a line: it is straight, as is every line at its two ends, between areas that are straight one way at least.
pub(super) fn light_alone(all: &Surfaces, l: &BodyLine) -> bool {
    let net = all.net;
    let straight = |p: &u32| net.lines_at(*p).iter().all(|x| net.line_by(*x).is_some_and(|x| x.straight));
    l.ends.iter().all(straight) && net.beside(l.id).iter().all(|a| all.kind(*a) != AreaKind::Smooth)
}

/// Which lines of part `part` are to be hard, and which soft, now that its faces are lit as in `lit`: `flat` when each triangle by itself, else smooth as far as they are.
/// A body is lit by its lines at the next edit, which would take the light back otherwise. Only those that bend nothing by it (`light_alone`). None for a part without a body.
pub(crate) fn lines_by_light(before: &State, part: PartId, lit: &Arc<Mesh>, flat: bool) -> Result<HashMap<u32, bool>, SohError> {
    let own = drawing_of(before.companion(), part).is_some_and(|x| matches!(&*x.drawing, Drawing::Body(_)));
    let Some(b) = Some(part).filter(|_| own).and_then(|p| body_here(before, p)) else { return Ok(HashMap::new()) };
    let here = placed(&b)?;
    let net = Net::of(&here)?;
    let all = Surfaces::of(&net);
    let v = welded_view(lit);
    let mut places = Welder::new();
    here.points.iter().for_each(|p| {
        places.id(&p.at);
    });
    let number: Vec<u32> = v.m.pos.iter().map(|p| places.find(p).unwrap_or(u32::MAX)).collect();
    let runs_on = light_across(v, &number);
    let of: HashMap<u32, u32> = here.points.iter().filter_map(|p| Some((p.id, places.find(&p.at)?))).collect();
    let hard = |l: &BodyLine| if flat { Some(true) } else { runs_on.get(&pair(of[&l.ends[0]], of[&l.ends[1]])).map(|on| !on) };
    Ok(here.lines.iter().filter(|l| net.beside(l.id).len() == 2 && light_alone(&all, l)).filter_map(|l| hard(l).filter(|h| *h != l.hard).map(|h| (l.id, h))).collect())
}

/// The record with those lines of a part hard or soft.
pub(crate) fn with_lines_lit(c: Arc<Companion>, part: PartId, hard: &HashMap<u32, bool>) -> Result<Arc<Companion>, SohError> {
    let Some(x) = drawing_of(&c, part) else { return Ok(c) };
    let Drawing::Body(b) = &*x.drawing else { return Ok(c) };
    let mut b = b.clone();
    b.lines.iter_mut().for_each(|l| l.hard = hard.get(&l.id).copied().unwrap_or(l.hard));
    with_drawing(&c, x.part, Some(Drawing::Body(b)))
}

/// `to`, made of `was`, with the soft lines hard that lay flat between their areas and that are folded at more than 40 degrees now. Where it is flat soft and hard look the
/// same, so nobody said that the light is to run on there: it is as with a new line (`settle_new`), and as with the edges of any part (geometry/relight.rs).
pub(super) fn creased(was: &Net, to: BodyDrawing) -> Result<BodyDrawing, SohError> {
    let (least, same) = (cos(SMOOTH_CREASE_DEG * PI / 180.0) - 1e-12, cos_same());
    let turned = |net: &Net, l: u32| match net.beside(l) {
        [a, b] => Some(dot(&faces_beside(net, *a, l), &faces_beside(net, *b, l))),
        _ => None,
    };
    let hard: HashSet<u32> = {
        let net = Net::of(&to)?;
        let all = Surfaces::of(&net);
        let folded = |l: &&BodyLine| {
            !l.hard && l.straight && was.line_by(l.id).is_some_and(|o| !o.hard) && turned(&net, l.id).is_some_and(|d| d < least) && turned(was, l.id).is_some_and(|d| d >= same) && light_alone(&all, l)
        };
        to.lines.iter().filter(folded).map(|l| l.id).collect()
    };
    let mut to = to;
    to.lines.iter_mut().filter(|l| hard.contains(&l.id)).for_each(|l| l.hard = true);
    Ok(to)
}

/// The way an area faces beside one of its lines, by the four points round that: one that bends elsewhere doesn't face there as it does as a whole.
fn faces_beside(net: &Net, area: u32, line: u32) -> Vec3 {
    let (Some(a), Some(l)) = (net.area(area), net.line_by(line)) else { return [0.0; 3] };
    let n = a.ring.len();
    let ring: Vec<Vec3> = a.ring.iter().map(|p| net.at(*p)).collect();
    let whole = unit(&newell(&ring.iter().map(|p| sub(p, &ring[0])).collect::<Vec<_>>()));
    if n <= 4 || fitted_plane(&ring).is_some_and(|p| p.off <= IN_PLANE) {
        return whole;
    }
    let Some(k) = (0..n).find(|k| [a.ring[*k], a.ring[(k + 1) % n]].iter().all(|p| l.ends.contains(p))) else { return whole };
    let near = unit(&newell(&[n - 1, 0, 1, 2].map(|i| sub(&ring[(k + i) % n], &ring[k]))));
    // At a corner that goes inward the four say nothing.
    if dot(&near, &whole) > 0.0 { near } else { whole }
}
