// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** How the ship is drawn: as the designer's Preview shows it, as its plain edit view does, under way in the game, or as the app's Form look: one gray, light that goes with the eye, dark lines at bends. */
export type Look = 'preview' | 'edit' | 'flight' | 'form';
