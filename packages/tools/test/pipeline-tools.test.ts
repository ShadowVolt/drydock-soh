// SPDX-License-Identifier: MIT
// The import, reference, kit, texture and budget tools, on the fixtures in test/fixtures (a box OBJ and a kit library
// design) copied into a project folder of the test's own. A tool that changes the design is one undo step with a check
// delta; a report leaves the design and its history as they were.
import { afterAll, describe, expect, it } from 'vitest';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import zlib from 'node:zlib';
import {
  addPartOfType, ATLAS_DEFAULTS, ATLAS_MARK_SCHEMA, ATLAS_MATERIAL_SCHEMA, box, fitToReference, PLANNER_DEFAULTS, setDesignProperties, TEXTURE_REQUEST_SCHEMA, compressedSizeCheck, hullVolume, memoryBreakdown, PART_TYPES, render, reverseFacing, saveDesign, shapeNotes,
  slotReport, applyEdits, generateTexture, planPalette, DesignDocument, type Design,
} from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles, type FileAccess } from '../src/files';
import { tools } from '../src/index';
import { compressedLine, pipelineTools } from '../src/tools/pipeline';
import type { ToolResult } from '../src/tool';

const FIXTURES = join(__dirname, 'fixtures');
const root = mkdtempSync(join(tmpdir(), 'drydock-pipeline-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
copyFileSync(join(FIXTURES, 'hull-box.obj'), join(root, 'hull-box.obj'));
copyFileSync(join(FIXTURES, 'kit-library.SoH'), join(root, 'kit-library.SoH'));

const call = (s: Session, name: string, input: unknown = {}): Promise<ToolResult> => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(s, input);
};
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}
async function fresh(): Promise<Session> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', {});
  return s;
}
const IMPORT = { path: 'hull-box.obj', unitsToFeet: 1, upAxis: 'z', target: 'hull' };
/** A session whose design is the fixture box imported as a Hull part, that import one undo step. */
async function withHull(): Promise<{ s: Session; hull: number }> {
  const s = await fresh();
  const r = await call(s, 'import_mesh', IMPORT);
  return { s, hull: r.changed![0]! };
}
const bytesOf = (d: Design): Uint8Array => saveDesign(d);

/** A one-colour 1-bit PNG `w` x `h`: a few KB however large. */
function onePng(w: number, h: number): Buffer {
  const chunk = (type: string, data: Buffer): Buffer => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(zlib.crc32(body) >>> 0);
    return Buffer.concat([len, body, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 1;
  const rows = Buffer.alloc((1 + Math.ceil(w / 8)) * h);
  return Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(rows)), chunk('IEND', Buffer.alloc(0))]);
}

const TYPED = ['Float32Array', 'Float64Array', 'Int32Array', 'Uint32Array', 'Int16Array', 'Uint16Array', 'Uint8Array', 'Uint8ClampedArray'] as const;
/**
 * Runs `f`, failing it with an Error once the typed arrays it makes come to more than `most` elements, so a texture that
 * is drawn when it shouldn't be stops the test at once (a 4,096 px texture is 16.7 million pixels, four elements each).
 */
async function underAlloc<T>(most: number, f: () => Promise<T>): Promise<T> {
  const g = globalThis as unknown as Record<string, unknown>;
  const saved = TYPED.map((n) => g[n]);
  let made = 0;
  TYPED.forEach((n, i) => {
    const Real = saved[i] as new (...a: unknown[]) => { length: number };
    const Counting: unknown = new Proxy(Real, {
      construct(target, args, newTarget): object {
        const o = Reflect.construct(target, args, newTarget === Counting ? target : newTarget) as { length: number };
        if ((made += o.length) > most) throw new Error(`more than ${most} typed array elements made`);
        return o;
      },
    });
    g[n] = Counting;
  });
  try {
    return await f();
  } finally {
    TYPED.forEach((n, i) => { g[n] = saved[i]; });
  }
}

/** Calls `name` and asserts it made one undo step named `label` with a check delta, which undo takes back whole. */
async function oneStep(s: Session, name: string, input: unknown, label: string): Promise<ToolResult> {
  const doc = s.requireDoc('test');
  const before = doc.design;
  const beforeBytes = bytesOf(before);
  const labelBefore = doc.undoLabel;
  const r = await call(s, name, input);
  expect(doc.design).not.toBe(before);
  expect(doc.undoLabel).toBe(label);
  expect(r.delta).toBeDefined();
  expect(Array.isArray(r.delta!.added) && Array.isArray(r.delta!.resolved)).toBe(true);
  expect(r.text).toMatch(/Check: \d+ new problems?, \d+ resolved, \d+ as before\./);
  // One undo takes the whole call back, and leaves the step before it next.
  await call(s, 'undo');
  expect(bytesOf(doc.design)).toEqual(beforeBytes);
  expect(doc.undoLabel).toBe(labelBefore);
  await call(s, 'redo');
  return r;
}

/** Calls `name` and asserts the design, its history and the delta baseline are as they were. */
async function reportOnly(s: Session, name: string, input: unknown = {}): Promise<ToolResult> {
  const doc = s.requireDoc('test');
  const before = doc.design, label = doc.undoLabel, redo = doc.redoLabel, baseline = s.lastProblems;
  const r = await call(s, name, input);
  expect(doc.design).toBe(before);
  expect(doc.undoLabel).toBe(label);
  expect(doc.redoLabel).toBe(redo);
  expect(s.lastProblems).toBe(baseline);
  expect(r.delta).toBeUndefined();
  return r;
}

