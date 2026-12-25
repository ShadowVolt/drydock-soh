// SPDX-License-Identifier: MIT
// The corner axis gizmo and the bow marker without the DOM (renderer/view/axis-gizmo.ts): the ship-term labels and
// the axis colours, the layout turning with the camera, a click on an axis end giving its named view, and the
// bow marker on +Y. The views a click gives are checked against camera-math's namedView, the numpad's own.
import { describe, expect, it, vi } from 'vitest';
import type * as api from '@drydock-soh/core/api';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { AxisGizmo, bowArrowAngle, bowMarkerAt, endHalf, GIZMO_ENDS, gizmoHit, gizmoLayout, hitSpots, gizmoShapes, GIZMO_PX, gizmoSize, horizonMarks, horizonTextPx, onGizmo, TEXT_MIN_PX } from '../src/renderer/view/axis-gizmo';
import { TEXT } from '../src/shared/text';
import * as THREE from 'three';
import { applyOrbit, cameraBasis, namedView, type Orbit } from '../src/renderer/view/camera-math';
import { layoutHandles } from '../src/renderer/view/handles';
import { VIEW_COLOURS } from '../src/renderer/theme';
import { effectiveKeymap } from '../src/shared/keys';
import { pressRoles } from '../src/renderer/mouse-map';

/** The camera's right, up and toward-the-viewer vectors for an orbit, as Viewport.basis() gives them. */
function basisOf(o: Orbit): { right: api.Vec3; up: api.Vec3; toward: api.Vec3 } {
  const cy = Math.cos(o.yaw), sy = Math.sin(o.yaw), cp = Math.cos(o.pitch), sp = Math.sin(o.pitch);
  return { right: [-cy, sy, 0], up: [-sy * sp, -cy * sp, cp], toward: [sy * cp, cy * cp, sp] };
}
const start: Orbit = { target: [0, 0, 0], distance: 60, yaw: 0.6, pitch: 0.35, ortho: false };
const end = (id: string) => GIZMO_ENDS.find((e) => e.id === id)!;

