// SPDX-License-Identifier: MIT
// Play's start: what is kept of it, where one stands beside a ship, and what is said where one choice undoes another.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { qualityTyped, startNotes } from '../src/renderer/play/choices-panel';
import { besideShip, StartChoices } from '../src/renderer/play/start';
import { DEFAULT_PLAY_START, playStartOf, type PlayStart } from '../src/shared/play-start';
import { TEXT } from '../src/shared/text';

describe("Play's start", () => {
  it('a saved one that lacks something, or has it wrong, has the default there', () => {
    expect(playStartOf({ setting: 'water', stands: 'view' })).toEqual({ setting: 'water', stands: 'view' });
    expect(playStartOf({ setting: 'moon', stands: 'outside' })).toEqual({ setting: DEFAULT_PLAY_START.setting, stands: 'outside' });
    expect(playStartOf(null)).toEqual(DEFAULT_PLAY_START);
  });

  it('a choice counts at once, before the setting has come back, and another window\'s choice after it does too', () => {
    let saved: PlayStart = DEFAULT_PLAY_START;
    const sent: PlayStart[] = [];
    const c = new StartChoices(() => saved, (s) => void sent.push(s));
    c.set({ setting: 'ground' });
    c.set({ stands: 'outside' });
    c.set({ stands: 'outside' });
    expect(c.now).toEqual({ setting: 'ground', stands: 'outside' });
    expect(sent).toHaveLength(2);
    saved = { setting: 'air', stands: 'aboard' };
    expect(c.now).toEqual(saved);
  });

  it('beside the ship: past its side on the way the view looks from, facing it, and under it on the ground', () => {
    const box = { min: [-10, -40, -5], max: [10, 40, 15] } as const;
    const from = besideShip(box, [1, 0, -1], false);
    expect(from.eye).toEqual([-10 - 20 - 40, 0, 5]);
    expect(from.toward).toEqual([1, 0, 0]);
    expect(besideShip(box, [1, 0, 0], true).eye[2]).toBe(1);
    // Straight down there is no side: ahead of the bow, looking back at it.
    const above = besideShip(box, [0, 0, -1], false);
    expect(above.eye[1]).toBeGreaterThan(40);
    expect(above.toward).toEqual([0, -1, 0]);
  });

  it('the choices are wide enough for the longest thing an enemy does, beside the longest label', () => {
    const css = readFileSync(fileURLToPath(new URL('../index.html', import.meta.url)), 'utf8');
    const px = (rule: RegExp): number => Number(rule.exec(css)?.[1] ?? Number.NaN);
    const panel = px(/\.play-choices \{[^}]*\bwidth: (\d+)px/);
    const list = px(/\.play-choices select \{[^}]*\bwidth: (\d+)px/);
    // Measured in the app's font: "Attacks, breaks off when hurt" with the list's arrow 200 px, "Quality of your parts" 116 px.
    expect(list).toBeGreaterThanOrEqual(200);
    // Less the panel's padding and border (26 px) and the gap in a row (8 px).
    expect(panel - 26 - 8 - list).toBeGreaterThanOrEqual(116);
  });

  it('says which choice has no effect, and reads a quality from 1 to 255', () => {
    const t = TEXT.play.choices;
    expect(startNotes('air', 'outside', null)).toEqual([t.noStandInAir]);
    expect(startNotes('air', 'aboard', null)).toEqual([]);
    expect(startNotes('air', 'outside', { behaves: 'attacks' })).toEqual([t.openSpace, t.ready]);
    expect(startNotes('ground', 'outside', { behaves: 'standsStill' })).toEqual([t.ready]);
    expect(['1', '255', '0', '256', '1.5', ''].map(qualityTyped)).toEqual([1, 255, null, null, null, null]);
  });
});
