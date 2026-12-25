// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Typed view of the type-specific fields around the part list (format/props.ts; `DesignHead::pre` and `tail`) for
//! spacecraft (versions 1..7) and buildings (up to 6). This is the single place that knows those layouts; design.rs
//! uses the readers here to walk the same bytes.

use crate::format::binary::{Bytes, Reader, Writer};
use crate::format::design::{Design, DesignHead, DesignType};
use crate::format::errors::SohError;
use std::sync::Arc;

pub const MAX_SC_VERSION: u8 = 7;
pub const MAX_BD_VERSION: u8 = 6;

/// An allocation of a part: its id and its volume in cubic meters.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Bay {
    pub part_id: u16,
    pub m3: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ScModules {
    pub cnc: u16,
    pub hull: u16,
    pub life_support: u16,
    pub maneuver_drive: u16,
    pub power_plant: u16,
    pub capacitor: Option<u16>,
}

/// The spacecraft fields before the part list.
#[derive(Clone, PartialEq, Debug)]
pub struct ScPre {
    pub version: u8,
    pub checklist: Option<Bytes>,
    pub hull_volume: u32,
    pub landing_orient: Option<u8>,
    pub modules: ScModules,
}

/// The spacecraft fields after it.
#[derive(Clone, PartialEq, Debug)]
pub struct ScTail {
    pub station_orient: Option<u8>,
    pub streamline: u8,
    pub structure: u8,
    pub min_quality: u8,
    pub armor: Option<u32>,
    pub bays: Vec<Bay>,
    pub capacitor: u32,
    pub cryo_berths: u32,
    pub ftl: Vec<Bay>,
    pub fuel: u32,
    pub hold: u32,
    pub life_support: u32,
    pub maneuver_drive: u32,
    pub power_plant: u32,
    pub sensors: u32,
    pub shields: u32,
    pub skeleton: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct BdModules {
    pub hull: u16,
    pub life_support: u16,
    pub power_plant: u16,
    pub capacitor: u16,
}

/// The building fields before the part list.
#[derive(Clone, PartialEq, Debug)]
pub struct BdPre {
    pub version: u8,
    pub checklist: Option<Bytes>,
    pub hull_volume: u32,
    pub modules: BdModules,
}

/// The building fields after it.
#[derive(Clone, PartialEq, Debug)]
pub struct BdTail {
    pub structure: u8,
    /// The one industry byte of versions 3 and 4 (AuBdDesign::operator<<, OpenShoresMain@063e763
    /// src/lib/data/designs/aubddesign.cpp:764-769); None at other versions.
    pub industry_id: Option<u8>,
    /// The intended industries of version 5 on, as stored: a u8 count and that many u8 ids (AuBdReport::ReadIndustries
    /// and WriteIndustries, OpenShoresMain@063e763 src/lib/data/designs/aubdreport.cpp:4816-4840). The game writes
    /// version 5 only for a building with more than one industry (OpenShoresMain@063e763
    /// src/lib/data/designs/aubddesign.cpp:711-720). Kept as stored, so a file round-trips byte for byte; the game drops
    /// IID_None and ids from IID_Count up when it reads them, and keeps each id once. None before version 5.
    pub industries: Option<Vec<u8>>,
    pub arena: u32,
    pub armor: u32,
    pub auditorium: u32,
    pub bays: Vec<Bay>,
    pub capacitor: u32,
    pub fuel: Option<u32>,
    pub hold: u32,
    pub homes_l: u32,
    pub homes_m: u32,
    pub homes_s: u32,
    pub life_support: u32,
    pub lounge: u32,
    pub offices: u32,
    pub power_plant: u32,
    pub sensors: u32,
    pub shields: u32,
    pub shops: u32,
    pub skeleton: Option<u32>,
    pub store: u32,
}

#[derive(Clone, PartialEq, Debug)]
pub enum DesignProps {
    Spacecraft(ScPre, ScTail),
    Building(BdPre, BdTail),
}

/// Reads the checklist as raw bytes: a u8, a u32 count of (u8, u8, QString, QString) entries, then a QString, as
/// AuDesign::SkipStarshipChecklist reads it (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:264-278); from
/// spacecraft version 7 and building version 6.
pub fn read_checklist<'a>(r: &mut Reader<'a>) -> Result<&'a [u8], SohError> {
    let start = r.pos;
    r.u8()?;
    for _ in 0..r.u32()? {
        r.u8()?;
        r.u8()?;
        r.qstring()?;
        r.qstring()?;
    }
    r.qstring()?;
    Ok(r.since(start))
}

