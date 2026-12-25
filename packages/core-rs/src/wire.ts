// SPDX-License-Identifier: MIT
// The wire format (rust/src/wire.rs has the table): values to and from the module's memory. Values are written
// straight into the module's memory and read straight out of it, through the views the loader gives, which it re-makes
// after any call that can grow memory. Typed arrays read out are copies, never views into the module.

/** A value that crosses the boundary. */
export type WireValue =
  | null
  | boolean
  | number
  | string
  | bigint
  | Uint8Array
  | Float32Array
  | Float64Array
  | Uint16Array
  | Uint32Array
  | Int32Array
  | readonly WireItem[]
  | ReadonlyMap<WireItem, WireItem>
  | ReadonlySet<WireItem>
  | { readonly [k: string]: WireValue }
  | Handled;
/** What a list, a Map or a Set holds: undefined too, which is a value there (an object's undefined property is left out). */
export type WireItem = WireValue | undefined;

/** Something a module's instance keeps, as it crosses (rust/src/handles.rs): its kind, its number, and its `Rev` (0 for a state or a document). */
export interface Handle {
  readonly kind: HandleKind;
  readonly n: number;
  readonly rev: number;
}
/** The kinds, by the byte each has on the wire. */
export const HANDLE_KINDS = ['design', 'state', 'doc', 'companion'] as const;
export type HandleKind = (typeof HANDLE_KINDS)[number];
/** The property that makes an object stand for a handle: it crosses as that, and none of its fields are read. It isn't enumerable, so a copy (a spread, a structured clone) is a plain value and crosses whole. */
export const HANDLE: unique symbol = Symbol('drydock handle');
export interface Handled { readonly [HANDLE]: Handle }
/** An object for a handle and nothing else. */
export const bare = (h: Handle): Handled => Object.defineProperty({}, HANDLE, { value: h }) as unknown as Handled;
/** What a handle in a result is read as: `bare`, until the api gives its own (api/core.ts). Called while the result is read, so it must not call the module. */
let made: (h: Handle) => Handled = bare;
export const readHandlesAs = (f: (h: Handle) => Handled): void => void (made = f);
/** The handle an object stands for, or undefined. */
export const handleOf = (v: object): Handle | undefined => (v as Partial<Handled>)[HANDLE];

/** How deep lists and objects may nest (rust/src/wire.rs, MAX_DEPTH). */
export const MAX_DEPTH = 128;

const NULL = 0, FALSE = 1, TRUE = 2, NUM = 3, BIG = 4, STR = 5, BYTES = 6, F32S = 7, F64S = 8, U16S = 9, U32S = 10, LIST = 11, OBJ = 12, WTF16 = 13, UNDEF = 14, MAP = 15, SET = 16, I32S = 17, HANDLED = 18;
/** The top bit of a key's length: the key is UTF-16 units, not UTF-8 (a key with a lone surrogate). */
const KEY_UNITS = 0x8000_0000;
/** The longest key the wire carries, in UTF-8 bytes or UTF-16 units: its length shares 32 bits with KEY_UNITS. */
export const MAX_KEY_LENGTH = KEY_UNITS - 1;

/** Throws a RangeError for a key past MAX_KEY_LENGTH, whose length would set KEY_UNITS and be read as another key. */
export function checkKeyLength(n: number, path: string): void {
  if (n > MAX_KEY_LENGTH) throw new RangeError(`${path}: a key of ${n} bytes or units is past the wire's ${MAX_KEY_LENGTH}`);
}
const I64_MIN = -(2n ** 63n), I64_MAX = 2n ** 63n - 1n;

const encoder = new TextEncoder();
// ignoreBOM: a string that starts with U+FEFF keeps it (the default drops it).
const decoder = new TextDecoder('utf-8', { fatal: true, ignoreBOM: true });
/** The next multiple of 8. Never `(at + 7) & ~7`: that is negative from 2^31 on, and a result may lie past 2 GiB. */
const align8 = (at: number): number => at + (-at & 7);

