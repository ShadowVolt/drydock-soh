// SPDX-License-Identifier: MIT
//! The companion's place inside a .SoH: a block of Drydock's own behind the bytes the game reads. The game stops where
//! its data ends, whatever follows, so the ship is the same one to it (OpenShoresMain@063e763
//! src/lib/data/designs/audesign.cpp:537-591), and a save in the game's designer writes the file without the block.
//!
//! The block, its numbers big-endian as the rest of the file:
//!
//! | Bytes | What |
//! |---|---|
//! | 8 | `DRYDOCK` and 0x1a: a file from elsewhere with bytes at its end isn't taken for one of ours |
//! | 4 | the block's version, 1 |
//! | 4 | how the text is packed: 0 as it is, 1 deflated |
//! | 4 | the text's length, in bytes of UTF-8 |
//! | 4 | the packed text's length |
//! | n | the packed text |
//! | 4 | the CRC-32 of all of the above |
//!
//! A later version keeps the first twelve bytes. This Drydock can't read the rest of such a block, and its host keeps it as
//! it is. Bytes behind a whole block are nobody's and are left.
//!
//! The file gets shared, so the text in it names no folder of the user's PC (`without_places`). The copy on the PC has the
//! whole text, and gives the names back when the file is opened there (`with_places`).

use super::given::{obj, text};
use super::text::json;
use crate::format::container::{deflate_chunk, inflate_whole};
use crate::format::errors::{too_large, SohError};
use crate::geometry::png_encode::crc32;
use crate::js::json::{parse, Key, Map};
use crate::wire::Value;
use std::collections::HashSet;

const MARK: [u8; 8] = *b"DRYDOCK\x1a";
const VERSION: u32 = 1;
const PLAIN: u32 = 0;
const DEFLATED: u32 = 1;
const HEAD: usize = 24;

named! {
    /// What is behind a design's data.
    pub enum BlockIs {
        /// Nothing, or nothing of Drydock's.
        None = "none",
        Read = "read",
        /// A newer Drydock's: to be kept as it is.
        Newer = "newer",
        /// Drydock's, and cut off or changed.
        Damaged = "damaged",
    }
}

/// Where the game's part of a file ends, from the file's first bytes: a type and a version byte, then a byte array
/// with its length in front. None for bytes that are no such file's.
pub fn design_end(head: &[u8]) -> Option<u32> {
    if *head.first()? != crate::format::container::SOH_FILE_TYPE {
        return None;
    }
    u32::from_be_bytes(*head.get(2..)?.first_chunk()?).checked_add(6)
}

/// The block that holds a text. Deflated, but for a recovery copy (`quick`), which may hold much paint and is written often.
pub fn block_of(text: &str, quick: bool) -> Result<Vec<u8>, SohError> {
    let raw = text.as_bytes();
    let len = |n: usize| u32::try_from(n).map_err(|_| SohError::new("the companion's text is too large to be kept in the ship's file"));
    let deflated = (!quick).then(|| deflate_chunk(raw, true).bytes);
    let (how, packed) = deflated.as_deref().map_or((PLAIN, raw), |b| (DEFLATED, b));
    let mut out = Vec::with_capacity(HEAD + packed.len() + 4);
    out.extend_from_slice(&MARK);
    for n in [VERSION, how, len(raw.len())?, len(packed.len())?] {
        out.extend_from_slice(&n.to_be_bytes());
    }
    out.extend_from_slice(packed);
    out.extend_from_slice(&crc32(&out).to_be_bytes());
    Ok(out)
}

/// What the bytes behind a design's data are, and the text of a block that can be read. Refused where this module's memory has
/// no room for the text: such a block is whole, and its host must not take it for a damaged one, which a save writes over.
pub fn read_block(tail: &[u8]) -> Result<(BlockIs, Option<String>), SohError> {
    if !tail.starts_with(&MARK) {
        return Ok((BlockIs::None, None));
    }
    let at = |i: usize| tail.get(i..).and_then(|b| b.first_chunk()).map(|b| u32::from_be_bytes(*b));
    Ok(match at(8) {
        Some(v) if v > VERSION => (BlockIs::Newer, None),
        Some(VERSION) => match text_in(tail, &at) {
            Some(text) => text.map(|t| (BlockIs::Read, Some(t)))?,
            None => (BlockIs::Damaged, None),
        },
        _ => (BlockIs::Damaged, None),
    })
}

