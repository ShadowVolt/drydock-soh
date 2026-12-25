// SPDX-License-Identifier: MIT
// The selected reference picture, kept apart from the part selection, as Blender keeps an image empty an object of its
// own: picking a picture clears the parts and picking a part clears the picture. What a move does to a picture is
// core's (transformReference); this file only decides when there is a step at all.
import * as api from '@drydock-soh/core/api';
import type { DocumentHost } from '../document';
import type { Selection } from '../view/picking';
import type { SessionSubject } from '../view/session-subject';
import { aboutPivot } from '../view/transform';
import { bareMessage } from '../workspaces';

/** The selected reference plane, apart from the part Selection: picking a plane clears the parts, picking a part clears the plane. */
export class ReferenceSelection {
  private now: string | null = null;
  private readonly listeners = new Set<() => void>();

  get id(): string | null {
    return this.now;
  }

  /** The selected plane becomes `id` (null: none); nobody is told when it already is. */
  set(id: string | null): void {
    if (id === this.now) return;
    this.now = id;
    for (const fn of [...this.listeners]) fn();
  }

  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
}

/** The two selections kept apart: a part picked clears the plane, a plane picked clears the parts. Returns what stops it. */
export function bindExclusive(parts: Selection, refs: ReferenceSelection): () => void {
  const offParts = parts.onChange(() => {
    if (parts.ids.length > 0) refs.set(null);
  });
  const offRefs = refs.onChange(() => {
    if (refs.id !== null) parts.set([]);
  });
  return () => {
    offParts();
    offRefs();
  };
}

/** The plane after a confirmed G/R/S or handle drag: transformReference about the plane's centre; null for a zero transform (no step). */
export function planeAfterTransform(p: api.ReferencePlane, m: api.Mat4): api.ReferencePlane | null {
  const id = api.identity();
  if (m.every((v, i) => v === id[i])) return null;
  return api.transformReference(p, m);
}

/** The plane with id `id` in the companion, or null. */
export function planeOf(c: api.Companion, id: string | null): api.ReferencePlane | null {
  return id === null ? null : (c.references.find((r) => r.id === id) ?? null);
}

const cross = (a: readonly number[], b: readonly number[]): api.Vec3 => [a[1]! * b[2]! - a[2]! * b[1]!, a[2]! * b[0]! - a[0]! * b[2]!, a[0]! * b[1]! - a[1]! * b[0]!];

/**
 * The plane turned about its centre so its right is `u` and its up `v` (unit and square to each other), as Align to
 * view turns it to the camera: the turn takes its old frame onto the new one, through transformReference, so a
 * locked plane is refused there and an axis view is kept only when the new frame is that view's. Null when it already
 * faces that way. A turn changes no size, so the width and height are kept exactly as they were.
 */
export function planeTurnedTo(p: api.ReferencePlane, u: api.Vec3, v: api.Vec3): api.ReferencePlane | null {
  const from = [p.u, p.v, cross(p.u, p.v)];
  const to = [u, v, cross(u, v)];
  const m = api.identity() as number[];
  for (let i = 0; i < 3; i++) for (let j = 0; j < 3; j++) m[i * 4 + j] = to.reduce((sum, c, k) => sum + c[i]! * from[k]![j]!, 0);
  const id = api.identity();
  if (m.every((x, i) => Math.abs(x - id[i]!) <= 1e-12)) {
    if (p.locked) api.transformReference(p, id); // refused, naming it
    return null;
  }
  const next = planeAfterTransform(p, aboutPivot(p.origin as api.Vec3, m as unknown as api.Mat4));
  return next && { ...next, origin: [...p.origin] as unknown as api.Vec3, widthFt: p.widthFt, heightFt: p.heightFt };
}

/** The plane put on axis view `view` (its frame, referenceFrame's), turned about its centre; null when it is on it. */
export function planeOnView(p: api.ReferencePlane, view: api.ReferenceView): api.ReferencePlane | null {
  const f = api.referenceFrame(view);
  const next = planeTurnedTo(p, f.u as api.Vec3, f.v as api.Vec3);
  return next && { ...next, view, u: f.u, v: f.v };
}

/**
 * A picture moved by `m` as one companion edit (planeAfterTransform, then setReference); a zero move makes none, and
 * core's refusal (a locked picture, a scale to nothing) goes to the status bar. Never rejects.
 */
export async function commitPlane(host: Pick<DocumentHost, 'companionEdit'>, p: api.ReferencePlane, m: api.Mat4, status: (text: string, kind?: 'problem') => void): Promise<void> {
  try {
    const next = planeAfterTransform(p, m);
    if (next) await host.companionEdit(api.setReference(next));
  } catch (err) {
    status(bareMessage(err instanceof Error ? err.message : String(err)), 'problem');
  }
}

/** A picture as what the view's G, R, S and handles work on: about its centre, evenly only. `draw`: the view's pictures and the strokes on them. */
export function planeSubject(host: DocumentHost, p: api.ReferencePlane, status: (text: string, kind?: 'problem') => void, draw: readonly { setPreview(id: string, m: api.Mat4 | null): void }[]): SessionSubject {
  return {
    pivot: p.origin as api.Vec3,
    frame: api.translation([0, 0, 0]),
    even: true,
    preview: (m) => draw.forEach((d) => d.setPreview(p.id, m)),
    commit: (m) => commitPlane(host, p, m, status).then(() => true),
  };
}
