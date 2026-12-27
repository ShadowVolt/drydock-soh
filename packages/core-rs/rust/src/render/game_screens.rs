// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What a ship's screens show once somebody is aboard, and a door's buttons.
//!
//! The game brings the alert and mission screens up to date for a player aboard alone (DaSc::AnimateAlertStatus and
//! AnimateMissionStatus, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15396-15763). A mission screen is six
//! panes, 122 by 16 pixels each, laid on MissionStatus.bmp; the lower display of an old-style console has the same ones and
//! an air gauge (DpConsole::AnimateDeviceObjects, OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:260-617).
//!
//! The same panes serve a ship that stands still and one that runs in Preview (preview/panels/lower.rs): what they say of the
//! systems and the air is `Aboard`, at rest here and live there. The letters are the station panels' (render/pane.rs `Face`).
//!
//! Drydock's own: on a ship that stands still the system, world and destination are left empty, as a design is nowhere; and where its alert isn't the hull's doing, the pane for the systems has its color but names none, since which one fails isn't known.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::DOOR;
use crate::format::parts::PartId;
use crate::format::units::FEET_PER_METER;
use crate::checks::report::live;
use crate::geometry::state::stored_state;
use crate::js::jsnum::js_round;
use crate::model::settings::{setting_of, SettingValue};
use crate::model::state_parts::{decode_door, DOOR_CLOSED};
use crate::planned::Makers;
use crate::render::preview_bridge::switches_of;
use crate::render::effect_clock::odd_second;
use crate::render::game_models::LOWER_CONSOLE_PICTURE;
use crate::render::pane::{solid, Lies, Pane, Rect, Rgb8, Screen, Type};
use crate::render::sampler::{game_image, Texture};
use crate::render::scene::locked_door_state;
use crate::geometry::state::{DOOR_LOCKED_CLOSED, DOOR_LOCKED_OPEN};
use crate::vec3::{distance, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    /// ALERT_CONDITION.
    pub enum Alert {
        Green = "green",
        Yellow = "yellow",
        Red = "red",
    }
}

/// How the screens stand.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Screens {
    pub alert: Alert,
    /// The share of the hull's hits that are gone, 0 to 1.
    pub damage: f64,
    /// SecIsOdd, which the blinking goes by.
    pub odd: bool,
}

/// Hits enough to tell a millionth of the hull from none.
const HITS: f64 = 1_000_000.0;

/// `damage` as whole hits out of HITS.
fn hits(damage: f64) -> f64 {
    js_round(damage.clamp(0.0, 1.0) * HITS)
}

/// Percent, OpenShoresMain@063e763 src/lib/util/audef.h:916-921: of what is left.
fn left_of(damage: f64) -> f64 {
    f64::from(((((HITS - hits(damage)) as f32) / HITS as f32) * 100.0).round())
}

/// AlertConditionOfStructure (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:11461-11492).
pub fn hull_alert(damage: f64) -> Alert {
    match left_of(damage) {
        ..=10.0 => Alert::Red,
        x if x < 50.0 => Alert::Yellow,
        _ => Alert::Green,
    }
}

impl Screens {
    /// The screens at `ms` on the game's clock, with the alert asked for or the hull's own. The hull's stands over a lesser one
    /// asked for, as a ship's alert is its worst (AlertCondition, OpenShoresMain@063e763
    /// src/lib/atom/entities/vehicles/davessel.cpp:11434-11459).
    pub fn new(alert: Option<Alert>, damage: f64, ms: f64) -> Screens {
        let hull = hull_alert(damage);
        let worse = |a: Alert| if a as u8 > hull as u8 { a } else { hull };
        Screens { alert: alert.map_or(hull, worse), damage, odd: odd_second(ms) }
    }
}

/// The alert screens' picture: dim on odd seconds (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:15408-15427; the files, :3199-3203).
pub fn alert_picture(s: &Screens) -> &'static str {
    match (s.alert, s.odd) {
        (Alert::Green, _) => "AlertGreen.png",
        (Alert::Yellow, false) => "AlertYellowBright.png",
        (Alert::Yellow, true) => "AlertYellowDim.png",
        (Alert::Red, false) => "AlertRedBright.png",
        (Alert::Red, true) => "AlertRedDim.png",
    }
}

