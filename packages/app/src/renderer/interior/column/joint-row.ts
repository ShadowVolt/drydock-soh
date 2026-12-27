// SPDX-License-Identifier: MIT
// One joint on the card: a line that opens, what became of it when it came apart with the ways to mend it, and what can be changed of it. A lift has its stops there, and a way
// in what it is built with.
import * as api from '@drydock-soh/core/api';
import type { LinkView, RoomId } from '../../../shared/interior-protocol';
import { col, dot, outlineSize, resized, shifted } from '../../../shared/joint-math';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import { commitEditsOrReport } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { button, type Field, form, lengthField, Lines, row, shown, Switch, type Tone } from '../joint-form';
import { commitJoint, linkRecord } from '../joint-record';
import { EntranceBody } from './entrance-body';
import { gapOffer, whereTo } from './join-rooms';
import type { LiftBody } from './lift-body';
import { recordOf } from './room-set';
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

/** Returns the Window part owned by a wall window link (either `r.part` or its `glass` part in `r.parts`). */
function windowPartOf(design: api.Design, r: api.RoomLink | undefined): number | null {
  if (!r) return null;
  if (r.part !== null && api.getPart(design, r.part)?.type === api.PART_TYPES.Window) return r.part;
  for (const p of r.parts) {
    if (p.part !== null && api.getPart(design, p.part)?.type === api.PART_TYPES.Window) return p.part;
  }
  return null;
}

/** Returns any editable mesh/window part owned by a portal link (window glass, opening lining, or frame). */
function editablePartOf(design: api.Design, r: api.RoomLink | undefined): number | null {
  if (!r) return null;
  const win = windowPartOf(design, r);
  if (win !== null) return win;
  const ok = (id: number): boolean => {
    const t = api.getPart(design, id)?.type;
    return t === api.PART_TYPES.Hull || t === api.PART_TYPES.Mesh || t === api.PART_TYPES.Window;
  };
  if (r.part !== null && ok(r.part)) return r.part;
  for (const p of r.parts) {
    if (p.part !== null && ok(p.part)) return p.part;
  }
  return null;
}

