// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The four fields of the game's Spacecraft Design Properties dialog that a player names and describes the design with
//! (format/design-fields.ts; OpenShoresMain@063e763
//! src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:41-120): the design name, the description, the structure and
//! the streamlining. Where each is stored: the name in AuDesign's m_Name (written at OpenShoresMain@063e763
//! src/lib/data/designs/audesign.cpp:227-230, design.rs), the description in m_Description (OpenShoresMain@063e763
//! src/lib/data/designs/audesign.cpp:238, header.rs), the structure and streamlining in AuScDesign's m_Structure and
//! m_Streamline (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:753-754, props.rs). The designer loads all
//! four from the file as they are (DaDesigner::LoadedFromFile clones the design, OpenShoresMain@063e763
//! src/lib/atom/entities/design/dadesigner.cpp:1836-1884) and the dialog shows them from it
//! (AuDesignerView::DesignerProperties, OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:14640-14778).
//! What this file adds is the dialog's rules: which values it can show and accept.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::props::{decode_props, DesignProps};
use crate::format::qt_name::{is_name_valid, is_qt_print, is_qt_space, qt_simplified, qt_trimmed, MAX_NAME_LENGTH, NOT_IN_NAME, NOT_IN_TEXT};
use crate::js::json::{string_value, stringify};
use crate::js::jsnum::is_js_whitespace;
use crate::wire::Value;

