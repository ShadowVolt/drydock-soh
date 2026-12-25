// SPDX-License-Identifier: MIT
// What Electron 45 does with a window's child views (design tabs plan, Task 1). Launches the probe in view-probe/ (a
// plain Electron main, no app code, no build needed): window A with views a1 and a2 under a 30 px strip, window B with
// view b1, every page view-probe/page.html. Each test prints "ANSWER <key> <value>".
//
// PINNED answers hold on every machine, so a later Electron that changes one fails here first. REPORTED answers depend
// on the OS and the desktop (who may take the foreground, how many renderer processes Chromium allows), so they are
// printed and never asserted. Answers on Electron 45.3.4, Windows 10 and Linux under xvfb (the Linux machine), and the
// tasks each steers:
//   Q1  fromWebContents       true   BrowserWindow.fromWebContents(view.webContents) names the view's window. Task 4
//                                    uses neither it nor getFocusedWindow; recorded for the next upgrade.
//   Q4  viewFocusEvent        true   a view's webContents fires 'focus' on webContents.focus(): Task 4's focus source.
//   Q5  beforeInput           true   before-input-event fires on a view's webContents for Ctrl+Tab: Task 5's keyForMain
//                                    takes Ctrl+Tab and Ctrl+Shift+Tab there.
//   Q5b pageGetsCtrlTab       true   the page in a view gets Ctrl+Tab as a keydown (Task 5's other route).
//   Q6  playwrightSeesViews   true   app.windows() lists a page per view: Task 4's smoke helper designPage finds them.
//   Q8  hiddenStopsFrames     false  after view.setVisible(false) the page still reads 'visible' and keeps drawing, so
//                                    Task 5 sends CHANNELS.shown and the viewport draws nothing while hidden. (Taken
//                                    off the window instead, the page stops drawing but still reads 'visible'.
//                                    Measured with Playwright attached.)
//   Q9  hiddenGetsNoInput     true   a view hidden while it held the focus loses it and gets no key input: Task 5 adds
//                                    no drop. The case fails as inconclusive if the view never had the focus. (Input
//                                    sent straight to the hidden view's own webContents is reported beside it.)
//   Reported: Q2 focusedWindow, Q3 windowFocusEvent, Q10 focusAfterRefocus (Task 4 tracks the focus itself either
//   way); Q7 separateProcesses (Task 7 checks getOSProcessId at run time; Task 9's Known limits); debugPortArg,
//   whether Playwright's launch already passes --remote-debugging-port (Task 4's route had Q6 been no).
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { BrowserWindow, WebContents, WebContentsView } from 'electron';
import { _electron as electron, type ElectronApplication } from 'playwright';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { HIDDEN, hideWindows, NEEDS_THE_SCREEN } from './hidden';
import { killTree, settledElectrons } from './leftover';

const PINNED = {
  fromWebContents: true,
  viewFocusEvent: true,
  beforeInput: true,
  pageGetsCtrlTab: true,
  playwrightSeesViews: true,
  hiddenStopsFrames: false,
  hiddenGetsNoInput: true,
} as const;
const REPORTED = ['focusedWindow', 'windowFocusEvent', 'focusAfterRefocus', 'separateProcesses', 'debugPortArg'] as const;

type Probe = { A: BrowserWindow; B: BrowserWindow; a1: WebContentsView; a2: WebContentsView; b1: WebContentsView; events: string[] };
type G = { probe?: Probe };

const MAIN = fileURLToPath(new URL('./view-probe/main.cjs', import.meta.url));
const RM = { recursive: true, force: true, maxRetries: 5, retryDelay: 200 } as const;

const answer = (key: string, value: unknown, detail?: unknown): void =>
  console.log(`ANSWER ${key} ${JSON.stringify(value)}${detail === undefined ? '' : `  (${JSON.stringify(detail)})`}`);
const pause = (ms: number): Promise<void> => new Promise((r) => setTimeout(r, ms));

