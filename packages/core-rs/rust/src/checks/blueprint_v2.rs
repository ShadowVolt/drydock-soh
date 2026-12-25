// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! The game's blueprint v2 compressed-size check (checks/blueprint-v2.ts; AuBpV2, OpenShoresMain@1c4a45c
//! src/lib/data/designs/aubpv2.h and aubpv2.cpp): PrepareSize, FinishSize and Judge in that order, with CompressBound,
//! Percent and ApplyClientMargin. The old figure is qCompress(Pack()); the v2 figure is the design packed with every face
//! list in the v2 layout (format/face_list_v2.rs), compressed with zstd 1.5.7, the game's own release, plus the v2 header.
//! Drydock judges as a client whose zstd is exactly the server's, which it is.

use crate::boundary;
use crate::format::design::{encode_design_with_parts, Design, DesignType, Encoded};
use crate::format::errors::{SohError, FACE_LIST_V2_ERROR};
use crate::format::payload_v2::v2_payload;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// AuBpV2::SizeCheck (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:57-77), by field, without the payload; -1 where the game's field is -1 (not measured).
#[derive(Clone)]
pub struct CompressedSizeCheck {
    pub rule: SizeRule,
    pub limit: f64,
    pub ceiling: f64,
    pub zlib: f64,
    pub v2: f64,
    pub v2_bound: f64,
    pub v2_estimate: f64,
    pub codec: CompressedSizeCheckCodec,
    pub ok: bool,
    pub percent: f64,
    pub shown: f64,
    pub shown_limit: f64,
    pub report_error: bool,
    pub caveat: String,
    /// False when the figure past the bound is the per-edit one: the level-3 frame in place of the level-19 size the game makes there (compressedSizeCheck with `exact: false`); a check with `exact` true follows with the game's figure.
    pub exact: bool,
}

named! {
    /// Rule (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:43-48): 'old', the old figure alone against the limit; 'new', the server's (the v2 figure against the limit, the old one against the ceiling); 'client', the new rule with ...
    pub enum SizeRule {
        Old = "old",
        New = "new",
        Client = "client",
    }
}

named! {
    /// AuBpV2::SizeCheck (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:57-77), by field, without the payload; -1 where the game's field is -1 (not measured).
    pub enum CompressedSizeCheckCodec {
        None = "none",
        Zstd = "zstd",
        Zlib = "zlib",
    }
}

/// A zlib compressor for the old figure, with the name the caveat gives it: one value, so the caveat can't name a different compressor from the one that ran.
pub struct Compressor<'a> {
    /// Compresses a blueprint payload to a zlib stream (RFC 1950), as qCompress does at its default level.
    pub compress: Box<dyn Fn(&[u8]) -> Vec<u8> + 'a>,
    /// What it is, as the caveat says it, for example "Node's zlib (level 6)".
    pub name: String,
}

/// What compressedSizeCheck takes.
#[derive(Clone, Default)]
pub struct CompressedSizeOptions {
    pub rule: Option<SizeRule>,
    /// An old figure (qCompress(Pack()) with its 4-byte prefix) already made.
    pub zlib: Option<f64>,
    /// False on the edit path: past the bound the level-3 frame stands in for the level-19 size, which takes seconds on a large payload; the result says so (`exact` false).
    pub exact: Option<bool>,
}

// ------------------------------------------------------------------ the game's compressors

/// What compresses a payload: the game's zlib 1.3.2 or its zstd 1.5.7.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Codec {
    Zlib,
    Zstd,
}

/// The one place both compressors come in: the length of the zlib stream or the zstd frame of `payload` at a level, None
/// where the compressor fails. The host has both (boundary.rs); with no host, in cargo test, it refuses by name.
fn compressed_len(codec: Codec, level: i32, payload: &[u8]) -> Result<Option<usize>, SohError> {
    match codec {
        // qCompress writes its 4-byte length alone for an empty payload, with no stream after it (asked of the client's
        // own Qt5Core.dll, 5.15.19).
        Codec::Zlib if payload.is_empty() => Ok(Some(0)),
        Codec::Zlib => boundary::zlib_size(payload, level),
        Codec::Zstd => boundary::zstd_size(payload, level),
    }
}

