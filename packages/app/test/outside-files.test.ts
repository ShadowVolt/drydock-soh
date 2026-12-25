// SPDX-License-Identifier: MIT
// What the times of a source file and a design say of which was saved last (Surface C Task 18A), for a texture list with no
// hash of the file: only a file that was there before the design was saved, and saved well after it, counts as newer.
import { describe, expect, it } from 'vitest';
import { changedSince, savedAt } from '../src/main/outside-files';

describe('a source file saved after the design', () => {
  const min = 60_000, T = 1_700_000_000_000;
  const design = { made: T - 90 * min, written: T, changed: T };
  const file = { made: T - 500 * min, written: T + 10 * min, changed: T + 10 * min };
  const newer = (f: object, d: object = {}): boolean => changedSince({ ...file, ...f }, savedAt({ ...design, ...d }));

  it('is one that was there before and was written over since', () => {
    expect(newer({})).toBe(true);
    expect(newer({ written: T - min })).toBe(false);
    expect(newer({ written: T + 10_000, changed: T + 10_000 })).toBe(false); // zip files round to 2 s, and a tool writes many files in one go
  });

  it('is none that came here after the design: copied, unzipped, synced or restored, with its time kept or not', () => {
    expect(newer({ made: T + 5 * min, written: T + 5 * min })).toBe(false);
    expect(newer({ made: T + 5 * min, written: T - 300 * min })).toBe(false);
  });

  it('is none where the design came here after the file was written, whatever time the design kept', () => {
    expect(newer({}, { made: T + 30 * min, written: T - 300 * min })).toBe(false); // copied here
    expect(newer({}, { written: T - 300 * min, changed: T + 30 * min })).toBe(false); // unzipped or restored over the old one
  });

  it('is none whose time was set by hand or by another time zone, or whose times the drive does not keep', () => {
    expect(newer({ written: T + 600 * min, changed: T - min })).toBe(false);
    for (const x of [{ made: 0 }, { changed: 0 }, { made: NaN }, { written: NaN }]) expect(newer(x)).toBe(false);
    expect(changedSince(file, null)).toBe(false);
  });
});
