// SPDX-License-Identifier: MIT
//! Bevel on a finished mesh, first version: single edges and chains of edges, round or chamfered. Each face beside a
//! bevelled edge is cut back by a line `width` from the edge in its own plane, so it stays flat; a strip joins the two
//! cut lines. Nothing here is ported from the game. Units are feet.
//!
//! The game's designer has no bevel; this follows the usual modeling tools' rule (Blender's bevel, width measured as
//! an offset inside each face). A "face" here is a whole flat region: every triangle of the same attributes in the same
//! plane, reached across edges, since a flat face is often several triangles (a loft cap's fan, push-pull's Delaunay
//! patches). Each region the bevel changes gets a new outline, cut back by the bevel; of its triangles only those the cut
//! reaches (or that use a corner the cut takes away) are made again, the rest kept as they were, so a lofted column
//! keeps its quads and a big part costs little. The triangles made again are grouped into patches joined by edges whose
//! corners carry the same UV, normal and trailer (push-pull's rule), so no new triangle mixes the data of two sides of a
//! UV seam or a glow edge; each patch is cut to the new outline and triangulated afresh, its corners inside kept unless
//! they carry nothing (push-pull's carries_nothing), and grown by the triangles beside it where that leaves a sliver.
//! Where a concave edge's cut adds to a face (a cove), the patch where the cut's run starts takes all the added area,
//! and the other patches close along the old outline, so filling the corner mixes nothing either.
//! New corners take their UV, normal and trailer from the patch's old triangles at that point; a cove's fill, outside
//! them, carries on the map of the triangle where its run starts. A span's strip takes each section's trailer from the
//! face beside that section, cut where a face has a seam at a corner inside the span.
//!
//! A flat face of several triangles that the mesh names as one lies whole in one region, and is cut by its outline: its new
//! outline is traced as a patch's is, then cut into triangles again as one face (hull/recut.rs), without points inside but on
//! its hidden lines. Loose triangles go in patches as above. Where a patch is left with a sliver the bevel is tried again with
//! every patch in a flat face cut by its outline, thin triangles judged at the end by the face they lie in, then with thin
//! triangles in the patches, and last by the triangles alone, as if none were named one face (checks.rs, make).
//!
//! A face may have holes: each loop of its outline is cut back by the bevelled edges on it, the others stay as they are, and the
//! edges bevelled may be on the outer loop, on a hole's, or on both.
//!
//! The face beside a bevelled edge also takes in the nearly flat triangles next to it (soften: within SOFT_DEG of it,
//! as down a finely sectioned loft's column), so its cut can run on past them. Such a face is measured in its own flat
//! part's plane, but each flat part of it is cut on its own, the cut getting a corner on every edge between two parts
//! it crosses, so the surface keeps its shape; parts are made again as one only where the cut would leave a sliver
//! between them. A bevel the grown faces can't build is built with the flat faces alone where they can (make).
//!
//! The strip. Each bevelled edge gets a profile in the plane square to it: arc_section (round) or a straight line
//! (chamfer) from the point `width` into one face to the point `width` into the other, leaving each face along it.
//! The strip is that profile swept along the edge and cut at each end by an end plane: at a lone end, the plane of
//! the face between the two (the end points then slide along that face's edges, the end vertex's next edges in each
//! face, on past corners that lie on a straight run of the edge, such as a loop cut's); at a vertex where exactly two
//! bevelled edges meet (a chain), the miter plane on the angle's bisector, where the offset lines of the faces between
//! the two edges meet. Edges in line on the same two faces (split by a loop cut's corner, say) are one span, the strip
//! running straight on past the corner between them. A chain corner is taken where both strips' end sections meet the
//! faces at the same points. Where they don't, at a corner of three faces, each strip ends on the plain third edge
//! where its own face's cut line meets it, on the plane through its two end points nearest square to it, and a patch
//! fills the notch between the two ends; the face whose point is nearer the corner keeps the piece of the plain edge
//! out to the other point. Where that patch would be a sliver (next faces that lean almost alike, as on a tapered
//! loft), both strips end on one point of the plain edge halfway between, on one section, as at a miter (Blender's
//! bevel does the same). Where plain faces lie between the two edges' faces (a fan: a sharply bent quad of a loft
//! between unlike sections is two faces), each strip ends on its own face's cut line where it meets the plain edge
//! next to that face, each plain edge between gets a point too, each plain face loses the corner piece between its two
//! points, in its own plane, and a patch fills from the top face's new corner down to that chain of points; so every
//! face stays flat. Only where that patch (or a face beside it) would be a sliver, the strips' own ends under 6 mm
//! apart, do both end on one point halfway between, which the faces round the corner take for theirs: a move of under
//! 3 mm (FAN_MERGE_FT). Where three bevelled edges meet at a corner of three faces,
//! each strip ends on the plane through the two faces' new corners (where their cut lines meet) nearest square to it,
//! and a corner patch closes the three ends (corner_patches). Corners of four or more bevelled edges, of three beside a
//! plain one, chain corners whose faces don't lead from one edge to the other, and a lone end at an inner corner are
//! refused, but where every other way was: then a patch closes a corner of any number of them (Joint::ring), its top where a ball
//! through the strips' ends would have it; a strip ends on the rim of an open mesh (rim_end); and where a crease goes on past the
//! last edge it ends square across it, closed by a flat face.
//!
//! A lone end at a corner of four faces or more ends on the plane of the two plain edges beside the bevelled one, closed by a
//! flat face; the other faces there keep their shape. When that is right, and what it refuses: bevel/ENDS.md.
//!
//! Where all of this is refused, the edges are beveled without the odd one at each inner corner, and where that is refused too,
//! over whatever surface lies beside them (bevel/over.rs), but not round a corner where three or more of them meet: there every
//! strip would run out to a point. What builds the first way never comes to the others. A bevel that would leave the surface folded
//! counts as refused, whichever way it was made (bevel/sound.rs). Where the edges can't be made as one, each group of them that
//! hangs together goes its own way, narrower or without some of its edges where it must (bevel/apart.rs).
//!
//! This file is the bevel's front: bevel_mesh, bevel_as and bevel_faces. The work is in bevel/: select.rs chooses the
//! edges (by name, or by angle within a box); plan.rs works out what doesn't depend on the width (the faces, spans,
//! joints and fan corners); strips.rs builds at one width (the strips and their ends), cutting the faces back with
//! cut.rs and closing corners with corners.rs; checks.rs holds the hints, each found by building; common.rs what they
//! all share.

