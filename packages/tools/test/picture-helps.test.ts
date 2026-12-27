// SPDX-License-Identifier: MIT
// render_view's ruler, kept cameras, before and after, and the pictures of a join.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools, viewTools } from '../src/index';
import { questions } from '../src/questions';
import { Session } from '../src/session';
import { ToolRefused, type ToolResult } from '../src/tool';

/** A hull box with a second one 1 ft into its right side, and a third far off. */
const design = api.applyEdits(api.newDesign('spacecraft', 'Sample'), [
  api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
  api.addPartOfType('Hull', { faces: api.box([9, -2, -2], [14, 2, 2]) }),
  api.addPartOfType('Hull', { faces: api.box([30, -2, -2], [34, 2, 2]) }),
]).design;

let s: Session;
beforeEach(() => {
  const doc = new api.DesignDocument(design as never, { companion: api.EMPTY_COMPANION } as never);
  s = new Session(rootedFiles(null));
  s.attach(doc, null, { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
});

const run = (name: string, args: unknown): Promise<ToolResult> => [...tools, ...viewTools].find((t) => t.name === name)!.handler(s, args);
const render = (args: unknown): Promise<ToolResult> => run('render_view', args);
const size = (r: ToolResult): readonly number[] => api.pngSize(r.images![0]!.png);

describe('the ruler', () => {
  it("counts in the ship's own numbers along an axis", async () => {
    expect((await render({ view: 'left', ruler: true, size: 512 })).text).toContain('Ruler: y along the bottom, z up the left side');
  });
  it('draws no marks with perspective', async () => {
    expect((await render({ camera: { eye: [-100, 0, 20], target: [0, 0, 0] }, ruler: true })).text).toContain('No ruler');
  });
});

describe('kept cameras', () => {
  it('keeps one under a name and draws from it again', async () => {
    const camera = { eye: [-100, 0, 20], target: [0, 0, 0], orthoHeight: 50 };
    const first = await render({ camera, camera_name: ' side ', size: 256 });
    const again = await render({ camera_name: 'side', size: 256 });
    expect(again.images![0]!.png).toEqual(first.images![0]!.png);
    expect(again.text).toContain('kept as "side"');
  });
  it('refuses a name not kept, naming those there are', async () => {
    await render({ view: 'top', camera_name: 'plan', size: 128 });
    await expect(render({ camera_name: 'nose' })).rejects.toThrow(/"nose".*"plan"/);
  });
  it('keeps 50 at most, the oldest going first', async () => {
    for (let i = 0; i <= 50; i++) await render({ view: 'top', camera_name: `c${i}`, size: 64 });
    expect(s.cameras.size).toBe(50);
    expect(s.cameras.has('c0')).toBe(false);
  });
});

describe('before and after', () => {
  it('is refused without a change', async () => {
    await expect(render({ before_after: true })).rejects.toThrow(ToolRefused);
  });
  it('shows both from one camera in one picture', async () => {
    s.lastChange = { before: s.pairNow(s.doc!), what: 'Change', changed: [2] };
    const r = await render({ before_after: true, view: 'left', size: 256 });
    expect(r.text).toContain('Before (left) and after (right)');
    expect(r.text).toContain('part 2');
    expect(size(r)[0]).toBeGreaterThanOrEqual(512);
  });
});

describe('the pictures of a join', () => {
  afterEach(() => void vi.restoreAllMocks());
  it('draws two parts from both sides in two colors', async () => {
    const r = await render({ join: { parts: [1, 2] }, size: 256 });
    expect(r.images).toHaveLength(1);
    expect(size(r)[0]).toBeGreaterThanOrEqual(512);
    expect(r.text).toContain('Part colors: part 1 blue, part 2 yellow.');
  });
  it('never says nothing is wrong while pairs were not looked at', async () => {
    vi.spyOn(questions, 'joins').mockReturnValue({ added: [], resolved: 0, known: 0, left: 3, skipped: [] });
    const r = await render({ join: { parts: [1, 2] }, size: 256 });
    expect(r.text).not.toContain('nothing wrong');
    expect(r.text).toContain("3 pairs of parts weren't looked at");
  });
  /** Boxes as Hull parts 1, 2, ... */
  const ship = (...boxes: (readonly [api.Vec3, api.Vec3])[]): void => {
    const d = api.applyEdits(api.newDesign('spacecraft', 'Boxes'), boxes.map(([a, b]) => api.addPartOfType('Hull', { faces: api.box(a, b) }))).design;
    s = new Session(rootedFiles(null));
    s.attach(new api.DesignDocument(d as never, { companion: api.EMPTY_COMPANION } as never), null, { companionUnreadable: false });
  };
  it('says how far a place is from the one asked for', async () => {
    expect((await render({ join: { parts: [1, 2], at: [9999, 0, 0] }, size: 128 })).text).toContain('(9999.0, 0.0, 0.0)');
    expect((await render({ join: { parts: [1, 2], at: [10, 2, 0] }, size: 128 })).text).not.toContain('asked');
  });
  it('shows a narrow gap, with its width', async () => {
    ship([[0, 0, 0], [10, 10, 10]], [[10.3, 0, 0], [20, 10, 10]]);
    const r = await render({ join: { parts: [1, 2] }, size: 128 });
    expect(r.images).toHaveLength(1);
    expect(r.text).toContain('0.30 ft apart');
  });
  it('marks faces in one plane', async () => {
    ship([[20, 0, 0], [30, 10, 4]], [[28, 2, 1], [34, 8, 4]]);
    const marked = await render({ join: { parts: [1, 2] }, size: 256 });
    expect(marked.text).toContain('same plane');
    const place = questions.joinPlace(s.pairNow(s.doc!), 1, 2, null);
    expect(place.marks.length).toBeGreaterThan(3);
    vi.spyOn(questions, 'joinPlace').mockReturnValue({ ...place, marks: [] });
    expect((await render({ join: { parts: [1, 2] }, size: 256 })).images![0]!.png).not.toEqual(marked.images![0]!.png);
  });
  it('says what it takes in the words of the call', async () => {
    await expect(run('see_join', { parts: [1] })).rejects.toThrow(/^see_join: parts must/);
    await expect(run('see_join', { parts: [1, 2], size: 3 })).rejects.toThrow(/^see_join: size must.*16.*4096/);
    await expect(run('see_section', {})).rejects.toThrow(/^see_section: needs/);
  });
  it('refuses two parts that do not meet with their distance', async () => {
    await expect(render({ join: { parts: [1, 3] } })).rejects.toThrow(/don't meet/);
  });
});
