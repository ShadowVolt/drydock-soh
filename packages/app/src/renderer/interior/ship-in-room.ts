// SPDX-License-Identifier: MIT
// Try a ship in it: a design file, a typed size or a kind of vehicle shown in the picked room, at rest and along its way
// in, with the first hit marked. The ghost is dragged and turned, and the way in drawn anew. Three lines answer: whether
// the game lets it in, whether the whole ship fits and where it is tightest, and that the game checks only the pivot.
// Nothing of it enters the design: the file is held in the worker while the tool is open, and no edit is ever sent.
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import { roomRefOf, type CraftAsk, type InteriorAnswer, type RoomId } from '../../shared/interior-protocol';
import { FEET_PER_METER } from '../../shared/grid-snap';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { formatLength } from '../units';
import { bareMessage } from '../workspaces';
import type { InteriorDeps, Mods, Px } from './deps';
import { Newest, type ActiveDrag, type GripSource } from './drag';
import { FinePointer, INK, Sketchpad, column, dot, frameSurface, meet, minus, plus, pxBetween, shifted, size, times, turnedAbout } from './draw';
import { SNAP_PX } from './snaps';
import type { InteriorChange } from './state';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';

type Vehicle = Extract<CraftAsk, { vehicle: string }>['vehicle'];
/** What Drydock's rule keeps free all round (rust/src/interior/bays.rs CLEARANCE_FT). */
const CLEARANCE_FT = 1;
const KNOB_PX = 30;
/** The game's reasons that keep a ship out; the others are said and let it in. */
const KEEPS_OUT: ReadonlySet<api.BayWhy> = new Set<api.BayWhy>(['pivot-not-in-room', 'starts-inside-hull', 'line-blocked']);

/** The answer in words: the game's rule, Drydock's, and what the game leaves out. */
export function bayWords(f: api.BayFit, length: (ft: number) => string): readonly [string, string, string] {
  const t = TEXT.interior.bay;
  // Tried nowhere: there is no ship in the view, no mark and nothing to judge.
  if (f.rest === null) return [t.noPlace, '', t.pivotOnly(length(CLEARANCE_FT))];
  const { joins, why, moors } = f.game;
  const out = why.find((w) => KEEPS_OUT.has(w));
  const also = [...why.filter((w) => !KEEPS_OUT.has(w)).map((w) => t.why[w]), ...(moors === null ? [t.noHold] : [])].join(' ');
  const game = !joins ? t.letsNot(t.why[out ?? 'pivot-not-in-room']) : also ? t.letsBut(also) : t.lets;
  const { clear, tightestFt, alongFt } = f.hull;
  const touches = tightestFt < 0.01;
  const where = alongFt === null ? (touches ? t.touchesAtRest : t.nearAtRest(length(tightestFt))) : touches ? t.touchesOnWay(length(alongFt)) : t.nearOnWay(length(tightestFt), length(alongFt));
  return [game, clear ? t.fits(length(tightestFt)) : f.tried > 1 ? `${t.noneOf(f.tried)} ${t.fitsNot(where)}` : t.fitsNot(where), t.pivotOnly(length(CLEARANCE_FT))];
}

/** What the status bar says: whether a craft is chosen, what is known of its fit, and whether that is being worked out. */
export function bayPrompt(chosen: boolean, f: api.BayFit | null, working: boolean): string {
  const t = TEXT.interior.bay;
  if (chosen && f) return f.rest ? t.drag : t.noPlace;
  return chosen && working ? t.working : t.prompt;
}

interface Asked {
  readonly host: DocumentHost;
  readonly room: RoomId;
  readonly craft: CraftAsk;
  readonly how: api.BayTry;
  /** The place core gives by itself is wanted first: the height the craft rests at belongs to it and its gear. */
  readonly settle: boolean;
}

export class ShipInRoom implements InteriorTool {
  /** The file, sizes or vehicle, Gear down or up, and the three lines. */
  readonly panel: HTMLElement;
  readonly grips: GripSource = {
    takes: (px) => this.holdAt(px) !== null,
    hover: (px) => {
      const hot = px ? this.holdAt(px) : null;
      if (hot === this.hot) return;
      this.hot = hot;
      this.draw();
    },
    start: (px) => this.drag(px),
  };
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly group = new THREE.Group();
  private readonly solid = new THREE.MeshLambertMaterial({ color: INK.shape, transparent: true, opacity: 0.55, side: THREE.DoubleSide });
  private readonly faint = new THREE.MeshLambertMaterial({ color: INK.shape, transparent: true, opacity: 0.2, depthWrite: false, side: THREE.DoubleSide, forceSinglePass: true });
  private readonly rest = new THREE.Mesh(new THREE.BufferGeometry(), this.solid);
  private readonly onWay = new THREE.Mesh(this.rest.geometry, this.faint);
  private readonly asks: Newest<Asked, InteriorAnswer<'bay'>>;
  private readonly offDraw: () => void;

