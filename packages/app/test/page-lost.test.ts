// SPDX-License-Identifier: MIT
// A design tab's lost page (main/page-lost.ts): a crash and a move to about:blank go the same way, reset, recovery copy,
// then reload, share the loop guard, and tell the reloaded page where a never-saved design's copy went. With main's real handlers:
// windows.test.ts ("a design page moved to about:blank is reloaded as a crashed one").
import { describe, expect, it } from 'vitest';
import { tabPageLost, type PageLostDeps } from '../src/main/page-lost';
import type { PageGone } from '../src/main/ipc-handlers';

const HOME = 'file:///C:/app/dist/renderer/index.html';
const MOVED = { how: 'moved', home: HOME } as const;
const CRASHED = { how: 'crashed' } as const;

function fake(gone: PageGone = { copy: '/p/A.recovery.SoH', notice: 'kept in A', dirty: true, late: null }) {
  const calls: string[] = [];
  const d: PageLostDeps = {
    pageReset: () => void calls.push('pageReset'),
    dropCalls: () => void calls.push('dropCalls'),
    hasTab: () => true,
    pageGone: async () => (calls.push('pageGone'), gone),
    reload: (url) => (calls.push(url === null ? 'reload' : `load ${url}`), true),
    tell: (t) => void calls.push(`tell ${t}`),
    loopBox: (o) => void calls.push(`loop ${o.copy}`),
    dirty: () => true,
    warn: () => undefined,
  };
  return { d, calls };
}

describe('a lost design page', () => {
  it('a move to about:blank resets, writes the copy, then reloads, and says where a never-saved design went', async () => {
    const { d, calls } = fake();
    await tabPageLost(d, [], MOVED, 1_000_000);
    // Loaded from the page's last app URL, not reloaded: the current entry is the about:blank it moved to.
    expect(calls).toEqual(['pageReset', 'dropCalls', 'pageGone', `load ${HOME}`, 'tell kept in A']);
    // A saved design's copy is offered when the page reopens its file: pageGone gives no notice, and none is sent.
    const saved = fake({ copy: '/p/A.recovery.SoH', notice: null, dirty: true, late: null });
    await tabPageLost(saved.d, [], MOVED, 1_000_000);
    expect(saved.calls).toEqual(['pageReset', 'dropCalls', 'pageGone', `load ${HOME}`]);
  });

  it('a crash does the same and tells the reloaded page where its copy is', async () => {
    const { d, calls } = fake();
    await tabPageLost(d, [], CRASHED, 1_000_000);
    expect(calls).toEqual(['pageReset', 'dropCalls', 'pageGone', 'reload', 'tell kept in A']);
  });

  it('crashes and moves share the loop guard: a second loss within a minute is not reloaded', async () => {
    const { d, calls } = fake();
    const losses: number[] = [];
    await tabPageLost(d, losses, CRASHED, 1_000_000);
    calls.length = 0;
    await tabPageLost(d, losses, MOVED, 1_030_000);
    expect(calls).toEqual(['pageReset', 'dropCalls', 'pageGone', 'loop /p/A.recovery.SoH']);
    // A minute and more after the last: reloaded again.
    calls.length = 0;
    await tabPageLost(d, losses, MOVED, 1_200_000);
    expect(calls).toContain(`load ${HOME}`);
  });

  it('a tab already gone is only reset', async () => {
    const { d, calls } = fake();
    await tabPageLost({ ...d, hasTab: () => false }, [], MOVED, 1_000_000);
    expect(calls).toEqual(['pageReset', 'dropCalls']);
  });
});
