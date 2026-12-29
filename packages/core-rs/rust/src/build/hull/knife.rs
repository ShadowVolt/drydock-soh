// SPDX-License-Identifier: MIT
//! The knife: lines cut into the faces of a part, as seen from where the user looks (DETAIL.md, "Knife"). The shape doesn't
//! change, only what is a face. `draw.knife` shows the page the same way over the surface.
//!
//! All places come first (knife/walk.rs), then the lines over each face are one net (knife/net.rs), and only then a face is cut:
//! each piece from its outline by `cut_again`, as a face of its own. A face beside the end of a line gets the point too.
//!
//! A bevel cuts its lines in with the same parts, from places it knows (knife/ready.rs).

#[cfg(test)]
mod cases;
mod net;
pub(crate) mod ready;
mod walk;

use self::net::{chords, parting, pieces, share_places, with_hidden};
use self::walk::{key, On, Stopped, Surface, Unit, Way};
use crate::build::body::tools::{in_ship, OnNet, Tool};
use crate::build::hull::edits::{editable_part_state, remade_in_place_state, take_state_opt};
use crate::build::hull::faces::FaceKind;
use crate::build::hull::frames::point_text;
use crate::build::hull::kernel::{bary_corner, center, mesh_faces, new_group, HullMesh, MeshTri, NEW_FACE, NO_GROUP};
use crate::build::hull::quads::quad_pairs;
use crate::build::hull::recut::{cut_again, hidden_lines, split_sides, NewOutline, OldFace};
use crate::build::hull::regions::corners_of;
use crate::build::hull::select::point_arg;
use crate::build::hull::slice::given_back;
use crate::build::hull::thin::first_fault;
use crate::build::hull::welded_view::welded_view;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::given::plural;
use crate::mesh::Mesh;
use crate::model::args::{in_front, quoted};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::names::check_options;
use crate::planned::Makers;
use crate::vec3::{cross, dot, length, sub, Vec3};
use crate::wire::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.own("knifeCut", |a, _| {
        let id = a.id(0)?;
        let what = format!("can't cut with the knife in part {id}");
        let (state, raw) = take_state_opt(&a.value(1)?.unwrap_or(Value::Undef), &what)?;
        let op = KnifeCut { id, lines: knife_lines(&raw, &what)? };
        Ok(match state {
            None => Arc::new(op),
            Some(state) => Arc::new(KnifeCutAtState { inner: op, state }),
        })
    });
}

/// Where a line is seen from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KnifeView {
    /// From this point.
    Eye(Vec3),
    /// This way, everywhere: a flat view.
    Along(Vec3),
}

/// One line over the surface, all of it drawn from one view: the page begins another when the camera moved.
#[derive(Clone, Debug, PartialEq)]
pub struct KnifeLine {
    /// Two or more, each on the surface within SNAP_FT (or projected onto it when `project` is true). A closed line ends with its first point.
    pub points: Vec<Vec3>,
    pub from: KnifeView,
    /// When true, points are projected onto the surface along the view before walking.
    pub project: bool,
}

/// A knife's `cut` for `what`: { lines: [{ points, eye } or { points, along }, ...] }.
pub fn knife_lines(v: &Value, what: &str) -> Result<Vec<KnifeLine>, SohError> {
    check_options(Some(v), &["lines"], "the cut", what, &[], None)?;
    let lines = match if let Value::Obj(o) = v { o.get("lines") } else { None } {
        Some(Value::List(l)) if !l.is_empty() => l,
        v => return Err(SohError::new(format!("{what}: lines must be a list with at least one line in it, got {}", quoted(v)))),
    };
    lines.iter().enumerate().map(|(i, l)| knife_line(l, &format!("{what}: line {i}"))).collect()
}

