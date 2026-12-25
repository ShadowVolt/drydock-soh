// SPDX-License-Identifier: MIT
// `soh import` when its final write fails: the rename of the finished file over --out is made to fail, as it does for a
// read-only or locked target, and the message must name --out (not the hidden part file it was written to first),
// leave the target as it was and remove the part file. node:fs is mocked for this file alone, so only the rename fails.
import { afterAll, afterEach, describe, expect, it, vi } from 'vitest';
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { soh } from './soh';

const renames = vi.hoisted(() => ({ fail: null as null | string }));
vi.mock('node:fs', async (importOriginal) => {
  const fs = await importOriginal<typeof import('node:fs')>();
  const renameSync: typeof fs.renameSync = (from, to) => {
    if (renames.fail) {
      // As Node words it: the code first, then the call and both paths.
      throw Object.assign(new Error(`${renames.fail}: operation not permitted, rename '${String(from)}' -> '${String(to)}'`), { code: renames.fail });
    }
    fs.renameSync(from, to);
  };
  return { ...fs, renameSync, default: { ...fs, renameSync } };
});

const dir = mkdtempSync(join(tmpdir(), 'soh-import-write-'));
afterEach(() => {
  renames.fail = null;
});
afterAll(() => rmSync(dir, { recursive: true, force: true }));

// A tetrahedron, 1 m across.
const mesh = join(dir, 'tetra.obj');
writeFileSync(mesh, ['v 0 0 0', 'v 1 0 0', 'v 0 1 0', 'v 0 0 1', 'f 1 3 2', 'f 1 2 4', 'f 1 4 3', 'f 2 3 4'].join('\n'));

describe('soh import, when the final write fails', () => {
  it('names the target, leaves it unchanged and removes the part file, when replacing a design', () => {
    const target = join(dir, 'kept.SoH');
    const before = api.saveDesign(api.newDesign('spacecraft', 'Kept'));
    writeFileSync(target, before);
    renames.fail = 'EPERM';
    const r = soh('import', mesh, '--out', target, '--units', 'm');
    expect(r.code).toBe(1);
    expect(r.err).toContain(`couldn't replace ${target}: `);
    expect(r.err).toContain('It is unchanged.');
    expect(r.err).not.toContain('.part');
    expect(new Uint8Array(readFileSync(target))).toEqual(before);
    expect(readdirSync(dir).sort()).toEqual(['kept.SoH', 'tetra.obj']);
  });

  it('names the target and says nothing was written, when writing a new one', () => {
    const target = join(dir, 'new.SoH');
    renames.fail = 'EBUSY';
    const r = soh('import', mesh, '--out', target, '--units', 'm');
    expect(r.code).toBe(1);
    expect(r.err).toContain(`couldn't write ${target}: `);
    expect(r.err).toContain('Nothing was written.');
    expect(r.err).not.toContain('.part');
    expect(readdirSync(dir).filter((f) => f !== 'kept.SoH').sort()).toEqual(['tetra.obj']);
  });

  it('writes as usual when the rename works', () => {
    const target = join(dir, 'fine.SoH');
    expect(soh('import', mesh, '--out', target, '--units', 'm').code).toBe(0);
    expect(readdirSync(dir)).toContain('fine.SoH');
    expect(readdirSync(dir).some((f) => f.endsWith('.part'))).toBe(false);
  });
});
