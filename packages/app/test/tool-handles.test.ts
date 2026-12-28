// SPDX-License-Identifier: MIT
// The handles of the tools in the view, one set at a time (renderer/view/pull-arrow.ts, drag-number.ts, plane-gizmo.ts, model/tool-drag.ts, knife-tool.ts): what shows,
// where a drag on it goes, and that letting go is the step. Right answers are the geometry's: a face pulled 2 ft stands 2 ft farther out. The panel runs over the core in
// the worker loop (helpers/tool-rig.ts).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import type { KnifeShown } from '@drydock-soh/core-rs';
import { alongEdge, hullTool, ValueDrag, type ToolView } from '../src/renderer/model/hull-tools';
import { crossing, guided, type KnifeFace } from '../src/renderer/model/knife-guides';
import { knifePointer, type KnifeHost } from '../src/renderer/model/knife-tool';
import { asideOf, planeStraight, planeValue, planeWith, wayLit } from '../src/renderer/model/slice-rows';
import { cornerMove, ToolDrag } from '../src/renderer/model/tool-drag';
import { DragNumber } from '../src/renderer/view/drag-number';
import { pickNormal } from '../src/renderer/view/orientation';
import { normalOf, settledAngle, setStraight, turnOf, wayKept } from '../src/renderer/view/plane-angles';
import { PlaneDrag, planeDrawn, straightLine } from '../src/renderer/view/plane-gizmo';
import { actingTool, handlePlace, pressAction } from '../src/renderer/view/press';
import { drawnLine, frameOf, pullLine } from '../src/renderer/view/pull-arrow';
import { placesIn } from '../src/renderer/units';
import { TEXT } from '../src/shared/text';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';
import { facesToward, looks, toolRig, windowEvent, type ToolRig } from './helpers/tool-rig';

type Px = readonly [number, number];
type V = api.Vec3;
const still = { ctrl: false, shift: false };
const ctrl = { ctrl: true, shift: false };
const close = (a: readonly number[], b: readonly number[], digits = 6): void => a.forEach((x, i) => expect(x).toBeCloseTo(b[i]!, digits));

let dom: ReturnType<typeof installFakeDom>;
beforeEach(() => {
  dom = installFakeDom();
});
afterEach(() => {
  vi.unstubAllGlobals();
  dom.restore();
});

describe('one set of handles at a time', () => {
  it('no arrows of Move while a tool is open', async () => {
    const r = await toolRig();
    const place = () => handlePlace({ tool: 'move', handlesOff: r.off.size > 0, off: false, session: null, drag: null, edit: { pivot: () => [0, 0, 0] }, object: () => null });
    r.pick([1, 0, 0]);
    expect(place()).not.toBeNull();
    // The arrow out of the picked faces stands beside them: from the middle of the face at x = 5, to the right.
    expect(r.pull.takes([250 + 60, 200])).toBe(true);
    r.open('slicePart');
    expect([...r.off]).toEqual(['tool']);
    expect(place()).toBeNull();
    expect(r.pull.hit([250 + 60, 200])).toBe(false);
    // Closed, both are back.
    r.close();
    expect(place()).not.toBeNull();
    expect(r.pull.takes([250 + 60, 200])).toBe(true);
    r.dispose();
  });

  it('a press where they were does not move the part', async () => {
    const r = await toolRig();
    r.open('slicePart');
    const off = r.off.size > 0;
    // The tool acts as Select, and a drag on the picked part is a box and no move: nothing but the plane's own handles takes hold.
    const target = { part: r.part, picked: true };
    expect(pressAction({ tool: actingTool('move' as const, off), target, shift: false, ctrl: false, boxArmed: false, still: off })).toBe('box');
    r.close();
    expect(pressAction({ tool: actingTool('move' as const, r.off.size > 0), target, shift: false, ctrl: false, boxArmed: false, still: r.off.size > 0 })).toBe('tweak');
    r.dispose();
  });
});

describe('the picked rows', () => {
  it('another face clicked with the tool just opened: its Faces row takes that one', async () => {
    const r = await toolRig();
    r.sel.setMany([...facesToward(r.sel, [1, 0, 0]), ...facesToward(r.sel, [0, 1, 0])], 'replace');
    r.open('pushPull');
    const words = (): string => r.rows.querySelector('.prop[data-path="region"]')!.querySelector('.words')!.text();
    expect(words()).toBe(TEXT.toolPanel.picked(2, 'face'));
    r.pick([1, 0, 0]);
    expect(words()).toBe(TEXT.toolPanel.picked(1, 'face'));
    r.dispose();
  });
});

