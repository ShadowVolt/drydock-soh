// SPDX-License-Identifier: MIT
// A finished picture as a trim sheet (Edit Strips, Use as Trim Sheet): on the UV editor's own picture, at the place and zoom it
// has there, its strips as lines one drags and its pieces as boxes, their names typed on it. Each act is one undo step
// (setTrimBands); the picture is never changed and no face moves. Where a texture has no strips yet, those Drydock found on it,
// or its proposal, show dashed until they are taken or cleared. After an edge was moved, the faces laid on that strip
// before can be fitted to it again. The picture under it, the zoom and the pan are the editor's (uv-editor.ts), and so is where
// `bar` and `say` stand: the two rows over the pane.
//
// Prior art: Zen UV's trims drawn over the texture and Propgon UV Trim's reading of them from the UVs that are there;
// guides and slices in image editors.
import * as api from '@drydock-soh/core/api';
import type { Binding } from '../../../shared/keys';
import { ctrlHeld } from '../../../shared/keys';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import type { DocumentHost } from '../../document';
import { grouped } from '../../status-budget';
import { bandsOf } from '../use-faces';
import { panRoles } from '../uv-pan';
import type { UvScreen } from '../uv-pick';
import { button, el, plain, type SheetsDeps } from './form';
import { bandsIn, markedStrips, shownNames, trashButton, trimInfo, typedName, wasMapped } from './strips';
import { trimOf } from './trim-editor';
import { dragged, drawn, holdAt, type Hold, type PxBox, type Region, type Size } from './trim-lines';

export interface TrimPictureDeps extends SheetsDeps {
  /** What Drydock found on the texture, while its notes have no strips; null where it is no trim sheet, or not known yet. */
  found(): api.TrimUse | null;
  keymap(): readonly Binding[];
  emulate(): boolean;
  /** Whether a key press is the view's Delete, as the keymap has it. */
  deletes(e: KeyboardEvent): boolean;
  /** Whether a left drag slides the picture now: Space is held, or the Pan button is on. */
  hand(): boolean;
  /** Puts the whole picture back at its place. */
  refit(): void;
  /** Its strips, or the one in hand, are others. */
  changed(): void;
  /** Ends Edit Strips. */
  close(): void;
}

type Bands = api.TrimBandsInput;
/** How near an edge takes hold of it, in pixels of the screen. */
const NEAR = 5;
/** How far the hand goes before a press is a drag, in pixels of the screen. */
const SLOP = 3;
const NEW = 'new';

/** The strips shown dashed until they are taken, and what is said of them. */
interface Proposal extends Pick<api.TrimProposal, 'from' | 'used' | 'across' | 'tiled'> {
  readonly bands: Bands;
}
/** The strips found from the faces, which the pane shows already, as a proposal. */
function proposalOf(u: api.TrimUse): Proposal {
  const used = u.places.reduce((n, p) => n + p.faces, 0);
  return { from: 'faces', bands: bandsOf(u), used, across: Math.max(0, u.faces - used), tiled: 0 };
}

/** The strips and pieces of `b` as the hand takes hold of them. */
export function regionsOf(b: Bands): Region[] {
  return [
    ...b.bands.map((x): Region => ({ id: x.id ?? NEW, piece: false, box: [0, x.top, b.size[0], x.bottom - x.top] })),
    ...(b.boxes ?? []).map((x): Region => ({ id: x.id ?? NEW, piece: true, box: x.rect })),
  ];
}
/** `b` with the regions that `boxes` names where it says. */
export function movedTo(b: Bands, boxes: ReadonlyMap<string, PxBox>): Bands {
  const at = (id: string | undefined): PxBox | undefined => boxes.get(id ?? NEW);
  return {
    ...b,
    bands: b.bands.map((x) => ((r) => (r ? { ...x, top: r[1], bottom: r[1] + r[3] } : x))(at(x.id))),
    ...(b.boxes ? { boxes: b.boxes.map((x) => ((r) => (r ? { ...x, rect: [r[0], r[1], r[2], r[3]] as const } : x))(at(x.id))) } : {}),
  };
}
/** What the strips and pieces of `b` are called, as the pane's rows call them. */
const namesOf = (b: Bands): ReadonlyMap<string, string> => shownNames(markedStrips(b, NEW));
const nameOf = (b: Bands, id: string): string => namesOf(b).get(id) ?? '';

