// SPDX-License-Identifier: MIT
//! A design against reference drawings (fit/reference.ts). The silhouette score is silhouette_score's iou: the design's filled
//! orthographic outline (its Hull parts, or Hull and Mesh) and the drawing's outline scaled to the stated size, both at one
//! resolution, laid together on their bounding-box centers; the pixels both cover over the pixels either covers. 1 is a
//! perfect match.


use crate::fit::mismatch::{laid_words, mismatch_lines, mismatches, slid, LaidOutlines, Mismatch, INSIDE_NOT_COMPARED};
use crate::fit::outline::{center_offset, design_mask_placed, mismatch_grid_laid, outline_at, overlay_png_laid, piece_sizes, scale_mask, silhouette_score_laid, DesignMaskO, DesignMaskOParts, Drawing, Mask, MaskView, Offset, Outline, PlacedOutline, ScaleMaskAxis, SilhouetteScoreResult, MASK_FT_PER_PX, MASK_THRESHOLD};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{PartBody, PartId};
use crate::geometry::picture::{picture_outline, working_contrast, OutlineOptions, Outlined};
use crate::js::jsnum::{js_max, js_min, js_round, parse_js_number, to_fixed, to_js_string, to_precision};
use crate::model::index::is_omitted;
use crate::planned::Makers;
use crate::render::cameras::{view_basis, ViewName};
use crate::vec3::{Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const FIT_VIEWS: &[&str] = &["front", "back", "left", "right", "top", "bottom"];

/// The sizes a fit takes, in feet.
pub const FIT_MIN_FT: f64 = MASK_FT_PER_PX;

pub const FIT_MAX_FT: f64 = 10_000.0;

named! {
    /// The sides a reference is drawn from: front (from ahead), back, left (from port, nose left), right (nose right), top (nose up), bottom (from below, nose up,
    /// starboard on the left).
    pub enum FitView {
        Front = "front",
        Back = "back",
        Left = "left",
        Right = "right",
        Top = "top",
        Bottom = "bottom",
    }
}

named! {
    /// Which parts make the design's outline.
    pub enum FitParts {
        Hull = "hull",
        HullMesh = "hull+mesh",
    }
}

/// The ship's size as chosen: its length (side, top and bottom drawings are scaled to it) and its width (front and back).
#[derive(Clone)]
pub struct FitSize {
    pub length_ft: f64,
    pub beam_ft: Option<f64>,
}

/// One view fitted: the drawing's mask as read, as scaled (and mirrored when that scored better), the design's, the score.
#[derive(Clone)]
pub struct ViewFit {
    pub view: FitView,
    /// The drawing's outline as read from the image.
    pub image: Outline,
    /// The drawing scaled to the stated size, mirrored when `flipped`.
    pub ref_: Mask,
    /// The design's outline from the same side.
    pub design: Mask,
    pub score: SilhouetteScoreResult,
    /// True when the drawing scored better mirrored (a side view drawn facing the other way).
    pub flipped: bool,
    /// For a side view, the facing not used and its iou; null for the others.
    pub other: Option<ViewFitOther>,
    /// The share of the drawing's bounding box its outline fills.
    pub fill: f64,
}



#[derive(Clone)]
pub struct ViewFitOther {
    pub flipped: bool,
    pub iou: f64,
}

/// How a reference view fitted, as plain data, with the overlay and a description of it in words.
#[derive(Clone)]
pub struct ReferenceViewFit {
    pub view: FitView,
    /// The silhouette score: the pixels both outlines cover over the pixels either covers, 0 to 1.
    pub iou: f64,
    /// The share of the outlines' union only the reference covers (red in the overlay).
    pub reference_only: f64,
    /// The share only the design covers (blue).
    pub design_only: f64,
    /// True when the drawing was mirrored because it faces the other way (side views only).
    pub flipped: bool,
    /// A side view's score with the other facing; null for the others.
    pub other_facing_iou: Option<f64>,
    /// The scaled reference's size [across, up] in feet.
    pub reference_ft: Vec2,
    /// The design's outline's size in feet; null when it has nothing to draw from this side.
    pub design_ft: Option<Vec2>,
    /// The drawing's pieces kept, largest first, in pixels of the image.
    pub reference_pieces: Vec<f64>,
    /// How many pieces the design's outline is in.
    pub design_pieces: f64,
    /// The stated size the drawing wasn't scaled by, against what the scaled drawing measures; null when not stated.
    pub size_check: Option<ReferenceViewFitSizeCheck>,
    pub warnings: Vec<String>,
    /// Where the ship's edges are off, in feet and the ship's coordinates (mismatch.rs), the worst first.
    pub off: Vec<Mismatch>,
    /// How the reference was laid for `off` and the overlay, in words, when that is not simply center on center, as the score has it.
    pub laid: Option<String>,
    /// The overlay as PNG bytes: grey where both are, red the reference only, blue the design only, white neither.
    pub overlay: Vec<u8>,
    /// The overlay and the score in words, for a reader who can't see the picture.
    pub description: String,
}

#[derive(Clone)]
pub struct ReferenceViewFitSizeCheck {
    pub what: ReferenceViewFitSizeCheckWhat,
    pub scaled_ft: f64,
    pub given_ft: f64,
    pub off_percent: f64,
}

named! {
    /// How a reference view fitted, as plain data, with the overlay and a description of it in words.
    pub enum ReferenceViewFitSizeCheckWhat {
        Width = "width",
        Height = "height",
    }
}

#[derive(Clone)]
pub struct ReferenceFit {
    /// The feet a pixel the outlines were compared at.
    pub ft_per_px: f64,
    pub views: Vec<ReferenceViewFit>,
    /// The mean silhouette score over the views.
    pub mean_iou: f64,
    /// The whole fit in words: one line a view and the mean.
    pub description: String,
}

#[derive(Clone)]
pub struct FitReferenceRef {
    pub view: FitView,
    pub png: Vec<u8>,
    pub ft_per_px: Option<f64>,
    /// Where the picture lies in the ship, for `FitReferenceO::by_place`: its center (its right, up and size follow from the view and `ft_per_px`).
    pub origin: Option<Vec3>,
}

#[derive(Clone, Default)]
pub struct FitReferenceO {
    pub length_ft: Option<f64>,
    pub beam_ft: Option<f64>,
    pub height_ft: Option<f64>,
    pub parts: Option<FitParts>,
    /// These parts alone make the ship's outline, in place of `parts`.
    pub only: Option<Vec<PartId>>,
    /// The ship laid on each picture by its coordinates and not center on center, so that a part can be compared before the rest is there. Each reference then needs `ft_per_px`
    /// and `origin`.
    pub by_place: bool,
    /// A pixel on the background of the one reference, for a picture whose corners don't show it.
    pub background: Option<Vec2>,
    /// How far a pixel's color is from the background's to be of the ship (mask_from_image's threshold); MASK_THRESHOLD when None.
    pub contrast: Option<f64>,
}

/// A reference mask filling less than this share of its bounding box is warned about as a likely outline drawing: a line
/// drawing whose line has a gap fills only to the line (maskFromImage fills holes the background can't reach), so it
/// scores near 0. A ring of line around a ship's shape fills well under a tenth of its box even with thick lines, and
/// solid hull outlines fill well over a third; a choice, set low so that a solid but spindly shape (thin nacelles on long
/// pylons, say) isn't warned about.
pub const OUTLINE_FILL: f64 = 0.25;
/// A kept piece of a drawing under this share of the largest (15 %) is warned about: a choice, above the 5 % that keeps
/// it.
pub const SMALL_PIECE_SHARE: f64 = 0.15;
/// An edge off by less than this many feet, or than two pixels of the drawing, isn't worth a line: a drawing's soft edge. A choice.
pub const LEAST_OFF_FT: f64 = 1.0;
/// The most pixels along the longest side of anything scored: the masks are at MASK_FT_PER_PX (a tenth of a foot) unless
/// the ship, as stated or as built, is longer than 4,000 of those (400 ft); then coarser, so a mask stays within reach.
pub const FIT_MAX_SIDE_PX: f64 = 4000.0;

/// `m` mirrored left to right.
pub fn mirror_mask(m: &Mask) -> Mask {
    let mut out = m.clone();
    if m.outline.width > 0 {
        out.outline.bits.chunks_exact_mut(m.outline.width as usize).for_each(<[u8]>::reverse);
    }
    out
}

/// The feet a pixel the masks are made at: a tenth of a foot, coarser for a ship (as stated in `sizes`, or as built from
/// its outline parts) past FIT_MAX_SIDE_PX of them.
pub fn fit_resolution(d: &Arc<Design>, sizes: &[f64], parts: FitParts) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in d.parts.iter().filter(|p| (p.ty == HULL || (parts == FitParts::HullMesh && p.ty == MESH)) && !is_omitted(p)) {
        let PartBody::List { mesh, .. } = &p.body else { continue };
        for v in mesh.shape.pos.view().iter() {
            for a in (0..3).filter(|a| v[*a].is_finite()) {
                lo[a] = js_min(lo[a], v[a]);
                hi[a] = js_max(hi[a], v[a]);
            }
        }
    }
    let built = (0..3).map(|a| hi[a] - lo[a]).filter(|x| x.is_finite()).fold(0.0, js_max);
    js_max(MASK_FT_PER_PX, sizes.iter().copied().fold(built, js_max) / FIT_MAX_SIDE_PX)
}

