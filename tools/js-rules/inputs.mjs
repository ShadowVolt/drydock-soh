// SPDX-License-Identifier: MIT
// Seeded inputs for the JavaScript rules' checks: packages/core-rs/test/js-rules.test.ts holds the Rust rules
// (packages/core-rs/rust/src/js) against the engine running the test on them, and electron-check.mjs holds Electron's
// engine against Node's on the same ones. Plain JavaScript with no imports, so both Node and Electron run it as it is.
// A seed always gives the same inputs.

/** sfc32: four 32-bit words of state; returns the next u32. */
export function rng(seed) {
  let a = seed >>> 0, b = 0x9e3779b9, c = 0x243f6a88, d = 0xb7e15162;
  const next = () => {
    const t = (((a + b) | 0) + d) | 0;
    d = (d + 1) | 0;
    a = b ^ (b >>> 9);
    b = (c + (c << 3)) | 0;
    c = (c << 21) | (c >>> 11);
    c = (c + t) | 0;
    return t >>> 0;
  };
  for (let i = 0; i < 15; i++) next();
  return next;
}

const F = new Float64Array(1);
const W = new Uint32Array(F.buffer);

/** A double from 64 random bits (any: NaN, the infinities, subnormals). */
export function bitsDouble(next) {
  W[0] = next();
  W[1] = next();
  return F[0];
}

/** A double from the given high and low words. */
export function fromWords(hi, lo) {
  W[0] = lo >>> 0;
  W[1] = hi >>> 0;
  return F[0];
}

const B = new BigInt64Array(F.buffer);

/** 2^e exactly, for e from -1074 to 1023, from its bits (the inputs never use **: its last bit differs between
 * engines, so two engines would get different inputs). */
export function pow2(e) {
  if (e >= -1022) return fromWords((e + 1023) * 0x100000, 0);
  const s = e + 1074;
  return s >= 32 ? fromWords(1 << (s - 32), 0) : fromWords(0, (1 << s) >>> 0);
}

/** 10^e, the double nearest it (read from its text, which every engine reads alike). */
export const pow10 = (e) => Number(`1e${e}`);

/** x moved k doubles up (k below 0: down), for finite x; through zero from one sign to the other. */
export function ulps(x, k) {
  F[0] = x;
  const v = B[0];
  // The doubles in order as integers: minus the magnitude for a negative one, so -0 and +0 meet at 0.
  const o = (v < 0n ? -(v & 0x7fffffffffffffffn) : v) + BigInt(k);
  B[0] = o < 0n ? -o | -0x8000000000000000n : o;
  return F[0];
}

/** A uniform double in [0, 1). */
export function unit(next) {
  return (next() * 2097152 + (next() >>> 11)) / 9007199254740992;
}

const sign = (next, x) => (next() & 1 ? -x : x);

/** The number edge list: zeros, the infinities, NaN, subnormals, the safe-integer edges, 1e21, the shortest-text cases. */
export const NUMBER_EDGES = [
  0, -0, NaN, Infinity, -Infinity, 5e-324, -5e-324, 1e-323, 2.2250738585072014e-308, 2.225073858507201e-308,
  1.7976931348623157e308, -1.7976931348623157e308, 1e308, 1e-308, 9007199254740991, 9007199254740992, 9007199254740994, -9007199254740991,
  9007199254740993, 1e21, ulps(1e21, -1), ulps(1e21, 1), 999999999999999900000, 1e20, 1e-7, 1e-6, ulps(1e-6, -1), 1e-5,
  0.1, 0.2, 0.3, 0.1 + 0.2, 1 / 3, 2 / 3, 5e-7, 1.5, 2.5, 0.5, -0.5, 1e23, ulps(1e23, 1), 9.5367431640625e-7,
  4294967295, 4294967296, 2147483648, -2147483648, 1.0000000000000002, 0.9999999999999999, 123e-20, 1e15, 1e16, 1e17,
  1.2345678901234567e-300, 299792458, 100, 1.005, 1.255, 9.995, 0.045, 1.45, 8.345, 10.235, 1e-10, 123.456, 0.000001234,
  0.0000001234, 99.95, 9.5, 99.5, 0.49999999999999994, -0.49999999999999994, 4503599627370495.5, 4503599627370497,
  pow2(-1022), pow2(-1074), pow2(1023), 1e22, 1e-22, 6.02214076e23, 1.602176634e-19, 3.14159, Math.PI, Math.E, Math.SQRT2,
];

