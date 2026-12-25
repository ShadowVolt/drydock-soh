// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The empire the game's single-user designer makes for its person (AuApp::InitDesignerMode, OpenShoresMain@ae5f268
//! src/lib/client/core/auapp.cpp:910-916) and so the one its Preview shows (InitPreview, OpenShoresMain@1c4a45c
//! src/lib/atom/entities/vehicles/dasc.cpp:14914). Its flag is the picture InitDesignerMode names, ImperiumFlag.png,
//! bundled with the core. Its name is the game developer's own empire's, so it is not in this code: it is read, as text,
//! from a game source tree when one is found (library.rs). Its colors are read from the same tree, and are the designer's
//! own (DEFAULT_THEME) when none is found.

use crate::format::errors::SohError;
use crate::planned::Makers;
use crate::render::library::{bundled_picture, texture_library, TextureLibrary};
use crate::render::sampler::game_image;
use crate::render::theme::{ThemeColors, DEFAULT_THEME, THEME_NAMES};
use crate::vec3::Vec3;
use std::sync::{Arc, Mutex, PoisonError};

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// What was found of it.
#[derive(Clone)]
pub struct SingleUserEmpire {
    pub name: Option<String>,
    /// PNG bytes that decode: the bundled file's own, so the same ones each time.
    pub flag: Option<Arc<[u8]>>,
    /// All six: the tree's, else DEFAULT_THEME's.
    pub theme: ThemeColors,
}

/// The text from `start` to `end` (or its end), empty without `start`.
fn between<'a>(s: Option<&'a str>, start: &str, end: &str) -> &'a str {
    let Some((s, i)) = s.and_then(|s| Some((s, s.find(start)?))) else { return "" };
    let body = i + start.len();
    &s[i..s[body..].find(end).map_or(s.len(), |j| body + j)]
}

/// `sep`, with any white space round it, taken off the front.
fn past<'a>(s: &'a str, sep: &str) -> Option<&'a str> {
    s.trim_start().strip_prefix(sep).map(str::trim_start)
}

/// The whole number at the front, and what follows it.
fn digits(s: &str) -> Option<(f64, &str)> {
    let n = s.bytes().take_while(u8::is_ascii_digit).count();
    s[..n].parse().ok().map(|x| (x, &s[n..]))
}

/// Every `QColor(r, g, b` in the text, in order.
fn colors(s: &str) -> impl Iterator<Item = Vec3> + '_ {
    s.match_indices("QColor(").filter_map(|(i, found)| {
        let (r, s) = digits(s[i + found.len()..].trim_start())?;
        let (g, s) = digits(past(s, ",")?)?;
        let (b, _) = digits(past(s, ",")?)?;
        Some([r, g, b])
    })
}

/// What the constructor sets THEME_<Name> to, up to the semicolon; empty when it doesn't.
fn theme_set<'a>(ctor: &'a str, name: &str) -> &'a str {
    let start = format!("THEME_{}{}]", name[..1].to_ascii_uppercase(), &name[1..]);
    let set = |(i, found): (usize, &str)| {
        let value = past(&ctor[i + found.len()..], "=")?;
        value.find(';').filter(|n| *n > 0).map(|n| &value[..n])
    };
    ctor.match_indices(&start).find_map(set).unwrap_or("")
}

/// The number N of the first `HazeronGold(N)`.
fn gold_of(set: &str) -> Option<usize> {
    set.match_indices("HazeronGold(").find_map(|(i, found)| match set.as_bytes()[i + found.len()..] {
        [n @ b'0'..=b'9', b')', ..] => Some(usize::from(n - b'0')),
        _ => None,
    })
}

/// A named empire's colors: DgEmpire(name) (OpenShoresMain@5972fc2 src/lib/data/core/dgempire.cpp:158-163), in
/// AuStyleSheet's blue and golds (OpenShoresMain@5972fc2 src/lib/util/austylesheet.h:52, 93-112).
fn theme_of(lib: &TextureLibrary) -> Option<ThemeColors> {
    let ctor = between(lib.source("audata/dgempire.cpp"), "DgEmpire::DgEmpire(const QString& name)", "DgEmpire::DgEmpire(");
    let style = lib.source("auutil/austylesheet.h");
    let blue = colors(between(style, "HazeronBlue()", "}")).next();
    let golds: Vec<Vec3> = colors(between(style, "HazeronGold(int", "};")).collect();
    let mut all = [None; 6];
    for (to, name) in all.iter_mut().zip(THEME_NAMES) {
        let set = theme_set(ctor, name);
        let color = if set.contains("HazeronBlue()") {
            blue
        } else if let Some(n) = gold_of(set) {
            golds.get(n).copied()
        } else {
            colors(set).next()
        };
        *to = Some(color.filter(|c| c.iter().all(|x| *x <= 255.0))?);
    }
    Some(ThemeColors::of(all))
}

/// What the tree gives: the name, and the colors or DEFAULT_THEME.
fn of_tree(lib: &TextureLibrary) -> (Option<String>, ThemeColors) {
    let init = between(lib.source("auclient/auapp.cpp"), "void AuApp::InitDesignerMode()", "\n}");
    let name = init.match_indices("DgEmpire").find_map(|(i, found)| {
        let s = &init[i + found.len()..];
        let rest = s.trim_start();
        let word = rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count();
        let (name, after) = rest[word..].strip_prefix("(\"")?.split_once('"')?;
        (rest.len() < s.len() && word > 0 && !name.is_empty() && after.starts_with(')')).then(|| name.to_owned())
    });
    (name, theme_of(lib).unwrap_or(ThemeColors::of(DEFAULT_THEME.map(Some))))
}

/// A tree, and what it gave.
type Read = (Arc<TextureLibrary>, (Option<String>, ThemeColors));

/// What the tree found last gave.
static READ: Mutex<Option<Read>> = Mutex::new(None);

/// The single-user designer's empire: its flag from the bundle, its name as far as the game source tree found has it, its
/// colors the tree's or DEFAULT_THEME.
pub fn single_user_empire() -> Result<SingleUserEmpire, SohError> {
    let (name, theme) = match texture_library() {
        None => (None, ThemeColors::of(DEFAULT_THEME.map(Some))),
        Some(lib) => {
            let mut read = READ.lock().unwrap_or_else(PoisonError::into_inner);
            match &*read {
                Some((of, found)) if Arc::ptr_eq(of, &lib) => found.clone(),
                _ => read.insert((lib.clone(), of_tree(&lib))).1.clone(),
            }
        }
    };
    // The flag InitDesignerMode gives the empire, `QImage(":data/ImperiumFlag.png")` (OpenShoresMain@ae5f268
    // src/lib/client/core/auapp.cpp:915); None when it doesn't decode.
    const FLAG: &str = "ImperiumFlag.png";
    let flag = game_image(FLAG).and_then(|_| bundled_picture(FLAG)).map(|f| f.bytes.clone());
    Ok(SingleUserEmpire { name, flag, theme })
}