/** A string with a lone surrogate, which UTF-8 can't hold: the wire carries it as its UTF-16 units. */
const LONE = /[\ud800-\udbff](?![\udc00-\udfff])|(?<![\ud800-\udbff])[\udc00-\udfff]/;
const wellFormed = (s: string): boolean =>
  (s as { isWellFormed?: () => boolean }).isWellFormed?.() ?? !LONE.test(s);

/** Where a value sits in the argument, for an error: args, args[2], args.parts[0].id. Its text is made only for one. */
interface Place {
  readonly up: Place | null;
  /** The owner's key or index; or, in a Map or a Set, the entry in words. */
  readonly k: string | number | { readonly entry: string };
}
const at = (up: Place, k: string | number): Place => ({ up, k });
const pathOf = (p: Place): string =>
  (p.up ? pathOf(p.up) : '') + (typeof p.k === 'object' ? p.k.entry : typeof p.k === 'number' ? `[${p.k}]` : !p.up ? p.k : /^[A-Za-z_$][\w$]*$/.test(p.k) ? `.${p.k}` : `[${JSON.stringify(p.k)}]`);

/** The UTF-8 of the keys met so far: an object's keys come again and again. Null for one with a lone surrogate. */
const keyBytes = new Map<string, Uint8Array | null>();
/** A key's UTF-8, or null when it has a lone surrogate; kept for the short ones. */
function utf8Key(k: string): Uint8Array | null {
  const known = keyBytes.get(k);
  if (known !== undefined) return known;
  const b = wellFormed(k) ? encoder.encode(k) : null;
  if (k.length <= 40 && keyBytes.size < 4096) keyBytes.set(k, b);
  return b;
}

/** Whether `v` is a plain Map or Set (a subclass may hold more than its entries, so the wire refuses one). */
const isMap = (v: object): v is ReadonlyMap<WireItem, WireItem> => Object.getPrototypeOf(v) === Map.prototype;
const isSet = (v: object): v is ReadonlySet<WireItem> => Object.getPrototypeOf(v) === Set.prototype;

function what(v: unknown): string {
  if (v === undefined) return 'undefined';
  if (typeof v === 'function') return 'a function';
  if (typeof v === 'symbol') return 'a symbol';
  const name = (v as object).constructor?.name;
  return name ? `${/^[AEIOU]/.test(name) ? 'an' : 'a'} ${name}` : 'an object with no prototype of Object';
}

/** The kind tag of a typed array the wire carries, or 0. */
function arrayTag(v: ArrayBufferView): number {
  if (v instanceof Float32Array) return F32S;
  if (v instanceof Float64Array) return F64S;
  if (v instanceof Uint16Array) return U16S;
  if (v instanceof Uint32Array) return U32S;
  if (v instanceof Int32Array) return I32S;
  if (v instanceof Uint8Array) return BYTES;
  return 0;
}

/**
 * A value measured for writing: its size from offset `start`, and each string and key in the order the writer meets
 * them: its UTF-8, or the string itself when it has a lone surrogate (written as UTF-16 units), so each is encoded
 * once. Throws a TypeError naming where a value is no wire kind.
 */
export interface Measured {
  readonly end: number;
  readonly strings: (Uint8Array | string)[];
}