/** n seeded doubles of every kind: random bits, integers, short decimals, dyadic ties, and near powers of ten. */
export function doubles(n, seed) {
  const next = rng(seed);
  const out = new Float64Array(n);
  for (let i = 0; i < n; i++) {
    let x;
    switch (next() % 10) {
      case 0: case 1: case 2: x = bitsDouble(next); break;
      case 3: x = sign(next, Math.floor(unit(next) * pow2(1 + (next() % 53)))); break;
      case 4: x = sign(next, Math.round(unit(next) * 1e6) / pow10(next() % 12)); break;
      case 5: x = sign(next, unit(next) * pow10((next() % 40) - 20)); break;
      case 6: x = sign(next, (next() % 1048576) / pow2(next() % 40)); break;
      case 7: x = sign(next, ulps(Number(`1e${(next() % 640) - 320}`), (next() % 7) - 3)); break;
      case 8: x = sign(next, Number(`${next() % 100000}.${next() % 1000}5`)); break;
      default: {
        // Subnormals, the top binade, and powers of two.
        const r = next() % 3;
        x = r === 0 ? fromWords(next() & 0x800fffff, next()) : r === 1 ? fromWords(0x7fe00000 | (next() & 0x800fffff), next()) : sign(next, pow2((next() % 2098) - 1074));
      }
    }
    out[i] = x;
  }
  return out;
}

/** Digit counts for toFixed, toPrecision, toExponential and toString's radix, one per x: mostly small, some to the limit. */
export function digitCounts(n, seed, lo, hi, common) {
  const next = rng(seed);
  const out = new Uint32Array(n);
  for (let i = 0; i < n; i++) out[i] = next() % 8 === 0 ? lo + (next() % (hi - lo + 1)) : lo + (next() % (common - lo + 1));
  return out;
}

const HALF_PI = Math.PI / 2;

/** The Math edge list: zeros, the infinities, NaN, multiples of pi/2, thresholds of fdlibm's branches, huge and tiny. */
export const MATH_EDGES = [
  0, -0, Infinity, -Infinity, NaN, 1, -1, 0.5, -0.5, 2, -2, 3, 10, 0.1, HALF_PI, -HALF_PI, Math.PI, -Math.PI, 2 * Math.PI,
  3 * HALF_PI, 1e300, -1e300, 1e22, pow2(1023), 1.7976931348623157e308, 5e-324, -5e-324, 2.2250738585072014e-308, 1e-300,
  pow2(-27), pow2(-28), pow2(-29), pow2(-57), 0.6744, 0.4375, 0.6875, 1.1875, 2.4375, pow2(66), 709.782712893384, 709.79,
  -745.1332191019411, -745.14, pow2(31), pow2(53), 0.975, 0.3, 0.78125, pow2(19) * HALF_PI, pow2(20) * HALF_PI,
  6381956970095103 * pow2(797), 0.34657359027997264, 1.0397207708399179, Math.LN2, Math.E, 1e-7, 0.9999999999999999,
  1.0000000000000002, 1e-16, 1e16, 3.4028234663852886e38, 1.401298464324817e-45, 4.4, -7.3,
];

const pick = (next, a) => a[next() % a.length];

