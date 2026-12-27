// SPDX-License-Identifier: MIT
// What Claude is told a cut did, and the shape 'twisted' to build and to cut with. The cases by shape are in rust/src/build/hull/cut_told.rs and twisted.rs.
import { beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';

type P = readonly [number, number, number];
type Shape = { readonly shape: string; readonly args: readonly unknown[] };
const box = (min: P, max: P): Shape => ({ shape: 'box', args: [min, max] });
const SLAB = box([-10, 0, 0], [10, 30, 10]);
const HOLE = box([-8, 2, -2], [-4, 6, 12]);
const POCKET = box([2, 10, 6], [6, 16, 12]);

let s: Session;
beforeEach(async () => {
  s = new Session(rootedFiles('.'));
  await call('new_design', {});
});

/** The lines a tool's answer ends with: the change's notes and what Claude alone is told. */
async function call(name: string, input: unknown): Promise<readonly string[]> {
  const r = await tools.find((t) => t.name === name)!.handler(s, JSON.parse(JSON.stringify(input)) as never);
  return r.warnings ?? [];
}
const add = (...shapes: Shape[]) => call('add_part_of_type', { type: 'Hull', geom: { faces: { shapes } } });
const cut = (cutter: Shape | { readonly part: number }, mode = 'subtract') => call('cut_part', { id: 1, cutter: 'part' in cutter ? cutter : { shapes: [cutter] }, opts: { mode } });
const design = (): api.Design => s.requireDoc('test').design as api.Design;
const problems = (): readonly string[] => api.checkDesign(design()).problems.map((p) => p.id);

/** The volume inside a part's faces, whose triangles run clockwise seen from outside. */
function volume(part: number): number {
  let v = 0;
  for (const f of api.facesOf(design(), part)) {
    for (const t of f.tris) {
      const [a, b, c] = t.map((x) => x.pos as unknown as P) as [P, P, P];
      v -= a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
  }
  return v / 6;
}

describe('what a cut did', () => {
  beforeEach(() => add(SLAB));

  it('a hole goes through', async () => {
    expect(await cut(HOLE)).toContain('Goes through.');
  });

  it('a pocket says how deep it is and what is left, and where', async () => {
    expect(await cut(POCKET)).toContain('Stops 4.0 ft deep; 6.0 ft left behind it at the thinnest, at (4.0, 13.0, 6.0).');
  });

  it('a pocket with 0.5 ft left says so', async () => {
    expect(await cut(box([2, 10, 0.5], [6, 16, 12]), 'pocket')).toContain('Stops 9.5 ft deep; 0.50 ft left behind it at the thinnest, at (4.0, 13.0, 0.5).');
  });

  it('is told by apply_edits and run_script too, and for a cutter that is a part', async () => {
    const edit = { op: 'cutPart', args: [1, { shapes: [POCKET] }, { mode: 'subtract' }] };
    expect((await call('apply_edits', { label: 'cut', edits: [edit] })).join('\n')).toContain('Stops 4.0 ft deep; ');
    expect((await call('run_script', { description: 'cut', code: `api.cutPart(1, ${JSON.stringify({ shapes: [HOLE] })}, { mode: 'hole' });` })).join('\n')).toContain('Goes through.');
    await add(box([-8, 20, 7], [-4, 24, 12]));
    expect((await cut({ part: 2 })).join('\n')).toContain('Stops 3.0 ft deep; 7.0 ft left behind it');
  });

  it('nothing is told of a union, or of the part kept only inside the cutter', async () => {
    const told = /Goes through|Stops /;
    expect((await cut(POCKET, 'union')).join('\n')).not.toMatch(told);
    expect((await cut(HOLE, 'intersect')).join('\n')).not.toMatch(told);
  });

  it("the change's notes, which the app shows, are as before", () => {
    const { change } = api.applyEdit(design(), api.cutPart(1, { shapes: [POCKET] } as never, { mode: 'subtract' }));
    expect(change).toMatchObject({ notes: ['cut part 1 along 1 seam'], told: [expect.stringMatching(/^Stops 4\.0 ft deep; /)] });
  });
});

describe('a twisted face', () => {
  /** Level edges 10 ft long, the upper one turned by 30 degrees. */
  const [c, n] = [5 * Math.cos(Math.PI / 6), 5 * Math.sin(Math.PI / 6)];
  const LOW = [[-5, 0, 0], [5, 0, 0]] as const;
  const HIGH = [[-c, -n, 12], [c, n, 12]] as const;

  it('add_part_of_type builds the shape twisted', async () => {
    await add({ shape: 'twisted', args: [LOW, [[-5, 0, 12], [5, 0, 12]], 2] });
    expect(volume(1)).toBeCloseTo(240, 6);
    await add({ shape: 'twisted', args: [LOW, HIGH, 2] });
    const at = api.facesOf(design(), 2).flatMap((f) => f.tris.flat()).map((v) => v.pos);
    for (const p of [...LOW, ...HIGH]) expect(Math.min(...at.map((q) => Math.hypot(q[0] - p[0], q[1] - p[1], q[2] - p[2])))).toBeLessThan(1e-4);
    expect(volume(2)).toBeGreaterThan(200);
    expect(problems().filter((id) => /sliver|inside-out|degenerate/.test(id))).toEqual([]);
  });

  it('cut_part cuts with it', async () => {
    await add(SLAB);
    // Along the upper edge at starboard, turned from end to end.
    const said = await cut({ shape: 'twisted', args: [[[12, -2, 4], [4, -2, 12]], [[12, 32, 7], [7, 32, 13]], 8] });
    expect(said.join('\n')).toMatch(/Stops \d+\.\d+ ft deep; /);
    expect(volume(1)).toBeLessThan(5999);
    expect(volume(1)).toBeGreaterThan(5000);
  });

  it('crossed ends are refused', async () => {
    await expect(add({ shape: 'twisted', args: [LOW, [HIGH[1], HIGH[0]], 2] })).rejects.toThrow(/run through itself; give one edge's ends the other way round/);
  });
});

describe('a cut made again', () => {
  /** A loft along y, w wide each way and 5 high, with two pockets 4 ft deep in its top. */
  const loft = (w: number): api.SectionLoftSpec => ({ axis: 'y', sections: [-20, 20].map((at) => ({ at, profile: [[-5, -w], [5, -w], [5, w], [-5, w]] })) }) as api.SectionLoftSpec;
  const pocket = (y: number): unknown => ({ shapes: [box([-2, y - 2, 1], [2, y + 2, 9])] });
  const stops = (lines: readonly string[]): number => lines.filter((l) => l.startsWith('Stops ')).length;
  beforeEach(async () => {
    await call('add_section_loft', { spec: loft(8) });
    for (const y of [-10, 10]) await call('cut_part', { id: 1, cutter: pocket(y), opts: { mode: 'subtract' } });
  });

  it('a loft replaced tells each cut once', async () => {
    expect(stops(await call('add_section_loft', { spec: loft(9), opts: { replace: 1 } }))).toBe(2);
  });

  it('change_or_remove_cut tells the changed cut alone, and nothing of one taken out', async () => {
    const { companion } = s.requireDoc('test') as unknown as { companion: api.Companion };
    const shape = api.cutShape(companion, 1, 1)!;
    const moved = { ...shape, frame: api.multiply(api.translation([0, 0, 1]), shape.frame) };
    expect(stops(await call('change_or_remove_cut', { part: 1, step: 1, shape: moved }))).toBe(1);
    expect(stops(await call('change_or_remove_cut', { part: 1, step: 2, shape: null }))).toBe(0);
  });
});

describe('a twisted face between edges of several points', () => {
  it('is built from three points a side', async () => {
    await add({ shape: 'twisted', args: [[[-5, 0, 0], [0, 0, 0], [5, 0, 0]], [[-5, 0, 12], [0, 0, 12], [5, 0, 12]], 2] });
    expect(volume(1)).toBeCloseTo(240, 6);
  });

  it('refuses edges with different numbers of points', async () => {
    await expect(add({ shape: 'twisted', args: [[[-5, 0, 0], [5, 0, 0]], [[-5, 0, 12], [0, 0, 12], [5, 0, 12]], 2] })).rejects.toThrow(/the same number of points, 2 to 64/);
  });
});
