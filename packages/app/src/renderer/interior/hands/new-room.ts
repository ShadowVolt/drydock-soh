// SPDX-License-Identifier: MIT
// A drag from empty space in Layout draws a room: a box, 8 ft high, its floor on what is under the press: on a hull that shows whole, its top, its side or its belly; else on
// the floor shown, that of the picked room, or the ship's zero height. Through a hull that is glass the pointer goes, as every click does, since most rooms are drawn
// inside one; the status bar says then how the room comes to stand on it. With B or Shift the drag draws the box that picks, as it does
// everywhere else. Its room is made as Room › Box makes it (../made-room.ts). Its width and length stand at the pointer and can be typed.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { surfaceHit } from '../../view/landing';
import { rowOf } from '../../view/part-rows';
import { formatLength, fromDisplay } from '../../units';
import type { InteriorDeps, Mods, Px } from '../deps';
import type { ActiveDrag, GripSource, Press } from '../drag';
import { FinePointer, INK, Sketchpad, dot, meet, pieceLines } from '../draw';
import { levelSurface } from '../level-surface';
import { makeOne } from '../made-room';
import { landOn, starterPiece, type Landing } from '../place-tool';
import { Snapper } from '../snaps';
import { largestSize } from '../players';
import { hullWhole } from '../look/glass-hull';
import { stepIn } from '../look/scale';
import { bothSides } from './both-sides';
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
  if (!hull || hull.glass || d.surface()) return landOn(d, px);
  const { at, out } = hull;
  const up = AXES.find((a) => dot(a, out) > SQUARE) ?? out;
  // Along the ship's side to side where the face has that way, else fore and aft.
  const across: api.Vec3 = Math.abs(up[0]) < SQUARE ? [1, 0, 0] : [0, 1, 0];
  const on = levelSurface({ at, up, x: across });
  return { on, uv: [0, 0], at };
}

/** The last of the tab's grips: what no other took. */
export class NewRoomDrag implements GripSource {
  constructor(private readonly d: InteriorDeps) {}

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
    state.pickRooms([]);
    ctx.selection.set([]);
    if (!land) return null;
    const { on } = land;
    const number = ctx.view.pull.number;
    const pad = new Sketchpad(d, 'new room');
    const fine = new FinePointer(from);
    const host = d.host();
    let last: { readonly px: Px; readonly mods: Mods } | null = null;
    /** Its two corners, in (u, v) of the floor. */
    let corners: readonly [api.Vec2, api.Vec2] = [land.uv, land.uv];
    let first: api.Vec2 | null = null;
    const snapper = new Snapper(d, () => last && move(last.px, last.mods));
    snapper.look({ min: land.at, max: land.at });

    /** A corner on something near it, else on a step that can be told on the screen. */
    const caught = (uv: api.Vec2, mods: Mods): api.Vec2 => {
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
      const size: api.Vec3 = [Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1]), NEW_ROOM_FT * largestSize(d)];
      return size[0] < LEAST_FT || size[1] < LEAST_FT ? null : { starter: 'box', size, frame: on.frameAt([(a[0] + b[0]) / 2, (a[1] + b[1]) / 2]) };
    };
    const draw = (px: Px): void => {
      const s = shape();
      const [a, b] = [corners[0], typed(corners)];
      number.show(px, [0, 1].map((i) => formatLength(Math.abs(b[i]! - a[i]!), ctx.units())));
      pad.lines(s?.frame ? pieceLines(s.frame, starterPiece('box', s.size)).map((points) => ({ points, color: INK.shape })) : []);
    };
    const move = (px: Px, mods: Mods): void => {
      last = { px, mods };
      const uv = meet(d, on, fine.at(px, mods.shift));
      if (!uv) return;
      first ??= caught(land.uv, mods);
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
    number.typed(() => last && draw(last.px));
    ctx.status(through ? `${TEXT.interior.hands.newRoom} ${TEXT.interior.hands.throughHull}` : TEXT.interior.hands.newRoom);
    return {
      move: (px, mods) => {
        if (!over) move(px, mods);
      },
      // The number has the keys before the page (view/drag-number.ts).
      release: () => {
        const s = over ? null : shape();
        end();
        if (s) void makeOne(d, TEXT.interior.hands.label.newRoom, (o) => api.makeRoom(s, bothSides() ? { ...o, twin: true } : o));
      },
      cancel: end,
    };
  }
}
