// SPDX-License-Identifier: MIT
// Local view, as Blender's (View › Local View, Numpad /): the selected parts alone in the view, framed, the rest left
// out of the drawing until it is turned off again, when the camera goes back to where it was. It is the view's state
// only: no edit, no undo step, nothing saved. Parts the design gains meanwhile (Claude's, an undo's, a duplicate's)
// join it, as Blender adds new objects to the local view; parts that leave the design leave it.
//
// Prior art: Blender's Local View, which keeps the view from before it to return to.
import type { Orbit } from './camera-math';

/** The parts local view shows, and the camera to go back to; off while `ids` is null. */
export class LocalView {
  private shown: Set<number> | null = null;
  private camera: Orbit | null = null;
  private wasNamed = false;

  /**
   * Turns local view on for parts `ids`, keeping `camera` to go back to, and whether it sat on a named view (`named`).
   * The caller frames the parts.
   */
  enter(ids: readonly number[], camera: Orbit, named = false): void {
    this.shown = new Set(ids);
    this.wasNamed = named;
    this.camera = { ...camera, target: [...camera.target] as unknown as Orbit['target'] };
  }

  /** Turns it off: the camera from before it, or null when it was off. */
  exit(): Orbit | null {
    if (this.shown === null) return null;
    const back = this.camera;
    this.shown = null;
    this.camera = null;
    return back;
  }

  /** Whether the camera to go back to sat on a named view (numpad); false while it is off. */
  get named(): boolean {
    return this.shown !== null && this.wasNamed;
  }

  /** The parts shown while it is on; null while it is off. */
  get ids(): ReadonlySet<number> | null {
    return this.shown;
  }

  /** Off at once, the camera forgotten (another design opened). */
  reset(): void {
    this.shown = null;
    this.camera = null;
  }

  /** Takes out the parts `gone` says left the design; true when none is left, so local view should end (exit). */
  drop(gone: (id: number) => boolean): boolean {
    if (this.shown === null) return false;
    for (const id of [...this.shown]) if (gone(id)) this.shown.delete(id);
    return this.shown.size === 0;
  }

  /** Takes in parts `added`, new in the design, while it is on. */
  follow(added: readonly number[]): void {
    if (this.shown === null) return;
    for (const id of added) this.shown.add(id);
  }
}
