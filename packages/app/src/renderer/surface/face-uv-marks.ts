// SPDX-License-Identifier: MIT
// What the picked faces are marked with for the next unwrap or pack: Detail, and texels of their own. The design keeps both by
// the places of a face's corners (core's surface_uv), so the picked faces are asked for theirs and held against the lists.
import * as api from '@drydock-soh/core/api';

export type DetailWeight = 'high' | 'normal' | 'low';

export interface FaceUvMarks {
  readonly detail: DetailWeight | 'mixed';
  /** Whether they keep texels of their own. */
  readonly own: boolean | 'mixed';
}

/** A face by its mesh and the places of its corners. */
export interface Mark {
  readonly part: number;
  readonly state?: number | undefined;
  readonly at: readonly (readonly number[])[];
}

/** One name for a face however its corners are listed: its mesh, and each place once, in order. */
export const markKey = (m: Mark): string => `${m.part}/${m.state ?? ''}/${[...new Set(m.at.map((p) => p.map((x) => (Math.round(x * 1e4) / 1e4 || 0).toString()).join(',')))].sort().join('|')}`;

/** The marks of the faces `picked` names, from the design's two lists. */
export function marksIn(lists: { readonly detail?: readonly (Mark & { readonly weight: 'high' | 'low' })[] | undefined; readonly ownTexels?: readonly Mark[] | undefined }, picked: () => readonly Mark[]): FaceUvMarks {
  if (!lists.detail?.length && !lists.ownTexels?.length) return { detail: 'normal', own: false };
  const weight = new Map<string, DetailWeight>();
  // The first mark of a face counts, as in core.
  for (const x of lists.detail ?? []) if (!weight.has(markKey(x))) weight.set(markKey(x), x.weight);
  const own = new Set((lists.ownTexels ?? []).map(markKey));
  const keys = picked().map(markKey);
  const weights = new Set(keys.map((k) => weight.get(k) ?? 'normal')), owns = new Set(keys.map((k) => own.has(k)));
  return { detail: weights.size > 1 ? 'mixed' : ([...weights][0] ?? 'normal'), own: owns.size > 1 ? 'mixed' : ([...owns][0] ?? false) };
}

/** What the faces `faces` are marked with now. */
export function faceUvMarks(d: api.Design, c: api.Companion, faces: readonly api.UvSelection[]): FaceUvMarks {
  return marksIn(c.surface ?? {}, () => api.faceMarks(d, faces));
}
