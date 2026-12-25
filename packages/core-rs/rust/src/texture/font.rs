// SPDX-License-Identifier: MIT
//! The 5×7 bitmap font of technical markings, and outline fonts: a TrueType (`glyf`, quadratic) and CFF OpenType (`CFF `,
//! Type 2 charstrings, cubic) outline reader and rasterizer, written from the OpenType specification (the sfnt directory,
//! head, hhea, hmtx, maxp, cmap formats 4 and 12, loca, glyf, OS/2) and Adobe Technical Notes 5176 (CFF) and 5177 (Type 2
//! charstrings). A variable font draws its default instance (the `glyf` outlines; `gvar` and `fvar` are ignored). No
//! kerning: text advances by each glyph's hmtx advance width. Filling is non-zero winding, antialiased by exact
//! horizontal coverage on 16 sub-scanlines a pixel.
//!
//! The crate reads no file: the host gives the bundled fonts' bytes with `give_font`, or when one is first asked for.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::boundary::host_file;
use crate::format::errors::SohError;
use crate::js::jsmath::hypot2;
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::jsstr::{len_utf16, to_upper_case};
use crate::js::map::{JsMap, JsSet};
use crate::planned::Makers;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// The bitmap font: seven rows a character, top first, five bits each (the high bit leftmost).
static GLYPH_ROWS: [(char, [u8; 7]); 61] = [
    ('0', [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110]),
    ('1', [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    ('2', [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111]),
    ('3', [0b11111, 0b00010, 0b00100, 0b00010, 0b00001, 0b10001, 0b01110]),
    ('4', [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010]),
    ('5', [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110]),
    ('6', [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110]),
    ('7', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000]),
    ('8', [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110]),
    ('9', [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100]),
    ('A', [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    ('B', [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110]),
    ('C', [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110]),
    ('D', [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110]),
    ('E', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111]),
    ('F', [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000]),
    ('G', [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111]),
    ('H', [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001]),
    ('I', [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110]),
    ('J', [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100]),
    ('K', [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001]),
    ('L', [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111]),
    ('M', [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001]),
    ('N', [0b10001, 0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001]),
    ('O', [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('P', [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000]),
    ('Q', [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101]),
    ('R', [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001]),
    ('S', [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110]),
    ('T', [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100]),
    ('U', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110]),
    ('V', [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100]),
    ('W', [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b10101, 0b01010]),
    ('X', [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001]),
    ('Y', [0b10001, 0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100]),
    ('Z', [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111]),
    (' ', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000]),
    ('.', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b01100]),
    (',', [0b00000, 0b00000, 0b00000, 0b00000, 0b01100, 0b00100, 0b01000]),
    ('-', [0b00000, 0b00000, 0b00000, 0b11111, 0b00000, 0b00000, 0b00000]),
    ('(', [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010]),
    (')', [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000]),
    ('[', [0b01110, 0b01000, 0b01000, 0b01000, 0b01000, 0b01000, 0b01110]),
    (']', [0b01110, 0b00010, 0b00010, 0b00010, 0b00010, 0b00010, 0b01110]),
    ('/', [0b00000, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b00000]),
    (':', [0b00000, 0b01100, 0b01100, 0b00000, 0b01100, 0b01100, 0b00000]),
    ('#', [0b01010, 0b01010, 0b11111, 0b01010, 0b11111, 0b01010, 0b01010]),
    ('\'', [0b01100, 0b00100, 0b01000, 0b00000, 0b00000, 0b00000, 0b00000]),
    ('+', [0b00000, 0b00100, 0b00100, 0b11111, 0b00100, 0b00100, 0b00000]),
    ('%', [0b11000, 0b11001, 0b00010, 0b00100, 0b01000, 0b10011, 0b00011]),
    ('?', [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100]),
    ('_', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b11111]),
    ('=', [0b00000, 0b00000, 0b11111, 0b00000, 0b11111, 0b00000, 0b00000]),
    ('*', [0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b00000]),
    ('!', [0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00000, 0b00100]),
    ('"', [0b01010, 0b01010, 0b01010, 0b00000, 0b00000, 0b00000, 0b00000]),
    ('&', [0b01100, 0b10010, 0b10100, 0b01000, 0b10101, 0b10010, 0b01101]),
    ('<', [0b00010, 0b00100, 0b01000, 0b10000, 0b01000, 0b00100, 0b00010]),
    ('>', [0b01000, 0b00100, 0b00010, 0b00001, 0b00010, 0b00100, 0b01000]),
    ('…', [0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b00000, 0b10101]),
    ('×', [0b00000, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b00000]),
];

/// Glyph rows, top first, five bits each (the high bit leftmost).
pub fn glyphs() -> &'static JsMap<String, Vec<f64>> {
    static ALL: OnceLock<JsMap<String, Vec<f64>>> = OnceLock::new();
    ALL.get_or_init(|| GLYPH_ROWS.iter().map(|(c, rows)| (c.to_string(), rows.iter().map(|r| f64::from(*r)).collect())).collect())
}

/// The rows drawn for a UTF-16 unit of the text: '?' for one the font doesn't have.
pub(crate) fn glyph(unit: u16) -> &'static [u8; 7] {
    let of = |u: u32| GLYPH_ROWS.iter().find(|g| g.0 as u32 == u).map(|g| &g.1);
    of(u32::from(unit)).or_else(|| of(0x3f)).unwrap_or(&[0; 7])
}

/// Glyph width plus spacing, in font pixels.
pub const ADVANCE: f64 = 6.0;

pub const TEXT_HEIGHT: f64 = 7.0;

/// The text drawn for `s`: upper-cased, which can lengthen it ('ß' is drawn as 'SS').
pub fn drawn_text(s: &str) -> String {
    to_upper_case(s)
}

/// The width in image pixels of `s` at `scale`, as it is drawn (upper-cased).
pub fn text_width(s: &str, scale: f64) -> f64 {
    js_max(0.0, len_utf16(&drawn_text(s)) as f64 * ADVANCE - 1.0) * scale
}

// ------------------------------------------------------------------ outline fonts

/// An outline command in font units, y up. Contours start with M and close back to it.
#[derive(Clone)]
pub enum OutlineCmd {
    M { x: f64, y: f64 },
    L { x: f64, y: f64 },
    Q { cx: f64, cy: f64, x: f64, y: f64 },
    C { c1x: f64, c1y: f64, c2x: f64, c2y: f64, x: f64, y: f64 },
}

impl OutlineCmd {
    fn end_y(&self) -> f64 {
        match self {
            OutlineCmd::M { y, .. } | OutlineCmd::L { y, .. } | OutlineCmd::Q { y, .. } | OutlineCmd::C { y, .. } => *y,
        }
    }
}

/// A glyph's outline, and what reading it took, in points, charstring steps and commands (see MAX_TEXT_WORK).
struct Glyph {
    cmds: Vec<OutlineCmd>,
    cost: usize,
}

/// A font read from a TrueType or OpenType file.
pub struct OutlineFont {
    pub units_per_em: f64,
    pub ascender: f64,
    pub descender: f64,
    /// Height of the capital letters in font units (OS/2 sCapHeight, or the top of 'H').
    pub cap_height: f64,
    r: Reader,
    map: CharMap,
    glyph_count: u32,
    hmtx: i64,
    metrics: u32,
    outlines: Outlines,
    /// The glyphs read, and how many commands they have in all.
    kept: Mutex<(HashMap<u32, Arc<Glyph>>, usize)>,
}

enum CharMap {
    /// Format 12: where its groups start and how many there are.
    Groups(i64, i64),
    /// Format 4: where its segments' ends start and how many there are.
    Segments(i64, i64),
}

enum Outlines {
    Glyf { loca: i64, glyf: i64, long: bool },
    Cff(Cff),
}

/// A font's bytes. A read past the end refuses the font.
struct Reader(Arc<[u8]>);

type Got<T> = Result<T, SohError>;

fn bad<T>(why: impl std::fmt::Display) -> Got<T> {
    Err(SohError::new(format!("this font can't be read: {why}")))
}

impl Reader {
    fn bytes<const N: usize>(&self, o: i64) -> Got<[u8; N]> {
        let found = usize::try_from(o).ok().and_then(|o| self.0.get(o..o.checked_add(N)?)).and_then(|b| b.try_into().ok());
        found.map_or_else(|| bad("it is damaged or truncated"), Ok)
    }
    fn u8(&self, o: i64) -> Got<i64> {
        Ok(self.bytes::<1>(o)?[0].into())
    }
    fn i8(&self, o: i64) -> Got<i64> {
        Ok((self.bytes::<1>(o)?[0] as i8).into())
    }
    fn u16(&self, o: i64) -> Got<i64> {
        self.bytes(o).map(|b| u16::from_be_bytes(b).into())
    }
    fn i16(&self, o: i64) -> Got<i64> {
        self.bytes(o).map(|b| i16::from_be_bytes(b).into())
    }
    fn u32(&self, o: i64) -> Got<i64> {
        self.bytes(o).map(|b| u32::from_be_bytes(b).into())
    }
    fn i32(&self, o: i64) -> Got<i64> {
        self.bytes(o).map(|b| i32::from_be_bytes(b).into())
    }
    fn tag(&self, o: i64) -> Got<String> {
        Ok(self.bytes::<4>(o)?.map(char::from).iter().collect())
    }
    fn len(&self) -> i64 {
        self.0.len() as i64
    }
}

/// At most this many outline commands in one glyph, and this many components in one composite glyph, all levels.
const MAX_GLYPH_CMDS: usize = 100_000;
const MAX_COMPONENTS: usize = 256;
/// At most this many levels of component in a composite glyph (of 446 TrueType fonts measured, none's maxp says over 4).
const MAX_COMPONENT_DEPTH: usize = 8;
/// At most this many charstring operators and numbers run for one CFF glyph, its subroutines included.
const MAX_CHARSTRING_OPS: usize = 100_000;
/// At most this many levels of subroutine in a CFF glyph. Adobe TN 5177 (Appendix B) allows 10, but real fonts nest
/// deeper: FreeType takes 16 (CF2_MAX_SUBR in its src/psaux/psfont.h, which names one).
const MAX_SUBR_LEVELS: usize = 16;
/// At most this many font dicts in a CID-keyed font (FDSelect's indices are one byte).
const MAX_FONT_DICTS: i64 = 256;
/// At most this many outline commands kept in memory for one font (beyond it, glyphs are read again). The most any of
/// 1282 Windows fonts holds for all of ASCII is 38,703.
const MAX_CACHED_CMDS: usize = 1_000_000;
/// At most this many characters (UTF-16 units) in one piece of text.
const MAX_TEXT_CHARS: usize = 10_000;
/// At most this much outline in one piece of text: its glyphs' commands, and what reading each different one took. 63
/// characters take at most 31,616 commands in 1282 Windows fonts measured, a sixtieth of it; two million charstring steps
/// are read in 0.1 s.
const MAX_TEXT_WORK: usize = 2_000_000;

/// `text` quoted for an error: at most its first 40 UTF-16 units, and no half of a surrogate pair.
pub fn excerpt(text: &str) -> String {
    if len_utf16(text) <= 40 {
        return format!("\"{text}\"");
    }
    let mut n = 0;
    let first: String = text.chars().take_while(|c| { n += c.len_utf16(); n <= 40 }).collect();
    format!("\"{first}…\"")
}

fn too_detailed<T>() -> Got<T> {
    Err(SohError::new("text or a shape with this much detail can't be drawn; use a smaller size, less text or a font with simpler glyphs"))
}

/// A TrueType or CFF-based OpenType font (a .ttf, .otf, or the first font of a .ttc collection). Refuses anything else,
/// such as WOFF, CFF2 or a bitmap-only font.
pub fn parse_font(bytes: &Arc<[u8]>) -> Result<OutlineFont, SohError> {
    if bytes.len() < 12 {
        return bad("it is not a font file");
    }
    let r = Reader(bytes.clone());
    let base = if r.tag(0)? == "ttcf" { r.u32(12)? } else { 0 };
    let sig = r.tag(base)?;
    if r.u32(base)? != 0x0001_0000 && sig != "OTTO" && sig != "true" {
        return bad(if sig == "wOFF" || sig == "wOF2" { "WOFF is a web wrapper; use the .ttf or .otf" } else { "it is not a TrueType or OpenType font" });
    }
    let mut tables: HashMap<String, (i64, i64)> = HashMap::new();
    for i in 0..r.u16(base + 4)? {
        let e = base + 12 + 16 * i;
        let (off, len) = (r.u32(e + 8)?, r.u32(e + 12)?);
        if off + len > r.len() {
            return bad(format!("its {} table runs past the end of the file", r.tag(e)?));
        }
        tables.insert(r.tag(e)?, (off, len));
    }
    let need = |t: &str| tables.get(t).map_or_else(|| bad(format!("it has no {t} table")), |t| Ok(t.0));
    let (head, hhea, hmtx, maxp, cmap) = (need("head")?, need("hhea")?, need("hmtx")?, need("maxp")?, need("cmap")?);
    let em = r.u16(head + 18)?;
    if em < 16 {
        return bad("its unitsPerEm is not valid");
    }
    let (glyph_count, metrics) = (r.u16(maxp + 4)? as u32, r.u16(hhea + 34)? as u32);
    if metrics < 1 {
        return bad("its hhea table has no metrics");
    }

    // cmap: a Unicode format 12 subtable first (all planes), else a Unicode format 4 one (the BMP).
    let (mut f12, mut f4) = (None, None);
    for i in 0..r.u16(cmap + 2)? {
        let e = cmap + 4 + 8 * i;
        let off = cmap + r.u32(e + 4)?;
        let (pid, eid, fmt) = (r.u16(e)?, r.u16(e + 2)?, r.u16(off)?);
        if pid == 0 || (pid == 3 && (eid == 1 || eid == 10)) {
            match fmt {
                12 => { f12.get_or_insert(off); }
                4 => { f4.get_or_insert(off); }
                _ => {}
            }
        }
    }
    let map = if let Some(o) = f12 {
        let (length, groups) = (r.u32(o + 4)?, r.u32(o + 12)?);
        if groups * 12 > length - 16 || o + 16 + 12 * groups > r.len() {
            return bad(format!("its character map claims {groups} groups, more than its data holds"));
        }
        CharMap::Groups(o + 16, groups)
    } else if let Some(o) = f4 {
        CharMap::Segments(o + 14, r.u16(o + 6)? >> 1)
    } else {
        return bad("it has no Unicode character map");
    };
    let outlines = if tables.contains_key("glyf") {
        Outlines::Glyf { loca: need("loca")?, glyf: need("glyf")?, long: r.i16(head + 50)? == 1 }
    } else if tables.contains_key("CFF ") {
        Outlines::Cff(Cff::new(&r, need("CFF ")?)?)
    } else {
        return bad("it has neither glyf nor CFF outlines (CFF2 and bitmap-only fonts are not supported)");
    };
    let os2 = tables.get("OS/2").copied();
    let units_per_em = em as f64;
    let mut f = OutlineFont { units_per_em, ascender: units_per_em, descender: 0.0, cap_height: 0.0, r, map, glyph_count, hmtx, metrics, outlines, kept: Mutex::default() };

    // The line's height: hhea's, unless it can't be right (a descender above the baseline, no ascender, or next to no
    // height: 0 and 0 in 13 of 1282 Windows fonts measured); then OS/2's typographic one, its win one, and last the ink.
    let r = &f.r;
    for k in 0..4 {
        let (a, d) = match (k, os2) {
            (0, _) => (r.i16(hhea + 4)? as f64, r.i16(hhea + 6)? as f64),
            (1, Some((o, len))) if len >= 72 => (r.i16(o + 68)? as f64, r.i16(o + 70)? as f64),
            (2, Some((o, len))) if len >= 78 => (r.u16(o + 74)? as f64, -(r.u16(o + 76)? as f64)),
            (3, _) => f.ink_heights(),
            _ => (0.0, 0.0),
        };
        if a > 0.0 && d <= 0.0 && a - d >= units_per_em * 0.2 {
            (f.ascender, f.descender) = (a, d);
            break;
        }
    }
    // The cap height sizes the text, so one far from the em is not trusted: real fonts' are about 0.6-0.75 em. Outside
    // [0.2, 2] em it is measured from 'H' instead, and the result is held to that range.
    let mut cap = 0.0;
    if let Some((o, len)) = os2 {
        if len >= 90 && f.r.u16(o)? >= 2 {
            cap = f.r.i16(o + 88)? as f64;
        }
    }
    if !(cap >= units_per_em * 0.2 && cap <= units_per_em * 2.0) {
        let top = f.glyph(f.index_of(0x48)?)?.cmds.iter().fold(0.0, |t, c| js_max(t, c.end_y()));
        cap = if top > 0.0 { top } else { js_round(f.ascender * 0.7) };
        cap = js_min(units_per_em * 2.0, js_max(js_round(units_per_em * 0.2), cap));
    }
    f.cap_height = cap;
    Ok(f)
}

