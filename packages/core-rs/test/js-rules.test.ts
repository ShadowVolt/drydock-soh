// SPDX-License-Identifier: MIT
// JavaScript's number, math and string rules in Rust (rust/src/js) against the engine this test runs in, bit for bit
// and character for character, on seeded inputs (tools/js-rules/inputs.mjs) and the edge lists: number text, text to
// number, the Math functions ECMAScript fixes exactly, JSON text and key order, string order and case mapping. The 13
// transcendental Math functions are held to the correctly rounded result instead (tools/js-rules/cr-ref.mjs, a BigInt
// reference, and CORE-MATH's hard cases in tools/js-rules/worst-cases.json), and to the engine wherever the engine
// is right. The Rust unit tests beside each module hold the edge cases without an engine;
// tools/js-rules/electron-check.mjs holds Electron's engine to Node's on the same inputs.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { loadCoreSync, type WireValue } from '../src/index';
import * as CR from '../../../tools/js-rules/cr-ref.mjs';
import * as I from '../../../tools/js-rules/inputs.mjs';
import { codeOnly, rustSources } from './rust-source';

const core = loadCoreSync({ harness: true });

const F = new Float64Array(1);
const W = new Uint32Array(F.buffer);
const hex = (x: number): string => {
  F[0] = x;
  return `0x${W[1]!.toString(16).padStart(8, '0')}${W[0]!.toString(16).padStart(8, '0')}`;
};

/** The first few places two lists of text differ, with the input there, for a failure's message. */
function textDiffs(want: string[], got: string[], input: (i: number) => string): string[] {
  const out: string[] = [];
  if (want.length !== got.length) out.push(`${got.length} results for ${want.length} inputs`);
  for (let i = 0; i < want.length && out.length < 8; i++) {
    if (want[i] !== got[i]) out.push(`${input(i)}: want ${JSON.stringify(want[i])}, got ${JSON.stringify(got[i])}`);
  }
  return out;
}

/** Each number's text from Rust, against the engine's. */
function numText(fn: string, xs: Float64Array, js: (x: number, i: number) => string, extra: Record<string, WireValue> = {}): string[] {
  const got = (core.call('js.numText', { fn, xs, ...extra }) as string).split('\n');
  const want = Array.from(xs, js);
  return textDiffs(want, got, (i) => `${fn} of ${hex(xs[i]!)} (${String(xs[i])})${extra.ns ? ` with ${(extra.ns as Uint32Array)[i]}` : ''}`);
}

/** The places two lists of doubles differ by their bits (any NaN equal to any NaN). */
function bitDiffs(want: Float64Array, got: Float64Array, input: (i: number) => string): string[] {
  const out: string[] = [];
  if (want.length !== got.length) out.push(`${got.length} results for ${want.length} inputs`);
  const a = new BigUint64Array(want.buffer, want.byteOffset, want.length);
  const b = new BigUint64Array(got.buffer, got.byteOffset, got.length);
  for (let i = 0; i < want.length && out.length < 8; i++) {
    if (a[i] !== b[i] && !(Number.isNaN(want[i]) && Number.isNaN(got[i]))) out.push(`${input(i)}: want ${hex(want[i]!)} (${want[i]}), got ${hex(got[i]!)} (${got[i]})`);
  }
  return out;
}

/** Where two texts first differ, with some text around it, or 'equal'. */
function firstDiff(want: string, got: string): string {
  if (want === got) return 'equal';
  let at = 0;
  while (at < want.length && want[at] === got[at]) at++;
  return `at ${at}: want ...${JSON.stringify(want.slice(Math.max(0, at - 60), at + 60))}... got ...${JSON.stringify(got.slice(Math.max(0, at - 60), at + 60))}...`;
}

