// SPDX-License-Identifier: MIT
// Lightweight adapter building memoized ScenePartInfo[] from cached partRows/gameKinds and lazily
// fetching per-room ownedStates through the existing worker `{ kind: 'owned', owners }` ask.
import type * as api from '@drydock-soh/core/api';
import { isFound, type OwnedState, type RoomId } from '../../shared/interior-protocol';
import type { DocumentHost } from '../document';
import { gameKinds } from '../view/game-parts';
import { partRows } from '../view/part-rows';
import { labelOf } from '../view/picking';
import type { ScenePartInfo } from './tree';

const cache = new WeakMap<api.Design, WeakMap<api.Companion, readonly ScenePartInfo[]>>();

/** Builds lightweight part metadata rows for SceneOutliner, memoized per (design, companion). */
export function scenePartsOf(
  host: Pick<DocumentHost, 'design' | 'companion'>,
): readonly ScenePartInfo[] {
  const { design, companion } = host;
  let byComp = cache.get(design);
  const hit = byComp?.get(companion);
  if (hit) return hit;

  const rows = partRows(design);
  const kinds = gameKinds(design, companion);
  const out: ScenePartInfo[] = [];
  for (const r of rows) {
    const label = labelOf(host, r.id) ?? `#${r.id}`;
    const group = String(r.group ?? '');
    const gameKind = kinds.get(r.id) ?? null;
    out.push({
      id: r.id,
      type: r.type,
      typeName: r.typeName,
      label,
      group,
      hidden: r.hidden,
      locked: r.locked,
      gameKind,
      searchText: `${label} ${r.typeName} ${group} #${r.id}`.toLowerCase(),
    });
  }
  if (!byComp) {
    byComp = new WeakMap();
    cache.set(design, byComp);
  }
  byComp.set(companion, out);
  return out;
}

/**
 * Lazily fetches ownedStates for a single expanded room using the existing worker ask.
 * Returns null when the worker reports a failed/stale answer so the caller retries later instead of caching `[]`.
 */
export async function requestRoomOwned(host: DocumentHost, roomId: RoomId): Promise<readonly OwnedState[] | null> {
  if (isFound(roomId)) return [];
  const res = await host.interior<'owned'>({ kind: 'owned', owners: [roomId] });
  return res.ok ? (res.found[0] ?? []) : null;
}