impl OutlineFont {
    /// The bytes it was read from, for a caller that takes a font as bytes (`FontChoice::Own`).
    pub fn bytes(&self) -> Arc<[u8]> {
        self.r.0.clone()
    }

    /// The glyph of a code point, 0 (.notdef) when it has none, or the font's map can't be read there.
    pub fn glyph_index(&self, code: u32) -> u32 {
        self.index_of(code).unwrap_or(0)
    }

    fn index_of(&self, code: u32) -> Got<u32> {
        let g = self.mapped(i64::from(code))?;
        Ok(if g < i64::from(self.glyph_count) { g as u32 } else { 0 })
    }

    fn mapped(&self, cp: i64) -> Got<i64> {
        let r = &self.r;
        match self.map {
            CharMap::Groups(at, groups) => {
                let (mut lo, mut hi) = (0, groups - 1);
                while lo <= hi {
                    let mid = (lo + hi) >> 1;
                    let g = at + 12 * mid;
                    if cp < r.u32(g)? {
                        hi = mid - 1;
                    } else if cp > r.u32(g + 4)? {
                        lo = mid + 1;
                    } else {
                        return Ok(r.u32(g + 8)? + cp - r.u32(g)?);
                    }
                }
                Ok(0)
            }
            CharMap::Segments(ends, segs) => {
                let starts = ends + 2 * segs + 2;
                let (deltas, ranges) = (starts + 2 * segs, starts + 4 * segs);
                if cp > 0xffff {
                    return Ok(0);
                }
                // The first segment whose end is at or past cp (segments are sorted by their ends).
                let (mut lo, mut hi) = (0, segs);
                while lo < hi {
                    let mid = (lo + hi) >> 1;
                    if cp > r.u16(ends + 2 * mid)? {
                        lo = mid + 1;
                    } else {
                        hi = mid;
                    }
                }
                if lo >= segs {
                    return Ok(0);
                }
                let start = r.u16(starts + 2 * lo)?;
                if cp < start {
                    return Ok(0);
                }
                let (delta, ro) = (r.i16(deltas + 2 * lo)?, r.u16(ranges + 2 * lo)?);
                if ro == 0 {
                    return Ok((cp + delta) & 0xffff);
                }
                let g = r.u16(ranges + 2 * lo + ro + 2 * (cp - start))?;
                Ok(if g == 0 { 0 } else { (g + delta) & 0xffff })
            }
        }
    }

    /// How far a glyph moves the pen, in font units; 0 where the font can't be read there.
    pub fn advance(&self, glyph: u32) -> f64 {
        self.advance_of(glyph).unwrap_or(0.0)
    }

    fn advance_of(&self, glyph: u32) -> Got<f64> {
        Ok(self.r.u16(self.hmtx + 4 * i64::from(glyph.min(self.metrics - 1)))? as f64)
    }

    /// A glyph's outline, in font units, y up.
    pub fn outline(&self, glyph: u32) -> Result<Vec<OutlineCmd>, SohError> {
        Ok(self.glyph(glyph)?.cmds.clone())
    }

    fn glyph(&self, g: u32) -> Got<Arc<Glyph>> {
        let mut kept = self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(c) = kept.0.get(&g) {
            return Ok(c.clone());
        }
        let c = Arc::new(match &self.outlines {
            Outlines::Glyf { loca, glyf, long } => {
                let mut read = GlyfRead { r: &self.r, loca: *loca, glyf: *glyf, long: *long, count: self.glyph_count, components: 0, work: 0, path: vec![] };
                let cmds = read.glyph(i64::from(g), 0)?;
                Glyph { cmds, cost: read.work + read.components + 1 }
            }
            Outlines::Cff(cff) => cff.glyph(&self.r, i64::from(g))?,
        });
        kept.1 += c.cmds.len();
        if kept.1 > MAX_CACHED_CMDS {
            kept.0.clear();
            kept.1 = c.cmds.len();
        }
        kept.0.insert(g, c.clone());
        Ok(c)
    }

    /// How far the ASCII letters and digits that can be read go above and below the baseline.
    fn ink_heights(&self) -> (f64, f64) {
        let (mut top, mut bottom, mut work) = (0.0, 0.0, 0);
        for cp in (0x30..=0x39).chain(0x41..=0x5a).chain(0x61..=0x7a) {
            if work >= MAX_TEXT_WORK {
                break;
            }
            match self.index_of(cp).and_then(|g| if g == 0 { Ok(None) } else { self.glyph(g).map(Some) }) {
                Ok(None) => {}
                Ok(Some(g)) => {
                    work += g.cmds.len() + g.cost;
                    for c in &g.cmds {
                        top = js_max(top, c.end_y());
                        bottom = js_min(bottom, c.end_y());
                    }
                }
                Err(_) => work += MAX_CHARSTRING_OPS, // a glyph that can't be read is refused when it is lettered
            }
        }
        (top.ceil(), bottom.floor())
    }

    /// The glyph drawn for a character: the font's, or where it has none, its space for other white space (a tab, a line
    /// break) and none for a character with no look of its own. 0 when the font can't draw it.
    fn drawn(&self, c: char) -> Got<Option<u32>> {
        let g = self.index_of(c as u32)?;
        if g != 0 {
            return Ok(Some(g));
        }
        if in_ranges(c, &IGNORABLE) {
            return Ok(None);
        }
        if c.is_whitespace() { self.index_of(0x20).map(Some) } else { Ok(Some(0)) }
    }
}

/// TrueType glyph outlines from loca and glyf, composites included (their components moved and scaled). One budget for a
/// whole top-level glyph, so a composite listing itself (or a cycle) can't multiply the work.
struct GlyfRead<'a> {
    r: &'a Reader,
    loca: i64,
    glyf: i64,
    long: bool,
    count: u32,
    components: usize,
    work: usize,
    path: Vec<i64>,
}

impl GlyfRead<'_> {
    fn glyph(&mut self, g: i64, depth: usize) -> Got<Vec<OutlineCmd>> {
        let r = self.r;
        let top = self.path.first().copied().unwrap_or(g);
        if g >= i64::from(self.count) {
            return if depth > 0 { bad(format!("its glyph {top} has a component the font doesn't have")) } else { Ok(vec![]) };
        }
        if depth > MAX_COMPONENT_DEPTH {
            return bad(format!("its glyph {top} nests its components too deep"));
        }
        let (s, e) = if self.long { (r.u32(self.loca + 4 * g)?, r.u32(self.loca + 4 * g + 4)?) } else { (r.u16(self.loca + 2 * g)? * 2, r.u16(self.loca + 2 * g + 2)? * 2) };
        if e <= s {
            return Ok(vec![]);
        }
        let o = self.glyf + s;
        let nc = r.i16(o)?;
        if nc >= 0 {
            let out = simple_glyph(r, o, nc, e - s)?;
            self.work += 2 * out.len();
            return Ok(out);
        }
        if self.path.contains(&g) {
            return bad(format!("its glyph {g} is made of itself"));
        }
        self.path.push(g);
        let mut out: Vec<OutlineCmd> = Vec::new();
        let mut p = o + 10;
        loop {
            self.components += 1;
            if self.components > MAX_COMPONENTS {
                return bad(format!("its glyph {top} has more than {MAX_COMPONENTS} components"));
            }
            let (flags, gi) = (r.u16(p)?, r.u16(p + 2)?);
            p += 4;
            let (mut dx, mut dy);
            if flags & 1 != 0 {
                (dx, dy) = (r.i16(p)? as f64, r.i16(p + 2)? as f64);
                p += 4;
            } else {
                (dx, dy) = (r.i8(p)? as f64, r.i8(p + 1)? as f64);
                p += 2;
            }
            if flags & 2 == 0 {
                (dx, dy) = (0.0, 0.0); // matched points (rare): placed unmoved
            }
            let f2 = |q: i64| r.i16(q).map(|v| v as f64 / 16384.0);
            let (mut a, mut b, mut c, mut d) = (1.0, 0.0, 0.0, 1.0);
            if flags & 8 != 0 {
                (a, d) = (f2(p)?, f2(p)?);
                p += 2;
            } else if flags & 0x40 != 0 {
                (a, d) = (f2(p)?, f2(p + 2)?);
                p += 4;
            } else if flags & 0x80 != 0 {
                (a, b, c, d) = (f2(p)?, f2(p + 2)?, f2(p + 4)?, f2(p + 6)?);
                p += 8;
            }
            let tx = |x: f64, y: f64| (a * x + c * y + dx, b * x + d * y + dy);
            for k in self.glyph(gi, depth + 1)? {
                out.push(match k {
                    OutlineCmd::M { x, y } => { let (x, y) = tx(x, y); OutlineCmd::M { x, y } }
                    OutlineCmd::L { x, y } => { let (x, y) = tx(x, y); OutlineCmd::L { x, y } }
                    OutlineCmd::Q { cx, cy, x, y } => { let ((cx, cy), (x, y)) = (tx(cx, cy), tx(x, y)); OutlineCmd::Q { cx, cy, x, y } }
                    OutlineCmd::C { c1x, c1y, c2x, c2y, x, y } => { let ((c1x, c1y), (c2x, c2y), (x, y)) = (tx(c1x, c1y), tx(c2x, c2y), tx(x, y)); OutlineCmd::C { c1x, c1y, c2x, c2y, x, y } }
                });
            }
            if out.len() > MAX_GLYPH_CMDS {
                return bad(format!("its glyph {top} has more than {MAX_GLYPH_CMDS} points"));
            }
            if flags & 0x20 == 0 {
                break;
            }
        }
        self.path.pop();
        self.work += out.len();
        Ok(out)
    }
}

/// A TrueType simple glyph's contours: on-curve points joined by lines, off-curve ones as quadratic controls.
fn simple_glyph(r: &Reader, o: i64, nc: i64, len: i64) -> Got<Vec<OutlineCmd>> {
    // Each contour's end index takes 2 bytes, and every 256 points at least 2 flag bytes (a flag and its repeat count).
    if 10 + 2 * nc + 2 > len {
        return bad(format!("a glyph claims {nc} contours, more than its data holds"));
    }
    let mut ends: Vec<i64> = Vec::new();
    for i in 0..nc {
        let e = r.u16(o + 10 + 2 * i)?;
        // Each contour ends past the one before: the last end is then the greatest, and gives the number of points.
        if ends.last().is_some_and(|l| e <= *l) {
            return bad(format!("a glyph's contour {} ends at point {e}, not past the one before", i + 1));
        }
        ends.push(e);
    }
    let np = ends.last().map_or(0, |e| e + 1);
    if np > len * 128 {
        return bad(format!("a glyph claims {np} points, more than its data holds"));
    }
    let mut p = o + 10 + 2 * nc;
    p += 2 + r.u16(p)?; // the hinting instructions
    let mut flags: Vec<i64> = Vec::new();
    while (flags.len() as i64) < np {
        let f = r.u8(p)?;
        p += 1;
        flags.push(f);
        if f & 8 != 0 {
            let more = r.u8(p)?;
            p += 1;
            flags.extend((0..more).map(|_| f));
        }
    }
    if flags.len() as i64 > np {
        return bad(format!("a glyph of {np} points has flags for {}", flags.len()));
    }
    let mut coords = |short: i64, same: i64| -> Got<Vec<f64>> {
        let mut v = 0;
        flags
            .iter()
            .map(|f| {
                if f & short != 0 {
                    let d = r.u8(p)?;
                    p += 1;
                    v += if f & same != 0 { d } else { -d };
                } else if f & same == 0 {
                    v += r.i16(p)?;
                    p += 2;
                }
                Ok(v as f64)
            })
            .collect()
    };
    let (xs, ys) = (coords(2, 16)?, coords(4, 32)?);
    // No cap on the commands is needed: each point makes at most one and each contour one more, and the checks above hold
    // them to 65536 points in 32767 contours (98303 commands, under MAX_GLYPH_CMDS).
    let mut out: Vec<OutlineCmd> = Vec::new();
    let mut s = 0;
    for e in ends {
        let e = e as usize + 1;
        let n = e - s;
        let at = |i: usize| (xs[s + i % n], ys[s + i % n], flags[s + i % n] & 1 != 0);
        // Start on an on-curve point, or between two off-curve ones when the contour has none.
        let k = (0..n).find(|i| at(*i).2);
        let ((a, b, _), (c, d, _)) = (at(0), at(1));
        let start = k.map_or(((a + c) / 2.0, (b + d) / 2.0), |k| (at(k).0, at(k).1));
        let (from, count) = k.map_or((1, n), |k| (k + 1, n - 1));
        out.push(OutlineCmd::M { x: start.0, y: start.1 });
        let mut ctrl: Option<(f64, f64)> = None;
        let to = |ctrl: Option<(f64, f64)>, x: f64, y: f64| ctrl.map_or(OutlineCmd::L { x, y }, |(cx, cy)| OutlineCmd::Q { cx, cy, x, y });
        for i in 0..count {
            let (x, y, on) = at(from + i);
            if on {
                out.push(to(ctrl.take(), x, y));
            } else {
                if let Some((cx, cy)) = ctrl {
                    out.push(OutlineCmd::Q { cx, cy, x: (cx + x) / 2.0, y: (cy + y) / 2.0 });
                }
                ctrl = Some((x, y));
            }
        }
        out.push(to(ctrl, start.0, start.1));
        s = e;
    }
    Ok(out)
}

/// A CFF table's glyph outlines (Type 2 charstrings), CID-keyed fonts included.
struct Cff {
    char_strings: Index,
    gsubrs: Index,
    subrs: LocalSubrs,
}

enum LocalSubrs {
    /// One set for every glyph.
    All(Option<Index>),
    /// FDArray's, one a font dict, by FDSelect: where it is, its format, and its count of ranges.
    ByDict(Vec<Option<Index>>, i64, i64, i64),
}

#[derive(Clone, Copy)]
struct Index {
    count: i64,
    size: i64,
    offs: i64,
    data: i64,
    end: i64,
}

impl Index {
    fn read(r: &Reader, o: i64) -> Got<Index> {
        let count = r.u16(o)?;
        if count == 0 {
            return Ok(Index { count, size: 1, offs: 0, data: 0, end: o + 2 });
        }
        let (size, offs) = (r.u8(o + 2)?, o + 3);
        if !(1..=4).contains(&size) {
            return bad("its CFF table has an index with offsets of no valid size");
        }
        let mut i = Index { count, size, offs, data: offs + (count + 1) * size - 1, end: 0 };
        i.end = i.data + i.off(r, count)?;
        Ok(i)
    }

    fn off(&self, r: &Reader, i: i64) -> Got<i64> {
        (0..self.size).try_fold(0, |v, k| Ok(v * 256 + r.u8(self.offs + i * self.size + k)?))
    }

    fn at(&self, r: &Reader, i: i64) -> Got<(i64, i64)> {
        if self.count == 0 { Ok((0, 0)) } else { Ok((self.data + self.off(r, i)?, self.data + self.off(r, i + 1)?)) }
    }

    fn bias(i: Option<&Index>) -> f64 {
        i.map_or(0.0, |x| if x.count < 1240 { 107.0 } else if x.count < 33900 { 1131.0 } else { 32768.0 })
    }
}

