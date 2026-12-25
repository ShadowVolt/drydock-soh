// SPDX-License-Identifier: MIT
//! Whether two shapes are the same whatever way their faces are cut into triangles: both are taken to their largest flat areas of
//! one paint, and the outlines of those compared.

use crate::build::hull::faces::{faces_of, same_paint, Areas};
use crate::build::hull::fold::FACE_FLAT_FT;
use crate::build::hull::frames::point_text;
use crate::build::hull::welded_view::welded_view;
use crate::geometry::normals::Welder;
use crate::geometry::rasterise::FUZZ;
use crate::mesh::Mesh;
use crate::vec3::{distance2_to_segment, Vec2, Vec3};
use std::collections::HashMap;
use std::sync::Arc;

/// How far apart UVs, and each part of a normal, may be at a corner.
const SAME_UV: f64 = 1e-4;
const SAME_NORMAL: f64 = 1e-3;

/// One flat area: its look, its loops by shared points, each from its lowest on and in order, and what it carries at each of them.
struct Area {
    look: (Vec<u8>, Vec<Vec<u32>>),
    carries: HashMap<u32, Vec<(Vec2, Vec3)>>,
}

/// Err with the first difference and its place, as a test shows it. Points in the middle of a straight side count only where three
/// areas or more meet; UVs and normals are compared at the corners of the outlines, each area's own.
pub(crate) fn same_outlines(a: &Arc<Mesh>, b: &Arc<Mesh>) -> Result<(), String> {
    let mut places = Welder::new();
    let (x, mut y) = (areas_of(a, &mut places), areas_of(b, &mut places));
    let at = |p: u32| point_text(&places.at(p));
    let text = |l: &Area| l.look.1.iter().map(|l| l.iter().map(|p| at(*p)).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>().join("; hole ");
    for area in &x {
        let Some(k) = y.iter().position(|o| o.look == area.look) else { return Err(format!("only the first has the area {}", text(area))) };
        let other = y.swap_remove(k);
        for (p, l) in &area.carries {
            let near = |c: &(Vec2, Vec3), d: &(Vec2, Vec3)| (0..2).all(|k| (c.0[k] - d.0[k]).abs() <= SAME_UV) && (0..3).all(|k| (c.1[k] - d.1[k]).abs() <= SAME_NORMAL);
            let r = &other.carries[p];
            if !l.iter().all(|c| r.iter().any(|d| near(c, d))) || !r.iter().all(|c| l.iter().any(|d| near(c, d))) {
                return Err(format!("UVs or normals differ at {}: {l:?} and {r:?}", at(*p)));
            }
        }
    }
    y.first().map_or(Ok(()), |o| Err(format!("only the second has the area {}", text(o))))
}

fn areas_of(m: &Arc<Mesh>, places: &mut Welder) -> Vec<Area> {
    let v = welded_view(m);
    let units = faces_of(v).all.iter().flat_map(|f| f.tris.iter().map(|i| vec![*i])).collect::<Vec<_>>();
    let tris: Vec<u32> = units.iter().map(|u| u[0]).collect();
    let mut areas = Areas::new(v, units, Box::new(|s, t| same_paint(&v.m, s, t)));
    let all = areas.all(FACE_FLAT_FT);
    let loops: Vec<Vec<Vec<u32>>> = all.iter().map(|l| areas.outline(l).0).collect();
    // How many areas have each point on their outlines.
    let mut met: HashMap<u32, u32> = HashMap::new();
    for l in &loops {
        let mut points: Vec<u32> = l.iter().flatten().copied().collect();
        points.sort_unstable();
        points.dedup();
        points.into_iter().for_each(|p| *met.entry(p).or_insert(0) += 1);
    }
    let mut out = vec![];
    for (area, loops) in all.iter().zip(loops) {
        let kept: Vec<Vec<u32>> = loops.into_iter().map(|l| turning(l, &v.m.pos, &|p| met[&p] > 2)).filter(|l| l.len() > 1).collect();
        // Nothing but triangles without an area.
        if !kept.iter().any(|l| l.len() > 2) {
            continue;
        }
        let mut id = |p: u32| places.id(&v.m.pos[p as usize]);
        let mut carries: HashMap<u32, Vec<(Vec2, Vec3)>> = kept.iter().flatten().map(|p| (id(*p), vec![])).collect();
        for t in area.iter().map(|u| &v.m.tris[tris[*u as usize] as usize]) {
            for k in 0..3 {
                if let Some(l) = carries.get_mut(&id(t.v[k])) {
                    l.push((t.c[k].uv, t.c[k].normal));
                }
            }
        }
        let mut named: Vec<Vec<u32>> = kept.iter().map(|l| l.iter().map(|p| id(*p)).collect()).collect();
        for l in &mut named {
            let low = (0..l.len()).min_by_key(|k| l[*k]).unwrap_or(0);
            l.rotate_left(low);
        }
        // The outer one first, the holes in one order.
        named[1..].sort_unstable();
        let attr = &v.m.tris[tris[area[0] as usize] as usize].attr;
        out.push(Area { look: (if attr.is_empty() { vec![0] } else { attr.clone() }, named), carries });
    }
    out
}

/// A loop without the points in the middle of its straight sides, but for those to keep.
fn turning(mut l: Vec<u32>, pos: &[Vec3], keep: &dyn Fn(u32) -> bool) -> Vec<u32> {
    loop {
        let n = l.len();
        let at = |k: usize| &pos[l[k % n] as usize];
        let straight = (0..n).find(|k| n > 2 && !keep(l[*k]) && distance2_to_segment(at(*k), at(k + n - 1), at(k + 1)) <= FUZZ * FUZZ);
        match straight {
            Some(k) => l.remove(k),
            None => return l,
        };
    }
}

#[test]
fn shapes_are_the_same_whatever_the_cut() {
    use crate::build::hull::kernel::{faces_from_corners, Corner, Poly};
    let ring = [[0.0, 1.0], [1.0, 0.0], [2.0, 0.0], [3.0, 1.0], [2.0, 3.0]];
    let corner = |[x, y]: [f64; 2]| Corner { pos: [x, y, 0.0], uv: [x / 4.0, y / 4.0], normal: [0.0, 0.0, 1.0], extra: vec![0] };
    let made = |polys: &[&[[f64; 2]]]| faces_from_corners(&polys.iter().map(|l| Poly { corners: l.iter().map(|p| corner(*p)).collect(), attr: vec![0] }).collect::<Vec<_>>(), "test").unwrap();
    let whole = made(&[&ring]);
    let turned = made(&[&[ring[2], ring[3], ring[4], ring[0], ring[1]]]);
    // In two faces, with a point in the middle of a side.
    let half = made(&[&[ring[0], ring[1], [1.5, 0.0], ring[4]], &[[1.5, 0.0], ring[2], ring[3], ring[4]]]);
    assert_eq!((same_outlines(&whole, &turned), same_outlines(&whole, &half)), (Ok(()), Ok(())));
    assert!(same_outlines(&whole, &made(&[&ring[..4]])).is_err());
}
