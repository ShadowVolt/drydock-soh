// SPDX-License-Identifier: MIT
// Picking the Blender way: a click takes the nearest part, clicking the same spot again takes the one behind it,
// Shift-click adds to or removes from the selection. No DOM: the viewport turns a mouse position into a ray.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { isClick } from './navigation';
import { castOnce, type Cast } from './ship-ray';
import type { ShipScene } from './ship-scene';
import { TEXT } from '../../shared/text';
import type { PlacedStatus } from '../props/libraries';
import { designOfRow, rowOf, type PartRow } from './part-rows';
import { looseLabel, partWords } from './part-names';

const NONE: ReadonlySet<number> = new Set();

/**
 * Whether `o` is drawn: it and every parent visible, as three's renderer has it (the id pass, so box select, reads the
 * same). A part hideParts hides is not, so neither a click nor the hover tip can take a part the user can't see.
 */
export function drawnInView(o: THREE.Object3D | null): boolean {
  for (; o; o = o.parent) if (!o.visible) return false;
  return true;
}

/**
 * The ids of the parts `ray` passes through, nearest first, each once. In solid shading the scene's meshes have front
 * faces only, so a ray sees a part from outside and goes through what the game does not draw, a part's back, and a face
 * whose image is fully transparent. Under picksThrough (X-Ray or wireframe, ShipScene.setDisplay) the meshes take both
 * sides, so a ray meets a part through its front or its back face: the nearest part it passes through is first, and
 * clicking again in place takes the one behind, as in solid. Parts in `skip` (locked ones, which stay drawn) are passed
 * through, so the part behind takes the click. A hit the scene's clip planes cut away (the floor view, height cut and
 * clipping box: ShipScene.clipPlanes) is not drawn, so it is passed through too.
 * With one texture alone (ShipScene.setOnly) the faces that show it come before the glass round them; where the ray meets
 * none of them, the glass is what it takes, but for the hull round the rooms (ShipScene.setGlass), which it goes through.
 */
export function hitsAt(scene: ShipScene, ray: THREE.Ray, skip: ReadonlySet<number> = NONE, cast: Cast = castOnce(scene, ray)): number[] {
  const ids: number[] = [];
  /** The parts met through their glass. */
  const glass: number[] = [];
  const planes = scene.clipPlanes();
  for (const hit of cast()) {
    const id = hit.object.userData.partId;
    if (typeof id !== 'number' || ids.includes(id) || skip.has(id) || !drawnInView(hit.object)) continue;
    if (planes.some((p) => p.distanceToPoint(hit.point) < 0)) continue;
    // A face whose whole image is transparent is drawn as nothing, so it doesn't block the part behind it.
    if (scene.seesThrough(id, hit.face?.materialIndex)) continue;
    if (scene.only && scene.glass(id, scene.drawnMaps(id)?.drawnToFace[hit.faceIndex ?? -1] ?? -1)) {
      if (!glass.includes(id) && !scene.passes(id)) glass.push(id);
      continue;
    }
    ids.push(id);
  }
  // A path comes first: it shows through the ship, so a click on it takes it before what it lies behind.
  const last = (id: number): number => (scene.gameSide(id) === 'thin' ? 0 : 1);
  return (ids.length ? ids : glass).map((id, i) => ({ id, i, last: last(id) })).sort((a, b) => a.last - b.last || a.i - b.i).map((x) => x.id);
}

/** Where a run of clicks began, what was under it, and which of those the last click took. */
export interface ClickMemory {
  x: number;
  y: number;
  ids: readonly number[];
  index: number;
}

/**
 * The part a click at `at` takes, given the parts under it nearest first. A click within 3 px of where the run began,
 * over the same parts, takes the next one behind (wrapping to the nearest); any other click takes the nearest.
 */
