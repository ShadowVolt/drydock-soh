// SPDX-License-Identifier: MIT
// A slow, independent reference for the correctly rounded Math functions of packages/core-rs/rust/src/js/jsmath:
// each function's exact result rounded to the nearest double (ties to even), from BigInt fixed-point arithmetic.
// Ziv's strategy: evaluate with W working bits and a generous error bound, and when the bound straddles a rounding
// point, evaluate again with twice the bits; exact results (zeros, powers, cubes, x^y that is a double or a midpoint)
// are found exactly first, so the loop never chases a value sitting on a rounding point. It throws when 3072 bits
// still can't decide, which no input of these functions should reach.
//
// It shares no code or method with jsmath (no tables, no polynomials, no double arithmetic): series for atan, atanh,
// exp, sin and cos, Machin's formula for pi, Newton's method for roots. JavaScript's special cases are ECMAScript's.

const F = new Float64Array(1);
const U = new BigUint64Array(F.buffer);
const bitsOf = (x) => ((F[0] = x), U[0]);
const fromBits = (b) => ((U[0] = b), F[0]);

/** The bit length of a positive BigInt. */
function bitLength(a) {
  const h = a.toString(16);
  return (h.length - 1) * 4 + (32 - Math.clz32(parseInt(h[0], 16)));
}

/** A finite nonzero double as { neg, m, e } with |x| = m * 2^e and m odd. */
function split(x) {
  const b = bitsOf(x);
  const neg = b >> 63n === 1n;
  const be = Number((b >> 52n) & 0x7ffn);
  let m = b & ((1n << 52n) - 1n);
  let e = -1074;
  if (be !== 0) {
    m |= 1n << 52n;
    e = be - 1075;
  }
  while ((m & 1n) === 0n) {
    m >>= 1n;
    e++;
  }
  return { neg, m, e };
}

/** n * 2^-sh rounded to the nearest double, ties to even (n a BigInt of either sign, sh any integer). */
function toDouble(n, sh) {
  if (n === 0n) return 0;
  const neg = n < 0n;
  const a = neg ? -n : n;
  const vexp = bitLength(a) - 1 - sh;
  if (vexp > 1024) return neg ? -Infinity : Infinity;
  if (vexp < -1076) return neg ? -0 : 0;
  const lsb = Math.max(vexp - 52, -1074);
  const drop = lsb + sh;
  let q;
  if (drop <= 0) q = a << BigInt(-drop);
  else {
    const s = BigInt(drop);
    q = a >> s;
    const rem = a - (q << s);
    const half = 1n << (s - 1n);
    if (rem > half || (rem === half && (q & 1n) === 1n)) q++;
  }
  let l = lsb;
  if (q >> 53n) {
    q >>= 1n;
    l++;
  }
  let bits;
  if (q < 1n << 52n) bits = q;
  else {
    const be = l + 52 + 1023;
    if (be >= 0x7ff) return neg ? -Infinity : Infinity;
    bits = (BigInt(be) << 52n) | (q - (1n << 52n));
  }
  const r = fromBits(bits);
  return neg ? -r : r;
}

/** p / q * 2^-sh rounded to nearest (p, q BigInt, q > 0). */
function ratToDouble(p, q, sh) {
  if (p === 0n) return 0;
  const neg = p < 0n;
  const a = neg ? -p : p;
  const g = Math.max(0, bitLength(q) - bitLength(a) + 64);
  const big = a << BigInt(g);
  const quo = big / q;
  const sticky = big % q === 0n ? 0n : 1n;
  const r = toDouble((quo << 1n) | sticky, sh + g + 1);
  return neg ? -r : r;
}

/** The double both ends of [a - err, a + err] * 2^-sh round to, or undefined. */
function decide(a, err, sh) {
  const lo = toDouble(a - err, sh);
  const hi = toDouble(a + err, sh);
  return Object.is(lo, hi) ? lo : undefined;
}

function isqrt(n) {
  if (n < 2n) return n;
  let x = 1n << BigInt((bitLength(n) >> 1) + 1);
  for (;;) {
    const y = (x + n / x) >> 1n;
    if (y >= x) return x;
    x = y;
  }
}