pub(crate) mod apart;
#[cfg(test)]
mod apart_cases;
pub mod checks;
pub mod common;
pub mod corners;
pub mod cut;
#[cfg(test)]
mod ends_cases;
mod needles;
pub(crate) mod over;
#[cfg(test)]
mod over_cases;
pub mod plan;
pub mod select;
pub(crate) mod sound;
pub mod strips;

pub use crate::build::hull::bevel::common::{BevelOptions, MAX_BEVEL_SEGMENTS};
pub use crate::build::hull::bevel::select::{EdgeSelector, check_edge_selector, select_edges};

use crate::build::hull::bevel::apart::{Apart, Narrowed, by_groups};
use crate::build::hull::bevel::checks::{BevelWithInfo, Made, EVEN_UP_TO, bevel_if_it_fits, bevel_with, budget_hint, corner_hint, fewer_edges, most_added, widest_even};
use crate::build::hull::bevel::common::{BevelOptionsResult, bevel_options, checked};
use crate::build::hull::bevel::over::{Crisp, CrispWhy, Over, Unfit, crisp_text, over_surface, unfit_for, without_odd};
use crate::build::hull::frames::point_text as at;
use crate::build::hull::kernel::{HullMesh, mesh_faces, to_mesh};
use crate::build::hull::push_pull::{metres, metres_below};
use crate::build::hull::refusal::{Caught, Stop};
use crate::build::hull::surface_walk::key_of;
use crate::checks::triangle_budget::{max_shape_triangles, over_budget, triangles as triangles_text};
use crate::format::errors::SohError;
use crate::js::jsnum::{to_js_string, to_locale_en_us};
use crate::js::map::JsMap;
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

