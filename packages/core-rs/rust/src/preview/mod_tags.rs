// SPDX-License-Identifier: MIT
//! Independent multi-family tag parsing for API 1.1 (`display`, `anim`, `light`, `model`),
//! matching `api/manifest.md` and `cases/tags.json` of `drydock-mods`.
//!
//! Whitespace-separated `#osd` / `#osm` tokens are scanned independently per family.
//! A malformed `#osm1-anim`, `#osm1-light`, or `#osm1-model` token is ignored for its
//! own family and never blocks a valid display tag (or another family's tag) on the same part.

use crate::checks::report::live;
use crate::format::design::Design;
use crate::format::part_types::{ROOM, ROOM_VOID};
use crate::format::parts::{Part, PartId};
use crate::interior::display_tags::{tag_of, Asks, Kinds, Refused};
use crate::vec3::{box_of, Vec3};

/// Display pack IDs reserved for API 1.1+ effect and custom tag families.
pub const RESERVED_DISPLAY_PACKS: [&str; 5] = ["anim", "light", "model", "x", "sys"];

/// Returns true if `id` is a valid `"models"` pack ID (`^[a-z][a-z0-9]{1,39}$`: no hyphens).
pub fn valid_models_pack_id(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=40).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// Returns true if `id` is reserved and forbidden as a display pack ID.
pub fn is_reserved_display_pack(id: &str) -> bool {
    RESERVED_DISPLAY_PACKS.contains(&id)
}

fn valid_model_id(id: &str) -> bool {
    let b = id.as_bytes();
    (1..=32).contains(&b.len())
        && b[0].is_ascii_lowercase()
        && b[1..].iter().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'_')
}

named! {
    pub enum AnimMotion {
        Spin = "spin",
        Slide = "slide",
        Hinge = "hinge",
        Bob = "bob",
        Pulse = "pulse",
    }
}

named! {
    pub enum AnimAxis {
        X = "x",
        Y = "y",
        Z = "z",
    }
}

named! {
    pub enum AnimPivot {
        Center = "c",
        Lo = "lo",
        Hi = "hi",
    }
}

named! {
    pub enum EffectTrigger {
        Always = "always",
        Pwr = "pwr",
        Ftl = "ftl",
        Alert = "alert",
        Gear = "gear",
        Seat = "seat",
        Dmg = "dmg",
    }
}

