// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A person as something to draw: the skin once, the bones at each moment. It knows no ship. The body is the game's older one (DpBody), the one every player has.
//! Decisions: ../preview/CREW.md.

pub mod bones;
pub mod osma;
pub mod skin3;

use crate::format::errors::SohError;
use crate::preview::character::Character;
use std::collections::BTreeMap;

named! {
    /// What is worn, as far as it is seen. Everybody in one run has the same DNA, so this alone tells two figures apart.
    pub enum Outfit {
        /// The environment suit and its helmet: a body of its own pieces.
        Suit = "suit",
        Uniform = "uniform",
    }
}

named! {
    /// API 1.3 outfit kinds matching `OSM_OUTFIT_*` in `api/osm.h` (`0..=4`).
    pub enum OutfitKind {
        Civilian = "civilian",
        Uniform = "uniform",
        Vacsuit = "vacsuit",
        Armor = "armor",
        Workwear = "workwear",
    }
}

impl Outfit {
    pub fn kind(self) -> OutfitKind {
        match self {
            Outfit::Suit => OutfitKind::Vacsuit,
            Outfit::Uniform => OutfitKind::Uniform,
        }
    }
}

impl OutfitKind {
    pub fn from_api_code(code: u32) -> Option<Self> {
        match code {
            0 => Some(Self::Civilian),
            1 => Some(Self::Uniform),
            2 => Some(Self::Vacsuit),
            3 => Some(Self::Armor),
            4 => Some(Self::Workwear),
            _ => None,
        }
    }

    pub fn api_code(self) -> u32 {
        match self {
            Self::Civilian => 0,
            Self::Uniform => 1,
            Self::Vacsuit => 2,
            Self::Armor => 3,
            Self::Workwear => 4,
        }
    }

    pub fn is_suit_mesh(self) -> bool {
        matches!(self, Self::Vacsuit | Self::Armor)
    }

    pub fn overlay_file(self) -> &'static str {
        match self {
            Self::Civilian => "outfit_civilian.png",
            Self::Uniform => "outfit_uniform.png",
            Self::Vacsuit | Self::Armor => "VacSuit.png",
            Self::Workwear => "outfit_workwear.png",
        }
    }

    pub fn mask_file(self) -> &'static str {
        match self {
            Self::Civilian => "outfit_civilian_mask.png",
            Self::Uniform => "outfit_uniform_mask.png",
            Self::Vacsuit | Self::Armor => "",
            Self::Workwear => "outfit_workwear_mask.png",
        }
    }
}

impl PartialOrd for OutfitKind {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for OutfitKind {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.api_code().cmp(&other.api_code())
    }
}

/// 4-column organic outfit sheet index: `0=Skin (2,7)`, `1=Exo (0,5)`, `2=Scales (1,6)`, `3=FurFeathers (3,4)`.
pub fn skin_family_of(skin_type: u8) -> u8 {
    match skin_type & 7 {
        2 | 7 => 0,
        0 | 5 => 1,
        1 | 6 => 2,
        _ => 3,
    }
}

/// Returns true if `species_key` names an unfinished DNA4 / `AuAnimalia` species that maps to DNA3 Human.
pub fn is_dna4_species_key(species_key: &str) -> bool {
    let low = species_key.trim().to_ascii_lowercase();
    low == "4"
        || low.starts_with("dna4")
        || low.starts_with("audna")
        || low.starts_with("au_dna")
        || low.starts_with("gen4")
        || low.split([':', '_', '-', '/']).any(|tok| matches!(tok, "dna4" | "audna" | "gen4" | "animalia"))
}

