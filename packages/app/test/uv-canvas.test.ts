// SPDX-License-Identifier: MIT
// The UV editor's canvas (Surface B Task 4): one draw per change, never a frame without one; the corners in their
// colors; zoom at the pointer.
import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { INNER_SHARE, RIM_LEAST, UV_CORNER_PICKED, UV_CORNER_PINNED, UvCanvas } from '../src/renderer/surface/uv-canvas';
import type { UvView } from '../src/renderer/surface/uv-pick';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { CountingRenderer, manualSchedule } from './helpers/uv-rig';

const VIEW: UvView = {
  layer: 'base',
  sel: [{ part: 1, faces: [0] }],
  faces: [{ part: 1, face: 0, slot: 2, effect: 0, uvs: [[0.1, 0.1], [0.3, 0.1], [0.3, 0.3]], pos: [[0, 0, 0], [1, 0, 0], [1, 1, 0]], outline: [[0, 1], [1, 2], [2, 0]] }],
};

describe('the UV canvas', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  it('draws only on change', () => {
    const s = manualSchedule();
    const r = new CountingRenderer();
    const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => r, schedule: s.schedule });
    s.flush();
    const before = r.renders;
    // No change, no frame, however many times the page paints.
    for (let i = 0; i < 5; i++) expect(s.flush()).toBe(0);
    expect(r.renders).toBe(before);
    // Several changes before the paint: one draw.
    c.setFaces(VIEW, { picked: new Set(), pinned: new Set() });
    c.zoomAt([10, 10], 1.2);
    c.pan(3, 4);
    expect(s.flush()).toBe(1);
    expect(r.renders).toBe(before + 1);
    expect(s.flush()).toBe(0);
    // Disposed: the renderer goes, and nothing more is drawn.
    c.dispose();
    expect(r.disposed).toBe(true);
    c.invalidate();
    expect(s.flush()).toBe(0);
  });

  const mk = () => new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new CountingRenderer(), schedule: manualSchedule().schedule });
  const near = (a: readonly number[], b: readonly number[]) => a.every((x, i) => Math.abs(x - b[i]!) < 1e-6);

  it('picked and pinned corners draw in their colors', () => {
    const c = mk();
    // Corner 0 picked (and pinned: picked shows first), corner 1 pinned, corner 2 plain.
    c.setFaces(VIEW, { picked: new Set(['0:0']), pinned: new Set(['0:0', '0:1']) });
    expect(c.points.geometry.getAttribute('position').count).toBe(2);
    expect(near(c.cornerColor(0), UV_CORNER_PICKED)).toBe(true);
    expect(near(c.cornerColor(1), UV_CORNER_PINNED)).toBe(true);
    expect(UV_CORNER_PICKED.join()).not.toBe(UV_CORNER_PINNED.join());
  });

  it('plain corners draw no point', () => {
    const c = mk();
    c.setFaces(VIEW, { picked: new Set(), pinned: new Set() });
    expect(c.points.geometry.getAttribute('position').count).toBe(0);
  });

  it('pinned corners always draw', () => {
    const c = mk();
    c.setFaces(VIEW, { picked: new Set(), pinned: new Set(['0:2']) });
    expect(c.points.geometry.getAttribute('position').count).toBe(1);
    expect(near(c.cornerColor(0), UV_CORNER_PINNED)).toBe(true);
  });

  /** Each line drawn in `o`, as its two ends (either way round) and its strength. */
  const drawn = (o: THREE.LineSegments): { at: string; a: number }[] => {
    const p = o.geometry.getAttribute('position'), c = o.geometry.getAttribute('color');
    if (!p) return [];
    const end = (i: number) => `${p.getX(i).toFixed(3)},${p.getY(i).toFixed(3)}`;
    return Array.from({ length: p.count / 2 }, (_, k) => ({ at: [end(k * 2), end(k * 2 + 1)].sort().join(' '), a: c.getW(k * 2) }));
  };
  const rest = (c: UvCanvas) => (c.baseLines.material as THREE.LineBasicMaterial).opacity;
  /** Faces 0 and 1 a quad of two loose triangles, face 2 a copy of face 0, face 3 apart; islands [0 1], [2], [3]. */
  const uvs: [number, number][][] = [[[0.1, 0.1], [0.5, 0.1], [0.5, 0.5]], [[0.1, 0.1], [0.5, 0.5], [0.1, 0.5]], [[0.1, 0.1], [0.5, 0.1], [0.5, 0.5]], [[0.6, 0.6], [0.9, 0.6], [0.9, 0.9]]];
  const FOUR: UvView = { layer: 'base', sel: [], faces: uvs.map((u, i) => ({ ...VIEW.faces[0]!, face: i, uvs: u })) };
  const ISLANDS = Int32Array.from([0, 0, 1, 2]);
  const corners = (...fs: number[]) => new Set(fs.flatMap((f) => [0, 1, 2].map((k) => `${f}:${k}`)));

  it('one thing stands out: a pick smaller than everything, and the island under the pointer with its copies; every face picked is no pick', () => {
    const c = mk();
    c.resize(800, 800);
    c.frame([0, 0, 1, 1]);
    c.setFaces(FOUR, { picked: new Set(), pinned: new Set(), island: ISLANDS });
    // Eight distinct lines, none of them standing out.
    expect(drawn(c.baseLines)).toHaveLength(8);
    expect([drawn(c.pickLines).length, drawn(c.hoverLines).length, rest(c)]).toEqual([0, 0, 1]);
    c.setFaces(FOUR, { picked: corners(0, 1, 2, 3), pinned: new Set(), island: ISLANDS });
    expect([drawn(c.pickLines).length, rest(c)]).toEqual([0, 1]);
    // One face picked: its three lines bright, the rest dim.
    c.setFaces(FOUR, { picked: corners(3), pinned: new Set(), island: ISLANDS });
    expect(drawn(c.pickLines)).toHaveLength(3);
    expect(rest(c)).toBeLessThan(0.5);
    // A copy in the stack picked: the one line there shows it.
    c.setFaces(FOUR, { picked: corners(2), pinned: new Set(), island: ISLANDS });
    expect(drawn(c.pickLines)).toHaveLength(3);
    // The pointer on the copy: its lines alone (islands 0 and 1 have other rims); the pick stays bright with it.
    c.setHover(2);
    expect(c.hoveredFaces).toEqual([2]);
    expect(drawn(c.hoverLines)).toHaveLength(3);
    expect(drawn(c.pickLines)).toHaveLength(3);
    c.setHover(null);
    expect(drawn(c.hoverLines)).toHaveLength(0);
    // A true copy of an island comes with it.
    const twice: UvView = { ...FOUR, faces: [...FOUR.faces, { ...FOUR.faces[3]!, face: 9 }] };
    c.setFaces(twice, { picked: new Set(), pinned: new Set(), island: Int32Array.from([0, 0, 1, 2, 3]) });
    c.setHover(3);
    expect(c.hoveredFaces).toEqual([3, 4]);
    expect(rest(c)).toBeLessThan(0.5);
    // A face of another effect never stands out, picked or not.
    c.setHover(null);
    c.setFaces(FOUR, { picked: corners(3), pinned: new Set(), island: ISLANDS, dim: (f) => f === 3 });
    expect(drawn(c.pickLines)).toHaveLength(0);
  });

  it('island edges are strong, a quad\'s diagonal faint, and gone once it crowds', () => {
    const c = mk();
    c.resize(800, 800);
    c.frame([0, 0, 1, 1]);
    const two: UvView = { ...FOUR, faces: FOUR.faces.slice(0, 2) };
    c.setFaces(two, { picked: new Set(), pinned: new Set(), island: ISLANDS.slice(0, 2) });
    const diagonal = () => drawn(c.baseLines).find((l) => l.at === '0.100,0.100 0.500,0.500');
    expect(drawn(c.baseLines).filter((l) => l.a === 1)).toHaveLength(4);
    expect(diagonal()!.a).toBeCloseTo(INNER_SHARE, 5);
    // Strongest first, and each pixel takes one line only, so lines crossing a strip never add up to a solid block.
    const a = drawn(c.baseLines).map((l) => l.a);
    expect(a).toEqual([...a].sort((x, y) => y - x));
    expect((c.baseLines.material as THREE.Material).depthWrite).toBe(true);
    // Zoomed out until the quad is a few px across: its diagonal goes, its rim eases to the least it ever shows.
    c.zoomAt([400, 400], 1 / 60);
    expect(diagonal()).toBeUndefined();
    expect(drawn(c.baseLines)).toHaveLength(4);
    for (const l of drawn(c.baseLines)) {
      expect(l.a).toBeGreaterThanOrEqual(RIM_LEAST - 1e-6);
      expect(l.a).toBeLessThan(RIM_LEAST + 0.01);
    }
  });

  it('Lines off hides every line and dot but the pick and the island under the pointer', () => {
    const c = mk();
    c.resize(800, 800);
    c.setFaces(FOUR, { picked: corners(3), pinned: new Set(['0:0']), island: ISLANDS });
    c.lines = false;
    expect(drawn(c.baseLines)).toHaveLength(0);
    expect(drawn(c.pickLines)).toHaveLength(3);
    expect(c.points.geometry.getAttribute('position').count).toBe(3);
    c.setHover(0);
    expect(drawn(c.hoverLines)).toHaveLength(5);
    // Every face picked: the pick still shows, each line once, with its dots.
    c.setHover(null);
    c.setFaces(FOUR, { picked: corners(0, 1, 2, 3), pinned: new Set(), island: ISLANDS });
    expect([drawn(c.baseLines).length, drawn(c.pickLines).length, c.points.geometry.getAttribute('position').count]).toEqual([0, 8, 7]);
    // With the lines on nothing stands out: the pick is everything.
    c.lines = true;
    expect([drawn(c.baseLines).length, drawn(c.pickLines).length]).toEqual([8, 0]);
    // Nothing picked: the texture shows bare.
    c.lines = false;
    c.setFaces(FOUR, { picked: new Set(), pinned: new Set(), island: ISLANDS });
    expect([drawn(c.baseLines).length, drawn(c.pickLines).length, c.points.geometry.getAttribute('position').count]).toEqual([0, 0, 0]);
  });

  it('a pick so large that its lines crowd fades, never to nothing', () => {
    const c = mk();
    c.resize(800, 800);
    c.frame([0, 0, 1, 1]);
    // A 40 x 40 grid of quads, 4 px each, one island: 3,200 triangles whose inner lines all crowd.
    const n = 40, s = 0.2 / n;
    const quad = (i: number, up: boolean): [number, number][] => {
      const x = 0.4 + s * (i % n), y = 0.4 + s * Math.floor(i / n);
      return up ? [[x, y], [x + s, y], [x + s, y + s]] : [[x, y], [x + s, y + s], [x, y + s]];
    };
    const grid: UvView = { layer: 'base', sel: [], faces: Array.from({ length: n * n * 2 }, (_, i) => ({ ...VIEW.faces[0]!, face: i, uvs: quad(i >> 1, i % 2 === 0) })) };
    const island = new Int32Array(grid.faces.length);
    const dots = () => c.points.geometry.getAttribute('position').count;
    c.lines = false;
    // Everything picked: its rim alone, eased where it crowds; the inner lines go, and the dots but for cells hardly filled.
    c.setFaces(grid, { picked: corners(...grid.faces.map((_, i) => i)), pinned: new Set(), island });
    expect(drawn(c.pickLines)).toHaveLength(4 * n);
    for (const l of drawn(c.pickLines)) expect(l.a).toBeGreaterThanOrEqual(RIM_LEAST - 1e-6);
    expect(dots()).toBeLessThan((41 * 41) / 5);
    // A block in the middle, no rim among its lines: every line crowds, so dots spread wide enough apart stand for it.
    const block = grid.faces.flatMap((_, i) => ((i >> 1) % n >= 10 && (i >> 1) % n < 30 && Math.floor((i >> 1) / n) >= 10 && Math.floor((i >> 1) / n) < 30 ? [i] : []));
    for (const on of [false, true]) {
      c.lines = on;
      c.setFaces(grid, { picked: corners(...block), pinned: new Set(), island });
      expect(drawn(c.pickLines)).toHaveLength(0);
      expect(dots()).toBeGreaterThan(8);
      expect(dots()).toBeLessThan((21 * 21) / 2);
    }
  });

  it('a face one texel big or less has a mark when it is not picked, and Lines off hides it with the rest', () => {
    const c = mk();
    c.resize(800, 800);
    c.frame([0, 0, 1, 1]);
    const dots = () => c.points.geometry.getAttribute('position').count;
    const face = (i: number, at: [number, number], size: number): UvView['faces'][number] => ({ ...VIEW.faces[0]!, face: i, uvs: [at, [at[0] + size, at[1]], [at[0], at[1] + size]] });
    // Two ordinary faces and one whose three corners lie on one spot: its lines have no length.
    const view: UvView = { layer: 'base', sel: [], faces: [face(0, [0.1, 0.1], 0.3), face(1, [0.6, 0.1], 0.3), face(2, [0.5, 0.8], 0)] };
    c.setFaces(view, { picked: new Set(), pinned: new Set() });
    expect(dots()).toBe(1);
    const at = [...c.points.geometry.getAttribute('position').array].slice(0, 2);
    expect(at[0]).toBeCloseTo(0.5, 6);
    expect(at[1]).toBeCloseTo(0.8, 6);
    // Picked, its own dot stands for it, once.
    c.setFaces(view, { picked: new Set(['2:0', '2:1', '2:2']), pinned: new Set() });
    expect(dots()).toBe(1);
    c.lines = false;
    c.setFaces(view, { picked: new Set(), pinned: new Set() });
    expect(dots()).toBe(0);
  });

  it('dots: a few picked corners always show, many fade where they crowd, pinned ones always show', () => {
    const c = mk();
    c.resize(800, 800);
    c.frame([0, 0, 1, 1]);
    // A 10 x 10 grid of small triangles, one corner each at 0.004 apart: 3 px on screen.
    const many: UvView = { layer: 'base', sel: [], faces: Array.from({ length: 100 }, (_, i) => ({ ...VIEW.faces[0]!, face: i, uvs: [[0.5 + 0.004 * (i % 10), 0.5 + 0.004 * Math.floor(i / 10)], [0.9, 0.9], [0.9, 0.1]] as [number, number][] })) };
    const dots = () => c.points.geometry.getAttribute('position').count;
    const firsts = (n: number) => new Set(Array.from({ length: n }, (_, i) => `${i}:0`));
    c.setFaces(many, { picked: firsts(20), pinned: new Set() });
    expect(dots()).toBe(20);
    // Their faces aren't picked whole, so no line stands for them: a few dots stay, wide apart.
    c.setFaces(many, { picked: firsts(100), pinned: new Set() });
    const left = dots();
    expect(left).toBeGreaterThan(0);
    expect(left).toBeLessThanOrEqual(9);
    c.setFaces(many, { picked: firsts(100), pinned: new Set(['7:0']) });
    expect(dots()).toBeGreaterThanOrEqual(left);
    expect(dots()).toBeLessThanOrEqual(left + 1);
    c.zoomAt([400, 400], 16);
    expect(dots()).toBe(100);
  });

  it('true proportions: a texel is a square on a 256 x 2048 image, framed whole, and the zoom keeps the place under the pointer', () => {
    const c = mk();
    c.resize(400, 720);
    c.setBackground({ texture: null, size: [256, 2048], rect: null }, true);
    c.frame([0, 0, 1, 1]);
    const texel = () => {
      const [a, b] = [c.toPx([0, 0]), c.toPx([1 / 256, 1 / 2048])];
      return [b[0] - a[0], a[1] - b[1]];
    };
    expect(texel()[0]).toBeCloseTo(texel()[1]!, 9);
    // The whole image, as tall as the pane lets it with the margin.
    expect(c.toPx([0, 0])[1] - c.toPx([0, 1])[1]).toBeCloseTo(0.9 * 720, 6);
    expect(c.toPx([1, 0])[0] - c.toPx([0, 0])[0]).toBeCloseTo((0.9 * 720) / 8, 6);
    const at = c.toUv([190, 300]);
    c.zoomAt([190, 300], 3);
    c.toUv([190, 300]).forEach((x, i) => expect(x).toBeCloseTo(at[i]!, 9));
    expect(texel()[0]).toBeCloseTo(texel()[1]!, 9);
    // A drag moves the image with the pointer, both ways.
    const p = c.toPx([0.5, 0.5]);
    c.pan(10, -7);
    expect(c.toPx([0.5, 0.5])).toEqual([expect.closeTo(p[0] + 10, 6), expect.closeTo(p[1] - 7, 6)]);
    expect(c.uvPerPx[0] / c.uvPerPx[1]).toBeCloseTo(8, 9);
  });

  it('an image that arrives with another shape is framed again, unless the user has moved the view', () => {
    const c = mk();
    c.resize(400, 400);
    c.setBackground({ texture: null, size: [256, 256], rect: null }, false);
    c.frame([0, 0, 1, 1]);
    c.setBackground({ texture: null, size: [1024, 512], rect: null }, false);
    expect(c.toPx([1, 0])[0] - c.toPx([0, 0])[0]).toBeCloseTo(360, 6);
    expect(c.toPx([0, 0])[1] - c.toPx([0, 1])[1]).toBeCloseTo(180, 6);
    c.zoomAt([50, 60], 2);
    const mid = c.toUv([200, 200]);
    c.setBackground({ texture: null, size: [512, 1024], rect: null }, false);
    c.toUv([200, 200]).forEach((x, i) => expect(x).toBeCloseTo(mid[i]!, 9));
  });

  it('another image shape, then the faces of the new row: the lines are worked out once, for the new faces', () => {
    const s = manualSchedule();
    const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new CountingRenderer(), schedule: s.schedule });
    c.resize(400, 400);
    c.setBackground({ texture: null, size: [256, 256], rect: null }, false);
    c.frame([0, 0, 1, 1]);
    c.setFaces(VIEW, { picked: new Set(), pinned: new Set() });
    const before = c.measured;
    // A row of another shape: its image comes first, then its faces. The old faces are not worked out at the new shape.
    c.setBackground({ texture: null, size: [1024, 512], rect: null }, false);
    expect(c.measured).toBe(before);
    const next: UvView = { ...VIEW, faces: [...VIEW.faces] };
    c.setFaces(next, { picked: new Set(['0:0']), pinned: new Set() });
    expect(c.measured).toBe(before + 1);
    expect(c.linesNow).not.toBeNull();
    s.flush();
    expect(c.measured).toBe(before + 1);
    // The framing took the new shape at once.
    expect(c.toPx([1, 0])[0] - c.toPx([0, 0])[0]).toBeCloseTo(360, 6);
  });

  it('another image shape with no new faces: the next draw (or a read of the lines) works the faces shown out at the new shape, once', () => {
    const s = manualSchedule();
    const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new CountingRenderer(), schedule: s.schedule });
    c.resize(400, 400);
    c.setBackground({ texture: null, size: [256, 256], rect: null }, false);
    c.setFaces(VIEW, { picked: new Set(['0:0']), pinned: new Set() });
    s.flush();
    const before = c.measured;
    c.setBackground({ texture: null, size: [1024, 512], rect: null }, false);
    s.flush();
    expect(c.measured).toBe(before + 1);
    expect(c.points.geometry.getAttribute('position').count).toBe(1);
    c.setBackground({ texture: null, size: [512, 1024], rect: null }, false);
    expect(c.linesNow).not.toBeNull();
    expect(c.measured).toBe(before + 2);
    s.flush();
    expect(c.measured).toBe(before + 2);
  });

  it('a texture freed while it is the one shown comes off the canvas at once', () => {
    const s = manualSchedule();
    const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new CountingRenderer(), schedule: s.schedule });
    const t = new THREE.DataTexture(new Uint8Array(64).fill(7), 4, 4);
    t.needsUpdate = true;
    c.setBackground({ texture: t, size: [4, 4], rect: null }, false);
    s.flush();
    const mat = c.field.material as THREE.MeshBasicMaterial;
    const mine = mat.map!;
    expect(mine).not.toBe(t);
    let freed = 0;
    mine.addEventListener('dispose', () => freed++);
    const draws = c.draws;
    t.dispose();
    expect(mat.map).toBeNull();
    expect(freed).toBe(1);
    // Drawn again without it, not left for the next change.
    s.flush();
    expect(c.draws).toBe(draws + 1);
    // A copy that isn't the one shown goes without a redraw.
    const u = new THREE.DataTexture(new Uint8Array(64).fill(9), 4, 4);
    c.setBackground({ texture: u, size: [4, 4], rect: null }, false);
    s.flush();
    const was = c.draws;
    t.dispose();
    s.flush();
    expect(c.draws).toBe(was);
    expect(mat.map).not.toBeNull();
  });

  it('the wheel zooms at the pointer: the UV under it stays', () => {
    const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new CountingRenderer(), schedule: () => undefined });
    c.resize(200, 100);
    const at = c.toUv([30, 70]);
    c.zoomAt([30, 70], 2);
    const now = c.toUv([30, 70]);
    expect(now[0]).toBeCloseTo(at[0], 12);
    expect(now[1]).toBeCloseTo(at[1], 12);
    expect(c.toPx(c.toUv([12, 34]))).toEqual([12, 34]);
  });
  describe('Repeat tiles the whole view', () => {
    const rig = (w = 400, h = 300) => {
      const s = manualSchedule();
      const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new CountingRenderer(), schedule: s.schedule });
      c.resize(w, h);
      s.flush();
      return { c, s };
    };
    /** The box a mesh's positions span, [x0, y0, x1, y1]. */
    const spanOf = (m: THREE.Mesh): number[] => {
      const a = m.geometry.getAttribute('position');
      const xs: number[] = [], ys: number[] = [];
      for (let i = 0; i < a.count; i++) (xs.push(a.getX(i)), ys.push(a.getY(i)));
      return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
    };
    const areaOf = (m: THREE.Mesh): number => {
      const a = m.geometry.getAttribute('position');
      let sum = 0;
      for (let i = 0; i + 2 < a.count; i += 3) sum += Math.abs((a.getX(i + 1) - a.getX(i)) * (a.getY(i + 2) - a.getY(i)) - (a.getX(i + 2) - a.getX(i)) * (a.getY(i + 1) - a.getY(i))) / 2;
      return sum;
    };
    /** The view's bounds: the UV at the canvas's corners. */
    const viewBox = (c: UvCanvas): number[] => {
      const [w, h] = c.sizePx;
      const a = c.toUv([0, h]), b = c.toUv([w, 0]);
      return [a[0], a[1], b[0], b[1]];
    };
    // The GPU takes 32-bit positions: a part in a million is as exact as the pane can show.
    const near4 = (a: number[], b: number[]) => a.forEach((x, i) => expect(Math.abs(x - b[i]!)).toBeLessThan(1e-6 * Math.max(1, Math.abs(b[i]!))));

    for (const size of [[1, 1], [300, 700], [256, 2048]] as const) {
      it(`one quad covers everything the pane shows, after a pan to u = 22 and a zoom out (${size.join(' x ')})`, () => {
        const { c, s } = rig();
        c.setBackground({ texture: null, size, rect: null }, true);
        c.frame([0, 0, 1, 1]);
        s.flush();
        near4(spanOf(c.field), viewBox(c));
        // To u = 22: a drag of the image's width in px, 22 times.
        c.pan(-22 * c.pxPerUv * c.aspect, 0);
        s.flush();
        near4(spanOf(c.field), viewBox(c));
        expect(spanOf(c.field)[2]).toBeGreaterThan(22);
        c.zoomAt([200, 150], 1 / 40);
        s.flush();
        near4(spanOf(c.field), viewBox(c));
        expect(c.field.visible).toBe(true);
        // Its texture coordinates are the UV position, so the texture's own wrap does the tiling.
        const p = c.field.geometry.getAttribute('position'), t = c.field.geometry.getAttribute('uv');
        for (let i = 0; i < p.count; i++) expect([t.getX(i), t.getY(i)]).toEqual([p.getX(i), p.getY(i)]);
      });
    }

    it('the quad is one mesh however many copies show, and the texture keeps the wrap it has', () => {
      const scenes: THREE.Scene[] = [];
      class Spy extends CountingRenderer {
        override render(scene?: THREE.Scene): void {
          if (scene) scenes.push(scene);
          super.render();
        }
      }
      const s = manualSchedule();
      const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new Spy(), schedule: s.schedule });
      c.resize(400, 300);
      const tex = new THREE.DataTexture(new Uint8Array(4 * 4 * 4), 4, 4);
      tex.wrapS = THREE.ClampToEdgeWrapping;
      tex.wrapT = THREE.RepeatWrapping;
      c.setBackground({ texture: tex, size: [4, 4], rect: null }, true);
      c.frame([0, 0, 1, 1]);
      c.pan(-5000, 0);
      c.zoomAt([200, 150], 1 / 30);
      expect(s.flush()).toBeGreaterThan(0);
      const map = (c.field.material as THREE.MeshBasicMaterial).map!;
      // The texture's own wrap, as the game sets it: clamped across and repeating up here.
      expect([map.wrapS, map.wrapT]).toEqual([THREE.ClampToEdgeWrapping, THREE.RepeatWrapping]);
      // However far out, the texture is drawn by that one mesh.
      const textured = () => scenes.at(-1)!.children.filter((o) => (o as THREE.Mesh).isMesh && o.visible && ((o as THREE.Mesh).material as THREE.MeshBasicMaterial).map === map);
      expect(textured()).toEqual([c.field]);
      c.zoomAt([200, 150], 1 / 1000);
      s.flush();
      expect(textured()).toEqual([c.field]);
    });

    it("the canvas draws its own copy of a texture it was given: zooming in and out leaves the view's texture as it is, and a changing frame is followed", () => {
      const { c, s } = rig();
      const frame = (k: number) => {
        const t = new THREE.DataTexture(new Uint8Array(64).fill(k), 4, 4);
        t.magFilter = THREE.LinearFilter;
        t.minFilter = THREE.LinearMipmapLinearFilter;
        t.wrapS = t.wrapT = THREE.RepeatWrapping;
        t.needsUpdate = true;
        return t;
      };
      const a = frame(1), b = frame(2);
      const [va, vb] = [a.version, b.version];
      c.setBackground({ texture: a, size: [64, 64], rect: null }, true);
      c.frame([0, 0, 1, 1]);
      c.zoomAt([200, 150], 1 / 50);
      s.flush();
      expect((c.field.material as THREE.MeshBasicMaterial).map!.magFilter).toBe(THREE.LinearFilter);
      c.zoomAt([200, 150], 400);
      s.flush();
      const mine = (c.field.material as THREE.MeshBasicMaterial).map!;
      expect(mine).not.toBe(a);
      expect(mine.image).toBe(a.image);
      // Only the magnifying filter follows the zoom: the minifying one is the texture's own, mipmaps and all.
      expect(mine.minFilter).toBe(THREE.LinearMipmapLinearFilter);
      expect(a.minFilter).toBe(THREE.LinearMipmapLinearFilter);
      // Magnified past a texel: Nearest here, and the view's own is as it was.
      expect(mine.magFilter).toBe(THREE.NearestFilter);
      expect(a.magFilter).toBe(THREE.LinearFilter);
      c.zoomAt([200, 150], 1 / 400);
      s.flush();
      expect(a.magFilter).toBe(THREE.LinearFilter);
      expect(a.version).toBe(va);
      expect(mine.magFilter).toBe(THREE.LinearFilter);
      // The next frame of an effect (Play): drawn at once, the same way, and left alone too.
      c.setBackground({ texture: b, size: [64, 64], rect: null }, true);
      c.zoomAt([200, 150], 400);
      s.flush();
      const next = (c.field.material as THREE.MeshBasicMaterial).map!;
      expect(next.image).toBe(b.image);
      expect([b.magFilter, b.version]).toEqual([THREE.LinearFilter, vb]);
      // Dispose frees the copies.
      let freed = 0;
      for (const t of [mine, next]) t.addEventListener('dispose', () => freed++);
      c.dispose();
      expect(freed).toBe(2);
    });

    it("the canvas's copies go one at a time when it holds too many, and with the original that made them", () => {
      const { c } = rig();
      const tex = (k: number) => new THREE.DataTexture(new Uint8Array(64).fill(k), 4, 4);
      const made = Array.from({ length: 9 }, (_, k) => tex(k));
      const freed: boolean[] = made.map(() => false);
      const copyOf = (k: number): THREE.Texture => {
        c.setBackground({ texture: made[k]!, size: [4, 4], rect: null }, true);
        const m = (c.field.material as THREE.MeshBasicMaterial).map!;
        m.addEventListener('dispose', () => (freed[k] = true));
        return m;
      };
      // Eight copies fit; the ninth takes the one used longest ago, and no other.
      for (let k = 0; k < 8; k++) copyOf(k);
      expect(freed.filter(Boolean)).toHaveLength(0);
      copyOf(8);
      expect(freed.map((f, k) => (f ? k : -1)).filter((k) => k >= 0)).toEqual([0]);
      // A texture the canvas draws again is the newest: the next one in goes after it.
      copyOf(1);
      const extra = tex(99);
      c.setBackground({ texture: extra, size: [4, 4], rect: null }, true);
      expect(freed[1]).toBe(false);
      expect(freed[2]).toBe(true);
      // The original freed elsewhere (a new image for its slot): the canvas's copy of it is freed too.
      made[3]!.dispose();
      expect(freed[3]).toBe(true);
      // The copy asked for again after that is a new one from what the original holds now.
      c.dispose();
      expect(freed.filter(Boolean).length).toBeGreaterThanOrEqual(3);
    });

    it('the sheet mask is freed once no piece shows it, and made again when one does', () => {
      const { c } = rig();
      const mask = () => c.mask.visible;
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.25, 0.75, 0.75] }, true);
      expect(mask()).toBe(true);
      const held = (c as unknown as { maskMat: THREE.MeshBasicMaterial }).maskMat.alphaMap!;
      let freed = 0;
      held.addEventListener('dispose', () => freed++);
      // The same piece again keeps it; Repeat off, or a picture of its own, frees it.
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.25, 0.75, 0.75] }, true);
      expect(freed).toBe(0);
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.25, 0.75, 0.75] }, false);
      expect(freed).toBe(1);
      expect((c as unknown as { maskMat: THREE.MeshBasicMaterial }).maskMat.alphaMap).toBeNull();
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.25, 0.75, 0.75] }, true);
      expect((c as unknown as { maskMat: THREE.MeshBasicMaterial }).maskMat.alphaMap).not.toBeNull();
      c.setBackground({ texture: null, size: [64, 32], rect: null }, true);
      expect((c as unknown as { maskMat: THREE.MeshBasicMaterial }).maskMat.alphaMap).toBeNull();
    });

    it('far out at the UV limit (1024) the repeating quad still covers the view and carries its position as its coordinates', () => {
      const { c, s } = rig();
      const tex = new THREE.DataTexture(new Uint8Array(64), 4, 4);
      tex.wrapS = tex.wrapT = THREE.RepeatWrapping;
      c.setBackground({ texture: tex, size: [4, 4], rect: [0, 0, 0.5, 0.5] }, true);
      c.frame([1016, 1016, 1024, 1024]);
      s.flush();
      const box = spanOf(c.field);
      near4(box, viewBox(c));
      expect(box[0]).toBeGreaterThan(1000);
      expect(box[2]).toBeLessThan(1030);
      const p = c.field.geometry.getAttribute('position'), t = c.field.geometry.getAttribute('uv');
      for (let i = 0; i < p.count; i++) expect([t.getX(i), t.getY(i)]).toEqual([p.getX(i), p.getY(i)]);
      // The one-texel steps still show at the limit: float32 holds 1/64 of a texel of a 4 px image there.
      expect(Math.fround(1024 + 1 / 16) - 1024).toBeCloseTo(1 / 16, 6);
      expect(c.mask.visible).toBe(true);
      near4(spanOf(c.mask), box);
    });

    it('a sheet piece off a texture, then Repeat off, frees the boxes it drew before', () => {
      const { c } = rig();
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.25, 0.75, 0.75] }, false);
      const old = c.dims.children.map((m) => (m as THREE.Mesh).geometry);
      expect(old).toHaveLength(4);
      let freed = 0;
      for (const g of old) g.addEventListener('dispose', () => freed++);
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.25, 0.75, 0.75] }, false);
      expect(freed).toBe(4);
    });

    it('the image itself is outlined and at full strength, its copies a little dimmer', () => {
      const { c, s } = rig();
      c.setBackground({ texture: null, size: [300, 700], rect: null }, true);
      c.frame([0, 0, 1, 1]);
      c.zoomAt([200, 150], 1 / 5);
      s.flush();
      const box = viewBox(c);
      expect(c.outline.visible).toBe(true);
      const o = c.outline.geometry.getAttribute('position');
      const pts = Array.from({ length: o.count }, (_, i) => [o.getX(i), o.getY(i)]);
      expect(new Set(pts.map((q) => q.join()))).toEqual(new Set(['0,0', '1,0', '1,1', '0,1']));
      // The dim lies over the view and not over the image: its area is the view's less the image's.
      expect(c.copyDim.visible).toBe(true);
      const [x0, y0, x1, y1] = box as [number, number, number, number];
      expect(areaOf(c.copyDim)).toBeCloseTo((x1 - x0) * (y1 - y0) - 1, 3);
      const m = c.copyDim.material as THREE.MeshBasicMaterial;
      expect(m.opacity).toBeGreaterThan(0);
      expect(m.opacity).toBeLessThan(0.5);
      // Panned off the image: the view is all copies.
      c.pan(-3000, 0);
      s.flush();
      const [a0, b0, a1, b1] = viewBox(c) as [number, number, number, number];
      expect(a0).toBeGreaterThan(1);
      expect(areaOf(c.copyDim)).toBeCloseTo((a1 - a0) * (b1 - b0), 3);
    });

    it('a sheet piece shows undimmed and the rest dimmed, in every copy', () => {
      const { c, s } = rig();
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.5, 0.75, 1] }, true);
      c.frame([0, 0, 1, 1]);
      c.pan(-3000, 0);
      s.flush();
      expect(c.mask.visible).toBe(true);
      expect(spanOf(c.mask)).toEqual(spanOf(c.field));
      const mat = c.mask.material as THREE.MeshBasicMaterial;
      const tex = mat.alphaMap as THREE.DataTexture;
      expect(tex.wrapS).toBe(1000);
      expect(tex.wrapT).toBe(1000);
      // The mask's texel (x, y) is dim (255) outside the piece and clear inside it, at the sheet's own px.
      const px = (x: number, y: number) => (tex.image.data as Uint8Array)[(y * 64 + x) * 2 + 1];
      expect([tex.image.width, tex.image.height]).toEqual([64, 32]);
      expect(px(16, 16)).toBe(0);
      expect(px(47, 31)).toBe(0);
      expect(px(15, 16)).toBe(255);
      expect(px(48, 16)).toBe(255);
      expect(px(30, 15)).toBe(255);
      // The boxes the single copy used stay out: the mask does their work in every copy.
      expect(c.dims.visible).toBe(false);
    });

    it('Repeat off draws the image alone, as before', () => {
      const { c, s } = rig();
      c.setBackground({ texture: null, size: [64, 32], rect: [0.25, 0.25, 0.75, 0.75] }, false);
      c.frame([0, 0, 1, 1]);
      c.pan(-3000, 0);
      s.flush();
      expect(spanOf(c.field)).toEqual([0, 0, 1, 1]);
      expect(c.outline.visible).toBe(false);
      expect(c.copyDim.visible).toBe(false);
      expect(c.mask.visible).toBe(false);
      expect(c.dims.visible).toBe(true);
      expect(c.dims.children).toHaveLength(4);
    });
  });

  describe('a picture that stands at a place of its own', () => {
    const at = [14, 32, 60, 240] as const;
    const rig = () => {
      const s = manualSchedule();
      const c = new UvCanvas(new FakeEl('div') as unknown as HTMLElement, { renderer: () => new CountingRenderer(), schedule: s.schedule });
      c.resize(500, 400);
      c.setBackground({ texture: null, size: [64, 256], rect: null }, false);
      return { c, s };
    };
    const close = (a: readonly number[], b: readonly number[]) => a.forEach((x, i) => expect(x).toBeCloseTo(b[i]!, 6));
    /** The box a mesh of quads covers, in UV: its first quad's. */
    const box = (m: THREE.Mesh) => ((p) => [p.getX(0), p.getY(0), p.getX(2), p.getY(2)])(m.geometry.getAttribute('position'));

    it('has its corners there, whichever whole sheet it is', () => {
      const { c } = rig();
      c.standAt(at);
      close(c.toPx([0, 1]), [14, 32]);
      close(c.toPx([1, 0]), [74, 272]);
      c.standAt(at, [37, 0]);
      close(c.toPx([37, 1]), [14, 32]);
      close(c.toPx([38, 0]), [74, 272]);
    });

    it('stays under the pointer in a zoom, and a zoom out stops where it stands', () => {
      const { c } = rig();
      c.standAt(at);
      const under = c.toUv([40, 100]);
      c.zoomAt([40, 100], 4);
      close(c.toUv([40, 100]), under);
      expect(c.moved).toBe(true);
      // A new size, or faces on another sheet, keep the zoom.
      c.standAt(at, [2, 0]);
      close(c.toUv([40, 100]), [under[0] + 2, under[1]]);
      for (let i = 0; i < 20; i++) c.zoomAt([200, 300], 1 / 1.2);
      close(c.toPx([2, 1]), [14, 32]);
      expect(c.moved).toBe(false);
      // Panned at that size, one more turn brings it back.
      c.pan(30, 5);
      c.zoomAt([0, 0], 1 / 1.2);
      close(c.toPx([2, 1]), [14, 32]);
    });

    it('brings a box into sight beside what covers the pane, as a zoom that another call leaves alone', () => {
      const { c } = rig();
      c.standAt(at, [3, 0]);
      c.lookAt([3.2, 0.4, 3.4, 0.5], [0, 32, 300, 368]);
      close(c.toPx([3.3, 0.45]), [150, 216]);
      const [l, t] = c.toPx([3.2, 0.5]), [r, b] = c.toPx([3.4, 0.4]);
      expect(l! >= 0 && r! <= 300 && t! >= 32 && b! <= 400).toBe(true);
      const sig = c.viewSig;
      c.standAt(at, [3, 0]);
      expect(c.viewSig).toBe(sig);
      c.moved = false;
      c.standAt(at, [3, 0]);
      close(c.toPx([3, 1]), [14, 32]);
    });

    it('stays there when a picture of another shape comes', () => {
      const { c } = rig();
      c.standAt(at);
      c.setBackground({ texture: null, size: [128, 256], rect: null }, false);
      close(c.toPx([0, 1]), [14, 32]);
      close(c.toPx([0, 0]), [14, 272]);
    });

    it('repeats along its strips alone', () => {
      const { c, s } = rig();
      c.setBackground({ texture: null, size: [64, 256], rect: null }, 'along');
      c.standAt(at, [3, 0]);
      s.flush();
      const [l, b, r, t] = box(c.field);
      close([b!, t!], [0, 1]);
      expect(l!).toBeLessThan(3);
      expect(r!).toBeGreaterThan(9);
      expect(c.outline.position.x).toBe(3);
      // Framed again, it is the image at 0 to 1 as ever.
      c.frame([0, 0, 1, 1]);
      expect(c.outline.position.x).toBe(0);
    });

    it('takes faint lines over it, and drops them', () => {
      const { c } = rig();
      c.setTrace(Float32Array.from([0, 0, 1, 1, 0.5, 0, 0.5, 1]), 0.2);
      expect(c.traceLines.visible).toBe(true);
      expect(c.traceLines.geometry.getAttribute('position').count).toBe(4);
      expect(c.traceLines.geometry.getAttribute('color').getW(0)).toBeCloseTo(0.2, 6);
      c.setTrace(null);
      expect(c.traceLines.visible).toBe(false);
    });
  });
});
