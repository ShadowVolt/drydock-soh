// SPDX-License-Identifier: MIT
// Runs a script in QuickJS compiled to WebAssembly (quickjs-emscripten-core with the release-sync variant, whose .wasm
// ships in the package and is read from disk: nothing is fetched at run time). Spec 11-22 §5.5: a separate engine, not
// a Node worker or node:vm, because a script can be shaped by content Claude has read.
//
// Each run gets its own WebAssembly instance, runtime and context, all thrown away afterwards, so nothing a script
// leaves behind (globals, changed prototypes, a heap after an abort) reaches the next run. The limits are the engine's
// own: an interrupt handler that stops the script once its time is up, and the runtime's memory limit and stack limit.
// The sandbox sees only what the bootstrap below gives it: `api` (one function per api function, calling the host by
// message; the data exports as read-only properties), `design` (a handle to the working design), `inputs` (bytes the
// host passed in), `values` (plain data the call gave), and `console`. Helper files run first, each under its own name, so
// their functions and constants are there for the script and an error names the file and line. The host functions it calls are held in the bootstrap's closure, never on the global.
import RELEASE_SYNC from '@jitl/quickjs-wasmfile-release-sync';
import { newQuickJSWASMModuleFromVariant, newVariant, type QuickJSContext, type QuickJSHandle } from 'quickjs-emscripten-core';
import { SCRIPT_BUDGET, SCRIPT_DATA, SCRIPT_FUNCTIONS, TAG_BIGINT, TAG_BYTES, TAG_DESIGN, TAG_NUMBER, type Bridge, type ScriptBudget, type Wire } from './bridge';

/** The limits of one run, the host-side budget (bridge.ts) among them. */
export interface ScriptLimits extends ScriptBudget {
  /**
   * Time for the script's own work, in milliseconds: the wall clock without the time inside api calls. It is checked while the
   * script runs and before each api call, not inside one: a call that has started runs to its end (the budget keeps calls short).
   */
  timeMs: number;
  /** How long the run's api calls but drawPicture's may take in all before their time counts as the run's own, in milliseconds. */
  coreMs: number;
  /** The same for its drawPicture calls. */
  drawMs: number;
  /** The QuickJS runtime's heap, inputs included, in bytes. */
  memoryBytes: number;
  /** The QuickJS stack, in bytes: deep recursion stops with a RangeError. */
  stackBytes: number;
  /** Console output kept, in characters; the rest is cut with a note. */
  consoleChars: number;
  /** The returned value's JSON text, in characters. */
  valueChars: number;
  /** The bytes (Uint8Arrays) in the returned value, in total. */
  valueBytes: number;
  /** An error message, in characters. */
  errorChars: number;
}

/** The script's own time and memory (1 s, 64 MB), the core's time for it, the caps on what comes back, and the host-side budget. */
export const SCRIPT_LIMITS: Readonly<ScriptLimits> = Object.freeze({
  ...SCRIPT_BUDGET,
  timeMs: 1000,
  coreMs: 10_000,
  drawMs: 10_000,
  memoryBytes: 64 * 1024 * 1024,
  stackBytes: 512 * 1024,
  consoleChars: 64 * 1024,
  valueChars: 1024 * 1024,
  valueBytes: 16 * 1024 * 1024,
  errorChars: 4096,
});

/** Why a run stopped short. */
export type StopKind = 'time' | 'memory' | 'threw';

export type SandboxOutcome =
  | { ok: true; value: unknown; console: string }
  | { ok: false; kind: StopKind; error: string; console: string };