/// Stable 64-bit FNV-1a fingerprint for optional raw `.chr` payloads (`0` when absent).
fn body_chr_hash(body_chr: Option<&[u8]>) -> u64 {
    let Some(bytes) = body_chr else { return 0 };
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

/// Resolve a species DNA key and optional raw `.chr` bytes to a DNA3 `Character`.
/// DNA4 species keys map cleanly to `Character::DEFAULT_HUMAN` with the bool flag set to `true`.
pub fn resolve_character(species_key: Option<&str>, body_chr: Option<&[u8]>) -> Result<(Character, bool), SohError> {
    if species_key.is_some_and(is_dna4_species_key) {
        return Ok((Character::DEFAULT_HUMAN, true));
    }
    if let Some(bytes) = body_chr {
        return Ok((Character::of_chr(bytes)?, false));
    }
    if let Some(key) = species_key {
        let trimmed = key.trim();
        if let Some(hex) = trimmed.strip_prefix("dna3:") {
            if !hex.is_empty() && hex.len() % 2 == 0 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                let mut bytes = Vec::with_capacity(hex.len() / 2);
                for pair in hex.as_bytes().as_chunks::<2>().0 {
                    let hi = char::from(pair[0]).to_digit(16).ok_or_else(|| SohError::arg("invalid species hex"))? as u8;
                    let lo = char::from(pair[1]).to_digit(16).ok_or_else(|| SohError::arg("invalid species hex"))? as u8;
                    bytes.push((hi << 4) | lo);
                }
                return Ok((Character::of_chr(&bytes)?, false));
            }
        }
    }
    Ok((Character::DEFAULT_HUMAN, false))
}

/// Cache key identifying one `(species_key, body_chr hash, outfit)` archetype mesh in a Preview session.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub struct ArchetypeKey {
    pub species_key: String,
    pub body_hash: u64,
    pub outfit: OutfitKind,
}

/// Built mesh, look metadata, and rest-pose `BONES` (61) matrices for one archetype.
pub struct ArchetypeData {
    pub key: ArchetypeKey,
    pub skin_type: u8,
    pub skin_family: u8,
    pub mapped_from_dna4: bool,
    pub figure: Figure,
    pub rest_bones: Vec<Bone>,
    pub hip_height: f32,
    pub joint_pivots: Vec<[f32; 3]>,
    pub torso_back: u8,
    pub torso_waist: u8,
    pub neck_count: u8,
    pub head_count: u8,
    pub leg_pairs: u8,
    pub arm_pairs: u8,
    pub has_wings: bool,
    pub has_arms: bool,
    pub tail_count: u8,
    pub body_carriage: u8,
    pub shelled: bool,
    pub walks_on_hands: bool,
    pub torso_thick: f32,
    pub back_up_rad: f32,
    pub is_upright_biped: bool,
    /// Number of frames per native `DpBody` pose cycle (`16` for non-upright bodies, `0` otherwise).
    pub native_pose_frames: u32,
    /// Flat native `DpBody` pose bank: `5` cycles (`[walk, run, sit, crouch, prone]`) × `native_pose_frames` × `61` bones × `12` floats.
    pub native_poses: Vec<f32>,
    pub head_pivot: [f32; 3],
    pub foot_of_neck: [f32; 3],
    pub has_neck: bool,
}

const NATIVE_POSE_FRAMES: usize = 16;

fn min_skin_z(figure: &Figure, bones: &[Bone]) -> f32 {
    let mut min_z = f32::INFINITY;
    for skin in &figure.skins {
        for (i, p) in skin.pos.iter().enumerate() {
            let mut z = 0.0f32;
            let mut w_sum = 0.0f32;
            for k in 0..4 {
                let w = skin.weight[i][k];
                if w <= 0.0 {
                    continue;
                }
                let bi = usize::from(skin.bone[i][k]);
                if let Some(b) = bones.get(bi) {
                    z += w * (b[8] * p[0] + b[9] * p[1] + b[10] * p[2] + b[11]);
                    w_sum += w;
                }
            }
            if w_sum > 0.0 {
                min_z = min_z.min(z / w_sum);
            }
        }
    }
    if min_z.is_finite() { min_z } else { 0.0 }
}

