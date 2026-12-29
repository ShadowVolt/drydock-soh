// SPDX-License-Identifier: MIT
// Join Faces and Join Flat Faces by hand: the edits each makes, and Join Flat Faces of the parts selected in object mode. Which
// faces can be one is core's (build/hull/join_faces.rs); a join changes no shape, so live symmetry rebuilds nothing, and linked
// copies take it as core's handEdits says.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import { commitEditsOrReport } from '../workspaces';
import { partCapabilities } from '../view/part-capabilities';
import { rowOf } from '../view/part-rows';

type Live = api.Companion['symmetry'];
type Links = api.Companion['links'];

/** Join Faces on the faces `elements` names of part `part`. */
export function joinFacesEdits(part: number, elements: api.MeshElements, live: Live, links: Links = {}, state?: number): api.Edit[] {
  return api.handEdits([api.joinFaces(part, elements as api.FaceSelector, state !== undefined ? { state } : undefined)], { symmetry: live, links });
}

/** Join Flat Faces on parts `ids`, one undo step. */
export function joinFlatEdits(ids: readonly number[], live: Live, links: Links = {}, state?: number): api.Edit[] {
  return api.handEdits([api.joinFlatFaces(ids, state !== undefined ? { state } : undefined)], { symmetry: live, links });
}

/** The status line after a join: what core says it did, or that there was nothing to join. */
export function joinedLine(notes: readonly string[]): string | null {
  const said = notes.join('; ');
  return said ? `${said[0]!.toUpperCase()}${said.slice(1)}.` : null;
}

/** Those of `ids` that hold faces a join can take. */
export function joinable(d: api.Design, ids: readonly number[]): number[] {
  return ids.filter((id) => {
    const row = rowOf(d, id);
    return row !== null && partCapabilities(row.type).canJoinFaces;
  });
}

/** Object › Join Flat Faces: the selected parts that have faces to join, in one undo step. Core's notes say what was joined. */
export async function runJoinFlat(host: Parameters<typeof commitEditsOrReport>[0], ids: readonly number[], status: StatusFn): Promise<void> {
  const parts = joinable(host.design, ids);
  if (!parts.length) return status(TEXT.faces.needsPart, 'problem');
  await commitEditsOrReport(host, TEXT.actions['object.joinFlat'], () => joinFlatEdits(parts, host.companion.symmetry, host.companion.links), status, joinedLine);
}
