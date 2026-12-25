// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the three scopes share: sensors, fire control and the transporter show the same blips the same way, each with its own things round them.
//! Fire control's is the model (OpenShoresMain@063e763 src/lib/atom/parts/dpstationweapon.cpp:524-769); the blips' drawing is OpenShoresMain@063e763 src/lib/atom/systems/ausensorblip.cpp:628-944.
//!
//! The one target is a ship of nobody's empire, neutral; what is aboard is the user's own. So the filters of cities, planets, stars, enemies and friends change nothing but their buttons.
//!
//! The game scans once a second and draws what it found then; here what is drawn is always what is there now.

use crate::preview::asks::arc_tangent;
use crate::preview::given::DEG2RAD;
use crate::preview::sees::Sees;
use crate::preview::ship::Ship;
use crate::preview::turning::{out_of, place_into, place_out_of, placed, rotation_of_plane, turned_about, turned_about_x};
use super::Desk;
use crate::build::kit::grouped;
use crate::checks::calc::{fround, FEET_PER_MOON_ORBIT};
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::geometry::rasterise::fuzzy_zero;
use crate::js::jsmath::{acos, cos, sin};
use crate::model::mat4::Mat4;
use crate::render::pane::{rounded, solid, At, Lies, Pane, Rect, Rgba8, Screen, Type};
use crate::render::sampler::game_image;
use crate::vec3::{cross, distance, dot, unit_div_or_x, Vec3};
use std::f64::consts::PI;

/// FeetPerOrbit, FeetPerAu, FeetPerSolarSystem, FeetPerParsec (OpenShoresMain@063e763 src/lib/util/audef.h:1354-1403).
pub const FEET_PER_ORBIT: f64 = 214_800.0 * FEET_PER_METER;
const FEET_PER_AU: f64 = FEET_PER_ORBIT * 4.0;
const FEET_PER_SOLAR_SYSTEM: f64 = 33.0 * FEET_PER_ORBIT * 1.5;
const FEET_PER_PARSEC: f64 = FEET_PER_SOLAR_SYSTEM * 10.0;

/// What every scope's screen begins as.
pub const DARK: [u8; 3] = [0, 0, 32];
/// The screen of sensors and fire control (sc_ScreenFrame.png), and where it is put.
pub const SCREEN_PX: [i32; 2] = [227, 119];
pub const SCREEN_AT: [i32; 2] = [24, 5];

/// How far a click may be from a blip, in pixels.
const NEAR_PX: f64 = 5.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Who {
    /// `Sees.target`.
    Target,
    /// A transporter of this ship that is on, by its station.
    Room(PartId),
    /// One of the crew, by their berth.
    Person(PartId),
}

/// Which filter a blip answers to besides that of its stance.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sort {
    Ship,
    Station,
    /// None of the scope's own.
    Other,
}

/// AuSensorBlip.
#[derive(Clone, PartialEq, Debug)]
pub struct Blip {
    pub who: Who,
    pub sort: Sort,
    /// EnvLocation: in the frame of `Sees`, not in the ship's.
    pub at: Vec3,
    pub picture: &'static str,
    /// ScreenName, written beside the chosen one.
    pub name: String,
}

/// What a scope is to show: how far it sees, and what is there.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Scan {
    pub range_ft: f32,
    pub blips: Vec<Blip>,
}

/// The view and the filters of one scope.
#[derive(Clone, PartialEq, Debug)]
pub struct Scope {
    pub ships: bool,
    pub stations: bool,
    pub cities: bool,
    pub planets: bool,
    pub stars: bool,
    pub empire: bool,
    pub enemies: bool,
    pub friends: bool,
    pub neutrals: bool,
    /// m_fRot, about x, y and z.
    pub turned: Vec3,
    /// m_fScale: feet from the middle to the upper edge.
    pub reach_ft: f32,
    /// What ZoomNormal makes of it.
    pub normal_ft: f64,
    /// m_SelBlip, as it was when it was last seen (`keep_up`).
    pub chosen: Option<Blip>,
}

/// What fire control writes beside the chosen blip (`targetType` and `targetE`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OnTarget {
    Beams(u32),
    Rounds(u32),
    Missiles(u32),
    Rockets(u32),
    Bombs(u32),
    Tractor { in_range: bool },
}

