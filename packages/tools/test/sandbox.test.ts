// SPDX-License-Identifier: MIT
// run_script and its QuickJS sandbox: a script's edits as one undo step, the limits (Review Focus 3: a script that
// loops forever, allocates without bound, or reaches for host objects is stopped with the design unchanged), the bridge,
// inputs as bytes, and runs that leave nothing behind for the next.
import fs, { existsSync, readFileSync } from 'node:fs';
import zlib from 'node:zlib';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, afterEach, describe, expect, it, vi } from 'vitest';
import { tmpdir } from 'node:os';
import { newDesign, pixelsPng, withShapeBudget } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Bridge, SCRIPT_BUDGET } from '../src/sandbox/bridge';
import { newEngine, runSandbox, SCRIPT_LIMITS } from '../src/sandbox/run';
import { runScript, ScriptFailed } from '../src/tools/script';

// Reaching the triangle budget (10,212,765) by building would take gigabytes, so where a test says so, the budget that a
// script's edits share starts with all but 97,222 spent.
const nearly = vi.hoisted(() => ({ spent: 0 }));
vi.mock('../../core-rs/src/api/core', async (original) => {
  const real = await original<typeof import('../../core-rs/src/api/core')>();
  return { ...real, op: ((name, ask) => real.op(name, name === 'read.budget' ? { ...ask, spent: nearly.spent } as never : ask)) as typeof real.op };
});
const NEARLY = 10_212_765 - 97_222;

const tool = (name: string) => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};

/** A session with a new design open, one edit made and undone (so there is redo history to keep too). */
async function fresh(): Promise<Session> {
  const s = new Session(rootedFiles('.'));
  await tool('new_design').handler(s, {});
  await tool('apply_edits').handler(s, { edits: [{ op: 'addRoom', args: [{ box: [[20, 0, 0], [26, 6, 6]] }, { name: 'Undone' }] }], label: 'to redo' });
  await tool('undo').handler(s, {});
  return s;
}

/** Everything a failed script must leave as it was: the design, both histories and the check baseline. */
function state(s: Session) {
  const doc = s.requireDoc('t');
  return { design: doc.design, undo: doc.undoLabel, redo: doc.redoLabel, canUndo: doc.canUndo, canRedo: doc.canRedo, baseline: s.lastProblems };
}
function expectUnchanged(s: Session, before: ReturnType<typeof state>): void {
  const now = state(s);
  expect(now.design).toBe(before.design);
  expect(now.baseline).toBe(before.baseline);
  expect(now).toEqual(before);
}

async function refusalOf(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}

async function failure(p: Promise<unknown>): Promise<ScriptFailed> {
  try {
    await p;
  } catch (e) {
    if (e instanceof ScriptFailed) return e;
    throw e;
  }
  throw new Error('expected the script to fail, and it finished');
}

/**
 * Limits for every test that is not about the time limit: 20 s on the clock, everything else the defaults. The build
 * box is slower and runs 16 workers, and there a memory test was stopped at 1 s before it filled the 64 MB. A test of
 * memory, the budget or the bridge must not depend on how fast the machine is, so it gets room on the clock. The limits
 * are an argument of runScript only, for tests: the run_script tool always runs with SCRIPT_LIMITS, and neither a script
 * nor a model can pass limits.
 */
const ROOMY: Readonly<typeof SCRIPT_LIMITS> = Object.freeze({ ...SCRIPT_LIMITS, timeMs: 20_000 });
const run = (s: Session, input: Parameters<typeof runScript>[1], limits: Readonly<typeof SCRIPT_LIMITS> = ROOMY) => runScript(s, input, limits);

const ROOM = "api.addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' });";

describe('run_script', () => {
  it('a script that builds a room gives one undo step named by its description, and its reads see its own edits', async () => {
    const s = await fresh();
    const r = await run(s, {
      description: 'build the hold',
      code: `
        const before = api.checkDesign(design).problems.length;
        const edit = ${ROOM}
        const after = api.checkDesign(design).problems.length;
        return { before, after, op: edit.op };`,
    });
    expect(r.value).toEqual({ before: 15, after: 16, op: 'addRoom' });
    expect(r.changed).toEqual([1, 2]);
    expect(r.delta.added.map((p) => p.id)).toEqual(['outside-hull', 'outside-hull']);
    const doc = s.requireDoc('t');
    expect(doc.undoLabel).toBe('build the hold');
    expect(doc.canRedo).toBe(false);
    doc.undo();
    expect(doc.undoLabel).toBeNull();
    expect(doc.design.parts).toEqual([]);
  });

  it('several edits are still one step, and the tool reports the value and the console', async () => {
    const s = await fresh();
    const r = await tool('run_script').handler(s, {
      description: 'hold and rename',
      code: `${ROOM}\napi.setDesignProperties({ name: 'Tender' });\nconsole.log('done', 2, { a: 1 });\nreturn [1, 'two'];`,
    });
    expect(r.text).toContain('hold and rename: the design changed, 2 parts added.');
    expect(r.text).toContain('Returned: [\n  1,\n  "two"\n]');
    expect(r.text).toContain('Console:\ndone 2 {"a":1}');
    const doc = s.requireDoc('t');
    expect(doc.design.name).toBe('Tender');
    doc.undo();
    expect(doc.design.parts).toEqual([]);
    expect(doc.undoLabel).toBeNull();
  });

  it('a script with no edits adds no undo step', async () => {
    const s = await fresh();
    const before = state(s);
    const r = await run(s, { description: 'look', code: 'return api.PART_TYPES.RoomVoid;' });
    expect(r.value).toBe(72);
    expect(r.text).toBe('look: the script made no edits, so the design is unchanged.');
    expectUnchanged(s, before);
  });

  it('a thrown error comes back with its message and the console, and the edits before it are not applied', async () => {
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', code: `${ROOM}\nconsole.log('room made');\nthrow new Error('the hatch is too narrow');` }));
    expect(e.kind).toBe('threw');
    expect(e.message).toContain('the script failed, so the design is unchanged');
    expect(e.message).toContain('Error: the hatch is too narrow');
    expect(e.message).toContain('script.js:3');
    expect(e.console).toBe('room made\n');
    expectUnchanged(s, before);
  });

  it('a refused edit throws inside the script, which can catch it and go on', async () => {
    const s = await fresh();
    const r = await run(s, {
      description: 'try then build',
      code: `let said = ''; try { api.deletePart(999); } catch (e) { said = e.message; } ${ROOM} return said;`,
    });
    expect(r.value).toBe('there is no part 999 in this design');
    expect(r.changed).toEqual([1, 2]);
    expect(s.requireDoc('t').undoLabel).toBe('try then build');
  });

  it('inputs arrive as Uint8Array bytes, and bytes and designs go through the api by handle', async () => {
    const s = await fresh();
    const lib = new Uint8Array(readFileSync(new URL('./fixtures/kit-library.SoH', import.meta.url)));
    const r = await run(s, {
      description: 'read inputs',
      inputs: { small: new Uint8Array([1, 2, 3, 4]), lib },
      code: `
        const library = api.loadDesign(inputs.lib);
        return {
          isBytes: inputs.small instanceof Uint8Array,
          small: Array.from(inputs.small),
          libLength: inputs.lib.length,
          handle: Object.keys(library).length === 1 && typeof library.parts === 'undefined',
          pieces: api.kitPieces(library).length > 0,
          back: inputs.small.subarray(1, 3),
          big: 2n ** 70n,
          odd: [NaN, -Infinity],
          library,
        };`,
    });
    const v = r.value as Record<string, unknown>;
    expect(v).toMatchObject({ isBytes: true, small: [1, 2, 3, 4], libLength: lib.length, handle: true, pieces: true, big: 2n ** 70n, odd: [NaN, -Infinity], library: '(a design)' });
    expect(v.back).toBeInstanceOf(Uint8Array);
    expect([...(v.back as Uint8Array)]).toEqual([2, 3]);
  });

  it('refuses inputs that are not bytes, before running anything', async () => {
    const s = await fresh();
    await expect(tool('run_script').handler(s, { code: 'return 1', description: 'x', inputs: { a: 5 } })).rejects.toThrow('inputs.a must be a path to a file in the project folder, or bytes');
    await expect(tool('run_script').handler(s, { code: 'return 1', description: 'x', path: 'a.obj' })).rejects.toThrow('there is no field "path"');
    await expect(tool('run_script').handler(s, { code: '', description: 'x' })).rejects.toThrow('code must be a non-empty string');
  });
});

