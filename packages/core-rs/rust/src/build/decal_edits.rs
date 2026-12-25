// SPDX-License-Identifier: MIT
//! Pictures laid as decals, and what the hull shows copied onto one (job 3): the edits placeDecal and copyToDecal, brought by
//! build/marks.rs. Both make one Decal part a hair off the surface, which follows the hull and leaves it as it is. Neither writes a record:
//! a decal is not a mark, so its text or its height can't be changed afterward. Units are feet.

use crate::build::hull::faces::whole_faces;
use crate::build::cdt::orient;
use crate::build::hull::kernel::Corner;
use crate::build::hull::regions::field_corner;
use crate::build::mark_fit::{from_polygon, keep, over_covers, touch, tris_of, twice_area3, unit, Frame, Rect, Ship, ROOM_FT, TOUCH_FT};
use crate::build::mark_mesh::{decal_attr, lifted, quad, Bit};
use crate::build::marks::{picture_named, put_decals, refused, said, show};
use crate::build::shapes::triangulate_profile;
use crate::companion::surface_sheets::only;
use crate::companion::Text;
use crate::format::errors::SohError;
use crate::format::geometry::{decode_face_attr, encode_face_attr, FaceAttr};
use crate::format::parts::{part_family, Family, PartBody, PartId};
use crate::mesh::Mesh;
use crate::model::args::{field, Args, FromValue};
use crate::model::edit::{Budget, Cx, Made, Op, State};
use crate::model::index::{Box3, BoxTree};
use crate::texture::decal::{DECAL_OFFSET_FT, DECAL_OFFSET_RANGE_FT, MARKING_OPACITY};
use crate::texture::sheets::steps::Steps;
use crate::texture::surface_state::{option_sources, SurfaceSources};
use crate::texture::textures::ApplyTextureOptionsProjection;
use crate::texture::uv::{given_selection, resolve_selection, UvSelection};
use crate::vec3::{add, box_of, dot, length, newell, scale, sub, Bounds, Vec2, Vec3};
use crate::wire::Value;
use std::collections::BTreeSet;
use std::sync::Arc;

const PLACE: &str = "can't place the decal";
const COPY: &str = "can't copy that area";

// ------------------------------------------------------------------ placeDecal

#[derive(Clone)]
pub enum DecalWhere {
    Faces(Vec<UvSelection>),
    At { at: Vec3, normal: Vec3, up: Option<Vec3>, size_ft: Vec2 },
}

/// placeDecal(texture, where, { proudFt? }): a picture on a Decal part of its own, over faces (copies of them, the picture fitted to them
/// whole and in its own proportions) or as one quad at a point, the whole picture over it.
#[derive(Clone)]
pub struct PlaceDecal {
    pub texture: Text,
    pub at: DecalWhere,
    /// How far off the surface; more where it lies over a mark, a line or another decal.
    pub proud_ft: f64,
    /// For a picture on no face yet, and for the repack when no slot is free.
    pub sources: Option<SurfaceSources>,
}

