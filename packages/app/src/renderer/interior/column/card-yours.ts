// SPDX-License-Identifier: MIT
// The card's "Yours": the parts of a room, or of a joint, that somebody changed, deleted or made by hand, each with Hand It Back, and Fit to the Room Again for the space where
// people can be. It is there only when there are any. While a part is open in edit mode, what is wrong with it is marked on its faces as it is dragged and said at the foot of
// the view (model/part-troubles.ts); it never stops the edit.
//
// What was changed or deleted has a line each, as each is handed back alone. What was only made elsewhere is one line a kind, with its number.
import * as api from '@drydock-soh/core/api';
import type { OwnedState, RoomListRow } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import type { InteriorDeps, InteriorPanel } from '../deps';
import type { CardRow, MakeRow } from './card-row';
import { recordOf } from './room-set';
import { Follower } from '../follow';
import { commitRooms } from '../room-edits';
import type { InteriorChange } from '../state';

/** Lines for parts changed by hand, at most; the rest are counted. */
const MOST_LINES = 30;

/** A kept part's line: what it is, and whose it is now. */
export function ownedWords(o: OwnedState): { readonly what: string; readonly whose: string } {
  const t = TEXT.interior.kept;
  // 'floor p1', 'wall p1.3': a surface of the room's own walls. 'p1.3' alone: the edge along that wall.
  const surface = /^(floor|ceiling|wall) p(\d+)(?:\.(\d+))?/.exec(o.key);
  const edge = /^p(\d+)\.(\d+)/.exec(o.key);
  const what =
    o.job === 'surfaces' && surface ? t.surface(surface[1] as 'floor' | 'ceiling' | 'wall', Number(surface[2]), surface[3] === undefined ? null : Number(surface[3]))
    : o.job === 'edge' && edge ? t.edge(Number(edge[1]), Number(edge[2]))
    : t.jobs[o.job];
  const whose = { follows: o.painted ? t.painted : t.follows, edited: t.yours, 'not-made-here': t.notMade, deleted: t.gone }[o.state];
  return { what, whose };
}

/** A line of the panel: parts of one kind and one state, or a part alone. */
interface Line {
  readonly key: string;
  readonly owner: string;
  readonly what: string;
  readonly whose: string;
  readonly of: readonly OwnedState[];
}

/** The lines of one owner's parts, what needs a look first, and how many lines more there would be. */
export function linesOf(owner: string, states: readonly OwnedState[]): { readonly lines: readonly Line[]; readonly more: number } {
  const t = TEXT.interior.kept;
  const alone: Line[] = [];
  const groups = new Map<string, OwnedState[]>();
  for (const o of states) {
    // What follows the room is Drydock's, and asks nothing of anybody.
    if (o.state === 'follows') continue;
    if (o.state === 'edited' || o.state === 'deleted') alone.push({ key: `${owner} ${o.job} ${o.key}`, owner, ...ownedWords(o), of: [o] });
    else {
      const k = `${owner} ${o.job} ${o.state} ${o.painted}`;
      const g = groups.get(k);
      if (g) g.push(o);
      else groups.set(k, [o]);
    }
  }
  const together = [...groups].map(([key, of]): Line => {
    const { what, whose } = ownedWords(of[0]!);
    return { key, owner, what: of.length === 1 ? what : t.many(t.jobs[of[0]!.job], of.length), whose, of };
  });
  return { lines: [...alone.slice(0, MOST_LINES), ...together], more: Math.max(0, alone.length - MOST_LINES) };
}

interface Row {
  readonly element: HTMLElement;
  readonly what: HTMLElement;
  readonly whose: HTMLElement;
  readonly show: HTMLButtonElement;
  readonly again: HTMLButtonElement;
  line: Line;
}

/** How many of some parts were changed or deleted by hand. */
export const changedIn = (states: readonly OwnedState[]): number => states.filter((o) => o.state === 'edited' || o.state === 'deleted').length;

export class KeptParts implements InteriorPanel {
  readonly element = el('div', 'kept-parts');
  private readonly rows = new Map<string, Row>();
  private readonly heads = new Map<string, HTMLElement>();
  private readonly refits = new Map<string, readonly [HTMLButtonElement, HTMLElement]>();
  private readonly more = el('p', 'msg note');
  private readonly asks: Follower<'owned'>;
  /** Which owners were asked for, and what each has; the answer is dropped when others are picked. */
  private asked: readonly string[] = [];
  private got: { readonly owners: readonly string[]; readonly states: readonly (readonly OwnedState[])[] } | null = null;

