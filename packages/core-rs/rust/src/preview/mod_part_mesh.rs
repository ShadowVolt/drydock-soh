// SPDX-License-Identifier: MIT
//! Lit textured geometry extraction for animated/hidable parts in Preview (API 1.1 `osm_part_mesh_of`).
//!
//! Wave 2 supports **Hull and generic `Part_Mesh`** only. All other part types (`Door`,
//! `Window`, `Lift`, `Decal`, etc.) return `None`.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::masked_tex_index;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::PartId;
use crate::vec3::{cross, length, sub};
use std::sync::Arc;

/// Material / palette reference taken from the dominant visible face of the extracted part.
#[derive(Clone, PartialEq, Debug)]
pub struct PartMaterialRef {
    /// Masked palette texture slot (`0..=15`).
    pub tex_index: u8,
    pub color_theme: Option<u8>,
    pub opacity: f32,
    pub emissive: f32,
    /// Face tint RGBA (`0..=255`). Defaults to opaque white when unpainted.
    pub rgba: [u8; 4],
}

/// Extracted lit geometry buffers for a single Hull or generic `Part_Mesh` part.
/// Triangle winding is counterclockwise seen from outside.
#[derive(Clone, PartialEq, Debug)]
pub struct ModPartMesh {
    pub positions: Arc<[f32]>,
    pub normals: Arc<[f32]>,
    pub uvs: Arc<[f32]>,
    pub indices: Arc<[u32]>,
    pub material_ref: PartMaterialRef,
}

/// Extracts geometry and dominant material reference for `part_id` if it is a `HULL` or `MESH`.
/// Returns `Ok(None)` for missing parts, non-hull/non-mesh part types, or parts with no visible faces.
pub fn part_mesh(d: &Design, part_id: PartId) -> Result<Option<ModPartMesh>, SohError> {
    let Some(p) = d.parts.held(part_id) else {
        return Ok(None);
    };
    if !matches!(p.ty, HULL | MESH) {
        return Ok(None);
    }

    let mut positions: Vec<f32> = vec![];
    let mut normals: Vec<f32> = vec![];
    let mut uvs: Vec<f32> = vec![];
    let mut indices: Vec<u32> = vec![];

    let mut best_area: f64 = -1.0;
    let mut material = PartMaterialRef {
        tex_index: 0,
        color_theme: None,
        opacity: 1.0,
        emissive: 0.0,
        rgba: [255, 255, 255, 255],
    };

    for m in p.meshes() {
        let pos = m.shape.pos.view();
        let nrm = m.nrm.view();
        for f in 0..m.faces() {
            let attr = decode_face_attr(m.attr(f))?;
            if attr.opacity.is_some_and(|o| !(o > 0.0)) {
                continue;
            }
            let mut face_area = 0.0_f64;
            for t in m.tris(f) {
                let c0 = t * 3;
                let tri = pos.tri(t);
                let area = length(&cross(&sub(tri[2], tri[0]), &sub(tri[1], tri[0])));
                if area.is_finite() {
                    face_area += area;
                }
                let base = (positions.len() / 3) as u32;
                for k in 0..3 {
                    let c = c0 + k;
                    let pt = pos.at(c);
                    let n = nrm.at(c);
                    let uv = m.uv.at(c);
                    positions.extend([pt[0] as f32, pt[1] as f32, pt[2] as f32]);
                    normals.extend([n[0] as f32, n[1] as f32, n[2] as f32]);
                    uvs.extend([uv[0] as f32, uv[1] as f32]);
                }
                // Stored winding is clockwise; flip to counterclockwise seen from outside.
                indices.extend([base, base + 2, base + 1]);
            }
            if face_area > best_area {
                best_area = face_area;
                material = PartMaterialRef {
                    tex_index: masked_tex_index(attr.tex_index),
                    color_theme: attr.color_theme,
                    opacity: attr.opacity.unwrap_or(1.0),
                    emissive: attr.self_illumination.unwrap_or(0.0),
                    rgba: attr.paint.map_or([255, 255, 255, 255], |q| {
                        [(q.r >> 8) as u8, (q.g >> 8) as u8, (q.b >> 8) as u8, (q.a >> 8) as u8]
                    }),
                };
            }
        }
    }

    if indices.is_empty() {
        return Ok(None);
    }

    Ok(Some(ModPartMesh {
        positions: positions.into(),
        normals: normals.into(),
        uvs: uvs.into(),
        indices: indices.into(),
        material_ref: material,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::part_types::{DECAL, DOOR, LIFT, WINDOW};
    use crate::format::parts::{Part, PartBody};
    use crate::model::testing::{design, plain};
    use std::sync::Arc;

    fn make_part(id: u16, ty: u8) -> Arc<Part> {
        Arc::new(plain(id, ty, 0x11, PartBody::List { mesh: box_faces(&[0.0; 3], &[2.0, 3.0, 4.0]), suffix: [].into() }))
    }

    #[test]
    fn hull_and_mesh_extract_valid_geometry() {
        let d = design(vec![make_part(1, HULL), make_part(2, MESH)]);
        for id in [PartId(1), PartId(2)] {
            let m = part_mesh(&d, id).unwrap().expect("expected mesh");
            assert_eq!(m.indices.len(), 12 * 3);
            assert_eq!(m.positions.len(), m.normals.len());
            assert_eq!(m.uvs.len(), (m.positions.len() / 3) * 2);
            assert_eq!(m.material_ref.opacity, 1.0);
            assert_eq!(m.material_ref.rgba, [255, 255, 255, 255]);
        }
    }

    #[test]
    fn non_hull_non_mesh_parts_return_none() {
        let d = design(vec![
            make_part(10, DOOR),
            make_part(11, WINDOW),
            make_part(12, LIFT),
            make_part(13, DECAL),
        ]);
        for id in [10, 11, 12, 13, 999] {
            assert_eq!(part_mesh(&d, PartId(id)).unwrap(), None);
        }
    }
}