export function choosePick(
  ids: readonly number[],
  at: readonly [number, number],
  mem: ClickMemory | null,
): { id: number | null; mem: ClickMemory | null } {
  if (ids.length === 0) return { id: null, mem: null };
  const same =
    mem !== null &&
    isClick([mem.x, mem.y], at) &&
    mem.ids.length === ids.length &&
    mem.ids.every((id, i) => id === ids[i]);
  if (!same) return { id: ids[0]!, mem: { x: at[0], y: at[1], ids: [...ids], index: 0 } };
  const index = (mem.index + 1) % ids.length;
  return { id: ids[index]!, mem: { ...mem, index } };
}

const NOTHING: ReadonlySet<number> = new Set();

/** What comes along with some picked parts (view/things.ts Things): their panel lines, and the rest of a station's set. */
export interface Along {
  linesOf(ids: readonly number[]): readonly number[];
  setOf(ids: readonly number[]): readonly number[];
  /** The parts set aside (hidden, locked, outside local view), which come along with nothing. */
  off?(): ReadonlySet<number>;
}

/**
 * The selected parts, in the order they were picked; the last one picked is the active one. A part that brings others along (a hull
 * its panel lines, a station its set) is in it by itself, and `along` names those: a panel or a tool works on `ids`, and what is done
 * to a whole thing (copy, delete, hide, lock) goes by `whole`, a move by `moving`.
 */
export class Selection {
  private list: number[] = [];
  private bare = false;
  private brings: Along | null = null;
  private readonly listeners = new Set<() => void>();
  private readonly nothing = new Set<() => void>();

  get ids(): readonly number[] {
    return this.list;
  }

  get active(): number | null {
    return this.list.length ? this.list[this.list.length - 1]! : null;
  }

  /** Whether the parts were taken by themselves (a double click, a row of the list), so that nothing comes along. */
  get alone(): boolean {
    return this.bare;
  }

  /** From now on `a` says what comes along. */
  bringing(a: Along): void {
    this.brings = a;
  }

  /** The panel lines of the hulls picked. */
  get lines(): readonly number[] {
    return this.bare || !this.list.length ? [] : this.takeable(this.brings?.linesOf(this.list) ?? []);
  }

  /** The parts that come along with those picked. */
  get along(): readonly number[] {
    return this.bare || !this.list.length || !this.brings ? [] : this.takeable([...new Set([...this.brings.linesOf(this.list), ...this.brings.setOf(this.list)])]);
  }

  /** Those picked and those that come along, the active one last. */
  get whole(): readonly number[] {
    return [...this.along, ...this.list];
  }

  /** The parts a move, a turn or a resize names: panel lines follow their hull by themselves, at their height over it. */
  get moving(): readonly number[] {
    return this.bare || !this.list.length || !this.brings ? this.list : [...this.takeable(this.brings.setOf(this.list)), ...this.list];
  }

  /** The parts set aside, which nothing done to a whole thing takes. */
  get aside(): ReadonlySet<number> {
    return this.brings?.off?.() ?? NOTHING;
  }

  private takeable(ids: readonly number[]): readonly number[] {
    const off = ids.length ? this.brings?.off?.() : undefined;
    return off?.size ? ids.filter((id) => !off.has(id)) : ids;
  }

  /** `id` alone; null clears, which is the user's wish for nothing picked at all (onNothing). */
  click(id: number | null): void {
    if (id === null) for (const fn of [...this.nothing]) fn();
    this.set(id === null ? [] : [id]);
  }

  /** Adds `id`, or removes it when already selected; null changes nothing. */
  shiftClick(id: number | null): void {
    if (id !== null) this.toggle([id]);
  }

  /** Adds the parts of one thing, or takes them out when all of them are selected. */
  toggle(ids: readonly number[]): void {
    const had = new Set(this.list);
    this.setMany(ids, ids.every((id) => had.has(id)) ? 'remove' : 'add');
  }

  /**
   * A box's parts: `ids` replace the selection, are added to it or are taken out of it. On replace and add the last
   * of `ids` becomes active (one already selected moves to the end); taking parts out leaves the order of the rest.
   */
  setMany(ids: readonly number[], how: 'replace' | 'add' | 'remove'): void {
    const these = new Set(ids);
    if (how === 'replace') return this.set([...these]);
    if (how === 'remove') return this.set(this.list.filter((id) => !these.has(id)));
    if (these.size === 0) return;
    this.set([...this.list.filter((id) => !these.has(id)), ...these]);
  }