/// `m` with `edges` (pairs of welded corner ids) bevelled: each face beside an edge cut back `opts.width` in its own
/// plane, and a strip, round (arc_section's sections) or chamfered (one flat band), between the cut lines, sharing their
/// points. Edges meeting end to end at a corner of exactly two bevelled edges are chained: the strip turns there with
/// its section on the miter plane, the angle's bisector; where they run on in line, on the same two faces, they are one
/// span (straight_spans), with no section at the corner between them. Triangles the cut doesn't reach are kept as they
/// were (same entries, same source faces), even in a face it cuts back; new triangles come after them, none mixing UV,
/// normal or trailer across a seam.
///
/// Normals: a round strip's corners are lit by the strip's own surface (the arc's tangent crossed with the edge),
/// except at its borders, which take the faces' own normals there, so a round bevel shades into its faces; across a
/// chain corner turning less than SMOOTH_CREASE_DEG, the two strips' normals are averaged. A chamfer is lit flat.
///
/// The face beside a bevelled edge runs on over triangles within SOFT_DEG of it (a fine loft's column), so the cut can
/// pass their edges: it gets a corner on each one it crosses. Beside such a face a cut comes to rest on a corner it
/// would pass so closely as to leave a sliver (so the width may be up to 9 mm off there).
///
/// Refused, with `what` first: an edge on an open rim, or whose faces bend less than 1 degree; the corners named at the
/// top of this file; a lone end at an inner corner, where the end face runs on into the face
/// beside the edge, in a face not flat there, or at a corner of four faces or more that leaves no room for the face that closes it; a face whose outline meets itself in a corner, as where a hole touches its outer edge; a cove that
/// would fill its corner across two parts of a face with different texture or glow, where the cut's run doesn't go
/// round the old outline; a width that would pass the far end of an adjoining face, cross another cut line or run into a hole of the face; and a
/// bevel that leaves a piece under the sliver line, or turns a triangle over against a corner's normal. Each refusal
/// carries a hint found by building with it (checks.rs), shown rounded the safe way.
pub fn bevel_mesh(m: &Arc<HullMesh>, edges: &[[u32; 2]], opts: &BevelOptions, what: &str, info: Option<&mut BevelWithInfo>) -> Result<HullMesh, Stop> {
    hinted(m, edges, &checked(opts, what)?, what, info)
}

/// bevel_with, a corner's refusal with its hint.
fn hinted(m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &BevelOptionsResult, what: &str, info: Option<&mut BevelWithInfo>) -> Result<HullMesh, Stop> {
    match bevel_with(m, edges, o, what, info) {
        Err(Stop::Caught(c)) => match *c {
            Caught::Corner { said, v } => Err(SohError::new(format!("{}; {}", said.message, corner_hint(m, edges, o, v, what)?)).into()),
            c => Err(c.into()),
        },
        r => r,
    }
}

/// Why these edges are refused, None where they aren't.
fn refused_by(m: &Arc<HullMesh>, edges: &[[u32; 2]], o: &BevelOptionsResult, what: &str) -> Option<SohError> {
    hinted(m, edges, o, what, None).err().map(SohError::from)
}

/// How many times MAX_SHAPE_TRIANGLES a bevel may at most add, counted before building (most_added), for it to be tried.
///.
const TRY_UP_TO: f64 = 4.0;

/// What bevel_as made: the faces, how many edges were bevelled, the segment count used (1 for a chamfer), and the triangles added.
#[derive(Clone)]
pub struct Bevelled {
    pub faces: Arc<Mesh>,
    pub edges: u32,
    pub segments: f64,
    pub added: f64,
    /// Whether it was made over the surface beside the edges (bevel/over.rs).
    pub(crate) over: bool,
    /// The width: the one asked for, or where it is narrower all along, that.
    pub width: f64,
    /// How many of the edges were made over the surface where others weren't.
    pub(crate) some_over: u32,
    /// The edges that were made narrower, or in fewer segments, than asked for.
    pub(crate) narrowed: Vec<Narrowed>,
    /// The narrowest a strip gets, and where, if that is less than the width asked for.
    pub(crate) least: Option<(f64, Vec3)>,
    /// Where a strip narrows, a width it can have all the way, if one is known.
    pub(crate) even: Option<f64>,
    /// The edges asked for that stay crisp.
    pub(crate) crisp: Vec<Crisp>,
}

