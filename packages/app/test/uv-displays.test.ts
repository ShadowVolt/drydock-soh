// SPDX-License-Identifier: MIT
// The Surface tab's UV displays (Surface B Task 5): drawn over the picked faces in the view's overlays only; Density
// against the target Auto aims at; Seams solid on UV breaks and dashed on marks for the next unwrap.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { FOV_DEG } from '../src/renderer/view/camera-math';
import { VIEW_COLOURS } from '../src/renderer/theme';
import { BUSY_AFTER_MS, checkerImage, checkerRepeats, densityColor, stretchColor, UvDisplays, type UvDisplayDeps } from '../src/renderer/view/uv-displays';
import type { UvDisplayAnswer } from '../src/shared/doc-protocol';
import { TEXT } from '../src/shared/text';
import { askedSteps, figsSig, type UvDisplayItem, type UvDisplayUnit } from '../src/shared/uv-display';
import { uvViewOf } from '../src/renderer/surface/uv-pick';
import { questions } from '../src/shared/questions';
import { rigDesign } from './helpers/uv-rig';
import { pictureRig } from './helpers/uv-menus';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';
import { bigPart } from './helpers/big-part';

const rgb = (hex: number): number[] => [((hex >> 16) & 255) / 255, ((hex >> 8) & 255) / 255, (hex & 255) / 255];

/** The worker's whole job run at once, as the document worker would answer it. */
export function runAll(d: api.Design, c: api.Companion, items: readonly UvDisplayItem[]): UvDisplayUnit[][] {
  const g = askedSteps(questions.uvDisplay, { design: d, companion: c }, items);
  for (;;) {
    const r = g.next();
    if (r.done) return r.value;
  }
}

/** The worker's whole answer, with the sig it sends beside the figures. */
export function answerOf(d: api.Design, c: api.Companion, items: readonly UvDisplayItem[]): Extract<UvDisplayAnswer, { ok: true }> {
  return { ok: true, items: runAll(d, c, items), ...(items.some((i) => i.figs) ? { sig: figsSig(d, c) } : {}) };
}

/** Displays over `d` whose asks the test answers itself (`ask`), or the worker's whole answer by default; every ask recorded. */
export function displays(d: api.Design, companion: api.Companion, faces: api.UvSelection[], o: { ask?: UvDisplayDeps['ask'] } = {}) {
  const overlays = new THREE.Group();
  const host = { design: d, companion, mark: 'm1' };
  const state = { faces, host };
  const asked: UvDisplayItem[][] = [];
  const said: (string | null)[] = [];
  const problems: string[] = [];
  let changed = 0;
  const x = new UvDisplays({
    overlays: () => overlays,
    invalidate: () => undefined,
    host: () => state.host,
    faces: () => state.faces,
    ask:
      o.ask ??
      (async (items) => {
        asked.push(items);
        return answerOf(state.host.design, state.host.companion, items);
      }),
    changed: () => void changed++,
    say: (text, kind) => void (kind === 'problem' ? problems.push(text!) : said.push(text)),
  });
  return { x, overlays, host, state, asked, said, problems, changes: () => changed };
}

afterEach(() => {
  vi.useRealTimers();
});

