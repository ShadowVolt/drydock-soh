// SPDX-License-Identifier: MIT
// Claude's side of plan 1b-2a: the reference planes (list_references, read_reference, set_reference, render_view's
// references, fit_to_reference's from_planes), the edit-mode selection in get_selection, live symmetry on Claude's
// edits, measure with an angle, and list_parts by material.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session, type WindowView } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools, viewTools } from '../src/index';
import { encodePng } from '../../../tools/test/png';
import { rooted } from './helpers/rooted';

/** The app's sample design: Hull #1, a 20 x 40 x 10 ft box, and Mesh #2 "Fin", a 2 x 4 x 4 ft box beside it. */
const sampleDesign = api.applyEdits(api.newDesign('spacecraft', 'Sample'), [
  api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
  api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }, undefined, { group: 'Fin' }),
]).design;
const sample = api.saveDesign(sampleDesign);

/** A side drawing of the sample hull, 512 px square, 60.37 ft across: the left plane's own scale. */
const side = api.render(sampleDesign, { view: { eye: [-200, 0, 0], target: [0, 0, 0], up: [0, 0, 1], orthoHeight: 60.37 }, size: 512, textures: 'flat', labels: false, outlines: false });
/** A small top view of the sample, 64 px square. */
const top = ((): Uint8Array => api.render(sampleDesign, { view: 'top', size: 64, labels: false }))();

/** Wider than a reference picture is kept at. */
const png5000 = encodePng(5000, 10, new Uint8Array(5000 * 10 * 3).fill(90));

const planeLeft: api.ReferencePlane = {
  id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 0, 3.94], ...api.referenceFrame('left'),
  widthFt: 60.37, heightFt: 60.37, opacity: 0.5, locked: true, shown: true,
};
const planeChosen: api.ReferencePlane = {
  id: 'ref-2', file: 'references/top.png', view: null, origin: [0, 0, 0], u: [1, 0, 0], v: [0, 1, 0],
  widthFt: 30.18, heightFt: 30.18, opacity: 1, locked: false, shown: false,
};
const LIVE = { axis: 'x', at: 0, keep: 'positive' } as const;
const camera: WindowView['camera'] = { eye: [0, -100, 20], target: [0, 0, 0], up: [0, 0, 1], fovDeg: 60, orthoHeight: null };

let base: string;
let root: string;
let outside: string;
let s: Session;

/** A session on `bytes` saved at `path`, with this companion, files rooted at `filesRoot` (the project root unless null). */
function sessionOn(path: string | null, companion: Partial<api.Companion>, filesRoot: string | null, projectRoot: string | null, design?: api.Design): Session {
  const d = design ?? api.loadDesign(sample);
  const doc = new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, ...companion } as api.Companion } as never);
  const out = new Session(rootedFiles(filesRoot));
  out.attach(doc, path, { companionUnreadable: false });
  out.setBaseline(doc.design, api.allChecks(doc.design).problems);
  out.projectRoot = projectRoot;
  return out;
}

beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-refs-'));
  root = join(base, 'project');
  outside = join(base, 'elsewhere');
  mkdirSync(join(root, 'references'), { recursive: true });
  mkdirSync(join(outside, 'references'), { recursive: true });
  writeFileSync(join(root, 'Ship.SoH'), sample);
  writeFileSync(join(root, 'references', 'side.png'), side);
  writeFileSync(join(root, 'references', 'top.png'), top);
  writeFileSync(join(root, 'references', 'photo.jpg'), Uint8Array.of(0xff, 0xd8, 0xff, 0xe0, 0, 0));
  writeFileSync(join(root, 'side.png'), side);
  writeFileSync(join(outside, 'Other.SoH'), sample);
  writeFileSync(join(outside, 'references', 'side.png'), side);
  writeFileSync(join(outside, 'notes.txt'), 'private');
  s = sessionOn(join(root, 'Ship.SoH'), { references: [planeLeft, planeChosen] }, root, root);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const runOn = (on: Session, name: string, args: unknown) => {
  const t = [...tools, ...viewTools].find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(on, args);
};
const run = (name: string, args: unknown) => runOn(s, name, args);
const planeOf = (on: Session, id: string): api.ReferencePlane => on.doc!.companion.references.find((p) => p.id === id)!;
const sessionWithNoFolder = (): Session => sessionOn(null, { references: [planeLeft] }, null, null);
const sessionOnOutsideDesign = (): Session => {
  const o = sessionOn(join(outside, 'Other.SoH'), { references: [planeLeft] }, root, root);
  o.files.allow(join(outside, 'Other.SoH'));
  return o;
};
const pngWidth = (png: Uint8Array): number => api.pngSize(png)[0];
const range = (n: number): number[] => Array.from({ length: n }, (_, i) => i);
const pointsOf = (d: api.Design, id: number): number[][] =>
  api.facesOf(d, id).flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos.map((x) => Math.round(x * 1e6) / 1e6))));
const mirrorX = (p: readonly number[]): number[] => [-p[0]!, p[1]!, p[2]!];

