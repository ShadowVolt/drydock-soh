// SPDX-License-Identifier: MIT
//! What takes its place from another part (uses.rs `follow_uses`): a console moved, turned and scaled, with a screen, a station and its
//! operator, a seat and a berth on it.

use super::following::with;
use crate::build::rooms::num_setting;
use super::kit::{also, at, door, made, room, says, ship};
use crate::build::rooms::group_text;
use crate::checks::geometry_checks::operator_loc;
use crate::format::part_types::ROOM_VOID;
use crate::format::parts::PartId;
use crate::model::edit::State;
use crate::model::mat4::{apply_point, multiply, Mat4};
use crate::model::settings::{setting_of, SettingValue};
use crate::vec3::{distance, Vec3};

const UP: Vec3 = [0.0, 0.0, 1.0];
/// The console: 4 ft long, 2 deep and 3 high, people before it at -y.
const CONSOLE: &str = r#"{"op":"addPartOfType","args":["Mesh",{"faces":{"shapes":[{"shape":"box","args":[[2,3,0],[6,5,3]]}]}},{},{"group":"Desk"}]}"#;

struct Desk {
    s: State,
    console: PartId,
    screen: PartId,
    station: PartId,
    seat: PartId,
    berth: PartId,
}

/// A cabin with the console, and on it a screen, a station with someone standing at it, a seat with no module, and that station's berth.
fn desk() -> Desk {
    let s = ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[made("box", "Cabin", [40.0, 30.0, 14.0], &at([0.0; 3]))]);
    let (s, console) = with(&s, CONSOLE);
    let on = |ty: &str, kind: &str, p: Vec3| format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"{kind}","type":"{ty}","at":{:?},"attachTo":{}}}]}}"#, door(p, [0.0, -1.0, 0.0], UP), console.0);
    let (s, screen) = with(&s, &on("StatusAlert", "screen", [5.0, 2.95, 2.5]));
    let (s, seat) = with(&s, &on("ConsoleEngineer", "seat", [3.0, 2.95, 1.5]));
    let (s, station) = with(&s, &format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"seat","type":"StationNavigator","place":{{"at":[5,-0.6,0],"facing":[0,1,0],"posture":"Stand"}},"attachTo":{}}}]}}"#, console.0));
    let (s, berth) = with(&s, &format!(r#"{{"op":"berthHere","args":[{}]}}"#, station.0));
    Desk { s, console, screen, station, seat, berth }
}

/// The corners of a part, and where its operator is.
fn points(s: &State, id: PartId) -> Vec<Vec3> {
    let p = s.design().parts.held(id).unwrap();
    p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).chain(operator_loc(p).unwrap()).collect()
}

fn operator(s: &State, id: PartId) -> Vec3 {
    operator_loc(s.design().parts.held(id).unwrap()).unwrap().unwrap()
}

fn transform(s: &State, id: PartId, m: &Mat4) -> State {
    also(s, &format!(r#"{{"op":"transformParts","args":[[{}],{m:?}]}}"#, id.0))
}

/// The farthest any point of a part is from where `m` takes it.
fn off(a: &State, b: &State, id: PartId, m: &Mat4) -> f64 {
    let (x, y) = (points(a, id), points(b, id));
    assert_eq!(x.len(), y.len());
    x.iter().zip(&y).map(|(p, q)| distance(&apply_point(m, p), q)).fold(0.0, f64::max)
}

/// Tied to none it would read as no air.
#[test]
fn a_life_support_display_put_in_a_room_shows_that_rooms_air() {
    let s = ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[made("box", "Cabin", [40.0, 30.0, 14.0], &at([0.0; 3]))]);
    let (s, display) = with(&s, &format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"screen","type":"StatusLifeSupport","at":{:?}}}]}}"#, door([5.0, 2.95, 2.5], [0.0, -1.0, 0.0], UP)));
    let Some(SettingValue::Num(tie)) = setting_of(s.design().parts.held(display).unwrap(), "assoc_part").cloned() else { panic!("no tie") };
    let to = s.design().parts.held(PartId(tie as u16)).unwrap();
    assert_eq!((to.ty, group_text(to)), (ROOM_VOID, "Cabin".to_owned()));
}