/// QColor::setRgbF, read back in eighths of a byte's worth: kept in 16 bits, of which red() gives the upper 8.
fn rgb_f(c: [f32; 3]) -> Rgb8 {
    c.map(|x| ((x * 65535.0).round() as u32 >> 8) as u8)
}

/// QFont(TypefaceSans(), 7).
const SMALL: Type = Type::points(7.0);

/// A word in the upper left corner and what it says in the lower right.
fn words(p: &mut Pane, label: &str, label_ink: Rgb8, value: &str, value_ink: Rgb8) {
    p.text(p.all(), Lies::TOP_LEFT, label, SMALL, label_ink);
    p.text(p.all(), Lies::BOTTOM_RIGHT, value, SMALL, value_ink);
}

const PANE: [i32; 2] = [122, 16];
const LABEL: Rgb8 = [128; 3];
const VALUE: Rgb8 = [200; 3];

/// What the panes say of the ship beside its hull.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Aboard<'a> {
    /// AlertConditionOfSystems.
    pub systems: Alert,
    /// The system with the worst damage, and how much of it is left, in percent.
    pub worst: &'a str,
    pub left: i32,
    /// The pressure in the room of the one who looks, 0 to 200, and whether they can breathe there.
    pub air: i32,
    pub breathable: bool,
    /// It burns or corrodes, which is red whatever is left of the hull (IsAnyConditionVisible).
    pub burns: bool,
    pub place: Whereabouts<'a>,
}

/// Where the ship is and goes.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Whereabouts<'a> {
    /// Names; empty for none.
    pub system: &'a str,
    pub world: &'a str,
    /// The next waypoint's name, and whether it is in another system, which is blue.
    pub dest: Option<(&'a str, bool)>,
    /// To arrive, in seconds; 0 without a course or at rest.
    pub seconds: u32,
}

impl Aboard<'_> {
    /// A ship that stands still: no system fails, but the alert asked for shows, and the air is at the half pressure a ship starts with.
    fn at_rest(s: &Screens) -> Aboard<'static> {
        Aboard { systems: if s.alert == hull_alert(s.damage) { Alert::Green } else { s.alert }, worst: "Systems", left: 100, air: 100, breathable: true, burns: false, place: Whereabouts::default() }
    }

    /// Whether anything on the screens goes by the second; else they needn't be painted again for it.
    pub fn blinks(&self, s: &Screens) -> bool {
        self.systems != Alert::Green || self.structure(s) != Alert::Green || air_alert(self) != Alert::Green
    }

    fn structure(&self, s: &Screens) -> Alert {
        if self.burns { Alert::Red } else { hull_alert(s.damage) }
    }
}

/// Of the air gauge: it warns within 10% of what can't be breathed.
fn air_alert(a: &Aboard<'_>) -> Alert {
    match a.breathable {
        false => Alert::Red,
        true if !(50..=150).contains(&a.air) => Alert::Yellow,
        true => Alert::Green,
    }
}

/// "Condition of Worst System".
fn systems_pane(a: &Aboard<'_>, odd: bool) -> Pane {
    let (fill, ink) = match (a.systems, odd) {
        (Alert::Green, _) => ([0, 255, 0], [0, 32, 0]),
        (Alert::Yellow, true) => ([255, 192, 32], [32, 24, 3]),
        (Alert::Yellow, false) => ([128, 96, 16], [32, 24, 3]),
        (Alert::Red, true) => ([255, 0, 0], [32, 0, 0]),
        (Alert::Red, false) => ([128, 0, 0], [32, 0, 0]),
    };
    let mut p = Pane::new(PANE[0], PANE[1], fill);
    words(&mut p, a.worst, ink, &format!("{}%", a.left), ink);
    p
}

