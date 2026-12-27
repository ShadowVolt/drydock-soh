// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) Hazeron Freehold LLC,
// Shores of Hazeron License (see NOTICE).
//! Pictures in a ship that were made from textures of the game's library: which they are, and the notice that goes with them. The
//! textures are under the Shores of Hazeron License, which lets them be copied and changed and asks that its notice go with every
//! copy (packages/core-rs/assets/textures/README.md). A slot that shows a library texture holds none of its pixels and needs nothing.
//!
//! **Where it is known.** A texture of the list names the game's textures its picture is from (`SurfaceTexture.game`), and keeps them
//! through every edit that keeps its picture. What a placed prop's cache holds has no list, so its images are named by their hash
//! (`PlacedProps.game`).
//!
//! **What is written:** one key of the companion's text, `gameTextures`, made anew at each write from what the ship has then, so that
//! it comes with the first such picture and goes with the last. An older Drydock keeps the key, and the textures' own, as it keeps any
//! it doesn't know (text.rs `Companion.other`, `SurfaceTexture.extra`).
//!
//! **Into another design** the marks go by what `images_of` gives of the design the parts are from: `carried` finds those images in the
//! ship after the copies are in it. A clip of parts and a kit's library have no companion at hand, so they bring it as text.

use super::given::{list, obj, text, Out};
use super::placed_props::placed_props_of;
use super::rec::{Rec, Text};
use super::surface::surface_of;
use super::types::{Companion, PlacedProps, SurfaceEntry, SurfaceTexture, TextureSource};
use crate::build::pictures::{cached_slots, hash_of};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::header::{Slot, LIBRARY_TEXTURE_COUNT};
use crate::js::json::{parse, stringify, Map};
use crate::knowledge::textures::library_texture_name;
use crate::model::args::is_int;
use crate::texture::surface_state::has_image;
use crate::wire::Value;
use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

/// The companion's key.
pub(crate) const GAME_KEY: &str = "gameTextures";

/// The license's text, word for word as in assets/textures/LICENSE, less where a royalty is to be sent.
const NOTICE: [&str; 6] = [
    "Copyright (c) 2026 Hazeron Freehold LLC",
    "Permission to use, copy, modify, and/or distribute this software for any purpose with or without fee is hereby granted, provided that the above copyright notice and this permission notice appear in all copies, and further provided that any royalty due is not delinquent by more than 60 days.",
    "A royalty must be paid to Hazeron Freehold LLC if a fee is charged to use this software or any derivative work that uses any portion of this software. The royalty will equal 5% of the price. If this software is distributed as part of a bundle, the royalty will be 5% of the price of the bundle. Royalty payments must be remitted monthly if the outstanding royalty debt exceeds $100. The first $100000 of fees collected, that would be subject to this royalty, is exempt from this royalty.",
    "THE SOFTWARE IS PROVIDED \"AS IS\" AND THE AUTHOR DISCLAIMS ALL WARRANTIES WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.",
    "Copyright (c) 2026 OpenShores",
    "The modifications and additions made by OpenShores are the files headed \"Copyright (c) 2026 OpenShores\" and the changes OpenShores made to the files marked \"Portions copyright (c) 2026 OpenShores\". They may be used, copied, modified and distributed under the terms above, with one further condition: they may only be used as part of Shores of Hazeron or a game derived from it. They may not be used, in whole or in part, in any other project.",
];

/// The game's textures by id, ascending.
pub type GameIds = Arc<Vec<u16>>;

/// A part of an image, x, y, w, h in px, or all of it, and the game's textures it was made from.
#[derive(Clone, PartialEq, Debug)]
pub struct GamePart {
    pub rect: Option<[u16; 4]>,
    pub ids: GameIds,
}

/// Images with pictures made from the game's textures, by the SHA-256 of their PNG.
#[derive(Clone, PartialEq, Default, Debug)]
pub struct GameImages(pub Rec<Vec<GamePart>>);

/// The ids of a list, each once, or None for one that isn't such a list, or is empty.
pub(super) fn read_ids(v: Option<&Value>) -> Option<GameIds> {
    let all = list(v)?.iter().map(|x| is_int(Some(x), 0.0, f64::from(LIBRARY_TEXTURE_COUNT) - 1.0).map(|n| n as u16)).collect::<Option<BTreeSet<u16>>>()?;
    (!all.is_empty()).then(|| Arc::new(all.into_iter().collect()))
}

