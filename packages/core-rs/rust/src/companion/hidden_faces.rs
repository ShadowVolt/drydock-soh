// SPDX-License-Identifier: MIT
//! Edit-mode hiding (companion/hidden-faces.ts): the faces of a Hull or Mesh part hidden in the app's edit mode, kept in the
//! companion by part id, each face as its corner positions. The game has no flag for a face, so the .SoH file is never
//! touched. A stored face hides the part's faces whose corners all match its own within FUZZ (the weld's distance); an edit
//! that moves one of its corners leaves it matching nothing, so the face shows again and the stored face is stale, as is
//! every stored face of a part the design no longer holds. A face cut into other triangles where it lies stays hidden
//! (face_marks.rs).

use super::given::{list, nums};
use super::surface_uv::part_ids;
use crate::geometry::rasterise::part_faces as own_faces;
use crate::build::hull::elements::{resolve_points, MeshElements};
use crate::build::hull::faces::whole_faces;
use crate::build::hull::mirror::PointLookup;
use crate::build::hull::select::{edge_resolver, resolve_faces};
use crate::build::hull::welded_view::welded_view;
use crate::companion::{Companion, IdMap};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH, WINDOW};
use crate::format::parts::PartId;
use crate::geometry::rasterise::FUZZ;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::planned::Makers;
use crate::vec3::Vec3;
use crate::wire::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

#[derive(Clone)]
pub struct StaleHiddenFacesResult {
    pub part: PartId,
    pub gone: bool,
    pub unmatched: f64,
}

/// Why `v` can't be one part's hidden faces, or null when it can: a list of faces, each a list of 3 or more points.
pub fn hidden_faces_problem(v: &Value) -> Option<String> {
    match read_hidden(v) {
        Some(_) => None,
        None => Some("the hidden faces of a part are a list of faces, each a list of 3 or more corners [x, y, z] in feet".to_owned()),
    }
}

/// A part's hidden faces, each by its corners; None when a value isn't that.
pub(super) fn read_hidden(v: &Value) -> Option<Vec<Vec<Vec3>>> {
    let face = |f: &Value| list(Some(f)).filter(|f| f.len() >= 3)?.iter().map(|p| nums(Some(p))).collect();
    list(Some(v))?.iter().map(face).collect()
}

/// Matching stored faces against a part's: each stored corner gets a slot (the first stored corner within FUZZ of it), and a
/// face is known by the sorted set of its corners' slots. A part's face whose corners don't all find a slot matches nothing.
struct Matcher {
    find: PointLookup<u32>,
    keys: Vec<Vec<u32>>,
}

fn sorted(mut slots: Vec<u32>) -> Vec<u32> {
    slots.sort_unstable();
    slots.dedup();
    slots
}

impl Matcher {
    fn new<'a>(stored: impl Iterator<Item = &'a Vec<Vec3>> + Clone) -> Matcher {
        let entries = stored.clone().flatten().enumerate().map(|(i, p)| (p.to_vec(), i as u32)).collect();
        let find = PointLookup::new(entries, FUZZ, true);
        let keys = stored.map(|f| sorted(f.iter().filter_map(|p| find.near(p).copied()).collect())).collect();
        Matcher { find, keys }
    }

    fn key_of(&self, m: &Mesh, face: u32) -> Option<Vec<u32>> {
        m.shape.pos.view().iter_of(m.corners(face)).map(|p| self.find.near(p).copied()).collect::<Option<Vec<u32>>>().map(sorted)
    }

    /// Which stored faces match a face of the mesh.
    fn matched(&self, m: &Mesh) -> Vec<bool> {
        let found: HashSet<Vec<u32>> = (0..m.faces()).filter_map(|f| self.key_of(m, f)).collect();
        self.keys.iter().map(|k| found.contains(k)).collect()
    }
}

