// SPDX-License-Identifier: MIT
//! Join and Separate for Hull and Mesh parts, as Blender's Join (Ctrl+J, into the active object, which keeps its data and
//! settings) and Separate (P: Selection, By Loose Parts). The parts of a design share one frame and one palette, so faces
//! move between parts with every byte kept: positions, normals, UVs, attributes and trailers. No DOM, Node or Electron
//! APIs.
//!
//! Why both give a note on the hull volume: the game measures a hull by one silhouette per Hull part
//! (AuScHull::HullVolumeVoxels, OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:9870-9962), each built from three
//! outlines (AuScSilhouette3d::Build, OpenShoresMain@ae5f268 src/lib/math/auscsilhouette.cpp:21-75; its Volume from line
//! 151), and counts the least of the summed silhouettes, the voxels and the box (AuScParts::HullVolume,
//! OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:5255-5288). Moving faces between Hull parts changes which
//! outlines are summed, so the count can change whether or not the parts overlap.

use crate::build::hull::edits::editable_part_state;
use crate::build::hull::elements::{MeshElements, resolve_points};
use crate::build::hull::faces::{Face, faces_of};
use crate::build::hull::mirror::PointLookup;
use crate::build::hull::select::{edge_resolver, resolve_faces};
use crate::build::hull::surface_walk::key_of;
use crate::build::hull::symmetry::some_faces;
use crate::build::hull::welded_view::welded_view;
use crate::build::shapes::copy_faces_exact;
use crate::companion::Companion;
use crate::companion::drop::hand_marks_on;
use crate::companion::links::group_key_of;
use crate::format::build::make_mesh_part;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::HULL;
use crate::format::parts::{Part, PartId, StateId, StateMesh};
use crate::geometry::rasterise::FUZZ;
use crate::js::json::Map;
use crate::js::jsnum::to_locale_en_us;
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Mesh, MeshBuilder};
use crate::model::args::{Args, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::commands::{check_part_round_trip, delete_part, held_parts, max_new_part_id, max_parts, motions_with_reseats, with_mesh};
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::hull_motion::MadeFrom;
use crate::model::mat4::identity;
use crate::model::settings::{part_refs, refs_readable, write_settings};
use crate::model::state_parts::{decode_state_meshes, with_state_meshes};
use crate::planned::Makers;
use crate::wire::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("joinParts", |a, _| Ok(Arc::new(JoinParts { into: a.id(0)?, ids: a.ids(1)? })));
    makers.add("separateParts", |a, _| Ok(Arc::new(SeparateParts::read(a)?)));
}

/// The note on every Join that leaves faces of two or more parts in a Hull part or joins a Hull part into a Mesh part, and on every Separate of a Hull part.
pub const HULL_VOLUME_NOTE: &str = "the hull volume the game counts can change: it measures each Hull part's outline on its own and sums them. Check Hull volume in the status bar";
/// The note on a Join that puts a Mesh part's faces in a Hull part.
pub const JOINED_INTO_HULL_NOTE: &str = "the joined faces now block walking: they are in a Hull part";
/// The note on a Join that puts a Hull part's faces in a Mesh part.
pub const JOINED_INTO_MESH_NOTE: &str = "the joined faces no longer block walking: they are in a Mesh part";

