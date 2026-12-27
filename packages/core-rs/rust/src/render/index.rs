// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A software renderer to PNG (render/index.ts): Claude's eyes on a design. Orthographic named views fitted to the design
//! (or a perspective camera for looking around inside). Surfaces are lit, sampled and blended as the game's ship shader
//! and draw order do (game_draw.rs, lighting.rs, scene.rs, own_textures.rs, theme.rs, ported from its source), by default
//! as the designer's Preview shows a ship. Over that go the ways of seeing the game doesn't have: cutaways (whose back
//! faces are drawn, lit from behind), silhouette and crease outlines, highlights, labels, and overlays for the parts the
//! finished ship doesn't show (voids, paths) and for problem points. The library textures come from the bundle
//! (library.rs); without it their average colors stand in. textures 'flat' is a plain diagram: one color a triangle under
//! one fixed light.
//!
//! What one call works out once (`Job`): the reference pictures decoded, the problems, and for a contact sheet the scene
//! and the overlays, which its tiles share.

use crate::checks::delta::problem_key;
use crate::checks::index::{check_design, CheckOptions};
use crate::checks::problem::Problem;
use crate::companion::DesignState;
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{BARRIER, ENVIRONMENT_VOID, HULL_VOID, LIFT, PATH_LADDER, PATH_WALK, ROOM, ROOM_VOID};
use crate::format::parts::{part_type_name, Part, PartId};
use crate::format::units::FEET_PER_METER;
use crate::build::kit::held_parts;
use crate::build::rooms::list_mesh;
use crate::geometry::png_encode::encode_png;
use crate::given::plural;
use crate::js::jsmath::{cos, hypot3};
use crate::js::jsnum::{js_max, js_min, js_round, to_js_string};
use crate::js::map::{JsMap, JsSet};
use crate::mesh::Mesh;
use crate::model::bodies::path_ends;
use crate::model::index::is_omitted;
use crate::model::state_parts::{decode_state_meshes, LIFT_ROOM_VOID};
use crate::planned::Makers;
use crate::render::cameras::{custom_camera, fit_scale, is_ortho_view, ortho_camera, to_camera, view_captions, view_extents, view_fov, Camera, CustomView, ViewName, FOV_DEG, VIEW_NAMES};
use crate::render::effect_clock::{effect_clock_at, is_aerial_platform, EffectClock, EffectState};
use crate::render::face_colours::start_clock;
use crate::render::form_look::{draw_form, FormDrawOptions};
use crate::render::game_draw::{draw_game, draw_references, reference_texture, DrawnReference, GameDrawOptions, HullDraw};
use crate::render::game_screens::{Alert, Screens};
use crate::render::hull_states::{lost_in, shield_of, streaks_of, HullState, ShipState};
use crate::render::icon_parts::IconParts;
use crate::render::labels::{format_number, layout_labels, LabelInput, LabelInputScaleBar};
use crate::render::lighting::Look;
use crate::render::marks::ruler::{draw_ruler, RulerInput};
use crate::render::own_textures::{EmpireOptions, ShownEmpire};
use crate::render::part_colors::{color_line, draw_faint, tint};
use crate::render::pixel_owners::pixel_owners;
use crate::render::raster::{clip_project, depth_slack, downsample, draw_blended, draw_disc, draw_line, draw_opaque, draw_text, fill_rect, outlines, scan_tri, scan_tri_over, to_screen, ClipPlane, Frame, OutlineOptions, ScreenTri};
use crate::render::sampler::{Texture, PALETTE_TEXTURE_LIMIT_BYTES};
use crate::render::scene::{build_scene, check_doors, designer_state, finite, finite_tri, in_room, preview_state, read_doors, solid_faces, DoorsShown, Scene, SceneOptions};
use crate::render::single_user::single_user_empire;
use crate::render::theme::{theme_rgb, ThemeColors};
use crate::texture::image::{rng, ImageBudget};
use crate::vec3::{dot, Vec3};
use crate::wire::Value;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

named! {
    pub enum Overlay {
        Voids = "voids",
        Paths = "paths",
        Problems = "problems",
        Sketches = "sketches",
    }
}

/// RenderOptions.doors: read already, or as a caller gave it, which only the design can check (scene.rs).
#[derive(Clone)]
pub enum DoorsGiven {
    Read(DoorsShown),
    Asked(Value),
}

/// What a render is asked for; the contact sheets take them too and go by their own views, whatever `view` says.
#[derive(Clone, Default)]
pub struct RenderOptions {
    /// A named orthographic view (default three-quarter), or a camera of your own: { eye, target, up? } with fovDeg (the vertical field of view, 1 to 170, default 70) for a perspective one, or orthoHeight (feet from the picture's bottom ...
    pub view: Option<RenderOptionsView>,
    /// Width and height in pixels (default 768; a contact sheet's tiles default to 512).
    pub size: Option<f64>,
    /// Cut the design in half along the view: everything nearer than its middle (or a camera's target) is removed.
    pub cutaway: Option<bool>,
    pub overlays: Option<Vec<Overlay>>,
    /// Part ids drawn in orange, outlined, and seen through whatever hides them.
    pub highlight: Option<Vec<PartId>>,
    /// The caption, a scale bar, the overlay legend and marker numbers (default true).
    pub labels: Option<bool>,
    /// The state doors and landing gear are drawn in.
    pub state: Option<DesignState>,
    /// Single doors' states, by part id, whatever `state` says of the rest: 'open', 'closed', or an AuScDoor state from 0 (closed) through 1 to 9 (10% to 90% open) and 10 (open) to 14: { 8710: 'open' } opens that hatch alone.
    pub doors: Option<DoorsGiven>,
    /// The problems the problems overlay marks, numbered by their place in this list from 1: pass checkDesign(d).problems when you already have it.
    pub problems: Option<Vec<Problem>>,
    /// 'full' (the default): textures, paint, glow, self-illumination and surface effects per pixel, as the game draws them in `look`. 'flat': each triangle in one color, its texture's average with its paint over it, under one fixed ...
    pub textures: Option<RenderOptionsTextures>,
    /// How surface effects show (render/effect-clock.ts): 'live' (the default) as the game's designer shows them, the FTL drives, the maneuver drive and transporter pads at Low on odd seconds; 'low' or 'high' holding one; 'off' none.
    pub effects: Option<EffectState>,
    /// The moment on the game's clock the effects are drawn at, in seconds (0 or more): which of the six frames a second shows, the random frames drawn with dice seeded by the whole second, so the same time always draws the same picture.
    pub effect_time: Option<f64>,
    /// Which of the game's drawings to show. 'preview' (the default): the designer's Preview, a powered ship with nobody aboard, its rooms lit, lights on and drive idling, under the designer's three suns (no star). 'edit': the plain ...
    pub look: Option<Look>,
    /// Rooms lit by their own lights, and windows glowing with them (default true; always false in the edit view).
    pub room_light: Option<bool>,
    /// Light worked out at each pixel from interpolated normals (the current client's option) rather than at each corner (default false).
    pub per_pixel_lighting: Option<bool>,
    /// The empire's theme colors, for faces painted in them (default: the game designer's, DEFAULT_THEME: blue, near black and gold; a ship in game shows its empire's instead, and the notes say so).
    pub theme_colors: Option<ThemeColors>,
    /// The empire whose name, flag and engine glow the ship shows; what isn't given is a neutral placeholder, no empire's. 'single-user': the one the game's single-user designer makes (AuApp::InitDesignerMode, OpenShoresMain@5972fc2 ...
    pub empire: Option<RenderOptionsEmpire>,
    /// Each Sketch part's image, by part id: the bytes of the file its sketchPath names, read by the caller under its own file rules (core reads no path a part names).
    pub sketch_images: Option<JsMap<u32, Arc<[u8]>>>,
    /// Why a Sketch part's image isn't in sketchImages, by part id, as the caller's own file check found it (sketchMissWhy gives the words): the note names it instead of saying only that no image was given.
    pub sketch_misses: Option<JsMap<u32, String>>,
    /// Which pictures icon parts (berths, posts, spots and the rest.
    pub icon_parts: Option<IconParts>,
    /// Silhouette and crease lines, which the game doesn't draw (default true).
    pub outlines: Option<bool>,
    /// 'light' (the default), or 'dark': nearly black, as space is, against which engine glow and glass read as in the game.
    pub background: Option<RenderOptionsBackground>,
    /// Reference pictures drawn in the scene, each a flat picture: centered on `origin`, its right along `u` and its up along `v` (unit and square, as seen from its front), `widthFt` wide and as tall as its picture's aspect makes it, at ...
    pub references: Option<Vec<RenderReference>>,
    /// The sketches' strokes, each a list of points in world feet (sketchStrokesWorld), drawn as lines over the ship when overlays holds 'sketches', fainter where the ship is in front of them.
    pub sketches: Option<Vec<Vec<Vec3>>>,
    /// Part ids left out: not drawn, not framed and not described, as if the design didn't hold them (the parts the user hid, for a render of what they see).
    pub leave_out: Option<Vec<PartId>>,
    /// How the surfaces are drawn, as the app's view can show them: 'solid' (the default), 'wireframe' (each part's face outlines as lines, no fill: the parts behind show through), or 'faceOrientation' (the back of every face, the side ...
    pub display: Option<RenderOptionsDisplay>,
    /// Clip planes, each kept side the points p with normal·p ≤ offset (feet; the normal need not be unit): only what lies on the kept side of every plane is drawn, the ship, its back faces and the reference pictures cut as a cutaway ...
    pub clip: Option<Vec<RenderClip>>,
    /// The tables, chairs and old-style consoles' seats and screens the game draws in a ship and its designer doesn't (default false).
    pub models: Option<bool>,
    /// What the alert screens show, and every screen with somebody aboard: the hull's own alert stands over a lesser one asked for.
    pub alert: Option<Alert>,
    /// The ship at rest, under way, in warp or a wormhole, damaged, or with its shields up (hull_states.rs); left out, the Preview's idling ship.
    pub ship_state: Option<ShipState>,
    /// The share of the hull that is lost, 0 to 1; without ship_state, of a ship 'damaged'.
    pub damage: Option<f64>,
    /// Part ids each drawn in a color of its own, by their order here (part_colors.rs), the light on them kept; the description names the colors.
    pub color_parts: Option<Vec<PartId>>,
    /// Part ids drawn alone and framed; every other part that `leave_out` doesn't take is a faint outline.
    pub only: Option<Vec<PartId>>,
    /// Part ids outlined in orange with their numbers, seen through whatever hides them; nothing is laid over their own surface, as `highlight` does.
    pub mark: Option<Vec<PartId>>,
    /// Lines drawn in the marks' orange, each a list of points in feet, fainter where the ship is in front of them: the edges a change made.
    pub mark_lines: Option<Vec<Vec<Vec3>>>,
    /// Marks in feet along the picture's edges (marks/ruler.rs; default false). Not on a contact sheet.
    pub ruler: Option<bool>,
}

#[derive(Clone)]
pub enum RenderOptionsView {
    ViewName(ViewName),
    CustomView(CustomView),
}

named! {
    pub enum RenderOptionsTextures {
        Full = "full",
        Flat = "flat",
    }
}

#[derive(Clone)]
pub enum RenderOptionsEmpire {
    EmpireOptions(EmpireOptions),
    SingleUser,
}

