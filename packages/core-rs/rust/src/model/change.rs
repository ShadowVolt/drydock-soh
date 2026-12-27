// SPDX-License-Identifier: MIT
//! What an edit says it did (model/document.ts ChangeEvent and the functions beside it, build/rooms.ts mergeChanges), and
//! the change record: what differs between two states, part by part.

use crate::companion::{changed_keys, Companion, CompanionKey};
use crate::format::design::Design;
use crate::format::parts::{Part, PartBody, PartId, PartList};
use crate::mesh::Mesh;
use crate::model::edit::State;
use std::collections::HashSet;
use std::sync::Arc;

/// A note that warns of something the user may want to act on, with a short form for a status bar. `note` is one of the
/// change's notes, word for word.
#[derive(Clone, PartialEq, Debug)]
pub struct NoteWarning {
    pub note: String,
    pub short: String,
    /// The parts it is about, for a Show beside it; None where it names none that are there.
    pub parts: Option<Vec<PartId>>,
}

/// What the overlay follow did: the parts not marked as overlays that followed, and those left over gone hull.
#[derive(Clone, PartialEq, Debug)]
pub struct OverlayFollow {
    pub followed: Vec<PartId>,
    pub unattached: Vec<PartId>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChangeKind {
    /// The design's own fields changed, or a host's edit did not say what did.
    Design,
    Parts,
    /// The companion changed and the design did not.
    Companion,
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct PartIds {
    pub added: Vec<PartId>,
    pub removed: Vec<PartId>,
    pub changed: Vec<PartId>,
}

/// What an edit says it did, in its own words. A list that is empty is one the TypeScript core leaves out.
#[derive(Clone, PartialEq, Debug)]
pub struct ChangeEvent {
    pub kind: ChangeKind,
    /// None: which parts changed isn't known (a replayed state), and always for a companion change.
    pub ids: Option<PartIds>,
    /// The design's properties (bay or FTL lists) changed as well.
    pub props: bool,
    pub notes: Vec<String>,
    pub warnings: Vec<NoteWarning>,
    /// What Claude is told of the edit beside the notes: how deep a cut went, a loft's point that jumps. The app shows none of it.
    pub told: Vec<String>,
    pub overlays: Option<OverlayFollow>,
    /// Parts it made for the other side of the ship, as what they are the counterpart of stands on a form that is on both (build/hull/both_sides.rs). They are
    /// among the added ones too, or, of a step that was adjusted, the changed ones: whoever picks what a step made leaves them out.
    pub across: Vec<PartId>,
    /// The parts of the companion that changed. The runner fills it in.
    pub companion: Vec<CompanionKey>,
}

impl ChangeEvent {
    fn of(kind: ChangeKind, ids: Option<PartIds>) -> ChangeEvent {
        ChangeEvent { kind, ids, props: false, notes: vec![], warnings: vec![], told: vec![], overlays: None, across: vec![], companion: vec![] }
    }

    pub fn parts(added: Vec<PartId>, removed: Vec<PartId>, changed: Vec<PartId>) -> ChangeEvent {
        ChangeEvent::of(ChangeKind::Parts, Some(PartIds { added, removed, changed }))
    }

    /// An edit that did nothing.
    pub fn nothing() -> ChangeEvent {
        ChangeEvent::parts(vec![], vec![], vec![])
    }

    /// A change to the design's own fields, with the parts it added, removed and changed (none, for most).
    pub fn design(ids: PartIds) -> ChangeEvent {
        ChangeEvent::of(ChangeKind::Design, Some(ids))
    }

    /// A change that doesn't say which parts it touched.
    pub fn unknown() -> ChangeEvent {
        ChangeEvent::of(ChangeKind::Design, None)
    }

    pub fn companion(keys: Vec<CompanionKey>) -> ChangeEvent {
        ChangeEvent { companion: keys, ..ChangeEvent::of(ChangeKind::Companion, None) }
    }

    pub fn with_notes(mut self, notes: impl IntoIterator<Item = String>) -> ChangeEvent {
        self.notes.extend(notes);
        self
    }

    /// The change of taking this one back.
    pub fn inverse(&self) -> ChangeEvent {
        let ids = self.ids.as_ref().map(|i| PartIds { added: i.removed.clone(), removed: i.added.clone(), changed: i.changed.clone() });
        ChangeEvent { props: self.props, companion: self.companion.clone(), ..ChangeEvent::of(self.kind, ids) }
    }
}

/// Two changes made one after the other as one: an id added then removed is neither, one removed then added again is
/// changed. A design change in either makes the result one, without part ids when either doesn't know them. A change of
/// the companion alone touches no part: it adds no ids and keeps the others'. Each note and warning once.
pub fn merge_changes(a: &ChangeEvent, b: &ChangeEvent) -> ChangeEvent {
    use ChangeKind::*;
    let kind = match (a.kind, b.kind) {
        (Companion, Companion) => Companion,
        (Design, _) | (_, Design) => Design,
        _ => Parts,
    };
    let none = PartIds::default();
    let ids = |e: &'_ ChangeEvent| if e.kind == Companion { Some(none.clone()) } else { e.ids.clone() };
    let ids = if kind == Companion { None } else { ids(a).zip(ids(b)).map(|(a, b)| merge_ids(&a, &b)) };
    let mut out = ChangeEvent { props: kind == Parts && (a.props || b.props), ..ChangeEvent::of(kind, ids) };
    out.notes = once(a.notes.iter().chain(&b.notes).cloned(), |n| n.clone());
    out.warnings = once(a.warnings.iter().chain(&b.warnings).cloned(), |w| w.note.clone());
    out.told = once(a.told.iter().chain(&b.told).cloned(), |t| t.clone());
    let gone = |id: &PartId| b.ids.as_ref().is_some_and(|i| i.removed.contains(id));
    out.across = once(a.across.iter().filter(|id| !gone(id)).chain(&b.across).copied(), |id| *id);
    out
}

fn once<T, K: std::hash::Hash + Eq>(items: impl Iterator<Item = T>, key: impl Fn(&T) -> K) -> Vec<T> {
    let mut seen = HashSet::new();
    items.filter(|x| seen.insert(key(x))).collect()
}

fn merge_ids(a: &PartIds, b: &PartIds) -> PartIds {
    let set = |l: &[PartId]| l.iter().copied().collect::<HashSet<PartId>>();
    let (a_added, a_removed, b_added, b_removed) = (set(&a.added), set(&a.removed), set(&b.added), set(&b.removed));
    let without = |l: &[PartId], gone: &HashSet<PartId>| l.iter().copied().filter(|id| !gone.contains(id)).collect::<Vec<_>>();
    let added = [without(&a.added, &b_removed), without(&b.added, &a_removed)].concat();
    let removed = [without(&a.removed, &b_added), without(&b.removed, &a_added)].concat();
    let back = b.added.iter().copied().filter(|id| a_removed.contains(id));
    let (is_added, is_removed) = (set(&added), set(&removed));
    let changed = a.changed.iter().chain(&b.changed).copied().chain(back).filter(|id| !is_added.contains(id) && !is_removed.contains(id));
    PartIds { changed: once(changed, |id| *id), added: once(added.into_iter(), |id| *id), removed: once(removed.into_iter(), |id| *id) }
}

/// The ids of a list, each once, by the first place it has.
fn ids_of(l: &PartList) -> impl Iterator<Item = PartId> + '_ {
    let mut seen = (l.ids() != l.len()).then(HashSet::new);
    l.iter().map(|p| p.id).filter(move |id| seen.as_mut().is_none_or(|s| s.insert(*id)))
}

/// The parts that differ between two designs, by id: the ids in only one of them, and those whose part is another.
pub fn parts_between(a: &Design, b: &Design) -> PartIds {
    let mut out = PartIds::default();
    if a.parts.same(&b.parts) {
        return out;
    }
    for id in ids_of(&b.parts) {
        match (a.parts.held(id), b.parts.held(id)) {
            (Some(p), Some(q)) if p.rev == q.rev => {}
            (Some(_), _) => out.changed.push(id),
            (None, _) => out.added.push(id),
        }
    }
    out.removed = ids_of(&a.parts).filter(|id| b.parts.place_of(*id).is_none()).collect();
    out
}

/// The change from the state an amend replaced (`shown`, which the step `was` left) to the new one (`now`, which the new
/// step `made` from the state before both).
pub fn amended_change(was: &ChangeEvent, made: &ChangeEvent, shown: &State, now: &State) -> ChangeEvent {
    let companion = changed_keys(shown.companion(), now.companion());
    if shown.design().rev == now.design().rev {
        let notes = if made.kind == ChangeKind::Companion { made.notes.clone() } else { vec![] };
        return ChangeEvent { notes, ..ChangeEvent::companion(companion) };
    }
    let design = was.kind == ChangeKind::Design || made.kind == ChangeKind::Design;
    let mut out = ChangeEvent::of(if design { ChangeKind::Design } else { ChangeKind::Parts }, Some(parts_between(shown.design(), now.design())));
    out.props = !design && !shown.design().head.same_fields(&now.design().head);
    if made.kind != ChangeKind::Companion {
        out.notes = made.notes.clone();
        out.warnings = made.warnings.clone();
        out.told = made.told.clone();
        out.across = made.across.clone();
    }
    out.companion = companion;
    out
}

/// The change of a step whose start or end settle put another state in: from `before` to `after` as they are now, saying
/// what the step `was` said. `other` is the settled edit's change: a design change in either makes one here.
pub fn respanned(was: &ChangeEvent, other: &ChangeEvent, before: &State, after: &State) -> ChangeEvent {
    let companion = changed_keys(before.companion(), after.companion());
    if before.design().rev == after.design().rev {
        return ChangeEvent { notes: was.notes.clone(), ..ChangeEvent::companion(companion) };
    }
    let parts = was.kind == ChangeKind::Parts && other.kind != ChangeKind::Design;
    let mut out = ChangeEvent::of(if parts { ChangeKind::Parts } else { ChangeKind::Design }, Some(parts_between(before.design(), after.design())));
    out.notes = was.notes.clone();
    if was.kind != ChangeKind::Companion {
        out.warnings = was.warnings.clone();
        out.told = was.told.clone();
        out.overlays = was.overlays.clone();
        out.across = was.across.clone();
    }
    out.companion = companion;
    out.props = parts && was.props;
    out
}

/// The change with a warning for each part whose live symmetry the edit's own record turned off while the part stays: a
/// whole-part turn that left its plane at a slant. `before`: the companion less the entries of removed parts.
pub fn with_symmetry_off(mut change: ChangeEvent, before: &Companion, after: &Companion, d: &Design) -> ChangeEvent {
    if change.kind == ChangeKind::Companion || Arc::ptr_eq(&before.symmetry, &after.symmetry) {
        return change;
    }
    for id in before.symmetry.keys().filter(|id| !after.symmetry.contains_key(id) && d.parts.held(**id).is_some()) {
        let note = format!("part {id}'s live symmetry was turned off: after the turn its plane isn't square to x, y or z, and a part can only be kept symmetric across a plane that is");
        change.notes.push(note.clone());
        change.warnings.push(NoteWarning { note, short: format!("Symmetry off for part {id}: after the turn its plane isn't square to X, Y or Z."), parts: None });
    }
    change
}

// ------------------------------------------------------------------ the change record

named! {
    /// Which of the moves through the history brought a state. Settled: another state put in the shown one's place, with no
    /// step of its own. InPlace: every state the history holds changed alike (a save's new names).
    pub enum How {
        Step = "step",
        Amend = "amend",
        Undo = "undo",
        Redo = "redo",
        TakenBack = "takenBack",
        Settled = "settled",
        InPlace = "inPlace",
    }
}

/// Who made a step. The document only keeps the number; the host says what it stands for.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Who(pub u8);

impl Who {
    pub const USER: Who = Who(0);
    pub const CLAUDE: Who = Who(1);
}

/// What of a part is another than before.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct PartChange {
    /// Positions or faces.
    pub shape: bool,
    pub normals: bool,
    pub uvs: bool,
    /// Attributes, and what a corner's trailer holds.
    pub look: bool,
    pub header: bool,
    /// Its type, the state it is in, and every byte beside the geometry.
    pub body: bool,
}

