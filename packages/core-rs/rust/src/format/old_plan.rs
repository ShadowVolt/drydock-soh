// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The Old Plan part (Part_OldPlan, 94; format/old-plan.ts): an icon that carries a whole pre-Starship ship design and
//! some figures worked out from it (AuScOldPlan, OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:13667-13794).
//! This reads its record, checks whether the game can parse the design it carries (OldShip::Design::Parse and
//! Style::Parse), and works out the hull volume the game puts on a compact plan (AuScOldPlan::FlatHullVolume). Drydock
//! never builds one.

use crate::format::binary::{QStr, Reader};
use crate::format::errors::SohError;
use crate::vec3::Vec3;

/// The fields of AuScOldPlan::operator<< after its icon (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:28326-28362).
#[derive(Clone, PartialEq, Debug, Default)]
pub struct OldPlanRecord<'a> {
    /// The record's own version byte (OLDPLAN_SERIALIZE_VER is 3, OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:28172).
    pub ver: u8,
    /// m_Ship: the old design's bytes; None for a null QByteArray.
    pub ship: Option<&'a [u8]>,
    pub offset: Vec3,
    /// Where in the record's bytes the offset is, and the four extents from version 2 on.
    pub offset_at: usize,
    pub extents_at: Option<usize>,
    /// m_DoorParts: old detail id and the door part made for it.
    pub door_parts: Vec<(i32, u16)>,
    pub room_names: Vec<Option<QStr>>,
    pub room_access: Option<&'a [u8]>,
    /// From record version 2; false and 0 before.
    pub compact: bool,
    pub hull_volume: u32,
    /// m_HullMin, m_HullMax, m_ModelMin, m_ModelMax: from record version 2; the origin before.
    pub hull_min: Vec3,
    pub hull_max: Vec3,
    pub model_min: Vec3,
    pub model_max: Vec3,
    pub room_sunlit: Option<&'a [u8]>,
    pub room_light: Option<&'a [u8]>,
    /// From record version 3; false before.
    pub looks_only: bool,
}

/// Reads the record after the icon's quad, as AuScOldPlan::operator<< does (28326-28362).
pub fn read_old_plan_record<'a>(r: &mut Reader<'a>) -> Result<OldPlanRecord<'a>, SohError> {
    old_plan_record(r, true)
}

/// Steps over a record, as read_old_plan_record reads it. Its lists aren't kept: a file can give them more entries than
/// there is memory for (an empty room name takes four bytes there and six times that here).
pub fn skip_old_plan_record(r: &mut Reader) -> Result<(), SohError> {
    old_plan_record(r, false).map(|_| ())
}

/// The record, with its two lists left empty unless `lists`.
fn old_plan_record<'a>(r: &mut Reader<'a>, lists: bool) -> Result<OldPlanRecord<'a>, SohError> {
    let start = r.pos;
    let (ver, ship) = (r.u8()?, r.byte_array()?);
    let offset_at = r.pos - start;
    let mut p = OldPlanRecord { ver, ship, offset: r.point()?, offset_at, ..OldPlanRecord::default() };
    for _ in 0..r.u32()? {
        let door = (r.i32()?, r.u16()?);
        if lists {
            p.door_parts.push(door);
        }
    }
    for _ in 0..r.u32()? {
        let name = r.qstring()?;
        if lists {
            p.room_names.push(name);
        }
    }
    p.room_access = r.byte_array()?;
    if p.ver >= 0x02 {
        p.compact = r.u8()? != 0;
        p.hull_volume = r.u32()?;
        p.extents_at = Some(r.pos - start);
        p.hull_min = r.point()?;
        p.hull_max = r.point()?;
        p.model_min = r.point()?;
        p.model_max = r.point()?;
        p.room_sunlit = r.byte_array()?;
        p.room_light = r.byte_array()?;
    }
    p.looks_only = p.ver >= 0x03 && r.u8()? != 0;
    Ok(p)
}

