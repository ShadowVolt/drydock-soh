// SPDX-License-Identifier: MIT
// The overlay note (Surface B Task 5, design 2026-12-14 §5.4): after an edit moved hull points and carried along a part
// lying just over the hull that nobody marked as an overlay (a Mesh plate, say), the view says so, part by part:
// "<part> followed the hull.", with Mark as overlay (it keeps following, rigidly at Parts level too) and Never follow
// (it stays put from now on), each one setOverlay step. Core says which parts in the change itself
// (ChangeEvent.overlays.followed, pre-flight ruling R23), so nothing here reads the notes' sentences; Claude reads the
// same as plain notes. The note goes at the next design edit that carries nothing, or with its close button; it shows on any
// tab, since any hull edit can carry a plate along.
//
// Prior art: an editor's inline "undo / keep" toast after an automatic change (a choice offered once, where the change
// happened, never a modal).
import * as api from '@drydock-soh/core/api';
import { questions } from '../../shared/questions';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import { commitEditsOrReport } from '../workspaces';
import { followedParts, overlayNoteRow } from '../view/view-notes';

export interface OverlayNoteDeps {
  host(): { readonly design: api.Design; edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null> };
  /** Where the note goes (the view's element). */
  parent: HTMLElement;
  /** Part `id`'s name as the outliner shows it. */
  name(id: number): string;
  status: StatusFn;
}

export class OverlayNote {
  private el: HTMLElement | null = null;
  private shown: number[] = [];
  /** A button's own setOverlay step is on its way: its change leaves the note to the button. */
  private marking = false;

  constructor(private readonly d: OverlayNoteDeps) {}

  /** The parts the note names now (none when it is closed). */
  get parts(): readonly number[] {
    return this.shown;
  }

  get element(): HTMLElement | null {
    return this.el;
  }

  /**
   * A step's change: shows the note for the parts it carried along unmarked, or puts it away when it carried none.
   * `inPlace`: the change is a save's own (the hull volume it stores, its committed paint; DocumentHost.inPlace), no edit.
   */
  changed(e: api.ChangeEvent | null, inPlace = false): void {
    // A companion step (a mark, a rename, a seam) moves no hull, so it neither carries a part nor puts the note away;
    // nor does a save.
    if (this.marking || inPlace || e?.kind === 'companion') return;
    const followed = followedParts(e as never);
    if (!followed.length) return this.close();
    const h = this.d.host();
    const { id: there } = questions.partTable({ design: h.design, companion: api.EMPTY_COMPANION });
    const parts = followed.filter((id) => there.includes(id));
    if (!parts.length) return this.close();
    this.show(parts);
  }

  private show(parts: number[]): void {
    this.close();
    this.shown = parts;
    const el = document.createElement('div');
    el.className = 'overlay-note';
    el.setAttribute('role', 'status');
    for (const id of parts) {
      const row = overlayNoteRow(this.d.name(id));
      const line = document.createElement('div');
      line.className = 'overlay-note-row';
      line.dataset.part = String(id);
      const text = document.createElement('span');
      text.textContent = row.text;
      line.append(text);
      for (const b of row.buttons) {
        const button = document.createElement('button');
        button.type = 'button';
        button.textContent = b.label;
        button.title = b.tip;
        button.dataset.mode = b.mode;
        button.addEventListener('click', () => void this.mark(id, b.mode));
        line.append(button);
      }
      el.append(line);
    }
    const close = document.createElement('button');
    close.type = 'button';
    close.className = 'close';
    close.textContent = '×';
    close.addEventListener('click', () => this.close());
    el.append(close);
    this.d.parent.append(el);
    this.el = el;
  }

  /** Mark as overlay ('follow') or Never follow ('never') for part `id`: one setOverlay step; its row goes. */
  async mark(id: number, mode: 'follow' | 'never'): Promise<boolean> {
    const t = TEXT.surface.uv.overlay.steps;
    const name = this.d.name(id);
    this.marking = true;
    let ok: boolean;
    try {
      ok = (await commitEditsOrReport(this.d.host() as never, mode === 'follow' ? t.mark(name) : t.never(name), [api.setOverlay(id, mode)], this.d.status)) === null;
    } finally {
      this.marking = false;
    }
    if (ok) {
      const left = this.shown.filter((x) => x !== id);
      if (left.length) this.show(left);
      else this.close();
    }
    return ok;
  }

  close(): void {
    this.el?.remove();
    this.el = null;
    this.shown = [];
  }
}
