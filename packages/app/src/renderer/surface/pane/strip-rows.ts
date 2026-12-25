// SPDX-License-Identifier: MIT
// The rows beside the picture, one a strip and one for all pieces. In looking each says what its strip is used for; in editing
// each has Map, with the ways to lay over the rows and Map to Best Strips under them; in Edit Strips they are the names. The row
// of pieces opens as a grid of their pictures, to choose the one that faces are laid on.
//
// Prior art: Zen UV's list of trims, whose rows light the trim on the picture.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { grouped } from '../../status-budget';
import { formatLength } from '../../units';
import type { Looked, OpenTexture } from '../open-texture';
import { button, el, type SheetsDeps } from '../sheets/form';
import { bestLines, bestNow, LAYS, leftOver, mapBest, mapFaces, mapping, pickRun, placesOf, renameStrip, showPiece, shownNames, stripsIn, stripsOn, TAPERS, ticked, tryAnother, turnTick, whyNoRun, type Lay, type StripOn, type Taper } from '../sheets/strips';
import { acrossWords, areaWords, givenName, holdsWords, kindWords, laidWord, roomWords } from '../use-words';
import type { Stage } from '../uv-editor';
import { BAR_PX, FOOT_PX, PIECES, rowRoom, TOP_PX, type PaneRow, type RowRoom, type StripLayout } from './strip-layout';

/** What the rows show. */
export interface RowsShown {
  readonly texture: string;
  readonly stage: Stage;
  readonly layout: StripLayout;
  readonly rows: readonly PaneRow[];
  /** The picture's size, that the rows' places are counted in. */
  readonly size: readonly [number, number];
  /** Null until the first answer: the rows of strips in the notes stand with their names alone. */
  readonly use: api.TrimUse | null;
  /** The strips and pieces that hold picked faces. */
  readonly used: ReadonlySet<string>;
}

/** Edit Strips, as the rows need it. */
export interface StripEdits {
  /** The strip or piece in hand. */
  readonly picked: string | null;
  nameOf(id: string): string;
  /** Takes strip `id` in hand. */
  take(id: string): void;
  /** Puts the cursor in its name on the picture. */
  typeName(id: string): void;
}

export interface RowsDeps {
  /** Its Map buttons lay the faces `sheets.faces()` gives. */
  readonly sheets: SheetsDeps;
  readonly open: OpenTexture;
  /** The pointer is over a row, or left it (null). */
  point(l: Looked | null): void;
  /** The rows were scrolled: the shapes follow. */
  scrolled(): void;
  /** What stands under the rows, or the grid in their place, is another: the pane is laid out again. */
  changed(): void;
  /** Edit Strips, while it is on. */
  strips(): StripEdits | null;
}

/** What the pieces of an answer have together. */
interface Pieces {
  readonly islands: readonly number[];
  readonly parts: number;
  /** All of them as if they were one place. */
  readonly sum: api.PlaceUse | null;
}
const piecesOf = new WeakMap<api.TrimUse, Pieces>();
function pieces(u: api.TrimUse): Pieces {
  const had = piecesOf.get(u);
  if (had) return had;
  const on = new Set(u.places.flatMap((p, i) => (p.kind === 'piece' ? [i] : [])));
  const islands = new Set<number>();
  const parts = new Set<number>();
  for (let o = 0; o < u.faceRows.length; o += 4) if (on.has(u.faceRows[o]!)) islands.add(u.faceRows[o + 1]!);
  for (let o = 0; o < u.storedRows.length; o += 4) if (on.has(u.faceRows[u.storedRows[o + 3]! * 4]!)) parts.add(u.storedRows[o]!);
  const all = u.places.filter((p) => p.kind === 'piece');
  const area = all.reduce((n, p) => n + p.area, 0);
  const share = (of: (p: api.PlaceUse) => number): number => (area > 0 ? all.reduce((n, p) => n + of(p) * p.area, 0) / area : 0);
  const sum: api.PlaceUse | null = all.length
    ? { ...all[0]!, faces: all.reduce((n, p) => n + p.faces, 0), parts: parts.size, area, laid: { trueSize: share((p) => p.laid.trueSize), even: share((p) => p.laid.even), stretched: share((p) => p.laid.stretched) } }
    : null;
  const got = { islands: [...islands].sort((a, b) => a - b), parts: parts.size, sum };
  piecesOf.set(u, got);
  return got;
}

