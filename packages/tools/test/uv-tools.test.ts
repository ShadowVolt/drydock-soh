// SPDX-License-Identifier: MIT
// Surface B Task 1's tools: uv_islands, the generated UV edit tools (unwrap, mark_seams, seams_from_angle,
// clear_pending_seams, pin_u_vs, pack_islands), and a save writing the unsaved source images a keep-look edit made.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles, type FileAccess } from '../src/files';
import { surfaceSources } from '../src/surface-sources';
import { tools } from '../src/index';
import { textInside } from './helpers/inside';

/** A box whose face 0 shows a 64 px picture in slot 2, laid stretched, and a list naming the picture as tex-3. */
function pictured(): { d: api.Design; c: api.Companion } {
  let d = api.applyEdit(api.newDesign('spacecraft', 'Pictured'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 1]) })).design;
  const f0 = (d.parts.at(-1)! as unknown as { faces: { tris: { pos: number[] }[][] }[] }).faces[0]!;
  d = api.applyEdits(d, [
    api.setPaletteSlot(2, { texLibId: 0, image: api.generateTexture('grating', { sizePx: 64 }).png, imageName: 'Grate' }),
    api.setFaceAttributes(1, [0], { texIndex: 2 }),
    api.setUVs({ part: 1, face: 0 }, f0.tris.flat().map((v) => [0.1 + 0.3 * (v.pos[0]! / 2 + v.pos[2]!), 0.1 + 0.7 * (v.pos[1]! / 2)] as [number, number])),
  ]).design;
  const surface = { textures: [{ id: 'tex-3', name: 'Grate', source: { slot: 2 }, depth: 'auto' as const, dither: false, repeats: false, place: { slot: 2 } }], pins: [0, 1], repeatSize: null };
  return { d, c: { ...api.EMPTY_COMPANION, surface } };
}

let base: string;
let root: string;
let s: Session;
const writes: string[] = [];

