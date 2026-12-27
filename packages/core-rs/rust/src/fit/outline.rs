// SPDX-License-Identifier: MIT
//! One-bit outlines (fit/outline.ts): a design's from the side, a drawing's shape, and how well the two agree.

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{Part, PartBody, PartId};
use crate::geometry::png::{decode_png, pixel_rgba, DecodedPng};
use crate::geometry::png_encode::encode_png;
use crate::geometry::rasterise::face_triangles;
use crate::js::jsnum::{js_max, js_min, js_round, js_sign, to_js_string};
use crate::model::index::is_omitted;
use crate::planned::Makers;
use crate::render::cameras::{view_basis, ViewBasisResult, ViewName};
use crate::vec3::{Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A one-bit picture: row-major, one byte a pixel (1 solid, 0 empty), row 0 at the top.
#[derive(Clone, Default)]
pub struct Outline {
    pub width: u32,
    pub height: u32,
    pub bits: Vec<u8>,
}

/// An outline to scale: `ft_per_px` feet a pixel.
#[derive(Clone)]
pub struct Mask {
    pub outline: Outline,
    pub ft_per_px: f64,
}

named! {
    /// The views an outline is taken from.
    pub enum MaskView {
        Front = "front",
        Left = "left",
        Right = "right",
        Top = "top",
    }
}

named! {
    /// The parts a design's outline is of.
    pub enum DesignMaskOParts {
        Hull = "hull",
        HullMesh = "hull+mesh",
    }
}

#[derive(Clone, Default)]
pub struct DesignMaskO {
    pub ft_per_px: Option<f64>,
    pub parts: Option<DesignMaskOParts>,
    /// These parts alone, whatever their type, in place of `parts`.
    pub only: Option<Vec<PartId>>,
}

#[derive(Clone, Default)]
pub struct MaskFromImageO {
    pub threshold: Option<f64>,
    pub flip_x: Option<bool>,
    /// A pixel on the background, whose color is the background's; the picture's corners when left out.
    pub background: Option<Vec2>,
}

named! {
    /// Which side of a mask an extent is of: its width or its height.
    pub enum ScaleMaskAxis {
        X = "x",
        Y = "y",
    }
}

#[derive(Clone, Debug)]
pub struct SilhouetteScoreResult {
    pub iou: f64,
    pub a_only: f64,
    pub b_only: f64,
}

#[derive(Clone, Debug)]
pub struct MismatchGridResult {
    pub a_only: Vec<Vec<f64>>,
    pub b_only: Vec<Vec<f64>>,
}

/// The most pixels a mask may have: 2^25, as many as decodePng takes (PNG_DECODE_LIMIT_PIXELS), so a design mask or a
/// scaled mask is never bigger than an image this module would read. A choice, not a game rule.
pub const MAX_MASK_PIXELS: f64 = 33_554_432.0;
/// The default resolution of a design mask: a tenth of a foot a pixel.
pub const MASK_FT_PER_PX: f64 = 0.1;
/// The default foreground threshold of maskFromImage: RGB distance from the background, in 0..255 levels.
pub const MASK_THRESHOLD: f64 = 40.0;
/// maskFromImage keeps a separate piece of a drawing when it has at least 1 / KEEP_PIECE_DIVISOR (5 %) of the largest
/// piece's pixels. A choice: a nacelle or a fin seen apart from the hull is well over that (a 30 ft hull with 20 ft
/// nacelles from above, about 20 %), and a view's label or arrow is usually well under it.
pub const KEEP_PIECE_DIVISOR: usize = 20;

fn check_ft_per_px(f: f64, what: &str) -> Result<f64, SohError> {
    if f.is_finite() && f > 0.0 {
        return Ok(f);
    }
    Err(SohError::new(format!("{what}: ftPerPx is a number of feet above 0, not {}", to_js_string(f))))
}

/// An empty outline of a size, refused past MAX_MASK_PIXELS.
fn sized(width: f64, height: f64, what: &str) -> Result<Outline, SohError> {
    check_size(width, height, what)?;
    Ok(Outline { width: width as u32, height: height as u32, bits: vec![0; (width * height) as usize] })
}

fn check_size(width: f64, height: f64, what: &str) -> Result<(), SohError> {
    if width * height > MAX_MASK_PIXELS {
        return Err(SohError::new(format!("{what}: a {}\u{d7}{} mask is more than {} pixels; use a coarser ftPerPx", to_js_string(width), to_js_string(height), to_js_string(MAX_MASK_PIXELS))));
    }
    Ok(())
}

/// Visits the pixels 4-connected to `s` in a picture `w` wide of `n` pixels: `take` says whether a pixel belongs and hasn't
/// been taken, and marks it. Gives how many were taken; `s` itself is taken by the caller.
fn flood(stack: &mut Vec<usize>, w: usize, n: usize, mut take: impl FnMut(usize) -> bool) -> usize {
    let mut count = 0;
    while let Some(p) = stack.pop() {
        count += 1;
        let x = p % w;
        let around = [(x > 0).then(|| p - 1), (x + 1 < w).then(|| p + 1), p.checked_sub(w), Some(p + w).filter(|q| *q < n)];
        for q in around.into_iter().flatten() {
            if take(q) {
                stack.push(q);
            }
        }
    }
    count
}

/// The pixels along a picture's border.
fn border(w: usize, h: usize) -> impl Iterator<Item = usize> {
    (0..w).flat_map(move |i| [i, (h - 1) * w + i]).chain((0..h).flat_map(move |j| [j * w, j * w + w - 1]))
}

// ------------------------------------------------------------------ a design's outline

/// A projected triangle in pixel units: x0 y0 x1 y1 x2 y2.
type Flat = [f64; 6];

/// The outline of a design's Hull parts (and its Mesh parts too, with `parts: 'hull+mesh'`) seen from `view`: every
/// triangle projected orthographically onto the view's right (x) and up (y) axes (viewBasis), filled, in a mask that
/// starts at the projected triangles' bounds and is their size in pixels, rounded (pixelsAcross). A pixel is solid when
/// its center is inside a triangle or on its edge (within 1e-9 of the triangle's doubled area, so a center on an edge two
/// triangles share is in both; a center that close outside the triangle's bounding box is left out); where that leaves a
/// column or row the outline spans with no solid pixel (at a point, or where the outline is thinner than a pixel), a
/// pixel or two are added along the triangles' medians (fillThinColumnsAndRows), so the solid pixels reach all four sides
/// of the mask. Then pixels that touch only at a corner are joined (bridgeDiagonals), pieces a triangle joins but the
/// centers left apart are joined along its medians (joinPieces), and holes are filled (fillHoles). A drawing of the mask
/// then reads back through maskFromImage as the same pixels, and so the design's own outline, drawn and scaled to the
/// design's size in that view, scores exactly 1, whenever every 4-connected piece of the mask has at least a
/// KEEP_PIECE_DIVISOR-th (5 %) of the largest one's pixels: a view in one piece always does. A piece under that (a small
/// part apart from the rest in this view) is dropped from the drawing and kept in the design, so the score falls by its
/// share; and if it reaches an edge of the mask, the drawing is also cropped and stretched without it. All of this adds a
/// pixel or a few at points, sub-pixel parts and gaps of a pixel or so (joinPieces), each with its center within a pixel
/// of a triangle; the one exception is a hole, which is filled whatever its size, as a drawing's is. It adds nothing to
/// an outline whose pixel centers already reach its sides as one piece with no hole. Faces are split as the game splits
/// them (faceTriangles: a quad gives its one good triangle when the other is collapsed, four round its center when it
/// isn't flat, and a flat one with a vertex dragged into its other triangle is split across the other diagonal,
/// OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:2952-2996). Omitted parts (isOmitted) are left out, as the game's
/// Finalize deletes them. A triangle seen edge-on covers no area and draws nothing, so a part that is flat along the view
/// axis doesn't show: a choice. Empty (0×0) when nothing is drawn. Throws SohError for a bad view, parts or ftPerPx, or a
/// mask over MAX_MASK_PIXELS.
pub fn design_mask(d: &Arc<Design>, view: MaskView, o: &DesignMaskO) -> Result<Mask, SohError> {
    let mut m = design_mask_open(d, view, o)?;
    if !m.outline.bits.is_empty() {
        fill_holes(&mut m.outline);
    }
    Ok(m)
}

/// design_mask with the holes seen from this view left open, for an outline that keeps the large ones.
pub fn design_mask_open(d: &Arc<Design>, view: MaskView, o: &DesignMaskO) -> Result<Mask, SohError> {
    Ok(projected(d, view, o)?.0)
}

/// design_mask with where its top left corner is in the view, in feet right and up from the ship's origin ([0, 0] for an empty one).
pub fn design_mask_placed(d: &Arc<Design>, view: MaskView, o: &DesignMaskO) -> Result<(Mask, Vec2), SohError> {
    let (mut m, at) = projected(d, view, o)?;
    if !m.outline.bits.is_empty() {
        fill_holes(&mut m.outline);
    }
    Ok((m, at))
}

fn projected(d: &Arc<Design>, view: MaskView, o: &DesignMaskO) -> Result<(Mask, Vec2), SohError> {
    let ft_per_px = check_ft_per_px(o.ft_per_px.unwrap_or(MASK_FT_PER_PX), "designMask")?;
    let mesh_too = o.parts == Some(DesignMaskOParts::HullMesh);
    let view = match view {
        MaskView::Front => ViewName::Front,
        MaskView::Left => ViewName::Left,
        MaskView::Right => ViewName::Right,
        MaskView::Top => ViewName::Top,
    };
    let ViewBasisResult { right: r, up: u, .. } = view_basis(view);
    let on = |p: &Vec3, a: &Vec3| p[0] * a[0] + p[1] * a[1] + p[2] * a[2];
    // The projected triangles with area, and their bounds.
    let mut flat: Vec<Flat> = vec![];
    let mut tris: Vec<[Vec3; 3]> = vec![];
    let (mut x0, mut x1, mut y0, mut y1) = (f64::INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::NEG_INFINITY);
    let wanted = |p: &Part| o.only.as_ref().map_or_else(|| p.ty == HULL || (mesh_too && p.ty == MESH), |ids| ids.contains(&p.id));
    for p in d.parts.iter().filter(|p| wanted(p) && !is_omitted(p)) {
        let PartBody::List { mesh, .. } = &p.body else { continue };
        for f in 0..mesh.faces() {
            tris.clear();
            face_triangles((mesh, f), &mut tris);
            for [a, b, c] in &tris {
                let t = [on(a, &r), on(a, &u), on(b, &r), on(b, &u), on(c, &r), on(c, &u)];
                let area = (t[2] - t[0]) * (t[5] - t[1]) - (t[3] - t[1]) * (t[4] - t[0]);
                if !area.is_finite() || area == 0.0 {
                    continue;
                }
                flat.push(t);
                for k in [0, 2, 4] {
                    (x0, x1) = (js_min(x0, t[k]), js_max(x1, t[k]));
                    (y0, y1) = (js_min(y0, t[k + 1]), js_max(y1, t[k + 1]));
                }
            }
        }
    }
    if flat.is_empty() {
        return Ok((Mask { outline: Outline::default(), ft_per_px }, [0.0, 0.0]));
    }
    let mut m = sized(pixels_across(x1 - x0, ft_per_px), pixels_across(y1 - y0, ft_per_px), "designMask")?;
    // Into pixel units: column i has its center at u = i + 0.5, row j at v = j + 0.5, v growing downwards.
    for t in &mut flat {
        for k in [0, 2, 4] {
            t[k] = (t[k] - x0) / ft_per_px;
            t[k + 1] = (y1 - t[k + 1]) / ft_per_px;
        }
        fill_triangle(&mut m, t);
    }
    fill_thin_columns_and_rows(&mut m, &flat);
    bridge_diagonals(&mut m);
    if join_pieces(&mut m, &flat) {
        bridge_diagonals(&mut m);
    }
    Ok((Mask { outline: m, ft_per_px }, [x0, y1]))
}

/// Every empty pixel the outside can't reach, 4-connected from the mask's border, set: the holes filled, as maskFromImage
/// fills them in a drawing, so the two are read alike. Most are a pixel or two where a narrow notch closes up; a design
/// with a real hole through it seen from this view (a ring) is filled in, as its drawing would be.
fn fill_holes(m: &mut Outline) {
    let (w, h, n) = (m.width as usize, m.height as usize, m.bits.len());
    let mut out = vec![false; n];
    let mut take = |p: usize| m.bits[p] == 0 && !std::mem::replace(&mut out[p], true);
    let mut stack: Vec<usize> = border(w, h).filter(|p| take(*p)).collect();
    flood(&mut stack, w, n, take);
    m.bits.iter_mut().zip(&out).filter(|(_, out)| !**out).for_each(|(b, _)| *b = 1);
}

/// The point nearest (u, v) inside a width × height mask, in pixel units.
fn in_mask(u: f64, v: f64, m: &Outline) -> [f64; 2] {
    [js_min(js_max(u, 0.0), f64::from(m.width) - 1e-6), js_min(js_max(v, 0.0), f64::from(m.height) - 1e-6)]
}

/// A triangle's middle and corners, each the nearest point inside the mask.
fn medians(t: &Flat, m: &Outline) -> ([f64; 2], [[f64; 2]; 3]) {
    (in_mask((t[0] + t[2] + t[4]) / 3.0, (t[1] + t[3] + t[5]) / 3.0, m), [0, 2, 4].map(|c| in_mask(t[c], t[c + 1], m)))
}

/// Where a triangle is thinner than a pixel, filling pixel centers can leave it in pieces (a slanted strut, or the thin
/// end of a point, crossing between centers). For each triangle whose medians (each corner to its centroid) pass through
/// or beside two or more separate pieces of the mask, the pixels the medians pass through are set, so the pieces join,
/// 4-connected. A median lies inside its triangle, so every pixel set has its center within a pixel of the triangle. But
/// "beside" reaches a pixel past the triangle, so parts that really are apart in the view are joined too when the gap
/// between them is about a pixel or less (always at 0.8 px or less; at most offsets on the pixel grid up to 1.5 px), and
/// fillHoles then fills the seam between them. Parts 1.6 px or more apart stay apart. Whether anything was set.
fn join_pieces(m: &mut Outline, flat: &[Flat]) -> bool {
    // The pieces, 4-connected, numbered from 1.
    let (w, n) = (m.width as usize, m.bits.len());
    let mut label = vec![0u32; n];
    let mut stack = vec![];
    let mut pieces = 0;
    for s in 0..n {
        if m.bits[s] != 0 && label[s] == 0 {
            pieces += 1;
            label[s] = pieces;
            stack.push(s);
            flood(&mut stack, w, n, |p| {
                let mine = m.bits[p] != 0 && label[p] == 0;
                if mine {
                    label[p] = pieces;
                }
                mine
            });
        }
    }
    if pieces < 2 {
        return false;
    }
    let mut changed = false;
    let mut path: Vec<usize> = vec![];
    for t in flat {
        let (middle, corners) = medians(t, m);
        path.clear();
        for c in &corners {
            grid_walk(c, &middle, m, &mut path);
        }
        // Whether the medians pass through or beside (4-connected) two different pieces.
        let mut first = 0;
        let two = path.iter().any(|&p| {
            let i = p % w;
            let near = [Some(p), (i > 0).then(|| p - 1), (i + 1 < w).then(|| p + 1), p.checked_sub(w), Some(p + w).filter(|q| *q < n)];
            near.into_iter().flatten().map(|q| label[q]).filter(|l| *l != 0).any(|l| {
                if first == 0 {
                    first = l;
                }
                l != first
            })
        });
        if two {
            for p in &path {
                changed |= m.bits[*p] == 0;
                m.bits[*p] = 1;
            }
        }
    }
    changed
}

/// Where two solid pixels touch only at a corner (a 2×2 block solid on one diagonal and empty on the other), the block's
/// empty pixel in the top row is set, so that what touches by a corner joins 4-connected, as maskFromImage reads a
/// drawing. It happens only where the outline is under a pixel thick: a slanted point, or a thin strut. Which of the two
/// pixels is a choice. Each pixel set is checked again against the blocks round it, so the result has no such corner
/// anywhere.
fn bridge_diagonals(m: &mut Outline) {
    let (w, h) = (m.width as usize, m.height as usize);
    if w < 2 || h < 2 {
        return;
    }
    // The pixel to set in the block whose top-left pixel is (i, j); None when it needs none.
    let fix = |bits: &[u8], i: usize, j: usize| {
        let p = j * w + i;
        match [p, p + 1, p + w, p + w + 1].map(|q| bits[q] != 0) {
            [true, false, false, true] => Some(p + 1),
            [false, true, true, false] => Some(p),
            _ => None,
        }
    };
    let mut again = vec![];
    for j in 0..h - 1 {
        for i in 0..w - 1 {
            again.extend(fix(&m.bits, i, j));
            // Setting a pixel can leave a corner-only touch in a block round it, already passed: those are checked again.
            while let Some(set) = again.pop() {
                m.bits[set] = 1;
                let (si, sj) = (set % w, set / w);
                for bj in [sj.wrapping_sub(1), sj] {
                    for bi in [si.wrapping_sub(1), si] {
                        if bi < w - 1 && bj < h - 1 {
                            again.extend(fix(&m.bits, bi, bj));
                        }
                    }
                }
            }
        }
    }
}

/// The sides of the mask that covers an outline `ft` across: `ft` / `ftPerPx` rounded, at least 1. Rounded and not
/// rounded up, because that is how many pixel centers lie inside an outline that starts on a pixel's edge (column i has
/// its center at i + 0.5), and so how many columns the outline has solid; and because scaleMask makes a stated length
/// that many pixels too. A mask n pixels across then spans n × ftPerPx on both sides of a comparison.
fn pixels_across(ft: f64, ft_per_px: f64) -> f64 {
    js_max(1.0, js_round(ft / ft_per_px))
}

/// The columns and rows that filling pixel centers leaves empty though the outline spans them: where it comes to a point
/// (a pointed nose or tail), or narrows to under a pixel, no center falls inside, so without this a pointed design's mask
/// stops a pixel or more short of its length while a drawing of it, cropped to its solid pixels and scaled to that
/// length, doesn't. For each triangle that spans such a column's center (or such a row's), the pixels its three medians
/// (each corner to the triangle's centroid) pass through are set: those in the empty columns and rows, and from each of
/// those runs along the median as far as the first pixel already solid, so the pixels set join the rest of the outline
/// 4-connected, as maskFromImage reads a drawing's outline. Every column and row the outline spans then has a solid
/// pixel, the solid pixels reach all four sides of the mask, and only a pixel or two is added next to a point. A mask one
/// pixel across counts every triangle as spanning it. `uv` is the triangles in pixel units, six numbers each.
fn fill_thin_columns_and_rows(m: &mut Outline, flat: &[Flat]) {
    let (w, h) = (m.width as usize, m.height as usize);
    let (mut col_empty, mut row_empty) = (vec![true; w], vec![true; h]);
    for (p, _) in m.bits.iter().enumerate().filter(|(_, b)| **b != 0) {
        (col_empty[p % w], row_empty[p / w]) = (false, false);
    }
    // How many empty columns (rows) come before each one, so a triangle's span is checked in one step.
    let before = |empty: &[bool]| {
        let mut c = vec![0u32];
        for e in empty {
            c.push(c[c.len() - 1] + u32::from(*e));
        }
        c
    };
    let (cols, rows) = (before(&col_empty), before(&row_empty));
    if cols[w] == 0 && rows[h] == 0 {
        return;
    }
    // The columns (rows) whose centers lie in a triangle's span, clipped to the mask: all of them when it's one pixel across.
    let span = |a: f64, b: f64, c: f64, n: usize| {
        let (lo, hi) = (js_min(js_min(a, b), c), js_max(js_max(a, b), c));
        if n == 1 { (0.0, 0.0) } else { (js_max(0.0, (lo - 0.5).ceil()), js_min(n as f64 - 1.0, (hi - 0.5).floor())) }
    };
    let some = |(lo, hi): (f64, f64), before: &[u32]| lo <= hi && before[hi as usize + 1] > before[lo as usize];
    let within = |p: usize, (lo, hi): (f64, f64)| p as f64 >= lo && p as f64 <= hi;
    let mut path: Vec<usize> = vec![];
    for t in flat {
        let (i, j) = (span(t[0], t[2], t[4], w), span(t[1], t[3], t[5], h));
        if !some(i, &cols) && !some(j, &rows) {
            continue;
        }
        // A pixel this triangle has to supply: in an empty column or row whose center the triangle spans.
        let needed = |p: usize| (col_empty[p % w] && within(p % w, i)) || (row_empty[p / w] && within(p / w, j));
        // The mask's sides are the outline's size rounded, so a point can lie up to half a pixel past the last column or row:
        // it is walked from the nearest point inside the mask.
        let (middle, corners) = medians(t, m);
        for c in &corners {
            path.clear();
            grid_walk(c, &middle, m, &mut path);
            // Each needed pixel, and the pixels from it along the median both ways up to the first one already solid. Only
            // pixels solid before this median count as stops, so a run never stops on one it set itself.
            let solid: Vec<bool> = path.iter().map(|p| m.bits[*p] == 1).collect();
            let mut set = vec![false; path.len()];
            for n in (0..path.len()).filter(|n| needed(path[*n])) {
                set[n] = true;
                for k in (0..n).rev() {
                    if solid[k] || set[k] {
                        break;
                    }
                    set[k] = true;
                }
                for k in n + 1..path.len() {
                    if solid[k] || set[k] {
                        break;
                    }
                    set[k] = true;
                }
            }
            path.iter().zip(&set).filter(|(_, set)| **set).for_each(|(p, _)| m.bits[*p] = 1);
        }
    }
}

/// The pixels the segment from (ax, ay) to (bx, by) passes through, in order, 4-connected (where it crosses a corner, the
/// pixel stepped through first is included), clipped to the mask, into `out` as indices.
fn grid_walk(a: &[f64; 2], b: &[f64; 2], m: &Outline, out: &mut Vec<usize>) {
    let (w, h) = (f64::from(m.width), f64::from(m.height));
    let (mut i, mut j) = (a[0].floor(), a[1].floor());
    let (i_end, j_end) = (b[0].floor(), b[1].floor());
    let (si, sj) = (js_sign(i_end - i), js_sign(j_end - j));
    // The distance along the segment, from 0 to 1, to the next column (row) edge crossed.
    let to = |n: f64, s: f64, k: usize| if s == 0.0 { f64::INFINITY } else { ((if s > 0.0 { n + 1.0 } else { n }) - a[k]) / (b[k] - a[k]) };
    let mut visit = |i: f64, j: f64| {
        if i >= 0.0 && j >= 0.0 && i < w && j < h {
            out.push(j as usize * m.width as usize + i as usize);
        }
    };
    visit(i, j);
    let mut steps = (i_end - i).abs() + (j_end - j).abs();
    while steps > 0.0 {
        if j == j_end || (i != i_end && to(i, si, 0) <= to(j, sj, 1)) {
            i += si;
        } else {
            j += sj;
        }
        visit(i, j);
        steps -= 1.0;
    }
}

/// Sets every pixel whose center is inside triangle (a, b, c) or on its edge, in pixel units: an edge-function fill over
/// the triangle's bounding box, clipped to the image. A center is in when all three edge functions are at least -1e-9 of
/// the doubled area, so that a center exactly on an edge two triangles share isn't lost to rounding in both. Each row's
/// run of such centers is solved from the edge functions and filled in one go, so a triangle costs its rows and not its
/// area: many large overlapping triangles stay quick. The run is the per-pixel answer: a test over a seeded set of random
/// triangles finds no pixel that differs. A center within about a nanopixel outside the bounding box is left out, though
/// it is inside the tolerance of an edge. Exported for that test; not part of the package's API (fit/index.ts).
pub fn fill_triangle(m: &mut Outline, t: &Flat) {
    let [ax, ay, mut bx, mut by, mut cx, mut cy] = *t;
    let mut area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
    if area < 0.0 {
        (bx, cx) = (cx, bx);
        (by, cy) = (cy, by);
        area = -area;
    }
    let first = |a: f64, b: f64, c: f64| js_max(0.0, (js_min(js_min(a, b), c) - 0.5).ceil());
    let last = |a: f64, b: f64, c: f64, n: u32| js_min(f64::from(n) - 1.0, (js_max(js_max(a, b), c) - 0.5).floor());
    let (i0, i1) = (first(ax, bx, cx), last(ax, bx, cx, m.width));
    let (j0, j1) = (first(ay, by, cy), last(ay, by, cy, m.height));
    if i0 > i1 || j0 > j1 {
        return;
    }
    let eps = -1e-9 * area;
    // Edge p to q at center (x, y): (qx - px)(y - py) - (qy - py)(x - px), at least eps inside (area > 0).
    let edges = [[bx, by, cx, cy], [cx, cy, ax, ay], [ax, ay, bx, by]];
    for j in j0 as usize..=j1 as usize {
        let y = j as f64 + 0.5;
        let (mut lo, mut hi) = (i0, i1);
        for [px, py, qx, qy] in edges {
            if lo > hi {
                break;
            }
            // In when (qy - py)(x - px) <= c - eps, c = (qx - px)(y - py).
            let (c, dy) = ((qx - px) * (y - py), qy - py);
            if dy == 0.0 {
                if c < eps {
                    hi = lo - 1.0;
                }
                continue;
            }
            let edge = px + (c - eps) / dy - 0.5;
            if dy > 0.0 {
                hi = js_min(hi, edge.floor());
            } else {
                lo = js_max(lo, edge.ceil());
            }
        }
        if lo <= hi {
            let row = j * m.width as usize;
            m.bits[row + lo as usize..=row + hi as usize].fill(1);
        }
    }
}

// ------------------------------------------------------------------ a drawing's outline

/// The outline of the shape in a drawing. The background is the median of the four corner pixels, channel by channel (the
/// mean of the middle two of four); a pixel is foreground when its RGB distance from it is over `threshold` (default 40,
/// in 0..255 levels). A partly transparent pixel is first laid over white: a choice, so that a drawing cut out on a
/// transparent ground reads as on paper. Holes are filled (the background flood-filled from the border, 4-connected;
/// whatever it doesn't reach is solid). Then every 4-connected piece of at least a twentieth (5 %) of the largest one's
/// pixels is kept and the rest dropped, and the mask is cropped to the bounds of the pieces kept. So a ship drawn in
/// separate pieces (nacelles apart from the hull, seen from above) is read whole, and a small label, arrow or stray mark
/// apart from it is left out; a label of 5 % of the ship or more is kept, and widens the bounds. pieceSizes of the result
/// lists the pieces kept. `flipX` mirrors it left to right. Empty (0×0) when there is no foreground. decodePng's limits
/// apply; throws SohError for a bad image or threshold.
pub fn mask_from_image(png: &[u8], o: &MaskFromImageO) -> Result<Outline, SohError> {
    Ok(mask_from_image_placed(png, o)?.outline)
}

/// A drawing's outline with where it was cropped from: the picture's pixel at its top left (as the picture is, not mirrored), and the picture's size.
pub struct PlacedOutline {
    pub outline: Outline,
    pub at: Vec2,
    pub picture: Vec2,
}

pub fn mask_from_image_placed(png: &[u8], o: &MaskFromImageO) -> Result<PlacedOutline, SohError> {
    let threshold = o.threshold.unwrap_or(MASK_THRESHOLD);
    if !threshold.is_finite() || threshold < 0.0 {
        return Err(SohError::new(format!("maskFromImage: the threshold is a number from 0, not {}", to_js_string(threshold))));
    }
    Ok(outline_at(&Drawing::read(png, o.background)?, threshold, o.flip_x == Some(true)))
}

/// A drawing decoded, with the color of its background: its outline can be read at more than one threshold.
pub struct Drawing {
    img: DecodedPng,
    background: Vec3,
    /// The background's pixel, when one was chosen.
    chosen: Option<(usize, usize)>,
}

impl Drawing {
    pub fn read(png: &[u8], background: Option<Vec2>) -> Result<Drawing, SohError> {
        let img = decode_png(png, None)?;
        let (w, h) = (img.width as usize, img.height as usize);
        let chosen = match background {
            None => None,
            Some([x, y]) if x >= 0.0 && y >= 0.0 && x < w as f64 && y < h as f64 => Some((x as usize, y as usize)),
            Some([x, y]) => {
                return Err(SohError::new(format!("the background pixel [{}, {}] is outside the {w} x {h} picture", to_js_string(x), to_js_string(y))));
            }
        };
        let background = match chosen {
            Some((x, y)) => rgb_at(&img, x, y),
            None => {
                let corners = [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| rgb_at(&img, x, y));
                [0, 1, 2].map(|c| {
                    let mut v = corners.map(|k| k[c]);
                    v.sort_by(f64::total_cmp);
                    (v[1] + v[2]) / 2.0
                })
            }
        };
        Ok(Drawing { img, background, chosen })
    }
}

/// A pixel's red, green and blue in 0..255 levels, laid over white.
fn rgb_at(img: &DecodedPng, x: usize, y: usize) -> Vec3 {
    let [r, g, b, a] = pixel_rgba(img, x as u32, y as u32);
    [r, g, b].map(|c| 255.0 * (c * a + (1.0 - a)))
}

/// The outline of what is more than `threshold` from the background's color, as mask_from_image tells.
pub fn outline_at(d: &Drawing, threshold: f64, flip_x: bool) -> PlacedOutline {
    let (bg, chosen) = (&d.background, d.chosen);
    let (w, h) = (d.img.width as usize, d.img.height as usize);
    let n = w * h;
    let t2 = threshold * threshold;
    // 1 = foreground, then 2 = background reached from the border.
    let mut lab = vec![0u8; n];
    for (p, l) in lab.iter_mut().enumerate() {
        let here = rgb_at(&d.img, p % w, p / w);
        let [dr, dg, db] = [0, 1, 2].map(|c| here[c] - bg[c]);
        *l = u8::from(dr * dr + dg * dg + db * db > t2);
    }
    // Takes the pixels `from` accepts, marking each.
    fn mark(lab: &mut [u8], p: usize, from: fn(u8) -> bool, to: u8) -> bool {
        let mine = from(lab[p]);
        if mine {
            lab[p] = to;
        }
        mine
    }
    // A chosen background pixel is background too where the border doesn't reach it: inside a drawn frame.
    let mut stack: Vec<usize> = border(w, h).chain(chosen.map(|(x, y)| y * w + x)).filter(|p| mark(&mut lab, *p, |v| v == 0, 2)).collect();
    flood(&mut stack, w, n, |p| mark(&mut lab, p, |v| v == 0, 2));
    // Holes filled: solid is everything the background didn't reach (0 or 1). Now the pieces, 4-connected: each is flooded
    // once and marked 3, for the size of the largest.
    let mut piece = |lab: &mut [u8], s: usize, from: fn(u8) -> bool, to: u8| {
        lab[s] = to;
        stack.push(s);
        flood(&mut stack, w, n, |p| mark(lab, p, from, to))
    };
    let mut largest = 0;
    for s in 0..n {
        if lab[s] < 2 {
            largest = largest.max(piece(&mut lab, s, |v| v < 2, 3));
        }
    }
    let nothing = || PlacedOutline { outline: Outline::default(), at: [0.0, 0.0], picture: [w as f64, h as f64] };
    if largest == 0 {
        return nothing();
    }
    // Then each piece is flooded again (marked 5) for its size, and a third time (marked 4) when it is kept: at least a
    // KEEP_PIECE_DIVISOR-th of the largest, compared in whole numbers. Each pixel is visited three times at most, and nothing
    // is stored per piece, however many there are.
    for s in 0..n {
        if lab[s] == 3 && piece(&mut lab, s, |v| v == 3, 5) * KEEP_PIECE_DIVISOR >= largest {
            piece(&mut lab, s, |v| v == 5, 4);
        }
    }
    let Some([x0, x1, y0, y1]) = bounds(&lab, w, |v| v == 4) else { return nothing() };
    let (width, height) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut bits = Vec::with_capacity(width * height);
    for y in y0..=y1 {
        let row = lab[y * w + x0..=y * w + x1].iter().map(|v| u8::from(*v == 4));
        if flip_x { bits.extend(row.rev()) } else { bits.extend(row) }
    }
    PlacedOutline { outline: Outline { width: width as u32, height: height as u32, bits }, at: [x0 as f64, y0 as f64], picture: [w as f64, h as f64] }
}

/// The bounds of the pixels `is` accepts, inclusive: x0, x1, y0, y1; None when there are none.
fn bounds(px: &[u8], w: usize, is: impl Fn(u8) -> bool) -> Option<[usize; 4]> {
    let mut b: Option<[usize; 4]> = None;
    for (p, _) in px.iter().enumerate().filter(|(_, v)| is(**v)) {
        let (x, y) = (p % w, p / w);
        b = Some(b.map_or([x, x, y, y], |[x0, x1, y0, y1]| [x0.min(x), x1.max(x), y0.min(y), y1.max(y)]));
    }
    b
}

/// The pixel counts of a mask's 4-connected pieces of solid pixels, largest first (as maskFromImage and a drawing's
/// reading count them). Empty for a mask with no solid pixel. Throws SohError for a malformed mask.
pub fn piece_sizes(m: &Outline) -> Result<Vec<f64>, SohError> {
    check_bits(m, "pieceSizes")?;
    let (w, n) = (m.width as usize, m.bits.len());
    let mut seen = vec![false; n];
    let mut stack = vec![];
    let mut sizes: Vec<usize> = vec![];
    for s in 0..n {
        if m.bits[s] != 0 && !seen[s] {
            seen[s] = true;
            stack.push(s);
            sizes.push(flood(&mut stack, w, n, |p| m.bits[p] != 0 && !std::mem::replace(&mut seen[p], true)));
        }
    }
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    Ok(sizes.into_iter().map(|s| s as f64).collect())
}

// ------------------------------------------------------------------ scale

/// `m` scaled, nearest-neighbor, so that its width (axis 'x') or height (axis 'y') measures `extentFt` at `ftPerPx`: that
/// side becomes extentFt / ftPerPx pixels (rounded), and the other is scaled by the same factor (rounded, at least 1).
/// Throws SohError for an empty mask, a bad size or axis, or a result over MAX_MASK_PIXELS.
pub fn scale_mask(m: &Outline, extent_ft: f64, axis: ScaleMaskAxis, ft_per_px: f64) -> Result<Mask, SohError> {
    let what = "scaleMask";
    let no = |s: String| Err(SohError::new(format!("{what}: {s}")));
    check_ft_per_px(ft_per_px, what)?;
    if !extent_ft.is_finite() || extent_ft <= 0.0 {
        return no(format!("the extent is a number of feet above 0, not {}", to_js_string(extent_ft)));
    }
    check_bits(m, what)?;
    if m.width == 0 || m.height == 0 {
        return no("the mask is empty, so it has no size to scale".to_owned());
    }
    let target = js_round(extent_ft / ft_per_px);
    if target < 1.0 {
        return no(format!("{} ft is less than a pixel at {} ft a pixel", to_js_string(extent_ft), to_js_string(ft_per_px)));
    }
    let (mw, mh) = (f64::from(m.width), f64::from(m.height));
    let x = axis == ScaleMaskAxis::X;
    let factor = target / if x { mw } else { mh };
    let width = if x { target } else { js_max(1.0, js_round(mw * factor)) };
    let height = if x { js_max(1.0, js_round(mh * factor)) } else { target };
    let mut out = sized(width, height, what)?;
    let from = |i: usize, was: f64, now: f64| js_min(was - 1.0, (((i as f64 + 0.5) * was) / now).floor()) as usize;
    let cols: Vec<usize> = (0..out.width as usize).map(|i| from(i, mw, width)).collect();
    for (j, row) in out.bits.chunks_exact_mut(cols.len()).enumerate() {
        let src = from(j, mh, height) * m.width as usize;
        row.iter_mut().zip(&cols).for_each(|(b, c)| *b = m.bits[src + c]);
    }
    Ok(Mask { outline: out, ft_per_px })
}

// ------------------------------------------------------------------ score and overlay

fn check_bits(m: &Outline, what: &str) -> Result<(), SohError> {
    if m.bits.len() as u64 == u64::from(m.width) * u64::from(m.height) {
        return Ok(());
    }
    Err(SohError::new(format!("{what}: a mask's bits are width \u{d7} height bytes")))
}

/// Two masks aligned: b's pixel (x, y) is a's (x + dx, y + dy), and the rectangle round both, in a's pixels.
struct Aligned<'a> {
    a: &'a Outline,
    b: &'a Outline,
    dx: i64,
    dy: i64,
    x0: i64,
    y0: i64,
    width: i64,
    height: i64,
}

