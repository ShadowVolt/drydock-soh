// SPDX-License-Identifier: MIT
// The faces the Surface workspace works on, read from the view's pick: at Parts level (object mode) every face of
// every state of each picked part, so a door's open and closed meshes take a texture together (the plan's pitfall:
// Parts level applying to one state only); at Faces level (edit mode) the faces picked on the part edit mode is open on.
//
// Task 3's ruling: a whole part skips sign overlays, effect faces and faces with flat paint (core's documented selection
// default), and include 'all' takes them too. The palette panel's "Overlays, effects and flat paint too" box is that
// switch (the plan's interface wrote include 'all' here always; the ruling after it makes it the user's choice).
import type * as api from '@drydock-soh/core/api';

/** What pickedFaces reads of the window: the picked parts and edit mode's pick. */
export interface PickSource {
  selection: { readonly ids: readonly number[] };
  /**
   * The Surface tab's face pick across parts (face-pick.ts SurfaceFacePick, Surface B Task 4): at Faces level its faces,
   * each part's in the state the view shows (pre-flight ruling R8). Left out, edit mode's pick on its one part.
   */
  facePick?: { faces(): api.UvSelection[] } | null;
  view: {
    edit: {
      readonly on: boolean;
      readonly part: number | null;
      readonly selection: {
        readonly mode: string;
        readonly picked: readonly number[];
        elementsAs(mode: 'faces'): api.MeshElements | null;
        /** The pick as the part's stored faces (EditSelection): of a body that keeps its lines the pick itself is areas. */
        storedFaces?(): number[];
      } | null;
    };
  };
}

/** Edit mode's picked faces, as face indices of the edited part (its stored faces, which edit mode's faces are). */
function editFaces(s: NonNullable<PickSource['view']['edit']['selection']>): number[] {
  if (s.storedFaces) return s.storedFaces();
  // In faces mode the pick is the faces; Select Similar's short form names seeds, so the pick list is read instead.
  if (s.mode === 'faces') return [...s.picked].sort((a, b) => a - b);
  const as = s.elementsAs('faces');
  return as && 'faces' in as && Array.isArray(as.faces) ? [...(as.faces as number[])] : [];
}

/**
 * The faces to texture. Parts level: each picked part, every face of every state ({ part, faces: 'all', state: 'all' },
 * with include 'all' when `o.includeAll`); Faces level: the Surface tab's face pick across parts when given, else edit
 * mode's picked faces on its part, which core always lays out. None when nothing is picked.
 */
export function pickedFaces(ctx: PickSource, o: { includeAll?: boolean } = {}): api.UvSelection[] {
  const edit = ctx.view.edit;
  if (edit.on && edit.part !== null && ctx.facePick) return ctx.facePick.faces();
  if (edit.on && edit.part !== null && edit.selection) {
    const faces = editFaces(edit.selection);
    // Faces named by index are always laid out (core's rule), so the switch doesn't apply here.
    return faces.length ? [{ part: edit.part, faces }] : [];
  }
  return ctx.selection.ids.map((part) => ({ part, faces: 'all' as const, state: 'all' as const, ...(o.includeAll ? { include: 'all' as const } : {}) }));
}