/// Fits one view: `image` (maskFromImage of the drawing) scaled to the stated size (front and back to the width, the
/// others to the length), against designMask of the design from that side (back is front mirrored), at `ftPerPx`. A left
/// or right view is tried as drawn and mirrored, and the better kept (a tie goes to the drawing as it is). Throws
/// SohError, naming the view, when it can't be scored.
pub fn fit_view(d: &Arc<Design>, view: FitView, image: &Outline, size: &FitSize, ft_per_px: f64, parts: FitParts) -> Result<ViewFit, SohError> {
    let how = How { parts, only: None, place: None };
    Ok(fitted(d, view, image, size, ft_per_px, &how).map_err(|e| unscored(view, e))?.fit)
}

fn unscored(view: FitView, e: SohError) -> SohError {
    if e.kind != "SohError" {
        return e;
    }
    SohError::new(format!("the {} view can't be scored: {}", view.name(), e.message))
}

/// What a fit draws of the ship, and where the picture lies when it is laid by its place.
struct How<'a> {
    parts: FitParts,
    only: Option<&'a [PartId]>,
    place: Option<Place>,
}

/// A reference picture's place: its center in the ship, the drawing's own feet a pixel, and where the outline was cropped from.
#[derive(Clone, Copy)]
struct Place {
    origin: Vec3,
    own: f64,
    at: Vec2,
    picture: Vec2,
}

