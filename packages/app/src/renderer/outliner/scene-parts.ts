// SPDX-License-Identifier: MIT
// Lightweight adapter building memoized ScenePartInfo[] from cached partRows/gameKinds and lazily
// fetching per-room ownedStates through the existing worker `{ kind: 'owned', owners }` ask.
// Derives friendly mod object display names, badges, and icons for tagged parts.
import type * as api from '@drydock-soh/core/api';
import { isFound, type OwnedState, type RoomId } from '../../shared/interior-protocol';
import type { DocumentHost } from '../document';
import type { ModFeatureRegistry } from '../mods/feature-registry';
import { parseGroupTags } from '../mods/tag-codec';
import { gameKinds } from '../view/game-parts';
import { partRows } from '../view/part-rows';
import { labelOf, nameIn } from '../view/picking';
import type { ScenePartInfo } from './tree';

export type ModOutlinerIcon = 'display' | 'hologram' | 'motion' | 'light' | 'model' | 'mod';

export interface ModOutlinerInfo {
  readonly defaultName: string;
  readonly badges: readonly string[];
  readonly icon: ModOutlinerIcon;
  readonly hasCustomName: boolean;
}

const cache = new WeakMap<api.Design, WeakMap<api.Companion, readonly ScenePartInfo[]>>();

function titleCase(s: string): string {
  return s
    .split(/[-_]+/)
    .filter((p) => p.length > 0)
    .map((p) => p[0]!.toUpperCase() + p.slice(1))
    .join(' ');
}

function mapManifestIconToOutliner(icon: string | undefined): ModOutlinerIcon {
  if (icon === 'display' || icon === 'hologram' || icon === 'motion' || icon === 'light' || icon === 'model') {
    return icon;
  }
  return 'mod';
}

/**
 * Derives clean display name, subtle `[Motion · Light]` badges, and icon kind for a part's group tag.
 * Returns `null` if the part carries no mod tags.
 */
export function deriveModOutlinerInfo(
  group: string,
  hasCustomName: boolean,
  registry?: ModFeatureRegistry,
): ModOutlinerInfo | null {
  if (!group || !/#os[dm]/i.test(group)) return null;
  const parsed = parseGroupTags(group, registry);

  const hasAny =
    parsed.display !== null ||
    parsed.anim !== null ||
    parsed.light !== null ||
    parsed.model !== null ||
    parsed.custom.length > 0 ||
    parsed.systemMarkerKeys.length > 0 ||
    parsed.unknownTags.length > 0;
  if (!hasAny) return null;

  let icon: ModOutlinerIcon = 'mod';
  let defaultName = 'Mod Object';
  const badges: string[] = [];

  if (parsed.display) {
    const regDisplay = registry?.getDisplayKinds().find((d) => d.packId === parsed.display!.pack && d.kind === parsed.display!.kind);
    const isHolo = regDisplay?.hologram ?? /holo/i.test(parsed.display.kind);
    icon = isHolo ? 'hologram' : 'display';
    if (regDisplay) {
      defaultName = regDisplay.name;
    } else {
      const base = titleCase(parsed.display.kind);
      defaultName = isHolo
        ? (/hologram/i.test(base) ? base : `${base} Hologram`)
        : (/display/i.test(base) ? base : `${base} Display`);
    }
    badges.push(isHolo ? 'Hologram' : 'Display');
  }

  if (parsed.model) {
    const regRig = registry?.getModelRigs().find((r) => r.packId === parsed.model!.pack && r.rigId === parsed.model!.rigId);
    if (icon === 'mod') icon = 'model';
    if (defaultName === 'Mod Object') {
      defaultName = regRig ? (/rig$/i.test(regRig.name) ? regRig.name : `${regRig.name} Rig`) : `${titleCase(parsed.model.rigId)} Rig`;
    }
    badges.push('Model');
  }

  if (parsed.light) {
    if (icon === 'mod') icon = 'light';
    if (defaultName === 'Mod Object') defaultName = 'Mod Light';
    badges.push('Light');
  }

  if (parsed.anim) {
    if (icon === 'mod') icon = 'motion';
    if (defaultName === 'Mod Object') defaultName = 'Motion Part';
    badges.push('Motion');
  }

  for (const c of parsed.custom) {
    const entry = registry?.getById(c.key);
    const label = entry && 'name' in entry ? entry.name : titleCase(c.behaviorId);
    if (icon === 'mod' && entry && 'icon' in entry) {
      icon = mapManifestIconToOutliner(entry.icon);
    }
    if (defaultName === 'Mod Object') defaultName = label;
    if (!badges.includes(label)) badges.push(label);
  }

  if (parsed.systemMarkerKeys.length > 0 && defaultName === 'Mod Object') {
    defaultName = `System Marker (${titleCase(parsed.systemMarkerKeys[0]!)})`;
    badges.push('Marker');
  }

  if (parsed.unknownTags.length > 0 && defaultName === 'Mod Object') {
    const first = parsed.unknownTags[0]!;
    if (first.startsWith('#osm1-x-')) {
      const id = first.slice('#osm1-x-'.length).split('-')[0];
      defaultName = id ? `Mod Object (${id})` : 'Mod Object';
    }
    badges.push('Mod');
  }

  // If unnamed and only one badge represents the primary title itself, omit redundant badge noise.
  const shownBadges = !hasCustomName && badges.length === 1 ? [] : !hasCustomName && parsed.display ? badges.slice(1) : badges;

  return {
    defaultName,
    badges: shownBadges,
    icon,
    hasCustomName,
  };
}

/** Builds lightweight part metadata rows for SceneOutliner, memoized per (design, companion) when using default registry. */
export function scenePartsOf(
  host: Pick<DocumentHost, 'design' | 'companion'>,
  registry?: ModFeatureRegistry,
): readonly ScenePartInfo[] {
  const { design, companion } = host;
  if (!registry) {
    const byComp = cache.get(design);
    const hit = byComp?.get(companion);
    if (hit) return hit;
  }

  const rows = partRows(design);
  const kinds = gameKinds(design, companion);
  const out: ScenePartInfo[] = [];
  for (const r of rows) {
    const group = String(r.group ?? '');
    const customName = nameIn(companion, r.id);
    const hasCustomName = customName !== null && customName.trim().length > 0;
    const modInfo = deriveModOutlinerInfo(group, hasCustomName, registry);
    const label = modInfo
      ? (hasCustomName ? customName!.trim() : modInfo.defaultName)
      : (labelOf(host, r.id) ?? `#${r.id}`);
    const gameKind = kinds.get(r.id) ?? null;
    const extraSearch = modInfo ? `${modInfo.defaultName} ${modInfo.badges.join(' ')}` : '';
    out.push({
      id: r.id,
      type: r.type,
      typeName: r.typeName,
      label,
      group,
      hidden: r.hidden,
      locked: r.locked,
      gameKind,
      searchText: `${label} ${r.typeName} ${group} ${extraSearch} #${r.id}`.toLowerCase(),
    });
  }
  if (!registry) {
    let byComp = cache.get(design);
    if (!byComp) {
      byComp = new WeakMap();
      cache.set(design, byComp);
    }
    byComp.set(companion, out);
  }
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
