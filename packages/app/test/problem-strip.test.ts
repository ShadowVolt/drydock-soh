// SPDX-License-Identifier: MIT
// The line under the view and what the check knows (renderer/interior/problem-strip.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { ChecksProblem, InteriorAsk } from '../src/shared/interior-protocol';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { followInterior } from '../src/renderer/checks/interior-checks';
import type { ChecksState } from '../src/renderer/document';
import { ProblemStrip } from '../src/renderer/interior/problem-strip';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { columnsOf, hullBox, roomAt, saying, settle, under } from './helpers/column-ship';

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
  vi.stubGlobal('Element', FakeEl);
  vi.stubGlobal('HTMLElement', FakeEl);
});
afterEach(() => {
  vi.unstubAllGlobals();
  dom.restore();
});

const t = TEXT.interior.problems;

/** A strip over two rooms with an opening between them, with the check's answer put in by the test. `alone`: the first room by itself, which nobody can get into. */
async function rig(alone = false) {
  const x = await columnsOf([hullBox(), roomAt('Bridge', [4, 4, 2.7], [0, 0, 0.5]), ...(alone ? [] : [roomAt('Mess', [4, 4, 2.7], [0, 4, 0.5])])]);
  if (!alone) {
    const at = [1, 0, 0, 0, 0, 0, -1, 2 * M, 0, 1, 0, -3.5 * M, 0, 0, 0, 1] as unknown as api.Mat4;
    await x.host.edit('opening', [api.addRoomLink({ kind: 'opening', from: x.room('Bridge'), to: x.room('Mess'), at, outline: [{ at: [-2, 0] }, { at: [2, 0] }, { at: [2, 7] }, { at: [-2, 7] }] })]);
    await settle();
  }
  let checks: ChecksState = { result: null, updating: true, failed: null, newKeys: new Set() };
  const heard = new Set<() => void>();
  // The page's host is one object for as long as its design is open, and the list is asked of it again when it is another one: so it is the same here, with the check's answer put in.
  Object.defineProperty(x.host, 'checks', { get: () => checks });
  const ask = x.host.interior.bind(x.host);
  Object.assign(x.host, { interior: async (q: InteriorAsk) => (q.kind === 'problems' ? { ok: true, found: checks.result!.problems } : ask(q)) });
  x.host.onChecks = (fn: () => void) => (heard.add(fn), () => void heard.delete(fn));
  Object.assign(x.d.ctx.session, { companionLost: false });
  const strip = x.put(new ProblemStrip(x.d));
  const element = strip.element as unknown as FakeEl;
  const set = async (to: ChecksState): Promise<void> => {
    checks = to;
    // As the page does on each result: the interior's words are asked for.
    followInterior(() => x.host);
    await settle();
    for (const fn of [...heard]) fn();
  };
  const answer = (problems: readonly api.Problem[]): Promise<void> => set({ result: { problems: [...problems] } as never, updating: false, failed: null, newKeys: new Set() });
  const lines = (): string[] => under(element).filter((e) => e.classList.contains('words')).map((e) => e.textContent).filter(Boolean);
  const calm = (): FakeEl => under(element).find((e) => e.classList.contains('calm'))!;
  return { ...x, element, answer, set, lines, calm };
}

const problem = (room: string): ChecksProblem => ({
  id: 'walked-short', severity: 'warning', blocksFinalize: false, source: 'designer', shownByGame: false, title: 'Short of part 3', detail: '', fix: '', parts: [],
  said: { title: 'Bridge is short', detail: '', fix: '' },
  about: { rooms: [room], at: null, link: null, mend: [{ by: 'refitWalked', edits: [api.refitWalked(room)] }] },
});

it('Checking until the check is there', async () => {
  const x = await rig();
  expect([x.calm().textContent, x.calm().hidden]).toEqual([t.checking, false]);
  await x.answer([]);
  expect(x.calm().textContent).toBe(t.none);
});

it('says that the check failed, and that it is on its way again', async () => {
  const x = await rig();
  await x.set({ result: null, updating: false, failed: 'it stopped', newKeys: new Set() });
  expect([x.calm().textContent, x.calm().hidden]).toEqual([t.notChecked, false]);
  await x.set({ result: null, updating: true, failed: 'it stopped', newKeys: new Set() });
  expect(x.calm().textContent).toBe(t.checking);
});

describe('what the check knows', () => {
  it('walked-short shows with its room and mends', async () => {
    const x = await rig();
    await x.answer([problem(x.room('Bridge'))]);
    expect(x.lines()).toEqual(['Bridge is short']);
    expect(x.calm().hidden).toBe(true);
    expect(saying(x.element, t.mend.refitWalked)).toHaveLength(1);
  });

  it("a warning of the check's comes before a note of the rooms' own", async () => {
    const x = await rig(true);
    expect(x.lines()).toEqual([x.state.view!.problems[0]!.words]);
    expect(x.state.view!.problems.map((p) => p.problem.severity)).toEqual(['note']);
    await x.answer([problem(x.room('Bridge'))]);
    expect(x.lines()).toEqual(['Bridge is short']);
  });

  it('an ignored problem stays away', async () => {
    const x = await rig();
    const p = problem(x.room('Bridge'));
    const [cause] = api.problemCauses(x.host.design, x.host.companion, [p]).causes;
    await x.host.companionEdit(api.setIgnored(cause!.ignore.all, true));
    await x.answer([p]);
    expect(x.lines()).toEqual([]);
  });
});
