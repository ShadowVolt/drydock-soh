// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { RoomListRow } from '../src/shared/interior-protocol';
import { buildSceneTree, isEligibleForRoom, type ScenePartInfo } from '../src/renderer/outliner/tree';
import { SceneOutliner, inRoomPartLabel } from '../src/renderer/outliner/scene-outliner';
import { scenePartsOf } from '../src/renderer/outliner/scene-parts';
import { installFakeDom } from './helpers/fake-dom';

function makeRoom(overrides: Partial<RoomListRow> & { id: string; name: string }): RoomListRow {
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

function makePart(id: number, typeName: string, label: string, extra?: Partial<ScenePartInfo>): ScenePartInfo {
  return {
    id,
    type: api.PART_TYPES[typeName as keyof typeof api.PART_TYPES] ?? api.PART_TYPES.Mesh,
    typeName,
    label,
    group: '',
    hidden: false,
    locked: false,
    gameKind: null,
    searchText: `${label} ${typeName}`.toLowerCase(),
    ...extra,
  };
}

describe('buildSceneTree', () => {
  it('orders rooms highest floor first with nested platforms, then groups, then standalone parts', () => {
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Lower Deck', floorFt: 0, own: [2], contents: [2] }),
      makeRoom({ id: 'room-2', name: 'Upper Deck', floorFt: 12, own: [3], contents: [3] }),
      makeRoom({ id: 'room-3', name: 'Bridge Stage', floorFt: 16, platform: true, within: 'room-2', own: [4], contents: [4] }),
    ];
    const parts = [
      makePart(1, 'Hull', 'Hull #1'),
      makePart(2, 'RoomVoid', 'Void #2', { gameKind: 'walked' }),
      makePart(3, 'RoomVoid', 'Void #3', { gameKind: 'walked' }),
      makePart(4, 'RoomVoid', 'Void #4', { gameKind: 'walked' }),
      makePart(5, 'Mesh', 'Fin #5'),
      makePart(6, 'Mesh', 'Pod #6'),
    ];
    const rows = buildSceneTree({
      mode: 'interior',
      filter: 'all',
      search: '',
      showGameParts: false,
      sortByCost: false,
      rooms,
      roomGroups: {},
      partGroups: { g1: { name: 'Wing Pod', parts: [6] } },
      parts,
      expanded: new Set(['room-2']),
      ownedByRoom: new Map(),
    });
    const labels = rows.map((r) => r.kind === 'room' ? `R:${r.room.name}@${r.depth}` : r.kind === 'group' ? `G:${r.name}` : r.kind === 'part' ? `P:${r.part.label}@${r.depth}` : r.kind);
    expect(labels.indexOf('R:Upper Deck@0')).toBeLessThan(labels.indexOf('R:Lower Deck@0'));
    expect(labels).toContain('R:Bridge Stage@1');
    expect(labels).toContain('G:Wing Pod');
    expect(labels).toContain('P:Hull #1@0');
    expect(labels).toContain('P:Fin #5@0');
  });

  it('expands room children in predictable order with Auto/Custom badges and filters standalone in Rooms mode', () => {
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Cockpit', lining: [10], walked: [11], lights: [12], own: [10, 11, 12], contents: [10, 11, 12, 13], hasInnerWalls: true }),
    ];
    const parts = [
      makePart(1, 'Hull', 'Hull #1'),
      makePart(10, 'Mesh', 'Mesh #10'),
      makePart(11, 'RoomVoid', 'Void #11', { gameKind: 'walked' }),
      makePart(12, 'Room', 'Room #12'),
      makePart(13, 'Window', 'Window #13'),
    ];
    const owned = new Map([
      ['room-1', [
        { job: 'lining', key: 'lining', part: 10, state: 'follows', painted: false },
        { job: 'walked', key: 'w1', part: 11, state: 'edited', painted: false },
        { job: 'light', key: 'l1', part: 12, state: 'follows', painted: false },
      ] as const],
    ]);
    const rows = buildSceneTree({
      mode: 'interior',
      filter: 'rooms',
      search: '',
      showGameParts: false,
      sortByCost: false,
      rooms,
      roomGroups: {},
      partGroups: {},
      parts,
      expanded: new Set(['room-1']),
      ownedByRoom: owned,
    });
    const childRows = rows.filter((r) => r.kind === 'part' && r.roomId === 'room-1');
    expect(childRows.map((r) => r.kind === 'part' ? `${r.role}:${r.part.id}:${r.badge}` : '')).toEqual([
      'innerWalls:10:auto',
      'walkableSpace:11:custom',
      'light:12:auto',
      'window:13:null',
    ]);
    expect(rows.some((r) => r.kind === 'part' && r.part.id === 1)).toBe(false);
  });

  it('auto-expands ancestors when search matches a child part', () => {
    const rooms = [makeRoom({ id: 'room-1', name: 'Cockpit', contents: [20] })];
    const parts = [makePart(20, 'Mesh', 'Helm Console #20')];
    const rows = buildSceneTree({
      mode: 'model',
      filter: 'all',
      search: 'helm',
      showGameParts: false,
      sortByCost: false,
      rooms,
      roomGroups: {},
      partGroups: {},
      parts,
      expanded: new Set(),
      ownedByRoom: new Map(),
    });
    expect(rows.some((r) => r.kind === 'room' && r.room.id === 'room-1')).toBe(true);
    expect(rows.some((r) => r.kind === 'part' && r.part.id === 20)).toBe(true);
  });

  it('rejects Hull, RoomVoid, and Room markers for room reassignment', () => {
    expect(isEligibleForRoom('Mesh')).toBe(true);
    expect(isEligibleForRoom('Window')).toBe(true);
    expect(isEligibleForRoom('Door')).toBe(true);
    expect(isEligibleForRoom('Hull')).toBe(false);
    expect(isEligibleForRoom('RoomVoid')).toBe(false);
    expect(isEligibleForRoom('Room')).toBe(false);
  });
});

