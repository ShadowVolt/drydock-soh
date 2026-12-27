// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! Design parts (format/parts.ts): the part header, each part type's body and the part list, laid out as the game's
//! AuScPart classes stream them (audata/auscparts.cpp, the operator<< of each class). Parts carry no length prefix, so
//! every type is read field by field; an unknown type is fatal. All geometry is decoded into meshes, a state part's
//! too; the fields after it, and a path's whole body, are kept as raw bytes.

use crate::format::binary::{Bytes, QStr, Reader, Writer};
use crate::format::errors::{guarded, room, SohError};
use crate::format::geometry::{read_face_list, read_quad, write_face_list, write_quad, written_len, FaceListMode};
use crate::format::old_plan::skip_old_plan_record;
use crate::format::part_types;
use crate::geometry::obstruction::Solid;
use crate::geometry::rasterise::{FoldCandidate, FoldKey, SameSilhouette};
use crate::geometry::recent::Keyed;
use crate::geometry::silhouette::Silhouette;
use crate::geometry::voids::VoidData;
use crate::geometry::volume::HullPiece;
use crate::mesh::Mesh;
use crate::model::bodies::PathSegment;
use crate::model::index::DesignIndex;
use crate::model::settings::{SettingSpec, SettingValue};
use crate::model::state_parts::StateFields;
use crate::rev::Rev;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Version written for newly created parts.
pub const PART_WRITE_VERSION: u8 = 0x11;

/// AuScPart BIT_Hide (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1447): a hidden part, which the game's
/// designer neither draws nor snaps to. Set and cleared by AuScPart::SetHidden (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:3043-3049), read by IsHidden (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:2289-2292); the save keeps the low nibble of the bits byte (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:462). What it reaches in the designer: its picks and snaps find no hidden part
/// (AuScPart::CenterDistance, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:600;
/// AuScMeshBase::InViewRectangle, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:9110 and 9120; its
/// EdgeDistance, FaceDistance and VertexDistance, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:9169-9197), its edges aren't drawn (AuDesign::RenderEdges, OpenShoresMain@063e763
/// src/lib/data/designs/audesign.cpp:613 and 640), and transforms skip it (AuDesign::PartsTransform,
/// OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1448).
pub const BIT_HIDE: u8 = 0x01;
/// AuScPart BIT_Lock (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1448): a locked part. The header's comment
/// says the designer won't select it; its code lets it be selected and refuses to change it (below). Drydock follows
/// the comment: a click or a box doesn't pick a locked part, which stays drawn and a snap target, as Blender's Disable
/// Selection does. Set and cleared by AuScPart::SetLocked (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:3073-3079), read by IsLocked (OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.h:2475-2478). What it reaches in the designer: transforms and part edits skip a
/// locked part (AuDesign::PartsTransform, OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1448 and 1466;
/// AuScParts::DeletePart, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:926), and a drag draws it where it
/// was (AuDesign::RenderEdges, OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:643 and 744). The pick and snap
/// finders test IsHidden only, so a locked part stays a snap target (auscparts.cpp lines as for BIT_HIDE above).
pub const BIT_LOCK: u8 = 0x02;
/// AuScPart BIT_Omit (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1449): an omitted part, which Finalize
/// deletes.
pub const BIT_OMIT: u8 = 0x04;

/// Newest part version whose layout is known.
const PART_MAX_VERSION: u8 = 0x13;

#[derive(Clone, PartialEq, Debug)]
pub struct PartHeader {
    /// Hide/lock/omit/seal flags (low nibble).
    pub bits: u8,
    pub version: u8,
    /// True when stored as 0xF0|bits followed by a version byte.
    pub long_bits: bool,
    /// Architect id (versions 0x03..0x11).
    pub arch_id: u32,
    /// Architect's 64-bit account id (version >= 0x12).
    pub steam_id: i64,
    pub arch_name: Option<QStr>,
    pub group: Option<QStr>,
}

/// Where a part keeps its geometry. `List`: a face list (AuScMeshBase, AuScVoid, AuScBarrier); `Quad`: one quad face
/// (AuScScreen and everything derived from it); `State`: state meshes (AuScStatePart); `Path`: a segment (AuScPath,
/// AuScFence).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum PartKind {
    List,
    Quad,
    State,
    Path,
}

impl PartKind {
    /// The TypeScript core's word for it.
    pub fn name(self) -> &'static str {
        match self {
            PartKind::List => "list",
            PartKind::Quad => "quad",
            PartKind::State => "state",
            PartKind::Path => "path",
        }
    }
}

/// A part's id in its design, which its ties, a bay list and the companion name it by. Not its place in the part list,
/// which is a u32 and shifts as parts come and go.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct PartId(pub u16);

impl std::fmt::Display for PartId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

/// One of the states a door, landing gear, a lift or a turret has a mesh for, by the number its class gives it.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct StateId(pub u8);

impl std::fmt::Display for StateId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

pub struct Part {
    pub rev: Rev,
    pub id: PartId,
    /// The body layout depends on it. The game's PART_TYPE, which a stored 90 or 91 is read as (see stored_ty).
    pub ty: u8,
    /// The type byte as the file stored it, when it isn't `ty`: 90 or 91 for a Hazeron Starship item or vehicle spot,
    /// which the game reads as 92 or 93 (StarshipPartType, OpenShoresMain@063e763
    /// src/lib/data/designs/auscparts.cpp:782-792). write_parts writes it back, so an unchanged file stays byte for byte
    /// the same; the game reads either number the same way.
    pub stored_ty: Option<u8>,
    /// Part version the raw suffix or body was read at; None for a newly built part. write_part refuses a header
    /// version that differs from it.
    pub read_version: Option<u8>,
    pub header: PartHeader,
    pub body: PartBody,
    pub memo: OnceLock<Box<PartMemo>>,
}

/// Answers kept on a part. Each unit adds its own.
#[derive(Default)]
pub struct PartMemo {
    /// The part's bytes in blueprint v2, from its type byte on (payload_v2.rs).
    pub v2: OnceLock<Bytes>,
    /// A door's, landing gear's, lift's or turret's fields, decoded (model/state_parts.rs).
    pub state: OnceLock<StateFields>,
    /// Its settings with their values (model/settings.rs).
    pub settings: OnceLock<Box<[(SettingSpec, SettingValue)]>>,
    /// The fields more than one layer reads (model/bodies.rs).
    pub path: OnceLock<Option<PathSegment>>,
    /// Unit 2A: its silhouettes as stored (landing gear's by state), as it is tested with, and as a hull rebuilds its own
    /// from what is folded in; what it brings to a hull it folds into, and a hull's scans for those; a hull's volume
    /// piece; a void's data; a barrier's tie.
    pub stored: OnceLock<Option<Arc<Silhouette>>>,
    pub gear_stored: Keyed<StateId, Option<Arc<Silhouette>>, 16>,
    pub own_silhouette: OnceLock<Option<Arc<Silhouette>>>,
    pub gear_silhouettes: OnceLock<Box<[(StateId, Option<Arc<Silhouette>>)]>>,
    pub rebuilt: Keyed<Box<[Rev]>, Option<Arc<Silhouette>>, 2>,
    pub fold: OnceLock<Option<FoldCandidate>>,
    pub fold_tests: Keyed<SameSilhouette, Rev, 2>,
    pub fold_scans: Keyed<FoldKey, Arc<[bool]>, 4>,
    pub hull_piece: Keyed<(Option<SameSilhouette>, Box<[Rev]>), Arc<HullPiece>, 2>,
    pub void: OnceLock<Option<Arc<VoidData>>>,
    pub tie: OnceLock<(PartId, StateId)>,
    /// 3A-1: its MemoryUsage, packed and whole (checks/memory.rs).
    pub memory: [OnceLock<Option<f64>>; 2],
    /// 3A-1: its vertices, and what a room lookup asks of a room void or a lift (checks/geometry_checks.rs).
    pub vertices: OnceLock<Arc<[crate::vec3::Vec3]>>,
    pub(crate) room: OnceLock<Option<crate::checks::geometry_checks::RoomVoidData>>,
    /// 3A-2: what the shape notes found in it (checks/diagnostics_shape.rs).
    pub(crate) shape: OnceLock<Box<crate::checks::diagnostics_shape::PartShape>>,
    /// Its closed pieces, and which look inward (checks/diagnostics_inside_out.rs).
    pub(crate) pieces: OnceLock<Box<[crate::checks::diagnostics_inside_out::Piece]>>,
    /// The hull skin it is part of, for the room fit: a door's Closed mesh, another part's own faces (build/fit.rs, 4C-2).
    pub(crate) fit_skin: OnceLock<Option<crate::geometry::walls::Skin>>,
    /// The box round its corners, for finding an owned part again (build/room_owned.rs, 4C-2).
    pub(crate) owned_box: OnceLock<Option<crate::vec3::Bounds>>,
    /// Its lift car where the design's stop has it (model/bodies.rs).
    pub(crate) lift_car: OnceLock<Arc<Mesh>>,
    /// Its override against its library part, by that part's text, its placement and its slots (build/prop_overrides.rs, 4C-5).
    pub(crate) prop_override: Keyed<crate::build::prop_overrides::OverrideKey, Option<crate::build::prop_overrides::PartOverride>, 2>,
}

