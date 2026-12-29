// SPDX-License-Identifier: MIT
// Door, Opening and Window: a click on a wall puts one there. Both sides show first, and whether each wall can be cut. A
// door is a plain one, one of the user's door props, or a picked part. In line with another door of the room it snaps, with
// a line between them, unless Line up doors is off; a door out of line is never called a problem. An opening to space can have a barrier round its rim.
import * as api from '@drydock-soh/core/api';
import { FittedSizes } from './players';
import { isFound, roomRefOf, type Doorway, type RoomId } from '../../shared/interior-protocol';
import { col, dot, facing, outlineOf, toward, type OutlineShape } from '../../shared/joint-math';
import { TEXT } from '../../shared/text';
import { makeLibrary, readPropLibrary } from '../props/prop-panel';
import { partHit } from '../view/landing';
import { ownBox, partRows } from '../view/part-rows';
import { formTools } from '../model/form/form-pane';
import { newShape } from '../model/form/form-shape';
import { commitEditsOrReport, reportRefusal } from '../workspaces';
import { recordOf } from './column/room-set';
import type { InteriorDeps, Mods, Px } from './deps';
import { el, setText } from '../systems/dom';
import { portalAt } from './hands/portal-hit';
import { allow, button, Choice, form, lengthField, Lines, row, Select, shown, Switch, type Tone } from './joint-form';
import { JointMarks } from './joint-marks';
import { commitJoint, type JointStep } from './joint-record';
import { adoptions } from './room-edits';
import type { InteriorChange } from './state';
import type { InteriorTool } from './tools';
import { beyondName, doorwayLines, doorwayMarks, roomsAt, sentence, WallAim } from './wall-aim';

export type LinkKind = api.RoomLinkSpec['kind'];
/** What a door is made of: a plain one, a prop of the project's library or of Drydock's own, or parts that are in the ship. */
type DoorOf = 'plain' | 'yours' | 'library' | 'picked';
type WindowOf = 'wall' | 'picked';
type Shelved = Extract<DoorOf, 'yours' | 'library'>;
/** A door by its source, and in a library by its key. */
export interface DoorChoice {
  readonly of: DoorOf;
  readonly key?: string;
}

const T = TEXT.interior.links;
const LEAST_FT = 0.5;

/** The link a place in a wall makes; null when there is nothing on its other side. A window needs nothing there. */
function linkSpec(w: Doorway, kind: LinkKind, door?: number): api.RoomLinkSpec | null {
  if (w.from === null || (w.to === null && kind !== 'window')) return null;
  return { kind, from: roomRefOf(w.from), to: w.to === null || w.to === 'outside' ? 'outside' : roomRefOf(w.to), at: w.at, outline: w.outline, ...(door === undefined ? {} : { door }) };
}

/** The sizes and choices the next door, opening and window start with: the last ones used, while the window is open. */
const size: Record<LinkKind, [number, number]> = {
  door: [api.DOOR_PLAY_SIZES.interior.widthFt, api.DOOR_PLAY_SIZES.interior.heightFt],
  opening: [5, 7],
  window: [4, 3],
};
const fitted = (['door', 'opening', 'window'] as const).map((k) => new FittedSizes<0 | 1>(size[k], [0], [1]));
const shape: Record<LinkKind, OutlineShape> = { door: 'square', opening: 'square', window: 'square' };
let lineUp = true;

/** The project's prop library with its doors; asked for when a door prop is chosen. */
interface DoorProps {
  readonly lib: api.LibraryInput;
  readonly doors: readonly { readonly key: string; readonly name: string; readonly part: number; readonly leaf: api.LeafFrame }[];
}