function icbrt(n) {
  if (n < 2n) return n;
  let x = 1n << BigInt(Math.floor(bitLength(n) / 3) + 1);
  for (;;) {
    const y = (2n * x + n / (x * x)) / 3n;
    if (y >= x) {
      while (x * x * x > n) x--;
      while ((x + 1n) ** 3n <= n) x++;
      return x;
    }
    x = y;
  }
}

// Fixed point: a value v is the BigInt v * 2^W, truncated.
const cache = new Map();
function constant(name, W, make) {
  const key = `${name}:${W}`;
  let v = cache.get(key);
  if (v === undefined) {
    v = make(W);
    cache.set(key, v);
  }
  return v;
}

/** atan(1/k) or atanh(1/k) (hyp) at W bits, by their series. */
function arcInv(k, W, hyp) {
  const G = W + 16;
  const kk = BigInt(k) * BigInt(k);
  let term = (1n << BigInt(G)) / BigInt(k);
  let sum = 0n;
  for (let i = 0n; term !== 0n; i++) {
    const t = term / (2n * i + 1n);
    sum += hyp || i % 2n === 0n ? t : -t;
    term /= kk;
  }
  return sum >> 16n;
}

const PI = (W) => constant('pi', W, (w) => 16n * arcInv(5, w + 8, false) - 4n * arcInv(239, w + 8, false) >> 8n);
const LN2 = (W) => constant('ln2', W, (w) => (2n * arcInv(3, w + 8, true)) >> 8n);
const LN10 = (W) => constant('ln10', W, (w) => (3n * 2n * arcInv(3, w + 8, true) + 2n * arcInv(9, w + 8, true)) >> 8n);

/** e^r for |r| < 1 at W bits (halving 2^12 times, then squaring back). */
function expFix(r, W) {
  const G = W + 40;
  const one = 1n << BigInt(G);
  let x = (r << 40n) >> 12n;
  let term = one;
  let sum = one;
  for (let k = 1n; term !== 0n && term !== -1n; k++) {
    term = (term * x) >> BigInt(G);
    term /= k;
    sum += term;
  }
  for (let i = 0; i < 12; i++) sum = (sum * sum) >> BigInt(G);
  return sum >> 40n;
}

/** log(m) for m in [1/2, 2] at W bits: 2 atanh((m - 1) / (m + 1)). */
function logFix(m, W) {
  const one = 1n << BigInt(W);
  const z = ((m - one) << BigInt(W)) / (m + one);
  const z2 = (z * z) >> BigInt(W);
  let term = z;
  let sum = 0n;
  for (let i = 0n; term !== 0n; i++) {
    sum += term / (2n * i + 1n);
    term = (term * z2) / one; // truncated toward zero, so a negative term reaches 0
  }
  return 2n * sum;
}

/** atan(t)/t from t^2 (0 <= t^2 <= 1, fixed) at W bits: four halvings of the angle, then the series. */
function atanRel(t2, W) {
  const one = 1n << BigInt(W);
  let factor = one;
  for (let i = 0; i < 4; i++) {
    const s = isqrt((one + t2) << BigInt(W));
    const rho = (one << BigInt(W)) / (one + s);
    t2 = (((t2 * rho) >> BigInt(W)) * rho) >> BigInt(W);
    factor = (factor * 2n * rho) >> BigInt(W);
  }
  let term = one;
  let sum = 0n;
  for (let k = 0n; term !== 0n; k++) {
    sum += k % 2n === 0n ? term / (2n * k + 1n) : -(term / (2n * k + 1n));
    term = (term * t2) >> BigInt(W);
  }
  return (sum * factor) >> BigInt(W);
}

/** sin(r)/r and cos(r) from r^2 (fixed, r^2 <= 1) at W bits. */
function sinRel(r2, W) {
  const one = 1n << BigInt(W);
  let term = one;
  let sum = 0n;
  for (let k = 1n; term !== 0n; k++) {
    sum += term;
    term = -((term * r2) >> BigInt(W)) / ((2n * k) * (2n * k + 1n));
  }
  return sum;
}
function cosFix(r2, W) {
  const one = 1n << BigInt(W);
  let term = one;
  let sum = 0n;
  for (let k = 1n; term !== 0n; k++) {
    sum += term;
    term = -((term * r2) >> BigInt(W)) / ((2n * k - 1n) * (2n * k));
  }
  return sum;
}