/// A name and its number, as the dialog offers them.
pub type Choice = (&'static str, u8);

/// The structures the dialog offers (OpenShoresMain@063e763
/// src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:67-71), with the game's numbers (SPACECRAFT_STRUCTURE,
/// OpenShoresMain@063e763 src/lib/util/audef.h:729-737). The others are SC_Hull 0, a powerless hull, and SC_Deprecated
/// 3: the dialog finds no entry for them, so its Structure box is empty and its Ok button stays off until one is picked
/// (EnableControls, OpenShoresMain@063e763 src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:826-834), and the
/// design analysis calls the design INVALID (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1755-1769).
pub const SPACECRAFT_STRUCTURES: [Choice; 3] = [("Starship", 1), ("Spaceship", 2), ("Station", 4)];

/// The streamlining the dialog offers, by the names it shows (StreamlineName, OpenShoresMain@063e763
/// src/lib/util/audef.h:2137-2151; STREAMLINE, OpenShoresMain@063e763 src/lib/util/audef.h:719-727). It leaves out
/// SLINE_Subterranean 4 (OpenShoresMain@063e763
/// src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:95-97).
pub const STREAMLINING: [Choice; 4] = [("Unstreamlined", 0), ("Atmospheric", 1), ("Sea Surface", 2), ("Submersible", 3)];

/// How a ship lands, by our short names (the dialog's LandingOrientationName says "Land on Belly, with +Z Up" and "Land on
/// Tail, with +Y Up", OpenShoresMain@063e763 src/lib/util/audef.h:1965-1976; LANDING_ORIENT,
/// OpenShoresMain@063e763 src/lib/util/audef.h:480-485).
pub const LANDING_ORIENTATIONS: [Choice; 2] = [("Belly", 0), ("Tail", 1)];

/// How a station is turned when it is put in orbit, by the names the dialog shows (StationOrientationName,
/// OpenShoresMain@063e763 src/lib/data/designs/auscdesign.h:871-887; STATION_ORIENT, :32-42).
pub const ORBIT_ORIENTATIONS: [Choice; 7] = [("Random", 0), ("Upright", 1), ("Upside Down", 2), ("Nose Down", 3), ("Tail Down", 4), ("Port Side Down", 5), ("Starboard Side Down", 6)];

/// A value's text as a refusal shows it (JSON.stringify).
fn shown(v: &Value) -> String {
    if *v == Value::Undef { "undefined".to_owned() } else { stringify(v, None) }
}

fn choice_of(table: &[Choice], v: &Value, what: &str, list: &str) -> Result<f64, SohError> {
    let found = match v {
        Value::Str(s) => table.iter().find(|(name, _)| name == s).map(|(_, n)| f64::from(*n)),
        Value::Num(x) => table.iter().any(|(_, n)| f64::from(*n) == *x).then_some(*x),
        _ => None,
    };
    found.ok_or_else(|| SohError::new(format!("the {what} is {list}, the designer's choices; not {}", shown(v))))
}

/// A structure, by name or number, as its number; refused for one the dialog can't show.
pub fn structure_number(v: &Value) -> Result<f64, SohError> {
    choice_of(&SPACECRAFT_STRUCTURES, v, "structure", "Starship, Spaceship or Station (1, 2 or 4)")
}

/// A streamlining, by name or number, as its number; refused for one the dialog can't show.
pub fn streamlining_number(v: &Value) -> Result<f64, SohError> {
    choice_of(&STREAMLINING, v, "streamlining", "Unstreamlined, Atmospheric, Sea Surface or Submersible (0 to 3)")
}

/// A landing orientation, by name or number, as its number; refused for one the dialog can't show.
pub fn landing_number(v: &Value) -> Result<f64, SohError> {
    choice_of(&LANDING_ORIENTATIONS, v, "landing orientation", "Belly or Tail (0 or 1)")
}

/// An orbit orientation, by name or number, as its number; refused for one the dialog can't show.
pub fn orbit_number(v: &Value) -> Result<f64, SohError> {
    choice_of(&ORBIT_ORIENTATIONS, v, "orbit orientation", "Random, Upright, Upside Down, Nose Down, Tail Down, Port Side Down or Starboard Side Down (0 to 6)")
}

/// The longest name the game takes (MaxNameLength, OpenShoresMain@063e763 src/lib/util/audef.h:1171-1174), in UTF-16
/// units as QString counts them.
pub const MAX_DESIGN_NAME_LENGTH: usize = MAX_NAME_LENGTH;

/// The characters IsNameValid refuses, in the order a refusal names them.
fn reserved() -> impl Iterator<Item = char> {
    NOT_IN_NAME.chars().chain(NOT_IN_TEXT.chars())
}

/// Why IsNameValid refuses a name (it does), in words; the test itself is the game's (is_name_valid, qt_name.rs).
fn why_name_refused(name: &[u16]) -> String {
    if name.is_empty() {
        return "a design name of nothing but spaces is refused; leave it empty instead".to_owned();
    }
    if name.len() > MAX_DESIGN_NAME_LENGTH {
        return format!("a design name has at most {MAX_DESIGN_NAME_LENGTH} characters in the game; this one has {}", name.len());
    }
    let bad: Vec<String> = reserved().filter(|&c| name.contains(&(c as u16))).map(String::from).collect();
    if !bad.is_empty() {
        return format!("the game doesn't take {} in a design name", bad.join(" "));
    }
    if qt_simplified(name) != name {
        return "a design name has single spaces between words; no tabs or line breaks".to_owned();
    }
    "a design name has a character the game counts as unprintable".to_owned()
}

/// The name as the dialog stores it, or a refusal for one its Ok button would refuse. The dialog trims what is typed and
/// stores that (NameChanged, OpenShoresMain@063e763
/// src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:1014-1019), and turns Ok off when the typed text isn't empty
/// and IsNameValid refuses the trimmed text (EnableControls, :832-833; OpenShoresMain@063e763
/// src/lib/util/audef.h:1155-1189): more than 30 characters, any of / \ : ! | % < > &, doubled spaces or any other white
/// space, or an unprintable character (each half of an emoji's surrogate pair counts as one). The check is the one the
/// design checks use (is_name_valid, qt_name.rs). An empty name and none are taken as they are.
pub fn design_name(name: &[u16]) -> Result<&[u16], SohError> {
    let trimmed = qt_trimmed(name);
    if name.is_empty() || is_name_valid(trimmed) {
        return Ok(trimmed);
    }
    Err(SohError::new(format!("the name {} is refused: {}", stringify(&string_value(name), None), why_name_refused(trimmed))))
}

/// Why `design_name` refuses a name, in words; None for one it takes.
pub fn name_trouble(name: &[u16]) -> Option<String> {
    design_name(name).is_err().then(|| why_name_refused(qt_trimmed(name)))
}

/// Refuses a name the dialog's Ok button would refuse (design_name).
pub fn check_design_name(name: &[u16]) -> Result<(), SohError> {
    design_name(name).map(|_| ())
}

/// A name the game takes, made from other text such as a model's file name: each of / \ : ! | % < > & becomes a space,
/// unprintable characters are dropped, white space is made single spaces, and it is cut to 30 characters. It can come out
/// empty. This is our choice for naming a design after a file; a name given outright goes through design_name.
pub fn design_name_from(text: &[u16]) -> Vec<u16> {
    let is_reserved = |u: u16| reserved().any(|c| c as u16 == u);
    let kept: Vec<u16> = text.iter().filter(|&&u| is_qt_print(u) || is_qt_space(u)).map(|&u| if is_reserved(u) { 0x20 } else { u }).collect();
    let mut s = qt_simplified(&kept);
    s.truncate(MAX_DESIGN_NAME_LENGTH);
    qt_trimmed(&s).to_vec()
}

const LT: u16 = b'<' as u16;
const GT: u16 = b'>' as u16;
const NEWLINE: u16 = b'\n' as u16;

fn push(out: &mut Vec<u16>, s: &str) {
    out.extend(s.encode_utf16());
}

/// JavaScript's `\s`.
fn is_space(u: u16) -> bool {
    char::from_u32(u.into()).is_some_and(is_js_whitespace)
}

/// Whether `text` starts with this ASCII word, in any case.
fn starts_with(text: &[u16], word: &str) -> bool {
    text.len() >= word.len() && text.iter().zip(word.bytes()).all(|(&u, b)| u < 0x80 && (u as u8).eq_ignore_ascii_case(&b))
}

/// True for text that is already an HTML document, which a description keeps as it is: after any white space, a DOCTYPE
/// of html, or an html tag.
pub fn is_html_document(s: &[u16]) -> bool {
    let from = |s: &[u16]| s.iter().position(|&u| !is_space(u)).unwrap_or(s.len());
    let s = &s[from(s)..];
    if starts_with(s, "<!DOCTYPE") {
        let rest = &s["<!DOCTYPE".len()..];
        let space = from(rest);
        return space > 0 && starts_with(&rest[space..], "html");
    }
    starts_with(s, "<html") && s.get("<html".len()).is_some_and(|&u| u == GT || is_space(u))
}

const PARAGRAPH_STYLE: &str = "margin-top:0px; margin-bottom:0px; margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;";

/// Plain text as the rich text the dialog stores: it keeps QTextEdit::toHtml (OpenShoresMain@063e763
/// src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:1021-1028), and shows what it loads as HTML (the
/// QTextEdit(text) constructor, OpenShoresMain@063e763 src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:57; Qt
/// reads that text as HTML), so plain text would lose its line breaks there and show < and & as markup. This is Qt 5's
/// toHtml layout, one paragraph a line with an empty line as Qt's empty paragraph. One choice: the body has no font
/// style, so the reader's own default font shows it (the game writes the writer's: 'MS Shell Dlg 2' 8.25pt on Windows).
pub fn description_html(text: &[u16]) -> Vec<u16> {
    let mut out = Vec::with_capacity(text.len() * 2 + 512);
    push(&mut out, "<!DOCTYPE HTML PUBLIC \"-//W3C//DTD HTML 4.0//EN\" \"http://www.w3.org/TR/REC-html40/strict.dtd\">\n");
    push(&mut out, "<html><head><meta name=\"qrichtext\" content=\"1\" /><style type=\"text/css\">\np, li { white-space: pre-wrap; }\n");
    push(&mut out, "</style></head><body>\n");
    // A line ends at \r\n, \r or \n.
    let mut lines: Vec<Vec<u16>> = vec![Vec::new()];
    let mut after_cr = false;
    for &u in text {
        match u {
            0x0a if after_cr => {}
            0x0a | 0x0d => lines.push(Vec::new()),
            _ => lines.iter_mut().last().unwrap_or(&mut Vec::new()).push(u),
        }
        after_cr = u == 0x0d;
    }
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push(NEWLINE);
        }
        if line.is_empty() {
            push(&mut out, &format!("<p style=\"-qt-paragraph-type:empty; {PARAGRAPH_STYLE}\"><br /></p>"));
            continue;
        }
        push(&mut out, &format!("<p style=\" {PARAGRAPH_STYLE}\">"));
        for &u in line {
            match u8::try_from(u) {
                Ok(b'&') => push(&mut out, "&amp;"),
                Ok(b'<') => push(&mut out, "&lt;"),
                Ok(b'>') => push(&mut out, "&gt;"),
                Ok(b'"') => push(&mut out, "&quot;"),
                _ => out.push(u),
            }
        }
        push(&mut out, "</p>");
    }
    push(&mut out, "</body></html>");
    out
}