/// A number of a dict or charstring whose first byte is `b0` (32 to 254), and where the next thing starts.
fn small_number(r: &Reader, b0: i64, p: i64) -> Got<(i64, i64)> {
    Ok(match b0 {
        ..=246 => (b0 - 139, p + 1),
        247..=250 => ((b0 - 247) * 256 + r.u8(p + 1)? + 108, p + 2),
        _ => (-(b0 - 251) * 256 - r.u8(p + 1)? - 108, p + 2),
    })
}

type Dict = HashMap<i64, Vec<i64>>;

/// Every dict read is paid for from `budget`, so dicts that overlap can't multiply the work.
fn read_dict(r: &Reader, budget: &mut i64, (s, e): (i64, i64), what: &str) -> Got<Dict> {
    let mut m = Dict::new();
    if e > s {
        *budget -= e - s;
        if *budget < 0 {
            return bad(format!("its {what}s claim more data than the file holds (they overlap)"));
        }
    }
    let mut ops: Vec<i64> = Vec::new();
    let mut p = s;
    while p < e {
        let b0 = r.u8(p)?;
        match b0 {
            0..=21 => {
                let mut op = b0;
                p += 1;
                if b0 == 12 {
                    op = 1200 + r.u8(p)?;
                    p += 1;
                }
                m.insert(op, std::mem::take(&mut ops));
            }
            28 => {
                ops.push(r.i16(p + 1)?);
                p += 3;
            }
            29 => {
                ops.push(r.i32(p + 1)?);
                p += 5;
            }
            30 => {
                // a real number, in nibbles; no value here needs one
                p += 1;
                while p < e {
                    let b = r.u8(p)?;
                    p += 1;
                    if b & 15 == 15 || b >> 4 == 15 {
                        break;
                    }
                }
                ops.push(0);
            }
            32..=254 => {
                let (v, next) = small_number(r, b0, p)?;
                ops.push(v);
                p = next;
            }
            _ => p += 1,
        }
    }
    Ok(m)
}

impl Cff {
    fn new(r: &Reader, cff: i64) -> Got<Cff> {
        let mut budget = 4 * r.len();
        let names = Index::read(r, cff + r.u8(cff + 2)?)?;
        let tops = Index::read(r, names.end)?;
        let strings = Index::read(r, tops.end)?;
        let gsubrs = Index::read(r, strings.end)?;
        let top = read_dict(r, &mut budget, tops.at(r, 0)?, "top dict")?;
        fn first(d: &Dict, op: i64) -> Option<i64> {
            d.get(&op)?.first().copied()
        }
        let Some(cs) = first(&top, 17) else { return bad("its CFF table has no CharStrings") };
        let char_strings = Index::read(r, cff + cs)?;
        let private = |pd: Option<&Vec<i64>>, budget: &mut i64| -> Got<Option<Index>> {
            let Some([size, off, ..]) = pd.map(Vec::as_slice) else { return Ok(None) };
            if !(*size >= 0 && *off >= 0 && cff + off + size <= r.len()) {
                return bad(format!("its Private dict ({size} bytes at {off}) runs past the end of the file"));
            }
            let s = first(&read_dict(r, budget, (cff + off, cff + off + size), "Private dict")?, 19).filter(|s| *s != 0);
            s.map(|s| Index::read(r, cff + off + s)).transpose()
        };
        let subrs = if top.contains_key(&1236) && top.contains_key(&1237) {
            // CID-keyed: FDArray and FDSelect, each font dict with its own subrs
            let missing = || SohError::new("this font can't be read: it is damaged or truncated");
            let fd_array = Index::read(r, cff + first(&top, 1236).ok_or_else(missing)?)?;
            if fd_array.count > MAX_FONT_DICTS {
                return bad(format!("it has {} font dicts, more than {MAX_FONT_DICTS}", fd_array.count));
            }
            let mut dicts = Vec::new();
            for i in 0..fd_array.count {
                let d = read_dict(r, &mut budget, fd_array.at(r, i)?, "font dict")?;
                dicts.push(private(d.get(&18), &mut budget)?);
            }
            let fs = cff + first(&top, 1237).ok_or_else(missing)?;
            let fmt = r.u8(fs)?;
            if fmt != 0 && fmt != 3 {
                return bad(format!("its FDSelect is format {fmt}"));
            }
            // Format 3: ranges of glyphs in increasing order, each from its first glyph to the next range's.
            let nr = if fmt == 3 { r.u16(fs + 1)? } else { 0 };
            for i in 0..nr {
                if r.u16(fs + 6 + 3 * i)? <= r.u16(fs + 3 + 3 * i)? {
                    return bad("its FDSelect ranges are out of order");
                }
            }
            LocalSubrs::ByDict(dicts, fs, fmt, nr)
        } else {
            LocalSubrs::All(private(top.get(&18), &mut budget)?)
        };
        Ok(Cff { char_strings, gsubrs, subrs })
    }

    fn subrs_for(&self, r: &Reader, g: i64) -> Got<Option<Index>> {
        let (dicts, fs, nr) = match &self.subrs {
            LocalSubrs::All(s) => return Ok(*s),
            LocalSubrs::ByDict(dicts, fs, 0, _) => return Ok(dicts.get(r.u8(fs + 1 + g)? as usize).copied().flatten()),
            LocalSubrs::ByDict(dicts, fs, _, nr) => (dicts, *fs, *nr),
        };
        let first = |i: i64| r.u16(fs + 3 + 3 * i);
        let (mut lo, mut hi) = (0, nr); // the first range starting past g
        while lo < hi {
            let mid = (lo + hi) >> 1;
            if first(mid)? <= g {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        if lo > 0 && g < first(lo)? { Ok(dicts.get(r.u8(fs + 5 + 3 * (lo - 1))? as usize).copied().flatten()) } else { Ok(None) }
    }

    fn glyph(&self, r: &Reader, g: i64) -> Got<Glyph> {
        if g >= self.char_strings.count {
            return Ok(Glyph { cmds: vec![], cost: 0 });
        }
        let mut run = Charstring { r, g, lsubrs: self.subrs_for(r, g)?, gsubrs: self.gsubrs, st: vec![], out: vec![], x: 0.0, y: 0.0, sx: 0.0, sy: 0.0, stems: 0, open: false, have_width: false, done: false, depth: 0, steps: 0 };
        let at = self.char_strings.at(r, g)?;
        run.run(at)?;
        run.close();
        let cost = run.steps + run.out.len() + 1;
        Ok(Glyph { cmds: run.out, cost })
    }
}

/// A Type 2 charstring at work.
struct Charstring<'a> {
    r: &'a Reader,
    g: i64,
    lsubrs: Option<Index>,
    gsubrs: Index,
    st: Vec<f64>,
    out: Vec<OutlineCmd>,
    x: f64,
    y: f64,
    sx: f64,
    sy: f64,
    stems: i64,
    open: bool,
    have_width: bool,
    done: bool,
    depth: usize,
    steps: usize,
}

impl Charstring<'_> {
    fn close(&mut self) {
        if self.open && (self.x != self.sx || self.y != self.sy) {
            self.out.push(OutlineCmd::L { x: self.sx, y: self.sy });
        }
        self.open = false;
    }

    fn go(&mut self, dx: f64, dy: f64) {
        self.close();
        self.x += dx;
        self.y += dy;
        (self.sx, self.sy, self.open) = (self.x, self.y, true);
        self.out.push(OutlineCmd::M { x: self.x, y: self.y });
    }

    fn line(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
        self.out.push(OutlineCmd::L { x: self.x, y: self.y });
    }

    fn curve(&mut self, [a, b, c, d, e, f]: [f64; 6]) {
        let (c1x, c1y) = (self.x + a, self.y + b);
        let (c2x, c2y) = (c1x + c, c1y + d);
        self.x = c2x + e;
        self.y = c2y + f;
        self.out.push(OutlineCmd::C { c1x, c1y, c2x, c2y, x: self.x, y: self.y });
    }

    /// The first stack-clearing operator may carry the glyph's width first: an extra argument (hmtx has the width).
    fn width(&mut self, args: usize) {
        if !self.have_width && self.st.len() > args && (self.st.len() - args) % 2 == 1 {
            self.st.remove(0);
        }
        self.have_width = true;
    }

    /// Refuses an operator whose operands (its width taken off) don't make what it draws.
    fn operands(&self, ok: bool) -> Got<()> {
        if ok { Ok(()) } else { bad(format!("its glyph {} has an operator with missing operands", self.g)) }
    }

    fn run(&mut self, (s, e): (i64, i64)) -> Got<()> {
        // One budget for all the operators and numbers run keeps a subroutine called many times over from multiplying the work.
        let r = self.r;
        self.depth += 1;
        if self.depth > MAX_SUBR_LEVELS + 1 {
            return bad("a charstring nests its subroutines too deep");
        }
        let mut p = s;
        while p < e && !self.done {
            self.steps += 1;
            if self.steps > MAX_CHARSTRING_OPS || self.out.len() > MAX_GLYPH_CMDS {
                return bad(format!("its glyph {} runs more than {MAX_CHARSTRING_OPS} charstring steps", self.g));
            }
            let b0 = r.u8(p)?;
            if b0 >= 32 || b0 == 28 {
                let v;
                (v, p) = match b0 {
                    28 => (r.i16(p + 1)? as f64, p + 3),
                    255 => (r.i32(p + 1)? as f64 / 65536.0, p + 5),
                    _ => small_number(r, b0, p).map(|(v, p)| (v as f64, p))?,
                };
                self.st.push(v);
                continue;
            }
            p += 1;
            match b0 {
                1 | 3 | 18 | 23 | 19 | 20 => {
                    self.width(0);
                    let n = self.st.len();
                    let mask = b0 == 19 || b0 == 20;
                    self.operands((mask || n >= 2) && n.is_multiple_of(2))?;
                    self.stems += (n >> 1) as i64;
                    if mask {
                        p += (self.stems + 7) >> 3;
                    }
                }
                21 => {
                    self.width(2);
                    self.operands(self.st.len() >= 2)?;
                    self.go(self.st[0], self.st[1]);
                }
                22 | 4 => {
                    self.width(1);
                    self.operands(!self.st.is_empty())?;
                    if b0 == 22 { self.go(self.st[0], 0.0) } else { self.go(0.0, self.st[0]) }
                }
                10 | 29 => {
                    let Some(k) = self.st.pop() else { return self.operands(false) };
                    let sub = if b0 == 10 { self.lsubrs } else { Some(self.gsubrs) };
                    let k = k + Index::bias(sub.as_ref());
                    let Some(sub) = sub.filter(|s| k >= 0.0 && k < s.count as f64) else { return bad(format!("its glyph {} calls a subroutine the font doesn't have", self.g)) };
                    self.run(sub.at(r, k as i64)?)?;
                    continue;
                }
                11 => break,
                14 => {
                    self.width(0);
                    self.close();
                    self.done = true;
                    continue;
                }
                12 => {
                    let op = r.u8(p)?;
                    p += 1;
                    self.flex(op)?;
                }
                5..=8 | 24..=27 | 30 | 31 => self.path(b0)?,
                _ => {}
            }
            self.st.clear();
        }
        self.depth -= 1;
        Ok(())
    }

    /// The operators that draw lines and curves.
    fn path(&mut self, b0: i64) -> Got<()> {
        let a = std::mem::take(&mut self.st);
        let n = a.len();
        let six = |i: usize| [a[i], a[i + 1], a[i + 2], a[i + 3], a[i + 4], a[i + 5]];
        let mut i = 0;
        match b0 {
            5 => {
                self.operands(n >= 2 && n.is_multiple_of(2))?;
                a.as_chunks::<2>().0.iter().for_each(|[x, y]| self.line(*x, *y));
            }
            6 | 7 => {
                self.operands(n >= 1)?;
                for (k, v) in a.iter().enumerate() {
                    if (k % 2 == 0) == (b0 == 6) { self.line(*v, 0.0) } else { self.line(0.0, *v) }
                }
            }
            8 => {
                self.operands(n >= 6 && n.is_multiple_of(6))?;
                a.as_chunks::<6>().0.iter().for_each(|c| self.curve(*c));
            }
            24 => {
                self.operands(n >= 8 && n % 6 == 2)?;
                while i + 7 < n {
                    self.curve(six(i));
                    i += 6;
                }
                self.line(a[i], a[i + 1]);
            }
            25 => {
                self.operands(n >= 8 && n.is_multiple_of(2))?;
                while i + 7 < n {
                    self.line(a[i], a[i + 1]);
                    i += 2;
                }
                self.curve(six(i));
            }
            26 | 27 => {
                self.operands(n >= 4 && n % 4 <= 1)?;
                let mut d1 = 0.0;
                if !n.is_multiple_of(2) {
                    d1 = a[0];
                    i = 1;
                }
                while i + 3 < n {
                    self.curve(if b0 == 26 { [d1, a[i], a[i + 1], a[i + 2], 0.0, a[i + 3]] } else { [a[i], d1, a[i + 1], a[i + 2], a[i + 3], 0.0] });
                    d1 = 0.0;
                    i += 4;
                }
            }
            _ => {
                self.operands(n >= 4 && n % 4 <= 1)?;
                let mut h = b0 == 31;
                while i + 3 < n {
                    let last = if i + 5 == n { a[i + 4] } else { 0.0 };
                    self.curve(if h { [a[i], 0.0, a[i + 1], a[i + 2], last, a[i + 3]] } else { [0.0, a[i], a[i + 1], a[i + 2], a[i + 3], last] });
                    h = !h;
                    i += 4;
                }
            }
        }
        Ok(())
    }

    /// The two-byte operators: the four flexes draw, and the rest are passed over.
    fn flex(&mut self, op: i64) -> Got<()> {
        let a = std::mem::take(&mut self.st);
        self.operands(a.len() >= match op { 35 => 13, 34 => 7, 36 => 9, 37 => 11, _ => 0 })?;
        match op {
            35 => {
                self.curve([a[0], a[1], a[2], a[3], a[4], a[5]]);
                self.curve([a[6], a[7], a[8], a[9], a[10], a[11]]);
            }
            34 => {
                self.curve([a[0], 0.0, a[1], a[2], a[3], 0.0]);
                self.curve([a[4], 0.0, a[5], -a[2], a[6], 0.0]);
            }
            36 => {
                self.curve([a[0], a[1], a[2], a[3], a[4], 0.0]);
                self.curve([a[5], 0.0, a[6], a[7], a[8], -(a[1] + a[3] + a[7])]);
            }
            37 => {
                let (dx, dy) = (a[0] + a[2] + a[4] + a[6] + a[8], a[1] + a[3] + a[5] + a[7] + a[9]);
                let (x0, y0) = (self.x, self.y);
                self.curve([a[0], a[1], a[2], a[3], a[4], a[5]]);
                let (c1x, c1y, c2x, c2y) = (a[6], a[7], a[8], a[9]);
                if dx.abs() > dy.abs() {
                    self.curve([c1x, c1y, c2x, c2y, a[10], y0 - (self.y + c1y + c2y)]);
                } else {
                    self.curve([c1x, c1y, c2x, c2y, x0 - (self.x + c1x + c2x), a[10]]);
                }
            }
            _ => {}
        }
        Ok(())
    }
}

// ------------------------------------------------------------------ filling

/// A coverage mask: w×h values 0-1, rows top first.
#[derive(Clone)]
pub struct Coverage {
    pub w: f64,
    pub h: f64,
    pub a: Vec<f32>,
}

/// A straight edge in pixels (y down), top end first, with its winding direction.
#[derive(Clone, Copy)]
pub struct Edge {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub dir: f64,
}

/// At most this many edges, and this many crossings of them with sub-scanlines, in one mask. In 1282 Windows fonts, 63
/// characters 24 px high make at most 46,086 edges and 308,465 crossings, and 6 characters 1024 px high 17,662 and
/// 1,158,528: both limits are over 20 times that.
const MAX_EDGES: usize = 1_000_000;
const MAX_CROSSINGS: f64 = 25_000_000.0;

/// The pen of `flatten`, and where the contour it is on started.
struct Pen<'a> {
    at: (f64, f64),
    start: (f64, f64),
    out: &'a mut Vec<Edge>,
}

