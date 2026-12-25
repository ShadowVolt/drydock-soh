// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The parts that draw a texture of the game's own instead of a palette slot's: screens, panels, stations, names, the
//! empire's flag and the world map (AuScScreen::OwnTexture and its overrides, OpenShoresMain@ae5f268
//! src/lib/data/designs/auscparts.cpp; what a ship makes of them, OpenShoresMain@ae5f268
//! src/lib/atom/entities/vehicles/dasc.cpp:15311-15571). The game's pictures are bundled with the core (library.rs); where
//! they can't be read, a plain panel stands in. The 'edit' look draws what the game's designer draws: each part's
//! OwnTexture on its slot-0 faces (OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4382-4451,
//! 5144-5148). Names are set in the bundled sans font: the game's typeface is the player's own setting
//! (OpenShoresMain@ae5f268 src/lib/global/core/auglobal.cpp:360, 2089).

use crate::build::crew_spots::suffix_of;
use crate::format::binary::Reader;
use crate::format::clamp::FaceOf;
use crate::format::errors::SohError;
use crate::format::part_types::*;
use crate::format::parts::{part_family, Family, Part, PartId};
use crate::geometry::png::{PNG_DECODE_LIMIT_PIXELS, PNG_DECODE_LIMIT_SIDE};
use crate::js::jsmath;
use crate::js::jsnum::{fround, js_min, js_round};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::settings::{setting_of, SettingValue};
use crate::planned::Makers;
use crate::render::commodity_icons::commodity_icon;
use crate::render::icon_parts::{drydock_icon, spot_commodity, uses_drydock_icon, IconParts};
use crate::render::lighting::Look;
use crate::render::sampler::{cool_palette, decode_bmp, decode_texture, designer_mode_flag, from_rgba, game_image, sample_filtered_f32, solid_texture, Texture};
use crate::texture::font::{load_font, rasterise_text, FontChoice, RasteriseTextOpts};
use crate::vec3::{cross, dot, length_hypot, sub, unit_div_over, Vec2, Vec3};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::{Arc, LazyLock, Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The empire a ship is drawn for; what is left out is a neutral placeholder, no empire's.
#[derive(Clone, Default)]
pub struct EmpireOptions {
    /// Drawn by Empire Name parts on a ship. 'Empire Name' when left out, the part's own text (OpenShoresMain@ae5f268
    /// src/lib/data/designs/auscparts.cpp:22390), which the edit view always shows.
    pub name: Option<String>,
    /// Drawn by Empire Flag parts: a PNG. A plain bordered panel of grays, of our own, when left out.
    pub flag: Option<Arc<[u8]>>,
    /// The color of engine glow, [r, g, b] from 0 to 255. A new empire's when left out, [128, 128, 255]
    /// (OpenShoresMain@ae5f268 src/lib/data/core/dgempire.cpp:133-134, OpenShoresMain@ae5f268
    /// src/lib/data/core/dgempire.h:1117-1122).
    pub contrail: Option<Vec3>,
}

/// EmpireOptions, and whether they are what was found of the single-user designer's empire (single_user.rs).
#[derive(Clone, Default)]
pub struct ShownEmpire {
    pub name: Option<String>,
    pub flag: Option<Arc<[u8]>>,
    pub contrail: Option<Vec3>,
    pub single_user: Option<bool>,
}

#[derive(Clone)]
pub struct OwnTexture {
    pub tex: Arc<Texture>,
    /// The game's picture couldn't be read here, so `tex` is a plain panel of our own.
    pub placeholder: bool,
    /// Drawn at full brightness whatever its face says (SetSelfIllumination(1): OpenShoresMain@ae5f268
    /// src/lib/data/designs/auscparts.cpp:14732-14738, 15755-15761, 22024-22030 and the like).
    pub bright: bool,
    /// What the picture doesn't show as the game does, if anything.
    pub note: Option<String>,
}

/// A Sketch's image, or why it has none.
#[derive(Clone)]
pub enum SketchTextureResult {
    Texture(Arc<Texture>),
    Text(String),
}

/// Each such part's picture: in the edit view (its OwnTexture), and on a ship.
fn pictures(ty: u8) -> Option<[&'static str; 2]> {
    let both = |file| Some([file, file]);
    match ty {
        // AuScScreen::OwnTexture takes the part's icon (OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:14597-14602). Aboard, the alert's color (OpenShoresMain@ae5f268
        // src/lib/atom/entities/vehicles/dasc.cpp:3003, 14957-15001): green for a ship at rest. Until somebody has been
        // aboard the game still shows the part's icon, which is red.
        STATUS_ALERT => Some(["ScStatusAlert.png", "AlertGreen.png"]),
        STATUS_LIFE_SUPPORT => both("LifeSupportStatus.png"), // 14416
        STATUS_MISSION => Some(["ScStatusMission.png", "MissionStatus.bmp"]), // OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:3152
        PANEL_FTL_DRIVE => both("AccessFTLDrive.png"),
        PANEL_LIFE_SUPPORT => both("AccessLifeSupport.png"),
        PANEL_MANEUVER_DRIVE => both("AccessManeuverDrive.png"),
        PANEL_POWER_PLANT => both("AccessPowerPlant.png"),
        PANEL_SENSOR => both("AccessSensor.png"),
        PANEL_SHIELD => both("AccessShield.png"),
        PANEL_WEAPON => both("AccessWeapon.png"),
        PANEL_CAPACITOR => both("AccessCapacitor.png"),
        // AuScStation*::OwnTexture (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:15834-16799). On a ship an
        // unmanned station draws its console's own picture (OpenShoresMain@ae5f268
        // src/lib/atom/entities/vehicles/dasc.cpp:8850-9109).
        STATION_COMMAND => both("txCnCConsole.bmp"),
        STATION_DESIGNER => both("txDesignerConsole.bmp"),
        STATION_ENGINEER => both("ec_Console.bmp"),
        STATION_FIRE_CONTROL => both("txConsoleWeapon.bmp"),
        STATION_HELM => both("pc_Console.bmp"),
        STATION_MEDIC => both("txConsoleSurgery.bmp"),
        STATION_NAVIGATOR => both("txConsoleNav.bmp"),
        STATION_POWER_RELAY => both("dc_Console.bmp"),
        STATION_SENSOR => both("sc_Console.bmp"),
        STATION_SHIELD => both("txConsoleShield.bmp"),
        STATION_TRANSPORTER => both("txConsoleTransporter.bmp"),
        // A ship near no world shows the wormhole-space picture (OpenShoresMain@ae5f268
        // src/lib/atom/entities/vehicles/dasc.cpp:3010, 15557-15571).
        STATUS_WORLD_MAP => Some(["ScStatusWorldMap.png", "WormholeSpace.png"]),
        _ => None,
    }
}

/// The edit view's Empire Flag, whatever the empire (AuScEmpireFlag::OwnTexture, OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:22218-22222).
const DESIGNER_FLAG: &str = "ImperiumFlag.png";

/// The icon parts' pictures in the game's designer: each AuScIcon's type icon, which AuScScreen::OwnTexture draws, or its
/// own OwnTexture (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:14597-14601; camera 27890-27895, contrail
/// emitter 19870-19875, tree 26320-26325, shrub 26462-26467, Old Plan 28337-28342). The finished ship draws none of them
/// (IsVisibleInFinalModel), so only the 'edit' look does.
fn icon(ty: u8) -> Option<&'static str> {
    Some(match ty {
        CAMERA => "ScCamera.png",
        TROOP_POST => "ScTroop.png",                            // OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:18330
        CITIZEN_POST => "ScCitizen.png",                        // :18391
        LIVESTOCK_POST => "ScLivestock.png",                    // :18452
        GROUND_VEHICLE_PARKING_SPOT => "ScParkGroundVehicle.png", // :18534
        SPACE_VEHICLE_PARKING_SPOT => "ScParkSpaceVehicle.png", // :18999
        SPACE_VEHICLE_LAUNCHER => "ScLaunchSpaceVehicle.png",   // :19136
        BERTH_CAPT => "Captain.png",                            // :19365
        BERTH_CREW => "Crewman.png",                            // :19426
        BERTH_OFFICER => "Officer.png",                         // :19487
        BERTH_PASSENGER => "Passenger.png",                     // :19548
        BERTH_TROOP => "Troop.png",                             // :19609
        GAME_TABLE => "dp_GameTable.png",                       // :19670
        CONTRAIL_EMITTER => "dp_ContrailEmitter.png",
        POD_BAY => "dp_DropPod.png", // :21285
        // AuScSpaceVehicleLandingSystem::OwnTexture (OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:21666-21671), not its type icon.
        SPACE_VEHICLE_LANDING_SYSTEM => "txLandingSystem.png",
        WATER_VEHICLE_PARKING_SPOT => "ScParkWaterVehicle.png", // :24716
        ROCKET_PARKING_SPOT => "ScParkRocket.png",              // :25593
        TREE => "ScTree.png",
        SHRUB => "ScShrub.png",
        SPACECRAFT_PARKING_SPOT => "ScParkSpacecraft.png", // :27730
        OLD_PLAN => "ScWalkPath.png",
        // A spot without a commodity (AuScItemSpot::TypeIcon, OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:18688-18693; AuScVehicleSpot::TypeIcon, :18852-18857).
        ITEM_SPOT => "it_HandCraft.png",
        VEHICLE_SPOT => "ScParkGroundVehicle.png",
        _ => return None,
    })
}