/** What strip or piece `id` is called: the name it was given, else its number in the order of the picture. */
export const placeLabel = (u: api.TrimUse, id: string): string => shownNames(u.places).get(id) ?? '';

/** What pointing at a row looks at: its strip, or every laying of the pieces. Null for pieces no answer tells of yet. */
export function lookOf(row: string, u: api.TrimUse | null): Looked | null {
  if (row !== PIECES) return { place: row };
  const islands = u ? pieces(u).islands : [];
  return islands.length ? { place: null, islands } : null;
}

/** The words of a row while one looks. */
interface RowWords {
  /** What it is called, for the tip. */
  readonly label: string;
  readonly first: string;
  readonly second: string;
  readonly area: string;
  readonly laid: string;
  readonly across: string;
}
/** A name that somebody typed takes no more room than this from the other columns. */
const LONGEST_PX = 160;

let pen: CanvasRenderingContext2D | null | undefined;
/** How wide `text` is in the font of `of`, in CSS px; about that where a page can't draw. */
function widthOf(text: string, of: HTMLElement): number {
  pen ??= document.createElement('canvas').getContext('2d');
  if (!pen) return text.length * 7;
  const f = getComputedStyle(of);
  pen.font = `${f.fontWeight} ${f.fontSize} ${f.fontFamily}`;
  return Math.ceil(pen.measureText(text).width);
}

/** What a turn of the wheel counts as where it is told in lines, not in px. */
const LINE_PX = 22;
/** Heights of what may stand under the rows while faces are laid, on top of FOOT_PX.editing: a line of buttons more, the check box, a line of words. */
const MORE_BUTTONS_PX = 24;
const CHECK_PX = 20;
const WORDS_PX = 16;

export class StripRows {
  readonly element = el('div', 'strip-list');
  private readonly head = el('div', 'strip-head');
  /** The rows, cut off at the pane's edges when they scroll. */
  private readonly body = el('div', 'strip-body');
  private readonly foot = el('div', 'strip-foot');
  private now: RowsShown | null = null;
  private readonly els = new Map<string, HTMLElement>();
  /** While one looks: what each row says, and what there is room for. */
  private readonly words = new Map<string, RowWords>();
  private room: RowRoom | null = null;
  private at = 0;
  private open = false;
  private lit: ReadonlySet<string> = new Set();
  private held: ReadonlySet<string> = new Set();
  /** The name being typed, and its strip. */
  private typing: { readonly place: string; readonly box: HTMLInputElement } | null = null;
  /** The rows are being put in anew: a field taken out and put back isn't left by the user. */
  private drawing = false;

  constructor(private readonly d: RowsDeps) {
    this.element.append(this.head, this.body, this.foot);
    this.element.setAttribute('role', 'group');
    this.element.setAttribute('aria-label', TEXT.surface.pane.list);
    // The pane under it has the pointer for itself: what is pressed or turned here is the rows'.
    for (const type of ['pointerdown', 'pointerup', 'dblclick', 'contextmenu'] as const) this.element.addEventListener(type, (e) => e.stopPropagation());
    this.element.addEventListener('pointermove', (e) => {
      e.stopPropagation();
      // Between the rows nothing is looked at.
      if (e.target === this.element || e.target === this.body) d.point(null);
    });
    this.element.addEventListener('wheel', (e) => {
      e.stopPropagation();
      // The grid scrolls as a page does.
      if (this.open) return;
      e.preventDefault();
      this.scrollTo(this.at + (e.deltaMode === 1 ? e.deltaY * LINE_PX : e.deltaY));
    }, { passive: false });
  }

