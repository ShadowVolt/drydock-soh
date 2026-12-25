// SPDX-License-Identifier: MIT
// What the view is cut by, per tab and view state only (no undo step, nothing saved): the floor view (a cut a set
// height above the floor of rooms; Page Up and Page Down go to the next floor there is, by the heights of the rooms' floors, and a
// strip over the view sets the height, which goes along from floor to floor), the free height cut (a level
// cut, set in a strip over the view), and the clipping box (Alt+B, then a drag: only what lies inside four planes
// through the camera and the rectangle's edges is drawn, the planes staying where they were put as the camera moves).
// The floor view and the height cut are one cut: turning one on turns the other off. The box adds to the cut. While
// the camera stands or walks (camera-moves.ts), the cut drawn sits higher than the one set: the floor view's at the
// next floor over the one shown (none over the top one), so the room stood in shows whole with its ceiling;
// the height cut's at least STAND_CUT_OVER_EYE_FT over the eye. The set cut stays as it was, and comes back exactly
// when the camera moves away; a cut changed while standing is the set cut changed, raised again. The
// planes go to the scene (ShipScene.setClipPlanes, which picking and the id and depth passes follow) and, through the
// view, to the worker (WindowView.clip), for render_view's as_user.
//
// The Interior tab shows floors of its own (renderer/interior/floor-cut.ts). While it does, it stands in for the floor view
// (standIn): the floor view set here is left off and comes back as it was; the height cut and the box go on beside it.
//
// Prior art: Blender's clipping region (Alt+B, cleared with Alt+B), and The Sims' wall cutaway and floor stepping for
// the floor view's feel.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { formatLength, fromDisplay, parseLength, STAND_CUT_OVER_EYE_FT, toDisplay, withLengths } from '../units';
import { FLOOR_CUT_LIMITS_FT, type Units } from '../../shared/ipc';

/** The cut on now: none, the floor view over the floor at `z` feet, or the height cut at `z` feet. */
export type Cut = { kind: 'none' } | { kind: 'floor'; z: number } | { kind: 'height'; z: number };

const NONE: Cut = { kind: 'none' };

/** The lowest the ship is cut over a floor. */
const LEAST_FT = FLOOR_CUT_LIMITS_FT[0];
/** Floors this near in height are one, as the core reads them (rust/src/interior/floors.rs). */
const SAME_FT = 0.25;
/** The highest cut stands this far under the next floor, and over the ship's top: in one plane with a face, the view couldn't tell which side it is on. */
export const CUT_HAIR_FT = 0.01;

/** What a floor is called: by the rooms on it; `f` null: by its height alone. */
export function floorName(f: api.RoomFloor | null, z: number, u: Units): string {
  return f?.names.length ? TEXT.cut.floorOf(f.names) : TEXT.cut.floorAt(formatLength(z, u));
}

/** What stands in for the floor view while another tab shows floors its own way. */
export interface FloorStandIn {
  /** What it shows, for the status bar's note; null for nothing cut. */
  name(): string | null;
  /** The planes it cuts every part by. Not asked while the camera stands or walks: then nothing is cut. */
  planes(): readonly THREE.Plane[];
  /** How high over the floor shown its cut can go: the next floor or the ship's top; null with nothing shown. */
  topFt(): number | null;
  /** How high over the floor it is cut, where that goes by the room that is shown; null: at the height set for every floor. */
  aboveFt?(): number | null;
  /** The strip sets that height, or with null gives it back to the room. False: it is the height for every floor. */
  setAbove?(ft: number | null): boolean;
  /** The camera stands or walks now, or no longer. Told at once with how it is. */
  stood(on: boolean): void;
}

let page: CutView | null = null;
/** The page's own cuts (view-actions.ts makes them); null before that. */
export const pageCut = (): CutView | null => page;
export function setPageCut(c: CutView | null): void {
  page = c;
}

/** One of core's clip planes (keeping normal·p ≤ offset) as three.js keeps it (n·p + c ≥ 0): the normal turned round. */
function threePlane(p: { readonly normal: api.Vec3; readonly offset: number }): THREE.Plane {
  return new THREE.Plane(new THREE.Vector3(p.normal[0], p.normal[1], p.normal[2]).negate(), p.offset);
}

/** How far a box's highest corner is over a floor, `over` saying it of a place, with a hair more. */
export function topOver(box: { readonly min: api.Vec3; readonly max: api.Vec3 }, over: (p: api.Vec3) => number): number {
  const at = (i: number): api.Vec3 => [i & 1 ? box.max[0] : box.min[0], i & 2 ? box.max[1] : box.min[1], i & 4 ? box.max[2] : box.min[2]];
  return Math.max(...[0, 1, 2, 3, 4, 5, 6, 7].map((i) => over(at(i)))) + CUT_HAIR_FT;
}

