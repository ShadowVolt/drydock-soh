// SPDX-License-Identifier: MIT
// Pack's preview (Surface A Task 5): what Pack would do, in words, before anything changes.
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { packLines } from '../src/renderer/surface/pack-preview';

describe("Pack's preview", () => {
  it('the plan lists sheets, reductions with their error, and freed slots', () => {
    const names = new Map([['tex-2', 'Deck sign'], ['tex-4', 'Door plate'], ['tex-5', 'Display']]);
    const plan = {
      sheets: [{ slot: 10, png: new Uint8Array(0), pieces: [{ id: 'tex-2', rect: [0, 0, 128, 32] as [number, number, number, number] }, { id: 'tex-4', rect: [0, 32, 64, 32] as [number, number, number, number] }] }],
      reductions: [{ ids: ['tex-2', 'tex-4'], error: { worst: 6, mean: 0.4 } }],
      apart: [{ ids: ['tex-5'], why: 'sharing its colors would show' }],
      freed: [4, 6],
    };
    expect(packLines(plan, names)).toEqual([
      TEXT.surface.packPlan.sheet(10, 2),
      TEXT.surface.packPlan.reduction('Deck sign, Door plate', 6),
      TEXT.surface.packPlan.apart('Display', 'sharing its colors would show'),
      TEXT.surface.packPlan.freed('4, 6'),
    ]);
    expect(packLines({ sheets: [], reductions: [], apart: [], freed: [] }, names)).toEqual([TEXT.surface.packPlan.nothingFreed]);
  });
});