/// A part's body. `suffix`: the raw type-specific bytes after the geometry.
#[derive(Clone)]
pub enum PartBody {
    List { mesh: Arc<Mesh>, suffix: Bytes },
    /// One face, of type 2.
    Quad { mesh: Arc<Mesh>, suffix: Bytes },
    State(Arc<StateBody>),
    Path(Bytes),
}

/// A state part's body: m_State, its meshes, and the bytes after them as read.
pub struct StateBody {
    pub current: StateId,
    pub meshes: Box<[StateMesh]>,
    pub rest: Bytes,
    pub memo: OnceLock<Box<StateMemo>>,
}

#[derive(Clone)]
pub struct StateMesh {
    pub state: StateId,
    pub mesh: Arc<Mesh>,
}

/// Answers kept on a state part's body. Each unit adds its own.
#[derive(Default)]
pub struct StateMemo {}

impl Part {
    pub fn kind(&self) -> PartKind {
        match &self.body {
            PartBody::List { .. } => PartKind::List,
            PartBody::Quad { .. } => PartKind::Quad,
            PartBody::State(_) => PartKind::State,
            PartBody::Path(_) => PartKind::Path,
        }
    }

    /// The part's meshes: one, one a state, or none.
    pub fn meshes(&self) -> impl Iterator<Item = &Arc<Mesh>> {
        let (one, states) = match &self.body {
            PartBody::List { mesh, .. } | PartBody::Quad { mesh, .. } => (Some(mesh), &[][..]),
            PartBody::State(s) => (None, &s.meshes[..]),
            PartBody::Path(_) => (None, &[][..]),
        };
        one.into_iter().chain(states.iter().map(|s| &s.mesh))
    }
}

// ------------------------------------------------------------------ the part list

/// A design's parts, in the file's order: flat, and always behind these methods, so what a list knows of its parts is
/// handed on from one list to the next (data-layout.md, sections 2 and 9).
#[derive(Clone)]
pub struct PartList(Arc<PartListInner>);

struct PartListInner {
    rev: Rev,
    items: Arc<[Arc<Part>]>,
    memo: OnceLock<Box<ListMemo>>,
}

/// Answers kept on a part list. Each unit adds its own.
#[derive(Default)]
pub struct ListMemo {
    /// Each id's last place, by id: the parts the game holds.
    by_id: OnceLock<Box<[(PartId, u32)]>>,
    index: OnceLock<Arc<DesignIndex>>,
    /// An earlier list's index, until this list's own is made.
    base: Mutex<Option<Arc<DesignIndex>>>,
    /// 5A-4: every part's shown faces, gridded (texture/uv.rs `faces_behind`, `resolve_selection`).
    pub shown_faces: OnceLock<crate::texture::uv::FaceIndex>,
    /// Unit 2A: what is solid once the design is finalized (geometry/obstruction.rs).
    pub finalized_solids: OnceLock<Arc<[Solid]>>,
    /// Unit 2A-2: the Room parts that enclose a volume (geometry/walls.rs), and the barriers a fall is tested against, with their numbers
    /// (geometry/movement.rs).
    pub room_shells: OnceLock<Box<[crate::geometry::walls::Shell]>>,
    pub barriers: OnceLock<(Box<[Arc<Part>]>, Arc<[Rev]>)>,
    /// Unit 2A-2: the path network by the doors' and gear's state, and what links the lifts to it (geometry/paths.rs).
    pub path_graphs: Keyed<crate::companion::DesignState, crate::geometry::paths::PathGraph, 8>,
    pub lift_links: OnceLock<crate::geometry::paths::LiftLinks>,
    /// The Old Plan the game takes figures from (model/old_plan.rs, Unit 1B-2).
    pub old_plan: OnceLock<Option<crate::model::old_plan::FoundPlan>>,
    /// The palette slots its parts' faces tile, in the order met (companion/surface.rs, Unit 1C-1).
    pub tiled_slots: OnceLock<Box<[u8]>>,
    /// The skins of the live parts that make the hull's skin (build/fit.rs, 4C-2).
    pub(crate) fit_skins: OnceLock<Box<[crate::geometry::walls::Skin]>>,
}

impl PartList {
    /// The list of a design just read or made. Every list an edit makes comes from `after` or `with_replaced`.
    pub fn new(items: Arc<[Arc<Part>]>) -> PartList {
        PartList(Arc::new(PartListInner { rev: Rev::mint(), items, memo: OnceLock::new() }))
    }

    /// The list an edit makes from this one.
    pub fn after(&self, items: Arc<[Arc<Part>]>) -> PartList {
        self.with_rev(Rev::mint(), items)
    }

    /// `after` with a number a list had before: for history.rs alone.
    pub(crate) fn with_rev(&self, rev: Rev, items: Arc<[Arc<Part>]>) -> PartList {
        let list = PartList(Arc::new(PartListInner { rev, items, memo: OnceLock::new() }));
        if let Some(base) = self.handed_on() {
            *list.memo().base.lock().unwrap_or_else(PoisonError::into_inner) = Some(base);
        }
        list
    }

    /// The same list with nothing kept on it, for a design few will ask of again (handles.rs).
    pub(crate) fn bare(&self) -> PartList {
        PartList(Arc::new(PartListInner { rev: self.0.rev, items: self.0.items.clone(), memo: OnceLock::new() }))
    }

    pub(crate) fn is_warm(&self) -> bool {
        self.0.memo.get().is_some()
    }

    /// The index the next list starts from: this one's, or the one it was given when nobody has asked for its own.
    fn handed_on(&self) -> Option<Arc<DesignIndex>> {
        let memo = self.0.memo.get()?;
        memo.index.get().cloned().or_else(|| memo.base.lock().unwrap_or_else(PoisonError::into_inner).clone())
    }

    /// What the list knows of its parts, made when first asked.
    pub fn index(&self) -> &Arc<DesignIndex> {
        let memo = self.memo();
        memo.index.get_or_init(|| {
            let base = memo.base.lock().unwrap_or_else(PoisonError::into_inner).take();
            Arc::new(DesignIndex::new(&self.0.items, base.as_deref()))
        })
    }

    fn by_id(&self) -> &[(PartId, u32)] {
        self.memo().by_id.get_or_init(|| {
            let mut all: Vec<(PartId, u32)> = self.0.items.iter().enumerate().map(|(i, p)| (p.id, i as u32)).collect();
            all.sort_unstable();
            // Of an id that comes twice, the last.
            all.reverse();
            all.dedup_by_key(|x| x.0);
            all.reverse();
            all.into()
        })
    }

    /// Where the part the game holds under an id is: the last of that id in the file. AuScParts::operator<<
    /// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:816) puts each part it reads in a QHash by its id, and
    /// QHash::insert replaces the value of a key already there.
    pub fn place_of(&self, id: PartId) -> Option<u32> {
        let all = self.by_id();
        all.binary_search_by_key(&id, |x| x.0).ok().map(|i| all[i].1)
    }

    /// The part the game holds under an id.
    pub fn held(&self, id: PartId) -> Option<&Arc<Part>> {
        self.place_of(id).map(|i| &self.0.items[i as usize])
    }

    /// How many ids there are.
    pub fn ids(&self) -> usize {
        self.by_id().len()
    }

    /// This list with other parts in some places (ascending), with one copy however many change.
    pub fn with_replaced(&self, new: &[(u32, Arc<Part>)]) -> PartList {
        let mut items: Arc<[Arc<Part>]> = Arc::from(&self.0.items[..]);
        if let Some(w) = Arc::get_mut(&mut items) {
            new.iter().for_each(|(i, p)| w[*i as usize] = p.clone());
        }
        self.after(items)
    }

    pub fn rev(&self) -> Rev {
        self.0.rev
    }
    pub fn len(&self) -> usize {
        self.0.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.items.is_empty()
    }
    pub fn get(&self, i: usize) -> Option<&Arc<Part>> {
        self.0.items.get(i)
    }
    // `.map(|p| p)` hides the slice's own iterator, which has as_slice.
    #[allow(clippy::map_identity)]
    pub fn iter(&self) -> impl ExactSizeIterator<Item = &Arc<Part>> + DoubleEndedIterator + Clone {
        self.0.items.iter().map(|p| p)
    }
    /// The parts as history.rs copies them.
    pub(crate) fn items(&self) -> &Arc<[Arc<Part>]> {
        &self.0.items
    }
    pub fn memo(&self) -> &ListMemo {
        self.0.memo.get_or_init(Box::default)
    }
    /// The same list object.
    pub fn same(&self, o: &PartList) -> bool {
        Arc::ptr_eq(&self.0, &o.0)
    }
}

// ------------------------------------------------------------------ the part classes

