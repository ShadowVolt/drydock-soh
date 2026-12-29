// SPDX-License-Identifier: MIT
// Pure tree projection for the shared SceneOutliner mounted in Model and Interior.
// Builds a flat virtualizable row list from lightweight RoomListRow records, user room/part groups,
// and part metadata without triggering geometry diffs for collapsed rooms.
import type * as api from '@drydock-soh/core/api';
import type { LinkView, OwnedState, RoomId, RoomListRow } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import { wayWords } from '../interior/column/way-words';
import { SAME_FLOOR_FT } from '../interior/state';
import type { HiddenKind } from '../view/game-parts';

export type SceneOutlinerMode = 'model' | 'interior';
export type SceneOutlinerView = 'collections' | 'rooms';
export type ChildRole =
  | 'innerWalls'
  | 'walkableSpace'
  | 'light'
  | 'walls'
  | 'floor'
  | 'ceiling'
  | 'barriers'
  | 'window'
  | 'door'
  | 'content';

export type OwnershipBadge = 'auto' | 'custom' | null;

export interface ScenePartInfo {
  readonly id: number;
  readonly type: number;
  readonly typeName: string;
  readonly label: string;
  readonly group: string;
  readonly hidden: boolean;
  readonly locked: boolean;
  readonly gameKind: HiddenKind | null;
  readonly searchText: string;
}

export interface PartGroupEntry {
  readonly name: string;
  readonly parts: readonly number[];
  readonly rooms?: readonly string[];
  readonly within?: string;
}

export type SceneOutlinerRow =
  | { readonly kind: 'room'; readonly key: string; readonly room: RoomListRow; readonly depth: number; readonly open: boolean; readonly hasChildren: boolean }
  | { readonly kind: 'group'; readonly key: string; readonly groupKey: string; readonly name: string; readonly count: number; readonly depth: number; readonly open: boolean; readonly isRoomGroup: boolean; readonly memberIds: readonly number[]; readonly memberRoomIds?: readonly RoomId[]; readonly isMixed: boolean }
  | { readonly kind: 'subgroup'; readonly key: string; readonly roomId: RoomId; readonly subgroup: 'openings' | 'plumbing'; readonly label: string; readonly memberIds: readonly number[]; readonly count: number; readonly depth: number; readonly open: boolean }
  | { readonly kind: 'part'; readonly key: string; readonly part: ScenePartInfo; readonly depth: number; readonly roomId: RoomId | null; readonly role: ChildRole | null; readonly badge: OwnershipBadge }
  | { readonly kind: 'sectionHeader'; readonly key: string; readonly label: string }
  | { readonly kind: 'entrance'; readonly key: string; readonly link: LinkView }
  | { readonly kind: 'lift'; readonly key: string; readonly lift: api.LiftDependents; readonly name: string };

export interface SceneTreeInput {
  readonly mode: SceneOutlinerMode;
  readonly view?: SceneOutlinerView;
  readonly search: string;
  readonly showGameParts: boolean;
  readonly sortByCost: boolean;
  readonly rooms: readonly RoomListRow[];
  readonly roomGroups: Readonly<Record<string, PartGroupEntry>>;
  readonly partGroups: Readonly<Record<string, PartGroupEntry>>;
  readonly parts: readonly ScenePartInfo[];
  readonly expanded: ReadonlySet<string>;
  readonly ownedByRoom: ReadonlyMap<RoomId, readonly OwnedState[]>;
  readonly costBytes?: ReadonlyMap<string, number>;
  readonly entrances?: readonly LinkView[];
  readonly lifts?: readonly api.LiftDependents[];
  readonly linkPartIds?: ReadonlySet<number>;
}

const byName = new Intl.Collator('en-US', { numeric: true, sensitivity: 'base' });
const INELIGIBLE_TYPES = new Set(['Hull', 'RoomVoid', 'Room']);

/** Whether a part of `typeName` can be reassigned via `setPartRoom` or drag-to-room. */
export function isEligibleForRoom(typeName: string): boolean {
  return !INELIGIBLE_TYPES.has(typeName);
}

