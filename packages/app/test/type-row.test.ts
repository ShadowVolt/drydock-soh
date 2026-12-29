// SPDX-License-Identifier: MIT
// Categorized part-type picker, Inspector Type row, and canExtractFaceToQuad (renderer/view/type-row.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../src/shared/text';
import type { DocumentHost } from '../src/renderer/document';
import {
  canExtractFaceToQuad,
  EXCLUDED_SPACECRAFT_TYPES,
  LEGACY_INTERNAL_TYPES,
  listPartTypeGroups,
  needsQuadModeChoice,
  openPartTypePicker,
  TypeRow,
} from '../src/renderer/view/type-row';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
});
afterEach(() => {
  dom.restore();
});

const T = api.PART_TYPES;

function triFace(a: api.Vec3, b: api.Vec3, c: api.Vec3): api.Face {
  return {
    type: 3,
    attr: new Uint8Array([0]),
    tris: [[
      { pos: a, uv: [0, 0], normal: [0, 0, 1], extra: new Uint8Array() },
      { pos: b, uv: [1, 0], normal: [0, 0, 1], extra: new Uint8Array() },
      { pos: c, uv: [0, 1], normal: [0, 0, 1], extra: new Uint8Array() },
    ]],
    edges: [],
  };
}

function quadFace(a: api.Vec3, b: api.Vec3, c: api.Vec3, d: api.Vec3): api.Face {
  return {
    type: 2,
    attr: new Uint8Array([0]),
    tris: [
      [
        { pos: a, uv: [0, 0], normal: [0, 0, 1], extra: new Uint8Array() },
        { pos: b, uv: [1, 0], normal: [0, 0, 1], extra: new Uint8Array() },
        { pos: c, uv: [1, 1], normal: [0, 0, 1], extra: new Uint8Array() },
      ],
      [
        { pos: a, uv: [0, 0], normal: [0, 0, 1], extra: new Uint8Array() },
        { pos: c, uv: [1, 1], normal: [0, 0, 1], extra: new Uint8Array() },
        { pos: d, uv: [0, 1], normal: [0, 0, 1], extra: new Uint8Array() },
      ],
    ],
    edges: [],
  };
}

function polyTwoTriFace(triA: readonly [api.Vec3, api.Vec3, api.Vec3], triB: readonly [api.Vec3, api.Vec3, api.Vec3]): api.Face {
  return {
    type: 3,
    attr: new Uint8Array([0]),
    tris: [triA, triB].map((tri) => tri.map((pos) => ({ pos, uv: [0, 0] as [number, number], normal: [0, 0, 1] as api.Vec3, extra: new Uint8Array() }))),
    edges: [],
  };
}

describe('listPartTypeGroups', () => {
  it('excludes all 9 BUILDING types and OldPlan and uses TEXT.partType.categories labels', () => {
    const groups = listPartTypeGroups({ showGameParts: true });
    const allTypes = groups.flatMap((g) => g.items.map((i) => i.type));
    for (const bad of EXCLUDED_SPACECRAFT_TYPES) {
      expect(allTypes).not.toContain(bad);
    }
    for (const g of groups) {
      expect(g.label).toBe(TEXT.partType.categories[g.category]);
    }
  });

  it('hides jig types unless showGameParts is true', () => {
    const hidden = listPartTypeGroups({ showGameParts: false }).flatMap((g) => g.items.map((i) => i.type));
    const shown = listPartTypeGroups({ showGameParts: true }).flatMap((g) => g.items.map((i) => i.type));
    expect(LEGACY_INTERNAL_TYPES.has(T.OldPlan)).toBe(false);
    for (const jig of LEGACY_INTERNAL_TYPES) {
      expect(hidden).not.toContain(jig);
      expect(shown).toContain(jig);
    }
  });

  it('filters to quad-only types when quadOnly is true', () => {
    const types = listPartTypeGroups({ quadOnly: true }).flatMap((g) => g.items.map((i) => i.type));
    expect(types.length).toBeGreaterThan(0);
    for (const ty of types) {
      expect(api.partKindOf(ty)).toBe('quad');
    }
    expect(types).toContain(T.StationHelm);
    expect(types).not.toContain(T.Mesh);
    expect(types).not.toContain(T.Door);
  });

  it('openPartTypePicker searches and invokes onPick', () => {
    const picked: number[] = [];
    const handle = openPartTypePicker({ onPick: (ty) => picked.push(ty) });
    const search = handle.element.querySelector('input') as unknown as FakeEl;
    search.value = 'StationHelm';
    search.fire('input');
    const btns = handle.element.querySelectorAll('button.part-type-option') as unknown as FakeEl[];
    expect(btns).toHaveLength(1);
    expect(btns[0]!.dataset.typeName).toBe('StationHelm');
    btns[0]!.fire('click');
    expect(picked).toEqual([T.StationHelm]);
  });
  it('openPartTypePicker clamps position inside the viewport', () => {
    const g = globalThis as { window?: { innerWidth?: number; innerHeight?: number; drydock?: object } };
    g.window = { ...g.window, innerWidth: 320, innerHeight: 240 };
    const anchor = new FakeEl('button');
    anchor.getBoundingClientRect = () => ({ left: 290, top: 200, right: 318, bottom: 222, width: 28, height: 22 });
    const handle = openPartTypePicker({ anchor: anchor as unknown as HTMLElement, onPick: () => undefined });
    const left = Number.parseFloat(handle.element.style.left);
    const top = Number.parseFloat(handle.element.style.top);
    // FakeEl popover reports width=100, height=100, so clamped to 8px margin.
    expect(left).toBe(212);
    expect(top).toBe(98);
    handle.close();
  });
});