named! {
    pub enum RenderOptionsBackground {
        Light = "light",
        Dark = "dark",
    }
}

/// A reference picture for a render (RenderOptions.references).
#[derive(Clone)]
pub struct RenderReference {
    pub png: Vec<u8>,
    pub origin: Vec3,
    pub u: Vec3,
    pub v: Vec3,
    pub width_ft: f64,
    pub opacity: f64,
    /// What the description calls it ('ref-1'); 'picture 1' and so on, by place in the list, when left out.
    pub name: Option<String>,
}

named! {
    pub enum RenderOptionsDisplay {
        Solid = "solid",
        Wireframe = "wireframe",
        FaceOrientation = "faceOrientation",
    }
}

/// A clip plane for a render (RenderOptions.clip): the points p with normal·p ≤ offset are kept.
#[derive(Clone)]
pub struct RenderClip {
    pub normal: Vec3,
    pub offset: f64,
}

#[derive(Clone)]
pub struct RenderWithNotesResult {
    pub png: Vec<u8>,
    pub notes: Vec<String>,
}

#[derive(Clone)]
pub struct RenderWithDescriptionResult {
    pub png: Vec<u8>,
    pub description: String,
}

#[derive(Clone)]
pub struct ContactSheetWithDescriptionResult {
    pub png: Vec<u8>,
    pub description: String,
}

#[derive(Clone)]
pub struct ContactSheetWithNotesResult {
    pub png: Vec<u8>,
    pub notes: Vec<String>,
}

const DEFAULT_SIZE: f64 = 768.0;
const DEFAULT_TILE: f64 = 512.0;
/// The largest supersampled buffer side: at 3072² the buffers (28 bytes a pixel with textures) take about 265 MB.
const SUPERSAMPLE_MAX: u32 = 3072;

/// The flat picture's ambient light, and its key light.
const AMBIENT: f64 = 0.32;
const DIFFUSE: f64 = 0.78;
/// An opacity past which a triangle is worth drawing.
const SEEN: f64 = 0.003;
const HIGHLIGHT: Vec3 = [1.0, 0.5, 0.05];
const INK: Vec3 = [0.09, 0.1, 0.13];
/// Face orientation's back faces: the app's back-face red (#ff5c5c).
const BACK_FACE: Vec3 = [1.0, 92.0 / 255.0, 92.0 / 255.0];
/// Wireframe's lines against the dark background.
const WIRE_ON_DARK: Vec3 = [0.85, 0.87, 0.9];
const BG_TOP: Vec3 = [0.95, 0.955, 0.965];
const BG_BOTTOM: Vec3 = [0.84, 0.86, 0.89];
/// The dark background: the designer clears to black (OpenShoresMain@5972fc2 src/lib/designer/core/audesignerview.cpp:3308);
/// a shade above it, so a black hull's edge shows.
const BG_DARK: Vec3 = [0.02, 0.02, 0.03];
const WALK: Vec3 = [0.95, 0.55, 0.0];
const LADDER: Vec3 = [0.75, 0.1, 0.8];
const PROBLEM: Vec3 = [0.9, 0.08, 0.08];
/// Sketch strokes: a yellow green no other overlay uses.
const SKETCH: Vec3 = [0.45, 0.75, 0.05];
const GLASS: Vec3 = [0.72, 0.84, 0.96];
/// The rules between a contact sheet's tiles.
const RULE: Vec3 = [150.0, 155.0, 165.0];
const LIBRARY_NOTE: &str = "the bundled library textures couldn't be read (packages/core-rs/assets/textures), so library textures are drawn as their average colors";
const SHIP_ONLY_NOTE: &str = "the game's models, alerts, damage and ship states show on a ship only, so not in the edit and form looks nor in flat textures";
/// The most covered parts a reference line names one by one.
const COVERED_NAMED: usize = 12;

/// The flat picture's key light, in camera space (right, up, forward): from the upper left, in front of the design.
fn key_light() -> Vec3 {
    let l = [-0.45, 0.6, -0.66];
    let n = hypot3(l[0], l[1], l[2]);
    l.map(|x| x / n)
}

/// What the voids overlay shows a part as.
#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Room,
    Hull,
    Environment,
    Barrier,
}

impl Shown {
    const ALL: [Shown; 4] = [Shown::Room, Shown::Hull, Shown::Environment, Shown::Barrier];

    fn color(self) -> Vec3 {
        match self {
            Shown::Room => [0.2, 0.45, 1.0],
            Shown::Hull => [0.1, 0.7, 0.35],
            Shown::Environment => [0.0, 0.7, 0.75],
            Shown::Barrier => [0.9, 0.15, 0.15],
        }
    }

    /// One and more of them, in a description.
    fn words(self) -> [&'static str; 2] {
        match self {
            Shown::Room => ["room void", "room voids"],
            Shown::Hull => ["hull void", "hull voids"],
            Shown::Environment => ["environment void", "environment voids"],
            Shown::Barrier => ["barrier", "barriers"],
        }
    }
}

/// A void's or barrier's faces, for the voids overlay; a lift's room void state counts as a room void.
fn void_faces(p: &Part) -> Option<(&Arc<Mesh>, Shown)> {
    let kind = match p.ty {
        ROOM_VOID | LIFT => Shown::Room,
        HULL_VOID => Shown::Hull,
        ENVIRONMENT_VOID => Shown::Environment,
        BARRIER => Shown::Barrier,
        _ => return None,
    };
    if is_omitted(p) {
        return None;
    }
    if p.ty != LIFT {
        return list_mesh(p).map(|m| (m, kind));
    }
    let body = decode_state_meshes(p).ok()??;
    body.meshes.iter().find(|m| m.state == LIFT_ROOM_VOID).map(|m| (&m.mesh, kind))
}

struct VoidShown {
    kind: Shown,
    /// The corners of its triangles, and its faces' boundary edges.
    tris: Vec<[Vec3; 3]>,
    edges: Vec<[Vec3; 2]>,
}

struct PathShown {
    ends: [Vec3; 2],
    ladder: bool,
}

/// A problem point, with its problem's number: its place in the list of problems, from 1.
#[derive(Clone)]
struct PointShown {
    at: Vec3,
    num: usize,
}

#[derive(Default)]
struct Overlays {
    voids: Vec<VoidShown>,
    paths: Vec<PathShown>,
    problems: Vec<PointShown>,
}

/// The boundary edges of a face (edges its triangles don't share), as pairs of corners.
fn face_outline(m: &Mesh, f: u32, out: &mut Vec<[Vec3; 2]>) {
    let bits = |p: &Vec3| p.map(|x| if x == 0.0 { 0 } else if x.is_nan() { u64::MAX } else { x.to_bits() });
    let mut edges: JsMap<[[u64; 3]; 2], [Vec3; 2]> = JsMap::new();
    for t in m.shape.pos.view().tris_of(m.tris(f)) {
        for i in 0..3 {
            let (a, b) = (t[i], t[(i + 1) % 3]);
            let (p, q) = (bits(a), bits(b));
            let key = if p < q { [p, q] } else { [q, p] };
            if edges.delete(&key).is_none() {
                edges.set(key, [*a, *b]);
            }
        }
    }
    out.extend(edges.values().filter(|e| e.iter().flatten().all(|x| x.is_finite())));
}

/// The voids and paths overlays' geometry.
fn collect_overlays(d: &Design, wanted: &[Overlay]) -> Overlays {
    let mut o = Overlays::default();
    let (voids, paths) = (wanted.contains(&Overlay::Voids), wanted.contains(&Overlay::Paths));
    for p in held_parts(d) {
        if let Some((m, kind)) = void_faces(p).filter(|_| voids) {
            let mut v = VoidShown { kind, tris: vec![], edges: vec![] };
            v.tris.extend(m.shape.pos.view().tris_of(0..m.corners_len() as u32 / 3).filter(|t| finite_tri(*t)).map(|t| t.map(|p| *p)));
            (0..m.faces()).for_each(|f| face_outline(m, f, &mut v.edges));
            o.voids.push(v);
        }
        if paths && (p.ty == PATH_WALK || p.ty == PATH_LADDER) && !is_omitted(p) {
            if let Some(ends) = path_ends(p).filter(|e| e.iter().all(|p| finite(&p[..]))) {
                o.paths.push(PathShown { ends: *ends, ladder: p.ty == PATH_LADDER });
            }
        }
    }
    o
}

/// Every point the view should fit: the solids, and the overlays asked for.
fn fit_points(scene: &Scene, ov: &Overlays) -> Vec<f64> {
    let mut out = scene.fit.clone();
    out.extend(ov.voids.iter().flat_map(|v| &v.tris).flatten().flatten());
    out.extend(ov.paths.iter().flat_map(|p| &p.ends).flatten());
    out.extend(ov.problems.iter().flat_map(|p| &p.at));
    out
}

// ------------------------------------------------------------------ one call

/// One call's design and options, and what it works out once.
struct Job<'a> {
    /// The design drawn: without the parts left out, and with `only`, without the others.
    d: Arc<Design>,
    /// The others of `only`: faint outlines.
    others: Vec<PartId>,
    /// The caller's. Problems are found in it, so a part left out doesn't make the check of what is left report it missing.
    whole: &'a Arc<Design>,
    o: &'a RenderOptions,
    found: OnceCell<Vec<Problem>>,
    pictures: OnceCell<Vec<Texture>>,
}

/// What is drawn, before a camera looks at it.
struct Shot {
    scene: Arc<Scene>,
    /// The inside of the ship is drawn.
    inside: bool,
    overlays: Overlays,
    points: Vec<f64>,
}