/// Which of `stored` match a face of a part: a part without faces of its own matches none.
fn matched(m: Option<&Arc<Mesh>>, stored: &[Vec<Vec3>]) -> Vec<bool> {
    match m {
        Some(m) if !stored.is_empty() => Matcher::new(stored.iter()).matched(m),
        _ => vec![false; stored.len()],
    }
}

/// For each of the stored hidden faces, the faces of `m` it hides.
pub(super) fn faces_matched(m: &Mesh, stored: &[Vec<Vec3>]) -> Vec<Vec<u32>> {
    let mut out = vec![vec![]; stored.len()];
    if stored.is_empty() {
        return out;
    }
    let by = Matcher::new(stored.iter());
    let mut at: HashMap<&Vec<u32>, Vec<usize>> = HashMap::new();
    by.keys.iter().enumerate().for_each(|(i, k)| at.entry(k).or_default().push(i));
    for f in 0..m.faces() {
        let key = by.key_of(m, f);
        key.and_then(|k| at.get(&k)).into_iter().flatten().for_each(|i| out[*i].push(f));
    }
    out
}

/// Which of the stored hidden faces `stored` match a face of `faces`, one flag each in order: for edits that move faces between parts (build/hull/join.ts).
pub fn stored_faces_matched(faces: &Arc<Mesh>, stored: &[Vec<Vec3>]) -> Result<Vec<bool>, SohError> {
    Ok(matched(Some(faces), stored))
}

/// The faces of part `id` (its stored faces `faces`) that the companion hides, ascending.
pub fn hidden_face_indices(c: &Arc<Companion>, id: PartId, faces: &Arc<Mesh>) -> Result<Vec<u32>, SohError> {
    let Some(stored) = c.hidden_faces.get(&id).filter(|s| !s.is_empty()) else { return Ok(vec![]) };
    let m = Matcher::new(stored.iter());
    let keys: HashSet<&Vec<u32>> = m.keys.iter().collect();
    Ok((0..faces.faces()).filter(|f| m.key_of(faces, *f).is_some_and(|k| keys.contains(&k))).collect())
}

/// The stale hidden faces of the companion on `d`, by part id: every stored face of a part the design doesn't hold (`gone`), and of a held part, how many stored faces match none of its faces (`unmatched`).
pub fn stale_hidden_faces(d: &Arc<Design>, c: &Arc<Companion>) -> Result<Vec<StaleHiddenFacesResult>, SohError> {
    let mut out = vec![];
    for (id, stored) in c.hidden_faces.iter() {
        let p = d.parts.held(*id);
        let unmatched = match p {
            Some(p) => matched(own_faces(p), stored).iter().filter(|x| !**x).count(),
            None => stored.len(),
        };
        if p.is_none() || unmatched > 0 {
            out.push(StaleHiddenFacesResult { part: *id, gone: p.is_none(), unmatched: unmatched as f64 });
        }
    }
    Ok(out)
}

fn with_hidden(c: &Companion, hidden: IdMap<Vec<Vec<Vec3>>>) -> Arc<Companion> {
    Arc::new(Companion { hidden_faces: Arc::new(hidden), ..c.clone() })
}

/// The companion with the stale hidden faces of parts `parts` taken away: all of a gone part's, a held part's unmatched ones.
pub fn drop_stale_hidden_faces(c: &Arc<Companion>, d: &Arc<Design>, parts: &JsSet<String>) -> Result<Arc<Companion>, SohError> {
    let mut out: Option<IdMap<Vec<Vec<Vec3>>>> = None;
    for id in part_ids(parts) {
        let Some(stored) = c.hidden_faces.get(&id) else { continue };
        let fit = matched(d.parts.held(id).and_then(|p| own_faces(p)), stored);
        if fit.iter().all(|x| *x) {
            continue;
        }
        let kept: Vec<Vec<Vec3>> = stored.iter().zip(&fit).filter(|(_, x)| **x).map(|(f, _)| f.clone()).collect();
        let out = out.get_or_insert_with(|| (*c.hidden_faces).clone());
        if kept.is_empty() {
            out.remove(&id);
        } else {
            out.insert(id, kept);
        }
    }
    Ok(out.map_or_else(|| c.clone(), |h| with_hidden(c, h)))
}

