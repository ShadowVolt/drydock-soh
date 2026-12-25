// SPDX-License-Identifier: MIT AND LicenseRef-Shores-of-Hazeron
// Portions ported from Shores of Hazeron, © Hazeron Freehold LLC, Shores of Hazeron License (see NOTICE).
//! A command seat: a fixed picture and six keys (OpenShoresMain@063e763 src/lib/atom/parts/dpstationempty.cpp:161-421). There is no area to click.

use super::hits::{Area, Hit};
use super::marks::Mark;
use super::{Desk, Panel};
use crate::checks::report::live;
use crate::format::errors::SohError;
use crate::format::part_types::CAMERA;
use crate::format::parts::PartId;
use crate::render::pane::Screen;

/// Its controls, by the game's names (CI_...).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    HeadlightOnOff,
    CloseHullDoors,
    DoorRemote,
    RemoteCameraOnOff,
    RemoteCameraNext,
    RemoteCameraPrevious,
}

/// The seat of one station.
#[derive(Clone, PartialEq, Debug)]
pub struct Command {
    /// The remote camera chosen, and whether it is looked through (`Panels::camera`).
    chosen: Option<PartId>,
    looks: bool,
}

impl Panel for Command {
    type Press = Press;
    const BASE: &'static str = "txCnCConsole.bmp";

    fn new(_d: &Desk<'_>) -> Command {
        Command { chosen: None, looks: false }
    }
    fn areas(&self) -> Vec<&'static [Area<Press>]> {
        vec![]
    }
    fn keys() -> &'static [(&'static str, Press)] {
        // dpstationempty.cpp:25-57.
        &[
            ("headlight", Press::HeadlightOnOff),
            ("closeHullDoors", Press::CloseHullDoors),
            ("hullDoor", Press::DoorRemote),
            ("camera", Press::RemoteCameraOnOff),
            ("cameraNext", Press::RemoteCameraNext),
            ("cameraBefore", Press::RemoteCameraPrevious),
        ]
    }
    fn press(&mut self, d: &mut Desk<'_>, hit: Hit<Press>) -> Result<(), SohError> {
        if d.ship.power.is_new {
            return Ok(());
        }
        match hit.does {
            Press::HeadlightOnOff => d.ship.works.lights.head = !d.ship.works.lights.head,
            Press::CloseHullDoors => d.ship.close_hull_doors(),
            // The hull door of the nearest ship within 1,500 ft that isn't an enemy's. There is none here: the one ship outside is a target.
            Press::DoorRemote => {}
            Press::RemoteCameraOnOff if self.looks => self.looks = false,
            Press::RemoteCameraOnOff => {
                self.chosen = self.chosen.or_else(|| next(&cameras(d), None));
                self.looks = self.chosen.is_some();
            }
            // Either can be chosen before it is turned on.
            Press::RemoteCameraNext => self.chosen = next(&cameras(d), self.chosen).or(self.chosen),
            Press::RemoteCameraPrevious => self.chosen = before(&cameras(d), self.chosen).or(self.chosen),
        }
        Ok(())
    }

    /// Nothing on it changes.
    fn paint(&mut self, _d: &Desk<'_>, _to: &mut Screen) -> Result<(), SohError> {
        Ok(())
    }
    fn marks(&self, d: &Desk<'_>) -> Vec<Mark> {
        super::marks::lock(d)
    }
    fn camera(&self) -> Option<PartId> {
        self.chosen.filter(|_| self.looks)
    }
    /// Which camera it was is kept (dpstationempty.cpp:370, :399).
    fn left(&mut self) {
        self.looks = false;
    }
}

/// The cameras of the ship, by part id.
fn cameras(d: &Desk<'_>) -> Vec<PartId> {
    let mut all: Vec<PartId> = live(d.design).filter(|p| p.ty == CAMERA).map(|p| p.id).collect();
    all.sort();
    all
}

/// RemoteCameraNext, RemoteCameraPrevious (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8980-9016): round and round; from none, or one that isn't there, the first and the last.
fn next(all: &[PartId], from: Option<PartId>) -> Option<PartId> {
    let at = all.iter().position(|c| Some(*c) == from);
    at.and_then(|i| all.get(i + 1)).or(all.first()).copied()
}
fn before(all: &[PartId], from: Option<PartId>) -> Option<PartId> {
    let at = all.iter().position(|c| Some(*c) == from);
    at.and_then(|i| i.checked_sub(1)).and_then(|i| all.get(i)).or(all.last()).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cameras_go_round() {
        let all = [3, 7, 9].map(PartId);
        assert_eq!([None, Some(PartId(3)), Some(PartId(9)), Some(PartId(4))].map(|c| next(&all, c)), [3, 7, 3, 3].map(|i| Some(PartId(i))));
        assert_eq!([None, Some(PartId(3)), Some(PartId(9)), Some(PartId(4))].map(|c| before(&all, c)), [9, 9, 7, 9].map(|i| Some(PartId(i))));
        assert_eq!([next(&[], None), before(&[], None)], [None, None]);
    }
}
