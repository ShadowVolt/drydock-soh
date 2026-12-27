// SPDX-License-Identifier: MIT
// The Layers list (Surface C Task 18B, from the plan's Task 11): the layers of the texture row picked in the palette, top
// first, one line each: eye, thumbnail, name, and its opacity and blend in short where they aren't 100% and Normal. The
// picked layer's controls (its opacity, as a slider and a figure to type, and its blend) stand above the list, with the
// buttons to add, duplicate, delete and reorder. Start Layers for a texture painted in none, and Add Image as Layer by
// button and by dropping a file. Every change is one undo step through core's edits (setLayer, addLayer, removeLayer,
// moveLayer, startStack); opacity previews while the slider is dragged and makes its step at release, and Esc drops it.
//
// Edits are made one after another, in the order they were asked for and on the design they were asked on, so one asked
// for while another is under way (a commit can take seconds) waits its turn, and the list shows it at once. Rows are kept
// by layer and moved only when their order changes, never one whose name is being typed.
//
// The picked layer's mask is a button in that box, and a form under it (mask-form.ts): the ship's shape and picked faces.
// The view shows the mask while it is being chosen, and Apply makes the step.
//
// A fill layer has its color or gradient there too (fill-form.ts).
//
// A layer drawn from a recipe (strips, text, display) has its kind's icon for a picture, and a click on its row opens
// its editor in the Sheet group.
//
// Painting by hand adds to this later: more controls go in the box above the list (`set`), and a kind's icon after a
// row's thumbnail. The brush is not here.
//
// Prior art: the layers panels of GIMP, Krita and Paint.NET (one line a layer, the picked one's opacity and blend above
// the list, drag to reorder, a grip on hover), and the app's own palette rows (rename on a double click, a right-click menu).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { OutsideAnswer, OutsideEdit } from '../../document';
import { icon } from '../../icons';
import { leavesKeys, pressed } from '../../pressed-control';
import { outsideWords, sayAnswer } from '../../outside-edits';
import type { StatusFn } from '../../status-message';
import type { Units } from '../../../shared/ipc';
import { FloatingMenu } from '../../view/floating-menu';
import type { MenuChoice } from '../../model/edit-menus';
import { FillForm } from './fill-form';
import { growthNote, isGradient, NEW_FILL, type Fill } from './fill-rules';
import { dropPlace, duplicateEdits, hasPixels, layerActionOpen, layerChoices, listOf, pickedLayer, stackLocked, stackProblem, startChoice, type LayerAction } from './layer-rules';
import { moreButton } from '../more-button';
import { layerPicture, type ImageTools, type LayerFit } from './layer-image';
import { ThumbCache } from './layer-thumb';
import { MaskForm, maskWords } from './mask-form';
import type { LayerPreview, SheetMode } from './sheet-view';
import { stackOf, type Stacked } from './stacks';

/** What the list reads of the open design and edits it by. */
export interface LayersHost {
  readonly design: api.Design;
  readonly companion: api.Companion;
}

export interface LayersDeps {
  host(): LayersHost;
  /** The texture row picked in the palette, or null. */
  chosen(): string | null;
  status: StatusFn;
  /** The edits as one undo step named `label` of design `on`, the one open when they were asked for; true when it was made (a refusal is said in the status bar). */
  commit(label: string, edits: readonly api.Edit[], on: LayersHost): Promise<boolean>;
  /** A question with buttons: the index of the one chosen. */
  ask(message: string, buttons: string[]): Promise<number>;
  /** The file dialog's picture, or why not. */
  pick(): Promise<{ ok: true; name: string; bytes: Uint8Array } | { ok: false; reason: string }>;
  /** The source pictures core needs to start layers (palette-panel.ts sourcesById); the worker adds the game's own. */
  sources(): Promise<Record<string, Uint8Array>>;
  /** The view the header shows: Game shows the last commit, so a note says so while a sheet is due. */
  mode(): SheetMode;
  /** The ids of the textures whose sheet is out of date with their layers. */
  due(): ReadonlySet<string>;
  /** A change under the pointer, before it is a step (an opacity being dragged), or null to take it back. */
  preview(p: LayerPreview | null): void;
  /** The files other programs changed, and the user's answer to one. */
  outside: { list(): readonly OutsideEdit[]; answer(e: OutsideEdit, a: OutsideAnswer): Promise<string | null> };
  /** Whether the layer file `file` was read from disk when the design was opened, with no record of what it held. */
  offRecord?(file: string): boolean;
  tools?: ImageTools;
  /** The unit lengths are shown in (feet when left out), and what is told when it changes. */
  units?(): Units;
  onUnits?(fn: () => void): () => void;
  /** Opens the editor of a layer drawn from a recipe. */
  openRecipe?(texture: string, layer: string): void;
  /** The faces picked in the view, by their corners, for a mask. */
  pickedFaces?(): readonly api.FaceMark[];
  /** Whether a key press is the view's Delete, as the keymap has it: with the list it deletes the layer, never a part. */
  deletes?(e: KeyboardEvent): boolean;
  /** Runs `run` soon, after the page has had its turn (setTimeout 0 by default). */
  schedule?(run: () => void): void;
  now?(): number;
}

const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = ''): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

const pct = (v: number): string => `${Math.round(v * 100)}%`;
const MIME = 'application/x-drydock-layer';
const BLENDS = ['normal', 'multiply', 'screen', 'overlay'] as const;
/** How long thumbnails may be drawn in one go, in milliseconds; the rest follow in the next turns. */
const THUMBS_MS = 8;
/** How soon after a key press on the blend menu a change still counts as made by that key, in milliseconds. */
const BLEND_KEY_MS = 400;

type Layer = api.PaintLayer;
type Entry = NonNullable<api.Companion['surface']>;
type Patch = Parameters<typeof api.setLayer>[2];
type ToolAction = 'add' | 'addFill' | 'addImage' | 'duplicate' | 'delete' | 'up' | 'down';

/** Everything one layer's row is made of, kept so a step updates it in place (a name being typed is never rebuilt under the user). */
interface Row {
  readonly el: HTMLElement;
  readonly eye: HTMLButtonElement;
  readonly thumb: HTMLElement;
  canvas: HTMLCanvasElement | null;
  readonly name: HTMLElement;
  /** Opens the form of a layer drawn from a recipe; hidden on the others. */
  readonly edit: HTMLButtonElement;
  readonly about: HTMLElement;
  readonly warn: HTMLElement;
  /** The thumbnail's raster as last drawn, so an unchanged one isn't drawn again. */
  drawn: unknown;
}

/** Where a layer's file stands as the user finds it, as a line, or null for a layer with no file (a fill). A file not written yet says that a save gives it one; `fromFile`: the layer was read from its file, or waits to be, so there is one the design has no hash of. */
function fileLine(l: Layer, fromFile: boolean): string | null {
  const t = TEXT.surface.layers.panel;
  return l.file === undefined ? null : l.sha256 !== undefined ? t.fileLine(l.file) : fromFile ? t.fileOffRecord(l.file) : t.fileNone;
}

