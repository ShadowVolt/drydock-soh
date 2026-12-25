// SPDX-License-Identifier: MIT
// The app's questions in its own colors (Task 12): what main asks with Electron's message box options, as the question
// page (question.html, src/question/question.ts) draws it over a window. The caller gets back the same answer the
// native box gave: each button's index, the cancel button's for Esc, with Electron's defaults where an option is left
// out. The keys answer as the native box's do. No DOM and no Electron here: the page and main (main/question-overlay.ts)
// both use it.
//
// Prior art: the WAI-ARIA alertdialog pattern (focus kept on the dialog's buttons, Tab wrapping round them, Esc to
// cancel, the focus given back afterwards); Windows' message box (the default button has the focus, Enter presses the
// focused button, an & in a label marks its access key, which works with or without Alt).
import { TEXT } from './text';

export type QuestionType = 'none' | 'info' | 'error' | 'question' | 'warning';

/** A question as the page draws it. */
export interface Question {
  type: QuestionType;
  message: string;
  detail?: string;
  /** The box's title, shown over the message; left out, there is none (the native box showed the app's name). */
  title?: string;
  buttons: string[];
  /** The button with the focus at first. */
  defaultId: number;
  /** The button Esc answers. */
  cancelId: number;
}

/** The message box options a question is made from (Electron's MessageBoxOptions, the fields the app uses). */
export interface QuestionOptions {
  message: string;
  type?: QuestionType;
  detail?: string;
  title?: string;
  buttons?: string[];
  defaultId?: number;
  cancelId?: number;
  noLink?: boolean;
}

/**
 * The question for `o`, with Electron's defaults: no buttons is one OK button (as on Windows); a default id left out
 * or outside the buttons is the first button; a cancel id left out is the first button labelled Cancel or No, in any
 * case, else 1 when the default id given is 0 and there are two buttons or more, else 0 (Electron's dialog.ts rule).
 */
export function questionOf(o: QuestionOptions): Question {
  const buttons = o.buttons && o.buttons.length > 0 ? [...o.buttons] : [TEXT.buttons.ok];
  const inRange = (n: number | undefined): n is number => n !== undefined && Number.isInteger(n) && n >= 0 && n < buttons.length;
  let cancelId: number;
  if (o.cancelId !== undefined) cancelId = inRange(o.cancelId) ? o.cancelId : 0;
  else {
    const named = buttons.findIndex((b) => /^(cancel|no)$/i.test(b));
    cancelId = named >= 0 ? named : o.defaultId === 0 && buttons.length > 1 ? 1 : 0;
  }
  return {
    type: o.type ?? 'none',
    message: o.message,
    ...(o.detail === undefined ? {} : { detail: o.detail }),
    ...(o.title === undefined ? {} : { title: o.title }),
    buttons,
    // None given (or out of range) is the first button: the page must give one button the focus, or Enter would press
    // nothing and the arrow keys would have nowhere to start, and the first is where the native box starts too.
    defaultId: inRange(o.defaultId) ? o.defaultId : 0,
    cancelId,
  };
}

/**
 * A button label's access key: an & marks the letter after it (shown underlined at `at` in `text`), && is a plain &.
 * A label with none has key null, as all of the app's own labels do.
 */
export function accessKeyOf(label: string): { text: string; at: number; key: string | null } {
  let text = '';
  let at = -1;
  let key: string | null = null;
  for (let i = 0; i < label.length; i++) {
    const c = label[i]!;
    if (c !== '&') {
      text += c;
      continue;
    }
    const next = label[i + 1];
    if (next === undefined) break;
    if (next === '&') text += '&';
    else if (key === null) {
      at = text.length;
      key = next.toLowerCase();
      text += next;
    } else text += next;
    i += 1;
  }
  return { text, at, key };
}

/** A key press as the page sees it. */
export interface QuestionKey {
  key: string;
  altKey: boolean;
  ctrlKey: boolean;
  metaKey: boolean;
  shiftKey: boolean;
  /** A held key's repeat. */
  repeat?: boolean;
}

/**
 * What a key does in the dialog, with button `focused` holding the focus (-1: none of them): answer a button (pick),
 * move the focus to one (focus), or nothing (null, the key is the page's own). Esc answers the cancel button, Enter the
 * focused one (the default while none is), Tab and Shift+Tab and the arrows move round the buttons and never off them,
 * and a button's access key answers it. Space is left to the focused button, which a browser presses as a click. A
 * held key's repeats do nothing, so the Enter or Esc that raised the question can't answer it.
 */
export function questionKey(k: QuestionKey, q: { buttons: readonly string[]; defaultId: number; cancelId: number }, focused: number): { pick: number } | { focus: number } | null {
  const n = q.buttons.length;
  const at = focused >= 0 && focused < n ? focused : -1;
  if (k.repeat === true || k.ctrlKey || k.metaKey) return null;
  if (k.key === 'Escape') return { pick: q.cancelId };
  if (k.key === 'Enter') return { pick: at >= 0 ? at : q.defaultId };
  const step = k.key === 'Tab' ? (k.shiftKey ? -1 : 1) : k.key === 'ArrowRight' || k.key === 'ArrowDown' ? 1 : k.key === 'ArrowLeft' || k.key === 'ArrowUp' ? -1 : 0;
  if (step !== 0) return { focus: at < 0 ? q.defaultId : (at + step + n) % n };
  if (k.key.length === 1) {
    const i = q.buttons.findIndex((b) => accessKeyOf(b).key === k.key.toLowerCase());
    if (i >= 0) return { pick: i };
  }
  return null;
}