describe('number text', () => {
  const edges = Float64Array.from(I.NUMBER_EDGES);

  it('to_js_string equals String(x) on 10,000,000 seeded doubles and the edge list', () => {
    expect(numText('string', edges, String)).toEqual([]);
    for (let chunk = 0; chunk < 20; chunk++) {
      const xs = I.doubles(500_000, 1000 + chunk);
      expect(numText('string', xs, String), `chunk ${chunk}`).toEqual([]);
    }
  });

  it('to_fixed and to_precision equal Node on 1,000,000 seeded pairs', () => {
    for (let chunk = 0; chunk < 2; chunk++) {
      const xs = I.doubles(500_000, 2000 + chunk);
      const fixed = I.digitCounts(xs.length, 2100 + chunk, 0, 100, 20);
      expect(numText('fixed', xs, (x, i) => x.toFixed(fixed[i]), { ns: fixed }), `toFixed chunk ${chunk}`).toEqual([]);
      const prec = I.digitCounts(xs.length, 2200 + chunk, 1, 100, 21);
      expect(numText('precision', xs, (x, i) => x.toPrecision(prec[i]), { ns: prec }), `toPrecision chunk ${chunk}`).toEqual([]);
    }
    for (const n of [0, 1, 2, 5, 10, 20, 21, 100]) {
      const ns = new Uint32Array(edges.length).fill(n);
      expect(numText('fixed', edges, (x) => x.toFixed(n), { ns }), `toFixed(${n}) of the edges`).toEqual([]);
      if (n > 0) expect(numText('precision', edges, (x) => x.toPrecision(n), { ns }), `toPrecision(${n}) of the edges`).toEqual([]);
    }
  });

  it('to_exponential equals Node on 1,000,000 seeded pairs', () => {
    for (let chunk = 0; chunk < 2; chunk++) {
      const xs = I.doubles(500_000, 2300 + chunk);
      const ns = I.digitCounts(xs.length, 2400 + chunk, 0, 100, 20);
      expect(numText('exponential', xs, (x, i) => x.toExponential(ns[i]), { ns }), `chunk ${chunk}`).toEqual([]);
    }
    for (const n of [0, 1, 2, 5, 20, 100]) {
      const ns = new Uint32Array(edges.length).fill(n);
      expect(numText('exponential', edges, (x) => x.toExponential(n), { ns })).toEqual([]);
    }
  });

  it('toString(radix) equals Node on 400,000 seeded pairs: integers, as the core uses it, and fractions', () => {
    const next = I.rng(2500);
    const xs = I.doubles(400_000, 2501).map((x, i) => (i % 2 ? Math.trunc(x) : x));
    const ns = Uint32Array.from(xs, () => 2 + (next() % 35));
    expect(numText('radix', xs, (x, i) => x.toString(ns[i]), { ns })).toEqual([]);
    for (const r of [2, 16, 36]) {
      const ns = new Uint32Array(edges.length).fill(r);
      expect(numText('radix', edges, (x) => x.toString(r), { ns })).toEqual([]);
    }
  });

  it("toLocaleString('en-US') and Intl.NumberFormat equal Node on 200,000 seeded doubles per form", () => {
    const xs = Float64Array.from([...I.NUMBER_EDGES, ...I.doubles(200_000, 2600)]);
    expect(numText('locale', xs, (x) => x.toLocaleString('en-US'), { min: 0, max: 3 }), 'toLocaleString').toEqual([]);
    for (const [min, max] of [[0, 0], [0, 1], [1, 1], [2, 2], [3, 3], [0, 6]] as const) {
      const f = new Intl.NumberFormat('en-US', { minimumFractionDigits: min, maximumFractionDigits: max });
      expect(numText('locale', xs, (x) => f.format(x), { min, max }), `min ${min}, max ${max}`).toEqual([]);
    }
  });
});

describe('text to number', () => {
  it('parse_js_number equals Number(s) on 1,000,000 seeded texts', () => {
    for (let chunk = 0; chunk < 2; chunk++) {
      const ss = I.numberTexts(500_000, 3000 + chunk);
      const got = core.call('js.parseNumber', { fn: 'number', strings: ss }) as Float64Array;
      expect(bitDiffs(Float64Array.from(ss, Number), got, (i) => `Number(${JSON.stringify(ss[i])})`), `chunk ${chunk}`).toEqual([]);
    }
  });

  it('parse_int equals parseInt(s, radix) on 200,000 seeded texts', () => {
    const { texts, radices } = I.intTexts(200_000, 3100);
    for (const radix of [0, 2, 10, 16]) {
      const ss = texts.filter((_, i) => radices[i] === radix);
      const got = core.call('js.parseNumber', { fn: 'int', strings: ss, radix }) as Float64Array;
      expect(bitDiffs(Float64Array.from(ss, (s) => parseInt(s, radix)), got, (i) => `parseInt(${JSON.stringify(ss[i])}, ${radix})`)).toEqual([]);
    }
  });
});

