// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, (c) 2026 OpenShores, Shores of Hazeron License (see NOTICE).
//! The blueprint v2 payload made from the old one (format/payload-v2.ts): the game packs a design inside
//! AuScFaceListV2::Scope(1) for its size check (OpenShoresMain@063e763 src/lib/data/designs/aubpv2.cpp:424-428), which
//! changes only the face lists, each written as a u32 length and the v2 block (AuScFaceList::operator>>,
//! OpenShoresMain@063e763 src/lib/math/auscface.cpp:4241-4255). So the v2 payload is the old one with every face list
//! swapped: a mesh-like part's list (AuScMeshBase, AuScVoid, AuScBarrier), and each state mesh of a state part
//! (AuScStatePart::operator>>, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:10523-10534). Each part's v2
//! bytes are kept on the part, which never changes, so a check after an edit encodes only the parts the edit changed.

use crate::format::binary::{Bytes, Reader};
use crate::format::design::Encoded;
use crate::format::errors::SohError;
use crate::format::face_list_v2::{refused, Encoder};
use crate::format::parts::{read_part_header, read_states, Part, PartKind, PartList};

/// A part's old bytes (`old` from its type byte on) with its face lists in v2.
fn part_v2(p: &Part, old: &[u8], encoder: &mut Encoder) -> Result<Vec<u8>, SohError> {
    let mut out = Vec::with_capacity(old.len() / 2 + 64);
    let mut r = Reader { data: old, pos: 1 };
    read_part_header(&mut r)?;
    let mut at = r.pos;
    out.extend_from_slice(&old[..at]);
    let mut list = |at: usize, out: &mut Vec<u8>| encoder.face_list(old, at, out).ok_or_else(|| refused(&format!("part {}: ", p.id)));
    match p.kind() {
        PartKind::List => at = list(at, &mut out)?,
        PartKind::State => {
            out.extend_from_slice(&old[at..at + 2]);
            read_states(&mut r, |r, state| {
                out.push(state.0);
                r.pos = list(r.pos, &mut out)?;
                Ok(())
            })?;
            at = r.pos;
        }
        PartKind::Quad | PartKind::Path => {}
    }
    out.extend_from_slice(&old[at..]);
    Ok(out)
}

