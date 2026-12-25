// SPDX-License-Identifier: MIT
//! What the Surface tab's view displays read face by face: each picked face's texel density and stretch, as uv_islands
//! measures an island (islands.rs figures, on the face alone), with the density Auto aims at for its part
//! (auto_density.rs: boarding distance for the hull's own faces, standing distance for kit pieces and props), so the
//! Density display colors against a target even on a library texture; and the textures the picked faces show, whether each
//! is a picture (never tiled, ruling R29) and whether moving its UVs would change how it looks (has_authored_pixels), which
//! the U menu's Keep look and the projection gizmo's size stop read.

use crate::companion::surface::{surface_of, tiled_slots};
use crate::companion::{Companion, Text, UvLayer};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::given::MeshFace;
use crate::js::map::JsMap;
use crate::planned::Makers;
use crate::texture::auto_density::{is_kit_part, target_px_per_ft, DensityRole, BOARDING_FT};
use crate::texture::charts::face_geom;
use crate::texture::islands::{figures, layer_selection, texture_px};
use crate::texture::look::has_authored_pixels;
use crate::texture::pack_islands::{held_inside, region_of};
use crate::texture::screens::draw::STANDING_FT;
use crate::texture::sheets::trim_use::counts;
use crate::texture::surface_state::{has_image, slot_of_face, with_entry, FaceAt};
use crate::texture::uv::{resolve_selection, MeshSelection, UvSelection};
use crate::vec3::Vec2;
use std::collections::HashMap;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// One picked face's figures.
#[derive(Clone)]
pub struct FaceFigures {
    pub part: PartId,
    pub state: Option<StateId>,
    pub face: u32,
    /// Texture pixels per foot (its slot's image or library texture, at its own size), or None on the Effects layer or with no area.
    pub px_per_ft: Option<f64>,
    /// Area-weighted mean of its triangles' stretch (larger scale over smaller, less 1).
    pub stretch: f64,
    /// Its worst triangle's stretch.
    pub max_stretch: f64,
    /// The px per foot the face is measured against. A face on a picture (not repeating): what Auto aims at for its part,
    /// one texel a screen pixel at boarding distance (hull) or standing distance (kit), before Auto's floor and caps. A
    /// face on a repeating texture or a library texture: the texture at its repeat size (its px across over the list's
    /// repeat size, else 2 ft: a repeat's height follows the image's shape), so a surface laid as meant reads near, not over.
    pub target: f64,
    /// Which target: 'auto' (a picture's) or 'repeat' (a repeating or library texture's own scale).
    pub against: FaceFiguresAgainst,
}

named! {
    /// Which target a face is measured against.
    pub enum FaceFiguresAgainst {
        Auto = "auto",
        Repeat = "repeat",
    }
}

/// The px per foot Auto aims at for a part's faces: the hull's own from boarding distance, a kit piece's or prop's from standing distance.
pub fn density_target(role: DensityRole) -> f64 {
    target_px_per_ft(if role == DensityRole::Hull { BOARDING_FT } else { STANDING_FT })
}

fn face_at(m: &MeshSelection, face: u32) -> FaceAt {
    FaceAt { part: m.part, state: m.state, face, f: MeshFace { mesh: m.faces.clone(), face } }
}

/// faceFigures(d, c, sel, layer?): every picked face's density and stretch on `layer`, as an island of that face alone
/// measures, with its part's density target. Mesh by mesh, faces ascending.
pub fn face_figures(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], layer: UvLayer) -> Result<Vec<FaceFigures>, SohError> {
    let mut out = vec![];
    let mut targets: HashMap<PartId, f64> = HashMap::new();
    let entry = surface_of(d, c)?;
    let repeat_ft = entry.repeat_size.unwrap_or(2.0);
    // Worked out for the first face that asks: it reads every face of the design.
    let mut tiled = None;
    for m in layer_selection(d, sel, layer, "can't measure the faces")? {
        let target = *targets.entry(m.part).or_insert_with(|| density_target(if is_kit_part(d, c, m.part) { DensityRole::Kit } else { DensityRole::Hull }));
        for i in &m.picked {
            let f = figures(d, &m, &[*i], layer)?;
            let mut own = None;
            if layer == UvLayer::Base {
                // A face on a slot the list holds no texture for repeats as a derived list reads it: a library texture does,
                // an image only when its faces run past its edge (tiled_slots).
                let repeats = match region_of(d, &entry, &face_at(&m, *i))? {
                    Some(r) => r.t.repeats,
                    None => {
                        let slot = slot_of_face((&m.faces, *i))?;
                        !d.head.header.slots.get(usize::from(slot)).is_some_and(has_image) || tiled.get_or_insert_with(|| tiled_slots(d)).has(&slot)
                    }
                };
                if repeats {
                    own = texture_px(d, (&m.faces, *i))?.map(|px| px[0] / repeat_ft);
                }
            }
            // An own scale of 0 or NaN counts as none for the name, though it is what the target says.
            let against = if own.is_some_and(|o| o != 0.0 && !o.is_nan()) { FaceFiguresAgainst::Repeat } else { FaceFiguresAgainst::Auto };
            out.push(FaceFigures { part: m.part, state: m.state, face: *i, px_per_ft: f.px_per_ft, stretch: f.stretch, max_stretch: f.max_stretch, target: own.unwrap_or(target), against });
        }
    }
    Ok(out)
}

