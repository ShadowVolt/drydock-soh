// SPDX-License-Identifier: MIT
// What the sheet forms share: a form that holds a draft of one thing in the design (a sheet's strips, a
// display, a line of text, an own screen style), shows what it would look like and cost before it is applied, and makes
// one undo step with Apply. Enter applies, Esc leaves.
//
// The design can move on while a form is open (Claude edits the same document). The form then takes the design's new
// values for every field the user hasn't touched and keeps the ones the user has (`merge`), says so, and puts the typed
// text and the caret back where they were.
//
// Prior art: the mask form (paint/mask-form.ts), and the three-way merge of a version control system, field by field.
import * as api from '@drydock-soh/core/api';
import type { Units } from '../../../shared/ipc';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import type { StatusFn } from '../../status-message';
import { parseLength, toDisplay } from '../../units';
import { noAnswer } from '../../core-log';
import { letGo } from '../uv-transform';
import type { PictureOf } from './strips';

export const el = <K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text = ''): HTMLElementTagNameMap[K] => {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text) e.textContent = text;
  return e;
};

export function button(text: string, tip: string, run: () => void, cls = ''): HTMLButtonElement {
  const b = el('button', cls, text);
  b.type = 'button';
  b.title = tip;
  b.addEventListener('click', run);
  return b;
}

/** What the sheet forms, the pane and the column's cards ask of the page. */
export interface SheetsDeps {
  host(): DocumentHost;
  /** The texture row picked in the palette, or null. */
  chosen(): string | null;
  /** Picks texture `id`'s row. */
  choose(id: string): void;
  status: StatusFn;
  units(): Units;
  /** The edits as one undo step named `label` of design `on`; true when it was made (a refusal is said in the status bar). */
  commit(label: string, edits: readonly api.Edit[], on: DocumentHost): Promise<boolean>;
  /** The source pictures core needs to start layers. */
  sources(): Promise<api.SurfaceSources>;
  /** The faces picked in the view. */
  faces(): api.UvSelection[];
  /** Picks `faces` in the view, in place of the pick there. */
  pick?(faces: readonly api.UvSelection[]): void;
  /** Texture `id`'s picture, or null while it is read (the forms, the pane and the cards are drawn again when it is there) or when there is none. */
  picture?(id: string): PictureOf | null;
  /** Edit Strips on texture `id`: in the pane, or the form of a sheet that Drydock draws. */
  openPicture?(id: string): void;
  /** What puts a picture of the game's library, or of a file, in the texture list as a step and gives its id; null where there is no list on show. */
  addPicture?(): ((from: 'library' | 'file') => Promise<string | null>) | null;
  /** A question with buttons: the index of the one chosen. */
  ask(message: string, buttons: string[]): Promise<number>;
  /** A font file of the user's, made known to the core; left out where there is no file dialog for fonts. */
  pickFont?(): Promise<{ ok: true; file: string; sha256: string } | { ok: false; reason: string }>;
}

// ---------------------------------------------------------------- values

/** Whether two plain values say the same. A key with undefined counts as left out. */
export function same(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true;
  if (!a || !b || typeof a !== 'object' || typeof b !== 'object') return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const x = a as Record<string, unknown>, y = b as Record<string, unknown>;
  return [...new Set([...Object.keys(x), ...Object.keys(y)])].every((k) => same(x[k], y[k]));
}

type Id = { readonly id: string };
const isObject = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v);
const byId = (v: unknown): v is Id[] => Array.isArray(v) && v.every((x) => isObject(x) && typeof x.id === 'string');

/**
 * The user's draft `mine`, begun from `base`, laid on `theirs`, what the design says now: a value the user left alone
 * follows the design, one the user changed stays. Lists whose items have ids (strips) are matched by id.
 */
export function merge<T>(base: T, mine: T, theirs: T): T {
  if (same(mine, base)) return theirs;
  if (same(theirs, base)) return mine;
  if (byId(base) && byId(mine) && byId(theirs)) {
    const b = new Map(base.map((x) => [x.id, x])), m = new Map(mine.map((x) => [x.id, x])), t = new Map(theirs.map((x) => [x.id, x]));
    // The user's order when they changed it, else the design's.
    const order = (xs: Id[]): string => xs.map((x) => x.id).filter((i) => b.has(i) && m.has(i) && t.has(i)).join(' ');
    const [first, second] = order(mine) !== order(base) ? [mine, theirs] : [theirs, mine];
    const ids = first.map((x) => x.id);
    second.forEach((x, i) => {
      if (!ids.includes(x.id)) ids.splice(Math.min(i, ids.length), 0, x.id);
    });
    return ids.flatMap((id) => {
      const was = b.get(id), me = m.get(id), them = t.get(id);
      if (!was) return [me ?? them!];
      if (!me) return [];
      if (!them) return same(me, was) ? [] : [me];
      return [merge(was, me, them)];
    }) as T;
  }
  if (isObject(base) && isObject(mine) && isObject(theirs)) {
    const out: Record<string, unknown> = {};
    for (const k of new Set([...Object.keys(mine), ...Object.keys(theirs)])) {
      const v = merge(base[k], mine[k], theirs[k]);
      if (v !== undefined) out[k] = v;
    }
    return out as T;
  }
  return mine;
}

