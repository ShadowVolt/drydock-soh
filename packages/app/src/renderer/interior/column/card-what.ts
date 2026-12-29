// SPDX-License-Identifier: MIT
// The card's "Shape": what a pull was taken for and what it could be instead; room or hallway; what one sees; where people can be; and what is done with its shape: a
// hallway's way, its place, its scale, Split, Try a Ship in It, and saving it. Of a room that is all of a hull part's inside also its inner walls, what one sees without them,
// and how far from the hull people stop.
import * as api from '@drydock-soh/core/api';
import type { InteriorAction } from '../../../shared/interior-menu';
import { isFound, nowOf, roomRefOf, type RoomId, type RoomListRow, type RoomView } from '../../../shared/interior-protocol';
import type { Settings } from '../../../shared/ipc';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import { reportRefusal } from '../../workspaces';
import { formatLength, parseLength } from '../../units';
import { rowOf } from '../../view/part-rows';
import { changeSettings } from '../app-settings';
import type { InteriorDeps } from '../deps';
import { button, Check, Choice, field, gray, lengthText, shared, TypedField } from '../fields';
import { Follower } from '../follow';
import { roomOfGrab } from '../hands/held';
import { Choice as Seg } from '../joint-form';
import { picturesOf } from '../new-room';
import { commitRooms, inTurn, isFilled, NEAR_HULL_FT, staysWithHull } from '../room-edits';
import { RoomLook } from '../room-look';
import { SavedRooms } from '../saved-rooms';
import type { InteriorChange } from '../state';
import type { CardRow, MakeRow } from './card-row';
import { listOf, keepTrack, ofAll, recordOf, same, setRooms, SURFACES, waiting, type Surface } from './room-set';
import { isModel, modelOf, WalkedFit } from './walked-fit';
import { WayForm } from './way-form';

type Pictures = Settings['newRoomPictures'];
type Axis = 0 | 1 | 2;
type People = 'same' | 'own' | 'nowhere';

/** Where people can be in a room, by its record. */
export function peopleIn(r: Pick<api.RoomRecord, 'seen' | 'walked'>): People {
  const { seen, walked } = r;
  if (walked === null) return 'nowhere';
  if (walked === 'seen') return 'same';
  // A model has no floor of its own to go by: where people can be is fitted to it, and goes with it. So it is with a hull part's inside.
  return isFilled(walked) || (walked.kind === 'fit' && isModel(seen)) ? 'same' : 'own';
}

/** Whether a room was made of one hull part before all of the part's inside could be one: Refit Walkable Space gives it that. */
export function fittedToHull(d: api.Design, { seen, walked, gravity }: Pick<api.RoomRecord, 'seen' | 'walked' | 'gravity'>): boolean {
  if (seen.kind !== 'parts' || walked === null || walked === 'seen' || walked.kind !== 'fit') return false;
  const [part, more] = seen.ids;
  return part !== undefined && more === undefined && String(walked.of) === String(part) && rowOf(d, part)?.type === api.PART_TYPES.Hull && gravity.every((a) => a.mode === 'on' && a.down.kind === 'flat');
}

/** How far people stay from the hull in a room of a hull part, or one that is trimmed to the hull, where nothing set is the core's own distance ('auto'); null for any other room. */
export function insetOf(r: api.RoomRecord): number | 'auto' | null {
  if (isFilled(r.walked)) return r.walked.insetFt;
  if (nowOf(r).atHull !== 'trim') return null;
  const set = r.extra?.hullInsetFt;
  return typeof set === 'number' ? set : 'auto';
}

/** What the card's first row says while it is closed: "Hallway", "Room, plain floor", "Room, a model, people: nowhere". */
export function whatWords(o: { readonly hallway: boolean | 'mixed'; readonly plain: readonly Surface[]; readonly model: boolean; readonly people: People | 'mixed'; readonly atHull?: api.RoomHull | 'mixed' }): string {
  const t = TEXT.interior.card;
  const low = (s: string): string => s.charAt(0).toLowerCase() + s.slice(1);
  const kind = o.hallway === 'mixed' ? t.differs : o.hallway ? t.kind.hallway : t.kind.room;
  const sees = o.plain.length === SURFACES.length ? null : o.plain.length ? listOf(o.plain.map((s) => low(t.sees[s]))) : o.model ? low(t.sees.model) : t.sees.said(low(t.sees.nothing));
  const hull = o.atHull === 'cut' || o.atHull === 'trim' ? low(t.hull[o.atHull]) : null;
  return [kind, sees, o.people === 'same' || o.people === 'mixed' ? null : t.people.said(low(t.people[o.people])), hull].filter((x) => x !== null).join(', ');
}