/// qCompress's default level: zlib's -1, which is 6 (qbytearray.cpp; zlib.h Z_DEFAULT_COMPRESSION).
const QCOMPRESS_LEVEL: i32 = 6;

/// The name of the compressor the old figure is made with when the caller gives none, as the caveat says it.
/// It is the game's own, so the caveat it gives calls neither figure an estimate.
pub const DEFAULT_COMPRESSOR_NAME: &str = "zlib 1.3.2 (level 6)";

/// The zstd the server and the client compress with (blueprint-v2.ts).
pub const SERVER_ZSTD_VERSION: f64 = 10507.0;
/// HeaderSize (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:21): the v2 blob's header, counted in every v2 size.
pub const BP_V2_HEADER_SIZE: f64 = 14.0;
/// MaxPayload (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:22): a v2 payload past this fails, and the old figure
/// stands for v2.
const MAX_PAYLOAD: usize = 512 * 1024 * 1024;
/// SizeLevelZstd, EstimateLevelZstd, ClientMargin (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:50-55).
pub const SIZE_LEVEL_ZSTD: i32 = 19;
pub const ESTIMATE_LEVEL_ZSTD: i32 = 3;
const CLIENT_MARGIN: f64 = 2.0;
/// AuScReport::CompressedSizeLimit (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:338-341).
const SPACECRAFT_LIMIT: f64 = 14_000_000.0;
/// AuBdReport::CompressedSizeLimit (OpenShoresMain@1c4a45c src/lib/data/designs/aubdreport.cpp:314-317).
const BUILDING_LIMIT: f64 = 7_000_000.0;

/// Said with the compressed problem when its figure is the quick one from the edit path (`exact` false).
pub const QUICK_FIGURE_NOTE: &str = "The blueprint v2 size behind this is an estimate (zstd at level 3). Drydock works out the game's own, at level 19, when it could matter, and at Finalize.";

/// The near-limit warning's title. Draft wording for the owner's text pass.
pub const COMPRESSED_NEAR_LIMIT_TEXT: &str = "The game measures images and door states slightly differently, so it may refuse this design.";

/// CompressBound (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:79-83): zstd's bound for a payload of `size` bytes.
pub fn compress_bound(size: f64) -> f64 {
    let block = 128.0 * 1024.0;
    size + (size / 256.0).floor() + if size < block { ((block - size) / 2048.0).floor() } else { 0.0 }
}

/// Percent (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:85-91): `size` in whole hundredths of `limit`, truncated.
pub fn size_percent(size: f64, limit: f64) -> f64 {
    let step = (limit / 100.0).trunc();
    (size / if step < 1.0 { 1.0 } else { step }).trunc()
}

/// ApplyClientMargin (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:93-98): 2% off the ceiling, and off the limit
/// unless the client's zstd is the server's.
pub fn apply_client_margin(mut c: CompressedSizeCheck, exact_zstd: bool) -> CompressedSizeCheck {
    c.ceiling -= ((c.ceiling * CLIENT_MARGIN) / 100.0).trunc();
    if !exact_zstd {
        c.limit -= ((c.limit * CLIENT_MARGIN) / 100.0).trunc();
    }
    c
}

