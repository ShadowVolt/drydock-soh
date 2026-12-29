// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { InteriorState, type InteriorChange } from '../src/renderer/interior/state';
import { roomToEdit } from '../src/renderer/interior/hands/edit-room';
import { walkedHandles, walkedMoveEdit } from '../src/renderer/interior/hands/walked-grips';
import type { RoomListRow } from '../src/shared/interior-protocol';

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

describe('InteriorState persistent insideRoom scope', () => {
  it('enters, notifies, leaves, and clears when room disappears from view', () => {
    const state = new InteriorState({ host: () => ({} as never) });
    const events: string[] = [];
    state.onChange((what: ReadonlySet<InteriorChange>) => events.push([...what].join(',')));

    state.enterRoom('room-1');
    expect(state.insideRoom).toBe('room-1');
    expect(events).toContain('insideRoom');

    state.leaveRoom();
    expect(state.insideRoom).toBeNull();

    state.enterRoom('room-1');
    // Setting a view without room-1 clears insideRoom automatically.
    (state as unknown as { viewNow: { rooms: readonly RoomListRow[] } }).viewNow = { rooms: [] };
    state.syncInsideRoom();
    expect(state.insideRoom).toBeNull();
  });
});

describe('roomToEdit lifts staysWithHull refusal for Hull Interior RoomVoid', () => {
  it('returns the RoomVoid part id instead of refusing with t.hull', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0]);
    doc.apply(api.commandOfEdits([
      api.addPartOfType('Hull', { faces: api.shapeFaces('box', [[-30, -20, -15], [30, 20, 15]]) as api.Face[] }),
    ], 'Hull'));
    const hull = doc.design.parts[0]!.id;
    doc.apply(api.commandOfEdits([api.makeRoom({ inside: hull }, { name: 'Cabin' })], 'Cabin'));
    const rec = doc.companion.rooms!.rooms['room-1']!;
    const voidId = rec.parts.find((p) => p.job === 'walked' && p.part !== null)!.part!;

    const d = {
      state: {
        activeRoom: 'room-1',
        row: () => makeRoomRow({ id: 'room-1', name: 'Cabin', walked: [voidId] }),
      },
      host: () => ({ design: doc.design, companion: doc.companion }),
    } as unknown as Parameters<typeof roomToEdit>[0];

    const res = roomToEdit(d);
    expect(res).toEqual({ part: voidId });
  });
});

describe('WalkedGrips lightweight object-mode handles', () => {
  it('exposes face-center and vertex handles for a selected Hull Interior RoomVoid and commits moveElements', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft') as unknown as ConstructorParameters<typeof api.DesignDocument>[0]);
    doc.apply(api.commandOfEdits([
      api.addPartOfType('Hull', { faces: api.shapeFaces('box', [[-30, -20, -15], [30, 20, 15]]) as api.Face[] }),
    ], 'Hull'));
    const hull = doc.design.parts[0]!.id;
    doc.apply(api.commandOfEdits([api.makeRoom({ inside: hull }, { name: 'Cabin' })], 'Cabin'));
    const voidId = doc.companion.rooms!.rooms['room-1']!.parts.find((p) => p.job === 'walked' && p.part !== null)!.part!;

    const handles = walkedHandles(doc.design, doc.companion, voidId);
    expect(handles.length).toBeGreaterThan(0);
    expect(handles.some((h) => h.kind === 'face')).toBe(true);
    expect(handles.some((h) => h.kind === 'vertex')).toBe(true);

    const edit = walkedMoveEdit(voidId, handles[0]!, [1.5, 0, 0]);
    expect(edit.op).toBe('moveElements');
    expect(edit.args[0]).toBe(voidId);
  });
});
