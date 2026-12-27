// SPDX-License-Identifier: MIT
// What a drawing starts in: the rooms and hull parts along the pointer's line, asked at each move of the pointer (land-height.ts has the rules), the key that goes on to the
// part behind, and what shows where it goes: the thing lit up with its name, a line round it at the height, and the height as a number that can be typed.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { RoomId, RoomListRow, RoomsView } from '../../shared/interior-protocol';
import { actionFor, ctrlHeld, withKeys } from '../../shared/keys';
import { questions } from '../../shared/questions';
import { TEXT } from '../../shared/text';
import { formatLength, fromDisplay } from '../units';
import { isClick } from '../view/navigation';
import { ownBox, rowOf } from '../view/part-rows';
import { drawnInView, labelOf } from '../view/picking';
import { shellOf } from '../view/room-down';
import { castInAndOut } from '../view/ship-ray';
import type { InteriorDeps, Px } from './deps';
import { INK, Sketchpad } from './draw';
import { heightFor, hullOf, joined, pointedFirst, sectionAt, spansOf, type Along, type Crossing, type Height, type Met, type Span } from './land-height';
import { releasePointerHint, showPointerHint } from './hands/line';
import { CATCH_PX } from './snaps';

// ------------------------------------------------------------------ what the pointer's line passes

interface PartsOf {
  /** The room each part is a wall or the space of. */
  readonly own: ReadonlyMap<number, RoomListRow>;
  /** What stands in a room: nothing is drawn inside a chair. */
  readonly stands: ReadonlySet<number>;
}
const sorted = new WeakMap<RoomsView, PartsOf>();
function partsOf(view: RoomsView): PartsOf {
  let o = sorted.get(view);
  if (!o) {
    const own = new Map(view.rooms.flatMap((r) => r.own.map((id) => [id, r] as const)));
    o = { own, stands: new Set(view.rooms.flatMap((r) => r.contents.filter((id) => !own.has(id)))) };
    sorted.set(view, o);
  }
  return o;
}

/** The shells of walked parts, by the part, which a step that leaves it alone keeps. */
const shells = new WeakMap<object, ReturnType<typeof shellOf>>();
function shellIn(design: api.Design, id: number): ReturnType<typeof shellOf> {
  const part = api.getPart(design, id);
  if (!part) return null;
  let s = shells.get(part);
  if (s === undefined) shells.set(part, (s = shellOf(design, id)));
  return s;
}

const [A, B, C, AT] = [new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3(), new THREE.Vector3()];
function boxIn(design: api.Design, id: number): THREE.Box3 | null {
  const b = ownBox(design, id);
  return b && new THREE.Box3(new THREE.Vector3(...b.min), new THREE.Vector3(...b.max));
}
function meets(design: api.Design, id: number, ray: THREE.Ray): boolean {
  const box = boxIn(design, id);
  return box !== null && ray.intersectsBox(box);
}
/** Where the ray crosses the shell of a walked part, whose fronts look out of it. */
function crossingsIn(design: api.Design, id: number, ray: THREE.Ray): Crossing[] {
  const out: Crossing[] = [];
  for (const [a, b, c] of shellIn(design, id) ?? []) {
    if (!ray.intersectTriangle(A.set(...a), B.set(...b), C.set(...c), false, AT)) continue;
    out.push({ at: AT.distanceTo(ray.origin), into: B.sub(A).cross(C.sub(A)).dot(ray.direction) < 0 });
  }
  return out.sort((x, y) => x.at - y.at);
}

/** The stretch of the line that the view's cut leaves (ShipScene.clipPlanes). */
function uncut(ray: THREE.Ray, planes: readonly THREE.Plane[]): Span {
  let [from, to] = [0, Infinity];
  for (const p of planes) {
    const [over, way] = [p.distanceToPoint(ray.origin), p.normal.dot(ray.direction)];
    if (Math.abs(way) < 1e-9) {
      if (over < 0) return [0, 0];
    } else if (way > 0) from = Math.max(from, -over / way);
    else to = Math.min(to, -over / way);
  }
  return [from, to];
}

