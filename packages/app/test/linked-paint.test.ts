// SPDX-License-Identifier: MIT
// What the Surface tab puts on one of two linked parts is on the other too, as one step: through the tab's own panels, menus and
// the UV editor, on the real core. The two compared are a part and its mirror image (Both Sides), or a copy beside it.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { blocks } from '../../../tools/test/designs';
import { FinishPanel, readFace } from '../src/renderer/surface/finish-panel';
import { linkedEdits } from '../src/renderer/surface/linked-paint';
import { PackMenu } from '../src/renderer/surface/pack-menu';
import { applyToFaces, commitPlaced } from '../src/renderer/surface/palette-panel';
import { ProjectionGizmo } from '../src/renderer/surface/projection-gizmo';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { SeamMenu } from '../src/renderer/surface/seam-menu';
import type { SheetsDeps } from '../src/renderer/surface/sheets/form';
import { forgetBest, mapBest, mapFaces, tryAnother } from '../src/renderer/surface/sheets/strips';
import { TextureCard } from '../src/renderer/surface/sheets/texture-card';
import { UnwrapMenu } from '../src/renderer/surface/unwrap-menu';
import { UvEditor } from '../src/renderer/surface/uv-editor';
import { EVEN_PX } from '../src/renderer/view/handles';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { steppedHost } from './helpers/uv-menus';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigOpen } from './helpers/uv-rig';

vi.mock('../src/renderer/icons', () => ({ icon: () => new FakeEl('svg') }));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => (dom = installFakeDom()));
afterEach(() => (dom.restore(), forgetBest()));

const tick = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
const ACROSS = api.scaling([-1, 1, 1]);
const STRIPS: api.TrimBandsInput = { size: [64, 128], pxPerFt: 8, bands: [{ name: 'Wall', top: 0, bottom: 64 }, { name: 'Skirting', top: 64, bottom: 80 }] };
type Pair = 'both sides' | 'beside';

/** A box, its linked copy, and a box that is linked to nothing; a picture is in the texture list, with two strips, or without any and on all of the pair with `pictured`. */
function world(pair: Pair = 'both sides', pictured = false) {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Pair') as never);
  const run = (...edits: api.Edit[]) => doc.apply(api.commandOfEdits(edits, 'Setup') as never);
  const box = (x: number) => api.addPartOfType('Mesh', { faces: api.box([x, 0, 0], [x + 4, 8, 2]) });
  run(box(10), box(40));
  const ids = () => (doc.design as unknown as api.Design).parts.map((p) => p.id);
  const [a, lone] = ids() as [number, number];
  run(api.unwrap([{ part: a }, { part: lone }], { method: 'facing', sizeFt: 2 }));
  run(api.applyTexture([{ part: lone, faces: [5] }], { png: blocks(3, 64, 128).toPng({ depth: 32 }), name: 'Panel', file: 'textures/panel.png', repeats: false } as never));
  const texture = (doc.companion as unknown as api.Companion).surface!.textures.at(-1)!.id;
  run(api.setTextureKind(texture, false));
  // Each face small on the picture, in a place of its own and a little askew.
  const small = (f: api.Face, i: number): (readonly [number, number])[] => {
    const uvs = f.tris.flat().map((v) => v.uv), lo = [0, 1].map((k) => Math.min(...uvs.map((p) => p[k]!))) as [number, number];
    return uvs.map(([u, v]) => [0.05 + 0.3 * (i % 3) + (u - lo[0]) * 0.02 + (v - lo[1]) * 0.003, 0.1 + 0.4 * Math.floor(i / 3) + (v - lo[1]) * 0.02]);
  };
  if (pictured) run(...api.facesOf(doc.design as unknown as api.Design, a).map((f, i) => api.setUVs({ part: a, face: i }, small(f, i))), api.setUVs({ part: lone, face: 5 }, [[0.9, 0.9], [0.95, 0.9], [0.95, 0.95], [0.9, 0.9], [0.95, 0.95], [0.9, 0.95]]), api.applyTexture([{ part: a, faces: 'all' }], texture, { projection: 'keep' }));
  run(pair === 'both sides' ? api.setBothSides(a, true) : api.duplicateLinked(a, api.translation([0, 20, 0])));
  const b = ids().find((id) => id !== a && id !== lone)!;
  if (!pictured) run(api.setTrimBands(texture, STRIPS));
  const host = steppedHost(doc.design as unknown as api.Design, doc.companion as unknown as api.Companion);
  const said: string[] = [];
  const status = (t: string): void => void said.push(t);
  return { host, a, b, lone, texture, said, status, matrix: pair === 'both sides' ? ACROSS : api.translation([0, 20, 0]) };
}
type World = ReturnType<typeof world>;