/** The floor view, the height cut and the clipping box of one tab's view. */
export class CutView {
  private design: api.Design | null = null;
  private companion: api.Companion | null = null;
  private cutNow: Cut = NONE;
  private boxNow: readonly THREE.Plane[] | null = null;
  /** The eye's z in feet while the camera stands or walks, else null. */
  private eyeZ: number | null = null;
  private other: FloorStandIn | null = null;
  /** How high over a floor it is cut, as last set: a lower room in between is cut at its top, and the next floor again here. */
  private aboveFt: number;
  /** The design's floors, read when they are first asked for after a step. */
  private floorsNow: readonly api.RoomFloor[] | null = null;
  private readonly listeners = new Set<() => void>();

  constructor(private readonly o: { scene: { setClipPlanes(p: THREE.Plane[]): void }; invalidate(): void; status(text: string): void; units(): Units; aboveFt?: number }) {
    this.aboveFt = o.aboveFt ?? api.FLOOR_CUT_ABOVE_FT;
  }

  /** The height a floor is cut at over it that can be cut up to `top`. */
  aboveFor(top: number): number {
    return Math.min(this.aboveFt, top);
  }

  /** What the floor shown is cut at over it, and the most it can be; null with none shown, and while the camera stands or walks, as the cut is another then. */
  get floorHeight(): { readonly above: number; readonly top: number } | null {
    if (this.eyeZ !== null) return null;
    const c = this.cutNow;
    const top = this.other ? this.other.topFt() : c.kind === 'floor' ? this.topFor(c.z) : null;
    return top === null ? null : { above: this.other?.aboveFt?.() ?? this.aboveFor(top), top };
  }

  /** Cuts the floor shown, and those shown after it, `ft` over it, held to what the one shown can be cut at; null: as it is by itself. Answers the height to keep, or null when it is one room's. */
  setFloorHeight(to: number | null): number | null {
    const h = this.floorHeight;
    if (this.other?.setAbove?.(to === null ? null : Math.max(LEAST_FT, h ? Math.min(to, h.top) : to))) {
      this.apply();
      return null;
    }
    const ft = to ?? api.FLOOR_CUT_ABOVE_FT;
    this.aboveFt = Math.max(LEAST_FT, h ? Math.min(ft, h.top) : ft);
    this.apply();
    return this.aboveFt;
  }

  /** How far the next floor is over the one at `z`; over the top one, the highest of the ship. */
  private topFor(z: number): number {
    const next = this.floors().find((f) => f.z - z > LEAST_FT);
    if (next) return Math.max(LEAST_FT, next.z - z - CUT_HAIR_FT);
    const box = this.design ? api.designExtents(this.design).model : null;
    return Math.max(LEAST_FT, box ? topOver(box, (p) => p[2] - z) : LEAST_FT);
  }

  /** The cut on now. */
  get cut(): Cut {
    return this.cutNow;
  }

  /** The clipping box's four planes, or null with none set. */
  get box(): readonly THREE.Plane[] | null {
    return this.boxNow;
  }

  /**
   * The open design, after a step or an open: the floors are read again; one gone (its rooms deleted, say) turns the floor view off,
   * and the status bar says so.
   */
  setDesign(d: api.Design, c: api.Companion): void {
    this.design = d;
    this.companion = c;
    this.floorsNow = null;
    if (this.cutNow.kind === 'floor' && !this.rowAt(this.cutNow.z)) {
      this.cutNow = NONE;
      if (!this.other) this.o.status(TEXT.cut.floorGone);
    }
    this.apply();
  }

  /** `s` shows floors in place of the floor view from now on; null: the floor view as it was set is back. */
  standIn(s: FloorStandIn | null): void {
    this.other = s;
    s?.stood(this.eyeZ !== null);
    this.apply();
  }

  /** What the stand-in cuts by has changed. */
  redraw(): void {
    this.apply();
  }

  /** What the stand-in shows, null for nothing; undefined with none. */
  get standInShows(): string | null | undefined {
    return this.other ? this.other.name() : undefined;
  }

  /** Another design in the tab: no cut and no box, with nothing said. */
  clear(): void {
    this.cutNow = NONE;
    this.boxNow = null;
    this.apply();
  }

