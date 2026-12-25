// SPDX-License-Identifier: MIT
// The projection gizmo (Surface B Task 5): a drag previews the projection with no edit, the release applies one
// projectUV, Box shows a square a side, Esc during a drag puts it back with no edit, and on a picture the size stops
// where the faces would leave it (R29).
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { EVEN_PX } from '../src/renderer/view/handles';
import { facePoints, imageShapes, pictureMinSize, pictureStop, ProjectionGizmo, repeatFt } from '../src/renderer/surface/projection-gizmo';
import { rigDesign } from './helpers/uv-rig';
import { opOf, pictureRig, steppedHost } from './helpers/uv-menus';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';

/** A top view: x right, y up the screen, 10 px a foot, centered at (300, 300). */
const project = (p: api.Vec3): [number, number] => [300 + p[0] * 10, 300 - p[1] * 10];

function rig(d: api.Design, companion: api.Companion = api.EMPTY_COMPANION, schedule?: (fn: () => void) => () => void) {
  const host = steppedHost(d, companion);
  const said: string[] = [];
  const previews: (api.Design | null)[] = [];
  const scene: { part: number; d: api.Design | null }[] = [];
  const overlays = new THREE.Group();
  const ctx = {
    session: { host },
    status: (t: string) => void said.push(t),
    view: { scene: { overlays }, viewport: { project, invalidate: () => undefined, feetPerPixelAt: () => 0.1 } },
  };
  const g = new ProjectionGizmo(ctx as never, { preview: (x) => void previews.push(x), scenePreview: (part, x) => void scene.push({ part, d: x && ({ parts: structuredClone(x.parts.map((p) => ({ id: p.id, faces: p.faces }))) } as unknown as api.Design) }), ...(schedule ? { schedule } : {}) });
  return { host, said, previews, scene, g, overlays };
}