// All of it asks what Electron and the system do with the focus, so none of it runs hidden.
describe.skipIf(HIDDEN)(`Electron child views (the view probe)${NEEDS_THE_SCREEN}`, () => {
  let app: ElectronApplication | null = null;
  let userData = '';

  /** True once `check` returns true, polled every 100 ms for at most `ms`; false if it never does. */
  const within = async (ms: number, check: () => Promise<boolean>): Promise<boolean> => {
    const until = Date.now() + ms;
    for (;;) {
      if (await check()) return true;
      if (Date.now() > until) return false;
      await pause(100);
    }
  };
  const events = (): Promise<string[]> => app!.evaluate(() => [...((globalThis as G).probe?.events ?? [])]);
  const clearEvents = (): Promise<void> => app!.evaluate(() => void (globalThis as G).probe!.events.splice(0));
  /** Runs `js` in view `name`'s page. */
  const inView = <T>(name: 'a1' | 'a2' | 'b1', js: string): Promise<T> =>
    app!.evaluate(({}, [n, code]) => (globalThis as G).probe![n as 'a1'].webContents.executeJavaScript(code) as Promise<T>, [name, js] as const);
  /** Which of the probe's webContents has the focus now, by isFocused(): "A shell", "a1", ... or "none". */
  const focusedName = (): Promise<string> =>
    app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      const all: [string, WebContents][] = [['A shell', p.A.webContents], ['a1', p.a1.webContents], ['a2', p.a2.webContents], ['B shell', p.B.webContents], ['b1', p.b1.webContents]];
      return all.filter(([, wc]) => wc.isFocused()).map(([n]) => n).join(',') || 'none';
    });

  beforeEach(async () => {
    userData = mkdtempSync(join(tmpdir(), 'drydock-view-probe-'));
    app = await electron.launch({
      args: [MAIN, ...(process.platform === 'linux' ? ['--no-sandbox'] : [])],
      env: { ...process.env, PROBE_USER_DATA: userData, PROBE_WATCH_PID: String(process.pid) },
    });
    await hideWindows(app);
    const ready = await within(30_000, () =>
      app!.evaluate(() => {
        const p = (globalThis as G).probe;
        return !!p && [p.A.webContents, p.B.webContents, p.a1.webContents, p.a2.webContents, p.b1.webContents].every((wc) => !wc.isLoading());
      }),
    );
    if (!ready) throw new Error('the probe did not load its pages in 30 s');
    // Every page has drawn once: requestAnimationFrame has run in each view.
    for (const v of ['a1', 'a2', 'b1'] as const) await within(5_000, async () => (await inView<number>(v, 'window.frames_')) > 0);
  });

  // No probe is left running, whatever the test did: closed if it answers, killed if not, then checked.
  afterEach(async ({ task }) => {
    const a = app;
    app = null;
    if (a) {
      const proc = a.process(); // gone from Playwright once closed
      await Promise.race([a.close().catch(() => undefined), pause(10_000)]);
      await killTree(proc);
    }
    const left = await settledElectrons();
    rmSync(userData, RM);
    expect(left, `"${task.name}": Electron still ran after the probe was closed`).toEqual([]);
  });

  it('BrowserWindow.fromWebContents on a child view names its window (Q1)', async () => {
    const got = await app!.evaluate(({ BrowserWindow }) => {
      const p = (globalThis as G).probe!;
      return { found: BrowserWindow.fromWebContents(p.a1.webContents)?.id ?? null, A: p.A.id };
    });
    const seen = got.found === got.A;
    answer('fromWebContents', seen, got);
    expect(seen).toBe(PINNED.fromWebContents);
  });

  it("a view's webContents fires focus on webContents.focus() (Q4)", async () => {
    await app!.evaluate(() => (globalThis as G).probe!.a2.webContents.focus());
    await pause(300);
    await clearEvents();
    await app!.evaluate(() => (globalThis as G).probe!.a1.webContents.focus());
    const seen = await within(2_000, async () => (await events()).includes('a1 wc focus'));
    answer('viewFocusEvent', seen, await events());
    expect(seen).toBe(PINNED.viewFocusEvent);
  });

  it("before-input-event fires on a view's webContents for Ctrl+Tab (Q5)", async () => {
    await clearEvents();
    await app!.evaluate(() => {
      const wc = (globalThis as G).probe!.a1.webContents;
      wc.sendInputEvent({ type: 'keyDown', keyCode: 'Tab', modifiers: ['control'] });
      wc.sendInputEvent({ type: 'keyUp', keyCode: 'Tab', modifiers: ['control'] });
    });
    const seen = await within(2_000, async () => (await events()).includes('a1 input Tab'));
    answer('beforeInput', seen, await events());
    expect(seen).toBe(PINNED.beforeInput);
  });

  it('the page in a view sees Ctrl+Tab as a keydown (Q5b)', async () => {
    await app!.evaluate(() => {
      const wc = (globalThis as G).probe!.a1.webContents;
      wc.sendInputEvent({ type: 'keyDown', keyCode: 'Tab', modifiers: ['control'] });
      wc.sendInputEvent({ type: 'keyUp', keyCode: 'Tab', modifiers: ['control'] });
    });
    const seen = await within(2_000, async () => (await inView<string[]>('a1', 'window.keys_')).includes('Tab+ctrl'));
    answer('pageGetsCtrlTab', seen, await inView<string[]>('a1', 'window.keys_'));
    expect(seen).toBe(PINNED.pageGetsCtrlTab);
  });

  it("Playwright's app.windows() lists the views' pages (Q6)", async () => {
    const names = (): string[] => app!.windows().map((w) => new URL(w.url()).searchParams.get('v') ?? '(other)');
    const seen = await within(5_000, async () => ['a1', 'a2', 'b1'].every((v) => names().includes(v)));
    answer('playwrightSeesViews', seen, names());
    expect(seen).toBe(PINNED.playwrightSeesViews);
  });

  it('two views on the same file:// page: their processes, and one crashing (Q7)', async () => {
    const pids = await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      return [p.a1.webContents.getOSProcessId(), p.a2.webContents.getOSProcessId()];
    });
    const separate = pids[0] !== pids[1];
    await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      p.a2.webContents.once('render-process-gone', (_e, d) => p.events.push(`a2 gone ${d.reason}`));
      p.a2.webContents.forcefullyCrashRenderer();
    });
    const gone = await within(10_000, async () => (await events()).some((e) => e.startsWith('a2 gone')));
    const survives = await Promise.race([inView<number>('a1', '1 + 1').then((v) => v === 2, () => false), pause(5_000).then(() => false)]);
    answer(REPORTED[3], separate, { a1SurvivesCrash: survives });
    expect(gone, 'the crashed view reported render-process-gone').toBe(true);
    // Holds either way: a view in its own process keeps answering when the other crashes.
    expect(!separate || survives, 'a1 in its own process stopped answering when a2 crashed').toBe(true);
  });

  it('a hidden view stops drawing and starts again when shown (Q8)', async () => {
    const state = (): Promise<[string, number]> => inView<[string, number]>('a2', '[document.visibilityState, window.frames_]');
    const [, f0] = await state();
    await pause(500);
    const [shownState, f1] = await state();
    await app!.evaluate(() => (globalThis as G).probe!.a2.setVisible(false));
    await pause(300); // the hide reaches the renderer
    const [hiddenState, f2] = await state();
    await pause(600);
    const [, f3] = await state();
    await app!.evaluate(() => (globalThis as G).probe!.a2.setVisible(true));
    const resumed = await within(2_000, async () => (await state())[1] > f3);
    const [backState] = await state();
    // The pin is the two facts Task 5 rests on, read while hidden; whether it draws again once shown is reported.
    const seen = hiddenState === 'hidden' && f3 === f2;
    // For Task 5, not pinned: the same with the view taken off the window (removeChildView) instead of setVisible.
    await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      p.A.contentView.removeChildView(p.a2);
    });
    await pause(300);
    const [offState, g0] = await state();
    await pause(600);
    const [, g1] = await state();
    await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      p.A.contentView.addChildView(p.a2);
    });
    answer('hiddenStopsFrames', seen, {
      shown: [shownState, f1 - f0],
      hidden: [hiddenState, f3 - f2],
      back: [backState, resumed],
      removed: [offState, g1 - g0],
    });
    expect(seen).toBe(PINNED.hiddenStopsFrames);
  });

  it('a hidden view that held the focus gets no key input (Q9)', async () => {
    await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      p.A.focus();
      p.a2.webContents.focus();
    });
    await pause(300);
    const before = await focusedName();
    // Without this the answer would be true for the wrong reason: the keys below would go to the shell anyway.
    expect(before, 'inconclusive: a2 never had the focus (the OS kept the probe out of the foreground?)').toBe('a2');
    await app!.evaluate(() => (globalThis as G).probe!.a2.setVisible(false));
    await pause(300);
    const after = await focusedName();
    const keys0 = (await inView<string[]>('a2', 'window.keys_')).length;
    await clearEvents();
    // The keys go where the OS would send them: the focused webContents, or A's own page when none of A's has it.
    const target = await app!.evaluate(({ webContents }) => {
      const p = (globalThis as G).probe!;
      const mine = [p.A.webContents, p.a1.webContents, p.a2.webContents];
      const f = webContents.getFocusedWebContents();
      const wc = f && mine.includes(f) ? f : p.A.webContents;
      wc.sendInputEvent({ type: 'keyDown', keyCode: 'G' });
      wc.sendInputEvent({ type: 'char', keyCode: 'g' });
      wc.sendInputEvent({ type: 'keyUp', keyCode: 'G' });
      return wc === p.a2.webContents ? 'a2' : wc === p.a1.webContents ? 'a1' : 'A shell';
    });
    await pause(500);
    const ev = await events();
    const keys1 = (await inView<string[]>('a2', 'window.keys_')).length;
    const seen = !ev.some((e) => e.startsWith('a2 input')) && keys1 === keys0;
    // Reported, not pinned: input sent to the hidden view's own webContents, apart from where the focus went.
    await clearEvents();
    await app!.evaluate(() => {
      const wc = (globalThis as G).probe!.a2.webContents;
      wc.sendInputEvent({ type: 'keyDown', keyCode: 'H' });
      wc.sendInputEvent({ type: 'keyUp', keyCode: 'H' });
    });
    const direct = await within(1_000, async () => (await events()).some((e) => e.startsWith('a2 input')));
    const directPage = (await inView<string[]>('a2', 'window.keys_')).length > keys1;
    answer('hiddenGetsNoInput', seen, {
      focusedBefore: before,
      focusedAfterHide: after,
      sentTo: target,
      events: ev,
      sentToHiddenItself: { beforeInput: direct, page: directPage },
    });
    expect(seen).toBe(PINNED.hiddenGetsNoInput);
  });

  // Reported only: each depends on whether the OS lets the probe take the foreground.

  it('getFocusedWindow while a child view has the focus (Q2, reported)', async () => {
    await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      p.A.focus();
      p.a1.webContents.focus();
    });
    await pause(500);
    const got = await app!.evaluate(({ BrowserWindow }) => ({ focused: BrowserWindow.getFocusedWindow()?.id ?? null, A: (globalThis as G).probe!.A.id }));
    answer(REPORTED[0], got.focused === got.A, { ...got, focusedContents: await focusedName() });
  });

  it("the window's focus event when the focus moves into its view from another window (Q3, reported)", async () => {
    await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      p.B.focus();
      p.b1.webContents.focus();
    });
    await pause(500);
    await clearEvents();
    await app!.evaluate(() => (globalThis as G).probe!.a1.webContents.focus());
    const seen = await within(1_500, async () => (await events()).includes('A focus'));
    answer(REPORTED[1], seen, await events());
  });

  it('which webContents has the focus after the window loses and regains it (Q10, reported)', async () => {
    await app!.evaluate(() => {
      const p = (globalThis as G).probe!;
      p.A.focus();
      p.a1.webContents.focus();
    });
    await pause(300);
    const start = await focusedName();
    await app!.evaluate(() => (globalThis as G).probe!.A.blur());
    await pause(300);
    const blurred = await focusedName();
    await app!.evaluate(() => (globalThis as G).probe!.A.focus());
    await pause(500);
    const regained = await focusedName();
    await app!.evaluate(() => (globalThis as G).probe!.a1.webContents.focus());
    await pause(300);
    const refocused = await focusedName();
    answer(REPORTED[2], regained, { start, blurred, regained, afterA1Focus: refocused });
  });

  it("Playwright's launch arguments: a remote debugging port already? (Q6 route, reported)", async () => {
    // The probe prints its argv before Playwright hands over its output, so main's own copy is read here. Chromium's
    // switches may be left out of process.argv, so Chromium's own command line is asked as well.
    const got = await app!.evaluate(({ app: a }) => ({
      argv: process.argv,
      port: a.commandLine.hasSwitch('remote-debugging-port') ? a.commandLine.getSwitchValue('remote-debugging-port') : null,
    }));
    // Only the switches: the rest are paths.
    const switches = got.argv.filter((a) => a.startsWith('--'));
    const passed = got.port !== null || switches.some((a) => a.startsWith('--remote-debugging-port'));
    answer(REPORTED[4], passed, { argvSwitches: switches, commandLinePort: got.port });
    expect(got.argv.length, 'main has its argv').toBeGreaterThan(0);
  });
});