  /** The grid of pieces is open. */
  get choosing(): boolean {
    return this.open;
  }
  set choosing(on: boolean) {
    if (on === this.open) return;
    this.open = on;
    this.d.point(null);
    this.d.changed();
  }

  /** How far the rows are scrolled, in CSS px. */
  get scroll(): number {
    return this.at;
  }
  scrollTo(px: number): void {
    const to = Math.max(0, Math.min(px, this.now?.layout.scrollMost ?? 0));
    if (to === this.at) return;
    this.at = to;
    this.place();
    this.d.scrolled();
  }

  /** Scrolls strip or piece `id`'s row into sight, as Up and Down go on past it. */
  reveal(id: string): void {
    const { layout, rows } = this.now ?? {};
    const i = rows?.findIndex((r) => r.places.some((p) => p.id === id)) ?? -1;
    if (i < 0 || !layout || !layout.scrollMost) return;
    // Rows that scroll stand one right under another.
    const sight = rows!.length * layout.rowH - layout.scrollMost;
    const top = i * layout.rowH;
    this.scrollTo(Math.max(top + layout.rowH - sight, Math.min(this.at, top)));
  }

  /** What has to stay free under the rows of `texture`, for the layout. */
  footFor(stage: Stage, texture: string, wide: boolean): number {
    if (stage !== 'editing') return FOOT_PX.looking;
    const best = bestNow(this.d.sheets.host(), texture);
    const words = best ? bestLines(best).length * WORDS_PX + (leftOver(best) ? MORE_BUTTONS_PX : 0) : 0;
    return FOOT_PX.editing + (wide ? 0 : MORE_BUTTONS_PX) + CHECK_PX + words;
  }

  /** Draws them; null for none. */
  show(s: RowsShown | null): void {
    const was = this.now;
    this.now = s;
    this.element.hidden = s === null;
    if (!s) {
      this.typing = null;
      this.open = false;
      this.at = 0;
      this.els.clear();
      return this.fill([], [], []);
    }
    if (was?.texture !== s.texture) {
      this.at = 0;
      this.typing = null;
    }
    if (was?.texture !== s.texture || s.stage !== 'editing' || !s.rows.some((r) => r.id === PIECES)) this.open = false;
    this.at = Math.min(this.at, s.layout.scrollMost);
    const { layout } = s;
    Object.assign(this.element.style, { left: `${layout.listX}px`, width: `${layout.listW}px` });
    Object.assign(this.body.style, { top: `${TOP_PX}px`, bottom: `${layout.foot - FOOT_PX.looking}px` });
    this.element.classList.toggle('slim', layout.slim);
    this.element.dataset.stage = s.stage;
    this.els.clear();
    this.words.clear();
    if (s.stage === 'looking') {
      for (const r of s.rows) this.words.set(r.id, this.wordsOf(s, r));
      // The figures stand in digits of one width, as wide as a 0.
      const longest = (of: (w: RowWords) => string): number => Math.max(0, ...[...this.words.values()].map((w) => widthOf(of(w), this.element)));
      this.room = rowRoom(layout, { what: Math.min(LONGEST_PX, longest((w) => w.first)), area: Math.max(longest((w) => w.area.replace(/\d/g, '0')), widthOf(TEXT.surface.pane.heads.areaShort, this.element)) });
    }
    const rows = this.open ? [this.grid(s)] : s.rows.map((r) => this.row(s, r));
    this.fill(s.stage === 'editing' ? this.ways(s) : s.stage === 'looking' ? this.heads(s) : [], rows, s.stage === 'editing' ? this.under(s) : []);
    this.body.classList.toggle('choosing', this.open);
    this.place();
    this.mark(this.lit, this.held);
  }