/// The unit of an entity's name, in any case.
fn named_entity(name: &str) -> Option<u32> {
    Some(match name.to_ascii_lowercase().as_str() {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => NBSP,
        _ => return None,
    } as u32)
}
const NBSP: char = '\u{a0}';

/// The code point of an entity at the start of `s` (which starts with &), and how many units it takes: &name;, &#123; or
/// &#x7b;.
fn entity(s: &[u16]) -> Option<(u32, usize)> {
    let part = |u: u16| char::from_u32(u.into()).is_some_and(|c| c == '#' || c.is_ascii_alphanumeric());
    let end = s[1..].iter().position(|&u| !part(u)).map(|i| i + 1).filter(|&i| s[i] == b';' as u16)?;
    let e: String = s[1..end].iter().filter_map(|&u| char::from_u32(u.into())).collect();
    let digits = |d: &str, radix: u32| {
        let ok = !d.is_empty() && d.chars().all(|c| c.is_digit(radix));
        // A number too long for u32 is past the last code point too.
        ok.then(|| u32::from_str_radix(d, radix).unwrap_or(u32::MAX))
    };
    let n = match e.strip_prefix('#') {
        Some(d) => match d.strip_prefix(['x', 'X']) {
            Some(hex) => digits(hex, 16),
            None => digits(d, 10),
        },
        None => named_entity(&e),
    };
    n.filter(|n| *n <= 0x10_ffff).map(|n| (n, end + 1))
}