/// A view fitted, with where its two outlines lie.
struct Laid {
    fit: ViewFit,
    /// The top left corners, in feet right and up on the view.
    reference_at: Vec2,
    design_at: Vec2,
    /// How the score laid them: None, center on center.
    offset: Option<Offset>,
    /// The part of the reference the score counts, when not all of it.
    judged: Option<Mask>,
}

pub(super) fn view_name(view: FitView) -> ViewName {
    match view {
        FitView::Front => ViewName::Front,
        FitView::Back => ViewName::Back,
        FitView::Left => ViewName::Left,
        FitView::Right => ViewName::Right,
        FitView::Top => ViewName::Top,
        FitView::Bottom => ViewName::Bottom,
    }
}

/// The ship's outline from a side, with its top left corner in that view.
fn ship_mask(d: &Arc<Design>, view: FitView, ft_per_px: f64, parts: FitParts, only: Option<&[PartId]>) -> Result<(Mask, Vec2), SohError> {
    let parts = if parts == FitParts::Hull { DesignMaskOParts::Hull } else { DesignMaskOParts::HullMesh };
    let from = match view {
        FitView::Front | FitView::Back => MaskView::Front,
        FitView::Left => MaskView::Left,
        FitView::Right => MaskView::Right,
        FitView::Top | FitView::Bottom => MaskView::Top,
    };
    let (design, at) = design_mask_placed(d, from, &DesignMaskO { ft_per_px: Some(ft_per_px), parts: Some(parts), only: only.map(<[PartId]>::to_vec) })?;
    // A silhouette from astern is the one from ahead mirrored, and one from below the one from above.
    if !matches!(view, FitView::Back | FitView::Bottom) {
        return Ok((design, at));
    }
    let right = if design.outline.width > 0 { -(at[0] + f64::from(design.outline.width) * ft_per_px) } else { at[0] };
    Ok((mirror_mask(&design), [right, at[1]]))
}

/// Where a scaled drawing's top left corner lies when its picture is where the reference plane puts it.
fn placed_at(p: &Place, view: FitView, crop_width: u32, mirrored: bool) -> Vec2 {
    let basis = view_basis(view_name(view));
    let on = |a: &Vec3| p.origin[0] * a[0] + p.origin[1] * a[1] + p.origin[2] * a[2];
    let left = if mirrored { p.picture[0] - p.at[0] - f64::from(crop_width) } else { p.at[0] };
    [on(&basis.right) + (left - p.picture[0] / 2.0) * p.own, on(&basis.up) + (p.picture[1] / 2.0 - p.at[1]) * p.own]
}

/// The offset between two outlines whose places are known. Bounded, so that a picture placed far off is refused for its size.
fn place_offset(reference_at: &Vec2, design_at: &Vec2, ft_per_px: f64) -> Offset {
    let px = |ft: f64| js_round(ft / ft_per_px).clamp(-1e9, 1e9) as i64;
    (px(design_at[0] - reference_at[0]), px(reference_at[1] - design_at[1]))
}

/// `reference` with only what lies in the ship's outline's box, so that what the parts don't cover isn't counted.
fn within_box(reference: &Mask, design: &Mask, (dx, dy): Offset) -> Mask {
    let mut out = reference.clone();
    let inside = |at: usize, from: i64, size: u32| (from..from + i64::from(size)).contains(&(at as i64));
    let w = out.outline.width as usize;
    for (p, bit) in out.outline.bits.iter_mut().enumerate() {
        if !(inside(p % w, dx, design.outline.width) && inside(p / w, dy, design.outline.height)) {
            *bit = 0;
        }
    }
    out
}

