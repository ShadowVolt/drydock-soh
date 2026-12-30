// SPDX-License-Identifier: MIT
// In-Drydock 3D Model Rig Pack Builder.
// Author multi-piece OSMM v1 rigged assemblies 1:1 with models.schema.json:
//   - Add nodes from selected Drydock ship parts (partToOsmm) or import external .obj / .glb + .png.
//   - Edit rigs (max 64, no-hyphen ID ^[a-z][a-z0-9_]{0,31}$) and nodes (max 64/rig, parent hierarchy,
//     offset, pivot c/lo/hi, emissive 0..4, double_sided, motion, and light).
//   - Live Three.js orbit preview (gracefully skipped when headless) with Play/Stop and all 6 trigger pills.
//   - Live triangle (200,000) and unpacked byte (32.0 MB) meters plus full Open Existing Pack round-trip.
// Uses var(--...) CSS tokens and VIEW_COLOURS exclusively (zero literal hex colors).
import * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import {
  MOD_AXIS_VALUES,
  MOD_LIGHT_BEHAVIORS,
  MOD_MOTION_KINDS,
  MOD_TRIGGER_VALUES,
  type ModAxisValue,
  type ModLightBehavior,
  type ModMotionKind,
  type ModTriggerValue,
  type ModelNodeDef,
  type ModelNodeLightDef,
  type ModelNodeMotionDef,
  type ModelPackDef,
  type ModelRigDef,
} from '../../shared/mods/protocol';
import { MAX_ASSET_PACK_BYTES, MAX_PACK_TRIANGLES } from '../../shared/mods/limits';
import { VIEW_COLOURS } from '../theme';
import {
  computeModMotionTransform,
  computeModPivot,
  evalModTrigger,
  type ModTriggerSimState,
} from '../view/mod-overlays';
import {
  computeOsmmBounds,
  OSMM_MAX_FILE_BYTES,
  parseGlbToOsmm,
  parseObjToOsmm,
  parseOsmm,
  partToOsmm,
  serializeOsmm,
  tryParseOsmm,
  type OsmmMeshData,
} from './osmm-mesh';
import {
  createPackBuilderFrame,
  formatPackBytes,
  validatePackMeta,
  type PackBuilderDraft,
  type PackBuilderFile,
  type PackBuilderMeta,
} from './pack-builder-common';

export const MODEL_PACK_MAX_RIGS = 64;
export const MODEL_PACK_MAX_NODES_PER_RIG = 64;
export const MODEL_PACK_MAX_TRIANGLES = MAX_PACK_TRIANGLES;
export const MODEL_PACK_MAX_FILE_BYTES = OSMM_MAX_FILE_BYTES;
export const MODEL_PACK_MAX_UNPACKED_BYTES = MAX_ASSET_PACK_BYTES;
export const MODEL_JSON_MAX_BYTES = 256 * 1024;
export const MODEL_RIG_ID_RE = /^[a-z][a-z0-9_]{0,31}$/;
export const MODEL_NODE_NAME_RE = /^[A-Za-z0-9_-]{1,32}$/;
export const MODEL_FILE_NAME_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$/;
export const MODEL_HEX6_RE = /^[0-9a-fA-F]{6}$/;

const PNG_MAGIC = [137, 80, 78, 71, 13, 10, 26, 10] as const;
const STYLE_ELEMENT_ID = 'drydock-model-pack-builder-style';
const DEFAULT_LIGHT_HEX = 'ffd27a';
const DEG_TO_RAD = Math.PI / 180;

const AXIS_SET = new Set<string>(MOD_AXIS_VALUES);
const TRIGGER_SET = new Set<string>(MOD_TRIGGER_VALUES);
const MOTION_KIND_SET = new Set<string>(MOD_MOTION_KINDS);
const LIGHT_BEHAVIOR_SET = new Set<string>(MOD_LIGHT_BEHAVIORS);

const TRIGGER_PILLS: readonly { readonly key: keyof ModTriggerSimState; readonly label: string }[] = [
  { key: 'power', label: 'Power' },
  { key: 'alert', label: 'Alert' },
  { key: 'ftl', label: 'FTL' },
  { key: 'gear', label: 'Gear' },
  { key: 'seat', label: 'Seat' },
  { key: 'dmg', label: 'Damaged' },
];

export interface ModelPackDraft {
  meta: PackBuilderMeta;
  rigs: ModelRigDef[];
  meshes: Record<string, Uint8Array>;
  textures: Record<string, Uint8Array>;
}

export interface ModelPackBuilderHandle {
  readonly element: HTMLElement;
  dispose: () => void;
}

export interface ModelPackBuilderOptions {
  getSelectedParts?: () => readonly unknown[];
  onChanged?: () => void;
  onBundled?: (id: string) => void;
}

export interface ImportedNodeResult {
  readonly fileName: string;
  readonly osmmBytes: Uint8Array;
  readonly mesh: OsmmMeshData;
  readonly node: ModelNodeDef;
}

function utf8Encode(text: string): Uint8Array {
  return new TextEncoder().encode(text);
}

function utf8Decode(bytes: Uint8Array): string {
  return new TextDecoder().decode(bytes);
}

function hasOwn(obj: Record<string, unknown>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(obj, key);
}

function isObj(x: unknown): x is Record<string, unknown> {
  return typeof x === 'object' && x !== null && !Array.isArray(x);
}

function isFiniteNum(x: unknown): x is number {
  return typeof x === 'number' && Number.isFinite(x);
}

function isVec3(x: unknown): x is readonly [number, number, number] {
  return Array.isArray(x) && x.length === 3 && isFiniteNum(x[0]) && isFiniteNum(x[1]) && isFiniteNum(x[2]);
}

function isPngBytes(bytes: Uint8Array): boolean {
  if (bytes.byteLength < PNG_MAGIC.length) return false;
  for (let i = 0; i < PNG_MAGIC.length; i++) {
    if (bytes[i] !== PNG_MAGIC[i]) return false;
  }
  return true;
}

function isApiPart(value: unknown): value is api.Part {
  return isObj(value) && Array.isArray(value['faces']);
}

function getPartDisplayName(part: api.Part, index: number): string {
  const raw = (part as { name?: unknown }).name;
  if (typeof raw === 'string' && raw.trim().length > 0) return raw.trim();
  const id = (part as { id?: unknown }).id;
  if (typeof id === 'number' && Number.isFinite(id)) return `part_${id}`;
  return `part_${index + 1}`;
}

function stripExt(name: string): string {
  const slash = Math.max(name.lastIndexOf('/'), name.lastIndexOf('\\'));
  const base = slash >= 0 ? name.slice(slash + 1) : name;
  const dot = base.lastIndexOf('.');
  return dot > 0 ? base.slice(0, dot) : base;
}

/** Sanitizes an arbitrary label into a node-name-safe stem (`[A-Za-z0-9_-]`). */
export function sanitizeAssetBaseName(rawName: string, fallback = 'node'): string {
  const cleaned = stripExt(rawName)
    .replace(/[^A-Za-z0-9_-]+/g, '_')
    .replace(/^[^A-Za-z0-9_]+/, '')
    .replace(/_+/g, '_')
    .slice(0, 26);
  return cleaned.length > 0 ? cleaned : fallback;
}

/** Generates a collision-free file name (`<stem>.<ext>`) matching `MODEL_FILE_NAME_RE`. */
export function uniqueFileName(
  rawStem: string,
  ext: string,
  existing: Readonly<Record<string, unknown>>,
): string {
  const cleanExt = ext.replace(/^\./, '').toLowerCase();
  const stem = sanitizeAssetBaseName(rawStem, 'asset').toLowerCase().slice(0, 64);
  const candidate = `${stem}.${cleanExt}`;
  if (!hasOwn(existing as Record<string, unknown>, candidate)) return candidate;
  for (let i = 2; i < 10_000; i++) {
    const next = `${stem}_${i}.${cleanExt}`;
    if (!hasOwn(existing as Record<string, unknown>, next)) return next;
  }
  return `${stem}_${Date.now()}.${cleanExt}`;
}

/** Generates a collision-free node name matching `MODEL_NODE_NAME_RE` (<= 32 chars). */
export function uniqueNodeName(rawStem: string, existingNodes: readonly ModelNodeDef[]): string {
  const taken = new Set(existingNodes.map((n) => n.name));
  const stem = sanitizeAssetBaseName(rawStem, 'node').slice(0, 26);
  if (!taken.has(stem)) return stem;
  for (let i = 2; i < 10_000; i++) {
    const suffix = `_${i}`;
    const candidate = `${stem.slice(0, 32 - suffix.length)}${suffix}`;
    if (!taken.has(candidate)) return candidate;
  }
  return `node_${Date.now()}`.slice(0, 32);
}

/** Generates a collision-free no-hyphen rig ID matching `MODEL_RIG_ID_RE`. */
export function uniqueRigId(rawStem: string, existingRigs: readonly ModelRigDef[]): string {
  const taken = new Set(existingRigs.map((r) => r.id));
  let stem = rawStem
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, '_')
    .replace(/^[^a-z]+/, '')
    .replace(/_+/g, '_')
    .slice(0, 26);
  if (!stem) stem = 'rig';
  if (!taken.has(stem)) return stem;
  for (let i = 2; i < 10_000; i++) {
    const suffix = `_${i}`;
    const candidate = `${stem.slice(0, 32 - suffix.length)}${suffix}`;
    if (!taken.has(candidate)) return candidate;
  }
  return `rig_${existingRigs.length + 1}`.slice(0, 32);
}

/** Returns a fresh default model pack draft ready for editing. */
export function createDefaultModelPackDraft(): ModelPackDraft {
  return {
    meta: {
      id: 'mymodels',
      name: 'My Model Pack',
      version: '1.0.0',
      description: 'Custom 3D model rigs for Drydock and OpenShores.',
    },
    rigs: [
      {
        id: 'prop_rig',
        name: 'Prop Rig',
        nodes: [{ name: 'root' }],
      },
    ],
    meshes: {},
    textures: {},
  };
}

function collectReferencedAssets(rigs: readonly ModelRigDef[]): {
  meshes: string[];
  textures: string[];
} {
  const meshSet = new Set<string>();
  const texSet = new Set<string>();
  for (const rig of rigs) {
    for (const node of rig.nodes) {
      if (node.mesh) meshSet.add(node.mesh);
      if (node.texture) texSet.add(node.texture);
    }
  }
  return {
    meshes: [...meshSet].sort(),
    textures: [...texSet].sort(),
  };
}

/**
 * Counts unique referenced OSMM v1 triangles across all rigs in a draft,
 * matching `readModFeatureMetadata` in `packages/app/src/main/mods.ts`.
 */