/** Ship-Z elevation of a room's floor, or null when the room has no directly editable floor plane. */
function currentFloorZ(view: Pick<RoomView, 'frame' | 'seen'>): number | null {
  const { frame, seen } = view;
  if (seen.kind === 'pieces' && seen.pieces.length > 0) {
    let best = Infinity;
    for (const p of seen.pieces) {
      if (!p.outline.length) continue;
      let cx = 0;
      let cy = 0;
      for (const c of p.outline) {
        cx += c.at[0];
        cy += c.at[1];
      }
      cx /= p.outline.length;
      cy /= p.outline.length;
      const localZ = p.floor.z + p.floor.x * cx + p.floor.y * cy;
      const shipZ = frame[8]! * cx + frame[9]! * cy + frame[10]! * localZ + frame[11]!;
      if (shipZ < best) best = shipZ;
    }
    return Number.isFinite(best) ? best : null;
  }
  if (seen.kind === 'body' && seen.body.points.length > 0) {
    const m = api.multiply(frame, seen.body.frame);
    let best = Infinity;
    for (const pt of seen.body.points) {
      const [x, y, z] = pt.at;
      const shipZ = m[8]! * x + m[9]! * y + m[10]! * z + m[11]!;
      if (shipZ < best) best = shipZ;
    }
    return Number.isFinite(best) ? best : null;
  }
  return null;
}

class WhatRow implements CardRow {
  readonly id = 'what';
  readonly element = el('div', 'room-panel');
  private readonly took = el('div', 'took');
  private readonly kind: Seg<'room' | 'hallway'>;
  private readonly surfaces: Readonly<Record<Surface, Check>>;
  private readonly seesRow: HTMLElement;
  private readonly sight: Check;
  private readonly seesModel = el('p', 'note', TEXT.interior.card.sees.model);
  private readonly pictures: Choice<Pictures>;
  private readonly pictureRow: HTMLElement;
  private readonly people: Seg<People>;
  private readonly atHull: Seg<api.RoomHull>;
  /** Of a hull part's inside: walls of its own, and in a line what one sees without them and how far from the hull people stop. */
  private readonly innerWalls: Check;
  private readonly regenWalls: HTMLButtonElement;
  private readonly genWalls: HTMLButtonElement;
  private readonly editWalked: HTMLButtonElement;
  private readonly inHull = el('p', 'note');
  private readonly inset: TypedField<string>;
  private readonly insetRow: HTMLElement;
  private readonly refit: HTMLButtonElement;
  private readonly space: Follower<'hullSpace'>;
  /** How far from the hull people stop at the most, in room `of`. */
  private stops: { readonly of: RoomId; readonly ft: number } | null = null;
  private readonly fit: WalkedFit;
  private readonly way: WayForm;
  private readonly place: readonly TypedField<RoomId>[];
  private readonly placeRow: HTMLElement;
  private readonly floorHeight: TypedField<string>;
  private readonly floorRow: HTMLElement;
  private readonly times: TypedField<RoomId>;
  private readonly scaleRow: HTMLElement;
  private readonly acts = el('div', 'buttons');
  private readonly actButtons: readonly (readonly [InteriorAction, HTMLButtonElement])[];
  private readonly saved: SavedRooms;
  private readonly held: ReturnType<typeof RoomLook.hold>;
  private readonly offs: readonly (() => void)[];
  /** What the picked slope could be made into, for the thing and the state of the design it was asked of. */
  private slopes: { readonly of: api.Grab; readonly mark: unknown; readonly can: readonly api.As[] } | null = null;

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    const [t, c, n] = [TEXT.interior.room, TEXT.interior.card, TEXT.interior.newRoom];
    this.held = RoomLook.hold(d, () => this.draw());
    this.kind = new Seg(c.rows.what, [['room', c.kind.room], ['hallway', c.kind.hallway]], (k) => void this.setHallway(k === 'hallway'), t.corridorTip);
    const surface = (s: Surface): Check => new Check(t[s === 'walls' ? 'sides' : s], (on) => void setRooms(d, this.held.look, (r) => ({ surfaces: { ...r.surfaces, [s]: on ? 'plain' : 'none' } }), t.label.set(t.setWhat[s])).then(() => this.draw()), c.sees[s]);
    this.surfaces = { floor: surface('floor'), walls: surface('walls'), ceiling: surface('ceiling') };
    const plain = el('div', 'checks');
    plain.append(...SURFACES.map((s) => this.surfaces[s].element));
    this.seesRow = field(c.sees.title, plain, c.sees.tip);
    this.seesModel.title = c.sees.modelTip;
    this.sight = new Check(c.who.sight, (on) => void setRooms(d, this.held.look, { sight: on }, t.label.set(t.setWhat.sight), false).then(() => this.draw()), t.sightTip);
    this.pictures = new Choice<Pictures>((v) => {
      // The next room is as the user wants this one.
      void changeSettings({ newRoomPictures: v });
      void setRooms(d, this.held.look, picturesOf(v), t.label.set(t.setWhat.pictures)).then(() => this.draw());
    });
    this.pictures.element.dataset.field = 'pictures';
    this.pictureRow = field(n.pictures, this.pictures.element, n.picturesCost);