impl OnTarget {
    /// `hits`: the fifth of the target's lines (OpenShoresMain@063e763 src/lib/atom/systems/ausensorblip.cpp:775-932).
    fn words(self, hits: &str) -> String {
        match self {
            OnTarget::Beams(n) => format!("{n} beams at target\n{hits}"),
            OnTarget::Rounds(n) => format!("{n} rounds at target\n{hits}"),
            OnTarget::Missiles(n) => format!("{n} missiles at target\n{hits}"),
            OnTarget::Rockets(n) => format!("{n} rockets at target\n{hits}"),
            OnTarget::Bombs(n) => format!("{n} bombs on target\n{hits}"),
            OnTarget::Tractor { in_range } => format!("{}\n{hits}", if in_range { "In Range" } else { "Too Far" }),
        }
    }
}

/// Where the words of the chosen blip stand.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Words {
    /// Right of it, with what fire control adds a line below.
    Beside(Option<OnTarget>),
    /// In the upper left corner, as the transporter has them.
    Corner,
}

/// The view's controls, the same on all three.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Up,
    Down,
    Left,
    Right,
    Top,
    ToTarget,
    ZoomIn,
    ZoomOut,
    ZoomNormal,
}

// ------------------------------------------------------------------ the ship and what it sees

/// EnvTransform: from the ship's frame to that of what stands outside. **All the scopes know of how the ship lies, and where.**
pub fn surroundings(ship: &Ship) -> Mat4 {
    ship.works.motion.lies().matrix()
}

/// Whether a scan finds the target: the sensors work, and it is nearer than `within_ft` (OpenShoresMain@063e763 src/lib/atom/parts/dpstationweapon.cpp:2100-2122).
pub fn target_seen(ship: &Ship, sees: &Sees, within_ft: f32) -> bool {
    ship.sensors_work() && sees.target.as_ref().is_some_and(|t| distance(&t.at, &place_out_of(&surroundings(ship), &[0.0; 3])) < f64::from(within_ft))
}

/// The target's blip, if it is seen. What a design counts as the game says by its drives (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:10318-10343).
pub fn target(d: &Desk<'_>, within_ft: f32) -> Option<Blip> {
    let t = d.sees.target.as_ref().filter(|_| target_seen(d.ship, d.sees, within_ft))?;
    let (sort, picture) = match t.kind.as_str() {
        "Spaceship" => (Sort::Ship, "BlipSpaceshipNeutral.png"),
        "Starship" => (Sort::Ship, "BlipStarshipNeutral.png"),
        // A hull without drives is reported as a station too.
        _ => (Sort::Station, "BlipSpaceportNeutral.png"),
    };
    Some(Blip { who: Who::Target, sort, at: t.at, picture, name: t.screen_name() })
}

/// DaVessel::LockOn (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.h:2457-2475).
impl Ship {
    /// `by_person`: the crew then leave it alone.
    pub fn lock_on(&mut self, by_person: bool) {
        (self.works.locked, self.works.locked_by_person) = (true, by_person);
    }
    pub fn unlock(&mut self) {
        (self.works.locked, self.works.locked_by_person) = (false, false);
    }
}

/// Whether the ship is locked on to something that is there.
pub fn locked(d: &Desk<'_>) -> bool {
    d.ship.works.locked && d.sees.target.is_some()
}

// ------------------------------------------------------------------ the scope

/// The scope's way from the frame of `Sees` to the pixels of a pane.
struct Project {
    ship: Mat4,
    view: Mat4,
    middle: [f64; 2],
    /// Pixels a foot.
    scale: f64,
}

impl Project {
    fn new(s: &Scope, ship: &Ship, [w, h]: [i32; 2]) -> Project {
        let middle = [f64::from(w) / 2.0, f64::from(h) / 2.0];
        Project { ship: surroundings(ship), view: placed(&[0.0; 3], &s.turned), middle, scale: middle[1] / f64::from(s.reach_ft) }
    }
    /// Of a place in the ship's frame; the depth is of no use to anyone.
    fn within(&self, p: &Vec3) -> [f64; 2] {
        let v = out_of(&self.view, p);
        [self.middle[0] + v[0] * self.scale, self.middle[1] - v[1] * self.scale]
    }
    fn outside(&self, at: &Vec3) -> [f64; 2] {
        self.within(&place_into(&self.ship, at))
    }
}

/// To the nearest pixel, and not so far out that a few more would be too many.
fn pixel(p: [f64; 2]) -> At {
    p.map(|x| rounded(x.clamp(-2e9, 2e9)))
}

