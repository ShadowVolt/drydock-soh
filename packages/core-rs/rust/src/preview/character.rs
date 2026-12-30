// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A player's character: the DNA their body grows from, as the game's character maker keeps it in a .chr file.
//!
//! The game has two kinds of body. This is the one players have, DhDNA with DpBody (generation 3). The other, AuDNA with AuAnimalia (generation 4), was never finished, and no player walks in it.
//! What a body of this kind measures is figure.rs's.

use crate::format::errors::SohError;

/// sizeof(DhDNA_).
pub const DNA_BYTES: usize = 24;
/// CHR_FILE_TYPE (OpenShoresMain@063e763 src/lib/util/aufilever.h:12). Files from before it begin with the DNA itself.
const CHR_FILE_TYPE: u8 = 0x11;
/// Male of GENDER (OpenShoresMain@063e763 src/lib/util/audef.h:368-371).
const MALE: u8 = 1;

/// DhDNA_ (OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:141-232): what of it a body's measures and movement ask for, and what it looks like.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Dna {
    pub endurance: u8,
    pub arm_pairs: u8,
    pub body_carriage: u8,
    /// `ARM_*`: 0 a limb, 1 a tentacle, the others wings.
    pub arm_type: u8,
    pub calf_length: u8,
    pub calf_thickness: u8,
    /// One head more than the first.
    pub heads: u8,
    pub lives_in_air: bool,
    pub lives_in_water: bool,
    pub lives_on_land: bool,
    pub lives_under_ground: bool,
    pub fore_arm_length: u8,
    pub fore_arm_thickness: u8,
    pub foot_length: u8,
    pub foot_type: u8,
    pub hand_length: u8,
    pub hand_type: u8,
    pub leg_pairs: u8,
    pub overall_size: u8,
    pub neck_vertebrae: u8,
    pub tail_type: u8,
    pub tail_vertebrae: u8,
    pub thigh_length: u8,
    pub skin_type: u8,
    pub thigh_thickness: u8,
    pub speed: u8,
    pub strength: u8,
    pub torso_segment_length: u8,
    pub torso_thickness: u8,
    pub torso_vertebrae: u8,
    pub upper_arm_length: u8,
    pub upper_arm_thickness: u8,
    pub looks: Looks,
}

/// Which pieces a body is put together from, beside those its measures name, and where on the picture of its skin it lies. Sizes are the DNA's own, 0 to 3; for eyes, ears, nose and mouth
/// the files count them from 1. The thicknesses of the skin and what glows of a weapon are left out: the game works a color and a glow out of them and shows neither.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Looks {
    /// The skin of the back and of the belly, 0 to 7.
    pub top_skin: u8,
    pub bottom_skin: u8,
    /// Of the head's crest and the back's. A crest or a horn of size 0 isn't there.
    pub crest: u8,
    pub head_crest_size: u8,
    pub torso_crest_size: u8,
    pub ear: u8,
    pub ear_size: u8,
    pub eye: u8,
    pub eye_size: u8,
    pub horn: u8,
    pub horn_size: u8,
    pub mouth: u8,
    pub mouth_size: u8,
    pub nose: u8,
    pub nose_size: u8,
    pub leg: u8,
    /// Which of the eight pictures of a wing.
    pub wing: u8,
}

/// FOOT_* and HAND_* (OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:63-84).
const FOOT_FOOT: u8 = 2;
const FOOT_HOOF: u8 = 4;
const FOOT_PINCHER: u8 = 6;
const HAND_HAND: u8 = 3;
const HAND_HOOF: u8 = 4;
const HAND_PINCHER: u8 = 6;
/// SKIN_DrySkin.
const DRY_SKIN: u8 = 2;

