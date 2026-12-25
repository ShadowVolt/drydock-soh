// SPDX-License-Identifier: MIT
// The note over the view after a form changed and something on it couldn't go along: the core's own words for each, and Show, which picks those parts.
// One message for the whole step. It goes with its close button, or with the next step on the design: an undo takes everything back anyway.
//
// Prior art: the note on parts that followed the hull (surface/overlay-note.ts), whose look it has.
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';

export class FormNote {
  private element: HTMLElement | null = null;

  constructor(private readonly parent: () => HTMLElement, private readonly pick: (parts: readonly number[]) => void) {}

  show(words: readonly string[], parts: readonly number[]): void {
    this.close();
    const t = TEXT.model.form.did;
    const note = (this.element = el('div', 'overlay-note form-note'));
    note.setAttribute('role', 'status');
    const head = el('div', 'overlay-note-row');
    const show = el('button', '', t.show);
    show.type = 'button';
    show.addEventListener('click', () => this.pick(parts));
    head.append(el('span', '', t.left(parts.length)), show);
    const close = el('button', 'close', '×');
    close.type = 'button';
    close.setAttribute('aria-label', TEXT.model.form.pane.close);
    close.addEventListener('click', () => this.close());
    note.append(head, ...[...new Set(words)].map((w) => el('div', 'form-note-why', w)), close);
    this.parent().append(note);
  }

  close(): void {
    this.element?.remove();
    this.element = null;
  }
}