/** Seeded arguments for one Math function (two lists for atan2, pow, max, min and imul). */
export function mathInputs(fn, n, seed) {
  const next = rng(seed);
  const xs = new Float64Array(n);
  const ys = new Float64Array(n);
  const any = () => bitsDouble(next);
  const u = (a, b) => a + (b - a) * unit(next);
  const nearHalfPi = () => ulps(Math.round(u(-1e6, 1e6)) * HALF_PI, (next() % 9) - 4);
  for (let i = 0; i < n; i++) {
    const r = next() % 8;
    let x = 0, y = 0;
    switch (fn) {
      case 'sin': case 'cos': case 'tan':
        x = [() => u(-Math.PI, Math.PI), () => u(-100, 100), () => u(-1e6, 1e6), () => fromWords((next() % 0x413921fb) & 0x7fffffff | (next() & 0x80000000), next()), any, nearHalfPi, () => ulps(Math.round(u(-40, 40)) * HALF_PI, (next() % 5) - 2), () => sign(next, pow2(-(next() % 60)))][r]();
        break;
      case 'asin': case 'acos':
        x = [() => u(-1, 1), () => sign(next, 1 - unit(next) * 1e-8), () => u(-0.5, 0.5), () => sign(next, unit(next) * 1e-9), any, () => sign(next, u(0.97, 1)), () => sign(next, ulps(0.5, (next() % 9) - 4)), () => u(-1.5, 1.5)][r]();
        break;
      case 'atan':
        x = [any, () => u(-10, 10), () => sign(next, ulps(pick(next, [0.4375, 0.6875, 1.1875, 2.4375]), (next() % 9) - 4)), () => u(-1e3, 1e3), any, () => sign(next, pow2((next() % 140) - 70)), () => u(-1, 1), () => u(-3, 3)][r]();
        break;
      case 'atan2': case 'max': case 'min':
        [x, y] = [() => [any(), any()], () => [u(-10, 10), u(-10, 10)], () => [u(-1, 1) * 1e20, u(-1, 1) * 1e-20], () => [pick(next, MATH_EDGES), u(-5, 5)], () => [u(-5, 5), pick(next, MATH_EDGES)], () => [pick(next, MATH_EDGES), pick(next, MATH_EDGES)], () => [u(-1e3, 1e3), u(-1e3, 1e3)], () => [sign(next, 0), sign(next, unit(next))]][r]();
        break;
      case 'exp':
        x = [() => u(-745, 710), () => u(-1, 1), () => sign(next, ulps(pick(next, [0.34657359027997264, 1.0397207708399179, 1]), (next() % 9) - 4)), any, () => u(-50, 50), () => u(709, 710), () => u(-746, -744), () => sign(next, pow2(-(next() % 40)))][r]();
        break;
      case 'log': case 'log2': case 'log10':
        x = [() => Math.abs(any()), () => u(0, 10), () => 1 + u(-1e-6, 1e-6), () => pow2((next() % 2098) - 1074), () => pow10((next() % 600) - 300), any, () => u(0, 1e6), () => fromWords(next() & 0xfffff, next())][r]();
        break;
      case 'cbrt':
        x = [any, () => u(-10, 10), () => { const n = next() % 10000; return sign(next, n * n * n); }, () => u(-1e6, 1e6), any, () => fromWords(next() & 0x800fffff, next()), () => sign(next, pow2((next() % 2098) - 1074)), () => u(-1, 1)][r]();
        break;
      case 'pow':
        [x, y] = [() => [u(0, 100), u(-30, 30)], () => [u(-100, 100), (next() % 121) - 60], () => [Math.abs(any()), u(-3, 3)], () => [any(), any()], () => [1 + u(-1e-9, 1e-9), u(-1e12, 1e12)], () => [u(0, 10), (next() % 41) / 2 - 10], () => [pick(next, MATH_EDGES), pick(next, MATH_EDGES)], () => [u(0, 2), u(-1100, 1100)]][r]();
        break;
      default:
        // fround, round, sign, toInt32, toUint32, imul, sqrt, floor, ceil, trunc, abs: numbers of every kind.
        x = [any, () => u(-10, 10), () => Math.round(u(-1e6, 1e6)) + pick(next, [0, 0.5, -0.5, 0.49999999999999994]), () => u(-1, 1) * pow2(next() % 80), any, () => pick(next, MATH_EDGES), () => u(-5e9, 5e9), () => sign(next, (next() % 1000) / 2)][r]();
        y = [any, () => u(-1e10, 1e10), () => (next() | 0), () => pick(next, MATH_EDGES), () => u(-10, 10), any, () => next(), () => sign(next, 0)][next() % 8]();
    }
    xs[i] = x;
    ys[i] = y;
  }
  return { xs, ys };
}