/** One joint: a line that opens, and what can be changed of it. */
export class JointRow {
  readonly el = el('section', 'joint');
  private readonly head = button('', () => this.toggle(), 'joint-head');
  private readonly badge = el('span', 'kind-badge');
  private readonly badgeRow = el('div', 'kind-badge-row');
  private readonly lines = new Lines();
  private readonly offers = el('div', 'seg');
  private readonly offerButtons = new Map<string, HTMLButtonElement>();
  private readonly width: Field<number>;
  private readonly height: Field<number>;
  private readonly along: Field<number>;
  private readonly over: Field<number>;
  private readonly crew: Switch;
  /** Of an opening to space in a floor or a wall: whether people are kept from stepping off its rim. */
  private readonly rim: Switch;
  /** A door is a thing of its own in an opening: put in, or taken out with the opening left. */
  private readonly door: HTMLButtonElement;
  /** To the outside: a size of its own at the hull, with the way between the two lofted. */
  private readonly flares: Switch;
  private readonly hull: readonly [Field<number>, Field<number>];
  private readonly opacityInput = el('input');
  private readonly opacityText = el('span', 'unit');
  private readonly opacityRow: HTMLElement;
  private readonly editShape: HTMLButtonElement;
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
    this.rim = new Switch(T.rimBarrier, (hold) => this.set({ hold }), T.rimBarrierTip);
    const o = TEXT.interior.card.joined;
    this.flares = new Switch(o.flares, (on) => {
      const r = linkRecord(d, this.l.key);
      if (!r) return;
      const [w, h] = outlineSize(r.outline);
      // The same as at the room is no size of its own.
      this.set({ outer: on ? resized(r.outline, [w * WIDER, h * WIDER]) : r.outline });
    }, o.flaresTip);
    this.hull = [lengthField(units, o.hullWidth, (v) => this.atHull(0, v), { least: 0.5 }), lengthField(units, o.hullHeight, (v) => this.atHull(1, v), { least: 0.5 })];
    this.opacityInput.type = 'range';
    this.opacityInput.min = '0';
    this.opacityInput.max = '100';
    this.opacityInput.step = '1';
    this.opacityInput.dataset.field = 'windowOpacity';
    this.opacityInput.setAttribute('aria-label', o.opacity);
    this.opacityInput.addEventListener('input', () => {
      const pct = Math.max(0, Math.min(100, Math.round(Number(this.opacityInput.value))));
      if (Number.isFinite(pct)) setText(this.opacityText, `${pct}%`);
    });
    this.opacityInput.addEventListener('change', () => {
      this.opacityInput.blur();
      const pct = Math.max(0, Math.min(100, Math.round(Number(this.opacityInput.value))));
      if (!Number.isFinite(pct)) return;
      void this.setWindowOpacity(pct / 100);
    });
    const opacityControl = el('span', 'range-row');
    opacityControl.append(this.opacityInput, this.opacityText);
    this.opacityRow = row(o.opacity, opacityControl);
    this.editShape = button(o.editShape, () => this.editWindowShape());
    this.editShape.title = o.editShapeTip;
    this.editShape.dataset.action = 'editWindowShape';
    this.door = button('', () => this.set({ door: this.l.kind === 'door' ? 'none' : {} }));
    const remove = button(T.remove, () => void commitJoint(d, T.label.remove, this.l.rooms, [this.l.planned ? api.unmarkEntrance(this.l.key) : api.removeRoomLink(this.l.key)]));
    this.body = form(this.width, this.height, this.along, this.over, this.crew, this.rim, this.flares, ...this.hull, this.opacityRow, this.editShape, this.door, remove);
    this.badgeRow.append(this.badge);
    this.el.append(this.head, this.badgeRow, this.lines.el, this.offers, this.lift, this.body);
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
    this.badgeRow.hidden = !open || !r;
    if (!open || !r) return;
    const kb = TEXT.interior.room.kindBadge;
    const isEdited = r.parts.some((p) => p.whose === 'user' || p.surfaces?.some((s) => s.whose === 'user'));
    setText(this.badge, isEdited ? kb.editedMesh : kb.autoPortal);
    this.badge.title = isEdited ? kb.editedPortalTip : kb.autoPortalTip;
    this.badge.classList.toggle('auto', !isEdited);
    this.badge.classList.toggle('edited', isEdited);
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
    // Nobody falls out through a ceiling, and only an opening without a door or a window has a rim.
    const room0 = l.rooms[0] ?? null;
    const record = room0 === null ? null : recordOf(this.d, room0);
    const up: api.Vec3 = record ? col(record.frame, 2) : [0, 0, 1];
    this.rim.show(r.parts.some((p) => p.key === 'rim'));
    shown(this.rim, outside && l.kind === 'opening' && !l.planned && dot(col(l.at[0]!, 2), up) > -0.5);
    const outer = outerOf(r);
    const flared = outer !== null && !sameSize(outer, r.outline);
    this.flares.show(flared);
    shown(this.flares, outside);
    this.hull.forEach((f, i) => {
      f.show(flared ? outlineSize(outer)[i]! : null, l.key);
      shown(f, outside && flared);
    });
    const design = this.d.host().design;
    const winPart = l.kind === 'window' ? windowPartOf(design, r) : null;
    const editPart = editablePartOf(design, r);
    shown(this.opacityRow, winPart !== null);
    shown(this.editShape, editPart !== null);
    if (winPart !== null) {
      const faces = api.facesOf(design, winPart);
      const opacity = faces.length ? (api.faceAttributes(faces[0]!).opacity ?? 1) : 1;
      const pct = Math.round(opacity * 100);
      this.opacityInput.value = String(pct);
      setText(this.opacityText, `${pct}%`);
    }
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
  private async setWindowOpacity(opacity: number): Promise<void> {
    const part = windowPartOf(this.d.host().design, linkRecord(this.d, this.l.key));
    if (part === null) return;
    const err = await commitEditsOrReport(
      this.d.host(),
      TEXT.interior.card.joined.labelOpacity,
      () => [api.setFaceAttributes(part, 'all', { opacity })],
      this.d.ctx.status,
    );
    if (err !== null) this.again();
  }
  private editWindowShape(): void {
    const part = editablePartOf(this.d.host().design, linkRecord(this.d, this.l.key));
    if (part === null) return;
    this.d.ctx.selection.set([part]);
    if (!this.d.ctx.view.edit.on) this.d.ctx.view.edit.toggle();
  }
}