impl Pen<'_> {
    fn seg(&mut self, (x1, y1): (f64, f64)) -> Got<()> {
        if self.out.len() >= MAX_EDGES {
            return too_detailed();
        }
        let (cx, cy) = self.at;
        if cy != y1 {
            self.out.push(if cy < y1 { Edge { x0: cx, y0: cy, x1, y1, dir: 1.0 } } else { Edge { x0: x1, y0: y1, x1: cx, y1: cy, dir: -1.0 } });
        }
        self.at = (x1, y1);
        Ok(())
    }
}

/// Appends the edges of `cmds` mapped by (x, y) → (ox + x·s, oy + y·sy), curves split to within about 0.1 px.
fn flatten(cmds: &[OutlineCmd], s: f64, ox: f64, oy: f64, out: &mut Vec<Edge>, sy: f64) -> Got<()> {
    let mut pen = Pen { at: (0.0, 0.0), start: (0.0, 0.0), out };
    let to = |x: f64, y: f64| (ox + x * s, oy + y * sy);
    for c in cmds {
        let (x0, y0) = pen.at;
        match *c {
            OutlineCmd::M { x, y } => {
                pen.seg(pen.start)?;
                pen.start = to(x, y);
                pen.at = pen.start;
            }
            OutlineCmd::L { x, y } => pen.seg(to(x, y))?,
            OutlineCmd::Q { cx, cy, x, y } => {
                let ((qx, qy), (ex, ey)) = (to(cx, cy), to(x, y));
                let n = js_max(1.0, js_min(64.0, (hypot2(x0 - 2.0 * qx + ex, y0 - 2.0 * qy + ey) / 0.4).sqrt().ceil()));
                for i in 1..=n as u32 {
                    let t = f64::from(i) / n;
                    let u = 1.0 - t;
                    pen.seg((u * u * x0 + 2.0 * u * t * qx + t * t * ex, u * u * y0 + 2.0 * u * t * qy + t * t * ey))?;
                }
            }
            OutlineCmd::C { c1x, c1y, c2x, c2y, x, y } => {
                let ((ax, ay), (bx, by), (ex, ey)) = (to(c1x, c1y), to(c2x, c2y), to(x, y));
                let dd = js_max(hypot2(x0 - 2.0 * ax + bx, y0 - 2.0 * ay + by), hypot2(ax - 2.0 * bx + ex, ay - 2.0 * by + ey));
                let n = js_max(1.0, js_min(96.0, ((dd * 3.0) / 0.4).sqrt().ceil()));
                for i in 1..=n as u32 {
                    let t = f64::from(i) / n;
                    let u = 1.0 - t;
                    let on = |p0: f64, p1: f64, p2: f64, p3: f64| u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3;
                    pen.seg((on(x0, ax, bx, ex), on(y0, ay, by, ey)))?;
                }
            }
        }
    }
    pen.seg(pen.start)
}

const SUB: usize = 16;
/// The most pixels one coverage mask may have: twice a 4096×4096 image.
pub const MAX_MASK_PX: f64 = 2.0 * 4096.0 * 4096.0;
/// At most this many rows in one coverage mask.
const MAX_MASK_ROWS: f64 = 4.0 * 4096.0;

/// Fills `edges` into rows `top` up to `bottom` of a coverage mask `w` wide: non-zero winding, exact horizontal coverage on
/// SUB sub-scanlines a pixel. Each sub-scanline visits only the edges that cross it, and their total is bounded.
fn fill_edges(edges: &[Edge], w: f64, top: f64, bottom: f64) -> Got<Coverage> {
    let rows = bottom - top;
    // A backstop (callers check their own limits first): a font whose metrics are wildly out of scale asks for this.
    if !(w * rows <= MAX_MASK_PX && rows <= MAX_MASK_ROWS) {
        return Err(SohError::new(format!("text this large ({}x{} pixels) can't be drawn; use a smaller size or shorter text", to_js_string(w), to_js_string(rows))));
    }
    let (wide, high) = (w as usize, rows as usize);
    let mut cov = Coverage { w, h: rows, a: vec![0.0; wide * high] };
    // The sub-scanlines each edge crosses, counted from the first row's: those with y0 <= (k + 0.5) / SUB < y1.
    const NONE: u32 = u32::MAX;
    let sub = SUB as f64;
    let (base, lines) = (top * sub, rows * sub);
    let (mut last, mut next) = (vec![0u32; edges.len()], vec![NONE; edges.len()]);
    let mut starting = vec![NONE; high * SUB];
    let mut crossings = 0.0;
    for (i, e) in edges.iter().enumerate() {
        let a = js_max(0.0, (e.y0 * sub - 0.5).ceil() - base);
        let b = js_min(lines, (e.y1 * sub - 0.5).ceil() - base);
        if !(a < b) {
            continue;
        }
        crossings += b - a;
        last[i] = b as u32;
        next[i] = std::mem::replace(&mut starting[a as usize], i as u32);
    }
    if crossings > MAX_CROSSINGS {
        return too_detailed();
    }
    let mut row = vec![0f32; wide + 1];
    let mut active: Vec<u32> = Vec::new();
    let (mut up, mut down): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    for py in 0..high {
        row.fill(0.0);
        let mut any = false;
        for sy in 0..SUB {
            let line = py * SUB + sy;
            active.retain(|i| last[*i as usize] as usize > line);
            let mut i = starting[line];
            while i != NONE {
                active.push(i);
                i = next[i as usize];
            }
            if active.len() < 2 {
                continue;
            }
            let y = top + py as f64 + (sy as f64 + 0.5) / sub;
            up.clear();
            down.clear();
            for i in &active {
                let e = &edges[*i as usize];
                let x = e.x0 + ((y - e.y0) * (e.x1 - e.x0)) / (e.y1 - e.y0);
                if e.dir > 0.0 { &mut up } else { &mut down }.push(x);
            }
            up.sort_unstable_by(f64::total_cmp);
            down.sort_unstable_by(f64::total_cmp);
            // Left to right through both, filling wherever the winding is not 0.
            let (mut wind, mut left, mut i, mut j) = (0, 0.0, 0, 0);
            while i < up.len() || j < down.len() {
                let is_up = j >= down.len() || (i < up.len() && up[i] <= down[j]);
                let x = if is_up { up[i] } else { down[j] };
                if is_up { i += 1 } else { j += 1 }
                if wind != 0 {
                    let (a, b) = (js_max(0.0, left), js_min(w, x));
                    if b > a {
                        any = true;
                        let (ia, ib) = (a.floor(), b.floor());
                        let mut add = |k: f64, v: f64| row[k as usize] = (f64::from(row[k as usize]) + v) as f32;
                        if ia == ib {
                            add(ia, b - a);
                        } else {
                            add(ia, ia + 1.0 - a);
                            for k in ia as u32 + 1..ib as u32 {
                                add(f64::from(k), 1.0);
                            }
                            if ib < w {
                                add(ib, b - ib);
                            }
                        }
                    }
                }
                wind += if is_up { 1 } else { -1 };
                left = x;
            }
        }
        if any {
            for (to, v) in cov.a[py * wide..(py + 1) * wide].iter_mut().zip(&row) {
                *to = js_min(1.0, f64::from(*v) / sub) as f32;
            }
        }
    }
    Ok(cov)
}

/// Fills paths given in pixels (x right, y down) into a w×h coverage mask: non-zero winding, antialiased.
pub fn fill_paths(cmds: &[OutlineCmd], w: f64, h: f64) -> Result<Coverage, SohError> {
    if ![w, h].iter().all(|x| x.is_finite() && x.trunc() == *x && *x >= 1.0) {
        return Err(SohError::new(format!("a mask is a whole number of pixels from 1 each way, not {}x{}", to_js_string(w), to_js_string(h))));
    }
    let mut edges = Vec::new();
    flatten(cmds, 1.0, 0.0, 0.0, &mut edges, 1.0)?;
    fill_edges(&edges, w, 0.0, h)
}

// ------------------------------------------------------------------ text

#[derive(Clone)]
pub struct LayoutTextResult {
    pub glyphs: Vec<LayoutTextResultGlyph>,
    pub width: f64,
}

#[derive(Clone)]
pub struct LayoutTextResultGlyph {
    pub g: f64,
    pub x: f64,
}

fn check_length(text: &str) -> Got<()> {
    let n = len_utf16(text);
    if n > MAX_TEXT_CHARS {
        return Err(SohError::new(format!("{} is {n} characters long, over {MAX_TEXT_CHARS}; use shorter text", excerpt(text))));
    }
    Ok(())
}

/// Where each glyph of `text` sits, in pixels from the start, at `em_px` an em with `track_em` ems (0 when left out)
/// between glyphs.
pub fn layout_text(font: &Arc<OutlineFont>, text: &str, em_px: f64, track_em: Option<f64>) -> Result<LayoutTextResult, SohError> {
    check_length(text)?;
    let s = em_px / font.units_per_em;
    let track = track_em.unwrap_or(0.0) * em_px;
    let gs: Vec<u32> = text.chars().filter_map(|c| font.drawn(c).transpose()).collect::<Got<_>>()?;
    let mut glyphs = Vec::with_capacity(gs.len());
    let mut x = 0.0;
    for (i, g) in gs.iter().enumerate() {
        glyphs.push(LayoutTextResultGlyph { g: f64::from(*g), x });
        x += font.advance_of(*g)? * s + if i < gs.len() - 1 { track } else { 0.0 };
    }
    Ok(LayoutTextResult { glyphs, width: x })
}

/// Names characters for an error: a few of them, quoted when they can be seen, with their code points.
fn named(all: &[char]) -> String {
    let each: Vec<String> = all
        .iter()
        .take(8)
        .map(|c| {
            let u = format!("U+{:04X}", *c as u32);
            if *c != ' ' && in_ranges(*c, &UNSEEN) { u } else { format!("\"{c}\" ({u})") }
        })
        .collect();
    each.join(", ") + &if all.len() > each.len() { format!(" and {} more", all.len() - each.len()) } else { String::new() }
}

/// The characters of `text`, each once, in the order they come.
fn distinct(text: &str) -> JsSet<char> {
    text.chars().collect()
}

/// Refuses `text` (a SohError naming the characters) when `font` has no glyph for some of it. A character that is blank by
/// design needs none: one with no look of its own, and white space in a font that has a space.
pub fn require_glyphs(font: &Arc<OutlineFont>, text: &str) -> Result<(), SohError> {
    check_length(text)?;
    let mut missing = Vec::new();
    for c in distinct(text).iter() {
        if font.drawn(*c)? == Some(0) {
            missing.push(*c);
        }
    }
    if missing.is_empty() {
        return Ok(());
    }
    Err(SohError::new(format!("the font has no glyph for {}; use a font that has, or other text", named(&missing))))
}

/// Text laid out and flattened to edges, not yet filled; see rasterise_text.
#[derive(Clone)]
pub struct TextEdges {
    pub edges: Vec<Edge>,
    /// The size of the box the metrics make.
    pub w: f64,
    pub h: f64,
    /// The rows (from, up to) and the span across that the edges are in, in that box: they can be outside it.
    pub top: f64,
    pub bottom: f64,
    pub x0: f64,
    pub x1: f64,
    pub baseline: f64,
    pub text_width: f64,
    /// Characters whose glyph may be too thin to leave ink, and where the first of each one's edges are (from, up to).
    pub thin: Vec<TextEdgesThin>,
}

#[derive(Clone)]
pub struct TextEdgesThin {
    pub c: String,
    pub from: f64,
    pub to: f64,
}

#[derive(Clone)]
pub struct TextEdgesOpts {
    pub em_px: f64,
    pub pad: Option<f64>,
    pub track_em: Option<f64>,
    /// A letter, digit, punctuation mark or symbol whose glyph is empty is refused by name.
    pub draws: Option<bool>,
}

/// Lays out and flattens `text` (see rasterise_text for its size).
pub fn text_edges(font: &Arc<OutlineFont>, text: &str, opts: &TextEdgesOpts) -> Result<TextEdges, SohError> {
    let pad = opts.pad.unwrap_or(0.0);
    let s = opts.em_px / font.units_per_em;
    let LayoutTextResult { glyphs, width } = layout_text(font, text, opts.em_px, opts.track_em)?;
    let (asc, desc) = ((font.ascender * s).ceil(), (-font.descender * s).ceil());
    let (w, h) = (js_max(1.0, width.ceil() + 2.0 * pad), js_max(1.0, asc + desc + 2.0 * pad));
    let mut edges: Vec<Edge> = Vec::new();
    let mut seen: HashMap<u32, (usize, usize)> = HashMap::new();
    let mut work = 0;
    for LayoutTextResultGlyph { g, x } in &glyphs {
        let g = *g as u32;
        let (drawn, from) = (font.glyph(g)?, edges.len());
        work += drawn.cmds.len() + if seen.contains_key(&g) { 0 } else { drawn.cost };
        if work > MAX_TEXT_WORK {
            return too_detailed();
        }
        flatten(&drawn.cmds, s, pad + x, pad + asc, &mut edges, -s)?;
        seen.entry(g).or_insert((from, edges.len()));
    }
    let mut thin = Vec::new();
    if opts.draws == Some(true) {
        let mut blank = Vec::new();
        for c in distinct(text).iter().filter(|c| in_ranges(**c, &VISIBLE)) {
            let Some(&(from, to)) = seen.get(&font.index_of(*c as u32)?) else { continue };
            if from == to {
                blank.push(*c);
            } else if maybe_thin(&edges[from..to]) {
                thin.push(TextEdgesThin { c: c.to_string(), from: from as f64, to: to as f64 });
            }
        }
        refuse_blank(&blank)?;
    }
    let b = Span::of(&edges);
    let (top, bottom) = if edges.is_empty() { (0.0, 0.0) } else { (b.y0.floor(), b.y1.ceil()) };
    Ok(TextEdges { edges, w, h, top, bottom, x0: b.x0, x1: b.x1, baseline: pad + asc, text_width: width, thin })
}

/// The box round some edges.
struct Span {
    x0: f64,
    x1: f64,
    y0: f64,
    y1: f64,
}

impl Span {
    fn of(edges: &[Edge]) -> Span {
        let mut b = Span { x0: f64::INFINITY, x1: f64::NEG_INFINITY, y0: f64::INFINITY, y1: f64::NEG_INFINITY };
        for e in edges {
            b.x0 = js_min(js_min(b.x0, e.x0), e.x1);
            b.x1 = js_max(js_max(b.x1, e.x0), e.x1);
            b.y0 = if e.y0 < b.y0 { e.y0 } else { b.y0 };
            b.y1 = if e.y1 > b.y1 { e.y1 } else { b.y1 };
        }
        b
    }
}

fn refuse_blank(chars: &[char]) -> Got<()> {
    if chars.is_empty() {
        return Ok(());
    }
    Err(SohError::new(format!("the font's glyph is empty for {}, or too thin to show at this size; use another font, a larger size or other text", named(chars))))
}

/// Whether edges enclose so little (what goes round the other way counting as less) that they may leave no ink.
fn maybe_thin(edges: &[Edge]) -> bool {
    let area = edges.iter().fold(0.0, |a: f64, e| a + (e.dir * (e.x0 + e.x1) * (e.y1 - e.y0)) / 2.0);
    let b = Span::of(edges);
    area.abs() < 1.0 + (b.x1 - b.x0 + b.y1 - b.y0) / 10.0
}

/// Refuses text with a letter, digit, punctuation mark or symbol that leaves no ink (a SohError naming it).
pub fn require_ink(t: &TextEdges) -> Result<(), SohError> {
    let mut blank = Vec::new();
    let mut lines = 0.0;
    for TextEdgesThin { c, from, to } in &t.thin {
        // Filled on its own, squeezed into a mask one pixel wide: each row's ink is its coverage times the glyph's width.
        let edges = &t.edges[*from as usize..*to as usize];
        let b = Span::of(edges);
        let (top, bottom, wide) = (b.y0.floor(), b.y1.ceil(), b.x1 - b.x0);
        lines += (bottom - top) * SUB as f64;
        if lines > MAX_CROSSINGS {
            return too_detailed();
        }
        let squeezed: Vec<Edge> = edges.iter().map(|e| Edge { x0: (e.x0 - b.x0) / wide, x1: (e.x1 - b.x0) / wide, ..*e }).collect();
        // 0.004 is a 250th of a pixel covered, about the least that changes an 8-bit channel.
        if !(wide > 0.0) || !fill_edges(&squeezed, 1.0, top, bottom)?.a.iter().any(|v| f64::from(*v) * wide > 0.004) {
            blank.extend(c.chars());
        }
    }
    refuse_blank(&blank)
}