/** The two libraries' doors as they were last read; null: not read, or nothing there. */
const read: Record<Shelved, DoorProps | null> = { yours: null, library: null };
/** The doors to choose from, by name, as they were last read (readDoors). */
export const doorsKnown = (): Readonly<Record<Shelved, readonly { readonly key: string; readonly name: string }[]>> => ({ yours: read.yours?.doors ?? [], library: read.library?.doors ?? [] });
/** Whether the libraries were read at all since the window opened. */
let looked = false;
/** Reads both libraries for their doors. What can't be read has none, and nothing is said. */
export async function readDoors(): Promise<void> {
  await Promise.all((['yours', 'library'] as const).map(async (of) => {
    try {
      const found = await doorsIn(of);
      read[of] = 'why' in found ? null : found;
    } catch (e) {
      read[of] = null;
      console.warn('the doors of a library could not be read', e);
    }
  }));
  looked = true;
}
/** The door that was chosen or put in last, while the window is open. */
let lastDoor: DoorChoice | null = null;
/** The door for whoever opens the tool and names none: the last one used, else one of the user's own, of the library, the one that is picked in the ship, and last the plain one. */
function firstDoor(d: InteriorDeps): DoorChoice {
  const picked = d.ctx.selection.ids.some((id) => isDoor(d.host().design, id));
  const is = (w: DoorChoice): boolean => w.of === 'plain' || (w.of === 'picked' ? picked : (read[w.of]?.doors.some((x) => x.key === w.key) ?? false));
  if (lastDoor && is(lastDoor)) return lastDoor;
  for (const of of ['yours', 'library'] as const) {
    const [first] = read[of]?.doors ?? [];
    if (first) return { of, key: first.key };
  }
  return { of: picked ? 'picked' : 'plain' };
}
/** The door the tool opens with next, for whoever opens it with one: the shelf. Null: as firstDoor has it. */
let opensWith: DoorChoice | null = null;
let doorOpen: DoorChoice = { of: 'plain' };
export function doorFrom(door: DoorChoice): void {
  opensWith = door;
}
/** The door that the open tool puts in. */
export const doorNow = (): DoorChoice => opensWith ?? doorOpen;

/** The window mode the tool opens with next, for whoever opens it with one: the shelf. */
let windowOpensWith: WindowOf | null = null;
let windowOpen: WindowOf = 'wall';
export function windowFrom(mode: WindowOf): void {
  windowOpensWith = mode;
}
/** The window mode that the open tool uses. */
export const windowNow = (): WindowOf => windowOpensWith ?? windowOpen;

interface OpeningTarget {
  readonly link: string;
  readonly doorway: Doorway;
  readonly rooms: readonly RoomId[];
}

export class LinkTool implements InteriorTool {
  /** What kind of door, the size, Line up doors, and what the walls say. */
  readonly panel: HTMLElement;
  private readonly aim: WallAim;
  private readonly marks: JointMarks;
  private readonly lines = new Lines();
  private readonly width = lengthField(() => this.d.ctx.units(), T.width, (v) => this.resize(0, v), { least: LEAST_FT });
  private readonly height = lengthField(() => this.d.ctx.units(), T.height, (v) => this.resize(1, v), { least: LEAST_FT });
  private readonly shapes = new Choice<OutlineShape>(T.shape, (['square', 'arched', 'round'] as const).map((s) => [s, T.shapes[s]] as const), (s) => {
    shape[this.kind] = s;
    this.changed();
  });
  private readonly doors = new Choice<DoorOf>(T.door, [['yours', T.doorProp], ['library', TEXT.interior.shelf.doors.library], ['picked', T.pickedDoor], ['plain', T.plainDoor]], (k) => void this.chooseDoor(k), T.pickedTip);
  private readonly windows = new Choice<WindowOf>(T.window, [['wall', T.wallWindow], ['picked', T.fromShape]], (k) => this.chooseWindow(k), T.fromShapeTip);
  private readonly prop = new Select(T.prop, (key) => {
    this.propKey = key;
    this.tellDoor();
    this.chosen();
    this.changed();
  });
  private readonly line = new Switch(T.lineUp, (on) => {
    lineUp = on;
    this.changed();
  }, T.lineUpTip);
  /** Of an opening to space: whether people are kept from stepping off its rim. */
  private readonly rim = new Switch(T.rimBarrier, (on) => (this.rimHeld = on), T.rimBarrierTip);
  private rimHeld = false;
  private readonly use = button(T.useIt, () => void this.make(this.aim.now), 'primary');
  private readonly useWindow = button(T.useWindow, () => void this.makeWindowFromPicked(), 'primary');
  private readonly loftCanopy = button(T.loftCanopy, () => void this.loftNewCanopy());
  private readonly canopyOpacityInput = el('input');
  private readonly canopyOpacityText = el('span', 'unit');
  private readonly canopyOpacityRow: HTMLElement;
  private readonly canopyCutHull: Switch;
  private readonly canopyStyle: Choice<api.CanopyStyle>;
  private readonly canopyKeepSource: Switch;
  private readonly canopyRoom: Select;
  private readonly offPicked: () => void;
  private doorOf: DoorOf = 'plain';
  private windowOf: WindowOf = 'wall';
  private canopyOpacityVal = 0.25;
  private canopyCutHullVal = true;
  private canopyStyleVal: api.CanopyStyle = 'flush';
  private canopyKeepSourceVal = false;
  private canopyRoomVal = '';
  private canopyRoomPicked = false;
  private props: DoorProps | null = null;
  private propKey = '';
  private openingTarget: OpeningTarget | null = null;
  private why: string | null = null;
  /** What core said of the last one made, until the pointer is on another wall. */
  private said: readonly string[] = [];
  private busy = false;
  private over = false;
  /** Until the libraries are read for the first time: a click waits for it, as it is to put in the door that the panel then has. */
  private reading: Promise<void> | null = null;

