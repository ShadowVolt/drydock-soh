// SPDX-License-Identifier: MIT
// The card of the strip or piece that is kept lit (OpenTexture.held), under the open texture's: its picture large with the
// faces that lie on it, the facts in full, and its rooms, each of which a click lights by itself. It is gone while something
// is picked, as the pane then is for laying faces.
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { icon } from '../../icons';
import { formatLength, toDisplay } from '../../units';
import { headedGroup, type HeadedGroup } from '../headed-group';
import type { Looked, OpenTexture } from '../open-texture';
import { litFaces } from '../use-faces';
import { areaWords, givenName, kindWords, laidWord, liesFlat, traceOf } from '../use-words';
import { button, el, type SheetsDeps } from './form';
import { StripPicture, stripLines } from './strip-picture';
import { renameStrip } from './strips';

/** Whether the card is folded, kept while the window is open. */
const shut = new Set<string>();

/** The room number of what is in none: the doors. */
const NO_ROOM = -1;
/** Heights that differ by less are one height: 5 cm, in feet. */
const SAME_FT = 0.05 / 0.3048;

/** What is held: a strip, one piece, or all pieces together. `n`: its number among the strips, or among the pieces, from 1. */
type Shown =
  | { readonly kind: 'strip' | 'piece'; readonly places: readonly [api.PlaceUse]; readonly n: number }
  | { readonly kind: 'pieces'; readonly places: readonly api.PlaceUse[] };

/** What `held` means on `u`; null for a spot of the picture that is on no piece. */
export function shownOf(u: api.TrimUse, held: Looked): Shown | null {
  const pieces = u.places.filter((p) => p.kind === 'piece');
  const one = (p: api.PlaceUse): Shown => {
    const kind = p.kind === 'piece' ? 'piece' : 'strip';
    return { kind, places: [p], n: (kind === 'piece' ? pieces : u.places.filter((x) => x.kind !== 'piece')).indexOf(p) + 1 };
  };
  if (held.place !== null) {
    const p = u.places.find((x) => x.id === held.place);
    return p ? one(p) : null;
  }
  // The row of pieces stands for all of them, by the islands of their faces.
  const lit = litFaces(u, held, null), on = new Set<number>();
  lit.forEach((x, f) => x && on.add(u.faceRows[f * 4]!));
  const places = [...on].map((i) => u.places[i]);
  if (!places.length || places.some((p) => p?.kind !== 'piece')) return null;
  return places.length === 1 ? one(places[0]!) : { kind: 'pieces', places: pieces };
}

/** How many parts the lit faces are on, and how often they are laid, in the states the view shows. */
function countLit(u: api.TrimUse, lit: Uint8Array): { parts: number; times: number } {
  const parts = new Set<number>(), islands = new Set<number>();
  for (let i = 0; i < u.storedRows.length; i += 4) if (lit[u.storedRows[i + 3]!]) parts.add(u.storedRows[i]!);
  lit.forEach((x, f) => x && u.faceRows[f * 4 + 3] && islands.add(u.faceRows[f * 4 + 1]!));
  return { parts: parts.size, times: islands.size };
}

export class StripCard {
  readonly element = el('div', 'surface-card');
  private readonly group: HeadedGroup;
  private readonly picture = new StripPicture();
  private readonly off: () => void;
  /** What is drawn now: `lit` is told of whatever the pointer is over too. */
  private held: Looked | null = null;
  private room: number | null = null;
  private rooms: HTMLButtonElement[] = [];
  /** Takes the name field away, its words dropped. */
  private stopNaming: (() => void) | null = null;

  /** `show`: moves the view to faces, one number a face of `open.use` (Show on Ship). */
  constructor(private readonly d: SheetsDeps, private readonly open: OpenTexture, private readonly show: (faces: Uint8Array) => void) {
    this.element.id = 'strip-card';
    const t = TEXT.surface.column.strip;
    const ic = (name: 'chevron-down' | 'x', tip: string, run: () => void, cls = ''): HTMLButtonElement => {
      const b = button('', tip, run, `ic ${cls}`);
      b.setAttribute('aria-label', tip);
      b.append(icon(name));
      return b;
    };
    this.group = headedGroup(
      'surface-lit', '', shut,
      ic('chevron-down', t.up, () => open.step(-1), 'up'),
      ic('chevron-down', t.down, () => open.step(1)),
      ic('x', t.letGo, () => open.hold(null)),
    );
    this.off = open.onChange((what) => {
      if (what === 'only') return;
      if (what !== 'lit' || this.held !== open.held) return this.redraw();
      // Pointing at others lights those, and the card stays with the strip that is held.
      if (this.room !== open.room) this.relight();
    });
    this.redraw();
  }