impl<'a> Aligned<'a> {
    /// How `b` lies in `a`'s pixels: b's pixel (x, y) is a's (x + dx, y + dy), with the two bounding-box centers of the
    /// solid pixels matched and the offset rounded to whole pixels (Math.round, so a half pixel goes right and down).
    /// Zero when either has no solid pixel. silhouetteScore and overlayPng both align this way, so the overlay shows
    /// exactly what was scored. Throws SohError when the masks don't share ftPerPx (to a relative 1e-9) or a mask is
    /// malformed.
    fn of(a: &'a Mask, b: &'a Mask, what: &str) -> Result<Aligned<'a>, SohError> {
        check_bits(&a.outline, what)?;
        check_bits(&b.outline, what)?;
        check_ft_per_px(a.ft_per_px, what)?;
        check_ft_per_px(b.ft_per_px, what)?;
        if (a.ft_per_px - b.ft_per_px).abs() > 1e-9 * js_max(a.ft_per_px, b.ft_per_px) {
            return Err(SohError::new(format!("{what}: the masks are at different scales ({} and {} ft a pixel); scale one to match", to_js_string(a.ft_per_px), to_js_string(b.ft_per_px))));
        }
        let solid = |m: &Outline| bounds(&m.bits, m.width as usize, |v| v != 0).map(|b| b.map(|x| x as f64));
        let between = |p: [f64; 4], q: [f64; 4], k: usize| js_round((p[k] + p[k + 1]) / 2.0 - (q[k] + q[k + 1]) / 2.0) as i64;
        let (a, b) = (&a.outline, &b.outline);
        let (dx, dy) = solid(a).zip(solid(b)).map_or((0, 0), |(p, q)| (between(p, q, 0), between(p, q, 2)));
        let (x0, y0) = (dx.min(0), dy.min(0));
        let width = i64::from(a.width).max(i64::from(b.width) + dx) - x0;
        let height = i64::from(a.height).max(i64::from(b.height) + dy) - y0;
        Ok(Aligned { a, b, dx, dy, x0, y0, width, height })
    }

    /// `of`, or with b's pixel (0, 0) at a's `offset` instead of the two centers matched.
    fn laid(a: &'a Mask, b: &'a Mask, offset: Option<Offset>, what: &str) -> Result<Aligned<'a>, SohError> {
        let mut out = Aligned::of(a, b, what)?;
        if let Some((dx, dy)) = offset {
            (out.dx, out.dy, out.x0, out.y0) = (dx, dy, dx.min(0), dy.min(0));
            out.width = i64::from(out.a.width).max(i64::from(out.b.width) + dx) - out.x0;
            out.height = i64::from(out.a.height).max(i64::from(out.b.height) + dy) - out.y0;
            check_size(out.width as f64, out.height as f64, what)?;
        }
        Ok(out)
    }

    /// Walks the rectangle round both, from its top left: each pixel's column and row in it, and whether it is in a and in b.
    fn walk(&self, mut cell: impl FnMut(i64, i64, bool, bool)) {
        let solid = |m: &Outline, x: i64, y: i64| x >= 0 && y >= 0 && x < i64::from(m.width) && y < i64::from(m.height) && m.bits[y as usize * m.width as usize + x as usize] != 0;
        for row in 0..self.height {
            for col in 0..self.width {
                let (x, y) = (col + self.x0, row + self.y0);
                cell(col, row, solid(self.a, x, y), solid(self.b, x - self.dx, y - self.dy));
            }
        }
    }
}

