// SPDX-License-Identifier: MIT
//! A design against reference drawings (fit/reference.ts). The silhouette score is silhouette_score's iou: the design's filled
//! orthographic outline (its Hull parts, or Hull and Mesh) and the drawing's outline scaled to the stated size, both at one
//! resolution, laid together on their bounding-box centers; the pixels both cover over the pixels either covers. 1 is a
//! perfect match.


use crate::fit::mismatch::Mismatch;
use crate::fit::outline::{design_mask, mask_from_image, mismatch_grid, overlay_png, piece_sizes, scale_mask, silhouette_score, DesignMaskO, DesignMaskOParts, Mask, MaskFromImageO, MaskView, Outline, ScaleMaskAxis, SilhouetteScoreResult, MASK_FT_PER_PX};
use crate::format::design::Design;
use crate::format::errors::SohError;
use crate::format::part_types::{HULL, MESH};
use crate::format::parts::{PartBody, PartId};
use crate::js::jsnum::{js_max, js_min, js_round, parse_js_number, to_fixed, to_js_string, to_precision};
use crate::model::index::is_omitted;
use crate::planned::Makers;
use crate::vec3::{Vec2, Vec3};
use std::sync::Arc;

/// Adds the edits this file brings: none.
pub fn register(_: &mut Makers) {}

pub const FIT_VIEWS: &[&str] = &["front", "back", "left", "right", "top"];

/// The sizes a fit takes, in feet.
pub const FIT_MIN_FT: f64 = MASK_FT_PER_PX;

pub const FIT_MAX_FT: f64 = 10_000.0;

named! {
    /// The sides a reference is drawn from: front (from ahead), back, left (from port, nose left), right (nose right), top (nose up).
    pub enum FitView {
        Front = "front",
        Back = "back",
        Left = "left",
        Right = "right",
        Top = "top",
    }
}

named! {
    /// Which parts make the design's outline.
    pub enum FitParts {
        Hull = "hull",
        HullMesh = "hull+mesh",
    }
}

/// The ship's size as chosen: its length (side and top drawings are scaled to it) and its width (front and back).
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
    fitted(d, view, image, size, ft_per_px, parts).map_err(|e| {
        if e.kind != "SohError" {
            return e;
        }
        SohError::new(format!("the {} view can't be scored: {}", view.name(), e.message))
    })
}