const at = (m: api.Mat4, p: api.Vec3): number[] => [0, 1, 2].map((r) => m[r * 4]! * p[0] + m[r * 4 + 1]! * p[1] + m[r * 4 + 2]! * p[2] + m[r * 4 + 3]!);
const close = (p: readonly number[], q: readonly number[]): boolean => p.every((x, i) => Math.abs(x - q[i]!) < 1e-4);
const looks = (w: World, part: number): string => JSON.stringify(api.facesOf(w.host.design, part), (_, v) => (v instanceof Uint8Array ? [...v] : v));

/** Each face of the copy has the attributes of the same face of the first, and at each corner, found by its place, the same UV and glow. */
function expectSame(w: World): void {
  const [fa, fb] = [w.a, w.b].map((p) => api.facesOf(w.host.design, p)) as [readonly api.Face[], readonly api.Face[]];
  expect(fb).toHaveLength(fa.length);
  fa.forEach((f, i) => {
    expect([...fb[i]!.attr], `face ${i}`).toEqual([...f.attr]);
    f.tris.forEach((tri, t) => {
      for (const c of tri) {
        const there = fb[i]!.tris[t]!.find((x) => close(x.pos, at(w.matrix, c.pos)));
        expect(there, `face ${i} has a corner there`).toBeDefined();
        expect(close(there!.uv, c.uv), `face ${i}: ${there!.uv} for ${c.uv}`).toBe(true);
        expect([...there!.extra]).toEqual([...c.extra]);
      }
    });
  });
}

/** `go` changes both of the pair alike in one step, leaves the third part as it was, and one undo takes both back. */
async function onBoth(w: World, go: () => unknown): Promise<void> {
  const was = [w.a, w.b, w.lone].map((p) => looks(w, p)), steps = w.host.history.length;
  await go();
  await tick();
  expect(w.host.history.length, w.said.join('\n')).toBe(steps + 1);
  expect(looks(w, w.a)).not.toBe(was[0]);
  expect(looks(w, w.b)).not.toBe(was[1]);
  expectSame(w);
  expect(looks(w, w.lone)).toBe(was[2]);
  const now = [w.host.design, w.host.companion] as const;
  await w.host.undo();
  expect([w.a, w.b, w.lone].map((p) => looks(w, p))).toEqual(was);
  [w.host.design, w.host.companion] = now;
}

function finishPanel(w: World, corners: () => api.Vec3[] = () => []) {
  const root = new FakeEl('div');
  const drawn = new Set<number>();
  const panel = new FinishPanel({} as never, root as never, {
    host: () => w.host, status: w.status, units: () => 'ft', readSources: async () => ({}), pickedCorners: corners, scenePreview: (part: number, d: unknown) => void (d && drawn.add(part)),
  } as never);
  const field = (name: string): FakeEl => root.querySelector(`[data-field="${name}"]`)!;
  const set = async (name: string, value: string): Promise<void> => {
    field(name).value = value;
    field(name).fire('input');
    field(name).fire('change');
    await tick();
  };
  return { panel, root, field, set, drawn };
}

const sheets = (w: World, faces: api.UvSelection[]): SheetsDeps =>
  ({ host: () => w.host, status: w.status, units: () => 'ft', faces: () => faces, ask: async () => 0, sources: async () => ({}), commit: async (label: string, edits: readonly api.Edit[]) => (await w.host.edit(label, edits), true) }) as unknown as SheetsDeps;

