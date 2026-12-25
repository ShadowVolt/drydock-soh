// SPDX-License-Identifier: MIT
// Folding gear in the view, and the view's side of the gear panel (model/gear-panel.ts, its GearView). The selected
// gear's moves are marked on it (gear-marks.ts), at the time the view shows. While the panel is open on it, the dots at
// the arcs' and arrows' ends are dragged, a click on a piece takes it in hand, and pickHinge takes the next click for a
// hinge line. A drag turns the pieces live: core's gearPose gives a matrix for each, the landed faces are placed by them
// in the scene's own buffers, and no mesh is made until the panel takes the release.
//
// The gear shown is the one the page's state preview holds (door-preview.ts), so the marks follow its rules for the
// selection, edit mode and the tab, and its slider and Play. Gear with pieces out isn't drawn at all (part-flags.ts),
// so it gets no marks.
//
// Prior art: Blender's gizmos (drag, and the value follows), Onshape's mates picked on an edge or a round face.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { dragAlong } from '../model/loft-handles';
import { formatLength } from '../units';
import type { WorkspaceContext } from '../workspaces';
import { angleNear, edgeElements, hingeAt, Outlines, slideAt, snapAngle, triangleHit } from './axis-drag';
import { applyTo, AxisMarks, handleNear, type AxisHandle } from './axis-marks';
import { motionStateOf, stateDrawing, type DoorPreview } from './door-preview';
import { fromRows, pieceMatrix, piecePoints, type Move } from './gear-drag';
import { gearAxes, moveOf, type GearShape } from './gear-marks';
import { hitsAt } from './picking';
import { placedRuns, runOfFace, type StateDrawing } from './ship-scene';

type Px = readonly [number, number];
type Mods = { ctrl: boolean; shift: boolean };

/** What the panel takes back from the view: with none, the marks show and nothing is dragged. */
export interface GearTaken {
  /** A click in the view on a piece that isn't in hand. */
  pick(piece: number): void;
  /** A dot let go: move `index` of piece `piece` is now this. The panel makes it its step (setGearMotion). */
  moved(piece: number, index: number, move: api.GearMove): void;
}

/** The record of gear `id` and its landed faces, read once for each design. */
interface Held {
  readonly design: api.Design;
  readonly companion: api.Companion;
  readonly id: number;
  readonly pieces: readonly api.FoldingPiece[];
  readonly starts: readonly number[];
  readonly landed: StateDrawing;
  readonly points: readonly (readonly api.Vec3[])[];
}

interface Drag {
  readonly handle: AxisHandle;
  readonly piece: number;
  readonly index: number;
  /** The move as the drag found it. */
  readonly move: Move;
  readonly held: Held;
  /** The time the piece is shown at: the move just done. */
  readonly at: number;
  /** A hinge: the angle under the pointer. A slide: the length. Neither snapped. */
  value: number;
  last: Px;
  next: Move;
}

export class GearInView {
  private readonly marks: AxisMarks;
  /** The gear and the piece the panel has in hand, null while there is no panel. */
  private panel: { id: number; piece: number | null; taken: GearTaken | null } | null = null;
  private held: Held | null = null;
  private drag: Drag | null = null;
  private hot: string | null = null;
  /** The time the panel's drag shows (pose), null to follow the preview. */
  private posed: number | null = null;
  private picking: { outlines: Outlines; id: number; design: api.Design; done: (hinge: api.GearHinge | null) => void } | null = null;
  private waiting = false;
  private offKey: (() => void) | null = null;

  constructor(
    private readonly ctx: WorkspaceContext,
    private readonly preview: DoorPreview,
  ) {
    this.marks = new AxisMarks(ctx.view.scene, () => {
      ctx.view.viewport.invalidate();
      // Read by the smoke test: what is marked.
      ctx.view.element.dataset.gearMarks = JSON.stringify(this.marks.group.children.map((c) => c.name));
    });
    preview.onState(() => {
      this.posed = null;
      this.redraw();
    });
  }

  /** Gear `id` is in the panel with piece `piece` in hand, or none. */
  show(id: number, piece: number | null, taken: GearTaken | null = null): void {
    this.panel = { id, piece, taken };
    this.arm();
    this.redraw();
  }

  /** The panel closed, or has no gear to work on. */
  clear(): void {
    this.cancelPick();
    if (this.drag) this.end(false);
    if (this.panel && this.posed !== null) this.preview.place(this.panel.id, null);
    this.posed = null;
    this.panel = null;
    this.hot = null;
    this.arm();
    this.redraw();
  }

  /**
   * The pieces where `spec` would have them at time `at` (0 landed, 1 flying), with no mesh made: while the panel drags
   * a move's times. A null `spec` puts them back.
   */
  pose(at: number, spec: api.GearSpec | null): void {
    const h = this.read();
    if (!h) return;
    this.posed = spec ? at : null;
    if (spec) return this.placePieces(h, at, spec);
    this.preview.place(h.id, null);
    this.redraw();
  }

