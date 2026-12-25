// SPDX-License-Identifier: MIT
// The boundary (rust/src/boundary.rs, wire.rs; src/index.ts): every wire kind round-trips through the harness module's
// echo op, refusals come back as SohError with their message and suggest, values that aren't wire kinds are refused
// before the call, results are copies, a trap ends the instance with the panic's words, and the two compressors'
// imports reach zlib-wasm and zstd-wasm.
import { zlibCompress } from '@drydock-soh/zlib-wasm';
import { zstdCompress } from '@drydock-soh/zstd-wasm';
import { SohError } from '../src/errors';
import { describe, expect, it } from 'vitest';
import { loadCore, loadCoreSync, type WireValue } from '../src/index';
import { MAX_KEY_LENGTH, checkKeyLength, measure, read, writeBounded } from '../src/wire';

const core = loadCoreSync({ harness: true });
const echo = (v: WireValue): WireValue => core.call('harness.echo', v);

/** Every wire kind, with the edge values of each. */
const EVERY_KIND: Record<string, WireValue> = {
  null: null,
  true: true,
  false: false,
  zero: 0,
  negZero: -0,
  nan: NaN,
  inf: Infinity,
  negInf: -Infinity,
  tiny: 5e-324,
  big: 1.7976931348623157e308,
  frac: 0.1 + 0.2,
  int: -123456789,
  bigint: 1234567890123456789n,
  bigMin: -(2n ** 63n),
  bigMax: 2n ** 63n - 1n,
  empty: '',
  text: 'Night Heron, NX-72003',
  // A surrogate pair (U+1F680) and characters of every UTF-8 length.
  unicode: 'é ✓ 🚀 \u0000 end',
  bytes: Uint8Array.of(0, 1, 127, 128, 255),
  noBytes: new Uint8Array(0),
  f32s: Float32Array.of(0, -0, 1.5, NaN, Infinity, 3.4028234663852886e38, 1e-45),
  f64s: Float64Array.of(0, -0, Math.PI, NaN, -Infinity, 5e-324),
  u16s: Uint16Array.of(0, 1, 0xffff),
  u32s: Uint32Array.of(0, 1, 0xffff_ffff),
  i32s: Int32Array.of(0, -1, -0x8000_0000, 0x7fff_ffff),
  list: [1, 'two', [3, [4, null]], {}, []],
  // An odd-length string before each array, so the arrays' 8-byte alignment inside the buffer is exercised.
  aligned: ['a', Float64Array.of(1, 2), 'abc', Uint32Array.of(7), 'ab', Float32Array.of(0.5), 'abcde', Uint16Array.of(9)],
  obj: { b: 1, a: { nested: [true, false] }, 2: 'two', 1: 'one', '': 'empty key', '01': 'not an index' },
};

