// SPDX-License-Identifier: MIT
// Paint layers through Claude's own file tools, without the app (Surface C Task 5): save_design writes them by the same
// rule as the app, open_design reads them back, and render_view shows the sheet a save would write.
import { createHash } from 'node:crypto';
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles, type FileAccess } from '../src/files';
import { Session } from '../src/session';
import { tools, viewTools } from '../src/index';
import type { ToolResult } from '../src/tool';
import { putInside, textInside } from './helpers/inside';
import { rooted } from './helpers/rooted';

/** A 64 x 64 picture of eight flat colors in blocks, other ones for another kind or seed. */
const png = (kind: 'grating' | 'panels', seed = 1): Uint8Array => {
  const t = new Uint8Array(64 * 64 * 4);
  const k = seed * 37 + (kind === 'panels' ? 90 : 0);
  for (let i = 0; i < 64 * 64; i++) {
    const c = (Math.floor((i % 64) / 16) + Math.floor(i / 64 / 16)) % 8;
    t.set([(k + c * 29) % 256, (k * 3 + c * 11) % 256, (200 + c * 7) % 256, 255], i * 4);
  }
  return api.layerPng({ w: 64, h: 64, tiles: [t] });
};

let root: string;
let s: Session;
let files: FileAccess;
const at = (f: string): string => join(root, f);
const open = (): Session => new Session((files = rootedFiles(root)));
const call = async (name: string, args: Record<string, unknown> = {}, on: Session = s): Promise<ToolResult> => {
  const t = [...tools, ...viewTools].find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(on, args);
};
/** The painted texture of the open design, its layers by name, and their files. */
const list = (on: Session = s) => on.doc!.companion.surface!;
const painted = (on: Session = s) => list(on).textures.find((t) => 'stack' in t.source)!;
const layers = (on: Session = s) => Object.values(list(on).stacks!)[0]!.layers;
const sheet = (on: Session = s): Uint8Array => on.doc!.design.palette[painted(on).place!.slot]!.image!;
const paint = (image: Uint8Array, layer = 1, on: Session = s): Promise<ToolResult> => on.edit('Paint', [api.setLayerImage(painted(on).id, layers(on)[layer]!.id, image)]);
/** The layers as they look: their files aside, which a save may rename. */
const look = (on: Session): unknown => layers(on).map((l) => [l.name, l.kind, l.opacity, l.blend, api.layerPng(list(on).pixels![l.file!]!)]);

beforeEach(async () => {
  root = mkdtempSync(join(tmpdir(), 'drydock-paint-save-'));
  writeFileSync(at('plate.png'), png('grating'));
  s = open();
  await call('new_design', { name: 'Ship' });
  await s.edit('Hull', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) })]);
  const id = s.doc!.design.parts.at(-1)!.id;
  await s.edit('Texture', [api.applyTexture([{ part: id }] as never, { png: png('grating'), file: 'textures/plate.png', name: 'Plate' } as never)]);
  mkdirSync(at('textures'));
  writeFileSync(at('textures/plate.png'), png('grating'));
  await s.edit('Layers', [api.startStack(list().textures.at(-1)!.id)]);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

/** The companion in a ship's file less what only a save writes down: which picture each slot held (companion/shown.rs). */
const lessShown = (text: string): string => {
  expect(text).toMatch(/\n {4}"shown": \{/);
  return text.replace(/\n {4}"shown": \{[^}]*\},/, '');
};

