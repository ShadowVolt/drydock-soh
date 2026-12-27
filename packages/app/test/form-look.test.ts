// SPDX-License-Identifier: MIT
// The look Form: one gray, lines where the surface bends, and which commands turn it on (renderer/view/form-look.ts, display-modes.ts).
import { describe, expect, it } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { DEFAULT_DISPLAY, displayOf, isDisplayState, picksThrough, toggled, type DisplayState } from '../src/shared/display-state';
import { questions } from '../src/shared/questions';
import { BEND_DEG, bendLines, formMaterial } from '../src/renderer/view/form-look';
import { SHINE_ATTRIBUTE } from '../src/renderer/view/designer-light';
import { GLOW_ATTRIBUTE } from '../src/renderer/view/game-light';
import { LoftPreview } from '../src/renderer/view/loft-preview';
import { PAINT_ATTRIBUTE, PaintedMaterial } from '../src/renderer/view/painted-material';
import { partGeometry, ShipScene, type GameDrawer, type TextureSource } from '../src/renderer/view/ship-scene';
import { ToolPreview } from '../src/renderer/view/tool-preview';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { registerViewActions } from '../src/renderer/actions/view-actions';
import { VIEW_ALPHA } from '../src/renderer/theme';
// Test-only deep import: a real PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';
import { sampleBytes } from './helpers/sample';
import { redraw } from './helpers/redraw';

type P = readonly [number, number, number];
const FORM: DisplayState = { ...DEFAULT_DISPLAY, shading: 'form' };
const noTextures: TextureSource = { texture: () => null, clear: () => {} };

/** Triangles as a part's drawing has them: three corners each. */
const soup = (...tris: (readonly [P, P, P])[]): THREE.BufferGeometry =>
  new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(new Float32Array(tris.flat(2)), 3));
const quad = (a: P, b: P, c: P, d: P): (readonly [P, P, P])[] => [[a, b, c], [a, c, d]];
/** Two squares side by side along y, the second bent down from the first by `deg`. */
function strip(deg: number): (readonly [P, P, P])[] {
  const x = 1 + Math.cos((deg * Math.PI) / 180), z = -Math.sin((deg * Math.PI) / 180);
  return [...quad([0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]), ...quad([1, 0, 0], [x, 0, z], [x, 1, z], [1, 1, 0])];
}
/** The lines of a geometry, each as its two ends, sorted. */
function linesOf(g: THREE.BufferGeometry): string[] {
  const at = g.getAttribute('position');
  const end = (i: number): string => [at.getX(i), at.getY(i), at.getZ(i)].map((v) => Math.round(v * 100) / 100 + 0).join(',');
  const index = [...g.index!.array];
  return Array.from({ length: index.length / 2 }, (_, i) => [end(index[2 * i]!), end(index[2 * i + 1]!)].sort().join(' ')).sort();
}
/** Lets the lines that waited for another turn come. */
const settle = async (): Promise<void> => {
  for (let i = 0; i < 5; i++) await new Promise((r) => setTimeout(r, 0));
};

const materials = (o: THREE.Object3D | null): THREE.Material[] => {
  const m = (o as THREE.Mesh).material;
  return Array.isArray(m) ? m : [m];
};
const bends = (s: ShipScene, part: number): THREE.LineSegments | undefined => s.overlays.getObjectByName(`bends of part ${part}`) as THREE.LineSegments | undefined;

