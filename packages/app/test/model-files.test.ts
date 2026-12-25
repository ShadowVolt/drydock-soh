// SPDX-License-Identifier: MIT
// File › Import's file in main: its format by its ending, and the read, refused past core's 64 MiB before the file is
// read whole.
import { mkdtempSync, rmSync, truncateSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { exportFormatOf, exportName, imageName, MAX_MODEL_BYTES, modelFormatOf, readModelFile, writeExport } from '../src/main/model-files';
import { TEXT } from '../src/shared/text';

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), 'drydock-model-files-'));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

describe('model files', () => {
  it('modelFormatOf reads the four endings in any case and nothing else', () => {
    expect(modelFormatOf('Hull.GLB')).toBe('glb');
    expect(modelFormatOf('a.obj')).toBe('obj');
    expect(modelFormatOf('b.Stl')).toBe('stl');
    expect(modelFormatOf('dir.v2/c.gltf')).toBe('gltf');
    expect(modelFormatOf('a.fbx')).toBeNull();
    expect(modelFormatOf('obj')).toBeNull();
    expect(modelFormatOf('a.obj.txt')).toBeNull();
  });

  it("the cap is core's MAX_FILE_BYTES", () => {
    expect(MAX_MODEL_BYTES).toBe(api.MAX_FILE_BYTES);
  });

  it('a model file is read with its name and format; one past the cap is refused without being read; another ending is refused', async () => {
    const cube = join(dir, 'Cube.OBJ');
    writeFileSync(cube, 'v 0 0 0\n');
    expect(await readModelFile(cube)).toEqual({ ok: true, name: 'Cube.OBJ', format: 'obj', bytes: new Uint8Array(Buffer.from('v 0 0 0\n')) });

    const big = join(dir, 'big.stl');
    writeFileSync(big, '');
    truncateSync(big, MAX_MODEL_BYTES + 1); // sparse: no 64 MiB written
    const read = vi.fn();
    expect(await readModelFile(big, read)).toEqual({ ok: false, reason: TEXT.importer.tooBig(MAX_MODEL_BYTES + 1) });
    expect(read).not.toHaveBeenCalled();

    expect(await readModelFile(join(dir, 'a.fbx'))).toEqual({ ok: false, reason: TEXT.importer.notModel('a.fbx') });
    const gone = await readModelFile(join(dir, 'gone.obj'));
    expect(gone.ok).toBe(false);
    expect(!gone.ok && gone.reason).toContain('gone.obj');
  });
});

describe('export files', () => {
  it('exportName keeps the ending, drops folders and characters Windows refuses, and refuses other endings', () => {
    expect(exportFormatOf('Hull.GLB')).toBe('glb');
    expect(exportFormatOf('a.stl')).toBeNull();
    expect(exportName('Scout.obj')).toEqual({ name: 'Scout.obj', format: 'obj' });
    expect(exportName('..\\x/Sc<o>ut?.GLB')).toEqual({ name: 'Scout.glb', format: 'glb' });
    expect(exportName('.glb')).toEqual({ name: 'Untitled.glb', format: 'glb' });
    expect(exportName('Scout.stl')).toBeNull();
    expect(exportName(42)).toBeNull();
    // The image's name: the same cleaning, .png only.
    expect(imageName('..\\x/Sc<o>ut?.PNG')).toBe('Scout.png');
    expect(imageName('.png')).toBe('Untitled.png');
    expect(imageName('Scout.glb')).toBeNull();
    expect(imageName(42)).toBeNull();
  });

  it('writeExport writes the bytes and answers the name; a failure is worded as a save is, with the name', async () => {
    const path = join(dir, 'Hull.obj');
    expect(await writeExport(path, new TextEncoder().encode('v 0 0 0'), process.platform)).toEqual({ ok: true, name: 'Hull.obj' });
    const failing = vi.fn(async () => {
      throw Object.assign(new Error('nope'), { code: 'ENOSPC' });
    });
    expect(await writeExport(path, new Uint8Array(1), 'win32', failing)).toEqual({ ok: false, reason: TEXT.exporter.failed('Hull.obj', 'The disk is full.') });
  });
});