impl Dna {
    /// DhDNA::InitDefaultHuman (OpenShoresMain@063e763 src/lib/data/biology/dhdna.cpp:901-975), which the character maker starts with (OpenShoresMain@063e763 src/lib/client/player/auintrobase.cpp:2063-2068).
    pub const DEFAULT_HUMAN: Dna = Dna {
        endurance: 6,
        arm_pairs: 1,
        body_carriage: 3,
        arm_type: 0,
        calf_length: 16,
        calf_thickness: 18,
        heads: 0,
        lives_in_air: false,
        lives_in_water: false,
        lives_on_land: true,
        lives_under_ground: false,
        fore_arm_length: 14,
        fore_arm_thickness: 16,
        foot_length: 24,
        foot_type: FOOT_FOOT,
        hand_length: 10,
        hand_type: HAND_HAND,
        leg_pairs: 1,
        overall_size: 8,
        neck_vertebrae: 1,
        tail_type: 0,
        tail_vertebrae: 0,
        thigh_length: 16,
        skin_type: DRY_SKIN,
        thigh_thickness: 20,
        speed: 4,
        strength: 5,
        torso_segment_length: 14,
        torso_thickness: 22,
        torso_vertebrae: 2,
        upper_arm_length: 20,
        upper_arm_thickness: 20,
        looks: Looks {
            top_skin: 2,
            bottom_skin: 2,
            crest: 0,
            head_crest_size: 1,
            torso_crest_size: 0,
            ear: 1,
            ear_size: 0,
            eye: 2,
            eye_size: 1,
            horn: 0,
            horn_size: 0,
            mouth: 6,
            mouth_size: 1,
            nose: 2,
            nose_size: 1,
            leg: 1,
            wing: 0,
        },
    };

    /// The bit fields as the game's compiler lays them: from each byte's lowest bit up, none across a byte's end.
    pub fn of_bytes(b: &[u8; DNA_BYTES]) -> Dna {
        let bits = |byte: usize, from: u8, count: u8| b[byte] >> from & ((1u16 << count) - 1) as u8;
        let on = |byte: usize, bit: u8| bits(byte, bit, 1) == 1;
        Dna {
            endurance: bits(0, 4, 4),
            arm_pairs: bits(1, 0, 2),
            body_carriage: bits(1, 2, 2),
            arm_type: bits(2, 0, 3),
            calf_length: bits(2, 3, 5),
            calf_thickness: bits(3, 3, 5),
            heads: bits(5, 1, 1),
            lives_in_air: on(5, 2),
            lives_in_water: on(5, 3),
            lives_on_land: on(5, 4),
            lives_under_ground: on(5, 5),
            fore_arm_length: bits(6, 3, 5),
            fore_arm_thickness: bits(8, 3, 5),
            foot_length: bits(10, 0, 5),
            foot_type: bits(10, 5, 3),
            hand_length: bits(11, 0, 5),
            hand_type: bits(11, 5, 3),
            leg_pairs: bits(12, 2, 2),
            overall_size: bits(13, 3, 5),
            neck_vertebrae: bits(14, 0, 2),
            tail_type: bits(14, 4, 2),
            tail_vertebrae: bits(14, 6, 2),
            thigh_length: bits(15, 3, 5),
            skin_type: bits(16, 0, 3),
            thigh_thickness: bits(16, 3, 5),
            speed: bits(17, 0, 4),
            strength: bits(17, 4, 4),
            torso_segment_length: bits(19, 3, 5),
            torso_thickness: bits(20, 0, 5),
            torso_vertebrae: bits(20, 5, 3),
            upper_arm_length: bits(21, 0, 5),
            upper_arm_thickness: bits(22, 0, 5),
            looks: Looks {
                top_skin: bits(19, 0, 3),
                bottom_skin: bits(3, 0, 3),
                crest: bits(4, 2, 2),
                head_crest_size: bits(7, 4, 2),
                torso_crest_size: bits(18, 4, 2),
                ear: bits(6, 0, 3),
                ear_size: bits(4, 4, 2),
                eye: bits(8, 0, 3),
                eye_size: bits(7, 2, 2),
                horn: bits(7, 6, 2),
                horn_size: bits(12, 0, 2),
                mouth: bits(13, 0, 3),
                mouth_size: bits(12, 6, 2),
                nose: bits(15, 0, 3),
                nose_size: bits(14, 2, 2),
                leg: bits(12, 4, 2),
                wing: bits(22, 5, 3),
            },
        }
    }