  constructor(private readonly d: InteriorDeps, readonly kind: LinkKind) {
    for (const f of fitted) f.fit(d);
    if (kind === 'door') {
      const named = opensWith;
      opensWith = null;
      this.openWith(named ?? firstDoor(d));
      this.tellDoor();
      if (named) this.chosen();
      else if (!looked) this.reading = readDoors().then(() => this.doorsRead());
    }
    if (kind === 'window') {
      const named = windowOpensWith;
      windowOpensWith = null;
      this.windowOf = windowOpen = named ?? 'wall';
      this.canopyRoomVal = d.state.rooms[0] ?? '';
    }
    this.canopyOpacityInput.type = 'range';
    this.canopyOpacityInput.min = '0';
    this.canopyOpacityInput.max = '100';
    this.canopyOpacityInput.step = '1';
    this.canopyOpacityInput.dataset.field = 'canopyOpacity';
    this.canopyOpacityInput.setAttribute('aria-label', T.canopyOpacity);
    const syncOpacity = (): void => {
      const pct = Math.max(0, Math.min(100, Math.round(Number(this.canopyOpacityInput.value))));
      if (!Number.isFinite(pct)) return;
      this.canopyOpacityVal = pct / 100;
      setText(this.canopyOpacityText, `${pct}%`);
    };
    this.canopyOpacityInput.addEventListener('input', syncOpacity);
    this.canopyOpacityInput.addEventListener('change', () => {
      syncOpacity();
      this.canopyOpacityInput.blur();
    });
    const opacityBox = el('span', 'range-row');
    opacityBox.append(this.canopyOpacityInput, this.canopyOpacityText);
    this.canopyOpacityRow = row(T.canopyOpacity, opacityBox);
    this.canopyCutHull = new Switch(T.canopyCutHull, (on) => {
      this.canopyCutHullVal = on;
      this.show();
    });
    this.canopyStyle = new Choice<api.CanopyStyle>(
      T.canopyStyle,
      [['flush', T.canopyStyles.flush], ['canopy', T.canopyStyles.canopy]],
      (s) => {
        this.canopyStyleVal = s;
        this.show();
      },
    );
    this.canopyKeepSource = new Switch(T.canopyKeepSource, (on) => {
      this.canopyKeepSourceVal = on;
      this.show();
    });
    this.canopyRoom = new Select(T.canopyRoom, (v) => {
      this.canopyRoomVal = v;
      this.canopyRoomPicked = true;
      this.show();
    });
    this.marks = new JointMarks(d);
    this.aim = new WallAim(d, { kind, outline: () => this.outline(), lineUp: () => kind !== 'window' && lineUp, got: (w, why) => this.got(w, why) });
    const door = kind === 'door';
    const win = kind === 'window';
    this.panel = form(
      ...(door ? [this.doors, this.prop] : []),
      ...(win ? [this.windows] : []),
      this.shapes,
      this.width,
      this.height,
      ...(win ? [this.canopyOpacityRow, this.canopyCutHull, this.canopyStyle, this.canopyKeepSource, this.canopyRoom] : [this.line]),
      ...(this.toSpace ? [this.rim] : []),
      ...(door ? [this.use] : []),
      ...(win ? [this.useWindow, this.loftCanopy] : []),
      this.lines,
    );
    this.offPicked = d.ctx.selection.onChange(() => {
      if (this.doorOf === 'picked') this.lookAtPicked();
      else if (this.windowPicked) this.show();
    });
    if (this.doorOf === 'picked') this.lookAtPicked();
    this.show();
  }

  /** Open to Space on the shelf: the opening leads out of the ship. */
  private get toSpace(): boolean {
    return this.kind === 'opening' && this.d.state.toolWith.space === true;
  }
  private get windowPicked(): boolean {
    return this.kind === 'window' && this.windowOf === 'picked';
  }
  private get pickingPart(): boolean {
    return this.doorOf === 'picked' || this.windowPicked;
  }

