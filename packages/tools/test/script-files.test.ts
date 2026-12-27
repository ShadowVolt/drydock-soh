// SPDX-License-Identifier: MIT
// run_script from files, with values and helper files; parts found by name; names in the answer after new parts; and
// what the guide's hull pages say.
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterAll, describe, expect, it } from 'vitest';
import { GUIDE_STEPS } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { newParts } from '../src/tool';

const root = mkdtempSync(join(tmpdir(), 'drydock-scripts-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));

const put = (name: string, text: string): string => {
  writeFileSync(join(root, name), text);
  return name;
};
const tool = (name: string) => tools.find((t) => t.name === name)!;
const run = (s: Session, input: Record<string, unknown>) => tool('run_script').handler(s, { description: 'x', ...input });
async function fresh(): Promise<Session> {
  const s = new Session(rootedFiles(root));
  await tool('new_design').handler(s, {});
  return s;
}
const BOX = "api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [values.length ?? 4, 4, 4]) });";

describe('scripts in files, and names', () => {
  it('runs a script from a file, with values changing what it builds', async () => {
    put('box.js', `${BOX}\nreturn values.length ?? 4;`);
    const s = await fresh();
    expect((await run(s, { file: 'box.js' })).text).toContain('Returned: 4');
    expect((await run(s, { file: 'box.js', values: { length: 9 } })).text).toContain('Returned: 9');
  });

  it("gives the script what its helpers declare, in their order", async () => {
    put('a.js', 'const HALF = 0.5;');
    put('b.js', 'function half(x) { return x * HALF; }');
    const r = await run(await fresh(), { code: 'return half(values.n);', values: { n: 8 }, helpers: ['a.js', 'b.js'] });
    expect(r.text).toContain('Returned: 4');
  });

  it('refuses code with file, neither of them, and a path outside the folder', async () => {
    const s = await fresh();
    put('ok.js', 'return 1;');
    await expect(run(s, { code: 'return 1', file: 'ok.js' })).rejects.toThrow('not both');
    await expect(run(s, {})).rejects.toThrow('code, or as file');
    await expect(run(s, { file: '../elsewhere.js' })).rejects.toThrow(/^run_script: file: .*outside the project folder/);
    await expect(run(s, { code: 'return 1', helpers: ['none.js'] })).rejects.toThrow(/^run_script: helpers: there is no file/);
    await expect(run(s, { code: 'return 1', values: [1] })).rejects.toThrow('values must be an object');
  });

  it('names the file and the line in an error, through an api call too', async () => {
    const s = await fresh();
    put('bad.js', 'const a = 1;\n\napi.box([0, 0, 0]);');
    await expect(run(s, { file: 'bad.js' })).rejects.toThrow(/bad\.js:3/);
    put('lib.js', 'function f() {\n  throw new Error("no");\n}');
    await expect(run(s, { code: 'f();', helpers: ['lib.js'] })).rejects.toThrow(/lib\.js:2/);
    put('syntax.js', 'let a = 1;\nlet b = ;');
    await expect(run(s, { file: 'syntax.js' })).rejects.toThrow(/syntax\.js:2/);
  });

  it('finds parts by name in a script', async () => {
    const s = await fresh();
    await run(s, { code: BOX });
    const id = s.requireDoc('t').design.parts.at(-1)!.id;
    await tool('name_part').handler(s, { id, name: 'Nacelle' });
    expect((await run(s, { code: "return api.partsNamed(design, 'nacelle');" })).text).toContain(`[\n  ${id}\n]`);
  });

  it('names the new parts beside their numbers', () => {
    const names = new Map([[14, 'Nacelle']]);
    expect(newParts([15, 14, 16, 17, 18], (id) => names.get(id) ?? null)).toBe('New: part 14 (Nacelle) and parts 15 to 18.');
    expect(newParts([14], (id) => names.get(id) ?? null)).toBe('New: part 14 (Nacelle).');
  });

  it("has the hull pages say to look at every join, and name the tools that are there", () => {
    const page = (id: string): string => GUIDE_STEPS.find((s) => s.id === id)!.page;
    for (const said of ['"join"', '"section"', 'ask the user', 'keep_on_both_sides', '"replace"', 'highlight', 'get_selection', '"window"']) expect(page('hull-form')).toContain(said);
    for (const said of ['union', 'measure_surface', 'api.revolve', 'join']) expect(page('hull-detail')).toContain(said);
  });
});