describe('the wire', () => {
  it('a value of every wire kind round-trips through an echo op, bigint and -0 and NaN included', () => {
    const back = echo(EVERY_KIND) as Record<string, WireValue>;
    expect(Object.keys(back)).toEqual(Object.keys(EVERY_KIND));
    for (const [k, v] of Object.entries(EVERY_KIND)) {
      expect(back[k], k).toEqual(v);
      expect(Object.getPrototypeOf(back[k] ?? {})?.constructor, k).toBe(Object.getPrototypeOf(v ?? {})?.constructor);
    }
    expect(Object.is(back.negZero, -0)).toBe(true);
    expect(Number.isNaN(back.nan)).toBe(true);
    expect(typeof back.bigint).toBe('bigint');
    expect(back.bigMin).toBe(-(2n ** 63n));
    // Typed arrays keep every bit: -0 and NaN in f32 and f64 lanes.
    const f32 = back.f32s as Float32Array;
    expect(Object.is(f32[1], -0) && Number.isNaN(f32[3])).toBe(true);
    expect(new Uint8Array(f32.buffer, f32.byteOffset, f32.byteLength)).toEqual(new Uint8Array((EVERY_KIND.f32s as Float32Array).buffer));
    const f64 = back.f64s as Float64Array;
    expect(Object.is(f64[1], -0) && Number.isNaN(f64[3])).toBe(true);
    // Keys keep JavaScript's order: integer-like keys first, ascending, then the rest as they were made.
    expect(Object.keys(back.obj as object)).toEqual(['1', '2', 'b', 'a', '', '01']);
    // Each top-level kind on its own, too, and a key named __proto__ stays a plain key.
    for (const v of Object.values(EVERY_KIND)) expect(echo(v)).toEqual(v);
    const proto = JSON.parse('{"__proto__": 5, "x": 1}') as WireValue;
    const p = echo(proto) as Record<string, WireValue>;
    expect(Object.keys(p)).toEqual(['__proto__', 'x']);
    expect(Object.getPrototypeOf(p)).toBe(Object.prototype);
    expect(Object.getOwnPropertyDescriptor(p, '__proto__')?.value).toBe(5);
  });

  it('typed arrays that are views at a nonzero offset into a larger buffer send only their own elements', () => {
    // Each view starts past the buffer's first byte, at an offset that is not a multiple of 8 where the kind allows
    // it, and ends before the buffer's last byte, so a writer that reads from byte 0 or to the buffer's end differs.
    const f64 = Float64Array.of(9, 1, -0, NaN, 3, 7);
    const f32 = Float32Array.of(9, 9, 9, 1.5, -0, NaN, 2, 7);
    const u32 = Uint32Array.of(5, 0xffff_ffff, 1, 2, 6);
    const i32 = Int32Array.of(5, -1, 1, -2, 6);
    const u16 = Uint16Array.of(4, 4, 4, 0xffff, 1, 2, 4);
    const u8 = Uint8Array.of(8, 8, 8, 0, 128, 255, 1, 8);
    const views: [string, Uint8Array | Uint16Array | Uint32Array | Int32Array | Float32Array | Float64Array][] = [
      ['f64 at byte 8', f64.subarray(1, 5)],
      ['f32 at byte 12', f32.subarray(3, 7)],
      ['f32 at byte 4', new Float32Array(f32.buffer, 4, 3)],
      ['u32 at byte 4', u32.subarray(1, 4)],
      ['i32 at byte 4', i32.subarray(1, 4)],
      ['u16 at byte 6', u16.subarray(3, 6)],
      ['u16 at byte 2', new Uint16Array(u16.buffer, 2, 1)],
      ['u8 at byte 3', u8.subarray(3, 7)],
      ['u8 at byte 1', new Uint8Array(u8.buffer, 1, 1)],
    ];
    for (const [name, v] of views) {
      expect(v.byteOffset, name).toBeGreaterThan(0);
      const back = echo(v) as typeof v;
      expect(Object.getPrototypeOf(back).constructor, name).toBe(Object.getPrototypeOf(v).constructor);
      expect(back.length, name).toBe(v.length);
      // Bit for bit: -0 and NaN lanes included.
      expect(new Uint8Array(back.buffer, back.byteOffset, back.byteLength), name)
        .toEqual(new Uint8Array(v.slice().buffer));
    }
    // The same views inside a list and an object, after odd-length strings, so their place in the buffer moves too.
    const nested = { a: 'x', vs: views.map(([, v]) => ['abc', v]) } as unknown as WireValue;
    const back = echo(nested) as { vs: [string, typeof views[number][1]][] };
    views.forEach(([name, v], i) => expect(back.vs[i]![1], name).toEqual(v.slice()));
  });

  it('a long list and a large typed array round-trip', () => {
    const list = Array.from({ length: 20_000 }, (_, i) => (i % 3 ? i : `s${i}`));
    expect(echo(list)).toEqual(list);
    const big = new Float32Array(1 << 20).map((_, i) => i * 0.25);
    expect(echo(big)).toEqual(big);
  });

  it('results are copies: their typed arrays are not views into the module, and later calls leave them alone', () => {
    const a = echo(Float64Array.of(1, 2, 3)) as Float64Array;
    const b = echo({ x: Uint8Array.of(9, 8, 7) }) as { x: Uint8Array };
    core.call('harness.grow', { bytes: 1 << 20 });
    echo(Float64Array.of(4, 5, 6));
    expect(a).toEqual(Float64Array.of(1, 2, 3));
    expect(b.x).toEqual(Uint8Array.of(9, 8, 7));
    expect(a.buffer.byteLength).toBe(24);
    expect(b.x.buffer.byteLength).toBe(3);
  });

  it('refuses a value that is no wire kind, naming where it is, before calling', () => {
    const bad: [WireValue, RegExp][] = [
      [undefined as unknown as WireValue, /undefined/],
      [{ a: { b: Int16Array.of(1) } } as unknown as WireValue, /a\.b.*Int16Array/],
      [new WeakMap() as unknown as WireValue, /WeakMap/],
      [(() => 1) as unknown as WireValue, /function/],
      [Symbol('s') as unknown as WireValue, /symbol/],
      [2n ** 63n, /64 bits/],
      [-(2n ** 63n) - 1n, /64 bits/],
      [new DataView(new ArrayBuffer(4)) as unknown as WireValue, /DataView/],
    ];
    for (const [v, why] of bad) expect(() => echo(v), String(why)).toThrow(why);
    // Too deep (a cycle, for one).
    const deep: WireValue[] = [];
    let at = deep;
    for (let i = 0; i < 200; i++) { const n: WireValue[] = []; at.push(n); at = n; }
    expect(() => echo(deep)).toThrow(/deeper than 128/);
    const cyc: Record<string, WireValue> = {};
    cyc.self = cyc;
    expect(() => echo(cyc)).toThrow(/deeper than 128/);
    // Undefined object properties are left out, as JSON.stringify leaves them out.
    expect(echo({ a: 1, b: undefined } as unknown as WireValue)).toEqual({ a: 1 });
    // The instance is still fine.
    expect(echo([1, 2])).toEqual([1, 2]);
  });

  it('undefined in a list, a Map and a Set cross as what they are, nested and in every place', () => {
    const v: WireValue = [undefined, null, 1, undefined, [undefined], new Map<WireValue | undefined, WireValue | undefined>([['a', undefined], [undefined, 1], [2, new Set([undefined, 'x', 3n])]])];
    const back = echo(v) as unknown[];
    expect(back).toHaveLength(6);
    // In the list, not a hole and not null.
    expect(0 in back && back[0] === undefined && back[1] === null && 3 in back && back[3] === undefined).toBe(true);
    expect((back[4] as unknown[]).length === 1 && (back[4] as unknown[])[0] === undefined).toBe(true);
    const m = back[5] as Map<unknown, unknown>;
    expect(m).toBeInstanceOf(Map);
    expect([...m.keys()]).toEqual(['a', undefined, 2]);
    expect(m.has('a') && m.get('a') === undefined && m.get(undefined) === 1).toBe(true);
    expect(m.get(2)).toBeInstanceOf(Set);
    expect([...(m.get(2) as Set<unknown>)]).toEqual([undefined, 'x', 3n]);
    // A hole is undefined, as everywhere in JavaScript that reads it.
    // eslint-disable-next-line no-sparse-arrays
    expect(echo([1, , 2] as unknown as WireValue)).toEqual([1, undefined, 2]);
    // Order is kept (a Map's and a Set's is the order made), empty ones too, a Map is not a list of pairs or an object.
    expect([...(echo(new Map([[3, 'c'], [1, 'a'], [2, 'b']])) as Map<number, string>)]).toEqual([[3, 'c'], [1, 'a'], [2, 'b']]);
    expect([...(echo(new Set([3, 1, 2])) as Set<number>)]).toEqual([3, 1, 2]);
    expect(echo(new Map())).toEqual(new Map());
    expect(echo(new Set())).toEqual(new Set());
    // Typed arrays inside keep their alignment, and keys may be lists and objects (two of the same content are two keys).
    const deep = new Map<WireValue, WireValue>([[[1], Float64Array.of(1, -0)], [[1], Uint32Array.of(7)], [{ k: 1 }, new Set([Uint8Array.of(1)])]]);
    const d = echo({ x: 'abc', deep }) as { deep: Map<unknown, unknown> };
    expect([...d.deep]).toEqual([...deep]);
    // A property set to undefined inside them is left out, as in any object.
    expect(Object.keys((echo([{ a: undefined, b: 1 } as unknown as WireValue]) as object[])[0]!)).toEqual(['b']);
  });

  it('refuses what is not a wire kind inside a Map or a Set, naming where, and a cycle through one', () => {
    expect(() => echo(new Map([['k', new Date(0)]]) as unknown as WireValue)).toThrow(/args<0> is a Date/);
    expect(() => echo(new Map([[() => 1, 1]]) as unknown as WireValue)).toThrow(/args<key 0> is a function/);
    expect(() => echo({ s: new Set([1, Symbol('q')]) } as unknown as WireValue)).toThrow(/args\.s<1> is a symbol/);
    const cyc = new Map<string, unknown>();
    cyc.set('self', cyc);
    expect(() => echo(cyc as unknown as WireValue)).toThrow(/deeper than 128/);
    class Odd extends Map {}
    expect(() => echo(new Odd() as unknown as WireValue)).toThrow(/Odd/);
  });

  it('refuses a result a JavaScript Map or Set cannot hold: a key twice, a -0, or undefined at the top', () => {
    // The bytes of a result, read as the loader reads them (tags: rust/src/wire.rs).
    const readBytes = (...b: number[]): unknown => { const u = Uint8Array.from(b); return read(0, u, new DataView(u.buffer)).value; };
    const T = 2, N = 0, UNDEF = 14, MAP = 15, SET = 16, NUM = 3;
    expect(readBytes(MAP, 1, 0, 0, 0, T, N)).toEqual(new Map([[true, null]]));
    expect(() => readBytes(MAP, 2, 0, 0, 0, T, N, T, N)).toThrow(/a Map with a key twice/);
    expect(() => readBytes(SET, 2, 0, 0, 0, UNDEF, UNDEF)).toThrow(/a Set with a value twice/);
    const negZero = [NUM, 0, 0, 0, 0, 0, 0, 0, 0x80];
    expect(() => readBytes(MAP, 1, 0, 0, 0, ...negZero, N)).toThrow(/-0/);
    expect(() => readBytes(SET, 1, 0, 0, 0, ...negZero)).toThrow(/-0/);
    expect(() => readBytes(UNDEF)).toThrow(/undefined/);
    // As an object's value: Rust leaves such a property out, so one here is a bug.
    expect(() => readBytes(12, 1, 0, 0, 0, 1, 0, 0, 0, 0x61, UNDEF)).toThrow(/undefined/);
  });

  it("refuses a key whose length reaches 2^31, the bit that marks a key's UTF-16 units", () => {
    // No engine makes a string that long (V8's longest is 2^29 - 24 units), so the check is held on the lengths.
    expect(MAX_KEY_LENGTH).toBe(2 ** 31 - 1);
    expect(() => checkKeyLength(2 ** 31 - 1, 'args.k')).not.toThrow();
    expect(() => checkKeyLength(2 ** 31, 'args.k')).toThrow(RangeError);
    expect(() => checkKeyLength(2 ** 32 + 5, 'args.k')).toThrow(/args\.k: a key of 4294967301 bytes or units/);
  });

  it('every JavaScript string crosses unchanged: lone surrogates as values and keys, a reversed pair, a valid pair', () => {
    const strs = ['\ufeffBOM first', '\ufeff', '\ufeff\ud800', '\ud800', 'a\ud800', '\udc00', 'x\udc00y', '\udc00\ud800', '\ud83d\ude80', 'a\ud83d\ude80b\ud800', '\ud800\ud800\udc00', ''];
    const sameUnits = (a: string, b: string): boolean => a.length === b.length && [...Array(a.length).keys()].every((i) => a.charCodeAt(i) === b.charCodeAt(i));
    for (const s of strs) {
      const back = echo(s) as string;
      expect(sameUnits(back, s), JSON.stringify(s)).toBe(true);
      const o = echo({ [s]: s, plain: 1 }) as Record<string, string>;
      expect(Object.keys(o).length).toBe(2);
      expect(Object.keys(o).some((k) => sameUnits(k, s)), JSON.stringify(s)).toBe(true);
      expect(sameUnits(o[s]!, s), JSON.stringify(s)).toBe(true);
    }
    // Inside a list, after and before other kinds (wtf16 units need no alignment), and a long one.
    const long = 'é\ud800🚀'.repeat(5000);
    const back = echo(['a', '\udfff', Float64Array.of(1), long, 'b']) as WireValue[];
    expect(back[0]).toBe('a');
    expect(sameUnits(back[1] as string, '\udfff')).toBe(true);
    expect(back[2]).toEqual(Float64Array.of(1));
    expect(sameUnits(back[3] as string, long)).toBe(true);
    expect(back[4]).toBe('b');
  });

  it('a value that changes as it is written (a getter) writes nothing past its buffer and ends the instance', () => {
    let reads = 0;
    const tricky = { get v(): WireValue { reads++; return reads === 1 ? 1 : new Float64Array(1000); } };
    // writeBounded on its own: nothing outside the size given changes.
    // Room past the value for an unbounded write to land in, so one would show.
    const buffer = new ArrayBuffer(1 << 16);
    new Uint8Array(buffer).fill(0xaa);
    const m = measure(tricky as unknown as WireValue, 0);
    expect(writeBounded(tricky as unknown as WireValue, m, buffer, 8, m.end)).toBe(false);
    const bytes = new Uint8Array(buffer);
    expect(bytes.subarray(0, 8).every((b) => b === 0xaa)).toBe(true);
    expect(bytes.subarray(8 + m.end).every((b) => b === 0xaa)).toBe(true);
    // A value that keeps its size writes all of it.
    const fine = { a: 'x\ud800', b: Float64Array.of(2) };
    const mf = measure(fine, 0);
    expect(writeBounded(fine, mf, buffer, 8, mf.end)).toBe(true);
    // Through a call: the instance is done with, and a new one works.
    reads = 0;
    const c = loadCoreSync({ harness: true });
    expect(() => c.call('harness.echo', tricky as unknown as WireValue)).toThrow(/changed while it was written/);
    expect(() => c.call('harness.echo', 1)).toThrow(/failed earlier/);
    expect(loadCoreSync({ harness: true }).call('harness.echo', 1)).toBe(1);
  });

  it('an unknown op is refused by name', () => {
    expect(() => core.call('nope.never', null)).toThrow(/nope\.never/);
    expect(echo('still fine')).toBe('still fine');
  });
});

