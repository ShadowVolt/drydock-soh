// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The finish edits: every face field the game stores but the slot and UVs (paint, color theme, opacity, shine,
//! reflectivity, self-illumination: AuScFace::operator>>, OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:1156-1205),
//! every corner field but the UVs (glow color and effect intensity, with linear and radial fades: AuScPoint,
//! OpenShoresMain@1c4a45c src/lib/math/auscface.h:399-405, 479-504), ties of faces to a ship system through their surface
//! effect, and faces_where, which finds faces by what they show. Each edit is over a selection (a whole part means all its
//! faces, as the looks do), in every state picked. Values are written as the game writes a face: a field at its default is
//! left out. A tie takes the effect number the game's ship reads from its station: FTL drives from the engineer station's
//! WhichEffect, weapons from the fire control station's (DaSc::ConsoleEffectWhich), transporter pads from the transporter
//! station's (DaSc::ConsoleTransporterEffectWhich, OpenShoresMain@1c4a45c
//! src/lib/atom/entities/vehicles/dasc.cpp:16332-16354; each picks its effect, EFF_FTLDrive1 + which, EFF_TransporterPad1 +
//! which or EFF_Weapon1 + which, at :16146, 16184-16190, 16201, 16221-16276).

use crate::companion::surface::surface_of;
use crate::companion::{Companion, Text};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::build::fresh_look::is_plain;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::part_types::{CONSOLE_ENGINEER, CONSOLE_FIRE_CONTROL, CONSOLE_TRANSPORTER, STATION_ENGINEER, STATION_FIRE_CONTROL, STATION_TRANSPORTER};
use crate::format::parts::{PartId, StateId};
use crate::given::{FacesOrAll, StateOrAll};
use crate::js::json::Map;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::knowledge::textures::{looks, Look, LookName, LookSurfaceUV};
use crate::mesh::{Columns, Mesh};
use crate::model::args::{field, js_text, quoted, FromValue};
use crate::model::commands::{check_face_patch, glow_of, patched_attr, with_effect_intensity, with_glow, write_mesh_faces, AttrPatch, MeshFaces};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::settings::{setting_of, SettingValue};
use crate::planned::Makers;
use crate::texture::image::png_size;
use crate::texture::looks::{all_faces, with_effect_uvs, EffectUvMode};
use crate::texture::pack_islands::by_mesh;
use crate::texture::surface_state::{faces_by_slot, has_image, in_rect, slot_of_face, FaceAt};
use crate::texture::uv::{resolve_selection, UvSelection, UvSelectionInclude};
use crate::vec3::{distance_hypot, dot, sub, Vec3};
use crate::wire::Value;
use std::sync::Arc;

const FINISH: &str = "can't set the finish";
const GLOW: &str = "can't set corner glow";
const INTENSITY: &str = "can't set effect intensity";
const TIE: &str = "can't tie the faces to a system";
const UNTIE: &str = "can't untie the faces";
const WHERE: &str = "facesWhere can't look";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("setFinish", |a, _| {
        let patch = FinishPatch::read(a.value(1)?.as_ref())?;
        Ok(Arc::new(SetFinish { faces: crate::texture::uv::given_selection(a.value(0)?), patch }))
    });
    makers.add("setCornerGlow", |a, _| {
        let refuse = || SohError::new(format!("{GLOW}: glow is [r, g, b] (0 to 255) or a fade of two"));
        let glow = match a.value(1)?.ok_or_else(refuse)? {
            v @ Value::List(_) => SetCornerGlowGlow::Color(read_rgb(&v, GLOW)?),
            Value::Obj(m) => SetCornerGlowGlow::Fade(Fade::read(&m, GLOW, &|v| read_rgb(v, GLOW))?),
            _ => return Err(refuse()),
        };
        let at = read_at(a.value(2)?.as_ref(), GLOW)?;
        Ok(Arc::new(SetCornerGlow { faces: crate::texture::uv::given_selection(a.value(0)?), glow, at }))
    });
    makers.add("setEffectIntensity", |a, _| {
        let refuse = || SohError::new(format!("{INTENSITY}: the value is a number or a fade of two"));
        let value = match a.value(1)?.ok_or_else(refuse)? {
            v @ Value::Num(_) => SetEffectIntensityValue::Number(read_number(&v, INTENSITY)?),
            Value::Obj(m) => SetEffectIntensityValue::Fade(Fade::read(&m, INTENSITY, &|v| read_number(v, INTENSITY))?),
            _ => return Err(refuse()),
        };
        let at = read_at(a.value(2)?.as_ref(), INTENSITY)?;
        Ok(Arc::new(SetEffectIntensity { faces: crate::texture::uv::given_selection(a.value(0)?), value, at }))
    });
    makers.add("tieToSystem", |a, _| {
        let given = a.value(1)?;
        let untie = given == Some(Value::Null);
        let opts = TieOptions::read(a.value(2)?.as_ref(), if untie { UNTIE } else { TIE }, untie)?;
        let system = if untie { None } else { Some(SystemName::read(given.as_ref())?) };
        Ok(Arc::new(TieToSystem { faces: crate::texture::uv::given_selection(a.value(0)?), system, opts }))
    });
}

