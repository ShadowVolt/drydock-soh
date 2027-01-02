// SPDX-License-Identifier: MIT
// The mods and signed asset packs for Preview and the Mod Manager, read from disk by the main process: the kit that comes
// with Drydock (packages/app/mods, `dist/mods` in the app), and for authors the folder in DRYDOCK_MODS_DIR. Each is checked
// as the hook checks it in the game (api/manifest.md of the mods' repository, API 1.3, mod.sig): a broken one never loads.
// One that isn't signed does in Preview, since Preview is no server and a mod is closed in there.
import { createHash, createPublicKey, verify } from 'node:crypto';
import { access, readdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import type { DisplayKind } from '@drydock-soh/core-rs';
import { API_VERSION } from '../shared/mods/layout';
import {
  MAX_ASSET_FILE_BYTES as SHARED_MAX_ASSET_FILE_BYTES,
  MAX_ASSET_PACK_BYTES as SHARED_MAX_ASSET_PACK_BYTES,
  MAX_PACK_FILES,
  MAX_PACK_TRIANGLES as SHARED_MAX_PACK_TRIANGLES,
} from '../shared/mods/limits';
import {
  DISPLAY_BAR_METRICS,
  DISPLAY_COLOR_REF_NAMES,
  DISPLAY_IMAGE_FITS,
  DISPLAY_WIDGET_TYPES,
  MOD_ATTACH_FILTERS,
  MOD_AXIS_VALUES,
  MOD_CATEGORIES,
  MOD_FALLBACKS,
  MOD_GIZMO_KINDS,
  MOD_ICON_KEYS,
  MOD_LIGHT_BEHAVIORS,
  MOD_MOTION_KINDS,
  MOD_PARAM_TYPES,
  MOD_PLACEMENTS,
  MOD_TAG_FAMILIES,
  MOD_TRIGGER_VALUES,
  type DisplayBarMetric,
  type DisplayDef,
  type DisplayImageFit,
  type DisplayLookDef,
  type DisplayPackDef,
  type DisplayPaletteColors,
  type DisplayProjectionDef,
  type DisplayWidgetDef,
  type DisplayWidgetType,
  type ModAssetPackData,
  type ModAttachFilter,
  type ModAxisValue,
  type ModBehaviorDef,
  type ModCategory,
  type ModFallback,
  type ModGizmoDef,
  type ModGizmoKind,
  type ModIconKey,
  type ModKind,
  type ModLightBehavior,
  type ModManifest,
  type ModMotionKind,
  type ModObjectDef,
  type ModOption,
  type ModPack,
  type ModPackType,
  type ModParamDef,
  type ModParamType,
  type ModPlacement,
  type ModsFound,
  type ModTagFamily,
  type ModTagSpec,
  type ModTriggerValue,
  type ModUse,
  type ModelNodeDef,
  type ModelNodeLightDef,
  type ModelNodeMotionDef,
  type ModelPackDef,
  type ModelRigClipDef,
  type ModelRigDef,
  type ModelRigSummary,
} from '../shared/mods/protocol';

export interface TrustedModKey {
  readonly label: string;
  readonly hex: string;
}

/** Trusted P-256 mod signing keys (E2), matching hook/src/mods/signature.cpp. */
export const TRUSTED_MOD_KEYS: readonly TrustedModKey[] = Object.freeze([
  {
    label: 'drydock-official',
    hex: 'b603f50ebdfcd2171be3e8fa78d58039d4389d2a85380bb85a972ad1c44d898d4755bc46ac008a4c1b9f8efb4314a7b8d1ee3b5a96df4053bbfea93513ef23bb',
  },
  {
    label: 'crazykristi drydock mods',
    hex: 'd7c5b462e7941138309df63d65c4bd538e5cb11f1fd3da3f5462296b3d01043414be895415a2b35b96cb40a2363b7d0ef4fbff15386ae2673a2a738a1938f08b',
  },
]);

/** The public half of the primary mods key: x and y, 128 hex digits. Aliased to TRUSTED_MOD_KEYS[0].hex. */
export const MODS_KEY = TRUSTED_MOD_KEYS[0]!.hex;

export const MAX_MANIFEST_BYTES = 256 * 1024;
export const ID_RE = /^[a-z][a-z0-9-]{1,39}$/;
export const TAG_ID_RE = /^[a-z][a-z0-9]{1,15}$/;
export const MODEL_PACK_ID_RE = /^[a-z][a-z0-9]{1,39}$/;
export const DISPLAY_PACK_ID_RE = /^[a-z][a-z0-9]{1,39}$/;
export const MODEL_RIG_ID_RE = /^[a-z][a-z0-9_]{0,31}$/;
export const DISPLAY_KIND_RE = /^[a-z][a-z0-9_]{0,31}$/;
export const RESERVED_DISPLAY_PACK_IDS = new Set(['anim', 'light', 'model', 'x', 'sys']);
export const VALUE_RE = /^[a-z0-9][a-z0-9.-]{0,31}$/;
export const FILE_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}$/;
export const SHA256_RE = /^[0-9a-f]{64}$/;
export const VERSION_RE = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/;
const KIND_RE = /^[a-z]{1,31}$/;
const FN_RE = /^[A-Za-z_][A-Za-z0-9_.$]*$/;
const HEX6_RE = /^[0-9a-fA-F]{6}$/;
const FEATURE_ID_RE = /^[a-z][a-z0-9-]{0,31}$/;
const PARAM_ID_RE = /^[a-z][a-z0-9_-]{0,23}$/;
const NODE_NAME_RE = /^[A-Za-z0-9_-]{1,32}$/;
const MODEL_CLIP_NAME_RE = /^[a-z0-9][a-z0-9_.-]{0,63}$/;
const MAX_CLIPS_PER_RIG = 64;
const MAX_OSMM_JOINTS_MAIN = 64;
const MAX_OSMM_RIG_TRIS_MAIN = 50_000;
const OSMM_JOINT_RECORD_BYTES_MAIN = 124;
const MODEL_CLIP_KEYS = new Set(['name', 'trigger', 'speed', 'loop']);
const MAX_OBJECTS = 64;
const MAX_BEHAVIORS = 64;
const MAX_PARAMS = 16;
const MAX_TEXT_PARAM_LEN = 32;
const MAX_DISPLAYS_IN_PACK = 32;
const MAX_WIDGETS_PER_DISPLAY = 64;
const MAX_RIGS = 64;
const MAX_NODES_PER_RIG = 64;
const MAX_PACK_TRIANGLES = SHARED_MAX_PACK_TRIANGLES;
const CATEGORY_SET = new Set<string>(MOD_CATEGORIES);
const ICON_SET = new Set<string>(MOD_ICON_KEYS);
const PLACEMENT_SET = new Set<string>(MOD_PLACEMENTS);
const ATTACH_FILTER_SET = new Set<string>(MOD_ATTACH_FILTERS);
const FALLBACK_SET = new Set<string>(MOD_FALLBACKS);
const GIZMO_KIND_SET = new Set<string>(MOD_GIZMO_KINDS);
const TAG_FAMILY_SET = new Set<string>(MOD_TAG_FAMILIES);
const PARAM_TYPE_SET = new Set<string>(MOD_PARAM_TYPES);
const AXIS_SET = new Set<string>(MOD_AXIS_VALUES);
const TRIGGER_SET = new Set<string>(MOD_TRIGGER_VALUES);
const MOTION_KIND_SET = new Set<string>(MOD_MOTION_KINDS);
const LIGHT_BEHAVIOR_SET = new Set<string>(MOD_LIGHT_BEHAVIORS);
const WIDGET_TYPE_SET = new Set<string>(DISPLAY_WIDGET_TYPES);
const COLOR_REF_SET = new Set<string>(DISPLAY_COLOR_REF_NAMES);
const BAR_METRIC_SET = new Set<string>(DISPLAY_BAR_METRICS);
const IMAGE_FIT_SET = new Set<string>(DISPLAY_IMAGE_FITS);
const DISPLAY_PNG_FILE_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}\.png$/;
const MAX_DISPLAY_LOOKS = 16;

const DISPLAY_ROOT_KEYS = new Set(['displays']);
const DISPLAY_KEYS = new Set(['kind', 'name', 'hologram', 'background', 'looks', 'widgets', 'projection']);
const DISPLAY_PROJECTION_KEYS = new Set(['height_ft', 'spin_dps', 'opacity', 'tilt_deg']);
const DISPLAY_PALETTE_KEYS = new Set(['bg', 'primary', 'accent', 'warn', 'crit', 'text']);
const DISPLAY_LOOK_KEYS = new Set(['id', 'name', 'bg', 'primary', 'accent', 'warn', 'crit', 'text', 'h']);
const DISPLAY_RECT_KEYS = new Set(['type', 'x', 'y', 'w', 'h', 'fill', 'border', 'radius']);
const DISPLAY_LABEL_KEYS = new Set(['type', 'x', 'y', 'w', 'h', 'text', 'color', 'size', 'align', 'bold']);
const DISPLAY_BAR_KEYS = new Set(['type', 'x', 'y', 'w', 'h', 'metric', 'label', 'orientation', 'color']);
const DISPLAY_ALERT_KEYS = new Set(['type', 'x', 'y', 'w', 'h', 'text_green', 'text_yellow', 'text_red']);
const DISPLAY_SYSTEM_LIST_KEYS = new Set(['type', 'x', 'y', 'w', 'h', 'max_rows', 'compact']);
const DISPLAY_SHIELD_RING_KEYS = new Set(['type', 'x', 'y', 'w', 'h', 'show_labels', 'color']);
const DISPLAY_IMAGE_KEYS = new Set(['type', 'x', 'y', 'w', 'h', 'file', 'opacity', 'fit']);
export const MOD_KINDS = new Set<ModKind>(['mod', 'assets']);
export const PACK_TYPES = new Set<ModPackType>(['voice', 'klaxon', 'models', 'displays', 'npc']);
export const USES = new Set<ModUse>([
  'ship',
  'shape',
  'contacts',
  'events',
  'panels',
  'holograms',
  'mixins',
  'audio',
  'effects',
  'lights',
  'parts',
  'packs',
  'view',
  'starmap',
  'combat',
  'music',
  'files',
  'actors',
  'world',
  'ui',
  'storage',
]);

const isObj = (x: unknown): x is Record<string, unknown> => typeof x === 'object' && x !== null && !Array.isArray(x);
const isInt = (x: unknown, min: number, max: number): x is number => typeof x === 'number' && Number.isInteger(x) && x >= min && x <= max;
const isFiniteNum = (x: unknown): x is number => typeof x === 'number' && Number.isFinite(x);

function isVec3(x: unknown): x is readonly [number, number, number] {
  return Array.isArray(x) && x.length === 3 && isFiniteNum(x[0]) && isFiniteNum(x[1]) && isFiniteNum(x[2]);
}