fn fitted(d: &Arc<Design>, view: FitView, image: &Outline, size: &FitSize, ft_per_px: f64, how: &How<'_>) -> Result<Laid, SohError> {
    let (extent, axis) = match view {
        FitView::Front | FitView::Back => {
            let beam = size.beam_ft.ok_or_else(|| SohError::new(format!("the {} view is scaled to the ship's width, so it needs the width", view.name())))?;
            (beam, ScaleMaskAxis::X)
        }
        FitView::Top | FitView::Bottom => (size.length_ft, ScaleMaskAxis::Y),
        FitView::Left | FitView::Right => (size.length_ft, ScaleMaskAxis::X),
    };
    let drawing = scale_mask(image, extent, axis, ft_per_px)?;
    let (design, design_at) = ship_mask(d, view, ft_per_px, how.parts, how.only)?;
    // One drawing, as drawn or mirrored, scored where it lies.
    let tried = |reference: Mask, mirrored: bool| -> Result<(Mask, Option<Offset>, Option<Mask>, SilhouetteScoreResult), SohError> {
        let offset = how.place.as_ref().map(|p| place_offset(&placed_at(p, view, image.width, mirrored), &design_at, ft_per_px));
        let judged = offset.filter(|_| how.only.is_some() && design.outline.width > 0).map(|o| within_box(&reference, &design, o));
        let score = silhouette_score_laid(judged.as_ref().unwrap_or(&reference), &design, offset)?;
        Ok((reference, offset, judged, score))
    };
    let turned = (view == FitView::Left || view == FitView::Right).then(|| mirror_mask(&drawing));
    let mut best = tried(drawing, false)?;
    let (mut flipped, mut other) = (false, None);
    if let Some(turned) = turned {
        let s = tried(turned, true)?;
        if s.3.iou > best.3.iou {
            other = Some(ViewFitOther { flipped: false, iou: best.3.iou });
            (best, flipped) = (s, true);
        } else {
            other = Some(ViewFitOther { flipped: true, iou: s.3.iou });
        }
    }
    let (ref_, offset, judged, score) = best;
    let reference_at = match &how.place {
        Some(p) => placed_at(p, view, image.width, flipped),
        None => {
            let (dx, dy) = center_offset(&ref_, &design)?;
            [design_at[0] - dx as f64 * ft_per_px, design_at[1] + dy as f64 * ft_per_px]
        }
    };
    let solid: u64 = image.bits.iter().map(|b| u64::from(*b)).sum();
    let fit = ViewFit { view, image: image.clone(), ref_, design, score, flipped, other, fill: solid as f64 / image.bits.len() as f64 };
    Ok(Laid { fit, reference_at, design_at, offset, judged })
}

/// The warnings for a fitted view: each kept piece of the drawing under SMALL_PIECE_SHARE of the largest (a label or a
/// stray mark the keep rule let through counts in the score), and a drawing under OUTLINE_FILL of its box (an outline
/// rather than a solid shape, whose score means little if its line has a gap).
pub fn fit_warnings(f: &ViewFit) -> Result<Vec<String>, SohError> {
    let view = f.view.name();
    let sizes = piece_sizes(&f.image)?;
    let mut out = vec![];
    for (k, size) in sizes.iter().enumerate().skip(1) {
        let share = size / sizes[0];
        if share < SMALL_PIECE_SHARE {
            out.push(format!("the {view} reference: piece {} is {} % the size of the largest piece; check it isn't a label or stray mark.", k + 1, to_js_string((100.0 * share).floor())));
        }
    }
    if f.fill < OUTLINE_FILL {
        out.push(format!(
            "the {view} reference fills only {} % of its bounding box, under {} %, so it may be an outline drawing rather than a solid shape. If its line has a gap, only the line is read, and the score means little. Fill the shape in, on a plain background, and run it again.",
            to_js_string((100.0 * f.fill).floor()),
            to_js_string(100.0 * OUTLINE_FILL)
        ));
    }
    Ok(out)
}

// ------------------------------------------------------------------ a whole fit, as plain data with words

/// What the picture's directions are in each view, for the description.
fn view_frame(view: FitView) -> &'static str {
    match view {
        FitView::Top => "seen from above, nose up the picture",
        FitView::Bottom => "seen from below, nose up the picture",
        FitView::Left => "seen from port, nose to the left",
        FitView::Right => "seen from starboard, nose to the right",
        FitView::Front => "seen from ahead",
        FitView::Back => "seen from astern",
    }
}

/// A 3 × 3 cell's name: "top left", "middle", "bottom right".
fn cell_name(r: usize, c: usize) -> String {
    let (row, col) = (["top", "middle", "bottom"][r], ["left", "middle", "right"][c]);
    if r == 1 && c == 1 { "middle".to_owned() } else { format!("{row} {col}") }
}

fn pct(x: f64) -> String {
    format!("{} %", to_fixed(100.0 * x, 1))
}