/** The rooms and hull parts that the ray goes through, the one that is pointed at first (pointedFirst). */
export function alongLine(d: InteriorDeps, ray: THREE.Ray): readonly Along[] {
  const { view } = d.ctx;
  const { design, companion } = d.host();
  const skip = view.shown.snapSkip();
  // A walked space is never drawn while Show Game Parts is off, and is where one is all the same: only one that the user hid, or that local view leaves out, is no place.
  const away = view.shown.putAway();
  const { own, stands } = d.state.view ? partsOf(d.state.view) : { own: new Map<number, RoomListRow>(), stands: new Set<number>() };
  const [near, far] = uncut(ray, view.scene.clipPlanes());
  const spans = (id: number, crossings: readonly Crossing[]): Span[] =>
    spansOf(crossings, boxIn(design, id)?.containsPoint(ray.origin) ?? false).flatMap(([a, b]): Span[] => (Math.min(b, far) > Math.max(a, near) ? [[Math.max(a, near), Math.min(b, far)]] : []));
  const at = (t: number): api.Vec3 => ray.at(t, AT).toArray();
  const along = (all: readonly Span[], what: Pick<Met, 'of' | 'floorZ' | 'floats' | 'madeOf'>): Along[] => {
    const first = all[0];
    // From inside, its way out is what one sees of it.
    return first ? [{ ...what, enter: at(first[0]), leave: at(first[1]), from: first[0] === 0 ? first[1] : first[0], to: all.at(-1)![1] }] : [];
  };

  const crossed = new Map<number, Crossing[]>();
  for (const { object, ...c } of castInAndOut(view.scene.root, ray)) {
    const id: unknown = object.userData.partId;
    if (typeof id !== 'number' || skip.has(id) || stands.has(id) || !(drawnInView(object) || view.scene.behindPreview(id)) || view.things.mainOf(id) !== id || rowOf(design, id)?.type !== api.PART_TYPES.Hull) continue;
    const has = crossed.get(id);
    if (has) has.push(c);
    else crossed.set(id, [c]);
  }
  const out: Along[] = [];
  /** Hull parts that are a room, or its walls. */
  const walls = new Map<RoomId, Span[]>();
  for (const [id, crossings] of crossed) {
    const room = own.get(id);
    if (room) walls.set(room.id, [...(walls.get(room.id) ?? []), ...spans(id, crossings)]);
    else out.push(...along(spans(id, crossings), { of: { part: id }, floorZ: null, floats: false }));
  }
  for (const r of d.state.view?.rooms ?? []) {
    // Where people walk is the room's inside, drawn or not; a room for looks has none, and is met by its walls.
    const walked = r.kind === 'look-only' ? [] : r.parts.filter((id) => !away.has(id) && meets(design, id, ray)).flatMap((id) => spans(id, crossingsIn(design, id, ray)));
    const all = joined(walked.length ? walked : (walls.get(r.id) ?? []));
    if (!all.length) continue;
    const record = r.key === null ? undefined : companion.rooms?.rooms[r.key];
    out.push(...along(all, { of: { room: r.id }, floorZ: r.floorFt, floats: record ? record.gravity[0]?.mode === 'none' : r.floorFt === null, madeOf: r.own.filter((id) => rowOf(design, id)?.type === api.PART_TYPES.Hull) }));
  }
  return pointedFirst(out);
}

// ------------------------------------------------------------------ the part behind

/** How often the key was pressed with the pointer in one place. */
let pressed: { readonly px: Px; readonly times: number } | null = null;
/** So many things are gone past at `px`. Moving on by more than a click starts over. */
export function behindAt(px: Px): number {
  if (pressed && !isClick(pressed.px, px)) pressed = null;
  return pressed?.times ?? 0;
}
export function goBehind(px: Px): void {
  const times = behindAt(px) + 1;
  pressed = { px: pressed?.px ?? px, times };
}
/** Whether a key is the one for the part behind. */
export const isBehindKey = (d: InteriorDeps, e: KeyboardEvent): boolean => actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, ['window'], d.ctx.keymap()) === 'interior.behind';

