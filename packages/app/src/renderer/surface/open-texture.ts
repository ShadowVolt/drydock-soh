// SPDX-License-Identifier: MIT
// The open texture: the one picked in the texture list (chosen-texture.ts), with the core's answer on what its strips are used
// for (api.trimUse, asked of the document worker), what is lit on it, and whether the ship shows it alone. The pane, the view
// and the right column each draw from here and never from one another. It shows nothing itself, says nothing and never
// changes the selection.
import * as api from '@drydock-soh/core/api';
import { noAnswer } from '../core-log';
import type { DocumentHost } from '../document';
import type { ChosenTexture } from './chosen-texture';
import { litFaces, selectionOf } from './use-faces';

/** What is looked at: a strip or piece by its id, or null for a spot of the picture; with `islands`, only those of its faces. */
export interface Looked {
  readonly place: string | null;
  readonly islands?: readonly number[];
}

/**
 * `texture`: another one is open, or none, and nothing is lit. `use`: the core answered, or a guess was put away. `lit`: what is
 * pointed at, held or lit of its rooms is another. `only`: `only` is another.
 */
export type OpenChange = 'texture' | 'use' | 'lit' | 'only';

const sameLooked = (a: Looked | null, b: Looked | null): boolean =>
  a === b || (!!a && !!b && a.place === b.place && (a.islands === b.islands || (!!a.islands && !!b.islands && a.islands.length === b.islands.length && a.islands.every((x, i) => x === b.islands![i]))));

/** `l` of the answer `was` as the answer `now` has it: a place by its id, an island by the faces in it, whose numbers may be others. Null when it is gone. */
function carried(l: Looked | null, was: api.TrimUse | null, now: api.TrimUse | null): Looked | null {
  if (!l || !now || (l.place !== null && !now.places.some((p) => p.id === l.place))) return null;
  if (!l.islands) return l;
  if (!was) return null;
  const name = (u: api.TrimUse, o: number): string => `${u.storedRows[o]}/${u.storedRows[o + 1]}/${u.storedRows[o + 2]}`;
  const wanted = new Set(l.islands);
  const faces = new Set<string>();
  for (let o = 0; o < was.storedRows.length; o += 4) if (wanted.has(was.faceRows[was.storedRows[o + 3]! * 4 + 1]!)) faces.add(name(was, o));
  const place = l.place === null ? null : now.places.findIndex((p) => p.id === l.place);
  const islands = new Set<number>();
  for (let o = 0; o < now.storedRows.length; o += 4) {
    const f = now.storedRows[o + 3]! * 4;
    if (faces.has(name(now, o)) && (place === null || now.faceRows[f] === place)) islands.add(now.faceRows[f + 1]!);
  }
  if (!islands.size) return null;
  const next = { place: l.place, islands: [...islands].sort((a, b) => a - b) };
  return sameLooked(l, next) ? l : next;
}

export class OpenTexture {
  private readonly told = new Set<(what: OpenChange) => void>();
  private useNow: api.TrimUse | null = null;
  private hotNow: Looked | null = null;
  private heldNow: Looked | null = null;
  private roomNow: number | null = null;
  private onlyNow = true;
  /** `lit()` until something lit is another; undefined: to be worked out. */
  private litNow: Uint8Array | null | undefined;
  /** The design that all of this is of. */
  private of: DocumentHost;
  /** The answers for that design as it was at `mark`, by texture: going back to one asks nothing. Null for a texture the core refused. */
  private kept: { readonly mark: string; readonly by: Map<string, api.TrimUse | null> };
  private asking = false;
  private stopped = false;
  /** The guesses put away, by design. */
  private readonly away = new WeakMap<DocumentHost, Set<string>>();
  private readonly offTexture: () => void;

  /** `shown`: whether anything shows its answers, always when left out. While nothing does, no question is asked; `stepped()` catches up. */
  constructor(private readonly d: { host(): DocumentHost; texture: ChosenTexture; failed(why: string): void; shown?(): boolean }) {
    this.of = d.host();
    this.kept = { mark: this.of.mark, by: new Map() };
    this.offTexture = d.texture.onChange(() => this.another());
    this.follow();
  }

  get id(): string | null {
    return this.d.texture.now;
  }

  /** The core's last answer for the open texture, null before the first. While a new one is on its way the old one stays. */
  get use(): api.TrimUse | null {
    return this.useNow;
  }

  /** `use` while it counts as a trim sheet and wasn't put away, else null. */
  get sheet(): api.TrimUse | null {
    const u = this.useNow;
    return u?.sheet && !this.isAway(u) ? u : null;
  }