function readParamDef(raw: unknown, where: string): ModParamDef | string {
  if (!isObj(raw)) return `${where} must be an object`;
  const id = raw['id'];
  const name = raw['name'];
  const description = raw['description'];
  const type = raw['type'];
  if (typeof id !== 'string' || !PARAM_ID_RE.test(id)) return `${where} has invalid param id`;
  if (typeof name !== 'string' || name.length < 1 || name.length > 40) return `${where}.${id} has invalid name`;
  if (description !== undefined && (typeof description !== 'string' || description.length < 1 || description.length > 160)) {
    return `${where}.${id} has invalid description`;
  }
  if (typeof type !== 'string' || !PARAM_TYPE_SET.has(type)) return `${where}.${id} has invalid param type`;
  const base = { id, name, ...(description !== undefined ? { description } : {}) };

  switch (type as ModParamType) {
    case 'choice': {
      const rawChoices = raw['choices'];
      const def = raw['default'];
      if (!Array.isArray(rawChoices) || rawChoices.length < 1 || rawChoices.length > 32) return `${where}.${id} has invalid choices`;
      const choices: { value: string; name: string }[] = [];
      const seenValues = new Set<string>();
      for (const c of rawChoices) {
        if (!isObj(c) || typeof c['value'] !== 'string' || !VALUE_RE.test(c['value']) || seenValues.has(c['value']) || typeof c['name'] !== 'string' || c['name'].length < 1 || c['name'].length > 60) {
          return `${where}.${id} has invalid choice entry`;
        }
        seenValues.add(c['value']);
        choices.push({ value: c['value'], name: c['name'] });
      }
      if (typeof def !== 'string' || !seenValues.has(def)) return `${where}.${id} default is not in choices`;
      return { ...base, type: 'choice', choices, default: def };
    }
    case 'number':
    case 'range': {
      const min = raw['min'];
      const max = raw['max'];
      const step = raw['step'];
      const def = raw['default'];
      const unit = raw['unit'];
      const scale = raw['scale'];
      if (!isFiniteNum(min) || !isFiniteNum(max) || min > max) return `${where}.${id} has invalid min/max`;
      if (!isFiniteNum(step) || step <= 0) return `${where}.${id} has invalid step`;
      if (!isFiniteNum(def) || def < min || def > max) return `${where}.${id} has default out of range`;
      if (unit !== undefined && (typeof unit !== 'string' || unit.length < 1 || unit.length > 16)) return `${where}.${id} has invalid unit`;
      if (scale !== undefined && !isInt(scale, 1, 10_000)) return `${where}.${id} has invalid scale`;
      return {
        ...base,
        type: type as 'number' | 'range',
        min,
        max,
        step,
        default: def,
        ...(unit !== undefined ? { unit } : {}),
        ...(scale !== undefined ? { scale } : {}),
      };
    }
    case 'color': {
      const def = raw['default'];
      if (typeof def !== 'string' || !HEX6_RE.test(def)) return `${where}.${id} has invalid hex color default`;
      return { ...base, type: 'color', default: def };
    }
    case 'toggle': {
      const def = raw['default'];
      const onToken = raw['on_token'];
      if (typeof def !== 'boolean') return `${where}.${id} has invalid boolean default`;
      if (onToken !== undefined && (typeof onToken !== 'string' || onToken.length < 1 || onToken.length > 32 || /\s/.test(onToken))) {
        return `${where}.${id} has invalid on_token`;
      }
      return { ...base, type: 'toggle', default: def, ...(onToken !== undefined ? { on_token: onToken } : {}) };
    }
    case 'axis': {
      const def = raw['default'];
      if (typeof def !== 'string' || !AXIS_SET.has(def)) return `${where}.${id} has invalid axis default`;
      return { ...base, type: 'axis', default: def as ModAxisValue };
    }
    case 'trigger': {
      const def = raw['default'];
      if (typeof def !== 'string' || !TRIGGER_SET.has(def)) return `${where}.${id} has invalid trigger default`;
      return { ...base, type: 'trigger', default: def as ModTriggerValue };
    }
    case 'text': {
      const def = raw['default'];
      const maxLen = raw['max_length'];
      if (maxLen !== undefined && !isInt(maxLen, 1, MAX_TEXT_PARAM_LEN)) return `${where}.${id} has invalid max_length`;
      const cap = maxLen ?? MAX_TEXT_PARAM_LEN;
      if (typeof def !== 'string' || def.length > cap || /\s/.test(def)) {
        return `${where}.${id} has invalid text default (max ${cap} chars, no whitespace)`;
      }
      return { ...base, type: 'text', default: def, ...(maxLen !== undefined ? { max_length: maxLen } : {}) };
    }
    case 'pack-ref': {
      const packType = raw['pack_type'];
      const def = raw['default'];
      if (typeof packType !== 'string' || !PACK_TYPES.has(packType as ModPackType)) return `${where}.${id} has invalid pack_type`;
      if (def !== undefined && (typeof def !== 'string' || (def.length > 0 && !ID_RE.test(def)))) {
        return `${where}.${id} has invalid pack-ref default`;
      }
      return { ...base, type: 'pack-ref', pack_type: packType as ModPackType, ...(def !== undefined ? { default: def } : {}) };
    }
  }
}

function readGizmoDef(raw: unknown, paramIds: ReadonlySet<string>, where: string): ModGizmoDef | string {
  if (!isObj(raw)) return `${where}.gizmo must be an object`;
  const kind = raw['kind'];
  if (typeof kind !== 'string' || !GIZMO_KIND_SET.has(kind)) return `${where}.gizmo has invalid kind`;
  switch (kind as ModGizmoKind) {
    case 'panel':
    case 'hologram':
    case 'motion':
    case 'light':
    case 'model':
      return { kind: kind as 'panel' | 'hologram' | 'motion' | 'light' | 'model' };
    case 'sphere': {
      const color = raw['color'];
      const rangeParam = raw['range_param'];
      if (color !== undefined && (typeof color !== 'string' || !HEX6_RE.test(color))) return `${where}.gizmo has invalid color`;
      if (rangeParam !== undefined && (typeof rangeParam !== 'string' || !paramIds.has(rangeParam))) return `${where}.gizmo range_param not found in params`;
      return { kind: 'sphere', ...(color !== undefined ? { color } : {}), ...(rangeParam !== undefined ? { range_param: rangeParam } : {}) };
    }
    case 'cone': {
      const color = raw['color'];
      const rangeParam = raw['range_param'];
      const angleDeg = raw['angle_deg'];
      if (color !== undefined && (typeof color !== 'string' || !HEX6_RE.test(color))) return `${where}.gizmo has invalid color`;
      if (rangeParam !== undefined && (typeof rangeParam !== 'string' || !paramIds.has(rangeParam))) return `${where}.gizmo range_param not found in params`;
      if (angleDeg !== undefined && (!isFiniteNum(angleDeg) || angleDeg < 1 || angleDeg > 89)) return `${where}.gizmo has invalid angle_deg`;
      return {
        kind: 'cone',
        ...(color !== undefined ? { color } : {}),
        ...(rangeParam !== undefined ? { range_param: rangeParam } : {}),
        ...(angleDeg !== undefined ? { angle_deg: angleDeg } : {}),
      };
    }
    case 'pin': {
      const color = raw['color'];
      if (color !== undefined && (typeof color !== 'string' || !HEX6_RE.test(color))) return `${where}.gizmo has invalid color`;
      return { kind: 'pin', ...(color !== undefined ? { color } : {}) };
    }
    case 'box': {
      const color = raw['color'];
      const sizeParam = raw['size_param'];
      if (color !== undefined && (typeof color !== 'string' || !HEX6_RE.test(color))) return `${where}.gizmo has invalid color`;
      if (sizeParam !== undefined && (typeof sizeParam !== 'string' || !paramIds.has(sizeParam))) return `${where}.gizmo size_param not found in params`;
      return { kind: 'box', ...(color !== undefined ? { color } : {}), ...(sizeParam !== undefined ? { size_param: sizeParam } : {}) };
    }
  }
}

function readTagSpec(raw: unknown, modId: string, paramIds: ReadonlySet<string>, where: string): ModTagSpec | string {
  if (!isObj(raw)) return `${where}.tag must be an object`;
  const family = raw['family'];
  const prefix = raw['prefix'];
  const format = raw['format'];
  if (typeof family !== 'string' || !TAG_FAMILY_SET.has(family)) return `${where}.tag has invalid family`;
  if (typeof prefix !== 'string' || prefix.length < 1 || prefix.length > 96 || /\s/.test(prefix)) return `${where}.tag has invalid prefix`;
  if (typeof format !== 'string' || format.length < 1 || format.length > 127 || /\s/.test(format)) return `${where}.tag has invalid format`;

  if (family === 'custom') {
    const requiredPrefix = `#osm1-x-${modId}-`;
    if (!prefix.startsWith(requiredPrefix) || prefix.length <= requiredPrefix.length) {
      return `${where}.tag.prefix "${prefix}" must start with "${requiredPrefix}"`;
    }
    if (!format.startsWith(prefix)) {
      return `${where}.tag.format "${format}" must start with prefix "${prefix}"`;
    }
    let depth = 0;
    for (let i = 0; i < format.length; i++) {
      const ch = format[i];
      if (ch === '[') depth++;
      else if (ch === ']') {
        depth--;
        if (depth < 0) return `${where}.tag.format has unmatched "]"`;
      }
    }
    if (depth !== 0) return `${where}.tag.format has unclosed "["`;
    const placeholderRe = /\{([^}]*)\}/g;
    let m: RegExpExecArray | null;
    while ((m = placeholderRe.exec(format)) !== null) {
      const key = m[1]!;
      if (!paramIds.has(key)) return `${where}.tag.format references unknown param "${key}"`;
    }
  }

  return { family: family as ModTagFamily, prefix, format };
}