describe('the pipeline tools', () => {
  it('are listed with every other tool, each name once, every input schema closed', () => {
    expect(pipelineTools.map((t) => t.name)).toEqual(['import_mesh', 'compare_with_reference', 'place_kit', 'plan_textures', 'paint_atlas_sheet', 'hull_volume', 'memory_breakdown', 'find_shape_faults']);
    for (const t of pipelineTools) {
      expect(tools.filter((x) => x.name === t.name)).toHaveLength(1);
      expect(t.inputSchema.type).toBe('object');
      expect(t.inputSchema.additionalProperties).toBe(false);
    }
    // import_mesh's options are the core's own schema for importMesh's opts.
    expect(Object.keys(pipelineTools[0]!.inputSchema.properties!)).toEqual(expect.arrayContaining(['unitsToFeet', 'upAxis', 'target', 'materials', 'group', 'glow']));
  });

  it('refuse with no design open', async () => {
    const s = new Session(rootedFiles(root));
    for (const t of pipelineTools) expect(await refusal(t.handler(s, t.name === 'import_mesh' ? IMPORT : {}))).toMatch(/no design is open|needed/);
  });
});

describe('import_mesh', () => {
  it('imports the OBJ as one undo step with a check delta, its format from the file name', async () => {
    const s = await fresh();
    const r = await oneStep(s, 'import_mesh', IMPORT, 'import hull-box.obj');
    const d = s.requireDoc('test').design;
    expect(r.changed).toHaveLength(1);
    const part = d.parts.find((p) => p.id === r.changed![0])!;
    expect(part.type).toBe(PART_TYPES.Hull);
    expect(part.faces.length).toBeGreaterThan(0);
  });

  it('import_mesh with offset puts the model there', async () => {
    const s = await fresh();
    const r = await call(s, 'import_mesh', { ...IMPORT, offset: [100, -50, 12] });
    const part = s.requireDoc('test').design.parts.find((p) => p.id === r.changed![0])!;
    const lo = [Infinity, Infinity, Infinity];
    const hi = [-Infinity, -Infinity, -Infinity];
    for (const f of part.faces) for (const t of f.tris) for (const v of t) for (let a = 0; a < 3; a++) {
      lo[a] = Math.min(lo[a]!, v.pos[a]!);
      hi[a] = Math.max(hi[a]!, v.pos[a]!);
    }
    // The fixture box runs -4..4, 0..20, 0..6 ft.
    expect(lo).toEqual([96, -50, 12]);
    expect(hi).toEqual([104, -30, 18]);
  });

  it('previews without changing anything, and refuses a file outside the project folder', async () => {
    const s = await fresh();
    const r = await reportOnly(s, 'import_mesh', { ...IMPORT, preview: true });
    expect(r.text).toContain(`Preview of ${join(root, 'hull-box.obj')} (nothing changed): 1 part, 12 triangles.`);
    expect(r.text).toMatch(/of the 120,000,000-byte limit/);
    expect(await refusal(call(s, 'import_mesh', { ...IMPORT, path: '../elsewhere.obj' }))).toMatch(/outside the project folder/);
    expect(await refusal(call(s, 'import_mesh', { ...IMPORT, colour: 1 }))).toMatch(/import_mesh: the input has no field "colour"/);
    // The core's own option check, naming the field.
    expect(await refusal(call(s, 'import_mesh', { ...IMPORT, upAxis: 'x' }))).toMatch(/^importMesh: .*upAxis/);
    expect(s.requireDoc('test').undoLabel).toBeNull();
  });
});

describe('compare_with_reference', () => {
  it("returns the core's silhouette score, an overlay a view and its description, changing nothing", async () => {
    const { s } = await withHull();
    const d = s.requireDoc('test').design;
    writeFileSync(join(root, 'top-ref.png'), render(d, { view: 'top', textures: 'flat', labels: false, size: 400 }));
    const r = await reportOnly(s, 'compare_with_reference', { references: [{ view: 'top', path: 'top-ref.png' }], length_ft: 20, beam_ft: 8, save_overlays: 'overlays' });
    const core = fitToReference(d, [{ view: 'top', png: readFileSync(join(root, 'top-ref.png')) }], { lengthFt: 20, beamFt: 8 });
    expect(core.views[0]!.iou).toBeGreaterThan(0.9);
    expect(r.text).toContain(core.description);
    expect(r.text).toContain(core.views[0]!.description);
    expect(r.images).toHaveLength(1);
    expect(r.images![0]!.description).toBe(core.views[0]!.description);
    expect(r.images![0]!.png).toEqual(core.views[0]!.overlay);
    expect(existsSync(join(root, 'overlays', 'top-overlay.png'))).toBe(true);
  });

  it('refuses a front view without the width, naming the core field', async () => {
    const { s } = await withHull();
    writeFileSync(join(root, 'front-ref.png'), render(s.requireDoc('test').design, { view: 'front', textures: 'flat', labels: false, size: 200 }));
    expect(await refusal(call(s, 'compare_with_reference', { references: [{ view: 'front', path: 'front-ref.png' }], length_ft: 20 }))).toMatch(/compareWithReference: opts\.beamFt/);
    expect(await refusal(call(s, 'compare_with_reference', { references: [{ view: 'top', file: 'x.png' }], length_ft: 20 }))).toMatch(/references\[0\] has no field "file"/);
  });
});