export function measure(v: WireValue, start: number): Measured {
  const strings: (Uint8Array | string)[] = [];
  const str = (s: string): number => {
    if (!wellFormed(s)) {
      strings.push(s);
      return 4 + 2 * s.length;
    }
    const b = encoder.encode(s);
    strings.push(b);
    return 4 + b.length;
  };
  const size = (x: unknown, pos: number, path: Place, depth: number): number => {
    pos += 1;
    switch (typeof x) {
      case 'undefined':
      case 'boolean':
        return pos;
      case 'number':
        return pos + 8;
      case 'bigint':
        if (x < I64_MIN || x > I64_MAX) throw new RangeError(`${pathOf(path)} is a bigint past 64 bits, which the wire can't carry`);
        return pos + 8;
      case 'string':
        return pos + str(x);
      case 'object': {
        if (x === null) return pos;
        if (ArrayBuffer.isView(x)) {
          const tag = arrayTag(x);
          if (!tag) throw new TypeError(`${pathOf(path)} is ${what(x)}, which the wire doesn't carry`);
          return align8(pos + 4) + x.byteLength;
        }
        if (handleOf(x)) return pos + 17;
        if (depth >= MAX_DEPTH) throw new TypeError(`${pathOf(path)}: lists and objects nest deeper than ${MAX_DEPTH} (a cycle?)`);
        if (Array.isArray(x)) {
          pos += 4;
          for (let i = 0; i < x.length; i++) pos = size(x[i], pos, at(path, i), depth + 1);
          return pos;
        }
        if (isMap(x) || isSet(x)) {
          pos += 4;
          let i = 0;
          for (const [k, y] of x.entries()) {
            if (isMap(x)) pos = size(k, pos, { up: path, k: { entry: `<key ${i}>` } }, depth + 1);
            pos = size(y, pos, { up: path, k: { entry: `<${i++}>` } }, depth + 1);
          }
          return pos;
        }
        const proto = Object.getPrototypeOf(x);
        if (proto !== Object.prototype && proto !== null) throw new TypeError(`${pathOf(path)} is ${what(x)}, which the wire doesn't carry`);
        pos += 4;
        for (const k of Object.keys(x)) {
          const y: unknown = (x as Record<string, unknown>)[k];
          // As JSON.stringify does, a property set to undefined is left out.
          if (y === undefined) continue;
          // A key's length field: its UTF-8 bytes, or its UTF-16 units (one with a lone surrogate).
          const b = utf8Key(k);
          const n = b ? b.length : k.length;
          const place = at(path, k);
          if (n > MAX_KEY_LENGTH) checkKeyLength(n, pathOf(place));
          strings.push(b ?? k);
          pos += 4 + (b ? n : 2 * n);
          pos = size(y, pos, place, depth + 1);
        }
        return pos;
      }
      default:
        throw new TypeError(`${pathOf(path)} is ${what(x)}, which the wire doesn't carry`);
    }
  };
  if ((v as unknown) === undefined) throw new TypeError('args is undefined, which the wire doesn\'t carry');
  return { end: size(v, start, { up: null, k: 'args' }, 0), strings };
}

/**
 * Writes a measured value at `start` of the views (whose offset 0 is a multiple of 8 in the module's memory); returns
 * its end. `writeBounded` is the way to call it: a value that changed since it was measured (a getter) can't then
 * write past its buffer.
 */
export function write(v: WireValue, start: number, m: Measured, u8: Uint8Array, dv: DataView): number {
  let si = 0;
  /** The next string or key: its length (with KEY_UNITS for a key's units), then its bytes or units. */
  const putStr = (pos: number, key: boolean): number => {
    const b = m.strings[si++]!;
    if (typeof b === 'string') {
      dv.setUint32(pos, key ? (b.length | KEY_UNITS) >>> 0 : b.length, true);
      for (let i = 0; i < b.length; i++) dv.setUint16(pos + 4 + 2 * i, b.charCodeAt(i), true);
      return pos + 4 + 2 * b.length;
    }
    dv.setUint32(pos, b.length, true);
    u8.set(b, pos + 4);
    return pos + 4 + b.length;
  };
  const put = (x: WireItem, pos: number): number => {
    switch (typeof x) {
      case 'undefined':
        u8[pos] = UNDEF;
        return pos + 1;
      case 'boolean':
        u8[pos] = x ? TRUE : FALSE;
        return pos + 1;
      case 'number':
        u8[pos] = NUM;
        // One NaN, whose bits JavaScript can't see: the engine may give it any.
        dv.setFloat64(pos + 1, x === x ? x : NaN, true);
        return pos + 9;
      case 'bigint':
        u8[pos] = BIG;
        dv.setBigInt64(pos + 1, x, true);
        return pos + 9;
      case 'string':
        u8[pos] = typeof m.strings[si] === 'string' ? WTF16 : STR;
        return putStr(pos + 1, false);
      default: {
        if (x === null) {
          u8[pos] = NULL;
          return pos + 1;
        }
        if (ArrayBuffer.isView(x)) {
          const tag = arrayTag(x);
          u8[pos] = tag;
          const n = (x as Uint8Array).length;
          dv.setUint32(pos + 1, n, true);
          const data = align8(pos + 5);
          u8.fill(0, pos + 5, data);
          u8.set(new Uint8Array(x.buffer, x.byteOffset, x.byteLength), data);
          return data + x.byteLength;
        }
        const h = handleOf(x);
        if (h) {
          u8[pos] = HANDLED;
          u8[pos + 1] = HANDLE_KINDS.indexOf(h.kind);
          dv.setFloat64(pos + 2, h.n, true);
          dv.setFloat64(pos + 10, h.rev, true);
          return pos + 18;
        }
        if (Array.isArray(x)) {
          u8[pos] = LIST;
          dv.setUint32(pos + 1, x.length, true);
          let p = pos + 5;
          // By index, as it was measured (a hole is undefined).
          for (let i = 0; i < x.length; i++) p = put((x as readonly WireItem[])[i], p);
          return p;
        }
        if (isMap(x) || isSet(x)) {
          u8[pos] = isMap(x) ? MAP : SET;
          dv.setUint32(pos + 1, x.size, true);
          let p = pos + 5;
          for (const [k, y] of x.entries()) {
            if (isMap(x)) p = put(k, p);
            p = put(y, p);
          }
          return p;
        }
        const o = x as Record<string, WireValue | undefined>;
        const keys = Object.keys(o).filter((k) => o[k] !== undefined);
        u8[pos] = OBJ;
        dv.setUint32(pos + 1, keys.length, true);
        let p = pos + 5;
        for (const k of keys) {
          p = putStr(p, true);
          p = put(o[k]!, p);
        }
        return p;
      }
    }
  };
  return put(v, start);
}