describe('the pull arrow', () => {
  it('the pull arrow goes along the normal, whichever way the view looks', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    const line = pullLine({ topology: r.sel.topology, mode: 'faces', picked: r.sel.picked, active: null })!;
    close(line.at, [5, 0, 0]);
    close(line.along, [1, 0, 0]);
    // From above, from the front, from the other side of the ship, from below and at a slant.
    for (const toward of [[0, 0, 1], [0, 1, 0], [0, -1, 0], [0, 0, -1], [0.5, 1, 0.6], [-0.7, -1, 0.4]] as V[]) {
      const view = looks(toward);
      const d = drawnLine(line, 0, view, true);
      expect(d.up, String(toward)).toBe(false);
      const drag = new ValueDrag({ kind: 'along', start: 0, press: d.px, frame: frameOf(d, view), snapFt: 1 });
      // The pointer taken to where the face stands 3 ft farther out: 3 ft.
      expect(drag.move(view.project([8, 0, 0]), still), String(toward)).toBeCloseTo(3, 6);
      expect(drag.move(view.project([4, 0, 0]), still), String(toward)).toBeCloseTo(-1, 6);
    }
    // Pointing at the eye, or away from it, it stands upright and up is out.
    for (const toward of [[1, 0, 0], [-1, 0, 0], [1, 0.1, 0]] as V[]) {
      const view = looks(toward);
      const d = drawnLine(line, 0, view, true);
      expect([d.up, d.way], String(toward)).toEqual([true, [0, -1]]);
      const drag = new ValueDrag({ kind: 'along', start: 0, press: d.px, frame: frameOf(d, view), snapFt: 1 });
      expect(drag.move([d.px[0] + 40, d.px[1] - 20], still), String(toward)).toBeCloseTo(2, 6);
    }
    r.dispose();
  });

  it('the arrow points out of every side of a box, the way a drag beside it goes too', async () => {
    const r = await toolRig();
    for (const way of [[1, 0, 0], [-1, 0, 0], [0, 1, 0], [0, -1, 0], [0, 0, 1], [0, 0, -1]] as V[]) {
      r.pick(way);
      close(pullLine({ topology: r.sel.topology, mode: 'faces', picked: r.sel.picked, active: null })!.along, way);
      // Edit mode's own frame for a drag goes by this one: neither turns it round.
      close(pickNormal(r.sel.topology, 'faces', r.sel.picked)!, way);
    }
    r.dispose();
  });

  it('letting go is the step, and the panel changes that step', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    expect(r.pull.press([310, 200])).toBe(true);
    // A click's few pixels open nothing yet.
    r.move([312, 200]);
    expect(r.panel).toBeNull();
    r.move([330, 200]);
    expect(r.number()).toBe('2.000 ft');
    await r.settle();
    // The part as letting go would leave it, and no step.
    expect(r.drawn.at(-1)?.ok).toBe(true);
    expect(r.extent().max[0]).toBeCloseTo(5, 6);
    await r.release();
    expect(r.host.undoLabel).toBe(TEXT.hullTools.pushPull);
    expect(r.extent().max[0]).toBeCloseTo(7, 6);
    expect(r.number()).toBeNull();
    // The view has its own handles again, and the arrow stands on the pulled face.
    expect(r.off.size).toBe(0);
    close(pullLine({ topology: r.sel.topology, mode: 'faces', picked: r.sel.picked, active: null })!.at, [7, 0, 0]);
    // The panel is open still, and what is typed there changes that step.
    expect(r.rows.querySelector('[data-role="made"]')?.text()).toBe(TEXT.toolPanel.handles.made);
    await r.type('opts.distance', '3.5');
    expect(r.extent().max[0]).toBeCloseTo(8.5, 6);
    close(pullLine({ topology: r.sel.topology, mode: 'faces', picked: r.sel.picked, active: null })!.at, [8.5, 0, 0]);
    // One undo takes all of it back, with the pick, and something else done closes the panel.
    await r.host.undo();
    await r.settle();
    expect(r.extent().max[0]).toBeCloseTo(5, 6);
    close(pullLine({ topology: r.sel.topology, mode: 'faces', picked: r.sel.picked, active: null })!.at, [5, 0, 0]);
    expect(r.panel).toBeNull();
    r.dispose();
  });

  it('a second pull goes on from the first, as a step of its own', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    r.pull.press([310, 200]);
    r.move([330, 200]);
    await r.release();
    const first = r.panel;
    r.pull.press([330, 200]);
    r.move([340, 200]);
    expect(r.number()).toBe('1.000 ft');
    await r.release();
    expect(r.panel).toBe(first);
    expect(r.extent().max[0]).toBeCloseTo(8, 6);
    await r.host.undo();
    await r.settle();
    expect(r.extent().max[0]).toBeCloseTo(7, 6);
    r.dispose();
  });

  it('esc during a pull puts it back', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    r.pull.press([310, 200]);
    r.move([350, 200]);
    await r.settle();
    r.key('Escape');
    await r.settle();
    expect(r.panel).toBeNull();
    expect(r.drawn.at(-1)).toBeNull();
    expect([r.number(), r.off.size]).toEqual([null, 0]);
    expect(r.extent().max[0]).toBeCloseTo(5, 6);
    expect(r.host.undoLabel).toBe('box');
    // The button let go after it does nothing.
    await r.release();
    expect(r.host.undoLabel).toBe('box');
    r.dispose();
  });

  it('a pull let go where it began makes no step', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    r.pull.press([310, 200]);
    r.move([330, 200]);
    r.move([310, 200]);
    await r.release();
    expect([r.host.undoLabel, r.panel]).toEqual(['box', null]);
    r.dispose();
  });

  it('a click on the arrow opens Push-pull at rest', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    r.pull.press([310, 200]);
    await r.release();
    expect(r.panel).not.toBeNull();
    expect(Number(r.field('opts.distance').value)).toBeGreaterThan(0);
    expect(r.host.undoLabel).toBe('box');
    r.dispose();
  });

  it('a typed number during a drag is taken', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    r.pull.press([310, 200]);
    r.move([330, 200]);
    for (const code of ['Digit1', 'Period', 'Digit5']) r.key(code);
    expect(r.number()).toBe('1.5 ft');
    // It holds, whatever the pointer does.
    r.move([390, 200]);
    expect(r.number()).toBe('1.5 ft');
    r.key('Backspace');
    r.key('Digit2');
    r.key('Enter');
    await r.settle();
    expect(r.extent().max[0]).toBeCloseTo(6.2, 6);
    expect(r.number()).toBeNull();
    // The button is still down: its moves and its release are nobody's.
    r.move([350, 200]);
    await r.release();
    expect(r.extent().max[0]).toBeCloseTo(6.2, 6);
    r.dispose();
  });

  it('E, a number and Enter pull that far, with nothing dragged', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    r.open('pushPull');
    r.pull.place();
    const start = r.field('opts.distance').value;
    expect(r.number()).toBe(`${start} ft`);
    for (const code of ['Digit1', 'Period', 'Digit5']) r.key(code);
    r.pull.place();
    expect(r.number()).toBe('1.5 ft');
    await r.settle();
    expect(r.drawn.at(-1)?.ok).toBe(true);
    // Esc takes the number back, and the tool stays open as it was.
    r.key('Escape');
    r.pull.place();
    expect([r.number(), r.field('opts.distance').value]).toEqual([`${start} ft`, start]);
    // Inward too, and Enter is the step.
    for (const code of ['Minus', 'Digit1', 'Period', 'Digit5', 'Enter']) r.key(code);
    await r.settle();
    expect(r.host.undoLabel).toBe(TEXT.hullTools.pushPull);
    expect(r.extent().max[0]).toBeCloseTo(3.5, 6);
    expect([r.number(), r.off.size]).toEqual([null, 0]);
    r.dispose();
  });

  it('a number typed at rest goes when another face is picked, and a drag goes on from it', async () => {
    const r = await toolRig();
    r.pick([1, 0, 0]);
    r.open('pushPull');
    const start = r.field('opts.distance').value;
    r.pull.place();
    r.key('Digit2');
    r.type('opts.distance', '3');
    await r.settle();
    expect(r.field('opts.distance').value).toBe('3.000');
    r.pull.place();
    r.key('Digit2');
    r.pull.place();
    const at = r.pull.group.position;
    const px = r.viewport.project([at.x, at.y, at.z]);
    r.toolPointer.dragged([px[0] + 50, px[1]], [px[0] + 60, px[1]], still);
    expect(r.number()).toBe('3.000 ft');
    r.toolPointer.dragEnded(false);
    expect(r.field('opts.distance').value).toBe('3.000');
    expect(r.host.undoLabel).toBe('box');
    expect(start).not.toBe('3.000');
    r.dispose();
  });

  it("keeps the core's own notes to itself after a step, by Apply and by the dot's drag", async () => {
    for (const how of ['apply', 'drag'] as const) {
      const r = await toolRig();
      const edit = r.host.edit.bind(r.host);
      vi.spyOn(r.host, 'edit').mockImplementation(async (...a) => {
        const change = await edit(...a);
        return change && ({ ...change, warnings: [], notes: ['NOTE-ONE', 'NOTE-TWO'] } as unknown as api.ChangeEvent);
      });
      r.pick([1, 0, 0]);
      r.open('inset');
      if (how === 'apply') {
        await r.settle();
        r.rows.querySelector('button[data-action="apply"]')!.click();
      } else {
        r.pull.place();
        const at = r.pull.group.position;
        const dot: Px = r.viewport.project([at.x, at.y, at.z]);
        const [x, y] = [200 - dot[0], 200 - dot[1]];
        r.toolPointer.dragged(dot, [dot[0] + (x / Math.hypot(x, y)) * 10, dot[1] + (y / Math.hypot(x, y)) * 10], still);
        r.toolPointer.dragEnded(true);
      }
      await r.settle();
      expect(r.host.undoLabel).toBe(TEXT.hullTools.inset);
      expect(r.said.join(' ')).not.toContain('NOTE-');
      r.dispose();
    }
  });

  /** What the status bar says, in meters, after a bevel of a part's edges over 50 degrees, and what the core's note gives there: what `find` matches, its places in meters too. */
  const bevelSaid = (faces: readonly api.Face[], width: number, find: RegExp, edges: api.EdgeSelector = { sharperThanDeg: 50 }, cut: api.CutterSpec | null = null, segments?: number) => {
    const ship = api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Hull', { faces }), ...(cut ? [api.cutPart(1, cut, { mode: 'subtract' })] : [])]).design;
    const notes = api.applyEdits(ship, [api.bevelEdges(1, edges, { width, ...(segments ? { segments } : {}) })]).change.notes!;
    const found = notes.join('\n').match(find);
    expect(found, notes.join('\n')).not.toBeNull();
    return { said: hullTool('bevelEdges').told!(notes, 'm'), found: found!.slice(1).map((x) => placesIn(x.replace(/^\(/, 'at ('), 'm')) };
  };

  it('a bevel made as asked says nothing, at an inner corner too', async () => {
    const r = await toolRig({ mode: 'edges' });
    await r.host.edit('slot', [api.cutPart(r.part, { faces: api.box([-1, -6, 3], [1, 6, 6]) } as api.CutterSpec, { mode: 'subtract' })]);
    await r.settle();
    r.sel.setMany(r.sel.topology.edges.map((_, i) => i), 'replace');
    r.open('bevelEdges');
    const before = r.said.length;
    await r.type('opts.width', '0.3');
    r.rows.querySelector('button[data-action="apply"]')!.click();
    await r.settle();
    expect(r.host.undoLabel).toBe(TEXT.hullTools.bevelEdges);
    expect(r.said.slice(before)).toEqual([]);
    r.dispose();
  });

  it('a bevel says where its edges are narrower: all along on a thin plate, at one spot beside a pocket', () => {
    const T = TEXT.toolPanel.bevel;
    const plate = bevelSaid(api.box([0, 0, 0], [4, 3, 0.6]), 0.5, /([\d.]+ cm) wide at the narrowest, as there is no room for more at (\([^)]*\))/);
    expect(plate.said).toBe(T.narrower(plate.found[0]!, [plate.found[1]!], 0));
    // A pocket 0.3 ft from the middle of the front edge, which is 20 ft long.
    const pocket = { faces: api.box([-1, 0.3, 1], [1, 5, 5]) } as api.CutterSpec;
    const spot = bevelSaid(api.box([-10, 0, -3], [10, 40, 3]), 1, /it narrows to ([\d.]+ cm) near (\([^)]*\))$/, { edges: [{ a: [-10, 0, 3], b: [10, 0, 3] }] }, pocket);
    expect(spot.said).toBe(T.spots(spot.found[0]!, [spot.found[1]!], 0));
  });

  it('a bevel says which edge it left sharp', () => {
    const notes = ['beveled 11 edges of part 1, rounded 9.1 cm in 5 segments, adding 296 triangles; the design now has 309 triangles',
      "left crisp: the edge at (4.0, 2.0, 4.0), 4 ft long, where the faces beside it or at its end can't take it"];
    expect(hullTool('bevelEdges').told!(notes, 'm')).toBe(TEXT.toolPanel.bevel.sharp([placesIn('at (4.0, 2.0, 4.0)', 'm')], 0));
  });

  it('a bevel tells each of its notes in the unit shown, what stays sharp first, and of several one place each', () => {
    const T = TEXT.toolPanel.bevel;
    const told = hullTool('bevelEdges').told!;
    // Word for word the core's (rust: build/hull/bevel.rs, a_note_tells_the_narrow_edges...).
    const wide = '14 edges are 4.8 cm wide at the narrowest, as there is no room for more at (1.0, 2.0, 3.0); 1 edge is 6.8 cm wide at the narrowest, as there is no room for more at (4.0, 2.0, 3.0)';
    const fewer = '2 edges are in 3 segments, as more would leave slivers at (7.0, 2.0, 3.0)';
    const spots = 'it narrows to 1.2 cm near (8.0, 0.0, 0.0), and narrows at 2 more places';
    const flat = 'closed flat at (0.0, 1.0, 0.0), (1.0, 1.0, 0.0), (2.0, 1.0, 0.0), (3.0, 1.0, 0.0), 1 more';
    const sharp = "left crisp: 1 ft of the edge at (0.0, 0.0, 1.0), with no room for the width; the edge at (5.0, 0.0, 1.0), 1 ft long, where the faces beside it or at its end can't take it; the edge at (6.0, 0.0, 1.0), 1 ft long and too short for the width";
    const one = (...notes: string[]) => told(['beveled 9 edges of part 1, rounded 15 cm in 5 segments, adding 90 triangles; the design now has 200 triangles', ...notes], 'ft');
    expect(one()).toBeNull();
    // Each by itself.
    expect(one(sharp)).toBe(T.sharp(['at (0, 0, 1) ft', 'at (5, 0, 1) ft', 'at (6, 0, 1) ft'], 0));
    expect(one(wide)).toBe(T.narrower('0.16 ft', ['at (1, 2, 3) ft', 'at (4, 2, 3) ft'], 0));
    expect(one(spots)).toBe(T.spots('0.04 ft', ['at (8, 0, 0) ft'], 2));
    expect(one(spots.replace(/, and.*/, ''))).toBe(T.spots('0.04 ft', ['at (8, 0, 0) ft'], 0));
    expect(one(flat)).toBe(T.flat(['at (0, 1, 0) ft', 'at (1, 1, 0) ft', 'at (2, 1, 0) ft'], 2));
    expect(one(fewer)).toBe(T.fewer(['at (7, 2, 3) ft'], 0));
    expect(one(`${sharp}; 2 more`)).toBe(T.sharp(['at (0, 0, 1) ft', 'at (5, 0, 1) ft', 'at (6, 0, 1) ft'], 2));
    expect(one(`${wide}; 3 more places are narrower or in fewer segments`)).toBe(T.narrower('0.16 ft', ['at (1, 2, 3) ft', 'at (4, 2, 3) ft'], 3));
    // All of them at once, as the core gives them.
    const all = [wide, fewer, spots, flat, sharp].join('; ');
    expect(one(all)).toBe([T.sharp(['at (0, 0, 1) ft'], 2), T.narrower('0.16 ft', ['at (1, 2, 3) ft'], 1), T.spots('0.04 ft', ['at (8, 0, 0) ft'], 2), T.flat(['at (0, 1, 0) ft'], 4), T.fewer(['at (7, 2, 3) ft'], 0)].join(' '));
    expect(told([all], 'm')).toContain(T.spots('1.2 cm', ['at (2.44, 0, 0) m'], 2));
  });

  it('an inset goes by its white dot, and leaves the inner faces picked', async () => {
    const r = await toolRig();
    r.pick([0, 0, 1]);
    r.open('inset');
    r.pull.place();
    const at = r.pull.group.position;
    const dot: Px = r.viewport.project([at.x, at.y, at.z]);
    expect(r.pull.hit(dot)).toBe(true);
    const width = Number(r.field('opts.width').value);
    // Inward from the middle of its side: toward the middle of the face.
    const [x, y] = [200 - dot[0], 200 - dot[1]];
    const to: Px = [dot[0] + (x / Math.hypot(x, y)) * 10, dot[1] + (y / Math.hypot(x, y)) * 10];
    expect(r.toolPointer.takesDrag(dot)).toBe(true);
    r.toolPointer.dragged(dot, to, still);
    r.toolPointer.dragEnded(true);
    await r.settle();
    expect(r.host.undoLabel).toBe(TEXT.hullTools.inset);
    const inner = r.sel.pointIndices().map((i) => r.sel.topology.points[i]!);
    expect(Math.max(...inner.map((p) => p[0]))).toBeCloseTo(5 - width - 1, 2);
    r.dispose();
  });

  it('a corner of three pulled faces goes along all three', () => {
    close(cornerMove([[1, 0, 0]], 2), [2, 0, 0]);
    close(cornerMove([[1, 0, 0], [0, 1, 0], [1, 0, 0], [0, 0, 1]], 2), [2, 2, 2]);
    const s = Math.SQRT1_2;
    const m = cornerMove([[1, 0, 0], [s, s, 0]], 1);
    close([m[0], m[0] * s + m[1] * s, m[2]], [1, 1, 0]);
  });

  it('a loop is slid along its edge, and stops in the middle', () => {
    const [a, b] = [[100, 100], [300, 100]] as const;
    expect(alongEdge([150, 130], a, b, still)).toBeCloseTo(0.25, 6);
    expect(alongEdge([204, 100], a, b, still)).toBe(0.5);
    expect(alongEdge([204, 100], a, b, { ctrl: false, shift: true })).toBeCloseTo(0.52, 6);
    expect(alongEdge([163, 100], a, b, ctrl)).toBeCloseTo(0.3, 6);
    expect(alongEdge([900, 100], a, b, still)).toBeCloseTo(0.99, 6);
  });
});