  /** Lights the rows of the strips and pieces that are pointed at or kept lit. */
  mark(lit: ReadonlySet<string>, held: ReadonlySet<string>): void {
    this.lit = lit;
    this.held = held;
    for (const r of this.now?.rows ?? []) {
      const e = this.els.get(r.id);
      if (!e) continue;
      e.classList.toggle('lit', r.places.some((p) => lit.has(p.id)));
      if (this.now!.stage === 'looking') e.setAttribute('aria-pressed', String(r.places.some((p) => held.has(p.id))));
    }
  }

  /** Types strip `place`'s name in its row. */
  rename(place: string): void {
    const s = this.now;
    const row = this.els.get(place);
    if (!s || !row || place === PIECES) return;
    // Drydock draws this sheet from its strips, and their names are in its form.
    if (s.use?.drawn || stripsOn(this.d.sheets.host(), s.texture)?.marked === false) return this.d.sheets.openPicture?.(s.texture);
    const p = s.use?.places.find((x) => x.id === place);
    if (!p || this.typing) return;
    const box = el('input', 'strip-name');
    box.type = 'text';
    box.value = givenName(p) ?? '';
    box.placeholder = TEXT.surface.sheets.picture.stripName(s.rows.find((r) => r.id === place)!.no!);
    box.setAttribute('aria-label', TEXT.surface.sheets.trim.stripNameLabel);
    const typing = (this.typing = { place, box });
    const end = (keep: boolean): void => {
      if (this.typing !== typing || this.drawing) return;
      this.typing = null;
      const use = this.d.open.use;
      if (keep && use) void renameStrip(this.d.sheets, s.texture, use, place, box.value);
      this.show(this.now);
    };
    box.addEventListener('keydown', (e) => {
      e.stopPropagation();
      if (e.code === 'Enter' || e.code === 'NumpadEnter') end(true);
      else if (e.code === 'Escape') end(false);
    });
    box.addEventListener('blur', () => end(true));
    box.addEventListener('click', (e) => e.stopPropagation());
    row.querySelector('.strip-what')!.replaceChildren(box);
    box.focus({ preventScroll: true });
    box.select();
  }

  dispose(): void {
    this.typing = null;
    this.now = null;
    this.element.remove();
  }

  // ---------------------------------------------------------------- the parts

  private fill(head: HTMLElement[], rows: HTMLElement[], foot: HTMLElement[]): void {
    const { typing } = this;
    this.drawing = true;
    try {
      this.head.replaceChildren(...head);
      this.body.replaceChildren(...rows);
      this.foot.replaceChildren(...foot);
      if (typing) {
        // A name that is being typed stays, with what is in it.
        const row = this.els.get(typing.place);
        if (!row) this.typing = null;
        else {
          row.querySelector('.strip-what')!.replaceChildren(typing.box);
          if (document.activeElement !== typing.box) typing.box.focus({ preventScroll: true });
        }
      }
    } finally {
      this.drawing = false;
    }
  }

  /** Puts each row where the layout has it, less the scroll. */
  private place(): void {
    this.now?.rows.forEach((r, i) => {
      const e = this.els.get(r.id);
      if (e) e.style.top = `${this.now!.layout.tops[i]! - TOP_PX - this.at}px`;
    });
  }

  /** The strip's name, or its number. */
  private label(s: RowsShown, r: PaneRow): string {
    if (r.id === PIECES) return TEXT.surface.use.pieces(r.places.length);
    if (s.use?.places.some((p) => p.id === r.id)) return placeLabel(s.use, r.id);
    return stripsOn(this.d.sheets.host(), s.texture)?.strips.find((x) => x.id === r.id)?.name ?? TEXT.surface.sheets.picture.stripName(r.no!);
  }

