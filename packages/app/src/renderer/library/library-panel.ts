// SPDX-License-Identifier: MIT
// The Library panel (Systems S1 Task 8, after the 12-07 library plan's Task 6): a section under the project list, on Launch at the foot of its column, for the
// game library through the library hook. It shows the hook's state while it is open (and asks main for that status only
// then), lists the library with pictures after one Refresh, and offers Save to library…, Open from library… and Save to
// media…. Open and Save to media work in a design studio: said when clicked, nothing sent. A button is off while its
// request is out, so a double click is one request. What the game or the hook said is set as text, never as markup.
// Claude's tools ask through `ask`: the panel opens, says so, and nothing is sent until the user presses the button.
import type { DrydockBridge } from '../../shared/ipc';
import type { LibraryListView, LibraryOutcome, LibraryStatus } from '../../shared/library';
import { TEXT } from '../../shared/text';
import { el, pngDataUrl, setText } from '../systems/dom';
import type { StatusFn } from '../status-message';

export type LibraryPanelBridge = Pick<
  DrydockBridge,
  'libraryStatus' | 'libraryWant' | 'onLibraryStatus' | 'onLibrarySaid' | 'onLibraryListed' | 'libraryList' | 'libraryOpen' | 'libraryMediaSave' | 'libraryCancel'
>;

export interface LibraryPanelDeps {
  bridge: LibraryPanelBridge;
  status: StatusFn;
  /** The hook's state for the status bar, under `key`; null when the panel closes. */
  gameStatus(key: string, text: string | null): void;
  /** Save to library…: Finalize at its library step (Finalize first when the design changed). */
  saveToLibrary(): void;
  /** Choose hook folder…: the Preferences window. */
  openPreferences(): void;
}

export interface LibraryPanel {
  /**
   * Claude asks for an action: the panel opens and waits for the user's press. Null when the user chose not to. A refused
   * outcome says why nothing was sent when one is asked already, or the user pressed the other studio button instead.
   */
  ask(kind: 'open' | 'media'): Promise<LibraryOutcome | null>;
  dispose(): void;
}

function button(cls: string, text: string, on: () => void): HTMLButtonElement {
  const b = el('button', cls, text);
  b.type = 'button';
  b.addEventListener('click', () => on());
  return b;
}

class Panel implements LibraryPanel {
  private readonly bridge: LibraryPanelBridge;
  private readonly problemEl = el('p', 'library-problem');
  private readonly statusEl = el('p', 'library-status');
  private readonly chooseBtn: HTMLButtonElement;
  private readonly buttons = el('div', 'library-buttons');
  private readonly saveBtn: HTMLButtonElement;
  private readonly refreshBtn: HTMLButtonElement;
  private readonly openBtn: HTMLButtonElement;
  private readonly mediaBtn: HTMLButtonElement;
  private readonly askEl = el('p', 'claude-ask');
  private readonly dismissBtn: HTMLButtonElement;
  private readonly workingEl = el('p', 'library-working');
  private readonly cancelBtn: HTMLButtonElement;
  private readonly listText = el('p', 'library-list-text');
  private readonly listEl = el('ul', 'library-list');
  private readonly outcomeEl = el('div', 'library-outcome');
  private readonly outcomeText = el('p', 'outcome-text');
  private readonly outcomeLines = el('div', 'outcome-lines');

  private status: LibraryStatus | null = null;
  private busy = false;
  private working = '';
  private nextIsRefresh = false;
  private wanted = false;
  private offStatus: (() => void) | null = null;
  private readonly offs: (() => void)[] = [];
  private asking: { kind: 'open' | 'media'; resolve(o: LibraryOutcome | null): void } | null = null;

  constructor(
    private readonly root: HTMLElement & { open?: boolean },
    private readonly deps: LibraryPanelDeps,
  ) {
    this.bridge = deps.bridge;
    const summary = el('summary', 'library-title', TEXT.library.title);
    this.chooseBtn = button('choose-folder', TEXT.library.chooseFolder, () => deps.openPreferences());
    this.saveBtn = button('save', TEXT.library.saveButton, () => deps.saveToLibrary());
    this.refreshBtn = button('refresh', TEXT.library.refreshButton, () => void this.refresh());
    this.openBtn = button('open', TEXT.library.openButton, () => void this.studioAction('open'));
    this.mediaBtn = button('media', TEXT.library.mediaButton, () => void this.studioAction('media'));
    this.buttons.append(this.saveBtn, this.refreshBtn, this.openBtn, this.mediaBtn);
    this.dismissBtn = button('dismiss', TEXT.library.dismiss, () => this.dismiss());
    this.cancelBtn = button('cancel', TEXT.finalize.stopWaiting, () => void this.bridge.libraryCancel().catch(() => ''));
    this.outcomeEl.append(this.outcomeText, this.outcomeLines);
    this.listText.hidden = true;
    for (const e of [this.problemEl, this.chooseBtn, this.askEl, this.dismissBtn, this.workingEl, this.cancelBtn, this.outcomeEl]) e.hidden = true;
    this.listEl.hidden = true;
    const body = el('div', 'library-body');
    body.append(this.problemEl, this.chooseBtn, this.statusEl, this.buttons, this.askEl, this.dismissBtn, this.workingEl, this.cancelBtn, this.outcomeEl, this.listText, this.listEl);
    root.replaceChildren(summary, body);
    root.addEventListener('toggle', () => {
      if (root.open === true) this.opened();
      else this.closed();
    });
    this.offs.push(
      this.bridge.onLibrarySaid((t) => {
        if (!this.busy) return;
        this.working = t;
        this.draw();
      }),
      this.bridge.onLibraryListed((v) => this.showList(v)),
    );
    this.draw();
  }