export function countModelPackTriangles(draft: Pick<ModelPackDraft, 'rigs' | 'meshes'>): number {
  const seen = new Set<string>();
  let total = 0;
  for (const rig of draft.rigs) {
    for (const node of rig.nodes) {
      if (!node.mesh || seen.has(node.mesh)) continue;
      seen.add(node.mesh);
      if (!hasOwn(draft.meshes as Record<string, unknown>, node.mesh)) continue;
      const bytes = draft.meshes[node.mesh];
      if (!bytes) continue;
      const parsed = tryParseOsmm(bytes);
      if (parsed) total += parsed.triangleCount;
    }
  }
  return total;
}

function cleanMotionDef(motion: ModelNodeMotionDef): ModelNodeMotionDef {
  return {
    kind: motion.kind,
    ...(motion.axis !== undefined ? { axis: motion.axis } : {}),
    ...(motion.speed !== undefined ? { speed: motion.speed } : {}),
    ...(motion.range !== undefined ? { range: motion.range } : {}),
    ...(motion.trigger !== undefined ? { trigger: motion.trigger } : {}),
  };
}

function cleanLightDef(light: ModelNodeLightDef): ModelNodeLightDef {
  return {
    color: light.color.toLowerCase(),
    range_ft: light.range_ft,
    ...(light.behavior !== undefined ? { behavior: light.behavior } : {}),
    ...(light.cone_deg !== undefined ? { cone_deg: light.cone_deg } : {}),
  };
}

function cleanNodeDef(node: ModelNodeDef): ModelNodeDef {
  return {
    name: node.name,
    ...(node.parent !== undefined ? { parent: node.parent } : {}),
    ...(node.mesh !== undefined ? { mesh: node.mesh } : {}),
    ...(node.texture !== undefined ? { texture: node.texture } : {}),
    ...(node.emissive !== undefined ? { emissive: node.emissive } : {}),
    ...(node.double_sided !== undefined ? { double_sided: node.double_sided } : {}),
    ...(node.offset !== undefined ? { offset: [node.offset[0], node.offset[1], node.offset[2]] as const } : {}),
    ...(node.pivot !== undefined ? { pivot: node.pivot } : {}),
    ...(node.motion !== undefined ? { motion: cleanMotionDef(node.motion) } : {}),
    ...(node.light !== undefined ? { light: cleanLightDef(node.light) } : {}),
  };
}

/** Serializes draft rigs into canonical `models.json` matching `api/models.schema.json`. */
export function buildModelsJson(draft: Pick<ModelPackDraft, 'rigs'>): string {
  const payload: ModelPackDef = {
    rigs: draft.rigs.map((rig) => ({
      id: rig.id,
      ...(rig.name !== undefined && rig.name.length > 0 ? { name: rig.name } : {}),
      nodes: rig.nodes.map(cleanNodeDef),
    })),
  };
  return `${JSON.stringify(payload, null, 2)}\n`;
}

/** Computes total unpacked bytes for `models.json` plus all unique referenced meshes and textures. */
export function computeModelPackBytes(draft: Pick<ModelPackDraft, 'rigs' | 'meshes' | 'textures'>): number {
  let total = utf8Encode(buildModelsJson(draft)).byteLength;
  const refs = collectReferencedAssets(draft.rigs);
  for (const name of refs.meshes) {
    if (hasOwn(draft.meshes as Record<string, unknown>, name)) {
      total += draft.meshes[name]?.byteLength ?? 0;
    }
  }
  for (const name of refs.textures) {
    if (hasOwn(draft.textures as Record<string, unknown>, name)) {
      total += draft.textures[name]?.byteLength ?? 0;
    }
  }
  return total;
}

function findParentCycle(nodes: readonly ModelNodeDef[]): string | null {
  const byName = new Map(nodes.map((n) => [n.name, n]));
  for (const node of nodes) {
    const visited = new Set<string>([node.name]);
    let cur = node.parent;
    while (cur !== undefined) {
      if (visited.has(cur)) return node.name;
      visited.add(cur);
      cur = byName.get(cur)?.parent;
    }
  }
  return null;
}

/** Collects a node's descendants so the parent dropdown cannot create cycles. */
function collectDescendants(nodes: readonly ModelNodeDef[], rootName: string): Set<string> {
  const childrenByParent = new Map<string, string[]>();
  for (const n of nodes) {
    if (!n.parent) continue;
    const list = childrenByParent.get(n.parent) ?? [];
    list.push(n.name);
    childrenByParent.set(n.parent, list);
  }
  const out = new Set<string>();
  const stack = [...(childrenByParent.get(rootName) ?? [])];
  while (stack.length > 0) {
    const name = stack.pop()!;
    if (out.has(name)) continue;
    out.add(name);
    const kids = childrenByParent.get(name);
    if (kids) stack.push(...kids);
  }
  return out;
}

/**
 * Validates a `ModelPackDraft` 1:1 against `models.schema.json`, OSMM v1 integrity,
 * PNG magic bytes, and all pack caps (64 rigs, 64 nodes/rig, 200,000 tris, 32 MB).
 */
export function validateModelPackDraft(draft: ModelPackDraft): string[] {
  const errors: string[] = [...validatePackMeta(draft.meta, 'models')];

  if (draft.rigs.length < 1) {
    errors.push('Model pack must contain at least 1 rig.');
  } else if (draft.rigs.length > MODEL_PACK_MAX_RIGS) {
    errors.push(`Model pack exceeds maximum of ${MODEL_PACK_MAX_RIGS} rigs (${draft.rigs.length}).`);
  }

  const seenRigIds = new Set<string>();
  const countedMeshes = new Set<string>();
  const countedTextures = new Set<string>();
  let totalTriangles = 0;

  for (let i = 0; i < draft.rigs.length; i++) {
    const rig = draft.rigs[i]!;
    const where = `rigs[${i}]`;
    if (!MODEL_RIG_ID_RE.test(rig.id)) {
      if (rig.id.includes('-')) {
        errors.push(`${where}.id "${rig.id}" must not contain hyphens (use underscores: ^[a-z][a-z0-9_]{0,31}$).`);
      } else {
        errors.push(`${where}.id "${rig.id}" must match ^[a-z][a-z0-9_]{0,31}$.`);
      }
    } else if (seenRigIds.has(rig.id)) {
      errors.push(`${where}.id "${rig.id}" is duplicated.`);
    } else {
      seenRigIds.add(rig.id);
    }

    if (rig.name !== undefined && (rig.name.length < 1 || rig.name.length > 60)) {
      errors.push(`${where}.name must be 1..60 characters.`);
    }

    if (rig.nodes.length < 1) {
      errors.push(`${where} ("${rig.id}") must contain at least 1 node.`);
      continue;
    }
    if (rig.nodes.length > MODEL_PACK_MAX_NODES_PER_RIG) {
      errors.push(`${where} ("${rig.id}") exceeds maximum of ${MODEL_PACK_MAX_NODES_PER_RIG} nodes (${rig.nodes.length}).`);
    }

    const seenNodeNames = new Set<string>();
    for (let j = 0; j < rig.nodes.length; j++) {
      const node = rig.nodes[j]!;
      const nWhere = `${where}.nodes[${j}]`;
      if (!MODEL_NODE_NAME_RE.test(node.name)) {
        errors.push(`${nWhere}.name "${node.name}" must match ^[A-Za-z0-9_-]{1,32}$.`);
      } else if (seenNodeNames.has(node.name)) {
        errors.push(`${nWhere}.name "${node.name}" is duplicated in rig "${rig.id}".`);
      } else {
        seenNodeNames.add(node.name);
      }

      if (node.parent !== undefined) {
        if (!MODEL_NODE_NAME_RE.test(node.parent)) {
          errors.push(`${nWhere}.parent "${node.parent}" is invalid.`);
        } else if (node.parent === node.name) {
          errors.push(`${nWhere} ("${node.name}") cannot parent itself.`);
        }
      }

      if (node.mesh !== undefined) {
        if (!MODEL_FILE_NAME_RE.test(node.mesh)) {
          errors.push(`${nWhere}.mesh "${node.mesh}" is not a valid filename.`);
        } else if (!hasOwn(draft.meshes as Record<string, unknown>, node.mesh)) {
          errors.push(`${nWhere}.mesh "${node.mesh}" is missing from pack files.`);
        } else if (!countedMeshes.has(node.mesh)) {
          countedMeshes.add(node.mesh);
          const bytes = draft.meshes[node.mesh]!;
          if (bytes.byteLength === 0) {
            errors.push(`Mesh "${node.mesh}" is empty.`);
          } else if (bytes.byteLength > MODEL_PACK_MAX_FILE_BYTES) {
            errors.push(`Mesh "${node.mesh}" exceeds ${formatPackBytes(MODEL_PACK_MAX_FILE_BYTES)} per-file limit.`);
          } else {
            try {
              const parsed = parseOsmm(bytes);
              totalTriangles += parsed.triangleCount;
            } catch (e) {
              errors.push(`Mesh "${node.mesh}" is invalid OSMM v1: ${e instanceof Error ? e.message : String(e)}`);
            }
          }
        }
      }

      if (node.texture !== undefined) {
        if (!MODEL_FILE_NAME_RE.test(node.texture)) {
          errors.push(`${nWhere}.texture "${node.texture}" is not a valid filename.`);
        } else if (!hasOwn(draft.textures as Record<string, unknown>, node.texture)) {
          errors.push(`${nWhere}.texture "${node.texture}" is missing from pack files.`);
        } else if (!countedTextures.has(node.texture)) {
          countedTextures.add(node.texture);
          const bytes = draft.textures[node.texture]!;
          if (bytes.byteLength === 0) {
            errors.push(`Texture "${node.texture}" is empty.`);
          } else if (bytes.byteLength > MODEL_PACK_MAX_FILE_BYTES) {
            errors.push(`Texture "${node.texture}" exceeds ${formatPackBytes(MODEL_PACK_MAX_FILE_BYTES)} per-file limit.`);
          } else if (!isPngBytes(bytes)) {
            errors.push(`Texture "${node.texture}" is not a valid PNG file.`);
          }
        }
      }

      if (node.emissive !== undefined && (!isFiniteNum(node.emissive) || node.emissive < 0 || node.emissive > 4)) {
        errors.push(`${nWhere}.emissive must be between 0 and 4.`);
      }
      if (node.double_sided !== undefined && typeof node.double_sided !== 'boolean') {
        errors.push(`${nWhere}.double_sided must be a boolean.`);
      }
      if (node.offset !== undefined && !isVec3(node.offset)) {
        errors.push(`${nWhere}.offset must be [x, y, z] finite numbers.`);
      }
      if (node.pivot !== undefined && node.pivot !== 'c' && node.pivot !== 'lo' && node.pivot !== 'hi') {
        errors.push(`${nWhere}.pivot must be "c", "lo", or "hi".`);
      }

      if (node.motion !== undefined) {
        const m = node.motion;
        if (!MOTION_KIND_SET.has(m.kind)) {
          errors.push(`${nWhere}.motion.kind "${String(m.kind)}" is invalid.`);
        }
        if (m.axis !== undefined && !AXIS_SET.has(m.axis)) {
          errors.push(`${nWhere}.motion.axis "${String(m.axis)}" is invalid.`);
        }
        if (m.speed !== undefined && (!isFiniteNum(m.speed) || m.speed < 0 || m.speed > 1000)) {
          errors.push(`${nWhere}.motion.speed must be between 0 and 1000.`);
        }
        if (m.range !== undefined && (!isFiniteNum(m.range) || m.range < 0 || m.range > 1000)) {
          errors.push(`${nWhere}.motion.range must be between 0 and 1000.`);
        }
        if (m.trigger !== undefined && !TRIGGER_SET.has(m.trigger)) {
          errors.push(`${nWhere}.motion.trigger "${String(m.trigger)}" is invalid.`);
        }
      }

      if (node.light !== undefined) {
        const l = node.light;
        if (!MODEL_HEX6_RE.test(l.color)) {
          errors.push(`${nWhere}.light.color "${l.color}" must be 6 hex digits without prefix.`);
        }
        if (!isFiniteNum(l.range_ft) || l.range_ft < 1 || l.range_ft > 500) {
          errors.push(`${nWhere}.light.range_ft must be between 1 and 500.`);
        }
        if (l.behavior !== undefined && !LIGHT_BEHAVIOR_SET.has(l.behavior)) {
          errors.push(`${nWhere}.light.behavior "${String(l.behavior)}" is invalid.`);
        }
        if (l.cone_deg !== undefined && (!isFiniteNum(l.cone_deg) || l.cone_deg < 1 || l.cone_deg > 89)) {
          errors.push(`${nWhere}.light.cone_deg must be between 1 and 89.`);
        }
      }
    }

    for (const node of rig.nodes) {
      if (node.parent !== undefined && node.parent !== node.name && !seenNodeNames.has(node.parent)) {
        errors.push(`${where}.nodes "${node.name}" references unknown parent "${node.parent}".`);
      }
    }

    const cycleNode = findParentCycle(rig.nodes);
    if (cycleNode !== null) {
      errors.push(`${where} ("${rig.id}") has a parent cycle involving node "${cycleNode}".`);
    }
  }

  const modelsJsonBytes = utf8Encode(buildModelsJson(draft)).byteLength;
  if (modelsJsonBytes > MODEL_JSON_MAX_BYTES) {
    errors.push(`models.json exceeds ${formatPackBytes(MODEL_JSON_MAX_BYTES)}.`);
  }

  if (totalTriangles > MODEL_PACK_MAX_TRIANGLES) {
    errors.push(
      `Model pack exceeds ${MODEL_PACK_MAX_TRIANGLES.toLocaleString()} triangle cap (${totalTriangles.toLocaleString()} tris).`,
    );
  }

  const totalBytes = computeModelPackBytes(draft);
  if (totalBytes > MODEL_PACK_MAX_UNPACKED_BYTES) {
    errors.push(
      `Model pack exceeds ${formatPackBytes(MODEL_PACK_MAX_UNPACKED_BYTES)} unpacked cap (${formatPackBytes(totalBytes)}).`,
    );
  }

  return errors;
}