type Unary = (x: number) => number;
/** The Math functions whose result ECMAScript fixes exactly: Rust's equal the engine's bit for bit. */
const UNARY: Record<string, Unary> = {
  fround: Math.fround, round: Math.round, sign: Math.sign, toInt32: (x) => x | 0, toUint32: (x) => x >>> 0,
  sqrt: Math.sqrt, floor: Math.floor, ceil: Math.ceil, trunc: Math.trunc, abs: Math.abs,
};
const BINARY: Record<string, (x: number, y: number) => number> = { max: Math.max, min: Math.min, imul: Math.imul };
/**
 * The transcendental ones, which ECMAScript leaves to each engine (V8's answers differ between Node and Electron by an
 * ulp here and there): Rust's are correctly rounded, held to tools/js-rules/cr-ref.mjs, an independent BigInt
 * reference, and to the engine wherever the engine is right.
 */
const CR1 = ['sin', 'cos', 'tan', 'asin', 'acos', 'atan', 'exp', 'log', 'log2', 'log10', 'cbrt'];
const CR2 = ['atan2', 'pow'];
const REF = CR as unknown as Record<string, (x: number, y?: number) => number>;
const ENGINE = Math as unknown as Record<string, (x: number, y?: number) => number>;
const WORST = (JSON.parse(readFileSync(new URL('../../../tools/js-rules/worst-cases.json', import.meta.url), 'utf8')) as { cases: Record<string, string[][]> }).cases;
const fromHex = (h: string): number => new Float64Array(BigUint64Array.of(BigInt(`0x${h}`)).buffer)[0]!;

/** The places Rust's results differ from the reference's, by their bits (any NaN equal to any NaN). */
function crDiffs(fn: string, xs: Float64Array, ys: Float64Array | null, got: Float64Array, only?: (i: number) => boolean): string[] {
  const out: string[] = [];
  for (let i = 0; i < xs.length && out.length < 8; i++) {
    if (only && !only(i)) continue;
    const want = ys ? REF[fn]!(xs[i]!, ys[i]!) : REF[fn]!(xs[i]!);
    if (!Object.is(want, got[i]!) && !(Number.isNaN(want) && Number.isNaN(got[i]!))) {
      out.push(`${fn}(${hex(xs[i]!)}${ys ? `, ${hex(ys[i]!)}` : ''} = ${xs[i]}${ys ? `, ${ys[i]}` : ''}): correctly rounded ${hex(want)} (${want}), got ${hex(got[i]!)} (${got[i]})`);
    }
  }
  return out;
}

