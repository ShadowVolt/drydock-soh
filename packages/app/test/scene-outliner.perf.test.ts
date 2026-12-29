// SPDX-License-Identifier: MIT
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import type { RoomListRow } from '../src/shared/interior-protocol';
import { SceneOutliner } from '../src/renderer/outliner/scene-outliner';
import type { ScenePartInfo } from '../src/renderer/outliner/tree';
import { installFakeDom } from './helpers/fake-dom';

describe('SceneOutliner performance on 5,000 parts / 500 rooms', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => {
    dom.restore();
  });

  it('avoids eager ownedStates diffs, bounds rendered DOM rows in both Rooms and Collections, and fetches lazily on expand', async () => {
    const rooms: RoomListRow[] = [];
    const parts: ScenePartInfo[] = [];
    let pid = 1;
    for (let r = 0; r < 500; r++) {
      const ids: number[] = [];
      for (let i = 0; i < 10; i++) {
        const id = pid++;
        ids.push(id);
        parts.push({
          id,
          type: i === 0 ? api.PART_TYPES.RoomVoid : api.PART_TYPES.Mesh,
          typeName: i === 0 ? 'RoomVoid' : 'Mesh',
          label: i === 0 ? `Void #${id}` : `Part #${id}`,
          group: `Room ${r + 1}`,
          hidden: false,
          locked: false,
          gameKind: i === 0 ? 'walked' : null,
          searchText: `part ${id} room ${r + 1}`,
        });
      }
      rooms.push({
        key: `room-${r + 1}`,
        id: `room-${r + 1}`,
        name: `Room ${r + 1}`,
        parts: [ids[0]!],
        kind: 'room',
        floorFt: (r % 5) * 10,
        maybeCorridor: false,
        platform: false,
        within: null,
        own: ids.slice(0, 2),
        contents: ids,
        worst: null,
        apart: null,
        plan: null,
        lining: [ids[1]!],
        walked: [ids[0]!],
        lights: [],
        emptyWalked: false,
        hasInnerWalls: true,
        hasCustomParts: false,
      });
    }
    expect(parts).toHaveLength(5000);
    expect(rooms).toHaveLength(500);

    const requestOwned = vi.fn().mockResolvedValue([]);
    const design = api.newDesign('spacecraft');
    const companion = api.EMPTY_COMPANION;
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
      requestOwned,
      viewportHeight: 300,
    });
    document.body.append(ol.element);

    // Collapsed Rooms view: ZERO eager ownedStates calls and bounded DOM rows.
    expect(requestOwned).toHaveBeenCalledTimes(0);
    const domRows = ol.element.querySelectorAll('.sol-row');
    expect(domRows.length).toBeGreaterThan(0);
    expect(domRows.length).toBeLessThanOrEqual(80);

    // Expanding ONE room calls requestOwned EXACTLY ONCE for that room and keeps plumbing collapsed.
    const chevron = ol.element.querySelector('[data-action="expand"]') as HTMLButtonElement;
    chevron.click();
    await Promise.resolve();
    expect(requestOwned).toHaveBeenCalledTimes(1);
    const plumbing = ol.element.querySelector('[data-subgroup="plumbing"]');
    expect(plumbing).toBeTruthy();

    // Switching to Collections keeps DOM virtualization bounded.
    (ol.element.querySelector('[data-view="collections"]') as HTMLElement).click();
    const colRows = ol.element.querySelectorAll('.sol-row');
    expect(colRows.length).toBeGreaterThan(0);
    expect(colRows.length).toBeLessThanOrEqual(80);

    ol.dispose();
  });
});
