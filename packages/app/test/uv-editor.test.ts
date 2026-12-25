// SPDX-License-Identifier: MIT
// The UV editor (Surface B Task 4): the picked faces of every part in the state the view shows, the Effects layer over
// the view's frame with the effect menu, Repeat's eight tiles, a sheet piece undimmed, the figures line, and Sync.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { holdRefreshes } from '../src/renderer/surface/refresh-hold';
import { chordText, effectiveKeymap, KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { countFaces } from '../src/renderer/surface/sheets/strips';
import { UvCanvas } from '../src/renderer/surface/uv-canvas';
import * as editorModule from '../src/renderer/surface/uv-editor';
import { figuresText, forgetRepeatChoices, imageTexture, islandFigures, UvEditor } from '../src/renderer/surface/uv-editor';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { setSheetOverride, sheetDrawn } from '../src/renderer/view/sheet-override';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigDesign, rigHost, rigOpen } from './helpers/uv-rig';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';

const tick = () => new Promise((res) => setTimeout(res, 0));
/** The texture the canvas draws its image with: its own copy of the one it was given. */
const mapOf = (c: UvCanvas): THREE.Texture | null => (c as unknown as { tileMat: THREE.MeshBasicMaterial }).tileMat.map;

/** A companion whose one texture, tex-1, sits on slot 0 (where the rig's faces are): the row the editor follows by default. */
const ROW = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Hull', source: { slot: 0 }, depth: 32 as const, dither: false, repeats: true, place: { slot: 0 } }], pins: [], repeatSize: null } } as unknown as api.Companion;

async function open(o: { d?: api.Design; companion?: api.Companion; editPart?: 'a' | null; frame?: (e: number) => THREE.Texture | null; host?: (h: ReturnType<typeof rigHost>) => void; chosen?: { id: string | null }; hover?: { show: (faces: readonly unknown[] | null, id?: string) => void; dispose: () => void }; saveLayout?: (picture: boolean) => void } = {}) {
  const r = rigDesign();
  const d = o.d ?? r.d;
  const host = rigHost(d, o.companion ?? ROW);
  o.host?.(host);
  const edit = fakeEdit(o.editPart === null ? null : r.a);
  const w = rigCtx(host, edit, o.frame ? { frame: o.frame } : {});
  const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => w.selection.ids, ctrl: () => false, status: () => undefined });
  const s = manualSchedule();
  const el = new FakeEl('div');
  const chosen = o.chosen ?? { id: 'tex-1' };
  const fns = new Set<() => void>();
  const ed = new UvEditor(w.ctx, el as never, pick, { renderer: () => new CountingRenderer(), schedule: s.schedule, ...(o.hover ? { hover: o.hover as never } : {}), ...(o.saveLayout ? { saveLayout: o.saveLayout } : {}), chosen: () => chosen.id, onChosen: (fn) => (fns.add(fn), () => void fns.delete(fn)), ...rigOpen(host, chosen.id) });
  await tick();
  return { ...r, d, host, edit, w, pick, ed, el, flush: s.flush, chosen, row: (id: string | null) => ((chosen.id = id), fns.forEach((fn) => fn())) };
}

