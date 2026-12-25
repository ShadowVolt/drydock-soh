// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! What the user wants in a tick, with no key in it: the page turns keys into this (renderer/preview/wishes.ts), a recorded walk holds
//! it, and Claude writes it. `Will` is what is made of it, and lasts from tick to tick.

use crate::companion::Text;
use crate::format::parts::PartId;

named! {
    /// Which of the game's two sets of keys is in use (DiControlInputArray::Preset, OpenShoresMain@063e763 src/lib/atom/controls/dicontrolinput.cpp:1328-1334). No key is named in the core,
    /// but a rule of the game asks for it: whether up and down count on a floor (`player::hear`).
    pub enum KeySet {
        Classic = "classic",
        Modern = "modern",
    }
}

/// One tick's wish. `Default` is hands off.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Wish {
    /// Held while they are down. Both of a pair: the later one the game reads wins: back, right and down (`player::hear`).
    pub held: Held,
    /// How far the view is to turn, in the game's own unit, 1/300 of a degree (m_byRotSpeedZ and X): right and up are positive. What is over the
    /// tick's limit is kept for the next ones, until a new one takes its place: it isn't added (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:6779-6825). 0 is no new one.
    /// 100 degrees at most.
    pub turn: i32,
    pub look: i32,
    /// Done once. The game reads its controls in an order of its own, whichever key came first, and so does `player::hear`.
    pub does: Vec<Does>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Held {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub run: bool,
    /// The two apart, as Modern has them (CI_Brake and CI_Jump, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:5486-5511;
    /// the keys :367-402). A held jump jumps again as soon as it may.
    pub brake: bool,
    pub jump: bool,
    /// Classic's Space (CI_BrakeOrJump, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:5458-5482): a jump where there is gravity and one can jump, else the brake.
    pub brake_or_jump: bool,
    /// Crouched as long as it is held: with it up the game's own view stands a crouched person up again, or tries to at every tick while there is no
    /// room (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:5920-5950). Modern's C holds `down` beside it.
    pub crouch: bool,
    /// Turns one who is adrift level with the ship, while held (`player::level`).
    pub level: bool,
}

impl Held {
    /// The keys as one number, which is how the page and a recorded walk give them: bit 0 forward, then back, left, right, up, down, run, brake, jump,
    /// crouch, brake or jump as bit 10, and level as bit 11. Higher bits mean nothing.
    pub fn of_bits(bits: u32) -> Held {
        let on = |k: u32| bits >> k & 1 == 1;
        Held { forward: on(0), back: on(1), left: on(2), right: on(3), up: on(4), down: on(5), run: on(6), brake: on(7), jump: on(8), crouch: on(9), brake_or_jump: on(10), level: on(11) }
    }

    pub fn bits(&self) -> u32 {
        [self.forward, self.back, self.left, self.right, self.up, self.down, self.run, self.brake, self.jump, self.crouch, self.brake_or_jump, self.level]
            .iter()
            .enumerate()
            .fold(0, |all, (k, on)| all | (*on as u32) << k)
    }
}

/// What a press does.
#[derive(Clone, PartialEq, Debug)]
pub enum Does {
    /// E: lets go of a ladder; else works the door looked at; else a station in reach (`Said::StationNotYet`); else takes hold of a ladder.
    Use,
    ProneOrStand,
    SitOrStand,
    /// Auto-run (CI_MoveForwardContinuously).
    KeepGoing,
    Door(PartId),
    Lock(PartId),
    Lift { lift: PartId, stop: Text },
    /// The switch of the room they are in: one step brighter or darker (CI_RoomLightsBrighter, CI_RoomLightsDarker).
    Lights { brighter: bool },
    SuitLight,
    /// All landing gear up or down: the helm's control, which has no key for one who walks (CI_GearUpDown, OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:300, :1623-1638).
    Gear,
}

/// m_uiActions and what goes with it (DaPerson).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Will {
    pub forward: bool,
    pub back: bool,
    pub left: bool,
    pub right: bool,
    pub up: bool,
    pub down: bool,
    pub run: bool,
    pub brake: bool,
    /// ACT_Continuous.
    pub keep_going: bool,
    /// m_byRotSpeedZ and X: what is left to turn, 1/300 degree.
    pub turn: i32,
    pub look: i32,
    /// m_PowerMove, 0 to 15, and its ceiling, m_PowerMoveMax: one more a tick while moving.
    pub power: u8,
    pub power_max: u8,
    /// m_PowerJump, 0 to 15.
    pub jump_power: u8,
}

impl Default for Will {
    fn default() -> Will {
        // The two ceilings are full, as a person's are until they turn them down.
        Will { forward: false, back: false, left: false, right: false, up: false, down: false, run: false, brake: false, keep_going: false, turn: 0, look: 0, power: 0, power_max: 15, jump_power: 15 }
    }
}

impl Will {
    /// ACT_MoveMask.
    pub fn moves(&self) -> bool {
        self.forward || self.back || self.left || self.right || self.up || self.down
    }
}
