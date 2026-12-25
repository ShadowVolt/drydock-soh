// SPDX-License-Identifier: MIT
// The Surface tab's header strip over the view (design 2026-12-14 §5.1): the pick level, Parts or Faces (edit mode,
// as Tab switches it in Model), the Select menu (by texture, slot, paint, effect or look), Play or Pause, and the
// effect state, Live, Off, Low or High, the UVs button and the view's UV displays. Each group is one boxed segmented
// control, as the tool panels have; a view too narrow for one line wraps whole groups, never splitting one. Play is the effectsPlay setting View › Animate Effects shows too, kept between
// sessions; the state is the view's own, never saved and never an edit.
//
// Prior art: Blender's header (the select mode buttons, the Select menu) and its playback controls; a timeline's
// play button that shows the state it will change to.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { icon, type IconName } from '../icons';
import { DISPLAY_KINDS, type DisplayKind } from '../view/uv-displays';
import { headerButton as button, labelledGroup, segGroup } from './header-groups';
import { PaintHeader, type PaintHeaderDeps } from './paint/paint-header';

/** What the header reads and sets; the page's own by default (surface-workspace.ts), a test's stand-ins otherwise. */
export interface HeaderDeps {
  /** Whether effects play now (Settings.effectsPlay). */
  playing(): boolean;
  /** Plays or pauses: the setting, saved by main and sent to every window. */
  setPlaying(on: boolean): void;
  /** The view's effect state. */
  state(): api.EffectState;
  setState(s: api.EffectState): void;
  /** Calls `fn` when playing, the state or the pick level change; answers what stops it. */
  onEffects(fn: () => void): () => void;
  /** Parts (object mode) or Faces (edit mode). */
  level(): 'parts' | 'faces';
  /** Switches the level, as Tab does. */
  toggleLevel(): void;
  /** Opens the Select menu under the button. */
  openSelect(anchor: HTMLElement): void;
  /** Words naming keys in a tooltip ({key:...}) as the keymap has them; left out, as they are. */
  keyed?(text: string): string;
  /**
   * The UVs button (Surface B Task 4, pre-flight ruling R9): whether the UV editor is open beside the view, and opening
   * or closing it (uv.editor). Left out, no button.
   */
  uvs?: { open(): boolean; toggle(): void };
  /**
   * The view's UV displays (Surface B Task 5, R9): Checker, Density, Stretch and Seams, each on or off
   * (view/uv-displays.ts). Left out, no buttons.
   */
  displays?: { on(k: DisplayKind): boolean; toggle(k: DisplayKind): void; /** Whether display `k` is on and still being worked out. */ busy?(k: DisplayKind): boolean };
  /**
   * Only This Texture, first in the Show group: whether the ship shows the open texture alone, switching it, and why it can't
   * be switched now (no texture is open) or null. The header is refreshed when any of them changes. Left out, no button.
   */
  only?: { on(): boolean; set(on: boolean): void; why(): string | null };
  /**
   * Textures painted in layers (Surface C Task 18B): the boxed [Source | Game] switch and Commit now, shown while the design
   * has such a texture. Left out, none.
   */
  paint?: PaintHeaderDeps;
}

const STATES: readonly api.EffectState[] = ['live', 'off', 'low', 'high'];

/** Puts `name`'s icon first in `b`, the word after it staying. */
function setIcon(b: HTMLButtonElement, name: IconName): void {
  b.querySelector('svg')?.replaceWith(icon(name));
}

export class SurfaceHeader {
  readonly element: HTMLElement;
  private readonly play: HTMLButtonElement;
  private readonly playWord: HTMLElement;
  private readonly states: HTMLButtonElement[];
  private readonly levels: HTMLButtonElement[];
  private readonly uvs: HTMLButtonElement | null;
  private readonly shows: HTMLButtonElement[] = [];
  private readonly only: HTMLButtonElement | null;
  /** The Show group: Only This Texture, Checker, Density, Stretch and Seams. */
  readonly displays: HTMLElement | null;
  private readonly paint: PaintHeader | null;
  private readonly off: () => void;

