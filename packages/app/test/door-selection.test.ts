// SPDX-License-Identifier: MIT
// What the selection is to the Door menu (renderer/model/door-selection.ts doorSelection): leaf parts a door can be made
// of, one door, one lift door, or none of those, with the reason Make Door can't run. The menu, F3 and the action all
// read it (the one enabled rule).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { doorSelection } from '../src/renderer/model/door-selection';
import { partWords } from '../src/renderer/view/part-names';
import { TEXT } from '../src/shared/text';

/** A design with a Mesh (1), a Hull (2), a door (3), a lift door (4), a Room with its void (5, 6) and an empty Mesh (7). */
function design(): { d: api.Design; mesh: number; hull: number; door: number; lift: number; room: number; roomVoid: number } {
  const d = api.applyEdits(api.newDesign('spacecraft', 'Doors'), [
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [0.5, 3, 6]) }),
    api.addPartOfType('Hull', { faces: api.box([10, 0, 0], [10.5, 3, 6]) }),
    api.addDoor(api.box([20, 0, 0], [20.5, 3, 6])),
    api.addDoor(api.box([30, 0, 0], [30.5, 3, 6]), { access: 2 }),
    api.addRoom({ box: [[40, 0, 0], [60, 16, 12]] }, { name: 'Bridge' }),
  ]).design;
  const id = (type: string): number => d.parts.find((p) => api.partTypeName(p.type) === type)!.id;
  const doors = d.parts.filter((p) => api.partTypeName(p.type) === 'Door').map((p) => p.id);
  return { d, mesh: id('Mesh'), hull: id('Hull'), door: doors[0]!, lift: doors[1]!, room: id('Room'), roomVoid: id('RoomVoid') };
}

describe('doorSelection', () => {
  it('one Mesh is leaves; one door is door; a lift door is liftDoor; a Room, a void, a door and a Mesh, a linked copy, live symmetry, nothing are none with TEXT.door reasons', () => {
    const { d, mesh, hull, door, lift, room, roomVoid } = design();
    const c = api.EMPTY_COMPANION;
    const label = (id: number): string => partWords(d, c, id)!;
    expect(doorSelection(d, c, [mesh])).toEqual({ kind: 'leaves', why: null });
    expect(doorSelection(d, c, [mesh, hull])).toEqual({ kind: 'leaves', why: null });
    expect(doorSelection(d, c, [door])).toEqual({ kind: 'door', why: TEXT.door.isDoor });
    expect(doorSelection(d, c, [lift])).toEqual({ kind: 'liftDoor', why: TEXT.door.isLiftDoor });
    expect(doorSelection(d, c, [room])).toEqual({ kind: 'none', why: TEXT.door.notLeaf(label(room)) });
    expect(doorSelection(d, c, [roomVoid])).toEqual({ kind: 'none', why: TEXT.door.notLeaf(label(roomVoid)) });
    expect(doorSelection(d, c, [mesh, door])).toEqual({ kind: 'none', why: TEXT.door.doorAmong(label(door)) });
    expect(doorSelection(d, c, [])).toEqual({ kind: 'none', why: TEXT.door.nothingSelected });
    const linked = { ...c, links: { 'link-1': { parts: [{ id: mesh, matrix: api.identity() }, { id: hull, matrix: api.identity() }] } } };
    expect(doorSelection(d, linked, [mesh])).toEqual({ kind: 'none', why: TEXT.door.linked(label(mesh)) });
    const sym = { ...c, symmetry: { [String(hull)]: { axis: 'y' as const, at: 0, keep: 'positive' as const } } };
    expect(doorSelection(d, sym, [mesh, hull])).toEqual({ kind: 'none', why: TEXT.door.symmetry(label(hull)) });
    // A part no longer in the design (an undo took it) is no leaf.
    expect(doorSelection(d, c, [999]).kind).toBe('none');
  });

  it("a Mesh with no faces is no leaf, and the part's display name is in the reason", () => {
    const { d, mesh } = design();
    const empty = { ...d, parts: d.parts.map((p) => (p.id === mesh ? { ...p, faces: [] } : p)) } as api.Design;
    const c = { ...api.EMPTY_COMPANION, names: { [String(mesh)]: 'Hatch cover' } };
    const s = doorSelection(empty, c, [mesh]);
    expect(s.kind).toBe('none');
    expect(s.why).toBe(TEXT.door.notLeaf(partWords(empty, c, mesh)!));
    expect(s.why).toContain('Hatch cover');
  });
});