// Final review I3: over MCP a script's inputs can only be paths, which the host reads through the session's rooted
// file access (the text check first, files the user allowed included) and hands in as bytes.
describe('run_script inputs by path', () => {
  const root = fs.mkdtempSync(join(tmpdir(), 'drydock-inputs-'));
  afterAll(() => fs.rmSync(root, { recursive: true, force: true }));
  fs.copyFileSync(new URL('./fixtures/kit-library.SoH', import.meta.url), join(root, 'kit.SoH'));
  fs.writeFileSync(join(root, 'four.bin'), new Uint8Array([9, 8, 7, 6]));
  async function rooted(): Promise<Session> {
    const s = new Session(rootedFiles(root));
    await tool('new_design').handler(s, {});
    return s;
  }

  it('reads each path in the project folder and hands the script its bytes, beside bytes given in-process', async () => {
    const s = await rooted();
    const r = await tool('run_script').handler(s, {
      description: 'read inputs',
      inputs: { lib: 'kit.SoH', four: 'four.bin' },
      code: 'return { bytes: inputs.four instanceof Uint8Array, four: Array.from(inputs.four), pieces: api.kitPieces(api.loadDesign(inputs.lib)).length };',
    });
    expect(r.text).toMatch(/"bytes": true/);
    expect(r.text).toMatch(/"four": \[\s*9,\s*8,\s*7,\s*6\s*\]/);
    expect(r.text).toMatch(/"pieces": 2/);
    const mixed = await run(s, { description: 'x', inputs: { four: 'four.bin', raw: new Uint8Array([1]) }, code: 'return [inputs.four.length, inputs.raw.length];' });
    expect(mixed.value).toEqual([4, 1]);
  });

  it('refuses a path outside the project folder or missing, naming the input and the folder, before running anything', async () => {
    const s = await rooted();
    const before = state(s);
    const out = await refusalOf(tool('run_script').handler(s, { code: 'api.setDesignProperties({ name: "Ran" });', description: 'x', inputs: { ref: '../elsewhere.png' } }));
    expect(out).toContain(`run_script: inputs.ref: ${resolve(root, '../elsewhere.png')} is outside the project folder `);
    expect(out).toContain(resolve(root));
    const missing = await refusalOf(tool('run_script').handler(s, { code: 'return 1', description: 'x', inputs: { a: 'four.bin', ref: 'none.png' } }));
    expect(missing).toContain(`run_script: inputs.ref: there is no file ${resolve(root, 'none.png')}`);
    expectUnchanged(s, before);
  });

  it('reads a reference picture beside a ship allowed from outside the project folder, as read_reference does', async () => {
    const away = fs.mkdtempSync(join(tmpdir(), 'drydock-inputs-away-'));
    try {
      fs.writeFileSync(join(away, 'ship.SoH'), 'x');
      fs.mkdirSync(join(away, 'references'));
      fs.writeFileSync(join(away, 'references', 'side.png'), new Uint8Array([1, 2, 3]));
      const files = rootedFiles(root);
      files.allow(join(away, 'ship.SoH'));
      const s = new Session(files);
      await tool('new_design').handler(s, {});
      expect((await run(s, { description: 'x', inputs: { ref: join(away, 'references', 'side.png') }, code: 'return inputs.ref.length' })).value).toBe(3);
    } finally {
      fs.rmSync(away, { recursive: true, force: true });
    }
  });

  it('reads a file outside the folder once the user has allowed it (--allow), and only that one', async () => {
    const away = fs.mkdtempSync(join(tmpdir(), 'drydock-inputs-away-'));
    try {
      fs.writeFileSync(join(away, 'ok.bin'), new Uint8Array([1, 2]));
      fs.writeFileSync(join(away, 'no.bin'), new Uint8Array([3]));
      const files = rootedFiles(root);
      files.allow(join(away, 'ok.bin'));
      const s = new Session(files);
      await tool('new_design').handler(s, {});
      expect((await run(s, { description: 'x', inputs: { ok: join(away, 'ok.bin') }, code: 'return inputs.ok.length' })).value).toBe(2);
      expect(await refusalOf(run(s, { description: 'x', inputs: { no: join(away, 'no.bin') }, code: 'return 1' }))).toMatch(/^run_script: inputs\.no: .* is outside the project folder /);
    } finally {
      fs.rmSync(away, { recursive: true, force: true });
    }
  });

  it("counts the inputs' bytes against the run's byte budget", async () => {
    const s = await rooted();
    const limits = { ...ROOMY, runBytes: 6 };
    const out = await refusalOf(run(s, { description: 'x', inputs: { four: 'four.bin', more: new Uint8Array(3) }, code: 'return 1' }, limits));
    expect(out).toBe("run_script: inputs.more takes the inputs to 7 bytes; a script's inputs come to at most 6 bytes in all");
    expect((await run(s, { description: 'x', inputs: { four: 'four.bin' }, code: 'return inputs.four.length' }, limits)).value).toBe(4);
  });
});

