// SPDX-License-Identifier: MIT
// Placing and arranging what stands in rooms. A picked thing drags over floors, walls, ceilings and other things and stands
// on what is under the pointer, as placeOn puts it: the drag is the edit on a trial, one step at the release. Put on wall
// waits for a click on the wall. Row, Ring, Mirror, Align and Space evenly each have a form: the view shows the result as
// the fields change, and nothing changes until Apply. In Align and Space evenly the part that stays is marked.
//
// Prior art: level editors' placement on the surface under the pointer; Inkscape's align with a named reference.
import * as api from '@drydock-soh/core/api';
import type { PreviewAnswer } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import { partHit, surfaceHit } from '../view/landing';
import { offSurface } from '../view/room-surfaces';
import { reportRefusal } from '../workspaces';
import { boxAbout, boxEdges, pickedThings, roomOfThing, thingRoomRef } from './contents';
import type { InteriorDeps, Mods, Px } from './deps';
import { EditDrag, Newest, type ActiveDrag, type GripSource, type Press } from './drag';
import { INK, Sketchpad } from './draw';
import { commitRooms, inTurn } from './room-edits';
import { Snapper } from './snaps';
import type { InteriorChange } from './state';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';

export type ArrangeKind = 'row' | 'ring' | 'mirror' | 'align' | 'space';
type SurfaceHit = NonNullable<ReturnType<typeof surfaceHit>>;

/** The face under the pointer, past the parts in `leave`, or the side of a room that nothing is drawn on; null for nothing there. */
function hitUnder(d: InteriorDeps, px: Px, leave: readonly number[]): SurfaceHit | null {
  const v = d.ctx.view;
  const hit = surfaceHit(v.scene, v.viewport.ray(px), new Set([...v.shown.unpickable(), ...leave]));
  return hit && (!('part' in hit) || hit.face >= 0) ? hit : null;
}
/** The same as placeOn takes it, `by` feet along from the pointer's place. */
function onHit(hit: SurfaceHit, by: api.Vec3 = [0, 0, 0]): api.ContentsSurface {
  const moved = ([x, y, z]: api.Vec3): api.Vec3 => [x + by[0], y + by[1], z + by[2]];
  return 'part' in hit ? { part: hit.part, face: hit.face, at: moved(hit.point) } : { room: hit.room, side: hit.side, at: moved(offSurface(hit)) };
}
export function surfaceUnder(d: InteriorDeps, px: Px, leave: readonly number[]): api.ContentsSurface | null {
  const hit = hitUnder(d, px, leave);
  return hit && onHit(hit);
}

/** Keep turn, kept while the window is open: placing moves the things and turns nothing, by the drag and by Put on alike. */
let turnKept = false;
export const keepsTurn = (): boolean => turnKept;
export function setKeepTurn(on: boolean): void {
  turnKept = on;
}
const placing = (): api.PlaceOnOptions => (turnKept ? { keepTurn: true } : {});

/**
 * The surface under the pointer with the things' place on it snapped: the middle of their base, or a corner or a side of
 * it, goes to the nearest point a room drag snaps to (snaps.ts: rooms' corners, the middles of their walls and of the
 * rooms, the hull, the floors), within its 8 px, along the surface. `half`: half the things' box along the ship's axes;
 * `axes`: the room's own x and y, in the ship.
 */
function snapped(snapper: Snapper, hit: SurfaceHit, half: api.Vec3, axes: readonly api.Vec3[], mods: Mods): api.ContentsSurface {
  const { normal: n, point } = hit;
  const along = (v: api.Vec3): number => v[0] * n[0] + v[1] * n[1] + v[2] * n[2];
  // On a floor or a ceiling the footprint is known before the placing: the box along the room's axes, its heading kept.
  // On a wall it turns to the wall, so its middle alone snaps there.
  const up = axes[2]!;
  const flat = Math.abs(along(up)) > 0.7;
  const reach = (a: api.Vec3): number => Math.abs(a[0]) * half[0] + Math.abs(a[1]) * half[1] + Math.abs(a[2]) * half[2];
  const sides = flat ? axes.slice(0, 2).map((a) => a.map((x) => x * reach(a)) as unknown as api.Vec3) : [];
  const offsets: api.Vec3[] = [[0, 0, 0]];
  if (sides.length) for (const i of [-1, 0, 1]) for (const j of [-1, 0, 1]) if (i || j) offsets.push([0, 1, 2].map((k) => i * sides[0]![k]! + j * sides[1]![k]!) as unknown as api.Vec3);
  let best: { by: api.Vec3; far: number; from: api.Vec3 } | null = null;
  for (const o of offsets) {
    const from: api.Vec3 = [point[0] + o[0], point[1] + o[1], point[2] + o[2]];
    const s = snapper.at(from, mods);
    if (!s) continue;
    const d: api.Vec3 = [s.at[0] - from[0], s.at[1] - from[1], s.at[2] - from[2]];
    // Along the surface only: the things stay on what is under the pointer.
    const out = along(d);
    const by: api.Vec3 = [d[0] - out * n[0], d[1] - out * n[1], d[2] - out * n[2]];
    const far = Math.hypot(...by);
    if (!best || far < best.far) best = { by, far, from };
  }
  // Asked once more for the mark, which stands where the last one asked for snapped.
  snapper.at(best?.from ?? point, mods);
  return onHit(hit, best?.by);
}

