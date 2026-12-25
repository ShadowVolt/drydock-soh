// SPDX-License-Identifier: MIT
// The guide panel's pure parts and the notes on this PC.
import { mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { GuideNotesStore, NOTES_FILE } from '../src/main/guide-notes';
import type { TabId } from '../src/main/tabs';
import { endOf, firstOpenStep, neighbour } from '../src/renderer/guide/model';
import { GUIDE_STEP_IDS, OPTIONAL_STEPS } from '../src/shared/guide';

it('opens at the first step without a tick that is not optional, and ends at the ends', () => {
  const needed = GUIDE_STEP_IDS.filter((s) => !OPTIONAL_STEPS.has(s));
  expect(firstOpenStep(new Set())).toBe(needed[0]);
  expect(firstOpenStep(new Set(needed.slice(0, 2)))).toBe(needed[2]);
  expect(firstOpenStep(new Set(needed))).toBe(GUIDE_STEP_IDS.at(-1));
  expect(neighbour(GUIDE_STEP_IDS[0]!, -1)).toBeNull();
  expect(neighbour(GUIDE_STEP_IDS.at(-1)!, 1)).toBeNull();
  expect([endOf(true, true), endOf(false, true), endOf(false, false)]).toEqual(['done', 'skipped', 'left']);
});

const tab = 1 as TabId;

async function store(run: (s: GuideNotesStore, dir: string, to: (path: string | null, opened: boolean) => void) => Promise<void>): Promise<void> {
  const dir = await mkdtemp(join(tmpdir(), 'guide-notes-'));
  let path: string | null = null;
  const s = new GuideNotesStore({ dir, pathOf: () => path });
  try {
    await run(s, dir, (p, opened) => {
      path = p;
      s.moved(tab, p, opened);
    });
  } finally {
    await rm(dir, { recursive: true, force: true });
  }
}

it('takes the notes along from a new design to its file and to a Save As, and not to another design', () =>
  store(async (s, dir, to) => {
    to(null, true);
    await s.write(tab, 'volume', 'first');
    to(join(dir, 'a.SoH'), false);
    expect(await s.read(tab)).toEqual({ volume: 'first' });
    to(join(dir, 'b.SoH'), false);
    expect(await s.read(tab)).toEqual({ volume: 'first' });
    to(join(dir, 'a.SoH'), true);
    expect(await s.read(tab)).toEqual({ volume: 'first' });
    to(join(dir, 'c.SoH'), true);
    expect(await s.read(tab)).toEqual({});
  }));

it('has every letter typed when the app goes, also of a design whose tab just closed or was just saved', () =>
  store(async (s, dir, to) => {
    to(null, true);
    void s.write(tab, 'volume', 'fir');
    void s.write(tab, 'volume', 'first');
    to(join(dir, 'a.SoH'), false);
    void s.write(tab, 'memory', 'second');
    s.dropTab(tab);
    await s.settled();
    expect(Object.values(JSON.parse(await readFile(join(dir, NOTES_FILE), 'utf8')).designs)).toEqual([{ volume: 'first', memory: 'second' }]);
  }));

it("keeps the notes of a first save that couldn't write them, shows them, and writes them with the next", () =>
  store(async (s, dir, to) => {
    to(null, true);
    void s.write(tab, 'volume', 'first');
    // A folder of that name: nothing can be read or written there.
    await mkdir(join(dir, NOTES_FILE));
    to(join(dir, 'a.SoH'), false);
    expect(await s.read(tab)).toEqual({ volume: 'first' });
    await expect(s.write(tab, 'memory', 'second')).rejects.toThrow();
    await rm(join(dir, NOTES_FILE), { recursive: true });
    await s.write(tab, 'hull-form', 'third');
    expect(await s.read(tab)).toEqual({ volume: 'first', memory: 'second', 'hull-form': 'third' });
    expect(Object.keys(JSON.parse(await readFile(join(dir, NOTES_FILE), 'utf8')).designs)).toHaveLength(1);
  }));

it('gives the notes of a design never saved to the tab that opens its recovery copy', () =>
  store(async (s) => {
    void s.write(tab, 'volume', 'first');
    const next = 2 as TabId;
    s.moved(next, null, true);
    s.movedOver(tab, next);
    expect([await s.read(tab), await s.read(next)]).toEqual([{}, { volume: 'first' }]);
  }));

it('never writes over a notes file it cannot read', () =>
  store(async (s, dir, to) => {
    await writeFile(join(dir, NOTES_FILE), 'not json');
    to(join(dir, 'a.SoH'), true);
    await expect(s.read(tab)).rejects.toThrow();
    await expect(s.write(tab, 'volume', 'x')).rejects.toThrow();
    expect(await readFile(join(dir, NOTES_FILE), 'utf8')).toBe('not json');
  }));
