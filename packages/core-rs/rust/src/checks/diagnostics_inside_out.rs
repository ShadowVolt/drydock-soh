// SPDX-License-Identifier: MIT
//! Closed pieces of Hull and Mesh parts that are turned inside out. The game draws a face from the side its corners go
//! clockwise on, and leaves out the other (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:3282-3284), so
//! one looks through the near side of such a piece at the inside of its far side.
//!
//! Many pieces face inward on purpose, so this speaks only where the piece can be nothing else:
//! - A piece is triangles joined over their edges, and it is closed when each edge has two of them, one each way. Of any
//!   other piece nothing is said: a sheet has no inside to tell by.
//! - It is inside out when its volume is below 0 and the outermost of it looks inward too, so a piece that goes through
//!   itself isn't taken for one.
//! - The inner side of a hollow faces inward. So nothing is said of a piece inside another of its part, of a Hull piece
//!   inside another Hull part, or of any piece inside one up to INNER_SIDE times its size.
//! - A room's lining faces inward as well, and the hull round it may be open. So nothing is said of a piece with hull round
//!   it that holds something or that a person could stand in.
//! Room parts are never looked at: they face inward by their nature.

use crate::build::shapes::turned_pieces;
use crate::checks::diagnostics_collision::{live_of, told};
use crate::checks::diagnostics_play::middle_of;
use crate::checks::diagnostics_shape::invisible;
use crate::checks::problem::{Problem, Severity};
use crate::format::design::Design;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{part_type_name, Part, PartBody, PartId};
use crate::geometry::normals::Welder;
use crate::geometry::obstruction::live_parts;
use crate::geometry::walls::{segment_tri_hit, SegmentTriRule};
use crate::interior::winding::Winding;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::{add_scaled, box_of, cross, dot, length, sub, Bounds, Vec3};
use std::sync::{Arc, OnceLock};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The problem's id.
pub const INSIDE_OUT: &str = "piece-inside-out";

/// A piece whose volume over its area is less than this is a sheet with two sides, in feet. A choice: a panel of 1/500 ft.
const FLAT_FT: f64 = 1e-3;
/// A piece facing inward in another up to this many times its volume is that one's inner side: a hollow's, or a pane's. A choice.
const INNER_SIDE: f64 = 2.0;
/// Of the six ways out from its ends, how many must meet no other part for a piece to be on the outside. A choice.
const WAYS_OUT: usize = 3;
/// A person fits in a piece this wide and high, in feet: it may be an empty room. A little under what a room needs.
const ROOM_FT: Vec3 = [3.0, 3.0, 6.0];
/// How far before a piece's end a way out begins, in feet, so that it doesn't meet the piece.
const CLEAR_FT: f64 = 0.01;
/// The most parts a problem's text names.
const MAX_NAMED: usize = 5;

/// A closed piece of a part.
pub(crate) struct Piece {
    /// Its triangles, by their number in the mesh.
    tris: Box<[u32]>,
    /// Above 0 when it faces outward.
    volume: f64,
    bounds: Bounds,
    /// Its outermost corners: the least and the most along x, then y, then z.
    ends: [Vec3; 6],
    /// It faces inward, shows, and lies in no other piece of the part.
    suspect: bool,
    round: OnceLock<Winding>,
}

impl Piece {
    /// Whether most of these places are inside it.
    fn holds(&self, mesh: &Mesh, at: &[Vec3]) -> bool {
        let most = |n: usize| n * 2 > at.len();
        if !most(at.iter().filter(|p| in_box(&self.bounds, p)).count()) {
            return false;
        }
        let round = self.round.get_or_init(|| {
            let pos = mesh.shape.pos.view();
            Winding::new(self.tris.iter().map(|t| pos.tri(*t).map(|p| *p)).collect())
        });
        most(at.iter().filter(|p| in_box(&self.bounds, p) && round.at(p).abs() > 0.5).count())
    }
}

fn in_box(b: &Bounds, p: &Vec3) -> bool {
    (0..3).all(|k| p[k] >= b.min[k] && p[k] <= b.max[k])
}