impl Scope {
    /// As the constructors of sensors and fire control leave it but for the stances: forward is up, one orbit up to the edge.
    pub fn new() -> Scope {
        Scope {
            ships: true,
            stations: true,
            cities: true,
            planets: true,
            stars: true,
            empire: true,
            enemies: true,
            friends: true,
            neutrals: true,
            turned: [0.0; 3],
            reach_ft: FEET_PER_ORBIT as f32,
            normal_ft: FEET_PER_ORBIT,
            chosen: None,
        }
    }

    /// TestStance and the scope's own filters.
    fn shows(&self, b: &Blip) -> bool {
        let stance = if b.who == Who::Target { self.neutrals } else { self.empire };
        stance
            && match b.sort {
                Sort::Ship => self.ships,
                Sort::Station => self.stations,
                Sort::Other => true,
            }
    }

    /// The range circle, the axes and the blips onto the screen's pane, without its frame. Where the chosen blip is drawn; None if it isn't.
    pub fn paint(&self, d: &Desk<'_>, on: &mut Pane, scan: &Scan, words: Words) -> Option<At> {
        let to = Project::new(self, d.ship, [on.w(), on.h()]);
        // Half the pane's height is cut to whole pixels here and nowhere else, so the circle is a little smaller than the axes.
        let feet_per_pixel = self.reach_ft / (on.h() / 2) as f32;
        let radius = f64::from(scan.range_ft / feet_per_pixel);
        let [mx, my] = to.middle;
        if let Some(t) = game_image("SensorRange.png") {
            on.picture_in([mx - radius, my - radius, radius * 2.0, radius * 2.0], &t, false);
        }
        let middle = pixel(to.middle);
        for axis in 0..3 {
            for (way, strength) in [(1.0, 192), (-1.0, 64)] {
                let (mut end, mut color) = ([0.0; 3], [0; 3]);
                end[axis] = f64::from(scan.range_ft) * way;
                color[axis] = strength;
                on.line(middle, pixel(to.within(&end)), 0, solid(color));
            }
        }

        // All stems first, so that blips lie over them.
        let shown = || scan.blips.iter().filter(|b| self.shows(b));
        for b in shown() {
            let (at, foot) = (pixel(to.outside(&b.at)), pixel(to.outside(&[b.at[0], b.at[1], 0.0])));
            if at != foot {
                on.line(foot, at, 0, solid([0, 0, if b.at[2] > 0.0 { 192 } else { 96 }]));
            }
        }
        let mut chosen_at = None;
        for b in shown() {
            let at = pixel(to.outside(&b.at));
            let [x, y] = at;
            if let Some(t) = game_image(b.picture) {
                on.picture([x - t.w as i32 / 2, y - t.h as i32 / 2], &t);
            }
            if let Some(c) = self.chosen.as_ref().filter(|c| c.who == b.who) {
                chosen_at = Some(at);
                brackets(on, at);
                let far = distance(&b.at, &place_out_of(&to.ship, &d.at));
                let s = format!("{} {}", c.name, big_number(far));
                let mut write = |x, y, s: &str| on.text(Rect::new(x, y, 10, 10), Lies::TOP_LEFT.let_out(), s, Type::points(7.0), [0, 192, 192]);
                match words {
                    Words::Corner => write(1, 1, &s),
                    Words::Beside(more) => {
                        write(x + 9, y - 5, &s);
                        if let (Some(more), Some(t)) = (more, &d.sees.target) {
                            write(x + 9, y + 5, &more.words(t.lines().get(4).map_or("", |l| l)));
                        }
                    }
                }
            }
            if b.who == Who::Target && d.ship.works.locked {
                const RED: Rgba8 = [255, 0, 0, 255];
                for [i, j] in [[-1, 0], [1, 0], [0, -1], [0, 1]] {
                    on.line([x + 5 * i, y + 5 * j], [x + 11 * i, y + 11 * j], 0, RED);
                }
            }
        }
        chosen_at
    }

    /// The chosen blip as the scan has it now: the user may have put the target elsewhere, or another ship in its place. One that isn't seen stays as it was.
    pub fn keep_up(&mut self, scan: &Scan) {
        if let Some(c) = &mut self.chosen {
            if let Some(b) = scan.blips.iter().find(|b| b.who == c.who) {
                c.clone_from(b);
            }
        }
    }