describe('the reference planes', () => {
  it('list_references names each plane in one line', async () => {
    expect(rooted((await run('list_references', {})).text, root).split('\n')).toEqual([
      'ref-1: <root>/references/side.png, left side, 60.37 ft wide, center (0, 0, 3.94) ft, 50% opaque, locked, shown',
      'ref-2: <root>/references/top.png, chosen plane, right (1, 0, 0), up (0, 1, 0), 30.18 ft wide, center (0, 0, 0) ft, 100% opaque, not locked, hidden']);
    expect((await runOn(sessionOn(null, {}, root, root), 'list_references', {})).text).toBe('There are no reference pictures.');
  });

  it('add_or_change_reference adds a plane from a picture in references/, as one undo step', async () => {
    const r = await run('add_or_change_reference', { file: 'references/top.png', view: 'top' });
    expect(rooted(r.text, root)).toMatch(/^Added ref-3: <root>\/references\/top\.png, top side, /); expect(s.doc!.companion.references.length).toBe(3);
    expect(planeOf(s, 'ref-3').heightFt / planeOf(s, 'ref-3').widthFt).toBeCloseTo(api.pngSize(top)[1] / api.pngSize(top)[0], 9);
    s.doc!.undo(); expect(s.doc!.companion.references.length).toBe(2);
  });

  it('add_or_change_reference changes and scales a plane the way the panel does', async () => {
    await run('add_or_change_reference', { id: 'ref-2', opacity: 0.25, shown: true }); expect(planeOf(s, 'ref-2').opacity).toBe(0.25);
    expect(planeOf(s, 'ref-2').shown).toBe(true);
    const planeBefore = planeOf(s, 'ref-2');   // after the first call
    await run('add_or_change_reference', { id: 'ref-2', scale: { a: [1, 1], b: [3, 1], real_ft: 4 } });
    expect(planeOf(s, 'ref-2')).toEqual(api.scaleReference(planeBefore, [1, 1], [3, 1], 4));
    const r = await run('add_or_change_reference', { id: 'ref-2', width_ft: 10, origin: [1, 2, 3] });
    expect(rooted(r.text, root)).toBe('Changed ref-2: <root>/references/top.png, chosen plane, right (1, 0, 0), up (0, 1, 0), 10 ft wide, center (1, 2, 3) ft, 25% opaque, not locked, shown.');
    expect(planeOf(s, 'ref-2').heightFt).toBeCloseTo(10, 9);
    const turned = await run('add_or_change_reference', { id: 'ref-2', view: 'chosen', u: [0, 1, 0], v: [0, 0, 1] });
    expect(planeOf(s, 'ref-2').u).toEqual([0, 1, 0]);
    expect(rooted(turned.text, root)).toMatch(/^Changed ref-2: <root>\/references\/top\.png, chosen plane, right \(0, 1, 0\), up \(0, 0, 1\), /);
    // A turned plane's frame to two decimals; an axis plane's line names only its side.
    expect((await run('read_reference', { id: 'ref-2' })).text).toContain('chosen plane, right (0, 1, 0), up (0, 0, 1),');
    const tilted = Math.SQRT1_2;
    await run('add_or_change_reference', { id: 'ref-2', view: 'chosen', u: [tilted, tilted, 0], v: [0, 0, 1] });
    expect(rooted((await run('list_references', {})).text, root)).toContain('ref-2: <root>/references/top.png, chosen plane, right (0.71, 0.71, 0), up (0, 0, 1), ');
    await run('add_or_change_reference', { id: 'ref-2', view: 'front' });
    expect(planeOf(s, 'ref-2').view).toBe('front'); expect(planeOf(s, 'ref-2').u).toEqual(api.referenceFrame('front').u);
  });

  it('add_or_change_reference takes a PNG from the project folder', async () => {
    mkdirSync(join(root, 'refs'));
    writeFileSync(join(root, 'refs', 'plan.png'), top);
    const r = await run('add_or_change_reference', { file: 'refs/plan.png', view: 'top', width_ft: 40 });
    expect(rooted(r.text, root)).toMatch(/^Added ref-3: <root>\/references\/plan\.png, top side, 40 ft wide, /);
    expect(new Uint8Array(readFileSync(join(root, 'references', 'plan.png')))).toEqual(top);
    expect(new Uint8Array(readFileSync(join(root, 'refs', 'plan.png')))).toEqual(top);
    s.doc!.undo();
    expect(s.doc!.companion.references.length).toBe(2);
    // The same picture again is the same file.
    expect(rooted((await run('add_or_change_reference', { file: 'refs/plan.png' })).text, root)).toContain('<root>/references/plan.png');
    // By the full path that an answer gives, it is the design's own picture, not one to copy.
    expect(rooted((await run('add_or_change_reference', { file: join(root, 'references', 'plan.png') })).text, root)).toContain('<root>/references/plan.png');
    expect(readdirSync(join(root, 'references')).filter((f) => f.startsWith('plan'))).toEqual(['plan.png']);
  });

  it('a second picture of the same name gets a name of its own', async () => {
    mkdirSync(join(root, 'refs'));
    writeFileSync(join(root, 'refs', 'side.png'), top);
    expect(rooted((await run('add_or_change_reference', { file: 'refs/side.png' })).text, root)).toMatch(/^Added ref-3: <root>\/references\/side 2\.png, /);
    expect(new Uint8Array(readFileSync(join(root, 'references', 'side.png')))).toEqual(side);
  });

  it('add_or_change_reference keeps a JPEG as a PNG, and a very large picture at 4096 px', async () => {
    writeFileSync(join(root, 'drawing.jpg'), readFileSync(new URL('../../core-rs/test/fixtures/drawing.jpg', import.meta.url)));
    const r = await run('add_or_change_reference', { file: 'drawing.jpg', width_ft: 20 });
    expect(rooted(r.text, root)).toMatch(/^Added ref-3: <root>\/references\/drawing\.png, /);
    expect(planeOf(s, 'ref-3').heightFt).toBeCloseTo(10, 9);
    const png = new Uint8Array(readFileSync(join(root, 'references', 'drawing.png')));
    expect(api.pngSize(png)).toEqual([200, 100]);
    const p = api.readPicture(png);
    expect(p.pixels[(45 * 200 + 80) * 4]! - p.pixels[(45 * 200 + 80) * 4 + 1]!).toBeGreaterThan(150);
    writeFileSync(join(root, 'wide.png'), png5000);
    await run('add_or_change_reference', { file: 'wide.png' });
    expect(pngWidth(new Uint8Array(readFileSync(join(root, 'references', 'wide.png'))))).toBe(4096);
  });

  it('a file outside is refused as before', async () => {
    await expect(run('add_or_change_reference', { file: '../elsewhere/references/side.png' })).rejects.toThrow(/^add_or_change_reference: .*outside the project folder/);
    await expect(run('add_or_change_reference', { file: 'gone.png' })).rejects.toThrow(`add_or_change_reference: there is no file ${join(root, 'gone.png')}`);
    writeFileSync(join(root, 'notes.png'), 'notes');
    await expect(run('add_or_change_reference', { file: 'notes.png' })).rejects.toThrow(/PNG or JPEG/);
    // A call refused for another reason leaves no copy behind.
    await expect(run('add_or_change_reference', { file: 'side.png', view: 'chosen', u: [1, 0, 0], v: [1, 0, 0] })).rejects.toThrow(/unit and square/);
    expect(readdirSync(join(root, 'references')).sort()).toEqual(['photo.jpg', 'side.png', 'top.png']);
    expect(s.doc!.companion.references.length).toBe(2);
  });

  it('render_view saves its picture', async () => {
    const r = await run('render_view', { view: 'top', size: 64, save: 'renders/top.png' });
    const saved = new Uint8Array(readFileSync(join(root, 'renders', 'top.png')));
    expect(saved).toEqual(r.images![0]!.png);
    expect(r.text).toContain(`Saved as ${join(root, 'renders', 'top.png')}.`);
    const again = await run('render_view', { views: ['left', 'top'], size: 64, save: 'renders/top.png' });
    expect(new Uint8Array(readFileSync(join(root, 'renders', 'top.png')))).toEqual(again.images![0]!.png);
    writeFileSync(join(root, 'list.png'), 'not a picture');
    await expect(run('render_view', { view: 'top', save: 'list.png' })).rejects.toThrow(/list\.png/);
    expect(readFileSync(join(root, 'list.png'), 'utf8')).toBe('not a picture');
    await expect(run('render_view', { view: 'top', save: '../top.png' })).rejects.toThrow(/outside the project folder/);
    await expect(run('render_view', { view: 'top', save: 'Ship.SoH' })).rejects.toThrow(/\.png/);
    expect(existsSync(join(base, 'top.png'))).toBe(false);
  });

  it('add_or_change_reference refuses a picture that is not there or can\'t be read, and a move of a locked plane', async () => {
    await expect(run('add_or_change_reference', { file: 'references/missing.png', view: 'left' })).rejects.toThrow(/there is no file/);
    await expect(run('add_or_change_reference', { file: 'references/photo.jpg', view: 'left' })).rejects.toThrow(/JPEG/);
    await expect(run('add_or_change_reference', { id: 'ref-1', width_ft: 50 })).rejects.toThrow('add_or_change_reference: ref-1 is locked; send locked: false first, or ask the user to unlock it');
    await run('add_or_change_reference', { id: 'ref-1', opacity: 0.8 }); expect(planeOf(s, 'ref-1').opacity).toBe(0.8);   // a locked plane's opacity still changes
    await expect(run('add_or_change_reference', { id: 'ref-9', opacity: 0.8 })).rejects.toThrow(/ref-1, ref-2/);
    await expect(run('add_or_change_reference', { id: 'ref-2', view: 'chosen', u: [1, 0, 0], v: [1, 0, 0] })).rejects.toThrow(/unit and square/);
    await expect(run('add_or_change_reference', { id: 'ref-2', remove: true, opacity: 1 })).rejects.toThrow(/remove/);
    await expect(run('add_or_change_reference', { id: 'ref-2', width_ft: 4, scale: { a: [0, 0], b: [1, 0], real_ft: 2 } })).rejects.toThrow(/add_or_change_reference: /);
    await expect(run('add_or_change_reference', { view: 'top' })).rejects.toThrow(/file/);
  });

  it('add_or_change_reference puts a new plane on the left view when no view is given, as the panel does', async () => {
    const r = await run('add_or_change_reference', { file: 'references/top.png' });
    expect(rooted(r.text, root)).toMatch(/^Added ref-3: <root>\/references\/top\.png, left side, /);
    expect(planeOf(s, 'ref-3').u).toEqual(api.referenceFrame('left').u);
  });

  it('add_or_change_reference with no design folder is refused', async () => {
    const bare = sessionWithNoFolder(); await expect(runOn(bare, 'add_or_change_reference', { file: 'references/top.png', view: 'top' })).rejects.toThrow(/has no folder yet/);
  });

  it('add_or_change_reference removes a plane and leaves its file', async () => {
    expect(rooted((await run('add_or_change_reference', { id: 'ref-2', remove: true })).text, root)).toBe('Removed ref-2; <root>/references/top.png stays in the folder.');
    expect(existsSync(join(root, 'references/top.png'))).toBe(true);
    expect(s.doc!.companion.references.map((p) => p.id)).toEqual(['ref-1']);
  });

  it('a design opened from outside the project folder still reaches its own references folder, and nothing else beside it', async () => {
    // outside: a folder in tmpdir() that is not under root, holding Other.SoH, references/side.png and notes.txt; the session's files are rootedFiles(root) with allow(outside/Other.SoH)
    const o = sessionOnOutsideDesign(); expect((await runOn(o, 'read_reference', { id: 'ref-1' })).images!.length).toBe(1);
    await expect(o.files.read(join(outside, 'notes.txt'))).rejects.toThrow();
  });

  it('read_reference returns the picture only when asked, scaled down', async () => {
    const r = await run('read_reference', { id: 'ref-1', size: 256 }); expect(r.images!.length).toBe(1); expect(pngWidth(r.images![0]!.png)).toBeLessThanOrEqual(256);
    expect(api.sharedBufferViews(r)).toEqual([]);   // PR #24's guard: the PNG bytes own their buffer
    expect(rooted(r.text, root).split('\n')[0]).toBe('ref-1: <root>/references/side.png, left side, 60.37 ft wide, center (0, 0, 3.94) ft, 50% opaque, locked, shown');
    await expect(run('read_reference', { id: 'ref-9' })).rejects.toThrow(/ref-1, ref-2/);
    await expect(run('read_reference', { id: 'ref-1', size: 32 })).rejects.toThrow(/64 to 1024/);
    rmSync(join(root, 'references', 'side.png'));
    await expect(run('read_reference', { id: 'ref-1' })).rejects.toThrow(`read_reference: ${join(root, 'references', 'side.png')} can't be read: `);
  });

  it('render_view with references draws the shown planes', async () => {
    const without = await run('render_view', { view: 'left' }); const withRefs = await run('render_view', { view: 'left', references: true });
    expect(withRefs.images![0]!.png).not.toEqual(without.images![0]!.png);
    rmSync(join(root, 'references', 'side.png'));
    const missing = await run('render_view', { view: 'left', references: true });
    expect(rooted(missing.text, root)).toMatch(/ref-1 \(<root>\/references\/side\.png\) was left out: it can't be read/);
  });

  it('render_view names the pictures it drew and the parts they cover', async () => {
    // ref-1 at x = 0 is inside the hull, so from the left the hull hides it.
    expect((await run('render_view', { view: 'left', references: true })).text).toContain('Reference pictures: ref-1 (left side, 50% opaque) drawn, unlit. They cover no part.');
    // Out at x = -40 it lies in front of the hull (which hides the fin from the left), at half opacity.
    const out = sessionOn(join(root, 'Ship.SoH'), { references: [{ ...planeLeft, origin: [-40, 0, 3.94] }] }, root, root);
    expect((await runOn(out, 'render_view', { view: 'left', references: true })).text)
      .toMatch(/Reference pictures: ref-1 \(left side, 50% opaque\) drawn, unlit\. They cover part 1 \(50% of its pixels, weighed by opacity\): a picture hides what it covers/);
    expect((await run('render_view', { view: 'left' })).text).not.toContain('Reference pictures');
  });

  it('render_view leaves out pictures past the image budget, and says so', async () => {
    // A PNG whose header says 8192 x 8192 (the whole budget on its own); it is never decoded.
    const huge = side.slice();
    new DataView(huge.buffer).setUint32(16, 8192); new DataView(huge.buffer).setUint32(20, 8192);
    writeFileSync(join(root, 'references', 'huge.png'), huge);
    const big: api.ReferencePlane = { ...planeLeft, id: 'ref-3', file: 'references/huge.png', locked: false };
    const o = sessionOn(join(root, 'Ship.SoH'), { references: [planeLeft, big] }, root, root);
    const r = await runOn(o, 'render_view', { view: 'left', references: true });
    expect(r.images!.length).toBe(1);
    expect(r.text).toContain('Reference pictures: ref-1 (left side, 50% opaque) drawn, unlit.');
    expect(rooted(r.text, root)).toContain('ref-3 (<root>/references/huge.png) was left out: with the pictures before it, they would come to more than 67,108,864 pixels once decoded, the most one render takes.');
  });

  it('compare_with_reference from the planes scores at the plane\'s scale, with no length given', async () => {
    const r = await run('compare_with_reference', { from_planes: true }); expect(r.text).toMatch(/left/); expect(r.images!.length).toBe(1);
    expect(r.text).toMatch(/left: silhouette score 0\.9/);
    await expect(run('compare_with_reference', { from_planes: true, references: [] })).rejects.toThrow(/compare_with_reference/);
    await run('add_or_change_reference', { file: 'references/side.png', view: 'left' });   // a second shown plane on the left view
    await expect(run('compare_with_reference', { from_planes: true })).rejects.toThrow('compare_with_reference: ref-1 and ref-3 are both on the left view; hide one');
    const none = sessionOn(join(root, 'Ship.SoH'), { references: [planeChosen] }, root, root);
    await expect(runOn(none, 'compare_with_reference', { from_planes: true })).rejects.toThrow('compare_with_reference: there is no shown reference plane on an axis view; set one with add_or_change_reference or the References panel');
    await expect(run('compare_with_reference', {})).rejects.toThrow(/references/);
  });
});

/** A gray picture, each pixel's gray from `at`. */
const drawn = (w: number, h: number, at: (x: number, y: number) => number): Uint8Array =>
  encodePng(w, h, Uint8Array.from({ length: 3 * w * h }, (_, i) => at(Math.floor(i / 3) % w, Math.floor(i / 3 / w))));
/** Black in the boxes [x0, y0, x1, y1] on white. */
const boxes = (w: number, h: number, ...of: [number, number, number, number][]): Uint8Array =>
  drawn(w, h, (x, y) => (of.some(([x0, y0, x1, y1]) => x >= x0 && x < x1 && y >= y0 && y < y1) ? 0 : 255));
const hulls = (...of: [number[], number[]][]): api.Design =>
  api.applyEdits(api.newDesign('spacecraft'), of.map(([lo, hi]) => api.addPartOfType('Hull', { faces: api.box(lo as never, hi as never) }))).design;
const scoreOf = (text: string, view: string): number => Number(new RegExp(`^${view}: silhouette score ([\\d.]+)`, 'm').exec(text)![1]);

describe('reference pictures as they are', () => {
  it('render_view draws a reference on a design with no parts', async () => {
    // 400 ft wide, far larger than the view of an empty design would be.
    const plane: api.ReferencePlane = { ...planeLeft, view: 'top', ...api.referenceFrame('top'), origin: [0, 0, 0], widthFt: 400, heightFt: 400, opacity: 1 };
    writeFileSync(join(root, 'references', 'side.png'), boxes(64, 64, [0, 0, 64, 64]));
    const o = sessionOn(join(root, 'Ship.SoH'), { references: [plane] }, root, root, api.newDesign('spacecraft'));
    /** The share of the picture that the references change. */
    const changed = async (args: object): Promise<number> => {
      const [a, b] = [true, false].map((references) => runOn(o, 'render_view', { ...args, references, size: 64 }));
      const [p, q] = [await a!, await b!].map((r) => api.readPicture(r.images![0]!.png).pixels);
      let n = 0;
      for (let i = 0; i < p!.length; i += 4) if (p![i] !== q![i]) n++;
      return n / (p!.length / 4);
    };
    expect(await changed({ view: 'top' })).toBeGreaterThan(0.6);
    expect(await changed({ view: 'bottom' })).toBeGreaterThan(0.6);
    expect(await changed({ views: ['top', 'bottom'] })).toBeGreaterThan(0.3);
    expect(await changed({ camera: { eye: [0, 0, 900], target: [0, 0, 0], up: [0, 1, 0], orthoHeight: 800 } })).toBeGreaterThan(0.2);
  });

  it("a bottom plane has starboard on the picture's left, and compare scores it", async () => {
    // A hull with a block to starboard at the stern, drawn from below at 4 pixels a foot, and the same picture mirrored.
    const d = hulls([[-10, -20, -5], [10, 20, 5]], [[10, -20, -5], [20, -10, 5]]);
    writeFileSync(join(root, 'references', 'below.png'), boxes(140, 180, [50, 10, 130, 170], [10, 130, 50, 170]));
    writeFileSync(join(root, 'references', 'mirrored.png'), boxes(140, 180, [10, 10, 90, 170], [90, 130, 130, 170]));
    const compared = async (file: string, more: object = {}): Promise<string> => {
      const o = sessionOn(join(root, 'Ship.SoH'), {}, root, root, d);
      const added = await runOn(o, 'add_or_change_reference', { file: `references/${file}`, view: 'bottom', width_ft: 35 });
      expect(rooted(added.text, root)).toMatch(/^Added ref-1: <root>\/references\/\w+\.png, bottom side, 35 ft wide, /);
      expect([planeOf(o, 'ref-1').u, planeOf(o, 'ref-1').v]).toEqual([[-1, 0, 0], [0, 1, 0]]);
      return (await runOn(o, 'compare_with_reference', { from_planes: true, ...more })).text;
    };
    const text = await compared('below.png');
    expect(scoreOf(text, 'bottom')).toBeGreaterThan(0.99);
    expect(text).toContain('seen from below, nose up the picture');
    expect(text).not.toContain('Left out');
    expect(scoreOf(await compared('below.png', { by_place: true }), 'bottom')).toBeGreaterThan(0.99);
    expect(scoreOf(await compared('mirrored.png'), 'bottom')).toBeLessThan(0.9);
    // The picture that render_view gives from below is one of that side.
    writeFileSync(join(root, 'own.png'), api.render(d, { view: 'bottom', textures: 'flat', labels: false, outlines: false, size: 800 }));
    const own = await runOn(sessionOn(join(root, 'Ship.SoH'), {}, root, root, d), 'compare_with_reference', { references: [{ view: 'bottom', path: 'own.png' }], length_ft: 40 });
    expect(scoreOf(own.text, 'bottom')).toBeGreaterThan(0.97);
  });

  it('the answer says how far the reference was moved', async () => {
    // A hull 200 ft long, and two drawings of 208 ft at 4 pixels a foot, nose up: longer aft over 10 of the 40 ft of width, and over all of it.
    const o = sessionOn(join(root, 'Ship.SoH'), {}, root, root, hulls([[-20, -100, 0], [20, 100, 20]]));
    writeFileSync(join(root, 'nub.png'), boxes(200, 880, [20, 20, 180, 820], [80, 820, 120, 852]));
    writeFileSync(join(root, 'long.png'), boxes(200, 880, [20, 20, 180, 852]));
    const fit = (path: string) => runOn(o, 'compare_with_reference', { references: [{ view: 'top', path }], length_ft: 208 });
    /** The pixels of the overlay that only the design covers. */
    const blue = (png: Uint8Array): number => {
      const p = api.readPicture(png).pixels;
      let n = 0;
      for (let i = 0; i < p.length; i += 4) if (p[i] === 0 && p[i + 2] === 255) n++;
      return n;
    };
    const nub = await fit('nub.png');
    expect(nub.text).toContain('with the reference 4.0 ft farther aft than center on center; the score is center on center.');
    expect(nub.text).toContain('The reference reaches 8.0 ft farther aft than the ship from x -5 to 5.');
    expect(blue(nub.images![0]!.png)).toBe(0);
    // Center on center, 7,880 square feet are in both and 8,200 in either.
    expect(scoreOf(nub.text, 'top')).toBeCloseTo(7880 / 8200, 2);
    const long = await fit('long.png');
    expect(long.text).toContain('The lengths differ by 8.0 ft and neither end agrees better, so each end shows half of it.');
    expect(long.text).not.toContain('farther aft than center on center');
    expect(long.text).toContain('The reference reaches 4.0 ft farther aft than the ship');
    expect(long.text).toContain('The reference reaches 4.0 ft farther forward than the ship');
  });

  // A hull 200 ft long and 20 ft high, drawn from starboard at 4 pixels a foot.
  const SIDE = [20, 20, 820, 100] as const;
  const sideOf = (gray: (x: number, y: number, ship: boolean) => number): Uint8Array =>
    drawn(840, 120, (x, y) => gray(x, y, x >= SIDE[0] && y >= SIDE[1] && x < SIDE[2] && y < SIDE[3]));
  const long = (): Session => sessionOn(join(root, 'Ship.SoH'), {}, root, root, hulls([[-20, -100, 0], [20, 100, 20]]));

  it('a pale end of a drawing is warned about', async () => {
    // The foremost 40 ft are a gray near the white of the paper.
    const png = sideOf((x, _, ship) => (!ship ? 255 : x >= 660 ? 240 : 0));
    writeFileSync(join(root, 'pale.png'), png);
    writeFileSync(join(root, 'references', 'pale.png'), png);
    const o = long();
    const fit = async (more: object = {}): Promise<string> => (await runOn(o, 'compare_with_reference', { references: [{ view: 'right', path: 'pale.png' }], length_ft: 200, ...more })).text;
    const text = await fit();
    expect(text).toContain('Warning: the right reference has pale places past the shape that was read: 40.0 ft at the right.');
    // The contrast it names reads the whole drawing.
    const contrast = Number(/Contrast ([\d.]+) reads them/.exec(text)![1]);
    const read = await fit({ contrast });
    expect(scoreOf(read, 'right')).toBeGreaterThan(0.99);
    expect(read).not.toContain('pale');
    // On a plane the drawing keeps its scale. All of it is laid on the ship, so the end that is pale is the one told, and the other matches.
    await runOn(o, 'add_or_change_reference', { file: 'references/pale.png', view: 'right', width_ft: 210 });
    const plane = (await runOn(o, 'compare_with_reference', { from_planes: true })).text;
    expect(plane).toMatch(/The ship reaches 40\.0 ft farther forward than the reference from z \S+ to \S+ \(the drawing is pale there\)\./);
    expect(plane).not.toContain('farther aft than the reference');
    expect(plane).not.toContain('scaled without them');
  });

  it('a grainy scan is not', async () => {
    let seed = 7;
    const random = (): number => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
    const grains = Array.from({ length: 840 * 120 }, () => Math.round(random() * 14));
    writeFileSync(join(root, 'scan.png'), sideOf((x, y, ship) => (ship ? grains[y * 840 + x]! : 255 - grains[y * 840 + x]!)));
    const o = long();
    const fit = async (more: object = {}): Promise<string> => (await runOn(o, 'compare_with_reference', { references: [{ view: 'right', path: 'scan.png' }], length_ft: 200, ...more })).text;
    const text = await fit();
    expect(scoreOf(text, 'right')).toBeGreaterThan(0.99);
    expect(text).not.toContain('pale');
    // The grain is enough to read as ship at a quarter of the contrast.
    expect(scoreOf(await fit({ contrast: 10 }), 'right')).toBeLessThan(0.99);
  });
});

describe('the edit-mode selection', () => {
  it('get_selection gives the element selector, short or whole', async () => {
    s.view = { selection: { parts: [1], active: 1, elements: { part: 1, mode: 'faces', selector: { faces: [3, 4] }, count: 2 } }, camera };
    expect((await run('get_selection', {})).text).toContain('In edit mode on part 1 (Hull): 2 faces selected: {"faces":[3,4]}');
    s.view.selection.elements = { part: 1, mode: 'faces', selector: { faces: range(412) }, count: 412 };
    expect((await run('get_selection', {})).text).toContain('412 faces selected. Call get_selection with full: true');
    expect((await run('get_selection', { full: true })).text).toContain('"faces":[0,1,2');
    s.view.selection.elements = { part: 1, mode: 'faces', selector: { like: [3], by: 'paint' }, count: 412 };
    expect((await run('get_selection', {})).text).toContain('In edit mode on part 1 (Hull): 412 faces selected: {"like":[3],"by":"paint"}');
    s.view.selection.elements = { part: 1, mode: 'points', selector: { points: [[10, 20, 5]] }, count: 1 };
    expect((await run('get_selection', {})).text).toContain('In edit mode on part 1 (Hull): 1 point selected: {"points":[[10,20,5]]}');
    s.view.selection.elements = null;
    expect((await run('get_selection', {})).text).toBe('The user has selected part 1 (Hull); the last one picked is 1.');
  });
});

describe('measure and list_parts', () => {
  it('measure gives an angle with a corner, and keeps its other text', async () => {
    expect((await run('measure', { from: [0, 0, 0], to: [0, 4, 0], corner: [0, 0, 3] })).text.split('\n')).toEqual([
      'Distance 4 ft from (0, 0, 0) to (0, 4, 0) (x 0, y 4, z 0).', 'Angle 53.13° at (0, 0, 3) between (0, 0, 0) and (0, 4, 0).']);   // the number formats as measure's own num() and point() give them
    // The brief wrote 90.00° for the case above; at (0, 0, 3) the sides are 3 and 5 ft long with a dot product of 9, so
    // the angle is acos(9 / 15) = 53.13°. A right angle, with the corner at the origin:
    expect((await run('measure', { from: [0, 0, 3], to: [0, 4, 0], corner: [0, 0, 0] })).text.split('\n')[1]).toBe('Angle 90.00° at (0, 0, 0) between (0, 0, 3) and (0, 4, 0).');
    await expect(run('measure', { from: [0, 0, 0], to: [1, 0, 0], corner: [0, 0, 0] })).rejects.toThrow(/apart from both ends/);
    await expect(run('measure', { corner: [0, 0, 0] })).rejects.toThrow(/from and to/);
  });

  it('measure with no field gives the bounds without running the checks', async () => {
    const checkNow = vi.spyOn(s, 'checkNow'); const t = (await run('measure', {})).text;
    expect(t).toMatch(/^Design bounds, hull: /); expect(checkNow).not.toHaveBeenCalled();
  });

  it('list_parts by material: a slot, or every slot a part uses', async () => {
    // Task 1's d2, in short: part 1 on slots 2 and 14 (and 15 shown as 14), part 2 on 2 and 9, part 3 on 9, part 4 a door on 14.
    let d2 = api.newDesign('spacecraft', 'Similar test');
    d2 = api.applyEdits(d2, [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) }),
      api.setFaceAttributes(1, [0, 1, 2], { texIndex: 2 }),
      api.setFaceAttributes(1, [3, 4, 5], { texIndex: 14 }),
      api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 1]) }),
      api.setFaceAttributes(2, [0, 1, 2], { texIndex: 2 }),
      api.setFaceAttributes(2, [3, 4, 5], { texIndex: 9 }),
      api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) }),
      api.setFaceAttributes(3, 'all', { texIndex: 9 }),
    ]).design;
    s = sessionOn(null, {}, root, root, d2);
    expect((await run('list_parts', { like_part: 2 })).text).toMatch(/^3 parts sharing a material with part 2\./);
    expect((await run('list_parts', { material: 9 })).text).toMatch(/^2 parts on slot 9\./);
    expect((await run('list_parts', { material: 9 })).text.split('\n').slice(1).map((l) => l.split(' ')[0])).toEqual(['2', '3']);
    await expect(run('list_parts', { material: 15 })).rejects.toThrow(/0 to 14/); await expect(run('list_parts', { material: 9, like_part: 2 })).rejects.toThrow(/list_parts/);
    await expect(run('list_parts', { like_part: 99 })).rejects.toThrow(/99/);
  });
});