named! {
    pub enum LightBehavior {
        On = "on",
        Pulse = "pulse",
        Flicker = "flicker",
        Alert = "alert",
        Pwr = "pwr",
        Ftl = "ftl",
        Dmg = "dmg",
    }
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct AnimTag {
    pub motion: AnimMotion,
    pub axis: AnimAxis,
    /// Integer tenths (for `spin`, 1.0 deg/s per tick; for others, `speed_10 / 10.0` cycles/s).
    pub speed_10: u32,
    /// Integer tenths (degrees for `hinge`, feet for `slide`/`bob`, percent for `pulse`).
    pub range_10: u32,
    pub trigger: EffectTrigger,
    pub pivot: AnimPivot,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LightTag {
    /// Lowercase 6-character hex RGB string (no leading `#`).
    pub rgb_hex: String,
    pub range_ft: u32,
    pub behavior: LightBehavior,
    pub cone_deg: Option<u32>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ModelTag {
    pub pack: String,
    pub id: String,
    pub trigger: EffectTrigger,
}

/// Independent parse results for all four API 1.1 tag families on one group name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParsedModTags {
    pub display: Asks,
    pub anim: Option<AnimTag>,
    pub light: Option<LightTag>,
    pub model: Option<ModelTag>,
}

/// Tagged part metadata matching `OsmTaggedPart` / `ModTaggedPartInfo`.
#[derive(Clone, PartialEq, Debug)]
pub struct ModTaggedPartInfo {
    pub part: PartId,
    pub part_type: u32,
    pub is_room: bool,
    pub min: Vec3,
    pub max: Vec3,
    pub group: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Display,
    Anim,
    Light,
    Model,
    Custom,
}

fn trim_token(tok: &str) -> &str {
    tok.trim_end_matches(|c| matches!(c, ',' | ';' | ')'))
}

fn classify(tok: &str) -> Option<Family> {
    let bytes = tok.as_bytes();
    if bytes.len() < 4 || bytes[0] != b'#' {
        return None;
    }
    let lower = tok.to_ascii_lowercase();
    if lower == "#osm1-anim" || lower.starts_with("#osm1-anim-") {
        Some(Family::Anim)
    } else if lower == "#osm1-light" || lower.starts_with("#osm1-light-") {
        Some(Family::Light)
    } else if lower == "#osm1-model" || lower.starts_with("#osm1-model-") {
        Some(Family::Model)
    } else if lower == "#osm1-x" || lower.starts_with("#osm1-x-") {
        Some(Family::Custom)
    } else if lower.starts_with("#osd") || lower.starts_with("#osm") {
        Some(Family::Display)
    } else {
        None
    }
}

fn parse_uint(s: &str, min_len: usize, max_len: usize, min: u32, max: u32) -> Option<u32> {
    if !(min_len..=max_len).contains(&s.len()) || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let v = s.parse::<u32>().ok()?;
    (min..=max).contains(&v).then_some(v)
}

pub fn parse_anim_token(tok: &str) -> Option<AnimTag> {
    let rest = tok.strip_prefix("#osm1-anim-")?;
    if rest.is_empty() {
        return None;
    }
    let mut parts = rest.split('-').peekable();
    let motion = AnimMotion::from_name(parts.next()?)?;
    let axis = match parts.peek().and_then(|s| AnimAxis::from_name(s)) {
        Some(a) => {
            parts.next();
            a
        }
        None => AnimAxis::Z,
    };
    let speed_10 = match parts.peek().and_then(|s| s.strip_prefix('s')).and_then(|n| parse_uint(n, 1, 4, 0, 9999)) {
        Some(v) => {
            parts.next();
            v
        }
        None => 10,
    };
    let range_10 = match parts.peek().and_then(|s| s.strip_prefix('r')).and_then(|n| parse_uint(n, 1, 4, 0, 9999)) {
        Some(v) => {
            parts.next();
            v
        }
        None => 10,
    };
    let trigger = match parts.peek().and_then(|s| s.strip_prefix('t')).and_then(EffectTrigger::from_name) {
        Some(t) => {
            parts.next();
            t
        }
        None => EffectTrigger::Always,
    };
    let pivot = match parts.peek().and_then(|s| s.strip_prefix('p')).and_then(AnimPivot::from_name) {
        Some(p) => {
            parts.next();
            p
        }
        None => AnimPivot::Center,
    };
    parts.next().is_none().then_some(AnimTag { motion, axis, speed_10, range_10, trigger, pivot })
}

pub fn parse_light_token(tok: &str) -> Option<LightTag> {
    let rest = tok.strip_prefix("#osm1-light-")?;
    if rest.is_empty() {
        return None;
    }
    let mut parts = rest.split('-').peekable();
    let hex = parts.next()?;
    if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let range_ft = match parts.peek().and_then(|s| s.strip_prefix('r')).and_then(|n| parse_uint(n, 1, 3, 1, 500)) {
        Some(v) => {
            parts.next();
            v
        }
        None => 20,
    };
    let behavior = match parts.peek().and_then(|s| s.strip_prefix('b')).and_then(LightBehavior::from_name) {
        Some(b) => {
            parts.next();
            b
        }
        None => LightBehavior::On,
    };
    let cone_deg = match parts.peek().and_then(|s| s.strip_prefix('c')).and_then(|n| parse_uint(n, 1, 2, 1, 89)) {
        Some(v) => {
            parts.next();
            Some(v)
        }
        None => None,
    };
    parts.next().is_none().then_some(LightTag { rgb_hex: hex.to_ascii_lowercase(), range_ft, behavior, cone_deg })
}

pub fn parse_model_token(tok: &str) -> Option<ModelTag> {
    let rest = tok.strip_prefix("#osm1-model-")?;
    let (pack, after_pack) = rest.split_once('-')?;
    if !valid_models_pack_id(pack) {
        return None;
    }
    let (id, trigger) = match after_pack.rsplit_once("-t") {
        Some((head, trig)) => match EffectTrigger::from_name(trig) {
            Some(t) => (head, t),
            None => (after_pack, EffectTrigger::Always),
        },
        None => (after_pack, EffectTrigger::Always),
    };
    valid_model_id(id).then_some(ModelTag { pack: pack.to_owned(), id: id.to_owned(), trigger })
}

/// Scans whitespace-separated tokens in `group` independently for each API 1.1 tag family.
pub fn parse_mod_tags(group: &str, kinds: &Kinds) -> ParsedModTags {
    let mut display = Asks::Nothing;
    let mut anim = None;
    let mut light = None;
    let mut model = None;

    for raw in group.split_whitespace() {
        let tok = trim_token(raw);
        match classify(tok) {
            Some(Family::Display) => {
                // First display-family token wins, matching API 1.0 rules.
                if display == Asks::Nothing {
                    let asks = tag_of(tok, kinds);
                    // Reject reserved pack names if ever reached through the display path.
                    display = match &asks {
                        Asks::For(tag) | Asks::Refused(_, Some(tag))
                            if tag.pack.as_deref().is_some_and(is_reserved_display_pack) =>
                        {
                            Asks::Refused(Refused::Pack, Some(tag.clone()))
                        }
                        _ => asks,
                    };
                }
            }
            Some(Family::Anim) => {
                if anim.is_none() {
                    anim = parse_anim_token(tok);
                }
            }
            Some(Family::Light) => {
                if light.is_none() {
                    light = parse_light_token(tok);
                }
            }
            Some(Family::Model) => {
                if model.is_none() {
                    model = parse_model_token(tok);
                }
            }
            Some(Family::Custom) | None => {}
        }
    }

    ParsedModTags { display, anim, light, model }
}

fn part_bounds(p: &Part) -> (Vec3, Vec3) {
    let corners: Vec<Vec3> = p.meshes().flat_map(|m| m.shape.pos.view().iter().copied().collect::<Vec<_>>()).collect();
    box_of(&corners).map_or(([0.0; 3], [0.0; 3]), |b| (b.min, b.max))
}

/// Returns all live parts whose group name contains a tag token matching `prefix`.
/// An empty `prefix` matches any `#osd` or `#osm` token. Sorted by part id.
pub fn tagged_parts(d: &Design, prefix: &str) -> Vec<ModTaggedPartInfo> {
    let mut out = vec![];
    for p in live(d) {
        let units = p.header.group.as_deref().unwrap_or(&[]);
        if units.is_empty() {
            continue;
        }
        let group = String::from_utf16_lossy(units);
        let matches = if prefix.is_empty() {
            group.split_whitespace().any(|t| {
                let low = trim_token(t).to_ascii_lowercase();
                low.starts_with("#osd") || low.starts_with("#osm")
            })
        } else {
            group.split_whitespace().any(|t| trim_token(t).starts_with(prefix))
        };
        if !matches {
            continue;
        }
        let (min, max) = part_bounds(p);
        out.push(ModTaggedPartInfo {
            part: p.id,
            part_type: u32::from(p.ty),
            is_room: matches!(p.ty, ROOM | ROOM_VOID),
            min,
            max,
            group,
        });
    }
    out.sort_by_key(|t| t.part);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::build::box_faces;
    use crate::format::part_types::{MESH, ROOM_VOID};
    use crate::format::parts::PartBody;
    use crate::model::testing::{design, plain};
    use std::sync::Arc;

    fn in_group(p: &Part, group: &str) -> Arc<Part> {
        let mut header = p.header.clone();
        header.group = Some(group.encode_utf16().collect());
        Arc::new(p.with_header(header))
    }

    fn kinds() -> Kinds {
        [
            ("status", false),
            ("sensmap", true),
            ("damagemap", true),
            ("tactical", false),
            ("nav", false),
            ("ftl", false),
            ("navmap", true),
        ]
        .into_iter()
        .map(|(k, h)| (k.to_owned(), h))
        .collect()
    }

    #[test]
    fn multi_family_beacon_parses_anim_and_light() {
        let parsed = parse_mod_tags("Beacon #osm1-anim-spin-z-s60 #osm1-light-ffaa22-r40-bon", &kinds());
        assert_eq!(parsed.display, Asks::Nothing);
        assert_eq!(
            parsed.anim,
            Some(AnimTag {
                motion: AnimMotion::Spin,
                axis: AnimAxis::Z,
                speed_10: 60,
                range_10: 10,
                trigger: EffectTrigger::Always,
                pivot: AnimPivot::Center,
            })
        );
        assert_eq!(
            parsed.light,
            Some(LightTag { rgb_hex: "ffaa22".to_owned(), range_ft: 40, behavior: LightBehavior::On, cone_deg: None })
        );
        assert_eq!(parsed.model, None);
    }

    #[test]
    fn malformed_anim_before_display_still_resolves_display() {
        let parsed = parse_mod_tags("Console #osm1-anim-bogus #osd1-status", &kinds());
        assert_eq!(parsed.anim, None);
        match parsed.display {
            Asks::For(tag) => {
                assert_eq!(tag.version, 1);
                assert_eq!(tag.pack, None);
                assert_eq!(tag.kind, "status");
                assert_eq!(tag.look, 0);
                assert!(!tag.high);
                assert_eq!(tag.scale100, 100);
                assert_eq!(tag.raise_10, 0);
                assert!(!tag.holo);
                assert!(!tag.up);
            }
            other => panic!("expected display status, got {other:?}"),
        }
    }

    #[test]
    fn reserved_display_pack_names_and_model_tags() {
        let k = kinds();
        let reserved = parse_mod_tags("#osm1-anim-status", &k);
        assert_eq!(reserved.display, Asks::Nothing);
        assert_eq!(reserved.anim, None);

        for word in ["anim", "light", "model", "x", "sys"] {
            assert!(is_reserved_display_pack(word));
        }
        assert!(!is_reserved_display_pack("aurora"));
        assert!(matches!(parse_mod_tags("#osm1-sys-status", &k).display, Asks::Refused(Refused::Pack, _)));

        // #osm1-x-* tokens are skipped cleanly and never trip display refusal.
        let custom = parse_mod_tags("Vent #osm1-x-myfx-steam #osm1-x-sys-power", &k);
        assert_eq!(custom.display, Asks::Nothing);
        assert_eq!(custom.anim, None);
        assert_eq!(custom.light, None);
        assert_eq!(custom.model, None);

        // #osm1-<pack>-<kind> resolves cleanly when registered in `kinds`.
        let mut pack_kinds = k.clone();
        pack_kinds.insert("aurora:warp_core".to_owned(), true);
        let pack_parsed = parse_mod_tags("Panel #osm1-x-myfx-steam #osm1-aurora-warp_core", &pack_kinds);
        assert!(matches!(
            pack_parsed.display,
            Asks::For(ref tag) if tag.pack.as_deref() == Some("aurora") && tag.kind == "warp_core"
        ));

        let model = parse_mod_tags("Core #osm1-model-myrig-core-tftl", &k);
        assert_eq!(model.display, Asks::Nothing);
        assert_eq!(
            model.model,
            Some(ModelTag { pack: "myrig".to_owned(), id: "core".to_owned(), trigger: EffectTrigger::Ftl })
        );

        assert!(valid_models_pack_id("myrig"));
        assert!(valid_models_pack_id("r2d2pack"));
        assert!(!valid_models_pack_id("my-rig"));
        assert!(!valid_models_pack_id("1rig"));
        assert!(!valid_models_pack_id("a"));
        assert_eq!(parse_model_token("#osm1-model-bad-pack-core"), None);
    }

    #[test]
    fn api_10_display_cases_and_malformed_non_display_tokens() {
        let k = kinds();
        assert!(matches!(parse_mod_tags("#osd2-status", &k).display, Asks::For(_)));
        assert!(matches!(parse_mod_tags("#osd3-status", &k).display, Asks::Refused(Refused::Version, _)));
        assert!(matches!(parse_mod_tags("#osd1-weather", &k).display, Asks::Refused(Refused::Kind, _)));
        assert!(matches!(parse_mod_tags("#osm1-aurora-starmap", &k).display, Asks::Refused(Refused::Pack, _)));
        assert!(matches!(parse_mod_tags("#osd1-status-123", &k).display, Asks::Refused(Refused::Form, _)));
        assert!(matches!(parse_mod_tags("#osd1-sensmap-up-z60", &k).display, Asks::Refused(Refused::Form, _)));
        assert!(matches!(parse_mod_tags("#OSD1-Status", &k).display, Asks::Refused(Refused::Form, _)));
        assert!(matches!(parse_mod_tags("#osd9-status #osd1-status", &k).display, Asks::Refused(Refused::Version, _)));
        assert_eq!(parse_mod_tags("Deck #5 osd1-status", &k).display, Asks::Nothing);
        assert!(matches!(parse_mod_tags("Bridge port wall #osd1-status, lit", &k).display, Asks::For(_)));

        let mixed = parse_mod_tags("#osm1-light-zzzzzz #osm1-model-my-rig-x #osm1-light-00ffaa-r30-bpulse-c45", &k);
        assert_eq!(mixed.model, None);
        assert_eq!(
            mixed.light,
            Some(LightTag {
                rgb_hex: "00ffaa".to_owned(),
                range_ft: 30,
                behavior: LightBehavior::Pulse,
                cone_deg: Some(45),
            })
        );
    }

    #[test]
    fn tagged_parts_filters_by_prefix_and_reports_bounds() {
        let make = |id: u16, ty: u8, group: &str| {
            let p = plain(id, ty, 0x11, PartBody::List { mesh: box_faces(&[1.0, 2.0, 3.0], &[5.0, 6.0, 7.0]), suffix: [].into() });
            let p = in_group(&p, group);
            Arc::new(Part { id: PartId(id), ..p.with_header(p.header.clone()) })
        };
        let d = design(vec![
            make(10, MESH, "Rotor #osm1-anim-spin-z-s90"),
            make(4, MESH, "Bridge #osd1-status"),
            make(7, ROOM_VOID, "Hall #osm1-light-ffffff-r20"),
            make(2, MESH, "Plain"),
        ]);
        let anims = tagged_parts(&d, "#osm1-anim");
        assert_eq!(anims.len(), 1);
        assert_eq!(anims[0].part, PartId(10));
        assert!(!anims[0].is_room);
        assert_eq!(anims[0].min, [1.0, 2.0, 3.0]);
        assert_eq!(anims[0].max, [5.0, 6.0, 7.0]);

        let all = tagged_parts(&d, "");
        assert_eq!(all.iter().map(|p| p.part.0).collect::<Vec<_>>(), vec![4, 7, 10]);
        assert!(all[1].is_room);
    }
}
