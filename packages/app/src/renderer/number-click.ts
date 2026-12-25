// SPDX-License-Identifier: MIT
// A click into a number field that isn't in use picks all of it, so that typing replaces the number, as in Blender and other
// 3D programs. A second click places the caret, and a drag across the field picks what it crosses. One listener for the whole
// page: every number field is covered, however it was made.

/** A number as a field shows it, with or without its unit: "8", "-2.50 m", "1,250", "45°". */
const NUMBER = /^\s*[+-]?\d[\d.,\s]*(?:°|%|[a-z]{1,3}[²³]?)?\s*$/i;
/** How far the pointer may move between press and release for it still to be a click, in px. */
const CLICK_PX = 3;

/** The number field a press on `at` goes into: the field itself, or the one of the label pressed (its axis letter or unit). */
function fieldOf(at: EventTarget | null): HTMLInputElement | null {
  const e = at as HTMLElement | null;
  if (!e?.closest) return null;
  const input = e.tagName.toLowerCase() === 'input' ? (e as HTMLInputElement) : (e.closest('label.num')?.querySelector('input') ?? null);
  if (!input || input.disabled || input.readOnly) return null;
  if (input.type === 'number') return input;
  if (input.type !== 'text') return null;
  const box = input.closest('.num');
  return (box && !box.classList.contains('text')) || NUMBER.test(input.value) ? input : null;
}

export function selectsNumbers(doc: Document): void {
  let pressed: { input: HTMLInputElement; x: number; y: number } | null = null;
  doc.addEventListener(
    'pointerdown',
    (e) => {
      const input = e.button === 0 && !e.shiftKey ? fieldOf(e.target) : null;
      pressed = input && doc.activeElement !== input ? { input, x: e.clientX, y: e.clientY } : null;
      // A field keeps what was picked when it was left. Chromium lets go of a selection that is pressed on only after the click, so after select() below.
      if (pressed) doc.getSelection()?.removeAllRanges();
    },
    true,
  );
  // At the click, the release has put the caret where it was pressed: what is picked now stays.
  doc.addEventListener(
    'click',
    (e) => {
      const was = pressed;
      pressed = null;
      if (!was || doc.activeElement !== was.input || Math.hypot(e.clientX - was.x, e.clientY - was.y) > CLICK_PX) return;
      was.input.select();
    },
    true,
  );
}
