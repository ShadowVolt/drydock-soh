// SPDX-License-Identifier: MIT
//! Bodies made and changed in place, with what stands on them (make.rs, went.rs, looks.rs, lies.rs): Task 3.

use super::super::draft::Draft;
use super::super::lies::{one_surface, Lies};
use super::super::make::{areas_under, picked, picked_on, settled};
use super::super::net::{placed, Net};
use super::super::skin::{skin, spot_on};
use super::super::went::{Changed, Piece, Ways};
use super::{area_of, box_of, light_off, line_of, made, rings, smooth_hull, straight};
use crate::api::hand_edits::hand_edits;
use crate::build::fresh_look::TILE_FT;
use crate::build::hull::bodies::stands_on_form;
use crate::build::hull::elements::MeshElements;
use crate::build::hull::forms::{form_state, FormState};
use crate::build::hull::kernel::{check_closed_solid, signed_volume};
use crate::build::hull::select::{EdgeRef, FaceSelector};
use crate::companion::body::{BodyDrawing, Print};
use crate::companion::drawings::{drawing_of, with_drawing, write_drawing, Drawing, StandsOn};
use crate::companion::index::{read_companion, write_companion};
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::parts::PartId;
use crate::geometry::rasterise::part_faces;
use crate::interior::proof::{after, edits_of, empty_ship};
use crate::js::json::stringify;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::commands::{replace_geometry, ReplaceGeometryOpts};
use crate::model::edit::{read_list, run_list, Budget, Cx, Done, State};
use crate::model::mat4::{scaling, translation, Mat4};
use crate::model::transform::transform_faces;
use crate::vec3::{add, cross, distance, length, scale, sub, Vec2, Vec3};
use std::collections::HashSet;
use std::sync::Arc;

pub(super) const DRAWN: Option<FormState> = Some(FormState::Drawn);

/// The state after some edits as the page sends them: linked copies and live symmetry followed.
pub(super) fn sent(s: &State, edits: &str) -> Result<Done, SohError> {
    let c = s.companion();
    let edits = hand_edits(edits_of(&format!("[{edits}]")), &c.symmetry, &c.links)?;
    run_list(&read_list(edits, &mut Budget::default())?, s, &mut Cx::default())
}
#[track_caller]
pub(super) fn then(s: &State, edits: &str) -> State {
    sent(s, edits).unwrap_or_else(|e| panic!("{edits}: {}", e.message)).state
}

pub(super) fn shape(b: &BodyDrawing) -> String {
    stringify(&write_drawing(&Drawing::Body(b.clone())), None)
}

