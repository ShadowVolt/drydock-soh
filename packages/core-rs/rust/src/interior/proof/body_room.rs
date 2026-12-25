// SPDX-License-Identifier: MIT
//! A room whose space is a body (interior/body_room.rs).

use super::crew::{sent, LAY};
use super::curves::all_round;
use super::joints::{facing, joint, standing};
use super::room_edits::{is_sound, key, made, named, part, then};
use super::rooms::{at, hull, rect, room};
use super::{bytes, edits_of};
use crate::api::hand_edits::hand_edits;
use crate::build::body::shapes::shape_body;
use crate::checks::diagnostics_pathing::{explain_route, pathing_diagnostics};
use crate::companion::body::BodyDrawing;
use crate::companion::{OwnedJob, RoomRecord, Space};
use crate::companion::index::{read_companion, write_companion};
use crate::format::parts::PartId;
use crate::geometry::movement::height_above_floor;
use crate::geometry::state::flight_state;
use crate::geometry::rasterise::mesh_tris;
use crate::interior::body_room::{grab_body, net_of_room, take_body};
use crate::interior::checks_curves::patch_problems;
use crate::interior::hands::{GrabAsk, Held};
use crate::interior::work::Work;
use crate::mesh::Mesh;
use crate::model::args::FromValue;
use crate::model::edit::{read_list, run_list, Budget, Command, Cx, State};
use crate::vec3::{add, cross, distance, length, scale, sub, Vec3};
use crate::wire::Value;
use std::sync::Arc;

const SHAPE: &str = r#"{"op":"roomToBody","args":["@Cabin"]}"#;

fn ship(more: &[String]) -> State {
    let mut all = vec![hull("[-60,-50,-20]", "[60,50,50]")];
    all.extend_from_slice(more);
    made(&all)
}

/// 12 by 16 by 10 ft, its floor's corner at the origin.
fn cabin() -> State {
    ship(&[room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)])])
}

fn by_key(s: &State, edit: &str) -> String {
    edit.replace("@Cabin", &key(s, "Cabin"))
}

fn shaped(s: &State) -> State {
    then(s, &by_key(s, SHAPE))
}

fn net(s: &State) -> BodyDrawing {
    net_of_room(s.design(), &named(s, "Cabin")).unwrap().expect("a net")
}

fn walls(s: &State) -> PartId {
    part(&named(s, "Cabin"), OwnedJob::Surfaces)
}

fn faces(s: &State, id: PartId) -> Arc<Mesh> {
    s.design().parts.held(id).unwrap().meshes().next().unwrap().clone()
}

/// The area all of whose points have this coordinate.
fn area_at(b: &BodyDrawing, k: usize, x: f64) -> u32 {
    let on = |p: &u32| b.points.iter().any(|q| q.id == *p && (crate::model::mat4::apply_point(&b.frame, &q.at)[k] - x).abs() < 1e-6);
    b.areas.iter().find(|a| a.ring.iter().all(on)).unwrap_or_else(|| panic!("no area at {x}")).id
}

fn stands(s: &State, p: Vec3) -> bool {
    height_above_floor(s.design(), &[p[0], p[1], p[2] + 2.96], flight_state(), Some(&[0.0, 0.0, 1.0])).is_ok_and(|h| (h - 2.96).abs() < 0.3)
}

fn refused(s: &State, edit: &str) -> String {
    let e = read_list(edits_of(&format!("[{}]", by_key(s, edit))), &mut Budget::default()).unwrap().remove(0);
    Command::one(e).run(s, &mut Cx::default()).err().unwrap_or_else(|| panic!("{edit} was taken")).message
}

fn body_of(r: &RoomRecord) -> Arc<BodyDrawing> {
    if let Space::Body(b) = &r.seen { b.clone() } else { panic!("no body") }
}

#[test]
fn a_box_as_a_net() {
    let s = cabin();
    let b = net(&s);
    assert_eq!((b.points.len(), b.lines.len(), b.areas.len()), (8, 12, 6));
    assert!(b.lines.iter().all(|l| l.straight && l.hard && l.handles.is_none()));
    let (was, id) = (faces(&s, walls(&s)), walls(&s));
    let after = shaped(&s);
    assert_eq!(walls(&after), id, "the part keeps its number");
    let now = faces(&after, id);
    let all = |m: &Mesh| -> Vec<(Vec3, Vec3, [f64; 2])> { (0..m.corners_len() as u32).map(|c| (*m.shape.pos.view().at(c), *m.nrm.view().at(c), m.uv.at(c))).collect() };
    assert_eq!(all(&was), all(&now));
    is_sound("a box as a body", &after);
}

