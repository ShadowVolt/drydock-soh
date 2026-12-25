// SPDX-License-Identifier: MIT
//! Notes on a station whose operator is badly placed (checks/operators.ts): seated on the floor (so drawn sunk into it) or on nothing,
//! standing off the floor, in a wall, turned away from the screen, with something in front of the whole screen, or with the eye under the
//! screen or a pilot's window. Never an error, and not part of the whole check: the game itself checks none of this.
//!
//! What the game does: a station stores where its operator is (m_Location). A seated body is drawn with its origin, the hips, exactly
//! there; a standing one's origin is raised by its standing height, so its feet are there (DaCreature::ConsolePoseOffset,
//! OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dacreature.cpp:6619-6627). A seat is 20 inches high (AuStation::SeatHeight,
//! OpenShoresMain@5972fc2 src/lib/data/designs/austation.h:390-393). The operator faces the screen's center, or the point stored as the
//! operator's facing when there is one (AuScStation::OperatorStation, OpenShoresMain@5972fc2
//! src/lib/data/designs/auscparts.cpp:15702-15726).
//!
//! Up is that of the room somebody is in, so in a ring, a ball or a tilted room they are measured as they stand there.
//!
//! The limits are set so that the community designs (63 stations in six of them) draw a note only where one is plainly off.

use crate::checks::geometry_checks::{number_setting, operator_loc, screen_center};
use crate::checks::problem::{designer, Problem, Severity};
use crate::format::binary::Reader;
use crate::format::design::Design;
use crate::format::errors::{guarded, SohError};
use crate::format::geometry::decode_face_attr;
use crate::format::part_types::*;
use crate::format::parts::{part_family, part_type_name, station_layout, Family, Part, PartBody};
use crate::geometry::movement::height_above_floor;
use crate::geometry::obstruction::live_parts;
use crate::geometry::state::flight_state;
use crate::geometry::voids::{void_containing, VoidKind};
use crate::geometry::walls::{segment_tri_hit, SegmentTriRule};
use crate::js::jsmath::{acos, hypot2, hypot3};
use crate::js::jsnum::{js_max, js_min, to_fixed};
use crate::mesh::Mesh;
use crate::model::body_common::body_version;
use crate::model::settings::{setting_of, SettingValue, CHOICES};
use crate::vec3::{add, add_scaled, box_of, cross, dot, scale, sub, unit_across, unit_div_or_x, Bounds, Vec3};
use std::f64::consts::PI;
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The height of a seat: 20 inches (AuStation::SeatHeight, OpenShoresMain@5972fc2 src/lib/data/designs/austation.h:390-393; DaCreature's,
/// OpenShoresMain@5972fc2 src/lib/data/biology/audna.h:5868).
pub const SEAT_HEIGHT_FT: f64 = 20.0 / 12.0;
/// The last of the seated postures: Operator_Sit, SitSwivel3D, SitStationary, then Stand, StandStationary (OpenShoresMain@5972fc2
/// src/lib/data/designs/auscparts.h:6361-6368).
const LAST_SEATED: f64 = 2.0;

/// Whether a station's posture (its posture setting) is a seated one.
pub fn is_seated_posture(posture: f64) -> bool {
    posture <= LAST_SEATED
}

/// Nearer the floor than a seat is (or nearer a seat than the floor, standing): half a seat's height, 0.83 ft. A choice; the community's
/// seated operators all have 1.5 ft or more under their feet, and their standing ones are within 0.63 ft of the floor but for one.
const OFF_FT: f64 = SEAT_HEIGHT_FT / 2.0;
/// Where a seated body's feet are: this far ahead of its hips. A choice (a thigh's length).
const FEET_AHEAD_FT: f64 = 1.5;
/// How far down a floor is looked for. A choice: past it there is none.
const FLOOR_REACH_FT: f64 = 8.0;
/// The eye above the operator's place: 2.5 ft above a seated one's hips, 5.25 ft above a standing one's feet. A choice, an adult person's:
/// in the game it follows the creature's genes (DpBody::CameraLocation, OpenShoresMain@5972fc2 src/lib/data/biology/dpbody.cpp:541).
pub const EYE_SEATED_FT: f64 = 2.5;
pub const EYE_STANDING_FT: f64 = 5.25;
/// How far from the screen an operator may be turned before they face away from it: 120 degrees. A choice: the Pelican's seat shared by
/// four stations turns one 107 degrees. Screens nearer than 1 ft (the Draco's, beside the seat) have no side to face.
const AWAY_DEG: f64 = 120.0;
const BESIDE_FT: f64 = 1.0;
/// A pilot's window: ahead of them by no more than 45 degrees either way, within 15 ft. A choice.
const WINDOW_DEG: f64 = 45.0;
const WINDOW_REACH_FT: f64 = 15.0;
/// The body's line tested against the walls starts this far above the hips or feet, off the seat or floor itself.
const BODY_FROM_FT: f64 = 0.3;
/// A seat: a drawn face from this far below the hips up to BODY_FROM_FT above them (from there it is in the body). A choice: every one of
/// the community's 43 seated operators has a face from 0.43 ft below to 0.03 ft above (the Pelican's helm sinks into its seat), and a floor
/// is 1.5 ft below or more. The game seats a console's operator on the console (SeatHeight above its place, AuScConsole::OperatorStation,
/// OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:17085-17091); a station's has only its place (15702-15726).
const SEAT_BELOW_FT: f64 = 1.2;
/// A seat is also looked for this far either way of the hips' middle, where a seat in two halves has a slit. A choice.
const SEAT_ASIDE_FT: f64 = 0.25;
/// The screen is looked at from the eye at its center and, of the way to each corner, these parts. A choice.
const SCREEN_PARTS: [f64; 2] = [0.5, 0.9];
/// What is this near the screen is its own frame, or what it lies on. A choice.
const SCREEN_CLEAR_FT: f64 = 0.1;
/// How far above a location its room is looked for: RoomVoidContainingLoc(OperatorLoc(), .5), OpenShoresMain@5972fc2
/// src/lib/data/designs/auscdesign.cpp:2064.
const ROOM_TEST_RISE_FT: f64 = 0.5;

/// Every id operator_notes gives a note.
pub const OPERATOR_NOTE_IDS: [&str; 8] = [
    "operator-seated-at-floor",
    "operator-no-seat",
    "operator-off-floor",
    "operator-in-wall",
    "operator-faces-away",
    "operator-screen-hidden",
    "operator-below-screen",
    "operator-below-window",
];

struct Drawn<'a> {
    part: &'a Part,
    mesh: &'a Mesh,
    bounds: Bounds,
}

