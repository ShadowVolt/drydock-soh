// SPDX-License-Identifier: MIT
// readSketch: a Sketch's image through the file access only; network and device paths refused on their text everywhere.
import { describe, expect, it } from 'vitest';
import { FileRefused, type FileAccess } from '../src/files';
import { readSketch } from '../src/sketch-files';

/** A file access that records each path it is asked to read and has none of them. */
function recording(): { files: FileAccess; read: string[] } {
  const read: string[] = [];
  const files = {
    read: async (p: string) => {
      read.push(p);
      throw new FileRefused(`there is no file ${p}`, { missing: true });
    },
  } as unknown as FileAccess;
  return { files, read };
}

describe('readSketch', () => {
  it('a network or device path is refused on its text, on every platform, and never handed to the file access', async () => {
    for (const p of ['\\\\host\\share\\x.png', '//host/share/x.png', '\\\\?\\C:\\x.png', '\\\\.\\pipe\\x.png']) {
      const r = recording();
      expect(await readSketch(r.files, p, null), p).toEqual({ ok: false, why: 'refused' });
      expect(r.read, p).toEqual([]);
    }
    // The same name may still be in the design's references folder.
    const r = recording();
    expect(await readSketch(r.files, '\\\\host\\share\\x.png', '/proj/ship.SoH')).toEqual({ ok: false, why: 'refused' });
    expect(r.read.map((p) => p.replace(/\\/g, '/'))).toEqual(['/proj/references/x.png']);
  });
});