/// Judge (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.h:100-121), then ReportError (:73-76): ok, the percent and the
/// figure shown.
pub fn judge_size(mut j: CompressedSizeCheck) -> CompressedSizeCheck {
    j.shown = j.zlib;
    if j.rule == SizeRule::Old {
        j.shown_limit = j.limit;
        j.percent = size_percent(j.zlib, j.limit);
        j.ok = j.zlib <= j.limit;
        j.report_error = j.percent > 100.0;
        return j;
    }
    j.shown_limit = j.ceiling;
    j.percent = size_percent(j.zlib, j.ceiling);
    let v2_ok = if j.v2 >= 0.0 { j.v2 <= j.limit } else { j.v2_bound >= 0.0 && j.v2_bound <= j.limit };
    j.ok = v2_ok && j.zlib <= j.ceiling;
    let v2 = if j.v2 >= 0.0 { j.v2 } else { j.v2_estimate };
    if v2 >= 0.0 && size_percent(v2, j.limit) >= j.percent {
        j.shown = v2;
        j.shown_limit = j.limit;
        j.percent = size_percent(v2, j.limit);
    }
    j.report_error = !j.ok;
    j
}

/// What the figures rest on, for the problem's detail: both compressors are the game's own, unless a caller gave another zlib
/// compressor, which it names. The TypeScript core's words named Qt's bundled zlib and called its own figure an estimate;
/// the client's Qt links vanilla zlib 1.3.2 (zlib1.dll), which makes this one. The harness lists the difference
///.
pub fn compressed_caveat(zlib_name: &str) -> String {
    let made = if zlib_name == DEFAULT_COMPRESSOR_NAME {
        "Both figures are made as the game makes them, with its own compressors at its own levels: zstd 1.5.7 for the blueprint v2 \
         figure and zlib 1.3.2 for the old one."
            .to_owned()
    } else {
        format!(
            "The blueprint v2 figure is made as the game makes it: zstd 1.5.7, the game's release, at the game's level. The old figure \
             is an estimate: it was compressed with {zlib_name}, whose output can differ slightly from the game's (qCompress, \
             zlib 1.3.2, level 6)."
        )
    };
    format!(
        "{made} When the game opens the file it writes custom images again with its own PNG writer, \
         and a door's, gear's, lift's or turret's states in its own order, so its figure for the saved file can differ \
         slightly from this one (under 1% on the samples measured)."
    )
}

// ------------------------------------------------------------------ the figures kept on a design

/// The compressed-size figures made for a design: an undo gets its design's figures back, and a closed design's go with it.
#[derive(Default)]
pub struct SizesMade {
    /// The old figure by the default compressor.
    old: OnceLock<f64>,
    /// The checks, by what was asked.
    checks: Mutex<Vec<(CompressedSizeOptions, CompressedSizeCheck)>>,
    /// The v2 sizes by codec and level: they hang on the payload alone, not on the rule.
    v2: Mutex<Vec<(Codec, i32, f64)>>,
}

fn made(d: &Design) -> &SizesMade {
    &d.memo.get_or_init(Box::default).sizes
}

/// The same ask: the rule, the old figure given, and whether the quick figure will do.
fn same_ask(a: &CompressedSizeOptions, b: &CompressedSizeOptions) -> bool {
    let rule = |o: &CompressedSizeOptions| o.rule.unwrap_or(SizeRule::Client);
    rule(a) == rule(b) && a.zlib == b.zlib && (a.exact == Some(false)) == (b.exact == Some(false))
}

fn held(d: &Design, opts: &CompressedSizeOptions) -> Option<CompressedSizeCheck> {
    let all = made(d).checks.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|(o, _)| same_ask(o, opts)).map(|(_, c)| c.clone())
}

/// Compress for a v2 size (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:291-309): zstd's frame, or zlib's qCompress,
/// plus the header; None when zstd fails, as the game's is (`ZSTD_isError`), which is not kept (370-377).
fn v2_size(d: &Design, payload: &[u8], codec: Codec, level: i32) -> Result<Option<f64>, SohError> {
    let kept = |all: &Mutex<Vec<(Codec, i32, f64)>>| all.lock().unwrap_or_else(PoisonError::into_inner).iter().find(|x| (x.0, x.1) == (codec, level)).map(|x| x.2);
    if let Some(n) = kept(&made(d).v2) {
        return Ok(Some(n));
    }
    let Some(n) = compressed_len(codec, level, payload)? else { return Ok(None) };
    let n = BP_V2_HEADER_SIZE + if codec == Codec::Zlib { 4.0 } else { 0.0 } + n as f64;
    made(d).v2.lock().unwrap_or_else(PoisonError::into_inner).push((codec, level, n));
    Ok(Some(n))
}