/// Reads (and so steps over) some of a class's fields at part version `v`.
type Fields = fn(&mut Reader, u8) -> Result<(), SohError>;

/// The role a station or console plays, which adds fields (AuScStation and AuScConsole subclasses).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Engineer,
    FireControl,
    Medic,
    Transporter,
}

impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Role::Engineer => "engineer",
            Role::FireControl => "fireControl",
            Role::Medic => "medic",
            Role::Transporter => "transporter",
        }
    }

    /// The role's fields, the same in a station and a console (AuScStationEngineer 16187 / AuScConsoleEngineer 17442,
    /// ...).
    fn fields(self) -> Fields {
        match self {
            // m_WhichEffect from 0x0B.
            Role::Engineer => which_effect,
            // m_EmitLoc, then m_WhichEffect from 0x0B.
            Role::FireControl => |r, v| {
                r.point()?;
                which_effect(r, v)
            },
            // Has-what (the patient position in the low 7 bits), m_PatientLoc, m_PatientFacing at 0x80.
            Role::Medic => |r, _| {
                let has = r.u8()?;
                r.point()?;
                point_if(r, has & 0x80)
            },
            // A count and that many pad locations, then m_WhichEffect from 0x0B.
            Role::Transporter => |r, v| {
                for _ in 0..r.u8()? {
                    r.point()?;
                }
                which_effect(r, v)
            },
        }
    }
}

/// The base a part's class derives from (below AuScPart), which reads the fields its subclasses share:
/// - MeshBase: AuScMeshBase, the face list;
/// - Void, Barrier: AuScVoid and AuScBarrier, the face list and the tie to a part's state;
/// - Screen: AuScScreen, one quad face; Icon: AuScIcon, a screen that adds nothing;
/// - Station: AuScStation, a screen with an operator; Console: AuScConsole, an icon with a module;
/// - Post: AuScPost, an icon with an occupant position;
/// - StatePart: AuScStatePart, the state meshes;
/// - Path: AuScPath, a path segment and the tie; Fence: AuScFence, a segment and a style.
///
/// Their operator<<s, in that order: OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:9060, 23032, 25086,
/// 13957, 17136, 15825, 17216, 18331, 10536, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:24085, 26796.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    MeshBase,
    Void,
    Barrier,
    Screen,
    Icon,
    Station,
    Console,
    Post,
    StatePart,
    Path,
    Fence,
}

impl Family {
    pub fn name(self) -> &'static str {
        match self {
            Family::MeshBase => "meshBase",
            Family::Void => "void",
            Family::Barrier => "barrier",
            Family::Screen => "screen",
            Family::Icon => "icon",
            Family::Station => "station",
            Family::Console => "console",
            Family::Post => "post",
            Family::StatePart => "statePart",
            Family::Path => "path",
            Family::Fence => "fence",
        }
    }

    pub fn kind(self) -> PartKind {
        match self {
            Family::MeshBase | Family::Void | Family::Barrier => PartKind::List,
            Family::Screen | Family::Icon | Family::Station | Family::Console | Family::Post => PartKind::Quad,
            Family::StatePart => PartKind::State,
            Family::Path | Family::Fence => PartKind::Path,
        }
    }

    /// The fields the family reads after its geometry and before its subclasses'.
    fn fields(self) -> Option<Fields> {
        Some(match self {
            Family::MeshBase | Family::Screen | Family::Icon | Family::StatePart => return None,
            Family::Void => |r, _| tie(r).map(|_| ()),
            Family::Barrier => |r, v| {
                if tie(r)? & 0x40 != 0 {
                    silhouette3d(r, v >= 0x0d)?;
                }
                Ok(())
            },
            // Has-what (the operator position in the low 7 bits), m_Location, m_Module from 0x01, m_OperatorFacing at
            // 0x80.
            Family::Station => |r, v| {
                let has = r.u8()?;
                r.point()?;
                u16_since(r, v, 0x01)?;
                point_if(r, has & 0x80)
            },
            Family::Console => |r, v| u16_since(r, v, 0x01),
            Family::Post => |r, _| r.skip(1),
            // m_Segment: an AuScPathSeg from 0x09, a bare AuSegment before; the tie from 0x04.
            Family::Path => |r, v| {
                if v >= 0x09 {
                    path_seg(r)?;
                } else {
                    segment(r)?;
                }
                if v >= 0x04 {
                    tie(r)?;
                }
                Ok(())
            },
            // m_Segment, has-what (the style in the low 7 bits), m_DesignId (u32) at 0x80.
            Family::Fence => |r, _| {
                segment(r)?;
                if r.u8()? & 0x80 != 0 {
                    r.u32()?;
                }
                Ok(())
            },
        })
    }
}

#[derive(Clone, Copy)]
pub struct PartClass {
    /// The PART_TYPE enumerator without its Part_ prefix, which is also the class name without AuSc (auscparts.h).
    pub name: &'static str,
    pub family: Family,
    pub role: Option<Role>,
    /// The fields the class reads after its family's.
    own: Option<Fields>,
}

const POINT: usize = 24;

/// A point when the bit is set.
fn point_if(r: &mut Reader, bit: u8) -> Result<(), SohError> {
    if bit != 0 {
        r.point()?;
    }
    Ok(())
}

/// A u16 from this part version on.
fn u16_since(r: &mut Reader, v: u8, since: u8) -> Result<(), SohError> {
    if v >= since {
        r.u16()?;
    }
    Ok(())
}

fn which_effect(r: &mut Reader, v: u8) -> Result<(), SohError> {
    if v >= 0x0b {
        r.u8()?;
    }
    Ok(())
}

fn color(r: &mut Reader, _: u8) -> Result<(), SohError> {
    r.qcolor().map(|_| ())
}

fn string(r: &mut Reader, _: u8) -> Result<(), SohError> {
    r.qstring().map(|_| ())
}

/// AuScSilhouette3d::operator<< (OpenShoresMain@063e763 src/lib/math/auscsilhouette.cpp:305-317): the margin, then for
/// each of the XY, XZ and YZ images its max, its min and the image. ReadOld (OpenShoresMain@063e763
/// src/lib/math/auscsilhouette.cpp:319-331), for silhouettes written before part version 0x0D, has no margin.
pub fn silhouette3d(r: &mut Reader, with_margin: bool) -> Result<(), SohError> {
    if with_margin {
        r.f32()?;
    }
    for _plane in 0..3 {
        r.f64()?;
        r.f64()?;
        r.qimage()?;
    }
    Ok(())
}

/// A hull's or window's m_Silhouette: the current layout from 0x0D, the old one from 0x02, none before.
fn stored_silhouette(r: &mut Reader, v: u8) -> Result<(), SohError> {
    if v >= 0x02 {
        silhouette3d(r, v >= 0x0d)?;
    }
    Ok(())
}

/// AuSegment (OpenShoresMain@063e763 src/lib/math/ausegment.h:69-73): its two ends.
fn segment(r: &mut Reader) -> Result<(), SohError> {
    r.point()?;
    r.point()?;
    Ok(())
}

/// AuScPathSeg::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:138-160): has-what, the cost (0x01)
/// and lift id (0x02) as u16s, the segment, then the two stop names (0x04, 0x08). Bit 0x10 marks a ladder and adds
/// nothing.
fn path_seg(r: &mut Reader) -> Result<(), SohError> {
    let has = r.u8()?;
    for bit in [0x01, 0x02] {
        if has & bit != 0 {
            r.u16()?;
        }
    }
    segment(r)?;
    for bit in [0x04, 0x08] {
        if has & bit != 0 {
            r.qstring()?;
        }
    }
    Ok(())
}

/// Where a walk or ladder path's tie byte sits in its body: after m_Segment (see the path family).
pub fn path_tie_offset(body: &[u8], v: u8) -> Result<usize, SohError> {
    let mut r = Reader::new(body);
    if v >= 0x09 {
        path_seg(&mut r)?;
    } else {
        segment(&mut r)?;
    }
    Ok(r.pos)
}

/// The tie AuScVoid, AuScBarrier and AuScPath read: has-what (the part state in its low bits), u16 part id at 0x80.
fn tie(r: &mut Reader) -> Result<u8, SohError> {
    let has = r.u8()?;
    if has & 0x80 != 0 {
        r.u16()?;
    }
    Ok(has)
}

/// AuScDoor::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:11521-11630), after the state meshes.
fn door(r: &mut Reader, v: u8) -> Result<(), SohError> {
    if v < 0x06 {
        stored_silhouette(r, v)?;
        if v >= 0x03 {
            r.u8()?; // hull door
        }
        if v >= 0x04 {
            r.point()?;
            r.point()?;
        }
        return Ok(());
    }
    silhouette3d(r, v >= 0x0d)?;
    let has = r.u8()?;
    // m_DoorBits; before 0x0E, 0x01 (a hull door) carries no data.
    if v >= 0x0e && has & 0x01 != 0 {
        r.u8()?;
    }
    if has & 0x02 != 0 {
        r.qstring()?; // m_StopName
    }
    point_if(r, has & 0x04)?; // m_OpLoc1
    point_if(r, has & 0x08)?; // m_OpLoc2
    if has & 0x10 != 0 {
        r.u8()?; // m_Access
    }
    // From 0x12, 0x20 adds a u16 part id, which the game reads and drops (OpenShoresMain@063e763
    // src/lib/data/designs/auscparts.cpp:11547-11551). Before 0x0E it marks a locked door and carries no data.
    if v >= 0x12 && has & 0x20 != 0 {
        r.u16()?;
    }
    Ok(())
}

