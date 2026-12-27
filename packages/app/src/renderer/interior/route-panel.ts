// SPDX-License-Identifier: MIT
// Crew: Lay crew paths, how good the paths are, and the saved routes, each walked again after every edit. Keep crew paths up
// to date is the ship's own switch, saved with it (keep-paths.ts). Route picks two places and draws the way between them with its joints, or the place it breaks and why;
// doors and lifts can be set one by one. A route that needs a lift is information, never a problem.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RouteEnd, type RoomId, type SavedRoute } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { el, setText, syncChildren } from '../systems/dom';
import { VIEW_COLOURS } from '../theme';
import { hitsAt, nameIn } from '../view/picking';
import { figuresOf, rowOf } from '../view/part-rows';
import { reportRefusal } from '../workspaces';
import type { InteriorDeps, InteriorPanel, Mods, Px } from './deps';
import { button, Check, Choice, field, gray, Settled } from './fields';
import { Follower } from './follow';
import { JointMarks } from './joint-marks';
import { keepsPaths } from './keep-paths';
import { dot, plus } from './draw';
import { commitRooms } from './room-edits';
import type { InteriorChange } from './state';
import type { InteriorTool } from './tools';
import { landingAt, LEVEL } from './things/at-pointer';
import { objectName } from './things/attach-tool';

/**
 * Lays the crew's paths through `rooms`, or the ship with none. While they are kept up to date, a step that moved a room
 * lays the legs to its neighbors again as part of that step, after release and never during a drag (keep-paths.ts).
 * `replace` lays all of Drydock's anew, the ones that still pass too.
 */
export function layPaths(d: InteriorDeps, rooms: readonly RoomId[], replace = false): Promise<boolean> {
  const t = TEXT.interior.crew;
  const all = d.state.view?.rooms ?? [];
  // In a ship made elsewhere no room is Drydock's yet: they are taken over with the one question, those people walk in.
  const own = rooms.length || all.some((r) => r.key !== null) ? rooms : all.filter((r) => r.kind !== 'look-only').map((r) => r.id);
  const edit = api.layCrewPaths({ ...(own.length ? { rooms: own.map(roomRefOf) } : {}), ...(replace ? { replace: true } : {}) });
  return commitRooms(d, t.label.lay, own, [edit], (notes) => notes.map((n) => (n === '0 legs in 0 rooms.' ? t.noLegs : n)).join(' ') || null);
}