describe('the axis gizmo', () => {
  it("lists the six ends, a letter on each plus end, with the ship's side as each end's tooltip", () => {
    expect(GIZMO_ENDS.map((e) => [e.id, e.dir, e.label, e.tip])).toEqual([
      ['starboard', [1, 0, 0], 'X', TEXT.ship.endTip.starboard],
      ['port', [-1, 0, 0], null, TEXT.ship.endTip.port],
      ['fore', [0, 1, 0], 'Y', TEXT.ship.endTip.fore],
      ['aft', [0, -1, 0], null, TEXT.ship.endTip.aft],
      ['up', [0, 0, 1], 'Z', TEXT.ship.endTip.up],
      ['down', [0, 0, -1], null, TEXT.ship.endTip.down],
    ]);
    // Every end has one hit size.
    for (const e of GIZMO_ENDS) expect(endHalf(e)).toEqual([GIZMO_PX.cap, GIZMO_PX.cap]);
    expect(end('starboard').colour).toBe(VIEW_COLOURS.axisX);
    expect(end('port').colour).toBe(VIEW_COLOURS.axisX);
    expect(end('fore').colour).toBe(VIEW_COLOURS.axisY);
    expect(end('up').colour).toBe(VIEW_COLOURS.axisZ);
    expect([VIEW_COLOURS.axisX, VIEW_COLOURS.axisY, VIEW_COLOURS.axisZ]).toEqual([0xe8545c, 0x7fbf3f, 0x4f8fe8]);
  });

  it('turns with the camera: from the front the fore end points at the viewer, from above up does', () => {
    const front = gizmoLayout(basisOf(namedView(start, 'front')));
    const f = front.find((p) => p.end.id === 'fore')!;
    expect(Math.hypot(f.x, f.y)).toBeLessThan(1e-9);
    expect(f.depth).toBeCloseTo(1);
    // Drawn far to near, so the nearest end is drawn last, on top.
    expect(front.at(-1)!.end.id).toBe('fore');
    // Seen from the front, starboard is on the screen's left (the viewer faces the bow) and up is up (screen y down).
    const s = front.find((p) => p.end.id === 'starboard')!;
    expect(s.x).toBeCloseTo(-GIZMO_PX.reach);
    const u = front.find((p) => p.end.id === 'up')!;
    expect(u.y).toBeCloseTo(-GIZMO_PX.reach);
    const top = gizmoLayout(basisOf(namedView(start, 'top')));
    expect(top.at(-1)!.end.id).toBe('up');
    // From above with the bow up the screen, fore is up.
    expect(top.find((p) => p.end.id === 'fore')!.y).toBeCloseTo(-GIZMO_PX.reach, 2);
  });

  it('a click on an axis end gives its named view, the nearest end when two overlap', () => {
    expect(GIZMO_ENDS.map((e) => [e.id, e.view])).toEqual([
      ['starboard', 'right'], ['port', 'left'], ['fore', 'front'], ['aft', 'back'], ['up', 'top'], ['down', 'bottom'],
    ]);
    const l = gizmoLayout(basisOf(start));
    for (const h of hitSpots(l)) {
      const hit = gizmoHit(l, [h.x, h.y]);
      // An end hidden behind a nearer one gives the nearer one, as on screen.
      const nearer = hitSpots(l).filter((q) => q.depth > h.depth && Math.hypot(q.x - h.x, q.y - h.y) <= q.r);
      expect(hit).toBe(nearer.length ? nearer.reduce((a, b) => (b.depth > a.depth ? b : a)).end : h.end);
    }
    expect(gizmoHit(l, [GIZMO_PX.reach * 3, 0])).toBeNull();
    // Each end's view looks from that side: namedView puts the eye on the end's axis.
    for (const e of GIZMO_ENDS) {
      const b = basisOf(namedView(start, e.view));
      expect(b.toward[0] * e.dir[0] + b.toward[1] * e.dir[1] + b.toward[2] * e.dir[2]).toBeCloseTo(1, 5);
    }
  });
  it("no two shown letters' caps cover each other by more than a sliver, at any heading or elevation", () => {
    // The share of the smaller pill another may cover: a sliver at the edge, never the word.
    const MARGIN = 0.1;
    const overlap = (p: { x: number; y: number; end: (typeof GIZMO_ENDS)[number] }, q: typeof p, size = GIZMO_PX): number => {
      const [pw, ph] = endHalf(p.end, size);
      const [qw, qh] = endHalf(q.end, size);
      const w = Math.min(p.x + pw, q.x + qw) - Math.max(p.x - pw, q.x - qw);
      const h = Math.min(p.y + ph, q.y + qh) - Math.max(p.y - ph, q.y - qh);
      return w > 0 && h > 0 ? (w * h) / Math.min(4 * pw * ph, 4 * qw * qh) : 0;
    };
    const bad: string[] = [];
    for (const size of [GIZMO_PX, gizmoSize(1300)]) for (let el = -85; el <= 85; el += 5) for (let yaw = 0; yaw < 360; yaw += 5) {
      const l = gizmoLayout(basisOf({ ...start, yaw: (yaw * Math.PI) / 180, pitch: (el * Math.PI) / 180 }), size);
      const shown = l.filter((p) => p.end.label && p.labelled !== false);
      for (let i = 0; i < shown.length; i++) for (let j = i + 1; j < shown.length; j++) {
        const share = overlap(shown[i]!, shown[j]!, size);
        if (share > MARGIN) bad.push(`${size.size} px ${el}° ${yaw}°: ${shown[i]!.end.id}/${shown[j]!.end.id} ${share.toFixed(2)}`);
      }
      // The reach keeps two ends on the same side (both toward the viewer, or both away) a cap's width apart or more.
      for (let i = 0; i < l.length; i++) for (let j = i + 1; j < l.length; j++) {
        const [p, q] = [l[i]!, l[j]!];
        if (p.end.dir.some((v, k) => v === -q.end.dir[k]! && v !== 0) || Math.sign(p.depth) !== Math.sign(q.depth) || !p.depth || !q.depth) continue;
        if (Math.hypot(p.x - q.x, p.y - q.y) < 2 * size.cap - 1e-9) bad.push(`${size.size} px ${el}° ${yaw}°: ${p.end.id}/${q.end.id} too close`);
      }
    }
    expect(bad.slice(0, 5)).toEqual([]);
    // At the usual three-quarter view every letter shows.
    expect(gizmoLayout(basisOf(start)).filter((p) => p.end.label && p.labelled !== false)).toHaveLength(3);
  });
});