fn knife_line(v: &Value, what: &str) -> Result<KnifeLine, SohError> {
    check_options(Some(v), &["points", "eye", "along", "project"], "the line", what, &[], None)?;
    let given = |name: &str| if let Value::Obj(o) = v { o.get(name).filter(|v| !matches!(v, Value::Null | Value::Undef)) } else { None };
    let points = match given("points") {
        Some(Value::List(l)) if l.len() > 1 => l.iter().enumerate().map(|(i, p)| point_arg(p, &format!("point {i}"), what)).collect::<Result<_, _>>()?,
        v => return Err(SohError::new(format!("{what}: points must be a list of two points or more, got {}", quoted(v)))),
    };
    let from = match (given("eye"), given("along")) {
        (Some(p), None) => KnifeView::Eye(point_arg(p, "eye", what)?),
        (None, Some(d)) => match point_arg(d, "along", what)? {
            [x, y, z] if x == 0.0 && y == 0.0 && z == 0.0 => return Err(SohError::new(format!("{what}: along must be a direction, and [0, 0, 0] is none"))),
            d => KnifeView::Along(d),
        },
        _ => return Err(SohError::new(format!("{what}: give either eye, the point it is seen from, or along, the way a flat view looks"))),
    };
    let project = match given("project") {
        None => false,
        Some(Value::Bool(b)) => *b,
        v => return Err(SohError::new(format!("{what}: project must be true or false, got {}", quoted(v)))),
    };
    Ok(KnifeLine { points, from, project })
}

