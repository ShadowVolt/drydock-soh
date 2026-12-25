// SPDX-License-Identifier: MIT
//! A station with its desk, its seat and its module in one step (interior/working_place.rs).

use super::kit::{also, at, door, made, room, says, ship};
use crate::build::rooms::{group_text, num_setting};
use crate::checks::data::cid::SENSOR_MODULE;
use crate::checks::geometry_checks::operator_loc;
use crate::checks::operators::SEAT_HEIGHT_FT;
use crate::format::part_types::{MESH, STATION_COMMAND, STATION_TRANSPORTER};
use crate::format::parts::PartId;
use crate::interior::extent::part_bounds;
use crate::model::edit::State;
use crate::vec3::{Bounds, Vec3};

const UP: Vec3 = [0.0, 0.0, 1.0];
/// The wall's inner face is at y = 15, and what is on it looks to -y.
const ON_WALL: Vec3 = [5.0, 14.95, 4.0];

fn cabin() -> State {
    ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[made("box", "Cabin", [40.0, 30.0, 14.0], &at([0.0; 3]))])
}

fn place(ty: &str, p: Vec3, more: &str) -> String {
    format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"station","type":"{ty}","at":{:?}{more}}}]}}"#, door(p, [0.0, -1.0, 0.0], UP))
}

/// The station and the blocks an edit brought, the blocks in the order they were made in.
fn new_ones(was: &State, now: &State) -> (PartId, Vec<PartId>) {
    let new: Vec<_> = now.design().parts.iter().filter(|p| was.design().parts.held(p.id).is_none()).collect();
    let mut blocks: Vec<PartId> = new.iter().filter(|p| p.ty == MESH).map(|p| p.id).collect();
    blocks.sort_unstable();
    (new.iter().find(|p| (STATION_COMMAND..=STATION_TRANSPORTER).contains(&p.ty)).unwrap().id, blocks)
}

fn bounds(s: &State, id: PartId) -> Bounds {
    part_bounds(s.design().parts.held(id).unwrap()).unwrap()
}

fn operator(s: &State, id: PartId) -> Vec3 {
    operator_loc(s.design().parts.held(id).unwrap()).unwrap().unwrap()
}

