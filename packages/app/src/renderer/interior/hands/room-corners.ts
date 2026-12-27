// SPDX-License-Identifier: MIT
// The corners of the picked room, white points on its floor and its ceiling to drag, and a double click on an edge between two adds one: the two walls beside a corner go along, and so does a corner of another piece of the room that stands in the same
// place. A hallway's corners are corridor-tool.ts's (CorridorCorners), and a room shaped in edit mode has its points there.
import * as api from '@drydock-soh/core/api';
import { platformOf, roomRefOf, type RoomId } from '../../../shared/interior-protocol';
import { alongSide, col, into, placed, sub, toward } from '../../../shared/joint-math';
import { TEXT } from '../../../shared/text';
import { formatLength } from '../../units';
import type { InteriorDeps, InteriorDrawing, Mods, Px } from '../deps';
import { EditDrag, type ActiveDrag, type GripSource } from '../drag';
import { FinePointer, frameSurface, heightOf, INK, wallTop } from '../draw';
import { JOINT_COLOURS, JointMarks, onPlane, pxOff, type JointMark } from '../joint-marks';
import { sidesOf, type SidePlace } from '../side-angles';
import { SideGuide } from '../side-guide';
import { commitRooms } from '../room-edits';
import { Snapper } from '../snaps';
import type { InteriorChange } from '../state';
import { releasePointerHint, showPointerHint } from './line';
import { recordOf } from './rooms-place';

/** With more corners than this, those are left out that stand nearer than so many pixels to another. */
const FEW = 12;
const APART_PX = 22;
/** What turns by less than this isn't a corner that a Whole Floor has: it goes round the hull there. In degrees. */
const TURN_DEG = 25;

/** Corners of two pieces nearer than this are one. */
const SAME_FT = 0.02;
/** An edge is taken from this near, and is followed in so many steps. */
const EDGE_PX = 10;
const STEPS = 24;

interface Corner {
  readonly at: api.Vec3;
  /** In the room's plan, and the pieces' corners that are there. */
  readonly uv: api.Vec2;
  readonly of: readonly { readonly piece: number; readonly i: number }[];
}
interface Held {
  /** Of a platform, which has its floor alone; `whole`: up to the walls all round. */
  readonly platform: { readonly whole: boolean } | null;
  readonly room: RoomId;
  readonly frame: api.Mat4;
  readonly pieces: readonly api.Piece[];
}

const near = (a: api.Vec2, b: api.Vec2): boolean => Math.hypot(a[0] - b[0], a[1] - b[1]) < SAME_FT;

/** A side as a straight line: where it begins, its way and how long it is; null for one that bends. */
function lineOf(p: api.Piece, side: number): { readonly at: api.Vec2; readonly way: api.Vec2; readonly long: number } | null {
  const [a, b] = [p.outline[side]!, p.outline[(side + 1) % p.outline.length]!];
  const long = Math.hypot(b.at[0] - a.at[0], b.at[1] - a.at[1]);
  return a.bulge || long < SAME_FT ? null : { at: a.at, way: [(b.at[0] - a.at[0]) / long, (b.at[1] - a.at[1]) / long], long };
}
type Side = NonNullable<ReturnType<typeof lineOf>>;
const along = (l: Side, uv: api.Vec2): number => (uv[0] - l.at[0]) * l.way[0] + (uv[1] - l.at[1]) * l.way[1];
const offOf = (l: Side, uv: api.Vec2): number => Math.abs((uv[0] - l.at[0]) * l.way[1] - (uv[1] - l.at[1]) * l.way[0]);
const lies = (l: Side, uv: api.Vec2): boolean => offOf(l, uv) < SAME_FT && along(l, uv) > -SAME_FT && along(l, uv) < l.long + SAME_FT;
/** The least that is left of what opens into another piece. */
const LEAST_MOUTH_FT = 0.5;

