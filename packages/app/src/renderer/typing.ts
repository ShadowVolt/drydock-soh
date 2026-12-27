// SPDX-License-Identifier: MIT
// Which key presses belong to the field they were made in, and which are the window's shortcuts (app.ts). A slider takes
// the arrow keys but no text, so a chord pressed while it has the keys (Ctrl+Z after it was moved) is the window's. A menu of
// choices (a select) and a switch take no text either: Ctrl+Z there is the window's too, but they stay fields, so Ctrl+X cuts
// no part. All three are fields only while they were reached with Tab: used with the mouse, they leave the keys to the view (pressed-control.ts).
import { FIELD_CHORDS } from '../shared/keys';
import { leavesKeys } from './pressed-control';

/** Whether the element takes typed text, or keys of its own. */
function isEditable(t: EventTarget | null): boolean {
  if (!(t instanceof HTMLElement) || leavesKeys(t)) return false;
  return t instanceof HTMLInputElement || t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement || t.isContentEditable;
}

/** F1 to F24: no field types with them, so they are the window's from anywhere. Alt+F4 and the like are the system's. */
export const isFunctionKey = (e: KeyboardEvent): boolean => /^F\d+$/.test(e.code);

/** Whether a key press was made in a field, as the shortcuts count it: not a chord on a slider. */
export function inField(e: KeyboardEvent): boolean {
  if (!isEditable(e.target)) return false;
  return !((e.ctrlKey || e.metaKey) && e.target instanceof HTMLInputElement && e.target.type === 'range');
}

/** Whether a key press was made on a button or another control, whose Enter is its own. */
export const onControl = (e: KeyboardEvent): boolean =>
  e.target instanceof HTMLElement && e.target.matches('button, a[href], summary, [role="button"], [role="tab"], [role="menuitem"]');

/**
 * Whether a key press belongs to the text field it was typed in: any plain key but the function keys, and the editing chords (Ctrl or Meta
 * with Z, Y, A, C, X, V). File chords such as Ctrl+S stay the app's. Enter and Esc leave the field, after which
 * Ctrl+Z undoes the design. A select or a switch has no editing chords of its own.
 */
export function typingInField(e: KeyboardEvent): boolean {
  if (!inField(e) || isFunctionKey(e)) return false;
  if (!e.ctrlKey && !e.metaKey) return true;
  if (e.target instanceof HTMLSelectElement || (e.target instanceof HTMLInputElement && ['checkbox', 'radio'].includes(e.target.type))) return false;
  // The chords a field keeps for its own editing (FIELD_CHORDS, a fixed list in the keymap): undo, redo, select all, copy, cut, paste.
  return FIELD_CHORDS.chords.some((c) => c.code === e.code);
}