/** Lists made so far: each one's row ids start with its own number. */
let listCount = 0;

export class LayersPanel {
  readonly element: HTMLElement;
  private readonly head: HTMLElement;
  private readonly title: HTMLElement;
  private readonly size: HTMLElement;
  /** The picked layer's controls, above the list. */
  private readonly set: HTMLElement;
  private readonly opacity: HTMLInputElement;
  private readonly figure: HTMLInputElement;
  private readonly blend: HTMLSelectElement;
  private readonly mask: HTMLButtonElement;
  /** The mask form while it is open, and the layer it is for. */
  private masking: { readonly texture: string; readonly layer: string; readonly form: MaskForm } | null = null;
  /** The picked fill layer's color or gradient. */
  private readonly fill: FillForm;
  private readonly offUnits: () => void;
  private readonly bar: HTMLElement;
  private readonly tools: Record<ToolAction, HTMLButtonElement>;
  private readonly note: HTMLElement;
  private readonly list: HTMLElement;
  private readonly empty: HTMLElement;
  private readonly start: HTMLButtonElement;
  private readonly menu = new FloatingMenu();
  private readonly idBase = `ly-${++listCount}`;
  private readonly rows = new Map<string, Row>();
  private readonly thumbs = new ThumbCache();
  private thumbsAsked = false;
  /** The layer picked in each texture's list, kept while the window is open. */
  private readonly picked = new Map<string, string>();
  private textureNow: string | null = null;
  private hostNow: LayersHost | null = null;
  private disposed = false;
  /** The layer being dragged to a new place, by id. */
  private dragged: string | null = null;
  /**
   * The layer whose opacity is being set by the slider, from the press (or an arrow key) to the step: where it was, and
   * whether the hand moved it and Esc dropped it. The slider shows the hand's value meanwhile, not the layer's.
   */
  private sliding: { readonly texture: string; readonly layer: string; readonly from: string; readonly byKeys?: true; moved?: true; dropped: boolean } | null = null;
  /** The name being typed, with the call that puts its box away. */
  private renaming: { readonly id: string; end(keep: boolean): void } | null = null;
  /** The last edit asked for: the next waits for it. */
  private tail: Promise<unknown> = Promise.resolve();
  /** Settings asked for and not made yet: the list shows them already. */
  private waiting: { readonly on: LayersHost; readonly texture: string; readonly layer: string; readonly patch: Patch }[] = [];
  /** How many previews were asked for: a step takes back its own alone. */
  private previews = 0;