describe('live symmetry on Claude\'s edits', () => {
  beforeEach(() => {
    s = sessionOn(join(root, 'Ship.SoH'), { references: [planeLeft, planeChosen], symmetry: { 1: LIVE } }, root, root);
  });

  it('a call with its own edit_with_symmetry beside a live part runs as given, and says so', async () => {   // the session's own text; the app's answer puts any hand note first
    /* the companion has symmetry on part 1; a withSymmetry on part 2 in the same call */
    const ownWithSymmetryOn2 = api.withSymmetry([{ part: 2, axis: 'y', at: 0, keep: 'positive' }], [api.setFaceAttributes(2, 'all', { texIndex: 1 })]);
    const moveOnPart1 = api.moveElements(1, { points: [[10, 20, 5]] }, api.translation([0, 0, 1]));
    const r = await run('apply_edits', { edits: [ownWithSymmetryOn2, moveOnPart1] });
    expect(r.text.startsWith("Part 1 has live symmetry on, but this call has its own edit_with_symmetry, so it ran as given; check the part's halves.")).toBe(true);
    expect(pointsOf(s.doc!.design, 1)).not.toContainEqual([-10, 20, 6]);
  });

  it('Claude\'s edit on a part with live symmetry runs with it, and says so', async () => {
    /* the companion has symmetry on part 1 at x = 0 */
    const rightCorner = [10, 20, 5], movedRightCorner = [10, 20, 6];
    const r = await run('move_elements', { id: 1, elements: { points: [rightCorner] }, matrix: api.translation([0, 0, 1]) });
    expect(r.text.startsWith('Part 1 has live symmetry on (x = 0 ft, +x kept), so this ran with it.')).toBe(true);
    expect(pointsOf(s.doc!.design, 1)).toContainEqual(mirrorX(movedRightCorner));
    // A part with no entry runs as given, with no line about it.
    const fin = await run('move_elements', { id: 2, elements: { points: [[14, 2, 2]] }, matrix: api.translation([0, 0, 1]) });
    expect(fin.text).not.toMatch(/live symmetry/);
  });

  it('an edit on the far half is mirrored onto the kept half, so the part changes symmetrically', async () => {
    // [-10, 20, 5] is on the -x half, which live symmetry rebuilds from +x. Its move out and up lands as asked, and the
    // +x corner moves the mirror way.
    expect(s.doc!.canUndo).toBe(false);
    const r = await run('move_elements', { id: 1, elements: { points: [[-10, 20, 5]] }, matrix: api.translation([-1, 0, 1]) });
    const pts = pointsOf(s.doc!.design, 1);
    expect(pts).toContainEqual([-11, 20, 6]); expect(pts).toContainEqual([11, 20, 6]);
    expect(pts).not.toContainEqual([-10, 20, 5]); expect(pts).not.toContainEqual([10, 20, 5]);
    expect(s.doc!.canUndo).toBe(true);
    // The answer names the kept side and what was edited in place of the points named.
    expect(r.text.split('\n').slice(0, 2)).toEqual([
      'Part 1 has live symmetry on (x = 0 ft, +x kept), so this ran with it.',
      'The elements named are on the -x half, which is rebuilt from the +x half, so their mirrors on the +x half were edited (the move mirrored too), and the -x half follows.',
    ]);
    // A face given by index on the far half is mirrored too: the -x end face pushed out 1 ft takes the +x one with it.
    const topo = api.meshTopology(api.facesOf(s.doc!.design, 1));
    const far = topo.faces.findIndex((f) => f.every((i) => topo.points[i]![0]! < -9));
    await run('move_elements', { id: 1, elements: { faces: [far] }, matrix: api.translation([-1, 0, 0]) });
    const ends = pointsOf(s.doc!.design, 1);
    expect(ends).toContainEqual([-11, -20, -5]); expect(ends).toContainEqual([11, -20, -5]);
  });

  it('a delete on the far half is mirrored onto the kept half, so both ends go', async () => {
    const topo = api.meshTopology(api.facesOf(s.doc!.design, 1));
    const far = topo.faces.findIndex((f) => f.every((i) => topo.points[i]![0]! < -9));
    const r = await run('delete_elements', { id: 1, elements: { faces: [far] } });
    expect(r.text).toContain('their mirrors on the +x half were edited');
    const after = api.meshTopology(api.facesOf(s.doc!.design, 1));
    // Neither end face is left; the four sides, rebuilt from the +x half, still reach both ends.
    expect(after.faces.some((f) => f.every((i) => after.points[i]![0]! < -9))).toBe(false);
    expect(after.faces.some((f) => f.every((i) => after.points[i]![0]! > 9))).toBe(false);
    expect(after.points.some((p) => p[0] === -10) && after.points.some((p) => p[0] === 10)).toBe(true);
  });

  it('an extrude on the far half is mirrored onto the kept half, its offset too, so both sides grow a fin', async () => {
    // The -x top edge, grown 1 ft out along -x: its mirror is the +x top edge grown along +x, and the -x half follows.
    const r = await run('extrude_edges', { id: 1, elements: { edges: [{ a: [-10, -20, 5], b: [-10, 20, 5] }] }, opts: { offset: [-1, 0, 0] } });
    expect(r.text).toContain('their mirrors on the +x half were edited (the move mirrored too)');
    const pts = pointsOf(s.doc!.design, 1);
    for (const p of [[-11, -20, 5], [-11, 20, 5], [11, -20, 5], [11, 20, 5]]) expect(pts).toContainEqual(p);
  });

  it('a face by index on the far half is mirrored in a later edit of the same call too', async () => {
    // Edit 1 moves the whole +x end out 1 ft; edit 2 pushes the -x end face (by index) out 1 ft. The faces keep their
    // corners, so the -x end's index is matched to the +x end through the part as it was, and both ends move again.
    const topo = api.meshTopology(api.facesOf(s.doc!.design, 1));
    const far = topo.faces.findIndex((f) => f.every((i) => topo.points[i]![0]! < -9));
    const r = await run('apply_edits', { edits: [
      api.moveElements(1, { points: [[10, -20, -5], [10, -20, 5], [10, 20, 5], [10, 20, -5]] }, api.translation([1, 0, 0])),
      api.moveElements(1, { faces: [far] }, api.translation([-1, 0, 0])),
    ] });
    const pts = pointsOf(s.doc!.design, 1);
    for (const p of [[12, -20, -5], [12, 20, 5], [-12, -20, -5], [-12, 20, 5]]) expect(pts).toContainEqual(p);
    expect(pts.some((p) => Math.abs(p[0]!) === 10 || Math.abs(p[0]!) === 11)).toBe(false);
    expect(r.text).toContain('their mirrors on the +x half were edited (the move mirrored too)');
  });

  it("the reviewer's probe: a far face by index after an edit that renumbers the faces is refused, with no undo step", async () => {
    // Edit 1 lifts one +x corner, which splits the top into two triangles, so the faces after it are numbered anew and
    // the +x end no longer mirrors the -x end. Edit 2's -x end face can't be matched soundly, so nothing runs.
    const topo = api.meshTopology(api.facesOf(s.doc!.design, 1));
    const far = topo.faces.findIndex((f) => f.every((i) => topo.points[i]![0]! < -9));
    const before = s.doc!.design;
    await expect(run('apply_edits', { edits: [
      api.moveElements(1, { points: [[10, 20, 5]] }, api.translation([0, 0, 0.5])),
      api.moveElements(1, { faces: [far] }, api.translation([-1, 0, 0])),
    ] })).rejects.toThrow("edit 2: part 1 has live symmetry on (x = 0 ft, +x kept). Its faces named by index on the -x half can't be matched to the +x half after the earlier edits in this call, so nothing was changed. Name the +x faces instead, or send this edit in its own call.");
    expect(s.doc!.design).toBe(before); expect(s.doc!.canUndo).toBe(false);
  });

  it('a far face by index that a later edit can no longer match to the kept half is refused, with no undo step', async () => {
    // Edit 1 lifts the whole +x end, so the -x end face of edit 2 has no mirror on the +x half any more, and its index
    // can't be matched through the part as it was either, since edit 1 renumbered it (an inset). Nothing runs.
    const topo = api.meshTopology(api.facesOf(s.doc!.design, 1));
    const near = topo.faces.findIndex((f) => f.every((i) => topo.points[i]![0]! > 9));
    const far = topo.faces.findIndex((f) => f.every((i) => topo.points[i]![0]! < -9));
    const before = s.doc!.design;
    await expect(run('apply_edits', { edits: [
      api.inset(1, { faces: [near] }, { width: 1 }),
      api.moveElements(1, { faces: [far] }, api.translation([-1, 0, 0])),
    ] })).rejects.toThrow(/^edit 2: part 1 has live symmetry on \(x = 0 ft, \+x kept\)\. Its faces named by index on the -x half can't be matched to the \+x half after the earlier edits in this call, so nothing was changed\./);
    expect(s.doc!.design).toBe(before); expect(s.doc!.canUndo).toBe(false);
  });

  it('an edit on the far half that live symmetry would undo is refused, with no undo step', async () => {
    const before = s.doc!.design;
    await expect(run('apply_edits', { edits: [api.slicePart(1, { point: [-5, 0, 0], normal: [1, 0, 0] }, { mode: 'split' })] })).rejects.toThrow(/changes only the -x half of part 1, which symmetry rebuilds from the \+x half; edit the \+x half/);
    expect(s.doc!.design).toBe(before); expect(s.doc!.canUndo).toBe(false);
  });

  it('get_part says when live symmetry is on', async () => {
    expect((await run('get_part', { id: 1 })).text).toContain('Live symmetry: on (x = 0 ft, +x kept).');
    expect((await run('get_part', { id: 2 })).text).not.toContain('Live symmetry');
    // In feet, as every other number the tools give: an off-centre plane reads as Claude's coordinates do.
    const off = sessionOn(join(root, 'Ship.SoH'), { symmetry: { 1: { axis: 'y', at: 5, keep: 'negative' } } }, root, root);
    expect((await runOn(off, 'get_part', { id: 1 })).text).toContain('Live symmetry: on (y = 5 ft, -y kept).');
  });
});

describe('add_reference_from_url (1b-2b Task 16)', () => {
  it('is refused in the standalone server, which has no way to ask the user, and says to use the app', async () => {
    expect(s.fetchPictures).toBeNull();
    await expect(run('add_reference_from_url', { urls: ['https://a.test/side.png'] })).rejects.toThrow(/add_reference_from_url: .*Drydock app/);
  });

  it('hands the links and the view to the host and answers one line a link', async () => {
    const asked: [readonly string[], api.ReferenceView][] = [];
    s.fetchPictures = async (urls, view) => {
      asked.push([urls, view]);
      return ['https://a.test/side.png: added as references/side.png.', 'http://b.test/x.png isn\'t an https link, so it wasn\'t downloaded.'];
    };
    const r = await run('add_reference_from_url', { urls: ['https://a.test/side.png', 'http://b.test/x.png'], view: 'top' });
    expect(asked).toEqual([[['https://a.test/side.png', 'http://b.test/x.png'], 'top']]);
    expect(r.text.split('\n')).toHaveLength(2);
    await run('add_reference_from_url', { urls: ['https://a.test/side.png'] });
    expect(asked[1]![1]).toBe('left');
  });

  it('checks its input: 1 to 10 links, a view of the six', async () => {
    s.fetchPictures = async () => [];
    await expect(run('add_reference_from_url', { urls: [] })).rejects.toThrow(/1 to 10/);
    await expect(run('add_reference_from_url', { urls: range(11).map((i) => `https://a.test/${i}.png`) })).rejects.toThrow(/1 to 10/);
    await expect(run('add_reference_from_url', { urls: [''] })).rejects.toThrow(/1 to 10/);
    await expect(run('add_reference_from_url', { urls: ['https://a.test/x.png'], view: 'chosen' })).rejects.toThrow(/view/);
  });
});

describe("render_view and Sketch parts' images", () => {
  /** The sample with a Sketch storing `stored` on its top. */
  function withSketch(stored: string): api.Design {
    let d = api.loadDesign(sample);
    d = api.applyEdit(d, api.addPartOfType('Sketch' as never, { at: [0, 0, 30], facing: [0, 0, 1] } as never)).design;
    const id = d.parts.at(-1)!.id;
    const text = new Uint8Array(4 + 2 * stored.length);
    const v = new DataView(text.buffer);
    v.setUint32(0, 2 * stored.length);
    [...stored].forEach((c, i) => v.setUint16(4 + 2 * i, c.charCodeAt(0)));
    return { ...d, parts: d.parts.map((p) => (p.id === id ? { ...p, suffix: text } : p)) } as api.Design;
  }
  const png = api.render(api.newDesign('spacecraft', 'x'), { size: 16, labels: false });

  it('render_view draws a sketch inside the project folder and refuses one outside', async () => {
    writeFileSync(join(root, 'plan.png'), png);
    writeFileSync(join(outside, 'plan.png'), png);
    const inside = sessionOn(join(root, 'Ship.SoH'), {}, root, root, withSketch(join(root, 'plan.png')));
    const away = sessionOn(join(root, 'Ship.SoH'), {}, root, root, withSketch(join(outside, 'plan.png')));
    const read = vi.spyOn(away.files, 'read');
    const a = await runOn(inside, 'render_view', { view: 'top', look: 'edit', size: 64 });
    const b = await runOn(away, 'render_view', { view: 'top', look: 'edit', size: 64 });
    expect(a.text).not.toMatch(/Sketch part/);
    // Refused by the file access (outside the project folder): the plain faces show, and the note names only the file.
    expect(read).toHaveBeenCalled();
    await expect(read.mock.results[0]!.value).rejects.toThrow(/outside the project folder/);
    expect(Buffer.compare(Buffer.from(a.images![0]!.png), Buffer.from(b.images![0]!.png))).not.toBe(0);
  });

  it("render_view's icon_parts picks the set, and defaults to the window's", async () => {
    const d = api.applyEdit(api.loadDesign(sample), api.addPartOfType('BerthCapt', { at: [0, 0, 30], facing: [1, 0, 0] } as never)).design;
    const on = sessionOn(join(root, 'Ship.SoH'), {}, root, root, d);
    const ours = await runOn(on, 'render_view', { view: 'top', look: 'edit', size: 64 });
    const game = await runOn(on, 'render_view', { view: 'top', look: 'edit', size: 64, icon_parts: 'game' });
    expect(Buffer.compare(Buffer.from(ours.images![0]!.png), Buffer.from(game.images![0]!.png))).not.toBe(0);
    on.view = { selection: { parts: [], active: null }, camera, iconParts: 'game' };
    const fromWindow = await runOn(on, 'render_view', { view: 'top', look: 'edit', size: 64 });
    expect(Buffer.compare(Buffer.from(fromWindow.images![0]!.png), Buffer.from(game.images![0]!.png))).toBe(0);
    await expect(runOn(on, 'render_view', { view: 'top', icon_parts: 'mine' })).rejects.toThrow(/icon_parts/);
  });
});