/// A face one can see through: a window's, or one drawn with less than full opacity.
fn see_through(x: &Drawn, face: u32) -> bool {
    x.part.ty == WINDOW || decode_face_attr(x.mesh.attr(face)).ok().and_then(|a| a.opacity).is_some_and(|o| o < 1.0)
}

/// How far along a-b (0 to 1) the first drawn face is, and whose; None when there is none. With `rule` Edges a hit on a triangle's edge
/// counts (the hips are often over the very middle of a seat, where the diagonals of its faces are); `solid_only` leaves out the faces one
/// can see through.
fn first_hit<'a>(drawn: &[Drawn<'a>], a: &Vec3, b: &Vec3, rule: SegmentTriRule, solid_only: bool) -> Option<(f64, &'a Part)> {
    let mut best: Option<(f64, &'a Part)> = None;
    for x in drawn {
        if (0..3).any(|i| js_max(a[i], b[i]) < x.bounds.min[i] || js_min(a[i], b[i]) > x.bounds.max[i]) {
            continue;
        }
        let pos = x.mesh.shape.pos.view();
        for f in 0..x.mesh.faces() {
            for [p, q, r] in pos.tris_of(x.mesh.tris(f)) {
                let Some(t) = segment_tri_hit(a, b, &[*p, *q, *r], Some(rule)) else { continue };
                if best.is_none_or(|(least, _)| t < least) && !(solid_only && see_through(x, f)) {
                    best = Some((t, x.part));
                }
            }
        }
    }
    best
}

/// How far below `p` the first drawn face is, from just above it; Infinity when there is none within reach.
fn floor_below(drawn: &[Drawn], p: &Vec3, up: &Vec3) -> f64 {
    let rise = 0.05;
    let hit = first_hit(drawn, &add_scaled(p, up, rise), &add_scaled(p, up, -FLOOR_REACH_FT), SegmentTriRule::Interior, false);
    hit.map_or(f64::INFINITY, |(t, _)| t * (FLOOR_REACH_FT + rise) - rise)
}

/// Whether a seat is under the hips at `p` (SEAT_BELOW_FT).
fn seat_under(drawn: &[Drawn], p: &Vec3, up: &Vec3) -> bool {
    let e0 = if *up == Z { [1.0, 0.0, 0.0] } else { unit_across(up) };
    let e1 = cross(up, &e0);
    [[0.0, 0.0], [1.0, 0.0], [-1.0, 0.0], [0.0, 1.0], [0.0, -1.0]].iter().any(|[x, y]| {
        let q = add_scaled(&add_scaled(p, &e0, x * SEAT_ASIDE_FT), &e1, y * SEAT_ASIDE_FT);
        first_hit(drawn, &add_scaled(&q, up, BODY_FROM_FT), &add_scaled(&q, up, -SEAT_BELOW_FT), SegmentTriRule::Edges, false).is_some()
    })
}

/// The part first in the way of the screen's center, when every line from `eye` to the screen (SCREEN_PARTS) is blocked; else None.
fn hides_screen<'a>(drawn: &[Drawn<'a>], eye: &Vec3, center: &Vec3, corners: &[Vec3]) -> Option<&'a Part> {
    let mut first = None;
    let to_corners = corners.iter().flat_map(|c| SCREEN_PARTS.map(|k| add(center, &scale(&sub(c, center), k))));
    for q in std::iter::once(*center).chain(to_corners) {
        let way = sub(&q, eye);
        let l = hypot3(way[0], way[1], way[2]);
        if l <= SCREEN_CLEAR_FT {
            return None;
        }
        let hit = first_hit(drawn, eye, &add(eye, &scale(&way, 1.0 - SCREEN_CLEAR_FT / l)), SegmentTriRule::Edges, true)?;
        first = first.or(Some(hit.1));
    }
    first
}