describe('a drag on a body', () => {
  /** A box as a body, 10 ft a side round the origin, and the area of its top. */
  function box() {
    const shape = api.shapeBody('box', [[-5, -5, -5], [5, 5, 5]]);
    const at = new Map(shape.points.map((p) => [p.id, api.applyPoint(shape.frame, p.at)]));
    return { shape, top: shape.areas.find((a) => a.ring.every((i) => at.get(i)![2] > 4.9))!.id };
  }
  const topOf = (s: api.BodyShape): number => Math.max(...s.points.map((p) => api.applyPoint(s.frame, p.at)[2]));

  function rig(cut: number | null) {
    const { shape, top } = box();
    const sent: (readonly api.Edit[])[] = [];
    const drawn: string[] = [];
    let refuse = false;
    let version = 0;
    const change = { kind: 'parts', added: [], removed: [], changed: [1], notes: [] } as unknown as api.ChangeEvent;
    const make = async (edits: readonly api.Edit[]): Promise<api.ChangeEvent> => {
      if (refuse) throw new Error('it would fold');
      sent.push(edits);
      version++;
      return change;
    };
    const host = {
      companion: api.EMPTY_COMPANION,
      get mark() {
        return String(version);
      },
      get lastVersion() {
        return version;
      },
      get lastStepVersion() {
        return version;
      },
      edit: (_l: string, e: readonly api.Edit[]) => make(e),
      amend: (_v: number, _l: string, e: readonly api.Edit[]) => make(e),
      onChange: () => () => undefined,
      preview: async () => {
        throw new Error('the worker is not asked');
      },
      tell: () => undefined,
    };
    // The body as the ship has it: a step on the cutter changes it, as edit mode's state would say.
    const state = { subject: { part: 1, cut }, shape, commits: (e: api.Edit[]): api.Edit[] => (cut === null ? e : [api.setCutter(1, cut, e.reduce((x, y) => api.bodyAfter(x, y), shape))]) };
    const drag = new ToolDrag({
      host: () => host as never,
      label: () => 'Push-pull',
      edits: (rows) => [api.pushPull(1, { areas: [top] }, { distance: rows.get('opts.distance') as number })],
      body: () => ({ state, drag: { to: (edits: () => readonly api.Edit[]) => void drawn.push(`to ${JSON.stringify(edits()[0]!.args[2])}`), end: (keep?: boolean) => void drawn.push(keep ? 'kept' : 'back') } }),
      show: () => undefined, pick: () => null, took: () => undefined, closed: () => undefined,
    });
    return { drag, drawn, sent, state, refuse: () => (refuse = true) };
  }
  const by = (distance: number) => new Map<string, unknown>([['opts.distance', distance]]);

  it('is drawn by the edit itself, and is put back when the step is refused', async () => {
    const r = rig(null);
    r.drag.to(by(1));
    r.drag.to(by(2));
    expect(await r.drag.keep(by(2))).toBe('made');
    expect(r.drawn).toEqual(['to {"distance":1}', 'to {"distance":2}', 'kept']);
    expect(r.sent.map((e) => e[0]!.op)).toEqual(['pushPull']);
    const bad = rig(null);
    bad.refuse();
    bad.drag.to(by(2));
    expect(await bad.drag.keep(by(2))).toEqual({ refused: expect.any(Error) as Error });
    expect(bad.drawn.at(-1)).toBe('back');
    expect(bad.drag.made).toBe(false);
  });

  it('a cutter that the panel changes is made again from where the drag began', async () => {
    const r = rig(7);
    r.drag.to(by(2));
    expect(await r.drag.keep(by(2))).toBe('made');
    const cutter = (i: number): api.BodyShape => r.sent[i]![0]!.args[2] as api.BodyShape;
    expect(topOf(cutter(0))).toBeCloseTo(7, 6);
    // The step is there now, so the body is 2 ft taller: 3 typed is 3 from the start, not from there.
    r.state.shape = cutter(0);
    await r.drag.change(by(3));
    expect(topOf(cutter(1))).toBeCloseTo(8, 6);
  });
});