/** The sides of other pieces that a corner stands on, between their ends: there its piece opens into them. */
const mouthsAt = (pieces: readonly api.Piece[], c: Pick<Corner, 'of' | 'uv'>): readonly Side[] =>
  pieces.flatMap((p, i) => (c.of.some((x) => x.piece === i) ? [] : p.outline.flatMap((_, side) => {
    const l = lineOf(p, side);
    return l && lies(l, c.uv) ? [l] : [];
  })));
/** The pieces that open into this side: those with two corners on it. */
const hangingOn = (pieces: readonly api.Piece[], l: Side, but: ReadonlySet<number>): readonly number[] => pieces.flatMap((p, i) => (!but.has(i) && p.outline.filter((o) => lies(l, o.at)).length > 1 ? [i] : []));

/** Whether the room would come apart without this corner: something opens there. */
export function holdsTogether(pieces: readonly api.Piece[], c: Pick<Corner, 'of' | 'uv'>): boolean {
  const own = new Set(c.of.map((x) => x.piece));
  return mouthsAt(pieces, c).length > 0 || c.of.some(({ piece, i }) => {
    const p = pieces[piece]!;
    return [i, (i + p.outline.length - 1) % p.outline.length].some((side) => {
      const l = lineOf(p, side);
      return l !== null && hangingOn(pieces, l, own).length > 0;
    });
  });
}

/** Where a corner can go for `to`: one that opens into another piece slides along that one's side, and doesn't pass the opening's other end. */
export function cornerGoes(pieces: readonly api.Piece[], c: Pick<Corner, 'of' | 'uv'>, to: api.Vec2): api.Vec2 {
  const [l] = mouthsAt(pieces, c);
  if (!l) return to;
  const from = along(l, c.uv);
  let [least, most] = [0, l.long];
  for (const { piece } of c.of) for (const o of pieces[piece]!.outline) {
    const t = along(l, o.at);
    if (!lies(l, o.at) || Math.abs(t - from) < SAME_FT) continue;
    if (t < from) least = Math.max(least, t + LEAST_MOUTH_FT);
    else most = Math.min(most, t - LEAST_MOUTH_FT);
  }
  const t = Math.max(Math.min(least, from), Math.min(Math.max(most, from), along(l, to)));
  return [l.at[0] + l.way[0] * t, l.at[1] + l.way[1] * t];
}

/** A piece turned about `from` by the unit (cos, sin) and put at `to`, its floor and ceiling with it. */
function carried(p: api.Piece, from: api.Vec2, to: api.Vec2, [cos, sin]: api.Vec2): api.Piece {
  const turned = (v: api.Vec2): api.Vec2 => [v[0] * cos - v[1] * sin, v[0] * sin + v[1] * cos];
  const put = (uv: api.Vec2): api.Vec2 => {
    const v = turned([uv[0] - from[0], uv[1] - from[1]]);
    return [to[0] + v[0], to[1] + v[1]];
  };
  const slope = <S extends { readonly z: number; readonly x: number; readonly y: number }>(s: S): S => {
    if (s.x === 0 && s.y === 0) return s;
    const [x, y] = turned([s.x, s.y]);
    return { ...s, x, y, z: s.z + s.x * from[0] + s.y * from[1] - x * to[0] - y * to[1] };
  };
  return { ...p, outline: p.outline.map((o) => ({ ...o, at: put(o.at) })), floor: slope(p.floor), ceiling: 'rise' in p.ceiling ? p.ceiling : slope(p.ceiling) };
}

/**
 * The pieces with a corner, and all that stand with it, at another place of the plan. What opens into one of the two walls beside it goes along with that wall, as it is, and so does
 * what opens into that.
 */
