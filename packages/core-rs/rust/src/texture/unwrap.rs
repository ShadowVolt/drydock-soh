// SPDX-License-Identifier: MIT
//! Unwrap, seams and pins by hand. Unwrap lays the picked faces' UVs again as one undo step: by default the conformal
//! unwrap (LSCM, then the as-rigid-as-possible relax, "Even out stretch"), cut into islands at the current breaks and at
//! seams marked by hand; or one of the game's own methods (By Facing, By Face, Edges: ported number for number) or a
//! projection from a view. Islands keep their size in texture units, and on a picture or sheet piece they are packed inside
//! its region. On authored pixels the look is kept (look.rs). Seams and pins are companion entries (surface_uv.rs); marking
//! or pinning changes no UV.

// A comparison is written as the original has it: a NaN goes where it went.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use crate::companion::surface::surface_of;
use crate::companion::surface_uv::{mesh_faces, pin_holds, seam_on, uv_on};
use crate::companion::{Companion, CompanionKey, MeshRef, PendingSeam, SurfaceEntry, Text, UvLayer, UvPin};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::parts::{PartId, StateId};
use crate::given::{plural, FacesOrAll, MeshFace, StateOrAll};
use crate::js::json::Map;
use crate::js::jsmath;
use crate::js::jsnum::{fround, js_max, js_min, parse_js_number, to_fixed, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::{Columns, Mesh};
use crate::model::args::{field, in_front, js_text, FromValue};
use crate::model::change::ChangeEvent;
use crate::model::edit::{Cx, Made, Op, State};
use crate::model::mat4::Mat4;
use crate::model::op_table::NOT_PORTED;
use crate::ops::ARG_ERROR;
use crate::planned::Makers;
use crate::texture::atlas_sheet::{relaid_own_texels, RelaidIsland};
use crate::texture::charts::{face_geom, outline_of, pos_key};
use crate::texture::continue_uv::{continue_uv_on, EVEN_MAP};
use crate::texture::cut_open::{cut_open, CutFault};
use crate::texture::game_projections::inverse_of;
use crate::texture::image_size::image_size_of;
use crate::texture::islands::{island_faces, islands_of, layer_selection, IslandsOfO, UvCornerRef};
use crate::texture::look::{has_authored_pixels, keep_look, FaceUvs, KeepLookO};
use crate::texture::lscm::{arap_relax, lscm, mesh_of_faces, relaxer, rest_of, FlatMesh, MeshOfIslandResult};
use crate::texture::mesh2d::{local_at, stretch_of};
use crate::texture::pack_islands::{
    centers_held, changed_entry, extent_of, face_key, held_inside, inside_bounds, mesh_of, option_flag, option_layer, option_sources, others_on, picture_bounds, place_in_region, recording_entry, region_of, repeats_note, squeezed_by_fixed, to_px, tri_area,
    tris_len, FaceKey, Laying, PlaceInRegionO, Region, FIT_PINNED_MIN,
};
use crate::texture::paint_unwrap::{painting_unwrap, PaintingOptions};
use crate::texture::surface_state::{image_aspect, same_state_face, slot_of_face, with_entry, FaceAt, SurfaceSources};
use crate::texture::uv::{left_note, MeshSelection, UvSelection, UvSelectionInclude, DEFAULT_CREASE_DEG};
use crate::texture::uv_edits::{check_aspect, copy_to_states, pins_on, read_corner, read_mesh_ref, seams_of, states_of, transform_uv_told, write_laid, Laid, MeshKey, UvEdited, UvLinear, UvTarget, UvTransform, UvTransformPivot};
use crate::texture::uv_map::{frame_near, frame_of, map_of_frame, resized, square_texel_map, unevenness};
use crate::vec3::{cross, dot, length_hypot, sub, Segment, Vec2, Vec3};
use crate::wire::Value;
use crate::texture::edges_uv::{by_face_uv, edges_uv, horizontal_uv, vertical_uv};
use crate::texture::game_projections::{facing_frame_uv, FrameOptions};
use crate::texture::project::facing_uv;
use crate::texture::uv_map::{corner_uvs, fold_in, frames_of, hands_held, parted_hands, rounding_skew, uv_map_of, Frames};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

const UNWRAP: &str = "can't unwrap";

/// Adds the edits this file brings.
pub fn register(makers: &mut Makers) {
    makers.add("unwrap", |a, _| {
        let opts = a.typed_or_default(1, "opts")?;
        Ok(Arc::new(Unwrap { sel: crate::texture::uv::given_selection(a.value(0)?), opts }))
    });
    makers.add("markSeams", |a, _| {
        let given = a.value(1)?;
        let what = if truthy(given.as_ref()) { MARK } else { CLEAR };
        let Some(Value::Bool(on)) = given else { return Err(SohError::new(format!("{what}: on is true (mark) or false (clear)"))) };
        Ok(Arc::new(MarkSeams { target: MarkSeamsTarget::read(a.value(0)?.as_ref(), what)?, on }))
    });
    makers.add("seamsFromAngle", |a, _| {
        let deg = match a.typed_or_none::<Value>(1, "deg")? {
            None | Some(Value::Undef) => None,
            Some(Value::Num(x)) if (0.0..=180.0).contains(&x) => Some(x),
            Some(_) => return Err(SohError::new(format!("{MARK}: the angle is from 0 to 180 degrees"))),
        };
        Ok(Arc::new(SeamsFromAngle { sel: crate::texture::uv::given_selection(a.value(0)?), deg }))
    });
    makers.add("clearPendingSeams", |a, _| Ok(Arc::new(ClearPendingSeams { sel: crate::texture::uv::given_selection(a.value(0)?) })));
    makers.add("pinUVs", |a, _| {
        let given = a.value(1)?;
        let what = if truthy(given.as_ref()) { PIN } else { UNPIN };
        let Some(Value::Bool(on)) = given else { return Err(SohError::new(format!("{what}: on is true (pin) or false (unpin)"))) };
        let layer = match a.value(2)? {
            None | Some(Value::Undef) => None,
            Some(Value::Str(s)) if s == "base" => Some(UvLayer::Base),
            Some(Value::Str(s)) if s == "effect" => Some(UvLayer::Effect),
            Some(_) => return Err(SohError::new(format!("{what}: the layer is 'base' or 'effect'"))),
        };
        let target = PinUVsTarget::read(a.value(0)?.as_ref(), what)?;
        Ok(Arc::new(PinUVs { target, on, layer, opts: a.typed_or_default(3, "opts")? }))
    });
}

/// Whether JavaScript takes a value for true.
fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Undef | Value::Null | Value::Bool(false)) => false,
        Some(Value::Num(x)) => *x != 0.0 && !x.is_nan(),
        Some(Value::Str(s)) => !s.is_empty(),
        _ => true,
    }
}

named! {
    pub enum UnwrapMethod {
        Conformal = "conformal",
        Facing = "facing",
        Face = "face",
        Edges = "edges",
        Horizontal = "horizontal",
        Vertical = "vertical",
        View = "view",
        Painting = "painting",
        Neighbors = "neighbors",
    }
}

const METHODS: &str = "conformal, facing, face, edges, horizontal, vertical, view, painting, neighbors";

impl UnwrapMethod {
    /// The game's own methods, which take the designer's grid plane.
    fn takes_grid(self) -> bool {
        matches!(self, UnwrapMethod::Facing | UnwrapMethod::Face | UnwrapMethod::Edges | UnwrapMethod::Horizontal | UnwrapMethod::Vertical)
    }
}

#[derive(Clone, Default)]
pub struct UnwrapOptions {
    /// Conformal when left out.
    pub method: Option<UnwrapMethod>,
    /// Even out stretch after the conformal map (the as-rigid-as-possible relax): on by default.
    pub relax: Option<bool>,
    pub layer: Option<UvLayer>,
    /// Keep the look on authored pixels: on by default there (look.rs has_authored_pixels); ignored on the Effects layer.
    pub keep_look: Option<bool>,
    /// Feet a repeat for the game's methods and a view's projection: the list's repeat size, else 2.
    pub size_ft: Option<f64>,
    /// By Facing's and Edges' angle, in degrees: the game dialog's 2 by default.
    pub angle_tol_deg: Option<f64>,
    /// The game dialog's "Align texture up direction to grid axis" and its axis, for By Facing, By Face, Edges, Horizontal
    /// and Vertical: 0 (X), 1 (Y, the dialog's default) or 2 (Z); `Some(None)` turns the alignment off
    /// (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/appearance/ausctextureunwrapdlg.cpp:56-61, :83-96).
    pub align_axis: Option<Option<u8>>,
    /// The designer's grid plane for By Facing, By Face, Edges, Horizontal and Vertical: a 4 x 4 matrix, row by row, taking
    /// grid coordinates to the design's. Left out, the design's own axes. In the game it is the view's design plane
    /// (OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:2065-2066).
    pub grid: Option<Mat4>,
    /// For 'view': where the view looks from and its right and up, as the camera has them.
    pub view: Option<UnwrapOptionsView>,
    /// Copy the result to every other state's same face (same_state_face), naming the states that can't take it.
    pub all_states: Option<bool>,
    pub sources: Option<SurfaceSources>,
    /// 'painting': its density, mirror images and whose sheet (its keep_look and sources are the ones above).
    pub painting: PaintingOptions,
    /// Live unwrap (Blender's Live Unwrap): these corners are moved first, by `offset`, or turned by `rotate_deg` or scaled
    /// by `scale` about `pivot` (the middle of their bounds when left out), as transformUV moves them (a picture's edge
    /// stops it; `aspect` as there), their pins going with them, and the faces are then unwrapped round them, so the pinned
    /// corners dragged lead and the rest follows. An island keeps its handedness (each half its own when it is folded on a
    /// line) and its proportion (on a square image, when it is skewed as a whole): as it was before the drag, carried along
    /// by the drag's turn and scale when that takes the whole island, or two pins or more and every one the island has, or
    /// the island's one pin and all corners but a few. With other pins holding it, it isn't carried along.
    pub drag: Option<UnwrapOptionsDrag>,
}

#[derive(Clone)]
pub struct UnwrapOptionsView {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
}

#[derive(Clone)]
pub struct UnwrapOptionsDrag {
    pub corners: Vec<UvCornerRef>,
    pub offset: Option<Vec2>,
    pub rotate_deg: Option<f64>,
    pub scale: Option<Vec2>,
    pub pivot: Option<Vec2>,
    pub aspect: Option<f64>,
}

const DEFAULT_REPEAT_FT: f64 = 2.0;

/// The 3D area of a face.
fn area_of(m: &Mesh, f: u32) -> f64 {
    face_geom((m, f)).area
}

/// Each corner of face `f`'s UV as `m` has it, tris order.
fn uvs_of_face(m: &Mesh, f: u32) -> Vec<Vec2> {
    m.corners(f).map(|c| m.uv.at(c)).collect()
}

/// The UV area of a face's corners (tris order).
fn uv_area_of(uv: &[Vec2]) -> f64 {
    uv.as_chunks::<3>().0.iter().fold(0.0, |a, [p, q, s]| a + tri_area(p, q, s))
}

/// A mesh with `layer`'s UVs as its Base ones, for what reads only those.
fn on_base(m: &Arc<Mesh>, layer: UvLayer) -> Arc<Mesh> {
    if layer == UvLayer::Base {
        return m.clone();
    }
    let mut c = Columns::of(m);
    c.uv = m.uv.set((0..m.corners_len() as u32).map(|v| (v, uv_on(m, v, layer))));
    c.finish(Some(m))
}

/// The rotation (no mirroring) and the centers that take points nearest others.
struct Fit {
    cos: f64,
    sin: f64,
    pc: Vec2,
    qc: Vec2,
}

impl Fit {
    /// `p` taken nearest `q` (each a list of points, weighted alike).
    fn of(p: &[Vec2], q: &[Vec2], about: Option<Vec2>) -> Fit {
        let mean = |xs: &[Vec2]| {
            let n = xs.len() as f64;
            [xs.iter().fold(0.0, |s, x| s + x[0]) / n, xs.iter().fold(0.0, |s, x| s + x[1]) / n]
        };
        let (pc, qc) = (about.unwrap_or_else(|| mean(p)), about.unwrap_or_else(|| mean(q)));
        let (mut cs, mut sn) = (0.0, 0.0);
        for (a, b) in p.iter().zip(q) {
            let (ax, ay, bx, by) = (a[0] - pc[0], a[1] - pc[1], b[0] - qc[0], b[1] - qc[1]);
            cs += ax * bx + ay * by;
            sn += ax * by - ay * bx;
        }
        let h = jsmath::hypot(&[cs, sn]);
        if h > 0.0 { Fit { cos: cs / h, sin: sn / h, pc, qc } } else { Fit { cos: 1.0, sin: 0.0, pc, qc } }
    }

    fn turn(&self, p: &Vec2) -> Vec2 {
        let (dx, dy) = (p[0] - self.pc[0], p[1] - self.pc[1]);
        [self.pc[0] + self.cos * dx - self.sin * dy, self.pc[1] + self.sin * dx + self.cos * dy]
    }
}

fn bounds_center(ps: impl Iterator<Item = Vec2>) -> Vec2 {
    let [x0, y0, x1, y1] = extent_of(ps);
    [(x0 + x1) / 2.0, (y0 + y1) / 2.0]
}

/// unwrap(faces, opts?): lays the picked faces' UVs again, as one undo step. 'conformal' (the default) cuts them into
/// islands at the edges whose two sides' UVs differ and at seams marked by hand, joins the edges cleared by hand, and lays
/// each island by LSCM (two pins at least: the user's, else its open edge's two farthest corners) then, with relax (the
/// default), as-rigid-as-possible; pinned corners never move. 'facing' and 'face' are the game's By Facing and By Face, and
/// 'edges' the game's Edges with its sign fixed, so breaks close (edges_uv.rs), one part and one state at a time; 'view'
/// projects as a view from its eye sees; under these an island holding a pinned corner stays as it lies and the rest are
/// laid round it. Islands keep their size in texture units (R3): on a repeating texture each its own size from its UVs
/// before (for the game's methods and view, the faces' own size unless size_ft says; the list's repeat size, else 2 ft a
/// repeat, when they had none), the conformal ones centered where they were; on a picture or a sheet piece its px per foot,
/// packed inside the texture's region round the texture's other faces (layout_islands). Authored pixels keep their look
/// unless keep_look is false (look.rs). UVs are stored as the game's floats. The faces' pending seams are used up.
/// 'painting' gives every face texels of its own on a new sheet, at `density` (Auto by default), mirror images sharing
/// unless `mirror` is 'own' (paint_unwrap.rs). 'neighbors' (Continue from neighbors) lays the picked faces so they carry on
/// the texture of the faces round them (continue_uv.rs), on the Base layer; faces holding a pinned corner stay as they are
/// and count as neighbors.
#[derive(Clone)]
pub struct Unwrap {
    pub sel: Vec<UvSelection>,
    pub opts: UnwrapOptions,
}