describe('the UV displays', () => {
  it('Checker is drawn only in the view and never written', async () => {
    const r = rigDesign();
    const bytes = api.saveDesign(r.d);
    const text = api.writeCompanion(api.EMPTY_COMPANION);
    const { x, overlays, host } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }]);
    x.toggle('checker');
    await x.idle();
    expect(x.on('checker')).toBe(true);
    // A mesh over the picked faces in the view's overlays, textured with the numbered grid on their UVs.
    expect(overlays.children).toContain(x.group);
    const mesh = x.group.children.find((c) => c.userData.fill) as THREE.Mesh;
    expect(mesh.userData.kind).toBe('checker');
    expect(((mesh.material as THREE.MeshBasicMaterial).map as THREE.DataTexture).image.width).toBe(256);
    expect(x.drawn.faces).toBe(api.facesOf(r.d, r.a).length);
    expect(mesh.geometry.getAttribute('uv').count).toBe(api.facesOf(r.d, r.a).reduce((n, f) => n + f.tris.length * 3, 0));
    x.toggle('checker');
    await x.idle();
    expect(overlays.children).not.toContain(x.group);
    // The design and its companion are as they were: nothing written.
    expect(Buffer.from(api.saveDesign(host.design)).equals(Buffer.from(bytes))).toBe(true);
    expect(api.writeCompanion(host.companion)).toBe(text);
    // The grid: two colors in turn, a number in each square.
    const img = checkerImage(64, 2);
    const at = (px: number, py: number) => [...img.slice((py * 64 + px) * 4, (py * 64 + px) * 4 + 3)];
    expect(at(31, 0)).not.toEqual(at(32, 0));
    expect(new Set(Array.from({ length: 32 * 32 }, (_, i) => at(i % 32, 32 + Math.floor(i / 32)).join())).size).toBe(2);
    // Density turns the checker off: the fills replace one another.
    x.toggle('checker');
    await x.idle();
    x.toggle('density');
    await x.idle();
    expect([x.on('checker'), x.on('density')]).toEqual([false, true]);
    x.dispose();
  });

  it("the Checker's squares are square in the texels of each face's image (Surface C Task 13, F5)", async () => {
    expect([checkerRepeats([256, 2048]), checkerRepeats([1024, 64]), checkerRepeats([64, 64]), checkerRepeats([1, 1])]).toEqual([[1, 8], [16, 1], [1, 1], [1, 1]]);
    const base = rigDesign();
    const pts = api.facesOf(base.d, base.a)[0]!.tris.flat().map((v) => v.uv);
    for (const [w, h] of [[256, 2048], [300, 700], [2048, 64], [1, 1], [128, 128]] as const) {
      const slot = api.faceSlot(api.facesOf(base.d, base.a)[0]!);
      const d = api.applyEdit(base.d, api.setPaletteSlot(slot, { texLibId: 0, image: encodePng(w, h, new Uint8Array(w * h * 3)), imageName: 'Strip' })).design;
      const { x, host } = displays(d, api.EMPTY_COMPANION, [{ part: base.a, faces: [0] }]);
      x.toggle('checker');
      await x.idle();
      const shown = (): number[][] => {
        const a = (x.group.children.find((c) => c.userData.fill) as THREE.Mesh).geometry.getAttribute('uv');
        return pts.map((_, i) => [a.getX(i), a.getY(i)]);
      };
      const least = Math.min(w, h);
      const want = (k: readonly [number, number]) => pts.map((p) => [Math.fround(p[0] * k[0]), Math.fround(p[1] * k[1])]);
      expect(shown(), `${w} x ${h}`).toEqual(want([w / least, h / least]));
      // The slot's image changed under corners already held: the squares follow it, with nothing asked again.
      host.design = api.applyEdit(d, api.setPaletteSlot(slot, { texLibId: 121, image: null, imageName: null })).design;
      x.refresh();
      await x.idle();
      expect(shown()).toEqual(want([2, 1]));
      x.dispose();
    }
  });

  it('the fills are drawn on the side of each face seen from outside (Surface C Task 13)', async () => {
    const r = rigDesign();
    const { x } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }]);
    for (const kind of ['checker', 'density', 'stretch'] as const) {
      x.toggle(kind);
      await x.idle();
      const mesh = x.group.children.find((c) => c.userData.fill) as THREE.Mesh;
      const p = mesh.geometry.getAttribute('position');
      const at = (i: number) => new THREE.Vector3(p.getX(i), p.getY(i), p.getZ(i));
      let i = 0;
      for (const f of api.facesOf(r.d, r.a)) for (const t of f.tris) {
        // three's front is counter-clockwise: (b - a) x (c - a) points out of it.
        const front = at(i + 1).sub(at(i)).cross(at(i + 2).sub(at(i))).dot(new THREE.Vector3(...t[0]!.normal)) > 0 ? THREE.FrontSide : THREE.BackSide;
        expect((mesh.material as THREE.Material).side, `${kind}, corner ${i}`).toBe(front);
        i += 3;
      }
    }
    x.dispose();
  });

  it('Density colors faces by px per foot against the target', async () => {
    const pic = pictureRig(false);
    const target = api.densityTarget('hull');
    // Faces 0 and 1 of part A on the 256 px picture: face 0 at a quarter of the target, face 1 at the target. Each face
    // laid flat at k px per foot: its UVs its own two longest axes scaled by k / 256.
    const at = (f: number, k: number): [number, number][] => {
      const pts = api.facesOf(pic.d, pic.a)[f]!.tris.flat().map((v) => v.pos);
      const ax = [0, 1, 2].filter((j) => new Set(pts.map((p) => p[j])).size > 1);
      return pts.map((p) => [0.05 + (p[ax[0]!]! * k) / 256, 0.05 + (p[ax[1]!]! * k) / 256]);
    };
    const d = api.applyEdits(pic.d, [api.setUVs({ part: pic.a, face: 0 }, at(0, target / 4)), api.setUVs({ part: pic.a, face: 1 }, at(1, target))]).design;
    const { x } = displays(d, pic.companion, [{ part: pic.a, faces: [0, 1] }]);
    x.toggle('density');
    await x.idle();
    const near = rgb(VIEW_COLOURS.uvDensityNear);
    expect(x.faceColor(pic.a, 1)!.map((v) => +v.toFixed(3))).toEqual(near.map((v) => +v.toFixed(3)));
    const under = x.faceColor(pic.a, 0)!;
    expect(under).toEqual(densityColor(target / 4, target).map((v) => Math.fround(v)));
    expect(under[2]).toBeGreaterThan(under[0]!);
    // The color rule: green near (within a quarter), blue under, red over, grey with no density.
    expect(densityColor(target * 1.2, target)).toEqual(densityColor(target, target));
    expect(densityColor(target * 4, target)[0]).toBeGreaterThan(densityColor(target * 4, target)[2]!);
    expect(densityColor(target / 4, target)[2]).toBeGreaterThan(densityColor(target / 4, target)[0]!);
    expect(densityColor(null, target)).toEqual(rgb(VIEW_COLOURS.uvNoTexture));
    // A library texture's faces are measured too, never left without a target.
    const lib = rigDesign();
    const l = displays(lib.d, api.EMPTY_COMPANION, [{ part: lib.a }]);
    l.x.toggle('density');
    await l.x.idle();
    expect(l.x.faceColor(lib.a, 0)).not.toEqual(rgb(VIEW_COLOURS.uvNoTexture).map((v) => Math.fround(v)));
    // A repeating or library texture laid at its repeat size (the rig's boxes: By Facing at 2 ft) reads near, not over
    // (review M2): it is measured against its own scale, 256 px over 2 ft.
    expect(l.x.faceColor(lib.a, 0)!.map((v) => +v.toFixed(3))).toEqual(near.map((v) => +v.toFixed(3)));
    // Stretch: white to red.
    const r6 = (c: readonly number[]) => c.map((v) => +v.toFixed(6));
    expect(r6(stretchColor(0))).toEqual(r6(rgb(VIEW_COLOURS.uvStretchNone)));
    expect(r6(stretchColor(5))).toEqual(r6(rgb(VIEW_COLOURS.uvStretchMost)));
  });

  it('Seams draws UV breaks and dashes pending marks', async () => {
    // Two quads in a row, one island: no break. Their middle edge marked for the next unwrap.
    let d = api.newDesign('spacecraft', 'Seams');
    const vs: [number, number, number][] = [[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 1, 0], [1, 1, 0], [2, 1, 0]];
    d = api.applyEdit(d, api.addPartOfType('Mesh', { faces: api.mesh(vs, [[0, 1, 4, 3], [1, 2, 5, 4]]) })).design;
    const id = d.parts.at(-1)!.id;
    d = api.applyEdit(d, api.unwrap([{ part: id }], { method: 'facing', sizeFt: 2 })).design;
    const doc = new api.DesignDocument(d as never, { companion: api.EMPTY_COMPANION as never });
    doc.apply(api.commandOf(api.markSeams({ part: id, edges: [[[1, 0, 0], [1, 1, 0]]] }, true)));
    const { x } = displays(doc.design as api.Design, doc.companion as api.Companion, [{ part: id }]);
    x.toggle('seams');
    await x.idle();
    expect(x.drawn).toMatchObject({ breaks: 0, dashed: 1 });
    const dashed = x.group.children.find((c) => c.userData.seams === 'marked') as THREE.LineSegments;
    expect(dashed.material).toBeInstanceOf(THREE.LineDashedMaterial);
    // A box laid By Facing: every edge between two sides is a break, drawn solid.
    const r = rigDesign();
    const b = displays(r.d, api.EMPTY_COMPANION, [{ part: r.b }]);
    b.x.toggle('seams');
    await b.x.idle();
    const breaks = api.seamEdges(r.d, api.EMPTY_COMPANION, [{ part: r.b }]).filter((e) => e.kind === 'break').length;
    expect(breaks).toBeGreaterThan(0);
    expect(b.x.drawn).toMatchObject({ breaks, dashed: 0 });
    expect((b.x.group.children.find((c) => c.userData.seams === 'break') as THREE.LineSegments).material).not.toBeInstanceOf(THREE.LineDashedMaterial);
    // Seams goes over a fill.
    b.x.toggle('stretch');
    await b.x.idle();
    expect([b.x.on('seams'), b.x.on('stretch')]).toEqual([true, true]);
  });

  it("Auto's view angle is the view's", () => {
    expect(api.AUTO_VIEW_FOV_DEG).toBe(FOV_DEG);
  });
});