function readFeatureEntry<T extends boolean>(
  raw: unknown,
  modId: string,
  requirePlacementAndFallback: T,
  seenIds: Set<string>,
  where: string,
): (T extends true ? ModObjectDef : ModBehaviorDef) | string {
  if (!isObj(raw)) return `${where} must be an object`;
  const id = raw['id'];
  if (typeof id !== 'string' || !FEATURE_ID_RE.test(id)) return `${where} has invalid id`;
  if (seenIds.has(id)) return `${where} has duplicate id "${id}"`;
  seenIds.add(id);

  const name = raw['name'];
  if (typeof name !== 'string' || name.length < 1 || name.length > 60) return `${where}.${id} has invalid name`;
  const description = raw['description'];
  if (typeof description !== 'string' || description.length < 1 || description.length > 240) return `${where}.${id} has invalid description`;
  const category = raw['category'];
  if (typeof category !== 'string' || !CATEGORY_SET.has(category)) return `${where}.${id} has invalid category`;
  const icon = raw['icon'];
  if (typeof icon !== 'string' || !ICON_SET.has(icon)) return `${where}.${id} has invalid icon`;

  const placement = raw['placement'];
  if (requirePlacementAndFallback) {
    if (typeof placement !== 'string' || !PLACEMENT_SET.has(placement)) return `${where}.${id} has invalid placement`;
  } else if (placement !== undefined && (typeof placement !== 'string' || !PLACEMENT_SET.has(placement))) {
    return `${where}.${id} has invalid placement`;
  }

  const attachFilter = raw['attach_filter'];
  if (attachFilter !== undefined && (typeof attachFilter !== 'string' || !ATTACH_FILTER_SET.has(attachFilter))) {
    return `${where}.${id} has invalid attach_filter`;
  }

  const defaultSizeFt = raw['default_size_ft'];
  if (defaultSizeFt !== undefined) {
    if (!isVec3(defaultSizeFt) || defaultSizeFt.some((v) => v < 0.1 || v > 100)) {
      return `${where}.${id} has invalid default_size_ft`;
    }
  }

  const fallback = raw['fallback'];
  if (requirePlacementAndFallback) {
    if (typeof fallback !== 'string' || !FALLBACK_SET.has(fallback)) return `${where}.${id} has invalid fallback`;
  } else if (fallback !== undefined && (typeof fallback !== 'string' || !FALLBACK_SET.has(fallback))) {
    return `${where}.${id} has invalid fallback`;
  }

  let runtimeHidden: boolean | undefined;
  if (requirePlacementAndFallback && raw['runtime_hidden'] !== undefined) {
    if (typeof raw['runtime_hidden'] !== 'boolean') return `${where}.${id} has invalid runtime_hidden`;
    runtimeHidden = raw['runtime_hidden'];
  }

  const rawParams = raw['params'];
  if (!Array.isArray(rawParams) || rawParams.length > MAX_PARAMS) return `${where}.${id} params must be an array (max ${MAX_PARAMS})`;
  const params: ModParamDef[] = [];
  const paramIds = new Set<string>();
  for (let i = 0; i < rawParams.length; i++) {
    const p = readParamDef(rawParams[i], `${where}.${id}.params[${i}]`);
    if (typeof p === 'string') return p;
    if (paramIds.has(p.id)) return `${where}.${id} has duplicate param id "${p.id}"`;
    paramIds.add(p.id);
    params.push(p);
  }

  const gizmo = readGizmoDef(raw['gizmo'], paramIds, `${where}.${id}`);
  if (typeof gizmo === 'string') return gizmo;
  const tag = readTagSpec(raw['tag'], modId, paramIds, `${where}.${id}`);
  if (typeof tag === 'string') return tag;
  if (runtimeHidden === true && tag.family !== 'custom') {
    return `${where}.${id} runtime_hidden requires tag.family "custom"`;
  }

  const entry = {
    id,
    name,
    description,
    category: category as ModCategory,
    icon: icon as ModIconKey,
    ...(placement !== undefined ? { placement: placement as ModPlacement } : {}),
    ...(attachFilter !== undefined ? { attach_filter: attachFilter as ModAttachFilter } : {}),
    ...(defaultSizeFt !== undefined ? { default_size_ft: [defaultSizeFt[0], defaultSizeFt[1], defaultSizeFt[2]] as const } : {}),
    ...(fallback !== undefined ? { fallback: fallback as ModFallback } : {}),
    ...(runtimeHidden !== undefined ? { runtime_hidden: runtimeHidden } : {}),
    gizmo,
    tag,
    params,
  };
  return entry as unknown as T extends true ? ModObjectDef : ModBehaviorDef;
}

/** mod.json (API 1.0, 1.1, 1.2, and 1.3), at most 256 KB; a string says which field is wrong. */
export function readManifest(text: string): ModManifest | string {
  if (Buffer.byteLength(text, 'utf8') > MAX_MANIFEST_BYTES) return 'mod.json exceeds 256 KB';
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return 'mod.json is not valid JSON';
  }
  if (!isObj(raw)) return 'mod.json must be an object';

  const id = raw['id'];
  if (typeof id !== 'string' || !ID_RE.test(id)) return 'invalid id';
  if (RESERVED_DISPLAY_PACK_IDS.has(id)) {
    return `id "${id}" is reserved and cannot be used`;
  }

  let tagId: string | undefined;
  if (raw['tag_id'] !== undefined) {
    if (typeof raw['tag_id'] !== 'string' || !TAG_ID_RE.test(raw['tag_id'])) {
      return 'invalid tag_id';
    }
    if (RESERVED_DISPLAY_PACK_IDS.has(raw['tag_id'])) {
      return `tag_id "${raw['tag_id']}" is reserved and cannot be used`;
    }
    tagId = raw['tag_id'];
  }

  const name = raw['name'];
  if (typeof name !== 'string' || name.length < 1 || name.length > 60) return 'invalid name';

  const description = raw['description'];
  if (typeof description !== 'string' || description.length < 1 || description.length > 400) return 'invalid description';

  const version = raw['version'];
  if (typeof version !== 'string' || !VERSION_RE.test(version)) return 'invalid version';

  const api = raw['api'];
  if (!Array.isArray(api) || api.length !== 2 || !isInt(api[0], 1, 65535) || !isInt(api[1], 0, 65535)) {
    return 'invalid api';
  }

  let kind: ModKind | undefined;
  if (raw['kind'] !== undefined) {
    if (typeof raw['kind'] !== 'string' || !MOD_KINDS.has(raw['kind'] as ModKind)) return 'invalid kind';
    kind = raw['kind'] as ModKind;
  }

  let defaultEnabled: boolean | undefined;
  if (raw['default_enabled'] !== undefined) {
    if (typeof raw['default_enabled'] !== 'boolean') return 'invalid default_enabled';
    defaultEnabled = raw['default_enabled'];
  }

  let packType: ModPackType | undefined;
  if (raw['pack_type'] !== undefined) {
    if (typeof raw['pack_type'] !== 'string' || !PACK_TYPES.has(raw['pack_type'] as ModPackType)) return 'invalid pack_type';
    packType = raw['pack_type'] as ModPackType;
  }

  const rawDisplays = raw['displays'];
  if (!Array.isArray(rawDisplays) || rawDisplays.length > 32) return 'invalid displays';
  const displays: DisplayKind[] = [];
  const seenKinds = new Set<string>();
  for (const d of rawDisplays) {
    if (!isObj(d) || typeof d['kind'] !== 'string' || !KIND_RE.test(d['kind']) || typeof d['hologram'] !== 'boolean' || seenKinds.has(d['kind'])) {
      return 'invalid displays entry';
    }
    seenKinds.add(d['kind']);
    displays.push({ kind: d['kind'], hologram: d['hologram'] });
  }

  const rawUses = raw['uses'];
  if (!Array.isArray(rawUses)) return 'invalid uses';
  const uses: ModUse[] = [];
  const seenUses = new Set<string>();
  for (const u of rawUses) {
    if (typeof u !== 'string' || !USES.has(u as ModUse) || seenUses.has(u)) return 'invalid uses entry';
    seenUses.add(u);
    uses.push(u as ModUse);
  }

  const native = raw['native'];
  if (native !== null && (typeof native !== 'string' || !FILE_RE.test(native))) return 'invalid native';

  let nativeLinux: string | null | undefined;
  if (raw['native_linux'] !== undefined) {
    const nl = raw['native_linux'];
    if (nl !== null && (typeof nl !== 'string' || !FILE_RE.test(nl))) return 'invalid native_linux';
    nativeLinux = nl;
  }

  const preview = raw['preview'];
  if (preview !== null && (typeof preview !== 'string' || !FILE_RE.test(preview))) return 'invalid preview';

  let wasm: string | null | undefined;
  if (raw['wasm'] !== undefined) {
    const w = raw['wasm'];
    if (w !== null && (typeof w !== 'string' || !FILE_RE.test(w))) return 'invalid wasm';
    wasm = w;
  }

  const rawOptions = raw['options'];
  if (!Array.isArray(rawOptions) || rawOptions.length > 32) return 'invalid options';
  const options: ModOption[] = [];
  const seenOptions = new Set<string>();
  for (const o of rawOptions) {
    if (!isObj(o)) return 'invalid options entry';
    const oid = o['id'];
    const oname = o['name'];
    const odesc = o['description'];
    const rawType = o['type'];
    if (typeof oid !== 'string' || !ID_RE.test(oid) || seenOptions.has(oid)) return 'invalid option id';
    seenOptions.add(oid);
    if (typeof oname !== 'string' || oname.length < 1 || oname.length > 60) return 'invalid option name';
    if (odesc !== undefined && (typeof odesc !== 'string' || odesc.length < 1 || odesc.length > 160)) {
      return 'invalid option description';
    }
    const optType = rawType === undefined ? 'choice' : rawType;
    if (optType === 'choice') {
      const odef = o['default'];
      const ochoices = o['choices'];
      if (typeof odef !== 'string' || !VALUE_RE.test(odef)) return 'invalid option default';
      if (!Array.isArray(ochoices) || ochoices.length < 2 || ochoices.length > 32) return 'invalid option choices';
      const choices: { value: string; name: string }[] = [];
      const seenValues = new Set<string>();
      for (const c of ochoices) {
        if (!isObj(c) || typeof c['value'] !== 'string' || !VALUE_RE.test(c['value']) || seenValues.has(c['value']) || typeof c['name'] !== 'string' || c['name'].length < 1 || c['name'].length > 60) {
          return 'invalid option choice';
        }
        seenValues.add(c['value']);
        choices.push({ value: c['value'], name: c['name'] });
      }
      if (!choices.some((c) => c.value === odef)) return 'option default is not in choices';
      options.push({
        id: oid,
        name: oname,
        ...(rawType === 'choice' ? { type: 'choice' as const } : {}),
        ...(odesc !== undefined ? { description: odesc } : {}),
        default: odef,
        choices,
      });
    } else if (optType === 'folder') {
      options.push({
        id: oid,
        name: oname,
        type: 'folder',
        ...(odesc !== undefined ? { description: odesc } : {}),
      });
    } else if (optType === 'pack-ref') {
      const optPackType = o['pack_type'];
      const odef = o['default'];
      if (typeof optPackType !== 'string' || !PACK_TYPES.has(optPackType as ModPackType)) {
        return 'invalid option pack_type';
      }
      if (odef !== undefined && (typeof odef !== 'string' || (odef.length > 0 && !ID_RE.test(odef)))) {
        return 'invalid option default';
      }
      options.push({
        id: oid,
        name: oname,
        type: 'pack-ref',
        pack_type: optPackType as ModPackType,
        ...(odef !== undefined ? { default: odef } : {}),
        ...(odesc !== undefined ? { description: odesc } : {}),
      });
    } else {
      return 'invalid option type';
    }
  }

  const rawMixins = raw['mixins'];
  if (!Array.isArray(rawMixins) || rawMixins.length > 256) return 'invalid mixins';
  if (rawMixins.length > 0 && !seenUses.has('mixins')) return 'mixins requires "mixins" in uses';
  const seenFunctions = new Set<string>();
  for (const m of rawMixins) {
    if (!isObj(m)) return 'invalid mixins entry';
    const fn = m['function'];
    const fps = m['fingerprints'];
    const order = m['order'];
    const alone = m['alone'];
    if (typeof fn !== 'string' || fn.length > 1000 || !FN_RE.test(fn) || seenFunctions.has(fn)) return 'invalid mixin function';
    seenFunctions.add(fn);
    if (!Array.isArray(fps)) return 'invalid mixin fingerprints';
    const seenFp = new Set<string>();
    for (const fp of fps) {
      if (typeof fp !== 'string' || !SHA256_RE.test(fp) || seenFp.has(fp)) return 'invalid mixin fingerprint';
      seenFp.add(fp);
    }
    if (!isInt(order, 0, 1000) || typeof alone !== 'boolean') return 'invalid mixin order or alone';
  }

  const rawFiles = raw['files'];
  if (!isObj(rawFiles)) return 'invalid files';
  const fileEntries = Object.entries(rawFiles);
  if (fileEntries.length > MAX_PACK_FILES) return 'too many files entries';
  const files: Record<string, string> = {};
  for (const [k, v] of fileEntries) {
    if (!FILE_RE.test(k) || typeof v !== 'string' || !SHA256_RE.test(v)) return 'invalid files entry';
    files[k] = v;
  }

  // API 1.1 cross-field rules matching api/manifest.md and tools/manifest.mjs.
  const effectiveKind: ModKind = kind ?? 'mod';
  if (effectiveKind === 'assets') {
    if (native !== null) return 'assets pack must set native to null';
    if (nativeLinux !== undefined && nativeLinux !== null) return 'assets pack must omit native_linux or set it to null';
    if (preview !== null) return 'assets pack must set preview to null';
    if (wasm !== undefined && wasm !== null) return 'assets pack must omit wasm or set it to null';
    if (uses.length > 0) return 'assets pack must have empty uses';
    if (Array.isArray(raw['objects']) && raw['objects'].length > 0) return 'assets pack cannot declare objects';
    if (Array.isArray(raw['behaviors']) && raw['behaviors'].length > 0) return 'assets pack cannot declare behaviors';
  } else if (seenUses.has('mixins')) {
    if (native === null && !nativeLinux) return 'mixin mod must specify native or native_linux';
  } else if (native === null && !nativeLinux && !wasm && preview === null) {
    return 'mod must specify native, native_linux, wasm, or preview';
  }

  if (packType === 'models' && !MODEL_PACK_ID_RE.test(id)) {
    return `models pack id "${id}" must not contain hyphens`;
  }
  if (packType === 'displays' && !DISPLAY_PACK_ID_RE.test(id)) {
    return `displays pack id "${id}" must not contain hyphens`;
  }
  if ((displays.length > 0 || packType === 'displays') && RESERVED_DISPLAY_PACK_IDS.has(id)) {
    return `id "${id}" is reserved and cannot be used as a display pack id`;
  }

  let objects: ModObjectDef[] | undefined;
  let behaviors: ModBehaviorDef[] | undefined;
  const seenFeatureIds = new Set<string>();
  if (raw['objects'] !== undefined) {
    const rawObjects = raw['objects'];
    if (!Array.isArray(rawObjects) || rawObjects.length > MAX_OBJECTS) return `invalid objects (max ${MAX_OBJECTS})`;
    objects = [];
    for (let i = 0; i < rawObjects.length; i++) {
      const obj = readFeatureEntry(rawObjects[i], id, true, seenFeatureIds, `objects[${i}]`);
      if (typeof obj === 'string') return obj;
      objects.push(obj);
    }
  }
  if (raw['behaviors'] !== undefined) {
    const rawBehaviors = raw['behaviors'];
    if (!Array.isArray(rawBehaviors) || rawBehaviors.length > MAX_BEHAVIORS) return `invalid behaviors (max ${MAX_BEHAVIORS})`;
    behaviors = [];
    for (let i = 0; i < rawBehaviors.length; i++) {
      const beh = readFeatureEntry(rawBehaviors[i], id, false, seenFeatureIds, `behaviors[${i}]`);
      if (typeof beh === 'string') return beh;
      behaviors.push(beh);
    }
  }

  return {
    id,
    name,
    description,
    version,
    api: [api[0]!, api[1]!],
    ...(kind !== undefined ? { kind } : {}),
    ...(defaultEnabled !== undefined ? { default_enabled: defaultEnabled } : {}),
    ...(packType !== undefined ? { pack_type: packType } : {}),
    ...(tagId !== undefined ? { tag_id: tagId } : {}),
    displays,
    uses,
    native,
    ...(nativeLinux !== undefined ? { native_linux: nativeLinux } : {}),
    preview,
    ...(wasm !== undefined ? { wasm } : {}),
    options,
    ...(objects !== undefined ? { objects } : {}),
    ...(behaviors !== undefined ? { behaviors } : {}),
    mixins: rawMixins,
    files,
  };
}

