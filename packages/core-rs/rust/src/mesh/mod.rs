// SPDX-License-Identifier: MIT
//! A mesh: one face list, as flat columns that never change once made and are each shared on their own (data-layout.md).
//! Positions, normals and UVs have an entry a triangle corner, in file order; faces are ranges of triangles. It stands
//! for the TypeScript core's `Face[]` (format/geometry.ts).
//!
//! **Making one:** through `MeshBuilder`, or through `Columns` when the corners stay in place, and nothing else
//! (build.rs). **Reading one:** through a column's `view()`, taken before the loop (col.rs).
//!
//! **One form for one content,** which the builder keeps, so equal content always has equal columns:
//! - `Attrs` holds each distinct block once, in the order the faces first use them. `of` is empty with fewer than two.
//! - `trail` is None exactly when every trailer is the one byte 0. A trailer or attribute block of no bytes is kept so
//!   (it is written as the byte 0, but some tools tell the two apart).
//! - `Uvs` is F32 exactly when every value is an exact f32, by its bits: -0 and a quiet NaN stay F32.
//! - `edges` is None when no face has an edge, `hints` when no face has a hint. Hints compare by their numbers' bits.
//! - `groups` is None when every stored face stands alone, and names each group by its lowest face. It is never saved in the
//!   game's part of a file; build/hull/FACES.md has its rules.

mod build;
mod col;
mod groups;

pub(crate) use build::SameColumns;
pub use build::{Columns, MeshBuilder};
pub use groups::Groups;
pub(crate) use col::Xor;
pub use col::{Col, ColView, Val, V3};

use crate::build::hull::welded_view::WeldedView;
use crate::geometry::movement::BarrierFace;
use crate::geometry::rays::{SightData, VerticalData};
use crate::geometry::recent::Keyed;
use crate::geometry::silhouette::Silhouette;
use crate::geometry::voids::FaceListData;
use crate::rev::Rev;
use crate::vec3::Bounds;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

pub struct Mesh {
    pub rev: Rev,
    /// Where the corners are and which face owns them.
    pub shape: Arc<Shape>,
    pub nrm: Col<V3>,
    pub uv: Uvs,
    pub attrs: Arc<Attrs>,
    pub trail: Option<Arc<Trail>>,
    pub edges: Option<Arc<Edges>>,
    pub hints: Option<Arc<Hints>>,
    /// None when every stored face stands alone.
    pub groups: Option<Arc<Groups>>,
    pub memo: OnceLock<Box<MeshMemo>>,
}

pub struct Shape {
    pub rev: Rev,
    pub pos: Col<V3>,
    pub topo: Arc<Topo>,
    pub memo: OnceLock<Box<ShapeMemo>>,
}

/// Answers kept on a mesh, for what reads normals, UVs or attributes too. Each unit adds its own, as `OnceLock` fields.
#[derive(Default)]
pub struct MeshMemo {
    /// Unit 2A-3: the mesh as the hull tools take it apart (build/hull/welded_view.rs).
    pub welded: OnceLock<WeldedView>,
    /// The palette slots its faces tile, in the order met (companion/surface.rs, Unit 1C-1).
    pub tiled_slots: OnceLock<Box<[u8]>>,
    /// 3A-1: what the game counts for its faces, packed (checks/memory.rs).
    pub memory: OnceLock<f64>,
    /// 5A-1: each face's area, normal and centroid (texture/charts.rs `face_geom`), each when first asked.
    pub face_geoms: OnceLock<Box<[OnceLock<crate::texture::charts::FaceGeom>]>>,
    /// 5A-7: how a live unwrap lays each island of it, by the island's first face and what the choice was judged on
    /// (texture/unwrap.rs).
    pub live_takes: Keyed<(u32, String), crate::texture::unwrap::LiveTake, 256>,
    /// Its joined faces as the companion's text has them (companion/faces.rs).
    pub joined_faces: OnceLock<Option<Arc<crate::companion::faces::MeshFaces>>>,
    /// `Groups::sizes` of its groups, for every builder that takes faces from it (groups.rs).
    pub(super) group_sizes: OnceLock<Vec<u32>>,
}