/** Trailing zeros say nothing in a field. */
export const plain = (v: number, digits = 3): string => String(Number(v.toFixed(digits)));

// ---------------------------------------------------------------- a trial

export type Trial = { readonly design: api.Design; readonly companion: api.Companion; readonly notes: readonly string[] } | { readonly refused: string };

/** The edits run on the page as core runs them: the design and companion after, nothing changed. Let go of the design with `endTrial`. */
export function trial(h: { readonly design: api.Design; readonly companion: api.Companion }, edits: readonly api.Edit[]): Trial {
  try {
    const cmd = edits.length === 1 ? api.commandOf(edits[0]!) : api.commandOfEdits(edits, 'Preview');
    const r = cmd.run(h.design as never, h.companion as never) as { design: api.Design; change: { notes?: readonly string[] } };
    const companion = (cmd as unknown as { companion(c: api.Companion, d: api.Design): api.Companion }).companion(h.companion, r.design);
    return { design: r.design, companion, notes: r.change.notes ?? [] };
  } catch (err) {
    if (!(err instanceof Error) || err.name !== 'SohError') noAnswer('a preview', err);
    return { refused: err instanceof Error ? err.message : String(err) };
  }
}

export function endTrial(t: Trial, shown: api.Design): void {
  if ('design' in t) letGo(t.design, shown);
}

/** The slots the texture list's textures sit on. */
const slotsOf = (c: api.Companion): Set<number> => new Set((c.surface?.textures ?? []).flatMap((x) => (x.place ? [x.place.slot] : [])));

/**
 * The companion with its texture list: a design that keeps none yet has the one its slots make, and without it every
 * texture of the list an edit keeps would count as new, and every slot as taken by the edit.
 */
export function listed(h: { readonly design: api.Design; readonly companion: api.Companion }): api.Companion {
  return h.companion.surface ? h.companion : { ...h.companion, surface: api.surfaceOf(h.design, h.companion) };
}

/** The texture `after` has and `before` hasn't, or null. */
export function newTexture(before: api.Companion, after: api.Companion): api.SurfaceTexture | null {
  const had = new Set((before.surface?.textures ?? []).map((x) => x.id));
  return after.surface?.textures.find((x) => !had.has(x.id)) ?? null;
}

/** The sheet's size in pixels, or null for a texture not painted in layers. */
export function sizeOf(c: api.Companion, texture: string): readonly [number, number] | null {
  const t = c.surface?.textures.find((x) => x.id === texture);
  return t && 'stack' in t.source ? (c.surface!.stacks?.[t.source.stack]?.size ?? null) : null;
}

/** What a change costs, in lines: the sheet's size, against what it is now, and the palette slot. */
export function costLines(before: api.Companion, after: api.Companion, texture: string): string[] {
  const t = TEXT.surface.sheets.cost;
  const now = sizeOf(before, texture), next = sizeOf(after, texture);
  const out: string[] = [];
  if (next) {
    const kb = Math.max(1, Math.round((next[0] * next[1]) / 1000));
    if (!now) out.push(t.newSheet(next[0], next[1], kb));
    else if (now[0] !== next[0] || now[1] !== next[1]) out.push(t.resized(now[0], now[1], next[0], next[1], kb));
    else out.push(t.sameSize(next[0], next[1]));
  }
  const had = slotsOf(before), has = slotsOf(after);
  const added = [...has].filter((s) => !had.has(s));
  // A sheet nobody's faces show yet has no slot, and takes one later.
  const unplaced = after.surface?.textures.find((x) => x.id === texture)?.place === null;
  out.push(added.length ? t.newSlot(added.join(', ')) : unplaced ? t.slotLater : has.size < had.size ? t.fewerSlots : t.noNewSlot);
  return out;
}

// ---------------------------------------------------------------- the form