fn read_bays(r: &mut Reader) -> Result<Vec<Bay>, SohError> {
    (0..r.u16()?).map(|_| Ok(Bay { part_id: r.u16()?, m3: r.u32()? })).collect()
}

fn write_bays(w: &mut Writer, bays: &[Bay]) -> Result<(), SohError> {
    w.u16(u16::try_from(bays.len()).map_err(|_| SohError::new(format!("u16 value {} out of range", bays.len())))?);
    for b in bays {
        w.u16(b.part_id);
        w.u32(b.m3);
    }
    Ok(())
}

pub const SC_VERSION_0: &str = "spacecraft designs of version 0 (the oldest layout) cannot be read";

/// Reads AuScModules in the current layout (OpenShoresMain@063e763 src/lib/data/designs/auscmodules.h:74-87): a header
/// word with bit 0x8000 set, the CnC module in its low 14 bits and 0x4000 when a capacitor module follows. None for the
/// old layout.
pub fn read_sc_modules(r: &mut Reader) -> Result<Option<ScModules>, SohError> {
    let h = r.u16()?;
    if h & 0x8000 == 0 {
        return Ok(None);
    }
    Ok(Some(ScModules {
        cnc: h & 0x3fff,
        hull: r.u16()?,
        life_support: r.u16()?,
        maneuver_drive: r.u16()?,
        power_plant: r.u16()?,
        capacitor: if h & 0x4000 != 0 { Some(r.u16()?) } else { None },
    }))
}

/// Steps over AuScModules in either layout (OpenShoresMain@063e763 src/lib/data/designs/auscmodules.h:74-140). The old
/// layout starts with the count of its first list instead of a header word, and keeps module lists that now live on the
/// parts.
pub fn skip_sc_modules(r: &mut Reader) -> Result<(), SohError> {
    let at = r.pos;
    if read_sc_modules(r)?.is_some() {
        return Ok(());
    }
    r.pos = at;
    let words = |r: &mut Reader, n: usize| (0..n).try_for_each(|_| r.u16().map(|_| ()));
    let id_pairs = |r: &mut Reader| {
        let n = r.u16()?;
        words(r, 2 * n as usize) // which, module
    };
    id_pairs(r)?; // bay modules
    words(r, 1)?; // m_CnCModule
    id_pairs(r)?; // FTL drive modules
    words(r, 3)?; // m_HullModule, m_LifeSupportModule, m_ManeuverDriveModule
    id_pairs(r)?; // medical modules
    words(r, 3)?; // m_PowerPlantModule, the sensor and shield modules
    id_pairs(r)?; // transporter modules
    id_pairs(r) // turret modules
}

fn write_sc_modules(w: &mut Writer, m: &ScModules) -> Result<(), SohError> {
    if m.cnc > 0x3fff {
        return Err(SohError::new(format!("CNC module id {} out of range", m.cnc)));
    }
    w.u16(0x8000 | if m.capacitor.is_some() { 0x4000 } else { 0 } | m.cnc);
    for x in [Some(m.hull), Some(m.life_support), Some(m.maneuver_drive), Some(m.power_plant), m.capacitor].into_iter().flatten() {
        w.u16(x);
    }
    Ok(())
}

