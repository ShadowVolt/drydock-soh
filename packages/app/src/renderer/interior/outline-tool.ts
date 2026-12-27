// SPDX-License-Identifier: MIT
// Outline: corners clicked on a level surface, a side dragged to bend it, Backspace for the last corner, Enter or a click
// on the first to close it. Add a piece draws another at its own height; each piece's floor and ceiling have a height and
// a slope to drag. The same drawing gives a room, a platform in one, the space people walk in a modeled room, and the curve
// gravity goes toward; the last is handed to whoever opened it (InteriorState.toolWith.drawn).
//
// Closing an outline doesn't make the room yet: it stands there with its height, its handles can be dragged, and a second
// Enter or the button makes it. While corners are clicked, a digit types the length of the side being drawn, and after
// Tab its angle. With Snap on, a side also goes to steps of 15° and lines up with the first corner, and so do the two sides
// of a corner that is dragged (side-guide.ts). A right click or Esc lets go of the side that follows the pointer (line-end.ts).
import * as api from '@drydock-soh/core/api';
import { largestSize } from './players';
import { isFound, roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { FEET_PER_METER } from '../../shared/grid-snap';
import { typedOf } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { formatLength, parseLength } from '../units';
import { LineEnd } from './line-end';
import { sidesOf, type SidePlace } from './side-angles';
import { SideGuide } from './side-guide';
import { levelSurface, pathAt, pathLength, pathSteps, type LevelSurface } from './level-surface';
import type { InteriorDeps, Mods, Px } from './deps';
import type { ActiveDrag, GripSource } from './drag';
import { FinePointer, INK, Sketchpad, alongRay, column, heightOf, into, middleOf, pieceLines, placed, plus, pxBetween, type Dot, type Stroke } from './draw';
import { makeOne } from './made-room';
import { LandMarks } from './land-aim';
import type { Height } from './land-height';
import { hostAt, landOn, makePlatform } from './place-tool';
import { commitRooms } from './room-edits';
import { SNAP_PX, Snapper } from './snaps';
import type { InteriorChange } from './state';
import { picturesChoice } from './new-room';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';
import type { Drawing } from './undone';

/** What the outline is for; it decides whether it closes, and the edit that ends it. */
export type OutlineFor = 'room' | 'platform' | 'walked' | 'gravity';

/** How high a drawn room starts, and the space people walk in: the least headroom a room counts with. */
const ROOM_FT = 3 * FEET_PER_METER;
const WALKED_FT = 2.8 * FEET_PER_METER;
/** How thick a platform is drawn: what the core makes it (rust/src/interior/hands/pieces.rs SLAB_FT). */
const SLAB_FT = 1;
/** A side bent less than this share of its length off the straight is straight, and a bend this near a half circle is one. */
const STRAIGHT = 0.01;
const HALF_CIRCLE = 0.04;
/** A corner is taken hold of from so many pixels farther off than another handle. */
const CORNER_PX = 5;
/** Two corners nearer than this are one. */
const SAME_FT = 0.02;

/** An outline being drawn: corners on one surface, each with the bend of the side after it. No DOM. */
export class OutlineDraft {
  corners: readonly api.Corner[] = [];
  closed = false;
  constructor(readonly on: LevelSurface) {}

  /** Adds a corner; within `closeWithin` feet of the first one, with two there at least, it closes, and says true. A corner on the last one isn't added. */
  add(uv: api.Vec2, closeWithin: number): boolean {
    if (this.closed) return false;
    if (this.corners.length > 1 && this.far(this.corners[0]!.at, uv) < closeWithin) return (this.closed = true);
    const last = this.corners.at(-1);
    if (!last || this.far(last.at, uv) >= SAME_FT) this.corners = [...this.corners, { at: uv }];
    return false;
  }
  /** Opens a closed one, else takes the last corner away. False when there is nothing to take back. */
  back(): boolean {
    if (this.closed) {
      this.closed = false;
      return true;
    }
    if (!this.corners.length) return false;
    // The corner before keeps no bend: the side it was of is gone.
    this.corners = this.corners.slice(0, -1).map((c, i, l) => (i === l.length - 1 ? { at: c.at } : c));
    return true;
  }
  /** Bends side `i` so that it goes through `uv`. */
  bend(i: number, uv: api.Vec2): void {
    const [a, b, p] = [this.corners[i]!.at, this.corners[(i + 1) % this.corners.length]!.at, uv];
    const [pa, pb]: [api.Vec2, api.Vec2] = [[a[0] - p[0], a[1] - p[1]], [b[0] - p[0], b[1] - p[1]]];
    // The angle the side is seen under from there; over 0 when the place is right of the way from a to b, where a left turn bows out.
    const seen = Math.atan2(pa[1] * pb[0] - pa[0] * pb[1], pa[0] * pb[0] + pa[1] * pb[1]);
    let bulge = seen === 0 ? 0 : Math.sign(seen) * Math.tan((Math.PI - Math.abs(seen)) / 2);
    if (Math.abs(bulge) < 2 * STRAIGHT || !Number.isFinite(bulge)) bulge = 0;
    else if (Math.abs(Math.abs(bulge) - 1) < HALF_CIRCLE) bulge = Math.sign(bulge);
    this.corners = this.corners.map((c, k) => (k !== i ? c : bulge ? { at: c.at, bulge } : { at: c.at }));
  }
  moveCorner(i: number, uv: api.Vec2): void {
    this.corners = this.corners.map((c, k) => (k === i ? { ...c, at: uv } : c));
  }

  /** How many sides it has now. */
  get sides(): number {
    return this.closed ? this.corners.length : Math.max(0, this.corners.length - 1);
  }
  /** The middle of side `i`, along its bend. */
  sideMiddle(i: number): api.Vec2 {
    const [a, b] = [this.corners[i]!, this.corners[(i + 1) % this.corners.length]!];
    const steps = pathSteps([a, b], false);
    if (!steps.length) return a.at;
    return pathAt(steps, pathLength(steps) / 2, false).p;
  }
  /** Whether it can close: three corners, or two with a bend between them. */
  get enough(): boolean {
    return this.corners.length > 2 || (this.corners.length === 2 && this.corners.some((c) => c.bulge));
  }
  /** Feet from `a` to `b`. */
  far(a: api.Vec2, b: api.Vec2): number {
    return Math.hypot(b[0] - a[0], b[1] - a[1]);
  }
}

/**
 * The pieces drawn, as makeRoom or reshapeRoom takes them, in the first one's frame, or in `frame` for a room that is there
 * already. A floor's and a ceiling's z is feet over the surface the piece is drawn on, at the middle of its outline, and
 * their slopes turn about that middle.
 */
export function piecesOf(
  drafts: readonly { readonly draft: OutlineDraft; readonly floor: api.Piece['floor']; readonly ceiling: api.Piece['ceiling'] }[],
  frame?: api.Mat4,
): { readonly frame: api.Mat4; readonly pieces: readonly api.Piece[] } {
  const first = drafts[0]?.draft;
  if (!first) throw new Error('nothing is drawn');
  const given = frame ?? first.on.outline(first.corners).frame;
  const pieces = drafts.map(({ draft, floor, ceiling }, i): api.Piece => {
    const outline = draft.on.outline(draft.corners, given).corners;
    const m = middleOf(outline);
    const over = into(given, draft.on.toShip(middleOf(draft.corners)))[2];
    const slope = (s: api.Piece['floor']): api.Piece['floor'] => ({ z: over + s.z - s.x * m[0] - s.y * m[1], x: s.x, y: s.y });
    return { id: `p${i + 1}`, outline, floor: slope(floor), ceiling: 'rise' in ceiling ? { ...ceiling, z: over + ceiling.z } : slope(ceiling) };
  });
  return { frame: given, pieces };
}

interface Drawn {
  readonly draft: OutlineDraft;
  floor: api.Piece['floor'];
  ceiling: api.Piece['floor'];
}
/** Something of the drawing that can be dragged. */
type Hold =
  | { readonly kind: 'corner' | 'bend'; readonly piece: number; readonly i: number }
  | { readonly kind: 'floor' | 'ceiling'; readonly piece: number }
  | { readonly kind: 'slope'; readonly of: 'floor' | 'ceiling'; readonly axis: 0 | 1; readonly piece: number };
type Grip = Hold & { readonly at: api.Vec3 };

export class OutlineTool implements InteriorTool {
  readonly panel: HTMLElement;
  readonly grips: GripSource = {
    takes: (px) => this.gripAt(px) !== null,
    hover: (px) => {
      const hot = px && this.gripAt(px);
      if (hot === this.hot || JSON.stringify(hot) === JSON.stringify(this.hot)) return;
      this.hot = hot;
      this.draw();
    },
    start: (px) => this.drag(px),
  };
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly land: LandMarks;
  /** What the height at the pointer goes by, before the first corner. */
  private landed: Height | null = null;
  private readonly snapper: Snapper;
  private pieces: Drawn[] = [];
  private current = 0;
  private slopes: 'none' | 'floor' | 'ceiling' = 'none';
  private last: Px | null = null;
  private hot: Grip | null = null;
  private dragging = false;
  /** Works the drag out again where the pointer is: something was typed, or points to snap to came. */
  private redrag: (() => void) | null = null;
  private readonly guide: SideGuide;
  private readonly line = new LineEnd();
  /** What drags and typed heights changed since the last corner, newest last: each puts back what was before it. */
  private changes: { readonly by: string; readonly back: () => void }[] = [];
  private making = false;
  /** The walked space's room, held from when the tool has one. */
  private room: RoomId | null = null;
  /** The frame a found room gets when it is taken over: its walked space is drawn in it, so that slopes mean what they will. */
  private found: { readonly room: RoomId; readonly frame: api.Mat4 } | null = null;
  /** The room that the platform stands in: the one its first corner was put in. */
  private host: RoomId | null = null;
  private gone = false;
  private readonly path: boolean;
  private readonly drawn: InteriorDeps['state']['toolWith']['drawn'];

  constructor(private readonly d: InteriorDeps, private readonly what: OutlineFor) {
    const t = TEXT.interior.outline;
    this.path = what === 'gravity';
    this.drawn = d.state.toolWith.drawn;
    this.pad = new Sketchpad(d, 'outline');
    const again = (): void => (this.redrag ? this.redrag() : this.draw());
    this.land = new LandMarks(d, 'where the outline lands', again);
    this.snapper = new Snapper(d, again);
    this.guide = new SideGuide(d, again);
    this.form = new ToolForm(d, t.title[what]);
    this.form.words(() => this.prompt());
    if (what === 'room' || what === 'walked') {
      const now = (): Drawn | undefined => this.pieces[this.current];
      const there = (): boolean => now()?.draft.closed ?? false;
      this.form.choice(t.pieces, () => this.pieces.map((_, i) => [i, t.pieceNumber(i + 1)] as const), () => this.current, (i) => this.pick(i), () => this.pieces.length > 1);
      for (const k of ['floor', 'ceiling'] as const) {
        this.form.length(t[k], () => now()?.[k].z ?? 0, (ft) => {
          const p = now();
          if (p) {
            this.changing(p, `${k} typed`);
            p[k] = { ...p[k], z: ft };
          }
          this.draw();
        }, { shown: there });
      }
      this.form.choice(t.slope, (['none', 'floor', 'ceiling'] as const).map((k) => [k, t.slopeOf[k]] as const), () => this.slopes, (k) => {
        this.slopes = k;
        this.draw();
      }, there);
      if (what === 'room') picturesChoice(this.form);
      this.form.button(t.piece, () => this.addPiece(), { can: () => (there() ? true : null) });
      this.form.button(t.removePiece, () => this.removePiece(), { can: () => (this.pieces.length > 1 ? true : null) });
    }
    this.form.button(() => this.endWord(), () => void this.enter(), { primary: true, can: () => this.canEnd() });
    this.panel = this.form.element;
    if (what === 'walked') this.room = d.state.activeRoom;
    this.changed(false);
    void this.readFrame();
  }

  prompt(): string {
    const t = TEXT.interior.outline;
    if (this.what === 'walked' && this.room === null) return t.noRoom;
    if (this.unframed) return t.waiting;
    const p = this.pieces[this.current];
    if (p?.draft.closed) return this.path ? t.bend : this.what === 'walked' ? t.walkedClosed : this.what === 'platform' ? t.platformClosed : t.closed;
    if (this.resting) return TEXT.interior.line.stopped;
    const words = this.path ? t.path : this.what === 'walked' ? t.walked : this.what === 'platform' ? t.platform : t.prompt;
    return this.open?.corners.length ? `${words} ${TEXT.interior.line.drawing}` : words;
  }

  hover(px: Px): void {
    this.last = px;
    this.draw();
  }
  left(): void {
    this.last = null;
    this.draw();
  }
  name(): string | null {
    return this.pieces.length ? null : this.land.name;
  }
  follows(): boolean {
    return this.open !== undefined && this.open !== null && !this.resting;
  }
  whole(): boolean {
    return (this.open?.corners.length ?? 0) > 2 || this.pieces.length > 1;
  }
  letGo(): boolean {
    if (this.making || !this.open?.corners.length || !this.line.stop()) return false;
    this.guide.reset();
    this.changed();
    return true;
  }
  drop(): boolean {
    if (!this.resting) return false;
    this.changes = [];
    this.line.go();
    this.pieces.splice(this.current, 1);
    this.current = Math.max(0, this.pieces.length - 1);
    this.changed();
    return true;
  }

  click(px: Px, _mods: Mods): boolean {
    if (this.making) return true;
    // Nothing to draw in yet: the click picks the room.
    if (this.what === 'walked' && this.room === null) return false;
    // The second click of two: the line ends at the corner the first one put, and is made.
    if (this.line.twice(px)) {
      void this.endNow();
      return true;
    }
    if (this.resting) {
      const grip = this.gripAt(px);
      if (grip?.kind === 'corner' && grip.piece === this.current && grip.i === this.open!.corners.length - 1) {
        this.line.go();
        this.last = px;
        this.hot = null;
      }
      this.changed();
      return true;
    }
    const now = this.pieces[this.current];
    if (now?.draft.closed) {
      // A click on another piece makes it the one the panel shows; one in the open does nothing.
      const grip = this.gripAt(px);
      if (grip) this.pick(grip.piece);
      return true;
    }
    this.last = px;
    const next = this.next(px);
    if (!next) {
      // What is typed has no corner, which the bar says already.
      if (this.guide.typing) return true;
      this.d.ctx.status(this.unframed ? TEXT.interior.outline.waiting : now ? TEXT.interior.outline.offSurface : TEXT.interior.place.nowhere, 'warning');
      return true;
    }
    if (this.what === 'platform' && !now) {
      this.host = this.landed && hostAt(this.d, px, this.landed);
      if (this.host === null) {
        this.d.ctx.status(TEXT.interior.outline.noHost, 'warning');
        return true;
      }
    }
    this.put(next.on, next.uv, next.closes);
    this.line.put(px);
    return true;
  }

  key(e: KeyboardEvent): boolean {
    if (e.ctrlKey || e.altKey || e.metaKey) return false;
    if (e.code === 'Enter' || e.code === 'NumpadEnter') {
      const next = this.guide.typing && this.last ? this.next(this.last) : null;
      if (next) this.put(next.on, next.uv, false);
      else void this.enter();
      return true;
    }
    if (e.code === 'Backspace') {
      if (this.guide.key(e)) return true;
      if (!this.back()) return false;
      this.draw();
      return true;
    }
    return (this.open?.corners.length ?? 0) > 0 && !this.resting && this.guide.key(e);
  }

  undo(): (() => void) | null {
    const change = this.changes.at(-1);
    if (change && !this.making) {
      return () => {
        this.changes.pop();
        change.back();
        this.changed();
      };
    }
    return this.pieces.length || this.making ? () => void this.back() : null;
  }

  sketch(): Drawing {
    const { current, changes } = this;
    const was = this.pieces.map((p) => ({ p, corners: p.draft.corners, closed: p.draft.closed, floor: p.floor, ceiling: p.ceiling }));
    const kept = [...changes];
    const put = (): void => {
      this.pieces = was.map(({ p, corners, closed, floor, ceiling }) => {
        [p.draft.corners, p.draft.closed, p.floor, p.ceiling] = [corners, closed, floor, ceiling];
        return p;
      });
      this.current = current;
      this.changes = kept;
      this.changed();
    };
    return { of: [current, ...was.flatMap((x) => [x.p, x.corners, x.closed, x.floor, x.ceiling])], put };
  }

  back(): boolean {
    if (this.making) return true;
    if (this.guide.typing) {
      this.guide.reset();
      this.draw();
      return true;
    }
    const p = this.pieces[this.current];
    if (!p) {
      // Add a piece, with nothing of it drawn yet.
      if (!this.pieces.length) return false;
      this.current = this.pieces.length - 1;
      this.changed();
      return true;
    }
    this.changes = [];
    p.draft.back();
    if (!p.draft.corners.length) {
      this.pieces.splice(this.current, 1);
      this.current = Math.max(0, this.pieces.length - 1);
      this.line.go();
    }
    this.changed();
    return true;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (this.what === 'walked' && (what.has('rooms') || what.has('view'))) {
      // The room drawn in stays the same whatever is picked meanwhile, for as long as it is there.
      const { state } = this.d;
      if (this.room === null || (state.view && !state.row(this.room))) {
        const next = state.activeRoom;
        if (next !== this.room) {
          this.room = next;
          this.pieces = [];
          this.changes = [];
          this.current = 0;
          this.changed();
        }
      }
      void this.readFrame();
    }
    if (what.has('design')) void this.readFrame();
    if (what.has('snap') || what.has('floor') || what.has('design')) this.draw();
  }

  dispose(): void {
    this.gone = true;
    this.snapper.dispose();
    this.guide.dispose();
    this.land.dispose();
    this.pad.dispose();
    this.form.dispose();
  }

  // ------------------------------------------------------------------ drawing

  /** How high a piece starts out. */
  private get highFt(): number {
    return (this.what === 'walked' ? WALKED_FT : ROOM_FT) * largestSize(this.d);
  }

  private put(on: LevelSurface, uv: api.Vec2, closes: boolean): void {
    let p = this.pieces[this.current];
    if (!p) {
      const before = this.pieces.at(-1);
      p = { draft: new OutlineDraft(on), floor: { z: 0, x: 0, y: 0 }, ceiling: { z: before?.ceiling.z ?? (this.what === 'platform' ? -SLAB_FT : this.highFt), x: 0, y: 0 } };
      this.pieces.push(p);
      this.current = this.pieces.length - 1;
    }
    this.land.begun();
    this.guide.reset();
    this.line.go();
    this.changes = [];
    p.draft.add(uv, closes ? Infinity : 0);
    this.changed();
  }

  /** Where the next corner goes with the pointer at `px`: snapped, in line, or as far as was typed; `closes`: on the first corner. */
  private next(px: Px): { on: LevelSurface; uv: api.Vec2; closes: boolean } | null {
    const draft = this.pieces[this.current]?.draft;
    if (this.unframed) return null;
    if (!draft) {
      // What is drawn in a room that is there goes by that one's floor, and another piece by the first one's.
      const before = this.pieces[0]?.draft.on;
      const free = !before && (this.what === 'room' || this.what === 'platform');
      const land = landOn(this.d, px, before ? { last: { on: before } } : free ? { middleFt: this.what === 'platform' ? 0 : this.highFt / 2, typed: this.land.typed } : { inside: false });
      this.landed = land?.height ?? null;
      if (free && land) this.land.ask(px, land.height);
      else this.land.clear();
      if (!land) return null;
      const on = this.floorOf(land.on, land.at);
      const uv = on === land.on ? land.uv : on.toLevel(land.at).uv;
      return { on, uv: this.snapper.onLevel(on, uv)?.uv ?? uv, closes: false };
    }
    const v = this.d.ctx.view.viewport;
    const { on, corners } = draft;
    const land = landOn(this.d, px, { last: { on } });
    if (!land) return null;
    const mayClose = this.path ? corners.length > 1 : draft.enough;
    const first = corners[0]!.at;
    // The side being drawn is that of a corner after the last one.
    const sides = sidesOf([...corners, { at: land.uv }], false, corners.length);
    const taken = (uv: api.Vec2, closes: boolean): { on: LevelSurface; uv: api.Vec2; closes: boolean } => {
      this.guide.show(on, uv, sides);
      return { on, uv, closes };
    };
    // What is typed holds, whatever is near.
    if (!this.guide.typing) {
      if (mayClose && pxBetween(v.project(on.toShip(first)), px) <= SNAP_PX) return taken(first, true);
      const point = this.snapper.onLevel(on, land.uv);
      if (point) return taken(point.uv, false);
    }
    const uv = this.guide.fit(on, land.uv, sides, { snap: this.snapper.on(), level: corners.length > 1 ? first : undefined });
    return uv && { on, uv, closes: false };
  }

  /** The surface a walked space is drawn on: square to its room's own up, so that a tilted room is drawn in as it stands. */
  private floorOf(on: LevelSurface, at: api.Vec3): LevelSurface {
    const frame = this.what === 'walked' ? this.roomFrame() : undefined;
    return frame ? levelSurface({ at, up: column(frame, 2), x: column(frame, 0) }) : on;
  }

  /** `p` is about to change without a corner more or less: Ctrl+Z puts it back as it is now. What is typed on in one field is one change. */
  private changing(p: Drawn, by: string): void {
    if (by !== 'drag' && this.changes.at(-1)?.by === by) return;
    const { floor, ceiling, draft } = p;
    const { corners } = draft;
    const back = (): void => {
      draft.corners = corners;
      [p.floor, p.ceiling] = [floor, ceiling];
    };
    this.changes.push({ by, back });
  }

  private changed(say = true): void {
    if (say && !this.gone) this.d.ctx.status(this.prompt());
    this.form.show();
    this.draw();
  }

  private draw(): void {
    if (this.gone) return;
    const strokes: Stroke[] = [];
    const dots: Dot[] = [];
    const closed = this.closedPieces();
    this.pieces.forEach((p, i) => {
      const color = i === this.current ? INK.shape : INK.quiet;
      if (!p.draft.closed || this.path) strokes.push({ points: p.draft.on.trace(p.draft.corners, p.draft.closed), color });
    });
    if (closed && !this.path) {
      const now = this.pieces[this.current];
      closed.of.forEach((p, i) => pieceLines(closed.frame, closed.pieces[i]!).forEach((points) => strokes.push({ points, color: p === now ? INK.shape : INK.quiet })));
    }
    const open = this.pieces[this.current]?.draft;
    const follows = this.last !== null && !this.resting;
    // Nothing follows the pointer: the outline as it would close.
    if (!follows && !this.path && open && !open.closed && open.enough) strokes.push({ points: open.on.trace([{ at: open.corners.at(-1)!.at }, { at: open.corners[0]!.at }], false), color: INK.shape, dashed: true });
    let sides = this.dragging;
    if (this.last && follows && !this.dragging && !this.making && !open?.closed && !this.hot && !(this.what === 'walked' && this.room === null)) {
      const next = this.next(this.last);
      if (next) {
        const at = next.on.toShip(next.uv);
        if (open?.corners.length) {
          const from = open.corners.at(-1)!;
          strokes.push({ points: open.on.trace([{ at: from.at }, { at: next.uv }], false), color: INK.hot });
          // At rest on the corner just clicked there is no side yet.
          if (open.far(from.at, next.uv) >= SAME_FT) {
            sides = true;
            this.d.ctx.status(`${this.guide.says()} ${TEXT.interior.line.right}`);
          }
        }
        dots.push({ at, color: next.closes ? INK.hot : INK.shape });
      }
    } else if (!this.dragging) this.snapper.clear();
    // With all of it taken back or made the line at its height goes too.
    if (!this.pieces.length && (!follows || this.making)) this.land.clear();
    if (!sides) this.guide.hide();
    const hot = JSON.stringify(this.hot);
    for (const g of this.gripList()) dots.push({ at: g.at, color: JSON.stringify(g) === hot ? INK.hot : g.kind === 'bend' ? INK.quiet : INK.grip });
    this.pad.lines(strokes);
    this.pad.dots(dots);
  }

  // ------------------------------------------------------------------ handles

  /** The closed pieces in the room's frame, with the drawn ones they are of; null for none. */
  private closedPieces(frame = this.what === 'walked' ? this.roomFrame() : undefined): { readonly frame: api.Mat4; readonly pieces: readonly api.Piece[]; readonly of: readonly Drawn[] } | null {
    const of = this.pieces.filter((p) => p.draft.closed && p.draft.enough);
    return of.length ? { ...piecesOf(of, frame), of } : null;
  }

  private gripList(): Grip[] {
    const out: Grip[] = [];
    this.pieces.forEach(({ draft }, piece) => {
      draft.corners.forEach((c, i) => out.push({ kind: 'corner', piece, i, at: draft.on.toShip(c.at) }));
      for (let i = 0; i < draft.sides; i++) out.push({ kind: 'bend', piece, i, at: draft.on.toShip(draft.sideMiddle(i)) });
    });
    // A platform's height was set by its first corner.
    const closed = this.path || this.what === 'platform' ? null : this.closedPieces();
    const p = this.pieces[this.current];
    const shown = p && closed ? closed.pieces[closed.of.indexOf(p)] : undefined;
    if (!closed || !shown) return out;
    const piece = this.current;
    const m = middleOf(shown.outline);
    const reach = [0, 1].map((k) => Math.max(...shown.outline.map((c) => c.at[k as 0 | 1])) - m[k as 0 | 1]) as [number, number];
    const top = shown.ceiling as api.Piece['floor'];
    const on = (s: api.Piece['floor'], at: api.Vec2): api.Vec3 => placed(closed.frame, [at[0], at[1], heightOf(s, at)]);
    // Seen from straight above a height can't be dragged, so its handle isn't offered.
    const v = this.d.ctx.view.viewport;
    const [low, high] = [on(shown.floor, m), on(top, m)];
    if (pxBetween(v.project(low), v.project(high)) < 2 * SNAP_PX) return out;
    out.push({ kind: 'floor', piece, at: low }, { kind: 'ceiling', piece, at: high });
    if (this.slopes !== 'none') {
      // A slope's handle stands where a straight side's bend handle does, which would be taken first.
      for (let i = out.length - 1; i >= 0; i--) if (out[i]!.kind === 'bend' && out[i]!.piece === piece) out.splice(i, 1);
      const s = this.slopes === 'floor' ? shown.floor : top;
      for (const axis of [0, 1] as const) out.push({ kind: 'slope', of: this.slopes, axis, piece, at: on(s, axis === 0 ? [m[0] + reach[0], m[1]] : [m[0], m[1] + reach[1]]) });
    }
    return out;
  }

  private gripAt(px: Px): Grip | null {
    if (this.making) return null;
    const v = this.d.ctx.view.viewport;
    let best: Grip | null = null;
    let far = SNAP_PX;
    for (const g of this.gripList()) {
      if (!v.inFront(g.at)) continue;
      // A corner is taken from farther off than what is between two of them.
      const d = pxBetween(v.project(g.at), px) - (g.kind === 'corner' ? CORNER_PX : 0);
      if (d < far) [best, far] = [g, d];
    }
    return best;
  }

  private drag(from: Px): ActiveDrag | null {
    const grip = this.gripAt(from);
    const p = grip && this.pieces[grip.piece];
    if (!grip || !p) return null;
    this.current = grip.piece;
    this.dragging = true;
    this.guide.reset();
    const was = { corners: p.draft.corners, floor: p.floor, ceiling: p.ceiling };
    const fine = new FinePointer(from);
    this.changing(p, 'drag');
    const end = (): void => {
      if (!this.dragging) return;
      this.dragging = false;
      this.redrag = null;
      this.guide.reset();
      this.hot = null;
      this.snapper.clear();
      this.changed();
    };
    const cancel = (): void => {
      if (!this.dragging) return;
      this.changes.pop()?.back();
      end();
    };
    if (grip.kind === 'corner' || grip.kind === 'bend') {
      const at = grip.kind === 'corner' ? was.corners[grip.i]!.at : p.draft.sideMiddle(grip.i);
      const { on } = p.draft;
      const corner = grip.kind === 'corner';
      const sides = corner ? sidesOf(was.corners, p.draft.closed, grip.i) : [];
      const move = (px: Px, mods: Mods): void => {
        this.redrag = () => move(px, mods);
        const land = landOn(this.d, fine.at(px, mods.shift), { last: { on } });
        if (!land) return;
        const point = this.guide.typing ? null : this.snapper.onLevel(on, land.uv, mods);
        if (corner) {
          if (point) this.guide.show(on, point.uv, sides);
          const uv = point?.uv ?? this.guide.fit(on, land.uv, sides, { snap: this.snapper.on(mods) });
          if (!uv) return;
          p.draft.moveCorner(grip.i, uv);
          this.d.ctx.status(`${this.guide.says()} ${TEXT.interior.sides.drag}`.trim());
        } else p.draft.bend(grip.i, point?.uv ?? land.uv);
        this.draw();
      };
      return {
        move,
        key: (e) => corner && sides.length > 0 && this.guide.key(e),
        release: end,
        cancel,
      };
    }
    // Heights and slopes go up and down where the handle stands.
    const frame = this.closedPieces()!.frame;
    const up = column(frame, 2);
    const start = alongRay(this.d, from, grip.at, up) ?? 0;
    const reach = grip.kind === 'slope' ? into(frame, grip.at)[grip.axis] - middleOf(p.draft.on.outline(p.draft.corners, frame).corners)[grip.axis] : 1;
    let typed = '';
    let by = 0;
    const show = (): void => {
      const amount = /\d/.test(typed) ? (parseLength(typed, this.d.ctx.units()) ?? 0) : by;
      if (grip.kind === 'slope') p[grip.of] = { ...was[grip.of], [grip.axis === 0 ? 'x' : 'y']: was[grip.of][grip.axis === 0 ? 'x' : 'y'] + amount / reach };
      else {
        const k = grip.kind as 'floor' | 'ceiling';
        p[k] = { ...was[k], z: was[k].z + amount };
        this.d.ctx.status(`${TEXT.interior.outline[k]}: ${formatLength(p[k].z, this.d.ctx.units())}`);
      }
      this.form.show();
      this.draw();
    };
    return {
      move: (px, mods) => {
        const t = alongRay(this.d, fine.at(px, mods.shift), grip.at, up);
        if (t === null) return;
        by = t - start;
        by += grip.kind === 'slope' ? 0 : (this.snapper.along(plus(grip.at, up, by), up, 'height', mods)?.byFt ?? 0);
        show();
      },
      key: (e) => {
        const c = e.ctrlKey || e.altKey || e.metaKey ? null : typedOf(e.code);
        if (c === null) return false;
        typed = c === 'Backspace' ? typed.slice(0, -1) : c === '-' ? (typed.startsWith('-') ? typed.slice(1) : `-${typed}`) : typed + c;
        show();
        return true;
      },
      release: end,
      cancel,
    };
  }

  // ------------------------------------------------------------------ pieces, and the end

  private pick(i: number): void {
    // A piece half drawn stays; it is come back to by its number.
    this.line.go();
    this.current = i;
    this.changed();
  }
  private addPiece(): void {
    this.line.go();
    this.current = this.pieces.length;
    this.changed();
  }
  private removePiece(): void {
    this.line.go();
    this.changes = [];
    this.pieces.splice(this.current, 1);
    this.current = Math.max(0, this.pieces.length - 1);
    this.changed();
  }

  private endWord(): string {
    const t = TEXT.interior.outline;
    const p = this.pieces[this.current];
    if (this.path) return t.use;
    if (!p?.draft.closed && p?.draft.corners.length) return t.close;
    return this.what === 'walked' ? t.finish : this.what === 'platform' ? t.makePlatform : t.make;
  }
  private canEnd(): true | string {
    const t = TEXT.interior.outline;
    if (this.what === 'walked' && this.room === null) return t.noRoom;
    const p = this.pieces[this.current];
    if (this.path) return p && p.draft.corners.length > 1 ? true : t.shortPath;
    if (p && !p.draft.closed) return p.draft.enough ? true : t.tooFew;
    return this.pieces.length ? true : t.tooFew;
  }

  /** The outline or path being drawn, or null when it is closed or there is none. */
  private get open(): OutlineDraft | null {
    const draft = this.pieces[this.current]?.draft;
    return draft && !draft.closed ? draft : null;
  }
  /** It was let go: nothing follows the pointer until its last corner is clicked. */
  private get resting(): boolean {
    return this.line.stopped && (this.open?.corners.length ?? 0) > 0;
  }

  /** A double click: closes it and ends the drawing at once. */
  private async endNow(): Promise<void> {
    if (!this.path && this.open) {
      await this.enter();
      if (this.open) return;
    }
    await this.enter();
  }
  /** Enter: closes the outline being drawn; with all closed, ends the drawing. */
  private async enter(): Promise<void> {
    if (this.making) return;
    const can = this.canEnd();
    if (can !== true) return this.d.ctx.status(can, 'warning');
    const p = this.pieces[this.current];
    if (this.path) {
      const { corners, closed, on } = p!.draft;
      this.d.state.openTool(null);
      this.drawn?.({ corners, closed, on });
      return;
    }
    if (p && !p.draft.closed) {
      p.draft.closed = true;
      this.guide.reset();
      this.line.go();
      return this.changed();
    }
    const open = this.pieces.findIndex((x) => !x.draft.closed);
    if (open >= 0) {
      this.pick(open);
      return this.d.ctx.status(TEXT.interior.outline.unfinished, 'warning');
    }
    this.making = true;
    let made = false;
    try {
      made = await (this.what === 'walked' ? this.makeWalked() : this.what === 'platform' ? this.makePlatform() : this.makeRoom());
    } finally {
      this.making = false;
    }
    // A refusal leaves the drawing to be mended.
    if (this.gone) return;
    if (made) {
      this.pieces = [];
      this.changes = [];
      this.current = 0;
      this.slopes = 'none';
      if (this.what === 'walked') return this.d.state.openTool(null);
    }
    this.form.show();
    this.draw();
  }

  private async makeRoom(): Promise<boolean> {
    const { frame, pieces } = this.closedPieces()!;
    return (await makeOne(this.d, TEXT.interior.place.label.add, (o) => api.makeRoom({ seen: { kind: 'pieces', pieces }, frame }, o))) !== null;
  }

  /** The core gives it its height, from its gravity and its room. */
  private async makePlatform(): Promise<boolean> {
    const { frame, pieces } = this.closedPieces()!;
    const seen: api.Space = { kind: 'pieces', pieces: pieces.map((p) => ({ ...p, ceiling: { z: this.highFt, x: 0, y: 0 } })) };
    return this.host !== null && (await makePlatform(this.d, { seen, frame }, { in: this.host })) !== null;
  }

  private record(): api.RoomRecord | undefined {
    return this.room === null ? undefined : this.d.host().companion.rooms?.rooms[this.room];
  }
  private roomFrame(): api.Mat4 | undefined {
    return this.record()?.frame ?? (this.found?.room === this.room ? this.found?.frame : undefined);
  }
  /** The found room's frame hasn't come yet, so nothing is drawn: it would be drawn in the floor's axes. */
  private get unframed(): boolean {
    return this.what === 'walked' && this.room !== null && isFound(this.room) && this.roomFrame() === undefined;
  }
  private async readFrame(): Promise<void> {
    const { room } = this;
    if (this.what !== 'walked' || room === null || !isFound(room) || this.record()) return;
    const host = this.d.host();
    const a = await host.interior<'room'>({ kind: 'room', room: roomRefOf(room) });
    // Stale: a step is on its way, and it asks again (update).
    if (this.gone || this.d.host() !== host || this.room !== room) return;
    if (a.ok) {
      this.found = { room, frame: a.found.frame };
      this.changed(false);
    } else if ('refused' in a) this.d.ctx.status(a.refused, 'problem');
  }

  private async makeWalked(): Promise<boolean> {
    const { d } = this;
    const host = d.host();
    if (this.room !== null && isFound(this.room)) {
      // Its shape and frame as they will be once Drydock keeps track of it, which goes in the same step.
      const { room } = this;
      const a = await host.interior<'room'>({ kind: 'room', room: roomRefOf(room) });
      if (d.host() !== host || this.gone) return false;
      if (!a.ok) {
        d.ctx.status('refused' in a ? a.refused : TEXT.interior.movedOn, 'warning');
        return false;
      }
      return this.sendWalked(room, a.found);
    }
    const record = this.record();
    return this.room !== null && record !== undefined && this.sendWalked(this.room, record);
  }
  private async sendWalked(room: RoomId, { seen, frame }: Pick<api.RoomRecord, 'seen' | 'frame'>): Promise<boolean> {
    const closed = this.closedPieces(frame);
    if (!closed) return false;
    const { d } = this;
    return commitRooms(d, TEXT.interior.outline.label.walked, [room], [api.reshapeRoom(roomRefOf(room), { seen, walked: { kind: 'pieces', pieces: closed.pieces } })]);
  }
}