/// The ground and the bar of a gauge, dark and bright by turns when it warns; `calm` is what it has when it doesn't.
fn gauge(alert: Alert, odd: bool, calm: [[f32; 3]; 2]) -> [Rgb8; 2] {
    match (alert, odd) {
        (Alert::Green, _) => calm,
        (Alert::Yellow, true) => [[0.2, 0.14, 0.04], [1.0, 0.7, 0.2]],
        (Alert::Yellow, false) => [[0.1, 0.07, 0.02], [0.5, 0.35, 0.1]],
        (Alert::Red, true) => [[0.2, 0.04, 0.04], [1.0, 0.2, 0.2]],
        (Alert::Red, false) => [[0.1, 0.02, 0.02], [0.5, 0.1, 0.1]],
    }
    .map(rgb_f)
}

/// "Structural Health as a percentage", `w` wide.
fn structure_pane(s: &Screens, alert: Alert, w: i32) -> Pane {
    let gone = hits(s.damage);
    let mut left = if gone < HITS { left_of(s.damage) } else { 0.0 };
    if left == 0.0 && gone < HITS {
        left = 1.0;
    } else if gone > 0.0 && left == 100.0 {
        left = 99.0;
    }
    let [bg, fg] = gauge(alert, s.odd, [[0.04, 0.04, 0.2], [0.2, 0.2, 1.0]]);
    let mut p = Pane::new(w, PANE[1], bg);
    let mut right = w * left as i32 / 100;
    if right == 0 && left > 0.0 {
        right = 1;
    } else if gone > 0.0 && right == w {
        right = w - 1;
    }
    // Up to and with `right`, as QRect::setRight counts.
    p.fill(Rect::new(0, 0, right + 1, PANE[1]), solid(fg));
    words(&mut p, "Structure", LABEL, &format!("{left}%"), VALUE);
    p
}

/// A pane with a word and what it says, on black.
fn plain_pane(label: &str, value: &str, ink: Rgb8) -> Pane {
    let mut p = Pane::new(PANE[0], PANE[1], [0; 3]);
    words(&mut p, label, LABEL, value, ink);
    p
}

/// Hours only when there are any, and as many digits as they need (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15635-15656).
fn time_words(seconds: u32) -> String {
    let [h, m, s] = [seconds / 3600, seconds / 60 % 60, seconds % 60];
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m:02}:{s:02}") }
}

/// The air gauge of a console's lower display (OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:573-625).
fn air_pane(a: &Aboard<'_>, odd: bool) -> Pane {
    let [bg, fg] = gauge(air_alert(a), odd, [[0.04, 0.2, 0.04], [0.2, 1.0, 0.2]]);
    let h = PANE[1];
    let mut p = Pane::new(6, h, bg);
    let top = (h - h * a.air / 200).max(0);
    p.fill(Rect::new(0, top, 6, h - top), solid(fg));
    p
}

/// Panes put on a screen, each `x` from the left and `y` from the bottom, as a texture's rows are counted
/// (ReplaceSubImage, OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:4034-4068).
type Laid = Vec<(i32, i32, Pane)>;

fn put(to: &mut Screen, panes: &Laid) {
    panes.iter().for_each(|(x, y, p)| to.put(*x, *y, p));
}

/// `base` with panes laid on it.
fn laid(base: &Texture, panes: &Laid) -> Arc<Texture> {
    let mut screen = Screen::of(base);
    put(&mut screen, panes);
    Arc::new(screen.texture()).as_drawn(false, true)
}

/// A destination in another system.
const ELSEWHERE: Rgb8 = [100, 100, 200];

/// What both kinds have: the systems, and the four panes for where the ship is and goes. Its time to arrive is 0, as a ship's
/// is before it has a course (m_ETE, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:108).
fn shared(s: &Screens, a: &Aboard<'_>) -> Laid {
    let at = &a.place;
    let (dest, ink) = at.dest.map_or(("", VALUE), |(name, elsewhere)| (name, if elsewhere { ELSEWHERE } else { VALUE }));
    vec![
        (131, 3, systems_pane(a, s.odd)),
        (3, 45, plain_pane("System", at.system, VALUE)),
        (3, 24, plain_pane("World", at.world, VALUE)),
        (131, 45, plain_pane("Dest", dest, ink)),
        (131, 24, plain_pane("ETE", &time_words(at.seconds), VALUE)),
    ]
}

/// The panes of a mission screen.
fn mission_panes(s: &Screens, a: &Aboard<'_>) -> Laid {
    let mut panes = shared(s, a);
    panes.push((3, 3, structure_pane(s, a.structure(s), PANE[0])));
    panes
}