/// Reads the spacecraft fields before the part list. None for the old module layout, and when the version byte's low
/// nibble (not modeled; 0 in every known file) is set, since writing would lose it.
pub fn read_sc_pre(r: &mut Reader) -> Result<Option<ScPre>, SohError> {
    let version_byte = r.u8()?;
    let version = version_byte >> 4;
    if version == 0 {
        return Err(SohError::new(SC_VERSION_0));
    }
    let checklist = if version >= 7 { Some(read_checklist(r)?.into()) } else { None };
    let hull_volume = r.u32()?;
    let landing_orient = if version >= 6 { Some(r.u8()?) } else { None };
    let modules = read_sc_modules(r)?.filter(|_| version_byte & 0x0f == 0);
    Ok(modules.map(|modules| ScPre { version, checklist, hull_volume, landing_orient, modules }))
}

/// Reads the spacecraft fields after the part list (version <= 7).
pub fn read_sc_tail(r: &mut Reader, v: u8) -> Result<ScTail, SohError> {
    Ok(ScTail {
        station_orient: if v >= 3 { Some(r.u8()?) } else { None },
        streamline: r.u8()?,
        structure: r.u8()?,
        min_quality: r.u8()?,
        armor: if v >= 2 { Some(r.u32()?) } else { None },
        bays: read_bays(r)?,
        capacitor: r.u32()?,
        cryo_berths: r.u32()?,
        ftl: read_bays(r)?,
        fuel: r.u32()?,
        hold: r.u32()?,
        life_support: r.u32()?,
        maneuver_drive: r.u32()?,
        power_plant: r.u32()?,
        sensors: r.u32()?,
        shields: r.u32()?,
        skeleton: if v >= 5 { Some(r.u32()?) } else { None },
    })
}

/// Reads the building fields before the part list. None when the AuBdModules version byte (not modeled; 0 in every known
/// file) is not 0, since writing would lose it.
pub fn read_bd_pre(r: &mut Reader) -> Result<Option<BdPre>, SohError> {
    let version = r.u8()?;
    let checklist = if version >= 6 { Some(read_checklist(r)?.into()) } else { None };
    let hull_volume = r.u32()?;
    if r.u8()? != 0 {
        return Ok(None); // AuBdModules version
    }
    let modules = BdModules { hull: r.u16()?, life_support: r.u16()?, power_plant: r.u16()?, capacitor: r.u16()? };
    Ok(Some(BdPre { version, checklist, hull_volume, modules }))
}

/// Reads the building fields after the part list (version <= 6).
pub fn read_bd_tail(r: &mut Reader, v: u8) -> Result<BdTail, SohError> {
    Ok(BdTail {
        structure: r.u8()?,
        industry_id: if (3..5).contains(&v) { Some(r.u8()?) } else { None },
        industries: if v >= 5 {
            let n = r.u8()?;
            Some((0..n).map(|_| r.u8()).collect::<Result<_, _>>()?)
        } else {
            None
        },
        arena: r.u32()?,
        armor: r.u32()?,
        auditorium: r.u32()?,
        bays: read_bays(r)?,
        capacitor: r.u32()?,
        fuel: if v < 2 { Some(r.u32()?) } else { None },
        hold: r.u32()?,
        homes_l: r.u32()?,
        homes_m: r.u32()?,
        homes_s: r.u32()?,
        life_support: r.u32()?,
        lounge: r.u32()?,
        offices: r.u32()?,
        power_plant: r.u32()?,
        sensors: r.u32()?,
        shields: r.u32()?,
        shops: r.u32()?,
        skeleton: if v >= 4 { Some(r.u32()?) } else { None },
        store: r.u32()?,
    })
}

/// Decodes the typed view, or None when the version or module layout is not understood.
pub fn decode_props(d: &DesignHead) -> Result<Option<DesignProps>, SohError> {
    let v = d.type_version;
    let (mut pre, mut tail) = (Reader::new(&d.pre), Reader::new(&d.tail));
    let whole = |r: &Reader, what: &str| {
        if r.pos == r.data.len() { Ok(()) } else { Err(SohError::new(format!("unexpected extra data after the {what} fields"))) }
    };
    match d.design_type {
        DesignType::Spacecraft => {
            if !(1..=MAX_SC_VERSION).contains(&v) {
                return Ok(None);
            }
            let Some(pre) = read_sc_pre(&mut pre)? else { return Ok(None) };
            let rest = read_sc_tail(&mut tail, v)?;
            whole(&tail, "spacecraft")?;
            Ok(Some(DesignProps::Spacecraft(pre, rest)))
        }
        DesignType::Building => {
            if v > MAX_BD_VERSION {
                return Ok(None);
            }
            let Some(pre) = read_bd_pre(&mut pre)? else { return Ok(None) };
            let rest = read_bd_tail(&mut tail, v)?;
            whole(&tail, "building")?;
            Ok(Some(DesignProps::Building(pre, rest)))
        }
    }
}