function hasOnlyKeys(obj: Record<string, unknown>, allowed: ReadonlySet<string>, where: string): string | null {
  for (const key of Object.keys(obj)) {
    if (!allowed.has(key)) return `${where} has unknown field "${key}"`;
  }
  return null;
}

function isColorRef(v: unknown): v is string {
  return typeof v === 'string' && (COLOR_REF_SET.has(v) || HEX6_RE.test(v));
}

function isDisplayPngFile(v: unknown): v is string {
  return typeof v === 'string' && DISPLAY_PNG_FILE_RE.test(v) && !v.includes('..');
}

function cpLen(s: string): number {
  let n = 0;
  for (const _ of s) n++;
  return n;
}

function readPaletteColors(raw: unknown, where: string): DisplayPaletteColors | string {
  if (!isObj(raw)) return `${where} must be an object`;
  const badKey = hasOnlyKeys(raw, DISPLAY_PALETTE_KEYS, where);
  if (badKey !== null) return badKey;
  const bg = raw['bg'];
  const primary = raw['primary'];
  const accent = raw['accent'];
  const warn = raw['warn'];
  const crit = raw['crit'];
  const text = raw['text'];
  for (const [k, v] of [
    ['bg', bg],
    ['primary', primary],
    ['accent', accent],
    ['warn', warn],
    ['crit', crit],
    ['text', text],
  ] as const) {
    if (typeof v !== 'string' || !HEX6_RE.test(v)) return `${where}.${k} must be a 6-digit hex color`;
  }
  return {
    bg: bg as string,
    primary: primary as string,
    accent: accent as string,
    warn: warn as string,
    crit: crit as string,
    text: text as string,
  };
}

function readDisplayWidget(raw: unknown, where: string): DisplayWidgetDef | string {
  if (!isObj(raw)) return `${where} must be an object`;
  const type = raw['type'];
  if (typeof type !== 'string' || !WIDGET_TYPE_SET.has(type)) return `${where} has invalid widget type`;

  const x = raw['x'];
  const y = raw['y'];
  const w = raw['w'];
  const h = raw['h'];
  if (!isFiniteNum(x) || x < 0 || x > 1 || !isFiniteNum(y) || y < 0 || y > 1 || !isFiniteNum(w) || w < 0 || w > 1 || !isFiniteNum(h) || h < 0 || h > 1) {
    return `${where} has invalid x/y/w/h bounds (must be 0..1)`;
  }
  const base = { x, y, w, h };

  switch (type as DisplayWidgetType) {
    case 'rect': {
      const badKey = hasOnlyKeys(raw, DISPLAY_RECT_KEYS, where);
      if (badKey !== null) return badKey;
      const fill = raw['fill'];
      const border = raw['border'];
      const radius = raw['radius'];
      if (fill !== undefined && !isColorRef(fill)) return `${where}.fill must be a palette color name or 6-digit hex`;
      if (border !== undefined && !isColorRef(border)) return `${where}.border must be a palette color name or 6-digit hex`;
      if (radius !== undefined && (!isFiniteNum(radius) || radius < 0 || radius > 0.5)) return `${where}.radius must be in 0..0.5`;
      return {
        ...base,
        type: 'rect',
        ...(fill !== undefined ? { fill } : {}),
        ...(border !== undefined ? { border } : {}),
        ...(radius !== undefined ? { radius } : {}),
      };
    }
    case 'label': {
      const badKey = hasOnlyKeys(raw, DISPLAY_LABEL_KEYS, where);
      if (badKey !== null) return badKey;
      const text = raw['text'];
      const color = raw['color'];
      const size = raw['size'];
      const align = raw['align'];
      const bold = raw['bold'];
      if (typeof text !== 'string' || cpLen(text) < 1 || cpLen(text) > 120) return `${where}.text must be a string (1..120 chars)`;
      if (color !== undefined && !isColorRef(color)) return `${where}.color must be a palette color name or 6-digit hex`;
      if (size !== undefined && (!isFiniteNum(size) || size < 0.01 || size > 1)) return `${where}.size must be in 0.01..1`;
      if (align !== undefined && align !== 'left' && align !== 'center' && align !== 'right') return `${where}.align is invalid`;
      if (bold !== undefined && typeof bold !== 'boolean') return `${where}.bold must be a boolean`;
      return {
        ...base,
        type: 'label',
        text,
        ...(color !== undefined ? { color } : {}),
        ...(size !== undefined ? { size } : {}),
        ...(align !== undefined ? { align } : {}),
        ...(bold !== undefined ? { bold } : {}),
      };
    }
    case 'bar': {
      const badKey = hasOnlyKeys(raw, DISPLAY_BAR_KEYS, where);
      if (badKey !== null) return badKey;
      const metric = raw['metric'];
      const label = raw['label'];
      const orientation = raw['orientation'];
      const color = raw['color'];
      if (typeof metric !== 'string' || !BAR_METRIC_SET.has(metric)) return `${where}.metric is invalid`;
      if (label !== undefined && (typeof label !== 'string' || cpLen(label) < 1 || cpLen(label) > 40)) return `${where}.label must be 1..40 chars`;
      if (orientation !== undefined && orientation !== 'horizontal' && orientation !== 'vertical') return `${where}.orientation is invalid`;
      if (color !== undefined && !isColorRef(color)) return `${where}.color must be a palette color name or 6-digit hex`;
      return {
        ...base,
        type: 'bar',
        metric: metric as DisplayBarMetric,
        ...(label !== undefined ? { label } : {}),
        ...(orientation !== undefined ? { orientation } : {}),
        ...(color !== undefined ? { color } : {}),
      };
    }
    case 'alert_banner': {
      const badKey = hasOnlyKeys(raw, DISPLAY_ALERT_KEYS, where);
      if (badKey !== null) return badKey;
      const textGreen = raw['text_green'];
      const textYellow = raw['text_yellow'];
      const textRed = raw['text_red'];
      if (textGreen !== undefined && (typeof textGreen !== 'string' || cpLen(textGreen) < 1 || cpLen(textGreen) > 60)) return `${where}.text_green must be 1..60 chars`;
      if (textYellow !== undefined && (typeof textYellow !== 'string' || cpLen(textYellow) < 1 || cpLen(textYellow) > 60)) return `${where}.text_yellow must be 1..60 chars`;
      if (textRed !== undefined && (typeof textRed !== 'string' || cpLen(textRed) < 1 || cpLen(textRed) > 60)) return `${where}.text_red must be 1..60 chars`;
      return {
        ...base,
        type: 'alert_banner',
        ...(textGreen !== undefined ? { text_green: textGreen } : {}),
        ...(textYellow !== undefined ? { text_yellow: textYellow } : {}),
        ...(textRed !== undefined ? { text_red: textRed } : {}),
      };
    }
    case 'system_list': {
      const badKey = hasOnlyKeys(raw, DISPLAY_SYSTEM_LIST_KEYS, where);
      if (badKey !== null) return badKey;
      const maxRows = raw['max_rows'];
      const compact = raw['compact'];
      if (maxRows !== undefined && !isInt(maxRows, 1, 16)) return `${where}.max_rows must be an integer 1..16`;
      if (compact !== undefined && typeof compact !== 'boolean') return `${where}.compact must be a boolean`;
      return {
        ...base,
        type: 'system_list',
        ...(maxRows !== undefined ? { max_rows: maxRows } : {}),
        ...(compact !== undefined ? { compact } : {}),
      };
    }
    case 'shield_ring': {
      const badKey = hasOnlyKeys(raw, DISPLAY_SHIELD_RING_KEYS, where);
      if (badKey !== null) return badKey;
      const showLabels = raw['show_labels'];
      const color = raw['color'];
      if (showLabels !== undefined && typeof showLabels !== 'boolean') return `${where}.show_labels must be a boolean`;
      if (color !== undefined && !isColorRef(color)) return `${where}.color must be a palette color name or 6-digit hex`;
      return {
        ...base,
        type: 'shield_ring',
        ...(showLabels !== undefined ? { show_labels: showLabels } : {}),
        ...(color !== undefined ? { color } : {}),
      };
    }
    case 'image': {
      const badKey = hasOnlyKeys(raw, DISPLAY_IMAGE_KEYS, where);
      if (badKey !== null) return badKey;
      const file = raw['file'];
      const opacity = raw['opacity'];
      const fit = raw['fit'];
      if (!isDisplayPngFile(file)) return `${where}.file must be a safe .png filename`;
      if (opacity !== undefined && (!isFiniteNum(opacity) || opacity < 0 || opacity > 1)) return `${where}.opacity must be in 0..1`;
      if (fit !== undefined && (typeof fit !== 'string' || !IMAGE_FIT_SET.has(fit))) return `${where}.fit must be contain, cover, or stretch`;
      return {
        ...base,
        type: 'image',
        file,
        ...(opacity !== undefined ? { opacity } : {}),
        ...(fit !== undefined ? { fit: fit as DisplayImageFit } : {}),
      };
    }
  }
}