/// What a place of a line is on, by the welded points of the part as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnifeOn {
    Point(u32),
    /// The lower point first.
    Edge([u32; 2]),
    /// Inside the face of this number.
    Face(u32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KnifePlace {
    /// Worked out once from its edge, so both faces there have it to the bit.
    pub at: Vec3,
    pub on: KnifeOn,
}

/// One line walked over the surface.
#[derive(Clone, Debug, Default)]
pub struct KnifeWay {
    /// Every point given, every edge crossed (those inside a bent four-sided face too) and every place where two lines cross, in order.
    pub places: Vec<KnifePlace>,
    /// From each place to the next: whether an edge is there after the cut. False for a loose end inside a face, which is left
    /// off, and for a line that goes from a face's outline to a hole in it alone, as both its sides are one piece.
    pub cuts: Vec<bool>,
}

/// Where a line can't go on: hidden from its view, off the part's edge, or over an edge of three faces.
#[derive(Clone, Debug)]
pub struct KnifeStop {
    pub line: usize,
    /// The point of the line it had passed last.
    pub after: usize,
    pub at: Vec3,
    /// In words for the user, without the edit's name or the place.
    pub why: String,
}

/// The lines walked, up to the first stop.
#[derive(Clone, Default)]
pub struct KnifeWays {
    pub ways: Vec<KnifeWay>,
    pub stop: Option<KnifeStop>,
}

/// The lines walked and sharing their places, and for each unit the lines that part it.
struct Walked {
    ways: Vec<Way>,
    stop: Option<Stopped>,
    parting: BTreeMap<u32, Vec<[u32; 2]>>,
}

fn walked(s: &mut Surface<'_>, lines: &[KnifeLine], what: &str) -> Result<Walked, SohError> {
    let (mut ways, stop) = s.walk(lines, what)?;
    share_places(s, &mut ways, what)?;
    let mut out = BTreeMap::new();
    for (id, l) in chords(&ways) {
        let Some(u) = s.unit(id) else { continue };
        let l = parting(s, &u, &l);
        if !l.is_empty() {
            out.insert(id, l);
        }
    }
    Ok(Walked { ways, stop, parting: out })
}

impl Walked {
    /// For each step of a way, whether an edge is there after the cut.
    fn cuts(&self, w: &Way) -> Vec<bool> {
        let parts = |(k, u): (usize, &Option<u32>)| u.is_none_or(|u| self.parting.get(&u).is_some_and(|l| l.binary_search(&key([w.nodes[k], w.nodes[k + 1]])).is_ok()));
        w.over.iter().enumerate().map(parts).collect()
    }
}

/// Every line walked over the surface of `faces`: all places first, before any face is cut. An error is for a point that isn't
/// on the part; a line that can't go on is a `stop`, which the edit refuses and the page shows.
pub fn knife_ways(faces: &Arc<Mesh>, lines: &[KnifeLine], what: &str) -> Result<KnifeWays, SohError> {
    let lines = walk::project_lines(faces, lines, what)?;
    let mut s = Surface::new(welded_view(faces));
    let w = walked(&mut s, &lines, what)?;
    let on = |n: u32| match s.on(n) {
        On::Point(p) => KnifeOn::Point(p),
        On::Edge(e) => KnifeOn::Edge(e),
        On::Unit(u) => KnifeOn::Face(s.unit(u).map_or(u, |u| s.faces.all[u.face as usize].number)),
    };
    let ways = w.ways.iter().map(|x| KnifeWay { places: x.nodes.iter().map(|n| KnifePlace { at: *s.place(*n), on: on(*n) }).collect(), cuts: w.cuts(x) }).collect();
    Ok(KnifeWays { ways, stop: w.stop.map(|x| KnifeStop { line: x.line, after: x.after, at: x.at, why: x.why.to_owned() }) })
}

/// A place that a line comes to.
pub struct WalkedPlace {
    pub at: Vec3,
    /// The stored faces it is on, those of a flat face all of them.
    pub faces: Vec<u32>,
    /// One of the points given.
    pub clicked: bool,
    /// The part's surface ends there.
    pub on_rim: bool,
}

/// The lines walked, for a body, which has no faces to cut and goes on from here by itself (build/body/tools_cut.rs).
pub struct KnifeWalk {
    pub places: Vec<WalkedPlace>,
    /// Each line by its places, and for each step a stored face it goes over: None for one along an edge there is.
    pub ways: Vec<(Vec<usize>, Vec<Option<u32>>)>,
}

/// `knife_ways` for a body: refused where a line can't go on, as the cut is.
pub fn knife_walk(faces: &Arc<Mesh>, lines: &[KnifeLine], what: &str) -> Result<KnifeWalk, SohError> {
    let lines = walk::project_lines(faces, lines, what)?;
    let mut s = Surface::new(welded_view(faces));
    let (mut ways, stop) = s.walk(&lines, what)?;
    if let Some(x) = stop {
        return Err(SohError::new(format!("{what}: {}, at {}", x.why, point_text(&x.at))));
    }
    share_places(&mut s, &mut ways, what)?;
    let mut numbers: BTreeMap<u32, usize> = BTreeMap::new();
    let mut places = vec![];
    for n in ways.iter().flat_map(|w| &w.nodes) {
        numbers.entry(*n).or_insert_with(|| {
            places.push(WalkedPlace { at: *s.place(*n), faces: s.stored_at(*n), clicked: s.clicked.contains(n), on_rim: s.at_open_edge(*n) });
            places.len() - 1
        });
    }
    let over = |u: &Option<u32>| u.and_then(|u| s.unit(u)).and_then(|u| u.tris.first().map(|i| s.v.m.tris[*i as usize].face));
    let ways = ways.iter().map(|w| (w.nodes.iter().map(|n| numbers[n]).collect(), w.over.iter().map(over).collect())).collect();
    Ok(KnifeWalk { places, ways })
}

#[derive(Clone)]
pub struct KnifeFaces {
    pub faces: Arc<Mesh>,
    /// Faces parted, and how many they are now.
    pub parted: u32,
    pub pieces: u32,
    /// Loose ends left off.
    pub left_off: u32,
}

/// `faces` cut along the lines. Refused, with `what` first and the place: a stop of `knife_ways`, and lines that part nothing.
pub fn knife_faces(faces: &Arc<Mesh>, lines: &[KnifeLine], what: &str) -> Result<KnifeFaces, SohError> {
    let lines = walk::project_lines(faces, lines, what)?;
    let v = welded_view(faces);
    let mut s = Surface::new(v);
    let w = walked(&mut s, &lines, what)?;
    if let Some(x) = &w.stop {
        return Err(SohError::new(format!("{what}: {}, at {}", x.why, point_text(&x.at))));
    }
    // The faces parted, by their places: those a line goes over, and bent ones it goes through along the line they are cut by.
    let mut parted: BTreeSet<u32> = w.parting.keys().filter_map(|u| s.unit(*u)).map(|u| u.face).collect();
    for x in &w.ways {
        for k in (0..x.over.len()).filter(|k| x.over[*k].is_none()) {
            let inner = s.shared_edge(x.nodes[k], x.nodes[k + 1]).map(|e| s.users(e).iter().map(|i| s.faces.of_tri[*i as usize]).collect::<Vec<_>>());
            if let Some([f, g]) = inner.as_deref() {
                if f == g && s.faces.all[*f as usize].kind == FaceKind::Bent {
                    parted.insert(*f);
                }
            }
        }
    }
    if parted.is_empty() {
        let at = w.ways.first().map(|x| point_text(s.place(x.nodes[0]))).unwrap_or_default();
        return Err(SohError::new(format!("{what}: the lines part no face, at {at}; run them from edge to edge, or close them")));
    }

    let mut c = Cutting::new(&s, what);
    // Every face has its points before the first is cut.
    for n in w.parting.values().flatten().flatten() {
        if let On::Edge(e) = s.on(*n) {
            c.put_on(e, [*n]);
        }
    }
    for (id, lines) in &w.parting {
        let Some(u) = s.unit(*id) else { continue };
        c.pieces += c.cut(&u, lines.clone())?;
    }
    // A flat face beside that only gets a point on a side is cut again whole; where that can't be, its triangles are split.
    let beside: BTreeSet<u32> = c.sides.keys().flat_map(|(a, b)| s.units_at_edge([*a, *b])).filter(|u| (*u as usize) < s.faces.all.len() && !w.parting.contains_key(u)).collect();
    for id in beside {
        if let Some(u) = s.unit(id) {
            c.cut(&u, vec![]).ok();
        }
    }
    let Cutting { made, gone, sides, mut pieces, .. } = c;

    // The triangles that stay, then the pieces.
    let mut m = HullMesh { pos: made.pos, tris: Vec::with_capacity(v.m.tris.len() + made.tris.len()) };
    let mut now: Vec<Option<u32>> = Vec::with_capacity(v.m.tris.len());
    for (t, gone) in v.m.tris.iter().zip(&gone) {
        now.push((!gone).then_some(m.tris.len() as u32));
        if !gone {
            m.tris.push(t.clone());
        }
    }
    for t in &mut m.tris {
        t.quad_of = t.quad_of.and_then(|q| now[q as usize]);
    }
    // What is left of a bent face that was parted is its triangles, each a face.
    for i in parted.iter().flat_map(|f| &s.faces.all[*f as usize].tris).filter_map(|i| now[*i as usize]) {
        let t = &mut m.tris[i as usize];
        (t.face, t.group, t.quad_of) = (NEW_FACE, new_group(), None);
        pieces += 1;
    }
    let base = m.tris.len() as u32;
    m.tris.extend(made.tris.into_iter().map(|t| MeshTri { quad_of: t.quad_of.map(|q| base + q), ..t }));
    let points: Vec<([u32; 2], u32)> = sides.iter().flat_map(|((a, b), l)| l.iter().map(|g| ([*a, *b], *g))).collect();
    split_sides(&mut m, &points);
    stand_alone(&mut m);

    let out = mesh_faces(&m, Some(faces), Some(what))?;
    let old = given_back(&m, faces, &out);
    if let Some(bad) = first_fault(&out, &|_, f| !old.get(f as usize).copied().unwrap_or(false)) {
        let at = center(&out.shape.pos.view().tri(bad).map(|p| *p));
        return Err(SohError::new(format!("{what}: it would leave a sliver, a triangle too thin to keep, at {}; move the line further from the edges and lines beside it, or onto them", point_text(&at))));
    }
    // A run of steps left off is one end.
    let left_off = w.ways.iter().map(|x| w.cuts(x)).map(|c| (0..c.len()).filter(|k| !c[*k] && (*k == 0 || c[k - 1])).count() as u32).sum();
    Ok(KnifeFaces { faces: out, parted: parted.len() as u32, pieces, left_off })
}

/// The faces being cut.
struct Cutting<'a> {
    s: &'a Surface<'a>,
    what: &'a str,
    /// All points, those of the part and the places of the lines first; and the new triangles.
    made: HullMesh,
    /// Which triangles of the part a piece stands for now.
    gone: Vec<bool>,
    /// The points put on each side, the lower end first and in order from it. A stretch between two of them may have its own.
    sides: BTreeMap<(u32, u32), Vec<u32>>,
    pieces: u32,
}