function nameInList(h: Pick<DocumentHost, 'design' | 'companion'>, id: string): string {
  try {
    return api.surfaceOf(h.design, h.companion).textures.find((x) => x.id === id)?.name ?? '';
  } catch (err) {
    noAnswer('the texture list', err);
    return '';
  }
}

/** Why texture `id` can't be made a trim sheet by hand, or null when it can. */
export function whyNoTrim(h: Pick<DocumentHost, 'design' | 'companion'>, id: string | null): string | null {
  const t = TEXT.surface.sheets.picture;
  if (id === null) return t.pickTexture;
  let tex: api.SurfaceTexture | undefined;
  try {
    tex = api.surfaceOf(h.design, h.companion).textures.find((x) => x.id === id);
  } catch (err) {
    noAnswer('the texture list', err);
  }
  if (!tex) return t.pickTexture;
  if (trimOf(h.companion, id)) return t.drawnSheet;
  if (tex.place?.rect) return t.shared;
  return 'slot' in tex.source && tex.source.slot === 1 && !h.design.palette[1]?.image ? t.noPicture : null;
}

export class TrimPicture {
  /** Lies on the pane's picture: the lines, the boxes and their names. */
  readonly element = el('div', 'trim-picture');
  /** For the pane's first row: Strip, Piece, Scale, Fit and Done. */
  readonly bar = el('div', 'tp-bar');
  /** For its second: what to do next, with its buttons. */
  readonly say = el('div', 'tp-say');
  private readonly marks = el('div', 'tp-marks');
  private readonly tools: Record<'strip' | 'piece', HTMLButtonElement>;
  private readonly scale: HTMLInputElement;
  private readonly host: DocumentHost;
  private tool: 'strip' | 'piece' = 'strip';
  private inHand: string | null = null;
  /** What is asked for and not made yet: shown meanwhile, and nothing else is taken up. */
  private asked: Bands | null = null;
  private proposal: Proposal | null = null;
  private proposed = false;
  /** The strips were first made here, and no face was laid by one: moving an edge then is still the setting up. */
  private readonly fresh: boolean;
  /** The box each strip had before its edge was moved, while faces lie on it as they did. */
  private readonly was = new Map<string, PxBox>();
  private drag: { readonly from: readonly [number, number]; readonly px: readonly [number, number]; readonly hold: Hold | null; moved: boolean; box: PxBox | null; boxes: ReadonlyMap<string, PxBox> | null } | null = null;
  /** The name to type next: a new strip's, once it is there. */
  private nameNew: ReadonlySet<string> | null = null;
  private disposed = false;

  /** Its name in the list, for a texture the design's notes don't have yet. */
  private readonly listed: string;

  /**
   * `screen`: the pane's canvas, which has the picture and says where a UV is on it; `area`: the pane under its rows, whose pixels
   * those are.
   */
  constructor(private readonly d: TrimPictureDeps, readonly texture: string, private readonly screen: Pick<UvScreen, 'toPx' | 'toUv'>, private readonly area: HTMLElement) {
    const t = TEXT.surface.sheets.picture;
    this.host = d.host();
    this.listed = nameInList(this.host, texture);
    this.fresh = this.stored === null;
    const tool = (id: 'strip' | 'piece'): HTMLButtonElement => {
      const b = button(t.tools[id], t.toolTips[id], () => {
        this.tool = id;
        this.draw();
      });
      b.dataset.tool = id;
      return b;
    };
    this.tools = { strip: tool('strip'), piece: tool('piece') };
    const seg = el('div', 'tp-tools');
    seg.setAttribute('role', 'group');
    seg.append(this.tools.strip, this.tools.piece);
    this.scale = el('input', 'tp-scale');
    this.scale.type = 'text';
    this.scale.placeholder = t.unknownScale;
    this.scale.setAttribute('aria-label', t.scale);
    this.scale.addEventListener('change', () => void this.setScale());
    this.scale.addEventListener('keydown', (e) => e.stopPropagation());
    const scale = el('label', 'tp-scale-field');
    scale.title = t.scaleTip;
    scale.append(el('span', '', t.scale), this.scale, el('span', '', TEXT.surface.sheets.trim.pxFt));
    this.bar.append(seg, scale, button(t.fit, t.fitTip, () => d.refit()), button(t.done, t.doneTip, () => d.close()));
    this.element.tabIndex = 0;
    this.element.setAttribute('role', 'group');
    this.element.append(this.marks);
    this.listen();
    this.refresh();
  }

