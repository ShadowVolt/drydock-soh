// SPDX-License-Identifier: MIT
// `save` of the tools that draw the ship: it never writes over a picture that isn't its own.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { viewTools, tools } from '../src/index';
import { Session } from '../src/session';
import { ToolRefused } from '../src/tool';

const box = (lo: api.Vec3, hi: api.Vec3) => api.addPartOfType('Hull', { faces: api.box(lo, hi) });
const { design } = api.applyEdits(api.newDesign('spacecraft', 'Sample'), [box([-10, -20, -5], [10, 20, 5])]);

let root: string, s: Session;
const session = (): Session => {
  const made = new Session(rootedFiles(root));
  made.projectRoot = root;
  made.attach(new api.DesignDocument(design as never, { companion: api.EMPTY_COMPANION } as never), null, { companionUnreadable: false });
  return made;
};
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'drydock-save-'));
  s = session();
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

const save = (path: string, more: object = {}, name = 'render_view') => [...tools, ...viewTools].find((t) => t.name === name)!.handler(s, { size: 64, save: path, ...more });
const at = (path: string): Buffer => readFileSync(join(root, path));

describe('save', () => {
  it('writes a new file, and again over its own', async () => {
    await save('renders/a.png');
    const first = at('renders/a.png');
    await save('renders/../renders/a.png', { view: 'top' });
    expect(at('renders/a.png').equals(first)).toBe(false);
  });

  it("leaves a PNG alone that it didn't write", async () => {
    await save('mine.png');
    const drawing = at('mine.png');
    writeFileSync(join(root, 'drawing.png'), drawing);
    await expect(save('drawing.png', { view: 'top' })).rejects.toThrow(ToolRefused);
    await expect(save('drawing.png', { section: { x: 0 }, size: 256 })).rejects.toThrow(ToolRefused);
    await expect(save('drawing.png', { x: 0, size: 256 }, 'see_section')).rejects.toThrow(ToolRefused);
    expect(at('drawing.png').equals(drawing)).toBe(true);
    // Nor one that another session wrote.
    s = session();
    await expect(save('mine.png', { view: 'top' })).rejects.toThrow(ToolRefused);
    expect(at('mine.png').equals(drawing)).toBe(true);
  });

  it('leaves its own alone once somebody changed it', async () => {
    await save('a.png');
    writeFileSync(join(root, 'a.png'), 'painted over');
    await expect(save('a.png')).rejects.toThrow(ToolRefused);
    expect(at('a.png').toString()).toBe('painted over');
  });

  it('alone sends no picture back, and says what it wrote', async () => {
    for (const [name, more] of [['render_view', {}], ['render_view', { views: ['top', 'front'] }], ['see_section', { x: 0, size: 256 }], ['see_before_after', { view: 'top' }]] as const) {
      await s.edit('move', [api.transformParts([1], api.translation([0, 1, 0]))]);
      const path = `${name}-${Object.keys(more).join('')}.png`;
      const r = await save(path, { ...more, show: false }, name);
      expect(r.images, name).toBeUndefined();
      expect(r.text, name).toMatch(/Saved as .*\.png, \d+ x \d+ px; not shown here\.$/);
      expect(at(path).subarray(1, 4).toString(), name).toBe('PNG');
      expect((await save(path, more, name)).images, name).toHaveLength(1);
    }
  });

  it('says when it wrote over its own picture', async () => {
    expect((await save('a.png')).text).not.toContain('saved there before');
    expect((await save('a.png', { view: 'top' })).text).toMatch(/Saved as .*a\.png, over the picture saved there before\.$/);
    expect((await save('a.png', { show: false })).text).toMatch(/Saved as .*a\.png, over the picture saved there before, 64 x 64 px; not shown here\.$/);
  });

  it('leaves a picture out only where it is saved', async () => {
    const view = [...tools, ...viewTools].find((t) => t.name === 'render_view')!;
    await expect(view.handler(s, { show: false, size: 64 })).rejects.toThrow('render_view: show: false goes with save');
    expect((await save('b.png', { show: true })).images).toHaveLength(1);
  });

  it("puts nothing in the design's picture folders, new or not", async () => {
    mkdirSync(join(root, 'references'));
    for (const path of ['references/new.png', 'Textures/new.png', 'ship/references/new.png', 'renders/../references/new.png', join(root, 'textures', 'new.png')]) {
      await expect(save(path), path).rejects.toThrow(ToolRefused);
    }
    expect(() => at('references/new.png')).toThrow();
  });
});
