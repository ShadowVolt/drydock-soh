// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! The surgeon's panel, with nobody hurt: it always shows that there is no patient (OpenShoresMain@063e763 src/lib/atom/parts/dpstationsurgery.cpp: painting :172-510, controls :589-763). The treatments
//! (:837-1833) are left out.

use super::hits::{area, Area, Hit};
use super::marks::Mark;
use super::{Desk, Panel};
use crate::format::errors::SohError;
use crate::render::pane::{Lies, Pane, Screen, Type};

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    Heal,
    Decontaminate,
    PhysicalTherapy,
    Antidote,
    Antitoxin,
    Surgery,
    Defibrillate,
    Patient,
}

/// OpenShoresMain@063e763 src/lib/atom/parts/dpstationsurgery.cpp:777-788.
const AREAS: &[Area<Press>] = &[
    area(Press::Heal, [135, 3, 16, 16]),
    area(Press::Decontaminate, [152, 3, 16, 16]),
    area(Press::PhysicalTherapy, [169, 3, 16, 16]),
    area(Press::Antidote, [186, 3, 16, 16]),
    area(Press::Antitoxin, [203, 3, 16, 16]),
    area(Press::Surgery, [220, 3, 16, 16]),
    area(Press::Defibrillate, [237, 3, 16, 16]),
    area(Press::Patient, [3, 25, 250, 95]).wants_place(),
];

/// The panel of one station. It has no settings: its patient has no conditions to choose from.
#[derive(Clone, PartialEq, Debug)]
pub struct Surgery;

impl Panel for Surgery {
    type Press = Press;
    const BASE: &'static str = "txConsoleSurgery.bmp";

    fn new(_d: &Desk<'_>) -> Surgery {
        Surgery
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![AREAS]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // dpstationsurgery.cpp:32-73. The two that go through a patient's conditions are left out.
        &[
            ("antidote", Press::Antidote),
            ("antitoxin", Press::Antitoxin),
            ("decontaminate", Press::Decontaminate),
            ("defibrillate", Press::Defibrillate),
            ("bandage", Press::Heal),
            ("physicalTherapy", Press::PhysicalTherapy),
            ("surgery", Press::Surgery),
        ]
    }
    fn press(&mut self, _d: &mut Desk<'_>, _hit: Hit<Press>) -> Result<(), SohError> {
        // Every treatment asks for a patient first, and a place on the patient for a condition.
        Ok(())
    }

    /// Without a patient (dpstationsurgery.cpp:252-275, :430-432, :473-478). FindPatient looks at the other seat of the surgeon's own station (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:15240-15290),
    /// and answers nobody to one who lies there themselves; Preview's crew never lie down there.
    fn paint(&mut self, _d: &Desk<'_>, to: &mut Screen) -> Result<(), SohError> {
        let mut p = Pane::new(250, 95, [0; 3]);
        p.text(p.all(), Lies::TOP_LEFT, "Patient: None", Type::points(8.0), [142, 187, 255]);
        to.put(3, 25, &p);
        to.put(20, 6, &Pane::new(113, 10, [0; 3]));
        to.put_picture(3, 3, "ac_Blank16x16.bmp");
        Ok(())
    }
    fn marks(&self, _d: &Desk<'_>) -> Vec<Mark> {
        vec![]
    }
}