describe('the number at the pointer', () => {
  it('goes from one field to the next with Tab, and gives the keys back when it hides', () => {
    vi.stubGlobal('window', new EventTarget());
    const n = new DragNumber();
    const told: [number | null, number][] = [];
    n.typed((v, field) => told.push([v, field]));
    const key = (code: string): boolean => {
      const e = windowEvent('keydown', { code });
      window.dispatchEvent(e);
      return e.defaultPrevented;
    };
    n.show([10, 10], ['1.00 m', '90°'], { loose: true });
    // Nothing typed: Enter and Esc are the tool's, and the numpad's views the view's.
    expect([key('Enter'), key('Escape'), key('Numpad7'), key('Period')]).toEqual([false, false, false, false]);
    expect([key('Digit2'), key('Tab'), key('Digit4'), key('Digit5')]).toEqual([true, true, true, true]);
    expect([n.at(0), n.at(1)]).toEqual([2, 45]);
    expect((n.element as unknown as FakeEl).text()).toBe('2 m45°');
    expect(told).toEqual([[2, 0], [4, 1], [45, 1]]);
    // Esc forgets what was typed before it is the tool's again.
    expect([key('Escape'), n.typing, key('Escape')]).toEqual([true, false, false]);
    n.hide();
    expect(key('Digit2')).toBe(false);
  });
});