describe('paint layers and the file tools', () => {
  it('open, paint, save and open again gives the same layers and look', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    const b = open();
    expect((await call('open_design', { path: 'Ship.SoH' }, b)).warnings ?? []).toEqual([]);
    expect(b.unsaved).toBe(false);
    await paint(png('panels'), 1, b);
    expect(b.unsaved).toBe(true);
    const r = await call('save_design', {}, b);
    expect(b.unsaved).toBe(false);
    expect(r.text).toContain(`Saved "Ship" to ${at('Ship.SoH')}`);
    expect(api.hasUncommitted(b.doc!.design, b.doc!.companion as never)).toBe(false);
    const c = open();
    await call('open_design', { path: 'Ship.SoH' }, c);
    expect(look(c)).toEqual(look(b));
    expect(sheet(c)).toEqual(sheet(b));
    expect(api.hasUncommitted(c.doc!.design, c.doc!.companion as never)).toBe(false);
    // The same two files, the second replaced in place, and the source picture untouched.
    expect(readdirSync(at('textures')).sort()).toEqual(['Plate-layer-1.png', 'Plate-layer-2.png', 'plate.png']);
    expect(new Uint8Array(readFileSync(at('textures/plate.png')))).toEqual(png('grating'));
  });

  it('a save with nothing painted since writes no layer; one that commits makes no undo step', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    await paint(png('panels'));
    const label = s.doc!.undoLabel;
    await call('save_design');
    expect(s.doc!.undoLabel).toBe(label);
    const seen: string[] = [];
    const spy = new Session({ ...files, storeLayers: (d, l, o) => (seen.push(...l.map((x) => x.file)), files.storeLayers(d, l, o)) });
    await call('open_design', { path: 'Ship.SoH' }, spy);
    await call('save_design', {}, spy);
    expect(seen).toEqual([]);
  });

  it('a layer file edited elsewhere stays, and the layer goes into a new one the design then names', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    const other = png('panels', 7);
    writeFileSync(at('textures/Plate-layer-2.png'), other);
    await paint(png('panels'));
    const r = await call('save_design');
    expect(rooted(r.text, root)).toContain('<root>/textures/Plate-layer-2 2.png');
    expect(new Uint8Array(readFileSync(at('textures/Plate-layer-2.png')))).toEqual(other);
    expect(layers()[1]!.file).toBe('textures/Plate-layer-2 2.png');
    const b = open();
    await call('open_design', { path: 'Ship.SoH' }, b);
    expect(look(b)).toEqual(look(s));
  });

  it('opened, a file changed or missing is said, and the rest of the design opens', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    writeFileSync(at('textures/Plate-layer-1.png'), png('panels'));
    rmSync(at('textures/Plate-layer-2.png'));
    const b = open();
    const said = ((await call('open_design', { path: 'Ship.SoH' }, b)).warnings ?? []).join(' ');
    expect(said).toContain("textures/Plate-layer-1.png doesn't match the design's record");
    expect(said).toContain("textures/Plate-layer-2.png isn't in the textures folder");
    // A save says once which sheet stays as it was, and why; not again.
    expect((await call('save_design', {}, b)).text).toContain('Plate');
    expect((await call('save_design', {}, b)).text).not.toContain('last committed sheet');
  });

  it('saved to another folder, every layer goes along, one not changed since too; the old folder stays as it was', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    await paint(png('panels'));
    const before = new Uint8Array(readFileSync(at('textures/Plate-layer-2.png')));
    mkdirSync(at('b/textures'), { recursive: true });
    writeFileSync(at('b/textures/Plate-layer-1.png'), png('panels', 9)); // someone else's file of that name
    await call('save_design', { path: 'b/Copy.SoH' });
    expect(new Uint8Array(readFileSync(at('textures/Plate-layer-2.png')))).toEqual(before);
    expect(new Uint8Array(readFileSync(at('b/textures/Plate-layer-1.png')))).toEqual(png('panels', 9));
    const b = open();
    expect((await call('open_design', { path: 'b/Copy.SoH' }, b)).warnings ?? []).toEqual([]);
    expect(look(b)).toEqual(look(s));
  });

  it('two designs in one folder that name the same layer files never overwrite each other', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    await call('save_design', { path: 'Ship 2.SoH' });
    await paint(png('panels'));
    await call('save_design');
    const b = open();
    expect((await call('open_design', { path: 'Ship.SoH' }, b)).warnings ?? []).toEqual([]);
    expect(look(b)).not.toEqual(look(s));
    const c = open();
    expect((await call('open_design', { path: 'Ship 2.SoH' }, c)).warnings ?? []).toEqual([]);
    expect(look(c)).toEqual(look(s));
  });

  it.each(['before', 'after'])("saved to a second name, painted %s it: the first design's layer file stays though its companion isn't read", async (when) => {
    await call('save_design', { path: 'Ship.SoH' });
    const file = layers()[1]!.file!, was = readFileSync(at(file)), shown = look(s);
    // No time for the look at the other companions.
    const real = files;
    Object.assign(s, { files: { ...real, storeLayers: (d: string, l: never, o: object) => real.storeLayers(d, l, { ...o, checkMs: 0 } as never) } });
    if (when === 'before') await paint(png('panels', 5));
    await call('save_design', { path: 'Variation.SoH' });
    if (when === 'after') {
      await paint(png('panels', 5));
      await call('save_design');
    }
    expect(readFileSync(at(file))).toEqual(was);
    // The new file is this design's own: one more save adds none.
    const there = readdirSync(at('textures'));
    await paint(png('panels', 6));
    await call('save_design', { path: at('Variation.SoH') });
    expect(readdirSync(at('textures'))).toEqual(there);
    const b = open();
    expect((await call('open_design', { path: 'Ship.SoH' }, b)).warnings ?? []).toEqual([]);
    expect(look(b)).toEqual(shown);
  });

  it('saved to another folder, the source images an undo brings back go along, under a free name', async () => {
    const part = s.doc!.design.parts.at(-1)!.id;
    const source = (): string => (list().textures.at(-1)!.source as { file: string }).file;
    writeFileSync(at('textures/p1.png'), png('panels', 1));
    await s.edit('Texture', [api.applyTexture([{ part }] as never, { png: png('panels', 1), file: 'textures/p1.png', name: 'P' } as never)]);
    await call('save_design', { path: 'Ship.SoH' });
    writeFileSync(at('textures/p2.png'), png('panels', 2));
    await s.edit('Replace', [api.replaceTextureImage(list().textures.at(-1)!.id, png('panels', 2), { file: 'textures/p2.png' })]);
    expect(source()).toBe('textures/p2.png');
    mkdirSync(at('b/textures'), { recursive: true });
    writeFileSync(at('b/textures/p1.png'), png('grating', 9));
    const r = await call('save_design', { path: 'b/Copy.SoH' });
    expect(rooted(r.text, root)).toContain('<root>/textures/p1.png is now <root>/b/textures/p1 2.png');
    expect(new Uint8Array(readFileSync(at('b/textures/p1.png')))).toEqual(png('grating', 9));
    await call('undo');
    expect(source()).toBe('textures/p1 2.png');
    expect(new Uint8Array(readFileSync(join(root, 'b', source())))).toEqual(png('panels', 1));
  });

  it("layers that can't be written stay unsaved and are named; a design that can't be written leaves them as they were", async () => {
    await call('save_design', { path: 'Ship.SoH' });
    await paint(png('panels'));
    const disk = new Uint8Array(readFileSync(at('textures/Plate-layer-2.png')));
    const real = files;
    const refuse = (o: Partial<FileAccess>): void => void Object.assign(s, { files: { ...real, ...o } });
    refuse({ storeLayers: async (_d, l) => ({ layers: l.map((x) => ({ file: x.file, failed: 'ENOSPC' })), created: [], undo: async () => [], done: async () => undefined }) });
    const r = await call('save_design');
    expect(rooted(r.text, root)).toContain('<root>/textures/Plate-layer-2.png');
    expect(r.text).toContain('ENOSPC');
    expect(s.unsaved).toBe(true);
    refuse({ write: (p, b, o) => (p.endsWith('.SoH') ? Promise.reject(new Error('disk full')) : real.write(p, b, o)) });
    await expect(call('save_design')).rejects.toThrow('disk full');
    expect(new Uint8Array(readFileSync(at('textures/Plate-layer-2.png')))).toEqual(disk);
    expect(s.unsaved).toBe(true);
    refuse({});
    await call('save_design');
    expect(s.unsaved).toBe(false);
    expect(new Uint8Array(readFileSync(at('textures/Plate-layer-2.png')))).not.toEqual(disk);
  });

  it('a write refused at any point leaves whole files, says so, and the next save writes all of it', async () => {
    let n = 0;
    for (let over = false; !over; n++) {
      const dir = `run${n}`, ship = `${dir}/Ship.SoH`, copy = `${dir}/b/Copy.SoH`;
      await call('save_design', { path: ship });
      // It places props from a library beside it.
      const refs = JSON.parse(textInside(at(ship))!) as object;
      const props = { libraries: { 'lib-1': { path: 'Props.SoH', id: '0123456789abcdef0123456789abcdef', cache: {} } }, placed: {} };
      putInside(at(ship), `${JSON.stringify({ ...refs, props }, null, 2)}\n`);
      const b = open(), real = files;
      await call('open_design', { path: ship }, b);
      await paint(png('panels', 3), 1, b);
      const part = b.doc!.design.parts.at(-1)!.id;
      await b.edit('Texture', [api.applyTexture([{ part }] as never, { png: png('panels', 4), file: 'textures/plain.png', name: 'Plain' } as never)]);
      await b.edit('Unwrap', [api.unwrap([{ part }], { method: 'face' } as never)]);
      const want = look(b), was = readFileSync(at(ship));
      let seen = 0;
      const heard = <A extends unknown[], R>(f: (...a: A) => Promise<R>) => (...a: A): Promise<R> => (seen++ === n ? Promise.reject(new Error('disk full')) : f(...a));
      Object.assign(b, { files: { ...real, write: heard(real.write), writeNew: heard(real.writeNew), storeLayers: heard(real.storeLayers) } });
      const said = await call('save_design', { path: copy }, b).then((r) => r.text, (e: Error) => e.message);
      Object.assign(b, { files: real });
      over = seen <= n;
      const where = `refused at write ${n}: ${said}`;
      if (!over) expect(said, where).toContain('disk full');
      expect(b.unsaved, where).toBe(!over);
      // The design it came from is as it was, whatever became of the copy.
      expect(readFileSync(at(ship)), where).toEqual(was);
      await call('save_design', { path: copy }, b);
      expect(b.unsaved, where).toBe(false);
      const c = open();
      expect((await call('open_design', { path: copy }, c)).warnings ?? [], where).toEqual([]);
      expect(look(c), where).toEqual(want);
      // The open design goes on from the library where it is; the file, which may be shared, names no folder outside its own.
      const now = b.doc!.companion, known = now.props!.libraries['lib-1']!;
      expect(known.path, where).toBe('../Props.SoH');
      const shared = { ...now, props: { ...now.props!, libraries: { 'lib-1': { ...known, path: 'Props.SoH' } } } };
      expect(lessShown(textInside(at(copy))!), where).toBe(api.writeCompanion(shared as never));
      expect(c.doc!.companion.surface!.unsaved ?? {}, where).toEqual({});
    }
    expect(n).toBeGreaterThan(3);
  });

  it('render_view shows uncommitted paint and changes nothing', async () => {
    const view = { view: 'left', look: 'preview', size: 96 };
    const before = (await call('render_view', view)).images![0]!;
    await paint(png('panels'));
    const { design, companion } = s.doc!;
    const now = (await call('render_view', view)).images![0]!;
    expect(now).not.toEqual(before);
    expect(s.doc!.design).toBe(design);
    expect(s.doc!.companion).toBe(companion);
    await call('save_design', { path: 'Ship.SoH' });
    expect((await call('render_view', view)).images![0]!).toEqual(now);
  });

  it('a change that moves no pixel is in the companion on disk as it is in the design', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    await s.edit('Opacity', [api.setLayer(painted().id, layers()[1]!.id, { opacity: 0.5 })]);
    await call('save_design');
    expect(textInside(at('Ship.SoH'))).toBe(api.writeCompanion(s.doc!.companion as never));
    expect(s.unsaved).toBe(false);
    const b = open();
    await call('open_design', { path: 'Ship.SoH' }, b);
    expect(api.hasUncommitted(b.doc!.design, b.doc!.companion as never)).toBe(false);
  });

  it('the old layer bytes stay until the design that names the new ones is written', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    await paint(png('panels'));
    const real = files, seen: string[] = [];
    Object.assign(s, { files: { ...real,
      write: async (p: string, b: Uint8Array, o: never) => { await real.write(p, b, o); if (p.endsWith('.SoH')) seen.push('design'); },
      storeLayers: async (...a: Parameters<FileAccess['storeLayers']>) => { const r = await real.storeLayers(...a); return { ...r, done: async () => { seen.push('done'); await r.done(); } }; },
    } });
    await call('save_design');
    expect(seen).toEqual(['design', 'done']);
  });

  it.each([['no hash', null], ['a wrong hash', 'a'.repeat(64)], ['the right hash', api.layerPng as never]])("a received design that names the user's own picture with %s never has it replaced", async (_what, how: unknown) => {
    await call('save_design', { path: 'Ship.SoH' });
    const mine = png('panels', 7);
    writeFileSync(at('textures/mine.png'), mine);
    const o = JSON.parse(textInside(at('Ship.SoH'))!) as { surface: { stacks: Record<string, { layers: { file?: string; sha256?: string }[] }> } };
    const l = Object.values(o.surface.stacks)[0]!.layers[1]!;
    l.file = 'textures/mine.png';
    if (how === null) delete l.sha256;
    else l.sha256 = typeof how === 'string' ? how : createHash('sha256').update(mine).digest('hex');
    putInside(at('Got.SoH'), JSON.stringify(o), at('Ship.SoH'));
    const b = open();
    const said = (await call('open_design', { path: 'Got.SoH' }, b)).warnings ?? [];
    expect(said.join(' ').includes('textures/mine.png')).toBe(typeof how !== 'function');
    expect(b.unsaved).toBe(false);
    // Saved with nothing painted, opened again and painted: the record the design came with is never made good by a load.
    for (let i = 0; i < 2; i++) {
      await call('save_design', {}, b);
      await call('open_design', { path: 'Got.SoH' }, b);
    }
    await paint(png('panels', 3), 1, b);
    expect((await call('save_design', {}, b)).text).toContain('Saved');
    expect(new Uint8Array(readFileSync(at('textures/mine.png')))).toEqual(mine);
    const c = open();
    expect((await call('open_design', { path: 'Got.SoH' }, c)).warnings ?? []).toEqual([]);
    expect(look(c)).toEqual(look(b));
  });

  it('layer files are read one at a time, so many and so much at most, and the rest are said in one line', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    const o = JSON.parse(textInside(at('Ship.SoH'))!) as { surface: { stacks: Record<string, { layers: { id: string; file?: string }[] }> } };
    const st = Object.values(o.surface.stacks)[0]!;
    st.layers = Array.from({ length: 3000 }, (_, i) => ({ ...st.layers[0]!, id: `l${i}`, file: `textures/z-layer-${i}.png` }));
    putInside(at('Many.SoH'), JSON.stringify(o), at('Ship.SoH'));
    const real = rootedFiles(root);
    let reads = 0;
    const b = new Session({ ...real, read: (p, q) => (p.includes('z-layer') ? (reads++, Promise.resolve(png('panels'))) : real.read(p, q)) });
    const said = (await call('open_design', { path: 'Many.SoH' }, b)).warnings ?? [];
    expect(reads).toBe(512);
    expect(said.length).toBeLessThanOrEqual(3);
    expect(said.join(' ')).toContain('2,488 layer files');
    expect(Object.keys(list(b).pixels!)).toHaveLength(512);
    // What wasn't read is written back as it was.
    await b.edit('Rename', [api.renameTexture(painted(b).id, 'Nose')]);
    await call('save_design', {}, b);
    const after = JSON.parse(textInside(at('Many.SoH'))!) as typeof o;
    expect(Object.values(after.surface.stacks)[0]!.layers.slice(512)).toEqual(JSON.parse(JSON.stringify(st.layers.slice(512))));
  });

  it("a new source image that can't be written leaves the design unsaved", async () => {
    await call('save_design', { path: 'Ship.SoH' });
    const part = s.doc!.design.parts.at(-1)!.id;
    await s.edit('Texture', [api.applyTexture([{ part }] as never, { png: png('panels', 4), file: 'textures/plain.png', name: 'Plain' } as never)]);
    await s.edit('Unwrap', [api.unwrap([{ part }])]);
    expect(Object.keys(list().unsaved ?? {})).toHaveLength(2); // the new sheet, and what the slot held before it
    const real = files;
    Object.assign(s, { files: { ...real, writeNew: () => Promise.reject(new Error('disk full')) } });
    expect((await call('save_design')).text).toContain('stays unsaved');
    expect(s.unsaved).toBe(true);
    Object.assign(s, { files: real });
    await call('save_design');
    expect(s.unsaved).toBe(false);
  });

  it('a layer file another program changed since is named by the save, kept, and can be brought in with set_layer_image', async () => {
    await call('save_design', { path: 'Ship.SoH' });
    const file = layers()[1]!.file!, mine = api.layerPng(list().pixels![file]!), theirs = png('panels', 4);
    writeFileSync(at(file), theirs);
    const r = await call('save_design');
    const to = file.replace('.png', ' 2.png');
    expect(rooted(r.text, root)).toContain(`<root>/${file} isn't as this session last read or wrote it, so it was left as it is and the layer was saved as <root>/${to}. To bring what another program saved there into the layer, use set_layer_image with that file.`);
    expect([new Uint8Array(readFileSync(at(file))), new Uint8Array(readFileSync(at(to)))]).toEqual([theirs, mine]);
    expect((await call('save_design')).text).not.toContain(file);
    await call('set_layer_image', { texture: painted().id, layer: layers()[1]!.id, image: file });
    expect(api.layerPng(list().pixels![to]!)).toEqual(theirs);
    expect(s.doc!.undoLabel).toBe('set layer image');
  });

  it('add_layer and set_layer_image read a file, and refuse another size with both sizes and what to do', async () => {
    const id = painted().id;
    const clear = new Uint8Array(64 * 64 * 4).map((_, i) => (i % 4 === 3 ? 120 : 60));
    writeFileSync(at('decal.png'), api.layerPng({ w: 64, h: 64, tiles: [clear] }));
    writeFileSync(at('small.png'), api.layerPng({ w: 20, h: 10, tiles: [new Uint8Array(64 * 64 * 4).map((_, i) => (i % 256 < 80 && i < 2560 ? 255 : 0))] }));
    await call('add_layer', { texture: id, layer: { kind: 'image' }, image: 'decal.png' });
    expect(layers().at(-1)).toMatchObject({ name: 'decal', kind: 'image' });
    expect(list().pixels![layers().at(-1)!.file!]!.tiles[0]).toEqual(clear);
    await expect(call('add_layer', { texture: id, layer: { kind: 'image' }, image: 'small.png' })).rejects.toThrow(/small\.png is 20 x 10 px, and the layers of Plate are 64 x 64\. Call again with fit: 'resample'.*'middle'.*Nothing was changed\./);
    await call('add_layer', { texture: id, layer: { kind: 'image', name: 'Badge' }, image: 'small.png', fit: 'middle' });
    expect(layers().at(-1)!.name).toBe('Badge');
    await call('set_layer_image', { texture: id, layer: layers()[1]!.id, image: 'small.png', fit: 'resample' });
    expect(list().pixels![layers()[1]!.file!]!.tiles[0]!.every((v) => v === 255)).toBe(true);
    for (const bad of [{ layer: { kind: 'image' } }, { layer: { kind: 'paint' }, image: 'decal.png' }, { layer: { kind: 'image', png: 1 }, image: 'decal.png' }, { layer: { kind: 'image' }, image: 'decal.png', fit: 'crop' }]) {
      await expect(call('add_layer', { texture: id, ...bad })).rejects.toThrow(/^add_layer: /);
    }
    await expect(call('set_layer_image', { texture: id, layer: 'layer-1', image: '../outside.png' })).rejects.toThrow(/outside the project folder/);
  });

  it('add_layer with like copies a layer, its pixels too, and takes no picture', async () => {
    const id = painted().id;
    writeFileSync(at('decal.png'), api.layerPng({ w: 64, h: 64, tiles: [new Uint8Array(64 * 64 * 4).fill(90)] }));
    await call('add_layer', { texture: id, layer: { kind: 'image' }, image: 'decal.png' });
    const from = layers().at(-1)!;
    await call('add_layer', { texture: id, layer: { like: from.id, name: 'Twin' } });
    const twin = layers().at(-1)!;
    expect(twin).toMatchObject({ name: 'Twin', kind: 'image' });
    expect(twin.file).not.toBe(from.file);
    expect(list().pixels![twin.file!]!.tiles).toEqual(list().pixels![from.file!]!.tiles);
    await expect(call('add_layer', { texture: id, layer: { like: from.id }, image: 'decal.png' })).rejects.toThrow(/^add_layer: /);
  });

  it("render_u_v draws a texture's whole layout, and saves a picture as a new file only", async () => {
    const id = painted().id;
    const r = await call('render_u_v', { texture: id, save_png: 'layout.png' });
    expect(r.text).toBe(`The UV layout of Plate, 64 x 64 px, clear behind the lines. Saved as ${at('layout.png')}.`);
    expect(new Uint8Array(readFileSync(at('layout.png')))).toEqual(r.images![0]!.png);
    expect(api.pngSize(r.images![0]!.png)).toEqual([64, 64]);
    const before = readFileSync(at('textures/plate.png'));
    await expect(call('render_u_v', { texture: id, picture: true, save_png: 'textures/plate.png' })).rejects.toThrow(`there is a file at ${at(join('textures', 'plate.png'))} already`);
    expect(readFileSync(at('textures/plate.png'))).toEqual(before);
    const part = s.doc!.design.parts.at(-1)!.id;
    expect((await call('render_u_v', { faces: [{ part }], save_png: 'faces.png' })).text).toContain(`Saved as ${at('faces.png')}.`);
    for (const bad of [{}, { faces: [{ part }], texture: id }, { faces: [{ part }], picture: true }, { texture: id, size: 64 }, { texture: id, save_png: 'layout.exe' }]) {
      await expect(call('render_u_v', bad)).rejects.toThrow(/^render_u_v: /);
    }
  });
});