describe.each(['both sides', 'beside'] as const)('a linked part, its copy %s', (pair) => {
  it.each(['a', 'b'] as const)('takes a color put on either (%s), for all its faces and for one', async (side) => {
    for (const faces of ['all', [3]] as const) {
      const w = world(pair), p = finishPanel(w);
      p.panel.show([{ part: w[side], faces }]);
      await onBoth(w, () => p.set('paint', '#ff0000'));
    }
  });

  it('takes a glow at picked corners and one that fades', async () => {
    const w = world(pair);
    const corner = api.facesOf(w.host.design, w.b)[2]!.tris[0]![0]!.pos as api.Vec3;
    const p = finishPanel(w, () => [corner]);
    p.panel.show([{ part: w.b, faces: 'all' }]);
    p.field('glowAt').value = 'corners';
    await onBoth(w, () => p.set('glow', '#ff8000'));
    p.field('glowAt').value = 'faces';
    await onBoth(w, () => p.set('glow', '#00ff00'));
    p.field('glowFade').value = 'none';
    p.field('glowFade').value = 'linear';
    await onBoth(w, () => p.set('glowEnd', '#0000ff'));
  });

  it('takes a look, the lamp with its color, a ship system with its strength, and what the eyedropper read', async () => {
    const w = world(pair), p = finishPanel(w);
    p.panel.show([{ part: w.b, faces: [1, 2] }]);
    // The color joins the lamp's step.
    await onBoth(w, async () => {
      await p.set('look', 'lamp');
      await p.set('paint', '#ff00ff');
    });
    expect(w.host.amends).toHaveLength(1);
    await onBoth(w, () => p.set('system', 'maneuver'));
    p.panel.show([{ part: w.b, faces: [1, 2] }]);
    await onBoth(w, () => p.set('intensity', '0.5'));
    p.panel.show([{ part: w.b, faces: [4] }]);
    p.panel.fromFace(readFace(w.host.design, w.host.companion, w.lone, 5));
    await onBoth(w, () => p.root.querySelector('[data-action="applyRead"]')!.click());
  });

  it('takes a texture put on it and one imported onto it', async () => {
    const w = world(pair), faces = [{ part: w.b, faces: [3] }];
    const d = { host: () => w.host, status: w.status, readSources: async () => ({}), keep: () => undefined, unplace: async () => undefined } as never;
    await onBoth(w, () => applyToFaces(d, faces, w.texture, 'Panel'));
    await onBoth(w, () => commitPlaced(d, 'Import', api.applyTexture([{ part: w.b, faces: [4] }], { png: blocks(5, 32, 32).toPng({ depth: 32 }), name: 'Sign', file: 'textures/sign.png' } as never), []));
  });

  it('takes a strip, the best strips, and another try of them', async () => {
    const w = world(pair), faces = [{ part: w.b, faces: [0, 1, 2, 3] }], d = sheets(w, faces);
    const strips = w.host.companion.surface!.textures.at(-1)!.trim!.bands.map((x) => x.id!);
    await onBoth(w, () => mapFaces(d, w.texture, strips[0]!));
    const w2 = world(pair), d2 = sheets(w2, [{ part: w2.b, faces: [0, 1, 2, 3] }]);
    await onBoth(w2, () => mapBest(d2, w2.texture));
    const w3 = world(pair), d3 = sheets(w3, [{ part: w3.b, faces: [0, 1, 2, 3] }]);
    await onBoth(w3, async () => {
      await mapBest(d3, w3.texture);
      await tryAnother(d3);
    });
  });

  it('takes Place from the card of the open texture', async () => {
    const w = world(pair, true), d = sheets(w, [{ part: w.b, faces: [2] }]);
    await w.host.edit('Text', [api.startStack(w.texture), api.addLayer(w.texture, { kind: 'text', text: { text: 'ONE' } } as never)]);
    const card = new TextureCard(d, rigOpen(w.host as never, w.texture).open);
    await tick();
    const place = (card.element as unknown as FakeEl).querySelectorAll('button').find((x) => x.textContent === TEXT.surface.column.texture.place)!;
    await onBoth(w, () => place.click());
  });

  it('takes an unwrap and a pack, each with an option changed after it, and a strip from the menu', async () => {
    const w = world(pair), faces = [{ part: w.b, faces: [0, 1, 2, 3, 4, 5] }];
    const shown: { choices: readonly { id: string; label: string }[]; pick: (c: unknown) => void }[] = [];
    const menu = new UnwrapMenu({
      host: () => w.host, status: w.status, sources: async () => ({}), camera: () => ({ eye: [0, -50, 0], right: [1, 0, 0], up: [0, 0, 1] }), project: () => undefined,
      show: (_p, _px, _t, choices, pick) => void shown.push({ choices, pick: pick as never }),
    });
    await onBoth(w, () => menu.choose('painting', faces, 'base'));
    const w2 = world(pair, true), faces2 = [{ part: w2.b, faces: [0, 1, 2, 3, 4, 5] }];
    const m2 = new UnwrapMenu({ host: () => w2.host, status: w2.status, sources: async () => ({}), camera: () => ({ eye: [0, -50, 0], right: [1, 0, 0], up: [0, 0, 1] }), project: () => undefined });
    await onBoth(w2, async () => {
      expect(await m2.choose('painting', faces2, 'base'), w2.said.join()).toBe(true);
      expect(await m2.set('density', 40), w2.said.join()).toBe(true);
    });
    // One island smaller than the rest, so that a pack has something to do.
    await w2.host.edit('Small', linkedEdits(w2.host, [api.transformUV([{ part: w2.b, faces: [0] }], { scale: [0.3, 0.3], keepLook: false })]));
    const pack = new PackMenu({ host: () => w2.host, status: w2.status, sources: async () => ({}) } as never);
    await onBoth(w2, async () => {
      expect(await pack.run(faces2, 'base'), w2.said.join()).toBe(true);
      expect(await pack.set('rotate', false), w2.said.join()).toBe(true);
    });
    menu.open(new FakeEl('div') as never, [0, 0], faces, 'base');
    shown[0]!.pick(shown[0]!.choices.find((c) => c.label === TEXT.surface.sheets.followStrip)!);
    await onBoth(w, () => shown[1]!.pick(shown[1]!.choices[0]!));
  });

  it('takes a projection, and shows it on both while it is dragged', async () => {
    const w = world(pair);
    const drawn = new Set<number>();
    const project = (p: api.Vec3): [number, number] => [300 + p[0] * 10, 300 - p[1] * 10];
    const ctx = { session: { host: w.host }, status: w.status, view: { scene: { overlays: new THREE.Group() }, viewport: { project, invalidate: () => undefined, feetPerPixelAt: () => 0.1 } } };
    const g = new ProjectionGizmo(ctx as never, { scenePreview: (part, d) => void (d && drawn.add(part)) });
    await onBoth(w, async () => {
      g.start('plane', [{ part: w.b, faces: [0, 1] }], 'base');
      await g.settled();
    });
    const c = project(g.projection!.center);
    expect(g.press([c[0] + EVEN_PX, c[1]])).toBe(true);
    g.move([c[0] + EVEN_PX * 1.5, c[1]]);
    expect([...drawn].sort()).toEqual([w.a, w.b].sort());
    await g.release();
    expectSame(w);
  });
});