/// The first of the set a triangle is in, with the way there cut short.
fn root(of: &mut [u32], mut i: u32) -> u32 {
    while of[i as usize] != i {
        of[i as usize] = of[of[i as usize] as usize];
        i = of[i as usize];
    }
    i
}

/// Which end lies the furthest out along each way, of the ends in Piece's order: the axis, and its sign.
fn way(k: usize) -> (usize, f64) {
    (k / 2, if k.is_multiple_of(2) { -1.0 } else { 1.0 })
}

/// The mesh's closed pieces.
fn closed_pieces(mesh: &Mesh) -> Vec<Piece> {
    let pos = mesh.shape.pos.view();
    let n = mesh.corners_len() / 3;
    let mut welder = Welder::new();
    let ids: Vec<[u32; 3]> = (0..n as u32).map(|t| pos.tri(t).map(|p| welder.id(p))).collect();
    // A triangle with two corners in one place joins nothing: the two beside it meet there.
    let whole = |t: usize| ids[t][0] != ids[t][1] && ids[t][1] != ids[t][2] && ids[t][2] != ids[t][0];
    let mut set: Vec<u32> = (0..n as u32).collect();
    // The triangles of one stored face stay together, so a face is turned whole.
    for f in 0..mesh.faces() {
        let of = mesh.tris(f);
        for t in of.clone().skip(1) {
            let (a, b) = (root(&mut set, of.start), root(&mut set, t));
            set[b as usize] = a;
        }
    }
    // Each edge by its two places, the lower first, with its triangle and whether that goes from the lower one.
    let mut edges: Vec<(u64, u32, bool)> = Vec::with_capacity(3 * n);
    for (t, v) in ids.iter().enumerate().filter(|x| whole(x.0)) {
        for k in 0..3 {
            let (a, b) = (v[k], v[(k + 1) % 3]);
            edges.push((u64::from(a.min(b)) << 32 | u64::from(a.max(b)), t as u32, a < b));
        }
    }
    edges.sort_unstable();
    let mut open: Vec<u32> = vec![];
    for users in edges.chunk_by(|a, b| a.0 == b.0) {
        for u in &users[1..] {
            let (a, b) = (root(&mut set, users[0].1), root(&mut set, u.1));
            set[b as usize] = a;
        }
        if !matches!(users, [a, b] if a.2 != b.2) {
            open.push(users[0].1);
        }
    }
    let mut is_open = vec![false; n];
    for t in open {
        is_open[root(&mut set, t) as usize] = true;
    }
    let mut of: Vec<Vec<u32>> = vec![vec![]; n];
    for t in 0..n as u32 {
        let r = root(&mut set, t) as usize;
        if !is_open[r] {
            of[r].push(t);
        }
    }
    of.into_iter().filter(|tris| tris.len() > 3).filter_map(|tris| piece_of(mesh, tris)).collect()
}

/// A closed piece's figures; None for one with no inside to speak of.
fn piece_of(mesh: &Mesh, tris: Vec<u32>) -> Option<Piece> {
    let pos = mesh.shape.pos.view();
    let corners = || tris.iter().flat_map(|t| pos.tri(*t));
    let bounds = box_of(corners())?;
    let o = *corners().next()?;
    let (mut volume, mut area) = (0.0, 0.0);
    for t in &tris {
        let [a, b, c] = pos.tri(*t).map(|p| sub(p, &o));
        // Clockwise seen from outside, as the game winds its faces.
        volume -= dot(&a, &cross(&b, &c)) / 6.0;
        area += length(&cross(&sub(&b, &a), &sub(&c, &a))) / 2.0;
    }
    // Written so that a NaN goes too.
    if !(volume.abs() > FLAT_FT * area) {
        return None;
    }
    let ends = std::array::from_fn(|k| {
        let (axis, sign) = way(k);
        corners().fold(o, |e, p| if p[axis] * sign > e[axis] * sign { *p } else { e })
    });
    Some(Piece { tris: tris.into(), volume, bounds, ends, suspect: false, round: OnceLock::new() })
}