/** Puts the picked things on the floor or under the ceiling of the room they stand in, where they are. */
export async function placeInRoom(d: InteriorDeps, side: 'floor' | 'ceiling'): Promise<void> {
  const t = TEXT.interior.contents;
  const ids = pickedThings(d);
  const room = ids.length ? roomOfThing(d, ids[0]!) : null;
  const box = boxAbout(d, ids);
  if (!room || !box) return void d.ctx.status(t.inNoRoom, 'warning');
  await commitRooms(d, side === 'floor' ? t.label.floor : t.label.ceiling, [], [api.placeOn(ids, { room: thingRoomRef(room), side, at: box.mid }, placing())]);
}

/** The drag of the picked things over what is under the pointer. It comes after every other grip of the tab. */
export class ContentsGrips implements GripSource {
  constructor(private readonly d: InteriorDeps) {}

  takes(px: Px, how?: Press): boolean {
    const { d } = this;
    if (how?.rest || how?.box || d.state.tool !== null || d.state.rooms.length) return false;
    const ids = pickedThings(d);
    if (!ids.length) return false;
    const v = d.ctx.view;
    const hit = partHit(v.scene, v.viewport.ray(px), v.shown.unpickable());
    return hit !== null && ids.includes(hit.part);
  }

  start(): ActiveDrag {
    const { d } = this;
    const ids = [...pickedThings(d)];
    const box = boxAbout(d, ids);
    const row = roomOfThing(d, ids[0]!);
    const frame = row?.key ? d.host().companion.rooms?.rooms[row.key]?.frame : undefined;
    const axes: api.Vec3[] = frame ? [0, 1, 2].map((c) => [frame[c]!, frame[4 + c]!, frame[8 + c]!]) : [[1, 0, 0], [0, 1, 0], [0, 0, 1]];
    const half = (box?.size.map((x) => x / 2) ?? [0, 0, 0]) as unknown as api.Vec3;
    let last: { readonly px: Px; readonly mods: Mods } | null = null;
    const move = (px: Px, mods: Mods): void => {
      last = { px, mods };
      const under = hitUnder(d, px, ids);
      if (!under) return drag.to(null);
      drag.to(snapped(snapper, under, half, axes, mods));
    };
    // Points come from the worker after the first ask, and Ctrl goes down and up: the place is worked out again.
    const snapper = new Snapper(d, () => void (last && drag.live && move(last.px, last.mods)));
    if (box) snapper.look({ min: box.min, max: box.max });
    const drag = new EditDrag<api.ContentsSurface | null>(d, {
      rooms: [],
      label: () => TEXT.interior.contents.label.place,
      edits: (on) => (on ? [api.placeOn(ids, on, placing())] : null),
      says: () => TEXT.interior.contents.dragging,
      ended: () => snapper.dispose(),
    });
    return {
      move,
      key: (e) => drag.key(e),
      release: () => {
        snapper.clear();
        void drag.release();
      },
      cancel: () => drag.cancel(),
    };
  }
}

/** Put on wall: the next click on a wall takes the picked things to it. */
export class WallTool implements InteriorTool {
  readonly panel = null;
  constructor(private readonly d: InteriorDeps) {}
  prompt(): string {
    return TEXT.interior.contents.clickWall;
  }
  click(px: Px): boolean {
    const { d } = this;
    const ids = pickedThings(d);
    const on = ids.length ? surfaceUnder(d, px, ids) : null;
    if (!on) d.ctx.status(TEXT.interior.contents.noWall, 'warning');
    else {
      void commitRooms(d, TEXT.interior.contents.label.wall, [], [api.placeOn(ids, on, placing())]).then((made) => {
        if (made && d.state.tool === 'putOnWall') d.state.openTool(null);
      });
    }
    return true;
  }
  dispose(): void {}
}