// Review Focus 3: each runaway or escape attempt is stopped or finds nothing, and the design and history are unchanged.
describe('the sandbox stops runaway scripts', () => {
  it('a script that loops forever is stopped at the 1 s time limit', async () => {
    expect(SCRIPT_LIMITS).toMatchObject({ timeMs: 1000, coreMs: 10_000 });
    const s = await fresh();
    const before = state(s);
    const t0 = Date.now();
    const e = await failure(runScript(s, { description: 'x', code: `${ROOM}\nwhile (true) {}` }));
    const took = Date.now() - t0;
    expect(e.kind).toBe('time');
    expect(e.message).toContain('ran past its time limit (1000 ms)');
    expect(e.message).toContain('If the script reads the design between edits, read it less often and make fewer edits a call; otherwise check it for a loop that never ends.');
    expect(took).toBeGreaterThanOrEqual(1000);
    // Only that it stopped, not how soon after the limit: making and dropping the engine takes longer on a slow machine.
    expect(took).toBeLessThan(20_000);
    expectUnchanged(s, before);
  });

  it('a loop that catches every error, calling the api, is stopped too', async () => {
    const s = await fresh();
    const before = state(s);
    const e = await failure(runScript(s, { description: 'x', code: `${ROOM}\nfor (;;) { try { api.checkDesign(design); } catch (e) {} }` }));
    expect(e.kind).toBe('time');
    expectUnchanged(s, before);
  });

  it.each([
    ['buffers that pile up', 'const a = []; for (;;) a.push(new Float64Array(100000));'],
    ['strings that pile up', "const a = []; for (;;) a.push('x'.repeat(1000000) + a.length);"],
    ['one huge string', "return 'x'.repeat(2 ** 28).length;"],
    ['one huge buffer', 'return new Uint8Array(1024 * 1024 * 1024).length;'],
    ['small objects that pile up', 'const a = []; for (let i = 0; ; i++) a.push({ i });'],
  ])('%s are stopped at the 64 MB memory limit', async (_name, body) => {
    expect(SCRIPT_LIMITS.memoryBytes).toBe(64 * 1024 * 1024);
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', code: `${ROOM}\n${body}` }));
    expect(e.kind).toBe('memory');
    expect(e.message).toContain('the script used more than its memory limit (64 MB) and was stopped');
    expectUnchanged(s, before);
  });

  // Review finding I1: WebAssembly memory never shrinks, so once the cap is reached the run fails, whatever the script
  // does next. A script that catches the out-of-memory error and goes on to edit must not have its edits applied.
  it.each([
    ['a script that catches the out-of-memory error and edits', `let a = []; try { for (;;) a.push(new Float64Array(1e5)); } catch (e) {}
a = null;
${ROOM}
return 'survived';`],
    ['promise jobs that run out of memory', `${ROOM}
const f = () => Promise.resolve().then(f); f(); return 1;`],
  ])('%s still fails at the memory limit, and nothing is applied', async (_name, code) => {
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', code }));
    expect(e.kind).toBe('memory');
    expect(e.message).toContain('the script used more than its memory limit (64 MB) and was stopped');
    expectUnchanged(s, before);
  });

  it('deep recursion stops with an error, and the next run works', async () => {
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', code: `${ROOM}\nfunction f(n) { return f(n + 1) + 1; }\nreturn f(0);` }));
    expect(e.kind).toBe('threw');
    expect(e.reason).toMatch(/stack/i);
    expectUnchanged(s, before);
    expect((await run(s, { description: 'y', code: 'return 1 + 1;' })).value).toBe(2);
  });

  it('a promise that never settles fails the run', async () => {
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', code: `${ROOM}\nawait new Promise(() => {});` }));
    expect(e.reason).toContain('never settled');
    expectUnchanged(s, before);
  });

  it('console output and the returned value are capped', async () => {
    const s = await fresh();
    const r = await run(s, { description: 'x', code: "for (let i = 0; i < 2000; i++) console.log('x'.repeat(100)); return 1;" });
    expect(r.console.length).toBeLessThan(SCRIPT_LIMITS.consoleChars + 200);
    expect(r.console).toContain(`(console output cut at ${SCRIPT_LIMITS.consoleChars} characters)`);
    const before = state(s);
    const big = await failure(run(s, { description: 'x', code: `${ROOM}\nreturn 'x'.repeat(2 * 1024 * 1024);` }));
    expect(big.reason).toContain('too large to pass back');
    const bytes = await failure(run(s, { description: 'x', code: `${ROOM}\nreturn new Uint8Array(2000);` }, { ...ROOMY, valueBytes: 1000 }));
    expect(bytes.reason).toContain('too many bytes');
    expectUnchanged(s, before);
  });
});

describe('the sandbox reaches no host object', () => {
  const ES_GLOBALS = [
    'AggregateError', 'Array', 'ArrayBuffer', 'BigInt', 'BigInt64Array', 'BigUint64Array', 'Boolean', 'DataView', 'Date', 'Error', 'EvalError',
    'FinalizationRegistry', 'Float16Array', 'Float32Array', 'Float64Array', 'Function', 'Infinity', 'Int16Array', 'Int32Array', 'Int8Array',
    'InternalError', 'Iterator', 'JSON', 'Map', 'Math', 'NaN', 'Number', 'Object', 'Promise', 'Proxy', 'RangeError', 'ReferenceError', 'Reflect',
    'RegExp', 'Set', 'SharedArrayBuffer', 'String', 'Symbol', 'SyntaxError', 'TypeError', 'URIError', 'Uint16Array', 'Uint32Array', 'Uint8Array',
    'Uint8ClampedArray', 'WeakMap', 'WeakRef', 'WeakSet', 'decodeURI', 'decodeURIComponent', 'encodeURI', 'encodeURIComponent', 'escape', 'eval',
    'globalThis', 'isFinite', 'isNaN', 'parseFloat', 'parseInt', 'undefined', 'unescape',
  ];

  it.each([
    ['globalThis holds the language and the five sandbox globals only', 'return Object.getOwnPropertyNames(globalThis).sort();', [...ES_GLOBALS, 'api', 'console', 'design', 'inputs', 'values'].sort()],
    [
      "Function('return this')() is the sandbox's own global",
      "const g = Function('return this')(); return [g === globalThis, typeof g.process, typeof g.require, typeof g.hostCall];",
      [true, 'undefined', 'undefined', 'undefined'],
    ],
    ['import() loads nothing', "try { await import('node:fs'); return 'loaded'; } catch (e) { return e instanceof Error; }", true],
    ['require is not there', "try { require('node:fs'); return 'found'; } catch (e) { return [e.name, typeof require]; }", ['ReferenceError', 'undefined']],
    ['process is not there', "try { process.exit(1); return 'found'; } catch (e) { return [e.name, typeof process]; }", ['ReferenceError', 'undefined']],
    [
      'climbing constructors reaches the sandbox Function, not the host one',
      "try { ({}).constructor.constructor('return process')(); return 'found'; } catch (e) { return [e.name, api.checkDesign.constructor('return typeof process')(), (() => {}).constructor === Function]; }",
      ['ReferenceError', 'undefined', true],
    ],
    [
      'api functions, their results and data are the sandbox own values',
      `const made = api.newDesign('spacecraft');
       const box = api.box([0, 0, 0], [1, 1, 1]);
       return [
         Object.getPrototypeOf(api.checkDesign) === Function.prototype,
         Object.getPrototypeOf(api.EDIT_DOCS) === Object.prototype,
         Object.getPrototypeOf(box) === Object.prototype || Array.isArray(box),
         Object.keys(made).length, Object.isFrozen(made), typeof made.parts,
         typeof api.DesignDocument, typeof api.commandOf, typeof api.commandOfEdits,
         typeof hostCall, typeof hostLog, Object.isFrozen(api),
       ];`,
      [true, true, true, 1, true, 'undefined', 'undefined', 'undefined', 'undefined', 'undefined', 'undefined', true],
    ],
  ])('%s', async (_name, code, expected) => {
    const s = await fresh();
    const before = state(s);
    const r = await run(s, { description: 'escape', code });
    expect(r.value).toEqual(expected);
    expectUnchanged(s, before);
  });

  it('an escape attempt after an edit fails the run, and the edit is not applied', async () => {
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', code: `${ROOM}\n({}).constructor.constructor('return process')().exit(1);` }));
    expect(e.reason).toContain('ReferenceError');
    expectUnchanged(s, before);
  });

  it('the bridge answers api names only, never HOST_ONLY ones or object built-ins', () => {
    const b = new Bridge(newDesign('spacecraft'));
    for (const name of ['DesignDocument', 'commandOf', 'commandOfEdits', 'sharedBufferViews', '__proto__', 'constructor', 'toString', 'hasOwnProperty', 'valueOf']) {
      expect(() => b.call(name, [])).toThrow(/no api function named/);
      expect(() => b.data(name)).toThrow(/no api data named/);
    }
    expect(() => b.call('PART_TYPES', [])).toThrow('api.PART_TYPES is data, not a function');
  });

  it('a __proto__ key from a script does not reach a host prototype, and forged handles are refused', () => {
    const b = new Bridge(newDesign('spacecraft'));
    const v = b.fromWire({ json: '{"__proto__": {"polluted": 1}, "a": {"constructor": {"prototype": {"polluted": 1}}}}', bytes: [] }) as Record<string, unknown>;
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
    expect(Object.getPrototypeOf(v)).toBe(Object.prototype);
    expect(Object.hasOwn(v, '__proto__')).toBe(false);
    expect(() => b.fromWire({ json: '{"\\u0000d": 5}', bytes: [] })).toThrow(/not a handle/);
    expect(() => b.fromWire({ json: '{"\\u0000b": 0}', bytes: [] })).toThrow(/not a handle/);
    expect(b.fromWire({ json: '{"\\u0000d": 0}', bytes: [] })).toBe(b.working);
  });
});

