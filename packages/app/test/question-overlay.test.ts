// SPDX-License-Identifier: MIT
// The in-app question over a window (main/question-overlay.ts, Task 12), with Electron stood in for: the page is a view
// over the whole window, on top and with the keys while it asks, and taken off with its renderer closed after. The
// caller gets the native box's answer for the same button, and the native box asks instead whenever no page can.
import { EventEmitter } from 'node:events';
import { beforeEach, describe, expect, it } from 'vitest';
import type { MessageBoxOptions } from 'electron';
import { QuestionOverlays, type OverlayParent, type OverlayView } from '../src/main/question-overlay';
import { choiceOf, connectBox, connectQuestion } from '../src/main/mcp-endpoint';
import { TEXT } from '../src/shared/text';

const tick = (): Promise<void> => new Promise((r) => setImmediate(r));
const settle = async (): Promise<void> => {
  for (let i = 0; i < 10; i++) await tick();
};

/** A question page's webContents: its load, its two calls (show, then answer), its focus and its crash. */
class FakeContents extends EventEmitter {
  static focused: FakeContents | null = null;
  destroyed = false;
  closed = false;
  load: 'ok' | 'fail' | 'never' = 'ok';
  /** What show answers: true once drawn; 'throw' as a page without the script would. */
  show: true | 'throw' | 'never' = true;
  shown: unknown = null;
  private answerWith: ((n: unknown) => void) | null = null;
  loaded: string | null = null;
  isDestroyed(): boolean {
    return this.destroyed;
  }
  loadFile(p: string): Promise<void> {
    this.loaded = p;
    if (this.load === 'fail') return Promise.reject(new Error('ERR_FILE_NOT_FOUND'));
    if (this.load === 'never') return new Promise(() => undefined);
    return Promise.resolve();
  }
  executeJavaScript(code: string): Promise<unknown> {
    if (code.includes('.show(')) {
      if (this.show === 'throw') return Promise.reject(new Error('drydockQuestion is not defined'));
      if (this.show === 'never') return new Promise(() => undefined);
      this.shown = JSON.parse(/\.show\(([\s\S]*)\)$/.exec(code)![1]!);
      return Promise.resolve(true);
    }
    return new Promise((r) => (this.answerWith = r));
  }
  /** The user clicks a button (or the page answers anything at all). */
  answer(n: unknown): void {
    this.answerWith?.(n);
  }
  focus(): void {
    FakeContents.focused = this;
  }
  close(): void {
    this.closed = true;
    this.destroyed = true;
  }
  crash(): void {
    this.emit('render-process-gone', {}, { reason: 'crashed' });
  }
}

class FakeView implements OverlayView {
  readonly webContents = new FakeContents();
  bounds: unknown = null;
  background: string | null = null;
  setBounds(b: unknown): void {
    this.bounds = b;
  }
  setBackgroundColor(c: string): void {
    this.background = c;
  }
}

class FakeParent extends EventEmitter {
  static next = 1;
  readonly id = FakeParent.next++;
  destroyed = false;
  focused = true;
  size = { x: 100, y: 50, width: 1280, height: 800 };
  readonly children: unknown[] = [];
  /** The window's own page (a shell's strip, the Preferences page). */
  webContents: unknown = new FakeContents();
  readonly contentView = {
    children: this.children,
    addChildView: (v: unknown) => {
      const i = this.children.indexOf(v);
      if (i >= 0) this.children.splice(i, 1);
      this.children.push(v);
    },
    removeChildView: (v: unknown) => void this.children.splice(this.children.indexOf(v), 1),
  };
  isDestroyed(): boolean {
    return this.destroyed;
  }
  isFocused(): boolean {
    return this.focused;
  }
  getContentBounds(): typeof this.size {
    return this.size;
  }
  destroy(): void {
    this.destroyed = true;
    this.emit('closed');
  }
}

const CLOSE_ASK: MessageBoxOptions = { type: 'question', message: 'Save changes to A before closing?', buttons: ['Save', "Don't save", 'Cancel'], cancelId: 2, defaultId: 0, noLink: true };