pub(super) fn write_ids(ids: &GameIds) -> Value {
    Value::List(ids.iter().map(|n| Value::Num(f64::from(*n))).collect())
}

impl GameImages {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn add(&mut self, sha256: &Text, parts: &[GamePart]) {
        let mut all = self.0.get(sha256).cloned().unwrap_or_default();
        all.extend(parts.iter().filter(|p| !self.0.get(sha256).is_some_and(|l| l.contains(p))).cloned());
        self.0.insert(sha256.clone(), all);
    }

    pub fn join(&mut self, other: &GameImages) {
        other.0.iter().for_each(|(k, l)| self.add(k, l));
    }

    /// The textures the part `rect` of an image is from (None: any of it).
    fn ids_on(&self, sha256: &Text, rect: Option<[u16; 4]>) -> BTreeSet<u16> {
        let over = |a: [u16; 4], b: [u16; 4]| (0..2).all(|k| u32::from(a[k]) < u32::from(b[k]) + u32::from(b[k + 2]) && u32::from(b[k]) < u32::from(a[k]) + u32::from(a[k + 2]));
        let on = |p: &&GamePart| p.rect.zip(rect).is_none_or(|(a, b)| over(a, b));
        self.0.get(sha256).into_iter().flatten().filter(on).flat_map(|p| p.ids.iter().copied()).collect()
    }

    fn value(&self) -> Value {
        let part = |p: &GamePart| Out::new().maybe("rect", p.rect.map(|r| Value::List(r.iter().map(|v| Value::Num(f64::from(*v))).collect()))).put("ids", write_ids(&p.ids)).done();
        let mut out = Map::new();
        self.0.iter().for_each(|(k, l)| drop(out.insert_key(k.clone(), Value::List(l.iter().map(part).collect()))));
        Value::Obj(out)
    }

    /// Those of a value that can be used; the rest says nothing.
    fn read(v: &Value) -> GameImages {
        let part = |v: &Value| {
            let m = obj(v)?;
            let rect = match m.get("rect") {
                None => None,
                Some(r) => Some(list(Some(r))?.iter().map(|x| is_int(Some(x), 0.0, 65535.0).map(|n| n as u16)).collect::<Option<Vec<u16>>>()?.try_into().ok()?),
            };
            Some(GamePart { rect, ids: read_ids(m.get("ids"))? })
        };
        let one = |(k, v): (&Text, &Value)| Some((k.clone(), list(Some(v))?.iter().filter_map(part).collect::<Vec<_>>())).filter(|(_, l)| !l.is_empty());
        GameImages(obj(v).into_iter().flat_map(|m| m.iter()).filter_map(one).collect())
    }

    /// As text, for a clip or a kit that travels without its companion.
    pub fn text(&self) -> String {
        stringify(&self.value(), None)
    }

    pub fn of_text(s: &str) -> GameImages {
        parse(s).map(|v| GameImages::read(&v)).unwrap_or_default()
    }
}

fn image_hash(s: &Slot) -> Option<Text> {
    s.image.as_ref().filter(|_| has_image(s)).map(hash_of)
}

/// The images of a design, and of the props it keeps, that hold pictures made from the game's textures.
pub fn images_of(d: &Design, c: &Companion) -> GameImages {
    let mut out = c.props.as_ref().and_then(|p| p.game.as_deref().cloned()).unwrap_or_default();
    for t in c.surface.iter().flat_map(|s| s.textures.iter()) {
        let Some((ids, place)) = t.game.as_ref().zip(t.place) else { continue };
        if let Some(hash) = d.head.header.slots.get(usize::from(place.slot)).and_then(image_hash) {
            out.add(&hash, &[GamePart { rect: place.rect, ids: ids.clone() }]);
        }
    }
    out
}

