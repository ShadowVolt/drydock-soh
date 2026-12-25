// SPDX-License-Identifier: MIT
// People, on picked objects: Walk through, Solid, or Follows its shape, one step for all of them; the room they stand in,
// with a way to it; its module, with the same choice as in Systems; and for a station its operator: how they are and what is wrong with their place, and Berth here. SolidMarks marks every object that stops people while a part is picked.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { overlayDepthTest } from '../../shared/display-state';
import type { RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { el, setText } from '../systems/dom';
import { VIEW_COLOURS } from '../theme';
import { figuresOf, rowOf } from '../view/part-rows';
import type { InteriorDeps, InteriorDrawing, InteriorPanel } from './deps';
import { button, gray } from './fields';
import { Follower } from './follow';
import { Lines } from './joint-form';
import { ModuleRow } from '../systems/module-row';
import { BelongsRow } from '../view/belongs-row';
import { isManned, operatorOf, SEAT_FT, type OperatorPlace } from './operator-place';
import { levelSurface } from './level-surface';
import { commitRooms } from './room-edits';
import type { InteriorChange } from './state';
import { objectName, showInSystems } from './things/attach-tool';

const P = api.PART_TYPES;
/** The parts that are objects in a room, which people can walk through or into. */
const OBJECTS: ReadonlySet<number> = new Set([P.Mesh, P.Hull]);
const HOW: readonly api.Solidity[] = ['through', 'block', 'shape'];
/** How wide a seat's block is. */
const SEAT_WIDE_FT = 1.5;
let panels = 0;
const isBerth = (type: number): boolean => type >= P.BerthCapt && type <= P.BerthTroop;
const isScreen = (type: number): boolean => (type >= P.StatusAlert && type <= P.PanelWeapon) || type === P.PanelCapacitor || type === P.StatusWorldMap;

export class PeoplePanel implements InteriorPanel {
  readonly element = el('div', 'people-panel');
  private readonly what = el('p', 'what');
  private readonly where = el('div', 'where');
  private readonly people = el('div', 'people');
  private readonly choices = new Map<api.Solidity, HTMLInputElement>();
  private readonly some = el('p', 'note');
  private readonly operator = el('div', 'operator');
  private readonly operatorIs = el('p');
  private readonly wrong = new Lines();
  private readonly how = el('p', 'note');
  private readonly faceScreen: HTMLButtonElement;
  private readonly toFloor: HTMLButtonElement;
  private readonly seat: HTMLButtonElement;
  private readonly module: ModuleRow;
  private readonly belongs: BelongsRow;
  private readonly worked: OperatorPlace;
  private readonly station = el('div', 'station');
  private readonly berths = el('p', 'note');
  private readonly berth: HTMLButtonElement;
  private readonly attach: HTMLButtonElement;
  private readonly systems: HTMLButtonElement;
  private readonly rooms = new Map<RoomId, HTMLButtonElement>();
  private readonly follower: Follower<'solid'>;
  private solid: { readonly of: string; readonly how: readonly api.Solidity[] } | null = null;
  private readonly offs: (() => void)[];

  /** Follows the window's Selection by itself: the state says nothing of parts. */
  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.people;
    this.follower = new Follower<'solid'>({
      host: () => d.host(),
      ask: () => (this.objects().length ? { kind: 'solid', parts: this.objects() } : null),
      got: (how) => {
        this.solid = { of: this.objects().join(), how };
        this.draw();
      },
    });
    // A name of its own: two of these can stand on the page.
    const name = `interior-solid-${++panels}`;
    this.people.setAttribute('role', 'radiogroup');
    this.people.setAttribute('aria-label', t.title);
    this.people.append(el('h4', '', t.title));
    for (const how of HOW) {
      const label = el('label', 'icheck');
      const r = el('input');
      r.type = 'radio';
      r.name = name;
      r.addEventListener('change', () => {
        if (r.checked) void this.set(how);
      });
      label.title = t.tips[how];
      label.append(r, document.createTextNode(t[how]));
      this.choices.set(how, r);
      this.people.append(label);
    }
    this.people.append(this.some);

    this.berth = button(t.berthHere, () => void this.berthHere());
    this.attach = button(TEXT.interior.uses.attach, () => {
      const part = d.ctx.selection.active;
      if (part !== null) d.state.openTool('attach', { part });
    });
    this.systems = button(TEXT.interior.uses.systems, () => showInSystems(d, d.ctx.selection.ids));
    const buttons = el('div', 'buttons');
    buttons.append(this.berth, this.attach, this.systems);
    this.station.append(this.berths, buttons);
    const o = TEXT.interior.operator;
    this.worked = operatorOf(d);
    this.faceScreen = button(o.faceScreen, () => void this.worked.put({ facing: 'screen' }, o.label.turn));
    this.faceScreen.title = o.faceScreenTip;
    this.toFloor = button('', () => void this.level());
    const puts = el('div', 'buttons');
    this.seat = button(o.addSeat, () => void this.addSeat());
    this.seat.title = o.addSeatTip;
    puts.append(this.faceScreen, this.toFloor, this.seat);
    this.module = new ModuleRow({ host: () => d.host(), status: d.ctx.status });
    this.belongs = new BelongsRow(d.ctx);
    this.wrong.el.setAttribute('role', 'status');
    this.operator.append(el('h4', '', o.title), this.operatorIs, this.wrong.el, this.how, puts);
    this.element.append(this.what, this.where, this.people, this.module.element, this.belongs.element, this.operator, this.station);
    this.offs = [
      d.ctx.selection.onChange(() => {
        this.follower.changed();
        this.draw();
      }),
      this.worked.onChange(() => this.draw()),
    ];
    this.follower.changed();
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design') || what.has('view')) this.follower.changed();
    if (what.has('view') || what.has('design') || what.has('game')) this.draw();
  }

  /** Sets how people meet the picked objects that stand in a room, one step. */
  async set(how: api.Solidity): Promise<boolean> {
    const parts = this.objects();
    const made = parts.length > 0 && (await commitRooms(this.d, TEXT.interior.people.label.solid, this.roomsOf(parts), [api.setSolid(parts, how)]));
    this.draw();
    return made;
  }

  dispose(): void {
    for (const off of this.offs) off();
    this.follower.stop();
    this.module.dispose();
    this.belongs.dispose();
    this.element.remove();
  }

  private async berthHere(): Promise<void> {
    const part = this.d.ctx.selection.active;
    if (part !== null) await commitRooms(this.d, TEXT.interior.people.label.berth, this.roomsOf([part]), [api.berthHere(part)]);
  }

  /** Puts who stands off the floor on it, and who sits in it at a seat's height. */
  private async level(): Promise<void> {
    const o = this.worked.now;
    if (!o || o.overFloorFt === null) return;
    const by = (o.seated ? SEAT_FT : 0) - o.overFloorFt;
    await this.worked.put({ at: [o.at[0] + o.up[0] * by, o.at[1] + o.up[1] * by, o.at[2] + o.up[2] * by] }, TEXT.interior.operator.label.move);
  }

  /** A plain block from the floor to their hips, turned as they sit, in the group that lights them. */
  private async addSeat(): Promise<void> {
    const o = this.worked.now;
    if (!o || !this.canSeat()) return;
    const high = Math.max(0.5, o.overFloorFt ?? SEAT_FT);
    const half = SEAT_WIDE_FT / 2;
    const box = api.shapeBody('box', [[-half, -half, -high], [half, half, 0]]);
    const frame = levelSurface({ at: o.at, up: o.up, x: o.facing }).frameAt([0, 0]);
    const group = api.roomGroupAt(this.d.host().design, o.at);
    await commitRooms(this.d, TEXT.interior.operator.label.seat, this.worked.rooms, [api.addBody({ ...box, frame: api.multiply(frame, box.frame) }, { type: 'Mesh', flatColor: true, ...(group === null ? {} : { group }) })]);
  }
  private canSeat(): boolean {
    const o = this.worked.now;
    return o !== null && o.seated && o.wrong.some((w) => w.what === 'noSeat') && !o.wrong.some((w) => w.what === 'low');
  }

  private drawOperator(): void {
    const t = TEXT.interior.operator;
    const o = this.worked.now;
    this.operator.hidden = o === null;
    if (!o) return;
    // A console's operator goes with the console; a station's and a turret's have places of their own.
    const own = o.of !== 'console';
    this.operatorIs.hidden = !own;
    setText(this.operatorIs, (o.seated ? t.sits : t.stands)[o.facesScreen ? 'screen' : 'own']);
    this.wrong.show(this.worked.wrongs().map((w) => [w, 'warning'] as const));
    setText(this.how, o.of === 'station' ? t.drags : t[o.of]);
    this.faceScreen.hidden = !own || o.facesScreen;
    this.toFloor.hidden = !own || o.overFloorFt === null || !o.wrong.some((w) => w.what === (o.seated ? 'low' : 'offFloor'));
    setText(this.toFloor, o.seated ? t.toSeat : t.toFloor);
    this.seat.hidden = !this.canSeat();
  }

  private roomOf(part: number): RoomId | null {
    return (this.worked.part === part ? this.worked.room : null) ?? this.d.state.view?.rooms.find((r) => r.contents.includes(part))?.id ?? null;
  }
  private roomsOf(parts: readonly number[]): readonly RoomId[] {
    return [...new Set(parts.flatMap((p) => this.roomOf(p) ?? []))];
  }
  /** The picked objects people can meet: what stops them is kept with the room an object is in, so it has to be in one, and be no wall of it. */
  private objects(): readonly number[] {
    const { design } = this.d.host();
    const own = new Set((this.d.state.view?.rooms ?? []).flatMap((r) => r.own));
    return this.d.ctx.selection.ids.filter((id) => OBJECTS.has(rowOf(design, id)?.type ?? -1) && !own.has(id) && this.roomOf(id) !== null);
  }

  private draw(): void {
    const t = TEXT.interior.people;
    const { state, ctx } = this.d;
    const { design, companion } = this.d.host();
    const ids = ctx.selection.ids.filter((id) => rowOf(design, id) !== null);
    this.element.hidden = ids.length === 0 || state.view === null;
    this.module.show(this.element.hidden ? [] : ids);
    this.belongs.show(this.element.hidden ? [] : ids);
    if (this.element.hidden) return;
    setText(this.what, ids.length === 1 ? objectName(this.d, ids[0]!) : t.several(ids.length));

    const rooms = this.roomsOf(ids);
    for (const id of [...this.rooms.keys()]) if (!rooms.includes(id)) this.rooms.delete(id);
    const links = rooms.slice(0, 6).map((id) => {
      let b = this.rooms.get(id);
      if (!b) {
        b = button('', () => state.pickRooms([id]));
        b.title = t.toRoom;
        this.rooms.set(id, b);
      }
      setText(b, t.inRoom(state.row(id)?.name ?? ''));
      return b;
    });
    if (links.length) this.where.replaceChildren(...links);
    else this.where.replaceChildren(...(ids.length === 1 ? [el('p', 'note', t.inNoRoom)] : []));

    const objects = this.objects();
    this.people.hidden = objects.length === 0;
    if (objects.length) {
      const how = this.solid?.of === objects.join() ? this.solid.how : null;
      for (const [h, r] of this.choices) {
        r.checked = how !== null && how.every((x) => x === h);
        r.disabled = how === null;
      }
      const left = ids.length - objects.length;
      setText(this.some, left ? t.onlySome(objects.length) : '');
      this.some.hidden = left === 0;
    }

    const one = ids.length === 1 ? ids[0]! : null;
    const type = one === null ? -1 : rowOf(design, one)!.type;
    const manned = isManned(type);
    const place = manned || isBerth(type) || isScreen(type);
    this.station.hidden = !place;
    this.drawOperator();
    if (!place) return;
    // A berth is one crew member's starting place: how many start here is said, and one more is the user's to add.
    const here = manned ? Object.values(companion.rooms?.rooms ?? {}).flatMap((r) => r.uses).filter((u) => u.to === one && isBerth(rowOf(design, u.part)?.type ?? -1)).length : 0;
    setText(this.berths, t.berths(here));
    this.berths.hidden = here === 0;
    this.berth.hidden = !manned;
    gray(this.berth, null, t.berthTip);
    gray(this.attach, this.roomOf(one!) === null ? t.inNoRoom : null, TEXT.interior.uses.attachTip);
    this.systems.hidden = isScreen(type);
  }
}

