// SPDX-License-Identifier: MIT
// The card's "Shape": what a pull was taken for and what it could be instead; room or hallway; what one sees; where people can be; and what is done with its shape: a
// hallway's way, its place, its scale, Split, Try a Ship in It, and saving it.
import * as api from '@drydock-soh/core/api';
import type { InteriorAction } from '../../../shared/interior-menu';
import { isFound, roomRefOf, type RoomId, type RoomListRow, type RoomView } from '../../../shared/interior-protocol';
import type { Settings } from '../../../shared/ipc';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import { reportRefusal } from '../../workspaces';
import { parseLength } from '../../units';
import { changeSettings } from '../app-settings';
import type { InteriorDeps } from '../deps';
import { button, Check, Choice, field, gray, lengthText, TypedField } from '../fields';
import { roomOfGrab } from '../hands/held';
import { Choice as Seg } from '../joint-form';
import { picturesOf } from '../new-room';
import { commitRooms, inTurn } from '../room-edits';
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
  // A model has no floor of its own to go by: where people can be is fitted to it, and goes with it.
  return walked.kind === 'fit' && isModel(seen) ? 'same' : 'own';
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
    this.draw();
  }
  dispose(): void {
    this.flushTyped();
    for (const off of this.offs) off();
    this.saved.dispose();
    this.fit.dispose();
    this.element.remove();
  }

  private flushTyped(): void {
    for (const f of this.place) f.enter();
    this.floorHeight.enter();
    this.times.enter();
  }
  /** A room's frame and space, by its record, or for a found one by the worker's answer. */
  private roomShape(id: RoomId): Pick<RoomView, 'frame' | 'seen'> | null {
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
    const by = ft - a.found.frame[4 * axis + 3]!;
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
    const seen = one === null ? null : this.seen(one);
    const u = d.ctx.units();
    if (one !== null) {
      const stays = seen?.kind === 'hull' ? t.hullPlace : null;
      this.place.forEach((f, i) => f.show(view ? lengthText(view.frame[4 * i + 3]!, u) : '', one, view ? stays : t.reading));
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
    syncChildren(this.element, [
      this.took, ...(looks ? [] : [this.kind.el]), this.seesRow, ...(seen && isModel(seen) ? [this.seesModel] : []), ...(flat ? [this.pictureRow] : []),
      // Plain walls stop sight by themselves.
      ...(ofAll(d, look, (r) => r.surfaces.walls) !== 'plain' ? [this.sight.element] : []),
      this.people.el, this.fit.element, ...(seen?.kind === 'hull' ? [] : [this.atHull.el]), this.way.el,
      ...(one !== null ? [this.placeRow] : []), ...(showFloor ? [this.floorRow] : []), ...(looks && one !== null ? [this.scaleRow] : []), ...(one !== null ? [this.acts] : []), this.saved.element,
    ]);
    this.again();
  }
}

export const whatRow: MakeRow = (d, again) => new WhatRow(d, again);