impl PartChange {
    const ALL: PartChange = PartChange { shape: true, normals: true, uvs: true, look: true, header: true, body: true };

    fn mesh(&mut self, a: &Mesh, b: &Mesh) {
        let same = |a: &Option<Arc<_>>, b: &Option<Arc<_>>| match (a, b) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        let edges = match (&a.edges, &b.edges) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        };
        self.shape |= !(a.shape.pos.same(&b.shape.pos) && Arc::ptr_eq(&a.shape.topo, &b.shape.topo) && edges);
        self.normals |= !a.nrm.same(&b.nrm);
        self.uvs |= !a.uv.same(&b.uv);
        self.look |= !(Arc::ptr_eq(&a.attrs, &b.attrs) && same(&a.trail, &b.trail));
    }

    /// What differs, told by which columns are shared: an edit hands back the very column where nothing changed.
    pub fn between(a: &Part, b: &Part) -> PartChange {
        let mut out = PartChange { header: a.header != b.header, body: (a.ty, a.stored_ty, a.read_version) != (b.ty, b.stored_ty, b.read_version), ..PartChange::default() };
        match (&a.body, &b.body) {
            (PartBody::List { mesh: m, suffix: s }, PartBody::List { mesh: n, suffix: t }) | (PartBody::Quad { mesh: m, suffix: s }, PartBody::Quad { mesh: n, suffix: t }) => {
                out.mesh(m, n);
                out.body |= s != t;
            }
            (PartBody::State(s), PartBody::State(t)) => {
                if !s.meshes.iter().map(|m| m.state).eq(t.meshes.iter().map(|m| m.state)) {
                    return PartChange::ALL;
                }
                s.meshes.iter().zip(&t.meshes).for_each(|(m, n)| out.mesh(&m.mesh, &n.mesh));
                out.body |= s.current != t.current || s.rest != t.rest;
            }
            (PartBody::Path(s), PartBody::Path(t)) => out.body |= s != t,
            _ => return PartChange::ALL,
        }
        out
    }
}