/** Seeded runs for Math.hypot: n arguments each, of every kind (huge and tiny mixed, zeros, NaN and the infinities). */
export function hypotInputs(count, n, seed) {
  const next = rng(seed);
  const xs = new Float64Array(count * n);
  const u = (a, b) => a + (b - a) * unit(next);
  for (let i = 0; i < count; i++) {
    const r = next() % 6;
    for (let j = 0; j < n; j++) {
      xs[i * n + j] = [() => u(-1e3, 1e3), () => bitsDouble(next), () => (next() & 1 ? u(-1e300, 1e300) : u(-1e-300, 1e-300)), () => pick(next, MATH_EDGES), () => u(-1, 1), () => sign(next, pow2((next() % 2098) - 1074))][r]();
    }
  }
  return xs;
}

const CODE_POOLS = [
  [0x61, 0x7a], [0x41, 0x5a], [0x30, 0x39], [0x20, 0x2f], [0x7e, 0x7f], [0xe0, 0xff], [0x100, 0x7ff], [0x800, 0xd7ff],
  [0xe000, 0xffff], [0xfff0, 0xffff], [0x10000, 0x1ffff], [0x1f600, 0x1f64f], [0x20000, 0x10ffff],
];

/** n seeded strings of up to 8 characters, ASCII to astral, with short common prefixes so the sort sees ties. */
export function strings(n, seed) {
  const next = rng(seed);
  const out = [];
  for (let i = 0; i < n; i++) {
    let s = next() % 4 === 0 && out.length ? out[next() % out.length].slice(0, next() % 4) : '';
    const len = next() % 9;
    for (let j = 0; j < len; j++) {
      const [lo, hi] = CODE_POOLS[next() % CODE_POOLS.length];
      s += String.fromCodePoint(lo + (next() % (hi - lo + 1)));
    }
    out.push(s);
  }
  return out;
}

/** Text for Number(s): numbers' own text in every form, with whitespace, signs, hex, octal, binary and broken forms. */
export function numberTexts(n, seed) {
  const next = rng(seed);
  const xs = doubles(n, seed + 1);
  const ws = [' ', '\t', '\n', '\u00a0', '\ufeff', '\u2028', '\u3000', '\u0085', ''];
  const out = [];
  for (let i = 0; i < n; i++) {
    const x = Math.abs(xs[i]);
    let s;
    switch (next() % 12) {
      case 0: s = String(xs[i]); break;
      case 1: s = Number.isFinite(x) ? x.toPrecision(1 + (next() % 21)) : String(x); break;
      case 2: s = Number.isFinite(x) ? x.toExponential(next() % 21) : String(x); break;
      case 3: s = `${pick(next, ['', '+', '-'])}${next() % 1000}${pick(next, ['', '.', '.5', '.25e3', 'e-2', 'E+7', 'e', '.e1'])}`; break;
      case 4: s = `${pick(next, ['0x', '0X', '0o', '0b', '0B'])}${(next() * 2097152 + next()).toString(pick(next, [16, 8, 2]))}`; break;
      case 5: s = `0x${'f'.repeat(1 + (next() % 30))}${pick(next, ['', '1', '8', '0'])}`; break;
      case 6: s = pick(next, ['Infinity', '-Infinity', '+Infinity', 'infinity', 'inf', 'NaN', 'nan', '', ' ', '.', '-', '1_0', '0x', '-0x1', '00', '-0', '0.0e0', '1e1000', '1e-400']); break;
      case 7: s = `${'0'.repeat(next() % 5)}${next()}${next()}.${next()}${next()}e${(next() % 40) - 20}`; break;
      case 8: s = `.${next()}`; break;
      case 9: s = `${next() % 100}.`; break;
      case 10: s = `${'9'.repeat(1 + (next() % 30))}${pick(next, ['', '5', '.5', 'e300', 'e-330'])}`; break;
      default: s = String(x);
    }
    out.push(`${pick(next, ws)}${s}${pick(next, ws)}`);
  }
  return out;
}

