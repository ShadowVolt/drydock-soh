// SPDX-License-Identifier: MIT
// One joint on the card: a line that opens, what became of it when it came apart with the ways to mend it, and what can be changed of it. A lift has its stops there, and a way
// in what it is built with.
import * as api from '@drydock-soh/core/api';
import type { LinkView, RoomId } from '../../../shared/interior-protocol';
import { outlineSize, resized, shifted } from '../../../shared/joint-math';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import type { InteriorDeps } from '../deps';
import { button, type Field, form, lengthField, Lines, shown, Switch, type Tone } from '../joint-form';
import { commitJoint, linkRecord } from '../joint-record';
import { EntranceBody } from './entrance-body';
import { gapOffer, whereTo } from './join-rooms';
import type { LiftBody } from './lift-body';
import { wayWords } from './rooms-list';

const T = TEXT.interior.links;

/** The outline of a joint at the hull, where somebody set one: the core keeps it among the link's further fields (core-rs rust/src/interior/outer.rs). */
export function outerOf(r: Pick<api.RoomLink, 'extra'>): readonly api.Corner[] | null {
  const o = r.extra?.outer;
  return Array.isArray(o) && o.length > 2 ? (o as readonly api.Corner[]) : null;
}
const sameSize = (a: readonly api.Corner[], b: readonly api.Corner[]): boolean => {
  const [x, y] = [outlineSize(a), outlineSize(b)];
  return Math.abs(x[0] - y[0]) < 1e-6 && Math.abs(x[1] - y[1]) < 1e-6;
};
/** How much larger an opening starts out at the hull, when it is to have a size of its own there. */
const WIDER = 1.5;

/** What becomes of a joint when its room moves. */
function followWords(d: InteriorDeps, l: LinkView): string {
  if (l.kind === 'lift') return T.follows.stop;
  if (l.kind === 'ladder' || l.kind === 'stairs' || l.kind === 'slope') return T.follows.steps;
  if (l.rooms.filter((r) => r !== null).length < 2) return T.follows.along;
  return l.rooms.some((r) => r !== null && d.state.row(r)?.kind === 'corridor') ? T.follows.stretches : T.follows.apart;
}

/** One joint: a line that opens, and what can be changed of it. */
export class JointRow {
  readonly el = el('section', 'joint');
  private readonly head = button('', () => this.toggle(), 'joint-head');
  private readonly lines = new Lines();
  private readonly offers = el('div', 'seg');
  private readonly offerButtons = new Map<string, HTMLButtonElement>();
  private readonly width: Field<number>;
  private readonly height: Field<number>;
  private readonly along: Field<number>;
  private readonly over: Field<number>;
  private readonly crew: Switch;
  /** A door is a thing of its own in an opening: put in, or taken out with the opening left. */
  private readonly door: HTMLButtonElement;
  /** To the outside: a size of its own at the hull, with the way between the two lofted. */
  private readonly flares: Switch;
  private readonly hull: readonly [Field<number>, Field<number>];
  private readonly body: HTMLElement;
  /** A lift's stops and car; the list has one, as one joint is open at a time. */
  private readonly lift = el('div');
  private entrance: EntranceBody | null = null;
  private l!: LinkView;
  private again: () => void = () => undefined;

  constructor(private readonly d: InteriorDeps, private readonly liftBody: LiftBody, private readonly toggled: (key: string) => void) {
    const units = (): ReturnType<InteriorDeps['ctx']['units']> => d.ctx.units();
    this.width = lengthField(units, T.width, (v) => this.size(0, v), { least: 0.5 });
    this.height = lengthField(units, T.height, (v) => this.size(1, v), { least: 0.5 });
    this.along = lengthField(units, T.along, (v) => this.move([v - this.l.seat!.wall!.alongFt, 0, 0]), { tip: T.alongTip });
    this.over = lengthField(units, T.over, (v) => this.move([0, v - this.l.seat!.overFt, 0]));
    this.crew = new Switch(T.crew, (crew) => this.set({ crew }), T.crewTip);
    const o = TEXT.interior.card.joined;
    this.flares = new Switch(o.flares, (on) => {
      const r = linkRecord(d, this.l.key);
      if (!r) return;
      const [w, h] = outlineSize(r.outline);
      // The same as at the room is no size of its own.
      this.set({ outer: on ? resized(r.outline, [w * WIDER, h * WIDER]) : r.outline });
    }, o.flaresTip);
    this.hull = [lengthField(units, o.hullWidth, (v) => this.atHull(0, v), { least: 0.5 }), lengthField(units, o.hullHeight, (v) => this.atHull(1, v), { least: 0.5 })];
    this.door = button('', () => this.set({ door: this.l.kind === 'door' ? 'none' : {} }));
    const remove = button(T.remove, () => void commitJoint(d, T.label.remove, this.l.rooms, [this.l.planned ? api.unmarkEntrance(this.l.key) : api.removeRoomLink(this.l.key)]));
    this.body = form(this.width, this.height, this.along, this.over, this.crew, this.flares, ...this.hull, this.door, remove);
    this.el.append(this.head, this.lines.el, this.offers, this.lift, this.body);
  }