const wordsOf = (s: string): string[] => s.trim().toLowerCase().split(/\s+/).filter(Boolean);
const matchesWords = (text: string, words: readonly string[]): boolean => words.length === 0 || words.every((w) => text.includes(w));

function badgeFromMap(byPart: ReadonlyMap<number, OwnedState> | undefined, partId: number): OwnershipBadge {
  if (!byPart) return null;
  const hit = byPart.get(partId);
  if (!hit) return null;
  return hit.state === 'follows' ? 'auto' : hit.state === 'edited' || hit.state === 'not-made-here' ? 'custom' : null;
}

function isBarrierPart(p: ScenePartInfo): boolean {
  return p.gameKind === 'barrier' || p.gameKind === 'path' || p.gameKind === 'hullVoid';
}

const ROLE_ORDER: Readonly<Record<ChildRole, number>> = {
  innerWalls: 0,
  walkableSpace: 1,
  walls: 2,
  floor: 3,
  ceiling: 4,
  light: 5,
  barriers: 6,
  window: 7,
  door: 8,
  content: 9,
};

function orderRooms(rooms: readonly RoomListRow[], costBytes?: ReadonlyMap<string, number>): readonly RoomListRow[] {
  const steps: number[] = [];
  for (const z of rooms.flatMap((r) => (r.floorFt === null ? [] : [r.floorFt])).sort((a, b) => b - a)) {
    if (!steps.length || steps[steps.length - 1]! - z > SAME_FLOOR_FT) steps.push(z);
  }
  const ranked = rooms.map((row) => ({
    row,
    floor: row.floorFt === null ? steps.length : steps.findIndex((z) => z - row.floorFt! <= SAME_FLOOR_FT),
  }));
  if (costBytes) {
    ranked.sort((a, b) => (costBytes.get(b.row.id) ?? 0) - (costBytes.get(a.row.id) ?? 0) || byName.compare(a.row.name, b.row.name));
  } else {
    ranked.sort((a, b) => a.floor - b.floor || byName.compare(a.row.name, b.row.name) || (a.row.id < b.row.id ? -1 : 1));
  }
  return ranked.map((x) => x.row);
}

/**
 * Pure projection producing the flat virtualized rows for `SceneOutliner`.
 * Never triggers geometry diffs: reads only `RoomListRow` static IDs and whatever `ownedByRoom` entries are already cached.
 */
