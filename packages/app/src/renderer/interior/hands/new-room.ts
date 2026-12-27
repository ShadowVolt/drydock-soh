// SPDX-License-Identifier: MIT
// A drag from empty space in Layout draws a room: a box, 8 ft high. On a hull that shows whole it stands on what is under the press, its top, its side or its belly; else on
// the floor shown, or inside what is under the press (../place-tool.ts landOn). Through a hull that is glass the pointer goes, as every click does, since most rooms are drawn
// inside one; the status bar says then how the room comes to stand on it. With B or Shift the drag draws the box that picks, as it does
// everywhere else. Its room is made as Room › Box makes it (../made-room.ts). Its width, its length and the height it stands at are at the pointer and can be typed. The key
// for the part behind goes on to that, before the drag and during it.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { surfaceHit } from '../../view/landing';
import { rowOf } from '../../view/part-rows';
import { formatLength, fromDisplay } from '../../units';
import type { InteriorDeps, Mods, Px } from '../deps';
import type { ActiveDrag, GripSource, Press } from '../drag';
import { FinePointer, INK, Sketchpad, dot, meet, pieceLines } from '../draw';
import { LandMarks, goBehind, isBehindKey } from '../land-aim';
import { levelAt, levelSurface, type LevelSurface } from '../level-surface';
import { makeOne } from '../made-room';
import { landOn, starterPiece, type Landing } from '../place-tool';
import { Snapper } from '../snaps';
import { largestSize } from '../players';
import { isClick } from '../../view/navigation';
import { hullWhole } from '../look/glass-hull';
import { stepIn } from '../look/scale';
import { bothSides } from './both-sides';
import { showPointerHint } from './line';
import { metAt } from './under';

/** How high a room drawn by hand is, for a human. */
export const NEW_ROOM_FT = 8;
/** Smaller than this either way it is a slip of the hand, and no room. */
const LEAST_FT = 0.5;

/** A hull's face that leans by up to about 45 degrees from one of the ship's axes carries a room that stands square to the ship. */
const SQUARE = 0.7;
const AXES: readonly api.Vec3[] = [[0, 0, 1], [0, 0, -1], [1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0]];

/** The hull under `px`, and whether a drag goes through it: it is glass, or would be but for being picked, as it is when one comes from modeling it. Null for none. */
function hullAt(d: InteriorDeps, px: Px): { readonly part: number; readonly at: api.Vec3; readonly out: api.Vec3; readonly glass: boolean } | null {
  const { view } = d.ctx;
  const hit = surfaceHit(view.scene, view.viewport.ray(px), view.shown.snapSkip(), d.host().companion.rooms ?? null);
  if (!hit || !('part' in hit)) return null;
  // A panel line lies on its hull and counts as it.
  const part = view.things.mainOf(hit.part);
  if (rowOf(d.host().design, part)?.type !== api.PART_TYPES.Hull || d.state.view?.rooms.some((r) => r.own.includes(part))) return null;
  return { part, at: hit.point, out: hit.normal, glass: view.scene.glass(hit.part, hit.face) || (d.ctx.selection.ids.includes(part) && !hullWhole()) };
}

/** Where a room drawn from `px` stands. A floor that is shown comes first. */
function standsAt(d: InteriorDeps, px: Px): Landing | null {
  const hull = hullAt(d, px);
  if (!hull || hull.glass || d.surface()) return landOn(d, px, { middleFt: (NEW_ROOM_FT * largestSize(d)) / 2 });
  const { at, out } = hull;
  const up = AXES.find((a) => dot(a, out) > SQUARE) ?? out;
  // Along the ship's side to side where the face has that way, else fore and aft.
  const across: api.Vec3 = Math.abs(up[0]) < SQUARE ? [1, 0, 0] : [0, 1, 0];
  const on = levelSurface({ at, up, x: across });
  return { on, uv: [0, 0], at, height: { at, z: at[2], from: 'given', of: null, more: false } };
}

/** The last of the tab's grips: what no other took. */
export class NewRoomDrag implements GripSource {
  /** What shows with no button held, until the pointer moves on: what a drag from there would start in, or why the last one made nothing. */
  private rest: { readonly px: Px; readonly marks: LandMarks | null } | null = null;

  constructor(private readonly d: InteriorDeps) {}