  /** On the pane now, with the keys. */
  start(): void {
    this.area.append(this.element);
    this.place();
    this.element.focus({ preventScroll: true });
    if (this.stored === null) void this.propose();
  }

  dispose(): void {
    this.disposed = true;
    for (const e of [this.element, this.bar, this.say]) e.remove();
  }

  // ---------------------------------------------------------------- what is there

  private get stored(): api.TrimBands | null {
    return this.d.host().companion.surface?.textures.find((x) => x.id === this.texture)?.trim ?? null;
  }

  /** The picture's size in px: the strips' own count, else the picture's. */
  private get size(): Size | null {
    const s = this.asked ?? this.stored ?? this.proposal?.bands ?? this.d.found();
    if (s) return s.size;
    const p = this.d.picture?.(this.texture);
    return p ? (p.rect ? [p.rect[2], p.rect[3]] : p.size) : null;
  }

  /** The strips as they stand, or none yet; null until the picture's size is known. */
  private get now(): Bands | null {
    if (this.asked) return this.asked;
    const kept = bandsIn(this.d.host(), this.texture);
    if (kept) return kept;
    const size = this.size;
    return size && { size, bands: [] };
  }

  /** The strips and pieces on show, proposed ones too, for the pane's rows. */
  get places(): { readonly id: string; readonly kind: 'strip' | 'piece'; readonly rect: PxBox }[] {
    const b = this.proposal?.bands ?? this.now;
    return b ? regionsOf(b).map((r) => ({ id: r.id, kind: r.piece ? 'piece' : 'strip', rect: r.box })) : [];
  }
  /** The strip or piece in hand. */
  get picked(): string | null {
    return this.inHand;
  }
  nameOf(id: string): string {
    const b = this.proposal?.bands ?? this.now;
    return b ? nameOf(b, id) : '';
  }
  /** Takes strip `id` in hand, as a press on it does. A proposed one can't be. */
  take(id: string): void {
    if (this.proposal || this.asked || id === this.inHand) return;
    this.inHand = id;
    this.draw();
    this.d.changed();
  }
  /** Puts the cursor in strip `id`'s name. */
  typeName(id: string): void {
    this.take(id);
    const box = this.marks.querySelector<HTMLInputElement>(`[data-name="${id}"]`);
    box?.focus({ preventScroll: true });
    box?.select();
  }

  /** The design took a step, or the picture came: what is on show follows. */
  refresh(): void {
    if (this.disposed) return;
    const t = TEXT.surface.sheets.picture;
    const h = this.d.host();
    const tex = h.companion.surface?.textures.find((x) => x.id === this.texture);
    // A texture that was never listed has no notes until its strips are set.
    const gone = h !== this.host || (!tex && whyNoTrim(h, this.texture) !== null);
    if (gone) {
      if (h === this.host) this.d.status(TEXT.surface.sheets.gone, 'note');
      return this.d.close();
    }
    if (this.stored) this.proposal = null;
    this.element.setAttribute('aria-label', t.title(tex?.name ?? this.listed));
    const now = this.now;
    const ids = new Set(now ? regionsOf(now).map((r) => r.id) : []);
    if (this.inHand !== null && !ids.has(this.inHand)) this.inHand = null;
    const px = (this.stored ?? this.proposal?.bands)?.pxPerFt ?? null;
    if (document.activeElement !== this.scale) this.scale.value = px === null ? '' : plain(px, 2);
    this.scale.disabled = !this.stored;
    if (this.nameNew && this.stored && !this.asked) {
      const made = [...ids].find((id) => !this.nameNew!.has(id));
      this.nameNew = null;
      if (made !== undefined) {
        this.inHand = made;
        this.draw();
        this.typeName(made);
        return this.d.changed();
      }
    }
    this.draw();
    this.d.changed();
  }