/// The turret's own texture in the designer (AuScTurret::OwnTexture, OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:21121-21126), on the slot-0 faces of its own pass only: its base and gun show the
/// palette (scene.rs turret_own_pass).
const TURRET_CONSOLE: &str = "txTurretConsole.bmp";

/// A light bulb's picture by its cone (AuScLightBulb::OwnTexture, OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscparts.cpp:21896-21910; IsSpotLight, OpenShoresMain@1c4a45c
/// src/lib/data/designs/auscparts.h:10823-10826). The game compares the stored float cosine; this rebuilds it from degrees,
/// which gives the same float at the 25 degree boundary (own-image.test.ts).
fn bulb_picture(p: Option<&Arc<Part>>) -> &'static str {
    let cos = |name: &str| match p.and_then(|p| setting_of(p, name)) {
        Some(SettingValue::Num(deg)) => fround(jsmath::cos((deg * PI) / 180.0)),
        _ => -1.0,
    };
    let (inner, outer) = (cos("inner_cone"), cos("outer_cone"));
    if !(inner > -1.0 || outer > -1.0) {
        "txLightOmni.png"
    } else if inner > fround(0.906307787) {
        "txLightHeadlight.png"
    } else {
        "txLightStreetLight.png"
    }
}

/// The game picture a part of type `ty` draws in look `look`, by file name: in the 'edit' look what the designer draws (a
/// screen's or icon part's picture, a station's console, a spot's commodity icon, a light bulb's by its cone, the turret's
/// screen, ImperiumFlag.png); on a ship the in-flight pictures. None for a name part, a type without one, a ship's Empire
/// Flag (the empire's own) and a spot whose commodity has no icon (AuGlobal::CommodityBitmapName gives "" for it,
/// OpenShoresMain@ae5f268 src/lib/global/core/auglobal.h:1167-1175). `part` decides spots and light bulbs.
pub fn own_picture_file(ty: u8, look: Look, part: Option<&Arc<Part>>) -> Option<&'static str> {
    let edit = look == Look::Edit;
    if ty == EMPIRE_FLAG {
        return edit.then_some(DESIGNER_FLAG);
    }
    if let Some([edited, ship]) = pictures(ty) {
        return Some(if edit { edited } else { ship });
    }
    match ty {
        _ if !edit => None,
        TURRET => Some(TURRET_CONSOLE),
        LIGHT_BULB => Some(bulb_picture(part)),
        _ => match spot_commodity(part) {
            0.0 => icon(ty),
            c => commodity_icon(c),
        },
    }
}