/// AuScLandingGear::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12467-12487): a silhouette per
/// state.
fn landing_gear(r: &mut Reader, v: u8) -> Result<(), SohError> {
    for _ in 0..r.u8()? {
        r.u8()?;
        silhouette3d(r, v >= 0x0d)?;
    }
    Ok(())
}

/// AuScLift::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12849-12894): m_Stop, has-what (the
/// stop count in the low 5 bits), each stop's name and matrix, m_GravityType at 0x80, m_GravityUp at 0x40, the path
/// segment list (u16 count) at 0x20. From 0x13 a settings byte follows m_Stop, which the game reads and drops
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12853-12857).
fn lift(r: &mut Reader, v: u8) -> Result<(), SohError> {
    r.qstring()?;
    if v >= 0x13 {
        r.u8()?;
    }
    let has = r.u8()?;
    for _ in 0..has & 0x1f {
        r.qstring()?;
        r.matrix()?;
    }
    if has & 0x80 != 0 {
        r.u8()?;
    }
    point_if(r, has & 0x40)?;
    if has & 0x20 != 0 {
        for _ in 0..r.u16()? {
            path_seg(r)?;
        }
    }
    Ok(())
}

/// AuScTurret::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20804-20836), after the state
/// meshes.
fn turret(r: &mut Reader, v: u8) -> Result<(), SohError> {
    r.point()?; // m_BaseAxis
    r.point()?; // m_BasePivot
    r.f32()?; // m_BasePivotMax
    r.f32()?; // m_BasePivotMin
    r.point()?; // m_GunAxis
    r.point()?; // m_GunEmitLoc
    r.point()?; // m_GunEmitVec
    r.point()?; // m_GunnerLocation
    let has = r.u8()?;
    r.point()?; // m_GunPivot
    r.f32()?; // m_GunPivotMax
    r.f32()?; // m_GunPivotMin
    u16_since(r, v, 0x01)?; // m_Module
    point_if(r, has & 0x80)?; // m_GunnerFacing
    point_if(r, has & 0x40) // m_GunSightLoc
}

/// AuScSite::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:25991-26025): has-what, then a byte
/// for each of bits 0x01-0x40 that is set.
fn site(r: &mut Reader, _: u8) -> Result<(), SohError> {
    let has = r.u8()?;
    // One at a time: a read past the end names the byte that isn't there.
    (0..(has & 0x7f).count_ones()).try_for_each(|_| r.u8().map(drop))
}

/// The placement spots, 92 and 93 (AuScItemSpot and AuScVehicleSpot, OpenShoresMain@063e763
/// src/lib/data/designs/auscparts.cpp:18898-18908, 19067-19074): an icon with a commodity (i16) and a rotation (f64),
/// and for the item spot a switch byte.
fn vehicle_spot(r: &mut Reader, _: u8) -> Result<(), SohError> {
    r.i16()?;
    r.f64()?;
    Ok(())
}
fn item_spot(r: &mut Reader, v: u8) -> Result<(), SohError> {
    vehicle_spot(r, v)?;
    r.i8()?;
    Ok(())
}

/// A part type's class by its PART_TYPE number (OpenShoresMain@063e763 src/lib/data/designs/auscparts.h:1327-1423,
/// AuScPart::Create at OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:131); None for an unknown type.
pub fn class_of(ty: u8) -> Option<PartClass> {
    const fn of(name: &'static str, family: Family) -> PartClass {
        PartClass { name, family, role: None, own: None }
    }
    fn own(name: &'static str, family: Family, own: Fields) -> PartClass {
        PartClass { own: Some(own), ..of(name, family) }
    }
    fn role(name: &'static str, family: Family, role: Role) -> PartClass {
        PartClass { role: Some(role), own: Some(role.fields()), ..of(name, family) }
    }
    use Family::*;
    use Role::*;
    Some(match ty {
        // AuScMesh (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:9676): from 0x0C to 0x0F, the id of the room
        // it lit (now its group).
        1 => own("Mesh", MeshBase, |r, v| if v < 0x10 { u16_since(r, v, 0x0c) } else { Ok(()) }),
        2 => of("DoorJig", MeshBase),
        3 => of("WindowJig", MeshBase),
        // AuScHull (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:9943).
        4 => own("Hull", MeshBase, stored_silhouette),
        // AuScRoom (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:10306): its old name before 0x10, its light
        // byte from 0x0C.
        5 => own("Room", MeshBase, |r, v| {
            if v < 0x10 {
                r.qstring()?;
            }
            if v >= 0x0c {
                r.u8()?;
            }
            Ok(())
        }),
        6 => own("Door", StatePart, door),
        // AuScWindow (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12281): the silhouette, then its old name
        // from 0x03 to 0x0F.
        7 => own("Window", MeshBase, |r, v| {
            stored_silhouette(r, v)?;
            if (0x03..0x10).contains(&v) {
                r.qstring()?;
            }
            Ok(())
        }),
        8 => own("LandingGear", StatePart, landing_gear),
        9 => own("Lift", StatePart, lift),
        10 => of("StatusAlert", Screen),
        // A u16 part id from 0x0A here, and from 0x05 in the two panels.
        11 => own("StatusLifeSupport", Screen, |r, v| u16_since(r, v, 0x0a)),
        12 => of("StatusMission", Screen),
        13 => own("PanelFTLDrive", Screen, |r, v| u16_since(r, v, 0x05)),
        14 => of("PanelLifeSupport", Screen),
        15 => of("PanelManeuverDrive", Screen),
        16 => of("PanelPowerPlant", Screen),
        17 => of("PanelSensor", Screen),
        18 => of("PanelShield", Screen),
        19 => own("PanelWeapon", Screen, |r, v| u16_since(r, v, 0x05)),
        20 => of("StationCommand", Station),
        21 => role("StationEngineer", Station, Engineer),
        22 => role("StationFireControl", Station, FireControl),
        23 => of("StationHelm", Station),
        24 => role("StationMedic", Station, Medic),
        25 => of("StationNavigator", Station),
        26 => of("StationPowerRelay", Station),
        27 => of("StationSensor", Station),
        28 => of("StationShield", Station),
        29 => role("StationTransporter", Station, Transporter),
        30 => of("ConsoleCommand", Console),
        31 => role("ConsoleEngineer", Console, Engineer),
        32 => role("ConsoleFireControl", Console, FireControl),
        33 => of("ConsoleHelm", Console),
        34 => role("ConsoleMedic", Console, Medic),
        35 => of("ConsoleNavigator", Console),
        36 => of("ConsolePowerRelay", Console),
        37 => of("ConsoleSensor", Console),
        38 => of("ConsoleShield", Console),
        39 => role("ConsoleTransporter", Console, Transporter),
        40 => of("EnvironmentVoid", Void),
        41 => of("Camera", Icon),
        42 => of("TroopPost", Post),
        43 => of("GroundVehicleParkingSpot", Icon),
        44 => of("SpaceVehicleParkingSpot", Icon),
        // AuScSpaceVehicleLauncher (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:19350): m_ExitLoc.
        45 => own("SpaceVehicleLauncher", Icon, |r, _| point_if(r, 1)),
        46 => of("BerthCapt", Icon),
        47 => of("BerthCrew", Icon),
        48 => of("BerthOfficer", Icon),
        49 => of("BerthPassenger", Icon),
        50 => of("BerthTroop", Icon),
        51 => of("GameTable", Icon),
        52 => of("ContrailEmitter", Icon),
        53 => of("HeadlightLens", MeshBase),
        // AuScNavLightLens (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20401): m_Color.
        54 => own("NavLightLens", MeshBase, color),
        // AuScRotatingBeaconLens (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20519): m_Color from 0x0E,
        // m_RotationAxis from 0x0A.
        55 => own("RotatingBeaconLens", MeshBase, |r, v| {
            if v >= 0x0e {
                r.qcolor()?;
            }
            point_if(r, (v >= 0x0a) as u8)
        }),
        // AuScStrobeLens (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20640): m_Color from 0x0E.
        56 => own("StrobeLens", MeshBase, |r, v| if v >= 0x0e { color(r, v) } else { Ok(()) }),
        57 => own("Turret", StatePart, turret),
        58 => of("PodBay", Icon),
        // AuScSketch (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21617): m_FilePath.
        59 => own("Sketch", Screen, string),
        60 => of("LaunchTubeJig", MeshBase),
        61 => of("CuttingJig", MeshBase),
        62 => of("SpaceVehicleLandingSystem", Icon),
        // AuScLightBulb (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:22013): m_Color, m_kL, m_kQ,
        // m_CosInnerCone, m_CosOuterCone.
        63 => own("LightBulb", Icon, |r, v| {
            color(r, v)?;
            for _ in 0..4 {
                r.f32()?;
            }
            Ok(())
        }),
        64 => of("StatusWorldMap", Screen),
        65 => of("Decal", MeshBase),
        66 => of("EmpireFlag", Screen),
        67 => of("EmpireName", Screen),
        68 => of("ShipName", Screen),
        69 => of("CaptName", Screen),
        70 => of("DecalJig", MeshBase),
        71 => of("HullVoid", Void),
        // AuScRoomVoid (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:23773): has-what (the gravity type in the
        // low nibble), m_GravityUp at 0x10, its old name at 0x20 before 0x10, m_Access at 0x40.
        72 => own("RoomVoid", Void, |r, v| {
            let has = r.u8()?;
            point_if(r, has & 0x10)?;
            if v < 0x10 && has & 0x20 != 0 {
                r.qstring()?;
            }
            if has & 0x40 != 0 {
                r.u8()?;
            }
            Ok(())
        }),
        73 => of("PathWalk", Path),
        // AuScPathLadder (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:24820): m_Facing.
        74 => own("PathLadder", Path, |r, _| point_if(r, 1)),
        75 => of("PanelCapacitor", Screen),
        76 => of("WaterVehicleParkingSpot", Icon),
        77 => of("Barrier", Barrier),
        78 => of("RocketParkingSpot", Icon),
        79 => own("Site", MeshBase, site),
        // AuScTree, AuScShrub (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:26497, 26639): m_PlantCID.
        80 => own("Tree", Icon, |r, v| u16_since(r, v, 0)),
        81 => own("Shrub", Icon, |r, v| u16_since(r, v, 0)),
        82 => of("Fence", Fence),
        83 => of("CitizenPost", Post),
        84 => of("LivestockPost", Post),
        85 => of("SpacecraftParkingSpot", Icon),
        86 => of("StationDesigner", Station),
        // AuScLightLens (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20285): m_Color.
        87 => own("LightLens", MeshBase, color),
        // AuScBerthName (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:28674): m_PartId.
        88 => own("BerthName", Screen, |r, v| u16_since(r, v, 0)),
        89 => of("BuildZone", MeshBase),
        // The game's item and vehicle spots (Part_ItemSpot = 92, Part_VehicleSpot, OpenShoresMain@063e763
        // src/lib/data/designs/auscparts.h:1419-1420; AuScPart::Create, OpenShoresMain@063e763
        // src/lib/data/designs/auscparts.cpp:225-228). read_parts reads a stored 90 or 91 at part version 0x12 or later as
        // these (StarshipPartType, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:782-792).
        92 => own("ItemSpot", Icon, item_spot),
        93 => own("VehicleSpot", Icon, vehicle_spot),
        // AuScOldPlan (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:28326-28362; AuScPart::Create, :321-322):
        // an icon carrying an old ship design (old_plan.rs).
        94 => own("OldPlan", Icon, |r, _| skip_old_plan_record(r)),
        _ => return None,
    })
}