export class RoutePanel implements InteriorPanel {
  readonly element = el('div', 'route-panel');
  private readonly lay: HTMLButtonElement;
  private readonly anew: HTMLButtonElement;
  private readonly keep: Check;
  private readonly score = el('p', 'note');
  private readonly savedHead = el('h4', '', TEXT.interior.crew.saved);
  private readonly saved = el('div', 'lines');
  private readonly rows = new Map<string, { readonly root: HTMLElement; readonly glyph: HTMLElement; readonly name: HTMLButtonElement; readonly says: HTMLElement }>();
  private routes: readonly SavedRoute[] = [];
  private readonly scoreOf: Follower<'pathScore'>;
  private readonly routesOf: Follower<'savedRoutes'>;
  private readonly again: Settled;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.crew;
    this.scoreOf = new Follower<'pathScore'>({
      host: () => d.host(),
      ask: () => (this.element.hidden ? null : { kind: 'pathScore' }),
      got: (s) => setText(this.score, scoreWords(s)),
      failed: () => setText(this.score, ''),
    });
    this.routesOf = new Follower<'savedRoutes'>({
      host: () => d.host(),
      ask: () => ({ kind: 'savedRoutes' }),
      got: (r) => {
        this.routes = r;
        this.draw();
      },
    });
    // Both walk the whole ship, so they wait until the edits have stopped for a moment.
    this.again = new Settled(() => {
      this.scoreOf.changed();
      this.routesOf.changed();
    });
    this.lay = button('', () => void layPaths(d, d.state.rooms));
    this.anew = button(t.anew, () => void layPaths(d, [], true));
    this.anew.title = t.anewTip;
    const buttons = el('div', 'buttons');
    buttons.append(this.lay, this.anew);
    this.keep = new Check(t.keep, (on) => void commitRooms(d, on ? t.label.keep : t.label.leave, [], [api.keepCrewPaths(on)]).then(() => this.draw()), t.keepTip);
    this.element.append(buttons, this.keep.element, this.score, this.savedHead, this.saved);
    this.draw();
    this.again.again();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('view') || what.has('rooms') || what.has('game')) this.draw();
    if (what.has('design') || what.has('view')) this.again.again();
  }

  dispose(): void {
    this.again.stop();
    this.scoreOf.stop();
    this.routesOf.stop();
    this.element.remove();
  }

  private draw(): void {
    const t = TEXT.interior.crew;
    const { state } = this.d;
    const rooms = state.view?.rooms ?? [];
    this.element.hidden = rooms.length === 0;
    // The whole ship's stands in the row of tools already.
    this.lay.hidden = !state.rooms.length;
    setText(this.lay, t.layIn(state.rooms.length));
    const walked = state.rooms.length ? state.rooms.some((id) => state.row(id)?.kind !== 'look-only') : rooms.some((r) => r.kind !== 'look-only');
    gray(this.lay, walked ? null : t.nobodyWalks, t.layTip);
    gray(this.anew, walked ? null : t.nobodyWalks, t.anewTip);

    // The switch is part of the rooms record, which a ship gets with its first room kept track of.
    const off = rooms.some((r) => r.key !== null) ? null : t.noneKept;
    this.keep.show(keepsPaths(this.d.host().companion), off);
    this.keep.element.title = off ?? t.keepTip;

    const { probes } = this.d.host().companion;
    for (const name of [...this.rows.keys()]) if (!probes.some((p) => p.name === name)) this.rows.delete(name);
    syncChildren(this.saved, probes.map((p) => this.row(p.name)));
    this.savedHead.hidden = this.saved.hidden = probes.length === 0;
  }

  private row(name: string): HTMLElement {
    const t = TEXT.interior.crew;
    let r = this.rows.get(name);
    if (!r) {
      const { d } = this;
      r = { root: el('div', 'route-line'), glyph: el('span', 'glyph'), name: button(name, () => d.state.openTool('route', { route: name })), says: el('span', 'says') };
      r.name.title = t.openRoute;
      const drop = button(t.forget, () => {
        d.host().companionEdit(api.deleteProbe(name)).catch((e: unknown) => reportRefusal(e, d.ctx.status));
      });
      drop.title = t.forgetTip;
      r.root.append(r.glyph, r.name, r.says, drop);
      this.rows.set(name, r);
    }
    const now = this.routes.find((x) => x.name === name);
    r.glyph.className = `glyph ${now && !now.ok ? 'warning' : ''}`.trim();
    r.glyph.hidden = !now || now.ok;
    setText(r.says, !now ? '' : !now.ok ? t.broken : now.needsLift ? t.byLift : t.getsThere);
    r.root.title = now?.why ?? '';
    return r.root;
  }
}

/** A door of the way by the rooms it joins, as a way passes several. */
export function doorName(d: InteriorDeps, id: number): string {
  const e = d.host().companion.rooms;
  const link = Object.values(e?.links ?? {}).find((l) => l.part === id || l.parts.some((p) => p.part === id));
  const names = (link?.ends ?? []).flatMap((x) => ('room' in x ? (e!.rooms[x.room]?.name ?? []) : []));
  return names.length === 2 ? TEXT.interior.crew.doorBetween(names[0]!, names[1]!) : objectName(d, id);
}