/// Whether the game's designer draws part `p`: not an old-style console (IsConsole, OpenShoresMain@ae5f268
/// src/lib/atom/entities/design/dadesigner.cpp:4316-4323), nor a spot whose commodity has no icon (no own texture, so the
/// part is skipped: OpenShoresMain@ae5f268 src/lib/atom/entities/design/dadesigner.cpp:4441-4447).
pub fn drawn_by_designer(p: &Arc<Part>) -> bool {
    let c = spot_commodity(Some(p));
    part_family(p.ty) != Some(Family::Console) && (c == 0.0 || commodity_icon(c).is_some())
}

/// Whether a part of type `ty` draws at full brightness: the alert, mission and world map screens, the panels and every
/// station, whose RenderTriangles set SetSelfIllumination(1) (OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:14732-14738, 14889-14895, 15755-15761, 22024-22030 and each panel's). Not the
/// life-support screen, which draws its faces' own (OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:14815-14819), nor icon parts, names or the flag. The turret's gunner screen is
/// (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:20960-20961), but the designer draws its base and gun meshes,
/// which aren't.
pub fn is_bright_own(ty: u8) -> bool {
    ty != STATUS_LIFE_SUPPORT && pictures(ty).is_some()
}

// ------------------------------------------------------------------ Sketch parts

