// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Helpers for building new content (format/build.ts).

use crate::format::binary::QColor;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::parts::{Part, PartBody, PartHeader, PartId, PartList, PART_WRITE_VERSION};
use crate::mesh::{Columns, Mesh, MeshBuilder};
use crate::rev::Rev;
use crate::vec3::{cross, dot, sub, Vec3};
use std::sync::{Arc, OnceLock};

/// Whether cross(b-a, c-a) points the same way as the summed corner normals.
pub fn tri_normal_agrees_with_stored([a, b, c]: [&Vec3; 3], [na, nb, nc]: [&Vec3; 3]) -> bool {
    let n = cross(&sub(b, a), &sub(c, a));
    let s: Vec3 = std::array::from_fn(|k| na[k] + nb[k] + nc[k]);
    dot(&n, &s) > 0.0
}

/// Axis-aligned box: 6 quad faces, each 2 tris, outward normals, UVs 0..1.
pub fn box_faces(min: &Vec3, max: &Vec3) -> Arc<Mesh> {
    let ([x0, y0, z0], [x1, y1, z1]) = (*min, *max);
    // Each face: outward normal and 4 corners, counter-clockwise seen from outside (cross of the first two edges points
    // along the normal). The game's own geometry winds the other way (measured on Scout's hull: 0 of 5009 tris agree), so
    // tris are built clockwise.
    let faces: [(Vec3, [Vec3; 4]); 6] = [
        ([1.0, 0.0, 0.0], [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]]),
        ([-1.0, 0.0, 0.0], [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]]),
        ([0.0, 1.0, 0.0], [[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]]),
        ([0.0, -1.0, 0.0], [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]]),
        ([0.0, 0.0, 1.0], [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]),
        ([0.0, 0.0, -1.0], [[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]]),
    ];
    const UVS: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let mut b = MeshBuilder::new(12, 6);
    for (n, c) in faces {
        // The game stores a quad as corners A, B, C, D in order: Tri1(A, B, C), Tri2(C, D, A) (AuScFaceQuad,
        // OpenShoresMain@063e763 src/lib/math/auscface.cpp:2836), and its winding opposes the stored normal. So walk the
        // corners clockwise as seen from outside: A, B, C, D = c0, c3, c2, c1.
        for i in [0, 3, 2, 2, 1, 0] {
            b.corner(c[i], n, UVS[i], &[0]);
        }
        b.face(2, &[0], &[], None);
    }
    b.finish(None)
}

/// Lowest unused part id >= 1 (65536 when every id is used).
pub fn next_part_id(parts: &PartList) -> u32 {
    let mut used = vec![false; 1 << 16];
    parts.iter().for_each(|p| used[p.id.0 as usize] = true);
    used.iter().skip(1).position(|u| !u).map_or(1 << 16, |i| i as u32 + 1)
}

pub fn make_mesh_part(id: PartId, mesh: Arc<Mesh>, template: &PartHeader) -> Part {
    Part {
        rev: Rev::mint(),
        id,
        ty: 1,
        stored_ty: None,
        read_version: None,
        header: PartHeader { bits: 0, version: PART_WRITE_VERSION, long_bits: true, ..template.clone() },
        body: PartBody::List { mesh, suffix: [].into() },
        memo: OnceLock::new(),
    }
}

/// The mesh with the paint color on every face, the other attributes kept.
pub fn paint_faces(m: &Arc<Mesh>, paint: QColor) -> Result<Arc<Mesh>, SohError> {
    // Each block is painted once, whatever number of faces has it.
    let painted = (0..m.attrs.blocks())
        .map(|b| Ok(encode_face_attr(&FaceAttr { paint: Some(paint), ..decode_face_attr(m.attrs.block(b))? })))
        .collect::<Result<Vec<_>, SohError>>()?;
    let mut c = Columns::of(m);
    c.set_attrs((0..m.faces()).map(|f| (f, &painted[m.attrs.block_of(f)][..])));
    Ok(c.finish(Some(m)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_has_outward_normals_and_the_games_winding() {
        let m = box_faces(&[0.0, 0.0, 0.0], &[1.0, 2.0, 3.0]);
        assert_eq!((m.faces(), m.corners_len()), (6, 36));
        let (p, n) = (m.shape.pos.view(), m.nrm.view());
        for f in 0..6 {
            for t in m.tris(f) {
                assert!(!tri_normal_agrees_with_stored(p.tri(t), n.tri(t)));
            }
            // Outward: the face's corners lie on the side its normal points to.
            let mid = [0.5, 1.0, 1.5];
            assert!(m.corners(f).all(|c| dot(&sub(p.at(c), &mid), n.at(c)) > 0.0));
            // tri2 = (tri1[2], D, tri1[0]).
            let c = m.corners(f).start;
            assert_eq!((p.at(c + 3), p.at(c + 5)), (p.at(c + 2), p.at(c)));
        }
        assert!(tri_normal_agrees_with_stored([&[0.0; 3], &[1.0, 0.0, 0.0], &[0.0, 1.0, 0.0]], [&[0.0, 0.0, 1.0]; 3]));
    }

    #[test]
    fn painting_keeps_the_other_attributes_and_a_new_part_takes_the_lowest_free_id() {
        let paint = QColor { spec: 1, a: 0xffff, r: 1, g: 2, b: 3, pad: 0 };
        let mut b = MeshBuilder::new(4, 2);
        for (f, attr) in [&[0x82u8, 5, 9][..], &[0]].iter().enumerate() {
            b.copy_faces(&box_faces(&[f as f64; 3], &[9.0; 3]), 0..1);
            let _ = attr;
        }
        let mut c = b.columns();
        c.set_attrs([(0, &[0x82, 5, 9][..])]);
        let m = c.finish(None);
        let painted = paint_faces(&m, paint).unwrap();
        let a = decode_face_attr(painted.attr(0)).unwrap();
        assert_eq!((a.paint, a.tex_index, a.surface_effect), (Some(paint), Some(5), Some(9)));
        assert_eq!(decode_face_attr(painted.attr(1)).unwrap(), FaceAttr { paint: Some(paint), ..FaceAttr::default() });
        assert!(Arc::ptr_eq(&painted.shape, &m.shape));

        let template = PartHeader { bits: 5, version: 3, long_bits: false, arch_id: 4, steam_id: 0, arch_name: None, group: Some([7].into()) };
        let p = |id| Arc::new(make_mesh_part(id, m.clone(), &template));
        assert_eq!((p(PartId(1)).header.bits, p(PartId(1)).header.version, p(PartId(1)).header.long_bits, p(PartId(1)).header.arch_id), (0, PART_WRITE_VERSION, true, 4));
        assert_eq!(next_part_id(&PartList::new([p(PartId(1)), p(PartId(2)), p(PartId(4)), p(PartId(0))].into())), 3);
        assert_eq!(next_part_id(&PartList::new([].into())), 1);
    }
}