fn f2(x: f64) -> String {
    to_fixed(x, 2)
}

const Z: Vec3 = [0.0, 0.0, 1.0];

/// What of `v` lies level where `up` is up, and how long that is. The ship's own up has its own arithmetic, so that an upright room reads to the last bit as it always did.
fn along_floor(v: &Vec3, up: &Vec3) -> (Vec3, f64) {
    if *up == Z {
        return ([v[0], v[1], 0.0], hypot2(v[0], v[1]));
    }
    let w = add_scaled(v, up, -dot(v, up));
    (w, hypot3(w[0], w[1], w[2]))
}

fn level(v: &Vec3, up: &Vec3) -> Option<Vec3> {
    let (w, l) = along_floor(v, up);
    (l > 1e-6).then(|| w.map(|x| x / l))
}

fn degrees(a: &Vec3, b: &Vec3) -> f64 {
    (acos(js_max(-1.0, js_min(1.0, dot(a, b)))) * 180.0) / PI
}

/// The up where somebody is: that of the room void that holds them, found as the game finds a station's room, half a foot over their place. A weightless one pulls no way, so there it
/// is the ship's.
fn up_of(room: Option<&Arc<Part>>) -> Vec3 {
    let zero = |p: &Arc<Part>| matches!(setting_of(p, "gravity"), Some(SettingValue::Num(g)) if CHOICES.iter().find(|x| x.0 == "gravity").and_then(|x| x.1.get(*g as usize)) == Some(&"Zero"));
    match room.filter(|p| !zero(p)).and_then(|p| setting_of(p, "gravity_up")) {
        Some(SettingValue::Vec3(u)) if u.iter().all(|x| x.is_finite()) && dot(u, u) > 1e-12 => {
            let u = unit_div_or_x(u);
            if dot(&u, &Z) > 1.0 - 1e-12 { Z } else { u }
        }
        _ => Z,
    }
}

/// How far under a screen's edge an eye may be before anyone would notice (a choice).
const EYE_SLACK_FT: f64 = 0.5;

struct Operator {
    at: Vec3,
    /// Up where they are, and whether a room holds them.
    up: Vec3,
    in_room: bool,
    center: Vec3,
    seated: bool,
    /// The level way to the screen's center, and the way they face.
    to_screen: Option<Vec3>,
    facing: Option<Vec3>,
}