  private row(s: RowsShown, r: PaneRow): HTMLElement {
    const { layout } = s;
    const e = el('div', 'strip-row');
    e.dataset.strip = r.id;
    e.style.height = `${layout.rowH}px`;
    e.style.gridTemplateColumns = this.columns(s);
    const high = s.stage === 'looking' ? Math.min(34, layout.rowH - 10) : 20;
    const pic = this.picture(s, r.id === PIECES ? [0, r.span[0], s.size[0], r.span[1] - r.span[0]] : r.places[0]!.rect, high, 'strip-pic');
    pic.style.height = `${high}px`;
    e.append(pic, el('span', 'strip-no', r.no === null ? '' : String(r.no)));
    e.addEventListener('pointerenter', () => this.d.point(lookOf(r.id, s.use)));
    e.addEventListener('pointerleave', () => this.d.point(null));
    if (s.stage === 'looking') this.looking(s, r, e);
    else if (s.stage === 'editing') this.editing(s, r, e);
    else this.edits(s, r, e);
    this.els.set(r.id, e);
    return e;
  }

  /** The columns of a row: its picture, its number, what it is on, and what the stage has after that. */
  private columns(s: RowsShown): string {
    const { wide, slim } = s.layout;
    if (s.stage === 'editing') return '30px 20px minmax(0, 1fr) auto auto';
    if (s.stage === 'strips') return `${slim ? (wide ? 54 : 36) : wide ? 92 : 54}px 20px minmax(0, 1fr)`;
    const { pic, no, area, laid } = this.room!;
    return `${pic}px ${no}px minmax(0, 1fr) ${area}px${laid ? ` ${laid}px` : ''}`;
  }

  /** Part `rect` of the picture, `high` px high. */
  private picture(s: RowsShown, rect: readonly [number, number, number, number], high: number, cls: string): HTMLElement {
    const e = el('span', cls);
    const p = this.d.sheets.picture?.(s.texture);
    if (p) showPiece(e, p, s.size, rect, high);
    return e;
  }

  // ---------------------------------------------------------------- looking

  private heads(s: RowsShown): HTMLElement[] {
    const t = TEXT.surface.pane.heads;
    const line = el('div', 'strip-heads');
    line.style.gridTemplateColumns = this.columns(s);
    const { bars, laid } = this.room!;
    line.append(...[t.strip, bars ? t.area : t.areaShort, ...(laid ? [t.laid] : [])].map((x) => el('span', '', x)));
    return [line];
  }

  /** What the core knows of a row's strip, or of all pieces together; null before the first answer. */
  private useOf(s: RowsShown, r: PaneRow): api.PlaceUse | null {
    return !s.use ? null : r.id === PIECES ? pieces(s.use).sum : (s.use.places.find((x) => x.id === r.id) ?? null);
  }

  private wordsOf(s: RowsShown, r: PaneRow): RowWords {
    const t = TEXT.surface.pane;
    const { everyRoom, everyRoomAfter, none } = TEXT.surface.use;
    const u = s.use;
    const units = this.d.sheets.units();
    const p = this.useOf(s, r);
    const label = this.label(s, r);
    if (!u || !p) return { label, first: label, second: '', area: '', laid: '', across: '' };
    const rest = { label, area: p.faces ? areaWords(p.area, units) : '', laid: laidWord(p, u), across: r.id === PIECES ? '' : acrossWords(p, units) };
    if (r.id === PIECES) return { ...rest, first: label, second: p.faces ? t.onParts(pieces(u).parts) : none };
    const kinds = kindWords(p);
    const rooms = roomWords(p, u);
    const name = givenName(p);
    if (name === null) return { ...rest, first: kinds, second: rooms };
    return { ...rest, first: name, second: rooms ? t.onIn(kinds, rooms === everyRoom ? everyRoomAfter : rooms) : kinds };
  }