/// The path of the player's own image a Sketch part stores (AuScSketch m_FilePath, OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.h:10402, written as a QString, OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:21359), as stored; None for another part, one naming none, or bytes that don't read.
/// Core never opens it: the caller reads it under its own file rules and hands over the bytes.
pub fn sketch_file_path(p: &Part) -> Option<String> {
    let path = (p.ty == SKETCH).then(|| Reader::new(suffix_of(p)).qstring().ok().flatten()).flatten()?;
    (!path.is_empty()).then(|| String::from_utf16_lossy(&path))
}

/// A Sketch's image from the bytes the caller read: a PNG or BMP (the formats core decodes; the game reads any Qt reads),
/// its size checked from the header against the decode limits before anything is inflated, clamped both ways with mip levels
/// as the designer loads it (CreateTextureFromBitmap(.., true, 1), OpenShoresMain@ae5f268
/// src/lib/data/designs/auscparts.cpp:21417-21421). A text says why not, in plain words.
pub fn sketch_texture(bytes: &[u8]) -> Result<SketchTextureResult, SohError> {
    let why = |s: String| Ok(SketchTextureResult::Text(s));
    let png = bytes.starts_with(b"\x89PNG\r\n\x1a\n");
    if !png && !bytes.starts_with(b"BM") {
        return why("its image isn't a PNG or BMP, the formats Drydock reads".to_owned());
    }
    if let Some([w, h]) = header_size(bytes, png) {
        let (x, y) = (f64::from(w), f64::from(h));
        if x > PNG_DECODE_LIMIT_SIDE || y > PNG_DECODE_LIMIT_SIDE || x * y > PNG_DECODE_LIMIT_PIXELS {
            return why(format!("its image is too large to draw ({w} by {h} pixels)"));
        }
    }
    match if png { decode_texture(bytes) } else { decode_bmp(bytes) } {
        Ok(t) => Ok(SketchTextureResult::Texture(Arc::new(t).as_drawn(true, false))),
        Err(_) => why("its image doesn't decode".to_owned()),
    }
}

/// What a caller's file is drawn as: each makes another picture of the same bytes.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum FileAs {
    Sketch,
    Flag,
    /// As InitDesignerMode enlarges it.
    SingleUserFlag,
}

struct FilePicture {
    what: FileAs,
    file: Arc<[u8]>,
    made: SketchTextureResult,
    /// Asked for since cool_pictures was here last.
    asked: bool,
}

impl FilePicture {
    /// The bytes it holds, its mip levels taken as made.
    fn size(&self) -> usize {
        self.file.len() + if let SketchTextureResult::Texture(t) = &self.made { t.px.len() / 3 * 4 } else { 0 }
    }
}

/// The pictures made of callers' files, the longest unused first. A file's bytes come anew with every call, so they are told
/// by what they hold. FILE_PICTURES_BYTES at most are kept, and the last one always.
static FILE_PICTURES: Mutex<Vec<FilePicture>> = Mutex::new(Vec::new());
const FILE_PICTURES_BYTES: usize = 64 * 1024 * 1024;

/// The picture of `file` as `what`, made when it isn't there.
pub(crate) fn file_picture(what: FileAs, file: &Arc<[u8]>, make: impl FnOnce() -> Result<SketchTextureResult, SohError>) -> Result<SketchTextureResult, SohError> {
    let lock = || FILE_PICTURES.lock().unwrap_or_else(PoisonError::into_inner);
    {
        let mut all = lock();
        if let Some(i) = all.iter().position(|p| p.what == what && p.file == *file) {
            let mut p = all.remove(i);
            p.asked = true;
            let made = p.made.clone();
            all.push(p);
            return Ok(made);
        }
    }
    let made = make()?;
    let mut all = lock();
    all.push(FilePicture { what, file: file.clone(), made: made.clone(), asked: true });
    let mut bytes: usize = all.iter().map(FilePicture::size).sum();
    while bytes > FILE_PICTURES_BYTES && all.len() > 1 {
        bytes -= all.remove(0).size();
    }
    Ok(made)
}

/// Lets go of the decoded pictures nobody asked for since it was called last: those of callers' files, and the palette drawn
/// last. Called where the core lets go of kept answers (handles.rs); two calls with no render between them let all of them go.
pub(crate) fn cool_pictures() {
    let gone: Vec<FilePicture> = {
        let mut all = FILE_PICTURES.lock().unwrap_or_else(PoisonError::into_inner);
        let (kept, gone) = std::mem::take(&mut *all).into_iter().partition(|p| p.asked);
        *all = kept;
        all.iter_mut().for_each(|p| p.asked = false);
        gone
    };
    drop(gone);
    cool_palette();
}