/** `files` with every write and new write recorded. */
function spied(files: FileAccess): FileAccess {
  return new Proxy(files, {
    get(t, k, r) {
      const v = Reflect.get(t, k, r) as unknown;
      if (k === 'write' || k === 'writeNew') return (p: string, b: Uint8Array) => {
        writes.push(p);
        return (v as (p: string, b: Uint8Array) => Promise<unknown>).call(t, p, b);
      };
      return typeof v === 'function' ? (v as (...a: unknown[]) => unknown).bind(t) : v;
    },
  });
}

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-uvs-'));
  root = join(base, 'project');
  mkdirSync(root, { recursive: true });
  const { d, c } = pictured();
  writeFileSync(join(root, 'Ship.SoH'), api.saveDesign(d));
  s = new Session(spied(rootedFiles(root)));
  const doc = new api.DesignDocument(d as never, { companion: c as never });
  s.attach(doc, join(root, 'Ship.SoH'), { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
  s.projectRoot = root;
  writes.length = 0;
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const run = (name: string, args: unknown) => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(s, args);
};

describe('the UV tools', () => {
  it('uv_islands returns ids, faces, bounds, density, stretch and pinned', async () => {
    const r = await run('uv_islands', { faces: [{ part: 1, faces: [0] }] });
    const [head, line, ...rest] = r.text.split('\n');
    expect(head).toMatch(/^1 island of 1 stored face\. Px per foot: lowest [\d.]+, middle [\d.]+, highest [\d.]+\. Stretch: /);
    expect(line).toMatch(/^- 1\/-\/0\/b: [\d.]+ px per foot, stretch [\d.]+, 1 face, bounds \[[^\]]*\]$/);
    expect(rest).toEqual([]);
    expect((await run('uv_islands', { faces: [{ part: 1, faces: [0] }], face_numbers: true })).text).toMatch(/stored faces 0$/);
  });

  it('uv_islands lists 20 of many islands, the odd ones first, and the offset of the next', async () => {
    // A row of 30 loose squares laid alike, but for the last, at half the density.
    const at = (i: number): [number, number, number][] => [[2 * i, 0, 5], [2 * i + 1, 0, 5], [2 * i + 1, 1, 5], [2 * i, 1, 5]];
    const n = 30;
    const row = api.mesh(Array.from({ length: n }, (_, i) => at(i)).flat(), Array.from({ length: n }, (_, i) => [4 * i, 4 * i + 1, 4 * i + 2, 4 * i + 3]));
    s.doc!.apply(api.commandOf(api.addPartOfType('Mesh', { faces: row })) as never);
    const p = s.doc!.design.parts.at(-1)! as unknown as { id: number; faces: { tris: { pos: number[] }[][] }[] };
    const laid = p.faces.map((f, face) => {
      const x0 = Math.min(...f.tris.flat().map((v) => v.pos[0]!));
      const size = x0 >= 2 * (n - 1) ? 0.05 : 0.1;
      return api.setUVs({ part: p.id, face }, f.tris.flat().map((v) => [0.2 + size * (v.pos[0]! - x0), 0.2 + size * v.pos[1]! + 0.001 * x0] as [number, number]));
    });
    s.doc!.apply(api.commandOfEdits([api.setFaceAttributes(p.id, 'all', { texIndex: 2 }), ...laid], 'lay') as never);
    const islands = api.uvIslands(s.doc!.design as never, s.doc!.companion as never, [{ part: p.id }]);
    const low = islands.reduce((a, b) => (a.pxPerFt! < b.pxPerFt! ? a : b));
    expect(islands).toHaveLength(n);
    const lines = (await run('uv_islands', { faces: [{ part: p.id }] })).text.split('\n');
    expect(lines[1]).toBe('Islands 1 to 20, the most unlike the rest first; offset 20 gives the next:');
    expect(lines.slice(2)).toHaveLength(20);
    expect(lines[2]).toContain(`- ${low.id}:`);
    const rest = (await run('uv_islands', { faces: [{ part: p.id }], offset: 20 })).text.split('\n');
    expect(rest.slice(2)).toHaveLength(10);
  });

  it('unwrap, mark_seams, seams_from_angle, clear_pending_seams, pin_u_vs and pack_islands are tools', async () => {
    const names = new Set(tools.map((t) => t.name));
    for (const n of ['unwrap', 'mark_seams', 'seams_from_angle', 'clear_pending_seams', 'pin_u_vs', 'pack_islands']) expect(names.has(n), n).toBe(true);
    await run('pin_u_vs', { target: { islands: ['1/-/0/b'] }, on: true });
    expect(s.doc!.companion.surface!.uvPins!.length).toBeGreaterThan(0);
    await run('seams_from_angle', { faces: [{ part: 1 }], deg: 45 });
    expect(s.doc!.companion.surface!.seams!.length).toBeGreaterThan(0);
  });

  it('saving through the Session writes unsaved images and drops them', async () => {
    await run('unwrap', { faces: [{ part: 1, faces: [0] }] });
    const file = Object.keys(s.doc!.companion.surface!.unsaved ?? {})[0]!;
    expect(file).toMatch(/^textures\/.*-relaid-1\.png$/);
    writes.length = 0;
    await run('save_design', {});
    const pngs = writes.filter((p) => p.endsWith('.png'));
    expect(pngs).toEqual([join(root, file)]);
    expect(existsSync(join(root, file))).toBe(true);
    const written = textInside(join(root, 'Ship.SoH'))!;
    expect(written).not.toContain('"unsaved"');
    expect(written).toContain(file);
    expect(s.doc!.companion.surface!.unsaved).toBeUndefined();
  });

  it('surfaceSources leaves out a file the list holds unsaved (core reads it first)', async () => {
    await run('unwrap', { faces: [{ part: 1, faces: [0] }] });
    const entry = s.doc!.companion.surface!;
    const file = Object.keys(entry.unsaved!)[0]!;
    // An older file of that name on disk is never read in its place.
    mkdirSync(join(root, 'textures'), { recursive: true });
    writeFileSync(join(root, file), api.generateTexture('grating', { sizePx: 32 }).png);
    const got = await surfaceSources(s.files, join(root, 'Ship.SoH'), entry);
    expect(got.has('tex-3')).toBe(false);
  });
});