/// How close (feet) a corner must be to a point given in `at` to be changed.
pub const CORNER_AT_FT: f64 = 1e-4;

/// AuScFace::THEME_Count (OpenShoresMain@1c4a45c src/lib/math/auscface.h:1421-1430): themes 0 to 5; past them the face's
/// paint is its own.
pub(crate) const THEME_COUNT: u8 = 6;

/// A color, each channel 0 to 255.
pub type Rgb = Vec3;

/// A value that fades across the corners: linearly from point `from` (the first value) to point `to` (the second), held
/// beyond each end; or radially from `center` (the first) to `radius` feet away (the second), held beyond it.
#[derive(Clone)]
pub enum Fade<T> {
    Line { from: Vec3, to: Vec3, values: [T; 2] },
    Round { center: Vec3, radius: f64, values: [T; 2] },
}

impl<T> Fade<T> {
    fn read(v: &Map, what: &str, value: &dyn Fn(&Value) -> Result<T, SohError>) -> Result<Fade<T>, SohError> {
        let refuse = |m: &str| SohError::new(format!("{what}: {m}"));
        let point = |k: &str| v.get(k).and_then(|p| Vec3::from_value(p, k).ok());
        let Some([a, b]) = v.get("values").and_then(|l| if let Value::List(l) = l { <&[Value; 2]>::try_from(&l[..]).ok() } else { None }) else {
            return Err(refuse("a fade's values are two, its start and its end"));
        };
        if v.get("center").is_some() {
            let center = point("center").ok_or_else(|| refuse("a radial fade's center is [x, y, z] in feet"))?;
            let Some(radius) = v.get("radius").and_then(|r| if let Value::Num(r) = r { Some(*r) } else { None }).filter(|r| *r > 0.0 && r.is_finite()) else {
                return Err(refuse("a radial fade's radius is a number of feet above 0"));
            };
            return Ok(Fade::Round { center, radius, values: [value(a)?, value(b)?] });
        }
        let (from, to) = point("from").zip(point("to")).ok_or_else(|| refuse("a fade is { from, to, values } (linear) or { center, radius, values } (radial), points in feet"))?;
        if from == to {
            return Err(refuse("a linear fade's from and to must be different points"));
        }
        Ok(Fade::Line { from, to, values: [value(a)?, value(b)?] })
    }

    /// Its two values and where `p` falls between them, 0 at its start and 1 at its end, held beyond both.
    fn at(&self, p: &Vec3) -> (&[T; 2], f64) {
        let (values, t) = match self {
            Fade::Round { center, radius, values } => (values, distance_hypot(p, center) / radius),
            Fade::Line { from, to, values } => {
                let d = sub(to, from);
                (values, dot(&sub(p, from), &d) / dot(&d, &d))
            }
        };
        (values, js_min(1.0, js_max(0.0, t)))
    }
}

fn read_rgb(v: &Value, what: &str) -> Result<Rgb, SohError> {
    Vec3::from_value(v, what).ok().filter(|c| c.iter().all(|x| (0.0..=255.0).contains(x))).ok_or_else(|| SohError::new(format!("{what}: a color is [r, g, b], each from 0 to 255")))
}

fn read_number(v: &Value, what: &str) -> Result<f64, SohError> {
    match v {
        Value::Num(x) if x.is_finite() => Ok(*x),
        _ => Err(SohError::new(format!("{what}: the value must be a finite number"))),
    }
}

/// The points whose corners an edit takes; None for every corner of the faces.
fn read_at(v: Option<&Value>, what: &str) -> Result<Option<Vec<Vec3>>, SohError> {
    match v {
        None | Some(Value::Undef) => Ok(None),
        Some(v) => Vec::<Vec3>::from_value(v, what).map(Some).map_err(|_| SohError::new(format!("{what}: at is a list of points, [x, y, z] in feet"))),
    }
}

