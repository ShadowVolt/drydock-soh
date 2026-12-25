// SPDX-License-Identifier: MIT
//! The UV report (texture/report.ts): what Claude reads to judge a layout. Texel density in pixels per foot, stretch,
//! seams, UVs out of range, and the faces left alone with why.

#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::geometry::decode_face_attr;
use crate::format::header::shown_slot;
use crate::given::MeshFace;
use crate::js::jsmath::cos;
use crate::js::jsnum::{js_max, js_round};
use crate::js::map::JsMap;
use crate::model::commands::FaceRef;
use crate::planned::Makers;
use crate::texture::charts::{face_geom, face_keys, outline_of, pos_key, ChartFace, Edge};
use crate::texture::image_size::{image_size_of, texel_shape};
use crate::texture::mesh2d::{local_at, stretch_of};
use crate::texture::surface_state::has_image;
use crate::texture::tjoin::{inward, t_joins};
use crate::texture::uv::{face_stretch, resolve_selection, UvSelection};
use crate::texture::wrap::{GENTLE_DEG, NOTED_STRETCH};
use crate::vec3::{cross, distance, dot, length, sub, Vec2, Vec3};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// A UV further than this from 0 (or not a number) is out of range: f32 then keeps too little of the fraction.
pub const UV_RANGE_LIMIT: f64 = 1024.0;
/// UVs this far apart, in repeats, at an edge's end break the texture there.
const BREAK_REPEATS: f64 = 1e-3;

#[derive(Clone)]
pub struct UvReport {
    /// Faces measured (the selection less those skipped).
    pub faces: f64,
    pub skipped: Vec<UvReportSkipped>,
    /// Texture pixels per foot across the faces (the size of the image or library texture each slot shows, or `imagePx` square), or null with no faces.
    pub px_per_ft: Option<UvReportPxPerFt>,
    /// The densest triangles' pixels per foot over the sparsest's (the 95th percentile over the 5th, by area): 1 is even.
    pub density_drift: f64,
    /// Area-weighted mean of each triangle's stretch in texture pixels: the larger scale over the smaller, less 1 (0 is none).
    pub stretch: f64,
    /// The worst triangle's stretch (Infinity for one flattened to a line).
    pub max_stretch: f64,
    /// Triangles whose texture reads mirrored from the face's outside, or is flattened to a line.
    pub mirrored: f64,
    /// Where the texture breaks: edges of exactly two measured faces whose UVs differ by over 1e-3 repeat (one whole-repeat offset, the same at both ends, aside: that doesn't show), seams and mismatches both.
    pub breaks: UvReportBreaks,
    /// The same for edges of three or more measured faces.
    pub shared_breaks: UvReportSharedBreaks,
    /// The same for T-junctions: stretches two faces meet along without sharing an edge (a long panel beside two shorter ones, a wall beside a door's lintel), which `breaks` can't see.
    pub t_breaks: UvReportTBreaks,
    /// All three together: judge a layout by these.
    pub all_breaks: UvReportAllBreaks,
    /// Seams: edges shared by two measured faces of different UV islands, whose UVs differ there.
    pub seams: f64,
    /// Edges inside one UV island whose two sides' UVs still differ: the texture jumps there although the faces around it join up.
    pub mismatched_edges: f64,
    /// Faces with a triangle stretched more than NOTED_STRETCH (3), worst first: how much, and that triangle's longest side in feet.
    pub stretched: Vec<UvReportStretched>,
    /// What the numbers leave out.
    pub notes: Vec<String>,
    /// Faces with a UV that isn't a number or is further than UV_RANGE_LIMIT from 0.
    pub out_of_range: f64,
    /// Some face uses slot 1 and slot 1 holds a custom image: it replaces the hull material there.
    pub slot1_hull_material_replaced: bool,
}

#[derive(Clone)]
pub struct UvReportSkipped {
    pub ref_: FaceRef,
    pub why: String,
}

#[derive(Clone, Copy, Default)]
pub struct UvReportPxPerFt {
    pub min: f64,
    pub median: f64,
    pub max: f64,
}

#[derive(Clone, Copy, Default)]
pub struct UvReportBreaks {
    pub edges: f64,
    pub count: f64,
    pub length_pct: f64,
    pub gentle: f64,
    pub gentle_length_pct: f64,
    pub length_ft: f64,
    pub gentle_length_ft: f64,
    pub shared: f64,
}

#[derive(Clone, Copy, Default)]
pub struct UvReportSharedBreaks {
    pub pairs: f64,
    pub count: f64,
    pub broken_ft: f64,
    pub gentle: f64,
    pub gentle_ft: f64,
}

