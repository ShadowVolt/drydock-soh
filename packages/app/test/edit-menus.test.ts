// SPDX-License-Identifier: MIT
// The Select Similar and Select Linked menus' entries (renderer/model/edit-menus.ts), DOM-free: which are on, why the
// others are greyed, and which parts each Select Linked entry picks. The design is core's hull-similar test's (Task 1).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { deleteChoices, runSurfaceFace, surfaceFaceChoices, linkedChoices, linkedSelection, similarChoices, slotName, selectBy, selectByChoices } from '../src/renderer/model/edit-menus';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';

/** An n by m grid of unit quad faces on z = 0, facing +z. */
function grid(n: number, m: number): api.Face[] {
  const vs: [number, number, number][] = [];
  for (let i = 0; i <= m; i++) for (let j = 0; j <= n; j++) vs.push([j, i, 0]);
  const polys: number[][] = [];
  for (let i = 0; i < m; i++) {
    for (let j = 0; j < n; j++) {
      const k = i * (n + 1) + j;
      polys.push([k, k + 1, k + n + 2, k + n + 1]);
    }
  }
  return api.mesh(vs, polys) as api.Face[];
}

/**
 * Part 1: a 3 by 2 grid, faces 0, 1 and 3 on slot 2, face 2 on texture index 15 (shown as 14), faces 4 and 5 on 14;
 * part 2 a box on slots 2 and 9; part 3 a box on slot 9; part 4 a Mesh with no faces.
 */
const d2 = api.applyEdits(api.newDesign('spacecraft', 'Similar test'), [
  api.addPartOfType('Mesh', { faces: grid(3, 2) }),
  api.setFaceAttributes(1, [0, 1, 3], { texIndex: 2 }),
  api.setFaceAttributes(1, [2], { texIndex: 15 }),
  api.setFaceAttributes(1, [4, 5], { texIndex: 14 }),
  api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [11, 1, 1]) }),
  api.setFaceAttributes(2, [0, 1, 2], { texIndex: 2 }),
  api.setFaceAttributes(2, [3, 4, 5], { texIndex: 9 }),
  api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) }),
  api.setFaceAttributes(3, 'all', { texIndex: 9 }),
]).design;