/// One station's operator, or None when its bytes can't be read.
fn operator_of(d: &Arc<Design>, p: &Arc<Part>) -> Result<Option<Operator>, SohError> {
    let PartBody::Quad { suffix, .. } = &p.body else { return Ok(None) };
    let (Some(at), Some(center), Some(s)) = (operator_loc(p)?, screen_center(p), station_layout(p.ty, body_version(p), suffix)) else { return Ok(None) };
    let room = void_containing(d, &add(&at, &[0.0, 0.0, ROOM_TEST_RISE_FT]), flight_state(), Some(&[VoidKind::Room]), None)?;
    let up = up_of(room.as_ref());
    let to_screen = level(&sub(&center, &at), &up);
    let facing = match s.facing {
        None => to_screen,
        Some(from) => {
            let point = guarded(|| Reader::new(suffix.get(from..).unwrap_or(&[])).point().map(Some), None)?;
            let Some(point) = point else { return Ok(None) };
            level(&sub(&point, &at), &up).or(to_screen)
        }
    };
    let seated = number_setting(p, "posture").is_some_and(is_seated_posture);
    Ok(Some(Operator { at, up, in_room: room.is_some(), center, seated, to_screen, facing }))
}

/// The notes on `d`'s stations (the header says which), in part order: source 'designer', severity 'note', naming the station and where its
/// operator is. Doors and gear are as in flight.
pub fn operator_notes(d: &Arc<Design>) -> Result<Vec<Problem>, SohError> {
    let live = live_parts(d);
    let stations: Vec<&Arc<Part>> = live.iter().filter(|p| matches!(p.body, PartBody::Quad { .. }) && part_family(p.ty) == Some(Family::Station)).collect();
    if stations.is_empty() {
        return Ok(vec![]);
    }
    // Voids and barriers nobody sees. Everything else with a list of faces is drawn.
    let drawn: Vec<Drawn> = live
        .iter()
        .filter(|p| !matches!(p.ty, ROOM_VOID | HULL_VOID | ENVIRONMENT_VOID | BARRIER))
        .filter_map(|part| {
            let PartBody::List { mesh, .. } = &part.body else { return None };
            Some(Drawn { part, mesh, bounds: box_of(mesh.shape.pos.view().iter())? })
        })
        .collect();
    let any_room = live.iter().any(|p| p.ty == ROOM_VOID);
    let flight = flight_state();
    let mut out = vec![];
    for p in stations {
        let Some(o) = operator_of(d, p)? else { continue };
        let name = format!("{} {}", part_type_name(p.ty), p.id);
        let mut note = |id: &str, title: &str, detail: String, fix: String| {
            out.push(Problem { points: Some(vec![o.at]), ..designer(id, Severity::Note, format!("{name}: {title}"), detail, fix, &[p.id]) });
        };
        let (up, in_room) = (&o.up, o.in_room);
        let high = |q: &Vec3| if *up == Z { q[2] } else { dot(q, up) };
        let eye = add_scaled(&o.at, up, if o.seated { EYE_SEATED_FT } else { EYE_STANDING_FT });
        // Seated: what their feet have under them, the more of the room void's floor and the floor drawn ahead of them (a seat may be sunk in
        // a raised void, as the Starseeker's helm is, or have the legs' own mesh, as the Normandy's).
        let h = height_above_floor(d, &o.at, flight, (*up != Z).then_some(up))?;
        if o.seated {
            let feet = o.facing.map_or(f64::INFINITY, |f| floor_below(&drawn, &add(&o.at, &scale(&f, FEET_AHEAD_FT)), up));
            let under = js_max(h, if feet.is_finite() { feet } else { 0.0 });
            // In no room and with no floor drawn there is nothing to sink into.
            if under < OFF_FT && (in_room || feet.is_finite()) {
                note(
                    "operator-seated-at-floor",
                    "its operator sits at the floor and sinks into it",
                    format!(
                        "The operator sits {} ft above the floor. The game draws a seated body with its hips at the operator's place, and a seat is {} ft high, so the legs go through the floor.",
                        f2(js_max(0.0, under)),
                        f2(SEAT_HEIGHT_FT)
                    ),
                    format!("Raise the operator's place to a seat's height above the floor ({} ft), or make the operator stand.", f2(SEAT_HEIGHT_FT)),
                );
            }
            // One in no room is in a wall (below), whose own note says what to do first.
            if (in_room || !any_room) && !seat_under(&drawn, &o.at, up) {
                let place = if h.is_finite() { format!("{} ft above the floor", f2(h)) } else { "there".to_owned() };
                note(
                    "operator-no-seat",
                    "no seat under its operator",
                    format!("The operator sits {place} with nothing drawn within {} ft below the hips. The game draws no chair for a station, so they sit on air.", f2(SEAT_BELOW_FT)),
                    "Put a seat under the operator's place, its top at that height, or make the operator stand on the floor.".into(),
                );
            }
        } else {
            let off = js_min(h, floor_below(&drawn, &o.at, up));
            if off > OFF_FT {
                note(
                    "operator-off-floor",
                    "its operator stands above the floor",
                    format!("The operator stands {} ft above the floor. The game draws a standing body with its feet at the operator's place.", f2(off)),
                    "Lower the operator's place to the floor, or make the operator sit there.".into(),
                );
            }
        }
        // In a wall: in no room void (the game's own test), or with a drawn face across the body.
        if any_room && !in_room {
            note(
                "operator-in-wall",
                "its operator is in no room",
                "No room void holds the operator's place (half a foot above it), so they are in a wall, or outside the rooms.".into(),
                "Move the operator's place into the room, or extend the room void to it.".into(),
            );
        } else if let Some((t, part)) = first_hit(&drawn, &add_scaled(&o.at, up, BODY_FROM_FT), &eye, SegmentTriRule::Interior, false) {
            note(
                "operator-in-wall",
                &format!("part {} goes through its operator", part.id),
                format!(
                    "A face of {} {} crosses the operator's body {} ft above their place.",
                    part_type_name(part.ty),
                    part.id,
                    f2(BODY_FROM_FT + t * (high(&eye) - high(&o.at) - BODY_FROM_FT))
                ),
                "Move the operator's place, or the part.".into(),
            );
        }
        // A screen nearer than BESIDE_FT is beside the seat: no side to face, and (the Draco's) behind the seat's own arm.
        let apart = along_floor(&sub(&o.center, &o.at), up).1 >= BESIDE_FT;
        let away = o.to_screen.zip(o.facing).map_or(0.0, |(a, b)| degrees(&a, &b));
        if away > AWAY_DEG && apart {
            note(
                "operator-faces-away",
                "its operator faces away from the screen",
                format!("The point the operator faces is {} degrees away from the screen's center.", f2(away)),
                "Set the operator's facing to the screen, or to what they should look at beyond it.".into(),
            );
        }
        let corners: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().copied()).collect();
        let eye_up = f2(high(&eye) - high(&o.at));
        if let Some(hides) = if apart && (in_room || !any_room) { hides_screen(&drawn, &eye, &o.center, &corners) } else { None } {
            note(
                "operator-screen-hidden",
                "its operator can't see the screen",
                format!(
                    "{} {} is between the operator and the screen, all of which it, or it and other parts, hide from the operator's eye (about {eye_up} ft above their place).",
                    part_type_name(hides.ty),
                    hides.id
                ),
                "Move the operator's place, or the screen, to the same side of it.".into(),
            );
        }
        let bottom = corners.iter().fold(f64::INFINITY, |m, q| js_min(m, high(q)));
        // Under half a foot nobody sees it: heads differ more than that.
        if high(&eye) < bottom - EYE_SLACK_FT {
            note(
                "operator-below-screen",
                "its operator's eye is below the screen",
                format!("The operator's eye (about {eye_up} ft above their place) is {} ft below the screen's lower edge.", f2(bottom - high(&eye))),
                "Lower the screen, raise the operator's place, or make the operator stand.".into(),
            );
        }
        if let (STATION_HELM, Some(facing)) = (p.ty, o.facing) {
            let ahead = |q: &Vec3| level(&sub(q, &eye), up).is_some_and(|to| along_floor(&sub(q, &eye), up).1 <= WINDOW_REACH_FT && degrees(&to, &facing) <= WINDOW_DEG);
            let windows = drawn.iter().filter(|w| w.part.ty == WINDOW && w.mesh.shape.pos.view().iter().any(ahead));
            // Infinity with no window ahead.
            let low = |w: &Drawn| if *up == Z { w.bounds.min[2] } else { w.mesh.shape.pos.view().iter().map(high).fold(f64::INFINITY, js_min) };
            let sill = windows.fold(f64::INFINITY, |m, w| js_min(m, low(w)));
            if sill < f64::INFINITY && high(&eye) < sill {
                note(
                    "operator-below-window",
                    "its pilot's eye is below the window ahead",
                    format!("The operator's eye (about {eye_up} ft above their place) is {} ft below the lowest glass ahead.", f2(sill - high(&eye))),
                    "Lower the window, raise the operator's place, or make the operator stand.".into(),
                );
            }
        }
    }
    Ok(out)
}