impl Op for Unwrap {
    fn label(&self) -> String {
        if self.opts.method == Some(UnwrapMethod::Painting) { "Unwrap for painting" } else { "Unwrap" }.to_string()
    }

    fn sources(&self) -> Option<&SurfaceSources> {
        self.opts.sources.as_ref()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        Ok(unwrap(before.design(), before.companion(), &self.sel, &self.opts)?.made())
    }
}

/// What a drag did before the unwrap round it.
struct Dragged {
    design: Arc<Design>,
    companion: Arc<Companion>,
    notes: Vec<String>,
    /// The corners dragged, by mesh and face.
    corners: HashMap<(MeshKey, u32), BTreeSet<u32>>,
    /// The turn and stretch made.
    made: UvLinear,
}

/// Live unwrap's first step: `drag.corners` moved, turned or scaled on `layer` by transformUV (so a picture's edge stops
/// them), which takes each pin holding one of them to where it is now (moved_pins), so the unwrap after it keeps them
/// there.
fn drag_pinned(d: &Arc<Design>, c: &Arc<Companion>, sel: &[UvSelection], layer: UvLayer, drag: &UnwrapOptionsDrag) -> Result<Dragged, SohError> {
    let t = UvTransform {
        target: Some(UvTarget::Corners(drag.corners.clone())),
        layer: Some(layer),
        keep_look: Some(false),
        offset: drag.offset,
        rotate_deg: drag.rotate_deg,
        scale: drag.scale,
        pivot: drag.pivot.map(UvTransformPivot::At),
        aspect: drag.aspect,
        ..UvTransform::default()
    };
    let (moved, made) = transform_uv_told(d, c, sel, &t)?;
    let mut corners: HashMap<(MeshKey, u32), BTreeSet<u32>> = HashMap::new();
    for x in &drag.corners {
        corners.entry(((x.part, x.state), x.face)).or_default().insert(x.corner);
    }
    let companion = moved.entry.as_ref().map_or_else(|| c.clone(), |e| with_entry(c, e));
    // Its notes (a picture's edge stopping the drag, R29) go with the unwrap's.
    let notes = moved.told.notes.into_iter().filter(|n| n.contains("stopped at the edge")).collect();
    Ok(Dragged { design: moved.design, companion, notes, corners, made })
}

/// A picture's islands in an unwrap: each as laid now, and its faces' UVs before.
struct OnPicture {
    r: Region,
    isl: Vec<Laying>,
    before: Vec<Vec<[Vec2; 3]>>,
    at: HashSet<FaceKey>,
    /// Its islands' scales, when they get texels of their own.
    own: Option<Vec<f64>>,
}

/// The px per foot of an island's faces laid as `uvs` (their triangles end to end) in `px`.
fn density(uvs: &[[Vec2; 3]], at: &[FaceAt], px: impl Fn(&Vec2) -> Vec2) -> f64 {
    let (mut a, mut ft, mut from) = (0.0, 0.0, 0);
    for x in at {
        let mine = &uvs[from..from + tris_len(x)];
        from += mine.len();
        ft += area_of(&x.f.mesh, x.face);
        a += mine.iter().fold(0.0, |a, t| {
            let [p, q, s] = [px(&t[0]), px(&t[1]), px(&t[2])];
            a + tri_area(&p, &q, &s)
        });
    }
    if ft > 0.0 { (a / ft).sqrt() } else { 0.0 }
}

/// `Unwrap` on a design, for the edits that build on it.
pub fn unwrap(d0: &Arc<Design>, c0: &Arc<Companion>, sel: &[UvSelection], opts: &UnwrapOptions) -> Result<UvEdited, SohError> {
    let what = UNWRAP;
    let method = opts.method.unwrap_or(UnwrapMethod::Conformal);
    if method == UnwrapMethod::Painting {
        return painting_unwrap(d0, c0, sel, &PaintingOptions { keep_look: opts.keep_look, sources: opts.sources.clone(), ..opts.painting.clone() });
    }
    let layer = opts.layer.unwrap_or(UvLayer::Base);
    // ---- live unwrap: the dragged corners first, their pins with them
    let dragged = opts.drag.as_ref().map(|drag| drag_pinned(d0, c0, sel, layer, drag)).transpose()?;
    let (d, c) = dragged.as_ref().map_or((d0, c0), |x| (&x.design, &x.companion));
    let mut entry = surface_of(d, c)?;
    let meshes = layer_selection(d, sel, layer, what)?;
    let picked: usize = meshes.iter().map(|m| m.picked.len()).sum();
    if picked == 0 {
        let why = meshes.first().and_then(|m| m.skipped.first()).map_or(String::new(), |s| format!(" ({})", s.why));
        return Err(SohError::new(format!("{what}: the selection holds no face to unwrap{why}. Nothing was changed.")));
    }
    let repeat = entry.repeat_size.unwrap_or(DEFAULT_REPEAT_FT);
    let size = opts.size_ft.unwrap_or(repeat);
    let relax = opts.relax.unwrap_or(true);
    // The sizes the game's methods and view laid at, for the note.
    let mut sizes: Vec<f64> = vec![];
    let pins: Vec<UvPin> = pins_on(c, layer).cloned().collect();
    let pins_in = |m: &MeshSelection| pins.iter().filter(|p| p.on_mesh == MeshRef { part: m.part, state: m.state }).cloned().collect::<Vec<UvPin>>();
    let seams = seams_of(c);
    // The meshes as they were before the drag (the same ones when there was none).
    let before0 = if dragged.is_some() { Some(layer_selection(d0, sel, layer, what)?) } else { None };
    let before_of = |m: &MeshSelection| before0.iter().flatten().find(|x| x.part == m.part && x.state == m.state).map_or_else(|| m.faces.clone(), |x| x.faces.clone());
    let join = IslandsOfO { join_cleared: Some(true), ..IslandsOfO::default() };
    // ---- the new UVs, mesh by mesh: face number to corner UVs
    let mut laid = Laid::new();
    let mut notes: Vec<String> = dragged.as_ref().map_or(vec![], |x| x.notes.clone());
    let mut island_count = 0;
    let (mut opened, mut lapped) = (0, false);
    // The faces a method has no plane to lay on.
    let mut unlaid = 0;
    let mut continued = 0.0;
    let faces_text = |n: usize| plural(n as f64, "face", "faces");
    match method {
        UnwrapMethod::Neighbors => {
            // Each mesh's picked faces carry on the texture round them; a face holding a pinned corner stays (and pins them).
            for m in meshes.iter().filter(|m| !m.picked.is_empty()) {
                let mine = pins_in(m);
                let free: Vec<u32> = m.picked.iter().copied().filter(|i| !m.faces.corners(*i).any(|v| mine.iter().any(|p| pin_holds(p, &m.faces, v)))).collect();
                let r = continue_uv_on(d, &m.faces, &free, None)?;
                continued += r.continued;
                // A face carried on is one with other UVs than it had.
                let out = free.iter().map(|i| (*i, uvs_of_face(&r.faces, *i))).filter(|(i, uvs)| *uvs != uvs_of_face(&m.faces, *i)).collect();
                laid.set((m.part, m.state), out);
            }
            if continued < picked as f64 {
                let n = picked as f64 - continued;
                let one = n == 1.0;
                notes.push(format!(
                    "{} kept {} UVs: no textured face of the same texture lies round {}, or {} a pinned corner.",
                    plural(n, "face", "faces"), if one { "its" } else { "their" }, if one { "it" } else { "them" }, if one { "it holds" } else { "they hold" }
                ));
            }
        }
        UnwrapMethod::Conformal => {
            for mi in islands_of(&meshes, layer, seams, &join)? {
                let m = &mi.m;
                let mut out: JsMap<u32, Vec<Vec2>> = JsMap::new();
                let mine = pins_in(m);
                let lay = on_base(&m.faces, layer);
                let before = dragged.as_ref().map(|x| {
                    let was = before_of(m);
                    (on_base(&was, layer), was, x)
                });
                for faces in &mi.groups {
                    island_count += 1;
                    let lead = before.as_ref().map(|(was, given, x)| Lead { was, given, corners: faces.iter().map(|i| x.corners.get(&((m.part, m.state), *i))).collect(), made: x.made });
                    let isl = Island { d, entry: &entry, m, lay: &lay, faces, cut: &mi.cut, cut_open: false, layer, size, relax, what };
                    let solved = conformal(&isl, &mine, lead.as_ref(), None)?;
                    opened += usize::from(solved.cut_open);
                    lapped |= solved.laps;
                    for (f, uv) in faces.iter().zip(solved.uvs) {
                        out.set(*f, uv);
                    }
                }
                laid.set((m.part, m.state), out);
            }
            if opened > 0 {
                let one = opened == 1;
                notes.push(format!(
                    "{} closed on {}, so {} cut open along {} edges to lie flat.{} Mark seams to choose where.",
                    plural(opened as f64, "island", "islands"), if one { "itself" } else { "themselves" }, if one { "it was" } else { "they were" }, if one { "its" } else { "their" },
                    if lapped { " Parts now lie over each other and show the same texels." } else { "" }
                ));
            }
        }
        _ => {
            let mut kept = 0;
            let mut behind: HashSet<String> = HashSet::new();
            for mi in islands_of(&meshes, layer, seams, &join)? {
                let m = &mi.m;
                if m.picked.is_empty() {
                    continue;
                }
                let mut out: JsMap<u32, Vec<Vec2>> = JsMap::new();
                // A pinned island stays where it lies: the method lays the rest round it.
                let mine = pins_in(m);
                let lay = on_base(&m.faces, layer);
                let is_held = |g: &&Vec<u32>| g.iter().any(|i| m.faces.corners(*i).any(|v| mine.iter().any(|p| pin_holds(p, &m.faces, v))));
                let (held, free): (Vec<&Vec<u32>>, Vec<&Vec<u32>>) = mi.groups.iter().partition(is_held);
                for i in held.into_iter().flatten() {
                    out.set(*i, uvs_of_face(&lay, *i));
                    kept += 1;
                }
                // Without size_ft, each island's own size in texture units (R3): its UV area over its area in feet, else the
                // list's repeat size, else 2. Islands of one size are laid together, so the method sees them as one mesh.
                let mut by_size: Vec<(f64, Vec<u32>)> = vec![];
                // The faces laid at their own size, the mean of both ways; the rest at a repeat's width.
                let mut own: HashSet<u32> = HashSet::new();
                for g in free.into_iter().filter(|g| !g.is_empty()) {
                    let had = if opts.size_ft.is_none() { size_of(&lay, g) } else { None };
                    if had.is_some() {
                        own.extend(g);
                    }
                    let sz = opts.size_ft.or(had).unwrap_or(repeat);
                    match by_size.iter_mut().find(|(x, _)| (x - sz).abs() <= 1e-6 * js_max(*x, sz)) {
                        Some(s) => s.1.extend(g),
                        None => by_size.push((sz, g.clone())),
                    }
                }
                for (sz, mut free) in by_size {
                    free.sort_unstable();
                    if !sizes.contains(&sz) {
                        sizes.push(sz);
                    }
                    let fs: Vec<(&Mesh, u32)> = free.iter().map(|i| (&*m.faces, *i)).collect();
                    let game = FrameOptions { angle_tol_deg: Some(opts.angle_tol_deg.unwrap_or(2.0)), align_axis: opts.align_axis, grid: opts.grid };
                    let uvs = match method {
                        UnwrapMethod::Facing => facing_uv(&fs, sz, &game)?,
                        UnwrapMethod::Face => by_face_uv(&fs, sz, &game)?,
                        UnwrapMethod::Edges => edges_uv(&fs, sz, &game)?,
                        UnwrapMethod::Horizontal => horizontal_uv(&fs, sz, &game)?,
                        UnwrapMethod::Vertical => vertical_uv(&fs, sz, &game)?,
                        _ => {
                            let view = opts.view.as_ref().ok_or_else(|| SohError::new(format!("{what}: 'view' needs view: {{ eye, right, up }}, each [x, y, z]")))?;
                            let mut uvs = view_uv(&m.faces, &free, view, sz, &mut behind);
                            for (i, uv) in free.iter().zip(&mut uvs) {
                                in_shape(d, &entry, &face_at(m, *i), layer, own.contains(i), uv)?;
                            }
                            uvs
                        }
                    };
                    for (i, uv) in free.iter().zip(uvs) {
                        if uv.is_empty() {
                            unlaid += 1;
                            continue;
                        }
                        out.set(*i, uv.into_iter().map(|p| p.map(fround)).collect());
                    }
                }
                laid.set((m.part, m.state), out);
            }
            if !behind.is_empty() {
                let one = behind.len() == 1;
                notes.push(format!(
                    "{} lay at or behind the eye, so {} placed straight on (as an orthographic view would) rather than along {} ray. The view looks along up x right.",
                    plural(behind.len() as f64, "corner", "corners"), if one { "it was" } else { "they were" }, if one { "its" } else { "their" }
                ));
            }
            if unlaid > 0 {
                let one = unlaid == 1;
                notes.push(format!("{} kept {} UVs: {} first triangle has no area, so there is no plane to lay {} on.", faces_text(unlaid), if one { "its" } else { "their" }, if one { "its" } else { "their" }, if one { "it" } else { "them" }));
            }
            if kept > 0 {
                let one = kept == 1;
                notes.push(format!("{} kept {} UVs: {} a pinned corner.", faces_text(kept), if one { "its" } else { "their" }, if one { "its island holds" } else { "their islands hold" }));
            }
        }
    }
    // ---- islands on a picture or sheet piece go inside its region; pinned ones stay
    let mut by_texture: JsMap<Text, OnPicture> = JsMap::new();
    // Continue from neighbors carries on what lies round the faces, wherever that is: nothing is placed again.
    if layer == UvLayer::Base && method != UnwrapMethod::Neighbors {
        for (mi, was) in islands_of(&meshes_with(&meshes, &laid), layer, &[], &IslandsOfO::default())?.iter().zip(&meshes) {
            // The faces as they were (the new UVs are `m`'s): the region, the pins and the look read them.
            let m = &mi.m;
            let mine = pins_in(m);
            let first = before_of(was);
            for faces in &mi.groups {
                let at: Vec<FaceAt> = faces.iter().map(|i| face_at(was, *i)).collect();
                let Some(r) = region_of(d, &entry, &at[0])?.filter(|r| !r.t.repeats) else { continue };
                let pinned = !mine.is_empty() && faces.iter().any(|i| was.faces.corners(*i).any(|v| mine.iter().any(|p| pin_holds(p, &was.faces, v))));
                // The game's methods and a view lay a foot as long in u as in v: made so in the image's px, so a picture that
                // isn't square doesn't squeeze them (the conformal unwrap lays px already; a pinned island stays as it lies).
                let wide = if method == UnwrapMethod::Conformal || pinned { 1.0 } else { r.sw / r.sh };
                let tris = |m: &Mesh, wide: f64| faces.iter().flat_map(|i| m.tris(*i)).map(|t| std::array::from_fn(|k| {
                    let q = m.uv.at(3 * t + k as u32);
                    [q[0] / wide, q[1]]
                })).collect::<Vec<[Vec2; 3]>>();
                let state = m.state.map_or("-".to_string(), |s| s.0.to_string());
                let id = format!("{}/{state}/{}", m.part, faces[0]);
                let g = by_texture.get_or_set(r.t.id.clone(), || OnPicture { r, isl: vec![], before: vec![], at: HashSet::new(), own: None });
                g.at.extend(at.iter().map(face_key));
                g.isl.push(Laying { id, at, uvs: tris(&m.faces, wide), pinned });
                // The look as it was before a live unwrap's drag: the faces' UVs in the design given.
                g.before.push(tris(&first, 1.0));
            }
        }
    }
    let mut pictures: Vec<OnPicture> = by_texture.into_entries().map(|e| e.1).collect();
    for OnPicture { r, isl, before, at, own } in &mut pictures {
        // A pinned island stays where it lies, so placement can't keep it inside its picture (R29): one with a single pin
        // inside the picture is scaled about it, by half at most, until it fits, with a note. A picture alone on its slot
        // isn't held inside. Past half, or with its pin on the edge or two pins or more, the islands get texels of their
        // own instead.
        let mut fallback = false;
        if method == UnwrapMethod::Conformal {
            for x in isl.iter_mut() {
                fallback |= !fit_pinned(x, r, &pins, &mut notes);
            }
        }
        // Each island at the px per foot it had: the game's methods and view lay in repeats, so they are scaled back; the
        // conformal unwrap already has it. The texture's other faces are occupied space.
        let px = to_px(r);
        let mut scales: Vec<f64> = isl
            .iter()
            .zip(before.iter())
            .map(|(x, before)| {
                if method == UnwrapMethod::Conformal {
                    return 1.0;
                }
                let (was, now) = (density(before, &x.at, px), density(&x.uvs, &x.at, px));
                if was > 0.0 && now > 0.0 { was / now } else { 1.0 }
            })
            .collect();
        let n = isl.len();
        let others = others_on(d, &entry, r, at, what)?;
        if !fallback {
            scales.resize(n + others.len(), 1.0);
            let all: Vec<Laying> = isl.iter().cloned().chain(others).collect();
            match place_in_region(r, &all, &scales, &PlaceInRegionO { rotate: false, shrink: true, what }) {
                Ok(placed) => {
                    // Fixed space that squeezes them below FIT_PINNED_MIN of the fit an empty picture gives: texels of
                    // their own instead, the rule Pack keeps too.
                    if squeezed_by_fixed(r, &all, &scales, placed.fit, false, what)?.is_some_and(|f| f != 0.0) {
                        fallback = true;
                    } else {
                        for (x, uvs) in isl.iter().zip(&placed.uvs) {
                            let mut from = 0;
                            for a in &x.at {
                                let to = from + tris_len(a);
                                if let Some(m) = laid.get_mut(&(a.part, a.state)) {
                                    m.set(a.face, uvs[from..to].as_flattened().to_vec());
                                }
                                from = to;
                            }
                        }
                        if placed.fit < 1.0 {
                            notes.push(format!("{}'s islands were scaled to {}% to fit inside it.", r.t.name, to_fixed(placed.fit * 100.0, 0)));
                        }
                    }
                }
                // The picture's free space can't hold them even scaled down (its other faces' texels are occupied).
                Err(e) if e.message.contains("don't fit") => fallback = true,
                Err(e) => return Err(e),
            }
        }
        if fallback {
            scales.truncate(n);
            *own = Some(scales);
        }
    }
    // ---- every other state's same face, when asked (copy_to_states, the shared rule R5)
    let mut all = laid.clone();
    if opts.all_states == Some(true) {
        let copied = copy_to_states(d, &laid, c, layer)?;
        for (k, faces) in copied.laid.into_entries() {
            let m = all.get_or_set(k, JsMap::new);
            faces.into_entries().for_each(|(i, uvs)| drop(m.set(i, uvs)));
        }
        notes.extend(copied.notes);
    }
    // ---- the faces written
    let mut design = write_laid(d, &all, layer)?.design;
    let none = SurfaceSources::new();
    let sources = opts.sources.as_ref().unwrap_or(&none);
    // ---- islands that couldn't stay on their picture: texels of their own on a new sheet, the look baked in (Unwrap for
    // Painting's path). Refused only when the palette has no slot left.
    for g in &pictures {
        let Some(own) = &g.own else { continue };
        let list: Vec<RelaidIsland<'_>> = g.isl.iter().zip(&g.before).zip(own).map(|((x, before), s)| RelaidIsland { x, before, s: *s }).collect();
        let w = relaid_own_texels(&design, c, &entry, &g.r, &list, sources, what)?;
        (design, entry) = (w.design, w.entry);
        notes.extend(w.notes);
    }
    // ---- the look
    for g in pictures.iter().filter(|g| g.own.is_none()) {
        let keep = match opts.keep_look {
            Some(k) => k,
            None => has_authored_pixels(d, &with_entry(c, &entry), g.r.t.id.as_str().unwrap_or(""))?,
        };
        if !keep {
            continue;
        }
        let after = |x: &Laying| x.at.iter().filter_map(|a| laid.get(&(a.part, a.state))?.get(&a.face)).flat_map(|uvs| uvs.as_chunks::<3>().0.iter().copied()).collect();
        let moved: Vec<FaceUvs> = g.isl.iter().zip(&g.before).map(|(x, before)| FaceUvs { faces: mesh_of(x.at.iter().map(|a| &a.f)), before: before.clone(), after: after(x) }).collect();
        if let Some(kept) = keep_look(&design, &entry, &g.r.t, &moved, sources, what, &KeepLookO::default())? {
            (design, entry) = (kept.design, kept.entry);
            notes.extend(kept.notes);
        }
    }
    // ---- pending seams on these faces are used up
    if let Some(seams) = entry.seams.as_ref() {
        let left: Vec<PendingSeam> = seams.iter().filter(|s| !on_picked_edges(s, &meshes)).cloned().collect();
        if left.len() < seams.len() {
            entry = with_seams(&entry, left);
        }
    }
    // ---- what to say
    let how = match method {
        UnwrapMethod::Neighbors => format!("to continue their neighbors' texture ({} laid)", to_js_string(continued)),
        UnwrapMethod::Conformal => format!("into {}, conformal{}", plural(f64::from(island_count), "island", "islands"), if relax { " with stretch evened out" } else { "" }),
        UnwrapMethod::Edges => "by Edges (the game's Edges with its sign fixed, so breaks close)".to_string(),
        UnwrapMethod::Horizontal => "by Edges Horizontally (the game's, with its sign fixed, so breaks close)".to_string(),
        UnwrapMethod::Vertical => "by Edges Vertically (the game's, with its sign fixed, so breaks close)".to_string(),
        UnwrapMethod::Facing => "by the game's By Facing".to_string(),
        UnwrapMethod::Face => "by the game's By Face".to_string(),
        _ => "as the view sees them".to_string(),
    };
    // A live unwrap says it at each move of the pointer otherwise.
    if dragged.is_none() {
        notes.extend(left_note(&meshes));
    }
    let on = if layer == UvLayer::Effect { ", on the Effects layer" } else { "" };
    notes.insert(0, format!("{} unwrapped {how}{}{on}.{}", faces_text(picked - unlaid), size_text(&sizes), stretch_note(&design, &meshes, layer)?));
    let entry = changed_entry(c0, &surface_of(d0, c0)?, entry);
    Ok(UvEdited { design, told: ChangeEvent::unknown().with_notes(notes), entry })
}