/**
 * Writes a measured value into the `size` bytes at `start` of the module's memory, through views that end there, and
 * says whether it took exactly those bytes. A value that changed after it was measured (a getter that gives a longer
 * one) writes no byte past them: a typed array's set throws a RangeError there, which is caught as a mismatch.
 */
export function writeBounded(v: WireValue, m: Measured, buffer: ArrayBuffer, start: number, size: number): boolean {
  const u8 = new Uint8Array(buffer, start, size);
  const dv = new DataView(buffer, start, size);
  try {
    return write(v, 0, m, u8, dv) === size;
  } catch (err) {
    if (err instanceof RangeError || err instanceof TypeError) return false;
    throw err;
  }
}

/** A value as its wire bytes, in a buffer of its own (the place 0 of the format). Two values with the same bytes are the same value. */
export function encode(v: WireValue): Uint8Array<ArrayBuffer> {
  const m = measure(v, 0);
  const buffer = new ArrayBuffer(m.end);
  if (!writeBounded(v, m, buffer, 0, m.end)) throw new TypeError('the value changed while it was written (a getter that gives another value each time?)');
  return new Uint8Array(buffer);
}

/** UTF-16 units read one by one (they need no alignment), as a string. */
function unitsAt(dv: DataView, pos: number, n: number): string {
  let s = '';
  const chunk: number[] = [];
  for (let i = 0; i < n; i++) {
    chunk.push(dv.getUint16(pos + 2 * i, true));
    if (chunk.length === 4096) {
      s += String.fromCharCode(...chunk);
      chunk.length = 0;
    }
  }
  return s + String.fromCharCode(...chunk);
}