#[test]
fn a_sensor_station_on_a_wall_comes_with_all_it_needs() {
    let s = cabin();
    let now = also(&s, &place("StationSensor", ON_WALL, &format!(r#","desk":"block","seat":"block","module":{SENSOR_MODULE}"#)));
    let (station, blocks) = new_ones(&s, &now);
    let [desk, seat] = blocks[..] else { panic!("{blocks:?}") };
    assert_eq!(num_setting(now.design().parts.held(station).unwrap(), "module"), Some(f64::from(SENSOR_MODULE)));
    // The desk stands on the floor, against the wall, a meter wide, under the screen and no higher than a desk is.
    let d = bounds(&now, desk);
    assert!(d.min[2].abs() < 1e-3 && d.max[2] > 2.0 && d.max[2] < 2.6 && d.max[1] < 15.001 && d.max[1] > 14.9, "{d:?}");
    assert!((d.max[0] - d.min[0] - 3.281).abs() < 0.01 && ((d.max[0] + d.min[0]) / 2.0 - 5.0).abs() < 1e-3, "{d:?}");
    // The seat goes from the floor to their hips, and doesn't reach the desk.
    let (o, b) = (operator(&now, station), bounds(&now, seat));
    assert!((o[2] - SEAT_HEIGHT_FT).abs() < 1e-3 && (b.max[2] - o[2]).abs() < 1e-3 && b.min[2].abs() < 1e-3, "{b:?} under {o:?}");
    assert!(b.max[1] < d.min[1] && ((b.min[1] + b.max[1]) / 2.0 - o[1]).abs() < 1e-3, "{b:?} before {d:?}");
    // All of it is the room's, in the group its light has, and the station hangs on the desk.
    let r = room(&now, "Cabin");
    assert!([station, desk, seat].iter().all(|id| r.belongs.add.contains(id)));
    assert!([desk, seat].iter().all(|id| group_text(now.design().parts.held(*id).unwrap()) == r.light[0].group.to_string()));
    assert_eq!(r.uses.iter().map(|u| (u.part, u.to)).collect::<Vec<_>>(), [(station, desk)]);
    // Each is free afterward: the seat goes alone, and the desk takes the station along.
    let shift = |id: PartId| format!(r#"{{"op":"transformParts","args":[[{}],{:?}]}}"#, id.0, at([2.0, 0.0, 0.0]));
    let alone = also(&now, &shift(seat));
    assert_eq!((operator(&alone, station), bounds(&alone, desk).min), (o, d.min));
    let along = operator(&also(&now, &shift(desk)), station);
    assert!((along[0] - o[0] - 2.0).abs() < 1e-6 && (along[1] - o[1]).abs() < 1e-6);
}

#[test]
fn a_station_in_the_middle_of_a_floor_has_its_desk_on_both_sides_of_the_screen() {
    let s = cabin();
    let now = also(&s, &place("StationHelm", [0.0, 0.0, 3.5], r#","desk":"block","seat":"block""#));
    let (_, blocks) = new_ones(&s, &now);
    let d = bounds(&now, blocks[0]);
    assert!((d.max[1] - 0.656).abs() < 0.01 && (d.min[1] + 1.312).abs() < 0.01, "{d:?}");
}

#[test]
fn what_doesnt_fit_a_working_place_is_refused() {
    let s = cabin();
    let why = |edit: &str| says(&s, edit).err().unwrap_or_else(|| panic!("{edit} was done"));
    // Whoever works at a medic station stands.
    assert!(why(&place("StationMedic", ON_WALL, r#","seat":"block""#)).contains("stands"));
    assert!(why(&place("StationHelm", ON_WALL, &format!(r#","module":{SENSOR_MODULE}"#))).contains("holds no module"));
    assert!(why(&format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"screen","type":"StatusAlert","at":{:?},"desk":"block"}}]}}"#, door(ON_WALL, [0.0, -1.0, 0.0], UP))).contains("station alone"));
    // A desk of the user's own takes the place of Drydock's.
    let (with, desk) = super::following::with(&s, r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[3,13,0],[7,15,3]]}]}}]}"#);
    assert!(says(&with, &place("StationHelm", ON_WALL, &format!(r#","desk":"block","attachTo":{}"#, desk.0))).is_err());
}

#[test]
fn a_fire_control_station_says_what_keeps_the_ship_from_launching() {
    let s = cabin();
    let (now, told) = says(&s, &place("StationFireControl", ON_WALL, r#","desk":"block","seat":"block""#)).unwrap();
    assert!(told.iter().any(|n| n.contains("can't launch until it has a weapon")), "{told:?}");
    assert_eq!(new_ones(&s, &now).1.len(), 2);
    // Without a desk, a seat or a module it is what it always was, and says what it always did.
    let (plain, told) = says(&s, &place("StationFireControl", ON_WALL, "")).unwrap();
    assert!(new_ones(&s, &plain).1.is_empty() && !told.iter().any(|n| n.contains("launch")), "{told:?}");
}

/// A closed ring about the ship's z, 40 ft round its middle line, walked on its rim: up is toward the axis, another way at each place.
fn ring() -> State {
    let down = r#"{"kind":"line","at":[0,0,0],"along":[0,0,1],"to":"out"}"#;
    let made = format!(r#"{{"op":"makeRoom","args":[{{"seen":{{"kind":"run","run":{{"start":[40,0,0],"legs":[{{"id":"l1","to":[-40,0,0],"bulge":1}},{{"id":"l2","to":[40,0,0],"bulge":1}}],"closed":true,"width":12,"height":10,"down":{down}}}}}}},{{"name":"Cabin","gravity":[{{"mode":"on","down":{down},"middle":"nobody","pieces":null}}]}}]}}"#);
    ship([-70.0, -70.0, -30.0], [70.0, 70.0, 30.0], &[made])
}

/// On the rim, on the flank and on the far side of a ring: who works there sits a seat's height over the floor by the up there, and the seat and the desk stand on that floor.
#[test]
fn a_working_place_in_a_ring_stands_by_the_up_there() {
    use crate::interior::arrange::{room_sides, up_at};
    use crate::interior::contact::hit;
    use crate::vec3::{add_scaled, cross, dot, scale};
    let s = ring();
    let r = room(&s, "Cabin");
    let floor: Vec<_> = room_sides(&r).unwrap().into_iter().filter(|x| x.side == "floor").flat_map(|x| x.tris).collect();
    for deg in [7.0_f64, 97.0, 200.0] {
        let out = [deg.to_radians().cos(), deg.to_radians().sin(), 0.0];
        let up = scale(&out, -1.0);
        let under = hit(&floor, &scale(&out, 36.0), &out).unwrap().at;
        // Its screen looks along the ring.
        let look = cross(&[0.0, 0.0, 1.0], &out);
        let at = door(add_scaled(&under, &up, 3.5), look, up);
        let now = also(&s, &format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"station","type":"StationHelm","at":{at:?},"desk":"block","seat":"block"}}]}}"#));
        let (station, blocks) = new_ones(&s, &now);
        assert_eq!(blocks.len(), 2, "{deg}");
        let o = operator(&now, station);
        let there = up_at(now.design(), now.companion(), Some(&super::following::key(&now, "Cabin")), &o).unwrap();
        let below = hit(&floor, &o, &scale(&there, -1.0)).unwrap().at;
        assert!((crate::vec3::distance(&o, &below) - SEAT_HEIGHT_FT).abs() < 0.05, "{deg}: {o:?} over {below:?}");
        // Before the screen, on the side it looks to.
        assert!(dot(&crate::vec3::sub(&o, &under), &look) > 1.5, "{deg}");
        // Neither block hangs over the floor.
        for b in blocks {
            let p = now.design().parts.held(b).unwrap();
            let low = p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).map(|q| dot(&q, &there)).fold(f64::INFINITY, f64::min);
            assert!(low < dot(&below, &there) + 0.05, "{deg}: {low}");
        }
        // Nothing is wrong with where they sit, by the up there.
        let wrong: Vec<_> = crate::checks::operators::operator_notes(now.design()).unwrap().into_iter().filter(|n| ["operator-no-seat", "operator-seated-at-floor", "operator-below-screen"].contains(&&*n.id)).map(|n| n.id).collect();
        assert!(wrong.is_empty(), "{deg}: {wrong:?}");
    }
}

/// Upside down: the floor is over the ship's, and so is all that stands on it.
#[test]
fn a_working_place_stands_in_a_room_upside_down() {
    let turned = [1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, -1.0, 14.0, 0.0, 0.0, 0.0, 1.0];
    let s = ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[made("box", "Cabin", [40.0, 30.0, 14.0], &turned)]);
    let at = door([0.0, 0.0, 10.5], [0.0, -1.0, 0.0], [0.0, 0.0, -1.0]);
    let now = also(&s, &format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"station","type":"StationHelm","at":{at:?},"desk":"block","seat":"block"}}]}}"#));
    let (station, blocks) = new_ones(&s, &now);
    assert!((operator(&now, station)[2] - (14.0 - SEAT_HEIGHT_FT)).abs() < 1e-3);
    assert!(blocks.iter().all(|b| (bounds(&now, *b).max[2] - 14.0).abs() < 1e-3));
}