/// Width and height from a PNG's IHDR or a BMP's header, before any decoding; None when the header is too short.
fn header_size(b: &[u8], png: bool) -> Option<[u32; 2]> {
    let at = |i: usize| b.get(i..)?.first_chunk::<4>().copied();
    if png {
        Some([u32::from_be_bytes(at(16)?), u32::from_be_bytes(at(20)?)])
    } else {
        Some([i32::from_le_bytes(at(18)?).unsigned_abs(), i32::from_le_bytes(at(22)?).unsigned_abs()])
    }
}

/// The longest file name a note shows; a longer one is cut, its end kept.
const NOTE_NAME_LIMIT: usize = 60;

/// The note for a Sketch part that keeps its palette faces (the game leaves such a part out: Drydock shows its faces
/// instead). It names the file by its name alone, cut to NOTE_NAME_LIMIT characters: a stored path is a path on someone's
/// computer, and a render's notes may be shared.
pub fn sketch_note(id: PartId, path: Option<&str>, why: &str) -> String {
    let name: Vec<u16> = path.and_then(|p| p.split(['\\', '/']).rfind(|x| !x.is_empty())).unwrap_or("").encode_utf16().collect();
    let shown = match name.len() {
        0 => String::new(),
        n if n > NOTE_NAME_LIMIT => format!(" (…{})", String::from_utf16_lossy(&name[n - (NOTE_NAME_LIMIT - 1)..])),
        _ => format!(" ({})", String::from_utf16_lossy(&name)),
    };
    format!("Sketch part {id}{shown} shows its plain faces: {why}")
}

// ------------------------------------------------------------------ names, panels and flags

const LIVE_NOTE: &str = "screens and stations show the picture the game starts them with, not live readings";

/// Whether a part of type `ty` draws its own texture in look `look`; icon parts and the turret only in the 'edit' look.
pub fn is_own_textured(ty: u8, look: &Look) -> bool {
    let named = matches!(ty, EMPIRE_FLAG | EMPIRE_NAME | SHIP_NAME | CAPT_NAME | BERTH_NAME);
    named || pictures(ty).is_some() || (*look == Look::Edit && (icon(ty).is_some() || ty == LIGHT_BULB || ty == TURRET))
}

pub fn is_station(ty: u8) -> bool {
    (STATION_COMMAND..=STATION_TRANSPORTER).contains(&ty) || ty == STATION_DESIGNER
}

/// The gray of a picture that isn't there.
fn panel() -> Arc<Texture> {
    static PANEL: LazyLock<Arc<Texture>> = LazyLock::new(|| Arc::new(solid_texture(&[70.0, 74.0, 82.0])).as_drawn(true, false));
    PANEL.clone()
}

/// 16 pt (QFont(TypefaceSans(), 16), OpenShoresMain@ae5f268 src/lib/global/core/auglobal.cpp:360) at 96 dpi.
const NAME_EM_PX: f64 = (16.0 * 96.0) / 72.0;
/// A name longer than this is cut, so a text can't make a texture of any size.
const NAME_LIMIT: usize = 200;
/// How many names' textures are kept.
const NAMES_KEPT: usize = 64;

/// AuGLEffects::GetRenderTextItem (OpenShoresMain@ae5f268 src/lib/graphics/augleffects.cpp:1365-1418): white text on clear,
/// as wide and tall as the text's rectangle and 2 pixels more, which its part's quad then stretches over. None when the font
/// can't be read, which is asked again the next time.
pub fn name_texture(text: &str) -> Option<Arc<Texture>> {
    static MADE: LazyLock<Mutex<HashMap<String, Arc<Texture>>>> = LazyLock::new(Mutex::default);
    let s: String = text.chars().take(NAME_LIMIT).collect();
    let mut made = MADE.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(t) = made.get(&s) {
        return Some(t.clone());
    }
    let font = load_font(&FontChoice::Sans).ok()?;
    let m = rasterise_text(&font, &s, &RasteriseTextOpts { em_px: NAME_EM_PX, pad: None, track_em: None }).ok()?;
    let (mw, mh) = (m.w as usize, m.h as usize);
    let (w, h) = (mw + 2, mh + 2);
    let mut px = vec![0u8; w * h * 4];
    let out = px.as_chunks_mut::<4>().0;
    // The rectangle sits at (-1, -1) in the image (textrect.moveTo), so its two spare pixels are at the right and bottom.
    for y in 1..mh {
        for x in 1..mw {
            let a = js_round(js_min(1.0, f64::from(m.a[y * mw + x])) * 255.0) as u8;
            if a != 0 {
                out[(y - 1) * w + x - 1] = [255, 255, 255, a];
            }
        }
    }
    let t = Arc::new(from_rgba(w as u32, h as u32, px)).as_drawn(true, true);
    if made.len() > NAMES_KEPT {
        made.clear();
    }
    made.insert(s, t.clone());
    Some(t)
}

