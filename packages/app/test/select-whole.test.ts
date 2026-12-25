// SPDX-License-Identifier: MIT
// Taking much at once while the game's side is out of sight (view/along.ts, ShownParts in view/part-flags.ts): Select All is
// the whole ship, a box takes along what nothing left behind touches, and what stays behind is said.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { registerViewActions, type ActionView } from '../src/renderer/actions/view-actions';
import { ActionRegistry } from '../src/renderer/actions/registry';
import type { DocumentHost } from '../src/renderer/document';
import { outlinerRows, rangeUnlisted } from '../src/renderer/model/outliner-rows';
import { linkedChoices } from '../src/renderer/model/edit-menus';
import { goAlong, leftInside } from '../src/renderer/view/along';
import { gameKinds } from '../src/renderer/view/game-parts';
import { locationOf, partEntries } from '../src/renderer/view/item-math';
import { ShownParts, type ShownView } from '../src/renderer/view/part-flags';
import { Selection } from '../src/renderer/view/picking';
import { ownBox, rowOf } from '../src/renderer/view/part-rows';
import { Things } from '../src/renderer/view/things';
import { ShipScene, type Box } from '../src/renderer/view/ship-scene';
import { TEXT } from '../src/shared/text';

const box = (min: number[], max: number[]): Box => ({ min, max }) as unknown as Box;
const mesh = (type: 'Hull' | 'Mesh' | 'HullVoid' | 'RoomVoid' | 'Barrier', a: number[], b: number[]): api.Edit => api.addPartOfType(type, { faces: api.box(a as never, b as never) });

const [HULL, FLOOR, BUNK, CARGO, CLEAR, CUT, SPACE, HOLD, POD, PODCUT] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
/**
 * A hull (1) round a cabin (floor 2, bunk 3) and a hold (cargo 4), a see-through hull (5) and a space cut from the hull (6) at
 * its tail, the walked spaces of the cabin (7) and the hold (8); a pod (9) off the side with a cut of its own (10).
 */
function ship(...more: api.Edit[]): api.Design {
  return api.applyEdits(api.newDesign('spacecraft', 'Whole'), [
    mesh('Hull', [-20, -40, -5], [20, 40, 15]),
    mesh('Mesh', [-10, 10, -1], [10, 30, 0]),
    mesh('Mesh', [5, 12, 0], [9, 18, 3]),
    mesh('Mesh', [-10, -20, 0], [-4, -10, 4]),
    mesh('Hull', [-5, -38, 0], [5, -32, 5]),
    mesh('HullVoid', [-4, -30, 0], [4, -26, 6]),
    mesh('RoomVoid', [-10, 10, 0], [10, 30, 8]),
    mesh('RoomVoid', [-10, -20, 0], [10, 0, 8]),
    mesh('Hull', [60, 0, 0], [80, 20, 20]),
    mesh('HullVoid', [65, 5, 5], [75, 15, 15]),
    api.setFaceAttributes(CLEAR!, 'all' as never, { opacity: 0 } as never),
    ...more,
  ]).design;
}

function rig(d0: api.Design = ship(), companion: api.Companion = api.EMPTY_COMPANION) {
  let design = d0;
  const said: string[] = [];
  const scene = new ShipScene({ texture: () => null, clear: () => undefined });
  const selection = new Selection();
  const viewport = { orbit: { target: [0, 0, 0], distance: 40, yaw: 0, pitch: 0, ortho: false }, frameSelected: () => undefined, invalidate: () => undefined } as unknown as ShownView['viewport'];
  const step = (edits: readonly api.Edit[]): api.ChangeEvent => {
    const r = api.applyEdits(design, edits);
    design = r.design;
    scene.applyChange(design, null);
    shown.changed(design, r.change);
    return r.change;
  };
  const host = { get design() { return design; }, companion, edit: async (_l: string, edits: readonly api.Edit[]) => step(edits) } as unknown as DocumentHost;
  const shown = new ShownParts({ host: () => host, pane: { scene, viewport, selection, onNamedView: false, cameraMoved: () => undefined }, status: (t) => void said.push(t) });
  shown.load(design);
  let on = false;
  const turned = new Set<() => void>();
  shown.followGame({ shown: () => on, set: (x: boolean) => { on = x; for (const f of [...turned]) f(); }, onChange: (f: () => void) => (turned.add(f), () => void turned.delete(f)) } as never);
  const r = new ActionRegistry({ status: () => undefined, busy: () => false });
  registerViewActions(r, { scene, viewport, selection, shown, userActed: () => undefined } as unknown as ActionView);
  return { scene, shown, selection, said, step, design: () => design, run: (a: 'select.all' | 'select.invert') => r.run(a, 'object'), turn: (x: boolean) => { on = x; for (const f of [...turned]) f(); } };
}
const sorted = (ids: readonly number[]): number[] => [...ids].sort((a, b) => a - b);
const ALL = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10];