describe('the lines where a surface bends', () => {
  it('a box has its twelve edges and no diagonal', () => {
    const faces = api.box([0, 0, 0], [2, 3, 4]) as api.Face[];
    const { geometry } = partGeometry(questions.drawFaces(faces, faces.map(() => 0)));
    expect(linesOf(bendLines(geometry))).toHaveLength(12);
  });

  it(`a fold is a line from ${BEND_DEG} degrees on, whichever way it goes; where the skin ends there is always one`, () => {
    const ridge = '1,0,0 1,1,0';
    for (const deg of [0, 20, 31, -31]) {
      const lines = linesOf(bendLines(soup(...strip(deg))));
      expect(lines, String(deg)).toHaveLength(6);
      expect(lines).not.toContain(ridge);
    }
    for (const deg of [33, -33, 90, 170]) {
      const lines = linesOf(bendLines(soup(...strip(deg))));
      expect(lines, String(deg)).toHaveLength(7);
      expect(lines).toContain(ridge);
    }
  });

  it('a sheet with a front and a back is as flat as one: its rim alone is a line', () => {
    const front = strip(0);
    const back = front.map(([a, b, c]) => [a, c, b] as const);
    expect(linesOf(bendLines(soup(...front, ...back)))).toEqual(linesOf(bendLines(soup(...front))));
    const folded = strip(90);
    expect(linesOf(bendLines(soup(...folded, ...folded.map(([a, b, c]) => [a, c, b] as const))))).toContain('1,0,0 1,1,0');
  });

  it('corners a hair apart are one, and a triangle without a surface makes no line where it lies', () => {
    const near = strip(0).map((t, i) => (i < 2 ? t : (t.map(([x, y, z]) => [x + 1e-5, y, z]) as unknown as readonly [P, P, P])));
    expect(linesOf(bendLines(soup(...near)))).toHaveLength(6);
    // Between two halves of a flat square, all three corners on the line they share.
    const [a, b, c, d, m]: P[] = [[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0], [0.5, 0.5, 0]];
    expect(linesOf(bendLines(soup([a!, b!, c!], [a!, c!, m!], [a!, m!, d!], [m!, c!, d!])))).toEqual(['0,0,0 0,1,0', '0,0,0 1,0,0', '0,1,0 1,1,0', '1,0,0 1,1,0']);
  });

  /** Every corner lit straight from above, so that the light breaks nowhere. */
  const litAsOne = (g: THREE.BufferGeometry): THREE.BufferGeometry =>
    g.setAttribute('normal', new THREE.BufferAttribute(Float32Array.from({ length: g.getAttribute('position').count * 3 }, (_, i) => (i % 3 === 2 ? 1 : 0)), 3));

  it('a line whose bend wavers about the limit is drawn whole', () => {
    // A rail of stations along x, the fold along it 33, 31, 33 degrees: each stretch bends one face away from the flat one.
    const tris = [33, 31, 33].flatMap((deg, x) => {
      const c = Math.cos((deg * Math.PI) / 180), s = Math.sin((deg * Math.PI) / 180);
      return [...quad([x, -1, 0], [x + 1, -1, 0], [x + 1, 0, 0], [x, 0, 0]), ...quad([x, 0, 0], [x + 1, 0, 0], [x + 1, c, -s], [x, c, -s])];
    });
    const lines = linesOf(bendLines(litAsOne(soup(...tris))));
    for (const fold of ['0,0,0 1,0,0', '1,0,0 2,0,0', '2,0,0 3,0,0']) expect(lines).toContain(fold);
  });

  it('no dots: a line under 2 ft shows only where the light breaks', () => {
    const ridge = '1,0,0 1,1,0';
    expect(linesOf(bendLines(litAsOne(soup(...strip(33)))))).not.toContain(ridge);
    expect(linesOf(bendLines(soup(...strip(33))))).toContain(ridge);
    const long = strip(33).map((t) => t.map(([x, y, z]) => [x, y * 3, z]) as unknown as readonly [P, P, P]);
    expect(linesOf(bendLines(litAsOne(soup(...long))))).toContain('1,0,0 1,3,0');
  });

  it('they lie on the part\'s own corners, and leave out the looks that are not drawn', () => {
    const g = soup(...strip(90));
    expect(bendLines(g).getAttribute('position')).toBe(g.getAttribute('position'));
    g.addGroup(0, 6, 0);
    g.addGroup(6, 6, 1);
    expect(linesOf(bendLines(g))).toHaveLength(7);
    expect(linesOf(bendLines(g, (look) => look === 1))).toEqual(['0,0,0 0,1,0', '0,0,0 1,0,0', '0,1,0 1,1,0', '1,0,0 1,1,0']);
    expect(linesOf(bendLines(g, () => true))).toEqual([]);
  });
});

describe('the gray', () => {
  it('is solid, clipped as the ship is, and see-through for X-Ray; a copy keeps how see-through it is', () => {
    const m = formMaterial() as THREE.ShaderMaterial, x = formMaterial(true) as THREE.ShaderMaterial;
    expect([m.transparent, m.depthWrite, m.side, m.clipping]).toEqual([false, true, THREE.FrontSide, true]);
    expect([x.transparent, x.depthWrite, x.side, x.forceSinglePass]).toEqual([true, false, THREE.DoubleSide, true]);
    const copy = x.clone();
    copy.opacity = x.opacity * 0.5;
    copy.onBeforeRender(null as never, null as never, null as never, null as never, null as never, null as never);
    expect(copy.uniforms.opacity!.value).toBeCloseTo(VIEW_ALPHA.xray * 0.5, 6);
    // What a deck's cut and one texture alone put their own lines after (deck-shade.ts, only-texture.ts).
    for (const at of ['#include <clipping_planes_pars_vertex>', '#include <clipping_planes_vertex>']) expect(m.vertexShader).toContain(at);
    for (const at of ['#include <clipping_planes_pars_fragment>', '#include <clipping_planes_fragment>', '#include <colorspace_fragment>']) expect(m.fragmentShader).toContain(at);
  });
});