pub(super) fn read_place_decal(a: &mut Args, _: &mut Budget) -> Result<Arc<dyn Op>, SohError> {
    const WHERE: &str = "where is { faces } or { at, normal, up?, sizeFt: [width, height] }";
    let no = |why: String| refused(PLACE, &why);
    let texture = a.typed::<Text>(0, "texture")?;
    let v = a.value(1)?.unwrap_or(Value::Undef);
    let m = only(&v, &["faces", "at", "normal", "up", "sizeFt"], WHERE).map_err(no)?;
    let point = |k: &str| field(m, k).filter(|v| **v != Value::Null).map(|v| <[f64; 3]>::from_value(v, k)).transpose();
    let at = match (field(m, "faces"), point("at")?, point("normal")?) {
        (Some(f), None, None) if m.len() == 1 => DecalWhere::Faces(given_selection(Some(f.clone()))),
        (None, Some(at), Some(normal)) => {
            let size_ft = field(m, "sizeFt").map(|v| <[f64; 2]>::from_value(v, "sizeFt")).transpose()?;
            let size_ft = size_ft.filter(|s| s.iter().all(|x| *x >= 0.001 && *x <= 1000.0)).ok_or_else(|| no("sizeFt is [width, height], each from 0.001 to 1000 ft".to_owned()))?;
            DecalWhere::At { at, normal, up: point("up")?, size_ft }
        }
        _ => return Err(no(WHERE.to_owned())),
    };
    let v = a.value(2)?.filter(|v| !matches!(v, Value::Null | Value::Undef));
    let opts = v.as_ref().map(|v| only(v, &["proudFt", "sources"], "the options are { proudFt? }")).transpose().map_err(no)?;
    let proud = opts.and_then(|m| field(m, "proudFt")).map(|v| f64::from_value(v, "proudFt")).transpose()?.unwrap_or(DECAL_OFFSET_FT);
    let [lo, hi] = DECAL_OFFSET_RANGE_FT;
    if !(lo..=hi).contains(&proud) {
        return Err(no(format!("proudFt is from {lo} to {hi} ft off the surface")));
    }
    let sources = opts.map(|m| option_sources(m, "the options")).transpose()?.flatten();
    Ok(Arc::new(PlaceDecal { texture, at, proud_ft: proud, sources }))
}

impl Op for PlaceDecal {
    fn label(&self) -> String {
        "Place decal".to_owned()
    }

    fn sources(&self) -> Option<&SurfaceSources> {
        self.sources.as_ref()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.made(before).map_err(|e| said(PLACE, e))
    }
}

impl PlaceDecal {
    fn made<'a>(&self, before: &State) -> Result<Made<'a>, SohError> {
        let (d, c) = (before.design(), before.companion());
        let mut s = Steps::begin(before);
        let name = picture_named(&*s.entry()?, &self.texture)?.name.clone();
        let attr = decal_attr(None);
        let ship = Ship::new(d, c, vec![])?;
        let (mesh, lift, host, how) = match &self.at {
            DecalWhere::Faces(sel) => {
                let mut bits = vec![];
                let mut host = None;
                for m in resolve_selection(d, sel, PLACE)? {
                    if m.state.is_some() {
                        return Err(SohError::new(format!("part {} moves, and a decal over it would stay where it is. Put the picture on its own faces instead", m.part)));
                    }
                    host.get_or_insert(m.part);
                    for f in whole_faces(&m.faces, &m.picked) {
                        bits.extend(face_bits(&m.faces, f, u64::from(m.part.0) << 32 | u64::from(m.faces.group_of(f)), &attr));
                    }
                }
                let host = host.filter(|_| !bits.is_empty()).ok_or_else(|| SohError::new("no face with an area was selected"))?;
                let lift = over_covers(&ship, &surface_of_bits(&bits), self.proud_ft);
                (lifted(&bits, lift)?, lift, host, ApplyTextureOptionsProjection::Fit)
            }
            DecalWhere::At { at, normal, up, size_ft: [w, h] } => {
                let way = unit(normal).ok_or_else(|| SohError::new("its normal points nowhere"))?;
                // On the face there, when one faces about that way: a pointer's numbers are never quite in its plane.
                let (n, at, host) = match ship.foot(at, Some(&way)).filter(|(t, _)| dot(&t.n, &way) > 0.866) {
                    Some((t, q)) => (t.n, q, Some(t.part)),
                    None => (way, *at, None),
                };
                let f = Frame::new(at, n, up.as_ref()).ok_or_else(|| SohError::new("its up points along its normal, so nothing says which way it stands"))?;
                let r = Rect { lo: [-w / 2.0, -h / 2.0], hi: [w / 2.0, h / 2.0] };
                let lift = over_covers(&ship, &[(r.corners().map(|q| f.from(&[q[0], q[1], 0.0])).to_vec(), f.n)], self.proud_ft);
                let mesh = quad(&f, &r, lift, &|q| [(q[0] / w + 0.5).clamp(0.0, 1.0), (q[1] / h + 0.5).clamp(0.0, 1.0)], &attr)?;
                // With no part under it, it goes in no group.
                (mesh, lift, host.unwrap_or(PartId(0)), ApplyTextureOptionsProjection::Keep)
            }
        };
        let ids = put_decals(&mut s, vec![(mesh, host)])?;
        show(&mut s, &ids, &self.texture, how, self.sources.as_ref())?;
        s.note(format!("{name} is on part {}, {} ft off the surface.", ids[0], (lift * 1e4).round() / 1e4));
        Ok(s.finish())
    }
}