/** What each form was last set to, kept while the window is open. */
const chosen = {
  row: { count: 4, step: null as [number, number, number] | null },
  ring: { count: 6, sweep: 360 },
  mirror: 'x' as 'x' | 'y',
  align: { axis: 'x' as 'x' | 'y' | 'z', to: 'mid' as 'min' | 'mid' | 'max' },
  space: { axis: 'x' as 'x' | 'y' | 'z', how: 'even' as 'even' | 'gap', gapFt: 1 },
};

/** The form of one way of arranging the picked things. */
export class ArrangeTool implements InteriorTool {
  readonly panel: HTMLElement;
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly previews: Newest<readonly api.Edit[], PreviewAnswer>;
  private readonly offSelection: () => void;
  /** A ring's middle, a row's wall: taken from a click. */
  private through: api.Vec3 | null = null;
  private along: api.ContentsSurface | null = null;
  private step: [number, number, number];
  private shut = false;

  constructor(private readonly d: InteriorDeps, private readonly kind: ArrangeKind) {
    const t = TEXT.interior.contents;
    this.pad = new Sketchpad(d, 'arrange');
    this.previews = new Newest(
      (edits) => d.host().preview(api.handEdits(edits, d.host().companion)),
      (a) => {
        if (this.shut || !this.edits()) return;
        if (a.ok) d.previews.show(d, a);
        else if ('refused' in a) d.ctx.status(a.refused, 'warning');
      },
      (e) => reportRefusal(e, d.ctx.status),
    );
    // A row starts as wide as the set itself, so its copies touch.
    this.step = chosen.row.step ?? [boxAbout(d, pickedThings(d))?.size[0] ?? 4, 0, 0];
    this.form = new ToolForm(d, t.title[kind]);
    this.build();
    this.form.button(t.apply, () => void this.apply(), { primary: true, can: () => (this.edits() ? true : this.why()) });
    this.form.show();
    this.panel = this.form.element;
    this.offSelection = d.ctx.selection.onChange(() => this.again());
    this.again();
  }

  prompt(): string {
    const t = TEXT.interior.contents;
    if (this.kind === 'ring') return t.clickMiddle;
    if (this.kind === 'row') return t.rowPrompt;
    return t.formPrompt;
  }
  click(px: Px, _mods: Mods): boolean {
    if (this.kind === 'ring') {
      const hit = hitUnder(this.d, px, pickedThings(this.d));
      if (hit) this.through = hit.point;
      this.again();
      return true;
    }
    if (this.kind === 'row') {
      // A click on a wall runs the row along it; a click on a picked thing picks as ever.
      const on = surfaceUnder(this.d, px, pickedThings(this.d));
      if (!on) return false;
      this.along = on;
      this.again();
      return true;
    }
    return false;
  }
  key(e: KeyboardEvent): boolean {
    if (e.code !== 'Enter' && e.code !== 'NumpadEnter') return false;
    void this.apply();
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design') || what.has('view')) this.again();
  }
  dispose(): void {
    this.shut = true;
    this.previews.stop();
    this.offSelection();
    this.pad.dispose();
    this.form.dispose();
  }

  private build(): void {
    const t = TEXT.interior.contents;
    const f = this.form;
    const set = <T>(fn: (v: T) => void) => (v: T): void => {
      fn(v);
      this.again();
    };
    const axes = [['x', t.axis.x], ['y', t.axis.y], ['z', t.axis.z]] as const;
    switch (this.kind) {
      case 'row':
        f.count(t.count, () => chosen.row.count, set((n) => (chosen.row.count = n)), api.MAX_ARRAY_COUNT);
        ([t.across, t.deep, t.up] as const).forEach((name, i) =>
          f.length(name, () => this.step[i]!, set((ft) => {
            this.step[i] = ft;
            chosen.row.step = [...this.step];
          })),
        );
        f.words(() => (this.along ? t.alongWall : t.alongRoom));
        f.button(t.noWallAlong, () => {
          this.along = null;
          this.again();
        }, { can: () => (this.along ? true : null) });
        break;
      case 'ring':
        f.count(t.count, () => chosen.ring.count, set((n) => (chosen.ring.count = n)), api.MAX_ARRAY_COUNT);
        f.degrees(t.sweep, () => chosen.ring.sweep, set((n) => (chosen.ring.sweep = n)), { most: 360 });
        f.words(() => (this.through ? t.middleSet : t.clickMiddle));
        break;
      case 'mirror':
        f.choice(t.flip, [['x', t.leftRight], ['y', t.frontBack]], () => chosen.mirror, set((a: 'x' | 'y') => (chosen.mirror = a)));
        f.words(() => (this.room() ? t.acrossRoom : t.acrossShip));
        break;
      case 'align':
        f.choice(t.along, axes, () => chosen.align.axis, set((a: 'x' | 'y' | 'z') => (chosen.align.axis = a)));
        f.choice(t.to, [['min', t.low], ['mid', t.middle], ['max', t.high]], () => chosen.align.to, set((a: 'min' | 'mid' | 'max') => (chosen.align.to = a)));
        f.words(() => t.stays);
        break;
      case 'space':
        f.choice(t.along, axes, () => chosen.space.axis, set((a: 'x' | 'y' | 'z') => (chosen.space.axis = a)));
        f.choice(t.gaps, [['even', t.evenGaps], ['gap', t.setGap]], () => chosen.space.how, set((a: 'even' | 'gap') => (chosen.space.how = a)));
        f.length(t.gap, () => chosen.space.gapFt, set((ft) => (chosen.space.gapFt = ft)), { shown: () => chosen.space.how === 'gap' });
        f.words(() => (chosen.space.how === 'gap' ? t.stays : t.endsStay));
        break;
    }
  }