/// A record as it must be once the whole ship moved by `t`. A place in the ship plus m_Offset is one in the old design
/// (AuOldPlanModel::Build and Sight, OpenShoresMain@063e763 src/lib/data/designs/auoldplanmodel.cpp:18 and :154-155;
/// ShipWalk::InsideRoom, OpenShoresMain@063e763 src/lib/oldshipgen/path/oldpathship.cpp:499), so `t` comes off it. A compact plan's
/// extents are boxes in the ship, given out as they are (AuScOldPlan::HullExtents and ModelExtents, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:28533-28556), so they get `t`; those of another plan are read by nothing and stay.
pub fn moved_old_plan_record(b: &[u8], t: &Vec3) -> Result<Vec<u8>, SohError> {
    let p = read_old_plan_record(&mut Reader::new(b))?;
    let mut out = b.to_vec();
    let mut shift = |at: usize, was: &Vec3, by: f64| -> Result<(), SohError> {
        for k in (0..3).filter(|&k| t[k] != 0.0) {
            let x = was[k] + by * t[k];
            if was[k].is_finite() && !x.is_finite() {
                return Err(SohError::new("the move would take the place of its old ship to a value that is not a finite number"));
            }
            out[at + 8 * k..at + 8 * (k + 1)].copy_from_slice(&x.to_be_bytes());
        }
        Ok(())
    };
    shift(p.offset_at, &p.offset, -1.0)?;
    if let (true, Some(at)) = (p.compact, p.extents_at) {
        for (i, was) in [p.hull_min, p.hull_max, p.model_min, p.model_max].iter().enumerate() {
            shift(at + 24 * i, was, 1.0)?;
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ the old design it carries

/// A room of the old design: what FlatHullVolume reads (OldShip::Room, OpenShoresMain@063e763
/// src/lib/oldshipgen/gen/oldship.h:52-60).
#[derive(Clone, PartialEq, Debug)]
pub struct OldRoom {
    pub deck: i8,
    pub kind: u8,
    pub points: Vec<[i8; 2]>,
}

/// A string of the old design: a u32 length (0xFFFFFFFF for null) and that many bytes.
fn skip_string(r: &mut Reader) -> Result<(), SohError> {
    r.byte_array().map(|_| ())
}

/// The bytes left of a style record. Its reader never fails: it marks itself bad when the bytes run out.
struct StyleReader<'a> {
    b: &'a [u8],
    bad: bool,
}

impl StyleReader<'_> {
    fn u8(&mut self) -> u8 {
        match self.b.split_first() {
            Some((&x, rest)) => {
                self.b = rest;
                x
            }
            None => {
                self.bad = true;
                0
            }
        }
    }
    fn u16(&mut self) -> u16 {
        u16::from(self.u8()) << 8 | u16::from(self.u8())
    }
    /// Runs `f` as often as the count byte says, until the bytes run out.
    fn times(&mut self, n: u16, mut f: impl FnMut(&mut Self)) {
        for _ in 0..n {
            if self.bad {
                return;
            }
            f(self);
        }
    }
    fn skip_counted(&mut self) {
        let n = self.u8();
        self.times(n.into(), |r| {
            r.u8();
        });
    }
}

/// OldShip::Style::Parse (OpenShoresMain@063e763 src/lib/oldshipgen/gen/style.cpp:657-714): whether the bytes after the
/// design are a style record the game takes: "OSST", record version 1, a flags byte, at most 64 custom walls
/// (CustomWallsMax, OpenShoresMain@063e763 src/lib/oldshipgen/gen/oldshipstyle.h:94), then the rules, with nothing left
/// over.
fn style_parses(b: &[u8]) -> bool {
    let Some(rest) = b.strip_prefix(b"OSST") else { return false };
    if rest.len() < 2 || rest[0] != 1 {
        return false;
    }
    let mut r = StyleReader { b: &rest[2..], bad: false };
    let walls = r.u16();
    r.bad |= walls > 64;
    r.times(walls, |r| {
        r.skip_counted();
        let n = r.u8();
        r.times(n.into(), |r| {
            (0..5).for_each(|_| {
                r.u8();
            });
        });
    });
    let rules = if r.bad { 0 } else { r.u16() };
    r.times(rules, |r| {
        (0..5).for_each(|_| {
            r.u8();
        });
        r.skip_counted();
    });
    !r.bad && r.b.is_empty()
}

/// The rooms of the old design `ship`, or None when the game can't parse it (OldShip::Design::Parse,
/// OpenShoresMain@063e763 src/lib/oldshipgen/gen/design.cpp:77-160): a null or empty array, bytes that run out, or a
/// style record that doesn't parse. When it parses, the game has the plan's Design (AuScOldPlan::ParsePlan,
/// OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:28506-28531).
pub fn parse_old_ship(ship: Option<&[u8]>) -> Option<Vec<OldRoom>> {
    let mut r = Reader::new(ship?);
    let rooms = rooms_of(&mut r).ok()?;
    (r.pos == r.data.len() || style_parses(&r.data[r.pos..])).then_some(rooms)
}

fn rooms_of(r: &mut Reader) -> Result<Vec<OldRoom>, SohError> {
    // Counts are signed; one below 0 is none.
    fn pairs(r: &mut Reader) -> Result<(), SohError> {
        for _ in 0..r.i32()? {
            r.skip(4)?;
        }
        Ok(())
    }
    r.u32()?; // id
    skip_string(r)?; // name
    r.u32()?; // architect id
    r.i8()?; // streamline
    r.u8()?; // armor
    let version = r.u8()? >> 4;
    skip_string(r)?; // architect
    if version < 2 {
        skip_string(r)?; // description
    }
    r.u8()?; // minimum quality
    if version > 1 {
        r.skip(6)?; // hull volume, structure, quality
    }
    if version != 0 {
        pairs(r)?; // bay modules
        r.skip(16)?; // modules
        pairs(r)?; // transporter modules
    }
    let mut rooms = Vec::new();
    for _ in 0..r.i16()? {
        r.u32()?; // design
        r.i16()?; // id
        let (deck, kind) = (r.i8()?, r.u8()?);
        r.u8()?; // style
        let mut points = Vec::new();
        for _ in 0..r.i16()? {
            points.push([r.i8()?, r.i8()?]);
        }
        rooms.push(OldRoom { deck, kind, points });
    }
    for _ in 0..r.i32()? {
        r.skip(17)?; // details
    }
    Ok(rooms)
}

/// PlanPointInRoom (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:28426-28438): an even-odd crossing test.
fn point_in_room(points: &[[i8; 2]], px: f64, py: f64) -> bool {
    let mut inside = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let [xi, yi] = points[i].map(f64::from);
        let [xj, yj] = points[j].map(f64::from);
        if (yi > py) != (yj > py) && px < ((xj - xi) * (py - yi)) / (yj - yi) + xi {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The four test points of a grid square.
const QUARTERS: [[f64; 2]; 4] = [[0.5, 1.0 / 6.0], [5.0 / 6.0, 0.5], [0.5, 5.0 / 6.0], [1.0 / 6.0, 0.5]];

/// The least and greatest x and y of some points.
fn extents<'a>(points: impl Iterator<Item = &'a [i8; 2]>) -> [i32; 4] {
    points.fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |[x0, y0, x1, y1], &[x, y]| {
        let (x, y) = (i32::from(x), i32::from(y));
        [x0.min(x), y0.min(y), x1.max(x), y1.max(y)]
    })
}

/// AuScOldPlan::FlatHullVolume (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:28440-28497): on each deck,
/// the quarter cells (four test points per grid square) that some room of type 1 to 21 other than 12, with three points
/// or more, holds; each quarter counts once. (A deck is 255 squares a side at most, so the count never comes near the
/// quint32 limit the game caps it at.)
pub fn flat_hull_volume(rooms: &[OldRoom]) -> u32 {
    let counts = |r: &&OldRoom| (1..=21).contains(&r.kind) && r.kind != 12 && r.points.len() >= 3;
    let mut quarters = 0;
    for deck in i8::MIN..=i8::MAX {
        let rooms: Vec<&OldRoom> = rooms.iter().filter(counts).filter(|r| r.deck == deck).collect();
        if rooms.is_empty() {
            continue;
        }
        let [min_x, min_y, max_x, max_y] = extents(rooms.iter().flat_map(|r| &r.points));
        let (w, h) = (max_x - min_x, max_y - min_y);
        let mut taken = vec![false; (w * h * 4) as usize];
        for room in rooms {
            let [x0, y0, x1, y1] = extents(room.points.iter());
            for y in y0..y1 {
                for x in x0..x1 {
                    for (q, [qx, qy]) in QUARTERS.iter().enumerate() {
                        let at = (((y - min_y) * w + (x - min_x)) * 4) as usize + q;
                        if !taken[at] && point_in_room(&room.points, f64::from(x) + qx, f64::from(y) + qy) {
                            taken[at] = true;
                            quarters += 1;
                        }
                    }
                }
            }
        }
    }
    quarters
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::format::binary::Writer;

    /// An old design of this version with these rooms: (deck, type, points).
    pub(crate) fn ship(version: u8, rooms: &[(i8, u8, &[[i8; 2]])]) -> Vec<u8> {
        let mut w = Writer::new();
        let string = |w: &mut Writer, s: &[u8]| {
            w.u32(s.len() as u32);
            w.raw(s);
        };
        w.u32(7);
        string(&mut w, b"Old");
        w.u32(1);
        w.raw(&[0, 3, version << 4]);
        w.u32(u32::MAX);
        if version < 2 {
            string(&mut w, b"about");
        }
        w.u8(1);
        if version > 1 {
            w.raw(&[0; 6]);
        }
        if version != 0 {
            w.u32(1);
            w.raw(&[0; 4 + 16]);
            w.u32(0);
        }
        w.i16(rooms.len() as i16);
        for (deck, kind, points) in rooms {
            w.raw(&[0; 6]);
            w.i8(*deck);
            w.raw(&[*kind, 0]);
            w.i16(points.len() as i16);
            points.iter().flatten().for_each(|&x| w.i8(x));
        }
        w.u32(1);
        w.raw(&[0; 17]);
        w.buf
    }
    fn style() -> Vec<u8> {
        let mut w = Writer::new();
        w.raw(b"OSST");
        w.raw(&[1, 0]);
        w.u16(1);
        w.raw(&[2, 5, 5, 1, 0, 0, 0, 0, 0]);
        w.u16(2);
        w.raw(&[0, 0, 0, 0, 0, 0]);
        w.raw(&[0, 0, 0, 0, 0, 1, 9]);
        w.buf
    }

    const SQUARE: [[i8; 2]; 4] = [[-2, 0], [2, 0], [2, 3], [-2, 3]];

    #[test]
    fn an_old_design_parses_as_the_game_parses_it_or_not_at_all() {
        for version in 0..4 {
            let b = ship(version, &[(1, 2, &SQUARE), (-3, 12, &[])]);
            let rooms = parse_old_ship(Some(&b)).unwrap();
            assert_eq!(rooms, [OldRoom { deck: 1, kind: 2, points: SQUARE.to_vec() }, OldRoom { deck: -3, kind: 12, points: vec![] }]);
            for n in 0..b.len() {
                assert_eq!(parse_old_ship(Some(&b[..n])), None, "cut at {n}");
            }
            // A style record after it, whole; or bytes that are none.
            let styled = [&b[..], &style()].concat();
            assert_eq!(parse_old_ship(Some(&styled)), Some(rooms));
            for n in b.len() + 1..styled.len() {
                assert_eq!(parse_old_ship(Some(&styled[..n])), None, "cut at {n}");
            }
            assert_eq!(parse_old_ship(Some(&[&styled[..], &[0]].concat())), None);
        }
        assert_eq!(parse_old_ship(None), None);
        assert_eq!(parse_old_ship(Some(&[])), None);
    }

    #[test]
    fn a_style_record_has_its_mark_its_version_and_64_walls_at_most() {
        assert!(style_parses(&style()));
        for (at, x) in [(0, 0), (4, 2), (6, 1)] {
            let mut b = style();
            b[at] = x;
            assert!(!style_parses(&b), "{x} at {at}");
        }
        let walls = |n: u16| [&b"OSST\x01\x00"[..], &n.to_be_bytes(), &vec![0; n as usize * 2 + 2]].concat();
        assert!(style_parses(&walls(64)) && !style_parses(&walls(65)));
    }

    #[test]
    fn the_flat_volume_counts_quarter_cells_each_once_a_deck() {
        let room = |deck, kind, points: &[[i8; 2]]| OldRoom { deck, kind, points: points.to_vec() };
        assert_eq!(flat_hull_volume(&[room(0, 1, &SQUARE)]), 4 * 3 * 4);
        // The same place on the same deck once, on another deck again.
        assert_eq!(flat_hull_volume(&[room(0, 1, &SQUARE), room(0, 21, &SQUARE)]), 48);
        assert_eq!(flat_hull_volume(&[room(0, 1, &SQUARE), room(1, 21, &SQUARE)]), 96);
        // Types that are no hull, and rooms without an inside.
        for r in [room(0, 0, &SQUARE), room(0, 12, &SQUARE), room(0, 22, &SQUARE), room(0, 1, &SQUARE[..2]), room(0, 1, &[[0, 0], [5, 0], [9, 0]])] {
            assert_eq!(flat_hull_volume(&[r]), 0);
        }
        // Half a square along its diagonal: the two quarters on its side.
        assert_eq!(flat_hull_volume(&[room(0, 1, &[[0, 0], [1, 0], [1, 1]])]), 2);
        assert_eq!(flat_hull_volume(&[]), 0);
    }

    #[test]
    fn a_record_reads_by_its_version() {
        let mut w = Writer::new();
        w.u8(3);
        w.u32(2);
        w.raw(&[8, 9]);
        w.point(&[1.0, 2.0, 3.0]);
        w.u32(1);
        w.i32(-4);
        w.u16(77);
        w.u32(2);
        w.qstring(None);
        w.qstring(Some(&[65]));
        w.u32(u32::MAX);
        let two = w.len();
        w.u8(5);
        w.u32(1234);
        (0..4).for_each(|k| w.point(&[f64::from(k); 3]));
        w.u32(0);
        w.u32(1);
        w.u8(6);
        let three = w.len();
        w.u8(1);
        let read = |b: &[u8]| {
            let mut r = Reader::new(b);
            let p = read_old_plan_record(&mut r).map(|p| (p.ver, p.compact, p.hull_volume, p.model_min, p.room_light.map(<[u8]>::len), p.looks_only));
            (p.map_err(|e| e.message), r.pos)
        };
        assert_eq!(read(&w.buf), (Ok((3, true, 1234, [2.0; 3], Some(1), true)), w.len()));
        // Stepping over one takes the same bytes, and refuses the same.
        let skip = |b: &[u8]| {
            let mut r = Reader::new(b);
            (skip_old_plan_record(&mut r).map_err(|e| e.message), r.pos)
        };
        assert_eq!(skip(&w.buf), (Ok(()), w.len()));
        for n in 0..w.len() {
            assert_eq!(skip(&w.buf[..n]).0.err(), read(&w.buf[..n]).0.err(), "cut at {n}");
        }
        let mut b = w.buf.clone();
        b[0] = 2;
        assert_eq!(read(&b), (Ok((2, true, 1234, [2.0; 3], Some(1), false)), three));
        b[0] = 1;
        assert_eq!(read(&b), (Ok((1, false, 0, [0.0; 3], None, false)), two));
        let p = read_old_plan_record(&mut Reader::new(&w.buf)).unwrap();
        assert_eq!((p.ship, p.door_parts, p.room_names.len(), p.room_access, p.room_sunlit), (Some(&[8, 9][..]), vec![(-4, 77)], 2, None, Some(&[][..])));
    }
}