/// The pieces' places on the surface, with their ways out.
fn surface_of_bits(bits: &[Bit]) -> Vec<(Vec<Vec3>, Vec3)> {
    bits.iter().map(|b| (b.corners.iter().map(|c| c.pos).collect(), b.n)).collect()
}

/// A face's triangles as pieces, lit as they are.
fn face_bits(m: &Arc<Mesh>, face: u32, name: u64, attr: &[u8]) -> Vec<Bit> {
    let nrm = m.nrm.view();
    let one = |(tri, p, n): (u32, [&Vec3; 3], Vec3)| {
        // Stored clockwise as seen from outside.
        let corner = |k: usize| Corner { pos: *p[k], uv: [0.0; 2], normal: *nrm.at(tri * 3 + k as u32), extra: vec![0] };
        Bit { corners: [0, 2, 1].map(corner).to_vec(), n, attr: attr.to_vec(), face: name }
    };
    tris_of(m, face).map(one).collect()
}

// ------------------------------------------------------------------ copyToDecal

/// copyToDecal(parts, outline): what the parts show inside an outline drawn on them, as a Decal part: their faces that look its way, cut to
/// it, with their textures, UVs and finish as they are there. Unlike the game's decal jig, which leaves the copy in the hull's own plane
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:2247-2259), where only the slope of the view tells the two apart, it lies
/// DECAL_OFFSET_FT off the hull, and over the marks, lines and decals that are there.
///
/// The copy's faces take nothing over that was said of the hull's (own texels, a detail weight): they show the hull's own texels, and share
/// them.
#[derive(Clone)]
pub struct CopyToDecal {
    pub parts: Vec<PartId>,
    pub outline: Vec<Vec3>,
}

pub(super) fn read_copy_to_decal(a: &mut Args, _: &mut Budget) -> Result<Arc<dyn Op>, SohError> {
    let parts = a.ids(0)?;
    let outline: Vec<Vec3> = a.typed(1, "outline")?;
    if parts.is_empty() {
        return Err(refused(COPY, "it needs the parts to copy from"));
    }
    if !(3..=1000).contains(&outline.len()) || !outline.iter().flatten().all(|x| x.is_finite()) {
        return Err(refused(COPY, "the outline is 3 to 1,000 points [x, y, z] in feet, on the hull"));
    }
    Ok(Arc::new(CopyToDecal { parts, outline }))
}

impl Op for CopyToDecal {
    fn label(&self) -> String {
        "Decal from hull".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        self.made(before).map_err(|e| said(COPY, e))
    }
}

/// A cut piece of a face, in the outline's frame and stored winding.
struct Cut<'d> {
    mesh: &'d Arc<Mesh>,
    part: PartId,
    face: u32,
    tri: u32,
    n: Vec3,
    poly: Vec<Vec3>,
}

/// Whether two sides of a closed outline that don't follow each other cross or touch.
fn crosses_itself(p: &[Vec2]) -> bool {
    let n = p.len();
    let side = |a: &Vec2, b: &Vec2, c: &Vec2| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    (0..n).any(|i| {
        (i + 2..n).filter(|j| (j + 1) % n != i).any(|j| {
            let (a, b, c, d) = (&p[i], &p[(i + 1) % n], &p[j], &p[(j + 1) % n]);
            let apart = (0..2).any(|k| a[k].max(b[k]) < c[k].min(d[k]) || c[k].max(d[k]) < a[k].min(b[k]));
            !apart && side(a, b, c) * side(a, b, d) <= 0.0 && side(c, d, a) * side(c, d, b) <= 0.0
        })
    })
}