fn fitted(d: &Arc<Design>, view: FitView, image: &Outline, size: &FitSize, ft_per_px: f64, parts: FitParts) -> Result<ViewFit, SohError> {
    let (extent, axis) = match view {
        FitView::Front | FitView::Back => {
            let beam = size.beam_ft.ok_or_else(|| SohError::new(format!("the {} view is scaled to the ship's width, so it needs the width", view.name())))?;
            (beam, ScaleMaskAxis::X)
        }
        FitView::Top => (size.length_ft, ScaleMaskAxis::Y),
        FitView::Left | FitView::Right => (size.length_ft, ScaleMaskAxis::X),
    };
    let drawing = scale_mask(image, extent, axis, ft_per_px)?;
    let parts = if parts == FitParts::Hull { DesignMaskOParts::Hull } else { DesignMaskOParts::HullMesh };
    let from = match view {
        FitView::Front | FitView::Back => MaskView::Front,
        FitView::Left => MaskView::Left,
        FitView::Right => MaskView::Right,
        FitView::Top => MaskView::Top,
    };
    let design = design_mask(d, from, &DesignMaskO { ft_per_px: Some(ft_per_px), parts: Some(parts), only: None })?;
    // A silhouette from astern is the one from ahead mirrored.
    let design = if view == FitView::Back { mirror_mask(&design) } else { design };
    let drawn = silhouette_score(&drawing, &design)?;
    let (mut ref_, mut score, mut flipped, mut other) = (drawing, drawn, false, None);
    if view == FitView::Left || view == FitView::Right {
        let turned = mirror_mask(&ref_);
        let s = silhouette_score(&turned, &design)?;
        if s.iou > score.iou {
            other = Some(ViewFitOther { flipped: false, iou: score.iou });
            (ref_, score, flipped) = (turned, s, true);
        } else {
            other = Some(ViewFitOther { flipped: true, iou: s.iou });
        }
    }
    let solid: u64 = image.bits.iter().map(|b| u64::from(*b)).sum();
    Ok(ViewFit { view, image: image.clone(), ref_, design, score, flipped, other, fill: solid as f64 / image.bits.len() as f64 })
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
/// silhouette score, the shares in one outline only, which way a side view faced, the sizes, where in the picture most of
/// each mismatch lies, the stated size the drawing wasn't scaled by against what it measures, and the warnings. Every
/// drawing is read before any is scored. Throws SohError naming the view for a drawing that can't be read or has no
/// shape, or a view that can't be scored.
pub fn fit_reference(d: &Arc<Design>, refs: &[FitReferenceRef], o: &FitReferenceO) -> Result<ReferenceFit, SohError> {
    if o.only.is_some() || o.by_place || o.background.is_some() {
        return Err(SohError::new("not built yet: a fit by place, of single parts, or with a background"));
    }
    let parts = o.parts.unwrap_or(FitParts::Hull);
    let stated = FitSize { length_ft: o.length_ft.unwrap_or(0.0), beam_ft: o.beam_ft };
    let mut images: Vec<(FitView, Outline, Option<FitSize>)> = vec![];
    for r in refs {
        let name = r.view.name();
        let m = mask_from_image(&r.png, &MaskFromImageO::default()).map_err(|e| if e.kind == "SohError" { SohError::new(format!("the {name} reference can't be read: {}", e.message)) } else { e })?;
        if m.width == 0 {
            return Err(SohError::new(format!("the {name} reference has no shape in it: no pixel stands out from the color at its corners")));
        }
        // A drawing with a scale of its own (a reference plane's feet a pixel) is scaled by it: its shape's extent along the
        // side it is scaled by (the width across, a top view's height) is that many pixels times its feet a pixel.
        let size = r.ft_per_px.map(|own| match r.view {
            FitView::Front | FitView::Back => FitSize { length_ft: stated.length_ft, beam_ft: Some(f64::from(m.width) * own) },
            FitView::Top => FitSize { length_ft: f64::from(m.height) * own, beam_ft: o.beam_ft },
            FitView::Left | FitView::Right => FitSize { length_ft: f64::from(m.width) * own, beam_ft: o.beam_ft },
        });
        images.push((r.view, m, size));
    }
    let mut sizes = vec![stated.length_ft, o.beam_ft.unwrap_or(0.0), o.height_ft.unwrap_or(0.0)];
    sizes.extend(images.iter().map(|(_, _, s)| s.as_ref().map_or(0.0, |s| js_max(s.length_ft, s.beam_ft.unwrap_or(0.0)))));
    let ft_per_px = fit_resolution(d, &sizes, parts);
    let views = images.iter().map(|(view, m, size)| one_view(&fit_view(d, *view, m, size.as_ref().unwrap_or(&stated), ft_per_px, parts)?, o, parts)).collect::<Result<Vec<_>, _>>()?;
    let mean_iou = views.iter().fold(0.0, |t, v| t + v.iou) / views.len() as f64;
    let ship = o.length_ft.map_or_else(String::new, |l| {
        let wide = o.beam_ft.map_or_else(String::new, |b| format!(" and {} ft wide", to_js_string(b)));
        format!(", the ship {} ft long{wide}", to_js_string(l))
    });
    let own_scales = images.iter().filter(|x| x.2.is_some()).count();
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
    Ok(ReferenceFit { ft_per_px, views, mean_iou, description: lines.join("\n") })
}

/// A fitted view as plain data, and in words.
fn one_view(f: &ViewFit, o: &FitReferenceO, parts: FitParts) -> Result<ReferenceViewFit, SohError> {
    let (view, ft_per_px, score) = (f.view, f.ref_.ft_per_px, &f.score);
    let (reference, design) = (&f.ref_.outline, &f.design.outline);
    let feet = |px: u32| f64::from(px) * ft_per_px;
    let given = if view == FitView::Top {
        o.beam_ft.map(|ft| (ReferenceViewFitSizeCheckWhat::Width, reference.width, ft))
    } else {
        o.height_ft.map(|ft| (ReferenceViewFitSizeCheckWhat::Height, reference.height, ft))
    };
    let size_check = given.map(|(what, px, given_ft)| ReferenceViewFitSizeCheck { what, scaled_ft: feet(px), given_ft, off_percent: (100.0 * (feet(px) - given_ft)) / given_ft });
    let reference_ft = [feet(reference.width), feet(reference.height)];
    let design_ft = (design.width > 0).then(|| [feet(design.width), feet(design.height)]);
    let design_pieces = if design.width > 0 { piece_sizes(design)?.len() } else { 0 };
    let warnings = fit_warnings(f)?;
    let grid = mismatch_grid(&f.ref_, &f.design, None)?;
    let facing = f.other.as_ref().map_or_else(String::new, |other| {
        format!("{} (the other facing scores {})", if f.flipped { ", mirrored, as it was drawn facing the other way" } else { ", as drawn" }, to_fixed(other.iou, 3))
    });
    let across = |ft: &Vec2| format!("{} x {} ft", to_fixed(ft[0], 1), to_fixed(ft[1], 1));
    let drawn = match &design_ft {
        Some(ft) => format!("; the design's outline is {} in {}.", across(ft), if design_pieces == 1 { "one piece".to_owned() } else { format!("{design_pieces} pieces") }),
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
        off: vec![],
        // Scored as silhouette_score(reference, design) aligns them: always that order.
        overlay: overlay_png(&f.ref_, &f.design)?,
        description: lines.join(" "),
    })
}