/** Converts a `ModelPackDraft` into the `PackBuilderDraft` expected by `createPackBuilderFrame`. */
export function buildModelPackBuilderDraft(draft: ModelPackDraft): PackBuilderDraft {
  const refs = collectReferencedAssets(draft.rigs);
  const files: PackBuilderFile[] = [
    { name: 'models.json', bytes: utf8Encode(buildModelsJson(draft)) },
  ];
  for (const meshName of refs.meshes) {
    const bytes = draft.meshes[meshName];
    if (bytes) files.push({ name: meshName, bytes });
  }
  for (const texName of refs.textures) {
    const bytes = draft.textures[texName];
    if (bytes) files.push({ name: texName, bytes });
  }
  return {
    kind: 'models',
    meta: { ...draft.meta },
    files,
  };
}

/**
 * Parses a `PackBuilderDraft` (from `Open Existing Pack…`) back into an editable `ModelPackDraft`
 * with full `models.json` + `.osmm` + `.png` round-trip fidelity.
 */
export function parseModelPackDraft(packDraft: PackBuilderDraft): {
  draft: ModelPackDraft;
  errors: string[];
} {
  const errors: string[] = [];
  const meshes: Record<string, Uint8Array> = {};
  const textures: Record<string, Uint8Array> = {};
  let modelsFile: PackBuilderFile | undefined;

  for (const file of packDraft.files) {
    if (file.name === 'models.json') {
      modelsFile = file;
    } else if (/\.osmm$/i.test(file.name)) {
      meshes[file.name] = file.bytes;
    } else if (/\.png$/i.test(file.name)) {
      textures[file.name] = file.bytes;
    }
  }

  const fallbackMeta: PackBuilderMeta = {
    id: packDraft.meta.id,
    name: packDraft.meta.name,
    version: packDraft.meta.version,
    description: packDraft.meta.description,
  };

  if (!modelsFile) {
    errors.push('Pack is missing models.json.');
    return {
      draft: { meta: fallbackMeta, rigs: [], meshes, textures },
      errors,
    };
  }

  let raw: unknown;
  try {
    raw = JSON.parse(utf8Decode(modelsFile.bytes));
  } catch {
    errors.push('models.json is not valid JSON.');
    return {
      draft: { meta: fallbackMeta, rigs: [], meshes, textures },
      errors,
    };
  }

  if (!isObj(raw) || !Array.isArray(raw['rigs'])) {
    errors.push('models.json must be an object with a "rigs" array.');
    return {
      draft: { meta: fallbackMeta, rigs: [], meshes, textures },
      errors,
    };
  }

  const rigs: ModelRigDef[] = [];
  for (let i = 0; i < raw['rigs'].length; i++) {
    const r = raw['rigs'][i];
    if (!isObj(r)) {
      errors.push(`rigs[${i}] must be an object.`);
      continue;
    }
    const id = typeof r['id'] === 'string' ? r['id'] : `rig_${i + 1}`;
    const name = typeof r['name'] === 'string' ? r['name'] : undefined;
    const rawNodes = Array.isArray(r['nodes']) ? r['nodes'] : [];
    const nodes: ModelNodeDef[] = [];
    for (let j = 0; j < rawNodes.length; j++) {
      const n = rawNodes[j];
      if (!isObj(n)) {
        errors.push(`rigs[${i}].nodes[${j}] must be an object.`);
        continue;
      }
      const nodeName = typeof n['name'] === 'string' ? n['name'] : `node_${j + 1}`;
      const parent = typeof n['parent'] === 'string' ? n['parent'] : undefined;
      const mesh = typeof n['mesh'] === 'string' ? n['mesh'] : undefined;
      const texture = typeof n['texture'] === 'string' ? n['texture'] : undefined;
      const emissive = isFiniteNum(n['emissive']) ? n['emissive'] : undefined;
      const doubleSided = typeof n['double_sided'] === 'boolean' ? n['double_sided'] : undefined;
      const offset = isVec3(n['offset']) ? ([n['offset'][0], n['offset'][1], n['offset'][2]] as const) : undefined;
      const pivot = n['pivot'] === 'c' || n['pivot'] === 'lo' || n['pivot'] === 'hi' ? n['pivot'] : undefined;

      let motion: ModelNodeMotionDef | undefined;
      if (isObj(n['motion'])) {
        const rm = n['motion'];
        const kind = typeof rm['kind'] === 'string' && MOTION_KIND_SET.has(rm['kind'])
          ? (rm['kind'] as ModMotionKind)
          : 'none';
        const axis = typeof rm['axis'] === 'string' && AXIS_SET.has(rm['axis'])
          ? (rm['axis'] as ModAxisValue)
          : undefined;
        const speed = isFiniteNum(rm['speed']) ? rm['speed'] : undefined;
        const range = isFiniteNum(rm['range']) ? rm['range'] : undefined;
        const trigger = typeof rm['trigger'] === 'string' && TRIGGER_SET.has(rm['trigger'])
          ? (rm['trigger'] as ModTriggerValue)
          : undefined;
        motion = {
          kind,
          ...(axis !== undefined ? { axis } : {}),
          ...(speed !== undefined ? { speed } : {}),
          ...(range !== undefined ? { range } : {}),
          ...(trigger !== undefined ? { trigger } : {}),
        };
      }

      let light: ModelNodeLightDef | undefined;
      if (isObj(n['light'])) {
        const rl = n['light'];
        const color = typeof rl['color'] === 'string' ? rl['color'] : DEFAULT_LIGHT_HEX;
        const rangeFt = isFiniteNum(rl['range_ft']) ? rl['range_ft'] : 10;
        const behavior = typeof rl['behavior'] === 'string' && LIGHT_BEHAVIOR_SET.has(rl['behavior'])
          ? (rl['behavior'] as ModLightBehavior)
          : undefined;
        const coneDeg = isFiniteNum(rl['cone_deg']) ? rl['cone_deg'] : undefined;
        light = {
          color,
          range_ft: rangeFt,
          ...(behavior !== undefined ? { behavior } : {}),
          ...(coneDeg !== undefined ? { cone_deg: coneDeg } : {}),
        };
      }

      nodes.push({
        name: nodeName,
        ...(parent !== undefined ? { parent } : {}),
        ...(mesh !== undefined ? { mesh } : {}),
        ...(texture !== undefined ? { texture } : {}),
        ...(emissive !== undefined ? { emissive } : {}),
        ...(doubleSided !== undefined ? { double_sided: doubleSided } : {}),
        ...(offset !== undefined ? { offset } : {}),
        ...(pivot !== undefined ? { pivot } : {}),
        ...(motion !== undefined ? { motion } : {}),
        ...(light !== undefined ? { light } : {}),
      });
    }
    rigs.push({ id, ...(name !== undefined ? { name } : {}), nodes });
  }

  const draft: ModelPackDraft = { meta: fallbackMeta, rigs, meshes, textures };
  errors.push(...validateModelPackDraft(draft));
  return { draft, errors };
}

/** Converts Wavefront `.obj` text into an `OSMM` v1 binary mesh and a new `ModelNodeDef`. */
export function importObjToNode(
  objText: string,
  sourceFileName: string,
  existingMeshes: Readonly<Record<string, Uint8Array>>,
  existingNodes: readonly ModelNodeDef[],
): ImportedNodeResult {
  const mesh = parseObjToOsmm(objText);
  const osmmBytes = serializeOsmm(mesh);
  const fileName = uniqueFileName(sourceFileName, 'osmm', existingMeshes);
  const nodeName = uniqueNodeName(sourceFileName, existingNodes);
  const node: ModelNodeDef = {
    name: nodeName,
    mesh: fileName,
    offset: [0, 0, 0],
    pivot: 'c',
  };
  return { fileName, osmmBytes, mesh, node };
}