describe('place_kit', () => {
  it("lists the library's pieces without changing anything", async () => {
    const { s } = await withHull();
    const r = await reportOnly(s, 'place_kit', { library: 'kit-library.SoH' });
    expect(r.text).toContain(`${join(root, 'kit-library.SoH')}: 2 kit pieces (nothing changed).`);
    expect(r.text).toContain('- "Desk": 1 part, 4 x 2 x 2.5 ft');
    expect(r.text).toContain('- "Chair": 1 part');
  });

  it('places pieces as one undo step with a check delta', async () => {
    const { s } = await withHull();
    const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    const moved = [1, 0, 0, -2, 0, 1, 0, 4, 0, 0, 1, 0.5, 0, 0, 0, 1];
    const r = await oneStep(s, 'place_kit', {
      library: 'kit-library.SoH',
      placements: [{ piece: 'Desk', matrix: identity, group: 'Bridge' }, { piece: 'Chair', matrix: moved, group: 'Bridge' }],
    }, 'place kit from kit-library.SoH');
    expect(r.changed).toHaveLength(2);
    const d = s.requireDoc('test').design;
    expect(r.changed!.map((id) => d.parts.find((p) => p.id === id)!.header.group)).toEqual(['Bridge', 'Bridge']);
    expect(await refusal(call(s, 'place_kit', { library: 'kit-library.SoH', placements: [{ piece: 'Sofa', matrix: identity, group: 'Bridge' }] }))).toMatch(/Sofa/);
  });
});

// Final review I1: the core's notes reach the tool's result. A kit piece placed into a group with no Room part draws
// unlit, and the core says so; the merge of the call's changes used to drop that.
describe("the core's notes", () => {
  it('come back as warnings: place_kit into a group with no room says the pieces will draw unlit', async () => {
    const { s } = await withHull();
    const identity = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    const r = await call(s, 'place_kit', { library: 'kit-library.SoH', placements: [{ piece: 'Desk', matrix: identity, group: 'Hold' }] });
    expect(r.warnings).toContain('group "Hold" has no Room part: the pieces placed in it will draw unlit until a room is built for it, or the group name is wrong');
  });

  it('come back from an edit tool, apply_edits and run_script alike', async () => {
    // Library texture 125 repeats sideways only, and setPaletteSlot says so.
    const slot = { texLibId: 125, image: null, imageName: null };
    const said = /^library texture 125 repeats sideways only/;
    const s = await fresh();
    const one = await call(s, 'set_palette_slot', { index: 3, slot });
    expect(one.warnings?.some((w) => said.test(w))).toBe(true);
    const s2 = await fresh();
    const many = await call(s2, 'apply_edits', { edits: [{ op: 'setDesignProperties', args: [{ name: 'Tender' }] }, { op: 'setPaletteSlot', args: [3, slot] }] });
    expect(many.warnings?.some((w) => said.test(w))).toBe(true);
    const s3 = await fresh();
    const sc = await call(s3, 'run_script', { code: 'api.setPaletteSlot(3, { texLibId: 125, image: null, imageName: null });', description: 'slot 3' });
    expect(sc.warnings?.some((w) => said.test(w))).toBe(true);
  });
});

