// SPDX-License-Identifier: MIT
// While somebody writes with an input method, as Chinese, Japanese and Korean are written, the keys are its own: Enter takes a candidate and Esc gives one up, and neither ends the field or
// runs a shortcut. The page never hears of them. Imported before all else by every page that has fields; the Claude pane's terminal sees to it itself.
/** The code of every key that an input method has taken, where a browser doesn't say so otherwise. */
const TAKEN = 229;
export const isComposed = (e: Pick<KeyboardEvent, 'isComposing' | 'keyCode'>): boolean => e.isComposing || e.keyCode === TAKEN;

export function leaveToInputMethod(on: Pick<EventTarget, 'addEventListener'>): void {
  for (const type of ['keydown', 'keyup', 'keypress'])
    on.addEventListener(type, (e) => void (isComposed(e as KeyboardEvent) && e.stopImmediatePropagation()), { capture: true });
}
if (typeof window !== 'undefined' && typeof document !== 'undefined') leaveToInputMethod(window);
