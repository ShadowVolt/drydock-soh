// SPDX-License-Identifier: MIT
// The words at the pointer in the view: the name of the part under it once it rests, or what an open tool calls that; and in
// place of both what `pointed` says of it, at once (surface/ship-pointer.ts: a strip and where it is). The view says when the
// pointer moves with no button held, when it leaves, and when a press or a drag takes the tip away.
type Px = readonly [number, number];

/** What is to be said where the pointer is, a title and a line under it, null for the view's own words, or 'elsewhere' when it is told away from the pointer; told null as the pointer leaves the view. */
export type Pointed = (px: Px | null) => readonly [title: string, sub: string] | 'elsewhere' | null;

/** How long the pointer rests on a part before its name shows. */
export const HOVER_MS = 500;
/** How far right of the pointer and under it the words stand, and how near the view's far sides, in px. */
const BESIDE = 14;
const INSIDE = 8;

export interface HoverTipDeps {
  /** Where the pointer was last. */
  pointer(): Px | null;
  /** The view's width and height in CSS pixels. */
  size(): Px;
  /** An open tool's own name for what is there: '' for no words, null where it has none. */
  tool(px: Px): string | null;
  /** The name of the part there and what it belongs to; null over none. */
  part(px: Px): string | null;
}

export class HoverTip {
  readonly element: HTMLElement;
  /** Asked once a frame while the pointer moves. */
  pointed: Pointed | null = null;
  private timer: ReturnType<typeof setTimeout> | null = null;
  /** The frame that asks `pointed`, while one is due. */
  private frame: number | null = null;

  constructor(private readonly d: HoverTipDeps) {
    this.element = document.createElement('div');
    this.element.id = 'tooltip';
    this.element.hidden = true;
  }

  /** The pointer moved to `px`: `pointed` is asked on the next frame, once however often it moves until then. */
  moved(px: Px): void {
    if (!this.pointed) return this.soon(px);
    this.frame ??= requestAnimationFrame(() => {
      this.frame = null;
      const at = this.d.pointer();
      if (!at) return;
      // A tool's own name for what is there goes before its words.
      const ours = this.d.tool(at) === null;
      const said = this.pointed?.(ours ? at : null);
      if (said === 'elsewhere') this.hide();
      else if (ours && said) this.show(at, said);
      else this.soon(at);
    });
  }

  /** What is at the pointer changed without its moving, as with the key for what lies behind: a name that shows is asked for again. */
  again(): void {
    const at = this.d.pointer();
    if (at && !this.element.hidden && !this.element.classList.contains('pointed')) this.tell(at);
  }

  /** The pointer left the view. */
  left(): void {
    this.hide();
    this.pointed?.(null);
  }

  /** The words go, and those that were due don't come. */
  hide(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    if (this.frame !== null) cancelAnimationFrame(this.frame);
    this.frame = null;
    this.element.hidden = true;
    this.element.classList.remove('pointed');
  }

  /** A title at the pointer now, and a line under it. They stay inside the view. */
  private show(px: Px, [title, sub]: readonly [string, string]): void {
    this.hide();
    const line = (cls: string, text: string): HTMLElement => Object.assign(document.createElement('span'), { className: cls, textContent: text });
    this.element.replaceChildren(line('title', title), ...(sub ? [line('sub', sub)] : []));
    this.element.classList.add('pointed');
    this.element.hidden = false;
    const [w, h] = this.d.size();
    const own = this.element.getBoundingClientRect();
    this.stand(Math.max(0, Math.min(px[0] + BESIDE, w - own.width - INSIDE)), Math.max(0, Math.min(px[1] + BESIDE, h - own.height - INSIDE)));
  }

  /** The part's name, if the pointer rests. */
  private soon(px: Px): void {
    this.hide();
    this.timer = setTimeout(() => {
      this.timer = null;
      this.tell(px);
    }, HOVER_MS);
  }

  /** The name of what is at `px`, now. */
  private tell(px: Px): void {
    const part = this.d.part(px);
    const tool = part === null ? null : this.d.tool(px);
    this.element.hidden = part === null || tool === '';
    if (this.element.hidden) return;
    this.element.textContent = tool ?? part;
    this.stand(px[0] + BESIDE, px[1] + BESIDE);
  }

  private stand(x: number, y: number): void {
    this.element.style.left = `${x}px`;
    this.element.style.top = `${y}px`;
  }
}
