// SPDX-License-Identifier: MIT
// Move, rotate and scale (G, R, S) as Blender runs them: the pointer drives the change, X/Y/Z keep it to an axis,
// Shift+X/Y/Z keep it off one, typed numbers replace the pointer, Ctrl snaps and Shift held gives fine steps (the
// pointer counts a tenth, Blender's precision). An axis key locks to the header's orientation (orientation.ts),
// pressed again to the other one, a third time frees it. The session only works out a matrix;
// the view previews it and commitTransform hands it to core as one undo step. Lengths are feet, as in core.
import * as api from '@drydock-soh/core/api';
import type { Units } from '../../shared/ipc';
import { snapTo } from '../../shared/grid-snap';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import { formatLength, parseLength } from '../units';
import { GLOBAL_FRAME, GLOBAL_ONLY, ORIENTATION_NAMES, type Frame, type OrientationFrames } from './orientation';
import type { SlideRun } from '../model/slide-run';
import type { SnapHit, SnapKind } from './snap-targets';
import type { OrientationKind, SnapChoice } from './transform-choices';

export type TransformMode = 'move' | 'rotate' | 'scale';
/** The arguments of a session on one turret piece (turret-piece.ts); the view's start reads it through here. */
export { dropMoved, pieceBegin, showMoved } from './turret-piece';
/**
 * Free, kept to an axis, or kept off one (a plane). `frame` and `orientation` say whose axes: absent, the world's
 * (Global); otherwise the frame's axis `axis` (or the plane square to its axis `normal`).
 */
export type Lock =
  | { kind: 'free' }
  | { kind: 'axis'; axis: 0 | 1 | 2; frame?: Frame; orientation?: OrientationKind }
  | { kind: 'plane'; normal: 0 | 1 | 2; frame?: Frame; orientation?: OrientationKind };

/** What a move can stop at beside the snap step (DETAIL.md, "Snapping"): the view's side of it. */
export interface MoveSnap {
  /** The header's choice, read as the move goes. Each choice is an object of its own. */
  choice(): SnapChoice;
  /** The target of `kinds` for a pointer at `px`. */
  target(px: readonly [number, number], kinds: ReadonlySet<SnapKind>): SnapHit | null;
  /** Which place of the selection, as it was at the start, is put on `at`, for a selection that the pointer has moved by `by`. */
  source(at: api.Vec3, by: api.Vec3): api.Vec3;
  /** Whether the place `from` of the selection, put on `hit`, becomes one with a point of its own part. */
  merges(from: api.Vec3, hit: SnapHit): boolean;
}

export interface TransformStart {
  mode: TransformMode;
  ids: readonly number[];
  /** Where a turn or a resize goes about (pivot.ts): the selection's box center unless the header's Pivot says otherwise. */
  pivot: api.Vec3;
  /** Individual Origins: each part's own pivot, which its turn or resize goes about (the pointer's angle stays about `pivot`). */
  each?: ReadonlyMap<number, api.Vec3> | null;
  /** Parts drawn moving that the edit doesn't name, as they follow by themselves: a hull's panel lines, each with its hull, whose pivot it takes. */
  carried?: ReadonlyMap<number, number>;
  /** A line said after the status while the session runs: the pivot chosen couldn't be used, and why. */
  note?: string;
  /** Unit vectors in world space: the screen's right and up, and the direction from the pivot toward the viewer. */
  viewRight: api.Vec3;
  viewUp: api.Vec3;
  viewToward: api.Vec3;
  /** Feet per screen pixel at the pivot's depth. */
  ftPerPx: number;
  /** Where the pivot and the pointer were on screen when the session started (CSS pixels, y down). */
  pivotPx: readonly [number, number];
  startPx: readonly [number, number];
  units: Units;
  /** The step Ctrl snaps a move to, in feet (shared/grid-snap.ts: the snap setting). */
  snapFt: number;
  /**
   * The session's first lock (a drag handle's axis); free when left out. X, Y and Z change it as in any session. With
   * no frame of its own it takes the first of `frames` (a handle is drawn in that frame).
   */
  lock?: Lock;
  /** The unit way a move goes while no axis is chosen, up and down it, in place of a free move: faces that are extruded. The axis keys choose another way, and come back to it where they'd free a move. */
  along?: api.Vec3;
  /** What the status line calls the change, in place of Move, Rotate or Scale. */
  called?: string;
  /** The frames the axis keys cycle through (orientation.ts framesFor); Global alone when left out. */
  frames?: OrientationFrames;
  /**
   * A drag handle's scale: the drawn arrow's length in feet. While the session keeps to one axis, the factor is then
   * 1 plus the pointer's travel along that axis over this length, as Blender's scale handle measures it, so where on
   * the handle the press landed doesn't matter. Back past the pivot the factor goes below 0, a mirror.
   */
  scaleRefFt?: number;
  /**
   * A tweak's scale: the least distance from the pivot, in screen pixels, that the factor is measured against. A press
   * closer than this counts the pointer's travel out from the pivot over this distance instead, so a press on or near
   * the pivot still grows smoothly rather than jumping (or doing nothing on the pivot itself).
   */
  scaleFloorPx?: number;
  /**
   * The session works on one piece of a turret (turret-piece.ts): the commit is api.moveTurretPiece of this turret and
   * piece, and the turret is drawn with the piece moved while it runs (turret-piece.ts showMoved).
   */
  piece?: { id: number; piece: api.TurretPiece };
  /**
   * The thing moved scales evenly only (a reference picture, which keeps its aspect): a scale gives the same factor on
   * every axis whatever the lock, which only says how a handle's drag is measured.
   */
  even?: boolean;
  /**
   * A thing whose turn catches by itself: the angle that a turn of `deg` about the unit `axis` comes to, with `ctrl` as it is held. It takes the
   * place of Ctrl's whole steps; a typed angle is as typed.
   */
  turns?(deg: number, axis: api.Vec3, ctrl: boolean): number;
  /** What a move snaps to; left out, Ctrl alone snaps, to the step. */
  snap?: MoveSnap;
  /** What the view has to say after the status line as the session stands: how far it reaches, which keys count. */
  says?(): readonly string[];
}