#[test]
fn of_pieces_and_of_a_run() {
    // Two level ones side by side, and one a step higher.
    let pieces = [rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0), rect("p2", [12.0, 0.0, 20.0, 16.0], 0.0, 10.0), rect("p3", [0.0, 16.0, 20.0, 24.0], 2.0, 10.0)];
    let b = net(&ship(&[room("Cabin", &at(0.0, 0.0, 0.0), &pieces)]));
    // Two floors and the step between them, one ceiling, and four walls, as those beside each other in one plane are one.
    assert_eq!(b.areas.len(), 8, "{b:?}");
    let run = r#"{"op":"addCorridor","args":[{"run":{"start":[0,0,0],"legs":[{"id":"l1","to":[20,0,0]},{"id":"l2","to":[30,10,0],"bulge":0.41421356237309503},{"id":"l3","to":[30,40,6]}],"closed":false,"width":6,"height":8},"name":"Cabin"}]}"#;
    let b = net(&ship(&[run.to_owned()]));
    // A ring of four at each end of a leg: what a quarter turn is cut into is one curve.
    assert_eq!((b.points.len(), b.areas.len()), (16, 14));
    assert_eq!(b.lines.iter().filter(|l| !l.straight).count(), 4);
}

#[test]
fn a_round_room_has_four_curves_round() {
    let edit = r#"{"op":"makeRoom","args":[{"starter":"round","size":[20,20,10]},{"name":"Cabin"}]}"#;
    let b = net(&ship(&[edit.to_owned()]));
    assert_eq!((b.points.len(), b.areas.len()), (8, 6));
    assert_eq!(b.lines.iter().filter(|l| !l.straight).count(), 8);
    // On the circle all the way, within 2 cm.
    let s = crate::build::body::skin::skin(&b).unwrap();
    let middle = [0, 1].map(|k| b.points.iter().map(|p| p.at[k]).sum::<f64>() / 8.0);
    assert!(s.faces.shape.pos.view().iter().all(|p| ((p[0] - middle[0]).hypot(p[1] - middle[1]) - 10.0).abs() < 0.07));
}

