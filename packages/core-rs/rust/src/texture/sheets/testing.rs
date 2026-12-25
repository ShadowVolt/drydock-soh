// SPDX-License-Identifier: MIT
//! Small textured ships for the tests of the guess, of the islands and of trimUse.

use crate::companion::surface::surface_of;
use crate::companion::surface_trim::{TrimBand, TrimBands, TrimBox};
use crate::companion::{Companion, SurfaceEntry, SurfaceTexture, Text, TexturePlace};
use crate::format::design::Design;
use crate::format::header::Stored;
use crate::format::part_types::DOOR;
use crate::format::parts::{Part, PartBody, StateBody, StateId, StateMesh};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::testing::{design, plain};
use crate::texture::image::{Image, PngOptions};
use crate::texture::slots::{freed_slot, with_slots};
use crate::vec3::{cross, length_hypot, scale, sub, Vec2, Vec3};
use std::sync::{Arc, OnceLock};

/// A face: its corners on the ship in feet, counterclockwise as one looks at it, and as UVs.
pub type Quad = ([Vec3; 4], [Vec2; 4]);

/// Stored clockwise, as the game winds. All on slot 0.
fn mesh_of(faces: &[Quad]) -> Arc<Mesh> {
    let mut b = MeshBuilder::new(faces.len() * 2, faces.len());
    for (at, uv) in faces {
        let n = cross(&sub(&at[1], &at[0]), &sub(&at[2], &at[0]));
        let n = scale(&n, 1.0 / length_hypot(&n));
        [0, 3, 2, 2, 1, 0].iter().for_each(|k| b.corner(at[*k], n, uv[*k], &[0]));
        b.face(2, &[0], &[], None);
    }
    b.finish(None)
}

fn grouped(mut p: Part, group: &str) -> Arc<Part> {
    p.header.group = (!group.is_empty()).then(|| group.encode_utf16().collect());
    Arc::new(p)
}

/// Part `id` of type `ty`, in group `group` ("" for none), of these faces. All on slot 0.
pub fn quads(id: u16, ty: u8, group: &str, faces: &[Quad]) -> Arc<Part> {
    grouped(plain(id, ty, 0x11, PartBody::List { mesh: mesh_of(faces), suffix: [].into() }), group)
}

/// A door that stands in state `current` and has these faces in each of `states`.
pub fn door(id: u16, group: &str, current: u8, states: &[u8], faces: &[Quad]) -> Arc<Part> {
    let meshes = states.iter().map(|s| StateMesh { state: StateId(*s), mesh: mesh_of(faces) }).collect();
    // A door of this version has no fields after its meshes.
    grouped(plain(id, DOOR, 0x01, PartBody::State(Arc::new(StateBody { current: StateId(current), meshes, rest: [].into(), memo: OnceLock::new() }))), group)
}

/// The same part with all its faces on another slot.
pub fn on_slot(p: &Part, slot: u8) -> Arc<Part> {
    let moved = |m: &Arc<Mesh>| {
        let mut b = MeshBuilder::new(m.corners_len(), m.faces() as usize);
        for f in 0..m.faces() {
            m.corners(f).for_each(|c| b.corner(*m.shape.pos.view().at(c), *m.nrm.view().at(c), m.uv.at(c), &[0]));
            // One byte says that the slot follows.
            b.face(m.kind(f), &[0x02, slot], &[], None);
        }
        b.finish(None)
    };
    let body = match &p.body {
        PartBody::List { mesh, suffix } => PartBody::List { mesh: moved(mesh), suffix: suffix.clone() },
        PartBody::State(s) => {
            let meshes = s.meshes.iter().map(|m| StateMesh { state: m.state, mesh: moved(&m.mesh) }).collect();
            PartBody::State(Arc::new(StateBody { current: s.current, meshes, rest: s.rest.clone(), memo: OnceLock::new() }))
        }
        other => other.clone(),
    };
    Arc::new(p.with_body(body))
}

/// An upright face seen from -y: from its lower left corner `w` along x and `h` up, over these columns and rows of a picture of `size` px.
pub fn wall([x, y, z]: Vec3, w: f64, h: f64, size: Vec2, [left, right]: Vec2, [top, bottom]: Vec2) -> Quad {
    let (u, v) = ([left / size[0], right / size[0]], [1.0 - bottom / size[1], 1.0 - top / size[1]]);
    ([[x, y, z], [x + w, y, z], [x + w, y, z + h], [x, y, z + h]], [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]])
}

/// The parts, a plain picture of that size in slot 0, no notes, and the id the texture list gives it.
pub fn ship(parts: Vec<Arc<Part>>, size: Vec2) -> (Arc<Design>, Arc<Companion>, Text) {
    let png = Image::new(size[0], size[1], None).unwrap().to_png(&PngOptions::default()).unwrap();
    // The other slots of the design that is read here hold bytes that are no picture.
    let d = with_slots(&design(parts), |s| {
        (0..).zip(s.iter_mut()).for_each(|(i, x)| *x = freed_slot(i));
        s[0].image = Some(Stored::new(&png));
    });
    let d = d.unwrap();
    let c = Arc::new(Companion::default());
    let id = surface_of(&d, &c).unwrap().textures.iter().find(|t| t.place.is_some_and(|p| p.slot == 0)).unwrap().id.clone();
    (d, c, id)
}

/// Notes with one texture a place, all on slot 0, each a copy of the one the list has there: "tex-1" on.
fn noted(d: &Arc<Design>, textures: impl Iterator<Item = (Option<[u16; 4]>, Option<TrimBands>)>) -> Arc<Companion> {
    let entry = surface_of(d, &Arc::new(Companion::default())).unwrap();
    let of = entry.textures.iter().find(|t| t.place.is_some_and(|p| p.slot == 0)).unwrap();
    let one = |(i, (rect, trim)): (usize, (Option<[u16; 4]>, Option<TrimBands>))| SurfaceTexture { id: format!("tex-{}", i + 1).into(), place: Some(TexturePlace { slot: 0, rect }), trim: trim.map(Arc::new), ..of.clone() };
    let surface = SurfaceEntry { textures: Arc::new(textures.enumerate().map(one).collect()), ..(*entry).clone() };
    Arc::new(Companion { surface: Some(Arc::new(surface)), ..Companion::default() })
}

/// Notes with strips on these rows and pieces in these boxes of the picture in slot 0, which is texture "tex-1".
pub fn with_strips(d: &Arc<Design>, size: [u16; 2], px_per_ft: Option<f64>, rows: &[[u16; 2]], boxes: &[[u16; 4]]) -> Arc<Companion> {
    let bands = rows.iter().enumerate().map(|(i, [top, bottom])| TrimBand { id: format!("band-{}", i + 1).into(), name: format!("Strip {}", i + 1).into(), top: *top, bottom: *bottom }).collect();
    let boxes = boxes.iter().enumerate().map(|(i, r)| TrimBox { id: format!("box-{}", rows.len() + i + 1).into(), name: format!("Piece {}", i + 1).into(), rect: *r }).collect();
    noted(d, [(None, Some(TrimBands { size, px_per_ft, bands, boxes }))].into_iter())
}

/// Notes with a texture on each of these rectangles of the picture in slot 0.
pub fn with_pieces(d: &Arc<Design>, rects: &[[u16; 4]]) -> Arc<Companion> {
    noted(d, rects.iter().map(|r| (Some(*r), None)))
}
