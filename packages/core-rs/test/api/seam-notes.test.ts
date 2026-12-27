// SPDX-License-Identifier: MIT
// The four shape notes about seams and shading (rust/src/checks/seam_lines.rs) say nothing of the designs in the repository, which are sound.
// What they do tell is tested beside the code, on plain shapes.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import * as api from '../../src/api/index';

const DESIGNS = [
  '../../assets/furniture/Furniture.SoH',
  '../fixtures/older-release/pack/Ship.SoH',
  '../fixtures/older-release/swap/Ship.SoH',
  '../../../tools/test/fixtures/kit-library.SoH',
];
const SEAM_NOTES = ['ragged-seam', 'thin-wedges', 'flat-bands', 'light-breaks'];

describe('the notes about seams and shading', () => {
  it.each(DESIGNS)('%s gets none', (path) => {
    const design = api.loadDesign(new Uint8Array(readFileSync(new URL(path, import.meta.url))));
    expect(api.shapeNotes(design).filter((n) => SEAM_NOTES.includes(n.id))).toEqual([]);
  });
});