/** How long after the last change the preview and the cost are worked out, ms. */
const SETTLE_MS = 450;

export interface Change {
  readonly label: string;
  readonly edits: readonly api.Edit[];
  /** The texture whose sheet the edits change; null for a new one. */
  readonly texture: string | null;
  /** Its picture isn't shown (a screen style has none of its own). */
  readonly noPicture?: true;
}

export abstract class DraftForm<D> {
  readonly element: HTMLElement;
  protected draft: D;
  /** The design's values the draft began from. */
  protected base: D;
  private readonly body: HTMLElement;
  private readonly note: HTMLElement;
  private readonly fault: HTMLElement;
  private readonly cost: HTMLElement;
  private readonly picture: HTMLElement;
  private readonly ok: HTMLButtonElement;
  /** The fields whose text can't be taken now, by key. */
  private readonly bad = new Set<string>();
  private timer: ReturnType<typeof setTimeout> | null = null;
  private url: string | null = null;
  private applying = false;
  /** The preview asked for last: one whose reading comes back late is dropped. */
  private asked = 0;

  constructor(protected readonly d: SheetsDeps, private readonly done: () => void, title: string, first: D, applyText: string = TEXT.surface.sheets.apply) {
    const t = TEXT.surface.sheets;
    this.base = first;
    this.draft = structuredClone(first);
    this.element = el('div', 'sh-form');
    this.element.setAttribute('role', 'group');
    this.element.setAttribute('aria-label', title);
    this.body = el('div', 'sh-body');
    this.note = el('p', 'sh-note');
    this.note.setAttribute('role', 'status');
    this.note.hidden = true;
    this.fault = el('p', 'sh-note sh-fault');
    this.fault.setAttribute('role', 'status');
    this.fault.hidden = true;
    this.picture = el('div', 'sh-picture');
    this.picture.hidden = true;
    this.cost = el('div', 'sh-cost');
    this.cost.setAttribute('role', 'status');
    const foot = el('div', 'sh-foot');
    this.ok = button(applyText, t.applyTip, () => void this.apply(), 'primary');
    foot.append(this.ok, button(t.cancel, t.cancelTip, () => this.close()));
    this.element.append(el('div', 'sh-title', title), this.body, this.note, this.picture, this.cost, this.fault, foot);
    this.element.addEventListener('keydown', (e) => {
      const typing = e.target instanceof HTMLInputElement && e.target.type === 'text';
      if (e.code === 'Escape') this.close();
      else if (typing && (e.code === 'Enter' || e.code === 'NumpadEnter')) void this.apply();
      else return;
      e.preventDefault();
      e.stopPropagation();
    });
  }

  /** What the design says now (`base` for a thing being made); null when what the form edits, or goes on, is gone. */
  protected abstract read(): D | null;
  /** The form's fields, from the draft. */
  protected abstract fields(): HTMLElement[];
  /** The step Apply makes, or why there is none. */
  protected abstract change(): Change | string;
  /**
   * Change `c` with what the host has to read for it, for the preview and for Apply alike; `unseen` says why the page
   * can't try it, and stands where the picture and the cost would.
   */
  protected async prepare(c: Change): Promise<{ readonly change: Change; readonly unseen?: string }> {
    return { change: c };
  }
  /** Marks on the preview's picture, of `size` px. */
  protected marks(_after: api.Companion, _texture: string): HTMLElement[] {
    return [];
  }

  /** To be called once the subclass is made. */
  start(): void {
    this.redraw();
    this.changed();
  }

  focus(): void {
    this.element.querySelector<HTMLElement>('input, select, textarea')?.focus({ preventScroll: true });
  }

  /** Another unit is shown, or the picked faces changed. */
  redraw(): void {
    this.refill();
    this.say();
  }

  private refill(): void {
    // The fields are made anew with values that can be taken; only the one being typed in keeps its text.
    const bad = new Set(this.bad);
    this.bad.clear();
    const a = typeof document === 'undefined' ? null : (document.activeElement as HTMLInputElement | null);
    const held = a && this.body.contains(a) && a.dataset?.key ? { key: a.dataset.key, value: a.value, from: a.selectionStart, to: a.selectionEnd } : null;
    this.body.replaceChildren(...this.fields());
    if (!held) return;
    const b = [...this.body.querySelectorAll<HTMLInputElement>('[data-key]')].find((x) => x.dataset.key === held.key);
    if (!b) return;
    if (b.type === 'text' || b.tagName === 'TEXTAREA') {
      b.value = held.value;
      if (bad.has(held.key)) {
        this.bad.add(held.key);
        b.classList.add('bad');
        b.setAttribute('aria-invalid', 'true');
      }
    }
    b.focus({ preventScroll: true });
    if (held.from !== null && (b.type === 'text' || b.tagName === 'TEXTAREA')) b.setSelectionRange(held.from, held.to);
  }