/// Whether a corner at `p` is one of those an edit takes: every corner when `at` is left out, else those within
/// CORNER_AT_FT of one of its points.
fn picks(at: Option<&[Vec3]>, p: &Vec3) -> bool {
    at.is_none_or(|at| at.iter().any(|q| distance_hypot(p, q) <= CORNER_AT_FT))
}

// ------------------------------------------------------------------ the edit

/// What an edit makes of a face: its attribute block and some corners' trailers, each when it changes.
#[derive(Default)]
struct FaceEdit {
    attr: Option<Vec<u8>>,
    trailers: Vec<(u32, Vec<u8>)>,
    /// Made anew even when nothing in it changed.
    anew: bool,
}

/// The edit `what` over the faces `sel` picks (every face of a whole part), each face rewritten by `edit`, as one step.
fn edit_faces<'a>(before: &State, sel: &[UvSelection], what: &str, edit: &dyn Fn(&Mesh, u32) -> Result<FaceEdit, SohError>) -> Result<Made<'a>, SohError> {
    let d = before.design();
    let mut writes: Vec<MeshFaces> = vec![];
    for m in resolve_selection(d, &all_faces(sel), what)? {
        let mut picked = m.picked.clone();
        picked.sort_unstable();
        let (mut attrs, mut trailers, mut anew) = (vec![], vec![], false);
        for f in picked {
            let e = edit(&m.faces, f)?;
            anew |= e.anew;
            attrs.extend(e.attr.map(|a| (f, a)));
            trailers.extend(e.trailers);
        }
        if !anew && attrs.is_empty() && trailers.is_empty() {
            continue;
        }
        let mut c = Columns::of(&m.faces);
        if !attrs.is_empty() {
            c.set_attrs(attrs.iter().map(|(f, a)| (*f, &a[..])));
        }
        if !trailers.is_empty() {
            c.set_trailers(trailers.iter().map(|(k, t)| (*k, &t[..])));
        }
        writes.push(MeshFaces { part: m.part, state: m.state, faces: c.finish(Some(&m.faces)) });
    }
    let r = write_mesh_faces(d, &writes)?;
    Ok(Made::new(r.design, r.change))
}

/// Attribute block `a` as the game writes a face, a field at its default left out (OpenShoresMain@1c4a45c
/// src/lib/math/auscface.cpp:1156-1205); None when it is the one the face has.
fn with_attr(was: &[u8], mut a: FaceAttr) -> Option<Vec<u8>> {
    a.color_theme = a.color_theme.filter(|t| *t < THEME_COUNT);
    a.tex_index = a.tex_index.filter(|t| *t != 0);
    a.opacity = a.opacity.filter(|o| *o != 1.0);
    a.paint = a.paint.filter(|p| p.a != 0);
    for v in [&mut a.reflectivity, &mut a.self_illumination, &mut a.shine] {
        *v = v.filter(|v| *v != 0.0);
    }
    a.surface_effect = a.surface_effect.filter(|e| *e != 0);
    let attr = encode_face_attr(&a);
    (attr != was).then_some(attr)
}

// ------------------------------------------------------------------ face fields

const FINISH_KEYS: [&str; 6] = ["paint", "colorTheme", "opacity", "shine", "reflectivity", "selfIllumination"];

/// The face fields setFinish sets, checked: paint, color theme, opacity, shine, reflectivity and self-illumination.
#[derive(Clone, Default)]
pub struct FinishPatch(pub AttrPatch);

impl FinishPatch {
    fn read(v: Option<&Value>) -> Result<FinishPatch, SohError> {
        let refuse = |m: String| SohError::new(format!("{FINISH}: {m}"));
        let Some(Value::Obj(m)) = v else { return Err(refuse("the finish must be an object, as { opacity: 0.5 }".to_string())) };
        if let Some(k) = m.iter().map(|e| e.0).find(|k| !FINISH_KEYS.iter().any(|x| **k == **x)) {
            return Err(refuse(format!("\"{k}\" is not a finish field; they are {}", FINISH_KEYS.join(", "))));
        }
        for k in ["opacity", "shine", "reflectivity", "selfIllumination"] {
            if m.get(k) == Some(&Value::Null) {
                return Err(refuse(format!("{k} must be a number")));
            }
        }
        match field(m, "colorTheme") {
            None | Some(Value::Null) => {}
            v if crate::model::args::is_int(v, 0.0, f64::from(THEME_COUNT - 1)).is_some() => {}
            _ => return Err(refuse("colorTheme is 0 to 5 (exterior primary, secondary, tertiary, interior primary, secondary, tertiary), or null for none".to_string())),
        }
        check_face_patch(m, FINISH).map(FinishPatch)
    }
}