/// Whether the outermost of a piece looks inward: at each of its ends, the triangle that lies the flattest there. No end may
/// look outward.
fn looks_inward(mesh: &Mesh, piece: &Piece) -> bool {
    let pos = mesh.shape.pos.view();
    let mut inward = 0;
    for (k, end) in piece.ends.iter().enumerate() {
        let (axis, sign) = way(k);
        let mut flattest = 0.0_f64;
        for t in piece.tris.iter().map(|t| pos.tri(*t)).filter(|t| t.contains(&end)) {
            let out = cross(&sub(t[2], t[0]), &sub(t[1], t[0]));
            let along = out[axis] * sign / length(&out);
            if along.abs() > flattest.abs() {
                flattest = along;
            }
        }
        if flattest > 0.0 {
            return false;
        }
        inward += usize::from(flattest < 0.0);
    }
    inward >= 3
}

/// The closed pieces of a part, kept on it: an edit looks again only at the parts it made.
fn pieces(p: &Part) -> &[Piece] {
    let PartBody::List { mesh, .. } = &p.body else { return &[] };
    p.memo.get_or_init(Box::default).pieces.get_or_init(|| {
        let mut all = closed_pieces(mesh);
        for i in 0..all.len() {
            let x = &all[i];
            let suspect = x.volume < 0.0
                && looks_inward(mesh, x)
                && x.tris.iter().any(|t| !hidden(mesh, *t))
                && !all.iter().enumerate().any(|(j, o)| j != i && o.volume.abs() > x.volume.abs() && o.holds(mesh, &x.ends));
            all[i].suspect = suspect;
        }
        all.into()
    })
}

/// The stored face a triangle is of.
fn face_of(mesh: &Mesh, tri: u32) -> u32 {
    let (mut lo, mut hi) = (0, mesh.faces());
    while hi - lo > 1 {
        let m = lo + (hi - lo) / 2;
        if mesh.tris(m).start <= tri { lo = m } else { hi = m }
    }
    lo
}

fn hidden(mesh: &Mesh, tri: u32) -> bool {
    invisible(mesh.attr(face_of(mesh, tri)))
}

fn mesh_of(p: &Part) -> Option<&Arc<Mesh>> {
    match &p.body {
        PartBody::List { mesh, .. } => Some(mesh),
        _ => None,
    }
}

/// How many of the ways straight out from a piece's ends meet no Hull or Mesh part.
fn ways_out(parts: &[(&Arc<Part>, Option<Bounds>)], piece: &Piece) -> usize {
    let free = |k: usize| {
        let (axis, sign) = way(k);
        let mut out = [0.0; 3];
        out[axis] = sign;
        let from = add_scaled(&piece.ends[k], &out, CLEAR_FT);
        !parts.iter().any(|(p, b)| {
            let (Some(mesh), Some(b)) = (mesh_of(p), b) else { return false };
            let far = if sign > 0.0 { b.max[axis] } else { b.min[axis] };
            if (0..3).any(|j| j != axis && (from[j] < b.min[j] || from[j] > b.max[j])) || (far - from[axis]) * sign < 0.0 {
                return false;
            }
            let mut to = from;
            to[axis] = far + sign;
            let meets = mesh.shape.pos.view().tris().any(|[a, b, c]| segment_tri_hit(&from, &to, &[*a, *b, *c], Some(SegmentTriRule::Closed)).is_some());
            meets
        })
    };
    (0..6).filter(|k| free(*k)).count()
}

/// Whether a piece has a whole part in it.
fn in_piece(x: &Piece, mesh: &Mesh, o: &Part) -> bool {
    let within = |b: Bounds| in_box(&x.bounds, &b.min) && in_box(&x.bounds, &b.max);
    box_of(o.meshes().flat_map(|m| m.shape.pos.view().iter())).is_some_and(within) && middle_of(o).is_some_and(|at| x.holds(mesh, &[at]))
}

/// The part's pieces that are inside out, at least one.
struct Bad<'a> {
    part: &'a Arc<Part>,
    pieces: Vec<&'a Piece>,
}

