// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's own models a ship is drawn with and its designer isn't: a table and four chairs at every Game Table, a seat and
//! a screen at every old-style console nobody sits at (DaSc::RenderEnvironmentObject, OpenShoresMain@063e763
//! src/lib/atom/entities/vehicles/dasc.cpp:9242-9573). Matched to the game, its oddities with it:
//!
//! - One chair of the four is turned by -45 radians, where the others are turned by degrees (DaVessel::RenderGameTable,
//!   OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:18773-18799). The game's quirk, kept.
//! - The models have the ambient light of the room their part is named for, but every sun outside too, through the walls: the
//!   game asks whether the room is sunlit and leaves the answer unused (OpenShoresMain@063e763
//!   src/lib/atom/entities/vehicles/dasc.cpp:9278-9281, 9566-9570). A console somebody sits at has the suns off
//!   (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:3239-3250).
//! - A console's screen stands where the player last moved it to; here where it stands before they do
//!   (DpConsole::RestoreAdjustments, OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:758-783).
//!
//! The game loads a model on a thread and draws nothing until it is there; here it is drawn at once.

use crate::build::crew_spots::quad_frame;
use crate::checks::data::{sc_module_system, sys};
use crate::checks::geometry_checks::{number_setting, room_void_containing_loc, screen_center};
use crate::checks::report::live;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{Part, PartId};
use crate::import::model_3ds::{read_3ds, GameModel, ModelType, ScreenQuad};
use crate::js::jsmath::{cos, sin};
use crate::model::mat4::{identity, multiply, translation, Mat4};
use crate::planned::Makers;
use crate::render::library::{bundled_file, Bundled, GivenFile};
use crate::render::sampler::{decode_bmp, decode_texture, game_image, Texture};
use crate::vec3::{cross, sub, unit_div_or_x, Vec3};
use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::sync::{Arc, LazyLock, Mutex, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    pub enum ModelKind {
        Table = "table",
        Chair = "chair",
        ConsoleSeat = "consoleSeat",
        ConsoleScreen = "consoleScreen",
        /// The two displays on a console's screen, drawn as they are, unlit.
        LargeDisplay = "largeDisplay",
        SmallDisplay = "smallDisplay",
    }
}

/// What is drawn at a place: three corners a triangle, in the model's own space.
#[derive(Clone)]
pub struct ModelMesh {
    pub kind: ModelKind,
    pub tris: Arc<[Vec3]>,
    pub normals: Arc<[Vec3]>,
    pub uvs: Arc<[[f32; 2]]>,
}

#[derive(Clone)]
pub struct Placed {
    pub mesh: usize,
    /// The part it stands for.
    pub part: PartId,
    pub at: Mat4,
    /// The way its ambient light comes from: the part's own z (`ambientUp`).
    pub up: Vec3,
    /// Its picture, of the bundled models' or pictures' folder.
    pub picture: String,
    /// Drawn as the picture is, whatever the light (TextureShader).
    pub unlit: bool,
    /// The room it is lit by: the part's group.
    pub room: Vec<u16>,
}

#[derive(Clone, Default)]
pub struct GameModels {
    pub meshes: Vec<ModelMesh>,
    pub placed: Vec<Placed>,
    /// Some model couldn't be read, nor the cube the game puts in its place.
    pub missing: bool,
}

/// "spherical ambient lighting that drops off to 20%": what is left of it from below (OpenShoresMain@063e763
/// src/lib/graphics/resources/shaders/ModelTex.v.glsl:180, whose number is .15).
pub const MODEL_AMBIENT_FLOOR: f64 = 0.15;

/// The file each model is, and the cube drawn where one is missing (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/davessel.cpp:18041-18043, 18080-18082; OpenShoresMain@063e763
/// src/lib/atom/parts/dpconsole.cpp:148-151, 179-182).
const TABLE: &str = "mGameTable.3dsN";
const CHAIR: &str = "mGameChair.3dsN";
const SEAT: &str = "mConsoleSeat.3dsN";
const SCREEN: &str = "mConsoleScreen.3dsN";
const STAND_IN: &str = "BoltCube.3dsX";
/// What the seat and the screen are covered with, whatever texture they name (OpenShoresMain@063e763
/// src/lib/atom/parts/dpconsole.cpp:65, 90, 110, 250).
const CONSOLE_PICTURE: &str = "mConsoleTex.png";
/// The small display's, the same on every console of a ship (OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:142).
pub const LOWER_CONSOLE_PICTURE: &str = "txConsole_Lower.bmp";

