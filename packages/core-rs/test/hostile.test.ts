// SPDX-License-Identifier: MIT
// Files made to harm the module that reads them: lengths that lie, small ones that inflate to a gigabyte, content that
// takes many times its own size once read, and a memory with no room left. Whatever a file holds, the module opens it or
// refuses it in words, takes memory for what is there and not for what is stated, gives it back, and goes on working.
// Run on the wasm module, as only there an address has 32 bits: a build for this machine hides every one of these faults.
// SOH_HARNESS_WASM names another build of the harness module to test, as in memory.test.ts.
import { randomBytes } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { constants, deflateSync } from 'node:zlib';
import { beforeAll, describe, expect, it } from 'vitest';
import { loadCoreFromBytes, loadCoreSync, type CoreInstance } from '../src/index';

const MIB = 1 << 20;
const other = process.env.SOH_HARNESS_WASM;
const fresh = (): CoreInstance => (other ? loadCoreFromBytes(new Uint8Array(readFileSync(other))) : loadCoreSync({ harness: true }));

type Bytes = Uint8Array | readonly number[];
const cat = (...a: Bytes[]): Uint8Array => new Uint8Array(Buffer.concat(a.map((x) => Buffer.from(x as Uint8Array))));
const be = (n: number): number[] => [n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255];
const zeros = (n: number): Uint8Array => new Uint8Array(n);
const repeat = (unit: Uint8Array, n: number): Uint8Array => new Uint8Array(Buffer.alloc(unit.length * n, unit));

/** A .SoH file around these bytes (rust/src/format/container.rs `crypt`). */
function wrap(body: Uint8Array, version = 2): Uint8Array<ArrayBuffer> {
  const out = new Uint8Array(cat([0x24, version], be(4 + body.length), be(body.length), body));
  for (let i = 6, s = 4; i < out.length; i++, s = (s + version) & 255) out[i]! ^= s;
  return out;
}
/** One with this stated length and zlib stream. */
const file = (stated: number, stream: Uint8Array): Uint8Array<ArrayBuffer> => wrap(cat(be(stated), stream));
const packed = (payload: Uint8Array): Uint8Array<ArrayBuffer> => file(payload.length, deflateSync(payload, { level: 1 }));

/** A zlib stream of `start` and then `mib` MiB of zeros, a thousandth of that long, with its checksum changed by `wrong`. */
function bomb(start: Uint8Array, mib: number, wrong = 0): Uint8Array {
  const part = (b: Uint8Array): Uint8Array => deflateSync(b, { finishFlush: constants.Z_SYNC_FLUSH }).subarray(2);
  let [a, b] = [1, 0];
  for (const x of start) { a = (a + x) % 65521; b = (b + a) % 65521; }
  b = (b + (mib * MIB % 65521) * a) % 65521;
  return cat([0x78, 0x9c], part(start), repeat(part(zeros(MIB)), mib), [3, 0], be(((b << 16) | a) ^ wrong));
}

/** A spacecraft's payload up to its parts: version 6, a final header of version 4 with 15 empty slots. */
const head = (parts: number): Uint8Array =>
  cat([1], be(1), be(0xffffffff), be(1), be(0xffffffff), [0x41, 15], repeat(Uint8Array.of(0, 0, 0, 0, 0, 0, 255, 255, 255, 255), 15), be(0), be(0xffffffff), [0x60], be(1), [0, 0xc0], zeros(11), [parts >> 8, parts & 255]);
const TAIL = 52;
const design = (parts: number, body: Uint8Array): Uint8Array => cat(head(parts), body, zeros(TAIL));
/** Lift parts of 255 states each, every one this face list. */
const lifts = (n: number, faces: Bytes): Uint8Array => repeat(cat([0, 1, 9, 0x10, 0, 255], repeat(cat([1], faces), 255), be(0xffffffff), [0]), n);

/** What loading the file gives: 'opens', or the refusal's words. A trap throws. */
function load(core: CoreInstance, bytes: Uint8Array<ArrayBuffer>): string {
  try {
    core.call('format.close', core.call('format.load', { bytes }));
    return 'opens';
  } catch (e) {
    // The loader's own words when there is no room for the file's bytes: no trap, as the next call shows.
    if ((e as Error).name !== 'SohError' && !(e as Error).message.includes("memory can't grow for")) throw e;
    return (e as Error).message;
  }
}

const NO_ROOM = 'this file needs more memory than Drydock can give it';