impl CopyToDecal {
    fn made<'a>(&self, before: &State) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let mut meshes: Vec<(PartId, &Arc<Mesh>)> = vec![];
        let mut seen = BTreeSet::new();
        for id in self.parts.iter().filter(|id| seen.insert(**id)) {
            let p = d.parts.held(*id).ok_or_else(|| SohError::new(format!("there is no part {id}")))?;
            match &p.body {
                PartBody::List { mesh, .. } if part_family(p.ty) == Some(Family::MeshBase) => meshes.push((*id, mesh)),
                PartBody::State(_) => return Err(SohError::new(format!("part {id} moves, and a copy of it would stay where it is"))),
                _ => return Err(SohError::new(format!("part {id} has no faces with the ship's textures on them, which a copy could show"))),
            }
        }
        // ---- the outline in its own plane
        let mid = scale(&self.outline.iter().fold([0.0; 3], |s, p| add(&s, p)), 1.0 / self.outline.len() as f64);
        let near: Vec<Vec3> = self.outline.iter().map(|p| sub(p, &mid)).collect();
        let way = newell(&near);
        let n = unit(&way).filter(|_| length(&way) / 2.0 > 1e-4).ok_or_else(|| SohError::new("the outline goes round nothing"))?;
        // Whichever way round it was drawn, it looks out of the hull it was drawn on.
        let one = self.cut(&meshes, &mid, n)?;
        let other = self.cut(&meshes, &mid, scale(&n, -1.0))?;
        let area = |l: &[Cut<'_>]| l.iter().map(|c| twice_area3(&c.poly)).sum::<f64>();
        let (cuts, n) = if area(&one) >= area(&other) { (one, n) } else { (other, scale(&n, -1.0)) };
        if cuts.is_empty() {
            return Err(SohError::new("none of these parts has a face inside the outline that looks its way. Draw it on the parts that are selected"));
        }
        let f = Frame::new(mid, n, None).ok_or_else(|| SohError::arg("an outline without a frame"))?;
        // ---- the copy
        let bits = cuts.iter().map(|c| {
            let (pos, nrm) = (c.mesh.shape.pos.view(), c.mesh.nrm.view());
            let src: [Corner; 3] = std::array::from_fn(|k| {
                let k = c.tri * 3 + k as u32;
                Corner { pos: *pos.at(k), uv: c.mesh.uv.at(k), normal: *nrm.at(k), extra: c.mesh.trailer(k).to_vec() }
            });
            let a = decode_face_attr(c.mesh.attr(c.face))?;
            // Drawn after the hull, as every decal is.
            let opacity = a.opacity.unwrap_or(1.0).min(MARKING_OPACITY as f32);
            let attr = encode_face_attr(&FaceAttr { opacity: Some(opacity), ..a });
            let corners = c.poly.iter().rev().map(|q| field_corner(&src, &f.from(q))).collect();
            Ok(Bit { corners, n: c.n, attr, face: u64::from(c.part.0) << 32 | u64::from(c.mesh.group_of(c.face)) })
        });
        let bits = bits.collect::<Result<Vec<_>, SohError>>()?;
        let ship = Ship::new(d, before.companion(), vec![])?;
        let mesh = lifted(&bits, over_covers(&ship, &surface_of_bits(&bits), DECAL_OFFSET_FT))?;
        let mut s = Steps::begin(before);
        let ids = put_decals(&mut s, vec![(mesh, cuts[0].part)])?;
        s.note(format!("The copy is part {}; the hull is as it was.", ids[0]));
        Ok(s.finish())
    }

