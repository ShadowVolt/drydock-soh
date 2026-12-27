// SPDX-License-Identifier: MIT
// The line under the view and what the check knows (renderer/interior/problem-strip.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { ChecksProblem } from '../src/shared/interior-protocol';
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

/** A strip over a sound room, with the check's answer put in by the test. */
async function rig() {
  const x = await columnsOf([hullBox(), roomAt('Bridge', [4, 4, 2.7], [0, 0, 0.5])]);
  let checks: ChecksState = { result: null, updating: true, failed: null, newKeys: new Set() };
  const heard = new Set<() => void>();
  Object.defineProperty(x.host, 'checks', { get: () => checks });
  x.host.onChecks = (fn: () => void) => (heard.add(fn), () => void heard.delete(fn));
  Object.assign(x.d.ctx.session, { companionLost: false });
  const strip = x.put(new ProblemStrip(x.d));
  const element = strip.element as unknown as FakeEl;
  const answer = async (problems: readonly api.Problem[]): Promise<void> => {
    checks = { result: { problems: [...problems] } as never, updating: false, failed: null, newKeys: new Set() };
    // As the page does on each result: the interior's words are asked for.
    followInterior(() => ({ ...x.host, checks, mark: x.host.mark, interior: async () => ({ ok: true, found: problems }) }) as never);
    await settle();
    for (const fn of [...heard]) fn();
  };
  const lines = (): string[] => under(element).filter((e) => e.classList.contains('words')).map((e) => e.textContent).filter(Boolean);
  const calm = (): FakeEl => under(element).find((e) => e.classList.contains('calm'))!;
  return { ...x, element, answer, lines, calm };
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

describe('what the check knows', () => {
  it('walked-short shows with its room and mends', async () => {
    const x = await rig();
    await x.answer([problem(x.room('Bridge'))]);
    expect(x.lines()).toEqual(['Bridge is short']);
    expect(x.calm().hidden).toBe(true);
    expect(saying(x.element, t.mend.refitWalked)).toHaveLength(1);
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
