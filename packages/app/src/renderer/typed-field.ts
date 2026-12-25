// SPDX-License-Identifier: MIT
// What is typed in a field becomes a step of the design only when the field is left. A save has to have it all the same: Ctrl+S
// comes from inside the field, and File > Save doesn't take the focus from it. So a save leaves the field for the user and comes
// back, and a field that says so counts as unsaved work until then.

/** The fields that say whether they hold something typed that the design hasn't got. */
const fields = new Set<() => boolean>();
const listeners = new Set<() => void>();
let was = false;

/** Whether something is typed that would be a step if its field were left now. A field that can't say (the page's core has stopped) counts as one that has. */
export const typedNow = (): boolean =>
  [...fields].some((untaken) => {
    try {
      return untaken();
    } catch {
      return true;
    }
  });

/** Calls `fn` whenever that changes; returns what stops it. */
export function onTyped(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}

/** Looks again whether anything is typed, for who listens. */
export function typedChanged(): void {
  const now = typedNow();
  if (now === was) return;
  was = now;
  for (const fn of [...listeners]) fn();
}

/** `field` counts as unsaved work while `untaken` says so. Call it after the field's own listeners are on. */
export function holdsTyped(field: HTMLInputElement | HTMLTextAreaElement, untaken: () => boolean): void {
  fields.add(untaken);
  for (const e of ['input', 'change', 'blur']) field.addEventListener(e, typedChanged);
}

/** Makes what is typed in the field that has the focus part of the design, as a click elsewhere would, and gives the field the focus back. The edit is with the worker when this returns. */
export function takeTyped(): void {
  if (typeof document === 'undefined') return;
  const at = document.activeElement as HTMLInputElement | HTMLTextAreaElement | null;
  const tag = at?.tagName?.toUpperCase();
  if (!at || !(tag === 'TEXTAREA' || (tag === 'INPUT' && (at.type === 'text' || at.type === 'number')))) return;
  // A number field has no caret to ask for.
  const caret = at.type === 'number' ? null : ([at.selectionStart, at.selectionEnd] as const);
  at.blur();
  if (!at.isConnected) return;
  at.focus({ preventScroll: true });
  if (caret) at.setSelectionRange(caret[0], caret[1]);
}