/// A part type's name, "?" for an unknown one.
pub fn part_type_name(ty: u8) -> &'static str {
    class_of(ty).map_or("?", |c| c.name)
}

/// The types whose class has this family, ascending: SCREEN_PART_TYPES (status screens, panels and the like: a quad plus
/// fields), STATION_PART_TYPES and CONSOLE_PART_TYPES in the TypeScript core.
pub fn part_types_of(family: Family) -> impl Iterator<Item = u8> {
    (0..=u8::MAX).filter(move |t| class_of(*t).is_some_and(|c| c.family == family))
}

/// The base a part type's class derives from; None for an unknown type.
pub fn part_family(ty: u8) -> Option<Family> {
    class_of(ty).map(|c| c.family)
}

/// The kind of body a part of this type has; None for an unknown type.
pub fn part_kind_of(ty: u8) -> Option<PartKind> {
    part_family(ty).map(Family::kind)
}

// ------------------------------------------------------------------ station layout

/// Offsets of the fields in a station's or console's suffix (the bytes after its quad), in the order AuScStation and
/// AuScConsole and their role subclasses read them. Offsets may run past the end of a short suffix: callers check that
/// a field fits. Shared by the settings and transform code.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct StationLayout {
    /// The console type with the same controls: the type itself for a console, the matching console for a station.
    pub kind: u8,
    /// Has-what byte: posture in the low 7 bits, 0x80 when a facing is stored (stations).
    pub posture: Option<usize>,
    /// Operator location point (stations).
    pub operator: Option<usize>,
    /// u16 module id (part version >= 0x01).
    pub module: Option<usize>,
    /// Operator facing point, when stored (stations).
    pub facing: Option<usize>,
    /// Where the role's fields begin.
    pub extras: usize,
    /// Fire control: weapon emit point.
    pub emit: Option<usize>,
    /// Medic: has-what byte (patient posture, 0x80 when a patient facing is stored).
    pub patient_posture: Option<usize>,
    /// Medic: patient location point, and patient facing point when stored.
    pub patient: Option<usize>,
    pub patient_facing: Option<usize>,
    /// Transporter: pad points (the count byte is at `extras`).
    pub pads: Vec<usize>,
    /// u8 effect index (part version >= 0x0B; engineer, fire control, transporter).
    pub effect: Option<usize>,
}

/// The role of a station or console type; None when it has none or is neither.
pub fn station_role(ty: u8) -> Option<Role> {
    class_of(ty).and_then(|c| c.role)
}

/// None for a type that is no station or console, and for an empty station suffix.
pub fn station_layout(ty: u8, v: u8, b: &[u8]) -> Option<StationLayout> {
    let c = class_of(ty).filter(|c| matches!(c.family, Family::Station | Family::Console))?;
    let is_station = c.family == Family::Station;
    // The console of each station type with the same controls (StationCommand 20 and ConsoleCommand 30, ...).
    // StationDesigner has no console: 96, which is no part type, keeps it apart from every console.
    let kind = if is_station { ty + 10 } else { ty };
    let mut out = StationLayout { kind, ..StationLayout::default() };
    let mut at = 0;
    if is_station {
        b.first()?;
        out.posture = Some(0);
        out.operator = Some(1);
        at = 1 + POINT;
    }
    if v >= 0x01 {
        out.module = Some(at);
        at += 2;
    }
    if is_station && b[0] & 0x80 != 0 {
        out.facing = Some(at);
        at += POINT;
    }
    out.extras = at;
    match c.role {
        Some(Role::FireControl) => {
            out.emit = Some(at);
            at += POINT;
        }
        Some(Role::Medic) => {
            out.patient_posture = Some(at);
            if let Some(has) = b.get(at) {
                out.patient = Some(at + 1);
                out.patient_facing = (has & 0x80 != 0).then_some(at + 1 + POINT);
            }
        }
        Some(Role::Transporter) => match b.get(at) {
            Some(&pads) => {
                out.pads = (0..pads as usize).map(|i| at + 1 + POINT * i).collect();
                at += 1 + POINT * pads as usize;
            }
            None => at = b.len(),
        },
        _ => {}
    }
    if v >= 0x0b && c.role.is_some_and(|r| r != Role::Medic) {
        out.effect = Some(at);
    }
    Some(out)
}

// ------------------------------------------------------------------ header

/// AuScPart::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:475-519): the bits byte holds the
/// version in its high nibble, or 0xF and a version byte after it once versions reached 15; a nibble of 7 is a mis-saved
/// 5. Then the architect from 0x03 and the group from 0x10. From 0x12 a 64-bit Steam id stands in place of the u32
/// architect id, and the game drops it. Unlike the game, the "Human" architect is kept as it is, so the bytes
/// round-trip.
pub fn read_part_header(r: &mut Reader) -> Result<PartHeader, SohError> {
    let first = r.u8()?;
    let long_bits = first >> 4 == 0x0f;
    let version = match first >> 4 {
        0x0f => r.u8()?,
        0x07 => 0x05,
        v => v,
    };
    if version > PART_MAX_VERSION {
        return Err(SohError::new(format!(
            "part version 0x{version:x} is not supported (newest known 0x{PART_MAX_VERSION:x}); this file was saved by a newer game build"
        )));
    }
    let mut h = PartHeader { bits: first & 0x0f, version, long_bits, arch_id: 0, steam_id: 0, arch_name: None, group: None };
    if version >= 0x12 {
        h.steam_id = r.i64()?;
    } else if version >= 0x03 {
        h.arch_id = r.u32()?;
    }
    if version >= 0x03 {
        h.arch_name = r.qstring()?;
    }
    if version >= 0x10 {
        h.group = r.qstring()?;
    }
    Ok(h)
}

