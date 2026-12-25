// SPDX-License-Identifier: MIT
// What a change to a room will cost the game, asked before it is made: each list of edits is run on a trial in the document
// worker, one at a time, and its counts stand beside those of now. The game's memory and the number of parts a design can
// have are what a ship runs out of first, so both are said for the whole ship too. No edit here makes a palette slot.
import * as api from '@drydock-soh/core/api';
import { isFound, type RoomCost, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { InteriorDeps } from './deps';
import { ToolForm } from './tool-form';

/** More patches than this, and a room starts as a space for players (core-rs rust/src/interior/costs.rs, PLAYER_SPACE_PATCHES). */
export const PLAYER_SPACE_PATCHES = 24;
/** A step often comes with others behind it: the counts are asked for again once the design has been still this long. */
const REST_MS = 250;

/** The cost line: walked parts, their faces, path segments and bytes; with `was`, before and after; `line` says whose. */
export function costWords(now: api.GameLoad, was?: api.GameLoad, line: (counts: string) => string = TEXT.interior.space.cost.line): string {
  const t = TEXT.interior.space.cost;
  const item = (n: string, before: string | null): string => (before === null || before === n ? n : t.instead(n, before));
  const count = (of: 'walkedParts' | 'walkedFaces' | 'pathSegments'): string => {
    const same = was === undefined || was[of] === now[of];
    return item(t[of](now[of]), same ? null : t.number(was[of]));
  };
  return line([count('walkedParts'), count('walkedFaces'), count('pathSegments'), item(t.bytes(now.bytes), was ? t.bytes(was.bytes) : null)].join(', '));
}

/** What the whole ship takes of the game's memory and of the parts a design can have, now or once a change is made. */
export function shipWords(ship: api.GameLoad, change: boolean): string {
  const t = TEXT.interior.space.cost;
  const line = (change ? t.shipThen : t.shipNow)(t.bytes(ship.bytes), t.share(ship.bytesShare), t.share(ship.partsShare));
  return overLimit(ship) ? `${line} ${t.over}` : line;
}
const overLimit = (ship: api.GameLoad): boolean => ship.bytesShare > 1 || ship.partsShare > 1;

/** The counts of some lists of edits, as they come. */
export class CostBook {
  private readonly known = new Map<string, RoomCost | string>();
  private list: readonly { readonly key: string; readonly room: string; readonly edits: readonly api.Edit[] }[] = [];
  private running = false;
  private over = false;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private readonly off: () => void;

  /** `came`: an answer is here. */
  constructor(private readonly d: InteriorDeps, private readonly came: () => void) {
    // A drag has the worker to itself.
    this.off = d.previews.onShown((a) => {
      if (!a) this.soon();
    });
  }

  /** What `edits` leave the room at: the counts, core's refusal in its words, or null while they are on their way. */
  of(room: string, edits: readonly api.Edit[]): RoomCost | string | null {
    return this.known.get(keyOf(room, edits)) ?? null;
  }
  /** The lists to know now, the most wanted first, in place of those wanted before. */
  want(room: string, lists: readonly (readonly api.Edit[])[]): void {
    this.list = lists.map((edits) => ({ key: keyOf(room, edits), room, edits }));
    if (this.timer === undefined) void this.run();
  }
  /** Nothing is wanted: no room is shown. */
  forget(): void {
    this.list = [];
  }
  /** The design changed: every answer was about the one before. */
  clear(): void {
    this.known.clear();
    this.soon();
  }
  dispose(): void {
    this.over = true;
    clearTimeout(this.timer);
    this.off();
  }

  private soon(): void {
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      this.timer = undefined;
      void this.run();
    }, REST_MS);
  }

  private async run(): Promise<void> {
    if (this.running || this.over) return;
    this.running = true;
    try {
      while (!this.over && this.timer === undefined && !this.d.previews.now) {
        const q = this.list.find((x) => !this.known.has(x.key));
        if (!q) return;
        const host = this.d.host();
        const mark = host.mark;
        const a = await host.interior<'cost'>({ kind: 'cost', of: { room: q.room }, edits: api.handEdits(q.edits, host.companion) });
        if (this.over) return;
        if (this.d.host() !== host || host.mark !== mark) continue;
        // A step is on its way: `clear` follows it.
        if (!a.ok && !('refused' in a)) return;
        this.known.set(q.key, a.ok ? a.found : a.refused);
        this.came();
      }
    } catch (e) {
      console.warn('what a room costs could not be worked out', e);
    } finally {
      this.running = false;
    }
  }
}
const keyOf = (room: string, edits: readonly api.Edit[]): string => JSON.stringify([room, edits]);