  private looking(s: RowsShown, r: PaneRow, e: HTMLElement): void {
    const two = s.layout.rowH >= 30;
    const w = this.words.get(r.id)!;
    const room = this.room!;
    const what = el('span', 'strip-what');
    what.append(el('span', '', w.first), ...(two && w.second ? [el('i', '', w.second)] : []));
    e.append(what);
    // The tip has all of it, also what there is no room for.
    e.title = [...new Set([w.label, w.first, w.second, [w.laid, w.across].filter(Boolean).join(TEXT.surface.use.comma)])].filter(Boolean).join('. ');
    const area = el('span', 'strip-area');
    const p = this.useOf(s, r);
    if (p && room.bars) {
      const most = Math.max(...s.rows.map((x) => this.useOf(s, x)?.area ?? 0));
      const bar = el('span', 'strip-bar');
      // A strip no face shows has no bar, and a sheet no face shows no longest one.
      bar.style.width = `${p.area > 0 && most > 0 ? Math.max(1, (p.area / most) * BAR_PX) : 0}px`;
      area.append(bar);
    }
    area.append(el('span', '', w.area));
    e.append(area);
    if (room.laid) {
      const laid = el('span', 'strip-laid');
      laid.append(el('span', '', w.laid), ...(two && w.across ? [el('i', '', w.across)] : []));
      e.append(laid);
    }
    e.tabIndex = 0;
    e.setAttribute('role', 'button');
    const hold = (): void => {
      const l = lookOf(r.id, s.use);
      if (l) this.d.open.hold(l);
    };
    // The second click of a double click is the name's.
    e.addEventListener('click', (ev) => (ev.detail > 1 ? undefined : hold()));
    e.addEventListener('dblclick', () => this.rename(r.id));
    e.addEventListener('keydown', (ev) => {
      if (ev.target !== e || (ev.code !== 'Enter' && ev.code !== 'NumpadEnter' && ev.code !== 'Space')) return;
      ev.preventDefault();
      ev.stopPropagation();
      hold();
    });
  }

  // ---------------------------------------------------------------- editing

  /** The strips and pieces as Map takes them. */
  private strips(s: RowsShown): readonly StripOn[] {
    return stripsIn(this.d.sheets.host(), s.texture, s.use);
  }

  /** Px a foot of the picture: the notes' own, else the answer's; null where it isn't known. */
  private scale(s: RowsShown): number | null {
    const h = this.d.sheets.host();
    return stripsOn(h, s.texture) ? placesOf(h, s.texture).pxPerFt : (s.use?.pxPerFt ?? null);
  }

  private tick(s: RowsShown, on: StripOn): HTMLInputElement {
    const t = TEXT.surface.sheets.strips;
    const tick = el('input', 'strip-tick');
    tick.type = 'checkbox';
    tick.checked = ticked(s.texture, on);
    tick.disabled = on.kind === 'pictures';
    tick.title = t.tickTip;
    tick.setAttribute('aria-label', t.tick(on.name));
    // It shows where it isn't as it starts, and else only when the row is pointed at.
    const turned = (): void => void tick.classList.toggle('turned', on.kind !== 'pictures' && tick.checked !== (on.kind === 'strip'));
    turned();
    tick.addEventListener('change', () => {
      turnTick(s.texture, on.id);
      turned();
    });
    return tick;
  }

  private mapTo(s: RowsShown, id: string): void {
    // The answer now, as a step may have come since the rows were drawn.
    const { open, sheets } = this.d;
    void mapFaces(sheets, s.texture, id, undefined, open.id === s.texture ? open.use : null);
  }

