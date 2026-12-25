// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What light there is aboard. The page draws it; the figures are here, so that they have a cite each.

use super::asks::Where;
use super::body::{Body, In};
use super::camera::{eye, look};
use super::outside::{Outside, Setting};
use super::ship::Ship;
use super::turning::{out_of, place_out_of};
use super::world::HOME_STAR;
use crate::checks::report::{group_name_of, live};
use crate::companion::{IdMap, InteriorLight, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{DOOR, LANDING_GEAR, LIFT, MESH, ROOM, ROOM_VOID, TURRET, WINDOW};
use crate::format::parts::{Part, PartId};
use crate::geometry::state::DOOR_OPEN;
use crate::geometry::voids::tie_of;
use crate::js::jsmath::log10;
use crate::render::lighting::{facade_light, interior_light, PREVIEW_AMBIENT};
use crate::render::scene::{preview_state, room_light_of, solid_faces, DoorsShown};
use crate::vec3::Vec3;
use std::collections::BTreeSet;
use std::sync::Arc;

/// The ambient light of a room with no power for its lights: nearly black (AuGLLight::AmbientDarkness, OpenShoresMain@063e763
/// src/lib/graphics/augllight.h:170-174).
pub const DARKNESS: f32 = 8.0 / 256.0;
/// Powered with its lights off, dim, and bright (:165-168, :195-205).
pub const DARK_ROOM: f32 = 12.0 / 256.0;
pub const DIM_ROOM: f32 = 0.2;
pub const BRIGHT_ROOM: f32 = 0.7;
/// The colors a dim and a bright room's figure is multiplied by: "Fluorescent Tube Cool White" and "Daylight" (OpenShoresMain@063e763 src/lib/graphics/augllight.cpp:37, :41).
pub const DIM_COLOR: [u8; 3] = [255, 249, 230];
pub const BRIGHT_COLOR: [u8; 3] = [249, 251, 255];

/// Over the eye, ft (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:10286).
pub const LIGHT_OVER_EYE_FT: f64 = 0.5;
/// The linear part of how it falls off (:10291).
pub const LIGHT_KL: f32 = 0.0065;
/// The cosines of a worn light's cone: full within 20 degrees of the look, nothing from 40 on (:10294-10295).
pub const CONE_FULL: f32 = 0.939692621;
pub const CONE_EDGE: f32 = 0.766;
/// Inside a ship or a building the reach is a quarter (:10286-10287).
pub const REACH_INSIDE: f32 = 0.25;

/// The part of the outside's ambient a sunlit room gets as well (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6944-6946).
const SUNLIT_SHARE: f32 = 0.85;

/// What the faces of one room are lit by. A few are no rooms: `OUTSIDE` and on, and the windows'. Their names begin with a character no
/// group's name is typed with, and they come first, in the order of `FIXED`.
#[derive(Clone, PartialEq, Debug)]
pub struct RoomLit {
    pub room: Text,
    pub ambient: [f32; 3],
    /// No sun shines in.
    pub suns_blocked: bool,
}

/// What lights the hull, the gear and all else that is in no room, seen from inside too (m_OpaqueVAOs and the rest, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:18060, :18137-18168).
pub const OUTSIDE: &str = "\u{1}outside";
/// The sun's color here, at its strength here.
pub const SUN: &str = "\u{1}sun";
/// The way to the sun in the ship's frame, at length 1, as it was when this was told. A turn of the ship alone tells nothing anew (`Outside::light_key`): for a ship that flies the page works it out itself.
pub const SUN_AT: &str = "\u{1}sunAt";
/// What is seen where there is no ship.
pub const SKY: &str = "\u{1}sky";
/// The ground's height in the ship's frame, in the first number, as it was when this was told; a ship that rises or falls has it in each frame (run.rs `Frame.ground`).
/// `suns_blocked` where there is none.
pub const GROUND: &str = "\u{1}ground";
/// Every window's own light, before its glow. The game draws the windows after the rooms and sets no light for them, so they have the last
/// room's (RenderWindowVAOs, :13554-13600; :18080): which that is, is a hash's choice there, and in part order here, as in render/scene.rs.
pub const WINDOWS: &str = "\u{1}windows";
/// The page reads the first six by their places (app: preview/aboard-light.ts). How much of the stars the day hides isn't among them: the page works that out for each picture by the eye (app: preview/flying.ts `draw`), as the game does.
pub const FIXED: [&str; 6] = [OUTSIDE, SUN, SUN_AT, SKY, GROUND, WINDOWS];
/// Before the name of the room that makes a window glow, or of how a window of no room is lit; `ambient` is the glow then.
pub const WINDOW_OF: &str = "\u{1}window ";

/// A yellow star's light, as the game's own sun is (DaStar::SunColor, src/lib/atom/entities/celestial/dastar.cpp).
const SUN_COLOR: [u8; 3] = [255, 233, 213];
/// No light of the sun gets deeper than this: 1000 m (OpenShoresMain@063e763 src/lib/util/audef.h:1470-1473).
const SEA_DARK_FT: f64 = 3_280.839_895_013_12;
/// The colors behind the ship: choices of ours, but for the sea's, which is a habitable world's (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworld.cpp:588-592).
const SKY_AIR: [f32; 3] = [0.45, 0.62, 0.85];
const SKY_SPACE: [f32; 3] = [0.012, 0.012, 0.02];
const SKY_SEA: [f32; 3] = [0.1, 0.31, 0.435];

/// A light that is worn, a cone.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Lamp {
    pub at: Vec3,
    /// The way it shines, at length 1.
    pub toward: Vec3,
    pub color: [u8; 3],
    /// 1 / reach².
    pub kq: f32,
    pub kl: f32,
    /// The cosines of where it is full and where it ends; the shader goes smoothly from one to the other.
    pub full: f32,
    pub edge: f32,
}