/** The bootstrap, run before the script: it builds the sandbox's globals and gives back the function that encodes the result. */
const BOOTSTRAP = `(function (hostCall, hostLog, spec, inputBuffers) {
  'use strict';
  const S = JSON.parse(spec);
  const parse = JSON.parse, stringify = JSON.stringify, keys = Object.keys, getProto = Object.getPrototypeOf;
  const define = Object.defineProperty, freeze = Object.freeze, isArray = Array.isArray, isView = ArrayBuffer.isView;
  const isFinite = Number.isFinite, U8 = Uint8Array, AB = ArrayBuffer, OP = Object.prototype, Str = String, Num = Number;
  const TB = ${JSON.stringify(TAG_BYTES)}, TD = ${JSON.stringify(TAG_DESIGN)}, TN = ${JSON.stringify(TAG_NUMBER)}, TI = ${JSON.stringify(TAG_BIGINT)};
  const Big = BigInt;
  const fail = (m) => { throw new TypeError(m); };
  function toWire(v) {
    const bufs = [];
    function walk(x, depth) {
      if (depth > 256) fail('the value is nested too deeply, or refers to itself, to pass across');
      switch (typeof x) {
        case 'number': return isFinite(x) ? x : { [TN]: Str(x) };
        case 'string': case 'boolean': return x;
        case 'bigint': return { [TI]: Str(x) };
        case 'undefined': return null;
        case 'object': {
          if (x === null) return null;
          if (x instanceof U8) {
            bufs.push(x.byteOffset === 0 && x.byteLength === x.buffer.byteLength ? x.buffer : x.slice().buffer);
            return { [TB]: bufs.length - 1 };
          }
          if (isView(x) || x instanceof AB) fail('bytes pass across as a Uint8Array; other typed arrays and ArrayBuffers do not');
          const out = isArray(x) ? [] : {};
          if (!isArray(x)) {
            const p = getProto(x);
            if (p !== OP && p !== null) fail('only plain objects, arrays, numbers, strings, true, false, null and Uint8Array bytes pass across');
          }
          const ks = keys(x);
          for (let i = 0; i < ks.length; i++) {
            const e = x[ks[i]];
            if (e !== undefined || isArray(x)) define(out, ks[i], { value: walk(e, depth + 1), enumerable: true, writable: true, configurable: true });
          }
          return out;
        }
        default: fail('a ' + typeof x + ' does not pass across');
      }
    }
    return [stringify(walk(v, 0)), bufs];
  }
  function fromWire(json, bufs) {
    return parse(json, function (k, v) {
      if (v === null || typeof v !== 'object' || isArray(v)) return v;
      const ks = keys(v);
      if (ks.length === 1 && ks[0] === TB) return new U8(bufs[v[TB]]);
      if (ks.length === 1 && ks[0] === TN) return Num(v[TN]);
      if (ks.length === 1 && ks[0] === TI) return Big(v[TI]);
      if (ks.length === 1 && ks[0] === TD) return freeze(v);
      return v;
    });
  }
  function across(name, args) {
    const w = toWire(args);
    const r = hostCall(name, w[0], w[1]);
    return fromWire(r[0], r[1]);
  }
  const api = {};
  for (const name of S.functions) {
    const f = function (...args) { return across(name, args); };
    define(f, 'name', { value: name });
    define(api, name, { value: f, enumerable: true });
  }
  for (const name of S.data) {
    let got = false, value;
    define(api, name, { enumerable: true, get() { if (!got) { value = across(name, null); got = true; } return value; } });
  }
  const shown = (x) => {
    if (typeof x === 'string') return x;
    try {
      const s = stringify(x, (k, v) => typeof v === 'bigint' ? Str(v) + 'n' : v instanceof U8 ? 'Uint8Array(' + v.length + ')'
        : v !== null && typeof v === 'object' && !isArray(v) && keys(v).length === 1 && keys(v)[0] === TD ? '(a design)' : v);
      return s === undefined ? Str(x) : s;
    } catch (e) { return Str(x); }
  };
  const logger = (level) => function (...a) { hostLog(level, a.map(shown).join(' ')); };
  const inputs = {};
  for (let i = 0; i < S.inputs.length; i++) define(inputs, S.inputs[i], { value: new U8(inputBuffers[i]), enumerable: true });
  const globals = {
    values: S.values,
    api: freeze(api),
    design: freeze({ [TD]: 0 }),
    inputs: freeze(inputs),
    console: freeze({ log: logger('log'), info: logger('info'), warn: logger('warn'), error: logger('error') }),
  };
  for (const k of keys(globals)) define(globalThis, k, { value: globals[k], enumerable: false, writable: false, configurable: false });
  return function result(v) { return toWire(v); };
})`;

const UNREADABLE = 'the script threw something that could not be read';
/** The name the bootstrap runs under: its frames are left out of a script's error. */
const BOOT_NAME = 'drydock:boot';
const cut = (s: string, n: number): string => (s.length > n ? `${s.slice(0, n)}... (cut at ${n} characters)` : s);

/** A script file's text under the name an error gives it. */
export interface ScriptSource {
  readonly name: string;
  readonly code: string;
}

/** What a run has besides its code and inputs: the name `code` goes by, the `values` it reads, and helper files run before it. */
export interface ScriptExtras {
  readonly name?: string;
  readonly values?: Readonly<Record<string, unknown>>;
  readonly helpers?: readonly ScriptSource[];
}

/** A QuickJS WebAssembly instance, for one run. */
export type Engine = Awaited<ReturnType<typeof newQuickJSWASMModuleFromVariant>>;