describe('look A: arrows', () => {
  const dist = (p: readonly [number, number]): number => Math.hypot(p[0], p[1]);
  const shapesAt = (o: Orbit, px = GIZMO_PX) => gizmoShapes(gizmoLayout(basisOf(o), px), px);
  const colourOf = (id: string): number => end(id).colour;
  const lum = (c: number): number => 0.2126 * ((c >> 16) & 255) + 0.7152 * ((c >> 8) & 255) + 0.0722 * (c & 255);

  it('draws a line and an arrowhead on each plus end, a letter past it, dashed minus ends, a center dot', () => {
    const s = shapesAt(start);
    for (const id of ['starboard', 'fore', 'up'] as const) {
      expect(s.find((x) => x.kind === 'line' && x.end === id)).toMatchObject({ width: 2, dash: null });
      const head = s.find((x) => x.kind === 'arrowhead' && x.end === id);
      expect(head && head.kind === 'arrowhead' ? head.points : []).toHaveLength(3);
      expect(s.find((x) => x.kind === 'letter' && x.end === id)).toBeDefined();
    }
    for (const id of ['port', 'aft', 'down'] as const) {
      expect(s.find((x) => x.kind === 'line' && x.end === id)).toMatchObject({ width: 1, dash: [2, 2] });
      expect(s.some((x) => (x.kind === 'arrowhead' || x.kind === 'letter') && x.end === id)).toBe(false);
    }
    expect(s.filter((x) => x.kind === 'dot')).toHaveLength(1);
  });

  it("takes colors from the theme's axis colors, the letters a lighter tint of theirs", () => {
    const s = shapesAt(start);
    for (const x of s) {
      if (x.kind === 'line' || x.kind === 'arrowhead') expect(x.colour).toBe(colourOf(x.end));
      if (x.kind === 'letter') {
        expect(x.colour).not.toBe(colourOf(x.end));
        expect(lum(x.colour)).toBeGreaterThan(lum(colourOf(x.end)));
      }
    }
    const dotShape = s.find((x) => x.kind === 'dot');
    expect(dotShape && dotShape.kind === 'dot' ? dotShape.colour : null).toBe(VIEW_COLOURS.gizmoDot);
  });

  it("puts each letter just past its arrowhead's tip, inside the gizmo's square, at any heading", () => {
    for (const size of [GIZMO_PX, gizmoSize(1300)]) for (let el = -85; el <= 85; el += 17) for (let yaw = 0; yaw < 360; yaw += 15) {
      const o = { ...start, yaw: (yaw * Math.PI) / 180, pitch: (el * Math.PI) / 180 };
      const s = shapesAt(o, size);
      for (const id of ['starboard', 'fore', 'up']) {
        // A letter a nearer end covers is left out, as before.
        if (!gizmoLayout(basisOf(o), size).find((p) => p.end.id === id)!.labelled) {
          expect(s.some((x) => x.kind === 'letter' && x.end === id)).toBe(false);
          continue;
        }
        const head = s.find((x) => x.kind === 'arrowhead' && x.end === id);
        const line = s.find((x) => x.kind === 'line' && x.end === id);
        const letter = s.find((x) => x.kind === 'letter' && x.end === id);
        if (head?.kind !== 'arrowhead' || line?.kind !== 'line' || letter?.kind !== 'letter') throw new Error('shape missing');
        const tip = Math.max(...head.points.map(dist));
        expect(dist(letter.at)).toBeGreaterThanOrEqual(tip - 1e-9);
        expect(dist(line.to)).toBeLessThanOrEqual(tip + 1e-9);
        // The letter's box (one character wide, a letter high) stays within half the square.
        expect(Math.abs(letter.at[0]) + size.letter * 0.3).toBeLessThanOrEqual(size.size / 2);
        expect(Math.abs(letter.at[1]) + size.letter * 0.5).toBeLessThanOrEqual(size.size / 2);
      }
    }
    // An end lying flat on screen: the letter is past the tip along the same line.
    const side = shapesAt({ ...start, yaw: Math.PI / 2, pitch: 0 });
    const head = side.find((x) => x.kind === 'arrowhead' && x.end === 'fore');
    const letter = side.find((x) => x.kind === 'letter' && x.end === 'fore');
    if (head?.kind !== 'arrowhead' || letter?.kind !== 'letter') throw new Error('shape missing');
    expect(dist(letter.at)).toBeGreaterThan(Math.max(...head.points.map(dist)));
  });

  it('draws the nearer end on top', () => {
    const s = gizmoShapes(gizmoLayout(basisOf(namedView(start, 'front'))));
    const first = (id: string): number => s.findIndex((x) => 'end' in x && x.end === id);
    expect(first('fore')).toBeGreaterThan(first('aft'));
    expect(s.at(-1)).toMatchObject({ end: 'fore' });
  });

  it("keeps hit areas about today's size", () => {
    for (const p of gizmoLayout(basisOf(start))) expect(Math.abs(p.r - GIZMO_PX.cap)).toBeLessThanOrEqual(1);
    for (const p of gizmoLayout(basisOf(start), gizmoSize(1300))) expect(Math.abs(p.r - gizmoSize(1300).cap)).toBeLessThanOrEqual(1);
  });

  it('a point on each drawn arrowhead, letter and minus line end hits its end, head-on views included', () => {
    for (const o of [start, namedView(start, 'front'), namedView(start, 'back'), namedView(start, 'top'), namedView(start, 'right'), namedView(start, 'bottom')]) {
      const l = gizmoLayout(basisOf(o));
      for (const sh of gizmoShapes(l)) {
        if (sh.kind === 'dot') continue;
        let at: [number, number] | null = null;
        if (sh.kind === 'arrowhead') {
          // The tip's inner side and the middle of the base, as well as the center of the head.
          const [t, b1, b2] = sh.points as [[number, number], [number, number], [number, number]];
          for (const q of [[(t[0] * 2 + b1[0]) / 3, (t[1] * 2 + b1[1]) / 3], [(b1[0] + b2[0]) / 2, (b1[1] + b2[1]) / 2], [(t[0] + b1[0] + b2[0]) / 3, (t[1] + b1[1] + b2[1]) / 3]] as [number, number][]) {
            const hit = gizmoHit(l, q);
            // A nearer end's area may cover it, never an unrelated empty spot.
            expect(hit).not.toBeNull();
            if (!hitSpots(l).some((h) => h.end !== end(sh.end) && h.depth > l.find((p) => p.end.id === sh.end)!.depth && Math.hypot(h.x - q[0], h.y - q[1]) <= h.r)) expect(hit).toBe(end(sh.end));
          }
        } else if (sh.kind === 'letter') at = sh.at;
        else if (sh.kind === 'line' && sh.dash) at = sh.to;
        if (at && !hitSpots(l).some((h) => h.end.id !== sh.end && h.depth > l.find((p) => p.end.id === (sh as { end: string }).end)!.depth && Math.hypot(h.x - at![0], h.y - at![1]) <= h.r)) expect(gizmoHit(l, at)).toBe(end((sh as { end: string }).end));
      }
    }
  });

  it("an old bubble spot that is now empty hits nothing, and a head-on end's area is on its diagonal", () => {
    const front = gizmoLayout(basisOf(namedView(start, 'front')));
    // Looking at the bow: Y points at the viewer, drawn on a diagonal; X and Z keep their sides.
    const foreSpots = hitSpots(front).filter((h) => h.end.id === 'fore');
    expect(foreSpots.length).toBeGreaterThan(0);
    for (const h of foreSpots) expect([Math.sign(h.x), Math.sign(h.y)]).toEqual([1, -1]);
    // Between the arrowhead and the letter of X from the front, past the old bubble spot's inner edge, but off the drawing: the old
    // bubble center sat at the full reach; with the tip at 22/30 and the letter at 31/30 a spot 14 px off the axis is empty.
    const sb = front.find((p) => p.end.id === 'starboard')!;
    expect(gizmoHit(front, [sb.x, sb.y + 2 * GIZMO_PX.cap + 1])).toBeNull();
  });

  it('a click on the center dot picks no end in any head-on view, while the head-on arrowhead just outside it still does', () => {
    for (const v of ['front', 'back', 'right', 'left', 'top', 'bottom'] as const) {
      for (const size of [GIZMO_PX, gizmoSize(1300)]) {
        const l = gizmoLayout(basisOf(namedView(start, v)), size);
        expect(gizmoHit(l, [0, 0], size)).toBeNull();
        const dot = gizmoShapes(l, size).find((x) => x.kind === 'dot');
        if (dot?.kind !== 'dot') throw new Error('no dot');
        expect(gizmoHit(l, [dot.r * 0.9, 0], size)).toBeNull();
        // The nearer, head-on end just outside the dot still gives its end: its arrowhead tip (a plus end), or the
        // dashed stub's end (a minus end, in the opposite views).
        const near = l.at(-1)!;
        const mine = gizmoShapes(l, size).find((x) => x.kind === (near.end.positive ? 'arrowhead' : 'line') && x.end === near.end.id);
        const at = mine?.kind === 'arrowhead' ? mine.points[0]! : mine?.kind === 'line' ? mine.to : null;
        if (!at) throw new Error('no shape');
        expect(Math.hypot(...at)).toBeGreaterThan(dot.r);
        expect(gizmoHit(l, at, size)).toBe(near.end);
      }
    }
  });

  it('draws no circle and no filled disc: only lines, arrowheads, letters and the center dot', () => {
    for (const o of [start, namedView(start, 'front'), namedView(start, 'top')]) {
      const s = shapesAt(o);
      expect(s.every((x) => ['line', 'arrowhead', 'letter', 'dot'].includes(x.kind))).toBe(true);
      expect(s.filter((x) => x.kind === 'dot' && x.r > 4)).toHaveLength(0);
      expect(s.filter((x) => x.kind === 'letter' && !end(x.end).positive)).toHaveLength(0);
    }
  });
});

