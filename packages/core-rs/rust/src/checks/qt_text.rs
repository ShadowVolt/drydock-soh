// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The game's messages: Qt 5's QString::arg as they use it (checks/qt-text.ts). The name rule and the QChar pieces are
//! format/qt_name.rs's.

use crate::checks::problem::{format_game_number, strip_html};
use crate::js::jsnum::{is_js_whitespace, to_exponential, to_fixed, to_js_string};
use crate::planned::Makers;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

// An .arg() value: a string, an integer (filled plain for %n and grouped for %Ln) or a preformatted double.
#[derive(Clone)]
pub enum QtValue {
    Text(String),
    Number(f64),
}

/// QString::arg(double) with its defaults (format 'g', precision -1, which Qt 5 treats as 6): printf %g, so six
/// significant digits, trailing zeros dropped and an exponent of at least two digits. No grouping: that needs %L.
pub fn format_qt_double(x: f64) -> String {
    if !x.is_finite() {
        return if x.is_nan() { "nan" } else if x > 0.0 { "inf" } else { "-inf" }.to_owned();
    }
    if x == 0.0 {
        return "0".to_owned();
    }
    let strip = |s: &str| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s.to_owned() };
    let text = to_exponential(x, 5);
    let (mantissa, exp) = text.split_once('e').unwrap_or((&text, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    if !(-4..6).contains(&exp) {
        return format!("{}e{}{:02}", strip(mantissa), if exp < 0 { '-' } else { '+' }, exp.abs());
    }
    strip(&to_fixed(x, (5 - exp) as u32))
}

/// The placeholders of a template (%1 to %99, %L1 to %L99): where each starts and ends, whether it has the L, its number.
fn placeholders(s: &str) -> Vec<(usize, usize, bool, u32)> {
    let (b, mut at, mut out) = (s.as_bytes(), 0, vec![]);
    while at < b.len() {
        let start = at;
        at += 1;
        if b[start] != b'%' {
            continue;
        }
        let grouped = b.get(at) == Some(&b'L');
        let digits = at + usize::from(grouped);
        let n = b[digits..].iter().take(2).take_while(|c| c.is_ascii_digit()).count();
        if n > 0 {
            at = digits + n;
            out.push((start, at, grouped, b[digits..at].iter().fold(0, |x, c| x * 10 + u32::from(c - b'0'))));
        }
    }
    out
}

/// Chained QString::arg calls: each value replaces every occurrence of the lowest-numbered placeholder left (%1-%99, or
/// %L1-%L99). An integer is grouped (en-US) under %L and plain otherwise.
pub fn qt_arg(template: &str, values: &[QtValue]) -> String {
    let mut s = template.to_owned();
    for v in values {
        let all = placeholders(&s);
        let Some(lowest) = all.iter().map(|p| p.3).min() else { break };
        let (mut out, mut from) = (String::with_capacity(s.len()), 0);
        for (start, end, grouped, _) in all.into_iter().filter(|p| p.3 == lowest) {
            out.push_str(&s[from..start]);
            match v {
                QtValue::Text(t) => out.push_str(t),
                QtValue::Number(n) if grouped => out.push_str(&format_game_number(*n)),
                QtValue::Number(n) => out.push_str(&to_js_string(n.trunc())),
            }
            from = end;
        }
        out.push_str(&s[from..]);
        s = out;
    }
    s
}

const SPLIT: char = '\u{1}';

/// Fills a game message whose first sentence is the title and the rest the detail, stripping the HTML.
pub fn message(title: &str, detail: &str, values: &[QtValue]) -> [String; 2] {
    let filled = qt_arg(&format!("{}{SPLIT}{}", strip_html(title), strip_html(detail)), values);
    // The template's own split is always there.
    let (title, detail) = filled.rsplit_once(SPLIT).unwrap_or((&filled, ""));
    [title.to_owned(), detail.trim_end_matches(is_js_whitespace).to_owned()]
}

impl From<&str> for QtValue {
    fn from(s: &str) -> QtValue {
        QtValue::Text(s.to_owned())
    }
}
impl From<&String> for QtValue {
    fn from(s: &String) -> QtValue {
        QtValue::Text(s.clone())
    }
}
impl From<f64> for QtValue {
    fn from(x: f64) -> QtValue {
        QtValue::Number(x)
    }
}
impl From<crate::format::parts::PartId> for QtValue {
    fn from(id: crate::format::parts::PartId) -> QtValue {
        QtValue::Number(f64::from(id.0))
    }
}

/// `message` with its values of any kind: `tr!("%1 %2 has no group.", "", name, id)`.
macro_rules! tr {
    ($title:expr, $detail:expr $(, $v:expr)* $(,)?) => {
        $crate::checks::qt_text::message($title, $detail, &[$($crate::checks::qt_text::QtValue::from($v)),*])
    };
}
pub(crate) use tr;