  /** What the pane found is what is proposed. Where it found no trim sheet, core looks again, at the picture's colors too. */
  private async propose(): Promise<void> {
    const h = this.host;
    const found = this.d.found();
    if (found) {
      this.proposal = proposalOf(found);
      this.proposed = true;
      return this.refresh();
    }
    try {
      const placed = h.companion.surface?.textures.find((x) => x.id === this.texture)?.place != null;
      const got = api.proposeTrim(h.design, h.companion, this.texture, placed ? {} : { sources: await this.d.sources() });
      if (this.disposed || this.d.host() !== h || this.stored !== null) return;
      if (got.bands.bands.length + (got.bands.boxes?.length ?? 0) > 0) this.proposal = got;
    } catch (err) {
      noAnswer('the strips of a picture', err);
    }
    this.proposed = true;
    if (!this.disposed) this.refresh();
  }

  // ---------------------------------------------------------------- the acts, a step each

  /** Sets the strips to `to` as one step named `label`. The page shows them at once. */
  private async act(label: string, to: Bands): Promise<boolean> {
    // With its last strip gone it is a plain texture again.
    const none = to.bands.length + (to.boxes?.length ?? 0) === 0;
    if (this.asked) return false;
    this.asked = to;
    this.proposal = null;
    this.draw();
    let ok = false;
    try {
      ok = await this.d.commit(label, [api.setTrimBands(this.texture, none ? null : to)], this.host);
    } finally {
      this.asked = null;
      if (!ok) this.nameNew = null;
      this.refresh();
    }
    return ok;
  }

  private useProposal(): void {
    const p = this.proposal;
    // The button goes with the proposal: the keys stay with the picture.
    this.element.focus({ preventScroll: true });
    if (p) void this.act(TEXT.surface.sheets.picture.steps.use, p.bands);
  }

  /** A strip or piece drawn at `box`; its name is typed next. */
  private add(box: PxBox, piece: boolean): void {
    const now = this.now;
    if (!now) return;
    const t = TEXT.surface.sheets.picture;
    const names = new Set([...now.bands, ...(now.boxes ?? [])].map((x) => x.name));
    let n = 1;
    while (names.has(piece ? t.pieceName(n) : t.stripName(n))) n++;
    this.nameNew = new Set(regionsOf(now).map((r) => r.id));
    this.inHand = NEW;
    const to: Bands = piece
      ? { ...now, boxes: [...(now.boxes ?? []), { name: t.pieceName(n), rect: [box[0], box[1], box[2], box[3]] }] }
      : { ...now, bands: [...now.bands, { name: t.stripName(n), top: box[1], bottom: box[1] + box[3] }].sort((a, b) => a.top - b.top) };
    void this.act(piece ? t.steps.addPiece : t.steps.addStrip, to);
  }

  private async move(boxes: ReadonlyMap<string, PxBox>): Promise<void> {
    const now = this.now;
    if (!now || !boxes.size) return;
    const before = new Map(regionsOf(now).map((r) => [r.id, r.box]));
    const id = [...boxes.keys()][0]!;
    if (!(await this.act(TEXT.surface.sheets.picture.steps.move(nameOf(now, id)), movedTo(now, boxes)))) return;
    if (!this.fresh || wasMapped(this.host, this.texture)) for (const k of boxes.keys()) if (!this.was.has(k)) this.was.set(k, before.get(k)!);
    this.refresh();
  }

  private rename(id: string, name: string): void {
    const now = this.now;
    const to = name.trim();
    const was = now && markedStrips(now).find((x) => x.id === id)?.name;
    // One that is only numbered is called by its place, so another number names nothing.
    if (!now || to === '' || typedName(to) === typedName(was ?? '')) return this.draw();
    const named = <T extends { readonly id?: string; readonly name: string }>(x: T): T => (x.id === id ? { ...x, name: to } : x);
    const next: Bands = { ...now, bands: now.bands.map(named), ...(now.boxes ? { boxes: now.boxes.map(named) } : {}) };
    void this.act(TEXT.surface.sheets.picture.steps.rename(nameOf(next, id)), next);
  }