/// 4 + the length of `payload` (the design's, as encode_design gives it) compressed by the default compressor: the old
/// figure, kept on the design, since the palette report, Auto density and the checks all ask for it.
pub fn old_figure(d: &Arc<Design>, payload: &[u8]) -> Result<f64, SohError> {
    let old = &made(d).old;
    if let Some(n) = old.get() {
        return Ok(*n);
    }
    let n = compressed_len(Codec::Zlib, QCOMPRESS_LEVEL, payload)?.ok_or_else(|| SohError::new("the design's bytes can't be compressed"))?;
    Ok(*old.get_or_init(|| 4.0 + n as f64))
}

// ------------------------------------------------------------------ the check

/// AuBpV2::CheckSize (OpenShoresMain@1c4a45c src/lib/data/designs/aubpv2.cpp:466-471) for a design: PrepareSize (413-441),
/// FinishSize (443-463), then Judge. Rule 'client' by default, as a client with the server's own zstd, so the ceiling takes
/// the 2% margin and the limit stays; the v2 figure is the header plus the frame, an estimate at level 3 when the payload's
/// bound fits the limit, else the size at level 19 (zlib 9 when zstd fails there, as FinishSize falls back). `zlib` reuses an
/// old figure already made. A face list the game's encoder refuses makes the v2 figure the old one (429-436). Refuses when
/// the design can't be written.
pub fn compressed_size_check(d: &Arc<Design>, opts: &CompressedSizeOptions) -> Result<CompressedSizeCheck, SohError> {
    match held(d, opts) {
        Some(c) => Ok(c),
        None => compressed_size_check_of(d, &encode_design_with_parts(d)?, opts),
    }
}

/// compressed_size_check with the design's old payload and its parts' places in it (encode_design_with_parts) already made.
pub fn compressed_size_check_of(d: &Arc<Design>, old: &Encoded, opts: &CompressedSizeOptions) -> Result<CompressedSizeCheck, SohError> {
    if let Some(c) = held(d, opts) {
        return Ok(c);
    }
    let c = check_now(d, old, opts)?;
    made(d).checks.lock().unwrap_or_else(PoisonError::into_inner).push((opts.clone(), c.clone()));
    Ok(c)
}