describe('runs leave nothing behind', () => {
  it("one run's globals and prototype changes are gone in the next", async () => {
    const s = await fresh();
    await run(s, { description: 'x', code: 'globalThis.left = 1; Object.prototype.polluted = 2; Array.prototype.push = null; return 0;' });
    const r = await run(s, { description: 'y', code: "const a = []; a.push(1); return [typeof left, ({}).polluted, a.length];" });
    // undefined in an array comes back as null, as JSON gives it.
    expect(r.value).toEqual(['undefined', null, 1]);
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });

  it('two runs started together each make their own undo step', async () => {
    const s = await fresh();
    const [a, b] = await Promise.all([
      run(s, { description: 'first', code: "api.addRoom({ box: [[0, 0, 0], [6, 6, 6]] }, { name: 'A' }); return 'a';" }),
      run(s, { description: 'second', code: "api.addRoom({ box: [[10, 0, 0], [16, 6, 6]] }, { name: 'B' }); return 'b';" }),
    ]);
    expect([a.value, b.value]).toEqual(['a', 'b']);
    const doc = s.requireDoc('t');
    expect(doc.design.parts.length).toBe(4);
    const labels = [doc.undoLabel];
    doc.undo();
    labels.push(doc.undoLabel);
    expect(labels.sort()).toEqual(['first', 'second']);
  });
});

// Review finding C1: the api's font option took a file path, and the core read it, so a script could read any font on
// disk, test whether a path exists, reach a share named by a UNC path or block on a device. The api now takes a font's
// name or bytes only, and a path is refused before anything is read.
describe('a script reaches no file through the api', () => {
  afterEach(() => vi.restoreAllMocks());
  const font = join(dirname(fileURLToPath(import.meta.url)), '..', '..', 'core-rs', 'assets', 'fonts', 'Antonio.ttf');

  it('a font path of any kind is refused, and the host reads no file', async () => {
    const s = await fresh();
    await run(s, { description: 'warm', code: "api.generateTexture('lettering', { text: 'A', font: 'lcars' }); return 0;" });
    const before = state(s);
    const fontBytes = new Uint8Array(readFileSync(font));
    const spies = (['readFileSync', 'openSync', 'statSync', 'lstatSync', 'existsSync', 'readdirSync', 'accessSync'] as const)
      .map((n) => vi.spyOn(fs as unknown as Record<string, (...a: unknown[]) => unknown>, n));
    const paths = [font, font.replace(/Antonio/, 'Missing'), '\\\\attacker.example\\share\\a.ttf', 'CONIN$', '/dev/zero'];
    const e = await failure(run(s, {
      description: 'x',
      inputs: { font: fontBytes },
      code: `${ROOM}
        const out = [];
        for (const p of ${JSON.stringify(paths)}) {
          try { api.generateTexture('lettering', { text: 'HI', font: p }); out.push('read'); } catch (e) { out.push(e.message); }
        }
        out.push(api.generateTexture('lettering', { text: 'HI', font: inputs.font }).size);
        console.log(JSON.stringify(out));
        throw new Error('stop');`,
    }));
    const out = JSON.parse(e.console) as unknown[];
    expect(out.slice(0, paths.length)).toEqual(paths.map(() => expect.stringMatching(/opts\.font must be a font: 'sans', 'lcars', 'pixel' or its bytes/)));
    expect(out[paths.length]).toEqual([expect.any(Number), expect.any(Number)]);
    // The only file a run reads is the engine's own .wasm, from the QuickJS package, as each run makes a fresh instance.
    expect(spies.flatMap((x) => x.mock.calls).filter((c) => !/quickjs[^]*\.wasm$/.test(String(c[0])))).toEqual([]);
    expectUnchanged(s, before);
  });
});