impl<'a> Job<'a> {
    fn new(d: &'a Arc<Design>, o: &'a RenderOptions) -> Result<Job<'a>, SohError> {
        let mut job = Job { d: d.clone(), others: vec![], whole: d, o, found: OnceCell::new(), pictures: OnceCell::new() };
        let mut out: BTreeSet<PartId> = o.leave_out.iter().flatten().copied().collect();
        if let Some(only) = &o.only {
            job.others = d.parts.iter().map(|p| p.id).filter(|id| !only.contains(id) && !out.contains(id)).collect();
            out.extend(&job.others);
        }
        if !out.is_empty() {
            job.check_options(o.view.as_ref())?;
            let left: Vec<Arc<Part>> = d.parts.iter().filter(|p| !out.contains(&p.id)).cloned().collect();
            job.d = Design::made((*d.head).clone(), d.parts.after(left.into()));
        }
        Ok(job)
    }

    fn wanted(&self) -> &[Overlay] {
        self.o.overlays.as_deref().unwrap_or(&[])
    }

    fn wants(&self, o: Overlay) -> bool {
        self.wanted().contains(&o)
    }

    /// The problems marked: the caller's, else check_design's; none when the check refuses.
    fn problems(&self) -> &[Problem] {
        if !self.wants(Overlay::Problems) {
            return &[];
        }
        match &self.o.problems {
            Some(given) => given,
            None => self.found.get_or_init(|| check_design(self.whole, &CheckOptions::default()).map(|r| r.problems).unwrap_or_default()),
        }
    }

    fn pictures(&self) -> &[Texture] {
        self.pictures.get().map_or(&[], |p| p)
    }

    /// The reference pictures, checked and decoded when first asked for.
    fn read_pictures(&self) -> Result<&[Texture], SohError> {
        if self.pictures.get().is_none() {
            let _ = self.pictures.set(read_references(self.o.references.as_deref().unwrap_or(&[]))?);
        }
        Ok(self.pictures())
    }

    /// The corners of the reference pictures, for a view to fit where nothing of the ship is drawn.
    fn picture_corners(&self) -> Result<Vec<f64>, SohError> {
        let mut out = vec![];
        for (r, tex) in self.o.references.iter().flatten().zip(self.read_pictures()?) {
            let (right, up) = (r.width_ft / 2.0, r.width_ft * f64::from(tex.h) / f64::from(tex.w) / 2.0);
            for (s, t) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                out.extend([0, 1, 2].map(|k| r.origin[k] + s * right * r.u[k] + t * up * r.v[k]));
            }
        }
        Ok(out)
    }

    /// The look a render draws in and the state its doors and gear are in. An explicit `state` (such as `GearIs::Stored`
    /// in `Look::Preview`) is always honored; when left out, Preview uses `preview_state()` and Edit/Flight use
    /// `designer_state()`. The flat picture draws in the edit look, and Form the parts that Preview shows.
    fn drawn_state(&self) -> (Look, DesignState) {
        let look = if self.is_flat() { Look::Edit } else if self.look() == Look::Form { Look::Preview } else { self.look() };
        (look, self.o.state.unwrap_or_else(|| *if look == Look::Preview { preview_state() } else { designer_state() }))
    }

    fn look(&self) -> Look {
        self.o.look.unwrap_or(Look::Preview)
    }

    fn is_flat(&self) -> bool {
        self.o.textures == Some(RenderOptionsTextures::Flat)
    }

    /// Whether the picture is of a ship, which the game's models, live screens and hull states are drawn on.
    fn is_ship(&self) -> bool {
        !self.is_flat() && !matches!(self.look(), Look::Edit | Look::Form)
    }

    /// The hull's state, where one is asked for: damage alone is a damaged ship's.
    fn ship_state(&self) -> Option<ShipState> {
        self.o.ship_state.or(self.o.damage.map(|_| ShipState::Damaged)).filter(|_| self.is_ship())
    }

    /// What the screens show with somebody aboard, where an alert or damage is asked for.
    fn screens(&self) -> Option<Screens> {
        let (state, o) = (self.ship_state(), self.o);
        let live = self.is_ship() && (o.alert.is_some() || o.damage.is_some() || state == Some(ShipState::Damaged));
        live.then(|| Screens::new(o.alert, lost_in(state, o.damage), o.effect_time.unwrap_or(0.0) * 1000.0))
    }

    /// The hull's state as a camera looking along `toward` sees it, at `ms` on the game's clock.
    fn hull(&self, toward: &Vec3, ms: f64) -> Result<Option<HullDraw>, SohError> {
        let Some(state) = self.ship_state() else { return Ok(None) };
        let contrail = match &self.o.empire {
            Some(RenderOptionsEmpire::EmpireOptions(e)) => e.contrail,
            _ => None,
        };
        Ok(Some(HullDraw {
            state: HullState::new(&self.d, state, self.o.damage),
            streaks: streaks_of(&self.d, state, toward, contrail)?,
            shield: if state == ShipState::Shields { shield_of(&self.d, ms / 1000.0)? } else { None },
        }))
    }

    fn clip(&self) -> &[RenderClip] {
        self.o.clip.as_deref().unwrap_or(&[])
    }

    fn cutaway(&self) -> bool {
        self.o.cutaway == Some(true)
    }

    /// The doors shown otherwise than their state says, checked against the design.
    fn doors(&self) -> Result<Option<DoorsShown>, SohError> {
        Ok(match &self.o.doors {
            None => None,
            Some(DoorsGiven::Read(doors)) => {
                check_doors(&self.d, doors)?;
                Some(doors.clone())
            }
            Some(DoorsGiven::Asked(v)) => Some(read_doors(&self.d, v)?),
        })
    }

    fn scene(&self, view: Option<&RenderOptionsView>) -> Result<(Arc<Scene>, bool), SohError> {
        let (o, (look, state)) = (self.o, self.drawn_state());
        let doors = self.doors()?;
        theme_rgb(o.theme_colors.as_ref())?;
        let (empire, theme) = match &o.empire {
            None => (None, o.theme_colors.clone()),
            Some(RenderOptionsEmpire::EmpireOptions(e)) => (Some(ShownEmpire { name: e.name.clone(), flag: e.flag.clone(), contrail: e.contrail, single_user: None }), o.theme_colors.clone()),
            Some(RenderOptionsEmpire::SingleUser) => {
                let one = single_user_empire()?;
                (Some(ShownEmpire { name: one.name, flag: one.flag, contrail: None, single_user: Some(true) }), Some(over(one.theme, o.theme_colors.as_ref())))
            }
        };
        let eye = match view {
            Some(RenderOptionsView::CustomView(v)) => Some(v),
            _ => None,
        };
        let mut so = SceneOptions {
            look,
            room_light: look != Look::Edit && o.room_light.unwrap_or(!self.cutaway()),
            inside: true,
            aboard: eye.is_some_and(|v| in_room(&self.d, &v.eye)),
            theme,
            empire,
            doors,
            sketch_images: o.sketch_images.clone(),
            sketch_misses: o.sketch_misses.clone(),
            icon_parts: o.icon_parts,
            models: o.models == Some(true),
            screens: self.screens(),
        };
        let scene = build_scene(&self.d, &state, &so)?;
        if look == Look::Edit || self.cutaway() || !self.clip().is_empty() || inside_visible(eye, &scene.fit) {
            return Ok((scene, true));
        }
        so.inside = false;
        Ok((build_scene(&self.d, &state, &so)?, false))
    }

    /// The scene, the overlays over it and every point the view should fit: the reference pictures' when there is nothing else.
    fn shot(&self, view: Option<&RenderOptionsView>) -> Result<Shot, SohError> {
        let (scene, inside) = self.scene(view)?;
        let mut overlays = collect_overlays(&self.d, self.wanted());
        for (i, p) in self.problems().iter().enumerate() {
            overlays.problems.extend(p.points.iter().flatten().filter(|at| finite(&at[..])).map(|at| PointShown { at: *at, num: i + 1 }));
        }
        let mut points = fit_points(&scene, &overlays);
        if points.is_empty() {
            points = self.picture_corners()?;
        }
        Ok(Shot { scene, inside, overlays, points })
    }

    /// What of the options can't be drawn, in the original's words. What a wrong type would be is refused where the options
    /// are read.
    fn check_options(&self, view: Option<&RenderOptionsView>) -> Result<(), SohError> {
        let (o, refuse) = (self.o, |why: &str| Err(SohError::new(why)));
        if !o.mark_lines.iter().flatten().flatten().all(|p| finite(&p[..])) {
            return refuse("markLines is a list of lines, each a list of points [x, y, z] in feet");
        }
        if !o.sketches.iter().flatten().flatten().all(|p| finite(&p[..])) {
            return refuse("sketches is a list of strokes, each a list of points [x, y, z] in feet");
        }
        for (what, l) in [("colorParts", &o.color_parts), ("only", &o.only)] {
            if let Some(id) = l.iter().flatten().find(|id| self.whole.parts.held(**id).is_none()) {
                return refuse(&format!("{what}: there is no part {id} in this design"));
            }
        }
        if o.only.as_ref().is_some_and(Vec::is_empty) {
            return refuse("only is a list of one part id or more");
        }
        if let Some(t) = o.effect_time.filter(|t| !(t.is_finite() && *t >= 0.0)) {
            let t = if t.is_finite() { to_js_string(t) } else { "null".to_owned() };
            return refuse(&format!("effectTime is a number of seconds, 0 or more, not {t}"));
        }
        if let Some(x) = o.damage.filter(|x| !(0.0..=1.0).contains(x)) {
            let x = if x.is_finite() { to_js_string(x) } else { "null".to_owned() };
            return refuse(&format!("damage is the share of the hull that is lost, from 0 to 1, not {x}"));
        }
        if let Some(RenderOptionsEmpire::EmpireOptions(EmpireOptions { contrail: Some(c), .. })) = &o.empire {
            if !c.iter().all(|x| (0.0..=255.0).contains(x)) {
                return refuse("empire.contrail is [r, g, b], each from 0 to 255");
            }
        }
        if let Some(RenderOptionsView::CustomView(v)) = view {
            custom_camera(v, 16.0)?;
        }
        self.read_pictures()?;
        if !self.clip().iter().all(|c| finite(&c.normal[..]) && c.normal.iter().any(|x| *x != 0.0) && c.offset.is_finite()) {
            return refuse("clip is a list of planes, each { normal: [x, y, z] (not all 0), offset } in feet, keeping normal·p ≤ offset");
        }
        Ok(())
    }
}

/// Theme `t` with the colors `given` has in place of its own.
fn over(t: ThemeColors, given: Option<&ThemeColors>) -> ThemeColors {
    let Some(g) = given else { return t };
    ThemeColors {
        exterior_primary: g.exterior_primary.or(t.exterior_primary),
        exterior_secondary: g.exterior_secondary.or(t.exterior_secondary),
        exterior_tertiary: g.exterior_tertiary.or(t.exterior_tertiary),
        interior_primary: g.interior_primary.or(t.interior_primary),
        interior_secondary: g.interior_secondary.or(t.interior_secondary),
        interior_tertiary: g.interior_tertiary.or(t.interior_tertiary),
    }
}

fn check_size(n: f64) -> Result<u32, SohError> {
    if n.fract() != 0.0 || !(16.0..=4096.0).contains(&n) {
        return Err(SohError::new(format!("size must be a whole number of pixels from 16 to 4096, not {}", to_js_string(n))));
    }
    Ok(n as u32)
}

/// Each reference checked and its picture decoded: PNG bytes that decode, a finite origin, u and v unit and square, a width
/// above 0, an opacity 0 to 1. The pictures together count against one call's image budget (ImageBudget), from their
/// headers, before any is decoded.
fn read_references(refs: &[RenderReference]) -> Result<Vec<Texture>, SohError> {
    let pngs: Vec<&[u8]> = refs.iter().map(|r| &r.png[..]).collect();
    ImageBudget::new("references", None).pngs(&pngs)?;
    let read = |(i, r): (usize, &RenderReference)| {
        let refuse = |why: String| Err(SohError::new(format!("references[{i}]{why}")));
        for (k, x) in [("origin", &r.origin), ("u", &r.u), ("v", &r.v)] {
            if !finite(&x[..]) {
                return refuse(format!(".{k} is [x, y, z]: three finite numbers"));
            }
        }
        let off = |a: &Vec3| (hypot3(a[0], a[1], a[2]) - 1.0).abs() > 1e-6;
        if off(&r.u) || off(&r.v) || dot(&r.u, &r.v).abs() > 1e-6 {
            return refuse(": u and v are unit and square to each other".to_owned());
        }
        if !(r.width_ft.is_finite() && r.width_ft > 0.0) {
            return refuse(".widthFt is a number of feet above 0".to_owned());
        }
        if !(0.0..=1.0).contains(&r.opacity) {
            return refuse(".opacity is a number from 0 to 1".to_owned());
        }
        reference_texture(&r.png).or_else(|e| refuse(format!(".png can't be read: {}", e.message)))
    };
    refs.iter().enumerate().map(read).collect()
}

