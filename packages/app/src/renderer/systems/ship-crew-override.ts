// SPDX-License-Identifier: MIT
// Ship-wide NPC crew count override (`#osm1-x-immersive-npcs-crew-n{count}`, 0..120, runtime_hidden).
// Stored on a single hidden Mesh marker part for 2.1.3; planned to migrate to the new ship settings model in 2.2.0.
import * as api from '@drydock-soh/core/api';
import { buildModFallbackFaces } from '../mods/mod-geometry';
import { removeBehaviorTag, upsertBehaviorTag } from '../mods/tag-codec';

/** Canonical tag prefix declared by `kit/immersive-npcs/mod.json` (`npc-crew`). */
export const NPC_CREW_TAG_PREFIX = '#osm1-x-immersive-npcs-crew';
export const NPC_CREW_MIN = 0;
export const NPC_CREW_MAX = 120;

const CREW_TAG_RE = /^#osm1-x-immersive-npcs-crew-n?(\d+)$/;
const MARKER_HALF_FT = 0.125;

/** Clamps and rounds an NPC crew count into the valid `0..120` range. */
export function clampCrewCount(count: number): number {
  if (!Number.isFinite(count)) return NPC_CREW_MIN;
  return Math.max(NPC_CREW_MIN, Math.min(NPC_CREW_MAX, Math.round(count)));
}

/** Formats the canonical `#osm1-x-immersive-npcs-crew-n{count}` tag token. */
export function formatShipCrewTag(count: number): string {
  return `${NPC_CREW_TAG_PREFIX}-n${clampCrewCount(count)}`;
}

function trimTagPunct(raw: string): string {
  return raw.replace(/[,;)]+$/, '');
}

/**
 * Parses a ship NPC crew count token from a part's group string.
 * Accepts both canonical `#osm1-x-immersive-npcs-crew-n<N>` and hand-typed `#osm1-x-immersive-npcs-crew-<N>`,
 * clamping to `0..120`. Returns `null` when no valid crew count tag is present.
 */
export function parseShipCrewTag(group: string | null | undefined): number | null {
  if (!group) return null;
  for (const part of group.split(/\s+/)) {
    if (!part) continue;
    const tok = trimTagPunct(part);
    const m = CREW_TAG_RE.exec(tok);
    if (!m) continue;
    const n = Number.parseInt(m[1]!, 10);
    if (Number.isFinite(n)) return clampCrewCount(n);
  }
  return null;
}

/** Reads the ship-wide NPC crew count override (`0..120`), or `null` when set to Auto (no tag). */
export function readShipCrewOverride(design: api.Design | null | undefined): number | null {
  if (!design) return null;
  for (const part of design.parts) {
    const count = parseShipCrewTag(part.header.group);
    if (count !== null) return count;
  }
  return null;
}

function normalizeCrewTokens(group: string): string {
  return group
    .split(/(\s+)/)
    .map((chunk) => {
      if (!chunk || /^\s+$/.test(chunk)) return chunk;
      const clean = trimTagPunct(chunk);
      if (CREW_TAG_RE.test(clean)) return clean.toLowerCase() + chunk.slice(clean.length);
      return chunk;
    })
    .join('');
}

function stripCrewTag(group: string): string {
  return removeBehaviorTag(normalizeCrewTokens(group), NPC_CREW_TAG_PREFIX);
}

function isDedicatedCrewMarker(part: api.Part, strippedGroup: string): boolean {
  return (
    api.partTypeName(part.type) === 'Mesh' &&
    (part.header.bits & api.BIT_HIDE) !== 0 &&
    strippedGroup.length === 0
  );
}

/**
 * Builds the single-step `api.Edit[]` batch to set (`0..120`) or clear (`null` = Auto) the ship's NPC crew override:
 * - `count === null`: deletes dedicated hidden crew marker parts, or strips only the crew token on real/multi-tag parts.
 * - `count` in `0..120`: updates an existing tagged part in place (preserving room prefix and sibling tags via `tag-codec.ts`),
 *   or creates one tiny hidden `Mesh` marker (`BIT_HIDE` set) at the origin.
 */
export function setShipCrewOverrideEdits(design: api.Design, count: number | null): api.Edit[] {
  const tagged = design.parts.filter((p) => parseShipCrewTag(p.header.group) !== null);

  if (count === null) {
    if (tagged.length === 0) return [];
    const edits: api.Edit[] = [];
    for (const part of tagged) {
      const stripped = stripCrewTag(part.header.group ?? '');
      if (isDedicatedCrewMarker(part, stripped)) {
        edits.push(api.deletePart(part.id));
      } else {
        edits.push(api.setPartGroup(part.id, stripped));
      }
    }
    return edits;
  }

  const tag = formatShipCrewTag(count);

  if (tagged.length > 0) {
    const primary =
      tagged.find((p) => isDedicatedCrewMarker(p, stripCrewTag(p.header.group ?? ''))) ?? tagged[0]!;
    const edits: api.Edit[] = [];
    const currentGroup = primary.header.group ?? '';
    const upserted = upsertBehaviorTag(normalizeCrewTokens(currentGroup), NPC_CREW_TAG_PREFIX, tag);
    if (!upserted.ok) {
      throw new Error(upserted.error);
    }
    if (upserted.group !== currentGroup) {
      edits.push(api.setPartGroup(primary.id, upserted.group));
    }
    for (const part of tagged) {
      if (part.id === primary.id) continue;
      const stripped = stripCrewTag(part.header.group ?? '');
      if (isDedicatedCrewMarker(part, stripped)) {
        edits.push(api.deletePart(part.id));
      } else {
        edits.push(api.setPartGroup(part.id, stripped));
      }
    }
    return edits;
  }

  const faces = buildModFallbackFaces('box', {
    bounds: [
      [-MARKER_HALF_FT, -MARKER_HALF_FT, -MARKER_HALF_FT],
      [MARKER_HALF_FT, MARKER_HALF_FT, MARKER_HALF_FT],
    ],
  });
  const addEdit = api.addPartOfType('Mesh', { faces }, undefined, { group: tag });
  const beforeIds = new Set(design.parts.map((p) => p.id));
  const trial = api.applyEdits(design, [addEdit]);
  const added = trial.design.parts.find((p) => !beforeIds.has(p.id));
  const edits: api.Edit[] = [addEdit];
  if (added) {
    edits.push(api.setPartFlags([added.id], { hidden: true }));
  }
  return edits;
}