fn need<T>(v: Option<T>, name: &str, version: u8) -> Result<T, SohError> {
    v.ok_or_else(|| SohError::new(format!("{name} is required for design version {version}")))
}

fn encode_sc(p: &ScPre, t: &ScTail) -> Result<(Vec<u8>, Vec<u8>), SohError> {
    let v = p.version;
    if v > 15 {
        return Err(SohError::new(format!("u8 value {} out of range", u32::from(v) << 4)));
    }
    let mut pw = Writer::new();
    pw.u8(v << 4);
    if v >= 7 {
        pw.raw(need(p.checklist.as_ref(), "checklist", v)?);
    }
    pw.u32(p.hull_volume);
    if v >= 6 {
        pw.u8(need(p.landing_orient, "landing orientation", v)?);
    }
    write_sc_modules(&mut pw, &p.modules)?;

    let mut w = Writer::new();
    if v >= 3 {
        w.u8(need(t.station_orient, "station orientation", v)?);
    }
    w.raw(&[t.streamline, t.structure, t.min_quality]);
    if v >= 2 {
        w.u32(need(t.armor, "armor", v)?);
    }
    write_bays(&mut w, &t.bays)?;
    w.u32(t.capacitor);
    w.u32(t.cryo_berths);
    write_bays(&mut w, &t.ftl)?;
    for x in [t.fuel, t.hold, t.life_support, t.maneuver_drive, t.power_plant, t.sensors, t.shields] {
        w.u32(x);
    }
    if v >= 5 {
        w.u32(need(t.skeleton, "skeleton", v)?);
    }
    Ok((pw.buf, w.buf))
}

fn encode_bd(p: &BdPre, t: &BdTail) -> Result<(Vec<u8>, Vec<u8>), SohError> {
    let v = p.version;
    let mut pw = Writer::new();
    pw.u8(v);
    if v >= 6 {
        pw.raw(need(p.checklist.as_ref(), "checklist", v)?);
    }
    pw.u32(p.hull_volume);
    pw.u8(0);
    for x in [p.modules.hull, p.modules.life_support, p.modules.power_plant, p.modules.capacitor] {
        pw.u16(x);
    }

    let mut w = Writer::new();
    w.u8(t.structure);
    if v >= 5 {
        // Written as stored, for a byte-for-byte round trip; the api refuses buildings, so nothing edits this yet. When
        // building editing lands, a changed list must be written as AuBdReport::WriteIndustries writes it: each id once,
        // sorted, cut to the first 255 rather than refused (OpenShoresMain@063e763
        // src/lib/data/designs/aubdreport.cpp:4830-4840), and with version 5 only for more than one industry, otherwise
        // the older version and its single industry id (OpenShoresMain@063e763 src/lib/data/designs/aubddesign.cpp:711).
        let ids = need(t.industries.as_ref(), "industries", v)?;
        let count = u8::try_from(ids.len()).map_err(|_| SohError::new(format!("a building holds at most 255 industries, not {}", ids.len())))?;
        w.u8(count);
        w.raw(ids);
    } else if v >= 3 {
        w.u8(need(t.industry_id, "industry id", v)?);
    }
    for x in [t.arena, t.armor, t.auditorium] {
        w.u32(x);
    }
    write_bays(&mut w, &t.bays)?;
    w.u32(t.capacitor);
    if v < 2 {
        w.u32(need(t.fuel, "fuel", v)?);
    }
    for x in [t.hold, t.homes_l, t.homes_m, t.homes_s, t.life_support, t.lounge, t.offices, t.power_plant, t.sensors, t.shields, t.shops] {
        w.u32(x);
    }
    if v >= 4 {
        w.u32(need(t.skeleton, "skeleton", v)?);
    }
    w.u32(t.store);
    Ok((pw.buf, w.buf))
}