/** Reads the value at `start` in the module's memory; returns it and its end. */
export function read(start: number, u8: Uint8Array, dv: DataView): { value: WireValue; end: number } {
  const buf = u8.buffer as ArrayBuffer;
  let pos = start;
  const getStr = (): string => {
    const n = dv.getUint32(pos, true);
    pos += 4 + n;
    // A short text of ASCII alone (most are an object's keys) needs no decoder, whose call costs more than the text.
    if (n <= 24) {
      let s = '';
      let i = pos - n;
      for (; i < pos && u8[i]! < 0x80; i++) s += String.fromCharCode(u8[i]!);
      if (i === pos) return s;
    }
    return decoder.decode(u8.subarray(pos - n, pos));
  };
  const getUnits = (n: number): string => {
    const s = unitsAt(dv, pos + 4, n);
    pos += 4 + 2 * n;
    return s;
  };
  const getKey = (): string => {
    const n = dv.getUint32(pos, true);
    return n & KEY_UNITS ? getUnits((n & ~KEY_UNITS) >>> 0) : getStr();
  };
  const array = (size: number): { data: number; n: number } => {
    const n = dv.getUint32(pos, true);
    const data = align8(pos + 4);
    pos = data + n * size;
    return { data, n };
  };
  /** A key of a Map or a value of a Set, which JavaScript never holds as -0 (it keeps 0). */
  const getUnique = (): WireItem => {
    const k = get();
    if (Object.is(k, -0)) throw new Error("core-rs: the module's result has a -0 as a Map's key or a Set's value, which JavaScript can't hold");
    return k;
  };
  const get = (): WireItem => {
    const tag = u8[pos++];
    switch (tag) {
      case UNDEF: return undefined;
      case NULL: return null;
      case FALSE: return false;
      case TRUE: return true;
      case NUM: { const x = dv.getFloat64(pos, true); pos += 8; return x; }
      case BIG: { const x = dv.getBigInt64(pos, true); pos += 8; return x; }
      case STR: return getStr();
      case WTF16: return getUnits(dv.getUint32(pos, true));
      // slice() copies out of the module's memory.
      case BYTES: { const { data, n } = array(1); return u8.slice(data, data + n); }
      case F32S: { const { data, n } = array(4); return new Float32Array(buf, data, n).slice(); }
      case F64S: { const { data, n } = array(8); return new Float64Array(buf, data, n).slice(); }
      case U16S: { const { data, n } = array(2); return new Uint16Array(buf, data, n).slice(); }
      case U32S: { const { data, n } = array(4); return new Uint32Array(buf, data, n).slice(); }
      case I32S: { const { data, n } = array(4); return new Int32Array(buf, data, n).slice(); }
      case LIST: {
        const n = dv.getUint32(pos, true);
        pos += 4;
        const l: WireItem[] = new Array(n);
        for (let i = 0; i < n; i++) l[i] = get();
        return l;
      }
      case MAP: {
        const n = dv.getUint32(pos, true);
        pos += 4;
        const m = new Map<WireItem, WireItem>();
        for (let i = 0; i < n; i++) {
          const k = getUnique();
          m.set(k, get());
          if (m.size !== i + 1) throw new Error("core-rs: the module's result has a Map with a key twice");
        }
        return m;
      }
      case SET: {
        const n = dv.getUint32(pos, true);
        pos += 4;
        const s = new Set<WireItem>();
        for (let i = 0; i < n; i++) {
          s.add(getUnique());
          if (s.size !== i + 1) throw new Error("core-rs: the module's result has a Set with a value twice");
        }
        return s;
      }
      case OBJ: {
        const n = dv.getUint32(pos, true);
        pos += 4;
        const o: Record<string, WireValue> = {};
        for (let i = 0; i < n; i++) {
          const k = getKey();
          const v = get();
          if (v === undefined) throw new Error(`core-rs: the module's result has undefined as the property ${JSON.stringify(k)} (it leaves such a property out)`);
          // An own property even for a key named __proto__ (an assignment would set the prototype instead).
          if (k === '__proto__') Object.defineProperty(o, k, { value: v, enumerable: true, writable: true, configurable: true });
          else o[k] = v;
        }
        return o;
      }
      case HANDLED: {
        const kind = HANDLE_KINDS[u8[pos]!];
        if (!kind) throw new Error(`core-rs: the module's result has a handle of the unknown kind ${u8[pos]}`);
        const h = { kind, n: dv.getFloat64(pos + 1, true), rev: dv.getFloat64(pos + 9, true) };
        pos += 17;
        return made(h);
      }
      default:
        throw new Error(`core-rs: the module's result has an unknown tag ${tag} at ${pos - 1}`);
    }
  };
  const value = get();
  if (value === undefined) throw new Error("core-rs: the module's result is undefined (an op with no result gives null)");
  return { value, end: pos };
}