#[derive(Clone, Copy, Default)]
pub struct UvReportTBreaks {
    pub stretches: f64,
    pub thirds: f64,
    pub length_ft: f64,
    pub count: f64,
    pub broken_ft: f64,
    pub gentle: f64,
    pub gentle_ft: f64,
    pub flush: UvReportTBreaksFlush,
}

#[derive(Clone, Copy, Default)]
pub struct UvReportTBreaksFlush {
    pub count: f64,
    pub broken_ft: f64,
}

#[derive(Clone, Copy, Default)]
pub struct UvReportAllBreaks {
    pub count: f64,
    pub length_ft: f64,
    pub gentle: f64,
    pub gentle_ft: f64,
}

#[derive(Clone)]
pub struct UvReportStretched {
    pub ref_: FaceRef,
    pub stretch: f64,
    pub ft: f64,
}

/// Singular values of the map from a triangle (in its plane) to its UVs, the larger first, and its area; None for no area.
fn scales([a, b, c]: [&Vec3; 3], uv: &[Vec2; 3]) -> Option<[f64; 3]> {
    let (e1, e2) = (sub(b, a), sub(c, a));
    let area2 = length(&cross(&e1, &e2));
    let x1 = length(&e1);
    if !(area2 > 0.0) || !(x1 > 0.0) {
        return None;
    }
    // Plane coordinates: e1 along x.
    let (x2, y2) = (dot(&e2, &e1) / x1, area2 / x1);
    let (du1, dv1, du2, dv2) = (uv[1][0] - uv[0][0], uv[1][1] - uv[0][1], uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]);
    // J = [du1 du2; dv1 dv2] · inverse([x1 x2; 0 y2])
    let (j11, j21) = (du1 / x1, dv1 / x1);
    let (j12, j22) = ((du2 - j11 * x2) / y2, (dv2 - j21 * x2) / y2);
    let p = j11 * j11 + j12 * j12 + j21 * j21 + j22 * j22;
    let q = j11 * j22 - j12 * j21;
    let disc = js_max(0.0, p * p - 4.0 * q * q).sqrt();
    Some([((p + disc) / 2.0).sqrt(), js_max(0.0, (p - disc) / 2.0).sqrt(), area2 / 2.0])
}

/// Two UVs of one corner match: within 1e-5 (UVs are f32), or a whole number of repeats apart.
fn same_uv(x: f64, y: f64) -> bool {
    let d = x - y;
    (d - js_round(d)).abs() <= 1e-5
}

/// The offset between two UVs at each end of a stretch is the same whole number of repeats.
fn runs_on(off: &[f64; 4]) -> bool {
    let whole = off.map(js_round);
    off.iter().zip(&whole).all(|(x, w)| (x - w).abs() <= BREAK_REPEATS) && whole[0] == whole[2] && whole[1] == whole[3]
}

/// An edge as one face has it: the face, its place among the items, and the UVs at its two ends in its key's order.
struct Row<'a> {
    i: u32,
    k: usize,
    e: &'a Edge,
    uv: [f64; 4],
    l: f64,
}

fn apart(p: &[f64; 4], q: &[f64; 4]) -> [f64; 4] {
    std::array::from_fn(|k| p[k] - q[k])
}