    /// Files from before the type byte have half of today's lengths and thicknesses (OpenShoresMain@063e763 src/lib/client/player/auintrobase.cpp:1903-1965).
    fn doubled(mut self) -> Dna {
        for x in [
            &mut self.calf_length,
            &mut self.calf_thickness,
            &mut self.fore_arm_length,
            &mut self.fore_arm_thickness,
            &mut self.foot_length,
            &mut self.hand_length,
            &mut self.overall_size,
            &mut self.thigh_length,
            &mut self.thigh_thickness,
            &mut self.torso_segment_length,
            &mut self.torso_thickness,
            &mut self.upper_arm_length,
            &mut self.upper_arm_thickness,
        ] {
            *x = (*x * 2).min(31);
        }
        self
    }

    /// HasWings, OpenShoresMain@063e763 src/lib/data/biology/dhdna.h:543-553.
    pub fn has_wings(&self) -> bool {
        self.arm_pairs > 0 && self.arm_type > 1
    }
    /// HasArms, :516-531: the first pair may be wings.
    pub(crate) fn has_arms(&self) -> bool {
        self.arm_pairs > u8::from(self.has_wings())
    }
    /// CanFly, :392-396.
    pub fn can_fly(&self) -> bool {
        self.lives_in_air && self.has_wings()
    }
    /// CanHover: DaCreature::CanHover (dacreature.cpp:4021-4034). Only dragonfly (3) and fairy (4) wings can hover.
    pub fn can_hover(&self) -> bool {
        self.can_fly() && matches!(self.arm_type, 3 | 4)
    }
    /// CanJump, :397-401: those of the air without wings leap.
    pub fn leaps(&self) -> bool {
        self.lives_in_air && !self.has_wings()
    }
    /// JumpForce, :592-598.
    pub fn jump_force(&self) -> f32 {
        let s = f32::from(self.speed) + 1.0;
        10.0 + if self.leaps() { s * 4.0 } else { s }
    }
    /// CycleSpeed, :411-414: seconds a beat of the body takes.
    pub fn cycle_s(&self) -> f32 {
        1.0 + 4.0 / (f32::from(self.speed) + 1.0)
    }
    /// NeckVertebraeCount, :607-610: 0 to 4.
    pub fn neck_count(&self) -> usize {
        usize::from(self.neck_vertebrae + self.heads)
    }
    /// HasAnkleBend, OpenShoresMain@063e763 src/lib/data/biology/dhdna.cpp:498-503.
    pub fn bends_at_ankle(&self) -> bool {
        self.foot_type != FOOT_HOOF && self.foot_type != FOOT_PINCHER
    }
    /// HasWristBend, :505-510.
    pub fn bends_at_wrist(&self) -> bool {
        self.hand_type != HAND_HOOF && self.hand_type != HAND_PINCHER
    }
    /// WalksOnHands, :652-670.
    pub fn walks_on_hands(&self) -> bool {
        self.hand_type != HAND_HAND && self.hand_type != HAND_PINCHER && self.has_arms()
    }
    /// ArmVertices, :441-472.
    pub(crate) fn arm_vertices(&self) -> u32 {
        let (arms, legs) = (u32::from(self.arm_pairs), u32::from(self.leg_pairs));
        if arms == 0 {
            return 0;
        }
        if self.torso_vertebrae == 0 {
            return 1;
        }
        let all = u32::from(self.torso_vertebrae) + 1;
        let some = if legs > 0 { (all * arms / (arms + legs)).min(all - 1).max(1) } else { all };
        some.min(arms)
    }
    /// WaistVertex, :612-650: how many segments of the back are over the waist, which turn with it. 0: the back doesn't bend.
    pub fn waist(&self) -> u32 {
        let back = u32::from(self.torso_vertebrae);
        if self.leg_pairs == 1 {
            return back;
        }
        let arms = self.arm_vertices();
        if arms == 0 {
            return 0;
        }
        let waist = if self.leg_pairs == 0 && self.walks_on_hands() { arms - 1 } else { arms };
        waist.min(back)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Character {
    pub dna: Dna,
    /// The sex is kept for the day the body is drawn. It changes no measure and no movement of this kind of body: DpBody asks it for the chromatid alone (OpenShoresMain@063e763 src/lib/data/biology/dpbody.cpp:11049-11052).
    pub male: bool,
    /// Of two heads, the left-handed look out of the left one.
    pub left_handed: bool,
}

impl Character {
    /// The character the maker starts with: right-handed and male (OpenShoresMain@063e763 src/lib/client/core/auapp.cpp:235-237).
    pub const DEFAULT_HUMAN: Character = Character { dna: Dna::DEFAULT_HUMAN, male: true, left_handed: false };

    /// A .chr file, as AuIntroCreateAvatar loads it (OpenShoresMain@063e763 src/lib/client/player/auintrobase.cpp:1862-1971): its type and version byte, then a QByteArray with the DNA, the sex and the hand;
    /// or, from before those two bytes, the DNA bare. The version changes nothing there. What the game would read out of a broken file is refused here.
    pub fn of_chr(file: &[u8]) -> Result<Character, SohError> {
        let not_one = || SohError::new("This isn't a character file of the game (.chr).");
        let old = file.first() != Some(&CHR_FILE_TYPE);
        let at = if old {
            // Nothing else marks such a file but how long it is.
            if !(DNA_BYTES..=DNA_BYTES + 2).contains(&file.len()) {
                return Err(not_one());
            }
            0
        } else {
            let count = file.get(2..6).and_then(|n| <[u8; 4]>::try_from(n).ok()).map(u32::from_be_bytes);
            if count != Some(DNA_BYTES as u32) {
                return Err(not_one());
            }
            6
        };
        let bytes: &[u8; DNA_BYTES] = file.get(at..at + DNA_BYTES).and_then(|b| b.try_into().ok()).ok_or_else(not_one)?;
        // LooksNull and more: no DNA at all.
        if bytes.iter().all(|b| *b == 0) {
            return Err(SohError::new("This character file is empty: it holds no character."));
        }
        let dna = Dna::of_bytes(bytes);
        let byte = |k: usize| file.get(at + DNA_BYTES + k).copied().unwrap_or(0);
        Ok(Character { dna: if old { dna.doubled() } else { dna }, male: byte(0) == MALE, left_handed: byte(1) != 0 })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 24 bytes that the fields of InitDefaultHuman make.
    const HUMAN: [u8; DNA_BYTES] = [0x65, 0x0d, 0x80, 0x92, 0x80, 0x10, 0x71, 0x16, 0x82, 0x77, 0x58, 0x6a, 0x54, 0x46, 0x05, 0x82, 0xa2, 0x54, 0xc2, 0x72, 0x56, 0x14, 0x14, 0x00];

    #[test]
    fn a_chr_file_gives_its_character() {
        let file = [&[0x11, 1, 0, 0, 0, 24][..], &HUMAN, &[1, 0]].concat();
        assert_eq!(Character::of_chr(&file).unwrap(), Character::DEFAULT_HUMAN);
        let hers = [&file[..30], &[0, 1]].concat();
        assert_eq!(Character::of_chr(&hers).unwrap(), Character { male: false, left_handed: true, ..Character::DEFAULT_HUMAN });

        // An old file: half the lengths, and no more than 31 of the doubled.
        let old = Character::of_chr(&[&HUMAN[..], &[1, 0]].concat()).unwrap();
        assert_eq!((old.dna.calf_length, old.dna.overall_size, old.dna.hand_length, old.dna.speed), (31, 16, 20, 4));

        assert!(Character::of_chr(&file[..20]).is_err() && Character::of_chr(b"a text").is_err() && Character::of_chr(&[]).is_err());
    }
}