/// Fills the rows the edges of `t` are in, with `left` columns more on the left and `right` on the right (0 when left out).
pub fn fill_text_rows(t: &TextEdges, left: Option<f64>, right: Option<f64>) -> Result<Coverage, SohError> {
    let (left, right) = (left.unwrap_or(0.0), right.unwrap_or(0.0));
    let w = t.w + left + right;
    if left == 0.0 {
        return fill_edges(&t.edges, w, t.top, t.bottom);
    }
    let edges: Vec<Edge> = t.edges.iter().map(|e| Edge { x0: e.x0 + left, x1: e.x1 + left, ..*e }).collect();
    fill_edges(&edges, w, t.top, t.bottom)
}

#[derive(Clone)]
pub struct RasteriseTextOpts {
    pub em_px: f64,
    pub pad: Option<f64>,
    pub track_em: Option<f64>,
}

#[derive(Clone)]
pub struct RasteriseTextResult {
    pub w: f64,
    pub h: f64,
    pub a: Vec<f32>,
    pub baseline: f64,
    pub text_width: f64,
}

fn check_em(em_px: f64) -> Got<()> {
    if em_px.is_finite() && em_px > 0.0 { Ok(()) } else { Err(SohError::new("emPx is a number of pixels above 0")) }
}

/// The coverage of `text` in `font` at `em_px` pixels an em, `pad` pixels round it: as wide as its advances (and tracking;
/// ink past them is cut, which text_masks doesn't do) and as tall as the font's ascender to descender, or as the ink where
/// it goes past them, the baseline `baseline` pixels from the top.
pub fn rasterise_text(font: &Arc<OutlineFont>, text: &str, opts: &RasteriseTextOpts) -> Result<RasteriseTextResult, SohError> {
    check_em(opts.em_px)?;
    if opts.pad.is_some_and(|p| !(p.is_finite() && p.trunc() == p && p >= 0.0)) {
        return Err(SohError::new("pad is a whole number of pixels from 0"));
    }
    if opts.track_em.is_some_and(|t| !t.is_finite()) {
        return Err(SohError::new("trackEm is a number of ems"));
    }
    let t = text_edges(font, text, &TextEdgesOpts { em_px: opts.em_px, pad: opts.pad, track_em: opts.track_em, draws: None })?;
    let top = js_min(0.0, t.top);
    let Coverage { w, h, a } = fill_edges(&t.edges, t.w, top, js_max(t.h, t.bottom))?;
    Ok(RasteriseTextResult { w, h, a, baseline: t.baseline - top, text_width: t.text_width })
}

/// One glyph's coverage at `em_px` an em, and its baseline: its advance wide, the font's ascender to descender tall (or as
/// its ink is, past them).
pub fn rasterise_glyph(font: &OutlineFont, glyph: u32, em_px: f64) -> Result<(Coverage, f64), SohError> {
    check_em(em_px)?;
    let s = em_px / font.units_per_em;
    let asc = (font.ascender * s).ceil();
    let h = js_max(1.0, asc + (-font.descender * s).ceil());
    let mut edges = Vec::new();
    flatten(&font.glyph(glyph)?.cmds, s, 0.0, asc, &mut edges, -s)?;
    let b = Span::of(&edges);
    let (top, bottom) = (js_min(0.0, b.y0.floor()), js_max(h, b.y1.ceil()));
    Ok((fill_edges(&edges, js_max(1.0, (font.advance_of(glyph)? * s).ceil()), top, bottom)?, asc - top))
}

// ------------------------------------------------------------------ bundled fonts and font files

/// Which font: one of the two built in, both under the SIL Open Font License 1.1 (packages/core-rs/assets/fonts/*-OFL.txt
/// and NOTICE), 'lcars' (Antonio, a condensed sans in the LCARS style) and 'sans' (Inter, for clear signage); the pixel
/// font; or a TrueType or CFF font's bytes. Never a path.
#[derive(Clone)]
pub enum FontChoice {
    Lcars,
    Sans,
    Pixel,
    Own(Arc<[u8]>),
}

/// The refusal for a font that is neither a bundled font's name nor bytes; a path is refused unread.
pub const FONT_REFUSAL: &str = "a font is 'lcars', 'sans', 'pixel' or a font's bytes (a Uint8Array); to use a font file, read it and pass its bytes";

/// The bundled fonts' names and files (packages/core-rs/assets/fonts), in the order of `GIVEN`.
pub const BUNDLED_FONTS: [(&str, &str); 2] = [("lcars", "Antonio.ttf"), ("sans", "Inter.ttf")];

/// The bundled fonts' bytes as the host gave them, 'lcars' and 'sans'.
static GIVEN: Mutex<[Option<Arc<[u8]>>; 2]> = Mutex::new([None, None]);

/// The host's bytes of a bundled font (packages/core-rs/assets/fonts Antonio.ttf for 'lcars', Inter.ttf for 'sans').
pub fn give_font(choice: &FontChoice, bytes: Arc<[u8]>) {
    if let Some(k) = bundled(choice) {
        GIVEN.lock().unwrap_or_else(PoisonError::into_inner)[k] = Some(bytes);
    }
}

fn bundled(choice: &FontChoice) -> Option<usize> {
    match choice {
        FontChoice::Lcars => Some(0),
        FontChoice::Sans => Some(1),
        FontChoice::Pixel | FontChoice::Own(_) => None,
    }
}

/// `host_file`'s folder for the fonts, after those of render/library.rs.
const FONT_FOLDER: u32 = 4;

/// The bytes of a bundled font, as the host gave them, or gives them now.
pub fn bundled_font_bytes(choice: &FontChoice) -> Result<Arc<[u8]>, SohError> {
    let Some(k) = bundled(choice) else { return Err(SohError::new(FONT_REFUSAL)) };
    let mut all = GIVEN.lock().unwrap_or_else(PoisonError::into_inner);
    if all[k].is_none() {
        all[k] = host_file(FONT_FOLDER, BUNDLED_FONTS[k].1).map(Arc::from);
    }
    all[k].clone().ok_or_else(|| SohError::new(format!("Drydock couldn't read its '{}' font", BUNDLED_FONTS[k].0)))
}

/// The panels' fonts, regular and bold (packages/core-rs/assets/fonts): the text on station panels alone. No choice of the user's names them, so they are none of `BUNDLED_FONTS`.
pub const PANEL_FONTS: [&str; 2] = ["LiberationSans-Regular.ttf", "LiberationSans-Bold.ttf"];
static PANEL_GIVEN: Mutex<[Option<Arc<OutlineFont>>; 2]> = Mutex::new([None, None]);

/// The bytes of a panel font, from a host that can't be asked for files.
pub fn give_panel_font(bold: bool, bytes: Arc<[u8]>) -> Result<(), SohError> {
    let f = Arc::new(parse_font(&bytes)?);
    PANEL_GIVEN.lock().unwrap_or_else(PoisonError::into_inner)[usize::from(bold)] = Some(f);
    Ok(())
}

pub fn panel_font(bold: bool) -> Result<Arc<OutlineFont>, SohError> {
    let k = usize::from(bold);
    if let Some(f) = &PANEL_GIVEN.lock().unwrap_or_else(PoisonError::into_inner)[k] {
        return Ok(f.clone());
    }
    let bytes = host_file(FONT_FOLDER, PANEL_FONTS[k]).ok_or_else(|| SohError::new("the font of the station panels isn't here"))?;
    give_panel_font(bold, bytes.into())?;
    panel_font(bold)
}

/// The outline fonts read, the last ones used, by the very bytes they were read from.
const FONTS_KEPT: usize = 8;
static READ: Mutex<Vec<Arc<OutlineFont>>> = Mutex::new(Vec::new());

/// The outline font for a choice: 'lcars' or 'sans' (bundled) or a font's bytes. 'pixel' has no outlines: lettering draws
/// it from the 5×7 glyphs.
pub fn load_font(choice: &FontChoice) -> Result<Arc<OutlineFont>, SohError> {
    let bytes = match choice {
        FontChoice::Own(b) => b.clone(),
        FontChoice::Lcars | FontChoice::Sans => bundled_font_bytes(choice)?,
        FontChoice::Pixel => return Err(SohError::new(FONT_REFUSAL)),
    };
    let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(at) = read.iter().position(|f| Arc::ptr_eq(&f.r.0, &bytes)) {
        let f = read.remove(at);
        read.push(f.clone());
        return Ok(f);
    }
    let f = Arc::new(parse_font(&bytes)?);
    if read.len() >= FONTS_KEPT {
        read.remove(0);
    }
    read.push(f.clone());
    Ok(f)
}

// ------------------------------------------------------------------ kinds of characters

fn in_ranges(c: char, ranges: &[[u32; 2]]) -> bool {
    let c = c as u32;
    ranges.get(ranges.partition_point(|r| r[1] < c)).is_some_and(|r| r[0] <= c)
}

/// Characters with no look of their own (joiners, variation selectors), by the engine's Unicode 16.0: ranges, both ends in.
#[rustfmt::skip]
static IGNORABLE: [[u32; 2]; 17] = [
    [0xad, 0xad], [0x34f, 0x34f], [0x61c, 0x61c], [0x115f, 0x1160], [0x17b4, 0x17b5], [0x180b, 0x180f],
    [0x200b, 0x200f], [0x202a, 0x202e], [0x2060, 0x206f], [0x3164, 0x3164], [0xfe00, 0xfe0f], [0xfeff, 0xfeff],
    [0xffa0, 0xffa0], [0xfff0, 0xfff8], [0x1bca0, 0x1bca3], [0x1d173, 0x1d17a], [0xe0000, 0xe0fff],
];