  /** Opened with a door chosen: one of a library that is gone meanwhile is a plain one. */
  private openWith(w: DoorChoice): void {
    const props = w.of === 'yours' || w.of === 'library' ? read[w.of] : null;
    if ((w.of === 'yours' || w.of === 'library') && !props) return;
    this.doorOf = w.of;
    if (!props) return;
    this.props = props;
    this.propKey = props.doors.find((x) => x.key === w.key)?.key ?? props.doors[0]!.key;
  }
  /** The libraries were read, and nobody chose a door meanwhile. */
  private doorsRead(): void {
    if (!this.reading) return;
    this.reading = null;
    if (this.over) return;
    this.openWith(firstDoor(this.d));
    this.tellDoor();
    if (this.doorOf === 'picked') this.lookAtPicked();
    this.changed();
  }
  /** This door is the one to begin with from now on. */
  private chosen(): void {
    this.reading = null;
    lastDoor = doorOpen;
  }
  private get shelved(): boolean {
    return this.doorOf === 'yours' || this.doorOf === 'library';
  }
  private tellDoor(): void {
    doorOpen = { of: this.doorOf, ...(this.shelved ? { key: this.propKey } : {}) };
  }

  prompt(): string {
    return this.windowPicked ? T.prompt.windowPicked : this.doorOf === 'picked' ? T.prompt.picked : T.prompt[this.kind];
  }
  private openingHit(px: Px): OpeningTarget | null {
    if (this.kind !== 'door' || this.pickingPart) return null;
    const v = this.d.ctx.view;
    const solid = partHit(v.scene, v.viewport.ray(px), v.shown.snapSkip());
    const portal = portalAt(this.d, px, solid ? solid.distance : 1e6);
    if (!portal || portal.kind !== 'opening') return null;
    const entry = this.d.host().companion.rooms;
    const l = entry?.links[portal.link];
    if (!entry || !l || l.kind !== 'opening' || l.gap !== null || l.planned) return null;
    const roomEnd = l.ends.find((e): e is Extract<api.LinkEnd, { room: string }> => 'room' in e);
    const roomRec = roomEnd ? entry.rooms[roomEnd.room] : undefined;
    if (!roomEnd || !roomRec) return null;
    const worldAt = api.multiply(roomRec.frame, roomEnd.at);
    const otherEnd = l.ends.find((e) => !('room' in e) || e.room !== roomEnd.room);
    const to: Doorway['to'] = !otherEnd ? null : 'room' in otherEnd ? otherEnd.room : 'outside';
    const secondName = otherEnd && 'room' in otherEnd ? (entry.rooms[otherEnd.room]?.name ?? null) : null;
    const doorway: Doorway = {
      at: worldAt,
      outline: this.doorOf === 'plain' ? l.outline : this.outline(),
      from: roomEnd.room,
      to,
      names: [roomRec.name, secondName],
      walls: [],
      line: null,
      hatch: false,
      drop: null,
      tooFar: null,
    };
    const rooms: RoomId[] = [...new Set(l.ends.flatMap((e) => ('room' in e && Object.hasOwn(entry.rooms, e.room) ? [e.room] : [])))];
    return { link: portal.link, doorway, rooms };
  }