/** A change to a room as its panel offers it: the edits its button makes, and what they cost. */
export interface Offer {
  readonly edits: readonly api.Edit[];
  /** The lists to ask the book for, so that `cost` comes. */
  readonly wants: readonly (readonly api.Edit[])[];
  /** Null while it is worked out; a string is core's refusal. */
  readonly cost: RoomCost | string | null;
  /** The change makes the room a space for players, and turns Crew use this off in the same step. */
  readonly players: boolean;
}

/** `edits` with what they cost. Core turns crew use off by itself in a room they cut into too many patches: that is said before. */
export function offerOf(book: CostBook, room: string, record: api.RoomRecord, edits: readonly api.Edit[]): Offer {
  const cost = book.of(room, edits);
  return { edits, wants: [[], edits], cost, players: record.crew && cost !== null && typeof cost !== 'string' && !cost.crew };
}

/** The one picked room, with its record; `record` null for a found room. Null with none or several picked. */
export function pickedRoom(d: InteriorDeps): { readonly id: RoomId; readonly record: api.RoomRecord | null } | null {
  const { rooms } = d.state;
  const id = rooms.length === 1 ? rooms[0]! : null;
  if (id === null) return null;
  if (isFound(id)) return { id, record: null };
  const all = d.host().companion.rooms?.rooms ?? {};
  return Object.hasOwn(all, id) ? { id, record: all[id]! } : null;
}

/** The rows of a panel, as a tool's are, with a look of their own: a tool's panel can be open beside it. */
export function panelForm(d: InteriorDeps): ToolForm {
  const form = new ToolForm(d, '');
  form.element.removeAttribute('id');
  form.element.className = 'interior-rows';
  form.element.replaceChildren();
  return form;
}

/** Whether the panel's group, or the card's row it stands in, is folded away: nothing is worked out for it then. */
export const foldedAway = (panel: HTMLElement): boolean => {
  const g = panel.closest<HTMLElement>('.grp, .card-row');
  return g !== null && (g.classList.contains('closed') || g.dataset.away !== undefined);
};
/** Calls `fn` when the panel's group is folded away, put away with its job, or opened. Answers what stops it. */
export function onFold(panel: HTMLElement, fn: () => void): () => void {
  if (typeof ResizeObserver === 'undefined') return () => undefined;
  let was = foldedAway(panel);
  const watch = new ResizeObserver(() => {
    const now = foldedAway(panel);
    if (now === was) return;
    was = now;
    fn();
  });
  watch.observe(panel);
  return () => watch.disconnect();
}

/** The rows on a room's cost, the same in each panel that changes it: the counts, the ship's, and why it is for players. */
export function costRows(form: ToolForm, now: () => RoomCost | string | null, offer: () => Offer | null, live: () => api.GameLoad | null): void {
  const t = TEXT.interior.space.cost;
  const known = (c: RoomCost | string | null | undefined): RoomCost | null => (c && typeof c !== 'string' ? c : null);
  const refusal = (): string | null => {
    const c = offer()?.cost ?? null;
    return typeof c === 'string' ? c : null;
  };
  form.words(() => {
    const [was, o, dragged] = [known(now()), offer(), live()];
    if (dragged) return costWords(dragged, was?.load);
    if (!o) return was ? costWords(was.load) : '';
    const after = known(o.cost);
    return refusal() ?? (after && was ? costWords(after.load, was.load) : t.counting);
  }, () => (refusal() === null ? 'note' : 'problem'));
  (form.element.lastElementChild as HTMLElement).title = t.tip;
  const ship = (): api.GameLoad | null => (live() ? null : (known(offer() ? offer()!.cost : now())?.ship ?? null));
  form.words(() => {
    const s = ship();
    return s ? shipWords(s, offer() !== null) : '';
  }, () => {
    const s = ship();
    return s && overLimit(s) ? 'problem' : 'note';
  });
  form.words(() => (offer()?.players ? t.players(known(offer()!.cost)?.patches ?? null) : ''));
}

/** Why an offer can't be taken yet, or true: nothing is applied before its cost is shown. */
export function canTake(o: Offer): true | string {
  return o.cost === null ? TEXT.interior.space.cost.counting : typeof o.cost === 'string' ? o.cost : true;
}