it('a slider shows what it does on both sides while it moves', () => {
  const w = world(), p = finishPanel(w);
  p.panel.show([{ part: w.b, faces: [0] }]);
  p.field('shine').value = '0.9';
  p.field('shine').fire('input');
  expect([...p.drawn].sort()).toEqual([w.a, w.b].sort());
});

it('faces picked on both sides are picked on both, wherever each was picked', async () => {
  const w = world(), p = finishPanel(w);
  p.panel.show([{ part: w.b, faces: [1] }, { part: w.a, faces: [0] }, { part: w.lone, faces: [2] }]);
  await p.set('paint', '#00ff00');
  expectSame(w);
  const slots = (part: number) => api.facesOf(w.host.design, part).map((f) => f.attr.length > 1 && JSON.stringify([...f.attr]));
  const [red, plain] = [slots(w.a)[0], slots(w.a)[2]];
  expect(red).not.toEqual(plain);
  expect(slots(w.a)).toEqual([red, red, plain, plain, plain, plain]);
  expect(slots(w.lone).map((x) => x === red)).toEqual([false, false, true, false, false, false]);
});

async function editor(w: World, faces: api.UvSelection[]) {
  const c = rigCtx(w.host, fakeEdit(null));
  const pick = new SurfaceFacePick({ design: () => w.host.design, edit: fakeEdit(null), hitAt: () => null, facesInBox: () => [], parts: () => c.selection.ids, ctrl: () => false, status: () => undefined } as never);
  const s = manualSchedule(), el = new FakeEl('div');
  const ed = new UvEditor(c.ctx, el as never, pick, { renderer: () => new CountingRenderer(), schedule: s.schedule, chosen: () => w.texture, onChosen: () => () => undefined, faces: () => faces, ...rigOpen(w.host, w.texture) } as never);
  await tick();
  ed.boxPick([-1e6, -1e6, 1e6, 1e6], 'replace');
  return { ed, el, said: c.said };
}