  hover(px: Px): void {
    if (this.pickingPart) return;
    const hit = this.openingHit(px);
    if (hit) {
      this.aim.clear();
      this.openingTarget = hit;
      this.why = null;
      this.marks.set(doorwayMarks(hit.doorway, { bad: false }));
      this.show();
      return;
    }
    this.openingTarget = null;
    this.aim.hover(px);
  }
  follows(): boolean {
    return !this.pickingPart;
  }
  click(px: Px, _mods: Mods): boolean {
    // The door or 3D canopy window is chosen by picking parts: the click is the view's own.
    if (this.pickingPart) return false;
    if (!this.busy) void this.clicked(px);
    return true;
  }
  picks(): boolean {
    return this.pickingPart;
  }
  key(e: KeyboardEvent): boolean {
    if (!this.pickingPart || (e.code !== 'Enter' && e.code !== 'NumpadEnter')) return false;
    if (this.windowPicked) {
      if (this.useWindow.disabled) this.d.ctx.status(this.useWindow.title, 'problem');
      else void this.makeWindowFromPicked();
      return true;
    }
    if (this.use.disabled) this.d.ctx.status(this.use.title, 'problem');
    else void this.make(this.aim.now);
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) {
      if (this.openingTarget) {
        const link = this.d.host().companion.rooms?.links[this.openingTarget.link];
        if (!link || link.kind !== 'opening' || link.gap !== null || link.planned) {
          this.openingTarget = null;
          this.marks.set([]);
        }
      }
      if (this.doorOf === 'picked') this.lookAtPicked();
      else if (!this.windowPicked && !this.openingTarget) this.aim.again();
    }
    if (what.has('floor')) {
      this.openingTarget = null;
      this.aim.clear();
    }
    this.show();
  }
  dispose(): void {
    this.over = true;
    this.offPicked();
    this.aim.dispose();
    this.marks.dispose();
  }

  // ------------------------------------------------------------------ the choices

  outline(): readonly api.Corner[] {
    const leaf = this.shelved ? this.propNow()?.leaf : undefined;
    return outlineOf(leaf ? 'square' : shape[this.kind], leaf ? [leaf.width, leaf.height] : size[this.kind], this.kind === 'window');
  }
  private resize(i: 0 | 1, ft: number): void {
    size[this.kind][i] = ft;
    this.changed();
  }
  private changed(): void {
    this.said = [];
    this.show();
    this.aim.again();
  }
  private async chooseDoor(k: DoorOf): Promise<void> {
    if (k === 'yours' || k === 'library') {
      const found = await doorProps(this.d, k);
      if (this.over || !found) return;
      this.props = found;
      this.propKey = found.doors[0]!.key;
    }
    this.doorOf = k;
    this.tellDoor();
    this.chosen();
    this.said = [];
    this.openingTarget = null;
    this.aim.clear();
    if (k === 'picked') this.lookAtPicked();
    this.show();
    this.d.ctx.status(this.prompt());
  }
  private propNow(): DoorProps['doors'][number] | null {
    return this.props?.doors.find((p) => p.key === this.propKey) ?? null;
  }
  private lookAtPicked(): void {
    const ids = this.d.ctx.selection.ids;
    if (ids.length) this.aim.parts(ids);
    else this.aim.clear();
  }

  private chooseWindow(k: WindowOf): void {
    this.windowOf = windowOpen = k;
    this.said = [];
    this.why = null;
    this.openingTarget = null;
    this.aim.clear();
    this.marks.set([]);
    this.show();
    this.d.ctx.status(this.prompt());
  }
  private pickedShape(): number | null {
    const ids = this.d.ctx.selection.ids;
    if (ids.length !== 1) return null;
    const part = api.getPart(this.d.host().design, ids[0]!);
    return part && (part.type === api.PART_TYPES.Hull || part.type === api.PART_TYPES.Mesh) ? ids[0]! : null;
  }
  private async makeWindowFromPicked(): Promise<void> {
    const part = this.pickedShape();
    if (part === null) return void this.d.ctx.status(T.needsShape, 'problem');
    const chosenRoom = this.canopyRoomVal !== '' ? this.canopyRoomVal : null;
    const room = chosenRoom !== null && !isFound(chosenRoom) ? roomRefOf(chosenRoom) : undefined;
    const opts: api.MakeWindowOptions = {
      opacity: this.canopyOpacityVal,
      cutHull: this.canopyCutHullVal,
      keepSource: this.canopyKeepSourceVal,
      ...(this.canopyCutHullVal ? { style: this.canopyStyleVal } : {}),
      ...(room !== undefined ? { room } : {}),
    };
    const notes: string[] = [];
    await commitEditsOrReport(
      this.d.host(),
      T.label.add.canopy,
      () => [api.makeWindowFromPart(part, opts)],
      this.d.ctx.status,
      (ns) => {
        notes.push(...ns);
        return ns.join(' ') || null;
      },
    );
    if (this.over) return;
    this.said = notes;
    this.show();
  }

  private async loftNewCanopy(): Promise<void> {
    const { design } = this.d.host();
    const chosenRoom = this.canopyRoomVal !== '' ? this.canopyRoomVal : null;
    const rooms = this.d.state.view?.rooms ?? [];
    const roomRow = chosenRoom ? rooms.find((r) => r.id === chosenRoom) : rooms.find((r) => r.id === this.d.state.rooms[0]);
    let at: api.Vec3 = [...this.d.host().cursor];
    if (roomRow) {
      const b = roomRow.parts.map((id) => ownBox(design, id)).find((x) => x !== null && x !== undefined);
      if (b) at = [(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, b.max[2] - 1];
    }
    const shape = newShape('roundedBox', 'y', at);
    const room = chosenRoom !== null && !isFound(chosenRoom) ? roomRefOf(chosenRoom) : undefined;
    const settings: api.SetCanopyWindowOptions = {
      opacity: this.canopyOpacityVal,
      cutHull: this.canopyCutHullVal,
      ...(this.canopyCutHullVal ? { style: this.canopyStyleVal } : {}),
      ...(room !== undefined ? { room } : {}),
    };
    const form = api.addForm(shape, { type: 'Window' });
    const host = this.d.host();
    let id: number | undefined;
    try {
      const change = await host.edit(T.label.add.canopy, [form]);
      id = change && 'added' in change ? change.added?.[0] : undefined;
      if (id !== undefined) {
        // Its number is known only now: the same step again, with the panel's settings, or a step of their own when another came after it.
        const set = api.setCanopyWindow(id, settings), version = host.lastVersion;
        if (version === null || (await host.amend(version, T.label.add.canopy, [form, set])) === 'stale') await host.edit(T.label.add.canopy, [set]);
      }
    } catch (err) {
      reportRefusal(err, this.d.ctx.status);
    }
    if (id === undefined) return;
    if (this.over) return;
    this.d.ctx.selection.set([id]);
    formTools(this.d.ctx).open();
  }

  private show(): void {
    if (this.kind === 'window') {
      this.windows.show(this.windowOf);
      const wall = this.windowOf === 'wall';
      this.shapes.show(shape[this.kind]);
      shown(this.shapes, wall);
      this.width.show(size[this.kind][0]);
      this.height.show(size[this.kind][1]);
      shown(this.width, wall);
      shown(this.height, wall);
      shown(this.canopyOpacityRow, !wall);
      shown(this.canopyCutHull, !wall);
      shown(this.canopyStyle, !wall && this.canopyCutHullVal);
      shown(this.canopyKeepSource, !wall);
      shown(this.canopyRoom, !wall);
      shown(this.useWindow, !wall);
      shown(this.loftCanopy, !wall);
      this.loftCanopy.title = T.loftCanopyTip;
      if (!wall) {
        const pct = Math.round(this.canopyOpacityVal * 100);
        this.canopyOpacityInput.value = String(pct);
        setText(this.canopyOpacityText, `${pct}%`);
        this.canopyCutHull.show(this.canopyCutHullVal);
        this.canopyStyle.show(this.canopyStyleVal);
        this.canopyKeepSource.show(this.canopyKeepSourceVal);
        const rooms = this.d.state.view?.rooms ?? [];
        if (!this.canopyRoomPicked && this.canopyRoomVal === '' && this.d.state.rooms[0]) this.canopyRoomVal = this.d.state.rooms[0];
        if (this.canopyRoomVal !== '' && rooms.length && !rooms.some((r) => r.id === this.canopyRoomVal)) this.canopyRoomVal = '';
        this.canopyRoom.show([['', T.canopyRoomNone], ...rooms.map((r) => [r.id, r.apart ? `${r.name} (${r.apart})` : r.name] as const)], this.canopyRoomVal);
        const picked = this.pickedShape();
        allow(this.useWindow, picked !== null ? true : T.needsShape);
        const lines: [string, Tone][] = this.said.map((s) => [s, 'plain']);
        if (picked === null && !this.said.length) lines.push([T.needsShape, 'plain']);
        this.lines.show(lines);
        return;
      }
    }
    const own = this.doorOf === 'plain';
    this.doors.show(this.doorOf);
    this.shapes.show(shape[this.kind]);
    shown(this.shapes, own);
    this.width.show(size[this.kind][0]);
    this.height.show(size[this.kind][1]);
    shown(this.width, own);
    shown(this.height, own);
    shown(this.prop, this.shelved);
    if (this.props) this.prop.show(this.props.doors.map((p) => [p.key, p.name] as const), this.propKey);
    this.line.show(lineUp);
    shown(this.line, this.doorOf !== 'picked');
    shown(this.use, this.doorOf === 'picked');
    const w = this.openingTarget ? this.openingTarget.doorway : this.leads(this.aim.now);
    this.rim.show(this.rimHeld);
    shown(this.rim, !w || this.hasRim(w));
    allow(this.use, !this.d.ctx.selection.ids.length ? T.needsPicked : !w ? (this.why ?? T.nowhere) : linkSpec(w, 'door') ? true : T.nothingBehind);
    const lines: [string, Tone][] = this.said.map((s) => [s, 'plain']);
    if (this.why) lines.push([this.why, 'problem']);
    else if (this.openingTarget && w) {
      lines.push([T.between(w.names[0] ?? T.noRoom, beyondName(w)), 'plain']);
      lines.push([TEXT.interior.card.joined.doorIn, 'good']);
    } else if (w) {
      lines.push(...doorwayLines(w));
      if (w.hatch) lines.push([T.hatch, 'plain']);
      if (!linkSpec(w, this.kind)) lines.push([T.nothingBehind, 'warning']);
    } else if (!this.said.length) lines.push([this.doorOf === 'picked' ? T.needsPicked : T.nowhere, 'plain']);
    this.lines.show(lines);
  }

  /** Open to Space goes out through the hull, however far its skin is: the core looks for it along the way. */
  private leads(w: Doorway | null): Doorway | null {
    return w && w.to === null && this.d.state.toolWith.space ? { ...w, to: 'outside' } : w;
  }
  /** Whether somebody could step off its rim: it leads out of the ship, and not up through the room's ceiling. The room may lie on its side. */
  private hasRim(w: Doorway): boolean {
    const room = w.from === null ? null : recordOf(this.d, w.from);
    return w.to === 'outside' && (!w.hatch || dot(col(w.at, 2), room ? col(room.frame, 2) : [0, 0, 1]) > 0);
  }
  private got(at: Doorway | null, why: string | null): void {
    if (this.over) return;
    if (at !== null) this.openingTarget = null;
    const w = this.leads(at);
    this.why = why && sentence(why);
    this.marks.set(w ? doorwayMarks(w, { bad: linkSpec(w, this.kind) === null }) : []);
    this.show();
  }

  // ------------------------------------------------------------------ making one

  private async clicked(px: Px): Promise<void> {
    this.busy = true;
    try {
      await this.reading;
      const hit = this.openingHit(px);
      if (hit) {
        await this.fillOpening(hit);
        return;
      }
      const w = await this.aim.at(px);
      if (this.over) return;
      if (!w) return this.d.ctx.status(this.why ?? T.nowhere, 'problem');
      await this.make(w);
    } finally {
      this.busy = false;
    }
  }
  /** Converts an existing opening into a door in a single undo step. */
  private async fillOpening(hit: OpeningTarget): Promise<JointStep | null> {
    if (this.over) return null;
    let edits: readonly api.Edit[];
    try {
      if (this.doorOf === 'plain') {
        edits = [api.setRoomLink(hit.link, { door: {} })];
      } else {
        const { design, companion } = this.d.host();
        const p = this.propNow()!;
        const { lib } = this.props!;
        const matrix = propPlace(lib, p, hit.doorway.at);
        const rooms = api.placedRooms(design, lib, p.key, matrix, companion);
        const place = api.placeProps(lib, [{ prop: p.key, matrix, roomGroup: rooms.room, backGroup: rooms.back }], true);
        const doorId = this.newDoor(hit.doorway, place);
        edits = [place, api.setRoomLink(hit.link, { door: doorId, outline: this.outline() })];
      }
    } catch (e) {
      reportRefusal(e, this.d.ctx.status);
      return null;
    }
    const made = await commitJoint(this.d, T.label.add.door, hit.rooms, edits);
    if (made) lastDoor = doorOpen;
    if (!made || this.over) return made;
    this.said = made.notes;
    this.openingTarget = null;
    this.aim.clear();
    this.marks.set([]);
    this.show();
    return made;
  }
  /** Makes it in that place, one step; null when it wasn't made, and the status bar said why. */
  async make(at: Doorway | null): Promise<JointStep | null> {
    const w = this.leads(at);
    if (!w || this.over) return null;
    if (!linkSpec(w, this.kind)) {
      this.d.ctx.status(T.nothingBehind, 'problem');
      return null;
    }
    let edits: readonly api.Edit[];
    try {
      edits = this.edits(w);
    } catch (e) {
      reportRefusal(e, this.d.ctx.status);
      return null;
    }
    const made = await commitJoint(this.d, T.label.add[this.kind], roomsAt(w), edits);
    if (made && this.kind === 'door') lastDoor = doorOpen;
    if (!made || this.over) return made;
    this.said = made.notes;
    this.aim.clear();
    if (this.doorOf === 'picked') this.lookAtPicked();
    return made;
  }

  /** The step: the door's own parts first, when it isn't a plain one, then the joint that takes it. */
  private edits(w: Doorway): readonly api.Edit[] {
    if (this.kind !== 'door' || this.doorOf === 'plain') return [api.addRoomLink({ ...linkSpec(w, this.kind)!, ...(this.toSpace && this.rimHeld && this.hasRim(w) ? { hold: true } : {}) })];
    const { design, companion } = this.d.host();
    const link = (door: number): api.Edit => api.addRoomLink(linkSpec(w, 'door', door)!);
    if (this.shelved) {
      const p = this.propNow()!;
      const { lib } = this.props!;
      const matrix = propPlace(lib, p, w.at);
      const rooms = api.placedRooms(design, lib, p.key, matrix, companion);
      const place = api.placeProps(lib, [{ prop: p.key, matrix, roomGroup: rooms.room, backGroup: rooms.back }], true);
      return [place, link(this.newDoor(w, place))];
    }
    const ids = this.d.ctx.selection.ids;
    if (ids.length === 1 && isDoor(design, ids[0]!)) return [link(ids[0]!)];
    const make = api.makeDoor(ids, { helpers: false });
    return [make, link(this.newDoor(w, make))];
  }

  /** The id the door gets that `edit` makes: tried on a copy, after what taking over a found room adds. */
  private newDoor(w: Doorway, edit: api.Edit): number {
    const { design } = this.d.host();
    const after = api.applyEdits(design, [...adoptions(this.d, roomsAt(w)), edit]).design;
    const before = new Set(partRows(design).filter((p) => p.type === api.PART_TYPES.Door).map((p) => p.id));
    const door = partRows(after).find((p) => p.type === api.PART_TYPES.Door && !before.has(p.id));
    if (!door) throw Object.assign(new Error(T.noDoorProps), { name: 'SohError' });
    return door.id;
  }
}