/** How good the crew's paths are, in a sentence: whether everybody gets there, and how many turns it takes. */
export function scoreWords(s: api.PathScore): string {
  const t = TEXT.interior.crew;
  if (s.unreached > 0) return t.unreached(s.unreached);
  if (s.stopped > 0) return t.stopped(s.stopped);
  return s.totalFt > 0 ? t.reached(s.meanJoints.toFixed(1)) : t.noTrips;
}

/** What a route comes to, in words: how it goes, then why. `name`: a door's; `locked`: whether it is locked for who walks. */
export function routeWords(r: api.ShipRoute, o: { readonly numbers: boolean; readonly name: (door: number) => string; readonly locked: (door: number) => boolean }): { readonly says: string; readonly notes: readonly string[] } {
  const t = TEXT.interior.crew;
  const taken = r.walk.ok ? r.walk : r.withLifts?.ok ? r.withLifts : null;
  if (r.stoppedAt !== null && taken) {
    // Core's own sentence of it names the door by its number.
    const by = new RegExp(`\\b(?:part|door) ${r.stoppedAt}\\b`, 'i');
    return { says: t.stopsAt(o.name(r.stoppedAt)), notes: [t.notTied, ...r.notes.filter((n) => o.numbers || !by.test(n))] };
  }
  if (r.runsInto !== null && taken) {
    const by = new RegExp(`\\bpart ${r.runsInto}\\b`, 'i');
    return { says: t.runsInto(o.name(r.runsInto)), notes: [t.runsIntoWhy, ...r.notes.filter((n) => o.numbers || !by.test(n))] };
  }
  if (taken) {
    const open = r.walk.ok && !r.walk.fromInside && !r.walk.toInside;
    return { says: r.walk.ok ? t.onFoot(joints(taken)) : t.needsLift(r.lifts.map((l) => l.name).join(', ')), notes: [...(open ? [t.inTheOpen] : []), ...r.notes] };
  }
  const broken = r.withLifts?.failure ?? r.walk.failure;
  const shut = broken?.reason === 'separate-pieces' ? [...new Set(broken.switchedOff.map((s) => s.tiedTo.partId))].filter(o.locked) : [];
  // Core's sentence names parts by number: it is there for whoever shows the game's parts.
  const why = !broken ? [] : o.numbers ? [broken.text] : shut.length ? shut.map((id) => t.lockedFor(o.name(id))) : [t.failures[broken.reason]];
  return { says: t.breaks, notes: [...why, ...r.notes] };
}

// ------------------------------------------------------------------ the route tool

/** The parts a route can start or end at by the place of who uses them: stations, consoles, berths, posts and turrets. */
const P = api.PART_TYPES;
const hasPlace = (type: number): boolean =>
  (type >= P.StationCommand && type <= P.ConsoleTransporter) || (type >= P.BerthCapt && type <= P.BerthTroop) || type === P.Turret || type === P.TroopPost || type === P.CitizenPost || type === P.LivestockPost;
/** How far over a floor clicked the way starts, where a standing body's middle is, and how far off a wall. */
const MIDDLE_FT = 3;
const OFF_WALL_FT = 1.5;
const DOT_PX = 7;
const END_PX = 11;

type DoorState = 'open' | 'closed' | 'locked';

export class RouteTool implements InteriorTool {
  /** The two ends, the doors and lifts it meets with their states, what the game would take, and Save. */
  readonly panel = el('div', 'route-tool');
  private readonly fromText = el('span');
  private readonly toText = el('span');
  private readonly says = el('p', 'what');
  private readonly notes = el('div', 'notes');
  private readonly offer: HTMLButtonElement;
  private readonly offerNote = el('p', 'note');
  private readonly doors = el('div', 'doors');
  /** Who walks: crew and troops open a locked door their path is tied to, passengers don't. */
  private readonly who = new Choice<'crew' | 'passengers'>((v) => {
    this.state = { ...this.state, canUnlockDoors: v === 'crew' };
    if (this.from && this.to) this.ask(this.from, this.to, this.state);
    else this.draw();
  });
  private readonly rows = new Map<string, { readonly root: HTMLElement; show(): void }>();
  private readonly nameField = el('input');
  private readonly save: HTMLButtonElement;
  private readonly saveRow = el('div', 'buttons');