describe('Math', () => {
  const edges = Float64Array.from(I.MATH_EDGES);
  const edgeList = [...I.MATH_EDGES];
  const pairs = { xs: Float64Array.from(edgeList.flatMap((x) => edgeList.map(() => x))), ys: Float64Array.from(edgeList.flatMap(() => edgeList)) };

  it.each(Object.keys(UNARY))('%s equals Math bit for bit on 2,000,000 seeded inputs and the edge list', (fn) => {
    const f = UNARY[fn]!;
    for (const xs of [edges, I.mathInputs(fn, 2_000_000, 4000 + fn.length).xs]) {
      const got = core.call('js.math', { fn, xs }) as Float64Array;
      expect(bitDiffs(xs.map(f), got, (i) => `${fn}(${hex(xs[i]!)} = ${xs[i]})`)).toEqual([]);
    }
  });

  it.each(Object.keys(BINARY))('%s equals Math bit for bit on 2,000,000 seeded pairs and every pair of the edge list', (fn) => {
    const f = BINARY[fn]!;
    for (const { xs, ys } of [pairs, I.mathInputs(fn, 2_000_000, 4100 + fn.length)]) {
      const got = core.call('js.math', { fn, xs, ys }) as Float64Array;
      expect(bitDiffs(xs.map((x, i) => f(x, ys[i]!)), got, (i) => `${fn}(${hex(xs[i]!)}, ${hex(ys[i]!)}) = ${fn}(${xs[i]}, ${ys[i]})`)).toEqual([]);
    }
  });

  it.each([...CR1, ...CR2])('%s is correctly rounded on the edge list, 20,000 seeded inputs and 250 of CORE-MATH\'s hardest cases', (fn) => {
    const two = CR2.includes(fn);
    const seeded = I.mathInputs(fn, 20_000, 4300 + fn.length);
    const worst = WORST[fn]!;
    const sets = [
      two ? pairs : { xs: edges, ys: null },
      { xs: seeded.xs, ys: two ? seeded.ys : null },
      { xs: Float64Array.from(worst, (w) => fromHex(w[0]!)), ys: two ? Float64Array.from(worst, (w) => fromHex(w[1]!)) : null },
    ];
    for (const { xs, ys } of sets) {
      const got = core.call('js.math', ys ? { fn, xs, ys } : { fn, xs }) as Float64Array;
      expect(crDiffs(fn, xs, ys, got)).toEqual([]);
    }
  });

  it.each([...CR1, ...CR2])("%s, on 2,000,000 seeded inputs, is the correctly rounded result wherever it differs from the engine's", (fn) => {
    const two = CR2.includes(fn);
    const { xs, ys } = I.mathInputs(fn, 2_000_000, 4000 + (two ? 100 : 0) + fn.length);
    const got = core.call('js.math', two ? { fn, xs, ys } : { fn, xs }) as Float64Array;
    const engine = two ? xs.map((x, i) => ENGINE[fn]!(x, ys[i]!)) : xs.map((x) => ENGINE[fn]!(x));
    const a = new BigUint64Array(engine.buffer);
    const b = new BigUint64Array(got.buffer);
    const differs = (i: number): boolean => a[i] !== b[i] && !(Number.isNaN(engine[i]) && Number.isNaN(got[i]));
    expect(crDiffs(fn, xs, two ? ys : null, got, differs)).toEqual([]);
    // How often the engine is not correctly rounded, for the report (information only).
    let n = 0;
    for (let i = 0; i < xs.length; i++) if (differs(i)) n++;
    console.log(`Math.${fn}: the engine (${process.version}) differs from the correctly rounded result on ${n} of ${xs.length}`);
  });

  it('every function is correctly rounded at the subnormal edges, in x and in y', () => {
    // From the bits: the smallest subnormals, one in the middle, the largest, the smallest normal and its neighbor,
    // each with both signs. Each is an input that a step through 2^-1074 or a flush to zero would get wrong.
    const bits = [1n, 2n, 3n, 0x8000000000000n, 0xffffffffffffen, 0xfffffffffffffn, 0x10000000000000n, 0x10000000000001n];
    const subs = new Float64Array(BigUint64Array.from([...bits, ...bits.map((b) => b | (1n << 63n))]).buffer);
    expect(subs[0]).toBe(5e-324);
    for (const fn of CR1) {
      expect(crDiffs(fn, subs, null, core.call('js.math', { fn, xs: subs }) as Float64Array)).toEqual([]);
    }
    // atan2 and pow: each subnormal against each value of the edge list, both ways round.
    const xs = Float64Array.from([...subs].flatMap((a) => [...edgeList.map(() => a), ...edgeList]));
    const ys = Float64Array.from([...subs].flatMap((a) => [...edgeList, ...edgeList.map(() => a)]));
    for (const fn of CR2) {
      expect(crDiffs(fn, xs, ys, core.call('js.math', { fn, xs, ys }) as Float64Array)).toEqual([]);
    }
  });

  it("the crate calls none of Rust's float methods whose answer comes from the platform (powi, powf, sin and the rest)", () => {
    // Their last bits vary by target: `2f64.powi(-1074)` is 5e-324 on windows-gnu but 0 on wasm32 and Linux.
    const found: string[] = [];
    for (const f of rustSources()) {
      // Interior's proofs run in `cargo test` alone and are in no module: they draw their shapes with them.
      if (f.path.startsWith('interior/proof/')) continue;
      const code = codeOnly(f.text);
      for (const m of code.matchAll(/\.\s*(powi|powf|exp|exp2|exp_m1|ln|ln_1p|log|log2|log10|sin|cos|tan|sin_cos|asin|acos|atan|atan2|sinh|cosh|tanh|asinh|acosh|atanh|cbrt|hypot|mul_add)\s*\(/g)) {
        found.push(`${f.path}:${code.slice(0, m.index).split('\n').length}: ${m[1]}`);
      }
    }
    expect(found).toEqual([]);
  });

  it("pow and ** keep ECMAScript's special cases, where C's pow differs (1 ** Infinity, 1 ** NaN, NaN ** 0)", () => {
    const cases: [number, number, number][] = [
      [1, Infinity, NaN], [1, -Infinity, NaN], [-1, Infinity, NaN], [-1, -Infinity, NaN], [1, NaN, NaN], [-1, NaN, NaN],
      [NaN, 0, 1], [NaN, -0, 1], [Infinity, 0, 1], [0, 0, 1], [NaN, 1, NaN], [1, 5, 1], [-1, 3, -1], [-1, 2, 1],
      [-0, -3, -Infinity], [-0, -2, Infinity], [-0, 3, -0], [-0, 0.5, 0], [0, -1, Infinity], [-Infinity, 3, -Infinity],
      [-Infinity, -3, -0], [-Infinity, 2, Infinity], [0.5, Infinity, 0], [2, -Infinity, 0], [-8, 1 / 3, NaN],
      [-2, 0.5, NaN], [0.5, -0.5, Math.SQRT2], [2, 0.5, Math.SQRT2], [4, 0.5, 2], [10, 22, 1e22], [2, -1074, 5e-324],
      [94906267, 2, 9007199515875288], [-94906267, 2, 9007199515875288], [3, 40, 12157665459056929000],
    ];
    const got = core.call('js.math', { fn: 'pow', xs: Float64Array.from(cases, (c) => c[0]), ys: Float64Array.from(cases, (c) => c[1]) }) as Float64Array;
    expect(Array.from(got, (g, i) => [cases[i]![0], cases[i]![1], g])).toEqual(cases);
    expect(cases.map(([x, y]) => REF.pow!(x, y))).toEqual(cases.map((c) => c[2]));
  });

  it('hypot equals Math.hypot bit for bit with 2, 3, 4 and 6 arguments (and 1 and 5), huge and tiny mixed', () => {
    const js: Record<number, (a: Float64Array, i: number) => number> = {
      1: (a, i) => Math.hypot(a[i]!),
      2: (a, i) => Math.hypot(a[i]!, a[i + 1]!),
      3: (a, i) => Math.hypot(a[i]!, a[i + 1]!, a[i + 2]!),
      4: (a, i) => Math.hypot(a[i]!, a[i + 1]!, a[i + 2]!, a[i + 3]!),
      5: (a, i) => Math.hypot(...a.subarray(i, i + 5)),
      6: (a, i) => Math.hypot(...a.subarray(i, i + 6)),
    };
    for (const n of [1, 2, 3, 4, 5, 6]) {
      const runs = n === 1 || n === 5 ? 100_000 : 500_000;
      const xs = I.hypotInputs(runs, n, 4200 + n);
      const want = Float64Array.from({ length: runs }, (_, r) => js[n]!(xs, r * n));
      const got = core.call('js.hypot', { xs, n }) as Float64Array;
      expect(bitDiffs(want, got, (r) => `hypot(${Array.from(xs.subarray(r * n, r * n + n), (x) => `${x}`).join(', ')})`), `${n} arguments`).toEqual([]);
    }
    // Every pair and triple of the edge list.
    const pairs = Float64Array.from(edgeList.flatMap((x) => edgeList.flatMap((y) => [x, y])));
    expect(bitDiffs(Float64Array.from({ length: pairs.length / 2 }, (_, r) => Math.hypot(pairs[2 * r]!, pairs[2 * r + 1]!)), core.call('js.hypot', { xs: pairs, n: 2 }) as Float64Array, (r) => `hypot(${pairs[2 * r]}, ${pairs[2 * r + 1]})`)).toEqual([]);
    expect(core.call('js.hypot', { xs: Float64Array.of(NaN, Infinity, 3, 4, -0, 0), n: 2 })).toEqual(Float64Array.of(Infinity, 5, 0));
  });
});

describe('JSON and key order', () => {
  const values = I.jsonValues(100_000, 5000);
  const batches = Array.from({ length: values.length / 1000 }, (_, b) => values.slice(b * 1000, b * 1000 + 1000));

  it('stringify equals JSON.stringify on 100,000 seeded values with integer-like and plain keys mixed', () => {
    batches.forEach((batch, b) => {
      const indent = I.INDENTS[b % I.INDENTS.length];
      const got = core.call('js.stringify', { value: batch as WireValue, ...(indent === undefined ? {} : { indent }) }) as string;
      if (got !== JSON.stringify(batch, null, indent)) {
        const one = (v: unknown): string => core.call('js.stringify', { value: v as WireValue, ...(indent === undefined ? {} : { indent }) }) as string;
        const bad = batch.findIndex((v) => one(v) !== JSON.stringify(v, null, indent));
        const [w, g] = bad < 0 ? [JSON.stringify(batch, null, indent), got] : [JSON.stringify(batch[bad], null, indent), one(batch[bad])];
        expect(firstDiff(w, g), `batch ${b}, indent ${JSON.stringify(indent)}`).toBe('equal');
      }
    });
  });

  it('parse then stringify equals Node\'s on the same, duplicate keys and every number form too', () => {
    const texts = [
      // Text JSON.parse reads: the indents of whitespace only.
      ...batches.map((batch, b) => JSON.stringify(batch, null, [undefined, '  ', '\t', '    '][b % 4])),
      '{"a":1,"b":2,"a":3}', '{"1":1,"0":0,"a":{"x":1,"x":[1,2]},"0":"again"}',
      '[1E5, -0, 0.1e-2, 123456789012345678901234567890, 1e-400, 2.5e+308, 0.000001, 1e21, -1.5E-7, 0e0, 5e-324, 1e400]',
      '"\\ud800\\u0041\\uDBFF\\uDFFF\\u00e9\\/"', ' \n\t\r[] ', '{"__proto__":1,"x":{"__proto__":[2]}}',
      '{"4294967295":1,"4294967294":2,"01":3,"-0":4,"0":5,"1e+21":6,"5e-7":7}', '[[[[[[[[[[1]]]]]]]]]]',
    ];
    texts.forEach((text, t) => {
      for (const indent of [undefined, '  ']) {
        const got = core.call('js.reparse', { text, ...(indent === undefined ? {} : { indent }) }) as string;
        expect(firstDiff(JSON.stringify(JSON.parse(text), null, indent), got), `text ${t}, indent ${JSON.stringify(indent)}`).toBe('equal');
      }
    });
    // The parsed value itself, back through the wire.
    for (const text of texts.slice(-8)) expect(core.call('js.parse', { text }), text).toEqual(JSON.parse(text));
    // Malformed text is refused, as JSON.parse refuses it.
    for (const text of ['', '01', '[1,]', '{"a":1,}', '{a:1}', "'a'", '"\t"', 'NaN', '1 2', '"\\ud800\\x"']) {
      expect(() => JSON.parse(text), text).toThrow();
      expect(() => core.call('js.parse', { text }), text).toThrow(/JSON|token|property name/);
    }
  });
});

describe('strings', () => {
  it('cmp_utf16 sorts 100,000 seeded strings with astral characters as Array.prototype.sort does', () => {
    const ss = I.strings(100_000, 6000);
    expect(ss.some((s) => /[\u{10000}-\u{10ffff}]/u.test(s)) && ss.some((s) => /[\ue000-\uffff]/.test(s))).toBe(true);
    const got = core.call('js.sortStrings', { strings: ss }) as string[];
    const want = [...ss].sort();
    expect(got.length).toBe(want.length);
    const bad = want.findIndex((s, i) => got[i] !== s);
    expect(bad < 0 ? 'sorted alike' : `at ${bad}: want ${JSON.stringify(want[bad])}, got ${JSON.stringify(got[bad])}`).toBe('sorted alike');
    expect(Array.from(core.call('js.lenUtf16', { strings: ss }) as Uint32Array)).toEqual(ss.map((s) => s.length));
  });

  it('a typed sort equals Float64Array.prototype.sort on 20,000 seeded runs with NaN, ±0 and ±Infinity anywhere', () => {
    const next = I.rng(6100);
    const special = [NaN, -NaN, 0, -0, Infinity, -Infinity];
    for (const n of [2, 5, 21, 64, 300]) {
      const runs = n >= 64 ? 1000 : 6000;
      const xs = new Float64Array(runs * n);
      for (let i = 0; i < xs.length; i++) {
        const r = next() % 4;
        xs[i] = r === 0 ? special[next() % special.length]! : r === 1 ? (next() % 7) - 3 : I.bitsDouble(next);
      }
      const want = new Float64Array(xs.length);
      for (let r = 0; r < runs; r++) want.set(Float64Array.from(xs.subarray(r * n, r * n + n)).sort(), r * n);
      const got = core.call('js.sortTyped', { xs, n }) as Float64Array;
      expect(bitDiffs(want, got, (i) => `run of ${n} at ${Math.floor(i / n)}, place ${i % n}`), `runs of ${n}`).toEqual([]);
    }
    // NaN first, in the middle and last of a run past insertion sort's length.
    const run = Float64Array.from({ length: 40 }, (_, i) => ((i * 37) % 41) - 20);
    for (const at of [0, 20, 39]) {
      const xs = run.slice();
      xs[at] = NaN;
      xs[(at + 7) % 40] = -0;
      expect(bitDiffs(Float64Array.from(xs).sort(), core.call('js.sortTyped', { xs, n: 40 }) as Float64Array, (i) => `NaN at ${at}, place ${i}`)).toEqual([]);
    }
  });

  it.each(['lower', 'upper'] as const)("%s-case mapping agrees with the engine on every code point but those the engine's Unicode doesn't case-map yet", (fn) => {
    const ss: string[] = [];
    for (let c = 0; c <= 0x10ffff; c++) if (c < 0xd800 || c > 0xdfff) ss.push(String.fromCodePoint(c));
    const got = core.call('js.caseMap', { fn, strings: ss }) as string[];
    const js = (s: string): string => (fn === 'lower' ? s.toLowerCase() : s.toUpperCase());
    const newer: string[] = [];
    const wrong: string[] = [];
    const cp = (s: string): string => [...s].map((c) => `U+${c.codePointAt(0)!.toString(16).toUpperCase().padStart(4, '0')}`).join(' ');
    ss.forEach((s, i) => {
      const want = js(s);
      if (want === got[i]) return;
      // Rust's Unicode tables (Unicode 17 in Rust 1.100) can be newer than the engine's ICU: a character the engine
      // maps to itself and Rust maps is one the engine's version doesn't case-map yet. Any other difference fails.
      (want === s ? newer : wrong).push(`${cp(s)}: engine ${cp(want)}, Rust ${cp(got[i]!)}`);
    });
    expect(wrong).toEqual([]);
    console.log(`${fn === 'lower' ? 'toLowerCase' : 'toUpperCase'}: Rust case-maps ${newer.length} code points the engine (${process.version}, Unicode ${process.versions.unicode}) leaves alone${newer.length ? `, ${newer[0]} to ${newer[newer.length - 1]}` : ''}`);
    expect(newer.length).toBeLessThan(400);
  });

  it('case mapping takes whole strings: final sigma, one character to several, and lone surrogates kept', () => {
    const ss = ['ΑΣ', 'Σ', 'ΑΣΑ', 'ΑΣ.', 'ΟΔΟΣ ΟΔΟΣ', 'İstanbul', 'ß', 'ﬁ', 'ŉ', 'ǅ', 'ABC\ud800DEF', 'Σ\udc00', 'x\ud83dΣ', 'Ω🚀Σ'];
    for (const fn of ['lower', 'upper'] as const) {
      const got = core.call('js.caseMap', { fn, strings: ss }) as string[];
      expect(got).toEqual(ss.map((s) => (fn === 'lower' ? s.toLowerCase() : s.toUpperCase())));
    }
    expect(core.call('js.caseMap', { fn: 'lower', strings: ['ΑΣ', 'ß'] })).toEqual(['ας', 'ß']);
    expect(core.call('js.caseMap', { fn: 'upper', strings: ['ß', 'ﬁ'] })).toEqual(['SS', 'FI']);
  });
});