fn found(d: &Arc<Design>) -> Vec<Bad<'_>> {
    let parts = live_of(d, &[HULL, MESH]);
    if !parts.iter().any(|p| pieces(p).iter().any(|x| x.suspect)) {
        return vec![];
    }
    let boxed: Vec<(&Arc<Part>, Option<Bounds>)> = parts.iter().map(|p| (*p, mesh_of(p).and_then(|m| box_of(m.shape.pos.view().iter())))).collect();
    let fine = |p: &Arc<Part>, x: &Piece| {
        let is_inner = parts.iter().filter(|o| o.id != p.id).any(|o| {
            let Some(mesh) = mesh_of(o) else { return false };
            let both_hull = p.ty == HULL && o.ty == HULL;
            pieces(o).iter().any(|y| y.volume > -x.volume && (both_hull || y.volume <= -x.volume * INNER_SIDE) && y.holds(mesh, &x.ends))
        });
        if is_inner {
            return true;
        }
        if ways_out(&boxed, x) >= WAYS_OUT {
            return false;
        }
        let room = (0..3).all(|k| x.bounds.max[k] - x.bounds.min[k] >= ROOM_FT[k]);
        room || mesh_of(p).is_some_and(|mesh| live_parts(d).iter().any(|o| o.id != p.id && in_piece(x, mesh, o)))
    };
    let bad = parts.iter().map(|p| Bad { part: p, pieces: pieces(p).iter().filter(|x| x.suspect && !fine(p, x)).collect() });
    bad.filter(|b| !b.pieces.is_empty()).collect()
}

/// "Hull 12", or `Hull 12 ("Saucer")`.
fn name(p: &Part) -> String {
    let name = format!("{} {}", part_type_name(p.ty), p.id);
    match p.header.group.as_ref().filter(|g| !g.is_empty()) {
        Some(g) => format!("{name} (\"{}\")", String::from_utf16_lossy(g)),
        None => name,
    }
}

/// Pieces turned inside out: at most one problem for the Hull parts, a warning, and one for the Mesh parts, a note.
pub fn inside_out(d: &Arc<Design>) -> Vec<Problem> {
    let all = found(d);
    let of = |ty: u8, severity: Severity| {
        let bad: Vec<&Bad<'_>> = all.iter().filter(|b| b.part.ty == ty).collect();
        let ids: Vec<PartId> = bad.iter().map(|b| b.part.id).collect();
        let n: usize = bad.iter().map(|b| b.pieces.len()).sum();
        let kind = part_type_name(ty);
        let more = if bad.len() > MAX_NAMED { format!(" and {} more", bad.len() - MAX_NAMED) } else { String::new() };
        let names = bad.iter().take(MAX_NAMED).map(|b| name(b.part)).collect::<Vec<_>>().join(", ");
        (n > 0).then(|| {
            told(
                INSIDE_OUT,
                severity,
                if n == 1 { format!("A {kind} piece is inside out.") } else { format!("{n} {kind} pieces are inside out.") },
                format!(
                    "In {names}{more}. The faces of {} look inward. The game draws a face only from the side it looks to, \
                     so from outside the near side is missing and the inside of the far side shows.",
                    if n == 1 { "this closed piece" } else { "these closed pieces" }
                ),
                "Turn the faces to look outward, which the repair does. If the piece is meant to be seen only from inside, leave it.",
                &ids,
                bad.iter().flat_map(|b| &b.pieces).take(24).map(|x| x.ends[5]).collect(),
            )
        })
    };
    [of(HULL, Severity::Warning), of(MESH, Severity::Note)].into_iter().flatten().collect()
}

