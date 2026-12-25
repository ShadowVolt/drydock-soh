// SPDX-License-Identifier: MIT
//! The crew's ways over the whole ship: on foot and by lift, one door or lift set by itself, when
//! new crew paths are refused, and a path through a door crew have to open.

use super::crew::{berth, joint, named, path, ship, station, steps, with, LAY};
use super::joints::{stop_west, IDENTITY};
use super::kit::says;
use super::rooms::{at, hull, rect, room};
use super::sound;
use crate::checks::diagnostics_pathing::{explain_route, pathing_diagnostics, RouteLegKind};
use crate::companion::{DesignState, DoorIs, OwnedJob, RoomLinkKind, StatesApart, Text};
use crate::format::part_types::{BARRIER, PATH_WALK};
use crate::format::parts::PartId;
use crate::geometry::paths::path_segment_ends;
use crate::geometry::state::flight_state;
use crate::interior::paths::path_score;
use crate::interior::routes::{lift_dependents, route_in_ship, ShipRoute, GameTakes};
use crate::model::edit::State;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::DOOR_OPEN;
use crate::vec3::Vec3;

const BED: Vec3 = [4.0, 5.0, 1.0];
const DESK: Vec3 = [8.0, -4.0, 13.0];

/// A bunk room under a control room. A lift beside them, for crew or not; and behind a door on each deck a well with a ladder.
fn two_decks(lift: Option<bool>, well: bool) -> State {
    let o = at(0.0, 0.0, 0.0);
    let one = |x0: f64, x1: f64, z: f64| [rect("p1", [x0, -8.0, x1, 8.0], z, z + 10.0)];
    let mut all = vec![hull("[-20,-20,-6]", "[60,20,34]"), room("Bunks", &o, &one(0.0, 16.0, 0.0)), room("Control", &o, &one(0.0, 16.0, 12.0))];
    if well {
        all.extend([
            room("Well", &o, &one(16.5, 40.0, 0.0)),
            room("Landing", &o, &one(16.5, 40.0, 12.0)),
            joint("door", "Well", "Bunks", [1.0, 0.0], [16.5, 0.0, 0.0], 4.0, 7.5),
            joint("door", "Landing", "Control", [1.0, 0.0], [16.5, 0.0, 12.0], 4.0, 7.5),
            steps("ladder", ("Well", [34.0, -1.5, 0.0]), ("Landing", [34.0, 1.5, 12.0])),
        ]);
    }
    if let Some(crew) = lift {
        let mut up = IDENTITY;
        up[11] = 12.0;
        let stop = |of: &str, name: &str, m| stop_west(of, m, 0.0, 0.0, 0.0).replacen('{', &format!(r#"{{"name":"{name}","#), 1);
        all.push(format!(r#"{{"op":"addLiftLink","args":[{{"name":"Dumbwaiter","crew":{crew},"stops":[{},{}]}}]}}"#, stop("Bunks", "Low", &IDENTITY), stop("Control", "High", &up)));
    }
    all.extend([berth("Bunks", [BED[0], BED[1], 0.0]), station("Control", [DESK[0], DESK[1], 12.0]), LAY.to_owned()]);
    ship(&all)
}

fn way(s: &State, state: Option<&DesignState>) -> ShipRoute {
    route_in_ship(s.design(), s.companion(), &BED, &DESK, state).unwrap()
}

/// The state in flight with some doors and lifts set by themselves, for someone who can't unlock a door: one who can goes through.
fn apart(doors: &[(PartId, DoorIs)], lifts: &[(PartId, &str)]) -> DesignState {
    let mut a = StatesApart { doors: Default::default(), lifts: Default::default() };
    for (id, is) in doors {
        a.doors.insert(*id, *is);
    }
    for (id, at) in lifts {
        a.lifts.insert(*id, Text::from(*at));
    }
    DesignState { apart: Some(a.kept()), can_unlock_doors: false, ..*flight_state() }
}

#[test]
fn crew_walk_where_they_can_and_the_lift_the_game_takes_is_named() {
    let s = two_decks(Some(true), true);
    let r = way(&s, None);
    assert!(r.walk.ok && r.walk.legs.iter().all(|l| l.kind != RouteLegKind::Lift));
    assert!(r.walk.legs.iter().any(|l| l.kind == RouteLegKind::Ladder));
    // Two doors and a ladder are more segments than one lift between two doors.
    assert_eq!(r.game_takes, Some(GameTakes::Lift));
    assert_eq!(r.lifts.iter().map(|l| l.1.to_string()).collect::<Vec<_>>(), ["Dumbwaiter"]);
    assert!(r.notes.iter().any(|n| n.starts_with("There is a way on foot") && n.contains("Dumbwaiter")), "{:?}", r.notes);
    // Nobody depends on the lift while there is a ladder.
    assert_eq!(lift_dependents(s.design()).unwrap().len(), 0);

    // The lift stands at the other stop: they wait for it. At this one they don't.
    let lift = r.lifts[0].0;
    let waits = |at: &str| way(&s, Some(&apart(&[], &[(lift, at)]))).notes.iter().any(|n| n.contains("stands at High") && n.contains("wait"));
    assert_eq!((waits("High"), waits("Low")), (true, false));

    // The door to the well locked: only the lift is left.
    let door = s.companion().rooms.as_ref().unwrap().links.values().find(|l| l.kind == RoomLinkKind::Door).and_then(|l| l.part).unwrap();
    let r = way(&s, Some(&apart(&[(door, DoorIs::Locked)], &[])));
    assert!(!r.walk.ok && r.with_lifts.is_some_and(|w| w.ok) && r.game_takes == Some(GameTakes::Lift));
}

#[test]
fn a_way_by_lift_alone_is_named_and_one_for_players_breaks_it() {
    let s = two_decks(Some(true), false);
    let r = way(&s, None);
    assert!(!r.walk.ok && r.with_lifts.as_ref().is_some_and(|w| w.ok) && r.players_only.is_none());
    assert_eq!((r.game_takes, r.notes), (Some(GameTakes::Lift), vec!["This way needs Dumbwaiter.".to_owned()]));
    let on = |s: &State| lift_dependents(s.design()).unwrap().into_iter().map(|x| (x.players, x.berths, x.stations)).collect::<Vec<_>>();
    assert_eq!(on(&s), [(false, 0.0, 1.0)], "the station over the berths");

    let s = two_decks(Some(false), false);
    let r = way(&s, None);
    assert!(!r.walk.ok && r.with_lifts.is_none() && r.game_takes.is_none());
    assert_eq!(r.players_only.as_ref().map(ToString::to_string), Some("Dumbwaiter".to_owned()));
    assert_eq!(on(&s), [(true, 0.0, 1.0)]);

    // On foot alone, with no lift at all.
    let r = way(&two_decks(None, true), None);
    assert!(r.walk.ok && r.with_lifts.is_none() && r.game_takes == Some(GameTakes::Walk) && r.notes.is_empty(), "{:?}", r.notes);
}

#[test]
fn a_room_for_players_breaks_a_way_and_a_long_way_is_said() {
    let o = at(0.0, 0.0, 0.0);
    let three = |crew: bool| {
        let vault = room("Vault", &o, &[rect("p1", [20.5, -8.0, 40.0, 8.0], 0.0, 10.0)]);
        ship(&[
            hull("[-10,-20,-6]", "[80,20,20]"),
            room("West", &o, &[rect("p1", [0.0, -8.0, 20.0, 8.0], 0.0, 10.0)]),
            if crew { vault } else { with(vault, r#""crew":false"#) },
            room("East", &o, &[rect("p1", [40.5, -8.0, 60.0, 8.0], 0.0, 10.0)]),
            joint("door", "Vault", "West", [1.0, 0.0], [20.5, 0.0, 0.0], 4.0, 7.5),
            joint("door", "East", "Vault", [1.0, 0.0], [40.5, 0.0, 0.0], 4.0, 7.5),
            berth("West", [4.0, 5.0, 0.0]),
            station("East", [54.0, 3.0, 0.0]),
            LAY.to_owned(),
        ])
    };
    let to = |s: &State| route_in_ship(s.design(), s.companion(), &[4.0, 5.0, 1.0], &[54.0, 3.0, 1.0], None).unwrap();
    assert!(to(&three(true)).walk.ok);
    let r = to(&three(false));
    assert!(!r.walk.ok);
    assert_eq!(r.players_only.map(|t| t.to_string()), Some("Vault".to_owned()));

    // 1,080 ft of promenade: over 1,000, which is said, and nothing is wrong with it.
    let s = ship(&[
        hull("[-10,-20,-6]", "[1110,20,20]"),
        room("Promenade", &o, &[rect("p1", [0.0, -6.0, 1100.0, 6.0], 0.0, 10.0)]),
        berth("Promenade", [10.0, 0.0, 0.0]),
        station("Promenade", [1090.0, 0.0, 0.0]),
        path([12.0, 0.0, 1.64], [1088.0, 0.0, 1.64]),
    ]);
    let r = route_in_ship(s.design(), s.companion(), &[10.0, 0.0, 1.0], &[1090.0, 0.0, 1.0], None).unwrap();
    assert!(r.walk.ok);
    assert_eq!(r.notes, ["This way is 329 m long."]);
}

/// A hall of 60 ft with a berth at its west end and a station at its east.
fn hall() -> Vec<String> {
    vec![
        hull("[-10,-20,-6]", "[70,20,20]"),
        room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, -8.0, 60.0, 8.0], 0.0, 10.0)]),
        berth("Hall", [5.0, 3.0, 0.0]),
        station("Hall", [52.0, -3.0, 0.0]),
    ]
}

fn wall(min: &str, max: &str) -> String {
    format!(r#"{{"op":"addPartOfType","args":["Barrier",{{"faces":{{"shapes":[{{"shape":"box","args":[{min},{max}]}}]}}}}]}}"#)
}

#[test]
fn new_paths_that_reach_less_are_refused_and_the_old_ones_stay() {
    let unreached = |s: &State| path_score(s.design(), s.companion(), None).unwrap().unreached;
    let s = ship(&[hall(), vec![LAY.to_owned()]].concat());
    assert_eq!(unreached(&s), 0.0);
    // A wall across the hall. The game asks no wall between two joints of a path that is there (AuScParts::RouteToNode), so the trip still
    // counts as reached; no new leg can be laid through it.
    let across = wall("[18,-9,-1]", "[18.5,9,11]");
    let walled = says(&s, &across).unwrap().0;
    assert_eq!(unreached(&walled), 0.0);
    // The check, the tested route and the score say the same of it: people come up against the wall.
    let stands = walled.design().parts.iter().find(|p| p.ty == BARRIER).unwrap().id;
    let stopped = |s: &State| (into_something(s), path_score(s.design(), s.companion(), None).unwrap().stopped, route_in_ship(s.design(), s.companion(), &[5.0, 3.0, 1.0], &[52.0, -3.0, 1.0], None).unwrap().runs_into);
    assert_eq!((stopped(&s), stopped(&walled)), ((0, 0.0, None), (1, 1.0, Some(stands))));
    for lay in [LAY, r#"{"op":"layCrewPaths","args":[{"replace":true}]}"#] {
        let why = match says(&walled, lay) {
            Err(why) => why,
            Ok((s, notes)) => panic!("{lay} was taken with {} unreached: {notes:?}, {:?}", unreached(&s), s.design().parts.iter().filter(|p| p.ty == PATH_WALK).map(|p| path_segment_ends(p).unwrap()).collect::<Vec<_>>()),
        };
        assert!(why.starts_with("new paths would leave 1 trip") && why.contains("Hall") && why.ends_with("Nothing was changed."), "{why}");
    }
    // With no paths there yet nothing is lost: they are laid, and what they don't reach is said.
    let (bare, notes) = says(&ship(&[hall(), vec![across]].concat()), LAY).unwrap();
    assert_eq!(unreached(&bare), 1.0);
    assert!(notes.iter().any(|n| n == "1 trip between berths and stations still can't be walked."), "{notes:?}");
}

#[test]
fn a_leg_through_a_door_crew_open_is_tied_to_it_a_locked_one_too() {
    let door = r#"{"op":"addDoor","args":[{"shapes":[{"shape":"box","args":[[30,-2,0],[30.5,2,8]]}]},{}]}"#;
    let s = ship(&[hall(), vec![wall("[30,-9,-1]", "[30.5,-2,11]"), wall("[30,2,-1]", "[30.5,9,11]"), wall("[30,-2,8]", "[30.5,2,11]"), door.to_owned()]].concat());
    assert_eq!(s.design().parts.iter().filter(|p| p.ty == BARRIER).count(), 3);
    let id = s.design().parts.iter().find(|p| p.ty == crate::format::part_types::DOOR).unwrap().id;
    let set = |what: &str| says(&s, &format!(r#"{{"op":"setPartSettings","args":[{},{{{what}}}]}}"#, id.0)).unwrap().0;
    let tied = |s: &State| -> Vec<Option<SettingValue>> {
        let own = named(s.companion(), "Hall").1.parts.iter().filter(|p| p.job == OwnedJob::Path).filter_map(|p| s.design().parts.held(p.part?)).collect::<Vec<_>>();
        assert!(!own.is_empty() && own.iter().all(|p| p.ty == PATH_WALK));
        own.iter().filter(|p| matches!(setting_of(p, "assoc_part"), Some(SettingValue::Num(n)) if *n == f64::from(id.0))).map(|p| setting_of(p, "assoc_state").cloned()).collect()
    };
    let trip = |s: &State| explain_route(s.design(), &[5.0, 3.0, 1.0], &[52.0, -3.0, 1.0], None).unwrap().ok;
    let through = |s: &State| named(s.companion(), "Hall").1.parts.iter().filter(|p| p.job == OwnedJob::Path).filter_map(|p| path_segment_ends(s.design().parts.held(p.part?)?).unwrap()).filter(|[a, b]| (a[0] - 30.25) * (b[0] - 30.25) < 0.0).count();
    // Standard: crew open it by a path tied to its Open state alone.
    let laid = says(&set(r#""door_access":1"#), LAY).unwrap().0;
    let ties = tied(&laid);
    assert!(through(&laid) > 0 && ties.len() == through(&laid) && ties.iter().all(|t| *t == Some(SettingValue::Num(f64::from(DOOR_OPEN.0)))), "{} legs go through it: {ties:?}", through(&laid));
    assert!(trip(&laid));
    assert_eq!(sound(&laid).unwrap(), Vec::<String>::new());
    // Laid again it stays as it is.
    let again = says(&laid, LAY).unwrap().0;
    assert_eq!(super::bytes(&again).unwrap(), super::bytes(&laid).unwrap());

    // The game has the ship's own crew open a locked door on such a path, and it stays locked to passengers (OpenShoresMain@063e763
    // src/lib/atom/entities/actors/dasentient.cpp:4276-4281, OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:180-183).
    let (locked, notes) = says(&set(r#""door_access":1,"door_locked":true"#), LAY).unwrap();
    assert!(!notes.iter().any(|n| n.contains("no crew path can serve")), "{notes:?}");
    assert!(through(&locked) > 0 && tied(&locked).len() == through(&locked));
}

/// Who gets through a door between two rooms that doesn't open by itself. (One that stands inside a single room stops nobody in the game: a step in
/// an active void isn't tested against doors.)
#[test]
fn a_route_says_who_is_stopped_at_a_door() {
    let o = at(0.0, 0.0, 0.0);
    let s = ship(&[
        hull("[-10,-20,-6]", "[60,20,20]"),
        room("West", &o, &[rect("p1", [0.0, -8.0, 20.0, 8.0], 0.0, 10.0)]),
        room("East", &o, &[rect("p1", [20.5, -8.0, 40.0, 8.0], 0.0, 10.0)]),
        joint("door", "East", "West", [1.0, 0.0], [20.5, 0.0, 0.0], 4.0, 7.5),
        berth("West", [4.0, 5.0, 0.0]),
        station("East", [36.0, 3.0, 0.0]),
        LAY.to_owned(),
    ]);
    let l = s.companion().rooms.as_ref().unwrap().links.values().next().unwrap().clone();
    let (id, path) = (l.part.unwrap(), l.parts.iter().find(|p| p.job == OwnedJob::Path).unwrap().part.unwrap());
    let set = |s: &State, part: PartId, what: &str| says(s, &format!(r#"{{"op":"setPartSettings","args":[{part},{{{what}}}]}}"#)).unwrap().0;
    let crew = *flight_state();
    let passenger = DesignState { can_unlock_doors: false, ..crew };
    let to = |s: &State, state: &DesignState| {
        let r = route_in_ship(s.design(), s.companion(), &[4.0, 5.0, 1.0], &[36.0, 3.0, 1.0], Some(state)).unwrap();
        assert_eq!(r.stopped_at.is_some(), r.notes.iter().any(|n| n.starts_with("People stop at")), "{:?}", r.notes);
        (r.walk.ok, r.stopped_at)
    };
    // Its path is tied to it: both open it, and once it is locked the crew alone.
    let shut = set(&s, id, r#""door_access":1"#);
    let locked = set(&shut, id, r#""door_locked":true"#);
    assert_eq!([to(&shut, &crew), to(&shut, &passenger), to(&locked, &crew)], [(true, None); 3]);
    assert_eq!(to(&locked, &passenger), (false, None));
    // Untied nobody gets by, though the game lays the route.
    let loose = |s: &State| set(s, path, r#""assoc_part":0"#);
    assert_eq!([to(&loose(&shut), &crew), to(&loose(&locked), &crew)], [(true, Some(id)); 2]);
    // An automatic door opens to whoever comes near, until it is locked.
    let automatic = loose(&s);
    assert_eq!([to(&automatic, &crew), to(&automatic, &passenger)], [(true, None); 2]);
    let test = DesignState { can_unlock_doors: true, ..apart(&[(id, DoorIs::Locked)], &[]) };
    assert_eq!((to(&s, &test), to(&automatic, &test)), ((true, None), (true, Some(id))));
}

// ------------------------------------------------------------------ what a leg runs into

/// How many paths the check says run into something.
fn into_something(s: &State) -> usize {
    pathing_diagnostics(s.design()).unwrap().iter().filter(|p| p.id == "path-through-solid").count()
}

/// Stairs beside the way in, their foot at the far end: the straight line from the door to the foot goes in at the stairs' side where that is just as
/// high as the default person's middle, who gets onto it by a hair, and someone smaller walks into it.
#[test]
fn crew_go_round_the_side_of_stairs_to_their_foot() {
    let o = at(0.0, 0.0, 0.0);
    let s = ship(&[
        hull("[-20,-60,-6]", "[30,20,34]"),
        room("Cabin", &o, &[rect("p1", [-6.56, -44.2, 6.56, -27.8], 0.0, 9.84)]),
        room("Corridor", &o, &[rect("p1", [-3.28, -27.8, 3.28, -8.2], 0.0, 9.84)]),
        room("Lounge", &o, &[rect("p1", [-6.84, -47.12, 12.84, -20.88], 10.53, 20.37)]),
        joint("door", "Corridor", "Cabin", [0.0, 1.0], [0.0, -27.8, 0.0], 3.0, 7.0),
        steps("stairs", ("Cabin", [3.0, -41.0, 0.0]), ("Lounge", [3.0, -24.0, 10.53])),
        berth("Corridor", [0.0, -14.0, 0.0]),
        station("Lounge", [-2.0, -40.0, 10.53]),
        LAY.to_owned(),
    ]);
    // The line itself: the default person arrives, and not everybody does.
    let (door, foot) = ([0.0, -31.41, 1.64], [3.0, -41.78, 1.64]);
    assert_eq!(walks(&s, door, foot), crate::interior::walker::WalkEnd::Arrives);
    assert!(!crate::interior::walker::all_get_over(s.design(), &door, &foot, flight_state()).unwrap());
    let r = route_in_ship(s.design(), s.companion(), &[0.0, -14.0, 1.0], &[-2.0, -40.0, 11.53], None).unwrap();
    assert_eq!((into_something(&s), r.walk.ok, r.runs_into, r.notes), (0, true, None, vec![]));
    // Laid again it stays as it is.
    assert_eq!(super::bytes(&says(&s, LAY).unwrap().0).unwrap(), super::bytes(&s).unwrap());
}

/// A bench across a hall. Everybody steps over a low one, on a path whose line goes through it, and that is no fault; round a high one they go.
#[test]
fn crew_step_over_a_low_bench_and_go_round_a_high_one() {
    for (high, over) in [(2.0, true), (2.75, false), (6.0, false)] {
        let bench = wall("[25,-5,-0.5]", &format!("[28,5,{high}]"));
        let s = ship(&[hall(), vec![bench, path([12.0, 0.0, 1.64], [40.0, 0.0, 1.64])]].concat());
        assert_eq!(into_something(&s), usize::from(!over), "a path by hand through a bench {high} ft high");
        let s = ship(&[hall(), vec![wall("[25,-5,-0.5]", &format!("[28,5,{high}]")), LAY.to_owned()]].concat());
        assert_eq!(into_something(&s), 0, "{high}");
    }
}

// ------------------------------------------------------------------ stairs and slopes

/// How high a place is over the game's floor.
fn high(s: &State, p: Vec3) -> f64 {
    crate::geometry::movement::height_above_floor(s.design(), &p, flight_state(), None).unwrap()
}

fn walks(s: &State, a: Vec3, b: Vec3) -> crate::interior::walker::WalkEnd {
    crate::interior::walker::walk_toward(s.design(), &a, &b, flight_state()).unwrap()
}

fn not_walked(s: &State) -> Vec<String> {
    crate::interior::steps::steps_problems(s.design(), s.companion()).unwrap().into_iter().map(|p| p.title).collect()
}

/// What holds on every flight, from `foot` along +x by `run` to `rise` over it, the lower floor going on beneath: people stand on it all the
/// way, walk up and down, stand under its high end on the lower floor, are stopped at the low one, and step off and on at its side.
fn climbs(s: &State, foot: Vec3, run: f64, rise: f64) {
    use crate::interior::walker::WalkEnd::{Arrives, Stopped};
    let line = |x: f64| foot[2] + rise * x / run;
    let over = |x: f64, y: f64, h: f64| [foot[0] + x, foot[1] + y, h];
    for i in 1..20 {
        let x = run * f64::from(i) / 20.0;
        let h = high(s, over(x, 0.3, line(x) + 2.9));
        assert!((h - 2.9).abs() < 0.01, "{x:.1} ft along they stand {h} over a floor, not 2.9");
    }
    let (low, top) = (over(-5.0, 0.0, foot[2] + 3.0), over(run + 4.0, 0.0, foot[2] + rise + 3.0));
    assert_eq!((walks(s, low, top), walks(s, top, low)), (Arrives, Arrives));
    // Under the high end.
    let under = over(run * 0.8, 0.2, foot[2] + 2.9);
    assert!((high(s, under) - 2.9).abs() < 0.01);
    assert_eq!((walks(s, under, low), walks(s, under, over(run * 0.8, 6.0, foot[2] + 3.0))), (Stopped, Arrives));
    // Off the side they drop to the lower floor; from there onto the first steps they come up.
    let (x, beside) = (run * 0.3, 3.0);
    assert!((high(s, over(x, beside, line(x) + 2.9)) - (line(x) - foot[2] + 2.9)).abs() < 0.01);
    let first = run * 0.1;
    assert!((high(s, over(first, 0.2, foot[2] + 2.9)) - (2.9 - rise * 0.1)).abs() < 0.01);
}

#[test]
fn stairs_and_a_slope_between_two_rooms_hold_people_over_the_lower_floor() {
    let o = at(0.0, 0.0, 0.0);
    for kind in ["stairs", "slope"] {
        let s = ship(&[
            hull("[-20,-20,-6]", "[60,20,34]"),
            room("Lower", &o, &[rect("p1", [0.0, -8.0, 40.0, 8.0], 0.0, 10.0)]),
            room("Upper", &o, &[rect("p1", [0.0, -8.0, 40.0, 8.0], 12.0, 22.0)]),
            steps(kind, ("Lower", [10.0, 0.0, 0.0]), ("Upper", [26.0, 0.0, 12.0])),
            berth("Lower", [4.0, 5.0, 0.0]),
            station("Upper", [35.0, -4.0, 12.0]),
            LAY.to_owned(),
        ]);
        climbs(&s, [10.0, 0.0, 0.0], 16.0, 12.0);
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new(), "{kind}");
        assert_eq!(not_walked(&s), Vec::<String>::new());
        // Crew have a way, and get over each leg of it.
        let r = route_in_ship(s.design(), s.companion(), &[4.0, 5.0, 1.0], &[35.0, -4.0, 13.0], None).unwrap();
        assert!(r.walk.ok, "{kind}: no way on foot");
        for l in &r.walk.legs {
            assert_eq!(walks(&s, l.from, l.to), crate::interior::walker::WalkEnd::Arrives, "{kind}: from {:.1?} to {:.1?}", l.from, l.to);
        }
        // Without what holds them they fall through, and that is told.
        let link = s.companion().rooms.as_ref().unwrap().links.values().next().unwrap().clone();
        let floor = link.parts.iter().find(|p| p.job == OwnedJob::Steps && p.key == *"floor").unwrap().part.unwrap();
        let bare = super::crew::sent(&s, &[format!(r#"{{"op":"deletePart","args":[{floor}]}}"#)]).unwrap();
        assert!((high(&bare, [20.0, 0.3, 10.4]) - 10.4).abs() < 0.01);
        assert_eq!(not_walked(&bare).len(), 1);
    }
}

/// From the middle of a hall's floor to a gallery at its end, under one high ceiling. No step of a foot ends on the gallery's edge itself, where
/// neither piece holds a point.
#[test]
fn stairs_and_a_slope_to_a_gallery_of_the_same_room_hold_people() {
    for kind in ["stairs", "slope"] {
        let s = ship(&[
            hull("[-20,-20,-6]", "[60,20,34]"),
            room("Hall", &at(0.0, 0.0, 0.0), &[rect("p1", [0.0, -8.0, 24.3, 8.0], 0.0, 22.0), rect("p2", [24.3, -8.0, 40.0, 8.0], 10.0, 22.0)]),
            steps(kind, ("Hall", [8.0, 0.0, 0.0]), ("Hall", [25.0, 0.0, 10.0])),
        ]);
        climbs(&s, [8.0, 0.0, 0.0], 17.0, 10.0);
        assert_eq!(sound(&s).unwrap(), Vec::<String>::new(), "{kind}");
        assert_eq!(not_walked(&s), Vec::<String>::new());
    }
}