/// Controls, unassigned code points and separators (general categories C and Z), by the engine's Unicode 16.0: ranges, both ends in.
#[rustfmt::skip]
static UNSEEN: [[u32; 2]; 738] = [
    [0x0, 0x20], [0x7f, 0xa0], [0xad, 0xad], [0x378, 0x379], [0x380, 0x383], [0x38b, 0x38b], [0x38d, 0x38d],
    [0x3a2, 0x3a2], [0x530, 0x530], [0x557, 0x558], [0x58b, 0x58c], [0x590, 0x590], [0x5c8, 0x5cf], [0x5eb, 0x5ee],
    [0x5f5, 0x605], [0x61c, 0x61c], [0x6dd, 0x6dd], [0x70e, 0x70f], [0x74b, 0x74c], [0x7b2, 0x7bf], [0x7fb, 0x7fc],
    [0x82e, 0x82f], [0x83f, 0x83f], [0x85c, 0x85d], [0x85f, 0x85f], [0x86b, 0x86f], [0x88f, 0x896], [0x8e2, 0x8e2],
    [0x984, 0x984], [0x98d, 0x98e], [0x991, 0x992], [0x9a9, 0x9a9], [0x9b1, 0x9b1], [0x9b3, 0x9b5], [0x9ba, 0x9bb],
    [0x9c5, 0x9c6], [0x9c9, 0x9ca], [0x9cf, 0x9d6], [0x9d8, 0x9db], [0x9de, 0x9de], [0x9e4, 0x9e5], [0x9ff, 0xa00],
    [0xa04, 0xa04], [0xa0b, 0xa0e], [0xa11, 0xa12], [0xa29, 0xa29], [0xa31, 0xa31], [0xa34, 0xa34], [0xa37, 0xa37],
    [0xa3a, 0xa3b], [0xa3d, 0xa3d], [0xa43, 0xa46], [0xa49, 0xa4a], [0xa4e, 0xa50], [0xa52, 0xa58], [0xa5d, 0xa5d],
    [0xa5f, 0xa65], [0xa77, 0xa80], [0xa84, 0xa84], [0xa8e, 0xa8e], [0xa92, 0xa92], [0xaa9, 0xaa9], [0xab1, 0xab1],
    [0xab4, 0xab4], [0xaba, 0xabb], [0xac6, 0xac6], [0xaca, 0xaca], [0xace, 0xacf], [0xad1, 0xadf], [0xae4, 0xae5],
    [0xaf2, 0xaf8], [0xb00, 0xb00], [0xb04, 0xb04], [0xb0d, 0xb0e], [0xb11, 0xb12], [0xb29, 0xb29], [0xb31, 0xb31],
    [0xb34, 0xb34], [0xb3a, 0xb3b], [0xb45, 0xb46], [0xb49, 0xb4a], [0xb4e, 0xb54], [0xb58, 0xb5b], [0xb5e, 0xb5e],
    [0xb64, 0xb65], [0xb78, 0xb81], [0xb84, 0xb84], [0xb8b, 0xb8d], [0xb91, 0xb91], [0xb96, 0xb98], [0xb9b, 0xb9b],
    [0xb9d, 0xb9d], [0xba0, 0xba2], [0xba5, 0xba7], [0xbab, 0xbad], [0xbba, 0xbbd], [0xbc3, 0xbc5], [0xbc9, 0xbc9],
    [0xbce, 0xbcf], [0xbd1, 0xbd6], [0xbd8, 0xbe5], [0xbfb, 0xbff], [0xc0d, 0xc0d], [0xc11, 0xc11], [0xc29, 0xc29],
    [0xc3a, 0xc3b], [0xc45, 0xc45], [0xc49, 0xc49], [0xc4e, 0xc54], [0xc57, 0xc57], [0xc5b, 0xc5c], [0xc5e, 0xc5f],
    [0xc64, 0xc65], [0xc70, 0xc76], [0xc8d, 0xc8d], [0xc91, 0xc91], [0xca9, 0xca9], [0xcb4, 0xcb4], [0xcba, 0xcbb],
    [0xcc5, 0xcc5], [0xcc9, 0xcc9], [0xcce, 0xcd4], [0xcd7, 0xcdc], [0xcdf, 0xcdf], [0xce4, 0xce5], [0xcf0, 0xcf0],
    [0xcf4, 0xcff], [0xd0d, 0xd0d], [0xd11, 0xd11], [0xd45, 0xd45], [0xd49, 0xd49], [0xd50, 0xd53], [0xd64, 0xd65],
    [0xd80, 0xd80], [0xd84, 0xd84], [0xd97, 0xd99], [0xdb2, 0xdb2], [0xdbc, 0xdbc], [0xdbe, 0xdbf], [0xdc7, 0xdc9],
    [0xdcb, 0xdce], [0xdd5, 0xdd5], [0xdd7, 0xdd7], [0xde0, 0xde5], [0xdf0, 0xdf1], [0xdf5, 0xe00], [0xe3b, 0xe3e],
    [0xe5c, 0xe80], [0xe83, 0xe83], [0xe85, 0xe85], [0xe8b, 0xe8b], [0xea4, 0xea4], [0xea6, 0xea6], [0xebe, 0xebf],
    [0xec5, 0xec5], [0xec7, 0xec7], [0xecf, 0xecf], [0xeda, 0xedb], [0xee0, 0xeff], [0xf48, 0xf48], [0xf6d, 0xf70],
    [0xf98, 0xf98], [0xfbd, 0xfbd], [0xfcd, 0xfcd], [0xfdb, 0xfff], [0x10c6, 0x10c6], [0x10c8, 0x10cc],
    [0x10ce, 0x10cf], [0x1249, 0x1249], [0x124e, 0x124f], [0x1257, 0x1257], [0x1259, 0x1259], [0x125e, 0x125f],
    [0x1289, 0x1289], [0x128e, 0x128f], [0x12b1, 0x12b1], [0x12b6, 0x12b7], [0x12bf, 0x12bf], [0x12c1, 0x12c1],
    [0x12c6, 0x12c7], [0x12d7, 0x12d7], [0x1311, 0x1311], [0x1316, 0x1317], [0x135b, 0x135c], [0x137d, 0x137f],
    [0x139a, 0x139f], [0x13f6, 0x13f7], [0x13fe, 0x13ff], [0x1680, 0x1680], [0x169d, 0x169f], [0x16f9, 0x16ff],
    [0x1716, 0x171e], [0x1737, 0x173f], [0x1754, 0x175f], [0x176d, 0x176d], [0x1771, 0x1771], [0x1774, 0x177f],
    [0x17de, 0x17df], [0x17ea, 0x17ef], [0x17fa, 0x17ff], [0x180e, 0x180e], [0x181a, 0x181f], [0x1879, 0x187f],
    [0x18ab, 0x18af], [0x18f6, 0x18ff], [0x191f, 0x191f], [0x192c, 0x192f], [0x193c, 0x193f], [0x1941, 0x1943],
    [0x196e, 0x196f], [0x1975, 0x197f], [0x19ac, 0x19af], [0x19ca, 0x19cf], [0x19db, 0x19dd], [0x1a1c, 0x1a1d],
    [0x1a5f, 0x1a5f], [0x1a7d, 0x1a7e], [0x1a8a, 0x1a8f], [0x1a9a, 0x1a9f], [0x1aae, 0x1aaf], [0x1acf, 0x1aff],
    [0x1b4d, 0x1b4d], [0x1bf4, 0x1bfb], [0x1c38, 0x1c3a], [0x1c4a, 0x1c4c], [0x1c8b, 0x1c8f], [0x1cbb, 0x1cbc],
    [0x1cc8, 0x1ccf], [0x1cfb, 0x1cff], [0x1f16, 0x1f17], [0x1f1e, 0x1f1f], [0x1f46, 0x1f47], [0x1f4e, 0x1f4f],
    [0x1f58, 0x1f58], [0x1f5a, 0x1f5a], [0x1f5c, 0x1f5c], [0x1f5e, 0x1f5e], [0x1f7e, 0x1f7f], [0x1fb5, 0x1fb5],
    [0x1fc5, 0x1fc5], [0x1fd4, 0x1fd5], [0x1fdc, 0x1fdc], [0x1ff0, 0x1ff1], [0x1ff5, 0x1ff5], [0x1fff, 0x200f],
    [0x2028, 0x202f], [0x205f, 0x206f], [0x2072, 0x2073], [0x208f, 0x208f], [0x209d, 0x209f], [0x20c1, 0x20cf],
    [0x20f1, 0x20ff], [0x218c, 0x218f], [0x242a, 0x243f], [0x244b, 0x245f], [0x2b74, 0x2b75], [0x2b96, 0x2b96],
    [0x2cf4, 0x2cf8], [0x2d26, 0x2d26], [0x2d28, 0x2d2c], [0x2d2e, 0x2d2f], [0x2d68, 0x2d6e], [0x2d71, 0x2d7e],
    [0x2d97, 0x2d9f], [0x2da7, 0x2da7], [0x2daf, 0x2daf], [0x2db7, 0x2db7], [0x2dbf, 0x2dbf], [0x2dc7, 0x2dc7],
    [0x2dcf, 0x2dcf], [0x2dd7, 0x2dd7], [0x2ddf, 0x2ddf], [0x2e5e, 0x2e7f], [0x2e9a, 0x2e9a], [0x2ef4, 0x2eff],
    [0x2fd6, 0x2fef], [0x3000, 0x3000], [0x3040, 0x3040], [0x3097, 0x3098], [0x3100, 0x3104], [0x3130, 0x3130],
    [0x318f, 0x318f], [0x31e6, 0x31ee], [0x321f, 0x321f], [0xa48d, 0xa48f], [0xa4c7, 0xa4cf], [0xa62c, 0xa63f],
    [0xa6f8, 0xa6ff], [0xa7ce, 0xa7cf], [0xa7d2, 0xa7d2], [0xa7d4, 0xa7d4], [0xa7dd, 0xa7f1], [0xa82d, 0xa82f],
    [0xa83a, 0xa83f], [0xa878, 0xa87f], [0xa8c6, 0xa8cd], [0xa8da, 0xa8df], [0xa954, 0xa95e], [0xa97d, 0xa97f],
    [0xa9ce, 0xa9ce], [0xa9da, 0xa9dd], [0xa9ff, 0xa9ff], [0xaa37, 0xaa3f], [0xaa4e, 0xaa4f], [0xaa5a, 0xaa5b],
    [0xaac3, 0xaada], [0xaaf7, 0xab00], [0xab07, 0xab08], [0xab0f, 0xab10], [0xab17, 0xab1f], [0xab27, 0xab27],
    [0xab2f, 0xab2f], [0xab6c, 0xab6f], [0xabee, 0xabef], [0xabfa, 0xabff], [0xd7a4, 0xd7af], [0xd7c7, 0xd7ca],
    [0xd7fc, 0xd7ff], [0xe000, 0xf8ff], [0xfa6e, 0xfa6f], [0xfada, 0xfaff], [0xfb07, 0xfb12], [0xfb18, 0xfb1c],
    [0xfb37, 0xfb37], [0xfb3d, 0xfb3d], [0xfb3f, 0xfb3f], [0xfb42, 0xfb42], [0xfb45, 0xfb45], [0xfbc3, 0xfbd2],
    [0xfd90, 0xfd91], [0xfdc8, 0xfdce], [0xfdd0, 0xfdef], [0xfe1a, 0xfe1f], [0xfe53, 0xfe53], [0xfe67, 0xfe67],
    [0xfe6c, 0xfe6f], [0xfe75, 0xfe75], [0xfefd, 0xff00], [0xffbf, 0xffc1], [0xffc8, 0xffc9], [0xffd0, 0xffd1],
    [0xffd8, 0xffd9], [0xffdd, 0xffdf], [0xffe7, 0xffe7], [0xffef, 0xfffb], [0xfffe, 0xffff], [0x1000c, 0x1000c],
    [0x10027, 0x10027], [0x1003b, 0x1003b], [0x1003e, 0x1003e], [0x1004e, 0x1004f], [0x1005e, 0x1007f],
    [0x100fb, 0x100ff], [0x10103, 0x10106], [0x10134, 0x10136], [0x1018f, 0x1018f], [0x1019d, 0x1019f],
    [0x101a1, 0x101cf], [0x101fe, 0x1027f], [0x1029d, 0x1029f], [0x102d1, 0x102df], [0x102fc, 0x102ff],
    [0x10324, 0x1032c], [0x1034b, 0x1034f], [0x1037b, 0x1037f], [0x1039e, 0x1039e], [0x103c4, 0x103c7],
    [0x103d6, 0x103ff], [0x1049e, 0x1049f], [0x104aa, 0x104af], [0x104d4, 0x104d7], [0x104fc, 0x104ff],
    [0x10528, 0x1052f], [0x10564, 0x1056e], [0x1057b, 0x1057b], [0x1058b, 0x1058b], [0x10593, 0x10593],
    [0x10596, 0x10596], [0x105a2, 0x105a2], [0x105b2, 0x105b2], [0x105ba, 0x105ba], [0x105bd, 0x105bf],
    [0x105f4, 0x105ff], [0x10737, 0x1073f], [0x10756, 0x1075f], [0x10768, 0x1077f], [0x10786, 0x10786],
    [0x107b1, 0x107b1], [0x107bb, 0x107ff], [0x10806, 0x10807], [0x10809, 0x10809], [0x10836, 0x10836],
    [0x10839, 0x1083b], [0x1083d, 0x1083e], [0x10856, 0x10856], [0x1089f, 0x108a6], [0x108b0, 0x108df],
    [0x108f3, 0x108f3], [0x108f6, 0x108fa], [0x1091c, 0x1091e], [0x1093a, 0x1093e], [0x10940, 0x1097f],
    [0x109b8, 0x109bb], [0x109d0, 0x109d1], [0x10a04, 0x10a04], [0x10a07, 0x10a0b], [0x10a14, 0x10a14],
    [0x10a18, 0x10a18], [0x10a36, 0x10a37], [0x10a3b, 0x10a3e], [0x10a49, 0x10a4f], [0x10a59, 0x10a5f],
    [0x10aa0, 0x10abf], [0x10ae7, 0x10aea], [0x10af7, 0x10aff], [0x10b36, 0x10b38], [0x10b56, 0x10b57],
    [0x10b73, 0x10b77], [0x10b92, 0x10b98], [0x10b9d, 0x10ba8], [0x10bb0, 0x10bff], [0x10c49, 0x10c7f],
    [0x10cb3, 0x10cbf], [0x10cf3, 0x10cf9], [0x10d28, 0x10d2f], [0x10d3a, 0x10d3f], [0x10d66, 0x10d68],
    [0x10d86, 0x10d8d], [0x10d90, 0x10e5f], [0x10e7f, 0x10e7f], [0x10eaa, 0x10eaa], [0x10eae, 0x10eaf],
    [0x10eb2, 0x10ec1], [0x10ec5, 0x10efb], [0x10f28, 0x10f2f], [0x10f5a, 0x10f6f], [0x10f8a, 0x10faf],
    [0x10fcc, 0x10fdf], [0x10ff7, 0x10fff], [0x1104e, 0x11051], [0x11076, 0x1107e], [0x110bd, 0x110bd],
    [0x110c3, 0x110cf], [0x110e9, 0x110ef], [0x110fa, 0x110ff], [0x11135, 0x11135], [0x11148, 0x1114f],
    [0x11177, 0x1117f], [0x111e0, 0x111e0], [0x111f5, 0x111ff], [0x11212, 0x11212], [0x11242, 0x1127f],
    [0x11287, 0x11287], [0x11289, 0x11289], [0x1128e, 0x1128e], [0x1129e, 0x1129e], [0x112aa, 0x112af],
    [0x112eb, 0x112ef], [0x112fa, 0x112ff], [0x11304, 0x11304], [0x1130d, 0x1130e], [0x11311, 0x11312],
    [0x11329, 0x11329], [0x11331, 0x11331], [0x11334, 0x11334], [0x1133a, 0x1133a], [0x11345, 0x11346],
    [0x11349, 0x1134a], [0x1134e, 0x1134f], [0x11351, 0x11356], [0x11358, 0x1135c], [0x11364, 0x11365],
    [0x1136d, 0x1136f], [0x11375, 0x1137f], [0x1138a, 0x1138a], [0x1138c, 0x1138d], [0x1138f, 0x1138f],
    [0x113b6, 0x113b6], [0x113c1, 0x113c1], [0x113c3, 0x113c4], [0x113c6, 0x113c6], [0x113cb, 0x113cb],
    [0x113d6, 0x113d6], [0x113d9, 0x113e0], [0x113e3, 0x113ff], [0x1145c, 0x1145c], [0x11462, 0x1147f],
    [0x114c8, 0x114cf], [0x114da, 0x1157f], [0x115b6, 0x115b7], [0x115de, 0x115ff], [0x11645, 0x1164f],
    [0x1165a, 0x1165f], [0x1166d, 0x1167f], [0x116ba, 0x116bf], [0x116ca, 0x116cf], [0x116e4, 0x116ff],
    [0x1171b, 0x1171c], [0x1172c, 0x1172f], [0x11747, 0x117ff], [0x1183c, 0x1189f], [0x118f3, 0x118fe],
    [0x11907, 0x11908], [0x1190a, 0x1190b], [0x11914, 0x11914], [0x11917, 0x11917], [0x11936, 0x11936],
    [0x11939, 0x1193a], [0x11947, 0x1194f], [0x1195a, 0x1199f], [0x119a8, 0x119a9], [0x119d8, 0x119d9],
    [0x119e5, 0x119ff], [0x11a48, 0x11a4f], [0x11aa3, 0x11aaf], [0x11af9, 0x11aff], [0x11b0a, 0x11bbf],
    [0x11be2, 0x11bef], [0x11bfa, 0x11bff], [0x11c09, 0x11c09], [0x11c37, 0x11c37], [0x11c46, 0x11c4f],
    [0x11c6d, 0x11c6f], [0x11c90, 0x11c91], [0x11ca8, 0x11ca8], [0x11cb7, 0x11cff], [0x11d07, 0x11d07],
    [0x11d0a, 0x11d0a], [0x11d37, 0x11d39], [0x11d3b, 0x11d3b], [0x11d3e, 0x11d3e], [0x11d48, 0x11d4f],
    [0x11d5a, 0x11d5f], [0x11d66, 0x11d66], [0x11d69, 0x11d69], [0x11d8f, 0x11d8f], [0x11d92, 0x11d92],
    [0x11d99, 0x11d9f], [0x11daa, 0x11edf], [0x11ef9, 0x11eff], [0x11f11, 0x11f11], [0x11f3b, 0x11f3d],
    [0x11f5b, 0x11faf], [0x11fb1, 0x11fbf], [0x11ff2, 0x11ffe], [0x1239a, 0x123ff], [0x1246f, 0x1246f],
    [0x12475, 0x1247f], [0x12544, 0x12f8f], [0x12ff3, 0x12fff], [0x13430, 0x1343f], [0x13456, 0x1345f],
    [0x143fb, 0x143ff], [0x14647, 0x160ff], [0x1613a, 0x167ff], [0x16a39, 0x16a3f], [0x16a5f, 0x16a5f],
    [0x16a6a, 0x16a6d], [0x16abf, 0x16abf], [0x16aca, 0x16acf], [0x16aee, 0x16aef], [0x16af6, 0x16aff],
    [0x16b46, 0x16b4f], [0x16b5a, 0x16b5a], [0x16b62, 0x16b62], [0x16b78, 0x16b7c], [0x16b90, 0x16d3f],
    [0x16d7a, 0x16e3f], [0x16e9b, 0x16eff], [0x16f4b, 0x16f4e], [0x16f88, 0x16f8e], [0x16fa0, 0x16fdf],
    [0x16fe5, 0x16fef], [0x16ff2, 0x16fff], [0x187f8, 0x187ff], [0x18cd6, 0x18cfe], [0x18d09, 0x1afef],
    [0x1aff4, 0x1aff4], [0x1affc, 0x1affc], [0x1afff, 0x1afff], [0x1b123, 0x1b131], [0x1b133, 0x1b14f],
    [0x1b153, 0x1b154], [0x1b156, 0x1b163], [0x1b168, 0x1b16f], [0x1b2fc, 0x1bbff], [0x1bc6b, 0x1bc6f],
    [0x1bc7d, 0x1bc7f], [0x1bc89, 0x1bc8f], [0x1bc9a, 0x1bc9b], [0x1bca0, 0x1cbff], [0x1ccfa, 0x1ccff],
    [0x1ceb4, 0x1ceff], [0x1cf2e, 0x1cf2f], [0x1cf47, 0x1cf4f], [0x1cfc4, 0x1cfff], [0x1d0f6, 0x1d0ff],
    [0x1d127, 0x1d128], [0x1d173, 0x1d17a], [0x1d1eb, 0x1d1ff], [0x1d246, 0x1d2bf], [0x1d2d4, 0x1d2df],
    [0x1d2f4, 0x1d2ff], [0x1d357, 0x1d35f], [0x1d379, 0x1d3ff], [0x1d455, 0x1d455], [0x1d49d, 0x1d49d],
    [0x1d4a0, 0x1d4a1], [0x1d4a3, 0x1d4a4], [0x1d4a7, 0x1d4a8], [0x1d4ad, 0x1d4ad], [0x1d4ba, 0x1d4ba],
    [0x1d4bc, 0x1d4bc], [0x1d4c4, 0x1d4c4], [0x1d506, 0x1d506], [0x1d50b, 0x1d50c], [0x1d515, 0x1d515],
    [0x1d51d, 0x1d51d], [0x1d53a, 0x1d53a], [0x1d53f, 0x1d53f], [0x1d545, 0x1d545], [0x1d547, 0x1d549],
    [0x1d551, 0x1d551], [0x1d6a6, 0x1d6a7], [0x1d7cc, 0x1d7cd], [0x1da8c, 0x1da9a], [0x1daa0, 0x1daa0],
    [0x1dab0, 0x1deff], [0x1df1f, 0x1df24], [0x1df2b, 0x1dfff], [0x1e007, 0x1e007], [0x1e019, 0x1e01a],
    [0x1e022, 0x1e022], [0x1e025, 0x1e025], [0x1e02b, 0x1e02f], [0x1e06e, 0x1e08e], [0x1e090, 0x1e0ff],
    [0x1e12d, 0x1e12f], [0x1e13e, 0x1e13f], [0x1e14a, 0x1e14d], [0x1e150, 0x1e28f], [0x1e2af, 0x1e2bf],
    [0x1e2fa, 0x1e2fe], [0x1e300, 0x1e4cf], [0x1e4fa, 0x1e5cf], [0x1e5fb, 0x1e5fe], [0x1e600, 0x1e7df],
    [0x1e7e7, 0x1e7e7], [0x1e7ec, 0x1e7ec], [0x1e7ef, 0x1e7ef], [0x1e7ff, 0x1e7ff], [0x1e8c5, 0x1e8c6],
    [0x1e8d7, 0x1e8ff], [0x1e94c, 0x1e94f], [0x1e95a, 0x1e95d], [0x1e960, 0x1ec70], [0x1ecb5, 0x1ed00],
    [0x1ed3e, 0x1edff], [0x1ee04, 0x1ee04], [0x1ee20, 0x1ee20], [0x1ee23, 0x1ee23], [0x1ee25, 0x1ee26],
    [0x1ee28, 0x1ee28], [0x1ee33, 0x1ee33], [0x1ee38, 0x1ee38], [0x1ee3a, 0x1ee3a], [0x1ee3c, 0x1ee41],
    [0x1ee43, 0x1ee46], [0x1ee48, 0x1ee48], [0x1ee4a, 0x1ee4a], [0x1ee4c, 0x1ee4c], [0x1ee50, 0x1ee50],
    [0x1ee53, 0x1ee53], [0x1ee55, 0x1ee56], [0x1ee58, 0x1ee58], [0x1ee5a, 0x1ee5a], [0x1ee5c, 0x1ee5c],
    [0x1ee5e, 0x1ee5e], [0x1ee60, 0x1ee60], [0x1ee63, 0x1ee63], [0x1ee65, 0x1ee66], [0x1ee6b, 0x1ee6b],
    [0x1ee73, 0x1ee73], [0x1ee78, 0x1ee78], [0x1ee7d, 0x1ee7d], [0x1ee7f, 0x1ee7f], [0x1ee8a, 0x1ee8a],
    [0x1ee9c, 0x1eea0], [0x1eea4, 0x1eea4], [0x1eeaa, 0x1eeaa], [0x1eebc, 0x1eeef], [0x1eef2, 0x1efff],
    [0x1f02c, 0x1f02f], [0x1f094, 0x1f09f], [0x1f0af, 0x1f0b0], [0x1f0c0, 0x1f0c0], [0x1f0d0, 0x1f0d0],
    [0x1f0f6, 0x1f0ff], [0x1f1ae, 0x1f1e5], [0x1f203, 0x1f20f], [0x1f23c, 0x1f23f], [0x1f249, 0x1f24f],
    [0x1f252, 0x1f25f], [0x1f266, 0x1f2ff], [0x1f6d8, 0x1f6db], [0x1f6ed, 0x1f6ef], [0x1f6fd, 0x1f6ff],
    [0x1f777, 0x1f77a], [0x1f7da, 0x1f7df], [0x1f7ec, 0x1f7ef], [0x1f7f1, 0x1f7ff], [0x1f80c, 0x1f80f],
    [0x1f848, 0x1f84f], [0x1f85a, 0x1f85f], [0x1f888, 0x1f88f], [0x1f8ae, 0x1f8af], [0x1f8bc, 0x1f8bf],
    [0x1f8c2, 0x1f8ff], [0x1fa54, 0x1fa5f], [0x1fa6e, 0x1fa6f], [0x1fa7d, 0x1fa7f], [0x1fa8a, 0x1fa8e],
    [0x1fac7, 0x1facd], [0x1fadd, 0x1fade], [0x1faea, 0x1faef], [0x1faf9, 0x1faff], [0x1fb93, 0x1fb93],
    [0x1fbfa, 0x1ffff], [0x2a6e0, 0x2a6ff], [0x2b73a, 0x2b73f], [0x2b81e, 0x2b81f], [0x2cea2, 0x2ceaf],
    [0x2ebe1, 0x2ebef], [0x2ee5e, 0x2f7ff], [0x2fa1e, 0x2ffff], [0x3134b, 0x3134f], [0x323b0, 0xe00ff],
    [0xe01f0, 0x10ffff],
];