/** Validates a declarative display pack `displays.json`; returns a parsed DisplayPackDef or an error string. */
export function readDisplaysJson(text: string): DisplayPackDef | string {
  if (Buffer.byteLength(text, 'utf8') > MAX_MANIFEST_BYTES) return 'displays.json exceeds 256 KB';
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return 'displays.json is not valid JSON';
  }
  if (!isObj(raw)) return 'displays.json must be an object';
  const rootBad = hasOnlyKeys(raw, DISPLAY_ROOT_KEYS, 'displays.json');
  if (rootBad !== null) return rootBad;
  const rawDisplays = raw['displays'];
  if (!Array.isArray(rawDisplays) || rawDisplays.length < 1 || rawDisplays.length > MAX_DISPLAYS_IN_PACK) {
    return `displays.json displays must contain 1..${MAX_DISPLAYS_IN_PACK} entries`;
  }
  const displays: DisplayDef[] = [];
  const seenKinds = new Set<string>();
  for (let i = 0; i < rawDisplays.length; i++) {
    const d = rawDisplays[i];
    const where = `displays[${i}]`;
    if (!isObj(d)) return `${where} must be an object`;
    const dispBad = hasOnlyKeys(d, DISPLAY_KEYS, where);
    if (dispBad !== null) return dispBad;
    const kind = d['kind'];
    if (typeof kind !== 'string' || !DISPLAY_KIND_RE.test(kind)) return `${where}.kind "${String(kind)}" must match ${DISPLAY_KIND_RE.source}`;
    if (seenKinds.has(kind)) return `${where}.kind "${kind}" is duplicated`;
    seenKinds.add(kind);
    const name = d['name'];
    if (typeof name !== 'string' || cpLen(name) < 1 || cpLen(name) > 60) return `${where}.name must be 1..60 chars`;
    const hologram = d['hologram'];
    if (typeof hologram !== 'boolean') return `${where}.hologram must be a boolean`;
    const background = d['background'];
    if (typeof background !== 'string' || !HEX6_RE.test(background)) return `${where}.background must be a 6-digit hex color`;

    const rawLooks = d['looks'];
    if (!Array.isArray(rawLooks) || rawLooks.length < 1 || rawLooks.length > MAX_DISPLAY_LOOKS) {
      return `${where}.looks must contain 1..${MAX_DISPLAY_LOOKS} entries`;
    }
    const looks: DisplayLookDef[] = [];
    for (let j = 0; j < rawLooks.length; j++) {
      const l = rawLooks[j];
      const lWhere = `${where}.looks[${j}]`;
      if (!isObj(l)) return `${lWhere} must be an object`;
      const lookBad = hasOnlyKeys(l, DISPLAY_LOOK_KEYS, lWhere);
      if (lookBad !== null) return lookBad;
      const lid = l['id'];
      if (!isInt(lid, 0, 99)) return `${lWhere}.id must be an integer 0..99`;
      const lName = l['name'];
      if (typeof lName !== 'string' || cpLen(lName) < 1 || cpLen(lName) > 40) return `${lWhere}.name must be 1..40 chars`;
      const bg = l['bg'];
      const primary = l['primary'];
      const accent = l['accent'];
      const warn = l['warn'];
      const crit = l['crit'];
      const textColor = l['text'];
      for (const [k, v] of [
        ['bg', bg],
        ['primary', primary],
        ['accent', accent],
        ['warn', warn],
        ['crit', crit],
        ['text', textColor],
      ] as const) {
        if (typeof v !== 'string' || !HEX6_RE.test(v)) return `${lWhere}.${k} must be a 6-digit hex color`;
      }
      let high: DisplayPaletteColors | undefined;
      const rawH = l['h'];
      if (rawH !== undefined) {
        const parsedH = readPaletteColors(rawH, `${lWhere}.h`);
        if (typeof parsedH === 'string') return parsedH;
        high = parsedH;
      }
      looks.push({
        id: lid,
        name: lName,
        bg: bg as string,
        primary: primary as string,
        accent: accent as string,
        warn: warn as string,
        crit: crit as string,
        text: textColor as string,
        ...(high !== undefined ? { h: high } : {}),
      });
    }

    const rawWidgets = d['widgets'];
    if (!Array.isArray(rawWidgets) || rawWidgets.length < 1 || rawWidgets.length > MAX_WIDGETS_PER_DISPLAY) {
      return `${where}.widgets must contain 1..${MAX_WIDGETS_PER_DISPLAY} entries`;
    }
    const widgets: DisplayWidgetDef[] = [];
    for (let j = 0; j < rawWidgets.length; j++) {
      const w = readDisplayWidget(rawWidgets[j], `${where}.widgets[${j}]`);
      if (typeof w === 'string') return w;
      widgets.push(w);
    }

    let projection: DisplayProjectionDef | undefined;
    const rawProj = d['projection'];
    if (rawProj !== undefined) {
      if (!isObj(rawProj)) return `${where}.projection must be an object`;
      const projBad = hasOnlyKeys(rawProj, DISPLAY_PROJECTION_KEYS, `${where}.projection`);
      if (projBad !== null) return projBad;
      const heightFt = rawProj['height_ft'];
      const spinDps = rawProj['spin_dps'];
      const opacity = rawProj['opacity'];
      const tiltDeg = rawProj['tilt_deg'];
      if (heightFt !== undefined && (!isFiniteNum(heightFt) || heightFt < 0.1 || heightFt > 50)) return `${where}.projection.height_ft must be in 0.1..50`;
      if (spinDps !== undefined && (!isFiniteNum(spinDps) || spinDps < -360 || spinDps > 360)) return `${where}.projection.spin_dps must be in -360..360`;
      if (opacity !== undefined && (!isFiniteNum(opacity) || opacity < 0.05 || opacity > 1)) return `${where}.projection.opacity must be in 0.05..1`;
      if (tiltDeg !== undefined && (!isFiniteNum(tiltDeg) || tiltDeg < -89 || tiltDeg > 89)) return `${where}.projection.tilt_deg must be in -89..89`;
      projection = {
        ...(heightFt !== undefined ? { height_ft: heightFt } : {}),
        ...(spinDps !== undefined ? { spin_dps: spinDps } : {}),
        ...(opacity !== undefined ? { opacity } : {}),
        ...(tiltDeg !== undefined ? { tilt_deg: tiltDeg } : {}),
      };
    }

    displays.push({
      kind,
      name,
      hologram,
      background,
      looks,
      widgets,
      ...(projection !== undefined ? { projection } : {}),
    });
  }
  return { displays };
}