/** The instance's starting memory: the build's own default (16 MB), which holds its data, its stack and the first heap. */
const BASE_MEMORY = 16 * 1024 * 1024;
const PAGE = 64 * 1024;

/**
 * A new WebAssembly instance (a few tens of milliseconds to make): one per run, so no heap, global or prototype
 * outlives a run, and an instance an abort has broken is never used again. The .wasm is read from the variant package
 * on disk. Its linear memory may grow to the build's 16 MB plus `memoryBytes` and no further: that is the memory limit
 * that holds. (The runtime's own malloc limit is set too, but this build can't measure the blocks it allocates, so
 * that limit only catches a single allocation larger than itself; many smaller ones pass it.)
 */
export function newEngine(memoryBytes: number = SCRIPT_LIMITS.memoryBytes): Promise<Engine> {
  const wasmMemory = new WebAssembly.Memory({ initial: BASE_MEMORY / PAGE, maximum: Math.ceil((BASE_MEMORY + memoryBytes) / PAGE) });
  return newQuickJSWASMModuleFromVariant(newVariant(RELEASE_SYNC, { wasmMemory }));
}

/**
 * Runs `code` as the body of an async function in a fresh runtime of `engine` (which it uses up), with `bridge`
 * answering its api calls and `inputs` given to it as Uint8Arrays. Synchronous: nothing else runs while the script
 * does, so the caller can apply the bridge's edits to the same design the script started on. The return value (after
 * its promise settles: awaited api calls are fine, but promise jobs run only until the queue is empty) comes back
 * parsed from the wire, a design in it as the text "(a design)". Never throws for anything the script does: a throw,
 * the time limit and the memory limit each come back as an outcome. Edits are the bridge's; the caller applies them.
 */
