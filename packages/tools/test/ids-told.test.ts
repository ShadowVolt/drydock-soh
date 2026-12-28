// SPDX-License-Identifier: MIT
// The numbers of the parts a script or a batch makes: a later line uses what an earlier one made without counting, and the
// answer names every part made, changed and gone, one whose number was given out again too.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, describe, expect, it, vi } from 'vitest';
import { partName, type Edit } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { questions } from '../src/questions';
import type { ToolResult } from '../src/tool';

const root = mkdtempSync(join(tmpdir(), 'drydock-ids-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown): Promise<ToolResult> => tools.find((t) => t.name === name)!.handler(s, input);
const batch = (s: Session, edits: unknown[]): Promise<ToolResult> => call(s, 'apply_edits', { edits });
const script = (s: Session, code: string): Promise<ToolResult> => call(s, 'run_script', { code, description: 'build' });
const at = (x: number): number[] => [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
const shape = (x: number): unknown => ({ frame: at(x), primitive: { kind: 'box', sizeFt: [10, 10, 10] } });
const add = (x: number, more: object = {}): unknown => ({ op: 'addShape', args: [shape(x)], ...more });
/** The same, for a script. */
const SHAPE = 'const shape = (x) => ({ frame: [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], primitive: { kind: "box", sizeFt: [10, 10, 10] } });\n';

/** A design of boxes 1 to `n`, 30 ft from each other, the first called Nose. */
async function ship(n: number): Promise<Session> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', {});
  await s.edit('setup', Array.from({ length: n }, (_, i) => ({ op: 'addBody', args: [shape(30 * i)] }) as Edit));
  await call(s, 'name_part', { id: 1, name: 'Nose' });
  return s;
}
const boxOf = (s: Session, id: number): number => {
  const p = s.doc!.design.parts.find((x) => x.id === id) as unknown as { faces: { tris: { pos: number[] }[][] }[] };
  return Math.min(...p.faces.flatMap((f) => f.tris.flatMap((t) => t.map((c) => c.pos[0]!))));
};
const first = (r: ToolResult): string => r.text.split('\n')[0]!;

describe('a script', () => {
  it('gets the number of the part an edit made, and of each when it made several', async () => {
    const s = await ship(2);
    const r = await script(s, `${SHAPE}const a = api.addShape(shape(100)); const b = api.addShape(shape(200), { bothSides: true });
api.transformParts([a.id], [1, 0, 0, 0, 0, 1, 0, 50, 0, 0, 1, 0, 0, 0, 0, 1]);
return { a: a.id, b: b.id, both: b.made, none: api.setPartFlags([a.id], { hidden: true }).id ?? 'none' };`);
    const said = JSON.parse(r.text.slice(r.text.indexOf('Returned: ') + 10).split('\nHull volume')[0]!) as unknown;
    expect(said).toEqual({ a: 3, b: 4, both: [4, 5], none: 'none' });
    expect(r.added).toEqual([3, 4, 5]);
  });

  it("can hand an edit it made to the api again: the numbers on it aren't the edit's", async () => {
    const s = await ship(1);
    const r = await script(s, `${SHAPE}const e = api.addShape(shape(100)); return api.applyEdits(api.newDesign('spacecraft', 'x'), [e]).change.added;`);
    expect(r.text).toMatch(/Returned: \[\s*1\s*\]/);
  });

  it("keeps the args of what it returns that isn't an edit it made, a part's record of its cuts among them", async () => {
    const s = await ship(1);
    const r = await script(s, `api.cutPart(1, { shapes: [{ shape: 'box', args: [[-2, -2, -9], [2, 2, 9]] }] }, { mode: 'subtract' }); return api.drawingOf(null, 1).drawing.steps;`);
    expect(r.text).toContain('"args": [');
    expect(r.text).not.toContain('left out');
    const own = await script(s, "return { op: 'mine', args: [7] };");
    expect(own.text).toMatch(/"args": \[\s*7\s*\]/);
  });

  it('is told what an edit took away', async () => {
    const s = await ship(3);
    const r = await script(s, 'return api.joinParts(1, [2, 3]).gone;');
    expect(r.text).toMatch(/Returned: \[\s*2,\s*3\s*\]/);
    expect(first(r)).toContain('Gone: parts 2 and 3. Changed: part 1 (Nose).');
  });

  it('is answered with every part made, changed and gone, and with a number given out again', async () => {
    const s = await ship(3);
    const r = await script(s, `${SHAPE}api.deletePart(1); const a = api.addShape(shape(100)); api.setPartFlags([2], { hidden: true }); return a.id;`);
    expect(r.text).toMatch(/Returned: 1\b/);
    expect(first(r)).toMatch(/^build: 1 part added, 1 part removed, 1 part changed/);
    expect(first(r)).toContain('New: part 1. Gone: part 1 (Nose). Changed: part 2. Number 1 was given out again: it is a new part now.');
    expect(r.added).toEqual([1]);
    // The old part's name isn't the new one's.
    expect(partName(s.doc!.companion as never, 1)).toBeNull();
  });

  it('says nothing of a part it made and took away again', async () => {
    const s = await ship(1);
    const r = await script(s, `${SHAPE}const a = api.addShape(shape(100)); api.deletePart(a.id); const b = api.addShape(shape(200)); return [a.id, b.id];`);
    expect(first(r)).toMatch(/^build: 1 part added, .*New: part 2\.$/);
  });
});

describe('apply_edits', () => {
  it('lets a later edit name what an earlier one made', async () => {
    const s = await ship(2);
    const r = await batch(s, [
      { op: 'deletePart', args: [1] },
      add(100, { as: 'pod' }),
      add(200, { as: 'fin' }),
      { op: 'transformParts', args: [['$fin'], at(1000)] },
      { op: 'joinParts', args: ['$pod', [2]] },
    ]);
    expect(boxOf(s, 3)).toBeCloseTo(1195);
    expect(r.added).toEqual([1, 3]);
    expect(first(r)).toContain('New: part 1 ($pod) and part 3 ($fin). Gone: part 1 (Nose) and part 2. Number 1 was given out again: it is a new part now.');
  });

  it('spreads several parts in a list, and takes one of them by its place', async () => {
    const s = await ship(1);
    await batch(s, [
      { op: 'addShape', args: [shape(100), { bothSides: true }], as: 'pods' },
      { op: 'setPartFlags', args: [['$pods'], { hidden: true }] },
      { op: 'duplicatePart', args: ['$pods.2', at(0)], as: 'third' },
      { op: 'setPartFlags', args: [['$third'], { locked: true }] },
    ]);
    const bits = s.doc!.design.parts.map((p) => [p.id, (p as unknown as { header: { bits: number } }).header.bits & 3]);
    expect(bits.slice(0, 3)).toEqual([[1, 0], [2, 1], [3, 1]]);
    expect(bits[3]![1]! & 2).toBe(2);
  });

  it('refuses a name whose part is gone, by name, though its number is another part by then', async () => {
    const s = await ship(2);
    const later = [add(200, { as: 'fin' }), { op: 'transformParts', args: [['$pod'], at(50)] }];
    for (const gone of [{ op: 'joinParts', args: [1, ['$pod']] }, { op: 'deletePart', args: ['$pod'] }]) {
      await expect(batch(s, [add(100, { as: 'pod' }), gone, ...later])).rejects.toThrow('edit 4 (transformParts): $pod was joined or deleted by edit 2');
    }
    // One of several: that one, and the name as a whole; the other stays.
    const pods = { op: 'addShape', args: [shape(100), { bothSides: true }], as: 'pods' };
    const one = { op: 'deletePart', args: ['$pods.1'] };
    await expect(batch(s, [pods, one, { op: 'setPartFlags', args: [['$pods'], { hidden: true }] }])).rejects.toThrow('$pods.1 was joined or deleted by edit 2');
    await expect(batch(s, [pods, one, { op: 'setPartFlags', args: [['$pods.2'], { hidden: true }] }])).resolves.toBeTruthy();
  });

  it('refuses a name nothing before it has, one of several where one is wanted, and one for nothing made', async () => {
    const s = await ship(2);
    const was = s.doc!.design;
    await expect(batch(s, [add(100, { as: 'pod' }), { op: 'deletePart', args: ['$pud'] }])).rejects.toThrow('edit 2 (deletePart): no edit before it is as: "pud"; there is pod');
    await expect(batch(s, [{ op: 'addShape', args: [shape(100), { bothSides: true }], as: 'pods' }, { op: 'deletePart', args: ['$pods'] }])).rejects.toThrow('edit 2 (deletePart): $pods is parts 3 and 4: say $pods.1 or $pods.2');
    await expect(batch(s, [{ op: 'transformParts', args: [[1], at(5)], as: 'x' }, { op: 'deletePart', args: ['$x'] }])).rejects.toThrow('edit 1 (transformParts): as: "x", but it makes no part');
    await expect(batch(s, [add(1, { as: 'a b' })])).rejects.toThrow('edit 1 (addShape): as must be a name of letters, digits and _');
    await expect(batch(s, [add(1, { as: 'a' }), add(2, { as: 'a' })])).rejects.toThrow('edit 2 (addShape): as: "a" is taken by an edit before it');
    // An edit the core refuses is named as it is without names.
    await expect(batch(s, [add(100, { as: 'pod' }), { op: 'joinParts', args: ['$pod', [77]] }])).rejects.toThrow(/^edit 2 \(joinParts\): can't join the parts/);
    expect(s.doc!.design).toBe(was);
  });

  it('makes the room on the palette that the call was given before it tries the edits', async () => {
    const s = await ship(1);
    const ops: string[] = [], real = questions.trialRuns;
    vi.spyOn(questions, 'trialRuns').mockImplementation((start) => {
      const runs = real(start);
      return { ...runs, one: (on, e) => (ops.push(e.op), runs.one(on, e)) };
    });
    await expect(call(s, 'apply_edits', { edits: [add(100, { as: 'pod' })], make_room: ['no such offer'] })).rejects.toThrow(/make room/);
    expect(ops).toEqual(['clearSlots']);
    vi.restoreAllMocks();
  });

  it('is one undo step, and an undo says what went', async () => {
    const s = await ship(2);
    await batch(s, [add(100, { as: 'pod' }), { op: 'setPartFlags', args: [['$pod'], { hidden: true }] }]);
    expect(first(await call(s, 'undo', {}))).toContain('Gone: part 3.');
    expect(s.doc!.design.parts).toHaveLength(2);
  });

  it('names a number given out again without names too', async () => {
    const s = await ship(2);
    expect(first(await batch(s, [{ op: 'deletePart', args: [1] }, add(100)]))).toContain('New: part 1. Gone: part 1 (Nose). Number 1 was given out again');
  });
});

describe('an edit by itself', () => {
  it('names many changed parts by their numbers alone', async () => {
    const s = await ship(12);
    const r = await call(s, 'transform_parts', { ids: Array.from({ length: 12 }, (_, i) => i + 1), matrix: at(3) });
    expect(first(r)).toContain('Changed: parts 1 to 12.');
  });

  it('names the parts that went and those that changed, but not the one part it was asked to change', async () => {
    const s = await ship(3);
    expect(first(await call(s, 'join_parts', { into: 1, ids: [2] }))).toContain('Gone: part 2. Changed: part 1 (Nose).');
    expect(first(await call(s, 'transform_parts', { ids: [1], matrix: at(3) }))).not.toContain('Changed:');
    expect(first(await call(s, 'transform_parts', { ids: [1, 3], matrix: at(3) }))).toContain('Changed: part 1 (Nose) and part 3.');
  });
});