    this.people = new Seg<People>(c.people.title, [['same', c.people.same], ['own', c.people.own], ['nowhere', c.people.nowhere]], (p) => void this.setPeople(p), `${c.people.tip} ${c.people.nowhereTip}`);
    this.atHull = new Seg<api.RoomHull>(c.hull.title, [['whole', c.hull.whole], ['cut', c.hull.cut], ['trim', c.hull.trim]], (h) => void setRooms(d, this.held.look, { atHull: h }, t.label.set(t.setWhat.atHull)).then(() => this.draw()), c.hull.tip);
    const h = TEXT.interior.shape;
    this.innerWalls = new Check(h.line, (on) => void setRooms(d, this.held.look, { innerWalls: on }, t.label.set(t.setWhat.innerWalls)).then(() => this.draw()), h.lineTip);
    const rp = TEXT.interior.roomPart;
    const runRegen = async (id: RoomId) => {
      const host = d.host();
      const rec = host.companion.rooms?.rooms[String(roomRefOf(id))];
      if (rec) {
        const res = await host.interior<'paintLost'>({ kind: 'paintLost', room: roomRefOf(id), surfaces: rec.surfaces, innerWalls: false });
        if (res.ok && res.found.length > 0) {
          const pick = await window.drydock.ask({ message: rp.paintedOverwriteAsk(rec.name), buttons: [rp.overwrite, rp.cancel], cancelId: 1 });
          if (pick !== 0) return;
        }
      }
      await commitRooms(d, rp.regenerateInnerWalls, [id], [api.regenerateInnerWalls(roomRefOf(id))]);
      this.draw();
    };
    this.regenWalls = button(rp.regenerateInnerWalls, () => {
      const [id] = d.state.rooms;
      if (id !== undefined) void runRegen(id);
    });
    this.regenWalls.title = rp.regenerateInnerWallsTip;
    this.genWalls = button(rp.generateInnerWalls, () => {
      const [id] = d.state.rooms;
      if (id !== undefined) void runRegen(id);
    });
    this.genWalls.title = rp.generateInnerWallsTip;
    this.editWalked = button(rp.editWalkableSpace, () => {
      const [id] = d.state.rooms;
      if (id === undefined) return;
      const voidPart = d.state.row(id)?.walked[0];
      if (voidPart === undefined) return;
      if (d.ctx.view.edit.on && d.ctx.view.edit.part !== voidPart) d.ctx.view.edit.toggle();
      d.ctx.selection.set([voidPart], true);
      if (!d.ctx.view.edit.on) d.ctx.view.edit.toggle();
    });
    this.editWalked.title = rp.editWalkableSpaceTip;
    this.inset = new TypedField<string>({
      placeholder: h.insetAuto,
      take: (text, of) => {
        const ft = parseLength(text, d.ctx.units());
        if (ft === null) return TEXT.units.notALength(text);
        const ids = of.split('\0').filter(Boolean);
        void inTurn(d, () => commitRooms(d, t.label.set(t.setWhat.inset), ids, ids.map((id) => api.setRoom(roomRefOf(id), { insetFt: ft }))))
          .catch((e: unknown) => reportRefusal(e, d.ctx.status))
          .then(() => this.draw());
        return null;
      },
    });
    this.insetRow = field(h.inset, this.inset.element);
    this.refit = button(h.refit, () => {
      const [id] = d.state.rooms;
      if (id !== undefined) void commitRooms(d, TEXT.interior.kept.label.refit, [id], [api.refitWalked(roomRefOf(id))], (notes) => notes.join(' ') || null).then(() => this.draw());
    });
    this.space = new Follower<'hullSpace'>({
      host: () => d.host(),
      ask: () => {
        const id = this.filledRoom();
        return id === null ? null : { kind: 'hullSpace', room: roomRefOf(id) };
      },
      got: (a) => {
        const of = this.filledRoom();
        this.stops = a && of !== null ? { of, ft: a.farthestFt } : null;
        this.draw();
      },
    });
    this.fit = new WalkedFit(d, () => this.showPeople(), () => d.state.openTool('walkedSpace', {}));
    this.way = new WayForm(d);