/** Text for parseInt(s, radix) and its radix: digits of the radix, a prefix or a tail that isn't digits. */
export function intTexts(n, seed) {
  const next = rng(seed);
  const texts = [];
  const radices = [];
  for (let i = 0; i < n; i++) {
    const radix = pick(next, [2, 10, 16, 0]);
    const r = radix === 0 ? 10 : radix;
    const v = next() % 4 === 0 ? next() * 2097152 + next() : next() % 100000;
    let s = v.toString(r);
    if (radix === 16 && next() % 2) s = `0x${s}`;
    if (next() % 5 === 0) s = s.toUpperCase();
    texts.push(`${pick(next, ['', ' ', '\t', '\u00a0'])}${pick(next, ['', '-', '+'])}${s}${pick(next, ['', 'px', ' ', '.5', 'g', 'z'])}`);
    radices.push(radix);
  }
  return { texts, radices };
}

// No key is a lone backslash: Node 23's V8 (12.9) reads any escaped key as "\\" in an object whose shape had that key
// at the same place before ({"a":0,"\\":1}, then {"a":0,"\u0041":1} gives the key "\\"); Electron 45's V8 reads it right,
// and so does Rust. A backslash inside a longer key is fine.
const KEYS = ['0', '1', '2', '10', '01', '-0', String(-0), '4294967294', '4294967295', String(1e21), String(5e-7), '1.5', '-1',
  'a', 'b', 'id', 'names', '', ' ', 'é', '🚀', '\u0001', '"q"', 'a\\b', '\ud800', '__proto__', String(9007199254740992), 'k'];
const STRS = ['', 'x', 'Night Heron', 'a"b', 'back\\slash', 'line\nbreak', 'tab\t', '\u0000\u0001\u001f', '\u007f',
  '\u2028\u2029', 'é ✓ 🚀', '\ud800', '\udc00x', '\udc00\ud800', '\ud83d\ude80', '</script>', '\b\f\r'];

/** One seeded JSON-like value: numbers of every kind, strings that need escapes, nested lists and objects with keys
 * that look like numbers, and typed arrays. */
export function jsonValue(next, xs, depth = 0) {
  const r = next() % 11;
  if (depth >= 4 && r >= 5) return xs[next() % xs.length];
  switch (r) {
    case 0: case 1: return xs[next() % xs.length];
    case 2: return (next() % 2001) - 1000;
    case 3: return next() % 3 === 0 ? pick(next, STRS) + pick(next, STRS) : pick(next, STRS);
    case 4: return pick(next, [true, false, null]);
    case 5: case 6: {
      const l = [];
      const len = next() % 6;
      for (let i = 0; i < len; i++) l.push(jsonValue(next, xs, depth + 1));
      return l;
    }
    case 7: case 8: case 9: {
      const o = {};
      const len = next() % 7;
      for (let i = 0; i < len; i++) {
        const k = next() % 4 === 0 ? String(xs[next() % xs.length]) : pick(next, KEYS);
        const v = jsonValue(next, xs, depth + 1);
        if (k === '__proto__') Object.defineProperty(o, k, { value: v, enumerable: true, writable: true, configurable: true });
        else o[k] = v;
      }
      return o;
    }
    default: {
      const len = next() % 5;
      const a = Array.from({ length: len }, () => xs[next() % xs.length]);
      return next() % 2 ? Float64Array.from(a) : Uint8Array.from(a.map((x) => (Number.isFinite(x) ? Math.abs(x) % 256 : 0)));
    }
  }
}

/** n seeded JSON-like values. */
export function jsonValues(n, seed) {
  const next = rng(seed);
  const xs = Float64Array.from([...NUMBER_EDGES, ...doubles(1000, seed + 1)]);
  return Array.from({ length: n }, () => jsonValue(next, xs));
}

/** The indents the JSON checks use (the last two past 10 characters, which JSON.stringify cuts to 10). */
export const INDENTS = [undefined, '  ', '\t', '    ', 'abcdefghijklm', '🚀🚀🚀🚀🚀🚀'];
