// SPDX-License-Identifier: MIT
// The Surface tools of Surface A Task 2: add_texture (the image copied unchanged into the textures folder and listed),
// preview_image (numbers, the image only on request), and surfaceSources (the source images read through the session's
// FileAccess, never past it; the Session hook that calls it is Task 3's, pre-flight ruling F5).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles, type FileAccess } from '../src/files';
import { surfaceSources } from '../src/surface-sources';
import { tools } from '../src/index';
import { editTools } from '../src/tools/edits';
import { textInside } from './helpers/inside';
import { rooted } from './helpers/rooted';

const sample = api.saveDesign(api.newDesign('spacecraft', 'Sample'));
/** A 64 px grating, drawn by the core: a real PNG to copy. */
const grating = api.generateTexture('grating', { sizePx: 64 }).png;

let base: string;
let root: string;
let s: Session;

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-surface-'));
  root = join(base, 'project');
  mkdirSync(root, { recursive: true });
  writeFileSync(join(root, 'Ship.SoH'), sample);
  writeFileSync(join(root, 'plate.png'), grating);
  s = new Session(rootedFiles(root));
  const doc = new api.DesignDocument(api.loadDesign(sample) as never);
  s.attach(doc, join(root, 'Ship.SoH'), { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
  s.projectRoot = root;
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const run = (name: string, args: unknown) => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(s, args);
};

describe('the Surface tools', () => {
  it('add_texture copies the image into the textures folder and lists it', async () => {
    const r = await run('add_texture', { image: 'plate.png', name: 'Deck plate' });
    expect(rooted(r.text, root)).toContain('<root>/textures/plate.png');
    // Copied unchanged.
    expect(new Uint8Array(readFileSync(join(root, 'textures', 'plate.png')))).toEqual(grating);
    const list = s.doc!.companion.surface!;
    const t = list.textures[list.textures.length - 1]!;
    expect(t).toMatchObject({ name: 'Deck plate', source: { file: 'textures/plate.png' }, place: null });
    // The preview's numbers come with the answer.
    expect(r.warnings?.some((w) => w.includes(`Texture ${t.id} is 64 x 64 px`))).toBe(true);
    // The same image again reuses the file; another one of that name gets the next number.
    await run('add_texture', { image: 'plate.png' });
    expect(s.doc!.companion.surface!.textures.at(-1)!.source).toEqual({ file: 'textures/plate.png' });
    mkdirSync(join(root, 'other'));
    writeFileSync(join(root, 'other', 'plate.png'), api.generateTexture('grating', { sizePx: 32 }).png);
    await run('add_texture', { image: 'other/plate.png' });
    expect(s.doc!.companion.surface!.textures.at(-1)!.source).toEqual({ file: 'textures/plate 2.png' });
    // One undo step each.
    expect(s.doc!.undo()).not.toBeNull();
    expect(s.doc!.companion.surface!.textures.at(-1)!.source).toEqual({ file: 'textures/plate.png' });
  });

  it('add_lettering and place_decal place a picture that no face shows yet', async () => {
    await run('add_part_of_type', { type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[-10, -10, 0], [10, 10, 1]] }] } } });
    await run('add_texture', { image: 'plate.png', name: 'Logo', repeats: false });
    const of = () => s.doc!.companion.surface!.textures.at(-1)!;
    const id = of().id;
    await run('add_lettering', { texture: id, at: [0, 0, 1], height_ft: 1 });
    expect(of().place).not.toBeNull();
    expect(Object.values(s.doc!.companion.surface!.marks!)).toHaveLength(1);
    s.doc!.undo();
    expect(of().place).toBeNull();
    await run('place_decal', { texture: id, at: [0, 0, 1], normal: [0, 0, 1], size_ft: [1, 1] });
    expect(of().place).not.toBeNull();
  });

  it('preview_texture_import returns numbers and no image unless render is true', async () => {
    const plain = await run('preview_texture_import', { image: 'plate.png', depth: 8 });
    expect(plain.images).toBeUndefined();
    expect(plain.text).toMatch(/64 x 64 px at 8-bit/);
    expect(plain.text).toMatch(/bytes of the 120,000,000-byte memory limit/);
    const shown = await run('preview_texture_import', { image: 'plate.png', render: true });
    expect(shown.images).toHaveLength(1);
    expect(api.pngSize(shown.images![0]!.png)).toEqual([64, 64]);
    // Nothing changed.
    expect(s.doc!.companion.surface).toBeUndefined();
    await expect(run('preview_texture_import', { image: 'plate.png', depth: 7 })).rejects.toThrow(/depth must be/);
  });

  it('the Session fills sources through FileAccess and never past it', async () => {
    mkdirSync(join(root, 'textures'), { recursive: true });
    writeFileSync(join(root, 'textures', 'a.png'), grating);
    writeFileSync(join(base, 'secret.png'), grating); // outside the project folder
    const files = rootedFiles(root);
    const reads: string[] = [];
    const spy: FileAccess = { ...files, read: (p, o) => { reads.push(p); return files.read(p, o); } };
    const tex = (id: string, file: string): api.SurfaceTexture => ({ id, name: id, source: { file }, depth: 8, dither: false, repeats: true, place: null });
    const entry: api.SurfaceEntry = {
      textures: [tex('tex-1', 'textures/a.png'), tex('tex-2', 'textures/gone.png'), tex('tex-3', '../secret.png'), tex('tex-4', 'textures/../../secret.png'), { ...tex('tex-5', 'x'), source: { library: 3 } }],
      pins: [0, 1], repeatSize: null,
    };
    const got = await surfaceSources(spy, join(root, 'Ship.SoH'), entry);
    expect([...got.keys()]).toEqual(['tex-1']);
    expect(got.get('tex-1')).toEqual(grating);
    // The missing file was asked for and left out; the paths out of the folder never reached the disk.
    expect(reads.map((p) => p.split(/[\\/]/).slice(-2).join('/'))).toEqual(['textures/a.png', 'textures/gone.png']);
    expect(reads.some((p) => p.includes('secret'))).toBe(false);
    // Only the ids asked for, and nothing for a design never saved.
    expect([...(await surfaceSources(spy, join(root, 'Ship.SoH'), entry, ['tex-2'])).keys()]).toEqual([]);
    expect((await surfaceSources(spy, null, entry)).size).toBe(0);
  });

  it("core's generated textures come in repeating, whatever the guess", async () => {
    for (const kind of ['hullPlating', 'smoothHullPlating', 'deckPlating', 'wallPanels', 'nacelleGrille', 'windowRow', 'windowStrip', 'bussardGlow']) {
      await run('add_texture', { generate: { kind, options: { sizePx: 128 } } });
      const t = s.doc!.companion.surface!.textures.at(-1)!;
      expect(t.repeats, kind).toBe(true);
      expect(t.source).toEqual({ file: `textures/${kind}.png` });
    }
    // Asked for, a Picture stays one.
    await run('add_texture', { generate: { kind: 'hullPlating', options: { sizePx: 64 } }, repeats: false });
    expect(s.doc!.companion.surface!.textures.at(-1)!.repeats).toBe(false);
  });

  it('save_design to another folder takes the texture sources along, renaming one whose name is taken', async () => {
    await run('add_texture', { image: 'plate.png' });
    mkdirSync(join(root, 'moved', 'textures'), { recursive: true });
    const other = api.generateTexture('grating', { sizePx: 32 }).png;
    writeFileSync(join(root, 'moved', 'textures', 'plate.png'), other);
    const r = await run('save_design', { path: 'moved/Ship.SoH' });
    expect(new Uint8Array(readFileSync(join(root, 'moved', 'textures', 'plate 2.png')))).toEqual(grating);
    expect(new Uint8Array(readFileSync(join(root, 'moved', 'textures', 'plate.png')))).toEqual(other); // never written over
    expect(rooted(r.text, root)).toContain('<root>/textures/plate.png is now <root>/moved/textures/plate 2.png');
    // The open design names the new file in every state, and so does the companion inside the file.
    expect(s.doc!.companion.surface!.textures.at(-1)!.source).toEqual({ file: 'textures/plate 2.png' });
    const written = api.readCompanion(textInside(join(root, 'moved', 'Ship.SoH'))!).companion;
    expect(written.surface!.textures.at(-1)!.source).toEqual({ file: 'textures/plate 2.png' });
  });

  it('save_design renames the source in the recorded part of a packed piece too', async () => {
    await run('add_texture', { image: 'plate.png' });
    const c = s.doc!.companion;
    const part = { file: 'textures/plate.png', size: [64, 64] as const, rect: [10, 4, 26, 52] as const };
    const textures = c.surface!.textures.map((t) => ('file' in t.source ? { ...t, crop: part } : t));
    s.attach(new api.DesignDocument(s.doc!.design, { companion: { ...c, surface: { ...c.surface!, textures } } }), join(root, 'Ship.SoH'), { companionUnreadable: false });
    mkdirSync(join(root, 'moved', 'textures'), { recursive: true });
    writeFileSync(join(root, 'moved', 'textures', 'plate.png'), api.generateTexture('grating', { sizePx: 32 }).png);
    await run('save_design', { path: 'moved/Ship.SoH' });
    const crop = { ...part, file: 'textures/plate 2.png' };
    expect(s.doc!.companion.surface!.textures.at(-1)).toMatchObject({ source: { file: crop.file }, crop });
    const written = api.readCompanion(textInside(join(root, 'moved', 'Ship.SoH'))!).companion;
    expect(written.surface!.textures.at(-1)).toMatchObject({ source: { file: crop.file }, crop });
  });

  it("rename_texture's and set_texture_kind's help says what each argument is", async () => {
    const tool = (n: string) => editTools.find((t) => t.name === n)!;
    const help = async (n: string) => (await run('tool_help', { name: n })).text;
    expect(await help('rename_texture')).toMatch(/texture `id`.*tex-3.*`name`/);
    expect(await help('set_texture_kind')).toMatch(/texture `id`.*tex-3/);
    expect(Object.keys((tool('rename_texture').inputSchema as { properties: object }).properties)).toEqual(['id', 'name']);
  });
});