  get hot(): Looked | null {
    return this.hotNow;
  }

  get held(): Looked | null {
    return this.heldNow;
  }

  /** The room of the held strip that alone is lit, by its place in `use.rooms`, or -1 for its doors, which are in none; null for all of it. */
  get room(): number | null {
    return this.roomNow;
  }

  /** Only the open texture shows on the ship. On at first; as the user leaves it for as long as the window is open. */
  get only(): boolean {
    return this.onlyNow;
  }
  set only(on: boolean) {
    if (on === this.onlyNow) return;
    this.onlyNow = on;
    this.tell('only');
  }

  /** What the pointer is over, in the pane or on the ship; null as it leaves. */
  point(l: Looked | null): void {
    this.light(l, this.heldNow, this.roomNow);
  }

  /** Keeps it lit; the same again lets go. */
  hold(l: Looked | null): void {
    this.light(this.hotNow, sameLooked(l, this.heldNow) ? null : l, null);
  }

  /** The next or the last strip, round the ends; from none, the first. */
  step(by: 1 | -1): void {
    const u = this.useNow;
    if (!u || !u.places.length || this.isAway(u)) return;
    const at = this.heldNow ? u.places.findIndex((p) => p.id === this.heldNow!.place) : -1;
    const next = at < 0 ? 0 : (at + by + u.places.length) % u.places.length;
    this.light(this.hotNow, { place: u.places[next]!.id }, null);
  }

  /** Lights one room of the held strip, or with -1 its doors; the same again, all of it. */
  lightRoom(room: number | null): void {
    if (this.heldNow) this.light(this.hotNow, this.heldNow, room === this.roomNow ? null : room);
  }

  /** One number a face of `use`, 1 for lit; null when nothing is. What is pointed at goes before what is held. The same array until something lit changes. */
  lit(): Uint8Array | null {
    if (this.litNow === undefined) {
      const l = this.hotNow ?? this.heldNow;
      const faces = this.useNow && l ? litFaces(this.useNow, l, this.hotNow ? null : this.roomNow) : null;
      // A strip that no face shows lights nothing, and the ship stays as it is.
      this.litNow = faces?.includes(1) ? faces : null;
    }
    return this.litNow;
  }

  /** The lit faces, or all that show the texture, for a pick or an edit. */
  selection(of: 'lit' | 'all'): api.UvSelection[] {
    const u = this.useNow;
    const lit = of === 'lit' ? this.lit() : null;
    const id = this.id;
    if (id === null || (of === 'lit' && !lit)) return [];
    if (u && this.of.mark === this.kept.mark && this.kept.by.get(id) === u) return selectionOf(u, lit);
    // The figures are of the step before: only faces that show the texture now are given.
    let now: api.UvSelection[];
    try {
      now = api.facesWhere(this.of.design, this.of.companion, { texture: id });
    } catch (err) {
      noAnswer('the faces of the open texture', err);
      return [];
    }
    if (!lit) return now;
    const key = (s: api.UvSelection): string => `${s.part}/${typeof s.state === 'number' ? s.state : -1}`;
    const there = new Map(now.map((s) => [key(s), new Set(Array.isArray(s.faces) ? (s.faces as readonly number[]) : [])]));
    return selectionOf(u!, lit)
      .map((s) => ({ ...s, faces: (s.faces as readonly number[]).filter((f) => there.get(key(s))?.has(f)) }))
      .filter((s) => s.faces.length);
  }

  /** Not a Trim Sheet: puts a guess away for this design until the window is closed. */
  putAway(): void {
    const u = this.useNow;
    const id = this.id;
    if (!u || id === null || u.from !== 'faces' || this.isAway(u)) return;
    const had = this.away.get(this.of);
    if (had) had.add(id);
    else this.away.set(this.of, new Set([id]));
    const wasLit = this.hotNow !== null || this.heldNow !== null;
    this.unlight();
    this.tell('use');
    if (wasLit) this.tell('lit');
  }

  /**
   * The picked faces are others: with no texture open, the one that most of their area shows is opened; with only it on the
   * ship and none of them on it, the whole ship shows again. An empty pick changes nothing. `alone` is false where the ship
   * shows whole whatever `only` says, as on another tab: `only` then stays as the user left it.
   */
  picked(faces: readonly api.UvSelection[], alone = true): void {
    const id = this.id;
    if (!faces.length || (id !== null && !(alone && this.onlyNow))) return;
    const h = this.d.host();
    let shown: readonly api.FaceTexture[];
    try {
      // A display on a wall is an overlay, which a part asked about whole leaves out by itself.
      shown = api.faceTextures(h.design, h.companion, faces.map((s) => ({ ...s, include: 'all' as const })));
    } catch (err) {
      noAnswer("the picked faces' textures", err);
      return;
    }
    if (id !== null) {
      if (!shown.some((t) => t.id === id)) this.only = false;
      return;
    }
    const most = shown.reduce<api.FaceTexture | null>((a, t) => (a && a.area >= t.area ? a : t), null);
    if (most) this.d.texture.set(most.id);
  }