fn bake_native_poses(who: &Character, skel: &bones::Skeleton, figure: &Figure) -> Vec<f32> {
    use crate::preview::body::Pose;
    let poses = [Pose::StandWalk, Pose::StandRun, Pose::StationSit, Pose::Crouch, Pose::Prone];
    let cycle_s = f64::from(who.dna.cycle_s());
    let mut out = Vec::with_capacity(poses.len() * NATIVE_POSE_FRAMES * BONES * 12);
    for pose in poses {
        let b_rate = f64::from(bones::beats(pose));
        let period = if b_rate > 0.0 { cycle_s / b_rate } else { 1.0 };
        let base_shift = skel.sizes().middle(pose, true);
        for f in 0..NATIVE_POSE_FRAMES {
            let seconds = if b_rate > 0.0 { (f as f64 / NATIVE_POSE_FRAMES as f64) * period } else { 0.0 };
            let mut frame = skel.bones(&bones::Posed {
                pose,
                seconds,
                burden: 1.0,
                head: 0.0,
                turn: 0.0,
            });
            if pose.origin_at_head() {
                let mz = min_skin_z(figure, &frame);
                let lift = -mz;
                for b in &mut frame {
                    b[11] += lift;
                }
            } else {
                for b in &mut frame {
                    b[11] += base_shift;
                }
                let mz = min_skin_z(figure, &frame);
                if mz < -0.20 {
                    let lift = -mz;
                    for b in &mut frame {
                        b[11] += lift;
                    }
                }
            }
            for b in &frame {
                out.extend_from_slice(b);
            }
        }
    }
    out
}

/// Multi-archetype figure cache supporting multiple `(species DNA key, outfit 0..=4)` entries in one Preview session.
#[derive(Default)]
pub struct FigureSet {
    entries: BTreeMap<ArchetypeKey, ArchetypeData>,
}

impl FigureSet {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_or_get(
        &mut self,
        species_key: &str,
        body_chr: Option<&[u8]>,
        outfit: OutfitKind,
    ) -> Result<&ArchetypeData, SohError> {
        let key = ArchetypeKey {
            species_key: species_key.to_owned(),
            body_hash: body_chr_hash(body_chr),
            outfit,
        };
        if !self.entries.contains_key(&key) {
            let (who, mapped_from_dna4) = resolve_character(Some(species_key), body_chr)?;
            let figure = skin3::figure_of_kind(&who, outfit)?;
            let skel = bones::Skeleton::of_kind(&who, outfit);
            let rest_data = skel.rest();
            let hip_height = skel.sizes().middle(crate::preview::body::Pose::Stand, true);
            let mut rest_bones = skel.bones(&bones::Posed {
                pose: crate::preview::body::Pose::Stand,
                seconds: 0.0,
                burden: 1.0,
                head: 0.0,
                turn: 0.0,
            });
            // Shift standing rest bones up so feet sit flush at actor-local z = 0 (matching OsmActorInstance.xform at floor_z).
            for b in &mut rest_bones {
                b[11] += hip_height;
            }
            let joint_pivots = skel.joint_pivots(&rest_bones, hip_height);
            let skin_type = who.dna.skin_type;
            let skin_family = skin_family_of(skin_type);
            let leg_pairs = who.dna.leg_pairs;
            let arm_pairs = who.dna.arm_pairs;
            let has_wings = who.dna.has_wings();
            let has_arms = who.dna.has_arms();
            let tail_count = rest_data.tail.map_or(0, |(_, c)| c.min(6) as u8);
            let body_carriage = who.dna.body_carriage;
            let shelled = matches!(skin_type, 0 | 5);
            let walks_on_hands = who.dna.walks_on_hands();
            let sizes = skel.sizes();
            let torso_thick = sizes.torso_thick;
            let (back_up_rad, _) = sizes.back_up(crate::preview::body::Pose::Stand);
            let is_upright_biped = leg_pairs == 1
                && !shelled
                && !walks_on_hands
                && rest_data.back >= 1
                && rest_data.waist >= 1
                && back_up_rad >= 0.9;
            let (native_pose_frames, native_poses) = if is_upright_biped {
                (0u32, Vec::new())
            } else {
                (NATIVE_POSE_FRAMES as u32, bake_native_poses(&who, &skel, &figure))
            };
            self.entries.insert(
                key.clone(),
                ArchetypeData {
                    key: key.clone(),
                    skin_type,
                    skin_family,
                    mapped_from_dna4,
                    figure,
                    rest_bones,
                    hip_height,
                    joint_pivots,
                    torso_back: rest_data.back as u8,
                    torso_waist: rest_data.waist as u8,
                    neck_count: rest_data.neck as u8,
                    head_count: rest_data.heads as u8,
                    leg_pairs,
                    arm_pairs,
                    has_wings,
                    has_arms,
                    tail_count,
                    body_carriage,
                    shelled,
                    walks_on_hands,
                    torso_thick,
                    back_up_rad,
                    is_upright_biped,
                    native_pose_frames,
                    native_poses,
                    head_pivot: [rest_data.head[0] as f32, rest_data.head[1] as f32, rest_data.head[2] as f32],
                    foot_of_neck: [
                        rest_data.foot_of_neck[0] as f32,
                        rest_data.foot_of_neck[1] as f32,
                        rest_data.foot_of_neck[2] as f32,
                    ],
                    has_neck: rest_data.neck > 0,
                },
            );
        }
        Ok(self.entries.get(&key).expect("archetype was just inserted"))
    }