  private editing(s: RowsShown, r: PaneRow, e: HTMLElement): void {
    const t = TEXT.surface.pane;
    const { trim, pickFaces, strips } = TEXT.surface.sheets;
    const any = this.d.sheets.faces().length > 0;
    const used = r.places.some((p) => s.used.has(p.id));
    e.classList.toggle('used', used);
    const label = this.label(s, r);
    const p = r.id === PIECES ? null : s.use?.places.find((x) => x.id === r.id);
    const what = el('span', 'strip-what');
    what.append(el('span', '', p ? (givenName(p) ?? kindWords(p)) : label));
    e.title = used ? strips.litTip(label) : [label, ...(p ? [kindWords(p)] : [])].join('. ');
    e.append(what);
    if (r.id === PIECES) {
      const b = button(t.choose, t.chooseTip, () => (this.choosing = true), 'strip-map');
      return e.append(el('span', 'strip-high'), b);
    }
    const scale = this.scale(s);
    e.append(el('span', 'strip-high', scale ? formatLength((r.span[1] - r.span[0]) / scale, this.d.sheets.units()) : ''));
    const last = mapping.last?.texture === s.texture && mapping.last.strip === r.id;
    const b = button(trim.map, any ? trim.mapTip(label) : pickFaces, () => this.mapTo(s, r.id), last ? 'strip-map on' : 'strip-map');
    b.disabled = !any;
    e.append(b);
    const on = this.strips(s).find((x) => x.id === r.id);
    if (on) e.append(this.tick(s, on));
  }

  /** Over the rows: how the strip is laid. */
  private ways(s: RowsShown): HTMLElement[] {
    const t = TEXT.surface.sheets.strips;
    const { trim } = TEXT.surface.sheets;
    const noScale = this.scale(s) === null;
    const box = el('div', 'strip-ways');
    box.setAttribute('role', 'group');
    box.setAttribute('aria-label', t.ways);
    const pick = <V extends string>(key: string, values: readonly V[], words: Readonly<Record<V, string>>, now: V, set: (v: V) => void): HTMLSelectElement => {
      const x = el('select');
      x.dataset.key = key;
      for (const v of values) x.append(new Option(words[v], v));
      x.value = now;
      x.addEventListener('change', () => {
        set(x.value as V);
        this.show(this.now);
      });
      return x;
    };
    const lay = pick<Lay>('lay', LAYS, t.lays, mapping.lay, (v) => (mapping.lay = v));
    lay.title = t.layTips[mapping.lay];
    lay.setAttribute('aria-label', t.ways);
    const field = (label: string, x: HTMLSelectElement, cls: string): HTMLElement => {
      const f = el('label', cls);
      f.append(el('span', '', label), x);
      return f;
    };
    // True size and the best strips need the picture's scale.
    const full = [...lay.children].find((o) => (o as HTMLOptionElement).value === 'true') as HTMLOptionElement;
    full.disabled = noScale;
    if (noScale) full.title = t.noScale;
    if (noScale && mapping.lay === 'true') lay.title = t.noScale;
    const turn = (label: string, tip: string, on: boolean, run: () => void): HTMLButtonElement => {
      const b = button(label, tip, () => {
        run();
        this.show(this.now);
      }, on ? 'on' : '');
      b.setAttribute('aria-pressed', String(on));
      return b;
    };
    box.append(
      field(TEXT.surface.pane.mapAs, lay, 'strip-way'),
      turn(trim.flip, trim.flipTip, mapping.flip, () => (mapping.flip = !mapping.flip)),
      turn(trim.turn, trim.turnTip, mapping.turn, () => (mapping.turn = !mapping.turn)),
    );
    if (mapping.lay === 'proportions') {
      const taper = pick<Taper>('taper', TAPERS, t.tapers, mapping.taper, (v) => (mapping.taper = v));
      const f = field(t.taper, taper, 'strip-way strip-taper');
      f.title = t.taperTip;
      // First, where there is room over the picture: the others stand right over the rows.
      box.prepend(f);
    }
    return [box];
  }

