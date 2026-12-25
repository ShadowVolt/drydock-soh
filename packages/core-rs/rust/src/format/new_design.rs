// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A new, empty design as the game makes one (format/new-design.ts): the constructors' defaults (OpenShoresMain@063e763
//! src/lib/data/designs/auscdesign.cpp:451-485, OpenShoresMain@063e763 src/lib/data/designs/aubddesign.cpp:424-455,
//! OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:138-142), streamed at the versions the game writes
//! (DESIGN_SERIALIZE_VER 4, SCDESIGN_SERIALIZE_VER 6, BDDESIGN_SERIALIZE_VER 4).

use crate::format::design::{Design, DesignHead, DesignType};
use crate::format::design_fields::design_name;
use crate::format::errors::SohError;
use crate::format::header::{empty_slots, Header, PALETTE_SIZE};
use crate::format::parts::PartList;
use crate::format::props::{encode_props, BdModules, BdPre, BdTail, DesignProps, ScModules, ScPre, ScTail};
use std::sync::{Arc, OnceLock};

/// AuDesign's version, in the high nibble, and state Edit (0) in the low (OpenShoresMain@063e763
/// src/lib/data/designs/audesign.cpp:29, 138-142, 234).
const VER_STATE: u8 = 0x04 << 4;
/// SCDESIGN_SERIALIZE_VER (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:20) and BDDESIGN_SERIALIZE_VER
/// (OpenShoresMain@063e763 src/lib/data/designs/aubddesign.cpp:20).
const SC_VERSION: u8 = 6;
const BD_VERSION: u8 = 4;

/// A spacecraft's default library texture for each palette slot: AuTextureLibItem::InitDefaultScPalette
/// (OpenShoresMain@063e763 src/lib/graphics/augleffects.cpp:4083-4124), as TEX_LIBRARY numbers (OpenShoresMain@063e763
/// src/lib/graphics/autexturelib.h): WallMetal, MetalPlateBox, WallCargo, WallPipes, CeilingMetal, FloorMetal,
/// MetalScratchRust, WoodPlanksBeams, BlackRoundDots, GrillBlackOblongHoles, VentCopper, VentBlack, Fabric, Grass, Decals.
/// It is also what AuDesignTex::RepairPalette gives a slot left invalid (OpenShoresMain@063e763
/// src/lib/data/designs/audesign.cpp:61-79).
pub const SC_DEFAULT_PALETTE: [u16; PALETTE_SIZE] = [96, 57, 94, 97, 37, 44, 61, 101, 30, 107, 92, 91, 115, 45, 114];
/// A building's, InitDefaultBdPalette there: WallKnockdown, BrickWall, BrickLight, Concrete, OSB, StuccoWallPlaster,
/// ConcretePrestressed, WoodSiding, ShinglesAsphalt, MetalTread, VentWhite, SeaWater, Fabric, Grass, Decals.
const BD_PALETTE: [u16; PALETTE_SIZE] = [95, 35, 34, 38, 64, 82, 39, 103, 72, 62, 93, 26, 115, 45, 114];

/// CID_LifeSupportGravityModule (OpenShoresMain@063e763 src/lib/global/world/dbcommodity.h:547): the life-support module
/// that gives gravity in space. DaSc::Gravity (OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:5620-5640) returns gravity only when LifeSupportModule() is this; the plain
/// CID_LifeSupportModule (238) gives none, so Scout, Atlantis and the like all use 351.
pub const LIFE_SUPPORT_GRAVITY_MODULE: u16 = 351;

/// AuScDesign() (OpenShoresMain@063e763 src/lib/data/designs/auscdesign.cpp:451-485): no hull volume, landing on its belly
/// (LORI_Belly 0), random station orientation (SORI_Random 0), minimum quality 1, every
/// allocation 0, and AuScModules' defaults (OpenShoresMain@063e763 src/lib/data/designs/auscmodules.h:31-39): the
/// command-and-control, metal hull, life support, gravity drive, hydrogen power plant and capacitor modules
/// (OpenShoresMain@063e763 src/lib/global/world/dbcommodity.h:433-438, 548).
///
/// Three deliberate differences. The hull starts Atmospheric (SLINE_Atmospheric 1), not Unstreamlined as the constructor
/// leaves it: air denser than .95 crushes a ship below Atmospheric by a tenth of its structural hits every second
/// (DaVessel::TestHullStress, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:11612-11636), and nothing in
/// the game's own checks says so.
///
/// AuScModules()'s default life support is the plain module (238), which the designer's
/// tooltip calls "a habitable zero-G environment" (OpenShoresMain@063e763
/// src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:172-176). We default to the gravity module (351,
/// LIFE_SUPPORT_GRAVITY_MODULE) because gravity-drive ships, community and archive alike (the Lancer, Scout), use it, and
/// interior gravity in space needs it (DaSc::Gravity, OpenShoresMain@063e763
/// src/lib/atom/entities/vehicles/dasc.cpp:5620-5640). By the time a player can build gravity-drive ships, gravity life
/// support is available; the default maneuver drive is already the gravity drive (235), so the default life support is
/// gravity life support. The archive's rocket-drive designs (236) are the only ones on plain life support (238).
///
/// The structure is a Starship (SC_Starship 1), as the designer's New Spacecraft sets it on the first run
/// (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:14145-14152; later runs take the player's last
/// choice), not the constructor's powerless hull (SC_Hull 0): the Properties dialog has no entry for that, so it shows an
/// empty Structure box and keeps its Ok button off (OpenShoresMain@063e763
/// src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:67-71, 825-834).
fn sc_props() -> DesignProps {
    DesignProps::Spacecraft(
        ScPre {
            version: SC_VERSION,
            checklist: None,
            hull_volume: 0,
            landing_orient: Some(0),
            modules: ScModules { cnc: 234, hull: 237, life_support: LIFE_SUPPORT_GRAVITY_MODULE, maneuver_drive: 235, power_plant: 239, capacitor: Some(352) },
        },
        ScTail {
            station_orient: Some(0),
            streamline: 1,
            structure: 1,
            min_quality: 1,
            armor: Some(0),
            bays: vec![],
            capacitor: 0,
            cryo_berths: 0,
            ftl: vec![],
            fuel: 0,
            hold: 0,
            life_support: 0,
            maneuver_drive: 0,
            power_plant: 0,
            sensors: 0,
            shields: 0,
            skeleton: Some(0),
        },
    )
}

