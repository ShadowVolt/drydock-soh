// SPDX-License-Identifier: MIT
// What Test Ship Fit says when there is nowhere for the craft to rest: no ship and no mark are in the view then.
import { describe, expect, it } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { bayPrompt, bayWords } from '../src/renderer/interior/ship-in-room';
import { TEXT } from '../src/shared/text';

const fit = (rest: api.Mat4 | null): api.BayFit => ({
  game: { joins: false, rests: false, moors: null, why: ['no-floor'], pivotFt: null },
  hull: { clear: false, tightestFt: 0, at: null, hits: [], alongFt: null },
  size: [10, 20, 5], rest, way: null, door: null, launchers: [], tried: 12,
});
const length = (ft: number): string => `${ft} ft`;

describe('Test Ship Fit with nowhere to rest', () => {
  it('says so, and speaks of no mark in the view and no ship to drag', () => {
    const t = TEXT.interior.bay;
    const said = bayWords(fit(null), length);
    expect(said[0]).toBe(t.noPlace);
    expect(said).not.toContain(t.fitsNot(t.touchesAtRest));
    expect(bayPrompt(true, fit(null), false)).toBe(t.noPlace);
  });

  it('asks for a drag only where there is a ship to drag', () => {
    const t = TEXT.interior.bay;
    const there = fit([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4);
    expect(bayPrompt(true, there, false)).toBe(t.drag);
    expect(bayPrompt(true, null, true)).toBe(t.working);
    expect(bayPrompt(false, null, false)).toBe(t.prompt);
  });
});

describe('Test Ship Fit where no place takes the whole ship', () => {
  it('says the game and the whole ship apart, the reason after the count of places', () => {
    const t = TEXT.interior.bay;
    const at = fit([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4);
    expect(bayWords(at, length)[1]).toBe(t.noneOf(12, t.touchesAtRest));
    expect(bayWords({ ...at, tried: 1 }, length)[1]).toBe(t.fitsNot(t.touchesAtRest));
  });
});