/// Face `face` where it lives.
fn face_at(m: &MeshSelection, face: u32) -> FaceAt {
    FaceAt { part: m.part, state: m.state, face, f: MeshFace { mesh: m.faces.clone(), face } }
}

/// A pinned island laid by the conformal unwrap (`x`, its UVs as solved) kept inside picture `r` (R29): inside already, as
/// it is (a UV a rounding past the edge is put back inside it); pinned at one place strictly inside the picture, scaled
/// about that pin by the most that fits, its UVs stored as floats that lie inside too, and `notes` says so naming it;
/// pinned at two or more places, or on the edge, false: it takes texels of its own.
fn fit_pinned(x: &mut Laying, r: &Region, pins: &[UvPin], notes: &mut Vec<String>) -> bool {
    if !x.pinned {
        return true;
    }
    let b = picture_bounds(r);
    let within = |q: &Vec2| [float_within(q[0], b[0], b[2]), float_within(q[1], b[1], b[3])];
    // Its corners as the design has them, with the pin (the last one) each holds, in the order of its UVs.
    let corners: Vec<(Vec3, Option<Vec2>)> =
        x.at.iter()
            .flat_map(|a| {
                let mine: Vec<&UvPin> = pins.iter().filter(|p| p.on_mesh == MeshRef { part: a.part, state: a.state }).collect();
                let m = a.f.mesh.clone();
                a.f.mesh.corners(a.face).map(move |v| (*m.shape.pos.view().at(v), mine.iter().rev().find(|p| pin_holds(p, &m, v)).map(|p| p.uv)))
            })
            .collect();
    if inside_bounds(&b, &x.uvs) {
        // inside_bounds lets a UV lie 1e-6 past; only those are touched, and never a pin.
        if held_inside(r) {
            for (q, _) in x.uvs.as_flattened_mut().iter_mut().zip(&corners).filter(|(_, c)| c.1.is_none()) {
                *q = within(q);
            }
        }
        return true;
    }
    if !held_inside(r) {
        let note = repeats_note(&r.t.name.to_string());
        if !notes.contains(&note) {
            notes.push(note);
        }
        return true;
    }
    let mut held: HashMap<String, Vec2> = HashMap::new();
    for (at, pin) in &corners {
        if let Some(uv) = pin {
            held.insert(pos_key(at), *uv);
        }
    }
    // Pinned at two places or more, or on the edge: no scale about one pin keeps it inside, so it takes texels of its own.
    let Some(p) = held.values().next().copied().filter(|_| held.len() == 1) else { return false };
    const SLACK: f64 = 1e-6;
    if !(p[0] > b[0] + SLACK && p[0] < b[2] - SLACK && p[1] > b[1] + SLACK && p[1] < b[3] - SLACK) {
        return false;
    }
    let mut k = 1.0;
    for q in x.uvs.as_flattened() {
        for a in 0..2 {
            let d = q[a] - p[a];
            if q[a] > b[a + 2] {
                k = js_min(k, (b[a + 2] - p[a]) / d);
            }
            if q[a] < b[a] {
                k = js_min(k, (b[a] - p[a]) / d);
            }
        }
    }
    // A hair under, so few floats need stepping back inside. Under half its size, the island takes texels of its own instead.
    k = js_max(0.0, k * (1.0 - 1e-6));
    if k < FIT_PINNED_MIN {
        return false;
    }
    for q in x.uvs.as_flattened_mut() {
        *q = within(&[p[0] + k * (q[0] - p[0]), p[1] + k * (q[1] - p[1])]);
    }
    let first = &x.at[0];
    let state = first.state.map_or(String::new(), |s| format!(" state {}", s.0));
    notes.push(format!(
        "The island of face {} of part {}{state} was scaled to {}% about its pin to fit inside {}, as a picture on a shared sheet is never tiled.",
        first.face, first.part, to_fixed(k * 100.0, 0), r.t.name
    ));
    true
}

/// The float nearest `x` that lies in [lo, hi]: `x`'s own, or the next one inward when rounding took it past an end (no
/// float between them leaves it as it is).
fn float_within(x: f64, lo: f64, hi: f64) -> f64 {
    let f = fround(x);
    let inside = |f: f64| f >= lo && f <= hi;
    if inside(f) {
        return f;
    }
    // The end itself as a float, stepped one float inward when it rounds outward.
    let end = (if f > hi { hi } else { lo }) as f32;
    if inside(f64::from(end)) {
        return f64::from(end);
    }
    // A float's bits count up away from 0 on either side of it.
    let bits = end.to_bits();
    let next = f64::from(f32::from_bits(if (f > hi) == (end > 0.0) { bits.wrapping_sub(1) } else { bits.wrapping_add(1) }));
    if inside(next) { next } else { f }
}

/// " at 4 ft a repeat", or the sizes when they differ, or nothing when none was used.
fn size_text(sizes: &[f64]) -> String {
    if sizes.is_empty() {
        return String::new();
    }
    let list: Vec<String> = sizes.iter().map(|x| to_js_string(parse_js_number(&to_fixed(*x, 4)))).collect();
    format!(" at {} ft a repeat", list.join(", "))
}