    const at = (axis: Axis): TypedField<RoomId> => new TypedField<RoomId>({
      take: (text, of) => {
        const ft = parseLength(text, d.ctx.units());
        if (ft === null) return TEXT.units.notALength(text);
        void inTurn(d, () => this.moveTo(of, axis, ft)).catch((e: unknown) => reportRefusal(e, d.ctx.status));
        return null;
      },
    });
    this.place = [at(0), at(1), at(2)];
    const xyz = el('div', 'place');
    (['x', 'y', 'z'] as const).forEach((a, i) => {
      const { input, element } = this.place[i]!;
      input.setAttribute('aria-label', `${t.place} ${t.axes[a]}`);
      input.placeholder = t.axes[a];
      xyz.append(element);
    });
    this.placeRow = field(t.place, xyz, t.placeTip);

    this.floorHeight = new TypedField<string>({
      take: (text, of) => {
        const ft = parseLength(text, d.ctx.units());
        if (ft === null) return TEXT.units.notALength(text);
        const ids = of.split('\0').filter(Boolean);
        if (!ids.length) return null;
        void inTurn(d, () => this.setFloorHeight(ids, ft)).catch((e: unknown) => reportRefusal(e, d.ctx.status));
        return null;
      },
    });
    this.floorHeight.input.setAttribute('aria-label', t.floorHeight);
    this.floorRow = field(t.floorHeight, this.floorHeight.element, t.floorHeightTip);

    this.times = new TypedField<RoomId>({
      take: (text, of) => {
        const by = Number(text.trim().replace(/^[×x]/i, ''));
        if (text.trim() === '' || !Number.isFinite(by) || by <= 0) return t.notAScale;
        void this.scale(of, by);
        return null;
      },
    });
    this.times.input.setAttribute('aria-label', t.scaleBy);
    const scales = el('div', 'buttons');
    const active = (by: number) => (): void => {
      const id = d.state.activeRoom;
      if (id !== null) void this.scale(id, by);
    };
    scales.append(button(t.half, active(0.5)), button(t.double, active(2)), this.times.element);
    this.scaleRow = field(t.scale, scales, t.scaleTip);