/// A bundled model as read, and the file it was read from.
type Read = (Arc<GivenFile>, Option<Arc<GameModel>>);

fn model(file: &str) -> Option<Arc<GameModel>> {
    static READ: LazyLock<Mutex<HashMap<String, Read>>> = LazyLock::new(Mutex::default);
    let from = bundled_file(Bundled::Models, file)?;
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, made)) = read.get(file).filter(|(of, _)| Arc::ptr_eq(of, &from)) {
        return made.clone();
    }
    let made = read_3ds(&from.bytes, ModelType::of(file), 1.0).ok().filter(|m| !m.tris.is_empty()).map(Arc::new);
    read.insert(file.to_owned(), (from, made.clone()));
    made
}

/// The picture a model shows, as the game loads it: repeating, without mip levels (CreateTextureFromBitmap's defaults,
/// OpenShoresMain@063e763 src/lib/graphics/augleffects.h:939-940).
pub fn model_picture(file: &str) -> Option<Arc<Texture>> {
    let made = game_image(file).or_else(|| {
        let f = bundled_file(Bundled::Models, file)?;
        f.made.get_or_init(|| if file.ends_with(".bmp") { decode_bmp(&f.bytes) } else { decode_texture(&f.bytes) }.ok().map(Arc::new)).clone()
    });
    made.map(|t| t.as_drawn(false, true))
}

/// What an old-style console's large display shows with nobody at it: the picture each starts with (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:3184-3198). The command console has none, and so no screen: a chair alone
/// (DpConsoleEmpty::Render, OpenShoresMain@063e763 src/lib/atom/parts/dpconsoleempty.cpp:47-58).
fn display_of(console: u8) -> Option<&'static str> {
    Some(match console {
        CONSOLE_ENGINEER => "ec_Console.bmp",
        CONSOLE_FIRE_CONTROL => "txConsoleWeapon.bmp",
        CONSOLE_HELM => "pc_Console.bmp",
        CONSOLE_MEDIC => "txConsoleSurgery.bmp",
        CONSOLE_NAVIGATOR => "txConsoleNav.bmp",
        CONSOLE_POWER_RELAY => "dc_Console.bmp",
        CONSOLE_SENSOR => "sc_Console.bmp",
        CONSOLE_SHIELD => "txConsoleShield.bmp",
        CONSOLE_TRANSPORTER => "txConsoleTransporter.bmp",
        _ => return None,
    })
}

/// The large display of a command console that shows another station's panel. Which panel is the page's to know.
pub const COMMAND_PICTURE: &str = "txCnCConsole.bmp";

/// Whether a ship draws the part's models. A game table only where its middle is in a room (AuScParts::GameTables). Consoles
/// are listed by the system of the module they hold, the transporters' apart, and each list is drawn for its own types only
/// (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:9294-9541).
fn is_drawn(d: &Arc<Design>, p: &Arc<Part>) -> Result<bool, SohError> {
    Ok(match p.ty {
        CONSOLE_COMMAND => true,
        CONSOLE_ENGINEER..=CONSOLE_TRANSPORTER => {
            let module = number_setting(p, "module").unwrap_or(0.0) as u16;
            (sc_module_system(module) == sys::TRANSPORTER) == (p.ty == CONSOLE_TRANSPORTER)
        }
        GAME_TABLE => match screen_center(p) {
            Some(at) => room_void_containing_loc(d, &at, 0.5)? != PartId(0),
            None => false,
        },
        _ => false,
    })
}

// ------------------------------------------------------------------ AuMatrix4x4's turns: each put after what is there

const DEG2RAD: f32 = std::f32::consts::PI / 180.0;

fn turn_z(m: &Mat4, a: f64) -> Mat4 {
    let (c, s, mut t) = (cos(a), sin(a), identity());
    [t[0], t[1], t[4], t[5]] = [c, -s, s, c];
    multiply(m, &t)
}

fn turn_y(m: &Mat4, a: f64) -> Mat4 {
    let (c, s, mut t) = (cos(a), sin(a), identity());
    [t[0], t[2], t[8], t[10]] = [c, s, -s, c];
    multiply(m, &t)
}

fn shift(m: &Mat4, by: Vec3) -> Mat4 {
    multiply(m, &translation(&by))
}

