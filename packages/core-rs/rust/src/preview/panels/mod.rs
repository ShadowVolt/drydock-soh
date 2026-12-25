// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The panels of the stations: a picture of 256 x 128 each, painted here 30 times a second for the one the user sits at, and the controls on it. ../STATIONS.md has the decisions.
//!
//! A panel is a `Panel`: its own settings, its table of areas, what a press does, and how it paints. It reads and works the ship through a `Desk` alone.

pub mod command;
pub mod engineer;
pub mod fire;
pub mod helm;
pub mod hits;
pub mod lower;
pub mod marks;
pub mod navigation;
pub mod pictures;
pub mod power;
pub mod scope;
pub mod sensors;
pub mod shields;
pub mod surgery;
pub mod transporter;

use super::around::Around;
use super::crew::Crew;
use super::fight::Gunnery;
use super::flight::Hull;
use super::given::{Ms, CREW_TICK_MS};
use super::outside::Outside;
use super::sees::Sees;
use super::ship::Ship;
use super::works::SysId;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::PartId;
use crate::render::game_models::LOWER_CONSOLE_PICTURE;
use crate::render::game_screens::{paint_lower_console, paint_mission, Aboard, Screens, MISSION_PICTURE};
use crate::render::pane::{Screen, PANEL_PX};
use crate::render::sampler::game_image;
use crate::vec3::Vec3;
use hits::{hits, Area, Hit, Pixel};
use marks::Mark;
use std::collections::HashMap;
use std::sync::Arc;

/// A step of every panel: what blinks or moves by one a picture in the game goes by this. Thirty a second, the crew's tick.
pub const STEP_MS: Ms = CREW_TICK_MS;
/// The lower display is painted anew so often (OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:259-275).
const LOWER_MS: Ms = 1_000;

/// What a panel reads and works: the ship, what stands outside, and which station it is.
pub struct Desk<'a> {
    pub ship: &'a mut Ship,
    pub outside: &'a Outside,
    /// The ship's shape as its flight has it, gear and all: mooring asks.
    pub hull: Hull,
    pub sees: &'a Sees,
    /// For fire control alone, whose Fire is `fight::bays::pull`.
    pub gunnery: Gunnery<'a>,
    pub station: PartId,
    /// The operator's place, in the ship's frame (`location` of the game's calls).
    pub at: Vec3,
    /// The running copy.
    pub design: &'a Arc<Design>,
    /// What is round the user: the room they are in.
    pub around: &'a Around,
    /// The people aboard.
    pub crew: &'a Crew,
    pub now: Ms,
}

impl Desk<'_> {
    /// SecIsOdd, which what blinks goes by.
    pub fn odd(&self) -> bool {
        self.now / 1_000 % 2 == 1
    }

    /// A command seat, whatever it shows.
    pub fn is_command_seat(&self) -> bool {
        self.design.parts.held(self.station).is_some_and(|p| Kind::of(p.ty) == Some(Kind::Command))
    }
}

/// One kind of panel. The implementation is the panel's own settings, which stay with the station for the run (LoadClientSettings has no counterpart: nothing is kept past it).
pub trait Panel: Sized {
    type Press: Copy + 'static;
    /// What its picture begins as.
    const BASE: &'static str;
    /// As the game's constructor leaves it.
    fn new(d: &Desk<'_>) -> Self;
    /// The areas there are now, in the order they are asked.
    fn areas(&self) -> Vec<&'static [Area<Self::Press>]>;
    /// What a key does, by the name the page has for it (ops.ts PreviewPanelKey). Most controls have no key.
    fn keys() -> &'static [(&'static str, Self::Press)] {
        &[]
    }
    /// ProcessControlInput. It begins with what doesn't answer on a ship that is new.
    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Self::Press>) -> Result<(), SohError>;
    /// AnimateDeviceObjects: one step. `to` keeps what was put on it, by any station of this kind.
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError>;
    fn marks(&self, d: &Desk<'_>) -> Vec<Mark>;
    /// The remote camera the one who sits here looks through; a command seat alone has one.
    fn camera(&self) -> Option<PartId> {
        None
    }
    /// Its user got up. The game deletes the console then (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:1016-1032); here a panel keeps its settings, but for what can't go on without them.
    fn left(&mut self) {}
    /// The places in `Works::systems` are others: the systems there were and those there are, in order.
    fn systems_moved(&mut self, _was: &[SysId], _is: &[SysId]) {}
}