/** Ziv's loop: f(W) returns a double, or undefined when it can't decide at W bits. */
function ziv(name, args, f) {
  for (let W = 192; W <= 3072; W *= 2) {
    const r = f(W);
    if (r !== undefined) return r;
  }
  throw new Error(`cr-ref: ${name}(${args.join(', ')}) undecided at 3072 bits`);
}

/** x * 2^k as a fixed-point BigInt at W bits, exactly, or undefined when that needs more than 2^20 bits. */
function fixOf(m, e, W) {
  const s = e + W;
  return s >= 0 ? m << BigInt(s) : m >> BigInt(-s);
}

function trig(kind, x) {
  if (Number.isNaN(x) || !Number.isFinite(x)) return NaN;
  if (x === 0) return kind === 'cos' ? 1 : x;
  const { neg, m, e } = split(x);
  const sx = neg ? -1n : 1n;
  return ziv(kind, [x], (W) => {
    const top = bitLength(m) + e; // |x| < 2^top
    const P = W + Math.max(0, top) + 64;
    const halfPi = PI(P) >> 1n;
    const X = m << BigInt(Math.max(0, e + P));
    if (e + P < 0 || 2n * X < halfPi) {
      // |x| < pi/4: x is exact, so work relative to it.
      const x2 = fixOf(m * m, 2 * e, W);
      if (kind === 'sin') return decide(sx * m * sinRel(x2, W), m * 64n, W - e);
      if (kind === 'cos') return decide(cosFix(x2, W), 64n, W);
      const s = sinRel(x2, W);
      const c = cosFix(x2, W);
      const q = (s << BigInt(W)) / c;
      return decide(sx * m * q, m * 256n, W - e);
    }
    // q = round(x / (pi/2)), r = x - q pi/2.
    const q = (2n * X + halfPi) / (2n * halfPi);
    const r = (X - q * halfPi) >> BigInt(P - W);
    const n = Number(q % 4n);
    const r2 = (r * r) >> BigInt(W);
    const s = (r * sinRel(r2, W)) >> BigInt(W);
    const c = cosFix(r2, W);
    const err = 1n << 16n;
    let v;
    if (kind === 'sin') v = [s, c, -s, -c][n];
    else if (kind === 'cos') v = [c, -s, -c, s][n];
    else v = n % 2 === 0 ? (s << BigInt(W)) / c : -((c << BigInt(W)) / s);
    if (kind === 'tan') {
      // Relative error of s and c (each off by under 2^16 units) is magnified by 1/|s| or 1/|c|.
      const d = n % 2 === 0 ? c : s;
      const ad = d < 0n ? -d : d;
      if (ad === 0n) return undefined;
      const av = v < 0n ? -v : v;
      const terr = ((av + (1n << BigInt(W))) * err * 4n) / ad + err;
      return decide(sx * v, terr, W);
    }
    return decide(kind === 'cos' ? v : sx * v, err, W);
  });
}

export const sin = (x) => trig('sin', x);
export const cos = (x) => trig('cos', x);
export const tan = (x) => trig('tan', x);

/** atan(n/d) for 0 < n/d, n = mn 2^en, d = md 2^ed: { rel } (the angle as a fraction num/den of 2^shift, relative
 *  accuracy) when n/d <= 1, or { abs } (fixed W) when n/d > 1. */
function atanParts(mn, en, md, ed, W) {
  // t = (mn/md) 2^(en-ed)
  const k = en - ed;
  if (k >= 0 ? mn << BigInt(k) <= md : mn <= md << BigInt(-k)) {
    // t <= 1: atan(t) = t * atanRel(t^2), relative.
    const num = k >= 0 ? (mn * mn) << BigInt(2 * k) : mn * mn;
    const den = k >= 0 ? md * md : (md * md) << BigInt(-2 * k);
    const t2 = (num << BigInt(W)) / den;
    const R = atanRel(t2, W);
    return { relNum: mn * R, relDen: md, sh: W - k };
  }
  // t > 1: atan(t) = pi/2 - atan(1/t).
  const num = k >= 0 ? md * md : (md * md) << BigInt(-2 * k);
  const den = k >= 0 ? (mn * mn) << BigInt(2 * k) : mn * mn;
  const u2 = (num << BigInt(W)) / den;
  const R = atanRel(u2, W);
  // 1/t = (md/mn) 2^-k at W bits
  const inv = k >= 0 ? (md << BigInt(W)) / (mn << BigInt(k)) : ((md << BigInt(-k)) << BigInt(W)) / mn;
  return { abs: (PI(W) >> 1n) - ((inv * R) >> BigInt(W)) };
}