// ------------------------------------------------------------------ the height

/** A floor this far from what is pointed at, at most, is one beside it; and it is caught from at least so far over or under. */
const BESIDE_FT = 10;
const REACH_FT = 3;

const boxRound = (design: api.Design, ids: readonly number[]): THREE.Box3 => ids.reduce((all, id) => all.union(boxIn(design, id) ?? new THREE.Box3()), new THREE.Box3());

/** The floors of the rooms beside a thing that lie between its own top and bottom. */
function floorsBeside(d: InteriorDeps, m: Along): number[] {
  const { design } = d.host();
  const row = 'room' in m.of ? d.state.row(m.of.room) : null;
  const box = boxRound(design, hullOf(m).length ? hullOf(m) : (row?.parts ?? []));
  const round = box.clone().expandByScalar(BESIDE_FT);
  return (d.state.view?.rooms ?? []).flatMap((r) => (r.floorFt !== null && r !== row && r.floorFt >= box.min.z && r.floorFt <= box.max.z && round.intersectsBox(boxRound(design, r.parts)) ? [r.floorFt] : []));
}

const UP = new THREE.Vector3(0, 0, 1);
/** Whether a room's floor lies in a hull part, by the room and the part; asked once for each state of the design. */
const inside = new WeakMap<api.Design, Map<string, boolean>>();
function floorIn(d: InteriorDeps, r: RoomListRow, floorZ: number, part: number): boolean {
  const { design } = d.host();
  let of = inside.get(design);
  if (!of) inside.set(design, (of = new Map()));
  const key = `${r.id} ${part}`;
  let is = of.get(key);
  if (is === undefined) {
    const outline = r.plan?.outlines[0] ?? [];
    const middle = outline.reduce<api.Vec2>((m, p) => [m[0] + p[0] / outline.length, m[1] + p[1] / outline.length], [0, 0]);
    const drawn = d.ctx.view.scene.object(part);
    // From a little over the floor, which may lie on the hull's own, straight up: out of the part before into it. The core's isInsideFaces takes seconds for a large hull.
    is = outline.length > 0 && drawn !== null && spansOf(castInAndOut(drawn, new THREE.Ray(new THREE.Vector3(...middle, floorZ + 0.5), UP)), true)[0]?.[0] === 0;
    of.set(key, is);
  }
  return is;
}

/** How high what is drawn at `px` starts, and where (heightFor). */
export function startHeight(d: InteriorDeps, px: Px, o: { readonly middleFt: number; readonly typed: number | null; readonly round: boolean }): Height {
  const { state, ctx } = d;
  const { viewport } = ctx.view;
  const met = alongLine(d, viewport.ray(px));
  const behind = behindAt(px);
  const now = met.length ? met[behind % met.length]! : null;
  const row = state.activeRoom === null ? null : state.row(state.activeRoom);
  const floorZ = row?.floorFt ?? null;
  return heightFor({
    ...o, met, behind,
    picked: row && floorZ !== null ? { floorZ, inParts: new Set(now ? hullOf(now).filter((p) => floorIn(d, row, floorZ, p)) : []) } : null,
    floors: now && state.snap ? floorsBeside(d, now) : [],
    reachFt: now ? Math.max(REACH_FT, viewport.feetPerPixelAt(now.enter) * CATCH_PX) : 0,
  });
}

// ------------------------------------------------------------------ what shows of it

/** The line round a thing is cut this much over the height: a room's floor lies on it. */
const OVER_FT = 0.05;

/** What a thing is called where it is pointed at. */
function nameOf(d: InteriorDeps, of: Met['of']): string {
  return ('room' in of ? d.state.row(of.room)?.name : labelOf(d.host(), of.part)) ?? '';
}