describe('SceneOutliner interactions', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => {
    dom.restore();
  });

  it('picks exact child part, routes Model Delete on Room row, and avoids focus steal on mousedown', async () => {
    const onPickPart = vi.fn();
    const onPickRoom = vi.fn();
    const onDeleteRoom = vi.fn();
    const onDropPartToRoom = vi.fn();
    const requestOwned = vi.fn().mockResolvedValue([
      { job: 'lining', key: 'lining', part: 10, state: 'follows', painted: false },
    ]);
    const rooms = [makeRoom({ id: 'room-1', name: 'Cockpit', lining: [10], own: [10], contents: [10], hasInnerWalls: true })];
    const parts = [makePart(10, 'Mesh', 'Mesh #10'), makePart(1, 'Hull', 'Hull #1')];
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const ol = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => rooms,
      parts: () => parts,
      selectedParts: () => [],
      selectedRooms: () => ['room-1'],
      showGameParts: () => false,
      onPickPart,
      onPickRoom,
      onDeleteRoom,
      onDropPartToRoom,
      requestOwned,
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    // Search input should blur on row click and prevent default on mousedown.
    const chevron = ol.element.querySelector('[data-action="expand"]') as unknown as { fire(t: string, e?: Record<string, unknown>): void; click(): void };
    expect(chevron).toBeTruthy();
    let prevented = false;
    chevron.fire('mousedown', { bubbles: true, cancelable: true, preventDefault: () => { prevented = true; } });
    expect(prevented).toBe(true);
    chevron.click();
    await Promise.resolve();
    expect(requestOwned).toHaveBeenCalledTimes(1);
    expect(requestOwned).toHaveBeenCalledWith('room-1');

    const childRow = ol.element.querySelector('[data-part-id="10"]') as HTMLElement;
    expect(childRow).toBeTruthy();
    childRow.click();
    expect(onPickPart).toHaveBeenCalledWith(10, { ctrl: false, shift: false });
    expect(onPickRoom).not.toHaveBeenCalled();

    (ol.element as unknown as { fire(t: string, e?: Record<string, unknown>): void }).fire('keydown', { key: 'Delete', bubbles: true, preventDefault() {} });
    expect(onDeleteRoom).toHaveBeenCalledWith(['room-1']);

    ol.dispose();
  });

  it('renders user roomGroups as collapsible parent rows and bypasses them when sortByCost is enabled', () => {
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Aft Bay', floorFt: 0 }),
      makeRoom({ id: 'room-2', name: 'Forward Bay', floorFt: 0 }),
    ];
    const rowsCollapsed = buildSceneTree({
      mode: 'interior',
      filter: 'rooms',
      search: '',
      showGameParts: false,
      sortByCost: false,
      rooms,
      roomGroups: { rg1: { name: 'Cargo Deck', parts: [], rooms: ['room-1', 'room-2'] } },
      partGroups: {},
      parts: [],
      expanded: new Set(),
      ownedByRoom: new Map(),
    });
    expect(rowsCollapsed.some((r) => r.kind === 'group' && r.isRoomGroup && r.name === 'Cargo Deck')).toBe(true);
    expect(rowsCollapsed.some((r) => r.kind === 'room')).toBe(false);

    const rowsExpanded = buildSceneTree({
      mode: 'interior',
      filter: 'rooms',
      search: '',
      showGameParts: false,
      sortByCost: false,
      rooms,
      roomGroups: { rg1: { name: 'Cargo Deck', parts: [], rooms: ['room-1', 'room-2'] } },
      partGroups: {},
      parts: [],
      expanded: new Set(['rgroup:rg1']),
      ownedByRoom: new Map(),
    });
    expect(rowsExpanded.filter((r) => r.kind === 'room').map((r) => r.depth)).toEqual([1, 1]);

    const rowsByCost = buildSceneTree({
      mode: 'interior',
      filter: 'rooms',
      search: '',
      showGameParts: false,
      sortByCost: true,
      rooms,
      roomGroups: { rg1: { name: 'Cargo Deck', parts: [], rooms: ['room-1', 'room-2'] } },
      partGroups: {},
      parts: [],
      expanded: new Set(),
      ownedByRoom: new Map(),
      costBytes: new Map([['room-1', 10], ['room-2', 50]]),
    });
    expect(rowsByCost.some((r) => r.kind === 'group')).toBe(false);
    expect(rowsByCost.map((r) => r.kind === 'room' ? r.room.id : '')).toEqual(['room-2', 'room-1']);
  });

  it('memoizes scenePartsOf per (design, companion) reference', () => {
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const a = scenePartsOf({ design, companion });
    const b = scenePartsOf({ design, companion });
    expect(a).toBe(b);
  });

  it('discards stale ensureOwned replies, retries after null, fetches for search-expanded rooms, and wires hover/visiblePartIds/rename', async () => {
    let design = api.newDesign('spacecraft');
    let companion = api.EMPTY_COMPANION;
    let resolveFirst!: (v: readonly { job: 'lining'; key: string; part: number; state: 'follows'; painted: boolean }[] | null) => void;
    const requestOwned = vi.fn()
      .mockImplementationOnce(() => new Promise((r) => { resolveFirst = r; }))
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce([{ job: 'lining', key: 'lining', part: 10, state: 'edited', painted: false }]);
    const onHoverRoom = vi.fn();
    const onRenamePart = vi.fn();
    const onRenameRoom = vi.fn();
    const rooms = [makeRoom({ id: 'room-1', name: 'Cockpit', lining: [10], own: [10], contents: [10], hasInnerWalls: true })];
    const parts = [makePart(10, 'Mesh', 'Helm Console')];

    const ol = new SceneOutliner({
      mode: 'interior',
      host: () => ({ design, companion }),
      rooms: () => rooms,
      parts: () => parts,
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      onHoverRoom,
      onRenamePart,
      onRenameRoom,
      requestOwned,
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    // Search auto-expands room-1 and triggers lazy fetch for visible expanded room.
    const search = ol.element.querySelector('.sol-search') as HTMLInputElement & { fire(t: string): void };
    search.value = 'helm';
    search.fire('input');
    expect(requestOwned).toHaveBeenCalledTimes(1);
    expect(ol.visiblePartIds()).toEqual([10]);

    // Design changes while first request is in flight -> stale response must be discarded.
    design = api.newDesign('spacecraft');
    ol.update();
    resolveFirst([{ job: 'lining', key: 'lining', part: 10, state: 'follows', painted: false }]);
    await Promise.resolve();
    // Second request returned null (failed/stale) -> must NOT cache permanently as [].
    await Promise.resolve();
    expect(requestOwned).toHaveBeenCalledTimes(2);
    ol.update();
    await Promise.resolve();
    expect(requestOwned).toHaveBeenCalledTimes(3);

    // Badge now reflects third response ('edited' -> Custom).
    expect(ol.element.querySelector('.sol-badge-custom')).toBeTruthy();

    // Hover on room row fires onHoverRoom.
    const roomEl = ol.element.querySelector('[data-room-id="room-1"]') as unknown as { fire(t: string, e?: Record<string, unknown>): void };
    roomEl.fire('mouseenter');
    roomEl.fire('mouseleave');
    expect(onHoverRoom).toHaveBeenNthCalledWith(1, 'room-1');
    expect(onHoverRoom).toHaveBeenNthCalledWith(2, null);

    // Double-click rename on room label opens input and commits via onRenameRoom.
    const roomLabel = roomEl as unknown as { querySelector(s: string): { fire(t: string, e?: Record<string, unknown>): void } };
    roomLabel.querySelector('.sol-label').fire('dblclick', { stopPropagation() {} });
    const renameInput = ol.element.querySelector('.sol-rename-input') as HTMLInputElement & { fire(t: string, e?: Record<string, unknown>): void };
    expect(renameInput).toBeTruthy();
    renameInput.value = 'Bridge';
    renameInput.fire('keydown', { key: 'Enter', preventDefault() {}, stopPropagation() {} });
    expect(onRenameRoom).toHaveBeenCalledWith('room-1', 'Bridge');

    ol.dispose();
  });

  it('simplifies in-room child labels, flags mismatched groups, preserves mod tags, and invokes onSyncRoomGroups', () => {
    expect(inRoomPartLabel('Room Void, Room 1 #4 (Room 3)', 'Room 1', 'Room 3', 'walkableSpace')).toBe('Walkable Space #4');
    expect(inRoomPartLabel('Room, Room 1 #5 (Room 3)', 'Room 1', 'Room 3', 'light')).toBe('Light #5');
    expect(inRoomPartLabel('Window, Room 1 #12 (Room 2)', 'Room 1', 'Room 2', 'window')).toBe('Window #12');
    expect(inRoomPartLabel('Mesh, Room 1 2 #3 (Room 3)', 'Room 1', 'Room 3', 'content')).toBe('Mesh 2 #3');

    const onSyncRoomGroups = vi.fn();
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Room 1', gameGroup: 'Room 3', walked: [4], lights: [5], own: [4, 5, 3], contents: [4, 5, 3, 12, 20] }),
    ];
    const parts = [
      makePart(4, 'RoomVoid', 'Room Void, Room 1 #4 (Room 3)', { group: 'Room 3', gameKind: 'walked' }),
      makePart(5, 'Room', 'Room, Room 1 #5 (Room 3)', { group: 'Room 3' }),
      makePart(3, 'Mesh', 'Mesh, Room 1 2 #3 (Room 3)', { group: 'Room 3' }),
      makePart(12, 'Window', 'Window, Room 1 #12 (Room 2)', { group: 'Room 2' }),
      makePart(20, 'Mesh', 'Display, Room 1 #20 (#osd1-status)', { group: '#osd1-status' }),
    ];
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const ol = new SceneOutliner({
      mode: 'interior',
      host: () => ({ design, companion }),
      rooms: () => rooms,
      parts: () => parts,
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => true,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      onSyncRoomGroups,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    // Room row shows drifted game group chip and Match groups button.
    const roomEl = ol.element.querySelector('[data-room-id="room-1"]') as HTMLElement;
    expect(roomEl.querySelector('.sol-badge-group')?.textContent).toBe('Group: Room 3');
    const syncBtn = roomEl.querySelector('[data-action="sync-groups"]') as HTMLElement;
    expect(syncBtn).toBeTruthy();
    syncBtn.click();
    expect(onSyncRoomGroups).toHaveBeenCalledWith('room-1');

    // Expand room to inspect child labels and badges.
    (roomEl.querySelector('[data-action="expand"]') as HTMLElement).click();
    const matchingEl = ol.element.querySelector('[data-part-id="3"]') as HTMLElement;
    expect(matchingEl.querySelector('.sol-label')?.textContent).toBe('Mesh 2 #3');
    expect(matchingEl.querySelector('.sol-badge-warn')).toBeNull();
    expect(matchingEl.querySelector('.sol-badge-tag')).toBeNull();

    const mismatchEl = ol.element.querySelector('[data-part-id="12"]') as HTMLElement;
    expect(mismatchEl.querySelector('.sol-label')?.textContent).toBe('Window #12');
    expect(mismatchEl.querySelector('.sol-badge-warn')?.textContent).toBe('Group: Room 2');

    const modTagEl = ol.element.querySelector('[data-part-id="20"]') as HTMLElement;
    expect(modTagEl.querySelector('.sol-badge-warn')).toBeNull();
    expect(modTagEl.querySelector('.sol-badge-tag')?.textContent).toBe('#osd1-status');

    ol.dispose();
  });
});