/** An ask the test answers by hand: each call waits for `release` (with the worker's whole answer, or `give`'s). */
function held(d: () => { design: api.Design; companion: api.Companion }) {
  const waiting: { items: UvDisplayItem[]; release: (a?: UvDisplayAnswer) => void }[] = [];
  const ask: UvDisplayDeps['ask'] = (items) =>
    new Promise((resolve) => {
      waiting.push({ items, release: (a) => resolve(a ?? answerOf(d().design, d().companion, items)) });
    });
  return { ask, waiting };
}
const turn = async (n = 4): Promise<void> => {
  for (let i = 0; i < n; i++) await Promise.resolve();
};

describe('the UV displays work off the page (Task 6)', () => {
  it('draw the same colors and edges as the page worked out itself (rule 5), doors and overlays included', async () => {
    const pic = pictureRig(false);
    const faces: api.UvSelection[] = [{ part: pic.a }, { part: pic.b, faces: [0, 2, 3] }, { part: pic.door }];
    const sel = uvViewOf(pic.d, faces, 'base');
    const want = new Map(api.faceFigures(pic.d, pic.companion, sel.sel).map((f) => [`${f.part}/${f.state ?? ''}/${f.face}`, f]));
    const { x } = displays(pic.d, pic.companion, faces);
    for (const kind of ['density', 'stretch'] as const) {
      x.toggle(kind);
      await x.idle();
      expect(x.drawn.faces).toBe(sel.faces.length);
      for (const sf of sel.faces) {
        const f = want.get(`${sf.part}/${sf.state ?? ''}/${sf.face}`);
        const c = kind === 'density' ? densityColor(f?.pxPerFt ?? null, f?.target ?? 0) : f ? stretchColor(f.stretch) : rgb(VIEW_COLOURS.uvNoTexture);
        expect(x.faceColor(sf.part, sf.face, sf.state), `${kind} ${sf.part}/${sf.state}/${sf.face}`).toEqual(c.map((v) => Math.fround(v)));
      }
    }
    // Seams: the very edges core gives for the faces the page showed.
    x.toggle('seams');
    await x.idle();
    const edges = api.seamEdges(pic.d, pic.companion, sel.sel, 'base');
    expect(x.drawn.breaks).toBe(edges.filter((e) => e.kind === 'break').length);
    expect(x.drawn.dashed).toBe(edges.filter((e) => e.kind !== 'break').length);
    x.dispose();
  });

  it('says it is working after 150 ms and stops when the answer lands (rule 2)', async () => {
    vi.useFakeTimers();
    const r = rigDesign();
    const h = held(() => host);
    const { x, host, said, changes } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }], { ask: h.ask });
    const before = changes();
    x.toggle('density');
    await turn();
    expect(x.working()).toBe(true);
    vi.advanceTimersByTime(BUSY_AFTER_MS - 1);
    expect(x.busy('density')).toBe(false);
    expect(said).toEqual([]);
    vi.advanceTimersByTime(1);
    expect(x.busy('density')).toBe(true);
    expect(x.busy('seams')).toBe(false);
    expect(said).toEqual([TEXT.surface.uv.displays.working(TEXT.surface.uv.displays.density.toLowerCase())]);
    expect(changes()).toBeGreaterThan(before);
    h.waiting[0]!.release();
    await x.idle();
    expect(x.busy()).toBe(false);
    expect(said.at(-1)).toBeNull();
    expect(x.drawn.faces).toBeGreaterThan(0);
    x.dispose();
  });

  it('shows no busy mark for an answer that comes in time, and clears it when turned off or failed', async () => {
    vi.useFakeTimers();
    const r = rigDesign();
    const h = held(() => host);
    const { x, host, said, problems, state } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }], { ask: h.ask });
    x.toggle('stretch');
    await turn();
    vi.advanceTimersByTime(100);
    h.waiting[0]!.release();
    await x.idle();
    vi.advanceTimersByTime(1000);
    expect(said).toEqual([]);
    // Turned off while it is being worked out: the mark and the line go, and the answer draws nothing.
    state.faces = [{ part: r.b }];
    x.toggle('density');
    await turn();
    vi.advanceTimersByTime(BUSY_AFTER_MS);
    expect(x.busy()).toBe(true);
    x.toggle('density', false);
    expect(x.busy()).toBe(false);
    expect(said.at(-1)).toBeNull();
    h.waiting.at(-1)!.release();
    await x.idle();
    expect(x.drawn.faces).toBe(0);
    expect(x.group.children).toHaveLength(0);
    // A refusal: core's words in the status line as a problem, the display off, the mark gone (rule 7).
    state.faces = [{ part: r.door }];
    x.toggle('seams');
    await turn();
    vi.advanceTimersByTime(BUSY_AFTER_MS);
    expect(x.busy('seams')).toBe(true);
    h.waiting.at(-1)!.release({ ok: false, refused: "can't find seams: no faces" });
    await x.idle();
    expect(problems).toEqual(["can't find seams: no faces"]);
    expect(x.on('seams')).toBe(false);
    expect(x.busy()).toBe(false);
    x.dispose();
  });

  it('keeps one ask running and one waiting, drops the old coloring at once and draws the last pick only (rule 3)', async () => {
    const r = rigDesign();
    const h = held(() => host);
    const { x, host, state } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }], { ask: h.ask });
    x.toggle('density');
    await turn();
    expect(h.waiting).toHaveLength(1);
    h.waiting[0]!.release();
    await x.idle();
    expect(x.drawn.faces).toBe(api.facesOf(r.d, r.a).length);
    // The pick changes: what was drawn goes in the same call, with nothing worked out yet.
    state.faces = [{ part: r.b }];
    x.refresh();
    expect(x.drawn.faces).toBe(0);
    expect(x.group.children).toHaveLength(0);
    await turn();
    expect(h.waiting).toHaveLength(2);
    // Two more picks while that runs: the answers kept for the first draw the newest at once, so nothing more is asked.
    state.faces = [{ part: r.door }];
    x.refresh();
    expect(x.drawn.faces).toBe(0);
    state.faces = [{ part: r.a, faces: [1] }];
    x.refresh();
    expect(x.drawn.faces).toBe(1);
    await turn();
    expect(h.waiting).toHaveLength(2);
    h.waiting[1]!.release();
    await x.idle();
    expect(h.waiting).toHaveLength(2);
    // The answer for part B was kept, not drawn: only the last pick is on show.
    expect(x.drawn.faces).toBe(1);
    x.dispose();
  });

  it('keeps what the worker answered per part: another texture, another display, an edit to one part ask only for what is new (rule 4)', async () => {
    const r = pictureRig(false);
    const { x, state, asked, host } = displays(r.d, r.companion, [{ part: r.a }, { part: r.b }]);
    x.toggle('density');
    await x.idle();
    expect(asked).toHaveLength(1);
    expect(asked[0]!.map((i) => [i.sel.part, i.geo, i.figs, i.seams])).toEqual([[r.a, true, true, false], [r.b, true, true, false]]);
    // From Density to Stretch: the figures are kept.
    x.toggle('stretch');
    await x.idle();
    expect(asked).toHaveLength(1);
    expect(x.drawn.faces).toBe(api.facesOf(r.d, r.a).length + api.facesOf(r.d, r.b).length);
    // Seams ask for the seams alone.
    x.toggle('seams');
    await x.idle();
    expect(asked).toHaveLength(2);
    expect(asked[1]!.map((i) => [i.geo, i.figs, i.seams])).toEqual([[false, false, true], [false, false, true]]);
    // Going to another pick and back asks for nothing.
    state.faces = [{ part: r.door }];
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(3);
    state.faces = [{ part: r.a }, { part: r.b }];
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(3);
    expect(x.drawn.faces).toBe(api.facesOf(r.d, r.a).length + api.facesOf(r.d, r.b).length);
    // An edit to part B only: A keeps its answers, B asks again.
    const edited = api.applyEdits(r.d, [api.transformParts([r.b], [1, 0, 0, 3, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])]).design;
    expect(api.getPart(edited, r.a)).toBe(api.getPart(r.d, r.a));
    expect(api.getPart(edited, r.b)).not.toBe(api.getPart(r.d, r.b));
    state.host = { ...host, design: edited, mark: 'm2' };
    // (With no texture list in the companion, what repeats depends on every face, so an edit asks for all figures again; the corners stay kept.)
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(4);
    expect(asked[3]!.map((i) => i.sel.part)).toEqual([r.b]);
    expect(asked[3]![0]).toMatchObject({ geo: true, figs: true, seams: true });
    x.dispose();
  });

  it("a pick naming a state its part no longer stores still shows the rest of the pick", async () => {
    const r = rigDesign();
    // The door has no state 99: the answer for it holds nothing, and the other part in the pick still draws.
    const { x, asked, problems } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }, { part: r.door, state: 99 }]);
    x.toggle('density');
    await x.idle();
    expect(asked).toHaveLength(1);
    expect(problems).toEqual([]);
    expect(x.on('density')).toBe(true);
    expect(x.drawn.faces).toBe(api.facesOf(r.d, r.a).length);
    x.dispose();
  });

  it('asks again for the figures when what they read besides the part changed (the texture list)', async () => {
    const pic = pictureRig(false);
    const { x, state, asked, host } = displays(pic.d, pic.companion, [{ part: pic.a }]);
    x.toggle('density');
    await x.idle();
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(1);
    const surface = { ...(pic.companion as { surface: object }).surface, repeatSize: 4 };
    state.host = { ...host, companion: { ...pic.companion, surface } as unknown as api.Companion, mark: 'm2' };
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(2);
    expect(asked[1]![0]).toMatchObject({ geo: false, figs: true });
    x.dispose();
  });

  it('draws nothing from a stale answer and does not ask again for it', async () => {
    const r = rigDesign();
    const h = held(() => host);
    const { x, host } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }], { ask: h.ask });
    x.toggle('density');
    await turn();
    h.waiting[0]!.release({ ok: false, stale: true });
    await x.idle();
    expect(h.waiting).toHaveLength(1);
    expect(x.drawn.faces).toBe(0);
    expect(x.on('density')).toBe(true);
    x.dispose();
  });

  it('a pick of no faces draws nothing and asks for nothing', async () => {
    const r = rigDesign();
    const { x, asked } = displays(r.d, api.EMPTY_COMPANION, []);
    x.toggle('density');
    await x.idle();
    expect(asked).toHaveLength(0);
    expect(x.drawn.faces).toBe(0);
    x.dispose();
  });
});