// Review finding I2: the time limit is checked between api calls, so one slow call ran on (a 4096 px contact sheet took
// 12.5 s), and every design a call returned was kept until the run ended. Each run now has a host-side budget.
describe('host work is bounded per run', () => {
  it('the budget is the one the report states', () => {
    expect(SCRIPT_LIMITS).toMatchObject({
      heldDesigns: 16, heldBytes: 128 * 1024 * 1024, callPixels: 512 * 512, runPixels: 4 * 512 * 512, runStepPixels: 20 * 1024 * 1024, callBytes: 8 * 1024 * 1024, runBytes: 32 * 1024 * 1024,
    });
  });

  // Review I3: each shape is capped, but a run's edits together could still build enough triangles to exhaust the
  // process's memory. A run shares one budget, Drydock's safety limit (core MAX_SHAPE_TRIANGLES).
  const BIG_DOOR = 'api.addDoor({ shapes: [{ shape: "sphere", args: [[0, 0, 0], 50, 256, 128] }] });';
  afterEach(() => void (nearly.spent = 0));
  it('a run whose edits build more triangles from shapes than one call may is stopped, with the design unchanged', async () => {
    const s = await fresh();
    const before = state(s);
    nearly.spent = NEARLY;
    const e = await failure(run(s, { description: 'x', code: [BIG_DOOR, BIG_DOOR].join('\n') }));
    expect(e.reason).toMatch(/one call may build at most 10,212,765 triangles/);
    expectUnchanged(s, before);
  }, 60_000);

  it("a script's shapes are counted once each, however many edits it has made since", async () => {
    const s = await fresh();
    nearly.spent = NEARLY;
    // Five spheres of about 10,000 triangles: under the budget together, over it if each edit counted the ones before.
    const code = `for (let i = 0; i < 5; i++) api.addPartOfType('Mesh', { faces: { shapes: [{ shape: 'sphere', args: [[20 * i, 0, 0], 5, 128, 40] }] } });`;
    await run(s, { description: 'x', code });
    expect(s.requireDoc('t').design.parts).toHaveLength(5);
  }, 60_000);

  it('apply_edits refuses a batch over the same budget in all, with the design unchanged', async () => {
    const s = await fresh();
    const before = state(s);
    const door = { op: 'addDoor', args: [{ shapes: [{ shape: 'sphere', args: [[0, 0, 0], 50, 256, 128] }] }] };
    nearly.spent = NEARLY;
    const out = await withShapeBudget(() => refusalOf(tool('apply_edits').handler(s, { edits: [door, door], label: 'two doors' })));
    expect(out).toMatch(/edit 2 \(addDoor\).*one call may build at most 10,212,765 triangles/);
    expectUnchanged(s, before);
  }, 60_000);

  it("the review's contact sheet (four views at 4096 px) is refused before anything is drawn", async () => {
    const s = await fresh();
    const before = state(s);
    const code = `${ROOM}\nreturn api.contactSheet(design, api.VIEW_NAMES.slice(0, 4), { size: 4096 }).length;`;
    // The bridge refuses before it charges the pixels or calls the core, so nothing charged means nothing drawn.
    const bridge = new Bridge(newDesign('spacecraft'));
    expect(runSandbox(await newEngine(), code, bridge, {}, ROOMY)).toMatchObject({ ok: false, kind: 'threw' });
    expect(bridge.spent.pixels).toBe(0);
    const e = await failure(run(s, { description: 'x', code }));
    expect(e.reason).toContain('api.contactSheet would draw 67,108,864 pixels; one image call in a script draws at most 262,144 (512 x 512)');
    expectUnchanged(s, before);
  });

  it.each([
    ['a render at the default size', 'api.render(design)', 'api.render would draw 589,824 pixels'],
    ['a large render', 'api.render(design, { size: 4096 })', 'api.render would draw 16,777,216 pixels'],
    ['a sheet of four default tiles', 'api.contactSheetWithNotes(design, api.VIEW_NAMES.slice(0, 4))', 'api.contactSheetWithNotes would draw 1,048,576 pixels'],
    ['a large texture', "api.generateTexture('hullPlating', { sizePx: 4096 })", 'api.generateTexture would draw 16,777,216 pixels'],
    ['a large panel', "api.generateTexture('lcarsPanel', { widthPx: 4096, heightPx: 2048 })", 'api.generateTexture would draw 8,388,608 pixels'],
    ['a large warning sign', "api.generateTexture('warningSign', { text: 'DANGER', sizePx: 512 })", 'api.generateTexture would draw'],
    ['large lettering', "api.generateTexture('lettering', { text: 'HI', sizePx: 1024 })", 'api.generateTexture would draw'],
    ['a large screen', "api.renderScreen(Object.keys(api.SCREEN_LAYOUTS)[0], 'lcars', { width: 4096, height: 4096 })", 'api.renderScreen would draw 16,777,216 pixels'],
    ['a large marking sheet', 'api.markingLayer(design, [], { slot: 2, imagePx: 4096 })', 'api.markingLayer would draw 16,777,216 pixels'],
  ])('%s is refused', async (_name, call, message) => {
    const bridge = new Bridge(newDesign('spacecraft'));
    const out = runSandbox(await newEngine(), `try { ${call}; return 'drawn'; } catch (e) { return e.message; }`, bridge, {}, ROOMY);
    expect(out).toMatchObject({ ok: true });
    const value = (out as { value: string }).value;
    expect(value).toContain(message);
    expect(value).toContain('one image call in a script draws at most 262,144 (512 x 512)');
    // Refused before the pixels are charged or the core is called: nothing was drawn.
    expect(bridge.spent.pixels).toBe(0);
  });

  it('a run draws 1,048,576 pixels in all; the call past that is refused', async () => {
    const s = await fresh();
    const r = await run(s, {
      description: 'x',
      code: `const sizes = [];
        for (let i = 0; i < 5; i++) {
          try { sizes.push(api.generateTexture('stripes', { colours: [[0, 0, 0], [255, 255, 255]], sizePx: 512 }).size[0]); } catch (e) { return [sizes, e.message]; }
        }
        return [sizes, 'all drawn'];`,
    });
    expect(r.value).toEqual([[512, 512, 512, 512], expect.stringContaining('a script draws at most 1,048,576 pixels in all, and this run has drawn 1,048,576')]);
  });

  // Review I1 of the tool-limits branch: the textures a script generates count in the run's image budget too, from
  // their options before drawing, and by their real size once drawn.
  it("a generated texture counts in the run's image budget, at its real size once drawn", () => {
    const stripes = ['stripes', { colours: [[0, 0, 0], [255, 255, 255]], sizePx: 64 }];
    const bridge = new Bridge(newDesign('spacecraft'), { ...SCRIPT_BUDGET, runImagePixels: 64 * 64 + 100 });
    bridge.call('generateTexture', stripes);
    expect(bridge.spent.imagePixels).toBe(64 * 64);
    expect(() => bridge.call('generateTexture', stripes)).toThrow(/a script decodes and draws at most 4,196 pixels of images in all, and this run has used 4,096; api\.generateTexture would draw 4,096 more/);
    expect(bridge.spent.imagePixels).toBe(64 * 64);
    // A tall wall is taller than its width: the estimate is its width squared, and what counts is its real size.
    const wall = new Bridge(newDesign('spacecraft'));
    const g = wall.call('generateTexture', ['wallPanels', { sizePx: 64, wallFt: 40 }]) as { size: [number, number] };
    expect(g.size[1]).toBeGreaterThan(g.size[0]);
    expect(wall.spent.pixels).toBe(g.size[0] * g.size[1]);
    expect(wall.spent.imagePixels).toBe(g.size[0] * g.size[1]);
  });

  it('bytes passed to one call, and to the api over a run, are capped', async () => {
    const s = await fresh();
    const big = new Uint8Array(9 * 1024 * 1024);
    const one = await run(s, { description: 'x', inputs: { big }, code: 'try { api.loadDesign(inputs.big); } catch (e) { return e.message; }' });
    expect(one.value).toContain('api.loadDesign was passed 9,437,184 bytes; one api call in a script takes at most 8,388,608 (8 MB)');
    const three = new Uint8Array(3 * 1024 * 1024);
    const capped = await run(s, {
      description: 'x', inputs: { three },
      code: 'let n = 0; for (;;) { try { api.resizeToLimit(inputs.three); } catch (e) { if (/in all/.test(e.message)) return [n, e.message]; } n++; }',
    });
    expect(capped.value).toEqual([10, expect.stringContaining('a script passes at most 33,554,432 bytes (32 MB) to the api in all, and this run has passed 31,457,280')]);
  });

  it('a run keeps at most 16 designs it got back from the api', async () => {
    const s = await fresh();
    const lib = new Uint8Array(readFileSync(new URL('./fixtures/kit-library.SoH', import.meta.url)));
    const r = await run(s, {
      description: 'x', inputs: { lib },
      code: 'const kept = []; for (let i = 0; i < 40; i++) { try { kept.push(api.loadDesign(inputs.lib)); } catch (e) { return [i, e.message]; } }',
    });
    expect(r.value).toEqual([16, expect.stringContaining('a script keeps at most 16 designs it got from the api, and this run has 16')]);
  });

  const draco = resolve(dirname(fileURLToPath(import.meta.url)), '../../../resources/AEC Draco.SoH');
  it.skipIf(!existsSync(draco))("the review's loadDesign loop on the AEC Draco keeps at most 128 MB of designs and passes at most 32 MB", async () => {
    // At 1 s the time limit stops this loop after about eight loads here; with 20 s the budget has to stop it, and
    // out.ok shows it did, however fast the machine.
    const bridge = new Bridge(newDesign('spacecraft'));
    const out = runSandbox(
      await newEngine(),
      "const seen = []; for (;;) { try { api.loadDesign(inputs.lib); } catch (e) { seen.push(e.message); if (/in all/.test(e.message)) return seen; } }",
      bridge, { lib: new Uint8Array(readFileSync(draco)) }, ROOMY,
    );
    expect(out.ok).toBe(true);
    const seen = (out as { value: string[] }).value;
    expect(seen[0]).toMatch(/^a script keeps at most 128 MB of designs it got from the api, and this run holds about 1\d\d MB, so the design from api.loadDesign/);
    expect(seen.at(-1)).toContain('a script passes at most 33,554,432 bytes (32 MB) to the api in all');
    const spent = bridge.spent;
    // About 17.9 MB a Draco by the estimate (measured: 12.7 MB of heap and 5.5 MB of byte buffers), so seven are kept.
    expect(spent.heldDesigns).toBe(7);
    expect(spent.heldBytes).toBeLessThanOrEqual(128 * 1024 * 1024);
    // 18 loads of the 1.8 MB file pass 31.2 MB; the 19th would go past 32 MB.
    expect(spent.bytes).toBe(18 * 1819552);
  });
});

