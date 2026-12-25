// SPDX-License-Identifier: MIT
// Electron's engine against Node's on the JavaScript rules the Rust core copies (packages/core-rs/rust/src/js): number
// text, text to number, the Math functions whose results ECMAScript fixes, JSON text, string order and case mapping,
// on the seeded inputs of inputs.mjs. The page works out some of the same rules in Electron, so where the two
// engines differ, Node's answers are not the app's. Prints, for each rule, whether the two agree and how many results differ; exits 1 when
// any of these differs.
//
// The 13 transcendental functions (sin, cos, tan, asin, acos, atan, atan2, exp, log, log2, log10, cbrt, pow) are
// reported, not failed: ECMAScript leaves their last bit to the engine, and the Rust core gives the correctly rounded
// result instead (the harness patches the oracle to match). For each, the lines give how often the two engines differ
// from each other and how often each differs from the correctly rounded result (the harness module's dd_math, from
// packages/core-rs/core-rs-harness.wasm).
//
// Usage: node tools/js-rules/electron-check.mjs [--electron <path to electron(.exe)>]
//   Without --electron, the electron package's own binary (node_modules/electron, once its dist is installed).
// It runs itself once more under Electron as Node (ELECTRON_RUN_AS_NODE=1), with --results <folder>, to get Electron's
// (a file per rule, in a folder of the system's temporary one, removed after).
import { execFileSync, spawnSync } from 'node:child_process';
import { mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { getHeapStatistics } from 'node:v8';
import * as I from './inputs.mjs';

const MATH = { fround: Math.fround, round: Math.round, sign: Math.sign, sqrt: Math.sqrt };
const MATH2 = { max: Math.max, min: Math.min, imul: Math.imul };
// jsmath::BY_ID's order (dd_math's numbers).
const CR = ['sin', 'cos', 'tan', 'asin', 'acos', 'atan', 'atan2', 'exp', 'log', 'log2', 'log10', 'cbrt', 'pow'];
const CR2 = new Set(['atan2', 'pow']);
const crName = (fn) => `cr Math.${fn}`;
const CASE = new Set(['toLowerCase', 'toUpperCase']);

/** The seeded inputs of a transcendental function (the same lists js-rules.test.ts checks). */
function crInputs(fn) {
  const two = CR2.has(fn);
  const { xs, ys } = I.mathInputs(fn, 2_000_000, 4000 + (two ? 100 : 0) + fn.length);
  return { xs: Float64Array.from([...I.MATH_EDGES, ...xs]), ys: Float64Array.from([...I.MATH_EDGES.map(() => 0.75), ...ys]), two };
}

/** The correctly rounded results, from the harness module's dd_math. */
function correctlyRounded(bits) {
  const wasm = readFileSync(fileURLToPath(new URL('../../packages/core-rs/core-rs-harness.wasm', import.meta.url)));
  const { dd_math } = new WebAssembly.Instance(new WebAssembly.Module(wasm), { env: { zlib_size: () => 0, zstd_size: () => 0 } }).exports;
  const out = {};
  CR.forEach((fn, id) => {
    const { xs, ys } = crInputs(fn);
    out[crName(fn)] = Array.from(xs, (x, i) => bits(dd_math(id, x, ys[i])));
  });
  return out;
}

/** Every rule's results on this engine, as lists of text (numbers by their bits, so -0 and NaN count). */
function results() {
  const F = new Float64Array(1);
  const W = new Uint32Array(F.buffer);
  const bits = (x) => {
    F[0] = x;
    return Number.isNaN(x) ? 'NaN' : `${W[1].toString(16)}:${W[0].toString(16)}`;
  };
  const out = {};
  const xs = Float64Array.from([...I.NUMBER_EDGES, ...I.doubles(1_000_000, 1000)]);
  out.String = Array.from(xs, String);
  const fixed = I.digitCounts(xs.length, 2100, 0, 100, 20);
  out.toFixed = Array.from(xs, (x, i) => x.toFixed(fixed[i]));
  const prec = I.digitCounts(xs.length, 2200, 1, 100, 21);
  out.toPrecision = Array.from(xs, (x, i) => x.toPrecision(prec[i]));
  out.toExponential = Array.from(xs, (x, i) => x.toExponential(fixed[i]));
  out['toString(radix)'] = Array.from(xs, (x, i) => x.toString(2 + (fixed[i] % 35)));
  out.toLocaleString = Array.from(xs.subarray(0, 200_000), (x) => x.toLocaleString('en-US'));
  for (const [min, max] of [[0, 0], [2, 2], [0, 6]]) {
    const f = new Intl.NumberFormat('en-US', { minimumFractionDigits: min, maximumFractionDigits: max });
    out[`Intl.NumberFormat ${min}-${max}`] = Array.from(xs.subarray(0, 200_000), (x) => f.format(x));
  }
  out.Number = I.numberTexts(500_000, 3000).map((s) => bits(Number(s)));
  const ints = I.intTexts(200_000, 3100);
  out.parseInt = ints.texts.map((s, i) => bits(parseInt(s, ints.radices[i])));
  for (const [fn, f] of Object.entries(MATH)) {
    const { xs: a } = I.mathInputs(fn, 2_000_000, 4000 + fn.length);
    out[`Math.${fn}`] = Array.from([...I.MATH_EDGES, ...a], (x) => bits(f(x)));
  }
  for (const [fn, f] of Object.entries(MATH2)) {
    const { xs: a, ys: b } = I.mathInputs(fn, 2_000_000, 4100 + fn.length);
    out[`Math.${fn}`] = Array.from(a, (x, i) => bits(f(x, b[i])));
  }
  for (const fn of CR) {
    const { xs, ys, two } = crInputs(fn);
    out[crName(fn)] = Array.from(xs, (x, i) => bits(two ? Math[fn](x, ys[i]) : Math[fn](x)));
  }
  const cps = [];
  for (let c = 0; c <= 0x10ffff; c++) if (c < 0xd800 || c > 0xdfff) cps.push(String.fromCodePoint(c));
  out.toLowerCase = cps.map((s) => s.toLowerCase());
  out.toUpperCase = cps.map((s) => s.toUpperCase());
  for (const n of [2, 3, 4, 6]) {
    const h = I.hypotInputs(500_000, n, 4200 + n);
    out[`Math.hypot ${n}`] = Array.from({ length: 500_000 }, (_, r) => bits(Math.hypot(...h.subarray(r * n, r * n + n))));
  }
  const values = I.jsonValues(100_000, 5000);
  out['JSON.stringify'] = values.map((v, i) => JSON.stringify(v, null, I.INDENTS[i % I.INDENTS.length]));
  out['JSON.parse'] = values.map((v) => JSON.stringify(JSON.parse(JSON.stringify(v))));
  out.sort = [...I.strings(100_000, 6000)].sort();
  return out;
}

const args = process.argv.slice(2);
// Both engines' results of every rule are some gigabytes of strings: run again with a heap that holds them.
const HEAP = '--max-old-space-size=12288';
if (getHeapStatistics().heap_size_limit < 8e9 && !args.includes('--results')) {
  const r = spawnSync(process.execPath, [HEAP, fileURLToPath(import.meta.url), ...args], { stdio: 'inherit' });
  process.exit(r.status ?? 1);
}
const at = args.indexOf('--results');
const fileOf = (dir, i) => join(dir, `${i}.json`);
if (at >= 0) {
  const dir = args[at + 1];
  const all = results();
  writeFileSync(join(dir, 'engine.json'), JSON.stringify({ engine: `${process.version} V8 ${process.versions.v8} (Unicode ${process.versions.unicode})`, rules: Object.keys(all) }));
  Object.values(all).forEach((list, i) => writeFileSync(fileOf(dir, i), JSON.stringify(list)));
} else {
  const e = args.indexOf('--electron');
  let electron = e >= 0 ? args[e + 1] : null;
  if (!electron) {
    try {
      electron = createRequire(import.meta.url)('electron');
    } catch (err) {
      console.error(`electron-check: no Electron binary (${err.message.split('\n')[0]}); give one with --electron <path>`);
      process.exit(2);
    }
  }
  const dir = join(tmpdir(), `js-rules-electron-${process.pid}`);
  mkdirSync(dir, { recursive: true });
  try {
    execFileSync(electron, [HEAP, fileURLToPath(import.meta.url), '--results', dir], { env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' }, stdio: 'inherit' });
    const theirs = JSON.parse(readFileSync(join(dir, 'engine.json'), 'utf8'));
    const ours = results();
    console.log(`Node ${process.version} V8 ${process.versions.v8} (Unicode ${process.versions.unicode}) against Electron's ${theirs.engine}`);
    const count = (a, b) => {
      let n = Math.abs(a.length - b.length);
      for (let i = 0; i < Math.min(a.length, b.length); i++) if (a[i] !== b[i]) n++;
      return n;
    };
    let bad = 0;
    const cr = correctlyRounded((x) => {
      const F = new Float64Array([x]);
      const W = new Uint32Array(F.buffer);
      return Number.isNaN(x) ? 'NaN' : `${W[1].toString(16)}:${W[0].toString(16)}`;
    });
    for (const [rule, mine] of Object.entries(ours)) {
      const i = theirs.rules.indexOf(rule);
      const other = i < 0 ? [] : JSON.parse(readFileSync(fileOf(dir, i), 'utf8'));
      const differ = count(mine, other);
      if (Object.hasOwn(cr, rule)) {
        const n = mine.length;
        console.log(`info   ${rule.slice(3)}: engines differ on ${differ} of ${n}; not correctly rounded: Node ${count(mine, cr[rule])}, Electron ${count(other, cr[rule])}`);
        continue;
      }
      if (CASE.has(rule)) {
        // Each engine maps by its own ICU's Unicode version (Node 23: 16, Electron 45: 17), so they can differ on
        // characters a newer Unicode added; js-rules.test.ts holds Rust to the engine it runs in on the rest.
        console.log(`info   ${rule}: engines differ on ${differ} of ${mine.length} code points (their Unicode versions differ)`);
        continue;
      }
      if (differ) bad++;
      console.log(`${differ ? 'DIFFER' : 'same  '} ${rule}: ${differ ? `${differ} of ${mine.length} results differ` : `${mine.length} results`}`);
    }
    process.exitCode = bad ? 1 : 0;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}