/// A panel of whichever kind.
trait Any: Send {
    fn click(&mut self, d: &mut Desk<'_>, at: Pixel) -> Result<(), SohError>;
    fn key(&mut self, d: &mut Desk<'_>, name: &str) -> Result<(), SohError>;
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError>;
    fn marks(&self, d: &Desk<'_>) -> Vec<Mark>;
    fn camera(&self) -> Option<PartId>;
    fn left(&mut self);
    fn systems_moved(&mut self, was: &[SysId], is: &[SysId]);
}

impl<P: Panel + Send> Any for P {
    fn click(&mut self, d: &mut Desk<'_>, at: Pixel) -> Result<(), SohError> {
        // All that are hit are known before the first of them changes anything.
        for hit in hits(&self.areas(), at, false) {
            self.press(d, hit)?;
        }
        Ok(())
    }
    fn key(&mut self, d: &mut Desk<'_>, name: &str) -> Result<(), SohError> {
        match P::keys().iter().find(|k| k.0 == name) {
            Some(k) => self.press(d, Hit { does: k.1, place: None }),
            None => Ok(()),
        }
    }
    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        Panel::paint(self, d, to)
    }
    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        Panel::marks(self, d)
    }
    fn camera(&self) -> Option<PartId> {
        Panel::camera(self)
    }
    fn left(&mut self) {
        Panel::left(self);
    }
    fn systems_moved(&mut self, was: &[SysId], is: &[SysId]) {
        Panel::systems_moved(self, was, is);
    }
}

named! {
    /// STATION_TYPE without the game table.
    pub enum Kind {
        Command = "command",
        Engineer = "engineer",
        FireControl = "fireControl",
        Helm = "helm",
        Surgery = "surgery",
        Navigation = "navigation",
        Power = "power",
        Sensors = "sensors",
        Shields = "shields",
        Transporter = "transporter",
    }
}

impl Kind {
    /// Of a station or a console; None for what has no panel: turrets, posts, the game table, the designer's station.
    pub fn of(ty: u8) -> Option<Kind> {
        Some(match ty {
            STATION_COMMAND | CONSOLE_COMMAND => Kind::Command,
            STATION_ENGINEER | CONSOLE_ENGINEER => Kind::Engineer,
            STATION_FIRE_CONTROL | CONSOLE_FIRE_CONTROL => Kind::FireControl,
            STATION_HELM | CONSOLE_HELM => Kind::Helm,
            STATION_MEDIC | CONSOLE_MEDIC => Kind::Surgery,
            STATION_NAVIGATOR | CONSOLE_NAVIGATOR => Kind::Navigation,
            STATION_POWER_RELAY | CONSOLE_POWER_RELAY => Kind::Power,
            STATION_SENSOR | CONSOLE_SENSOR => Kind::Sensors,
            STATION_SHIELD | CONSOLE_SHIELD => Kind::Shields,
            STATION_TRANSPORTER | CONSOLE_TRANSPORTER => Kind::Transporter,
            _ => return None,
        })
    }

    fn base(self) -> &'static str {
        match self {
            Kind::Command => command::Command::BASE,
            Kind::Engineer => engineer::Engineer::BASE,
            Kind::FireControl => fire::FireControl::BASE,
            Kind::Helm => helm::Helm::BASE,
            Kind::Surgery => surgery::Surgery::BASE,
            Kind::Navigation => navigation::Navigation::BASE,
            Kind::Power => power::Power::BASE,
            Kind::Sensors => sensors::Sensors::BASE,
            Kind::Shields => shields::ShieldPanel::BASE,
            Kind::Transporter => transporter::Transporter::BASE,
        }
    }

    fn panel(self, d: &Desk<'_>) -> Box<dyn Any> {
        match self {
            Kind::Command => Box::new(command::Command::new(d)),
            Kind::Engineer => Box::new(engineer::Engineer::new(d)),
            Kind::FireControl => Box::new(fire::FireControl::new(d)),
            Kind::Helm => Box::new(helm::Helm::new(d)),
            Kind::Surgery => Box::new(surgery::Surgery::new(d)),
            Kind::Navigation => Box::new(navigation::Navigation::new(d)),
            Kind::Power => Box::new(power::Power::new(d)),
            Kind::Sensors => Box::new(sensors::Sensors::new(d)),
            Kind::Shields => Box::new(shields::ShieldPanel::new(d)),
            Kind::Transporter => Box::new(transporter::Transporter::new(d)),
        }
    }
}

/// What the user does to the panel before them in a step of the page.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Hand {
    /// Each click, with the cursor free: where the left button came up, less than five pixels of the view from where it went down (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:6117-6160).
    pub clicks: Vec<Pixel>,
    /// Keys that went down, by their names in `Panel::keys`.
    pub keys: Vec<String>,
}