  private kind: 'file' | 'box' | 'vehicle' = 'file';
  private file: { readonly host: DocumentHost; readonly token: number; readonly name: string } | null = null;
  private readonly box: [number, number, number] = [15, 25, 6].map((m) => m * FEET_PER_METER) as [number, number, number];
  private vehicle: Vehicle = 'space';
  private gear: api.DesignState['gear'] = 'extended';

  private room: RoomId | null = null;
  /** Where the user put it; null: where core rests it. */
  private put: api.Mat4 | null = null;
  /** Where it was before each drag, newest last. */
  private places: (api.Mat4 | null)[] = [];
  /** The way in as drawn, without its end, which is the resting place; null: straight. */
  private way: readonly api.Vec3[] | null = null;
  private drawing: readonly api.Vec3[] | null = null;
  private last: Px | null = null;
  private fit: api.BayFit | null = null;
  private refused: string | null = null;
  private working = false;
  private hot: 'body' | 'knob' | null = null;
  /** What the ghost's shape was made from. */
  private shape = '';
  private long = 0;
  private gone = false;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.bay;
    this.pad = new Sketchpad(d, 'way in');
    this.group.name = 'ship in room';
    for (const m of [this.rest, this.onWay]) {
      m.matrixAutoUpdate = false;
      m.visible = false;
      m.frustumCulled = false;
      this.group.add(m);
    }
    d.overlay.add(this.group);
    this.asks = new Newest(
      (q) => q.host.interior<'bay'>({ kind: 'bay', room: roomRefOf(q.room), craft: q.craft, how: q.how }),
      (a, q) => this.answered(a, q),
      (e) => {
        this.working = false;
        this.refused = bareMessage(String(e instanceof Error ? e.message : e));
        this.d.ctx.status(this.prompt());
        this.show();
      },
    );
    this.form = new ToolForm(d, t.title);
    this.form.words(() => (this.room === null ? t.noRoom : ''));
    this.form.choice<'file' | 'box' | 'vehicle'>(t.craft, [['file', t.kinds.file], ['box', t.kinds.box], ['vehicle', t.kinds.vehicle]], () => this.kind, (k) => {
      this.kind = k;
      this.fresh();
    });
    this.form.button(t.file, () => void this.choose(), { can: () => (this.kind === 'file' ? true : null) });
    this.form.words(() => (this.kind === 'file' ? (this.file ? t.chosen(this.file.name) : t.prompt) : ''));
    this.form.choice<api.DesignState['gear']>(t.gear, [['extended', t.gearDown], ['retracted', t.gearUp]], () => this.gear, (g) => {
      this.gear = g;
      this.again();
    }, () => this.kind === 'file');
    ([t.width, t.length, t.height] as const).forEach((name, i) => this.form.length(name, () => this.box[i]!, (ft) => {
      this.box[i] = ft;
      this.again();
    }, { least: 0.1, shown: () => this.kind === 'box' }));
    this.form.choice<Vehicle>(t.vehicle, (['ground', 'water', 'space', 'rocket'] as const).map((v) => [v, t.vehicles[v]] as const), () => this.vehicle, (v) => {
      this.vehicle = v;
      this.fresh();
    }, () => this.kind === 'vehicle');
    this.form.words(() => (this.kind === 'vehicle' ? t.standIn : ''));
    const there = (): boolean => this.fit?.rest != null;
    this.form.choice<boolean>(t.wayIn, [[false, t.straight], [true, t.drawn]], () => this.drawing !== null || this.way !== null, (drawn) => {
      this.drawing = drawn ? [] : null;
      this.way = null;
      this.d.ctx.status(this.prompt());
      this.again();
    }, there);
    this.form.button(t.pressEnter, () => this.endWay(), { primary: true, can: () => (this.drawing?.length ? true : null) });
    this.form.button(t.back, () => {
      this.places.push(this.put);
      this.put = null;
      this.again();
    }, { can: () => (there() && this.put ? true : null) });
    this.form.words(() => (this.working && !this.fit ? t.working : ''));
    this.form.words(() => this.refused ?? '', () => 'problem');
    const line = (i: 0 | 1 | 2): string => (this.fit ? bayWords(this.fit, (ft) => formatLength(ft, d.ctx.units()))[i] : '');
    this.form.words(() => line(0), () => (this.fit?.game.joins ? 'note' : 'problem'));
    this.form.words(() => line(1), () => (this.fit?.hull.clear ? 'note' : 'problem'));
    this.form.words(() => (this.fit?.launchers.length ? t.launchers(this.fit.launchers.filter((l) => l.clear).length, this.fit.launchers.length) : ''));
    this.form.words(() => line(2));
    this.form.words(() => (there() ? t.drag : ''));
    this.panel = this.form.element;
    this.offDraw = d.ctx.view.onDraw(() => this.follow());
    this.room = d.state.activeRoom;
    this.show();
  }

  prompt(): string {
    const t = TEXT.interior.bay;
    return this.room === null ? t.noRoom : this.drawing ? t.drawWay : bayPrompt(this.craft() !== null, this.fit, this.working);
  }

  /** Tries `craft`, keeping the ghost's place when only the gear changed. */
  try(craft: CraftAsk, how: api.BayTry): void {
    const { room } = this;
    if (room === null) return;
    this.working = true;
    this.refused = null;
    void this.shapeOf(craft);
    const key = JSON.stringify(craft);
    this.asks.want({ host: this.d.host(), room, craft, how: how.rest && this.settledFor !== key ? {} : how, settle: how.rest !== undefined && this.settledFor !== key });
    this.show();
  }
  /** The craft whose own resting height the user's place has. */
  private settledFor = '';

  hover(px: Px): void {
    this.last = px;
    if (this.drawing) this.draw();
  }

  click(px: Px, _mods: Mods): boolean {
    // With no way being drawn a click picks as ever: another room is tried in.
    if (!this.drawing) return false;
    const at = this.wayAt(px);
    if (at) {
      this.drawing = [...this.drawing, at];
      this.show();
    }
    return true;
  }
  key(e: KeyboardEvent): boolean {
    if (!this.drawing) return false;
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      this.endWay();
      return true;
    }
    if (e.code !== 'Backspace' || !this.drawing.length) return false;
    this.takeBack();
    return true;
  }
  undo(): (() => void) | null {
    if (this.drawing) return () => (this.drawing!.length ? this.takeBack() : void this.back());
    if (!this.places.length) return null;
    return () => {
      this.put = this.places.pop()!;
      this.again();
    };
  }
  /** Takes the last place of the way being drawn. */
  private takeBack(): void {
    this.drawing = this.drawing!.slice(0, -1);
    this.show();
  }
  back(): boolean {
    if (!this.drawing) return false;
    this.drawing = null;
    this.show();
    return true;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    const { activeRoom } = this.d.state;
    if (what.has('rooms') && activeRoom !== null && activeRoom !== this.room) {
      this.room = activeRoom;
      return this.fresh();
    }
    if (what.has('design')) this.again();
  }

  /** Lets the held file go. */
  dispose(): void {
    this.gone = true;
    this.asks.stop();
    this.offDraw();
    this.file?.host.dropImport(this.file.token);
    this.group.removeFromParent();
    this.rest.geometry.dispose();
    this.solid.dispose();
    this.faint.dispose();
    this.pad.dispose();
    this.form.dispose();
  }

  // ------------------------------------------------------------------ what is tried

  private craft(): CraftAsk | null {
    if (this.kind === 'box') return { box: [...this.box] as unknown as api.Vec3 };
    if (this.kind === 'vehicle') return { vehicle: this.vehicle };
    return this.file && { held: this.file.token, gear: this.gear };
  }
  /** Another craft or room: it starts from where core rests it. */
  private fresh(): void {
    this.put = this.way = this.drawing = this.fit = null;
    this.places = [];
    this.refused = null;
    this.settledFor = '';
    this.again();
    this.d.ctx.status(this.prompt());
  }
  private again(): void {
    const craft = this.craft();
    if (!craft || this.room === null) {
      this.asks.forget();
      this.working = false;
      this.fit = null;
      return this.show();
    }
    this.try(craft, this.how());
  }
  private how(): api.BayTry {
    const end = this.put ?? this.fit?.rest;
    return { ...(this.put ? { rest: this.put } : {}), ...(this.way && end ? { way: [...this.way, column(end, 3)] } : {}) };
  }

  private answered(a: InteriorAnswer<'bay'>, q: Asked): void {
    if (q.host !== this.d.host() || q.room !== this.room || JSON.stringify(q.craft) !== JSON.stringify(this.craft())) return;
    if (!a.ok && 'stale' in a) return; // a step is on its way: `update` asks again when it is here
    this.working = false;
    if (!a.ok) {
      this.fit = null;
      this.refused = bareMessage(a.refused);
      this.d.ctx.status(this.prompt());
      return this.show();
    }
    if (q.settle && this.put && a.found.rest) {
      // Its place on the floor stays as the user put it, at the height this craft rests at with its gear so.
      const up = column(a.found.rest, 2);
      this.put = times(shifted(plus([0, 0, 0], up, dot(minus(column(a.found.rest, 3), column(this.put, 3)), up))), this.put);
      this.settledFor = JSON.stringify(q.craft);
      return this.again();
    }
    this.settledFor = JSON.stringify(q.craft);
    // Said again when the first answer is in, and when a place to rest comes or goes.
    const told = this.fit === null || (this.fit.rest === null) !== (a.found.rest === null);
    this.fit = a.found;
    if (told) this.d.ctx.status(this.prompt());
    void this.shapeOf(q.craft, a.found.size);
    this.show();
  }

  private async choose(): Promise<void> {
    const host = this.d.host();
    const r = await window.drydock.pickKitLibrary();
    if (this.gone || this.d.host() !== host) return;
    if (!r.ok) {
      if (r.reason !== 'cancelled') this.d.ctx.status(r.reason, 'problem');
      return;
    }
    this.file?.host.dropImport(this.file.token);
    this.file = { host, token: host.holdImport(r.bytes), name: r.name };
    this.fresh();
  }

  /** Gives the ghost the craft's shape, once a craft. */
  private async shapeOf(craft: CraftAsk, size: api.Vec3 | null = null): Promise<void> {
    const key = JSON.stringify(craft);
    // A vehicle's size is core's, and comes with its answer.
    if (key === this.shape || ('vehicle' in craft && !size)) return;
    this.shape = key;
    const boxed = (size: api.Vec3): void => {
      this.long = size[1] / 2;
      this.dress(new THREE.BoxGeometry(...size));
    };
    if ('box' in craft) return boxed(craft.box);
    if ('vehicle' in craft) return size ? boxed(size) : undefined;
    const host = this.d.host();
    const a = await host.interior<'ghost'>({ kind: 'ghost', held: craft.held, gear: craft.gear });
    if (this.gone || this.shape !== key) return;
    if (!a.ok) {
      // The bay's answer says a refusal; after a step the next try asks again.
      this.shape = '';
      return;
    }
    const g = new THREE.BufferGeometry();
    g.setAttribute('position', new THREE.BufferAttribute(a.found.positions, 3));
    g.setAttribute('normal', new THREE.BufferAttribute(a.found.normals, 3));
    this.long = a.found.box.max[1];
    this.dress(g);
  }
  private dress(g: THREE.BufferGeometry): void {
    this.rest.geometry.dispose();
    this.rest.geometry = this.onWay.geometry = g;
    this.draw();
  }

  // ------------------------------------------------------------------ the view

  private show(): void {
    if (this.gone) return;
    this.form.show();
    this.draw();
  }

  /** Where the ghost stands now: where it is put, before the answer is here, else where core rests it. */
  private get stands(): api.Mat4 | null {
    return this.fit?.rest ? (this.put ?? this.fit.rest) : null;
  }
  private knob(): api.Vec3 | null {
    const m = this.stands;
    if (!m) return null;
    const at = plus(column(m, 3), column(m, 1), this.long);
    return plus(at, column(m, 1), this.d.ctx.view.viewport.feetPerPixelAt(at) * KNOB_PX);
  }

  private drawnFor = '';
  /** The knob stands off by pixels: drawn again when the zoom has changed. */
  private follow(): void {
    if (this.stands && this.zoom() !== this.drawnFor) this.draw();
  }
  private zoom(): string {
    const m = this.stands;
    return m ? this.d.ctx.view.viewport.feetPerPixelAt(column(m, 3)).toPrecision(3) : '';
  }

  private draw(): void {
    if (this.gone) return;
    this.drawnFor = this.zoom();
    const m = this.stands;
    const has = this.rest.geometry.getAttribute('position') !== undefined;
    this.rest.visible = m !== null && has;
    this.onWay.visible = false;
    if (!m) {
      this.pad.clear();
      return this.d.ctx.view.viewport.invalidate();
    }
    this.pose(this.rest, m);
    this.solid.color.set(this.hot === 'body' ? INK.hot : INK.shape);
    const f = this.fit!;
    const pivot = column(m, 3);
    const next = this.drawing && this.last ? this.wayAt(this.last) : null;
    const way = this.drawing ? [...this.drawing, ...(next ? [next] : []), pivot] : this.way ? [...this.way, pivot] : f.way;
    if (way && way.length > 1 && !this.drawing) {
      // At the first hit on the way, or where it comes from.
      const at = f.hull.alongFt === null ? way[0]! : along(way, f.hull.alongFt);
      this.pose(this.onWay, [m[0], m[1], m[2], at[0], m[4], m[5], m[6], at[1], m[8], m[9], m[10], at[2], 0, 0, 0, 1] as unknown as api.Mat4);
      this.onWay.visible = has;
    }
    const knob = this.knob()!;
    this.pad.lines([
      ...(way ? [{ points: way, color: INK.shape, dashed: this.drawing === null }] : []),
      { points: [plus(pivot, column(m, 1), this.long), knob], color: INK.grip },
    ]);
    this.pad.dots([
      { at: knob, color: this.hot === 'knob' ? INK.hot : INK.grip },
      ...(this.drawing ?? []).map((at) => ({ at, color: INK.shape })),
      ...(f.hull.clear || !f.hull.at ? [] : [{ at: f.hull.at, color: INK.wrong }]),
    ]);
    this.d.ctx.view.viewport.invalidate();
  }
  private pose(mesh: THREE.Mesh, m: api.Mat4): void {
    mesh.matrix.set(...(m as unknown as Parameters<THREE.Matrix4['set']>));
    mesh.matrixWorldNeedsUpdate = true;
  }

  private holdAt(px: Px): 'body' | 'knob' | null {
    if (this.drawing || !this.stands) return null;
    const v = this.d.ctx.view.viewport;
    const knob = this.knob()!;
    if (v.inFront(knob) && pxBetween(v.project(knob), px) < SNAP_PX) return 'knob';
    if (!this.rest.visible) return null;
    this.rest.updateWorldMatrix(true, false);
    const caster = new THREE.Raycaster();
    caster.ray.copy(v.ray(px));
    return caster.intersectObject(this.rest, false).length ? 'body' : null;
  }

  private drag(from: Px): ActiveDrag | null {
    const hold = this.holdAt(from);
    const was = this.stands;
    if (!hold || !was) return null;
    const before = this.put;
    const fine = new FinePointer(from);
    // On the level it rests at: the game has it on the floor there.
    const plane = frameSurface(was);
    const uv0 = meet(this.d, plane, from);
    if (!uv0) return null;
    const to = (m: api.Mat4): void => {
      this.put = m;
      // The figures follow, the newest place first; the ghost doesn't wait for them.
      const craft = this.craft();
      if (craft) this.try(craft, this.how());
    };
    return {
      move: (px, mods) => {
        const uv = meet(this.d, plane, fine.at(px, mods.shift));
        if (!uv) return;
        if (hold === 'body') return to(times(shifted(minus(plane.toShip(uv), plane.toShip(uv0))), was));
        const turn = Math.atan2(uv[1], uv[0]) - Math.atan2(uv0[1], uv0[0]);
        to(times(turnedAbout(column(was, 3), column(was, 2), (turn * 180) / Math.PI), was));
      },
      release: () => {
        if (this.put !== before) this.places.push(before);
        this.show();
      },
      cancel: () => {
        this.put = before;
        this.again();
      },
    };
  }

  // ------------------------------------------------------------------ the way in

  /** A place of the way: at the height the craft's pivot rests at, where the pointer is. */
  private wayAt(px: Px): api.Vec3 | null {
    const m = this.stands;
    const plane = m && frameSurface(m);
    const uv = plane && meet(this.d, plane, px);
    return uv ? plane.toShip(uv) : null;
  }
  private endWay(): void {
    if (this.drawing?.length) this.way = this.drawing;
    this.drawing = null;
    this.again();
    this.d.ctx.status(this.prompt());
  }
}

/** The place `ft` feet along a line. */
function along(line: readonly api.Vec3[], ft: number): api.Vec3 {
  let left = ft;
  for (let i = 1; i < line.length; i++) {
    const step = minus(line[i]!, line[i - 1]!);
    const far = size(step);
    if (far > 0 && left <= far) return plus(line[i - 1]!, step, left / far);
    left -= far;
  }
  return line.at(-1)!;
}