  /** The floor view on, at the floor under `near`, else the lowest, or off. With no rooms the status bar says so and nothing changes. */
  floorView(on: boolean, near: api.Vec3): void {
    if (!on) {
      if (this.cutNow.kind !== 'floor') return;
      this.cutNow = NONE;
      this.o.status(TEXT.cut.floorOff);
      return this.apply();
    }
    const floors = this.floors();
    const at = floors.filter((f) => f.z <= near[2] + SAME_FT).at(-1) ?? floors[0];
    if (!at) return this.o.status(TEXT.cut.noFloors);
    this.showFloor(at.z);
  }

  /**
   * Page Up (`by` 1) or Page Down (-1): the next floor there is, up or down. With the floor view off, it turns on at the floor under
   * `near`. At the top or the lowest one it stays, and the status bar says so.
   */
  step(by: 1 | -1, near: api.Vec3): void {
    if (this.cutNow.kind !== 'floor') return this.floorView(true, near);
    const { z } = this.cutNow;
    const floors = this.floors();
    const next = by > 0 ? floors.find((f) => f.z > z + SAME_FT) : floors.filter((f) => f.z < z - SAME_FT).at(-1);
    if (!next) return this.o.status(by > 0 ? TEXT.cut.top : TEXT.cut.bottom);
    this.showFloor(next.z);
  }

  /** The height cut at `z` feet (everything above it cut away), or off with null. */
  heightCut(z: number | null): void {
    if (z === null) {
      if (this.cutNow.kind !== 'height') return;
      this.cutNow = NONE;
    } else this.cutNow = { kind: 'height', z };
    this.apply();
  }

  /** The clipping box's four planes (boxPlanes), or null to clear it; the cut stays as it is. */
  clipBox(planes: readonly THREE.Plane[] | null): void {
    this.boxNow = planes && planes.length ? planes.map((p) => p.clone()) : null;
    this.apply();
  }

  /**
   * The camera stands or walks with its eye at `eyeZ` feet, or (null) no longer: the cut drawn rises while it does
   * (planes). Only a change to what is drawn redraws and is told.
   */
  stand(eyeZ: number | null): void {
    const c = this.cutNow;
    const was = this.eyeZ;
    this.eyeZ = eyeZ;
    const turned = (was === null) !== (eyeZ === null);
    if (turned) this.other?.stood(eyeZ !== null);
    const changed = c.kind === 'floor' || (turned && this.other) ? turned : c.kind === 'height' && this.heightAt(c.z, was) !== this.heightAt(c.z, eyeZ);
    if (changed) this.apply();
  }

  /** Whether the cut drawn sits higher than the one set, the camera standing or walking. */
  get raised(): boolean {
    const c = this.cutNow;
    if (this.eyeZ === null) return false;
    return (c.kind === 'floor' && !this.other) || (c.kind === 'height' && this.heightAt(c.z, this.eyeZ) !== c.z);
  }

  /** The height cut drawn: at `z`, or with an eye at `eyeZ`, at least STAND_CUT_OVER_EYE_FT over it. */
  private heightAt(z: number, eyeZ: number | null): number {
    return eyeZ === null ? z : Math.max(z, eyeZ + STAND_CUT_OVER_EYE_FT);
  }

  /** The floor view's planes for the floor at `z`; standing, the next floor over it, or none over the top one. */
  private floorPlanes(z: number): THREE.Plane[] {
    if (this.eyeZ === null) return [threePlane({ normal: [0, 0, 1], offset: z + this.aboveFor(this.topFor(z)) })];
    const above = this.floors().find((f) => f.z > z + SAME_FT);
    return above ? [threePlane({ normal: [0, 0, 1], offset: above.z })] : [];
  }

  /** The cut's planes, then the box's: what the scene is clipped by, and what the worker is told (WindowView.clip). */
  planes(): THREE.Plane[] {
    const out: THREE.Plane[] = [];
    const c = this.cutNow;
    if (this.other) out.push(...(this.eyeZ === null ? this.other.planes() : []).map((p) => p.clone()));
    else if (c.kind === 'floor') out.push(...this.floorPlanes(c.z));
    if (c.kind === 'height') out.push(threePlane({ normal: [0, 0, 1], offset: this.heightAt(c.z, this.eyeZ) }));
    if (this.boxNow) out.push(...this.boxNow.map((p) => p.clone()));
    return out;
  }

  /** The design's lowest and highest z in feet (the slider's range), or null for an empty design. */
  zRange(): [number, number] | null {
    const m = this.design ? api.designExtents(this.design).model : null;
    return m ? [m.min[2], m.max[2]] : null;
  }