/// AuBdDesign() (OpenShoresMain@063e763 src/lib/data/designs/aubddesign.cpp:424-455): a typical building (BD_Building 3,
/// OpenShoresMain@063e763 src/lib/util/audef.h:144), no intended use (the constructor leaves m_IntendedIndustries empty;
/// at version 4 the game writes one industry byte, IID_None 0 for none, OpenShoresMain@063e763
/// src/lib/data/designs/aubddesign.cpp:711-720), every allocation 0, and AuBdModules' defaults (OpenShoresMain@063e763
/// src/lib/data/designs/aubdmodules.h:29-35): the stone hull module (CID_StoneHullModule 637, OpenShoresMain@063e763
/// src/lib/global/world/dbcommodity.h:821) and no others (CID_Invalid 0).
fn bd_props() -> DesignProps {
    DesignProps::Building(
        BdPre { version: BD_VERSION, checklist: None, hull_volume: 0, modules: BdModules { hull: 637, life_support: 0, power_plant: 0, capacitor: 0 } },
        BdTail {
            structure: 3,
            industry_id: Some(0),
            industries: None,
            arena: 0,
            armor: 0,
            auditorium: 0,
            bays: vec![],
            capacitor: 0,
            fuel: None,
            hold: 0,
            homes_l: 0,
            homes_m: 0,
            homes_s: 0,
            life_support: 0,
            lounge: 0,
            offices: 0,
            power_plant: 0,
            sensors: 0,
            shields: 0,
            shops: 0,
            skeleton: Some(0),
            store: 0,
        },
    )
}

/// A new, empty spacecraft or building named `name`, as the game's designer starts one: no parts, the default texture
/// palette, no thumbnail or description, no saved grid or view positions, and the constructors' properties (a spacecraft a
/// Starship). Its id and architect are 0 and empty, as in the archive's blueprints. The name is trimmed, as the Properties
/// dialog stores one, and one that the game wouldn't take is refused (design_name).
pub fn new_design(kind: DesignType, name: Option<&[u16]>) -> Result<Arc<Design>, SohError> {
    let (props, palette, type_version, plain) = match kind {
        DesignType::Spacecraft => (sc_props(), SC_DEFAULT_PALETTE, SC_VERSION, "New Spacecraft"),
        DesignType::Building => (bd_props(), BD_PALETTE, BD_VERSION, "New Building"),
    };
    let name = match name {
        Some(n) => design_name(n)?.into(),
        None => plain.encode_utf16().collect(),
    };
    let (pre, tail) = encode_props(&props)?;
    let header = Header {
        ver_state: VER_STATE,
        extra64: None,
        slots: empty_slots(palette),
        thumb: None,
        description: None,
        // An empty grid-position count and an empty view-position count (OpenShoresMain@063e763
        // src/lib/data/designs/audesign.cpp:241-261).
        positions: [0, 0].into(),
        memo: OnceLock::new(),
    };
    Ok(Design::made(
        DesignHead {
            design_type: kind,
            type_version,
            id: 0,
            arch_id: 0,
            name: Some(name),
            arch_name: Some([].into()),
            header: Arc::new(header),
            pre: pre.into(),
            tail: tail.into(),
        },
        PartList::new([].into()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::format::design::{decode_design, encode_design};
    use crate::format::design_fields::{design_fields, Chosen};
    use crate::format::geometry::FaceListMode;

    #[test]
    fn a_new_design_reads_back_as_the_games_own_defaults() {
        let d = new_design(DesignType::Spacecraft, None).unwrap();
        let b = encode_design(&d, FaceListMode::Old).unwrap();
        let d = decode_design(&b).unwrap();
        let f = design_fields(&d).unwrap();
        assert_eq!((String::from_utf16_lossy(&f.name), f.structure, f.streamlining), ("New Spacecraft".to_owned(), Chosen::Name("Starship"), Chosen::Name("Atmospheric")));
        assert_eq!((d.head.header.ver_state, d.head.type_version, d.parts.len(), d.head.header.slots[0].tex_lib_id), (0x40, 6, 0, 96));
        let d = new_design(DesignType::Building, Some(&[0x20, 0x41])).unwrap();
        assert_eq!((d.head.name.as_deref(), d.head.type_version), (Some(&[0x41][..]), 4));
        assert_eq!(decode_design(&encode_design(&d, FaceListMode::Old).unwrap()).unwrap().head.tail, d.head.tail);
        assert!(design_fields(&d).is_err_and(|e| e.message == "only a spacecraft's properties can be read this way"));
        assert!(new_design(DesignType::Spacecraft, Some(&[0x3a])).is_err());
    }
}