/// How far an eye can be and still see the ship's inside drawn: its extents' diagonal and 250 m
/// (DaSc::RenderEnvironmentObject, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:8717-8739). An
/// orthographic view, named or custom, has no eye distance: the inside is drawn.
fn inside_visible(eye: Option<&CustomView>, pts: &[f64]) -> bool {
    let Some(v) = eye.filter(|v| !is_ortho_view(v)) else { return true };
    let Some([lo, hi]) = box_round(pts.as_chunks::<3>().0) else { return true };
    // From the ship's own origin, as rmod.ViewLoc gives it.
    hypot3(v.eye[0], v.eye[1], v.eye[2]) < hypot3(hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]) + 250.0 * FEET_PER_METER
}

fn box_round<'a>(pts: impl IntoIterator<Item = &'a Vec3>) -> Option<[Vec3; 2]> {
    let mut b: Option<[Vec3; 2]> = None;
    for p in pts {
        let [lo, hi] = b.get_or_insert([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]]);
        for k in 0..3 {
            lo[k] = js_min(lo[k], p[k]);
            hi[k] = js_max(hi[k], p[k]);
        }
    }
    b
}

/// Whether world point p lies on the kept side of every clip plane.
fn kept_by(clip: &[RenderClip], p: &Vec3) -> bool {
    clip.iter().all(|c| dot(&c.normal, p) <= c.offset)
}

/// The segment a-b cut to the kept side of every clip plane (world space), or None when nothing of it is kept. A segment
/// crossing a plane is drawn up to it, as the ship's faces are.
fn clip_segment(clip: &[RenderClip], a: &Vec3, b: &Vec3) -> Option<[Vec3; 2]> {
    let (mut p, mut q) = (*a, *b);
    for RenderClip { normal, offset } in clip {
        let (dp, dq) = (dot(normal, &p) - offset, dot(normal, &q) - offset);
        if dp > 0.0 && dq > 0.0 {
            return None;
        }
        if dp > 0.0 {
            let t = dp / (dp - dq);
            p = [0, 1, 2].map(|k| p[k] + t * (q[k] - p[k]));
        } else if dq > 0.0 {
            let t = dq / (dq - dp);
            q = [0, 1, 2].map(|k| q[k] + t * (p[k] - q[k]));
        }
    }
    Some([p, q])
}

/// The overlays the clip planes leave: a void or path with any part on the kept side (a void's corner or edge, a path's
/// segment), drawn up to the cut; the problem points on the kept side.
struct Left<'a> {
    voids: Vec<&'a VoidShown>,
    paths: Vec<&'a PathShown>,
    problems: Vec<&'a PointShown>,
}

fn clip_overlays<'a>(ov: &'a Overlays, clip: &[RenderClip]) -> Left<'a> {
    let void_kept = |v: &&VoidShown| v.tris.iter().flatten().any(|p| kept_by(clip, p)) || v.edges.iter().any(|[a, b]| clip_segment(clip, a, b).is_some());
    Left {
        voids: ov.voids.iter().filter(|v| clip.is_empty() || void_kept(v)).collect(),
        paths: ov.paths.iter().filter(|p| clip_segment(clip, &p.ends[0], &p.ends[1]).is_some()).collect(),
        problems: ov.problems.iter().filter(|p| kept_by(clip, &p.at)).collect(),
    }
}

/// A direction in camera space.
fn turned(cam: &Camera, n: &Vec3) -> Vec3 {
    to_camera(&Camera { origin: [0.0; 3], ..cam.clone() }, n)
}

/// A clip plane in camera space. It keeps normal·p ≤ offset in the world, which is -normal·p ≥ -offset; with p = origin +
/// R·q (q in camera space): -(normal·R)·q ≥ normal·origin - offset, ClipPlane's n·q ≥ d.
fn clip_plane(c: &RenderClip, cam: &Camera) -> ClipPlane {
    ClipPlane { n: turned(cam, &c.normal).map(|x| -x), d: dot(&c.normal, &cam.origin) - c.offset }
}

/// Which half a cutaway removes, by view: the half facing the camera, cut on the ship's own planes, so a side view shows
/// the centerline profile, a top view a deck plan and a three-quarter view the inside of the near side.
fn cut_normal(view: ViewName) -> Vec3 {
    match view {
        ViewName::Front => [0.0, 1.0, 0.0],
        ViewName::Back => [0.0, -1.0, 0.0],
        ViewName::Left | ViewName::ThreeQuarter => [-1.0, 0.0, 0.0],
        ViewName::Right | ViewName::ThreeQuarterRear => [1.0, 0.0, 0.0],
        ViewName::Top => [0.0, 0.0, 1.0],
        ViewName::Bottom => [0.0, 0.0, -1.0],
    }
}

/// A cutaway's section in camera space. A named view cuts through the middle of the rooms (of the whole design when it has
/// none) on the plane cut_normal gives; a camera of the caller's own, perspective or orthographic, cuts at its target,
/// square to its line of sight (the eye-to-target direction, which an orthographic one looks along too).
fn cut_plane(d: &Design, view: &RenderOptionsView, cam: &Camera, pts: &[f64]) -> ClipPlane {
    let (n, c) = match view {
        RenderOptionsView::ViewName(view) => {
            let rooms = held_parts(d).filter(|p| p.ty == ROOM && !is_omitted(p)).filter_map(|p| list_mesh(p));
            let corners = rooms.flat_map(|m| m.shape.pos.view().tris_of(0..m.corners_len() as u32 / 3)).filter(|t| finite_tri(*t)).flatten();
            let [lo, hi] = box_round(corners).or_else(|| box_round(pts.as_chunks::<3>().0)).unwrap_or([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]]);
            (cut_normal(*view), [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0))
        }
        RenderOptionsView::CustomView(v) => (cam.fwd.map(|x| -x), v.target),
    };
    // Keep dot(n, p - c) <= 0. With p = origin + R·q (q in camera space): -(n·R)·q >= n·(origin - c).
    ClipPlane { n: turned(cam, &n).map(|x| -x), d: n[0] * (cam.origin[0] - c[0]) + n[1] * (cam.origin[1] - c[1]) + n[2] * (cam.origin[2] - c[2]) }
}

// ------------------------------------------------------------------ drawing

fn bg_at(y: u32, h: u32, dark: bool) -> Vec3 {
    if dark {
        return BG_DARK;
    }
    let u = f64::from(y) / js_max(1.0, f64::from(h) - 1.0);
    [0, 1, 2].map(|k| BG_TOP[k] + (BG_BOTTOM[k] - BG_TOP[k]) * u)
}

fn paint_background(f: &mut Frame, dark: bool) {
    let h = f.h;
    for (y, row) in f.rgb.chunks_exact_mut(3 * f.w as usize).enumerate() {
        let c = bg_at(y as u32, h, dark).map(|x| x as f32);
        row.as_chunks_mut::<3>().0.fill(c);
    }
}

/// A triangle of the scene in camera space, and its unit outward normal there; None for one of no size.
fn seen_tri(scene: &Scene, cam: &Camera, i: usize) -> Option<([Vec3; 3], Vec3, f64)> {
    let [a, b, c] = corners(scene, cam, i);
    // Outward normal: the game stores corners clockwise seen from outside, so in world space it is (c - a) × (b - a).
    // Camera space (right, up, forward) is left-handed, which flips a cross product: there it is (b - a) × (c - a).
    let (e1, e2) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
    let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
    let len = hypot3(n[0], n[1], n[2]);
    (len > 0.0).then_some(([a, b, c], n, len))
}

fn corners(scene: &Scene, cam: &Camera, i: usize) -> [Vec3; 3] {
    let p = scene.pos[9 * i..9 * i + 9].as_chunks::<3>().0;
    [0, 1, 2].map(|k| to_camera(cam, &p[k]))
}

fn is_facing(cam: &Camera, a: &Vec3, n: &Vec3) -> bool {
    if cam.ortho { n[2] < 0.0 } else { dot(n, a) < 0.0 }
}

struct FlatOptions<'a> {
    cutaway: bool,
    highlight: &'a JsSet<PartId>,
    planes: &'a [ClipPlane],
    dark: bool,
    outlines: bool,
}

/// The flat picture: each triangle facing the camera (and, in a cutaway, the inside of anything but a room) in one color
/// under one fixed light, with a little depth fog (orthographic) and the highlight's tint; then outlines; then translucent
/// faces, back to front. Returns whether each triangle belongs to a highlighted part. `blend_top`, where given, takes the
/// nearest translucent triangle blended at each pixel.
fn draw_flat(f: &mut Frame, scene: &Scene, cam: &Camera, o: &FlatOptions<'_>, mut blend_top: Option<&mut [i32]>) -> Vec<u8> {
    let (w, n, light) = (f.w as usize, scene.n as usize, key_light());
    let (mut normals, mut shade, mut is_hl) = (vec![0f32; 3 * n], vec![0f32; n], vec![0u8; n]);
    let mut translucent: Vec<(usize, Vec<ScreenTri>, f64)> = vec![];
    for i in (0..n).filter(|i| f64::from(scene.opacity[*i]) > SEEN) {
        let Some(([a, b, c], raw, len)) = seen_tri(scene, cam, i) else { continue };
        let mut m = raw.map(|x| x / len);
        let inside = !is_facing(cam, &a, &m);
        // Glass is drawn from both sides: builders often face it inward (the Lancer's bridge windows do), and drawn it still
        // reads as glass.
        let glass = f64::from(scene.opacity[i]) < 0.999;
        if inside && !glass && (!o.cutaway || scene.room[i] != 0) {
            continue;
        }
        if inside {
            m = m.map(|x| -x);
        }
        (0..3).for_each(|k| normals[3 * i + k] = m[k] as f32);
        let mut lit = AMBIENT + DIFFUSE * js_max(0.0, dot(&m, &light));
        if inside && !glass {
            lit *= 0.6;
        }
        // Self-illumination mixes the lit color toward white (OpenShoresMain@5972fc2
        // src/lib/graphics/resources/shaders/Sc.v.glsl:66-67).
        shade[i] = (lit + (1.0 - lit) * f64::from(scene.emit[i])) as f32;
        is_hl[i] = u8::from(o.highlight.has(&PartId(scene.part[i] as u16)));
        let tris = clip_project(cam, &a, &b, &c, o.planes);
        if tris.is_empty() {
            continue;
        }
        if glass {
            translucent.push((i, tris, (a[2] + b[2] + c[2]) / 3.0));
        } else {
            tris.iter().for_each(|t| draw_opaque(f, t, i as i32));
        }
    }
    // Resolve: the flat color, a little depth fog (orthographic), the highlight tint.
    let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
    if cam.ortho {
        for (k, _) in f.depth.iter().zip(&f.id).filter(|(_, id)| **id >= 0) {
            let k = f64::from(*k);
            if k < lo {
                lo = k;
            }
            if k > hi {
                hi = k;
            }
        }
    }
    let span = if hi > lo { hi - lo } else { 1.0 };
    let color = |i: usize, k: usize| f64::from(scene.col[3 * i + k]);
    for y in 0..w {
        let bg = bg_at(y as u32, f.w, o.dark);
        for p in y * w..(y + 1) * w {
            let Ok(i) = usize::try_from(f.id[p]) else { continue };
            let s = f64::from(shade[i]);
            for k in 0..3 {
                let mut c = color(i, k) * s;
                if is_hl[i] != 0 {
                    c += (HIGHLIGHT[k] * s - c) * 0.65;
                }
                if cam.ortho {
                    c += (bg[k] - c) * (0.22 * ((hi - f64::from(f.depth[p])) / span));
                }
                f.rgb[3 * p + k] = c as f32;
            }
        }
    }
    if o.outlines {
        draw_outlines(f, &normals, cam);
    }
    translucent.sort_by(|p, q| q.2.total_cmp(&p.2));
    for (i, tris, _) in translucent {
        let s = f64::from(shade[i]);
        // A cool tint, so glass reads as glass whatever its texture.
        let mut c = [0, 1, 2].map(|k| (color(i, k) + (GLASS[k] - color(i, k)) * 0.3) * s);
        if is_hl[i] != 0 {
            c = [0, 1, 2].map(|k| c[k] + (HIGHLIGHT[k] * s - c[k]) * 0.65);
        }
        for t in &tris {
            draw_blended(f, t, &c, js_min(1.0, f64::from(scene.opacity[i])), true, blend_top.as_deref_mut().map(|top| (top, i as i32)));
        }
    }
    is_hl
}