/// uvReport(faces, imagePx?): the layout of the faces `sel` names, as autoUV would pick them.
pub fn uv_report(d: &Arc<Design>, sel: &[UvSelection], image_px: Option<f64>) -> Result<UvReport, SohError> {
    let meshes = resolve_selection(d, sel, "can't report on UVs")?;
    // Each slot's px to a UV unit (the geometric mean of its image's sides), and the shape its texels make of one.
    let mut sizes: HashMap<u8, (f64, Vec2)> = HashMap::new();
    let mut density: Vec<f64> = vec![];
    let mut by_area: Vec<[f64; 2]> = vec![];
    let (mut b, mut sb, mut tb) = (UvReportBreaks::default(), UvReportSharedBreaks::default(), UvReportTBreaks::default());
    let (mut all_length, mut max_stretch, mut mirrored) = (0.0, 0.0, 0.0);
    let (mut stretch_sum, mut stretch_area, mut seams, mut mismatched_edges, mut out_of_range, mut faces) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut stretched: Vec<UvReportStretched> = vec![];
    let cos_gentle = cos((GENTLE_DEG * PI) / 180.0);
    let mut slot1 = false;
    let skipped: Vec<UvReportSkipped> = meshes.iter().flat_map(|m| m.skipped.iter().map(|s| UvReportSkipped { ref_: s.ref_, why: s.why.clone() })).collect();
    for ms in &meshes {
        let m = &*ms.faces;
        let pos = m.shape.pos.view();
        // For the seams: each shared edge's UVs at its two ends, per face.
        let mut ends: JsMap<&str, Vec<Row>> = JsMap::new();
        let mut items: Vec<ChartFace> = vec![];
        let mut uvs: Vec<HashMap<String, Vec2>> = vec![];
        for &i in &ms.picked {
            faces += 1.0;
            let slot = shown_slot(decode_face_attr(m.attr(i))?.tex_index);
            slot1 |= slot == 1;
            if m.corners(i).any(|c| m.uv.at(c).iter().any(|x| !x.is_finite() || x.abs() > UV_RANGE_LIMIT)) {
                out_of_range += 1.0;
            }
            // Its UVs in square texels, so a picture wider than it is high doesn't read as stretched (nor a squashed one as
            // even).
            let (px, shape) = match sizes.get(&slot) {
                Some(had) => *had,
                None => {
                    let [w, h] = image_px.map_or_else(|| image_size_of(d, slot), |p| Ok([p, p]))?;
                    let got = (if w == h { w } else { (w * h).sqrt() }, texel_shape(&[w, h]));
                    sizes.insert(slot, got);
                    got
                }
            };
            let texels: Vec<[Vec2; 3]> = m.tris(i).map(|t| [0, 1, 2].map(|k| m.uv.at(3 * t + k)).map(|uv| [uv[0] * shape[0], uv[1] * shape[1]])).collect();
            let g = face_geom((m, i));
            let (mut area, mut uv_area) = (0.0, 0.0);
            for (t, uv) in pos.tris_of(m.tris(i)).zip(&texels) {
                let Some(s) = scales(t, uv) else { continue };
                area += s[2];
                uv_area += s[0] * s[1] * s[2];
                if s[1] > 0.0 && (s[0] / s[1]).is_finite() {
                    stretch_sum += (s[0] / s[1] - 1.0) * s[2];
                    stretch_area += s[2];
                }
                // Thinner than a millionth of its length: no shape to keep.
                if let Some(local) = local_at(t, &g.normal) {
                    let st = stretch_of(&local, uv);
                    if !(st > 0.0) {
                        mirrored += 1.0;
                    }
                    max_stretch = js_max(max_stretch, st.abs() - 1.0);
                    let dens = (s[0] * s[1]).sqrt();
                    if dens.is_finite() {
                        by_area.push([dens * px, s[2]]);
                    }
                }
            }
            if area > 0.0 && uv_area.is_finite() {
                density.push((uv_area / area).sqrt() * px);
            }
            let worst = face_stretch((m, i), &g, &texels);
            if worst.stretch > NOTED_STRETCH {
                stretched.push(UvReportStretched { ref_: FaceRef { part: ms.part, state: ms.state, face: i }, stretch: worst.stretch, ft: worst.ft });
            }
            let keys = face_keys((m, i));
            let mut uv_at: HashMap<String, Vec2> = HashMap::new();
            for (c, k) in m.corners(i).zip(keys.iter().flatten()) {
                if !uv_at.contains_key(k) {
                    uv_at.insert(k.clone(), m.uv.at(c));
                }
            }
            let outline = outline_of((m, i));
            for e in outline {
                let (ka, kb) = e.ends();
                let (a, b) = (uv_at[ka], uv_at[kb]);
                ends.get_or_set(&e.key, Vec::new).push(Row { i, k: items.len(), e, uv: [a[0], a[1], b[0], b[1]], l: distance(&e.a, &e.b) });
            }
            items.push(ChartFace { face: MeshFace { mesh: ms.faces.clone(), face: i }, g, edges: outline.to_vec(), keys, size: 0.0 });
            uvs.push(uv_at);
        }
        let gentle = |p: usize, q: usize| !(dot(&items[p].g.normal, &items[q].g.normal) <= cos_gentle);
        for rows in ends.values() {
            if rows.len() > 2 {
                b.shared += 1.0;
                for (x, p) in rows.iter().enumerate() {
                    for q in &rows[x + 1..] {
                        if !(dot(&inward(&items[p.k], p.e), &inward(&items[q.k], q.e)) < 0.0) {
                            continue;
                        }
                        sb.pairs += 1.0;
                        if runs_on(&apart(&p.uv, &q.uv)) {
                            continue;
                        }
                        sb.count += 1.0;
                        sb.broken_ft += p.l;
                        if gentle(p.k, q.k) {
                            sb.gentle += 1.0;
                            sb.gentle_ft += p.l;
                        }
                    }
                }
            }
            let [p, q] = &rows[..] else { continue };
            b.edges += 1.0;
            all_length += p.l;
            if runs_on(&apart(&p.uv, &q.uv)) {
                continue;
            }
            b.count += 1.0;
            b.length_ft += p.l;
            if gentle(p.k, q.k) {
                b.gentle += 1.0;
                b.gentle_length_ft += p.l;
            }
        }
        for t in t_joins(&items, true) {
            let uv = |k: usize, e: &Edge, f: f64| -> Vec2 {
                let (a, b) = (uvs[k][&pos_key(&e.a)], uvs[k][&pos_key(&e.b)]);
                [a[0] + f * (b[0] - a[0]), a[1] + f * (b[1] - a[1])]
            };
            let off = |e: usize| {
                let (x, y) = (uv(t.i, &t.ei, t.ends[e].i), uv(t.j, &t.ej, t.ends[e].j));
                [x[0] - y[0], x[1] - y[1]]
            };
            let (o0, o1) = (off(0), off(1));
            let on = runs_on(&[o0[0], o0[1], o1[0], o1[1]]);
            if t.flush {
                if !on {
                    tb.flush.count += 1.0;
                    tb.flush.broken_ft += t.length;
                }
                continue;
            }
            tb.stretches += 1.0;
            tb.thirds += f64::from(u8::from(t.third));
            tb.length_ft += t.length;
            if on {
                continue;
            }
            tb.count += 1.0;
            tb.broken_ft += t.length;
            if gentle(t.i, t.j) {
                tb.gentle += 1.0;
                tb.gentle_ft += t.length;
            }
        }
        // UV islands: faces joined across edges whose UVs match, a whole-repeat offset aside.
        let mut up: Vec<u32> = (0..m.faces()).collect();
        fn find(up: &mut [u32], i: u32) -> u32 {
            let mut r = i;
            while up[r as usize] != r {
                r = up[r as usize];
            }
            up[i as usize] = r;
            r
        }
        let mut split: Vec<[u32; 2]> = vec![];
        for rows in ends.values() {
            for r in &rows[1..] {
                if (0..4).all(|k| same_uv(r.uv[k], rows[0].uv[k])) {
                    let from = find(&mut up, r.i);
                    up[from as usize] = find(&mut up, rows[0].i);
                } else {
                    split.push([rows[0].i, r.i]);
                }
            }
        }
        for [i, j] in split {
            if find(&mut up, i) == find(&mut up, j) {
                mismatched_edges += 1.0;
            } else {
                seams += 1.0;
            }
        }
    }
    let ascending = |a: &f64, b: &f64| a.partial_cmp(b).unwrap_or(Ordering::Equal);
    density.sort_by(ascending);
    by_area.sort_by(|a, b| ascending(&a[0], &b[0]));
    let total = by_area.iter().fold(0.0, |s, x| s + x[1]);
    let percentile = |f: f64| {
        let mut a = 0.0;
        for x in &by_area {
            a += x[1];
            if a >= f * total {
                return x[0];
            }
        }
        by_area[by_area.len() - 1][0]
    };
    let pct = |x: f64| if all_length > 0.0 { (100.0 * x) / all_length } else { 0.0 };
    (b.length_pct, b.gentle_length_pct) = (pct(b.length_ft), pct(b.gentle_length_ft));
    let mid = density.len() / 2;
    let px_per_ft = density.first().map(|min| UvReportPxPerFt {
        min: *min,
        median: if density.len() % 2 == 1 { density[mid] } else { (density[mid - 1] + density[mid]) / 2.0 },
        max: density[density.len() - 1],
    });
    stretched.sort_by(|a, b| b.stretch.partial_cmp(&a.stretch).unwrap_or(Ordering::Equal));
    let notes = if skipped.is_empty() {
        vec![]
    } else {
        let were = if skipped.len() == 1 { "face was" } else { "faces were" };
        vec![format!("{} {were} skipped: the breaks along their edges (an overlay's beside another, a light's) are not counted. Pass include: 'all' to count them.", skipped.len())]
    };
    Ok(UvReport {
        faces,
        skipped,
        px_per_ft,
        density_drift: if by_area.is_empty() { 1.0 } else { percentile(0.95) / percentile(0.05) },
        stretch: if stretch_area > 0.0 { stretch_sum / stretch_area } else { 0.0 },
        max_stretch,
        mirrored,
        all_breaks: UvReportAllBreaks {
            count: b.count + sb.count + tb.count,
            length_ft: b.length_ft + sb.broken_ft + tb.broken_ft,
            gentle: b.gentle + sb.gentle + tb.gentle,
            gentle_ft: b.gentle_length_ft + sb.gentle_ft + tb.gentle_ft,
        },
        breaks: b,
        shared_breaks: sb,
        t_breaks: tb,
        seams,
        mismatched_edges,
        stretched,
        notes,
        out_of_range,
        slot1_hull_material_replaced: slot1 && has_image(&d.head.header.slots[1]),
    })
}
