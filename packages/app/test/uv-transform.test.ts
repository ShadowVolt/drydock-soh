// SPDX-License-Identifier: MIT
// G, R and S in the UV editor (Surface B Task 4): the 3D view's modal keys in the UV plane, a preview per pointer move
// and one edit at the release; live unwrap when the corners dragged are pinned.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { UvEditor } from '../src/renderer/surface/uv-editor';
import { liveNote } from '../src/renderer/surface/uv-editor';
import { previewEdit, UvTransformRun, type UvMove } from '../src/renderer/surface/uv-transform';
import { KEYMAP } from '../src/shared/keys';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigDesign, rigHost, rigOpen, ROW_PICKED } from './helpers/uv-rig';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';

const key = (code: string, m: { shift?: boolean; ctrl?: boolean } = {}) => ({ code, ctrlKey: m.ctrl ?? false, shiftKey: m.shift ?? false, altKey: false, metaKey: false, preventDefault: () => undefined });

/** A run of `mode` on a 100 px a UV unit canvas, pivot at UV (0.5, 0.5) drawn at px (50, 50), the pointer starting at (60, 50). */
function run(mode: 'move' | 'rotate' | 'scale', aspect?: number) {
  const previews: (UvMove | null)[] = [];
  const commits: UvMove[] = [];
  const r = new UvTransformRun({
    mode, pivot: [0.5, 0.5], pivotPx: [50, 50], startPx: [60, 50], uvPerPx: 0.01, ...(aspect === undefined ? {} : { aspect }), keymap: () => KEYMAP,
    preview: (t) => void previews.push(t), commit: async (t) => void commits.push(t), status: () => undefined, ended: () => undefined,
  });
  return { r, previews, commits };
}

/** An editor over the rig's first part, its faces picked at Faces level. */
async function editorRig(companion?: api.Companion, design?: api.Design) {
  const r0 = rigDesign();
  const d = design ?? r0.d;
  const a = r0.a;
  const host = rigHost(d, companion);
  const edit = fakeEdit(a);
  edit.sel.setMany(api.facesOf(d, a).map((_, i) => i), 'replace');
  const w = rigCtx(host, edit);
  // The window's session: a swap puts another host in it and tells every listener, as the window does.
  const states = new Set<() => void>();
  const session = (w.ctx as unknown as { session: { host: unknown; onState: (fn: () => void) => () => void } }).session;
  session.onState = (fn) => (states.add(fn), () => void states.delete(fn));
  const swap = (h: unknown): void => {
    session.host = h;
    for (const fn of [...states]) fn();
  };
  const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => [a], ctrl: () => false, status: () => undefined });
  const s = manualSchedule();
  const el = new FakeEl('div') as unknown as HTMLElement;
  const ed = new UvEditor(w.ctx, el, pick, { renderer: () => new CountingRenderer(), schedule: s.schedule, ...ROW_PICKED, ...rigOpen(host) });
  await Promise.resolve();
  s.flush();
  const area = (el as unknown as FakeEl).querySelector('.uv-area')!;
  const ev = (type: string, px: readonly [number, number], o: Record<string, unknown> = {}) => area.fire(type, { button: 0, clientX: px[0], clientY: px[1], shiftKey: false, ctrlKey: false, metaKey: false, ...o });
  return { d, a, host, edit, ed, el, area, ev, swap, said: w.said, flush: s.flush };
}