/// How well two outlines agree, aligned on their bounding-box centers: `iou` the intersection over the union (0 when the
/// union is empty), `aOnly` and `bOnly` the shares of the union in only one of them. Throws SohError when the masks don't
/// share ftPerPx.
pub fn silhouette_score(a: &Mask, b: &Mask) -> Result<SilhouetteScoreResult, SohError> {
    silhouette_score_laid(a, b, None)
}

/// b's pixel (x, y) is a's (x + .0, y + .1).
pub type Offset = (i64, i64);

/// The offset that matches the two bounding-box centers, as silhouette_score lays them.
pub fn center_offset(a: &Mask, b: &Mask) -> Result<Offset, SohError> {
    let both = Aligned::of(a, b, "silhouetteScore")?;
    Ok((both.dx, both.dy))
}

/// silhouette_score with the two laid at `offset`; by their centers when None.
pub fn silhouette_score_laid(a: &Mask, b: &Mask, offset: Option<Offset>) -> Result<SilhouetteScoreResult, SohError> {
    let (mut both, mut only_a, mut only_b) = (0.0, 0.0, 0.0);
    Aligned::laid(a, b, offset, "silhouetteScore")?.walk(|_, _, in_a, in_b| match (in_a, in_b) {
        (true, true) => both += 1.0,
        (true, false) => only_a += 1.0,
        (false, true) => only_b += 1.0,
        _ => {}
    });
    let union = both + only_a + only_b;
    if union == 0.0 {
        return Ok(SilhouetteScoreResult { iou: 0.0, a_only: 0.0, b_only: 0.0 });
    }
    Ok(SilhouetteScoreResult { iou: both / union, a_only: only_a / union, b_only: only_b / union })
}

