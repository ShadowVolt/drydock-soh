// SPDX-License-Identifier: MIT
// G, R and S in the UV editor (Surface B Task 4): the 3D view's TransformSession run in the UV plane (U right, V up),
// so its modal keys work here too: X and Y keep the change to U or V, digits type the value, Ctrl snaps, Shift slows,
// Enter or a click confirms and Esc or a right click cancels (transformKeyRoute, the window's transform rows). The game's
// Texture Wrapper has the same keys, G, R, S, X, Y and Esc
// (OpenShoresMain@1c4a45c src/lib/designer/core/audesignertexturewrap.cpp:91-134), and moves only the picked corners
// of picked faces, the image fixed: AuScFaceList::TextureMove, TextureRotate and TextureStretch
// (OpenShoresMain@1c4a45c src/lib/math/auscface.cpp:5652-5700).
//
// While it runs nothing is edited: the editor previews each pointer move, and the release commits one transformUV on the
// picked corners. Live unwrap: when every corner dragged is pinned, a move previews an unwrap led by them (core's
// unwrap with `drag`, UVs only, pre-flight ruling R31) and the release commits that one unwrap.
//
// Prior art: Blender's UV editor transform (G, R, S with the same modal map) and Live Unwrap while dragging pins.
import * as api from '@drydock-soh/core/api';
import { drop } from '@drydock-soh/core-rs';
import type { Binding } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { transformKeyRoute } from '../workspaces';
import { TransformSession, type TransformMode } from '../view/transform';
import { noAnswer } from '../core-log';
import { pastStates } from '../past-states';

/** A UV change as transformUV takes it: one of offset, a turn in degrees (counter-clockwise, V up) or a scale, about `pivot`. */
export interface UvMove {
  readonly mode: TransformMode;
  readonly offset?: readonly [number, number];
  readonly rotateDeg?: number;
  /** A turn's proportions: the shown image's width over its height, left out for a square one. */
  readonly aspect?: number;
  readonly scale?: readonly [number, number];
  readonly pivot: readonly [number, number];
}

/** Ctrl's step for a move, in UV (a sixty-fourth of a tile). */
export const UV_SNAP = 1 / 64;

/** The session's change as a UV move: its row-major matrix read in the UV plane. */
export function uvMoveOf(s: TransformSession, pivot: readonly [number, number], aspect = 1): UvMove {
  const m = s.core();
  if (s.mode === 'move') return { mode: 'move', offset: [m[3]!, m[7]!], pivot };
  if (s.mode === 'rotate') return { mode: 'rotate', rotateDeg: (Math.atan2(m[4]!, m[0]!) * 180) / Math.PI, ...(aspect === 1 ? {} : { aspect }), pivot };
  return { mode: 'scale', scale: [m[0]!, m[5]!], pivot };
}

/** Whether a move changes nothing (no edit is made for it). */
export function isNoMove(t: UvMove): boolean {
  if (t.mode === 'move') return !t.offset || (t.offset[0] === 0 && t.offset[1] === 0);
  if (t.mode === 'rotate') return !t.rotateDeg;
  return !t.scale || (t.scale[0] === 1 && t.scale[1] === 1);
}

/** The status line while a move runs: what it does now, with the lock and the typed value. */
export function uvMoveLine(t: UvMove, s: TransformSession): string {
  const u = TEXT.surface.uv;
  const n = (x: number): string => (Math.abs(x) < 5e-7 ? '0' : x.toFixed(4).replace(/\.?0+$/, ''));
  const line = t.mode === 'move' ? u.move(n(t.offset![0]), n(t.offset![1])) : t.mode === 'rotate' ? u.rotate(n(t.rotateDeg!)) : u.scale(n(t.scale![0]), n(t.scale![1]));
  const lock = s.lock;
  const along = lock.kind === 'axis' && lock.axis < 2 ? ` ${lock.axis === 0 ? u.along.u : u.along.v}` : '';
  return `${line}${along}${s.typed ? ` (${u.typed(s.typed)})` : ''}`;
}

export interface UvTransformDeps {
  mode: TransformMode;
  /** The pivot (the picked corners' middle) and where the pointer and the pivot are on screen. */
  pivot: readonly [number, number];
  pivotPx: readonly [number, number];
  startPx: readonly [number, number];
  /** UV per screen px, up; across it is that over `aspect`. */
  uvPerPx: number;
  /** The shown image's width over its height: 1 when left out. */
  aspect?: number;
  keymap(): readonly Binding[];
  /** The change now, to draw (null puts the UVs back). */
  preview(t: UvMove | null): void;
  /** The release: one edit for the change. */
  commit(t: UvMove): Promise<void>;
  /** Shows the status line. */
  status(text: string): void;
  /** Told when the run ends, confirmed or not. */
  ended(): void;
}

/** One G, R or S in the editor, from its key to its confirm or cancel. */
export class UvTransformRun {
  readonly session: TransformSession;
  private done = false;
  /** The pointer's last place, for Ctrl's snap pressed with no pointer move. */
  private last: readonly [number, number];

  constructor(private readonly d: UvTransformDeps) {
    this.last = d.startPx;
    this.session = new TransformSession({
      mode: d.mode,
      ids: [],
      pivot: [d.pivot[0], d.pivot[1], 0],
      viewRight: [1, 0, 0],
      viewUp: [0, 1, 0],
      viewToward: [0, 0, 1],
      ftPerPx: d.uvPerPx,
      pivotPx: this.sessionPx(d.pivotPx),
      startPx: this.sessionPx(d.startPx),
      // Typed values are UV units: read as plain numbers (feet parse a bare number as itself).
      units: 'ft',
      snapFt: UV_SNAP,
    });
    this.show();
  }

