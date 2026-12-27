// SPDX-License-Identifier: MIT
// A loft keeps the cuts made in it: through replace, by every road, and each can be taken out or changed. Where one can't be kept, the notes say so.
import { beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';

type Answer = { readonly text: string; readonly said: string };
let s: Session;
beforeEach(async () => {
  s = new Session(rootedFiles('.'));
  await call('new_design', {});
});

async function call(name: string, input: unknown): Promise<Answer> {
  const r = await tools.find((t) => t.name === name)!.handler(s, input as never);
  return { text: r.text, said: (r.warnings ?? []).join('\n') };
}
const script = (code: string): Promise<Answer> => call('run_script', { code, description: 'work' });
const edits = (...list: api.Edit[]): Promise<Answer> => call('apply_edits', { label: 'work', edits: list });
const doc = (): { readonly design: api.Design; readonly companion: api.Companion } => s.requireDoc('test') as never;
const cuts = (part = 1): readonly api.CutRow[] => api.cutsOf(doc().design, doc().companion, part);
const size = (part = 1): number => api.facesOf(doc().design, part).length;

/** Along y, w wide each way and 5 high. */
const box = (w: number): readonly (readonly [number, number])[] => [[-5, -w], [5, -w], [5, w], [-5, w]];
const plain = (w: number): api.SectionLoftSpec => ({ axis: 'y', sections: [-20, 20].map((at) => ({ at, profile: box(w) })) }) as api.SectionLoftSpec;
/** A tapering hull whose flank has corners in a row on one line. */
const flank = (w: number): api.SectionLoftSpec => {
  const half = [[57, 0], [15, 254], [-3.4807228915662666, 255.5], [-13.44715777768702, 224.84], [-23.413592663807773, 194.18], [-33.38002754992853, 163.52], [-54, 0]] as const;
  const ring = [...half, ...half.slice(1, -1).reverse().map(([z, x]) => [z, -x] as const)].map(([z, x]) => [z, x * w]);
  return { axis: 'y', sections: [0, 40, 80].map((at) => ({ at, profile: ring })) } as unknown as api.SectionLoftSpec;
};
/** On frames, 10 degrees off the ship's length, aft first. */
const splayed = (w: number): api.SectionLoftSpec => {
  const [c, n] = [Math.cos(Math.PI / 18), Math.sin(Math.PI / 18)];
  const at = (d: number): object => ({ origin: [40 - d * n, -d * c, 0], u: [c, -n, 0], v: [0, 0, 1], profile: [[-w, -5], [w, -5], [w, 5], [-w, 5]] });
  return { frames: [at(0), at(20), at(45)] } as unknown as api.SectionLoftSpec;
};
const pipe = (w: number): api.SectionLoftSpec => ({ path: [[0, 0, 0], [0, 40, 0]], profile: [[-w, -5], [w, -5], [w, 5], [-w, 5]] }) as unknown as api.SectionLoftSpec;
const block = (x: number, y: number, z: number, r = 1.5): api.CutterSpec => ({ faces: api.box([x - r, y - r, z - r], [x + r, y + r, z + r]) }) as api.CutterSpec;
const subtract = { mode: 'subtract' } as const;

const LOFTS = [
  ['a plain loft', plain, 8, 9, block(0, 0, 5)],
  ['a hull with corners in a row', flank, 1, 1.1, block(0, 40, 57)],
  ['a loft on frames', splayed, 6, 7, block(36, -20, 5)],
] as const;

describe('a loft keeps its cuts', () => {
  for (const [name, spec, before, after, cutter] of LOFTS) {
    it(`${name}: replace makes them again and says so, by tool, apply_edits and run_script`, async () => {
      const again = api.addSectionLoft(spec(after), { replace: 1 });
      const roads = [
        () => call('add_section_loft', { spec: spec(after), opts: { replace: 1 } }),
        () => edits(again),
        () => script(`api.addSectionLoft(${JSON.stringify(spec(after))}, { replace: 1 })`),
      ];
      await edits(api.addSectionLoft(spec(before)));
      const bare = size();
      await edits(api.cutPart(1, cutter, subtract));
      expect(size()).toBeGreaterThan(bare);
      for (const road of roads) {
        expect((await road()).said).toMatch(/1 saved cut was replayed on part 1/);
        expect([cuts().length, size() > bare]).toEqual([1, true]);
        await call('undo', {});
      }
      // Taken out by its number, with no loft again.
      expect((await call('list_cuts', { part: 1 })).text).toContain('step 1: cutPart (subtract)');
      await call('change_or_remove_cut', { part: 1, step: 1, shape: null });
      expect([cuts().length, size()]).toEqual([0, bare]);
    });
  }

  it('one of several cuts is changed where it is, and the others stay', async () => {
    await edits(api.addSectionLoft(plain(8)), api.cutPart(1, block(0, -10, 5), subtract), api.cutPart(1, block(0, 10, 5), subtract));
    const shape = api.cutShape(doc().companion, 1, 1)!;
    expect(cuts().map((r) => r.open)).toEqual([true, true]);
    const moved = { ...shape, frame: api.multiply(api.translation([4, 0, 0]), shape.frame) as api.Mat4 };
    await call('change_or_remove_cut', { part: 1, step: 1, shape: moved });
    const spots = api.facesOf(doc().design, 1).flatMap((f) => f.tris.flat().map((c) => c.pos));
    const near = (p: api.Vec3): boolean => spots.some((q) => Math.hypot(q[0] - p[0], q[1] - p[1], q[2] - p[2]) < 0.01);
    expect([near([5.5, -8.5, 3.5]), near([1.5, -8.5, 3.5]), near([1.5, 8.5, 3.5])]).toEqual([true, false, true]);
    // One that would cut nothing is refused, and nothing is lost.
    const off = { ...shape, frame: api.multiply(api.translation([0, 0, 80]), shape.frame) as api.Mat4 };
    await expect(call('change_or_remove_cut', { part: 1, step: 1, shape: off })).rejects.toThrow(/no longer fits.*would remove nothing/s);
    expect(cuts()).toHaveLength(2);
  });

  it('a script reads the cuts of the ship as it stands, and changes one', async () => {
    const r = await script(`api.addSectionLoft(${JSON.stringify(plain(8))}); api.cutPart(1, { shapes: [{ shape: 'box', args: [[-1.5, -1.5, 3.5], [1.5, 1.5, 6.5]] }] }, { mode: 'subtract' }); const [c] = api.cutsOf(design, null, 1); api.setCutter(1, c.step, api.shapeBody('box', [[3, 3, 3], [6, 6, 8]])); return api.cutsOf(design, null, 1);`);
    expect(r.text).toContain('"cutPart"');
    const [min, max] = [0, 1].map((k) => api.cutShape(doc().companion, 1, 1)!.points.map((p) => p.at).reduce((a, b) => a.map((x, i) => (k ? Math.max : Math.min)(x, b[i]!)) as unknown as api.Vec3));
    expect([min, max].map((p) => p!.map((x) => +x.toFixed(4)))).toEqual([[3, 3, 3], [6, 6, 8]]);
  });

  it('a slice can only be taken out', async () => {
    await edits(api.addSectionLoft(plain(8)), api.slicePart(1, { point: [0, 15, 0], normal: [0, 1, 0] }), api.cutPart(1, block(0, 0, 5), subtract));
    const shape = api.cutShape(doc().companion, 1, 2)!;
    expect([cuts()[0]!.open, api.cutShape(doc().companion, 1, 1)]).toEqual([false, null]);
    await expect(call('change_or_remove_cut', { part: 1, step: 1, shape })).rejects.toThrow(/can only be taken out/);
  });
});

describe('replace takes the type and group that the part has', () => {
  it('and refuses others', async () => {
    await edits(api.addSectionLoft(plain(8), { group: 'Keel' }));
    await call('add_section_loft', { spec: plain(9), opts: { type: 'Hull', group: 'Keel', replace: 1 } });
    await expect(call('add_section_loft', { spec: plain(9), opts: { type: 'Mesh', replace: 1 } })).rejects.toThrow(/keeps the part's own type and group/);
    await expect(call('add_section_loft', { spec: plain(9), opts: { group: 'Mast', replace: 1 } })).rejects.toThrow(/keeps the part's own type and group/);
  });
});

describe('a part with others joined in', () => {
  const module = api.addPartOfType('Hull', { faces: api.box([-2, -14, 4], [2, -10, 9]) });
  it('says at the join what becomes of the cuts', async () => {
    await edits(api.addSectionLoft(plain(8)), module, api.cutPart(1, block(0, 10, 5), subtract));
    expect((await edits(api.joinParts(1, [2]))).said).toMatch(/Part 1 keeps its cuts, but/);
    await call('undo', {});
    expect((await edits(api.joinParts(2, [1]))).said).toMatch(/The cuts in part 1 can't be changed or taken out any more/);
    expect((await call('list_cuts', { part: 2 })).text).toMatch(/keeps no record/);
  });

  it('takes a new cut after replace, and names the one that already took away what a cutter reaches', async () => {
    await edits(api.addSectionLoft(plain(8)), module, api.cutPart(1, block(0, 10, 5), subtract), api.joinParts(1, [2]));
    const loft = `api.addSectionLoft(${JSON.stringify(plain(9))}, { replace: 1 });`;
    const cut = (y: number): string => `api.cutPart(1, { shapes: [{ shape: 'box', args: [[-1.5, ${y - 1.5}, 3.5], [1.5, ${y + 1.5}, 6.5]] }] }, { mode: 'subtract' });`;
    await expect(script(loft + cut(10))).rejects.toThrow(/cut 1, which part 1 keeps .* already took away/);
    await script(loft + cut(-10));
    expect(cuts()).toHaveLength(2);
    // With nothing there it is still the cutter's place.
    await expect(edits(api.cutPart(1, block(0, 0, 50), subtract))).rejects.toThrow(/doesn't reach the target/);
  });
});

describe('a part that was united', () => {
  const pod = api.addPartOfType('Hull', { faces: api.box([6, -4, -2], [14, 4, 2]) });
  const volume = (part: number): number => api.facesOf(doc().design, part).flatMap((f) => f.tris).reduce((v, t) => {
    const [a, b, c] = t.map((x) => x.pos) as unknown as [api.Vec3, api.Vec3, api.Vec3];
    return v - (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6;
  }, 0);

  it('comes back as a part when the union is taken out, and both say so', async () => {
    await edits(api.addSectionLoft(plain(8)), pod);
    const [hull, own] = [volume(1), volume(2)];
    expect((await call('cut_part', { id: 1, cutter: { part: 2 }, opts: { mode: 'union' } })).said).toMatch(/Part 2 is cut 1 of part 1/);
    expect(doc().design.parts).toHaveLength(1);
    const { said } = await call('change_or_remove_cut', { part: 1, step: 1, shape: null });
    expect(doc().design.parts).toHaveLength(2);
    expect(said).toMatch(/part 2 is what was united with part 1/);
    expect(volume(1)).toBeCloseTo(hull, 3);
    expect(volume(2)).toBeCloseTo(own, 3);
    await call('undo', {});
    expect(doc().design.parts).toHaveLength(1);
  });

  it('goes along when the loft is replaced, and the answer tells it', async () => {
    await edits(api.addSectionLoft(plain(8)), pod);
    await call('cut_part', { id: 1, cutter: { part: 2 }, opts: { mode: 'union' } });
    expect((await edits(api.addSectionLoft(plain(10), { replace: 1 }))).said).toMatch(/The part united with it \(cut 1\) went along with the skin near it by 2\.0 ft/);
  });

  it('the other order loses the loft, which is said', async () => {
    await edits(api.addSectionLoft(plain(8)), pod);
    expect((await call('cut_part', { id: 2, cutter: { part: 1 }, opts: { mode: 'union' } })).said).toMatch(/Part 2 keeps no record of its cuts, so only undo gives part 1 back, and the sections of part 1 are gone/);
  });

  it('the twin it leaves on the other side is named', async () => {
    await edits(api.addSectionLoft(plain(8)), pod);
    await edits(api.setBothSides(2, true));
    expect((await call('cut_part', { id: 1, cutter: { part: 2 }, opts: { mode: 'union' } })).said).toMatch(/Part 3, the mirror image of part 2/);
  });
});

describe('a loft that gets a rounded end', () => {
  it('keeps its cuts where they are', async () => {
    const spec = (round?: object): api.SectionLoftSpec => ({ axis: 'y', sections: [0, 30, 50].map((at) => ({ at, profile: { ellipse: { width: at === 50 ? 6 : 10, height: at === 50 ? 5 : 8, segments: 16 } } })), ...(round ? { round } : {}) }) as never;
    await edits(api.addSectionLoft(spec()), api.cutPart(1, { faces: api.box([-1, 12, 2], [1, 17, 9]) } as api.CutterSpec, subtract));
    const floor = (): readonly api.Vec3[] => api.facesOf(doc().design, 1).flatMap((f) => f.tris.flat()).map((c) => c.pos).filter((p) => Math.abs(p[0]) <= 1.001 && p[1] > 11.9 && p[1] < 17.1 && Math.abs(p[2] - 2) < 0.4);
    expect(floor().length).toBeGreaterThan(0);
    await edits(api.addSectionLoft(spec({ start: 2, end: 1 }), { replace: 1 }));
    expect(floor().length).toBeGreaterThan(0);
    for (const p of floor()) expect(p[2]).toBeCloseTo(2, 3);
  });
});

describe('a cut made as a hole', () => {
  it('may be changed to one that stops', async () => {
    await edits(api.addSectionLoft(plain(8)), api.cutPart(1, { faces: api.box([-1, -1, -9], [1, 1, 9]) } as api.CutterSpec, { mode: 'hole' }));
    const { said } = await call('change_or_remove_cut', { part: 1, step: 1, shape: api.shapeBody('box', [[-1, -1, 3], [1, 1, 9]]) });
    expect(said).toMatch(/Stops 2\.0 ft deep; 8\.0 ft left/);
  });
});

describe('where cuts can\'t be made again', () => {
  it('replace on a part that kept none says so, and the part keeps them from then on', async () => {
    await edits(api.addPartOfType('Hull', { faces: api.sectionLoft(plain(8)) }), api.cutPart(1, block(0, 0, 5), subtract));
    expect((await edits(api.addSectionLoft(plain(9), { replace: 1 }))).said).toMatch(/Part 1 kept no record of cuts/);
    await edits(api.cutPart(1, block(0, 0, 5), subtract));
    expect((await edits(api.addSectionLoft(plain(8), { replace: 1 }))).said).toMatch(/1 saved cut was replayed/);
  });

  it('a loft along a path in place of one with cuts says how many are gone', async () => {
    await edits(api.addSectionLoft(plain(8)), api.cutPart(1, block(0, 0, 5), subtract));
    expect((await edits(api.addSectionLoft(pipe(8), { replace: 1 }))).said).toMatch(/The cut in part 1 is gone/);
    expect((await call('list_cuts', { part: 1 })).text).toMatch(/keeps no record/);
  });

  it('a cut whose hull is gone is named', async () => {
    const long = { axis: 'y', sections: [-20, 0, 20].map((at) => ({ at, profile: box(8) })) } as api.SectionLoftSpec;
    await edits(api.addSectionLoft(long), api.cutPart(1, block(0, 18, 5), subtract));
    const short = { axis: 'y', sections: [-20, 0].map((at) => ({ at, profile: box(8) })) } as api.SectionLoftSpec;
    expect((await edits(api.addSectionLoft(short, { replace: 1 }))).said).toMatch(/The cut at .* wasn't made: .*stays in the list/);
    expect(cuts().map((r) => r.fits)).toEqual([false]);
    // Long again, it has it again.
    expect((await edits(api.addSectionLoft(long, { replace: 1 }))).said).toMatch(/1 saved cut was replayed/);
    expect(cuts().map((r) => r.fits)).toEqual([true]);
  });

  it("list_cuts says of a cut that doesn't fit that it isn't made now", async () => {
    const tall = (z: number): api.SectionLoftSpec => ({ axis: 'y', sections: [-20, 20].map((at) => ({ at, profile: [[-5, -8], [z, -8], [z, 8], [-5, 8]] })) }) as unknown as api.SectionLoftSpec;
    await edits(api.addSectionLoft(tall(5)), api.cutPart(1, { faces: api.box([-3, -3, 1], [3, 3, 7]) } as api.CutterSpec, { mode: 'pocket' }));
    const whole = size();
    expect((await call('list_cuts', { part: 1 })).text).toMatch(/step 1: cutPart \(pocket\).*, made$/m);
    // The top 3 ft over the floor, and the pocket 4 ft deep.
    await edits(api.addSectionLoft(tall(-2), { replace: 1 }));
    expect((await call('list_cuts', { part: 1 })).text).toMatch(/step 1: cutPart \(pocket\).*not made now/);
    await edits(api.addSectionLoft(tall(5), { replace: 1 }));
    expect((await call('list_cuts', { part: 1 })).text).not.toMatch(/not made now/);
    expect(size()).toBe(whole);
  });
});
