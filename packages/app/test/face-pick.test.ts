// SPDX-License-Identifier: MIT
// Surface's Faces level across parts (Surface B Task 4): Shift+click adds another part's face, Ctrl takes away, a box
// picks the selected parts' faces in sight, Model's edit mode keeps its one part, and pickedFaces reads the pick.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { SurfaceFacePick, faceRefOf, wholeFacesOf } from '../src/renderer/surface/face-pick';
import { pickedFaces } from '../src/renderer/surface/picked-faces';
import { fakeEdit, rigDesign } from './helpers/uv-rig';

function rig(editPart: number | null) {
  const { d, a, b, door } = rigDesign();
  const edit = fakeEdit(editPart);
  const said: string[] = [];
  let hit: { part: number; face: number } | null = null;
  let ctrl = false;
  let inBox: { part: number; face: number }[] = [];
  const pick = new SurfaceFacePick({
    design: () => d,
    edit,
    hitAt: () => hit,
    facesInBox: (_b, parts) => inBox.filter((x) => parts.includes(x.part)),
    parts: () => [a, b],
    ctrl: () => ctrl,
    status: (t) => void said.push(t),
  });
  const hook = pick.hook();
  const click = (h: { part: number; face: number } | null, mods: { shift?: boolean; ctrl?: boolean } = {}): boolean => {
    hit = h;
    ctrl = mods.ctrl ?? false;
    return hook.clickAt([10, 10], mods.shift ?? false);
  };
  return { d, a, b, door, edit, pick, said, click, box: (hits: typeof inBox, how: 'replace' | 'add' | 'remove') => ((inBox = hits), hook.boxPick([0, 0, 50, 50], how)) };
}

describe('the face pick across parts', () => {
  it('Shift+click adds a face of another part', () => {
    const r = rig(1);
    // Parts 3 and 9 in the plan's words: here the rig's two Mesh parts, edit mode open on the first.
    r.edit.sel.setMany([2], 'replace');
    expect(r.click({ part: r.b, face: 4 }, { shift: true })).toBe(true);
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [2] }, { part: r.b, faces: [4] }]);
    // Shift+click it again takes it away; a click on edit mode's own part is edit mode's.
    expect(r.click({ part: r.b, face: 4 }, { shift: true })).toBe(true);
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [2] }]);
    expect(r.click({ part: r.a, face: 3 }, { shift: true })).toBe(false);
    // A plain click on another part's face picks it alone.
    expect(r.click({ part: r.b, face: 1 })).toBe(true);
    expect(r.pick.faces()).toEqual([{ part: r.b, faces: [1] }]);
    // A door's face is named in the state the view shows (R8).
    expect(r.click({ part: r.door, face: 2 }, { shift: true })).toBe(true);
    const shown = api.storedStates(r.d, r.door)!.current;
    expect(r.pick.faces()).toContainEqual({ part: r.door, state: shown, faces: [2] });
    expect(faceRefOf(r.d, r.door, 2)).toEqual({ part: r.door, state: shown, face: 2 });
  });

  it('a click takes the whole face, whichever of its triangles it hits', () => {
    const d0 = api.newDesign('spacecraft', 'Plate');
    // A square foot of two triangles, and one that stands up from it.
    const [quad, up] = [api.box([0, 0, 0], [1, 1, 1])[0]!, api.box([0, 0, 0], [1, 1, 1])[2]!];
    const half = (f: api.Face, k: number): api.Face => ({ ...f, type: 1, tris: [f.tris[k]!] });
    const d = api.applyEdits(d0, [api.addPartOfType('Mesh', { faces: [half(quad, 0), half(quad, 1), half(up, 0)] })]).design;
    const part = d.parts.at(-1)!.id;
    expect([0, 1, 2].map((f) => wholeFacesOf(d, part, undefined, [f]))).toEqual([[0, 1], [0, 1], [2]]);
    const pick = new SurfaceFacePick({ design: () => d, edit: fakeEdit(null), hitAt: () => null, facesInBox: () => [], parts: () => [part], ctrl: () => false, status: () => undefined });
    pick.click({ part, face: 1 }, { shift: false, ctrl: false });
    expect(pick.faces()).toEqual([{ part, faces: [0, 1] }]);
    pick.click({ part, face: 0 }, { shift: true, ctrl: false });
    expect(pick.faces()).toEqual([]);
  });

  it('Ctrl takes away', () => {
    const r = rig(1);
    r.edit.sel.setMany([0, 1], 'replace');
    r.click({ part: r.b, face: 4 }, { shift: true });
    r.click({ part: r.b, face: 5 }, { shift: true });
    expect(r.click({ part: r.b, face: 4 }, { ctrl: true })).toBe(true);
    expect(r.click({ part: r.a, face: 0 }, { ctrl: true })).toBe(true);
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [1] }, { part: r.b, faces: [5] }]);
    // A box with Ctrl takes away too; with Shift it adds; plain it replaces the other parts' faces.
    r.box([{ part: r.b, face: 0 }, { part: r.b, face: 1 }], 'add');
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [1] }, { part: r.b, faces: [0, 1, 5] }]);
    r.box([{ part: r.b, face: 5 }], 'remove');
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [1] }, { part: r.b, faces: [0, 1] }]);
    r.box([{ part: r.b, face: 3 }], 'replace');
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [1] }, { part: r.b, faces: [3] }]);
  });

  it("Model's edit mode still works on one part", () => {
    const r = rig(1);
    r.edit.sel.setMany([2, 3], 'replace');
    r.click({ part: r.b, face: 4 }, { shift: true });
    r.click({ part: r.b, face: 5 }, { shift: true });
    // Back on the Model tab: the active part's faces stay picked, the other parts' drop with a note.
    expect(r.pick.leave()).toBe(2);
    expect(r.said).toEqual([TEXT.surface.uv.otherPartsLeft(2)]);
    expect(r.edit.sel.picked).toEqual([2, 3]);
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [2, 3] }]);
    // set() writes edit mode's part through edit mode, so the two tabs agree.
    r.pick.set([{ part: r.a, faces: [0] }, { part: r.b, faces: [1] }]);
    expect(r.edit.sel.picked).toEqual([0]);
    expect(r.pick.faces()).toEqual([{ part: r.a, faces: [0] }, { part: r.b, faces: [1] }]);
  });

  it('pickedFaces at Faces level reads the multi-part pick', () => {
    const r = rig(1);
    r.edit.sel.setMany([2], 'replace');
    r.click({ part: r.b, face: 4 }, { shift: true });
    const src = { selection: { ids: [r.a] }, view: { edit: r.edit } };
    // Without the pick: edit mode's one part, as before.
    expect(pickedFaces(src)).toEqual([{ part: r.a, faces: [2] }]);
    expect(pickedFaces({ ...src, facePick: r.pick })).toEqual([{ part: r.a, faces: [2] }, { part: r.b, faces: [4] }]);
    // At Parts level the pick isn't read.
    expect(pickedFaces({ selection: { ids: [r.a] }, view: { edit: fakeEdit(null) }, facePick: r.pick })).toEqual([{ part: r.a, faces: 'all', state: 'all' }]);
  });
});