export function withCornerAt(pieces: readonly api.Piece[], c: Pick<Corner, 'of'>, to: api.Vec2): readonly api.Piece[] {
  const next = pieces.map((p, piece) => {
    const mine = c.of.filter((x) => x.piece === piece).map((x) => x.i);
    return mine.length ? { ...p, outline: p.outline.map((o, i) => (mine.includes(i) ? { ...o, at: to } : o)) } : p;
  });
  const own = new Set(c.of.map((x) => x.piece));
  const gone = new Set(own);
  for (const { piece, i } of c.of) {
    const p = pieces[piece]!;
    const n = p.outline.length;
    for (const [side, fixed] of [[i, (i + 1) % n], [(i + n - 1) % n, (i + n - 1) % n]] as const) {
      const [was, now] = [lineOf(p, side), lineOf(next[piece]!, side)];
      if (!was || !now) continue;
      const hold = p.outline[fixed]!.at;
      const cos = was.way[0] * now.way[0] + was.way[1] * now.way[1];
      const sin = was.way[0] * now.way[1] - was.way[1] * now.way[0];
      /** How far from the wall's end that stays, and back to a place on the wall as it is now. */
      const sign = fixed === side ? 1 : -1;
      const far = (uv: api.Vec2): number => sign * ((uv[0] - hold[0]) * was.way[0] + (uv[1] - hold[1]) * was.way[1]);
      const at = (ft: number): api.Vec2 => [hold[0] + sign * now.way[0] * ft, hold[1] + sign * now.way[1] * ft];
      // One that shares the corner itself has its other end on the wall.
      for (const q of own) if (q !== piece) next[q] = { ...next[q]!, outline: next[q]!.outline.map((o, k) => (!c.of.some((x) => x.piece === q && x.i === k) && lies(was, o.at) ? { ...o, at: at(Math.min(far(o.at), now.long)) } : o)) };
      for (const q of hangingOn(pieces, was, gone)) {
        const most = Math.max(...pieces[q]!.outline.filter((o) => lies(was, o.at)).map((o) => far(o.at)));
        // A wall that got shorter pushes it along, up to the end that stays.
        const back = Math.max(0, Math.min(most - now.long, Math.min(...pieces[q]!.outline.filter((o) => lies(was, o.at)).map((o) => far(o.at)))));
        const wait = [q];
        for (let x = wait.pop(); x !== undefined; x = wait.pop()) {
          if (gone.has(x)) continue;
          gone.add(x);
          next[x] = carried(pieces[x]!, hold, at(-back), [cos, sin]);
          for (let k = 0; k < pieces[x]!.outline.length; k++) {
            const l = lineOf(pieces[x]!, k);
            if (l) wait.push(...hangingOn(pieces, l, gone));
          }
        }
      }
    }
  }
  return next;
}

/** The corners of a room of pieces, each place once, on the lowest floor there. */
export function cornersOf(frame: api.Mat4, pieces: readonly api.Piece[]): readonly Corner[] {
  const out: { uv: api.Vec2; z: number; of: { piece: number; i: number }[] }[] = [];
  pieces.forEach((p, piece) => p.outline.forEach((o, i) => {
    const z = heightOf(p.floor, o.at);
    const there = out.find((c) => near(c.uv, o.at));
    if (there) {
      there.of.push({ piece, i });
      there.z = Math.min(there.z, z);
    } else out.push({ uv: o.at, z, of: [{ piece, i }] });
  }));
  return out.map(({ uv, z, of }) => ({ uv, of, at: placed(frame, [uv[0], uv[1], z]) }));
}

/** The same corners at the top of the walls. */
export function topsOf(frame: api.Mat4, pieces: readonly api.Piece[]): readonly Corner[] {
  return cornersOf(frame, pieces).map((c) => ({ ...c, at: placed(frame, [c.uv[0], c.uv[1], Math.max(...c.of.map((x) => wallTop(pieces[x.piece]!.ceiling, c.uv)))]) }));
}

/** By how much the outline turns at a corner, in degrees, the most of the pieces that have it. */
export function turnAt(pieces: readonly api.Piece[], c: Pick<Corner, 'of'>): number {
  return Math.max(...c.of.map(({ piece, i }) => {
    const l = pieces[piece]!.outline;
    const [a, b, n] = [l[(i + l.length - 1) % l.length]!.at, l[i]!.at, l[(i + 1) % l.length]!.at];
    const [ux, uy, vx, vy] = [b[0] - a[0], b[1] - a[1], n[0] - b[0], n[1] - b[1]];
    return (Math.abs(Math.atan2(ux * vy - uy * vx, ux * vx + uy * vy)) * 180) / Math.PI;
  }));
}

