// SPDX-License-Identifier: MIT
// DRYDOCK_SMOKE_HIDDEN=1: the windows of a smoke test's app are there and drawn as ever, but can't be seen and take neither the focus
// nor the mouse, for a run beside somebody's sleep or work. hidden-main.cjs does it, inside each Electron that is started from
// here on, as this file is read. Every electron.launch of the smoke tests is followed by hideWindows,
// hidden or not, which also has the tests' questions to main asked between main's own turns.
import { fileURLToPath } from 'node:url';
import { _electron as electron, type ElectronApplication, type Page } from 'playwright';

export const HIDDEN = process.env.DRYDOCK_SMOKE_HIDDEN === '1';
const MAIN = fileURLToPath(new URL('./hidden-main.cjs', import.meta.url)).replaceAll('\\', '/');
if (HIDDEN && !process.env.NODE_OPTIONS?.includes(MAIN)) {
  // Playwright takes NODE_OPTIONS from the app it starts, so there it is an argument; an Electron that something else starts has it by the environment.
  process.env.NODE_OPTIONS = `${process.env.NODE_OPTIONS ?? ''} --require "${MAIN}"`.trim();
  const launch = electron.launch.bind(electron);
  electron.launch = (o) => launch({ ...o, args: ['-r', MAIN, ...(o?.args ?? [])] });
}

/** Added to the title of a case that needs the system's own focus or pointer lock, and is left for a run when nobody is at the PC. */
export const NEEDS_THE_SCREEN = HIDDEN ? ' (skipped: it needs the real focus; run it without DRYDOCK_SMOKE_HIDDEN)' : '';

/**
 * From here on what a test asks in `a`'s main process runs in a turn of its own. Node's inspector takes Playwright's question in the
 * middle of whatever main is doing: asked for every page's address (webContents.getAllWebContents, getURL) while a new tab's view was
 * half made, Electron 45 read through a null pointer and the whole app was gone, code 0xC0000005. No user's app has an inspector.
 */
function askBetweenTurns(a: ElectronApplication): void {
  const ask = a.evaluate.bind(a) as (fn: unknown, arg: unknown) => Promise<unknown>;
  a.evaluate = ((fn: unknown, arg: unknown) =>
    ask(
      (electronApi: unknown, q: { code: string; arg: unknown }) =>
        new Promise((done, fail) => {
          setImmediate(() => {
            try {
              done(((0, eval)(`(${q.code})`) as (e: unknown, x: unknown) => unknown)(electronApi, q.arg));
            } catch (e) {
              fail(e);
            }
          });
        }),
      { code: String(fn), arg },
    )) as typeof a.evaluate;
}

/** Makes sure that `a` runs hidden when the run asks for it, and that no page of it is brought to the front. */
export async function hideWindows(a: ElectronApplication): Promise<void> {
  askBetweenTurns(a);
  if (!HIDDEN) return;
  if (!(await a.evaluate(({ BrowserWindow }) => 'getFocusedWindow' in BrowserWindow && Object.hasOwn(BrowserWindow.prototype, 'isFocused') && !/native code/.test(String(BrowserWindow.getFocusedWindow))))) {
    throw new Error('hidden-main.cjs is not in this Electron, so its windows would be seen');
  }
  const still = (p: Page): void => void (p.bringToFront = async () => undefined);
  a.on('window', still);
  a.windows().forEach(still);
  // Looked at once more a while after the start, when the windows a case opens are there.
  setTimeout(() => {
    a.evaluate(() => (globalThis as { reallyFocused?: string[] }).reallyFocused ?? []).then((l) => l.length && console.error(`HIDDEN: windows that really took the focus: ${l.join(', ')}`), () => undefined);
  }, 3_000).unref();
}