/** Matrix `m` about `pivot`: T(pivot) · m · T(-pivot). */
export function aboutPivot(pivot: api.Vec3, m: api.Mat4): api.Mat4 {
  return api.multiply(api.translation(pivot), api.multiply(m, api.translation([-pivot[0], -pivot[1], -pivot[2]])));
}

/** The selected ids split into those core lets the user move, turn and resize (canTransform) and the rest. */
export function movableIds(d: api.Design, ids: readonly number[]): { ok: number[]; refused: number[] } {
  const ok: number[] = [];
  const refused: number[] = [];
  for (const id of ids) {
    (api.canTransform(d, id) ? ok : refused).push(id);
  }
  return { ok, refused };
}

/** Each axis as the status line names it: its letter, then the ship's directions along it. */
const AXIS_NAMES = [TEXT.ship.axisName(0), TEXT.ship.axisName(1), TEXT.ship.axisName(2)] as const;
const LETTERS = ['X', 'Y', 'Z'] as const;
// Ctrl's steps: half a metre or a foot per axis for a move, 15° for a turn, 0.1 for a scale.
const ROTATE_STEP = 15;
const SCALE_STEPS_PER_UNIT = 10;
// Shift held: the pointer's travel counts this much, as Blender's precision.
const FINE = 0.1;
// A plain number, as typed for a turn or a scale (no unit).
const NUMBER = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)$/;
// An axis drawn shorter than this on screen (per foot of the axis, in feet across the screen) faces the viewer: it lies
// within about 5.7° of the line of sight. A plane whose normal is closer to square to the line of sight than this is
// seen edge-on. Either way the pointer can't be followed exactly, and the move falls back as Blender's does.
const FACING = 0.1;