  /**
   * The next click in the view names a hinge line on the panel's gear as it stands landed: an edge, or the middle of a
   * round end, for whichever piece asks. `done` gets it, or null when Esc or the answer called it off; a click that
   * names nothing says so and waits on.
   */
  pickHinge(_piece: number, done: (hinge: api.GearHinge | null) => void): () => void {
    this.cancelPick();
    const { design } = this.ctx.session.host;
    const id = this.panel?.id;
    const landed = id === undefined ? null : stateDrawing(design, id, 0);
    if (id === undefined || !landed) {
      done(null);
      return () => undefined;
    }
    this.picking = { outlines: new Outlines(landed), id, design, done };
    this.preview.place(id, landed);
    this.arm();
    const key = (e: KeyboardEvent): void => {
      if (e.key !== 'Escape') return;
      e.preventDefault();
      e.stopPropagation();
      this.cancelPick();
    };
    window.addEventListener('keydown', key, true);
    this.offKey = () => window.removeEventListener('keydown', key, true);
    this.redraw();
    return () => this.cancelPick();
  }

  private cancelPick(): void {
    const p = this.picking;
    if (!p) return;
    this.endPick();
    p.done(null);
  }

  private endPick(): void {
    const p = this.picking;
    if (!p) return;
    this.picking = null;
    this.offKey?.();
    this.offKey = null;
    this.marks.offer(null);
    this.preview.place(p.id, null);
    this.arm();
    this.redraw();
  }

  /** Takes the view's left press and pointer while a panel that takes drags is open or a pick waits, and gives them back. */
  private arm(): void {
    const want = this.picking !== null || (this.panel?.taken ?? null) !== null;
    if (want === this.waiting) return;
    this.waiting = want;
    this.ctx.view.toolPointer.wait(want ? this.wait() : null);
  }

  private readonly project = (p: api.Vec3): [number, number] => this.ctx.view.viewport.project(p);

  /** What the view's left press and pointer are asked (ToolPointer). */
  private wait(): NonNullable<Parameters<WorkspaceContext['view']['toolPointer']['wait']>[0]> {
    return {
      hover: (px) => this.hover(px),
      left: () => this.hover(null),
      click: (px) => this.click(px),
      drag: {
        takes: (px) => !this.picking && this.handleAt(px) !== null,
        first: (px) => !this.picking && this.handleAt(px) !== null,
        move: (a, b, mods) => this.move(a, b, mods),
        end: (keep) => this.end(keep),
      },
    };
  }

  private handleAt(px: Px): AxisHandle | null {
    return this.panel?.taken && this.panel.id === this.held?.id ? handleNear(this.marks.handles, this.project, px) : null;
  }

  private hover(px: Px | null): void {
    if (this.picking) {
      this.marks.offer(px && this.picking.outlines.at(this.ctx.view.viewport.ray(px), this.project, px));
      return;
    }
    const hot = (px && this.handleAt(px)?.id) ?? null;
    if (hot === this.hot) return;
    this.hot = hot;
    this.redraw();
  }

  private click(px: Px): boolean {
    const ray = this.ctx.view.viewport.ray(px);
    const p = this.picking;
    if (p) {
      const edges = p.outlines.at(ray, this.project, px);
      let hinge: api.GearHinge | null = null;
      try {
        hinge = edges && api.gearHinge(p.design, p.id, edgeElements(edges));
      } catch (err) {
        this.ctx.status(err instanceof Error ? err.message : String(err), 'problem');
        return true;
      }
      if (!hinge) {
        this.ctx.status(TEXT.gearView.noHinge, 'problem');
        return true;
      }
      this.endPick();
      p.done(hinge);
      return true;
    }
    const panel = this.panel;
    const h = this.read();
    if (!panel?.taken || !h || panel.id !== h.id) return false;
    if (this.handleAt(px)) return true;
    // A part in front of the gear takes its own click.
    const front = hitsAt(this.ctx.view.scene, ray)[0];
    if (front !== undefined && front !== h.id) return false;
    const shown = this.posed ?? this.shownTime();
    const drawing = shown === 0 ? h.landed : this.placedAt(h, shown);
    const tri = triangleHit(drawing.position, ray);
    if (tri === null) return false;
    const piece = h.pieces[runOfFace(h.starts, drawing.drawnToFace[tri]!)]!;
    if (piece.key === panel.piece) return false;
    panel.taken.pick(piece.key);
    return true;
  }

