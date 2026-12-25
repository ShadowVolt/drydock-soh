// SPDX-License-Identifier: MIT
// The rectangle drawn over the view while a box drag runs, from the press to the pointer: box select's (B, Shift+B, a
// drag on empty space) and the clipping box's (Alt+B), told apart by its mode. The view's press (press.ts) owns the
// drag; this only draws it.
//
// Prior art: Blender's Select Box and its clipping region (Alt+B), both a dashed rectangle dragged over the view.

type Px = readonly [number, number];

/** What the rectangle is for: picking parts, or the clipping box's region. */
export type BoxDragMode = 'select' | 'clip';

/** The rectangle drawn while a box drag runs: a page element over the view, from the press to the pointer. */
export class BoxDrag {
  private el: HTMLElement | null = null;

  constructor(private readonly parent: HTMLElement) {}

  /** Whether the rectangle is drawn. */
  get shown(): boolean {
    return this.el !== null;
  }

  draw(a: Px, b: Px, mode: BoxDragMode = 'select'): void {
    if (!this.el) {
      this.el = document.createElement('div');
      this.el.className = 'select-box';
      this.parent.append(this.el);
    }
    this.el.classList.toggle('clip', mode === 'clip');
    const st = this.el.style;
    st.left = `${Math.min(a[0], b[0])}px`;
    st.top = `${Math.min(a[1], b[1])}px`;
    st.width = `${Math.abs(b[0] - a[0])}px`;
    st.height = `${Math.abs(b[1] - a[1])}px`;
  }

  remove(): void {
    this.el?.remove();
    this.el = null;
  }
}