/** Converts a glTF 2.0 `.glb` buffer into an `OSMM` v1 binary mesh and a new `ModelNodeDef`. */
export function importGlbToNode(
  glbBytes: Uint8Array,
  sourceFileName: string,
  existingMeshes: Readonly<Record<string, Uint8Array>>,
  existingNodes: readonly ModelNodeDef[],
): ImportedNodeResult {
  const mesh = parseGlbToOsmm(glbBytes);
  const osmmBytes = serializeOsmm(mesh);
  const fileName = uniqueFileName(sourceFileName, 'osmm', existingMeshes);
  const nodeName = uniqueNodeName(sourceFileName, existingNodes);
  const node: ModelNodeDef = {
    name: nodeName,
    mesh: fileName,
    offset: [0, 0, 0],
    pivot: 'c',
  };
  return { fileName, osmmBytes, mesh, node };
}

/** Converts selected Drydock `api.Part` objects into `OSMM` v1 nodes preserving relative offsets. */
export function convertPartsToNodes(
  rawParts: readonly unknown[],
  existingMeshes: Readonly<Record<string, Uint8Array>>,
  existingNodes: readonly ModelNodeDef[],
): { results: ImportedNodeResult[]; skipped: number } {
  const parts = rawParts.filter(isApiPart);
  const skipped = rawParts.length - parts.length;
  if (parts.length === 0) return { results: [], skipped };

  const meshScratch: Record<string, Uint8Array> = { ...existingMeshes };
  const nodeScratch: ModelNodeDef[] = [...existingNodes];
  const entries: { part: api.Part; mesh: OsmmMeshData; center: readonly [number, number, number]; index: number }[] = [];

  let minX = Infinity;
  let minY = Infinity;
  let minZ = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  let maxZ = -Infinity;

  for (let i = 0; i < parts.length; i++) {
    const part = parts[i]!;
    let rawMesh: OsmmMeshData;
    try {
      rawMesh = partToOsmm(part);
    } catch {
      continue;
    }
    const { min, max } = computeOsmmBounds(rawMesh.positions);
    const center: readonly [number, number, number] = [
      (min[0] + max[0]) * 0.5,
      (min[1] + max[1]) * 0.5,
      (min[2] + max[2]) * 0.5,
    ];
    if (min[0] < minX) minX = min[0];
    if (min[1] < minY) minY = min[1];
    if (min[2] < minZ) minZ = min[2];
    if (max[0] > maxX) maxX = max[0];
    if (max[1] > maxY) maxY = max[1];
    if (max[2] > maxZ) maxZ = max[2];

    const centered = partToOsmm(part, { center: true });
    entries.push({ part, mesh: centered, center, index: i });
  }

  if (entries.length === 0) return { results: [], skipped: rawParts.length };

  const originX = (minX + maxX) * 0.5;
  const originY = (minY + maxY) * 0.5;
  const originZ = (minZ + maxZ) * 0.5;

  const results: ImportedNodeResult[] = [];
  for (const entry of entries) {
    const label = getPartDisplayName(entry.part, entry.index);
    const osmmBytes = serializeOsmm(entry.mesh);
    const fileName = uniqueFileName(label, 'osmm', meshScratch);
    const nodeName = uniqueNodeName(label, nodeScratch);
    const offset: readonly [number, number, number] = [
      Math.round((entry.center[0] - originX) * 1000) / 1000,
      Math.round((entry.center[1] - originY) * 1000) / 1000,
      Math.round((entry.center[2] - originZ) * 1000) / 1000,
    ];
    const node: ModelNodeDef = {
      name: nodeName,
      mesh: fileName,
      offset,
      pivot: 'c',
    };
    meshScratch[fileName] = osmmBytes;
    nodeScratch.push(node);
    results.push({ fileName, osmmBytes, mesh: entry.mesh, node });
  }

  return { results, skipped: rawParts.length - results.length };
}

/* ---- Scoped theme-safe styles (CSS custom properties only) ---- */