/** Validates a 3D model rig pack `models.json`; returns a parsed ModelPackDef or an error string. */
export function readModelsJson(text: string): ModelPackDef | string {
  if (Buffer.byteLength(text, 'utf8') > MAX_MANIFEST_BYTES) return 'models.json exceeds 256 KB';
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return 'models.json is not valid JSON';
  }
  if (!isObj(raw)) return 'models.json must be an object';
  const rawRigs = raw['rigs'];
  if (!Array.isArray(rawRigs) || rawRigs.length < 1 || rawRigs.length > MAX_RIGS) {
    return `models.json rigs must contain 1..${MAX_RIGS} entries`;
  }
  const rigs: ModelRigDef[] = [];
  const seenRigIds = new Set<string>();
  for (let i = 0; i < rawRigs.length; i++) {
    const r = rawRigs[i];
    const where = `rigs[${i}]`;
    if (!isObj(r)) return `${where} must be an object`;
    const rid = r['id'];
    if (typeof rid !== 'string' || !MODEL_RIG_ID_RE.test(rid)) {
      return `${where}.id "${String(rid)}" must match ${MODEL_RIG_ID_RE.source} (no hyphens)`;
    }
    if (seenRigIds.has(rid)) return `${where}.id "${rid}" is duplicated`;
    seenRigIds.add(rid);
    const rName = r['name'];
    if (rName !== undefined && (typeof rName !== 'string' || rName.length < 1 || rName.length > 60)) return `${where}.name is invalid`;

    const rawNodes = r['nodes'];
    if (!Array.isArray(rawNodes) || rawNodes.length < 1 || rawNodes.length > MAX_NODES_PER_RIG) {
      return `${where}.nodes must contain 1..${MAX_NODES_PER_RIG} entries`;
    }
    const nodes: ModelNodeDef[] = [];
    const seenNodeNames = new Set<string>();
    for (let j = 0; j < rawNodes.length; j++) {
      const n = rawNodes[j];
      const nWhere = `${where}.nodes[${j}]`;
      if (!isObj(n)) return `${nWhere} must be an object`;
      const nName = n['name'];
      if (typeof nName !== 'string' || !NODE_NAME_RE.test(nName)) return `${nWhere}.name is invalid`;
      if (seenNodeNames.has(nName)) return `${nWhere}.name "${nName}" is duplicated`;
      seenNodeNames.add(nName);
      const parent = n['parent'];
      if (parent !== undefined && (typeof parent !== 'string' || !NODE_NAME_RE.test(parent))) return `${nWhere}.parent is invalid`;
      const mesh = n['mesh'];
      if (mesh !== undefined && (typeof mesh !== 'string' || !FILE_RE.test(mesh))) return `${nWhere}.mesh is invalid`;
      const texture = n['texture'];
      if (texture !== undefined && (typeof texture !== 'string' || !FILE_RE.test(texture))) return `${nWhere}.texture is invalid`;
      const emissive = n['emissive'];
      if (emissive !== undefined && (!isFiniteNum(emissive) || emissive < 0 || emissive > 4)) return `${nWhere}.emissive must be 0..4`;
      const doubleSided = n['double_sided'];
      if (doubleSided !== undefined && typeof doubleSided !== 'boolean') return `${nWhere}.double_sided must be a boolean`;
      const offset = n['offset'];
      if (offset !== undefined && !isVec3(offset)) return `${nWhere}.offset must be [x, y, z]`;
      const pivot = n['pivot'];
      if (pivot !== undefined && pivot !== 'c' && pivot !== 'lo' && pivot !== 'hi') return `${nWhere}.pivot must be "c", "lo", or "hi"`;

      let motion: ModelNodeMotionDef | undefined;
      if (n['motion'] !== undefined) {
        const rm = n['motion'];
        if (!isObj(rm)) return `${nWhere}.motion must be an object`;
        const mKind = rm['kind'];
        if (typeof mKind !== 'string' || !MOTION_KIND_SET.has(mKind)) return `${nWhere}.motion.kind is invalid`;
        const mAxis = rm['axis'];
        if (mAxis !== undefined && (typeof mAxis !== 'string' || !AXIS_SET.has(mAxis))) return `${nWhere}.motion.axis is invalid`;
        const mSpeed = rm['speed'];
        if (mSpeed !== undefined && (!isFiniteNum(mSpeed) || mSpeed < 0 || mSpeed > 1000)) return `${nWhere}.motion.speed must be 0..1000`;
        const mRange = rm['range'];
        if (mRange !== undefined && (!isFiniteNum(mRange) || mRange < 0 || mRange > 1000)) return `${nWhere}.motion.range must be 0..1000`;
        const mTrigger = rm['trigger'];
        if (mTrigger !== undefined && (typeof mTrigger !== 'string' || !TRIGGER_SET.has(mTrigger))) return `${nWhere}.motion.trigger is invalid`;
        motion = {
          kind: mKind as ModMotionKind,
          ...(mAxis !== undefined ? { axis: mAxis as ModAxisValue } : {}),
          ...(mSpeed !== undefined ? { speed: mSpeed } : {}),
          ...(mRange !== undefined ? { range: mRange } : {}),
          ...(mTrigger !== undefined ? { trigger: mTrigger as ModTriggerValue } : {}),
        };
      }

      let light: ModelNodeLightDef | undefined;
      if (n['light'] !== undefined) {
        const rl = n['light'];
        if (!isObj(rl)) return `${nWhere}.light must be an object`;
        const lColor = rl['color'];
        if (typeof lColor !== 'string' || !HEX6_RE.test(lColor)) return `${nWhere}.light.color must be a 6-digit hex color`;
        const lRange = rl['range_ft'];
        if (!isFiniteNum(lRange) || lRange < 1 || lRange > 500) return `${nWhere}.light.range_ft must be 1..500`;
        const lBehavior = rl['behavior'];
        if (lBehavior !== undefined && (typeof lBehavior !== 'string' || !LIGHT_BEHAVIOR_SET.has(lBehavior))) return `${nWhere}.light.behavior is invalid`;
        const lCone = rl['cone_deg'];
        if (lCone !== undefined && (!isFiniteNum(lCone) || lCone < 1 || lCone > 89)) return `${nWhere}.light.cone_deg must be 1..89`;
        light = {
          color: lColor,
          range_ft: lRange,
          ...(lBehavior !== undefined ? { behavior: lBehavior as ModLightBehavior } : {}),
          ...(lCone !== undefined ? { cone_deg: lCone } : {}),
        };
      }

      nodes.push({
        name: nName,
        ...(parent !== undefined ? { parent } : {}),
        ...(mesh !== undefined ? { mesh } : {}),
        ...(texture !== undefined ? { texture } : {}),
        ...(emissive !== undefined ? { emissive } : {}),
        ...(doubleSided !== undefined ? { double_sided: doubleSided } : {}),
        ...(offset !== undefined ? { offset: [offset[0], offset[1], offset[2]] as const } : {}),
        ...(pivot !== undefined ? { pivot } : {}),
        ...(motion !== undefined ? { motion } : {}),
        ...(light !== undefined ? { light } : {}),
      });
    }
    for (const node of nodes) {
      if (node.parent !== undefined) {
        if (node.parent === node.name) return `${where}.nodes "${node.name}" cannot parent itself`;
        if (!seenNodeNames.has(node.parent)) return `${where}.nodes "${node.name}" references unknown parent "${node.parent}"`;
      }
    }

    let clips: ModelRigClipDef[] | undefined;
    if (r['clips'] !== undefined) {
      const rawClips = r['clips'];
      if (!Array.isArray(rawClips) || rawClips.length > MAX_CLIPS_PER_RIG) {
        return `${where}.clips must be an array (max ${MAX_CLIPS_PER_RIG})`;
      }
      clips = [];
      for (let c = 0; c < rawClips.length; c++) {
        const entry = rawClips[c];
        const cWhere = `${where}.clips[${c}]`;
        if (typeof entry === 'string') {
          if (!MODEL_CLIP_NAME_RE.test(entry)) return `${cWhere} has invalid clip name "${entry}"`;
          clips.push(entry);
        } else if (isObj(entry)) {
          const badKey = hasOnlyKeys(entry, MODEL_CLIP_KEYS, cWhere);
          if (badKey !== null) return badKey;
          const cName = entry['name'];
          if (typeof cName !== 'string' || !MODEL_CLIP_NAME_RE.test(cName)) return `${cWhere}.name is invalid`;
          const cTrig = entry['trigger'];
          if (cTrig !== undefined && (typeof cTrig !== 'string' || !TRIGGER_SET.has(cTrig))) return `${cWhere}.trigger is invalid`;
          const cSpeed = entry['speed'];
          if (cSpeed !== undefined && (!isFiniteNum(cSpeed) || cSpeed <= 0 || cSpeed > 100)) return `${cWhere}.speed must be > 0 and <= 100`;
          const cLoop = entry['loop'];
          if (cLoop !== undefined && typeof cLoop !== 'boolean') return `${cWhere}.loop must be a boolean`;
          clips.push({
            name: cName,
            ...(cTrig !== undefined ? { trigger: cTrig as ModTriggerValue } : {}),
            ...(cSpeed !== undefined ? { speed: cSpeed } : {}),
            ...(cLoop !== undefined ? { loop: cLoop } : {}),
          });
        } else {
          return `${cWhere} must be a clip name or object`;
        }
      }
    }

    rigs.push({
      id: rid,
      ...(rName !== undefined ? { name: rName } : {}),
      ...(clips !== undefined ? { clips } : {}),
      nodes,
    });
  }
  return { rigs };
}

export interface ModFeatureMetadata {
  readonly displayPack?: DisplayPackDef;
  readonly displayImages?: Readonly<Record<string, Uint8Array>>;
  readonly modelPack?: ModelPackDef;
  readonly rigSummaries?: readonly ModelRigSummary[];
  readonly modelMeshes?: Readonly<Record<string, Uint8Array>>;
  readonly modelTextures?: Readonly<Record<string, Uint8Array>>;
  readonly modelClips?: Readonly<Record<string, Uint8Array>>;
  readonly error?: string;
}

interface OsmmInspectInfo {
  readonly version: 1 | 2;
  readonly tris: number;
  readonly min: [number, number, number];
  readonly max: [number, number, number];
  readonly clipNames: readonly string[];
}

function inspectOsmm(bytes: Uint8Array): OsmmInspectInfo | null {
  if (bytes.byteLength < 16) return null;
  if (bytes[0] !== 0x4f || bytes[1] !== 0x53 || bytes[2] !== 0x4d || bytes[3] !== 0x4d) return null; // "OSMM"
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const ver = view.getUint32(4, true);
  const vCount = view.getUint32(8, true);
  const iCount = view.getUint32(12, true);
  if (vCount === 0 || iCount === 0 || iCount % 3 !== 0) return null;
  const tris = iCount / 3;
  const clipNames: string[] = [];
  let posStart = 16;

  if (ver === 1) {
    const need = 16 + vCount * 32 + iCount * 4;
    if (need > bytes.byteLength) return null;
  } else if (ver === 2) {
    if (bytes.byteLength < 24) return null;
    const jointCount = view.getUint32(16, true);
    const clipCount = view.getUint32(20, true);
    if (tris > MAX_OSMM_RIG_TRIS_MAIN || jointCount < 1 || jointCount > MAX_OSMM_JOINTS_MAIN || clipCount > MAX_CLIPS_PER_RIG) {
      return null;
    }
    posStart = 24;
    const namesAt = 24 + vCount * 32 + iCount * 4 + vCount * 8 + jointCount * OSMM_JOINT_RECORD_BYTES_MAIN;
    if (namesAt > bytes.byteLength) return null;
    let ptr = namesAt;
    const dec = new TextDecoder('utf-8', { fatal: true });
    for (let c = 0; c < clipCount; c++) {
      const rel = bytes.subarray(ptr).indexOf(0);
      if (rel <= 0 || rel > 127) return null;
      try {
        clipNames.push(dec.decode(bytes.subarray(ptr, ptr + rel)));
      } catch {
        return null;
      }
      ptr += rel + 1;
    }
    if (ptr !== bytes.byteLength) return null;
  } else {
    return null;
  }

  let minX = Infinity;
  let minY = Infinity;
  let minZ = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  let maxZ = -Infinity;
  for (let i = 0; i < vCount; i++) {
    const base = posStart + i * 12;
    const x = view.getFloat32(base, true);
    const y = view.getFloat32(base + 4, true);
    const z = view.getFloat32(base + 8, true);
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z)) return null;
    if (x < minX) minX = x;
    if (y < minY) minY = y;
    if (z < minZ) minZ = z;
    if (x > maxX) maxX = x;
    if (y > maxY) maxY = y;
    if (z > maxZ) maxZ = z;
  }
  return { version: ver, tris, min: [minX, minY, minZ], max: [maxX, maxY, maxZ], clipNames };
}