describe('plan_textures and paint_atlas_sheet', () => {
  // Surface A Task 3: a slot no face uses counts as free, whatever it holds.
  it('plan_textures says a slot no face uses is free', async () => {
    const tool = pipelineTools.find((t) => t.name === 'plan_textures')!;
    // The list's entry is brief; the rule is in what tool_help adds.
    expect(tool.more).toMatch(/no face uses is free/);
    expect(JSON.stringify(tool.inputSchema)).toContain('pins');
    const { s, hull } = await withHull();
    // The default palette: every slot holds a library texture, and only slot 0 is used. Nothing named, the plan still fits.
    const report = await reportOnly(s, 'plan_textures', { requests: [{ name: 'plating', generate: { kind: 'hullPlating', options: { seed: 4, sizePx: 64 } }, tiles: true, faces: [{ part: hull, include: 'all' }] }] });
    expect(report.text).toMatch(/- slot ([2-9]|1[0-4]) \(tiling\): plating/);
    // A pin keeps a slot out.
    const pinned = await reportOnly(s, 'plan_textures', { requests: [{ name: 'plating', generate: { kind: 'hullPlating', options: { seed: 4, sizePx: 64 } }, tiles: true, faces: [{ part: hull, include: 'all' }] }], pins: [0, 1, 2] });
    expect(pinned.text).toMatch(/- slot 3 \(tiling\): plating/);
  });

  it('plan_textures reports a plan without changing anything, and applies it as one undo step', async () => {
    const { s, hull } = await withHull();
    const input = { requests: [{ name: 'plating', generate: { kind: 'hullPlating', options: { seed: 4, sizePx: 64 } }, tiles: true, faces: [{ part: hull, include: 'all' }] }], keep_existing: false };
    const report = await reportOnly(s, 'plan_textures', input);
    expect(report.text).toMatch(/^Plan \(not applied\): \d+ slots? used/);
    expect(report.text).toMatch(/- slot \d+ \(tiling\): plating; 64 x 64 px/);
    expect(report.text).toContain('Nothing changed; call again with apply: true to apply it.');
    const r = await oneStep(s, 'plan_textures', { ...input, apply: true }, 'plan textures');
    expect(r.text).toMatch(/^Plan: \d+ slots? used/);
    expect(slotReport(s.requireDoc('test').design).filter((x) => x.kind === 'custom')).toHaveLength(1);
  });

  // Re-review 2, section 5: each file is read as its own bytes, so eight copies of a 2 KB PNG of 4,083 px decode eight
  // times. The core refuses from the headers before decoding any, past MAX_IMAGE_PIXELS a call; these pin that the
  // tools' file paths reach that check (written with the core's fix, so they don't show it failing before).
  it('plan_textures, paint_atlas_sheet and compare_with_reference refuse PNG files over the decoded-pixel budget, changing nothing', async () => {
    const side = 4083, rowBytes = 1 + Math.ceil(side / 8);
    const chunk = (type: string, data: Buffer): Buffer => {
      const len = Buffer.alloc(4);
      len.writeUInt32BE(data.length);
      const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
      const crc = Buffer.alloc(4);
      crc.writeUInt32BE(zlib.crc32(body) >>> 0);
      return Buffer.concat([len, body, crc]);
    };
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(side, 0);
    ihdr.writeUInt32BE(side, 4);
    ihdr[8] = 1;
    // Each file another picture: the same bytes twice in a call are decoded once, and count once.
    const png = (i: number): Buffer => Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', zlib.deflateSync(Buffer.alloc(rowBytes * side).fill(i, 1, 2))), chunk('IEND', Buffer.alloc(0))]);
    mkdirSync(join(root, 'big'), { recursive: true });
    for (let i = 0; i < 8; i++) writeFileSync(join(root, 'big', `${i}.png`), png(i));
    const { s, hull } = await withHull();
    const doc = s.requireDoc('test');
    const before = doc.design;
    const budget = /at most 67,108,864 pixels.*Nothing was decoded/;
    const requests = Array.from({ length: 8 }, (_, i) => ({ name: `t${i}`, image: `big/${i}.png`, tiles: false, faces: [{ part: hull, include: 'all' }] }));
    expect(await refusal(call(s, 'plan_textures', { requests, apply: true }))).toMatch(budget);
    const marks = Array.from({ length: 5 }, (_, i) => ({ image: `big/${i}.png`, at: [0, 0, 0], up: [0, 0, 1], normal: [1, 0, 0], sizeFt: [1, 1] }));
    expect(await refusal(call(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 3, image_px: 64, material: { colour: [1, 2, 3] }, marks }))).toMatch(budget);
    const references = (['top', 'left', 'front', 'back', 'right'] as const).map((view, i) => ({ view, path: `big/${i}.png` }));
    expect(await refusal(call(s, 'compare_with_reference', { references, length_ft: 40, beam_ft: 20 }))).toMatch(budget);
    expect(doc.design).toBe(before);
  });

  // Review I1 of the tool-limits branch: a `generate` source was drawn before anything counted it (a 4,096 px
  // hullPlating takes about 30 s), so 100 of them in about 7 KB of JSON held the server for most of an hour. The tools
  // now count every generated texture from its options, with the PNG files, before drawing any. "Before drawing" is
  // shown by the allocations: one 2,048 px texture makes millions of typed-array elements, and the run is
  // stopped well short of that.
  it('plan_textures refuses 100 generated 2,048 px textures before drawing any, changing nothing', async () => {
    const { s, hull } = await withHull();
    const doc = s.requireDoc('test');
    const before = doc.design;
    const requests = Array.from({ length: 100 }, (_, i) => ({ name: `t${i}`, generate: { kind: 'hullPlating', options: { sizePx: 2048 } }, tiles: true, faces: [{ part: hull, include: 'all' }] }));
    expect(JSON.stringify(requests).length).toBeLessThan(13_000);
    const msg = await underAlloc(4_000_000, () => refusal(call(s, 'plan_textures', { requests, apply: true })));
    expect(msg).toMatch(/^plan_textures: requests\[16\]\.generate would draw 4,194,304 pixels, and with the 67,108,864 already counted in this call that is over the 67,108,864 pixels one call may decode and draw.*Nothing was drawn/);
    expect(doc.design).toBe(before);
  });

  it('paint_atlas_sheet refuses a save_png that ends in .final.SoH, in any case, writing nothing and changing nothing', async () => {
    const { s, hull } = await withHull();
    const doc = s.requireDoc('test');
    const before = doc.design;
    for (const name of ['Sheet.final.SoH', 'Other.FINAL.soh']) {
      const msg = await refusal(call(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 3, image_px: 64, material: { colour: [1, 2, 3] }, save_png: name }));
      expect(msg).toMatch(/^paint_atlas_sheet: save_png .* ends in \.final\.SoH.*only finalize_design writes those.*Nothing was written\.$/);
      expect(existsSync(join(root, name))).toBe(false);
    }
    expect(doc.design).toBe(before);
  });

  it('paint_atlas_sheet counts a generated material and generated marks in the same budget, drawing none', async () => {
    const { s, hull } = await withHull();
    const doc = s.requireDoc('test');
    const before = doc.design;
    const big = { kind: 'hullPlating', options: { sizePx: 2048 } };
    const marks = Array.from({ length: 100 }, () => ({ generate: big, at: [0, 0, 0], up: [0, 0, 1], normal: [1, 0, 0], sizeFt: [1, 1] }));
    const faces = [{ part: hull, include: 'all' }];
    mkdirSync(join(root, 'big'), { recursive: true });
    writeFileSync(join(root, 'big', 'wide.png'), onePng(8192, 4096));
    const msg = await underAlloc(4_000_000, () => refusal(call(s, 'paint_atlas_sheet', { faces, slot: 3, image_px: 64, material: { generate: big, tileFt: 8 }, marks })));
    expect(msg).toMatch(/^paint_atlas_sheet: marks\[15\]\.generate would draw 4,194,304 pixels, and with the 67,108,864 already counted.*Nothing was drawn/);
    // A PNG file the call reads counts in the same budget: 8,192 x 4,096 of it leaves room for eight generated ones.
    const msg2 = await underAlloc(4_000_000, () => refusal(call(s, 'paint_atlas_sheet', { faces, slot: 3, image_px: 64, material: { image: 'big/wide.png', tileFt: 8 }, marks })));
    expect(msg2).toMatch(/^paint_atlas_sheet: marks\[8\]\.generate would draw 4,194,304 pixels, and with the 67,108,864 already counted/);
    expect(doc.design).toBe(before);
  });

  it('a plan with a few generated 2,048 px textures still applies, and builds the same bytes as the core does', async () => {
    const { s, hull } = await withHull();
    const doc = s.requireDoc('test');
    const before = doc.design;
    const kinds = [[[0, 0, 0], [255, 255, 255]], [[200, 0, 0], [0, 0, 200]], [[10, 120, 10], [240, 240, 0]]] as const;
    const gens = kinds.map((colours) => ({ kind: 'stripes', options: { colours, sizePx: 2048 } }));
    const requests = gens.map((generate, i) => ({ name: `s${i}`, generate, tiles: true, faces: i === 0 ? [{ part: hull, include: 'all' }] : [] }));
    await call(s, 'plan_textures', { requests, replace_slots: [2, 3, 4], apply: true });
    const direct = planPalette(before, gens.map((g, i) => ({ name: `s${i}`, image: generateTexture('stripes', g.options as never).png, tiles: true, faces: i === 0 ? [{ part: hull, include: 'all' }] : [] })) as never, { replaceSlots: [2, 3, 4] });
    expect(bytesOf(doc.design)).toEqual(bytesOf(applyEdits(before, direct.edits).design));
  }, 120_000);

  it('refuses a font file and a request with both or neither image source', async () => {
    const { s, hull } = await withHull();
    const req = (extra: object) => ({ requests: [{ name: 'n', tiles: false, faces: [{ part: hull, include: 'all' }], ...extra }] });
    expect(await refusal(call(s, 'plan_textures', req({ generate: { kind: 'lettering', options: { text: 'A', font: 'C:/fonts/x.ttf' } } })))).toMatch(/options\.font must be one of sans, lcars, pixel/);
    expect(await refusal(call(s, 'plan_textures', req({})))).toMatch(/requests\[0\] needs exactly one of image/);
    expect(await refusal(call(s, 'plan_textures', req({ image: 'a.png', generate: { kind: 'grating' } })))).toMatch(/needs exactly one of image/);
    // The core's option check reaches through: a name the kind doesn't take.
    expect(await refusal(call(s, 'plan_textures', req({ generate: { kind: 'grating', options: { panels: 3 } } })))).toMatch(/generateTexture: opts\.panels is not an option of grating/);
  });

  it('paint_atlas_sheet refused because the user opened another design during its write says the image stays where it was written', async () => {
    const base = rootedFiles(root, { beside: () => s.designFolder() });
    let onWrite: (() => void) | null = null;
    const files: FileAccess = {
      read: (p) => base.read(p), allow: (p) => base.allow(p), check: (p) => base.check(p), sameFile: (a, b) => base.sameFile(a, b),
      write: async (p, b) => { await base.write(p, b); onWrite?.(); }, writeNew: (p, b) => base.writeNew(p, b), storeLayers: (...a) => base.storeLayers(...a), full: (p) => base.full!(p),
    };
    const s: Session = new Session(files); s.projectRoot = root; await call(s, 'new_design', {}); const hull = (await call(s, 'import_mesh', IMPORT)).changed![0]!;
    const doc = s.doc!; const mine = doc.design; const other = DesignDocument.load(saveDesign(mine));
    s.callDoc = doc; s.callPath = join(root, 'a', 'A.SoH'); s.callChanged = false; onWrite = () => s.attach(other, join(root, 'b', 'B.SoH'), { companionUnreadable: false });
    const msg = await refusal(call(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 3, image_px: 32, material: { colour: [1, 2, 3] }, save_png: 'sheets/opened.png' }));
    expect(msg).toContain('The user opened another design in this window, so nothing was done to the design.');
    expect(msg).toContain(`The image was already written and stays at ${join(root, 'a', 'sheets', 'opened.png')}.`);
    expect(existsSync(join(root, 'a', 'sheets', 'opened.png'))).toBe(true);
    expect(doc.design).toBe(mine); expect(other.undoLabel).toBeNull();
  });

  it('paint_atlas_sheet lays out, paints and sets the slot as one undo step, and returns the sheet with its description', async () => {
    const { s, hull } = await withHull();
    const r = await oneStep(s, 'paint_atlas_sheet', {
      faces: [{ part: hull, include: 'all' }], slot: 3, image_px: 64, material: { pattern: 'hullPlating', panelFt: 2 }, save_png: 'sheets/atlas3.png',
    }, 'bake textures into slot 3');
    const d = s.requireDoc('test').design;
    const row = slotReport(d).find((x) => x.slot === 3)!;
    expect(row.kind).toBe('custom');
    expect(row.size).toEqual([64, 64]);
    expect(r.images).toHaveLength(1);
    expect(r.text.startsWith(r.images![0]!.description)).toBe(true);
    expect(r.images![0]!.description).toMatch(/^The baked atlas sheet for palette slot 3: 64 x 64 px, [\d,]+ bytes as PNG, painted with procedural hullPlating\. 12 faces of the design show the slot\. /);
    expect(row.faces).toBe(12);
    expect(readFileSync(join(root, 'sheets', 'atlas3.png'))).toEqual(Buffer.from(r.images![0]!.png));
  });

  it('paint_atlas_sheet refuses a slot that other faces show, naming their part and the free slots, unless replace says so', async () => {
    const { s, hull } = await withHull();
    const other = (await call(s, 'import_mesh', IMPORT)).changed![0]!;
    const bake = { slot: 3, image_px: 64, material: { colour: [1, 2, 3] } };
    await call(s, 'paint_atlas_sheet', { ...bake, faces: [{ part: hull, include: 'all' }] });
    const d = s.requireDoc('test').design;
    const msg = await refusal(call(s, 'paint_atlas_sheet', { ...bake, faces: [{ part: other, include: 'all' }] }));
    expect(msg).toMatch(new RegExp(`^paint_atlas_sheet: 12 faces outside faces show slot 3 \\(part ${hull}\\).*Slots no face uses: .*replace: true\\. Nothing was changed\\.$`));
    expect(s.requireDoc('test').design).toBe(d);
    // The same faces again are no strangers.
    await call(s, 'paint_atlas_sheet', { ...bake, faces: [{ part: hull, include: 'all' }] });
    const r = await call(s, 'paint_atlas_sheet', { ...bake, faces: [{ part: other, include: 'all' }], replace: true });
    expect(r.text).toMatch(/24 faces of the design show the slot/);
  });

  it('paint_atlas_sheet paints a generated tiling image at its own repeat, and needs tileFt for a file', async () => {
    const { s, hull } = await withHull();
    const r = await call(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 4, image_px: 64, material: { generate: { kind: 'grating', options: { sizePx: 32 } } } });
    expect(r.images![0]!.description).toMatch(/painted with a generated grating tiled every \d+(\.\d+)? ft/);
    writeFileSync(join(root, 'tile.png'), readFileSync(join(root, 'sheets', 'atlas3.png')));
    expect(await refusal(call(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 5, material: { image: 'tile.png' } }))).toMatch(/material\.tileFt is needed/);
    expect(await refusal(call(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 5, material: { colour: [1, 2, 3], pattern: 'hullPlating' } }))).toMatch(/exactly one of colour, pattern, image and generate/);
  });
});