function ensureStyles(): void {
  if (typeof document === 'undefined' || !document.head) return;
  if (document.getElementById(STYLE_ELEMENT_ID)) return;
  const style = document.createElement('style');
  style.id = STYLE_ELEMENT_ID;
  style.textContent = `
.mpb-root { display: flex; flex-direction: column; gap: 8px; }
.mpb-meters { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)) auto; gap: 8px; align-items: center; padding: 8px; border: 1px solid var(--line); border-radius: 4px; background: var(--bg-panel); }
.mpb-meter { display: flex; flex-direction: column; gap: 4px; font-size: 11px; color: var(--text-dim); }
.mpb-meter-row { display: flex; justify-content: space-between; gap: 8px; }
.mpb-meter-bar { height: 4px; border-radius: 2px; background: var(--bg-field); overflow: hidden; }
.mpb-meter-fill { height: 100%; background: var(--ok); }
.mpb-meter-fill.warn { background: var(--warning); }
.mpb-meter-fill.bad { background: var(--problem); }
.mpb-toolbar { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
.mpb-grid { display: grid; grid-template-columns: 180px minmax(220px, 1fr) 260px; gap: 8px; min-height: 280px; }
.mpb-pane { display: flex; flex-direction: column; gap: 8px; padding: 8px; border: 1px solid var(--line); border-radius: 4px; background: var(--bg-panel); min-width: 0; }
.mpb-pane-head { display: flex; align-items: center; justify-content: space-between; gap: 4px; font-size: 11px; font-weight: 600; color: var(--text-strong); text-transform: uppercase; letter-spacing: 0.04em; }
.mpb-list { display: flex; flex-direction: column; gap: 2px; max-height: 140px; overflow-y: auto; }
.mpb-item { display: flex; align-items: center; justify-content: space-between; gap: 4px; padding: 4px 8px; border: 1px solid transparent; border-radius: 3px; background: transparent; color: var(--text); text-align: left; font-size: 12px; cursor: pointer; }
.mpb-item:hover { background: var(--bg-hover); }
.mpb-item.active { background: var(--accent-bg); border-color: var(--accent); color: var(--text-strong); }
.mpb-field { display: flex; flex-direction: column; gap: 2px; font-size: 11px; color: var(--text-dim); }
.mpb-field-row { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 4px; }
.mpb-pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
.mpb-input, .mpb-select { width: 100%; height: 24px; padding: 0 8px; border: 1px solid var(--line); border-radius: 3px; background: var(--bg-field); color: var(--text); font: inherit; }
.mpb-input:focus, .mpb-select:focus { outline: 1px solid var(--accent); border-color: var(--accent); }
.mpb-check { display: inline-flex; align-items: center; gap: 4px; font-size: 12px; color: var(--text); cursor: pointer; }
.mpb-section { display: flex; flex-direction: column; gap: 4px; padding: 8px; border: 1px solid var(--line); border-radius: 3px; background: var(--bg-app); }
.mpb-preview-box { position: relative; width: 100%; height: 220px; border: 1px solid var(--line); border-radius: 3px; background: var(--bg-app); overflow: hidden; display: flex; align-items: center; justify-content: center; }
.mpb-preview-box canvas { display: block; width: 100%; height: 100%; }
.mpb-preview-fallback { padding: 8px; font-size: 11px; color: var(--text-dim); text-align: center; }
.mpb-pills { display: flex; flex-wrap: wrap; gap: 4px; }
.mpb-pill { height: 22px; padding: 0 8px; border: 1px solid var(--line); border-radius: 3px; background: var(--bg-header); color: var(--text-dim); font-size: 11px; cursor: pointer; }
.mpb-pill.on { border-color: var(--accent); background: var(--accent-bg); color: var(--accent-strong); }
.mpb-note { margin: 0; font-size: 11px; color: var(--text-dim); }
.mpb-note.bad { color: var(--problem); }
.mpb-note.ok { color: var(--ok); }
`;
  document.head.append(style);
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = '',
  text?: string,
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

function makeColorFromHex6(raw: string): THREE.Color {
  const hex = MODEL_HEX6_RE.test(raw) ? Number.parseInt(raw, 16) : VIEW_COLOURS.outlineActive;
  return new THREE.Color(((hex >> 16) & 255) / 255, ((hex >> 8) & 255) / 255, (hex & 255) / 255);
}

function makeThemeColor(hex: number): THREE.Color {
  return new THREE.Color(((hex >> 16) & 255) / 255, ((hex >> 8) & 255) / 255, (hex & 255) / 255);
}

/* ---- Live Three.js orbit preview (headless-safe) ---- */

interface PreviewAnimNode {
  readonly pivotGroup: THREE.Group;
  readonly pivot: readonly [number, number, number];
  readonly motion: ModelNodeMotionDef;
}

interface CachedPreviewTexture {
  readonly texture: THREE.Texture;
  bitmap: ImageBitmap | null;
}

class RigPreviewController {
  readonly container: HTMLElement;
  private renderer: THREE.WebGLRenderer | null = null;
  private scene: THREE.Scene | null = null;
  private camera: THREE.PerspectiveCamera | null = null;
  private rigGroup: THREE.Group | null = null;
  private animNodes: PreviewAnimNode[] = [];
  private texCache = new Map<string, CachedPreviewTexture>();
  private yaw = 0.7;
  private pitch = 0.45;
  private distance = 8;
  private target = new THREE.Vector3(0, 0, 0);
  private dragging = false;
  private lastX = 0;
  private lastY = 0;
  private playing = false;
  private elapsedSec = 0;
  private lastFrameMs = 0;
  private rafId: number | null = null;
  private disposed = false;
  private triggerState: ModTriggerSimState = {
    power: true,
    alert: false,
    ftl: false,
    gear: false,
    seat: false,
    dmg: false,
  };
  private readonly fallbackNote: HTMLElement;

  constructor(container: HTMLElement) {
    this.container = container;
    this.fallbackNote = el('div', 'mpb-preview-fallback', '3D preview unavailable (headless mode).');
    this.initWebGL();
  }

  private initWebGL(): void {
    if (typeof document === 'undefined' || typeof WebGLRenderingContext === 'undefined') {
      this.container.append(this.fallbackNote);
      return;
    }
    const canvas = document.createElement('canvas');
    let renderer: THREE.WebGLRenderer;
    try {
      renderer = new THREE.WebGLRenderer({ canvas, antialias: true, alpha: false });
    } catch {
      this.container.append(this.fallbackNote);
      return;
    }
    renderer.setPixelRatio(Math.min(2, globalThis.devicePixelRatio || 1));
    renderer.setSize(244, 218, false);
    renderer.setClearColor(makeThemeColor(VIEW_COLOURS.uvBackground), 1);

    const scene = new THREE.Scene();
    const grid = new THREE.GridHelper(16, 16, makeThemeColor(VIEW_COLOURS.referenceFrame), makeThemeColor(VIEW_COLOURS.sweepClear));
    grid.rotation.x = Math.PI * 0.5;
    scene.add(grid);

    const amb = new THREE.AmbientLight(makeThemeColor(VIEW_COLOURS.light), 0.7);
    const key = new THREE.DirectionalLight(makeThemeColor(VIEW_COLOURS.light), 1.1);
    key.position.set(8, 6, 10);
    scene.add(amb, key);

    const camera = new THREE.PerspectiveCamera(42, 244 / 218, 0.1, 400);
    this.renderer = renderer;
    this.scene = scene;
    this.camera = camera;
    this.updateCamera();

    canvas.addEventListener('pointerdown', this.onPointerDown);
    canvas.addEventListener('pointermove', this.onPointerMove);
    canvas.addEventListener('pointerup', this.onPointerUp);
    canvas.addEventListener('pointercancel', this.onPointerUp);
    canvas.addEventListener('wheel', this.onWheel, { passive: false });

    this.container.append(canvas);
    this.renderOnce();
  }

  private readonly onPointerDown = (e: PointerEvent): void => {
    this.dragging = true;
    this.lastX = e.clientX;
    this.lastY = e.clientY;
    (e.target as HTMLElement | null)?.setPointerCapture?.(e.pointerId);
  };

  private readonly onPointerMove = (e: PointerEvent): void => {
    if (!this.dragging) return;
    const dx = e.clientX - this.lastX;
    const dy = e.clientY - this.lastY;
    this.lastX = e.clientX;
    this.lastY = e.clientY;
    this.yaw -= dx * 0.01;
    this.pitch = Math.max(-1.45, Math.min(1.45, this.pitch + dy * 0.01));
    this.updateCamera();
    this.renderOnce();
  };

  private readonly onPointerUp = (): void => {
    this.dragging = false;
  };

  private readonly onWheel = (e: WheelEvent): void => {
    e.preventDefault();
    const factor = e.deltaY > 0 ? 1.12 : 0.89;
    this.distance = Math.max(1.2, Math.min(120, this.distance * factor));
    this.updateCamera();
    this.renderOnce();
  };

  private updateCamera(): void {
    const cam = this.camera;
    if (!cam) return;
    const cp = Math.cos(this.pitch);
    cam.position.set(
      this.target.x + this.distance * cp * Math.cos(this.yaw),
      this.target.y + this.distance * cp * Math.sin(this.yaw),
      this.target.z + this.distance * Math.sin(this.pitch),
    );
    cam.up.set(0, 0, 1);
    cam.lookAt(this.target);
  }

  setPlaying(on: boolean): void {
    if (this.playing === on) return;
    this.playing = on;
    if (!on) {
      this.elapsedSec = 0;
      if (this.rafId !== null && typeof cancelAnimationFrame === 'function') {
        cancelAnimationFrame(this.rafId);
      }
      this.rafId = null;
      for (const node of this.animNodes) {
        node.pivotGroup.matrix.identity();
        node.pivotGroup.matrixWorldNeedsUpdate = true;
      }
      this.renderOnce();
      return;
    }
    if (!this.renderer || typeof requestAnimationFrame !== 'function') return;
    this.lastFrameMs = performance.now();
    const step = (now: number): void => {
      if (this.disposed || !this.playing) return;
      const dt = Math.min(0.1, Math.max(0, (now - this.lastFrameMs) * 0.001));
      this.lastFrameMs = now;
      this.elapsedSec += dt;
      this.applyAnimation();
      this.renderOnce();
      this.rafId = requestAnimationFrame(step);
    };
    this.rafId = requestAnimationFrame(step);
  }

  setTriggerState(state: ModTriggerSimState): void {
    this.triggerState = { ...state };
    if (this.playing) this.applyAnimation();
    this.renderOnce();
  }

  updateRig(
    rig: ModelRigDef | null,
    meshes: Readonly<Record<string, Uint8Array>>,
    textures: Readonly<Record<string, Uint8Array>>,
  ): void {
    if (!this.scene || !this.renderer) return;
    this.clearRig();
    if (!rig) {
      this.renderOnce();
      return;
    }

    const root = new THREE.Group();
    const nodeGroups = new Map<string, THREE.Group>();
    const bounds = new THREE.Box3();
    let hasGeometry = false;

    for (const node of rig.nodes) {
      const offsetGroup = new THREE.Group();
      const ox = node.offset?.[0] ?? 0;
      const oy = node.offset?.[1] ?? 0;
      const oz = node.offset?.[2] ?? 0;
      offsetGroup.position.set(ox, oy, oz);

      const pivotGroup = new THREE.Group();
      pivotGroup.matrixAutoUpdate = false;
      offsetGroup.add(pivotGroup);

      let meshMin: readonly [number, number, number] = [0, 0, 0];
      let meshMax: readonly [number, number, number] = [0, 0, 0];

      if (node.mesh && hasOwn(meshes as Record<string, unknown>, node.mesh)) {
        const parsed = tryParseOsmm(meshes[node.mesh]!);
        if (parsed) {
          hasGeometry = true;
          meshMin = parsed.boundsMin;
          meshMax = parsed.boundsMax;
          const geo = new THREE.BufferGeometry();
          geo.setAttribute('position', new THREE.BufferAttribute(parsed.positions, 3));
          geo.setAttribute('normal', new THREE.BufferAttribute(parsed.normals, 3));
          geo.setAttribute('uv', new THREE.BufferAttribute(parsed.uvs, 2));
          geo.setIndex(new THREE.BufferAttribute(parsed.indices, 1));

          const tex = node.texture && hasOwn(textures as Record<string, unknown>, node.texture)
            ? this.getOrCreateTexture(node.texture, textures[node.texture]!)
            : null;
          const emissive = Math.max(0, Math.min(4, node.emissive ?? 0));
          const mat = new THREE.MeshStandardMaterial({
            color: tex ? makeThemeColor(VIEW_COLOURS.textureTint) : makeThemeColor(VIEW_COLOURS.game.hullVoid),
            map: tex,
            emissive: emissive > 0 ? makeThemeColor(VIEW_COLOURS.outlineActive) : makeThemeColor(VIEW_COLOURS.black),
            emissiveIntensity: emissive * 0.5,
            side: node.double_sided ? THREE.DoubleSide : THREE.FrontSide,
            roughness: 0.65,
            metalness: 0.2,
          });
          const mesh = new THREE.Mesh(geo, mat);
          pivotGroup.add(mesh);
        }
      } else {
        const marker = new THREE.Mesh(
          new THREE.OctahedronGeometry(0.18, 0),
          new THREE.MeshBasicMaterial({ color: makeThemeColor(VIEW_COLOURS.outline), wireframe: true }),
        );
        pivotGroup.add(marker);
      }

      if (node.light) {
        const lColor = makeColorFromHex6(node.light.color);
        const glyph = new THREE.Mesh(
          new THREE.SphereGeometry(0.14, 10, 8),
          new THREE.MeshBasicMaterial({ color: lColor }),
        );
        pivotGroup.add(glyph);
        if (node.light.cone_deg !== undefined) {
          const len = Math.min(6, node.light.range_ft);
          const rad = Math.tan(Math.min(85, Math.max(2, node.light.cone_deg)) * DEG_TO_RAD) * len;
          const coneGeo = new THREE.ConeGeometry(rad, len, 14, 1, true);
          coneGeo.rotateX(Math.PI);
          coneGeo.translate(0, len * 0.5, 0);
          pivotGroup.add(
            new THREE.Mesh(
              coneGeo,
              new THREE.MeshBasicMaterial({ color: lColor, wireframe: true, transparent: true, opacity: 0.35 }),
            ),
          );
        } else {
          const rad = Math.min(6, node.light.range_ft);
          pivotGroup.add(
            new THREE.Mesh(
              new THREE.SphereGeometry(rad, 12, 8),
              new THREE.MeshBasicMaterial({ color: lColor, wireframe: true, transparent: true, opacity: 0.2 }),
            ),
          );
        }
      }

      if (node.motion && node.motion.kind !== 'none') {
        const axis = node.motion.axis ?? 'z';
        const pivotKind = node.pivot ?? 'c';
        const pivot = computeModPivot(meshMin, meshMax, axis, pivotKind);
        this.animNodes.push({ pivotGroup, pivot, motion: node.motion });
      }

      const parentGroup = node.parent ? nodeGroups.get(node.parent) : undefined;
      if (parentGroup) parentGroup.add(offsetGroup);
      else root.add(offsetGroup);
      nodeGroups.set(node.name, pivotGroup);
    }

    this.scene.add(root);
    this.rigGroup = root;
    root.updateMatrixWorld(true);
    if (hasGeometry) {
      bounds.setFromObject(root);
      if (!bounds.isEmpty()) {
        bounds.getCenter(this.target);
        const size = new THREE.Vector3();
        bounds.getSize(size);
        const maxDim = Math.max(1, size.x, size.y, size.z);
        this.distance = Math.max(2.5, maxDim * 2.2);
      }
    }
    this.updateCamera();
    if (this.playing) this.applyAnimation();
    this.renderOnce();
  }

  private applyAnimation(): void {
    for (const node of this.animNodes) {
      const m = node.motion;
      if (m.kind === 'none') continue;
      const trigger = m.trigger ?? 'always';
      const active = evalModTrigger(trigger, this.triggerState);
      const axis = m.axis ?? 'z';
      const speedTenths = Math.round((m.speed ?? 1) * (m.kind === 'spin' ? 1 : 10));
      const rangeTenths = Math.round((m.range ?? 1) * 10);
      const xform = computeModMotionTransform(
        { motion: m.kind, axis, speedTenths, rangeTenths, trigger },
        this.elapsedSec,
        active,
        node.pivot,
      );
      node.pivotGroup.matrix.copy(xform.matrix);
      node.pivotGroup.matrixWorldNeedsUpdate = true;
    }
  }

  private getOrCreateTexture(file: string, bytes: Uint8Array): THREE.Texture | null {
    const existing = this.texCache.get(file);
    if (existing) return existing.texture;
    if (typeof createImageBitmap !== 'function' || typeof Blob !== 'function') return null;
    const texture = new THREE.Texture();
    texture.flipY = false;
    texture.colorSpace = THREE.SRGBColorSpace;
    const entry: CachedPreviewTexture = { texture, bitmap: null };
    this.texCache.set(file, entry);
    const blob = new Blob([bytes as Uint8Array<ArrayBuffer>], { type: 'image/png' });
    createImageBitmap(blob, { colorSpaceConversion: 'none', imageOrientation: 'flipY' }).then(
      (bmp) => {
        if (this.disposed || this.texCache.get(file) !== entry) {
          bmp.close();
          return;
        }
        entry.bitmap = bmp;
        texture.image = bmp;
        texture.needsUpdate = true;
        this.renderOnce();
      },
      () => undefined,
    );
    return texture;
  }

  private clearRig(): void {
    this.animNodes = [];
    if (!this.rigGroup || !this.scene) return;
    const sharedTextures = new Set([...this.texCache.values()].map((t) => t.texture));
    this.rigGroup.traverse((obj) => {
      const anyObj = obj as { geometry?: THREE.BufferGeometry; material?: THREE.Material | THREE.Material[] };
      anyObj.geometry?.dispose();
      const mats = Array.isArray(anyObj.material) ? anyObj.material : anyObj.material ? [anyObj.material] : [];
      for (const mat of mats) {
        const m = mat as THREE.Material & { map?: THREE.Texture | null };
        if (m.map && !sharedTextures.has(m.map)) m.map.dispose();
        mat.dispose();
      }
    });
    this.scene.remove(this.rigGroup);
    this.rigGroup = null;
  }

  private renderOnce(): void {
    if (this.disposed || !this.renderer || !this.scene || !this.camera) return;
    this.renderer.render(this.scene, this.camera);
  }

  dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.setPlaying(false);
    this.clearRig();
    for (const entry of this.texCache.values()) {
      entry.texture.dispose();
      entry.bitmap?.close();
    }
    this.texCache.clear();
    if (this.renderer) {
      const canvas = this.renderer.domElement;
      canvas.removeEventListener('pointerdown', this.onPointerDown);
      canvas.removeEventListener('pointermove', this.onPointerMove);
      canvas.removeEventListener('pointerup', this.onPointerUp);
      canvas.removeEventListener('pointercancel', this.onPointerUp);
      canvas.removeEventListener('wheel', this.onWheel);
      this.renderer.dispose();
      this.renderer = null;
    }
    this.scene = null;
    this.camera = null;
  }
}