fn push_unescaped(out: &mut Vec<u16>, s: &[u16]) {
    let mut i = 0;
    while i < s.len() {
        if s[i] == b'&' as u16 {
            if let Some((n, len)) = entity(&s[i..]) {
                // A surrogate's own number gives that unit alone, as String.fromCodePoint does.
                match char::from_u32(n) {
                    Some(c) => out.extend_from_slice(c.encode_utf16(&mut [0; 2])),
                    None => out.push(n as u16),
                }
                i += len;
                continue;
            }
        }
        out.push(s[i]);
        i += 1;
    }
}

/// A piece of HTML: a tag (its name stops at the next < so an unclosed one can't make the scan go quadratic), a
/// declaration such as the DOCTYPE or a comment, a run of text, or a lone <.
enum Token<'a> {
    Tag { close: bool, name: String, empty: bool },
    Declaration,
    Text(&'a [u16]),
    Lone,
}

/// The token at the start of `s`, which is not empty, and its length.
fn token(s: &[u16]) -> (Token<'_>, usize) {
    if s[0] != LT {
        let n = s.iter().position(|&u| u == LT).unwrap_or(s.len());
        return (Token::Text(&s[..n]), n);
    }
    let end = s[1..].iter().position(|&u| u == LT || u == GT).map(|i| i + 1).filter(|&i| s[i] == GT);
    let Some(end) = end else { return (Token::Lone, 1) };
    let inside = &s[1..end];
    let close = inside.first() == Some(&(b'/' as u16));
    let name: String = inside[usize::from(close)..].iter().map_while(|&u| char::from_u32(u.into()).filter(char::is_ascii_alphanumeric)).collect();
    if name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        let empty = inside.last() == Some(&(b'/' as u16));
        return (Token::Tag { close, name: name.to_ascii_lowercase(), empty }, end + 1);
    }
    if inside.first() == Some(&(b'!' as u16)) {
        return (Token::Declaration, end + 1);
    }
    (Token::Lone, 1)
}

/// Elements whose text is a line of its own: Qt's toHtml writes a paragraph as <p>, a list item as <li> and a heading as
/// <h1>..<h6>; the others are there for HTML a caller wrote.
fn is_block(tag: &str) -> bool {
    matches!(tag, "p" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "div" | "blockquote" | "dt" | "dd" | "tr")
}
fn is_hidden(tag: &str) -> bool {
    matches!(tag, "head" | "style" | "script" | "title")
}

