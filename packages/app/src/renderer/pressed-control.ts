// SPDX-License-Identifier: MIT
// Which control was used with the mouse. A check box, a slider or a menu of choices takes the focus as it is pressed, and would then keep every key until
// the next press in the view. Used with the mouse it is no field (typing.ts): the view has the keys again, as after Enter in a number field. The focus stays
// where it is, so what the view has no use for, the arrows on a slider or in a list, still works there. Reached with Tab, a control keeps its keys.

/** Fields that no text is typed in. */
const NO_TEXT: readonly string[] = ['checkbox', 'radio', 'range', 'color'];
const LISTS = '[role="tree"], [role="listbox"]';
/** What floats over the page has the keys as long as it is there. */
const FLOATS = 'dialog, [role="dialog"], [role="menu"]';

/** The control or list used with the mouse last, while it has the focus. */
let held: Element | null = null;

const takesNoText = (e: Element): boolean => e instanceof HTMLSelectElement || (e instanceof HTMLInputElement && NO_TEXT.includes(e.type));

/** What gets the focus from a press on `at`: a control, by its label too, or the list round a row. */
function controlAt(at: EventTarget | null): Element | null {
  if (!(at instanceof Element)) return null;
  const own = at.closest('input, select, textarea, button');
  if (own) return own;
  const label = at.closest('label');
  return (label instanceof HTMLLabelElement ? label.control : null) ?? at.closest(LISTS);
}

/** Follows the page's presses and its focus. Called once for the page. */
export function followsPresses(doc: Document): void {
  let tab = false;
  doc.addEventListener(
    'pointerdown',
    (e) => {
      tab = false;
      held = controlAt(e.target);
    },
    true,
  );
  // A press on a label takes the focus away first, and the click gives it to the label's control. A click without a press (detail 0) is a key's.
  doc.addEventListener('click', (e) => void (e.detail > 0 && (held = controlAt(e.target) ?? held)), true);
  doc.addEventListener('keydown', (e) => void (tab = e.code === 'Tab'), true);
  doc.addEventListener(
    'focusin',
    (e) => {
      const to = e.target;
      if (to === held && !tab) return;
      // Still the mouse's: a panel drawn anew gives the focus to the new control in the old one's place, or a control used gives it to the list beside it.
      const again = !tab && held !== null && takesNoText(held) && to instanceof Element && (to.matches(LISTS) || (!held.isConnected && takesNoText(to)));
      held = again ? to : null;
    },
    true,
  );
}

/** Whether `t` has the focus from the mouse. */
export const pressed = (t: EventTarget | null): boolean => t !== null && t === held;

/** Whether `t` is a control that was used with the mouse, so that keys pressed there are the view's. A menu of choices has its own while it is open. */
export const leavesKeys = (t: EventTarget | null): boolean => pressed(t) && takesNoText(held!) && held!.closest(FLOATS) === null && !(held instanceof HTMLSelectElement && held.matches(':open'));
