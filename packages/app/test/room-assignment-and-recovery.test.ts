// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { RoomRow } from '../src/renderer/view/room-row';
import { deleteRooms } from '../src/renderer/interior/delete-rooms';
import { TEXT } from '../src/shared/text';
import type { RoomListRow } from '../src/shared/interior-protocol';
import { installFakeDom } from './helpers/fake-dom';

function makeRoomRow(overrides: Partial<RoomListRow> & { id: string; name: string }): RoomListRow {
  return {
    key: overrides.id,
    parts: [],
    kind: 'room',
    floorFt: 0,
    maybeCorridor: false,
    platform: false,
    within: null,
    own: [],
    contents: [],
    worst: null,
    apart: null,
    plan: null,
    lining: [],
    walked: [],
    lights: [],
    emptyWalked: false,
    hasInnerWalls: false,
    hasCustomParts: false,
    ...overrides,
  };
}

describe('RoomRow assignment dropdown', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => {
    dom.restore();
  });

  it('shows current room, Mixed on multi-select, hides for Hull/RoomVoid/Room, and calls onAssign', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0]);
    doc.apply(api.commandOfEdits([
      api.addPartOfType('Hull', { faces: api.shapeFaces('box', [[-30, -20, -15], [30, 20, 15]]) as api.Face[] }),
    ], 'Hull'));
    const hull = doc.design.parts[0]!.id;
    doc.apply(api.commandOfEdits([api.makeRoom({ inside: hull }, { name: 'Cockpit' })], 'Cockpit'));
    doc.apply(api.commandOfEdits([api.makeRoom({ starter: 'box', size: [10, 10, 10], frame: [1, 0, 0, 60, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] }, { name: 'Bay' })], 'Bay'));
    doc.apply(api.commandOfEdits([api.addPartOfType('Mesh', { faces: api.shapeFaces('box', [[0, 0, 0], [2, 2, 2]]) as api.Face[] })], 'M1'));
    doc.apply(api.commandOfEdits([api.addPartOfType('Mesh', { faces: api.shapeFaces('box', [[4, 0, 0], [6, 2, 2]]) as api.Face[] })], 'M2'));
    const meshes = doc.design.parts.filter((p) => p.type === api.PART_TYPES.Mesh).map((p) => p.id);
    doc.apply(api.commandOfEdits([api.setPartRoom([meshes[0]!], 'room-1')], 'Assign M1'));
    doc.apply(api.commandOfEdits([api.setPartRoom([meshes[1]!], 'room-2')], 'Assign M2'));

    const onAssign = vi.fn();
    const row = new RoomRow({
      host: () => ({ design: doc.design, companion: doc.companion }),
      rooms: () => [makeRoomRow({ id: 'room-1', name: 'Cockpit' }), makeRoomRow({ id: 'room-2', name: 'Bay' })],
      onAssign,
    });

    // Ineligible Hull hides the row.
    row.show([hull]);
    expect(row.element.hidden).toBe(true);

    // Single eligible Mesh shows Cockpit.
    row.show([meshes[0]!]);
    expect(row.element.hidden).toBe(false);
    expect(row.currentValue).toBe('room-1');

    // Multi-select spanning Cockpit + Bay shows Mixed.
    row.show([meshes[0]!, meshes[1]!]);
    expect(row.currentValue).toBe('__mixed__');

    // Selecting None calls onAssign(ids, null).
    row.choose('');
    expect(onAssign).toHaveBeenCalledWith([meshes[0]!, meshes[1]!], null);
  });

  it('does not match a tracked room by display name when its gameGroup drifted', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0]);
    doc.apply(api.commandOfEdits([
      api.addPartOfType('Hull', { faces: api.shapeFaces('box', [[-30, -20, -15], [30, 20, 15]]) as api.Face[] }),
    ], 'Hull'));
    const hull = doc.design.parts[0]!.id;
    doc.apply(api.commandOfEdits([api.makeRoom({ inside: hull }, { name: 'Room 1' })], 'Room 1'));
    doc.apply(api.commandOfEdits([api.addPartOfType('Mesh', { faces: api.shapeFaces('box', [[0, 0, 0], [2, 2, 2]]) as api.Face[] }, {}, { group: 'Room 1' })], 'Stale Mesh'));
    const meshId = doc.design.parts.filter((p) => p.type === api.PART_TYPES.Mesh).map((p) => p.id).pop()!;

    // Simulate a drifted room where name is 'Room 1' but companion/game group is 'Room 3'.
    const comp = structuredClone(doc.companion) as { rooms?: { rooms: Record<string, { light: { group: string }[] }> } };
    if (comp.rooms?.rooms['room-1']?.light[0]) comp.rooms.rooms['room-1'].light[0].group = 'Room 3';

    const row = new RoomRow({
      host: () => ({ design: doc.design, companion: comp as api.Companion }),
      rooms: () => [makeRoomRow({ id: 'room-1', name: 'Room 1', gameGroup: 'Room 3' })],
      onAssign: vi.fn(),
    });
    row.show([meshId]);
    expect(row.currentValue).toBe('');
  });
});