describe('a hostile file', () => {
  let core: CoreInstance;
  let live: number;
  const good = packed(design(0, zeros(0)));
  beforeAll(() => {
    core = fresh();
    expect(load(core, good)).toBe('opens');
    live = core.liveBytes();
  });
  /** The file's answer on the one instance, which after it is as it was, with no more memory than this. */
  function answers(bytes: Uint8Array<ArrayBuffer>, words: string | RegExp, mib: number): void {
    const said = load(core, bytes);
    if (typeof words === 'string') expect(said).toBe(words);
    else expect(said).toMatch(words);
    expect(core.liveBytes()).toBe(live);
    expect(core.memoryBytes() / MIB).toBeLessThanOrEqual(mib);
    expect(load(core, good)).toBe('opens');
  }

  it('a stated length that lies takes no memory, whatever it is', () => {
    // Long enough that the stream could give each of these lengths: 3 MB that hold 3 MB.
    const payload = design(0, new Uint8Array(randomBytes(3 * MIB)));
    const z = deflateSync(payload);
    for (const stated of [0x8000_0000, 0xffff_ffff, 0x7fff_ffe7]) answers(file(stated, z), `corrupt compressed data: the stated length ${stated} is more than the game takes`, 200);
    for (const stated of [0x7fff_ffe6, 0x7fff_ffff - 64 * MIB, 0x4000_0000, 32 * MIB + 1, 32 * MIB, 1, 0]) answers(file(stated, z), 'opens', 200);
  });

  it('a small file that inflates to a gigabyte is refused at its first bytes', () => {
    for (const stated of [1, 1200 * MIB, 0x7fff_ffe6]) answers(file(stated, bomb(zeros(0), 1200)), /^unknown design type 0/, 200);
    // One that no memory holds, and that starts as a design.
    answers(file(0x7fff_ffe6, bomb(head(0), 3900)), NO_ROOM, 200);
    // Broken at its end: refused with nothing of it kept.
    answers(file(1200 * MIB, bomb(head(0), 1200, 1)), /checksum mismatch/, 200);
    answers(file(1200 * MIB, bomb(head(0), 1200).subarray(0, -20)), 'corrupt compressed data', 200);
  });

  it('a length inside the payload that lies takes no memory', () => {
    const rest = new Uint8Array(randomBytes(3 * MIB));
    const cut = /ends early|runs past the end/;
    answers(packed(cat([1], be(1), be(0xffff_fffe), rest)), cut, 200); // a name
    answers(packed(cat(head(0).subarray(0, 21), be(1), [0x89, 0x50, 0x4e, 0x47, 13, 10, 26, 10], be(0xffff_fff0), [73, 68, 65, 84], rest)), cut, 200); // a picture
    answers(packed(cat(head(0xffff), [0, 1, 1, 0x10], be(0xffff_ffff), [1, 0], zeros(3 * MIB))), /face type 0|ends early/, 200); // faces
    for (const n of [[0xffff_ffff, 0], [0, 0xffff_ffff]]) answers(packed(cat(head(1), [0, 1, 1, 0x10], be(1), [3, 0], be(n[0]!), be(n[1]!), zeros(3 * MIB))), cut, 200); // edges, triangles
  });

  it('content that takes many times its own size is refused before it fills the memory', () => {
    // Empty face lists: 5 bytes each in the file, some 400 in memory.
    answers(packed(design(20000, lifts(20000, be(0)))), new RegExp(NO_ROOM), 400);
    // And a few of them open.
    answers(packed(design(300, lifts(300, be(0)))), 'opens', 400);
    // Faces of no triangle, each with an attribute block of its own.
    const n = 6e6;
    const faces = Buffer.alloc(14 * n);
    for (let i = 0; i < n; i++) { faces[14 * i] = 3; faces[14 * i + 1] = 4; faces.writeUInt32BE(i, 14 * i + 2); }
    answers(packed(design(1, cat([0, 1, 1, 0x10], be(n), faces))), new RegExp(NO_ROOM), 700);
    // An old plan's empty room names are read over, not kept.
    const names = 10e6;
    answers(packed(design(1, cat([0, 1, 94, 0x10, 0], zeros(6 * 57), [1], be(0), zeros(24), be(0), be(names), zeros(4 * names), be(0)))), 'opens', 700);
  }, 60_000);
});

describe('a memory with no room left', () => {
  /** An instance with about this many MiB left of its 4 GiB. */
  function filled(left: number): CoreInstance {
    const core = fresh();
    // In small blocks, as a large one leaves room before it that it didn't fit in.
    core.call('harness.take', { bytes: MIB, times: 4096 - left });
    expect(core.liveBytes()).toBeGreaterThan((4096 - left - 1) * MIB);
    return core;
  }

  it('a design that no longer fits is refused in words, and a small one still opens and saves', () => {
    const corner = zeros(57);
    const triangles = 100_000;
    const payload = design(1, cat([0, 1, 1, 0x10], be(triangles), repeat(cat([1, 0], corner, corner, corner), triangles)));
    const small = packed(design(0, zeros(0)));
    const seen = new Set<string>();
    // 17 MB of payload and 16 MB of design, against less and less room: the file itself, the payload, the design.
    for (const left of [90, 38, 14]) {
      const core = filled(left);
      const live = core.liveBytes();
      for (const bytes of [packed(payload), wrap(payload, 1)]) {
        const said = load(core, bytes);
        expect(said).toMatch(new RegExp(`^opens$|${NO_ROOM}$|memory can't grow for`));
        seen.add(said);
        expect(core.liveBytes() - live).toBeLessThan(4096);
      }
      const h = core.call('format.load', { bytes: small });
      expect(core.call('format.save', { design: h })).toBeInstanceOf(Uint8Array);
    }
    expect(seen.has('opens') && seen.has(NO_ROOM)).toBe(true);
  }, 60_000);

  it('a design that opens but has no room to be saved is refused in words', () => {
    const core = filled(100);
    const h = core.call('format.load', { bytes: packed(design(0, zeros(25 * MIB))) });
    core.call('harness.take', { bytes: MIB, times: 30 });
    expect(() => core.call('format.save', { design: h })).toThrow(NO_ROOM);
    core.call('format.close', h);
    expect(core.call('harness.echo', 5)).toBe(5);
  });
});