// Re-review of fix round 1: the byte lists were counted with ctx.getLength, which in quickjs-emscripten-core 0.32.0
// reads its answer through a view on WebAssembly memory made when the context is. Once the memory grows, that view is
// detached and every count read 0, so bytes stopped crossing in either direction. Each test here grows the memory
// first (and checks that it grew), then passes bytes.
describe('bytes still cross after the sandbox memory grows', () => {
  const GROW = 'let junk = []; for (let i = 0; i < 30; i++) junk.push(new Float64Array(100000)); junk = null;';
  const lib = new Uint8Array(readFileSync(new URL('./fixtures/kit-library.SoH', import.meta.url)));

  async function grown(code: string, inputs: Record<string, Uint8Array> = {}) {
    const engine = await newEngine();
    const start = engine.getWasmMemory().buffer.byteLength;
    const out = runSandbox(engine, code, new Bridge(newDesign('spacecraft')), inputs, ROOMY);
    expect(engine.getWasmMemory().buffer.byteLength).toBeGreaterThan(start);
    return out;
  }

  it.each([
    ['in the script', `${GROW}\n`],
    ['in a promise job', `await null; ${GROW}\n`],
  ])('after growth %s, bytes passed to the api arrive', async (_name, grow) => {
    const out = await grown(`${grow}
      const tiny = (() => { try { api.loadDesign(new Uint8Array([1, 2, 3])); return 'loaded'; } catch (e) { return e.message; } })();
      const pieces = api.kitPieces(api.loadDesign(inputs.lib)).length;
      const png = api.generateTexture('stripes', { colours: [[0, 0, 0], [255, 255, 255]], sizePx: 64 }).png;
      const resized = api.resizeToLimit(png);
      return { tiny, pieces, png: png instanceof Uint8Array && png.length > 0, resized: resized !== null && typeof resized === 'object' };`, { lib });
    expect(out).toMatchObject({ ok: true });
    const v = (out as { value: Record<string, unknown> }).value;
    expect(v.tiny).not.toMatch(/NUL character|not a handle/);
    expect(v.pieces).toBeGreaterThan(0);
    expect(v).toMatchObject({ png: true, resized: true });
  });

  it.each([
    ['in the script', `${GROW}\n`],
    ['in a promise job', `await null; ${GROW}\n`],
  ])('after growth %s, bytes in the returned value come back', async (_name, grow) => {
    const out = await grown(`${grow}return { b: new Uint8Array([7, 8, 9]), c: inputs.small };`, { small: new Uint8Array([1, 2]) });
    expect(out).toMatchObject({ ok: true });
    const v = (out as { value: { b: Uint8Array; c: Uint8Array } }).value;
    expect([...v.b]).toEqual([7, 8, 9]);
    expect([...v.c]).toEqual([1, 2]);
  });

  // Safety nets (they pass on the old code too): executePendingJobs in the same library reads which context a job ran
  // in through a view made before the jobs run, so after growth it reads undefined and opens a second context to read
  // the result. The result and any error are still read right (handles belong to the runtime), and the instance is
  // dropped after the run; these show that a throw and the time limit in a promise job are still told apart.
  it('after growth in a promise job, the time limit still stops the script', async () => {
    const engine = await newEngine();
    const start = engine.getWasmMemory().buffer.byteLength;
    const out = runSandbox(engine, `await null; ${GROW}\nwhile (true) {}`, new Bridge(newDesign('spacecraft')), {}, { ...SCRIPT_LIMITS, timeMs: 3000 });
    expect(engine.getWasmMemory().buffer.byteLength).toBeGreaterThan(start);
    expect(out).toMatchObject({ ok: false, kind: 'time' });
  });

  it('the time of drawPicture is given back up to a limit for the run, and then stops it', async () => {
    const slow = Object.assign(new Bridge(newDesign('spacecraft')), {
      call: () => {
        for (const end = Date.now() + 40; Date.now() < end; );
        return null;
      },
    }) as unknown as Bridge;
    const out = runSandbox(await newEngine(), 'for (let i = 0; i < 50; i++) api.drawPicture({});', slow, {}, { ...SCRIPT_LIMITS, timeMs: 200, drawMs: 200 });
    expect(out).toMatchObject({ ok: false, kind: 'time' });
    expect((out as { error: string }).error).toContain('draw_picture');
  });

  describe("the core's work has a time limit of its own", () => {
    /** A bridge whose every call takes 40 ms. */
    const slow = () => Object.assign(new Bridge(newDesign('spacecraft')), {
      call: () => {
        for (const end = Date.now() + 40; Date.now() < end; );
        return null;
      },
    }) as unknown as Bridge;
    const cuts = (n: number) => `for (let i = 0; i < ${n}; i++) api.cutPart(1, {}, {}); return 'done';`;

    it("api calls don't use up the script's own time", async () => {
      const out = runSandbox(await newEngine(), cuts(15), slow(), {}, { ...SCRIPT_LIMITS, timeMs: 300, coreMs: 20_000 });
      expect(out).toMatchObject({ ok: true, value: 'done' });
    });

    it('a loop of api calls that never ends is stopped at the limit for them', async () => {
      const began = Date.now();
      const out = runSandbox(await newEngine(), 'for (;;) { try { api.cutPart(1, {}, {}); } catch (e) {} }', slow(), {}, { ...SCRIPT_LIMITS, timeMs: 5000, coreMs: 400 });
      expect(out).toMatchObject({ ok: false, kind: 'time' });
      expect((out as { error: string }).error).toContain('longer than 400 ms in all');
      expect(Date.now() - began).toBeLessThan(5000 + 400 + 3000);
    });

    it("an endless loop after api calls is stopped at the script's own limit, and a call that fails counts as the core's too", async () => {
      const failing = Object.assign(slow(), { call: () => { for (const end = Date.now() + 40; Date.now() < end; ); throw new Error('no'); } }) as unknown as Bridge;
      const out = runSandbox(await newEngine(), 'let n = 0; while (n < 15) { try { api.cutPart(1, {}, {}); } catch (e) { n++; } } console.log(n); for (;;) {}', failing, {}, { ...SCRIPT_LIMITS, timeMs: 300, coreMs: 20_000 });
      expect(out).toMatchObject({ ok: false, kind: 'time', console: '15\n' });
      expect((out as { error: string }).error).toContain('time limit (300 ms)');
    });

    it('the refusal says how many edits it had made', async () => {
      const s = await fresh();
      const e = await failure(runScript(s, { description: 'x', code: `${ROOM}\nwhile (true) {}` }));
      expect(e.message).toContain('It had made 1 edit, which is undone.');
    });
  });

  it('after growth, a script that throws in a promise job is reported with its own message', async () => {
    const out = await grown(`await null; ${GROW}\nthrow new Error('the hatch is too narrow');`);
    expect(out).toMatchObject({ ok: false, kind: 'threw' });
    expect((out as { error: string }).error).toContain('the hatch is too narrow');
  });

  it('after growth, run_script applies the edits of a script that passed bytes, as one step', async () => {
    const s = await fresh();
    const r = await run(s, {
      description: 'grow then build', inputs: { lib },
      code: `${GROW}\nawait null;\napi.kitPieces(api.loadDesign(inputs.lib));\n${ROOM}\nreturn new Uint8Array([5]);`,
    });
    expect([...(r.value as Uint8Array)]).toEqual([5]);
    expect(s.requireDoc('t').undoLabel).toBe('grow then build');
  });
});