/// A description's text: the reverse of description_html, and the text of rich text the game wrote. Each paragraph, list
/// item or heading is a line, a <br /> a line break inside one, and Qt's empty paragraph (<p ...><br /></p>) an empty
/// line; spans, fonts and other markup are dropped and entities read. Text with no < at all comes back as it is.
pub fn description_text(html: &[u16]) -> Vec<u16> {
    if !html.contains(&LT) {
        return html.to_vec();
    }
    let mut lines: Vec<Vec<u16>> = Vec::new();
    let mut line: Option<Vec<u16>> = None;
    let mut hidden: Option<String> = None;
    let mut end_line = |line: &mut Option<Vec<u16>>| {
        if let Some(l) = line.take() {
            lines.push(if l == [NEWLINE] { Vec::new() } else { l });
        }
    };
    let mut at = 0;
    while at < html.len() {
        let (t, len) = token(&html[at..]);
        at += len;
        match t {
            Token::Tag { close, name, empty } => {
                if hidden.is_some() {
                    if close && hidden.as_ref() == Some(&name) {
                        hidden = None;
                    }
                } else if !close && is_hidden(&name) {
                    if !empty {
                        hidden = Some(name);
                    }
                } else if name == "br" {
                    line.get_or_insert_default().push(NEWLINE);
                } else if is_block(&name) {
                    // A block inside another (a <p> in an <li>) carries on the line the outer one started.
                    if close || line.as_ref().is_none_or(|l| !l.is_empty()) {
                        end_line(&mut line);
                    }
                    if !close {
                        line = Some(Vec::new());
                    }
                }
            }
            _ if hidden.is_some() => {}
            Token::Declaration => {}
            // The line breaks Qt writes between blocks are layout, not text.
            Token::Text(t) if line.is_none() && t.iter().all(|&u| is_space(u)) => {}
            Token::Text(t) => push_unescaped(line.get_or_insert_default(), t),
            Token::Lone => line.get_or_insert_default().push(LT),
        }
    }
    end_line(&mut line);
    lines.join(&NEWLINE)
}

/// A field with a fixed list of choices: one of them by name, or a number the dialog can't show.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Chosen {
    Name(&'static str),
    Number(u8),
}

fn name_of(table: &[Choice], n: u8) -> Chosen {
    table.iter().find(|(_, x)| *x == n).map_or(Chosen::Number(n), |(name, _)| Chosen::Name(name))
}

/// The fields as the dialog shows them; a value it can't show comes back as its number.
#[derive(Clone, PartialEq, Debug)]
pub struct DesignFields {
    pub name: Vec<u16>,
    pub description: Vec<u16>,
    pub structure: Chosen,
    pub streamlining: Chosen,
    /// None in a design of a version that stores none.
    pub landing_orientation: Option<Chosen>,
    pub orbit_orientation: Option<Chosen>,
}