/** Reads parsed display-pack or model-pack metadata and referenced asset bytes from a validated mod folder. */
export async function readModFeatureMetadata(folder: string, manifest: ModManifest): Promise<ModFeatureMetadata> {
  if (manifest.pack_type === 'displays') {
    if (!('displays.json' in manifest.files)) return { error: 'displays pack is missing displays.json' };
    let text: string;
    try {
      text = await readFile(join(folder, 'displays.json'), 'utf8');
    } catch {
      return { error: 'cannot read displays.json' };
    }
    const parsed = readDisplaysJson(text);
    if (typeof parsed === 'string') return { error: parsed };
    const images: Record<string, Uint8Array> = {};
    let total = 0;
    for (const d of parsed.displays) {
      for (const w of d.widgets) {
        if (w.type !== 'image' || w.file in images) continue;
        if (!(w.file in manifest.files)) return { error: `displays.json image "${w.file}" is not listed in files` };
        try {
          const buf = await readFile(join(folder, w.file));
          if (buf.byteLength > 0 && buf.byteLength <= MAX_ASSET_FILE_BYTES && total + buf.byteLength <= MAX_ASSET_PACK_BYTES) {
            total += buf.byteLength;
            images[w.file] = new Uint8Array(buf);
          }
        } catch {
          return { error: `cannot read display image "${w.file}"` };
        }
      }
    }
    return Object.keys(images).length > 0 ? { displayPack: parsed, displayImages: images } : { displayPack: parsed };
  }

  if (manifest.pack_type === 'models') {
    if (!('models.json' in manifest.files)) return { error: 'models pack is missing models.json' };
    let text: string;
    try {
      text = await readFile(join(folder, 'models.json'), 'utf8');
    } catch {
      return { error: 'cannot read models.json' };
    }
    const parsed = readModelsJson(text);
    if (typeof parsed === 'string') return { error: parsed };
    const meshes: Record<string, Uint8Array> = {};
    const textures: Record<string, Uint8Array> = {};
    const clips: Record<string, Uint8Array> = {};
    const meshInfo = new Map<string, OsmmInspectInfo>();
    let totalBytes = 0;
    let totalTris = 0;

    for (const rig of parsed.rigs) {
      for (const node of rig.nodes) {
        if (node.mesh && !(node.mesh in meshes)) {
          if (!(node.mesh in manifest.files)) return { error: `models.json mesh "${node.mesh}" is not listed in files` };
          try {
            const buf = await readFile(join(folder, node.mesh));
            if (buf.byteLength > MAX_ASSET_FILE_BYTES || totalBytes + buf.byteLength > MAX_ASSET_PACK_BYTES) {
              return { error: `models pack exceeds byte limit at "${node.mesh}"` };
            }
            const arr = new Uint8Array(buf);
            totalBytes += arr.byteLength;
            meshes[node.mesh] = arr;
            const info = inspectOsmm(arr);
            if (info) {
              meshInfo.set(node.mesh, info);
              totalTris += info.tris;
              if (totalTris > MAX_PACK_TRIANGLES) return { error: `models pack exceeds ${MAX_PACK_TRIANGLES} triangle limit` };
            }
          } catch {
            return { error: `cannot read model mesh "${node.mesh}"` };
          }
        }
        const texFile =
          node.texture ??
          (node.mesh && meshInfo.get(node.mesh)?.version === 2 && /\.osmm$/i.test(node.mesh)
            ? node.mesh.replace(/\.osmm$/i, '.png')
            : undefined);
        const texExplicit = node.texture !== undefined;
        if (texFile && !(texFile in textures)) {
          if (!(texFile in manifest.files)) {
            if (texExplicit) return { error: `models.json texture "${texFile}" is not listed in files` };
          } else {
            try {
              const buf = await readFile(join(folder, texFile));
              if (buf.byteLength > MAX_ASSET_FILE_BYTES || totalBytes + buf.byteLength > MAX_ASSET_PACK_BYTES) {
                return { error: `models pack exceeds byte limit at "${texFile}"` };
              }
              totalBytes += buf.byteLength;
              textures[texFile] = new Uint8Array(buf);
            } catch {
              if (texExplicit) return { error: `cannot read model texture "${texFile}"` };
            }
          }
        }
      }
    }

    const referencedClips = new Set<string>();
    for (const rig of parsed.rigs) {
      if (rig.clips) {
        for (const entry of rig.clips) {
          const name = typeof entry === 'string' ? entry : entry.name;
          const stem = name.replace(/\.osma$/i, '');
          if (stem) referencedClips.add(stem);
        }
      }
    }
    for (const info of meshInfo.values()) {
      for (const name of info.clipNames) {
        const stem = name.replace(/\.osma$/i, '');
        if (stem) referencedClips.add(stem);
      }
    }

    for (const fileName of Object.keys(manifest.files)) {
      if (!/\.osma$/i.test(fileName) || fileName in clips) continue;
      const stem = fileName.replace(/\.osma$/i, '');
      if (!referencedClips.has(stem)) continue;
      try {
        const buf = await readFile(join(folder, fileName));
        if (buf.byteLength > MAX_ASSET_FILE_BYTES || totalBytes + buf.byteLength > MAX_ASSET_PACK_BYTES) {
          return { error: `models pack exceeds byte limit at "${fileName}"` };
        }
        if (buf.byteLength > 0) {
          totalBytes += buf.byteLength;
          clips[fileName] = new Uint8Array(buf);
        }
      } catch {
        // Unreadable clip files are skipped here; runtime validation reports them cleanly.
      }
    }

    const rigSummaries: ModelRigSummary[] = parsed.rigs.map((rig) => {
      let triangleCount = 0;
      let minX = Infinity;
      let minY = Infinity;
      let minZ = Infinity;
      let maxX = -Infinity;
      let maxY = -Infinity;
      let maxZ = -Infinity;
      const byName = new Map(rig.nodes.map((n) => [n.name, n]));
      const worldOffset = (node: ModelNodeDef, visited = new Set<string>()): [number, number, number] => {
        const own = node.offset ?? [0, 0, 0];
        if (!node.parent || visited.has(node.name)) return [own[0], own[1], own[2]];
        visited.add(node.name);
        const parentNode = byName.get(node.parent);
        if (!parentNode) return [own[0], own[1], own[2]];
        const pOff = worldOffset(parentNode, visited);
        return [pOff[0] + own[0], pOff[1] + own[1], pOff[2] + own[2]];
      };
      for (const node of rig.nodes) {
        const info = node.mesh ? meshInfo.get(node.mesh) : undefined;
        if (!info) continue;
        triangleCount += info.tris;
        const off = worldOffset(node);
        if (info.min[0] + off[0] < minX) minX = info.min[0] + off[0];
        if (info.min[1] + off[1] < minY) minY = info.min[1] + off[1];
        if (info.min[2] + off[2] < minZ) minZ = info.min[2] + off[2];
        if (info.max[0] + off[0] > maxX) maxX = info.max[0] + off[0];
        if (info.max[1] + off[1] > maxY) maxY = info.max[1] + off[1];
        if (info.max[2] + off[2] > maxZ) maxZ = info.max[2] + off[2];
      }
      const hasBounds = Number.isFinite(minX);
      return {
        packId: manifest.id,
        rigId: rig.id,
        name: rig.name ?? rig.id,
        nodeCount: rig.nodes.length,
        triangleCount,
        boundsMin: hasBounds ? ([minX, minY, minZ] as const) : ([0, 0, 0] as const),
        boundsMax: hasBounds ? ([maxX, maxY, maxZ] as const) : ([0, 0, 0] as const),
        rig,
      };
    });

    return {
      modelPack: parsed,
      rigSummaries,
      ...(Object.keys(meshes).length > 0 ? { modelMeshes: meshes } : {}),
      ...(Object.keys(textures).length > 0 ? { modelTextures: textures } : {}),
      ...(Object.keys(clips).length > 0 ? { modelClips: clips } : {}),
    };
  }

  return {};
}

export function sha256Hex(bytes: Uint8Array): string {
  return createHash('sha256').update(bytes).digest('hex');
}

/** Verifies an ECDSA P-256 signature (canonical base64 of 64-byte IEEE-P1363 r||s) over `payload`. Returns null on success or a reason string. */
export function verifyBytesSignature(payload: Uint8Array, sigText: string, publicKeyHex: string): string | null {
  if (!/^[0-9a-fA-F]{128}$/.test(publicKeyHex)) return 'invalid public key';
  const trimmed = sigText.trim();
  if (trimmed === '' || /[\r\n]/.test(trimmed)) return 'invalid signature format';
  const sig = Buffer.from(trimmed, 'base64');
  if (sig.length !== 64 || sig.toString('base64') !== trimmed) return 'signature must be 64 bytes';
  const raw = Buffer.from(publicKeyHex, 'hex');
  try {
    const key = createPublicKey({
      key: {
        kty: 'EC',
        crv: 'P-256',
        x: raw.subarray(0, 32).toString('base64url'),
        y: raw.subarray(32, 64).toString('base64url'),
      },
      format: 'jwk',
    });
    const ok = verify('sha256', payload, { key, dsaEncoding: 'ieee-p1363' }, sig);
    return ok ? null : 'bad signature';
  } catch (e) {
    return e instanceof Error ? e.message : 'signature check failed';
  }
}

/** Verifies an ECDSA P-256 signature against a list of trusted keys in order, returning the matched signer label. */
export function verifyBytesSignatureTrusted(
  payload: Uint8Array,
  sigText: string,
  keys: readonly TrustedModKey[] = TRUSTED_MOD_KEYS,
): { readonly ok: true; readonly signer: string } | { readonly ok: false; readonly why: string } {
  if (keys.length === 0) return { ok: false, why: 'no trusted keys configured' };
  let lastWhy = 'bad signature';
  for (const key of keys) {
    const err = verifyBytesSignature(payload, sigText, key.hex);
    if (err === null) return { ok: true, signer: key.label };
    lastWhy = err;
  }
  return { ok: false, why: lastWhy };
}

const isNotFound = (e: unknown): boolean => typeof e === 'object' && e !== null && (e as { code?: unknown }).code === 'ENOENT';

export interface CheckModResult {
  readonly is: 'signed' | 'unsigned' | 'broken';
  readonly why: string;
  readonly signer?: string;
}