describe('the UV editor on a pair', () => {
  it.each([false, true])('a drag moves the corners picked on both once (pinned: %s)', async (pinned) => {
    const w = world('both sides', true);
    if (pinned) await w.host.edit('Pin', [api.pinUVs({ corners: [{ part: w.b, face: 0, corner: 0 }] }, true)]);
    const { ed, el } = await editor(w, [{ part: w.a, faces: [0] }, { part: w.b, faces: [0] }]);
    const uvs = (): number[][] => api.facesOf(w.host.design, w.a)[0]!.tris.flat().map((c) => [...c.uv]);
    const was = uvs(), area = el.querySelector('.uv-area')!, zero = ed.uvCanvas.toPx([0, 0]), by = ed.uvCanvas.toPx([0.1, 0]);
    const ev = (type: string, px: readonly number[]) => area.fire(type, { button: 0, clientX: px[0], clientY: px[1], shiftKey: false, ctrlKey: false, metaKey: false });
    ev('pointerenter', zero);
    ev('pointermove', zero);
    await onBoth(w, async () => {
      expect(ed.startTransform('move')).toBe(true);
      ev('pointermove', by);
      ev('pointerdown', by);
      await tick();
      const inner = w.host.sent.at(-1)!.edits.flatMap((e) => (e.op === 'withLinked' ? (e.args[1] as readonly api.Edit[]) : []));
      expect(inner.map((e) => e.op)).toEqual([pinned ? 'unwrap' : 'transformUV']);
    });
    uvs().forEach((x, i) => expect(x[0]! - was[i]![0]!).toBeCloseTo(0.1, 2));
  });

  it.each(['flip', 'rotate90', 'align', 'snap', 'weld', 'strip', 'effect'] as const)('takes %s across', async (what) => {
    const w = world('both sides', true);
    if (what === 'strip') await w.host.edit('Strips', [api.setTrimBands(w.texture, STRIPS)]);
    const { ed, said } = await editor(w, [{ part: w.b, faces: [0] }]);
    expect(ed.picked.size).toBeGreaterThan(0);
    const go = { flip: () => ed.flip('u'), rotate90: () => ed.rotate90(), align: () => ed.align('u'), snap: () => ed.snap(), weld: () => ed.weld(), strip: () => ed.snapStrip(w.texture, w.host.companion.surface!.textures.at(-1)!.trim!.bands[0]!.id!, 'Wall'), effect: () => ed.setEffect('maneuver') }[what];
    if (what === 'weld') {
      // Its corners are welded already: that it is sent for both is what counts.
      await go();
      expect(w.host.sent.at(-1)?.edits.map((e) => e.op), said.join()).toEqual(['withLinked']);
      return expectSame(w);
    }
    await onBoth(w, go);
  });
});

