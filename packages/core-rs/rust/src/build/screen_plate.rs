// SPDX-License-Identifier: MIT
//! A thin plate with a drawn screen on its front (build/screen-plate.ts), cut to the screen's outline.

// The comparisons are the original's, NaN and all.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::build::cdt::triangulate;
use crate::build::new_part::{new_part, quad_axes, NewPartOptions, PartGeometry};
use crate::build::shapes::MIN_EDGE_FT;
use crate::checks::diagnostics_shape::is_sliver;
use crate::format::binary::QColor;
use crate::format::geometry::{encode_face_attr, FaceAttr};
use crate::format::part_types::MESH;
use crate::given::TypeOrName;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{fround, js_max, parse_js_number, to_fixed, to_js_string};
use crate::mesh::MeshBuilder;
use crate::model::args::FromValue;
use crate::model::commands::add_part;
use crate::wire::Value;
use crate::format::errors::SohError;
use crate::mesh::Mesh;
use crate::model::edit::{Cx, Made, Op, State};
use crate::planned::Makers;
use crate::vec3::{add, cross, dot, length, scale, sub, unit_recip, Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("addScreenPlate", |a, _| Ok(Arc::new(AddScreenPlate { screen: a.typed(0, WHAT)?, opts: a.typed(1, WHAT)? })));
}

/// What a plate needs of a drawn screen: renderScreen's result has all of it.
#[derive(Clone)]
pub struct PlateScreen {
    /// The image's [width, height] in pixels.
    pub size: Vec2,
    pub outline: PlateScreenOutline,
    /// A point of plain background, for the rim and back; null when the image has none.
    pub flat: Option<Option<Vec2>>,
}

#[derive(Clone)]
pub struct PlateScreenOutline {
    pub polygon: Vec<Vec2>,
}

#[derive(Clone)]
pub struct ScreenPlateOptions {
    /// The middle of the plate's back: the point on the wall or desk it is fixed to.
    pub at: Vec3,
    /// The way the screen faces.
    pub facing: Vec3,
    /// The way its top points: at right angles to `facing`.
    pub up: Option<Vec3>,
    /// Its width; its height follows from the image's shape.
    pub width_ft: f64,
    /// Its height, when the image is meant to be stretched a little: within a twentieth of the one its shape gives.
    pub height_ft: Option<f64>,
    pub thickness_ft: Option<f64>,
    /// The palette slot holding the image.
    pub slot: u8,
    /// The front's self-illumination, 0 to 1 (default 1, as the game's own screens are drawn).
    pub glow: Option<f64>,
}

#[derive(Clone)]
pub struct AddScreenPlateOpts {
    /// The middle of the plate's back: the point on the wall or desk it is fixed to.
    pub at: Vec3,
    /// The way the screen faces.
    pub facing: Vec3,
    /// The way its top points: at right angles to `facing`.
    pub up: Option<Vec3>,
    /// Its width; its height follows from the image's shape.
    pub width_ft: f64,
    /// Its height, when the image is meant to be stretched a little: within a twentieth of the one its shape gives.
    pub height_ft: Option<f64>,
    pub thickness_ft: Option<f64>,
    /// The palette slot holding the image.
    pub slot: f64,
    /// The front's self-illumination, 0 to 1 (default 1, as the game's own screens are drawn).
    pub glow: Option<f64>,
    pub group: Option<String>,
}

/// Adds a screenPlate to the open design as a Mesh part under the lowest free id, in the group named, as one undoable step.
#[derive(Clone)]
pub struct AddScreenPlate {
    pub screen: PlateScreen,
    pub opts: AddScreenPlateOpts,
}

impl Op for AddScreenPlate {
    fn label(&self) -> String {
        "Add screen plate".into()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let o = &self.opts;
        // A slot that is no whole number is refused as one out of range is.
        let slot = if o.slot.fract() == 0.0 && (0.0..=14.0).contains(&o.slot) { o.slot as u8 } else { u8::MAX };
        let opts = ScreenPlateOptions { at: o.at, facing: o.facing, up: o.up, width_ft: o.width_ft, height_ft: o.height_ft, thickness_ft: o.thickness_ft, slot, glow: o.glow };
        let faces = screen_plate(&self.screen, &opts)?;
        let part = new_part(d, &TypeOrName::Type(f64::from(MESH)), &PartGeometry::Faces { faces }, None, &NewPartOptions { group: o.group.clone(), operator: None })?;
        let (design, change) = add_part(d, &part)?;
        Ok(Made::new(design, change))
    }
}