    /// The blip nearest to a click, within five pixels, or none (SelectNearest and FindClosestDisplayBlip, dpstationweapon.cpp:1802-1915). `size`: of the screen. The mask is asked before
    /// (`hits::in_screen`).
    pub fn choose(&mut self, d: &Desk<'_>, size: [i32; 2], scan: &Scan, at: At) {
        let to = Project::new(self, d.ship, size);
        let mut best: Option<(f64, &Blip)> = None;
        for b in scan.blips.iter().filter(|b| self.shows(b)) {
            let p = to.outside(&b.at);
            let far = (p[0] - f64::from(at[0])).hypot(p[1] - f64::from(at[1]));
            if best.is_none_or(|(least, _)| far < least) {
                best = Some((far, b));
            }
        }
        self.chosen = best.filter(|(far, _)| *far <= NEAR_PX).map(|(_, b)| b.clone());
    }

    pub fn look(&mut self, d: &Desk<'_>, how: View) {
        const STEP: f64 = 5.0 * DEG2RAD;
        const X: Vec3 = [1.0, 0.0, 0.0];
        const Y: Vec3 = [0.0, 1.0, 0.0];
        let now = placed(&[0.0; 3], &self.turned);
        // About the screen's own x, after the view; about the ship's z, before it.
        let tipped = |by: f64| rotation_of_plane(&turned_about_x(&out_of(&now, &X), by), &turned_about_x(&out_of(&now, &Y), by));
        let spun = |by: f64| rotation_of_plane(&out_of(&now, &turned_about_z(&X, by)), &out_of(&now, &turned_about_z(&Y, by)));
        match how {
            View::Up => self.turned = tipped(STEP),
            View::Down => self.turned = tipped(-STEP),
            View::Left => self.turned = spun(STEP),
            View::Right => self.turned = spun(-STEP),
            View::Top => self.turned = [0.0; 3],
            View::ToTarget => {
                if let Some(b) = &self.chosen {
                    self.turned = turned_to(&place_into(&surroundings(d.ship), &b.at));
                }
            }
            View::ZoomIn => {
                if self.reach_ft >= 2.0 {
                    self.reach_ft = snapped(self.reach_ft / 2.0);
                }
                self.reach_ft = self.reach_ft.max(1.0);
            }
            View::ZoomOut => {
                if f64::from(self.reach_ft) < FEET_PER_SOLAR_SYSTEM {
                    self.reach_ft = snapped(self.reach_ft * 2.0);
                }
            }
            View::ZoomNormal => self.reach_ft = self.normal_ft as f32,
        }
    }
}

/// Close to an orbit it is one, and so on. The moon's is the transporter's alone, and no other scope comes near it by halves and doubles of an orbit.
fn snapped(ft: f32) -> f32 {
    [(FEET_PER_MOON_ORBIT, 100.0), (FEET_PER_ORBIT, 100.0), (FEET_PER_AU, 1000.0)].iter().find(|(whole, near)| (f64::from(ft) - whole).abs() < *near).map_or(ft, |(whole, _)| *whole as f32)
}

/// RotateZ on the identity, then Project.
fn turned_about_z(v: &Vec3, a: f64) -> Vec3 {
    let (c, s) = (cos(a), sin(a));
    [c * v[0] - s * v[1], s * v[0] + c * v[1], v[2]]
}

/// The view that has a place of the ship's frame in its middle, straight ahead, and the ship's up as far up as it goes (CI_RotateToTarget, dpstationweapon.cpp:1727-1764, with GetAlignmentTransform,
/// OpenShoresMain@063e763 src/lib/math/aupoint.cpp:224-256).
fn turned_to(place: &Vec3) -> Vec3 {
    const AHEAD: Vec3 = [0.0, 0.0, -1.0];
    let v = unit_div_or_x(place);
    let axis = cross(&AHEAD, &v);
    let d = dot(&AHEAD, &v);
    let aligned = |p: Vec3| {
        if axis != [0.0; 3] {
            let angle = if d >= 1.0 {
                0.0
            } else if d <= -1.0 {
                PI
            } else {
                acos(d)
            };
            turned_about(&p, -angle, &unit_div_or_x(&axis))
        } else if d < 0.0 {
            turned_about_x(&p, PI)
        } else {
            p
        }
    };
    let up = aligned([0.0, 0.0, 1.0]);
    let level = if fuzzy_zero(up[0]) && fuzzy_zero(up[1]) { 0.0 } else { PI / 2.0 - arc_tangent(up[0], up[1]) };
    let [x, y] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]].map(|p| turned_about_z(&aligned(p), level));
    rotation_of_plane(&x, &y)
}