export function buildSceneTree(input: SceneTreeInput): readonly SceneOutlinerRow[] {
  const { mode, showGameParts, sortByCost, rooms, roomGroups, partGroups, parts, expanded, ownedByRoom, linkPartIds } = input;
  const view: SceneOutlinerView = input.view ?? 'collections';
  const words = wordsOf(input.search);
  const searching = words.length > 0;
  const byId = new Map<number, ScenePartInfo>();
  for (const p of parts) byId.set(p.id, p);

  const out: SceneOutlinerRow[] = [];

  if (view === 'collections') {
    const childGroups = new Map<string | undefined, string[]>();
    for (const [gk, g] of Object.entries(partGroups)) {
      const parent = g.within !== undefined && Object.hasOwn(partGroups, g.within) ? g.within : undefined;
      const list = childGroups.get(parent);
      if (list) list.push(gk);
      else childGroups.set(parent, [gk]);
    }

    const groupedIds = new Set<number>();
    const directPartsOf = (gk: string): ScenePartInfo[] => {
      const g = partGroups[gk];
      if (!g) return [];
      const res: ScenePartInfo[] = [];
      const seen = new Set<number>();
      for (const id of g.parts) {
        if (seen.has(id)) continue;
        seen.add(id);
        const p = byId.get(id);
        if (p) res.push(p);
      }
      return res;
    };

    const memberIdsOf = (gk: string, seen: Set<string>): number[] => {
      if (seen.has(gk)) return [];
      seen.add(gk);
      const ids: number[] = [];
      const idSet = new Set<number>();
      const push = (id: number) => {
        if (!idSet.has(id)) {
          idSet.add(id);
          ids.push(id);
        }
      };
      for (const p of directPartsOf(gk)) push(p.id);
      for (const cg of childGroups.get(gk) ?? []) {
        for (const id of memberIdsOf(cg, seen)) push(id);
      }
      return ids;
    };

    const groupHasMatch = (gk: string, seen: Set<string>): boolean => {
      if (seen.has(gk)) return false;
      seen.add(gk);
      const g = partGroups[gk];
      if (!g) return false;
      if (matchesWords(g.name.toLowerCase(), words)) return true;
      if (directPartsOf(gk).some((p) => matchesWords(p.searchText, words))) return true;
      return (childGroups.get(gk) ?? []).some((cg) => groupHasMatch(cg, seen));
    };

    const emitPartGroup = (gk: string, depth: number, seen: Set<string>): void => {
      if (seen.has(gk) || depth > 32) return;
      const g = partGroups[gk];
      if (!g) return;
      const memberIds = memberIdsOf(gk, new Set(seen));
      if (memberIds.length === 0) return;
      // Explicitly user-grouped game parts stay visible inside their Collection.
      for (const id of memberIds) groupedIds.add(id);
      const gMatch = searching && matchesWords(g.name.toLowerCase(), words);
      if (searching && !groupHasMatch(gk, new Set(seen))) return;
      const open = searching || expanded.has(`group:${gk}`);
      out.push({
        kind: 'group',
        key: `group:${gk}`,
        groupKey: gk,
        name: g.name,
        count: memberIds.length,
        depth,
        open,
        isRoomGroup: false,
        memberIds,
        isMixed: (g.rooms?.length ?? 0) > 0,
      });
      if (!open) return;
      const nextSeen = new Set(seen);
      nextSeen.add(gk);
      const subs = [...(childGroups.get(gk) ?? [])].sort((a, b) => byName.compare(partGroups[a]!.name, partGroups[b]!.name));
      for (const sg of subs) {
        if (!searching || gMatch || groupHasMatch(sg, new Set(nextSeen))) {
          emitPartGroup(sg, depth + 1, nextSeen);
        }
      }
      const direct = directPartsOf(gk);
      const shown = searching && !gMatch ? direct.filter((m) => matchesWords(m.searchText, words)) : direct;
      for (const m of shown) {
        out.push({ kind: 'part', key: `part:g:${gk}:${m.id}`, part: m, depth: depth + 1, roomId: null, role: null, badge: null });
      }
    };

    const topGroupKeys = [...(childGroups.get(undefined) ?? [])].sort((a, b) => byName.compare(partGroups[a]!.name, partGroups[b]!.name));
    for (const gk of topGroupKeys) emitPartGroup(gk, 0, new Set());

    for (const p of parts) {
      if (groupedIds.has(p.id)) continue;
      if (p.gameKind !== null && !showGameParts && !searching) continue;
      if (searching && !matchesWords(p.searchText, words)) continue;
      out.push({ kind: 'part', key: `part:s:${p.id}`, part: p, depth: 0, roomId: null, role: null, badge: null });
    }

    return out;
  }

  // Rooms view.
  const orderedRooms = orderRooms(rooms, sortByCost ? input.costBytes : undefined);
  const platformsByHost = new Map<RoomId, RoomListRow[]>();
  const topRooms: RoomListRow[] = [];

  const roomIds = new Set(orderedRooms.map((r) => r.id));
  for (const r of orderedRooms) {
    if (!sortByCost && r.platform && r.within !== null && roomIds.has(r.within)) {
      const list = platformsByHost.get(r.within);
      if (list) list.push(r);
      else platformsByHost.set(r.within, [r]);
    } else {
      topRooms.push(r);
    }
  }

  type RoomChild = { readonly role: ChildRole; readonly part: ScenePartInfo; readonly isOwned: boolean; readonly bucket: 'direct' | 'openings' | 'plumbing' };

  const childrenOfRoom = (r: RoomListRow): RoomChild[] => {
    const liningSet = new Set(r.lining);
    const walkedSet = new Set(r.walked);
    const lightsSet = new Set(r.lights);
    const ownSet = new Set(r.own);
    const seen = new Set<number>();
    const raw: RoomChild[] = [];
    const roleFor = (p: ScenePartInfo): ChildRole => {
      if (liningSet.has(p.id)) return 'innerWalls';
      if (walkedSet.has(p.id)) return 'walkableSpace';
      if (lightsSet.has(p.id)) return 'light';
      if (isBarrierPart(p)) return 'barriers';
      if (p.typeName === 'Room') return 'walls';
      if (p.typeName === 'Window') return 'window';
      if (p.typeName === 'Door') return 'door';
      return 'content';
    };
    const bucketFor = (role: ChildRole, p: ScenePartInfo): 'direct' | 'openings' | 'plumbing' => {
      if (role === 'door') return 'openings';
      if (linkPartIds?.has(p.id) && role !== 'window' && role !== 'innerWalls' && role !== 'walls' && role !== 'floor' && role !== 'ceiling') {
        return 'openings';
      }
      if (role === 'walkableSpace' || role === 'barriers' || role === 'light') return 'plumbing';
      return 'direct';
    };
    const pushId = (id: number) => {
      if (seen.has(id)) return;
      seen.add(id);
      const p = byId.get(id);
      if (!p) return;
      const role = roleFor(p);
      if (role === 'barriers' && !showGameParts && !searching) return;
      const isOwned = ownSet.has(id) || liningSet.has(id) || walkedSet.has(id) || lightsSet.has(id);
      raw.push({ role, part: p, isOwned, bucket: bucketFor(role, p) });
    };
    for (const id of r.lining) pushId(id);
    for (const id of r.walked) pushId(id);
    for (const id of r.lights) pushId(id);
    for (const id of r.own) pushId(id);
    for (const id of r.contents) pushId(id);
    raw.sort((a, b) => ROLE_ORDER[a.role] - ROLE_ORDER[b.role] || a.part.id - b.part.id);
    return raw;
  };

  const roomMatches = (r: RoomListRow): boolean => {
    const roomText = `${r.name} ${r.apart ?? ''}`.toLowerCase();
    if (matchesWords(roomText, words)) return true;
    if (childrenOfRoom(r).some((c) => matchesWords(c.part.searchText, words))) return true;
    if (!sortByCost) {
      for (const plat of platformsByHost.get(r.id) ?? []) {
        if (roomMatches(plat)) return true;
      }
    }
    return false;
  };

  const emitRoom = (r: RoomListRow, depth: number): boolean => {
    const roomText = `${r.name} ${r.apart ?? ''}`.toLowerCase();
    const selfMatch = matchesWords(roomText, words);
    const children = childrenOfRoom(r);
    const matchingChildren = searching && !selfMatch ? children.filter((c) => matchesWords(c.part.searchText, words)) : children;
    const nested = sortByCost ? [] : (platformsByHost.get(r.id) ?? []);
    const nestedMatches = searching && !selfMatch ? nested.filter((p) => roomMatches(p)) : nested;

    if (searching && !selfMatch && matchingChildren.length === 0 && nestedMatches.length === 0) return false;
    const hasChildren = children.length > 0 || nested.length > 0;
    const open = (searching && (matchingChildren.length > 0 || nestedMatches.length > 0)) || expanded.has(r.id);
    out.push({ kind: 'room', key: `room:${r.id}`, room: r, depth, open, hasChildren });
    if (open) {
      const ownedList = ownedByRoom.get(r.id);
      let ownedMap: Map<number, OwnedState> | undefined;
      if (ownedList && ownedList.length > 0) {
        ownedMap = new Map();
        for (const o of ownedList) {
          if (o.part !== null && !ownedMap.has(o.part)) ownedMap.set(o.part, o);
        }
      }
      const list = searching && !selfMatch ? matchingChildren : children;
      const directList = list.filter((c) => c.bucket === 'direct');
      const openingsList = list.filter((c) => c.bucket === 'openings');
      const plumbingList = list.filter((c) => c.bucket === 'plumbing');

      for (const c of directList) {
        const badge: OwnershipBadge = c.isOwned ? badgeFromMap(ownedMap, c.part.id) : null;
        out.push({ kind: 'part', key: `part:${r.id}:${c.part.id}`, part: c.part, depth: depth + 1, roomId: r.id, role: c.role, badge });
      }

      const emitSubgroup = (sub: 'openings' | 'plumbing', label: string, items: readonly RoomChild[]): void => {
        if (items.length === 0) return;
        const subKey = `sub:${r.id}:${sub}`;
        const subOpen = (searching && !selfMatch) || expanded.has(subKey);
        const memberIds = items.map((c) => c.part.id);
        out.push({
          kind: 'subgroup',
          key: subKey,
          roomId: r.id,
          subgroup: sub,
          label,
          memberIds,
          count: items.length,
          depth: depth + 1,
          open: subOpen,
        });
        if (subOpen) {
          for (const c of items) {
            const badge: OwnershipBadge = c.isOwned ? badgeFromMap(ownedMap, c.part.id) : null;
            out.push({ kind: 'part', key: `part:${r.id}:${c.part.id}`, part: c.part, depth: depth + 2, roomId: r.id, role: c.role, badge });
          }
        }
      };

      emitSubgroup('openings', TEXT.outliner.openingsSubgroup, openingsList);
      emitSubgroup('plumbing', TEXT.outliner.plumbingSubgroup, plumbingList);

      for (const plat of searching && !selfMatch ? nestedMatches : nested) {
        emitRoom(plat, depth + 1);
      }
    }
    return true;
  };

  if (sortByCost) {
    for (const r of topRooms) emitRoom(r, 0);
  } else {
    const home = new Map<string, string>();
    for (const [gk, g] of Object.entries(roomGroups)) {
      for (const rid of g.rooms ?? []) home.set(rid, gk);
    }
    const groupedRooms = new Map<string, RoomListRow[]>();
    const ungroupedRooms: RoomListRow[] = [];
    for (const r of topRooms) {
      const gk = r.key !== null ? home.get(r.key) : undefined;
      if (gk !== undefined && Object.hasOwn(roomGroups, gk)) {
        const list = groupedRooms.get(gk);
        if (list) list.push(r);
        else groupedRooms.set(gk, [r]);
      } else {
        ungroupedRooms.push(r);
      }
    }
    const childGroups = new Map<string | undefined, string[]>();
    for (const [gk, g] of Object.entries(roomGroups)) {
      const parent = g.within !== undefined && Object.hasOwn(roomGroups, g.within) ? g.within : undefined;
      const list = childGroups.get(parent);
      if (list) list.push(gk);
      else childGroups.set(parent, [gk]);
    }
    const countRoomsInGroup = (gk: string, seen: Set<string>): number => {
      if (seen.has(gk)) return 0;
      seen.add(gk);
      let n = groupedRooms.get(gk)?.length ?? 0;
      for (const cg of childGroups.get(gk) ?? []) n += countRoomsInGroup(cg, seen);
      return n;
    };
    const memberIdsInRoomGroup = (gk: string, seen: Set<string>): number[] => {
      if (seen.has(gk)) return [];
      seen.add(gk);
      const ids: number[] = [];
      const idSet = new Set<number>();
      const push = (id: number) => {
        if (!idSet.has(id)) {
          idSet.add(id);
          ids.push(id);
        }
      };
      const collectRoom = (r: RoomListRow) => {
        for (const id of r.own) push(id);
        for (const plat of platformsByHost.get(r.id) ?? []) collectRoom(plat);
      };
      for (const r of groupedRooms.get(gk) ?? []) collectRoom(r);
      for (const cg of childGroups.get(gk) ?? []) {
        for (const id of memberIdsInRoomGroup(cg, seen)) push(id);
      }
      return ids;
    };
    const memberRoomIdsInRoomGroup = (gk: string, seen: Set<string>): RoomId[] => {
      if (seen.has(gk)) return [];
      seen.add(gk);
      const ids: RoomId[] = [];
      const idSet = new Set<RoomId>();
      const push = (id: RoomId) => {
        if (!idSet.has(id)) {
          idSet.add(id);
          ids.push(id);
        }
      };
      const collectRoom = (r: RoomListRow) => {
        push(r.id);
        for (const plat of platformsByHost.get(r.id) ?? []) collectRoom(plat);
      };
      for (const r of groupedRooms.get(gk) ?? []) collectRoom(r);
      for (const cg of childGroups.get(gk) ?? []) {
        for (const id of memberRoomIdsInRoomGroup(cg, seen)) push(id);
      }
      return ids;
    };
    const groupHasMatch = (gk: string, seen: Set<string>): boolean => {
      if (seen.has(gk)) return false;
      seen.add(gk);
      if (matchesWords(roomGroups[gk]!.name.toLowerCase(), words)) return true;
      if ((groupedRooms.get(gk) ?? []).some((r) => roomMatches(r))) return true;
      return (childGroups.get(gk) ?? []).some((cg) => groupHasMatch(cg, seen));
    };
    const emitRoomGroup = (gk: string, depth: number, seen: Set<string>): void => {
      if (seen.has(gk) || depth > 32) return;
      const count = countRoomsInGroup(gk, new Set(seen));
      if (count === 0) return;
      const g = roomGroups[gk]!;
      const gMatch = searching && matchesWords(g.name.toLowerCase(), words);
      if (searching && !groupHasMatch(gk, new Set(seen))) return;
      const open = searching || expanded.has(`rgroup:${gk}`);
      const memberIds = memberIdsInRoomGroup(gk, new Set(seen));
      const memberRoomIds = memberRoomIdsInRoomGroup(gk, new Set(seen));
      out.push({
        kind: 'group',
        key: `rgroup:${gk}`,
        groupKey: gk,
        name: g.name,
        count,
        depth,
        open,
        isRoomGroup: true,
        memberIds,
        memberRoomIds,
        isMixed: g.parts.length > 0,
      });
      if (!open) return;
      const nextSeen = new Set(seen);
      nextSeen.add(gk);
      const subs = [...(childGroups.get(gk) ?? [])].sort((a, b) => byName.compare(roomGroups[a]!.name, roomGroups[b]!.name));
      for (const sg of subs) emitRoomGroup(sg, depth + 1, nextSeen);
      for (const r of groupedRooms.get(gk) ?? []) {
        if (gMatch || !searching || roomMatches(r)) emitRoom(r, depth + 1);
      }
    };
    const topGroupKeys = [...(childGroups.get(undefined) ?? [])].sort((a, b) => byName.compare(roomGroups[a]!.name, roomGroups[b]!.name));
    for (const gk of topGroupKeys) emitRoomGroup(gk, 0, new Set());
    for (const r of ungroupedRooms) emitRoom(r, 0);
  }

  if (mode === 'interior') {
    const entrances = (input.entrances ?? []).filter((e) => !searching || matchesWords(wayWords(e).toLowerCase(), words));
    if (entrances.length > 0) {
      out.push({ kind: 'sectionHeader', key: 'head:entrances', label: TEXT.outliner.entrances });
      for (const e of entrances) out.push({ kind: 'entrance', key: `way:${e.key}`, link: e });
    }
    const lifts = (input.lifts ?? []).filter((l) => !searching || matchesWords(TEXT.outliner.liftLabel(l.lift).toLowerCase(), words));
    if (lifts.length > 0) {
      out.push({ kind: 'sectionHeader', key: 'head:lifts', label: TEXT.outliner.lifts });
      for (const l of lifts) out.push({ kind: 'lift', key: `lift:${l.lift}`, lift: l, name: TEXT.outliner.liftLabel(l.lift) });
    }
  }

  return out;
}