  /** The faces picked, the design, the unit or a picture is another. */
  redraw(): void {
    const { held, use } = this.open;
    // A strip kept lit is asked about first, as it costs nothing: every pick and step comes here.
    const shown = held && use && !this.d.faces().length ? shownOf(use, held) : null;
    if (held !== this.held || !shown) this.stopNaming?.();
    this.held = held;
    if (!held || !use || !shown) return this.element.replaceChildren();
    this.group.title(...this.heading(shown));
    this.rooms = this.roomRows(shown);
    const rooms = el('div', 'sc-rooms');
    rooms.setAttribute('role', 'group');
    rooms.setAttribute('aria-label', TEXT.surface.column.strip.rooms);
    rooms.append(...this.rooms);
    this.group.body.replaceChildren(this.picture.element, this.facts(use, held, shown), ...(this.rooms.length ? [rooms] : []), this.acts(use, shown));
    if (!this.element.contains(this.group.el)) this.element.append(this.group.el);
    this.relight();
  }

  /** Another room is lit, or all of them. */
  private relight(): void {
    const { use, held, room } = this.open;
    this.room = room;
    if (!use || !held || !this.element.contains(this.group.el)) return;
    for (const b of this.rooms) {
      const on = Number(b.dataset.room) === room;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
    }
    this.draw(use, held, room);
  }

  /** The picture, with the faces of the room that is lit. */
  private draw(u: api.TrimUse, held: Looked, room: number | null): void {
    const shown = shownOf(u, held), id = this.open.id;
    if (!shown || id === null) return;
    const picture = this.d.picture?.(id) ?? null;
    if (shown.kind === 'strip') {
      const { rect } = shown.places[0], lit = litFaces(u, held, room);
      this.picture.show({ picture, size: u.size, rect, runsOn: { lines: stripLines(u, lit, rect[1]), faces: lit.reduce((n, x) => n + x, 0) } });
      return;
    }
    const at = shown.places.map((p) => p.rect);
    const x = Math.min(...at.map((r) => r[0])), y = Math.min(...at.map((r) => r[1]));
    this.picture.show({ picture, size: u.size, rect: [x, y, Math.max(...at.map((r) => r[0] + r[2])) - x, Math.max(...at.map((r) => r[1] + r[3])) - y], runsOn: null });
  }

  private heading(s: Shown): (string | HTMLElement)[] {
    if (s.kind === 'pieces') return [el('span', 'is', TEXT.surface.use.pieces(s.places.length))];
    const [p] = s.places;
    const name = el('span', 'is', givenName(p) ?? plainName(s.kind, s.n));
    name.title = name.textContent ?? '';
    return [name, kindWords(p)];
  }

  private facts(u: api.TrimUse, held: Looked, s: Shown): HTMLElement {
    const t = TEXT.surface.column.strip, units = this.d.units();
    const list = el('dl', 'sc-facts');
    const fact = (k: string, v: string): void => list.append(el('dt', '', k), el('dd', '', v));
    const area = s.places.reduce((n, p) => n + p.area, 0);
    const part = u.area > 0 ? (100 * area) / u.area : 0;
    const share = part < 1 ? t.shareUnder(areaWords(area, units)) : t.share(areaWords(area, units), Math.round(part));
    const size = (r: api.PlaceUse['rect']): string => t.pieceSize(r[2], r[3]);
    if (s.kind === 'pieces') {
      fact(t.onShip, area > 0 ? share : TEXT.surface.use.none);
      fact(t.laid, t.piecesOn(TEXT.surface.use.pieces(s.places.length), countLit(u, litFaces(u, held, null)).parts));
      return list;
    }
    const [p] = s.places;
    if (s.kind === 'piece') {
      const { times } = countLit(u, litFaces(u, held, null));
      fact(t.onShip, p.faces ? t.pieceLaid(times) + t.comma + areaWords(p.area, units) : TEXT.surface.use.none);
      fact(t.onPicture, size(p.rect));
      return list;
    }
    const [, top, , high] = p.rect;
    fact(t.onShip, p.faces ? share : TEXT.surface.use.none);
    fact(t.onPicture, t.rows(top, top + high - 1, high));
    if (u.pxPerFt) fact(t.atTrueSize, t.high(formatLength(high / u.pxPerFt, units)));
    if (!p.faces) return list;
    const [least, middle, most] = p.across, flat = liesFlat(p);
    if (middle > 0) fact(t.faces, most - least > SAME_FT ? t.between(toDisplay(least, units).toFixed(2), formatLength(most, units), flat) : t.about(formatLength(middle, units), flat));
    fact(t.laid, [laidWord(p, u), ...scaleWords(p, u)].join(t.comma));
    return list;
  }