describe('TypeRow', () => {
  it('commits direct swap for compatible types and offers 2-option choice on multi-face List/State -> Quad', async () => {
    const design = api.applyEdits(api.newDesign('spacecraft', 'TypeSwap'), [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 2]) }),
      api.addPartOfType('Mesh', { faces: [quadFace([0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0])] }),
      api.addPartOfType('Door', { faces: api.box([4, 0, 0], [6, 1, 4]) }),
      api.addPartOfType('Door', { faces: [quadFace([8, 0, 0], [9, 0, 0], [9, 1, 0], [8, 1, 0])] }),
      api.setPartState(3, 0),
      api.setPartState(4, 0),
    ]).design;

    const edit = vi.fn(async () => undefined);
    const status = vi.fn();
    const row = new TypeRow({
      host: () => ({ design, companion: api.EMPTY_COMPANION, edit } as unknown as DocumentHost),
      status,
    });

    // Multi-face box (part 1) -> Mesh to Hull commits directly.
    row.show([1]);
    expect(row.element.hidden).toBe(false);
    row.chooseType(T.Hull);
    await Promise.resolve();
    expect(edit.mock.calls[0]?.slice(0, 2)).toEqual([TEXT.partType.changeStep, [api.changePartType(1, T.Hull)]]);

    // Multi-face box (part 1) -> StationHelm shows 2-option choice.
    edit.mockClear();
    row.chooseType(T.StationHelm);
    const box = row.element.querySelector('.part-type-multiface') as unknown as FakeEl;
    expect(box.hidden).toBe(false);
    const fit = row.element.querySelector('button[data-quad-mode="fit"]') as unknown as FakeEl;
    const addFront = row.element.querySelector('button[data-quad-mode="addFront"]') as unknown as FakeEl;
    expect(fit.textContent).toBe(TEXT.partType.fitQuad);
    expect(addFront.textContent).toBe(TEXT.partType.addFront);
    fit.fire('click');
    await Promise.resolve();
    expect(edit.mock.calls[0]?.slice(0, 2)).toEqual([TEXT.partType.changeStep, [api.changePartType(1, T.StationHelm, { quadMode: 'fit' })]]);

    // Single-quad mesh (part 2) -> StationHelm commits directly without showing choice box.
    edit.mockClear();
    row.show([2]);
    row.chooseType(T.StationHelm);
    await Promise.resolve();
    expect(box.hidden).toBe(true);
    expect(edit.mock.calls[0]?.slice(0, 2)).toEqual([TEXT.partType.changeStep, [api.changePartType(2, T.StationHelm)]]);

    // Multi-face State part (Door part 3) -> StationHelm shows 2-option choice.
    expect(needsQuadModeChoice(design, 3, T.StationHelm)).toBe(true);
    expect(needsQuadModeChoice(design, 4, T.StationHelm)).toBe(false);
    edit.mockClear();
    row.show([3]);
    row.chooseType(T.StationHelm);
    expect(box.hidden).toBe(false);
    expect(edit).not.toHaveBeenCalled();
  });
});