describe('the projection gizmo', () => {
  it('dragging re-projects live and commits once on release', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    const faces = [{ part: r0.a, faces: [0, 1] }];
    r.g.start('plane', faces, 'base');
    await r.g.settled();
    expect(r.g.active).toBe(true);
    expect(r.overlays.children).toContain(r.g.group);
    // Applied as chosen: one step, one projectUV (review I2).
    expect(r.host.history).toHaveLength(1);
    const p0 = r.g.projection!;
    const c = project(p0.center);
    // The outer circle sizes it: pressed on it, dragged out to twice as far.
    expect(r.g.press([c[0] + EVEN_PX, c[1]])).toBe(true);
    expect(r.g.move([c[0] + EVEN_PX * 1.5, c[1]])).toBe(true);
    expect(r.g.move([c[0] + EVEN_PX * 2, c[1]])).toBe(true);
    // Each move is previewed on the page: no edit during the drag.
    expect(r.g.previews).toBe(2);
    expect(r.previews.filter((x) => x !== null)).toHaveLength(2);
    expect(r.host.sent).toHaveLength(1);
    expect(r.host.amends).toHaveLength(0);
    expect(r.g.projection!.size as number).toBeCloseTo((p0.size as number) * 2, 6);
    // The release makes the same step again: still one undo step, one projectUV with the projection placed.
    expect(await r.g.release()).toBe(true);
    expect(r.host.history).toHaveLength(1);
    expect(r.host.amends).toHaveLength(1);
    expect(r.host.sent[0]!.label).toBe(TEXT.surface.uv.projection.step(TEXT.surface.uv.projection.kinds.plane));
    const e = opOf(r.host.sent[0]!.edits[0]!);
    expect(e.op).toBe('projectUV');
    expect(e.args[0]).toEqual(faces);
    expect((e.args[1] as api.HandProjection).size as number).toBeCloseTo((p0.size as number) * 2, 6);
    expect(e.args[2]).toEqual({ layer: 'base' });
    // The preview is put away once applied.
    expect(r.previews.at(-1)).toBeNull();
    // An arrow moves it; two releases in quick succession still make the one step (review M3: one after another).
    const c1 = project(r.g.projection!.center);
    const hit = [[c1[0] + 40, c1[1]], [c1[0], c1[1] - 40], [c1[0] + 30, c1[1] - 30]].find((px) => r.g.hitAt(px as never)?.tool === 'move');
    expect(hit, 'an arrow on screen').toBeDefined();
    r.g.press(hit as never);
    r.g.move([hit![0]! + 20, hit![1]! - 20]);
    const one = r.g.release();
    r.g.press(hit as never);
    r.g.move([hit![0]! + 30, hit![1]! - 30]);
    const two = r.g.release();
    expect(await one).toBe(true);
    expect(await two).toBe(true);
    expect(r.host.history).toHaveLength(1);
    expect(r.host.amends).toHaveLength(3);
    expect(opOf(r.host.sent[0]!.edits[0]!).args[1]).not.toEqual(e.args[1]);
  });

  it('a drag redraws the picked faces in the view with the previewed UVs; nothing is edited', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    const faces = [{ part: r0.a, faces: [0, 1] }];
    r.g.start('plane', faces, 'base');
    await r.g.settled();
    const before = api.saveDesign(r.host.design);
    const c = project(r.g.projection!.center);
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX * 3, c[1]]);
    // The part is drawn in the 3D view as the previewed design has it: its faces at the projection's new UVs.
    const shown = r.scene.filter((x) => x.d !== null);
    expect(shown.map((x) => x.part)).toEqual([r0.a]);
    const want = api.applyEdit(r.host.design, api.projectUV(faces, r.g.projection!, { layer: 'base' })).design;
    const uvs = (d: api.Design) => JSON.stringify(d.parts.find((p) => p.id === r0.a)!.faces.map((f) => f.tris.flat().map((v) => v.uv)));
    expect(uvs(shown[0]!.d!)).toBe(uvs(want));
    expect(uvs(shown[0]!.d!)).not.toBe(uvs(r.host.design));
    // Nothing edited during the drag.
    expect(Buffer.from(api.saveDesign(r.host.design)).equals(Buffer.from(before))).toBe(true);
    expect(r.host.amends).toHaveLength(0);
    // The release: the part's own drawing back (the step now draws it).
    await r.g.release();
    expect(r.scene.at(-1)).toEqual({ part: r0.a, d: null });
  });

  it('Enter applies the projection as placed', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    const faces = [{ part: r0.b }];
    r.g.start('cylinder', faces, 'base');
    const p0 = r.g.projection!;
    expect(r.g.key({ code: 'Enter' })).toBe(true);
    await r.g.settled();
    expect(r.g.active).toBe(false);
    expect(r.host.history).toHaveLength(1);
    expect(opOf(r.host.sent[0]!.edits[0]!)).toEqual({ op: 'projectUV', args: [faces, p0, { layer: 'base' }] });
    expect(api.facesOf(r.host.design, r0.b)).not.toEqual(api.facesOf(r0.d, r0.b));
    expect(r.said.at(-1)).toBe(TEXT.surface.uv.projection.kept);
  });

  it('Box shows three planes', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    const faces = [{ part: r0.b }];
    r.g.start('box', faces, 'base');
    expect(r.g.planes).toBe(3);
    r.g.start('plane', faces, 'base');
    expect(r.g.planes).toBe(1);
    r.g.start('cylinder', faces, 'base');
    expect(r.g.planes).toBe(0);
    r.g.start('sphere', faces, 'base');
    expect(r.g.planes).toBe(0);
    // Each start applies as chosen, each its own step (review N1).
    await r.g.settled();
    expect(r.host.sent.map((x) => (opOf(x.edits[0]!).args[1] as api.HandProjection).kind)).toEqual(['box', 'plane', 'cylinder', 'sphere']);
  });

  it('Esc cancels with no edit', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    const bytes = api.saveDesign(r0.d);
    r.g.start('cylinder', [{ part: r0.b }], 'base');
    await r.g.settled();
    const p0 = r.g.projection!;
    const c = project(p0.center);
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX * 3, c[1]]);
    expect(r.g.key({ code: 'Escape' })).toBe(true);
    // The drag is put back, the previews with it, and the drag sent nothing.
    expect(r.g.projection).toEqual(p0);
    expect(r.previews.at(-1)).toBeNull();
    expect(r.scene.at(-1)).toEqual({ part: r0.b, d: null });
    expect(await r.g.release()).toBe(false);
    expect(r.host.amends).toHaveLength(0);
    // Esc again takes the projection back: its step undone, the design as it was, the gizmo gone.
    expect(r.g.key({ code: 'Escape' })).toBe(true);
    await new Promise((res) => setTimeout(res, 0));
    await r.g.settled();
    expect(r.g.active).toBe(false);
    expect(r.overlays.children).not.toContain(r.g.group);
    expect(r.host.history).toHaveLength(0);
    expect(Buffer.from(api.saveDesign(r.host.design)).equals(Buffer.from(bytes))).toBe(true);
    expect(r.said.at(-1)).toBe(TEXT.surface.uv.projection.reverted);
  });

  it("on a picture alone on its slot the size handle goes past its edge and says it repeats (owner's R29 ruling)", async () => {
    const pic = pictureRig(false);
    const r = rig(pic.d, pic.companion);
    const faces = [{ part: pic.a, faces: [0] }];
    r.g.start('plane', faces, 'base');
    const p0 = r.g.projection!;
    const [min] = pictureMinSize(p0, facePoints(pic.d, faces));
    const c = project(p0.center);
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX / 4, c[1]]);
    expect(r.g.projection!.size as number).toBeLessThan(min * 0.5);
    expect(r.said.at(-1)).toBe(TEXT.surface.uv.projection.repeats);
  });

  it("on a picture on a shared sheet the size handle stops where the faces would leave it (R29)", async () => {
    const pic = pictureRig(false, true);
    const r = rig(pic.d, pic.companion);
    const faces = [{ part: pic.a, faces: [0] }];
    r.g.start('plane', faces, 'base');
    const p0 = r.g.projection!;
    // It starts at the smallest size that keeps the face inside one repeat.
    const [min] = pictureMinSize(p0, facePoints(pic.d, faces));
    expect(p0.size as number).toBeCloseTo(min, 9);
    const c = project(p0.center);
    // Dragged in to a quarter: it stops at that size, and says so.
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX / 4, c[1]]);
    expect(r.g.projection!.size as number).toBeCloseTo(min, 9);
    expect(r.said.at(-1)).toBe(TEXT.surface.uv.projection.atEdge);
    await r.g.release();
    // The face's UVs stay inside the picture.
    const uvs = api.facesOf(r.host.design, pic.a)[0]!.tris.flat().map((v) => v.uv);
    for (const [u, v] of uvs) {
      expect(u).toBeGreaterThanOrEqual(-1e-6);
      expect(u).toBeLessThanOrEqual(1 + 1e-6);
      expect(v).toBeGreaterThanOrEqual(-1e-6);
      expect(v).toBeLessThanOrEqual(1 + 1e-6);
    }
    // Out to twice the size it goes freely.
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX * 2, c[1]]);
    expect(r.g.projection!.size as number).toBeCloseTo(min * 2, 6);
  });

  /** A 8 x 0.5 ft sign panel facing up on slot 4, whose image is w x h px (a library texture's id in place of it), listed whole or as a piece. */
  const signRig = (w: number, h: number, o: { library?: number; rect?: readonly number[] } = {}) => {
    let d = api.applyEdit(api.newDesign('spacecraft', 'Sign'), api.addPartOfType('Mesh', { faces: api.mesh([[0, 0, 0], [8, 0, 0], [8, 0.5, 0], [0, 0.5, 0]], [[0, 1, 2, 3]]) })).design;
    const id = d.parts.at(-1)!.id;
    d = api.applyEdits(d, [
      api.setPaletteSlot(4, o.library === undefined ? { texLibId: 0, image: encodePng(w, h, new Uint8Array(w * h * 3).map((_, i) => (i * 37) % 251)), imageName: 'Sign' } : { texLibId: o.library, image: null, imageName: null }),
      api.setFaceAttributes(id, 'all', { texIndex: 4 }),
      api.setUVs({ part: id, face: 0 }, api.facesOf(d, id)[0]!.tris.flat().map((v): [number, number] => [0.01 + v.pos[0] * 0.001, 0.99 + v.pos[1] * 0.001])),
    ]).design;
    const companion = o.library === undefined ? { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32, dither: false, repeats: false, place: { slot: 4, ...(o.rect ? { rect: o.rect } : {}) } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion : api.EMPTY_COMPANION;
    return { d, companion, faces: [{ part: id, faces: [0] }] as api.UvSelection[], id };
  };
  /** The outline's sides, in feet: [across, up]. */
  const outline = (g: ProjectionGizmo): [number, number] => {
    const line = (g.group.children[0] as THREE.Group).children.find((c) => c.userData.plane) as THREE.LineLoop;
    const p = line.geometry.getAttribute('position');
    const side = (a: number, b: number): number => Math.hypot(p.getX(a) - p.getX(b), p.getY(a) - p.getY(b), p.getZ(a) - p.getZ(b));
    return [side(0, 1), side(1, 2)];
  };

  it("the frame has the image's own shape, and the faces show all of a picture of theirs (Surface C Task 13, F3)", async () => {
    for (const [w, h, rect, size] of [[1024, 64, undefined, 8], [2048, 64, undefined, 16], [300, 700, undefined, 8], [64, 64, undefined, 8], [512, 512, [0, 0, 256, 16], 8]] as const) {
      const s = signRig(w, h, rect ? { rect } : {});
      const shape = rect ? rect[2] / rect[3] : w / h;
      expect(imageShapes(s.d, s.companion, s.faces, 'base')).toEqual([shape]);
      const r = rig(s.d, s.companion);
      r.g.start('plane', s.faces, 'base');
      await r.g.settled();
      // The smallest repeat of the picture's shape that covers the 8 x 0.5 ft panel.
      expect(r.g.projection!.size, `${w} x ${h}`).toBeCloseTo(size, 6);
      expect(outline(r.g)[0]).toBeCloseTo(size, 4);
      expect(outline(r.g)[1]).toBeCloseTo(size / shape, 4);
      const uvs = api.facesOf(r.host.design, s.id)[0]!.tris.flat().map((v) => v.uv);
      const span = (k: 0 | 1) => Math.max(...uvs.map((q) => q[k])) - Math.min(...uvs.map((q) => q[k]));
      const [W, H] = rect ? [rect[2] / w, rect[3] / h] : [1, 1];
      expect(span(0) / W).toBeCloseTo(8 / size, 5);
      expect(span(1) / H).toBeCloseTo((0.5 * shape) / size, 5);
    }
    // A library texture's own shape; an effect's frame the same feet both ways.
    const lib = signRig(1, 1, { library: 121 });
    expect(imageShapes(lib.d, lib.companion, lib.faces, 'base')).toEqual([2]);
    expect(imageShapes(lib.d, lib.companion, lib.faces, 'effect')).toEqual([1]);
  });

  it('a size given as a pair is used as a pair: drawn, dragged and stopped in its own proportion', () => {
    const s = signRig(1024, 64);
    const pts = facePoints(s.d, s.faces);
    expect(repeatFt([8, 2], 16)).toEqual([8, 2]);
    expect(repeatFt(8, 16)).toEqual([8, 0.5]);
    const p = { kind: 'plane' as const, center: [4, 0.25, 0] as [number, number, number], axis: [0, 0, 1] as [number, number, number], size: [4, 1] as [number, number] };
    expect(pictureStop(p, pts, [16])).toEqual({ size: [8, 2], stopped: true });
    expect(pictureStop({ ...p, size: [12, 3] }, pts, [16])).toEqual({ size: [12, 3], stopped: false });
  });

  it('several pointer moves in one frame project once', async () => {
    const frames: (() => void)[] = [];
    const r0 = rigDesign();
    const r = rig(r0.d, api.EMPTY_COMPANION, (fn) => {
      frames.push(fn);
      return () => void frames.splice(frames.indexOf(fn), 1);
    });
    r.g.start('plane', [{ part: r0.a, faces: [0, 1] }], 'base');
    await r.g.settled();
    const p0 = r.g.projection!;
    const c = project(p0.center);
    r.g.press([c[0] + EVEN_PX, c[1]]);
    for (const k of [1.2, 1.5, 2]) r.g.move([c[0] + EVEN_PX * k, c[1]]);
    // The handles follow every move; the projection waits for the frame.
    expect(r.g.previews).toBe(0);
    expect(frames).toHaveLength(1);
    frames.splice(0)[0]!();
    expect(r.g.previews).toBe(1);
    // It was previewed where the pointer ended, not at the first move.
    expect(r.g.projection!.size as number).toBeCloseTo((p0.size as number) * 2, 6);
    expect(r.previews.filter((x) => x !== null)).toHaveLength(1);
    // A move, then the release before the frame: previewed as it is released, and nothing is previewed late.
    r.g.move([c[0] + EVEN_PX * 3, c[1]]);
    expect(frames).toHaveLength(1);
    await r.g.release();
    expect(frames).toHaveLength(0);
    expect(r.g.previews).toBe(2);
    expect((opOf(r.host.sent[0]!.edits[0]!).args[1] as api.HandProjection).size as number).toBeCloseTo((p0.size as number) * 3, 6);
  });

  it('a move and the release in one frame: the faces show the placing released, before the edit is sent', async () => {
    const r0 = rigDesign();
    const frames: (() => void)[] = [];
    const r = rig(r0.d, api.EMPTY_COMPANION, (fn) => {
      frames.push(fn);
      return () => void frames.splice(frames.indexOf(fn), 1);
    });
    const faces = [{ part: r0.a, faces: [0, 1] }];
    const uvs = (d: api.Design) => JSON.stringify(d.parts.find((p) => p.id === r0.a)!.faces.map((f) => f.tris.flat().map((v) => v.uv)));
    r.g.start('plane', faces, 'base');
    await r.g.settled();
    const c = project(r.g.projection!.center);
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX * 1.5, c[1]]);
    frames.shift()!();
    expect(r.g.previews).toBe(1);
    r.g.move([c[0] + EVEN_PX * 2.5, c[1]]);
    const done = r.g.release();
    // Drawn at once, before any reply, and no frame is left to draw it again.
    expect(r.g.previews).toBe(2);
    const want = api.applyEdit(r0.d, api.projectUV(faces, r.g.projection!, { layer: 'base' })).design;
    expect(uvs(r.scene.filter((x) => x.d !== null).at(-1)!.d!)).toBe(uvs(want));
    expect(frames).toHaveLength(0);
    await done;
    expect(r.scene.at(-1)).toEqual({ part: r0.a, d: null });
    // A release whose last move is drawn already draws nothing more.
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX * 1.2, c[1]]);
    frames.shift()!();
    const n = r.g.previews;
    await r.g.release();
    expect(r.g.previews).toBe(n);
  });

  it('another design opening while Esc waits for the reply leaves no step kept for the one before', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    r.g.start('plane', [{ part: r0.a, faces: [0, 1] }], 'base');
    await r.g.settled();
    expect(r.g.keptSteps).toBe(1);
    const back = r.g.revert();
    (r.g as unknown as { ctx: { session: { host: unknown } } }).ctx.session.host = steppedHost(r0.d, api.EMPTY_COMPANION);
    await back;
    expect(r.g.keptSteps).toBe(0);
    // The other design's host took no undo: the first one's step stands where it was made.
    expect(r.host.history).toHaveLength(1);
  });

  it("another session's reply leaves this drag's preview up", async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    // The first session's send is still on its way when the second starts and its drag is held.
    r.g.start('plane', [{ part: r0.a }], 'base');
    r.g.start('box', [{ part: r0.b }], 'base');
    const c = project(r.g.projection!.center);
    expect(r.g.press([c[0] + EVEN_PX, c[1]])).toBe(true);
    r.g.move([c[0] + EVEN_PX * 2, c[1]]);
    expect(r.scene.at(-1)!.d).not.toBeNull();
    await r.g.settled();
    // Both sends were answered, and the held drag still shows.
    expect(r.host.sent).toHaveLength(2);
    expect(r.scene.at(-1)!.d).not.toBeNull();
    expect(r.previews.at(-1)).not.toBeNull();
    await r.g.release();
    expect(r.previews.at(-1)).toBeNull();
  });

  it("another design opening ends the session: the drag held is dropped, its release sends nothing, and the previews go", async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    r.g.start('plane', [{ part: r0.a }], 'base');
    await r.g.settled();
    const c = project(r.g.projection!.center);
    expect(r.g.press([c[0] + EVEN_PX, c[1]])).toBe(true);
    r.g.move([c[0] + EVEN_PX * 2, c[1]]);
    const sent = r.host.sent.length;
    // The workspace's swap handler puts the gizmo away.
    r.g.cancel();
    expect(r.g.active).toBe(false);
    expect(await r.g.release()).toBe(false);
    expect(r.host.sent).toHaveLength(sent);
    expect(r.host.amends).toHaveLength(0);
    expect(r.previews.at(-1)).toBeNull();
  });

  it('ending a session drops its version', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    r.g.start('plane', [{ part: r0.a }], 'base');
    await r.g.settled();
    expect(r.g.keptSteps).toBe(1);
    r.g.keep();
    await r.g.settled();
    expect(r.g.keptSteps).toBe(0);
    // Taking the projection back still finds its step: Esc reads it before the session goes.
    r.g.start('plane', [{ part: r0.a }], 'base');
    await r.g.settled();
    r.g.key({ code: 'Escape' });
    await new Promise((res) => setTimeout(res, 0));
    expect(r.said.at(-1)).toBe(TEXT.surface.uv.projection.reverted);
    expect(r.g.keptSteps).toBe(0);
  });

  it('a projection chosen while the last one is still being sent gets its own step (review N1)', async () => {
    for (const wait of [false, true]) {
      const r0 = rigDesign();
      const r = rig(r0.d);
      r.g.start('plane', [{ part: r0.a }], 'base');
      // The first send already on its way (or only queued) when the second projection is chosen.
      if (wait) await Promise.resolve();
      r.g.start('box', [{ part: r0.b }], 'base');
      await r.g.settled();
      expect(r.host.history, `wait ${wait}`).toHaveLength(2);
      expect(r.host.amends).toHaveLength(0);
      expect(r.host.sent.map((x) => [opOf(x.edits[0]!).args[0], (opOf(x.edits[0]!).args[1] as api.HandProjection).kind])).toEqual([[[{ part: r0.a }], 'plane'], [[{ part: r0.b }], 'box']]);
      // A drag of the second session amends its own step only.
      const c = project(r.g.projection!.center);
      r.g.press([c[0] + EVEN_PX, c[1]]);
      r.g.move([c[0] + EVEN_PX * 2, c[1]]);
      await r.g.release();
      expect(r.host.history).toHaveLength(2);
      expect((opOf(r.host.sent[0]!.edits[0]!).args[1] as api.HandProjection).kind).toBe('plane');
      expect((opOf(r.host.sent[1]!.edits[0]!).args[1] as api.HandProjection).kind).toBe('box');
    }
  });

  it('Esc after another step leaves the projection and says so (review N2)', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    r.g.start('plane', [{ part: r0.a }], 'base');
    await r.g.settled();
    await r.host.edit('Other', [api.setFaceAttributes(r0.b, [0], { opacity: 0.5 })]);
    expect(r.g.key({ code: 'Escape' })).toBe(true);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.history).toHaveLength(2);
    expect(r.said.at(-1)).toBe(TEXT.surface.uv.projection.notReverted);
  });

  it('a preview refused mid-drag clears the 3D preview (review N5)', async () => {
    const r0 = rigDesign();
    const r = rig(r0.d);
    r.g.start('plane', [{ part: r0.a }], 'base');
    await r.g.settled();
    const c = project(r.g.projection!.center);
    r.g.press([c[0] + EVEN_PX, c[1]]);
    r.g.move([c[0] + EVEN_PX * 2, c[1]]);
    expect(r.scene.at(-1)!.d).not.toBeNull();
    // The part gone under the drag: core refuses the preview.
    r.host.design = api.applyEdit(r.host.design, api.deletePart(r0.a)).design;
    r.g.move([c[0] + EVEN_PX * 3, c[1]]);
    expect(r.scene.at(-1)).toEqual({ part: r0.a, d: null });
    expect(r.previews.at(-1)).toBeNull();
  });
});
