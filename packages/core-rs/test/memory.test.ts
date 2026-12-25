// SPDX-License-Identifier: MIT
// The module's memory (rust/src/boundary.rs): it grows in steps of 64 MiB or more whatever the size of the requests,
// `reserve` makes room in one growth, and the live count follows what is allocated and freed.
// SOH_HARNESS_WASM names another build of the harness module to test (one made of changed rules).
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { loadCoreFromBytes, loadCoreSync, type CoreInstance } from '../src/index';

const MIB = 1 << 20;
const STEP = 64 * MIB;
const other = process.env.SOH_HARNESS_WASM;
const fresh = (): CoreInstance => (other ? loadCoreFromBytes(new Uint8Array(readFileSync(other))) : loadCoreSync({ harness: true }));

describe('memory', () => {
  it('many small blocks grow memory in steps of 64 MiB, not a little each', () => {
    const core = fresh();
    const sizes = new Set<number>();
    for (let i = 0; i < 40; i++) {
      core.call('harness.take', { bytes: 64 * 1024, times: 160 }); // 10 MiB
      sizes.add(core.memoryBytes());
    }
    // 400 MiB: seven steps or so, and no two sizes nearer than a step.
    const s = [...sizes].sort((a, b) => a - b);
    expect(s.length).toBeGreaterThan(3);
    expect(s.length).toBeLessThanOrEqual(8);
    for (let i = 1; i < s.length; i++) expect(s[i]! - s[i - 1]!).toBeGreaterThanOrEqual(STEP);
    expect(s.at(-1)!).toBeLessThan(400 * MIB + 2 * STEP);
  });

  it('a whole step is taken too when the free room lies in pieces too small for the request', () => {
    const core = fresh();
    core.reserve(260 * MIB);
    const before = core.memoryBytes();
    // Filled to 10 MiB from its end with small blocks, then every second one freed: 125 MiB are free, 10 in one piece.
    while (core.liveBytes() < before - 10 * MIB) core.call('harness.take', { bytes: MIB, times: 1 });
    expect(core.memoryBytes()).toBe(before);
    core.call('harness.give', { keep: true });
    core.call('harness.take', { bytes: 40 * MIB, times: 1 });
    expect(core.memoryBytes() - before).toBeGreaterThanOrEqual(STEP);
  });

  it('reserve makes room in one growth, and none when the room is there', () => {
    const core = fresh();
    core.reserve(300 * MIB);
    const size = core.memoryBytes();
    expect(size).toBeGreaterThanOrEqual(300 * MIB);
    core.reserve(200 * MIB);
    core.call('harness.take', { bytes: MIB, times: 280 });
    expect(core.memoryBytes()).toBe(size);
    expect(() => core.reserve(-1)).toThrow(RangeError);
    expect(() => core.reserve(2 ** 32)).toThrow(RangeError);
  });

  it('a reserve that cannot be had leaves the instance working', () => {
    const core = fresh();
    core.reserve(0xffff_ffff);
    expect(core.call('harness.echo', 5)).toBe(5);
  });

  it('values cross whole when they lie past 2 GiB, and near the 3.5 GiB a document may take', () => {
    const core = loadCoreSync({ harness: true });
    // Odd lengths, so that every place that is rounded up to 8 is.
    const value = { text: 'abc', bytes: Uint8Array.of(1, 2, 3), f64s: Float64Array.of(1.5, -0, NaN), list: [1, 'é', Uint16Array.of(7)] };
    for (const [take, past] of [[2, 2 * 1024], [1, 3 * 1024]] as const) {
      core.call('harness.take', { bytes: 1024 * MIB, times: take });
      expect(core.liveBytes()).toBeGreaterThan(past * MIB);
      expect(core.call('harness.echo', value)).toEqual(value);
      expect(core.call('harness.grow', { bytes: 5 })).toEqual(Uint8Array.of(0, 1, 2, 3, 4));
    }
  });

  it('the live count follows what is taken and given back; the memory size does not go down', () => {
    const core = fresh();
    core.call('harness.take', { bytes: 0, times: 11 });
    core.call('harness.give', {});
    const before = core.liveBytes();
    core.call('harness.take', { bytes: 3 * MIB, times: 10 });
    expect(core.liveBytes() - before).toBeGreaterThanOrEqual(30 * MIB);
    expect(core.liveBytes() - before).toBeLessThan(30 * MIB + 4096);
    const size = core.memoryBytes();
    core.call('harness.give', {});
    expect(Math.abs(core.liveBytes() - before)).toBeLessThan(4096);
    expect(core.memoryBytes()).toBe(size);
  });
});