impl FromValue for FinishPatch {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        FinishPatch::read(Some(v))
    }
}

/// setFinish(faces, patch): sets the faces' paint (a QColor; null clears it), color theme (0 to 5: exterior primary,
/// secondary, tertiary, interior primary, secondary, tertiary; null clears it), opacity, shine, reflectivity and
/// self-illumination, in one step however many parts the faces are in. A field left out stays as it is.
#[derive(Clone)]
pub struct SetFinish {
    pub faces: Vec<UvSelection>,
    pub patch: FinishPatch,
}

impl Op for SetFinish {
    fn label(&self) -> String {
        "Set the finish".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        edit_faces(before, &self.faces, FINISH, &|m, f| {
            let was = m.attr(f);
            Ok(FaceEdit { attr: with_attr(was, decode_face_attr(&patched_attr(was, &self.patch.0)?)?), ..FaceEdit::default() })
        })
    }
}

// ------------------------------------------------------------------ corner fields

#[derive(Clone)]
pub enum SetCornerGlowGlow {
    Color(Rgb),
    Fade(Fade<Rgb>),
}

/// setCornerGlow(faces, glow, at?): gives the faces' corners glow color `glow` (0 to 255 each; black clears it), or a fade
/// of two colors across them. With `at`, only the corners at those points (within 1e-4 ft), every one there in the faces
/// picked. The game adds a corner's glow to its light (OpenShoresMain@1c4a45c
/// src/lib/graphics/resources/shaders/Sc.f.glsl:86-89); it is stored as 16 bits a channel.
#[derive(Clone)]
pub struct SetCornerGlow {
    pub faces: Vec<UvSelection>,
    pub glow: SetCornerGlowGlow,
    pub at: Option<Vec<Vec3>>,
}

/// The corners of a face that `at` picks, each passed through `edit` (its place and its trailer), those that change.
fn edit_corners(m: &Mesh, f: u32, at: Option<&[Vec3]>, edit: impl Fn(&Vec3, &[u8]) -> Option<Vec<u8>>) -> FaceEdit {
    let pos = m.shape.pos.view();
    let trailers = m.corners(f).filter(|c| picks(at, pos.at(*c))).filter_map(|c| Some((c, edit(pos.at(c), m.trailer(c))?))).collect();
    FaceEdit { trailers, ..FaceEdit::default() }
}

impl Op for SetCornerGlow {
    fn label(&self) -> String {
        "Set corner glow".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let color = |p: &Vec3| match &self.glow {
            SetCornerGlowGlow::Color(c) => *c,
            SetCornerGlowGlow::Fade(f) => {
                let ([a, b], t) = f.at(p);
                std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
            }
        };
        edit_faces(before, &self.faces, GLOW, &|m, f| Ok(edit_corners(m, f, self.at.as_deref(), |p, trailer| with_glow(trailer, &color(p).map(|c| c / 255.0)))))
    }
}

#[derive(Clone)]
pub enum SetEffectIntensityValue {
    Number(f64),
    Fade(Fade<f64>),
}

/// setEffectIntensity(faces, value, at?): the faces' corners' effect intensity (the game's m_EffInt, a float: how strongly
/// the surface effect shows there; 1 is the game's default), or a fade of two values across them. Stored as the 32-bit
/// float the game keeps. With `at`, only the corners at those points (within 1e-4 ft).
#[derive(Clone)]
pub struct SetEffectIntensity {
    pub faces: Vec<UvSelection>,
    pub value: SetEffectIntensityValue,
    pub at: Option<Vec<Vec3>>,
}

impl Op for SetEffectIntensity {
    fn label(&self) -> String {
        "Set effect intensity".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let value = |p: &Vec3| match &self.value {
            SetEffectIntensityValue::Number(v) => *v,
            SetEffectIntensityValue::Fade(f) => {
                let ([a, b], t) = f.at(p);
                a + (b - a) * t
            }
        };
        edit_faces(before, &self.faces, INTENSITY, &|m, f| Ok(edit_corners(m, f, self.at.as_deref(), |p, trailer| with_effect_intensity(trailer, value(p)))))
    }
}

// ------------------------------------------------------------------ ties to systems

named! {
    /// The systems a face can show the effect of.
    pub enum SystemName {
        Ftl = "ftl",
        LifeSupport = "lifeSupport",
        Maneuver = "maneuver",
        PowerPlant = "powerPlant",
        Sensor = "sensor",
        Shield = "shield",
        Transporter = "transporter",
        Weapon = "weapon",
        Capacitor = "capacitor",
    }
}

