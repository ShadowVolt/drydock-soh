// SPDX-License-Identifier: MIT
//! The format layer's bindings (see harness.rs). Its types from the plain values are the api's (api/plain_in.rs).

use super::Bindings;
use super::vec3;
use crate::format::container::{self, FileVersion};
use crate::format::design::{self, Design, DesignType, Encoded};
use crate::format::design_fields::{self, Chosen};
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr, FaceListMode};
use crate::format::header;
use crate::format::old_plan::{flat_hull_volume, parse_old_ship, OldRoom};
use crate::format::part_types::PART_TYPES;
use crate::format::parts::{self, Family, PartBody, PartId};
use crate::format::props::{self, Bay, BdModules, BdPre, BdTail, DesignProps, ScModules, ScPre, ScTail};
use crate::format::view::{self, bytes, num, object, or_null, text};
use crate::format::{build, clamp, face_list_v2, new_design, payload_v2, qt_name};
use crate::js::json::{string_value, Map};
use crate::mesh::Mesh;
use crate::ops::Ops;
use crate::wire::Value;

pub(super) use crate::api::plain_in::*;

fn face_attr(v: &Value) -> Res<FaceAttr> {
    let m = map(v)?;
    let float32 = |k: &str| opt(field(m, k), |v| float(v).map(|x| x as f32));
    let byte = |k: &str| opt(field(m, k), int::<u8>);
    Ok(FaceAttr {
        color_theme: byte("colorTheme")?,
        tex_index: byte("texIndex")?,
        opacity: float32("opacity")?,
        paint: opt(field(m, "paint"), qcolor)?,
        reflectivity: float32("reflectivity")?,
        self_illumination: float32("selfIllumination")?,
        shine: float32("shine")?,
        surface_effect: byte("surfaceEffect")?,
    })
}

pub(super) fn props_of(v: &Value) -> Res<DesignProps> {
    let m = map(v)?;
    let f = |k: &str| field(m, k);
    let word32 = |k: &str| int::<u32>(f(k));
    let modules = map(f("modules"))?;
    let module = |k: &str| int::<u16>(field(modules, k));
    let bays = |k: &str| {
        each(f(k), |b| {
            let b = map(b)?;
            Ok(Bay { part_id: int(field(b, "partId"))?, m3: int(field(b, "m3"))? })
        })
    };
    let (version, checklist, hull_volume) = (int(f("version"))?, opt(f("checklist"), kept)?, word32("hullVolume")?);
    if word(f("kind"))? == "spacecraft" {
        let modules = ScModules {
            cnc: module("cnc")?,
            hull: module("hull")?,
            life_support: module("lifeSupport")?,
            maneuver_drive: module("maneuverDrive")?,
            power_plant: module("powerPlant")?,
            capacitor: opt(field(modules, "capacitor"), int)?,
        };
        return Ok(DesignProps::Spacecraft(
            ScPre { version, checklist, hull_volume, landing_orient: opt(f("landingOrient"), int)?, modules },
            ScTail {
                station_orient: opt(f("stationOrient"), int)?,
                streamline: int(f("streamline"))?,
                structure: int(f("structure"))?,
                min_quality: int(f("minQuality"))?,
                armor: opt(f("armor"), int)?,
                bays: bays("bays")?,
                capacitor: word32("capacitor")?,
                cryo_berths: word32("cryoBerths")?,
                ftl: bays("ftl")?,
                fuel: word32("fuel")?,
                hold: word32("hold")?,
                life_support: word32("lifeSupport")?,
                maneuver_drive: word32("maneuverDrive")?,
                power_plant: word32("powerPlant")?,
                sensors: word32("sensors")?,
                shields: word32("shields")?,
                skeleton: opt(f("skeleton"), int)?,
            },
        ));
    }
    let modules = BdModules { hull: module("hull")?, life_support: module("lifeSupport")?, power_plant: module("powerPlant")?, capacitor: module("capacitor")? };
    Ok(DesignProps::Building(
        BdPre { version, checklist, hull_volume, modules },
        BdTail {
            structure: int(f("structure"))?,
            industry_id: opt(f("industryId"), int)?,
            industries: opt(f("industries"), |v| each(v, int))?,
            arena: word32("arena")?,
            armor: word32("armor")?,
            auditorium: word32("auditorium")?,
            bays: bays("bays")?,
            capacitor: word32("capacitor")?,
            fuel: opt(f("fuel"), int)?,
            hold: word32("hold")?,
            homes_l: word32("homesL")?,
            homes_m: word32("homesM")?,
            homes_s: word32("homesS")?,
            life_support: word32("lifeSupport")?,
            lounge: word32("lounge")?,
            offices: word32("offices")?,
            power_plant: word32("powerPlant")?,
            sensors: word32("sensors")?,
            shields: word32("shields")?,
            shops: word32("shops")?,
            skeleton: opt(f("skeleton"), int)?,
            store: word32("store")?,
        },
    ))
}

