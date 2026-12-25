// SPDX-License-Identifier: MIT
// Claude's open_design and new_design in tabs (main/claude-open.ts): a file open in
// another tab is switched to, anything else opens one new tab.
import { describe, expect, it } from 'vitest';
import { askFileAccess, checkedTarget, claudeNew, claudeNewIn, claudeOpen, claudeOpenIn, claudeStartIn, type ClaudeOpenDeps } from '../src/main/claude-open';
import { asTab, asWin, type TabId, type WinId } from '../src/main/tabs';
import type { ClaudeFileCommand, PageReady } from '../src/shared/ipc';
import { TEXT } from '../src/shared/text';

const T10 = asTab(10);
const T11 = asTab(11);
const T20 = asTab(20);
const W1 = asWin(1);
const W2 = asWin(2);
const PATH = 'C:\\ships\\B.SoH';

/** Deps that record every call. Tab 10 is in window 1, tab 20 in window 2; each tab openTab makes is 11, 12… */
function deps(o: { holders?: Record<string, TabId>; ready?: PageReady | 'closed'; page?: { ok: boolean; text: string } } = {}) {
  const log: string[] = [];
  const holders = new Map<string, TabId>(Object.entries(o.holders ?? {}));
  const windows = new Map<TabId, WinId>([[T10, W1], [T20, W2]]);
  let next = 11;
  const d: ClaudeOpenDeps = {
    holder: (p) => holders.get(p) ?? null,
    windowOf: (t) => windows.get(t) ?? null,
    focusTab: (t) => void log.push(`focusTab ${t}`),
    openTab: (w, f) => {
      const t = asTab(next++);
      windows.set(t, w);
      log.push(`openTab ${w} ${f}`);
      // The new tab claims its file as it is made (as the handlers' addTab does), and keeps it once its page opened it.
      if (f !== null && o.ready !== 'closed' && o.ready?.path != null) holders.set(f, t);
      return t;
    },
    ready: async (t) => {
      log.push(`ready ${t}`);
      if (o.ready === 'closed') throw new Error('closed');
      return o.ready ?? { path: null, said: [] };
    },
    closeTab: (t) => void log.push(`closeTab ${t}`),
    page: async (t, cmd: ClaudeFileCommand) => {
      log.push(`page ${t} ${JSON.stringify(cmd)}`);
      return o.page ?? { ok: true, text: 'page said' };
    },
  };
  return { d, log };
}

describe("Claude's open_design in tabs", () => {
  it('open_design of an allowed file outside the project, from an edited tab, opens exactly one tab with it', async () => {
    const { d, log } = deps({ ready: { path: PATH, said: [] } });
    const r = await claudeOpen(d, T10, PATH);
    // The new tab's window is marked used last, so the next call goes there even if the user moved to another window.
    expect(log).toEqual([`openTab 1 ${PATH}`, 'ready 11', 'focusTab 11']);
    expect(r).toEqual({ ok: true, text: TEXT.claude.opened(PATH), tab: T11 });
  });

  it('open_design from an untitled untouched tab opens a new tab', async () => {
    const { d, log } = deps({ ready: { path: PATH, said: [] } });
    expect(await claudeOpen(d, T10, PATH)).toEqual({ ok: true, text: TEXT.claude.opened(PATH), tab: T11 });
    expect(log).toEqual([`openTab 1 ${PATH}`, 'ready 11', 'focusTab 11']);
  });

  it('a file open elsewhere switches and marks that window used; its own file again goes through the page', async () => {
    // focusTab shows the tab, brings its window forward and marks it the window used last (TabWindows.focusTab).
    const elsewhere = deps({ holders: { [PATH]: T20 } });
    expect(await claudeOpen(elsewhere.d, T10, PATH)).toEqual({ ok: true, text: TEXT.claude.switchedTo(PATH), tab: T20 });
    expect(elsewhere.log).toEqual(['focusTab 20']);

    // Its own file again: the page's own question decides, as today, even on an edited tab.
    const own = deps({ holders: { [PATH]: T10 } });
    await claudeOpen(own.d, T10, PATH);
    expect(own.log).toEqual([`page 10 ${JSON.stringify({ kind: 'open', path: PATH })}`]);
  });

  it('a new tab whose open failed is closed and the answer says why', async () => {
    const { d, log } = deps({ ready: { path: null, said: ['x'] } });
    const r = await claudeOpen(d, T10, PATH);
    expect(log).toEqual([`openTab 1 ${PATH}`, 'ready 11', 'closeTab 11']);
    expect(r.ok).toBe(false);
    expect(r.text).toBe(TEXT.claude.openFailed(['x']));
    expect(r.text).toContain('x');
    expect(r.tab).toBeUndefined();
    // Nothing said: the kept-design words, as the page gives.
    const quiet = deps({ ready: { path: null, said: [] } });
    expect((await claudeOpen(quiet.d, T10, PATH)).text).toBe(TEXT.claude.keptDesign);
  });

  it('the new tab counts as opened when it holds the file, whatever case or separators its page reports the path in (pre-flight F14)', async () => {
    const { d, log } = deps({ ready: { path: 'c:/ships/b.soh', said: ['A note.'] } });
    const r = await claudeOpen(d, T10, PATH);
    expect(log).not.toContain('closeTab 11');
    expect(r).toEqual({ ok: true, text: TEXT.claude.opened('c:/ships/b.soh', ['A note.']), tab: T11 });
  });

  it('a new tab closed before its page started answers with the tab-closed words', async () => {
    const { d } = deps({ ready: 'closed' });
    expect(await claudeOpen(d, T10, PATH)).toEqual({ ok: false, text: TEXT.claude.windowClosed });
  });
});