describe('hull_volume, memory_breakdown and find_shape_faults', () => {
  it('hull_volume gives the core figure and its estimates, changing nothing', async () => {
    const { s } = await withHull();
    const r = await reportOnly(s, 'hull_volume');
    expect(r.text).toContain(`Hull volume: ${hullVolume(s.requireDoc('test').design)} m3`);
    expect(r.text).toMatch(/Estimates: silhouettes summed [\d.]+ m3; 1 m grid points inside [\d.]+ m3; box round the hulls [\d.]+ m3\./);
    expect(r.text).toMatch(/The (silhouettes|grid points|box)( and the (grid points|box))* sets? it/);
  });

  it('memory_breakdown gives the core figure against the limit, by part type, changing nothing', async () => {
    const { s } = await withHull();
    const m = memoryBreakdown(s.requireDoc('test').design);
    const r = await reportOnly(s, 'memory_breakdown');
    expect(r.text).toContain(`Memory: ${m.total.toLocaleString('en-US')} bytes`);
    expect(r.text).toMatch(/- Hull: 1 part, [\d,]+ bytes/);
    // The compressed figure beside it, as the game's check shows it, made here (the tools run zstd; a page doesn't).
    const c = compressedSizeCheck(s.requireDoc('test').design);
    expect(r.text).toContain(`Compressed: ${c.shown.toLocaleString('en-US')} of ${c.shownLimit.toLocaleString('en-US')} bytes (${c.percent}%)`);
  });

  it("memory_breakdown's compressed line says why when the figure couldn't be made: a design that can't be written, or another failure", () => {
    expect(compressedLine(() => { throw Object.assign(new Error('part 3: bad'), { name: 'SohError' }); })).toBe("Compressed: not measured, as the design can't be written (part 3: bad).");
    expect(compressedLine(() => { throw new Error('zstd: out of memory'); })).toBe('Compressed: not measured: the size check failed (zstd: out of memory).');
  });

  it('find_shape_faults gives a count and the first few open parts, the rest when one part is asked for', async () => {
    const s = await fresh();
    const open = (x: number) => addPartOfType('Hull', { faces: box([x, 0, 0], [x + 4, 4, 4]).slice(1) });
    await call(s, 'apply_edits', { edits: Array.from({ length: 60 }, (_, i) => open(10 * i)) });
    const { text } = await reportOnly(s, 'find_shape_faults');
    expect(text.split('\n').filter((l) => l.startsWith('- open:'))).toHaveLength(6);
    expect(text).toMatch(/- open: 55 more parts: 6, 7, 8, .* and \d+ more\. part: <number> gives one's\./);
    expect(text.length).toBeLessThan(2000);
    expect((await reportOnly(s, 'find_shape_faults', { part: 40 })).text).toContain('is open at 1 place');
  });

  it('find_shape_faults lists the core notes, changing nothing', async () => {
    const s = await fresh();
    expect((await reportOnly(s, 'find_shape_faults')).text).toBe('No shape faults.');
    // A box wound inside out is lit from behind.
    await call(s, 'apply_edits', { edits: [addPartOfType('Hull', { faces: reverseFacing(box([0, 0, 0], [4, 4, 4])) })] });
    const notes = shapeNotes(s.requireDoc('test').design);
    expect(notes.length).toBeGreaterThan(0);
    const r = await reportOnly(s, 'find_shape_faults');
    for (const n of notes) expect(r.text).toContain(`- ${n.id}: ${n.title}`);
  });
});


/** A session with the box hull, and a step undone so the history has a redo entry too. */
async function withHistory(): Promise<{ s: Session; hull: number }> {
  const { s, hull } = await withHull();
  await call(s, 'apply_edits', { edits: [setDesignProperties({ name: 'Renamed' })] });
  await call(s, 'undo');
  expect(s.requireDoc('test').redoLabel).not.toBeNull();
  return { s, hull };
}

/** Asserts the call is refused and leaves the design, its undo and redo, and the delta baseline as they were; gives the message. */
async function refusedUntouched(s: Session, name: string, input: unknown): Promise<string> {
  const doc = s.requireDoc('test');
  const before = doc.design, label = doc.undoLabel, redo = doc.redoLabel, baseline = s.lastProblems;
  const msg = await refusal(call(s, name, input));
  expect(doc.design, msg).toBe(before);
  expect(doc.undoLabel).toBe(label);
  expect(doc.redoLabel).toBe(redo);
  expect(s.lastProblems).toBe(baseline);
  return msg;
}

const OUT = '../outside-pipeline';
/** A marking on the top of the box (z = 6), at its middle. */
const MARK = { at: [0, 10, 6], up: [0, 1, 0], normal: [0, 0, 1], sizeFt: [4, 2] };

describe('paint_atlas_sheet refuses a bad material field and is all or nothing', () => {
  it("refuses a colour that isn't one, naming the field, with nothing changed", async () => {
    const { s, hull } = await withHistory();
    const bake = (colour: unknown) => refusedUntouched(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 6, image_px: 32, material: { colour } });
    for (const bad of ['red', [1, 2], ['a', 'b', 'c']]) {
      expect(await bake(bad), JSON.stringify(bad)).toBe('paint_atlas_sheet: material.colour must be a color [r, g, b] or [r, g, b, a], each 0 to 255');
    }
    expect(await refusedUntouched(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 6, material: { pattern: 'hullPlating', seed: 'x' } })).toBe('paint_atlas_sheet: material.seed must be a whole number');
    expect(await refusedUntouched(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 6, material: { colour: [1, 2, 3] }, marks: [{ ...MARK, at: [1, 2], generate: { kind: 'grating' } }] })).toMatch(/^paint_atlas_sheet: marks\[0\]\.at must be a point/);
  });

  it('leaves the design and its history as they were when save_png is outside the project folder', async () => {
    const { s, hull } = await withHistory();
    const msg = await refusedUntouched(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 6, image_px: 32, material: { colour: [1, 2, 3] }, save_png: `${OUT}/sheet.png` });
    expect(msg).toMatch(/outside the project folder/);
    expect(existsSync(resolve(root, OUT))).toBe(false);
  });

  it('leaves the design and its history as they were when the sheet cannot be written', async () => {
    const { s, hull } = await withHistory();
    // A folder where the file would go: the path passes the check, and the write itself fails.
    mkdirSync(join(root, 'taken.png'), { recursive: true });
    const msg = await refusedUntouched(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 6, image_px: 32, material: { colour: [1, 2, 3] }, save_png: 'taken.png' });
    expect(msg).toContain(`couldn't write ${join(root, 'taken.png')}`);
  });

  it('bakes a generated marking onto the sheet', async () => {
    const { s, hull } = await withHull();
    const plain = await call(s, 'paint_atlas_sheet', { faces: [{ part: hull, include: 'all' }], slot: 7, image_px: 64, material: { colour: [200, 200, 200] } });
    const r = await oneStep(s, 'paint_atlas_sheet', {
      faces: [{ part: hull, include: 'all' }], slot: 7, image_px: 64, material: { colour: [200, 200, 200] },
      marks: [{ ...MARK, generate: { kind: 'registry', options: { text: 'NCC', sizePx: 64 } } }],
    }, 'bake textures into slot 7');
    expect(r.images![0]!.description).toMatch(/painted with the color \[200, 200, 200\] and 1 marking\./);
    expect(r.images![0]!.png).not.toEqual(plain.images![0]!.png);
  });
});