/// The four chairs round a table: what each is turned to, and how far round it stands (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/davessel.cpp:18795-18798). The second is in radians there.
const CHAIRS: [(f32, f32); 4] = [(-135.0 * DEG2RAD, 0.0), (-45.0, 90.0 * DEG2RAD), (45.0 * DEG2RAD, 180.0 * DEG2RAD), (135.0 * DEG2RAD, 270.0 * DEG2RAD)];
/// How far out a chair stands, each way.
const CHAIR_OUT: f64 = 4.5;
/// What a model is lifted by over its lowest point (`- .083f`).
const LIFTED: f64 = 0.083f32 as f64;

/// RenderGameChair (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:18829-18843).
fn chair_at(table: &Mat4, (turned, round): (f32, f32), chair: &GameModel) -> Mat4 {
    let m = shift(&turn_z(table, f64::from(round)), [CHAIR_OUT, CHAIR_OUT, LIFTED - chair.min[2]]);
    turn_z(&m, f64::from(turned - round))
}

/// A model's middle, at its lowest point.
fn foot(m: &GameModel) -> Vec3 {
    [(m.min[0] + m.max[0]) / 2.0, (m.min[1] + m.max[1]) / 2.0, m.min[2]]
}

/// Where a console's screen stands before anyone moves it: nearer, lower, and leaned.
const PANEL_DISTANCE: f32 = -1.8;
const PANEL_HEIGHT: f32 = -1.1;
const PANEL_LEAN: f32 = 37.0 * DEG2RAD;

/// RenderConsole's two places (OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:79-107).
fn console_at(part: &Mat4, seat: &GameModel, panel: &GameModel) -> [Mat4; 2] {
    let turned = turn_z(part, FRAC_PI_2);
    let ([x, y, z], [px, py, pz]) = (foot(seat), foot(panel));
    let screen = shift(&turned, [f64::from(PANEL_DISTANCE) - x, -y, f64::from(PANEL_HEIGHT) - z]);
    let leaned = shift(&turn_y(&shift(&screen, [px, py, pz]), f64::from(PANEL_LEAN)), [-px, -py, -pz]);
    [shift(&turned, [-(x + 1.0), -y, -z]), leaned]
}

/// A display's two triangles, lower left first (OpenShoresMain@063e763 src/lib/atom/parts/dpconsole.cpp:207-220).
fn display_mesh(kind: ModelKind, [ll, ul, ur, lr]: &ScreenQuad) -> ModelMesh {
    // Nothing lights it, so its normal is only for the outlines.
    let n = unit_div_or_x(&cross(&sub(lr, ll), &sub(ul, ll)));
    ModelMesh {
        kind,
        tris: [*ll, *ul, *ur, *ur, *lr, *ll].into(),
        normals: [n; 6].into(),
        uvs: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]].into(),
    }
}

/// The meshes given so far, one of a kind, and what stands where.
#[derive(Default)]
struct Made {
    out: GameModels,
    models: HashMap<&'static str, Option<Arc<GameModel>>>,
}

impl Made {
    /// The model of `file`, or the game's stand-in.
    fn model(&mut self, file: &'static str) -> Option<Arc<GameModel>> {
        let m = self.models.entry(file).or_insert_with(|| model(file).or_else(|| model(STAND_IN))).clone();
        self.out.missing |= m.is_none();
        m
    }

    fn mesh(&mut self, kind: ModelKind, make: impl FnOnce() -> ModelMesh) -> usize {
        let meshes = &mut self.out.meshes;
        meshes.iter().position(|m| m.kind == kind).unwrap_or_else(|| {
            meshes.push(make());
            meshes.len() - 1
        })
    }

    fn put(&mut self, p: &Part, up: Vec3, kind: ModelKind, m: &GameModel, at: Mat4, picture: &str) {
        let mesh = self.mesh(kind, || ModelMesh { kind, tris: m.tris[..].into(), normals: m.normals[..].into(), uvs: m.uvs[..].into() });
        self.place(p, up, mesh, at, picture, false);
    }

    fn place(&mut self, p: &Part, up: Vec3, mesh: usize, at: Mat4, picture: &str, unlit: bool) {
        let room = p.header.group.as_deref().unwrap_or(&[]).to_vec();
        self.out.placed.push(Placed { mesh, part: p.id, at, up, picture: picture.to_owned(), unlit, room });
    }