describe('Select All', () => {
  it('is the whole ship, out of sight or not, and counts those out of sight', () => {
    const t = rig();
    expect(sorted([...t.shown.outOfSight()])).toEqual([CLEAR, CUT, SPACE, HOLD, PODCUT]);
    t.run('select.all');
    expect(sorted(t.selection.ids)).toEqual(ALL);
    expect(t.shown.unseenPicked()).toBe(5);
    expect(t.shown.outOfSight().has(t.selection.active!), 'the active part is one in sight').toBe(false);
    // The same with the switch on, and none is out of sight then.
    t.turn(true);
    expect(t.shown.unseenPicked()).toBe(0);
    t.selection.set([]);
    t.run('select.all');
    expect(sorted(t.selection.ids)).toEqual(ALL);
    // The switch turned off keeps the whole pick.
    t.turn(false);
    expect(sorted(t.selection.ids)).toEqual(ALL);
  });

  it('leaves out what the user hid, locked or put outside local view', () => {
    const t = rig(ship(api.setPartFlags([BUNK!, HOLD!], { hidden: true }), api.setPartFlags([CARGO!, CUT!], { locked: true })));
    t.run('select.all');
    expect(sorted(t.selection.ids)).toEqual([HULL, FLOOR, CLEAR, SPACE, POD, PODCUT]);
    const u = rig();
    u.selection.set([POD!]);
    u.shown.toggleLocal();
    u.run('select.all');
    expect(u.selection.ids).toEqual([POD]);
  });

  it('H and Lock Selected on it flag what is in sight alone, and Alt+H brings the ship back whole', async () => {
    const t = rig();
    t.run('select.all');
    t.said.length = 0;
    t.shown.hide('selected');
    await Promise.resolve();
    const hidden = t.design().parts.filter((p) => api.getPart(t.design(), p.id) && outlinerRows(t.design(), api.EMPTY_COMPANION, { ids: [], active: null }, '').find((r) => r.id === p.id)!.hidden).map((p) => p.id);
    expect(hidden).toEqual([HULL, FLOOR, BUNK, CARGO, POD]);
    expect(t.selection.ids).toEqual([]);
    expect(t.said).toEqual([]);
    await t.shown.showHidden();
    t.run('select.all');
    expect(sorted(t.selection.ids)).toEqual(ALL);
  });
});