impl<'a> Cutting<'a> {
    fn new(s: &'a Surface<'a>, what: &'a str) -> Cutting<'a> {
        Cutting { s, what, made: HullMesh { pos: s.pos.clone(), tris: vec![] }, gone: vec![false; s.v.m.tris.len()], sides: BTreeMap::new(), pieces: 0 }
    }

    /// Puts points on the side they lie on.
    fn put_on(&mut self, side: [u32; 2], points: impl IntoIterator<Item = u32>) {
        let [a, b] = key(side);
        let pos = &self.made.pos;
        let (from, way) = (pos[a as usize], sub(&pos[b as usize], &pos[a as usize]));
        let far = |g: &u32| dot(&sub(&pos[*g as usize], &from), &way);
        let l = self.sides.entry((a, b)).or_default();
        l.extend(points);
        l.sort_by(|x, y| far(x).total_cmp(&far(y)).then(x.cmp(y)));
        l.dedup();
    }

    /// The way from `a` to `b` with every point put on it, without `b`.
    fn filled(&self, a: u32, b: u32, out: &mut Vec<u32>) {
        let Some(l) = self.sides.get(&(a.min(b), a.max(b))) else { return out.push(a) };
        let mut from = a;
        let mut to = |g: u32| {
            self.filled(from, g, out);
            from = g;
        };
        if a < b { l.iter().for_each(|g| to(*g)) } else { l.iter().rev().for_each(|g| to(*g)) }
        to(b);
    }

    fn ring(&self, l: &[u32]) -> Vec<u32> {
        let mut out = Vec::with_capacity(l.len() + 2);
        walk::sides_of(l).for_each(|[a, b]| self.filled(a, b, &mut out));
        out
    }

    /// Cuts a unit along lines that part it, or again whole without any, and gives the number of its pieces. An error leaves all as
    /// it was, but for points on sides that are still wanted there.
    fn cut(&mut self, u: &Unit, lines: Vec<[u32; 2]>) -> Result<u32, SohError> {
        let m = &self.s.v.m;
        let hidden = if u.tris.len() > 1 { hidden_lines(m, &u.tris) } else { vec![] };
        let (lines, hidden) = with_hidden(u, lines, &hidden, &mut self.made.pos);
        let rings: Vec<Vec<u32>> = u.rings.iter().map(|l| self.ring(l)).collect();
        let parts = if lines.is_empty() {
            vec![rings]
        } else {
            let flat = |g: u32| u.flat(&self.made.pos[g as usize]);
            pieces(&rings, &lines, &flat).ok_or_else(|| SohError::new(format!("{}: the outline of the face at {} crosses or touches itself, so the lines can't part it", self.what, point_text(self.s.place(u.rings[0][0])))))?
        };
        self.cut_parts(u, &parts, &hidden)?;
        Ok(parts.len() as u32)
    }

    /// Cuts these parts of a unit, each its loops, and leaves the unit itself out. An error leaves all as it was, as `cut` does.
    fn cut_parts(&mut self, u: &Unit, parts: &[Vec<Vec<u32>>], hidden: &[[u32; 2]]) -> Result<(), SohError> {
        let m = &self.s.v.m;
        let (points, tris) = (self.made.pos.len(), self.made.tris.len());
        let mut border = vec![];
        for part in parts {
            // A hidden line that ended on a side of the piece before put a point there: this one has it from the start.
            let loops: Vec<Vec<u32>> = part.iter().map(|l| self.ring(l)).collect();
            let given = self.made.pos.len();
            let cut = match cut_again(&OldFace { m, tris: &u.tris }, &NewOutline { loops: &loops, lines: hidden, pos: &self.made.pos }, self.what) {
                Ok(cut) => cut,
                Err(e) => {
                    self.made.pos.truncate(points);
                    self.made.tris.truncate(tris);
                    border.iter().for_each(|(side, _): &([u32; 2], u32)| {
                        let [a, b] = key(*side);
                        self.sides.remove(&(a, b));
                    });
                    return Err(e);
                }
            };
            for (side, g) in cut.put_in(&mut self.made, given) {
                self.put_on(side, [g]);
                border.push((side, g));
            }
        }
        u.tris.iter().for_each(|i| self.gone[*i as usize] = true);
        Ok(())
    }
}

/// Gives each new face of one triangle a point in its middle where it would be one four-sided face with a loose triangle beside it,
/// as two such triangles are (faces.rs). A square cut from corner to corner is two faces only so: a stored face has no way to
/// say that it stands alone.
fn stand_alone(m: &mut HullMesh) {
    let mut size: HashMap<u32, u32> = HashMap::new();
    m.tris.iter().filter(|t| t.group != NO_GROUP).for_each(|t| *size.entry(t.group).or_insert(0) += 1);
    // The mesh's own numbers are of faces of several triangles, so a number that one triangle has is a tool's.
    let mut lone: Vec<u32> = (0..m.tris.len() as u32).filter(|i| size.get(&m.tris[*i as usize].group) == Some(&1)).collect();
    lone.iter().for_each(|i| m.tris[*i as usize].group = NO_GROUP);
    let area = |m: &HullMesh, i: u32| {
        let [a, b, c] = m.tris[i as usize].v.map(|g| m.pos[g as usize]);
        length(&cross(&sub(&b, &a), &sub(&c, &a)))
    };
    // Of two, the larger one, which bears it better.
    lone.sort_by(|a, b| area(m, *b).total_cmp(&area(m, *a)).then(a.cmp(b)));
    while !lone.is_empty() {
        let pairs = quad_pairs(m);
        let mut done: HashSet<u32> = HashSet::new();
        for i in &lone {
            if pairs.get(i).is_some_and(|o| !done.contains(o)) {
                done.insert(*i);
            }
        }
        if done.is_empty() {
            return;
        }
        for i in lone.iter().filter(|i| done.contains(i)) {
            let t = m.tris[*i as usize].clone();
            let middle = bary_corner(&corners_of(m, *i), &[1.0 / 3.0; 3]);
            let g = m.pos.len() as u32;
            m.pos.push(middle.pos);
            let group = new_group();
            let part = |k: usize| {
                let l = (k + 1) % 3;
                MeshTri { v: [t.v[k], t.v[l], g], c: [t.c[k].clone(), t.c[l].clone(), middle.clone()], face: NEW_FACE, group, quad_of: None, ..t.clone() }
            };
            m.tris[*i as usize] = part(0);
            m.tris.extend([part(1), part(2)]);
        }
        lone.retain(|i| !done.contains(i));
    }
}

/// Cuts lines into the faces of a Hull or Mesh part.
#[derive(Clone)]
pub struct KnifeCut {
    pub id: PartId,
    pub lines: Vec<KnifeLine>,
}

struct KnifeCutAtState {
    inner: KnifeCut,
    state: StateId,
}

impl KnifeCut {
    fn run_state<'a>(&'a self, before: &'a State, cx: &mut Cx, state: Option<StateId>) -> Result<Made<'a>, SohError> {
        let id = self.id;
        let what = format!("can't cut with the knife in part {id}");
        // A body that keeps its lines (C).
        if let Some(made) = in_ship(self, self.id, before, cx, &what)? {
            return Ok(made);
        }
        let (faces, st) = editable_part_state(before.design(), id, state, &what)?;
        let r = knife_faces(faces, &self.lines, &what)?;
        let mut notes = vec![format!("cut {} of part {id} into {}", plural(f64::from(r.parted), "face", "faces"), r.pieces)];
        if r.left_off > 0 {
            notes.push(format!("{} ended inside a face and parted nothing, so {} left off", plural(f64::from(r.left_off), "line", "lines"), if r.left_off == 1 { "it was" } else { "they were" }));
        }
        remade_in_place_state(before, id, st, &r.faces, notes).map_err(|e| in_front(&what, e))
    }
}

impl Op for KnifeCutAtState {
    fn label(&self) -> String {
        self.inner.label()
    }