/// hideFaces: adds `faces` (each a face of part `part` as its corners) to the part's hidden faces, leaving out those already there.
pub fn hide_faces(c: &Arc<Companion>, d: &Arc<Design>, part: PartId, faces: &[Vec<Vec3>]) -> Result<Arc<Companion>, SohError> {
    let p = d.parts.held(part).filter(|p| matches!(p.ty, HULL | MESH | WINDOW)).ok_or_else(|| SohError::new(format!("there is no Hull, Mesh, or Window part {part} to hide faces of")))?;
    if let Some(bad) = matched(own_faces(p), faces).iter().position(|x| !x) {
        return Err(SohError::new(format!("face {bad} given isn't a face of part {part}: its corners match none of the part's faces")));
    }
    let old = c.hidden_faces.get(&part).map_or(&[][..], |f| f);
    // A face given is new unless its corners fall on a stored face's, or on one given before it (as the matcher keys them).
    let both = Matcher::new(old.iter().chain(faces));
    let mut seen: HashSet<&Vec<u32>> = both.keys[..old.len()].iter().collect();
    let add: Vec<Vec<Vec3>> = faces.iter().zip(&both.keys[old.len()..]).filter(|(_, k)| seen.insert(k)).map(|(f, _)| f.clone()).collect();
    if add.is_empty() {
        return Ok(c.clone());
    }
    let mut hidden = (*c.hidden_faces).clone();
    hidden.entry(part).or_default().extend(add);
    Ok(with_hidden(c, hidden))
}

/// showFaces: takes every hidden face of part `part` away (any key, so a stale one can go too).
pub fn show_faces(c: &Arc<Companion>, part: PartId) -> Arc<Companion> {
    if !c.hidden_faces.contains_key(&part) {
        return c.clone();
    }
    let mut hidden = (*c.hidden_faces).clone();
    hidden.remove(&part);
    with_hidden(c, hidden)
}

/// The faces of `faces` (one Hull or Mesh part's) that `sel` reaches, ascending, as Blender hides them: points give every face using one, edges every face using one, faces themselves; each with the rest of what the user sees as one face (`whole_faces`).
pub fn faces_of_elements(faces: &Arc<Mesh>, sel: &MeshElements, what: &str) -> Result<Vec<u32>, SohError> {
    let v = welded_view(faces);
    let m = &v.m;
    let mut out = BTreeSet::new();
    match sel {
        MeshElements::FaceSelector(sel) => out.extend(resolve_faces(m, faces, sel, what)?.iter().copied()),
        MeshElements::Points { .. } => {
            let ids: HashSet<u32> = resolve_points(m, faces, sel, what)?.into_iter().collect();
            out.extend(m.tris.iter().filter(|t| t.v.iter().any(|id| ids.contains(id))).map(|t| t.face));
        }
        MeshElements::Edges { edges } => {
            let pairs: JsMap<u32, u32> = v.pairs.iter().map(|(a, b)| (*a, *b)).collect();
            let side = |a: u32, b: u32| (a.min(b), a.max(b));
            let resolver = edge_resolver(m, Some(&pairs));
            let keys = edges.iter().map(|e| resolver.edge(e, what).map(|[a, b]| side(a, b))).collect::<Result<HashSet<_>, _>>()?;
            let uses = |v: &[u32; 3]| [side(v[0], v[1]), side(v[1], v[2]), side(v[2], v[0])].iter().any(|k| keys.contains(k));
            out.extend(m.tris.iter().filter(|t| uses(&t.v)).map(|t| t.face));
        }
    }
    Ok(whole_faces(faces, &out.into_iter().collect::<Vec<u32>>()))
}