  /** The key for the part behind, before a drag: the thing that one from `px` starts in then lights up. False where none would start. */
  behind(px: Px): boolean {
    if (!this.takes(px)) return false;
    goBehind(px);
    const land = standsAt(this.d, px);
    this.moved();
    if (!land) return false;
    const marks = new LandMarks(this.d, 'where a room would land');
    marks.show(land.height);
    this.rest = { px, marks };
    return true;
  }
  /** What the key for the part behind went on to, until the pointer moves on; null before it. */
  get name(): string | null {
    return this.rest?.marks?.name ?? null;
  }
  hover(): void {
    const px = this.d.ctx.view.pointer;
    if (this.rest && !(px && isClick(this.rest.px, px))) this.moved();
  }
  dispose(): void {
    this.moved();
  }
  private moved(): void {
    if (!this.rest) return;
    this.rest.marks?.dispose();
    showPointerHint(this.d, null);
    this.rest = null;
  }
  /** Says in the status bar and at the view's edge why nothing was made. */
  private says(why: string, px: Px): void {
    this.d.ctx.status(why, 'warning');
    this.moved();
    showPointerHint(this.d, why);
    this.rest = { px, marks: null };
  }

  takes(px: Px, how: Press = {}): boolean {
    const { ctx, state } = this.d;
    const { view } = ctx;
    if (how.rest || how.box || ctx.jobs.interior.now !== 'layout' || state.tool !== null || view.edit.on || !['select', 'move', 'rotate', 'scale'].includes(view.activeTool)) return false;
    const hull = hullAt(this.d, px);
    // On a picked hull too, as it is when one comes from modeling it: its handles and G move it, and a drag here is for rooms.
    const met = metAt(this.d, px);
    const free = (hull && !hull.glass) || met === null || ('part' in met && met.part === hull?.part);
    return free && standsAt(this.d, px) !== null;
  }

  start(from: Px): ActiveDrag | null {
    const { d } = this;
    const { ctx, state } = d;
    const through = d.surface() === null && (hullAt(d, from)?.glass ?? false);
    const land = standsAt(d, from);
    this.moved();
    state.pickRooms([]);
    ctx.selection.set([]);
    const t = TEXT.interior.hands;
    return land && drawBox(d, from, land, {
      again: () => standsAt(d, from),
      highFt: NEW_ROOM_FT * largestSize(d),
      words: (on) => (through ? `${drawWords(on)} ${t.throughHull}` : drawWords(on)),
      make: (s) => void makeOne(d, t.label.newRoom, (o) => api.makeRoom(s, bothSides() ? { ...o, twin: true } : o)),
      says: (why, px) => this.says(why, px),
    });
  }
}

/** The status bar's words for a box drawn on `land`: the floor's height is typed third only where it isn't given. */
export const drawWords = (land: Landing | null): string => (land?.height.from === 'given' ? TEXT.interior.hands.newRoomOnFloor : TEXT.interior.hands.newRoom);

/** What a drag that draws a box is for: a room, or a platform. */
export interface BoxDrawn {
  /** The key for the part behind was pressed: where the drag starts then. */
  again(): Landing | null;
  /** How high the box is; under 0 it hangs below what it stands on. */
  readonly highFt: number;
  /** The status bar's words while it runs, by what it stands on. */
  words(on: Landing): string;
  /** Let go, large enough. `on`: what it started on. */
  make(box: api.StarterShape, on: Landing): void;
  /** Nothing was drawn, and why. */
  says(why: string, px: Px): void;
}

