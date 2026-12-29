// SPDX-License-Identifier: MIT
import { describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { roomRows } from '../../app/src/worker/interior/rooms';
import { SENDS } from '../src/tools/room-tool';
import { roomTools } from '../src/tools/rooms';

describe('room-part api builders and MCP tools', () => {
  it('builds setPartRoom, regenerateInnerWalls, and detachRoomPart edits matching op table', () => {
    expect(api.setPartRoom([4, 5], 'room-2')).toEqual({ op: 'setPartRoom', args: [[4, 5], 'room-2'] });
    expect(api.setPartRoom([4], null)).toEqual({ op: 'setPartRoom', args: [[4], null] });
    expect(api.regenerateInnerWalls('room-1')).toEqual({ op: 'regenerateInnerWalls', args: ['room-1'] });
    expect(api.regenerateInnerWalls('room-1', { hull: 7 })).toEqual({ op: 'regenerateInnerWalls', args: ['room-1', { hull: 7 }] });
    expect(api.detachRoomPart('room-1', 4)).toEqual({ op: 'detachRoomPart', args: ['room-1', 4] });
  });

  it('registers set_part_room and regenerate_inner_walls MCP tools with null/integer schema and TOOL_OF', () => {
    const names = roomTools.map((t) => t.name);
    expect(names).toContain('set_part_room');
    expect(names).toContain('regenerate_inner_walls');
    const setTool = roomTools.find((t) => t.name === 'set_part_room')!;
    const roomSchema = setTool.inputSchema.properties?.room as { anyOf?: readonly { type?: string }[] } | undefined;
    const types = (roomSchema?.anyOf ?? []).map((s) => s.type);
    expect(types).toContain('string');
    expect(types).toContain('integer');
    expect(types).toContain('null');
    expect(SENDS).toContain('set_part_room');
    expect(SENDS).toContain('regenerate_inner_walls');
  });

  it('populates lightweight RoomListRow fields without calling ownedStates and executes new ops on rebuilt WASM', () => {
    const spy = vi.spyOn(api, 'ownedStates');
    const doc = new api.DesignDocument(api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0]);
    doc.apply(api.commandOfEdits([
      api.addPartOfType('Hull', { faces: api.shapeFaces('box', [[-30, -20, -15], [30, 20, 15]]) as api.Face[] }),
    ], 'Hull'));
    const hull = doc.design.parts[0]!.id;
    doc.apply(api.commandOfEdits([api.makeRoom({ inside: hull }, { name: 'Cabin' })], 'Cabin'));
    doc.apply(api.commandOfEdits([api.setRoom('room-1', { innerWalls: true })], 'Inner walls'));
    spy.mockClear();

    const rows = roomRows({ design: doc.design, companion: doc.companion }, api.roomList(doc.design, doc.companion));
    expect(spy).not.toHaveBeenCalled();
    expect(rows).toHaveLength(1);
    const cabin = rows[0]!;
    expect(cabin.hasInnerWalls).toBe(true);
    expect(cabin.lining.length).toBeGreaterThan(0);
    expect(cabin.walked.length).toBeGreaterThan(0);
    expect(cabin.emptyWalked).toBe(false);
    expect(cabin.hasCustomParts).toBe(false);

    // Execute detachRoomPart and regenerateInnerWalls against the rebuilt WASM.
    const liningId = cabin.lining[0]!;
    doc.apply(api.commandOfEdits([api.detachRoomPart('room-1', liningId)], 'Detach'));
    const rowsAfterDetach = roomRows({ design: doc.design, companion: doc.companion }, api.roomList(doc.design, doc.companion));
    expect(rowsAfterDetach[0]!.hasCustomParts).toBe(true);

    doc.apply(api.commandOfEdits([api.regenerateInnerWalls('room-1')], 'Regenerate'));
    const rowsAfterRegen = roomRows({ design: doc.design, companion: doc.companion }, api.roomList(doc.design, doc.companion));
    expect(rowsAfterRegen[0]!.hasCustomParts).toBe(false);

    // Execute setPartRoom to move the lining mesh to a second room.
    doc.apply(api.commandOfEdits([api.makeRoom({ starter: 'box', size: [10, 10, 10], frame: [1, 0, 0, 60, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] }, { name: 'Bay' })], 'Bay'));
    doc.apply(api.commandOfEdits([api.setPartRoom([liningId], 'room-2')], 'Move'));
    const movedPart = api.getPart(doc.design, liningId);
    expect(movedPart).toBeTruthy();
    spy.mockRestore();
  });
});