describe('every path a pipeline tool takes goes through the project folder', () => {
  // One row a path field: the input that puts an outside path in that field, everything else valid.
  const rows = (hull: number): Record<string, [string, Record<string, unknown>]> => {
    const faces = [{ part: hull, include: 'all' }];
    const out = `${OUT}/x.png`;
    return {
      'import_mesh path': ['import_mesh', { ...IMPORT, path: `${OUT}/x.obj` }],
      'compare_with_reference references[].path': ['compare_with_reference', { references: [{ view: 'top', path: out }], length_ft: 20 }],
      'compare_with_reference save_overlays': ['compare_with_reference', { references: [{ view: 'top', path: 'top-ref.png' }], length_ft: 20, save_overlays: OUT }],
      'place_kit library': ['place_kit', { library: `${OUT}/kit.SoH`, placements: [] }],
      'plan_textures requests[].image': ['plan_textures', { requests: [{ name: 'n', image: out, tiles: false, faces }], apply: true }],
      'paint_atlas_sheet material.image': ['paint_atlas_sheet', { faces, slot: 6, image_px: 32, material: { image: out, tileFt: 2 } }],
      'paint_atlas_sheet marks[].image': ['paint_atlas_sheet', { faces, slot: 6, image_px: 32, material: { colour: [1, 2, 3] }, marks: [{ ...MARK, image: out }] }],
      'paint_atlas_sheet save_png': ['paint_atlas_sheet', { faces, slot: 6, image_px: 32, material: { colour: [1, 2, 3] }, save_png: out }],
    };
  };

  /** Each property, anywhere in a tool's input schema, that holds a file or folder path: "tool field" or "tool field[].path". */
  const pathFields = (): string[] => {
    const PATHS = ['path', 'image', 'library', 'save_overlays', 'save_png'];
    const out: string[] = [];
    const walk = (tool: string, at: string, schema: Record<string, unknown>): void => {
      const props = (schema.properties ?? {}) as Record<string, Record<string, unknown>>;
      for (const [k, v] of Object.entries(props)) {
        const here = at ? `${at}.${k}` : k;
        if (PATHS.includes(k) && v.type === 'string') out.push(`${tool} ${here}`);
        if (v.type === 'object') walk(tool, here, v);
        if (v.type === 'array' && v.items && (v.items as Record<string, unknown>).type === 'object') walk(tool, `${here}[]`, v.items as Record<string, unknown>);
      }
    };
    for (const t of pipelineTools) walk(t.name, '', t.inputSchema as Record<string, unknown>);
    return out.sort();
  };

  it('has a row for each path field of the eight tools, and the reports take no path', () => {
    expect(Object.keys(rows(0)).sort()).toEqual(pathFields());
    for (const [name, takes] of [['hull_volume', ['by_part']], ['memory_breakdown', []], ['find_shape_faults', ['part']]] as const) {
      expect(Object.keys(pipelineTools.find((t) => t.name === name)!.inputSchema.properties ?? {}), name).toEqual(takes);
    }
  });

  it('refuses an outside path in each of them, naming the project folder, with the design and history unchanged', async () => {
    const { s, hull } = await withHistory();
    writeFileSync(join(root, 'top-ref.png'), render(s.requireDoc('test').design, { view: 'top', textures: 'flat', labels: false, size: 200 }));
    for (const [field, [tool, input]] of Object.entries(rows(hull))) {
      const msg = await refusedUntouched(s, tool, input);
      expect(msg, field).toContain(`outside the project folder ${resolve(root)}`);
    }
    expect(existsSync(resolve(root, OUT))).toBe(false);
  });
});