describe('the question over a window', () => {
  let views: FakeView[];
  let natives: { parent: unknown; opts: MessageBoxOptions }[];
  let nativeAnswer: number;
  let before: FakeContents;
  let logged: string[];
  let overlays: QuestionOverlays;
  let parent: FakeParent;
  /** Whether a question was up over the window each time the overlay said its questions changed. */
  let changes: { parent: unknown; up: boolean }[];
  /** Sets up each new view's page before it loads. */
  let setUp: (v: FakeView) => void;
  const asParent = (p: FakeParent): OverlayParent => p as unknown as OverlayParent;

  beforeEach(() => {
    views = [];
    natives = [];
    nativeAnswer = 1;
    logged = [];
    before = new FakeContents();
    FakeContents.focused = before;
    parent = new FakeParent();
    // What had the keys is a page in the window the question is over.
    parent.webContents = before;
    setUp = () => undefined;
    changes = [];
    overlays = new QuestionOverlays({
      page: '/app/dist/renderer/question.html',
      makeView: () => {
        const v = new FakeView();
        setUp(v);
        views.push(v);
        return v;
      },
      native: async (p, opts) => {
        natives.push({ parent: p, opts });
        return { response: nativeAnswer, checkboxChecked: false };
      },
      focused: () => FakeContents.focused,
      readyMs: 1000,
      log: (m) => void logged.push(m),
      changed: (p) => void changes.push({ parent: p, up: overlays.isUp(p) }),
    });
  });

  it('shows the page over the whole window, on top, see-through, with the keys; asks it the same question', async () => {
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    const v = views[0]!;
    expect(v.webContents.loaded).toBe('/app/dist/renderer/question.html');
    expect(parent.children.at(-1)).toBe(v);
    expect(v.bounds).toEqual({ x: 0, y: 0, width: 1280, height: 800 });
    expect(v.background).toBe('#00000000');
    expect(FakeContents.focused).toBe(v.webContents);
    expect(v.webContents.shown).toEqual({ type: 'question', message: CLOSE_ASK.message, buttons: CLOSE_ASK.buttons, defaultId: 0, cancelId: 2 });
    expect(overlays.isUp(asParent(parent))).toBe(true);
    // It follows the window's size.
    parent.size = { x: 0, y: 0, width: 900, height: 600 };
    parent.emit('resize');
    expect(v.bounds).toEqual({ x: 0, y: 0, width: 900, height: 600 });

    v.webContents.answer(1);
    expect(await asked).toEqual({ response: 1, checkboxChecked: false });
    expect(natives).toEqual([]);
    // Taken off, its renderer closed, and the keys back where they were.
    expect(parent.children).toEqual([]);
    expect(v.webContents.closed).toBe(true);
    expect(overlays.isUp(asParent(parent))).toBe(false);
    expect(FakeContents.focused).toBe(before);
    expect(parent.listenerCount('resize')).toBe(0);
  });

  it("each button's answer is its own index; anything else the page says is the cancel button's", async () => {
    for (const [said, got] of [
      [0, 0],
      [2, 2],
      [3, 2],
      [-1, 2],
      [1.5, 2],
      ['0', 2],
      [null, 2],
    ] as const) {
      const asked = overlays.ask(asParent(parent), CLOSE_ASK);
      await settle();
      views.at(-1)!.webContents.answer(said);
      expect((await asked).response, String(said)).toBe(got);
    }
  });

  it("a page that can't load, never draws, or lacks its script: the native box asks instead, over the same window", async () => {
    for (const how of ['fail', 'throw'] as const) {
      natives = [];
      setUp = (v) => {
        if (how === 'fail') v.webContents.load = 'fail';
        else v.webContents.show = 'throw';
      };
      const asked = overlays.ask(asParent(parent), CLOSE_ASK);
      const v = views.at(-1)!;
      expect(await asked, how).toEqual({ response: 1, checkboxChecked: false });
      expect(natives, how).toEqual([{ parent, opts: CLOSE_ASK }]);
      expect(parent.children, how).toEqual([]);
      expect(v.webContents.closed, how).toBe(true);
      expect(overlays.isUp(asParent(parent)), how).toBe(false);
    }
    expect(logged.length).toBeGreaterThan(0);
  });

  it('a page that does not draw within its time: the native box asks, and the page is taken off', async () => {
    const quick = new QuestionOverlays({
      page: 'q.html',
      makeView: () => {
        const v = new FakeView();
        v.webContents.load = 'never';
        views.push(v);
        return v;
      },
      native: async (p, opts) => (natives.push({ parent: p, opts }), { response: 0, checkboxChecked: false }),
      focused: () => null,
      readyMs: 5,
      log: () => undefined,
    });
    expect(await quick.ask(asParent(parent), CLOSE_ASK)).toEqual({ response: 0, checkboxChecked: false });
    expect(natives).toHaveLength(1);
    expect(views[0]!.webContents.closed).toBe(true);
  });

  it('a page that stops while it asks: the native box asks the question again', async () => {
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    views[0]!.webContents.crash();
    expect(await asked).toEqual({ response: 1, checkboxChecked: false });
    expect(natives).toEqual([{ parent, opts: CLOSE_ASK }]);
    expect(parent.children).toEqual([]);
  });

  it("a window already gone gets the native box with no window; a window that closes while asked answers Cancel", async () => {
    const gone = new FakeParent();
    gone.destroyed = true;
    expect(await overlays.ask(asParent(gone), CLOSE_ASK)).toEqual({ response: 1, checkboxChecked: false });
    expect(natives).toEqual([{ parent: null, opts: CLOSE_ASK }]);
    expect(views).toEqual([]);

    natives = [];
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    parent.destroy();
    expect(await asked).toEqual({ response: 2, checkboxChecked: false });
    expect(natives).toEqual([]);
    expect(views[0]!.webContents.closed).toBe(true);
  });

  it('two questions over one window stack: the newer on top with the keys, the older gets them back after', async () => {
    const first = overlays.ask(asParent(parent), { message: 'one', buttons: ['OK'] });
    await settle();
    const second = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    const [a, b] = views as [FakeView, FakeView];
    expect(parent.children).toEqual([a, b]);
    expect(FakeContents.focused).toBe(b.webContents);
    b.webContents.answer(0);
    expect((await second).response).toBe(0);
    expect(overlays.isUp(asParent(parent))).toBe(true);
    expect(FakeContents.focused).toBe(a.webContents);
    a.webContents.answer(0);
    expect((await first).response).toBe(0);
    expect(FakeContents.focused).toBe(before);
  });

  it('only its own window: another window is not blocked, and focus() and raise() act only where a question is up', async () => {
    const other = new FakeParent();
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    const v = views[0]!;
    expect(overlays.isUp(asParent(other))).toBe(false);
    expect(overlays.focus(asParent(other))).toBe(false);
    expect(overlays.raise(asParent(other))).toBe(false);
    // Something else took the keys in its window (a tab's page): they go back to the question.
    FakeContents.focused = before;
    expect(overlays.focus(asParent(parent))).toBe(true);
    expect(FakeContents.focused).toBe(v.webContents);
    // A view added over it (a tab Claude opened): raise puts the question back on top.
    const tab = {};
    parent.contentView.addChildView(tab);
    expect(parent.children.at(-1)).toBe(tab);
    expect(overlays.raise(asParent(parent))).toBe(true);
    expect(parent.children.at(-1)).toBe(v);
    // The window coming forward gives the question the keys.
    FakeContents.focused = before;
    parent.emit('focus');
    expect(FakeContents.focused).toBe(v.webContents);
    v.webContents.answer(2);
    await asked;
  });

  it("a window gone before its page's failure is noticed answers Cancel; no box asks about it", async () => {
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    // Destroyed with no closed event yet, then its page stops.
    parent.destroyed = true;
    views[0]!.webContents.crash();
    expect(await asked).toEqual({ response: 2, checkboxChecked: false });
    expect(natives).toEqual([]);
  });

  it('the keys go back only to a page of the same window: one in another window stays as it is', async () => {
    const elsewhere = new FakeContents();
    FakeContents.focused = elsewhere;
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    views[0]!.webContents.answer(2);
    await asked;
    expect(FakeContents.focused).toBe(views[0]!.webContents);
    // A tab view of the window counts as its own.
    const tab = { webContents: new FakeContents() };
    parent.contentView.addChildView(tab);
    FakeContents.focused = tab.webContents;
    const again = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    views[1]!.webContents.answer(2);
    await again;
    expect(FakeContents.focused).toBe(tab.webContents);
  });

  it("the keys don't go back to where they were when the window is no longer in front", async () => {
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    parent.focused = false;
    views[0]!.webContents.answer(2);
    await asked;
    expect(FakeContents.focused).toBe(views[0]!.webContents);
  });

  it("says when a question goes up and when it comes off, however it ends, so main grays and restores the menu's Quit and Close", async () => {
    const asked = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    expect(changes).toEqual([{ parent, up: true }]);
    views[0]!.webContents.answer(0);
    await asked;
    expect(changes).toEqual([{ parent, up: true }, { parent, up: false }]);
    // The window closed while asking: the question comes off, and nothing is left up over it.
    changes = [];
    const closing = overlays.ask(asParent(parent), CLOSE_ASK);
    await settle();
    parent.destroy();
    await closing;
    expect(changes).toEqual([{ parent, up: true }, { parent, up: false }]);
    // The page failing: the native box asks, and the overlay's question is off before it does.
    changes = [];
    const other = new FakeParent();
    setUp = (v) => void (v.webContents.load = 'fail');
    await overlays.ask(asParent(other), CLOSE_ASK);
    expect(changes).toEqual([{ parent: other, up: true }, { parent: other, up: false }]);
  });

  it('Preferences closing during a Connect Claude box answers Close', async () => {
    // Kept on purpose: the window and its box go together, and Close changes nothing (mcp-endpoint.ts connectQuestion).
    for (const platform of ['win32', 'linux'] as const) {
      const box = connectBox({ command: 'claude mcp add drydock', platform });
      const prefsWin = new FakeParent();
      const asked = overlays.ask(asParent(prefsWin), connectQuestion(box, TEXT.claude.connectTitle, TEXT.claude.isOn));
      await settle();
      prefsWin.destroy();
      expect(choiceOf(box, (await asked).response)).toBe('close');
    }
  });
});