    /// The parts' faces that look along `n`, cut to the outline: those the outline is drawn on, and what goes on from them.
    fn cut<'d>(&self, meshes: &[(PartId, &'d Arc<Mesh>)], mid: &Vec3, n: Vec3) -> Result<Vec<Cut<'d>>, SohError> {
        let f = Frame::new(*mid, n, None).ok_or_else(|| SohError::arg("an outline without a frame"))?;
        let line: Vec<Vec3> = self.outline.iter().map(|p| f.to(p)).collect();
        let flat: Vec<Vec2> = line.iter().map(|q| [q[0], q[1]]).collect();
        if crosses_itself(&flat) {
            return Err(SohError::new("the outline crosses itself, seen from straight above. Draw it so that it goes round the area once"));
        }
        let shape = triangulate_profile(COPY, &flat)?;
        let tiles: Vec<[Vec2; 3]> = shape.tris.iter().map(|t| t.map(|i| shape.profile[i as usize])).map(|[a, b, c]| if orient(&a, &b, &c) < 0.0 { [a, c, b] } else { [a, b, c] }).collect();
        let lo = [0, 1].map(|k| flat.iter().fold(f64::INFINITY, |a, q| a.min(q[k])));
        let hi = [0, 1].map(|k| flat.iter().fold(f64::NEG_INFINITY, |a, q| a.max(q[k])));
        let mut all: Vec<Cut<'d>> = vec![];
        for (part, mesh) in meshes {
            for face in 0..mesh.faces() {
                for (tri, p, n) in tris_of(mesh, face) {
                    if dot(&n, &f.n) < 0.1 {
                        continue;
                    }
                    let local = p.map(|p| f.to(p));
                    if (0..2).any(|k| local.iter().all(|q| q[k] <= lo[k]) || local.iter().all(|q| q[k] >= hi[k])) {
                        continue;
                    }
                    for t in &tiles {
                        let mut poly = local.to_vec();
                        for k in 0..3 {
                            let (a, b) = (t[k], t[(k + 1) % 3]);
                            poly = keep(&poly, |q| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]));
                        }
                        if poly.len() > 2 && twice_area3(&poly) > 2e-7 {
                            all.push(Cut { mesh, part: *part, face, tri, n, poly });
                        }
                    }
                }
            }
        }
        // From the outline's own points on, over pieces that touch: not the deck behind, nor a wing further out.
        let around = |p: &[Vec3]| box_of(p).map_or(Box3::EVERYTHING, |b| Box3::around(&Bounds { min: b.min.map(|x| x - TOUCH_FT), max: b.max.map(|x| x + TOUCH_FT) }));
        let boxes: Vec<Box3> = all.iter().map(|c| around(&c.poly)).collect();
        let tree = BoxTree::new(boxes.iter().enumerate().map(|(i, b)| (*b, i as u32)).collect());
        let least = |q: &Vec3| all.iter().map(|c| from_polygon(q, &c.poly)).fold(f64::INFINITY, f64::min);
        let mut on = vec![false; all.len()];
        let mut todo = vec![];
        for q in &line {
            let gap = least(q);
            if gap > ROOM_FT {
                continue;
            }
            for (i, c) in all.iter().enumerate() {
                if !on[i] && from_polygon(q, &c.poly) <= gap + 1e-6 {
                    on[i] = true;
                    todo.push(i);
                }
            }
        }
        let mut near = vec![];
        while let Some(i) = todo.pop() {
            tree.meeting(&boxes[i], &mut near);
            for j in near.iter().map(|j| *j as usize) {
                if !on[j] && touch(&all[i].poly, &all[j].poly, TOUCH_FT) {
                    on[j] = true;
                    todo.push(j);
                }
            }
        }
        Ok(all.into_iter().zip(on).filter(|(_, on)| *on).map(|(c, _)| c).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::companion::Companion;
    use crate::format::build::box_faces;
    use crate::format::part_types::{DECAL, HULL};
    use crate::model::edit::{run, Edit};
    use crate::model::testing::{design, plain, said as refusal};

    fn ship() -> State {
        let part = |id, lo: Vec3, hi: Vec3| Arc::new(plain(id, HULL, 0x11, PartBody::List { mesh: box_faces(&lo, &hi), suffix: Arc::default() }));
        // Two blocks side by side, and a deck far below that looks the same way.
        State::new(design(vec![part(1, [0.0, 0.0, -1.0], [4.0, 4.0, 0.0]), part(2, [4.0, 0.0, -1.0], [8.0, 4.0, 0.0]), part(3, [0.0, 0.0, -9.0], [8.0, 4.0, -8.0])]), Arc::new(Companion::default()))
    }
    fn copy(outline: Vec<Vec3>) -> Result<State, SohError> {
        let op = CopyToDecal { parts: vec![PartId(1), PartId(2), PartId(3)], outline };
        Ok(run(&Edit::internal(Arc::new(op)), &ship(), &mut Cx::default())?.state)
    }

    /// The copy has both plates' faces inside the outline and none of the deck's, each point with the UV the hull has there.
    #[test]
    fn a_copy_shows_what_the_hull_shows_inside_the_outline() {
        // Drawn clockwise as seen from outside: that says nothing.
        let after = copy(vec![[2.0, 1.0, 0.0], [2.0, 3.0, 0.0], [6.0, 3.0, 0.0], [6.0, 1.0, 0.0]]).unwrap();
        let new: Vec<_> = after.design().parts.iter().filter(|p| p.ty == DECAL).collect();
        let [p] = new[..] else { panic!("one decal") };
        let m = p.meshes().next().unwrap();
        assert_eq!(m.groups.as_ref().map_or(m.faces() as usize, |g| g.of.iter().collect::<BTreeSet<_>>().len()), 2);
        let mut area = 0.0;
        for f in 0..m.faces() {
            for (tri, at, n) in tris_of(m, f) {
                assert!(n[2] > 0.999 && at.iter().all(|p| (p[2] - DECAL_OFFSET_FT).abs() < 1e-9));
                area += twice_area3(&at.map(|p| *p)) / 2.0;
                let left = at.iter().all(|p| p[0] <= 4.0 + 1e-9);
                for (k, p) in at.iter().enumerate() {
                    let uv = m.uv.at(tri * 3 + k as u32);
                    let there = [(p[0] - if left { 0.0 } else { 4.0 }) / 4.0, p[1] / 4.0];
                    assert!((uv[0] - there[0]).abs() < 1e-6 && (uv[1] - there[1]).abs() < 1e-6);
                }
            }
        }
        assert!((area - 8.0).abs() < 1e-6);
    }

    /// Over a decal that is there a copy goes higher than it, and beside one it stays where it was.
    #[test]
    fn a_copy_lies_over_the_decals_under_it() {
        let lies = |lo: f64| {
            let low = plain(9, DECAL, 0x11, PartBody::List { mesh: box_faces(&[lo, 1.0, 0.0], &[lo + 1.0, 3.0, 0.03]), suffix: Arc::default() });
            let mut parts: Vec<_> = ship().design().parts.iter().cloned().collect();
            parts.push(Arc::new(low));
            let on = State::new(design(parts), Arc::new(Companion::default()));
            let op = CopyToDecal { parts: vec![PartId(1)], outline: vec![[1.0, 1.0, 0.0], [2.0, 1.0, 0.0], [2.0, 3.0, 0.0], [1.0, 3.0, 0.0]] };
            let after = run(&Edit::internal(Arc::new(op)), &on, &mut Cx::default()).unwrap_or_else(|e| panic!("{}", e.message)).state;
            let p = after.design().parts.iter().last().unwrap().clone();
            let z = p.meshes().next().unwrap().shape.pos.view().at(0)[2];
            z
        };
        assert!((lies(1.5) - 0.032).abs() < 1e-6);
        assert!((lies(2.0) - 0.03).abs() < 1e-6);
    }

    #[test]
    fn an_outline_that_crosses_itself_is_refused() {
        // Its two loops aren't of one size: they would go round nothing together, which is refused before.
        assert!(refusal(copy(vec![[2.0, 1.0, 0.0], [7.0, 3.0, 0.0], [2.0, 3.5, 0.0], [6.0, 0.5, 0.0]])).contains("crosses itself"));
    }
}
