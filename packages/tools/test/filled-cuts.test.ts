// SPDX-License-Identifier: MIT
// A bay cut out of one part that another part fills again is told, after the cut and in check; what belongs in a hollow isn't.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { shipFilledLines } from '../src/filled-cuts';
import { tools } from '../src/index';
import { Session } from '../src/session';

const call = (s: Session, name: string, input: unknown = {}) => tools.find((t) => t.name === name)!.handler(s, input);
type Box = readonly [api.Vec3, api.Vec3];
const at = ([a, b]: Box): number[] => [1, 0, 0, (a[0] + b[0]) / 2, 0, 1, 0, (a[1] + b[1]) / 2, 0, 0, 1, (a[2] + b[2]) / 2, 0, 0, 0, 1];
/** A hull part that keeps a record of its cuts. */
const kept = (b: Box): unknown => ({ op: 'addShape', args: [{ frame: at(b), primitive: { kind: 'box', sizeFt: [0, 1, 2].map((k) => b[1][k]! - b[0][k]!) } }] });
/** One that keeps none. */
const plain = (b: Box, type = 'Hull'): unknown => ({ op: 'addPartOfType', args: [type, { faces: { shapes: [{ shape: 'box', args: [...b] }] } }] });
const cut = (id: number, b: Box, mode = 'subtract'): unknown => ({ op: 'cutPart', args: [id, { shapes: [{ shape: 'box', args: [...b] }] }, { mode }] });

/** A hull 100 by 200 by 60 ft, and a bay 60 by 100 by 40 ft in it, open below. */
const HULL: Box = [[-50, -100, 0], [50, 100, 60]];
const BAY: Box = [[-30, -50, -5], [30, 50, 40]];
/** An armor belt round the hull that runs through where the bay is, at 15 to 35 ft. */
const BELT: Box = [[-55, -90, 15], [55, 90, 35]];

async function ship(...edits: unknown[]): Promise<Session> {
  const s = new Session(rootedFiles('.'));
  await call(s, 'new_design', {});
  if (edits.length) await call(s, 'apply_edits', { edits });
  return s;
}
const told = (text: string): string[] => text.split('\n').filter((l) => l.includes("isn't empty"));

describe('a part that runs through a hollow', () => {
  it('is named after the cut, with how much of it it takes', async () => {
    for (const hull of [kept(HULL), plain(HULL)]) {
      const s = await ship(hull, plain(BELT));
      await call(s, 'name_part', { id: 2, name: 'Belt' });
      const r = await call(s, 'cut_part', { id: 1, cutter: { shapes: [{ shape: 'box', args: [...BAY] }] }, opts: { mode: 'subtract' } });
      expect(told(r.text)).toEqual([expect.stringMatching(/^The hollow cut out of part 1 at \(0\.0, 0\.0, 20\.0\), 60 x 100 x 40 ft, isn't empty: part 2 \(Belt\) runs through it and takes 50% of it\. see_section shows it\. If it isn't meant to be there, cut it too\.$/)]);
    }
  });

  it('is named in check, and no more once it is cut too', async () => {
    const s = await ship(kept(HULL), kept(BELT), cut(1, BAY));
    expect(told((await call(s, 'check')).text)).toHaveLength(1);
    expect(told((await call(s, 'check', { details: true })).text)).toHaveLength(1);
    // Larger than the bay all round, so that the two share no plane.
    const r = await call(s, 'apply_edits', { edits: [cut(2, [[-32, -52, 0], [32, 52, 60]])] });
    expect(told(r.text)).toEqual([]);
    expect(told((await call(s, 'check')).text)).toEqual([]);
  });

  it('is named where the cutter was a part made in the same step, and is gone after it', async () => {
    const s = await ship(plain(HULL), plain(BELT));
    const r = await call(s, 'apply_edits', { edits: [{ ...(plain(BAY) as object), as: 'cutter' }, { op: 'cutPart', args: [1, { part: '$cutter' }, { mode: 'subtract' }] }] });
    expect(told(r.text)).toHaveLength(1);
  });

  it('is named after a script that cut and after a cut was changed', async () => {
    const s = await ship(kept(HULL), kept(BELT), kept([[-30, -50, -5], [30, 50, 12]]));
    const r = await call(s, 'run_script', { description: 'bay', code: "api.cutPart(1, { part: 3 }, { mode: 'subtract' });" });
    expect(told(r.text)).toEqual([]);
    const step = api.cutsOf(s.doc!.design, s.doc!.companion, 1)[0]!.step;
    expect(told((await call(s, 'change_or_remove_cut', { part: 1, step, shape: api.shapeBody('box', [...BAY]) })).text)).toHaveLength(1);
  });
});

describe('a check again', () => {
  it('keeps what it found of the hollows while the ship is as it was', async () => {
    const s = await ship(kept(HULL), kept(BELT), cut(1, BAY));
    const first = shipFilledLines(s.pairNow(s.doc!));
    expect(first).toHaveLength(1);
    expect(shipFilledLines(s.pairNow(s.doc!))).toBe(first);
    await call(s, 'name_part', { id: 2, name: 'Belt' });
    expect(shipFilledLines(s.pairNow(s.doc!))[0]).toContain('(Belt)');
    await call(s, 'apply_edits', { edits: [cut(2, [[-32, -52, 0], [32, 52, 60]])] });
    expect(shipFilledLines(s.pairNow(s.doc!))).toEqual([]);
  });
});

describe('what belongs in a hollow isn\'t told', () => {
  const quiet = async (...inside: unknown[]): Promise<void> => {
    const s = await ship(kept(HULL), ...inside);
    expect(told((await call(s, 'apply_edits', { edits: [cut(1, BAY)] })).text)).toEqual([]);
    expect(told((await call(s, 'check')).text)).toEqual([]);
  };

  it('a turret or gear that stands in it, and one let into its ceiling', async () => {
    await quiet(plain([[-28, -48, 2], [28, 48, 39]]));
    await quiet(plain([[-25, -40, 0], [25, 40, 55]]));
  });
  it('a door in its frame, a foot in the walls all round', async () => quiet(plain([[-31, -51, 1], [31, 51, 30]])));
  it('a beam and a deck from wall to wall', async () => {
    await quiet(plain([[-45, -5, 25], [45, 5, 35]]));
    await quiet(plain([[-45, -90, 18], [45, 90, 21]]));
  });
  it('a part that comes in from one side', async () => quiet(plain([[-10, -30, 5], [45, 30, 35]])));
  it('a part over the hollow and one beside it', async () => quiet(plain([[-55, -90, 42], [55, 90, 58]]), plain([[32, -90, 5], [55, 90, 58]])));
  it('a port too narrow to hold anything', async () => {
    const s = await ship(kept(HULL), kept(BELT), cut(1, [[-60, -3, 20], [60, 3, 26]]));
    expect(told((await call(s, 'check')).text)).toEqual([]);
  });
});