describe('what goes along with much taken at once', () => {
  it('a box round the pod takes its cut; round the hull alone nothing, as the rooms in it stay; round the cabin its walked space', () => {
    const t = rig();
    expect(t.shown.withAlong([POD!])).toEqual([PODCUT, POD]);
    // The cabin whole: the hull round it is bigger than the pick, and no neighbor left behind.
    expect(t.shown.withAlong([FLOOR!, BUNK!])).toEqual([SPACE, FLOOR, BUNK]);
    expect(t.shown.withAlong([BUNK!])).toEqual([BUNK]);
    // The hull goes with what nothing else touches; the walked spaces stay with their rooms.
    expect(sorted(t.shown.withAlong([HULL!]))).toEqual([HULL, CLEAR, CUT]);
    expect(sorted(t.shown.withAlong([HULL!, FLOOR!, BUNK!, CARGO!, POD!]))).toEqual(ALL);
  });

  it('a room taken whole takes its own by the name of its group, whatever it touches', () => {
    let d = api.newDesign('spacecraft', 'Two rooms');
    for (const e of [api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }), api.addRoom({ box: [[20, 0, 0], [40, 16, 12]] }, { name: 'Hold' }), mesh('Mesh', [15, 2, 0], [25, 6, 3])]) d = api.applyEdit(d, e).design;
    const t = rig(d);
    const of = (g: string, seen: boolean): number[] => d.parts.filter((p) => p.header.group === g && t.shown.outOfSight().has(p.id) !== seen).map((p) => p.id);
    expect(of('Bridge', false).length).toBeGreaterThan(0);
    // The crate stands in both rooms and stays.
    expect(sorted(t.shown.withAlong(of('Bridge', true)))).toEqual(sorted([...of('Bridge', true), ...of('Bridge', false)]));
  });

  it('a hidden or locked part left behind keeps what touches it', () => {
    const t = rig(ship(api.setPartFlags([BUNK!], { hidden: true })));
    expect(t.shown.withAlong([FLOOR!])).toEqual([FLOOR]);
  });

  it('Invert takes the rest with what belongs to it, and twice gives the first pick back', () => {
    const t = rig();
    t.selection.set([POD!]);
    t.run('select.invert');
    expect(sorted(t.selection.ids)).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
    t.run('select.invert');
    expect(sorted(t.selection.ids)).toEqual([POD, PODCUT]);
  });

  it('a part taken out of the pick takes its own with it, and a click takes only what is seen', () => {
    const t = rig();
    t.run('select.all');
    t.selection.shiftClick(POD!);
    expect(sorted(t.selection.ids)).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
    t.selection.click(POD!);
    expect(t.selection.ids).toEqual([POD]);
    // A new pick that isn't a smaller one keeps what it holds: copies put down beside their originals.
    t.selection.set([HULL!, SPACE!]);
    expect(t.selection.ids).toEqual([HULL, SPACE]);
  });

  it('by boxes: a part against the pick only by its wall goes along, one that sticks out of it stays while anything is near', () => {
    const boxes = new Map([[1, box([0, 0, 0], [10, 10, 1])], [2, box([10, 0, 0], [20, 10, 10])], [3, box([-50, -50, -50], [50, 50, 50])], [7, box([0, 0, 1], [10, 10, 9])], [8, box([0, 0, 0], [30, 1, 0])]]);
    expect(goAlong([7, 8], [1], [2, 3], boxes)).toEqual([7]); // higher than the pick, and 2 only lies against it
    expect(goAlong([7, 8], [1, 2, 3], [], boxes)).toEqual([7, 8]);
    expect(goAlong([7], [], [1], boxes)).toEqual([]);
    expect(leftInside([7, 8], [3], [1, 2], boxes)).toEqual([7, 8]);
  });

  it('the list: a range over every row takes what the filter fits and the list leaves out', () => {
    const d = ship();
    const out = new Set(gameKinds(d, api.EMPTY_COMPANION).keys());
    const rows = outlinerRows(d, api.EMPTY_COMPANION, { ids: [], active: null }, 'Hull', undefined, out);
    expect(rows.map((r) => r.id)).toEqual([HULL, POD]);
    const take = (from: number, to: number, filter = 'Hull', of = rows): number[] => rangeUnlisted(d, api.EMPTY_COMPANION, of, filter, out, from, to);
    expect(take(HULL!, POD!)).toEqual([CLEAR, CUT, PODCUT]);
    expect(take(POD!, HULL!)).toEqual([CLEAR, CUT, PODCUT]);
    const every = outlinerRows(d, api.EMPTY_COMPANION, { ids: [], active: null }, '', undefined, out);
    expect(take(HULL!, CARGO!, '', every)).toEqual([]);
  });

  it('Select Linked tells of see-through hull on the same material', () => {
    const t = rig();
    const c = linkedChoices(t.design(), HULL!, t.shown.unpickable(), t.shown.clearHull())[0]!;
    expect(c.parts).not.toContain(CLEAR);
    expect(c.unseen).toEqual([CLEAR]);
  });
});

describe('what stays behind is said', () => {
  it('after a move of the hull alone, counting only what stayed; nothing for the whole ship, or for a step that failed', () => {
    const t = rig();
    const by = api.translation([0, 0, 5]);
    const hull = t.shown.watchLeft([HULL!]);
    expect(hull(), 'no step came').toBeNull();
    t.step([api.transformParts([HULL!, CUT!], by)]);
    expect(hull()).toBe(TEXT.interior.gameParts.left(3, 'changed', false)); // the see-through hull and the two walked spaces
    t.run('select.all');
    const whole = t.shown.watchLeft(t.selection.ids);
    t.step([api.transformParts(t.selection.ids, by)]);
    expect(whole()).toBeNull();
    expect(t.shown.watchLeft([POD!], 'copied')()).toBe(TEXT.interior.gameParts.left(1, 'copied', false));
    t.turn(true);
    expect(t.shown.watchLeft([POD!], 'copied')()).toBeNull();
  });
});