/// A texture the picked faces show.
#[derive(Clone)]
pub struct FaceTexture {
    pub id: Text,
    pub name: Text,
    /// A picture (not a repeating Surface).
    pub picture: bool,
    /// Its size in px as the faces show it: its slot's image, or its rect on a sheet.
    pub size: Vec2,
    /// A picture whose UVs stay inside it (R29, pack_islands.rs held_inside): one on a shared sheet. A picture alone on its
    /// slot may run past its edge, as the game repeats a whole slot image.
    pub held: bool,
    /// Moving its UVs would change how it looks (has_authored_pixels): Keep look has something to keep.
    pub authored: bool,
    /// How many of the faces asked about show it, as they are stored, and their area in square feet. A part's count in one state.
    pub faces: usize,
    pub area: f64,
}

/// faceTextures(d, c, sel): the textures of the texture list the picked faces show on the Base layer (a face of a sheet
/// shows the piece its UVs lie in), each once, in the order first met. Faces on a slot the list holds no picture of (a
/// library texture alone) give none.
pub fn face_textures(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection]) -> Result<Vec<FaceTexture>, SohError> {
    let entry = surface_of(d, c)?;
    let with = with_entry(c, &entry);
    let picked = resolve_selection(d, sel, "can't read the faces' textures")?;
    // Of a part picked in several states, as a door is, the faces of one count: those trimUse counts, else of the first picked.
    let own = |m: &MeshSelection| d.parts.held(m.part).is_none_or(|p| counts(p, m.state));
    let counted = |i: usize| own(&picked[i]) || !picked.iter().any(|m| m.part == picked[i].part && own(m)) && picked.iter().position(|m| m.part == picked[i].part) == Some(i);
    let mut out: JsMap<Text, FaceTexture> = JsMap::new();
    for (k, m) in picked.iter().enumerate() {
        let counted = counted(k);
        for i in &m.picked {
            let Some(r) = region_of(d, &entry, &face_at(m, *i))? else { continue };
            if !out.has(&r.t.id) {
                let authored = has_authored_pixels(d, &with, r.t.id.as_str().unwrap_or(""))?;
                let held = !r.t.repeats && held_inside(&r);
                out.set(r.t.id.clone(), FaceTexture { id: r.t.id.clone(), name: r.t.name.clone(), picture: !r.t.repeats, size: [r.w, r.h], held, authored, faces: 0, area: 0.0 });
            }
            if let Some(t) = out.get_mut(&r.t.id).filter(|_| counted) {
                t.faces += 1;
                t.area += face_geom((&m.faces, *i)).area;
            }
        }
    }
    Ok(out.into_entries().map(|e| e.1).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::part_types::MESH;
    use crate::given::{FacesOrAll, StateOrAll};
    use crate::texture::sheets::testing::{door, quads, ship, wall, with_pieces};
    use crate::texture::uv::UvSelectionInclude;

    /// Two textures side by side on one picture: two walls of 40 and 10 square feet on the left one, and a door of 21 on the right one.
    #[test]
    fn the_picked_faces_textures_say_how_much_of_each() {
        let size = [128.0, 64.0];
        let states: Vec<u8> = (0..=10).collect();
        let walls = [wall([0.0; 3], 10.0, 4.0, size, [2.0, 62.0], [2.0, 62.0]), wall([20.0, 0.0, 0.0], 5.0, 2.0, size, [2.0, 62.0], [2.0, 62.0])];
        let (d, _, _) = ship(vec![quads(1, MESH, "", &walls), door(2, "", 10, &states, &[wall([40.0, 0.0, 0.0], 3.0, 7.0, size, [66.0, 126.0], [2.0, 62.0])])], size);
        let c = with_pieces(&d, &[[0, 0, 64, 64], [64, 0, 64, 64]]);
        let pick = |part: u16, faces, state| UvSelection { part: PartId(part), faces, state, include: Some(UvSelectionInclude::All), fault: None };
        let of = |sel: &[UvSelection]| face_textures(&d, &c, sel).unwrap().iter().map(|t| (t.id.to_string(), t.faces, (t.area * 100.0).round() / 100.0)).collect::<Vec<_>>();
        let every = [pick(1, FacesOrAll::All, None), pick(2, FacesOrAll::All, Some(StateOrAll::All))];
        assert_eq!(of(&every), [("tex-1".to_owned(), 2, 50.0), ("tex-2".to_owned(), 1, 21.0)]);
        assert_eq!(of(&[pick(1, FacesOrAll::These(vec![1]), None)]), [("tex-1".to_owned(), 1, 10.0)]);
        // The door as it stands open, picked by itself, is still one door.
        assert_eq!(of(&[pick(2, FacesOrAll::All, Some(StateOrAll::One(StateId(10))))]), [("tex-2".to_owned(), 1, 21.0)]);
    }
}