const SYSTEM_NAMES: &str = "'ftl', 'lifeSupport', 'maneuver', 'powerPlant', 'sensor', 'shield', 'transporter', 'weapon', 'capacitor'";

/// A numbered set of effects, picked by a station.
struct Numbered {
    /// The effect of index 1 (EFF_FTLDrive1, EFF_TransporterPad1, EFF_Weapon1: OpenShoresMain@1c4a45c
    /// src/lib/math/auscface.h:35-63).
    first: u8,
    count: u8,
    name: &'static str,
    station: &'static str,
    /// The station and console types whose WhichEffect it reads (OpenShoresMain@1c4a45c
    /// src/lib/data/designs/auscparts.h:6584-6754, 7167-7260, 7464-7626, 8032-8122).
    types: [u8; 2],
}

impl SystemName {
    fn read(v: Option<&Value>) -> Result<SystemName, SohError> {
        let name = if let Some(Value::Str(s)) = v { SystemName::from_name(s) } else { None };
        name.ok_or_else(|| SohError::new(format!("{TIE}: the systems are {SYSTEM_NAMES}")))
    }

    /// Its effect: one fixed number, or a numbered set (OpenShoresMain@1c4a45c src/lib/math/auscface.h:30-66).
    fn effect(self) -> Result<u8, Numbered> {
        match self {
            SystemName::Ftl => Err(Numbered { first: 1, count: 4, name: "FTL drives", station: "engineer", types: [STATION_ENGINEER, CONSOLE_ENGINEER] }),
            SystemName::LifeSupport => Ok(5),
            SystemName::Maneuver => Ok(6),
            SystemName::PowerPlant => Ok(7),
            SystemName::Sensor => Ok(8),
            SystemName::Shield => Ok(9),
            SystemName::Transporter => Err(Numbered { first: 10, count: 10, name: "transporter pads", station: "transporter", types: [STATION_TRANSPORTER, CONSOLE_TRANSPORTER] }),
            SystemName::Weapon => Err(Numbered { first: 20, count: 10, name: "weapons", station: "fire control", types: [STATION_FIRE_CONTROL, CONSOLE_FIRE_CONTROL] }),
            SystemName::Capacitor => Ok(30),
        }
    }
}

impl FromValue for SystemName {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        SystemName::read(Some(v))
    }
}

/// The most a tied face keeps of its own glow, self-illumination and each corner glow channel, with dim_own_glow on.
pub const DIM_OWN_GLOW: f64 = 0.15;

/// What tieToSystem takes beside the system.
#[derive(Clone, Default)]
pub struct TieOptions {
    /// For FTL drives, weapons and transporter pads: the station whose effect number the faces follow, by part id, as given.
    pub station: Option<Value>,
    /// Or the number itself: 1 to 4 for FTL drives, 1 to 10 for weapons and transporter pads; NaN for what is no number.
    pub index: Option<f64>,
    /// How the effect frame lies on each face: 'frame' (the default) over the whole face, 'flat' one texel.
    pub layout: Option<EffectUvMode>,
    /// The corners' effect intensity, 1 when left out.
    pub intensity: Option<f64>,
    /// Lower the faces' own glow to a dim base (self-illumination and corner glow at most 0.15), so the effect reads; on by
    /// default.
    pub dim_own_glow: Option<bool>,
}

const TIE_KEYS: [&str; 5] = ["station", "index", "layout", "intensity", "dimOwnGlow"];

impl TieOptions {
    fn read(v: Option<&Value>, what: &str, untie: bool) -> Result<TieOptions, SohError> {
        let refuse = |m: String| SohError::new(format!("{what}: {m}"));
        let m = match v {
            None | Some(Value::Undef) => return Ok(TieOptions::default()),
            Some(Value::Obj(m)) => m,
            Some(_) => return Err(refuse("the options must be an object".to_string())),
        };
        if let Some(k) = m.iter().map(|e| e.0).find(|k| !TIE_KEYS.iter().any(|x| **k == **x)) {
            return Err(refuse(format!("\"{k}\" is not an option; they are {}", TIE_KEYS.join(", "))));
        }
        if untie {
            return Ok(TieOptions::default());
        }
        let given = |k: &str| field(m, k).filter(|v| **v != Value::Null);
        let layout = match given("layout") {
            None => None,
            Some(Value::Str(s)) if s == "frame" => Some(EffectUvMode::Frame),
            Some(Value::Str(s)) if s == "flat" => Some(EffectUvMode::Flat),
            Some(_) => return Err(refuse("layout is 'frame' (the whole effect frame over each face) or 'flat' (one texel)".to_string())),
        };
        let intensity = given("intensity").map(|v| read_number(v, what)).transpose()?;
        let dim_own_glow = match field(m, "dimOwnGlow") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            Some(_) => return Err(refuse("dimOwnGlow is true or false".to_string())),
        };
        let index = field(m, "index").map(|v| if let Value::Num(x) = v { *x } else { f64::NAN });
        Ok(TieOptions { station: field(m, "station").cloned(), index, layout, intensity, dim_own_glow })
    }
}