pub const MISSION_PICTURE: &str = "MissionStatus.bmp";

/// A mission screen's picture; None when the game's own can't be read here.
pub fn mission_picture(s: &Screens) -> Option<Arc<Texture>> {
    let base = game_image(MISSION_PICTURE)?;
    Some(laid(&base, &mission_panes(s, &Aboard::at_rest(s))))
}

/// The panes of a console's lower display.
fn lower_panes(s: &Screens, a: &Aboard<'_>) -> Laid {
    let mut panes = shared(s, a);
    panes.push((13, 3, structure_pane(s, a.structure(s), 112)));
    panes.push((3, 3, air_pane(a, s.odd)));
    panes
}

/// The lower display's of every old-style console, on a ship that stands still.
pub fn lower_console_picture(s: &Screens) -> Option<Arc<Texture>> {
    let base = game_image(LOWER_CONSOLE_PICTURE)?;
    Some(laid(&base, &lower_panes(s, &Aboard::at_rest(s))))
}

/// The same live, on the display as it stands.
pub fn paint_lower_console(to: &mut Screen, s: &Screens, a: &Aboard<'_>) {
    put(to, &lower_panes(s, a));
}

/// The mission screens' of the whole ship, live.
pub fn paint_mission(to: &mut Screen, s: &Screens, a: &Aboard<'_>) {
    put(to, &mission_panes(s, a));
}

// ------------------------------------------------------------------ buttons

/// How near a switch one must stand (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5101, 5125): 3 m.
pub const SWITCH_NEAR_FT: f64 = FEET_PER_METER * 3.0;

/// The pictures of a door's two buttons, open or close and the lock; of a lift's one (DaSc::EnumViewPanelControls,
/// OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5181-5209).
pub fn button_pictures(lift: bool, locked: bool) -> &'static [&'static str] {
    match (lift, locked) {
        (true, _) => &["ScLiftButtons.png"],
        (_, true) => &["ScDoorStd.png", "AccessPanelLocked.png"],
        _ => &["ScDoorStd.png", "AccessPanel.png"],
    }
}

/// A switch in reach, and the buttons that come up when one looks at it. They are on the screen, not in the ship.
#[derive(Clone, PartialEq, Debug)]
pub struct Buttons {
    pub door: PartId,
    pub at: Vec3,
    pub pictures: &'static [&'static str],
}