// Re-review of the file-request fix round 1: builder calls a script made directly ran on the host with no triangle
// count. api.array(api.sphere([0,0,0],5,32,16), 1000, [20,0,0]) ran 16.7 s and reached 2.8 GB; with a 64 x 32 sphere the
// process died of heap exhaustion. The core builders now refuse before building past MAX_SHAPE_TRIANGLES (one call), and
// the bridge counts the triangles of every faces value a call returns, and those an edit adds to the working design,
// against one total for the run: SCRIPT_BUDGET.runTriangles, four times the call budget.
describe('triangles a script builds are bounded per call and per run', () => {
  const sphereTris = (seg: number, rings: number): number => 2 * seg * rings - 2 * seg;

  it("the run total is four times the call's budget, Drydock's safety limit", () => {
    expect(SCRIPT_LIMITS.runTriangles).toBe(4 * 10_212_765);
  });

  it.each([
    ['first', 96, 64],
    ['second', 128, 64],
  ])("the re-review's %s probe is refused before the copies are built, with the design unchanged", async (_n, seg, rings) => {
    // The faces a script holds are in the sandbox's memory, whose 64 MB hold no sphere of over 10,212 triangles.
    const limits = { ...ROOMY, memoryBytes: 512 * 1024 * 1024 };
    const code = `return api.array(api.sphere([0, 0, 0], 5, ${seg}, ${rings}), 1000, [20, 0, 0]).length;`;
    const bridge = new Bridge(newDesign('spacecraft'));
    const heap = process.memoryUsage().heapUsed;
    const out = runSandbox(await newEngine(limits.memoryBytes), code, bridge, {}, limits);
    expect(out).toMatchObject({ ok: false, kind: 'threw' });
    expect((out as { error: string }).error).toMatch(/1,000 copies of [\d,]+ triangles make [\d,]+ triangles, and one call may build at most 10,212,765/);
    // Only the sphere was built: the bridge counted it and nothing else, and the heap grew by far less than the copies
    // would take (about 3 KB a face: 1.5 GB for the first probe).
    expect(bridge.spent.triangles).toBe(sphereTris(seg, rings));
    expect(process.memoryUsage().heapUsed - heap).toBeLessThan(200 * 1024 * 1024);
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', code }, limits));
    expect(e.reason).toContain('one call may build at most 10,212,765');
    expectUnchanged(s, before);
  }, 60_000);

  // These two run with a small run total (runTriangles: 5,000), so the loops are short on any machine; the counting is
  // the same at the real figure.
  const SMALL: Readonly<typeof SCRIPT_LIMITS> = Object.freeze({ ...ROOMY, runTriangles: 5000 });

  it('builder results count against the run: the call past the total is refused, and so is every builder call after it', async () => {
    const bridge = new Bridge(newDesign('spacecraft'), SMALL);
    const code = `const seen = [];
      for (let i = 0; i < 30; i++) { try { api.sphere([0, 0, 0], 5, 16, 8); seen.push('ok'); } catch (e) { seen.push(e.message); } }
      try { api.box([0, 0, 0], [1, 1, 1]); seen.push('box ok'); } catch (e) { seen.push(e.message); }
      seen.push(api.checkDesign(design).problems.length >= 0 ? 'reads still work' : '');
      return seen;`;
    const out = runSandbox(await newEngine(), code, bridge, {}, SMALL);
    expect(out).toMatchObject({ ok: true });
    const seen = (out as { value: string[] }).value;
    const each = sphereTris(16, 8);
    const fits = Math.floor(5000 / each);
    expect(seen.slice(0, fits)).toEqual(Array(fits).fill('ok'));
    expect(seen[fits]).toBe(
      `api.sphere made ${each} triangles, and a script may build at most 5,000 in all; this run had built ${(fits * each).toLocaleString('en-US')} before it`,
    );
    expect(seen[fits + 1]).toMatch(/^this run has built [\d,]+ triangles, past the 5,000 a script may build in all, so api.sphere wasn't called/);
    expect(seen.at(-2)).toMatch(/so api.box wasn't called/);
    expect(seen.at(-1)).toBe('reads still work');
    expect(bridge.spent.triangles).toBe((fits + 1) * each);
  });

  it('triangles an edit adds to the working design count too: duplicating a part over and over is stopped', async () => {
    const s = await fresh();
    const before = state(s);
    const code = `api.addPartOfType('Mesh', { faces: api.sphere([0, 0, 0], 5, 16, 8) });
      // The new design's first part takes id 1.
      for (let i = 0; i < 40; i++) api.duplicatePart(1, api.translation([0, 0, 12 * (i + 1)]));`;
    const e = await failure(run(s, { description: 'x', code }, SMALL));
    expect(e.reason).toMatch(/api.duplicatePart added 224 triangles to the design, and a script may build at most 5,000 in all/);
    expectUnchanged(s, before);
  });

  it('a script that builds a few capped pieces and combines them into one part still works', async () => {
    const s = await fresh();
    const r = await run(s, {
      description: 'pods',
      code: `const circle = (n, r) => Array.from({ length: n }, (_, i) => [r * Math.cos(2 * Math.PI * i / n), r * Math.sin(2 * Math.PI * i / n)]);
        const hull = api.loft([{ profile: circle(32, 10), at: 0 }, { profile: circle(32, 8), at: 20 }], 'z', { lengthwiseStrips: 4 });
        const row = api.array(api.sphere([0, 15, 5], 1, 16, 8), 20, [0, 0, 1]);
        const faces = [...hull, ...row, ...api.mirror(row, 'y'), ...api.extrude(circle(64, 2), 0, 3)];
        api.addPartOfType('Mesh', { faces });
        return faces.reduce((n, f) => n + f.tris.length, 0);`,
    });
    // The faces live in the sandbox too, whose 64 MB holds a few tens of thousands of triangles at once.
    expect(r.value).toBeGreaterThan(5_000);
    const part = s.requireDoc('t').design.parts.at(-1)!;
    expect(part.faces.reduce((n, f) => n + f.tris.length, 0)).toBe(r.value);
  }, 60_000);
});

// Re-review 2, section 5: a PNG is small beside what it decodes to, and nothing counted decoded inputs. A script now
// has its own budget of decoded pixels, counted from the header of every PNG in a call's arguments before the call is
// made: per call, and per run. (The core's own budget per call, MAX_IMAGE_PIXELS, also holds for the tools.)
describe('PNG images a script hands the api are counted from their headers', () => {
  /** A one-colour 1-bit grey PNG `side` px square: about 2 KB at 4,083 px. */
  function flatPng(side: number): Uint8Array {
    const rowBytes = 1 + Math.ceil(side / 8);
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(side, 0);
    ihdr.writeUInt32BE(side, 4);
    ihdr[8] = 1; // bit depth
    ihdr[9] = 0; // grey
    const chunk = (type: string, data: Buffer): Buffer => {
      const len = Buffer.alloc(4);
      len.writeUInt32BE(data.length);
      const body = Buffer.concat([Buffer.from(type, 'latin1'), data]);
      const crc = Buffer.alloc(4);
      crc.writeUInt32BE(zlib.crc32(body) >>> 0);
      return Buffer.concat([len, body, crc]);
    };
    const raw = zlib.deflateSync(Buffer.alloc(rowBytes * side));
    return new Uint8Array(Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk('IHDR', ihdr), chunk('IDAT', raw), chunk('IEND', Buffer.alloc(0))]));
  }
  const big = flatPng(4083);

  it('the budget is 2^25 pixels a call and 2^26 a run', () => {
    expect(SCRIPT_LIMITS).toMatchObject({ callImagePixels: 2 ** 25, runImagePixels: 2 ** 26 });
    expect(big.length).toBeLessThan(4096);
  });

  it("the re-review's 8 PNGs in one planPalette call are refused before the core is called, with the design unchanged", async () => {
    const code = `const requests = [];
      for (let i = 0; i < 8; i++) requests.push({ name: 't' + i, image: inputs.big, tiles: false, faces: [] });
      return api.planPalette(design, requests).usedSlots;`;
    const bridge = new Bridge(newDesign('spacecraft'));
    const out = runSandbox(await newEngine(), code, bridge, { big }, ROOMY);
    expect(out).toMatchObject({ ok: false, kind: 'threw' });
    expect((out as { error: string }).error).toContain(
      'api.planPalette was passed pictures of 133,367,112 pixels once decoded; one call in a script decodes at most 33,554,432',
    );
    expect(bridge.spent.imagePixels).toBe(0);
    const s = await fresh();
    const before = state(s);
    const e = await failure(run(s, { description: 'x', inputs: { big }, code }));
    expect(e.reason).toContain('one call in a script decodes at most 33,554,432');
    expectUnchanged(s, before);
  });

  it('markingLayer marks are counted the same way, each mark its own bytes', async () => {
    const bridge = new Bridge(newDesign('spacecraft'));
    const code = `const marks = [];
      for (let i = 0; i < 3; i++) marks.push({ image: inputs.big.slice(), at: [0, 0, 0], up: [0, 0, 1], normal: [1, 0, 0], sizeFt: [1, 1] });
      try { api.markingLayer(design, marks, { slot: 2 }); return 'decoded'; } catch (e) { return e.message; }`;
    const out = runSandbox(await newEngine(), code, bridge, { big }, ROOMY);
    expect((out as { value: string }).value).toContain('api.markingLayer was passed pictures of 50,012,667 pixels once decoded');
    expect(bridge.spent.imagePixels).toBe(0);
  });

  it('a run decodes at most its total; the call past it is refused', async () => {
    // A small run total (3 images of 64 px), so the loop is short; the counting is the same at the real figure.
    const SMALL: Readonly<typeof SCRIPT_LIMITS> = Object.freeze({ ...ROOMY, runImagePixels: 3 * 64 * 64 });
    const bridge = new Bridge(newDesign('spacecraft'), SMALL);
    const code = `const seen = [];
      for (let i = 0; i < 5; i++) { try { api.resizeToLimit(inputs.small, 32); seen.push('ok'); } catch (e) { seen.push(e.message); } }
      return seen;`;
    const out = runSandbox(await newEngine(), code, bridge, { small: flatPng(64) }, SMALL);
    const seen = (out as { value: string[] }).value;
    expect(seen.slice(0, 3)).toEqual(['ok', 'ok', 'ok']);
    expect(seen[3]).toBe('a script decodes at most 12,288 pixels of pictures in all, and this run has decoded 12,288; api.resizeToLimit was passed 4,096 more');
    expect(bridge.spent.imagePixels).toBe(12_288);
  });
});

