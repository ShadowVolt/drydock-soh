// SPDX-License-Identifier: MIT
// The faces the view draws of a part, as the game's designer draws it: the page draws them (ship-scene.ts) and the
// document worker welds the same ones for the wireframe (doc-server.ts), so the two agree face for face. No DOM, no Node.
import * as api from '@drydock-soh/core/api';

/** A part's faces as the view draws them: each face's palette slot, whether the part's own picture covers it, and whether it is drawn fully lit. */
export interface ViewFaces {
  readonly faces: readonly api.Face[];
  readonly slots: readonly number[];
  /** The face shows the part's own picture (api.designerFaces' rule: an own-textured part's slot-0 faces). */
  readonly own: readonly boolean[];
  /** The face draws at full self-illumination whatever it stores (a screen's, panel's or station's, a turret's stored gunner screen). */
  readonly lit: readonly boolean[];
}

/** The state parts the view draws as the designer does, whole: a turret's base and gun then its own pass; a door's and landing gear's stored mesh. */
const DESIGNER_WHOLE: ReadonlySet<string> = new Set(['Turret', 'Door', 'LandingGear']);

/**
 * What the view draws of part `id`: null for a part the designer leaves out (api.drawnInDesigner: old-style consoles, a
 * spot whose commodity has no icon) or that draws nothing. A part a ship draws keeps a ship's faces (api.shownFaces),
 * its own and lit flags taken from api.designerFaces, the same code core's renders and faceColours use. A turret takes
 * designerFaces whole (its base and gun, then its own pass), and so do a door and landing gear: the designer draws the
 * mesh each stores for its stored state (AuScStatePart::RenderTriangles, OpenShoresMain@ae5f268
 * src/lib/data/designs/auscparts.cpp:10530-10537), where a ship shows a locked door's mesh, gear extended, or none. A
 * part only the designer draws (icon parts, posts, Sketch parts) takes designerFaces. A Sketch's slot-0 faces are marked own
 * here whether or not its image can be read: the view asks for it and shows the palette when it can't.
 */
export function viewFaces(d: api.Design, id: number): ViewFaces | null {
  const p = api.getPart(d, id);
  if (!p || !api.drawnInDesigner(d, id)) return null;
  const designer = api.designerFaces(d, id);
  const shown = api.shownFaces(d, id);
  const sketch = api.sketchPath(d, id) !== null;
  if (!shown || DESIGNER_WHOLE.has(api.partTypeName(p.type))) {
    // A part whose list holds no triangle to draw (a door stored in a state it has no mesh for) draws nothing.
    if (!designer || !designer.faces.some((f) => f.tris.some((t) => t.length === 3))) return null;
    return sketch ? { ...designer, own: designer.slots.map((s) => s === 0) } : designer;
  }
  const at = new Map<api.Face, number>();
  designer?.faces.forEach((f, i) => void (at.has(f) || at.set(f, i)));
  const flag = (list: readonly boolean[] | undefined, f: api.Face): boolean => {
    const i = at.get(f);
    return i !== undefined && list?.[i] === true;
  };
  return { faces: shown.faces, slots: shown.slots, own: shown.faces.map((f) => flag(designer?.own, f)), lit: shown.faces.map((f) => flag(designer?.lit, f)) };
}

/** Faces to draw with the slot each shows; `own` and `lit` as viewFaces gives them (left out: none). */
export type ShownFaces = { readonly faces: readonly api.Face[]; readonly slots: readonly number[]; readonly own?: readonly boolean[]; readonly lit?: readonly boolean[] };

/** What the view draws of part `p` (viewFaces): null for omitted parts, jigs, the families with no solid, and the parts the designer leaves out. */
export function partFaces(d: api.Design, p: api.Part): ShownFaces | null {
  return viewFaces(d, p.id);
}

/** The parts drawn, in file order: each one the game holds under its id (the last of that id) and draws in flight. `each` is given what is drawn of it. */
export function drawnParts(d: api.Design, each?: (id: number, shown: ShownFaces) => void): api.Part[] {
  return d.parts.filter((p) => {
    const shown = api.getPart(d, p.id) === p ? partFaces(d, p) : null;
    if (shown) each?.(p.id, shown);
    return shown !== null;
  });
}
