// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The power relay's panel: which system's power goes to which, eight suppliers and eight consumers at a time, overclocking, and the plant's shunts (OpenShoresMain@063e763 src/lib/atom/parts/dpstationpower.cpp: painting :334-931, controls
//! :995-1667; what it reads is worked out by UpdateDisplayedSystems, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:10630-10760).

use super::hits::{area, Area, Hit};
use super::marks::Mark;
use super::{Desk, Panel};
use crate::checks::data::sys;
use crate::format::errors::SohError;
use crate::preview::given::Ms;
use crate::preview::works::{SysId, Works};
use crate::render::pane::{solid, Pane, Rect, Rgb8, Rgba8, Screen, Type};
use crate::render::sampler::game_image;

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    /// CI_AlterLevel1Up and so on: by column, from 0, as all of these.
    Overclock(u8),
    /// The column's system goes to the one before or after it.
    SupplierDown(u8),
    SupplierUp(u8),
    /// CI_Connection1Supplier, CI_Connection1Consumer and so on.
    SupplierLink(u8),
    ConsumerLink(u8),
    ConsumerDown(u8),
    ConsumerUp(u8),
    Shunt(u8),
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationpower.cpp:1682-1757.
const AREAS: &[Area<Press>] = &[
    area(Press::Overclock(0), [25, 68, 8, 32]),
    area(Press::Overclock(1), [56, 68, 8, 32]),
    area(Press::Overclock(2), [87, 68, 8, 32]),
    area(Press::Overclock(3), [118, 68, 8, 32]),
    area(Press::Overclock(4), [149, 68, 8, 32]),
    area(Press::Overclock(5), [180, 68, 8, 32]),
    area(Press::Overclock(6), [211, 68, 8, 32]),
    area(Press::Overclock(7), [242, 68, 8, 32]),
    area(Press::SupplierDown(0), [16, 84, 8, 16]),
    area(Press::SupplierDown(1), [47, 84, 8, 16]),
    area(Press::SupplierDown(2), [78, 84, 8, 16]),
    area(Press::SupplierDown(3), [109, 84, 8, 16]),
    area(Press::SupplierDown(4), [140, 84, 8, 16]),
    area(Press::SupplierDown(5), [171, 84, 8, 16]),
    area(Press::SupplierDown(6), [202, 84, 8, 16]),
    area(Press::SupplierDown(7), [233, 84, 8, 16]),
    area(Press::SupplierUp(0), [8, 84, 8, 16]),
    area(Press::SupplierUp(1), [39, 84, 8, 16]),
    area(Press::SupplierUp(2), [70, 84, 8, 16]),
    area(Press::SupplierUp(3), [101, 84, 8, 16]),
    area(Press::SupplierUp(4), [132, 84, 8, 16]),
    area(Press::SupplierUp(5), [163, 84, 8, 16]),
    area(Press::SupplierUp(6), [194, 84, 8, 16]),
    area(Press::SupplierUp(7), [225, 84, 8, 16]),
    area(Press::SupplierLink(0), [8, 64, 16, 20]),
    area(Press::SupplierLink(1), [39, 64, 16, 20]),
    area(Press::SupplierLink(2), [70, 64, 16, 20]),
    area(Press::SupplierLink(3), [101, 64, 16, 20]),
    area(Press::SupplierLink(4), [132, 64, 16, 20]),
    area(Press::SupplierLink(5), [163, 64, 16, 20]),
    area(Press::SupplierLink(6), [194, 64, 16, 20]),
    area(Press::SupplierLink(7), [225, 65, 16, 20]),
    area(Press::ConsumerLink(0), [8, 22, 16, 20]),
    area(Press::ConsumerLink(1), [39, 22, 16, 20]),
    area(Press::ConsumerLink(2), [70, 22, 16, 20]),
    area(Press::ConsumerLink(3), [101, 22, 16, 20]),
    area(Press::ConsumerLink(4), [132, 22, 16, 20]),
    area(Press::ConsumerLink(5), [163, 22, 16, 20]),
    area(Press::ConsumerLink(6), [194, 22, 16, 20]),
    area(Press::ConsumerLink(7), [225, 22, 16, 20]),
    area(Press::ConsumerDown(0), [16, 6, 8, 16]),
    area(Press::ConsumerDown(1), [47, 6, 8, 16]),
    area(Press::ConsumerDown(2), [78, 6, 8, 16]),
    area(Press::ConsumerDown(3), [109, 6, 8, 16]),
    area(Press::ConsumerDown(4), [140, 6, 8, 16]),
    area(Press::ConsumerDown(5), [171, 6, 8, 16]),
    area(Press::ConsumerDown(6), [202, 6, 8, 16]),
    area(Press::ConsumerDown(7), [233, 6, 8, 16]),
    area(Press::ConsumerUp(0), [8, 6, 8, 16]),
    area(Press::ConsumerUp(1), [39, 6, 8, 16]),
    area(Press::ConsumerUp(2), [70, 6, 8, 16]),
    area(Press::ConsumerUp(3), [101, 6, 8, 16]),
    area(Press::ConsumerUp(4), [132, 6, 8, 16]),
    area(Press::ConsumerUp(5), [163, 6, 8, 16]),
    area(Press::ConsumerUp(6), [194, 6, 8, 16]),
    area(Press::ConsumerUp(7), [225, 6, 8, 16]),
    area(Press::Shunt(0), [32, 105, 17, 11]),
    area(Press::Shunt(1), [58, 105, 17, 11]),
    area(Press::Shunt(2), [84, 105, 17, 11]),
    area(Press::Shunt(3), [110, 105, 17, 11]),
    area(Press::Shunt(4), [136, 105, 17, 11]),
    area(Press::Shunt(5), [162, 105, 17, 11]),
    area(Press::Shunt(6), [188, 105, 17, 11]),
    area(Press::Shunt(7), [214, 105, 17, 11]),
];