/// The text of a block of this version; None for a damaged one, an error for one there is no room for.
fn text_in(tail: &[u8], at: &dyn Fn(usize) -> Option<u32>) -> Option<Result<String, SohError>> {
    let (how, len, packed) = (at(12)?, at(16)? as usize, at(20)? as usize);
    let end = HEAD.checked_add(packed)?;
    if at(end)? != crc32(&tail[..end]) {
        return None;
    }
    let packed = &tail[HEAD..end];
    let raw = match how {
        PLAIN => packed.to_vec(),
        DEFLATED => match inflate_whole(packed, len) {
            Ok(raw) => raw,
            Err(e) => return no_room(e).map(Err),
        },
        _ => return None,
    };
    (raw.len() == len).then(|| String::from_utf8(raw).ok()).flatten().map(Ok)
}

/// `e` where it says that the memory has no room; None for a stream that is broken.
fn no_room(e: SohError) -> Option<SohError> {
    (e.message == too_large().message).then_some(e)
}

// ------------------------------------------------------------------ the folders of the user's PC

/// The prop libraries a companion's text places props from: the one thing in it that says where on the disk something lies
/// (pictures and layers are named from the ship's own folder down).
fn libraries(whole: &Value) -> Option<&Map> {
    obj(obj(obj(whole)?.get("props")?)?.get("libraries")?)
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn path_of(l: &Map, key: &Key) -> Option<String> {
    Some(text(obj(l.get_key(key)?)?.get("path"))?.to_string())
}

/// `whole` with the paths `to` gives for its libraries, laid out as the companion's writer does it; itself when that is none.
fn with_paths(whole: &str, to: impl FnOnce(&Map) -> Vec<(Key, String)>) -> Result<String, SohError> {
    let v = parse(whole).map_err(|e| SohError::new(format!("the companion's text isn't valid JSON: {}", e.message)))?;
    let paths = libraries(&v).map(to).unwrap_or_default();
    let (Value::Obj(mut all), false) = (v, paths.is_empty()) else { return Ok(whole.to_owned()) };
    let under = |m: &Map, k: &str| m.get(k).and_then(obj).cloned().unwrap_or_else(Map::new);
    let mut props = under(&all, "props");
    let mut l = under(&props, "libraries");
    for (key, path) in paths {
        let Some(mut r) = l.get_key(&key).and_then(obj).cloned() else { continue };
        r.insert("path".to_owned(), Value::Str(path));
        l.insert_key(key, Value::Obj(r));
    }
    props.insert("libraries".to_owned(), Value::Obj(l));
    all.insert("props".to_owned(), Value::Obj(props));
    let mut out = String::new();
    json(&Value::Obj(all), "", Some(1), &mut out);
    out.push('\n');
    Ok(out)
}

/// A text as the ship's file has it. A prop library outside the ship's own folder is named by its file name alone, as if it
/// lay beside the ship: so it is found there by whoever gets both. Two of one name are told apart by a number.
pub fn without_places(whole: &str) -> Result<String, SohError> {
    with_paths(whole, |l| {
        let (away, near): (Vec<_>, Vec<_>) = l.iter().filter_map(|(k, _)| Some((k.clone(), path_of(l, k)?))).partition(|(_, p)| p.split('/').any(|n| n == ".."));
        let mut taken: HashSet<String> = near.iter().map(|(_, p)| p.to_lowercase()).collect();
        let named = away.into_iter().map(|(key, path)| {
            let name = file_name(&path);
            let (stem, ending) = name.rfind('.').map_or((name, ""), |i| name.split_at(i));
            let (mut to, mut n) = (name.to_owned(), 2);
            while !taken.insert(to.to_lowercase()) {
                to = format!("{stem} ({n}){ending}");
                n += 1;
            }
            (key, to)
        });
        named.collect()
    })
}

/// A text from the ship's file with the places that `copy`, the PC's own copy of it, has for the same libraries. Only for
/// one the file names without a folder. A copy that can't be read gives none.
pub fn with_places(whole: &str, copy: &str) -> Result<String, SohError> {
    let copy = parse(copy).unwrap_or(Value::Null);
    let Some(known) = libraries(&copy) else { return Ok(whole.to_owned()) };
    let id = |l: &Map, key: &Key| text(obj(l.get_key(key)?)?.get("id"));
    with_paths(whole, |l| {
        let bare = l.iter().filter(|(k, _)| path_of(l, k).is_some_and(|p| !p.contains('/')) && id(l, k).is_some() && id(l, k) == id(known, k));
        bare.filter_map(|(k, _)| Some((k.clone(), path_of(known, k)?))).collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_gives_its_text_back_and_a_damaged_one_none() {
        let text = "{\n  \"drydock\": 1,\n  \"names\": { \"4\": \"Brücke\" }\n}\n";
        for quick in [false, true] {
            let mut b = block_of(text, quick).unwrap();
            assert_eq!(read_block(&b).unwrap(), (BlockIs::Read, Some(text.to_owned())));
            // Bytes behind it are nobody's.
            b.push(7);
            assert_eq!(read_block(&b).unwrap().0, BlockIs::Read);
            b.pop();
            for cut in [9, HEAD, b.len() - 1] {
                assert_eq!(read_block(&b[..cut]).unwrap(), (BlockIs::Damaged, None));
            }
            b[HEAD + 3] ^= 1;
            assert_eq!(read_block(&b).unwrap(), (BlockIs::Damaged, None));
        }
    }

    #[test]
    fn no_room_for_the_text_is_no_damage() {
        assert!(no_room(too_large()).is_some());
        assert!(no_room(inflate_whole(&[0xff, 0xff], 4).unwrap_err()).is_none());
    }

    #[test]
    fn a_newer_block_is_known_and_others_bytes_are_not_ours() {
        let mut b = block_of("{}", false).unwrap();
        b[11] = 2;
        assert_eq!(read_block(&b).unwrap(), (BlockIs::Newer, None));
        assert_eq!(read_block(&[]).unwrap().0, BlockIs::None);
        assert_eq!(read_block(&[0; 64]).unwrap().0, BlockIs::None);
    }

    #[test]
    fn the_file_names_no_folder_and_the_copy_gives_them_back() {
        let whole = concat!(
            "{\n  \"drydock\": 1,\n  \"props\": {\n    \"libraries\": {\n",
            "      \"lib-1\": {\n        \"id\": \"a\",\n        \"path\": \"../Ann/Props.SoH\"\n      },\n",
            "      \"lib-2\": {\n        \"id\": \"b\",\n        \"path\": \"../../Work/props.SoH\"\n      },\n",
            "      \"lib-3\": {\n        \"id\": \"c\",\n        \"path\": \"kits/Doors.SoH\"\n      }\n    }\n  }\n}\n"
        );
        let shared = without_places(whole).unwrap();
        assert!(!shared.contains("Ann") && !shared.contains("Work"), "{shared}");
        assert!(shared.contains("\"Props.SoH\"") && shared.contains("\"props (2).SoH\"") && shared.contains("\"kits/Doors.SoH\""), "{shared}");
        assert_eq!(with_places(&shared, whole).unwrap(), whole);
        // Another library under the same key keeps the file's own path.
        assert!(!with_places(&shared, &whole.replace("\"a\"", "\"z\"")).unwrap().contains("Ann"));
        assert_eq!(without_places("{\"drydock\": 1}").unwrap(), "{\"drydock\": 1}");
    }
}
