// SPDX-License-Identifier: Zlib
// The module gives the bytes of the game's own zlib: the lengths and hashes in CLIENT were made by the client's
// zlib1.dll (1.3.2, md5 1c04dec1f4b3a6779f8aa10e5b8e079e), compress2 in one call, on the payloads below, and the old
// figures of the bpv2 fixtures by the game's own packer (a recorder of the game code (not in this repository)). The whole comparison, 5,753 payloads of
// ships, pictures and made-up bytes at levels 6 and 9, is in the README.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { qCompress, ZLIB_VERSION, ZLIB_WASM_SHA256, zlibCompress, zlibSize, zlibVersion, zlibWasmBytes } from '../src/index';
import { payloads } from './payloads';

const wasm = new Uint8Array(readFileSync(new URL('../zlib.wasm', import.meta.url)));
const sha256 = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');

/** By payload, then level: the length of the client's stream and its sha256. */
const CLIENT: Readonly<Record<string, Readonly<Record<6 | 9, readonly [number, string]>>>> = {
  'empty': {
    6: [8, 'aca503def43dc086a5aaa5c3d6f86bcbbc2aa6a80007ddea4a81bce2b376fceb'],
    9: [8, 'b171e283c6145acf2b923098dbbc40ffc39b4f1db0212928f9869747376c4ac8'],
  },
  'one byte': {
    6: [9, '89ae37767e1c0fd466485d9c3997ba1eb7ca7412c8151c058306c4b56ba35ddd'],
    9: [9, '3bb1b5e4ea94512babe8b68dba2f15a4095dfbab6df24ff1f9dc0d1971ea3c6a'],
  },
  'text 263': {
    6: [178, '039838a56e72be5c331b67b99b2577d7d8f579fb187aa68c7f216e3751d77631'],
    9: [178, '186203b1f6bcbbdff583b0d2a02b70742af66abb83a4f74769a454da14c574bd'],
  },
  'text 262144': {
    6: [84228, '6ee7e9d2c8624dda84e7c30bc24abb3f528493ba7d199da9b7046f153a4b0be0'],
    9: [84228, '777a6a4855adafed09bac03eb350f4702b3d0f705fb4a1c954b63931fe3d7abb'],
  },
  'text 262145': {
    6: [86598, '750bb56fa07641d632e501258b0d20e56f89980a3a41bda26beabec3e601ac3c'],
    9: [86596, '239fd103986954fbbd45ded0dcb29d750a313f3e666449c2e6abb28ab5513609'],
  },
  'corners 1000000': {
    6: [493248, '57926bcd9247a041c196b016e8632ffe0f136eb29280167730b375936b3046b7'],
    9: [476044, '9d3ba4c659decf306ee05a4bfb9ada32b6209d8182da07f82a033cede5c32c62'],
  },
  'noise 65537': {
    6: [65563, '584f72f6e718268b3392ea542a1a41521e71c1280be6e3a9b293060b39c2506d'],
    9: [65563, '27a5deecd6d89aa28d5bda6ee3088d9f902def624419157035c52b35cdf76e15'],
  },
  'zeros 1000000': {
    6: [991, 'a3caa38444a45eba5f01d3f343a3a926c0c654cbf70d4c3be7ca481198855f6b'],
    9: [991, '5ddbb0d4350de572501798f35370b51fa8c857d804e712caaa960f0717db8418'],
  },
  'repeat at 32507': {
    6: [325176, 'f2b20eec59be35415d26a0bd0f3e1418aee6fc89a63e3f1b8f388db971d7951f'],
    9: [325176, '4428b6c972446afa215ed7f540c2ba00105e7ff5108a16cddd950bd10c4729a6'],
  },
  'mixed twice': {
    6: [796074, '5d68854a7ae16cee229c93f08acb5cfc7776b27ef5218e63f28b0f9e96fd2e76'],
    9: [782384, '357ade1b6faecbaa267e4d2f654849191ce8f11d6863f20d29ae43c247cc3791'],
  },
};

describe('zlib-wasm', () => {
  it('the committed wasm is the one pinned', () => {
    expect(sha256(wasm)).toBe(ZLIB_WASM_SHA256);
    expect(sha256(zlibWasmBytes())).toBe(ZLIB_WASM_SHA256);
  });

  it('it is zlib 1.3.2', () => {
    expect(ZLIB_VERSION).toBe('1.3.2');
    expect(zlibVersion()).toBe('1.3.2');
  });

  it("it imports nothing the package doesn't give", () => {
    const imports = WebAssembly.Module.imports(new WebAssembly.Module(wasm)).map((i) => `${i.module}.${i.name}`);
    // Emscripten's memory-growth notice, which the package answers with nothing.
    expect(imports).toEqual(['env.emscripten_notify_memory_growth']);
  });

  it("the streams are the client's zlib1.dll's, byte for byte, at levels 6 and 9", () => {
    const all = payloads();
    expect([...all.keys()]).toEqual(Object.keys(CLIENT));
    for (const [name, bytes] of all) {
      for (const level of [6, 9] as const) {
        const [length, hash] = CLIENT[name]![level];
        const got = zlibCompress(bytes, level);
        expect([got.length, sha256(got)], `${name}, level ${level}`).toEqual([length, hash]);
        expect(zlibSize(bytes, level), `${name}, level ${level}`).toBe(length);
      }
    }
  });

  it("qCompress gives the game packer's old figures", () => {
    for (const name of ['door', 'empty', 'faces', 'palette']) {
      const at = (f: string): URL => new URL(`../../core-rs/test/fixtures/bpv2/${name}${f}`, import.meta.url);
      const { old } = JSON.parse(readFileSync(at('.json'), 'utf8')) as { old: { zlib6: number } };
      expect(qCompress(readFileSync(at('.old.bin'))).length, name).toBe(old.zlib6);
    }
  });

  it("qCompress writes the length first, and for an empty input four zero bytes with no stream", () => {
    const text = new TextEncoder().encode('hello hello hello hello');
    const q = qCompress(text);
    expect([...q.subarray(0, 4)]).toEqual([0, 0, 0, text.length]);
    expect(q.subarray(4)).toEqual(zlibCompress(text, 6));
    // What the client's Qt5Core.dll gives; compress2 alone gives 8 bytes.
    expect([...qCompress(new Uint8Array(0))]).toEqual([0, 0, 0, 0]);
    expect(Buffer.from(zlibCompress(new Uint8Array(0), 6)).toString('hex')).toBe('789c030000000001');
  });

  it('the size of a large input that was changed is the size of its whole stream', () => {
    const src = Uint8Array.from({ length: 9_500_003 }, (_, i) => (i % 5 < 3 ? i >> 9 : Math.imul(i, 1103515245) >>> 27));
    const same = (a: Uint8Array, what: string): void => expect(zlibSize(a, 6), what).toBe(zlibCompress(a, 6).length);
    same(src, 'first');
    // Before the first mark, just before and at one, and in the last piece.
    for (const at of [0, 4_194_303, 4_194_304, 9_500_002]) {
      src[at]! ^= 85;
      same(src, `changed at ${at}`);
    }
    same(src.subarray(0, 8_388_608), 'cut off at a mark');
    same(src, 'longer again');
    expect(zlibSize(src, 9), 'another level').toBe(zlibCompress(src, 9).length);
  }, 60_000);

  it('refuses a level compress2 is not used at, and goes on', () => {
    for (const level of [0, 10, -2, 6.5, NaN]) expect(() => zlibSize(new Uint8Array(3), level), String(level)).toThrow(RangeError);
    expect(zlibSize(new Uint8Array(0), 9)).toBe(8);
  });
});
