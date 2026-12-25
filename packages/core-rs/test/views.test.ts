// SPDX-License-Identifier: MIT
// Views into the module's memory (src/index.ts). WebAssembly memory grows by replacing its ArrayBuffer, and every view
// made over the old one reads nothing after that. The loader keeps its views of memory.buffer and re-makes them after
// any call that can grow memory (an alloc, a call), so a call whose input or result needs more memory still writes and
// reads the right bytes.
import { describe, expect, it } from 'vitest';
import { loadCoreSync } from '../src/index';

describe('views into the module', () => {
  it('a view made before a call that grows memory is re-made, and reads the new bytes', () => {
    const core = loadCoreSync({ harness: true });
    // The loader's views are made at the first call, over the module's first memory.
    expect(core.call('harness.echo', 1)).toBe(1);
    const start = core.memoryBytes();
    // A call that grows memory inside the module (it allocates and returns 32 MiB): the result is read through views
    // re-made after the call, so it is the module's new bytes, not an empty read of the old buffer.
    const grown = core.call('harness.grow', { bytes: 32 << 20 }) as Uint8Array;
    expect(core.memoryBytes()).toBeGreaterThan(start + (32 << 20));
    expect(grown.length).toBe(32 << 20);
    for (const i of [0, 1, 255, 256, 65_535, (32 << 20) - 1]) expect(grown[i], `byte ${i}`).toBe(i % 251);
    // An input too large for the memory as it is: the alloc grows it before the input is written, and the result
    // (as large again) grows it during the call.
    const before = core.memoryBytes();
    const input = new Uint8Array(96 << 20).map((_, i) => (i * 7) & 255);
    const back = core.call('harness.echo', input) as Uint8Array;
    expect(core.memoryBytes()).toBeGreaterThan(before);
    expect(back.length).toBe(input.length);
    expect(back[0]).toBe(0);
    expect(back[(96 << 20) - 1]).toBe(input[(96 << 20) - 1]);
    expect(Buffer.compare(back, input)).toBe(0);
    // And the next small call still works through the views of the latest buffer.
    expect(core.call('harness.echo', { ok: Float32Array.of(1.5) })).toEqual({ ok: Float32Array.of(1.5) });
  });
});