fn check_now(d: &Arc<Design>, old: &Encoded, opts: &CompressedSizeOptions) -> Result<CompressedSizeCheck, SohError> {
    // PrepareSize (413-441). An item design (BLUEPRINT_Item) takes the old rule; core reads no item designs.
    let rule = opts.rule.unwrap_or(SizeRule::Client);
    let limit = if d.head.design_type == DesignType::Building { BUILDING_LIMIT } else { SPACECRAFT_LIMIT };
    let mut c = CompressedSizeCheck {
        rule,
        limit,
        ceiling: limit * 2.0,
        zlib: 0.0,
        v2: -1.0,
        v2_bound: -1.0,
        v2_estimate: -1.0,
        codec: CompressedSizeCheckCodec::None,
        ok: false,
        percent: 0.0,
        shown: 0.0,
        shown_limit: 0.0,
        report_error: false,
        caveat: compressed_caveat(DEFAULT_COMPRESSOR_NAME),
        exact: true,
    };
    // HasZstd and ExactZstd (391-394): the module's own zstd is ServerZstdVersion.
    if rule == SizeRule::Client {
        c = apply_client_margin(c, true);
    }
    c.zlib = match opts.zlib {
        Some(n) => n,
        None => old_figure(d, &old.payload)?,
    };
    if rule == SizeRule::Old || c.zlib > c.ceiling {
        return Ok(judge_size(c));
    }
    let payload = match v2_payload(old, &d.parts) {
        Err(e) if e.kind != FACE_LIST_V2_ERROR => return Err(e),
        Ok(p) if p.len() <= MAX_PAYLOAD => p,
        _ => {
            c.v2 = c.zlib;
            return Ok(judge_size(c));
        }
    };
    c.v2_bound = BP_V2_HEADER_SIZE + compress_bound(payload.len() as f64);
    let fits = c.v2_bound <= c.limit;
    // The new rule keeps the payload only when its bound passes the limit; a client always keeps it (437-439).
    if fits && rule != SizeRule::Client {
        return Ok(judge_size(c));
    }
    // FinishSize (443-463): an estimate at level 3 under the limit, else the size at level 19, and zlib 9 when zstd fails there.
    if fits {
        c.v2_estimate = v2_size(d, &payload, Codec::Zstd, ESTIMATE_LEVEL_ZSTD)?.unwrap_or(-1.0);
        return Ok(judge_size(c));
    }
    c.codec = CompressedSizeCheckCodec::Zstd;
    // The edit path: the level-3 frame for now, marked so; the exact check makes the level-19 one.
    c.exact = opts.exact != Some(false);
    c.v2 = match v2_size(d, &payload, Codec::Zstd, if c.exact { SIZE_LEVEL_ZSTD } else { ESTIMATE_LEVEL_ZSTD })? {
        Some(n) => n,
        None => {
            c.codec = CompressedSizeCheckCodec::Zlib;
            c.exact = true;
            v2_size(d, &payload, Codec::Zlib, 9)?.unwrap_or(-1.0)
        }
    };
    Ok(judge_size(c))
}

/// How much larger than level 3's a level-19 frame is allowed for, in hundredths: zstd gives no promise that it is never
/// larger, though on every design measured it is 50% to 90% of it. Wide on purpose: a check too many costs time, one too
/// few a wrong answer.
const LEVEL_19_MARGIN: f64 = 25.0;

/// Whether the level-19 size could change what a quick check (`exact` false) shows or its verdict. It can't when the old
/// figure is the larger share of its limit even against the level-3 frame and a margin; then the hosts (check-host.ts,
/// doc-server.ts, the tools' session) don't make it once the edits settle. Finalize, a library save and a direct request make it all the same.
pub fn exact_can_matter(c: &CompressedSizeCheck) -> bool {
    if c.exact {
        return false;
    }
    let most = c.v2 + ((c.v2 * LEVEL_19_MARGIN) / 100.0).ceil();
    most > c.limit || size_percent(most, c.limit) >= size_percent(c.zlib, c.ceiling)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quick check of a spacecraft with these two sizes.
    fn quick(zlib: f64, v2: f64) -> CompressedSizeCheck {
        judge_size(apply_client_margin(
            CompressedSizeCheck {
                rule: SizeRule::Client, limit: SPACECRAFT_LIMIT, ceiling: SPACECRAFT_LIMIT * 2.0, zlib, v2, v2_bound: -1.0, v2_estimate: -1.0, codec: CompressedSizeCheckCodec::Zstd,
                ok: false, percent: 0.0, shown: 0.0, shown_limit: 0.0, report_error: false, caveat: String::new(), exact: false,
            },
            true,
        ))
    }

    #[test]
    fn the_exact_size_is_made_only_where_it_could_change_the_answer() {
        // The design of 59,262 parts: the old figure is at 30%, the v2 one at 21%, and at 26% with the margin.
        assert!(!exact_can_matter(&quick(8_357_955.0, 2_985_213.0)));
        // Within the margin of the old figure's share, and past the limit with it.
        assert!(exact_can_matter(&quick(8_357_955.0, 3_500_000.0)));
        assert!(exact_can_matter(&quick(27_000_000.0, 11_300_000.0)));
        // The v2 figure is the one shown.
        assert!(exact_can_matter(&quick(8_357_955.0, 6_000_000.0)));
        assert!(!exact_can_matter(&CompressedSizeCheck { exact: true, ..quick(8_357_955.0, 6_000_000.0) }));
    }
}
