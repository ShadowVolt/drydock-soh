// SPDX-License-Identifier: MIT
//! Several edits as one step, each seeing the one before it: what an edit of sheets is made of (a list changed, faces laid, a sheet
//! committed). For edits that move no hull.

use crate::companion::surface::surface_of;
use crate::companion::SurfaceEntry;
use crate::format::errors::SohError;
use crate::model::edit::{run, Cx, Edit, Made, Op, State};
use crate::model::change::{merge_changes, ChangeEvent};
use crate::texture::surface_state::with_entry;
use std::sync::Arc;

pub struct Steps {
    state: State,
    told: ChangeEvent,
}

impl Steps {
    pub fn begin(before: &State) -> Steps {
        Steps { state: before.clone(), told: ChangeEvent::nothing() }
    }

    /// The design and companion as the steps so far left them.
    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn entry(&self) -> Result<Arc<SurfaceEntry>, SohError> {
        surface_of(self.state.design(), self.state.companion())
    }

    /// The texture list as `entry`.
    pub fn set_entry(&mut self, entry: &Arc<SurfaceEntry>) {
        self.state = State::new(self.state.design().clone(), with_entry(self.state.companion(), entry));
    }

    /// Another edit's op (SetFinish, ApplyTexture, CommitTexture, ...), with all the runner does for one.
    pub fn run(&mut self, op: Arc<dyn Op>) -> Result<(), SohError> {
        // One that wants room in the palette gets it here already, on what the steps before it left.
        let done = run(&Edit::internal(op), &self.state, &mut Cx::default())?;
        self.told = merge_changes(&self.told, &done.told);
        self.state = done.state;
        Ok(())
    }

    pub fn note(&mut self, text: impl Into<String>) {
        self.told.notes.push(text.into());
    }

    /// What the op's `run` gives.
    pub fn finish<'a>(self) -> Made<'a> {
        let companion = self.state.companion().clone();
        Made::new(self.state.design().clone(), self.told).recording(move |_, _| Ok(companion))
    }
}