describe("the gizmo's own presses", () => {
  it("takes only presses on its middle or an end; its square's corners are the view's", () => {
    const l = gizmoLayout(basisOf(start));
    expect(onGizmo(l, [0, 0])).toBe(true);
    const r = GIZMO_PX.size / 2;
    expect(onGizmo(l, [r - 1, r - 1])).toBe(false);
    expect(onGizmo(l, [-(r - 1), -(r - 1)])).toBe(false);
    for (const h of hitSpots(l)) expect(onGizmo(l, [h.x, h.y])).toBe(true);
  });
});

describe('the bow marker', () => {
  it('sits on +Y, on the ground line, past the bow of what is drawn', () => {
    expect(bowMarkerAt(null)).toEqual([0, expect.any(Number), 0]);
    expect(bowMarkerAt(null)[1]).toBeGreaterThan(0);
    const p = bowMarkerAt({ min: [-5, -40, 0], max: [5, 30, 8] });
    expect(p[0]).toBe(0);
    expect(p[2]).toBe(0);
    expect(p[1]).toBeGreaterThan(30);
    // The arrow points where forward falls on screen; looking along the ship it is a dot.
    expect(bowArrowAngle([100, 100], [100, 80])).toBeCloseTo(-90);
    expect(bowArrowAngle([100, 100], [101, 100])).toBeNull();
    // A ship lying all aft of the origin still has its marker forward of it, on +Y.
    expect(bowMarkerAt({ min: [-5, -40, 0], max: [5, -20, 8] })[1]).toBeGreaterThan(0);
  });
});