describe('the middle of a pick', () => {
  it('is the same with the switch off and on, and a typed Location puts it there', () => {
    const t = rig(ship(mesh('HullVoid', [0, 100, 0], [10, 140, 10])));
    t.run('select.all');
    const off = locationOf(t.scene.pickBox(t.selection.ids)!);
    expect(off[1]).toBeCloseTo(50, 5); // from -40 to the far cut's 140
    t.turn(true);
    expect(locationOf(t.scene.pickBox(t.selection.ids)!)).toEqual(off);
    t.turn(false);
    const ids = [...t.selection.ids];
    const undrawn = ids.filter((id) => !t.scene.drawsItself(id));
    const { edits } = partEntries(t.design(), ids, [{ field: { kind: 'location', axis: 1 }, text: '0' }], 'ft', undrawn);
    t.step(edits);
    expect(locationOf(t.scene.pickBox(ids)!)[1]).toBeCloseTo(0, 4);
    expect(ownBox(t.design(), SPACE!)!.min[1]).toBeCloseTo(-40, 4);
  });

  it('a path counts by its ends, and copies of what is out of sight are not drawn', () => {
    const t = rig(ship(api.addPartOfType('PathWalk', { from: [0, 0, 0], to: [0, 0, 90] } as never)));
    const path = t.design().parts.at(-1)!.id;
    expect(ownBox(t.design(), path)!.max[2]).toBeCloseTo(90, 5);
    t.scene.setCopyPreview([HULL!, CLEAR!, SPACE!], api.translation([1, 0, 0]));
    expect(t.scene.copyCount).toBe(1);
  });
});

describe('a see-through hull with a surface effect', () => {
  it('is no game part: the effect is seen', () => {
    const lit = ship(api.setFaceAttributes(CLEAR!, 'all' as never, { surfaceEffect: 1 } as never));
    expect(gameKinds(ship(), api.EMPTY_COMPANION).get(CLEAR!)).toBe('clearHull');
    expect(gameKinds(lit, api.EMPTY_COMPANION).has(CLEAR!)).toBe(false);
  });
});

describe('landing gear with its pieces out', () => {
  it('is drawn by nothing and goes along with nothing, so deleting the pieces leaves the gear', () => {
    const out = { ...api.EMPTY_COMPANION, folding: { [BUNK!]: { out: [{ piece: 1 }] } } } as unknown as api.Companion;
    const t = rig(ship(), out);
    expect(t.shown.outOfSight().has(BUNK!)).toBe(true);
    expect(t.shown.along(ALL.filter((id) => id !== BUNK))).not.toContain(BUNK);
  });
});

describe('panel lines over two hulls', () => {
  it('come back when the second of their hidden hulls is shown', async () => {
    const over = [20, 25].flatMap((x) => (api.box([x, 1, 4], [x + 1, 2, 4.02]) as api.Face[]).filter((f) => f.tris.every((tri) => tri.every((c) => c.pos[2] > 4.01))));
    const t = rig(ship(api.addPartOfType('Hull', { faces: api.box([20, 0, 0], [23, 4, 4]) }), api.addPartOfType('Hull', { faces: api.box([23, 0, 0], [28, 4, 4]) }), api.addPartOfType('Mesh', { faces: over })));
    const [a, b, lines] = [11, 12, 13];
    const things = new Things(() => ({ design: t.design(), companion: api.EMPTY_COMPANION }));
    const flags = new ShownParts({ host: () => ({ design: t.design(), companion: api.EMPTY_COMPANION, edit: async (_l: string, edits: readonly api.Edit[]) => t.step(edits) }) as unknown as DocumentHost, pane: { scene: t.scene, selection: t.selection, things } as unknown as ShownView, status: () => undefined });
    flags.flagAll([a], 'hidden', true);
    await new Promise((r) => setTimeout(r, 0));
    flags.flagAll([b], 'hidden', true);
    await new Promise((r) => setTimeout(r, 0));
    flags.flagAll([a], 'hidden', false);
    await new Promise((r) => setTimeout(r, 0));
    expect(rowOf(t.design(), lines)!.hidden).toBe(true);
    flags.flagAll([b], 'hidden', false);
    await new Promise((r) => setTimeout(r, 0));
    expect(rowOf(t.design(), lines)!.hidden).toBe(false);
  });
});
