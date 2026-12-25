// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The shapes the ship design checks share: the game's own checks (the ship-* files) and Drydock's collision
//! diagnostics (diagnostics_collision.rs) (checks/problem.ts).

use crate::api::plain;
use crate::checks::blueprint_v2::CompressedSizeCheck;
use crate::checks::calc::CalculatedValues;
use crate::checks::report::ShipReport;
use crate::format::errors::SohError;
use crate::format::parts::PartId;
use crate::js::jsnum::to_locale_en_us;
use crate::model::args::FromValue;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const M3: &str = "m³";

#[derive(Clone)]
pub struct CheckResult {
    pub problems: Vec<Problem>,
    pub report: Option<Arc<ShipReport>>,
    pub calculated: Option<CalculatedValues>,
    pub not_checkable: Vec<NotCheckable>,
    /// True when a problem found here blocks finalize.
    pub finalize_blocked: bool,
    /// True when every check that can block finalize ran.
    pub complete: bool,
    /// The design's memory as the size checks estimate it (checks/ship-systems.ts, estimateMemoryUsage: bytes, null when the design can't be written or a part doesn't decode) and the game's limit (MAX_MEMORY_BYTES).
    pub memory: Option<CheckResultMemory>,
    /// The game's compressed-size check as the size checks made it (checks/blueprint-v2.ts, compressedSizeCheck as an exact-zstd client, its old figure from the check's compressor).
    pub compressed: Option<CompressedSizeCheck>,
}

#[derive(Clone)]
pub struct Problem {
    pub id: String,
    pub severity: Severity,
    pub blocks_finalize: bool,
    pub source: ProblemSource,
    pub shown_by_game: bool,
    pub title: String,
    pub detail: String,
    pub fix: String,
    pub parts: Vec<PartId>,
    pub points: Option<Vec<Vec3>>,
    /// The repair for this kind of problem; it may refuse in a given design.
    pub repair: Option<String>,
    /// What it does to the ship, where the check measured it; else the table of checks/causes.rs has it, by the id.
    pub weight: Option<Weight>,
    /// How far, deep, wide or high it is, in feet, where that is worth a word.
    pub far: Option<f64>,
}

impl Problem {
    pub fn weighing(self, w: Weight) -> Problem {
        Problem { weight: Some(w), ..self }
    }

    pub fn by(self, ft: f64) -> Problem {
        Problem { far: Some(ft), ..self }
    }
}

named! {
    /// What a finding does to the ship, the worst first.
    pub enum Weight {
        /// The game won't finalize the ship.
        Stops = "stops",
        /// Something doesn't work in play.
        Breaks = "breaks",
        /// It only shows.
        Shows = "shows",
        /// Nobody would notice: told on asking alone.
        Detail = "detail",
    }
}

impl Weight {
    /// The worst first.
    pub fn order(self) -> u8 {
        self as u8
    }
}

named! {
    pub enum Severity {
        Error = "error",
        Warning = "warning",
        Note = "note",
    }
}

named! {
    pub enum ProblemSource {
        Game = "game",
        Designer = "designer",
    }
}

#[derive(Clone)]
pub struct NotCheckable {
    pub id: String,
    pub reason: String,
    /// True when the check, had it run, could raise a problem that blocks finalize.
    pub blocks_finalize: bool,
}

#[derive(Clone)]
pub struct CheckResultMemory {
    pub bytes: Option<f64>,
    pub limit: f64,
}

/// The text without its tags.
pub fn strip_html(s: &str) -> String {
    let (mut out, mut rest) = (String::with_capacity(s.len()), s);
    while let Some(a) = rest.find('<') {
        let Some(n) = rest[a..].find('>') else { break };
        out.push_str(&rest[..a]);
        rest = &rest[a + n + 1..];
    }
    out + rest
}

/// A whole number as the game writes it, grouped by threes with commas.
pub fn format_game_number(n: f64) -> String {
    to_locale_en_us(n, 0, 0)
}

/// A problem the game's own report raises. No parts when they are left out.
pub fn game_problem(id: &str, severity: Severity, blocks: bool, title: &str, detail: &str, fix: &str, parts: Option<&[PartId]>, points: Option<&[Vec3]>) -> Problem {
    Problem {
        id: id.to_owned(),
        severity,
        blocks_finalize: blocks,
        source: ProblemSource::Game,
        shown_by_game: true,
        title: title.to_owned(),
        detail: detail.to_owned(),
        fix: fix.to_owned(),
        parts: parts.unwrap_or(&[]).to_vec(),
        points: points.map(<[Vec3]>::to_vec),
        repair: None,
        weight: None,
        far: None,
    }
}

/// A problem the checks gave, handed back by the caller.
impl FromValue for Problem {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        let m = plain::object(v, place)?;
        let at = |k: &str| format!("{place}.{k}");
        let text = |k: &str| match m.get(k) {
            Some(Value::Str(s)) => Ok(s.clone()),
            Some(Value::Wtf16(u)) => Ok(String::from_utf16_lossy(u)),
            _ => Err(plain::must_be(&at(k), "text")),
        };
        let yes = |k: &str| match m.get(k) {
            Some(Value::Bool(b)) => Ok(*b),
            _ => Err(plain::must_be(&at(k), "true or false")),
        };
        let some = |k: &str| m.get(k).filter(|v| !matches!(v, Value::Undef));
        Ok(Problem {
            id: text("id")?,
            severity: Severity::from_name(&text("severity")?).ok_or_else(|| plain::must_be(&at("severity"), "error, warning or note"))?,
            blocks_finalize: yes("blocksFinalize")?,
            source: ProblemSource::from_name(&text("source")?).ok_or_else(|| plain::must_be(&at("source"), "game or designer"))?,
            shown_by_game: yes("shownByGame")?,
            title: text("title")?,
            detail: text("detail")?,
            fix: text("fix")?,
            parts: plain::ids(some("parts").unwrap_or(&Value::Null), &at("parts"))?,
            points: match some("points") {
                None => None,
                Some(Value::List(l)) => Some(l.iter().enumerate().map(|(i, p)| plain::point(p, &format!("{}[{i}]", at("points")))).collect::<Result<_, _>>()?),
                Some(_) => return Err(plain::must_be(&at("points"), "a list")),
            },
            repair: some("repair").map(|_| text("repair")).transpose()?,
            weight: match some("weight") {
                None => None,
                Some(_) => Some(Weight::from_name(&text("weight")?).ok_or_else(|| plain::must_be(&at("weight"), "stops, breaks, shows or detail"))?),
            },
            far: match some("far") {
                None => None,
                Some(Value::Num(x)) => Some(*x),
                Some(_) => return Err(plain::must_be(&at("far"), "a number")),
            },
        })
    }
}

/// A problem of Drydock's own, which the game doesn't show and which never blocks Finalize.
pub fn designer(id: &str, severity: Severity, title: String, detail: String, fix: String, parts: &[PartId]) -> Problem {
    Problem { id: id.to_owned(), severity, blocks_finalize: false, source: ProblemSource::Designer, shown_by_game: false, title, detail, fix, parts: parts.to_vec(), points: None, repair: None, weight: None, far: None }
}