  private remove(id: string): void {
    const now = this.now;
    if (!now) return;
    this.element.focus({ preventScroll: true });
    const { boxes, ...rest } = now;
    const left = boxes?.filter((x) => x.id !== id) ?? [];
    void this.act(TEXT.surface.sheets.picture.steps.remove(nameOf(now, id)), { ...rest, bands: now.bands.filter((x) => x.id !== id), ...(left.length ? { boxes: left } : {}) });
  }

  private async setScale(): Promise<void> {
    const now = this.now;
    const text = this.scale.value.trim().replace(',', '.');
    const v = text === '' ? null : Number(text);
    if (!now || !this.stored) return;
    if (v !== null && !(v > 0 && v <= 4096)) {
      this.d.status(TEXT.surface.sheets.picture.badScale, 'note');
      this.scale.value = this.stored.pxPerFt === undefined ? '' : plain(this.stored.pxPerFt, 2);
      return;
    }
    if (v === (this.stored.pxPerFt ?? null)) return;
    await this.act(TEXT.surface.sheets.picture.steps.scale, { ...now, pxPerFt: v });
  }

  /** The strips whose edges were moved, are still elsewhere than their faces were laid for, and have faces. */
  private get loose(): { readonly id: string; readonly name: string; readonly faces: number; readonly was: PxBox }[] {
    const now = this.now;
    if (!now || !this.was.size) return [];
    const at = new Map(regionsOf(now).map((r) => [r.id, r.box]));
    const info = trimInfo(this.d.host(), this.texture);
    return [...this.was].flatMap(([id, was]) => {
      const box = at.get(id), faces = info?.strips.find((s) => s.id === id)?.faces ?? 0;
      return box && faces && box.some((v, i) => v !== was[i]) ? [{ id, name: nameOf(now, id), faces, was }] : [];
    });
  }

  private async fitAgain(): Promise<void> {
    const loose = this.loose;
    if (!loose.length || this.asked) return;
    this.element.focus({ preventScroll: true });
    const edits = loose.map((x) => api.refitStrip(this.texture, x.id, { was: [x.was[0], x.was[1], x.was[2], x.was[3]] }));
    if (await this.d.commit(TEXT.surface.sheets.picture.steps.fit, edits, this.host)) for (const x of loose) this.was.delete(x.id);
    this.refresh();
  }

  // ---------------------------------------------------------------- the hand

  private at(e: { readonly clientX: number; readonly clientY: number }): { screen: [number, number]; px: [number, number] } {
    const b = this.area.getBoundingClientRect();
    const screen: [number, number] = [e.clientX - b.left, e.clientY - b.top];
    const [u, v] = this.screen.toUv(screen);
    const [w, h] = this.size ?? [1, 1];
    return { screen, px: [u * w, (1 - v) * h] };
  }

  /** Px of the screen a px of the picture takes. */
  private get zoom(): number {
    return Math.max(1e-6, (this.screen.toPx([0, 0])[1] - this.screen.toPx([0, 1])[1]) / (this.size?.[1] ?? 1));
  }

  /** What a press at `px` takes hold of with the tool in hand: with Piece, a strip is only what a new piece is drawn on. */
  private holdOf(all: readonly Region[], px: readonly [number, number]): Hold | null {
    const of = this.tool === 'piece' ? all.filter((r) => r.piece) : all;
    return holdAt(of, px, NEAR / this.zoom);
  }