/// The companion of a ship that took in parts of another design, whose images `from` tells of: the textures that hold them are marked,
/// and what the caches keep of them is noted.
pub(crate) fn carried(d: &Arc<Design>, c: &Arc<Companion>, from: &GameImages) -> Result<Arc<Companion>, SohError> {
    if from.is_empty() {
        return Ok(c.clone());
    }
    let hashes: Vec<Option<Text>> = d.head.header.slots.iter().map(image_hash).collect();
    let of = |t: &SurfaceTexture| -> BTreeSet<u16> {
        let whole = t.place.filter(|p| p.rect.is_none()).and_then(|p| hashes.get(usize::from(p.slot))?.as_ref());
        let known = t.pictures.iter().flat_map(|l| l.iter()).filter(|_| t.place.is_some());
        whole.into_iter().flat_map(|h| from.ids_on(h, None)).chain(known.flat_map(|p| from.ids_on(&p.sha256, Some(p.rect)))).collect()
    };
    let mut out = (**c).clone();
    // With no list yet, one is begun only when there is something to say.
    if c.surface.is_some() || hashes.iter().flatten().any(|h| from.0.get(h).is_some()) {
        let entry = surface_of(d, c)?;
        let mut any = false;
        let mark = |t: &SurfaceTexture| {
            let mut ids = of(t);
            let had = t.game.as_ref().map_or(0, |g| g.len());
            ids.extend(t.game.iter().flat_map(|g| g.iter().copied()));
            if ids.len() == had {
                return t.clone();
            }
            any = true;
            SurfaceTexture { game: Some(Arc::new(ids.into_iter().collect())), ..t.clone() }
        };
        let textures: Vec<SurfaceTexture> = entry.textures.iter().map(mark).collect();
        if any {
            out.surface = Some(Arc::new(SurfaceEntry { textures: Arc::new(textures), ..(*entry).clone() }));
        }
    }
    if let Some(props) = &c.props {
        let here = cached_hashes(props);
        let mut game = props.game.as_deref().cloned().unwrap_or_default();
        from.0.iter().filter(|(k, _)| here.contains(*k)).for_each(|(k, l)| game.add(k, l));
        if !game.is_empty() && props.game.as_deref() != Some(&game) {
            out.props = Some(Arc::new(PlacedProps { game: Some(Arc::new(game)), ..(*placed_props_of(c)).clone() }));
        }
    }
    Ok(Arc::new(out))
}

/// The names of the images the caches hold.
pub(crate) fn cached_hashes(p: &PlacedProps) -> HashSet<Text> {
    p.libraries.values().flat_map(|l| l.cache.values()).flat_map(|x| cached_slots(x).iter().filter_map(image_hash).collect::<Vec<_>>()).collect()
}

/// The key's value: the notice, and what a reader needs that stands nowhere else. None for a ship with no such picture. Where the
/// placed props are kept as read, the images they had are in the key as it was read (`Companion.other`), and stay in it.
pub(super) fn written(c: &Companion) -> Option<Value> {
    // One on no slot still has its pixels in the textures folder, when its source is a file or layers.
    let has_pixels = |t: &&SurfaceTexture| t.place.is_some() || matches!(t.source, TextureSource::File { .. } | TextureSource::Stack(_));
    let held = c.surface.iter().flat_map(|s| s.textures.iter()).filter(has_pixels);
    let mut ids: BTreeSet<u16> = held.filter_map(|t| t.game.as_ref()).flat_map(|g| g.iter().copied()).collect();
    let mut images = GameImages::default();
    if let Some((props, game)) = c.props.as_ref().and_then(|p| Some((p, p.game.as_ref()?))) {
        let here = cached_hashes(props);
        images = GameImages(game.0.iter().filter(|(k, _)| here.contains(*k)).map(|(k, l)| (k.clone(), l.clone())).collect());
    }
    if let Some(kept) = read_images(c.other.get(GAME_KEY)) {
        images.join(&kept);
    }
    ids.extend(images.0.values().flatten().flat_map(|p| p.ids.iter().copied()));
    (!ids.is_empty()).then(|| Out::new().put("notice", notice(&ids)).maybe("images", (!images.is_empty()).then(|| images.value())).done())
}

fn notice(ids: &BTreeSet<u16>) -> Value {
    let names: Vec<String> = ids.iter().map(|n| library_texture_name(*n)).collect();
    let of = format!("This ship holds pictures made from these textures of Shores of Hazeron: {}. They are under the Shores of Hazeron License:", names.join(", "));
    Value::List(std::iter::once(of).chain(NOTICE.iter().map(|s| (*s).to_owned())).map(Value::Str).collect())
}

/// What the key had of the caches' images. The notice itself is made anew.
pub(super) fn read_images(v: Option<&Value>) -> Option<Arc<GameImages>> {
    let images = GameImages::read(obj(v?)?.get("images")?);
    (!images.is_empty()).then(|| Arc::new(images))
}

