// SPDX-License-Identifier: MIT
// The hull tools' plane gizmo without the page (renderer/view/plane-gizmo.ts): the plane through a line drawn on the
// view, Ctrl's snap onto a face or a picture, what a press on the gizmo takes, and a drag of its square, arrow and ring
// worked out through the transform session (Shift's fine steps, Ctrl's 15° turns).
import { afterEach, describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { PlaneDrag, PlaneGizmo, planeFromLine, snapPlane, type Plane } from '../src/renderer/view/plane-gizmo';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { effectiveKeymap, KEYMAP } from '../src/shared/keys';

type Px = readonly [number, number];

/** Looking straight down (an orthographic top view): x right, y up the screen, 10 px a foot, the origin at (200, 200). */
const topDown = {
  project: (p: api.Vec3): [number, number] => [200 + 10 * p[0], 200 - 10 * p[1]],
  ray: (px: Px): THREE.Ray => new THREE.Ray(new THREE.Vector3((px[0] - 200) / 10, (200 - px[1]) / 10, 100), new THREE.Vector3(0, 0, -1)),
  basis: () => ({ right: [1, 0, 0] as api.Vec3, up: [0, 1, 0] as api.Vec3, toward: [0, 0, 1] as api.Vec3 }),
  feetPerPixelAt: () => 0.1,
};
/** A perspective view from (0, 0, 20) looking down -z: 100 px a foot at the origin's depth, the origin at (200, 200). */
const eye = new THREE.Vector3(0, 0, 20);
const perspective = {
  project: (p: api.Vec3): [number, number] => [200 + (100 * p[0]) / (20 - p[2]), 200 - (100 * p[1]) / (20 - p[2])],
  ray: (px: Px): THREE.Ray => new THREE.Ray(eye.clone(), new THREE.Vector3((px[0] - 200) / 100, (200 - px[1]) / 100, -1).normalize()),
  basis: () => ({ right: [1, 0, 0] as api.Vec3, up: [0, 1, 0] as api.Vec3, toward: [0, 0, 1] as api.Vec3 }),
  feetPerPixelAt: (p: api.Vec3) => (20 - p[2]) / 100,
};
const close = (a: readonly number[], b: readonly number[], digits = 9): void => a.forEach((x, i) => expect(x).toBeCloseTo(b[i]!, digits));

describe('the plane gizmo', () => {
  it('planeFromLine is the plane through the drawn line and the view direction', () => {
    const p = planeFromLine([0, 0], [100, 0], topDown);
    // The line runs along world x at y = 20 ft; the plane holds it and the view direction (z), so its normal is ±y.
    expect(Math.abs(p.normal[1])).toBeCloseTo(1, 9);
    close([p.normal[0], p.normal[2]], [0, 0]);
    // Its point is on the line as drawn: on screen it falls on the line, between the two ends.
    const s = topDown.project(p.point);
    expect(s[1]).toBeCloseTo(0, 9);
    expect(s[0]).toBeGreaterThanOrEqual(0);
    expect(s[0]).toBeLessThanOrEqual(100);
    // In perspective, two rays from one eye: the plane holds the eye and both rays.
    const eye = new THREE.Vector3(0, -10, 0);
    const persp = { ray: (px: Px) => new THREE.Ray(eye.clone(), new THREE.Vector3(px[0] / 100, 1, -px[1] / 100).normalize()) };
    const q = planeFromLine([-50, 20], [50, 20], persp);
    const n = new THREE.Vector3(...q.normal);
    for (const px of [[-50, 20], [50, 20]] as const) expect(n.dot(persp.ray(px).direction)).toBeCloseTo(0, 9);
    expect(n.dot(eye.clone().sub(new THREE.Vector3(...q.point)))).toBeCloseTo(0, 9);
  });

  it("snapPlane takes the face's point and normal, or the picture's", () => {
    const p = { point: [3, 3, 3] as api.Vec3, normal: [1, 0, 0] as api.Vec3 };
    expect(snapPlane(p, { face: { point: [0, 0, 5], normal: [0, 0, 1] } })).toEqual({ point: [0, 0, 5], normal: [0, 0, 1] });
    const { u, v } = api.referenceFrame('front'); // a picture facing +y
    const picture: api.ReferencePlane = { id: 'ref-1', file: 'a.png', view: 'front', origin: [0, 2, 0], u, v, widthFt: 10, heightFt: 5, opacity: 0.5, locked: false, shown: true };
    expect(snapPlane(p, { reference: picture })).toEqual({ point: [0, 2, 0], normal: [0, 1, 0] });
    expect(snapPlane(p, {})).toEqual(p);
  });

  it('a press takes the arrow, a ring or the square; an arrow seen end-on is not offered', () => {
    const g = new PlaneGizmo(topDown);
    expect(g.hit([230, 200])).toBeNull(); // nothing shown
    // Normal x, seen from above: the arrow runs right 60 px, the ring that turns it about the ship's height is a 40 px
    // circle, the one that tilts it a line, which the arrow covers on its side, and the square is edge-on.
    g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10 }, 'plane');
    expect(g.hit([230, 202])).toBe('along');
    expect(g.hit([200 - 28.3, 200 - 28.3])).toBe('swing');
    expect(g.hit([180, 201])).toBe('tilt');
    expect(g.hit([320, 320])).toBeNull();
    // Normal z: the square faces the view and the arrow points at it, so the square's outline and center take the press;
    // the two rings are lines through the middle, one each way.
    g.show({ point: [0, 0, 0], normal: [0, 0, 1], size: 10 }, 'plane');
    expect(g.hit([250, 230])).toBe('move');
    expect(g.hit([200, 200])).toBe('move');
    expect(g.hit([220, 215])).toBeNull();
    expect(g.hit([260, 200])).toBeNull();
    expect(g.hit([230, 200])).toBe('swing');
    expect(g.hit([200, 170])).toBe('tilt');
    // An axis has no square and no arrow to move along: its line moves it, its ring turns it.
    g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10 }, 'axis');
    expect(g.hit([230, 201])).toBe('move');
    expect(g.hit([200 - 28.3, 200 - 28.3])).toBe('turn');
    g.show(null, 'plane');
    expect(g.hit([230, 230])).toBeNull();
    g.dispose();
  });

  it("the arrow's base takes 'along', the center handle 'move', and the square's band away from the arrow 'move'", () => {
    const g = new PlaneGizmo(topDown);
    // Normal x seen from above: the arrow runs right from the center. Normal z: a facing square with the arrow end-on.
    g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10 }, 'plane');
    expect(g.hit([200, 200])).toBe('move');
    expect(g.hit([204, 200])).toBe('move');
    for (const x of [206, 208, 210]) expect(g.hit([x, 200]), String(x)).toBe('along');
    // Square z with a long arrow: tilt the normal toward +x 45° so the arrow is 42 px on screen and the band is far off.
    const s = Math.SQRT1_2;
    g.show({ point: [0, 0, 0], normal: [s, 0, s], size: 30 }, 'plane');
    expect(g.hit([208, 200])).toBe('along');
    expect(g.hit([200, 200])).toBe('move');
    // The band of a square whose edge crosses the arrow's line, away from the arrow itself.
    g.show({ point: [0, 0, 0], normal: [0, 0, 1], size: 30 }, 'plane');
    expect(g.hit([350, 250])).toBe('move');
    g.dispose();
  });

  it('the square is grabbed by its outline and its center handle; a press inside it falls through to the view', () => {
    const g = new PlaneGizmo(topDown);
    // A large square facing the view, as Slice's covers the hull: 30 ft across, its edges 150 px from the center.
    g.show({ point: [0, 0, 0], normal: [0, 0, 1], size: 30 }, 'plane');
    expect(g.hit([260, 250])).toBeNull(); // inside, away from the center handle and the ring
    expect(g.hit([140, 180])).toBeNull();
    expect(g.hit([350, 250])).toBe('move'); // on the right edge
    expect(g.hit([347, 250])).toBe('move'); // within the band
    expect(g.hit([354, 250])).toBe('move');
    expect(g.hit([340, 250])).toBeNull(); // inside the band's inner edge
    expect(g.hit([250, 50])).toBe('move'); // on the top edge
    expect(g.hit([203, 196])).toBe('move'); // the center handle
    g.dispose();
  });

  it('the arrow moves the plane along its normal, Shift in fine steps; the square moves it in its plane', () => {
    const along = new PlaneDrag({ kind: 'along', start: { point: [0, 0, 0], normal: [1, 0, 0] }, press: [230, 200], view: topDown, units: 'ft', snapFt: 1 });
    close(along.pointer([250, 200], { ctrl: false, shift: false }).point, [2, 0, 0]);
    close(along.pointer([250, 260], { ctrl: false, shift: false }).point, [2, 0, 0]); // across the arrow: no move
    along.pointer([250, 200], { ctrl: false, shift: true });
    close(along.pointer([350, 200], { ctrl: false, shift: true }).point, [3, 0, 0]);
    // Ctrl with nothing under the pointer: whole feet.
    close(along.pointer([354, 200], { ctrl: true, shift: false }).point, [3, 0, 0]);

    const move = new PlaneDrag({ kind: 'move', start: { point: [0, 0, 0], normal: [0, 0, 1] }, press: [210, 210], view: topDown, units: 'ft', snapFt: 1 });
    const m = move.pointer([230, 190], { ctrl: false, shift: false });
    close(m.point, [2, 2, 0]);
    expect(m.normal).toEqual([0, 0, 1]);
    // A tilted plane: the point stays in it, where the line of sight through the pointer meets it.
    const s = Math.SQRT1_2;
    const tilt = new PlaneDrag({ kind: 'move', start: { point: [0, 0, 0], normal: [0, s, s] }, press: [200, 200], view: topDown, units: 'ft', snapFt: 1 });
    const t = tilt.pointer([200, 180], { ctrl: false, shift: false }).point;
    close(t, [0, 2, -2]);
  });

  it('Ctrl steps by the snap setting, not the unit', () => {
    const drag = new PlaneDrag({ kind: 'move', start: { point: [0, 0, 0], normal: [0, 0, 1] }, press: [210, 210], view: topDown, units: 'ft', snapFt: 0.25 });
    close(drag.pointer([234, 184], { ctrl: true, shift: false }).point, [2.5, 2.5, 0]); // 2.4 and 2.6 ft
  });

  it('Ctrl with nothing under the pointer steps the square in whole steps, as the arrow', () => {
    const move = (units: 'ft' | 'm'): PlaneDrag => new PlaneDrag({ kind: 'move', start: { point: [0, 0, 0], normal: [0, 0, 1] }, press: [210, 210], view: topDown, units, snapFt: units === 'm' ? 0.5 * FEET_PER_METER : 1 });
    // 2.4 ft right and 2.6 ft up: whole feet.
    close(move('ft').pointer([234, 184], { ctrl: true, shift: false }).point, [2, 3, 0]);
    close(move('ft').pointer([234, 184], { ctrl: false, shift: false }).point, [2.4, 2.6, 0]);
    // In metres, half metres.
    const half = 0.5 / 0.3048;
    close(move('m').pointer([234, 184], { ctrl: true, shift: false }).point, [half, 2 * half, 0]);
    // A face under the pointer: Ctrl snaps onto it instead.
    const face = { point: [1, 2, 3] as api.Vec3, normal: [0, 1, 0] as api.Vec3 };
    expect(move('ft').pointer([234, 184], { ctrl: true, shift: false }, { face })).toEqual(face);
  });

  it("the square's slide keeps the grabbed point under the pointer in a perspective view", () => {
    const s = Math.SQRT1_2;
    const start = { point: [0, 0, 0] as api.Vec3, normal: [0, s, s] as api.Vec3 };
    const n = new THREE.Vector3(...start.normal);
    const onPlane = (px: Px): THREE.Vector3 => perspective.ray(px).intersectPlane(new THREE.Plane().setFromNormalAndCoplanarPoint(n, new THREE.Vector3()), new THREE.Vector3())!;
    for (const press of [[200, 200], [230, 215]] as const) {
      const drag = new PlaneDrag({ kind: 'move', start, press, view: perspective, units: 'ft', snapFt: 1 });
      const grabbed = onPlane(press);
      for (const px of [[200, 150], [260, 140], [120, 260]] as const) {
        const q = drag.pointer(px, { ctrl: false, shift: false });
        // The plane's point moved by as much as the grabbed point, which is where the pointer's ray meets the plane.
        const at = grabbed.clone().add(new THREE.Vector3(...q.point));
        close(perspective.project([at.x, at.y, at.z]), px, 6);
        expect(new THREE.Vector3(...q.point).dot(n)).toBeCloseTo(0, 9);
        close(q.normal, start.normal);
      }
    }
  });

  it('an axis facing the view keeps its ring as a circle on screen, and dragging it tilts the axis toward the drag', () => {
    const g = new PlaneGizmo(topDown);
    // Facing the view, and 10° off it: the ring is a 40 px circle about the point, so it can be grabbed.
    const ten = (10 * Math.PI) / 180;
    for (const normal of [[0, 0, 1], [Math.sin(ten), 0, Math.cos(ten)], [0, 0, -1]] as api.Vec3[]) {
      g.show({ point: [0, 0, 0], normal, size: 10 }, 'axis');
      expect(g.hit([240, 200])).toBe('turn');
      expect(g.hit([200, 160])).toBe('turn');
      expect(g.hit([200 - 28.3, 200 + 28.3])).toBe('turn');
    }
    g.dispose();
    // From the ring's right edge 20 px further right, half the ring's 40 px: the normal tips half a radian toward +x.
    const tilt = (): PlaneDrag => new PlaneDrag({ kind: 'turn', start: { point: [0, 0, 0], normal: [0, 0, 1] }, press: [240, 200], view: topDown, units: 'ft', snapFt: 1 });
    const q = tilt().pointer([260, 200], { ctrl: false, shift: false });
    close(q.normal, [Math.sin(0.5), 0, Math.cos(0.5)]);
    expect(q.point).toEqual([0, 0, 0]);
    // Upward, toward +y; Ctrl in 15° steps (28.6° → 30°).
    close(tilt().pointer([240, 180], { ctrl: false, shift: false }).normal, [0, Math.sin(0.5), Math.cos(0.5)]);
    close(tilt().pointer([260, 200], { ctrl: true, shift: false }).normal, [0.5, 0, Math.sqrt(3) / 2]);
  });

  it('a tilt toward a side takes that side toward the viewer, whichever way the normal points', () => {
    const tilt = (normal: api.Vec3): PlaneDrag => new PlaneDrag({ kind: 'turn', start: { point: [0, 0, 0], normal }, press: [240, 200], view: topDown, units: 'ft', snapFt: 1 });
    // A normal pointing away: the side facing the viewer is -n, and it tips toward +x with the pointer, so n tips toward -x.
    close(tilt([0, 0, -1]).pointer([260, 200], { ctrl: false, shift: false }).normal, [-Math.sin(0.5), 0, -Math.cos(0.5)]);
    close(tilt([0, 0, -1]).pointer([240, 180], { ctrl: false, shift: false }).normal, [0, -Math.sin(0.5), -Math.cos(0.5)]);
    close(tilt([0, 0, 1]).pointer([260, 200], { ctrl: false, shift: false }).normal, [Math.sin(0.5), 0, Math.cos(0.5)]);
  });

  describe('a drag in the live view', () => {
    afterEach(() => vi.unstubAllGlobals());
    /** An event as the window would get it, with the fields the drag reads. */
    const event = <T extends object>(type: string, fields: T): Event & T => Object.assign(new Event(type, { cancelable: true }), fields);

    it('swallows keys but Esc, Ctrl and Shift while it runs, so G, X or Delete do nothing; Esc puts the plane back', () => {
      vi.stubGlobal('window', new EventTarget());
      const g = new PlaneGizmo(topDown, { at: (e) => (e as unknown as { px: Px }).px, units: () => 'ft', snapFt: () => 1, invalidate: () => {}, snapAt: () => null, keymap: () => KEYMAP });
      const told: { p: Plane; dragging: boolean }[] = [];
      g.use((p) => told.push({ p, dragging: g.dragging }));
      g.show({ point: [0, 0, 0], normal: [0, 0, 1], size: 10 }, 'plane');
      expect(g.press([200, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [220, 200] as Px, buttons: 1 }));
      expect(told.at(-1)).toEqual({ p: { point: [2, 0, 0], normal: [0, 0, 1] }, dragging: true });
      for (const code of ['KeyG', 'KeyX', 'Delete', 'Tab']) {
        const k = event('keydown', { code });
        window.dispatchEvent(k);
        expect(k.defaultPrevented, code).toBe(true);
      }
      for (const code of ['ControlLeft', 'ShiftRight', 'MetaLeft']) {
        const k = event('keydown', { code });
        window.dispatchEvent(k);
        expect(k.defaultPrevented, code).toBe(false);
      }
      expect(g.dragging).toBe(true);
      const esc = event('keydown', { code: 'Escape' });
      window.dispatchEvent(esc);
      expect(esc.defaultPrevented).toBe(true);
      expect(g.dragging).toBe(false);
      expect(told.at(-1)).toEqual({ p: { point: [0, 0, 0], normal: [0, 0, 1] }, dragging: false });
      // Over: keys go to the app again.
      const after = event('keydown', { code: 'KeyG' });
      window.dispatchEvent(after);
      expect(after.defaultPrevented).toBe(false);
      g.dispose();
    });

    it('cancels through transform.cancel: rebound to Q, Q (with Ctrl held too) puts the plane back and Esc is swallowed', () => {
      vi.stubGlobal('window', new EventTarget());
      const km = effectiveKeymap([{ action: 'transform.cancel', context: 'transform', chords: [{ code: 'KeyQ' }] }]);
      const g = new PlaneGizmo(topDown, { at: (e) => (e as unknown as { px: Px }).px, units: () => 'ft', snapFt: () => 1, invalidate: () => {}, snapAt: () => null, keymap: () => km });
      g.use(() => {});
      g.show({ point: [0, 0, 0], normal: [0, 0, 1], size: 10 }, 'plane');
      expect(g.press([200, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [220, 200] as Px, buttons: 1 }));
      const esc = event('keydown', { code: 'Escape' });
      window.dispatchEvent(esc);
      expect(esc.defaultPrevented).toBe(true);
      expect(g.dragging).toBe(true);
      window.dispatchEvent(event('keydown', { code: 'KeyQ', ctrlKey: true }));
      expect(g.dragging).toBe(false);
      g.dispose();
    });

    it('follows the select button: on the right button a right drag moves the plane and its release keeps it; a left press calls it off (review I2)', () => {
      vi.stubGlobal('window', new EventTarget());
      const km = effectiveKeymap([{ action: 'select.click', context: 'window', chords: [{ code: 'Mouse2', gesture: 'click' }] }]);
      const g = new PlaneGizmo(topDown, { at: (e) => (e as unknown as { px: Px }).px, units: () => 'ft', snapFt: () => 1, invalidate: () => {}, snapAt: () => null, keymap: () => km });
      const told: Plane[] = [];
      g.use((p) => told.push(p));
      g.show({ point: [0, 0, 0], normal: [0, 0, 1], size: 10 }, 'plane');
      expect(g.press([200, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [220, 200] as Px, buttons: 2 }));
      expect(g.dragging).toBe(true);
      expect(told.at(-1)).toEqual({ point: [2, 0, 0], normal: [0, 0, 1] });
      window.dispatchEvent(event('pointerup', { px: [220, 200] as Px, button: 2 }));
      expect(g.dragging).toBe(false);
      expect(told.at(-1)).toEqual({ point: [2, 0, 0], normal: [0, 0, 1] }); // kept
      // A second drag: the left button pressed while the right is held puts the plane back.
      g.show({ point: [2, 0, 0], normal: [0, 0, 1], size: 10 }, 'plane');
      expect(g.press([220, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [240, 200] as Px, buttons: 2 }));
      window.dispatchEvent(event('pointerdown', { px: [240, 200] as Px, button: 0 }));
      expect(g.dragging).toBe(false);
      expect(told.at(-1)).toEqual({ point: [2, 0, 0], normal: [0, 0, 1] });
      g.dispose();
    });

    it("keeps the ring's form from the press for the whole tilt", () => {
      vi.stubGlobal('window', new EventTarget());
      const g = new PlaneGizmo(topDown, { at: (e) => (e as unknown as { px: Px }).px, units: () => 'ft', snapFt: () => 1, invalidate: () => {}, snapAt: () => null, keymap: () => KEYMAP });
      g.use(() => {});
      g.show({ point: [0, 0, 0], normal: [0, 0, 1], size: 10 }, 'axis');
      expect(g.press([240, 200])).toBe(true);
      // 24 px of travel on a 40 px ring: 0.6 rad (34°), well past the 15° where the ring would turn into the 3D one.
      window.dispatchEvent(event('pointermove', { px: [264, 200] as Px, buttons: 1 }));
      expect(g.hit([200 + 34.64, 200 - 20])).toBe('turn'); // on the circle, not on the squashed 3D ring
      window.dispatchEvent(event('pointerup', { button: 0 }));
      g.dispose();
    });
  });

  it("an axis's from and to marks take a press before its line; the arrow form has an arrow and a center, no ring", () => {
    const g = new PlaneGizmo(topDown);
    // Along x through the origin, from -3 ft to 4 ft: the marks at 170 and 240 px
    g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10, marks: [-3, 4] }, 'axis');
    expect(g.hit([170, 201])).toBe('from');
    expect(g.hit([241, 200])).toBe('to');
    expect(g.hit([215, 201])).toBe('move');
    // The arrow alone: where an array's next copy goes, moved along the step or slid square to it
    g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10 }, 'arrow');
    expect(g.hit([230, 201])).toBe('along');
    expect(g.hit([200, 200])).toBe('move');
    expect(g.hit([200 - 28.3, 200 - 28.3])).toBeNull();
    g.dispose();
  });

  describe('a mark dragged in the live view', () => {
    afterEach(() => vi.unstubAllGlobals());
    const event = <T extends object>(type: string, fields: T): Event & T => Object.assign(new Event(type, { cancelable: true }), fields);

    it('moves along the axis as drawn, the axis itself staying; Esc puts the marks back', () => {
      vi.stubGlobal('window', new EventTarget());
      const g = new PlaneGizmo(topDown, { at: (e) => (e as unknown as { px: Px }).px, units: () => 'ft', snapFt: () => 1, invalidate: () => {}, snapAt: () => null, keymap: () => KEYMAP });
      const told: { p: Plane; marks: readonly number[] | undefined }[] = [];
      g.use((p, marks) => told.push({ p, marks }));
      g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10, marks: [-3, 4] }, 'axis');
      expect(g.press([240, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [260, 205] as Px, buttons: 1 }));
      expect(told.at(-1)!.p).toEqual({ point: [0, 0, 0], normal: [1, 0, 0] });
      close(told.at(-1)!.marks!, [-3, 6]);
      // The mark is drawn where it went: a press there takes it again after the drag
      window.dispatchEvent(event('keydown', { code: 'Escape' }));
      close(told.at(-1)!.marks!, [-3, 4]);
      expect(g.press([170, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [150, 200] as Px, buttons: 1 }));
      close(told.at(-1)!.marks!, [-5, 4]);
      window.dispatchEvent(event('pointerup', { button: 0 }));
      expect(g.hit([150, 200])).toBe('from');
      g.dispose();
    });
  });

  describe('a mark dragged over the other', () => {
    afterEach(() => vi.unstubAllGlobals());
    const event = <T extends object>(type: string, fields: T): Event & T => Object.assign(new Event(type, { cancelable: true }), fields);
    it('stops a small gap short of it; From stays below To', () => {
      vi.stubGlobal('window', new EventTarget());
      const g = new PlaneGizmo(topDown, { at: (e) => (e as unknown as { px: Px }).px, units: () => 'ft', snapFt: () => 1, invalidate: () => {}, snapAt: () => null, keymap: () => KEYMAP });
      const told: (readonly number[] | undefined)[] = [];
      g.use((_p, marks) => told.push(marks));
      g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10, marks: [-3, 4] }, 'axis');
      expect(g.press([240, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [100, 200] as Px, buttons: 1 }));
      const to = told.at(-1)!;
      expect(to[0]).toBeCloseTo(-3, 6);
      expect(to[1]).toBeGreaterThan(-3);
      expect(to[1]).toBeLessThan(-2.9);
      window.dispatchEvent(event('pointerup', { button: 0 }));
      g.show({ point: [0, 0, 0], normal: [1, 0, 0], size: 10, marks: [-3, 4] }, 'axis');
      expect(g.press([170, 200])).toBe(true);
      window.dispatchEvent(event('pointermove', { px: [400, 200] as Px, buttons: 1 }));
      const from = told.at(-1)!;
      expect(from[1]).toBeCloseTo(4, 6);
      expect(from[0]).toBeLessThan(4);
      expect(from[0]).toBeGreaterThan(3.9);
      window.dispatchEvent(event('pointerup', { button: 0 }));
      g.dispose();
    });
  });

  it('the ring turns the normal with the pointer, Ctrl in 15° steps, and Ctrl over a face snaps onto it', () => {
    const turn = (): PlaneDrag => new PlaneDrag({ kind: 'turn', start: { point: [0, 0, 0], normal: [1, 0, 0] }, press: [240, 200], view: topDown, units: 'ft', snapFt: 1 });
    // A quarter turn anticlockwise on screen, about z (the in-plane axis nearest the line of sight): x turns to y.
    const a = turn();
    a.pointer([240 - 40 * (1 - Math.SQRT1_2), 200 - 40 * Math.SQRT1_2], { ctrl: false, shift: false });
    const q = a.pointer([200, 160], { ctrl: false, shift: false });
    close(q.normal, [0, 1, 0]);
    expect(q.point).toEqual([0, 0, 0]);
    const b = turn();
    const deg = (20 * Math.PI) / 180;
    const r = b.pointer([200 + 40 * Math.cos(deg), 200 - 40 * Math.sin(deg)], { ctrl: true, shift: false });
    close(r.normal, [Math.cos(Math.PI / 12), Math.sin(Math.PI / 12), 0]);
    const face = { point: [1, 2, 3] as api.Vec3, normal: [0, 0, 1] as api.Vec3 };
    expect(turn().pointer([210, 190], { ctrl: true, shift: false }, { face })).toEqual(face);
    // Cancelled: the plane it started from.
    expect(turn().start).toEqual({ point: [0, 0, 0], normal: [1, 0, 0] });
  });
});