/** Draws a box on `land`, from the press at `from` on. */
export function drawBox(d: InteriorDeps, from: Px, land: Landing, o: BoxDrawn): ActiveDrag {
  const { ctx } = d;
  let start = land;
  const number = ctx.view.pull.number;
  const pad = new Sketchpad(d, 'new room');
  const marks = new LandMarks(d, 'where the room lands');
  const fine = new FinePointer(from);
  const host = d.host();
  let last: { readonly px: Px; readonly mods: Mods } | null = null;
  /** Its two corners, in (u, v) of the floor. */
  let corners: readonly [api.Vec2, api.Vec2] = [start.uv, start.uv];
  let first: api.Vec2 | null = null;
  const snapper = new Snapper(d, () => last && move(last.px, last.mods));
  /** What it stands on: another level when its height is typed. A floor that shows and a hull's surface are what they are. */
  const floor = (): LevelSurface => {
    const n = start.height.from === 'given' ? null : number.at(2);
    return n === null ? start.on : levelAt(fromDisplay(n, ctx.units()));
  };
  const lay = (land: Landing): void => {
    start = land;
    first = null;
    corners = [land.uv, land.uv];
    snapper.look({ min: land.at, max: land.at });
    marks.show(land.height);
  };
  lay(start);
  /** Where the pointer is on the floor: as far from the corner it began with as it went on the screen, for that one may lie a little under the press. */
  const pointed = (px: Px): api.Vec2 | null => {
    const on = floor();
    const [x, y] = ctx.view.viewport.project(on.toShip(start.uv));
    return meet(d, on, [px[0] + x - from[0], px[1] + y - from[1]]);
  };

  /** A corner on something near it, else on a step that can be told on the screen. */
  const caught = (uv: api.Vec2, mods: Mods): api.Vec2 => {
    const on = floor();
    const s = snapper.onLevel(on, uv, mods);
    if (s) return s.uv;
    if (!snapper.on(mods) || mods.shift) return uv;
    const step = stepIn(ctx.view.viewport.feetPerPixelAt(on.toShip(uv)), ctx.units());
    // The first one goes by the ship's own middle, so that a room drawn over it lies as far to one side as to the other.
    const from = first ?? on.toLevel([0, 0, 0]).uv;
    return [from[0] + Math.round((uv[0] - from[0]) / step) * step, from[1] + Math.round((uv[1] - from[1]) / step) * step];
  };
  /** The far corner with what is typed in the pointer's place. */
  const typed = ([a, b]: readonly [api.Vec2, api.Vec2]): api.Vec2 => [0, 1].map((i) => {
    const n = number.at(i);
    const went = b[i]! - a[i]!;
    return n === null ? b[i]! : a[i]! + (went < 0 ? -1 : 1) * fromDisplay(n, ctx.units());
  }) as unknown as api.Vec2;
  const shape = (): api.StarterShape | null => {
    const [a, b] = [corners[0], typed(corners)];
    const size: api.Vec3 = [Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1]), o.highFt];
    return size[0] < LEAST_FT || size[1] < LEAST_FT ? null : { starter: 'box', size, frame: floor().frameAt([(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]) };
  };
  const draw = (px: Px): void => {
    const s = shape();
    const [a, b] = [corners[0], typed(corners)];
    const { height } = start;
    const { at } = floor();
    number.show(px, [...[0, 1].map((i) => Math.abs(b[i]! - a[i]!)), ...(height.from === 'given' ? [] : [at[2]])].map((ft) => formatLength(ft, ctx.units())));
    if (height.from !== 'given') marks.show({ ...height, z: at[2] });
    pad.lines(s?.frame ? pieceLines(s.frame, starterPiece('box', s.size)).map((points) => ({ points, color: INK.shape })) : []);
  };
  const move = (px: Px, mods: Mods): void => {
    last = { px, mods };
    const uv = pointed(fine.at(px, mods.shift));
    if (!uv) return;
    first ??= caught(start.uv, mods);
    corners = [first, caught(uv, mods)];
    draw(px);
  };
  let over = false;
  const end = (): void => {
    if (over) return;
    over = true;
    offStep();
    d.held.hold(false);
    number.typed(null);
    number.hide();
    snapper.dispose();
    marks.dispose();
    pad.dispose();
    ctx.status('');
    host.tell({ type: 'busy', on: false });
  };
  const offStep = host.onChange(() => {
    end();
    ctx.status(TEXT.interior.dragEnded, 'warning');
  });
  host.tell({ type: 'busy', on: true });
  d.held.hold(true);
  number.clear();
  // Another height is another floor under the pointer.
  number.typed((_, field) => last && (field === 2 ? move(last.px, last.mods) : draw(last.px)));
  ctx.status(o.words(start));
  return {
    move: (px, mods) => {
      if (!over) move(px, mods);
    },
    // What is typed the number takes before the page has it (view/drag-number.ts).
    key: (e) => {
      if (over || !isBehindKey(d, e)) return false;
      goBehind(from);
      const next = o.again();
      if (next) {
        lay(next);
        ctx.status(o.words(next));
      }
      if (last) move(last.px, last.mods);
      return true;
    },
    release: () => {
      if (over) return;
      const s = shape();
      end();
      // Seen from its edge a floor has no place under the pointer.
      if (!s) return o.says(first ? TEXT.interior.hands.tooShort : TEXT.interior.hands.edgeOn, last?.px ?? from);
      o.make(s, start);
    },
    cancel: end,
  };
}