/// The feet a repeat of faces laid as `m` has them shows: their area in feet over their UV area, square-rooted (R3's
/// measure); None when they have no UV area.
fn size_of(m: &Mesh, faces: &[u32]) -> Option<f64> {
    let (mut ft, mut a) = (0.0, 0.0);
    for f in faces {
        ft += area_of(m, *f);
        a += uv_area_of(&uvs_of_face(m, *f));
    }
    (ft > 0.0 && a > 1e-12).then(|| (ft / a).sqrt())
}

/// The meshes with the picked faces' Base UVs as `laid` has them, unrounded: what islands they make now.
fn meshes_with(meshes: &[MeshSelection], laid: &Laid) -> Vec<MeshSelection> {
    let mut out = meshes.to_vec();
    for m in &mut out {
        let Some(l) = laid.get(&(m.part, m.state)).filter(|l| !l.is_empty()) else { continue };
        let mut new: Vec<(u32, Vec2)> = l.iter().flat_map(|(f, uvs)| m.faces.corners(*f).zip(uvs.iter().copied())).collect();
        new.sort_by_key(|n| n.0);
        let mut c = Columns::of(&m.faces);
        c.uv = m.faces.uv.set(new);
        m.faces = c.finish(Some(&m.faces));
    }
    out
}

/// A projection as a view sees the faces, from its eye with its right and up (made unit; it looks along up x right): each
/// corner is taken along its ray from the eye onto the plane square to the view through the faces' middle (a perspective
/// view, as the camera draws them), and its UV is its place there along right and up, over `size`. A corner at or behind
/// the eye keeps its own place (as a straight-on view would put it), each place added to `behind`.
fn view_uv(m: &Mesh, faces: &[u32], v: &UnwrapOptionsView, size: f64, behind: &mut HashSet<String>) -> Vec<Vec<Vec2>> {
    let unit = |a: &Vec3| {
        let l = length_hypot(a);
        let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
        a.map(|x| x / l)
    };
    let (r, u) = (unit(&v.right), unit(&v.up));
    let f = unit(&cross(&u, &r));
    let pos = m.shape.pos.view();
    let n = faces.iter().map(|x| m.corners(*x).len()).sum::<usize>();
    let sum = faces.iter().flat_map(|x| m.corners(*x)).fold([0.0; 3], |s, c| {
        let p = pos.at(c);
        [s[0] + p[0], s[1] + p[1], s[2] + p[2]]
    });
    let mid = sum.map(|s| s / js_max(1.0, n as f64));
    let depth = dot(&sub(&mid, &v.eye), &f);
    let mut place = |p: &Vec3| {
        let d = sub(p, &v.eye);
        let z = dot(&d, &f);
        // A corner at or behind the eye (or faces whose middle is) has no place along its ray: it keeps its own, as a
        // straight-on (orthographic) view would put it, and the unwrap's note says how many did.
        let ahead = depth > 1e-9 && z > 1e-9;
        if !ahead {
            behind.insert(pos_key(p));
        }
        let k = if ahead { depth / z } else { 1.0 };
        let q = [v.eye[0] + d[0] * k, v.eye[1] + d[1] * k, v.eye[2] + d[2] * k];
        [dot(&q, &r) / size, dot(&q, &u) / size]
    };
    faces.iter().map(|x| m.corners(*x).map(|c| place(pos.at(c))).collect()).collect()
}

/// UVs of the face at `x` laid the same feet both ways, with a repeating texture's shape given to them: from the face's own
/// size (`own`, the mean of both ways) the same area, else a repeat as wide as it was. A picture's get its shape as they
/// are placed on it, and an effect's frame is laid as ever.
fn in_shape(d: &Arc<Design>, entry: &Arc<SurfaceEntry>, x: &FaceAt, layer: UvLayer, own: bool, uv: &mut [Vec2]) -> Result<(), SohError> {
    let aspect = if layer == UvLayer::Base { image_aspect(d, (&x.f.mesh, x.f.face))? } else { 1.0 };
    if aspect == 1.0 || region_of(d, entry, x)?.is_some_and(|r| !r.t.repeats) {
        return Ok(());
    }
    let root = aspect.sqrt();
    let [su, sv] = if own { [1.0 / root, root] } else { [1.0, aspect] };
    uv.iter_mut().for_each(|q| *q = [q[0] * su, q[1] * sv]);
    Ok(())
}

// ------------------------------------------------------------------ the conformal unwrap

/// What a live unwrap's drag did to one island: its mesh before it (as it was given, and with the layer's UVs as its Base
/// ones), the corners dragged by face, and the turn and stretch made.
struct Lead<'a> {
    was: &'a Arc<Mesh>,
    given: &'a Arc<Mesh>,
    corners: Vec<Option<&'a BTreeSet<u32>>>,
    made: UvLinear,
}

/// How a live unwrap lays an island: with the triangles turned over and in the frame (feet to UV) given, or as it always
/// has when neither is.
#[derive(Clone, Default)]
pub struct LiveTake {
    over: Option<Vec<u8>>,
    frame: Option<Vec3>,
}

/// Another solve than the plain one is taken when, with nothing dragged, it moves the island less than this share of what
/// the plain one does. Folds rest at 0 to 0.04 of it; a nose tip or a sheet's corner pulled over, which the plain solve
/// puts right, at 0.18 and more.
const NEARER: f64 = 0.1;
/// The share of an island's corners a pick may miss and still carry it by its one pin: under a third, so never one of a
/// lone triangle's.
const MISSED_MAX: f64 = 1.0 / 3.0;
/// Pins of a folded island count as one place when its solve about one of them lays the rest this near it, a share of the
/// island's size (the root of its area).
const ONE_PLACE: f64 = 0.05;
/// The farthest a pin of an island at rest in its own frame is taken in one stage of a live drag, a share of the island's
/// size.
const STAGE: f64 = 1.0 / 16.0;

/// One island to lay: `faces` of `m`, cut at `cut`; `lay` is `m`'s mesh with the layer's UVs as its Base ones.
struct Island<'a> {
    d: &'a Arc<Design>,
    entry: &'a Arc<SurfaceEntry>,
    m: &'a MeshSelection,
    lay: &'a Arc<Mesh>,
    faces: &'a [u32],
    cut: &'a JsSet<String>,
    /// `cut` has been given the edges that open a closed island (cut_open.rs).
    cut_open: bool,
    layer: UvLayer,
    size: f64,
    relax: bool,
    what: &'a str,
}

/// An island laid: each face's corner UVs (tris order), in the faces' order, whether it was closed and had to be cut open, and
/// whether it then lies over itself.
struct Solved {
    uvs: Vec<Vec<Vec2>>,
    cut_open: bool,
    laps: bool,
}

/// The grid an island cut open is looked at on for places where it lies over itself: cells along its longer side.
const LAP_CELLS: f64 = 512.0;