/* ---- Interactive Model Pack Builder UI ---- */

export function createModelPackBuilder(opts: ModelPackBuilderOptions = {}): ModelPackBuilderHandle {
  ensureStyles();

  let draft: ModelPackDraft = createDefaultModelPackDraft();
  let selectedRigIndex = 0;
  let selectedNodeIndex = 0;
  let statusMessage = '';
  let statusIsError = false;
  let playing = false;
  let triggerState: ModTriggerSimState = {
    power: true,
    alert: false,
    ftl: false,
    gear: false,
    seat: false,
    dmg: false,
  };

  const root = el('div', 'mpb-root');
  const metersEl = el('div', 'mpb-meters');
  const toolbarEl = el('div', 'mpb-toolbar');
  const statusEl = el('p', 'mpb-note', '');
  const gridEl = el('div', 'mpb-grid');
  const treePane = el('div', 'mpb-pane');
  const inspectorPane = el('div', 'mpb-pane');
  const previewPane = el('div', 'mpb-pane');

  const previewBox = el('div', 'mpb-preview-box');
  const preview = new RigPreviewController(previewBox);
  const previewControls = el('div', 'mpb-toolbar');
  const playBtn = el('button', '', 'Play');
  playBtn.type = 'button';
  const pillWrap = el('div', 'mpb-pills');
  const pillBtns = new Map<keyof ModTriggerSimState, HTMLButtonElement>();

  for (const pill of TRIGGER_PILLS) {
    const b = el('button', `mpb-pill ${triggerState[pill.key] ? 'on' : ''}`, pill.label);
    b.type = 'button';
    b.addEventListener('click', () => {
      triggerState = { ...triggerState, [pill.key]: !triggerState[pill.key] };
      b.classList.toggle('on', triggerState[pill.key]);
      preview.setTriggerState(triggerState);
    });
    pillBtns.set(pill.key, b);
    pillWrap.append(b);
  }

  playBtn.addEventListener('click', () => {
    playing = !playing;
    playBtn.textContent = playing ? 'Stop' : 'Play';
    preview.setPlaying(playing);
  });

  previewControls.append(playBtn);
  previewPane.append(
    el('div', 'mpb-pane-head', '3D Preview'),
    previewBox,
    previewControls,
    pillWrap,
  );

  gridEl.append(treePane, inspectorPane, previewPane);
  root.append(metersEl, toolbarEl, statusEl, gridEl);

  const frame = createPackBuilderFrame({
    kind: 'models',
    title: '3D Model Rig Pack Builder',
    getDraft: () => {
      draft.meta = frame.getMeta();
      return buildModelPackBuilderDraft(draft);
    },
    validate: () => {
      draft.meta = frame.getMeta();
      return validateModelPackDraft(draft);
    },
    onLoadDraft: (loaded) => {
      const parsed = parseModelPackDraft(loaded);
      draft = parsed.draft;
      selectedRigIndex = 0;
      selectedNodeIndex = 0;
      frame.setMeta(draft.meta);
      setStatus(
        parsed.errors.length === 0
          ? `Loaded ${draft.rigs.length} rig(s).`
          : `Loaded with ${parsed.errors.length} issue(s): ${parsed.errors[0]}`,
        parsed.errors.length > 0,
      );
      renderAll();
    },
    onChanged: opts.onChanged,
    onBundled: opts.onBundled,
  });
  frame.setMeta(draft.meta);

  // Mount builder body inside the shared pack builder frame content slot.
  const bodyHost = frame.element.querySelector('.pack-builder-content') ?? frame.element;
  bodyHost.append(root);

  function setStatus(msg: string, isError = false): void {
    statusMessage = msg;
    statusIsError = isError;
    statusEl.textContent = msg;
    statusEl.className = `mpb-note ${isError ? 'bad' : msg ? 'ok' : ''}`;
  }

  function currentRig(): ModelRigDef | null {
    if (selectedRigIndex < 0 || selectedRigIndex >= draft.rigs.length) return null;
    return draft.rigs[selectedRigIndex] ?? null;
  }

  function currentNode(): ModelNodeDef | null {
    const rig = currentRig();
    if (!rig || selectedNodeIndex < 0 || selectedNodeIndex >= rig.nodes.length) return null;
    return rig.nodes[selectedNodeIndex] ?? null;
  }

  function notifyChanged(): void {
    frame.refreshStatus();
    opts.onChanged?.();
  }

  function updateNode(updater: (node: ModelNodeDef) => ModelNodeDef): void {
    const rig = currentRig();
    const node = currentNode();
    if (!rig || !node) return;
    const nextNodes = rig.nodes.slice();
    nextNodes[selectedNodeIndex] = updater(node);
    draft.rigs[selectedRigIndex] = { ...rig, nodes: nextNodes };
    renderMeters();
    renderTree();
    preview.updateRig(currentRig(), draft.meshes, draft.textures);
    notifyChanged();
  }

  // Toolbar controls: Add Selected Parts, Import .obj/.glb, Import .png texture.
  const addPartsBtn = el('button', '', 'Add Selected Parts as Rig Nodes');
  addPartsBtn.type = 'button';
  addPartsBtn.addEventListener('click', () => {
    const rig = currentRig();
    if (!rig) {
      setStatus('Add or select a rig first.', true);
      return;
    }
    const rawParts = opts.getSelectedParts?.() ?? [];
    if (rawParts.length === 0) {
      setStatus('No Drydock ship parts are currently selected.', true);
      return;
    }
    const converted = convertPartsToNodes(rawParts, draft.meshes, rig.nodes);
    if (converted.results.length === 0) {
      setStatus('Selected parts contain no exportable triangle geometry.', true);
      return;
    }
    const room = MODEL_PACK_MAX_NODES_PER_RIG - rig.nodes.length;
    if (room <= 0) {
      setStatus(`Rig "${rig.id}" is at the ${MODEL_PACK_MAX_NODES_PER_RIG}-node limit.`, true);
      return;
    }
    const toAdd = converted.results.slice(0, room);
    const nextNodes = [...rig.nodes];
    for (const item of toAdd) {
      draft.meshes[item.fileName] = item.osmmBytes;
      nextNodes.push(item.node);
    }
    draft.rigs[selectedRigIndex] = { ...rig, nodes: nextNodes };
    selectedNodeIndex = nextNodes.length - 1;
    setStatus(`Added ${toAdd.length} part node(s) as OSMM v1.`);
    renderAll();
    notifyChanged();
  });

  const meshInput = document.createElement('input');
  meshInput.type = 'file';
  meshInput.accept = '.obj,.glb,.osmm';
  meshInput.hidden = true;
  meshInput.addEventListener('change', () => {
    const file = meshInput.files?.[0];
    meshInput.value = '';
    if (!file) return;
    const rig = currentRig();
    if (!rig) {
      setStatus('Add or select a rig first.', true);
      return;
    }
    if (rig.nodes.length >= MODEL_PACK_MAX_NODES_PER_RIG) {
      setStatus(`Rig "${rig.id}" is at the ${MODEL_PACK_MAX_NODES_PER_RIG}-node limit.`, true);
      return;
    }
    void (async () => {
      try {
        const lower = file.name.toLowerCase();
        let imported: ImportedNodeResult;
        if (lower.endsWith('.obj')) {
          imported = importObjToNode(await file.text(), file.name, draft.meshes, rig.nodes);
        } else if (lower.endsWith('.glb')) {
          imported = importGlbToNode(new Uint8Array(await file.arrayBuffer()), file.name, draft.meshes, rig.nodes);
        } else if (lower.endsWith('.osmm')) {
          const bytes = new Uint8Array(await file.arrayBuffer());
          const mesh = parseOsmm(bytes);
          const fileName = uniqueFileName(file.name, 'osmm', draft.meshes);
          const nodeName = uniqueNodeName(file.name, rig.nodes);
          imported = { fileName, osmmBytes: bytes, mesh, node: { name: nodeName, mesh: fileName, offset: [0, 0, 0], pivot: 'c' } };
        } else {
          setStatus('Supported mesh formats: .obj, .glb, .osmm.', true);
          return;
        }
        draft.meshes[imported.fileName] = imported.osmmBytes;
        const nextNodes = [...rig.nodes, imported.node];
        draft.rigs[selectedRigIndex] = { ...rig, nodes: nextNodes };
        selectedNodeIndex = nextNodes.length - 1;
        setStatus(`Imported "${imported.fileName}" (${imported.mesh.triangleCount.toLocaleString()} tris).`);
        renderAll();
        notifyChanged();
      } catch (e) {
        setStatus(`Mesh import failed: ${e instanceof Error ? e.message : String(e)}`, true);
      }
    })();
  });

  const importMeshBtn = el('button', '', 'Import .obj / .glb…');
  importMeshBtn.type = 'button';
  importMeshBtn.addEventListener('click', () => meshInput.click());

  const texInput = document.createElement('input');
  texInput.type = 'file';
  texInput.accept = '.png';
  texInput.hidden = true;
  texInput.addEventListener('change', () => {
    const file = texInput.files?.[0];
    texInput.value = '';
    if (!file) return;
    const node = currentNode();
    if (!node) {
      setStatus('Select a node to attach a PNG texture.', true);
      return;
    }
    void (async () => {
      const bytes = new Uint8Array(await file.arrayBuffer());
      if (!isPngBytes(bytes)) {
        setStatus('Selected texture is not a valid PNG file.', true);
        return;
      }
      if (bytes.byteLength > MODEL_PACK_MAX_FILE_BYTES) {
        setStatus(`Texture exceeds ${formatPackBytes(MODEL_PACK_MAX_FILE_BYTES)} limit.`, true);
        return;
      }
      const fileName = uniqueFileName(file.name, 'png', draft.textures);
      draft.textures[fileName] = bytes;
      updateNode((n) => ({ ...n, texture: fileName }));
      setStatus(`Attached texture "${fileName}".`);
      renderInspector();
    })();
  });

  const importTexBtn = el('button', '', 'Import .png Texture…');
  importTexBtn.type = 'button';
  importTexBtn.addEventListener('click', () => texInput.click());

  toolbarEl.append(addPartsBtn, importMeshBtn, importTexBtn, meshInput, texInput);

  function renderMeters(): void {
    metersEl.replaceChildren();
    const tris = countModelPackTriangles(draft);
    const bytes = computeModelPackBytes(draft);
    const triRatio = Math.min(1, tris / MODEL_PACK_MAX_TRIANGLES);
    const byteRatio = Math.min(1, bytes / MODEL_PACK_MAX_UNPACKED_BYTES);

    const triMeter = el('div', 'mpb-meter');
    const triRow = el('div', 'mpb-meter-row');
    triRow.append(el('span', '', 'Triangles'), el('span', '', `${tris.toLocaleString()} / ${MODEL_PACK_MAX_TRIANGLES.toLocaleString()} tris`));
    const triBar = el('div', 'mpb-meter-bar');
    const triFill = el('div', `mpb-meter-fill ${tris > MODEL_PACK_MAX_TRIANGLES ? 'bad' : triRatio > 0.85 ? 'warn' : ''}`);
    triFill.style.width = `${(triRatio * 100).toFixed(1)}%`;
    triBar.append(triFill);
    triMeter.append(triRow, triBar);

    const byteMeter = el('div', 'mpb-meter');
    const byteRow = el('div', 'mpb-meter-row');
    byteRow.append(el('span', '', 'Unpacked Size'), el('span', '', `${formatPackBytes(bytes)} / ${formatPackBytes(MODEL_PACK_MAX_UNPACKED_BYTES)}`));
    const byteBar = el('div', 'mpb-meter-bar');
    const byteFill = el('div', `mpb-meter-fill ${bytes > MODEL_PACK_MAX_UNPACKED_BYTES ? 'bad' : byteRatio > 0.85 ? 'warn' : ''}`);
    byteFill.style.width = `${(byteRatio * 100).toFixed(1)}%`;
    byteBar.append(byteFill);
    byteMeter.append(byteRow, byteBar);

    const activeRig = currentRig();
    const counts = el(
      'div',
      'mpb-note',
      `${draft.rigs.length} / ${MODEL_PACK_MAX_RIGS} rigs · ${activeRig ? activeRig.nodes.length : 0} / ${MODEL_PACK_MAX_NODES_PER_RIG} nodes`,
    );

    metersEl.append(triMeter, byteMeter, counts);
  }

  function renderTree(): void {
    treePane.replaceChildren();

    const rigHead = el('div', 'mpb-pane-head');
    rigHead.append(el('span', '', 'Rigs'));
    const addRigBtn = el('button', '', '+ Rig');
    addRigBtn.type = 'button';
    addRigBtn.disabled = draft.rigs.length >= MODEL_PACK_MAX_RIGS;
    addRigBtn.addEventListener('click', () => {
      if (draft.rigs.length >= MODEL_PACK_MAX_RIGS) return;
      const id = uniqueRigId(`rig_${draft.rigs.length + 1}`, draft.rigs);
      draft.rigs.push({ id, name: `Rig ${draft.rigs.length + 1}`, nodes: [{ name: 'root' }] });
      selectedRigIndex = draft.rigs.length - 1;
      selectedNodeIndex = 0;
      renderAll();
      notifyChanged();
    });
    rigHead.append(addRigBtn);

    const rigList = el('div', 'mpb-list');
    draft.rigs.forEach((rig, i) => {
      const btn = el('button', `mpb-item ${i === selectedRigIndex ? 'active' : ''}`);
      btn.type = 'button';
      btn.append(el('span', '', rig.name ?? rig.id));
      btn.addEventListener('click', () => {
        selectedRigIndex = i;
        selectedNodeIndex = 0;
        renderAll();
      });
      rigList.append(btn);
    });

    const nodeHead = el('div', 'mpb-pane-head');
    nodeHead.append(el('span', '', 'Nodes'));
    const rig = currentRig();
    const addNodeBtn = el('button', '', '+ Node');
    addNodeBtn.type = 'button';
    addNodeBtn.disabled = !rig || rig.nodes.length >= MODEL_PACK_MAX_NODES_PER_RIG;
    addNodeBtn.addEventListener('click', () => {
      const r = currentRig();
      if (!r || r.nodes.length >= MODEL_PACK_MAX_NODES_PER_RIG) return;
      const name = uniqueNodeName(`node_${r.nodes.length + 1}`, r.nodes);
      const nextNodes = [...r.nodes, { name, offset: [0, 0, 0] as const, pivot: 'c' as const }];
      draft.rigs[selectedRigIndex] = { ...r, nodes: nextNodes };
      selectedNodeIndex = nextNodes.length - 1;
      renderAll();
      notifyChanged();
    });
    nodeHead.append(addNodeBtn);

    const nodeList = el('div', 'mpb-list');
    if (rig) {
      const depthOf = (n: ModelNodeDef): number => {
        let d = 0;
        const seen = new Set<string>([n.name]);
        let cur = n.parent;
        while (cur && !seen.has(cur) && d < 8) {
          seen.add(cur);
          d++;
          cur = rig.nodes.find((x) => x.name === cur)?.parent;
        }
        return d;
      };
      rig.nodes.forEach((node, i) => {
        const btn = el('button', `mpb-item ${i === selectedNodeIndex ? 'active' : ''}`);
        btn.type = 'button';
        const indent = depthOf(node);
        btn.style.paddingLeft = `${8 + indent * 12}px`;
        btn.append(el('span', '', node.name));
        btn.addEventListener('click', () => {
          selectedNodeIndex = i;
          renderTree();
          renderInspector();
        });
        nodeList.append(btn);
      });
    }

    treePane.append(rigHead, rigList, nodeHead, nodeList);
  }

  function renderInspector(): void {
    inspectorPane.replaceChildren();
    const rig = currentRig();
    if (!rig) {
      inspectorPane.append(el('p', 'mpb-note', 'Select or add a rig to edit.'));
      return;
    }

    // Rig metadata section.
    const rigHead = el('div', 'mpb-pane-head');
    rigHead.append(el('span', '', 'Rig'));
    const delRigBtn = el('button', '', 'Delete Rig');
    delRigBtn.type = 'button';
    delRigBtn.disabled = draft.rigs.length <= 1;
    delRigBtn.addEventListener('click', () => {
      draft.rigs.splice(selectedRigIndex, 1);
      selectedRigIndex = Math.max(0, selectedRigIndex - 1);
      selectedNodeIndex = 0;
      renderAll();
      notifyChanged();
    });
    rigHead.append(delRigBtn);

    const rigPair = el('div', 'mpb-pair');
    const rigIdField = el('label', 'mpb-field', 'Rig ID (no hyphens)');
    const rigIdInput = el('input', 'mpb-input');
    rigIdInput.type = 'text';
    rigIdInput.value = rig.id;
    rigIdInput.addEventListener('change', () => {
      const next = rigIdInput.value.trim();
      draft.rigs[selectedRigIndex] = { ...rig, id: next };
      if (!MODEL_RIG_ID_RE.test(next)) {
        setStatus(`Invalid rig ID "${next}" (use lowercase letters, digits, underscores; no hyphens).`, true);
      } else {
        setStatus('');
      }
      notifyChanged();
    });
    rigIdField.append(rigIdInput);

    const rigNameField = el('label', 'mpb-field', 'Rig Name');
    const rigNameInput = el('input', 'mpb-input');
    rigNameInput.type = 'text';
    rigNameInput.value = rig.name ?? '';
    rigNameInput.addEventListener('change', () => {
      const next = rigNameInput.value.trim();
      draft.rigs[selectedRigIndex] = { ...rig, ...(next ? { name: next } : { name: undefined }) };
      renderTree();
      notifyChanged();
    });
    rigNameField.append(rigNameInput);
    rigPair.append(rigIdField, rigNameField);

    inspectorPane.append(rigHead, rigPair);

    const node = currentNode();
    if (!node) return;

    const nodeHead = el('div', 'mpb-pane-head');
    nodeHead.append(el('span', '', 'Node'));
    const delNodeBtn = el('button', '', 'Delete Node');
    delNodeBtn.type = 'button';
    delNodeBtn.disabled = rig.nodes.length <= 1;
    delNodeBtn.addEventListener('click', () => {
      const removed = node.name;
      const nextNodes = rig.nodes
        .filter((_, idx) => idx !== selectedNodeIndex)
        .map((n) => (n.parent === removed ? { ...n, parent: undefined } : n));
      draft.rigs[selectedRigIndex] = { ...rig, nodes: nextNodes };
      selectedNodeIndex = Math.max(0, selectedNodeIndex - 1);
      renderAll();
      notifyChanged();
    });
    nodeHead.append(delNodeBtn);
    inspectorPane.append(nodeHead);

    // Name + parent
    const namePair = el('div', 'mpb-pair');
    const nameField = el('label', 'mpb-field', 'Node Name');
    const nameInput = el('input', 'mpb-input');
    nameInput.type = 'text';
    nameInput.value = node.name;
    nameInput.addEventListener('change', () => {
      const nextName = nameInput.value.trim();
      if (!nextName) return;
      const oldName = node.name;
      const nextNodes = rig.nodes.map((n, idx) => {
        if (idx === selectedNodeIndex) return { ...n, name: nextName };
        if (n.parent === oldName) return { ...n, parent: nextName };
        return n;
      });
      draft.rigs[selectedRigIndex] = { ...rig, nodes: nextNodes };
      renderTree();
      notifyChanged();
    });
    nameField.append(nameInput);

    const parentField = el('label', 'mpb-field', 'Parent');
    const parentSelect = el('select', 'mpb-select');
    parentSelect.append(new Option('(root)', ''));
    const descendants = collectDescendants(rig.nodes, node.name);
    for (const candidate of rig.nodes) {
      if (candidate.name === node.name || descendants.has(candidate.name)) continue;
      parentSelect.append(new Option(candidate.name, candidate.name));
    }
    parentSelect.value = node.parent ?? '';
    parentSelect.addEventListener('change', () => {
      const val = parentSelect.value;
      updateNode((n) => ({ ...n, parent: val || undefined }));
    });
    parentField.append(parentSelect);
    namePair.append(nameField, parentField);
    inspectorPane.append(namePair);

    // Mesh + texture
    const assetPair = el('div', 'mpb-pair');
    const meshField = el('label', 'mpb-field', 'Mesh (.osmm)');
    const meshSelect = el('select', 'mpb-select');
    meshSelect.append(new Option('(none)', ''));
    for (const file of Object.keys(draft.meshes).sort()) {
      meshSelect.append(new Option(file, file));
    }
    meshSelect.value = node.mesh ?? '';
    meshSelect.addEventListener('change', () => {
      const val = meshSelect.value;
      updateNode((n) => ({ ...n, mesh: val || undefined }));
    });
    meshField.append(meshSelect);

    const texField = el('label', 'mpb-field', 'Texture (.png)');
    const texSelect = el('select', 'mpb-select');
    texSelect.append(new Option('(none)', ''));
    for (const file of Object.keys(draft.textures).sort()) {
      texSelect.append(new Option(file, file));
    }
    texSelect.value = node.texture ?? '';
    texSelect.addEventListener('change', () => {
      const val = texSelect.value;
      updateNode((n) => ({ ...n, texture: val || undefined }));
    });
    texField.append(texSelect);
    assetPair.append(meshField, texField);
    inspectorPane.append(assetPair);

    // Offset [x, y, z]
    const offField = el('div', 'mpb-field', 'Offset (ft)');
    const offRow = el('div', 'mpb-field-row');
    const curOff = node.offset ?? [0, 0, 0];
    (['x', 'y', 'z'] as const).forEach((axis, idx) => {
      const inp = el('input', 'mpb-input');
      inp.type = 'number';
      inp.step = '0.25';
      inp.setAttribute('aria-label', `offset ${axis}`);
      inp.value = String(curOff[idx] ?? 0);
      inp.addEventListener('change', () => {
        const val = Number(inp.value);
        if (!Number.isFinite(val)) return;
        const next: [number, number, number] = [curOff[0], curOff[1], curOff[2]];
        next[idx] = val;
        updateNode((n) => ({ ...n, offset: next }));
      });
      offRow.append(inp);
    });
    offField.append(offRow);
    inspectorPane.append(offField);

    // Pivot + emissive + double_sided
    const matPair = el('div', 'mpb-pair');
    const pivotField = el('label', 'mpb-field', 'Pivot');
    const pivotSelect = el('select', 'mpb-select');
    pivotSelect.append(new Option('Center (c)', 'c'), new Option('Low (lo)', 'lo'), new Option('High (hi)', 'hi'));
    pivotSelect.value = node.pivot ?? 'c';
    pivotSelect.addEventListener('change', () => {
      updateNode((n) => ({ ...n, pivot: pivotSelect.value as 'c' | 'lo' | 'hi' }));
    });
    pivotField.append(pivotSelect);

    const emField = el('label', 'mpb-field', 'Emissive (0..4)');
    const emInput = el('input', 'mpb-input');
    emInput.type = 'number';
    emInput.min = '0';
    emInput.max = '4';
    emInput.step = '0.1';
    emInput.value = String(node.emissive ?? 0);
    emInput.addEventListener('change', () => {
      const v = Math.max(0, Math.min(4, Number(emInput.value) || 0));
      updateNode((n) => ({ ...n, emissive: v }));
    });
    emField.append(emInput);
    matPair.append(pivotField, emField);
    inspectorPane.append(matPair);

    const dsLabel = el('label', 'mpb-check');
    const dsCheck = el('input');
    dsCheck.type = 'checkbox';
    dsCheck.checked = node.double_sided === true;
    dsCheck.addEventListener('change', () => {
      updateNode((n) => ({ ...n, double_sided: dsCheck.checked }));
    });
    dsLabel.append(dsCheck, el('span', '', 'Double-sided'));
    inspectorPane.append(dsLabel);

    // Motion section
    const motionSec = el('div', 'mpb-section');
    motionSec.append(el('div', 'mpb-pane-head', 'Motion'));
    const curMotion: ModelNodeMotionDef = node.motion ?? { kind: 'none', axis: 'z', speed: 30, range: 1, trigger: 'always' };
    const mPair = el('div', 'mpb-pair');
    const mKindField = el('label', 'mpb-field', 'Kind');
    const mKindSelect = el('select', 'mpb-select');
    for (const k of MOD_MOTION_KINDS) mKindSelect.append(new Option(k, k));
    mKindSelect.value = curMotion.kind;
    mKindSelect.addEventListener('change', () => {
      const kind = mKindSelect.value as ModMotionKind;
      if (kind === 'none') {
        updateNode((n) => ({ ...n, motion: undefined }));
      } else {
        updateNode((n) => ({
          ...n,
          motion: {
            kind,
            axis: n.motion?.axis ?? 'z',
            speed: n.motion?.speed ?? (kind === 'spin' ? 45 : 1),
            range: n.motion?.range ?? 1,
            trigger: n.motion?.trigger ?? 'always',
          },
        }));
      }
      renderInspector();
    });
    mKindField.append(mKindSelect);

    const mAxisField = el('label', 'mpb-field', 'Axis');
    const mAxisSelect = el('select', 'mpb-select');
    for (const a of MOD_AXIS_VALUES) mAxisSelect.append(new Option(a.toUpperCase(), a));
    mAxisSelect.value = curMotion.axis ?? 'z';
    mAxisSelect.disabled = curMotion.kind === 'none';
    mAxisSelect.addEventListener('change', () => {
      updateNode((n) => ({
        ...n,
        motion: n.motion ? { ...n.motion, axis: mAxisSelect.value as ModAxisValue } : undefined,
      }));
    });
    mAxisField.append(mAxisSelect);
    mPair.append(mKindField, mAxisField);
    motionSec.append(mPair);

    if (curMotion.kind !== 'none') {
      const mNums = el('div', 'mpb-field-row');
      const mSpeed = el('input', 'mpb-input');
      mSpeed.type = 'number';
      mSpeed.min = '0';
      mSpeed.max = '1000';
      mSpeed.step = '0.5';
      mSpeed.setAttribute('aria-label', 'motion speed');
      mSpeed.value = String(curMotion.speed ?? 1);
      mSpeed.addEventListener('change', () => {
        const v = Math.max(0, Math.min(1000, Number(mSpeed.value) || 0));
        updateNode((n) => (n.motion ? { ...n, motion: { ...n.motion, speed: v } } : n));
      });

      const mRange = el('input', 'mpb-input');
      mRange.type = 'number';
      mRange.min = '0';
      mRange.max = '1000';
      mRange.step = '0.5';
      mRange.setAttribute('aria-label', 'motion range');
      mRange.value = String(curMotion.range ?? 1);
      mRange.addEventListener('change', () => {
        const v = Math.max(0, Math.min(1000, Number(mRange.value) || 0));
        updateNode((n) => (n.motion ? { ...n, motion: { ...n.motion, range: v } } : n));
      });

      const mTrig = el('select', 'mpb-select');
      for (const t of MOD_TRIGGER_VALUES) mTrig.append(new Option(t, t));
      mTrig.value = curMotion.trigger ?? 'always';
      mTrig.addEventListener('change', () => {
        updateNode((n) => (n.motion ? { ...n, motion: { ...n.motion, trigger: mTrig.value as ModTriggerValue } } : n));
      });
      mNums.append(mSpeed, mRange, mTrig);
      motionSec.append(mNums);
    }
    inspectorPane.append(motionSec);

    // Light section
    const lightSec = el('div', 'mpb-section');
    const lightHead = el('div', 'mpb-pane-head');
    lightHead.append(el('span', '', 'Light'));
    const lightToggle = el('input');
    lightToggle.type = 'checkbox';
    lightToggle.checked = node.light !== undefined;
    lightToggle.addEventListener('change', () => {
      updateNode((n) => ({
        ...n,
        light: lightToggle.checked ? { color: DEFAULT_LIGHT_HEX, range_ft: 12, behavior: 'on' } : undefined,
      }));
      renderInspector();
    });
    lightHead.append(lightToggle);
    lightSec.append(lightHead);

    if (node.light) {
      const l = node.light;
      const lPair = el('div', 'mpb-pair');
      const lColorField = el('label', 'mpb-field', 'Color (6-hex)');
      const lColorInput = el('input', 'mpb-input');
      lColorInput.type = 'text';
      lColorInput.value = l.color;
      lColorInput.addEventListener('change', () => {
        const cleaned = lColorInput.value.trim().replace(/^#/, '');
        updateNode((n) => (n.light ? { ...n, light: { ...n.light, color: cleaned } } : n));
      });
      lColorField.append(lColorInput);

      const lRangeField = el('label', 'mpb-field', 'Range (ft)');
      const lRangeInput = el('input', 'mpb-input');
      lRangeInput.type = 'number';
      lRangeInput.min = '1';
      lRangeInput.max = '500';
      lRangeInput.value = String(l.range_ft);
      lRangeInput.addEventListener('change', () => {
        const v = Math.max(1, Math.min(500, Number(lRangeInput.value) || 1));
        updateNode((n) => (n.light ? { ...n, light: { ...n.light, range_ft: v } } : n));
      });
      lRangeField.append(lRangeInput);
      lPair.append(lColorField, lRangeField);
      lightSec.append(lPair);

      const lPair2 = el('div', 'mpb-pair');
      const lBehField = el('label', 'mpb-field', 'Behavior');
      const lBehSelect = el('select', 'mpb-select');
      for (const b of MOD_LIGHT_BEHAVIORS) lBehSelect.append(new Option(b, b));
      lBehSelect.value = l.behavior ?? 'on';
      lBehSelect.addEventListener('change', () => {
        updateNode((n) => (n.light ? { ...n, light: { ...n.light, behavior: lBehSelect.value as ModLightBehavior } } : n));
      });
      lBehField.append(lBehSelect);

      const lConeField = el('label', 'mpb-field', 'Cone deg (optional)');
      const lConeInput = el('input', 'mpb-input');
      lConeInput.type = 'number';
      lConeInput.min = '1';
      lConeInput.max = '89';
      lConeInput.placeholder = 'point';
      lConeInput.value = l.cone_deg !== undefined ? String(l.cone_deg) : '';
      lConeInput.addEventListener('change', () => {
        const raw = lConeInput.value.trim();
        if (!raw) {
          updateNode((n) => (n.light ? { ...n, light: { ...n.light, cone_deg: undefined } } : n));
          return;
        }
        const v = Math.max(1, Math.min(89, Number(raw) || 1));
        updateNode((n) => (n.light ? { ...n, light: { ...n.light, cone_deg: v } } : n));
      });
      lConeField.append(lConeInput);
      lPair2.append(lBehField, lConeField);
      lightSec.append(lPair2);
    }
    inspectorPane.append(lightSec);
  }

  function renderAll(): void {
    setStatus(statusMessage, statusIsError);
    renderMeters();
    renderTree();
    renderInspector();
    preview.updateRig(currentRig(), draft.meshes, draft.textures);
    preview.setTriggerState(triggerState);
  }

  renderAll();
  frame.refreshStatus();

  return {
    element: frame.element,
    dispose: () => {
      preview.dispose();
      frame.dispose();
    },
  };
}