    fn on_net(&self) -> OnNet<'_> {
        self.inner.on_net()
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        self.inner.run_state(before, cx, Some(self.state))
    }
}

impl Op for KnifeCut {
    fn label(&self) -> String {
        format!("Knife cut in part {}", self.id)
    }

    fn on_net(&self) -> OnNet<'_> {
        OnNet::Tool(Tool::Knife { lines: &self.lines })
    }

    fn run<'a>(&'a self, before: &'a State, cx: &mut Cx) -> Result<Made<'a>, SohError> {
        self.run_state(before, cx, None)
    }
}

#[cfg(test)]
mod project_tests {
    use super::*;
    use crate::build::hull::kernel::{check_closed_solid, signed_volume};
    use crate::build::hull::loft::{section_loft, LoftCommon, LoftForm, LoftSection, SectionLoftSpec};
    use crate::build::hull::profiles::{ProfileSpec, ProfileSpecEllipse};
    use crate::build::hull::proof::outlines::same_outlines;
    use crate::companion::Axis;

    fn curved_saucer() -> Arc<Mesh> {
        // Axis::Y maps profile (u, v) to (+Z, +X), so width spans Z and height spans X.
        let ellipse = |z_span: f64, x_span: f64| ProfileSpec::Ellipse { ellipse: ProfileSpecEllipse { width: z_span, height: x_span, segments: Some(24.0) } };
        section_loft(&SectionLoftSpec {
            common: LoftCommon::default(),
            form: LoftForm::Axis {
                axis: Axis::Y,
                sections: vec![
                    LoftSection { profile: ellipse(2.0, 8.0), at: -8.0 },
                    LoftSection { profile: ellipse(4.0, 14.0), at: 0.0 },
                    LoftSection { profile: ellipse(2.0, 8.0), at: 8.0 },
                ],
            },
        })
        .unwrap()
    }

