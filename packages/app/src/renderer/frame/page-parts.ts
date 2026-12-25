// SPDX-License-Identifier: MIT
// What of a tab works for the page's whole life, whatever tab shows: its commands, its tools, its editor beside the view. A module
// says so once, as it is loaded, and app.ts starts it before the first tab shows, so app.ts needn't know of it.
import type { WorkspaceContext } from '../workspaces';

/** What a part may take besides the tab on show. Each is asked before the tab is, the newest part first. */
export interface PageTaker {
  /** A key press: true when it took it. */
  key?(e: KeyboardEvent): boolean;
  keyUp?(e: KeyboardEvent): void;
  /** Whether it is in the middle of something that no command may cut into. */
  busy?(): boolean;
  /** Resolves once the edits it asked for are made: an undo waits for it. */
  beforeUndo?(): Promise<void>;
}

const starts: ((ctx: WorkspaceContext) => void)[] = [];
const takers: PageTaker[] = [];

/** `start` runs once, with the page's context, before the first tab shows. */
export function onPageStart(start: (ctx: WorkspaceContext) => void): void {
  starts.push(start);
}
/** app.ts, once the context is made. */
export function startPage(ctx: WorkspaceContext): void {
  for (const start of starts.splice(0)) start(ctx);
}

/** `t` is asked from now on; the answer takes it out. */
export function takeKeys(t: PageTaker): () => void {
  takers.unshift(t);
  return () => {
    const i = takers.indexOf(t);
    if (i >= 0) takers.splice(i, 1);
  };
}

/** All of them as one, for app.ts. */
export const pageTakers = {
  key: (e: KeyboardEvent): boolean => takers.some((t) => t.key?.(e) ?? false),
  keyUp: (e: KeyboardEvent): void => {
    for (const t of [...takers]) t.keyUp?.(e);
  },
  busy: (): boolean => takers.some((t) => t.busy?.() ?? false),
  beforeUndo: async (): Promise<void> => {
    for (const t of [...takers]) await t.beforeUndo?.();
  },
};