/** Shows where a drawing goes, while one is begun or could be: call `clear` when it can't, and `dispose` at the end. */
export class LandMarks {
  private readonly pad: Sketchpad;
  private height: Height | null = null;
  /** The thing whose triangles are here, and they. */
  private lit: { readonly of: string; readonly corners: Float32Array } | null = null;
  private filled: Float32Array | null = null;
  private lineAt: number | null = null;
  private asks = false;
  private hints = false;

  /** `again`: the height was typed, or taken back. */
  constructor(private readonly d: InteriorDeps, name: string, private readonly again: () => void = () => undefined) {
    this.pad = new Sketchpad(d, name);
  }

  /** The height typed at the pointer, in feet; null for none. */
  get typed(): number | null {
    const v = this.asks ? this.d.ctx.view.pull.number.at(0) : null;
    return v === null ? null : fromDisplay(v, this.d.ctx.units());
  }
  /** The name of the thing that counts, for the label at the pointer. */
  get name(): string | null {
    return this.height?.of ? nameOf(this.d, this.height.of) : null;
  }

  /** The thing `h` goes by lights up, with a line round it at the height; the view's edge says its name, and the key where more lies behind. */
  show(h: Height): void {
    this.height = h;
    const corners = h.of && this.cornersOf(h.of);
    if (corners !== this.filled || h.z !== this.lineAt) this.pad.lines(corners ? sectionAt(corners, (this.lineAt = h.z) + OVER_FT).map((points) => ({ points, color: INK.hot })) : []);
    if (corners !== this.filled) this.pad.fillFaces((this.filled = corners));
    const { d } = this;
    const words = h.of ? [nameOf(d, h.of), ...(h.more ? [withKeys(TEXT.interior.hands.behind, d.ctx.keymap())] : [])].filter((w) => w !== '').join('. ') : '';
    if (words || this.hints) showPointerHint(d, words || null);
    this.hints = words !== '';
  }
  /** The same with no button held: the height stands at the pointer, for a digit to begin another. On a floor that shows there is nothing to ask. */
  ask(px: Px, h: Height): void {
    this.show(h);
    if (h.from === 'given') return this.askNot();
    const { number } = this.d.ctx.view.pull;
    if (!this.asks) {
      this.asks = true;
      number.clear();
      number.typed(this.again);
      number.entered(this.again);
    }
    number.show(px, formatLength(h.z, this.d.ctx.units()), { loose: true });
  }
  /** The drawing is begun: only the line at its height stays. */
  begun(): void {
    this.askNot();
    if (this.filled) this.pad.fillFaces((this.filled = null));
    if (this.hints) showPointerHint(this.d, null);
    this.hints = false;
  }
  clear(): void {
    this.begun();
    this.pad.clear();
    this.height = null;
  }
  dispose(): void {
    this.askNot();
    if (this.hints) releasePointerHint(this.d);
    this.pad.dispose();
  }

  private askNot(): void {
    if (!this.asks) return;
    this.asks = false;
    const { number } = this.d.ctx.view.pull;
    number.typed(null);
    number.entered(null);
    number.hide();
  }
  /** The triangles of a thing: of the hull parts that it is, else of where people walk in it. */
  private cornersOf(of: Met['of']): Float32Array {
    const { design } = this.d.host();
    const key = `${this.d.host().mark} ${JSON.stringify(of)}`;
    if (this.lit?.of === key) return this.lit.corners;
    const row = 'room' in of ? this.d.state.row(of.room) : null;
    const hull = 'part' in of ? [of.part] : (row?.own ?? []).filter((id) => rowOf(design, id)?.type === api.PART_TYPES.Hull);
    const all = (hull.length ? hull : (row?.parts ?? [])).map((id) => questions.corners({ design, companion: api.EMPTY_COMPANION }, id));
    const corners = new Float32Array(all.reduce((n, c) => n + c.length, 0));
    let n = 0;
    for (const c of all) {
      corners.set(c, n);
      n += c.length;
    }
    this.lit = { of: key, corners };
    return corners;
  }
}