/// Outlines: silhouettes dark, creases as a darkening.
fn draw_outlines(f: &mut Frame, normals: &[f32], cam: &Camera) {
    let pixel_ft = if cam.ortho { 1.0 / cam.scale } else { 0.0 };
    let o = OutlineOptions { normals: normals.to_vec(), depth_tol: if cam.ortho { 2.5 * pixel_ft } else { 0.01 }, ortho: cam.ortho, crease_cos: cos((38.0 * PI) / 180.0) };
    let marks = outlines(f, &o);
    for (px, m) in f.rgb.as_chunks_mut::<3>().0.iter_mut().zip(marks) {
        match m {
            0 => {}
            2 => *px = INK.map(|x| x as f32),
            _ => *px = px.map(|x| (f64::from(x) * 0.55) as f32),
        }
    }
}

/// Face orientation: every triangle seen from its back (the side the game culls; a see-through one too) drawn in BACK_FACE
/// where it is the nearest surface, lightly shaded so its shape reads. It takes the pixel's depth and triangle, so the
/// description counts the part it belongs to there.
fn draw_back_faces(f: &mut Frame, scene: &Scene, cam: &Camera, planes: &[ClipPlane]) {
    let light = key_light();
    for i in 0..scene.n as usize {
        let Some(([a, b, c], n, len)) = seen_tri(scene, cam, i) else { continue };
        if is_facing(cam, &a, &n) {
            continue;
        }
        // Lit as the side seen: the normal turned toward the viewer.
        let shade = 0.75 + 0.25 * js_max(0.0, -dot(&n, &light) / len);
        let color = BACK_FACE.map(|k| (k * shade) as f32);
        for t in clip_project(cam, &a, &b, &c, planes) {
            let slack = depth_slack(&t);
            scan_tri(f.w, f.h, &t, |p, k, _, _| {
                let was = f64::from(f.depth[p]);
                if k < was - slack {
                    return;
                }
                f.depth[p] = js_max(k, was) as f32;
                f.id[p] = i as i32;
                f.rgb[3 * p..3 * p + 3].copy_from_slice(&color);
            });
        }
    }
}

/// How a line of an overlay is drawn: its color, its width in buffer pixels, its share where it shows and where it is hidden.
struct Pen {
    color: Vec3,
    width: f64,
    alpha: f64,
    hidden: f64,
}

/// A segment clipped to the clip planes and the near plane, then drawn.
fn draw_segment(f: &mut Frame, cam: &Camera, clip: &[RenderClip], a: &Vec3, b: &Vec3, pen: &Pen) {
    let Some([a, b]) = clip_segment(clip, a, b) else { return };
    let (mut p, mut q) = (to_camera(cam, &a), to_camera(cam, &b));
    if !cam.ortho {
        if p[2] <= cam.near && q[2] <= cam.near {
            return;
        }
        let cut = |p: &Vec3, q: &Vec3| {
            let s = (cam.near + 1e-6 - p[2]) / (q[2] - p[2]);
            [0, 1, 2].map(|k| p[k] + s * (q[k] - p[k]))
        };
        if p[2] <= cam.near {
            p = cut(&p, &q);
        }
        if q[2] <= cam.near {
            q = cut(&q, &p);
        }
    }
    let (p, q) = (to_screen(cam, &p), to_screen(cam, &q));
    draw_line(f, p[0], p[1], p[2], q[0], q[1], q[2], &pen.color, pen.width, pen.alpha, pen.hidden);
}

/// Where a world point is on the screen; None behind the near plane.
fn project(cam: &Camera, p: &Vec3) -> Option<Vec3> {
    let c = to_camera(cam, p);
    (cam.ortho || c[2] > cam.near).then(|| to_screen(cam, &c))
}

/// What one view's picture shows, for its description.
struct Seen<'a> {
    /// The ids of the parts that own a pixel of the picture, ascending.
    parts: Vec<i32>,
    /// The kinds of the voids shown, the paths that are ladders and the problems of the points, by the clip planes' leave.
    voids: Vec<Shown>,
    ladders: Vec<bool>,
    points: Vec<usize>,
    /// The problems the markers are numbered from (marker n is problems[n - 1]).
    problems: &'a [Problem],
    /// How many markers of each problem number lie inside the picture.
    markers: BTreeMap<usize, usize>,
    refs: Option<RefsSeen>,
}

/// The reference pictures in a picture: their names, those on the cut, and each part they cover with the share of its
/// pixels (0 to 1).
struct RefsSeen {
    names: Vec<String>,
    on_cut: Vec<String>,
    covered: Vec<(i32, f64)>,
}

struct Picture<'a> {
    rgb: Vec<u8>,
    notes: Vec<String>,
    seen: Option<Seen<'a>>,
}

fn slot_notes(scene: &Scene) -> Vec<String> {
    let mut notes = vec![];
    let list = |l: &[u8]| l.iter().map(u8::to_string).collect::<Vec<_>>().join(", ");
    let what = |l: &[u8]| if l.len() == 1 { "image of palette slot" } else { "images of palette slots" };
    let (undecoded, over_total) = (&scene.tex.undecoded, &scene.tex.over_total);
    if !undecoded.is_empty() {
        let its = if undecoded.len() == 1 { "the slot's library texture is" } else { "those slots' library textures are" };
        notes.push(format!("the {} {} can't be decoded, so {its} drawn instead (checkDesign says why)", what(undecoded), list(undecoded)));
    }
    if !over_total.is_empty() {
        let (arent, its) = if over_total.len() == 1 { ("isn't", "The slot's library texture is") } else { ("aren't", "Those slots' library textures are") };
        let mib = to_js_string(PALETTE_TEXTURE_LIMIT_BYTES / 1_048_576.0);
        notes.push(format!("the {} {} {arent} drawn: with the slots before, the palette's images would take more than {mib} MiB here. {its} drawn instead", what(over_total), list(over_total)));
    }
    notes
}