  /** Whether the user put away the guess at that texture's strips, in the design that is open. */
  isPutAway(id: string): boolean {
    return !!this.away.get(this.of)?.has(id);
  }

  /** The design took a step, another one is open in the window, or something shows the answers again (`shown`). */
  stepped(): void {
    if (this.d.host() !== this.of) this.another();
    else this.follow();
  }

  /** Calls `fn` after each change, once for each; answers what stops it. */
  onChange(fn: (what: OpenChange) => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  dispose(): void {
    this.stopped = true;
    this.offTexture();
    this.told.clear();
  }

  private tell(what: OpenChange): void {
    for (const fn of [...this.told]) fn(what);
  }

  /** Whether the user said that this guess is no trim sheet. Strips from the notes always are one. */
  private isAway(u: api.TrimUse): boolean {
    return u.from === 'faces' && this.id !== null && this.isPutAway(this.id);
  }

  private unlight(): void {
    this.hotNow = null;
    this.heldNow = null;
    this.roomNow = null;
    this.litNow = undefined;
  }

  private light(hot: Looked | null, held: Looked | null, room: number | null): void {
    if (sameLooked(hot, this.hotNow) && sameLooked(held, this.heldNow) && room === this.roomNow) return;
    this.hotNow = hot;
    this.heldNow = held;
    this.roomNow = room;
    this.litNow = undefined;
    this.tell('lit');
  }

  // ---------------------------------------------------------------- the core's answers

  /** Another texture is open, or none, or it is another design's. */
  private another(): void {
    const h = this.d.host();
    if (h !== this.of) {
      this.of = h;
      this.kept = { mark: h.mark, by: new Map() };
    }
    this.useNow = null;
    this.unlight();
    this.tell('texture');
    this.follow();
  }

  /**
   * Has the answer for the open texture and the design as it is now, or asks for it: one ask at a time, and one more after it when the
   * design or the texture moved on meanwhile (as PaletteFollower has it).
   */
  private follow(): void {
    const id = this.id;
    const h = this.of;
    // Between two designs: whoever changes the host tells it next (stepped, or the texture's own change).
    if (this.stopped || h !== this.d.host()) return;
    if (this.kept.mark !== h.mark) this.kept = { mark: h.mark, by: new Map() };
    if (id === null) return;
    const had = this.kept.by.get(id);
    if (had !== undefined) {
      if (had !== this.useNow) this.take(had);
      return;
    }
    // The worker measures it in one piece, and edits wait for that.
    if (!this.asking && (this.d.shown?.() ?? true)) void this.ask(h, id);
  }

  private async ask(h: DocumentHost, id: string): Promise<void> {
    this.asking = true;
    const mark = h.mark;
    try {
      const a = await h.trimUse(id);
      if (this.stopped) return;
      // An answer for a design as it no longer is, or no longer open, is dropped.
      if (h === this.d.host() && h === this.of && h.mark === mark) {
        // Stale at the mark the page still has: a step is on its way, and stepped() asks again.
        if (!a.ok && 'stale' in a && id === this.id) return;
        if (a.ok) this.kept.by.set(id, a.use);
        else if ('refused' in a) {
          this.kept.by.set(id, null);
          if (id === this.id) this.d.failed(a.refused);
        }
      }
    } finally {
      this.asking = false;
    }
    this.follow();
  }

  /** `use` is the answer now; null: the core refused, and the figures of an older design go. What is lit stays by its id. */
  private take(use: api.TrimUse | null): void {
    const was = this.useNow;
    const [hot, held] = [carried(this.hotNow, was, use), carried(this.heldNow, was, use)];
    const name = this.roomNow === null ? undefined : was?.rooms[this.roomNow];
    const at = held && use && name !== undefined ? use.rooms.indexOf(name) : -1;
    const room = held && this.roomNow === -1 ? -1 : at < 0 ? null : at;
    const other = !sameLooked(hot, this.hotNow) || !sameLooked(held, this.heldNow) || room !== this.roomNow;
    this.useNow = use;
    this.hotNow = hot;
    this.heldNow = held;
    this.roomNow = room;
    this.litNow = undefined;
    this.tell('use');
    if (other) this.tell('lit');
  }
}