describe("Claude's new_design in tabs", () => {
  it('new_design on an edited tab makes one new tab and names the design there', async () => {
    const { d, log } = deps({ ready: { path: null, said: [] }, page: { ok: true, text: 'started' } });
    const r = await claudeNew(d, T10, 'Skiff');
    // The new tab's page has started before it hears the command (pre-flight F13).
    expect(log).toEqual(['openTab 1 null', 'ready 11', `page 11 ${JSON.stringify({ kind: 'new', name: 'Skiff' })}`, 'focusTab 11']);
    expect(r).toEqual({ ok: true, text: 'started', tab: T11 });
  });

  it('new_design from an untitled untouched tab makes a new tab, with or without a name', async () => {
    const named = deps({ page: { ok: true, text: 'started' } });
    expect(await claudeNew(named.d, T10, 'Skiff')).toEqual({ ok: true, text: 'started', tab: T11 });
    expect(named.log).toEqual(['openTab 1 null', 'ready 11', `page 11 ${JSON.stringify({ kind: 'new', name: 'Skiff' })}`, 'focusTab 11']);
    const plain = deps();
    await claudeNew(plain.d, T10);
    expect(plain.log).toEqual(['openTab 1 null', 'ready 11', `page 11 ${JSON.stringify({ kind: 'new' })}`, 'focusTab 11']);
  });

  it('a new tab whose page refused the command is closed', async () => {
    const { d, log } = deps({ page: { ok: false, text: 'no' } });
    expect(await claudeNew(d, T10)).toEqual({ ok: false, text: 'no' });
    expect(log.at(-1)).toBe('closeTab 11');
  });
});

describe("Claude's open_design and new_design in a window with no tab", () => {
  const W3 = asWin(3);

  it('claudeOpenIn opens the file in a new tab of the window given, and marks it the one used last', async () => {
    const { d, log } = deps({ ready: { path: PATH, said: ['A note.'] } });
    expect(await claudeOpenIn(d, W3, PATH)).toEqual({ ok: true, text: TEXT.claude.opened(PATH, ['A note.']), tab: T11 });
    expect(log).toEqual([`openTab 3 ${PATH}`, 'ready 11', 'focusTab 11']);
  });

  it('claudeOpenIn switches to a tab that has the file, in any window', async () => {
    const { d, log } = deps({ holders: { [PATH]: T20 } });
    expect(await claudeOpenIn(d, W3, PATH)).toEqual({ ok: true, text: TEXT.claude.switchedTo(PATH), tab: T20 });
    expect(log).toEqual(['focusTab 20']);
  });

  it('claudeOpenIn closes the tab it made when the open failed, and says why', async () => {
    const { d, log } = deps({ ready: { path: null, said: ['The file is missing.'] } });
    const r = await claudeOpenIn(d, W3, PATH);
    expect(log).toEqual([`openTab 3 ${PATH}`, 'ready 11', 'closeTab 11']);
    expect(r).toEqual({ ok: false, text: TEXT.claude.openFailed(['The file is missing.']) });
    // Closed before its page started: the tab-closed words.
    expect(await claudeOpenIn(deps({ ready: 'closed' }).d, W3, PATH)).toEqual({ ok: false, text: TEXT.claude.windowClosed });
  });

  it('claudeNewIn makes one tab in the window given, names the design there once its page has started, and closes it on a refusal', async () => {
    const { d, log } = deps({ page: { ok: true, text: 'started' } });
    expect(await claudeNewIn(d, W3, 'Skiff')).toEqual({ ok: true, text: 'started', tab: T11 });
    expect(log).toEqual(['openTab 3 null', 'ready 11', `page 11 ${JSON.stringify({ kind: 'new', name: 'Skiff' })}`, 'focusTab 11']);
    const plain = deps();
    await claudeNewIn(plain.d, W3);
    expect(plain.log[2]).toBe(`page 11 ${JSON.stringify({ kind: 'new' })}`);
    const refused = deps({ page: { ok: false, text: 'no' } });
    expect(await claudeNewIn(refused.d, W3)).toEqual({ ok: false, text: 'no' });
    expect(refused.log.at(-1)).toBe('closeTab 11');
  });
});