    this.actButtons = (['interior.splitRoom', 'interior.tryShip', 'interior.viewFromFloor'] as const).map((a) => [a, button(TEXT.actions[a], () => void d.ctx.actions.run(a, d.ctx.view.mode))]);
    this.acts.append(...this.actButtons.map(([, b]) => b));
    this.saved = new SavedRooms(d);
    this.offs = [d.ctx.view.onUnits(() => this.draw()), d.held.onChange(() => this.showTook()), () => this.held.drop()];
    this.space.changed();
    this.draw();
  }

  says(room: RoomListRow): string {
    const { d } = this;
    const { look } = this.held;
    const looks = d.state.rooms.every((id) => d.state.row(id)?.kind === 'look-only');
    const plain = SURFACES.filter((s) => ofAll(d, look, (r) => r.surfaces[s]) === 'plain');
    const model = this.seen(room.id);
    const atHull = ofAll(d, look, (r) => r.atHull);
    return whatWords({ hallway: ofAll(d, look, (r) => r.corridor) === 'mixed' ? 'mixed' : room.kind === 'corridor', plain, model: model !== null && isModel(model), people: looks ? 'nowhere' : this.peopleNow(), atHull });
  }

  update(what: ReadonlySet<InteriorChange>): void {
    this.held.look.update(what);
    this.saved.update(what);
    this.fit.update(what);
    if (what.has('design')) this.slopes = null;
    if (what.has('design') || what.has('rooms')) {
      this.stops = null;
      this.space.changed();
    }
    this.draw();
  }
  dispose(): void {
    this.flushTyped();
    for (const off of this.offs) off();
    this.saved.dispose();
    this.fit.dispose();
    this.space.stop();
    this.element.remove();
  }

  private flushTyped(): void {
    for (const f of this.place) f.enter();
    this.floorHeight.enter();
    this.inset.enter();
    this.times.enter();
  }
  /** The one picked room, when it is all of a hull part's inside. */
  private filledRoom(): RoomId | null {
    const [id, more] = this.d.state.rooms;
    const r = id !== undefined && more === undefined ? recordOf(this.d, id) : null;
    return r && isFilled(r.walked) ? id! : null;
  }
  /** A room's frame and space, by its record, or for a found one by the worker's answer. */
  private roomShape(id: RoomId): Pick<RoomView, 'frame' | 'seen' | 'walked'> | null {
    const rec = recordOf(this.d, id);
    if (rec) return rec;
    const { room } = this.held.look;
    return room?.id === id ? room : null;
  }
  /** What a room's walls enclose, by its record, or for a found one by the worker's answer. */
  private seen(id: RoomId): api.Space | null {
    return this.roomShape(id)?.seen ?? null;
  }

  // ------------------------------------------------------------------ what a pull was taken for

  private showTook(): void {
    const { d } = this;
    const [t, words] = [TEXT.interior.card, TEXT.interior.hands.as];
    const { made, picked, holding } = d.held;
    // While something is held its line at the pointer says it.
    const mine = made && made.others.length > 0 && !holding ? made : null;
    const more = mine ? [] : this.slopesOf(holding ? null : picked);
    this.took.hidden = !mine && !more.length;
    const make = (as: api.As, run: () => void): HTMLButtonElement => {
      const b = button(words[as], run);
      b.dataset.as = as;
      return b;
    };
    this.took.replaceChildren(
      ...(mine ? [el('p', 'what', `${t.tookFor}: ${words[mine.what]}`)] : []),
      ...(this.took.hidden ? [] : [el('span', 'name', t.orMake), ...(mine ? mine.others.map((as) => make(as, () => void d.instead(as))) : more.map((as) => make(as, () => void d.pull({ as }))))]),
    );
  }
  /** What the picked thing can be made into where it stands, without a pull: a slope into stairs or tiers, and stairs let down from a ledge. */
  private slopesOf(g: api.Grab | null): readonly api.As[] {
    if (!g || g.found || (g.held !== 'floor' && g.held !== 'edge' && g.held !== 'break') || roomOfGrab(g) !== this.d.state.activeRoom) return [];
    const host = this.d.host();
    if (this.slopes?.of !== g || this.slopes.mark !== host.mark) {
      const can = (['slope', 'stairs', 'tiers'] as const).filter((as) => {
        try {
          const m = api.pullMeans(host.design, host.companion, g, { as });
          // Nothing to go up or down: a slope is one already, and an edge would be left where it is.
          return m.why === null && m.what === as && m.feet > 0;
        } catch {
          return false; // the thing is of the design before, and is found again in a moment
        }
      });
      this.slopes = { of: g, mark: host.mark, can };
    }
    return this.slopes.can;
  }

  // ------------------------------------------------------------------ acting

  /** Room or hallway. A found one is read as a run while it is taken over, which only the taking over can do. */
  private async setHallway(on: boolean): Promise<void> {
    const { d } = this;
    const t = TEXT.interior.room;
    const { rooms } = d.state;
    if (on && rooms.length === 1 && isFound(rooms[0]!)) await keepTrack(d, 'corridor');
    else await setRooms(d, this.held.look, { corridor: on }, on ? t.label.hallway : t.label.roomAgain, true);
    this.draw();
  }

  private peopleNow(): People | 'mixed' {
    const { room } = this.held.look;
    const all = this.d.state.rooms.map((id) => {
      const r = recordOf(this.d, id) ?? (room?.id === id ? room : null);
      return r ? peopleIn(r) : null;
    });
    return all.length && all.every((p) => p !== null && p === all[0]) ? all[0]! : 'mixed';
  }
  private async setPeople(to: People): Promise<void> {
    const { d } = this;
    const t = TEXT.interior.space.label;
    const ids = d.state.rooms;
    if (to === this.peopleNow() && to !== 'own') return this.fit.leave();
    if (to === 'own') {
      this.fit.leave();
      return d.state.openTool('walkedSpace', {});
    }
    const seen = new Map(ids.flatMap((id) => {
      const s = this.seen(id);
      return s ? [[id, s] as const] : [];
    }));
    const [one] = ids;
    const record = ids.length === 1 ? recordOf(d, one!) : null;
    // What one sees of a hull part is all of its inside, and that is where people can be.
    if (to === 'same' && record?.seen.kind === 'hull' && record.seen.ids.length === 1) {
      this.fit.leave();
      await commitRooms(d, t.walls, [one!], [api.reshapeRoom(roomRefOf(one!), { inside: record.seen.ids[0]!, frame: record.frame })], (notes) => notes.join(' ') || null);
      return this.draw();
    }
    if (to === 'same' && record && modelOf(record)) return this.fit.fit({});
    this.fit.leave();
    // Among several a model stays as it is: its fit is looked at before it is taken.
    const rooms = [...seen].filter(([, s]) => to === 'nowhere' || !isModel(s));
    if (rooms.length) await commitRooms(d, to === 'nowhere' ? t.nowhere : t.walls, rooms.map(([id]) => id), rooms.map(([id, s]) => api.reshapeRoom(roomRefOf(id), { seen: s, walked: to === 'nowhere' ? null : 'seen' })));
    this.draw();
  }

  /** Moves a room to a typed place, its joints and what stands in it along with it, as a drag does. */
  private async moveTo(of: RoomId, axis: Axis, ft: number): Promise<boolean> {
    const { d } = this;
    const a = await d.host().interior<'room'>({ kind: 'room', room: roomRefOf(of) });
    if (!a.ok) {
      d.ctx.status('refused' in a ? a.refused : TEXT.interior.movedOn, 'warning');
      return false;
    }
    const by = ft - a.found.middle[axis];
    if (Math.abs(by) < 1e-4) return false;
    const m = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
    m[4 * axis + 3] = by;
    const made = await commitRooms(d, TEXT.interior.room.label.place, [of], [api.moveRooms([roomRefOf(of)], m as unknown as api.Mat4)]);
    this.draw();
    return made;
  }
  /** Moves the selected rooms' floor elevations to `targetZ` without moving their ceilings, in one undo step. */
  private async setFloorHeight(ids: readonly RoomId[], targetZ: number): Promise<boolean> {
    const { d } = this;
    const host = d.host();
    const edits: api.Edit[] = [];
    const changedRooms: RoomId[] = [];
    let alreadyAtTarget = false;
    for (const of of ids) {
      const a = await host.interior<'room'>({ kind: 'room', room: roomRefOf(of) });
      if (!a.ok) {
        d.ctx.status('refused' in a ? a.refused : TEXT.interior.movedOn, 'warning');
        return false;
      }
      const currentZ = currentFloorZ(a.found);
      if (currentZ === null) continue;
      const delta = targetZ - currentZ;
      if (Math.abs(delta) < 1e-4) {
        alreadyAtTarget = true;
        continue;
      }
      const ref = roomRefOf(of);
      if (a.found.seen.kind === 'pieces') {
        const fz = a.found.frame[10]!;
        if (Math.abs(fz) < 1e-3) continue;
        edits.push(api.resizeRoom(ref, 'floor', -delta / fz));
        changedRooms.push(of);
      } else if (a.found.seen.kind === 'body') {
        const body = a.found.seen.body;
        const m = api.multiply(a.found.frame, body.frame);
        const pts = new Map(body.points.map((p) => [p.id, p.at] as const));
        const candidates: { grab: api.Grab; z: number; ring: readonly number[] }[] = [];
        for (const area of body.areas) {
          const ring = area.ring.map((id) => pts.get(id)).filter((p): p is api.Vec3 => p !== undefined);
          if (!ring.length) continue;
          const avg = ring.reduce<[number, number, number]>((acc, p) => [acc[0] + p[0] / ring.length, acc[1] + p[1] / ring.length, acc[2] + p[2] / ring.length], [0, 0, 0]);
          const at: api.Vec3 = [
            m[0]! * avg[0] + m[1]! * avg[1] + m[2]! * avg[2] + m[3]!,
            m[4]! * avg[0] + m[5]! * avg[1] + m[6]! * avg[2] + m[7]!,
            m[8]! * avg[0] + m[9]! * avg[1] + m[10]! * avg[2] + m[11]!,
          ];
          const g = api.roomGrab(host.design, host.companion, { at, toward: [0, 0, 1], nearFt: 0.1, room: ref, of: `a${area.id}` });
          if (g?.held === 'floor') {
            candidates.push({ grab: g, z: at[2], ring: area.ring });
          }
        }
        if (!candidates.length) continue;
        candidates.sort((x, y) => Math.abs(x.z - currentZ) - Math.abs(y.z - currentZ) || x.z - y.z);
        const lowestZ = candidates[0]!.z;
        const usedPts = new Set<number>();
        let added = 0;
        for (const c of candidates) {
          if (Math.abs(c.z - lowestZ) > 1e-2) break;
          if (c.ring.some((id) => usedPts.has(id))) continue;
          for (const id of c.ring) usedPts.add(id);
          edits.push(api.pullRoom(c.grab, { by: [0, 0, delta], as: 'height' }));
          added++;
        }
        if (added > 0) changedRooms.push(of);
      }
    }
    if (!edits.length) {
      if (!alreadyAtTarget) d.ctx.status(TEXT.interior.room.noFlatFloor, 'warning');
      this.draw();
      return false;
    }
    const made = await commitRooms(d, TEXT.interior.room.label.floorHeight, changedRooms, edits);
    this.draw();
    return made;
  }

  /** Halves, doubles or scales a room for looks only, with what is in it. */
  private async scale(room: RoomId, by: number): Promise<void> {
    await commitRooms(this.d, TEXT.interior.room.label.scale, [room], [api.scaleRoom(roomRefOf(room), [by, by, by], { contents: true })]);
    this.draw();
  }

  // ------------------------------------------------------------------ drawing

  private showPeople(): void {
    // Drawing it first, as the fit is made in the constructor before the row is.
    if (!(this.people as unknown) || !(this.fit as unknown)) return;
    const now = this.peopleNow();
    this.people.show(this.fit.offers ? 'same' : now === 'mixed' ? null : now);
  }

  private draw(): void {
    const { d } = this;
    const { state } = d;
    const t = TEXT.interior.room;
    const ids = state.rooms;
    if (!ids.length) {
      this.flushTyped();
      return;
    }
    const { look } = this.held;
    const one = ids.length === 1 ? ids[0]! : null;
    const view: RoomView | null = one !== null && look.room?.id === one ? look.room : null;
    const looks = ids.every((id) => state.row(id)?.kind === 'look-only');
    const wait = waiting(d, look);
    this.showTook();
    const hallway = ofAll(d, look, (r) => r.corridor);
    this.kind.show(hallway === 'mixed' ? null : hallway ? 'hallway' : 'room');
    this.kind.el.title = one !== null && state.row(one)?.maybeCorridor ? `${t.maybeCorridor} ${t.corridorTip}` : t.corridorTip;
    for (const s of SURFACES) this.surfaces[s].show(same(ofAll(d, look, (r) => r.surfaces[s]), 'plain'), wait);
    const flat = ofAll(d, look, (r) => SURFACES.some((s) => r.surfaces[s] === 'plain')) !== false;
    const n = TEXT.interior.newRoom;
    this.pictures.show([{ value: 'own', label: n.ownPictures }, { value: 'walls', label: n.asWalls }, { value: 'plain', label: n.flat }], ofAll(d, look, (r): Pictures => (r.flatColor ? 'plain' : r.ownPictures ? 'own' : 'walls')), wait);
    this.sight.show(ofAll(d, look, (r) => r.sight), wait);
    this.showPeople();
    const hullMode = ofAll(d, look, (r) => r.atHull);
    this.atHull.show(hullMode === 'mixed' ? null : hullMode);
    this.way.show();
    const shape = one === null ? null : this.roomShape(one);
    const seen = shape?.seen ?? null;
    const byHull = shape !== null && staysWithHull(shape);
    const u = d.ctx.units();
    const kept = ids.flatMap((id) => recordOf(d, id) ?? []);
    const all = kept.length === ids.length;
    const filled = all && kept.every((r) => isFilled(r.walked));
    const h = TEXT.interior.shape;
    if (filled) {
      const walls = shared(kept, (r) => r.seen.kind !== 'hull');
      this.innerWalls.show(walls);
      setText(this.inHull, [walls === false ? h.seeThrough : '', one !== null && this.stops?.of === one ? h.stopsAt(formatLength(this.stops.ft, u)) : ''].filter(Boolean).join(' '));
    }
    const insets = all ? kept.map(insetOf) : [];
    const hasInset = insets.length > 0 && insets.every((x) => x !== null);
    if (hasInset) {
      const [first] = insets;
      this.inset.show(!insets.every((x) => x === first) ? TEXT.interior.card.differs : typeof first === 'number' ? lengthText(first, u) : '', ids.join('\0'));
      this.insetRow.title = h.insetTip(formatLength(NEAR_HULL_FT, u));
    } else this.inset.enter();
    const refits = one !== null && all && fittedToHull(d.host().design, kept[0]!);
    if (one !== null) {
      this.place.forEach((f, i) => f.show(view ? lengthText(view.middle[i]!, u) : '', one, view ? (byHull ? t.hullPlace : null) : t.reading));
      this.times.show('', one);
    } else {
      for (const f of this.place) f.enter();
      this.times.enter();
    }
    const shapes = ids.map((id) => this.roomShape(id));
    const showFloor = ids.length >= 1 && shapes.every((s) => s !== null && (s.seen.kind === 'pieces' || s.seen.kind === 'body'));
    if (showFloor) {
      const zs = shapes.map((s) => currentFloorZ(s!));
      const valid = zs.every((z): z is number => z !== null);
      const allSame = valid && zs.every((z) => Math.abs(z - zs[0]!) <= 1e-3);
      const floorText = !valid ? '' : allSame ? lengthText(zs[0]!, u) : TEXT.interior.card.differs;
      this.floorHeight.show(floorText, ids.join('\0'), null);
    } else {
      this.floorHeight.enter();
    }
    for (const [a, b] of this.actButtons) {
      const can = d.ctx.actions.available(a, d.ctx.view.mode);
      gray(b, one === null ? t.oneRoom : can === true ? null : typeof can === 'string' ? can : '', TEXT.keymap[a].what);
    }
    const hasWalked = one !== null && (state.row(one)?.walked.length ?? 0) > 0;
    const canGenWalls = one !== null && !isFound(one);
    syncChildren(this.element, [
      this.took, ...(looks ? [] : [this.kind.el]), this.seesRow, ...(filled ? [this.innerWalls.element, ...(one !== null ? [this.regenWalls, ...(hasWalked ? [this.editWalked] : [])] : []), ...(this.inHull.textContent ? [this.inHull] : [])] : seen && isModel(seen) ? [this.seesModel] : canGenWalls ? [this.genWalls] : []), ...(flat ? [this.pictureRow] : []),
      // Plain walls stop sight by themselves.
      ...(ofAll(d, look, (r) => r.surfaces.walls) !== 'plain' ? [this.sight.element] : []),
      this.people.el, this.fit.element, ...(refits ? [this.refit] : []), ...(byHull ? [] : [this.atHull.el]), ...(hasInset ? [this.insetRow] : []), this.way.el,
      ...(one !== null ? [this.placeRow] : []), ...(showFloor ? [this.floorRow] : []), ...(looks && one !== null ? [this.scaleRow] : []), ...(one !== null ? [this.acts] : []), this.saved.element,
    ]);
    this.again();
  }
}

export const whatRow: MakeRow = (d, again) => new WhatRow(d, again);
