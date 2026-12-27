// SPDX-License-Identifier: MIT
// Claude's open_design and new_design in tabs: where the design goes is openTarget's call (tab-rules.ts), the same rule
// the user's own opens follow. A file open in another tab is shown there; its own file again goes through its page;
// anything else opens one new tab, so no tab is ever replaced. No Electron here: main passes the tabs in.
import { basename } from 'node:path';
import type { ClaudeFileCommand, PageReady, Question } from '../shared/ipc';
import type { StartCommand } from './mcp-backend';
import { TEXT } from '../shared/text';
import { openTarget } from './tab-rules';
import type { TabId, WinId } from './tabs';

export interface ClaudeOpenDeps {
  /** The tab with this file open or opening it, in any window (registry.findByPath, which compares paths as the system does). */
  holder(path: string): TabId | null;
  windowOf(tab: TabId): WinId | null;
  /** Shows the tab, brings its window forward and marks that window the one used last (TabWindows.focusTab): after a switch, and after a new tab opened the design. */
  focusTab(tab: TabId): void;
  /** A new tab at the end of `win`'s strip, shown, holding `file` as its start file (claimed and granted to it by main). */
  openTab(win: WinId, file: string | null): TabId;
  /** What the tab's page opened as it started; fails when the tab closes first. */
  ready(tab: TabId): Promise<PageReady>;
  /** Closes a tab: only ever one this call made. */
  closeTab(tab: TabId): void;
  /** A file command run by the tab's page, as the user's own File command (pageCalls.call). */
  page(tab: TabId, cmd: ClaudeFileCommand): Promise<{ ok: boolean; text: string }>;
}

/** The page's answer; `tab` is the tab the answer is about when it isn't the one Claude called. */
export interface ClaudeOpened {
  ok: boolean;
  text: string;
  tab?: TabId;
}

/** A new tab at the end of `win`'s strip, holding `file`, once its page has started; null when it closed first. */
async function newTabIn(d: ClaudeOpenDeps, win: WinId, file: string | null): Promise<{ tab: TabId; ready: PageReady } | null> {
  const made = d.openTab(win, file);
  const ready = await d.ready(made).catch(() => null);
  return ready === null ? null : { tab: made, ready };
}

/** A new tab in `tab`'s window, as newTabIn; null when `tab` went first too. */
async function newTabFrom(d: ClaudeOpenDeps, tab: TabId, file: string | null): Promise<{ tab: TabId; ready: PageReady } | null> {
  const win = d.windowOf(tab);
  return win === null ? null : newTabIn(d, win, file);
}

/** The file opened in a new tab `made`: its window comes forward, else the tab closes and the answer says why. */
function openedIn(d: ClaudeOpenDeps, made: { tab: TabId; ready: PageReady } | null, path: string): ClaudeOpened {
  if (made === null) return { ok: false, text: TEXT.claude.windowClosed };
  // Opened when the new tab holds the file: compared as the system compares paths (pre-flight F14), not as strings.
  if (d.holder(path) === made.tab) {
    // Its window comes forward and is the one used last, as a switch's: the calls after this one work there.
    d.focusTab(made.tab);
    return { ok: true, text: TEXT.claude.opened(made.ready.path ?? path, made.ready.said), tab: made.tab };
  }
  d.closeTab(made.tab);
  return { ok: false, text: made.ready.said.length ? TEXT.claude.openFailed(made.ready.said) : TEXT.claude.keptDesign };
}

/** new_design's page call on the new tab `made`, once its page has started; the tab closes when the page refuses. */
async function startedIn(d: ClaudeOpenDeps, made: { tab: TabId } | null, name?: string): Promise<ClaudeOpened> {
  if (made === null) return { ok: false, text: TEXT.claude.windowClosed };
  const r = await d.page(made.tab, name === undefined ? { kind: 'new' } : { kind: 'new', name });
  if (!r.ok) {
    d.closeTab(made.tab);
    return r;
  }
  d.focusTab(made.tab);
  return { ...r, tab: made.tab };
}

/** open_design's file step, from tab `tab` (the path already checked and allowed by checkedPath). */
export async function claudeOpen(d: ClaudeOpenDeps, tab: TabId, path: string): Promise<ClaudeOpened> {
  const to = openTarget({ from: tab, path, holder: d.holder(path) });
  if (to.kind === 'switch') {
    d.focusTab(to.tab);
    return { ok: true, text: TEXT.claude.switchedTo(path), tab: to.tab };
  }
  if (to.kind === 'here') return d.page(tab, { kind: 'open', path });
  // The file is the new tab's start file: main claims, reads and grants it to that tab, so no second openTarget runs.
  return openedIn(d, await newTabFrom(d, tab, path), path);
}

