// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** How the ship is drawn: as the designer's Preview shows it, as its plain edit view does, under way in the game, or as 'form': one gray, light that goes with the eye, dark lines at bends (the app's Form look, but lit so that no face goes dark in a still picture). */
export type Look = 'preview' | 'edit' | 'flight' | 'form';