impl Bevelled {
    /// How it was made, where not as every bevel is, where it is narrower than asked for, and the edges it leaves crisp, for the user.
    pub(crate) fn note(&self) -> Option<String> {
        let how = self.over.then(|| "the flat faces beside the edges had no room for it, so it was made over the surface beside them".to_owned());
        let how = how.or_else(|| (self.some_over > 0).then(|| format!("{} made over the surface beside them, where the flat faces had no room", if self.some_over == 1 { "1 edge was".to_owned() } else { format!("{} edges were", self.some_over) })));
        let least = self.least.map(|(ft, p)| format!("it narrows to {} near {}", metres(ft, None), at(&p)));
        let even = self.even.map(|ft| format!("{} fits all the way", metres(ft, None)));
        let said: Vec<String> = [how, narrowed_text(&self.narrowed, self.edges), least, even, crisp_text(&self.crisp)].into_iter().flatten().collect();
        (!said.is_empty()).then(|| said.join("; "))
    }
}

/// The edges made narrower, or in fewer segments, in words, the first few by place; None where there are none.
fn narrowed_text(l: &[Narrowed], edges: u32) -> Option<String> {
    const SHOWN: usize = 4;
    let one = |x: &Narrowed| {
        let which = if x.edges == edges { "the bevel is".to_owned() } else if x.edges == 1 { "1 edge is".to_owned() } else { format!("{} edges are", x.edges) };
        match x.segments {
            Some(n) => format!("{which} in {} segments, as more would leave slivers at {}", to_js_string(n), at(&x.at)),
            None => format!("{which} {} wide, as there is no room for more at {}", metres(x.ft, None), at(&x.at)),
        }
    };
    let mut said: Vec<String> = l.iter().take(SHOWN).map(one).collect();
    if l.len() > SHOWN {
        said.push(format!("{} more places are narrower or in fewer segments", l.len() - SHOWN));
    }
    (!said.is_empty()).then(|| said.join("; "))
}