/// The plate's faces: its front (one face), its back and its rim.
pub fn screen_plate(screen: &PlateScreen, opts: &ScreenPlateOptions) -> Result<Arc<Mesh>, SohError> {
    let poly = &screen.outline.polygon;
    let n = poly.len();
    let bulges = |i: usize| {
        let (a, b, c) = (&poly[i], &poly[(i + 1) % n], &poly[(i + 2) % n]);
        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]) > 0.0
    };
    if !((3..=256).contains(&n) && poly.iter().all(is_uv) && (0..n).all(bulges)) {
        return no("the screen needs an outline whose polygon is an anticlockwise list of [u, v] corners from 0 to 1, bulging outward: pass renderScreen's result".into());
    }
    if !screen.size.iter().all(|x| x.is_finite() && *x > 0.0) {
        return no("the screen's size is its image's [width, height] in pixels".into());
    }
    let given_flat = screen.flat.flatten();
    if given_flat.is_some_and(|f| !is_uv(&f)) {
        return no("the screen's flat is a [u, v] from 0 to 1, or null".into());
    }
    let point = |v: &Vec3, name: &str| if v.iter().all(|x| x.is_finite()) { Ok(*v) } else { no(format!("{name} must be a point [x, y, z] of 3 finite numbers")) };
    let (at, facing) = (point(&opts.at, "at")?, point(&opts.facing, "facing")?);
    let up = opts.up.map(|u| point(&u, "up")).transpose()?;
    let axes = quad_axes(true, &facing, up.as_ref(), WHAT)?;
    let out = cross(&axes.right, &axes.up);
    let positive = |v: f64, name: &str| if v.is_finite() && v > 0.0 { Ok(v) } else { no(format!("{name} must be a number of feet greater than 0")) };
    let w = positive(opts.width_ft, "widthFt")?;
    let natural = (w * screen.size[1]) / screen.size[0];
    let h = opts.height_ft.map_or(Ok(natural), |h| positive(h, "heightFt"))?;
    if (h / natural - 1.0).abs() > STRETCH {
        let [h, w, x, y] = [h, w, screen.size[0], screen.size[1]].map(to_js_string);
        let high = to_js_string(parse_js_number(&to_fixed(natural, 4)));
        return no(format!("heightFt {h} would stretch the screen; at {w} ft wide its {x}x{y} image is {high} ft high. Draw the screen in the plate's shape, or leave heightFt out"));
    }
    let t = positive(opts.thickness_ft.unwrap_or(DEFAULT_THICKNESS_FT), "thicknessFt")?;
    let least = to_js_string(MIN_EDGE_FT);
    if t < MIN_EDGE_FT {
        return no(format!("thicknessFt must be at least {least}"));
    }
    if opts.slot > 14 {
        return no("slot is a palette slot, a whole number from 0 to 14".into());
    }
    let glow = opts.glow.unwrap_or(1.0);
    if !(0.0..=1.0).contains(&glow) {
        return no("glow is a number from 0 to 1".into());
    }
    let place = |uv: &Vec2, d: f64| add(&at, &add(&add(&scale(&axes.right, (uv[0] - 0.5) * w), &scale(&axes.up, (uv[1] - 0.5) * h)), &scale(&out, d)));
    let front: Vec<Vec3> = poly.iter().map(|p| place(p, t)).collect();
    let back: Vec<Vec3> = poly.iter().map(|p| place(p, 0.0)).collect();
    if (0..n).any(|i| length(&sub(&front[(i + 1) % n], &front[i])) < MIN_EDGE_FT) {
        return no(format!("at {} ft wide its outline would have an edge shorter than {least} ft, too small for the game to keep", to_js_string(w)));
    }
    let across: Vec<Vec2> = poly.iter().map(|p| [(p[0] - 0.5) * w, (p[1] - 0.5) * h]).collect();
    let (cut, inside) = if n == 4 { (vec![[0, 1, 2], [2, 3, 0]], vec![]) } else { cap_triangles(&across)? };
    if n == 3 && cut.len() != 1 {
        return no("its outline is too thin a triangle for one face".into());
    }
    let inside: Vec<Vec2> = inside.iter().map(|p| [p[0] / w + 0.5, p[1] / h + 0.5]).collect();
    let mean = |k: usize| poly.iter().fold(0.0, |s, p| s + p[k]) / n as f64;
    let flat = given_flat.unwrap_or_else(|| [mean(0), mean(1)]);
    let plain = FaceAttr { color_theme: None, tex_index: Some(opts.slot), opacity: None, paint: None, reflectivity: None, self_illumination: None, shine: None, surface_effect: None };
    let lit = encode_face_attr(&FaceAttr { self_illumination: Some(glow as f32), ..plain });
    let black = QColor { spec: 1, a: 0xffff, r: 0, g: 0, b: 0, pad: 0 };
    let dark = encode_face_attr(&FaceAttr { paint: given_flat.is_none().then_some(black), ..plain });
    let mut b = MeshBuilder::new(2 * cut.len() + 2 * n, n + 2);
    let mut doubles = false;
    let mut tri = |b: &mut MeshBuilder, c: [(Vec3, Vec2); 3], normal: &Vec3| {
        doubles |= !(dot(&cross(&sub(&c[1].0, &c[0].0), &sub(&c[2].0, &c[0].0)), normal) < 0.0);
        c.iter().for_each(|(pos, uv)| b.corner(*pos, *normal, uv.map(fround), &[0]));
    };
    // The front, then the back: each clockwise seen from its own side, from the first corner on.
    for (pos, d, normal, attr, is_back) in [(&front, t, out, &lit, false), (&back, 0.0, scale(&out, -1.0), &dark, true)] {
        let order: Vec<usize> = (0..n).map(|i| if is_back { i } else { (n - i) % n }).collect();
        let at = |i: usize| -> (Vec3, Vec2) {
            let uv = if i < n { poly[i] } else { inside[i - n] };
            (if i < n { pos[i] } else { place(&uv, d) }, if is_back { flat } else { uv })
        };
        for x in &cut {
            let [p, q, r] = x.map(|i| i as usize);
            let c = if n == 4 { [at(order[p]), at(order[q]), at(order[r])] } else if is_back { [at(p), at(q), at(r)] } else { [at(p), at(r), at(q)] };
            tri(&mut b, c, &normal);
        }
        let edges: Vec<[u8; 48]> = if n <= 4 { vec![] } else { (0..n).map(|i| edge_bytes(&pos[order[i]], &pos[order[(i + 1) % n]])).collect() };
        b.face(if n == 3 { 1 } else if n == 4 { 2 } else { 3 }, attr, &edges, None);
    }
    for i in 0..n {
        let j = (i + 1) % n;
        let normal = unit_recip(&cross(&sub(&front[j], &front[i]), &out));
        let [f0, f1, b0, b1] = [front[i], front[j], back[i], back[j]].map(|p| (p, flat));
        tri(&mut b, [b0, f0, f1], &normal);
        tri(&mut b, [f1, b1, b0], &normal);
        b.face(2, &dark, &[], None);
    }
    if doubles {
        return no("its outline doubles back on itself".into());
    }
    Ok(b.finish(None))
}