  /** The panel is open: the hook's status is asked for, and shown here and in the status bar. */
  private opened(): void {
    if (this.wanted) return;
    this.wanted = true;
    this.bridge.libraryWant('panel', true);
    this.offStatus = this.bridge.onLibraryStatus((s, text) => this.setStatus(s, text));
    void this.bridge.libraryStatus().then((r) => this.wanted && this.setStatus(r.status, r.text), () => undefined);
  }

  private closed(): void {
    if (!this.wanted) return;
    this.wanted = false;
    this.bridge.libraryWant('panel', false);
    this.offStatus?.();
    this.offStatus = null;
    this.deps.gameStatus('panel', null);
  }

  private setStatus(s: LibraryStatus, text: string): void {
    this.status = s;
    setText(this.statusEl, text);
    this.deps.gameStatus('panel', text);
    this.draw();
  }

  private draw(): void {
    const s = this.status;
    const unavailable = s !== null && s.kind === 'unavailable';
    this.problemEl.hidden = !unavailable;
    if (unavailable) setText(this.problemEl, s.text);
    this.chooseBtn.hidden = !unavailable || (s.kind === 'unavailable' && s.text === TEXT.library.linux);
    this.statusEl.hidden = unavailable || s === null;
    this.buttons.hidden = unavailable;
    for (const b of [this.saveBtn, this.refreshBtn, this.openBtn, this.mediaBtn]) b.disabled = this.busy;
    setText(this.refreshBtn, this.nextIsRefresh ? TEXT.library.askAgain : TEXT.library.refreshButton);
    const studio = s !== null && s.kind === 'ready' && !s.inStudio;
    this.openBtn.title = studio ? TEXT.library.needsStudio : '';
    this.mediaBtn.title = studio ? TEXT.library.needsStudio : '';
    this.askEl.hidden = this.asking === null;
    this.dismissBtn.hidden = this.asking === null;
    if (this.asking) setText(this.askEl, TEXT.library.claudeAsks(this.asking.kind === 'open' ? TEXT.library.openButton : TEXT.library.mediaButton));
    this.workingEl.hidden = !this.busy || this.working === '';
    setText(this.workingEl, this.working);
    this.cancelBtn.hidden = !this.busy || this.working === '';
  }

  private showList(v: LibraryListView): void {
    this.nextIsRefresh = v.nextIsRefresh;
    this.listText.hidden = v.text === null;
    if (v.text !== null) setText(this.listText, v.text);
    this.listEl.hidden = v.designs.length === 0;
    this.listEl.replaceChildren(
      ...v.designs.map((d) => {
        const li = el('li', 'library-design');
        li.title = TEXT.library.listLine(d.name, d.state, d.architect);
        const pic = el('img', 'design-picture');
        pic.alt = '';
        if (d.thumbnail) pic.src = pngDataUrl(d.thumbnail);
        pic.hidden = d.thumbnail === null;
        li.append(pic, el('span', 'design-name', d.name), el('span', 'design-state', d.state), el('span', 'design-architect', d.architect));
        return li;
      }),
    );
    this.draw();
  }

  /** One Refresh: one list request. */
  private async refresh(): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    this.working = '';
    this.draw();
    try {
      this.showList(await this.bridge.libraryList(this.nextIsRefresh));
    } catch (e) {
      this.listText.hidden = false;
      setText(this.listText, e instanceof Error ? e.message : String(e));
    } finally {
      this.busy = false;
      this.draw();
    }
  }

  /** Open from library… and Save to media… work in a studio: outside one, the button says so and sends nothing. */
  private async studioAction(kind: 'open' | 'media'): Promise<void> {
    if (this.busy) return;
    const s = this.status;
    if (s !== null && s.kind === 'ready' && !s.inStudio) {
      this.deps.status(TEXT.library.needsStudio, 'problem');
      return;
    }
    if (this.asking && this.asking.kind !== kind) {
      const a = this.asking;
      this.asking = null;
      a.resolve({ kind: 'refused', text: TEXT.library.askInstead, lines: [] });
    }
    this.busy = true;
    this.working = TEXT.library.working;
    this.outcomeEl.hidden = true;
    this.draw();
    let out: LibraryOutcome;
    try {
      out = await (kind === 'open' ? this.bridge.libraryOpen() : this.bridge.libraryMediaSave());
    } catch (e) {
      out = { kind: 'refused', text: e instanceof Error ? e.message : String(e), lines: [] };
    }
    this.busy = false;
    this.working = '';
    setText(this.outcomeText, out.text);
    this.outcomeLines.replaceChildren(...out.lines.map((l) => el('p', 'outcome-line', l)));
    this.outcomeEl.hidden = false;
    this.draw();
    if (this.asking?.kind === kind) {
      const a = this.asking;
      this.asking = null;
      this.draw();
      a.resolve(out);
    }
  }

  ask(kind: 'open' | 'media'): Promise<LibraryOutcome | null> {
    if (this.asking) return Promise.resolve({ kind: 'refused', text: TEXT.library.askPending, lines: [] });
    return new Promise((resolve) => {
      this.asking = { kind, resolve };
      this.root.open = true;
      this.opened();
      this.draw();
    });
  }

  private dismiss(): void {
    const a = this.asking;
    this.asking = null;
    this.draw();
    a?.resolve(null);
  }

  dispose(): void {
    this.closed();
    for (const off of this.offs) off();
    this.dismiss();
  }
}

/** Mounts the panel into the `<details>` element `root`. */
export function mountLibraryPanel(root: HTMLElement, deps: LibraryPanelDeps): LibraryPanel {
  return new Panel(root, deps);
}
