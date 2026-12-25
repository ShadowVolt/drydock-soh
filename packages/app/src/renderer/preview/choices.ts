// SPDX-License-Identifier: MIT
// What the user chooses about the world around the ship, the power, the view, their body and their keys. The body and the keys are the app's settings
// (Settings.previewBody with previewCharacter, previewKeys), and so is where the ship starts (playStart); the others are this tab's, kept from one Preview to the next and never saved. Each has a key, as the pointer is the walk's (hud.ts shows them).
// The starlight nobody chooses: it comes with the place in the galaxy (sky.ts).
import type { PreviewChoices, PreviewView, PreviewViews } from '@drydock-soh/core-rs';
import { PLAY_SETTINGS as SETTINGS } from '../../shared/play-start';

/** In space, as the game's designer shows a ship, and cold as the game makes one. */
export const FIRST_CHOICES: PreviewChoices = Object.freeze({ setting: 'space', powerOn: false, view: 'first', body: null, keys: 'classic', starlight: null });

/** The view one comes back to from above: the game's 1st Person View preference. */
export type PersonView = 'first' | 'third';

/**
 * `c` with one of them gone on to its next. `above` goes to the view from above and back to `person`; `view` changes between the two on
 * foot, and from above only goes back (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:10163-10171, :4785-4805).
 */
export function nextChoice(c: PreviewChoices, what: 'setting' | 'power' | 'view' | 'above', person: PersonView = 'first'): PreviewChoices {
  if (what === 'power') return { ...c, powerOn: !c.powerOn };
  if (what === 'above') return { ...c, view: c.view === 'above' ? person : 'above' };
  if (what === 'view') return { ...c, view: c.view === 'above' ? person : c.view === 'first' ? 'third' : 'first' };
  return { ...c, setting: SETTINGS[(SETTINGS.indexOf(c.setting) + 1) % SETTINGS.length]! };
}

export type ViewStep = 'nearer' | 'farther' | 'angleDown' | 'angleUp';

/**
 * The distances and angles after a key, for the view in use (audesignerview.cpp:10214-10313): half a foot in 0 to 10 and 1 to 20, a degree in 0 to 45
 * and 0 to 60, and from above half or double the height, round at the ends of 75 to 2,400. From above there is no angle.
 */
export function viewsAfter(views: PreviewViews, view: PreviewView, step: ViewStep): PreviewViews {
  let [firstFt, firstDeg, thirdFt, thirdDeg, above] = views;
  const by = step === 'nearer' || step === 'angleDown' ? -1 : 1;
  const angle = step === 'angleDown' || step === 'angleUp';
  const held = (x: number, lo: number, hi: number): number => Math.min(hi, Math.max(lo, x));
  if (view === 'above') {
    if (!angle) above = by < 0 ? (above / 2 < 75 ? 2400 : above / 2) : above * 2 > 2400 ? 75 : above * 2;
  } else if (view === 'first') {
    if (angle) firstDeg = held(firstDeg + by, 0, 45);
    else firstFt = held(firstFt + by * 0.5, 0, 10);
  } else if (angle) thirdDeg = held(thirdDeg + by, 0, 60);
  else thirdFt = held(thirdFt + by * 0.5, 1, 20);
  return [firstFt, firstDeg, thirdFt, thirdDeg, above];
}
