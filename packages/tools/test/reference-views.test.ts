// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { encodePng } from '../../../tools/test/png';

const design = api.applyEdits(api.newDesign('spacecraft', 'Box'), [
  api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
]).design;

/** 200 x 100 white pixels, 100 ft wide. */
const white = encodePng(200, 100, new Uint8Array(200 * 100 * 3).fill(255));
const plane = (id: string, more: Partial<api.ReferencePlane> = {}): api.ReferencePlane => ({
  id, file: 'references/side.png', view: 'left', origin: [0, 0, 0], ...api.referenceFrame('left'),
  widthFt: 100, heightFt: 50, opacity: 1, locked: false, shown: true, ...more,
});

let root: string;
let s: Session;

beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'drydock-beside-'));
  mkdirSync(join(root, 'references'));
  writeFileSync(join(root, 'references', 'side.png'), white);
  const h = Math.SQRT1_2;
  const references = [plane('ref-1'), plane('ref-2', { view: null, u: [h, h, 0], v: [0, 0, 1] }), plane('ref-3', { shown: false })];
  const doc = new api.DesignDocument(design as never, { companion: { ...api.EMPTY_COMPANION, references } } as never);
  s = new Session(rootedFiles(root));
  s.attach(doc, join(root, 'Box.SoH'), { companionUnreadable: false });
  s.projectRoot = root;
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

const read = (input: unknown) => tools.find((t) => t.name === 'read_reference')!.handler(s, input);

describe('the ship beside a reference, and a place on them', () => {
  it('beside shows both at one scale', async () => {
    const r = await read({ id: 'ref-1', beside: true, size: 256 });
    const [wide, high] = api.pngSize(r.images![0]!.png);
    expect(wide).toBe(514);
    // Over the pictures a band with their titles.
    expect(high).toBeGreaterThan(256);
    // The camera sees 100 ft in 256 pixels.
    expect(r.text).toContain('1 ft is 2.56 pixels');
  });

  it('mark draws the place on every shown reference, or on the one named', async () => {
    expect((await read({ mark: [0, 0, 0] })).images).toHaveLength(2);
    expect((await read({ id: 'ref-3', mark: [0, 0, 0] })).images).toHaveLength(1);
  });

  it('a place outside a picture is said to be', async () => {
    expect((await read({ id: 'ref-1', mark: [0, 500, 0] })).text).toContain('outside the picture');
  });

  it('a chosen plane works as a side does', async () => {
    expect((await read({ id: 'ref-2', beside: true, size: 128 })).images).toHaveLength(1);
    expect((await read({ id: 'ref-2', mark: [1, 1, 0] })).text).toContain('chosen plane');
  });

  it('beside and mark together, and neither with no id, are refused', async () => {
    await expect(read({ id: 'ref-1', beside: true, mark: [0, 0, 0] })).rejects.toThrow('not both');
    await expect(read({})).rejects.toThrow('id is needed');
    await expect(read({ beside: true })).rejects.toThrow('id is needed');
  });
});
