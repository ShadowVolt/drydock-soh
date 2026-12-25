// SPDX-License-Identifier: MIT
// The card's "Cost": its triangles, its memory and the share of what the game can take, its images with how many other rooms share each, the parts Drydock keeps
// hidden, how often the game draws what stands in it, and what its walked space costs, which goes along with whatever is being dragged. Of several rooms it has their sum. The figures are core's roomCosts, asked again after each step.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { el, syncChildren } from '../../systems/dom';
import { costRows, CostBook, foldedAway, panelForm } from '../costs';
import type { InteriorDeps } from '../deps';
import type { CardRow, MakeRow } from './card-row';
import { recordOf } from './room-set';
import { Follower } from '../follow';
import type { InteriorChange } from '../state';
import type { ToolForm } from '../tool-form';

/** A room's share of the memory limit as it is marked: under 2% plain, 2 to 10% marked, over 10% with a note. */
export function costMark(share: number): 'plain' | 'marked' | 'note' {
  return share > 0.1 ? 'note' : share >= 0.02 ? 'marked' : 'plain';
}

/** What several rooms cost together. An image two of them share counts once, as the game holds it once. */
export function costOfAll(all: readonly api.RoomCost[]): { readonly triangles: number; readonly bytes: number; readonly share: number; readonly parts: number; readonly faces: number } {
  const sum = (read: (c: api.RoomCost) => number): number => all.reduce((s, c) => s + read(c), 0);
  return { triangles: sum((c) => c.triangles), bytes: sum((c) => c.bytes), share: sum((c) => c.share), parts: sum((c) => c.hidden.parts), faces: sum((c) => c.hidden.faces) };
}

/** The section's lines. */
export function costLines(c: api.RoomCost): readonly string[] {
  const t = TEXT.interior.cost;
  return [
    t.triangles(c.triangles),
    t.memory(TEXT.interior.space.cost.bytes(c.bytes), TEXT.interior.space.cost.share(c.share)),
    ...c.images.map((i) => t.image(i.slot, TEXT.interior.space.cost.bytes(i.bytes), i.sharedWith)),
    t.hidden(c.hidden.parts, c.hidden.faces),
    t.drawn(c.drawnTimes),
  ];
}

class CostRow implements CardRow {
  readonly id = 'cost';
  readonly element = el('div');
  private costs: readonly api.RoomCost[] = [];
  private readonly follower: Follower<'roomCosts'>;
  private readonly lines = el('div', 'room-cost');
  private readonly walks: ToolForm;
  private readonly book: CostBook;
  private live: api.GameLoad | null = null;
  private readonly offShown: () => void;

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    const got = (costs: readonly api.RoomCost[]): void => {
      this.costs = costs;
      this.draw();
    };
    this.follower = new Follower<'roomCosts'>({ host: () => d.host(), ask: () => (d.state.rooms.length ? { kind: 'roomCosts' } : null), got, failed: () => got([]) });
    this.book = new CostBook(d, () => this.draw());
    this.walks = panelForm(d);
    costRows(this.walks, () => (this.room() === null ? null : this.book.of(this.room()!, [])), () => null, () => this.live);
    this.element.append(this.lines, this.walks.element);
    this.offShown = d.previews.onShown((a) => {
      const live = a?.figures?.load ?? null;
      if (live === this.live) return;
      this.live = live;
      this.draw();
    });
    this.follower.changed();
    this.draw();
  }

  /** The one picked room Drydock keeps, whose walked space is counted. */
  private room(): string | null {
    const { rooms } = this.d.state;
    return rooms.length === 1 && recordOf(this.d, rooms[0]!) && Object.hasOwn(this.d.host().companion.rooms!.rooms, rooms[0]!) ? rooms[0]! : null;
  }
  private mine(): readonly api.RoomCost[] {
    const { rooms } = this.d.state;
    return this.costs.filter((c) => c.room !== null && rooms.includes(c.room));
  }
  says(): string | null {
    const mine = this.mine();
    if (!mine.length) return null;
    const c = costOfAll(mine);
    return TEXT.interior.cost.closed(TEXT.interior.space.cost.bytes(c.bytes), TEXT.interior.space.cost.share(c.share));
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) {
      this.costs = [];
      this.book.clear();
    }
    if (what.has('rooms') || what.has('view') || what.has('design')) this.follower.changed();
    this.draw();
  }
  dispose(): void {
    this.follower.stop();
    this.offShown();
    this.book.dispose();
    this.walks.dispose();
    this.element.remove();
  }

  private draw(): void {
    const mine = this.mine();
    const [one] = mine;
    const t = TEXT.interior.cost;
    const room = this.room();
    if (room !== null && !foldedAway(this.element)) this.book.want(room, [[]]);
    else this.book.forget();
    this.walks.show();
    if (!one) syncChildren(this.lines, []);
    else {
      const all = costOfAll(mine);
      const mark = costMark(all.share);
      const words = mine.length === 1 ? costLines(one) : [t.triangles(all.triangles), t.memory(TEXT.interior.space.cost.bytes(all.bytes), TEXT.interior.space.cost.share(all.share)), t.hidden(all.parts, all.faces)];
      const lines = words.map((text) => el('p', 'note', text));
      if (mark !== 'plain') lines[1]!.className = mark === 'note' ? 'refused' : 'marked';
      syncChildren(this.lines, [...lines, ...(mark === 'note' ? [el('p', 'note', t.large)] : [])]);
    }
    this.again();
  }
}
export const costRow: MakeRow = (d, again) => new CostRow(d, again);