/// The v2 payload of a design whose old one is `old`: every face list in the v2 layout, all else as it was. Refused where
/// the game's encoder refuses a list.
pub fn v2_payload(old: &Encoded, parts: &PartList) -> Result<Vec<u8>, SohError> {
    let mut encoder = Encoder::default();
    let mut pieces: Vec<&Bytes> = Vec::with_capacity(parts.len());
    for (p, at) in parts.iter().zip(&old.parts) {
        let kept = &p.memo.get_or_init(Box::default).v2;
        pieces.push(match kept.get() {
            Some(b) => b,
            None => {
                let made = part_v2(p, &old.payload[at.clone()], &mut encoder)?.into();
                kept.get_or_init(|| made)
            }
        });
    }
    // The part list: a u16 count, then each part's u16 id and its bytes (AuScParts::operator>>).
    let list = old.parts_at + 2;
    let end = old.parts.last().map_or(list, |at| at.end);
    let mut out = Vec::with_capacity(list + pieces.iter().map(|b| 2 + b.len()).sum::<usize>() + old.payload.len() - end);
    out.extend_from_slice(&old.payload[..list]);
    for (b, at) in pieces.iter().zip(&old.parts) {
        out.extend_from_slice(&old.payload[at.start - 2..at.start]);
        out.extend_from_slice(b);
    }
    out.extend_from_slice(&old.payload[end..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use crate::format::design::{decode_design, encode_design, encode_design_with_parts, replaced, tests::payload};
    use crate::format::face_list_v2::face_list_v2;
    use crate::format::geometry::{tests::every_type, FaceListMode};
    use crate::format::parts::{tests::part, Part, PartList};
    use std::sync::{Arc, OnceLock};

    #[test]
    fn each_face_list_is_swapped_for_its_length_and_block_and_nothing_else_changes() {
        let d = decode_design(&payload(1, 6, false)).unwrap();
        let door = crate::format::parts::read_part(&mut crate::format::binary::Reader::new(&part(6, 0x11, &[0; 65])), crate::format::parts::PartId(40), 6).unwrap();
        let d = replaced(&d, 1, door);
        let old = encode_design(&d, FaceListMode::Old).unwrap();
        let v2 = encode_design(&d, FaceListMode::V2).unwrap();
        // The mesh part's list, the door's two.
        let block = |list: &[u8]| {
            let b = face_list_v2(list).unwrap();
            [&(b.len() as u32).to_be_bytes()[..], &b].concat()
        };
        let list = every_type();
        let empty = [&[4][..], &[0; 4]].concat();
        let mut want = Vec::new();
        let mut rest = &old[..];
        while let Some(at) = rest.windows(list.len()).position(|w| w == list) {
            want.extend_from_slice(&rest[..at]);
            want.extend(block(&list));
            rest = &rest[at + list.len()..];
            if rest.starts_with(&empty) && want.len() > v2.len() / 2 {
                want.push(4);
                want.extend(block(&[0; 4]));
                rest = &rest[5..];
            }
        }
        want.extend_from_slice(rest);
        assert_eq!(v2, want);
    }

    #[test]
    fn a_parts_v2_bytes_are_kept_on_the_part_and_an_edit_encodes_only_what_it_changed() {
        let d = decode_design(&payload(1, 6, false)).unwrap();
        let kept = |p: &Arc<Part>| p.memo.get().and_then(|m| m.v2.get().cloned());
        assert!(d.parts.iter().all(|p| kept(p).is_none()));
        let first = encode_design(&d, FaceListMode::V2).unwrap();
        let bytes: Vec<_> = d.parts.iter().map(|p| kept(p).unwrap()).collect();
        assert_eq!(encode_design(&d, FaceListMode::V2), Ok(first.clone()));
        assert!(d.parts.iter().zip(&bytes).all(|(p, b)| Arc::ptr_eq(&kept(p).unwrap(), b)));
        let p = d.parts.get(0).unwrap();
        let mut header = p.header.clone();
        header.bits ^= 1;
        let crate::format::parts::PartBody::List { mesh, suffix } = &p.body else { panic!("not a mesh") };
        let body = crate::format::parts::PartBody::List { mesh: mesh.clone(), suffix: suffix.clone() };
        let e = replaced(&d, 0, Part { rev: crate::rev::Rev::mint(), header, body, memo: OnceLock::new(), ..*p.as_ref() });
        let second = encode_design(&e, FaceListMode::V2).unwrap();
        assert!(second.len() == first.len() && second != first);
        assert!(Arc::ptr_eq(&kept(e.parts.get(1).unwrap()).unwrap(), &bytes[1]));
        // What is kept is what is used, with nothing encoded again: bytes put there by hand come out.
        let planted = decode_design(&payload(1, 6, false)).unwrap();
        assert!(planted.parts.get(1).unwrap().memo.get_or_init(Box::default).v2.set([0xab; 9].into()).is_ok());
        let out = encode_design(&planted, FaceListMode::V2).unwrap();
        assert!(out.windows(9).any(|w| w == [0xab; 9]) && !first.windows(9).any(|w| w == [0xab; 9]));
    }

    #[test]
    fn a_design_without_parts_is_the_same_and_a_list_the_encoder_refuses_names_its_part() {
        let d = decode_design(&payload(1, 6, false)).unwrap();
        let none = crate::format::design::Design::made((*d.head).clone(), PartList::new([].into()));
        assert_eq!(encode_design(&none, FaceListMode::V2), encode_design(&none, FaceListMode::Old));
        assert!(encode_design_with_parts(&none).is_ok_and(|e| e.parts.is_empty()));
        // A corner trailer with a has-what bit the game never writes.
        let mut b = part(1, 0x11, &[]);
        let at = b.len() - every_type().len() + 6 + 56;
        assert_eq!(b[at], 0);
        b[at] = 0x20;
        let p = crate::format::parts::read_part(&mut crate::format::binary::Reader::new(&b), crate::format::parts::PartId(5), 1).unwrap();
        let e = encode_design(&replaced(&d, 0, p), FaceListMode::V2).unwrap_err();
        assert_eq!((e.kind, &e.message[..]), ("FaceListV2Error", "part 5: a face list the game can't write as blueprint v2 (a face or corner its encoder refuses)"));
    }
}