/** One mod or asset pack's folder. `why` explains 'broken'. Accepts a single hex key or trusted key list. */
export async function checkMod(
  folder: string,
  publicKey: string | readonly TrustedModKey[] = TRUSTED_MOD_KEYS,
): Promise<CheckModResult> {
  let manifestBytes: Buffer;
  try {
    manifestBytes = await readFile(join(folder, 'mod.json'));
  } catch {
    return { is: 'broken', why: 'missing mod.json' };
  }
  if (manifestBytes.byteLength > MAX_MANIFEST_BYTES) {
    return { is: 'broken', why: 'mod.json exceeds 256 KB' };
  }
  const manifest = readManifest(manifestBytes.toString('utf8'));
  if (typeof manifest === 'string') {
    return { is: 'broken', why: manifest };
  }

  let entries;
  try {
    entries = await readdir(folder, { withFileTypes: true });
  } catch {
    return { is: 'broken', why: 'cannot read mod folder' };
  }

  const diskFiles = new Set<string>();
  for (const entry of entries) {
    if (!entry.isFile()) return { is: 'broken', why: `unexpected entry: ${entry.name}` };
    if (entry.name === 'mod.json' || entry.name === 'mod.sig') continue;
    diskFiles.add(entry.name);
  }

  for (const name of diskFiles) {
    if (!(name in manifest.files)) return { is: 'broken', why: `unlisted file: ${name}` };
  }
  for (const [name, expected] of Object.entries(manifest.files)) {
    if (!diskFiles.has(name)) return { is: 'broken', why: `missing file: ${name}` };
    let data: Buffer;
    try {
      data = await readFile(join(folder, name));
    } catch {
      return { is: 'broken', why: `cannot read file: ${name}` };
    }
    if (sha256Hex(data) !== expected) return { is: 'broken', why: `hash mismatch: ${name}` };
  }

  let sigText: string;
  try {
    sigText = await readFile(join(folder, 'mod.sig'), 'utf8');
  } catch (e) {
    if (isNotFound(e)) return { is: 'unsigned', why: '' };
    return { is: 'broken', why: 'cannot read mod.sig' };
  }
  if (typeof publicKey === 'string') {
    if (publicKey === '') return { is: 'unsigned', why: '' };
    const bad = verifyBytesSignature(manifestBytes, sigText, publicKey);
    if (bad !== null) return { is: 'broken', why: bad };
    const matched = TRUSTED_MOD_KEYS.find((k) => k.hex.toLowerCase() === publicKey.toLowerCase());
    return matched ? { is: 'signed', why: '', signer: matched.label } : { is: 'signed', why: '' };
  }
  if (publicKey.length === 0) return { is: 'unsigned', why: '' };
  const verified = verifyBytesSignatureTrusted(manifestBytes, sigText, publicKey);
  if (!verified.ok) return { is: 'broken', why: verified.why };
  return { is: 'signed', why: '', signer: verified.signer };
}

/** Verifies a mod folder against the configured TRUSTED_MOD_KEYS list. */
export function checkModTrusted(folder: string, keys: readonly TrustedModKey[] = TRUSTED_MOD_KEYS): Promise<CheckModResult> {
  return checkMod(folder, keys);
}

const MAX_ASSET_FILE_BYTES = SHARED_MAX_ASSET_FILE_BYTES;
const MAX_ASSET_PACK_BYTES = SHARED_MAX_ASSET_PACK_BYTES;
const ASSET_EXT_RE = /\.(wav|ogg|json|png|osmm|osma)$/i;

async function readOwnAssets(folder: string, manifest: ModManifest): Promise<Record<string, Uint8Array> | undefined> {
  const out: Record<string, Uint8Array> = {};
  let total = 0;
  let count = 0;
  for (const name of Object.keys(manifest.files)) {
    if (count >= MAX_PACK_FILES) break;
    if (!ASSET_EXT_RE.test(name) || !FILE_RE.test(name) || name.includes('..')) continue;
    let buf: Buffer;
    try {
      buf = await readFile(join(folder, name));
    } catch {
      continue;
    }
    if (buf.byteLength === 0 || buf.byteLength > MAX_ASSET_FILE_BYTES || total + buf.byteLength > MAX_ASSET_PACK_BYTES) continue;
    total += buf.byteLength;
    count++;
    out[name] = new Uint8Array(buf);
  }
  return Object.keys(out).length > 0 ? out : undefined;
}

async function readPackFiles(folder: string, manifest: ModManifest): Promise<Record<string, Uint8Array> | null> {
  const out: Record<string, Uint8Array> = {};
  let total = 0;
  let count = 0;
  for (const name of Object.keys(manifest.files)) {
    if (count >= MAX_PACK_FILES) return null;
    if (!FILE_RE.test(name) || name.includes('..')) return null;
    let buf: Buffer;
    try {
      buf = await readFile(join(folder, name));
    } catch {
      return null;
    }
    if (buf.byteLength === 0 || buf.byteLength > MAX_ASSET_FILE_BYTES || total + buf.byteLength > MAX_ASSET_PACK_BYTES) return null;
    total += buf.byteLength;
    count++;
    out[name] = new Uint8Array(buf);
  }
  return Object.keys(out).length > 0 ? out : null;
}

async function scanFolder(
  dir: string,
  publicKey: string | readonly TrustedModKey[],
  into: Map<string, ModPack>,
  packs: Map<string, ModAssetPackData>,
  packManifests: Map<string, ModManifest>,
  left: { folder: string; why: string }[],
  skipNonModDirs = false,
): Promise<void> {
  let entries;
  try {
    entries = await readdir(dir, { withFileTypes: true });
  } catch (e) {
    if (isNotFound(e)) return;
    left.push({ folder: dir, why: 'cannot read mods folder' });
    return;
  }
  for (const entry of entries) {
    if (!entry.isDirectory()) continue;
    const folder = join(dir, entry.name);
    if (skipNonModDirs) {
      try {
        await access(join(folder, 'mod.json'));
      } catch {
        continue;
      }
    }
    const checked = await checkMod(folder, publicKey);
    if (checked.is === 'broken') {
      left.push({ folder: entry.name, why: checked.why });
      continue;
    }
    const manifestBytes = await readFile(join(folder, 'mod.json'));
    const manifest = readManifest(manifestBytes.toString('utf8'));
    if (typeof manifest === 'string') {
      left.push({ folder: entry.name, why: manifest });
      continue;
    }
    if (entry.name !== manifest.id) {
      left.push({ folder: entry.name, why: `folder name must match id "${manifest.id}"` });
      continue;
    }
    if (manifest.api[0] !== API_VERSION[0] || manifest.api[1] > API_VERSION[1]) {
      left.push({ folder: entry.name, why: `API ${manifest.api[0]}.${manifest.api[1]} is not supported (host is ${API_VERSION[0]}.${API_VERSION[1]})` });
      continue;
    }
    if ((manifest.kind ?? 'mod') === 'assets') {
      if (manifest.pack_type) {
        const files = await readPackFiles(folder, manifest);
        if (files) {
          packs.set(manifest.id, { id: manifest.id, packType: manifest.pack_type, files });
          packManifests.set(manifest.id, manifest);
        }
      }
      continue;
    }
    const wasmFile = manifest.wasm ?? manifest.preview;
    if (wasmFile === null) continue;
    if (!Object.hasOwn(manifest.files, wasmFile)) {
      left.push({ folder: entry.name, why: `wasm file "${wasmFile}" is not listed in files` });
      continue;
    }
    const bytes = new Uint8Array(await readFile(join(folder, wasmFile)));
    const ownFiles = await readOwnAssets(folder, manifest);
    into.set(manifest.id, {
      manifest,
      signed: checked.is === 'signed',
      ...(checked.is === 'signed' && checked.signer ? { signer: checked.signer } : {}),
      bytes,
      ...(ownFiles ? { ownFiles } : {}),
    });
  }
}

/** Opt-in enable check shared across discovery, Mod Manager, and IPC: `default_enabled === false` requires `id ∈ on && id ∉ off`; otherwise `id ∉ off`. */
export function isModEnabled(
  manifest: Pick<ModManifest, 'id' | 'default_enabled'>,
  settings: { readonly off?: readonly string[]; readonly on?: readonly string[] },
): boolean {
  const off = settings.off ?? [];
  if (off.includes(manifest.id)) return false;
  if (manifest.default_enabled === false) {
    return (settings.on ?? []).includes(manifest.id);
  }
  return true;
}

/** Sanitizes saved option values before exposing them to mods: `folder` options NEVER leak OS paths ("1" if configured, omitted otherwise). */
export function sanitizeModOptionsForMod(manifest: ModManifest, saved?: Readonly<Record<string, string>>): Record<string, string> | undefined {
  if (!saved) return undefined;
  const optTypes = new Map(manifest.options.map((o) => [o.id, o.type ?? 'choice']));
  const out: Record<string, string> = {};
  for (const [optId, rawVal] of Object.entries(saved)) {
    const kind = optTypes.get(optId);
    if (kind === 'folder') {
      if (typeof rawVal === 'string' && rawVal.trim() !== '') out[optId] = '1';
      continue;
    }
    if (typeof rawVal === 'string' && rawVal !== '') out[optId] = rawVal;
  }
  return Object.keys(out).length > 0 ? out : undefined;
}

/** Every mod in `kit`, optional `managed` (`<store>/mods`), and optional author `own` folder; later sources win on id collision. Mods and asset packs are filtered by `isModEnabled` (`off` / `on`), and saved `options` are attached. */
export async function findMods(
  folders: {
    readonly kit: string;
    readonly own: string | null;
    readonly managed?: string | null;
    readonly devFolders?: readonly string[];
    readonly off?: readonly string[];
    readonly on?: readonly string[];
    readonly options?: Readonly<Record<string, Readonly<Record<string, string>>>>;
    readonly displayOwners?: Readonly<Record<string, string>>;
    readonly hideUnnamedSystems?: boolean;
  },
  publicKey: string | readonly TrustedModKey[] = TRUSTED_MOD_KEYS,
): Promise<ModsFound> {
  const byId = new Map<string, ModPack>();
  const packs = new Map<string, ModAssetPackData>();
  const packManifests = new Map<string, ModManifest>();
  const left: { folder: string; why: string }[] = [];
  await scanFolder(folders.kit, publicKey, byId, packs, packManifests, left);
  if (folders.managed) await scanFolder(folders.managed, publicKey, byId, packs, packManifests, left);
  if (folders.devFolders) {
    for (const devDir of folders.devFolders) {
      if (devDir.trim() !== '') await scanFolder(devDir, publicKey, byId, packs, packManifests, left, true);
    }
  }
  if (folders.own) await scanFolder(folders.own, publicKey, byId, packs, packManifests, left, true);

  const enableSettings = {
    off: folders.off ?? [],
    ...(folders.on ? { on: folders.on } : {}),
  };
  const mods: ModPack[] = [];
  for (const [id, mod] of byId) {
    if (!isModEnabled(mod.manifest, enableSettings)) continue;
    const sanitized = sanitizeModOptionsForMod(mod.manifest, folders.options?.[id]);
    mods.push(sanitized ? { ...mod, options: sanitized } : mod);
  }
  const keptPacks: ModAssetPackData[] = [];
  for (const [id, pack] of packs) {
    const pm = packManifests.get(id);
    if (isModEnabled(pm ?? { id }, enableSettings)) keptPacks.push(pack);
  }
  return {
    mods,
    left,
    ...(keptPacks.length > 0 ? { assetPacks: keptPacks } : {}),
    ...(folders.displayOwners && Object.keys(folders.displayOwners).length > 0 ? { displayOwners: folders.displayOwners } : {}),
    ...(folders.hideUnnamedSystems ? { hideUnnamedSystems: true } : {}),
  };
}