/// The columns of the panel, and so the most systems shown at once (MAX_DISPLAYED_SYSTEMS).
pub const COLUMNS: usize = 8;

/// How far a column is from the next, and the letters of their numbers.
const APART: i32 = 31;
const NUMBER: Type = Type::pixels(9.0).bold();
const BLACK: Rgba8 = [0, 0, 0, 255];

/// What a column shows of a supplier (m_q8SupplierPower and the like).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Supplier {
    system: u8,
    /// 0 to 31, 0 for nothing alone.
    gives: i32,
    overclocked: bool,
    /// 0 to 15, 0 for a system in ruins alone.
    health: i32,
    feeds: Feeds,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Feeds {
    Nobody,
    /// The consumer in this column.
    Column(usize),
    /// One that isn't on the panel.
    Elsewhere,
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Consumer {
    system: u8,
    /// 0 to 31.
    takes: i32,
    fed: bool,
    /// By a supplier that isn't on the panel.
    from_elsewhere: bool,
}

/// What UpdateDisplayedSystems reads of the ship, once a second.
#[derive(Clone, PartialEq, Debug)]
struct Shown {
    suppliers: [Supplier; COLUMNS],
    consumers: [Consumer; COLUMNS],
    shunts: u8,
}

/// `x` of `most` in `steps`, cut off, but never nothing for something.
fn share(x: u32, most: u32, steps: u64) -> i32 {
    if x == 0 { 0 } else { (steps * u64::from(x) / u64::from(most.max(1))).max(1) as i32 }
}

impl Shown {
    /// As the constructor leaves it: columns of no system, dead (dpstationpower.cpp:149-168).
    const NOTHING: Shown = Shown {
        suppliers: [Supplier { system: sys::COUNT, gives: 0, overclocked: false, health: 0, feeds: Feeds::Nobody }; COLUMNS],
        consumers: [Consumer { system: sys::COUNT, takes: 0, fed: false, from_elsewhere: false }; COLUMNS],
        shunts: 0,
    };

    /// OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:10630-10760.
    fn read(w: &Works, suppliers: &[Option<usize>; COLUMNS], consumers: &[Option<usize>; COLUMNS]) -> Shown {
        let mut out = Shown { shunts: w.shunts, ..Shown::NOTHING };
        for (to, from) in out.suppliers.iter_mut().zip(suppliers) {
            let Some(s) = from.and_then(|i| w.systems.get(i)) else { continue };
            *to = Supplier {
                system: s.id.system,
                gives: share(s.gives(), s.health_max, 31),
                overclocked: s.overclocked,
                health: share(s.health, s.health_max, 15),
                feeds: match s.feeds {
                    None => Feeds::Nobody,
                    to => consumers.iter().position(|c| *c == to).map_or(Feeds::Elsewhere, Feeds::Column),
                },
            };
        }
        for (to, from) in out.consumers.iter_mut().zip(consumers) {
            let Some(s) = from.and_then(|i| w.systems.get(i)) else { continue };
            let feeders = || w.systems.iter().enumerate().filter(|(_, x)| x.feeds == *from).map(|(i, _)| i);
            *to = Consumer {
                system: s.id.system,
                takes: share(s.takes, s.health_max, 31),
                fed: feeders().next().is_some(),
                from_elsewhere: feeders().any(|i| !suppliers.contains(&Some(i))),
            };
        }
        out
    }
}

/// The panel of one station.
#[derive(Clone, PartialEq, Debug)]
pub struct Power {
    /// The place in `Works::systems` of the system in each column, None for an empty one.
    pub suppliers: [Option<usize>; COLUMNS],
    pub consumers: [Option<usize>; COLUMNS],
    /// The supplier that waits for a consumer to be chosen.
    pub chosen: Option<usize>,
    /// s_Anim3, s_Anim8, s_Anim12: each goes on by one a step and round.
    pub blinks: [u8; 3],
    shown: Shown,
    /// The second `shown` is of, which ends before the next is read: so for up to a second one who sits down for the first time sees every system dead, and what a press did shows with the next second, but for
    /// the number of a column that changed its system.
    second: u64,
}

/// FindPreviousSupplier and the three like it (dpstationpower.cpp:1764-1870): the next system on that side that no column of the row has. With no more systems than columns nothing changes.
fn turn(row: &mut [Option<usize>; COLUMNS], column: u8, count: usize, up: bool) {
    let column = usize::from(column);
    let Some(from) = row[column].filter(|_| count > COLUMNS) else { return };
    let step = if up { count - 1 } else { 1 };
    let free = (1..count).map(|n| (from + n * step) % count).find(|i| !row.contains(&Some(*i)));
    row[column] = free.or(row[column]);
}

/// SystemIcon on black (OpenShoresMain@063e763 src/lib/global/world/dbcommodity.h:1168-1195), by the numbers of `sys`.
fn icon(system: u8) -> Pane {
    const ICONS: [&str; sys::COUNT as usize] = [
        "dp_CmdConsole.png", "MsgSolicitFuel.png", "dp_ManeuverDrive.png", "c_Crate.png", "ScHull.png", "ScLaunchSpaceVehicle.png", "dp_LifeSupport.png", "dp_PowerPlant.png", "dp_Sensor.png",
        "dp_Shield.png", "dp_OperatingTable.png", "dp_TransporterPad.png", "dp_TurretTopBottom.png", "dp_Weapon.png", "dp_WormholeDrive.png", "dp_Capacitor.png", "ScLandingSystem.png",
    ];
    let mut p = Pane::new(16, 16, [0; 3]);
    if let Some(t) = ICONS.get(usize::from(system)).and_then(|f| game_image(f)) {
        p.picture_in([0.0, 0.0, 16.0, 16.0], &t, true);
    }
    p
}

/// A system a ship can have several of has its number on the coupling.
fn is_numbered(system: u8) -> bool {
    matches!(
        system,
        sys::COMMAND_AND_CONTROL | sys::VEHICLE_LAUNCH | sys::SURGERY_UNIT | sys::TRANSPORTER | sys::TURRET | sys::WEAPON | sys::FTL_DRIVE | sys::VEHICLE_LANDING
    )
}

/// The coupling with the last two digits of `number` in gold, their edge of six black copies: left and right of it, a row up, on it and a row down.
fn coupling(file: &str, system: u8, number: Option<usize>) -> Pane {
    let mut p = Pane::of_picture(file);
    if is_numbered(system) {
        let all = number.unwrap_or(0).to_string();
        let digits = &all[all.len().saturating_sub(2)..];
        let x = if all.len() == 1 { 5 } else { 1 };
        for y in 7..=9 {
            for x in [x - 1, x + 1] {
                p.text_at([x, y], digits, NUMBER, [0; 3]);
            }
        }
        p.text_at([x, 8], digits, NUMBER, [128, 128, 0]);
    }
    p
}

/// Two lines side by side, bright and dark: a wire of the relay.
const WIRE: [Rgb8; 2] = [[236, 203, 0], [128, 110, 0]];

impl Power {
    /// The system's picture, with arrows now and then where there are more systems than columns, and red when it is dead.
    fn system(&self, system: u8, count: usize, dead: bool) -> Pane {
        let mut p = icon(system);
        if self.blinks[1] >= 5 && count > COLUMNS {
            p.game_picture([0, 0], "dc_SystemArrows.png");
        }
        if dead {
            p.fill(p.all(), [255, 0, 0, 20 + self.blinks[1] * 16]);
        }
        p
    }

    fn paint_suppliers(&self, count: usize, to: &mut Screen) {
        const LEVEL: [[&str; 3]; 2] = [["dc_SourcePower.bmp", "dc_SourcePower1.bmp", "dc_SourcePower2.bmp"], ["dc_SourcePowerO.bmp", "dc_SourcePower1O.bmp", "dc_SourcePower2O.bmp"]];
        for (i, s) in self.shown.suppliers.iter().enumerate().take(count) {
            let x = APART * i as i32;
            // The bars hang from the top: what isn't there is black below. drawRect with a pen.
            let mut p = Pane::of_picture(LEVEL[usize::from(s.overclocked)][usize::from(self.blinks[0])]);
            if s.gives < 31 {
                p.rect(Rect::new(2, s.gives, 5, 32), Some(BLACK), BLACK);
            }
            to.put(25 + x, 69, &p);
            to.put(8 + x, 85, &self.system(s.system, count, s.health == 0));
            to.put(8 + x, 76, &coupling("dc_SourceCoupling.bmp", s.system, self.suppliers[i]));
            let mut p = Pane::of_picture("dc_SourceDamage.bmp");
            if s.health < 15 {
                p.rect(Rect::new(0, 32 * s.health / 15, 3, 32), Some(BLACK), BLACK);
            }
            to.put(4 + x, 69, &p);
        }
    }

    fn paint_consumers(&self, count: usize, to: &mut Screen) {
        const LEVEL: [&str; 3] = ["dc_DestinationPower.bmp", "dc_DestinationPower1.bmp", "dc_DestinationPower2.bmp"];
        for (i, c) in self.shown.consumers.iter().enumerate().take(count) {
            let x = APART * i as i32;
            let mut p = Pane::of_picture(LEVEL[usize::from(self.blinks[0])]);
            if c.takes < 31 {
                p.rect(Rect::new(2, 0, 5, 32 - c.takes - 1), Some(BLACK), BLACK);
            }
            to.put(25 + x, 5, &p);
            to.put(8 + x, 5, &self.system(c.system, count, c.takes == 0));
            to.put(8 + x, 21, &coupling("dc_DestinationCoupling.bmp", c.system, self.consumers[i]));
        }
    }

    /// The wires and the plugs at their ends (dpstationpower.cpp:738-844).
    fn paint_links(&self, count: usize, to: &mut Screen) {
        let mut p = Pane::of_picture("dc_TracesBg.png");
        for (i, s) in self.shown.suppliers.iter().enumerate().take(count) {
            let row = 32 - (i as i32 * 4 + 3);
            let x = 10 + APART * i as i32;
            // Each wire's second line is a pixel right of the first and below it.
            for (n, c) in WIRE.into_iter().enumerate() {
                let (n, c) = (n as i32, solid(c));
                match s.feeds {
                    Feeds::Nobody => {}
                    Feeds::Column(k) => {
                        let end = 16 + APART * k as i32 + n;
                        p.line([x + n, 0], [x + n, row + n], 0, c);
                        p.line([x + n, row + n], [end, row + n], 0, c);
                        p.line([end, row + n], [end, 32], 0, c);
                    }
                    // Out at the left, a pixel higher than one that stays.
                    Feeds::Elsewhere => {
                        p.line([x + n, 0], [x + n, row - 1 + n], 0, c);
                        p.line([x + n, row - 1 + n], [0, row - 1 + n], 0, c);
                    }
                }
            }
            to.put_picture(8 + APART * i as i32, 69, if s.feeds == Feeds::Nobody { "dc_SourceDisconnect.bmp" } else { "dc_SourceConnect.bmp" });
        }
        for (i, s) in self.shown.consumers.iter().enumerate().take(count) {
            if s.from_elsewhere {
                // In from the right, a pixel lower.
                let row = 32 - (i as i32 * 4 + 3) + 1;
                for (n, c) in WIRE.into_iter().enumerate() {
                    let (n, c) = (n as i32, solid(c));
                    let x = 16 + APART * i as i32 + n;
                    p.line([252, row + n], [x, row + n], 0, c);
                    p.line([x, row + n], [x, 32], 0, c);
                }
            }
            to.put_picture(8 + APART * i as i32, 30, if s.fed { "dc_DestinationConnect.bmp" } else { "dc_DestinationDisconnect.bmp" });
        }
        to.put(2, 37, &p);
    }

    /// The shunts, the plant's health and its working (dpstationpower.cpp:846-930).
    fn paint_plant(&self, d: &Desk<'_>, to: &mut Screen) {
        const PLANT: [&str; 4] = ["dc_PowerPlant1.bmp", "dc_PowerPlant2.bmp", "dc_PowerPlant3.bmp", "dc_PowerPlant4.bmp"];
        let lit = match self.blinks[2] {
            8 | 11 => "dc_ShuntOn1.bmp",
            9 | 10 => "dc_ShuntOn2.bmp",
            _ => "dc_ShuntOn.bmp",
        };
        for i in 0..8 {
            to.put_picture(32 + 26 * i, 105, if self.shown.shunts >> i & 1 == 1 { lit } else { "dc_ShuntOff.bmp" });
        }
        // The bar of the plant's health: black covers what is gone, less an eighth for each shunt (dpstationpower.cpp:396-412, :876-896).
        let whole = u64::from(d.gunnery.can.as_ref().map_or(0, |o| o.hurt.most_of(sys::POWER_PLANT)));
        let mut bar = Pane::of_picture("dc_PowerPlantDamage.bmp");
        let width = plant_bar(whole, d.ship.works.of.plant_hits.into(), self.shown.shunts.count_ones().into());
        bar.fill(Rect::new(width, 0, bar.w() - width, bar.h()), solid([0; 3]));
        to.put(32, 117, &bar);
        if d.ship.plant_works() {
            let mut p = Pane::of_picture(PLANT[usize::from(self.blinks[1] / 2)]);
            if self.shown.shunts != 0 {
                p.game_picture([0, 0], "dc_PowerPlantRed.png");
            }
            to.put(6, 105, &p);
        } else {
            to.put_picture(6, 105, "dc_PowerPlant0.bmp");
        }
    }
}

/// How much of the bar of the plant's health shows, of its 210 pixels: by whole numbers, as there.
fn plant_bar(whole: u64, left: u64, shunts: u64) -> i32 {
    let left = if left < whole { (left + shunts * whole / 8).min(whole) } else { whole };
    let health = if left >= whole { 255 } else { 255 * left / whole };
    (210 * health / 255) as i32
}

impl Panel for Power {
    type Press = Press;
    const BASE: &'static str = "dc_Console.bmp";

    fn new(d: &Desk<'_>) -> Power {
        // The first tick at it (dpstationpower.cpp:342-361).
        let w = &d.ship.works;
        let columns = std::array::from_fn(|i| Some(i).filter(|i| *i < w.systems.len()));
        Power { suppliers: columns, consumers: columns, chosen: None, blinks: [0; 3], shown: Shown { shunts: w.shunts, ..Shown::NOTHING }, second: d.now / 1_000 }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![AREAS]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // dpstationpower.cpp:80-140.
        &[
            ("supplier1", Press::SupplierLink(0)),
            ("supplier2", Press::SupplierLink(1)),
            ("supplier3", Press::SupplierLink(2)),
            ("supplier4", Press::SupplierLink(3)),
            ("supplier5", Press::SupplierLink(4)),
            ("supplier6", Press::SupplierLink(5)),
            ("supplier7", Press::SupplierLink(6)),
            ("supplier8", Press::SupplierLink(7)),
            ("consumer1", Press::ConsumerLink(0)),
            ("consumer2", Press::ConsumerLink(1)),
            ("consumer3", Press::ConsumerLink(2)),
            ("consumer4", Press::ConsumerLink(3)),
            ("consumer5", Press::ConsumerLink(4)),
            ("consumer6", Press::ConsumerLink(5)),
            ("consumer7", Press::ConsumerLink(6)),
            ("consumer8", Press::ConsumerLink(7)),
        ]
    }

    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        if d.ship.power.is_new {
            return Ok(());
        }
        let ship = &mut *d.ship;
        let count = ship.works.systems.len();
        // An empty column has nothing to press.
        match hit.does {
            Press::Overclock(k) => {
                if let Some(i) = self.suppliers[usize::from(k)] {
                    ship.overclock(i, !ship.works.systems[i].overclocked);
                }
            }
            Press::SupplierUp(k) => turn(&mut self.suppliers, k, count, true),
            Press::SupplierDown(k) => turn(&mut self.suppliers, k, count, false),
            Press::ConsumerUp(k) => turn(&mut self.consumers, k, count, true),
            Press::ConsumerDown(k) => turn(&mut self.consumers, k, count, false),
            // To choose a supplier takes its power from whoever had it.
            Press::SupplierLink(k) => {
                if let Some(i) = self.suppliers[usize::from(k)] {
                    ship.disconnect(i);
                    self.chosen = Some(i);
                }
            }
            Press::ConsumerLink(k) => {
                if let Some(to) = self.consumers[usize::from(k)] {
                    if let Some(from) = self.chosen.take() {
                        ship.connect(from, to);
                    }
                }
            }
            Press::Shunt(k) => ship.set_shunt(k, ship.works.shunts >> k & 1 == 0),
        }
        Ok(())
    }

    fn paint(&mut self, d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        for (blink, of) in self.blinks.iter_mut().zip([3, 8, 12]) {
            *blink = (*blink + 1) % of;
        }
        let second = d.now / 1_000;
        if self.second != second {
            self.second = second;
            self.shown = Shown::read(&d.ship.works, &self.suppliers, &self.consumers);
        }
        let count = d.ship.works.systems.len();
        self.paint_suppliers(count, to);
        self.paint_consumers(count, to);
        self.paint_links(count, to);
        self.paint_plant(d, to);
        Ok(())
    }
    fn marks(&self, _d: &Desk<'_>) -> Vec<Mark> {
        vec![]
    }
    /// The supplier chosen feeds nobody until a consumer is chosen, and the crew connect it to itself again once the user is gone: a consumer chosen later would have it feed two.
    fn left(&mut self) {
        self.chosen = None;
    }
    fn systems_moved(&mut self, was: &[SysId], is: &[SysId]) {
        let to = |i: usize| was.get(i).and_then(|id| is.iter().position(|x| x == id));
        self.suppliers = moved(&self.suppliers, is.len(), &to);
        self.consumers = moved(&self.consumers, is.len(), &to);
        self.chosen = self.chosen.and_then(to);
        // Read anew at the next step of the panel.
        self.second = Ms::MAX;
    }
}