pub fn write_part_header(w: &mut Writer, h: &PartHeader) -> Result<(), SohError> {
    if h.long_bits {
        w.u8(0xf0 | (h.bits & 0x0f));
        w.u8(h.version);
    } else {
        if h.version > 0x0f {
            return Err(SohError::new(format!("short-form part header cannot hold version 0x{:x}", h.version)));
        }
        w.u8(h.version << 4 | (h.bits & 0x0f));
    }
    if h.version >= 0x12 {
        w.i64(h.steam_id);
    } else if h.version >= 0x03 {
        w.u32(h.arch_id);
    }
    if h.version >= 0x03 {
        w.qstring(h.arch_name.as_deref());
    }
    if h.version >= 0x10 {
        w.qstring(h.group.as_deref());
    }
    Ok(())
}

// ------------------------------------------------------------------ reading and writing a part

/// Header plus type-specific body; id and type have already been consumed.
pub fn read_part(r: &mut Reader, id: PartId, ty: u8) -> Result<Part, SohError> {
    read_part_inner(r, id, ty).map_err(|e| SohError { message: format!("part {id} ({}, type {ty}): {}", part_type_name(ty), e.message), ..e })
}

/// A state part's m_State, and what `each` makes of each of its states: a count, then each one's id and its face list,
/// which `each` reads.
pub fn read_states<T>(r: &mut Reader, mut each: impl FnMut(&mut Reader, StateId) -> Result<T, SohError>) -> Result<(StateId, Box<[T]>), SohError> {
    let (current, states) = (StateId(r.u8()?), r.u8()?);
    let all = (0..states).map(|_| {
        let state = StateId(r.u8()?);
        each(r, state)
    });
    Ok((current, all.collect::<Result<_, _>>()?))
}

/// More than a part takes beside its geometry, its names and its raw bytes.
const PART_ROOM: usize = 1 << 10;

fn read_part_inner(r: &mut Reader, id: PartId, ty: u8) -> Result<Part, SohError> {
    room(PART_ROOM, r.data.len() - r.pos)?;
    let header = read_part_header(r)?;
    let v = header.version;
    let Some(c) = class_of(ty) else {
        return Err(SohError::new(format!("part type {ty} (?) is not supported at offset {}", r.pos)));
    };
    // The geometry the family reads first, then the fields after it, which are kept as they are.
    enum Geometry {
        One(Arc<Mesh>),
        States(StateId, Box<[StateMesh]>),
        None,
    }
    let kind = c.family.kind();
    let geometry = match kind {
        PartKind::List => Geometry::One(read_face_list(r)?),
        PartKind::Quad => Geometry::One(read_quad(r)?),
        PartKind::State => {
            let (current, meshes) = read_states(r, |r, state| Ok(StateMesh { state, mesh: read_face_list(r)? }))?;
            Geometry::States(current, meshes)
        }
        PartKind::Path => Geometry::None,
    };
    let start = r.pos;
    for f in [c.family.fields(), c.own].into_iter().flatten() {
        f(r, v)?;
    }
    let rest = Bytes::from(r.since(start));
    let body = match geometry {
        Geometry::One(mesh) if kind == PartKind::Quad => PartBody::Quad { mesh, suffix: rest },
        Geometry::One(mesh) => PartBody::List { mesh, suffix: rest },
        Geometry::States(current, meshes) => PartBody::State(Arc::new(StateBody { current, meshes, rest, memo: OnceLock::new() })),
        Geometry::None => PartBody::Path(rest),
    };
    Ok(Part { rev: Rev::mint(), id, ty, stored_ty: None, read_version: Some(v), header, body, memo: OnceLock::new() })
}

/// Refuses the bytes after a part's geometry when they aren't the fields a part of this type and version has, whole.
pub fn check_fields(ty: u8, version: u8, b: &[u8]) -> Result<(), SohError> {
    let (r, c) = (&mut Reader::new(b), class_of(ty));
    for f in c.iter().flat_map(|c| [c.family.fields(), c.own]).flatten() {
        f(r, version)?;
    }
    if r.pos == b.len() { Ok(()) } else { Err(SohError::new("it has bytes past its last field")) }
}

/// Header plus body; no id or type.
pub fn write_part(w: &mut Writer, p: &Part) -> Result<(), SohError> {
    let whose = || format!("part {} ({}, type {}): ", p.id, part_type_name(p.ty), p.ty);
    let version = p.header.version;
    match p.read_version {
        Some(read) if version != read => {
            return Err(SohError::new(format!(
                "{}was read at part version 0x{read:x} and cannot be written as 0x{version:x} (its raw fields keep the old layout)",
                whose()
            )));
        }
        None if version != PART_WRITE_VERSION => {
            return Err(SohError::new(format!(
                "{}a newly built part is written at part version 0x{PART_WRITE_VERSION:x}, not 0x{version:x} (its fields are laid out for that version)",
                whose()
            )));
        }
        _ => {}
    }
    write_part_header(w, &p.header)?;
    match &p.body {
        PartBody::List { mesh, suffix } => {
            write_face_list(w, mesh, FaceListMode::Old)?;
            w.raw(suffix);
        }
        PartBody::Quad { mesh, suffix } => {
            write_quad(w, mesh);
            w.raw(suffix);
        }
        PartBody::State(s) => write_state_body(w, s)?,
        PartBody::Path(body) => w.raw(body),
    }
    Ok(())
}

/// A state part's body whole, as the file has it.
pub fn write_state_body(w: &mut Writer, s: &StateBody) -> Result<(), SohError> {
    let count = u8::try_from(s.meshes.len()).map_err(|_| SohError::new(format!("u8 value {} out of range", s.meshes.len())))?;
    w.raw(&[s.current.0, count]);
    for m in &s.meshes {
        w.u8(m.state.0);
        write_face_list(w, &m.mesh, FaceListMode::Old)?;
    }
    w.raw(&s.rest);
    Ok(())
}

/// About how many bytes a part takes in the file, a little more than it does: for reserving the writer's room once.
pub fn part_room(p: &Part) -> usize {
    let name = |s: &Option<QStr>| 4 + s.as_ref().map_or(0, |s| s.len() * 2);
    let body = match &p.body {
        PartBody::List { mesh, suffix } => written_len(mesh, false) + suffix.len(),
        PartBody::Quad { mesh, suffix } => written_len(mesh, true) + suffix.len(),
        PartBody::State(s) => 2 + s.meshes.iter().map(|m| 1 + written_len(&m.mesh, false)).sum::<usize>() + s.rest.len(),
        PartBody::Path(b) => b.len(),
    };
    3 + 2 + 8 + name(&p.header.arch_name) + name(&p.header.group) + body
}

// ------------------------------------------------------------------ the part list

/// The Hazeron Starship numbering of the placement spots: the game reads a stored 90 or 91 as Part_ItemSpot (92) or
/// Part_VehicleSpot (93) when the two bytes after the type mark part version 0x12 or later (a high nibble of 0xF, then a
/// version byte of 0x12 or more; StarshipPartType, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:782-792).
/// Otherwise AuScPart::Create has no class for 90 or 91, and AuScParts::operator<< warns and reads on
/// (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:811-821), out of step with the file.
fn starship_spot(stored: u8) -> Option<u8> {
    match stored {
        90 => Some(part_types::ITEM_SPOT),
        91 => Some(part_types::VEHICLE_SPOT),
        _ => None,
    }
}
const FIRST_STARSHIP_PART_VERSION: u8 = 0x12;

/// AuScParts::operator<< (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:794-833): a u16 count, then each
/// part's id (u16), type (u8) and the part. A part of a type this tool has no layout for ends the read here: a part's
/// length isn't stored, so nothing after it can be found. A stored 90 or 91 is read as the game reads it, and refused
/// where the game has no class for it.
pub fn read_parts(r: &mut Reader) -> Result<Vec<Arc<Part>>, SohError> {
    let count = r.u16()?;
    let mut parts = Vec::with_capacity(count.into());
    for _ in 0..count {
        let id = PartId(r.u16()?);
        let stored = r.u8()?;
        let at = r.pos;
        let spot = starship_spot(stored);
        if spot.is_some() {
            // The game's test: a high nibble of 0xF, then a version byte of 0x12 or more. Bytes that run out are left
            // for read_part to report.
            let mut h = r.clone();
            let starship = guarded(|| Ok(Some(h.u8()? >> 4 == 0x0f && h.u8()? >= FIRST_STARSHIP_PART_VERSION)), None)?;
            if starship == Some(false) {
                return Err(SohError::new(format!(
                    "part {id} at byte {at} has type {stored}, which the game reads as a placement spot only at part version 0x12 or newer, and this part is older, so it can't be read"
                )));
            }
        }
        let ty = spot.unwrap_or(stored);
        if class_of(ty).is_none() {
            return Err(SohError::new(format!(
                "part {id} at byte {at} has type {ty}, which this tool doesn't know; the file was probably saved by a newer game build, and the part can't be read without knowing its layout"
            )));
        }
        let mut part = read_part(r, id, ty)?;
        part.stored_ty = spot.map(|_| stored);
        parts.push(Arc::new(part));
    }
    Ok(parts)
}