describe("the ship's directions on the horizon", () => {
  const view = { w: 800, h: 500, tanHalfFov: Math.tan((50 * Math.PI) / 360) };
  const shown = (o: Orbit, v = view) => Object.fromEntries(horizonMarks(basisOf(o), v).map((m) => [m.text, [Math.round(m.x), Math.round(m.y)]]));

  it('shows the directions ahead of the camera, on the horizon, and hides the ones behind', () => {
    // From the front the camera looks aft: Aft is ahead, in the middle; Fore is behind it.
    const front = shown(namedView(start, 'front'));
    expect(Object.keys(front).sort()).toEqual([TEXT.ship.horizon.aft]);
    expect(front[TEXT.ship.horizon.aft]).toEqual([400, 250]);
    // From the right (starboard) side the camera looks to port.
    expect(Object.keys(shown(namedView(start, 'right')))).toEqual([TEXT.ship.horizon.port]);
    // Turned 20°, Aft sits at its own vanishing point (left of the middle), not pulled in to an edge; Port, 70° off to the side, is off
    // screen and hidden.
    const yaw = (20 * Math.PI) / 180;
    const turned = shown({ ...start, yaw, pitch: 0 });
    expect(Object.keys(turned)).toEqual([TEXT.ship.horizon.aft]);
    const t = view.tanHalfFov, aspect = view.w / view.h;
    expect(turned[TEXT.ship.horizon.aft]).toEqual([Math.round(400 - (Math.tan(yaw) / (t * aspect)) * 400), 250]);
    // Looking down a little, the horizon is above the view's middle.
    expect(shown({ ...start, yaw: 0, pitch: 0.3 })[TEXT.ship.horizon.aft]![1]).toBeLessThan(250);
  });

  it('never pulls a word in to the edge: a word whose spot is off screen is hidden, and every shown one is on its spot', () => {
    for (const v of [view, { ...view, w: 2200, h: 1300 }]) {
      for (let yaw = 0; yaw < 360; yaw += 5) for (const pitch of [-1.1, -0.4, 0, 0.6]) {
        const b = basisOf({ ...start, yaw: (yaw * Math.PI) / 180, pitch });
        const marks = horizonMarks(b, v);
        for (const m of marks) {
          expect(m.x, `${m.text} at ${yaw}°`).toBeGreaterThanOrEqual(0);
          expect(m.x, `${m.text} at ${yaw}°`).toBeLessThanOrEqual(v.w);
          expect(m.y, `${m.text} at ${yaw}°`).toBeGreaterThanOrEqual(0);
          expect(m.y, `${m.text} at ${yaw}°`).toBeLessThanOrEqual(v.h);
        }
      }
    }
    // Looking 40° off Aft from the front, past the view's half width (about 36.7° at 800 by 500), Aft is hidden.
    expect(shown({ ...start, yaw: (40 * Math.PI) / 180, pitch: 0 })).toEqual({});
    // Looking well down, the horizon is above the view's top edge: nothing shows.
    expect(shown({ ...start, yaw: 0, pitch: 0.6 })).toEqual({});
  });

  it('hides them all looking straight down or up, where there is no horizon', () => {
    expect(horizonMarks(basisOf(namedView(start, 'top')), view)).toEqual([]);
    expect(horizonMarks(basisOf(namedView(start, 'bottom')), view)).toEqual([]);
    expect(horizonMarks(basisOf(namedView(start, 'top')), { ...view, tanHalfFov: null })).toEqual([]);
  });
});

