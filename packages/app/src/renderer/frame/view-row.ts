// SPDX-License-Identifier: MIT
// The row over the view: at its left end the tab's switch, then Object and Edit with what steers the
// tools (Symmetry, Pivot, Orientation, Snap, Proportional; not on Systems and Launch), then what the tab adds of its own, and at the right end the display
// switches as icons. The middle and the right end are the shared frame's (model/model-workspace.ts fillHeader).

/** What a tab puts in the row while it shows. */
export interface TabRowParts {
  /** At the left end: the tab's JobSwitch. */
  readonly start?: HTMLElement;
  /** Before the display switches. */
  readonly own?: readonly HTMLElement[];
  /** At the right end, after the display switches. */
  readonly end?: HTMLElement;
}

export class ViewRow {
  readonly element = document.createElement('div');
  private readonly start = document.createElement('div');
  private readonly own = document.createElement('div');
  private readonly end = document.createElement('div');

  constructor() {
    this.element.id = 'model-header';
    this.start.className = 'row-start';
    this.own.className = 'row-own';
    this.end.className = 'row-own';
    this.element.append(this.start, this.own, this.end);
  }

  /** The frame's own groups: `tools` after the switch, `display` at the right end. */
  fill(tools: readonly HTMLElement[], display: readonly HTMLElement[]): void {
    this.element.replaceChildren(this.start, ...tools, this.own, ...display, this.end);
  }

  /** Puts a tab's things in the row; the answer takes them out as the tab leaves. */
  put(p: TabRowParts): () => void {
    this.start.replaceChildren(...(p.start ? [p.start] : []));
    this.own.replaceChildren(...(p.own ?? []));
    this.end.replaceChildren(...(p.end ? [p.end] : []));
    return () => {
      if (p.start?.parentElement === this.start) p.start.remove();
      if (p.end?.parentElement === this.end) p.end.remove();
      for (const el of p.own ?? []) if (el.parentElement === this.own) el.remove();
    };
  }
}
