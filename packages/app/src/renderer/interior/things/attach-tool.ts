// SPDX-License-Identifier: MIT
// Putting something a room is for where the next click is: a station, a screen, a seat, a berth, a post, a launcher, a runway, a parking spot (api.addUse), from Furnish's shelf.
// And Attach to..., then a click on the object, by which a station, screen, seat or berth takes its place from it. Which types each kind has, and what they are called, is here once.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el, setText } from '../../systems/dom';
import { partWords } from '../../view/part-names';
import { rowOf } from '../../view/part-rows';
import { openCardRow } from '../column/open-rows';
import type { InteriorDeps, Px } from '../deps';
import { button, Choice, field } from '../fields';
import { RoomAim, type Aimed } from '../room-aim';
import { commitRooms } from '../room-edits';
import type { InteriorChange, ToolWith } from '../state';
import type { InteriorTool } from '../tools';
import { LEVEL } from './at-pointer';

const P = api.PART_TYPES;
const STATIONS = [P.StationCommand, P.StationHelm, P.StationNavigator, P.StationEngineer, P.StationFireControl, P.StationSensor, P.StationShield, P.StationPowerRelay, P.StationMedic, P.StationTransporter] as const;
/** The part types behind each use that has parts of its own to place. A pod bay and the Spacecraft Parking Spot do nothing on a ship, so they aren't here. */
export const USE_TYPES: Readonly<Record<api.UseSpec['kind'], readonly number[]>> = Object.freeze({
  station: STATIONS,
  // A seat is a station with no module in it.
  seat: STATIONS,
  screen: [P.StatusAlert, P.StatusLifeSupport, P.StatusMission, P.StatusWorldMap, P.PanelFTLDrive, P.PanelLifeSupport, P.PanelManeuverDrive, P.PanelPowerPlant, P.PanelCapacitor, P.PanelSensor, P.PanelShield, P.PanelWeapon],
  berth: [P.BerthCrew, P.BerthOfficer, P.BerthCapt, P.BerthPassenger, P.BerthTroop],
  post: [P.TroopPost, P.CitizenPost, P.LivestockPost],
  launcher: [P.SpaceVehicleLauncher],
  runway: [P.SpaceVehicleLandingSystem],
  parking: [P.GroundVehicleParkingSpot, P.SpaceVehicleParkingSpot, P.WaterVehicleParkingSpot, P.RocketParkingSpot, P.VehicleSpot],
});
export const ATTACHABLE: ReadonlySet<api.UseKind> = new Set(['station', 'screen', 'seat', 'berth']);

/** A part type's name for the user: the Parts reference's. */
export const typeTitle = (type: number): string => api.PART_REFERENCE[type]?.title ?? api.partTypeName(type);

/** Shows Systems, its Ship half, with these parts picked. */
export function showInSystems(d: InteriorDeps, parts: readonly number[]): void {
  d.ctx.jobs.systems.set('ship');
  d.ctx.goTo('systems');
  d.ctx.selection.set(parts);
}

/** The kind's part type put last, which its tool starts with. */
const lastType = new Map<api.UseKind, number>();

/** Begins to place a use, from the shelf: the tool then waits for a click in a room. Storage, a hangar and pads lead to where they are set; a launcher asks for its door, a new one first. */
export async function addUse(d: InteriorDeps, kind: api.UseKind): Promise<void> {
  const t = TEXT.interior.uses;
  const { state, ctx } = d;
  const room = state.rooms.length === 1 ? state.rooms[0]! : null;
  const place = (k: api.UseSpec['kind'], type: number): void => state.openTool('attach', { use: { room, kind: k, type } });
  switch (kind) {
    case 'storage': {
      // It is the room's own setting.
      if (!state.rooms.length) return ctx.status(TEXT.interior.needs.room, 'warning');
      openCardRow('uses');
      const field = document.querySelector<HTMLSelectElement>('#interior-right select[data-field="storage"]');
      field?.scrollIntoView({ block: 'nearest' });
      field?.focus();
      return ctx.status(t.storageThere);
    }
    case 'hangar': {
      const door = room === null ? undefined : Object.entries(d.host().companion.rooms?.links ?? {}).find(([, l]) => l.kind === 'entrance' && l.ends.some((e) => 'room' in e && e.room === room));
      if (door) state.pickLink(door[0]);
      else state.openTool('markEntrance');
      return ctx.status(door ? t.hangarThere : t.hangarMark);
    }
    case 'pads': {
      const a = room === null ? null : await d.host().interior<'uses'>({ kind: 'uses', room: roomRefOf(room) });
      const station = a?.ok ? a.found.flatMap((u) => u.parts).find((p) => rowOf(d.host().design, p)?.type === P.StationTransporter) : undefined;
      if (station !== undefined) return showInSystems(d, [station]);
      return place('station', P.StationTransporter);
    }
    case 'launcher': {
      const a = await window.drydock.ask({ message: t.launcherDoor, buttons: [t.newDoor, t.hasDoor, TEXT.interior.found.cancel], cancelId: 2 });
      if (a === 2) return;
      if (a === 1) return place('launcher', P.SpaceVehicleLauncher);
      state.openTool('door');
      return ctx.status(t.doorFirst);
    }
    default:
      place(kind, lastType.get(kind) ?? USE_TYPES[kind][0]!);
  }
}

