// SPDX-License-Identifier: MIT
//! The layer's types as the plain values the TypeScript core has them as: what `format.view` gives, and what the harness
//! compares. Nothing in the core works on these.

use crate::api::plain_out::for_callers;
use crate::format::binary::{QColor, QStr, Writer};
use crate::format::design::{Design, DesignHead};
use crate::format::errors::SohError;
use crate::format::geometry::FaceAttr;
use crate::format::header::{head_rest, Header, Slot, Stored};
use crate::format::parts::{write_state_body, Part, PartBody, PartHeader};
use crate::format::props::{Bay, DesignProps};
use crate::js::json::{string_value, Map};
use crate::mesh::{Mesh, Uvs};
use crate::wire::Value;

/// An object of these properties, in this order.
pub fn object(fields: impl IntoIterator<Item = (&'static str, Value)>) -> Value {
    let mut m = Map::new();
    for (k, v) in fields {
        m.insert(k.to_owned(), v);
    }
    Value::Obj(m)
}

pub fn num(x: impl Into<f64>) -> Value {
    Value::Num(x.into())
}

/// A value, or null.
pub fn or_null<T>(x: Option<T>, f: impl FnOnce(T) -> Value) -> Value {
    x.map_or(Value::Null, f)
}

/// A value, or undefined: a property that is left out.
pub fn or_undef<T>(x: Option<T>, f: impl FnOnce(T) -> Value) -> Value {
    x.map_or(Value::Undef, f)
}

pub fn bytes(b: &[u8]) -> Value {
    Value::Bytes(b.into())
}

pub fn nums(xs: &[f64]) -> Value {
    Value::List(xs.iter().map(|&x| Value::Num(x)).collect())
}

pub fn text(s: impl Into<String>) -> Value {
    Value::Str(s.into())
}

pub fn qstr(s: &Option<QStr>) -> Value {
    or_null(s.as_deref(), string_value)
}

pub fn qcolor(c: &QColor) -> Value {
    object([("spec", num(c.spec)), ("a", num(c.a)), ("r", num(c.r)), ("g", num(c.g)), ("b", num(c.b)), ("pad", num(c.pad))])
}

fn image(i: &Option<Stored>) -> Value {
    or_null(i.as_ref(), |i| bytes(&i.png.bytes))
}

pub fn slot(s: &Slot) -> Value {
    object([("texLibId", num(s.tex_lib_id)), ("image", image(&s.image)), ("imageName", qstr(&s.name))])
}

fn palette(h: &Header) -> Value {
    Value::List(h.slots.iter().map(slot).collect())
}

/// format/header.ts DesignHeader.
pub fn header(h: &Header) -> Value {
    object([
        ("verState", num(h.ver_state)),
        ("extra64", or_null(h.extra64, Value::Big)),
        ("palette", palette(h)),
        ("thumbnail", image(&h.thumb)),
        ("description", qstr(&h.description)),
        ("positions", bytes(&h.positions)),
    ])
}

/// A mesh as geometry.ts's Face[]. A caller of the main module is told by `group` which of them are one face, by the lowest of
/// them; the harness isn't, as the TypeScript core has no such thing.
pub fn faces(m: &Mesh) -> Value {
    let (pos, nrm) = (m.shape.pos.view(), m.nrm.view());
    let corner = |c: u32| {
        let uv = match &m.uv {
            Uvs::F32(v) => v.view().at(c).map(f64::from),
            Uvs::F64(v) => *v.view().at(c),
        };
        object([("pos", nums(pos.at(c))), ("uv", nums(&uv)), ("normal", nums(nrm.at(c))), ("extra", bytes(m.trailer(c)))])
    };
    let sizes = m.groups.as_ref().filter(|_| for_callers()).map(|g| g.sizes());
    let face = |f: u32| {
        let tris = m.tris(f).map(|t| Value::List((t * 3..t * 3 + 3).map(corner).collect())).collect();
        let edges = m.face_edges(f).iter().map(|e| bytes(e)).collect();
        let g = m.group_of(f);
        let group = sizes.as_ref().filter(|s| s[g as usize] > 1).map(|_| ("group", num(g)));
        object([("type", num(m.kind(f))), ("attr", bytes(m.attr(f))), ("tris", Value::List(tris)), ("edges", Value::List(edges))].into_iter().chain(group))
    };
    Value::List((0..m.faces()).map(face).collect())
}

pub fn part_header(h: &PartHeader) -> Value {
    object([
        ("bits", num(h.bits)),
        ("version", num(h.version)),
        ("longBits", Value::Bool(h.long_bits)),
        ("archId", num(h.arch_id)),
        ("steamId", Value::Big(h.steam_id)),
        ("archName", qstr(&h.arch_name)),
        ("group", qstr(&h.group)),
    ])
}

pub fn part(p: &Part) -> Result<Value, SohError> {
    let (shown, suffix, body) = match &p.body {
        PartBody::List { mesh, suffix } | PartBody::Quad { mesh, suffix } => (faces(mesh), bytes(suffix), Value::Null),
        PartBody::Path(b) => (Value::List(vec![]), bytes(&[]), bytes(b)),
        PartBody::State(s) => {
            let mut w = Writer::new();
            write_state_body(&mut w, s)?;
            (Value::List(vec![]), bytes(&[]), bytes(&w.buf))
        }
    };
    Ok(object([
        ("id", num(p.id.0)),
        ("type", num(p.ty)),
        ("header", part_header(&p.header)),
        ("readVersion", or_undef(p.read_version, num)),
        ("kind", text(p.kind().name())),
        ("faces", shown),
        ("suffix", suffix),
        ("body", body),
        ("storedType", or_undef(p.stored_ty, num)),
    ]))
}

/// A design with these of its parts.
pub fn design<'a>(h: &DesignHead, parts: impl Iterator<Item = &'a std::sync::Arc<Part>>) -> Result<Value, SohError> {
    Ok(object([
        ("designType", num(h.design_type as u8)),
        ("id", num(h.id)),
        ("name", qstr(&h.name)),
        ("archId", num(h.arch_id)),
        ("archName", qstr(&h.arch_name)),
        ("verState", num(h.header.ver_state)),
        ("headRest", bytes(&head_rest(&h.header))),
        ("palette", palette(&h.header)),
        ("typeVersion", num(h.type_version)),
        ("pre", bytes(&h.pre)),
        ("parts", Value::List(parts.map(|p| part(p)).collect::<Result<_, _>>()?)),
        ("tail", bytes(&h.tail)),
    ]))
}