/// The text a name part shows: the part's own before there is a ship (edit), a ship's with nobody aboard otherwise.
pub fn name_text(ty: u8, look: Look, ship_name: Option<&str>, empire_name: Option<&str>) -> Option<String> {
    let ship = look != Look::Edit;
    let text = match ty {
        // InitPreview, OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:15514-15526; OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:22524
        SHIP_NAME if ship => ship_name.filter(|n| !n.is_empty()).unwrap_or("Unnamed Design"),
        SHIP_NAME => "Spacecraft Name",
        // OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:15488; OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:22658
        CAPT_NAME if ship => "No Commander",
        CAPT_NAME => "Captain's Name",
        // OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:15454; OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:28480
        BERTH_NAME if ship => "Unassigned",
        BERTH_NAME => "Berth Assignee's Name",
        // The part's own text until the ship knows its empire (OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:22390), then its name (OpenShoresMain@ae5f268
        // src/lib/atom/entities/vehicles/dasc.cpp:15426-15431).
        EMPIRE_NAME => empire_name.filter(|_| ship).unwrap_or("Empire Name"),
        _ => return None,
    };
    Some(text.to_owned())
}

/// The flag shown when none is given, of our own: a gray panel with a darker border, three wide to two tall.
fn plain_flag() -> &'static Arc<Texture> {
    static FLAG: OnceLock<Arc<Texture>> = OnceLock::new();
    const W: u32 = 48;
    const H: u32 = 32;
    const EDGE: u32 = 2;
    FLAG.get_or_init(|| {
        let edge = |x: u32, y: u32| x < EDGE || y < EDGE || x >= W - EDGE || y >= H - EDGE;
        let texel = |x: u32, y: u32| if edge(x, y) { [96, 96, 96, 255] } else { [160, 160, 160, 255] };
        Arc::new(from_rgba(W, H, (0..H).flat_map(|y| (0..W).flat_map(move |x| texel(x, y))).collect::<Vec<u8>>()))
    })
}

/// An empire's flag: the PNG, or for the single-user empire as InitDesignerMode enlarges it (designer_mode_flag).
fn flag_image(png: &Arc<[u8]>, single_user: bool) -> Result<Arc<Texture>, SohError> {
    let made = file_picture(if single_user { FileAs::SingleUserFlag } else { FileAs::Flag }, png, || {
        let t = single_user.then(|| designer_mode_flag(png)).flatten().map_or_else(|| decode_texture(png), Ok)?;
        Ok(SketchTextureResult::Texture(Arc::new(t)))
    })?;
    match made {
        SketchTextureResult::Texture(t) => Ok(t),
        SketchTextureResult::Text(why) => Err(SohError::new(why)),
    }
}

/// The life support display with its reading added: a tile of LifeSupportStatusIndicators.png, 6 across and 5 up, over the
/// whole quad, GL_SRC_ALPHA, GL_ONE (OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:9255-9355): the first of
/// the working columns and the row for 50% pressure, which is what a ship starts with (OpenShoresMain@ae5f268
/// src/lib/atom/entities/vehicles/dasc.cpp:13681-13682).
fn with_air_reading(base: Arc<Texture>) -> Arc<Texture> {
    /// The display and the tiles a reading was made from, and it.
    static READING: Mutex<Option<[Arc<Texture>; 3]>> = Mutex::new(None);
    let Some(tiles) = game_image("LifeSupportStatusIndicators.png") else { return base };
    let mut kept = READING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some([b, t, reading]) = &*kept {
        if Arc::ptr_eq(b, &base) && Arc::ptr_eq(t, &tiles) {
            return reading.clone();
        }
    }
    let mut px = base.px.to_vec();
    let (w, h) = (f64::from(base.w), f64::from(base.h));
    for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (x, y) = ((i % base.w as usize) as f64, (i / base.w as usize) as f64);
        let (u, v) = ((1.0 + (x + 0.5) / w) / 6.0, (2.0 + 1.0 - (y + 0.5) / h) / 5.0);
        let q = sample_filtered_f32(&tiles, u, v, 0.0).map(f64::from);
        for k in 0..3 {
            p[k] = js_min(255.0, f64::from(p[k]) + js_round(255.0 * q[k] * q[3])) as u8;
        }
    }
    let reading = Arc::new(from_rgba(base.w, base.h, px));
    *kept = Some([base, tiles, reading.clone()]);
    reading
}