describe('deleteRooms 3-button prompt for inner walls or custom parts', () => {
  it('prompts Delete Room & Parts / Delete Room Only (Keep Meshes) / Cancel when hasInnerWalls is true', async () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0]);
    doc.apply(api.commandOfEdits([
      api.addPartOfType('Hull', { faces: api.shapeFaces('box', [[-30, -20, -15], [30, 20, 15]]) as api.Face[] }),
    ], 'Hull'));
    const hull = doc.design.parts[0]!.id;
    doc.apply(api.commandOfEdits([api.makeRoom({ inside: hull }, { name: 'Cabin' })], 'Cabin'));
    doc.apply(api.commandOfEdits([api.setRoom('room-1', { innerWalls: true })], 'Inner walls'));
    const roomRow = makeRoomRow({ id: 'room-1', name: 'Cabin', hasInnerWalls: true, hasCustomParts: false });

    const ask = vi.fn().mockResolvedValue(1); // Delete Room Only (Keep Meshes)
    (globalThis as unknown as { window: unknown }).window = {
      drydock: {
        ask,
        onSettings: vi.fn(),
        settings: vi.fn().mockResolvedValue({}),
      },
    };
    const edit = vi.fn().mockResolvedValue({ ok: true, notes: [], warnings: [] });
    const status = vi.fn();

    const host = {
      design: doc.design,
      companion: doc.companion,
      mark: 1,
      edit,
      preview: vi.fn(),
      interior: vi.fn(),
    };
    const deps = {
      state: {
        rooms: ['room-1'],
        row: (id: string) => (id === 'room-1' ? roomRow : undefined),
        pickRooms: vi.fn(),
        pickLink: vi.fn(),
        setSpace: vi.fn(),
      },
      host: () => host,
      ctx: {
        status,
        selection: { ids: [], clear: vi.fn() },
        view: { mode: 'object', edit: { active: false, leave: vi.fn() } },
        session: { host },
      },
    } as unknown as Parameters<typeof deleteRooms>[0];

    await deleteRooms(deps);
    expect(ask).toHaveBeenCalledTimes(1);
    const arg = ask.mock.calls[0]![0] as { buttons: string[]; cancelId: number };
    expect(arg.buttons).toEqual([
      TEXT.interior.deleteRooms.deleteRoomAndParts,
      TEXT.interior.deleteRooms.deleteRoomOnlyKeepMeshes,
      TEXT.interior.deleteRooms.cancel,
    ]);
    expect(arg.cancelId).toBe(2);
    // Choice 1 = Keep Meshes => removeRoom with { parts: false }
    expect(edit).toHaveBeenCalledTimes(1);
    const edits = edit.mock.calls[0]![1] as api.Edit[];
    expect(edits[0]).toEqual(api.removeRoom('room-1', { parts: false }));
  });
});