/// Answers kept on a shape, for what reads positions and faces alone.
#[derive(Default)]
pub struct ShapeMemo {
    /// Unit 2A: the extents; the silhouettes by margin; the triangles as a void, a ray straight down and a line of sight
    /// test them; the planes of a convex shell.
    pub extents: OnceLock<Option<Bounds>>,
    pub silhouettes: Keyed<u64, Option<Arc<Silhouette>>, 2>,
    pub face_list: OnceLock<FaceListData>,
    pub vertical: OnceLock<VerticalData>,
    pub sight: OnceLock<SightData>,
    pub convex: OnceLock<Option<Box<[[f64; 4]]>>>,
    /// Unit 2A-2: a barrier's faces as a fall tests them.
    pub barrier_faces: OnceLock<Box<[BarrierFace]>>,
    /// Unit 2A-2: its triangles, vertices and centroid, and its winding-number tree (geometry/walls.rs).
    pub shell: OnceLock<Option<Arc<crate::geometry::walls::ShellData>>>,
    pub skin: OnceLock<Option<crate::geometry::walls::Skin>>,
    /// 3A-1: the box round every corner, and the triangles the game draws (checks/report.rs).
    pub bounds: OnceLock<Option<crate::vec3::Bounds>>,
    pub drawn: OnceLock<u32>,
    /// 5A-1: each face's outline (texture/charts.rs `outline_of`), each when first asked.
    pub outlines: OnceLock<Box<[OnceLock<Box<[crate::texture::charts::Edge]>>]>>,
    /// 3A-3: the faces by their boxes (checks/diagnostics_door_motion.rs).
    pub face_tree: OnceLock<crate::model::index::BoxTree>,
}

/// A face's kind (1 a triangle, 2 a quad of two, 3 a polygon) and its triangles: `start` has one entry more than faces.
#[derive(PartialEq, Debug)]
pub struct Topo {
    pub kind: Box<[u8]>,
    pub start: Box<[u32]>,
}

/// Texture coordinates. F64 holds what a caller gave that isn't an exact f32 (the file has f32s).
#[derive(Clone)]
pub enum Uvs {
    F32(Col<[f32; 2]>),
    F64(Col<[f64; 2]>),
}

/// Attribute blocks as the file has them (a has-what byte and its fields): `bytes` end to end, `at` where each starts
/// and one more, `of` each face's block.
#[derive(PartialEq, Debug)]
pub struct Attrs {
    pub bytes: Box<[u8]>,
    pub at: Box<[u32]>,
    pub of: Box<[u32]>,
}

/// Corner trailers as the file has them, end to end: `at` is where each starts and one more.
#[derive(PartialEq, Debug)]
pub struct Trail {
    pub bytes: Box<[u8]>,
    pub at: Box<[u32]>,
}

/// Polygon edges: 48 raw bytes each. `start` has one entry more than faces.
#[derive(PartialEq, Debug)]
pub struct Edges {
    pub start: Box<[u32]>,
    pub seg: Box<[[u8; 48]]>,
}

/// Mapping hints: each distinct one once, and for each face its place in `table` and one more, 0 for none.
#[derive(Debug)]
pub struct Hints {
    pub table: Box<[Hint]>,
    pub of: Box<[u32]>,
}