describe("slice's plane", () => {
  const top = looks([0, 0, 1]);
  const across = { point: [0, 0, 0] as V, normal: [0, 1, 0] as V };

  it('slice tilts both ways and types its angles', async () => {
    // From above, a plane across the ship: the ring about the ship's height is seen as a circle, 40 px from the middle, and turns it.
    const swing = new PlaneDrag({ kind: 'swing', start: across, press: [200, 160], view: top, units: 'ft', snapFt: 1, ringFt: 4 });
    const deg = (30 * Math.PI) / 180;
    const turned = swing.pointer([200 + 40 * Math.sin(deg), 200 - 40 * Math.cos(deg)], still);
    close(turned.normal, [Math.sin(deg), Math.cos(deg), 0]);
    expect(swing.value).toEqual({ deg: expect.closeTo(30, 6) as number });
    // The other one is a line across the screen's height, and is dragged along it: a radian for its radius, 40 px.
    const tilt = new PlaneDrag({ kind: 'tilt', start: across, press: [200, 215], view: top, units: 'ft', snapFt: 1, ringFt: 4 });
    const leaned = turnOf(tilt.pointer([200, 215 + 10], still).normal, 'across');
    expect(Math.abs(leaned.tilt)).toBeCloseTo((0.25 * 180) / Math.PI, 6);
    expect(leaned.turn).toBeCloseTo(0, 6);
    // Nearly straight is straight; Shift lets it be, and Ctrl goes in steps.
    expect(settledAngle(1.4, { steps: false, fine: false })).toBe(0);
    expect(settledAngle(91.4, { steps: false, fine: false })).toBe(90);
    expect(settledAngle(1.4, { steps: false, fine: true })).toBe(1.4);
    expect(settledAngle(21, { steps: true, fine: false })).toBe(15);
    // Typed in the panel, both at once.
    const r = await toolRig();
    r.open('slicePart');
    expect([r.field('plane.place'), r.field('plane.tilt'), r.field('plane.turn')].map((f) => Number(f.value))).toEqual([0, 0, 0]);
    await r.type('plane.tilt', '10');
    await r.type('plane.turn', '-20');
    await r.type('plane.place', '2');
    expect([r.field('plane.place'), r.field('plane.tilt'), r.field('plane.turn')].map((f) => Number(f.value))).toEqual([2, 10, -20]);
    r.dispose();
    // A place is counted along the arrow, however it is tilted.
    const n = normalOf({ way: 'across', side: 1, tilt: 10, turn: -20 });
    close(planeWith('plane.place', 2, { point: [0, 0, 0], normal: n }, 'across', [0, 0, 0]).point, [2 * n[0], 2 * n[1], 2 * n[2]]);
  });

  it('a plane keeps the way it stands while it is turned, until it is nearer to another', () => {
    expect(wayKept(normalOf({ way: 'across', side: 1, tilt: 50, turn: 0 }), 'across')).toBe('across');
    expect(wayKept(normalOf({ way: 'across', side: 1, tilt: 70, turn: 0 }), 'across')).toBe('level');
    for (const way of ['across', 'along', 'level'] as const) {
      for (const side of [1, -1] as const) {
        const t = turnOf(normalOf({ way, side, tilt: 25, turn: -35 }), way);
        expect([t.way, t.side]).toEqual([way, side]);
        close([t.tilt, t.turn], [25, -35]);
      }
    }
  });

  it('a line drawn at 3 degrees comes out straight, at 12 it stays', () => {
    const at = (deg: number): Px => [100 + 200 * Math.cos((deg * Math.PI) / 180), 150 - 200 * Math.sin((deg * Math.PI) / 180)];
    // Seen from above, a line across the screen lies along x: the plane is square to the ship's length, to the bit.
    const p = planeDrawn([100, 150], at(3), top);
    expect(p.normal.map(Math.abs)).toEqual([0, 1, 0]);
    expect(straightLine([100, 150], at(3), top, [0, 0, 0])).toEqual({ b: [expect.closeTo(300, 6) as number, 150], axis: 0 });
    const crooked = planeDrawn([100, 150], at(12), top);
    expect(turnOf(crooked.normal, 'across').turn).toBeCloseTo(-12 * Math.sign(crooked.normal[1]), 6);
    // Ctrl leaves it as it was drawn.
    expect(Math.abs(turnOf(planeDrawn([100, 150], at(3), top, [0, 0, 0], true).normal, 'across').turn)).toBeCloseTo(3, 6);
    // At a slant to the ship, a line that is nearly upright as the ship is gives an upright plane.
    const slant = looks([0.5, 1, 0.6]);
    const [o, z] = [slant.project([0, 0, 0]), slant.project([0, 0, 10])];
    const upright = planeDrawn(o, [z[0] + 5, z[1]], slant);
    expect(Math.abs(upright.normal[2])).toBeLessThan(1e-9);
  });

  it('a line drawn straight in a perspective view cuts where it lies on the part, not beside it', () => {
    // From 40 ft above the ship's middle, 500 px a foot at 1 ft: the line is drawn over x = 1 on a top 5 ft up.
    const eye = 40;
    const above = {
      project: (p: V): Px => [(500 * p[0]) / (eye - p[2]), (-500 * p[1]) / (eye - p[2])],
      feetPerPixelAt: (p: V): number => (eye - p[2]) / 500,
      ray: (px: Px): THREE.Ray => new THREE.Ray(new THREE.Vector3(0, 0, eye), new THREE.Vector3(px[0] / 500, -px[1] / 500, -1).normalize()),
    };
    const p = planeDrawn(above.project([1, -9, 5]), above.project([1, 9, 5]), above, [0, 0, 0], false, [1, 0, 5]);
    close(p.normal.map(Math.abs), [1, 0, 0]);
    expect(p.point[0]).toBeCloseTo(1, 6);
  });

  it('along starts beside the middle of a part whose halves are kept alike', async () => {
    const r = await toolRig();
    await r.host.companionEdit(api.setLiveSymmetry(r.part, { axis: 'x', at: 0, keep: 'positive' }));
    r.open('slicePart');
    r.rows.querySelector('.seg[data-path="plane#way"]')!.children[1]!.click();
    await new Promise((done) => setTimeout(done, 200));
    await r.settle();
    // Halfway out, and both sides are taken off there.
    expect(Number(r.field('plane.place').value)).toBe(2.5);
    const x = Array.from(r.drawn.at(-1)!.parts[0]!.positions).filter((_, i) => i % 3 === 0);
    close([Math.min(...x), Math.max(...x)], [-2.5, 2.5], 4);
    r.dispose();
    const box = { min: [-6, -6, -6], max: [4, 4, 4] };
    const p = { point: [0, 1, 2] as V, normal: [-1, 0, 0] as V };
    expect(asideOf(p, { axis: 'x', at: 0, keep: 'negative' }, box).point).toEqual([-3, 1, 2]);
    expect(asideOf(p, { axis: 'y', at: 1, keep: 'negative' }, box)).toBe(p);
    expect(asideOf({ ...p, point: [1, 1, 2] }, { axis: 'x', at: 0, keep: 'negative' }, box).point).toEqual([1, 1, 2]);
  });

  it('across, along and level', async () => {
    const p = { point: [1, 2, 3] as V, normal: normalOf({ way: 'across', side: -1, tilt: 20, turn: 10 }) };
    expect(wayLit(p)).toBe(-1);
    // Each keeps the place, and the side its arrow points to.
    expect([0, 1, 2].map((i) => planeStraight(p, i))).toEqual([{ point: p.point, normal: [0, -1, 0] }, { point: p.point, normal: setStraight(p.normal, 'along') }, { point: p.point, normal: [0, 0, 1] }]);
    expect([0, 1, 2].map((i) => wayLit(planeStraight(p, i)))).toEqual([0, 1, 2]);
    expect(planeValue('plane.place', { point: [0, -3, 0], normal: [0, -1, 0] }, 'across', [0, 0, 0])).toBe(3);
    // In the panel: Level takes off the top half, Other Side the bottom one, and Neither draws an edge and takes nothing.
    const r = await toolRig();
    r.open('slicePart');
    const press = async (seg: string, i: number): Promise<void> => {
      r.rows.querySelector(`.seg[data-path="${seg}"]`)!.children[i]!.click();
      // Past the panel's wait for the preview.
      await new Promise((done) => setTimeout(done, 200));
      await r.settle();
    };
    const zs = (): number[] => {
      const a = r.drawn.at(-1)!;
      const z = Array.from(a.parts[0]!.positions).filter((_, i) => i % 3 === 2);
      return [Math.min(...z), Math.max(...z)].map((x) => Math.round(x * 1e4) / 1e4 + 0);
    };
    await press('plane#way', 2);
    expect(zs()).toEqual([-5, 0]);
    await press('plane#side', 1);
    expect(zs()).toEqual([0, 5]);
    await press('plane#side', 2);
    expect(zs()).toEqual([-5, 5]);
    // The mode is said here, and nowhere a second time.
    expect(r.rows.querySelector('[data-path="opts.mode"]')).toBeNull();
    r.dispose();
  });
});