  /** The presses that draw and drag. Those that slide the picture, and the wheel, go on to the pane under this. */
  private listen(): void {
    const { element } = this;
    element.addEventListener('pointerdown', (e) => {
      if ((e.target as HTMLElement | null)?.closest?.('input, button')) return e.stopPropagation();
      const r = panRoles({ button: e.button, shift: e.shiftKey, ctrl: ctrlHeld(e), alt: e.altKey }, { space: this.d.hand(), tool: false, keymap: this.d.keymap(), emulate: this.d.emulate() });
      if (r.drag !== null) return;
      e.stopPropagation();
      const { screen, px } = this.at(e);
      const now = this.now;
      if (r.click !== 'select' || !now || this.asked) return;
      e.preventDefault();
      element.focus({ preventScroll: true });
      element.setPointerCapture?.(e.pointerId);
      const hold = this.holdOf(regionsOf(now), px);
      this.drag = { from: screen, px, hold, moved: false, box: null, boxes: null };
      this.inHand = hold?.id ?? null;
      this.draw();
      this.d.changed();
    });
    element.addEventListener('pointermove', (e) => {
      const { screen, px } = this.at(e);
      const g = this.drag;
      if (!g) return this.hover(px);
      e.stopPropagation();
      if (!g.moved && Math.hypot(screen[0] - g.from[0], screen[1] - g.from[1]) < SLOP) return;
      g.moved = true;
      const now = this.now;
      if (!now) return;
      const all = regionsOf(now);
      // Where nothing can be made or moved to, the last place that could be stays.
      if (g.hold) g.boxes = dragged(all, g.hold, [px[0] - g.px[0], px[1] - g.px[1]], now.size) ?? g.boxes;
      else g.box = drawn(all, g.px, px, this.tool === 'piece', now.size, NEAR / this.zoom) ?? g.box;
      this.draw();
    });
    element.addEventListener('pointerup', (e) => {
      if (this.drag) e.stopPropagation();
      this.end(true);
    });
    element.addEventListener('pointercancel', () => this.end(false));
    element.addEventListener('keydown', (e) => {
      if ((e.target as HTMLElement | null)?.closest?.('input') || !this.key(e)) return;
      e.preventDefault();
      e.stopPropagation();
    });
  }

  /** A drag let go, kept or not. */
  private end(keep: boolean): void {
    const g = this.drag;
    this.drag = null;
    if (!g) return;
    if (keep && g.boxes?.size) void this.move(g.boxes);
    else if (keep && g.box) this.add(g.box, this.tool === 'piece');
    else this.draw();
  }

  /** A key press while it has the keys, or the pointer is over the pane; true when it is its own. */
  key(e: KeyboardEvent): boolean {
    if (e.code === 'Escape') {
      if (this.drag) this.end(false);
      // The Pan button goes off first, as it does without this.
      else if (this.d.hand()) return false;
      else this.d.close();
    } else if (e.code === 'Home') this.d.refit();
    else if (this.d.deletes(e)) {
      if (this.inHand !== null && !this.asked) this.remove(this.inHand);
    } else return false;
    return true;
  }

  /** The pointer's shape says what a press would do. */
  private hover(px: readonly [number, number]): void {
    const now = this.now;
    const h = now && this.holdOf(regionsOf(now), px);
    this.element.style.cursor = this.d.hand() ? '' : !h ? 'crosshair' : h.x && h.y ? (h.x === h.y ? 'nwse-resize' : 'nesw-resize') : h.y ? 'ns-resize' : h.x ? 'ew-resize' : 'move';
  }

  // ---------------------------------------------------------------- what lies on the picture

  /** The pane was zoomed, moved or resized: the lines lie on the picture again. */
  place(): void {
    const [x0, y0] = this.screen.toPx([0, 1]), [x1, y1] = this.screen.toPx([1, 0]);
    Object.assign(this.marks.style, { left: `${x0}px`, top: `${y0}px`, width: `${x1 - x0}px`, height: `${y1 - y0}px` });
  }

