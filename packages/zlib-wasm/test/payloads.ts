// SPDX-License-Identifier: Zlib
// The payloads of the test, the same bytes everywhere: seeded, and with integers only.

/** Seeded numbers from 0 to 2^32 - 1 (mulberry32). */
function numbers(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return (t ^ (t >>> 14)) >>> 0;
  };
}

function noise(n: number, seed: number): Uint8Array {
  const next = numbers(seed);
  return Uint8Array.from({ length: n }, () => next() & 0xff);
}

/** Words from a small list. */
function text(n: number, seed: number): Uint8Array {
  const next = numbers(seed);
  const words = Array.from({ length: 300 }, () => Array.from({ length: 2 + (next() % 7) }, () => 97 + (next() % 26)));
  const out: number[] = [];
  while (out.length < n) out.push(...words[next() % 300]!, 32);
  return Uint8Array.from(out.slice(0, n));
}

/** Corners as a design stores them: three big-endian floats on a quarter-foot grid, one off it, and a small number. */
function corners(n: number, seed: number): Uint8Array {
  const next = numbers(seed);
  const out = new Uint8Array(Math.ceil(n / 20) * 20);
  const view = new DataView(out.buffer);
  for (let at = 0; at < out.length; at += 20) {
    for (let k = 0; k < 3; k++) view.setFloat32(at + 4 * k, ((next() % 400) - 200) / 4);
    view.setFloat32(at + 12, (next() % 65_536) / 65_536);
    view.setUint32(at + 16, next() % 16);
  }
  return out.slice(0, n);
}

const joined = (...parts: Uint8Array[]): Uint8Array => Uint8Array.from(Buffer.concat(parts));

/** The payloads by name. 262,144 bytes is the module's input buffer, 65,536 its output buffer, 32,768 zlib's window. */
export function payloads(): Map<string, Uint8Array> {
  const mixed = joined(corners(400_000, 1), text(300_000, 2), new Uint8Array(100_000), noise(100_000, 3));
  const far = noise(32_507, 4);
  return new Map([
    ['empty', new Uint8Array(0)],
    ['one byte', Uint8Array.of(120)],
    ['text 263', text(263, 5)],
    ['text 262144', text(262_144, 6)],
    ['text 262145', text(262_145, 7)],
    ['corners 1000000', corners(1_000_000, 8)],
    ['noise 65537', noise(65_537, 9)],
    ['zeros 1000000', new Uint8Array(1_000_000)],
    ['repeat at 32507', joined(far, far, far, far, far, far, far, far, far, far)],
    ['mixed twice', joined(mixed, mixed)],
  ]);
}
