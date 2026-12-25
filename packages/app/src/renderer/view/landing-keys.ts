// SPDX-License-Identifier: MIT
// The keys while a put-down move, turn, resize or extrude is on its way: they are held, and pressed again in their order once its step has landed or was refused.
// E, a click and S at once then resizes what E made; asked before that, the pick is still the one from before the step, which may have numbered the faces anew.

/** Keys that only say what is held down: the next move of the pointer tells that, and pressed again later they would lie. */
const HELD_DOWN = /^(Control|Shift|Alt|Meta|OS)/;

export class LandingKeys {
  private held: KeyboardEvent[] = [];
  /** The steps on their way. One of a design that was closed is no longer among them, so nobody waits for it. */
  private readonly steps = new Set<object>();

  /** `running`: a session runs, which has the keys. */
  constructor(private readonly running: () => boolean) {}

  /** Holds the keys while `putDown` is on its way, however it ends. A key that puts the next one down begins a wait of its own, and those behind it are held again. */
  async during(putDown: () => Promise<void>): Promise<void> {
    const step = {};
    this.steps.add(step);
    try {
      await putDown();
    } finally {
      if (this.steps.delete(step) && !this.steps.size) this.again();
    }
  }

  /** Whether key `e` is held, and so is for nobody now. */
  takes(e: KeyboardEvent): boolean {
    if (!this.steps.size || this.running() || isField(e.target) || HELD_DOWN.test(e.code)) return false;
    e.preventDefault();
    this.held.push(e);
    return true;
  }

  /** Another design is shown: nothing is held, or waited for. */
  forget(): void {
    this.steps.clear();
    this.held = [];
  }

  private again(): void {
    const held = this.held.splice(0);
    // A drag that the mouse began meanwhile isn't what they were pressed for.
    if (!this.running()) for (const e of held) window.dispatchEvent(e);
  }
}

/** Whether the key was typed into a text field, which keeps its own Esc. */
export function isField(t: EventTarget | null): boolean {
  if (t instanceof HTMLInputElement) return t.type !== 'checkbox';
  return t instanceof HTMLTextAreaElement || t instanceof HTMLSelectElement || (t instanceof HTMLElement && t.isContentEditable);
}