/** A side of a piece, and how far along it, 0 to 1. */
export interface OnSide {
  readonly piece: number;
  readonly side: number;
  readonly t: number;
}
/** The pieces with one more corner there, and in the side of another piece that runs through the same place. A side that bends keeps its bend. */
export function withCornerIn(pieces: readonly api.Piece[], at: OnSide): readonly api.Piece[] {
  const split = (p: api.Piece, side: number, t: number): api.Piece => {
    const a = p.outline[side]!;
    const bulge = a.bulge ?? 0;
    const uv = alongSide(a.at, p.outline[(side + 1) % p.outline.length]!.at, bulge, t);
    const part = (k: number): { bulge?: number } => (bulge ? { bulge: Math.tan(Math.atan(bulge) * k) } : {});
    return { ...p, outline: [...p.outline.slice(0, side), { ...a, ...part(t) }, { at: uv, ...part(1 - t) }, ...p.outline.slice(side + 1)] };
  };
  const first = split(pieces[at.piece]!, at.side, at.t);
  const uv = first.outline[at.side + 1]!.at;
  return pieces.map((p, i) => {
    if (i === at.piece) return first;
    const n = p.outline.length;
    if (p.outline.some((c) => near(c.at, uv))) return p;
    for (let k = 0; k < n; k++) {
      const [a, b] = [p.outline[k]!, p.outline[(k + 1) % n]!];
      if (a.bulge) continue;
      const [dx, dy] = [b.at[0] - a.at[0], b.at[1] - a.at[1]];
      const t = ((uv[0] - a.at[0]) * dx + (uv[1] - a.at[1]) * dy) / (dx * dx + dy * dy);
      if (t > 0 && t < 1 && near(uv, [a.at[0] + dx * t, a.at[1] + dy * t])) return split(p, k, t);
    }
    return p;
  });
}
/** The pieces without a corner; null where one would have too few left. */
export function withoutCorner(pieces: readonly api.Piece[], c: Pick<Corner, 'of'>): readonly api.Piece[] | null {
  const next = pieces.map((p, piece) => {
    const mine = c.of.filter((x) => x.piece === piece).map((x) => x.i);
    return mine.length ? { ...p, outline: p.outline.filter((_, i) => !mine.includes(i)) } : p;
  });
  return next.every((p) => p.outline.length > 2) ? next : null;
}

export class RoomCorners implements GripSource, InteriorDrawing {
  private readonly marks: JointMarks;
  /** All that there are, and those of them that stand far enough apart on the screen, from where they were looked at. */
  private all: readonly Corner[] = [];
  private corners: readonly Corner[] = [];
  private seenFrom: unknown = null;
  private on: Corner | null = null;
  private dragging = false;
  private readonly offs: (() => void)[];