describe("the knife's points", () => {
  /** A knife over the plane z = 0, a pixel a foot, on a face whose edges run along x and y. */
  function knife() {
    const values = new Map<string, unknown>();
    const frames: (() => void)[] = [];
    const typed: (number | null)[] = [null, null];
    let onEnter: (() => void) | null = null;
    const shown: (string | readonly string[])[] = [];
    const marks: unknown[] = [];
    const face: KnifeFace = { normal: [0, 0, 1], edges: [[[0, 0, 0], [500, 0, 0]], [[0, 0, 0], [0, 300, 0]]] };
    const host: KnifeHost = {
      part: () => 1,
      hit: (px) => ({ kind: 'face', at: [px[0], px[1], 0], px, part: 1, on: { face: 0 } }),
      face: () => face,
      number: {
        show: (_px, v) => void shown.push(v), hide: () => typed.fill(null), clear: () => typed.fill(null), typed: () => undefined, entered: (fn) => void (onEnter = fn),
        get typing() {
          return typed.some((x) => x !== null);
        },
        at: (i = 0) => typed[i] ?? null,
      },
      units: () => 'ft',
      project: (at) => [at[0], at[1]],
      from: () => ({ along: [0, 0, -1] }),
      ask: (): KnifeShown => ({ places: new Float64Array(), starts: new Uint32Array(), on: new Uint8Array(), cuts: new Uint8Array(), stop: null }),
      onStep: () => () => undefined,
      frame: (fn) => {
        frames.push(fn);
        return () => void frames.splice(0);
      },
      mark: () => undefined,
      keymap: () => [],
      lines: { show: (_cut, _next, by) => void marks.push(by) },
      redraw: () => undefined,
      dispose: () => undefined,
    };
    const v = {
      knife: () => host, values: () => values, set: (k: string, x: unknown) => void (x === undefined ? values.delete(k) : values.set(k, x)),
      status: () => undefined, apply: () => undefined, close: () => undefined,
    } as unknown as ToolView;
    const want = knifePointer(v);
    const points = (): readonly V[] => (values.get('cut') as api.KnifeCut).lines.flatMap((l) => l.points as V[]);
    return { want, points, typed, shown, marks, enter: () => onEnter?.(), frame: () => frames.splice(0).forEach((f) => f()) };
  }
  const click = (k: ReturnType<typeof knife>, px: Px, mods = still): void => void k.want.click!(px, mods);

  it('a knife point can be dragged before the cut', () => {
    const k = knife();
    for (const p of [[50, 50], [150, 50], [150, 120]] as Px[]) click(k, p);
    // The press is near the second point: it goes along, the others stay.
    k.want.drag!.move([152, 48], [170, 90], still);
    k.frame();
    expect(k.marks.at(-1)).toMatchObject({ grab: [170, 90, 0] });
    // Nothing is cut anew before it is let go.
    close(k.points()[1]!, [150, 50, 0]);
    k.want.drag!.end(true);
    expect(k.points()).toEqual([[50, 50, 0], [170, 90, 0], [150, 120, 0]]);
    // Ctrl+Z puts it back, and Esc never moved it.
    k.want.undo!.run();
    expect(k.points()).toEqual([[50, 50, 0], [150, 50, 0], [150, 120, 0]]);
    k.want.drag!.move([152, 48], [170, 90], still);
    k.want.drag!.end(false);
    expect(k.points()).toEqual([[50, 50, 0], [150, 50, 0], [150, 120, 0]]);
  });

  it('the knife takes to square corners and lets go with Ctrl', () => {
    const k = knife();
    click(k, [50, 50]);
    // 1.7 degrees off the direction of the face's edge, then 2.9 off square to that line, then level with the first point again.
    click(k, [150, 53]);
    click(k, [147, 110]);
    click(k, [54, 112]);
    [[50, 50, 0], [150, 50, 0], [150, 110, 0], [50, 110, 0]].forEach((p, i) => close(k.points()[i]!, p));
    // Near the first point a ring stands round it, and a click there closes the outline.
    k.want.hover!([53, 54], still);
    k.frame();
    expect(k.marks.at(-1)).toMatchObject({ closes: [50, 50, 0] });
    click(k, [53, 54]);
    expect(k.points()).toHaveLength(5);
    expect(k.points()[4]).toEqual(k.points()[0]);
    // It is done: another click adds nothing.
    click(k, [300, 200]);
    expect(k.points()).toHaveLength(5);
    // With Ctrl held a line goes where the pointer is.
    const free = knife();
    click(free, [50, 50]);
    click(free, [150, 53], ctrl);
    expect(free.points()).toEqual([[50, 50, 0], [150, 53, 0]]);
    // At 12 degrees it is meant to be crooked.
    const crooked = knife();
    click(crooked, [50, 50]);
    click(crooked, [150, 71]);
    expect(crooked.points()).toEqual([[50, 50, 0], [150, 71, 0]]);
  });

  it('a length and an angle are typed for the next line', () => {
    const k = knife();
    click(k, [50, 50]);
    click(k, [150, 50]);
    k.want.hover!([150, 90], still);
    k.frame();
    // As the room tool counts it: 90 is square to the line before.
    expect(k.shown.at(-1)).toEqual(['40.000 ft', '90°']);
    k.typed[0] = 25;
    k.typed[1] = 120;
    k.enter();
    const [, b, c] = k.points();
    expect(Math.hypot(c![0] - b![0], c![1] - b![1])).toBeCloseTo(25, 6);
    // 120 degrees from the way back to the first point, on the side where the pointer is.
    close(c!, [150 + 25 * Math.cos(Math.PI / 3), 50 + 25 * Math.sin(Math.PI / 3), 0]);
  });

  it('a guided line ends on the edge it comes to', () => {
    const face: KnifeFace = { normal: [0, 0, 1], edges: [[[0, 100, 0], [200, 120, 0]]] };
    // Straight up from (50, 0) it meets the slanted edge at y = 105.
    close(crossing([50, 0, 0], [50, 90, 0], [54, 105.4, 0], face)!, [50, 105, 0]);
    expect(crossing([50, 0, 0], [50, -90, 0], [54, 105.4, 0], face)).toBeNull();
    // Off the face's plane there is no guide.
    expect(guided([100, 3, 60], [{ from: [0, 0, 0], beyond: null }], face, { snap: true })?.guides).toEqual([]);
  });
});
