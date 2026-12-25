// SPDX-License-Identifier: MIT
// The app's questions in its own colors (Task 12): each question main asks over a window is drawn by a page of its own
// (question.html) in a view laid over the window's whole content area, on top of the strip and the tab views, see-through
// where the page draws its dimmed backdrop. While it asks it holds the window's keys and takes its clicks, so it blocks
// that window and no other, as the native box did. The caller gets the native box's answer for the same button.
//
// When no page can ask, the native box does, so a question is never lost and never hangs:
// - the window is gone already: the native box, with no window;
// - the page doesn't load (did-fail-load rejects the load), or loads without its script (show throws), or hasn't drawn
//   the question within `readyMs` (a renderer that can't start): the view is taken off and the native box asks over
//   the window;
// - the page's renderer stops while it asks: the view is taken off and the native box asks the question again.
// A window that closes while asked (main closing it, the app ending) answers the cancel button: what it asked about went
// with it. That holds also when its page's end is noticed before the window's closed event.
//
// The page has no preload and no bridge: main shows the question and waits for the answer with executeJavaScript, and
// the page's own script (src/question/question.ts) answers with the index of the button pressed.
//
// Prior art: Electron's WebContentsView docs (a view added again goes on top; a view taken off keeps its renderer until
// webContents.close(); setBackgroundColor's alpha for a see-through view); VS Code draws its own dialogs over the window
// in the workbench's theme for the same reason, the native box ignoring the app's colors.
import type { MessageBoxOptions, MessageBoxReturnValue } from 'electron';
import { questionOf, type Question } from '../shared/question';

type Rect = { x: number; y: number; width: number; height: number };

/** What the overlay needs of a question view's webContents. */
export interface OverlayContents {
  isDestroyed(): boolean;
  loadFile(path: string): Promise<void>;
  executeJavaScript(code: string): Promise<unknown>;
  focus(): void;
  close(): void;
  on(event: 'render-process-gone', fn: () => void): unknown;
}

/** What the overlay needs of a question view (a WebContentsView). */
export interface OverlayView {
  readonly webContents: OverlayContents;
  setBounds(r: Rect): void;
  setBackgroundColor(c: string): void;
}

/** The events of the window a question is over that the overlay follows. */
type ParentEvent = 'resize' | 'maximize' | 'unmaximize' | 'restore' | 'enter-full-screen' | 'leave-full-screen' | 'show' | 'focus' | 'closed';
const LAYOUT_EVENTS: readonly ParentEvent[] = ['resize', 'maximize', 'unmaximize', 'restore', 'enter-full-screen', 'leave-full-screen', 'show'];

/** What the overlay needs of the window a question is over (a BrowserWindow). */
export interface OverlayParent {
  readonly id: number;
  isDestroyed(): boolean;
  isFocused(): boolean;
  getContentBounds(): Rect;
  /** The window's own page (a shell's strip, the Preferences page). */
  readonly webContents: unknown;
  readonly contentView: { addChildView(v: OverlayView): void; removeChildView(v: OverlayView): void; readonly children: readonly unknown[] };
  on(event: ParentEvent, fn: () => void): unknown;
  removeListener(event: ParentEvent, fn: () => void): unknown;
}

export interface QuestionOverlayDeps {
  /** question.html's path. */
  page: string;
  /** A new view for one question: sandboxed, isolated, no Node, no preload. */
  makeView(): OverlayView;
  /** The native box: over `parent`, or over no window when it is null. */
  native(parent: OverlayParent | null, opts: MessageBoxOptions): Promise<MessageBoxReturnValue>;
  /** The webContents with the keys now (webContents.getFocusedWebContents), given them back after. */
  focused(): { focus(): void; isDestroyed(): boolean } | null;
  /** How long the page has to load and draw the question before the native box asks instead (ms). */
  readyMs?: number;
  log(message: string): void;
  /**
   * Called after a question goes up over `parent` and after one comes off it, however it ended (answered, the page
   * failing, the window closing): main builds the menu again, so Quit and File › Close are grayed only while a question
   * is up over the menu's window (menu.ts MenuOptions.questionUp).
   */
  changed?(parent: OverlayParent): void;
}

/** One question up over a window. */
interface Up {
  view: OverlayView;
}

/** The see-through background the view starts with: the page draws its own dimmed backdrop. */
const SEE_THROUGH = '#00000000';

export class QuestionOverlays {
  /** The questions up over each window, by window id, the newest last (on top, with the keys). */
  private readonly up = new Map<number, Up[]>();

  constructor(private readonly d: QuestionOverlayDeps) {}

  /** Whether a question is up over `parent`. */
  isUp(parent: OverlayParent): boolean {
    return (this.up.get(parent.id)?.length ?? 0) > 0;
  }

  /** Gives the newest question over `parent` the keys; false when none is up there. */
  focus(parent: OverlayParent): boolean {
    const top = this.up.get(parent.id)?.at(-1);
    if (!top) return false;
    if (!top.view.webContents.isDestroyed()) top.view.webContents.focus();
    return true;
  }