/// The ship with one body more, and its number.
#[track_caller]
pub(super) fn with_body(s: &State, b: &BodyDrawing, opts: &str) -> (State, PartId) {
    let now = then(s, &format!(r#"{{"op":"addBody","args":[{},{opts}]}}"#, shape(b)));
    let id = now.design().parts.iter().map(|p| p.id).find(|id| s.design().parts.held(*id).is_none()).unwrap();
    (now, id)
}
pub(super) fn ship(b: &BodyDrawing) -> (State, PartId) {
    with_body(&empty_ship().unwrap(), b, "{}")
}

pub(super) fn mesh(s: &State, id: PartId) -> Arc<Mesh> {
    part_faces(s.design().parts.held(id).unwrap_or_else(|| panic!("no part {id}"))).unwrap().clone()
}
pub(super) fn state(s: &State, id: PartId) -> Option<FormState> {
    form_state(s.design(), s.companion(), id).unwrap()
}
#[track_caller]
pub(super) fn body(s: &State, id: PartId) -> BodyDrawing {
    BodyDrawing { print: Print::None, ..kept(s, id) }
}
/// The same with the print of its faces.
#[track_caller]
fn kept(s: &State, id: PartId) -> BodyDrawing {
    drawing_of(s.companion(), id).unwrap().body().unwrap()
}

/// An edit that moves the points of a body at some places.
pub(super) fn move_points(id: PartId, at: &[Vec3], m: &Mat4) -> String {
    format!(r#"{{"op":"moveElements","args":[{id},{{"points":{at:?}}},{m:?}]}}"#)
}
pub(super) fn up(by: f64) -> Mat4 {
    translation(&[0.0, 0.0, by])
}

/// A hull 16 ft wide, 40 long and 10 high, and the corners of its top.
pub(super) fn hull() -> BodyDrawing {
    box_of([-8.0, 0.0, 0.0], [8.0, 40.0, 10.0])
}
pub(super) const TOP: [Vec3; 4] = [[-8.0, 0.0, 10.0], [8.0, 0.0, 10.0], [8.0, 40.0, 10.0], [-8.0, 40.0, 10.0]];

/// A Hull part that is a box, without a net, and a Mesh part of one flat face.
fn block(lo: Vec3, hi: Vec3) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Hull",{{"faces":{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}}}}]}}"#)
}
fn flat(corners: &[Vec3]) -> String {
    let ring: Vec<usize> = (0..corners.len()).collect();
    format!(r#"{{"op":"addPartOfType","args":["Mesh",{{"faces":{{"shapes":[{{"shape":"mesh","args":[{corners:?},[{ring:?}]]}}]}}}}]}}"#)
}
#[track_caller]
fn with_part(s: &State, edit: &str) -> (State, PartId) {
    let now = after(s, edits_of(&format!("[{edit}]"))).unwrap_or_else(|e| panic!("{}", e.message));
    let id = now.design().parts.iter().map(|p| p.id).find(|id| s.design().parts.held(*id).is_none()).unwrap();
    (now, id)
}

fn corners(s: &State, id: PartId) -> Vec<Vec3> {
    mesh(s, id).shape.pos.view().iter().copied().collect()
}
fn middle(m: &Mesh, f: u32) -> Vec3 {
    let l: Vec<Vec3> = m.shape.pos.view().iter_of(m.corners(f)).copied().collect();
    std::array::from_fn(|k| (l.iter().map(|p| p[k]).fold(f64::MAX, f64::min) + l.iter().map(|p| p[k]).fold(f64::MIN, f64::max)) / 2.0)
}
/// The face whose middle is nearest to a place.
pub(super) fn face_at(m: &Mesh, at: Vec3) -> u32 {
    (0..m.faces()).min_by(|a, b| distance(&middle(m, *a), &at).total_cmp(&distance(&middle(m, *b), &at))).unwrap()
}
/// The middles of the faces that glow, sorted.
fn lit(s: &State, id: PartId) -> Vec<Vec3> {
    let m = mesh(s, id);
    let glows = |f: &u32| decode_face_attr(m.attr(*f)).unwrap().self_illumination.is_some();
    let mut out: Vec<Vec3> = (0..m.faces()).filter(glows).map(|f| middle(&m, f).map(|x| (x * 1e6).round() / 1e6 + 0.0)).collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}
pub(super) fn glow(s: &State, id: PartId, at: Vec3) -> State {
    then(s, &format!(r#"{{"op":"setFaceAttributes","args":[{id},[{}],{{"selfIllumination":0.5}}]}}"#, face_at(&mesh(s, id), at)))
}

// ------------------------------------------------------------------ made

#[test]
fn a_new_body_keeps_its_net_and_wears_the_default_tiles() {
    let (s, id) = ship(&hull());
    assert_eq!((state(&s, id), body(&s, id)), (DRAWN, hull()));
    check_closed_solid("the hull", &mesh(&s, id), "it").unwrap();
    assert!((signed_volume(&mesh(&s, id)) - 6400.0).abs() < 1e-6);
    let bends = |e: &str| with_body(&s, &smooth_hull(), e);
    for (opts, plain) in [(r#"{"type":"Mesh"}"#, false), (r#"{"flatColor":true}"#, true)] {
        let (now, id) = bends(opts);
        let m = mesh(&now, id);
        assert!((0..m.faces()).all(|f| decode_face_attr(m.attr(f)).unwrap().paint.is_some() == plain), "{opts}");
        assert_eq!(state(&now, id), DRAWN);
    }
    // Alike from the start: only what is its own mirror image.
    let (alike, id) = with_body(&s, &hull(), r#"{"alike":true}"#);
    assert!(alike.companion().symmetry.get(&id).is_some_and(|x| x.at == 0.0));
    let aside = box_of([1.0, 0.0, 0.0], [8.0, 40.0, 10.0]);
    assert!(sent(&s, &format!(r#"{{"op":"addBody","args":[{},{{"alike":true}}]}}"#, shape(&aside))).err().unwrap().message.contains("mirror image"));
    // One without a top is told of.
    let open = BodyDrawing { areas: hull().areas.into_iter().enumerate().filter(|x| x.0 != 1).map(|x| x.1).collect(), ..hull() };
    let done = sent(&s, &format!(r#"{{"op":"addBody","args":[{}]}}"#, shape(&open))).unwrap();
    assert!(done.told.notes.iter().any(|n| n.contains("open")), "{:?}", done.told.notes);
}

#[test]
fn a_bent_area_of_five_sides_is_parted_round_its_middle() {
    let ring: Vec<Vec3> = (0..5).map(|k| f64::from(k) * std::f64::consts::TAU / 5.0).map(|a| [6.0 * a.cos(), 6.0 * a.sin(), 0.0]).collect();
    let places: Vec<Vec3> = ring.iter().copied().chain(ring.iter().map(|p| [p[0], p[1], 4.0])).collect();
    let sides: Vec<[u32; 4]> = (0..5).map(|k| [k, (k + 1) % 5, (k + 1) % 5 + 5, k + 5]).collect();
    let mut all: Vec<&[u32]> = sides.iter().map(|r| &r[..]).collect();
    (all.push(&[4, 3, 2, 1, 0]), all.push(&[5, 6, 7, 8, 9]));
    let b = made(&places, &all, |_, _| true);
    // Flat as it is, it stays one.
    let same = settled(&b, Changed::plain(b.clone(), vec![])).unwrap();
    assert_eq!((&same.to, same.notes.len()), (&b, 0));
    // A corner of the top pulled up bends the top alone.
    let mut to = b.clone();
    to.points[5].at[2] = 6.0;
    let x = settled(&b, Changed::plain(to, vec![])).unwrap();
    let net = Net::of(&x.to).unwrap();
    let top = area_of(&b, 6);
    let pieces = &x.went.areas[&top];
    assert_eq!((pieces.len(), x.to.areas.len(), x.notes.len()), (5, b.areas.len() + 4, 1));
    assert!(x.to.areas.iter().all(|a| net.corners(a.id).len() == 4 || a.id == area_of(&b, 5)));
    // The pieces are all of it: their numbers are feet in the plane it had.
    let size: f64 = pieces.iter().map(|p| crate::vec3::area_twice(&p.from) / 2.0).sum();
    let whole = 0.5 * 36.0 * (std::f64::consts::TAU / 5.0).sin() * 5.0;
    assert!((size - whole).abs() < 1e-6, "{size} {whole}");
    let faces = skin(&x.to).unwrap().faces;
    check_closed_solid("the prism", &faces, "it").unwrap();
    // What touches no part of it is as it was.
    assert!(b.points.iter().filter(|p| p.id != b.points[5].id).all(|p| x.to.points.contains(p)));
}

#[test]
fn a_round_end_that_bends_gets_a_ring_inside() {
    let b = rings(8, &[[0.0, 4.0, 4.0], [10.0, 4.0, 4.0]]);
    let end = area_of(&b, 9);
    let mut to = b.clone();
    to.points[8].at[1] = 12.0;
    let x = settled(&b, Changed::plain(to, vec![])).unwrap();
    let net = Net::of(&x.to).unwrap();
    assert!(x.to.areas.iter().all(|a| net.corners(a.id).len() == 4 || a.id == area_of(&b, 8)));
    assert!(x.went.areas.contains_key(&end) && x.went.areas[&end].iter().all(|p| p.from.len() == 4));
    check_closed_solid("the tube", &skin(&x.to).unwrap().faces, "it").unwrap();
}

// ------------------------------------------------------------------ the light

#[test]
fn a_body_shaded_flat_stays_flat_when_something_else_is_changed() {
    // A curved hull: its lines can't say that it is flat, so what the edit doesn't touch keeps its light by itself.
    let (s, id) = ship(&smooth_hull());
    let flat = then(&s, &format!(r#"{{"op":"flattenParts","args":[[{id}]]}}"#));
    assert!(light_off(&mesh(&s, id)) > 1.0 && light_off(&mesh(&flat, id)) < 1e-3);
    let end = smooth_hull().points[0].at;
    let now = then(&flat, &move_points(id, &[end], &up(-0.5)));
    let (was, m) = (mesh(&flat, id), mesh(&now, id));
    let far = |m: &Mesh, f: u32| m.shape.pos.view().iter_of(m.corners(f)).all(|p| p[1] > 23.99);
    let light = |m: &Mesh| (0..m.faces()).filter(|f| far(m, *f)).flat_map(|f| m.nrm.view().iter_of(m.corners(f)).copied().collect::<Vec<_>>()).collect::<Vec<_>>();
    assert!(!light(&was).is_empty() && light(&was) == light(&m));
}

#[test]
fn shade_flat_and_smooth_make_the_straight_lines_of_a_body_hard_and_soft() {
    // A box with a low roof, soft over its ridge.
    let places: Vec<Vec3> = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 5.0, 0.0], [4.0, 10.0, 0.0], [0.0, 10.0, 0.0], [0.0, 5.0, 0.0], [0.0, 0.0, 3.0], [4.0, 0.0, 3.0], [4.0, 5.0, 4.0], [4.0, 10.0, 3.0], [0.0, 10.0, 3.0], [0.0, 5.0, 4.0]];
    let rings: [&[u32]; 8] = [&[0, 5, 4, 3, 2, 1], &[6, 7, 8, 11], &[11, 8, 9, 10], &[0, 1, 7, 6], &[1, 2, 8, 7], &[2, 3, 9, 8], &[3, 4, 10, 9], &[4, 5, 0, 6, 11, 10]];
    let b = straight(made(&places, &rings, |p, q| (p, q) != (8, 11)));
    let (s, id) = ship(&b);
    let ridge = line_of(&b, 8, 11);
    let hard = |s: &State| Net::of(&body(s, id)).unwrap().is_hard(ridge);
    assert!(light_off(&mesh(&s, id)) > 5.0 && !hard(&s));
    let shade = |s: &State, op: &str| then(s, &format!(r#"{{"op":"{op}","args":[[{id}]]}}"#));
    let flat = shade(&s, "flattenParts");
    assert!(hard(&flat) && light_off(&mesh(&flat, id)) < 1e-3 && state(&flat, id) == DRAWN);
    // A ring cut through the roof, and the ridge pulled up a little: flat still.
    let cut = then(&flat, &format!(r#"{{"op":"loopCut","args":[{id},{{"a":[0,5,4],"b":[4,5,4]}},{{"at":0.5}}]}}"#));
    assert!(light_off(&mesh(&cut, id)) < 1e-3, "{}", light_off(&mesh(&cut, id)));
    let up = then(&cut, &move_points(id, &[[0.0, 5.0, 4.0], [2.0, 5.0, 4.0], [4.0, 5.0, 4.0]], &up(0.5)));
    assert!(light_off(&mesh(&up, id)) < 1e-3, "{}", light_off(&mesh(&up, id)));
    // And back.
    let soft = shade(&flat, "smoothParts");
    assert!(!hard(&soft) && light_off(&mesh(&soft, id)) > 5.0);
    // Over the wall beside it that lies in one plane, too: there nobody sees it.
    assert_eq!(body(&soft, id).lines.iter().filter(|l| !l.hard).count(), 2);
}

// ------------------------------------------------------------------ where places go

#[test]
fn a_place_goes_with_its_piece_and_back() {
    // The front of a box, parted at a quarter of its length: the areas beside it stay themselves.
    let b = hull();
    let (net, front) = (Net::of(&b).unwrap(), area_of(&b, 2));
    let mut d = Draft::of(&b);
    let (p, q) = (d.point([-4.0, 0.0, 0.0]), d.point([-4.0, 0.0, 10.0]));
    let ring = net.area(front).unwrap().ring.clone();
    let (one, two) = (d.area(&[ring[0], p, q, ring[3]], None), d.area(&[p, ring[1], ring[2], q], None));
    d.parted(front, vec![
        Piece { new: one, from: vec![[0.0, 0.0], [0.25, 0.0], [0.25, 1.0], [0.0, 1.0]] },
        Piece { new: two, from: vec![[0.25, 0.0], [1.0, 0.0], [1.0, 1.0], [0.25, 1.0]] },
    ]);
    // The bottom and the top have a new point each in their rings.
    for (area, new, ends) in [(area_of(&b, 0), p, [ring[0], ring[1]]), (area_of(&b, 1), q, [ring[3], ring[2]])] {
        d.change_area(area, |a| {
            let n = a.ring.len();
            let k = (0..n).find(|k| ends.contains(&a.ring[*k]) && ends.contains(&a.ring[(k + 1) % n])).unwrap();
            a.ring.insert(k + 1, new);
        });
    }
    let x = d.done();
    let now = Net::of(&x.to).unwrap();
    let ways = Ways::new(&net, &now, &x.went);
    let near = |a: Option<(u32, Vec2)>, id: u32, uv: Vec2| a.is_some_and(|(i, p)| i == id && (0..2).all(|k| (p[k] - uv[k]).abs() < 1e-12));
    assert!(near(ways.on(front, [0.125, 0.3]), one, [0.5, 0.3]) && near(ways.on(front, [0.625, 0.3]), two, [0.5, 0.3]));
    assert!(near(ways.back(two, [0.5, 0.9], None), front, [0.625, 0.9]));
    // A side of two lines is one side still, so the area has its numbers.
    let top = area_of(&b, 1);
    assert!(near(ways.on(top, [0.3, 0.7]), top, [0.3, 0.7]));
}

#[test]
fn two_surfaces_are_one_whatever_their_triangles() {
    let a = skin(&hull()).unwrap().faces;
    // The same box with its top and front in other triangles, by a ring that was cut and moved nothing.
    let mut b = made(
        &[[-8.0, 0.0, 0.0], [8.0, 0.0, 0.0], [8.0, 40.0, 0.0], [-8.0, 40.0, 0.0], [-8.0, 0.0, 10.0], [8.0, 0.0, 10.0], [8.0, 40.0, 10.0], [-8.0, 40.0, 10.0], [-1.0, 0.0, 0.0], [-1.0, 0.0, 10.0], [-1.0, 40.0, 0.0], [-1.0, 40.0, 10.0]],
        &[&[0, 3, 10, 8], &[8, 10, 2, 1], &[4, 9, 11, 7], &[9, 5, 6, 11], &[0, 8, 9, 4], &[8, 1, 5, 9], &[1, 2, 6, 5], &[2, 10, 11, 6], &[10, 3, 7, 11], &[3, 0, 4, 7]],
        |_, _| true,
    );
    let parted = skin(&b).unwrap().faces;
    assert!(a.corners_len() != parted.corners_len() && one_surface(&a, &parted) && one_surface(&parted, &a));
    // A hundredth of a foot off is another, and so are a face less and the same turned inside out.
    b.points[9].at[2] += 0.01;
    assert!(!one_surface(&a, &skin(&b).unwrap().faces));
    let open = BodyDrawing { areas: hull().areas[1..].to_vec(), ..hull() };
    assert!(!one_surface(&a, &skin(&open).unwrap().faces));
    let mut inside = hull();
    inside.areas.iter_mut().for_each(|a| a.ring.reverse());
    assert!(!one_surface(&a, &skin(&inside).unwrap().faces));
}

// ------------------------------------------------------------------ picked

#[test]
fn a_pick_names_points_lines_and_areas_or_says_what_is_near() {
    let (s, id) = ship(&smooth_hull());
    let b = placed(&body(&s, id)).unwrap();
    let net = Net::of(&b).unwrap();
    let (p, q) = (net.at(9), net.at(10));
    let edge = |e: EdgeRef| picked_on(&net, &MeshElements::Edges { edges: vec![e] });
    assert_eq!(picked_on(&net, &MeshElements::Points { points: vec![p, q, p] }).unwrap().points, [9, 10]);
    assert_eq!(edge(EdgeRef::AB { a: q, b: p }).unwrap().lines, [line_of(&b, 8, 9)]);
    // Near the bend of the line, where the straight way between its points is further off.
    let l = line_of(&b, 8, 16);
    let bow = skin(&b).unwrap().lines.into_iter().find(|x| x.0 == l).unwrap().1;
    assert_eq!(edge(EdgeRef::Near { near: bow[bow.len() / 2] }).unwrap().lines, [l]);
    let no = |r: Result<super::super::net::Picked, SohError>| r.err().unwrap().message;
    assert!(no(picked_on(&net, &MeshElements::Points { points: vec![add(&p, &[0.1, 0.0, 0.0])] })).starts_with("there is no point at"));
    assert!(no(edge(EdgeRef::AB { a: p, b: net.at(30) })).starts_with("there is no edge from"));
    // Every stored face is the area it lies on; a net alone knows none.
    let of = areas_under(&b, &mesh(&s, id)).unwrap();
    assert!(of.iter().all(Option::is_some));
    let sel = |f: FaceSelector| MeshElements::FaceSelector(f);
    let area = of[7].unwrap();
    assert_eq!(picked(&s, id, &net, &sel(FaceSelector::Faces { faces: vec![7] })).unwrap().areas, [area]);
    assert_eq!(picked_on(&net, &sel(FaceSelector::Areas { areas: vec![area] })).unwrap().areas, [area]);
    assert!(no(picked_on(&net, &sel(FaceSelector::Faces { faces: vec![7] }))).contains("by their ids"));
    assert!(no(picked_on(&net, &sel(FaceSelector::Areas { areas: vec![1] }))).contains("no face 1"));
}

// ------------------------------------------------------------------ changed in place

#[test]
fn a_changed_body_carries_its_plates_and_lines() {
    let (s, id) = ship(&hull());
    // A plate, a rib across the roof, and a strip a hair over it; and a strip on the side.
    let (s, plate) = with_part(&s, &block([1.0, 5.0, 10.0], [3.0, 8.0, 10.3]));
    let (s, rib) = with_part(&s, &block([-6.0, 20.0, 9.9], [6.0, 20.4, 10.5]));
    let (s, line) = with_part(&s, &flat(&[[1.0, 25.0, 10.02], [3.0, 25.0, 10.02], [3.0, 35.0, 10.02], [1.0, 35.0, 10.02]]));
    let (s, side) = with_part(&s, &flat(&[[8.02, 5.0, 5.0], [8.02, 9.0, 5.0], [8.02, 9.0, 6.0], [8.02, 5.0, 6.0]]));
    let now = then(&s, &move_points(id, &TOP, &up(3.0)));
    assert_eq!(state(&now, id), DRAWN);
    for part in [plate, rib, line] {
        let far = corners(&s, part).iter().zip(corners(&now, part)).map(|(p, q)| distance(&add(p, &[0.0, 0.0, 3.0]), &q)).fold(0.0, f64::max);
        assert!(far < 0.01, "part {part}: {far}");
    }
    // On the side it keeps its share of the height.
    assert!(corners(&now, side).iter().all(|p| (p[0] - 8.02).abs() < 1e-6 && ((p[2] - 6.5).abs() < 1e-6 || (p[2] - 7.8).abs() < 1e-6)), "{:?}", corners(&now, side));

    // The same on a bent skin: a strip along a line of the hull, a ring under it raised by three feet.
    let (s, id) = ship(&smooth_hull());
    let b = body(&s, id);
    let net = Net::of(&b).unwrap();
    let over = |uv: Vec2| {
        let spot = spot_on(&net, area_of(&b, 8 + 1), uv).unwrap();
        add(&spot.at, &scale(&spot.normal, 0.02))
    };
    let strip = [[0.3, 0.3], [0.5, 0.3], [0.5, 0.5], [0.3, 0.5]].map(over);
    let n = cross(&sub(&strip[1], &strip[0]), &sub(&strip[2], &strip[0]));
    let ring: Vec<Vec3> = if n[2] > 0.0 { strip.to_vec() } else { strip.iter().rev().copied().collect() };
    let (s, line) = with_part(&s, &flat(&ring[..3]));
    let points: Vec<Vec3> = (16..24).map(|k| b.points[k].at).collect();
    let now = then(&s, &move_points(id, &points, &up(3.0)));
    let lies = Lies::on(&mesh(&now, id));
    let was = Lies::on(&mesh(&s, id));
    let off = |l: &Lies, p: &Vec3| l.near(p, None, 1.0).unwrap().off;
    for (p, q) in corners(&s, line).iter().zip(corners(&now, line)) {
        assert!(q[2] > p[2] + 0.3 && (off(&lies, &q) - off(&was, p)).abs() < 0.01, "{p:?} {q:?}");
    }
}

#[test]
fn an_area_nobody_touched_keeps_its_bytes() {
    let (s, id) = ship(&smooth_hull());
    // Laid by hand, so that a texture reckoned again would show.
    let s = then(&s, &format!(r#"{{"op":"transformUV","args":[[{{"part":{id}}}],{{"scale":[1.37,0.61],"rotateDeg":17}}]}}"#));
    let b = body(&s, id);
    let p = b.points[41].at;
    let now = then(&s, &move_points(id, &[p], &up(0.4)));
    let after = body(&now, id);
    assert!(b.points.iter().filter(|q| q.id != 42).all(|q| after.points.contains(q)) && b.lines == after.lines && b.areas == after.areas);
    let (m, k) = (mesh(&s, id), mesh(&now, id));
    let bytes = |m: &Mesh, f: u32| (m.kind(f), m.attr(f).to_vec(), m.corners(f).map(|c| (m.shape.pos.view().at(c).map(f64::to_bits), m.nrm.view().at(c).map(f64::to_bits), m.uv.at(c).map(f64::to_bits), m.trailer(c).to_vec())).collect::<Vec<_>>());
    let new: HashSet<_> = (0..k.faces()).map(|f| bytes(&k, f)).collect();
    // The first three rings of areas have no line that goes by the point.
    let (of, far): (_, HashSet<u32>) = (areas_under(&b, &m).unwrap(), b.areas[..16].iter().map(|a| a.id).collect());
    // The skin there is where it was, to a thousandth of a foot, and a face that is still in its place has every byte. Its triangles may be parted anew, where a line that
    // faces them across the hull got another count of steps.
    let place = |m: &Mesh, f: u32| m.corners(f).map(|c| m.shape.pos.view().at(c).map(f64::to_bits)).collect::<Vec<_>>();
    let there: HashSet<_> = (0..k.faces()).map(|f| place(&k, f)).collect();
    let mut asked = 0;
    for f in (0..m.faces()).filter(|f| of[*f as usize].is_some_and(|a| far.contains(&a))) {
        if there.contains(&place(&m, f)) {
            assert!(new.contains(&bytes(&m, f)), "face {f} at {:?}", middle(&m, f));
            asked += 1;
        }
    }
    assert!(asked > 0);
    let (was, is) = (Net::of(&b).unwrap(), Net::of(&after).unwrap());
    for a in far {
        for uv in (0..25).map(|i| [f64::from(i % 5) / 4.0, f64::from(i / 5) / 4.0]) {
            let (p, q) = (spot_on(&was, a, uv).unwrap().at, spot_on(&is, a, uv).unwrap().at);
            assert!(distance(&p, &q) < 1e-3, "area {a} at {uv:?}: {p:?} {q:?}");
        }
    }
    // Nothing changed is the very same ship.
    let same = then(&now, &move_points(id, &[after.points[41].at], &up(0.0)));
    assert!(Arc::ptr_eq(same.design(), now.design()) && Arc::ptr_eq(same.companion(), now.companion()));
}

/// How far the default tiles on a part are off their size at most, as a share of it.
fn stretch(s: &State, id: PartId) -> f64 {
    let mut most: f64 = 0.0;
    let m = mesh(s, id);
    for t in 0..m.corners_len() as u32 / 3 {
        let tri = m.shape.pos.view().tri(t).map(|p| *p);
        let uv = [0, 1, 2].map(|k| m.uv.at(3 * t + k));
        let size = length(&cross(&sub(&tri[1], &tri[0]), &sub(&tri[2], &tri[0])));
        let tiles = crate::vec3::area_twice(&uv).abs() * TILE_FT * TILE_FT;
        most = most.max((tiles / size - 1.0).abs());
    }
    most
}

#[test]
fn paint_and_texture_stay_on_their_areas() {
    let (s, id) = ship(&hull());
    let s = glow(&s, id, [0.0, 20.0, 10.0]);
    assert_eq!(lit(&s, id), [[0.0, 20.0, 10.0]]);
    // Cut across, both halves glow, and moved, which bends them, they still do: all of their faces, and no other.
    let cut = then(&s, &format!(r#"{{"op":"loopCut","args":[{id},{{"near":[8,20,10]}},{{"at":0.25}}]}}"#));
    assert_eq!(lit(&cut, id).len(), 2, "{:?}", lit(&cut, id));
    let pulled = then(&cut, &move_points(id, &[TOP[0], TOP[1]], &up(2.0)));
    let areas = |s: &State| -> [HashSet<u32>; 2] {
        let m = mesh(s, id);
        let of = areas_under(&placed(&body(s, id)).unwrap(), &m).unwrap();
        let glows = |f: u32| decode_face_attr(m.attr(f)).unwrap().self_illumination.is_some();
        [true, false].map(|on| (0..m.faces()).filter(|f| glows(*f) == on).map(|f| of[f as usize].unwrap()).collect())
    };
    let ([on, off], [still, others]) = (areas(&cut), areas(&pulled));
    assert!(on.len() == 2 && on.is_disjoint(&off) && still == on && others == off && state(&pulled, id) == DRAWN);
    // Pulled out, the walls have what the area has, and the rest hasn't.
    let top = face_at(&mesh(&s, id), [0.0, 20.0, 10.0]);
    let out = then(&s, &format!(r#"{{"op":"pushPull","args":[{id},{{"faces":[{top}]}},{{"distance":4}}]}}"#));
    assert!(lit(&out, id).iter().all(|p| p[2] > 10.0) && lit(&out, id).contains(&[0.0, 20.0, 14.0]), "{:?}", lit(&out, id));

    // A texture that was laid by hand stays on its place of the area.
    let own = then(&s, &format!(r#"{{"op":"transformUV","args":[[{{"part":{id}}}],{{"scale":[1.7,0.6]}}]}}"#));
    let uv = |s: &State, face: Vec3, at: Vec3| {
        let m = mesh(s, id);
        let c = m.corners(face_at(&m, face)).find(|c| distance(m.shape.pos.view().at(*c), &at) < 1e-6).unwrap_or_else(|| panic!("no corner at {at:?}"));
        m.uv.at(c)
    };
    let (a, b) = (uv(&own, [0.0, 20.0, 10.0], TOP[1]), uv(&own, [0.0, 20.0, 10.0], TOP[2]));
    let parted = then(&own, &format!(r#"{{"op":"loopCut","args":[{id},{{"near":[8,20,10]}},{{"at":0.25}}]}}"#));
    let m = mesh(&parted, id);
    let at = m.shape.pos.view().iter().find(|p| p[0] == 8.0 && p[2] == 10.0 && p[1] > 0.0 && p[1] < 40.0).copied().unwrap();
    let t = at[1] / 40.0;
    for f in (0..m.faces()).filter(|f| m.shape.pos.view().iter_of(m.corners(*f)).all(|p| p[2] == 10.0)) {
        for c in m.corners(f).filter(|c| *m.shape.pos.view().at(*c) == at) {
            assert!((0..2).all(|k| (m.uv.at(c)[k] - (a[k] + (b[k] - a[k]) * t)).abs() < 1e-5), "{:?} {a:?} {b:?}", m.uv.at(c));
        }
    }

    // The default tiles keep their size, on what is flat and on what bends.
    let (plain, id) = ship(&hull());
    assert!(stretch(&plain, id) < 0.01 && stretch(&then(&plain, &move_points(id, &TOP[2..], &up(5.0))), id) < 0.01);
    let (bent, id) = ship(&smooth_hull());
    let points: Vec<Vec3> = (16..24).map(|k| smooth_hull().points[k].at).collect();
    // A ring half as large again: stretched with it, a tile there would be half as large again too. A new skin that bends both ways has some stretch, and it gets no worse.
    let wide = [1.5, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.5, 0.0, 0.0, 0.0, 0.0, 1.0];
    let (was, now) = (stretch(&bent, id), stretch(&then(&bent, &move_points(id, &points, &wide)), id));
    assert!(now < was + 0.01, "{was} {now}");
}

#[test]
fn a_window_in_a_body_is_cut_again() {
    let (s, id) = ship(&box_of([-10.0, -20.0, -6.0], [10.0, 20.0, 20.0]));
    let room = r#"[{"op":"makeRoom","args":[{"seen":{"kind":"pieces","pieces":[{"id":"p1","outline":[{"at":[-9.5,-8]},{"at":[6,-8]},{"at":[6,8]},{"at":[-9.5,8]}],"floor":{"z":0,"x":0,"y":0},"ceiling":{"z":10,"x":0,"y":0}}]},"frame":[1,0,0,0,0,1,0,0,0,0,1,0,0,0,0,1]},{"name":"Cabin"}]}]"#;
    let s = after(&s, edits_of(room)).unwrap_or_else(|e| panic!("{}", e.message));
    let key = s.companion().rooms.as_ref().unwrap().rooms.iter().next().unwrap().0.to_string();
    let window = format!(
        r#"[{{"op":"addRoomLink","args":[{{"kind":"window","from":"{key}","to":"outside","at":[0,0,1,-9.75,1,0,0,0,0,1,0,3,0,0,0,1],"outline":[{{"at":[-1.5,0]}},{{"at":[1.5,0]}},{{"at":[1.5,3]}},{{"at":[-1.5,3]}}]}}]}}]"#
    );
    let s = after(&s, edits_of(&window)).unwrap_or_else(|e| panic!("{}", e.message));
    let holes = |s: &State| crate::geometry::voids::open_edges(&mesh(s, id)).len();
    assert!(holes(&s) > 0 && state(&s, id) == DRAWN);
    // Taller by ten feet, and its port side a little further out: the window stays where the room is, in the new skin.
    let top = [[-10.0, -20.0, 20.0], [10.0, -20.0, 20.0], [10.0, 20.0, 20.0], [-10.0, 20.0, 20.0]];
    let port = [[-10.0, -20.0, -6.0], [-10.0, 20.0, -6.0], [-10.0, 20.0, 30.0], [-10.0, -20.0, 30.0]];
    let now = then(&then(&s, &move_points(id, &top, &up(10.0))), &move_points(id, &port, &translation(&[-0.2, 0.0, 0.0])));
    assert!(now.companion().rooms.as_ref().unwrap().links.values().all(|l| l.gap.is_none()));
    assert_eq!((holes(&now), state(&now, id)), (holes(&s), DRAWN));
    assert!(corners(&now, id).iter().any(|p| (p[0] + 10.2).abs() < 1e-6 && (p[2] - 3.0).abs() < 1e-3 && p[1].abs() < 2.0), "no hole at the window");
    let whole = crate::interior::cuts::whole_of(&now, id).unwrap().unwrap();
    assert!((signed_volume(&whole) - 20.2 * 36.0 * 40.0).abs() < 1e-3);
}

fn is_mirror_of(a: &Arc<Mesh>, b: &Mesh) -> bool {
    one_surface(&transform_faces(a, &scaling(&[-1.0, 1.0, 1.0])).unwrap(), b)
}

#[test]
fn the_other_side_follows() {
    let pod = box_of([12.0, 0.0, 0.0], [16.0, 20.0, 3.0]);
    let (s, id) = with_body(&empty_ship().unwrap(), &pod, r#"{"bothSides":true}"#);
    let ids: Vec<PartId> = s.design().parts.iter().map(|p| p.id).collect();
    let port = *ids.iter().find(|x| **x != id).unwrap();
    assert!(ids.len() == 2 && is_mirror_of(&mesh(&s, id), &mesh(&s, port)));
    // Whichever is changed, and by a tool that parts areas too. One record is for both.
    for one in [id, port] {
        let x = if one == id { 1.0 } else { -1.0 };
        let now = then(&s, &format!(r#"{{"op":"loopCut","args":[{one},{{"near":[{},10,3]}},{{"at":0.5}}]}}"#, 16.0 * x));
        let ring: Vec<Vec3> = [[16.0 * x, 10.0, 3.0], [12.0 * x, 10.0, 3.0]].to_vec();
        let now = then(&now, &move_points(one, &ring, &up(1.0)));
        assert!(is_mirror_of(&mesh(&now, id), &mesh(&now, port)) && corners(&now, id).iter().any(|p| (p[2] - 4.0).abs() < 1e-9));
        assert_eq!((state(&now, id), state(&now, port), now.companion().drawings.as_ref().unwrap().parts.len()), (DRAWN, DRAWN, 1));
        check_closed_solid("the pod", &mesh(&now, port), "it").unwrap();
    }
}

#[test]
fn one_changed_elsewhere_is_told_and_can_go_back() {
    let (s, id) = ship(&smooth_hull());
    let was = mesh(&s, id);
    // As another program does it: other faces, the same notes.
    let moved = {
        let p = body(&s, id).points[20].at;
        let mut c = crate::mesh::Columns::of(&was);
        let up: Vec<(u32, Vec3)> = (0..).zip(was.shape.pos.view().iter()).filter(|(_, q)| distance(q, &p) < 1e-9).map(|(k, q)| (k, add(q, &[0.0, 0.0, 0.5]))).collect();
        c.pos = was.shape.pos.set(up);
        c.finish(None)
    };
    let (d, _) = replace_geometry(s.design(), id, &moved, &ReplaceGeometryOpts::default()).unwrap();
    let elsewhere = State::new(d, s.companion().clone());
    assert_eq!((state(&s, id), state(&elsewhere, id)), (DRAWN, Some(FormState::ByHand)));
    // Its net isn't touched by the tools until the user says which of the two holds.
    let p = body(&s, id).points[0].at;
    let by_faces = then(&elsewhere, &move_points(id, &[p], &up(0.1)));
    assert_eq!(body(&by_faces, id), body(&s, id));
    let done = sent(&elsewhere, &format!(r#"{{"op":"redraw","args":[{id}]}}"#)).unwrap();
    assert!(done.told.notes.iter().any(|n| n.contains("changed elsewhere")), "{:?}", done.told.notes);
    assert_eq!(state(&done.state, id), DRAWN);
    assert!(one_surface(&mesh(&done.state, id), &was));
    // Of one that is as its net has it, it does nothing. Paint is no change of shape.
    assert!(Arc::ptr_eq(then(&s, &format!(r#"{{"op":"redraw","args":[{id}]}}"#)).design(), s.design()));
    assert_eq!(state(&glow(&s, id, p), id), DRAWN);
}

#[test]
fn a_plain_box_stands_and_a_bent_one_stays_standing() {
    let (s, big) = ship(&hull());
    let (s, small) = with_body(&s, &box_of([-2.0, 10.0, 10.0], [2.0, 14.0, 12.0]), "{}");
    let on = |s: &State| stands_on_form(s.design(), s.companion(), big).unwrap().parts;
    let set = |s: &State| s.companion().drawings.as_ref().unwrap().stands_on.get(&small).copied();
    assert_eq!((on(&s), set(&s)), (vec![small], None));
    // The larger one stands on nothing of the two.
    assert!(stands_on_form(s.design(), s.companion(), small).unwrap().parts.is_empty());
    let raised = then(&s, &move_points(big, &TOP, &up(3.0)));
    let low = |s: &State| corners(s, small).iter().map(|p| p[2]).fold(f64::MAX, f64::min);
    assert!((low(&raised) - 13.0).abs() < 1e-9 && state(&raised, small) == DRAWN);
    // An edge of it bent: from now on it is set to stand there, and goes along as it did.
    let bent = then(&raised, &format!(r#"{{"op":"setLines","args":[{small},{{"edges":[{{"a":[-2,10,15],"b":[2,10,15]}}]}},{{"handles":[[0,0,1],[0,0,1]]}}]}}"#));
    assert_eq!((set(&bent), on(&bent), state(&bent, small)), (Some(StandsOn::Form(big)), vec![small], DRAWN));
    let again = then(&bent, &move_points(big, &TOP.map(|p| [p[0], p[1], 13.0]), &up(1.0)));
    assert!((low(&again) - 14.0).abs() < 1e-9 && state(&again, small) == DRAWN);
    // One that was bent before it came there stands on nothing by itself.
    let mut round = box_of([4.0, 20.0, 10.0], [6.0, 22.0, 11.0]);
    round.lines[4].handles = Some([[0.0, 0.0, 0.5]; 2]);
    let (other, id) = with_body(&s, &round, "{}");
    assert!(!on(&other).contains(&id));
}

#[test]
fn two_shapes_of_like_size_carry_neither() {
    let (s, one) = ship(&box_of([0.0, 0.0, 0.0], [4.0, 4.0, 4.0]));
    let (s, two) = with_body(&s, &box_of([0.0, 0.0, 4.0], [4.0, 4.0, 8.0]), "{}");
    let (s, long) = with_body(&s, &box_of([4.0, 0.0, 0.0], [20.0, 4.0, 4.0]), "{}");
    for id in [one, two, long] {
        assert!(stands_on_form(s.design(), s.companion(), id).unwrap().parts.is_empty(), "part {id}");
    }
    // By hand it does.
    let set = then(&s, &format!(r#"{{"op":"setStandsOn","args":[{two},{one}]}}"#));
    assert_eq!(stands_on_form(set.design(), set.companion(), one).unwrap().parts, [two]);
}

#[test]
fn an_area_that_was_bent_before_is_left_alone() {
    let ring: Vec<Vec3> = (0..5).map(|k| f64::from(k) * std::f64::consts::TAU / 5.0).map(|a| [6.0 * a.cos(), 6.0 * a.sin(), 0.0]).collect();
    let places: Vec<Vec3> = ring.iter().copied().chain(ring.iter().map(|p| [p[0], p[1], if p[0] > 5.0 { 6.0 } else { 4.0 }])).collect();
    let sides: Vec<[u32; 4]> = (0..5).map(|k| [k, (k + 1) % 5, (k + 1) % 5 + 5, k + 5]).collect();
    let mut all: Vec<&[u32]> = sides.iter().map(|r| &r[..]).collect();
    (all.push(&[4, 3, 2, 1, 0]), all.push(&[5, 6, 7, 8, 9]));
    let b = made(&places, &all, |_, _| true);
    let mut to = b.clone();
    to.points[2].at[2] = -1.0;
    let x = settled(&b, Changed::plain(to, vec![])).unwrap();
    // The floor was flat and bends now; the roof bent before.
    assert!(x.to.areas.iter().any(|a| a.id == area_of(&b, 6)) && x.to.areas.iter().all(|a| a.id != area_of(&b, 5)));
}

#[test]
fn a_bevel_wears_what_is_beside_it() {
    let (s, id) = ship(&hull());
    let s = [[0.0, 20.0, 10.0], [8.0, 20.0, 5.0]].iter().fold(s, |s, p| glow(&s, id, *p));
    let now = then(&s, &format!(r#"{{"op":"bevelEdges","args":[{id},{{"edges":[{{"near":[8,20,10]}}]}},{{"width":1}}]}}"#));
    let m = mesh(&now, id);
    let strip = face_at(&m, [7.5, 20.0, 9.5]);
    assert!(decode_face_attr(m.attr(strip)).unwrap().self_illumination.is_some());
}

#[test]
fn a_strip_across_a_ring_that_is_pulled_out_stays_on_the_skin() {
    let (s, id) = ship(&hull());
    let s = then(&s, &format!(r#"{{"op":"loopCut","args":[{id},{{"near":[8,20,10]}},{{"at":0.5}}]}}"#));
    let (s, line) = with_part(&s, &flat(&[[8.02, 2.0, 5.0], [8.02, 38.0, 5.0], [8.02, 38.0, 5.1], [8.02, 2.0, 5.1]]));
    let now = then(&s, &move_points(id, &[[8.0, 20.0, 0.0], [8.0, 20.0, 10.0]], &translation(&[4.0, 0.0, 0.0])));
    let (skin, m) = (Lies::on(&mesh(&now, id)), mesh(&now, line));
    assert!(m.faces() > 4);
    for t in m.shape.pos.view().tris() {
        for w in [[1.0, 0.0, 0.0], [0.5, 0.5, 0.0], [0.0, 0.5, 0.5], [0.5, 0.0, 0.5], [0.33, 0.33, 0.34]] {
            let p: Vec3 = std::array::from_fn(|k| w[0] * t[0][k] + w[1] * t[1][k] + w[2] * t[2][k]);
            let on = skin.near(&p, None, 1.0).unwrap();
            let high = crate::vec3::dot(&sub(&p, &on.at), &on.normal);
            assert!((0.005..0.035).contains(&high), "{high} over the skin at {p:?}");
        }
    }
    // Moved flat, it keeps its faces.
    let flat_move = then(&s, &move_points(id, &TOP, &up(3.0)));
    assert_eq!(mesh(&flat_move, line).corners_len(), mesh(&s, line).corners_len());
}

#[test]
fn a_change_of_one_side_alone_is_told() {
    let (s, id) = with_body(&empty_ship().unwrap(), &hull(), "{}");
    let s = then(&s, &move_points(id, &[TOP[1]], &up(1.0)));
    let plane = r#"[{"part":ID,"axis":"x","at":0,"keep":"positive"}]"#.replace("ID", &id.to_string());
    let done = |p: Vec3| sent(&s, &format!(r#"{{"op":"withSymmetry","args":[{plane},[{}]]}}"#, move_points(id, &[p], &up(1.0)))).unwrap().told.notes;
    assert!(done([8.0, 0.0, 11.0]).iter().any(|n| n.contains("this side alone")));
    assert!(!done(TOP[2]).iter().any(|n| n.contains("this side alone")));
}

#[test]
fn a_tool_that_cannot_keep_the_lines_says_so() {
    let (s, id) = ship(&smooth_hull());
    let (s, other) = with_body(&s, &hull(), "{}");
    let done = sent(&s, &format!(r#"{{"op":"subdivideParts","args":[[{id}]]}}"#)).unwrap();
    assert!(drawing_of(done.state.companion(), id).is_none() && drawing_of(done.state.companion(), other).is_some());
    let told: Vec<&String> = done.told.notes.iter().filter(|n| n.contains("Undo brings them back")).collect();
    assert!(told.len() == 1 && told[0].contains("Subdivide") && told[0].contains("curved"), "{:?}", done.told.notes);
    // One within the net's reach keeps it.
    assert!(drawing_of(then(&s, &move_points(id, &[body(&s, id).points[0].at], &up(0.1))).companion(), id).is_some());
}

#[test]
fn a_body_read_from_the_page_is_the_one_that_was_kept() {
    let b = smooth_hull();
    let read = BodyDrawing::from_value(&write_drawing(&Drawing::Body(b.clone())), "it").unwrap();
    assert_eq!(read, b);
    let c = with_drawing(&crate::companion::empty_companion(), PartId(1), Some(Drawing::Body(b.clone()))).unwrap();
    assert_eq!(drawing_of(&c, PartId(1)).unwrap().body(), Some(b));
}

// ------------------------------------------------------------------ made by the rules of another build

/// Its bent lines in two steps each, as rules that divide them more coarsely would have it.
fn coarse(b: &BodyDrawing) -> BodyDrawing {
    let mut b = b.clone();
    b.lines.iter_mut().for_each(|l| l.steps = Some(2));
    b
}
/// The ship as a build with such rules saved it: the faces are theirs, and the record says nothing of steps.
#[track_caller]
fn by_other_rules(s: &State, id: PartId) -> State {
    let mut b = kept(s, id);
    b.lines.iter_mut().for_each(|l| l.steps = None);
    let c = with_drawing(s.companion(), id, Some(Drawing::Body(b))).unwrap();
    saved(&State::new(s.design().clone(), c))
}
/// Written and read again.
fn saved(s: &State) -> State {
    State::new(s.design().clone(), read_companion(&write_companion(s.companion(), None), &Default::default()).companion)
}
/// Whether the part is as today's rules make its net, which has no cuts.
fn by_todays_rules(s: &State, id: PartId) -> bool {
    one_surface(&mesh(s, id), &skin(&placed(&body(s, id)).unwrap()).unwrap().faces)
}
/// The areas that glow.
fn lit_areas(s: &State, id: PartId) -> HashSet<u32> {
    let m = mesh(s, id);
    let of = areas_under(&placed(&body(s, id)).unwrap(), &m).unwrap();
    (0..m.faces()).filter(|f| decode_face_attr(m.attr(*f)).unwrap().self_illumination.is_some()).filter_map(|f| of[f as usize]).collect()
}

#[test]
fn a_body_made_by_other_rules_is_a_body_still() {
    let (s, id) = ship(&coarse(&smooth_hull()));
    let s = by_other_rules(&s, id);
    assert!(!by_todays_rules(&s, id));
    assert_eq!(state(&s, id), DRAWN);
    // Moved, turned over and stretched whole, and copied, it is one too.
    let across = [-1.2, 0.0, 0.0, 30.0, 0.0, 0.0, -1.0, 5.0, 0.0, 0.7, 0.0, 2.0, 0.0, 0.0, 0.0, 1.0];
    let moved = saved(&then(&s, &format!(r#"{{"op":"transformParts","args":[[{id}],{across:?}]}}"#)));
    assert!(!by_todays_rules(&moved, id));
    assert_eq!(state(&moved, id), DRAWN);
    // Of two that are linked too, whichever has the record, and both are changed by either.
    let pod = rings(8, &[[0.0, 3.0, 2.0], [8.0, 5.0, 3.0], [16.0, 2.0, 2.0]]);
    let mut pod = coarse(&pod);
    pod.points.iter_mut().for_each(|p| p.at[0] += 20.0);
    let (two, one) = with_body(&empty_ship().unwrap(), &pod, r#"{"bothSides":true}"#);
    let holder = *two.companion().drawings.as_ref().unwrap().parts.keys().next().unwrap();
    let two = by_other_rules(&two, holder);
    let ids: Vec<PartId> = two.design().parts.iter().map(|p| p.id).collect();
    assert!(ids.len() == 2 && ids.contains(&one) && ids.iter().all(|id| state(&two, *id) == DRAWN && !by_todays_rules(&two, *id)));
    for id in &ids {
        let p = placed(&body(&two, *id)).unwrap().points[10].at;
        let now = then(&two, &move_points(*id, &[p], &up(0.5)));
        assert!(ids.iter().all(|id| state(&now, *id) == DRAWN && by_todays_rules(&now, *id)));
    }
    // What changes no face leaves the faces as they are.
    let plain = then(&s, &format!(r#"{{"op":"setBody","args":[{id},{{"plainLines":true}}]}}"#));
    assert!(Arc::ptr_eq(plain.design(), s.design()) && state(&saved(&plain), id) == DRAWN);

    // One that somebody changed elsewhere says so, and gets its paint back with its shape.
    let s = glow(&s, id, [0.0, 10.0, 5.0]);
    let (was, lights) = (mesh(&s, id), lit(&s, id).len());
    let mut c = crate::mesh::Columns::of(&was);
    let p = body(&s, id).points[20].at;
    c.pos = was.shape.pos.set((0..).zip(was.shape.pos.view().iter()).filter(|(_, q)| distance(q, &p) < 1e-9).map(|(k, q)| (k, add(q, &[0.0, 0.0, 0.05]))).collect::<Vec<_>>());
    let (d, _) = replace_geometry(s.design(), id, &c.finish(None), &ReplaceGeometryOpts::default()).unwrap();
    let elsewhere = State::new(d, s.companion().clone());
    assert!(lights > 0);
    assert_eq!((state(&s, id), state(&elsewhere, id)), (DRAWN, Some(FormState::ByHand)));
    let back = then(&elsewhere, &format!(r#"{{"op":"redraw","args":[{id}]}}"#));
    assert!(state(&back, id) == DRAWN && by_todays_rules(&back, id) && !lit(&back, id).is_empty());
}

#[test]
fn one_made_by_other_rules_changes_with_all_that_is_on_it() {
    let (s, id) = ship(&coarse(&smooth_hull()));
    let s = by_other_rules(&s, id);
    // An area that glows, all of it, far from the change and beside it.
    let b = body(&s, id);
    let net = Net::of(&b).unwrap();
    let [near, far] = [area_of(&b, 8 + 1), area_of(&b, 32 + 1)];
    let s = [near, far].iter().fold(s.clone(), |s, a| {
        (0..3).flat_map(|i| (0..3).map(move |j| [f64::from(i) * 0.4 + 0.1, f64::from(j) * 0.4 + 0.1])).fold(s, |s, uv| glow(&s, id, spot_on(&net, *a, uv).unwrap().at))
    });
    // The faces can be picked, each as the area it is of.
    let m = mesh(&s, id);
    let sel = |f: u32| MeshElements::FaceSelector(FaceSelector::Faces { faces: vec![f] });
    assert!((0..m.faces()).all(|f| picked(&s, id, &net, &sel(f)).is_ok()));
    // A strip a hair over the old faces, on each of the two areas.
    let old = Lies::on(&m);
    let mut s = s;
    let mut strips = vec![];
    for a in [near, far] {
        let over = [[0.3, 0.3], [0.5, 0.3], [0.5, 0.5]].map(|uv| {
            let on = old.near(&spot_on(&net, a, uv).unwrap().at, None, 1.0).unwrap();
            add(&on.at, &scale(&on.normal, 0.02))
        });
        let (now, line) = with_part(&s, &flat(&over));
        (s, strips) = (now, [strips, vec![line]].concat());
    }
    let ring: Vec<Vec3> = (16..24).map(|k| b.points[k].at).collect();
    let now = then(&s, &move_points(id, &ring, &up(1.0)));
    assert!(state(&saved(&now), id) == DRAWN && by_todays_rules(&now, id));
    assert!(lit_areas(&now, id).is_superset(&[near, far].into()), "{:?}", lit_areas(&now, id));
    // As much of it glows as did.
    let size = |s: &State| -> f64 {
        let m = mesh(s, id);
        let glows = (0..m.faces()).filter(|f| decode_face_attr(m.attr(*f)).unwrap().self_illumination.is_some());
        glows.flat_map(|f| m.tris(f)).map(|t| { let [a, b, c] = m.shape.pos.view().tri(t); length(&cross(&sub(b, a), &sub(c, a))) / 2.0 }).sum()
    };
    assert!((size(&now) / size(&s) - 1.0).abs() < 0.25, "{} {}", size(&s), size(&now));
    let skin = Lies::on(&mesh(&now, id));
    for (line, name) in strips.iter().zip(["near", "far"]) {
        for p in corners(&now, *line) {
            let on = skin.near(&p, None, 1.0).unwrap();
            let high = crate::vec3::dot(&sub(&p, &on.at), &on.normal);
            assert!((0.005..0.05).contains(&high), "{name}: {high} over the skin at {p:?}");
        }
    }
}

#[test]
fn a_cut_in_one_made_by_other_rules_stays_open() {
    let by = |s: &State, id: PartId, with: &BodyDrawing| {
        let (s, cutter) = with_body(s, with, "{}");
        then(&s, &format!(r#"{{"op":"cutPart","args":[{id},{{"part":{cutter}}},{{"mode":"pocket","keepCutter":false}}]}}"#))
    };
    let well = |y: f64| box_of([-1.0, y, 3.0], [1.0, y + 4.0, 9.0]);
    let (s, id) = ship(&coarse(&smooth_hull()));
    // Cut before it was saved, and once more after that.
    let s = by_other_rules(&by(&s, id, &well(12.0)), id);
    assert_eq!(state(&s, id), DRAWN);
    // A cut goes along with the skin over it, so its floor may go a little up or down.
    let floor = |s: &State, y: f64| lit(s, id).iter().filter(|p| (p[2] - 3.0).abs() < 0.25 && (p[1] - y).abs() < 2.0).count();
    let s = by(&glow(&s, id, [0.0, 14.0, 3.0]), id, &well(20.0));
    let s = saved(&s);
    assert_eq!((state(&s, id), body(&s, id).steps.len(), floor(&s, 14.0)), (DRAWN, 2, 1));
    let now = then(&s, &move_points(id, &[body(&s, id).points[2].at], &up(-0.5)));
    assert_eq!((state(&saved(&now), id), body(&now, id).steps.len()), (DRAWN, 2));
    assert!(floor(&now, 14.0) > 0 && floor(&now, 22.0) == 0, "{:?}", lit(&now, id));
    check_closed_solid("the hull", &mesh(&now, id), "it").unwrap();
}
