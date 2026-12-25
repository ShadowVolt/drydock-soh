// SPDX-License-Identifier: MIT
//! The pictures of the textures that come from a file, as the ship's slots had them at a save. A file that changes is loaded into the
//! ship, but not over a picture another program put there since: that one may be the newer. No time tells the two apart for certain (a
//! file may arrive late, or both change within a moment), so each save writes down what its slots held (`recorded`), and an open looks
//! which hold something else (`compared`). From then on the entry has these alone, each with the hash the list had for the file: a load
//! of the file, another picture, or a save after the user answered about the file ends it (`by_another`).

use super::rec::{Rec, Text};
use super::{Companion, SurfaceEntry, SurfaceTexture, TextureSource};
use crate::build::pictures::hash_of;
use crate::format::design::Design;
use crate::texture::surface_state::has_image;
use std::sync::Arc;

/// Of a hash, enough to tell two pictures apart.
const LETTERS: usize = 16;
/// Written for a picture of another program's that the user hasn't settled: no picture's hash.
const ANOTHERS: &str = "other";

/// The picture in the slot of a texture that comes from a file.
fn picture(d: &Design, t: &SurfaceTexture) -> Option<String> {
    let place = t.place.filter(|_| matches!(t.source, TextureSource::File { .. }))?;
    let slot = d.head.header.slots.get(usize::from(place.slot)).filter(|s| has_image(s))?;
    Some(hash_of(slot.image.as_ref()?).to_string().chars().take(LETTERS).collect())
}

/// `picture` with the hash the list has for the texture's file.
fn mark(t: &SurfaceTexture, picture: &str) -> Text {
    format!("{picture} {}", t.source_hash.as_ref().map_or_else(String::new, |h| h.sha256.to_string())).into()
}

/// Whether another program put the picture there that texture `t` shows, and nothing has settled which is newer, it or the file.
pub(crate) fn by_another(d: &Design, entry: &SurfaceEntry, t: &SurfaceTexture) -> bool {
    let Some(was) = entry.shown.as_ref().and_then(|s| s.get(&t.id)) else { return false };
    picture(d, t).is_some_and(|now| *was == mark(t, &now))
}

fn with(c: &Arc<Companion>, entry: &Arc<SurfaceEntry>, shown: Rec<Text>) -> Arc<Companion> {
    let shown = (!shown.is_empty()).then(|| Arc::new(shown));
    if shown == entry.shown {
        return c.clone();
    }
    Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { shown, ..(**entry).clone() })), ..(**c).clone() })
}

/// The companion as a file of `d` has it.
pub(super) fn recorded(d: &Design, c: &Arc<Companion>) -> Arc<Companion> {
    let Some(e) = &c.surface else { return c.clone() };
    let now = |t: &SurfaceTexture| {
        let now = picture(d, t)?;
        Some((t.id.clone(), if by_another(d, e, t) { ANOTHERS.into() } else { now.into() }))
    };
    with(c, e, e.textures.iter().filter_map(now).collect())
}

/// The companion of a file, just read, as the open design `d` has it.
pub(super) fn compared(d: &Design, c: &Arc<Companion>) -> Arc<Companion> {
    let Some((e, was)) = c.surface.as_ref().and_then(|e| Some((e, e.shown.as_ref()?))) else { return c.clone() };
    let other = |t: &SurfaceTexture| {
        let (was, now) = (was.get(&t.id)?, picture(d, t)?);
        (*was != now.as_str()).then(|| (t.id.clone(), mark(t, &now)))
    };
    with(c, e, e.textures.iter().filter_map(other).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::pictures::tests::{picture as drawn, slot};
    use crate::companion::inside::{take_in, text_of};
    use crate::companion::surface::{read_texture, with_source_hashes};
    use crate::model::testing::design;
    use crate::texture::slots::with_slots;

    fn list(texture: &str) -> Arc<Companion> {
        let t = read_texture(&crate::js::json::parse(texture).unwrap()).unwrap();
        Arc::new(Companion { surface: Some(Arc::new(SurfaceEntry { textures: Arc::new(vec![t]), ..SurfaceEntry::default() })), ..Companion::default() })
    }

    #[test]
    fn a_picture_another_program_put_in_is_known_until_a_save_has_the_file() {
        let file = "a".repeat(64);
        let c = list(&format!(r#"{{"id":"tex-1","name":"Plate","source":{{"file":"textures/plate.png"}},"depth":"auto","dither":false,"repeats":false,"place":{{"slot":5}},"sourceHash":{{"file":"textures/plate.png","sha256":"{file}"}}}}"#));
        let on = |seed: u32| with_slots(&design(vec![]), |s| s[5] = slot(&drawn(seed, 16, 16), "plate")).unwrap();
        let (ours, theirs) = (on(1), on(2));
        let text = text_of(&ours, &c, &[0.0; 3], None);
        let open = |d: &Arc<Design>, text: &str| take_in(d, text, &Default::default()).companion;
        let asks = |d: &Arc<Design>, c: &Companion| {
            let e = c.surface.as_ref().unwrap();
            by_another(d, e, &e.textures[0])
        };
        // Its own save says nothing, and nor does a file with no record.
        assert!(open(&ours, &text).surface.as_ref().unwrap().shown.is_none());
        assert!(!asks(&theirs, &c));
        let opened = open(&theirs, &text);
        assert!(asks(&theirs, &opened) && !asks(&on(3), &opened));
        // Saved with nothing settled, it is so at the next open too.
        assert!(asks(&theirs, &open(&theirs, &text_of(&theirs, &opened, &[0.0; 3], None))));
        // The save that has the file as it is now settles it.
        let hashes = [(Text::from("textures/plate.png"), "b".repeat(64))].into_iter().collect();
        let known = Arc::new(Companion { surface: Some(with_source_hashes(opened.surface.as_ref().unwrap(), &hashes)), ..(*opened).clone() });
        assert!(!asks(&theirs, &known));
        assert!(!asks(&theirs, &open(&theirs, &text_of(&theirs, &known, &[0.0; 3], None))));
    }
}