  private room(): api.RoomRef | null {
    const ids = pickedThings(this.d);
    const row = ids.length ? roomOfThing(this.d, ids[0]!) : null;
    return row ? thingRoomRef(row) : null;
  }
  /** Why there is nothing to apply. */
  private why(): string {
    const t = TEXT.interior.contents;
    if (!pickedThings(this.d).length) return TEXT.interior.needs.things;
    if (this.kind === 'ring' && !this.through) return t.clickMiddle;
    return TEXT.interior.needs.twoThings;
  }
  private edits(): readonly api.Edit[] | null {
    const ids = pickedThings(this.d);
    if (!ids.length) return null;
    switch (this.kind) {
      case 'row':
        return chosen.row.count < 2 ? null : [api.arrayContents(ids, { line: { count: chosen.row.count, step: [...this.step] }, ...(this.along ? { along: this.along } : {}) })];
      case 'ring':
        return chosen.ring.count < 2 || !this.through ? null : [api.arrayContents(ids, { radial: { count: chosen.ring.count, through: this.through, sweepDeg: chosen.ring.sweep } })];
      case 'mirror': {
        const room = this.room();
        const normal: api.Vec3 = chosen.mirror === 'x' ? [1, 0, 0] : [0, 1, 0];
        return [api.mirrorContents(ids, room === null ? { at: [0, 0, 0], normal } : { room, axis: chosen.mirror })];
      }
      case 'align':
        return ids.length < 2 ? null : [api.alignContents(ids, chosen.align.axis, chosen.align.to, ids[0]!)];
      case 'space':
        return ids.length < 2 ? null : [api.spaceContents(ids, chosen.space.axis, chosen.space.how === 'gap' ? { gapFt: chosen.space.gapFt } : {})];
    }
  }

  private again(): void {
    if (this.shut) return;
    this.form.show();
    this.mark();
    let edits: readonly api.Edit[] | null = null;
    try {
      edits = this.edits();
    } catch (e) {
      reportRefusal(e, this.d.ctx.status);
    }
    if (edits) return this.previews.want(edits);
    this.previews.forget();
    this.d.previews.show(this.d, null);
  }

  /** The part that stays, boxed; a ring's middle, dotted. */
  private mark(): void {
    const ids = pickedThings(this.d);
    const stays = this.kind === 'align' || (this.kind === 'space' && chosen.space.how === 'gap');
    const box = stays && ids.length ? boxAbout(this.d, this.d.ctx.view.things.at(ids[0]!).ids) : null;
    this.pad.lines(box ? boxEdges(box.min, box.max).map((points) => ({ points, color: INK.shape })) : []);
    this.pad.dots(this.kind === 'ring' && this.through ? [{ at: this.through, color: INK.shape }] : []);
    this.d.ctx.view.viewport.invalidate();
  }

  private async apply(): Promise<void> {
    await inTurn(this.d, async () => {
      // A second press waits for the first: with that one made the tool is shut, and there is nothing to make again.
      if (this.shut) return false;
      const edits = this.edits();
      if (!edits) {
        this.d.ctx.status(this.why(), 'warning');
        return false;
      }
      this.previews.forget();
      const made = await commitRooms(this.d, TEXT.interior.contents.label[this.kind], [], edits);
      if (made) this.d.state.openTool(null);
      return made;
    });
  }
}