/// `faces` (one part's mesh) with the edges `sel` picks bevelled, as bevel_mesh does with `opts`; faces it doesn't reach
/// come back as they were. `others` (0 when left out) is how many triangles the rest of the design has. The bevel is
/// built and what it makes counted: past MAX_SHAPE_TRIANGLES in all it is refused, giving what it adds and the room there
/// is, and what to change (budget_hint): fewer segments that fit, the triangles to take off the rest of the design, or
/// fewer edges, each checked by building. Before building, a bevel whose count at most (most_added) is more than
/// TRY_UP_TO times MAX_SHAPE_TRIANGLES is refused unbuilt, naming the edges that fit (fewer_edges) and the segment count
/// it counted with. Refused, with `what` first, as select_edges and bevel_mesh refuse.
///
/// Where bevel_mesh refuses the edges, they are tried without the odd one at each inner corner, then over the surface
/// (bevel/over.rs), then group by group (bevel/apart.rs). Bevelled.crisp has what stays crisp then. Where none of that builds, the refusal is bevel_mesh's for the
/// edges without the odd ones, which names a width that fits where there is one, and that width builds with all of them.
pub fn bevel_as(faces: &Arc<Mesh>, sel: &EdgeSelector, opts: &BevelOptions, what: &str, others: Option<f64>) -> Result<Bevelled, Stop> {
    let others = others.unwrap_or(0.0);
    let o = checked(opts, what)?;
    let m = Arc::new(to_mesh(faces));
    let ids = select_edges(&m, sel, what)?;
    let mut once = JsMap::new();
    for e in &ids {
        once.set(key_of(e[0], e[1]), *e);
    }
    let edges = once.len() as u32;
    let now = m.tris.len() as f64;
    let made = |opts: &BevelOptions, list: &[[u32; 2]]| -> Result<Made, Stop> {
        let mut info = BevelWithInfo::default();
        let out = mesh_faces(&bevel_mesh(&m, list, opts, what, Some(&mut info))?, Some(faces), Some(what))?;
        let tris = out.corners_len() as u32 / 3;
        Ok(Made { faces: out, segments: info.segments, tris, least: info.least })
    };
    let named = matches!(sel, EdgeSelector::Edges { .. });
    let fewer = |unbuilt: bool| fewer_edges(&m, &ids, named, &o, opts, &mut |p, l| made(p, l), now, others, unbuilt);
    let most = most_added(&m, &ids, &o);
    if most.tris > TRY_UP_TO * max_shape_triangles() {
        let mut ways: Vec<String> = fewer(true)?.into_iter().collect();
        if o.round && most.segments > 1.0 {
            ways.push(format!("round them in fewer than the {} segments it counted with", to_js_string(most.segments)));
        }
        let list = if ways.is_empty() { String::new() } else { format!("; {}", ways.join(", or ")) };
        return Err(SohError::new(format!(
            "{what}: the bevel of {} could add up to {}, more than four times Drydock's safety limit of {} triangles, so it isn't built{list}",
            if edges == 1 { "1 edge".to_string() } else { format!("{edges} edges") },
            triangles_text(most.tris),
            to_locale_en_us(max_shape_triangles(), 0, 3)
        ))
        .into());
    }
    // A refusal's advice takes many tries, so it is looked for only where no other way builds either.
    let fits = |list: &[[u32; 2]]| -> Result<Option<Made>, Stop> {
        let mut info = BevelWithInfo::default();
        let Some(out) = bevel_if_it_fits(&m, list, &o, what, &mut info)? else { return Ok(None) };
        let out = mesh_faces(&out, Some(faces), Some(what))?;
        let tris = out.corners_len() as u32 / 3;
        Ok(Some(Made { faces: out, segments: info.segments, tris, least: info.least }))
    };
    // The refusal of the edges but for the odd ones at inner corners, which stay crisp whatever the width: it tells of the width.
    let refusal = |unfit: Option<Unfit>| -> Stop {
        let list = without_odd(&m, &ids).map_or_else(|| ids.clone(), |x| x.0);
        // As the last way tells it, with corners of more edges and ends anywhere: what they don't stop is no reason to give.
        let last = BevelOptionsResult { more: true, ..o.clone() };
        let e = refused_by(&m, &list, &last, what).unwrap_or_else(|| SohError::new(format!("{what}: these edges can't be beveled")));
        match unfit {
            Some(Unfit::Corner(p)) => SohError { message: format!("{}; over the surface beside the edges it can't be made either, as three or more of them meet at {}", e.message, at(&p)), ..e }.into(),
            _ => e.into(),
        }
    };
    // Where the strip over the surface narrows, a width that fits all the way: the widest with the flat faces beside the edges, or
    // that of the narrowest place, if it is the greater of the two and builds.
    let even = |x: &Over| -> Option<f64> {
        if x.least.is_none() && x.crisp.iter().all(|c| c.why != CrispWhy::NoRoom) {
            return None;
        }
        let flat = widest_even(&m, &without_odd(&m, &ids).map_or_else(|| ids.clone(), |x| x.0), &o, what);
        let least = x.least.map(|l| metres_below(l.0).1).filter(|w| m.tris.len() <= EVEN_UP_TO && flat.is_none_or(|f| f < *w));
        let whole = |x: Over| x.least.is_none() && x.crisp.iter().all(|c| c.why == CrispWhy::InnerCorner);
        least.filter(|w| over_surface(faces, &ids, &BevelOptionsResult { width: *w, ..o.clone() }, what).is_ok_and(whole)).or(flat)
    };
    let in_parts = |x: Apart| -> Result<Bevelled, Stop> {
        let tris = x.faces.corners_len() as f64 / 3.0;
        if others + tris > max_shape_triangles() {
            return Err(over_budget(what, &format!("the bevel would leave the design with {}", triangles_text(others + tris)), Some("; round the edges in fewer segments, or bevel fewer of them"), None).into());
        }
        let width = match &x.narrowed[..] {
            [n] if n.edges == x.edges => n.ft,
            _ => o.width,
        };
        let over = x.over == x.edges;
        Ok(Bevelled { faces: x.faces, edges: x.edges, segments: x.segments, added: tris - now, over, width, some_over: if over { 0 } else { x.over }, narrowed: x.narrowed, least: x.least, even: None, crisp: x.crisp })
    };
    let r = match fits(&ids)? {
        Some(r) => r,
        None => {
            let without = without_odd(&m, &ids).and_then(|(rest, crisp)| Some((fits(&rest).ok()??, rest.len() as u32, crisp)));
            let (r, edges, over, even, crisp) = match without {
                Some((r, edges, crisp)) => (r, edges, false, None, crisp),
                None => {
                    let unfit = unfit_for(&m, &ids, o.width);
                    match if unfit.is_none() { over_surface(faces, &ids, &o, what).ok() } else { None } {
                        Some(x) => {
                            let even = even(&x);
                            (Made { tris: x.faces.corners_len() as u32 / 3, segments: x.segments, faces: x.faces, least: x.least }, x.edges, true, even, x.crisp)
                        }
                        None => {
                            let Some(x) = by_groups(faces, &m, &ids, &o, what)? else { return Err(refusal(unfit)) };
                            return in_parts(x);
                        }
                    }
                }
            };
            let tris = f64::from(r.tris);
            if others + tris > max_shape_triangles() {
                return Err(over_budget(what, &format!("the bevel would leave the design with {}", triangles_text(others + tris)), Some("; round the edges in fewer segments, or bevel fewer of them"), None).into());
            }
            return Ok(Bevelled { faces: r.faces, edges, segments: r.segments, added: tris - now, over, width: o.width, some_over: 0, narrowed: vec![], least: r.least, even, crisp });
        }
    };
    let tris = f64::from(r.tris);
    if others + tris > max_shape_triangles() {
        let whose = if others != 0.0 { "the design" } else { "the faces" };
        let hint = budget_hint(&mut |p| Ok(made(p, &ids)?.tris), opts, &o, &r, now, others, &mut || fewer(false))?;
        return Err(over_budget(what, &format!("the bevel would leave {whose} with {}", triangles_text(others + tris)), Some(&format!("; {}", hint.text)), hint.suggest.as_ref()).into());
    }
    Ok(Bevelled { faces: r.faces, edges, segments: r.segments, added: tris - now, over: false, width: o.width, some_over: 0, narrowed: vec![], least: r.least, even: None, crisp: vec![] })
}

