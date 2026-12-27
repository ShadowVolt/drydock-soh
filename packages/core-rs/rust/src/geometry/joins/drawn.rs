// SPDX-License-Identifier: MIT
//! Which faces of a ship are drawn, and which hide what is behind them. A face isn't drawn with an opacity of 0, with a picture that is clear all
//! over, or with a surface effect past the game's own: builders make volume and barriers of such parts.

use crate::checks::kept::Kept;
use crate::format::design::Design;
use crate::format::geometry::decode_face_attr;
use crate::format::header::{shown_slot, Png, PALETTE_SIZE};
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::Part;
use crate::geometry::joins::solid::shown_mesh;
use crate::geometry::png::{decode_png, pixel_rgba};
use crate::geometry::walls::{skin_of_faces, Skin};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::bodies::in_ship;
use crate::model::edit::State;
use crate::model::index::is_omitted;
use crate::render::lighting::DISCARD_ALPHA;
use crate::render::textures::DECALS_ID;
use std::cell::OnceCell;
use std::hash::{Hash, Hasher};

/// How much of a picture is clear, as the game's shader takes it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Clear {
    Nowhere,
    InPlaces,
    AllOver,
}

/// Opacities up to this can't be seen (render/scene.rs), and from this on nothing is seen through them.
const SEEN: f32 = 0.003;
const WHOLE: f32 = 0.999;
/// The effects the game draws are below this (render/scene.rs).
const EFFECTS: u8 = 32;

fn clear_in(png: &Png) -> Clear {
    *png.memo.get_or_init(Box::default).clear.get_or_init(|| {
        // One that can't be read shows its slot's library texture.
        let Ok(img) = decode_png(&png.bytes, None) else { return Clear::Nowhere };
        if matches!(img.color_type as u32, 0 | 2 | 3) && img.transparency.is_none() {
            return Clear::Nowhere;
        }
        let (mut clear, mut solid) = (false, false);
        for (x, y) in (0..img.height).flat_map(|y| (0..img.width).map(move |x| (x, y))) {
            let gone = pixel_rgba(&img, x, y)[3] <= DISCARD_ALPHA;
            (clear, solid) = (clear || gone, solid || !gone);
            if clear && solid {
                return Clear::InPlaces;
            }
        }
        if clear { Clear::AllOver } else { Clear::Nowhere }
    })
}

/// What a design's palette says of its faces. A picture is read when the first face with it is asked about.
pub struct Drawn<'a> {
    design: &'a Design,
    slots: [OnceCell<Clear>; PALETTE_SIZE],
}

impl<'a> Drawn<'a> {
    pub fn of(design: &'a Design) -> Drawn<'a> {
        Drawn { design, slots: Default::default() }
    }

    fn slot(&self, k: u8) -> Clear {
        *self.slots[usize::from(k)].get_or_init(|| {
            let slot = &self.design.head.header.slots[usize::from(k)];
            match &slot.image {
                Some(i) => clear_in(&i.png),
                None if k != 1 && f64::from(slot.tex_lib_id) == DECALS_ID => Clear::InPlaces,
                None => Clear::Nowhere,
            }
        })
    }

    /// Whether a face with these attributes is drawn, and whether it hides what is behind it.
    fn looks(&self, attr: &[u8]) -> (bool, bool) {
        let Ok(a) = decode_face_attr(attr) else { return (true, true) };
        let opacity = a.opacity.unwrap_or(1.0);
        if !(opacity > SEEN) || a.surface_effect.is_some_and(|e| e >= EFFECTS) {
            return (false, false);
        }
        let clear = self.slot(shown_slot(a.tex_index));
        (clear != Clear::AllOver, clear == Clear::Nowhere && opacity >= WHOLE)
    }

    pub fn face(&self, m: &Mesh, f: u32) -> bool {
        self.looks(m.attr(f)).0
    }

    /// Whether any face is drawn.
    pub fn any(&self, m: &Mesh) -> bool {
        let mut last = None;
        (0..m.faces()).any(|f| {
            let b = m.attrs.block_of(f);
            // One asked about before wasn't drawn, or this had ended.
            last.replace(b) != Some(b) && self.face(m, f)
        })
    }

    /// The faces of a part that hide what is behind them; None when none does.
    fn hiding(&self, p: &Part) -> Option<Skin> {
        let m = in_ship(p, shown_mesh(p)?);
        let looks: Vec<bool> = (0..m.attrs.blocks()).map(|b| self.looks(m.attrs.block(b)).1).collect();
        if looks.iter().all(|x| *x) {
            return skin_of_faces(&m);
        }
        static SOME: Kept<Option<Skin>, (crate::rev::Rev, u64)> = Kept::new(2000);
        let mut h = std::collections::hash_map::DefaultHasher::new();
        looks.hash(&mut h);
        let some = || {
            let hides: Vec<u32> = (0..m.faces()).filter(|f| looks[m.attrs.block_of(*f)]).collect();
            let mut out = MeshBuilder::new(m.corners_len() / 3, hides.len());
            hides.iter().for_each(|f| {
                out.copy_faces(&m, *f..*f + 1);
            });
            Ok(if hides.is_empty() { None } else { skin_of_faces(&out.finish(Some(&m))) })
        };
        SOME.get_or((p.rev, h.finish()), crate::checks::kept::ALWAYS, some).ok()?
    }
}

fn may_hide(p: &Part) -> bool {
    matches!(p.ty, HULL | MESH) && !is_omitted(p)
}

/// What hides a place of the finished ship from an eye outside: the Hull and Mesh faces nothing is seen through, of open parts too.
pub fn hiders_of(on: &State) -> Vec<Skin> {
    let drawn = Drawn::of(on.design());
    let finite = |s: &Skin| s.node.iter().take(6).all(|x| x.is_finite());
    on.design().parts.iter().filter(|p| may_hide(p)).filter_map(|p| drawn.hiding(p)).filter(finite).collect()
}

/// A number for all `hiders_of` hangs on.
pub fn hiders_print(on: &State) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    on.design().parts.iter().filter(|p| may_hide(p)).for_each(|p| p.rev.0.hash(&mut h));
    for s in &on.design().head.header.slots {
        (s.tex_lib_id, s.image.as_ref().map(|i| i.png.rev.0)).hash(&mut h);
    }
    h.finish()
}

/// The face a triangle is of: triangles are numbered through a mesh's faces.
pub fn face_of(m: &Mesh, tri: u32) -> u32 {
    let (mut lo, mut hi) = (0, m.faces());
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if m.tris(mid).start <= tri { lo = mid } else { hi = mid }
    }
    lo
}