/// A row after systems came or went: each column has its system still, and one whose system is gone the first that no other shows. With a column for each there is only the order of the systems, as `turn` can't change it.
fn moved(row: &[Option<usize>; COLUMNS], count: usize, to: &dyn Fn(usize) -> Option<usize>) -> [Option<usize>; COLUMNS] {
    if count <= COLUMNS {
        return std::array::from_fn(|i| Some(i).filter(|i| *i < count));
    }
    let mut out = row.map(|i| i.and_then(to));
    for k in 0..COLUMNS {
        out[k] = out[k].or_else(|| (0..count).find(|i| !out.contains(&Some(*i))));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::parts::PartId;
    use crate::preview::works::System;

    fn works(count: usize) -> Works {
        let one = |i: usize| System { id: SysId { system: sys::TURRET, which: PartId(i as u16) }, module: 0, quality: 1, hits: 100, health: 100, health_max: 100, feeds: Some(i), overclocked: false, takes: 100 };
        let mut w = Works::none();
        w.systems = (0..count).map(one).collect();
        w
    }

    #[test]
    fn columns_stay_with_their_systems_when_one_goes_or_comes() {
        // Of ten the third goes: whoever was behind it has moved up, and its column shows the first that none has.
        let gone = |i: usize| if i == 2 { None } else { Some(i - usize::from(i > 2)) };
        assert_eq!(moved(&std::array::from_fn(Some), 9, &gone), [0, 1, 7, 2, 3, 4, 5, 6].map(Some));
        assert_eq!(moved(&std::array::from_fn(Some), 7, &gone), [Some(0), Some(1), Some(2), Some(3), Some(4), Some(5), Some(6), None]);
    }

    #[test]
    fn a_column_goes_on_to_the_next_system_no_other_shows() {
        let mut row = std::array::from_fn(Some);
        turn(&mut row, 7, 10, false);
        assert_eq!(row[7], Some(8));
        turn(&mut row, 0, 10, true);
        assert_eq!(row[0], Some(9));
        turn(&mut row, 0, 10, false);
        assert_eq!(row[0], Some(0));
        let before = row;
        turn(&mut row, 3, 8, false);
        assert_eq!(row, before);
    }

    #[test]
    fn the_plants_bar_is_what_is_left_and_an_eighth_for_each_shunt() {
        assert_eq!([plant_bar(80, 80, 0), plant_bar(80, 40, 0), plant_bar(80, 40, 2), plant_bar(80, 0, 0), plant_bar(80, 70, 8), plant_bar(0, 0, 0)], [210, 104, 157, 0, 210, 210]);
    }

    #[test]
    fn links_that_leave_the_panel_are_told_from_those_on_it() {
        let mut w = works(9);
        w.systems[0].feeds = Some(3);
        w.systems[1].feeds = Some(8);
        w.systems[2].feeds = None;
        w.systems[8].feeds = Some(4);
        (w.systems[5].health, w.systems[5].takes) = (1, 0);
        let row = std::array::from_fn(Some);
        let s = Shown::read(&w, &row, &row);
        assert_eq!([s.suppliers[0].feeds, s.suppliers[1].feeds, s.suppliers[2].feeds], [Feeds::Column(3), Feeds::Elsewhere, Feeds::Nobody]);
        assert_eq!([s.consumers[4].from_elsewhere, s.consumers[3].from_elsewhere, s.consumers[0].fed], [true, false, false]);
        // A hundredth still shows.
        assert_eq!([s.suppliers[5].health, s.suppliers[5].gives, s.consumers[5].takes, s.suppliers[0].gives], [1, 1, 0, 31]);
    }
}