#[test]
fn what_stays() {
    let s = ship(&[
        room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)]),
        room("Hall", &at(0.0, -21.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 20.0], 0.0, 10.0)]),
        room("Store", &at(13.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 10.0, 16.0], 0.0, 10.0)]),
        joint("opening", "Cabin", "Hall", &facing([0.0, 1.0], [6.0, 0.0, 0.0]), &standing(4.0, 7.0)),
        joint("opening", "Cabin", "Store", &facing([-1.0, 0.0], [12.0, 8.0, 0.0]), &standing(4.0, 7.0)),
        r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[5,14,9.2],[7,15.8,10]]}]}},{},{"group":"Lamp"}]}"#.to_owned(),
    ]);
    let id = walls(&s);
    let painted = then(&s, &format!(r#"{{"op":"setFaceAttributes","args":[{id},[0],{{"paint":{{"spec":1,"a":65535,"r":51400,"g":7710,"b":7710,"pad":0}}}}]}}"#));
    let was = named(&painted, "Cabin");
    let after = shaped(&painted);
    let r = named(&after, "Cabin");
    assert_eq!((&r.name, r.frame, r.crew, r.light.len()), (&was.name, was.frame, was.crew, 1));
    assert_eq!((&r.light[0].group, r.light[0].light), (&was.light[0].group, was.light[0].light));
    let paint = |s: &State| { let m = faces(s, walls(s)); (0..m.faces()).filter(|f| m.attr(*f) != m.attr(m.faces() - 1)).count() };
    assert!(paint(&after) > 0, "the paint is there");
    let gaps = |s: &State| s.companion().rooms.as_ref().unwrap().links.values().filter(|l| l.gap.is_some()).count();
    assert_eq!(gaps(&after), 0);
    is_sound("two openings", &after);
    // The wall to the hall goes 2 ft into it: the opening goes along, and so nothing is left behind.
    let wall = area_at(&net(&after), 1, 16.0);
    let lamp = after.design().parts.iter().find(|p| p.header.group.as_ref().is_some_and(|g| String::from_utf16_lossy(g) == "Lamp")).unwrap().id;
    let low = |s: &State| faces(s, lamp).shape.pos.view().iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let moved = then(&after, &format!(r#"{{"op":"moveElements","args":[{id},{{"areas":[{wall}]}},[1,0,0,0,0,1,0,2,0,0,1,0,0,0,0,1]]}}"#));
    assert!((low(&moved) - low(&after) - 2.0).abs() < 1e-6, "what hangs on the wall goes along");
    assert_eq!(gaps(&moved), 0);
    assert!(paint(&moved) > 0);
}

#[test]
fn tools_work_on_it() {
    let s = shaped(&cabin());
    let id = walls(&s);
    let b = net(&s);
    let (wall, top) = (area_at(&b, 1, 16.0), area_at(&b, 2, 10.0));
    let edits = [
        format!(r#"{{"op":"moveElements","args":[{id},{{"areas":[{top}]}},[1,0,0,0,0,1,0,0,0,0,1,2,0,0,0,1]]}}"#),
        format!(r#"{{"op":"pushPull","args":[{id},{{"areas":[{wall}]}},{{"distance":-3}}]}}"#),
        format!(r#"{{"op":"loopCut","args":[{id},{{"near":[0,8,0]}},{{"at":0.5}}]}}"#),
        format!(r#"{{"op":"bevelEdges","args":[{id},{{"edges":[{{"near":[0,16,5]}}]}},{{"width":1}}]}}"#),
        format!(r#"{{"op":"inset","args":[{id},{{"areas":[{wall}]}},{{"width":1}}]}}"#),
        format!(r#"{{"op":"setLines","args":[{id},{{"edges":[{{"a":[0,16,10],"b":[12,16,10]}}]}},{{"handles":[[4,0,1],[-4,0,1]]}}]}}"#),
        format!(r#"{{"op":"setAreas","args":[{id},{{"areas":{:?}}},{{"shape":"smooth","round":0.2}}]}}"#, b.areas.iter().map(|a| a.id).filter(|a| *a != area_at(&b, 2, 0.0)).collect::<Vec<_>>()),
    ];
    for e in edits {
        let after = then(&s, &e);
        assert_ne!(body_of(&named(&after, "Cabin")), body_of(&named(&s, "Cabin")), "{e}");
        assert_eq!(walls(&after), id, "{e}");
        let walked = part(&named(&after, "Cabin"), OwnedJob::Walked);
        assert!(after.design().parts.held(walked).is_some(), "{e}");
        assert!(stands(&after, [6.0, 8.0, 0.0]), "{e}: nobody stands on the floor");
        is_sound(&e, &after);
    }
}

#[test]
fn a_cut_takes_from_the_walls() {
    let s = then(&shaped(&cabin()), r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[4,14,0],[8,20,8]]}]}},{},{"group":"Block"}]}"#);
    let (id, by) = (walls(&s), s.design().parts.iter().map(|p| p.id).max().unwrap());
    let after = then(&s, &format!(r#"{{"op":"cutPart","args":[{id},{{"part":{by}}},{{"mode":"pocket"}}]}}"#));
    assert!(after.design().parts.held(by).is_none());
    assert_eq!(body_of(&named(&after, "Cabin")).steps.len(), 1);
    let far = faces(&after, id).shape.pos.view().iter().map(|p| p[1]).fold(0.0, f64::max);
    assert!((far - 20.0).abs() < 1e-6, "the room is larger by the cutter, to {far}");
    assert!(refused(&s, &format!(r#"{{"op":"cutPart","args":[{id},{{"part":{by}}},{{"mode":"intersect"}}]}}"#)).contains("is a room"));
}

#[test]
fn walked_follows() {
    let s = shaped(&cabin());
    let wall = area_at(&net(&s), 0, 12.0);
    let id = walls(&s);
    let after = then(&s, &format!(r#"{{"op":"pushPull","args":[{id},{{"areas":[{wall}]}},{{"distance":-8}}]}}"#));
    for x in [2.0, 8.0, 14.0, 18.0] {
        assert!(stands(&after, [x, 8.0, 0.0]), "at {x}");
    }
    assert!(!stands(&s, [14.0, 8.0, 0.0]));
}

#[test]
fn turned_and_upside_down() {
    // On its side, and upside down: people stand by the down there.
    for (frame, floor, up) in [("[1,0,0,0,0,-1,0,0,0,0,-1,20,0,0,0,1]", [6.0, -8.0, 20.0], [0.0, 0.0, -1.0]), ("[0,0,1,0,0,1,0,0,-1,0,0,0,0,0,0,1]", [0.0, 8.0, -6.0], [1.0, 0.0, 0.0])] {
        let s = shaped(&ship(&[room("Cabin", frame, &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)])]));
        let middle: Vec3 = std::array::from_fn(|k| floor[k] + 2.96 * up[k]);
        let h = height_above_floor(s.design(), &middle, flight_state(), Some(&up)).unwrap();
        assert!((h - 2.96).abs() < 0.3, "{frame}: {h}");
        is_sound(frame, &s);
    }
}

#[test]
fn hands_on_a_body() {
    let s = shaped(&cabin());
    let (k, r) = (key(&s, "Cabin"), named(&s, "Cabin"));
    let ask = |json: &str| {
        let ask = GrabAsk::from_value(&edits_of(&format!("[{json}]"))[0], "ask").unwrap();
        grab_body(s.design(), &k.as_str().into(), &r, &ask).unwrap()
    };
    let wall = ask(r#"{"at":[6,16,5],"toward":[0,-1,0],"nearFt":0.5}"#).expect("a wall");
    assert_eq!((wall.held, distance(&wall.out, &[0.0, 1.0, 0.0]) < 1e-9), (Held::Wall, true));
    assert_eq!(ask(r#"{"at":[6,8,0],"toward":[0,0,1],"nearFt":0.5}"#).unwrap().held, Held::Floor);
    let edge = ask(r#"{"at":[6,15.8,0],"toward":[0,0,1],"nearFt":0.5}"#).unwrap();
    assert_eq!((edge.held, edge.of.to_string().starts_with('n')), (Held::Edge, true));
    let grab = |of: &str, held: &str| format!(r#"{{"held":"{held}","room":"@Cabin","of":"{of}","at":[6,16,5],"out":[0,1,0],"up":[0,0,1],"stretch":[-6,6],"lines":[],"found":false,"whole":true}}"#);
    let pulled = then(&s, &by_key(&s, &format!(r#"{{"op":"pullRoom","args":[{},{{"by":[0,3,0]}}]}}"#, grab(&wall.of.to_string(), "wall"))));
    assert_eq!(area_at(&net(&pulled), 1, 19.0), area_at(&net(&s), 1, 16.0));
    for to in [r#"{"bendDeg":[30,0]}"#, r#"{"turnDeg":30}"#] {
        assert!(refused(&s, &format!(r#"{{"op":"pullRoom","args":[{},{to}]}}"#, grab(&wall.of.to_string(), "wall"))).contains("no path"));
    }
}

#[test]
fn a_second_time_changes_nothing() {
    let s = shaped(&cabin());
    assert_eq!(bytes(&shaped(&s)).unwrap(), bytes(&s).unwrap());
}

#[test]
fn an_older_reader() {
    // A later kind of space, as a body is to a Drydock from before: the rooms are kept as they were read, and written back.
    let s = shaped(&cabin());
    let text = write_companion(s.companion(), None);
    assert_eq!(write_companion(&read_companion(&text, &Default::default()).companion, None), text);
    let later = text.replace("\"kind\":\"body\"", "\"kind\":\"later\"").replace("\"kind\": \"body\"", "\"kind\": \"later\"");
    assert_ne!(later, text);
    assert!(write_companion(&read_companion(&later, &Default::default()).companion, None).contains("later"));
}

// ------------------------------------------------------------------ cut on both sides

/// 12 by 16 by 10 ft about the ship's middle, a body that is kept alike on both sides.
fn alike() -> State {
    let s = shaped(&ship(&[room("Cabin", &at(-6.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)])]));
    then(&s, &format!(r#"{{"op":"setLiveSymmetry","args":[{},{{"axis":"x","at":0,"keep":"positive"}}]}}"#, walls(&s)))
}

/// The room cut by a box, as the page sends it.
fn cut_by(s: &State, lo: Vec3, hi: Vec3, mode: &str) -> State {
    let edits = format!(r#"[{{"op":"cutPart","args":[{},{{"shapes":[{{"shape":"box","args":[{lo:?},{hi:?}]}}]}},{{"mode":"{mode}"}}]}}]"#, walls(s));
    let edits = hand_edits(edits_of(&edits), &s.companion().symmetry, &s.companion().links).unwrap();
    run_list(&read_list(edits, &mut Budget::default()).unwrap(), s, &mut Cx::default()).unwrap_or_else(|e| panic!("{lo:?} to {hi:?}: {}", e.message)).state
}

/// The least and the most of a coordinate over the room's walls, where `on` says so.
fn span(s: &State, k: usize, on: impl Fn(&Vec3) -> bool) -> [f64; 2] {
    faces(s, walls(s)).shape.pos.view().iter().filter(|p| on(p)).fold([f64::INFINITY, f64::NEG_INFINITY], |[l, h], p| [l.min(p[k]), h.max(p[k])])
}

fn is_span(got: [f64; 2], want: [f64; 2]) {
    assert!((0..2).all(|i| (got[i] - want[i]).abs() < 1e-6), "{got:?}, not {want:?}");
}

#[test]
fn with_symmetry_on_a_cut_is_on_both_sides() {
    let s = alike();
    let id = walls(&s);
    // Through one wall, from whichever side it is given.
    for x in [[3.0, 9.0], [-9.0, -3.0]] {
        let now = cut_by(&s, [x[0], 6.0, 2.0], [x[1], 10.0, 6.0], "pocket");
        assert_eq!((walls(&now), body_of(&named(&now, "Cabin")).steps.len()), (id, 1), "one cut, which opens as one");
        is_span(span(&now, 0, |_| true), [-9.0, 9.0]);
        assert!(now.companion().symmetry.get(&id).is_some(), "Symmetry is still on");
        is_sound("cut on both sides", &now);
        // It stays through a change of the walls.
        let top = area_at(&net(&now), 2, 10.0);
        let higher = then(&now, &format!(r#"{{"op":"moveElements","args":[{id},{{"areas":[{top}]}},[1,0,0,0,0,1,0,0,0,0,1,2,0,0,0,1]]}}"#));
        is_span(span(&higher, 0, |_| true), [-9.0, 9.0]);
    }
    // Something solid put into it stands on both sides as well.
    let posts = cut_by(&s, [2.0, 7.0, -1.0], [3.0, 8.0, 6.0], "union");
    is_span(span(&posts, 0, |p| p[1] > 6.9 && p[1] < 8.1 && p[0].abs() < 5.0), [-3.0, 3.0]);
}

#[test]
fn symmetry_is_there_before_a_room_is_a_body() {
    // Turned on over a drawn room, as edit mode opens it; the first change makes it a body and is on both sides.
    let s = ship(&[room("Cabin", &at(-6.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)])]);
    let (id, wall) = (walls(&s), area_at(&net(&s), 0, 6.0));
    let s = then(&s, &format!(r#"{{"op":"setLiveSymmetry","args":[{id},{{"axis":"x","at":0,"keep":"positive"}}]}}"#));
    let pull = format!(r#"[{{"op":"moveElements","args":[{id},{{"areas":[{wall}]}},[1,0,0,3,0,1,0,0,0,0,1,0,0,0,0,1]]}}]"#);
    let mut edits = edits_of(&format!("[{}]", by_key(&s, SHAPE)));
    edits.extend(hand_edits(edits_of(&pull), &s.companion().symmetry, &s.companion().links).unwrap());
    let now = run_list(&read_list(edits, &mut Budget::default()).unwrap(), &s, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
    is_span(span(&now, 0, |_| true), [-9.0, 9.0]);
    assert!(now.companion().symmetry.get(&id).is_some());
    is_sound("a wall and the one across", &now);
}

#[test]
fn a_cutter_over_the_middle_is_made_alike() {
    let s = alike();
    // The side that is kept is the positive one. One that is alike already stays as it is, and one that only touches the middle counts by the side it is on.
    for (x, to) in [([-2.0, 3.0], 3.0), ([-4.0, 4.0], 4.0), ([0.0, 2.0], 2.0), ([-5.0, 0.0], 5.0)] {
        let now = cut_by(&s, [x[0], 14.0, 2.0], [x[1], 20.0, 6.0], "pocket");
        assert_eq!(body_of(&named(&now, "Cabin")).steps.len(), 1);
        is_span(span(&now, 0, |p| p[1] > 19.9), [-to, to]);
        is_sound("cut over the middle", &now);
    }
}

// ------------------------------------------------------------------ people all round

/// A body as a room has it: its areas face what it holds.
fn inward(mut b: BodyDrawing) -> BodyDrawing {
    for a in &mut b.areas {
        a.ring.reverse();
        a.inner = a.inner.map(|[p, q, r, s]| [s, r, q, p]);
    }
    b
}

/// What keeps people from standing at these places, each a place on the floor and its up.
fn faults_at(s: &State, places: &[(Vec3, Vec3)]) -> Vec<String> {
    let mut out = super::curves::stands(s, places, 11.0, 0.35).unwrap();
    out.extend(patch_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.title));
    out
}

#[test]
fn people_stand_all_round_in_a_ball() {
    const R: f64 = 26.2467;
    let s = ship(&[room("Cabin", &at(0.0, 0.0, 15.0), &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)])]);
    let down = r#"{"gravity":[{"mode":"on","down":{"kind":"point","at":[0,0,0],"to":"out"},"middle":"weightless","pieces":null,"turnDeg":15}]}"#;
    let ball = inward(shape_body("sphere", &[Value::List(vec![Value::Num(0.0); 3]), Value::Num(R)]).unwrap());
    let mut w = Work::begin(&s).unwrap();
    take_body(&mut w, &key(&s, "Cabin").as_str().into(), &ball).unwrap();
    let s = w.state();
    let s = then(&s, &by_key(&s, &format!(r#"{{"op":"setRoom","args":["@Cabin",{down}]}}"#)));
    assert_eq!(body_of(&named(&s, "Cabin")).areas.len(), 6);
    let places: Vec<(Vec3, Vec3)> = all_round(600).iter().map(|d| (add(&[0.0, 0.0, 15.0], &scale(d, R - 0.12)), scale(d, -1.0))).collect();
    assert_eq!(faults_at(&s, &places), Vec::<String>::new());
}

#[test]
fn people_stand_all_round_in_a_cylinder() {
    const R: f64 = 26.0;
    // Lying along y, so that its floor goes all round the axis.
    let edit = format!(r#"{{"op":"makeRoom","args":[{{"starter":"round","size":[{0},{0},40],"frame":[1,0,0,0,0,0,-1,20,0,1,0,15,0,0,0,1]}},{{"name":"Cabin","gravity":[{{"mode":"on","down":{{"kind":"line","at":[0,0,0],"along":[0,0,1],"to":"out"}},"middle":"weightless","pieces":null,"turnDeg":15}}]}}]}}"#, 2.0 * R);
    let s = shaped(&ship(&[edit]));
    let places: Vec<(Vec3, Vec3)> = (0..48)
        .flat_map(|i| {
            let a = (f64::from(i) + 0.31) * std::f64::consts::TAU / 48.0;
            let out = [a.cos(), 0.0, a.sin()];
            [-15.0, -6.0, 1.0, 9.0, 15.0].map(|y| ([out[0] * (R - 0.12), y, 15.0 + out[2] * (R - 0.12)], scale(&out, -1.0)))
        })
        .collect();
    assert_eq!(faults_at(&s, &places), Vec::<String>::new());
    // One of its lines pulled out: the floor there follows, and people stand on the rest as before.
    let b = net(&s);
    let end = area_at(&b, 1, 20.0);
    let longer = then(&s, &format!(r#"{{"op":"moveElements","args":[{},{{"areas":[{end}]}},[1,0,0,0,0,1,0,6,0,0,1,0,0,0,0,1]]}}"#, walls(&s)));
    let further: Vec<(Vec3, Vec3)> = places.iter().filter(|p| p.0[1] > 14.0).map(|(p, up)| ([p[0], p[1] + 6.0, p[2]], *up)).collect();
    assert_eq!(faults_at(&longer, &[places, further].concat()), Vec::<String>::new());
}

// ------------------------------------------------------------------ the crew, and a hallway

#[test]
fn crew_find_their_way() {
    // From the hall at one end to the store at the other, through a cabin that is a body.
    let s = shaped(&ship(&[
        room("Cabin", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)]),
        room("Hall", &at(0.0, -21.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 20.0], 0.0, 10.0)]),
        room("Store", &at(0.0, 17.0, 0.0), &[rect("p1", [0.0, 0.0, 12.0, 16.0], 0.0, 10.0)]),
        joint("opening", "Cabin", "Hall", &facing([0.0, 1.0], [6.0, 0.0, 0.0]), &standing(4.0, 7.0)),
        joint("opening", "Cabin", "Store", &facing([0.0, -1.0], [6.0, 16.0, 0.0]), &standing(4.0, 7.0)),
    ]));
    let places = [[6.0, -12.0, 1.7], [6.0, 4.0, 1.7], [6.0, 27.0, 1.7]];
    let walked = |s: &State, what: &str| {
        let s = sent(s, &[LAY.to_owned()]).unwrap_or_else(|e| panic!("{what}: {}", e.message));
        for a in &places {
            for b in places.iter().filter(|b| *b != a) {
                assert!(explain_route(s.design(), a, b, None).unwrap().ok, "{what}: no route from {a:?} to {b:?}");
            }
        }
        assert_eq!(pathing_diagnostics(s.design()).unwrap().iter().filter(|p| p.id == "path-through-solid").count(), 0, "{what}");
        explain_route(s.design(), &places[0], &places[2], None).unwrap().points
    };
    walked(&s, "as it was drawn");
    // A wall further out, and its floor with it.
    let id = walls(&s);
    let wall = area_at(&net(&s), 0, 12.0);
    let wide = then(&s, &format!(r#"{{"op":"pushPull","args":[{id},{{"areas":[{wall}]}},{{"distance":-6}}]}}"#));
    walked(&wide, "wider");
    // A pillar between the two openings: they go round it.
    let edit = format!(r#"{{"op":"cutPart","args":[{id},{{"shapes":[{{"shape":"box","args":[[4,7,-1],[8,10,8]]}}]}},{{"mode":"union"}}]}}"#);
    let points = walked(&then(&wide, &edit), "round a pillar");
    let inside = |p: &Vec3| p[0] > 4.0 && p[0] < 8.0 && p[1] > 7.0 && p[1] < 10.0;
    let through = points.windows(2).any(|w| (0..=40).any(|k| inside(&crate::vec3::lerp(&w[0], &w[1], f64::from(k) / 40.0))));
    assert!(!through, "{points:?}");
}

/// How many square feet of the room's walls lie at `y`.
fn wall_at(s: &State, y: f64) -> f64 {
    let m = faces(s, walls(s));
    let flat: Vec<[Vec3; 3]> = mesh_tris(&m).filter(|t| t.iter().all(|p| (p[1] - y).abs() < 0.01)).collect();
    flat.iter().map(|t| length(&cross(&sub(&t[1], &t[0]), &sub(&t[2], &t[0]))) / 2.0).sum()
}

#[test]
fn a_hallway_takes_a_whole_wall() {
    let hallway = r#"{"op":"addCorridor","args":[{"run":{"start":[6,16,0],"legs":[{"id":"l1","to":[6,46,0]}],"closed":false,"width":12,"height":10},"name":"Way"}]}"#;
    let open = |s: &State, what: &str| {
        let links = s.companion().rooms.as_ref().unwrap().links.clone();
        assert_eq!(links.len(), 1, "{what}");
        assert!(links.values().all(|l| l.gap.is_none()), "{what}: {:?}", links.values().map(|l| l.gap.clone()).collect::<Vec<_>>());
        assert!(wall_at(s, 16.0) < 1e-6, "{what}: {} square feet of the wall are left", wall_at(s, 16.0));
        is_sound(what, s);
    };
    // Joined to a body, and to a drawn room that becomes one after.
    let one = then(&shaped(&cabin()), hallway);
    open(&one, "joined to a body");
    open(&shaped(&then(&cabin(), hallway)), "a body after it");
    // Made again by a change elsewhere, and by one of its own rim: the opening is as high as the lower of the two.
    let id = walls(&one);
    let b = net(&one);
    let moved = |area: u32, by: Vec3| then(&one, &format!(r#"{{"op":"moveElements","args":[{id},{{"areas":[{area}]}},[1,0,0,{},0,1,0,{},0,0,1,{},0,0,0,1]]}}"#, by[0], by[1], by[2]));
    open(&moved(area_at(&b, 1, 0.0), [0.0, -3.0, 0.0]), "the wall across moved");
    let higher = moved(area_at(&b, 2, 10.0), [0.0, 0.0, 2.0]);
    assert!(higher.companion().rooms.as_ref().unwrap().links.values().all(|l| l.gap.is_none()));
    assert!((wall_at(&higher, 16.0) - 24.0).abs() < 0.1, "wall over the opening: {}", wall_at(&higher, 16.0));
}
