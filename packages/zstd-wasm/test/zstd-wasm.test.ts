// SPDX-License-Identifier: BSD-3-Clause
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { ZSTD_VERSION, ZSTD_WASM_SHA256, zstdCompress, zstdVersionNumber, zstdWasmBytes } from '../src/index';

const wasm = new Uint8Array(readFileSync(new URL('../zstd.wasm', import.meta.url)));
const sha256 = (b: Uint8Array): string => createHash('sha256').update(b).digest('hex');

/** Seeded noise (mulberry32), the same bytes everywhere. */
function noise(n: number, seed: number): Uint8Array {
  let a = seed >>> 0;
  const out = new Uint8Array(n);
  for (let i = 0; i < n; i++) {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    out[i] = (t ^ (t >>> 14)) & 0xff;
  }
  return out;
}

describe('zstd-wasm', () => {
  it('the committed wasm is the one pinned', () => {
    expect(sha256(wasm)).toBe(ZSTD_WASM_SHA256);
    expect(sha256(zstdWasmBytes())).toBe(ZSTD_WASM_SHA256);
  });

  it('it is zstd 1.5.7', () => {
    expect(ZSTD_VERSION).toBe('1.5.7');
    expect(zstdVersionNumber()).toBe(10507);
  });

  it("it imports nothing the package doesn't give", () => {
    const imports = WebAssembly.Module.imports(new WebAssembly.Module(wasm)).map((i) => `${i.module}.${i.name}`);
    // Emscripten's memory-growth notice, which the package answers with nothing.
    expect(imports).toEqual(['env.emscripten_notify_memory_growth']);
  });

  it('a frame is a zstd frame of the input, and an empty input compresses', () => {
    const f = zstdCompress(new TextEncoder().encode('hello hello hello hello'), 3);
    expect([...f.subarray(0, 4)]).toEqual([0x28, 0xb5, 0x2f, 0xfd]);
    expect(zstdCompress(new Uint8Array(0), 19).length).toBeGreaterThan(0);
  });

  it('a large payload compresses without running out', () => {
    const big = noise(16 * 1024 * 1024, 7);
    const a = zstdCompress(big, 19);
    expect(a.length).toBeGreaterThan(big.length);
    // A second call reuses the instance and gives the same frame.
    const b = zstdCompress(big, 19);
    expect(sha256(b)).toBe(sha256(a));
  });
});
