// SPDX-License-Identifier: MIT
// Verifies scan.mjs recognizes Binaryen's folded `i32.const <LIVE>; i32.load offset=0` read while still rejecting
// any 5th writer to LIVE (including `i32.const <LIVE>; i32.const 1; i32.store offset=0`).
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { scan, writers } from '../build/scan.mjs';

const PKG = fileURLToPath(new URL('../', import.meta.url));
const LIVE = 128;

function uleb(n: number): number[] {
  const out: number[] = [];
  let v = n;
  do {
    let b = v & 0x7f;
    v >>>= 7;
    if (v !== 0) b |= 0x80;
    out.push(b);
  } while (v !== 0);
  return out;
}

function sleb(n: number): number[] {
  const out: number[] = [];
  let v = n;
  while (true) {
    const b = v & 0x7f;
    v >>= 7;
    if ((v === 0 && (b & 0x40) === 0) || (v === -1 && (b & 0x40) !== 0)) {
      out.push(b);
      break;
    }
    out.push(b | 0x80);
  }
  return out;
}

function section(id: number, body: number[]): number[] {
  return [id, ...uleb(body.length), ...body];
}

function fnBody(instrs: number[]): number[] {
  const full = [0x00, ...instrs, 0x0b];
  return [...uleb(full.length), ...full];
}

function makeModule(extraBodies: number[][]): Uint8Array {
  // Type 0: () -> i32, Type 1: () -> void
  const typeSec = section(1, [2, 0x60, 0, 1, 0x7f, 0x60, 0, 0]);
  const ddLive = fnBody([0x41, ...sleb(LIVE), 0x28, 0x02, 0x00]); // folded const LIVE; load offset=0
  const writer = fnBody([0x41, ...sleb(LIVE), 0x41, 0x01, 0x36, 0x02, 0x00]); // const LIVE; const 1; store offset=0
  const allBodies = [ddLive, writer, writer, writer, writer, ...extraBodies];
  const funcSec = section(3, [...uleb(allBodies.length), 0, ...new Array(allBodies.length - 1).fill(1)]);
  const exportName = [...Buffer.from('dd_live', 'utf8')];
  const exportSec = section(7, [1, ...uleb(exportName.length), ...exportName, 0x00, 0x00]);
  const codeSec = section(10, [...uleb(allBodies.length), ...allBodies.flat()]);
  return new Uint8Array([0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00, ...typeSec, ...funcSec, ...exportSec, ...codeSec]);
}

describe('scan.mjs allocator writer check', () => {
  it('passes on the committed core-rs.wasm with 4 writers', () => {
    const bytes = readFileSync(join(PKG, 'core-rs.wasm'));
    const found = writers(bytes);
    expect(found.writers).toHaveLength(4);
    expect(found.indices).toHaveLength(4);
    expect(scan(bytes, 'core-rs.wasm')).toContain('no method of the allocator is inlined');
  });

  it('treats folded i32.const <LIVE>; i32.load offset=0 as a read', () => {
    const foldedReader = fnBody([0x41, ...sleb(LIVE), 0x28, 0x02, 0x00, 0x1a]); // i32.load; drop
    const mod = makeModule([foldedReader]);
    expect(writers(mod).writers).toHaveLength(4);
    expect(scan(mod, 'folded.wasm')).toContain('no method of the allocator is inlined');
  });

  it('rejects a 5th writer storing to LIVE', () => {
    const fifthWriter = fnBody([0x41, ...sleb(LIVE), 0x41, 0x01, 0x36, 0x02, 0x00]);
    const mod = makeModule([fifthWriter]);
    expect(writers(mod).writers).toHaveLength(5);
    expect(() => scan(mod, 'bad.wasm')).toThrow(/5 functions change the count of live bytes/);
  });
});