  /** The design took a step. */
  refresh(): void {
    if (this.applying) return;
    const theirs = this.read();
    if (theirs === null) {
      this.d.status(TEXT.surface.sheets.gone, 'note');
      return this.close();
    }
    if (same(theirs, this.base)) return this.later();
    const touched = !same(this.draft, this.base);
    this.draft = structuredClone(merge(this.base, this.draft, theirs));
    this.base = theirs;
    this.note.hidden = !touched;
    this.note.textContent = touched ? TEXT.surface.sheets.moved : '';
    this.redraw();
    this.later();
  }

  /** The draft changed: the fault line at once, the preview and the cost once the typing rests. */
  protected changed(): void {
    this.say();
    this.later();
  }

  /** A change that adds or takes away fields. */
  protected reshape(): void {
    this.redraw();
    this.changed();
  }

  private why(): string | null {
    if (this.bad.size) return TEXT.surface.sheets.badField;
    const c = this.change();
    return typeof c === 'string' ? c : null;
  }

  private say(): void {
    const why = this.why();
    this.fault.hidden = why === null;
    this.fault.textContent = why ?? '';
    this.ok.disabled = why !== null;
  }

  private later(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.cost.classList.add('stale');
    this.asked++;
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.preview();
    }, SETTLE_MS);
  }

  private async preview(): Promise<void> {
    if (this.why() !== null) {
      this.cost.replaceChildren();
      this.showPicture(null, []);
      return;
    }
    const asked = ++this.asked;
    let ready: Awaited<ReturnType<typeof this.prepare>>;
    try {
      ready = await this.prepare(this.change() as Change);
    } catch (err) {
      noAnswer('the source pictures', err);
      ready = { change: this.change() as Change, unseen: TEXT.surface.layers.panel.noSources };
    }
    if (asked !== this.asked) return;
    const { change: c, unseen } = ready;
    if (unseen !== undefined) {
      this.cost.classList.remove('stale');
      this.cost.replaceChildren(el('p', 'sh-note', unseen));
      this.showPicture(null, []);
      return;
    }
    const h = this.d.host();
    const run = trial(h, c.edits);
    this.cost.classList.remove('stale');
    if ('refused' in run) {
      this.cost.replaceChildren(el('p', 'sh-note sh-fault', run.refused));
      this.showPicture(null, []);
      return;
    }
    const before = listed(h);
    const id = c.texture ?? newTexture(before, run.companion)?.id ?? null;
    // Core's note of a new trim sheet ends with the slot sentence the cost lines say already.
    const notes = run.notes.map((n) => n.replace(' It goes on a slot of its own when the first faces are put on a strip.', ''));
    const lines = [...(id ? costLines(before, run.companion, id) : []), ...notes];
    this.cost.replaceChildren(...lines.map((x) => el('p', 'sh-note', x)));
    let png: Uint8Array | null = null;
    if (id && !c.noPicture) {
      try {
        png = api.renderTexture(run.design, run.companion, id);
      } catch (err) {
        noAnswer('the picture of a sheet', err);
      }
    }
    this.showPicture(png, png && id ? this.marks(run.companion, id) : []);
    endTrial(run, h.design);
  }

  private showPicture(png: Uint8Array | null, marks: HTMLElement[]): void {
    if (this.url) URL.revokeObjectURL(this.url);
    this.url = null;
    this.picture.hidden = png === null;
    if (!png) return this.picture.replaceChildren();
    const img = el('img');
    img.alt = TEXT.surface.sheets.previewAlt;
    this.url = img.src = URL.createObjectURL(new Blob([png as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
    const frame = el('div', 'sh-frame');
    frame.append(img, ...marks);
    this.picture.replaceChildren(frame);
  }

  private async apply(): Promise<void> {
    if (this.applying || this.why() !== null) return;
    const h = this.d.host();
    const before = listed(h);
    this.applying = true;
    let c: Change;
    try {
      c = (await this.prepare(this.change() as Change)).change;
    } catch (err) {
      noAnswer('the source pictures', err);
      this.applying = false;
      this.d.status(TEXT.surface.layers.panel.noSources, 'problem');
      return;
    }
    const made = await this.d.commit(c.label, c.edits, h);
    this.applying = false;
    if (!made) return;
    const added = this.d.host() === h ? newTexture(before, h.companion) : null;
    if (added) this.d.choose(added.id);
    this.close();
  }

  close(): void {
    this.dispose();
    this.done();
  }

  dispose(): void {
    this.asked++;
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
    this.showPicture(null, []);
    this.element.remove();
  }

  // ---------------------------------------------------------------- the fields

  private row(label: string, tip: string, content: HTMLElement): HTMLElement {
    const r = el('label', 'sh-field');
    r.title = tip;
    r.append(el('span', 'sh-label', label), content);
    return r;
  }

  protected text(key: string, label: string, tip: string, get: () => string, set: (v: string) => void, lines = 1): HTMLElement {
    const i = lines > 1 ? el('textarea') : el('input');
    if (i instanceof HTMLInputElement) i.type = 'text';
    else i.rows = lines;
    i.value = get();
    i.dataset.key = key;
    i.setAttribute('aria-label', label);
    i.addEventListener('input', () => {
      set(i.value);
      this.changed();
    });
    return this.row(label, tip, i);
  }

  private typed(key: string, label: string, tip: string, unit: string, shown: string, hint: string, take: (text: string) => boolean): HTMLElement {
    const box = el('span', 'num');
    const i = el('input');
    i.type = 'text';
    i.value = shown;
    i.placeholder = hint;
    i.dataset.key = key;
    i.setAttribute('aria-label', label);
    i.classList.toggle('bad', this.bad.has(key));
    i.addEventListener('input', () => {
      const good = take(i.value);
      i.classList.toggle('bad', !good);
      i.setAttribute('aria-invalid', String(!good));
      if (good) this.bad.delete(key);
      else this.bad.add(key);
      this.changed();
    });
    box.append(i, el('span', 'unit', unit));
    return this.row(label, tip, box);
  }

  /** A number from `lo` to `hi`. With `none`, an empty field means none, shown by that word. */
  protected number(key: string, label: string, tip: string, unit: string, get: () => number | null, set: (v: number | null) => void, lo: number, hi: number, none?: string): HTMLElement {
    const now = get();
    return this.typed(key, label, tip, unit, now === null ? '' : plain(now), none ?? '', (text) => {
      if (none !== undefined && text.trim() === '') return set(null), true;
      const v = text.trim() === '' ? NaN : Number(text.replace(',', '.').replace(/[%°]\s*$/, ''));
      if (!(v >= lo && v <= hi)) return false;
      set(v);
      return true;
    });
  }

  /** A length in the unit shown, kept in feet. */
  protected length(key: string, label: string, tip: string, get: () => number | null, set: (ft: number | null) => void, lo: number, hi: number, none?: string): HTMLElement {
    const u = this.d.units(), now = get();
    const shown = (ft: number): string => plain(toDisplay(ft, u));
    return this.typed(key, label, tip, u, now === null ? '' : shown(now), none ?? '', (text) => {
      if (none !== undefined && text.trim() === '') return set(null), true;
      const ft = parseLength(text.replace(',', '.'), u);
      if (ft === null || ft < lo || ft > hi) return false;
      // What the field already says isn't taken again: it is rounded, and the length kept isn't.
      const was = get();
      if (was === null || shown(was) !== shown(ft)) set(ft);
      return true;
    });
  }

  /** A menu. A choice that adds or takes away fields passes `shape`. */
  protected select(key: string, label: string, tip: string, options: readonly (readonly [string, string])[], value: string, set: (v: string) => void, shape = false): HTMLElement {
    const s = el('select');
    s.dataset.key = key;
    s.setAttribute('aria-label', label);
    for (const [v, text] of options) {
      const o = el('option', '', text);
      o.value = v;
      s.append(o);
    }
    s.value = value;
    s.addEventListener('change', () => {
      set(s.value);
      if (shape) this.reshape();
      else this.changed();
    });
    return this.row(label, tip, s);
  }

  protected check(key: string, label: string, tip: string, on: boolean, set: (v: boolean) => void): HTMLElement {
    const r = el('label', 'sh-check');
    r.title = tip;
    const i = el('input');
    i.type = 'checkbox';
    i.checked = on;
    i.dataset.key = key;
    i.addEventListener('change', () => {
      set(i.checked);
      this.changed();
    });
    r.append(i, el('span', '', label));
    return r;
  }

  protected grid(...fields: HTMLElement[]): HTMLElement {
    const g = el('div', 'sh-grid');
    g.append(...fields);
    return g;
  }
}