describe('G, R and S in the UV editor', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it("the islands' answer coming in during a move lights no island", async () => {
    const r = await editorRig();
    const sf = r.ed.view.faces[0]!;
    const px = r.ed.uvCanvas.toPx(sf.uvs[0]!);
    r.area.fire('pointerenter');
    r.ev('pointermove', px);
    // The next answer waits, so it lands after the move starts.
    let land!: () => void;
    const gate = new Promise<void>((res) => void (land = res));
    const real = r.host.uvIslands.bind(r.host);
    r.host.uvIslands = async (f, l) => (await gate, real(f, l));
    r.edit.sel.setMany([0], 'replace');
    await Promise.resolve();
    r.ed.clickAt(px, { shift: false, ctrl: false });
    expect(r.ed.startTransform('move')).toBe(true);
    const lit = (): unknown => (r.ed.uvCanvas as unknown as { hovered: number | null }).hovered;
    expect(lit()).toBeNull();
    land();
    await new Promise((res) => setTimeout(res, 0));
    expect(lit(), 'no island is lit while the corners move').toBeNull();
    r.ed.key({ code: 'Escape', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, preventDefault: () => undefined, target: null } as never);
  });

  it("another design opening drops a move under way: it commits nothing, on either design", async () => {
    const r = await editorRig();
    const sf = r.ed.view.faces[0]!;
    r.ed.clickAt(r.ed.uvCanvas.toPx(sf.uvs[0]!), { shift: false, ctrl: false });
    r.ev('pointermove', [30, 30]);
    expect(r.ed.startTransform('move')).toBe(true);
    r.ev('pointermove', [60, 30]);
    expect((r.el as unknown as FakeEl).classList.contains('uv-moving')).toBe(true);
    const other = rigHost(rigDesign().d);
    r.swap(other);
    expect((r.el as unknown as FakeEl).classList.contains('uv-moving')).toBe(false);
    // The release that comes after sends nothing, to the old host or the new.
    r.ev('pointermove', [90, 30]);
    r.ev('pointerdown', [90, 30]);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent).toEqual([]);
    expect(other.sent).toEqual([]);
  });

  it('G drags corners and commits one transformUV at release', async () => {
    const r = await editorRig();
    // Face 0's corners picked; G; three pointer moves: previews only, no edit.
    const sf = r.ed.view.faces[0]!;
    r.ed.clickAt(r.ed.uvCanvas.toPx(sf.uvs[0]!), { shift: false, ctrl: false });
    const picked = [...r.ed.picked];
    expect(picked.length).toBeGreaterThan(0);
    r.ev('pointermove', [40, 40]);
    expect(r.ed.startTransform('move')).toBe(true);
    for (const px of [[45, 40], [50, 42], [60, 40]] as const) r.ev('pointermove', px);
    expect(r.host.sent).toHaveLength(0);
    // The preview moved the corners in the canvas's faces, not in the design.
    r.ev('pointerdown', [60, 40]);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent).toHaveLength(1);
    const [e] = r.host.sent[0]!.edits;
    expect(r.host.sent[0]!.label).toBe(TEXT.surface.uv.steps.move);
    expect(e!.op).toBe('transformUV');
    const t = e!.args[1] as api.UvTransform;
    expect(t.target).toEqual({ corners: r.ed.view.sel.length ? expect.any(Array) : [] });
    expect((t.target as { corners: api.UvCornerRef[] }).corners).toHaveLength(picked.length);
    expect(t.offset![0]).toBeCloseTo(20 * r.ed.uvCanvas.uvPerPx[0], 9);
    expect(t.offset![1]).toBeCloseTo(0, 9);
    expect(t.keepLook).toBe(false);
  });

  it('X locks the move to U', () => {
    const { r, previews } = run('move');
    r.key(key('KeyX'));
    r.pointer([90, 20], { ctrl: false, shift: false });
    const t = previews.at(-1)!;
    expect(t.offset![0]).toBeCloseTo(0.3, 9);
    expect(t.offset![1]).toBe(0);
    // Y keeps it to V.
    r.key(key('KeyY'));
    r.pointer([90, 20], { ctrl: false, shift: false });
    expect(previews.at(-1)!.offset![0]).toBe(0);
    expect(previews.at(-1)!.offset![1]).toBeCloseTo(0.3, 9);
  });

  it('typed values move exactly', async () => {
    const { r, commits } = run('move');
    for (const k of ['KeyX', 'Digit0', 'Period', 'Digit2', 'Digit5', 'Enter']) r.key(key(k));
    await Promise.resolve();
    expect(commits).toEqual([{ mode: 'move', offset: [0.25, 0], pivot: [0.5, 0.5] }]);
    // A typed turn and resize too.
    const turn = run('rotate');
    for (const k of ['Digit9', 'Digit0', 'Enter']) turn.r.key(key(k));
    await Promise.resolve();
    expect(Math.abs(turn.commits[0]!.rotateDeg!)).toBeCloseTo(90, 9);
    const size = run('scale');
    for (const k of ['KeyY', 'Digit2', 'Enter']) size.r.key(key(k));
    await Promise.resolve();
    expect(size.commits[0]!.scale).toEqual([1, 2]);
  });

  it('on a 1:8 image G follows the pointer on both axes, snaps and types in UV; R carries the aspect; S goes by the screen', () => {
    // 100 px a UV unit up, 12.5 across.
    const g = run('move', 1 / 8);
    g.r.pointer([70, 30], { ctrl: false, shift: false });
    expect(g.previews.at(-1)!.offset![0]).toBeCloseTo(0.8, 9);
    expect(g.previews.at(-1)!.offset![1]).toBeCloseTo(0.2, 9);
    g.r.pointer([70, 30], { ctrl: true, shift: false });
    for (const x of g.previews.at(-1)!.offset!) expect(Math.abs(x * 64 - Math.round(x * 64))).toBeLessThan(1e-9);
    expect(g.previews.at(-1)!.offset![0]).toBeCloseTo(51 / 64, 9);
    for (const k of ['KeyX', 'Digit0', 'Period', 'Digit2', 'Digit5']) g.r.key(key(k));
    expect(g.previews.at(-1)!.offset).toEqual([0.25, 0]);
    // A quarter sweep on screen is a quarter turn, at the image's aspect; a square image says nothing of it.
    const t = run('rotate', 1 / 8);
    t.r.pointer([50, 40], { ctrl: false, shift: false });
    expect(t.previews.at(-1)!.rotateDeg).toBeCloseTo(90, 9);
    expect(t.previews.at(-1)!.aspect).toBe(1 / 8);
    expect('aspect' in run('rotate').previews[0]!).toBe(false);
    const s = run('scale', 1 / 8);
    s.r.pointer([50, 30], { ctrl: false, shift: false });
    expect(s.previews.at(-1)!.scale).toEqual([2, 2]);
  });

  it('Esc cancels with no edit', async () => {
    const { r, previews, commits } = run('move');
    r.pointer([80, 50], { ctrl: false, shift: false });
    r.key(key('Escape'));
    await Promise.resolve();
    expect(commits).toEqual([]);
    expect(previews.at(-1)).toBeNull();
    expect(r.running).toBe(false);
    // In the editor: G, a move, Esc: no edit.
    const e = await editorRig();
    e.ed.pickAll(true);
    e.ed.startTransform('rotate');
    e.ev('pointermove', [80, 20]);
    expect(e.ed.key(key('Escape') as never)).toBe(true);
    await new Promise((res) => setTimeout(res, 0));
    expect(e.host.sent).toEqual([]);
    expect(e.ed.busy).toBe(false);
  });

  it('R and S on a pick holding a pinned corner are live unwraps too, and so is G on a pick only partly pinned (review I2)', async () => {
    const r = await editorRig();
    // Face 0 alone shown, so the pick's middle (the pivot) isn't the pinned corner: a turn or a scale carries the pin.
    r.edit.sel.setMany([0], 'replace');
    await new Promise((res) => setTimeout(res, 0));
    const sf = r.ed.view.faces[0]!;
    r.ed.clickAt(r.ed.uvCanvas.toPx(sf.uvs[0]!), { shift: false, ctrl: false });
    await r.ed.pin(true);
    await new Promise((res) => setTimeout(res, 0));
    // The pinned corner and the rest of face 0: partly pinned.
    r.ed.boxPick([-1e6, -1e6, 1e6, 1e6], 'replace');
    for (const [mode, key] of [['rotate', 'rotateDeg'], ['scale', 'scale'], ['move', 'offset']] as const) {
      r.host.sent.length = 0;
      r.ev('pointermove', [30, 30]);
      expect(r.ed.startTransform(mode), mode).toBe(true);
      // Two moves: a turn's sweep starts at the first point off the pivot.
      r.ev('pointermove', [45, 70]);
      r.ev('pointermove', [60, 45]);
      r.ev('pointerdown', [60, 45]);
      await new Promise((res) => setTimeout(res, 0));
      expect(r.host.sent.map((x) => x.label), mode).toEqual([TEXT.surface.uv.steps.unwrap]);
      const o = r.host.sent[0]!.edits[0]!.args[1] as api.UnwrapOptions;
      expect(o.drag![key], mode).toBeDefined();
      expect(o.drag!.pivot).toBeDefined();
    }
  });

  it('live unwrap re-solves only the islands holding the picked corners, and only when a pin moves (round 2, N2)', async () => {
    // Each face of the box its own island, apart in UV (no corner of one at another's spot).
    const base = rigDesign();
    const lay = base.d.parts.length ? api.facesOf(base.d, base.a).map((f, i) => {
      const places: string[] = [];
      for (const v of f.tris.flat()) if (!places.includes(v.pos.join())) places.push(v.pos.join());
      const sq: [number, number][] = [[0, 0], [1, 0], [1, 1], [0, 1]];
      return api.setUVs({ part: base.a, face: i }, f.tris.flat().map((v): [number, number] => {
        const q = sq[places.indexOf(v.pos.join())]!;
        return [0.05 + 0.15 * i + 0.1 * q[0], 0.05 + 0.1 * q[1]];
      }));
    }) : [];
    const r = await editorRig(undefined, api.applyEdits(base.d, lay).design);
    r.ed.sync = true;
    await new Promise((res) => setTimeout(res, 0));
    // Two islands (By Facing: each face its own); pin a corner of face 0's island and pick it alone.
    const isl0 = r.ed.islands.find((i) => i.faces.includes(r.ed.view.faces[0]!.face))!;
    expect(r.ed.islands.length).toBeGreaterThan(1);
    const sf = r.ed.view.faces[0]!;
    r.ed.clickAt(r.ed.uvCanvas.toPx(sf.uvs[0]!), { shift: false, ctrl: false });
    await r.ed.pin(true);
    await new Promise((res) => setTimeout(res, 0));
    const before = api.facesOf(r.host.design, r.a).map((f) => f.tris.flat().map((v) => [...v.uv]));
    r.ed.clickAt(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!), { shift: false, ctrl: false });
    r.host.sent.length = 0;
    r.ev('pointermove', [30, 30]);
    r.ed.startTransform('move');
    r.ev('pointermove', [45, 38]);
    r.ev('pointerdown', [45, 38]);
    await new Promise((res) => setTimeout(res, 0));
    const [e] = r.host.sent[0]!.edits;
    expect(e!.op).toBe('unwrap');
    // The unwrap names the pinned corner's island alone, and every other face keeps its UVs bit for bit.
    expect(e!.args[0]).toEqual([{ part: r.a, faces: isl0.faces }]);
    const after = api.facesOf(r.host.design, r.a).map((f) => f.tris.flat().map((v) => [...v.uv]));
    api.facesOf(r.host.design, r.a).forEach((_, i) => {
      if (!isl0.faces.includes(i)) expect(after[i], `face ${i}`).toEqual(before[i]);
    });
    // A turn about the pinned corner itself moves no pin: no live unwrap, a plain transformUV.
    r.host.sent.length = 0;
    r.ed.clickAt(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!), { shift: false, ctrl: false });
    r.ev('pointermove', [30, 30]);
    r.ed.startTransform('rotate');
    r.ev('pointermove', [30, 60]);
    r.ev('pointerdown', [30, 60]);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent.flatMap((x) => x.edits.map((y) => y.op))).not.toContain('unwrap');
  });

  it('round 3: only the islands with a moved pin re-solve, the other picked corners move exactly as dragged; before the islands arrive, nothing re-solves', async () => {
    // Each face of the box its own island, apart in UV.
    const base = rigDesign();
    const lay = api.facesOf(base.d, base.a).map((f, i) => {
      const places: string[] = [];
      for (const v of f.tris.flat()) if (!places.includes(v.pos.join())) places.push(v.pos.join());
      const sq: [number, number][] = [[0, 0], [1, 0], [1, 1], [0, 1]];
      return api.setUVs({ part: base.a, face: i }, f.tris.flat().map((v): [number, number] => [0.05 + 0.15 * i + 0.1 * sq[places.indexOf(v.pos.join())]![0], 0.05 + 0.1 * sq[places.indexOf(v.pos.join())]![1]]));
    });
    const r = await editorRig(undefined, api.applyEdits(base.d, lay).design);
    r.edit.sel.setMany([0, 1], 'replace');
    await new Promise((res) => setTimeout(res, 0));
    // Pin one corner of face 0; pick face 0's corners and face 1's (face 1 holds no pin).
    r.ed.clickAt(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!), { shift: false, ctrl: false });
    await r.ed.pin(true);
    await new Promise((res) => setTimeout(res, 0));
    r.ed.pickAll(true);
    const face1 = api.facesOf(r.host.design, r.a)[1]!.tris.flat().map((v) => [...v.uv]);
    r.host.sent.length = 0;
    r.ev('pointermove', [30, 30]);
    r.ed.startTransform('move');
    r.ev('pointermove', [50, 30]);
    r.ev('pointerdown', [50, 30]);
    await new Promise((res) => setTimeout(res, 0));
    // One step: the unwrap of face 0's island alone, then face 1's corners moved by the drag.
    expect(r.host.sent.map((x) => [x.label, x.edits.map((e) => e.op)])).toEqual([[TEXT.surface.uv.steps.unwrap, ['unwrap', 'transformUV']]]);
    expect(r.host.sent[0]!.edits[0]!.args[0]).toEqual([{ part: r.a, faces: [0] }]);
    const du = 20 * r.ed.uvCanvas.uvPerPx[0];
    const now1 = api.facesOf(r.host.design, r.a)[1]!.tris.flat().map((v) => [...v.uv]);
    now1.forEach((uv, k) => {
      expect(uv[0]).toBeCloseTo(face1[k]![0]! + du, 5);
      expect(uv[1]).toBeCloseTo(face1[k]![1]!, 5);
    });
    // The islands not yet sent for what shows (an ask waiting): G slides the corners, re-solving nothing.
    r.host.uvIslands = () => new Promise(() => undefined);
    r.edit.sel.setMany([0, 1, 2], 'replace');
    await new Promise((res) => setTimeout(res, 0));
    r.ed.pickAll(true);
    r.host.sent.length = 0;
    r.ev('pointermove', [30, 30]);
    r.ed.startTransform('move');
    r.ev('pointermove', [40, 30]);
    r.ev('pointerdown', [40, 30]);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent.flatMap((x) => x.edits.map((e) => e.op))).toEqual(['transformUV']);
  });

  it('the live preview says when a pinned island on a shared sheet is fitted about its pin or gets texels of its own (round 2, Task 6)', async () => {
    const base = rigDesign();
    const png = encodePng(32, 32, new Uint8Array(32 * 32 * 3).fill(120));
    // Face 0 alone on a Picture, small and inside it.
    const f0 = api.facesOf(base.d, base.a)[0]!;
    const fp = f0.tris.flat();
    const lo = [0, 1, 2].map((k) => Math.min(...fp.map((v) => v.pos[k]!)));
    const uvs = fp.map((v): [number, number] => [0.4 + 0.05 * (v.pos[0]! - lo[0]!) + 0.05 * (v.pos[2]! - lo[2]!), 0.4 + 0.05 * (v.pos[1]! - lo[1]!) + 0.05 * (v.pos[2]! - lo[2]!)]);
    const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Sign' }), api.setFaceAttributes(base.a, [0], { texIndex: 4 }), api.setUVs({ part: base.a, face: 0 }, uvs)]).design;
    const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: false, place: { slot: 4, rect: [0, 0, 32, 32] } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion;
    const r = await editorRig(companion, d);
    r.edit.sel.setMany([0], 'replace');
    await new Promise((res) => setTimeout(res, 0));
    // Pin one corner, pick all of face 0, scale it up twenty times: the pin is dragged with the rest, the island runs past.
    r.ed.clickAt(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!), { shift: false, ctrl: false });
    await r.ed.pin(true);
    await new Promise((res) => setTimeout(res, 0));
    r.ed.pickAll(true);
    r.ev('pointermove', [20, 20]);
    r.ed.startTransform('scale');
    for (const k of ['Digit2', 'Digit0']) r.ed.key({ code: k, ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, preventDefault: () => undefined, target: null } as never);
    expect(r.said.at(-1), r.said.slice(-4).join(' // ')).toMatch(/about its pin to fit inside Sign|texels of their own|stopped at the edge of Sign/);
  });

  it("the live preview shows core's 'about its pin' note", () => {
    // One pinned island on a shared sheet's piece, laid so the unwrap must scale it about its pin: core's own note comes
    // through the preview, and the status line takes it.
    const base = rigDesign();
    const png = encodePng(32, 32, new Uint8Array(32 * 32 * 3).fill(120));
    const fp = api.facesOf(base.d, base.a)[0]!.tris.flat();
    const lo = [0, 1, 2].map((k) => Math.min(...fp.map((v) => v.pos[k]!)));
    const corner = fp.findIndex((v) => [0, 1, 2].every((k) => v.pos[k] === lo[k]));
    const ext = Math.max(...[0, 1].map((k) => Math.max(...fp.map((v) => v.pos[k]!)) - lo[k]!));
    const uvs = fp.map((v): [number, number] => [0.6 + (0.5 * (v.pos[0]! - lo[0]!)) / ext, 0.2 + (0.5 * (v.pos[1]! - lo[1]!)) / ext]);
    const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Sign' }), api.setFaceAttributes(base.a, [0], { texIndex: 4 }), api.setUVs({ part: base.a, face: 0 }, uvs)]).design;
    const surface = { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: false, place: { slot: 4, rect: [0, 0, 32, 32] } }], pins: [0, 1], repeatSize: null };
    const c0 = { ...api.EMPTY_COMPANION, surface } as unknown as api.Companion;
    const pin = api.commandOf(api.pinUVs({ corners: [{ part: base.a, face: 0, corner }] }, true));
    const pinnedDesign = pin.run(d as never, c0 as never).design as unknown as api.Design;
    const pinnedCompanion = pin.companion!(c0 as never, pinnedDesign as never, c0 as never) as unknown as api.Companion;
    const r = previewEdit(pinnedDesign, pinnedCompanion, api.unwrap([{ part: base.a, faces: [0] }]), TEXT.surface.uv.steps.unwrap);
    expect('design' in r, 'the preview ran').toBe(true);
    if ('design' in r) {
      const note = r.notes.find((x) => /about its pin/.test(x));
      expect(note, r.notes.join(' // ')).toContain('about its pin to fit inside Sign');
      expect(liveNote(r.notes)).toBe(note);
    }
  });

  it("G on a picture alone on its slot runs past its edge, and the status line says it repeats (owner's R29 ruling)", async () => {
    const base = rigDesign();
    const png = encodePng(32, 32, new Uint8Array(32 * 32 * 3).fill(120));
    const f0 = api.facesOf(base.d, base.a)[0]!;
    const uvs = f0.tris.flat().map((_, k): [number, number] => [0.6 + 0.1 * (k % 3), 0.4 + 0.1 * (k % 2)]);
    const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Sign' }), api.setFaceAttributes(base.a, [0], { texIndex: 4 }), api.setUVs({ part: base.a, face: 0 }, uvs)]).design;
    const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: false, place: { slot: 4 } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion;
    const r = await editorRig(companion, d);
    r.edit.sel.setMany([0], 'replace');
    await new Promise((res) => setTimeout(res, 0));
    r.ed.pickAll(true);
    r.ev('pointermove', [20, 50]);
    r.ed.startTransform('move');
    r.ev('pointermove', [20 + 2 / r.ed.uvCanvas.uvPerPx[0], 50]);
    expect(r.said.at(-1)).toContain(TEXT.surface.uv.repeatsPastEdge);
    r.ev('pointerdown', [20 + 2 / r.ed.uvCanvas.uvPerPx[0], 50]);
    await new Promise((res) => setTimeout(res, 0));
    const after = api.facesOf(r.host.design, r.a)[0]!.tris.flat().map((v) => v.uv[0]);
    expect(Math.min(...after)).toBeGreaterThan(1.5);
  });

  it("G on a picture's corners on a shared sheet stops at its edge, and the status line says so (R29, the stop in core)", async () => {
    const base = rigDesign();
    const png = encodePng(32, 32, new Uint8Array(32 * 32 * 3).fill(120));
    const f0 = api.facesOf(base.d, base.a)[0]!;
    const uvs = f0.tris.flat().map((_, k): [number, number] => [0.6 + 0.1 * (k % 3), 0.4 + 0.1 * (k % 2)]);
    const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Sign' }), api.setFaceAttributes(base.a, [0], { texIndex: 4 }), api.setUVs({ part: base.a, face: 0 }, uvs)]).design;
    const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: false, place: { slot: 4, rect: [0, 0, 32, 32] } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion;
    const r = await editorRig(companion, d);
    r.edit.sel.setMany([0], 'replace');
    await new Promise((res) => setTimeout(res, 0));
    r.ed.pickAll(true);
    r.ev('pointermove', [20, 50]);
    r.ed.startTransform('move');
    // Far to the right: the picture's edge stops the corners, and the line names the picture.
    r.ev('pointermove', [20 + 2 / r.ed.uvCanvas.uvPerPx[0], 50]);
    expect(r.said.at(-1)).toMatch(/stopped at the edge of Sign/);
    r.ev('pointerdown', [20 + 2 / r.ed.uvCanvas.uvPerPx[0], 50]);
    await new Promise((res) => setTimeout(res, 0));
    // The one edit committed stays inside the picture: every corner's u at most 1.
    const after = api.facesOf(r.host.design, r.a)[0]!.tris.flat().map((v) => v.uv[0]);
    expect(Math.max(...after)).toBeLessThanOrEqual(1 + 1e-6);
    expect(Math.max(...after)).toBeGreaterThan(0.95);
  });

  it('live unwrap re-solves while dragging and commits once', async () => {
    const r = await editorRig();
    // Pin face 0's corner at its first spot (one step), then pick that corner alone and drag it.
    const sf = r.ed.view.faces[0]!;
    r.ed.clickAt(r.ed.uvCanvas.toPx(sf.uvs[0]!), { shift: false, ctrl: false });
    await r.ed.pin(true);
    await new Promise((res) => setTimeout(res, 0));
    r.flush();
    expect(r.host.sent).toHaveLength(1);
    r.ed.clickAt(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!), { shift: false, ctrl: false });
    const before = r.ed.view.faces.map((f) => f.uvs.map((x) => [...x]));
    r.ev('pointermove', [30, 30]);
    expect(r.ed.startTransform('move')).toBe(true);
    // Not live until the pin moves (round 2, N2); then the line says so.
    expect(r.said.at(-1)).not.toContain(TEXT.surface.uv.liveUnwrap);
    const shown: string[] = [];
    for (const px of [[35, 30], [40, 34], [50, 40]] as const) {
      r.ev('pointermove', px);
      shown.push(r.el.dataset.corners ?? '');
    }
    expect(r.said.at(-1)).toContain(TEXT.surface.uv.liveUnwrap);
    // Previews only: no edit while dragging, the design as it was.
    expect(r.host.sent).toHaveLength(1);
    expect(r.ed.view.faces.map((f) => f.uvs.map((x) => [...x]))).toEqual(before);
    r.ev('pointerdown', [50, 40]);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent).toHaveLength(2);
    const [e] = r.host.sent[1]!.edits;
    expect(r.host.sent[1]!.label).toBe(TEXT.surface.uv.steps.unwrap);
    expect(e!.op).toBe('unwrap');
    const o = e!.args[1] as api.UnwrapOptions;
    expect(o.method).toBe('conformal');
    expect(o.drag!.offset![0]).toBeCloseTo(20 * r.ed.uvCanvas.uvPerPx[0], 9);
    expect(o.drag!.corners.length).toBeGreaterThan(0);
  });

  it('on a 1:8 image R and Turn 90 keep an island\'s shape in texels, and the preview is what is committed', async () => {
    const base = rigDesign();
    const png = encodePng(16, 128, new Uint8Array(16 * 128 * 3).fill(120));
    const f0 = api.facesOf(base.d, base.a)[0]!;
    const places = [...new Set(f0.tris.flat().map((v) => v.pos.join()))];
    const sq: [number, number][] = [[0, 0], [1, 0], [1, 1], [0, 1]];
    const uvs = f0.tris.flat().map((v): [number, number] => [0.3 + 0.4 * sq[places.indexOf(v.pos.join())]![0], 0.4 + 0.1 * sq[places.indexOf(v.pos.join())]![1]]);
    const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Trim' }), api.setFaceAttributes(base.a, [0], { texIndex: 4 }), api.setUVs({ part: base.a, face: 0 }, uvs)]).design;
    const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Trim', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: true, place: { slot: 4 } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion;
    const texels = (uv: readonly (readonly [number, number])[]) => uv.map((a, k) => Math.hypot((a[0] - uv[(k + 1) % uv.length]![0]) * 16, (a[1] - uv[(k + 1) % uv.length]![1]) * 128));
    for (const how of ['R', 'turn'] as const) {
      const r = await editorRig(companion, d);
      r.edit.sel.setMany([0], 'replace');
      await new Promise((res) => setTimeout(res, 0));
      expect(r.ed.uvCanvas.aspect).toBe(1 / 8);
      r.ed.pickAll(true);
      const before = texels(r.ed.view.faces[0]!.uvs);
      let shown: number[] | null = null;
      if (how === 'R') {
        r.ev('pointermove', [200, 100]);
        r.ed.startTransform('rotate');
        r.ev('pointermove', [220, 60]);
        r.ev('pointermove', [120, 40]);
        shown = [...r.ed.uvCanvas.linesNow!.spots];
        r.ev('pointerdown', [120, 40]);
      } else await r.ed.rotate90();
      await new Promise((res) => setTimeout(res, 0));
      expect(r.host.sent).toHaveLength(1);
      expect((r.host.sent[0]!.edits[0]!.args[1] as api.UvTransform).aspect).toBe(1 / 8);
      texels(r.ed.view.faces[0]!.uvs).forEach((l, k) => expect(l, `${how} edge ${k}`).toBeCloseTo(before[k]!, 3));
      const now = [...r.ed.uvCanvas.linesNow!.spots];
      shown?.forEach((x, k) => expect(Math.abs(x - now[k]!)).toBeLessThan(1e-6));
    }
  });

  it("a library texture that arrives during a turn changes nothing: its shape is known from the library's table", async () => {
    const r = await editorRig();
    let send: (() => void) | null = null;
    // Texture 123 is 256 x 8192; a mip of it arrives, 1 x 32.
    r.host.libraryTexture = (() => new Promise((res) => (send = () => res({ ok: true, px: new Uint8Array(4 * 32), w: 1, h: 32, shownId: 123, level: 8 } as never)))) as never;
    r.host.design = api.applyEdit(r.host.design, api.setPaletteSlot(0, { texLibId: 123, image: null, imageName: null })).design;
    r.host.mark = 'later';
    r.ed.refresh();
    expect(send).not.toBeNull();
    const view = () => [r.ed.uvCanvas.aspect, ...r.ed.uvCanvas.toPx([0, 0]), ...r.ed.uvCanvas.toPx([1, 1])];
    r.ed.pickAll(true);
    r.ev('pointermove', [80, 50]);
    r.ed.startTransform('rotate');
    r.ev('pointermove', [60, 80]);
    const was = view();
    expect(was[0]).toBe(1 / 32);
    send!();
    await new Promise((res) => setTimeout(res, 0));
    expect(view()).toEqual(was);
    r.ev('pointerdown', [60, 80]);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent).toHaveLength(1);
    expect((r.host.sent[0]!.edits[0]!.args[1] as api.UvTransform).aspect).toBe(1 / 32);
    expect(view()).toEqual(was);
  });

  it('a slot given an image of another shape during a turn (Claude, say) waits for its end: the view and the shape it commits at stay', async () => {
    const r = await editorRig();
    let send: (() => void) | null = null;
    r.host.libraryTexture = (() => new Promise((res) => (send = () => res({ ok: true, px: new Uint8Array(4 * 16), w: 4, h: 4, shownId: 7, level: 6 } as never)))) as never;
    // A square library texture on the slot, asked for now.
    r.host.design = api.applyEdit(r.host.design, api.setPaletteSlot(0, { texLibId: 7, image: null, imageName: null })).design;
    r.host.mark = 'later';
    r.ed.refresh();
    expect(send).not.toBeNull();
    const arrive = send!;
    r.ed.pickAll(true);
    r.ev('pointermove', [80, 50]);
    r.ed.startTransform('rotate');
    r.ev('pointermove', [60, 80]);
    const was = [r.ed.uvCanvas.aspect, ...r.ed.uvCanvas.toPx([0, 0]), ...r.ed.uvCanvas.toPx([1, 1])];
    expect(was[0]).toBe(1);
    // The slot changes under the turn, then the texture asked for before arrives, and the background is drawn again.
    r.host.design = api.applyEdit(r.host.design, api.setPaletteSlot(0, { texLibId: 123, image: null, imageName: null })).design;
    arrive();
    await new Promise((res) => setTimeout(res, 0));
    expect([r.ed.uvCanvas.aspect, ...r.ed.uvCanvas.toPx([0, 0]), ...r.ed.uvCanvas.toPx([1, 1])]).toEqual(was);
    r.ev('pointerdown', [60, 80]);
    await new Promise((res) => setTimeout(res, 0));
    expect(r.host.sent).toHaveLength(1);
    expect((r.host.sent[0]!.edits[0]!.args[1] as api.UvTransform).aspect ?? 1).toBe(1);
    // The move over: its own shape now.
    expect(r.ed.uvCanvas.aspect).toBe(1 / 32);
  });

  it("on a 1:8 image Stitch and Align go by the image's shape; on a square one they say nothing of it", async () => {
    const base = rigDesign();
    for (const [w, h] of [[16, 128], [16, 16]] as const) {
      const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: encodePng(w, h, new Uint8Array(w * h * 3).fill(120)), imageName: 'Trim' }), api.setFaceAttributes(base.a, [0, 1], { texIndex: 4 })]).design;
      const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Trim', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: true, place: { slot: 4 } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion;
      const r = await editorRig(companion, d);
      r.edit.sel.setMany([0, 1], 'replace');
      await new Promise((res) => setTimeout(res, 0));
      const want = w === h ? undefined : w / h;
      for (const go of [() => r.ed.stitch(), () => r.ed.align('auto')]) {
        r.host.sent.length = 0;
        r.ed.pickAll(true);
        await go();
        const e = r.host.sent[0]!.edits[0]!;
        expect((e.args.at(-1) as { aspect?: number }).aspect, `${e.op} ${w} x ${h}`).toBe(want);
      }
    }
  });
});