  /** The change now. */
  move(): UvMove {
    return uvMoveOf(this.session, this.d.pivot, this.d.aspect);
  }

  /** The pointer moved (CSS px on the canvas). */
  pointer(px: readonly [number, number], mods: { ctrl: boolean; shift: boolean }): void {
    if (this.done) return;
    this.last = px;
    this.session.pointer(this.sessionPx(px), mods);
    this.show();
  }

  /** A key while it runs: every key is the run's (the modal map), as in the 3D view. True always. */
  key(e: { code: string; ctrlKey: boolean; shiftKey: boolean; altKey: boolean; metaKey: boolean; preventDefault?(): void }): boolean {
    if (this.done) return false;
    e.preventDefault?.();
    const route = transformKeyRoute({ code: e.code, ctrl: e.ctrlKey, shift: e.shiftKey, alt: e.altKey, meta: e.metaKey }, this.session, this.d.keymap());
    if (route === 'confirm') void this.confirm();
    else if (route === 'cancel') this.cancel();
    else if (route === 'snap') this.session.pointer(this.sessionPx(this.last), { ctrl: true, shift: e.shiftKey });
    if (route === 'session' || route === 'snap') this.show();
    return true;
  }

  /**
   * A pointer place as the session takes it. The session has one scale both ways: a move's px across are stretched to up's
   * UV per px, so its travel, its snapping and its typed values come out in UV on either axis. A turn and a resize go by
   * the pointer's place round the pivot on screen, where the image shows in its true shape.
   */
  private sessionPx(px: readonly [number, number]): readonly [number, number] {
    return this.d.mode === 'move' ? [px[0] / (this.d.aspect ?? 1), px[1]] : px;
  }

  private show(): void {
    const t = this.move();
    this.d.preview(t);
    this.d.status(uvMoveLine(t, this.session));
  }

  /** Confirms: one edit (none for a change of nothing). */
  async confirm(): Promise<void> {
    if (this.done) return;
    this.done = true;
    const t = this.move();
    this.d.ended();
    if (isNoMove(t)) {
      this.d.preview(null);
      return;
    }
    try {
      await this.d.commit(t);
    } finally {
      this.d.preview(null);
    }
  }

  /** Cancels: the UVs back as they were, no edit. */
  cancel(): void {
    if (this.done) return;
    this.done = true;
    this.d.preview(null);
    this.d.status('');
    this.d.ended();
  }

  get running(): boolean {
    return !this.done;
  }
}

/** The transformUV a move commits on `corners` of the faces `sel`, on `layer`: the image fixed (Q3), every state with `allStates`. */
export function transformEdit(sel: readonly api.UvSelection[], corners: readonly api.UvCornerRef[], t: UvMove, layer: api.UvLayer, allStates: boolean): api.Edit {
  return api.transformUV(sel, {
    ...(t.offset ? { offset: [t.offset[0], t.offset[1]] } : {}),
    ...(t.rotateDeg !== undefined ? { rotateDeg: t.rotateDeg } : {}),
    ...(t.aspect !== undefined ? { aspect: t.aspect } : {}),
    ...(t.scale ? { scale: [t.scale[0], t.scale[1]] } : {}),
    target: { corners: [...corners] },
    pivot: [t.pivot[0], t.pivot[1]],
    layer,
    keepLook: false,
    ...(allStates ? { allStates: true } : {}),
  });
}

/** Live unwrap's edit: the conformal unwrap of `sel` led by the dragged `corners` (some pinned) moved, turned or scaled as `t` says. */
export function liveUnwrapEdit(sel: readonly api.UvSelection[], corners: readonly api.UvCornerRef[], t: UvMove, layer: api.UvLayer, o: { allStates?: boolean; keepLook?: boolean; sources?: api.SurfaceSources } = {}): api.Edit {
  return api.unwrap(sel, {
    method: 'conformal',
    layer,
    drag: {
      corners: [...corners],
      ...(t.offset ? { offset: [t.offset[0], t.offset[1]] } : {}),
      ...(t.rotateDeg !== undefined ? { rotateDeg: t.rotateDeg } : {}),
      ...(t.aspect !== undefined ? { aspect: t.aspect } : {}),
      ...(t.scale ? { scale: [t.scale[0], t.scale[1]] } : {}),
      pivot: [t.pivot[0], t.pivot[1]],
    },
    ...(o.allStates ? { allStates: true } : {}),
    ...(o.keepLook !== undefined ? { keepLook: o.keepLook } : {}),
    ...(o.sources ? { sources: o.sources } : {}),
  });
}

/**
 * An edit run on the page as core runs it, with the companion (a picture's edge, pins): the design after it and core's
 * notes, nothing changed. The editor's previews: one per pointer move, never an edit.
 */
export function previewEdit(d: api.Design, c: api.Companion, e: api.Edit | readonly api.Edit[], label = 'Preview'): { design: api.Design; notes: readonly string[] } | { refused: string } {
  pastStates.look();
  try {
    const cmd = Array.isArray(e) ? (e.length === 1 ? api.commandOf(e[0]!) : api.commandOfEdits(e, label)) : api.commandOf(e as api.Edit);
    const r = cmd.run(d as never, c as never) as { design: api.Design; change: api.ChangeEvent };
    return { design: r.design, notes: (r.change as { notes?: readonly string[] }).notes ?? [] };
  } catch (err) {
    if (!(err instanceof Error) || err.name !== 'SohError') noAnswer('a preview', err);
    return { refused: err instanceof Error ? err.message : String(err) };
  }
}

/**
 * Lets go of design `d`, which previewEdit made, once everything that shows it has read it. Never the design shown,
 * which an edit that changes nothing gives back.
 */
export function letGo(d: api.Design, shown: api.Design): void {
  if (d !== shown) drop(d);
}