named! {
    /// What of an empire a placeholder stands in for.
    pub enum MissingWhat {
        Name = "name",
        Flag = "flag",
    }
}

/// A note on a placeholder, saying why when the single-user empire was asked for.
pub fn missing(empire: &ShownEmpire, what: MissingWhat, note: &str) -> String {
    match what {
        _ if empire.single_user != Some(true) => note.to_owned(),
        MissingWhat::Flag => format!("Drydock's copy of the single-user empire's flag couldn't be read, so {note}"),
        MissingWhat::Name => format!("the single-user empire's name wasn't found (in a game source tree), so {note}"),
    }
}

/// The texture a part of type `ty` draws, for one that has its own; None for one that doesn't. `part` decides spots and
/// light bulbs. `icons` says which pictures icon parts show in the 'edit' look: Drydock's own icons (when left out) or the
/// game designer's. Refuses an empire's flag that doesn't decode.
pub fn own_texture(ty: u8, look: Look, ship_name: Option<&str>, empire: &ShownEmpire, part: Option<&Arc<Part>>, icons: Option<IconParts>) -> Result<Option<OwnTexture>, SohError> {
    let edit = look == Look::Edit;
    let shown = |tex: Arc<Texture>, bright: bool, note: Option<String>| Ok(Some(OwnTexture { tex, placeholder: false, bright, note }));
    let stand_in = |tex: Arc<Texture>, bright: bool, note: String| Ok(Some(OwnTexture { tex, placeholder: true, bright, note: Some(note) }));
    if let Some(p) = part.filter(|_| edit && icons != Some(IconParts::Game) && uses_drydock_icon(ty)) {
        return match drydock_icon(p) {
            Some(tex) => shown(tex, false, None),
            None => stand_in(panel(), false, "Drydock's icons for icon parts couldn't be read, so icon parts are drawn as plain panels".to_owned()),
        };
    }
    if let Some(text) = name_text(ty, look, ship_name, empire.name.as_deref()) {
        let unnamed = ty == EMPIRE_NAME && !edit && empire.name.is_none();
        return match name_texture(&text) {
            Some(tex) => shown(tex, false, unnamed.then(|| missing(empire, MissingWhat::Name, "Empire Name parts show a placeholder (pass empire.name)"))),
            None => stand_in(panel(), false, "the bundled font can't be read here, so name parts are drawn as plain panels".to_owned()),
        };
    }
    if ty == EMPIRE_FLAG {
        // The designer draws ImperiumFlag.png, reading no empire, with mip levels, clamped (OpenShoresMain@ae5f268
        // src/lib/data/designs/auscparts.cpp:22222); a ship the empire's flag, without (OpenShoresMain@ae5f268
        // src/lib/atom/entities/vehicles/dasc.cpp:15368).
        if edit {
            return match game_image(DESIGNER_FLAG) {
                Some(img) => shown(img.as_drawn(true, false), false, None),
                None => stand_in(plain_flag().as_drawn(true, false), false, format!("the designer's flag picture ({DESIGNER_FLAG}) can't be read here, so Empire Flag parts show a plain panel")),
            };
        }
        return match &empire.flag {
            Some(png) => shown(flag_image(png, empire.single_user == Some(true))?.as_drawn(true, true), false, None),
            None => stand_in(plain_flag().as_drawn(true, true), false, missing(empire, MissingWhat::Flag, "Empire Flag parts show a plain panel (pass empire.flag)")),
        };
    }
    let Some(file) = own_picture_file(ty, look, part).filter(|_| is_own_textured(ty, &look)) else { return Ok(None) };
    let bright = is_bright_own(ty);
    let Some(img) = game_image(file) else {
        return stand_in(panel(), bright, "Drydock's copies of the game's pictures couldn't be read, so screens, panels, stations and icon parts are drawn as plain panels".to_owned());
    };
    // The world map repeats with mips (OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:3010), the mission
    // screen repeats without (OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:3152), the rest clamp with
    // mips.
    let no_mips = matches!(file, "MissionStatus.bmp" | "AlertGreen.png");
    let repeats = no_mips || file == "WormholeSpace.png";
    let img = if ty == STATUS_LIFE_SUPPORT && !edit { with_air_reading(img) } else { img };
    // The designer shows these same stills, so only a ship's look says the readings aren't live.
    shown(img.as_drawn(!repeats, no_mips), bright, (!edit && pictures(ty).is_some()).then(|| LIVE_NOTE.to_owned()))
}