describe('Form in the view', () => {
  it('every part has the one gray and its lines, and Solid has its own back', async () => {
    const s = new ShipScene(noTextures);
    s.load(api.loadDesign(sampleBytes()));
    const solid = materials(s.object(1));
    s.setDisplay(FORM);
    await settle();
    const all = new Set([1, 2].flatMap((id) => materials(s.object(id))));
    expect(all.size).toBe(1);
    expect([...all][0]).toBeInstanceOf(THREE.ShaderMaterial);
    for (const id of [1, 2]) {
      expect(s.object(id)!.visible).toBe(true);
      expect(linesOf(bends(s, id)!.geometry)).toHaveLength(12);
    }
    // Pointed at and boxed as in Solid: what is behind stays behind.
    expect(picksThrough(FORM)).toBe(false);
    s.setDisplay(DEFAULT_DISPLAY);
    expect(materials(s.object(1))).toEqual(solid);
    expect(bends(s, 1)).toBeUndefined();
  });

  it('the lines go with a part that is moved, hidden or drawn again, and the wire and they take turns', async () => {
    const s = new ShipScene(noTextures);
    s.load(api.loadDesign(sampleBytes()));
    s.setDisplay(FORM);
    await settle();
    s.setPreview([1], [1, 0, 0, 5, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4);
    expect(bends(s, 1)!.matrix.elements[12]).toBe(5);
    s.setShown(new Set([1]));
    expect(bends(s, 1)!.visible).toBe(false);
    s.setShown(new Set());
    const was = bends(s, 2)!;
    redraw(s, api.applyEdit((s as unknown as { design: api.Design }).design, api.transformParts([2], [1, 0, 0, 1, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4)).design);
    await settle();
    expect(bends(s, 2)).not.toBe(was);
    expect(bends(s, 2)!.geometry.getAttribute('position')).toBe((s.object(2) as THREE.Mesh).geometry.getAttribute('position'));
    // No wire comes without a source; Form's lines don't stand in for it.
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    expect(bends(s, 2)).toBeUndefined();
    s.setDisplay(FORM);
    await settle();
    expect(bends(s, 2)).toBeTruthy();
  });

  it("edit mode's hidden faces have no lines, but for the edge of what still shows", async () => {
    const s = new ShipScene(noTextures);
    s.load(api.loadDesign(sampleBytes()));
    s.setDisplay(FORM);
    await settle();
    const toFace = s.drawnMaps(1)!.drawnToFace;
    s.setHiddenFaces(1, new Set([...new Set(Array.from(toFace))].filter((f) => f !== toFace[0])));
    await settle();
    expect(linesOf(bends(s, 1)!.geometry)).toHaveLength(4);
    s.setHiddenFaces(1, null);
    await settle();
    expect(linesOf(bends(s, 1)!.geometry)).toHaveLength(12);
  });

  it('a face the game draws nothing of, its image being clear, stays out, also when that is known later', async () => {
    let kind: 'clear' | null = null;
    const image = encodePng(2, 2, new Uint8Array(12).fill(90));
    const tex: TextureSource = { texture: () => new THREE.Texture(), clear: () => {}, alpha: () => kind };
    const s = new ShipScene(tex);
    s.load(api.applyEdits(api.newDesign('spacecraft', 'Clear'), [
      api.setPaletteSlot(3, { texLibId: 0, image, imageName: 'clear' }),
      api.addPartOfType('Hull', { faces: api.box([-1, -1, -1], [1, 1, 1]) }),
      api.setFaceAttributes(1, [0], { texIndex: 3 } as never),
    ]).design);
    s.setDisplay(FORM);
    await settle();
    const drawn = (): number => materials(s.object(1)).filter((m) => m.visible).length;
    const all = drawn();
    kind = 'clear';
    s.refreshAlpha();
    await settle();
    expect(drawn()).toBe(all - 1);
    // The five other sides: the clear one's edges are theirs too.
    expect(linesOf(bends(s, 1)!.geometry)).toHaveLength(12);
  });

  it('X-Ray and face orientation go with it, and the game\'s side keeps its colors', async () => {
    const s = new ShipScene(noTextures);
    s.load(api.loadDesign(sampleBytes()));
    s.setDisplay({ shading: 'form', xray: true, faceOrientation: true });
    await settle();
    for (const m of materials(s.object(1))) expect([m.transparent, m.depthWrite, m.side]).toEqual([true, false, THREE.DoubleSide]);
    expect(bends(s, 1)).toBeTruthy();
    expect(s.overlays.getObjectByName('back of part 1')).toBeTruthy();
    s.setDisplay(FORM);
    const kindOf = new THREE.MeshBasicMaterial();
    const game: GameDrawer = {
      wants: () => new Set([2]),
      draw: (d, id) => {
        const { geometry, maps } = partGeometry(questions.drawPart({ design: d, companion: api.EMPTY_COMPANION }, id)!);
        return { geometry, material: kindOf, maps, thin: false };
      },
      follow: () => {},
    };
    s.setGameDrawer(game);
    await settle();
    expect(materials(s.object(2)).every((m) => m === kindOf)).toBe(true);
    expect(bends(s, 2)).toBeUndefined();
  });
});

describe('the previews in Form', () => {
  const answer = () => ({
    ok: true as const, removed: [], added: [], notes: [], triangles: 1,
    parts: [{ id: 1, positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]), normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]) }],
  });
  const drawnWith = (g: THREE.Object3D): string[] => {
    const out: string[] = [];
    g.traverse((o) => {
      if (o instanceof THREE.Mesh || o instanceof THREE.LineSegments) out.push((o.material as THREE.Material).type);
    });
    return out;
  };

  it("a tool's preview is drawn as the ship is, and again when the look changes under it", () => {
    const s = new ShipScene(noTextures);
    s.load(api.loadDesign(sampleBytes()));
    const p = new ToolPreview((ids) => s.hideParts(ids));
    s.overlays.add(p.group);
    s.setDisplay(FORM);
    p.show(answer());
    expect(drawnWith(p.group)).toEqual(['ShaderMaterial', 'LineBasicMaterial']);
    s.setDisplay(DEFAULT_DISPLAY);
    expect(drawnWith(p.group)).toEqual(['MeshLambertMaterial', 'LineBasicMaterial']);
    expect(s.object(1)!.visible).toBe(false); // what it draws anew stays hidden in the ship
    p.show(null);
    s.setDisplay(FORM);
    expect(p.group.children).toHaveLength(0);
    p.dispose();
  });

  it("the loft's takes the look there is when it comes into the view, and each after", () => {
    const s = new ShipScene(noTextures);
    s.load(api.loadDesign(sampleBytes()));
    s.setDisplay(FORM);
    const p = new LoftPreview();
    s.overlays.add(p.group);
    p.show(api.box([0, 0, 0], [2, 3, 4]) as api.Face[]);
    expect(drawnWith(p.group)).toEqual(['ShaderMaterial', 'LineBasicMaterial']);
    expect(p.triangles).toBe(12);
    s.setDisplay(DEFAULT_DISPLAY);
    expect(drawnWith(p.group)).toEqual(['MeshLambertMaterial', 'LineBasicMaterial']);
    expect(p.triangles).toBe(12);
    s.overlays.remove(p.group);
    p.dispose();
  });

  it("the loft's of a plain form is drawn as the part is, in Solid and in Form", () => {
    const s = new ShipScene(noTextures);
    s.load(api.loadDesign(sampleBytes()));
    const p = new LoftPreview();
    s.overlays.add(p.group);
    p.show(api.box([0, 0, 0], [2, 3, 4]) as api.Face[], true);
    const mesh = p.group.children[0]!.children[0] as THREE.Mesh;
    expect(mesh.material).toBeInstanceOf(PaintedMaterial);
    // Without the paint attribute a face would be black.
    expect(Object.keys(mesh.geometry.attributes)).toEqual(expect.arrayContaining(['position', 'normal', PAINT_ATTRIBUTE, GLOW_ATTRIBUTE, SHINE_ATTRIBUTE]));
    expect(p.group.children[0]!.children).toHaveLength(1);
    s.setDisplay(FORM);
    expect(drawnWith(p.group)).toEqual(['ShaderMaterial', 'LineBasicMaterial']);
    s.setDisplay({ ...DEFAULT_DISPLAY, shading: 'wireframe' });
    expect(drawnWith(p.group)).toEqual(['MeshLambertMaterial', 'LineBasicMaterial']);
    s.setDisplay(DEFAULT_DISPLAY);
    expect(p.group.children[0]!.children).toHaveLength(1);
    s.overlays.remove(p.group);
    p.dispose();
  });
});

describe('the command Form', () => {
  it('turns it on, and Solid on again; the look is kept as the others are', () => {
    expect(toggled(DEFAULT_DISPLAY, 'form')).toEqual(FORM);
    expect(toggled(toggled(DEFAULT_DISPLAY, 'wireframe'), 'form')).toEqual(FORM);
    expect(displayOf({ shading: 'form' })).toEqual(FORM);
    expect(isDisplayState(FORM)).toBe(true);
    const r = new ActionRegistry({ status: () => undefined, busy: () => true });
    let display: DisplayState = DEFAULT_DISPLAY;
    const view = { scene: { ids: () => [], get display() { return display; }, setDisplay: (s: DisplayState) => void (display = s) }, viewport: { invalidate: () => undefined }, tellView: () => undefined, userActed: () => undefined };
    registerViewActions(r, view as never);
    expect(r.run('view.form', 'object')).toBe(true);
    expect(display).toEqual(FORM);
    expect(r.run('view.form', 'edit')).toBe(true);
    expect(display).toEqual(DEFAULT_DISPLAY);
  });
});