export function atan(x) {
  if (Number.isNaN(x)) return NaN;
  if (x === 0) return x;
  if (!Number.isFinite(x)) return x > 0 ? toDouble(PI(256) >> 1n, 256) : -toDouble(PI(256) >> 1n, 256);
  return atan2(x, 1);
}

export function atan2(y, x) {
  if (Number.isNaN(x) || Number.isNaN(y)) return NaN;
  const yNeg = Object.is(y, -0) || y < 0;
  const sgn = (v) => (yNeg ? -v : v);
  const pi = () => toDouble(PI(256), 256);
  if (y === 0) return Object.is(x, -0) || x < 0 ? sgn(pi()) : sgn(0);
  if (x === 0) return sgn(toDouble(PI(256) >> 1n, 256));
  if (!Number.isFinite(y)) {
    if (x === Infinity) return sgn(toDouble(PI(256) >> 2n, 256));
    if (x === -Infinity) return sgn(toDouble((3n * PI(256)) >> 2n, 256));
    return sgn(toDouble(PI(256) >> 1n, 256));
  }
  if (!Number.isFinite(x)) return x > 0 ? sgn(0) : sgn(pi());
  const a = split(y);
  const b = split(x);
  return ziv('atan2', [y, x], (W) => {
    const p = atanParts(a.m, a.e, b.m, b.e, W);
    const s = yNeg ? -1n : 1n;
    if (!b.neg) {
      if (p.abs !== undefined) return decide(s * p.abs, 1n << 20n, W);
      // relNum / relDen * 2^-sh, with relative error under 2^-(W-12).
      const g = BigInt(W + 64);
      const v = (p.relNum << g) / p.relDen;
      const err = (v >> BigInt(W - 12)) + 2n;
      return decide(s * v, err, p.sh + W + 64);
    }
    // x < 0: pi - atan(|y/x|).
    let th;
    if (p.abs !== undefined) th = p.abs;
    else {
      const sh = p.sh;
      const v = (p.relNum << BigInt(64)) / p.relDen; // scale 2^-(sh + 64)
      const d = sh + 64 - W;
      th = d >= 0 ? v >> BigInt(d) : v << BigInt(-d);
    }
    return decide(s * (PI(W) - th), 1n << 20n, W);
  });
}

/** asin or acos. */
function arcsc(kind, x) {
  if (Number.isNaN(x) || x > 1 || x < -1) return NaN;
  const halfPi = () => toDouble(PI(256) >> 1n, 256);
  if (x === 0) return kind === 'asin' ? x : halfPi();
  if (x === 1) return kind === 'asin' ? halfPi() : 0;
  if (x === -1) return kind === 'asin' ? -halfPi() : toDouble(PI(256), 256);
  const { neg, m, e } = split(x);
  const s = neg ? -1n : 1n;
  // |x| = m 2^e < 1, so e < 0; Q = 2^(-2e): x^2 = m^2/Q, 1 - x^2 = (Q - m^2)/Q.
  const Q = 1n << BigInt(-2 * e);
  const m2 = m * m;
  const small = 2n * m2 <= Q; // |x| <= 1/sqrt(2)
  return ziv(kind, [x], (W) => {
    const one = 1n << BigInt(W);
    if (small) {
      // asin(|x|) = |x| / sqrt(1 - x^2) * atanRel(x^2 / (1 - x^2)), relative.
      const t2 = (m2 << BigInt(W)) / (Q - m2);
      const inv = isqrt((Q << BigInt(2 * W)) / (Q - m2));
      const R = atanRel(t2, W);
      const A = m * inv * R; // scale 2^-(2W - e)
      if (kind === 'asin') return decide(s * A, (A >> BigInt(W - 16)) + m, 2 * W - e);
      // acos(x) = pi/2 - asin(x).
      const asinFix = (s * A) >> BigInt(W);
      const sh = -e;
      const asinW = sh >= 0 ? asinFix >> BigInt(sh) : asinFix << BigInt(-sh);
      return decide((PI(W) >> 1n) - asinW, 1n << 20n, W);
    }
    // sigma = sqrt(1 - x^2) / |x| <= 1, sigma^2 = (Q - m^2) / m^2 exactly.
    const W2 = W + 64;
    const sig2 = ((Q - m2) << BigInt(W)) / m2;
    const sig = isqrt(((Q - m2) << BigInt(2 * W2)) / m2); // scale 2^-W2
    const R = atanRel(sig2, W);
    const at = sig * R; // atan(sigma), scale 2^-(W2 + W)
    if (kind === 'acos' && !neg) return decide(at, (at >> BigInt(W - 16)) + (1n << 20n), W2 + W);
    const atW = at >> BigInt(W2);
    if (kind === 'asin') return decide(s * ((PI(W) >> 1n) - atW), 1n << 20n, W);
    return decide(PI(W) - atW, 1n << 20n, W); // acos(-|x|) = pi - acos(|x|)
  });
}
export const asin = (x) => arcsc('asin', x);
export const acos = (x) => arcsc('acos', x);