describe('the gizmo against the real camera', () => {
  const W = 1600, H = 900;
  /** The view's real camera for an orbit, placed as Viewport places it, and its projection to CSS pixels (y down). */
  function view(o: Orbit, ortho: boolean) {
    const cam = ortho ? new THREE.OrthographicCamera() : new THREE.PerspectiveCamera();
    applyOrbit(cam, o, W / H);
    const project = (p: api.Vec3): [number, number] => {
      const v = new THREE.Vector3(p[0], p[1], p[2]).project(cam);
      return [((v.x + 1) / 2) * W, ((1 - v.y) / 2) * H];
    };
    return { cam, project };
  }
  const angle = (x: number, y: number): number => (Math.atan2(y, x) * 180) / Math.PI;
  const apart = (a: number, b: number): number => Math.abs(((a - b + 540) % 360) - 180);

  it("each axis on the gizmo points the way the same world axis runs on screen at the view's centre, and the move handles agree", () => {
    let checked = 0;
    for (const ortho of [false, true]) {
      for (let yawDeg = -180; yawDeg < 180; yawDeg += 25) {
        for (const pitchDeg of [-70, -35, -10, 0, 15, 40, 75]) {
          const o: Orbit = { target: [12, -30, 4], distance: 80, yaw: (yawDeg * Math.PI) / 180, pitch: (pitchDeg * Math.PI) / 180, ortho };
          const { cam, project } = view(o, ortho);
          const layout = gizmoLayout(cameraBasis(cam));
          const centre = project(o.target);
          const handles = layoutHandles(o.target, project, 0.05);
          for (const p of layout.filter((q) => q.end.positive)) {
            // An axis pointing almost straight at the viewer has no direction worth comparing.
            if (Math.hypot(p.x, p.y) < GIZMO_PX.reach * 0.1) continue;
            const a = p.end.dir;
            const there = project([o.target[0] + a[0], o.target[1] + a[1], o.target[2] + a[2]]);
            expect(apart(angle(p.x, p.y), angle(there[0] - centre[0], there[1] - centre[1]))).toBeLessThan(1);
            const h = handles.ends[a.indexOf(1)]!;
            expect(apart(angle(p.x, p.y), angle(h[0] - handles.pivotPx[0], h[1] - handles.pivotPx[1]))).toBeLessThan(1);
            checked++;
          }
        }
      }
    }
    expect(checked).toBeGreaterThan(400);
  });

  it("matches core's named views: from the front, fore points at the viewer, starboard left and up up; from the right, fore points right", () => {
    const front = gizmoLayout(cameraBasis(view(namedView(start, 'front'), false).cam));
    const at = (l: typeof front, id: string) => l.find((p) => p.end.id === id)!;
    expect(at(front, 'fore').depth).toBeCloseTo(1, 6);
    expect(at(front, 'starboard').x).toBeCloseTo(-GIZMO_PX.reach, 6);
    expect(at(front, 'up').y).toBeCloseTo(-GIZMO_PX.reach, 6);
    const right = gizmoLayout(cameraBasis(view(namedView(start, 'right'), false).cam));
    expect(at(right, 'starboard').depth).toBeCloseTo(1, 6);
    expect(at(right, 'fore').x).toBeCloseTo(GIZMO_PX.reach, 6);
  });
});

