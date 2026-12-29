// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Pure read-only helpers shared between `drydock_engine` and `drydock_preview` so the engine crate has zero
//! dependency on `drydock_preview`.

use crate::checks::report::{group_name_of, live};
use crate::interior::display_tags::split_room_and_mod_tags;
use crate::companion::{IdMap, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LIFT, MESH, ROOM, ROOM_VOID, WINDOW};
use crate::format::parts::{Part, PartId};
use crate::geometry::rasterise::{fuzzy_zero, state_mesh};
use crate::geometry::state::DOOR_OPEN;
use crate::geometry::voids::tie_of;
use crate::js::jsmath::{atan2, cos, sin};
use crate::model::mat4::Mat4;
use crate::model::state_parts::{DoorBody, DOOR_CLOSED};
use crate::render::lighting::{facade_light, interior_light};
use crate::render::scene::room_light_of;
use crate::vec3::{box_of, cross, same_point, sub, unit_div_or_x, Vec3};
use std::collections::BTreeSet;
use std::f64::consts::PI;
use std::sync::Arc;

const ZERO: Vec3 = [0.0; 3];

/// AuMatrix4x4::C: column by column, the place at 12, 13 and 14 (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:27-33).
type Columns = [f64; 16];

/// A `Mat4` as the game has it, and the other way round.
fn flipped(m: &[f64; 16]) -> [f64; 16] {
    std::array::from_fn(|i| m[(i % 4) * 4 + i / 4])
}

/// The three columns times v; a coordinate of 0 isn't multiplied (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:878-924 and :1056-1103).
fn turn(c: &Columns, v: &Vec3) -> Vec3 {
    let part = |k: usize, r: usize| if v[k] == 0.0 { 0.0 } else { c[k * 4 + r] * v[k] };
    std::array::from_fn(|r| part(0, r) + part(1, r) + part(2, r))
}

/// Project, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:857-939.
fn project(c: &Columns, p: &Vec3) -> Vec3 {
    if same_point(p, &ZERO) {
        return [c[12], c[13], c[14]];
    }
    let t = turn(c, p);
    std::array::from_fn(|r| t[r] + c[12 + r])
}