describe('canExtractFaceToQuad', () => {
  it('accepts 1 quad face or 2 coplanar convex triangles, rejects non-coplanar/concave/non-List', () => {
    const design = api.applyEdits(api.newDesign('spacecraft', 'Extract'), [
      // Part 1: 1 quad face
      api.addPartOfType('Mesh', { faces: [quadFace([0, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 0])] }),
      // Part 2: 2 coplanar triangles forming a convex square
      api.addPartOfType('Mesh', {
        faces: [
          triFace([0, 0, 0], [2, 0, 0], [2, 2, 0]),
          triFace([0, 0, 0], [2, 2, 0], [0, 2, 0]),
        ],
      }),
      // Part 3: 2 non-coplanar triangles sharing an edge
      api.addPartOfType('Mesh', {
        faces: [
          triFace([0, 0, 0], [2, 0, 0], [2, 2, 0]),
          triFace([0, 0, 0], [2, 2, 0], [0, 2, 1]),
        ],
      }),
      // Part 4: 2 coplanar triangles forming a concave dart
      api.addPartOfType('Mesh', {
        faces: [
          triFace([0, 0, 0], [2, 0, 0], [1, 1, 0]),
          triFace([0, 0, 0], [1, 1, 0], [0, 2, 0]),
        ],
      }),
      // Part 5: single Quad part (not List)
      api.addPartOfType('StationHelm', { at: [0, 0, 0], facing: [0, 1, 0] }),
    ]).design;

    expect(canExtractFaceToQuad(design, 1, [0])).toBe(true);
    expect(canExtractFaceToQuad(design, 2, [0, 1])).toBe(true);
    expect(canExtractFaceToQuad(design, 2, [0])).toBe(false);
    expect(canExtractFaceToQuad(design, 3, [0, 1])).toBe(false);
    expect(canExtractFaceToQuad(design, 4, [0, 1])).toBe(false);
    expect(canExtractFaceToQuad(design, 5, [0])).toBe(false);
  });

  it('matches part_convert.rs rules for kind=2 quads, winding, coplanarity, and normalized convexity', () => {
    const design = api.applyEdits(api.newDesign('spacecraft', 'ExtractParity'), [
      // Part 1: 1-face type=2 quad whose triangles are warped (accepted directly like m.kind == 2).
      api.addPartOfType('Mesh', { faces: [quadFace([0, 0, 0], [2, 0, 0], [2, 2, 0], [0, 2, 1])] }),
      // Part 2: 2 coplanar triangles with opposite winding across the shared diagonal.
      api.addPartOfType('Mesh', {
        faces: [
          triFace([0, 0, 0], [2, 0, 0], [2, 2, 0]),
          triFace([0, 0, 0], [0, 2, 0], [2, 2, 0]),
        ],
      }),
      // Part 3: 2 nearly coplanar triangles with normal dot ~0.9995 (> 0.999, < 0.9999) and plane drift <= 1e-4.
      api.addPartOfType('Mesh', {
        faces: [
          triFace([0, 0, 0], [0.01, 0, 0], [0.01, 0.002, 0]),
          triFace([0, 0, 0], [0.01, 0.002, 0], [0, 0.002, 0.00006]),
        ],
      }),
      // Part 4: 2 convex triangles with a nearly collinear corner at u where unnormalized |turn| (5e-9) < 1e-8
      // while normalized sin(theta) >> CONVEX_SIN_MIN (1e-6).
      api.addPartOfType('Mesh', {
        faces: [
          triFace([0, 0, 0], [0.005, -0.004, 0], [0.01, 0, 0]),
          triFace([0, 0, 0], [0.01, 0, 0], [0.012, 0.001601, 0]),
        ],
      }),
      // Part 5: 1-face type=3 polygon with 2 concave triangles (must still run triangle validation).
      api.addPartOfType('Mesh', {
        faces: [
          polyTwoTriFace(
            [[0, 0, 0], [2, 0, 0], [1, 1, 0]],
            [[0, 0, 0], [1, 1, 0], [0, 2, 0]],
          ),
        ],
      }),
      // Part 6: second plane-distance check fails (|dot(p - q, n1)| > QUAD_TOL while |dot(q - v, n0)| <= QUAD_TOL).
      // Tri A is flat in z=0 (so q at z=0.00009 passes |dot(q - v, n0)| <= 1e-4).
      // Tri B tilts slightly because its shared diagonal is at y=1 while p is at (1, -1, 0) (2 units away),
      // so p is > 1e-4 off Tri B's plane.
      api.addPartOfType('Mesh', {
        faces: [
          triFace([0, 0, 0], [2, 0, 0], [1, 2, 0]),
          triFace([0, 0, 0], [1, 2, 0], [-0.01, 1, 0.00009]),
        ],
      }),
    ]).design;

    expect(canExtractFaceToQuad(design, 1, [0])).toBe(true);
    expect(canExtractFaceToQuad(design, 2, [0, 1])).toBe(false);
    expect(canExtractFaceToQuad(design, 3, [0, 1])).toBe(true);
    expect(canExtractFaceToQuad(design, 4, [0, 1])).toBe(true);
    expect(canExtractFaceToQuad(design, 5, [0])).toBe(false);
    expect(canExtractFaceToQuad(design, 6, [0, 1])).toBe(false);
  });
});