// Surface B Task 2's tools: render_u_v, atlas_textures (with dry_run), and transform_u_v's wider transform.
describe('the UV tools, Task 2', () => {
  it('atlas_textures with dry_run lists the plan and changes nothing', async () => {
    const bytes = api.saveDesign(s.doc!.design);
    const companion = structuredClone(s.doc!.companion);
    const r = await run('atlas_textures', { faces: [{ part: 1, faces: [0] }], density: 16, dry_run: true });
    expect(r.text).toMatch(/^Atlas \(nothing changed\):/);
    expect(r.text).toMatch(/Sheet \d+ x \d+ px at 16 px per foot/);
    expect(r.text).toMatch(/Call again without dry_run to atlas\./);
    expect(api.saveDesign(s.doc!.design)).toEqual(bytes);
    expect(s.doc!.companion).toEqual(companion);
    // Without it, one undo step putting the face on a new sheet.
    await run('atlas_textures', { faces: [{ part: 1, faces: [0] }], density: 16 });
    expect(api.saveDesign(s.doc!.design)).not.toEqual(bytes);
    // The sheet, and beside it the picture that gave its slot up.
    expect(Object.keys(s.doc!.companion.surface!.unsaved ?? {}).filter((f) => /-atlas-1\.png$/.test(f))).toHaveLength(1);
  });

  it('render_u_v returns a PNG of the size asked', async () => {
    const r = await run('render_u_v', { faces: [{ part: 1, faces: [0] }], size: 128 });
    expect(r.images).toHaveLength(1);
    expect(api.pngSize(r.images![0]!.png)).toEqual([128, 128]);
    expect(r.text).toMatch(/128 x 128 px/);
    // A pick whose first face shows a slot with no image: a checker, and the reply says so (review m4).
    await run('set_face_attributes', { id: 1, faces: [0], patch: { texIndex: 0 } });
    await run('set_face_attributes', { id: 1, faces: [1], patch: { texIndex: 2 } });
    const mixed = await run('render_u_v', { faces: [{ part: 1, faces: [0, 1] }], size: 64 });
    expect(mixed.text).toMatch(/over a checker \(slot 0 holds no image to draw\) \(the faces show slots 0, 2/);
    expect(mixed.text).not.toMatch(/slot 0's image/);
    const checker = await run('render_u_v', { faces: [{ part: 1, faces: [0] }], size: 64, checker: true });
    expect(api.pngSize(checker.images![0]!.png)).toEqual([64, 64]);
  });

  it("render_u_v on the Effects layer draws the effect's frame and names it (Surface B Task 4)", async () => {
    await run('set_face_attributes', { id: 1, faces: [0], patch: { surfaceEffect: 6 } });
    const r = await run('render_u_v', { faces: [{ part: 1, faces: [0] }], layer: 'effect', size: 64 });
    expect(r.text).toMatch(/over the effect frame EffManeuver1\.png, as the view shows it paused/);
    // A face with no effect: the checker, and why.
    const none = await run('render_u_v', { faces: [{ part: 1, faces: [1] }], layer: 'effect', size: 64 });
    expect(none.text).toMatch(/over a checker \(no picked face shows an effect\)/);
  });

  it('transform_u_v takes target, pivot and layer', async () => {
    const f0 = () => (s.doc!.design.parts.find((p) => p.id === 1) as unknown as { faces: { tris: { uv: number[]; extra: number[] }[][] }[] }).faces[0]!;
    const before = f0().tris.flat().map((v) => [...v.uv]);
    await run('transform_u_v', { faces: [{ part: 1, faces: [0] }], t: { target: { corners: [{ part: 1, face: 0, corner: 0 }] }, pivot: [0, 0], offset: [0.01, 0], layer: 'base' } });
    const after = f0().tris.flat().map((v) => [...v.uv]);
    expect(after[0]![0]).toBeCloseTo(before[0]![0]! + 0.01, 6);
    expect(after.slice(1)).toEqual(before.slice(1));
    // The Effects layer leaves the base UVs as they are.
    await run('transform_u_v', { faces: [{ part: 1, faces: [0] }], t: { layer: 'effect', pivot: 'each', rotateDeg: 90 } });
    expect(f0().tris.flat().map((v) => [...v.uv])).toEqual(after);
  });
});