/// The cell holding most of `g`'s pixels, with its share of them; null when `g` is empty.
fn busiest(g: &[Vec<f64>]) -> Option<(String, f64)> {
    let (mut total, mut best, mut at) = (0.0, -1.0, (0, 0));
    for (r, row) in g.iter().enumerate() {
        for (c, v) in row.iter().enumerate() {
            total += v;
            if *v > best {
                (best, at) = (*v, (r, c));
            }
        }
    }
    (total > 0.0).then(|| (cell_name(at.0, at.1), best / total))
}

/// A mismatch worth placing in words: 1 % of the outlines' union or more. A choice.
const PLACED_SHARE: f64 = 0.01;

/// Fits the design to reference drawings (PNG bytes, one a view) at the stated size and describes each fit in words: the
/// silhouette score, the shares in one outline only, which way a side view faced, the sizes, how far the reference was
/// moved for the overlay and the edges, where in the picture most of each mismatch lies, the stated size the drawing
/// wasn't scaled by against what it measures, and the warnings. Every drawing is read before any is scored. Throws
/// SohError naming the view for a drawing that can't be read or has no shape, or a view that can't be scored.
pub fn fit_reference(d: &Arc<Design>, refs: &[FitReferenceRef], o: &FitReferenceO) -> Result<ReferenceFit, SohError> {
    if let Some(id) = o.only.iter().flatten().find(|id| !d.parts.iter().any(|p| p.id == **id)) {
        return Err(SohError::new(format!("there is no part {} in this design", id.0)));
    }
    let parts = o.parts.unwrap_or(FitParts::Hull);
    let stated = FitSize { length_ft: o.length_ft.unwrap_or(0.0), beam_ft: o.beam_ft };
    let contrast = o.contrast.unwrap_or(MASK_THRESHOLD);
    let mut images: Vec<DrawingRead<'_>> = vec![];
    for r in refs {
        let name = r.view.name();
        let drawing = Drawing::read(&r.png, o.background).map_err(|e| if e.kind == "SohError" { SohError::new(format!("the {name} reference can't be read: {}", e.message)) } else { e })?;
        let shape = outline_at(&drawing, contrast, false);
        let PlacedOutline { outline: m, at, picture } = &shape;
        if m.width == 0 {
            let ground = if o.background.is_some() { "at the background pixel" } else { "at its corners" };
            let way = working_contrast(&r.png, o.background, o.contrast).map_or_else(String::new, |c| format!("; try contrast {c}"));
            return Err(SohError::new(format!("the {name} reference has no shape in it: no pixel stands out from the color {ground}{way}")));
        }
        let place = match (o.by_place, r.origin, r.ft_per_px) {
            (false, ..) => None,
            (true, Some(origin), Some(own)) => Some(Place { origin, own, at: *at, picture: *picture }),
            (true, ..) => return Err(SohError::new(format!("the {name} reference has no place in the ship: by place needs its origin and feet a pixel"))),
        };
        // A drawing with a scale of its own (a reference plane's feet a pixel) is scaled by it: its shape's extent along the
        // side it is scaled by (the width across, a top view's height) is that many pixels times its feet a pixel.
        let size = r.ft_per_px.map(|own| match r.view {
            FitView::Front | FitView::Back => FitSize { length_ft: stated.length_ft, beam_ft: Some(f64::from(m.width) * own) },
            FitView::Top | FitView::Bottom => FitSize { length_ft: f64::from(m.height) * own, beam_ft: o.beam_ft },
            FitView::Left | FitView::Right => FitSize { length_ft: f64::from(m.width) * own, beam_ft: o.beam_ft },
        });
        let pale = paler(contrast).map(|c| (c, outline_at(&drawing, c, false)));
        images.push(DrawingRead { view: r.view, png: &r.png, shape, size, place, pale });
    }
    let mut sizes = vec![stated.length_ft, o.beam_ft.unwrap_or(0.0), o.height_ft.unwrap_or(0.0)];
    sizes.extend(images.iter().map(|i| i.size.as_ref().map_or(0.0, |s| js_max(s.length_ft, s.beam_ft.unwrap_or(0.0)))));
    let ft_per_px = fit_resolution(d, &sizes, parts);
    let views = images
        .iter()
        .map(|i| {
            let how = How { parts, only: o.only.as_deref(), place: i.place };
            let laid = fitted(d, i.view, &i.shape.outline, i.size.as_ref().unwrap_or(&stated), ft_per_px, &how).map_err(|e| unscored(i.view, e))?;
            one_view(&laid, i, o, parts)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mean_iou = views.iter().fold(0.0, |t, v| t + v.iou) / views.len() as f64;
    let ship = o.length_ft.map_or_else(String::new, |l| {
        let wide = o.beam_ft.map_or_else(String::new, |b| format!(" and {} ft wide", to_js_string(b)));
        format!(", the ship {} ft long{wide}", to_js_string(l))
    });
    let own_scales = images.iter().filter(|i| i.size.is_some()).count();
    let mut lines = vec![format!(
        "Fitted {} at {} ft a pixel{ship}{}",
        if views.len() == 1 { "one reference view".to_owned() } else { format!("{} reference views", views.len()) },
        to_js_string(parse_js_number(&to_precision(ft_per_px, 3))),
        if own_scales == images.len() {
            ", each drawing at its own scale."
        } else if own_scales > 0 {
            "; the drawings with a scale of their own are scaled by it."
        } else {
            "."
        }
    )];
    lines.extend(views.iter().map(|v| format!("{}: silhouette score {} (reference only {}, design only {}).", v.view.name(), to_fixed(v.iou, 3), pct(v.reference_only), pct(v.design_only))));
    lines.push(format!(
        "Mean silhouette score: {}. A drawing's soft edges keep the score a little under 1 even for an exact match (about 0.96 for a drawing 300 px along the length, 0.99 at 1,200 px), so read an even, thin red fringe as the drawing's edge.",
        to_fixed(mean_iou, 3)
    ));
    lines.extend(how_compared(o));
    if views.iter().any(|v| v.design_ft.is_some()) {
        lines.push(INSIDE_NOT_COMPARED.to_owned());
    }
    Ok(ReferenceFit { ft_per_px, views, mean_iou, description: lines.join("\n") })
}

/// What the new options changed about what was compared, in words.
fn how_compared(o: &FitReferenceO) -> Option<String> {
    let parts = o.only.as_ref().map(|ids| {
        let list = ids.iter().map(|id| id.0.to_string()).collect::<Vec<_>>().join(", ");
        format!("{} {list}", if ids.len() == 1 { "part" } else { "parts" })
    });
    match (o.by_place, parts) {
        (false, None) => None,
        (false, Some(p)) => Some(format!("The ship's outline is of {p} alone.")),
        (true, None) => Some("The ship is laid on each picture by its coordinates, not center on center.".to_owned()),
        (true, Some(p)) => Some(format!(
            "Only {p} {} compared, laid by coordinates: only the reference inside the box round that outline is counted, in the score and along the edges, as what lies past it is the rest of the ship.",
            if o.only.as_ref().is_some_and(|ids| ids.len() == 1) { "is" } else { "are" }
        )),
    }
}

/// One reference as read: its shape, the size it has of its own, and the same drawing read at a lower contrast.
struct DrawingRead<'a> {
    view: FitView,
    png: &'a [u8],
    shape: PlacedOutline,
    size: Option<FitSize>,
    place: Option<Place>,
    pale: Option<(f64, PlacedOutline)>,
}

/// The contrast a drawing is read at a second time, to tell what is too pale to be read at `contrast`: a quarter of it, a whole number. None where that is no lower.
fn paler(contrast: f64) -> Option<f64> {
    let c = js_max(1.0, js_round(contrast / 4.0));
    (c < contrast).then_some(c)
}

/// How far past the shape read a paler one has to reach to be told, in pixels of the drawing: over a soft edge.
const PAST_PX: f64 = 2.0;

/// A drawing with its pale places: the shape as the lower contrast reads it, where it lies beside the shape read, and how far it goes on past that.
struct Whole {
    /// Its mask and top left corner; None for one too large for a mask.
    laid: Option<(Mask, Vec2)>,
    past: Vec<String>,
}

/// The whole of a drawing, when the shape read is at `reference_at`. None without a lower contrast to read it at.
fn whole_drawing(laid: &Laid, read: &DrawingRead<'_>, reference_at: &Vec2) -> Option<Whole> {
    let (_, pale) = read.pale.as_ref()?;
    let (f, shape) = (&laid.fit, &read.shape);
    let size = |m: &Outline| [f64::from(m.width), f64::from(m.height)];
    let ([w, h], [pale_w, pale_h]) = (size(&shape.outline), size(&pale.outline));
    if w == 0.0 || pale_w == 0.0 {
        return None;
    }
    // Pixels past the shape read, on the picture.
    let (left, top) = (shape.at[0] - pale.at[0], shape.at[1] - pale.at[1]);
    let (right, bottom) = (pale_w - w - left, pale_h - h - top);
    let px_ft = f64::from(f.ref_.outline.width) * f.ref_.ft_per_px / w;
    // With what is pale the drawing would have been scaled otherwise, but for one with a scale of its own.
    let true_ft = match (read.size.is_some(), read.view) {
        (true, _) => px_ft,
        (false, FitView::Top | FitView::Bottom) => px_ft * h / pale_h,
        (false, _) => px_ft * w / pale_w,
    };
    let past: Vec<String> = [(left, "at the left"), (right, "at the right"), (top, "at the top"), (bottom, "at the bottom")]
        .into_iter()
        .filter(|(px, _)| *px > PAST_PX && px * true_ft >= LEAST_OFF_FT)
        .map(|(px, side)| format!("{} ft {side}", to_fixed(px * true_ft, 1)))
        .collect();
    // Both at one scale.
    let laid = scale_mask(&pale.outline, pale_w * px_ft, ScaleMaskAxis::X, f.ref_.ft_per_px).ok().map(|m| {
        let (m, aside) = if f.flipped { (mirror_mask(&m), right) } else { (m, left) };
        (m, [reference_at[0] - aside * px_ft, reference_at[1] + top * px_ft])
    });
    Some(Whole { laid, past })
}

/// Whether the lower contrast tells a clear shape: one that doesn't is the grain of a scan.
fn reads_clear(read: &DrawingRead<'_>, background: Option<Vec2>, contrast: f64) -> bool {
    matches!(picture_outline(read.png, &OutlineOptions { background, contrast: Some(contrast), ..OutlineOptions::default() }), Ok(Outlined::Clear(_)))
}

/// How far the reference is slid for the edges and the overlay. A drawing with a scale of its own that goes on in a pale color is laid by all of it: the shape
/// read alone is short at that end, and would be laid by it as if it were whole, the difference then told of the other end.
fn laid_slide(laid: &Laid, read: &DrawingRead<'_>, background: Option<Vec2>, outlines: &LaidOutlines<'_>) -> Vec2 {
    let whole = read.size.as_ref().and_then(|_| whole_drawing(laid, read, &outlines.reference_at));
    match (whole, read.pale.as_ref()) {
        (Some(Whole { laid: Some((mask, at)), past }), Some((contrast, _))) if !past.is_empty() && reads_clear(read, background, *contrast) => {
            slid(&LaidOutlines { reference: &mask, reference_at: at, ..*outlines })
        }
        _ => slid(outlines),
    }
}

/// What a drawing has too pale to be read as ship. Marks the stretches of `off` where it goes on in such a color, and gives the warning where its whole shape does, with
/// a contrast that reads it. Quiet where the lower contrast tells no clear shape: that is the grain of a scan. `reference_at` is where the reference lies for `off`.
fn pale_places(laid: &Laid, read: &DrawingRead<'_>, background: Option<Vec2>, reference_at: &Vec2, off: &mut [Mismatch], least_ft: f64) -> Option<String> {
    let (contrast, _) = read.pale.as_ref()?;
    let Whole { laid: whole, past } = whole_drawing(laid, read, reference_at)?;
    // Where the paler shape goes past the one read.
    let fades = whole.map_or_else(Vec::new, |(mask, at)| {
        let over = LaidOutlines { reference: &mask, design: &laid.fit.ref_, reference_at: at, design_at: *reference_at, view: read.view, by_place: true, part_only: false };
        mismatches(&over, &[0.0, 0.0], least_ft)
    });
    // It tells of a stretch where the ship lies outside the drawing when it goes at least half as far there, along half of it or more.
    let explains = |m: &Mismatch, p: &Mismatch| {
        !p.ship_outside() && (p.along, p.upper) == (m.along, m.upper) && p.by_ft.abs() >= m.by_ft.abs() / 2.0 && js_min(p.to, m.to) - js_max(p.from, m.from) >= (m.to - m.from) / 2.0
    };
    let marked: Vec<usize> = off.iter().enumerate().filter(|(_, m)| m.ship_outside() && fades.iter().any(|p| explains(m, p))).map(|(i, _)| i).collect();
    if past.is_empty() && marked.is_empty() {
        return None;
    }
    if !reads_clear(read, background, *contrast) {
        return None;
    }
    marked.iter().for_each(|i| off[*i].pale = true);
    (!past.is_empty()).then(|| {
        format!(
            "the {} reference has pale places past the shape that was read: {}. They were taken for background{}. Contrast {} reads them.",
            read.view.name(),
            past.join(", "),
            if read.size.is_some() { "" } else { ", and the drawing was scaled without them" },
            to_js_string(*contrast)
        )
    })
}

/// A fitted view as plain data, and in words.
fn one_view(laid: &Laid, read: &DrawingRead<'_>, o: &FitReferenceO, parts: FitParts) -> Result<ReferenceViewFit, SohError> {
    let f = &laid.fit;
    let judged = laid.judged.as_ref().unwrap_or(&f.ref_);
    let (view, ft_per_px, score) = (f.view, f.ref_.ft_per_px, &f.score);
    let (reference, design) = (&f.ref_.outline, &f.design.outline);
    let feet = |px: u32| f64::from(px) * ft_per_px;
    let given = if matches!(view, FitView::Top | FitView::Bottom) {
        o.beam_ft.map(|ft| (ReferenceViewFitSizeCheckWhat::Width, reference.width, ft))
    } else {
        o.height_ft.map(|ft| (ReferenceViewFitSizeCheckWhat::Height, reference.height, ft))
    };
    let size_check = given.map(|(what, px, given_ft)| ReferenceViewFitSizeCheck { what, scaled_ft: feet(px), given_ft, off_percent: (100.0 * (feet(px) - given_ft)) / given_ft });
    let reference_ft = [feet(reference.width), feet(reference.height)];
    let design_ft = (design.width > 0).then(|| [feet(design.width), feet(design.height)]);
    let design_pieces = if design.width > 0 { piece_sizes(design)?.len() } else { 0 };
    let mut warnings = fit_warnings(f)?;
    // A pixel of the drawing as scaled: what its soft edge can be off by.
    let drawn_px = f64::from(reference.width) * ft_per_px / f64::from(f.image.width.max(1));
    let outlines = LaidOutlines {
        // A part laid by its place is told off from what the score counts: past its box lies the rest of the ship.
        reference: judged,
        design: &f.design,
        reference_at: laid.reference_at,
        design_at: laid.design_at,
        view,
        by_place: o.by_place,
        part_only: o.by_place && o.only.is_some(),
    };
    let least = js_max(LEAST_OFF_FT, 2.0 * js_max(drawn_px, ft_per_px));
    let slide = laid_slide(laid, read, o.background, &outlines);
    let mut off = mismatches(&outlines, &slide, least);
    // A slide under half of what is worth a line can't make one line of two fringes: the overlay then stays as it is scored.
    let moved = slide.map(|by| if by.abs() >= least / 2.0 { by } else { 0.0 });
    let words = laid_words(&outlines, &moved, least);
    let at = |by: &Vec2| [laid.reference_at[0] + by[0], laid.reference_at[1] + by[1]];
    let offset = if moved == [0.0, 0.0] { laid.offset } else { Some(place_offset(&at(&moved), &laid.design_at, ft_per_px)) };
    let grid = mismatch_grid_laid(judged, &f.design, None, offset)?;
    warnings.extend(pale_places(laid, read, o.background, &at(&slide), &mut off, least));
    let facing = f.other.as_ref().map_or_else(String::new, |other| {
        format!("{} (the other facing scores {})", if f.flipped { ", mirrored, as it was drawn facing the other way" } else { ", as drawn" }, to_fixed(other.iou, 3))
    });
    let across = |ft: &Vec2| format!("{} x {} ft", to_fixed(ft[0], 1), to_fixed(ft[1], 1));
    let drawn = match &design_ft {
        Some(ft) => format!("; the design's outline is {} in {}.", across(ft), if design_pieces == 1 { "one piece".to_owned() } else { format!("{design_pieces} pieces") }),
        None if o.only.is_some() => "; the parts named have nothing to draw from this side, so it scores 0.".to_owned(),
        None => format!("; the design has no {} faces to draw from this side, so it scores 0.", if parts == FitParts::Hull { "Hull" } else { "Hull or Mesh" }),
    };
    let mut lines = vec![
        format!(
            "{} view ({}): silhouette score {}, where 1 is a perfect match. {} of the two outlines together is in the reference only (red in the overlay) and {} in the design only (blue); gray is where both are.",
            view.name(),
            view_frame(view),
            to_fixed(score.iou, 3),
            pct(score.a_only),
            pct(score.b_only)
        ),
        format!("The reference is scaled to {}{facing}{drawn}", across(&reference_ft)),
    ];
    lines.extend(words.clone());
    let share = |x: f64| to_js_string(js_round(100.0 * x));
    let mut placed = vec![];
    if let Some((name, s)) = busiest(&grid.a_only).filter(|_| score.a_only >= PLACED_SHARE) {
        placed.push(format!("the reference-only area is mostly at the {name} of the picture ({} % of it)", share(s)));
    }
    if let Some((name, s)) = busiest(&grid.b_only).filter(|_| score.b_only >= PLACED_SHARE) {
        placed.push(format!("the design-only area mostly at the {name} ({} % of it)", share(s)));
    }
    if !placed.is_empty() {
        lines.push(format!("In the overlay, {}.", placed.join("; ")));
    }
    if let Some(c) = &size_check {
        let sign = if c.off_percent >= 0.0 { "+" } else { "" };
        lines.push(format!("Its {} measures {} ft scaled, against the {} ft given ({sign}{} %).", c.what.name(), to_fixed(c.scaled_ft, 1), to_js_string(c.given_ft), to_fixed(c.off_percent, 1)));
    }
    lines.extend(mismatch_lines(&off, o.only.as_ref().map_or(0, Vec::len)));
    lines.extend(warnings.iter().map(|w| format!("Warning: {w}")));
    Ok(ReferenceViewFit {
        view,
        iou: score.iou,
        reference_only: score.a_only,
        design_only: score.b_only,
        flipped: f.flipped,
        other_facing_iou: f.other.as_ref().map(|o| o.iou),
        reference_ft,
        design_ft,
        reference_pieces: piece_sizes(&f.image)?,
        design_pieces: design_pieces as f64,
        size_check,
        warnings,
        off,
        laid: words,
        // Laid as the edges are, reference first.
        overlay: overlay_png_laid(judged, &f.design, offset)?,
        description: lines.join(" "),
    })
}