  /** Puts the questions over `parent` back on top, oldest first (a view was added over them), and gives the newest the keys. */
  raise(parent: OverlayParent): boolean {
    const list = this.up.get(parent.id);
    if (!list?.length) return false;
    if (!parent.isDestroyed()) for (const u of list) parent.contentView.addChildView(u.view);
    return this.focus(parent);
  }

  /** Asks `opts` over `parent` in the app's own page, or the native box when no page can (see the file's comment). */
  async ask(parent: OverlayParent, opts: MessageBoxOptions): Promise<MessageBoxReturnValue> {
    if (parent.isDestroyed()) return this.d.native(null, opts);
    const q = questionOf(opts);
    // What had the keys, given them back after only when it is a page of this window: focusing a page of another window
    // would bring that window forward on Windows.
    const had = this.d.focused();
    const before = had !== null && ownPage(parent, had) ? had : null;
    const view = this.d.makeView();
    view.setBackgroundColor(SEE_THROUGH);
    const entry: Up = { view };
    const list = this.up.get(parent.id) ?? [];
    list.push(entry);
    this.up.set(parent.id, list);
    parent.contentView.addChildView(view);
    this.d.changed?.(parent);
    const layout = (): void => {
      if (parent.isDestroyed()) return;
      const b = parent.getContentBounds();
      view.setBounds({ x: 0, y: 0, width: Math.max(0, b.width), height: Math.max(0, b.height) });
    };
    layout();
    for (const e of LAYOUT_EVENTS) parent.on(e, layout);
    // The window coming forward: the keys go to the question, not to what had them in the window before.
    const toQuestion = (): void => void this.focus(parent);
    parent.on('focus', toQuestion);

    let outcome: 'native' | 'gone' | number;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let closed = (): void => undefined;
    try {
      outcome = await new Promise<'native' | 'gone' | number>((done) => {
        closed = () => done('gone');
        parent.on('closed', closed);
        view.webContents.on('render-process-gone', () => {
          this.d.log('the question page stopped; the system box asks instead');
          done('native');
        });
        timer = setTimeout(() => {
          this.d.log(`the question page didn't show within ${this.d.readyMs ?? 10_000} ms; the system box asks instead`);
          done('native');
        }, this.d.readyMs ?? 10_000);
        timer.unref?.();
        void (async () => {
          try {
            await view.webContents.loadFile(this.d.page);
            if (view.webContents.isDestroyed()) return done('native');
            view.webContents.focus();
            await view.webContents.executeJavaScript(`window.drydockQuestion.show(${JSON.stringify(q satisfies Question)})`);
            clearTimeout(timer);
            done(answerOf(await view.webContents.executeJavaScript('window.drydockQuestion.answer()'), q));
          } catch (e) {
            this.d.log(`the question page couldn't ask (${e instanceof Error ? e.message : String(e)}); the system box asks instead`);
            done('native');
          }
        })();
      });
    } finally {
      clearTimeout(timer);
      parent.removeListener('closed', closed);
      this.takeOff(parent, entry, layout, toQuestion, before);
    }
    // A window gone by now answers Cancel, whatever ended the page first (its renderer may stop, or the show call fail,
    // before the window's closed event): no box asks about a window that isn't there.
    if (outcome === 'gone' || parent.isDestroyed()) return { response: q.cancelId, checkboxChecked: false };
    if (outcome === 'native') return this.d.native(parent, opts);
    return { response: outcome, checkboxChecked: false };
  }

  /**
   * Takes a question's view off its window and closes its renderer; the keys go to the next question up there, or back
   * where they were before it asked while its window is still in front.
   */
  private takeOff(parent: OverlayParent, entry: Up, layout: () => void, toQuestion: () => void, before: ReturnType<QuestionOverlayDeps['focused']>): void {
    const list = this.up.get(parent.id) ?? [];
    const i = list.indexOf(entry);
    if (i >= 0) list.splice(i, 1);
    if (list.length === 0) this.up.delete(parent.id);
    for (const e of LAYOUT_EVENTS) parent.removeListener(e, layout);
    parent.removeListener('focus', toQuestion);
    if (!parent.isDestroyed()) parent.contentView.removeChildView(entry.view);
    if (!entry.view.webContents.isDestroyed()) entry.view.webContents.close();
    this.d.changed?.(parent);
    if (parent.isDestroyed()) return;
    if (this.focus(parent)) return;
    if (before && !before.isDestroyed() && parent.isFocused()) before.focus();
  }
}

/** Whether `wc` is `parent`'s own page or the page of one of its views (a tab). */
function ownPage(parent: OverlayParent, wc: unknown): boolean {
  return parent.webContents === wc || parent.contentView.children.some((v) => (v as { webContents?: unknown }).webContents === wc);
}

/** The page's answer as the caller gets it: a button's index, anything else the cancel button's. */
function answerOf(said: unknown, q: Question): number {
  return typeof said === 'number' && Number.isInteger(said) && said >= 0 && said < q.buttons.length ? said : q.cancelId;
}
