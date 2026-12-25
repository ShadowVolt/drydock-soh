// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A person as something to draw: the skin once, the bones at each moment. It knows no ship. The body is the game's older one (DpBody), the one every player has.
//! Decisions: ../preview/CREW.md.

pub mod bones;
pub mod skin3;

named! {
    /// What is worn, as far as it is seen. Everybody in one run has the same DNA, so this alone tells two figures apart.
    pub enum Outfit {
        /// The environment suit and its helmet: a body of its own pieces.
        Suit = "suit",
        Uniform = "uniform",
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