describe.each([['a', 'b'], ['b', 'a']] as const)('marks made on one of a pair (%s), and an edit of the other', (made, other) => {
  const FACES = [0, 1, 2, 3, 4, 5];
  const uvsOf = (w: World, part: number): number[][] => api.facesOf(w.host.design, part)[4]!.tris.flat().map((c) => [...c.uv]);
  const pins = (w: World) => (w.host.companion.surface?.uvPins ?? []) as readonly api.UvPin[];
  /** Which of the corners of face 4 a pin holds. */
  const held = (w: World, part: number): boolean[] =>
    api.facesOf(w.host.design, part)[4]!.tris.flat().map((c) => pins(w).some((p) => p.part === part && close(p.at, c.pos) && Math.abs(p.uv[0] - c.uv[0]) < 1e-6 && Math.abs(p.uv[1] - c.uv[1]) < 1e-6));
  const unwrapMenu = (w: World) => new UnwrapMenu({ host: () => w.host, status: w.status, sources: async () => ({}), camera: () => ({ eye: [0, -50, 0], right: [1, 0, 0], up: [0, 0, 1] }), project: () => undefined });

  it.each(['both sides', 'beside'] as const)('a pinned face stays through an unwrap and a pack, in one step (%s)', async (pair) => {
    for (const what of ['unwrap', 'pack'] as const) {
      const w = world(pair, true);
      const { ed } = await editor(w, [{ part: w[made], faces: [4] }]);
      await ed.pin(true);
      const was = [w.a, w.b].map((p) => uvsOf(w, p));
      const faces = [{ part: w[other], faces: FACES }];
      await onBoth(w, async () => {
        if (what === 'unwrap') return unwrapMenu(w).choose('conformal', faces, 'base');
        const pack = new PackMenu({ host: () => w.host, status: w.status, sources: async () => ({}) } as never);
        return pack.run(faces, 'base');
      });
      expect([w.a, w.b].map((p) => uvsOf(w, p)), what).toEqual(was);
      for (const p of [w.a, w.b]) expect(held(w, p), what).toEqual([true, true, true, true, true, true]);
    }
  });

  it('a pin that only one of them has, as in a ship saved before, holds as well', async () => {
    const w = world('both sides', true);
    await w.host.edit('Pin', [api.pinUVs({ corners: [0, 1, 2, 3, 4, 5].map((corner) => ({ part: w[made], face: 4, corner })) }, true)]);
    const was = [w.a, w.b].map((p) => uvsOf(w, p));
    await onBoth(w, () => unwrapMenu(w).choose('conformal', [{ part: w[other], faces: FACES }], 'base'));
    expect([w.a, w.b].map((p) => uvsOf(w, p))).toEqual(was);
  });

  it('a pin goes along with a corner moved by hand, on both, and comes off both', async () => {
    const w = world('both sides', true);
    await (await editor(w, [{ part: w[made], faces: [4] }])).ed.pin(true);
    const { ed } = await editor(w, [{ part: w[other], faces: [4] }]);
    await onBoth(w, () => ed.rotate90());
    for (const p of [w.a, w.b]) expect(held(w, p)).toEqual([true, true, true, true, true, true]);
    await ed.pin(false);
    expect(pins(w)).toEqual([]);
  });

  it('a pinned corner is one corner, the same place on both', async () => {
    const w = world('both sides', true);
    const at4 = (part: number) => api.facesOf(w.host.design, part)[4]!.tris.flat();
    for (const e of linkedEdits(w.host, [api.pinUVs({ corners: [{ part: w[made], face: 4, corner: 0 }] }, true)])) await w.host.edit('Pin', [e]);
    expect(pins(w)).toHaveLength(2);
    expect(pins(w).map((p) => p.part).sort()).toEqual([w.a, w.b].sort());
    expect(close(pins(w).find((p) => p.part === w[other])!.at, at(ACROSS, at4(w[made])[0]!.pos as api.Vec3))).toBe(true);
  });

  it.each(['edges', 'angle'] as const)('a seam marked (%s) cuts the unwrap, and is used up on both', async (how) => {
    const uvs = async (mark: 'none' | 'here' | 'there'): Promise<number> => {
      const w = world('both sides', true);
      const [p, q] = api.facesOf(w.host.design, w[mark === 'here' ? other : made])[4]!.tris[0]!.map((c) => c.pos) as [api.Vec3, api.Vec3];
      const part = w[mark === 'here' ? other : made];
      const menu = new SeamMenu({ host: () => w.host, status: w.status, target: () => ({ part, edges: [[p, q]], faces: [{ part, faces: FACES }] }) });
      if (mark !== 'none') {
        expect(await menu.run(how === 'edges' ? 'mark' : 'angle'), w.said.join()).toBe(true);
        for (const x of [w.a, w.b]) expect((w.host.companion.surface!.seams ?? []).some((s) => s.part === x)).toBe(true);
      }
      await unwrapMenu(w).choose('conformal', [{ part: w[other], faces: FACES }], 'base');
      expect(w.host.companion.surface!.seams ?? []).toEqual([]);
      expectSame(w);
      return (api.uvIslands(w.host.design, w.host.companion, [{ part: w[other], faces: FACES }], 'base') as api.Island[]).length;
    };
    expect(await uvs('there')).toBe(await uvs('here'));
  });
});