/// Whether an island laid at `x` (two numbers a corner) lies over itself, by the middles of a grid's cells. Its triangles are
/// taken a little smaller, so that two side by side don't count.
pub(crate) fn laps(mesh: &FlatMesh, x: &[f64]) -> bool {
    let [x0, y0, x1, y1] = extent_of(x.as_chunks::<2>().0.iter().copied());
    let k = LAP_CELLS / js_max(x1 - x0, y1 - y0);
    let mut seen = vec![false; (LAP_CELLS as usize + 1).pow(2)];
    mesh.tris.as_chunks::<3>().0.iter().any(|t| {
        let t = t.map(|i| [(x[2 * i as usize] - x0) * k, (x[2 * i as usize + 1] - y0) * k]);
        let mid = [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
        let small = t.map(|p| [0, 1].map(|k| mid[k] + 0.99 * (p[k] - mid[k])));
        centers_held(&[small], [0.0, 0.0, LAP_CELLS, LAP_CELLS], &mut |i| std::mem::replace(&mut seen[i], true))
    })
}

/// How many times its size in feet, in length, the pins of an island that was cut open may make it, or its size be of theirs.
const PINNED_SIZE_MAX: f64 = 64.0;

/// The two ways between an island's UVs and a plane in feet where it is solved.
struct Ways {
    way: Way,
    /// Solved turned over, and turned back after.
    turned: bool,
}

enum Way {
    /// UV per foot, each way.
    Scale(f64, f64),
    Frame(Frames),
    /// A frame, then the drag's turn and stretch, whose determinant is the last.
    Carried(Frames, UvLinear, f64),
}

impl Ways {
    fn to_feet(&self, [u, v]: Vec2) -> Vec2 {
        let p = match &self.way {
            Way::Scale(sx, sy) => [u / sx, v / sy],
            Way::Frame(f) => f.to_feet(u, v),
            Way::Carried(f, [a, b, c, e], det) => f.to_feet((e * u - b * v) / det, (a * v - c * u) / det),
        };
        if self.turned { [-p[0], p[1]] } else { p }
    }

    fn to_uv(&self, [x, y]: Vec2) -> Vec2 {
        let x = if self.turned { -x } else { x };
        match &self.way {
            Way::Scale(sx, sy) => [x * sx, y * sy],
            Way::Frame(f) => f.to_uv(x, y),
            Way::Carried(f, [a, b, c, e], _) => {
                let [u, v] = f.to_uv(x, y);
                [a * u + b * v, c * u + e * v]
            }
        }
    }
}

/// Which solve leaves the island nearest to where it lay, with its pins (`still`) where they lay: the plain one, unless
/// keeping both hands (parted_hands) or a skewed island's own frame moves it far less (NEARER). An island of one hand with
/// even texels has only the plain one. Judged before the drag, so it can't change during one.
fn choose_take(isl: &Island<'_>, lead: &Lead<'_>, mesh: &FlatMesh, corner: &[Vec<f64>], held: &JsSet<u32>, still: &[UvPin], aspect: f64, uv_area: f64) -> Result<LiveTake, SohError> {
    let (was, faces) = (lead.was, isl.faces);
    let plain = LiveTake::default();
    let Some(own) = uv_map_of(was, faces) else { return Ok(plain) };
    let lay = corner_uvs(was, faces, mesh, corner);
    let parted = parted_hands(was, faces);
    if parted.is_none() && (aspect != 1.0 || !(unevenness(&own.map) > js_max(EVEN_MAP, rounding_skew(was, faces)))) {
        return Ok(plain);
    }
    let all = (parted.is_none() && own.mirrored).then(|| vec![1; mesh.tris.len() / 3]);
    let over = parted.as_deref().or(all.as_deref());
    let even = rest_of(mesh, &lay, held, &frame_of(&square_texel_map(aspect, jsmath::exp((own.map[0] + own.map[2]) / 4.0))), over, Some(true));
    let skew = rest_of(mesh, &lay, held, &frame_of(&own.map), over, None);
    let mut takes = vec![];
    if let (Some(parted), Some(even)) = (&parted, even) {
        takes.push(LiveTake { over: Some(parted.clone()), frame: Some(even.frame) });
    }
    if let Some(skew) = skew.filter(|s| frame_near(&s.frame, &own.map)) {
        takes.push(LiveTake { over: parted.clone(), frame: Some(skew.frame) });
    }
    if takes.is_empty() {
        return Ok(plain);
    }
    let still_mesh = MeshSelection { faces: lead.given.clone(), ..isl.m.clone() };
    let still_isl = Island { m: &still_mesh, lay: was, ..*isl };
    let at_rest = Lead { was, given: lead.given, corners: lead.corners.clone(), made: [1.0, 0.0, 0.0, 1.0] };
    let moved = |t: &LiveTake| -> Result<f64, SohError> {
        let uvs = match conformal(&still_isl, still, Some(&at_rest), Some(t)) {
            Ok(solved) => solved.uvs,
            Err(e) if e.kind == ARG_ERROR || e.kind == NOT_PORTED => return Err(e),
            Err(_) => return Ok(f64::INFINITY),
        };
        let mut most = 0.0;
        for (f, ids) in uvs.iter().zip(corner) {
            for (q, id) in f.iter().zip(ids) {
                let i = 2 * *id as usize;
                most = js_max(most, jsmath::hypot(&[(q[0] - lay[i]) * aspect, q[1] - lay[i + 1]]));
            }
        }
        Ok(most)
    };
    let (mut far, mut best) = (moved(&plain)?, plain);
    let least = 1e-3 * uv_area.sqrt();
    for t in takes {
        if !(far > least) {
            break;
        }
        let to = moved(&t)?;
        if to < NEARER * far {
            (best, far) = (t, to);
        }
    }
    Ok(best)
}

/// One island laid conformally: each face's corner UVs (tris order), in the faces' order. A plain unwrap (`lead` None)
/// gives it square texels and lays it as its winding faces; one that lay mirrored and has a pin it lays mirrored. A folded
/// one it lays the way round of the half its pins are in, and each half its own way when both have one, as the pins would
/// turn triangles over otherwise. A live unwrap keeps the island mirrored when it was (each half its own way when that
/// leaves a folded one nearest to where it lay, choose_take), and keeps the proportion it had before the drag (uv_map_of)
/// on an image that isn't square, and on a square one when it is skewed or stretched as a whole (choose_take again). A drag
/// of every corner, or of two pins or more and every one there is, carries the island along: it is solved as it lay before
/// and turned and stretched as the pins were. So does a drag of the one pin and all corners but a few (a box pick that
/// missed them, MISSED_MAX), those taken where the drag would take them. With a pin left behind, or one pin alone, the
/// island isn't carried: it keeps the proportion it had, unturned, and only where the dragged corners landed counts.
///
/// An island that closes on itself can't lie flat, so it is cut open first (cut_open.rs), unless each half of it keeps its own
/// hand or it goes on from where it lay: those lie folded, and are solved so.
fn conformal(isl: &Island<'_>, pins: &[UvPin], lead: Option<&Lead<'_>>, take: Option<&LiveTake>) -> Result<Solved, SohError> {
    let Island { d, entry, m, lay, faces, cut, cut_open: is_open, layer, size, relax, what } = *isl;
    let given = &m.faces;
    let island = mesh_of_faces(given, faces, Some(cut));
    let MeshOfIslandResult { mesh, corner } = &island;
    let ids: Vec<Vec<usize>> = corner.iter().map(|c| c.iter().map(|i| *i as usize).collect()).collect();
    /// The UV a mesh has at corner `k` of a face.
    fn uv_at(m: &Mesh, face: u32, k: usize) -> Vec2 {
        m.uv.at(m.corners(face).start + k as u32)
    }
    let mut pin_uv: JsMap<u32, Vec2> = JsMap::new();
    let mut pin_was: JsMap<u32, Vec2> = JsMap::new();
    let mut still: JsMap<usize, UvPin> = JsMap::new();
    if !pins.is_empty() {
        for (f, ids) in faces.iter().zip(&ids) {
            for (k, v) in given.corners(*f).enumerate() {
                let Some(p) = pins.iter().position(|x| pin_holds(x, given, v)) else { continue };
                let i = ids[k] as u32;
                pin_uv.set(i, pins[p].uv);
                if let Some(lead) = lead {
                    let q = uv_at(lead.was, *f, k);
                    pin_was.set(i, q);
                    still.set(p, UvPin { uv: q, ..pins[p].clone() });
                }
            }
        }
    }
    // ---- live unwrap: the corners dragged, and whether the drag carries the island
    let n = mesh.pos.len() / 3;
    let mut led: BTreeSet<usize> = BTreeSet::new();
    for (cs, ids) in lead.iter().flat_map(|l| &l.corners).zip(&ids) {
        led.extend(cs.iter().flat_map(|cs| cs.iter()).filter_map(|k| ids.get(*k as usize)));
    }
    let made = lead.map_or([1.0, 0.0, 0.0, 1.0], |l| l.made);
    let [a, b, c, e] = made;
    let det = a * e - b * c;
    let first_pin = pin_uv.keys().next().copied();
    let nearly_all = pin_uv.len() == 1 && led.len() < n && ((n - led.len()) as f64) < n as f64 * MISSED_MAX && first_pin.is_some_and(|i| led.contains(&(i as usize)));
    let carried = lead.is_some() && det.abs() > 1e-12 && (led.len() == n || nearly_all || (pin_uv.len() >= 2 && pin_uv.keys().all(|i| led.contains(&(*i as usize)))));
    let mut old: Vec<Vec<Vec2>> = faces.iter().map(|f| uvs_of_face(lay, *f)).collect();
    // Where face `fi`'s corner `k` (before the drag) lies once the pin at mesh corner `i` has gone where it is now, and the
    // drag's turn and stretch with it when it carries the island.
    let along = |was: &Mesh, i: u32, fi: usize, k: usize| -> Vec2 {
        let (from, to) = (pin_was.get(&i).copied().unwrap_or([f64::NAN; 2]), pin_uv.get(&i).copied().unwrap_or([f64::NAN; 2]));
        let q = uv_at(was, faces[fi], k);
        let [u, w] = [q[0] - from[0], q[1] - from[1]];
        if carried { [to[0] + a * u + b * w, to[1] + c * u + e * w] } else { [to[0] + u, to[1] + w] }
    };
    // The corners the pick missed go where the drag would have taken them.
    if let (Some(lead), Some(pin), true) = (lead, first_pin, carried && nearly_all) {
        for (fi, f) in old.iter_mut().enumerate() {
            for (k, uv) in f.iter_mut().enumerate().filter(|(k, _)| !led.contains(&ids[fi][*k])) {
                *uv = along(lead.was, pin, fi, k);
            }
        }
    }
    // ---- the island's texture units per foot, each way
    let (mut ft, mut uv_area) = (0.0, 0.0);
    for (f, old) in faces.iter().zip(&old) {
        ft += area_of(given, *f);
        uv_area += uv_area_of(old);
    }
    let r = if layer == UvLayer::Base { region_of(d, entry, &face_at(m, faces[0]))? } else { None };
    let aspect = if layer == UvLayer::Base { image_aspect(d, (given, faces[0]))? } else { 1.0 };
    let (sx, sy) = if let Some(r) = r.as_ref().filter(|r| !r.t.repeats) {
        // A picture: its px per foot as laid (each way in its image's px), else its whole width over the island's.
        let px = to_px(r);
        let a = old.iter().flat_map(|f| f.as_chunks::<3>().0).fold(0.0, |a, [p, q, s]| a + tri_area(&px(p), &px(q), &px(s)));
        let dens = if ft > 0.0 && a > 0.0 { (a / ft).sqrt() } else { js_min(r.w, r.h) / js_max(1e-9, ft.sqrt()) };
        (dens / r.sw, dens / r.sh)
    } else {
        // A repeating texture or the Effects layer: its own size from its UVs before (R3), else the repeat size; on an image
        // that isn't square, the same area with its texels square, as a picture's. The repeat size is a width, so with no
        // UVs before a repeat is `size` wide and as high as the image's shape.
        let root = if layer == UvLayer::Base { aspect.sqrt() } else { 1.0 };
        let k = if ft > 0.0 && uv_area > 1e-12 { (uv_area / ft).sqrt() } else { root / size };
        (k / root, k * root)
    };
    let mut ways = Ways { way: Way::Scale(sx, sy), turned: false };
    // Whether the island lay at rest in a frame of its own before the drag (a fold's, or a skewed one's).
    let mut rested = false;
    let mut take_frame = None;
    // The triangles solved turned over: one half of an island folded on a line.
    let mut over: Option<Vec<u8>> = None;
    let held_set = || pin_uv.keys().copied().collect::<JsSet<u32>>();
    match lead {
        None if !pin_uv.is_empty() => {
            // ---- a plain unwrap of an island with pins goes by the hand its pins are in: folded and pinned in both halves (a
            // pin off the line in each), each half keeps its own; pinned in one, all of it is laid that half's way round. A
            // mirrored island that isn't folded is laid mirrored.
            let parted = parted_hands(lay, faces);
            let fold = parted.as_ref().filter(|_| !is_open).and_then(|p| fold_in(lay, faces, mesh, &corner_uvs(lay, faces, mesh, corner), &held_set(), Some(aspect), Some(p)));
            let (wound, turned) = parted.as_ref().map(|p| hands_held(mesh, p, pin_uv.keys().copied())).map_or((false, false), |h| (h.wound, h.turned));
            match fold {
                Some(fold) if wound && turned => over = Some(fold.over),
                Some(_) => ways.turned = turned && !wound,
                None => ways.turned = !(wound && !turned) && uv_map_of(lay, faces).is_some_and(|m| m.mirrored),
            }
        }
        None => {}
        Some(lead) => {
            // ---- live unwrap: the island's own frame
            let own = uv_map_of(lead.was, faces);
            let way = match take {
                Some(t) => t.clone(),
                None => {
                    // The choice is kept on the mesh before the drag: every step of one drag asks again.
                    let on = r.as_ref().map(|r| (r.t.repeats, r.sw, r.sh, r.w, r.h, r.rect));
                    let mut edges: Vec<&String> = cut.iter().collect();
                    edges.sort_unstable();
                    let was: Vec<(&u32, &Vec2)> = pin_was.iter().collect();
                    let key = (faces[0], format!("{:?}", (faces, layer, relax, size, aspect, on, edges, was, &led)));
                    let still: Vec<UvPin> = still.values().cloned().collect();
                    let memo = lead.given.memo.get_or_init(Box::default);
                    memo.live_takes.get_or_try(key, || choose_take(isl, lead, mesh, corner, &held_set(), &still, aspect, uv_area))?
                }
            };
            over = way.over;
            // A folded island's halves keep a hand each, so it isn't mirrored as a whole.
            let mut mirrored = over.is_none() && own.as_ref().is_some_and(|o| o.mirrored);
            // Feet to UV before the drag: the frame chosen, else as ever (an image that isn't square: the island's average).
            let average = own.filter(|_| way.frame.is_none() && aspect != 1.0).map(|o| o.map);
            rested = way.frame.is_some();
            take_frame = way.frame;
            if let Some(before) = way.frame.as_ref().map(map_of_frame).or(average) {
                if carried {
                    // As it lay before, its size too, then through the drag's turn and stretch.
                    let k = average.and_then(|_| size_of(lead.was, faces));
                    ways.way = Way::Carried(frames_of(&k.map_or(before, |k| resized(&before, 1.0 / k))), made, det);
                } else {
                    // An average's size as it is now.
                    ways.way = Way::Frame(frames_of(&if average.is_some() { resized(&before, (sx * sy).sqrt()) } else { before }));
                }
            } else if carried && det < 0.0 {
                mirrored = !mirrored; // turned over by the drag itself
            }
            ways.turned = mirrored;
        }
    }
    let refuse = |why: &str| {
        let state = m.state.map_or(String::new(), |s| format!(" state {}", s.0));
        SohError::new(format!("{what}: part {}{state}'s island of face {} {why}", m.part, faces[0]))
    };
    if !is_open && over.is_none() && !(rested && relax && !pin_uv.is_empty()) {
        let pinned: HashSet<String> = pin_uv.keys().map(|i| pos_key(&std::array::from_fn(|k| mesh.pos[3 * *i as usize + k]))).collect();
        let more = cut_open(given, faces, &island, cut, &pinned).map_err(|e| refuse(match e {
            CutFault::Shape => "closes on itself, and no cut was found that lets it lie flat in one piece. Nothing was changed. Mark seams to cut it open.",
            CutFault::Pins => "closes on itself, and its pins leave no way to cut it open. Nothing was changed. Unpin some of its corners, or mark seams to cut it open.",
        }))?;
        if !more.is_empty() {
            let cut: JsSet<String> = cut.iter().cloned().chain(more).collect();
            let way = lead.map(|_| LiveTake { over: None, frame: take_frame });
            return conformal(&Island { cut: &cut, cut_open: true, ..*isl }, pins, lead, way.as_ref());
        }
    }
    let over = over.as_deref();
    let pin_ft: JsMap<u32, Vec2> = pin_uv.iter().map(|(i, uv)| (*i, ways.to_feet(*uv))).collect();
    let near = |x: &[f64], i: u32, p: &Vec2| jsmath::hypot(&[x[2 * i as usize] - p[0], x[2 * i as usize + 1] - p[1]]);
    let spot = |x: &[f64], i: u32| -> Vec2 { [x[2 * i as usize], x[2 * i as usize + 1]] };
    /// Every corner of the island where `at` says, in feet.
    fn placed(n: usize, ids: &[Vec<usize>], at: impl Fn(usize, usize) -> Vec2) -> Vec<f64> {
        let mut out = vec![0.0; 2 * n];
        for (fi, ids) in ids.iter().enumerate() {
            for (k, i) in ids.iter().enumerate() {
                out[2 * i..2 * i + 2].copy_from_slice(&at(fi, k));
            }
        }
        out
    }
    // ---- an island at rest in a frame of its own (folded, or skewed) goes on from where it lay when it is dragged live:
    // solved anew it could settle another way, as a fold's pins may meet once it is folded and leave its turn and size open.
    // Pinned only at places that meet once it is folded (a corner and its mirror image), a folded island's pins are one
    // place to the solve, wherever they were dragged to.
    let at = pin_ft.keys().find(|i| !led.contains(&(**i as usize))).or(pin_ft.keys().next()).copied();
    let from = match (lead, at) {
        (Some(lead), Some(at)) if rested && relax => Some(placed(n, &ids, |fi, k| ways.to_feet(along(lead.was, at, fi, k)))),
        _ => None,
    };
    let mut one_place: Option<(u32, Vec<f64>)> = None;
    if let (Some(over), Some(at), true) = (over, at, pin_ft.len() >= 2) {
        // From where it lay (or lies), let go of every pin but one: the rest go where the island itself has them.
        let lies = placed(n, &ids, |fi, k| ways.to_feet(lead.map_or_else(|| old[fi][k], |l| along(l.was, at, fi, k))));
        let one: JsMap<u32, Vec2> = pin_ft.get(&at).map(|p| (at, *p)).into_iter().collect();
        let alone = arap_relax(mesh, &lies, &one, Some(over), Some(true), None);
        let there = spot(&alone, at);
        if pin_ft.keys().all(|i| near(&alone, *i, &there) <= ONE_PLACE * ft.sqrt()) {
            one_place = Some((at, alone));
        }
    }
    // The pins it is solved with: one of them alone when they are one place.
    let mut held = &pin_ft;
    let one: JsMap<u32, Vec2>;
    let mut x = match (&from, &one_place) {
        (Some(from), _) => Some(from.clone()),
        (None, Some((at, alone))) => {
            // Solved about one, turned as it lay, and relaxed with all.
            one = pin_ft.get(at).map(|p| (*at, *p)).into_iter().collect();
            held = &one;
            Some(alone.clone())
        }
        _ => lscm(mesh, &pin_ft, over),
    }
    .ok_or_else(|| refuse("is too big or too thin to solve. Nothing was changed. Mark seams to cut it smaller."))?;
    if is_open && pin_ft.len() >= 2 {
        // Its pins alone set its size: those that lay at one place while it was folded shut leave it none.
        let laid = mesh.tris.as_chunks::<3>().0.iter().fold(0.0, |a, t| {
            let [p, q, s] = t.map(|i| spot(&x, i));
            a + tri_area(&p, &q, &s)
        });
        let size = (laid / ft).sqrt();
        if !(size > 1.0 / PINNED_SIZE_MAX && size < PINNED_SIZE_MAX) {
            return Err(refuse(&format!("closes on itself, and cut open its pins lie much too {} for its size. Nothing was changed. Unpin all but one of its corners, or mark seams to cut it open.", if size > 1.0 { "far apart" } else { "near each other" })));
        }
    }
    let by_one = from.is_none() && one_place.is_some();
    match &from {
        Some(from) if relax => {
            // The pins taken to their new places in stages, the rest following each: taken there at once, a far drag could
            // throw the island into another arrangement, and the next one into a third.
            let way = pin_ft.iter().fold(0.0, |way, (i, p)| {
                let s = spot(from, *i);
                js_max(way, jsmath::hypot(&[p[0] - s[0], p[1] - s[1]]))
            });
            let stages = js_max(1.0, (way / (STAGE * ft.sqrt())).ceil());
            let pinned: Vec<f64> = pin_ft.keys().map(|i| f64::from(*i)).collect();
            let go = relaxer(mesh, &pinned, over);
            let about = one_place.as_ref().map(|(at, _)| f64::from(*at));
            for s in 1..=stages as u64 {
                let last = s as f64 == stages;
                let staged: JsMap<u32, Vec2>;
                let pins = if last {
                    &pin_ft
                } else {
                    staged = pin_ft.iter().map(|(i, p)| (*i, std::array::from_fn(|k| {
                        let q = from[2 * *i as usize + k];
                        q + ((p[k] - q) * s as f64) / stages
                    }))).collect();
                    &staged
                };
                x = go(&x, pins, Some(last && one_place.is_none()), about);
            }
        }
        None if relax => x = arap_relax(mesh, &x, held, over, None, None),
        _ => {}
    }
    // ---- turned (never mirrored) to lie as its UVs did, or as By Facing would lay it when it had none
    if held.len() < 2 && from.is_none() {
        let had = uv_area > 1e-12;
        let by: Vec<Vec<Vec2>> = if had {
            old.iter().map(|f| f.iter().map(|p| ways.to_feet(*p)).collect()).collect()
        } else {
            let fs: Vec<(&Mesh, u32)> = faces.iter().map(|f| (&**given, *f)).collect();
            facing_frame_uv(&fs, 1.0, 2.0, Some(1), None)?
        };
        let mut want: Vec<Option<Vec2>> = vec![None; n];
        for (ids, by) in ids.iter().zip(&by) {
            for (i, p) in ids.iter().zip(by) {
                want[*i].get_or_insert(*p);
            }
        }
        let want: Vec<Vec2> = want.into_iter().map(|p| p.unwrap_or([0.0; 2])).collect();
        let have: Vec<Vec2> = x.as_chunks::<2>().0.to_vec();
        let about = held.values().next().copied();
        // UVs laid mirrored against the game's frame (the unwrap never mirrors): fitted to their mirror image, so the island
        // lines up with the old one's axes instead of settling at an odd angle. A layout folded in equal halves, or shut, is
        // neither: 0, not the rounding its signed areas leave.
        let signed = |p: &[Vec2]| {
            let (sum, size) = mesh.tris.as_chunks::<3>().0.iter().enumerate().fold((0.0, 0.0), |(a, size), (t, ijk)| {
                let [i, j, k] = ijk.map(|v| p[v as usize]);
                let s = (j[0] - i[0]) * (k[1] - i[1]) - (k[0] - i[0]) * (j[1] - i[1]);
                (a + if over.is_some_and(|o| o[t] != 0) { -s } else { s }, size + s.abs())
            });
            if sum.abs() > 1e-9 * size { sum } else { 0.0 }
        };
        // Mirrored about the pin when there is one: the fit turns about it, so the mirror must leave it where it is.
        let mirrored = signed(&want) * signed(&have) < 0.0;
        let mc = about.unwrap_or_else(|| bounds_center(want.iter().copied()));
        let target = if mirrored { want.iter().map(|p| [2.0 * mc[0] - p[0], p[1]]).collect() } else { want };
        let f = Fit::of(&have, &target, about);
        // A repeating texture's island is centered where its UVs were; a picture's is placed later.
        let oc = if had { bounds_center(by.iter().flatten().copied()) } else { f.qc };
        let hc = about.unwrap_or_else(|| bounds_center(have.iter().map(|p| f.turn(p))));
        for (to, have) in x.as_chunks_mut::<2>().0.iter_mut().zip(&have) {
            let [rx, ry] = f.turn(have);
            *to = if about.is_some() { [rx, ry] } else { [rx - hc[0] + oc[0], ry - hc[1] + oc[1]] };
        }
    }
    if relax && by_one {
        x = arap_relax(mesh, &x, &pin_ft, over, None, None);
    }
    let uv = |i: &usize| pin_uv.get(&(*i as u32)).copied().unwrap_or_else(|| ways.to_uv([x[2 * i], x[2 * i + 1]]));
    Ok(Solved { uvs: ids.iter().map(|ids| ids.iter().map(uv).collect()).collect(), cut_open: is_open, laps: is_open && laps(mesh, &x) })
}

/// A note on how the unwrapped faces stretch: the worst island mean and triangle, when any stretches past 10%.
fn stretch_note(d: &Arc<Design>, meshes: &[MeshSelection], layer: UvLayer) -> Result<String, SohError> {
    let (mut worst, mut sum, mut area) = (0.0, 0.0, 0.0);
    let mut px_of: HashMap<u8, Vec2> = HashMap::new();
    for ms in meshes {
        let Some(m) = mesh_faces(d, ms.part, ms.state, None) else { continue };
        let pos = m.shape.pos.view();
        for i in ms.picked.iter().filter(|i| **i < m.faces()) {
            let n = face_geom((&m, *i)).normal;
            // Measured in the texture's px, so a picture wider than it is tall doesn't read as stretched.
            let px = if layer == UvLayer::Base {
                let slot = slot_of_face((&m, *i))?;
                match px_of.get(&slot) {
                    Some(px) => *px,
                    None => *px_of.entry(slot).or_insert(image_size_of(d, slot)?),
                }
            } else {
                [1.0, 1.0]
            };
            for t in m.tris(*i) {
                let Some(l) = local_at(pos.tri(t), &n) else { continue };
                let uv: [Vec2; 3] = std::array::from_fn(|k| {
                    let uv = uv_on(&m, 3 * t + k as u32, layer);
                    [uv[0] * px[0], uv[1] * px[1]]
                });
                let s = js_min(1e6, stretch_of(&l, &uv).abs() - 1.0);
                worst = js_max(worst, s);
                sum += s * l.area;
                area += l.area;
            }
        }
    }
    let mean = if area > 0.0 { sum / area } else { 0.0 };
    Ok(if mean > 0.1 || worst > 3.0 { format!(" Mean stretch {}, the worst triangle {}: mark seams to cut the stretched parts apart.", to_fixed(mean, 2), to_fixed(worst, 1)) } else { String::new() })
}

// ------------------------------------------------------------------ seams and pins

const MARK: &str = "can't mark seams";
const CLEAR: &str = "can't clear seams";
const PIN: &str = "can't pin UVs";
const UNPIN: &str = "can't unpin UVs";

/// `entry` with `seams` as its pending seams (None when there are none).
fn with_seams(entry: &Arc<SurfaceEntry>, seams: Vec<PendingSeam>) -> Arc<SurfaceEntry> {
    Arc::new(SurfaceEntry { seams: (!seams.is_empty()).then(|| Arc::new(seams)), ..(**entry).clone() })
}

/// Whether a seam lies on an outline edge of a picked face.
fn on_picked_edges(s: &PendingSeam, meshes: &[MeshSelection]) -> bool {
    let at = Segment { a: s.a, b: s.b };
    meshes
        .iter()
        .filter(|m| s.on_mesh == MeshRef { part: m.part, state: m.state })
        .any(|m| m.picked.iter().any(|i| outline_of((&m.faces, *i)).iter().any(|e| seam_on(at, &e.a, &e.b))))
}

/// The edges two picked faces of a mesh share, by their ends, with the first two faces.
fn shared_edges(m: &MeshSelection) -> Vec<(Segment, [u32; 2])> {
    let mut by: JsMap<&str, (Segment, Vec<u32>)> = JsMap::new();
    for i in &m.picked {
        for e in outline_of((&m.faces, *i)) {
            by.get_or_set(&e.key, || (Segment { a: e.a, b: e.b }, vec![])).1.push(*i);
        }
    }
    by.into_entries().filter_map(|(_, (s, faces))| Some((s, *faces.first_chunk::<2>()?))).collect()
}

/// A seams edit: the seams `add` put in (one entry an edge, by its mesh and ends, the newest kept).
fn merged_seams<'a>(before: &State, add: Vec<PendingSeam>, note: String) -> Result<Made<'a>, SohError> {
    let entry = surface_of(before.design(), before.companion())?;
    let is_new = |s: &PendingSeam| add.iter().any(|a| a.on_mesh == s.on_mesh && seam_on(Segment { a: s.a, b: s.b }, &a.a, &a.b));
    let mut seams: Vec<PendingSeam> = entry.seams.iter().flat_map(|s| s.iter()).filter(|s| !is_new(s)).cloned().collect();
    seams.extend(add);
    Ok(seams_made(before, &entry, seams, note))
}

/// A companion edit that leaves the pending seams `seams`.
fn seams_made<'a>(before: &State, entry: &Arc<SurfaceEntry>, seams: Vec<PendingSeam>, note: String) -> Made<'a> {
    let same = entry.seams.as_ref().map_or(&[][..], |s| &s[..]) == seams;
    marks_made(before, (!same).then(|| with_seams(entry, seams)), vec![note])
}

/// An edit that changes no UV: the design as it is, and the texture list when it changed.
fn marks_made<'a>(before: &State, entry: Option<Arc<SurfaceEntry>>, notes: Vec<String>) -> Made<'a> {
    recording_entry(Made::new(before.design().clone(), ChangeEvent::companion(vec![CompanionKey::Surface]).with_notes(notes)), entry)
}

/// What markSeams marks: the edges two picked faces share, or edges of a part by their ends.
#[derive(Clone)]
pub enum MarkSeamsTarget {
    UvSelections(Vec<UvSelection>),
    PartEdges { part: PartId, state: Option<StateId>, edges: Vec<[Vec3; 2]> },
}

/// markSeams(target, on): marks (on true) or clears (on false) seams for the next unwrap, as one undo step that changes no
/// UV: the edges two picked faces share, or the edges given by their ends ({ part, state?, edges }). A marked seam cuts its
/// island now (islands.rs) and at the next unwrap; a cleared one is joined by the next unwrap. Refuses an edge the part
/// doesn't have.
#[derive(Clone)]
pub struct MarkSeams {
    pub target: MarkSeamsTarget,
    pub on: bool,
}

impl Op for MarkSeams {
    fn label(&self) -> String {
        if self.on { "Mark seams" } else { "Clear seams" }.to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, on) = (before.design(), self.on);
        let what = if on { MARK } else { CLEAR };
        let add: Vec<PendingSeam> = match &self.target {
            MarkSeamsTarget::UvSelections(sel) => {
                let mut add = vec![];
                for m in layer_selection(d, sel, UvLayer::Base, what)? {
                    let on_mesh = MeshRef { part: m.part, state: m.state };
                    add.extend(shared_edges(&m).into_iter().map(|(s, _)| PendingSeam { on_mesh, a: s.a, b: s.b, on }));
                }
                add
            }
            MarkSeamsTarget::PartEdges { part, state, edges } => {
                let sel = UvSelection { part: *part, faces: FacesOrAll::All, state: state.map(StateOrAll::One), include: Some(UvSelectionInclude::All), fault: None };
                let found = layer_selection(d, &[sel], UvLayer::Base, what)?;
                let m = found.first().ok_or_else(|| SohError::arg("a selection with no mesh"))?;
                let pos = m.faces.shape.pos.view();
                for [a, b] in edges {
                    let at = Segment { a: *a, b: *b };
                    let has = (0..m.faces.faces()).any(|f| pos.tris_of(m.faces.tris(f)).any(|t| (0..3).any(|k| seam_on(at, t[k], t[(k + 1) % 3]))));
                    if !has {
                        let list = |p: &Vec3| p.map(to_js_string).join(", ");
                        return Err(SohError::new(format!("{what}: part {part} has no edge from [{}] to [{}]. Nothing was changed.", list(a), list(b))));
                    }
                }
                edges.iter().map(|[a, b]| PendingSeam { on_mesh: MeshRef { part: *part, state: *state }, a: *a, b: *b, on }).collect()
            }
        };
        if add.is_empty() {
            return Err(SohError::new(format!("{what}: the selection holds no edge two of its faces share. Nothing was changed.")));
        }
        let note = format!("{} {} for the next unwrap; no UV changed.", plural(add.len() as f64, "edge", "edges"), if on { "marked as seams" } else { "cleared" });
        merged_seams(before, add, note)
    }
}

