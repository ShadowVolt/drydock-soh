// SPDX-License-Identifier: MIT
//! Library textures that don't repeat up and down (format/clamp.ts): the current client's ids 122 to 128 repeat sideways
//! only (wrap s, clamp t). Tiling UVs on one smear its edge row, so everything that sets UVs or palette slots says so,
//! in these words.

use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::{shown_slot, Slot, ARCHIVE_LIBRARY_TEXTURE_COUNT, LIBRARY_TEXTURE_COUNT, PALETTE_SIZE};
use crate::js::jsnum::{js_max, js_min, parse_js_number, to_fixed, to_js_string};
use crate::mesh::Mesh;

/// The slot that, with no image, shows the hull material's plating whatever its library id (SCTEXI_Material).
const MATERIAL_SLOT: usize = 1;
/// A v this little outside 0 to 1 is rounding.
const EPS: f64 = 1e-4;

/// Whether a library texture clamps up and down: the ids only the current client has.
pub fn clamps_in_v(id: u16) -> bool {
    (ARCHIVE_LIBRARY_TEXTURE_COUNT..LIBRARY_TEXTURE_COUNT).contains(&id)
}

/// What to know of a library texture that clamps up and down, and what to do.
pub fn clamp_note(id: u16) -> String {
    format!(
        "library texture {id} repeats sideways only: above v 1 and below v 0 it shows its edge row, smeared. Keep its faces' v within 0 to 1 (transformUV scales and moves UVs), or use a library texture that repeats both ways (0 to {}) or an image of your own",
        ARCHIVE_LIBRARY_TEXTURE_COUNT - 1
    )
}

/// The library id slot `s` of a palette shows, if that texture clamps up and down; else None (an image, or slot 1's
/// plating, never does).
pub fn clamped_slot(palette: &[Slot], s: usize) -> Option<u16> {
    let p = palette.get(s)?;
    (s != MATERIAL_SLOT && p.image.as_ref().is_none_or(|i| i.png.bytes.is_empty()) && clamps_in_v(p.tex_lib_id)).then_some(p.tex_lib_id)
}

/// Faces of meshes: a mesh and the number of one of its faces.
pub type FaceOf<'a> = (&'a Mesh, u32);

/// How many of `faces` have v outside 0 to 1, and the least and greatest v among those; None when none has.
fn v_outside<'a>(faces: impl Iterator<Item = FaceOf<'a>>) -> Option<(usize, [f64; 2])> {
    let mut n = 0;
    let mut v = [f64::INFINITY, f64::NEG_INFINITY];
    for (m, f) in faces {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for c in m.corners(f) {
            let y = m.uv.at(c)[1];
            lo = js_min(lo, y);
            hi = js_max(hi, y);
        }
        if lo < -EPS || hi > 1.0 + EPS {
            n += 1;
            v = [js_min(v[0], lo), js_max(v[1], hi)];
        }
    }
    (n > 0).then_some((n, v))
}

/// A number to three places, with no zeros at its end.
fn num(x: f64) -> String {
    to_js_string(parse_js_number(&to_fixed(x, 3)))
}

/// clamp_note, with how many of `faces` (on slot `s`) it is true of, when it is of any.
pub fn clamp_note_for<'a>(id: u16, s: usize, faces: impl Iterator<Item = FaceOf<'a>>) -> String {
    let Some((n, v)) = v_outside(faces) else { return clamp_note(id) };
    let (count, go) = if n == 1 { ("1 face".to_owned(), "goes") } else { (format!("{n} faces"), "go") };
    format!("{}. {count} on slot {s} {go} outside, with v from {} to {}", clamp_note(id), num(v[0]), num(v[1]))
}

/// A note for each slot of `palette` where some of `faces` tile a texture that clamps up and down.
pub fn clamp_notes<'a>(palette: &[Slot], faces: impl Iterator<Item = FaceOf<'a>>) -> Result<Vec<String>, SohError> {
    let mut by: [Vec<FaceOf>; PALETTE_SIZE] = Default::default();
    for (m, f) in faces {
        let s = shown_slot(decode_face_attr(m.attr(f))?.tex_index) as usize;
        if clamped_slot(palette, s).is_some() {
            by[s].push((m, f));
        }
    }
    Ok(by
        .iter()
        .enumerate()
        .filter(|(_, faces)| v_outside(faces.iter().copied()).is_some())
        .filter_map(|(s, faces)| Some(clamp_note_for(clamped_slot(palette, s)?, s, faces.iter().copied())))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::header::{empty_slots, Stored};
    use crate::mesh::MeshBuilder;

    #[test]
    fn a_slot_that_clamps_is_noted_with_the_faces_that_leave_it() {
        let mut slots = empty_slots([0; PALETTE_SIZE]);
        for s in [1, 3, 14] {
            slots[s].tex_lib_id = 122;
        }
        slots[5] = Slot { tex_lib_id: 128, image: Some(Stored::new(&[1])), name: None };
        assert_eq!([0, 1, 3, 5, 14, 15].map(|s| clamped_slot(&slots, s)), [None, None, Some(122), None, Some(122), None]);
        assert!(!clamps_in_v(121) && clamps_in_v(122) && clamps_in_v(128) && !clamps_in_v(129));
        // Faces on slot 3 (one inside, one within the rounding, two outside), slot 15 (shown as 14) and slot 1.
        let mut b = MeshBuilder::new(6, 6);
        for (slot, v) in [(3, [0.0, 1.0]), (3, [-0.00005, 0.5]), (3, [0.5, 1.5]), (3, [-2.25, 0.0]), (15, [0.0, 3.0]), (1, [0.0, 9.0])] {
            for y in [v[0], v[1], 0.5] {
                b.corner([0.0; 3], [0.0; 3], [7.0, y], &[0]);
            }
            b.face(1, &[2, slot], &[], None);
        }
        let m = b.finish(None);
        let notes = clamp_notes(&slots, (0..6).map(|f| (&*m, f))).unwrap();
        assert_eq!(notes, [format!("{}. 2 faces on slot 3 go outside, with v from -2.25 to 1.5", clamp_note(122)), format!("{}. 1 face on slot 14 goes outside, with v from 0 to 3", clamp_note(122))]);
        assert_eq!(clamp_note_for(122, 3, [(&*m, 0)].into_iter()), clamp_note(122));
    }
}
