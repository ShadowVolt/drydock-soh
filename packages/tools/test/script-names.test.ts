// SPDX-License-Identifier: MIT
// Names given in a script and in apply_edits, and scripts that find a tool's work under the tool's name: as a function that
// takes what the tool takes, or told of in the help.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { coreName, listedNames, scriptName } from '../src/names';
import { SCRIPT_FUNCTIONS } from '../src/sandbox/bridge';
import { camel, inScript, IN_SCRIPTS } from '../src/script-help';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import type { ToolResult } from '../src/tool';

const root = mkdtempSync(join(tmpdir(), 'drydock-names-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const call = (s: Session, name: string, input: unknown): Promise<ToolResult> => tools.find((t) => t.name === name)!.handler(s, input);
const script = (s: Session, code: string): Promise<ToolResult> => call(s, 'run_script', { code, description: 'build' });
const help = async (name: string): Promise<string> => (await call(null as never, 'tool_help', { name })).text;
const names = (s: Session): unknown => ({ ...(s.doc!.companion as { names: object }).names });
const at = (x: number): number[] => [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
const shape = (x: number): unknown => ({ frame: at(x), primitive: { kind: 'box', sizeFt: [10, 10, 10] } });
const SHAPE = 'const shape = (x) => ({ frame: [1, 0, 0, x, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1], primitive: { kind: "box", sizeFt: [10, 10, 10] } });\n';

/** Boxes 1 to `n`, side by side and overlapping by 2 ft. */
async function ship(n: number): Promise<Session> {
  const s = new Session(rootedFiles(root));
  await call(s, 'new_design', {});
  await call(s, 'apply_edits', { edits: Array.from({ length: n }, (_, i) => ({ op: 'addShape', args: [shape(8 * i)] })) });
  return s;
}

describe('names', () => {
  it('are given in a script, in the step of its edits, and found by the same script', async () => {
    const s = await ship(1);
    const r = await script(s, `${SHAPE}const { id } = api.addShape(shape(100)); api.setPartName(id, 'Pod'); api.namePart(1, 'Hull'); return api.partsNamed(design, 'pod');`);
    expect(r.text).toMatch(/Returned: \[\s*2\s*\]/);
    expect(r.text).toContain('New: part 2 (Pod).');
    expect(names(s)).toEqual({ 1: 'Hull', 2: 'Pod' });
    await call(s, 'undo', {});
    expect(names(s)).toEqual({});
    expect(s.doc!.design.parts).toHaveLength(1);
  });

  it("keep a script's other work when one can't be given, and say so", async () => {
    const s = await ship(1);
    const r = await script(s, `${SHAPE}api.setPartName(77, 'Nobody'); const { id } = api.addShape(shape(100)); api.setPartName(id, 'Pod');`);
    expect(names(s)).toEqual({ 2: 'Pod' });
    expect(r.warnings).toContain("api.setPartName(77, \"Nobody\") gave no name, and the rest was done: there is no part 77 to name");
  });

  it("can't be kept beside a file that couldn't be read: a script says so and does the rest, apply_edits refuses", async () => {
    const s = await ship(1);
    s.companionUnreadable = true;
    const r = await script(s, `${SHAPE}const { id } = api.addShape(shape(100)); api.setPartName(id, 'Pod');`);
    expect(s.doc!.design.parts).toHaveLength(2);
    expect(r.warnings!.join()).toMatch(/gave no name, and the rest was done: .*couldn't be read/);
    await expect(call(s, 'apply_edits', { edits: [{ op: 'setPartName', args: [1, 'Hull'] }] })).rejects.toThrow(/couldn't be read/);
  });

  it('go on a part with live symmetry in the group of its own edits', async () => {
    const s = await ship(1);
    await call(s, 'keep_symmetric', { part: 1, on: true });
    await script(s, `api.moveElements(1, { points: [[5, 5, 5]] }, ${JSON.stringify(at(1))}); api.setPartName(1, 'Hull');`);
    expect(names(s)).toEqual({ 1: 'Hull' });
  });

  it('are an edit of apply_edits, listed with the others and told of in the help', async () => {
    const s = await ship(1);
    const r = await call(s, 'apply_edits', { edits: [{ op: 'addShape', args: [shape(100)], as: 'pod' }, { op: 'setPartName', args: ['$pod', 'Pod'] }, { op: 'namePart', args: [1, 'Hull'] }] });
    expect(r.text).toContain('New: part 2 (Pod).');
    expect(names(s)).toEqual({ 1: 'Hull', 2: 'Pod' });
    const items = tools.find((t) => t.name === 'apply_edits')!.inputSchema.properties!.edits!.items as { properties: { op: { enum: string[] } } };
    expect(items.properties.op.enum).toContain('setPartName');
    expect(await help('setPartName')).toContain('name_part');
    expect(await help('name_part')).toContain('api.setPartName(id, name)');
  });
});

describe('what a script asks for that a script cannot do', () => {
  it('is said, with the tool that does it, and the rest is done', async () => {
    const s = await ship(1);
    const r = await script(s, `${SHAPE}api.makeProp('Pod', [1]); api.keepSymmetric(1, { axis: 'x', at: 0 }); api.addShape(shape(100));`);
    expect(s.doc!.design.parts).toHaveLength(2);
    expect(r.warnings!.join('\n')).toMatch(/api\.makeProp did nothing: a script can't change that\. The tool define_prop does it/);
    expect(r.warnings!.join('\n')).toMatch(/api\.keepSymmetric did nothing: a script can't change that\. The tool keep_symmetric does it/);
  });
});

describe('a tool of one edit is a function of scripts by its name', () => {
  it('unite_parts and replace_loft are, and in apply_edits too', async () => {
    const s = await ship(3);
    expect((await script(s, 'return api.uniteParts(1, 2).gone;')).text).toMatch(/Returned: \[\s*2\s*\]/);
    expect(s.doc!.design.parts.map((p) => p.id)).toEqual([1, 3]);
    await call(s, 'apply_edits', { edits: [{ op: 'uniteParts', args: [1, 3] }] });
    expect(s.doc!.design.parts.map((p) => p.id)).toEqual([1]);
    const spec = (w: number): string => `{ axis: 'y', sections: [0, 40].map((at) => ({ at, profile: [[-5, -${w}], [5, -${w}], [5, ${w}], [-5, ${w}]] })) }`;
    const r = await script(s, `const { id } = api.addSectionLoft(${spec(5)}); return [api.replaceLoft(id, ${spec(9)}).id ?? null, id, api.designExtents(design).model];`);
    expect(r.text.replace(/\s/g, '')).toMatch(/Returned:\[null,2,/);
    expect(r.text).toContain('9');
    expect(s.doc!.design.parts).toHaveLength(2);
  });

  it('a surface is measured at points along an axis, as the tool does', async () => {
    const s = await ship(1);
    const r = await script(s, "return api.measureSurface(design, 1, { points: [[0, 0], [90, 0]], axis: 'z' }).map((h) => h && h.point);");
    expect(JSON.parse(r.text.split('Returned: ')[1]!)).toEqual([[0, 0, 5], null]);
    await expect(script(s, 'return api.measureSurface(design, 1, { points: [[0, 0]] });')).rejects.toThrow('axis ("x", "y", or "z") is required');
  });

  it("a function that reads what is kept beside the design gets it for null, as its help says", async () => {
    const s = await ship(1);
    expect((await script(s, 'return [api.paletteReport(design, null), api.uvIslands(design, null, [{ part: 1 }])].map((x) => typeof x);')).text).toContain('object');
  });

  it('the parts are listed in a script as list_parts lists them', async () => {
    const s = await ship(2);
    await call(s, 'name_part', { id: 2, name: 'Pod' });
    const r = await script(s, 'return api.listParts(design).map((p) => [p.id, p.type, p.name, p.group, p.hidden]);');
    expect(JSON.parse(r.text.split('Returned: ')[1]!)).toEqual([[1, 'Hull', null, '', false], [2, 'Hull', 'Pod', '', false]]);
  });
});

describe('the help', () => {
  it("tells of a tool under a script's name for it, and how a script calls it where that is another way", async () => {
    expect(await help('measureSurface')).toBe(await help('measure_surface'));
    expect(await help('measure_surface')).toContain('In a script: api.measureSurface(design, part, rays)');
    expect(await help('unite_parts')).toContain('In a script: api.uniteParts(id, with)');
  });

  it('tells of functions that have no tool', async () => {
    expect(await help('openEdges')).toContain('api.openEdges(faces)');
    expect(await help('voidWalls')).toMatch(/a function for scripts/);
    await expect(call(null as never, 'tool_help', { name: 'noSuchThing' })).rejects.toThrow('there is no tool, edit, script function or texture kind');
  });

  it("says of every function with a tool's name that is no edit how a script calls it, as the function is", () => {
    const functions = new Set(listedNames(SCRIPT_FUNCTIONS));
    const same = tools.map((t) => t.name).filter((n) => functions.has(camel(n)) && !(api.EDIT_OPS as readonly string[]).includes(coreName(camel(n))));
    expect(same.filter((n) => inScript(n) === '')).toEqual([]);
    for (const [name, [args]] of Object.entries(IN_SCRIPTS)) {
      expect(functions.has(name) || functions.has(scriptName(name)), name).toBe(true);
      const f = (api as unknown as Record<string, unknown>)[coreName(name)];
      const own = typeof f === 'function' ? /^(?:function \w*)?\(([^)]*)\)/.exec(String(f))?.[1] : undefined;
      // The arguments told are those the function has, from the first on; the companion's place may be told as null.
      if (own !== undefined && !own.startsWith('...')) expect(args.split(',').length, `${name}(${own})`).toBeLessThanOrEqual(own.split(',').length);
    }
  });
});

it('a script that returns an edit it made is answered with what it made, not with everything it was given', async () => {
  const s = await ship(1);
  const r = await script(s, `${SHAPE}return [api.addShape(shape(100))];`);
  expect(JSON.parse(r.text.split('Returned: ')[1]!.split('\nHull volume')[0]!)).toEqual([{ op: 'addShape', args: 'left out', id: 2, made: [2] }]);
});
