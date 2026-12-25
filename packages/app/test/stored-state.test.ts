// SPDX-License-Identifier: MIT
// The Stored row's helpers (renderer/model/stored-state.ts): the states a door or landing gear stores, by the game's
// names; the note on what Finalize leaves; and the one setPartState step a pick makes.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { boxFaces, withStateMeshes } from '../../../tools/test/parts';
import { finalizeNote, runStore, storedOptions, storeStep } from '../src/renderer/model/stored-state';
import { TEXT } from '../src/shared/text';

const W = 38 / 12;

/** Bridge and Hold 1.5 ft apart with addDoorBetween's door between them: 11 stored states, stored Closed. */
function builderDoor(): { d: api.Design; id: number } {
  let d = api.applyEdits(api.newDesign('spacecraft', 'Doors'), [
    api.addRoom({ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }),
    api.addRoom({ box: [[21.5, 0, 0], [41.5, 16, 12]] }, { name: 'Hold' }),
  ]).design;
  const room = (g: string): number => d.parts.find((p) => api.partTypeName(p.type) === 'Room' && p.header.group === g)!.id;
  d = api.applyEdits(d, [api.addDoorBetween(room('Bridge'), room('Hold'), { center: [20.75, 6 + W / 2, 4] })]).design;
  return { d, id: d.parts.find((p) => api.partTypeName(p.type) === 'Door')!.id };
}

/** New landing gear beside the builder door's rooms. */
function withGear(d0: api.Design): { d: api.Design; id: number } {
  const d = api.applyEdits(d0, [api.addLandingGear(api.box([0, -4, 0], [1, -3, 3]))]).design;
  return { d, id: d.parts.find((p) => p.type === api.PART_TYPES.LandingGear)!.id };
}

/** Part `id` storing exactly `states` (a box each), then stored in `current`. */
function storing(d0: api.Design, id: number, states: readonly number[], current: number): api.Design {
  const p = api.getPart(d0, id)!;
  const part = withStateMeshes(p, states.map((s) => ({ state: s, faces: boxFaces([0, s, 0], [0.5, s + 3, 6]) })));
  const d = { ...d0, parts: d0.parts.map((x) => (x.id === id ? (part as unknown as api.Part) : x)) } as api.Design;
  return api.applyEdit(d, api.setPartState(id, current)).design;
}

describe('stored-state', () => {
  it("storedOptions lists every stored state by the game's name, a door's stuck and locked ones included", () => {
    const { d: d0, id } = builderDoor();
    const d = storing(d0, id, [0, 5, 10, 13], 0);
    const opts = storedOptions(api.storedStates(d, id)!);
    expect(opts.map((o) => o.value)).toEqual([0, 5, 10, 13]);
    expect(opts.map((o) => o.label)).toEqual([TEXT.door.stateName(0), TEXT.door.stateName(5), TEXT.door.stateName(10), TEXT.door.stateName(13)]);
  });

  it('storedOptions names gear states in gear words', () => {
    const { d, id } = withGear(api.newDesign('spacecraft', 'Gear'));
    expect(storedOptions(api.storedStates(d, id)!)).toEqual([
      { value: 0, label: TEXT.gear.stateName(0) },
      { value: 10, label: TEXT.gear.stateName(10) },
    ]);
    expect(TEXT.gear.stateName(12)).not.toBe(TEXT.door.stateName(12));
  });

  it('finalizeNote says what Finalize stores, only when it differs', () => {
    const { d: d0, id } = builderDoor();
    expect(finalizeNote(api.storedStates(storing(d0, id, [0, 5, 10, 13], 5), id)!)).toBe(TEXT.door.finalizedAs(TEXT.door.stateName(0)));
    expect(finalizeNote(api.storedStates(storing(d0, id, [0, 5, 10, 13], 10), id)!)).toBeNull();
    const g = withGear(api.newDesign('spacecraft', 'Gear'));
    expect(finalizeNote(api.storedStates(storing(g.d, g.id, [0, 10, 12], 12), g.id)!)).toBe(TEXT.gear.finalizedAs(TEXT.gear.stateName(0)));
  });

  it('storeStep is one setPartState edit named for the kind, and null for the state already stored', () => {
    const { d: d0, id } = builderDoor();
    const { d, id: gear } = withGear(d0);
    const step = storeStep(d, id, 10)!;
    expect(step.label).toBe(TEXT.door.storeStep);
    const after = api.applyEdit(d, step.edit).design;
    expect(api.storedStates(after, id)!.current).toBe(10);
    // Only the door's state byte changes: every other part keeps its bytes.
    const bytes = (x: api.Design, pid: number): unknown => structuredClone(api.getPart(x, pid));
    for (const p of d.parts) if (p.id !== id) expect(bytes(after, p.id), `part ${p.id}`).toEqual(bytes(d, p.id));
    const before = api.getPart(d, id)!;
    const now = api.getPart(after, id)!;
    expect(now.faces).toEqual(before.faces);
    expect(now.header).toEqual(before.header);
    // The body differs only in its first byte, the stored state.
    expect(Array.from(now.body!.slice(1))).toEqual(Array.from(before.body!.slice(1)));
    expect([before.body![0], now.body![0]]).toEqual([0, 10]);
    expect(storeStep(d, id, 0)).toBeNull();
    // New gear is stored Extended.
    expect(storeStep(d, gear, 0)).toBeNull();
    const g = storeStep(d, gear, 10)!;
    expect(g.label).toBe(TEXT.gear.storeStep);
    expect(api.storedStates(api.applyEdit(d, g.edit).design, gear)!.current).toBe(10);
  });

  it('a stored state with no mesh (a file stored in a state it has no mesh for) still shows, named and marked so', () => {
    const { d: d0, id } = builderDoor();
    const d = storing(d0, id, [0, 5, 10], 5);
    const s = { ...api.storedStates(d, id)!, current: 12 };
    const opts = storedOptions(s);
    expect(opts.map((o) => o.value)).toEqual([0, 5, 10, 12]);
    expect(opts.at(-1)!.label).toBe(TEXT.door.noMesh(TEXT.door.stateName(12)));
    const g = withGear(api.newDesign('spacecraft', 'Gear'));
    const gs = { ...api.storedStates(g.d, g.id)!, current: 13 };
    expect(storedOptions(gs).at(-1)).toEqual({ value: 13, label: TEXT.gear.noMesh(TEXT.gear.stateName(13)) });
  });

  it('runStore runs the step, swallows a rejection (the step reports its own), and redraws after either way', async () => {
    const seen: string[] = [];
    await runStore(() => Promise.reject(new Error('refused')), 10, () => seen.push('after'));
    await runStore((s) => void seen.push(`ran ${s}`), 0, () => seen.push('after'));
    expect(seen).toEqual(['after', 'ran 0', 'after']);
  });
});