/// How a shape builder meant a face to be textured (format/geometry.ts MappingHint). Never saved: a loaded design has
/// none.
#[derive(Clone, Copy, Debug)]
pub enum Hint {
    Planar,
    Around { kind: Around, axis: V3, center: V3 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Around {
    Cylinder,
    Cone,
    Sphere,
}

impl Hint {
    /// What makes two hints the same: the kind and every number's bits.
    fn key(&self) -> [u64; 7] {
        match self {
            Hint::Planar => [0; 7],
            Hint::Around { kind, axis, center } => {
                let [a, b, c] = axis.map(f64::to_bits);
                let [d, e, f] = center.map(f64::to_bits);
                [1 + *kind as u64, a, b, c, d, e, f]
            }
        }
    }
}

impl PartialEq for Hint {
    fn eq(&self, o: &Hint) -> bool {
        self.key() == o.key()
    }
}

impl PartialEq for Hints {
    fn eq(&self, o: &Hints) -> bool {
        self.of == o.of && self.table == o.table
    }
}

/// Whether both numbers are exact f32s, by their bits (a NaN whose low bits an f32 can't hold is not).
fn exact_f32(uv: [f64; 2]) -> bool {
    uv.iter().all(|x| f64::from(*x as f32).to_bits() == x.to_bits())
}

impl Uvs {
    pub fn len(&self) -> usize {
        match self {
            Uvs::F32(c) => c.len(),
            Uvs::F64(c) => c.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// A corner's UV in f64. A loop over many corners matches the variant before it instead.
    pub fn at(&self, corner: u32) -> [f64; 2] {
        match self {
            Uvs::F32(c) => c.view().at(corner).map(f64::from),
            Uvs::F64(c) => *c.view().at(corner),
        }
    }

    /// The same allocation.
    pub fn same(&self, o: &Uvs) -> bool {
        match (self, o) {
            (Uvs::F32(a), Uvs::F32(b)) => a.same(b),
            (Uvs::F64(a), Uvs::F64(b)) => a.same(b),
            _ => false,
        }
    }

    /// The same content, bit for bit.
    pub fn same_bits(&self, o: &Uvs) -> bool {
        match (self, o) {
            (Uvs::F32(a), Uvs::F32(b)) => a.same_bits(b),
            (Uvs::F64(a), Uvs::F64(b)) => a.same_bits(b),
            _ => false,
        }
    }
}

impl Trail {
    pub fn of(&self, corner: u32) -> &[u8] {
        &self.bytes[self.at[corner as usize] as usize..self.at[corner as usize + 1] as usize]
    }
}

impl Attrs {
    /// How many blocks there are.
    pub fn blocks(&self) -> usize {
        self.at.len() - 1
    }

    /// The number of a face's block.
    #[inline(always)]
    pub fn block_of(&self, face: u32) -> usize {
        if self.of.is_empty() { 0 } else { self.of[face as usize] as usize }
    }

    pub fn block(&self, n: usize) -> &[u8] {
        &self.bytes[self.at[n] as usize..self.at[n + 1] as usize]
    }

    pub fn of(&self, face: u32) -> &[u8] {
        self.block(self.block_of(face))
    }
}

impl Hints {
    /// A face's hint.
    pub fn of(&self, face: u32) -> Option<Hint> {
        match self.of[face as usize] {
            0 => None,
            k => Some(self.table[k as usize - 1]),
        }
    }
}

impl Mesh {
    pub fn faces(&self) -> u32 {
        self.shape.topo.kind.len() as u32
    }

    pub fn corners_len(&self) -> usize {
        self.shape.pos.len()
    }

    pub fn kind(&self, face: u32) -> u8 {
        self.shape.topo.kind[face as usize]
    }

    /// A face's triangles.
    #[inline(always)]
    pub fn tris(&self, face: u32) -> Range<u32> {
        self.shape.topo.start[face as usize]..self.shape.topo.start[face as usize + 1]
    }

    /// A face's corners.
    #[inline(always)]
    pub fn corners(&self, face: u32) -> Range<u32> {
        let t = self.tris(face);
        t.start * 3..t.end * 3
    }

    pub fn attr(&self, face: u32) -> &[u8] {
        self.attrs.of(face)
    }

    pub fn trailer(&self, corner: u32) -> &[u8] {
        self.trail.as_ref().map_or(&[0], |t| t.of(corner))
    }

    pub fn face_edges(&self, face: u32) -> &[[u8; 48]] {
        self.edges.as_ref().map_or(&[], |e| &e.seg[e.start[face as usize] as usize..e.start[face as usize + 1] as usize])
    }

    pub fn hint(&self, face: u32) -> Option<Hint> {
        self.hints.as_ref()?.of(face)
    }

    /// The lowest stored face of the group this one stands in: itself when it stands alone.
    #[inline(always)]
    pub fn group_of(&self, face: u32) -> u32 {
        self.groups.as_ref().map_or(face, |g| g.of[face as usize])
    }
}