fn version_of(v: &Value) -> Res<FileVersion> {
    match int::<u8>(v)? {
        1 => Ok(FileVersion::Plain),
        2 => Ok(FileVersion::Compressed),
        _ => wrong("a file version"),
    }
}

fn old_room(v: &Value) -> Res<OldRoom> {
    let m = map(v)?;
    let point = |v: &Value| {
        let p = map(v)?;
        Ok([int(field(p, "x"))?, int(field(p, "y"))?])
    };
    Ok(OldRoom { deck: int(field(m, "deck"))?, kind: int(field(m, "type"))?, points: each(field(m, "points"), point)? })
}

// ------------------------------------------------------------------ to plain values, beside view.rs

fn string(s: &[u16]) -> Value {
    string_value(s)
}
fn choices(table: &[(&'static str, u8)]) -> Value {
    object(table.iter().map(|&(k, n)| (k, num(n))))
}
fn chosen(c: Chosen) -> Value {
    match c {
        Chosen::Name(s) => text(s),
        Chosen::Number(n) => num(n),
    }
}
fn places(xs: &[usize]) -> Value {
    Value::List(xs.iter().map(|&x| Value::Num(x as f64)).collect())
}
fn place(x: Option<usize>) -> Value {
    or_null(x, |x| Value::Num(x as f64))
}
fn types_of(f: Family) -> Value {
    Value::Set(parts::part_types_of(f).map(num).collect())
}
fn attr_of(a: &[Value], i: usize) -> Res<Option<u8>> {
    opt(at(a, i), int)
}
fn faces_of(m: &Mesh) -> impl Iterator<Item = (&Mesh, u32)> {
    (0..m.faces()).map(move |f| (m, f))
}

fn encoded(d: &Design) -> Res<Value> {
    let e = design::encode_design_with_parts(d)?;
    let parts = d.parts.iter().zip(&e.parts).map(|(p, at)| Ok((view::part(p)?, bytes(&e.payload[at.clone()])))).collect::<Res<_>>()?;
    Ok(object([("payload", bytes(&e.payload)), ("partBytes", Value::Map(parts)), ("partsAt", Value::Num(e.parts_at as f64))]))
}

/// `v2Payload(old, parts, partBytes, partsAt)`: each part's bytes give only their number, as in the oracle.
fn v2_payload(a: &[Value]) -> Res<Value> {
    let Value::Map(of) = at(a, 2) else { return wrong("a Map") };
    let parts_at = int::<u32>(at(a, 3))? as usize;
    let mut end = parts_at + 2;
    let parts = of
        .iter()
        .map(|(_, b)| {
            let start = end + 2;
            end = start + raw(b)?.len();
            Ok(start..end)
        })
        .collect::<Res<_>>()?;
    payload_v2::v2_payload(&Encoded { payload: raw(at(a, 0))?.to_vec(), parts, parts_at }, &part_list(at(a, 1))?).map(|b| bytes(&b))
}

fn station_layout(a: &[Value]) -> Res<Value> {
    Ok(or_null(parts::station_layout(int(at(a, 0))?, int(at(a, 1))?, raw(at(a, 2))?), |l| {
        object([
            ("kind", num(l.kind)),
            ("posture", place(l.posture)),
            ("operator", place(l.operator)),
            ("module", place(l.module)),
            ("facing", place(l.facing)),
            ("extras", place(Some(l.extras))),
            ("emit", place(l.emit)),
            ("patientPosture", place(l.patient_posture)),
            ("patient", place(l.patient)),
            ("patientFacing", place(l.patient_facing)),
            ("pads", places(&l.pads)),
            ("effect", place(l.effect)),
        ])
    }))
}

fn normal_agrees(a: &[Value]) -> Res<Value> {
    let corners = each(at(a, 0), |c| {
        let m = map(c)?;
        Ok((floats::<3>(field(m, "pos"))?, floats::<3>(field(m, "normal"))?))
    })?;
    let [a, b, c] = &corners[..] else { return wrong("three corners") };
    Ok(Value::Bool(build::tri_normal_agrees_with_stored([&a.0, &b.0, &c.0], [&a.1, &b.1, &c.1])))
}

fn paint_faces(a: &mut [Value]) -> Res<Value> {
    let mut p = part(at(a, 0))?;
    let paint = qcolor(at(a, 1))?;
    if let PartBody::List { mesh, .. } = &mut p.body {
        *mesh = build::paint_faces(mesh, paint)?;
    }
    a[0] = view::part(&p)?;
    Ok(Value::Undef)
}

fn new_design_of(a: &[Value]) -> Res<Value> {
    let kind = if word(at(a, 0))? == "spacecraft" { DesignType::Spacecraft } else { DesignType::Building };
    crate::api::plain_out::design_value(&new_design::new_design(kind, opt(at(a, 1), units)?.as_deref())?)
}

fn design_fields_of(a: &[Value]) -> Res<Value> {
    let f = design_fields::design_fields(&*design_of(at(a, 0))?)?;
    Ok(object([("name", string(&f.name)), ("description", string(&f.description)), ("structure", chosen(f.structure)), ("streamlining", chosen(f.streamlining)),
        ("landingOrientation", or_null(f.landing_orientation, chosen)), ("orbitOrientation", or_null(f.orbit_orientation, chosen))]))
}

fn part_names() -> Value {
    let mut m = Map::new();
    for t in 0..=u8::MAX {
        if let Some(c) = parts::class_of(t) {
            m.insert(t.to_string(), text(c.name));
        }
    }
    Value::Obj(m)
}

pub fn register(b: &mut Bindings) {
    a_ops!(b,
        "h:design-fields.SPACECRAFT_STRUCTURES" => |_| Ok(choices(&design_fields::SPACECRAFT_STRUCTURES)),
        "h:design-fields.STREAMLINING" => |_| Ok(choices(&design_fields::STREAMLINING)),
        "h:design-fields.LANDING_ORIENTATIONS" => |_| Ok(choices(&design_fields::LANDING_ORIENTATIONS)),
        "h:design-fields.ORBIT_ORIENTATIONS" => |_| Ok(choices(&design_fields::ORBIT_ORIENTATIONS)),
        "h:design-fields.designFields" => |a| design_fields_of(a),
        "h:new-design.newDesign" => |a| new_design_of(a),
        "h:part-types.PART_TYPES" => |_| Ok(choices(PART_TYPES)),
        "h:parts.BIT_HIDE" => |_| Ok(num(parts::BIT_HIDE)),
        "h:parts.BIT_LOCK" => |_| Ok(num(parts::BIT_LOCK)),
        "h:parts.partTypeName" => |a| Ok(text(parts::part_type_name(int(at(a, 0))?))),
        "h:parts.partFamily" => |a| Ok(or_null(parts::part_family(int(at(a, 0))?), |f| text(f.name()))),
    );
}

#[cfg(feature = "harness")]
pub fn register_harness(ops: &mut Ops) {
    h_ops!(ops,
        // build.ts
        "h:build.triNormalAgreesWithStored" => |a| normal_agrees(a),
        "h:build.boxFaces" => |a| Ok(view::faces(&build::box_faces(&vec3(a, 0)?, &vec3(a, 1)?))),
        "h:build.nextPartId" => |a| Ok(num(build::next_part_id(&design_of(at(a, 0))?.parts))),
        "h:build.makeMeshPart" => |a| view::part(&build::make_mesh_part(PartId(int(at(a, 0))?), mesh(at(a, 1))?, &part_header(at(a, 2))?)),
        "h:build.paintFaces" => paint_faces,
        // clamp.ts
        "h:clamp.clampsInV" => |a| Ok(Value::Bool(clamp::clamps_in_v(int(at(a, 0))?))),
        "h:clamp.clampNote" => |a| Ok(text(clamp::clamp_note(int(at(a, 0))?))),
        "h:clamp.clampedSlot" => |a| Ok(or_null(clamp::clamped_slot(&each(at(a, 0), slot)?, int::<u8>(at(a, 1))?.into()), num)),
        "h:clamp.clampNoteFor" => |a| Ok(text(clamp::clamp_note_for(int(at(a, 0))?, int::<u8>(at(a, 1))?.into(), faces_of(&*mesh(at(a, 2))?)))),
        "h:clamp.clampNotes" => |a| Ok(Value::List(clamp::clamp_notes(&each(at(a, 0), slot)?, faces_of(&*mesh(at(a, 1))?))?.into_iter().map(text).collect())),
        // container.ts
        "h:container.SOH_FILE_TYPE" => |_| Ok(num(container::SOH_FILE_TYPE)),
        "h:container.crypt" => |a| {
            let mut b = raw(at(a, 0))?.to_vec();
            container::crypt(&mut b, version_of(at(a, 1))?);
            Ok(bytes(&b))
        },
        "h:container.unpackFile" => |a| {
            let (payload, version) = container::unpack_file(raw(at(a, 0))?)?;
            Ok(object([("payload", bytes(&payload)), ("fileVersion", num(version as u8))]))
        },
        "h:container.adler32" => |a| Ok(num(container::adler32(raw(at(a, 0))?))),
        "h:container.packFile" => |a| Ok(bytes(&container::pack_file(raw(at(a, 0))?, version_of(at(a, 1))?))),
        // design-fields.ts
        "h:design-fields.structureNumber" => |a| design_fields::structure_number(at(a, 0)).map(num),
        "h:design-fields.streamliningNumber" => |a| design_fields::streamlining_number(at(a, 0)).map(num),
        "h:design-fields.MAX_DESIGN_NAME_LENGTH" => |_| Ok(num(design_fields::MAX_DESIGN_NAME_LENGTH as u32)),
        "h:design-fields.designName" => |a| Ok(match opt(at(a, 0), units)? {
            None => Value::Null,
            Some(n) => string(design_fields::design_name(&n)?),
        }),
        "h:design-fields.checkDesignName" => |a| {
            opt(at(a, 0), units)?.map_or(Ok(()), |n| design_fields::check_design_name(&n))?;
            Ok(Value::Undef)
        },
        "h:design-fields.designNameFrom" => |a| Ok(string(&design_fields::design_name_from(&units(at(a, 0))?))),
        "h:design-fields.isHtmlDocument" => |a| Ok(Value::Bool(design_fields::is_html_document(&units(at(a, 0))?))),
        "h:design-fields.descriptionHtml" => |a| Ok(string(&design_fields::description_html(&units(at(a, 0))?))),
        "h:design-fields.descriptionText" => |a| Ok(string(&design_fields::description_text(&units(at(a, 0))?))),
        // design.ts
        "h:design.DESIGN_SPACECRAFT" => |_| Ok(num(DesignType::Spacecraft as u8)),
        "h:design.DESIGN_BUILDING" => |_| Ok(num(DesignType::Building as u8)),
        "h:design.designVersion" => |a| Ok(num(design::design_version(&*design_of(at(a, 0))?))),
        "h:design.designState" => |a| Ok(num(design::design_state(&*design_of(at(a, 0))?))),
        "h:design.decodeDesign" => |a| view::whole_design(&*design::decode_design(raw(at(a, 0))?)?),
        "h:design.encodeDesign" => |a| {
            let v2 = opt(at(a, 1), |o| Ok(*field(map(o)?, "faceLists") == Value::Str("v2".to_owned())))?.unwrap_or(false);
            Ok(bytes(&design::encode_design(&*design_of(at(a, 0))?, if v2 { FaceListMode::V2 } else { FaceListMode::Old })?))
        },
        "h:design.encodeDesignWithParts" => |a| encoded(&*design_of(at(a, 0))?),
        "h:design.loadSoh" => |a| view::whole_design(&*design::load_soh(raw(at(a, 0))?)?),
        "h:design.saveSoh" => |a| Ok(bytes(&design::save_soh(&*design_of(at(a, 0))?, version_of(at(a, 1))?)?)),
        // face-list-v2.ts
        "h:face-list-v2.faceListV2" => |a| Ok(or_null(face_list_v2::face_list_v2(raw(at(a, 0))?).as_deref(), bytes)),
        "h:face-list-v2.faceListFromV2" => |a| Ok(bytes(&face_list_v2::face_list_from_v2(raw(at(a, 0))?)?)),
        // geometry.ts
        "h:geometry.decodeFaceAttr" => |a| Ok(view::face_attr(&decode_face_attr(raw(at(a, 0))?)?)),
        "h:geometry.encodeFaceAttr" => |a| Ok(bytes(&encode_face_attr(&face_attr(at(a, 0))?))),
        // header.ts
        "h:header.PALETTE_SIZE" => |_| Ok(num(header::PALETTE_SIZE as u32)),
        "h:header.IMAGE_WRITE_LIMIT_PX" => |_| Ok(num(header::IMAGE_WRITE_LIMIT_PX)),
        "h:header.IMAGE_LIMIT_WHY" => |_| Ok(text(header::IMAGE_LIMIT_WHY)),
        "h:header.DESIGNER_IMAGE_LIMIT_PX" => |_| Ok(num(header::DESIGNER_IMAGE_LIMIT_PX)),
        "h:header.ARCHIVE_LIBRARY_TEXTURE_COUNT" => |_| Ok(num(header::ARCHIVE_LIBRARY_TEXTURE_COUNT)),
        "h:header.LIBRARY_TEXTURE_COUNT" => |_| Ok(num(header::LIBRARY_TEXTURE_COUNT)),
        "h:header.DESIGN_MAX_VERSION" => |_| Ok(num(header::DESIGN_MAX_VERSION)),
        "h:header.maskedTexIndex" => |a| Ok(num(header::masked_tex_index(attr_of(a, 0)?))),
        "h:header.shownSlot" => |a| Ok(num(header::shown_slot(attr_of(a, 0)?))),
        "h:header.decodeHeader" => |a| Ok(view::header(&header::decode_header(raw(at(a, 0))?)?)),
        "h:header.paletteOf" => |a| Ok(Value::List(header::decode_header(raw(at(a, 0))?)?.slots.iter().map(view::slot).collect())),
        "h:header.encodeHeader" => |a| Ok(bytes(&header::encode_header(&header_of(at(a, 0))?)?)),
        "h:header.upgradeHeader" => |a| {
            let h = header_of(at(a, 0))?;
            Ok(view::header(header::upgrade_header(&h).as_ref().unwrap_or(&h)))
        },
        "h:header.withHeader" => |a| view::whole_design(&*header::with_header(&*design_of(at(a, 0))?, header_of(at(a, 1))?)?),
        // new-design.ts
        "h:new-design.SC_DEFAULT_PALETTE" => |_| Ok(Value::List(new_design::SC_DEFAULT_PALETTE.iter().map(|&x| num(x)).collect())),
        "h:new-design.LIFE_SUPPORT_GRAVITY_MODULE" => |_| Ok(num(new_design::LIFE_SUPPORT_GRAVITY_MODULE)),
        // old-plan.ts
        "h:old-plan.parseOldShip" => |a| Ok(or_null(parse_old_ship(opt(at(a, 0), raw)?), |rooms| {
            Value::List(rooms.iter().map(|r| {
                let points = r.points.iter().map(|&[x, y]| object([("x", num(x)), ("y", num(y))])).collect();
                object([("deck", num(r.deck)), ("type", num(r.kind)), ("points", Value::List(points))])
            }).collect())
        })),
        "h:old-plan.flatHullVolume" => |a| Ok(num(flat_hull_volume(&each(at(a, 0), old_room)?))),
        // parts.ts
        "h:parts.PART_WRITE_VERSION" => |_| Ok(num(parts::PART_WRITE_VERSION)),
        "h:parts.BIT_OMIT" => |_| Ok(num(parts::BIT_OMIT)),
        "h:parts.PART_NAMES" => |_| Ok(part_names()),
        "h:parts.SCREEN_PART_TYPES" => |_| Ok(types_of(Family::Screen)),
        "h:parts.STATION_PART_TYPES" => |_| Ok(types_of(Family::Station)),
        "h:parts.CONSOLE_PART_TYPES" => |_| Ok(types_of(Family::Console)),
        "h:parts.pathTieOffset" => |a| Ok(Value::Num(parts::path_tie_offset(raw(at(a, 0))?, int(at(a, 1))?)? as f64)),
        "h:parts.partKindOf" => |a| Ok(or_null(parts::part_kind_of(int(at(a, 0))?), |k| text(k.name()))),
        "h:parts.stationRole" => |a| Ok(or_null(parts::station_role(int(at(a, 0))?), |r| text(r.name()))),
        "h:parts.stationLayout" => |a| station_layout(a),
        // payload-v2.ts
        "h:payload-v2.v2Payload" => |a| v2_payload(a),
        // props.ts
        "h:props.MAX_SC_VERSION" => |_| Ok(num(props::MAX_SC_VERSION)),
        "h:props.MAX_BD_VERSION" => |_| Ok(num(props::MAX_BD_VERSION)),
        "h:props.SC_VERSION_0" => |_| Ok(text(props::SC_VERSION_0)),
        "h:props.decodeProps" => |a| Ok(or_null(props::decode_props(&design_of(at(a, 0))?.head)?.as_ref(), view::props)),
        "h:props.encodeProps" => |a| {
            let (pre, tail) = props::encode_props(&props_of(at(a, 0))?)?;
            Ok(object([("pre", bytes(&pre)), ("tail", bytes(&tail))]))
        },
        "h:props.withProps" => |a| view::whole_design(&*props::with_props(&*design_of(at(a, 0))?, &props_of(at(a, 1))?)?),
        // qt-name.ts
        "h:qt-name.MAX_NAME_LENGTH" => |_| Ok(num(qt_name::MAX_NAME_LENGTH as u32)),
        "h:qt-name.isQtSpace" => |a| Ok(Value::Bool(units(at(a, 0))?.iter().any(|&u| qt_name::is_qt_space(u)))),
        "h:qt-name.isQtPrint" => |a| Ok(Value::Bool(units(at(a, 0))?.iter().all(|&u| qt_name::is_qt_print(u)))),
        "h:qt-name.qtTrimmed" => |a| Ok(string(qt_name::qt_trimmed(&units(at(a, 0))?))),
        "h:qt-name.qtSimplified" => |a| Ok(string(&qt_name::qt_simplified(&units(at(a, 0))?))),
        "h:qt-name.isNameValid" => |a| Ok(Value::Bool(qt_name::is_name_valid(&units(at(a, 0))?))),
    );
}