/// Where two outlines disagree, aligned as silhouetteScore(a, b) aligns them: the union of their rectangles cut into `n`
/// × `n` equal cells (row 0 at the top), and in each the pixels only `a` covers and only `b` covers. Throws SohError when
/// the masks don't share ftPerPx.
pub fn mismatch_grid(a: &Mask, b: &Mask, n: Option<u32>) -> Result<MismatchGridResult, SohError> {
    mismatch_grid_laid(a, b, n, None)
}

pub fn mismatch_grid_laid(a: &Mask, b: &Mask, n: Option<u32>, offset: Option<Offset>) -> Result<MismatchGridResult, SohError> {
    let n = i64::from(n.unwrap_or(3));
    let both = Aligned::laid(a, b, offset, "mismatchGrid")?;
    let grid = vec![vec![0.0; n as usize]; n as usize];
    let mut out = MismatchGridResult { a_only: grid.clone(), b_only: grid };
    both.walk(|x, y, in_a, in_b| {
        if in_a != in_b {
            let cell = |at: i64, size: i64| ((at * n) / size).min(n - 1) as usize;
            let grid = if in_a { &mut out.a_only } else { &mut out.b_only };
            grid[cell(y, both.height)][cell(x, both.width)] += 1.0;
        }
    });
    Ok(out)
}