/** The part types to choose among for a kind; none where it leads elsewhere. */
function typesOf(kind: api.UseKind): readonly number[] {
  return kind === 'pads' || kind === 'storage' || kind === 'hangar' ? [] : USE_TYPES[kind];
}
/** The part `part` takes its place from, by the rooms' records. */
export function attachedTo(d: InteriorDeps, part: number): number | undefined {
  for (const r of Object.values(d.host().companion.rooms?.rooms ?? {})) for (const u of r.uses) if (u.part === part) return u.to;
  return undefined;
}
/** An object by its own name, or by what it is and where. */
export function objectName(d: InteriorDeps, id: number): string {
  const { design, companion } = d.host();
  return partWords(design, companion, id) ?? TEXT.interior.problems.parts.thing;
}

// ------------------------------------------------------------------ the click in the view

/** How far a screen stands over the floor clicked, over the top of a console, and off a wall, in feet. */
const SCREEN_OVER_FLOOR_FT = 3.5;
const SCREEN_OVER_TOP_FT = 0.75;
/** How far under a ceiling the middle of a screen hangs. */
const SCREEN_UNDER_CEILING_FT = 1.5;
const OFF_WALL_FT = 0.05;

const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const along = (p: api.Vec3, v: api.Vec3, by: number): api.Vec3 => [p[0] + v[0] * by, p[1] + v[1] * by, p[2] + v[2] * by];
/** `v` with nothing of it along the unit `n`, of length 1; null when nothing is left. */
function across(v: api.Vec3, n: api.Vec3): api.Vec3 | null {
  const w = along(v, n, -dot(v, n));
  const l = Math.hypot(...w);
  return l < 1e-3 ? null : [w[0] / l, w[1] / l, w[2] / l];
}

/**
 * Where a part of `type` goes for a click at `point` on a surface facing `normal`, as addUse's `at` takes it: +z the side
 * people see, +y its top. A screen on a wall lies on it; over a floor or a table it stands up facing the viewer, and so it hangs under a ceiling. What lies
 * on the floor lies flat with its head away from the viewer. `up` is the room's there, `toward` the way to the viewer.
 */
export function placeOn(type: number, point: api.Vec3, normal: api.Vec3, up: api.Vec3, toward: api.Vec3, floor: boolean): api.Mat4 {
  const viewer = across(toward, up) ?? across([0, 1, 0], up) ?? across([1, 0, 0], up)!;
  if (api.PART_REFERENCE[type]?.placement !== 'wall-quad') return api.useFrame(type, point, [-viewer[0], -viewer[1], -viewer[2]], up);
  if (dot(normal, up) < -LEVEL) return api.useFrame(type, along(point, up, -SCREEN_UNDER_CEILING_FT), viewer, up);
  if (dot(normal, up) > LEVEL) return api.useFrame(type, along(point, up, floor ? SCREEN_OVER_FLOOR_FT : SCREEN_OVER_TOP_FT), viewer, up);
  return api.useFrame(type, along(point, normal, OFF_WALL_FT), normal, across(up, normal) ?? up);
}

/** Where a use of `type` goes for what the pointer is on: what lies on a floor goes to the floor under a wall or a ceiling. Null: there is none. */
export function useAt(type: number, on: Aimed): api.Mat4 | null {
  const lies = api.PART_REFERENCE[type]?.placement !== 'wall-quad';
  if (lies && on.object === null && dot(on.normal, on.up) <= LEVEL) return on.floor ? placeOn(type, on.floor.at, on.floor.up, on.floor.up, on.toward, true) : null;
  return placeOn(type, on.point, on.normal, on.up, on.toward, on.object === null);
}

