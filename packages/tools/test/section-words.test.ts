// SPDX-License-Identifier: MIT
// How two parts sit against each other, in words: sectionText, measure's apart and hull_volume's by_part, on boxes with sizes known by hand.
import { beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { Relation, SectionLoop, ShipSection } from '@drydock-soh/core-rs';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { questions } from '../src/questions';
import { Session } from '../src/session';
import { apartArgs, STATIONS } from '../src/tools/part-distances';
import { apartText, sectionText, volumesText } from '../src/tools/see/section-words';

type P = readonly [number, number, number];
let s: Session;
beforeEach(async () => {
  s = new Session(rootedFiles('.'));
  await call('new_design', {});
});
const call = async (name: string, input: unknown = {}): Promise<string> => (await tools.find((t) => t.name === name)!.handler(s, input as never)).text;
const refusal = (p: Promise<unknown>): Promise<string> => p.then(() => 'not refused', (e: Error) => e.message);
/** Hull parts 1, 2, ... as boxes. */
async function boxes(...list: readonly (readonly [P, P])[]): Promise<void> {
  for (const [min, max] of list) await call('add_part_of_type', { type: 'Hull', geom: { faces: api.box(min, max) } });
}
const pair = () => {
  const { design, companion } = s.requireDoc('test');
  return { design, companion };
};
const AXIS = { x: [1, 0, 0], y: [0, 1, 0], z: [0, 0, 1] } as const;
const across = (k: 'x' | 'y' | 'z', at: number): ShipSection => questions.section(pair(), { at: AXIS[k].map((n) => n * at) as unknown as P, normal: AXIS[k] }, null);
const words = (section: ShipSection, numbers = false): string => sectionText(section, pair().companion.names, null, numbers);
/** The first number of feet in a text. */
const feet = (t: string): number => Number(/(-?[\d.]+) ft/.exec(t)?.[1]);

describe('two boxes 0.3 ft apart, touching, and 1 ft into each other', () => {
  for (const [name, x, ft, say, apart] of [
    ['apart', 10.3, 0.3, /ft between part 1 \(Fore\) and part 2, at \(10\.[12], 5\.0, 5\.0\)/, /ft between part 1 \(Fore\) and part 2\.$/m],
    ['touching', 10, 0, /part 1 \(Fore\) and part 2 touch, at \(10\.0, 5\.0, 5\.0\)/, /part 1 \(Fore\) and part 2 touch\.$/m],
    ['in each other', 9, 1, /lies [\d.]+ ft deep in part/, /part 1 \(Fore\) and part 2 lie [\d.]+ ft deep in each other\.$/m],
  ] as const) {
    it(name, async () => {
      await boxes([[0, 0, 0], [10, 10, 10]], [[x, 0, 0], [x + 10, 10, 10]]);
      await call('name_part', { id: 1, name: 'Fore' });
      const lines = words(across('y', 5)).split('\n');
      expect(lines[0]).toBe('Section at y 5, seen from astern: 2 parts cut. Right is x, up is z, in feet.');
      expect(lines[1]).toBe('- part 1 (Fore): x 0.0 to 10.0, z 0.0 to 10.0; 100.0 sq ft');
      expect(lines[3]).toMatch(say);
      if (ft) expect(Math.abs(feet(lines[3]!) - ft)).toBeLessThanOrEqual(0.05);
      expect(lines.length).toBe(4);
      for (const how of [{}, { at: [(10 + x) / 2, 5, 5] }]) {
        const t = await call('measure', { apart: { parts: [1, 2], ...how } });
        expect(t).toMatch(apart);
        if (ft) expect(Math.abs(feet(t) - ft)).toBeLessThanOrEqual(0.05);
      }
    });
  }
});

describe('a section in words', () => {
  it('a pocket, a hole and a pocket with 0.5 ft left are told apart', async () => {
    const texts: string[] = [];
    for (const floor of [4, -1, 0.5]) {
      await call('new_design', { discard_changes: true });
      await boxes([[-5, -5, 0], [5, 5, 10]]);
      await call('apply_edits', { label: 'cut', edits: [api.cutPart(1, { faces: api.box([-2, -2, floor], [2, 2, 12]) } as api.CutterSpec, { mode: 'subtract' })] });
      texts.push(words(across('y', 0), true), words(across('z', 0.25)));
    }
    const [pocket, pocketLow, hole, holeLow, thin, thinLow] = texts as [string, string, string, string, string, string];
    expect(pocket).toContain('76.0 sq ft');
    expect(pocket).toContain('[2, 4]');
    expect(hole).toContain('60.0 sq ft, 2 pieces');
    expect(thin).toContain('62.0 sq ft');
    expect(thin).toContain('[2, 0.5]');
    // A quarter foot up only the hole is there.
    expect(holeLow).toContain('84.0 sq ft, 1 hole');
    for (const t of [pocketLow, thinLow]) expect(t).toMatch(/100\.0 sq ft$/m);
  });

  it('says so when the plane cuts nothing, with where the ship is, and when a face lies in it', async () => {
    await boxes([[0, 0, 0], [10, 20, 30]]);
    const none = across('x', 500);
    expect(words(none)).toBe('The section at x 500 cuts nothing.');
    expect(sectionText(none, {}, null, false, { min: [0, 0, 0], max: [10, 20, 30] })).toBe('The section at x 500 cuts nothing. The ship reaches from (0.0, 0.0, 0.0) to (10.0, 20.0, 30.0).');
    const floor = words(across('z', 0));
    expect(floor).toMatch(/^Section at z 0, seen from above: 1 part cut\./);
    expect(floor).toMatch(/A face lies in that plane, so this is the slice a hair above it/);
    expect(floor).toContain('x 0.0 to 10.0, y 0.0 to 20.0; 200.0 sq ft');
    expect(words(across('z', 30))).toMatch(/^The section at z 30 cuts nothing\.\nA face lies in that plane/);
    expect(words(across('z', 15))).not.toContain('hair');
  });

  /** A line of so many points. */
  const run = (n: number, closed: boolean, hole = false): SectionLoop => ({ points: Float64Array.from({ length: 2 * n }, (_, i) => (i % 2 ? i / 200 : -i / 100)), closed, hole });
  const plane = { at: [12.25, 0, 0], u: [0, 1, 0], v: [0, 0, 1], normal: [1, 0, 0] } as const;
  const relation = (r: Partial<Relation>): Relation => ({ kind: 'gap', a: 4, b: 7, ft: 0.3, from: [1, 2, 3], to: [1, 2, 4], loops: [], areaFt2: 0, standsOut: null, outFt: 0, otherOutFt: 0, ...r });

  it('gives the outlines as numbers when asked, at most 400 points, and how many more there are', () => {
    const section: ShipSection = { plane, parts: [{ part: 4, loops: [run(300, true), run(50, true, true)], areaFt2: 12 }, { part: 9, loops: [run(200, false)], areaFt2: 0 }], relations: [], left: 0 };
    const t = sectionText(section, { 4: 'Hull' }, ['blue', 'yellow'], true);
    expect(t).toContain('Section at x 12.25, seen from starboard: 2 parts cut. Right is y, up is z, in feet.');
    expect(t).toMatch(/^- part 4 \(Hull\), blue: .*; 12\.0 sq ft, 1 hole$/m);
    expect(t).toMatch(/^- part 9, yellow: .*; not closed, so a line with nothing inside$/m);
    expect(t).toContain('Outlines as [y, z]:');
    expect(t).toMatch(/^part 4 \(Hull\), hole: \[/m);
    expect(t.match(/\[-?[\d.]+, -?[\d.]+\]/g)!.length).toBe(400);
    expect(t).toMatch(/And 150 more points\.$/);
    expect(sectionText(section, {}, null, false)).not.toContain('Outlines');
  });

  it('tells a pair in one line: the smaller in the larger, the widest gap, and what stands out', () => {
    const parts = [{ part: 4, loops: [run(4, true)], areaFt2: 50 }, { part: 7, loops: [run(4, true)], areaFt2: 8 }, { part: 9, loops: [run(4, true)], areaFt2: 8 }];
    const t = sectionText({ plane, parts, relations: [relation({ kind: 'overlap', ft: 1, standsOut: 7, outFt: 0.5 }), relation({ kind: 'touch', b: 9, ft: 0 }), relation({ b: 9, ft: 2, from: [5, 5, 5], to: [5, 5, 7] })], left: 0 }, {}, null, false);
    expect(t.split('\n').slice(4)).toEqual([
      'part 7 lies 1.0 ft deep in part 4, at (1.0, 2.0, 3.5); part 7 stands out by up to 0.50 ft.',
      'part 4 and part 9 touch, at (1.0, 2.0, 3.5); up to 2.0 ft where they face each other, at (5.0, 5.0, 6.0).',
    ]);
    const many = Array.from({ length: 30 }, (_, i) => relation({ b: 100 + i }));
    expect(sectionText({ plane, parts, relations: many, left: 0 }, {}, null, false)).toMatch(/And 6 more pairs\.$/);
    expect(sectionText({ plane, parts, relations: [], left: 0 }, {}, null, false)).toMatch(/No two of them meet/);
  });

  it('a slanted plane is told by its point and the way it faces', () => {
    const slanted = { at: [1, 2, 3], u: [0.8, -0.6, 0], v: [0, 0, 1], normal: [-0.6, -0.8, 0] } as const;
    const t = sectionText({ plane: slanted, parts: [{ part: 4, loops: [run(4, true)], areaFt2: 5 }], relations: [], left: 0 }, {}, null, false);
    expect(t).toMatch(/^Section through \(1\.0, 2\.0, 3\.0\), facing \(-0\.6, -0\.8, 0\): 1 part cut\. Right is \(0\.8, -0\.6, 0\), up is z, in feet\.$/m);
    expect(t).toMatch(/^- part 4: right .*, up /m);
  });
});

describe('measure apart', () => {
  it('tells which one stands out at a point and along a line', async () => {
    await boxes([[-20, -20, -10], [20, 20, 0]], [[-3, -10, -0.5], [3, 10, 0.5]]);
    expect(await call('measure', { apart: { parts: [1, 2], at: [0, 0, 0.5] } })).toMatch(/^At \(0\.0, 0\.0, 0\.5\): .*; part 2 stands out by 0\.50 ft\.$/m);
    const lines = (await call('measure', { apart: { parts: [1, 2], from: [0, -8, 0.5], to: [0, 8, 0.5] } })).split('\n');
    expect(lines.length).toBe(STATIONS);
    expect(lines[0]).toMatch(/^At \(0\.0, -8\.0, 0\.5\)/);
    expect(lines.at(-1)).toMatch(/^At \(0\.0, 8\.0, 0\.5\)/);
    for (const l of lines) expect(l).toContain('part 2 stands out by 0.50 ft');
  });

  it('reads two parts with a point, a line or nothing more, and refuses the rest', async () => {
    expect(apartArgs({ parts: [3, 5] })).toEqual({ a: 3, b: 5, points: [] });
    expect(apartArgs({ parts: [3, 5], at: [1, 2, 3], from: null })).toEqual({ a: 3, b: 5, points: [[1, 2, 3]] });
    const { points } = apartArgs({ parts: [3, 5], from: [0, 0, 0], to: [8, 0, -4] });
    expect([points.length, points[0], points[4], points.at(-1)]).toEqual([STATIONS, [0, 0, 0], [4, 0, -2], [8, 0, -4]]);
    for (const [given, why] of [
      [{}, /needs parts/],
      [{ parts: [3] }, /needs parts/],
      [{ parts: [3, 3] }, /part 3 is given twice/],
      [{ parts: [3, 5], from: [0, 0, 0] }, /both from and to/],
      [{ parts: [3, 5], at: [0, 0, 0], from: [0, 0, 0], to: [1, 1, 1] }, /not both/],
      [{ parts: [3, 5], at: [0, 0] }, /at must be three numbers/],
      [{ parts: [3, 5], near: 1 }, /no field "near"/],
    ] as const) expect(() => apartArgs(given as Record<string, unknown>)).toThrow(why);
    await boxes([[0, 0, 0], [1, 1, 1]]);
    expect(await refusal(call('measure', { apart: { parts: [1, 99] } }))).toMatch(/^measure: .*99/);
  });

  it('words each kind', () => {
    const one = { at: [1, 2, 3], onA: [0, 0, 0], onB: [0, 0, 0], standsOut: null, outFt: 0, outAt: null, inside: null } as const;
    expect(apartText([{ ...one, ft: 0.3 }, { ...one, ft: 0 }, { ...one, ft: -2.5, standsOut: 7, outFt: 1.25 }], 4, 7, { 7: 'Fin' }).split('\n')).toEqual([
      'At (1.0, 2.0, 3.0): 0.30 ft between part 4 and part 7 (Fin).',
      'At (1.0, 2.0, 3.0): part 4 and part 7 (Fin) touch.',
      'At (1.0, 2.0, 3.0): part 4 and part 7 (Fin) lie 2.5 ft deep in each other; part 7 (Fin) stands out by 1.3 ft.',
    ]);
  });
});

describe('one part above another', () => {
  it('is told by the height, and the ledge beside it too', async () => {
    await boxes([[0, 0, 0], [10, 10, 10]], [[4, 0, 2], [14, 10, 18]]);
    expect(words(across('y', 5))).toMatch(/part 2 stands out by up to 8\.0 ft, and part 1 by up to 4\.0 ft/);
    expect(await call('measure', { apart: { parts: [1, 2] } })).toMatch(/part 2 stands out by up to 8\.0 ft/);
  });

  it('names the one that lies wholly inside', async () => {
    await boxes([[0, 0, 0], [10, 10, 10]], [[4, 4, 4], [6, 6, 6]]);
    expect(await call('measure', { apart: { parts: [1, 2] } })).toMatch(/part 2 lies wholly inside part 1/);
  });
});

describe('hull_volume by_part', () => {
  it("gives each part, what two share and what is counted twice, after the ship's own", async () => {
    // 10 ft a side, and 5 x 10 x 10 ft in both.
    await boxes([[0, 0, 0], [10, 10, 10]], [[5, 0, 0], [15, 10, 10]]);
    const plain = await call('hull_volume');
    const t = await call('hull_volume', { by_part: true });
    expect(t.startsWith(plain)).toBe(true);
    expect(t).toContain('- part 1: 28.3 m3');
    const shared = Number(/part 1 and part 2 share ([\d.]+) m3/.exec(t)?.[1]);
    expect(Math.abs(shared - 14.16)).toBeLessThan(0.2);
    const [sum, twice, both] = /add up to ([\d.]+) m3, of which ([\d.]+) m3 is counted twice where they overlap; together they hold ([\d.]+) m3/.exec(t)!.slice(1).map(Number) as [number, number, number];
    expect(sum).toBe(56.6);
    expect(Math.abs(twice - shared)).toBeLessThan(0.11);
    expect(Math.abs(sum - twice - both)).toBeLessThan(0.16);
  });

  it('names an open hull of the ship', async () => {
    await boxes([[0, 0, 0], [10, 10, 10]], [[20, 0, 0], [30, 10, 10]]);
    await call('delete_elements', { id: 2, elements: { faces: [1] } });
    expect(await call('hull_volume', { by_part: true })).toMatch(/part 2: not closed/);
  });

  it('says so when nothing overlaps, and names a part that is not closed', () => {
    const t = volumesText({ parts: [{ part: 4, m3: null }, { part: 7, m3: 3.418 }], shared: [], togetherM3: 3.418, twiceM3: 0 }, { 4: 'Skin' });
    expect(t).toContain('- part 7: 3.42 m3\n- part 4 (Skin): not closed, so it has no volume');
    expect(t).toMatch(/The parts add up to 3\.42 m3; nothing is counted twice\.$/);
    expect(volumesText({ parts: [], shared: [], togetherM3: 0, twiceM3: 0 }, {})).toMatch(/no closed hull part/);
  });
});