  show(l: LinkView, room: RoomId | null, open: boolean): void {
    this.l = l;
    this.again = () => this.show(l, room, open);
    const r = linkRecord(this.d, l.key);
    this.el.dataset.gap = String(l.gap !== null);
    setText(this.head, l.kind === 'entrance' ? wayWords(l) : T.to(T.kinds[l.kind], whereTo(l, room)));
    this.head.setAttribute('aria-expanded', String(open));
    const lines: [string, Tone][] = [];
    if (l.gap) lines.push([T.gap(T.gaps[l.gap.why]), 'problem']);
    if (l.planned) lines.push([T.planned, 'plain']);
    if (open && !l.gap && !l.planned) lines.push([followWords(this.d, l), 'plain']);
    this.lines.show(lines);
    this.showOffers(l);
    if (l.kind === 'entrance' && !this.entrance) this.el.insertBefore((this.entrance = new EntranceBody(this.d)).el, this.body);
    this.entrance?.show(l, open);
    this.lift.hidden = !open || l.kind !== 'lift';
    if (!this.lift.hidden) {
      if (this.liftBody.element.parentElement !== this.lift) this.lift.append(this.liftBody.element);
      this.liftBody.show();
    }
    this.body.hidden = !open;
    if (!open || !r) return;
    const wall = l.kind === 'door' || l.kind === 'opening' || l.kind === 'window' || l.kind === 'entrance';
    const [w, h] = outlineSize(r.outline);
    for (const [f, v, on] of [
      [this.width, w, wall && !l.planned], [this.height, h, wall && !l.planned],
      [this.along, l.seat?.wall?.alongFt ?? null, !!l.seat?.wall], [this.over, l.seat?.overFt ?? null, !!l.seat],
    ] as const) {
      f.show(v, l.key);
      shown(f, on);
    }
    this.crew.show(l.crew);
    shown(this.crew, wall && l.kind !== 'window' && !l.planned);
    const outside = (l.kind === 'opening' || l.kind === 'window' || l.kind === 'door') && l.rooms.some((x) => x === null) && !l.gap;
    const outer = outerOf(r);
    const flared = outer !== null && !sameSize(outer, r.outline);
    this.flares.show(flared);
    shown(this.flares, outside);
    this.hull.forEach((f, i) => {
      f.show(flared ? outlineSize(outer)[i]! : null, l.key);
      shown(f, outside && flared);
    });
    const { doorIn, doorOut } = TEXT.interior.card.joined;
    setText(this.door, l.kind === 'door' ? doorOut : doorIn);
    shown(this.door, l.kind === 'door' || l.kind === 'opening');
  }

  private showOffers(l: LinkView): void {
    const all = l.offers.map((o) => {
      let b = this.offerButtons.get(o);
      if (!b) this.offerButtons.set(o, (b = button(T[o], () => this.take(o))));
      return b;
    });
    syncChildren(this.offers, all);
    this.offers.hidden = !all.length;
  }
  private take(o: LinkView['offers'][number]): void {
    const does = gapOffer(this.l, o);
    if ('tool' in does) return this.d.state.openTool(does.tool, does.with);
    void commitJoint(this.d, o === 'way' ? T.label.way : T.label.close, this.l.rooms, does.edits);
  }
  private toggle(): void {
    this.toggled(this.l.key);
  }
  private set(patch: api.RoomLinkPatch): void {
    void commitJoint(this.d, T.label.set, this.l.rooms, [api.setRoomLink(this.l.key, patch)]).then((made) => {
      // Refused, or the question about a found room closed: every field shows what the design has again.
      if (!made) this.again();
    });
  }
  private size(i: 0 | 1, ft: number): void {
    const r = linkRecord(this.d, this.l.key);
    if (!r) return;
    const now = outlineSize(r.outline);
    const outline = resized(r.outline, i === 0 ? [ft, now[1]] : [now[0], ft]);
    const outer = outerOf(r);
    // One that was set back to the room's size goes on having it.
    this.set({ outline, ...(outer && sameSize(outer, r.outline) ? { outer: outline } : {}) });
  }
  private atHull(i: 0 | 1, ft: number): void {
    const r = linkRecord(this.d, this.l.key);
    const outer = r && outerOf(r);
    if (!outer) return;
    const now = outlineSize(outer);
    this.set({ outer: resized(outer, i === 0 ? [ft, now[1]] : [now[0], ft]) });
  }
  private move(by: api.Vec3): void {
    this.set({ at: shifted(this.l.at[0]!, by) });
  }
}