const dot = (a: api.Vec3, b: api.Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const scaled = (a: api.Vec3, k: number): api.Vec3 => [a[0] * k, a[1] * k, a[2] * k];
const plus = (a: api.Vec3, b: api.Vec3): api.Vec3 => [a[0] + b[0], a[1] + b[1], a[2] + b[2]];
// Turns -0 into 0, so a value that rounds to nothing never shows as "-0".
const noNegZero = (v: number): number => (v === 0 ? 0 : v);

/** What a move does with the pointer where it is: how far it goes, and the target it stops on with the place put there. */
interface Aim {
  by: api.Vec3;
  on: { hit: SnapHit; from: api.Vec3 } | null;
}
const STEP_ONLY: SnapChoice = { on: false, to: new Set(['grid'] as const), with: 'closest' };

/**
 * What the modal keymap gives a running session (workspaces.ts transformKeyRoute): a lock to an axis, a lock off it
 * to the other two (a plane), or a typed character ('0' to '9', '-', '.', 'Backspace'; shared/keys.ts typedOf).
 */
export type ModalInput = 'axisX' | 'axisY' | 'axisZ' | 'planeX' | 'planeY' | 'planeZ' | { typed: string };

/**
 * One session, from the key or the press to the click, Enter, or Esc. It is always in one of two states: the move, turn or resize
 * it began as, or (`slide`) a slide of the same pick, which G turns a move into and back. The pointer, Shift's fine steps, Ctrl and
 * the typed text go to the state it is in; what a move snaps to is worked out in `aim` and nowhere else.
 */
export class TransformSession {
  private slideNow: SlideRun | null = null;
  /** Whether the pointer has driven it yet: until then nothing snaps, so a press let go in place moves nothing. */
  private pointed = false;
  /** `aim`'s last answer and what it was worked out from. */
  private aimed: { from: readonly unknown[]; aim: Aim } | null = null;
  private lockNow: Lock;
  private text = '';
  // Where the pointer counts as being: the real pointer while Shift has never been held, else a tenth of its travel
  // since Shift went down, added to where it had got to then.
  private px: readonly [number, number];
  private ctrl = false;
  // The real pointer at the last call, and Shift's state then.
  private rawPx: readonly [number, number];
  private shift = false;
  // Shift held: the real pointer and the counted one when it went down. Let go: the counted pointer's offset from the
  // real one, kept so the value reached stays. The same for the swept angle of a turn.
  private fineFrom: { raw: readonly [number, number]; px: readonly [number, number]; deg: number; rawDeg: number } | null = null;
  private pxOffset: readonly [number, number] = [0, 0];
  private degOffset = 0;
  // The pointer's angle about the pivot on screen (anticlockwise from the right) where the sweep started and where it
  // last was, and the whole turns it has made since: the swept angle is (last - start) + 360 * turns, so a pointer back
  // on its start pixel gives exactly 0.
  private startScreenDeg: number | null;
  private lastScreenDeg: number | null;
  private turns = 0;

  private readonly frames: OrientationFrames;
  /** The lock while the user has chosen none. */
  private readonly rest: Lock;

  constructor(private readonly s: TransformStart) {
    this.px = this.rawPx = s.startPx;
    this.frames = s.frames ?? GLOBAL_ONLY;
    const l = s.lock;
    // Only the third axis of it is ever read.
    this.rest = s.along ? { kind: 'axis', axis: 2, frame: [s.along, s.along, s.along] } : { kind: 'free' };
    this.lockNow = !l || l.kind === 'free' ? this.rest : l.frame ? l : inFrame(l, this.frames.first);
    this.startScreenDeg = this.lastScreenDeg = this.screenAngle(s.startPx);
  }

  /** Move, rotate or scale. */
  get mode(): TransformMode {
    return this.s.mode;
  }
  /** The pivot the session goes about (TransformStart.pivot). */
  get pivot(): api.Vec3 {
    return this.s.pivot;
  }
  /** The parts the session moves. */
  get ids(): readonly number[] {
    return this.s.ids;
  }
  get lock(): Lock {
    return this.lockNow;
  }
  /** Whether no axis or plane is chosen: the change is free, or goes the way it was given (TransformStart.along). */
  get resting(): boolean {
    return this.lockNow === this.rest;
  }
  /** Where the pointer was when it started. */
  get startPx(): readonly [number, number] {
    return this.s.startPx;
  }
  /** The slide it is, or null while it moves, turns or resizes. */
  get slide(): SlideRun | null {
    return this.slideNow;
  }
  /** Slides by `run` from here on, or with null moves again; what was typed is dropped. */
  slideBy(run: SlideRun | null): void {
    this.slideNow = run;
    this.text = '';
    if (this.pointed) run?.pointer(this.px, this.ctrl);
  }
  /** The target a move is on, or null. */
  get hit(): SnapHit | null {
    return this.s.mode === 'move' && !this.slideNow && this.text === '' ? (this.aim().on?.hit ?? null) : null;
  }
  /** What a move could snap to is other than it was: it is looked for again. */
  aimAgain(): void {
    this.aimed = null;
  }
  /** The typed text, or '' while the pointer drives the change. */
  get typed(): string {
    return this.text;
  }
  /**
   * A turn's angle in degrees, right-handed about its axis (typed, or swept with Shift's fine steps and Ctrl's 15°):
   * the plane gizmo's ring reads it to turn a plane rather than parts.
   */
  get degrees(): number {
    return this.angle();
  }

  /**
   * Takes the modal keymap's input while the session runs: a lock to an axis, or off it to the other two, in the
   * header's orientation; the same key again locks in the other orientation (frames.second), even where its axes are
   * the same, and once more frees it (a session given no frames has no second, so its second press frees). Another axis or plane starts at the header's orientation again. A digit,
   * the point, minus or Backspace edits the typed value. Anything else types nothing. A slide keeps to its rails: no lock.
   */
  modal(a: ModalInput): void {
    if (typeof a === 'string') {
      if (this.slideNow) return;
      const axis = LETTERS.indexOf(a.slice(-1) as 'X') as 0 | 1 | 2;
      const next: Exclude<Lock, { kind: 'free' }> = a.startsWith('plane') ? { kind: 'plane', normal: axis } : { kind: 'axis', axis };
      const { first, second } = this.frames;
      const now = this.lockNow;
      if (this.resting || !sameLock(now, next)) this.lockNow = inFrame(next, first);
      else if (orientationOf(now) === first.kind && second) this.lockNow = inFrame(next, second);
      else this.lockNow = this.rest;
      return;
    }
    const t = a.typed;
    if (t === '.') {
      if (!this.text.includes('.')) this.text += '.';
    } else if (t === '-') {
      // As in Blender, minus turns the sign over at any point rather than typing a character.
      this.text = this.text.startsWith('-') ? this.text.slice(1) : `-${this.text}`;
    } else if (t === 'Backspace') this.text = this.text.slice(0, -1);
    else if (/^[0-9]$/.test(t)) this.text += t;
    this.slideNow?.typed(this.text);
  }

  /**
   * The pointer is at `px` (CSS pixels, y down). `ctrl` held snaps the result; `shift` held counts the pointer's travel
   * since Shift went down a tenth, for a move, a turn and a resize alike, and letting it go keeps what was reached and
   * goes on at the full rate. The travel since the last call counts at the rate Shift now gives. Shift never changes
   * the lock here: the plane locks do that (modal), and a scale box's Shift counts only at the press (handleLock).
   */
  pointer(px: readonly [number, number], mods: { ctrl: boolean; shift: boolean }): void {
    this.ctrl = mods.ctrl;
    if (mods.shift !== this.shift) {
      // Shift went down or up at the last pointer: the change runs from there.
      if (mods.shift) this.fineFrom = { raw: this.rawPx, px: this.px, deg: this.sweptDeg, rawDeg: this.rawSweptDeg };
      else {
        this.pxOffset = [this.px[0] - this.rawPx[0], this.px[1] - this.rawPx[1]];
        this.degOffset = this.sweptDeg - this.rawSweptDeg;
        this.fineFrom = null;
      }
      this.shift = mods.shift;
    }
    this.rawPx = px;
    const f = this.fineFrom;
    this.px = f
      ? [f.px[0] + (px[0] - f.raw[0]) * FINE, f.px[1] + (px[1] - f.raw[1]) * FINE]
      : this.pxOffset[0] === 0 && this.pxOffset[1] === 0
        ? px
        : [px[0] + this.pxOffset[0], px[1] + this.pxOffset[1]];
    this.pointed = true;
    this.slideNow?.pointer(this.px, this.ctrl);
    // The turn follows the real pointer round the pivot; Shift scales its sweep, not the pointer's place.
    const deg = this.screenAngle(px);
    if (deg === null) return; // on the pivot itself: no angle, so the sweep waits for the next point
    if (this.lastScreenDeg === null) {
      // The sweep starts at the first point off the pivot.
      this.startScreenDeg = this.lastScreenDeg = deg;
      return;
    }
    // The pointer went the shorter way round from its last angle: a jump of more than half a turn crossed ±180°.
    this.turns -= Math.round((deg - this.lastScreenDeg) / 360);
    this.lastScreenDeg = deg;
  }

  /** The real pointer's angle about the pivot on screen since the start, anticlockwise, counted past a full turn. */
  private get rawSweptDeg(): number {
    if (this.lastScreenDeg === null || this.startScreenDeg === null) return 0;
    return this.lastScreenDeg - this.startScreenDeg + 360 * this.turns;
  }

  /** The swept angle the turn counts: the real one, with Shift's tenth since it went down and what it left. */
  private get sweptDeg(): number {
    const f = this.fineFrom;
    if (f) return f.deg + (this.rawSweptDeg - f.rawDeg) * FINE;
    return this.degOffset === 0 ? this.rawSweptDeg : this.rawSweptDeg + this.degOffset;
  }

  /** The change as a row-major matrix: a translation for a move, T(pivot)·M·T(−pivot) for a turn or a scale. */
  matrix(): api.Mat4 {
    return this.matrixAbout(this.s.pivot);
  }

  /** The same change about `pivot` instead (a move ignores it): one part's or island's own, for Individual Origins. */
  matrixAbout(pivot: api.Vec3): api.Mat4 {
    return this.s.mode === 'move' ? this.core() : aboutPivot(pivot, this.core());
  }

  /** The change before it is put about a pivot: the move's translation, or the turn or resize about the origin (Repeat Last's). */
  core(): api.Mat4 {
    if (this.s.mode === 'move') return api.translation(this.moveDelta());
    return this.s.mode === 'rotate' ? this.rotationAbout() : this.scaleMatrix();
  }

  /** Each part's own pivot (Individual Origins), or null when every part goes about the one pivot. */
  get each(): ReadonlyMap<number, api.Vec3> | null {
    return this.s.each ?? null;
  }

  /** The change part `id` makes: about its own pivot with Individual Origins, else matrix(). */
  matrixOf(id: number): api.Mat4 {
    const p = this.s.each?.get(this.s.carried?.get(id) ?? id);
    return p ? this.matrixAbout(p) : this.matrix();
  }

  /** Whether the change moves nothing: confirming it makes no edit. */
  isIdentity(): boolean {
    if (this.slideNow) return this.slideNow.still;
    const m = this.matrix();
    const id = api.identity();
    return m.every((v, i) => v === id[i]);
  }

  /**
   * The status line: "Move along X: 2.00 m", "Rotate about Z (Normal): 90°", "Scale: 1.50", with the start's note
   * (the pivot's) after it, the frames' note (the header's orientation working as Global) while a lock is in it, the target a
   * move is on, and what the view adds (TransformStart.says). A slide: how far, how it goes, and its keys.
   */
  status(): string {
    const run = this.slideNow;
    const lock = this.lockNow;
    const b = !this.resting && orientationOf(lock) === this.frames.first.kind ? this.frames.note : undefined;
    const own = run ? run.notes() : [this.s.note, b, this.onTarget()];
    const notes = [...own, ...(this.s.says?.() ?? [])].filter((n): n is string => !!n);
    const line = run ? run.status() : this.line();
    if (!notes.length) return line;
    const ended = notes.map((n, i) => (i + 1 === notes.length || /[.!?。！？]$/.test(n) ? n : `${n}.`));
    return TEXT.transform.withNote(line, ended.reduce((x, y) => TEXT.transform.bothNotes(x, y)));
  }

  /** What the move is on: a target, one it only comes level with (a lock holds it), or a point it becomes one with. */
  private onTarget(): string | undefined {
    if (!this.hit) return undefined;
    const { by, on } = this.aim();
    const { hit, from } = on!;
    if (hit.at.some((x, i) => Math.abs(from[i]! + by[i]! - x) > api.FUZZ)) return TEXT.snapping.level[hit.kind];
    return this.s.snap?.merges(from, hit) ? TEXT.snapping.merges : TEXT.snapping.onto[hit.kind];
  }

  /** An axis as the status line names it: the ship's directions on Global, else its letter and the orientation. */
  private axisName(i: 0 | 1 | 2, lock: Lock): string {
    const o = orientationOf(lock);
    return o === 'global' ? AXIS_NAMES[i] : TEXT.transform.frameAxis(LETTERS[i], ORIENTATION_NAMES[o]);
  }

  private line(): string {
    const t = TEXT.transform;
    const mode = this.s.called ?? this.label();
    const lock = this.lockNow;
    const typing = this.text !== '';
    if (this.s.mode === 'move') {
      const unit = this.s.units;
      if (typing) {
        const amount = `${this.text} ${unit}`;
        if (this.s.along && this.resting) return t.free(mode, amount);
        return t.alongAxis(mode, this.axisName(this.typedMoveAxis(), lock), amount);
      }
      const d = this.moveDelta();
      const len = (v: number): string => formatLength(v, unit);
      if (lock.kind === 'free') return t.free(mode, d.map(len).join(', '));
      // The move in the lock's frame: its travel along each of the frame's axes.
      const f = frameOf(lock);
      const along = (i: 0 | 1 | 2): string => len(dot(d, f[i]));
      if (this.resting) return t.free(mode, along(2));
      if (lock.kind === 'axis') return t.alongAxis(mode, this.axisName(lock.axis, lock), along(lock.axis));
      const [a, b] = planeAxes(lock.normal);
      return t.offAxis(mode, this.axisName(lock.normal, lock), `${along(a)}, ${along(b)}`);
    }
    if (this.s.mode === 'rotate') {
      const amount = `${typing ? this.text : String(noNegZero(Number(this.angle().toFixed(1))))}°`;
      return lock.kind === 'free' ? t.free(mode, amount) : t.aboutAxis(mode, this.axisName(lockAxis(lock), lock), amount);
    }
    const amount = typing ? this.text : noNegZero(this.factor()).toFixed(2);
    if (this.s.even) return t.free(mode, amount);
    if (lock.kind === 'axis') return t.alongAxis(mode, this.axisName(lock.axis, lock), amount);
    if (lock.kind === 'plane') return t.offAxis(mode, this.axisName(lock.normal, lock), amount);
    return t.free(mode, amount);
  }

  /** The undo step's name: "Move", or "Move the gun" for a piece of a turret. */
  label(): string {
    if (this.slideNow) return TEXT.slide.step;
    const mode = TEXT.transform[this.s.mode];
    return this.s.piece ? TEXT.transform.onPiece(mode, TEXT.transform.pieces[this.s.piece.piece]) : mode;
  }

  /** The turret piece this session works on, or null for whole parts. */
  get piece(): TransformStart['piece'] | null {
    return this.s.piece ?? null;
  }

  /** The parts the 3D view draws moving while the session runs: none for a piece of a turret (turret-piece.ts showMoved draws the turret with the piece moved instead). */
  get previewIds(): readonly number[] {
    return this.s.piece ? [] : [...this.s.ids, ...(this.s.carried?.keys() ?? [])];
  }

  /** Every part whose drawing the session may have changed: to put back when it ends. */
  get drawnIds(): readonly number[] {
    return this.s.piece ? this.s.ids : this.previewIds;
  }

  // --- move ---

  /** The axis a typed move goes along: the locked one, the first of a locked plane's two, or X as in Blender. */
  private typedMoveAxis(): 0 | 1 | 2 {
    const lock = this.lockNow;
    if (lock.kind === 'axis') return lock.axis;
    if (lock.kind === 'plane') return planeAxes(lock.normal)[0];
    return 0;
  }

  /** The move in world feet. Typed, along the lock's axis (or its plane's first, or Global X when free); else by the pointer. */
  private moveDelta(): api.Vec3 {
    if (this.text === '') return this.aim().by;
    const ft = parseLength(this.text, this.s.units) ?? 0; // a lone "-" or "." is no move yet
    return scaled(frameOf(this.lockNow)[this.typedMoveAxis()], ft);
  }

  /**
   * Where the pointer takes a move. It snaps while the header's switch is on, or, with Ctrl held, while it is off: to a target
   * near the pointer, held to the lock, else to the snap step where that is chosen. Kept until something it goes by is another,
   * as looking for a target costs.
   */
  private aim(): Aim {
    const { snap } = this.s;
    const choice = snap?.choice() ?? STEP_ONLY;
    const from = [this.px, this.rawPx, this.ctrl, this.lockNow, choice];
    if (this.aimed?.from.every((x, i) => x === from[i])) return this.aimed.aim;
    const aim = this.aimBy(snap, choice);
    this.aimed = { from, aim };
    return aim;
  }

  private aimBy(snap: MoveSnap | undefined, choice: SnapChoice): Aim {
    if (choice.on === this.ctrl) return { by: this.travel(false), on: null };
    const kinds = new Set([...choice.to].filter((k): k is SnapKind => k !== 'grid'));
    const hit = snap && kinds.size && this.pointed ? snap.target(this.rawPx, kinds) : null;
    if (snap && hit) {
      const from = snap.source(hit.at, this.travel(false));
      return { by: ontoLock(from, hit.at, this.lockNow), on: { hit, from } };
    }
    return { by: this.travel(choice.to.has('grid')), on: null };
  }

  /**
   * The pointer's travel as a move. `step`: snapped to the snap step along each of the lock's frame's axes (one for an axis,
   * two for a plane), or a free move's world components.
   */
  private travel(step: boolean): api.Vec3 {
    const lock = this.lockNow;
    const f = frameOf(lock);
    const s = this.s;
    // The pointer's travel in feet across the screen at the pivot's depth: right and up.
    const dx = (this.px[0] - s.startPx[0]) * s.ftPerPx;
    const dy = -(this.px[1] - s.startPx[1]) * s.ftPerPx; // screen y runs down
    const snap = (v: number): number => (step ? snapTo(v, s.snapFt) : v);
    if (lock.kind === 'axis') return scaled(f[lock.axis], snap(this.axisTravel(f[lock.axis], dx, dy)));
    if (lock.kind === 'plane') {
      const d = this.onPlane(f, lock.normal, dx, dy);
      if (!step) return d;
      const [a, b] = planeAxes(lock.normal);
      return plus(scaled(f[a], snap(dot(d, f[a]))), scaled(f[b], snap(dot(d, f[b]))));
    }
    const d = plus(scaled(s.viewRight, dx), scaled(s.viewUp, dy));
    return step ? (d.map(snap) as unknown as api.Vec3) : d;
  }

  /**
   * The travel in feet along `axis` that keeps the part under the pointer as Blender does: the pointer's travel along the axis as
   * drawn on screen, over the axis's drawn length per foot. An axis that faces the viewer moves by the pointer's
   * vertical travel instead, up being the axis's positive way.
   */
  private axisTravel(axis: api.Vec3, dx: number, dy: number): number {
    const sx = dot(axis, this.s.viewRight);
    const sy = dot(axis, this.s.viewUp);
    const drawn2 = sx * sx + sy * sy;
    return drawn2 < FACING * FACING ? dy : (dx * sx + dy * sy) / drawn2;
  }

  /**
   * A move in the plane through the pivot square to frame `f`'s axis `k`, as Blender does: where the pointer's line of
   * sight meets the plane. A plane seen edge-on can't be met that way, so only the travel along the plane's line on
   * screen counts and the travel across it is dropped. The result is built from the plane's two axes alone, so its
   * travel along the normal is 0 (exactly 0 on a world axis, as Global's).
   */
  private onPlane(f: Frame, k: 0 | 1 | 2, dx: number, dy: number): api.Vec3 {
    const s = this.s;
    const normal = f[k];
    const d = plus(scaled(s.viewRight, dx), scaled(s.viewUp, dy)); // the pointer on the view plane through the pivot
    const facing = dot(normal, s.viewToward);
    const moved =
      Math.abs(facing) >= FACING
        ? plus(d, scaled(s.viewToward, -dot(normal, d) / facing))
        : plus(d, scaled(normal, -dot(normal, d)));
    if (f === GLOBAL_FRAME) return moved.map((v, i) => (i === k ? 0 : v)) as unknown as api.Vec3;
    const [a, b] = planeAxes(k);
    return plus(scaled(f[a], dot(moved, f[a])), scaled(f[b], dot(moved, f[b])));
  }

  // --- rotate ---

  /** The axis of the turn: the locked axis, a locked plane's normal, or the view axis pointing into the screen. */
  private rotationAxis(): api.Vec3 {
    const lock = this.lockNow;
    if (lock.kind === 'free') return scaled(this.s.viewToward, -1);
    return frameOf(lock)[lockAxis(lock)];
  }

  /** The angle in degrees, right-handed about rotationAxis(). */
  private angle(): number {
    if (this.text !== '') return NUMBER.test(this.text) ? Number(this.text) : 0;
    // The part follows the pointer: an anticlockwise sweep on screen is a positive turn about an axis toward the viewer.
    const facing = dot(this.rotationAxis(), this.s.viewToward) < 0 ? -1 : 1;
    const deg = noNegZero(this.sweptDeg * facing);
    if (this.s.turns) return noNegZero(this.s.turns(deg, this.rotationAxis(), this.ctrl));
    return this.ctrl ? noNegZero(Math.round(deg / ROTATE_STEP) * ROTATE_STEP) : deg;
  }

  private rotationAbout(): api.Mat4 {
    const deg = this.angle();
    return deg === 0 ? api.identity() : api.rotation(this.rotationAxis(), deg);
  }

  /** The pointer's angle about the pivot on screen, anticlockwise from the right; null on the pivot itself. */
  private screenAngle(px: readonly [number, number]): number | null {
    const x = px[0] - this.s.pivotPx[0];
    const y = -(px[1] - this.s.pivotPx[1]);
    return x === 0 && y === 0 ? null : (Math.atan2(y, x) * 180) / Math.PI;
  }

  // --- scale ---

  /**
   * The factor: typed; from a handle kept to an axis, 1 plus the travel along it over the arrow's length; otherwise
   * the pointer's distance from the pivot over its distance at the start (no less than scaleFloorPx).
   */
  private factor(): number {
    if (this.text !== '') return NUMBER.test(this.text) ? Number(this.text) : 1; // a lone "-" or "." is no change yet
    const s = this.s;
    let f: number;
    if (s.scaleRefFt !== undefined && s.scaleRefFt > 0 && this.lockNow.kind === 'axis') {
      const dx = (this.px[0] - s.startPx[0]) * s.ftPerPx;
      const dy = -(this.px[1] - s.startPx[1]) * s.ftPerPx;
      f = 1 + this.axisTravel(frameOf(this.lockNow)[this.lockNow.axis], dx, dy) / s.scaleRefFt;
    } else {
      const pressed = Math.hypot(s.startPx[0] - s.pivotPx[0], s.startPx[1] - s.pivotPx[1]);
      const to = Math.hypot(this.px[0] - s.pivotPx[0], this.px[1] - s.pivotPx[1]);
      // Past the floor (or with none) this is to / pressed; inside it, the travel out from the press over the floor.
      const from = Math.max(pressed, s.scaleFloorPx ?? 0);
      f = from === 0 ? 1 : (from + to - pressed) / from;
    }
    return this.ctrl ? Math.round(f * SCALE_STEPS_PER_UNIT) / SCALE_STEPS_PER_UNIT : f;
  }

  /** The factor along each of the lock's frame's axes. */
  private scaleFactors(): api.Vec3 {
    const f = this.factor();
    const lock = this.lockNow;
    if (this.s.even) return [f, f, f];
    if (lock.kind === 'axis') return [0, 1, 2].map((i) => (i === lock.axis ? f : 1)) as unknown as api.Vec3;
    if (lock.kind === 'plane') return [0, 1, 2].map((i) => (i === lock.normal ? 1 : f)) as unknown as api.Vec3;
    return [f, f, f];
  }

  /** The resize: the factors along the world's axes, or along a turned frame's, R·S·Rᵀ (R's columns the frame's axes). */
  private scaleMatrix(): api.Mat4 {
    const k = this.scaleFactors();
    const f = frameOf(this.lockNow);
    if (f === GLOBAL_FRAME || this.s.even || this.lockNow.kind === 'free') return api.scaling(k);
    const m = api.identity().slice();
    for (let i = 0; i < 3; i++) {
      for (let j = 0; j < 3; j++) m[4 * i + j] = f[0][i]! * k[0] * f[0][j]! + f[1][i]! * k[1] * f[1][j]! + f[2][i]! * k[2] * f[2][j]!;
    }
    return m;
  }
}

/** The lock's frame: its own, or Global. */
function frameOf(lock: Lock): Frame {
  return (lock.kind !== 'free' && lock.frame) || GLOBAL_FRAME;
}

/** The lock's orientation: its own, or Global. */
function orientationOf(lock: Lock): OrientationKind {
  return (lock.kind !== 'free' && lock.orientation) || 'global';
}

/** `l` in orientation `o`: Global leaves the frame off, so a Global lock reads as it always has. */
function inFrame(l: Exclude<Lock, { kind: 'free' }>, o: { kind: OrientationKind; frame: Frame }): Lock {
  const bare: Lock = l.kind === 'axis' ? { kind: 'axis', axis: l.axis } : { kind: 'plane', normal: l.normal };
  return o.kind === 'global' ? bare : { ...bare, frame: o.frame, orientation: o.kind };
}

function sameLock(a: Lock, b: Lock): boolean {
  if (a.kind === 'axis' && b.kind === 'axis') return a.axis === b.axis;
  if (a.kind === 'plane' && b.kind === 'plane') return a.normal === b.normal;
  return false;
}

/** The axis a locked turn goes about: the axis, or the plane's normal (as Blender turns with a plane lock). */
function lockAxis(lock: Exclude<Lock, { kind: 'free' }>): 0 | 1 | 2 {
  return lock.kind === 'axis' ? lock.axis : lock.normal;
}

/** The lines a lock draws: none when free; its axis for an axis lock; the other two for a plane lock; each a unit direction in world space, in the lock's frame. */
export function lockLines(lock: Lock): { axis: 0 | 1 | 2; dir: api.Vec3 }[] {
  if (lock.kind === 'free') return [];
  const f = frameOf(lock);
  const axes = lock.kind === 'axis' ? [lock.axis] : planeAxes(lock.normal);
  return axes.map((axis) => ({ axis, dir: f[axis] }));
}

/**
 * How far a move goes that would carry `from` to `to`, held to `lock`: along its axis, or in its plane, so the source comes level
 * with the target and doesn't leave the lock. The whole way when it is free.
 */
export function ontoLock(from: api.Vec3, to: api.Vec3, lock: Lock): api.Vec3 {
  const way: api.Vec3 = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
  if (lock.kind === 'free') return way;
  return lockLines(lock).reduce<api.Vec3>((sum, { dir }) => plus(sum, scaled(dir, dot(way, dir))), [0, 0, 0]);
}

/** The two axes of the plane square to `normal`, in order. */
function planeAxes(normal: 0 | 1 | 2): [0 | 1 | 2, 0 | 1 | 2] {
  return normal === 0 ? [1, 2] : normal === 1 ? [0, 2] : [0, 1];
}

/**
 * The edits a confirmed session makes: one transformParts of every part, or for a turn or resize with `each`
 * (Individual Origins) one per pivot, together.
 */
export function transformEdits(s: TransformSession, each: ReadonlyMap<number, api.Vec3> | null = s.each): api.Edit[] {
  if (s.piece) return [api.moveTurretPiece(s.piece.id, s.piece.piece, s.matrix())];
  // A move is the same about any pivot, so it is one edit, which core sees whole: an Old Plan's ship goes along only when every part does.
  if (!each || s.mode === 'move') return [api.transformParts(s.ids, s.matrix())];
  return together(byPivot(s.ids, each, s.pivot).map(([at, ids]) => api.transformParts(ids, s.matrixAbout(at))));
}

/**
 * Moves of different parts as one edit. In a plain list each is on its own: a plate picked with its hull would go with the hull's move and then make
 * its own as well.
 */
export function together(moves: api.Edit[]): api.Edit[] {
  return moves.length > 1 ? [api.withLinked([], moves)] : moves;
}

/**
 * Parts `ids` by the pivot each goes about, `other` for one without. Those that go with one part have that part's very pivot, and are in one
 * edit with it: core takes what lies on a part along with it, but for what the same edit names.
 */
export function byPivot(ids: readonly number[], each: ReadonlyMap<number, api.Vec3>, other: api.Vec3): [api.Vec3, number[]][] {
  const out = new Map<api.Vec3, number[]>();
  for (const id of ids) {
    const at = each.get(id) ?? other;
    const had = out.get(at);
    if (had) had.push(id);
    else out.set(at, [id]);
  }
  return [...out];
}

/**
 * Hands the session's change to core as one undo step named by the session's label (with `each`, one transformParts per
 * part, each about its own pivot, together in one edit). A change that moves nothing makes no edit and gives null. A refusal
 * (a scale of 0, say) rejects with core's error, changing nothing.
 */
export async function commitTransform(host: DocumentHost, s: TransformSession, each?: ReadonlyMap<number, api.Vec3>): Promise<api.ChangeEvent | null> {
  if (s.isIdentity()) return null;
  return host.edit(s.label(), transformEdits(s, each ?? s.each));
}