const isDoor = (d: api.Design, id: number): boolean => api.getPart(d, id)?.type === api.PART_TYPES.Door;

/** The same, with the reason said when there is none, and with a library made where the project has none. */
async function doorProps(d: InteriorDeps, of: Shelved): Promise<DoorProps | null> {
  const found = await doorsIn(of);
  if (!('why' in found)) return (read[of] = found);
  if (found.mend === 'make') await makeLibrary(window.drydock, d.ctx.status);
  else d.ctx.status(found.why, 'problem');
  return null;
}
/** The props of a library that hold one door, with its shut leaf; or why there is none. */
async function doorsIn(of: Shelved): Promise<DoorProps | { readonly why: string; readonly mend?: string }> {
  const read = await readPropLibrary(window.drydock, of === 'library');
  if ('blocked' in read) return read.blocked;
  const doors = read.listing.flatMap((p) => {
    const ids = p.problem === null ? p.partIds.filter((id) => isDoor(read.lib.design, id)) : [];
    if (ids.length !== 1) return [];
    const front = api.doorRecordOf(read.lib.companion, ids[0]!)?.normal;
    const faces = api.facesOf(read.lib.design, ids[0]!, api.DOOR_STATES.Closed);
    const plain = api.leafFrame(faces);
    return [{ key: p.key, name: p.name, part: ids[0]!, leaf: front && dot(front, plain.n) < 0 ? api.leafFrame(faces, toward(plain.center, front, 10)) : plain }];
  });
  return doors.length ? { lib: read.lib, doors } : { why: T.noDoorProps };
}

/** Where a door prop goes for its leaf to stand in the doorway `at`, its front toward the first room. */
function propPlace(lib: api.LibraryInput, p: DoorProps['doors'][number], at: api.Mat4): api.Mat4 {
  const l = p.leaf;
  const leaf = facing(l.n, l.up, toward(l.center, l.up, -l.height / 2));
  // The leaf's own place in the library, taken back, then the doorway's: a turn and a move, so its inverse is its turn transposed.
  const o = col(leaf, 3);
  const back = ([0, 1, 2] as const).flatMap((i) => {
    const a = col(leaf, i);
    return [...a, -dot(a, o)];
  });
  const inverse = [...back, 0, 0, 0, 1] as unknown as api.Mat4;
  const frame = api.libraryOf(lib.companion)?.props[p.key]?.frame ?? api.identity();
  return api.multiply(api.multiply(at, inverse), frame);
}