describe('the UV editor', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    forgetRepeatChoices();
  });
  afterEach(() => dom.restore());

  it("the editor shows the shown state's faces of every picked part", async () => {
    const r = await open();
    // Faces of three parts: two of edit mode's, one of the other Mesh part, one of the door in its shown state.
    r.edit.sel.setMany([0, 1], 'replace');
    r.pick.set([{ part: r.a, faces: [0, 1] }, { part: r.b, faces: [2] }, { part: r.door, state: api.storedStates(r.d, r.door)!.current, faces: [3] }]);
    await tick();
    const shown = api.storedStates(r.d, r.door)!.current;
    expect(r.ed.view.faces.map((f) => [f.part, f.state, f.face])).toEqual([[r.a, undefined, 0], [r.a, undefined, 1], [r.b, undefined, 2], [r.door, shown, 3]]);
    const corners = r.ed.view.faces.reduce((n, f) => n + f.uvs.length, 0);
    expect(r.el.dataset.corners).toBe(String(corners));
    // At Parts level a door picked whole shows the state the view shows, not all eleven.
    const p = await open({ editPart: null });
    p.w.selection.set([p.door]);
    await tick();
    expect(new Set(p.ed.view.faces.map((f) => f.state))).toEqual(new Set([api.storedStates(p.d, p.door)!.current]));
    expect(p.ed.view.faces).toHaveLength(api.facesOf(p.d, p.door, api.storedStates(p.d, p.door)!.current).length);
  });

  it("Effects shows the effect's frame and lists effects; choosing one sets it on the picked faces in one step", async () => {
    const frames = new Map<number, THREE.Texture>();
    const frame = (e: number) => frames.get(e) ?? frames.set(e, new THREE.DataTexture(new Uint8Array(4), 1, 1)).get(e)!;
    const base = rigDesign();
    const d = api.applyEdit(base.d, api.tieToSystem([{ part: base.a, faces: [0, 1] }], 'maneuver')).design;
    const r = await open({ d, frame });
    r.edit.sel.setMany([0, 1], 'replace');
    await tick();
    r.ed.layer = 'effect';
    await tick();
    // The frame of the faces' effect (the maneuver drive's, 6), as the view draws it now.
    expect(r.ed.view.layer).toBe('effect');
    expect(r.ed.uvCanvas.background.texture).toBe(frame(6));
    // The menu lists none and every system, the faces' own chosen.
    const sel = r.el.querySelector('[data-field="effect"]')!;
    expect(sel.hidden).toBe(false);
    expect(sel.children.map((c) => c.value)).toEqual(['none', 'ftl', 'lifeSupport', 'maneuver', 'powerPlant', 'sensor', 'shield', 'transporter', 'weapon', 'capacitor']);
    expect(sel.value).toBe('maneuver');
    // Choosing Shields: one step, tieToSystem on the faces shown; no Base UV edit.
    sel.value = 'shield';
    sel.fire('change');
    await tick();
    expect(r.host.sent).toHaveLength(1);
    expect(r.host.sent[0]!.label).toBe(TEXT.surface.uv.steps.effect(TEXT.surface.systems.shield));
    expect(r.host.sent[0]!.edits.map((e) => [e.op, ...e.args])).toEqual([['tieToSystem', [{ part: r.a, faces: [0, 1] }], 'shield']]);
    // The Effects layer's corners are the effect UVs, not the base UVs.
    const f0 = api.facesOf(r.host.design, r.a)[0]!;
    expect(r.ed.view.faces[0]!.uvs[0]).toEqual([...api.cornerEffect(f0.tris[0]![0]!.extra).uv]);
    // On Base the menu hides.
    r.ed.layer = 'base';
    expect(sel.hidden).toBe(true);
  });

  describe('Repeat', () => {
    const tex = (id: string, slot: number, repeats: boolean) => ({ id, name: id, source: { slot }, depth: 32 as const, dither: false, repeats, place: { slot } });
    const two = { ...api.EMPTY_COMPANION, surface: { textures: [tex('tex-1', 0, true), tex('tex-2', 4, false)], pins: [], repeatSize: null } } as unknown as api.Companion;
    const toggle = (r: Awaited<ReturnType<typeof open>>) => r.el.querySelector('[data-toggle="repeat"]') as unknown as HTMLElement;
    /** The pane's UV bounds and the quad's. */
    const covered = (r: Awaited<ReturnType<typeof open>>) => {
      const c = r.ed.uvCanvas;
      const [w, h] = c.sizePx;
      const a = c.toUv([0, h]), b = c.toUv([w, 0]);
      const p = c.field.geometry.getAttribute('position');
      return { view: [a[0], a[1], b[0], b[1]], quad: [p.getX(0), p.getY(0), p.getX(2), p.getY(2)] };
    };

    it('starts on for a repeating texture, and its one quad then covers the pane after a pan far along and a zoom out', async () => {
      const r = await open();
      r.edit.sel.setMany([0], 'replace');
      await tick();
      expect(r.ed.repeat).toBe(true);
      expect(toggle(r).getAttribute('aria-pressed')).toBe('true');
      r.ed.uvCanvas.resize(500, 400);
      r.ed.uvCanvas.pan(-22 * r.ed.uvCanvas.pxPerUv * r.ed.uvCanvas.aspect, 0);
      r.ed.uvCanvas.zoomAt([250, 200], 1 / 8);
      r.flush();
      const { view, quad } = covered(r);
      view.forEach((x, i) => expect(Math.abs(x - quad[i]!)).toBeLessThan(1e-4));
      expect(r.ed.uvCanvas.field.visible).toBe(true);
      expect(r.ed.uvCanvas.outline.visible).toBe(true);
    });

    it("the editor's own picture textures are mipmapped, so a far zoom out doesn't shimmer, and repeat both ways", () => {
      const t = imageTexture();
      expect([t.wrapS, t.wrapT]).toEqual([THREE.RepeatWrapping, THREE.RepeatWrapping]);
      expect(t.generateMipmaps).toBe(true);
      expect(t.minFilter).toBe(THREE.LinearMipmapLinearFilter);
    });

    it('a row with no texture starts on, as a surface does, over the plain gray', async () => {
      const r = await open({ chosen: { id: null } });
      expect(r.ed.uvCanvas.background.texture).toBeNull();
      expect(r.ed.repeat).toBe(true);
      expect(r.ed.uvCanvas.repeat).toBe(true);
    });

    it('a texture whose kind changes while it is shown takes the other kind\'s start', async () => {
      const r = await open({ companion: two, chosen: { id: 'tex-2' } });
      expect(r.ed.repeat).toBe(false);
      const as = (repeats: boolean) => ({ ...two, surface: { ...(two as never as { surface: object }).surface, textures: [tex('tex-1', 0, true), tex('tex-2', 4, repeats)] } }) as unknown as api.Companion;
      r.host.companion = as(true);
      r.row('tex-2');
      expect(r.ed.repeat).toBe(true);
      expect(r.ed.uvCanvas.repeat).toBe(true);
      expect(toggle(r).getAttribute('aria-pressed')).toBe('true');
      r.host.companion = as(false);
      r.row('tex-2');
      expect(r.ed.repeat).toBe(false);
    });

    it("the Effects layer counts as a surface: it starts on over a picture's row, and a click there is the surfaces' choice, not the pictures'", async () => {
      const r = await open({ companion: two, chosen: { id: 'tex-2' } });
      expect(r.ed.repeat).toBe(false);
      // The effect is laid out for picked faces: with none the layer stays Base.
      r.ed.layer = 'effect';
      expect(r.ed.layer).toBe('base');
      r.edit.sel.setMany([0], 'replace');
      await tick();
      r.ed.layer = 'effect';
      expect(r.ed.repeat).toBe(true);
      r.ed.repeat = false;
      r.ed.layer = 'base';
      // Back on the picture: still the pictures' own start; the surface row follows the click made on Effects.
      expect(r.ed.repeat).toBe(false);
      r.row('tex-1');
      expect(r.ed.repeat).toBe(false);
      r.row('tex-2');
      r.ed.repeat = true;
      r.ed.layer = 'effect';
      expect(r.ed.repeat).toBe(false);
    });

    it('starts off for a picture, and a click on it shows the copies', async () => {
      const r = await open({ companion: two, chosen: { id: 'tex-2' } });
      expect(r.ed.repeat).toBe(false);
      expect(toggle(r).getAttribute('aria-pressed')).toBe('false');
      expect(r.ed.uvCanvas.outline.visible).toBe(false);
      r.ed.repeat = true;
      expect(r.ed.uvCanvas.outline.visible).toBe(true);
      expect(toggle(r).getAttribute('aria-pressed')).toBe('true');
    });

    it("a click is the user's choice for that kind until the window closes: other rows of the kind and a new editor keep it, the other kind does not", async () => {
      const r = await open({ companion: two });
      r.ed.repeat = false;
      expect(r.ed.uvCanvas.repeat).toBe(false);
      // A picture row is still off, and a click there does not turn the surfaces on.
      r.row('tex-2');
      expect(r.ed.repeat).toBe(false);
      r.ed.repeat = true;
      expect(r.ed.repeat).toBe(true);
      r.row('tex-1');
      expect(r.ed.repeat).toBe(false);
      expect(toggle(r).getAttribute('aria-pressed')).toBe('false');
      r.row('tex-2');
      expect(r.ed.repeat).toBe(true);
      expect(toggle(r).getAttribute('aria-pressed')).toBe('true');
      expect(r.ed.uvCanvas.repeat).toBe(true);
      // The window's next editor: the same choices.
      const again = await open({ companion: two });
      expect(again.ed.repeat).toBe(false);
      const pic = await open({ companion: two, chosen: { id: 'tex-2' } });
      expect(pic.ed.repeat).toBe(true);
    });
  });

  it('in Source it shows the picture the 3D view shows, follows it as it is drawn on in place, and goes back with Game', async () => {
    const sheet = new THREE.DataTexture(new Uint8Array(8 * 4 * 4).fill(90), 8, 4);
    let shown: THREE.DataTexture | null = sheet;
    let told = 1;
    setSheetOverride({ texture: (slot) => (slot === 0 ? shown : null), alpha: () => 'opaque', version: () => told });
    try {
      const r = await open();
      r.edit.sel.setMany([0, 1], 'replace');
      await tick();
      const bg = r.ed.uvCanvas.background;
      expect(bg.texture).toBe(sheet);
      expect(bg.size).toEqual([8, 4]);
      const mine = mapOf(r.ed.uvCanvas)!;
      expect(mine).not.toBe(sheet);
      const v = mine.version;
      // Drawn on in place: the same image object, a new version; the editor's copy goes to the card again.
      sheet.image.data!.fill(30);
      sheet.needsUpdate = true;
      told++;
      sheetDrawn();
      await tick();
      expect(mapOf(r.ed.uvCanvas)).toBe(mine);
      expect(mine.version).toBeGreaterThan(v);
      // Nothing new told: nothing sent again, whatever the view's texture says of its own version.
      const now = mine.version;
      sheet.version = 1;
      sheetDrawn();
      await tick();
      expect(mine.version).toBe(now);
      // Game: the slot's own picture again; the view's texture is left alone, and so is the editor's when the view frees it.
      let freed = false;
      sheet.addEventListener('dispose', () => void (freed = true));
      shown = null;
      sheetDrawn();
      await tick();
      expect(r.ed.uvCanvas.background.texture).not.toBe(sheet);
      r.ed.dispose();
      expect(freed).toBe(false);
    } finally {
      setSheetOverride(null);
    }
  });

  it("a picture the 3D view frees is let go here too, and the editor's own copy goes with it", async () => {
    const sheet = new THREE.DataTexture(new Uint8Array(4 * 4 * 4).fill(90), 4, 4);
    let shown: THREE.DataTexture | null = sheet;
    setSheetOverride({ texture: (slot) => (slot === 0 ? shown : null), alpha: () => 'opaque', version: () => 1 });
    try {
      const r = await open();
      r.edit.sel.setMany([0], 'replace');
      await tick();
      const mine = mapOf(r.ed.uvCanvas)!;
      let gone = false;
      mine.addEventListener('dispose', () => void (gone = true));
      shown = null;
      sheet.dispose();
      sheetDrawn();
      await tick();
      expect(gone).toBe(true);
      expect(mapOf(r.ed.uvCanvas)).not.toBe(mine);
    } finally {
      setSheetOverride(null);
    }
  });

  it('a sheet piece shows its rect with the rest dimmed', async () => {
    const base = rigDesign();
    // Slot 4 holds a 64 x 64 sheet; tex-1 is its piece at px (16, 8), 32 x 16. Face 0 lies inside it.
    const png = encodePng(64, 64, new Uint8Array(64 * 64 * 3).fill(200));
    const f0 = api.facesOf(base.d, base.a)[0]!;
    // UVs inside the rect: u 0.25 to 0.75 (px 16 to 48), v up from 1 - 24/64 to 1 - 8/64.
    const uvs = f0.tris.flat().map((_, k): [number, number] => [0.3 + 0.05 * (k % 3), 0.7 + 0.05 * (k % 2)]);
    const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Sheet' }), api.setFaceAttributes(base.a, [0], { texIndex: 4 }), api.setUVs({ part: base.a, face: 0 }, uvs)]).design;
    const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: false, place: { slot: 4, rect: [16, 8, 32, 16] as [number, number, number, number] } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion;
    const r = await open({ d, companion });
    r.edit.sel.setMany([0], 'replace');
    await tick();
    const bg = r.ed.uvCanvas.background;
    expect(bg.size).toEqual([64, 64]);
    expect(bg.rect).toEqual([16 / 64, 1 - 24 / 64, 48 / 64, 1 - 8 / 64]);
    // The sheet round the piece in four dimmed boxes, none over the piece.
    expect(r.ed.uvCanvas.dims.children).toHaveLength(4);
    for (const m of r.ed.uvCanvas.dims.children as THREE.Mesh[]) {
      m.geometry.computeBoundingBox();
      const b = m.geometry.boundingBox!;
      const overlaps = b.min.x < bg.rect![2] - 1e-9 && b.max.x > bg.rect![0] + 1e-9 && b.min.y < bg.rect![3] - 1e-9 && b.max.y > bg.rect![1] + 1e-9;
      expect(overlaps).toBe(false);
    }
    // A picture of its own (no rect): nothing dimmed.
    const plain = await open({ d, companion: { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: false, place: { slot: 4 } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion });
    plain.edit.sel.setMany([0], 'replace');
    await tick();
    expect(plain.ed.uvCanvas.background.rect).toBeNull();
    expect(plain.ed.uvCanvas.dims.children).toHaveLength(0);
  });

  it("a row click rebuilds the editor once: the row, the pick and the edit mode change under one hold", async () => {
    const v = await open();
    v.edit.sel.setMany([0], 'replace');
    await tick();
    const before = v.host.asked.length;
    const rebuilt = vi.spyOn(UvEditor.prototype as unknown as { rebuild(): void }, 'rebuild');
    holdRefreshes(() => {
      v.row('tex-1');
      v.w.selection.set([v.a]);
      v.edit.sel.setMany([0, 1], 'replace');
      v.row('tex-1');
    });
    expect(rebuilt).toHaveBeenCalledTimes(1);
    await tick();
    // One rebuild asks the worker for the islands once, not once for each change.
    expect(v.host.asked.length - before).toBeLessThanOrEqual(1);
    rebuilt.mockRestore();
  });

  it("the even-stretch bound is core's", () => {
    expect('EVEN_STRETCH' in editorModule).toBe(false);
    const isl = (stretch: number): api.Island => ({ id: 'x', part: 1, layer: 'base', faces: [0], bounds: [0, 0, 1, 1], areaUv: 0.1, areaFt2: 1, pxPerFt: 10, stretch, maxStretch: stretch, pinned: false });
    expect(islandFigures([isl(api.FLAT_MEAN_STRETCH)]).evenShare).toBe(1);
    expect(islandFigures([isl(api.FLAT_MEAN_STRETCH + 0.001)]).evenShare).toBe(0);
  });

  it('the figures line reads density, stretch, waste and cost', async () => {
    const isl = (pxPerFt: number | null, stretch: number, areaFt2: number): api.Island => ({ id: 'x', part: 1, layer: 'base', faces: [0], bounds: [0, 0, 1, 1], areaUv: 0.1, areaFt2, pxPerFt, stretch, maxStretch: stretch, pinned: false });
    // The worker's answer: two islands, a quarter of the picture unused, 4096 bytes.
    const answer = { ok: true as const, islands: [isl(20, 0.1, 3), isl(40, 0.3, 1)], waste: 0.25, bytes: 4096 };
    const r = await open({ host: (h) => void (h.uvIslands = async () => answer) });
    r.edit.sel.setMany([0], 'replace');
    await tick();
    const f = r.ed.figures();
    expect(f.pxPerFt).toBeCloseTo(25, 9);
    expect(f.stretch).toBeCloseTo(0.15, 9);
    expect([f.waste, f.bytes]).toEqual([0.25, 4096]);
    expect(islandFigures(answer.islands).pxPerFt).toBeCloseTo(25, 9);
    const line = r.el.querySelector('.uv-figures')!.textContent;
    expect(line).toBe(figuresText(f));
    // Stretch is a labeled share: the 3 ft2 island (0.1) is even, the 1 ft2 one (0.3) is not; the worst is named.
    expect(line).toBe(TEXT.surface.uv.figures(TEXT.surface.uv.density('25.0'), TEXT.surface.uv.stretch('75', 'x', '0.30'), TEXT.surface.uv.waste('25.0'), '4 096'));
    // A repeating texture has no waste; islands with no density say so.
    expect(figuresText({ pxPerFt: null, stretch: 0, evenShare: null, worst: null, waste: null, bytes: 0 })).toBe(TEXT.surface.uv.figures(TEXT.surface.uv.noDensity, TEXT.surface.uv.noStretch, TEXT.surface.uv.noWaste, '0'));
  });

  it("keys over the editor run its own and the window's, never the view's mode keys", async () => {
    const r = await open();
    r.edit.sel.setMany([0, 1], 'replace');
    await tick();
    const area = r.el.querySelector('.uv-area')!;
    const k = (code: string, m: { ctrl?: boolean; alt?: boolean; shift?: boolean } = {}) => ({ code, ctrlKey: m.ctrl ?? false, metaKey: false, altKey: m.alt ?? false, shiftKey: m.shift ?? false, target: null, preventDefault: () => undefined }) as never;
    // Away from the editor its keys are the view's.
    expect(r.ed.key(k('Digit2'))).toBe(false);
    area.fire('pointerenter');
    // Over it: 2 is the editor's Edges mode, A picks every corner shown, Alt+A none.
    expect(r.ed.key(k('Digit2'))).toBe(true);
    expect(r.ed.mode).toBe('edges');
    expect(r.ed.key(k('KeyA'))).toBe(true);
    expect(r.ed.picked.size).toBe(r.ed.view.faces.reduce((n, f) => n + f.uvs.length, 0));
    expect(r.ed.key(k('KeyA', { alt: true }))).toBe(true);
    expect(r.ed.picked.size).toBe(0);
    // X (object mode's Delete) and H (Hide) stop here; Ctrl+Z (the window's Undo) goes on to the page.
    expect(r.ed.key(k('KeyX'))).toBe(true);
    expect(r.ed.key(k('KeyH'))).toBe(true);
    expect(r.ed.key(k('KeyZ', { ctrl: true }))).toBe(false);
    expect(r.host.sent).toEqual([]);
    area.fire('pointerleave');
    expect(r.ed.key(k('KeyX'))).toBe(false);
  });

  it("each of the editor's edits sends one edit on the picked corners, with Same in all states when it is on (review I4, M3)", async () => {
    const r = await open();
    r.edit.sel.setMany([0, 1], 'replace');
    await tick();
    // Face 0's corners picked.
    r.ed.boxPick([-1e6, -1e6, 1e6, 1e6], 'replace');
    const n = r.ed.picked.size;
    const runs: [string, () => Promise<boolean>, string][] = [
      ['pinUVs', () => r.ed.pin(true), TEXT.surface.uv.steps.pin],
      ['pinUVs', () => r.ed.pin(false), TEXT.surface.uv.steps.unpin],
      ['stitchUVs', () => r.ed.stitch(), TEXT.surface.uv.steps.stitch],
      ['weldUVs', () => r.ed.weld(), TEXT.surface.uv.steps.weld],
      ['alignUVs', () => r.ed.align('u'), TEXT.surface.uv.steps.align],
      ['snapUVsToTexel', () => r.ed.snap(), TEXT.surface.uv.steps.snap],
      ['flipUVs', () => r.ed.flip('v'), TEXT.surface.uv.steps.flip],
      ['transformUV', () => r.ed.rotate90(), TEXT.surface.uv.steps.rotate90],
    ];
    const optsOf = (e: { op: string; args: unknown[] }): Record<string, unknown> => (e.op === 'pinUVs' ? e.args[3] : e.op === 'transformUV' ? e.args[1] : e.args[e.args.length - 1]) as Record<string, unknown>;
    for (const states of [false, true]) {
      r.ed.sameInAllStates = states;
      for (const [op, go, label] of runs) {
        r.host.sent.length = 0;
        r.ed.boxPick([-1e6, -1e6, 1e6, 1e6], 'replace');
        await go();
        // One edit, its label, on the picked corners (a stitch may be refused by core: it then sends its one edit too).
        expect(r.host.sent.map((x) => [x.label, x.edits.map((e) => e.op)]), `${op} ${states}`).toEqual([[label, [op]]]);
        const e = r.host.sent[0]!.edits[0]! as unknown as { op: string; args: unknown[] };
        const target = (e.op === 'transformUV' ? (e.args[1] as { target: unknown }).target : e.args[0]) as { corners: unknown[] };
        expect(target.corners, op).toHaveLength(n);
        expect(optsOf(e)?.allStates === true, `${op} allStates`).toBe(states);
      }
    }
  });

  it('with Sync on, the Effects menu ties only the picked faces (review I5)', async () => {
    const base = rigDesign();
    const d = api.applyEdit(base.d, api.tieToSystem([{ part: base.a, faces: 'all' }], 'maneuver')).design;
    const r = await open({ d });
    r.edit.sel.setMany([1], 'replace');
    await tick();
    r.ed.layer = 'effect';
    r.ed.sync = true;
    await tick();
    // Every effect face of the part shows; face 1's corners are picked (the 3D pick read once).
    expect(r.ed.view.faces.length).toBe(api.facesOf(d, r.a).length);
    await r.ed.setEffect('shield');
    expect(r.host.sent[0]!.edits.map((e) => [e.op, e.args[0]])).toEqual([['tieToSystem', [{ part: r.a, faces: [1] }]]]);
  });

  it('sync off keeps the 3D pick', async () => {
    const r = await open();
    r.edit.sel.setMany([0, 1, 2], 'replace');
    await tick();
    expect(r.ed.sync).toBe(false);
    const before = r.pick.faces();
    r.ed.pickIsland(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!));
    expect(r.ed.picked.size).toBeGreaterThan(0);
    expect(r.pick.faces()).toEqual(before);
    // The 3D pick decides what shows: three faces.
    expect(r.ed.view.faces).toHaveLength(3);
  });

  it('sync on picks the faces of a picked island in 3D, and back', async () => {
    const r = await open();
    r.edit.sel.setMany([0], 'replace');
    await tick();
    r.ed.sync = true;
    await tick();
    // Every face of the part shows, and the 3D pick wins once: face 0's corners picked.
    expect(r.ed.view.faces).toHaveLength(api.facesOf(r.d, r.a).length);
    const corners = (faces: number[]) => r.ed.view.faces.flatMap((f, i) => (faces.includes(f.face) ? f.uvs.map((_, c) => `${i}:${c}`) : [])).sort();
    expect([...r.ed.picked].sort()).toEqual(corners([0]));
    // A pick here picks its faces in 3D: none, then every island boxed.
    const isl = r.ed.islands.find((i) => !i.faces.includes(0))!;
    r.ed.pickAll(false);
    expect(r.edit.sel.picked).toEqual([]);
    r.ed.boxPick([-1e6, -1e6, 1e6, 1e6], 'replace');
    expect(r.edit.sel.picked).toEqual(api.facesOf(r.d, r.a).map((_, i) => i));
    // A corner alone picks no face (a face is picked when all its corners are).
    r.ed.clickAt(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!), { shift: false, ctrl: false });
    expect(r.ed.picked.size).toBeGreaterThan(0);
    expect(r.edit.sel.picked).toEqual([]);
    // And back: a pick in 3D picks those faces' corners here.
    r.edit.sel.setMany([isl.faces[0]!], 'replace');
    await tick();
    expect([...r.ed.picked].sort()).toEqual(corners([isl.faces[0]!]));
  });

  // ---------------------------------------------------------------- Surface B final wave: T1 to T4

  /** Part a's faces 0 and 1 on slot 4 (a 64 x 64 sheet, tex-2), the rest on slot 0 (tex-1); a sheet piece tex-3 on slot 5. */
  async function twoTextures(o: { chosen?: string | null; flat?: boolean; unused?: boolean; saveLayout?: (picture: boolean) => void } = {}) {
    const base = rigDesign();
    const png = encodePng(64, 64, new Uint8Array(64 * 64 * 3).fill(200));
    let d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Two' }), api.setFaceAttributes(base.a, [0, 1], { texIndex: 4 })]).design;
    if (o.flat) d = api.applyEdit(d, api.setUVs({ part: base.a, face: 2 }, api.facesOf(d, base.a)[2]!.tris.flat().map((): [number, number] => [0.5, 0.5]))).design;
    const tex = (id: string, slot: number, rect?: [number, number, number, number]) => ({ id, name: id, source: { slot }, depth: 32 as const, dither: false, repeats: true, place: { slot, ...(rect ? { rect } : {}) } });
    const companion = { ...api.EMPTY_COMPANION, surface: { textures: [tex('tex-1', 0), tex('tex-2', 4), ...(o.unused ? [tex('tex-9', 6)] : [])], pins: [], repeatSize: null } } as unknown as api.Companion;
    const r = await open({ d, companion, chosen: { id: o.chosen === undefined ? 'tex-1' : o.chosen }, ...(o.saveLayout ? { saveLayout: o.saveLayout } : {}) });
    r.edit.sel.setMany([0, 1, 2, 3], 'replace');
    await tick();
    return { ...r, d, base };
  }
  const shownFaces = (ed: UvEditor) => ed.view.faces.map((f) => f.face);

  it('shows only the faces on the picked texture row', async () => {
    const r = await twoTextures();
    expect(shownFaces(r.ed)).toEqual([2, 3]);
    expect(r.ed.view.sel).toEqual([{ part: r.a, faces: [2, 3] }]);
    // Its image: tex-1 sits on slot 0 (no image there); the corners count only the shown faces.
    expect(r.el.dataset.corners).toBe(String(r.ed.view.faces.reduce((n, f) => n + f.uvs.length, 0)));
  });

  it('the Layout menu grays the layout with the picture, with the reason, for a row with neither layers nor an image in its slot', async () => {
    const w = globalThis.window as unknown as Record<string, unknown>;
    w.addEventListener = w.removeEventListener = () => undefined;
    const saved: boolean[] = [];
    const r = await twoTextures({ saveLayout: (picture) => void saved.push(picture) });
    const entries = (): [string | undefined, boolean, string][] => {
      r.el.querySelector('[data-action="layout"]')!.click();
      return r.el.querySelector('.floating-menu')!.querySelectorAll('button').map((b) => [b.dataset.id, b.disabled, b.title]);
    };
    // tex-1's slot has no image of its own; tex-2's has one.
    expect(entries()).toEqual([['plain', false, ''], ['picture', true, TEXT.surface.layers.rowMenu.noPicture]]);
    r.row('tex-2');
    await tick();
    expect(entries()).toEqual([['plain', false, ''], ['picture', false, '']]);
    r.el.querySelector('.floating-menu')!.querySelector('[data-id="picture"]')!.click();
    expect(saved).toEqual([true]);
    r.row(null);
    await tick();
    expect(entries().map((e) => e.slice(1))).toEqual([[true, TEXT.surface.layers.uvMenu.pick], [true, TEXT.surface.layers.uvMenu.pick]]);
  });

  it('the Layout menu grays both entries, with the reason the texture list\'s menu gives, for a texture no face uses', async () => {
    const w = globalThis.window as unknown as Record<string, unknown>;
    w.addEventListener = w.removeEventListener = () => undefined;
    const r = await twoTextures({ unused: true, chosen: 'tex-9', saveLayout: () => undefined });
    r.el.querySelector('[data-action="layout"]')!.click();
    const rows = r.el.querySelector('.floating-menu')!.querySelectorAll('button').map((b) => [b.dataset.id, b.disabled, b.title]);
    expect(rows).toEqual([['plain', true, TEXT.surface.layers.rowMenu.noFaces], ['picture', true, TEXT.surface.layers.rowMenu.noFaces]]);
  });

  it('follows the picked row when another row is picked', async () => {
    const r = await twoTextures();
    r.ed.boxPick([-1e6, -1e6, 1e6, 1e6], 'replace');
    expect(r.ed.picked.size).toBeGreaterThan(0);
    r.row('tex-2');
    await tick();
    expect(shownFaces(r.ed)).toEqual([0, 1]);
    // The picks of faces no longer shown are gone, and the image is tex-2's sheet.
    expect(r.ed.picked.size).toBe(0);
    expect(r.ed.uvCanvas.background.size).toEqual([64, 64]);
    // The 3D pick stays as it was.
    expect(r.edit.sel.picked).toEqual([0, 1, 2, 3]);
  });

  it('with no texture open it shows no faces, counts the picked ones by their textures, and with none picked says what to do', async () => {
    const r = await twoTextures({ chosen: null });
    const t = TEXT.surface.pane;
    expect(r.ed.view.faces).toEqual([]);
    expect(r.el.querySelector('.uv-figures')!.textContent).toBe('');
    expect(r.el.querySelector('.uv-picks')!.text()).toBe(`${t.picked('4', 4)}${t.others}${t.shows('2', 2)}tex-2${t.comma}${t.shows('2', 2)}tex-1${t.end}`);
    r.edit.sel.setMany([], 'replace');
    await tick();
    expect(r.ed.stage).toBe('looking');
    expect([r.el.querySelector('.pane-say')!.textContent, r.el.querySelector('.uv-picks')!.hidden]).toEqual([TEXT.surface.uv.openOne, true]);
  });

  it('a face that is stored as two triangles is counted once', async () => {
    const base = rigDesign();
    const half = (f: api.Face, k: number): api.Face => ({ ...f, type: 1, tris: [f.tris[k]!] });
    const made = api.applyEdit(base.d, api.addPartOfType('Mesh', { faces: (api.box([50, 0, 0], [54, 2, 1]) as api.Face[]).flatMap((f) => [half(f, 0), half(f, 1)]) })).design;
    const part = made.parts.at(-1)!.id;
    // Its first three faces are six triangles: the first face on another texture, one with no size on the picture.
    const d = api.applyEdits(made, [api.setFaceAttributes(part, [0, 1], { texIndex: 4 }), api.setUVs({ part, face: 4 }, [[0.5, 0.5], [0.5, 0.5], [0.5, 0.5]]), api.setUVs({ part, face: 5 }, [[0.5, 0.5], [0.5, 0.5], [0.5, 0.5]]), api.setUVs({ part, face: 2 }, [[0, 0], [1, 0], [1, 1]]), api.setUVs({ part, face: 3 }, [[0, 0], [1, 1], [0, 1]])]).design;
    const tex = (id: string, slot: number) => ({ id, name: id, source: { slot }, depth: 32 as const, dither: false, repeats: true, place: { slot } });
    const slot = api.faceSlot(api.facesOf(d, part)[2]!);
    const r = await open({ d, companion: { ...api.EMPTY_COMPANION, surface: { textures: [tex('tex-1', slot), tex('tex-2', 4)], pins: [], repeatSize: null } } as unknown as api.Companion });
    r.pick.set([{ part, faces: [0, 1, 2, 3, 4, 5] }]);
    await tick();
    const t = TEXT.surface.pane;
    expect(r.ed.view.faces).toHaveLength(4);
    expect(r.el.querySelector('.uv-picks')!.text()).toBe(`${t.picked('2', 2)}${t.others}${t.shows('1', 1)}tex-2${t.end}`);
    expect(r.ed.figures().flat).toBe(1);
    expect([countFaces([{ part, faces: [0, 1, 2, 3, 4, 5] }], d), countFaces([{ part, faces: [0, 1] }], d), countFaces([{ part, faces: 'all' }], d)]).toEqual([3, 1, 0]);
  });

  it("edits move only the shown faces' corners: a picked face on another texture keeps its UVs", async () => {
    const r = await twoTextures();
    const before = api.facesOf(r.host.design, r.a).map((f) => JSON.stringify(f.tris.map((t) => t.map((v) => v.uv))));
    r.ed.pickAll(true);
    await r.ed.flip('u');
    await r.ed.pin(true);
    const after = api.facesOf(r.host.design, r.a).map((f) => JSON.stringify(f.tris.map((t) => t.map((v) => v.uv))));
    expect(after[0]).toBe(before[0]);
    expect(after[1]).toBe(before[1]);
    expect(after[2]).not.toBe(before[2]);
    for (const x of r.host.sent) {
      const t = (x.edits[0]!.args[0] as { corners: { face: number }[] }).corners;
      expect(new Set(t.map((c) => c.face)), x.label).toEqual(new Set([2, 3]));
    }
    // The islands the worker is asked about are the shown faces too.
    expect(r.host.asked.every((q) => q.faces.every((s) => (s.faces as number[]).every((f) => f >= 2)))).toBe(true);
  });

  it('with Sync on, picks on other textures stay picked in 3D and the line under the pane counts them', async () => {
    const r = await twoTextures();
    const t = TEXT.surface.pane;
    expect(r.el.querySelector('.uv-picks')!.text()).toBe(`${t.picked('2', 2)}${t.others}${t.shows('2', 2)}tex-2${t.end}`);
    r.ed.sync = true;
    await tick();
    expect(shownFaces(r.ed).every((f) => f >= 2)).toBe(true);
    r.ed.pickAll(false);
    expect(r.edit.sel.picked).toEqual([0, 1]);
    r.ed.pickAll(true);
    expect(r.edit.sel.picked).toEqual([0, 1, ...shownFaces(r.ed)].sort((x, y) => x - y));
  });

  it('a sheet piece row shows only the faces in its rect', async () => {
    const base = rigDesign();
    const png = encodePng(64, 64, new Uint8Array(64 * 64 * 3).fill(200));
    const faces = api.facesOf(base.d, base.a);
    const inside = (f: number) => faces[f]!.tris.flat().map((_, k): [number, number] => [0.3 + 0.05 * (k % 3), 0.7 + 0.05 * (k % 2)]);
    const outside = (f: number) => faces[f]!.tris.flat().map((_, k): [number, number] => [0.8 + 0.01 * (k % 3), 0.1 + 0.01 * (k % 2)]);
    const d = api.applyEdits(base.d, [api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Sheet' }), api.setFaceAttributes(base.a, [0, 1], { texIndex: 4 }), api.setUVs({ part: base.a, face: 0 }, inside(0)), api.setUVs({ part: base.a, face: 1 }, outside(1))]).design;
    const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats: false, place: { slot: 4, rect: [16, 8, 32, 16] as [number, number, number, number] } }], pins: [], repeatSize: null } } as unknown as api.Companion;
    const r = await open({ d, companion });
    r.edit.sel.setMany([0, 1, 2], 'replace');
    await tick();
    expect(shownFaces(r.ed)).toEqual([0]);
    expect(r.ed.uvCanvas.background.rect).toEqual([16 / 64, 1 - 24 / 64, 48 / 64, 1 - 8 / 64]);
  });

  it("Effects layer shows the row's faces over the chosen effect's frame, other effects dimmed", async () => {
    const frames = new Map<number, THREE.Texture>();
    const frame = (e: number) => frames.get(e) ?? frames.set(e, new THREE.DataTexture(new Uint8Array(4), 1, 1)).get(e)!;
    const base = rigDesign();
    const d = api.applyEdits(base.d, [api.tieToSystem([{ part: base.a, faces: [2, 3] }], 'maneuver'), api.tieToSystem([{ part: base.a, faces: [4] }], 'shield')]).design;
    const r = await open({ d, frame });
    r.edit.sel.setMany([2, 3, 4], 'replace');
    await tick();
    r.ed.layer = 'effect';
    await tick();
    expect(shownFaces(r.ed)).toEqual([2, 3, 4]);
    expect(r.ed.uvCanvas.background.texture).toBe(frame(6));
    // Face 4 has another effect: its lines are dim, the maneuver faces' (picked) are bright.
    r.ed.pickAll(true);
    const lines = (o: THREE.LineSegments) => o.geometry.getAttribute('position').count;
    // Every face picked is no pick: nothing stands out. Faces 3 and 4 picked: only face 3 does.
    expect(lines(r.ed.uvCanvas.pickLines)).toBe(0);
    const want = (...fs: number[]) => {
      const c = new UvCanvas(new FakeEl('div') as never, { renderer: () => new CountingRenderer(), schedule: () => undefined });
      c.setFaces(r.ed.view, { picked: new Set(r.ed.view.faces.flatMap((f, i) => (fs.includes(f.face) ? f.uvs.map((_, k) => `${i}:${k}`) : []))), pinned: new Set() });
      return lines(c.pickLines);
    };
    r.ed.sync = true;
    r.edit.sel.setMany([3, 4], 'replace');
    await tick();
    expect(shownFaces(r.ed)).toEqual([2, 3, 4]);
    expect(want(3)).toBeGreaterThan(0);
    expect(lines(r.ed.uvCanvas.pickLines)).toBe(want(3));
  });

  it('frames the image on the first real size, and again until the user zooms', async () => {
    const r = await open();
    r.edit.sel.setMany([0, 1], 'replace');
    await tick();
    const want = (w: number, h: number) => {
      const b = r.ed.frameBox();
      return { px: 0.9 * Math.min(w / (b[2] - b[0]), h / (b[3] - b[1])), c: [(b[0] + b[2]) / 2, (b[1] + b[3]) / 2] };
    };
    r.ed.resized(500, 400);
    const a = want(500, 400);
    expect(r.ed.uvCanvas.pxPerUv).toBeCloseTo(a.px, 6);
    expect(r.ed.uvCanvas.toUv([250, 200])).toEqual([expect.closeTo(a.c[0]!, 6), expect.closeTo(a.c[1]!, 6)]);
    // Before a zoom a resize frames again; after one it leaves the view alone.
    r.ed.resized(800, 400);
    expect(r.ed.uvCanvas.pxPerUv).toBeCloseTo(want(800, 400).px, 6);
    r.ed.uvCanvas.zoomAt([10, 10], 2);
    const z = r.ed.uvCanvas.pxPerUv;
    r.ed.resized(600, 400);
    expect(r.ed.uvCanvas.pxPerUv).toBe(z);
    // Another row frames again.
    r.row(null);
    expect(r.ed.uvCanvas.pxPerUv).toBeCloseTo(0.9 * Math.min(600, 400), 6);
  });

  it('Home over the editor frames the editor, not the view; the period key frames the picked corners', async () => {
    const r = await open();
    r.edit.sel.setMany([0, 1], 'replace');
    await tick();
    r.ed.resized(500, 400);
    const area = r.el.querySelector('.uv-area')!;
    const k = (code: string) => ({ code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, target: null, preventDefault: () => undefined }) as never;
    // Away from the editor Home is the view's.
    r.ed.uvCanvas.zoomAt([10, 10], 3);
    const zoomed = r.ed.uvCanvas.pxPerUv;
    expect(r.ed.key(k('Home'))).toBe(false);
    expect(r.ed.uvCanvas.pxPerUv).toBe(zoomed);
    area.fire('pointerenter');
    expect(r.ed.key(k('Home'))).toBe(true);
    expect(r.ed.uvCanvas.pxPerUv).toBeCloseTo(0.9 * Math.min(500 / (r.ed.frameBox()[2] - r.ed.frameBox()[0]), 400 / (r.ed.frameBox()[3] - r.ed.frameBox()[1])), 6);
    // Frame selected: the picked corners fill the canvas.
    r.ed.clickAt(r.ed.uvCanvas.toPx(r.ed.view.faces[0]!.uvs[0]!), { shift: false, ctrl: false });
    const home = r.ed.uvCanvas.pxPerUv;
    expect(r.ed.key(k('Period'))).toBe(true);
    expect(r.ed.uvCanvas.pxPerUv).toBeGreaterThan(home);
  });

  it('figures leave out faces with no UV area and count them', async () => {
    const r = await twoTextures({ flat: true });
    // Face 2 shows one texel: left out of what the worker is asked, counted on the line.
    expect(shownFaces(r.ed)).toEqual([2, 3]);
    expect(r.host.asked.at(-1)!.faces).toEqual([{ part: r.a, faces: [3] }]);
    expect(r.ed.figures().flat).toBe(1);
    expect(r.el.querySelector('.uv-figures')!.textContent).toContain(TEXT.surface.uv.oneTexel(1));
  });

  it('figures cover the shown texture only', async () => {
    const r = await twoTextures();
    const asked = (row: string) => {
      r.row(row);
      return r.host.asked.at(-1)!.faces;
    };
    await tick();
    expect(asked('tex-1')).toEqual([{ part: r.a, faces: [2, 3] }]);
    await tick();
    expect(asked('tex-2')).toEqual([{ part: r.a, faces: [0, 1] }]);
  });

  // ---------------------------------------------------------------- UI follow-up Task 5: a trim sheet's stacks

  /** Faces 0, 1 and 2 of part a laid on one square, face 3 apart. */
  async function stacked(o: Parameters<typeof open>[0] = {}) {
    const base = rigDesign();
    const lay = (f: number, u: number) => {
      const places: string[] = [];
      const sq: [number, number][] = [[0, 0], [1, 0], [1, 1], [0, 1]];
      const tris = api.facesOf(base.d, base.a)[f]!.tris.flat();
      for (const v of tris) if (!places.includes(v.pos.join())) places.push(v.pos.join());
      return api.setUVs({ part: base.a, face: f }, tris.map((v): [number, number] => {
        const q = sq[places.indexOf(v.pos.join())]!;
        return [u + 0.2 * q[0], 0.4 + 0.2 * q[1]];
      }));
    };
    const r = await open({ d: api.applyEdits(base.d, [lay(0, 0.1), lay(1, 0.1), lay(2, 0.1), lay(3, 0.6)]).design, ...o });
    r.edit.sel.setMany([0, 1, 2, 3], 'replace');
    await tick();
    return r;
  }
  const count = (o: THREE.LineSegments) => o.geometry.getAttribute('position')?.count ?? 0;

  it('the island under the pointer stands out with its copies, and the figures line says how many faces lie there', async () => {
    const r = await stacked();
    const area = r.el.querySelector('.uv-area')!;
    const line = () => r.el.querySelector('.uv-figures')!.textContent;
    const plain = line();
    const over = (uv: [number, number]) => {
      const [x, y] = r.ed.uvCanvas.toPx(uv);
      area.fire('pointermove', { button: 0, clientX: x, clientY: y, shiftKey: false, ctrlKey: false, metaKey: false });
    };
    over([0.22, 0.45]);
    expect(r.ed.uvCanvas.hoveredFaces).toEqual([0, 1, 2]);
    expect(line()).toBe(`${TEXT.surface.uv.underPointer(3)} · ${plain}`);
    over([0.72, 0.45]);
    expect(r.ed.uvCanvas.hoveredFaces).toEqual([3]);
    expect(line()).toContain(TEXT.surface.uv.underPointer(1));
    // Off every face, and off the editor: as before.
    over([0.5, 0.05]);
    expect([r.ed.uvCanvas.hoveredFaces.length, line()]).toEqual([0, plain]);
    over([0.22, 0.45]);
    area.fire('pointerleave');
    expect([r.ed.uvCanvas.hoveredFaces.length, line()]).toEqual([0, plain]);
    // A click on the stack picks the island it picked before: the last one shown, alone.
    r.ed.mode = 'islands';
    r.ed.clickAt(r.ed.uvCanvas.toPx([0.22, 0.45]), { shift: false, ctrl: false });
    expect(new Set([...r.ed.picked].map((k) => k.split(':')[0]))).toEqual(new Set(['2']));
    expect(count(r.ed.uvCanvas.pickLines)).toBe(8);
  });

  it('a move clears the island under the pointer: nothing but the pick stands out while it runs', async () => {
    const r = await stacked();
    r.ed.pickAll(true);
    r.ed.hoverAt(r.ed.uvCanvas.toPx([0.22, 0.45]));
    expect(r.ed.uvCanvas.hoveredFaces).toHaveLength(3);
    r.ed.startTransform('move');
    expect(r.ed.uvCanvas.hoveredFaces).toHaveLength(0);
  });

  it('Face Lines in Options hides the lines, says so, and stays off when the editor is opened again', async () => {
    winListeners();
    const r = await stacked();
    const b = () => {
      r.el.querySelector('[data-action="options"]')!.click();
      return r.el.querySelector('.floating-menu')!.querySelector('[data-id="lines"]')!;
    };
    expect([b().textContent, b().title, b().classList.contains('current')]).toEqual([TEXT.surface.pane.option.lines, TEXT.surface.uv.linesTip, true]);
    expect(count(r.ed.uvCanvas.baseLines)).toBeGreaterThan(0);
    b().click();
    expect(b().classList.contains('current')).toBe(false);
    expect(count(r.ed.uvCanvas.baseLines)).toBe(0);
    r.ed.dispose();
    const again = await stacked();
    const off = [again.ed.lines, count(again.ed.uvCanvas.baseLines), again.host.sent.length];
    // Back on before anything is judged: the switch is the window's, so it would reach the other tests.
    again.ed.lines = true;
    expect(off).toEqual([false, 0, 0]);
    expect(count(again.ed.uvCanvas.baseLines)).toBeGreaterThan(0);
  });

  it('with Lines off and everything picked, G, R and S still draw what moves', async () => {
    const r = await stacked();
    r.ed.lines = false;
    r.ed.pickAll(true);
    const seen: number[] = [];
    for (const mode of ['move', 'rotate', 'scale'] as const) {
      r.ed.hoverAt(r.ed.uvCanvas.toPx([0.22, 0.45]));
      r.ed.startTransform(mode);
      r.el.querySelector('.uv-area')!.fire('pointermove', { button: 0, clientX: 40, clientY: 30, shiftKey: false, ctrlKey: false, metaKey: false });
      seen.push(count(r.ed.uvCanvas.pickLines));
      r.ed.key({ code: 'Escape', ctrlKey: false, shiftKey: false, altKey: false, metaKey: false, preventDefault: () => undefined } as never);
    }
    // Back on before anything is judged: the switch is the window's.
    r.ed.lines = true;
    for (const n of seen) expect(n).toBeGreaterThanOrEqual(16);
  });

  it("with Sync on and whole parts picked, nothing stands out; a library texture and an effect's frame show at their own shape", async () => {
    const frame = new THREE.DataTexture(new Uint8Array(4 * 32), 8, 4);
    const base = rigDesign();
    // Library texture 123 on the faces' slot: 256 x 8192.
    const slot = api.faceSlot(api.facesOf(base.d, base.a)[0]!);
    const d = api.applyEdits(base.d, [api.tieToSystem([{ part: base.a, faces: 'all' }], 'maneuver'), api.setPaletteSlot(slot, { texLibId: 123, image: null, imageName: null })]).design;
    let send: (() => void) | null = null;
    const asked: number[] = [];
    const r = await open({ d, frame: () => frame, editPart: null, host: (h) => void (h.libraryTexture = ((_id: number, max: number) => {
      asked.push(max);
      return new Promise((res) => (send = () => res({ ok: true, px: new Uint8Array(4 * 128), w: 1, h: 32, shownId: 123, level: 8 } as never)));
    }) as never) });
    r.w.selection.set([r.a]);
    r.ed.sync = true;
    await tick();
    expect(r.ed.picked.size).toBe(r.ed.view.faces.reduce((n, f) => n + f.uvs.length, 0));
    expect(count(r.ed.uvCanvas.pickLines)).toBe(0);
    // Its own shape before it arrives and after, whatever mip comes, and all of it asked for.
    expect(r.ed.uvCanvas.aspect).toBe(1 / 32);
    expect(Math.min(...asked)).toBeGreaterThanOrEqual(8192);
    send!();
    await tick();
    expect(r.ed.uvCanvas.aspect).toBe(1 / 32);
    r.ed.layer = 'effect';
    expect(r.ed.uvCanvas.aspect).toBe(2);
  });

  // ---------------------------------------------------------------- Surface C Task 15: panning and faces underneath

  const ev = (o: Record<string, unknown> = {}) => ({ button: 0, buttons: 1, pointerId: 1, clientX: 0, clientY: 0, shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, ...o });
  const keyEv = (code: string, m: { ctrl?: boolean; alt?: boolean; shift?: boolean; repeat?: boolean } = {}) =>
    ({ code, ctrlKey: m.ctrl ?? false, metaKey: false, altKey: m.alt ?? false, shiftKey: m.shift ?? false, repeat: m.repeat ?? false, target: null, preventDefault: () => undefined }) as never;
  /** The window's listeners (the editor hears a blur there), set before the editor is made. */
  function winListeners() {
    const w = (globalThis as unknown as { window: Record<string, unknown> }).window;
    const hs: Record<string, ((e: unknown) => void)[]> = {};
    w.addEventListener = (t: string, fn: (e: unknown) => void) => void (hs[t] = [...(hs[t] ?? []), fn]);
    w.removeEventListener = (t: string, fn: (e: unknown) => void) => void (hs[t] = (hs[t] ?? []).filter((f) => f !== fn));
    return { fire: (t: string) => (hs[t] ?? []).forEach((f) => f({ type: t })), count: (t: string) => (hs[t] ?? []).length };
  }
  async function pointerRig(o: { hover?: boolean; host?: (h: ReturnType<typeof rigHost>) => void } = {}) {
    const win = winListeners();
    const shown: { part: number; face: number }[][] = [];
    const r = await stacked({ ...(o.hover ? { hover: { show: (f: readonly unknown[] | null) => void shown.push((f ?? []) as never), dispose: () => undefined } } : {}), ...(o.host ? { host: o.host } : {}) });
    r.ed.resized(500, 400);
    const area = r.el.querySelector('.uv-area')!;
    area.fire('pointerenter');
    const centre = () => r.ed.uvCanvas.toPx([0.5, 0.5]);
    const faces = () => [...new Set([...r.ed.picked].map((k) => k.split(':')[0]!))].sort();
    const line = () => r.el.querySelector('.uv-figures')!.textContent;
    const down = (px: readonly [number, number], b: Record<string, unknown> = {}) => area.fire('pointerdown', ev({ clientX: px[0], clientY: px[1], ...b }));
    const move = (px: readonly [number, number], b: Record<string, unknown> = {}) => area.fire('pointermove', ev({ clientX: px[0], clientY: px[1], ...b }));
    const up = (px: readonly [number, number], b: Record<string, unknown> = {}) => area.fire('pointerup', ev({ clientX: px[0], clientY: px[1], buttons: 0, ...b }));
    const click = (px: readonly [number, number], b: Record<string, unknown> = {}) => (down(px, b), up(px, b));
    const spot = (uv: [number, number]) => r.ed.uvCanvas.toPx(uv);
    return { ...r, win, shown, area, centre, faces, line, down, move, up, click, spot };
  }
  const box = (el: FakeEl) => el.querySelector('.uv-box')!;

  it('a middle drag pans, so does a right drag, and a left drag the keymap binds to pan', async () => {
    const p = await pointerRig();
    const [x0, y0] = p.centre();
    p.down([100, 100], { button: 1, buttons: 4 });
    p.move([130, 90], { button: 1, buttons: 4 });
    p.up([130, 90], { button: 1 });
    expect(p.centre()).toEqual([x0 + 30, y0 - 10]);
    p.down([100, 100], { button: 2, buttons: 2 });
    p.move([95, 120], { button: 2, buttons: 2 });
    p.move([90, 130], { button: 2, buttons: 2 });
    p.up([90, 130], { button: 2 });
    // A press the view also gives a menu to waits out the click's few pixels, then pans from there, as the view does.
    expect(p.centre()).toEqual([x0 + 25, y0]);
    // Nothing was picked or boxed on the way.
    expect([p.faces(), box(p.el).hidden]).toEqual([[], true]);
    // The user's own binding: Shift with the left button pans, and a plain left drag still draws a box.
    const keymap = effectiveKeymap([{ action: 'nav.pan', context: 'window', chords: [{ code: 'Mouse0', shift: true, gesture: 'drag' }] }]);
    (p.w.ctx as unknown as { keymap: () => typeof keymap }).keymap = () => keymap;
    const [x1, y1] = p.centre();
    p.down([100, 100], { shiftKey: true });
    p.move([120, 100], { shiftKey: true });
    p.move([150, 120], { shiftKey: true });
    p.up([150, 120], { shiftKey: true });
    expect(p.centre()[0] - x1).toBeGreaterThan(20);
    expect(p.centre()[1] - y1).toBeGreaterThan(10);
    p.down([100, 100]);
    p.move([150, 150]);
    expect(box(p.el).hidden).toBe(false);
    p.up([150, 150]);
  });

  it('with Emulate 3 Button Mouse on, Alt with a left drag pans; off, it draws a box as before', async () => {
    const p = await pointerRig();
    const [x0] = p.centre();
    p.down([100, 100], { altKey: true });
    p.move([140, 100], { altKey: true });
    p.up([140, 100], { altKey: true });
    expect(p.centre()[0]).toBe(x0);
    (p.w.ctx as unknown as { emulate: () => boolean }).emulate = () => true;
    p.down([100, 100], { altKey: true });
    p.move([110, 100], { altKey: true });
    p.move([140, 100], { altKey: true });
    p.up([140, 100], { altKey: true });
    expect(p.centre()[0]).toBeGreaterThan(x0 + 20);
  });

  it('Space with a left drag pans, with a grab cursor while it is held over the editor; letting go brings the box back', async () => {
    const p = await pointerRig();
    const [x0, y0] = p.centre();
    expect(p.ed.key(keyEv('Space'))).toBe(true);
    expect(p.el.classList.contains('pan-ready')).toBe(true);
    // A held Space repeats its key events; they stay the editor's.
    expect(p.ed.key(keyEv('Space', { repeat: true }))).toBe(true);
    p.down([100, 100]);
    p.move([130, 140]);
    expect(p.el.classList.contains('panning')).toBe(true);
    p.up([130, 140]);
    expect(p.el.classList.contains('panning')).toBe(false);
    expect(p.centre()).toEqual([x0 + 30, y0 + 40]);
    // A click in place picks nothing, and no box showed.
    p.click(p.spot([0.22, 0.45]));
    expect([p.faces(), box(p.el).hidden]).toEqual([[], true]);
    p.ed.keyUp(keyEv('Space'));
    expect(p.el.classList.contains('pan-ready')).toBe(false);
    p.down([100, 100]);
    p.move([160, 160]);
    expect(box(p.el).hidden).toBe(false);
    p.up([160, 160]);
    expect(p.centre()).toEqual([x0 + 30, y0 + 40]);
  });

  it("Space leaves the other keys alone: Shift+Space is still the tool menu, and away from the editor it is the view's", async () => {
    const p = await pointerRig();
    expect(p.ed.key(keyEv('Space', { shift: true }))).toBe(false);
    expect(p.ed.spaceHeld).toBe(false);
    expect(p.ed.key(keyEv('Space', { ctrl: true }))).toBe(true);
    expect(p.ed.spaceHeld).toBe(false);
    p.area.fire('pointerleave');
    expect(p.ed.key(keyEv('Space'))).toBe(false);
    expect(p.ed.spaceHeld).toBe(false);
    // Held over the editor, then the pointer leaves and the key is let go there: released.
    p.area.fire('pointerenter');
    p.ed.key(keyEv('Space'));
    p.area.fire('pointerleave');
    p.ed.keyUp(keyEv('Space'));
    expect(p.ed.spaceHeld).toBe(false);
    expect(p.el.classList.contains('pan-ready')).toBe(false);
  });

  it("Space is in the keymap's UV layer and F1's list, and the Pan button names the other ways with the current keys", async () => {
    const row = KEYMAP.find((b) => b.action === 'uv.pan')!;
    expect([row.context, row.chords]).toEqual(['uv', [{ code: 'Space' }]]);
    const p = await pointerRig();
    const b = p.el.querySelector('[data-toggle="pan"]')!;
    expect(b.attrs['aria-label']).toBe(TEXT.surface.uv.pan);
    const u = TEXT.surface.uv;
    const ways = [u.panHold(chordText({ code: 'Space' })), ...(['nav.orbit', 'nav.pan'] as const).map((a) => withKeys(`{drag:${a}}`, KEYMAP))];
    expect(b.title).toBe(u.panTip(ways.join(u.panJoin)));
    expect(b.title).not.toContain(TEXT.surface.uv.panEmulate);
    // The tip follows the bindings and Emulate 3 Button Mouse.
    (p.w.ctx as unknown as { emulate: () => boolean }).emulate = () => true;
    (p.w.ctx as unknown as { keymap: () => typeof KEYMAP }).keymap = () => effectiveKeymap([{ action: 'uv.pan', context: 'uv', chords: [{ code: 'KeyH' }] }]);
    p.ed.mode = 'edges';
    expect(b.title).toContain(chordText({ code: 'KeyH' }));
    expect(b.title).toContain(TEXT.surface.uv.panEmulate);
    expect(b.title).not.toContain(chordText({ code: 'Space' }));
  });

  it('the Pan button makes a left drag pan while a click in place still picks, and Esc or the button turns it off', async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const b = p.el.querySelector('[data-toggle="pan"]')!;
    b.fire('click');
    expect([b.classList.contains('on'), b.attrs['aria-pressed'], p.el.classList.contains('pan-ready')]).toEqual([true, 'true', true]);
    const [x0, y0] = p.centre();
    p.down([100, 100]);
    p.move([102, 101]);
    p.move([130, 120]);
    p.move([150, 150]);
    p.up([150, 150]);
    expect(p.centre()[0]).toBeGreaterThan(x0 + 15);
    expect(p.centre()[1]).toBeGreaterThan(y0 + 25);
    expect(p.faces()).toEqual([]);
    p.click(p.spot([0.72, 0.45]));
    expect(p.faces()).toEqual(['3']);
    // Esc over the editor turns it off, and only then does the key mean the view's again.
    expect(p.ed.key(keyEv('Escape'))).toBe(true);
    expect([b.classList.contains('on'), p.el.classList.contains('pan-ready'), p.ed.panTool]).toEqual([false, false, false]);
    // Esc on the header (the pointer not over the canvas) turns it off too; the button toggles.
    b.fire('click');
    p.area.fire('pointerleave');
    p.el.fire('pointerenter');
    expect(p.ed.key(keyEv('Escape'))).toBe(true);
    expect(p.ed.panTool).toBe(false);
    b.fire('click');
    b.fire('click');
    expect(p.ed.panTool).toBe(false);
  });

  it('a release outside the editor, a lost capture, a cancelled pointer or a blur never leaves it panning or boxing', async () => {
    const p = await pointerRig();
    const [x0] = p.centre();
    const pans = () => p.centre()[0] - x0;
    // The release happened outside, so no pointerup came: the next move holds no button.
    p.down([100, 100], { button: 1, buttons: 4 });
    p.move([120, 100], { button: 1, buttons: 4 });
    p.move([140, 100], { button: 1, buttons: 0 });
    p.move([200, 100], { button: 1, buttons: 0 });
    expect(pans()).toBe(20);
    expect(p.el.classList.contains('panning')).toBe(false);
    // A pointer the system took (cancel), and a capture lost with a button still down.
    p.down([100, 100], { button: 1, buttons: 4 });
    p.move([110, 100], { button: 1, buttons: 4 });
    p.area.fire('pointercancel', ev({ button: 1, buttons: 0 }));
    p.move([300, 100], { button: 1, buttons: 4 });
    expect(pans()).toBe(30);
    p.down([100, 100], { button: 1, buttons: 4 });
    p.move([105, 100], { button: 1, buttons: 4 });
    p.area.fire('lostpointercapture', ev({ button: 1, buttons: 4 }));
    p.move([300, 100], { button: 1, buttons: 4 });
    expect(pans()).toBe(35);
    // A normal release also loses the capture, afterwards: nothing to drop.
    p.down([100, 100], { button: 1, buttons: 4 });
    p.move([110, 100], { button: 1, buttons: 4 });
    p.up([110, 100], { button: 1 });
    p.area.fire('lostpointercapture', ev({ button: 1, buttons: 0 }));
    expect(pans()).toBe(45);
    // A window that loses focus with Space down, mid-drag.
    p.ed.key(keyEv('Space'));
    p.down([100, 100]);
    p.move([120, 100]);
    p.win.fire('blur');
    p.move([400, 100]);
    expect([p.ed.spaceHeld, p.el.classList.contains('pan-ready'), p.el.classList.contains('panning'), pans()]).toEqual([false, false, false, 65]);
    p.up([400, 100]);
    expect(p.faces()).toEqual([]);
  });

  it('a box that loses its pointer, or meets another button, is called off and picks nothing', async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const inside = p.spot([0.22, 0.45]);
    const around = (): [number, number, number, number] => [inside[0] - 40, inside[1] - 40, inside[0] + 40, inside[1] + 40];
    const drag = () => {
      p.down([around()[0], around()[1]]);
      p.move([around()[2], around()[3]]);
    };
    drag();
    expect(box(p.el).hidden).toBe(false);
    p.area.fire('pointercancel', ev({ buttons: 0 }));
    expect(box(p.el).hidden).toBe(true);
    p.up([around()[2], around()[3]]);
    expect(p.faces()).toEqual([]);
    // Let go outside the editor: the next move holds no button.
    drag();
    p.move([around()[2] + 5, around()[3]], { buttons: 0 });
    expect(box(p.el).hidden).toBe(true);
    p.up([around()[2], around()[3]]);
    expect(p.faces()).toEqual([]);
    // A right press during the box calls it off.
    drag();
    p.down([200, 200], { button: 2, buttons: 3 });
    expect(box(p.el).hidden).toBe(true);
    p.up([around()[2], around()[3]], { button: 2 });
    p.up([around()[2], around()[3]]);
    expect(p.faces()).toEqual([]);
    // A box that goes on as before.
    drag();
    p.up([around()[2], around()[3]]);
    expect(p.faces().length).toBeGreaterThan(0);
  });

  it('G, R or S under way ends a pan and a box in progress, and the editor is not stuck after it', async () => {
    const p = await pointerRig();
    p.ed.pickAll(true);
    const [x0] = p.centre();
    p.down([100, 100], { button: 1, buttons: 4 });
    p.move([120, 100], { button: 1, buttons: 4 });
    expect(p.ed.startTransform('move')).toBe(true);
    p.ed.key(keyEv('Escape'));
    p.move([300, 100], { button: 1, buttons: 4 });
    expect(p.centre()[0]).toBe(x0 + 20);
    expect(p.el.classList.contains('panning')).toBe(false);
    p.down([100, 100]);
    p.move([160, 160]);
    expect(box(p.el).hidden).toBe(false);
    p.ed.startTransform('rotate');
    expect(box(p.el).hidden).toBe(true);
    p.ed.key(keyEv('Escape'));
    p.up([160, 160]);
    p.move([200, 200], { buttons: 0 });
    expect(box(p.el).hidden).toBe(true);
    // Space held through a move still pans after it.
    p.ed.key(keyEv('Space'));
    p.ed.startTransform('scale');
    p.ed.key(keyEv('Escape'));
    p.ed.keyUp(keyEv('Space'));
    expect(p.ed.spaceHeld).toBe(false);
  });

  it('a click takes the face on top, a click again in the same place the next one underneath, and after the last the top again', async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const at = p.spot([0.22, 0.45]);
    const taken: string[][] = [];
    for (let i = 0; i < 4; i++) {
      p.click(at);
      taken.push(p.faces());
    }
    expect(taken).toEqual([['2'], ['1'], ['0'], ['2']]);
    // Within the click distance is the same place; farther, or on another stack, starts at the top again.
    p.click([at[0] + 2, at[1]]);
    expect(p.faces()).toEqual(['1']);
    p.click(p.spot([0.72, 0.45]));
    expect(p.faces()).toEqual(['3']);
    p.click(at);
    expect(p.faces()).toEqual(['2']);
    p.click([at[0] + 30, at[1]]);
    p.click(at);
    expect(p.faces()).toEqual(['2']);
  });

  it('a change to the faces shown starts the run at the top again', async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const at = p.spot([0.22, 0.45]);
    p.click(at);
    p.click(at);
    expect(p.faces()).toEqual(['1']);
    // Face 3 leaves the pick: the same three faces lie under the place, but the run is over.
    p.edit.sel.setMany([3], 'remove');
    await tick();
    p.click(at);
    expect(p.faces()).toEqual(['2']);
    // So does another pick mode.
    p.click(at);
    p.ed.mode = 'corners';
    p.click(p.spot([0.1, 0.4]));
    // Corners: the first click takes every copy's corners there.
    expect(p.faces()).toEqual(['0', '1', '2']);
  });

  it('each pick mode cycles what it takes: corners by island, edges by face', async () => {
    const p = await pointerRig();
    p.ed.mode = 'corners';
    const corner = p.spot([0.1, 0.4]);
    const seen: string[][] = [];
    for (let i = 0; i < 5; i++) {
      p.click(corner);
      seen.push(p.faces());
    }
    // The first click takes every copy's corners, as it always did; the clicks after it take one island's, from the top, then back to all.
    expect(seen).toEqual([['0', '1', '2'], ['2'], ['1'], ['0'], ['0', '1', '2']]);
    p.ed.mode = 'edges';
    const edge = p.spot([0.2, 0.4]);
    const says: string[] = [];
    for (let i = 0; i < 4; i++) {
      p.click(edge);
      says.push(p.line()!.split(' · ')[0]!);
    }
    expect(says).toEqual([1, 2, 3, 1].map((i) => TEXT.surface.uv.hereOf(i, 3)));
  });

  it("what the click took is lit alone here and in the view, and the figures line says '2 of 3 here' and to click again", async () => {
    const p = await pointerRig({ hover: true });
    p.ed.mode = 'islands';
    const at = p.spot([0.22, 0.45]);
    p.click(at);
    p.click(at);
    const u = TEXT.surface.uv;
    expect(p.ed.uvCanvas.hoveredFaces).toEqual([1]);
    expect(p.shown.at(-1)!.map((f) => f.face)).toEqual([1]);
    expect(p.line()!.startsWith(`${u.hereOf(2, 3)} · ${u.clickAgain} · `)).toBe(true);
    // The hover keeps it while the pointer stays in the place, then goes back to what is under the pointer.
    p.move([at[0] + 2, at[1]], { buttons: 0 });
    expect(p.ed.uvCanvas.hoveredFaces).toEqual([1]);
    expect(p.line()).toContain(u.hereOf(2, 3));
    p.move([at[0] + 40, at[1]], { buttons: 0 });
    // Away from the place the pick still says it is one of three, but no longer offers a click.
    expect(p.line()!.startsWith(u.hereOf(2, 3))).toBe(true);
    expect(p.line()).not.toContain(u.clickAgain);
    // Back in the place the run began, the next click would take the third, and the line still says where it is.
    p.move(at, { buttons: 0 });
    expect(p.ed.uvCanvas.hoveredFaces).toEqual([1]);
    // A click on another stack ends the run: then the place shows everything under the pointer again.
    const one = p.spot([0.72, 0.45]);
    p.click(one);
    // One thing there: no second click to ask for.
    expect(p.line()!.startsWith(u.hereOf(1, 1))).toBe(true);
    expect(p.line()).not.toContain(u.clickAgain);
    p.move(at, { buttons: 0 });
    expect(p.ed.uvCanvas.hoveredFaces).toEqual([0, 1, 2]);
    expect(p.line()).toContain(u.underPointer(3));
  });

  it('Shift adds and Ctrl takes away the face the run is at', async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const at = p.spot([0.22, 0.45]);
    p.click(at);
    p.click(at, { shiftKey: true });
    expect(p.faces()).toEqual(['1', '2']);
    p.click(at, { ctrlKey: true });
    expect(p.faces()).toEqual(['1', '2']);
    p.click(at, { ctrlKey: true });
    expect(p.faces()).toEqual(['1']);
  });

  it("a double click picks the island its first click took, not the next one down; with Shift it adds it", async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const at = p.spot([0.22, 0.45]);
    p.click(at);
    p.click(at);
    p.area.fire('dblclick', ev({ clientX: at[0], clientY: at[1] }));
    expect(p.faces()).toEqual(['2']);
    // The run is back at the first one: the line says so, and the next click takes the one under it.
    expect(p.line()).toContain(TEXT.surface.uv.hereOf(1, 3));
    p.click(at);
    expect(p.faces()).toEqual(['1']);
  });

  it('a double click with Shift adds its first click\'s island and nothing from its second; with Ctrl it takes that island away', async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const at = p.spot([0.22, 0.45]);
    p.click(p.spot([0.72, 0.45]));
    expect(p.faces()).toEqual(['3']);
    const dbl = (m: Record<string, unknown>) => (p.click(at, m), p.click(at, m), p.area.fire('dblclick', ev({ clientX: at[0], clientY: at[1], ...m })));
    dbl({ shiftKey: true });
    expect(p.faces()).toEqual(['2', '3']);
    // The next click in the place goes on from the first: the second island down.
    p.click(at);
    expect(p.faces()).toEqual(['1']);
    p.click(p.spot([0.72, 0.45]));
    p.click(at, { shiftKey: true });
    expect(p.faces()).toEqual(['2', '3']);
    // A click on nothing ends the run, so the double click's first click is the top one.
    p.click([5, 395], { shiftKey: true });
    dbl({ ctrlKey: true });
    expect(p.faces()).toEqual(['3']);
  });

  it('Corners: the first click takes every copy there, the next ones one island each, and the line says which, to the end of the pick', async () => {
    const p = await pointerRig({ hover: true });
    p.ed.mode = 'corners';
    const u = TEXT.surface.uv;
    const corner = p.spot([0.1, 0.4]);
    p.click(corner);
    expect(p.faces()).toEqual(['0', '1', '2']);
    expect(p.line()!.startsWith(`${u.allTogether(3)} · ${u.clickAgain}`)).toBe(true);
    expect(p.ed.uvCanvas.hoveredFaces).toEqual([0, 1, 2]);
    expect(p.shown.at(-1)!.map((f) => f.face)).toEqual([0, 1, 2]);
    p.click(corner);
    expect(p.faces()).toEqual(['2']);
    expect(p.ed.uvCanvas.hoveredFaces).toEqual([2]);
    expect(p.shown.at(-1)!.map((f) => f.face)).toEqual([2]);
    expect(p.line()!.startsWith(`${u.hereOf(1, 3)} · ${u.clickAgain}`)).toBe(true);
    // The pointer leaves, a move starts: the line still says the copies would stay.
    p.area.fire('pointerleave');
    expect(p.line()!.startsWith(u.hereOf(1, 3))).toBe(true);
    expect(p.line()).not.toContain(u.clickAgain);
    expect(p.ed.startTransform('move')).toBe(true);
    expect(p.line()!.startsWith(u.hereOf(1, 3))).toBe(true);
    p.ed.key(keyEv('Escape'));
    // Over the editor again, away from the place: the pick's note leads, then what is under the pointer.
    p.move(p.spot([0.72, 0.45]), { buttons: 0 });
    expect(p.line()!.startsWith(`${u.hereOf(1, 3)} · ${u.underPointer(1)}`)).toBe(true);
    // Another click in the place goes on from the second; the pick changing ends the note.
    p.click(corner);
    expect(p.faces()).toEqual(['1']);
    expect(p.line()!.startsWith(u.hereOf(2, 3))).toBe(true);
    p.ed.pickAll(true);
    p.area.fire('pointerleave');
    expect(p.line()).not.toContain(u.hereOf(2, 3));
    // One island there: nothing extra to take first, and nothing to say.
    const one = p.spot([0.6, 0.4]);
    p.click(one);
    p.click(one);
    expect(p.faces()).toEqual(['3']);
    expect(p.line()).not.toContain(u.allTogether(1));
  });

  it('a zoom or a pan between two clicks starts the run again, as the same pixel is another place', async () => {
    const p = await pointerRig();
    p.ed.mode = 'islands';
    const at = p.spot([0.22, 0.45]);
    p.click(at);
    expect(p.faces()).toEqual(['2']);
    p.area.fire('wheel', ev({ clientX: at[0], clientY: at[1], deltaY: -1 }));
    p.click(at);
    expect(p.faces()).toEqual(['2']);
    p.click(at);
    expect(p.faces()).toEqual(['1']);
    p.down([300, 300], { button: 1, buttons: 4 });
    p.move([310, 300], { button: 1, buttons: 4 });
    p.up([310, 300], { button: 1 });
    p.click(at);
    expect(p.faces()).toEqual(['2']);
  });

  it("the '2 of 5 here' line and the run follow the islands the worker sends and what an undo leaves there", async () => {
    let send: (() => void) | null = null;
    const p = await pointerRig({
      host: (h) => {
        const real = h.uvIslands.bind(h);
        h.uvIslands = async (faces, layer) => {
          const a = await real(faces, layer);
          await new Promise<void>((res) => (send = res));
          // The answer joins the islands of faces 1 and 2 into one.
          const x = a.islands.find((i) => i.faces.includes(1)), y = a.islands.find((i) => i.faces.includes(2));
          return x && y && x !== y ? { ...a, islands: [...a.islands.filter((i) => i !== x && i !== y), { ...x, faces: [...x.faces, ...y.faces] }] } : a;
        };
      },
    });
    p.ed.mode = 'corners';
    const corner = p.spot([0.1, 0.4]);
    // Before the islands come every face is one thing: one click, one thing there.
    p.click(corner);
    expect(p.line()).toContain(TEXT.surface.uv.hereOf(1, 1));
    send!();
    await tick();
    await tick();
    // Now two islands lie there: the old label is gone, and the place shows what is under the pointer.
    expect(p.line()).not.toContain(TEXT.surface.uv.hereOf(1, 1));
    expect(p.line()).toContain(TEXT.surface.uv.underPointer(3));
    p.click(corner);
    p.click(corner);
    expect(p.line()!.startsWith(TEXT.surface.uv.hereOf(1, 2))).toBe(true);
    // An undo that changes the faces there: the note is dropped, not left saying how many were.
    p.host.mark = 'm2';
    p.edit.sel.setMany([2], 'remove');
    await tick();
    expect(p.line()).not.toContain(TEXT.surface.uv.hereOf(1, 2));
  });
});