/// The Euler angles of a plane given by its x and y (AuPoint::CalculateRotation, OpenShoresMain@063e763 src/lib/math/aupoint.cpp:599-647, with AuMatrix3x3's own division).
pub fn rotation_of_plane(x: &Vec3, y: &Vec3) -> Vec3 {
    // Unit gives x = 1 to a vector of no length, which is what the game's first branch writes too.
    let fx = unit_div_or_x(x);
    let fy = if !same_point(y, &ZERO) {
        *y
    } else if same_point(&fx, &[0.0, 1.0, 0.0]) {
        [-1.0, 0.0, 0.0]
    } else if same_point(&fx, &[0.0, -1.0, 0.0]) {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    let fy = unit_div_or_x(&fy);
    let mut rot = ZERO;
    let fz = cross(&fx, &fy);
    if fz[1] != 0.0 {
        rot[0] = -atan2(fz[1], fz[2]);
        if fz[0] != 0.0 {
            rot[1] = atan2(fz[0], (fz[2] * fz[2] + fz[1] * fz[1]).sqrt());
        }
    } else if fz[0] != 0.0 {
        rot[1] = atan2(fz[0], fz[2]);
    } else if fz[2] < 0.0 {
        rot[1] = PI;
    }

    // AuMatrix3x3(rot) (OpenShoresMain@063e763 src/lib/math/aumatrix3x3.h:19-61), and a point over it (OpenShoresMain@063e763 src/lib/math/aupoint.cpp:63-69).
    let turn = |a: f64| {
        let c = cos(a);
        if c.abs() == 1.0 {
            return (c, 0.0);
        }
        let s = sin(a);
        (if s.abs() == 1.0 { 0.0 } else { c }, s)
    };
    let ((cx, sx), (cy, sy), (cz, sz)) = (turn(rot[0]), turn(rot[1]), turn(rot[2]));
    let sysz = sy * sz;
    let sycz = sy * cz;
    let v = [
        [cy * cz, -cy * sz, sy],
        [cx * sz + sx * sycz, cx * cz - sx * sysz, -sx * cy],
        [sx * sz - cx * sycz, sx * cz + cx * sysz, cx * cy],
    ];
    let tem: [f64; 2] = std::array::from_fn(|k| v[0][k] * fx[0] + v[1][k] * fx[1] + v[2][k] * fx[2]);
    rot[2] = atan2(tem[1], tem[0]);

    rot.map(|a| if fuzzy_zero(a) { 0.0 } else { a })
}

/// Rotation(): the same of a matrix (OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:500-510). The axes are found as places less the origin, so they are coarser the farther the body is from the ship's origin.
pub fn rotation(m: &Mat4) -> Vec3 {
    let c = flipped(m);
    let origin = [c[12], c[13], c[14]];
    let vx = sub(&project(&c, &[1.0, 0.0, 0.0]), &origin);
    let vy = sub(&project(&c, &[0.0, 1.0, 0.0]), &origin);
    rotation_of_plane(&vx, &vy)
}

/// AuScDoor::DoorOpLocs, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12075-12104: with neither set, both are in the middle of the box round the closed leaf; one unset beside
/// one set is at the origin.
pub fn switches_of(p: &Part, body: &DoorBody) -> [Vec3; 2] {
    let set = body.switches.map(|s| s.unwrap_or([0.0; 3]));
    if set != [[0.0; 3]; 2] {
        return set;
    }
    let closed = state_mesh(p, DOOR_CLOSED).and_then(|m| box_of(m.shape.pos.view().iter()));
    closed.map_or(set, |b| [[0, 1, 2].map(|k| (b.min[k] + b.max[k]) / 2.0); 2])
}

/// Before the name of the room that makes a window glow, or of how a window of no room is lit; `ambient` is the glow then.
pub const WINDOW_OF: &str = "\u{1}window ";

/// The lights of a window of no room.
pub const FRONTS: [(&str, f64); 3] =
    [("\u{1}front dark", interior_light::DARK), ("\u{1}front bright", interior_light::BRIGHT), ("\u{1}front dim", interior_light::DIM)];

/// In part order.
pub struct Lit {
    /// The groups of the room meshes, whether the sun comes in (AuScRoom::InteriorIsSunlit): m_SunlitRooms and m_RoomNames.
    pub rooms: Vec<(Text, bool)>,
    /// The groups of the lifts' cars.
    pub cars: Vec<Text>,
    /// m_DoorRooms: the group of the first room void tied to a door's Open state (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3312-3328).
    pub doors: IdMap<Text>,
    /// m_WindowRooms: the name a window's glow goes by (:3421-3425).
    pub windows: IdMap<Text>,
}

fn group_of(p: &Part) -> Text {
    group_name_of(p).map_or_else(
        || "".into(),
        |n| {
            let full = String::from_utf16_lossy(&n);
            let (room, _) = split_room_and_mod_tags(&full);
            Text::from_units(&room.encode_utf16().collect::<Vec<_>>())
        },
    )
}

impl Lit {
    pub fn of(copy: &Arc<Design>) -> Lit {
        let mut l = Lit { rooms: vec![], cars: vec![], doors: IdMap::new(), windows: IdMap::new() };
        for p in live(copy) {
            match p.ty {
                ROOM => {
                    let sunlit = room_light_of(p).sunlit;
                    let name = group_of(p);
                    // m_SunlitRooms is by name: one sunlit mesh is enough for all of them (:3562-3565).
                    match l.rooms.iter_mut().find(|r| r.0 == name) {
                        Some(r) => r.1 |= sunlit,
                        None => l.rooms.push((name, sunlit)),
                    }
                }
                LIFT => l.cars.push(group_of(p)),
                ROOM_VOID => {
                    let (door, state) = tie_of(p);
                    if door != PartId(0) && state == DOOR_OPEN {
                        l.doors.entry(door).or_insert_with(|| group_of(p));
                    }
                }
                WINDOW => {
                    let name = group_of(p);
                    let own = name == *"" || name == *"Hull";
                    l.windows.insert(p.id, if own { format!("Window{}", p.id).into() } else { name });
                }
                _ => {}
            }
        }
        l
    }

    pub fn is_room(&self, name: &Text) -> bool {
        self.rooms.iter().any(|r| r.0 == *name) || self.cars.contains(name)
    }

    /// The entry a window glows by: its room's, or for a front that hides no room one of three.
    pub fn window(&self, ship_has: impl Fn(&Text) -> bool, name: &Text) -> Text {
        if self.is_room(name) || ship_has(name) {
            let mut units: Vec<u16> = WINDOW_OF.encode_utf16().collect();
            units.extend(name.to_units());
            return Text::from_units(&units);
        }
        // Rolled when the ship's buffers are made (:3654-3682); here by the window's name, so that it stays.
        let light = facade_light(&name.to_units());
        FRONTS.iter().find(|f| f.1 == light).unwrap_or(&FRONTS[0]).0.into()
    }
}

/// The names of the room voids, which are the rooms a light can be switched in (m_RoomLightStates, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14103-14112).
pub fn switched(copy: &Arc<Design>) -> BTreeSet<Text> {
    live(copy).filter(|p| matches!(p.ty, ROOM_VOID | LIFT)).map(|p| group_of(p)).filter(|n| *n != *"Hull").collect()
}

/// Which light falls on each part's faces, by the name of a `RoomLit`, as the ship's draw lists are sorted (DaSc::CreateDeviceObjects,
/// OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3286-3608): a room mesh and the plain meshes of its group by that room, a lift's car by its own group, a door by the room its open state
/// is tied to (a name of nothing when there is none), a window by `WINDOWS` with the glow of the entry named here. A part that isn't here is lit by
/// `OUTSIDE`: hull, gear, turrets, and also decals, screens and panels wherever they hang.
pub fn lit_by(copy: &Arc<Design>) -> Result<Vec<(PartId, Text)>, SohError> {
    let (l, has) = (Lit::of(copy), switched(copy));
    let named = live(copy).filter_map(|p| {
        let name = match p.ty {
            ROOM | LIFT => group_of(p),
            MESH => group_of(p),
            DOOR => l.doors.get(&p.id).cloned().unwrap_or_else(|| "".into()),
            WINDOW => l.window(|n| has.contains(n), l.windows.get(&p.id)?),
            _ => return None,
        };
        (p.ty != MESH || l.rooms.iter().any(|r| r.0 == name)).then_some((p.id, name))
    });
    Ok(named.collect())
}