// Surface A Task 3: placing and packing, and the Session filling `sources` for the edits that redraw a picture.
describe('the Surface tools that place and pack', () => {
  /** The open design given a box (part 1) whose faces 0 and 1 show two small pictures in slots 2 and 3. */
  async function withPictures(): Promise<void> {
    const a = api.generateTexture('grating', { sizePx: 32 }).png, b = api.generateTexture('grating', { sizePx: 48 }).png;
    await s.edit('setup', [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) }),
      api.setPaletteSlot(2, { texLibId: 0, image: a, imageName: 'a' }), api.setPaletteSlot(3, { texLibId: 0, image: b, imageName: 'b' }),
      api.setFaceAttributes(1, [0], { texIndex: 2 }), api.setFaceAttributes(1, [1], { texIndex: 3 }),
    ]);
  }

  it('pack_palette with dry_run changes nothing and lists the plan', async () => {
    await withPictures();
    const before = { d: s.doc!.design, c: s.doc!.companion, undo: s.doc!.undoLabel };
    const r = await run('pack_palette', { dry_run: true });
    expect(r.text).toMatch(/nothing changed/i);
    // Slot 0 (pinned) holds the box's other faces: three slots in use, two after.
    expect(r.text).toMatch(/Pack: 3 slots in use before, 2 slots after/);
    expect(r.text).toMatch(/sheet in slot \d+: .*a.*b|sheet in slot \d+: .*b.*a/);
    expect(s.doc!.design).toBe(before.d);
    expect(s.doc!.companion).toBe(before.c);
    expect(s.doc!.undoLabel).toBe(before.undo);
    // Without dry_run, one undo step.
    await run('pack_palette', {});
    expect(s.doc!.undoLabel).toMatch(/pack/i);
  });

  it('apply_texture takes an image file', async () => {
    await s.edit('setup', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 1, 2]) })]);
    const r = await run('apply_texture', { faces: [{ part: 1, faces: [0] }], image: 'plate.png', name: 'Deck plate' });
    expect(rooted(r.text, root)).toContain('<root>/textures/plate.png');
    const t = s.doc!.companion.surface!.textures.find((x) => x.name === 'Deck plate')!;
    expect(t.source).toEqual({ file: 'textures/plate.png' });
    expect(t.place).not.toBeNull();
    expect(new Uint8Array(readFileSync(join(root, 'textures', 'plate.png')))).toEqual(grating);
    expect(s.doc!.undoLabel).toBe('apply texture');
  });

  // Final review I4: apply_texture takes depth and dither as add_texture and replace_texture_image do.
  it('apply_texture takes depth and dither for a new image, as add_texture does', async () => {
    await s.edit('setup', [api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 1, 2]) })]);
    await run('apply_texture', { faces: [{ part: 1, faces: [0] }], image: 'plate.png', name: 'Deck plate', depth: 32, dither: true });
    const t = s.doc!.companion.surface!.textures.find((x) => x.name === 'Deck plate')!;
    expect(t).toMatchObject({ depth: 32, dither: true });
    const schema = tools.find((x) => x.name === 'apply_texture')!.inputSchema as { properties: Record<string, unknown> };
    expect(Object.keys(schema.properties)).toEqual(expect.arrayContaining(['depth', 'dither']));
    await expect(run('apply_texture', { faces: [{ part: 1, faces: [1] }], image: 'plate.png', depth: 4 })).rejects.toThrow(/depth must be 'auto', 1, 8 or 32/);
    await expect(run('apply_texture', { faces: [{ part: 1, faces: [1] }], texture: t.id, depth: 8 })).rejects.toThrow(/depth and dither are for a new image/);
  });

  it('palette_report lists textures and slots', async () => {
    await withPictures();
    const r = await run('palette_report', {});
    expect(r.text).toMatch(/Slot 2: texture a/);
    expect(r.text).toMatch(/Slot 7: free/);
    expect(r.text).toMatch(/Slot 0: .*pinned/);
    expect(r.text).toMatch(/memory/);
  });

  it('the Session hook gives Pack the source images, and says which have none', async () => {
    await withPictures();
    // Texture a is listed with a source file the Session reads; b names a file that is gone.
    mkdirSync(join(root, 'textures'), { recursive: true });
    writeFileSync(join(root, 'textures', 'a.png'), api.generateTexture('grating', { sizePx: 32 }).png);
    const tex = (id: string, name: string, file: string, slot: number): api.SurfaceTexture => ({ id, name, source: { file }, depth: 'auto', dither: false, repeats: false, place: { slot } });
    const doc = s.doc!;
    // The list set by hand, as a host would after reading a companion file.
    const surface = { textures: [tex('tex-1', 'a', 'textures/a.png', 2), tex('tex-2', 'b', 'textures/b.png', 3)], pins: [0, 1], repeatSize: null };
    s.attach(new api.DesignDocument(doc.design, { companion: { ...doc.companion, surface } as never }), join(root, 'Ship.SoH'), { companionUnreadable: false });
    const r = await run('pack_palette', {});
    expect(r.warnings?.join('\n') ?? r.text).toMatch(/No source file for b: its stored image was used/);
    expect((r.warnings?.join('\n') ?? r.text)).not.toMatch(/No source file for a\b/);
  });

  it("a picture with the bytes of a layer's file goes in under a name of its own", async () => {
    await withPictures();
    const plates = api.generateTexture('hullPlating', { sizePx: 64, panels: 2 }).png;
    s.doc!.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0] }], { png: plates, name: 'Plates', file: 'textures/plates.png', repeats: false })) as never);
    const find = (name: string) => s.doc!.companion.surface!.textures.find((t) => t.name === name)!;
    s.doc!.apply(api.commandOf(api.startStack(find('Plates').id)) as never);
    // The bottom layer's file as a save writes it, beside the design; and the layer above, not written yet.
    const [bottom, paint] = s.doc!.companion.surface!.stacks!['stack-1']!.layers.map((l) => l.file!);
    mkdirSync(join(root, 'textures'), { recursive: true });
    writeFileSync(join(root, bottom!), grating);
    writeFileSync(join(root, paint!.split('/')[1]!), grating);
    s.doc!.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [1] }], { png: plates, name: 'Sign', file: 'textures/sign.png', repeats: false })) as never);
    const r = await run('replace_texture_image', { texture: find('Sign').id, image: bottom! });
    const own = bottom!.replace('.png', ' 2.png');
    expect(rooted(r.text, root)).toContain(`to <root>/${own}.`);
    expect(find('Sign').source).toEqual({ file: own });
    expect(new Uint8Array(readFileSync(join(root, own)))).toEqual(grating);
    const q = await run('apply_texture', { faces: [{ part: 1, faces: [2] }], image: paint!.split('/')[1]!, name: 'Copy' });
    expect(rooted(q.text, root)).toContain(`to <root>/${paint!.replace('.png', ' 2.png')}.`);
    expect(() => readFileSync(join(root, paint!))).toThrow();
    // Read again, the layers can still be edited.
    expect(api.readCompanion(api.writeCompanion(s.doc!.companion)).companion.surface!.stacks!['stack-1']!.unknown).toBeUndefined();
  });

  it('start_texture_layers begins layers from the source file, and from the game\'s own picture for a library texture', async () => {
    await withPictures();
    const full = api.generateTexture('hullPlating', { sizePx: 64, panels: 2 }).png;
    s.doc!.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0] }], { library: 44 })) as never);
    const lib = s.doc!.companion.surface!.textures.find((t) => 'library' in t.source)!;
    const own = api.pngSize(api.libraryTexturePng(44)!);
    const r = await run('start_texture_layers', { texture: lib.id });
    expect((r.warnings ?? []).join(' ')).toMatch(/was one of the game's own textures; it is the design's own image now/);
    const stack = s.doc!.companion.surface!.stacks!['stack-1']!;
    expect(stack.size[0] / stack.size[1]).toBeCloseTo(own[0] / own[1], 1);
    // A texture with a source file: its layers are the file's picture, not the reduced one on the slot.
    mkdirSync(join(root, 'textures'), { recursive: true });
    writeFileSync(join(root, 'textures', 'plates.png'), full);
    s.doc!.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [1] }], { png: full, name: 'Plates', file: 'textures/plates.png', repeats: false })) as never);
    const id = s.doc!.companion.surface!.textures.find((t) => t.name === 'Plates')!.id;
    const q = await run('start_texture_layers', { texture: id });
    expect((q.warnings ?? []).join(' ')).not.toMatch(/couldn't be read/);
    await run('add_layer', { texture: id, layer: { kind: 'fill', fill: { rgba: [200, 0, 0, 90] } } });
    const c = await run('commit_texture', { texture: id });
    expect((c.warnings ?? []).join(' ')).toMatch(/Plates' layers are on slot \d+ now: 64 x 64 px/);
    expect(api.uncommittedTextures(s.doc!.design, s.doc!.companion)).toEqual([]);
  });
});