describe('the sizes follow the view', () => {
  // A 1280 x 800 window leaves the 3D view about 690 px high; a maximized 2560 x 1440 one about 1300 px.
  const SMALL = 690, BIG = 1300;
  it('at a 1280 px window the gizmo is 80 px with 11 px letters, and the horizon words are 11 px', () => {
    expect(GIZMO_PX).toEqual({ reach: 30, cap: 7, size: 80, letter: 11 });
    expect(gizmoSize(SMALL)).toEqual(GIZMO_PX);
    expect(horizonTextPx(SMALL)).toBe(11);
    expect(TEXT_MIN_PX).toBe(11);
  });

  it('at a maximized 2560 px window they grow with the view, all in step', () => {
    const g = gizmoSize(BIG);
    expect(g.size).toBe(116);
    expect(g.letter).toBe(16);
    expect(g.reach).toBeCloseTo(30 * (BIG / 900), 9);
    expect(g.cap).toBeCloseTo(7 * (BIG / 900), 9);
    expect(horizonTextPx(BIG)).toBe(16);
    const l = gizmoLayout(basisOf(namedView(start, 'front')), g);
    expect(l.find((p) => p.end.id === 'up')!.y).toBeCloseTo(-g.reach, 9);
    expect(onGizmo(l, [g.size / 2 - 6, 0], g)).toBe(true);
  });

  it('never goes below 80 px or 11 px text, for a small view or one not laid out yet', () => {
    for (const h of [0, -5, NaN, Infinity, 100, 400, 899]) {
      expect(gizmoSize(h), String(h)).toEqual(GIZMO_PX);
      expect(horizonTextPx(h), String(h)).toBe(11);
    }
    for (let h = 0; h <= 3000; h += 37) {
      expect(gizmoSize(h).size).toBeGreaterThanOrEqual(80);
      expect(gizmoSize(h).letter).toBeGreaterThanOrEqual(TEXT_MIN_PX);
      expect(horizonTextPx(h)).toBeGreaterThanOrEqual(TEXT_MIN_PX);
    }
  });

  it('the horizon words are --text at full strength (4.5:1 on the view, theme.test.ts), and no gizmo or horizon text is set under 11 px', () => {
    const html = readFileSync(join(__dirname, '..', 'index.html'), 'utf8');
    const rule = (sel: string): string => html.split(`${sel} {`)[1]?.split('}')[0] ?? '';
    const words = rule('#view .horizon-marks span');
    expect(words).toMatch(/color: var\(--text\)/);
    expect(words).not.toMatch(/opacity/);
    for (const sel of ['#view .horizon-marks', '#view .horizon-marks span', '#view .axis-gizmo', '#view .axis-gizmo .lbl']) {
      expect(rule(sel), sel).not.toBe('');
      for (const [, px] of rule(sel).matchAll(/font-size: (\d+)px/g)) expect(Number(px), sel).toBeGreaterThanOrEqual(11);
    }
  });
});