describe("main's wiring of Claude's target and its start in an empty window", () => {
  const W3 = asWin(3);

  it('startIn answers with window words, and does nothing, when the empty window closed while the call waited its turn', async () => {
    const { d, log } = deps({ page: { ok: true, text: 'started' } });
    expect(await claudeStartIn(d, () => false, W3, { kind: 'new' })).toEqual({ ok: false, text: TEXT.claude.emptyWindowClosed });
    expect(await claudeStartIn(d, () => false, W3, { kind: 'open', path: PATH })).toEqual({ ok: false, text: TEXT.claude.emptyWindowClosed });
    expect(log).toEqual([]);
    // Still open: new_design and open_design go to claudeNewIn and claudeOpenIn.
    expect(await claudeStartIn(d, (w) => w === W3, W3, { kind: 'new', name: 'Skiff' })).toEqual({ ok: true, text: 'started', tab: T11 });
    expect(log[0]).toBe('openTab 3 null');
    const opening = deps({ ready: { path: PATH, said: [] } });
    expect(await claudeStartIn(opening.d, () => true, W3, { kind: 'open', path: PATH })).toEqual({ ok: true, text: TEXT.claude.opened(PATH), tab: T11 });
  });

  it("the target is null until the handlers know its window, and while they don't know its tab; an empty window is passed on as empty", () => {
    const known = (wins: WinId[], tabs: TabId[]) => ({ hasWin: (w: WinId) => wins.includes(w), hasTab: (t: TabId) => tabs.includes(t) });
    expect(checkedTarget(null, known([W1], [T10]))).toBeNull();
    expect(checkedTarget({ win: W1, tab: T10 }, known([W1], [T10]))).toEqual({ win: W1, tab: T10 });
    expect(checkedTarget({ win: W1, tab: null }, known([W1], []))).toEqual({ win: W1, tab: null });
    expect(checkedTarget({ win: W2, tab: null }, known([W1], []))).toBeNull();
    expect(checkedTarget({ win: W1, tab: T11 }, known([W1], [T10]))).toBeNull();
  });
});

describe("Claude's request_file_access box", () => {
  /** Tab 10 is shown in window 1, tab 11 hidden there; the box answers `response`. */
  function askDeps(response: number) {
    const log: string[] = [];
    const windows = new Map<TabId, WinId>([[T10, W1], [T11, W1]]);
    return {
      log,
      d: {
        windowOf: (t: TabId) => windows.get(t) ?? null,
        activeOf: () => T10,
        showForDialog: (t: TabId) => void log.push(`showForDialog ${t}`),
        box: async (w: WinId | null, o: Electron.MessageBoxOptions) => {
          log.push(`box ${w} ${o.message}`);
          return response;
        },
      },
    };
  }

  it("for a hidden tab shows it and brings its window forward, then asks over that window", async () => {
    const { d, log } = askDeps(0);
    expect(await askFileAccess(d, T11, 'May I?')).toBe('accept');
    expect(log).toEqual(['showForDialog 11', 'box 1 May I?']);
  });

  it('for the shown tab asks over its window, and anything but Allow reads as Keep it closed', async () => {
    const { d, log } = askDeps(1);
    expect(await askFileAccess(d, T10, 'May I?')).toBe('decline');
    expect(log).toEqual(['box 1 May I?']);
  });
});