/// "1", "1 and 2", "1, 2 and 3".
fn list_text(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// The loose pieces of `faces`: faces sharing a corner (welded at FUZZ) are one piece. Each piece is its faces' indices,
/// ascending, and the pieces come in the order of their first face. A face with no corners is a piece of its own.
pub fn loose_pieces(faces: &Arc<Mesh>) -> Result<Vec<Vec<u32>>, SohError> {
    let pos = faces.shape.pos.view();
    let mut parent: Vec<u32> = (0..faces.faces()).collect();
    fn root(parent: &mut [u32], mut i: u32) -> u32 {
        while parent[i as usize] != i {
            parent[i as usize] = parent[parent[i as usize] as usize];
            i = parent[i as usize];
        }
        i
    }
    let find = PointLookup::new(pos.iter().enumerate().map(|(i, p)| (p.to_vec(), i as u32)).collect(), FUZZ, true);
    let mut owner: HashMap<u32, u32> = HashMap::new();
    for f in 0..faces.faces() {
        for p in pos.iter_of(faces.corners(f)) {
            let Some(slot) = find.near(p) else { continue };
            let first = *owner.entry(*slot).or_insert(f);
            let (a, b) = (root(&mut parent, first), root(&mut parent, f));
            parent[a.max(b) as usize] = a.min(b);
        }
    }
    let mut pieces: JsMap<u32, Vec<u32>> = JsMap::new();
    for f in 0..faces.faces() {
        pieces.get_or_set(root(&mut parent, f), Vec::new).push(f);
    }
    Ok(pieces.into_entries().map(|(_, l)| l).collect())
}

/// The stored faces of `faces` that `sel` takes, ascending, always of whole faces (FACES.md): points the faces whose outline's points
/// are all picked, edges the faces whose outline's edges are all picked, faces the faces named. Refused, `what` first, as
/// check_elements, resolve_points and resolve_faces refuse.
fn faces_taken(faces: &Arc<Mesh>, sel: &MeshElements, what: &str) -> Result<Vec<u32>, SohError> {
    let v = welded_view(faces);
    let m = &v.m;
    let takes: Box<dyn Fn(&Face) -> bool> = match sel {
        MeshElements::FaceSelector(sel) => return Ok(resolve_faces(m, faces, sel, what)?.iter().copied().collect()),
        MeshElements::Points { .. } => {
            let ids: HashSet<u32> = resolve_points(m, faces, sel, what)?.into_iter().collect();
            Box::new(move |f| {
                let corners = f.tris.iter().flat_map(|i| m.tris[*i as usize].v);
                // One without an outline goes by all of its points.
                if f.loops.is_empty() { corners.into_iter().all(|p| ids.contains(&p)) } else { f.loops.iter().flatten().all(|p| ids.contains(p)) }
            })
        }
        MeshElements::Edges { edges } => {
            let mut keys = HashSet::new();
            let resolver = edge_resolver(m, None);
            for e in edges {
                let [a, b] = resolver.edge(e, what)?;
                keys.insert(key_of(a, b));
            }
            Box::new(move |f| !f.loops.is_empty() && f.loops.iter().all(|l| (0..l.len()).all(|k| keys.contains(&key_of(l[k], l[(k + 1) % l.len()])))))
        }
    };
    let mut out: Vec<u32> = faces_of(v).all.iter().filter(|f| takes(f)).flat_map(|f| &f.stored).copied().collect();
    out.sort_unstable();
    Ok(out)
}

/// Replaces the edited faces on a face-list part or on `state` of a state-mesh part (keeping untouched states byte-identical
/// and invalidating `state`'s silhouette).
fn with_edited_mesh(p: &Part, state: Option<StateId>, mesh: Arc<Mesh>, what: &str) -> Result<Part, SohError> {
    match state {
        None => Ok(with_mesh(p, mesh)),
        Some(st) => {
            let s = decode_state_meshes(p)
                .map_err(|e| SohError::new(format!("{what}: {}", e.message)))?
                .ok_or_else(|| SohError::new(format!("{what}: part {} has no editable state meshes", p.id)))?;
            let state_meshes = s.meshes.iter().map(|sm| {
                if sm.state == st { StateMesh { state: st, mesh: mesh.clone() } } else { sm.clone() }
            }).collect();
            with_state_meshes(p, state_meshes, &[st]).map_err(|e| SohError::new(format!("{what}: {}", e.message)))
        }
    }
}

/// `d` with parts it holds put in the place of those with their ids.
fn with_parts(d: &Arc<Design>, new: impl IntoIterator<Item = Arc<Part>>) -> Arc<Design> {
    let mut at: Vec<(u32, Arc<Part>)> = new.into_iter().filter_map(|p| Some((d.parts.place_of(p.id)?, p))).collect();
    at.sort_by_key(|(i, _)| *i);
    Design::made((*d.head).clone(), d.parts.with_replaced(&at))
}

/// Joins the parts `ids` into part `into` (Blender's Join, into the active object), as one undo step "Join": the faces of
/// every part of `ids` other than `into`, in the order given, are added after `into`'s own, each byte kept, and those
/// parts go as deletePart takes a part (their bay and FTL entries removed), except that a setting naming a part joined
/// away is set to `into` (a window or decal stays tied to the hull it sat on), and one that would then name `into` itself
/// is cleared. `into` keeps its header, version, group, settings and suffix. Notes: HULL_VOLUME_NOTE when faces of two or
/// more parts end in a Hull part or a Hull part is joined into a Mesh part; JOINED_INTO_HULL_NOTE or
/// JOINED_INTO_MESH_NOTE when the kinds differ. Its companion step keeps the hidden faces, seams, pins and face marks of the
/// parts joined away under `into`; their names go with them. What stopped people at a part joined away stands for the joined part from then on
/// (interior/solids.rs `joined`).
///
/// Refused, changing nothing: `into` not held, no other part named, a part the design doesn't hold, a part that isn't a
/// Hull or Mesh part (naming it and its kind), a part reference that can't be read; and, in the companion step, any
/// part of the join that is a linked copy or has live symmetry on, naming it.
#[derive(Clone)]
pub struct JoinParts {
    pub into: PartId,
    pub ids: Vec<PartId>,
}

impl JoinParts {
    /// The parts joined away: each once, `into` not among them.
    fn others(&self) -> Vec<PartId> {
        let mut seen: JsSet<PartId> = JsSet::new();
        self.ids.iter().filter(|id| **id != self.into).for_each(|id| {
            seen.add(*id);
        });
        seen.iter().copied().collect()
    }

    fn record(&self, c: Arc<Companion>, before: &Companion) -> Result<Arc<Companion>, SohError> {
        let (into, others) = (self.into, self.others());
        // The companion from before the edit too: the runner has already dropped the links and live symmetry of the parts
        // joined away from `c`.
        for id in std::iter::once(into).chain(others.iter().copied()) {
            if [before, &*c].iter().any(|c| group_key_of(&c.links, id).is_some()) {
                return Err(SohError::new(format!("part {id} is a linked copy; Unlink it before joining")));
            }
            if [before, &*c].iter().any(|c| c.symmetry.contains_key(&id)) {
                let joining = if id == into { "joining into it" } else { "joining it" };
                return Err(SohError::new(format!("turn Symmetry off on part {id} before {joining}")));
            }
        }
        Ok(hand_marks_on(&c, before, &others, into))
    }
}

impl Op for JoinParts {
    fn label(&self) -> String {
        "Join".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let what = "can't join the parts";
        let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
        let (d, into, others) = (before.design(), self.into, self.others());
        let Some(target) = d.parts.held(into) else { return refuse(format!("there is no part {into} in this design to join into")) };
        let missing: Vec<String> = others.iter().filter(|id| d.parts.held(**id).is_none()).map(|id| id.to_string()).collect();
        if !missing.is_empty() {
            return refuse(format!("the design has no {} {}", if missing.len() == 1 { "part" } else { "parts" }, list_text(&missing)));
        }
        if others.is_empty() {
            return refuse(format!("name at least one part besides part {into} to join into it"));
        }
        let joined: Vec<&Arc<Part>> = others.iter().filter_map(|id| d.parts.held(*id)).collect();
        let (target_mesh, target_st) = editable_part_state(d, into, None, what)?;
        let meshes = others.iter().map(|id| editable_part_state(d, *id, None, what).map(|(m, _)| m)).collect::<Result<Vec<_>, _>>()?;
        let unreadable: Vec<String> = held_parts(d).filter(|p| !refs_readable(p)).map(|p| format!("part {}", p.id)).collect();
        if !unreadable.is_empty() {
            let store = if unreadable.len() == 1 { "stores" } else { "store" };
            return refuse(format!("{} {store} a part reference that can't be read, so it can't be checked what names the parts joined away", list_text(&unreadable)));
        }

        // Ties to a part joined away go to `into`; `into`'s own would name itself, so they are cleared.
        let gone: HashSet<PartId> = others.iter().copied().collect();
        let mut next: BTreeMap<PartId, Arc<Part>> = BTreeMap::new();
        for p in held_parts(d).filter(|p| !gone.contains(&p.id)) {
            let mut values = Map::new();
            for (name, _) in part_refs(p).filter(|(_, id)| gone.contains(id)) {
                values.insert(name.to_owned(), Value::Num(if p.id == into { 0.0 } else { f64::from(into.0) }));
            }
            if !values.is_empty() {
                let new = write_settings(p, &values).map_err(|e| SohError::new(format!("{what}: part {}: {}", p.id, e.message)))?;
                next.insert(p.id, Arc::new(new));
            }
        }
        let base = next.get(&into).unwrap_or(target);
        let mut b = MeshBuilder::new(0, 0);
        b.copy_faces(target_mesh, 0..target_mesh.faces());
        for m in &meshes {
            b.copy_faces(&copy_faces_exact(m), 0..m.faces());
        }
        let merged = Arc::new(with_edited_mesh(base, target_st, b.finish(Some(target_mesh)), &format!("{what}: part {into}"))?);
        check_part_round_trip(&merged).map_err(|e| SohError::new(format!("{what}: part {into}: {}", e.message)))?;
        next.insert(into, merged);

        let changed: Vec<PartId> = std::iter::once(into).chain(next.keys().copied().filter(|id| *id != into)).collect();
        let mut out = with_parts(d, next.into_values());
        let mut props = false;
        for id in &others {
            let (design, told) = delete_part(&out, *id)?;
            out = design;
            props |= told.props;
        }

        let hull = |p: &Arc<Part>| p.ty == HULL;
        let any_hull = joined.iter().any(|p| hull(p));
        let with_faces = std::iter::once(target_mesh).chain(meshes).filter(|m| m.faces() > 0).count();
        let mut notes = vec![];
        if (hull(target) && with_faces >= 2) || (!hull(target) && any_hull) {
            notes.push(HULL_VOLUME_NOTE);
        }
        if hull(target) && joined.iter().any(|p| !hull(p)) {
            notes.push(JOINED_INTO_HULL_NOTE);
        }
        if !hull(target) && any_hull {
            notes.push(JOINED_INTO_MESH_NOTE);
        }
        let told = ChangeEvent { props, ..ChangeEvent::parts(vec![], others.clone(), changed) }.with_notes(notes.into_iter().map(str::to_owned));
        let motions = motions_with_reseats(d, &out, vec![]);
        if let Some(made) = crate::interior::solids::joined(before, &out, &told, &motions, into, &others, |c| self.record(c, before.companion()))? {
            return Ok(made);
        }
        Ok(Made::new(out, told).moving(motions).recording(|c, _| self.record(c, before.companion())))
    }
}

/// How separateParts picks the faces: the faces `elements` takes whole, or every loose piece but the first.
#[derive(Clone)]
pub enum SeparateHow {
    Elements { elements: MeshElements },
    Loose,
}

/// What `how` says, refusals beginning `what`.
fn read_how(v: &Value, what: &str) -> Result<SeparateHow, SohError> {
    if let Value::Obj(o) = v {
        match (o.len(), o.get("elements"), o.get("loose")) {
            (1, Some(e), _) => return Ok(SeparateHow::Elements { elements: MeshElements::from_value(e, what)? }),
            (1, _, Some(Value::Bool(true))) => return Ok(SeparateHow::Loose),
            _ => {}
        }
    }
    Err(SohError::new(format!("{what}: say how, as {{ elements }} or {{ loose: true }}")))
}

impl FromValue for SeparateHow {
    fn from_value(v: &Value, place: &str) -> Result<Self, SohError> {
        read_how(v, place)
    }
}

/// Separates faces of Hull or Mesh part `id` into new parts (Blender's Separate), as one undo step "Separate".
/// `{ elements }`: points take the faces whose corners are all picked, edges the faces whose edges are all picked, faces
/// the faces named; they become one new part. `{ loose: true }`: the first loose piece (loosePieces) stays, and each
/// other piece becomes a part. Each new part is a copy of the source (version, header, group, settings and suffix, part
/// references included, so each piece behaves as the source did) under the lowest free ids, holding its faces byte for
/// byte; the source keeps the rest, in order. A Hull source gives HULL_VOLUME_NOTE. A part of one piece is no change,
/// with a note. What the user marked on the faces goes with them.
///
/// Refused, changing nothing: a part the design doesn't hold or that isn't a Hull or Mesh part, elements as
/// checkElements, resolvePoints and resolveFaces refuse them, elements that take no face or every face, and past the
/// game's 65,534 parts; and, in the companion step, a linked copy or a part with live symmetry on.
#[derive(Clone)]
pub struct SeparateParts {
    pub id: PartId,
    /// Which faces go, or why that isn't said: a part that isn't there is refused before it.
    pub how: Result<SeparateHow, SohError>,
}

impl SeparateParts {
    fn read(a: &mut Args) -> Result<SeparateParts, SohError> {
        let id = a.id(0)?;
        let how = a.value(1)?.unwrap_or(Value::Undef);
        Ok(SeparateParts { id, how: read_how(&how, &format!("can't separate part {id}")) })
    }

    /// Only refuses: the marks go with the faces by the runner's rule (`MadeFrom`).
    fn record(&self, c: Arc<Companion>, made: &[PartId]) -> Result<Arc<Companion>, SohError> {
        let id = self.id;
        if group_key_of(&c.links, id).is_some() {
            return Err(SohError::new(format!("part {id} is a linked copy; Unlink it before separating")));
        }
        if c.symmetry.contains_key(&id) {
            return Err(SohError::new(format!("turn Symmetry off on part {id} before separating it")));
        }
        if let Some(frame) = c.frames.get(&id).copied() {
            let mut next = (*c).clone();
            let mut frames = (*next.frames).clone();
            for new_id in made {
                frames.insert(*new_id, frame);
            }
            next.frames = Arc::new(frames);
            return Ok(Arc::new(next));
        }
        Ok(c)
    }
}

impl Op for SeparateParts {
    fn label(&self) -> String {
        "Separate".to_owned()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, id) = (before.design(), self.id);
        let what = format!("can't separate part {id}");
        let refuse = |text: String| Err(SohError::new(format!("{what}: {text}")));
        let Some(src) = d.parts.held(id) else { return Err(SohError::new(format!("there is no part {id} in this design"))) };
        let (faces, src_st) = editable_part_state(d, id, None, "can't separate the faces")?;
        let groups = match self.how.as_ref().map_err(Clone::clone)? {
            SeparateHow::Loose => loose_pieces(faces)?.split_off(1.min(faces.faces() as usize)),
            SeparateHow::Elements { elements } => {
                let taken = faces_taken(faces, elements, &what)?;
                if taken.is_empty() {
                    let kind = if matches!(elements, MeshElements::Points { .. }) { "corners" } else { "edges" };
                    return refuse(format!("no face has all its {kind} selected, so there is nothing to separate"));
                }
                if taken.len() == faces.faces() as usize {
                    return refuse("that is every face of the part, so nothing would be left; select fewer faces".into());
                }
                vec![taken]
            }
        };
        if groups.is_empty() {
            let told = ChangeEvent::nothing().with_notes([format!("part {id} is one piece, so there is nothing to separate")]);
            return Ok(Made::new(d.clone(), told).recording(|c, _| self.record(c, &[])));
        }
        if (d.parts.len() + groups.len()) as f64 > max_parts() {
            return refuse(format!("it would make {} new parts, and a design holds at most {}", to_locale_en_us(groups.len() as f64, 0, 3), to_locale_en_us(max_parts(), 0, 3)));
        }
        let mut used: HashSet<u32> = d.parts.iter().map(|p| p.id.0.into()).collect();
        let mut n = 0u32;
        let mut moving = vec![false; faces.faces() as usize];
        let mut made: Vec<PartId> = vec![];
        let mut items: Vec<Arc<Part>> = vec![];
        for g in &groups {
            n += 1;
            while used.contains(&n) {
                n += 1;
            }
            if f64::from(n) > max_new_part_id() {
                return refuse("every part id is in use".into());
            }
            used.insert(n);
            g.iter().for_each(|f| moving[*f as usize] = true);
            let (new, mesh) = (PartId(n as u16), copy_faces_exact(&some_faces(faces, g)));
            let piece = match src_st {
                None => Part { id: new, ..with_mesh(src, mesh) },
                Some(_) => make_mesh_part(new, mesh, &src.header),
            };
            items.push(Arc::new(piece));
            made.push(new);
        }
        let left: Vec<u32> = (0..faces.faces()).filter(|f| !moving[*f as usize]).collect();
        let rest = with_parts(d, [Arc::new(with_edited_mesh(src, src_st, some_faces(faces, &left), &what)?)]);
        let all: Vec<Arc<Part>> = rest.parts.iter().cloned().chain(items).collect();
        let out = Design::made((*d.head).clone(), d.parts.after(all.into()));
        let notes = (src.ty == HULL).then(|| HULL_VOLUME_NOTE.to_owned());
        let told = ChangeEvent::parts(made.clone(), vec![], vec![id]).with_notes(notes);
        let motions = motions_with_reseats(d, &out, vec![]);
        let made_copy = made.clone();
        Ok(Made::new(out, told).moving(motions).made_from(made.into_iter().map(|new| MadeFrom { new, of: id, m: identity() })).recording(move |c, _| self.record(c, &made_copy)))
    }
}