impl FromValue for TieOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        TieOptions::read(Some(v), TIE, false)
    }
}

/// "1, 2 and 3".
fn listed(xs: &[u16]) -> String {
    let texts: Vec<String> = xs.iter().map(u16::to_string).collect();
    match texts.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
        _ => texts.join(""),
    }
}

/// The effect number tieToSystem gives the faces, or a refusal.
fn effect_for(d: &Design, system: SystemName, opts: &TieOptions) -> Result<u8, SohError> {
    let refuse = |m: String| Err(SohError::new(format!("{TIE}: {m}")));
    let s = match system.effect() {
        Ok(_) if opts.station.is_some() || opts.index.is_some() => return refuse(format!("{} has one effect, so it takes no station or index", system.name())),
        Ok(effect) => return Ok(effect),
        Err(s) => s,
    };
    let Numbered { first, count, name, station, types } = s;
    if opts.station.is_some() && opts.index.is_some() {
        return refuse("give station or index, not both".to_string());
    }
    if let Some(i) = opts.index {
        if i.fract() != 0.0 || !(1.0..=f64::from(count)).contains(&i) {
            return refuse(format!("the index of {name} is 1 to {count}"));
        }
        return Ok(first + i as u8 - 1);
    }
    let mut stations: Vec<u16> = d.parts.iter().filter(|p| types.contains(&p.ty)).map(|p| p.id.0).collect();
    stations.sort_unstable();
    let Some(asked) = &opts.station else {
        if stations.is_empty() {
            return refuse(format!("{name} follow a {station} station's effect number, and there is no such station yet; give index (1 to {count})"));
        }
        let are = if stations.len() == 1 { "station is part" } else { "stations are parts" };
        return refuse(format!("{name} follow a {station} station's effect number: give station (this ship's {station} {are} {}) or index (1 to {count})", listed(&stations)));
    };
    let id = crate::model::args::is_int(Some(asked), 0.0, 65535.0).map(|x| PartId(x as u16));
    let Some(p) = id.and_then(|id| d.parts.held(id)).filter(|p| types.contains(&p.ty)) else {
        let named = if stations.is_empty() { "; this ship has none yet, so give index".to_string() } else { format!("; this ship's are {} {}", if stations.len() == 1 { "part" } else { "parts" }, listed(&stations)) };
        return refuse(format!("part {} is not a {station} station{named}", js_text(Some(asked))));
    };
    // A number the game's dialog never writes would name another system's effect (an engineer's 4 is life support's 5):
    // refused, naming the station, rather than written.
    let which = match setting_of(p, "effect") {
        None => return Ok(first),
        Some(SettingValue::Num(x)) => *x,
        Some(_) => f64::NAN,
    };
    if which.fract() != 0.0 || !(0.0..f64::from(count)).contains(&which) {
        return refuse(format!("part {}, the {station} station, stores effect number {}, which isn't one of its {count} (0 to {}); set its effect, or give index (1 to {count})", p.id, to_js_string(which), count - 1));
    }
    Ok(first + which as u8)
}

/// tieToSystem(faces, system, opts?): ties the faces to a ship system, so they show its surface effect: the system's effect
/// number (FTL drives 1 + the engineer station's effect number, weapons 20 + the fire control station's, transporter pads
/// 10 + the transporter station's; life support 5, the maneuver drive 6, the power plant 7, sensors 8, shields 9, the
/// capacitor 30), effect UVs laid by `layout`, intensity 1 (or `intensity`), and, with dim_own_glow (on by default), the
/// faces' own glow lowered to a dim base. A numbered system needs `station` or `index`. None unties: effect 0, the effect
/// UVs and intensity left as they are.
#[derive(Clone)]
pub struct TieToSystem {
    pub faces: Vec<UvSelection>,
    pub system: Option<SystemName>,
    pub opts: TieOptions,
}