describe('the select menus', () => {
  it('the Select Similar entries are on only with faces picked in face mode', () => {
    expect(similarChoices('faces', 2).map((c) => [c.id, c.enabled])).toEqual([['paint', true], ['material', true], ['attributes', true]]);
    expect(similarChoices('faces', 2).map((c) => c.label)).toEqual([TEXT.edit.byPaint, TEXT.edit.byMaterial, TEXT.edit.byAttributes]);
    for (const c of similarChoices('points', 2)) {
      expect(c.enabled).toBe(false);
      expect(c.why).toBe(withKeys(TEXT.edit.similarNeedsFaces, KEYMAP));
    }
    expect(similarChoices('faces', 0).every((c) => !c.enabled)).toBe(true);
    expect(similarChoices('edges', 3).every((c) => !c.enabled && c.why === withKeys(TEXT.edit.similarNeedsFaces, KEYMAP))).toBe(true);
  });

  it('Select Linked offers every material of the active part, then each slot by its palette name', () => {
    const c = linkedChoices(d2, 2);
    expect(c.map((x) => x.label)).toEqual([TEXT.edit.everyMaterial, TEXT.edit.slot(2, slotName(d2, 2)), TEXT.edit.slot(9, slotName(d2, 9))]);
    expect(c[0]!.parts).toEqual([1, 2, 3]);
    expect(c[1]!.parts).toEqual([1, 2]);
    expect(c[2]!.parts).toEqual([2, 3]);
    expect(c.every((x) => x.enabled)).toBe(true);
    expect(linkedChoices(d2, null).every((x) => !x.enabled && x.why === TEXT.edit.linkedNeedsPart)).toBe(true);
    // Part 1's face on texture index 15 counts as slot 14, as the game shows it.
    expect(linkedChoices(d2, 1).map((x) => x.label)).toEqual([TEXT.edit.everyMaterial, TEXT.edit.slot(2, slotName(d2, 2)), TEXT.edit.slot(14, slotName(d2, 14))]);
  });

  it('the Select Linked result keeps the active part, and keeps it active', () => {
    expect(linkedSelection([1, 2, 3], 2)).toEqual([1, 3, 2]);
    expect(linkedSelection([1, 3], 2)).toEqual([1, 3, 2]);
  });

  it('a slot is named as the palette names it: its library texture, or its image', () => {
    const lib = d2.palette[2]!.texLibId;
    expect(slotName(d2, 2)).toBe(api.TEXTURE_LIBRARY.find((t) => t.id === lib)!.name);
    const custom = api.applyEdit(d2, api.setPaletteSlot(9, { texLibId: 0, image: TINY_PNG, imageName: 'hull plates' })).design;
    expect(slotName(custom, 9)).toBe('hull plates');
  });

  it('a slot is named as slotReport would name it, for every kind of slot', () => {
    // Library, custom with and without a name, and a slot past the palette.
    let d = api.applyEdit(d2, api.setPaletteSlot(9, { texLibId: 0, image: TINY_PNG, imageName: 'hull plates' })).design;
    d = api.applyEdit(d, api.setPaletteSlot(10, { texLibId: 0, image: TINY_PNG, imageName: '' })).design;
    const named = (row: ReturnType<typeof api.slotReport>[number] | undefined, at: number): string => {
      if (row?.kind === 'library' && row.libId !== undefined) return api.TEXTURE_LIBRARY.find((t) => t.id === row.libId)?.name ?? TEXT.edit.emptySlot;
      if (row?.kind === 'custom') return d.palette[at]?.imageName || TEXT.edit.customImage;
      return TEXT.edit.emptySlot;
    };
    const rows = api.slotReport(d);
    for (let slot = 0; slot < 17; slot++) expect(slotName(d, slot), `slot ${slot}`).toBe(named(rows.find((r) => r.slot === slot), slot));
    expect(slotName(d, 10)).toBe(TEXT.edit.customImage);
    expect(slotName(d, 16)).toBe(TEXT.edit.emptySlot);
  });
});

/** A 1 by 1 grey PNG. */
const TINY_PNG = Uint8Array.from(
  atob('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg=='),
  (c) => c.charCodeAt(0),
);

describe('the Delete menu', () => {
  it("lists Blender's entries in Blender's order, a line before the dissolves", () => {
    const c = deleteChoices('faces', 2);
    expect(c.map((x) => x.id)).toEqual(['points', 'edges', 'faces', 'dissolvePoints', 'dissolveEdges', 'dissolveFaces', 'collapse']);
    expect(c.map((x) => x.label)).toEqual([
      TEXT.edit.deletePoints, TEXT.edit.deleteEdges, TEXT.edit.deleteFaces,
      TEXT.edit.dissolvePoints, TEXT.edit.dissolveEdges, TEXT.edit.dissolveFaces, TEXT.edit.collapse,
    ]);
    expect(c.filter((x) => x.separator).map((x) => x.id)).toEqual(['dissolvePoints']);
    for (const mode of ['points', 'edges', 'faces'] as const) expect(deleteChoices(mode, 1).every((x) => x.enabled)).toBe(true);
  });

  it('with nothing picked every entry is grayed and says why', () => {
    for (const mode of ['points', 'edges', 'faces'] as const) {
      for (const c of deleteChoices(mode, 0)) {
        expect(c.enabled).toBe(false);
        expect(c.why).toBe(TEXT.edit.nothingPicked);
      }
    }
  });
});