describe('the UV displays after the review of Task 6', () => {
  it('draw nothing after dispose or after being turned off, when the answer lands', async () => {
    const r = rigDesign();
    const h = held(() => host);
    const { x, host, overlays } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }], { ask: h.ask });
    x.toggle('density');
    await turn();
    x.dispose();
    h.waiting[0]!.release();
    await turn(8);
    expect(overlays.children).toHaveLength(0);
    expect(x.group.parent).toBeNull();
    // Turned off during the ask: nothing is put back, not even an empty group.
    const g = held(() => host2);
    const second = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }], { ask: g.ask });
    const host2 = second.host;
    second.x.toggle('stretch');
    await turn();
    second.x.toggle('stretch', false);
    g.waiting[0]!.release();
    await turn(8);
    expect(second.overlays.children).toHaveLength(0);
    expect(second.x.drawn.faces).toBe(0);
    second.x.dispose();
  });

  it('asks only for the faces that are new when the pick grows, and holds one copy of a face (Important 2)', async () => {
    const pic = pictureRig(false);
    const { x, state, asked } = displays(pic.d, pic.companion, [{ part: pic.a, faces: [0, 1] }]);
    x.toggle('density');
    await x.idle();
    const held1 = x.heldBytes();
    state.faces = [{ part: pic.a, faces: [0, 1, 2] }];
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(2);
    expect(asked[1]!.map((i) => [i.sel.faces, i.geo, i.figs])).toEqual([[[2], true, true]]);
    expect(x.drawn.faces).toBe(3);
    // Five overlapping picks of one part: one copy of its faces, not five.
    for (const faces of [[1, 2, 3], [0, 3, 4], [0, 1, 2, 3, 4, 5], [5, 4], 'all' as const]) {
      state.faces = [{ part: pic.a, faces }];
      x.refresh();
      await x.idle();
    }
    const all = api.facesOf(pic.d, pic.a).length;
    // Each pick asks only for the faces it has that no pick before had; the last two have none.
    expect(asked.slice(2).map((a) => a.map((i) => i.sel.faces))).toEqual([[[3]], [[4]], [[5]]]);
    expect(x.drawn.faces).toBe(all);
    expect(x.heldBytes()).toBeLessThan(held1 * 6);
    x.dispose();
  });

  it('holds no more than its limit, dropping the part least used first', async () => {
    const pic = pictureRig(false);
    const { x, state, asked, host } = displays(pic.d, pic.companion, [{ part: pic.a }]);
    (x as unknown as { limit: number }).limit = 1;
    x.toggle('density');
    await x.idle();
    expect(x.heldBytes()).toBeLessThanOrEqual(1);
    // Over the limit at once: it drew what it was given, and asks again for it on the next pick.
    expect(x.drawn.faces).toBeGreaterThan(0);
    state.faces = [{ part: pic.b }];
    x.refresh();
    await x.idle();
    state.faces = [{ part: pic.a }];
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(3);
    expect(host.design).toBe(pic.d);
    x.dispose();
  });

  it("a companion that reads the same keeps every part's figures; a seam marked on one part asks for that part's seams only", async () => {
    const pic = pictureRig(false);
    const { x, state, asked, host } = displays(pic.d, pic.companion, [{ part: pic.a }, { part: pic.b }]);
    x.toggle('density');
    await x.idle();
    x.toggle('seams');
    await x.idle();
    expect(asked).toHaveLength(2);
    // The page reads the companion again from text on every change: same content, new objects.
    const again = JSON.parse(JSON.stringify(pic.companion)) as api.Companion;
    state.host = { ...host, companion: again, mark: 'm2' };
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(2);
    // A seam marked on part A: the figures stay, part A's seams are worked out again, part B's are not.
    const surface = { ...(again as unknown as { surface: object }).surface, seams: [{ part: pic.a, a: [0, 0, 0], b: [4, 0, 0], on: true }] };
    state.host = { ...host, companion: { ...again, surface } as unknown as api.Companion, mark: 'm3' };
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(3);
    expect(asked[2]!.map((i) => [i.sel.part, i.geo, i.figs, i.seams])).toEqual([[pic.a, false, false, true]]);
    x.dispose();
  });

  it("with no texture list, an edit to one part asks for none of another part's figures or seams", async () => {
    const r = rigDesign();
    const { x, state, asked, host } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }, { part: r.b }]);
    x.toggle('density');
    await x.idle();
    x.toggle('seams');
    await x.idle();
    const edited = api.applyEdits(r.d, [api.transformParts([r.b], [1, 0, 0, 3, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1])]).design;
    state.host = { ...host, design: edited, mark: 'm2' };
    x.refresh();
    await x.idle();
    expect(asked).toHaveLength(3);
    expect(asked[2]!.map((i) => i.sel.part)).toEqual([r.b]);
    x.dispose();
  });

  it('shows the busy mark after a quick off and on, and the line names the display now on (Minor 1)', async () => {
    vi.useFakeTimers();
    const r = rigDesign();
    const h = held(() => host);
    const { x, host, said } = displays(r.d, api.EMPTY_COMPANION, [{ part: r.a }], { ask: h.ask });
    x.toggle('density');
    await turn();
    x.toggle('density', false);
    x.toggle('density', true);
    vi.advanceTimersByTime(BUSY_AFTER_MS);
    expect(x.busy('density')).toBe(true);
    expect(said.at(-1)).toBe(TEXT.surface.uv.displays.working(TEXT.surface.uv.displays.density.toLowerCase()));
    x.toggle('checker');
    expect(said.at(-1)).toBe(TEXT.surface.uv.displays.working(TEXT.surface.uv.displays.checker.toLowerCase()));
    x.dispose();
  });

  // The worker gives a part this big a thread of its own for its seams (seams-run.ts).
  it("a big part's seams are the ones core gives (Important 3)", () => {
    const big = bigPart(55, 55);
    const items: UvDisplayItem[] = [{ sel: { part: big.part, faces: 'all' }, geo: false, figs: false, seams: true }];
    const g = askedSteps(questions.uvDisplay, { design: big.d, companion: api.EMPTY_COMPANION }, items);
    for (;;) {
      const r = g.next();
      if (!r.done) continue;
      const want = api.seamEdges(big.d, api.EMPTY_COMPANION, [{ part: big.part, faces: Array.from({ length: big.faces }, (_, i) => i) }]);
      const seams = r.value[0]![0]!.seams!;
      expect([seams.break.length, seams.marked.length, seams.cleared.length]).toEqual([6 * want.filter((e) => e.kind === 'break').length, 0, 0]);
      return;
    }
  });
});