/// The switches near enough for one standing at `at` (feet, in the ship), each door as it is stored.
pub fn buttons_near(d: &Arc<Design>, at: &Vec3) -> Result<Vec<Buttons>, SohError> {
    let mut out = vec![];
    for p in live(d).filter(|p| p.ty == DOOR) {
        // A door whose bytes don't decode has no switch.
        let Ok(body) = decode_door(p) else { continue };
        let [one, two] = switches_of(p, body);
        let locked = setting_of(p, "door_locked") == Some(&SettingValue::Bool(true));
        let state = locked_door_state(stored_state(p)?.unwrap_or(DOOR_CLOSED), locked);
        let pictures = button_pictures(false, matches!(state, DOOR_LOCKED_CLOSED | DOOR_LOCKED_OPEN));
        let both = [Some(one), Some(two).filter(|t| *t != one)];
        out.extend(both.into_iter().flatten().filter(|s| distance(s, at) < SWITCH_NEAR_FT).map(|s| Buttons { door: p.id, at: s, pictures }));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texture::font::give_panel_font;
    use crate::render::sampler::from_rgba;

    #[test]
    fn the_alert_blinks_and_is_the_worst_of_the_two() {
        let at = |alert, damage, ms| alert_picture(&Screens::new(alert, damage, ms));
        assert_eq!(at(None, 0.0, 1000.0), "AlertGreen.png");
        assert_eq!([at(Some(Alert::Red), 0.0, 0.0), at(Some(Alert::Red), 0.0, 1000.0)], ["AlertRedBright.png", "AlertRedDim.png"]);
        // 50% left is green, 49% yellow, 10% red.
        assert_eq!([0.5, 0.51, 0.9].map(hull_alert), [Alert::Green, Alert::Yellow, Alert::Red]);
        assert_eq!(at(Some(Alert::Yellow), 0.95, 0.0), "AlertRedBright.png");
    }

    /// At rest the pane for the systems is green and the bar of the hull whole; a pane lies as many rows from the bottom as
    /// the game says.
    #[test]
    fn panes_lie_where_the_game_puts_them() {
        let rest = Screens::new(None, 0.0, 0.0);
        let base = from_rgba(256, 64, vec![9u8; 256 * 64 * 4]);
        let t = laid(&base, &vec![(131, 3, systems_pane(&Aboard::at_rest(&rest), rest.odd)), (3, 3, structure_pane(&rest, Alert::Green, 122))]);
        let texel = |x: usize, from_bottom: usize| t.px[4 * ((63 - from_bottom) * 256 + x)..][..3].to_vec();
        assert_eq!(texel(131 + 60, 3), [0, 255, 0]);
        assert_eq!(texel(131 + 60, 18), [0, 255, 0]);
        assert_eq!(texel(131 + 60, 19), [9; 3]);
        assert_eq!(texel(60, 3), [51, 51, 255]);
        // Half gone: 61 of 122 columns, and the one setRight adds.
        let half = structure_pane(&Screens::new(None, 0.5, 0.0), hull_alert(0.5), 122);
        assert_eq!([half.pixel([61, 15]), half.pixel([62, 15])], [Some([51, 51, 255]), Some([10, 10, 51])]);
    }

    #[test]
    fn the_time_to_arrive_has_hours_only_when_there_are_any() {
        assert_eq!([0, 59, 61, 3599, 3600, 36_061].map(time_words), ["00:00", "00:59", "01:01", "59:59", "1:00:00", "10:01:01"]);
    }

    /// Each of the four names and the time has ink in its own pane's lower half, and a destination elsewhere is blue.
    #[test]
    fn the_mission_screen_says_where_the_ship_is_and_goes() {
        give_panel_font(false, std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/fonts/LiberationSans-Regular.ttf")).unwrap().into()).unwrap();
        let rest = Screens::new(None, 0.0, 0.0);
        let shown = |place| {
            let mut to = Screen::new([256, 64], [9; 3]);
            paint_mission(&mut to, &rest, &Aboard { place, ..Aboard::at_rest(&rest) });
            to
        };
        // The brightest texel of a pane right of its label, by the pane's place.
        let ink = |to: &Screen, x: usize, y: usize| {
            let px = to.bytes().as_chunks::<4>().0;
            (y..y + 16).flat_map(|up| (x + 45..x + 122).map(move |x| px[(63 - up) * 256 + x])).max_by_key(|p| p[0] as u32 + p[2] as u32).unwrap()
        };
        let empty = shown(Whereabouts::default());
        let full = shown(Whereabouts { system: "Example", world: "Example I", dest: Some(("Neighbor", true)), seconds: 75 });
        for (x, y) in [(3, 45), (3, 24), (131, 45)] {
            assert_eq!(ink(&empty, x, y)[..3], [0; 3]);
            assert!(ink(&full, x, y)[2] > 100, "{x} {y}");
        }
        let blue = ink(&full, 131, 45);
        assert!(blue[2] > blue[0] + 50, "{blue:?}");
        assert!(!Aboard::at_rest(&rest).blinks(&rest) && Aboard { burns: true, ..Aboard::at_rest(&rest) }.blinks(&rest));
    }

    /// Standard air is green and half high; thin air blinks, and none is red with no bar at all.
    #[test]
    fn the_air_gauge_warns() {
        let rest = Screens::new(None, 0.0, 0.0);
        let at = |air, breathable, odd, y| air_pane(&Aboard { air, breathable, ..Aboard::at_rest(&rest) }, odd).pixel([0, y]);
        assert_eq!([at(100, true, false, 7), at(100, true, false, 8)], [Some([10, 51, 10]), Some([51, 255, 51])]);
        assert_eq!([at(49, true, true, 15), at(49, true, false, 15)], [Some([255, 179, 51]), Some([128, 89, 25])]);
        assert_eq!([at(0, false, true, 15), at(200, false, true, 0)], [Some([51, 10, 10]), Some([255, 51, 51])]);
    }
}