/// A PNG of the two outlines aligned as silhouetteScore(ref, design) aligns them, over the union of their rectangles:
/// gray where both are solid, red the reference only, blue the design only, white neither. One white pixel when both are
/// 0×0. Throws SohError when the masks don't share ftPerPx.
pub fn overlay_png(ref_: &Mask, design: &Mask) -> Result<Vec<u8>, SohError> {
    overlay_png_laid(ref_, design, None)
}

pub fn overlay_png_laid(ref_: &Mask, design: &Mask, offset: Option<Offset>) -> Result<Vec<u8>, SohError> {
    // In both, reference only, design only, neither.
    const BOTH: [u8; 3] = [128, 128, 128];
    const REF_ONLY: [u8; 3] = [255, 0, 0];
    const DESIGN_ONLY: [u8; 3] = [0, 0, 255];
    const NEITHER: [u8; 3] = [255, 255, 255];
    let both = Aligned::laid(ref_, design, offset, "overlayPng")?;
    if both.width == 0 || both.height == 0 {
        return encode_png(1, 1, &NEITHER);
    }
    check_size(both.width as f64, both.height as f64, "overlayPng")?;
    let mut rgb = Vec::with_capacity((both.width * both.height * 3) as usize);
    both.walk(|_, _, in_ref, in_design| {
        rgb.extend(match (in_ref, in_design) {
            (true, true) => BOTH,
            (true, false) => REF_ONLY,
            (false, true) => DESIGN_ONLY,
            _ => NEITHER,
        });
    });
    encode_png(both.width as u32, both.height as u32, &rgb)
}
