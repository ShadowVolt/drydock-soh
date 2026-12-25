// SPDX-License-Identifier: MIT
// The island under the pointer in the UV editor, outlined in the 3D view (Surface B Task 4), Sync on or off.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { LineMaterial } from 'three/examples/jsm/lines/LineMaterial.js';
import { UvHover, HOVER_LINE_PX, HOVER_GROUP_ORDER } from '../src/renderer/view/uv-hover';
import { SELECTION_OUTLINE_ORDER } from '../src/renderer/view/viewport';
import { VIEW_COLOURS } from '../src/renderer/theme';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { UvEditor } from '../src/renderer/surface/uv-editor';
import { CornerGrid, faceAt, islandOf } from '../src/renderer/surface/uv-pick';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigDesign, rigHost, rigOpen, ROW_PICKED } from './helpers/uv-rig';

describe("the UV editor's hover in 3D", () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('hovering an island outlines its faces in 3D, sync on or off', async () => {
    const { d, a } = rigDesign();
    const host = rigHost(d);
    const edit = fakeEdit(a);
    edit.sel.setMany(api.facesOf(d, a).map((_, i) => i), 'replace');
    const w = rigCtx(host, edit);
    const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => [a], ctrl: () => false, status: () => undefined });
    const group = new THREE.Group();
    let drawn = 0;
    const hover = new UvHover({ group, invalidate: () => void drawn++ });
    const s = manualSchedule();
    const ed = new UvEditor(w.ctx, new FakeEl('div') as unknown as HTMLElement, pick, { renderer: () => new CountingRenderer(), schedule: s.schedule, hover, ...ROW_PICKED, ...rigOpen(host) });
    await new Promise((res) => setTimeout(res, 0));
    expect(group.children).toContain(hover.group);
    for (const sync of [false, true]) {
      ed.sync = sync;
      await new Promise((res) => setTimeout(res, 0));
      // Over face 0's first triangle: its island's faces outlined, each face's outline as many edges as it has.
      const sf = ed.view.faces[0]!;
      const mid = [0, 1].map((k) => (sf.uvs[0]![k]! + sf.uvs[1]![k]! + sf.uvs[2]![k]!) / 3) as [number, number];
      ed.hoverAt(ed.uvCanvas.toPx(mid));
      // The face the editor finds there (the topmost: islands laid By Facing overlap), and its island's faces' outlines.
      const top = faceAt(ed.view, new CornerGrid(ed.view), ed.uvCanvas, ed.uvCanvas.toPx(mid))!;
      const isl = islandOf(ed.view, ed.islands, top)!;
      expect(isl).not.toBeNull();
      const want = ed.view.faces.filter((f) => isl.faces.includes(f.face)).reduce((n, f) => n + f.outline.length, 0);
      expect(hover.edges).toBe(want);
      expect(want).toBeGreaterThan(0);
      // The same island again draws nothing new; off every island, the outline goes.
      const n = drawn;
      ed.hoverAt(ed.uvCanvas.toPx(mid));
      expect(drawn).toBe(n);
      ed.hoverAt([-500, -500]);
      expect(hover.edges).toBe(0);
    }
    // The lines are in world space, on the face corners.
    hover.show([{ pos: [[0, 0, 0], [1, 0, 0], [1, 1, 0]], outline: [[0, 1], [1, 2], [2, 0]] }], 'k');
    expect(hover.edges).toBe(3);
    ed.dispose();
    expect(group.children).not.toContain(hover.group);
  });
});

const TRI: { pos: [number, number, number][]; outline: [number, number][] } = { pos: [[0, 0, 0], [1, 0, 0], [1, 1, 0]], outline: [[0, 1], [1, 2], [2, 0]] };

describe('the hover outline stands out in the 3D view', () => {
  const make = () => {
    const group = new THREE.Group();
    let drawn = 0;
    const hover = new UvHover({ group, invalidate: () => void drawn++ });
    return { group, hover, drawn: () => drawn };
  };

  it("is the editor's hover color with a dark edge, not the selection's amber", () => {
    const { hover } = make();
    const m = hover.lines.material as LineMaterial;
    expect(m.color.getHex()).toBe(VIEW_COLOURS.uvHovered);
    expect(m.color.getHex()).not.toBe(VIEW_COLOURS.pointSelected);
    expect(hover.casing.material.color.getHex()).toBe(VIEW_COLOURS.uvHoveredCasing);
  });

  it('draws after the selection outline and the edit overlay, over the depth buffer, in the transparent pass', () => {
    const { hover } = make();
    // three sorts by the nearest Group's renderOrder first, then the object's own: the group must beat the viewport's outlines.
    expect(hover.group).toBeInstanceOf(THREE.Group);
    expect(hover.group.renderOrder).toBe(HOVER_GROUP_ORDER);
    expect(HOVER_GROUP_ORDER).toBeGreaterThan(SELECTION_OUTLINE_ORDER);
    expect(hover.casing.renderOrder).toBeLessThan(hover.lines.renderOrder);
    for (const l of [hover.lines, hover.casing]) {
      const m = l.material as LineMaterial;
      expect(m.depthTest).toBe(false);
      expect(m.depthWrite).toBe(false);
      // The transparent list draws after the opaque one whatever the order, so the lines must be in it.
      expect(m.transparent).toBe(true);
    }
  });

  it('has a width in screen pixels, not feet, so a sliver face still shows', () => {
    const { hover } = make();
    const m = hover.lines.material as LineMaterial;
    expect(m.worldUnits).toBe(false);
    expect(m.linewidth).toBe(HOVER_LINE_PX);
    expect(HOVER_LINE_PX).toBeGreaterThanOrEqual(3);
    const c = hover.casing.material;
    expect(c.worldUnits).toBe(false);
    expect(c.linewidth).toBeGreaterThan(m.linewidth);
  });

  it('the same island again rebuilds nothing; another one does; null clears', () => {
    const { hover, drawn } = make();
    hover.show([TRI], 'a');
    const g = hover.lines.geometry;
    const n = drawn();
    expect(hover.edges).toBe(3);
    hover.show([TRI], 'a');
    expect(hover.lines.geometry).toBe(g);
    expect(drawn()).toBe(n);
    hover.show([TRI, TRI], 'b');
    expect(hover.lines.geometry).not.toBe(g);
    expect(hover.edges).toBe(6);
    expect(hover.casing.geometry).toBe(hover.lines.geometry);
    hover.show(null);
    expect(hover.edges).toBe(0);
    expect(hover.group.visible).toBe(false);
  });

  it('dispose frees the geometry and both materials and leaves the group', () => {
    const { group, hover } = make();
    hover.show([TRI], 'a');
    const freed: string[] = [];
    hover.lines.geometry.addEventListener('dispose', () => freed.push('geometry'));
    hover.lines.material.addEventListener('dispose', () => freed.push('lines'));
    hover.casing.material.addEventListener('dispose', () => freed.push('casing'));
    hover.dispose();
    expect(freed.sort()).toEqual(['casing', 'geometry', 'lines']);
    expect(group.children).not.toContain(hover.group);
  });
});