  private move(a: Px, b: Px, mods: Mods): void {
    let drag = this.drag;
    if (!drag) {
      const handle = this.handleAt(a);
      const h = this.read();
      if (!handle || !h) return;
      const { piece, index } = moveOf(handle.id);
      const move = h.pieces.find((p) => p.key === piece)?.moves[index];
      if (!move) return;
      const value = move.kind === 'hinge' ? move.angleDeg : Math.hypot(...move.by);
      drag = this.drag = { handle, piece, index, move, held: h, at: move.go[1], value, last: a, next: move };
    }
    const { handle, piece, index, move, held } = drag;
    if (move.kind === 'hinge') {
      // The circle is the one the drag began on: its angle 0 and its turn stay put under the pointer.
      drag.value = angleNear(handle.circle!, this.project, b, drag.value);
      const deg = snapAngle(drag.value, mods);
      drag.next = hingeAt(move, deg);
      this.ctx.status(TEXT.gearView.dragHinge(String(Math.round(Math.abs(deg) * 10) / 10)));
    } else {
      const ft = dragAlong(this.project, handle.at, handle.along!, drag.last, b, mods.shift);
      drag.last = b;
      if (ft === null) return;
      drag.value += ft;
      const grid = this.ctx.gridSnap().gridFt;
      const length = mods.ctrl ? Math.round(drag.value / grid) * grid : drag.value;
      drag.next = slideAt(move, length);
      this.ctx.status(TEXT.gearView.dragSlide(formatLength(Math.abs(length), this.ctx.units())));
    }
    const next = drag.next;
    const moves = held.pieces.find((p) => p.key === piece)!.moves.map((m, i) => (i === index ? next : m));
    this.placePieces(held, drag.at, { pieces: [{ piece, moves }] });
  }

  private end(keep: boolean): void {
    const drag = this.drag;
    if (!drag) return;
    this.drag = null;
    this.ctx.status('');
    this.preview.place(drag.held.id, null);
    if (keep && JSON.stringify(drag.move) !== JSON.stringify(drag.next)) this.panel?.taken?.moved(drag.piece, drag.index, drag.next);
    this.redraw();
  }

  /** Draws the pieces and their marks as `spec` would have them at time `at`. A refusal is said, and nothing moves. */
  private placePieces(h: Held, at: number, spec: api.GearSpec): void {
    let pose: api.GearPose;
    try {
      pose = api.gearPose(h.design, h.companion, h.id, at, spec);
    } catch (err) {
      this.ctx.status(err instanceof Error ? err.message : String(err), 'problem');
      return;
    }
    this.preview.place(h.id, placedRuns(h.landed, pose.starts, pose.matrices));
    const pieces = h.pieces.map((p) => ({ ...p, moves: spec.pieces?.find((s) => s.piece === p.key)?.moves ?? p.moves }));
    // A piece modeled flying has its landed faces turned once by the new value: its marks go by those.
    const points = h.points.map((list, i) => {
      const turn = pieceMatrix(pieces, pieces[i]!.key, at).invert().multiply(fromRows(pose.matrices[i]!));
      return list.map((p) => applyTo(turn, p));
    });
    this.marks.show(gearAxes({ pieces, points, at }, this.hand(h.id)));
  }

  /** The piece in hand on gear `id`, or null. */
  private hand(id: number): number | null {
    return this.panel?.id === id ? this.panel.piece : null;
  }

  private placedAt(h: Held, at: number): StateDrawing {
    const pose = api.gearPose(h.design, h.companion, h.id, at);
    return placedRuns(h.landed, pose.starts, pose.matrices);
  }

  /** The gear the preview holds, with its record and nothing out; null for none. */
  private read(): Held | null {
    const id = this.preview.kind === 'gear' ? this.preview.id : null;
    const { design, companion } = this.ctx.session.host;
    const record = id === null ? undefined : companion.folding?.[String(id)];
    if (id === null || !record || record.out?.some((o) => 'piece' in o)) return (this.held = null);
    if (this.held?.design === design && this.held.companion === companion && this.held.id === id) return this.held;
    const landed = stateDrawing(design, id, 0);
    if (!landed) return (this.held = null);
    const starts = record.pieces.map((_, i) => record.pieces.slice(0, i).reduce((n, p) => n + p.faces, 0));
    return (this.held = { design, companion, id, pieces: record.pieces, starts, landed, points: piecePoints(landed, starts) });
  }

  /** The time of the stored state the view draws. */
  private shownTime(): number {
    return motionStateOf(this.preview.frame ?? this.preview.storedState ?? 0, 'gear') / 10;
  }

  private redraw(): void {
    if (this.drag) return;
    const h = this.read();
    const shape: GearShape | null = h && { pieces: h.pieces, points: h.points, at: this.picking ? 0 : (this.posed ?? this.shownTime()) };
    this.marks.show(shape ? gearAxes(shape, this.hand(h!.id)) : [], this.hot);
  }
}