/// `faces` (one part's mesh) with the edges `edges` picks bevelled (see EdgeSelector), as bevel_mesh does with `opts`
/// ({ width, segments?, profile? }); faces it doesn't reach come back as they were. `what` begins each refusal.
pub fn bevel_faces(faces: &Arc<Mesh>, edges: &EdgeSelector, opts: &BevelOptions, what: &str) -> Result<Arc<Mesh>, Stop> {
    Ok(bevel_as(faces, edges, opts, what, None)?.faces)
}

/// The options checked, for an edit made ahead of running: bevel_mesh's own check (names, width, segments, profile).
pub fn check_bevel_options(opts: &Value, what: &str) -> Result<(), SohError> {
    bevel_options(opts, what).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::hull::faces::{faces_of, tests::joined};
    use crate::build::hull::kernel::{faces_from_corners, signed_volume, Corner, Poly};
    use crate::build::hull::select::EdgeRef;
    use crate::build::hull::slice::{slice_faces, Plane, SliceOptions};
    use crate::build::hull::welded_view::welded_view;
    use crate::format::build::box_faces;
    use crate::mesh::MeshBuilder;
    use crate::vec3::{newell, unit_recip, Vec3};

    #[test]
    fn a_face_stored_as_a_fan_stays_one_face_without_its_inner_point() {
        // A box 4 by 4 by 2 whose top is a fan about a point near the bevelled edge.
        let (a, b, c, d) = ([0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 4.0, 0.0], [0.0, 4.0, 0.0]);
        let up = |p: Vec3| [p[0], p[1], 2.0];
        let (e, f, g, h, mid) = (up(a), up(b), up(c), up(d), [1.0, 0.3, 2.0]);
        let sides = [vec![d, c, b, a], vec![a, b, f, e], vec![b, c, g, f], vec![c, d, h, g], vec![d, a, e, h]];
        let top = [vec![e, f, mid], vec![f, g, mid], vec![g, h, mid], vec![h, e, mid]];
        let poly = |ps: &Vec<Vec3>| {
            let normal = unit_recip(&newell(ps));
            Poly { corners: ps.iter().map(|p| Corner { pos: *p, uv: [p[0] / 4.0, p[1] / 4.0], normal, extra: vec![0] }).collect(), attr: vec![0] }
        };
        let loose = faces_from_corners(&sides.iter().chain(&top).map(poly).collect::<Vec<_>>(), "test").unwrap();
        let faces = joined(&loose, &[5, 6, 7, 8]);
        let edge = EdgeSelector::SharperThanDeg { sharper_than_deg: 45.0, within: Some([e, f]) };
        let opts = BevelOptions { width: 0.5, segments: None, profile: Some(common::BevelOptionsProfile::Chamfer) };
        let made = bevel_as(&faces, &edge, &opts, "test", None).ok().unwrap();
        let v = welded_view(&made.faces);
        // The top, the chamfer, the front and the back, the bottom, and two ends of five corners.
        let mut corners: Vec<usize> = faces_of(v).all.iter().map(|f| f.loops[0].len()).collect();
        corners.sort_unstable();
        assert_eq!((made.edges, corners), (1, vec![4, 4, 4, 4, 4, 5, 5]));
        assert_eq!(v.m.tris.len(), 16);
        assert!((signed_volume(&made.faces) - 31.5).abs() < 1e-9);
    }

    #[test]
    fn every_side_of_a_box_is_one_face_after_a_chamfer_of_any_edge() {
        let (lo, hi) = ([0.0; 3], [4.0, 3.0, 2.0]);
        let quads = box_faces(&lo, &hi);
        // The same box of loose triangles, two of which are a side to the user as well.
        let mut b = MeshBuilder::new(12, 12);
        for t in 0..12 {
            (t * 3..t * 3 + 3).for_each(|c| b.corner(*quads.shape.pos.view().at(c), *quads.nrm.view().at(c), quads.uv.at(c), quads.trailer(c)));
            b.face(1, &[0], &[], None);
        }
        let opts = BevelOptions { width: 0.5, segments: None, profile: Some(common::BevelOptionsProfile::Chamfer) };
        for m in [quads.clone(), b.finish(None)] {
            for (k, i) in (0..3).flat_map(|k| (0..4).map(move |i| (k, i))) {
                let mut a = [lo[0], lo[1], lo[2]];
                for (j, bit) in [((k + 1) % 3, 1), ((k + 2) % 3, 2)] {
                    a[j] = if i & bit == 0 { lo[j] } else { hi[j] };
                }
                let mut b = a;
                b[k] = hi[k];
                let made = bevel_faces(&m, &EdgeSelector::Edges { edges: vec![EdgeRef::AB { a, b }] }, &opts, "test").map_err(SohError::from).unwrap();
                let all = &faces_of(welded_view(&made)).all;
                let mut corners: Vec<usize> = all.iter().map(|f| f.loops[0].len()).collect();
                corners.sort_unstable();
                assert_eq!(corners, [4, 4, 4, 4, 4, 5, 5], "the edge from {a:?} to {b:?}");
                // The two ends made again are lit as they lie, straight along the edge.
                for f in all.iter().filter(|f| f.loops[0].len() == 5).flat_map(|f| &f.stored) {
                    assert!(made.corners(*f).all(|c| (made.nrm.view().at(c)[k].abs() - 1.0).abs() < 1e-6));
                }
            }
        }
    }

    /// A plate 4 by 4 and 2 thick with a window 2 by 2 through it, its top and bottom one face each; its top's outer corners and
    /// the window's.
    fn windowed() -> (Arc<Mesh>, [Vec3; 4], [Vec3; 4]) {
        let ring = |r: f64, z: f64| [[-r, -r, z], [r, -r, z], [r, r, z], [-r, r, z]];
        let (a, b, c, d) = (ring(2.0, 0.0), ring(2.0, 2.0), ring(1.0, 0.0), ring(1.0, 2.0));
        let poly = |ps: [Vec3; 4]| {
            let normal = unit_recip(&newell(&ps));
            Poly { corners: ps.map(|pos| Corner { pos, uv: [0.0; 2], normal, extra: vec![0] }).to_vec(), attr: vec![0] }
        };
        let polys: Vec<Poly> = (0..4).map(|k| (k, (k + 1) % 4)).flat_map(|(k, l)| {
            [[a[k], a[l], b[l], b[k]], [c[l], c[k], d[k], d[l]], [b[k], b[l], d[l], d[k]], [a[l], a[k], c[k], c[l]]].map(poly)
        }).collect();
        let m = faces_from_corners(&polys, "test").unwrap();
        (joined(&joined(&m, &[2, 6, 10, 14]), &[3, 7, 11, 15]), b, d)
    }

    fn chamfered(m: &Arc<Mesh>, rim: &[Vec3; 4], width: f64) -> Result<Arc<Mesh>, SohError> {
        let edges = (0..4).map(|k| EdgeRef::AB { a: rim[k], b: rim[(k + 1) % 4] }).collect();
        let opts = BevelOptions { width, segments: None, profile: Some(common::BevelOptionsProfile::Chamfer) };
        bevel_faces(m, &EdgeSelector::Edges { edges }, &opts, "test").map_err(SohError::from)
    }

    /// The corners of each loop of each face with a hole.
    fn holed(m: &Arc<Mesh>) -> Vec<Vec<usize>> {
        faces_of(welded_view(m)).all.iter().filter(|f| f.loops.len() > 1).map(|f| f.loops.iter().map(Vec::len).collect()).collect()
    }

    #[test]
    fn a_plate_with_a_window_is_bevelled_at_either_rim() {
        let (m, outer, window) = windowed();
        // What a chamfer takes of the outer rim: a slab of the plate's size less a frustum. At the window's, the other way round.
        let frustum = |a: f64, b: f64| 0.25 / 3.0 * (a * a + b * b + a * b);
        for (rim, less) in [(outer, 0.25 * 16.0 - frustum(4.0, 3.5)), (window, frustum(2.0, 2.5) - 0.25 * 4.0)] {
            let made = chamfered(&m, &rim, 0.25).unwrap();
            assert_eq!(holed(&made), [[4, 4], [4, 4]]);
            assert_eq!(faces_of(welded_view(&made)).all.len(), 14);
            assert!((signed_volume(&made) - (24.0 - less)).abs() < 1e-9);
        }
        // 1 ft from one to the other: wider, each is as wide as there is room for; and far wider, refused with that width.
        for (rim, other) in [(outer, "the edge of the hole at"), (window, "the outer edge of the face at")] {
            assert_eq!(holed(&chamfered(&m, &rim, 1.5).unwrap()), [[4, 4], [4, 4]]);
            let said = chamfered(&m, &rim, 25.0).err().unwrap().message;
            assert!(said.contains("the widest that fits is"), "{said}");
            let opts = common::BevelOptions { width: 1.5, segments: None, profile: Some(common::BevelOptionsProfile::Chamfer) };
            let h = Arc::new(to_mesh(&m));
            let ids = select_edges(&h, &EdgeSelector::Edges { edges: (0..4).map(|k| EdgeRef::AB { a: rim[k], b: rim[(k + 1) % 4] }).collect() }, "test").unwrap();
            let said = bevel_mesh(&h, &ids, &opts, "test", None).map_err(SohError::from).err().unwrap().message;
            assert!(said.contains(other) && said.contains("the widest that fits is"), "{said}");
        }
    }

    #[test]
    fn a_sliced_tubes_cap_is_bevelled() {
        let (m, ..) = windowed();
        let cut = slice_faces(&m, &Plane { point: [0.0, 0.0, 1.0], normal: [0.0, 0.0, 1.0] }, &SliceOptions::default()).ok().unwrap().faces;
        let rim = [[-2.0, -2.0, 1.0], [2.0, -2.0, 1.0], [2.0, 2.0, 1.0], [-2.0, 2.0, 1.0]];
        let made = chamfered(&cut, &rim, 0.25).unwrap();
        assert_eq!(holed(&made), [[4, 4], [4, 4]]);
    }
}
