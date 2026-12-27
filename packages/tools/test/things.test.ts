// SPDX-License-Identifier: MIT
// Claude's tools and the user's things: a hull with its panel lines, and a group the user named.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { questions } from '../src/questions';
import { tools } from '../src/index';

/** Part 1: a hull box; part 2: a decal on its top, its panel lines; part 3: a box beside it. */
function start(): api.Design {
  return api.applyEdits(api.newDesign('spacecraft', 'Things'), [
    api.addPartOfType('Hull', { faces: api.box([-5, -5, 0], [5, 5, 4]) }),
    api.addPartOfType('Decal', { faces: api.box([-2, -2, 4], [2, 2, 4.02]) }),
    api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [12, 2, 2]) }),
  ]).design;
}

let base: string;
let s: Session;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-things-'));
  const doc = api.DesignDocument.load(api.saveDesign(start()));
  s = new Session(rootedFiles(base));
  s.attach(doc, null, { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const call = (name: string, args: unknown) => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t.handler(s, args);
};
const ids = (): number[] => Array.from(questions.partTable(s.requireDoc('test').design).id);

describe("the user's things", () => {
  it('delete_part takes the panel lines with their hull, in one step, and says so', async () => {
    const r = await call('delete_part', { id: 1 });
    expect(r.text.split('\n')[0]).toBe('With part 1 went part 2.');
    expect(ids()).toEqual([3]);
    await call('undo', {});
    await call('delete_part', { id: 1, alone: true });
    expect(ids()).toEqual([2, 3]);
  });

  it('copy_parts_to_point brings the panel lines', async () => {
    const r = await call('copy_parts_to_point', { ids: [1], to: [0, 30, 2] });
    expect(r.text).toContain('With what was named came part 2');
    expect(ids()).toHaveLength(5);
  });

  it('list_assemblies and list_parts name what goes with what, and the groups', async () => {
    await call('group_parts', { ids: [1, 3], name: 'Left nacelle' });
    const things = (await call('list_assemblies', {})).text;
    expect(things).toContain('group-1 "Left nacelle": parts 1 and 3');
    expect(things).toContain('1 Hull: part 2');
    expect((await call('list_parts', {})).text).toContain('panel lines of part 1');
  });
});