/// Renders one view to 8-bit RGB. `scale` (pixels per foot at `size`) is the shared scale of a contact sheet, and `shot` the
/// scene its tiles share. With `describe`, also says what the picture shows (`seen`); the pixels are the same either way.
fn render_rgb<'a>(job: &'a Job<'_>, view: Option<&RenderOptionsView>, size: u32, sheet: Option<(&Shot, Option<f64>)>, describe: bool) -> Result<Picture<'a>, SohError> {
    job.check_options(view)?;
    let (o, d) = (job.o, &job.d);
    let default_view = RenderOptionsView::ViewName(ViewName::ThreeQuarter);
    // Supersampled 2x, up to 3072 px a side internally (a 1536 px image or smaller); larger images are drawn 1:1.
    let ss = if size * 2 <= SUPERSAMPLE_MAX { 2 } else { 1 };
    let (w, ssf) = (size * ss, f64::from(ss));
    let mine;
    let (shot, scale) = match sheet {
        Some((shot, scale)) => (shot, scale),
        None => {
            mine = job.shot(view)?;
            (&mine, None)
        }
    };
    let view = view.unwrap_or(&default_view);
    let Shot { scene, points, .. } = shot;
    // The framing is the whole design's; what is drawn over the picture is what the clip planes leave.
    let clip = job.clip();
    let ov = clip_overlays(&shot.overlays, clip);
    let mut f = Frame::new(w, w);
    let dark = o.background == Some(RenderOptionsBackground::Dark);
    paint_background(&mut f, dark);
    let mut notes = vec![];
    if !job.is_flat() && scene.tex.library_missing {
        notes.push(LIBRARY_NOTE.to_owned());
    }
    notes.extend(slot_notes(scene));
    if !job.is_ship() && (o.models == Some(true) || o.alert.is_some() || o.ship_state.is_some() || o.damage.is_some()) {
        notes.push(SHIP_ONLY_NOTE.to_owned());
    }
    let references = o.references.as_deref().unwrap_or(&[]);
    let ref_names: Vec<String> = references.iter().enumerate().map(|(i, r)| r.name.clone().unwrap_or_else(|| format!("picture {}", i + 1))).collect();
    let seen_of = |parts: Vec<i32>, markers: BTreeMap<usize, usize>, refs: Option<RefsSeen>| Seen {
        parts,
        voids: ov.voids.iter().map(|v| v.kind).collect(),
        ladders: ov.paths.iter().map(|p| p.ladder).collect(),
        points: ov.problems.iter().map(|p| p.num).collect(),
        problems: job.problems(),
        markers,
        refs,
    };
    // Nothing of the ship, and no reference picture either (shot): the background alone.
    if points.is_empty() {
        let seen = describe.then(|| seen_of(vec![], BTreeMap::new(), None));
        return Ok(Picture { rgb: downsample(&f, ss), notes, seen });
    }
    let cam = match view {
        RenderOptionsView::ViewName(v) => {
            let e = view_extents(*v, points);
            ortho_camera(*v, e.as_ref(), f64::from(w), scale.map_or_else(|| fit_scale(e.as_ref(), f64::from(w)), |s| s * ssf))
        }
        RenderOptionsView::CustomView(v) => custom_camera(v, f64::from(w))?,
    };
    // The near plane, and a cutaway's section (see cut_plane). The clip planes cut the ship and the reference pictures, not
    // the overlays.
    let mut clipped_planes = if cam.ortho { vec![] } else { vec![ClipPlane { n: [0.0, 0.0, 1.0], d: cam.near }] };
    clipped_planes.extend(clip.iter().map(|c| clip_plane(c, &cam)));
    let cut = job.cutaway().then(|| cut_plane(d, view, &cam, points));
    let planes: Vec<ClipPlane> = clipped_planes.iter().chain(&cut).cloned().collect();
    // What is cut open shows its back faces, as in a cutaway.
    let opened = job.cutaway() || !clip.is_empty();
    let mut highlight = JsSet::new();
    o.highlight.iter().flatten().for_each(|id| {
        highlight.add(*id);
    });
    let outlined = o.outlines.unwrap_or(true);
    let is_hl;
    // The nearest translucent triangle at each pixel, for the description (f.id holds the opaque one).
    let mut blend_top: Option<Vec<i32>>;
    if job.is_flat() {
        blend_top = describe.then(|| vec![-1; f.id.len()]);
        is_hl = draw_flat(&mut f, scene, &cam, &FlatOptions { cutaway: opened, highlight: &highlight, planes: &planes, dark, outlines: outlined }, blend_top.as_deref_mut());
    } else if job.look() == Look::Form {
        let r = draw_form(&mut f, scene, &cam, &FormDrawOptions { opened, planes: &planes, highlight: &highlight, highlight_color: HIGHLIGHT, outlines: outlined, solid_windows: !shot.inside })?;
        is_hl = r.is_hl;
        blend_top = Some(r.blend_top);
        notes.extend(r.notes);
    } else {
        let effects = o.effects.unwrap_or(EffectState::Live);
        let (effect_clock, effect_ms) = clock_at(o.effect_time)?;
        let r = draw_game(
            &mut f,
            scene,
            &cam,
            &GameDrawOptions {
                look: job.look(),
                per_pixel: o.per_pixel_lighting == Some(true),
                cutaway: opened,
                inspect: job.cutaway() && o.room_light.is_none(),
                highlight: highlight.clone(),
                highlight_color: HIGHLIGHT,
                ss: ssf,
                planes: planes.clone(),
                solid_windows: !shot.inside,
                glow_on_background: dark,
                fov_deg: match view {
                    RenderOptionsView::CustomView(v) if !is_ortho_view(v) => view_fov(v),
                    _ => FOV_DEG,
                },
                after_opaque: Box::new(|f, normals| {
                    if outlined {
                        draw_outlines(f, normals, &cam);
                    }
                }),
                effects,
                effect_clock,
                effect_ms,
                aerial_platform: Some(is_aerial_platform(d)),
                hull: job.hull(&cam.fwd, effect_ms)?,
            },
        )?;
        is_hl = r.is_hl;
        blend_top = Some(r.blend_top);
        notes.extend(scene.notes.iter().cloned().chain(r.notes));
    }
    if let Some(parts) = &o.color_parts {
        tint(&mut f, scene, blend_top.as_deref(), parts, job.look() == Look::Form);
    }
    // The display modes. Face orientation: back faces red where nothing nearer hides them. Wireframe: the fill painted out
    // (the parts each pixel shows are kept for the description), and the depth with it, so every line below shows.
    if o.display == Some(RenderOptionsDisplay::FaceOrientation) {
        draw_back_faces(&mut f, scene, &cam, &planes);
    }
    let wireframe = o.display == Some(RenderOptionsDisplay::Wireframe);
    if wireframe {
        paint_background(&mut f, dark);
        f.depth.fill(f32::NEG_INFINITY);
    }
    // The reference pictures, over the ship's surfaces and behind whatever of it is nearer; cut as the ship is.
    let mut cover = (describe && !references.is_empty()).then(|| vec![0f32; f.id.len()]);
    let drawn: Vec<DrawnReference> = references.iter().zip(job.pictures()).map(|(r, tex)| DrawnReference { tex, origin: r.origin, u: r.u, v: r.v, width_ft: r.width_ft, opacity: r.opacity }).collect();
    let on_cut = draw_references(&mut f, &cam, &drawn, &clipped_planes, cut.as_ref(), cover.as_deref_mut()).on_cut;
    // The parts seen: each pixel's nearest surface, translucent or opaque, before the overlays and labels go over it.
    let surface = if describe { surface_parts(&f.id, blend_top.as_deref(), scene) } else { vec![] };
    let visible = if describe { pixel_owners(&surface, w, ss) } else { vec![] };
    let refs = cover.map(|cover| RefsSeen {
        on_cut: ref_names.iter().zip(&on_cut).filter(|(_, on)| **on).map(|(n, _)| n.clone()).collect(),
        names: ref_names,
        covered: covered_parts(&surface, &cover, &visible, ss),
    });

    // Overlays.
    if !job.others.is_empty() {
        draw_faint(&mut f, job.whole, &job.others, &cam, clip, ssf, blend_top.as_deref());
    }
    if wireframe {
        // Each part's outlines as the picture shows it: a door, gear or lift in the state drawn, as solid draws it.
        let shown: BTreeSet<i32> = scene.part.iter().copied().collect();
        let ((look, state), doors) = (job.drawn_state(), job.doors()?.unwrap_or_default());
        let mut edges = vec![];
        for p in held_parts(d).filter(|p| shown.contains(&i32::from(p.id.0))) {
            if let Some(m) = solid_faces(p, &state, look != Look::Edit, &doors)? {
                (0..m.faces()).for_each(|face| face_outline(&m, face, &mut edges));
            }
        }
        let pen = Pen { color: if dark { WIRE_ON_DARK } else { INK }, width: ssf, alpha: 1.0, hidden: 1.0 };
        edges.iter().for_each(|[a, b]| draw_segment(&mut f, &cam, clip, a, b, &pen));
    }
    for v in &ov.voids {
        for t in &v.tris {
            let [a, b, c] = t.map(|p| to_camera(&cam, &p));
            for t in clip_project(&cam, &a, &b, &c, &clipped_planes) {
                draw_blended(&mut f, &t, &v.kind.color(), 0.13, false, None);
            }
        }
        let pen = Pen { color: v.kind.color(), width: 1.2 * ssf, alpha: 0.9, hidden: 0.4 };
        v.edges.iter().for_each(|[a, b]| draw_segment(&mut f, &cam, clip, a, b, &pen));
    }
    if job.wants(Overlay::Sketches) {
        let pen = Pen { color: SKETCH, width: 2.0 * ssf, alpha: 1.0, hidden: 0.35 };
        for stroke in o.sketches.iter().flatten() {
            stroke.windows(2).for_each(|s| draw_segment(&mut f, &cam, clip, &s[0], &s[1], &pen));
        }
    }
    for p in &ov.paths {
        let color = if p.ladder { LADDER } else { WALK };
        draw_segment(&mut f, &cam, clip, &p.ends[0], &p.ends[1], &Pen { color, width: 2.5 * ssf, alpha: 1.0, hidden: 0.55 });
        // A path end the cut takes away gets no dot.
        for q in p.ends.iter().filter(|e| kept_by(clip, e)).filter_map(|e| project(&cam, e)) {
            draw_disc(&mut f, q[0], q[1], 2.6 * ssf, &color, &color);
        }
    }
    if !highlight.is_empty() {
        draw_highlight(&mut f, scene, &cam, &planes, &highlight, &is_hl);
    }
    for stroke in o.mark_lines.iter().flatten() {
        let pen = Pen { color: MARK, width: 1.5 * ssf, alpha: 1.0, hidden: 0.55 };
        stroke.windows(2).for_each(|s| draw_segment(&mut f, &cam, clip, &s[0], &s[1], &pen));
    }
    let marked = draw_marks(&mut f, scene, &cam, &planes, o.mark.as_deref().unwrap_or(&[]), ssf);
    let mut markers: Vec<Vec3> = vec![];
    let r = (if ov.problems.len() > 40 { 3.5 } else { 5.5 }) * ssf;
    for pt in &ov.problems {
        if let Some(q) = project(&cam, &pt.at) {
            draw_disc(&mut f, q[0], q[1], r, &PROBLEM, &[1.0; 3]);
            markers.push([q[0] / ssf, q[1] / ssf, pt.num as f64]);
        }
    }
    let mut in_picture = BTreeMap::new();
    let across = 0.0..f64::from(size);
    for m in markers.iter().filter(|m| across.contains(&m[0]) && across.contains(&m[1])) {
        *in_picture.entry(m[2] as usize).or_insert(0) += 1;
    }
    let mut rgb = downsample(&f, ss);
    if o.labels.unwrap_or(true) {
        draw_labels(&mut rgb, size, &label_input(job, size, view, &ov, markers, scene, &highlight, &cam, ssf, marked));
    }
    if o.ruler == Some(true) && sheet.is_none() {
        let target = if let RenderOptionsView::CustomView(v) = view { Some(v.target) } else { None };
        notes.extend(draw_ruler(&mut rgb, &RulerInput { size, cam: &cam, ss: ssf, target }));
    }
    let seen = describe.then(|| seen_of(visible, in_picture, refs));
    Ok(Picture { rgb, notes, seen })
}

/// The clock and time a render draws its surface effects at (RenderOptions.effect_time).
fn clock_at(seconds: Option<f64>) -> Result<(EffectClock, f64), SohError> {
    let Some(seconds) = seconds else { return Ok((start_clock(), 0.0)) };
    let at = effect_clock_at(seconds, &mut |seed| rng(seed))?;
    Ok((at.clock, at.ms))
}

/// Highlighted parts: seen through whatever hides them, and outlined.
fn draw_highlight(f: &mut Frame, scene: &Scene, cam: &Camera, planes: &[ClipPlane], highlight: &JsSet<PartId>, is_hl: &[u8]) {
    let w = f.w as usize;
    let mut mask = vec![false; w * w];
    for i in (0..scene.n as usize).filter(|i| highlight.has(&PartId(scene.part[*i] as u16)) && f64::from(scene.opacity[*i]) > SEEN) {
        let [a, b, c] = corners(scene, cam, i);
        for t in clip_project(cam, &a, &b, &c, planes) {
            scan_tri(f.w, f.w, &t, |p, _, _, _| mask[p] = true);
        }
    }
    for p in (0..w * w).filter(|p| mask[*p]) {
        if usize::try_from(f.id[p]).is_ok_and(|i| is_hl[i] != 0) {
            continue;
        }
        for (to, from) in f.rgb[3 * p..3 * p + 3].iter_mut().zip(HIGHLIGHT) {
            let was = f64::from(*to);
            *to = (was + (from - was) * 0.35) as f32;
        }
    }
    for y in 0..w {
        for x in 0..w {
            let p = y * w + x;
            let (right, below) = (if x + 1 < w { p + 1 } else { p }, if y + 1 < w { p + w } else { p });
            if mask[p] != mask[right] || mask[p] != mask[below] {
                for q in [p, right, below] {
                    f.rgb[3 * q..3 * q + 3].copy_from_slice(&[0.85, 0.35, 0.0]);
                }
            }
        }
    }
}

const MARK: Vec3 = [1.0, 0.45, 0.0];
/// More parts than this are outlined as one, without numbers.
const MARKED_ALONE: usize = 12;

/// The outline of each of `parts` round all it covers, its holes too, and where its number goes in the picture: over its highest point, off its surface.
fn draw_marks(f: &mut Frame, scene: &Scene, cam: &Camera, planes: &[ClipPlane], parts: &[PartId], ss: f64) -> Vec<Vec3> {
    let (w, h) = (f.w as usize, f.h as usize);
    let mut numbers = vec![];
    let mut line = vec![false; w * h];
    for of in parts.chunks(if parts.len() > MARKED_ALONE { parts.len() } else { 1 }) {
        let mut mask = vec![false; w * h];
        for i in (0..scene.n as usize).filter(|i| of.contains(&PartId(scene.part[*i] as u16)) && f64::from(scene.opacity[*i]) > SEEN) {
            let [a, b, c] = corners(scene, cam, i);
            for t in clip_project(cam, &a, &b, &c, planes) {
                scan_tri_over(f.w, f.h, &t, 0.02, |p, _, _, _| mask[p] = true);
            }
        }
        let Some(first) = mask.iter().position(|m| *m) else { continue };
        if let [id] = of {
            numbers.push([(first % w) as f64 / ss, (first / w) as f64 / ss - 13.0 * if w as f64 / ss >= 600.0 { 2.0 } else { 1.0 }, f64::from(id.0)]);
        }
        // Three of the frame's pixels wide, outside what it covers.
        for p in (0..w * h).filter(|p| !mask[*p]) {
            let (x, y) = (p % w, p / w);
            line[p] |= (y.saturating_sub(3)..(y + 4).min(h)).any(|v| mask[v * w + x]) || (x.saturating_sub(3)..(x + 4).min(w)).any(|u| mask[y * w + u]);
        }
    }
    for (px, _) in f.rgb.as_chunks_mut::<3>().0.iter_mut().zip(line).filter(|(_, l)| *l) {
        *px = MARK.map(|c| c as f32);
    }
    numbers
}

