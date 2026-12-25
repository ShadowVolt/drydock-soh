// SPDX-License-Identifier: MIT
// Tune: the Systems tab's sliders over the running ship. A slider's step is the design's own, one undo step a drag (systems/volume-rows.ts
// VolumeDrag); preview-mode.ts hears of it as of any other step and puts the new figures under the ship that flies. A module is another
// thing: the ship has to start anew for it, so its choice waits here until the user has read what that loses.
import type { StatusFn } from '../status-message';
import type { DocumentHost } from '../worker-host';
import type { Binding } from '../../shared/keys';
import { withKeys } from '../../shared/keys';
import { TEXT } from '../../shared/text';

/** The sliders as a part of their own (systems/volume-sliders.ts). */
export interface TuneSliders {
  readonly element: HTMLElement;
  /** The lines of the report that change and have no row of their own. */
  readonly changes: HTMLElement;
  /** Esc and the other keys while a drag or an open list has them; true when it took the key. */
  key(e: KeyboardEvent): boolean;
  busy(): boolean;
  beforeUndo(): Promise<void>;
  dispose(): void;
}
export type MakeSliders = (o: { host: () => DocumentHost; status: StatusFn; beforeModule: (change: () => void) => void }) => TuneSliders;

export interface TunePanelDeps {
  readonly parent: HTMLElement;
  readonly make: MakeSliders;
  host(): DocumentHost;
  keymap(): readonly Binding[];
  /** Makes the design's change and starts the ship anew with it. */
  startOver(change: () => void): void;
  undo(): void;
  redo(): void;
  /** Whether the enemy is one of the start's choices, and so there again after it. */
  enemyStays(): boolean;
}

export class TunePanel {
  private root: HTMLElement | null = null;
  private sliders: TuneSliders | null = null;
  private asking: HTMLElement | null = null;
  private told: HTMLElement | null = null;
  private free = false;

  constructor(private readonly d: TunePanelDeps) {}

  get open(): boolean {
    return this.root !== null;
  }

  show(): void {
    if (this.root) return;
    const root = document.createElement('div');
    root.className = 'play-tune';
    root.dataset.playControls = '';
    root.setAttribute('role', 'region');
    root.setAttribute('aria-label', TEXT.play.tune.title);
    root.classList.toggle('free', this.free);
    const head = document.createElement('h2');
    head.textContent = TEXT.play.tune.title;
    // Why a step was refused is said here: the status bar is out of sight.
    this.told = document.createElement('p');
    this.told.className = 'told';
    this.told.setAttribute('role', 'status');
    this.told.hidden = true;
    const body = document.createElement('div');
    body.className = 'tune-body';
    const status: StatusFn = (text, _kind, title) => this.say(text, title);
    this.sliders = this.d.make({ host: () => this.d.host(), status, beforeModule: (change) => this.ask(change) });
    body.append(this.sliders.element);
    const undo = this.button(TEXT.play.tune.undo, () => this.d.undo(), withKeys('{key:edit.undo}', this.d.keymap()));
    const redo = this.button(TEXT.play.tune.redo, () => this.d.redo(), withKeys('{key:edit.redo}', this.d.keymap()));
    const foot = document.createElement('div');
    foot.className = 'tune-foot';
    foot.append(undo, redo);
    root.append(head, this.told, body, this.sliders.changes, foot);
    this.root = root;
    this.d.parent.append(root);
  }

  /** A line of the sliders', or of the ship's that couldn't take a step; '' takes it off. */
  say(text: string, title = ''): void {
    if (!this.told) return;
    this.told.textContent = text;
    this.told.title = title;
    this.told.hidden = text === '';
  }

  /** The design went on by a step: that there was none to take back is no longer so. */
  stepped(): void {
    const t = TEXT.play.tune;
    if (this.told?.textContent === t.noUndo || this.told?.textContent === t.noRedo) this.say('');
  }

  cursorFree(on: boolean): void {
    this.free = on;
    this.root?.classList.toggle('free', on);
  }

  /** A key before anything else has it: the question's Esc, then a drag's or an open list's. */
  key(e: KeyboardEvent): boolean {
    // The question first: the list it came from is still open under it.
    if (e.code === 'Escape' && this.asking) {
      this.answer();
      return true;
    }
    return this.sliders?.key(e) ?? false;
  }

  busy(): boolean {
    return this.sliders?.busy() ?? false;
  }

  beforeUndo(): Promise<void> {
    return this.sliders?.beforeUndo() ?? Promise.resolve();
  }

  end(): void {
    this.sliders?.dispose();
    this.sliders = null;
    this.root?.remove();
    this.root = null;
    this.asking = null;
    this.told = null;
  }

  private ask(change: () => void): void {
    this.answer();
    const t = TEXT.play.tune;
    const box = document.createElement('div');
    box.className = 'tune-ask';
    box.setAttribute('role', 'alertdialog');
    const words = document.createElement('p');
    words.id = 'tune-ask-words';
    words.textContent = this.d.enemyStays() ? t.moduleKeepsEnemy : t.module;
    box.setAttribute('aria-labelledby', words.id);
    const yes = this.button(t.startOver, () => {
      this.answer();
      this.d.startOver(change);
    });
    box.append(words, yes, this.button(t.keep, () => this.answer()));
    this.asking = box;
    this.root?.querySelector('h2')?.after(box);
    yes.focus();
  }

  private answer(): void {
    this.asking?.remove();
    this.asking = null;
  }

  private button(text: string, run: () => void, title = ''): HTMLButtonElement {
    const b = document.createElement('button');
    b.type = 'button';
    b.textContent = text;
    b.title = title;
    b.addEventListener('click', run);
    return b;
  }
}