  private draw(): void {
    if (this.disposed) return;
    const t = TEXT.surface.sheets.picture;
    for (const [id, b] of Object.entries(this.tools)) {
      b.classList.toggle('on', id === this.tool);
      b.setAttribute('aria-pressed', String(id === this.tool));
    }
    this.place();
    this.sayWhat();
    const size = this.size;
    if (!size) return this.marks.replaceChildren();
    const lay = (e: HTMLElement, b: PxBox): HTMLElement => {
      Object.assign(e.style, { left: `${(100 * b[0]) / size[0]}%`, top: `${(100 * b[1]) / size[1]}%`, width: `${(100 * b[2]) / size[0]}%`, height: `${(100 * b[3]) / size[1]}%` });
      return e;
    };
    const p = this.proposal;
    if (p) {
      const names = namesOf(p.bands);
      return this.marks.replaceChildren(...regionsOf(p.bands).map((r) => {
        const e = lay(el('div', r.piece ? 'tp-mark piece dashed' : 'tp-mark dashed'), r.box);
        e.append(el('span', 'tp-name', names.get(r.id) ?? ''));
        return e;
      }));
    }
    const base = this.now;
    if (!base) return this.marks.replaceChildren();
    const now = this.drag?.boxes ? movedTo(base, this.drag.boxes) : base;
    // A name being typed keeps its box, and what is in it.
    const typing = document.activeElement as HTMLInputElement | null;
    const held = typing?.dataset?.name !== undefined && this.marks.contains(typing) ? typing : null;
    const names = namesOf(now);
    const out = regionsOf(now).map((r) => {
      const on = r.id === this.inHand;
      const e = lay(el('div', `tp-mark${r.piece ? ' piece' : ''}${on ? ' on' : ''}`), r.box);
      e.dataset.region = r.id;
      const head = el('div', 'tp-head');
      head.append(held?.dataset.name === r.id ? held : this.nameBox(r.id, names.get(r.id) ?? ''));
      if (on) head.append(trashButton(t.remove, () => this.remove(r.id)));
      e.append(head);
      return e;
    });
    if (this.drag?.box) out.push(lay(el('div', `tp-mark new${this.tool === 'piece' ? ' piece' : ''}`), this.drag.box));
    this.marks.replaceChildren(...out);
    if (held && document.activeElement !== held) held.focus({ preventScroll: true });
  }

  private nameBox(id: string, name: string): HTMLInputElement {
    const i = el('input', 'tp-name');
    i.type = 'text';
    i.value = name;
    i.size = Math.max(4, name.length);
    i.dataset.name = id;
    i.setAttribute('aria-label', TEXT.surface.sheets.trim.stripNameLabel);
    i.addEventListener('focus', () => {
      if (this.inHand === id) return;
      this.inHand = id;
      this.draw();
      this.d.changed();
    });
    i.addEventListener('keydown', (e) => {
      e.stopPropagation();
      const done = e.code === 'Enter' || e.code === 'NumpadEnter';
      if (!done && e.code !== 'Escape') return;
      if (!done) i.value = name;
      this.element.focus({ preventScroll: true });
    });
    i.addEventListener('input', () => (i.size = Math.max(4, i.value.length)));
    i.addEventListener('change', () => this.rename(id, i.value));
    return i;
  }

  /** The line over the pane: the proposal, the faces a moved edge left behind, or how to begin. */
  private sayWhat(): void {
    const t = TEXT.surface.sheets.picture;
    // Where the row is too short for it, the tip has all of it.
    const line = (text: string): HTMLElement => Object.assign(el('span', '', text), { title: text });
    const p = this.proposal, now = this.now;
    if (p) {
      const strips = p.bands.bands.length, pieces = p.bands.boxes?.length ?? 0;
      const from = p.from === 'faces' ? t.fromFaces(strips, pieces, grouped(p.used), p.used) : t.fromPicture(strips, pieces);
      const rest = p.from === 'faces' && p.across + p.tiled > 0 ? ` ${t.leftOut(grouped(p.across + p.tiled), p.across + p.tiled)}` : '';
      return this.say.replaceChildren(line(from + rest), button(t.use, t.useTip, () => this.useProposal()), button(t.clear, t.clearTip, () => {
        this.proposal = null;
        this.element.focus({ preventScroll: true });
        this.refresh();
      }));
    }
    const loose = this.loose;
    if (loose.length) {
      const n = loose.reduce((a, x) => a + x.faces, 0);
      return this.say.replaceChildren(line(t.loose(grouped(n), n, loose.map((x) => x.name))), button(t.fitAgain, t.fitAgainTip, () => void this.fitAgain()));
    }
    const none = !now || regionsOf(now).length === 0;
    this.say.replaceChildren(line(none && !this.proposed && this.fresh ? t.looking : this.tool === 'piece' ? t.pieceHint : t.stripHint));
  }
}