impl FromValue for PlateScreen {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let Value::Obj(o) = v else { return Ok(PlateScreen { size: [f64::NAN; 2], outline: PlateScreenOutline { polygon: vec![] }, flat: None }) };
        let polygon = match o.get("outline") {
            Some(Value::Obj(x)) => match x.get("polygon") {
                Some(Value::List(l)) => l.iter().map(numbers).collect(),
                _ => vec![],
            },
            _ => vec![],
        };
        let flat = match o.get("flat") {
            None | Some(Value::Undef) => None,
            Some(Value::Null) => Some(None),
            Some(v) => Some(Some(numbers(v))),
        };
        Ok(PlateScreen { size: o.get("size").map_or([f64::NAN; 2], numbers), outline: PlateScreenOutline { polygon }, flat })
    }
}

impl FromValue for AddScreenPlateOpts {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        const KEYS: [&str; 8] = ["at", "facing", "up", "widthFt", "heightFt", "thicknessFt", "slot", "glow"];
        let Value::Obj(o) = v else { return Err(SohError::new(format!("{place}: opts is an object with at, facing, widthFt and slot"))) };
        let extra: Vec<String> = o.iter().filter(|(k, _)| *k != "group" && !KEYS.iter().any(|n| k == n)).map(|(k, _)| format!("'{k}'")).collect();
        if !extra.is_empty() {
            return Err(SohError::new(format!("{place}: it has no option {}; it takes {}", extra.join(", "), KEYS.join(", "))));
        }
        let given = |k: &str| o.get(k).filter(|v| **v != Value::Undef);
        // What isn't a number goes in as NaN, which the plate refuses in its own words.
        let number = |k: &str| given(k).map(|v| if let Value::Num(x) = v { *x } else { f64::NAN });
        let not_null = |k: &str| number(k).filter(|_| given(k) != Some(&Value::Null));
        Ok(AddScreenPlateOpts {
            at: given("at").map_or([f64::NAN; 3], numbers),
            facing: given("facing").map_or([f64::NAN; 3], numbers),
            up: given("up").map(numbers),
            width_ft: number("widthFt").unwrap_or(f64::NAN),
            height_ft: number("heightFt"),
            thickness_ft: not_null("thicknessFt"),
            slot: number("slot").unwrap_or(f64::NAN),
            glow: not_null("glow"),
            group: given("group").map(|v| String::from_value(v, &format!("{place}: group"))).transpose()?,
        })
    }
}