export function exp(x) {
  if (Number.isNaN(x)) return NaN;
  if (x === Infinity) return Infinity;
  if (x === -Infinity) return 0;
  if (x === 0) return 1;
  if (x > 710) return Infinity;
  if (x < -746) return 0;
  const { neg, m, e } = split(x);
  return ziv('exp', [x], (W) => {
    const G = W + 32;
    const X = (neg ? -1n : 1n) * fixOf(m, e, G);
    const l2 = LN2(G);
    let k = X >= 0n ? (2n * X + l2) / (2n * l2) : -((-2n * X + l2) / (2n * l2));
    const r = X - k * l2;
    const v = expFix(r, G);
    return decide(v, 1n << 24n, G - Number(k));
  });
}

/** log(x) as a fixed-point BigInt at W bits for x = m 2^e > 0, and its error in units. */
function logOf(m, e, W) {
  const bl = bitLength(m);
  let k = e + bl - 1;
  let M = (m << BigInt(W + 1)) >> BigInt(bl - 1); // m 2^-(bl-1) in [1, 2), at W + 1 bits
  M >>= 1n;
  // keep M in [sqrt(1/2), sqrt(2))
  const one = 1n << BigInt(W);
  if (M * M > 2n * one * one) {
    k += 1;
    M >>= 1n;
  }
  const lk = BigInt(k);
  return { v: lk * LN2(W) + logFix(M, W), err: (lk < 0n ? -lk : lk) + 64n };
}

function logBase(kind, x) {
  if (Number.isNaN(x) || x < 0) return NaN;
  if (x === 0) return -Infinity;
  if (x === Infinity) return Infinity;
  if (x === 1) return 0;
  const { m, e } = split(x);
  if (kind === 'log2' && m === 1n) return e;
  if (kind === 'log10' && e >= 0) {
    for (let j = 1; j <= 22; j++) if (m << BigInt(e) === 10n ** BigInt(j)) return j;
  }
  return ziv(kind, [x], (W) => {
    const G = W + 32;
    const { v, err } = logOf(m, e, G);
    if (kind === 'log') return decide(v, err * 4n, G);
    const d = kind === 'log2' ? LN2(G) : LN10(G);
    return decide((v << BigInt(G)) / d, err * 4n + 4n, G);
  });
}
export const log = (x) => logBase('log', x);
export const log2 = (x) => logBase('log2', x);
export const log10 = (x) => logBase('log10', x);

export function cbrt(x) {
  if (Number.isNaN(x) || x === 0 || !Number.isFinite(x)) return x;
  const { neg, m, e } = split(x);
  const r = ((e % 3) + 3) % 3;
  const e3 = e - r; // divisible by 3
  const N = m << BigInt(r);
  return ziv('cbrt', [x], (W) => {
    const big = N << BigInt(3 * W);
    const c = icbrt(big);
    const s = neg ? -1n : 1n;
    if (c * c * c === big) return toDouble(s * c, W - e3 / 3);
    // the root lies in (c, c + 1)
    const lo = toDouble(s * c, W - e3 / 3);
    const hi = toDouble(s * (c + 1n), W - e3 / 3);
    return Object.is(lo, hi) ? lo : undefined;
  });
}

