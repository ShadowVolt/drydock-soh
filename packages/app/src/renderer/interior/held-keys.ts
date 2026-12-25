// SPDX-License-Identifier: MIT
// Ctrl and Shift as they are held now, for what a resting pointer or a click would snap to: those carry no keys of their own. Ctrl turns snapping round, and Shift moves freely.
import type { InteriorState } from './state';

type Keys = Pick<KeyboardEvent, 'type' | 'key' | 'ctrlKey' | 'shiftKey'>;

export class HeldKeys {
  ctrl = false;
  shift = false;
  private readonly onKey = (e: KeyboardEvent): void => {
    const down = (name: string, flag: boolean): boolean => ((e as Keys).type === 'keydown' ? e.key === name || flag : e.key !== name && flag);
    this.set(down('Control', e.ctrlKey), down('Shift', e.shiftKey));
  };
  private readonly onBlur = (): void => this.set(false, false);

  /** `changed`: called when one of them went down or up. */
  constructor(private readonly changed: () => void) {
    window.addEventListener('keydown', this.onKey, true);
    window.addEventListener('keyup', this.onKey, true);
    window.addEventListener('blur', this.onBlur);
  }
  private set(ctrl = false, shift = false): void {
    if (ctrl === this.ctrl && shift === this.shift) return;
    [this.ctrl, this.shift] = [ctrl, shift];
    this.changed();
  }
  /** Whether things snap with these held, and with what a drag says of its own. */
  snaps(state: Pick<InteriorState, 'snap'>, mods?: { readonly ctrl?: boolean; readonly shift?: boolean }): boolean {
    if (this.shift || mods?.shift) return false;
    return state.snap !== (this.ctrl || (mods?.ctrl ?? false));
  }
  dispose(): void {
    window.removeEventListener('keydown', this.onKey, true);
    window.removeEventListener('keyup', this.onKey, true);
    window.removeEventListener('blur', this.onBlur);
  }
}