/// Writes the part list. `on_part` gets each part's place in it and its byte range in `w`, from its type byte to its
/// end.
pub fn write_parts(w: &mut Writer, parts: &PartList, mut on_part: impl FnMut(usize, std::ops::Range<usize>)) -> Result<(), SohError> {
    let count = u16::try_from(parts.len()).map_err(|_| SohError::new(format!("too many parts ({})", parts.len())))?;
    w.u16(count);
    for (i, p) in parts.iter().enumerate() {
        w.u16(p.id.0);
        let start = w.len();
        w.u8(p.stored_ty.unwrap_or(p.ty));
        write_part(w, p)?;
        on_part(i, start..w.len());
    }
    Ok(())
}

#[cfg(any(test, feature = "test-support"))]
pub(crate) mod tests {
    use super::*;
    use crate::format::geometry::tests::every_type;

    fn said<T>(r: Result<T, SohError>) -> String {
        r.err().map_or("it read".to_owned(), |e| e.message)
    }
    /// A long header at this version, with an architect and a group where the version has them.
    fn header(w: &mut Writer, v: u8) {
        w.raw(&[0xf0, v]);
        if v >= 0x12 {
            w.i64(76_561_190_000_000_001);
        } else if v >= 0x03 {
            w.u32(5);
        }
        if v >= 0x03 {
            w.qstring(Some(&[65]));
        }
        if v >= 0x10 {
            w.qstring(Some(&[66, 67]));
        }
    }
    /// A screen's quad: no attributes, six plain corners.
    fn quad() -> Vec<u8> {
        let mut b = vec![0];
        (0..6u8).for_each(|k| b.extend([k; 56].iter().chain(&[0])));
        b
    }
    /// A part's bytes from its header on: its geometry, then `fields`.
    pub(crate) fn part(ty: u8, v: u8, fields: &[u8]) -> Vec<u8> {
        let mut w = Writer::new();
        header(&mut w, v);
        match part_kind_of(ty) {
            Some(PartKind::List) => w.raw(&every_type()),
            Some(PartKind::Quad) => w.raw(&quad()),
            Some(PartKind::State) => {
                w.raw(&[7, 2, 3]);
                w.raw(&every_type());
                w.raw(&[4, 0, 0, 0, 0]);
            }
            _ => {}
        }
        w.raw(fields);
        w.buf
    }
    /// A silhouette with no images, and its margin when it has one.
    fn silhouette(margin: bool) -> usize {
        3 * (8 + 8 + 4) + if margin { 4 } else { 0 }
    }

    /// Every type at these versions with its has-what bytes `has`: how many bytes of fields the game reads after the
    /// geometry, counted by hand from its operator<<s. Strings and counts are 0 where the filler is 0.
    #[test]
    fn each_type_reads_as_many_bytes_as_the_games_reader() {
        let s = silhouette;
        // (type, version, the fields' first bytes, how many bytes there are). The filler after them is 0.
        let cases: Vec<(u8, u8, Vec<u8>, usize)> = vec![
            (1, 0x0b, vec![], 0), (1, 0x0c, vec![], 2), (1, 0x0f, vec![], 2), (1, 0x10, vec![], 0),
            (4, 1, vec![], 0), (4, 2, vec![], s(false)), (4, 0x0c, vec![], s(false)), (4, 0x0d, vec![], s(true)),
            (5, 0x0b, vec![], 4), (5, 0x0c, vec![], 5), (5, 0x10, vec![], 1),
            (6, 1, vec![], 0), (6, 2, vec![], s(false)), (6, 3, vec![], s(false) + 1), (6, 4, vec![], s(false) + 49), (6, 6, vec![], s(false) + 1), (6, 0x0d, vec![], s(true) + 1),
            (7, 2, vec![], s(false)), (7, 3, vec![], s(false) + 4), (7, 0x10, vec![], s(true)),
            (8, 0x0c, vec![2], 1 + 2 * (1 + s(false))), (8, 0x0d, vec![1], 1 + 1 + s(true)),
            (9, 0x11, vec![0, 0, 0, 0, 0xe2], 4 + 1 + 2 * (4 + 1) + 1 + 24 + 2), (9, 0x13, vec![0, 0, 0, 0, 9, 0x01], 4 + 1 + 1 + 5),
            (10, 0x11, vec![], 0), (11, 9, vec![], 0), (11, 0x0a, vec![], 2), (13, 4, vec![], 0), (13, 5, vec![], 2), (19, 5, vec![], 2),
            (20, 0, vec![0], 25), (20, 1, vec![0x80], 25 + 2 + 24), (21, 0x0a, vec![], 27), (21, 0x0b, vec![], 28),
            (22, 0x0a, vec![], 27 + 24), (22, 0x0b, vec![0x80], 27 + 24 + 24 + 1), (24, 0x11, vec![], 27 + 25), (29, 0x11, vec![], 27 + 1 + 1),
            (30, 0, vec![], 0), (30, 1, vec![], 2), (32, 0x0b, vec![], 2 + 24 + 1), (34, 0x11, vec![0, 0, 0x80], 2 + 1 + 48), (39, 0x0b, vec![0, 0, 3], 2 + 1 + 72 + 1), (39, 0x0a, vec![0, 0, 3], 2 + 1 + 72),
            (40, 0x11, vec![0], 1), (71, 0x11, vec![0xff], 3), (72, 0x11, vec![0, 0x70], 2 + 24 + 1), (72, 0x0f, vec![0, 0x70], 2 + 24 + 4 + 1),
            (41, 0x11, vec![], 0), (42, 0x11, vec![], 1), (45, 0x11, vec![], 24),
            (54, 0x11, vec![], 11), (55, 9, vec![], 0), (55, 0x0a, vec![], 24), (55, 0x0e, vec![], 35), (56, 0x0d, vec![], 0), (56, 0x0e, vec![], 11),
            (57, 0, vec![], 6 * 24 + 8 + 1 + 24 + 8), (57, 1, vec![], 6 * 24 + 8 + 1 + 24 + 8 + 2),
            (59, 0x11, vec![], 4), (63, 0x11, vec![], 27),
            (73, 3, vec![], 48), (73, 4, vec![], 49), (73, 9, vec![0x1f], 1 + 4 + 48 + 8 + 1), (74, 0x11, vec![0x10], 1 + 48 + 1 + 24),
            (77, 0x0c, vec![0xc0], 3 + s(false)), (77, 0x0d, vec![0x40], 1 + s(true)), (77, 0x11, vec![0x3f], 1),
            (79, 0x11, vec![0xff], 8), (79, 0x11, vec![0x80], 1), (80, 0x11, vec![], 2), (82, 0x11, vec![], 49), (87, 0x11, vec![], 11), (88, 0x11, vec![], 2), (89, 0x11, vec![], 0),
            (92, 0x12, vec![], 11), (93, 0x12, vec![], 10), (94, 0x11, vec![1], 1 + 4 + 24 + 4 + 4 + 4), (94, 0x11, vec![3], 1 + 4 + 24 + 4 + 4 + 4 + 5 + 96 + 8 + 1),
        ];
        for (ty, v, first, n) in cases {
            let mut fields = first.clone();
            fields.resize(n.max(first.len()) + 40, 0);
            let b = part(ty, v, &fields);
            let mut r = Reader::new(&b);
            let p = read_part(&mut r, PartId(9), ty).unwrap_or_else(|e| panic!("{}", e.message));
            assert_eq!(r.pos, b.len() - 40, "type {ty} at version {v:#x}: not its {n} bytes");
            let mut w = Writer::new();
            assert_eq!(write_part(&mut w, &p), Ok(()));
            assert_eq!(w.buf, b[..r.pos], "type {ty} at version {v:#x}");
            assert!(part_room(&p) >= w.len() && part_room(&p) < w.len() + 64);
        }
    }

    #[test]
    fn a_door_reads_its_flags_by_version() {
        let s = silhouette(true);
        let fields = |has: u8| [vec![0; s], vec![has], vec![0; 100]].concat();
        let read_len = |v: u8, has: u8| {
            let b = part(6, v, &fields(has));
            let mut r = Reader::new(&b);
            assert!(read_part(&mut r, PartId(1), 6).is_ok());
            r.pos + s + 101 - b.len()
        };
        assert_eq!([0x0d, 0x0e, 0x11, 0x12].map(|v| read_len(v, 0x01) - s - 1), [0, 1, 1, 1]);
        assert_eq!([0x0d, 0x0e, 0x11, 0x12].map(|v| read_len(v, 0x20) - s - 1), [0, 0, 0, 2]);
        assert_eq!([0x0d, 0x12].map(|v| read_len(v, 0x1e) - s - 1), [4 + 48 + 1; 2]);
    }