// A regression guard (plan E1 Task 3, pre-flight F7): the gizmo never reads the keymap, so its drag orbits whatever the
// keymap binds, nav.orbit unbound included. With orbit unbound no mouse button orbits (mouse-map.test.ts), and this is
// what still turns the view.
describe('the axis gizmo with the keymap rebound', () => {
  /** Just enough of an element for the gizmo: events, attributes, a box at the page's top left. */
  class FakeElement extends EventTarget {
    className = '';
    title = '';
    textContent = '';
    readonly style: Record<string, string> = {};
    readonly dataset: Record<string, string> = {};
    readonly classList = { toggle: () => true, remove: () => undefined };
    private captured = new Set<number>();
    setAttribute(): void {}
    append(): void {}
    replaceChildren(): void {}
    getBoundingClientRect() {
      return { left: 0, top: 0 };
    }
    setPointerCapture(id: number): void {
      this.captured.add(id);
    }
    hasPointerCapture(id: number): boolean {
      return this.captured.has(id);
    }
    releasePointerCapture(id: number): void {
      this.captured.delete(id);
    }
  }
  const pointer = (type: string, f: { button?: number; buttons?: number; x: number; y: number }) =>
    Object.assign(new Event(type, { cancelable: true }), { pointerId: 1, button: f.button ?? 0, buttons: f.buttons ?? 0, clientX: f.x, clientY: f.y });

  it("the gizmo's drag orbits whatever the keymap binds, nav.orbit unbound included", () => {
    vi.stubGlobal('document', { createElement: () => new FakeElement(), createElementNS: () => new FakeElement() });
    try {
      // The live keymap the view would hold: orbit unbound, so no button orbits the view itself.
      const live = effectiveKeymap([{ action: 'nav.orbit', context: 'window', chords: [] }]);
      expect([0, 1, 2, 3, 4].map((b) => pressRoles({ button: b, shift: false, ctrl: false, alt: false }, ['object', 'window'], live, false).drag)).not.toContain('orbit');
      const turned: [number, number][] = [];
      let ended = 0;
      const g = new AxisGizmo(() => undefined, { orbit: (dx, dy) => turned.push([dx, dy]), orbitEnd: () => ended++, wheel: () => undefined });
      g.update(basisOf(start), 800);
      const el = g.element as unknown as FakeElement;
      const mid = GIZMO_PX.size / 2;
      el.dispatchEvent(pointer('pointerdown', { x: mid, y: mid }));
      el.dispatchEvent(pointer('pointermove', { buttons: 1, x: mid + 10, y: mid }));
      el.dispatchEvent(pointer('pointermove', { buttons: 1, x: mid + 15, y: mid + 2 }));
      el.dispatchEvent(pointer('pointerup', { x: mid + 15, y: mid + 2 }));
      expect(turned).toEqual([[10, 0], [5, 2]]);
      expect(ended).toBe(1);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