/// seamsFromAngle(faces, deg?): marks every edge two picked faces share whose faces meet sharper than `deg`
/// (DEFAULT_CREASE_DEG, 30, when left out), for the next unwrap.
#[derive(Clone)]
pub struct SeamsFromAngle {
    pub sel: Vec<UvSelection>,
    pub deg: Option<f64>,
}

impl Op for SeamsFromAngle {
    fn label(&self) -> String {
        "Seams from angle".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let deg = self.deg.unwrap_or(DEFAULT_CREASE_DEG);
        let cos = jsmath::cos((deg * std::f64::consts::PI) / 180.0);
        let mut add = vec![];
        for m in layer_selection(before.design(), &self.sel, UvLayer::Base, MARK)? {
            let on_mesh = MeshRef { part: m.part, state: m.state };
            for (s, [f, g]) in shared_edges(&m) {
                let (a, b) = (face_geom((&m.faces, f)).normal, face_geom((&m.faces, g)).normal);
                if dot(&a, &b) < cos - 1e-12 {
                    add.push(PendingSeam { on_mesh, a: s.a, b: s.b, on: true });
                }
            }
        }
        let note = format!("{} sharper than {} degrees marked as seams for the next unwrap; no UV changed.", plural(add.len() as f64, "edge", "edges"), to_js_string(deg));
        merged_seams(before, add, note)
    }
}

/// clearPendingSeams(faces): takes away the seams marked or cleared by hand on the picked faces' edges, so the islands are
/// the UVs' own again ("Seams from islands").
#[derive(Clone)]
pub struct ClearPendingSeams {
    pub sel: Vec<UvSelection>,
}

impl Op for ClearPendingSeams {
    fn label(&self) -> String {
        "Seams from islands".to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let d = before.design();
        let entry = surface_of(d, before.companion())?;
        let meshes = layer_selection(d, &self.sel, UvLayer::Base, CLEAR)?;
        let (on, left): (Vec<PendingSeam>, Vec<PendingSeam>) = entry.seams.iter().flat_map(|s| s.iter()).cloned().partition(|s| on_picked_edges(s, &meshes));
        let note = format!("{} marked by hand taken away; the islands are the UVs' own again.", plural(on.len() as f64, "seam", "seams"));
        Ok(seams_made(before, &entry, left, note))
    }
}

/// What pinUVs pins: corners, or every corner of islands by id (read from `faces` when given).
#[derive(Clone)]
pub enum PinUVsTarget {
    Corners { corners: Vec<UvCornerRef> },
    Islands { islands: Vec<String>, faces: Option<Vec<UvSelection>> },
}

#[derive(Clone, Default)]
pub struct PinUVsOpts {
    pub all_states: Option<bool>,
}