/** Dashes a foot long show at any room's size; a box and its dashes are told from an outline of the selection. */
const DASH_FT = 0.6;
const GAP_FT = 0.35;

export class SolidMarks implements InteriorDrawing {
  private readonly group = new THREE.Group();
  private readonly material = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.marker, transparent: true, opacity: 0.85, depthWrite: false, dashSize: DASH_FT, gapSize: GAP_FT });
  private readonly follower: Follower<'solids'>;
  private ids: readonly number[] = [];
  private readonly offs: (() => void)[];

  constructor(private readonly d: InteriorDeps) {
    this.group.name = 'solid-marks';
    d.overlay.add(this.group);
    this.follower = new Follower<'solids'>({
      host: () => d.host(),
      ask: () => (d.ctx.selection.ids.length ? { kind: 'solids' } : null),
      got: (ids) => {
        this.ids = ids;
        this.draw();
      },
    });
    this.offs = [
      d.ctx.selection.onChange(() => {
        // Asked when the first part is picked; picking another shows the same marks.
        if (d.ctx.selection.ids.length && !this.group.children.length) this.follower.changed();
        this.draw();
      }),
      d.ctx.view.onDraw(() => {
        const planes = d.ctx.view.scene.clipPlanes();
        this.material.depthTest = overlayDepthTest(d.ctx.view.scene.display);
        const now = this.material.clippingPlanes ?? [];
        if (now.length !== planes.length || planes.some((p, i) => p !== now[i])) {
          this.material.clippingPlanes = planes.length ? [...planes] : null;
          this.material.needsUpdate = true;
        }
      }),
    ];
    this.follower.changed();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('view')) this.follower.changed();
    if (what.has('design')) this.ids = this.ids.filter((id) => rowOf(this.d.host().design, id) !== null);
    if (what.has('design') || what.has('game')) this.draw();
  }

  dispose(): void {
    for (const off of this.offs) off();
    this.follower.stop();
    this.clear();
    this.d.overlay.remove(this.group);
    this.material.dispose();
  }

  private clear(): void {
    for (const c of [...this.group.children]) {
      (c as THREE.LineSegments).geometry.dispose();
      this.group.remove(c);
    }
  }

  private draw(): void {
    this.clear();
    const { ctx, state } = this.d;
    const { design } = this.d.host();
    if (ctx.selection.ids.length) {
      const skip = ctx.view.shown.snapSkip();
      for (const id of this.ids) {
        const type = rowOf(design, id)?.type;
        // A barrier made by hand is one of the game's parts: marked while those show.
        if (type === undefined || skip.has(id) || (type === P.Barrier && !state.gameParts)) continue;
        const box = figuresOf(design, [id], ['box']).box;
        if (!box) continue;
        const size = new THREE.Vector3(...box.max).sub(new THREE.Vector3(...box.min)).addScalar(0.05);
        const solid = new THREE.BoxGeometry(size.x, size.y, size.z);
        const lines = new THREE.LineSegments(new THREE.EdgesGeometry(solid), this.material);
        solid.dispose();
        lines.position.set((box.min[0] + box.max[0]) / 2, (box.min[1] + box.max[1]) / 2, (box.min[2] + box.max[2]) / 2);
        lines.computeLineDistances();
        lines.renderOrder = 5;
        this.group.add(lines);
      }
    }
    ctx.view.viewport.invalidate();
  }
}
