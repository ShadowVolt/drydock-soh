// SPDX-License-Identifier: MIT
// The card's "Crew Access": crew and players or players only, what that does, and what crew use would cost in paths; and a ceiling that is low on purpose.
import { roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import type { InteriorDeps } from '../deps';
import { Check } from '../fields';
import { Follower } from '../follow';
import { Choice as Seg } from '../joint-form';
import { RoomLook } from '../room-look';
import type { InteriorChange } from '../state';
import type { CardRow, MakeRow } from './card-row';
import { nowOfRoom, ofAll, setRooms, waiting } from './room-set';

/** What the closed row says: "Everyone", "Players only, crawlspace". */
export function whoWords(crew: boolean | 'mixed', crawl: boolean | 'mixed'): string {
  const { who, differs } = TEXT.interior.card;
  return [crew === 'mixed' ? differs : crew ? who.everyone : who.players, ...(crawl === true ? [who.crawl.toLowerCase()] : [])].join(', ');
}

class WhoRow implements CardRow {
  readonly id = 'who';
  readonly element = el('div', 'room-panel');
  private readonly crew: Seg<'everyone' | 'players'>;
  private readonly does = el('p', 'note');
  private readonly cost = el('p', 'note');
  private readonly crawl: Check;
  private readonly held: ReturnType<typeof RoomLook.hold>;
  /** What turning crew use on would cost is asked only for a room where it is off. */
  private readonly segmentsOf: Follower<'crewSegments'>;
  private segments: { readonly id: RoomId; readonly n: number } | null = null;
  private asked: RoomId | null = null;

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    const [t, w] = [TEXT.interior.room, TEXT.interior.card.who];
    this.held = RoomLook.hold(d, () => this.draw());
    const { look } = this.held;
    const set = (key: 'crew' | 'crawl') => (on: boolean): void => void setRooms(d, look, { [key]: on }, t.label.set(t.setWhat[key]), true).then(() => this.draw());
    this.crew = new Seg(w.title, [['everyone', w.everyone], ['players', w.players]], (k) => set('crew')(k === 'everyone'), t.crewTip);
    this.crawl = new Check(w.lowOnPurpose, set('crawl'), t.crawlTip);
    this.segmentsOf = new Follower<'crewSegments'>({
      host: () => d.host(),
      ask: () => {
        const room = this.alone();
        this.asked = room !== null && nowOfRoom(d, look, room)?.crew === false && d.state.row(room)?.kind !== 'look-only' ? room : null;
        return this.asked === null ? null : { kind: 'crewSegments', room: roomRefOf(this.asked) };
      },
      got: (n) => {
        this.segments = this.asked === null ? null : { id: this.asked, n };
        this.draw();
      },
      failed: () => undefined,
    });
    this.segmentsOf.changed();
    this.draw();
  }

  says(): string | null {
    const { state } = this.d;
    if (state.rooms.every((id) => state.row(id)?.kind === 'look-only')) return TEXT.interior.card.who.nobody;
    const { look } = this.held;
    return waiting(this.d, look) ?? whoWords(ofAll(this.d, look, (r) => r.crew), ofAll(this.d, look, (r) => r.crawl));
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.held.look.update(what);
    if (what.has('rooms') || what.has('design') || what.has('view')) this.segmentsOf.changed();
    this.draw();
  }
  dispose(): void {
    this.segmentsOf.stop();
    this.held.drop();
    this.element.remove();
  }

  private alone(): RoomId | null {
    return this.d.state.rooms.length === 1 ? this.d.state.rooms[0]! : null;
  }
  private draw(): void {
    const { d } = this;
    const { look } = this.held;
    const looks = d.state.rooms.every((id) => d.state.row(id)?.kind === 'look-only');
    const wait = waiting(d, look);
    const crew = ofAll(d, look, (r) => r.crew);
    this.crew.show(crew === 'mixed' ? null : crew ? 'everyone' : 'players');
    setText(this.does, crew === 'mixed' ? '' : TEXT.interior.card.who.does[crew ? 'everyone' : 'players']);
    this.does.hidden = crew === 'mixed';
    const n = this.segments?.id === this.alone() && crew === false ? this.segments!.n : null;
    setText(this.cost, n === null ? '' : TEXT.interior.room.crewCost(n));
    this.cost.hidden = n === null;
    this.crawl.show(ofAll(d, look, (r) => r.crawl), wait);
    syncChildren(this.element, looks ? [] : [this.crew.el, this.does, this.cost, this.crawl.element]);
    this.again();
  }
}
export const whoRow: MakeRow = (d, again) => new WhoRow(d, again);