  constructor(private readonly d: InteriorDeps) {
    this.marks = new JointMarks(d);
    this.offs = [
      d.ctx.view.onDraw(() => {
        if (this.all.length > FEW && d.ctx.view.viewport.orbit !== this.seenFrom && !this.hidden) this.space();
      }),
      d.ctx.view.edit.onChange(() => this.follow()), d.held.onChange(() => this.draw()), d.ctx.jobs.interior.onChange(() => this.follow()),
    ];
  }
  takes(px: Px): boolean {
    return this.cornerAt(px) !== null;
  }
  /** A corner that lies under an arrow of the view's is the one that is pressed. */
  over(px: Px): boolean {
    return this.cornerAt(px) !== null;
  }
  hover(px: Px | null): void {
    const now = px && this.cornerAt(px);
    if (now === this.on) return;
    this.on = now;
    this.draw();
    showPointerHint(this.d, now ? TEXT.interior.corners.over : null);
  }
  start(from: Px): ActiveDrag | null {
    const [h, c] = [this.room(), this.cornerAt(from)];
    if (!h || !c) return null;
    this.dragging = true;
    if (this.on !== null) {
      this.on = null;
      showPointerHint(this.d, null);
    }
    this.draw();
    return dragOf(this.d, h, c, from, () => {
      this.dragging = false;
      this.follow();
    });
  }
  /** A double click: on an edge a corner more, on a corner one less. */
  double(px: Px): boolean {
    const h = this.hidden ? null : this.room();
    if (!h) return false;
    const c = this.cornerAt(px);
    if (c && holdsTogether(h.pieces, c)) {
      this.d.ctx.status(TEXT.interior.corners.holds, 'warning');
      return true;
    }
    const side = c ? null : this.sideAt(h, px);
    const pieces = c ? withoutCorner(h.pieces, c) : side && withCornerIn(h.pieces, side);
    if (!pieces) return c !== null;
    const t = TEXT.interior.corners;
    void commitRooms(this.d, c ? t.remove : t.add, [h.room], [api.reshapeRoom(roomRefOf(h.room), { seen: { kind: 'pieces', pieces } })]);
    return true;
  }
  /** The side whose edge at the floor or the ceiling is under `px`, and where. */
  private sideAt(h: Held, px: Px): OnSide | null {
    let best: OnSide | null = null;
    let least = EDGE_PX;
    const v = this.d.ctx.view.viewport;
    h.pieces.forEach((p, piece) => p.outline.forEach((a, side) => {
      const b = p.outline[(side + 1) % p.outline.length]!;
      for (const high of [(at: api.Vec2) => heightOf(p.floor, at), ...(h.platform ? [] : [(at: api.Vec2) => wallTop(p.ceiling, at)])]) {
        const place = (t: number): api.Vec3 => {
          const at = alongSide(a.at, b.at, a.bulge ?? 0, t);
          return placed(h.frame, [at[0], at[1], high(at)]);
        };
        for (let i = 0; i < STEPS; i++) {
          const ends = [place(i / STEPS), place((i + 1) / STEPS)] as const;
          if (!v.inFront(ends[0]) || !v.inFront(ends[1])) continue;
          const [q, r] = [v.project(ends[0]), v.project(ends[1])];
          const [x, y] = [r[0] - q[0], r[1] - q[1]];
          const k = Math.max(0, Math.min(1, ((px[0] - q[0]) * x + (px[1] - q[1]) * y) / (x * x + y * y || 1)));
          const off = Math.hypot(px[0] - q[0] - x * k, px[1] - q[1] - y * k);
          if (off < least) [best, least] = [{ piece, side, t: (i + k) / STEPS }, off];
        }
      }
    }));
    const found = best as OnSide | null;
    return found && found.t > 0.001 && found.t < 0.999 ? found : null;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (['rooms', 'design', 'tool', 'space', 'view'].some((w) => what.has(w as InteriorChange))) this.follow();
  }
  dispose(): void {
    for (const off of this.offs) off();
    if (this.on !== null) this.on = null;
    releasePointerHint(this.d);
    this.marks.dispose();
  }