/// Each sample's part, or -1 for none. A sample's surface is its nearest one: the translucent one where there is one,
/// unless it is clear (opacity 0), which shows the opaque one under it. pixel_owners, given these, says which parts own a
/// pixel of the picture: a lone sample (a pinhole, where two triangles' shared edge runs exactly through sample centers and
/// the rasterizer leaves a gap) doesn't count what shows through it, supersampled or drawn 1:1 over 1536 px alike; and a
/// part owns a pixel where it is seen at the most of its counted samples, so a part a pixel wide is listed wherever it
/// falls on the pixel grid. A part seen only as lone samples (a diagonal one sample wide, a speck) is not.
fn surface_parts(id: &[i32], blend_top: Option<&[i32]>, scene: &Scene) -> Vec<i32> {
    let of = |p: usize| {
        let b = blend_top.and_then(|b| usize::try_from(b[p]).ok()).filter(|b| f64::from(scene.opacity[*b]) > SEEN);
        b.or_else(|| usize::try_from(id[p]).ok()).map_or(-1, |t| scene.part[t])
    };
    (0..id.len()).map(of).collect()
}

/// The parts among `visible` that reference pictures cover, ascending, each with the share of its samples covered, counted
/// at the pictures' opacity (0 to 1). A part counts once the cover adds up to four pixels or more.
fn covered_parts(surface: &[i32], cover: &[f32], visible: &[i32], ss: u32) -> Vec<(i32, f64)> {
    let mut seen: BTreeMap<i32, (f64, f64)> = BTreeMap::new();
    for (s, c) in surface.iter().zip(cover).filter(|(s, _)| **s >= 0) {
        let (total, under) = seen.entry(*s).or_default();
        *total += 1.0;
        if *c > 0.0 {
            *under += f64::from(*c);
        }
    }
    let enough = 4.0 * f64::from(ss) * f64::from(ss);
    seen.into_iter().filter(|(s, (_, under))| *under >= enough && visible.contains(s)).map(|(s, (total, under))| (s, under / total)).collect()
}

/// format_number with a sign.
fn signed(x: f64) -> String {
    format!("{}{}", if x < 0.0 { "-" } else { "" }, format_number(x.abs()))
}

fn point_text(p: &Vec3) -> String {
    p.map(signed).join(", ")
}

/// The labels' input: caption, scale bar, the legend for what the overlays show, and where markers and ids sit.
#[allow(clippy::too_many_arguments)]
fn label_input(job: &Job<'_>, size: u32, view: &RenderOptionsView, ov: &Left<'_>, markers: Vec<Vec3>, scene: &Scene, highlight: &JsSet<PartId>, cam: &Camera, ss: f64, marked: Vec<Vec3>) -> LabelInput<'static> {
    let mut legend: Vec<(String, Vec3)> = vec![];
    let mut say = |text: &str, c: Vec3| legend.push((text.to_owned(), c.map(|x| js_round(x * 255.0))));
    for (k, name) in Shown::ALL.into_iter().zip(["ROOM VOID", "HULL VOID", "ENVIRONMENT VOID", "BARRIER"]) {
        if ov.voids.iter().any(|v| v.kind == k) {
            say(name, k.color());
        }
    }
    if job.wants(Overlay::Voids) && ov.voids.is_empty() {
        say("NO VOIDS", Shown::Room.color());
    }
    if ov.paths.iter().any(|p| !p.ladder) {
        say("WALK PATH", WALK);
    }
    if ov.paths.iter().any(|p| p.ladder) {
        say("LADDER", LADDER);
    }
    if job.wants(Overlay::Paths) && ov.paths.is_empty() {
        say("NO PATHS", WALK);
    }
    if job.wants(Overlay::Problems) {
        let problems: BTreeSet<u64> = markers.iter().map(|m| m[2] as u64).collect();
        say(&format!("PROBLEM POINTS: {} (OF {} PROBLEMS)", markers.len(), problems.len()), PROBLEM);
    }
    // Highlighted parts' ids, at the middle of each part's corners the clip planes leave; none for a part they cut away
    // whole.
    let mut ids = marked;
    for id in highlight.iter() {
        let (mut sum, mut count) = ([0.0; 3], 0.0);
        for i in (0..scene.n as usize).filter(|i| scene.part[*i] == i32::from(id.0) && f64::from(scene.opacity[*i]) > SEEN) {
            for p in scene.pos[9 * i..9 * i + 9].as_chunks::<3>().0.iter().filter(|p| kept_by(job.clip(), p)) {
                (0..3).for_each(|k| sum[k] += p[k]);
                count += 1.0;
            }
        }
        if count > 0.0 {
            ids.extend(project(cam, &sum.map(|x| x / count)).map(|q| [q[0] / ss, q[1] / ss, f64::from(id.0)]));
        }
    }
    let (caption, short) = match view {
        RenderOptionsView::ViewName(v) => (view_captions::ALL.iter().find(|(n, _)| *n == v.name()).map_or("", |(_, c)| c).to_owned(), v.name().to_uppercase()),
        RenderOptionsView::CustomView(v) => (format!("CAMERA AT ({}) FT", point_text(&v.eye)), "CAMERA".to_owned()),
    };
    LabelInput {
        size: f64::from(size),
        name: job.d.head.name.as_deref().map_or_else(|| "DESIGN".to_owned(), String::from_utf16_lossy),
        view: caption,
        view_short: short,
        scale_bar: cam.ortho.then(|| LabelInputScaleBar {
            px_per_ft: cam.scale / ss,
            text: Box::new(|ft| format!("{} FT = {} M", format_number(ft), format_number(ft / FEET_PER_METER))),
        }),
        legend,
        markers,
        ids,
    }
}

fn draw_labels(img: &mut [u8], size: u32, l: &LabelInput<'_>) {
    let made = layout_labels(l);
    for r in &made.rects {
        fill_rect(img, size, size, r.x, r.y, r.w, r.h, &r.color);
    }
    for t in &made.texts {
        draw_text(img, size, size, t.x, t.y, &t.text, t.scale, &t.ink, Some(&[255.0; 3]));
    }
}

// ------------------------------------------------------------------ public

/// The design drawn from one view, as PNG bytes (8-bit RGB). Refuses bad options.
pub fn render(d: &Arc<Design>, o: &RenderOptions) -> Result<Vec<u8>, SohError> {
    Ok(render_with_notes(d, o)?.png)
}

/// How many triangles of each part a render in state `state` (default: the Preview's) and with `doors` draws (before
/// culling), by part id; parts with none left out.
pub fn drawn_triangles(d: &Arc<Design>, state: Option<DesignState>, doors: Option<DoorsShown>) -> Result<JsMap<PartId, f64>, SohError> {
    let o = RenderOptions { state: Some(state.unwrap_or(*preview_state())), doors: doors.map(DoorsGiven::Read), ..RenderOptions::default() };
    let (scene, _) = Job::new(d, &o)?.scene(None)?;
    let mut out = JsMap::new();
    for (id, _) in scene.part.iter().zip(&scene.opacity).filter(|(_, op)| f64::from(**op) > SEEN) {
        *out.get_or_set(PartId(*id as u16), || 0.0) += 1.0;
    }
    Ok(out)
}

/// render, with notes on what the image can't show as the game does: one when the library textures bundled with the core
/// can't be read (bundled_library_texture), so library textures are drawn as their average colors; one naming the palette
/// slots whose image can't be decoded; what stands in for the empire's colors, name and flag and for live screens; and
/// which translucent faces hide others as in the game.
pub fn render_with_notes(d: &Arc<Design>, o: &RenderOptions) -> Result<RenderWithNotesResult, SohError> {
    let job = Job::new(d, o)?;
    let size = check_size(o.size.unwrap_or(DEFAULT_SIZE))?;
    let p = render_rgb(&job, o.view.as_ref(), size, None, false)?;
    Ok(RenderWithNotesResult { png: encode_png(size, size, &p.rgb)?, notes: p.notes })
}

/// render_with_notes, with a plain-text description of the picture for a reader that can't see it, computed from the render
/// itself. Its lines, in this order: the view; the parts that own a pixel of the picture (each pixel's nearest surface,
/// before the overlays and labels go over it), counted by part type in name order; with reference pictures, one line naming
/// them and the parts they cover (ref_lines); the overlays shown; the problem markers in the picture, by marker number with
/// the problem's id and problem_key; then the render's notes. The same design and options always give the same text. The
/// picture is render_with_notes' to the byte.
pub fn render_with_description(d: &Arc<Design>, o: &RenderOptions) -> Result<RenderWithDescriptionResult, SohError> {
    let job = Job::new(d, o)?;
    let size = check_size(o.size.unwrap_or(DEFAULT_SIZE))?;
    let p = render_rgb(&job, o.view.as_ref(), size, None, true)?;
    let mut lines = vec![view_line(&job, size)];
    if let Some(seen) = &p.seen {
        lines.extend(part_lines(&job.d, &seen.parts));
        lines.extend(o.color_parts.as_deref().filter(|l| !l.is_empty()).map(color_line));
        lines.extend(ref_lines(seen));
        lines.push(overlay_line(&job, seen));
        lines.extend(marker_lines(&job, &[(None, seen)]));
    }
    lines.extend(note_lines(&p.notes));
    Ok(RenderWithDescriptionResult { png: encode_png(size, size, &p.rgb)?, description: lines.join("\n") })
}

/// contact_sheet_with_notes, with a description as render_with_description's: a line for the sheet, then each tile's view
/// and visible parts in tile order, then the overlays, the problem markers (by tile) and the notes once. The sheet is
/// contact_sheet_with_notes' to the byte.
pub fn contact_sheet_with_description(d: &Arc<Design>, views: &[ViewName], o: &RenderOptions) -> Result<ContactSheetWithDescriptionResult, SohError> {
    let job = Job::new(d, o)?;
    let Sheet { png, notes, tiles, cols, tile } = sheet(&job, views, true)?;
    let count = |n: usize, one: &str| plural(n as f64, one, &format!("{one}s"));
    let mut lines = vec![format!("Contact sheet: {}, {tile} px tiles at one scale, {}, {}, {}", count(views.len(), "view"), count(cols, "column"), count(views.len().div_ceil(cols), "row"), drawing(&job))];
    for (n, (seen, view)) in tiles.iter().zip(views).enumerate() {
        lines.push(format!("View {}: {}{} (row {}, column {})", n + 1, view.name(), if job.cutaway() { ", cutaway" } else { "" }, n / cols + 1, n % cols + 1));
        lines.extend(part_lines(&job.d, &seen.parts));
        lines.extend(ref_lines(seen));
    }
    lines.extend(tiles.first().map(|seen| overlay_line(&job, seen)));
    let named: Vec<_> = views.iter().map(|v| Some(*v)).zip(&tiles).collect();
    lines.extend(marker_lines(&job, &named));
    lines.extend(note_lines(&notes));
    Ok(ContactSheetWithDescriptionResult { png, description: lines.join("\n") })
}

