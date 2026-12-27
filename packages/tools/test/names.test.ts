// SPDX-License-Identifier: MIT
// The tools' new names: each listed once, each old one still reaching the same tool wherever a name is taken.
import { EDIT_OPS } from '@drydock-soh/core/api';
import * as api from '@drydock-soh/core/api';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import { coreEdit, coreName, listedNames, NAMES, scriptName, toolName } from '../src/names';
import { Bridge, SCRIPT_DATA, SCRIPT_FUNCTIONS } from '../src/sandbox/bridge';
import { rootedFiles, runScript, Session, tools } from '../src/index';
import { editTools } from '../src/tools/edits';
import { viewTools } from '../src/tools/view';

const all = [...tools, ...viewTools];
const listed = new Set(all.map((t) => t.name));
const oldTools = new Set(NAMES.map((r) => r[0]));
const withFn = NAMES.filter((r) => r[2] !== undefined);
const help = tools.find((t) => t.name === 'tool_help')!;
const tell = async (name: string): Promise<string> => (await help.handler(null as never, { name })).text;

describe('the table', () => {
  it('lists every new name once and no old one', () => {
    for (const [tool, now] of NAMES) {
      expect(all.filter((t) => t.name === now), now).toHaveLength(1);
      expect(listed.has(tool), tool).toBe(false);
    }
    expect(listed.size).toBe(all.length);
  });

  it('gives no new name to anything that was there before', () => {
    const functions = new Set([...Object.keys(api), ...EDIT_OPS]);
    const news = NAMES.map((r) => r[1]);
    expect(new Set(news).size).toBe(news.length);
    for (const name of news) expect(oldTools.has(name), name).toBe(false);
    const fns = withFn.map((r) => r[3]!);
    expect(new Set(fns).size).toBe(fns.length);
    for (const name of fns) expect(functions.has(name), name).toBe(false);
  });

  it('points at tools, functions and edits that are there', () => {
    for (const [tool, now, fn] of NAMES) {
      expect(toolName(tool)).toBe(now);
      expect(listed.has(now), now).toBe(true);
      if (fn) expect(Object.hasOwn(api, fn) || (EDIT_OPS as readonly string[]).includes(fn), fn).toBe(true);
    }
  });
});

describe('an old name', () => {
  it('reaches the same tool in tool_help', async () => {
    for (const [tool, now] of NAMES) expect(await tell(tool), tool).toBe(await tell(now));
  });

  it('is the same edit under either name in tool_help', async () => {
    const ops = EDIT_OPS as readonly string[];
    // repair, redraw and bridge are a tool's name too, which tool_help tells first.
    for (const [, , fn, now] of withFn) if (ops.includes(fn!) && !oldTools.has(fn!)) expect(await tell(fn!), fn).toBe(await tell(now!));
  });

  it('is read by apply_edits, inside a wrapper too', () => {
    for (const [, , fn, now] of withFn) {
      expect(coreName(now!)).toBe(fn);
      expect(coreName(fn!)).toBe(fn);
      expect(coreEdit({ op: now, args: [] } as never)).toEqual({ op: fn, args: [] });
      expect(coreEdit({ op: fn, args: [] } as never)).toEqual({ op: fn, args: [] });
    }
    expect(coreEdit({ op: 'editWithSymmetry', args: [[], [{ op: 'editLoft', args: [1] }]] } as never)).toEqual({ op: 'withSymmetry', args: [[], [{ op: 'setForm', args: [1] }]] });
  });

  it('is a script function under either name, and only the new one is listed', () => {
    const callable = new Set(SCRIPT_FUNCTIONS);
    const told = new Set(listedNames(SCRIPT_FUNCTIONS));
    for (const [, , fn, now] of withFn) {
      if (!callable.has(fn!)) continue;
      expect(callable.has(now!), now).toBe(true);
      expect(told.has(now!), now).toBe(true);
      expect(told.has(fn!), fn).toBe(false);
      expect(scriptName(fn!)).toBe(now);
    }
    expect(SCRIPT_DATA.length).toBeGreaterThan(0);
    expect(Bridge).toBeTypeOf('function');
  });

  it('is not listed by apply_edits', () => {
    const schema = editTools.find((t) => t.name === 'apply_edits')!.inputSchema;
    const ops = schema.properties!.edits!.items!.properties!.op!.enum as string[];
    for (const [, , fn] of withFn) expect(ops, fn).not.toContain(fn);
  });
});

describe('with a design open', () => {
  const session = async (): Promise<Session> => {
    const s = new Session(rootedFiles(mkdtempSync(join(tmpdir(), 'drydock-names-'))));
    await run(s, 'new_design', {});
    return s;
  };
  const run = (s: Session, name: string, input: unknown) => tools.find((t) => t.name === name)!.handler(s, input);

  it('takes an edit under either name in apply_edits, and names a refused one as it was written', async () => {
    const s = await session();
    for (const op of ['setPartFlags', 'hideOrLockParts']) {
      await expect(run(s, 'apply_edits', { edits: [{ op, args: [[77], { hidden: true }] }] }), op).rejects.toThrow(`edit 1 (${op}): `);
    }
  });

  it('takes a function under either name in a script', async () => {
    const s = await session();
    const r = await runScript(s, {
      code: 'return [api.shapeNotes(design), api.findShapeFaults(design), typeof api.editWithSymmetry, typeof api.withSymmetry];',
      description: 'ask twice',
    });
    const [old, now, a, b] = r.value as unknown[];
    expect(now).toEqual(old);
    expect([a, b]).toEqual(['function', 'function']);
    await expect(runScript(s, { code: 'api.hideOrLockParts([77], { hidden: true });', description: 'refused' })).rejects.toThrow('there is no part 77');
  });
});