/// Which of the design's own fields changed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct HeadChange {
    /// The ship's name, or its description.
    pub name: bool,
    /// A palette slot or the thumbnail.
    pub images: bool,
    /// What the design stores of its properties.
    pub properties: bool,
}

/// What differs between two states: what a view has to do anew, and nothing more.
#[derive(Clone, PartialEq, Debug)]
pub struct ChangeRecord {
    pub how: How,
    pub who: Who,
    pub added: Vec<PartId>,
    pub removed: Vec<PartId>,
    pub changed: Vec<(PartId, PartChange)>,
    pub head: HeadChange,
    pub companion: Vec<CompanionKey>,
    pub notes: Vec<String>,
    pub warnings: Vec<NoteWarning>,
    /// What the edit's overlay follow did.
    pub overlays: Option<OverlayFollow>,
    /// As the event's.
    pub across: Vec<PartId>,
}

impl ChangeRecord {
    pub fn between(before: &State, after: &State, how: How, who: Who, said: &ChangeEvent) -> ChangeRecord {
        let (a, b) = (before.design(), after.design());
        let ids = parts_between(a, b);
        let changed = ids.changed.iter().filter_map(|id| Some((*id, PartChange::between(a.parts.held(*id)?, b.parts.held(*id)?)))).collect();
        let mut head = HeadChange::default();
        if !Arc::ptr_eq(&a.head, &b.head) {
            let (x, y) = (&a.head, &b.head);
            head.name = x.name != y.name || x.arch_name != y.arch_name || x.header.description != y.header.description;
            head.properties = (x.design_type, x.type_version, x.id, x.arch_id) != (y.design_type, y.type_version, y.id, y.arch_id) || x.pre != y.pre || x.tail != y.tail;
            let png = |i: &Option<crate::format::header::Stored>| i.as_ref().map(|i| i.png.rev);
            let slots = x.header.slots.iter().zip(&y.header.slots).all(|(s, t)| s.tex_lib_id == t.tex_lib_id && s.name == t.name && png(&s.image) == png(&t.image));
            head.images = !slots || png(&x.header.thumb) != png(&y.header.thumb);
        }
        ChangeRecord {
            how,
            who,
            added: ids.added,
            removed: ids.removed,
            changed,
            head,
            companion: changed_keys(before.companion(), after.companion()),
            notes: said.notes.clone(),
            warnings: said.warnings.clone(),
            overlays: said.overlays.clone(),
            across: said.across.clone(),
        }
    }
}