describe("a picture's pixels in a script", () => {
  const JPEG = new Uint8Array(fs.readFileSync(new URL('../../core-rs/test/fixtures/drawing.jpg', import.meta.url)));
  /** Light paper with a dark box from x 400 to 900, y 100 to 250. */
  const drawing = ((): Uint8Array => {
    const px = new Uint8Array(1505 * 331 * 4).fill(255);
    for (let y = 100; y < 250; y++) for (let x = 400; x < 900; x++) px.set([40, 50, 60], (y * 1505 + x) * 4);
    return pixelsPng(1505, 331, px);
  })();

  it("a script reads a picture's pixels", async () => {
    const s = await fresh();
    const r = await run(s, {
      description: 'read a row', inputs: { ref: drawing },
      code: `const p = api.readPicture(inputs.ref);
        let first = -1, last = -1;
        for (let x = 0; x < p.width; x++) if (p.pixels[(150 * p.width + x) * 4] < 128) { if (first < 0) first = x; last = x; }
        return [p.width, p.height, first, last + 1];`,
    });
    expect(r.value).toEqual([1505, 331, 400, 900]);
  });

  it("a picture's pixels count against the run", async () => {
    const SMALL: Readonly<typeof SCRIPT_LIMITS> = Object.freeze({ ...ROOMY, runImagePixels: 50_000 });
    const bridge = new Bridge(newDesign('spacecraft'), SMALL);
    const code = 'const seen = []; for (let i = 0; i < 3; i++) { try { seen.push(api.readPicture(inputs.photo, { maxSide: 20 }).width); } catch (e) { seen.push(e.message); } } return seen;';
    const out = runSandbox(await newEngine(), code, bridge, { photo: JPEG }, SMALL);
    expect((out as { value: unknown[] }).value).toEqual([20, 20, 'a script decodes at most 50,000 pixels of pictures in all, and this run has decoded 40,000; api.readPicture was passed 20,000 more']);
    expect(bridge.spent.imagePixels).toBe(40_000);
  });

  it("a picture too large for the script's memory is refused before it is unpacked", async () => {
    // Its header alone is right: unpacking it would be refused in other words.
    const large = drawing.slice(0, 60);
    new DataView(large.buffer).setUint32(16, 4000);
    new DataView(large.buffer).setUint32(20, 3000);
    const bridge = new Bridge(newDesign('spacecraft'), ROOMY);
    const code = `const why = (o) => { try { api.readPicture(inputs.large, o); } catch (e) { return e.message; } };
      return [why(), why({ region: [0, 0, 1000, 1000] }), why({ maxSide: 1000 })];`;
    const seen = (runSandbox(await newEngine(), code, bridge, { large }, ROOMY) as { value: string[] }).value;
    expect(seen[0]).toMatch(/^api\.readPicture would give the script 12,000,000 pixels.*region.*maxSide/);
    // A part of it, or a smaller one, goes on to the core, which finds it cut short.
    expect(seen[1]).toMatch(/PNG/);
    expect(seen[2]).toMatch(/PNG/);
  });

  it('an enlarged region counts as a picture drawn', async () => {
    const bridge = new Bridge(newDesign('spacecraft'), ROOMY);
    const code = 'let no; try { api.pictureZoom(inputs.photo, [0, 0, 9, 9]); } catch (e) { no = e.message; } return [no, api.pngSize(api.pictureZoom(inputs.photo, [0, 0, 9, 9], { maxSide: 256 }))[1] <= 256];';
    const seen = (runSandbox(await newEngine(), code, bridge, { photo: JPEG }, ROOMY) as { value: [string, boolean] }).value;
    expect(seen[0]).toContain('api.pictureZoom would draw 1,048,576 pixels');
    expect(seen[1]).toBe(true);
  });
});