  /** The one picked room, when it is drawn by its corners and nothing else has the pointer. */
  private room(): Held | null {
    const { state, ctx } = this.d;
    const [room, more] = state.rooms;
    if (room === undefined || more !== undefined || state.tool !== null || state.space === 'walked' || ctx.view.edit.on || ctx.jobs.interior.now !== 'layout') return null;
    const r = recordOf(this.d, room);
    return r?.seen.kind === 'pieces' ? { room, frame: r.frame, pieces: r.seen.pieces, platform: platformOf(r) } : null;
  }
  private cornerAt(px: Px): Corner | null {
    let best: { readonly c: Corner; readonly off: number } | null = null;
    for (const c of this.hidden ? [] : this.corners) {
      const off = pxOff(this.d, c.at, px);
      if (off !== null && (!best || off < best.off)) best = { c, off };
    }
    return best?.c ?? null;
  }
  private get hidden(): boolean {
    return this.dragging || this.d.held.holding || this.d.held.carried !== null;
  }
  private follow(): void {
    const h = this.room();
    const low = h ? cornersOf(h.frame, h.pieces) : [];
    this.all = !h ? [] : h.platform ? (h.platform.whole ? low.filter((c) => turnAt(h.pieces, c) >= TURN_DEG) : low) : [...low, ...topsOf(h.frame, h.pieces)];
    this.corners = this.apart();
    if (this.on !== null) {
      this.on = null;
      showPointerHint(this.d, null);
    }
    this.draw();
  }
  /** The corners that can be told apart from here, the sharpest first. */
  private apart(): readonly Corner[] {
    const { viewport } = this.d.ctx.view;
    this.seenFrom = viewport.orbit;
    if (this.all.length <= FEW) return this.all;
    const { pieces } = this.room()!;
    const kept: { readonly c: Corner; readonly px: Px }[] = [];
    for (const c of [...this.all].sort((a, b) => turnAt(pieces, b) - turnAt(pieces, a))) {
      const px = viewport.project(c.at);
      if (kept.every((k) => Math.hypot(k.px[0] - px[0], k.px[1] - px[1]) >= APART_PX)) kept.push({ c, px });
    }
    return kept.map((k) => k.c);
  }
  /** The view went elsewhere: others can be told apart now. */
  private space(): void {
    const was = this.corners;
    this.corners = this.apart();
    if (was.length !== this.corners.length || was.some((c, i) => c !== this.corners[i])) this.draw();
  }
  private draw(): void {
    this.marks.set(this.hidden ? [] : this.corners.map((c): JointMark => ({ dot: c.at, colour: c === this.on ? JOINT_COLOURS.handleOn : INK.grip })));
  }
}

function dragOf(d: InteriorDeps, h: Held, c: Corner, from: Px, ended: () => void): ActiveDrag {
  const ref = roomRefOf(h.room);
  const fine = new FinePointer(from);
  let last: readonly [Px, Mods] | null = null;
  const again = (): void => void (last && move(...last));
  const snapper = new Snapper(d, again);
  snapper.look({ min: c.at, max: c.at }, [ref]);
  const guide = new SideGuide(d, again);
  const first = c.of[0]!;
  const sides: readonly SidePlace[] = sidesOf(h.pieces[first.piece]!.outline, true, first.i);
  const up = col(h.frame, 2);
  const on = frameSurface(h.frame, into(h.frame, c.at)[2]);
  const met = onPlane(d, from, c.at, up);
  const grab: api.Vec3 = met ? sub(c.at, met) : [0, 0, 0];
  const drag = new EditDrag<api.Vec2>(d, {
    rooms: [h.room],
    label: () => TEXT.interior.corners.label,
    edits: (to) => (near(to, c.uv) ? null : [api.reshapeRoom(ref, { seen: { kind: 'pieces', pieces: withCornerAt(h.pieces, c, to) } })]),
    want: { rooms: [ref] },
    says: (to) => `${TEXT.interior.corridor.moved(formatLength(Math.hypot(to[0] - c.uv[0], to[1] - c.uv[1]), d.ctx.units()))}. ${guide.says()}`.trim(),
    ended: () => {
      snapper.dispose();
      guide.dispose();
      ended();
    },
  });
  const move = (px: Px, mods: Mods): void => {
    last = [px, mods];
    const there = onPlane(d, fine.at(px, mods.shift), c.at, up);
    if (!there || !drag.live) return;
    const l = into(h.frame, toward(there, grab, 1));
    const point = guide.typing ? null : snapper.onLevel(on, [l[0], l[1]], mods);
    if (point) guide.show(on, point.uv, sides);
    const uv = point?.uv ?? guide.fit(on, [l[0], l[1]], sides, { snap: snapper.on(mods) });
    if (uv) drag.to(cornerGoes(h.pieces, c, uv));
  };
  return {
    move,
    key: (e) => (e.code !== 'Enter' && e.code !== 'NumpadEnter' && guide.key(e)) || drag.key(e),
    release: () => void drag.release(),
    cancel: () => drag.cancel(),
  };
}
