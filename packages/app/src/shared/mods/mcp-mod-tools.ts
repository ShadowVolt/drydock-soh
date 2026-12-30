// SPDX-License-Identifier: MIT
// MCP tools exposing Drydock's full mod authoring workflow (catalog, object placement, tag editing, inspection)
// so AI agents can discover enabled mods/packs, place mod objects (including `runtime_hidden` NPC markers),
// and attach/update/clear `#osd*` / `#osm*` tags with the same validation and 127-byte UTF-8 budget as the UI.
import * as api from '@drydock-soh/core/api';
import {
  objectSchema,
  readInput,
  ToolRefused,
  type JsonSchema,
  type Session,
  type ToolDef,
  type ToolResult,
} from '@drydock-soh/tools';
import {
  EMPTY_MOD_FEATURE_CATALOG,
  ModFeatureRegistry,
  type RegisteredModBehavior,
  type RegisteredModObject,
} from '../../renderer/mods/feature-registry';
import { buildModFallbackFaces } from '../../renderer/mods/mod-geometry';
import {
  formatCustomTag,
  formatDisplayTag,
  formatModelTag,
  joinRoomAndModTags,
  MAX_MOD_GROUP_BYTES,
  parseGroupTags,
  removeBehaviorTag,
  splitRoomAndModTags,
  SYSTEM_MARKER_TAG_PREFIX,
  upsertBehaviorTag,
  utf8ByteLength,
  type ModParamValue,
} from '../../renderer/mods/tag-codec';
import {
  MOD_AXIS_VALUES,
  MOD_LIGHT_BEHAVIORS,
  MOD_MOTION_KINDS,
  MOD_TRIGGER_VALUES,
  SYSTEM_MARKER_KEYS,
  type ModAxisValue,
  type ModFeatureCatalog,
  type ModFallback,
  type ModLightBehavior,
  type ModMotionKind,
  type ModParamDef,
  type ModTriggerValue,
  type SystemMarkerKey,
} from './protocol';

export const MOD_MCP_TOOL_NAMES = [
  'list_mod_features',
  'place_mod_object',
  'set_mod_tags',
  'list_mod_tags',
] as const;

export const INTERNAL_CATALOG_KEY = '__modCatalog';

const SYSTEM_KEY_SET: ReadonlySet<string> = new Set(SYSTEM_MARKER_KEYS);

function registryFor(catalog: ModFeatureCatalog): ModFeatureRegistry {
  const reg = new ModFeatureRegistry(async () => catalog);
  reg.setCatalog(catalog);
  return reg;
}

function extractCatalogAndInput(raw: unknown): { catalog: ModFeatureCatalog; clean: Record<string, unknown> } {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) {
    return { catalog: EMPTY_MOD_FEATURE_CATALOG, clean: {} };
  }
  const obj = raw as Record<string, unknown>;
  const catalog =
    obj[INTERNAL_CATALOG_KEY] && typeof obj[INTERNAL_CATALOG_KEY] === 'object'
      ? (obj[INTERNAL_CATALOG_KEY] as ModFeatureCatalog)
      : EMPTY_MOD_FEATURE_CATALOG;
  const clean: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(obj)) {
    if (k !== INTERNAL_CATALOG_KEY) clean[k] = v;
  }
  return { catalog, clean };
}