/// The faces of these parts with every piece that is inside out turned to look outward. The inner side of a hollow, which
/// then looks the wrong way too, goes along.
pub fn turned_outward(d: &Arc<Design>, ids: &[PartId]) -> Vec<(PartId, Arc<Mesh>)> {
    let one = |b: Bad<'_>| {
        let mesh = mesh_of(b.part)?;
        let mut turn = vec![false; mesh.faces() as usize];
        let along = pieces(b.part).iter().filter(|y| y.volume > 0.0 && b.pieces.iter().any(|x| -x.volume > y.volume && -x.volume <= y.volume * INNER_SIDE && x.holds(mesh, &y.ends)));
        for t in along.chain(b.pieces.iter().copied()).flat_map(|x| &x.tris) {
            turn[face_of(mesh, *t) as usize] = true;
        }
        Some((b.part.id, turned_pieces(mesh, &turn)))
    };
    found(d).into_iter().filter(|b| ids.contains(&b.part.id)).filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::repairs::Repair;
    use crate::build::shapes::reverse_facing;
    use crate::format::build::box_faces;
    use crate::mesh::MeshBuilder;
    use crate::model::testing::{design, plain};

    /// A cube's faces round the middle, this far each way, looking in when asked.
    fn cube(half: f64, inward: bool) -> Arc<Mesh> {
        let m = box_faces(&[-half; 3], &[half; 3]);
        if inward { reverse_facing(&m) } else { m }
    }

    fn joined(ms: &[Arc<Mesh>]) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(0, 0);
        for m in ms {
            b.copy_faces(m, 0..m.faces());
        }
        b.finish(None)
    }

    /// What is said of a design of these parts, by severity.
    fn said(parts: &[(u8, Arc<Mesh>)]) -> Vec<&'static str> {
        inside_out(&ship(parts)).iter().map(|p| p.severity.name()).collect()
    }

    fn ship(parts: &[(u8, Arc<Mesh>)]) -> Arc<Design> {
        let part = |(i, (ty, mesh)): (usize, &(u8, Arc<Mesh>))| Arc::new(plain(i as u16 + 1, *ty, 0, PartBody::List { mesh: mesh.clone(), suffix: [].into() }));
        design(parts.iter().enumerate().map(part).collect())
    }

    #[test]
    fn a_piece_turned_inside_out_is_told_and_one_that_faces_inward_on_purpose_is_not() {
        assert_eq!(said(&[(HULL, cube(5.0, true))]), ["warning"]);
        assert_eq!(said(&[(MESH, cube(5.0, true))]), ["note"]);
        // A whole hull turned inward, with something in it.
        assert_eq!(said(&[(HULL, cube(20.0, true)), (MESH, cube(1.0, false))]), ["warning"]);
        // A small thing in a hull.
        assert_eq!(said(&[(HULL, cube(20.0, false)), (MESH, cube(1.0, true))]), ["note"]);
        let open = |m: Arc<Mesh>| {
            let mut b = MeshBuilder::new(0, 0);
            b.copy_faces(&m, 1..m.faces());
            b.finish(None)
        };
        for quiet in [
            vec![(HULL, cube(5.0, false))],
            vec![(HULL, open(cube(5.0, true)))],
            // A hollow, in one part and in two; a room's lining in a hull that is open.
            vec![(HULL, joined(&[cube(5.0, false), cube(4.0, true)]))],
            vec![(HULL, cube(20.0, false)), (HULL, cube(4.0, true))],
            vec![(MESH, cube(5.0, false)), (MESH, cube(4.9, true))],
            vec![(HULL, open(cube(20.0, false))), (MESH, cube(4.0, true)), (MESH, cube(1.0, false))],
        ] {
            assert!(said(&quiet).is_empty());
        }
    }

    #[test]
    fn the_repair_turns_the_piece_and_leaves_the_others() {
        let apart = |by: f64| crate::model::transform::transform_faces(&cube(2.0, false), &crate::model::mat4::translation(&[by, 0.0, 0.0])).unwrap();
        let d = ship(&[(HULL, joined(&[cube(5.0, true), apart(20.0)]))]);
        let mended = Repair::of("turn-piece-outward", inside_out(&d).remove(0)).unwrap().apply(&d).unwrap().0;
        assert!(inside_out(&mended).is_empty());
        let PartBody::List { mesh, .. } = &mended.parts.iter().next().unwrap().body else { panic!() };
        assert!(pieces(mended.parts.iter().next().unwrap()).iter().all(|x| x.volume > 0.0));
        assert!((0..mesh.faces()).all(|f| mesh.tris(f).all(|t| {
            let n = crate::geometry::rasterise::tri_normal(&mesh.shape.pos.view().tri(t).map(|p| *p));
            mesh.nrm.view().tri(t).iter().all(|c| dot(c, &n) > 0.99)
        })));
    }
}