  constructor(parent: HTMLElement, private readonly d: HeaderDeps) {
    const t = TEXT.surface.header;
    this.element = document.createElement('div');
    this.element.className = 'surface-header';
    this.element.id = 'surface-header';
    const group = segGroup, labelled = labelledGroup;
    // Parts | Faces.
    const level = group(`${t.parts} / ${t.faces}`);
    const levelTip = d.keyed ? d.keyed(t.levelTip) : t.levelTip;
    this.levels = (['parts', 'faces'] as const).map((l) => {
      const b = button(l === 'parts' ? t.parts : t.faces, levelTip);
      b.dataset.level = l;
      b.addEventListener('click', () => {
        if (d.level() !== l) d.toggleLevel();
      });
      return b;
    });
    level.append(...this.levels);
    // Select: a menu, so a chevron after the word.
    const select = button(t.select, t.selectTip, 'chevron-down', true);
    select.dataset.action = 'select';
    select.classList.add('hd-menu');
    select.setAttribute('aria-haspopup', 'menu');
    select.addEventListener('click', () => d.openSelect(select));
    // Play or Pause: the icon and the word say what a click does.
    this.play = button(t.play, t.playTip, 'play');
    this.playWord = this.play.querySelector('.label')!;
    this.play.dataset.action = 'play';
    this.play.addEventListener('click', () => d.setPlaying(!d.playing()));
    const playBox = group(t.play);
    playBox.append(this.play);
    // Effects: Live | Off | Low | High.
    this.states = STATES.map((s) => {
      const b = button(t.states[s], t.stateTip);
      b.dataset.state = s;
      b.addEventListener('click', () => d.setState(s));
      return b;
    });
    const fx = labelled('surface-header-effects', t.effects, ...this.states);
    // UVs: the editor beside the view.
    const u = TEXT.surface.uv;
    this.uvs = d.uvs ? button(u.button, d.keyed ? d.keyed(u.buttonTip) : u.buttonTip) : null;
    let uvsBox: HTMLElement | null = null;
    if (this.uvs) {
      this.uvs.dataset.action = 'uvs';
      this.uvs.addEventListener('click', () => {
        d.uvs!.toggle();
        this.refresh();
      });
      uvsBox = group(u.button);
      uvsBox.append(this.uvs);
    }
    // Show: Only This Texture, then Checker, Density, Stretch and Seams, drawn in the view only.
    let shown: HTMLElement | null = null;
    this.only = d.only ? button(TEXT.surface.ship.onlyThis, TEXT.surface.ship.onlyThisTip) : null;
    if (this.only) {
      this.only.dataset.action = 'only';
      this.only.addEventListener('click', () => {
        d.only!.set(!d.only!.on());
        this.refresh();
      });
    }
    if (d.displays) {
      const dt = TEXT.surface.uv.displays;
      for (const k of DISPLAY_KINDS) {
        const b = button(dt[k], dt[`${k}Tip`]);
        b.dataset.display = k;
        b.addEventListener('click', () => {
          d.displays!.toggle(k);
          this.refresh();
        });
        this.shows.push(b);
      }
    }
    const showing = [...(this.only ? [this.only] : []), ...this.shows];
    if (showing.length) shown = labelled('surface-header-show', t.show, ...showing);
    this.displays = shown;
    // Source | Game and Commit now, for textures painted in layers.
    this.paint = d.paint ? new PaintHeader({ ...d.paint, ...(d.keyed ? { keyed: d.keyed } : {}) }) : null;
    this.element.append(level, select, playBox, fx, ...(uvsBox ? [uvsBox] : []), ...(shown ? [shown] : []), ...(this.paint?.elements ?? []));
    // First in the strip: the groups below it (Points, Edges, Faces in edit mode, the display toggles) follow.
    parent.prepend(this.element);
    this.off = d.onEffects(() => this.refresh());
    this.refresh();
  }

  /** Shows the setting, the state and the level as they are now. */
  refresh(): void {
    const on = this.d.playing();
    this.playWord.textContent = on ? TEXT.surface.header.pause : TEXT.surface.header.play;
    setIcon(this.play, on ? 'pause' : 'play');
    this.play.setAttribute('aria-pressed', String(on));
    const s = this.d.state();
    for (const b of this.states) {
      b.classList.toggle('on', b.dataset.state === s);
      b.setAttribute('aria-pressed', String(b.dataset.state === s));
    }
    if (this.uvs) {
      const open = this.d.uvs!.open();
      this.uvs.classList.toggle('on', open);
      this.uvs.setAttribute('aria-pressed', String(open));
    }
    if (this.only) {
      const why = this.d.only!.why();
      const alone = why === null && this.d.only!.on();
      this.only.disabled = why !== null;
      this.only.title = why ?? TEXT.surface.ship.onlyThisTip;
      this.only.classList.toggle('on', alone);
      this.only.setAttribute('aria-pressed', String(alone));
    }
    for (const b of this.shows) {
      const k = b.dataset.display as DisplayKind;
      const on = this.d.displays!.on(k);
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
      b.setAttribute('aria-busy', String(on && this.d.displays!.busy?.(k) === true));
    }
    this.paint?.refresh();
    const l = this.d.level();
    for (const b of this.levels) {
      b.classList.toggle('on', b.dataset.level === l);
      b.setAttribute('aria-pressed', String(b.dataset.level === l));
    }
  }

  /**
   * The width the view needs to show this strip's widest group whole, with the strip's own side padding: the least the UV
   * split leaves the view. Each group is measured as one line (a copy laid out off to the side), as it is when it has
   * the room, so wrapping doesn't change the answer. 0 where the page can't measure (no layout).
   */
  minWidth(): number {
    if (typeof this.element.cloneNode !== 'function') return 0;
    const probe = document.createElement('div');
    probe.style.cssText = 'position:absolute;left:0;top:0;visibility:hidden;pointer-events:none;display:flex;flex-wrap:nowrap;width:max-content;white-space:nowrap';
    this.element.append(probe);
    let widest = 0;
    for (const g of Array.from(this.element.children)) {
      if (g === probe) continue;
      const copy = g.cloneNode(true) as HTMLElement;
      copy.style.flexWrap = 'nowrap';
      copy.style.maxWidth = 'none';
      probe.replaceChildren(copy);
      widest = Math.max(widest, copy.getBoundingClientRect().width);
    }
    probe.remove();
    const strip = this.element.closest?.('#model-header') ?? this.element.parentElement;
    const side = strip && typeof getComputedStyle === 'function' ? (() => {
      const c = getComputedStyle(strip);
      return (parseFloat(c.paddingLeft) || 0) + (parseFloat(c.paddingRight) || 0);
    })() : 0;
    return Math.ceil(widest + side);
  }

  dispose(): void {
    this.off();
    this.element.remove();
  }
}