describe("the Surface header's Select menu (Surface A Task 6)", () => {
  it('Select by texture picks the faces facesWhere gives', () => {
    const quad = (x: number): api.Face => {
      const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [px / 2, py / 2], normal: [0, 0, 1], extra: new Uint8Array([0]) });
      const a = c(x, 0), b = c(x, 1), cc = c(x + 1, 1), d = c(x + 1, 0);
      return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
    };
    const doc = new api.DesignDocument(api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Mesh', { faces: [quad(0), quad(2), quad(4)] }), api.addPartOfType('Mesh', { faces: [quad(6)] })]).design as never);
    doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0, 2] }, { part: 2, faces: [0] }], { library: 3 })));
    doc.apply(api.commandOf(api.tieToSystem([{ part: 1, faces: [1] }], 'capacitor')));
    const d = doc.design as unknown as api.Design, c = doc.companion as unknown as api.Companion;
    const choices = selectByChoices(d, c);
    // The texture applied: library id 3, on the slot it took (the list derives one texture per slot besides).
    const tex = api.surfaceOf(d, c).textures.find((x) => 'library' in x.source && x.source.library === 3)!;
    const byTexture = choices.find((x) => x.label === TEXT.surface.selectBy.texture(tex.name))!;
    expect(byTexture.enabled).toBe(true);
    expect(byTexture.by).toEqual({ texture: tex.id });
    const picked = selectBy(d, c, byTexture.by);
    expect(picked).toEqual(api.facesWhere(d, c, { texture: tex.id }));
    expect(picked.flatMap((s) => (Array.isArray(s.faces) ? s.faces.map((f) => `${s.part}:${f}`) : []))).toEqual(['1:0', '1:2', '2:0']);
    // The effect, slot and look entries list what the design holds; paint needs a painted face picked.
    expect(choices.some((x) => x.label === TEXT.surface.selectBy.effect(TEXT.surface.systems.capacitor) && x.enabled)).toBe(true);
    expect(selectBy(d, c, { effect: 30 })).toEqual(api.facesWhere(d, c, { effect: 30 }));
    expect(choices.find((x) => x.id === 'paint')).toMatchObject({ enabled: false, why: TEXT.surface.selectBy.noPaint });
    expect(selectByChoices(d, c, { paint: [255, 0, 0] }).find((x) => x.id === 'paint')).toMatchObject({ enabled: true, by: { paint: [255, 0, 0] } });
  });
});

describe("the entries for picked faces (Surface B Task 5)", () => {
  it('Detail and Own texels send one setDetail or setOwnTexels', async () => {
    const t = TEXT.surface.uv.face;
    // Each greyed with why until a face is picked.
    const on = surfaceFaceChoices(3);
    expect(on.map((c) => c.id)).toEqual(['detail:high', 'detail:normal', 'detail:low', 'own', 'share']);
    expect(on.every((c) => c.enabled)).toBe(true);
    expect(surfaceFaceChoices(0).every((c) => !c.enabled && c.why === TEXT.surface.uv.noFaces)).toBe(true);
    // Each entry: one step, one edit, on the picked faces.
    let d = api.applyEdit(api.newDesign('spacecraft', 'F'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 2]) })).design;
    const id = d.parts.at(-1)!.id;
    const sent: { label: string; edits: { op: string; args: unknown[] }[] }[] = [];
    let companion = api.EMPTY_COMPANION;
    const host = {
      async edit(label: string, edits: readonly api.Edit[]) {
        sent.push({ label, edits: edits as never });
        const doc = new api.DesignDocument(d as never, { companion: companion as never });
        const change = doc.apply(api.commandOf(edits[0]!));
        d = doc.design as api.Design;
        companion = doc.companion as api.Companion;
        return change as api.ChangeEvent;
      },
    };
    const faces = [{ part: id, faces: [1, 2] }];
    expect(await runSurfaceFace(host as never, 'detail:high', faces, () => undefined)).toBe(true);
    expect(await runSurfaceFace(host as never, 'own', faces, () => undefined)).toBe(true);
    expect(await runSurfaceFace(host as never, 'share', faces, () => undefined)).toBe(true);
    expect(sent.map((x) => x.edits.length)).toEqual([1, 1, 1]);
    expect(sent.map((x) => x.edits[0]!.op)).toEqual(['setDetail', 'setOwnTexels', 'setOwnTexels']);
    expect(sent.map((x) => x.edits[0]!.args)).toEqual([[faces, 'high'], [faces, true], [faces, false]]);
    expect(sent.map((x) => x.label)).toEqual([t.steps.detail(t.row.high), t.steps.own, t.steps.share]);
    // Nothing picked: nothing sent.
    const said: string[] = [];
    expect(await runSurfaceFace(host as never, 'detail:low', [], (s) => void said.push(s))).toBe(false);
    expect(sent).toHaveLength(3);
    expect(said).toEqual([TEXT.surface.uv.noFaces]);
  });
});