  /** `owners`: the rooms and joints it is about, by key. `came`: there is something new to say. */
  constructor(private readonly d: InteriorDeps, private readonly owners: () => readonly string[], private readonly came: () => void) {
    this.asks = new Follower<'owned'>({
      host: () => d.host(),
      ask: () => {
        this.asked = this.owners();
        return this.asked.length ? { kind: 'owned', owners: this.asked } : null;
      },
      got: (states) => {
        this.got = { owners: this.asked, states };
        this.show();
      },
    });
    this.show();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('link') || what.has('design')) this.asks.changed();
    this.show();
  }
  dispose(): void {
    this.asks.stop();
    this.element.remove();
  }

  /** All there is of them, in the order of the owners. */
  get states(): readonly OwnedState[] {
    return this.now()?.states.flat() ?? [];
  }
  private now(): { readonly states: readonly (readonly OwnedState[])[] } | null {
    const owners = this.owners();
    return this.got && this.got.owners.length === owners.length && owners.every((o, i) => o === this.got!.owners[i]) ? this.got : null;
  }
  private isRoom(owner: string): boolean {
    return Object.hasOwn(this.d.host().companion.rooms?.rooms ?? {}, owner);
  }

  private show(): void {
    const t = TEXT.interior.kept;
    const owners = this.owners();
    const got = this.now();
    const wanted: HTMLElement[] = [];
    const used = new Set<string>();
    let more = 0;
    for (const [i, states] of (got?.states ?? []).entries()) {
      const owner = owners[i]!;
      const l = linesOf(owner, states);
      if (!l.lines.length) continue;
      if (owners.length > 1) wanted.push(this.head(owner));
      more += l.more;
      for (const line of l.lines) {
        used.add(line.key);
        wanted.push(this.row(line).element);
      }
      // The walked space is made as one: its parts are handed back together.
      if (this.isRoom(owner) && states.some((o) => o.job === 'walked' && o.state !== 'follows')) wanted.push(...this.refitOf(owner));
    }
    setText(this.more, more ? t.more(more) : '');
    if (more) wanted.push(this.more);
    syncChildren(this.element, wanted);
    for (const key of [...this.rows.keys()]) if (!used.has(key)) this.rows.delete(key);
    this.element.hidden = wanted.length === 0;
    this.came();
  }

  private refitOf(room: string): readonly HTMLElement[] {
    const t = TEXT.interior.kept;
    let r = this.refits.get(room);
    if (!r) this.refits.set(room, (r = [this.button(t.refit, () => void commitRooms(this.d, t.label.refit, [room], [api.refitWalked(room)])), el('p', 'msg note', t.refitNote)]));
    return r;
  }

  private head(owner: string): HTMLElement {
    let h = this.heads.get(owner);
    if (!h) this.heads.set(owner, (h = el('div', 'kept-head')));
    setText(h, this.isRoom(owner) ? (this.d.state.row(owner)?.name ?? '') : TEXT.interior.kept.ofLink);
    return h;
  }

  private row(line: Line): Row {
    const t = TEXT.interior.kept;
    let r = this.rows.get(line.key);
    if (!r) {
      const element = el('div', 'kept-row');
      const [what, whose] = [el('span', 'what'), el('span', 'whose')];
      const row: Row = {
        element, what, whose, line,
        show: this.button(t.showMe, () => this.showMe(row.line)),
        again: this.button('', () => this.again(row.line)),
      };
      const words = el('div', 'kept-words');
      words.append(what, whose);
      element.append(words, row.show, row.again);
      this.rows.set(line.key, (r = row));
    }
    r.line = line;
    const state = line.of[0]!.state;
    setText(r.what, line.what);
    setText(r.whose, line.whose);
    r.element.dataset.state = state;
    // The number is of use only to who sees the game's parts.
    const part = line.of.length === 1 ? line.of[0]!.part : null;
    const jobTip = t.tips[line.of[0]!.job] ?? '';
    r.element.title = [jobTip, part !== null && this.d.state.gameParts ? t.part(part) : ''].filter(Boolean).join(' ');
    r.show.hidden = state === 'deleted' || state === 'follows' || !line.of.some((o) => o.part !== null);
    r.again.hidden = state === 'follows' || (line.of[0]!.job === 'walked' && this.isRoom(line.owner));
    setText(r.again, state === 'deleted' ? t.bringBack : TEXT.interior.card.yours.back);
    r.again.title = state === 'deleted' ? '' : TEXT.interior.card.yours.backTip;
    return r;
  }

  private again(line: Line): void {
    const { label, restoredLight } = TEXT.interior.kept;
    const back = line.of[0]!.state === 'deleted';
    const isLight = back && line.of[0]!.job === 'light';
    const roomName = this.d.state.row(line.owner)?.name ?? line.owner;
    const rooms = this.isRoom(line.owner) ? [line.owner] : [];
    void commitRooms(
      this.d,
      back ? label.back : TEXT.interior.card.yours.back,
      rooms,
      line.of.map((o) => api.letDrydockKeep(line.owner, o.job, o.key)),
      isLight ? () => restoredLight(roomName) : undefined,
    );
  }

  /** Frames the parts, drawn until something else is picked when they are out of sight. */
  private showMe(line: Line): void {
    const { view } = this.d.ctx;
    const ids = [...new Set(line.of.flatMap((o) => (o.part === null ? [] : [o.part])))];
    if (!ids.length) return;
    view.shown.peek(ids);
    view.viewport.frameSelected(ids);
    view.cameraMoved();
  }

  private button(word: string, run: () => void): HTMLButtonElement {
    const b = el('button', '', word);
    b.type = 'button';
    b.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
    b.addEventListener('click', run);
    return b;
  }
}

class YoursRow implements CardRow {
  readonly id = 'yours';
  readonly element: HTMLElement;
  private readonly parts: KeptParts;

  constructor(d: InteriorDeps, again: () => void) {
    const { state } = d;
    this.parts = new KeptParts(d, () => {
      const rooms = state.rooms.flatMap((id) => (recordOf(d, id) && Object.hasOwn(d.host().companion.rooms!.rooms, id) ? [id] : []));
      const link = state.link !== null ? d.host().companion.rooms?.links[state.link] : undefined;
      // The picked joint's, with the room's it is of.
      return link && link.ends.some((e) => 'room' in e && rooms.includes(e.room)) ? [...rooms, state.link!] : rooms;
    }, again);
    this.element = this.parts.element;
  }
  says(_room: RoomListRow): string | null {
    const { states } = this.parts;
    const n = changedIn(states);
    return n ? TEXT.interior.card.yours.said(n) : states.some((o) => o.state === 'not-made-here') ? TEXT.interior.kept.notMade : null;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.parts.update(what);
  }
  dispose(): void {
    this.parts.dispose();
  }
}
export const yoursRow: MakeRow = (d, again) => new YoursRow(d, again);