    #[test]
    fn projected_l_shaped_outline_cuts_curved_loft() {
        let m = curved_saucer();
        // Off-surface L-shaped closed outline floating far above the curved dorsal surface (z = 20).
        let outline = vec![
            [-2.0, -2.5, 20.0],
            [2.0, -2.5, 20.0],
            [2.0, 0.0, 20.0],
            [0.0, 0.0, 20.0],
            [0.0, 2.5, 20.0],
            [-2.0, 2.5, 20.0],
            [-2.0, -2.5, 20.0],
        ];
        let line = KnifeLine { points: outline, from: KnifeView::Along([0.0, 0.0, -1.0]), project: true };
        let r = knife_faces(&m, &[line], "test").unwrap();
        assert!(r.parted > 0 && r.pieces > r.parted);
        check_closed_solid("test", &r.faces, "the loft").unwrap();
        assert!((signed_volume(&r.faces) - signed_volume(&m)).abs() < 1e-5);
        assert_eq!(same_outlines(&m, &r.faces), Ok(()));
    }

    #[test]
    fn projected_eye_view_and_miss_refusal() {
        let m = curved_saucer();
        // Perspective projection from eye above the saucer onto the curved dorsal surface.
        let line = KnifeLine {
            points: vec![[-1.5, -1.5, 10.0], [1.5, -1.5, 10.0], [1.5, 1.5, 10.0], [-1.5, 1.5, 10.0], [-1.5, -1.5, 10.0]],
            from: KnifeView::Eye([0.0, 0.0, 30.0]),
            project: true,
        };
        let r = knife_faces(&m, &[line], "test").unwrap();
        assert!(r.parted > 0);
        check_closed_solid("test", &r.faces, "the loft").unwrap();

        // A point that misses the saucer entirely must be refused cleanly.
        let miss = KnifeLine {
            points: vec![[0.0, 0.0, 20.0], [50.0, 50.0, 20.0]],
            from: KnifeView::Along([0.0, 0.0, -1.0]),
            project: true,
        };
        let err = knife_faces(&m, &[miss], "test").err().expect("miss should refuse");
        assert!(err.message.contains("misses"), "unexpected error: {}", err.message);
    }
}