#[test]
fn what_is_on_a_console_moves_and_turns_with_it() {
    let k = desk();
    assert_eq!(operator(&k.s, k.station), [5.0, -0.6, 0.0]);
    let all = [k.console, k.screen, k.station, k.seat, k.berth];
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let turn: Mat4 = [c, -s, 0.0, 1.0, s, c, 0.0, 2.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
    for m in [at([3.0, -4.0, 0.0]), turn] {
        let now = transform(&k.s, k.console, &m);
        for id in all {
            assert!(off(&k.s, &now, id, &m) < 1e-9, "part {id} is {} ft off", off(&k.s, &now, id, &m));
        }
        assert_eq!(room(&now, "Cabin").uses, room(&k.s, "Cabin").uses, "each has the same place on the console");
    }
    // Forty moves round and back again: nothing drifts.
    let mut now = k.s.clone();
    for i in 0..40 {
        now = transform(&now, k.console, &at(if i % 2 == 0 { [3.0, -4.0, 0.0] } else { [-3.0, 4.0, 0.0] }));
    }
    assert!(all.iter().all(|id| off(&k.s, &now, *id, &at([0.0; 3])) < 1e-9));

    // The screen moved by itself has another place on the console, and keeps that one from then on.
    let (alone, by) = (at([-1.0, 0.0, 0.3]), at([3.0, -4.0, 0.0]));
    let then = transform(&transform(&k.s, k.screen, &alone), k.console, &by);
    assert!(off(&k.s, &then, k.screen, &multiply(&by, &alone)) < 1e-9 && off(&k.s, &then, k.station, &by) < 1e-9);
}

/// A scale about a point.
fn scaled(by: Vec3, about: Vec3) -> Mat4 {
    let t: Vec3 = std::array::from_fn(|k| about[k] * (1.0 - by[k]));
    [by[0], 0.0, 0.0, t[0], 0.0, by[1], 0.0, t[1], 0.0, 0.0, by[2], t[2], 0.0, 0.0, 0.0, 1.0]
}

#[test]
fn what_is_on_a_console_keeps_its_size_and_its_spot_when_that_is_scaled() {
    let k = desk();
    // Half as long again about its middle, x = 4: a foot from the middle becomes a foot and a half.
    let wide = transform(&k.s, k.console, &scaled([1.5, 1.0, 1.0], [4.0, 4.0, 0.0]));
    for (id, by) in [(k.screen, 0.5), (k.station, 0.5), (k.berth, 0.5), (k.seat, -0.5)] {
        assert!(off(&k.s, &wide, id, &at([by, 0.0, 0.0])) < 1e-9, "part {id}");
    }
    // Half as high again: the screen at 2.5 ft goes up to 3.75; whoever stands at the station, or wakes there, is still on the floor.
    let high = transform(&k.s, k.console, &scaled([1.0, 1.0, 1.5], [4.0, 4.0, 0.0]));
    assert!(off(&k.s, &high, k.screen, &at([0.0, 0.0, 1.25])) < 1e-9);
    let (was, is) = (operator(&k.s, k.station), operator(&high, k.station));
    assert!(distance(&was, &is) < 1e-9, "the operator went from {was:?} to {is:?}");
    assert!(off(&k.s, &high, k.berth, &at([0.0; 3])) < 1e-9, "the berth left the floor");
    // And back: all of it is where it was.
    let back = transform(&high, k.console, &scaled([1.0, 1.0, 1.0 / 1.5], [4.0, 4.0, 0.0]));
    for id in [k.screen, k.station, k.seat, k.berth] {
        assert!(off(&k.s, &back, id, &at([0.0; 3])) < 1e-9, "part {id} is {} ft off", off(&k.s, &back, id, &at([0.0; 3])));
    }
}

#[test]
fn a_console_deleted_leaves_what_was_on_it_and_one_by_a_wall_takes_it_along() {
    let k = desk();
    let (gone, _) = says(&k.s, &format!(r#"{{"op":"deletePart","args":[{}]}}"#, k.console.0)).unwrap();
    for id in [k.screen, k.station, k.seat, k.berth] {
        assert!(off(&k.s, &gone, id, &at([0.0; 3])) == 0.0);
    }
    assert_eq!(room(&gone, "Cabin").uses.iter().map(|u| (u.part, u.to)).collect::<Vec<_>>(), [(k.berth, k.station)]);

    // The wall at y = 15 pulled in to a foot behind the console takes it along when it goes on, and all that is on it, though the
    // operator stands 6 ft from that wall.
    let near = also(&k.s, r#"{"op":"resizeRoom","args":["$Cabin","p1.2",-9.5]}"#);
    assert!(off(&k.s, &near, k.console, &at([0.0; 3])) == 0.0);
    let went = also(&near, r#"{"op":"resizeRoom","args":["$Cabin","p1.2",2]}"#);
    for id in [k.console, k.screen, k.station, k.seat, k.berth] {
        assert!(off(&near, &went, id, &at([0.0, 2.0, 0.0])) < 1e-9, "part {id} is {} ft off", off(&near, &went, id, &at([0.0, 2.0, 0.0])));
    }
}

#[test]
fn a_service_panel_put_in_a_room_is_tied_to_the_one_station_it_can_serve() {
    let s = ship([-60.0, -60.0, -20.0], [60.0, 60.0, 40.0], &[made("box", "Cabin", [40.0, 30.0, 14.0], &at([0.0; 3]))]);
    let add = |ty: &str, kind: &str, x: f64| format!(r#"{{"op":"addUse","args":["$Cabin",{{"kind":"{kind}","type":"{ty}","at":{:?}}}]}}"#, door([x, 2.95, 2.5], [0.0, -1.0, 0.0], UP));
    let tie = |s: &State, id: PartId| num_setting(s.design().parts.held(id).unwrap(), "assoc_part");
    let (s, first) = with(&s, &add("ConsoleFireControl", "seat", 3.0));
    let (s, one) = with(&s, &add("PanelWeapon", "screen", 7.0));
    assert_eq!(tie(&s, one), Some(f64::from(first.0)));
    let (s, _) = with(&s, &add("ConsoleFireControl", "seat", 11.0));
    let (s, two) = with(&s, &add("PanelWeapon", "screen", 15.0));
    assert_eq!(tie(&s, two), Some(0.0));
}