/// pinUVs(target, on, layer?): pins (on true) or unpins the corners named ({ corners }: each its part, state, face and
/// corner in tris order) or every corner of the islands named ({ islands, faces? }: ids as uv_islands gives them, read from
/// `faces` when given, as uv_islands was asked; else the whole mesh's island holding the id's face), on `layer` (Base when
/// left out), as one undo step that changes no UV. A pinned corner keeps its UV through every unwrap.
#[derive(Clone)]
pub struct PinUVs {
    pub target: PinUVsTarget,
    pub on: bool,
    pub layer: Option<UvLayer>,
    pub opts: PinUVsOpts,
}

/// What makes two pins one: their mesh, their place and their UV; None for a UV that is no number, which equals nothing.
fn pin_key(p: &UvPin) -> Option<(MeshRef, bool, String, [u64; 2])> {
    let uv = p.uv.map(|x| x + 0.0);
    (!uv.iter().any(|x| x.is_nan())).then(|| (p.on_mesh, p.layer == UvLayer::Effect, pos_key(&p.at), uv.map(f64::to_bits)))
}

impl Op for PinUVs {
    fn label(&self) -> String {
        if self.on { "Pin UVs" } else { "Unpin UVs" }.to_string()
    }

    fn run<'a>(&'a self, before: &'a State, _: &mut Cx) -> Result<Made<'a>, SohError> {
        let (d, c, on) = (before.design(), before.companion(), self.on);
        let what = if on { PIN } else { UNPIN };
        let layer = self.layer.unwrap_or(UvLayer::Base);
        let entry = surface_of(d, c)?;
        let mut corners: Vec<UvCornerRef> = vec![];
        match &self.target {
            PinUVsTarget::Corners { corners: named } => corners.extend(named.iter().cloned()),
            PinUVsTarget::Islands { islands, faces } => {
                for id in islands {
                    // The faces the id was read from (uv_islands' selection), when given; else the whole mesh's island that
                    // starts at its face (island_faces: one running on into lower faces is refused).
                    let r = island_faces(d, c, id, layer, faces.as_deref(), what)?;
                    let (part, state) = (r.mesh.part, r.mesh.state);
                    for face in r.faces {
                        corners.extend((0..r.mesh.faces.corners(face).len() as u32).map(|corner| UvCornerRef { part, state, face, corner }));
                    }
                }
            }
        }
        // Same in all states: each corner in every other state whose face is the same face (R5's rule), the rest named.
        let mut differ: JsMap<PartId, BTreeSet<u8>> = JsMap::new();
        if self.opts.all_states == Some(true) {
            let mut have: HashSet<(PartId, Option<StateId>, u32, u32)> = corners.iter().map(|x| (x.part, x.state, x.face, x.corner)).collect();
            let mut states: BTreeMap<u16, Vec<(StateId, Arc<Mesh>)>> = BTreeMap::new();
            for r in corners.clone() {
                let Some(state) = r.state else { continue };
                let all = states.entry(r.part.0).or_insert_with(|| states_of(d, r.part).unwrap_or_default());
                let face = |m: &Arc<Mesh>| (r.face < m.faces()).then(|| m.clone());
                let mine = all.iter().find(|s| s.0 == state).and_then(|s| face(&s.1));
                for (s, mesh) in all.iter() {
                    if *s == state || have.contains(&(r.part, Some(*s), r.face, r.corner)) {
                        continue;
                    }
                    let same = match (&mine, face(mesh), d.parts.held(r.part)) {
                        (Some(mine), Some(f), Some(p)) => same_state_face(p.ty, (mine, r.face), (&f, r.face))?,
                        _ => false,
                    };
                    if same {
                        have.insert((r.part, Some(*s), r.face, r.corner));
                        corners.push(UvCornerRef { state: Some(*s), ..r.clone() });
                    } else {
                        differ.get_or_set(r.part, BTreeSet::new).insert(s.0);
                    }
                }
            }
        }
        let mut pins: Vec<UvPin> = vec![];
        // The mesh each face named is on, asked for once.
        let mut meshes: HashMap<FaceKey, Arc<Mesh>> = HashMap::new();
        for r in &corners {
            let key = (r.part, r.state, r.face);
            let mesh = match meshes.get(&key) {
                Some(m) => m.clone(),
                None => {
                    let sel = UvSelection { part: r.part, faces: FacesOrAll::These(vec![r.face]), state: r.state.map(StateOrAll::One), include: Some(UvSelectionInclude::All), fault: None };
                    let found = layer_selection(d, &[sel], layer, what)?;
                    let m = found.first().ok_or_else(|| SohError::arg("a selection with no mesh"))?.faces.clone();
                    meshes.insert(key, m.clone());
                    m
                }
            };
            let v = if r.face < mesh.faces() { mesh.corners(r.face).nth(r.corner as usize) } else { None };
            let v = v.ok_or_else(|| SohError::new(format!("{what}: face {} of part {} has no corner {}. Nothing was changed.", r.face, r.part, r.corner)))?;
            pins.push(UvPin { on_mesh: MeshRef { part: r.part, state: r.state }, at: *mesh.shape.pos.view().at(v), uv: uv_on(&mesh, v, layer), layer });
        }
        let mut seen = HashSet::new();
        // A pin whose UV is no number is never found among them, so it isn't fresh.
        let fresh: Vec<UvPin> = pins.into_iter().filter(|p| pin_key(p).is_some_and(|k| seen.insert(k))).collect();
        let old = entry.uv_pins.as_ref().map_or(&[][..], |p| &p[..]);
        let mut next: Vec<UvPin> = old.iter().filter(|p| !pin_key(p).is_some_and(|k| seen.contains(&k))).cloned().collect();
        let places = fresh.iter().map(|p| pos_key(&p.at)).collect::<HashSet<String>>().len();
        if on {
            next.extend(fresh);
        }
        let after = (next != old).then(|| Arc::new(SurfaceEntry { uv_pins: (!next.is_empty()).then(|| Arc::new(next)), ..(*entry).clone() }));
        let mut notes = vec![format!("{} {} on the {} layer; no UV changed.", plural(places as f64, "corner", "corners"), if on { "pinned" } else { "unpinned" }, if layer == UvLayer::Base { "Base" } else { "Effects" })];
        for (part, st) in differ.iter() {
            let one = st.len() == 1;
            let list: Vec<String> = st.iter().map(u8::to_string).collect();
            notes.push(format!(
                "Part {part}: {} {} left as {}, where {} (another triangle count or slot).",
                if one { "state" } else { "states" }, list.join(", "), if one { "it was" } else { "they were" }, if one { "its face differs" } else { "their faces differ" }
            ));
        }
        Ok(marks_made(before, after, notes))
    }
}

// ------------------------------------------------------------------ what a caller gives

/// A pair of finite numbers of a drag; None when left out, refused otherwise.
fn pair(m: &Map, k: &str) -> Result<Option<Vec2>, ()> {
    field(m, k).map(|v| Vec2::from_value(v, k).map_err(|_| ())).transpose()
}

impl UnwrapOptionsDrag {
    fn read(v: &Value) -> Result<UnwrapOptionsDrag, SohError> {
        let read = || -> Result<(UnwrapOptionsDrag, &Map, &Vec<Value>), ()> {
            let Value::Obj(m) = v else { return Err(()) };
            let Some(Value::List(corners)) = m.get("corners") else { return Err(()) };
            let rotate_deg = match field(m, "rotateDeg") {
                None => None,
                Some(Value::Num(x)) if x.is_finite() => Some(*x),
                Some(_) => return Err(()),
            };
            let drag = UnwrapOptionsDrag { corners: vec![], offset: pair(m, "offset")?, rotate_deg, scale: pair(m, "scale")?, pivot: pair(m, "pivot")?, aspect: None };
            if drag.offset.is_none() && drag.rotate_deg.is_none() && drag.scale.is_none() { Err(()) } else { Ok((drag, m, corners)) }
        };
        let (drag, m, corners) = read().map_err(|()| SohError::new(format!("{UNWRAP}: drag is {{ corners, offset?: [du, dv], rotateDeg?, scale?: [su, sv], pivot?: [u, v], aspect? }}, with a move, a turn or a scale")))?;
        check_aspect(UNWRAP, "drag.aspect", m.get("aspect"))?;
        let aspect = if let Some(Value::Num(x)) = m.get("aspect") { Some(*x) } else { None };
        Ok(UnwrapOptionsDrag { corners: corners.iter().map(|c| read_corner(c, "can't transform UVs")).collect::<Result<_, _>>()?, aspect, ..drag })
    }
}

impl FromValue for UnwrapOptions {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        let refuse = |m: &str| SohError::new(format!("{UNWRAP}: {m}"));
        let Value::Obj(m) = v else { return Err(refuse("the options are { method?, relax?, layer?, keepLook?, sizeFt?, angleTolDeg?, alignAxis?, grid?, view?, allStates?, sources?, density?, mirror?, role? }")) };
        let method = match field(m, "method") {
            None | Some(Value::Null) => UnwrapMethod::Conformal,
            Some(v) => if let Value::Str(s) = v { UnwrapMethod::from_name(s) } else { None }.ok_or_else(|| refuse(&format!("method is one of {METHODS}")))?,
        };
        let layer = option_layer(m, UNWRAP)?;
        let relax = option_flag(m, "relax", UNWRAP)?;
        let keep_look = option_flag(m, "keepLook", UNWRAP)?;
        let all_states = option_flag(m, "allStates", UNWRAP)?;
        let number = |k: &str, ok: &dyn Fn(f64) -> bool, why: &str| match field(m, k) {
            None => Ok(None),
            Some(Value::Num(x)) if ok(*x) => Ok(Some(*x)),
            Some(_) => Err(refuse(why)),
        };
        let size_ft = number("sizeFt", &|x| x.is_finite() && x > 0.0, "sizeFt is a number of feet above 0")?;
        let angle_tol_deg = number("angleTolDeg", &|x| (0.0..=180.0).contains(&x), "angleTolDeg is from 0 to 180 degrees")?;
        let align_axis = match field(m, "alignAxis") {
            None => None,
            Some(Value::Null) => Some(None),
            Some(Value::Num(x)) if [0.0, 1.0, 2.0].contains(x) => Some(Some(*x as u8)),
            Some(_) => return Err(refuse("alignAxis is 0 (x), 1 (y), 2 (z), or null for no alignment")),
        };
        let grid = match field(m, "grid") {
            None | Some(Value::Null) => None,
            Some(_) if !method.takes_grid() => return Err(refuse("grid is for the game's methods (facing, face, edges, horizontal, vertical)")),
            Some(v) => {
                // What isn't 16 numbers goes in as one that has none, for the refusal's own words.
                let mut grid = [f64::NAN; 16];
                if let Value::List(l) = v {
                    if l.len() == 16 {
                        l.iter().zip(&mut grid).for_each(|(x, to)| if let Value::Num(x) = x { *to = *x });
                    }
                }
                inverse_of(&grid, false).map_err(|e| in_front(UNWRAP, e))?;
                Some(grid)
            }
        };
        let sources = option_sources(m, UNWRAP)?;
        let mut out = UnwrapOptions { method: Some(method), relax, layer: Some(layer), keep_look, size_ft, angle_tol_deg, align_axis, grid, all_states, sources, ..UnwrapOptions::default() };
        if method == UnwrapMethod::Painting {
            if layer != UvLayer::Base {
                return Err(refuse("unwrap for painting lays the Base layer; effect frames are the game's own"));
            }
            if all_states == Some(true) {
                return Err(refuse("unwrap for painting gives each face texels of its own, so allStates doesn't apply; choose the states to lay"));
            }
            out.painting = PaintingOptions::of(m)?;
            return Ok(out);
        }
        for k in ["density", "mirror", "role"] {
            if field(m, k).is_some() {
                return Err(refuse(&format!("{k} is for method 'painting'")));
            }
        }
        if method == UnwrapMethod::Neighbors && layer != UvLayer::Base {
            return Err(refuse("Continue from neighbors lays the Base layer; effect frames are the game's own"));
        }
        if method == UnwrapMethod::View {
            let view = if let Some(Value::Obj(v)) = m.get("view") {
                let at = |k: &str| v.get(k).and_then(|p| Vec3::from_value(p, k).ok());
                at("eye").zip(at("right")).zip(at("up")).map(|((eye, right), up)| UnwrapOptionsView { eye, right, up })
            } else {
                None
            };
            out.view = Some(view.ok_or_else(|| refuse("'view' needs view: { eye, right, up }, each [x, y, z]"))?);
        }
        if let Some(v) = field(m, "drag") {
            out.drag = Some(UnwrapOptionsDrag::read(v)?);
            if method != UnwrapMethod::Conformal {
                return Err(refuse("drag (live unwrap) goes with the conformal method only"));
            }
        }
        Ok(out)
    }
}

impl MarkSeamsTarget {
    fn read(v: Option<&Value>, what: &str) -> Result<Self, SohError> {
        let refuse = || SohError::new(format!("{what}: the target is a list of faces, or {{ part, state?, edges: [[a, b], ...] }} with each end [x, y, z]"));
        let m = match v {
            Some(v @ Value::List(_)) => return Ok(MarkSeamsTarget::UvSelections(crate::texture::uv::given_selection(Some(v.clone())))),
            Some(Value::Obj(m)) => m,
            _ => return Err(refuse()),
        };
        let Some(Value::List(edges)) = m.get("edges") else { return Err(refuse()) };
        let edges = edges.iter().map(|e| <[Vec3; 2]>::from_value(e, "edges").map_err(|_| refuse())).collect::<Result<Vec<_>, _>>()?;
        let (part, state) = read_mesh_ref(m).ok_or_else(|| SohError::new(format!("{what}: there is no part {}. Nothing was changed.", js_text(m.get("part")))))?;
        Ok(MarkSeamsTarget::PartEdges { part, state, edges })
    }
}

impl FromValue for MarkSeamsTarget {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        MarkSeamsTarget::read(Some(v), MARK)
    }
}