  /** Under the rows: what the last Map to Best Strips did, and what is done with all of them at once. */
  private under(s: RowsShown): HTMLElement[] {
    const t = TEXT.surface.sheets.strips;
    const { sheets, open } = this.d;
    const out: HTMLElement[] = [];
    const picked = sheets.faces();
    const best = bestNow(sheets.host(), s.texture);
    if (best) {
      for (const line of bestLines(best)) out.push(Object.assign(el('p', 'strip-note', line), { title: line }));
      const none = leftOver(best);
      if (none) {
        const left = el('div', 'strip-left');
        left.append(el('span', '', t.fitNone(grouped(none), none)), button(t.pickThem, t.pickThemTip, () => sheets.pick?.(best.got.none)));
        out.push(left);
      }
    }
    const again = (done: Promise<unknown>): void => void done.then(() => this.d.changed());
    const noScale = this.scale(s) === null;
    const map = button(t.best, noScale ? t.bestNoScale : picked.length ? t.bestTip : TEXT.surface.sheets.pickFaces, () => again(mapBest(sheets, s.texture, open.id === s.texture ? open.use : null)));
    map.disabled = !picked.length || noScale;
    const other = button(t.another, best && !best.got.others ? t.noOther : t.anotherTip, () => again(tryAnother(sheets)));
    other.disabled = !best?.got.others;
    const whyNot = whyNoRun(picked);
    const run = button(t.run, whyNot ?? t.runTip, () => void pickRun(sheets));
    run.disabled = whyNot !== null;
    const acts = el('div', 'strip-acts');
    acts.append(map, other, run);
    const leave = el('label', 'strip-leave');
    leave.title = t.leaveTip;
    const on = el('input');
    on.type = 'checkbox';
    on.checked = mapping.leaveTextured;
    on.addEventListener('change', () => (mapping.leaveTextured = on.checked));
    leave.append(on, el('span', '', TEXT.surface.pane.leave));
    return [...out, acts, leave];
  }

  /** The pieces as pictures, in the place of the rows: a click on one lays the picked faces on it. */
  private grid(s: RowsShown): HTMLElement {
    const t = TEXT.surface.pane;
    const { trim, pickFaces } = TEXT.surface.sheets;
    const any = this.d.sheets.faces().length > 0;
    const box = el('div', 'strip-grid');
    const line = el('div', 'strip-left');
    line.append(el('span', '', any ? t.choosing : pickFaces), button(t.back, t.backTip, () => (this.choosing = false)));
    const all = el('div', 'strip-pieces');
    const strips = this.strips(s);
    for (const { id, rect } of s.rows.find((r) => r.id === PIECES)?.places ?? []) {
      const on = strips.find((x) => x.id === id);
      const p = s.use?.places.find((x) => x.id === id);
      const name = on?.name ?? p?.name ?? id;
      const e = el('div', s.used.has(id) ? 'strip-piece used' : 'strip-piece');
      e.dataset.strip = id;
      const b = button('', any ? trim.mapTip(name) : pickFaces, () => this.mapTo(s, id));
      b.setAttribute('aria-label', name);
      b.disabled = !any;
      const side = 52;
      // All of the piece shows, whatever its shape.
      const k = side / Math.max(rect[2], rect[3]);
      const pic = this.picture(s, rect, Math.min(rect[2], rect[3]) * k, 'strip-piece-pic');
      Object.assign(pic.style, { width: `${rect[2] * k}px`, height: `${rect[3] * k}px` });
      b.append(pic);
      e.append(b, ...(on ? [this.tick(s, on)] : []));
      e.addEventListener('pointerenter', () => this.d.point({ place: id }));
      e.addEventListener('pointerleave', () => this.d.point(null));
      all.append(e);
    }
    box.append(line, all);
    return box;
  }

  // ---------------------------------------------------------------- Edit Strips

  private edits(s: RowsShown, r: PaneRow, e: HTMLElement): void {
    const on = this.d.strips();
    const name = r.id === PIECES ? holdsWords(0, r.places.length) : (on?.nameOf(r.id) ?? this.label(s, r));
    const what = el('span', 'strip-what');
    what.append(el('span', '', name));
    e.append(what);
    e.title = name;
    e.classList.toggle('picked', on !== null && r.places.some((p) => p.id === on.picked));
    if (r.id === PIECES) return;
    e.addEventListener('click', () => this.d.strips()?.take(r.id));
    e.addEventListener('dblclick', () => this.d.strips()?.typeName(r.id));
  }
}
