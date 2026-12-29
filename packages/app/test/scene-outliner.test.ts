// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { RoomListRow } from '../src/shared/interior-protocol';
import { TEXT } from '../src/shared/text';
import { wayWords } from '../src/renderer/interior/column/way-words';
import { areaWords } from '../src/renderer/surface/use-words';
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

function fire(el: unknown, type: string, event?: Record<string, unknown>): void {
  (el as { fire(t: string, e?: Record<string, unknown>): void }).fire(type, event);
}

describe('buildSceneTree', () => {
  it('orders rooms highest floor first with nested platforms in Rooms view and separates Collections view', () => {
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Lower Deck', floorFt: 0, walked: [2], own: [2], contents: [2] }),
      makeRoom({ id: 'room-2', name: 'Upper Deck', floorFt: 12, walked: [3], own: [3], contents: [3] }),
      makeRoom({ id: 'room-3', name: 'Bridge Stage', floorFt: 16, platform: true, within: 'room-2', walked: [4], own: [4], contents: [4] }),
    ];
    const parts = [
      makePart(1, 'Hull', 'Hull #1'),
      makePart(2, 'RoomVoid', 'Void #2', { gameKind: 'walked' }),
      makePart(3, 'RoomVoid', 'Void #3', { gameKind: 'walked' }),
      makePart(4, 'RoomVoid', 'Void #4', { gameKind: 'walked' }),
      makePart(5, 'Mesh', 'Fin #5'),
      makePart(6, 'Mesh', 'Pod #6'),
    ];
    const roomRows = buildSceneTree({
      mode: 'interior',
      view: 'rooms',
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
    const labels = roomRows.map((r) =>
      r.kind === 'room' ? `R:${r.room.name}@${r.depth}`
        : r.kind === 'group' ? `G:${r.name}`
          : r.kind === 'subgroup' ? `S:${r.subgroup}@${r.depth}`
            : r.kind === 'part' ? `P:${r.part.label}@${r.depth}`
              : r.kind);
    expect(labels.indexOf('R:Upper Deck@0')).toBeLessThan(labels.indexOf('R:Lower Deck@0'));
    expect(labels).toContain('R:Bridge Stage@1');
    expect(labels).toContain('S:plumbing@1');
    expect(labels).not.toContain('G:Wing Pod');
    expect(labels).not.toContain('P:Hull #1@0');

    const collectionRows = buildSceneTree({
      mode: 'model',
      view: 'collections',
      search: '',
      showGameParts: false,
      sortByCost: false,
      rooms,
      roomGroups: {},
      partGroups: { g1: { name: 'Wing Pod', parts: [6] } },
      parts,
      expanded: new Set(),
      ownedByRoom: new Map(),
    });
    expect(collectionRows.some((r) => r.kind === 'room')).toBe(false);
    expect(collectionRows.some((r) => r.kind === 'group' && r.name === 'Wing Pod' && r.memberIds.join(',') === '6')).toBe(true);
    expect(collectionRows.some((r) => r.kind === 'part' && r.part.id === 1)).toBe(true);
    expect(collectionRows.some((r) => r.kind === 'part' && r.part.id === 5)).toBe(true);
  });

  it('keeps room-owned parts visible inside Collections, supports nested groups, and marks mixed groups', () => {
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Cockpit', own: [10], contents: [10, 11] }),
    ];
    const parts = [
      makePart(10, 'Mesh', 'Console #10'),
      makePart(11, 'Mesh', 'Seat #11'),
      makePart(12, 'Mesh', 'Trim #12'),
      makePart(13, 'Mesh', 'Loose #13'),
    ];
    const rows = buildSceneTree({
      mode: 'model',
      view: 'collections',
      search: '',
      showGameParts: false,
      sortByCost: false,
      rooms,
      roomGroups: {},
      partGroups: {
        gOuter: { name: 'Cockpit Set', parts: [10], rooms: ['room-1'] },
        gInner: { name: 'Sub Trim', parts: [11, 12], within: 'gOuter' },
      },
      parts,
      expanded: new Set(['group:gOuter', 'group:gInner']),
      ownedByRoom: new Map(),
    });
    const outer = rows.find((r) => r.kind === 'group' && r.groupKey === 'gOuter');
    expect(outer).toBeTruthy();
    if (outer && outer.kind === 'group') {
      expect(outer.isMixed).toBe(true);
      expect(outer.memberIds).toEqual([10, 11, 12]);
      expect(outer.count).toBe(3);
    }
    const inner = rows.find((r) => r.kind === 'group' && r.groupKey === 'gInner');
    expect(inner).toBeTruthy();
    if (inner && inner.kind === 'group') {
      expect(inner.depth).toBe(1);
      expect(inner.isMixed).toBe(false);
      expect(inner.memberIds).toEqual([11, 12]);
    }
    // Room-owned part 10 MUST appear inside Collections.
    expect(rows.some((r) => r.kind === 'part' && r.part.id === 10 && r.depth === 1)).toBe(true);
    expect(rows.some((r) => r.kind === 'part' && r.part.id === 11 && r.depth === 2)).toBe(true);
    expect(rows.some((r) => r.kind === 'part' && r.part.id === 13 && r.depth === 0)).toBe(true);
  });

  it('tucks openings and plumbing into collapsed subgroups under expanded rooms and keeps direct children visible', () => {
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Cockpit', lining: [10], walked: [11], lights: [12], own: [10, 11, 12], contents: [10, 11, 12, 13, 14, 15, 16], hasInnerWalls: true }),
    ];
    const parts = [
      makePart(1, 'Hull', 'Hull #1'),
      makePart(10, 'Mesh', 'Mesh #10'),
      makePart(11, 'RoomVoid', 'Void #11', { gameKind: 'walked' }),
      makePart(12, 'Room', 'Room #12'),
      makePart(13, 'Window', 'Window #13'),
      makePart(14, 'Door', 'Door #14'),
      makePart(15, 'Mesh', 'Link Frame #15'),
      makePart(16, 'Barrier', 'Barrier #16', { gameKind: 'barrier' }),
    ];
    const owned = new Map([
      ['room-1', [
        { job: 'lining', key: 'lining', part: 10, state: 'follows', painted: false },
        { job: 'walked', key: 'w1', part: 11, state: 'edited', painted: false },
        { job: 'light', key: 'l1', part: 12, state: 'follows', painted: false },
      ] as const],
    ]);
    const collapsed = buildSceneTree({
      mode: 'interior',
      view: 'rooms',
      search: '',
      showGameParts: true,
      sortByCost: false,
      rooms,
      roomGroups: {},
      partGroups: {},
      parts,
      expanded: new Set(['room-1']),
      ownedByRoom: owned,
      linkPartIds: new Set([15]),
    });
    // Direct children visible, openings/plumbing collapsed.
    expect(collapsed.filter((r) => r.kind === 'part').map((r) => r.kind === 'part' ? `${r.role}:${r.part.id}:${r.badge}` : '')).toEqual([
      'innerWalls:10:auto',
      'window:13:null',
    ]);
    const openings = collapsed.find((r) => r.kind === 'subgroup' && r.subgroup === 'openings');
    const plumbing = collapsed.find((r) => r.kind === 'subgroup' && r.subgroup === 'plumbing');
    expect(openings && openings.kind === 'subgroup' && !openings.open && openings.memberIds).toEqual([14, 15]);
    expect(plumbing && plumbing.kind === 'subgroup' && !plumbing.open && plumbing.memberIds).toEqual([11, 12, 16]);
    expect(openings && openings.kind === 'subgroup' ? openings.label : '').toBe(TEXT.outliner.openingsSubgroup);
    expect(plumbing && plumbing.kind === 'subgroup' ? plumbing.label : '').toBe(TEXT.outliner.plumbingSubgroup);
    expect(collapsed.some((r) => r.kind === 'part' && r.part.id === 1)).toBe(false);

    // Expanded subgroups reveal their parts with badges.
    const opened = buildSceneTree({
      mode: 'interior',
      view: 'rooms',
      search: '',
      showGameParts: true,
      sortByCost: false,
      rooms,
      roomGroups: {},
      partGroups: {},
      parts,
      expanded: new Set(['room-1', 'sub:room-1:openings', 'sub:room-1:plumbing']),
      ownedByRoom: owned,
      linkPartIds: new Set([15]),
    });
    expect(opened.some((r) => r.kind === 'part' && r.part.id === 11 && r.badge === 'custom' && r.depth === 2)).toBe(true);
    expect(opened.some((r) => r.kind === 'part' && r.part.id === 12 && r.badge === 'auto' && r.depth === 2)).toBe(true);
    expect(opened.some((r) => r.kind === 'part' && r.part.id === 14 && r.depth === 2)).toBe(true);
    expect(opened.some((r) => r.kind === 'part' && r.part.id === 15 && r.depth === 2)).toBe(true);
  });

  it('auto-expands ancestors and subgroups when search matches a child part', () => {
    const rooms = [makeRoom({ id: 'room-1', name: 'Cockpit', walked: [20], contents: [20] })];
    const parts = [makePart(20, 'RoomVoid', 'Helm Void #20', { gameKind: 'walked' })];
    const rows = buildSceneTree({
      mode: 'interior',
      view: 'rooms',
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
    expect(rows.some((r) => r.kind === 'subgroup' && r.subgroup === 'plumbing' && r.open)).toBe(true);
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

  it('renders user roomGroups with memberIds and bypasses them when sortByCost is enabled', () => {
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Aft Bay', floorFt: 0, own: [10] }),
      makeRoom({ id: 'room-2', name: 'Forward Bay', floorFt: 0, own: [20] }),
    ];
    const rowsCollapsed = buildSceneTree({
      mode: 'interior',
      view: 'rooms',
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
    const rg = rowsCollapsed.find((r) => r.kind === 'group' && r.isRoomGroup && r.name === 'Cargo Deck');
    expect(rg && rg.kind === 'group' ? rg.memberIds : []).toEqual([10, 20]);
    expect(rowsCollapsed.some((r) => r.kind === 'room')).toBe(false);

    const rowsExpanded = buildSceneTree({
      mode: 'interior',
      view: 'rooms',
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
      view: 'rooms',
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
});

describe('SceneOutliner interactions', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => {
    dom.restore();
  });

  it('defaults Model to Collections and Interior to Rooms, with shared Collections | Rooms toggle and Group bar', () => {
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const modelOl = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => [],
      parts: () => [],
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    expect(modelOl.element.querySelector('[data-view="collections"]')?.textContent).toBe(TEXT.outliner.collectionsView);
    expect(modelOl.element.querySelector('[data-view="rooms"]')?.textContent).toBe(TEXT.outliner.roomsView);
    expect(modelOl.element.querySelector('[data-view="collections"]')?.classList.contains('active')).toBe(true);
    expect((modelOl.element.querySelector('.sol-group-bar') as HTMLElement).hidden).toBe(false);
    modelOl.dispose();

    const interiorOl = new SceneOutliner({
      mode: 'interior',
      host: () => ({ design, companion }),
      rooms: () => [],
      parts: () => [],
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    expect(interiorOl.element.querySelector('[data-view="rooms"]')?.classList.contains('active')).toBe(true);
    expect((interiorOl.element.querySelector('.sol-group-bar') as HTMLElement).hidden).toBe(true);
    (interiorOl.element.querySelector('[data-view="collections"]') as HTMLElement).click();
    expect((interiorOl.element.querySelector('.sol-group-bar') as HTMLElement).hidden).toBe(false);
    interiorOl.dispose();
  });

  it('supports interactive Collections group rows: click, Ctrl+click, recursive eye/lock, rename, partial/selected/active refresh', () => {
    const onPickGroup = vi.fn();
    const onToggleFlag = vi.fn();
    const onRenameGroup = vi.fn();
    let selected: number[] = [];
    const design = api.newDesign('spacecraft');
    const companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      groups: {
        'group-1': { name: 'Wing', parts: [1], within: undefined },
        'group-2': { name: 'Flap', parts: [2, 3, 4], within: 'group-1' },
      },
    };
    const parts = [
      makePart(1, 'Mesh', 'Spar #1', { hidden: false, locked: false }),
      makePart(2, 'Mesh', 'Flap A #2', { hidden: true, locked: false }),
      makePart(3, 'Mesh', 'Flap B #3', { hidden: false, locked: true }),
      makePart(4, 'Mesh', 'Flap C #4', { hidden: false, locked: false }),
    ];
    const ol = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => [],
      parts: () => parts,
      selectedParts: () => selected,
      selectedRooms: () => [],
      activePart: () => selected.at(-1) ?? null,
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onPickGroup,
      onRenameGroup,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      onToggleFlag,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    const gRow = ol.element.querySelector('[data-group-key="group-1"]') as HTMLElement;
    expect(gRow).toBeTruthy();
    gRow.click();
    expect(onPickGroup).toHaveBeenCalledWith('group-1', [1, 2, 3, 4], { ctrl: false, shift: false });
    fire(gRow, 'click', { ctrlKey: true, metaKey: false, shiftKey: false });
    expect(onPickGroup).toHaveBeenCalledWith('group-1', [1, 2, 3, 4], { ctrl: true, shift: false });

    // Mixed visibility (1 visible, 2 hidden, 3 visible, 4 visible) -> hide all (on: true) uniformly across recursive members.
    const eye = gRow.querySelector('[data-action="shown"]') as HTMLElement;
    eye.click();
    expect(onToggleFlag).toHaveBeenCalledWith([1, 2, 3, 4], 'hidden', true);

    // Mixed lock (1, 2, 4 unlocked, 3 locked) -> lock all (on: true) uniformly.
    const lock = gRow.querySelector('[data-action="locked"]') as HTMLElement;
    lock.click();
    expect(onToggleFlag).toHaveBeenCalledWith([1, 2, 3, 4], 'locked', true);

    // Selection highlights across refreshSelection: part 2 is hidden and part 3 is locked so selectable members are [1, 4].
    selected = [1];
    ol.refreshSelection();
    expect(gRow.classList.contains('partial')).toBe(true);
    expect(gRow.classList.contains('selected')).toBe(false);

    selected = [1, 4];
    ol.refreshSelection();
    expect(gRow.classList.contains('selected')).toBe(true);
    expect(gRow.classList.contains('partial')).toBe(false);

    // Expand group and check active class on part row.
    (gRow.querySelector('[data-action="expand"]') as HTMLElement).click();
    const p1 = ol.element.querySelector('[data-part-id="1"]') as HTMLElement;
    selected = [1];
    ol.refreshSelection();
    expect(p1.classList.contains('selected')).toBe(true);
    expect(p1.classList.contains('active')).toBe(true);

    // Double-click rename commits via onRenameGroup.
    fire(ol.element.querySelector('[data-group-key="group-1"]')?.querySelector('.sol-label'), 'dblclick', { stopPropagation() {} });
    const input = ol.element.querySelector('.sol-rename-input') as HTMLInputElement;
    expect(input.title).toBe(TEXT.outliner.groupRenameTip);
    input.value = 'Port Wing';
    fire(input, 'keydown', { key: 'Enter', preventDefault() {}, stopPropagation() {} });
    expect(onRenameGroup).toHaveBeenCalledWith('group-1', 'Port Wing');

    ol.dispose();
  });

  it('supports drag-to-group and root Ungrouped drop target in Collections view', () => {
    const onDropPartToGroup = vi.fn();
    const design = api.newDesign('spacecraft');
    const companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      groups: {
        'group-1': { name: 'Pods', parts: [1] },
      },
    };
    const parts = [makePart(1, 'Mesh', 'Pod #1'), makePart(2, 'Mesh', 'Loose #2')];
    const ol = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => [],
      parts: () => parts,
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      onDropPartToGroup,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    const store = new Map<string, string>();
    const dt = {
      setData: (k: string, v: string) => { store.set(k, v); },
      getData: (k: string) => store.get(k) ?? '',
    };
    const looseRow = ol.element.querySelector('[data-part-id="2"]') as HTMLElement;
    const gRow = ol.element.querySelector('[data-group-key="group-1"]') as HTMLElement;
    const ungroupedDrop = ol.element.querySelector('[data-drop="ungrouped"]') as HTMLElement;
    expect(ungroupedDrop.textContent).toBe(TEXT.outliner.ungroupedDrop);

    fire(looseRow, 'dragstart', { dataTransfer: dt });
    expect(ungroupedDrop.hidden).toBe(false);
    fire(gRow, 'drop', { dataTransfer: dt, preventDefault() {} });
    expect(onDropPartToGroup).toHaveBeenCalledWith([2], 'group-1');

    fire(looseRow, 'dragstart', { dataTransfer: dt });
    fire(ungroupedDrop, 'drop', { dataTransfer: dt, preventDefault() {} });
    expect(onDropPartToGroup).toHaveBeenCalledWith([2], null);

    ol.dispose();
  });

  it('syncs Group/Ungroup aria-disabled state and tooltips and reports status when clicked while unavailable', () => {
    const onGroup = vi.fn();
    const onUngroup = vi.fn();
    const onStatus = vi.fn();
    let allowGroup: boolean | string = TEXT.outliner.groupDisabledEdit;
    let allowUngroup: boolean | string = TEXT.things.notGroup;
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const ol = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => [],
      parts: () => [],
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      onGroup,
      onUngroup,
      canGroup: () => allowGroup,
      canUngroup: () => allowUngroup,
      onStatus,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    const groupBtn = ol.element.querySelector('[data-action="group"]') as HTMLButtonElement;
    const ungroupBtn = ol.element.querySelector('[data-action="ungroup"]') as HTMLButtonElement;
    expect(groupBtn.disabled).toBe(false);
    expect(groupBtn.getAttribute('aria-disabled')).toBe('true');
    expect(groupBtn.classList.contains('is-disabled')).toBe(true);
    expect(groupBtn.title).toBe(TEXT.outliner.groupDisabledEdit);
    groupBtn.click();
    expect(onGroup).not.toHaveBeenCalled();
    expect(onStatus).toHaveBeenCalledWith(TEXT.outliner.groupDisabledEdit);

    expect(ungroupBtn.disabled).toBe(false);
    expect(ungroupBtn.getAttribute('aria-disabled')).toBe('true');
    expect(ungroupBtn.classList.contains('is-disabled')).toBe(true);
    expect(ungroupBtn.title).toBe(TEXT.things.notGroup);
    ungroupBtn.click();
    expect(onUngroup).not.toHaveBeenCalled();
    expect(onStatus).toHaveBeenCalledWith(TEXT.things.notGroup);

    allowGroup = true;
    allowUngroup = true;
    ol.syncActions();
    expect(groupBtn.getAttribute('aria-disabled')).toBe('false');
    expect(groupBtn.classList.contains('is-disabled')).toBe(false);
    expect(groupBtn.title).toBe(TEXT.outliner.groupTip);
    groupBtn.click();
    expect(onGroup).toHaveBeenCalledTimes(1);
    expect(ungroupBtn.getAttribute('aria-disabled')).toBe('false');
    expect(ungroupBtn.classList.contains('is-disabled')).toBe(false);
    ungroupBtn.click();
    expect(onUngroup).toHaveBeenCalledTimes(1);

    ol.dispose();
  });

  it('renders entrance rows with wayWords including empty and planned entrances', () => {
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const entrances = [
      { key: 'e1', kind: 'entrance' as const, rooms: ['room-1', null], names: ['Airlock', null], at: [], gap: null, offers: [], planned: false, crew: true, part: null, owned: [], seat: null },
      { key: 'e2', kind: 'entrance' as const, rooms: [null, null], names: [null, null], at: [], gap: null, offers: [], planned: true, crew: false, part: null, owned: [], seat: null },
    ];
    const ol = new SceneOutliner({
      mode: 'interior',
      host: () => ({ design, companion }),
      rooms: () => [makeRoom({ id: 'room-1', name: 'Airlock' })],
      parts: () => [],
      selectedParts: () => [],
      selectedRooms: () => [],
      showGameParts: () => false,
      entrances: () => entrances,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    const rows = ol.element.querySelectorAll('.sol-kind-entrance');
    expect(rows).toHaveLength(2);
    expect(rows[0]!.textContent).toBe(wayWords(entrances[0]!));
    expect(rows[1]!.textContent).toBe(wayWords(entrances[1]!));
    expect(rows[1]!.textContent).toContain(TEXT.interior.entrance.noRoom);
    expect(rows[1]!.textContent).toContain(TEXT.interior.roomsList.marked);
    ol.dispose();
  });

  it('computes room-group selected and partial state from selRooms and forwards clicks to onPickRoomGroup', () => {
    let selRooms: string[] = [];
    let selParts: number[] = [10, 20];
    const onPickRoomGroup = vi.fn();
    const design = api.newDesign('spacecraft');
    const companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      groups: {
        'rg-1': { name: 'Cargo Wing', parts: [], rooms: ['room-1', 'room-2'] },
      },
    };
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Aft Bay', own: [10] }),
      makeRoom({ id: 'room-2', name: 'Fore Bay', own: [20] }),
    ];
    const ol = new SceneOutliner({
      mode: 'interior',
      host: () => ({ design, companion }),
      rooms: () => rooms,
      parts: () => [makePart(10, 'Mesh', 'Part #10'), makePart(20, 'Mesh', 'Part #20')],
      selectedParts: () => selParts,
      selectedRooms: () => selRooms,
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onPickRoomGroup,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });

    const gRow = ol.element.querySelector('[data-group-key="rg-1"]') as HTMLElement;
    expect(gRow).toBeTruthy();
    // Selected parts alone must NOT mark a room group selected or partial.
    expect(gRow.classList.contains('selected')).toBe(false);
    expect(gRow.classList.contains('partial')).toBe(false);
    expect(gRow.getAttribute('aria-selected')).toBe('false');
    expect(gRow.getAttribute('aria-expanded')).toBe('false');

    selParts = [];
    selRooms = ['room-1'];
    ol.refreshSelection();
    expect(gRow.classList.contains('partial')).toBe(true);
    expect(gRow.classList.contains('selected')).toBe(false);
    expect(gRow.getAttribute('aria-selected')).toBe('false');

    selRooms = ['room-1', 'room-2'];
    ol.refreshSelection();
    expect(gRow.classList.contains('selected')).toBe(true);
    expect(gRow.classList.contains('partial')).toBe(false);
    expect(gRow.getAttribute('aria-selected')).toBe('true');

    gRow.click();
    expect(onPickRoomGroup).toHaveBeenCalledWith('rg-1', ['room-1', 'room-2'], { ctrl: false, shift: false });
    ol.dispose();
  });

  it('supports FloorSteps, lockedMessage, units-aware areaWords, ARIA tree roles, active room class, and keyboard nav', () => {
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    let activeRoom: string | null = 'room-2';
    let selRooms: string[] = ['room-2'];
    let floor: number | null = 0;
    let unit: 'm' | 'ft' = 'ft';
    let locked: string | null = TEXT.interior.rooms.newer;
    const onStepFloor = vi.fn();
    const onShowWholeShip = vi.fn();
    const onPickRoom = vi.fn((id: string) => {
      activeRoom = id;
      selRooms = [id];
    });
    const onRenameRoom = vi.fn();
    const rooms = [
      makeRoom({ id: 'room-1', name: 'Lower', floorFt: 0, plan: { areaFt2: 100, heightFt: 10, outline: [] } as unknown as RoomListRow['plan'] }),
      makeRoom({ id: 'room-2', name: 'Upper', floorFt: 12, plan: { areaFt2: 100, heightFt: 10, outline: [] } as unknown as RoomListRow['plan'] }),
    ];
    const ol = new SceneOutliner({
      mode: 'interior',
      host: () => ({ design, companion }),
      rooms: () => rooms,
      parts: () => [],
      selectedParts: () => [],
      selectedRooms: () => selRooms,
      activeRoom: () => activeRoom,
      units: () => unit,
      floors: () => ({ floors: [{ z: 0, count: 1 }, { z: 12, count: 1 }] as unknown as api.RoomFloor[], floor, hasFloors: true }),
      onStepFloor,
      onShowWholeShip,
      lockedMessage: () => locked,
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom,
      onRenameRoom,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    // Locked banner shown in Rooms view.
    const lockedEl = ol.element.querySelector('.sol-locked') as HTMLElement;
    expect(lockedEl.hidden).toBe(false);
    expect(lockedEl.textContent).toBe(TEXT.interior.rooms.newer);

    // FloorSteps buttons render with TEXT.interior.floors labels and update disabled states.
    const floorBar = ol.element.querySelector('.sol-floors') as HTMLElement;
    const floorBtns = Array.from(floorBar.querySelectorAll('button')) as HTMLButtonElement[];
    expect(floorBtns).toHaveLength(3);
    expect(floorBtns[0]!.getAttribute('aria-label')).toBe(TEXT.interior.floors.up);
    expect(floorBtns[1]!.getAttribute('aria-label')).toBe(TEXT.interior.floors.down);
    expect(floorBtns[2]!.textContent).toBe(TEXT.interior.floors.whole);
    expect(floorBtns[0]!.disabled).toBe(false);
    expect(floorBtns[1]!.disabled).toBe(true);
    expect(floorBtns[2]!.disabled).toBe(false);
    floorBtns[0]!.click();
    expect(onStepFloor).toHaveBeenCalledWith(1);
    floorBtns[2]!.click();
    expect(onShowWholeShip).toHaveBeenCalledTimes(1);

    floor = null;
    locked = null;
    ol.update();
    expect(floorBtns[2]!.disabled).toBe(true);
    expect(lockedEl.hidden).toBe(true);

    // Area uses areaWords for active unit.
    expect(ol.element.querySelector('.sol-meta')?.textContent).toBe(areaWords(100, 'ft'));
    unit = 'm';
    ol.update();
    expect(ol.element.querySelector('.sol-meta')?.textContent).toBe(areaWords(100, 'm'));

    // ARIA tree semantics and active room class.
    const tree = ol.element.querySelector('.sol-viewport') as HTMLElement;
    expect(tree.getAttribute('role')).toBe('tree');
    const upperRow = ol.element.querySelector('[data-room-id="room-2"]') as HTMLElement;
    expect(upperRow.getAttribute('role')).toBe('treeitem');
    expect(upperRow.getAttribute('aria-selected')).toBe('true');
    expect(upperRow.classList.contains('active')).toBe(true);

    // Keyboard navigation: Upper (index 0, higher floor) -> ArrowDown -> Lower -> ArrowUp -> Upper -> End -> Lower -> Home -> Upper -> Enter rename.
    fire(tree, 'keydown', { key: 'ArrowDown' });
    expect(onPickRoom).toHaveBeenLastCalledWith('room-1', { ctrl: false, shift: false });
    fire(tree, 'keydown', { key: 'ArrowUp' });
    expect(onPickRoom).toHaveBeenLastCalledWith('room-2', { ctrl: false, shift: false });
    fire(tree, 'keydown', { key: 'End' });
    expect(onPickRoom).toHaveBeenLastCalledWith('room-1', { ctrl: false, shift: false });
    fire(tree, 'keydown', { key: 'Home' });
    expect(onPickRoom).toHaveBeenLastCalledWith('room-2', { ctrl: false, shift: false });
    fire(tree, 'keydown', { key: 'F2' });
    const renameInput = ol.element.querySelector('.sol-rename-input') as HTMLInputElement;
    expect(renameInput).toBeTruthy();
    renameInput.value = 'Bridge';
    fire(renameInput, 'keydown', { key: 'Enter' });
    expect(onRenameRoom).toHaveBeenCalledWith('room-2', 'Bridge');

    ol.dispose();
  });

  it('clears activeGroupKey on view switch, group removal, and part pick', () => {
    const onRenameGroup = vi.fn();
    const onRenamePart = vi.fn();
    const design = api.newDesign('spacecraft');
    let companion: api.Companion = {
      ...api.EMPTY_COMPANION,
      groups: { 'group-1': { name: 'Pods', parts: [1] } },
    };
    const parts = [makePart(1, 'Mesh', 'Pod #1')];
    const ol = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => [],
      parts: () => parts,
      selectedParts: () => [1],
      selectedRooms: () => [],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onRenameGroup,
      onRenamePart,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    // Click group -> switch view -> switch back -> F2 should rename selected part, NOT removed/stale activeGroupKey.
    (ol.element.querySelector('[data-group-key="group-1"]') as HTMLElement).click();
    (ol.element.querySelector('[data-view="rooms"]') as HTMLElement).click();
    (ol.element.querySelector('[data-view="collections"]') as HTMLElement).click();
    fire(ol.element, 'keydown', { key: 'F2' });
    expect(ol.element.querySelector('.sol-rename-input')).toBeTruthy();
    fire(ol.element.querySelector('.sol-rename-input')!, 'keydown', { key: 'Enter' });
    expect(onRenameGroup).not.toHaveBeenCalled();
    expect(onRenamePart).toHaveBeenCalledWith(1, 'Pod #1');

    // Click group -> remove group -> F2 renames part.
    (ol.element.querySelector('[data-group-key="group-1"]') as HTMLElement).click();
    companion = { ...api.EMPTY_COMPANION, groups: {} };
    ol.update();
    fire(ol.element, 'keydown', { key: 'F2' });
    fire(ol.element.querySelector('.sol-rename-input')!, 'keydown', { key: 'Enter' });
    expect(onRenameGroup).not.toHaveBeenCalled();
    expect(onRenamePart).toHaveBeenCalledTimes(2);

    // Click group -> click part -> F2 renames part.
    companion = {
      ...api.EMPTY_COMPANION,
      groups: { 'group-1': { name: 'Pods', parts: [1] } },
    };
    ol.update();
    (ol.element.querySelector('[data-group-key="group-1"]') as HTMLElement).click();
    if (!ol.element.querySelector('[data-part-id="1"]')) {
      (ol.element.querySelector('[data-group-key="group-1"]')?.querySelector('[data-action="expand"]') as HTMLElement).click();
    }
    (ol.element.querySelector('[data-part-id="1"]') as HTMLElement).click();
    fire(ol.element, 'keydown', { key: 'F2' });
    fire(ol.element.querySelector('.sol-rename-input')!, 'keydown', { key: 'Enter' });
    expect(onRenameGroup).not.toHaveBeenCalled();
    expect(onRenamePart).toHaveBeenCalledTimes(3);

    ol.dispose();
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

    // Switch Model outliner to Rooms view to expand the room row.
    (ol.element.querySelector('[data-view="rooms"]') as HTMLElement).click();
    const chevron = ol.element.querySelector('[data-action="expand"]') as HTMLElement;
    expect(chevron).toBeTruthy();
    let prevented = false;
    fire(chevron, 'mousedown', { bubbles: true, cancelable: true, preventDefault: () => { prevented = true; } });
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

    fire(ol.element, 'keydown', { key: 'Delete', bubbles: true, preventDefault() {} });
    expect(onDeleteRoom).toHaveBeenCalledWith(['room-1']);

    ol.dispose();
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

    const search = ol.element.querySelector('.sol-search') as HTMLInputElement;
    search.value = 'helm';
    fire(search, 'input');
    expect(requestOwned).toHaveBeenCalledTimes(1);
    expect(ol.visiblePartIds()).toEqual([10]);

    design = api.newDesign('spacecraft');
    ol.update();
    resolveFirst([{ job: 'lining', key: 'lining', part: 10, state: 'follows', painted: false }]);
    await Promise.resolve();
    await Promise.resolve();
    expect(requestOwned).toHaveBeenCalledTimes(2);
    ol.update();
    await Promise.resolve();
    expect(requestOwned).toHaveBeenCalledTimes(3);

    expect(ol.element.querySelector('.sol-badge-custom')).toBeTruthy();

    const roomEl = ol.element.querySelector('[data-room-id="room-1"]') as HTMLElement;
    fire(roomEl, 'mouseenter');
    fire(roomEl, 'mouseleave');
    expect(onHoverRoom).toHaveBeenNthCalledWith(1, 'room-1');
    expect(onHoverRoom).toHaveBeenNthCalledWith(2, null);

    fire(roomEl.querySelector('.sol-label'), 'dblclick', { stopPropagation() {} });
    const renameInput = ol.element.querySelector('.sol-rename-input') as HTMLInputElement;
    expect(renameInput).toBeTruthy();
    renameInput.value = 'Bridge';
    fire(renameInput, 'keydown', { key: 'Enter', preventDefault() {}, stopPropagation() {} });
    expect(onRenameRoom).toHaveBeenCalledWith('room-1', 'Bridge');

    ol.dispose();
  });

  it('simplifies in-room child labels, flags mismatched groups, preserves mod tags, and invokes onSyncRoomGroups', () => {
    expect(inRoomPartLabel('Room Void, Room 1 #4 (Room 3)', 'Room 1', 'Room 3', 'walkableSpace')).toBe(`${TEXT.outliner.roles.walkableSpace} #4`);
    expect(inRoomPartLabel('Room, Room 1 #5 (Room 3)', 'Room 1', 'Room 3', 'light')).toBe(`${TEXT.outliner.roles.light} #5`);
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

    const roomEl = ol.element.querySelector('[data-room-id="room-1"]') as HTMLElement;
    expect(roomEl.querySelector('.sol-badge-group')?.textContent).toBe(TEXT.outliner.roomGroupChip('Room 3'));
    const syncBtn = roomEl.querySelector('[data-action="sync-groups"]') as HTMLElement;
    expect(syncBtn).toBeTruthy();
    syncBtn.click();
    expect(onSyncRoomGroups).toHaveBeenCalledWith('room-1');

    (roomEl.querySelector('[data-action="expand"]') as HTMLElement).click();
    const matchingEl = ol.element.querySelector('[data-part-id="3"]') as HTMLElement;
    expect(matchingEl.querySelector('.sol-label')?.textContent).toBe('Mesh 2 #3');
    expect(matchingEl.querySelector('.sol-badge-warn')).toBeNull();
    expect(matchingEl.querySelector('.sol-badge-tag')).toBeNull();

    const mismatchEl = ol.element.querySelector('[data-part-id="12"]') as HTMLElement;
    expect(mismatchEl.querySelector('.sol-label')?.textContent).toBe('Window #12');
    expect(mismatchEl.querySelector('.sol-badge-warn')?.textContent).toBe(TEXT.outliner.partGroupChip('Room 2'));

    const modTagEl = ol.element.querySelector('[data-part-id="20"]') as HTMLElement;
    expect(modTagEl.querySelector('.sol-badge-warn')).toBeNull();
    expect(modTagEl.querySelector('.sol-badge-tag')?.textContent).toBe('#osd1-status');

    ol.dispose();
  });

  it('deletes the selected room on Delete or X in Model mode even when its owned parts are also selected', () => {
    const onDeleteRoom = vi.fn();
    const rooms = [makeRoom({ id: 'room-1', name: 'Room 1', own: [10], contents: [10] })];
    const parts = [makePart(10, 'Mesh', 'Wall #10')];
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const ol = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => rooms,
      parts: () => parts,
      selectedParts: () => [10],
      selectedRooms: () => ['room-1'],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom,
      onDropPartToRoom: () => undefined,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    const preventDel = vi.fn();
    const stopDel = vi.fn();
    fire(ol.element, 'keydown', { key: 'Delete', code: 'Delete', bubbles: true, preventDefault: preventDel, stopPropagation: stopDel });
    expect(onDeleteRoom).toHaveBeenCalledTimes(1);
    expect(onDeleteRoom).toHaveBeenCalledWith(['room-1']);
    expect(preventDel).toHaveBeenCalledTimes(1);
    expect(stopDel).toHaveBeenCalledTimes(1);

    const preventX = vi.fn();
    const stopX = vi.fn();
    fire(ol.element, 'keydown', { key: 'x', code: 'KeyX', bubbles: true, preventDefault: preventX, stopPropagation: stopX });
    expect(onDeleteRoom).toHaveBeenCalledTimes(2);
    expect(preventX).toHaveBeenCalledTimes(1);
    expect(stopX).toHaveBeenCalledTimes(1);

    ol.dispose();
  });

  it('renames the selected room on F2 even when a single owned part is also selected', () => {
    const onRenameRoom = vi.fn();
    const onRenamePart = vi.fn();
    const rooms = [makeRoom({ id: 'room-1', name: 'Room 1', own: [10], contents: [10] })];
    const parts = [makePart(10, 'Mesh', 'Wall #10')];
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
    const ol = new SceneOutliner({
      mode: 'model',
      host: () => ({ design, companion }),
      rooms: () => rooms,
      parts: () => parts,
      selectedParts: () => [10],
      selectedRooms: () => ['room-1'],
      showGameParts: () => false,
      onPickPart: () => undefined,
      onPickRoom: () => undefined,
      onDeleteRoom: () => undefined,
      onDropPartToRoom: () => undefined,
      onRenameRoom,
      onRenamePart,
      requestOwned: vi.fn().mockResolvedValue([]),
      viewportHeight: 300,
    });
    document.body.append(ol.element);
    (ol.element.querySelector('[data-view="rooms"]') as HTMLElement).click();

    fire(ol.element, 'keydown', { key: 'F2', code: 'F2', bubbles: true, preventDefault() {} });
    const input = ol.element.querySelector('.sol-rename-input') as HTMLInputElement;
    expect(input).toBeTruthy();
    expect(input.value).toBe('Room 1');
    input.value = 'Bridge';
    fire(input, 'keydown', { key: 'Enter', bubbles: true, preventDefault() {} });
    expect(onRenameRoom).toHaveBeenCalledWith('room-1', 'Bridge');
    expect(onRenamePart).not.toHaveBeenCalled();

    ol.dispose();
  });
});
