// SPDX-License-Identifier: MIT
// What the mask form holds, and the mask it stands for: nothing a layer has is lost by opening the form.
import { describe, expect, it } from 'vitest';
import type { LayerMask } from '@drydock-soh/core/api';
import { draftFault, draftOf, maskOf, newDraft, newRule } from '../src/renderer/surface/paint/mask-rules';

const face = { part: 3, at: [[0, 0, 0], [1, 0, 0], [0, 1, 0]] as [number, number, number][] };

describe('a mask through the form', () => {
  it('comes out as it went in', () => {
    const masks: LayerMask[] = [
      { faces: [face] },
      {
        rules: [
          { kind: 'outer-edge', how: 'both', within: 0.3, fade: 0.1, sharper: 40 },
          { kind: 'height', how: 'not', to: 2, over: 'floor', fade: 0 },
          { kind: 'facing', how: 'either', toward: [0.5, 0.5, 0], within: 45, fade: 10 },
          { kind: 'facing', how: 'either', toward: [0, 1, 0], within: 45, fade: 10 },
          { kind: 'faces', how: 'both' },
        ],
        noise: { size: 0.4, amount: 0.7, seed: 9 },
        faces: [face],
      },
    ];
    for (const m of masks) expect(maskOf(draftOf(m))).toEqual(m);
  });

  it('says what is missing', () => {
    const rule = (over: object) => ({ ...newDraft(), rules: [{ ...newRule('height'), ...over }] });
    expect(draftFault(newDraft())).toBeNull();
    expect(draftFault(rule({ from: null, to: null }))).toBe('noHeight');
    expect(draftFault(rule({ from: 2, to: 1 }))).toBe('upsideDown');
    expect(draftFault(rule({ kind: 'faces' }))).toBe('noFaces');
  });
});
