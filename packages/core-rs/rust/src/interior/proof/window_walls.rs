// SPDX-License-Identifier: MIT
//! A window that cuts a hull opens the inner walls of the room in it as well, whichever was there first, and nobody looks in between the two skins at
//! its rim. Both close again when it goes, and look then as the hull round the hole does.

use super::enclosed::{asked_for, fuselage, part};
use super::room_edits::{is_sound, then};
use crate::build::hull::kernel::{corner_of, Corner};
use crate::build::hull::regions::field_corner;
use crate::build::rooms::list_mesh;
use crate::format::part_types::MESH;
use crate::format::parts::PartId;
use crate::geometry::rasterise::tri_normal;
use crate::geometry::voids::open_edges;
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::edit::State;
use crate::vec3::{box_of, cross, dot, length, sub, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

const HULL: PartId = PartId(1);

fn faces(s: &State, id: PartId) -> Arc<Mesh> {
    list_mesh(s.design().parts.held(id).unwrap()).unwrap().clone()
}

fn wall(s: &State) -> PartId {
    s.design().parts.iter().find(|p| p.ty == MESH).unwrap().id
}

/// The open edges of some parts taken as one.
fn gaps(s: &State, ids: &[PartId]) -> usize {
    let mut b = MeshBuilder::new(0, 0);
    for m in ids.iter().map(|id| faces(s, *id)) {
        for f in 0..m.faces() {
            b.copy_face(&m, f);
        }
    }
    open_edges(&b.finish(None)).len()
}

/// The middle of a part's hole.
fn hole(s: &State, id: PartId) -> Vec3 {
    let b = box_of(open_edges(&faces(s, id)).iter().flat_map(|e| [&e.a, &e.b])).unwrap();
    std::array::from_fn(|k| (b.min[k] + b.max[k]) / 2.0)
}

/// All there is to a part's faces.
fn all(m: &Mesh) -> Vec<(Vec<Vec3>, Vec<[f64; 2]>, Vec<u8>)> {
    (0..m.faces()).map(|f| (m.corners(f).map(|c| *m.shape.pos.view().at(c)).collect(), m.corners(f).map(|c| m.uv.at(c)).collect(), m.attr(f).to_vec())).collect()
}

/// A box with a box in its roof, and a fuselage with a ball in its.
fn ships() -> [(&'static str, [String; 2], Vec3); 2] {
    [
        ("a box", [part("Hull", "box", "[[-6,-20,0],[6,20,9]]"), part("Hull", "box", "[[-3,2,7],[3,12,11]]")], [0.3, -10.0, 3.0]),
        ("a fuselage", [fuselage(), part("Hull", "sphere", "[[0.2,14.1,10.3],3.4,20,10]")], [0.3, 2.0, 4.0]),
    ]
}

fn cut(style: &str) -> String {
    format!(r#"{{"op":"makeWindowFromPart","args":[2,{{"cutHull":true,"style":"{style}"}}]}}"#)
}

#[test]
fn a_window_opens_the_inner_walls_whichever_is_first() {
    for (ship, parts, at) in ships() {
        for style in ["flush", "canopy"] {
            let after = then(&asked_for(&parts, at, true).0, &cut(style));
            let before = asked_for(&[parts[0].clone(), parts[1].clone(), cut(style)], at, true).0;
            for (order, s) in [("the room first", after), ("the window first", before)] {
                let what = format!("{ship}, {style}, {order}");
                is_sound(&what, &s);
                let w = wall(&s);
                assert!(!open_edges(&faces(&s, w)).is_empty(), "{what}: the inner walls are closed");
                assert_eq!(gaps(&s, &[HULL, w]), 0, "{what}: one looks in between the hull and its inner walls");
            }
        }
    }
}

#[test]
fn the_inner_walls_follow_the_window_and_close_when_it_goes() {
    for (ship, parts, at) in ships() {
        let whole = asked_for(&parts, at, true).0;
        let s = then(&whole, &cut("flush"));
        let w = wall(&s);
        let on = then(&s, r#"{"op":"transformParts","args":[[2],[1,0,0,0,0,1,0,2.5,0,0,1,0,0,0,0,1]]}"#);
        let (was, is) = (hole(&s, w), hole(&on, w));
        assert!((is[1] - was[1] - 2.5).abs() < 0.3, "{ship}: the hole went from {was:?} to {is:?}");
        assert_eq!(gaps(&on, &[HULL, w]), 0, "{ship}: moved");
        for (what, s) in [("as cut", &s), ("moved", &on)] {
            for (how, edit) in [("deleted", r#"{"op":"deletePart","args":[2]}"#), ("cuts no more", r#"{"op":"setCanopyWindow","args":[2,{"cutHull":false}]}"#)] {
                let gone = then(s, edit);
                for id in [HULL, w] {
                    assert!(all(&faces(&gone, id)) == all(&faces(&whole, id)), "{ship}, {what}, {how}: part {id} isn't as it was");
                }
            }
        }
    }
}

#[test]
fn a_closed_hole_looks_as_the_hull_does_now() {
    for (ship, parts, at) in ships() {
        let whole = asked_for(&parts, at, true).0;
        let s = then(&then(&whole, r#"{"op":"setFaceAttributes","args":[1,"all",{"texIndex":2}]}"#), &cut("flush"));
        let painted = then(&s, r#"{"op":"setFaceAttributes","args":[1,"all",{"texIndex":7}]}"#);
        let laid = then(&painted, r#"{"op":"autoUV","args":[[{"part":1}],{"tileFt":4}]}"#);
        let gone = |s: &State| faces(&then(s, r#"{"op":"deletePart","args":[2]}"#), HULL);
        let (before, now, mapped) = (gone(&s), gone(&painted), gone(&laid));
        let looks = |m: &Mesh| { let mut l: Vec<Vec<u8>> = (0..m.faces()).map(|f| m.attr(f).to_vec()).collect(); l.sort(); l.dedup(); l };
        assert_eq!([looks(&before).len(), looks(&now).len(), looks(&mapped).len()], [1, 1, 1], "{ship}");
        assert_ne!(looks(&before), looks(&now), "{ship}: the old texture came back");
        // Only the texture was another: it lies as it did.
        let lies = |m: &Mesh| all(m).into_iter().map(|x| (x.0, x.1)).collect::<Vec<_>>();
        assert!(lies(&now) == lies(&before), "{ship}: the texture was moved");
        // Laid anew, the faces that came back show it as large as the hull round them does, and it runs on from the pieces that were left.
        let shown = |m: &Mesh| -> Vec<([Corner; 3], f64)> {
            let tris = (0..m.corners_len() as u32 / 3).map(|t| [0, 1, 2].map(|k| corner_of(m, 3 * t + k)));
            tris.filter_map(|c| {
                let ft2 = length(&cross(&sub(&c[1].pos, &c[0].pos), &sub(&c[2].pos, &c[0].pos)));
                let [u, v] = [1, 2].map(|k| [c[k].uv[0] - c[0].uv[0], c[k].uv[1] - c[0].uv[1]]);
                (ft2 > 0.02).then(|| (c, (u[0] * v[1] - u[1] * v[0]).abs() / ft2))
            }).collect()
        };
        let round = shown(&faces(&laid, HULL));
        let [least, most] = round.iter().fold([f64::INFINITY, 0.0], |[a, b], x| [f64::min(a, x.1), f64::max(b, x.1)]);
        let kept: HashSet<[[u64; 3]; 3]> = round.iter().map(|x| [0, 1, 2].map(|k| x.0[k].pos.map(f64::to_bits))).collect();
        let back: Vec<_> = shown(&mapped).into_iter().filter(|x| !kept.contains(&[0, 1, 2].map(|k| x.0[k].pos.map(f64::to_bits)))).collect();
        assert!(!back.is_empty(), "{ship}: no face came back");
        for (c, size) in &back {
            assert!(*size > 0.97 * least && *size < 1.03 * most, "{ship}: the texture is {size:.4} a sq ft on a face that came back, and {least:.4} to {most:.4} round it");
            let n = tri_normal(&[c[0].pos, c[1].pos, c[2].pos]);
            let flat = |x: &&([Corner; 3], f64)| ship == "a box" && x.0.iter().all(|q| dot(&sub(&q.pos, &c[0].pos), &n).abs() < 1e-6);
            for q in round.iter().filter(flat).flat_map(|x| &x.0) {
                let uv = field_corner(c, &q.pos).uv;
                assert!((0..2).all(|k| (uv[k] - q.uv[k]).abs() < 1e-3), "{ship}: at {:?} the texture is at {uv:?}, not {:?}", q.pos, q.uv);
            }
        }
    }
}

/// A drawn room under the hull's roof, with some space between them.
#[test]
fn a_drawn_room_has_a_shaft_out_to_its_window() {
    let room = r#"{"op":"makeRoom","args":[{"starter":"box","size":[10,36,7],"frame":[1,0,0,0,0,1,0,0,0,0,1,0.5,0,0,0,1]},{"name":"Drawn"}]}"#.to_owned();
    for (what, dome) in [("a box", part("Hull", "box", "[[-3,2,6],[3,12,11]]")), ("a ball", part("Hull", "sphere", "[[0.2,7.1,9.4],4,20,10]"))] {
        let hull = part("Hull", "box", "[[-6,-20,0],[6,20,9]]");
        for (order, edits) in [("the room first", vec![hull.clone(), dome.clone(), room.clone(), cut("flush")]), ("the window first", vec![hull.clone(), dome.clone(), cut("flush"), room.clone()])] {
            let what = format!("{what}, {order}");
            let s = super::room_edits::made(&edits);
            is_sound(&what, &s);
            let shafts = |s: &State| s.companion().rooms.as_ref().unwrap().rooms.values().flat_map(|r| r.parts.clone()).filter(|p| p.job == crate::companion::OwnedJob::Lining).filter_map(|p| p.part).collect::<Vec<PartId>>();
            let seen = |s: &State| s.design().parts.iter().find(|p| p.ty == crate::format::part_types::ROOM).unwrap().id;
            let check = |what: &str, s: &State| {
                let l = shafts(s);
                assert_eq!(l.len(), 1, "{what}: {} shafts", l.len());
                assert_eq!(gaps(s, &[HULL, seen(s), l[0]]), 0, "{what}: one looks in between the hull and the room");
            };
            check(&what, &s);
            check(&format!("{what}, moved"), &then(&s, r#"{"op":"transformParts","args":[[2],[1,0,0,0,0,1,0,-3,0,0,1,0,0,0,0,1]]}"#));
            check(&format!("{what}, the hull moved up"), &then(&s, r#"{"op":"transformParts","args":[[1],[1,0,0,0,0,1,0,0,0,0,1,0.5,0,0,0,1]]}"#));
            let gone = then(&s, r#"{"op":"deletePart","args":[2]}"#);
            assert_eq!((shafts(&gone).len(), gaps(&gone, &[HULL]), gaps(&gone, &[seen(&gone)])), (0, 0, 0), "{what}: the window is gone");
        }
    }
}