/**
 * open_design's file step in window `win` with no tab (the path already checked by that window's project rule): the
 * tab that has the file, in any window, is switched to; else a new tab in `win` holds it, as File › Open there does.
 */
export async function claudeOpenIn(d: ClaudeOpenDeps, win: WinId, path: string): Promise<ClaudeOpened> {
  const to = openTarget({ from: null, path, holder: d.holder(path) });
  if (to.kind === 'switch') {
    d.focusTab(to.tab);
    return { ok: true, text: TEXT.claude.switchedTo(path), tab: to.tab };
  }
  return openedIn(d, await newTabIn(d, win, path), path);
}

/** new_design's: a new tab (openTarget's rule for New), then the page call on it once it has started. */
export async function claudeNew(d: ClaudeOpenDeps, tab: TabId, name?: string): Promise<ClaudeOpened> {
  return startedIn(d, await newTabFrom(d, tab, null), name);
}

/** new_design's in window `win` with no tab: a new tab there, then the page call on it once it has started. */
export async function claudeNewIn(d: ClaudeOpenDeps, win: WinId, name?: string): Promise<ClaudeOpened> {
  return startedIn(d, await newTabIn(d, win, null), name);
}

/**
 * new_design or open_design in window `win` with no tab (the host's startIn): the window-closed words, and nothing
 * done, when the window went while the call waited its turn (`isOpen`); else claudeNewIn or claudeOpenIn.
 */
export async function claudeStartIn(d: ClaudeOpenDeps, isOpen: (win: WinId) => boolean, win: WinId, cmd: StartCommand): Promise<ClaudeOpened> {
  if (!isOpen(win)) return { ok: false, text: TEXT.claude.emptyWindowClosed };
  return cmd.kind === 'open' ? claudeOpenIn(d, win, cmd.path) : claudeNewIn(d, win, cmd.name);
}

/**
 * Claude's target (TabModel.claudeTarget) as the host is given it: null while the handlers don't know its window, or
 * know the window but not its tab (made or taken down this moment); a window with no tab is passed on as it is.
 */
export function checkedTarget(
  t: { win: WinId; tab: TabId | null } | null,
  known: { hasWin(win: WinId): boolean; hasTab(tab: TabId): boolean },
): { win: WinId; tab: TabId | null } | null {
  if (t === null || !known.hasWin(t.win)) return null;
  return t.tab === null || known.hasTab(t.tab) ? t : null;
}

/**
 * A question a tab asks as Claude's, with the line that says so and what Claude wants first, when it came up over
 * Claude's opening of `opening` or its finalize_design (`running`, what Claude asked of the tab); else null. A save's
 * questions say it themselves (document.ts).
 */
export function asClaudes(q: Question, opening: string | null, running: ClaudeFileCommand | null, design: string): Question | null {
  const file = opening ?? (running?.kind === 'open' ? running.path : null);
  const wants = file !== null ? TEXT.claude.wantsOpen(basename(file)) : running?.kind === 'finalize' || running?.kind === 'library-save' ? TEXT.claude.wantsFinalize(design) : null;
  return wants === null ? null : { ...q, title: TEXT.claude.asks, message: wants, detail: [q.message, ...(q.detail === undefined ? [] : [q.detail])].join('\n\n') };
}

export interface FileAskDeps {
  windowOf(tab: TabId): WinId | null;
  activeOf(win: WinId): TabId | null;
  /** Shows the tab and brings its window forward, restored if minimized (TabWindows.showForDialog). */
  showForDialog(tab: TabId): void;
  /** Shows the box over `win`'s window and answers the button chosen. */
  box(win: WinId | null, opts: Electron.MessageBoxOptions): Promise<number>;
}

/**
 * Claude's request_file_access question, over the design it is about: a hidden tab is shown and its window brought
 * forward first, as for the handlers' dialogs, so the box can't wait unseen behind another tab or a minimized window.
 */
export async function askFileAccess(d: FileAskDeps, tab: TabId, message: string): Promise<'accept' | 'decline'> {
  const win = d.windowOf(tab);
  if (win !== null && d.activeOf(win) !== tab) d.showForDialog(tab);
  const [first, ...rest] = message.split('\n\n');
  const response = await d.box(win, {
    type: 'question',
    title: TEXT.claude.asks,
    message: first!,
    ...(rest.length ? { detail: rest.join('\n\n') } : {}),
    buttons: [TEXT.claude.allowFile, TEXT.claude.keepClosed],
    defaultId: 1,
    cancelId: 1,
    noLink: true,
  });
  // Electron gives a box closed with Esc the cancel button's answer, so it reads as Keep it closed.
  return response === 0 ? 'accept' : 'decline';
}