pub fn whole_design(d: &Design) -> Result<Value, SohError> {
    design(&d.head, d.parts.iter())
}

/// geometry.ts FaceAttr: an attribute the block doesn't store is left out.
pub fn face_attr(a: &FaceAttr) -> Value {
    object([
        ("colorTheme", or_undef(a.color_theme, num)),
        ("texIndex", or_undef(a.tex_index, num)),
        ("opacity", or_undef(a.opacity, num)),
        ("paint", or_undef(a.paint.as_ref(), qcolor)),
        ("reflectivity", or_undef(a.reflectivity, num)),
        ("selfIllumination", or_undef(a.self_illumination, num)),
        ("shine", or_undef(a.shine, num)),
        ("surfaceEffect", or_undef(a.surface_effect, num)),
    ])
}

fn bays(b: &[Bay]) -> Value {
    Value::List(b.iter().map(|b| object([("partId", num(b.part_id)), ("m3", num(b.m3))])).collect())
}

/// props.ts DesignProps.
pub fn props(p: &DesignProps) -> Value {
    match p {
        DesignProps::Spacecraft(a, t) => object([
            ("kind", text("spacecraft")),
            ("version", num(a.version)),
            ("checklist", or_null(a.checklist.as_deref(), bytes)),
            ("hullVolume", num(a.hull_volume)),
            ("landingOrient", or_null(a.landing_orient, num)),
            (
                "modules",
                object([
                    ("cnc", num(a.modules.cnc)),
                    ("hull", num(a.modules.hull)),
                    ("lifeSupport", num(a.modules.life_support)),
                    ("maneuverDrive", num(a.modules.maneuver_drive)),
                    ("powerPlant", num(a.modules.power_plant)),
                    ("capacitor", or_null(a.modules.capacitor, num)),
                ]),
            ),
            ("stationOrient", or_null(t.station_orient, num)),
            ("streamline", num(t.streamline)),
            ("structure", num(t.structure)),
            ("minQuality", num(t.min_quality)),
            ("armor", or_null(t.armor, num)),
            ("bays", bays(&t.bays)),
            ("capacitor", num(t.capacitor)),
            ("cryoBerths", num(t.cryo_berths)),
            ("ftl", bays(&t.ftl)),
            ("fuel", num(t.fuel)),
            ("hold", num(t.hold)),
            ("lifeSupport", num(t.life_support)),
            ("maneuverDrive", num(t.maneuver_drive)),
            ("powerPlant", num(t.power_plant)),
            ("sensors", num(t.sensors)),
            ("shields", num(t.shields)),
            ("skeleton", or_null(t.skeleton, num)),
        ]),
        DesignProps::Building(a, t) => object([
            ("kind", text("building")),
            ("version", num(a.version)),
            ("checklist", or_null(a.checklist.as_deref(), bytes)),
            ("hullVolume", num(a.hull_volume)),
            (
                "modules",
                object([
                    ("hull", num(a.modules.hull)),
                    ("lifeSupport", num(a.modules.life_support)),
                    ("powerPlant", num(a.modules.power_plant)),
                    ("capacitor", num(a.modules.capacitor)),
                ]),
            ),
            ("structure", num(t.structure)),
            ("industryId", or_null(t.industry_id, num)),
            ("industries", or_null(t.industries.as_ref(), |i| Value::List(i.iter().map(|&x| num(x)).collect()))),
            ("arena", num(t.arena)),
            ("armor", num(t.armor)),
            ("auditorium", num(t.auditorium)),
            ("bays", bays(&t.bays)),
            ("capacitor", num(t.capacitor)),
            ("fuel", or_null(t.fuel, num)),
            ("hold", num(t.hold)),
            ("homesL", num(t.homes_l)),
            ("homesM", num(t.homes_m)),
            ("homesS", num(t.homes_s)),
            ("lifeSupport", num(t.life_support)),
            ("lounge", num(t.lounge)),
            ("offices", num(t.offices)),
            ("powerPlant", num(t.power_plant)),
            ("sensors", num(t.sensors)),
            ("shields", num(t.shields)),
            ("shops", num(t.shops)),
            ("skeleton", or_null(t.skeleton, num)),
            ("store", num(t.store)),
        ]),
    }
}