  /** Drops the ids `present` says are gone (after an undo or a reload). */
  retain(present: (id: number) => boolean): void {
    this.set(this.list.filter(present), this.bare);
  }

  /** Calls `fn` when nothing is to be picked any more, also where no part was: what else can be picked goes too. */
  onNothing(fn: () => void): () => void {
    this.nothing.add(fn);
    return () => void this.nothing.delete(fn);
  }

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }

  /** The selection becomes `ids`, in that order (the last is active), with `alone` by themselves; nothing changes, and nobody is told, if it already is. */
  set(ids: readonly number[], alone = false): void {
    const next = [...ids];
    const bare = alone && next.length > 0;
    if (bare === this.bare && next.length === this.list.length && next.every((x, i) => x === this.list[i])) return;
    this.list = next;
    this.bare = bare;
    this.tell();
  }

  /** Tells every listener of the selection as it is: after the page's core failed, which may have kept some of them from hearing. */
  tell(): void {
    for (const fn of [...this.listeners]) {
      try {
        fn();
      } catch (err) {
        // One that fails keeps the others from nothing: the selection has to be the same everywhere.
        console.error('a listener of the selection failed', err);
      }
    }
  }
}

/**
 * Part `p` in words by itself, with no design to place it in: its display name, else its kind (part-names.ts). Its number
 * and group only with Show Game Parts on.
 */
export function partLabel(p: api.Part, name?: string | null, opts?: { group?: boolean }): string {
  return looseLabel(p.type, api.partTypeName(p.type), p.id, name ?? null, opts?.group === false ? '' : (p.header.group ?? ''));
}

/** A part in words, what it is and where (part-names.ts), from its row of the part table. */
export function rowLabel(p: PartRow, c: api.Companion, _opts?: { group?: boolean }): string {
  const d = designOfRow(p);
  return (d && partWords(d, c, p.id)) ?? looseLabel(p.type, p.typeName, p.id, nameIn(c, p.id), p.group);
}
/** The rowLabel of the part `id` names, or null when there is none. */
export function labelOf(host: { readonly design: api.Design; readonly companion: api.Companion }, id: number): string | null {
  const p = rowOf(host.design, id);
  return p && rowLabel(p, host.companion);
}

/**
 * Part `p`'s label (partLabel) with its display name from companion `c`. The name is read from `c.names` directly, not
 * through api.partName, whose companion check writes and reads the whole companion on each call: too slow for a list.
 * With `{ group: false }` the part's group is left out of the label.
 */
export function partLabelIn(p: api.Part, c: api.Companion, opts?: { group?: boolean }): string {
  return partLabel(p, nameIn(c, p.id), opts);
}

/**
 * Part `id`'s `label` with its prop's name and standing after it when it is a placed linked part ("Leg (Mesh #3), prop
 * Table: out of date"); `label` itself otherwise. The status bar and the hover name read it; a one-part lookup, so it
 * walks the placed props and never the rows.
 */
export function labelWithProp(label: string, c: api.Companion, id: number, status?: (placed: string) => PlacedStatus): string {
  const placed = c.props?.placed;
  if (!placed) return label;
  for (const [key, pp] of Object.entries(placed)) {
    if (!pp.parts.some((x) => x.id === id)) continue;
    const name = c.props?.libraries[pp.library]?.cache[pp.prop]?.name ?? pp.prop;
    const t = TEXT.placedStatus;
    const standing = status?.(key) ?? 'current';
    // Its body goes by the prop's name already, and that all is well needs no words.
    return standing === 'current' && label.startsWith(name) ? label : t.after(label, name, t[standing]);
  }
  return label;
}

/** Part `id`'s display name in companion `c`, or null; a companion made before part names were kept has none, as core reads it. */
export function nameIn(c: api.Companion, id: number): string | null {
  return (c.names ?? {})[String(id)] ?? null;
}
