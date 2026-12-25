// SPDX-License-Identifier: MIT
// Local view (renderer/view/local-view.ts, and its toggle in part-flags.ts ShownParts): the selection alone in the
// view, framed, the camera given back after; view state only, no edit. Plan E1 Task 9.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { LocalView } from '../src/renderer/view/local-view';
import { ShownParts, type ShownView } from '../src/renderer/view/part-flags';
import { Selection } from '../src/renderer/view/picking';
import type { Orbit } from '../src/renderer/view/camera-math';
import type { DocumentHost } from '../src/renderer/document';

const CAMERA: Orbit = { target: [1, 2, 3], distance: 40, yaw: 0.5, pitch: 0.2, ortho: false };

/** Three unit boxes, parts 1, 2 and 3. */
function threeParts(): api.Design {
  return api.applyEdits(api.newDesign('spacecraft', 'T'), [1, 2, 3].map((i) => api.addPartOfType('Mesh', { faces: api.box([2 * i, 0, 0], [2 * i + 1, 1, 1]) }))).design;
}

describe('LocalView', () => {
  it('enter keeps the camera and exit gives it back; a part gone leaves it, the last one gone ends it; a new part joins', () => {
    const l = new LocalView();
    expect(l.ids).toBeNull();
    expect(l.exit()).toBeNull();
    l.enter([1, 2], CAMERA);
    expect(l.ids).toEqual(new Set([1, 2]));
    l.follow([7]);
    expect(l.ids).toEqual(new Set([1, 2, 7]));
    expect(l.drop((id) => id === 2)).toBe(false);
    expect(l.ids).toEqual(new Set([1, 7]));
    expect(l.drop(() => true)).toBe(true);
    expect(l.exit()).toEqual(CAMERA);
    expect(l.ids).toBeNull();
    // Off, new parts don't turn it on.
    l.follow([4]);
    expect(l.ids).toBeNull();
  });
});

describe('local view in the view', () => {
  it('enter frames the selection and exit gives the camera back; a deleted part leaves it; a new part joins it', () => {
    let design = threeParts();
    const offs: ReadonlySet<number>[] = [];
    const framed: number[][] = [];
    let moved = 0;
    const named: (boolean | undefined)[] = [];
    let told = 0;
    const selection = new Selection();
    const viewport = { orbit: CAMERA, frameSelected: (ids: readonly number[]) => void framed.push([...ids]), invalidate: () => undefined };
    const pane: ShownView = { scene: { load: () => undefined, setShown: (s) => void offs.push(new Set(s)) }, viewport, selection, onNamedView: true, cameraMoved: (n?: boolean) => void (moved++, named.push(n)) };
    const host = { get design() { return design; } } as unknown as DocumentHost;
    const shown = new ShownParts({ host: () => host, pane, status: () => undefined });
    shown.onLocal(() => void told++);
    shown.load(design);
    // Nothing selected: it stays off.
    shown.toggleLocal();
    expect(shown.localIds).toBeNull();
    selection.set([2]);
    shown.toggleLocal();
    expect(shown.localIds).toEqual([2]);
    expect(offs.at(-1)).toEqual(new Set([1, 3]));
    expect(framed).toEqual([[2]]);
    expect([moved, told]).toEqual([1, 1]);
    // Parts outside it can't be picked or snapped to; the selection keeps part 2.
    expect(shown.unpickable()).toEqual(new Set([1, 3]));
    // The camera moves while it is on, then a new part (an undo, Claude's, a duplicate) joins it.
    viewport.orbit = { ...CAMERA, distance: 5 };
    const added = api.applyEdit(design, api.addPartOfType('Mesh', { faces: api.box([9, 0, 0], [10, 1, 1]) }));
    design = added.design;
    shown.changed(design, added.change);
    expect(shown.localIds).toEqual([2, 4]);
    // Again: the camera goes back and every part is drawn. Framing left the named view; leaving gives it back.
    shown.toggleLocal();
    expect(shown.localIds).toBeNull();
    expect(viewport.orbit).toEqual(CAMERA);
    expect(named).toEqual([false, true]);
    expect(offs.at(-1)).toEqual(new Set());
    expect(told).toBe(2);
    // On again; its last part deleted ends it, the camera back.
    selection.set([4]);
    shown.toggleLocal();
    viewport.orbit = { ...CAMERA, yaw: 2 };
    const del = api.applyEdit(design, api.deletePart(4));
    design = del.design;
    shown.changed(design, del.change);
    expect(shown.localIds).toBeNull();
    expect(viewport.orbit).toEqual(CAMERA);
    // A new design turns it off.
    selection.set([1]);
    shown.toggleLocal();
    shown.load(threeParts());
    expect(shown.localIds).toBeNull();
  });
});