/** Attach to...: the next click on an object is what the picked station, screen, seat or berth takes its place from. Opened with a use, the next click is where that goes, in the room it falls in, and an object clicked is what it is attached to. */
export class AttachTool implements InteriorTool {
  readonly panel = el('div', 'attach-tool');
  private readonly part: number | null;
  private use: NonNullable<ToolWith['use']> | null;
  private readonly aim: RoomAim;
  private over = false;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.uses;
    const w = d.state.toolWith;
    this.use = w.use ?? null;
    this.part = this.use ? null : (w.part ?? d.ctx.selection.active);
    const what = this.use ? t.kinds[this.use.kind] : this.part === null ? '' : objectName(d, this.part);
    this.panel.append(el('p', 'what', what), ...this.types(), el('p', 'note', this.prompt()), button(t.done, () => d.state.openTool(null)));
    this.aim = new RoomAim(d, () => this.use?.room ?? null);
  }

  /** Which of the kind's parts it is, where there is a choice. */
  private types(): HTMLElement[] {
    const { use } = this;
    const list = use ? typesOf(use.kind) : [];
    if (!use || list.length < 2) return [];
    // The names are the game's: what each shows tells which is the map of a planet.
    const purposeOf = (type: number): string => (use.kind === 'screen' ? (api.PART_REFERENCE[type]?.purpose ?? '') : '');
    const what = el('p', 'note', purposeOf(use.type));
    const pick = new Choice<string>((v) => {
      this.use = { ...this.use!, type: Number(v) };
      lastType.set(use.kind, Number(v));
      this.aim.again();
      setText(what, purposeOf(Number(v)));
    });
    pick.show(list.map((x) => ({ value: String(x), label: typeTitle(x) })), String(use.type));
    return [field(TEXT.interior.uses.which, pick.element), ...(use.kind === 'screen' ? [what] : [])];
  }

  prompt(): string {
    const t = TEXT.interior.uses;
    return this.use ? t.placePrompt : this.part === null ? t.attachNothing : t.attachPrompt;
  }

  hover(px: Px): void {
    if (this.aim.busy) return;
    const put = this.use ? this.placing(px) : null;
    this.aim.show(put && 'edits' in put ? put : null);
  }

  click(px: Px): boolean {
    if (this.aim.busy) return true;
    const t = TEXT.interior.uses;
    if (this.use) {
      const put = this.placing(px);
      if (!put) this.d.ctx.status(TEXT.interior.place.nowhere);
      else if ('edits' in put) void this.send(t.label.add(typeTitle(this.use.type)), [put.room], put.edits, false);
      else this.d.ctx.status(t.inNoRoom, 'warning');
      return true;
    }
    if (this.part === null) return false;
    const surface = this.aim.landing(px)?.surface;
    const to = surface && 'part' in surface ? surface.part : undefined;
    if (to === undefined || to === this.part) {
      this.d.ctx.status(t.attachPrompt);
      return true;
    }
    const room = this.d.state.view?.rooms.find((r) => r.contents.includes(this.part!));
    void this.send(t.label.attach, room ? [room.id] : [], [api.attachUse(this.part, to)], true);
    return true;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    // The room or the part it was opened for is gone: there is nothing left to click for.
    const gone = this.use ? what.has('view') && this.use.room !== null && this.d.state.row(this.use.room) === null && !this.adopted() : what.has('design') && this.part !== null && rowOf(this.d.host().design, this.part) === null;
    if (gone) this.d.state.openTool(null);
    if (what.has('design')) this.aim.again();
  }

  dispose(): void {
    this.over = true;
    this.aim.dispose();
  }

  /** A found room has another name once it is kept track of: the tool is opened again for it. */
  private adopted(): boolean {
    const { state } = this.d;
    if (!this.use || state.rooms.length !== 1 || state.activeRoom === null) return false;
    const room = state.activeRoom;
    const use = this.use;
    queueMicrotask(() => {
      if (!this.over) state.openTool('attach', { use: { ...use, room } });
    });
    return true;
  }

  private async send(label: string, rooms: readonly RoomId[], edits: readonly api.Edit[], close: boolean): Promise<void> {
    const made = await this.aim.sending(() => commitRooms(this.d, label, rooms, edits));
    if (made && close && !this.over) this.d.state.openTool(null);
    // It leaves the view as soon as it is made, which would read as a failure.
    if (made && this.use && (this.use.kind === 'berth' || this.use.kind === 'post') && !this.d.state.gameParts) this.d.ctx.status(TEXT.interior.uses.outOfSight(typeTitle(this.use.type)));
  }

  /** Null: nothing is there. With no edits: what is there is in no room. */
  private placing(px: Px): { readonly room: RoomId; readonly edits: readonly api.Edit[] } | { readonly room: null } | null {
    const use = this.use!;
    const on = this.aim.at(px);
    if (!on || on.room === null) return on;
    const at = useAt(use.type, on);
    if (!at) return null;
    const attach = on.object !== null && ATTACHABLE.has(use.kind);
    return { room: on.room, edits: [api.addUse(roomRefOf(on.room), { kind: use.kind, type: use.type, at, ...(attach ? { attachTo: on.object } : {}) })] };
  }
}