// ------------------------------------------------------------------ a flag's quad

/// A quad face's corners ll, ul, ur, lr (AuScFaceQuad: its triangles are 0, 1, 2 and 2, 3, 0); None when it isn't a quad's
/// two triangles.
pub fn quad_corners((m, f): FaceOf<'_>) -> Option<[Vec3; 4]> {
    let (t, pos) = (m.tris(f), m.shape.pos.view());
    let at = |c: u32| *pos.at(3 * t.start + c);
    (t.len() == 2).then(|| [at(0), at(1), at(2), at(4)])
}

/// How a ship scales a flag's quad to the flag's shape: its longer side whole (OpenShoresMain@ae5f268
/// src/lib/atom/entities/vehicles/dasc.cpp:15366-15383).
pub fn flag_scale(w: u32, h: u32) -> Vec2 {
    let (x, y) = (f64::from(w), f64::from(h));
    if w == 0 || h == 0 {
        [1.0, 1.0]
    } else if h <= w {
        [1.0, y / x]
    } else {
        [x / y, 1.0]
    }
}

/// AuScEmpireFlag::RenderTrianglesScaled (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:22234-22273) on every
/// quad of `m`: scaled about its middle in its plane's own axes: AuScFaceQuad::FacePlane's (OpenShoresMain@ae5f268
/// src/lib/math/auscface.cpp:3425-3433), X from its first corner to its last and Y square to it, not the base
/// AuScFace::FacePlane's arbitrary axes (OpenShoresMain@ae5f268 src/lib/math/auscface.cpp:1609-1616). It is the only part a
/// ship draws through FacePlane. A scaled face keeps its corners but not its attributes (no self-illumination, opacity 1).
pub fn scaled_flag(m: &Arc<Mesh>, sx: f64, sy: f64) -> Arc<Mesh> {
    if sx == 1.0 && sy == 1.0 {
        return m.clone();
    }
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let mut b = MeshBuilder::new(m.corners_len() / 3, m.faces() as usize);
    for f in 0..m.faces() {
        let Some(moved) = flag_plane((m, f)) else {
            b.copy_face(m, f);
            continue;
        };
        for c in m.corners(f) {
            b.corner(moved(pos.at(c), sx, sy), *nrm.at(c), m.uv.at(c), m.trailer(c));
        }
        b.face(m.kind(f), &[0], m.face_edges(f), None);
        b.as_in(m, f);
    }
    b.finish(Some(m))
}

/// What scales a point about the middle of flag quad `f`, in its plane; None for a face with no such plane.
fn flag_plane(f: FaceOf<'_>) -> Option<impl Fn(&Vec3, f64, f64) -> Vec3> {
    let four = quad_corners(f)?;
    let pos = f.0.shape.pos.view();
    let unit = |a: &Vec3| unit_div_over(a, Some(length_hypot(a)).filter(|l| l.is_finite())?, 0.0);
    let normal = |[a, b, c]: [&Vec3; 3]| unit(&cross(&sub(c, a), &sub(b, a)));
    // The normal of the first triangle, of the second when the first is collapsed (AuScFaceQuad::FaceNormal,
    // OpenShoresMain@ae5f268 src/lib/math/auscface.cpp:2873-2879).
    let t = f.0.tris(f.1).start;
    let n = normal(pos.tri(t)).or_else(|| normal(pos.tri(t + 1)))?;
    let x = unit(&sub(&four[3], &four[0]))?;
    let y = unit(&cross(&n, &x))?;
    let c: Vec3 = std::array::from_fn(|k| four.iter().fold(0.0, |s, p| s + p[k]) / 4.0);
    Some(move |q: &Vec3, sx: f64, sy: f64| {
        let d = sub(q, &c);
        let (a, b) = (dot(&d, &x) * sx, dot(&d, &y) * sy);
        std::array::from_fn(|k| c[k] + a * x[k] + b * y[k])
    })
}