describe('errors', () => {
  it('an error op throws SohError with the message and suggest', () => {
    const suggest = { op: 'addPlates', path: ['opts', 'width'], value: 2.5 };
    let caught: unknown;
    try { core.call('harness.fail', { message: 'The plate is too wide: 3 ft. Try 2.5 ft.', suggest }); } catch (e) { caught = e; }
    expect(caught).toBeInstanceOf(SohError);
    expect((caught as SohError).message).toBe('The plate is too wide: 3 ft. Try 2.5 ft.');
    expect((caught as SohError).suggest).toEqual(suggest);
    expect((caught as SohError).name).toBe('SohError');
    // Without a suggest, none.
    try { core.call('harness.fail', { message: 'No.' }); } catch (e) { caught = e; }
    expect(caught).toBeInstanceOf(SohError);
    expect((caught as SohError).message).toBe('No.');
    expect((caught as SohError).suggest).toBeUndefined();
    // Another kind (a fault of the call, not a refusal) is a plain Error with that name, not a SohError.
    try { core.call('harness.fail', { message: 'bad args', kind: 'ArgError' }); } catch (e) { caught = e; }
    expect(caught).toBeInstanceOf(Error);
    expect(caught).not.toBeInstanceOf(SohError);
    expect((caught as Error).name).toBe('ArgError');
    expect((caught as Error).message).toMatch(/harness\.fail: bad args/);
    // The instance goes on.
    expect(echo(1)).toBe(1);
  });

  it('a trap ends the instance with the panic\'s words, and a new instance works', () => {
    const c = loadCoreSync({ harness: true });
    expect(() => c.call('harness.trap', 'the reason given')).toThrow(/harness\.trap.*the reason given/s);
    expect(() => c.call('harness.echo', 1)).toThrow(/failed earlier/);
    expect(() => c.ported()).toThrow(/failed earlier/);
    expect(loadCoreSync({ harness: true }).call('harness.echo', 1)).toBe(1);
  });

  it('the module\'s zstd import is zstd-wasm\'s compressed size', async () => {
    const data = new TextEncoder().encode('Drydock '.repeat(5000) + 'and the rest');
    for (const level of [3, 19]) {
      expect(core.call('harness.zstdSize', { bytes: data, level })).toBe(zstdCompress(data, level).length);
    }
    const a = await loadCore({ harness: true });
    expect(a.call('harness.zstdSize', { bytes: data, level: 3 })).toBe(zstdCompress(data, 3).length);
  });

  it('the module\'s zlib import is zlib-wasm\'s compressed size, and null when it fails', () => {
    const data = new TextEncoder().encode('Drydock '.repeat(5000) + 'and the rest');
    for (const level of [6, 9]) expect(core.call('harness.zlibSize', { bytes: data, level })).toBe(zlibCompress(data, level).length);
    // zlib-wasm refuses level 10 with a throw: null here, and the instance goes on.
    expect(core.call('harness.zlibSize', { bytes: data, level: 10 })).toBe(null);
    expect(core.call('harness.zlibSize', { bytes: data, level: 6 })).toBe(zlibCompress(data, 6).length);
  });
});