const isInt = (y) => Number.isFinite(y) && Math.trunc(y) === y;
const isOdd = (y) => isInt(y) && Math.abs(y) < 2 ** 53 && Math.abs(y % 2) === 1;

/** x^y exactly when it is a dyadic rational (then rounded once), else undefined. x > 0 finite, y finite nonzero. */
function powExact(x, y) {
  const { m, e } = split(x);
  const yy = split(y);
  // y = ny 2^ky with ny odd
  const ny = yy.neg ? -yy.m : yy.m;
  const ky = yy.e;
  if (m === 1n) {
    // x = 2^e: x^y = 2^(e y) = 2^(e ny 2^ky), exact when e ny 2^ky is an integer.
    const eny = BigInt(e) * ny;
    let ey;
    if (ky >= 0) ey = eny << BigInt(ky);
    else {
      const d = 1n << BigInt(-ky);
      if (eny % d !== 0n) return undefined;
      ey = eny / d;
    }
    if (ey > 1100n) return Infinity;
    if (ey < -1200n) return 0;
    return toDouble(1n, -Number(ey));
  }
  let root = m;
  let er = e;
  if (ky < 0) {
    if (-ky > 12) return undefined;
    for (let i = 0; i < -ky; i++) {
      if (er % 2 !== 0) return undefined;
      const s = isqrt(root);
      if (s * s !== root) return undefined;
      root = s;
      er /= 2;
    }
  }
  // x^y = (root 2^er)^n with n = ny 2^max(ky, 0)
  const n = ky >= 0 ? ny << BigInt(ky) : ny;
  const an = n < 0n ? -n : n;
  // Too big to be anything but an overflow or underflow, which the approximate path decides.
  if (an * BigInt(bitLength(root)) > 70000n) return undefined;
  const p = root ** an;
  const ex = BigInt(er) * n;
  if (n > 0n) return toDouble(p, Number(-ex));
  return ratToDouble(1n, p, -Number(ex));
}

export function pow(x, y) {
  if (Number.isNaN(y)) return NaN;
  if (y === 0) return 1;
  if (Number.isNaN(x)) return NaN;
  const ax = Math.abs(x);
  if (!Number.isFinite(y)) {
    if (ax === 1) return NaN;
    return (ax > 1) === (y > 0) ? Infinity : 0;
  }
  const oddY = isOdd(y);
  if (x === Infinity) return y > 0 ? Infinity : 0;
  if (x === -Infinity) return y > 0 ? (oddY ? -Infinity : Infinity) : oddY ? -0 : 0;
  if (x === 0) {
    const negZero = Object.is(x, -0) && oddY;
    return y > 0 ? (negZero ? -0 : 0) : negZero ? -Infinity : Infinity;
  }
  if (x < 0 && !isInt(y)) return NaN;
  const s = x < 0 && oddY ? -1 : 1;
  const exact = powExact(ax, y);
  if (exact !== undefined) return s * exact;
  const { m, e } = split(ax);
  const yy = split(y);
  const yTop = bitLength(yy.m) + yy.e;
  return s * ziv('pow', [x, y], (W) => {
    const G = W + Math.max(0, yTop) + 64;
    const L = logOf(m, e, G);
    // z = y log|x| at G bits
    const ny = yy.neg ? -yy.m : yy.m;
    const zf = ny * L.v;
    const z = yy.e >= 0 ? zf << BigInt(yy.e) : zf >> BigInt(-yy.e);
    const zerr = ((yy.m * L.err) >> BigInt(Math.max(0, -yy.e))) * (yy.e > 0 ? 1n << BigInt(yy.e) : 1n) + 4n;
    const l2 = LN2(G);
    const k = z >= 0n ? (2n * z + l2) / (2n * l2) : -((-2n * z + l2) / (2n * l2));
    if (k > 1100n) return Infinity;
    if (k < -1200n) return 0;
    const r = z - k * l2;
    const v = expFix(r, G);
    // e^(r +- zerr) = v (1 +- zerr 2^-G), v < 2
    const err = ((v * (zerr + 64n)) >> BigInt(G)) * 2n + (1n << 24n);
    return decide(v, err, G - Number(k));
  });
}