/// The bytes the notice adds to a ship's file, for one that has none yet: 0 for one that has it.
pub(crate) fn notice_bytes(c: &Companion, more: &[u16]) -> Result<f64, SohError> {
    if more.is_empty() || written(c).is_some() {
        return Ok(0.0);
    }
    let size = |s: &str| super::block::block_of(s, false).map(|b| b.len() as f64);
    Ok(size(&stringify(&notice(&more.iter().copied().collect()), None))? - size("")?)
}

/// The marks that textures made one share.
pub(crate) fn joined<'a>(all: impl Iterator<Item = &'a SurfaceTexture>) -> Option<GameIds> {
    let ids: BTreeSet<u16> = all.filter_map(|t| t.game.as_ref()).flat_map(|g| g.iter().copied()).collect();
    (!ids.is_empty()).then(|| Arc::new(ids.into_iter().collect()))
}

/// The text of `images_of`, None when there are none: for a clip of a design's parts.
pub fn text_of_design(d: &Design, c: &Companion) -> Option<String> {
    Some(images_of(d, c)).filter(|g| !g.is_empty()).map(|g| g.text())
}

/// The same of a design's file, by the companion inside it: for a kit's library.
pub fn text_of_file(file: &[u8]) -> Result<Option<String>, SohError> {
    let tail = super::block::design_end(file).and_then(|end| file.get(end as usize..));
    let Some(whole) = tail.map(super::block::read_block).transpose()?.and_then(|b| b.1) else { return Ok(None) };
    let c = super::text::read_companion(&whole)?;
    Ok(text_of_design(&*crate::format::design::load_soh(file)?, &c))
}

/// An edit's argument: text of `GameImages`, or left out.
pub(crate) fn given(v: Option<&Value>) -> GameImages {
    text(v).and_then(|t| t.as_str().map(GameImages::of_text)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::text::{read, write};
    use crate::companion::{empty_companion, Depth, TexturePlace};

    /// The words are the license's own, in its order.
    #[test]
    #[ignore = "reads the assets beside the crate, which the Linux machine's lane does not show cargo"]
    fn the_notice_is_the_licenses_text() {
        let words = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
        let license = words(&std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../assets/textures/LICENSE")).unwrap());
        NOTICE.iter().for_each(|p| assert!(license.contains(&words(p)), "{p}"));
    }

    #[test]
    fn the_notice_is_there_while_a_picture_is() {
        let t = |place, source| SurfaceTexture {
            id: "tex-1".into(), name: "Concrete".into(), source, depth: Depth::Auto, dither: false, repeats: false, place,
            crop: None, source_hash: None, pictures: None, from: None, trim: None, game: Some(Arc::new(vec![38])), no_source: false, extra: None,
        };
        let of = |place, source| Companion { surface: Some(Arc::new(SurfaceEntry { textures: Arc::new(vec![t(place, source)]), ..SurfaceEntry::default() })), ..(*empty_companion()).clone() };
        let with = |place| of(place, TextureSource::Slot(3));
        let s = write(&with(Some(TexturePlace { slot: 3, rect: None })), None);
        assert_eq!(s.matches("Permission to use").count(), 1);
        assert!(s.contains("Hazeron: Concrete."));
        // Read and written again it is the same, and gone with the picture; the texture's own mark stays with it.
        let back = read(&s, &Default::default()).companion;
        assert_eq!(write(&back, None), s);
        assert!(!write(&with(None), None).contains("Permission to use"));
        // On no slot, but with its picture in a file of the textures folder.
        assert!(write(&of(None, TextureSource::File { file: "textures/Concrete-relaid-1.png".into(), original: None }), None).contains("Permission to use"));
    }

    /// Placed props that can't be used are kept as read, and so is what is known of their images.
    #[test]
    fn the_images_of_props_kept_as_read_stay_with_them() {
        let hash = "a".repeat(64);
        let text = format!(r#"{{"drydock":1,"props":"of a newer kind","gameTextures":{{"notice":[],"images":{{"{hash}":[{{"ids":[38]}}]}}}}}}"#);
        let c = read(&text, &Default::default()).companion;
        let once = write(&c, None);
        assert!(once.contains(&hash) && once.contains("Permission to use") && once.contains("of a newer kind"), "{once}");
        assert_eq!(write(&read(&once, &Default::default()).companion, None), once);
    }
}