impl Op for TieToSystem {
    fn label(&self) -> String {
        if self.system.is_none() { "Untie from systems" } else { "Tie to a system" }.to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let Some(system) = self.system else {
            return edit_faces(before, &self.faces, UNTIE, &|m, f| {
                let a = decode_face_attr(m.attr(f))?;
                let attr = if a.surface_effect.is_none() { None } else { with_attr(m.attr(f), FaceAttr { surface_effect: None, ..a }) };
                Ok(FaceEdit { attr, ..FaceEdit::default() })
            });
        };
        let effect = effect_for(before.design(), system, &self.opts)?;
        let layout = self.opts.layout.unwrap_or(EffectUvMode::Frame);
        let intensity = self.opts.intensity.unwrap_or(1.0);
        let dim = self.opts.dim_own_glow != Some(false);
        edit_faces(before, &self.faces, TIE, &|m, f| {
            let mut a = decode_face_attr(m.attr(f))?;
            a.surface_effect = Some(effect);
            if dim && a.self_illumination.is_some_and(|s| s > DIM_OWN_GLOW as f32) {
                a.self_illumination = Some(DIM_OWN_GLOW as f32);
            }
            let laid = with_effect_uvs((m, f), layout)?;
            let mut trailers = vec![];
            for (c, from) in m.corners(f).zip(laid.mesh.corners(laid.face)) {
                let mut t = laid.mesh.trailer(from).to_vec();
                if let Some(next) = with_effect_intensity(&t, intensity) {
                    t = next;
                }
                if dim {
                    let glow = glow_of(&t);
                    if glow.iter().any(|x| *x > DIM_OWN_GLOW) {
                        t = with_glow(&t, &glow.map(|x| js_min(x, DIM_OWN_GLOW))).unwrap_or(t);
                    }
                }
                if t != m.trailer(c) {
                    trailers.push((c, t));
                }
            }
            // Laying the effect's frame makes every face anew, one that had it so already too.
            Ok(FaceEdit { attr: with_attr(m.attr(f), a), trailers, anew: true })
        })
    }
}

// ------------------------------------------------------------------ finding faces

/// What faces_where looks for; every criterion given must hold.
#[derive(Clone, Default)]
pub struct FacesWhere {
    /// A texture of the list (surface_of) by id: the faces on its slot, and on a shared sheet those inside its rectangle.
    pub texture: Option<Text>,
    /// A palette slot, as the game shows it.
    pub slot: Option<f64>,
    /// A paint color, 0 to 255 each (the face's own, at any alpha above 0).
    pub paint: Option<Rgb>,
    /// A surface effect number; 0 for faces with none.
    pub effect: Option<f64>,
    /// A named look (looks()): the faces whose fields are what it sets.
    pub look: Option<LookName>,
}

const WHERE_KEYS: [&str; 5] = ["texture", "slot", "paint", "effect", "look"];

impl FromValue for FacesWhere {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: String| SohError::new(format!("{WHERE}: {m}"));
        let none = || refuse("say what to look for: texture, slot, paint, effect or look".to_string());
        let Value::Obj(m) = v else { return Err(none()) };
        if let Some(k) = m.iter().map(|e| e.0).find(|k| !WHERE_KEYS.iter().any(|x| **k == **x)) {
            return Err(refuse(format!("\"{k}\" is not something to look for; give texture, slot, paint, effect or look")));
        }
        if WHERE_KEYS.iter().all(|k| field(m, k).is_none()) {
            return Err(none());
        }
        let whole = |k: &str, why: &str| match field(m, k) {
            None => Ok(None),
            Some(Value::Num(x)) if x.fract() == 0.0 => Ok(Some(*x)),
            Some(_) => Err(refuse(why.to_string())),
        };
        let texture = field(m, "texture").map(|v| Text::from_value(v, WHERE)).transpose()?;
        let slot = whole("slot", "a slot is a whole number")?;
        let paint = field(m, "paint").map(|v| read_rgb(v, WHERE)).transpose()?;
        let effect = whole("effect", "an effect is a whole number")?;
        let look = match field(m, "look") {
            None => None,
            Some(v) => Some(if let Value::Str(s) = v { LookName::from_name(s) } else { None }.ok_or_else(|| {
                let names: Vec<String> = looks().keys().map(|k| format!("'{}'", k.name())).collect();
                refuse(format!("the looks are {}", names.join(", ")))
            })?),
        };
        Ok(FacesWhere { texture, slot, paint, effect, look })
    }
}