  constructor(private readonly d: LayersDeps, parent: HTMLElement) {
    const t = TEXT.surface.layers.panel;
    this.element = el('div', 'layers');
    this.element.id = 'layers';
    this.head = el('div', 'ly-head');
    this.title = el('span', 'ly-title');
    this.size = el('span', 'ly-size');
    this.head.append(this.title, this.size);
    // The picked layer's controls.
    this.set = el('div', 'ly-set');
    this.opacity = el('input', 'ly-opacity');
    Object.assign(this.opacity, { type: 'range', min: '0', max: '100', step: '1', title: t.opacityTip });
    this.opacity.setAttribute('aria-label', t.opacity);
    this.figure = el('input', 'ly-figure');
    Object.assign(this.figure, { type: 'text', title: t.figureTip });
    this.figure.setAttribute('aria-label', t.figure);
    this.blend = el('select', 'ly-blend');
    this.blend.title = t.blendTip;
    this.blend.setAttribute('aria-label', t.blend);
    for (const b of BLENDS) this.blend.append(new Option(t.blends[b], b));
    const mix = el('div', 'ly-mix');
    mix.append(this.opacity, this.figure);
    this.mask = el('button', 'ly-mask');
    this.mask.type = 'button';
    this.mask.setAttribute('aria-expanded', 'false');
    this.mask.addEventListener('click', () => (this.masking ? this.closeMask() : this.openMask()));
    this.set.append(mix, this.blend, this.mask);
    this.offUnits = d.onUnits?.(() => this.masking?.form.unitsChanged()) ?? (() => undefined);
    this.listenToControls();
    this.fill = new FillForm({
      host: () => d.host(),
      change: (texture, layer, fill) => void this.setFill(texture, layer, fill),
      preview: (texture, layer, fill) => this.preview(fill && { texture, layer, patch: { fill } }),
      say: (why) => d.status(why, 'note'),
      keysToList: () => this.keysToList(),
    });
    this.bar = el('div', 'ly-tools');
    this.bar.setAttribute('role', 'toolbar');
    this.bar.setAttribute('aria-label', t.tools);
    const tool = (action: ToolAction, name: 'plus' | 'fill' | 'image' | 'copy' | 'trash' | 'chevron-down', up = false): HTMLButtonElement => {
      const b = el('button', up ? 'ly-tool up' : 'ly-tool');
      b.type = 'button';
      b.dataset.action = action;
      b.append(icon(name));
      b.setAttribute('aria-label', t[action]);
      b.title = t[`${action}Tip`];
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => void this.run(action));
      return b;
    };
    this.tools = { add: tool('add', 'plus'), addFill: tool('addFill', 'fill'), addImage: tool('addImage', 'image'), duplicate: tool('duplicate', 'copy'), delete: tool('delete', 'trash'), up: tool('up', 'chevron-down', true), down: tool('down', 'chevron-down') };
    this.bar.append(this.tools.add, this.tools.addFill, this.tools.addImage, this.tools.duplicate, this.tools.delete, el('span', 'ly-gap'), this.tools.up, this.tools.down);
    this.note = el('p', 'ly-note');
    this.list = el('div', 'ly-list');
    this.list.setAttribute('role', 'listbox');
    this.list.setAttribute('aria-label', t.list);
    this.list.tabIndex = 0;
    this.list.addEventListener('keydown', (e) => this.key(e));
    // On a control used with the mouse the keys are the view's, but Delete still means the layer: it is what the control was for, and never a part.
    this.element.addEventListener('keydown', (e) => {
      if (!leavesKeys(e.target) || !this.d.deletes?.(e) || !this.stack() || !this.pickedId) return;
      this.ifOpen('delete', () => void this.run('delete'));
      e.preventDefault();
      e.stopPropagation();
    });
    this.empty = el('p', 'ly-empty');
    this.start = el('button', 'ly-start', t.start);
    this.start.type = 'button';
    this.start.dataset.action = 'start';
    this.start.addEventListener('click', () => void this.startLayers());
    this.element.append(this.head, this.set, this.fill.element, this.bar, this.note, this.list, this.empty, this.start);
    parent.append(this.element);
    // A picture file dropped on the panel comes in as Add Image as Layer; a layer dragged inside it moves.
    this.element.addEventListener('dragover', (e) => {
      if (!this.takes(e)) return;
      e.preventDefault();
      if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy';
    });
    this.element.addEventListener('drop', (e) => {
      if (!this.takes(e)) return;
      e.preventDefault();
      void this.dropFiles([...e.dataTransfer!.files]);
    });
    this.refresh();
  }

  // ---------------------------------------------------------------- the picked layer's controls

  private listenToControls(): void {
    const s = this.opacity;
    // Opacity: the picture follows the slider, and the step is made when it is let go; Esc takes it back.
    s.addEventListener('pointerdown', () => {
      const texture = this.stack()?.texture.id, layer = this.pickedId;
      this.sliding = texture && layer ? { texture, layer, from: s.value, dropped: false } : null;
    });
    s.addEventListener('input', () => {
      const texture = this.stack()?.texture.id, layer = this.pickedId;
      const was = layer && this.shownLayer(layer);
      const at = (this.sliding ??= texture && was ? { texture, layer: was.id, from: String(Math.round(was.opacity * 100)), byKeys: true, dropped: false } : null);
      if (!at) return;
      at.moved = true;
      if (at.dropped) {
        // Esc, or the layer's list went: the hand moves the slider, and the layer stays as it is.
        this.refresh();
        return;
      }
      this.figure.value = `${s.value}%`;
      this.preview({ texture: at.texture, layer: at.layer, patch: { opacity: Number(s.value) / 100 } });
    });
    s.addEventListener('keydown', (e) => {
      if (e.code !== 'Escape' || !this.sliding) return;
      e.stopPropagation();
      this.sliding.dropped = true;
      s.value = this.sliding.from;
      this.figure.value = `${s.value}%`;
      this.preview(null);
    });
    const letGo = (): void => {
      const at = this.sliding;
      this.sliding = null;
      // Back where it was: the layer keeps the opacity it has, which can be finer than a whole percent.
      if (!at || at.dropped || at.from === s.value) return this.preview(null);
      void this.setOpacity(at.texture, at.layer, Number(s.value) / 100);
    };
    s.addEventListener('change', () => {
      const byHand = this.sliding !== null && !this.sliding.byKeys;
      letGo();
      // A drag ends with the keys in the list, so Delete means the layer shown as picked (Ctrl+Z is the window's there); the arrow keys keep the slider.
      if (byHand) this.keysToList();
    });
    // A slider let go where it was pressed makes no change event, nor does one the system took the pointer from.
    s.addEventListener('pointerup', () => {
      const held = this.sliding;
      setTimeout(() => {
        if (held === null || this.sliding !== held) return;
        letGo();
        this.refresh();
        // Dragged and brought back is a drag all the same. A click that moved nothing leaves the slider its keys, to fine-tune with the arrows.
        if (held.moved) this.keysToList();
      }, 0);
    });
    s.addEventListener('pointercancel', () => {
      if (this.sliding) this.sliding.dropped = true;
      letGo();
      this.refresh();
    });
    // The figure, typed: Enter or leaving it takes it, Esc puts it back. What was typed goes to the layer the box was
    // given the keys for, in its texture and design, and only when it was typed: the box loses the keys to an eye, a
    // button or another row, and by then the layer picked can be another.
    const f = this.figure;
    let held: { readonly on: LayersHost; readonly texture: string; readonly layer: string; readonly shown: string } | null = null;
    const hold = (): void => {
      const texture = this.stack()?.texture.id, layer = this.pickedId;
      const was = layer && this.shownLayer(layer);
      held = texture && layer && was ? { on: this.d.host(), texture, layer, shown: pct(was.opacity) } : null;
    };
    let inBox = false;
    const take = (keep: boolean): void => {
      if (!inBox) return;
      inBox = false;
      const at = held;
      held = null;
      const v = /^\s*(\d+(?:[.,]\d+)?)\s*%?\s*$/.exec(f.value)?.[1];
      const to = v === undefined ? null : Math.min(100, Math.round(Number(v.replace(',', '.'))));
      // The layer is still there, in the design it was in; and the box says something other than what it showed.
      const was = at && at.on === this.d.host() && f.value.trim() !== at.shown ? this.shownLayerOf(at.texture, at.layer) : undefined;
      if (keep && to !== null && at && was && Math.round(was.opacity * 100) !== to) void this.setOpacity(at.texture, at.layer, to / 100);
      this.refresh();
      const now = this.pickedId && this.shownLayer(this.pickedId);
      if (now) f.value = pct(now.opacity);
    };
    f.addEventListener('focus', () => {
      inBox = true;
      hold();
      f.select();
    });
    f.addEventListener('input', () => {
      if (!inBox) (inBox = true), hold();
    });
    f.addEventListener('keydown', (e) => {
      const done = e.code === 'Enter' || e.code === 'NumpadEnter';
      if (!done && e.code !== 'Escape') return;
      e.stopPropagation();
      if (!inBox) (inBox = true), hold();
      take(done);
      this.keysToList();
    });
    f.addEventListener('blur', () => take(true));
    // A choice made by key keeps the menu, as the arrow keys keep the slider: the next one steps the same layer's blend.
    // The open popup takes the mouse itself, so the page sees no pointer press on its entries: a key counts only when
    // the change follows it closely (the arrow keys on the closed menu), not when the popup was opened by key and an
    // entry was then clicked. Whether the page hears the keys pressed inside an open popup, Enter among them, isn't
    // known: nobody has looked. If it doesn't, a choice made there by key counts as one by mouse.
    let keyAt = -Infinity;
    this.blend.addEventListener('keydown', () => (keyAt = Date.now()));
    this.blend.addEventListener('pointerdown', () => (keyAt = -Infinity));
    this.blend.addEventListener('change', () => {
      const texture = this.stack()?.texture.id, layer = this.pickedId;
      if (texture && layer) void this.setLayer(texture, layer, { blend: this.blend.value as Layer['blend'] }, TEXT.surface.layers.steps.blend);
      // After a choice by pointer the keys go to the list, so Delete means the layer shown as picked.
      if (Date.now() - keyAt > BLEND_KEY_MS) this.keysToList();
    });
  }

  /** Gives the list the keys, and scrolls nothing. */
  private keysToList(): void {
    this.list.focus({ preventScroll: true });
  }

  /** Shows change `p`; with none, the mask that is being chosen, if one is. */
  private preview(p: LayerPreview | null): void {
    this.previews++;
    const m = this.masking, mask = p ? null : (m?.form.shown ?? null);
    this.d.preview(m && mask ? { texture: m.texture, layer: m.layer, patch: { mask } } : p);
  }

  // ---------------------------------------------------------------- the picked layer's mask

  /** Opens the mask form for the picked layer, or for layer `id`, which is picked. */
  openMask(id: string | null = this.pickedId): boolean {
    const texture = this.stack()?.texture.id;
    const l = id ? this.shownLayer(id) : undefined;
    if (!texture || !id || !l) return false;
    const no = this.whyNoChange();
    if (no !== null) return this.d.status(no, 'note'), false;
    this.pick(id);
    this.closeMask();
    const form = new MaskForm(
      {
        units: () => this.d.units?.() ?? 'ft',
        picked: () => this.d.pickedFaces?.() ?? [],
        preview: () => this.preview(null),
        apply: (mask) => void this.setMask(texture, id, mask),
        cancel: () => {
          this.closeMask();
          this.keysToList();
        },
      },
      (l.mask as api.LayerMask | undefined) ?? undefined,
      l.name,
    );
    this.masking = { texture, layer: id, form };
    this.element.insertBefore(form.element, this.bar);
    this.mask.setAttribute('aria-expanded', 'true');
    form.focus();
    this.preview(null);
    return true;
  }

  /** Puts the form away; the layer shows as it is. */
  private closeMask(): void {
    const m = this.masking;
    if (!m) return;
    this.masking = null;
    m.form.element.remove();
    this.mask.setAttribute('aria-expanded', 'false');
    this.preview(null);
  }

  /** The mask chosen, as one step. The view goes on showing it until the step is made. */
  private async setMask(texture: string, id: string, mask: api.LayerMask | null): Promise<void> {
    const m = this.masking;
    this.masking = null;
    m?.form.element.remove();
    this.mask.setAttribute('aria-expanded', 'false');
    this.keysToList();
    const mine = this.previews;
    const t = TEXT.surface.layers.steps;
    await this.setLayer(texture, id, { mask }, mask ? t.mask : t.noMask);
    if (mine === this.previews) this.preview(null);
  }

  /** Keys with the list: the arrows, Home and End pick, Enter renames, Space shows and hides, and the Delete keys delete. The rest are the view's. */
  private key(e: KeyboardEvent): void {
    if (e.target !== this.list) return;
    const deletes = this.d.deletes?.(e) ?? false;
    if (!deletes && (e.ctrlKey || e.metaKey || e.altKey || e.shiftKey)) return;
    const s = this.stack();
    const id = this.pickedId;
    if (!s || !id) return;
    const at = s.stack.layers.findIndex((l) => l.id === id), top = s.stack.layers.length - 1;
    const go: Partial<Record<string, number>> = { ArrowUp: Math.min(top, at + 1), ArrowDown: Math.max(0, at - 1), Home: top, End: 0 };
    // Clicked, the list leaves Home to the view.
    const to = e.code === 'Home' && pressed(this.list) ? undefined : go[e.code];
    if (to !== undefined) {
      this.pick(s.stack.layers[to]!.id);
      this.bringIntoList(s.stack.layers[to]!.id);
    } else if (deletes) this.ifOpen('delete', () => void this.run('delete'));
    else if (e.code === 'Enter' || e.code === 'NumpadEnter') this.rename(id);
    else if (e.code === 'Space') this.ifOpen('toggle', () => void this.toggle(id));
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** Runs `go` when the button for `a` is open; else says what its tip says and does nothing (the key is the list's all the same). */
  private ifOpen(a: ToolAction | 'toggle', go: () => void): void {
    const why = a === 'toggle' ? this.whyNoChange() : this.available(a);
    if (why === null || why === true) go();
    else this.d.status(why, 'note');
  }

  /** Why the layers can't be changed now, or null. */
  private whyNoChange(): string | null {
    const s = this.stack();
    const entry = this.d.host().companion.surface;
    if (!s || !entry) return TEXT.surface.layers.actions.notLayered;
    return stackLocked(s.stack);
  }

  /** Scrolls the list, and nothing else, so that row `id` shows whole. */
  private bringIntoList(id: string): void {
    const r = this.rows.get(id)?.el.getBoundingClientRect(), box = this.list.getBoundingClientRect();
    if (!r) return;
    if (r.top < box.top) this.list.scrollTop -= box.top - r.top;
    else if (r.bottom > box.bottom) this.list.scrollTop += r.bottom - box.bottom;
  }

  // ---------------------------------------------------------------- what is shown

  /** The stack of the texture row picked, or null. */
  private stack(): Stacked | null {
    return stackOf(this.d.host().companion, this.d.chosen());
  }

  /** The layer picked in the list now, or null with no list. */
  get pickedId(): string | null {
    const s = this.stack();
    return s ? pickedLayer(s.stack, this.picked.get(s.texture.id) ?? null) : null;
  }

  /** `l` with the settings asked for and not made yet. */
  private asAsked(texture: string, l: Layer): Layer {
    const on = this.d.host();
    return this.waiting.reduce((x, w) => (w.on === on && w.texture === texture && w.layer === l.id ? ({ ...x, ...w.patch } as Layer) : x), l);
  }

  /** Layer `id` of the picked texture as the list shows it. */
  private shownLayer(id: string): Layer | undefined {
    const s = this.stack();
    return s ? this.shownLayerOf(s.texture.id, id) : undefined;
  }

  /** Layer `id` of texture `texture` in the open design as the list shows it. */
  private shownLayerOf(texture: string, id: string): Layer | undefined {
    const l = stackOf(this.d.host().companion, texture)?.stack.layers.find((x) => x.id === id);
    return l ? this.asAsked(texture, l) : undefined;
  }

  /** Whether action `a` can run on the picked layer now: true, or why not. */
  available(a: ToolAction): true | string {
    const s = this.stack();
    return layerActionOpen(this.d.host().companion, s, s ? (this.picked.get(s.texture.id) ?? null) : null, a);
  }

  /** Shows the picked texture's layers as the design has them now. Cheap when nothing changed: rows are updated in place. */
  refresh(): void {
    if (this.disposed) return;
    const t = TEXT.surface.layers.panel;
    const h = this.d.host();
    const id = this.d.chosen();
    const texture = listOf(h)?.textures.find((x) => x.id === id);
    const entry = h.companion.surface;
    const s = stackOf(h.companion, id);
    if (this.textureNow !== id || this.hostNow !== h) {
      // Layer ids are the same from one texture, and one design, to the next: nothing held by id crosses.
      this.menu.close();
      this.forgetRows(new Set());
      this.textureNow = id;
      this.hostNow = h;
      // A slider held down goes with them: the hand is on the layer of another texture or design now. (The preview tells the list, which comes back here.)
      if (this.sliding) {
        this.sliding = { ...this.sliding, dropped: true };
        this.preview(null);
      }
      this.closeMask();
    }
    this.title.textContent = texture?.name ?? '';
    this.size.textContent = s ? t.size(s.stack.size[0], s.stack.size[1]) : '';
    this.head.hidden = !texture;
    this.element.dataset.state = !texture ? 'none' : s ? 'layers' : 'plain';
    for (const e of [this.set, this.bar, this.list]) e.hidden = !s;
    if (this.masking && (!s || !s.stack.layers.some((l) => l.id === this.masking!.layer) || this.masking.texture !== s.texture.id || this.masking.layer !== this.pickedId || stackLocked(s.stack))) this.closeMask();
    this.empty.hidden = !!s;
    this.start.hidden = !texture || !!s;
    this.note.hidden = true;
    if (!s || !entry) {
      this.forgetRows(new Set());
      this.fill.show('', null, true);
      const start = texture && startChoice(h, texture);
      this.empty.textContent = start ? start.about : t.none;
      this.start.disabled = !!start?.why;
      this.start.title = start ? (start.why ?? start.tip) : '';
      return;
    }
    const locked = stackLocked(s.stack);
    const problem = stackProblem(h.companion, s.texture.id, s.stack);
    const picked = pickedLayer(s.stack, this.picked.get(s.texture.id) ?? null);
    this.picked.set(s.texture.id, picked);
    // Why the layers can't be shown, or that the game's sheet is behind them.
    const lost = api.misplacedLayers(h.design, h.companion).find((x) => x.texture === s.texture.id);
    if (problem) this.say(problem);
    else if (lost) this.say(t.misplaced(lost.why));
    else if (this.d.mode() === 'game' && this.d.due().has(s.texture.id)) this.say(t.gameBehind);
    const open = layerChoices(s.stack, picked, entry);
    for (const [name, b] of Object.entries(this.tools) as [ToolAction, HTMLButtonElement][]) {
      const c = open.find((x) => x.action === name)!;
      b.disabled = !c.enabled || !!locked;
      b.title = c.enabled ? t[`${name}Tip`] : (c.why ?? t[`${name}Tip`]);
    }
    // The rows, top first, kept by layer id.
    const outside = this.d.outside.list().filter((e) => e.texture === s.texture.id);
    const layers = s.stack.layers.map((l) => this.asAsked(s.texture.id, l)).reverse();
    this.forgetRows(new Set(layers.map((l) => l.id)));
    for (const l of layers) this.fillRow(this.rows.get(l.id) ?? this.makeRow(l.id), l, entry, l.id === picked, locked, outside.find((e) => e.layer === l.id) ?? null);
    this.list.setAttribute('aria-activedescendant', this.rows.get(picked)!.el.id);
    placeRows(this.list, layers.map((l) => this.rows.get(l.id)!.el), this.renaming && this.rows.get(this.renaming.id)!.el);
    this.showControls(layers.find((l) => l.id === picked)!, !!locked);
    this.fill.show(s.texture.id, layers.find((l) => l.id === picked)!, !!locked);
    this.thumbs.forgetExcept(new Set(s.stack.layers.flatMap((l) => (l.file !== undefined ? [l.file] : []))));
    this.drawThumbs();
  }

  /** Shows layer `l` in the controls above the list. A slider held down, and a figure being typed, keep what the user has there. */
  private showControls(l: Layer, off: boolean): void {
    for (const c of [this.opacity, this.figure, this.blend]) c.disabled = off;
    const held = this.sliding && !this.sliding.dropped;
    if (!held) this.opacity.value = String(Math.round(l.opacity * 100));
    if (document.activeElement !== this.figure) this.figure.value = held ? `${this.opacity.value}%` : pct(l.opacity);
    this.blend.value = l.blend;
    this.mask.disabled = off;
    const m = TEXT.surface.layers.mask;
    this.mask.textContent = m.button(maskWords((l.mask as api.LayerMask | undefined) ?? undefined));
    this.mask.title = m.buttonTip;
  }

  private say(text: string): void {
    this.note.hidden = false;
    this.note.textContent = text;
  }

  private forgetRows(keep: ReadonlySet<string>): void {
    if (this.renaming && !keep.has(this.renaming.id)) this.renaming.end(false);
    for (const [id, r] of [...this.rows]) {
      if (keep.has(id)) continue;
      r.el.remove();
      this.rows.delete(id);
    }
  }

  private makeRow(id: string): Row {
    const row = el('div', 'ly-row');
    row.setAttribute('role', 'option');
    row.id = `${this.idBase}-${id}`;
    row.dataset.layer = id;
    row.draggable = true;
    const eye = el('button', 'ly-eye');
    eye.type = 'button';
    // By keys, the list itself shows and hides the picked layer.
    eye.tabIndex = -1;
    eye.addEventListener('mousedown', (e) => e.preventDefault());
    eye.addEventListener('click', (e) => {
      e.stopPropagation();
      // The eye takes no keys of its own (a press on it is prevented), so the list gets them: Delete then means the layer shown as picked.
      this.list.focus();
      this.pick(id);
      void this.toggle(id);
    });
    const thumb = el('span', 'ly-thumb');
    const name = el('span', 'ly-name');
    name.addEventListener('dblclick', (e) => {
      e.stopPropagation();
      this.rename(id);
    });
    const about = el('span', 'ly-about');
    const edit = el('button', 'ly-eye ly-edit');
    edit.type = 'button';
    edit.hidden = true;
    edit.append(icon('pencil'));
    edit.addEventListener('click', (e) => {
      e.stopPropagation();
      this.pick(id);
      const texture = this.stack()?.texture.id;
      if (texture) this.d.openRecipe?.(texture, id);
    });
    const end = el('span');
    end.style.display = 'flex';
    end.style.alignItems = 'center';
    end.append(about, edit, moreButton(TEXT.surface.layers.panel.more, (at) => {
      this.pick(id);
      this.openMenu(id, at);
    }));
    const warn = el('button', 'ly-warn');
    warn.type = 'button';
    warn.hidden = true;
    row.append(el('span', 'ly-grip'), eye, thumb, name, end, warn);
    const r: Row = { el: row, eye, thumb, canvas: null, name, edit, about, warn, drawn: undefined };
    this.rows.set(id, r);
    // Picking, the right-click menu, dragging to reorder.
    row.addEventListener('click', () => this.pick(id));
    row.addEventListener('contextmenu', (e) => {
      e.preventDefault();
      this.pick(id);
      this.openMenu(id, e);
    });
    // A press on a control is that control's, not the start of a drag of the row.
    row.addEventListener('pointerdown', (e) => void (row.draggable = !((e.target as HTMLElement | null)?.closest?.('.ly-eye, .ly-warn, .row-more, input') ?? null)), true);
    row.addEventListener('dragstart', (e) => {
      this.dragged = id;
      e.dataTransfer?.setData(MIME, id);
      if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
    });
    row.addEventListener('dragend', () => {
      this.dragged = null;
      this.clearMarks();
    });
    row.addEventListener('dragover', (e) => {
      if (this.dragged === null) return;
      e.preventDefault();
      const above = this.upperHalf(row, e);
      this.clearMarks();
      row.classList.add(above ? 'drop-above' : 'drop-below');
    });
    row.addEventListener('drop', (e) => {
      if (this.dragged === null) return;
      e.preventDefault();
      e.stopPropagation();
      const above = this.upperHalf(row, e);
      const from = this.dragged;
      this.dragged = null;
      this.clearMarks();
      void this.dropLayer(from, id, above);
    });
    return r;
  }

  /** Puts layer `l` in its row. */
  private fillRow(r: Row, l: Layer, entry: Entry, picked: boolean, locked: string | null, outside: OutsideEdit | null): void {
    const t = TEXT.surface.layers.panel;
    r.el.classList.toggle('on', picked);
    r.el.classList.toggle('hidden', !l.visible);
    r.el.setAttribute('aria-selected', String(picked));
    // The file as it stands on disk, or that a save gives it one: nothing for a fill layer, which has none.
    const file = l.file === undefined ? '' : l.sha256 !== undefined ? t.fileTip(l.file) : fileLine(l, this.fromFile(l))!;
    r.el.title = file ? `${t.rowTip(t.kinds[l.kind])} ${file}` : t.rowTip(t.kinds[l.kind]);
    r.eye.replaceChildren(icon(l.visible ? 'eye' : 'eye-off'));
    r.eye.title = l.visible ? t.hideTip : t.showTip;
    r.eye.setAttribute('aria-label', l.visible ? t.hide : t.show);
    r.eye.setAttribute('aria-pressed', String(l.visible));
    r.eye.disabled = !!locked;
    if (r.name.textContent !== l.name) r.name.textContent = l.name;
    r.name.title = t.nameTip(l.name);
    r.edit.hidden = !this.d.openRecipe || !(l.strips || l.text || l.screen);
    r.edit.title = TEXT.surface.sheets.editTip(l.name);
    r.edit.setAttribute('aria-label', r.edit.title);
    const about = t.about(Math.round(l.opacity * 100), l.blend);
    r.about.textContent = about;
    // The picked layer's figures stand above the list: its row gives the room to the name.
    r.about.hidden = about === '' || picked;
    this.fillThumb(r, l, entry);
    r.warn.hidden = outside === null;
    if (outside) {
      // A few words on the row; the question whole in the tooltip and over the answers.
      r.warn.textContent = TEXT.surface.layers.outside[outside.why];
      r.warn.title = outsideWords(outside, this.d.host().companion).text;
      r.warn.onclick = (e: Event) => {
        e.stopPropagation();
        this.answerMenu(outside, e as MouseEvent);
      };
    }
  }

  /** Whether layer `l` came from a file: the session read it off the record, or its pixels aren't here, as only a file can have them. */
  private fromFile(l: Layer): boolean {
    const entry = this.d.host().companion.surface;
    return l.file !== undefined && (this.d.offRecord?.(l.file) === true || (!!entry && !hasPixels(entry, l)));
  }

  /** Layer `l`'s thumbnail where it has no pixels to draw: a swatch of its fill, or nothing. */
  private fillThumb(r: Row, l: Layer, entry: Entry): void {
    const raster = l.kind === 'fill' || l.file === undefined ? undefined : entry.pixels?.[l.file];
    r.thumb.style.background = l.kind === 'fill' ? fillCss(entry, l.fill) : '';
    // A recipe has no pixels to make a thumbnail of: its kind's icon stands for it.
    const glyph = l.strips ? 'layers' : l.text ? 'pencil' : l.screen ? 'square-square' : null;
    if (glyph && r.thumb.dataset.glyph !== glyph) r.thumb.replaceChildren(icon(glyph));
    if (glyph) r.thumb.dataset.glyph = glyph;
    if (raster) return;
    r.canvas?.remove();
    r.canvas = null;
    r.drawn = undefined;
  }

  /** Draws the thumbnails whose pixels changed, for as long as a frame can spare; the rest come in the next turns, top first. */
  private drawThumbs(): void {
    const s = this.stack();
    const entry = this.d.host().companion.surface;
    if (this.disposed || !s || !entry) return;
    const now = this.d.now ?? (() => performance.now());
    const until = now() + THUMBS_MS;
    for (const l of [...s.stack.layers].reverse()) {
      const r = this.rows.get(l.id);
      const raster = l.kind === 'fill' || l.file === undefined ? undefined : entry.pixels?.[l.file];
      if (!r || !raster || r.drawn === raster) continue;
      if (now() >= until) {
        if (this.thumbsAsked) return;
        this.thumbsAsked = true;
        (this.d.schedule ?? ((run) => void setTimeout(run, 0)))(() => {
          this.thumbsAsked = false;
          this.drawThumbs();
        });
        return;
      }
      const th = this.thumbs.get(l.file!, raster);
      if (!r.canvas) {
        r.canvas = el('canvas');
        r.thumb.append(r.canvas);
      }
      r.canvas.width = th.w;
      r.canvas.height = th.h;
      const g = typeof r.canvas.getContext === 'function' ? r.canvas.getContext('2d') : null;
      if (g && typeof ImageData !== 'undefined') g.putImageData(new ImageData(th.px as Uint8ClampedArray<ArrayBuffer>, th.w, th.h), 0, 0);
      r.drawn = raster;
    }
  }

  // ---------------------------------------------------------------- picking, menus and drags

  private pick(id: string): void {
    const s = this.stack();
    if (!s || this.picked.get(s.texture.id) === id) return;
    this.picked.set(s.texture.id, id);
    this.refresh();
  }

  private upperHalf(row: HTMLElement, e: DragEvent): boolean {
    const b = row.getBoundingClientRect();
    return e.clientY < b.top + b.height / 2;
  }

  private clearMarks(): void {
    for (const r of this.rows.values()) r.el.classList.remove('drop-above', 'drop-below');
  }

  private takes(e: DragEvent): boolean {
    return !!this.stack() && e.dataTransfer?.types.includes('Files') === true;
  }

  /** The right-click menu of layer `id`: the same actions as the buttons, with words. */
  private openMenu(id: string, e: { readonly clientX: number; readonly clientY: number }): void {
    const s = this.stack();
    const l = this.shownLayer(id);
    if (!s || !l) return;
    const t = TEXT.surface.layers.panel;
    const open = layerChoices(s.stack, id, this.d.host().companion.surface);
    const locked = stackLocked(s.stack);
    const words: Record<LayerAction, string> = { add: t.menu.add, addFill: t.menu.addFill, addImage: t.menu.addImage, mask: t.menu.mask, duplicate: t.menu.duplicate, delete: t.menu.delete, up: t.menu.up, down: t.menu.down, rename: t.menu.rename, toggle: l.visible ? t.hide : t.show };
    const order: LayerAction[] = ['rename', 'toggle', 'mask', 'add', 'addFill', 'addImage', 'duplicate', 'delete', 'up', 'down'];
    const choices: MenuChoice<LayerAction>[] = order.map((a, i) => {
      const c = open.find((x) => x.action === a)!;
      return { id: a, label: words[a], enabled: c.enabled && !locked, ...(c.why ? { why: c.why } : locked ? { why: locked } : {}), ...(a === 'add' || a === 'up' ? { separator: i > 0 } : {}) };
    });
    const box = this.element.getBoundingClientRect();
    const file = fileLine(l, this.fromFile(l));
    this.menu.show(this.element, [e.clientX - box.left, e.clientY - box.top], l.name, choices, (c) => void this.run(c.id), file === null ? {} : { note: file });
  }

  /** The answers to an outside edit, as a menu under the pointer. */
  private answerMenu(e: OutsideEdit, at: MouseEvent): void {
    const w = outsideWords(e, this.d.host().companion);
    const box = this.element.getBoundingClientRect();
    this.menu.show(
      this.element,
      [at.clientX - box.left, at.clientY - box.top],
      w.text,
      w.answers.map((a) => ({ id: a.id, label: a.label, enabled: true })),
      (c) => void this.answerOutside(e, c.id),
    );
  }

  /** The user's answer to an outside edit, passed to the session; what went wrong, if anything did, is shown. */
  async answerOutside(e: OutsideEdit, a: OutsideAnswer): Promise<void> {
    await sayAnswer(this.d.outside.answer(e, a), (text) => this.d.status(text, 'problem'));
    this.refresh();
  }

  // ---------------------------------------------------------------- the edits

  /** Runs the action `a` on the picked layer. */
  async run(a: LayerAction): Promise<boolean> {
    const s = this.stack();
    const id = this.pickedId;
    if (!s || !id) return false;
    const t = TEXT.surface.layers.steps;
    const texture = s.texture.id;
    switch (a) {
      case 'add': return this.step(texture, id, (x) => [t.add, api.addLayer(texture, { kind: 'paint', at: x.at + 1 })]);
      case 'addFill': return this.addFill(texture, id);
      case 'addImage': return this.addImage();
      case 'duplicate': return this.step(texture, id, (x) => {
        const edits = duplicateEdits(texture, x.l, x.at + 1);
        return typeof edits === 'string' ? edits : [t.duplicate(x.l.name), ...edits];
      });
      case 'delete': return this.step(texture, id, (x) => (x.s.stack.layers.length < 2 ? TEXT.surface.layers.why.lastLayer : [t.remove(x.l.name), api.removeLayer(texture, id)]));
      case 'up': return this.step(texture, id, (x) => (x.at === x.s.stack.layers.length - 1 ? TEXT.surface.layers.why.alreadyTop : [t.move(x.l.name), api.moveLayer(texture, id, x.at + 1)]));
      case 'down': return this.step(texture, id, (x) => (x.at === 0 ? TEXT.surface.layers.why.alreadyBottom : [t.move(x.l.name), api.moveLayer(texture, id, x.at - 1)]));
      case 'rename': return this.rename(id), true;
      case 'toggle': return this.toggle(id);
      case 'mask': return this.openMask(id);
    }
  }

  /** Resolves once every edit asked for so far has been made or refused: Ctrl+Z waits for this, so it takes back the newest one. */
  async settled(): Promise<void> {
    await this.tail;
  }

  /** Runs `go` when the edits asked for before it have been made or refused, on the design open now. */
  private inTurn(go: (on: LayersHost) => Promise<boolean>): Promise<boolean> {
    const on = this.d.host();
    const mine = this.tail.then(() => go(on));
    this.tail = mine.catch(() => undefined);
    return mine.finally(() => this.refresh());
  }

  /**
   * One step on layer `id` of texture `texture`, in its turn: `make` sees the layers as they are then, and gives the step's
   * name with its edits, or why there is none now. True when it was made.
   */
  private step(texture: string, id: string, make: (x: { s: Stacked; l: Layer; at: number }) => readonly [string, ...api.Edit[]] | string | null): Promise<boolean> {
    return this.inTurn(async (on) => {
      const s = stackOf(on.companion, texture);
      const at = s?.stack.layers.findIndex((l) => l.id === id) ?? -1;
      const made = s && at >= 0 ? make({ s, l: s.stack.layers[at]!, at }) : TEXT.surface.layers.why.layerGone;
      if (made === null) return false;
      if (typeof made === 'string') return this.d.status(made, 'note'), false;
      const [label, ...edits] = made;
      return this.d.commit(label, edits, on);
    });
  }

  /** Layer `id` set as `patch` says, as one step; the list shows it from now on. */
  private async setLayer(texture: string, id: string, patch: Patch, label: (name: string) => string): Promise<boolean> {
    const asked = { on: this.d.host(), texture, layer: id, patch };
    this.waiting.push(asked);
    const made = this.step(texture, id, (x) => [label(x.l.name), api.setLayer(texture, id, patch)]);
    this.refresh();
    try {
      return await made;
    } finally {
      this.waiting = this.waiting.filter((w) => w !== asked);
      this.refresh();
    }
  }

  private async toggle(id: string): Promise<boolean> {
    const texture = this.stack()?.texture.id;
    const l = this.shownLayer(id);
    if (!texture || !l) return false;
    return this.setLayer(texture, id, { visible: !l.visible }, l.visible ? TEXT.surface.layers.steps.hide : TEXT.surface.layers.steps.show);
  }

  /** Makes the opacity step at release; the preview ends with it, unless another drag has begun one since. */
  private async setOpacity(texture: string, id: string, v: number): Promise<void> {
    const mine = this.previews;
    await this.setLayer(texture, id, { opacity: v }, TEXT.surface.layers.steps.opacity);
    if (mine === this.previews) this.preview(null);
  }

  /** Add Fill: a layer of one gray over the whole sheet, above layer `above`, as one step. It is picked, so its color stands above the list. */
  private async addFill(texture: string, above: string): Promise<boolean> {
    const on = this.d.host();
    const ids = (): string[] => stackOf(on.companion, texture)?.stack.layers.map((l) => l.id) ?? [];
    let had: string[] = [];
    const made = await this.step(texture, above, (x) => {
      had = ids();
      return [TEXT.surface.layers.steps.addFill, api.addLayer(texture, { kind: 'fill', fill: NEW_FILL, at: x.at + 1 })];
    });
    const id = ids().find((x) => !had.includes(x));
    if (!made || id === undefined || this.d.host() !== on) return made;
    this.picked.set(texture, id);
    this.refresh();
    this.sayGrowth(texture);
    return true;
  }

  /** Layer `id`'s fill set, as one step; the color shown under the picker stays until it is made. */
  private async setFill(texture: string, id: string, fill: Fill): Promise<void> {
    const mine = this.previews, was = this.shownLayerOf(texture, id)?.fill;
    const made = await this.setLayer(texture, id, { fill }, TEXT.surface.layers.steps.fill);
    if (mine === this.previews) this.preview(null);
    if (made && isGradient(fill) && was && !isGradient(was)) this.sayGrowth(texture);
  }

  /** Says what more colors cost a texture stored in two. */
  private sayGrowth(texture: string): void {
    const note = growthNote(this.d.host(), texture);
    if (note) this.d.status(note, 'note');
  }

  /** Layer `from` dropped on the upper or lower half of row `row`: one step, or none when it stays where it is. */
  async dropLayer(from: string, row: string, above: boolean): Promise<boolean> {
    const texture = this.stack()?.texture.id;
    if (!texture) return false;
    return this.step(texture, from, ({ s, l, at }) => {
      const onto = s.stack.layers.findIndex((x) => x.id === row);
      const to = onto < 0 ? null : dropPlace(at, onto, above);
      return to === null ? null : [TEXT.surface.layers.steps.move(l.name), api.moveLayer(texture, from, to)];
    });
  }

  /** The layer's name in a box over its row: Enter or leaving it keeps the new name, Esc leaves the old one. */
  rename(id: string | null): void {
    const texture = this.stack()?.texture.id;
    const row = id === null ? undefined : this.rows.get(id);
    const l = id === null ? undefined : this.shownLayer(id);
    if (!texture || !row || !l || !id) return;
    this.renaming?.end(true);
    const input = el('input', 'rename');
    input.type = 'text';
    input.value = l.name;
    input.setAttribute('aria-label', TEXT.surface.renameLabel(l.name));
    const mine = {
      id,
      end: (keep: boolean): void => {
        if (this.renaming !== mine) return;
        this.renaming = null;
        const name = input.value.trim();
        input.remove();
        row.name.hidden = false;
        if (keep && name && name !== l.name) void this.setLayer(texture, id, { name }, TEXT.surface.layers.steps.rename);
      },
    };
    input.addEventListener('keydown', (e) => {
      e.stopPropagation(); // the list's and the view's keys stay out of the box
      if (e.code === 'Enter' || e.code === 'NumpadEnter') mine.end(true);
      else if (e.code === 'Escape') mine.end(false);
      else return;
      this.list.focus();
    });
    input.addEventListener('blur', () => mine.end(true));
    row.name.hidden = true;
    row.el.insertBefore(input, row.name);
    this.renaming = mine;
    input.focus();
    input.select();
  }

  /** Start Layers on texture `id` (the row picked): its picture becomes the bottom layer. */
  async startLayers(id: string | null = this.d.chosen()): Promise<boolean> {
    const h = this.d.host();
    const tex = listOf(h)?.textures.find((x) => x.id === id);
    if (!id || !tex) return false;
    const { why } = startChoice(h, tex);
    if (why) return this.d.status(why, 'problem'), false;
    let sources: Record<string, Uint8Array>;
    try {
      sources = await this.d.sources();
    } catch {
      this.d.status(TEXT.surface.layers.panel.noSources, 'problem');
      return false;
    }
    // Pressed twice, the second finds the layers there.
    return this.inTurn(async () => stackOf(h.companion, id) === null && this.d.commit(TEXT.surface.layers.steps.start(tex.name), [api.startStack(id, { sources })], h));
  }

  /** Add Image as Layer: a picture file from the dialog (or `file`, dropped), as a layer above the picked one. */
  async addImage(file?: { name: string; bytes: Uint8Array }): Promise<boolean> {
    const s = this.stack();
    const above = this.pickedId;
    const on = this.d.host();
    if (!s || !above) return false;
    const t = TEXT.surface.layers.panel;
    let pic = file;
    if (!pic) {
      const got = await this.d.pick();
      if (!got.ok) {
        if (got.reason !== 'cancelled') this.d.status(got.reason, 'problem');
        return false;
      }
      pic = got;
    }
    const ask = async (from: readonly [number, number]): Promise<LayerFit | null> => {
      const n = await this.d.ask(t.sizeAsk(pic!.name, from[0], from[1], s.stack.size[0], s.stack.size[1]), [t.fit, t.keepPixels, t.cancel]);
      return n === 0 ? 'fit' : n === 1 ? 'middle' : null;
    };
    let made: Awaited<ReturnType<typeof layerPicture>>;
    try {
      made = await layerPicture(pic.bytes, s.stack.size, ask, this.d.tools);
    } catch {
      this.d.status(TEXT.surface.import.cantRead(pic.name), 'problem');
      return false;
    }
    if (!made) return false;
    // The list may have changed while the picture was read or the question asked, and another design may have opened.
    if (this.d.host() !== on) return this.d.status(TEXT.document.closedHost, 'problem'), false;
    const stem = pic.name.replace(/\.[^.]*$/, '').trim();
    const { png } = made;
    return this.inTurn(async () => {
      const now = stackOf(on.companion, s.texture.id);
      if (!now) return this.d.status(TEXT.surface.layers.why.layerGone, 'note'), false;
      // Above the layer that was picked; on top when it is gone. A picture of the size the layers had is refused by core when they have another.
      const i = now.stack.layers.findIndex((l) => l.id === above);
      const at = i < 0 ? now.stack.layers.length : i + 1;
      return this.d.commit(TEXT.surface.layers.steps.addImage(stem || pic!.name), [api.addLayer(s.texture.id, { kind: 'image', ...(stem ? { name: stem } : {}), png, at })], on);
    });
  }

  /** Picture files dropped on the panel: the first becomes a layer, and the rest are said. */
  async dropFiles(files: readonly File[]): Promise<boolean> {
    const f = files[0];
    if (!f) return false;
    if (files.length > 1) this.d.status(TEXT.surface.dropFirstOnly(f.name, files.length), 'note');
    const { droppedPicture } = await import('../palette-panel');
    const pic = await droppedPicture(f);
    if (!pic.ok) return this.d.status(pic.reason, 'problem'), false;
    return this.addImage(pic);
  }

  dispose(): void {
    this.renaming?.end(true);
    this.closeMask();
    this.offUnits();
    this.disposed = true;
    this.menu.close();
    this.element.remove();
  }
}

/**
 * Puts `order` in `list`, moving only the rows that aren't where they belong and never `keep`: an element taken out of the
 * page and put back loses the keys, and what is typed next goes to the view's shortcuts.
 */
function placeRows(list: HTMLElement, order: readonly HTMLElement[], keep: HTMLElement | null): void {
  const at = keep ? order.indexOf(keep) : -1;
  let next: Element | null = at < 0 ? (list.children[0] ?? null) : keep!.nextElementSibling;
  for (const r of order.slice(at + 1)) {
    if (r === next) next = r.nextElementSibling;
    else list.insertBefore(r, next);
  }
  for (let i = at - 1, below = keep!; i >= 0; below = order[i]!, i--) if (below.previousElementSibling !== order[i]) list.insertBefore(order[i]!, below);
}

/** A CSS color for a fill: its color, or a gradient between its two. */
function fillCss(entry: Entry, f: Layer['fill']): string {
  const css = (c: { readonly name: string } | { readonly rgba: readonly number[] }): string => {
    const [r, g, b, a] = 'rgba' in c ? c.rgba : [...(entry.colors?.[c.name] ?? [128, 128, 128]), 255];
    return `rgba(${r}, ${g}, ${b}, ${(a! / 255).toFixed(3)})`;
  };
  if (!f) return '';
  if ('kind' in f) return f.kind === 'linear' ? `linear-gradient(${f.to[2] > f.from[2] ? 0 : f.to[2] < f.from[2] ? 180 : 90}deg, ${css(f.colors[0])}, ${css(f.colors[1])})` : `radial-gradient(${css(f.colors[0])}, ${css(f.colors[1])})`;
  return css(f);
}
