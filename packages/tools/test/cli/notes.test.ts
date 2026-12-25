// SPDX-License-Identifier: MIT
// `soh render` prints what the picture can't show as the game does: every note, each once, for one view or a contact sheet.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { main } from '../../src/cli/soh';

const dir = mkdtempSync(join(tmpdir(), 'soh-notes-'));
afterEach(() => {
  vi.restoreAllMocks();
});
/** A box on slot 6, whose image doesn't decode, with slot 0 a texture only the current client has. */
function file(slot0: number): string {
  let d = api.newDesign('spacecraft', 'Notes');
  d = api.applyEdit(d, api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [8, 8, 8]) })).design;
  d = api.applyEdits(d, [api.setFaceAttributes(1, 'all', { texIndex: 6 }), api.setFaceAttributes(1, [0], { texIndex: 0 })]).design;
  const image = api.generateTexture('stripes', { colours: [[255, 0, 0], [0, 0, 0]] }).png;
  d = api.applyEdits(d, [api.setPaletteSlot(6, { texLibId: 0, image, imageName: 'x' }), api.setPaletteSlot(0, { texLibId: slot0, image: null, imageName: null })]).design;
  // An edit takes no broken picture, so it is broken where the design's bytes hold it: no such color type.
  const headRest = d.headRest.slice();
  headRest[Buffer.from(headRest.buffer).indexOf(image) + 25] = 7;
  const p = join(dir, 'notes.SoH');
  writeFileSync(p, api.saveDesign({ ...d, headRest }));
  return p;
}
const run = (args: string[]): { out: string[]; code: number } => {
  const out: string[] = [];
  vi.spyOn(console, 'log').mockImplementation((x: unknown) => void out.push(String(x)));
  return { out, code: main(['render', ...args]) };
};

describe('soh render', () => {
  for (const [what, view] of [['one view', 'three-quarter'], ['a contact sheet', 'three-quarter,top,left']] as const) {
    it(`${what}: every note the render gives, each once`, () => {
      // Slot 0's texture is drawn from the bundled image, so nothing is said of it.
      const p = file(125), png = join(dir, 'a.png');
      const { out, code } = run([p, png, '--view', view, '--size', '128', '--no-labels']);
      expect(code).toBe(0);
      const notes = out.filter((x) => x.startsWith('note: '));
      expect(notes.filter((x) => /palette slot 6 can't be decoded/.test(x))).toHaveLength(1);
      expect(notes.filter((x) => /slot 0|125|stand-in/.test(x))).toEqual([]);
      expect(new Set(notes).size).toBe(notes.length);
      expect(out.some((x) => x.startsWith('wrote '))).toBe(true);
    });
  }
  it('nothing to say is nothing printed', () => {
    const d = api.applyEdit(api.newDesign('spacecraft', 'Quiet'), api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [8, 8, 8]) })).design;
    const p = join(dir, 'quiet.SoH');
    writeFileSync(p, api.saveDesign(d));
    const { out } = run([p, join(dir, 'q.png'), '--size', '64']);
    const own = api.renderWithNotes(d, { size: 64 }).notes;
    expect(out.filter((x) => x.startsWith('note: '))).toEqual(own.map((x) => `note: ${x}`));
    rmSync(dir, { recursive: true, force: true });
  });
});