  private from: RouteEnd | null = null;
  private to: RouteEnd | null = null;
  private state: api.DesignState = api.FLIGHT_STATE;
  private route: api.ShipRoute | null = null;
  private why: string | null = null;
  /** The doors and lifts met since the ends were picked: one that was shut stays in the list, so it can be opened again. */
  private met: { readonly doors: Set<number>; readonly lifts: Set<number> } = { doors: new Set(), lifts: new Set() };
  /** Whether the name was typed: one given by the ends follows them. */
  private named = false;
  private segments: { readonly room: string; readonly n: number } | null = null;
  /** The rooms the ends are in, worked out once for each design. */
  private readonly places = new WeakMap<RouteEnd, { readonly design: api.Design; readonly view: unknown; readonly name: string }>();
  private readonly follower: Follower<'route'>;
  /** The numbers of doors that share a name, at the doors. */
  private readonly numbers: JointMarks;
  private readonly group = new THREE.Group();
  private readonly line = new THREE.LineBasicMaterial({ color: VIEW_COLOURS.measure, depthTest: false, transparent: true });
  private readonly gap = new THREE.LineDashedMaterial({ color: VIEW_COLOURS.marker, depthTest: false, transparent: true, dashSize: 0.6, gapSize: 0.4 });
  private readonly dots = new THREE.PointsMaterial({ color: VIEW_COLOURS.measure, size: DOT_PX, sizeAttenuation: false, depthTest: false, transparent: true });
  private readonly ends = new THREE.PointsMaterial({ color: VIEW_COLOURS.outlineActive, size: END_PX, sizeAttenuation: false, depthTest: false, transparent: true });

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.crew;
    this.follower = new Follower<'route'>({
      host: () => d.host(),
      ask: () => (this.from && this.to ? { kind: 'route', from: this.from, to: this.to, state: this.state } : null),
      got: (r) => this.got(r),
      failed: (why) => {
        this.route = null;
        this.why = why;
        this.draw();
      },
    });
    this.numbers = new JointMarks(d);
    this.group.name = 'route';
    d.overlay.add(this.group);
    this.offer = button('', () => void this.letCrew());
    this.nameField.type = 'text';
    this.nameField.setAttribute('aria-label', t.routeName);
    this.nameField.placeholder = t.routeName;
    this.nameField.addEventListener('input', () => (this.named = this.nameField.value.trim() !== ''));
    this.nameField.addEventListener('keydown', (e) => {
      if (e.key === 'Enter') void this.keep();
      if (e.key === 'Escape') {
        this.nameField.blur();
        e.stopPropagation();
      }
    });
    this.save = button(t.save, () => void this.keep());
    this.saveRow.append(this.nameField, this.save);
    this.notes.setAttribute('aria-live', 'polite');
    this.panel.append(field(t.who, this.who.element), field(t.from, this.fromText), field(t.to, this.toText), this.says, this.notes, this.offer, this.offerNote, this.doors, this.saveRow, button(t.close, () => d.state.openTool(null)));
    const saved = d.host().companion.probes.find((p) => p.name === d.state.toolWith.route);
    if (saved) {
      this.nameField.value = saved.name;
      this.named = true;
      for (const id of Object.keys(saved.state.doorIs ?? {})) this.met.doors.add(Number(id));
      for (const id of Object.keys(saved.state.liftAt ?? {})) this.met.lifts.add(Number(id));
      this.ask(saved.from, saved.to, saved.state);
    } else this.draw();
  }

  prompt(): string {
    return TEXT.interior.crew.prompt;
  }

  click(px: Px, _mods: Mods): boolean {
    const end = this.endAt(px);
    if (!end) {
      this.d.ctx.status(TEXT.interior.crew.nothingThere);
      return true;
    }
    if (this.from && !this.to) this.ask(this.from, end, this.state);
    else {
      // The third click begins another route.
      this.reset();
      this.from = end;
      this.draw();
    }
    return true;
  }

  /** The first end alone: a route that is found is looked at while the design changes, and Ctrl+Z is the design's. */
  undo(): (() => void) | null {
    return this.from && !this.to ? () => void this.back() : null;
  }
  back(): boolean {
    if (this.to) {
      this.to = null;
      this.route = null;
      this.why = null;
    } else if (this.from) this.reset();
    else return false;
    this.draw();
    return true;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) {
      // An end on a part that is gone can't be walked to: the route begins anew.
      const gone = (e: RouteEnd | null): boolean => e !== null && 'part' in e && rowOf(this.d.host().design, e.part) === null;
      if (gone(this.from)) this.reset();
      else if (gone(this.to)) {
        this.to = null;
        this.route = null;
      }
      this.follower.changed();
    }
    if (what.has('design') || what.has('view') || what.has('game')) this.draw();
  }

  /** Walks it again: the ends or a door's or lift's state changed. */
  ask(from: RouteEnd, to: RouteEnd, state: api.DesignState): void {
    this.from = from;
    this.to = to;
    this.state = state;
    this.why = null;
    this.follower.changed();
    this.draw();
  }

  dispose(): void {
    this.follower.stop();
    this.numbers.dispose();
    this.clear();
    this.d.overlay.remove(this.group);
    for (const m of [this.line, this.gap, this.dots, this.ends]) m.dispose();
    this.d.ctx.view.viewport.invalidate();
  }

  private reset(): void {
    this.from = this.to = null;
    this.route = null;
    this.why = null;
    this.state = { ...api.FLIGHT_STATE, canUnlockDoors: this.state.canUnlockDoors };
    this.met = { doors: new Set(), lifts: new Set() };
    this.named = false;
  }

  /** The place under the pointer: whoever's part it is, or the floor there. */
  private endAt(px: Px): RouteEnd | null {
    const { view } = this.d.ctx;
    const ray = view.viewport.ray(px as [number, number]);
    const { design } = this.d.host();
    // A berth or post is the game's side, which nothing lands on: while it shows it is met as a click meets it.
    const first = hitsAt(view.scene, ray, view.shown.unpickable())[0];
    if (first !== undefined && hasPlace(rowOf(design, first)?.type ?? -1)) return { part: first };
    const on = landingAt(this.d, px);
    if (!on) return null;
    const [v, by] = dot(on.normal, on.up) > LEVEL ? [on.up, MIDDLE_FT] : [on.normal, OFF_WALL_FT];
    return { at: plus(on.at, v, by) };
  }

  private got(r: api.ShipRoute): void {
    this.route = r;
    this.why = null;
    const { design } = this.d.host();
    const doorOf = (path: number | null): number | null => {
      const p = path === null ? null : api.getPart(design, path);
      const to = p && (p.type === P.PathWalk || p.type === P.PathLadder) ? Number(api.readSettings(p).assoc_part ?? 0) : 0;
      return rowOf(design, to)?.type === P.Door ? to : null;
    };
    for (const e of [r.walk, r.withLifts]) {
      for (const l of e?.legs ?? []) {
        const door = doorOf(l.partId);
        if (door !== null) this.met.doors.add(door);
        if (l.kind === 'lift' && l.partId !== null) this.met.lifts.add(l.partId);
      }
      // A way that is shut by a door names it, so that opening it here mends the route.
      if (e?.failure?.reason === 'separate-pieces') for (const s of e.failure.switchedOff) if (rowOf(design, s.tiedTo.partId)?.type === P.Door) this.met.doors.add(s.tiedTo.partId);
    }
    if (r.stoppedAt !== null) this.met.doors.add(r.stoppedAt);
    for (const l of r.lifts) this.met.lifts.add(l.lift);
    const room = this.closedRoom();
    if (room !== null && this.segments?.room !== room) {
      void this.d.host().interior({ kind: 'crewSegments', room }).then((a) => {
        if (a.ok) {
          this.segments = { room, n: a.found };
          this.draw();
        }
      });
    }
    this.draw();
  }

  /** The room for players only that would join the two places, by its key. */
  private closedRoom(): string | null {
    const name = this.route?.playersOnly ?? null;
    const rooms = Object.entries(this.d.host().companion.rooms?.rooms ?? {});
    return name === null ? null : (rooms.find(([, r]) => r.name === name && !r.crew)?.[0] ?? null);
  }
  /** The lift for players only that would, by its link. */
  private closedLift(): string | null {
    const name = this.route?.playersOnly ?? null;
    if (name === null || this.closedRoom() !== null) return null;
    const { companion, design } = this.d.host();
    const lifts = Object.entries(companion.rooms?.links ?? {}).filter(([, l]) => l.kind === 'lift' && !l.crew && l.part !== null);
    return lifts.find(([, l]) => (nameIn(companion, l.part!) ?? (rowOf(design, l.part!)?.group || `lift ${l.part}`)) === name)?.[0] ?? null;
  }

  private async letCrew(): Promise<void> {
    const t = TEXT.interior.crew;
    const [room, lift] = [this.closedRoom(), this.closedLift()];
    if (room !== null) await commitRooms(this.d, TEXT.interior.room.label.set(TEXT.interior.room.setWhat.crew), [room], [api.setRoom(room, { crew: true }), api.layCrewPaths({ rooms: [room] })]);
    else if (lift !== null) await commitRooms(this.d, t.label.rideLift, [], [api.setLiftLink(lift, { crew: true })]);
  }

  private async keep(): Promise<void> {
    const t = TEXT.interior.crew;
    const { d } = this;
    if (!this.from || !this.to) return;
    const name = this.nameField.value.trim();
    if (name === '') {
      this.nameField.focus();
      return;
    }
    const had = d.host().companion.probes.some((p) => p.name === name);
    if (had && d.state.toolWith.route !== name && (await window.drydock.ask({ message: t.replaceRoute(name), buttons: [t.replace, TEXT.interior.found.cancel], cancelId: 1 })) !== 0) return;
    try {
      await d.host().companionEdit(api.saveProbe({ name, from: this.from, to: this.to, state: this.state }));
      d.ctx.status(t.routeSaved(name));
    } catch (e) {
      reportRefusal(e, d.ctx.status);
    }
  }

  // ------------------------------------------------------------------ the panel

  private endName(e: RouteEnd | null): string {
    const t = TEXT.interior.crew;
    if (e === null) return t.notPicked;
    if ('part' in e) return objectName(this.d, e.part);
    // Which room a place is in is in the list's own terms: the room whose box holds it, the smallest first.
    const { design } = this.d.host();
    const had = this.places.get(e);
    if (had?.design === design && had.view === this.d.state.view) return had.name;
    let best: { readonly name: string; readonly size: number } | null = null;
    for (const r of this.d.state.view?.rooms ?? []) {
      const b = figuresOf(design, r.parts, ['box']).box;
      if (!b || !e.at.every((x, i) => x >= b.min[i]! && x <= b.max[i]!)) continue;
      const size = (b.max[0] - b.min[0]) * (b.max[1] - b.min[1]) * (b.max[2] - b.min[2]);
      if (!best || size < best.size) best = { name: r.name, size };
    }
    const name = best?.name ?? t.aPlace;
    this.places.set(e, { design, view: this.d.state.view, name });
    return name;
  }

  private draw(): void {
    const t = TEXT.interior.crew;
    const [from, to] = [this.endName(this.from), this.endName(this.to)];
    setText(this.fromText, this.from ? from : t.clickFrom);
    setText(this.toText, this.to ? to : this.from ? t.clickTo : t.notPicked);
    const r = this.route;
    const taken = r === null ? null : r.walk.ok ? r.walk : r.withLifts?.ok ? r.withLifts : null;
    const broken = r !== null && taken === null ? (r.withLifts?.failure ?? r.walk.failure) : null;
    const words = r && routeWords(r, { numbers: this.d.state.gameParts, name: (id) => this.doorNames().get(id) ?? doorName(this.d, id), locked: (id) => rowOf(this.d.host().design, id)?.type === P.Door && this.doorIs(id) === 'locked' });
    this.who.show([{ value: 'crew', label: t.walkers.crew }, { value: 'passengers', label: t.walkers.passengers }], this.state.canUnlockDoors ? 'crew' : 'passengers');
    setText(this.says, this.why ?? words?.says ?? (this.from && this.to ? t.walking : ''));
    this.says.hidden = this.says.textContent === '';
    this.says.title = broken?.text ?? '';
    this.notes.replaceChildren(...(words?.notes ?? []).map((x) => el('p', 'note', x)));

    const [room, lift] = [this.closedRoom(), this.closedLift()];
    this.offer.hidden = room === null && lift === null;
    setText(this.offer, room !== null ? t.letCrewUse(r!.playersOnly!) : t.letCrewRide);
    const n = room !== null && this.segments?.room === room ? this.segments.n : null;
    setText(this.offerNote, n === null ? '' : TEXT.interior.room.crewCost(n));
    this.offerNote.hidden = n === null;

    syncChildren(this.doors, [...this.doorRows(), ...[...this.met.lifts].map((id) => this.stateRow('lift', id))].filter((x) => x !== null));
    this.saveRow.hidden = !(this.from && this.to);
    if (!this.named && document.activeElement !== this.nameField) this.nameField.value = this.from && this.to ? t.routeBetween(from, to === t.aPlace ? t.aPlace.charAt(0).toLowerCase() + t.aPlace.slice(1) : to) : '';
    this.mark(r, taken, broken);
  }

  /** How door `id` stands for who walks: as it was set here, else open, but for one the ship is made with locked shut, which only crew open. */
  private doorIs(id: number): DoorState {
    const set = this.state.doorIs?.[id];
    if (set) return set;
    const { design } = this.d.host();
    const p = this.state.canUnlockDoors ? null : api.getPart(design, id);
    return p?.type === P.Door && api.readSettings(p).door_locked === true && api.storedStates(design, id)?.current !== api.DOOR_STATES.Open ? 'locked' : 'open';
  }
  /** The doors met by name, those of one name numbered as they are passed. */
  private doorNames(): ReadonlyMap<number, string> {
    const names = [...this.met.doors].map((id) => [id, doorName(this.d, id)] as const);
    return new Map(names.map(([id, name], i) => [id, names.filter((x) => x[1] === name).length > 1 ? `${name} ${i + 1}` : name]));
  }

  /** A row for each door met, as they are passed. Doors of one name, as those of a ship made elsewhere are, are numbered here and in the view. */
  private doorRows(): (HTMLElement | null)[] {
    const names = [...this.met.doors].map((id) => ({ id, name: doorName(this.d, id) }));
    const told = this.doorNames();
    const marks: { readonly words: string; readonly at: api.Vec3 }[] = [];
    const rows = names.map(({ id, name }, i) => {
      const row = this.stateRow('door', id);
      const shared = names.filter((x) => x.name === name).length > 1;
      const label = row?.querySelector<HTMLElement>('.name');
      if (label) setText(label, told.get(id)!);
      const b = row && shared ? this.d.ctx.view.scene.boxOf([id]) : null;
      if (b) marks.push({ words: String(i + 1), at: b.min.map((x, k) => (x + b.max[k]!) / 2) as unknown as api.Vec3 });
      return row;
    });
    this.numbers.set(marks);
    return rows;
  }

  /** The row that sets one door or lift for this route alone; null when the part is gone. */
  private stateRow(kind: 'door' | 'lift', id: number): HTMLElement | null {
    const t = TEXT.interior.crew;
    if (!rowOf(this.d.host().design, id)) return null;
    const key = `${kind}:${id}`;
    let row = this.rows.get(key);
    if (!row) {
      const set = (more: Partial<api.DesignState>): void => {
        if (this.from && this.to) this.ask(this.from, this.to, { ...this.state, ...more });
      };
      if (kind === 'door') {
        const pick = new Choice<DoorState>((v) => set({ doorIs: { ...this.state.doorIs, [id]: v } }));
        const root = field(doorName(this.d, id), pick.element, t.doorTip);
        row = { root, show: () => pick.show((['open', 'closed', 'locked'] as const).map((value) => ({ value, label: t.doorIs[value] })), this.doorIs(id)) };
      } else {
        const pick = new Choice<string>((v) => {
          const { [id]: _, ...rest } = this.state.liftAt ?? {};
          set({ liftAt: v === 'any' ? rest : { ...rest, [id]: v.slice(1) } });
        });
        const root = field(objectName(this.d, id), pick.element, t.liftTip);
        // A stop's name may be anything, the empty one too, so each value has a mark before it.
        const show = (): void => {
          const stops = api.liftStops(this.d.host().design).filter((s) => s.liftId === id);
          const at = this.state.liftAt?.[id];
          pick.show([{ value: 'any', label: t.anyStop }, ...stops.map((s) => ({ value: `=${s.stop}`, label: s.stop }))], at === undefined ? 'any' : `=${at}`);
        };
        row = { root, show };
      }
      this.rows.set(key, row);
    }
    row.show();
    return row.root;
  }

  // ------------------------------------------------------------------ the view

  private clear(): void {
    for (const c of [...this.group.children]) {
      (c as THREE.Line).geometry.dispose();
      this.group.remove(c);
    }
  }

  private mark(r: api.ShipRoute | null, taken: api.RouteExplanation | null, broken: api.RouteFailure | null): void {
    this.clear();
    const add = (o: THREE.Line | THREE.Points, order: number): void => {
      o.renderOrder = order;
      o.frustumCulled = false;
      this.group.add(o);
    };
    const of = (points: readonly api.Vec3[]): THREE.BufferGeometry => new THREE.BufferGeometry().setFromPoints(points.map((p) => new THREE.Vector3(...p)));
    // A route's first leg begins at its start, and each ends at the next joint.
    const legs = (taken ?? r?.walk)?.legs ?? [];
    if (legs.length) {
      const at = [legs[0]!.from, ...legs.map((l) => l.to)];
      add(new THREE.Line(of(at), this.line), 6);
      if (at.length > 2) add(new THREE.Points(of(at.slice(1, -1)), this.dots), 7);
    }
    const spot = (e: RouteEnd | null): api.Vec3 | null => {
      if (e === null) return null;
      if ('at' in e) return e.at;
      const b = this.d.ctx.view.scene.boxOf([e.part]);
      return b && [(b.min[0] + b.max[0]) / 2, (b.min[1] + b.max[1]) / 2, (b.min[2] + b.max[2]) / 2];
    };
    const ends = [legs[0]?.from ?? spot(this.from), legs.length && taken ? legs.at(-1)!.to : spot(this.to)].filter((p) => p !== null);
    if (ends.length) add(new THREE.Points(of(ends), this.ends), 8);
    if (broken?.reason === 'separate-pieces') {
      const l = new THREE.Line(of([broken.gap.a, broken.gap.b]), this.gap);
      l.computeLineDistances();
      add(l, 7);
    }
    this.d.ctx.view.viewport.invalidate();
  }
}

/** The joints a crew member passes on the way: where they stop and turn. */
function joints(r: api.RouteExplanation): number {
  return Math.max(0, r.legs.length - 1);
}