describe("the nested schemas are the core's", () => {
  /** A tool's nested schema with the core's `image` (bytes) replaced by the tool's two sources. */
  const asTool = (core: unknown): string[] => Object.keys((core as { properties: object }).properties).flatMap((k) => (k === 'image' ? ['image', 'generate'] : [k]));
  const props = (s: unknown): Record<string, unknown> => (s as { properties: Record<string, unknown> }).properties;
  const tool = (name: string) => pipelineTools.find((t) => t.name === name)!.inputSchema;

  it('takes the core material, marking and request schemas, a path or a generated texture in place of the bytes', () => {
    const bake = props(tool('paint_atlas_sheet'));
    const material = (bake.material as { properties: Record<string, unknown> }).properties;
    const mark = ((bake.marks as { items: { properties: Record<string, unknown>; required: string[] } }).items);
    const request = ((props(tool('plan_textures')).requests as { items: { properties: Record<string, unknown>; required: string[] } }).items);
    expect(Object.keys(material)).toEqual(asTool(ATLAS_MATERIAL_SCHEMA));
    expect(Object.keys(mark.properties)).toEqual(asTool(ATLAS_MARK_SCHEMA));
    expect(Object.keys(request.properties)).toEqual(asTool(TEXTURE_REQUEST_SCHEMA));
    for (const [core, mine] of [[ATLAS_MATERIAL_SCHEMA, material], [ATLAS_MARK_SCHEMA, mark.properties], [TEXTURE_REQUEST_SCHEMA, request.properties]] as const) {
      for (const [k, v] of Object.entries(props(core))) if (k !== 'image' && k !== 'tileFt') expect(mine[k], k).toEqual(v);
    }
    expect(mark.required).toEqual(['at', 'up', 'normal', 'sizeFt']);
    expect(request.required).toEqual(['name', 'tiles', 'faces']);
    // The defaults the descriptions quote are the core's.
    expect((bake.image_px as { description: string }).description).toContain(`1 to ${ATLAS_DEFAULTS.maxImagePx} (${ATLAS_DEFAULTS.imagePx} by default)`);
    expect((bake.margin_px as { description: string }).description).toContain(`${ATLAS_DEFAULTS.marginPx} by default`);
    expect((bake.padding_px as { description: string }).description).toContain(`${ATLAS_DEFAULTS.paddingPx} by default`);
    expect((props(tool('plan_textures')).max_sheet_px as { description: string }).description).toContain(`${PLANNER_DEFAULTS.maxSheetPx} by default, ${PLANNER_DEFAULTS.maxSheetPxLimit} at most`);
  });
});