/// What in the ship the light goes by, which stays the same for a whole run.
pub struct Fittings {
    lit: Lit,
    switched: BTreeSet<Text>,
}

impl Fittings {
    pub fn of(copy: &Arc<Design>) -> Fittings {
        Fittings { lit: Lit::of(copy), switched: switched(copy) }
    }
}

/// In part order.
struct Lit {
    /// The groups of the room meshes, whether the sun comes in (AuScRoom::InteriorIsSunlit): m_SunlitRooms and m_RoomNames.
    rooms: Vec<(Text, bool)>,
    /// The groups of the lifts' cars.
    cars: Vec<Text>,
    /// m_DoorRooms: the group of the first room void tied to a door's Open state (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3312-3328).
    doors: IdMap<Text>,
    /// m_WindowRooms: the name a window's glow goes by (:3421-3425).
    windows: IdMap<Text>,
}

fn group_of(p: &Part) -> Text {
    group_name_of(p).map_or_else(|| "".into(), |n| Text::from_units(&n))
}

impl Lit {
    fn of(copy: &Arc<Design>) -> Lit {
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

    fn is_room(&self, name: &Text) -> bool {
        self.rooms.iter().any(|r| r.0 == *name) || self.cars.contains(name)
    }

    /// The entry a window glows by: its room's, or for a front that hides no room one of three.
    fn window(&self, ship_has: impl Fn(&Text) -> bool, name: &Text) -> Text {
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

/// The lights of a window of no room.
const FRONTS: [(&str, f64); 3] =
    [("\u{1}front dark", interior_light::DARK), ("\u{1}front bright", interior_light::BRIGHT), ("\u{1}front dim", interior_light::DIM)];

/// The names of the room voids, which are the rooms a light can be switched in (m_RoomLightStates, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14103-14112).
fn switched(copy: &Arc<Design>) -> BTreeSet<Text> {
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

/// The parts the ship keeps and never draws (IsVisibleInFinalModel, OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:3861 and on): icon parts, spots, posts, voids. The page draws
/// some of them, as the designer does, and hides them while the ship runs. Doors and gear are there in one state or another.
pub fn unseen(copy: &Arc<Design>) -> Result<Vec<PartId>, SohError> {
    let mut out = vec![];
    for p in live(copy).filter(|p| !matches!(p.ty, DOOR | LANDING_GEAR | LIFT | TURRET)) {
        if solid_faces(p, preview_state(), true, &DoorsShown::new())?.is_none() {
            out.push(p.id);
        }
    }
    Ok(out)
}

/// `k` times a color, as the game has it: a double's product kept as a float.
fn tinted(k: f32, color: [u8; 3]) -> [f32; 3] {
    color.map(|c| (f64::from(k) * (f64::from(c) / 255.0)) as f32)
}

/// Sunlight on level ground, and the sun's own strength, 0 to 1 (DaWorldGlobe::QuerySunlight, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:8227-8278; DaWorldLL::ComputeSunLight,
/// OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:4773-4812): 1 at noon in the zone where people live, less with the sun lower, and less under water (DaStar::LightAttenuation, OpenShoresMain@063e763 src/lib/atom/entities/celestial/dastar.cpp:2887-2902).
fn sunlight(o: &Outside) -> (f32, f32) {
    if !o.sunlit {
        return (0.0, 0.0);
    }
    let share = o.day_share() as f32;
    if share <= 0.0 {
        return (0.0, 1.0);
    }
    let deep = o.water_depth_ft / SEA_DARK_FT;
    let through = if deep > 1.0 { 0.0 } else { 1.0 - log10(deep * 9.0 + 1.0) };
    let strength = (through * through) as f32;
    // The shader over a world takes the sun's height in once more (OpenShoresMain@063e763 src/lib/graphics/resources/shaders/H_SunLightGlobe.glsl:245-250).
    let low = strength * o.sun_height;
    // From the day over to space.
    if share >= 1.0 { (low, low) } else { (low * share, 1.0 + (low - 1.0) * share) }
}

/// Every light there is now (DaSc::InteriorAmbientLight, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:6894-6962): `DARKNESS` in all the rooms without power, but where a
/// room lets the sun in the light outside is added. Always the same names in the same order for one ship.
pub fn rooms_lit(ship: &Ship, of: &Fittings, o: &Outside) -> Vec<RoomLit> {
    let (l, has) = (&of.lit, &of.switched);
    let on = ship.power.on();
    let (on_ground, sun) = sunlight(o);
    // Starlight and, in a world's air, sunlight (DaAtom::SceneRenderParameters, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:7533-7580). Starlight goes by how many stars are near
    // the place in space; where no place is known, it is the game's own figure for a ship in no solar system (:7537).
    // Low over a globe it is always that one: Drydock's planets are in no place of the galaxy.
    let day = o.day_share() as f32;
    let own = PREVIEW_AMBIENT as f32;
    let stars = if day >= 1.0 { own } else { o.starlight.map_or(own, |s| s + (own - s) * day) };
    let outside = [(stars + on_ground).clamp(0.0, 1.0); 3];

    let light = |name: &Text| if has.contains(name) { ship.lights.get(name).copied().unwrap_or(InteriorLight::Dark) } else { InteriorLight::Dark };
    let room = |name: &Text| {
        let sunlit = l.rooms.iter().any(|r| r.0 == *name && r.1);
        let own = match light(name) {
            _ if !on => [DARKNESS; 3],
            InteriorLight::Bright => tinted(BRIGHT_ROOM, BRIGHT_COLOR),
            InteriorLight::Dim => tinted(DIM_ROOM, DIM_COLOR),
            InteriorLight::Dark => [DARK_ROOM; 3],
        };
        let share = if sunlit { SUNLIT_SHARE } else { 0.0 };
        let ambient = std::array::from_fn(|k| (own[k] + outside[k] * share).clamp(0.0, 1.0));
        RoomLit { room: name.clone(), ambient, suns_blocked: !sunlit || !o.sunlit }
    };
    // WindowSurfaceGlow, :6840-6892; no power, no glow (:13594-13599).
    let glow = |light: InteriorLight| match light {
        InteriorLight::Bright if on => tinted(BRIGHT_ROOM, BRIGHT_COLOR),
        InteriorLight::Dim if on => tinted(DIM_ROOM, DIM_COLOR),
        _ => [0.0; 3],
    };
    let entry = |name: &str, ambient: [f32; 3], suns_blocked: bool| RoomLit { room: name.into(), ambient, suns_blocked };

    let sky = match o.setting {
        Setting::Space => SKY_SPACE,
        Setting::Water => SKY_SEA.map(|c| c * outside[0]),
        Setting::Ground | Setting::Air if o.air_density <= 0.0 => SKY_SPACE,
        Setting::Ground | Setting::Air if day >= 1.0 => SKY_AIR.map(|c| c * outside[0]),
        Setting::Ground | Setting::Air => std::array::from_fn(|k| SKY_SPACE[k] + (SKY_AIR[k] * outside[0] - SKY_SPACE[k]) * day),
    };
    let star = o.world.star_of(&o.lies.place);
    let sun_color = if star == HOME_STAR { SUN_COLOR } else { o.world.stars[star].color };
    // The rooms the sun comes into are drawn before the others, and the lifts before both (:18066-18075).
    let last = l.rooms.iter().rev().find(|r| !r.1).or(l.rooms.last()).map(|r| &r.0).or(l.cars.last());
    let mut out = vec![
        entry(OUTSIDE, outside, !o.sunlit),
        entry(SUN, tinted(sun, sun_color), !o.sunlit),
        entry(SUN_AT, o.to_sun.map(|x| x as f32), !o.sunlit),
        entry(SKY, sky, !o.sunlit),
        entry(GROUND, [o.ground_z.unwrap_or(0.0) as f32, 0.0, 0.0], o.ground_z.is_none()),
        entry(WINDOWS, last.map_or(outside, |name| room(name).ambient), !o.sunlit),
    ];
    let mut told: BTreeSet<Text> = BTreeSet::new();
    let nothing: Text = "".into();
    for name in l.rooms.iter().map(|r| &r.0).chain(&l.cars).chain(l.doors.values()).chain([&nothing]) {
        if told.insert(name.clone()) {
            out.push(room(name));
        }
    }
    for name in l.windows.values() {
        let by = l.window(|n| has.contains(n), name);
        if told.insert(by.clone()) {
            let front = FRONTS.iter().find(|f| by == *f.0).map(|f| f.1);
            let lit = match front {
                Some(x) if x == interior_light::BRIGHT => InteriorLight::Bright,
                Some(x) if x == interior_light::DIM => InteriorLight::Dim,
                Some(_) => InteriorLight::Dark,
                None => light(name),
            };
            out.push(RoomLit { room: by, ambient: glow(lit), suns_blocked: !o.sunlit });
        }
    }
    out
}

/// The light of the suit the body wears, None when it is off or there is none (DaPerson::GetRenderLightsRecursive, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:10270-10303):
/// from over the eye, along the look. It shines through walls, as every lamp of the game's does unless the player turned its lamp shadows on
/// (OpenShoresMain@063e763 src/lib/global/core/auglobal.cpp:311). A suit's doesn't flicker (AuItem::LightFlicker, OpenShoresMain@063e763 src/lib/data/economy/auitem.cpp:2211-2240).
pub fn suit_light(b: &Body) -> Option<Lamp> {
    let worn = b.of.worn.light.filter(|_| b.light_on)?;
    let inside = b.parent == In::Ship && b.around.place != Where::Outside;
    let reach = worn.reach_ft * if inside { REACH_INSIDE } else { 1.0 };
    let [x, y, z] = eye(b);
    Some(Lamp {
        at: place_out_of(&b.at, &[x, y, z + LIGHT_OVER_EYE_FT]),
        toward: out_of(&b.at, &look(b)),
        color: worn.color,
        kq: 1.0 / (reach * reach),
        kl: LIGHT_KL,
        full: CONE_FULL,
        edge: CONE_EDGE,
    })
}
