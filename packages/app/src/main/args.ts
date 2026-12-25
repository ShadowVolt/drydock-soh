// SPDX-License-Identifier: MIT
import { existsSync } from 'node:fs';
import { isAbsolute, resolve } from 'node:path';

/**
 * The design a command line names: the last argument that is not a flag, ends in .soh (any case) and exists. The first
 * argument is the program. Dev launches pass "." (the app folder) and Playwright adds --inspect and
 * --remote-debugging-port; neither is a design. The first launch and a second launch's command line (passed on to the
 * running app) both go through here.
 */
export function fileFromArgv(argv: readonly string[], exists: (p: string) => boolean = existsSync): string | null {
  for (let i = argv.length - 1; i >= 1; i--) {
    const a = argv[i]!;
    if (a.startsWith('-') || !/\.soh$/i.test(a)) continue;
    if (exists(a)) return a;
  }
  return null;
}

/** What a second launch of Drydock asks of the running app: a design from its command line, or a new window. */
export type SecondLaunch = { kind: 'file'; path: string } | { kind: 'window' };

/**
 * Reads a second launch's command line (Electron's second-instance argv, Chromium's own switches included, and the
 * folder it was started in). A relative path is from that folder. A design named but missing asks for a window, as no
 * design does. Prior art: Chrome and VS Code open a new window when a second launch names nothing.
 */
export function secondLaunch(argv: readonly string[], cwd: string, exists: (p: string) => boolean): SecondLaunch {
  const at = (p: string): string => (isAbsolute(p) ? p : resolve(cwd, p));
  const file = fileFromArgv(argv, (p) => exists(at(p)));
  return file === null ? { kind: 'window' } : { kind: 'file', path: at(file) };
}

/** What onSecondLaunch does in the running app. Both run at once: a question up in another window never holds them. */
export interface SecondLaunchDeps {
  exists(p: string): boolean;
  /** The design in a new window, or the tab that has it shown. */
  openFile(path: string): void;
  /** A new window with no tab, shown and focused. */
  openWindow(): void;
}

/** The second-instance handler: a design in the command line opens; with none, a new empty window. Nothing waits. */
export function onSecondLaunch(argv: readonly string[], cwd: string, d: SecondLaunchDeps): void {
  const l = secondLaunch(argv, cwd, d.exists);
  if (l.kind === 'file') d.openFile(l.path);
  else d.openWindow();
}