    #[test]
    fn a_state_part_has_its_meshes_and_the_bytes_after_them() {
        let b = part(57, 0x11, &[5; 187]);
        let p = read_part(&mut Reader::new(&b), PartId(1), 57).unwrap();
        let PartBody::State(s) = &p.body else { panic!("not a state part") };
        assert_eq!((s.current.0, s.meshes.len(), s.meshes[0].state.0, s.meshes[1].state.0, s.rest.len()), (7, 2, 3, 4, 187));
        assert_eq!(p.meshes().map(|m| m.faces()).collect::<Vec<_>>(), [5, 0]);
        // Its body whole is the file's bytes after the header.
        let mut w = Writer::new();
        assert_eq!(write_state_body(&mut w, s), Ok(()));
        assert!(b.ends_with(&w.buf));
        assert_eq!(b.len() - w.len(), 2 + 4 + 6 + 8);
    }

    #[test]
    fn headers_keep_what_their_version_stores() {
        for v in [0, 2, 3, 0x0f, 0x10, 0x11, 0x12, 0x13] {
            let mut w = Writer::new();
            header(&mut w, v);
            let h = read_part_header(&mut Reader::new(&w.buf)).unwrap();
            assert_eq!((h.version, h.long_bits), (v, true));
            assert_eq!((h.arch_id, h.steam_id), (if (3..0x12).contains(&v) { 5 } else { 0 }, if v >= 0x12 { 76_561_190_000_000_001 } else { 0 }));
            assert_eq!((h.arch_name.is_some(), h.group.is_some()), (v >= 3, v >= 0x10));
            let mut again = Writer::new();
            assert_eq!(write_part_header(&mut again, &h), Ok(()));
            assert_eq!(again.buf, w.buf);
        }
        // The short form, and its 7 that stands for a 5.
        let h = read_part_header(&mut Reader::new(&[0x23])).unwrap();
        assert_eq!((h.bits, h.version, h.long_bits), (3, 2, false));
        let b = [0x7a, 0, 0, 0, 1, 0xff, 0xff, 0xff, 0xff];
        let h = read_part_header(&mut Reader::new(&b)).unwrap();
        assert_eq!((h.bits, h.version), (0x0a, 5));
        let mut w = Writer::new();
        assert_eq!(write_part_header(&mut w, &h), Ok(()));
        assert_eq!(w.buf[0], 0x5a);
        assert_eq!(said(write_part_header(&mut w, &PartHeader { version: 0x10, ..h })), "short-form part header cannot hold version 0x10");
        assert_eq!(said(read_part_header(&mut Reader::new(&[0xf0, 0x14]))), "part version 0x14 is not supported (newest known 0x13); this file was saved by a newer game build");
    }

    #[test]
    fn a_part_is_written_at_the_version_its_fields_are_laid_out_for() {
        let mut p = read_part(&mut Reader::new(&part(1, 0x0c, &[0, 5])), PartId(3), 1).unwrap();
        p.header.version = 0x11;
        assert_eq!(said(write_part(&mut Writer::new(), &p)), "part 3 (Mesh, type 1): was read at part version 0xc and cannot be written as 0x11 (its raw fields keep the old layout)");
        p.read_version = None;
        assert_eq!(write_part(&mut Writer::new(), &p), Ok(()));
        p.header.version = 0x12;
        assert_eq!(said(write_part(&mut Writer::new(), &p)), "part 3 (Mesh, type 1): a newly built part is written at part version 0x11, not 0x12 (its fields are laid out for that version)");
    }

    fn list(parts: &[(u16, u8, Vec<u8>)]) -> Vec<u8> {
        let mut w = Writer::new();
        w.u16(parts.len() as u16);
        for (id, ty, b) in parts {
            w.u16(*id);
            w.u8(*ty);
            w.raw(b);
        }
        w.buf
    }

    #[test]
    fn a_list_keeps_its_order_its_ids_and_the_types_as_stored() {
        let spot = [0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 1];
        let b = list(&[(9, 1, part(1, 0x11, &[])), (3, 90, part(92, 0x12, &spot)), (3, 91, part(93, 0x13, &spot[..10])), (4, 92, part(92, 0x11, &spot))]);
        let parts = PartList::new(read_parts(&mut Reader::new(&b)).unwrap().into());
        assert_eq!(parts.iter().map(|p| (p.id.0, p.ty, p.stored_ty)).collect::<Vec<_>>(), [(9, 1, None), (3, 92, Some(90)), (3, 93, Some(91)), (4, 92, None)]);
        let (mut w, mut at) = (Writer::new(), vec![]);
        assert_eq!(write_parts(&mut w, &parts, |i, r| at.push((i, r))), Ok(()));
        assert_eq!(w.buf, b);
        assert_eq!((at.len(), at[0].1.start, b[at[1].1.start], at[3].1.end), (4, 4, 90, b.len()));
        // An edit's list: the replaced part alone is another, and the list has a number of its own.
        let p = Arc::new(read_part(&mut Reader::new(&part(1, 0x11, &[])), PartId(77), 1).unwrap());
        let next = parts.with_replaced(&[(2, p)]);
        assert!(next.rev() != parts.rev() && next.len() == 4 && next.get(2).is_some_and(|p| p.id == PartId(77)));
        assert!((0..4).all(|i| (i == 2) != Arc::ptr_eq(next.get(i).unwrap(), parts.get(i).unwrap())));
    }

    #[test]
    fn a_part_that_cannot_be_read_is_refused_by_name() {
        let unknown = "which this tool doesn't know; the file was probably saved by a newer game build, and the part can't be read without knowing its layout";
        for ty in [0, 95, 255] {
            assert_eq!(said(read_parts(&mut Reader::new(&list(&[(8, ty, vec![])])))), format!("part 8 at byte 5 has type {ty}, {unknown}"));
        }
        for h in [part(92, 0x11, &[]), vec![0x90, 0x12]] {
            assert_eq!(
                said(read_parts(&mut Reader::new(&list(&[(8, 90, h)])))),
                "part 8 at byte 5 has type 90, which the game reads as a placement spot only at part version 0x12 or newer, and this part is older, so it can't be read"
            );
        }
        // A spot whose header runs out is the reader's to report.
        assert_eq!(said(read_parts(&mut Reader::new(&list(&[(8, 91, vec![0xf0])])))), "part 8 (VehicleSpot, type 93): the data ends early, at offset 6");
        let mut face = part(4, 1, &[]);
        let at = face.len() - every_type().len() + 4;
        face[at] = 9;
        assert_eq!(said(read_parts(&mut Reader::new(&list(&[(2, 4, face)])))), format!("part 2 (Hull, type 4): invalid face type 9 at offset {}", 5 + at + 1));
        assert_eq!(said(read_part(&mut Reader::new(&[0]), PartId(1), 90)), "part 1 (?, type 90): part type 90 (?) is not supported at offset 1");
    }

    #[test]
    fn a_stations_fields_are_where_its_flags_put_them() {
        let l = station_layout(24, 0x11, &[&[0x80][..], &[0; 50], &[0x81], &[0; 48]].concat()).unwrap();
        assert_eq!((l.kind, l.posture, l.operator, l.module, l.facing, l.extras), (34, Some(0), Some(1), Some(25), Some(27), 51));
        assert_eq!((l.patient_posture, l.patient, l.patient_facing, l.effect), (Some(51), Some(52), Some(76), None));
        let l = station_layout(39, 0x0b, &[0, 0, 2]).unwrap();
        assert_eq!((l.kind, l.posture, l.module, l.extras, l.pads, l.effect), (39, None, Some(0), 2, vec![3, 27], Some(51)));
        let l = station_layout(32, 0, &[]).unwrap();
        assert_eq!((l.module, l.emit, l.effect, l.extras), (None, Some(0), None, 0));
        assert_eq!(station_layout(86, 0x11, &[0]).map(|l| l.kind), Some(96));
        // A transporter cut before its count: the effect is past its end.
        assert_eq!(station_layout(29, 0x11, &[0; 27]).map(|l| (l.pads.len(), l.effect)), Some((0, Some(27))));
        assert!(station_layout(20, 0x11, &[]).is_none() && station_layout(10, 0x11, &[0]).is_none() && station_layout(90, 0x11, &[0]).is_none());
        assert_eq!((station_role(22), station_role(20), station_role(1)), (Some(Role::FireControl), None, None));
    }

    #[test]
    fn the_families_have_their_types() {
        assert_eq!(part_types_of(Family::Screen).collect::<Vec<_>>(), [10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 59, 64, 66, 67, 68, 69, 75, 88]);
        assert_eq!(part_types_of(Family::Station).collect::<Vec<_>>(), [20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 86]);
        assert!(part_types_of(Family::Console).eq(30..40));
        assert_eq!((part_kind_of(73), part_kind_of(90), part_family(77)), (Some(PartKind::Path), None, Some(Family::Barrier)));
    }

    #[test]
    fn a_path_ties_after_its_segment() {
        assert_eq!(path_tie_offset(&[0; 48], 8), Ok(48));
        assert_eq!(path_tie_offset(&[&[0x07][..], &[0; 100]].concat(), 9), Ok(1 + 4 + 48 + 4));
        assert_eq!(said(path_tie_offset(&[0; 20], 8)), "the data ends early, at offset 16");
    }
}
