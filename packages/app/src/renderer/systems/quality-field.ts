// SPDX-License-Identifier: MIT
// A field for a quality, 1 to 255: the one the figures are worked out at, and the design's own minimum.
import { el } from './dom';

export interface QualityField {
  /** The label with the field in it. */
  readonly element: HTMLLabelElement;
  readonly input: HTMLInputElement;
  /** Shows `q`; a field the user is typing in is left alone. */
  show(q: number): void;
}

/** `current` is what goes back into the field when what was typed is no quality. */
export function qualityField(cls: string, label: string, tip: string, commit: (q: number) => void, current: () => number | null): QualityField {
  const input = el('input', cls);
  input.type = 'number';
  input.min = '1';
  input.max = '255';
  input.addEventListener('change', () => {
    const n = Number(input.value);
    if (input.value.trim() === '' || !Number.isInteger(n) || n < 1 || n > 255) {
      // The person committed it, so the old value goes back on screen now, even while the field has the keys.
      const now = current();
      input.value = now === null ? '' : String(now);
      return;
    }
    commit(n);
  });
  // Enter leaves the field, as in the volume rows: the next Ctrl+Z is the window's, and the field shows what it undoes.
  input.addEventListener('keydown', (e: KeyboardEvent) => {
    if (e.key === 'Enter') input.blur();
  });
  const element = el('label', 'quality-row');
  element.title = tip;
  element.append(el('span', 'quality-name', label), input);
  return {
    element,
    input,
    show: (q) => {
      if (document.activeElement !== input) input.value = String(q);
    },
  };
}