/// Round what is chosen, a bracket on each side.
fn brackets(on: &mut Pane, [x, y]: At) {
    const CYAN: Rgba8 = [0, 255, 255, 255];
    for side in [-1, 1] {
        let (near, far) = (x + 5 * side, x + 7 * side);
        on.line([near, y - 5], [far, y - 5], 0, CYAN);
        on.line([far, y - 5], [far, y + 5], 0, CYAN);
        on.line([far, y + 5], [near, y + 5], 0, CYAN);
    }
}

/// FormatBigNumber: feet as meters, or au, or parsecs (OpenShoresMain@063e763 src/lib/atom/systems/ausensorblip.cpp:167-178).
pub fn big_number(ft: f64) -> String {
    if ft < FEET_PER_ORBIT {
        format!("{}m", grouped((ft / FEET_PER_METER).round() as usize))
    } else if ft < FEET_PER_PARSEC {
        format!("{}au", six_digits(fround(ft / FEET_PER_AU, 0.001)))
    } else {
        format!("{}pc", six_digits(fround(ft / FEET_PER_PARSEC, 0.001)))
    }
}

/// A number as Qt writes it unasked: six digits that count, and no zeros at the end. For those from a hundredth to 999,999.
fn six_digits(x: f64) -> String {
    let whole = format!("{}", x.trunc()).len();
    let s = format!("{:.*}", 6_usize.saturating_sub(whole), x);
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s }
}

/// A button of two states.
pub fn put_switch(to: &mut Screen, [x, y]: [i32; 2], on: bool, [yes, no]: [&str; 2]) {
    to.put_picture(x, y, if on { yes } else { no });
}

/// The four stances of sensors and fire control, in the upper left corner of the screen.
pub fn put_stances(to: &mut Screen, s: &Scope) {
    put_switch(to, [75, 120], s.empire, ["sc_EmpireOn.png", "sc_EmpireOff.png"]);
    put_switch(to, [47, 109], s.enemies, ["sc_EnemyOn.png", "sc_EnemyOff.png"]);
    put_switch(to, [65, 117], s.friends, ["sc_FriendOn.png", "sc_FriendOff.png"]);
    put_switch(to, [56, 113], s.neutrals, ["sc_NeutralOn.png", "sc_NeutralOff.png"]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_view_to_a_place_has_it_straight_ahead_and_up_up() {
        for place in [[3.0, 4.0, 5.0], [0.0, 10.0, 0.0], [-7.0, -1.0, 2.0], [0.0, 0.0, 5.0], [0.0, 0.0, -5.0]] {
            let view = placed(&[0.0; 3], &turned_to(&place));
            let v = out_of(&view, &unit_div_or_x(&place));
            assert!(v[0].abs() < 1e-6 && v[1].abs() < 1e-6 && v[2] < 0.0, "{place:?} is at {v:?}");
            let up = out_of(&view, &[0.0, 0.0, 1.0]);
            assert!(up[0].abs() < 1e-6 && up[1] > -1e-6, "{place:?} has up at {up:?}");
        }
    }

    #[test]
    fn distances_as_the_game_writes_them() {
        assert_eq!(big_number(12_345.0 * FEET_PER_METER), "12,345m");
        assert_eq!(big_number(FEET_PER_AU * 1.5), "1.5au");
        assert_eq!(big_number(FEET_PER_AU * 12.3456), "12.346au");
        assert_eq!(big_number(FEET_PER_PARSEC * 2.0), "2pc");
    }

    #[test]
    fn a_reach_near_an_orbit_is_one() {
        assert_eq!(snapped(FEET_PER_ORBIT as f32 + 50.0), FEET_PER_ORBIT as f32);
        assert_eq!(snapped(1000.0), 1000.0);
    }

    #[test]
    fn forward_is_up_on_a_new_scope() {
        let to = Project { ship: crate::model::mat4::identity(), view: placed(&[0.0; 3], &[0.0; 3]), middle: [113.5, 59.5], scale: 59.5 / 100.0 };
        assert_eq!(pixel(to.within(&[0.0; 3])), [114, 60]);
        assert_eq!(pixel(to.within(&[0.0, 100.0, 7.0])), [114, 0]);
        assert_eq!(pixel(to.within(&[100.0, 0.0, 0.0])), [173, 60]);
    }
}