    fn table(&mut self, p: &Part, up: Vec3, part: &Mat4) {
        // With either missing the game draws neither.
        let (Some(table), Some(chair)) = (self.model(TABLE), self.model(CHAIR)) else { return };
        let picture = |m: &GameModel| m.texture.clone().unwrap_or_default();
        self.put(p, up, ModelKind::Table, &table, shift(part, [0.0, 0.0, LIFTED - table.min[2]]), &picture(&table));
        for way in CHAIRS {
            self.put(p, up, ModelKind::Chair, &chair, chair_at(part, way, &chair), &picture(&chair));
        }
    }

    fn console(&mut self, p: &Part, up: Vec3, part: &Mat4, command_screens: bool) {
        let (Some(seat), Some(panel)) = (self.model(SEAT), self.model(SCREEN)) else { return };
        let [at_seat, at_panel] = console_at(part, &seat, &panel);
        self.put(p, up, ModelKind::ConsoleSeat, &seat, at_seat, CONSOLE_PICTURE);
        let Some(display) = display_of(p.ty).or(Some(COMMAND_PICTURE).filter(|_| command_screens)) else { return };
        self.put(p, up, ModelKind::ConsoleScreen, &panel, at_panel, CONSOLE_PICTURE);
        if let [large, small] = &panel.screens[..] {
            for (kind, quad, picture) in [(ModelKind::LargeDisplay, large, display), (ModelKind::SmallDisplay, small, LOWER_CONSOLE_PICTURE)] {
                let mesh = self.mesh(kind, || display_mesh(kind, quad));
                self.place(p, up, mesh, at_panel, picture, true);
            }
        }
    }
}

/// Every model a ship with nobody at its stations is drawn with, in the game's order: consoles, then tables.
pub fn game_models_of(d: &Arc<Design>) -> Result<GameModels, SohError> {
    game_models_with(d, false)
}

/// The same. `command_screens`: with the screen that a command console has while it shows another station's panel to the one who sits there (preview/stations.rs `become_station`), its large display under
/// `COMMAND_PICTURE`.
pub fn game_models_with(d: &Arc<Design>, command_screens: bool) -> Result<GameModels, SohError> {
    let mut made = Made::default();
    for tables in [false, true] {
        for p in live(d).filter(|p| (p.ty == GAME_TABLE) == tables && matches!(p.ty, GAME_TABLE | CONSOLE_COMMAND..=CONSOLE_TRANSPORTER)) {
            if !is_drawn(d, p)? {
                continue;
            }
            let Some(f) = quad_frame(p) else { continue };
            let ([a, b, c], [e, g, h], [i, j, k], o) = (f.x, f.y, f.z, f.o);
            let part = [a, e, i, o[0], b, g, j, o[1], c, h, k, o[2], 0.0, 0.0, 0.0, 1.0];
            if !part.iter().all(|x| x.is_finite()) {
                continue;
            }
            if tables { made.table(p, f.z, &part) } else { made.console(p, f.z, &part, command_screens) }
        }
    }
    Ok(made.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::mat4::apply_point;

    fn block(min: Vec3, max: Vec3) -> GameModel {
        GameModel { tris: vec![], normals: vec![], uvs: vec![], min, max, texture: None, seats: vec![], screens: vec![] }
    }

    /// Four and a half feet out each way, a quarter turn between them, on the floor; and one not squared to the table.
    #[test]
    fn one_chair_of_four_is_turned_by_radians() {
        let chair = block([-1.0, -1.0, 0.5], [1.0, 1.0, 3.0]);
        let at = CHAIRS.map(|way| chair_at(&identity(), way, &chair));
        for (m, [x, y]) in at.iter().zip([[4.5, 4.5], [-4.5, 4.5], [-4.5, -4.5], [4.5, -4.5]]) {
            let p = apply_point(m, &[0.0, 0.0, 0.5]);
            assert!((p[0] - x).abs() < 1e-5 && (p[1] - y).abs() < 1e-5 && (p[2] - LIFTED).abs() < 1e-9, "{p:?}");
        }
        let turned = at.map(|m| crate::js::jsmath::atan2(m[4], m[0]).to_degrees());
        // -45 radians is -2578.31 degrees: seven turns and -58.31.
        for (is, want) in turned.iter().zip([-135.0, -58.31, 45.0, 135.0]) {
            assert!((is - want).abs() < 0.01, "{is} for {want}");
        }
    }
}