impl PinUVsTarget {
    fn read(v: Option<&Value>, what: &str) -> Result<Self, SohError> {
        if let Some(Value::Obj(m)) = v {
            // `corners` counts first when both are there.
            if let Some(Value::List(corners)) = m.get("corners") {
                return Ok(PinUVsTarget::Corners { corners: corners.iter().map(|c| read_corner(c, what)).collect::<Result<_, _>>()? });
            }
            if let Some(Value::List(ids)) = m.get("islands") {
                let islands = ids.iter().map(|id| String::from_value(id, &format!("{what}: an island's id"))).collect::<Result<_, _>>()?;
                return Ok(PinUVsTarget::Islands { islands, faces: field(m, "faces").map(|v| Vec::from_value(v, what)).transpose()? });
            }
        }
        Err(SohError::new(format!("{what}: the target is {{ corners: [{{ part, state?, face, corner }}] }} or {{ islands: [ids] }}")))
    }
}

impl FromValue for PinUVsTarget {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        PinUVsTarget::read(Some(v), PIN)
    }
}

impl FromValue for PinUVsOpts {
    fn from_value(v: &Value, _: &str) -> Result<Self, SohError> {
        // The original asks only whether it counts as true.
        let all = if let Value::Obj(m) = v { truthy(m.get("allStates")) } else { false };
        Ok(PinUVsOpts { all_states: Some(all) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::header::Stored as StoredPng;
    use crate::format::parts::PartBody;
    use crate::mesh::MeshBuilder;
    use crate::model::testing::{design, made};
    use crate::texture::islands::figures;

    /// Faces by their corners, anticlockwise as seen from outside, their UVs `uv` of each corner's place.
    fn solid(faces: &[Vec<Vec3>], uv: impl Fn(&Vec3) -> Vec2) -> Arc<Mesh> {
        let mut b = MeshBuilder::new(faces.iter().map(|f| f.len() - 2).sum(), faces.len());
        for f in faces {
            let n = crate::vec3::unit_div(&cross(&sub(&f[1], &f[0]), &sub(&f[2], &f[0])));
            for k in 1..f.len() - 1 {
                for p in [f[0], f[k + 1], f[k]] {
                    b.corner(p, n, uv(&p), &[0]);
                }
            }
            b.face(if f.len() == 3 { 1 } else if f.len() == 4 { 2 } else { 3 }, &[0], &[], None);
        }
        b.finish(None)
    }
    /// Straight through the shape, a little askew: the UVs agree at every edge.
    fn through(p: &Vec3) -> Vec2 {
        [f64::from(((p[0] + 0.3 * p[2]) / 16.0) as f32), f64::from(((p[1] + 0.2 * p[2]) / 16.0) as f32)]
    }
    fn boxed(size: &Vec3) -> Arc<Mesh> {
        let m = box_faces(&[0.0; 3], size);
        let mut c = Columns::of(&m);
        c.uv = m.uv.set((0..m.corners_len() as u32).map(|v| (v, through(m.shape.pos.view().at(v)))));
        c.finish(Some(&m))
    }
    /// A profile (radius, height) turned about z in `n` steps, its ends closed by caps where they are off the axis.
    fn turned(profile: &[[f64; 2]], n: usize) -> Arc<Mesh> {
        let at = |i: usize, k: usize| {
            let a = std::f64::consts::TAU * (k % n) as f64 / n as f64;
            [profile[i][0] * jsmath::cos(a), profile[i][0] * jsmath::sin(a), profile[i][1]]
        };
        let mut faces = vec![];
        let last = profile.len() - 1;
        for i in 0..last {
            for k in 0..n {
                let mut f = vec![at(i, k), at(i, k + 1), at(i + 1, k + 1), at(i + 1, k)];
                f.dedup();
                if f[0] == f[f.len() - 1] {
                    f.pop();
                }
                faces.push(f);
            }
        }
        if profile[0][0] > 0.0 && profile[0] != profile[last] {
            faces.push((0..n).rev().map(|k| at(0, k)).collect());
        }
        if profile[last][0] > 0.0 && profile[0] != profile[last] {
            faces.push((0..n).map(|k| at(last, k)).collect());
        }
        solid(&faces, through)
    }
    /// The mesh as part 1, plain or with a picture, with these corners pinned where they lie, unwrapped: its faces and the notes.
    fn unwrapped(m: &Arc<Mesh>, pins: &[u32], relax: bool, look: Option<bool>) -> Result<(Arc<Mesh>, String), String> {
        let mut d = design(vec![Arc::new(made(1, 1, &[]).with_body(PartBody::List { mesh: m.clone(), suffix: [].into() }))]);
        if look.is_some() {
            let rgb: Vec<u8> = (0..64 * 64 * 3).map(|i| (i % 251) as u8).collect();
            let png = crate::geometry::png_encode::encode_png(64, 64, &rgb).unwrap();
            d = crate::texture::slots::with_slots(&d, |s| s[0].image = Some(StoredPng::new(&png))).unwrap();
        }
        let mut c = Companion::default();
        let entry = surface_of(&d, &Arc::new(c.clone())).unwrap();
        let on_mesh = MeshRef { part: PartId(1), state: None };
        let held = pins.iter().map(|v| UvPin { on_mesh, at: *m.shape.pos.view().at(*v), uv: m.uv.at(*v), layer: UvLayer::Base }).collect();
        c.surface = Some(Arc::new(SurfaceEntry { uv_pins: Some(Arc::new(held)), ..(*entry).clone() }));
        let sel = [UvSelection { part: PartId(1), faces: FacesOrAll::All, state: None, include: Some(UvSelectionInclude::All), fault: None }];
        let r = unwrap(&d, &Arc::new(c), &sel, &UnwrapOptions { relax: Some(relax), keep_look: look, ..UnwrapOptions::default() }).map_err(|e| e.message)?;
        Ok((mesh_faces(&r.design, PartId(1), None, None).unwrap(), r.told.notes.join(" ")))
    }
    /// The mean and worst stretch, and how many pairs of triangles lie over each other.
    fn measured(m: &Arc<Mesh>) -> (f64, f64, usize) {
        let d = design(vec![Arc::new(made(1, 1, &[]).with_body(PartBody::List { mesh: m.clone(), suffix: [].into() }))]);
        let sel = [UvSelection { part: PartId(1), faces: FacesOrAll::All, state: None, include: Some(UvSelectionInclude::All), fault: None }];
        let ms = layer_selection(&d, &sel, UvLayer::Base, UNWRAP).unwrap().remove(0);
        let f = figures(&d, &ms, &ms.picked, UvLayer::Base).unwrap();
        // Each a hair smaller about its middle, so those side by side don't meet.
        let tris: Vec<[Vec2; 3]> = (0..m.corners_len() as u32 / 3)
            .map(|t| [0, 1, 2].map(|k| m.uv.at(3 * t + k)))
            .map(|t| {
                let mid = [0, 1].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
                t.map(|p| [0, 1].map(|k| mid[k] + 0.99 * (p[k] - mid[k])))
            })
            .collect();
        let apart = |s: &[Vec2; 3], t: &[Vec2; 3]| {
            [s, t].iter().any(|x| {
                (0..3).any(|k| {
                    let (a, b) = (x[k], x[(k + 1) % 3]);
                    let along = |t: &[Vec2; 3]| t.map(|p| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]));
                    let (p, q) = (along(s), along(t));
                    let (low, high) = (|x: [f64; 3]| x.into_iter().fold(f64::INFINITY, f64::min), |x: [f64; 3]| x.into_iter().fold(f64::NEG_INFINITY, f64::max));
                    high(p) <= low(q) || high(q) <= low(p)
                })
            })
        };
        let over = tris.iter().enumerate().map(|(i, s)| tris[..i].iter().filter(|t| !apart(s, t)).count()).sum();
        (f.stretch, f.max_stretch, over)
    }

    const SIZES: [Vec3; 8] = [[7.0, 3.0, 2.0], [1.1, 2.3, 3.7], [3.3, 7.7, 2.1], [4.0, 4.0, 4.0], [4.0, 3.0, 2.0], [5.0, 3.0, 2.0], [6.5, 2.25, 1.3], [40.0, 2.0, 1.0]];

    /// A whole part leaves its flat-color faces, and both unwraps say so.
    #[test]
    fn a_face_left_out_is_told() {
        let m = boxed(&[4.0, 3.0, 2.0]);
        let mut c = Columns::of(&m);
        c.uv = m.uv.set(m.corners(0).map(|v| (v, [0.0, 0.0])));
        let d = design(vec![Arc::new(made(1, 1, &[]).with_body(PartBody::List { mesh: c.finish(Some(&m)), suffix: [].into() }))]);
        let sel = |include| [UvSelection { part: PartId(1), faces: FacesOrAll::All, state: None, include, fault: None }];
        for method in [UnwrapMethod::Conformal, UnwrapMethod::Painting] {
            let notes = |include| unwrap(&d, &Arc::default(), &sel(include), &UnwrapOptions { method: Some(method), ..UnwrapOptions::default() }).map_err(|e| e.message).unwrap().told.notes.join(" ");
            assert!(notes(None).contains("1 face left as it was: zero UVs: a flat-color face (include: \"all\""), "{}", notes(None));
            assert!(!notes(Some(UvSelectionInclude::All)).contains("left as"));
        }
    }

    #[test]
    fn a_closed_box_is_cut_open_and_lies_flat() {
        for size in &SIZES {
            let m = boxed(size);
            for relax in [false, true] {
                for look in [None, Some(false), Some(true)] {
                    for pins in [&[][..], &[0], &[0, 7]] {
                        let what = format!("{size:?}, relax {relax}, look {look:?}, pins {pins:?}");
                        let (after, notes) = unwrapped(&m, pins, relax, look).unwrap_or_else(|e| panic!("{what}: {e}"));
                        let (mean, worst, over) = measured(&after);
                        assert!(notes.contains("cut open"), "{what}: {notes}");
                        // Two pins say how far apart they lie, which the box bends to; else each face keeps its shape.
                        assert!(if pins.len() < 2 { worst < 1e-3 } else { worst < 0.5 }, "{what}: stretch {mean}, {worst}");
                        assert_eq!(over, 0, "{what}");
                        // A pin holds: some corner at its place shows its UV.
                        let pos = m.shape.pos.view();
                        assert!(pins.iter().all(|v| (0..after.corners_len() as u32).any(|w| pos.at(w) == pos.at(*v) && after.uv.at(w) == m.uv.at(*v))), "{what}");
                    }
                }
            }
        }
    }

    #[test]
    fn other_closed_shapes_are_cut_open_or_refused_in_words() {
        let ball: Vec<[f64; 2]> = (0..=12).map(|i| (i, std::f64::consts::PI * f64::from(i) / 12.0)).map(|(i, a)| [if i % 12 == 0 { 0.0 } else { 3.0 * jsmath::sin(a) }, -3.0 * jsmath::cos(a)]).collect();
        let sheet = [[0.0, 0.0, 0.0], [5.0, 0.0, 0.0], [5.0, 3.0, 0.0], [0.0, 3.0, 0.0]];
        let back: Vec<Vec3> = [0, 3, 2, 1].map(|k| sheet[k]).into();
        // The profile, the steps, and the most stretch: none where the faces can lie flat.
        for (name, m, most) in [
            ("drum", turned(&[[3.0, 0.0], [3.0, 5.0]], 12), 1e-3),
            ("drum of 48", turned(&[[3.0, 0.0], [3.0, 5.0]], 48), 1e-3),
            ("cone", turned(&[[3.0, 0.0], [0.0, 5.0]], 16), 1e-3),
            ("ring", turned(&[[4.0, 0.0], [6.0, 0.0], [6.0, 2.0], [4.0, 2.0], [4.0, 0.0]], 16), 1e-3),
            ("ball", turned(&ball, 24), 1.0),
            ("a sheet and its back", solid(&[sheet.into(), back], through), 1e-3),
        ] {
            for relax in [false, true] {
                for pins in [&[][..], &[0]] {
                    let (after, notes) = unwrapped(&m, pins, relax, None).unwrap_or_else(|e| panic!("{name}: {e}"));
                    let (mean, _, over) = measured(&after);
                    assert!(notes.contains("cut open") && mean < most, "{name}, relax {relax}: stretch {mean}");
                    // A ring's sides are too long to lie beside each other in one piece; the note says so.
                    assert_eq!((over > 0, notes.contains("over each other")), (name == "ring", name == "ring"), "{name}: {over}, {notes}");
                }
            }
        }
        // Two boxes joined along one edge: no cut makes one piece with one rim of them.
        let two = |a: Vec3| solid(&(0..6).map(|f| { let (m, k) = (box_faces(&a, &a.map(|x| x + 2.0)), [0u32, 4, 2, 1]); [k[0], k[1], k[2], k[3]].map(|c| *m.shape.pos.view().at(6 * f + c)).into() }).collect::<Vec<Vec<Vec3>>>(), through);
        let mut b = MeshBuilder::new(24, 12);
        for m in [two([0.0; 3]), two([2.0, 2.0, 0.0])] {
            b.copy_faces(&m, 0..6);
        }
        let e = unwrapped(&b.finish(None), &[], true, None).err();
        assert!(e.as_ref().is_some_and(|e| e.contains("Mark seams")), "{e:?}");
        // Two corners straight behind each other show one UV: pinned both, they leave the box no size.
        let m = turned(&[[3.0, 0.0], [3.0, 5.0]], 4);
        let mut c = Columns::of(&m);
        c.uv = m.uv.set((0..m.corners_len() as u32).map(|v| (v, [m.shape.pos.view().at(v)[0] / 16.0, m.shape.pos.view().at(v)[1] / 16.0].map(fround))));
        let m = c.finish(Some(&m));
        let pos = m.shape.pos.view();
        let behind = (1..m.corners_len() as u32).find(|v| pos.at(*v)[..2] == pos.at(0)[..2] && pos.at(*v)[2] != pos.at(0)[2]).unwrap();
        for relax in [false, true] {
            let e = unwrapped(&m, &[0, behind], relax, None).err();
            assert!(e.as_ref().is_some_and(|e| e.contains("Unpin")), "{e:?}");
        }
        // Every corner pinned: nothing is laid, so nothing is cut.
        let m = boxed(&SIZES[0]);
        let (after, notes) = unwrapped(&m, &(0..36).collect::<Vec<_>>(), true, None).unwrap();
        assert!(after.uv.same(&m.uv) || (0..36).all(|v| after.uv.at(v) == m.uv.at(v)));
        assert!(!notes.contains("cut open"));
    }
}