/// A picture that changed.
#[derive(Clone, PartialEq, Debug)]
pub struct Painted {
    pub kind: Kind,
    pub size: [i32; 2],
    /// RGBA, top row first.
    pub px: Vec<u8>,
}

/// Every panel of the run. The settings are each station's own; the picture is the kind's: all stations of a kind show the same, and an empty one shows what the user last saw there
/// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:3184-3198).
#[derive(Default)]
pub struct Panels {
    /// By station and what it shows: a command seat has one for each station it becomes.
    own: HashMap<(PartId, Kind), Box<dyn Any>>,
    screens: HashMap<Kind, Screen>,
    painted: Ms,
    lower: Option<Screen>,
    mission: Option<Screen>,
    /// Whether the ship has a mission screen at all: asked of the design once.
    has_mission: Option<bool>,
    lower_painted: Option<Ms>,
    /// What the lower display and the mission screens said when they were painted last.
    said: Option<(Screens, Aboard<'static>)>,
}

fn base(file: &str, size: [i32; 2]) -> Screen {
    // Without its picture a panel is black, and works.
    game_image(file).map_or_else(|| Screen::new(size, [0; 3]), |t| Screen::of(&t))
}

impl Panels {
    fn at(&mut self, d: &Desk<'_>, kind: Kind) -> &mut Box<dyn Any> {
        self.own.entry((d.station, kind)).or_insert_with(|| kind.panel(d))
    }

    /// The remote camera looked through at a station, None while there is none on.
    pub fn camera(&self, station: PartId, kind: Kind) -> Option<PartId> {
        self.own.get(&(station, kind)).and_then(|p| p.camera())
    }

    /// The user got up from a station, however it came about, or a command seat shows another one now.
    pub fn left(&mut self, station: PartId) {
        self.own.iter_mut().filter(|p| p.0 .0 == station).for_each(|p| p.1.left());
    }

    /// The ship was tuned, and has other systems than before, or the same in other places.
    pub fn systems_moved(&mut self, was: &[SysId], is: &[SysId]) {
        self.own.values_mut().for_each(|p| p.systems_moved(was, is));
    }

    /// Before the ticks of the page's step.
    pub fn work(&mut self, d: &mut Desk<'_>, kind: Kind, hand: &Hand) -> Result<(), SohError> {
        let panel = self.at(d, kind);
        for at in &hand.clicks {
            panel.click(d, *at)?;
        }
        for name in &hand.keys {
            panel.key(d, name)?;
        }
        Ok(())
    }

    /// The panel the user sits at, brought up to now: each step due since the last, two at most. Its picture when a pixel of it is another, and the marks before the eye.
    pub fn paint(&mut self, d: &mut Desk<'_>, kind: Kind) -> Result<(Option<Painted>, Vec<Mark>), SohError> {
        let due = d.now.saturating_sub(self.painted) / STEP_MS;
        let mut screen = self.screens.remove(&kind).unwrap_or_else(|| base(kind.base(), PANEL_PX));
        let panel = self.at(d, kind);
        for _ in 0..due.min(2) {
            panel.paint(d, &mut screen)?;
        }
        let marks = panel.marks(d);
        self.painted += due * STEP_MS;
        let out = screen.changes().then(|| Painted { kind, size: screen.size(), px: screen.bytes().to_vec() });
        self.screens.insert(kind, screen);
        Ok((out, marks))
    }

    /// The ship's own displays, whether or not anybody sits: the lower one of all consoles and the mission screen of all walls. Asked once a second and painted only when they say something else; None for one without a new pixel.
    pub fn paint_displays(&mut self, d: &Desk<'_>) -> [Option<Screen>; 2] {
        if self.lower_painted.is_some_and(|t| d.now < t + LOWER_MS) {
            return [None, None];
        }
        self.lower_painted = Some(d.now);
        // The page brings the pictures a moment after the start; until then the displays keep what the ship's parts show.
        let Some(lower) = game_image(LOWER_CONSOLE_PICTURE) else { return [None, None] };
        let said = lower::said(d);
        if self.said.replace(said) == Some(said) {
            return [None, None];
        }
        let (screens, aboard) = said;
        let to = self.lower.get_or_insert_with(|| Screen::of(&lower));
        paint_lower_console(to, &screens, &aboard);
        let out = to.changes().then(|| to.clone());
        let has = *self.has_mission.get_or_insert_with(|| d.design.parts.iter().any(|p| p.ty == STATUS_MISSION));
        let Some(mission) = game_image(MISSION_PICTURE).filter(|_| has) else { return [out, None] };
        let to = self.mission.get_or_insert_with(|| Screen::of(&mission));
        paint_mission(to, &screens, &aboard);
        [out, to.changes().then(|| to.clone())]
    }
}