/// Several named views tiled in a grid (as near square as it goes, filled row by row), each tile `size` pixels (default
/// 512), all at one scale so their proportions compare directly. PNG bytes. Each view at most once (so at most
/// VIEW_NAMES.len() tiles); a repeated view is refused.
pub fn contact_sheet(d: &Arc<Design>, views: &[ViewName], o: &RenderOptions) -> Result<Vec<u8>, SohError> {
    Ok(contact_sheet_with_notes(d, views, o)?.png)
}

/// contact_sheet, with render_with_notes' notes, each once.
pub fn contact_sheet_with_notes(d: &Arc<Design>, views: &[ViewName], o: &RenderOptions) -> Result<ContactSheetWithNotesResult, SohError> {
    let job = Job::new(d, o)?;
    let made = sheet(&job, views, false)?;
    Ok(ContactSheetWithNotesResult { png: made.png, notes: made.notes })
}

struct Sheet<'a> {
    png: Vec<u8>,
    notes: Vec<String>,
    /// What each tile shows, when asked for.
    tiles: Vec<Seen<'a>>,
    cols: usize,
    tile: u32,
}

/// The contact sheet and its notes, and with `describe` what each tile shows.
fn sheet<'a>(job: &'a Job<'_>, views: &[ViewName], describe: bool) -> Result<Sheet<'a>, SohError> {
    let refuse = |why: String| Err(SohError::new(why));
    if views.is_empty() {
        return refuse("a contact sheet needs at least one view".to_owned());
    }
    // Each named view at most once, so a sheet has at most VIEW_NAMES.len() tiles, however small they are.
    if views.len() > VIEW_NAMES.len() {
        return refuse(format!("a contact sheet takes at most {} views, each once", VIEW_NAMES.len()));
    }
    if let Some((_, v)) = views.iter().enumerate().find(|(i, v)| views[..*i].contains(v)) {
        return refuse(format!("view '{}' is on the contact sheet more than once", v.name()));
    }
    let tile = check_size(job.o.size.unwrap_or(DEFAULT_TILE))?;
    let cols = (1..).find(|c| c * c >= views.len()).unwrap_or(1);
    let rows = views.len().div_ceil(cols);
    if cols as u32 * tile > 8192 || rows as u32 * tile > 8192 {
        return refuse("a contact sheet must be at most 8192 pixels a side".to_owned());
    }
    // One scale for every tile: the smallest of the views' own fits. The tiles share the scene too: a named view's has
    // nothing of the view in it.
    let shot = job.shot(None)?;
    let fits = views.iter().map(|v| fit_scale(view_extents(*v, &shot.points).as_ref(), f64::from(tile)));
    let scale = (!shot.points.is_empty()).then(|| fits.fold(f64::INFINITY, js_min));
    let (w, h, t) = (cols * tile as usize, rows * tile as usize, tile as usize);
    let mut img = vec![235u8; w * h * 3];
    let mut said: JsSet<String> = JsSet::new();
    let mut tiles = vec![];
    for (n, v) in views.iter().enumerate() {
        let p = render_rgb(job, Some(&RenderOptionsView::ViewName(*v)), tile, Some((&shot, scale)), describe)?;
        tiles.extend(p.seen);
        for x in p.notes {
            said.add(x);
        }
        let (x0, y0) = (n % cols * t, n / cols * t);
        for (y, row) in p.rgb.chunks_exact(3 * t).enumerate() {
            let at = 3 * ((y0 + y) * w + x0);
            img[at..at + 3 * t].copy_from_slice(row);
        }
    }
    // Thin rules between the tiles.
    let (wide, high, step) = (w as f64, h as f64, f64::from(tile));
    for c in 1..cols {
        fill_rect(&mut img, w as u32, h as u32, c as f64 * step - 1.0, 0.0, 1.0, high, &RULE);
    }
    for r in 1..rows {
        fill_rect(&mut img, w as u32, h as u32, 0.0, r as f64 * step - 1.0, wide, 1.0, &RULE);
    }
    Ok(Sheet { png: encode_png(w as u32, h as u32, &img)?, notes: said.iter().cloned().collect(), tiles, cols, tile })
}

// ------------------------------------------------------------------ description

/// How the picture is drawn: flat colors, or the game's drawing in its look; and its display mode, when not solid.
fn drawing(job: &Job<'_>) -> String {
    let how = if job.is_flat() { "flat colors".to_owned() } else { format!("{} look", job.look().name()) };
    let mode = match job.o.display {
        Some(RenderOptionsDisplay::Wireframe) => ", wireframe",
        Some(RenderOptionsDisplay::FaceOrientation) => ", face orientation (back faces red)",
        _ => "",
    };
    how + mode
}

fn view_line(job: &Job<'_>, size: u32) -> String {
    let place = match &job.o.view {
        None => ViewName::ThreeQuarter.name().to_owned(),
        Some(RenderOptionsView::ViewName(v)) => v.name().to_owned(),
        Some(RenderOptionsView::CustomView(v)) => {
            let ortho = v.ortho_height.map_or_else(String::new, |h| format!(", an orthographic camera, height {} ft", format_number(h)));
            format!("camera at ({}) ft looking at ({}) ft{ortho}", point_text(&v.eye), point_text(&v.target))
        }
    };
    let cuts = match job.clip().len() {
        0 => String::new(),
        n => format!(", cut by {}", plural(n as f64, "plane", "planes")),
    };
    format!("View: {place}{}{cuts}, {size} px, {}", if job.cutaway() { ", cutaway" } else { "" }, drawing(job))
}

/// "Visible parts: n", then a line for each part type with its count, by type name.
fn part_lines(d: &Design, parts: &[i32]) -> Vec<String> {
    if parts.is_empty() {
        return vec!["Visible parts: none".to_owned()];
    }
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for id in parts {
        *kinds.entry(d.parts.held(PartId(*id as u16)).map_or("?", |p| part_type_name(p.ty))).or_default() += 1;
    }
    let head = format!("Visible parts: {}", parts.len());
    std::iter::once(head).chain(kinds.iter().map(|(k, n)| format!("  {k}: {n}"))).collect()
}

/// One line on the reference pictures drawn, when there were any: their names, the parts they cover with the share of each
/// part's pixels (at the pictures' opacity), and those lying on a cutaway's cut.
fn ref_lines(seen: &Seen<'_>) -> Option<String> {
    let r = seen.refs.as_ref()?;
    let named = &r.covered[..r.covered.len().min(COVERED_NAMED)];
    let more = r.covered.len() - named.len();
    let say = |(i, (id, x)): (usize, &(i32, f64))| format!("{id} ({}%{})", to_js_string(js_max(1.0, js_round(x * 100.0))), if i == 0 { " of its pixels, weighed by opacity" } else { "" });
    let covers = if named.is_empty() {
        "They cover no part.".to_owned()
    } else {
        let list: Vec<String> = named.iter().enumerate().map(say).collect();
        let and = if more > 0 { format!(" and {more} more") } else { String::new() };
        format!("They cover {} {}{and}: a picture hides what it covers, fully at opacity 1.", if r.covered.len() == 1 { "part" } else { "parts" }, list.join(", "))
    };
    let cut: String = r.on_cut.iter().map(|n| format!(" {n} lies on the cut, so it is not cut.")).collect();
    Some(format!("Reference pictures: {} drawn, unlit. {covers}{cut}", r.names.join(", ")))
}

/// The overlays shown, in the order voids, paths, sketches, problems, each with what it holds.
fn overlay_line(job: &Job<'_>, seen: &Seen<'_>) -> String {
    let none = if job.clip().is_empty() { "none in this design" } else { "none left by the cut" };
    // How many of each there are, those there are none of left out.
    let list = |counts: &[(usize, [&str; 2])]| {
        let said: Vec<String> = counts.iter().filter(|(n, _)| *n > 0).map(|(n, [one, many])| plural(*n as f64, one, many)).collect();
        if said.is_empty() { none.to_owned() } else { said.join(", ") }
    };
    let mut out = vec![];
    if job.wants(Overlay::Voids) {
        out.push(format!("voids ({})", list(&Shown::ALL.map(|k| (seen.voids.iter().filter(|v| **v == k).count(), k.words())))));
    }
    if job.wants(Overlay::Paths) {
        let ladders = seen.ladders.iter().filter(|l| **l).count();
        out.push(format!("paths ({})", list(&[(seen.ladders.len() - ladders, ["walk path", "walk paths"]), (ladders, ["ladder", "ladders"])])));
    }
    if job.wants(Overlay::Sketches) {
        let n = job.o.sketches.as_ref().map_or(0, Vec::len);
        out.push(format!("sketches ({})", if n > 0 { plural(n as f64, "stroke", "strokes") } else { "none given".to_owned() }));
    }
    if job.wants(Overlay::Problems) {
        let problems: BTreeSet<_> = seen.points.iter().collect();
        out.push(format!("problems ({})", if problems.is_empty() { "no problem points".to_owned() } else { points_from(seen.points.len(), problems.len()) }));
    }
    format!("Overlays: {}", if out.is_empty() { "none".to_owned() } else { out.join(", ") })
}

fn points_from(points: usize, problems: usize) -> String {
    format!("{} from {}", plural(points as f64, "point", "points"), plural(problems as f64, "problem", "problems"))
}

/// The problem markers in the picture: a summary line, then a line for each problem by marker number, with its id, how many
/// of its points are in the picture (by tile on a contact sheet) and its problem_key. A lone picture's tile has no name.
fn marker_lines(job: &Job<'_>, tiles: &[(Option<ViewName>, &Seen<'_>)]) -> Vec<String> {
    if !job.wants(Overlay::Problems) {
        return vec!["Problem markers: none (the problems overlay is off)".to_owned()];
    }
    let shown: Vec<_> = tiles.iter().filter(|(_, s)| !s.markers.is_empty()).collect();
    if shown.is_empty() {
        return vec!["Problem markers: none".to_owned()];
    }
    let in_tile = |text: String, name: &Option<ViewName>| name.map_or_else(|| text.clone(), |n| format!("{text} in {}", n.name()));
    let head: Vec<String> = shown.iter().map(|(name, s)| in_tile(points_from(s.markers.values().sum(), s.markers.len()), name)).collect();
    let mut lines = vec![format!("Problem markers: {}", head.join(", "))];
    let nums: BTreeSet<usize> = shown.iter().flat_map(|(_, s)| s.markers.keys().copied()).collect();
    for num in nums {
        let p = &shown[0].1.problems[num - 1];
        let at: Vec<String> = shown.iter().filter_map(|(name, s)| Some(in_tile(plural(*s.markers.get(&num)? as f64, "point", "points"), name))).collect();
        lines.push(format!("  {num} {}: {}, key {}", p.id, at.join(", "), problem_key(p)));
    }
    lines
}

fn note_lines(notes: &[String]) -> Vec<String> {
    if notes.is_empty() {
        return vec!["Notes: none".to_owned()];
    }
    std::iter::once("Notes:".to_owned()).chain(notes.iter().map(|n| format!("  {n}"))).collect()
}