  /** What the floor shown is called, by its rooms; null with the floor view off. */
  floorName(): string | null {
    const c = this.cutNow;
    return c.kind === 'floor' ? floorName(this.rowAt(c.z), c.z, this.o.units()) : null;
  }

  /** Calls `fn` after each change of the cut or the box; the returned function stops it. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  private floors(): readonly api.RoomFloor[] {
    return (this.floorsNow ??= this.design && this.companion ? api.roomFloors(this.design, this.companion) : []);
  }
  private rowAt(z: number): api.RoomFloor | null {
    return this.floors().find((f) => Math.abs(f.z - z) <= SAME_FT) ?? null;
  }

  private showFloor(z: number): void {
    this.cutNow = { kind: 'floor', z };
    this.o.status(TEXT.cut.floor(this.floorName() ?? ''));
    this.apply();
  }

  private apply(): void {
    this.o.scene.setClipPlanes(this.planes());
    this.o.invalidate();
    for (const fn of [...this.listeners]) fn();
  }
}

/**
 * What the view is cut by, for the status bar while it lasts: the floor shown or the height cut's height (in `u`), set
 * higher while the camera stands, and the clipping box; '' with neither.
 */
export function cutLabel(cut: Pick<CutView, 'cut' | 'box' | 'floorName' | 'raised'> & Partial<Pick<CutView, 'standInShows'>>, u: Units): string {
  const c = cut.cut;
  const other = cut.standInShows;
  const set = other ? TEXT.cut.shows.floor(other) : c.kind === 'floor' && other === undefined ? TEXT.cut.shows.floor(cut.floorName() ?? '') : c.kind === 'height' ? TEXT.cut.shows.height(formatLength(c.z, u)) : '';
  const main = cut.raised ? TEXT.cut.shows.raised(set) : set;
  if (!cut.box) return main;
  return main ? TEXT.cut.shows.withBox(main) : TEXT.cut.shows.box;
}

/**
 * The four planes through the camera and the screen rectangle's edges (`rect` in CSS pixels from the canvas's top left,
 * either corner first, on a canvas of `size`), each facing in, so a point inside the rectangle is kept (three.js's
 * n·p + c ≥ 0). In an orthographic view they are parallel to the view direction. The camera's matrices must be current.
 */
export function boxPlanes(camera: THREE.Camera, rect: { x0: number; y0: number; x1: number; y1: number }, size: { w: number; h: number }): THREE.Plane[] {
  const ndc = (x: number, y: number): [number, number] => [(x / size.w) * 2 - 1, 1 - (y / size.h) * 2];
  const [l, t] = ndc(Math.min(rect.x0, rect.x1), Math.min(rect.y0, rect.y1));
  const [r, b] = ndc(Math.max(rect.x0, rect.x1), Math.max(rect.y0, rect.y1));
  const at = (x: number, y: number, z: number): THREE.Vector3 => new THREE.Vector3(x, y, z).unproject(camera);
  const inside = at((l + r) / 2, (t + b) / 2, 0);
  // Each edge: two points on it at the near plane and one deeper, so the plane holds the edge's line of sight.
  const edges: [number, number, number, number][] = [
    [l, t, l, b],
    [r, t, r, b],
    [l, t, r, t],
    [l, b, r, b],
  ];
  return edges.map(([ax, ay, bx, by]) => {
    const p = new THREE.Plane().setFromCoplanarPoints(at(ax, ay, -1), at(bx, by, -1), at(ax, ay, 0.5));
    return p.distanceToPoint(inside) < 0 ? p.negate() : p;
  });
}

interface StripOptions {
  readonly cut: CutView;
  units(): Units;
  onUnits?: ((fn: () => void) => () => void) | undefined;
  readonly name: 'height' | 'floor';
  readonly label: string;
  tip(): string;
  /** The height set now and the slider's ends, in feet; null: the strip isn't there. */
  now(): { readonly ft: number; readonly lo: number; readonly hi: number } | null;
  set(ft: number): void;
  /** A change is over: the slider let go, a height typed. */
  settled?(): void;
  /** A button that puts a height back, as a double click on the slider does. */
  readonly back?: { readonly label: string; tip(): string; run(): void };
}

/** A cut's strip over the view: a length field in the window's unit and a slider. A change moves the cut at once; `onUnits` tells it of a unit switch. The returned function takes it out again. */
function strip(parent: HTMLElement, o: StripOptions): () => void {
  const { cut, units } = o;
  const el = document.createElement('div');
  el.className = 'cut-strip';
  el.dataset.cut = o.name;
  const label = document.createElement('span');
  label.textContent = o.label;
  const field = document.createElement('input');
  field.type = 'text';
  field.dataset.field = o.name === 'height' ? 'cut-height' : 'floor-cut-height';
  const slider = document.createElement('input');
  slider.type = 'range';
  slider.dataset.field = o.name === 'height' ? 'cut-slider' : 'floor-cut-slider';
  el.append(label, field, slider);
  let button: HTMLButtonElement | null = null;
  if (o.back) {
    const { back } = o;
    const put = (): void => {
      back.run();
      o.settled?.();
    };
    button = document.createElement('button');
    button.type = 'button';
    button.textContent = back.label;
    button.dataset.field = 'floor-cut-default';
    button.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
    button.addEventListener('click', put);
    slider.addEventListener('dblclick', put);
    el.append(button);
  }
  parent.append(el);
  const show = (): void => {
    const n = o.now();
    el.hidden = n === null;
    if (!n) return;
    const u = units();
    el.title = o.tip();
    if (button && o.back) button.title = o.back.tip();
    slider.min = String(toDisplay(Math.min(n.lo, n.ft), u));
    slider.max = String(toDisplay(Math.max(n.hi, n.ft), u));
    slider.step = 'any';
    slider.value = String(toDisplay(n.ft, u));
    if (document.activeElement !== field) field.value = formatLength(n.ft, u);
  };
  /** The height on now as the field shows it. */
  const shown = (): string => {
    const n = o.now();
    return n ? formatLength(n.ft, units()) : '';
  };
  field.addEventListener('change', () => {
    if (field.value === shown()) return;
    const ft = parseLength(field.value, units());
    if (ft === null) return show();
    o.set(ft);
    o.settled?.();
    // What it was held to, when that isn't what was typed.
    field.value = shown();
  });
  field.addEventListener('keydown', (e) => {
    // Enter keeps what was typed; Esc puts the height back first, so leaving the field changes nothing.
    if (e.key === 'Escape') field.value = shown();
    if (e.key === 'Enter' || e.key === 'Escape') field.blur();
  });
  slider.addEventListener('input', () => o.set(fromDisplay(Number(slider.value), units())));
  slider.addEventListener('change', () => o.settled?.());
  // Dragged, it gives the keys back to the view: Page Up is the next floor then, not the slider's own.
  slider.addEventListener('pointerup', () => slider.blur());
  show();
  const off = cut.onChange(show);
  // A unit switch shows the height in the new unit at once.
  const offUnits = o.onUnits?.(() => {
    // A height typed and not applied is dropped, as Esc drops it: it was meant in the old unit.
    if (document.activeElement === field) {
      field.value = shown();
      field.blur();
    }
    show();
  });
  return () => {
    off();
    offUnits?.();
    el.remove();
  };
}

/** The height cut's strip, over the design's z extent, shown while the height cut is on. */
export function heightStrip(parent: HTMLElement, cut: CutView, units: () => Units, onUnits?: (fn: () => void) => () => void): () => void {
  return strip(parent, {
    cut,
    units,
    onUnits,
    name: 'height',
    label: TEXT.cut.stripLabel,
    tip: () => TEXT.cut.stripTip,
    now: () => {
      const c = cut.cut;
      if (c.kind !== 'height') return null;
      const [lo, hi] = cut.zRange() ?? [c.z - 10, c.z + 10];
      return { ft: c.z, lo, hi };
    },
    set: (ft) => cut.heightCut(ft),
  });
}

/** The floor cut's strip: the height over the floor shown, by Floor View or in the Interior tab, up to the next floor. `save`: a height was set, for the tabs opened later. */
export function floorStrip(parent: HTMLElement, cut: CutView, units: () => Units, onUnits: (fn: () => void) => () => void, save: (ft: number) => void): () => void {
  let set: number | null = null;
  return strip(parent, {
    cut,
    units,
    onUnits,
    name: 'floor',
    label: TEXT.cut.floorStripLabel,
    tip: () => TEXT.cut.floorStripTip,
    now: () => {
      const h = cut.floorHeight;
      return h && { ft: h.above, lo: LEAST_FT, hi: h.top };
    },
    set: (ft) => void (set = cut.setFloorHeight(ft)),
    settled: () => {
      if (set !== null) save(Math.min(set, FLOOR_CUT_LIMITS_FT[1]));
      set = null;
    },
    back: { label: TEXT.cut.floorStripBack, tip: () => withLengths(TEXT.cut.floorStripBackTip, units()), run: () => void (set = cut.setFloorHeight(null)) },
  });
}