function parseHexRgb(raw: string, tool: string): [number, number, number] {
  const hex = raw.trim().replace(/^#/, '');
  if (!/^[0-9a-fA-F]{6}$/.test(hex)) {
    throw new ToolRefused(`${tool}: color must be a 6-digit hex RGB string such as "#33aaff".`);
  }
  return [
    parseInt(hex.slice(0, 2), 16),
    parseInt(hex.slice(2, 4), 16),
    parseInt(hex.slice(4, 6), 16),
  ];
}

function coerceVec3(raw: unknown, label: string, tool: string): [number, number, number] {
  if (!Array.isArray(raw) || raw.length !== 3 || !raw.every((n) => typeof n === 'number' && Number.isFinite(n))) {
    throw new ToolRefused(`${tool}: ${label} must be [x, y, z] finite numbers in feet.`);
  }
  return [raw[0]!, raw[1]!, raw[2]!];
}

function coerceParamRecord(raw: unknown, tool: string): Record<string, ModParamValue> {
  if (raw === undefined || raw === null) return {};
  if (typeof raw !== 'object' || Array.isArray(raw)) {
    throw new ToolRefused(`${tool}: params must be an object mapping parameter IDs to string, number, or boolean values.`);
  }
  const out: Record<string, ModParamValue> = {};
  for (const [k, v] of Object.entries(raw as Record<string, unknown>)) {
    if (typeof v === 'string' || typeof v === 'number' || typeof v === 'boolean') {
      out[k] = v;
    } else {
      throw new ToolRefused(`${tool}: params.${k} must be a string, number, or boolean.`);
    }
  }
  return out;
}

function defaultsForParams(params: readonly ModParamDef[]): Record<string, ModParamValue> {
  const out: Record<string, ModParamValue> = {};
  for (const p of params) {
    if (p.type === 'choice') {
      out[p.id] = p.default;
    } else if (p.type === 'toggle') {
      out[p.id] = p.default;
    } else if (p.default !== undefined) {
      out[p.id] = p.default as ModParamValue;
    }
  }
  return out;
}

function findObject(reg: ModFeatureRegistry, id: string, tool: string): RegisteredModObject {
  const objects = reg.getObjects();
  const exact = objects.find((o) => o.qualifiedId === id);
  if (exact) return exact;
  const matches = objects.filter((o) => o.id === id);
  if (matches.length === 1) return matches[0]!;
  if (matches.length > 1) {
    throw new ToolRefused(
      `${tool}: object "${id}" is ambiguous (${matches.map((m) => m.qualifiedId).join(', ')}); use the qualified mod:object ID.`,
    );
  }
  throw new ToolRefused(
    `${tool}: unknown mod object "${id}". Call list_mod_features to see enabled mod objects and sys:<key> markers.`,
  );
}

function findBehavior(reg: ModFeatureRegistry, id: string, tool: string): RegisteredModBehavior {
  const behaviors = reg.getBehaviors();
  const exact = behaviors.find((b) => b.qualifiedId === id || b.tag.prefix === id);
  if (exact) return exact;
  const matches = behaviors.filter((b) => b.id === id);
  if (matches.length === 1) return matches[0]!;
  if (matches.length > 1) {
    throw new ToolRefused(
      `${tool}: behavior "${id}" is ambiguous (${matches.map((m) => m.qualifiedId).join(', ')}); use the qualified mod:behavior ID.`,
    );
  }
  throw new ToolRefused(
    `${tool}: unknown mod behavior "${id}". Call list_mod_features to see enabled behaviors.`,
  );
}

/** Rotates fallback faces around Z by `yawDeg` (CCW looking from +Z) and translates by `at` (feet). */
export function transformFallbackFaces(
  faces: api.Face[],
  at: readonly [number, number, number],
  yawDeg = 0,
): api.Face[] {
  const rad = (yawDeg * Math.PI) / 180;
  const c = Math.cos(rad);
  const s = Math.sin(rad);
  const rotPos = (p: readonly [number, number, number]): [number, number, number] => [
    p[0] * c - p[1] * s + at[0],
    p[0] * s + p[1] * c + at[1],
    p[2] + at[2],
  ];
  const rotNorm = (n: readonly [number, number, number]): [number, number, number] => [
    n[0] * c - n[1] * s,
    n[0] * s + n[1] * c,
    n[2],
  ];
  return faces.map((f) => ({
    ...f,
    tris: f.tris.map((tri) =>
      tri.map((v) => ({
        ...v,
        pos: rotPos(v.pos),
        normal: rotNorm(v.normal),
      })),
    ),
  })) as api.Face[];
}

function formatParamSummary(p: ModParamDef): string {
  const def = p.default !== undefined ? `=${JSON.stringify(p.default)}` : '';
  if (p.type === 'choice' && p.choices) {
    return `${p.id}:choice(${p.choices.map((c) => c.value).join('|')})${def}`;
  }
  if (p.type === 'range' || p.type === 'number') {
    return `${p.id}:${p.type}[${p.min ?? ''}..${p.max ?? ''}]${def}`;
  }
  return `${p.id}:${p.type}${def}`;
}

/** Formats enabled mods, placeable objects, behaviors, system markers, and packs as concise text. */
export function formatModFeaturesCatalog(
  catalog: ModFeatureCatalog,
  opts: { readonly mod?: string; readonly kind?: string } = {},
): string {
  const reg = registryFor(catalog);
  const modFilter = opts.mod?.trim().toLowerCase() || '';
  const kind = opts.kind?.trim().toLowerCase() || 'all';
  const lines: string[] = [];

  const mods = catalog.mods.filter((m) => !modFilter || m.id.toLowerCase() === modFilter);
  if (kind === 'all' || kind === 'mods') {
    lines.push(`Enabled mods (${mods.length}):`);
    if (mods.length === 0) {
      lines.push('  (none)');
    } else {
      for (const m of mods) {
        lines.push(`  - ${m.id} v${m.version} "${m.name}" [${m.source}, ${m.signed ? 'signed' : 'unsigned'}]`);
      }
    }
  }

  if (kind === 'all' || kind === 'objects') {
    const objs = reg.getObjects().filter((o) => !modFilter || o.modId.toLowerCase() === modFilter);
    lines.push(`Placeable mod objects (${objs.length}):`);
    if (objs.length === 0) {
      lines.push('  (none)');
    } else {
      for (const o of objs) {
        const sz = o.default_size_ft ? ` size=[${o.default_size_ft.join(',')}]ft` : '';
        const hidden = o.runtime_hidden ? ' runtime_hidden' : '';
        const params = o.params.length > 0 ? ` params: ${o.params.map(formatParamSummary).join(', ')}` : '';
        lines.push(
          `  - ${o.qualifiedId} (${o.category}, ${o.placement}, fallback=${o.fallback}${sz}${hidden}) tag=${o.tag.prefix}${params}`,
        );
      }
    }
    if (!modFilter || modFilter === 'sys') {
      lines.push(`Built-in system markers (${SYSTEM_MARKER_KEYS.length}):`);
      lines.push(`  ${SYSTEM_MARKER_KEYS.map((k) => `sys:${k}`).join(', ')}`);
    }
  }

  if (kind === 'all' || kind === 'behaviors') {
    const behs = reg.getBehaviors().filter((b) => !modFilter || b.modId.toLowerCase() === modFilter);
    lines.push(`Attachable mod behaviors (${behs.length}):`);
    if (behs.length === 0) {
      lines.push('  (none)');
    } else {
      for (const b of behs) {
        const params = b.params.length > 0 ? ` params: ${b.params.map(formatParamSummary).join(', ')}` : '';
        lines.push(`  - ${b.qualifiedId} (family=${b.tag.family}, prefix=${b.tag.prefix})${params}`);
      }
    }
    lines.push('Built-in tag families for set_mod_tags: display, anim, light, model, system_marker');
  }

  if (kind === 'all' || kind === 'displays') {
    const displays = reg.getDisplayKinds().filter((d) => !modFilter || d.modId.toLowerCase() === modFilter);
    lines.push(`Display kinds (${displays.length}):`);
    for (const d of displays) {
      lines.push(`  - ${d.key} "${d.name}" (${d.hologram ? 'hologram' : 'panel'}, mod=${d.modId})`);
    }
  }

  if (kind === 'all' || kind === 'models') {
    const models = reg.getModelRigs().filter((m) => !modFilter || m.packId.toLowerCase() === modFilter);
    lines.push(`Model rigs (${models.length}):`);
    for (const m of models) {
      lines.push(`  - ${m.packId}:${m.rigId} "${m.name}"`);
    }
  }

  if (kind === 'all' || kind === 'packs') {
    const filterPacks = <T extends { readonly id: string; readonly name: string }>(list: readonly T[]) =>
      list.filter((p) => !modFilter || p.id.toLowerCase() === modFilter);
    const dp = filterPacks(catalog.displayPacks);
    const mp = filterPacks(catalog.modelPacks);
    const vp = filterPacks(catalog.voicePacks);
    const kp = filterPacks(catalog.klaxonPacks);
    const np = filterPacks(catalog.npcPacks ?? []);
    lines.push(`Packs: display=${dp.length}, model=${mp.length}, voice=${vp.length}, klaxon=${kp.length}, npc=${np.length}`);
    for (const [label, arr] of [
      ['display', dp],
      ['model', mp],
      ['voice', vp],
      ['klaxon', kp],
      ['npc', np],
    ] as const) {
      if (arr.length > 0) lines.push(`  ${label}: ${arr.map((x) => `${x.id} ("${x.name}")`).join(', ')}`);
    }
  }

  return lines.join('\n');
}

const LIST_MOD_FEATURES_FIELDS = {
  mod: { type: 'string', description: 'Optional mod or pack ID filter (e.g. "immersive-npcs", "displays", "sys").' },
  kind: {
    type: 'string',
    description: 'Which section to list ("all", "objects", "behaviors", "displays", "models", or "packs"); defaults to "all".',
    schema: { type: 'string', enum: ['all', 'objects', 'behaviors', 'displays', 'models', 'packs'] },
  },
} as const;

export const listModFeaturesTool: ToolDef = {
  name: 'list_mod_features',
  description:
    'Lists enabled Drydock mods, placeable mod objects (including displays, model rigs, custom objects, NPC markers, and sys:* markers), attachable behaviors, and installed packs, with parameter names, defaults, and tag prefixes.',
  more: 'Works with or without a design open. Call before place_mod_object or set_mod_tags to discover exact qualified mod:object and mod:behavior IDs.',
  inputSchema: objectSchema(LIST_MOD_FEATURES_FIELDS),
  async handler(_s: Session, rawInput): Promise<ToolResult> {
    const { catalog, clean } = extractCatalogAndInput(rawInput);
    const input = readInput('list_mod_features', LIST_MOD_FEATURES_FIELDS, clean);
    return {
      text: formatModFeaturesCatalog(catalog, {
        ...(typeof input.mod === 'string' ? { mod: input.mod } : {}),
        ...(typeof input.kind === 'string' ? { kind: input.kind } : {}),
      }),
    };
  },
};

const PLACE_MOD_OBJECT_FIELDS = {
  object: {
    type: 'string',
    required: true,
    description: 'Qualified mod object ID ("modId:objectId", e.g. "immersive-npcs:seat", "displays:status"), unambiguous bare object ID, or "sys:<key>" for a system marker.',
  },
  at: {
    type: 'array',
    required: true,
    items: { type: 'number' },
    description: 'Anchor position [x, y, z] in feet (bottom center for boxes/markers/holograms/fixtures; center for wall panels).',
  },
  size: {
    type: 'array',
    items: { type: 'number' },
    description: 'Optional [width, depth, height] in feet; defaults to the object definition default_size_ft.',
  },
  yaw_deg: {
    type: 'number',
    description: 'Optional rotation around +Z in degrees (default 0).',
  },
  room: {
    type: 'string',
    description: 'Optional room name prefix placed before the mod tag.',
  },
  params: {
    type: 'object',
    schema: { type: 'object', additionalProperties: true },
    description: 'Optional parameter values for the object tag format (defaults from the object definition apply when omitted).',
  },
  color: {
    type: 'string',
    description: 'Optional fallback face color as 6-digit hex RGB (e.g. "#33aaff").',
  },
  glow: {
    type: 'boolean',
    description: 'Optional override for fallback self-illumination/glow.',
  },
  hidden: {
    type: 'boolean',
    description: 'Set BIT_HIDE on the created part (defaults to true for runtime_hidden marker objects, false otherwise).',
  },
} as const;

function formatTagForObject(obj: RegisteredModObject, rawParams: Record<string, ModParamValue>): string {
  const merged: Record<string, ModParamValue> = { ...defaultsForParams(obj.params), ...rawParams };
  if (obj.tag.family === 'custom') {
    const res = formatCustomTag(obj, merged);
    if (!res.ok) throw new ToolRefused(`place_mod_object: ${res.error}`);
    return res.tag;
  }
  if (obj.tag.family === 'display') {
    const pfx = obj.tag.prefix;
    const osd = pfx.startsWith('#osd1-') || pfx.startsWith('#osd2-') ? pfx.slice(6) : null;
    const osm = pfx.startsWith('#osm1-') ? pfx.slice(6) : null;
    const dash = osm ? osm.indexOf('-') : -1;
    const pack = osm && dash > 0 ? osm.slice(0, dash) : null;
    const kind = osd ?? (osm && dash > 0 ? osm.slice(dash + 1) : String(merged['kind'] ?? ''));
    return formatDisplayTag({
      kind,
      ...(pfx.startsWith('#osd2-') ? { version: 2 as const } : {}),
      pack,
      look: merged['look'] !== undefined ? Number(merged['look']) : undefined,
      high: Boolean(merged['high']),
      scale100: merged['scale'] !== undefined ? Number(merged['scale']) : undefined,
      raise10: merged['raise10'] !== undefined ? Number(merged['raise10']) : undefined,
      holo: Boolean(merged['holo']),
      up: Boolean(merged['up']),
    });
  }
  if (obj.tag.family === 'model') {
    const rest = obj.tag.prefix.startsWith('#osm1-model-') ? obj.tag.prefix.slice(12) : '';
    const dash = rest.indexOf('-');
    const pack = dash > 0 ? rest.slice(0, dash) : String(merged['pack'] ?? '');
    const rigId = dash > 0 ? rest.slice(dash + 1) : String(merged['rigId'] ?? '');
    const trigger = merged['trigger'] ? (String(merged['trigger']) as ModTriggerValue) : 'always';
    return formatModelTag({ pack, rigId, trigger });
  }
  const built = upsertBehaviorTag('', obj, merged);
  if (!built.ok) throw new ToolRefused(`place_mod_object: ${built.error}`);
  return built.group;
}

export const placeModObjectTool: ToolDef = {
  name: 'place_mod_object',
  description:
    'Places a mod object (display panel, hologram, model rig, custom mod part, runtime_hidden NPC marker, or sys:* system marker) as a properly tagged Mesh part with fallback geometry in one undo step.',
  more: 'Automatically sets BIT_HIDE on runtime_hidden objects (such as immersive-npcs seat/work/wp/zone markers) unless hidden: false is passed. Enforces the 127-byte UTF-8 group limit.',
  inputSchema: objectSchema(PLACE_MOD_OBJECT_FIELDS),
  async handler(s: Session, rawInput): Promise<ToolResult> {
    const { catalog, clean } = extractCatalogAndInput(rawInput);
    const input = readInput('place_mod_object', PLACE_MOD_OBJECT_FIELDS, clean);
    const doc = s.requireOpen('place_mod_object');
    const objectId = String(input.object ?? '').trim();
    if (!objectId) throw new ToolRefused('place_mod_object: object must be a non-empty mod object ID.');

    const at = coerceVec3(input.at, 'at', 'place_mod_object');
    const yawDeg = typeof input.yaw_deg === 'number' && Number.isFinite(input.yaw_deg) ? input.yaw_deg : 0;
    const room = typeof input.room === 'string' ? input.room.trim() : '';
    const rawParams = coerceParamRecord(input.params, 'place_mod_object');
    const colorRgb = typeof input.color === 'string' ? parseHexRgb(input.color, 'place_mod_object') : undefined;
    const glow = typeof input.glow === 'boolean' ? input.glow : undefined;

    let fallback: ModFallback = 'box';
    let defaultSize: readonly [number, number, number] = [1, 1, 1];
    let defaultHidden = false;
    let tagToken: string;

    if (objectId.startsWith('sys:')) {
      const key = objectId.slice(4);
      if (!SYSTEM_KEY_SET.has(key)) {
        throw new ToolRefused(
          `place_mod_object: unknown system marker "${objectId}". Valid keys: ${SYSTEM_MARKER_KEYS.map((k) => `sys:${k}`).join(', ')}.`,
        );
      }
      tagToken = `${SYSTEM_MARKER_TAG_PREFIX}${key}`;
    } else {
      const reg = registryFor(catalog);
      const obj = findObject(reg, objectId, 'place_mod_object');
      fallback = obj.fallback;
      defaultHidden = Boolean(obj.runtime_hidden);
      defaultSize = obj.default_size_ft ?? (obj.runtime_hidden ? [1, 1, 0.1] : [1, 1, 1]);
      tagToken = formatTagForObject(obj, rawParams);
    }

    const size = input.size !== undefined ? coerceVec3(input.size, 'size', 'place_mod_object') : defaultSize;
    if (size.some((v) => v <= 0)) {
      throw new ToolRefused('place_mod_object: size dimensions must all be positive numbers in feet.');
    }
    const hidden = typeof input.hidden === 'boolean' ? input.hidden : defaultHidden;
    const group = joinRoomAndModTags(room, tagToken);
    const groupBytes = utf8ByteLength(group);
    if (groupBytes > MAX_MOD_GROUP_BYTES) {
      throw new ToolRefused(
        `place_mod_object: group string is ${groupBytes} UTF-8 bytes, exceeding the ${MAX_MOD_GROUP_BYTES}-byte limit ("${group}").`,
      );
    }

    const localFaces = buildModFallbackFaces(fallback, {
      sizeFt: size,
      ...(colorRgb ? { colorRgb } : {}),
      ...(glow !== undefined ? { glow } : {}),
    });
    const faces = transformFallbackFaces(localFaces, at, yawDeg);
    const addEdit = api.addPartOfType('Mesh', { faces }, undefined, { group });
    const edits: api.Edit[] = [addEdit];
    let predictedNewId: number | null = null;
    if (hidden) {
      const trial = api.applyEdits(doc.design, [addEdit]);
      const added = trial.design.parts.slice(doc.design.parts.length);
      if (added.length > 0) {
        predictedNewId = added[added.length - 1]!.id;
        edits.push(api.setPartFlags([predictedNewId], { hidden: true }));
      }
    }

    const result = await s.edit(`place ${objectId}`, edits);
    const newId = result.added?.[0] ?? predictedNewId;
    return {
      ...result,
      text: `Placed ${objectId} as part ${newId ?? '?'} (group="${group}", ${groupBytes}/${MAX_MOD_GROUP_BYTES} B, at=[${at.join(', ')}], size=[${size.join(', ')}], yaw=${yawDeg}°, hidden=${hidden}).`,
    };
  },
};

const SET_MOD_TAGS_FIELDS = {
  part: { type: 'integer', description: 'Single target part ID (or use parts).' },
  parts: { type: 'array', items: { type: 'integer' }, description: 'Multiple target part IDs.' },
  display: {
    type: 'any',
    description: 'Display tag object ({ kind, pack?, look?, high?, scale?, raise10?, holo?, up?, version? }) or null to clear.',
  },
  anim: {
    type: 'any',
    description: 'Animation tag object ({ motion, axis?, speed_tenths?, range_tenths?, trigger?, pivot? }) or null to clear.',
  },
  light: {
    type: 'any',
    description: 'Light tag object ({ hex_rgb, range_ft?, behavior?, cone_deg? }) or null to clear.',
  },
  model: {
    type: 'any',
    description: 'Model tag object ({ pack, rig_id, trigger? }) or null to clear.',
  },
  custom: {
    type: 'any',
    description: 'Custom behavior tag ({ behavior, params? }) or { clear_prefix } to remove matching custom tag(s).',
  },
  system_marker: {
    type: 'any',
    description: 'System marker key (e.g. "power", "shields", "ftl") or null to clear #osm1-x-sys-*.',
  },
  clear_all: {
    type: 'boolean',
    description: 'Remove all trailing #osd* / #osm* tags while preserving the room prefix verbatim.',
  },
} as const;

export const setModTagsTool: ToolDef = {
  name: 'set_mod_tags',
  description:
    'Attaches, updates, or clears mod tags (display, anim, light, model, custom #osm1-x-*, or system_marker) on one or more parts in one undo step while preserving room prefixes verbatim and enforcing the 127-byte UTF-8 limit.',
  more: 'Pass null for display/anim/light/model/system_marker to remove that tag, or clear_all: true to strip all mod tags from the target part(s).',
  inputSchema: objectSchema(SET_MOD_TAGS_FIELDS),
  async handler(s: Session, rawInput): Promise<ToolResult> {
    const { catalog, clean } = extractCatalogAndInput(rawInput);
    const input = readInput('set_mod_tags', SET_MOD_TAGS_FIELDS, clean);
    const doc = s.requireOpen('set_mod_tags');
    const ids: number[] = [];
    if (typeof input.part === 'number' && Number.isInteger(input.part)) ids.push(input.part);
    if (Array.isArray(input.parts)) {
      for (const v of input.parts) {
        if (typeof v !== 'number' || !Number.isInteger(v)) {
          throw new ToolRefused('set_mod_tags: parts must contain integer part IDs.');
        }
        if (!ids.includes(v)) ids.push(v);
      }
    }
    if (ids.length === 0) throw new ToolRefused('set_mod_tags: provide part or parts.');

    const reg = registryFor(catalog);
    const edits: api.Edit[] = [];
    const summary: string[] = [];

    for (const id of ids) {
      const p = api.getPart(doc.design, id);
      if (!p) throw new ToolRefused(`set_mod_tags: part ${id} does not exist.`);
      let next = p.header.group ?? '';

      if (input.clear_all === true) {
        next = splitRoomAndModTags(next).room;
      }

      if (Object.hasOwn(clean, 'display') && clean['display'] !== undefined) {
        if (clean['display'] === null) {
          next = removeBehaviorTag(next, 'display', reg);
        } else if (typeof clean['display'] === 'object' && !Array.isArray(clean['display'])) {
          const d = clean['display'] as Record<string, unknown>;
          if (typeof d['kind'] !== 'string' || !d['kind'].trim()) {
            throw new ToolRefused('set_mod_tags: display.kind is required.');
          }
          const res = upsertBehaviorTag(next, 'display', {
            kind: d['kind'],
            ...(typeof d['pack'] === 'string' ? { pack: d['pack'] } : d['pack'] === null ? { pack: null } : {}),
            ...(typeof d['look'] === 'number' ? { look: d['look'] } : {}),
            ...(typeof d['high'] === 'boolean' ? { high: d['high'] } : {}),
            ...(typeof d['scale'] === 'number' ? { scale100: d['scale'] } : {}),
            ...(typeof d['raise10'] === 'number' ? { raise10: d['raise10'] } : {}),
            ...(typeof d['holo'] === 'boolean' ? { holo: d['holo'] } : {}),
            ...(typeof d['up'] === 'boolean' ? { up: d['up'] } : {}),
            ...(d['version'] === 1 || d['version'] === 2 ? { version: d['version'] } : {}),
          }, reg);
          if (!res.ok) throw new ToolRefused(`set_mod_tags (part ${id}): ${res.error}`);
          next = res.group;
        } else {
          throw new ToolRefused('set_mod_tags: display must be an object or null.');
        }
      }

      if (Object.hasOwn(clean, 'anim') && clean['anim'] !== undefined) {
        if (clean['anim'] === null) {
          next = removeBehaviorTag(next, 'anim', reg);
        } else if (typeof clean['anim'] === 'object' && !Array.isArray(clean['anim'])) {
          const a = clean['anim'] as Record<string, unknown>;
          const motionRaw = String(a['motion'] ?? '');
          const activeMotions = MOD_MOTION_KINDS.filter((m): m is Exclude<ModMotionKind, 'none'> => m !== 'none');
          if (!activeMotions.includes(motionRaw as Exclude<ModMotionKind, 'none'>)) {
            throw new ToolRefused(`set_mod_tags: anim.motion must be one of ${activeMotions.join(', ')}.`);
          }
          const motion = motionRaw as Exclude<ModMotionKind, 'none'>;
          const axis = a['axis'] !== undefined ? (String(a['axis']) as ModAxisValue) : undefined;
          if (axis !== undefined && !MOD_AXIS_VALUES.includes(axis)) {
            throw new ToolRefused(`set_mod_tags: anim.axis must be one of ${MOD_AXIS_VALUES.join(', ')}.`);
          }
          const trigger = a['trigger'] !== undefined ? (String(a['trigger']) as ModTriggerValue) : undefined;
          if (trigger !== undefined && !MOD_TRIGGER_VALUES.includes(trigger)) {
            throw new ToolRefused(`set_mod_tags: anim.trigger must be one of ${MOD_TRIGGER_VALUES.join(', ')}.`);
          }
          const pivot = a['pivot'] === 'c' || a['pivot'] === 'lo' || a['pivot'] === 'hi' ? a['pivot'] : undefined;
          const res = upsertBehaviorTag(next, 'anim', {
            motion,
            ...(axis !== undefined ? { axis } : {}),
            ...(typeof a['speed_tenths'] === 'number' ? { speedTenths: a['speed_tenths'] } : {}),
            ...(typeof a['range_tenths'] === 'number' ? { rangeTenths: a['range_tenths'] } : {}),
            ...(trigger !== undefined ? { trigger } : {}),
            ...(pivot !== undefined ? { pivot } : {}),
          }, reg);
          if (!res.ok) throw new ToolRefused(`set_mod_tags (part ${id}): ${res.error}`);
          next = res.group;
        } else {
          throw new ToolRefused('set_mod_tags: anim must be an object or null.');
        }
      }

      if (Object.hasOwn(clean, 'light') && clean['light'] !== undefined) {
        if (clean['light'] === null) {
          next = removeBehaviorTag(next, 'light', reg);
        } else if (typeof clean['light'] === 'object' && !Array.isArray(clean['light'])) {
          const l = clean['light'] as Record<string, unknown>;
          const hex = String(l['hex_rgb'] ?? '').trim().replace(/^#/, '');
          if (!/^[0-9a-fA-F]{6}$/.test(hex)) {
            throw new ToolRefused('set_mod_tags: light.hex_rgb must be a 6-digit hex RGB string.');
          }
          const behavior = l['behavior'] !== undefined ? (String(l['behavior']) as ModLightBehavior) : undefined;
          if (behavior !== undefined && !MOD_LIGHT_BEHAVIORS.includes(behavior)) {
            throw new ToolRefused(`set_mod_tags: light.behavior must be one of ${MOD_LIGHT_BEHAVIORS.join(', ')}.`);
          }
          const res = upsertBehaviorTag(next, 'light', {
            hexRgb: hex,
            ...(typeof l['range_ft'] === 'number' ? { rangeFt: l['range_ft'] } : {}),
            ...(behavior !== undefined ? { behavior } : {}),
            ...(typeof l['cone_deg'] === 'number' || l['cone_deg'] === null ? { coneDeg: l['cone_deg'] as number | null } : {}),
          }, reg);
          if (!res.ok) throw new ToolRefused(`set_mod_tags (part ${id}): ${res.error}`);
          next = res.group;
        } else {
          throw new ToolRefused('set_mod_tags: light must be an object or null.');
        }
      }

      if (Object.hasOwn(clean, 'model') && clean['model'] !== undefined) {
        if (clean['model'] === null) {
          next = removeBehaviorTag(next, 'model', reg);
        } else if (typeof clean['model'] === 'object' && !Array.isArray(clean['model'])) {
          const m = clean['model'] as Record<string, unknown>;
          const pack = String(m['pack'] ?? '').trim();
          const rigId = String(m['rig_id'] ?? '').trim();
          if (!pack || !rigId) throw new ToolRefused('set_mod_tags: model.pack and model.rig_id are required.');
          const trigger = m['trigger'] !== undefined ? (String(m['trigger']) as ModTriggerValue) : undefined;
          if (trigger !== undefined && !MOD_TRIGGER_VALUES.includes(trigger)) {
            throw new ToolRefused(`set_mod_tags: model.trigger must be one of ${MOD_TRIGGER_VALUES.join(', ')}.`);
          }
          const res = upsertBehaviorTag(next, 'model', {
            pack,
            rigId,
            ...(trigger !== undefined ? { trigger } : {}),
          }, reg);
          if (!res.ok) throw new ToolRefused(`set_mod_tags (part ${id}): ${res.error}`);
          next = res.group;
        } else {
          throw new ToolRefused('set_mod_tags: model must be an object or null.');
        }
      }

      if (input.custom !== undefined) {
        if (typeof input.custom !== 'object' || input.custom === null || Array.isArray(input.custom)) {
          throw new ToolRefused('set_mod_tags: custom must be an object.');
        }
        const c = input.custom as Record<string, unknown>;
        if (typeof c['clear_prefix'] === 'string' && c['clear_prefix'].trim()) {
          next = removeBehaviorTag(next, c['clear_prefix'].trim(), reg);
        } else if (typeof c['behavior'] === 'string' && c['behavior'].trim()) {
          const beh = findBehavior(reg, c['behavior'].trim(), 'set_mod_tags');
          const params = { ...defaultsForParams(beh.params), ...coerceParamRecord(c['params'], 'set_mod_tags') };
          const res = upsertBehaviorTag(next, beh, params, reg);
          if (!res.ok) throw new ToolRefused(`set_mod_tags (part ${id}): ${res.error}`);
          next = res.group;
        } else {
          throw new ToolRefused('set_mod_tags: custom requires behavior or clear_prefix.');
        }
      }

      if (Object.hasOwn(clean, 'system_marker') && clean['system_marker'] !== undefined) {
        const tokens = next.split(/\s+/).filter((t) => t.length > 0 && !t.toLowerCase().startsWith(SYSTEM_MARKER_TAG_PREFIX));
        if (clean['system_marker'] === null) {
          next = tokens.join(' ');
        } else {
          const key = String(clean['system_marker']).trim().toLowerCase() as SystemMarkerKey;
          if (!SYSTEM_KEY_SET.has(key)) {
            throw new ToolRefused(`set_mod_tags: system_marker must be one of ${SYSTEM_MARKER_KEYS.join(', ')}, or null.`);
          }
          tokens.push(`${SYSTEM_MARKER_TAG_PREFIX}${key}`);
          next = tokens.join(' ');
        }
      }

      const bytes = utf8ByteLength(next);
      if (bytes > MAX_MOD_GROUP_BYTES) {
        throw new ToolRefused(
          `set_mod_tags (part ${id}): resulting group string is ${bytes} UTF-8 bytes, exceeding the ${MAX_MOD_GROUP_BYTES}-byte limit ("${next}").`,
        );
      }

      edits.push(api.setPartGroup(id, next.length > 0 ? next : null));
      summary.push(`part ${id}: "${next}" (${bytes}/${MAX_MOD_GROUP_BYTES} B)`);
    }

    const res = await s.edit('set mod tags', edits);
    return {
      ...res,
      text: `Updated mod tags on ${ids.length} part${ids.length === 1 ? '' : 's'}:\n${summary.map((line) => `  - ${line}`).join('\n')}`,
    };
  },
};

const LIST_MOD_TAGS_FIELDS = {
  mod: { type: 'string', description: 'Optional mod or pack ID filter.' },
  family: {
    type: 'string',
    description: 'Optional tag family filter ("all", "display", "anim", "light", "model", "custom", or "system"); defaults to "all".',
    schema: { type: 'string', enum: ['all', 'display', 'anim', 'light', 'model', 'custom', 'system'] },
  },
} as const;

export const listModTagsTool: ToolDef = {
  name: 'list_mod_tags',
  description:
    'Lists every part in the open design that carries #osd* / #osm* mod tags, showing part ID, type, hidden flag, room prefix, parsed tags, and UTF-8 byte length out of 127.',
  inputSchema: objectSchema(LIST_MOD_TAGS_FIELDS),
  async handler(s: Session, rawInput): Promise<ToolResult> {
    const { catalog, clean } = extractCatalogAndInput(rawInput);
    const input = readInput('list_mod_tags', LIST_MOD_TAGS_FIELDS, clean);
    const doc = s.requireDoc('list_mod_tags');
    const reg = registryFor(catalog);
    const modFilter = typeof input.mod === 'string' ? input.mod.trim().toLowerCase() : '';
    const family = typeof input.family === 'string' ? input.family : 'all';

    const lines: string[] = [];
    for (const p of doc.design.parts) {
      const grp = p.header.group ?? '';
      if (!grp) continue;
      const parsed = parseGroupTags(grp, reg);
      const hasAny =
        parsed.display !== null ||
        parsed.anim !== null ||
        parsed.light !== null ||
        parsed.model !== null ||
        parsed.custom.length > 0 ||
        parsed.systemMarkers.length > 0 ||
        parsed.unknownTags.length > 0;
      if (!hasAny) continue;

      const tags: string[] = [];
      if ((family === 'all' || family === 'display') && parsed.display) {
        if (!modFilter || (parsed.display.pack ?? '').toLowerCase() === modFilter) tags.push(`display:${parsed.display.raw}`);
      }
      if ((family === 'all' || family === 'anim') && parsed.anim && !modFilter) {
        tags.push(`anim:${parsed.anim.raw}`);
      }
      if ((family === 'all' || family === 'light') && parsed.light && !modFilter) {
        tags.push(`light:${parsed.light.raw}`);
      }
      if ((family === 'all' || family === 'model') && parsed.model) {
        if (!modFilter || parsed.model.pack.toLowerCase() === modFilter) tags.push(`model:${parsed.model.raw}`);
      }
      if (family === 'all' || family === 'custom') {
        for (const c of parsed.custom) {
          if (!modFilter || c.modId.toLowerCase() === modFilter) tags.push(`custom(${c.modId}):${c.raw}`);
        }
      }
      if ((family === 'all' || family === 'system') && parsed.systemMarkers.length > 0 && (!modFilter || modFilter === 'sys')) {
        for (const sm of parsed.systemMarkers) tags.push(`system:${sm}`);
      }
      if (family === 'all' && !modFilter && parsed.unknownTags.length > 0) {
        for (const unk of parsed.unknownTags) tags.push(`unknown:${unk}`);
      }
      if (tags.length === 0) continue;

      const hidden = (p.header.bits & api.BIT_HIDE) !== 0;
      const roomPart = parsed.room ? ` room="${parsed.room}"` : '';
      lines.push(
        `  - part ${p.id} (${api.partTypeName(p.type)}${hidden ? ', hidden' : ''}${roomPart}, ${parsed.byteLength}/${MAX_MOD_GROUP_BYTES} B): ${tags.join(', ')}`,
      );
    }

    if (lines.length === 0) {
      return { text: 'No parts carry matching mod tags.' };
    }
    return { text: `Mod-tagged parts (${lines.length}):\n${lines.join('\n')}` };
  },
};

export const MOD_MCP_TOOLS: readonly ToolDef[] = Object.freeze([
  listModFeaturesTool,
  placeModObjectTool,
  setModTagsTool,
  listModTagsTool,
]);