export function runSandbox(
  engine: Engine,
  code: string,
  bridge: Bridge,
  inputs: Readonly<Record<string, Uint8Array>> = {},
  limits: Readonly<ScriptLimits> = SCRIPT_LIMITS,
  extras: ScriptExtras = {},
): SandboxOutcome {
  const rt = engine.newRuntime();
  let consoleText = '';
  let consoleFull = false;
  const log = (level: string, text: string): void => {
    if (consoleFull) return;
    const line = `${level === 'log' || level === 'info' ? '' : `${level}: `}${text}\n`;
    if (consoleText.length + line.length > limits.consoleChars) {
      consoleText += `${line.slice(0, Math.max(0, limits.consoleChars - consoleText.length))}\n(console output cut at ${limits.consoleChars} characters)\n`;
      consoleFull = true;
      return;
    }
    consoleText += line;
  };
  let deadline = Date.now() + limits.timeMs;
  const left = { core: limits.coreMs, draw: limits.drawMs };
  const late = (): boolean => Date.now() > deadline;
  const stopped = (kind: StopKind, error: string): SandboxOutcome => ({ ok: false, kind, error: cut(error, limits.errorChars), console: consoleText });
  const timeUp = (): SandboxOutcome => {
    const n = bridge.edits.length;
    const made = n === 0 ? '' : ` It had made ${n} edit${n === 1 ? '' : 's'}, which ${n === 1 ? 'is' : 'are'} undone.`;
    if (left.draw <= 0) return stopped('time', `the script's pictures took longer than ${limits.drawMs} ms in all, and it was stopped. Draw fewer or with fewer shapes, or one at a time with the tool draw_picture.${made}`);
    if (left.core <= 0) return stopped('time', `the script's api calls took longer than ${limits.coreMs} ms in all, and it was stopped. Split the work over several calls of run_script, and read the design less often between edits; or check it for a loop that never ends.${made}`);
    return stopped('time', `the script ran past its time limit (${limits.timeMs} ms) and was stopped. If the script reads the design between edits, read it less often and make fewer edits a call; otherwise check it for a loop that never ends.${made}`);
  };
  const outOfMemory = (): SandboxOutcome =>
    stopped('memory', `the script used more than its memory limit (${Math.round(limits.memoryBytes / 1024 / 1024)} MB) and was stopped`);

  let vm: QuickJSContext | null = null;
  try {
    rt.setMemoryLimit(limits.memoryBytes);
    rt.setMaxStackSize(limits.stackBytes);
    rt.setInterruptHandler(late);
    vm = rt.newContext();
    const ctx = vm;

    /** An error thrown in the sandbox, read as plain text (its name, message and first stack lines). */
    const errorText = (h: QuickJSHandle): string => {
      try {
        if (ctx.typeof(h) !== 'object' || ctx.sameValue(h, ctx.null)) return String(ctx.dump(h));
        const prop = (k: string): string => {
          const p = ctx.getProp(h, k);
          try {
            return ctx.typeof(p) === 'string' ? ctx.getString(p) : '';
          } finally {
            p.dispose();
          }
        };
        const head = `${prop('name') || 'Error'}: ${prop('message')}`;
        // The api's own frames say nothing of the script, and would push its line out of the three kept.
        const where = prop('stack').split('\n').map((l) => l.trim()).filter((l) => l && !l.includes(BOOT_NAME) && !l.endsWith('(native)')).slice(0, 3);
        return where.length ? `${head}\n${where.join('\n')}` : head;
      } catch {
        return UNREADABLE;
      }
    };
    // Near the cap, QuickJS can't build an error object for the allocation that failed and throws null instead.
    // WebAssembly memory never shrinks, so atCap() stays true once the cap has been reached: a run that got there fails
    // as out of memory even when the script caught the error and finished (its edits are not applied).
    const memory = engine.getWasmMemory();
    const atCap = (): boolean => memory.buffer.byteLength + 4 * 1024 * 1024 > BASE_MEMORY + limits.memoryBytes;
    /** The outcome for an error handle: out of memory and the time limit are told apart from a plain throw. */
    const failed = (h: QuickJSHandle): SandboxOutcome => {
      const text = errorText(h);
      if (/out of memory/i.test(text) || ((text === 'null' || text === UNREADABLE) && atCap())) return outOfMemory();
      if (late() && /interrupted/i.test(text)) return timeUp();
      return stopped('threw', text);
    };
    // A byte list's length, read as a property. Not ctx.getLength: in quickjs-emscripten-core 0.32.0 that reads its
    // answer through a view on WebAssembly memory made when the context is, and once the memory grows that view is
    // detached and reads undefined, so every list counted as empty. getProp and getNumber go through the module's own
    // views, which emscripten replaces on growth. The bootstrap makes these lists, so anything but a whole number in
    // range is refused rather than read.
    const lengthOf = (h: QuickJSHandle): number => {
      const lenH = ctx.getProp(h, 'length');
      try {
        const n = ctx.typeof(lenH) === 'number' ? ctx.getNumber(lenH) : NaN;
        if (!Number.isInteger(n) || n < 0 || n > 2 ** 32 - 1) throw new Error('a byte list from the sandbox has no usable length');
        return n;
      } finally {
        lenH.dispose();
      }
    };
    const wireIn = (arr: QuickJSHandle): Wire => {
      const jsonH = ctx.getProp(arr, 0);
      const bufsH = ctx.getProp(arr, 1);
      try {
        const json = ctx.getString(jsonH);
        const bytes: Uint8Array[] = [];
        const n = lengthOf(bufsH);
        for (let i = 0; i < n; i++) {
          const b = ctx.getProp(bufsH, i);
          try {
            const life = ctx.getArrayBuffer(b);
            try {
              bytes.push(life.value.slice());
            } finally {
              life.dispose();
            }
          } finally {
            b.dispose();
          }
        }
        return { json, bytes };
      } finally {
        jsonH.dispose();
        bufsH.dispose();
      }
    };
    const wireOut = (w: Wire): QuickJSHandle => {
      const arr = ctx.newArray();
      const json = ctx.newString(w.json);
      ctx.setProp(arr, 0, json);
      json.dispose();
      const bufs = ctx.newArray();
      w.bytes.forEach((b, i) => {
        const h = ctx.newArrayBuffer(b.slice().buffer);
        ctx.setProp(bufs, i, h);
        h.dispose();
      });
      ctx.setProp(arr, 1, bufs);
      bufs.dispose();
      return arr;
    };

    const hostCall = ctx.newFunction('hostCall', (nameH, jsonH, bufsH) => {
      const began = Date.now();
      let name = '';
      try {
        if (late()) throw new Error('interrupted');
        name = ctx.getString(nameH);
        const json = ctx.getString(jsonH);
        const bytes: Uint8Array[] = [];
        const n = lengthOf(bufsH);
        for (let i = 0; i < n; i++) {
          const b = ctx.getProp(bufsH, i);
          try {
            const life = ctx.getArrayBuffer(b);
            try {
              bytes.push(life.value.slice());
            } finally {
              life.dispose();
            }
          } finally {
            b.dispose();
          }
        }
        const args = bridge.fromWire({ json, bytes });
        if (args !== null && !Array.isArray(args)) throw new Error('an api call passes its arguments as a list');
        const out = args === null ? bridge.data(name) : bridge.call(name, args);
        return wireOut(bridge.toWire(out, name));
      } catch (e) {
        const err = e as { name?: unknown; message?: unknown };
        const message = cut(typeof err?.message === 'string' ? err.message : String(e), limits.errorChars);
        return { error: ctx.newError({ name: err?.name === 'SohError' ? 'SohError' : 'Error', message }) };
      } finally {
        // What the core takes isn't the script's own time, up to a limit for the run: past it, it is. drawPicture has one to itself.
        const of = name === 'drawPicture' ? 'draw' : 'core';
        const took = Date.now() - began;
        deadline += Math.min(took, left[of]);
        left[of] = Math.max(0, left[of] - took);
      }
    });
    const hostLog = ctx.newFunction('hostLog', (levelH, textH) => {
      log(ctx.getString(levelH), ctx.getString(textH));
    });
    const names = Object.keys(inputs);
    const spec = ctx.newString(JSON.stringify({ functions: SCRIPT_FUNCTIONS, data: SCRIPT_DATA, inputs: names, values: extras.values ?? {} }));
    const inputBufs = ctx.newArray();
    names.forEach((k, i) => {
      const h = ctx.newArrayBuffer((inputs[k] as Uint8Array).slice().buffer);
      ctx.setProp(inputBufs, i, h);
      h.dispose();
    });

    const boot = ctx.evalCode(BOOTSTRAP, BOOT_NAME);
    if (boot.error) {
      const out = failed(boot.error);
      boot.error.dispose();
      for (const h of [hostCall, hostLog, spec, inputBufs]) h.dispose();
      return out;
    }
    const made = ctx.callFunction(boot.value, ctx.undefined, hostCall, hostLog, spec, inputBufs);
    boot.value.dispose();
    for (const h of [hostCall, hostLog, spec, inputBufs]) h.dispose();
    if (made.error) {
      const out = failed(made.error);
      made.error.dispose();
      return out;
    }
    const result = made.value;
    try {
      // Each helper runs as a script of its own in the global scope, so what it declares is there for those after it.
      for (const h of extras.helpers ?? []) {
        const run = ctx.evalCode(h.code, h.name);
        if (run.error) {
          const out = failed(run.error);
          run.error.dispose();
          return out;
        }
        run.value.dispose();
      }
      // The script is an async function's body, so `return` gives its value and `await` works. It starts on the
      // wrapper's line, so its line numbers in errors are its own.
      const ran = ctx.evalCode(`(async function () {${code}\n})()`, extras.name ?? 'script.js');
      if (ran.error) {
        const out = failed(ran.error);
        ran.error.dispose();
        return out;
      }
      const promise = ran.value;
      try {
        const jobs = rt.executePendingJobs(-1);
        if (jobs.error) {
          const out = failed(jobs.error);
          jobs.error.dispose();
          return out;
        }
        if (late()) return timeUp();
        if (atCap()) return outOfMemory();
        const state = ctx.getPromiseState(promise);
        if (state.type === 'pending') return stopped('threw', "the script's promise never settled: something it awaited never finished");
        if (state.type === 'rejected') {
          const out = failed(state.error);
          state.error.dispose();
          return out;
        }
        const value = state.value;
        const encoded = ctx.callFunction(result, ctx.undefined, value);
        value.dispose();
        if (encoded.error) {
          const out = failed(encoded.error);
          encoded.error.dispose();
          return out.ok === false && out.kind === 'threw' ? stopped('threw', `the script's return value can't be passed back: ${out.error}`) : out;
        }
        const arr = encoded.value;
        let wire: Wire;
        try {
          wire = wireIn(arr);
        } finally {
          arr.dispose();
        }
        if (wire.json.length > limits.valueChars) return stopped('threw', `the script's return value is too large to pass back (over ${limits.valueChars} characters as JSON)`);
        if (wire.bytes.reduce((n, b) => n + b.length, 0) > limits.valueBytes) {
          return stopped('threw', `the script's return value holds too many bytes to pass back (over ${limits.valueBytes})`);
        }
        if (atCap()) return outOfMemory();
        return { ok: true, value: bridge.fromWire(wire, () => '(a design)'), console: consoleText };
      } finally {
        promise.dispose();
      }
    } finally {
      result.dispose();
    }
  } catch (e) {
    // The engine itself failed (an abort inside the WebAssembly instance): the run stops, and the instance is dropped.
    return stopped('threw', `the sandbox stopped: ${e instanceof Error ? e.message : String(e)}`);
  } finally {
    try {
      vm?.dispose();
      rt.dispose();
    } catch {
      // A failed teardown only loses this run's instance, which is not used again.
    }
  }
}