  /** What it covers by room, and on doors, the largest first: a click lights that alone. */
  private roomRows(s: Shown): HTMLButtonElement[] {
    const t = TEXT.surface.column.strip, { use } = this.open;
    const by = new Map<number, number>();
    const add = (room: number, area: number): void => void (area > 0 && by.set(room, (by.get(room) ?? 0) + area));
    for (const p of s.places) {
      for (const r of p.rooms) add(r.room, r.area);
      for (const k of p.kinds) if (k.kind === 'doors') add(NO_ROOM, k.area);
    }
    const all = [...by].sort((a, b) => b[1] - a[1]), most = all[0]?.[1] ?? 1;
    // The largest stays, however little it is.
    const trace = traceOf(s.places.reduce((n, p) => n + p.area, 0));
    const rows = all.filter(([, area], i) => i === 0 || area > trace);
    return rows.map(([room, area]) => {
      const b = button('', room === NO_ROOM ? t.doorsTip : t.roomTip, () => this.open.lightRoom(room));
      b.dataset.room = String(room);
      const bar = el('span', 'sc-bar'), figure = el('span', 'sc-area');
      // The rest of the line is for the figure.
      bar.style.width = `${Math.max(1, (100 * area) / most) * 0.62}%`;
      figure.append(bar, areaWords(area, this.d.units()));
      b.append(el('span', 'sc-room', room === NO_ROOM ? t.doors : (use?.rooms[room] ?? '')), figure);
      return b;
    });
  }

  private acts(u: api.TrimUse, s: Shown): HTMLElement {
    const t = TEXT.surface.column.strip;
    const box = el('div', 'sc-acts');
    const used = s.places.some((p) => p.faces > 0);
    const show = button(t.show, t.showTip, () => {
      const { use, held, room } = this.open;
      if (use && held) this.show(litFaces(use, held, room));
    });
    const pick = button(t.pick, t.pickTip, () => this.d.pick?.(this.open.selection('lit')));
    for (const b of [show, pick]) {
      b.disabled = !used;
      if (!used) b.title = TEXT.surface.column.texture.unused;
    }
    box.append(show, pick);
    if (s.kind !== 'pieces') {
      const rename = button(t.rename, u.drawn ? TEXT.surface.sheets.picture.drawnSheet : t.renameTip, () => this.rename(s.kind === 'piece' ? 'piece' : 'strip', s.places[0], s.n));
      rename.disabled = u.drawn;
      box.append(rename);
    }
    return box;
  }

  /** The name is typed in the heading: Enter or leaving the field keeps it, Esc puts it back. Left empty, it has its number again. */
  private rename(kind: 'strip' | 'piece', p: api.PlaceUse, n: number): void {
    this.stopNaming?.();
    const host = this.d.host(), id = this.open.id;
    const was = givenName(p) ?? '';
    const f = el('input', 'sc-name');
    f.type = 'text';
    f.value = was;
    f.placeholder = plainName(kind, n);
    f.setAttribute('aria-label', TEXT.surface.sheets.trim.stripNameLabel);
    let done = false;
    const end = (keep: boolean): void => {
      if (done) return;
      done = true;
      this.stopNaming = null;
      this.group.field(null);
      const to = f.value.trim(), { use } = this.open;
      if (!keep || to === was || !use || id === null || this.open.id !== id || this.d.host() !== host) return;
      void renameStrip(this.d, id, use, p.id, to || plainName(kind, n));
    };
    f.addEventListener('keydown', (e) => {
      e.stopPropagation(); // the view's keys, and those for the next strip, stay out of the field
      if (e.key === 'Enter') end(true);
      else if (e.key === 'Escape') end(false);
    });
    f.addEventListener('blur', () => end(true));
    this.stopNaming = () => end(false);
    this.group.field(f);
    f.focus();
    f.select();
  }

  dispose(): void {
    this.off();
    this.stopNaming?.();
    this.picture.dispose();
    this.element.remove();
  }
}

const plainName = (kind: 'strip' | 'piece', n: number): string => TEXT.surface.sheets.picture[kind === 'piece' ? 'pieceName' : 'stripName'](n);

/** How large it is laid against the sheet's own scale, where that is known and it isn't at true size. */
function scaleWords(p: api.PlaceUse, u: api.TrimUse): string[] {
  const t = TEXT.surface.column.strip;
  const laid = Math.sqrt(p.scale[0] * p.scale[1]);
  if (!u.pxPerFt || !(laid > 0) || p.laid.trueSize >= 0.7) return [];
  const larger = u.pxPerFt / laid;
  const times = (x: number): string => (x >= 9.5 ? String(Math.round(x)) : x.toFixed(1));
  return [larger > 1.15 ? t.larger(times(larger)) : larger < 0.87 ? t.smaller(times(1 / larger)) : t.asDrawn];
}