    pub fn get(&self, species_key: &str, body_chr: Option<&[u8]>, outfit: OutfitKind) -> Option<&ArchetypeData> {
        let key = ArchetypeKey {
            species_key: species_key.to_owned(),
            body_hash: body_chr_hash(body_chr),
            outfit,
        };
        self.entries.get(&key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn keys(&self) -> impl Iterator<Item = &ArchetypeKey> {
        self.entries.keys()
    }

    pub fn remove(&mut self, species_key: &str, body_chr: Option<&[u8]>, outfit: OutfitKind) -> Option<ArchetypeData> {
        let key = ArchetypeKey {
            species_key: species_key.to_owned(),
            body_hash: body_chr_hash(body_chr),
            outfit,
        };
        self.entries.remove(&key)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// How many bones every body has room for (DhDNA::BONE_Max, OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:290-309), in that order: 7 of the torso, a head and 4 of its neck, the
/// second head and its 4, 6 of the tail, hand, forearm and upper arm of 3 pairs, left then right, foot, calf and thigh of 3 pairs, 2 jaws. One a body hasn't got lies at the waist, and so do the jaws: the game never draws by them.
pub const BONES: usize = 61;
/// From the skin as it is stored to the body's frame, feet: three rows of four, the place at [3], [7] and [11].
pub type Bone = [f32; 12];

pub struct Figure {
    /// Those one sees through come last.
    pub skins: Vec<Skin>,
}

/// Pieces drawn at once. The lists are by corner; `faces` names three of them.
#[derive(Default)]
pub struct Skin {
    pub pos: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    /// texCoordShineTopface z and w: how it shines, and how much of the back's skin shows, not the belly's (Body.v.glsl).
    pub shine: Vec<f32>,
    pub top: Vec<f32>,
    pub bone: Vec<[u8; 4]>,
    pub weight: Vec<[f32; 4]>,
    pub faces: Vec<[u32; 3]>,
    pub look: SkinLook,
    pub material_tag: String,
}

/// AuGLSLBody's uniforms (DpBody::RenderSkin, OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:2034-2437).
#[derive(Clone, Default, PartialEq, Debug)]
pub struct SkinLook {
    /// Picture files in assets/bodies.
    pub skin: Option<String>,
    pub clothes: Option<String>,
    /// texClothesOffsetWear: u, v, and 0 for skin alone, 1 clothes alone, 2 clothes by their alpha over skin.
    pub clothes_offset_wear: [f32; 3],
    /// texSkinOffset: the back's u and v, then the belly's.
    pub skin_offset: [f32; 4],
    pub glow: [f32; 3],
    pub see_through: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::figure::skin3::tests::bodies;
    use crate::preview::character::Dna;

    fn chr_bytes_for_skin(skin_type: u8) -> Vec<u8> {
        let mut dna = [0x65, 0x0d, 0x80, 0x92, 0x80, 0x10, 0x71, 0x16, 0x82, 0x77, 0x58, 0x6a, 0x54, 0x46, 0x05, 0x82, 0xa2, 0x54, 0xc2, 0x72, 0x56, 0x14, 0x14, 0x00];
        dna[16] = (dna[16] & !0x07) | (skin_type & 0x07);
        [&[0x11, 1, 0, 0, 0, 24][..], &dna, &[1, 0]].concat()
    }

    #[test]
    fn figure_set_holds_multiple_archetypes_and_covers_all_five_outfits() {
        bodies();
        let mut set = FigureSet::new();
        let exo_chr = chr_bytes_for_skin(0);
        let scales_chr = chr_bytes_for_skin(1);
        let human_chr = chr_bytes_for_skin(2);
        let fur_chr = chr_bytes_for_skin(3);

        for (code, expected_kind, expected_file, expected_mask) in [
            (0u32, OutfitKind::Civilian, "outfit_civilian.png", "outfit_civilian_mask.png"),
            (1u32, OutfitKind::Uniform, "outfit_uniform.png", "outfit_uniform_mask.png"),
            (2u32, OutfitKind::Vacsuit, "VacSuit.png", ""),
            (3u32, OutfitKind::Armor, "VacSuit.png", ""),
            (4u32, OutfitKind::Workwear, "outfit_workwear.png", "outfit_workwear_mask.png"),
        ] {
            let kind = OutfitKind::from_api_code(code).unwrap();
            assert_eq!(kind, expected_kind);
            assert_eq!(kind.api_code(), code);
            assert_eq!(kind.overlay_file(), expected_file);
            assert_eq!(kind.mask_file(), expected_mask);
        }
        assert!(OutfitKind::from_api_code(5).is_none());

        // Organic outfits across all 4 skin families shift clothesOffsetWear.x by skin_family * 0.25.
        for (key, chr, family, outfit) in [
            ("dna3:human", human_chr.as_slice(), 0u8, OutfitKind::Civilian),
            ("dna3:exo", exo_chr.as_slice(), 1u8, OutfitKind::Uniform),
            ("dna3:scales", scales_chr.as_slice(), 2u8, OutfitKind::Workwear),
            ("dna3:fur", fur_chr.as_slice(), 3u8, OutfitKind::Civilian),
        ] {
            let entry = set.insert_or_get(key, Some(chr), outfit).unwrap();
            assert_eq!(entry.skin_family, family);
            assert!(!entry.mapped_from_dna4);
            assert_eq!(entry.rest_bones.len(), BONES);
            let body = entry.figure.skins.iter().find(|s| s.material_tag == "body").unwrap();
            assert_eq!(body.look.clothes.as_deref(), Some(outfit.overlay_file()));
            assert!((body.look.clothes_offset_wear[0] - f32::from(family) * 0.25).abs() < 1e-6);
            assert_eq!(body.look.clothes_offset_wear[1], 0.0);
            assert_eq!(body.look.clothes_offset_wear[2], 2.0);
        }

        // Vacsuit (2) and Armor (3) select PA*.3dsN + PA<skinType>Skull.3dsN using vanilla VacSuit.png / Vac<skinType>Helmet.png.
        for outfit in [OutfitKind::Vacsuit, OutfitKind::Armor] {
            assert_eq!(outfit.mask_file(), "");
            let entry = set.insert_or_get("dna3:exo", Some(&exo_chr), outfit).unwrap();
            assert_eq!(entry.rest_bones.len(), BONES);
            assert!(entry.figure.skins.iter().any(|s| s.material_tag == "pa_helmet"));
            assert!(entry.figure.skins.iter().any(|s| s.material_tag == "pa_body"));
            for s in &entry.figure.skins {
                let expected = if s.material_tag == "pa_helmet" { "Vac0Helmet.png" } else { "VacSuit.png" };
                assert_eq!(s.look.clothes.as_deref(), Some(expected));
                assert_eq!(s.look.clothes_offset_wear, [0.0, 0.0, 1.0]);
                assert!(s.look.skin.is_none());
                assert!(
                    s.uv.iter().flatten().all(|u| u.is_finite() && (-1e-4..=1.0001).contains(u)),
                    "PA skin {} has UV out of [0, 1]",
                    s.material_tag
                );
            }
        }

        // Distinct .chr payloads sharing the same species_key must not collide in the cache.
        let a = set.insert_or_get("custom", Some(&exo_chr), OutfitKind::Civilian).unwrap().skin_type;
        let b = set.insert_or_get("custom", Some(&scales_chr), OutfitKind::Civilian).unwrap().skin_type;
        assert_eq!((a, b), (0, 1));
        assert_eq!(set.get("custom", Some(&exo_chr), OutfitKind::Civilian).unwrap().skin_type, 0);
        assert_eq!(set.get("custom", Some(&scales_chr), OutfitKind::Civilian).unwrap().skin_type, 1);

        assert!(set.len() >= 2);
        assert!(set.get("dna3:exo", Some(&exo_chr), OutfitKind::Uniform).is_some());
        assert!(set.get("dna3:exo", Some(&exo_chr), OutfitKind::Armor).is_some());
    }

    #[test]
    fn dna4_species_maps_cleanly_to_dna3_human() {
        bodies();
        assert!(is_dna4_species_key("dna4:animalia_biped"));
        assert!(is_dna4_species_key("species:animalia"));
        assert!(is_dna4_species_key("x_animalia_1"));
        assert!(!is_dna4_species_key("animalian"));
        assert!(is_dna4_species_key("gen4:quad"));
        let mut set = FigureSet::new();
        let human = set.insert_or_get("human", None, OutfitKind::Civilian).unwrap();
        let human_verts = human.figure.skins.iter().map(|s| s.pos.len()).collect::<Vec<_>>();
        let human_bones = human.rest_bones.clone();

        let dna4 = set.insert_or_get("dna4:animalia_biped", None, OutfitKind::Civilian).unwrap();
        assert!(dna4.mapped_from_dna4);
        assert_eq!(dna4.skin_type, Dna::DEFAULT_HUMAN.skin_type);
        assert_eq!(dna4.skin_family, 0);
        assert_eq!(dna4.rest_bones, human_bones);
        assert_eq!(dna4.figure.skins.iter().map(|s| s.pos.len()).collect::<Vec<_>>(), human_verts);
    }

    #[test]
    fn standing_rest_bones_are_floor_origin_with_valid_joint_pivots() {
        bodies();
        let mut set = FigureSet::new();
        let entry = set.insert_or_get("human", None, OutfitKind::Civilian).unwrap();
        assert!(entry.hip_height > 2.0 && entry.hip_height < 4.5, "hip_height={}", entry.hip_height);
        assert_eq!(entry.joint_pivots.len(), BONES);
        assert!(entry.joint_pivots.iter().flatten().all(|v| v.is_finite()));

        let apply = |b: &Bone, p: [f32; 3]| -> [f32; 3] {
            [
                b[0] * p[0] + b[1] * p[1] + b[2] * p[2] + b[3],
                b[4] * p[0] + b[5] * p[1] + b[6] * p[2] + b[7],
                b[8] * p[0] + b[9] * p[1] + b[10] * p[2] + b[11],
            ]
        };

        // Lowest foot vertex should sit near floor z = 0.0, head near 5.1-5.6 ft.
        let body = entry.figure.skins.iter().find(|s| s.material_tag == "body").unwrap();
        let mut min_foot_z = f32::MAX;
        for (i, p) in body.pos.iter().enumerate() {
            let dom = body.weight[i].iter().position(|w| *w > 0.5).unwrap_or(0);
            let b = usize::from(body.bone[i][dom]);
            if b == 41 || b == 44 {
                min_foot_z = min_foot_z.min(apply(&entry.rest_bones[b], *p)[2]);
            }
        }
        assert!(min_foot_z.abs() < 0.15, "min_foot_z={min_foot_z}");
        let head_world = apply(&entry.rest_bones[7], entry.head_pivot);
        assert!(head_world[2] > 4.8 && head_world[2] < 6.0, "head_world={head_world:?}");

        // Arm and leg joint pivots match transformed limb rest joints.
        let skel = bones::Skeleton::of_kind(&Character::DEFAULT_HUMAN, OutfitKind::Civilian);
        let rest_data = skel.rest();
        for l in rest_data.arms.iter().chain(&rest_data.legs) {
            for n in 0..3 {
                let expected = apply(&entry.rest_bones[l.bones[n]], l.joints[n].map(|v| v as f32));
                let got = entry.joint_pivots[l.bones[n]];
                assert!(
                    (0..3).all(|k| (got[k] - expected[k]).abs() < 1e-4),
                    "bone {} pivot mismatch: got={got:?} expected={expected:?}",
                    l.bones[n]
                );
            }
        }
    }

    #[test]
    fn real_user_chrs_and_non_humanoids_produce_valid_morphology_and_floor_safe_native_poses() {
        bodies();
        let hex = |s: &str| -> Vec<u8> {
            (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
        };
        let mut set = FigureSet::new();

        // 1. Default human: upright biped, no native pose bank overhead.
        let hum = set.insert_or_get("human", None, OutfitKind::Civilian).unwrap();
        assert!(hum.is_upright_biped);
        assert!(!hum.has_wings);
        assert_eq!(hum.native_pose_frames, 0);
        assert!(hum.native_poses.is_empty());

        // 2. Flycanthrope.chr: feathered winged + 6-segment tailed upright biped.
        let fly_chr = hex("110100000018f6ce8697a1147186b000b86f5439d182a4fcc677565278000000");
        let fly = set.insert_or_get("flycanthrope", Some(&fly_chr), OutfitKind::Civilian).unwrap();
        assert!(fly.is_upright_biped, "fly back_up_rad={}", fly.back_up_rad);
        assert!(fly.has_wings);
        assert_eq!(fly.arm_pairs, 2);
        assert_eq!(fly.tail_count, 6);
        assert_eq!(fly.skin_family, 3);
        assert!(fly.native_poses.is_empty());

        // 3. Chudlet.chr: tiny neckless 1-vertebra scaled upright biped.
        let chud_chr = hex("110100000018fe0d58fdb8149a3ef8005f6dd4044045f9ffd2fc3f141f000100");
        let chud = set.insert_or_get("chudlet", Some(&chud_chr), OutfitKind::Civilian).unwrap();
        assert!(chud.is_upright_biped, "chud back_up_rad={}", chud.back_up_rad);
        assert_eq!(chud.neck_count, 0);
        assert_eq!(chud.torso_back, 1);
        assert_eq!(chud.skin_family, 2);
        assert!(chud.hip_height < 2.0, "chud hip_height={}", chud.hip_height);

        // 4. unholy nightmare.chr: 6-legged shelled exo crawler with 2 arm pairs + wings, 0 torso vertebrae, 4-seg tail.
        let horror_chr = hex("110100000018ff038e028c1537828b0010440cd6a07f001f4205000469000100");
        let horror = set.insert_or_get("unholy_nightmare", Some(&horror_chr), OutfitKind::Civilian).unwrap();
        assert!(!horror.is_upright_biped);
        assert_eq!(horror.leg_pairs, 3);
        assert_eq!(horror.arm_pairs, 3);
        assert!(horror.has_wings);
        assert!(horror.shelled);
        assert_eq!(horror.torso_back, 0);
        assert_eq!(horror.tail_count, 4);
        assert_eq!(horror.native_pose_frames, 16);
        assert_eq!(horror.native_poses.len(), 5 * 16 * BONES * 12);
        assert!(horror.native_poses.iter().all(|v| v.is_finite()));
        for p in 0..5 {
            for f in 0..16 {
                let start = (p * 16 + f) * BONES * 12;
                let frame_bones: Vec<Bone> = (0..BONES)
                    .map(|b| horror.native_poses[start + b * 12..start + (b + 1) * 12].try_into().unwrap())
                    .collect();
                let mz = min_skin_z(&horror.figure, &frame_bones);
                assert!(mz >= -0.25, "horror pose {p} frame {f} penetrated floor: min_z={mz}");
            }
        }

        // 5. Synthetic quadruped, legless winged serpent, and 2-headed biped.
        let mut quad_dna = [0x65u8, 0x0d, 0x80, 0x92, 0x80, 0x10, 0x71, 0x16, 0x82, 0x77, 0x58, 0x6a, 0x54, 0x46, 0x05, 0x82, 0xa2, 0x54, 0xc2, 0x72, 0x56, 0x14, 0x14, 0x00];
        quad_dna[1] = (quad_dna[1] & !0x0f) | (1 << 2); // arm_pairs=0, carriage=1
        quad_dna[12] = (quad_dna[12] & !0x0c) | (2 << 2); // leg_pairs=2
        let quad_chr = [&[0x11, 1, 0, 0, 0, 24][..], &quad_dna, &[1, 0]].concat();
        let quad = set.insert_or_get("quad", Some(&quad_chr), OutfitKind::Civilian).unwrap();
        assert!(!quad.is_upright_biped);
        assert_eq!(quad.leg_pairs, 2);
        assert_eq!(quad.native_poses.len(), 5 * 16 * BONES * 12);

        let mut serp_dna = [0x65u8, 0x0d, 0x80, 0x92, 0x80, 0x10, 0x71, 0x16, 0x82, 0x77, 0x58, 0x6a, 0x54, 0x46, 0x05, 0x82, 0xa2, 0x54, 0xc2, 0x72, 0x56, 0x14, 0x14, 0x00];
        serp_dna[1] = (serp_dna[1] & !0x0f) | 1; // arm_pairs=1, carriage=0
        serp_dna[2] = (serp_dna[2] & !0x07) | 5; // arm_type=5 (feathered wing)
        serp_dna[12] = serp_dna[12] & !0x0c; // leg_pairs=0
        serp_dna[14] = (serp_dna[14] & 0x0f) | (1 << 4) | (3 << 6); // tail_type=1, tail_vertebrae=3
        let serp_chr = [&[0x11, 1, 0, 0, 0, 24][..], &serp_dna, &[1, 0]].concat();
        let serp = set.insert_or_get("serpent", Some(&serp_chr), OutfitKind::Civilian).unwrap();
        assert!(!serp.is_upright_biped);
        assert_eq!(serp.leg_pairs, 0);
        assert!(serp.has_wings);
        assert_eq!(serp.tail_count, 6);
        assert_eq!(serp.native_poses.len(), 5 * 16 * BONES * 12);

        let mut twohead_dna = [0x65u8, 0x0d, 0x80, 0x92, 0x80, 0x10, 0x71, 0x16, 0x82, 0x77, 0x58, 0x6a, 0x54, 0x46, 0x05, 0x82, 0xa2, 0x54, 0xc2, 0x72, 0x56, 0x14, 0x14, 0x00];
        twohead_dna[5] |= 0x02; // heads=1 -> 2 heads
        let twohead_chr = [&[0x11, 1, 0, 0, 0, 24][..], &twohead_dna, &[1, 0]].concat();
        let twohead = set.insert_or_get("twohead", Some(&twohead_chr), OutfitKind::Civilian).unwrap();
        assert_eq!(twohead.head_count, 2);
    }
}