/// Letters, digits, punctuation and symbols, whose glyphs are never empty (but for those blank by design, left out), by the engine's Unicode 16.0: ranges, both ends in.
#[rustfmt::skip]
static VISIBLE: [[u32; 2]; 798] = [
    [0x21, 0x7e], [0xa1, 0xac], [0xae, 0x2ff], [0x370, 0x377], [0x37a, 0x37f], [0x384, 0x38a], [0x38c, 0x38c],
    [0x38e, 0x3a1], [0x3a3, 0x482], [0x48a, 0x52f], [0x531, 0x556], [0x559, 0x58a], [0x58d, 0x58f], [0x5be, 0x5be],
    [0x5c0, 0x5c0], [0x5c3, 0x5c3], [0x5c6, 0x5c6], [0x5d0, 0x5ea], [0x5ef, 0x5f4], [0x606, 0x60f], [0x61b, 0x61b],
    [0x61d, 0x64a], [0x660, 0x66f], [0x671, 0x6d5], [0x6de, 0x6de], [0x6e5, 0x6e6], [0x6e9, 0x6e9], [0x6ee, 0x70d],
    [0x710, 0x710], [0x712, 0x72f], [0x74d, 0x7a5], [0x7b1, 0x7b1], [0x7c0, 0x7ea], [0x7f4, 0x7fa], [0x7fe, 0x815],
    [0x81a, 0x81a], [0x824, 0x824], [0x828, 0x828], [0x830, 0x83e], [0x840, 0x858], [0x85e, 0x85e], [0x860, 0x86a],
    [0x870, 0x88e], [0x8a0, 0x8c9], [0x904, 0x939], [0x93d, 0x93d], [0x950, 0x950], [0x958, 0x961], [0x964, 0x980],
    [0x985, 0x98c], [0x98f, 0x990], [0x993, 0x9a8], [0x9aa, 0x9b0], [0x9b2, 0x9b2], [0x9b6, 0x9b9], [0x9bd, 0x9bd],
    [0x9ce, 0x9ce], [0x9dc, 0x9dd], [0x9df, 0x9e1], [0x9e6, 0x9fd], [0xa05, 0xa0a], [0xa0f, 0xa10], [0xa13, 0xa28],
    [0xa2a, 0xa30], [0xa32, 0xa33], [0xa35, 0xa36], [0xa38, 0xa39], [0xa59, 0xa5c], [0xa5e, 0xa5e], [0xa66, 0xa6f],
    [0xa72, 0xa74], [0xa76, 0xa76], [0xa85, 0xa8d], [0xa8f, 0xa91], [0xa93, 0xaa8], [0xaaa, 0xab0], [0xab2, 0xab3],
    [0xab5, 0xab9], [0xabd, 0xabd], [0xad0, 0xad0], [0xae0, 0xae1], [0xae6, 0xaf1], [0xaf9, 0xaf9], [0xb05, 0xb0c],
    [0xb0f, 0xb10], [0xb13, 0xb28], [0xb2a, 0xb30], [0xb32, 0xb33], [0xb35, 0xb39], [0xb3d, 0xb3d], [0xb5c, 0xb5d],
    [0xb5f, 0xb61], [0xb66, 0xb77], [0xb83, 0xb83], [0xb85, 0xb8a], [0xb8e, 0xb90], [0xb92, 0xb95], [0xb99, 0xb9a],
    [0xb9c, 0xb9c], [0xb9e, 0xb9f], [0xba3, 0xba4], [0xba8, 0xbaa], [0xbae, 0xbb9], [0xbd0, 0xbd0], [0xbe6, 0xbfa],
    [0xc05, 0xc0c], [0xc0e, 0xc10], [0xc12, 0xc28], [0xc2a, 0xc39], [0xc3d, 0xc3d], [0xc58, 0xc5a], [0xc5d, 0xc5d],
    [0xc60, 0xc61], [0xc66, 0xc6f], [0xc77, 0xc80], [0xc84, 0xc8c], [0xc8e, 0xc90], [0xc92, 0xca8], [0xcaa, 0xcb3],
    [0xcb5, 0xcb9], [0xcbd, 0xcbd], [0xcdd, 0xcde], [0xce0, 0xce1], [0xce6, 0xcef], [0xcf1, 0xcf2], [0xd04, 0xd0c],
    [0xd0e, 0xd10], [0xd12, 0xd3a], [0xd3d, 0xd3d], [0xd4e, 0xd4f], [0xd54, 0xd56], [0xd58, 0xd61], [0xd66, 0xd7f],
    [0xd85, 0xd96], [0xd9a, 0xdb1], [0xdb3, 0xdbb], [0xdbd, 0xdbd], [0xdc0, 0xdc6], [0xde6, 0xdef], [0xdf4, 0xdf4],
    [0xe01, 0xe30], [0xe32, 0xe33], [0xe3f, 0xe46], [0xe4f, 0xe5b], [0xe81, 0xe82], [0xe84, 0xe84], [0xe86, 0xe8a],
    [0xe8c, 0xea3], [0xea5, 0xea5], [0xea7, 0xeb0], [0xeb2, 0xeb3], [0xebd, 0xebd], [0xec0, 0xec4], [0xec6, 0xec6],
    [0xed0, 0xed9], [0xedc, 0xedf], [0xf00, 0xf17], [0xf1a, 0xf34], [0xf36, 0xf36], [0xf38, 0xf38], [0xf3a, 0xf3d],
    [0xf40, 0xf47], [0xf49, 0xf6c], [0xf85, 0xf85], [0xf88, 0xf8c], [0xfbe, 0xfc5], [0xfc7, 0xfcc], [0xfce, 0xfda],
    [0x1000, 0x102a], [0x103f, 0x1055], [0x105a, 0x105d], [0x1061, 0x1061], [0x1065, 0x1066], [0x106e, 0x1070],
    [0x1075, 0x1081], [0x108e, 0x108e], [0x1090, 0x1099], [0x109e, 0x10c5], [0x10c7, 0x10c7], [0x10cd, 0x10cd],
    [0x10d0, 0x115e], [0x1161, 0x1248], [0x124a, 0x124d], [0x1250, 0x1256], [0x1258, 0x1258], [0x125a, 0x125d],
    [0x1260, 0x1288], [0x128a, 0x128d], [0x1290, 0x12b0], [0x12b2, 0x12b5], [0x12b8, 0x12be], [0x12c0, 0x12c0],
    [0x12c2, 0x12c5], [0x12c8, 0x12d6], [0x12d8, 0x1310], [0x1312, 0x1315], [0x1318, 0x135a], [0x1360, 0x137c],
    [0x1380, 0x1399], [0x13a0, 0x13f5], [0x13f8, 0x13fd], [0x1400, 0x167f], [0x1681, 0x169c], [0x16a0, 0x16f8],
    [0x1700, 0x1711], [0x171f, 0x1731], [0x1735, 0x1736], [0x1740, 0x1751], [0x1760, 0x176c], [0x176e, 0x1770],
    [0x1780, 0x17b3], [0x17d4, 0x17dc], [0x17e0, 0x17e9], [0x17f0, 0x17f9], [0x1800, 0x180a], [0x1810, 0x1819],
    [0x1820, 0x1878], [0x1880, 0x1884], [0x1887, 0x18a8], [0x18aa, 0x18aa], [0x18b0, 0x18f5], [0x1900, 0x191e],
    [0x1940, 0x1940], [0x1944, 0x196d], [0x1970, 0x1974], [0x1980, 0x19ab], [0x19b0, 0x19c9], [0x19d0, 0x19da],
    [0x19de, 0x1a16], [0x1a1e, 0x1a54], [0x1a80, 0x1a89], [0x1a90, 0x1a99], [0x1aa0, 0x1aad], [0x1b05, 0x1b33],
    [0x1b45, 0x1b4c], [0x1b4e, 0x1b6a], [0x1b74, 0x1b7f], [0x1b83, 0x1ba0], [0x1bae, 0x1be5], [0x1bfc, 0x1c23],
    [0x1c3b, 0x1c49], [0x1c4d, 0x1c8a], [0x1c90, 0x1cba], [0x1cbd, 0x1cc7], [0x1cd3, 0x1cd3], [0x1ce9, 0x1cec],
    [0x1cee, 0x1cf3], [0x1cf5, 0x1cf6], [0x1cfa, 0x1cfa], [0x1d00, 0x1dbf], [0x1e00, 0x1f15], [0x1f18, 0x1f1d],
    [0x1f20, 0x1f45], [0x1f48, 0x1f4d], [0x1f50, 0x1f57], [0x1f59, 0x1f59], [0x1f5b, 0x1f5b], [0x1f5d, 0x1f5d],
    [0x1f5f, 0x1f7d], [0x1f80, 0x1fb4], [0x1fb6, 0x1fc4], [0x1fc6, 0x1fd3], [0x1fd6, 0x1fdb], [0x1fdd, 0x1fef],
    [0x1ff2, 0x1ff4], [0x1ff6, 0x1ffe], [0x2010, 0x2027], [0x2030, 0x205e], [0x2070, 0x2071], [0x2074, 0x208e],
    [0x2090, 0x209c], [0x20a0, 0x20c0], [0x2100, 0x218b], [0x2190, 0x2429], [0x2440, 0x244a], [0x2460, 0x27ff],
    [0x2801, 0x2b73], [0x2b76, 0x2b95], [0x2b97, 0x2cee], [0x2cf2, 0x2cf3], [0x2cf9, 0x2d25], [0x2d27, 0x2d27],
    [0x2d2d, 0x2d2d], [0x2d30, 0x2d67], [0x2d6f, 0x2d70], [0x2d80, 0x2d96], [0x2da0, 0x2da6], [0x2da8, 0x2dae],
    [0x2db0, 0x2db6], [0x2db8, 0x2dbe], [0x2dc0, 0x2dc6], [0x2dc8, 0x2dce], [0x2dd0, 0x2dd6], [0x2dd8, 0x2dde],
    [0x2e00, 0x2e5d], [0x2e80, 0x2e99], [0x2e9b, 0x2ef3], [0x2f00, 0x2fd5], [0x2ff0, 0x2fff], [0x3001, 0x3029],
    [0x3030, 0x303f], [0x3041, 0x3096], [0x309b, 0x30ff], [0x3105, 0x312f], [0x3131, 0x3163], [0x3165, 0x318e],
    [0x3190, 0x31e5], [0x31ef, 0x321e], [0x3220, 0xa48c], [0xa490, 0xa4c6], [0xa4d0, 0xa62b], [0xa640, 0xa66e],
    [0xa673, 0xa673], [0xa67e, 0xa69d], [0xa6a0, 0xa6ef], [0xa6f2, 0xa6f7], [0xa700, 0xa7cd], [0xa7d0, 0xa7d1],
    [0xa7d3, 0xa7d3], [0xa7d5, 0xa7dc], [0xa7f2, 0xa801], [0xa803, 0xa805], [0xa807, 0xa80a], [0xa80c, 0xa822],
    [0xa828, 0xa82b], [0xa830, 0xa839], [0xa840, 0xa877], [0xa882, 0xa8b3], [0xa8ce, 0xa8d9], [0xa8f2, 0xa8fe],
    [0xa900, 0xa925], [0xa92e, 0xa946], [0xa95f, 0xa97c], [0xa984, 0xa9b2], [0xa9c1, 0xa9cd], [0xa9cf, 0xa9d9],
    [0xa9de, 0xa9e4], [0xa9e6, 0xa9fe], [0xaa00, 0xaa28], [0xaa40, 0xaa42], [0xaa44, 0xaa4b], [0xaa50, 0xaa59],
    [0xaa5c, 0xaa7a], [0xaa7e, 0xaaaf], [0xaab1, 0xaab1], [0xaab5, 0xaab6], [0xaab9, 0xaabd], [0xaac0, 0xaac0],
    [0xaac2, 0xaac2], [0xaadb, 0xaaea], [0xaaf0, 0xaaf4], [0xab01, 0xab06], [0xab09, 0xab0e], [0xab11, 0xab16],
    [0xab20, 0xab26], [0xab28, 0xab2e], [0xab30, 0xab6b], [0xab70, 0xabe2], [0xabeb, 0xabeb], [0xabf0, 0xabf9],
    [0xac00, 0xd7a3], [0xd7b0, 0xd7c6], [0xd7cb, 0xd7fb], [0xf900, 0xfa6d], [0xfa70, 0xfad9], [0xfb00, 0xfb06],
    [0xfb13, 0xfb17], [0xfb1d, 0xfb1d], [0xfb1f, 0xfb36], [0xfb38, 0xfb3c], [0xfb3e, 0xfb3e], [0xfb40, 0xfb41],
    [0xfb43, 0xfb44], [0xfb46, 0xfbc2], [0xfbd3, 0xfd8f], [0xfd92, 0xfdc7], [0xfdcf, 0xfdcf], [0xfdf0, 0xfdff],
    [0xfe10, 0xfe19], [0xfe30, 0xfe52], [0xfe54, 0xfe66], [0xfe68, 0xfe6b], [0xfe70, 0xfe74], [0xfe76, 0xfefc],
    [0xff01, 0xff9f], [0xffa1, 0xffbe], [0xffc2, 0xffc7], [0xffca, 0xffcf], [0xffd2, 0xffd7], [0xffda, 0xffdc],
    [0xffe0, 0xffe6], [0xffe8, 0xffee], [0xfffc, 0xfffd], [0x10000, 0x1000b], [0x1000d, 0x10026], [0x10028, 0x1003a],
    [0x1003c, 0x1003d], [0x1003f, 0x1004d], [0x10050, 0x1005d], [0x10080, 0x100fa], [0x10100, 0x10102],
    [0x10107, 0x10133], [0x10137, 0x1018e], [0x10190, 0x1019c], [0x101a0, 0x101a0], [0x101d0, 0x101fc],
    [0x10280, 0x1029c], [0x102a0, 0x102d0], [0x102e1, 0x102fb], [0x10300, 0x10323], [0x1032d, 0x1034a],
    [0x10350, 0x10375], [0x10380, 0x1039d], [0x1039f, 0x103c3], [0x103c8, 0x103d5], [0x10400, 0x1049d],
    [0x104a0, 0x104a9], [0x104b0, 0x104d3], [0x104d8, 0x104fb], [0x10500, 0x10527], [0x10530, 0x10563],
    [0x1056f, 0x1057a], [0x1057c, 0x1058a], [0x1058c, 0x10592], [0x10594, 0x10595], [0x10597, 0x105a1],
    [0x105a3, 0x105b1], [0x105b3, 0x105b9], [0x105bb, 0x105bc], [0x105c0, 0x105f3], [0x10600, 0x10736],
    [0x10740, 0x10755], [0x10760, 0x10767], [0x10780, 0x10785], [0x10787, 0x107b0], [0x107b2, 0x107ba],
    [0x10800, 0x10805], [0x10808, 0x10808], [0x1080a, 0x10835], [0x10837, 0x10838], [0x1083c, 0x1083c],
    [0x1083f, 0x10855], [0x10857, 0x1089e], [0x108a7, 0x108af], [0x108e0, 0x108f2], [0x108f4, 0x108f5],
    [0x108fb, 0x1091b], [0x1091f, 0x10939], [0x1093f, 0x1093f], [0x10980, 0x109b7], [0x109bc, 0x109cf],
    [0x109d2, 0x10a00], [0x10a10, 0x10a13], [0x10a15, 0x10a17], [0x10a19, 0x10a35], [0x10a40, 0x10a48],
    [0x10a50, 0x10a58], [0x10a60, 0x10a9f], [0x10ac0, 0x10ae4], [0x10aeb, 0x10af6], [0x10b00, 0x10b35],
    [0x10b39, 0x10b55], [0x10b58, 0x10b72], [0x10b78, 0x10b91], [0x10b99, 0x10b9c], [0x10ba9, 0x10baf],
    [0x10c00, 0x10c48], [0x10c80, 0x10cb2], [0x10cc0, 0x10cf2], [0x10cfa, 0x10d23], [0x10d30, 0x10d39],
    [0x10d40, 0x10d65], [0x10d6e, 0x10d85], [0x10d8e, 0x10d8f], [0x10e60, 0x10e7e], [0x10e80, 0x10ea9],
    [0x10ead, 0x10ead], [0x10eb0, 0x10eb1], [0x10ec2, 0x10ec4], [0x10f00, 0x10f27], [0x10f30, 0x10f45],
    [0x10f51, 0x10f59], [0x10f70, 0x10f81], [0x10f86, 0x10f89], [0x10fb0, 0x10fcb], [0x10fe0, 0x10ff6],
    [0x11003, 0x11037], [0x11047, 0x1104d], [0x11052, 0x1106f], [0x11071, 0x11072], [0x11075, 0x11075],
    [0x11083, 0x110af], [0x110bb, 0x110bc], [0x110be, 0x110c1], [0x110d0, 0x110e8], [0x110f0, 0x110f9],
    [0x11103, 0x11126], [0x11136, 0x11144], [0x11147, 0x11147], [0x11150, 0x11172], [0x11174, 0x11176],
    [0x11183, 0x111b2], [0x111c1, 0x111c8], [0x111cd, 0x111cd], [0x111d0, 0x111df], [0x111e1, 0x111f4],
    [0x11200, 0x11211], [0x11213, 0x1122b], [0x11238, 0x1123d], [0x1123f, 0x11240], [0x11280, 0x11286],
    [0x11288, 0x11288], [0x1128a, 0x1128d], [0x1128f, 0x1129d], [0x1129f, 0x112a9], [0x112b0, 0x112de],
    [0x112f0, 0x112f9], [0x11305, 0x1130c], [0x1130f, 0x11310], [0x11313, 0x11328], [0x1132a, 0x11330],
    [0x11332, 0x11333], [0x11335, 0x11339], [0x1133d, 0x1133d], [0x11350, 0x11350], [0x1135d, 0x11361],
    [0x11380, 0x11389], [0x1138b, 0x1138b], [0x1138e, 0x1138e], [0x11390, 0x113b5], [0x113b7, 0x113b7],
    [0x113d1, 0x113d1], [0x113d3, 0x113d5], [0x113d7, 0x113d8], [0x11400, 0x11434], [0x11447, 0x1145b],
    [0x1145d, 0x1145d], [0x1145f, 0x11461], [0x11480, 0x114af], [0x114c4, 0x114c7], [0x114d0, 0x114d9],
    [0x11580, 0x115ae], [0x115c1, 0x115db], [0x11600, 0x1162f], [0x11641, 0x11644], [0x11650, 0x11659],
    [0x11660, 0x1166c], [0x11680, 0x116aa], [0x116b8, 0x116b9], [0x116c0, 0x116c9], [0x116d0, 0x116e3],
    [0x11700, 0x1171a], [0x11730, 0x11746], [0x11800, 0x1182b], [0x1183b, 0x1183b], [0x118a0, 0x118f2],
    [0x118ff, 0x11906], [0x11909, 0x11909], [0x1190c, 0x11913], [0x11915, 0x11916], [0x11918, 0x1192f],
    [0x1193f, 0x1193f], [0x11941, 0x11941], [0x11944, 0x11946], [0x11950, 0x11959], [0x119a0, 0x119a7],
    [0x119aa, 0x119d0], [0x119e1, 0x119e3], [0x11a00, 0x11a00], [0x11a0b, 0x11a32], [0x11a3a, 0x11a3a],
    [0x11a3f, 0x11a46], [0x11a50, 0x11a50], [0x11a5c, 0x11a89], [0x11a9a, 0x11aa2], [0x11ab0, 0x11af8],
    [0x11b00, 0x11b09], [0x11bc0, 0x11be1], [0x11bf0, 0x11bf9], [0x11c00, 0x11c08], [0x11c0a, 0x11c2e],
    [0x11c40, 0x11c45], [0x11c50, 0x11c6c], [0x11c70, 0x11c8f], [0x11d00, 0x11d06], [0x11d08, 0x11d09],
    [0x11d0b, 0x11d30], [0x11d46, 0x11d46], [0x11d50, 0x11d59], [0x11d60, 0x11d65], [0x11d67, 0x11d68],
    [0x11d6a, 0x11d89], [0x11d98, 0x11d98], [0x11da0, 0x11da9], [0x11ee0, 0x11ef2], [0x11ef7, 0x11ef8],
    [0x11f02, 0x11f02], [0x11f04, 0x11f10], [0x11f12, 0x11f33], [0x11f43, 0x11f59], [0x11fb0, 0x11fb0],
    [0x11fc0, 0x11ff1], [0x11fff, 0x12399], [0x12400, 0x1246e], [0x12470, 0x12474], [0x12480, 0x12543],
    [0x12f90, 0x12ff2], [0x13000, 0x1342f], [0x13441, 0x13446], [0x13460, 0x143fa], [0x14400, 0x14646],
    [0x16100, 0x1611d], [0x16130, 0x16139], [0x16800, 0x16a38], [0x16a40, 0x16a5e], [0x16a60, 0x16a69],
    [0x16a6e, 0x16abe], [0x16ac0, 0x16ac9], [0x16ad0, 0x16aed], [0x16af5, 0x16af5], [0x16b00, 0x16b2f],
    [0x16b37, 0x16b45], [0x16b50, 0x16b59], [0x16b5b, 0x16b61], [0x16b63, 0x16b77], [0x16b7d, 0x16b8f],
    [0x16d40, 0x16d79], [0x16e40, 0x16e9a], [0x16f00, 0x16f4a], [0x16f50, 0x16f50], [0x16f93, 0x16f9f],
    [0x16fe0, 0x16fe3], [0x17000, 0x187f7], [0x18800, 0x18cd5], [0x18cff, 0x18d08], [0x1aff0, 0x1aff3],
    [0x1aff5, 0x1affb], [0x1affd, 0x1affe], [0x1b000, 0x1b122], [0x1b132, 0x1b132], [0x1b150, 0x1b152],
    [0x1b155, 0x1b155], [0x1b164, 0x1b167], [0x1b170, 0x1b2fb], [0x1bc00, 0x1bc6a], [0x1bc70, 0x1bc7c],
    [0x1bc80, 0x1bc88], [0x1bc90, 0x1bc99], [0x1bc9c, 0x1bc9c], [0x1bc9f, 0x1bc9f], [0x1cc00, 0x1ccf9],
    [0x1cd00, 0x1ceb3], [0x1cf50, 0x1cfc3], [0x1d000, 0x1d0f5], [0x1d100, 0x1d126], [0x1d129, 0x1d164],
    [0x1d16a, 0x1d16c], [0x1d183, 0x1d184], [0x1d18c, 0x1d1a9], [0x1d1ae, 0x1d1ea], [0x1d200, 0x1d241],
    [0x1d245, 0x1d245], [0x1d2c0, 0x1d2d3], [0x1d2e0, 0x1d2f3], [0x1d300, 0x1d356], [0x1d360, 0x1d378],
    [0x1d400, 0x1d454], [0x1d456, 0x1d49c], [0x1d49e, 0x1d49f], [0x1d4a2, 0x1d4a2], [0x1d4a5, 0x1d4a6],
    [0x1d4a9, 0x1d4ac], [0x1d4ae, 0x1d4b9], [0x1d4bb, 0x1d4bb], [0x1d4bd, 0x1d4c3], [0x1d4c5, 0x1d505],
    [0x1d507, 0x1d50a], [0x1d50d, 0x1d514], [0x1d516, 0x1d51c], [0x1d51e, 0x1d539], [0x1d53b, 0x1d53e],
    [0x1d540, 0x1d544], [0x1d546, 0x1d546], [0x1d54a, 0x1d550], [0x1d552, 0x1d6a5], [0x1d6a8, 0x1d7cb],
    [0x1d7ce, 0x1d9ff], [0x1da37, 0x1da3a], [0x1da6d, 0x1da74], [0x1da76, 0x1da83], [0x1da85, 0x1da8b],
    [0x1df00, 0x1df1e], [0x1df25, 0x1df2a], [0x1e030, 0x1e06d], [0x1e100, 0x1e12c], [0x1e137, 0x1e13d],
    [0x1e140, 0x1e149], [0x1e14e, 0x1e14f], [0x1e290, 0x1e2ad], [0x1e2c0, 0x1e2eb], [0x1e2f0, 0x1e2f9],
    [0x1e2ff, 0x1e2ff], [0x1e4d0, 0x1e4eb], [0x1e4f0, 0x1e4f9], [0x1e5d0, 0x1e5ed], [0x1e5f0, 0x1e5fa],
    [0x1e5ff, 0x1e5ff], [0x1e7e0, 0x1e7e6], [0x1e7e8, 0x1e7eb], [0x1e7ed, 0x1e7ee], [0x1e7f0, 0x1e7fe],
    [0x1e800, 0x1e8c4], [0x1e8c7, 0x1e8cf], [0x1e900, 0x1e943], [0x1e94b, 0x1e94b], [0x1e950, 0x1e959],
    [0x1e95e, 0x1e95f], [0x1ec71, 0x1ecb4], [0x1ed01, 0x1ed3d], [0x1ee00, 0x1ee03], [0x1ee05, 0x1ee1f],
    [0x1ee21, 0x1ee22], [0x1ee24, 0x1ee24], [0x1ee27, 0x1ee27], [0x1ee29, 0x1ee32], [0x1ee34, 0x1ee37],
    [0x1ee39, 0x1ee39], [0x1ee3b, 0x1ee3b], [0x1ee42, 0x1ee42], [0x1ee47, 0x1ee47], [0x1ee49, 0x1ee49],
    [0x1ee4b, 0x1ee4b], [0x1ee4d, 0x1ee4f], [0x1ee51, 0x1ee52], [0x1ee54, 0x1ee54], [0x1ee57, 0x1ee57],
    [0x1ee59, 0x1ee59], [0x1ee5b, 0x1ee5b], [0x1ee5d, 0x1ee5d], [0x1ee5f, 0x1ee5f], [0x1ee61, 0x1ee62],
    [0x1ee64, 0x1ee64], [0x1ee67, 0x1ee6a], [0x1ee6c, 0x1ee72], [0x1ee74, 0x1ee77], [0x1ee79, 0x1ee7c],
    [0x1ee7e, 0x1ee7e], [0x1ee80, 0x1ee89], [0x1ee8b, 0x1ee9b], [0x1eea1, 0x1eea3], [0x1eea5, 0x1eea9],
    [0x1eeab, 0x1eebb], [0x1eef0, 0x1eef1], [0x1f000, 0x1f02b], [0x1f030, 0x1f093], [0x1f0a0, 0x1f0ae],
    [0x1f0b1, 0x1f0bf], [0x1f0c1, 0x1f0cf], [0x1f0d1, 0x1f0f5], [0x1f100, 0x1f1ad], [0x1f1e6, 0x1f202],
    [0x1f210, 0x1f23b], [0x1f240, 0x1f248], [0x1f250, 0x1f251], [0x1f260, 0x1f265], [0x1f300, 0x1f6d7],
    [0x1f6dc, 0x1f6ec], [0x1f6f0, 0x1f6fc], [0x1f700, 0x1f776], [0x1f77b, 0x1f7d9], [0x1f7e0, 0x1f7eb],
    [0x1f7f0, 0x1f7f0], [0x1f800, 0x1f80b], [0x1f810, 0x1f847], [0x1f850, 0x1f859], [0x1f860, 0x1f887],
    [0x1f890, 0x1f8ad], [0x1f8b0, 0x1f8bb], [0x1f8c0, 0x1f8c1], [0x1f900, 0x1fa53], [0x1fa60, 0x1fa6d],
    [0x1fa70, 0x1fa7c], [0x1fa80, 0x1fa89], [0x1fa8f, 0x1fac6], [0x1face, 0x1fadc], [0x1fadf, 0x1fae9],
    [0x1faf0, 0x1faf8], [0x1fb00, 0x1fb92], [0x1fb94, 0x1fbf9], [0x20000, 0x2a6df], [0x2a700, 0x2b739],
    [0x2b740, 0x2b81d], [0x2b820, 0x2cea1], [0x2ceb0, 0x2ebe0], [0x2ebf0, 0x2ee5d], [0x2f800, 0x2fa1d],
    [0x30000, 0x3134a], [0x31350, 0x323af],
];
