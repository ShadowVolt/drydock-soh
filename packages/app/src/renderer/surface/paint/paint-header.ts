// SPDX-License-Identifier: MIT
// The Surface header's two groups for textures painted in layers (Surface C Task 18B, from the plan's Task 7): the boxed
// [Source | Game] switch and Commit now. They show only while the design has a texture painted in layers, so a design
// with none keeps its header as it was. Source shows the layers as they are, Game the sheet the game gets; Commit now
// draws the changed textures' layers onto their sheets as one undo step, and is gray, with its reason as the tooltip,
// when every sheet matches its layers.
//
// Prior art: a raster editor's "view merged result" against "flatten", and a build tool's button that is gray when it is up to date.
import { TEXT } from '../../../shared/text';
import { headerButton, labelledGroup, segGroup } from '../header-groups';
import type { SheetMode } from './sheet-view';

export interface PaintHeaderDeps {
  /** Whether any texture is painted in layers: the groups show then. */
  has(): boolean;
  mode(): SheetMode;
  setMode(m: SheetMode): void;
  /** What Commit now would do: how many sheets are due, and whether a commit is running. */
  commit(): { readonly due: number; readonly busy: boolean; readonly checking: boolean };
  commitNow(): void;
  /** Words naming keys in a tooltip, as the keymap has them. */
  keyed?(text: string): string;
}

export class PaintHeader {
  /** The groups to put in the header, in order. */
  readonly elements: HTMLElement[];
  private readonly buttons: Record<SheetMode, HTMLButtonElement>;
  private readonly commit: HTMLButtonElement;
  private readonly label: HTMLElement;

  constructor(private readonly d: PaintHeaderDeps) {
    const t = TEXT.surface.layers.header;
    const k = d.keyed ?? ((x: string) => x);
    const make = (m: SheetMode): HTMLButtonElement => {
      const b = headerButton(t[m], k(t[`${m}Tip`]));
      b.dataset.view = m;
      b.addEventListener('click', () => {
        d.setMode(m);
        this.refresh();
      });
      return b;
    };
    this.buttons = { source: make('source'), game: make('game') };
    const view = labelledGroup('surface-header-sheet', t.sheet, this.buttons.source, this.buttons.game);
    view.dataset.group = 'sheet';
    this.commit = headerButton(t.commit, t.commitTip);
    this.commit.dataset.action = 'commit';
    this.label = this.commit.querySelector('.label') ?? this.commit;
    this.commit.addEventListener('click', () => {
      if (this.commit.disabled) return;
      d.commitNow();
    });
    const box = segGroup(t.commit);
    box.dataset.group = 'commit';
    box.append(this.commit);
    this.elements = [view, box];
    this.refresh();
  }

  /** Shows the view and what Commit now would do as they are now. */
  refresh(): void {
    const t = TEXT.surface.layers.header;
    const has = this.d.has();
    for (const e of this.elements) e.hidden = !has;
    const mode = this.d.mode();
    for (const m of ['source', 'game'] as const) {
      this.buttons[m].classList.toggle('on', mode === m);
      this.buttons[m].setAttribute('aria-pressed', String(mode === m));
    }
    const c = this.d.commit();
    // Gray, with its reason as the tooltip, when there is nothing to draw; busy, with the words for what it is doing, while it runs.
    const off = c.busy || (c.due === 0 && !c.checking);
    this.commit.disabled = off;
    this.commit.setAttribute('aria-busy', String(c.busy));
    this.commit.title = c.busy ? t.committingTip : c.due === 0 ? (c.checking ? t.checkingTip : t.nothingTip) : t.commitTip;
    this.label.textContent = c.busy ? t.committing : t.commit;
  }
}