/// Reads a spacecraft's name, description (as text), structure, streamlining and orientations.
pub fn design_fields(d: &Design) -> Result<DesignFields, SohError> {
    let Some(DesignProps::Spacecraft(pre, props)) = decode_props(&d.head)? else {
        return Err(SohError::new("only a spacecraft's properties can be read this way"));
    };
    Ok(DesignFields {
        name: d.head.name.as_deref().unwrap_or(&[]).to_vec(),
        description: description_text(d.head.header.description.as_deref().unwrap_or(&[])),
        structure: name_of(&SPACECRAFT_STRUCTURES, props.structure),
        streamlining: name_of(&STREAMLINING, props.streamline),
        landing_orientation: pre.landing_orient.map(|n| name_of(&LANDING_ORIENTATIONS, n)),
        orbit_orientation: props.station_orient.map(|n| name_of(&ORBIT_ORIENTATIONS, n)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn units(s: &str) -> Vec<u16> {
        s.encode_utf16().collect()
    }
    fn text(s: &str) -> String {
        String::from_utf16_lossy(&description_text(&units(s)))
    }
    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("taken".to_owned(), |e| e.message)
    }

    #[test]
    fn a_structure_is_one_of_the_dialogs_by_name_or_number() {
        assert_eq!(structure_number(&Value::Str("Station".to_owned())), Ok(4.0));
        assert_eq!(structure_number(&Value::Num(2.0)), Ok(2.0));
        assert_eq!(streamlining_number(&Value::Str("Sea Surface".to_owned())), Ok(2.0));
        assert_eq!(said(structure_number(&Value::Num(3.0))), "the structure is Starship, Spaceship or Station (1, 2 or 4), the designer's choices; not 3");
        assert_eq!(said(streamlining_number(&Value::Undef)), "the streamlining is Unstreamlined, Atmospheric, Sea Surface or Submersible (0 to 3), the designer's choices; not undefined");
        assert_eq!(said(structure_number(&Value::Str("station".to_owned()))).split("not ").last(), Some("\"station\""));
    }

    #[test]
    fn a_name_is_trimmed_and_refused_with_the_reason() {
        let name = |s: &str| design_name(&units(s)).map(String::from_utf16_lossy);
        assert_eq!(name("  Night Heron\t"), Ok("Night Heron".to_owned()));
        assert_eq!(name(""), Ok(String::new()));
        assert_eq!(said(name("  ")), "the name \"  \" is refused: a design name of nothing but spaces is refused; leave it empty instead");
        assert_eq!(said(name(&"x".repeat(31))).split(": ").last(), Some("a design name has at most 30 characters in the game; this one has 31"));
        assert_eq!(said(name("a/b<c")).split(": ").last(), Some("the game doesn't take / < in a design name"));
        assert_eq!(said(name("a  b")).split(": ").last(), Some("a design name has single spaces between words; no tabs or line breaks"));
        assert_eq!(said(design_name(&[0x41, 0xd800])), "the name \"A\\ud800\" is refused: a design name has a character the game counts as unprintable");
    }

    #[test]
    fn a_name_made_from_text_is_one_the_game_takes() {
        let from = |s: &str| String::from_utf16_lossy(&design_name_from(&units(s)));
        assert_eq!(from("my/ship\\v2: <final>  🚀"), "my ship v2 final");
        assert_eq!(from(&format!("{} tail", "x".repeat(29))), "x".repeat(29));
        assert_eq!(from("///"), "");
    }

    #[test]
    fn text_goes_to_html_and_back() {
        for s in ["", "one", "one\ntwo\n\nfour", "a < b & \"c\" > d", "\n", "  spaced  ", "é 🚀"] {
            let html = description_html(&units(s));
            assert!(is_html_document(&html));
            assert_eq!(text(&String::from_utf16_lossy(&html)), s, "{s:?}");
        }
        assert_eq!(description_html(&units("a\r\nb\rc\n\rd")), description_html(&units("a\nb\nc\n\nd")));
        let html = String::from_utf16_lossy(&description_html(&units("\n&")));
        assert!(html.ends_with("</style></head><body>\n<p style=\"-qt-paragraph-type:empty; margin-top:0px; margin-bottom:0px; margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;\"><br /></p>\n<p style=\" margin-top:0px; margin-bottom:0px; margin-left:0px; margin-right:0px; -qt-block-indent:0; text-indent:0px;\">&amp;</p></body></html>"));
    }

    #[test]
    fn a_document_is_told_by_its_doctype_or_html_tag() {
        for yes in ["<html>", " \n<HTML lang>", "<!doctype \t html PUBLIC>"] {
            assert!(is_html_document(&units(yes)), "{yes}");
        }
        for no in ["", "<html", "<htmlx>", "<!DOCTYPEhtml>", "<p><html>", "x<html>"] {
            assert!(!is_html_document(&units(no)), "{no}");
        }
    }

    #[test]
    fn markup_is_dropped_and_blocks_are_lines() {
        assert_eq!(text("no markup &amp; as it is"), "no markup &amp; as it is");
        assert_eq!(text("<ul>\n<li><p>one</p></li>\n<li>t<b>w</b>o<br/>three</li></ul>tail"), "one\ntwo\nthree\ntail");
        assert_eq!(text("<style>p{}</p>x</style><head/>a<title>b</TITLE>c"), "ac");
        assert_eq!(text("a <3 b < c <!-- d --> <!x"), "a <3 b < c  <!x");
        assert_eq!(text("<p>&LT;&#65;&#x1F680;&#x110000;&bogus;&;&#;&amp&gt;</p>"), "<A🚀&#x110000;&bogus;&;&#;&amp>");
        assert_eq!(description_text(&units("<p>&#xd800;</p>")), [0xd800]);
        // Names of no entity stay as they are, one that every JavaScript object answers to as well.
        assert_eq!(text("<p>&constructor;&#1114111;&#1114112;</p>"), "&constructor;\u{10ffff}&#1114112;");
        assert_eq!(text("<1>"), "<1>");
        assert_eq!(text("<p"), "<p");
    }
}