/// Whether a face's fields are what a look sets.
fn has_look(m: &Mesh, f: u32, a: &FaceAttr, look: &Look) -> bool {
    look.opacity.is_none_or(|o| a.opacity.unwrap_or(1.0) == o as f32)
        && look.self_illumination.is_none_or(|s| a.self_illumination.unwrap_or(0.0) == s as f32)
        && look.surface_effect.is_none_or(|e| a.surface_effect.unwrap_or(0) == e)
        && look.paint_alpha.is_none_or(|p| f64::from(a.paint.as_ref().map_or(0, |c| c.a)) == js_round(p * 65535.0))
        && (look.surface_uv != Some(LookSurfaceUV::Zero) || m.corners(f).all(|c| m.uv.at(c) == [0.0, 0.0]))
}

/// facesWhere(d, c, by): the faces of every part and state that match `by` (each criterion given must hold), as a selection
/// the finish and UV edits take: one entry a mesh, its faces by index, include 'all'. Refuses a texture id the list doesn't
/// have, and an empty `by`.
pub fn faces_where(d: &Arc<Design>, c: &Arc<Companion>, by: &FacesWhere) -> Result<Vec<UvSelection>, SohError> {
    let refuse = |m: String| SohError::new(format!("{WHERE}: {m}"));
    if by.texture.is_none() && by.slot.is_none() && by.paint.is_none() && by.effect.is_none() && by.look.is_none() {
        return Err(refuse("say what to look for: texture, slot, paint, effect or look".to_string()));
    }
    // The slot a texture lies on, with its rect and its sheet's size when it is a piece; Some(None) for one with no place.
    let mut on: Option<Option<(u16, Option<([f64; 4], [f64; 2])>)>> = None;
    if let Some(id) = &by.texture {
        let entry = surface_of(d, c)?;
        let Some(t) = entry.textures.iter().find(|x| x.id == *id) else {
            let ids: Vec<String> = entry.textures.iter().map(|x| x.id.to_string()).collect();
            return Err(refuse(format!("there is no texture {}; the list has {}", quoted(Some(&Value::Str(id.to_string()))), if ids.is_empty() { "none".to_string() } else { ids.join(", ") })));
        };
        on = Some(match &t.place {
            None => None,
            Some(p) => {
                let image = d.head.header.slots.get(usize::from(p.slot)).filter(|s| has_image(s)).and_then(|s| s.image.as_ref());
                let piece = match (p.rect, image) {
                    (Some(r), Some(i)) => Some((r.map(f64::from), png_size(&i.png.bytes)?)),
                    _ => None,
                };
                Some((p.slot, piece))
            }
        });
    }
    let look = by.look.and_then(|l| looks().get(&l));
    let fits = |x: &FaceAt| -> Result<bool, SohError> {
        let at = (&*x.f.mesh, x.f.face);
        if on.is_some() || by.slot.is_some() {
            let slot = slot_of_face(at)?;
            let placed = match &on {
                None => true,
                Some(None) => false,
                Some(Some((s, piece))) => *s == u16::from(slot) && piece.as_ref().is_none_or(|(r, [w, h])| in_rect(x, r, *w, *h)),
            };
            if !placed || by.slot.is_some_and(|s| s != f64::from(slot)) {
                return Ok(false);
            }
        }
        if by.paint.is_none() && by.effect.is_none() && look.is_none() {
            return Ok(true);
        }
        let a = decode_face_attr(at.0.attr(at.1))?;
        // QColor's 8-bit channel: the 16-bit value / 257, rounded, as red() gives it. Plain is nobody's color.
        let painted = |rgb: &Rgb| !is_plain(&a) && a.paint.as_ref().is_some_and(|p| p.a > 0 && [p.r, p.g, p.b].map(|v| js_round(f64::from(v) / 257.0)) == *rgb);
        Ok(by.paint.as_ref().is_none_or(painted) && by.effect.is_none_or(|e| f64::from(a.surface_effect.unwrap_or(0)) == e) && look.is_none_or(|l| has_look(at.0, at.1, &a, l)))
    };
    let mut found: Vec<FaceAt> = vec![];
    for x in faces_by_slot(d, WHERE)?.into_iter().flatten() {
        if fits(&x)? {
            found.push(x);
        }
    }
    let mut meshes: Vec<(PartId, Option<StateId>, Vec<u32>)> = by_mesh(&found).iter().map(|l| (l[0].part, l[0].state, l.iter().map(|x| x.face).collect())).collect();
    meshes.sort_by_key(|m| (m.0 .0, m.1.map(|s| s.0)));
    Ok(meshes
        .into_iter()
        .map(|(part, state, mut faces)| {
            faces.sort_unstable();
            UvSelection { part, faces: FacesOrAll::These(faces), state: state.map(StateOrAll::One), include: Some(UvSelectionInclude::All), fault: None }
        })
        .collect())
}