const WHAT: &str = "screenPlate";
const DEFAULT_THICKNESS_FT: f64 = 0.04;
/// How much a height may stretch the image.
const STRETCH: f64 = 0.05;

fn no<T>(text: String) -> Result<T, SohError> {
    Err(SohError::new(format!("{WHAT}: {text}")))
}

fn is_uv(p: &Vec2) -> bool {
    p.iter().all(|x| (0.0..=1.0).contains(x))
}

fn numbers<const N: usize>(v: &Value) -> [f64; N] {
    match v {
        Value::List(l) if l.len() == N => std::array::from_fn(|i| if let Value::Num(x) = l[i] { x } else { f64::NAN }),
        _ => [f64::NAN; N],
    }
}

/// An edge of a polygon face as the file has it.
fn edge_bytes(a: &Vec3, b: &Vec3) -> [u8; 48] {
    let mut out = [0; 48];
    for (k, x) in a.iter().chain(b).enumerate() {
        out[8 * k..8 * k + 8].copy_from_slice(&x.to_be_bytes());
    }
    out
}

/// A sliver by the sliver-faces note, with a millionth to spare for the rounding of the corners.
fn thin(a: &Vec2, b: &Vec2, c: &Vec2) -> bool {
    let far = |p: &Vec2, q: &Vec2| hypot2(q[0] - p[0], q[1] - p[1]);
    let longest = js_max(js_max(far(a, b), far(a, c)), far(b, c));
    let h = ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / longest;
    is_sliver(h * (1.0 - 1e-6), longest * (1.0 + 1e-6))
}

/// The outline cut into triangles, with points added at the middles of the circles round thin ones where those fit; and those points.
fn cap_triangles(ring: &[Vec2]) -> Result<(Vec<[u32; 3]>, Vec<Vec2>), SohError> {
    let n = ring.len();
    let segs: Vec<[u32; 2]> = (0..n as u32).map(|i| [i, (i + 1) % n as u32]).collect();
    let clear = |c: &Vec2| {
        (0..n).all(|i| {
            let (a, b) = (&ring[i], &ring[(i + 1) % n]);
            (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]) > 0.0 && (c[0] - a[0]) * (c[0] - b[0]) + (c[1] - a[1]) * (c[1] - b[1]) > 0.0
        })
    };
    let mut pts = ring.to_vec();
    loop {
        let tris = triangulate(&pts, &segs, WHAT)?.tris;
        let circle = |t: &[u32; 3]| -> Vec2 {
            let [a, b, c] = t.map(|i| pts[i as usize]);
            let (bx, by, cx, cy) = (b[0] - a[0], b[1] - a[1], c[0] - a[0], c[1] - a[1]);
            let d = 2.0 * (bx * cy - by * cx);
            let (b2, c2) = (bx * bx + by * by, cx * cx + cy * cy);
            [a[0] + (cy * b2 - by * c2) / d, a[1] + (bx * c2 - cx * b2) / d]
        };
        let is_thin = |t: &&[u32; 3]| thin(&pts[t[0] as usize], &pts[t[1] as usize], &pts[t[2] as usize]);
        let middle = if pts.len() >= 2 * n { None } else { tris.iter().filter(is_thin).map(circle).find(clear) };
        match middle {
            None => return Ok((tris, pts.split_off(n))),
            Some(m) => pts.push(m),
        }
    }
}