/// The `pre` and `tail` bytes of properties `p` (AuScDesign::operator>> and AuBdDesign's, at its version).
pub fn encode_props(p: &DesignProps) -> Result<(Vec<u8>, Vec<u8>), SohError> {
    match p {
        DesignProps::Spacecraft(pre, tail) => encode_sc(pre, tail),
        DesignProps::Building(pre, tail) => encode_bd(pre, tail),
    }
}

/// A new Design with `pre` and `tail` re-encoded from `p`.
pub fn with_props(d: &Design, p: &DesignProps) -> Result<Arc<Design>, SohError> {
    let h = &d.head;
    let kind = h.design_type.name();
    let (given, version, max) = match p {
        DesignProps::Spacecraft(pre, _) => (DesignType::Spacecraft, pre.version, MAX_SC_VERSION),
        DesignProps::Building(pre, _) => (DesignType::Building, pre.version, MAX_BD_VERSION),
    };
    if given != h.design_type {
        return Err(SohError::new(format!("these are {} properties but the design is a {kind}", given.name())));
    }
    if version != h.type_version {
        return Err(SohError::new(format!("properties are for version {version} but the design is version {}", h.type_version)));
    }
    if version > max || (given == DesignType::Spacecraft && version < 1) {
        return Err(SohError::new(format!("{kind} design version {version} cannot be edited")));
    }
    // The pre bytes are rewritten in full, so they must be ones the typed view models completely; otherwise their
    // unmodeled bytes would be lost.
    let mut r = Reader::new(&h.pre);
    match given {
        DesignType::Spacecraft => {
            let byte = h.pre.first().copied().unwrap_or(0);
            if byte & 0x0f != 0 {
                return Err(SohError::new(format!("this spacecraft's version byte 0x{byte:x} has bits that would be lost")));
            }
            if read_sc_pre(&mut r)?.is_none() {
                return Err(SohError::new("this spacecraft stores its modules in the old module layout, which can't be rewritten"));
            }
        }
        DesignType::Building => {
            if read_bd_pre(&mut r)?.is_none() {
                return Err(SohError::new("this building's module-version byte is not 0, and it would be lost"));
            }
        }
    }
    let (pre, tail) = encode_props(p)?;
    Ok(Design::made(DesignHead { pre: pre.into(), tail: tail.into(), ..(**h).clone() }, d.parts.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::design::{decode_design, encode_design, tests::payload};
    use crate::format::geometry::FaceListMode;

    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("it was taken".to_owned(), |e| e.message)
    }
    fn design(ty: u8, v: u8, old_modules: bool) -> Arc<Design> {
        decode_design(&payload(ty, v, old_modules)).unwrap()
    }
    fn sc(d: &Design) -> (ScPre, ScTail) {
        match decode_props(&d.head) {
            Ok(Some(DesignProps::Spacecraft(a, b))) => (a, b),
            _ => panic!("not a spacecraft's properties"),
        }
    }

    #[test]
    fn every_version_decodes_and_encodes_to_the_same_bytes() {
        for (ty, versions) in [(1, 1..=MAX_SC_VERSION), (2, 0..=MAX_BD_VERSION)] {
            for v in versions {
                let d = design(ty, v, false);
                let p = decode_props(&d.head).unwrap().unwrap();
                assert_eq!(encode_props(&p), Ok((d.head.pre.to_vec(), d.head.tail.to_vec())), "type {ty} version {v}");
                let same = with_props(&d, &p).unwrap();
                assert!(same.rev != d.rev && same.parts.same(&d.parts));
                assert_eq!(encode_design(&same, FaceListMode::Old), Ok(payload(ty, v, false)));
            }
        }
    }

    #[test]
    fn values_are_where_the_game_reads_them() {
        let (pre, tail) = sc(&design(1, 6, false));
        assert_eq!((pre.hull_volume, pre.landing_orient, pre.modules.cnc, pre.modules.capacitor), (1000, Some(1), 0xea, Some(352)));
        assert_eq!((tail.station_orient, tail.streamline, tail.structure, tail.min_quality), (Some(4), 1, 1, 9));
        assert_eq!((tail.armor, tail.bays[1], tail.capacitor, tail.cryo_berths, tail.fuel, tail.shields, tail.skeleton), (Some(9), Bay { part_id: 2, m3: 100 }, 9, 10, 9, 15, Some(16)));
        let Ok(Some(DesignProps::Building(pre, tail))) = decode_props(&design(2, 5, false).head) else { panic!("not a building's") };
        assert_eq!((pre.modules.hull, tail.structure, tail.industry_id, tail.industries.as_deref()), (637, 3, None, Some(&[8, 11][..])));
        assert_eq!((tail.capacitor, tail.fuel, tail.hold, tail.shops, tail.skeleton, tail.store), (9, None, 10, 20, Some(21), 22));
    }

    #[test]
    fn what_the_view_does_not_model_is_not_decoded_nor_overwritten() {
        let old = design(1, 6, true);
        assert_eq!(decode_props(&old.head), Ok(None));
        let (pre, tail) = sc(&design(1, 6, false));
        let p = DesignProps::Spacecraft(pre.clone(), tail.clone());
        assert_eq!(said(with_props(&old, &p)), "this spacecraft stores its modules in the old module layout, which can't be rewritten");
        let with_pre = |d: &Design, at: usize, x: u8| {
            let mut b = d.head.pre.to_vec();
            b[at] = x;
            Design::made(DesignHead { pre: b.into(), ..(*d.head).clone() }, d.parts.clone())
        };
        let low = with_pre(&design(1, 6, false), 0, 0x65);
        assert_eq!(decode_props(&low.head), Ok(None));
        assert_eq!(said(with_props(&low, &p)), "this spacecraft's version byte 0x65 has bits that would be lost");
        let building = design(2, 4, false);
        let bp = decode_props(&building.head).unwrap().unwrap();
        let odd = with_pre(&building, 5, 1);
        assert_eq!(decode_props(&odd.head), Ok(None));
        assert_eq!(said(with_props(&odd, &bp)), "this building's module-version byte is not 0, and it would be lost");
        assert_eq!(said(with_props(&building, &p)), "these are spacecraft properties but the design is a building");
        assert_eq!(said(with_props(&design(1, 5, false), &p)), "properties are for version 6 but the design is version 5");
        let newer = design(1, 8, false);
        assert_eq!(decode_props(&newer.head), Ok(None));
        assert_eq!(said(with_props(&newer, &DesignProps::Spacecraft(ScPre { version: 8, ..pre }, tail))), "spacecraft design version 8 cannot be edited");
    }

    #[test]
    fn a_tail_with_more_bytes_or_a_value_that_does_not_fit_is_refused() {
        let d = decode_design(&[&payload(1, 6, false)[..], &[0]].concat()).unwrap();
        assert_eq!(said(decode_props(&d.head)), "unexpected extra data after the spacecraft fields");
        let (pre, tail) = sc(&design(1, 6, false));
        let with = |pre: ScPre, tail: ScTail| said(encode_props(&DesignProps::Spacecraft(pre, tail)));
        let modules = ScModules { cnc: 0x4000, ..pre.modules };
        assert_eq!(with(ScPre { modules, ..pre.clone() }, tail.clone()), "CNC module id 16384 out of range");
        assert_eq!(with(pre.clone(), ScTail { armor: None, ..tail.clone() }), "armor is required for design version 6");
        assert_eq!(with(ScPre { version: 7, ..pre }, tail), "checklist is required for design version 7");
        let Ok(Some(DesignProps::Building(pre, tail))) = decode_props(&design(2, 5, false).head) else { panic!("not a building's") };
        assert_eq!(said(encode_props(&DesignProps::Building(pre, BdTail { industries: Some(vec![1; 256]), ..tail }))), "a building holds at most 255 industries, not 256");
    }
}