describe('corners named on a mirror image', () => {
  it('are the same places on the part that takes the edit', () => {
    const w = world();
    const place = (part: number, face: number, corner: number): readonly number[] => api.facesOf(w.host.design, part)[face]!.tris.flat()[corner]!.pos;
    for (let corner = 0; corner < 6; corner++) {
      const [e] = linkedEdits(w.host, [api.alignUVs({ corners: [{ part: w.a, face: 0, corner: 0 }, { part: w.b, face: 1, corner }] }, 'u')]);
      const inner = (e!.args[1] as readonly api.Edit[])[0]!;
      const { corners } = inner.args[0] as { corners: api.UvCornerRef[] };
      expect(corners[1]).toMatchObject({ part: w.a, face: 1 });
      expect(close(at(ACROSS, place(w.a, 1, corners[1]!.corner) as api.Vec3), place(w.b, 1, corner))).toBe(true);
    }
  });
});

it('a texture that has the others packed together to make room is still put on the picked part, not lost to its copy', async () => {
  const w = world('both sides', true);
  const pic = (n: number) => ({ png: blocks(n, 64, 64).toPng({ depth: 32 }), name: `P${n}`, file: `textures/p${n}.png` }) as never;
  await w.host.edit('More', [api.addPartOfType('Mesh', { faces: [0, 1, 2].flatMap((i) => api.box([60 + i * 10, 0, 0], [64 + i * 10, 8, 2])) })]);
  const more = w.host.design.parts.at(-1)!.id;
  let n = 0;
  while (w.host.design.palette.some((s, i) => i > 1 && !s.image)) await w.host.edit('Fill', [api.applyTexture([{ part: more, faces: [n] }], pic(20 + n++))]);
  const slots = (): number => w.host.design.palette.filter((s) => s.image).length;
  const full = slots();
  const d = { host: () => w.host, status: w.status, readSources: async () => ({}), keep: () => undefined, unplace: async () => undefined } as never;
  await commitPlaced(d, 'Import', api.applyTexture([{ part: w.b, faces: [4] }], pic(99)), []);
  expect(w.said).toEqual([]);
  expect(slots()).toBeLessThanOrEqual(full);
  const on = api.faceTextures(w.host.design, w.host.companion, [{ part: w.a, faces: [4] }]).map((t) => t.name);
  expect(on).toEqual(['P99']);
  expectSame(w);
});

describe('what stays as it was', () => {
  it('edits of parts that are linked to nothing, and edits that paint no face', () => {
    const w = world();
    const lone = [api.setFinish([{ part: w.lone, faces: [0] }, { part: w.lone, faces: [0] }], {}), api.flipUVs({ corners: [{ part: w.lone, face: 0, corner: 1 }] }, 'u')];
    expect(linkedEdits(w.host, lone)).toEqual(lone);
    const others = [api.placeDecal(w.texture, { faces: [{ part: w.a, faces: [0] }] }), api.pinUVs({ corners: [{ part: w.lone, face: 0, corner: 0 }] }, true)];
    expect(linkedEdits(w.host, others)).toEqual(others);
    expect(linkedEdits({ design: w.host.design, companion: api.EMPTY_COMPANION }, [api.setFinish([{ part: w.a, faces: [0] }], {})])).toHaveLength(1);
  });

  it('symmetry on a linked pair: one face painted is one face on each, not its mirror image too', async () => {
    const w = world();
    w.host.companion = { ...w.host.companion, symmetry: { [w.a]: { axis: 'y', at: 4, keepPositive: true } } } as never;
    const p = finishPanel(w);
    // Asked on the one that has none of its own, as after a turn: paint goes on all the same.
    p.panel.show([{ part: w.b, faces: [2] }]);
    await onBoth(w, () => p.set('paint', '#ff0000'));
    const attrs = api.facesOf(w.host.design, w.a).map((f) => JSON.stringify([...f.attr]));
    expect(attrs.filter((x) => x === attrs[2])).toHaveLength(1);
  });
});
