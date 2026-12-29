// SPDX-License-Identifier: MIT
// Unified Wave 2 tag codec for part group strings:
// - splits/rejoins room prefix vs trailing `#osd*` / `#osm*` tokens verbatim
// - parses all 4 canonical families (`display`, `anim`, `light`, `model`), registered custom
//   `#osm1-x-<mod.id>-*` templates, canonical `#osm1-x-sys-<key>` markers, and preserves unknown tags
// - enforces the exact 127-byte UTF-8 budget matching `OsmTaggedPart.group[128]`
import {
  MOD_AXIS_VALUES,
  MOD_LIGHT_BEHAVIORS,
  MOD_MOTION_KINDS,
  MOD_TRIGGER_VALUES,
  SYSTEM_MARKER_KEYS,
  type ModAxisValue,
  type ModBehaviorDef,
  type ModLightBehavior,
  type ModMotionKind,
  type ModObjectDef,
  type ModParamDef,
  type ModTriggerValue,
  type SystemMarkerKey,
} from '../../shared/mods/protocol';
import type { ModFeatureRegistry } from './feature-registry';

/** Maximum UTF-8 bytes allowed in a part's group name (`OsmTaggedPart.group` is `char[128]` incl. NUL). */
export const MAX_MOD_GROUP_BYTES = 127;

/** Reserved display pack IDs matching `core-rs`, `hook`, and `main/mods.ts`. */
export const RESERVED_DISPLAY_PACK_IDS: ReadonlySet<string> = new Set(['anim', 'light', 'model', 'x', 'sys']);

export const SYSTEM_MARKER_TAG_PREFIX = '#osm1-x-sys-';

const UTF8_ENCODER = new TextEncoder();
const SYSTEM_MARKER_SET: ReadonlySet<string> = new Set(SYSTEM_MARKER_KEYS);
const AXIS_SET: ReadonlySet<string> = new Set(MOD_AXIS_VALUES);
const TRIGGER_SET: ReadonlySet<string> = new Set(MOD_TRIGGER_VALUES);
const MOTION_SET: ReadonlySet<string> = new Set(MOD_MOTION_KINDS.filter((m) => m !== 'none'));
const LIGHT_BEHAVIOR_SET: ReadonlySet<string> = new Set(MOD_LIGHT_BEHAVIORS);

const DISPLAY_OSD1_RE = /^#osd1-([a-z]{1,31})(?:-([0-9]{1,2})(h?))?(?:-z([0-9]{2,3}))?(-up)?$/;
const DISPLAY_OSD2_RE = /^#osd2-([a-z]{1,31})(?:-([0-9]{1,2})(h?))?(?:-z([0-9]{2,3}))?(?:-f([0-9]{2,3}))?(-holo)?(-up)?$/;
const DISPLAY_OSM_RE = /^#osm1-([a-z][a-z0-9]{1,39})-([a-z][a-z0-9_]{0,31})(?:-([0-9]{1,2})(h?))?(?:-z([0-9]{2,3}))?(?:-f([0-9]{2,3}))?(-holo)?(-up)?$/;
const MODEL_RE = /^#osm1-model-([a-z][a-z0-9]{1,39})-([a-z][a-z0-9_]{0,31})(?:-t(always|pwr|ftl|alert|gear|seat|dmg))?$/;
const HEX6_RE = /^[0-9a-fA-F]{6}$/;

/** Exact UTF-8 byte length (never UTF-16 `.length`). */
export function utf8ByteLength(s: string): number {
  return UTF8_ENCODER.encode(s).byteLength;
}

function isModTagPrefix(tok: string): boolean {
  if (tok.length < 4 || tok[0] !== '#') return false;
  const c1 = tok.charCodeAt(1) | 0x20;
  const c2 = tok.charCodeAt(2) | 0x20;
  const c3 = tok.charCodeAt(3) | 0x20;
  return c1 === 0x6f && c2 === 0x73 && (c3 === 0x64 || c3 === 0x6d);
}

function trimToken(raw: string): string {
  return raw.replace(/[,;)]+$/, '');
}

/**
 * Splits a part's group string into `{ room, tags }`, peeling off trailing whitespace-separated
 * tokens beginning with `#osd` or `#osm` (case-insensitive) verbatim, matching `core-rs`
 * `interior::display_tags::split_room_and_mod_tags`.
 */
export function splitRoomAndModTags(group: string): { room: string; tags: string } {
  const trimmed = group.replace(/\s+$/, '');
  let end = trimmed.length;
  let tagStart = end;
  while (end > 0) {
    let start = end;
    while (start > 0 && !/\s/.test(trimmed[start - 1]!)) {
      start--;
    }
    const tok = trimmed.slice(start, end);
    if (isModTagPrefix(tok)) {
      tagStart = start;
      end = trimmed.slice(0, start).replace(/\s+$/, '').length;
    } else {
      break;
    }
  }
  const tags = trimmed.slice(tagStart).replace(/\s+$/, '');
  const room = tags.length === 0 ? trimmed : trimmed.slice(0, tagStart).replace(/\s+$/, '');
  return { room, tags };
}

/** Rejoins a room prefix and trailing mod tag suffix with a single space when both are non-empty. */
export function joinRoomAndModTags(room: string, tags: string): string {
  if (room.length === 0) return tags;
  if (tags.length === 0) return room;
  return `${room} ${tags}`;
}

export interface ParsedDisplayTag {
  readonly raw: string;
  readonly version?: 1 | 2;
  readonly pack: string | null;
  readonly kind: string;
  readonly look: number;
  readonly high: boolean;
  readonly scale100: number;
  readonly raise10: number;
  readonly holo: boolean;
  readonly up: boolean;
}

export interface ParsedAnimTag {
  readonly raw: string;
  readonly motion: Exclude<ModMotionKind, 'none'>;
  readonly axis: ModAxisValue;
  readonly speedTenths: number;
  readonly rangeTenths: number;
  readonly trigger: ModTriggerValue;
  readonly pivot: 'c' | 'lo' | 'hi';
}

export interface ParsedLightTag {
  readonly raw: string;
  /** Lowercase 6-digit hex RGB (no leading hash). */
  readonly hexRgb: string;
  readonly rangeFt: number;
  readonly behavior: ModLightBehavior;
  readonly coneDeg: number | null;
}

export interface ParsedModelTag {
  readonly raw: string;
  readonly pack: string;
  readonly rigId: string;
  readonly trigger: ModTriggerValue;
}

export type ModParamValue = string | number | boolean;

export interface ParsedCustomTag {
  readonly raw: string;
  readonly key: string;
  readonly prefix: string;
  readonly behaviorId: string;
  readonly modId: string;
  readonly values: Readonly<Record<string, ModParamValue>>;
}

export interface ParsedGroup {
  readonly raw: string;
  readonly room: string;
  readonly byteLength: number;
  readonly display: ParsedDisplayTag | null;
  readonly anim: ParsedAnimTag | null;
  readonly light: ParsedLightTag | null;
  readonly model: ParsedModelTag | null;
  readonly custom: readonly ParsedCustomTag[];
  readonly systemMarkers: readonly string[];
  readonly systemMarkerKeys: readonly SystemMarkerKey[];
  readonly unknownTags: readonly string[];
}

export interface DisplayTagInput {
  readonly kind: string;
  readonly version?: 1 | 2;
  readonly pack?: string | null;
  readonly look?: number;
  readonly high?: boolean;
  readonly scale100?: number;
  readonly scale?: number;
  readonly raise10?: number;
  readonly holo?: boolean;
  readonly up?: boolean;
}

export interface AnimTagInput {
  readonly motion: Exclude<ModMotionKind, 'none'>;
  readonly axis?: ModAxisValue;
  readonly speedTenths?: number;
  readonly rangeTenths?: number;
  readonly trigger?: ModTriggerValue;
  readonly pivot?: 'c' | 'lo' | 'hi';
}

export interface LightTagInput {
  readonly hexRgb: string;
  readonly rangeFt?: number;
  readonly behavior?: ModLightBehavior;
  readonly coneDeg?: number | null;
}

export interface ModelTagInput {
  readonly pack: string;
  readonly rigId: string;
  readonly trigger?: ModTriggerValue;
}

export type TagUpsertValue =
  | string
  | null
  | DisplayTagInput
  | AnimTagInput
  | LightTagInput
  | ModelTagInput
  | Readonly<Record<string, ModParamValue>>;

export type UpsertTagResult =
  | { readonly ok: true; readonly group: string; readonly byteLength: number }
  | { readonly ok: false; readonly error: string; readonly byteLength: number };

function parseUIntDigits(s: string, maxDigits: number): number | null {
  if (s.length === 0 || s.length > maxDigits || !/^[0-9]+$/.test(s)) return null;
  return Number.parseInt(s, 10);
}

function parseDisplayToken(tok: string): ParsedDisplayTag | null {
  const osd1 = DISPLAY_OSD1_RE.exec(tok);
  if (osd1) {
    const scale100 = osd1[4] ? Number.parseInt(osd1[4], 10) : 100;
    if (scale100 < 10) return null;
    return {
      raw: tok,
      version: 1,
      pack: null,
      kind: osd1[1]!,
      look: osd1[2] ? Number.parseInt(osd1[2], 10) : 0,
      high: osd1[3] === 'h',
      scale100,
      raise10: 0,
      holo: false,
      up: osd1[5] === '-up',
    };
  }
  const osd2 = DISPLAY_OSD2_RE.exec(tok);
  if (osd2) {
    const scale100 = osd2[4] ? Number.parseInt(osd2[4], 10) : 100;
    if (scale100 < 10) return null;
    const raise10 = osd2[5] ? Number.parseInt(osd2[5], 10) : 0;
    if (osd2[5] !== undefined && raise10 < 1) return null;
    return {
      raw: tok,
      version: 2,
      pack: null,
      kind: osd2[1]!,
      look: osd2[2] ? Number.parseInt(osd2[2], 10) : 0,
      high: osd2[3] === 'h',
      scale100,
      raise10,
      holo: osd2[6] === '-holo',
      up: osd2[7] === '-up',
    };
  }
  const osm = DISPLAY_OSM_RE.exec(tok);
  if (osm) {
    const pack = osm[1]!;
    if (RESERVED_DISPLAY_PACK_IDS.has(pack)) return null;
    const scale100 = osm[5] ? Number.parseInt(osm[5], 10) : 100;
    if (scale100 < 10) return null;
    const raise10 = osm[6] ? Number.parseInt(osm[6], 10) : 0;
    if (osm[6] !== undefined && raise10 < 1) return null;
    return {
      raw: tok,
      version: 1,
      pack,
      kind: osm[2]!,
      look: osm[3] ? Number.parseInt(osm[3], 10) : 0,
      high: osm[4] === 'h',
      scale100,
      raise10,
      holo: osm[7] === '-holo',
      up: osm[8] === '-up',
    };
  }
  return null;
}

function parseAnimToken(tok: string): ParsedAnimTag | null {
  const prefix = '#osm1-anim-';
  if (!tok.startsWith(prefix)) return null;
  const segs = tok.slice(prefix.length).split('-');
  if (segs.length === 0 || segs.length > 8) return null;
  const motion = segs[0]!;
  if (!MOTION_SET.has(motion)) return null;

  let axis: ModAxisValue = 'z';
  let speedTenths = 10;
  let rangeTenths = 10;
  let trigger: ModTriggerValue = 'always';
  let pivot: 'c' | 'lo' | 'hi' = 'c';
  let seenAxis = false;
  let seenSpeed = false;
  let seenRange = false;
  let seenTrig = false;
  let seenPivot = false;

  for (let i = 1; i < segs.length; i++) {
    const s = segs[i]!;
    if (s.length === 0) return null;
    if (AXIS_SET.has(s)) {
      if (seenAxis) return null;
      seenAxis = true;
      axis = s as ModAxisValue;
    } else if (s.startsWith('s') && s.length > 1 && /[0-9]/.test(s[1]!)) {
      if (seenSpeed) return null;
      const v = parseUIntDigits(s.slice(1), 4);
      if (v === null || v > 9999) return null;
      seenSpeed = true;
      speedTenths = v;
    } else if (s.startsWith('r') && s.length > 1 && /[0-9]/.test(s[1]!)) {
      if (seenRange) return null;
      const v = parseUIntDigits(s.slice(1), 4);
      if (v === null || v > 9999) return null;
      seenRange = true;
      rangeTenths = v;
    } else if (s.startsWith('t') && s.length > 1) {
      if (seenTrig) return null;
      const trig = s.slice(1);
      if (!TRIGGER_SET.has(trig)) return null;
      seenTrig = true;
      trigger = trig as ModTriggerValue;
    } else if (s.startsWith('p') && s.length > 1) {
      if (seenPivot) return null;
      const piv = s.slice(1);
      if (piv !== 'c' && piv !== 'lo' && piv !== 'hi') return null;
      seenPivot = true;
      pivot = piv;
    } else {
      return null;
    }
  }

  return {
    raw: tok,
    motion: motion as Exclude<ModMotionKind, 'none'>,
    axis,
    speedTenths,
    rangeTenths,
    trigger,
    pivot,
  };
}

function parseLightToken(tok: string): ParsedLightTag | null {
  const prefix = '#osm1-light-';
  if (!tok.startsWith(prefix)) return null;
  const segs = tok.slice(prefix.length).split('-');
  if (segs.length === 0 || segs.length > 6) return null;
  const hexRgb = segs[0]!;
  if (!HEX6_RE.test(hexRgb)) return null;

  let rangeFt = 20;
  let behavior: ModLightBehavior = 'on';
  let coneDeg: number | null = null;
  let seenRange = false;
  let seenBeh = false;
  let seenCone = false;

  for (let i = 1; i < segs.length; i++) {
    const s = segs[i]!;
    if (s.startsWith('r') && s.length > 1 && /[0-9]/.test(s[1]!)) {
      if (seenRange) return null;
      const v = parseUIntDigits(s.slice(1), 3);
      if (v === null || v < 1 || v > 500) return null;
      seenRange = true;
      rangeFt = v;
    } else if (s.startsWith('b') && s.length > 1) {
      if (seenBeh) return null;
      const beh = s.slice(1);
      if (!LIGHT_BEHAVIOR_SET.has(beh)) return null;
      seenBeh = true;
      behavior = beh as ModLightBehavior;
    } else if (s.startsWith('c') && s.length > 1 && /[0-9]/.test(s[1]!)) {
      if (seenCone) return null;
      const v = parseUIntDigits(s.slice(1), 2);
      if (v === null || v < 1 || v > 89) return null;
      seenCone = true;
      coneDeg = v;
    } else {
      return null;
    }
  }

  return {
    raw: tok,
    hexRgb: hexRgb.toLowerCase(),
    rangeFt,
    behavior,
    coneDeg,
  };
}

function parseModelToken(tok: string): ParsedModelTag | null {
  const m = MODEL_RE.exec(tok);
  if (!m) return null;
  const trig = m[3] ? (m[3] as ModTriggerValue) : 'always';
  return {
    raw: tok,
    pack: m[1]!,
    rigId: m[2]!,
    trigger: trig,
  };
}

function parseSystemMarkerKey(tok: string): SystemMarkerKey | null {
  if (!tok.startsWith(SYSTEM_MARKER_TAG_PREFIX)) return null;
  const key = tok.slice(SYSTEM_MARKER_TAG_PREFIX.length);
  return SYSTEM_MARKER_SET.has(key) ? (key as SystemMarkerKey) : null;
}

/* ---- Custom tag template compilation & matching ---- */

interface FormatSegment {
  readonly optional: boolean;
  readonly before: string;
  readonly paramId: string | null;
  readonly after: string;
}

interface CompiledFormat {
  readonly prefix: string;
  readonly segments: readonly FormatSegment[];
}

function escapeRegExp(s: string): string {
  return s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function compileTagFormat(prefix: string, format: string): CompiledFormat {
  const body = format.startsWith(prefix) ? format.slice(prefix.length) : '';
  const segments: FormatSegment[] = [];
  const segRe = /\[([^\]]+)\]|([^[{\]]*)\{([a-z][a-z0-9_-]*)\}|([^[{\]]+)/g;
  let m: RegExpExecArray | null;
  while ((m = segRe.exec(body)) !== null) {
    if (m[1] !== undefined) {
      const inner = m[1];
      const ph = /\{([a-z][a-z0-9_-]*)\}/.exec(inner);
      if (ph) {
        segments.push({
          optional: true,
          before: inner.slice(0, ph.index),
          paramId: ph[1]!,
          after: inner.slice(ph.index + ph[0].length),
        });
      } else if (inner.length > 0) {
        segments.push({ optional: true, before: inner, paramId: null, after: '' });
      }
    } else if (m[3] !== undefined) {
      segments.push({
        optional: false,
        before: m[2] ?? '',
        paramId: m[3],
        after: '',
      });
    } else if (m[4] !== undefined && m[4].length > 0) {
      segments.push({ optional: false, before: m[4], paramId: null, after: '' });
    }
  }
  return { prefix, segments };
}

function paramPattern(param: ModParamDef | undefined): string {
  if (!param) return '[^-\\s]+';
  switch (param.type) {
    case 'number':
    case 'range':
      return '[0-9]+';
    case 'color':
      return '[0-9a-fA-F]{6}';
    case 'axis':
      return '(?:x|y|z)';
    case 'trigger':
      return '(?:always|pwr|ftl|alert|gear|seat|dmg)';
    case 'choice':
      return `(?:${param.choices.map((c) => escapeRegExp(c.value)).join('|')})`;
    case 'toggle':
      return param.on_token ? escapeRegExp(param.on_token) : '(?:0|1|on|off|true|false)';
    case 'pack-ref':
      return '[a-z][a-z0-9-]{1,39}';
    case 'text':
      return `[^-\\s]{1,${Math.min(param.max_length ?? 32, 32)}}`;
  }
}

function decodeParamValue(param: ModParamDef, raw: string): ModParamValue | null {
  switch (param.type) {
    case 'number':
    case 'range': {
      if (!/^[0-9]+$/.test(raw)) return null;
      const scale = param.scale ?? 1;
      return Number.parseInt(raw, 10) / scale;
    }
    case 'color':
      return HEX6_RE.test(raw) ? raw.toLowerCase() : null;
    case 'axis':
      return AXIS_SET.has(raw) ? raw : null;
    case 'trigger':
      return TRIGGER_SET.has(raw) ? raw : null;
    case 'choice':
      return param.choices.some((c) => c.value === raw) ? raw : null;
    case 'toggle':
      if (param.on_token) return raw === param.on_token;
      return raw === '1' || raw === 'on' || raw === 'true';
    case 'pack-ref':
      return raw;
    case 'text': {
      const cap = Math.min(param.max_length ?? 32, 32);
      if (raw.length > cap || /\s/.test(raw)) return null;
      return raw;
    }
  }
}

function buildDefaultParamValues(params: readonly ModParamDef[]): Record<string, ModParamValue> {
  const values: Record<string, ModParamValue> = {};
  for (const p of params) {
    values[p.id] = p.type === 'pack-ref' ? (p.default ?? '') : p.default;
  }
  return values;
}

function parseCustomWithBehavior(
  tok: string,
  behavior: ModBehaviorDef | ModObjectDef,
  modId: string,
): ParsedCustomTag | null {
  const prefix = behavior.tag.prefix;
  if (tok !== prefix && !tok.startsWith(`${prefix}-`) && !tok.startsWith(prefix)) return null;
  if (tok === prefix) {
    return {
      raw: tok,
      key: `${modId}:${behavior.id}`,
      prefix,
      behaviorId: behavior.id,
      modId,
      values: buildDefaultParamValues(behavior.params),
    };
  }

  const compiled = compileTagFormat(prefix, behavior.tag.format);
  const paramMap = new Map<string, ModParamDef>(behavior.params.map((p) => [p.id, p]));
  const values = buildDefaultParamValues(behavior.params);

  let pos = prefix.length;
  for (const seg of compiled.segments) {
    if (pos >= tok.length) {
      if (seg.optional) continue;
      return null;
    }
    const param = seg.paramId ? paramMap.get(seg.paramId) : undefined;
    if (param?.type === 'toggle' && param.on_token) {
      const tokRe = new RegExp(`^${escapeRegExp(param.on_token)}(?=-|$)`);
      const tm = tokRe.exec(tok.slice(pos));
      if (tm) {
        values[param.id] = true;
        pos += tm[0].length;
        continue;
      }
      if (seg.optional) {
        values[param.id] = false;
        continue;
      }
      // Also allow fallback before/after syntax below if author used a literal token template.
    }
    const valRe = seg.paramId
      ? new RegExp(`^${escapeRegExp(seg.before)}(${paramPattern(param)})${escapeRegExp(seg.after)}(?=-|$)`)
      : new RegExp(`^${escapeRegExp(seg.before)}${escapeRegExp(seg.after)}(?=-|$)`);
    const m = valRe.exec(tok.slice(pos));
    if (m) {
      if (seg.paramId && m[1] !== undefined) {
        const decoded = param ? decodeParamValue(param, m[1]) : m[1];
        if (decoded === null) return null;
        values[seg.paramId] = decoded;
      }
      pos += m[0].length;
      continue;
    }
    if (!seg.optional) return null;
  }

  if (pos !== tok.length) return null;
  return {
    raw: tok,
    key: `${modId}:${behavior.id}`,
    prefix,
    behaviorId: behavior.id,
    modId,
    values,
  };
}

function parseCustomToken(tok: string, registry?: ModFeatureRegistry): ParsedCustomTag | null {
  if (!registry || !tok.startsWith('#osm1-x-')) return null;
  for (const matcher of registry.getCustomTagMatchers()) {
    if (tok !== matcher.prefix && !tok.startsWith(`${matcher.prefix}-`)) continue;
    const parsed = parseCustomWithBehavior(tok, matcher.behavior, matcher.behavior.modId);
    if (parsed) return parsed;
  }
  return null;
}

/* ---- Formatters ---- */

export function formatDisplayTag(opts: DisplayTagInput): string {
  const kind = opts.kind.trim().toLowerCase();
  const pack = opts.pack?.trim().toLowerCase() ?? '';
  const raise10 =
    opts.raise10 !== undefined && Number.isFinite(opts.raise10)
      ? Math.max(0, Math.min(999, Math.round(opts.raise10)))
      : 0;
  const holo = Boolean(opts.holo);
  const useV2 = !pack && (opts.version === 2 || raise10 > 0 || holo);
  let tag = pack ? `#osm1-${pack}-${kind}` : useV2 ? `#osd2-${kind}` : `#osd1-${kind}`;
  if ((opts.look !== undefined && opts.look > 0) || opts.high) {
    tag += `-${opts.look ?? 0}${opts.high ? 'h' : ''}`;
  }
  const scale = opts.scale100 ?? opts.scale;
  if (scale !== undefined && scale !== 100) {
    tag += `-z${Math.max(10, Math.min(999, Math.round(scale)))}`;
  }
  if (raise10 > 0) {
    tag += `-f${raise10 < 10 ? `0${raise10}` : String(raise10)}`;
  }
  if (holo) tag += '-holo';
  if (opts.up) tag += '-up';
  return tag;
}

export function formatAnimTag(opts: AnimTagInput): string {
  let tag = `#osm1-anim-${opts.motion}`;
  if (opts.axis) tag += `-${opts.axis}`;
  if (opts.speedTenths !== undefined) tag += `-s${Math.max(0, Math.min(9999, Math.round(opts.speedTenths)))}`;
  if (opts.rangeTenths !== undefined) tag += `-r${Math.max(0, Math.min(9999, Math.round(opts.rangeTenths)))}`;
  if (opts.trigger) tag += `-t${opts.trigger}`;
  if (opts.pivot) tag += `-p${opts.pivot}`;
  return tag;
}

export function formatLightTag(opts: LightTagInput): string {
  const hex = opts.hexRgb.replace(/^#/, '').toLowerCase();
  let tag = `#osm1-light-${hex}`;
  if (opts.rangeFt !== undefined) tag += `-r${Math.max(1, Math.min(500, Math.round(opts.rangeFt)))}`;
  if (opts.behavior) tag += `-b${opts.behavior}`;
  if (opts.coneDeg !== undefined && opts.coneDeg !== null) {
    tag += `-c${Math.max(1, Math.min(89, Math.round(opts.coneDeg)))}`;
  }
  return tag;
}

export function formatModelTag(opts: ModelTagInput): string {
  let tag = `#osm1-model-${opts.pack.trim().toLowerCase()}-${opts.rigId.trim().toLowerCase()}`;
  if (opts.trigger && opts.trigger !== 'always') tag += `-t${opts.trigger}`;
  return tag;
}

export function formatCustomTag(
  behavior: ModBehaviorDef | ModObjectDef,
  values: Readonly<Record<string, ModParamValue>>,
): { readonly ok: true; readonly tag: string } | { readonly ok: false; readonly error: string } {
  const compiled = compileTagFormat(behavior.tag.prefix, behavior.tag.format);
  const paramMap = new Map<string, ModParamDef>(behavior.params.map((p) => [p.id, p]));
  let out = compiled.prefix;

  for (const seg of compiled.segments) {
    if (!seg.paramId) {
      if (!seg.optional) out += seg.before + seg.after;
      continue;
    }
    const param = paramMap.get(seg.paramId);
    const rawVal = values[seg.paramId];
    if (rawVal === undefined) {
      if (seg.optional) continue;
      return { ok: false, error: `Missing required parameter "${seg.paramId}".` };
    }
    if (!param) {
      const s = String(rawVal);
      if (/\s/.test(s)) return { ok: false, error: `Parameter "${seg.paramId}" cannot contain whitespace.` };
      out += seg.before + s + seg.after;
      continue;
    }
    if (param.type === 'toggle') {
      if (rawVal) {
        out += param.on_token ? param.on_token : `${seg.before}1${seg.after}`;
      } else if (!seg.optional) {
        out += `${seg.before}0${seg.after}`;
      }
      continue;
    }
    if (param.type === 'pack-ref') {
      const s = String(rawVal).trim().toLowerCase();
      if (s.length === 0) {
        if (seg.optional) continue;
        return { ok: false, error: `Parameter "${param.name}" requires a pack ID.` };
      }
      if (!/^[a-z][a-z0-9-]{1,39}$/.test(s)) {
        return { ok: false, error: `Invalid pack ID "${s}" for "${param.name}".` };
      }
      out += seg.before + s + seg.after;
      continue;
    }
    if (param.type === 'text') {
      const s = String(rawVal);
      const cap = Math.min(param.max_length ?? 32, 32);
      if (s.length > cap || /\s/.test(s)) {
        return { ok: false, error: `Parameter "${param.name}" must be at most ${cap} non-whitespace characters.` };
      }
      if (s.length === 0) {
        if (seg.optional) continue;
        return { ok: false, error: `Parameter "${param.name}" cannot be empty.` };
      }
      out += seg.before + s + seg.after;
      continue;
    }
    if (param.type === 'color') {
      const hex = String(rawVal).replace(/^#/, '').toLowerCase();
      if (!HEX6_RE.test(hex)) {
        return { ok: false, error: `Parameter "${param.name}" must be a 6-digit hex color.` };
      }
      out += seg.before + hex + seg.after;
      continue;
    }
    if (param.type === 'number' || param.type === 'range') {
      const num = Number(rawVal);
      if (!Number.isFinite(num) || num < param.min || num > param.max) {
        return { ok: false, error: `Parameter "${param.name}" must be between ${param.min} and ${param.max}.` };
      }
      const scaled = Math.max(0, Math.round(num * (param.scale ?? 1)));
      out += seg.before + String(scaled) + seg.after;
      continue;
    }
    if (param.type === 'choice') {
      const s = String(rawVal);
      if (!param.choices.some((c) => c.value === s)) {
        return { ok: false, error: `Invalid choice "${s}" for "${param.name}".` };
      }
      out += seg.before + s + seg.after;
      continue;
    }
    if (param.type === 'axis') {
      const s = String(rawVal);
      if (!AXIS_SET.has(s)) return { ok: false, error: `Invalid axis "${s}" for "${param.name}".` };
      out += seg.before + s + seg.after;
      continue;
    }
    if (param.type === 'trigger') {
      const s = String(rawVal);
      if (!TRIGGER_SET.has(s)) return { ok: false, error: `Invalid trigger "${s}" for "${param.name}".` };
      out += seg.before + s + seg.after;
    }
  }

  return { ok: true, tag: out };
}

/* ---- Main parser ---- */

export function parseGroupTags(group: string | null | undefined, registry?: ModFeatureRegistry): ParsedGroup {
  const raw = group ?? '';
  const { room } = splitRoomAndModTags(raw);
  const byteLength = utf8ByteLength(raw);

  let display: ParsedDisplayTag | null = null;
  let anim: ParsedAnimTag | null = null;
  let light: ParsedLightTag | null = null;
  let model: ParsedModelTag | null = null;
  const custom: ParsedCustomTag[] = [];
  const systemMarkers: string[] = [];
  const systemMarkerKeys: SystemMarkerKey[] = [];
  const unknownTags: string[] = [];

  for (const part of raw.split(/\s+/)) {
    if (!part) continue;
    const tok = trimToken(part);
    if (!isModTagPrefix(tok)) continue;

    // Canonical system markers (`#osm1-x-sys-<key>`).
    const sysKey = parseSystemMarkerKey(tok);
    if (sysKey !== null) {
      systemMarkers.push(tok);
      if (!systemMarkerKeys.includes(sysKey)) systemMarkerKeys.push(sysKey);
      continue;
    }

    // Canonical anim / light / model families.
    if (tok.startsWith('#osm1-anim-')) {
      const parsed: ParsedAnimTag | null = anim === null ? parseAnimToken(tok) : null;
      if (parsed) {
        anim = parsed;
        continue;
      }
      unknownTags.push(tok);
      continue;
    }
    if (tok.startsWith('#osm1-light-')) {
      const parsed: ParsedLightTag | null = light === null ? parseLightToken(tok) : null;
      if (parsed) {
        light = parsed;
        continue;
      }
      unknownTags.push(tok);
      continue;
    }
    if (tok.startsWith('#osm1-model-')) {
      const parsed: ParsedModelTag | null = model === null ? parseModelToken(tok) : null;
      if (parsed) {
        model = parsed;
        continue;
      }
      unknownTags.push(tok);
      continue;
    }

    // Registered custom `#osm1-x-<mod.id>-*` tags.
    if (tok.startsWith('#osm1-x-')) {
      const parsed = parseCustomToken(tok, registry);
      if (parsed) {
        custom.push(parsed);
        continue;
      }
      unknownTags.push(tok);
      continue;
    }

    // Display tags (`#osd1-*`, `#osd2-*`, and `#osm1-<pack>-<kind>`).
    if (tok.startsWith('#osd1-') || tok.startsWith('#osd2-') || tok.startsWith('#osm1-')) {
      const parsed: ParsedDisplayTag | null = display === null ? parseDisplayToken(tok) : null;
      if (parsed) {
        display = parsed;
        continue;
      }
      unknownTags.push(tok);
      continue;
    }

    // Any other `#osd*` / `#osm*` token is preserved verbatim.
    unknownTags.push(tok);
  }

  return {
    raw,
    room,
    byteLength,
    display,
    anim,
    light,
    model,
    custom,
    systemMarkers,
    systemMarkerKeys,
    unknownTags,
  };
}

/* ---- Token classification & mutation helpers ---- */

function matchesCanonicalFamily(tok: string, family: 'display' | 'anim' | 'light' | 'model'): boolean {
  if (family === 'anim') return tok.startsWith('#osm1-anim-') && parseAnimToken(tok) !== null;
  if (family === 'light') return tok.startsWith('#osm1-light-') && parseLightToken(tok) !== null;
  if (family === 'model') return tok.startsWith('#osm1-model-') && parseModelToken(tok) !== null;
  return (tok.startsWith('#osd1-') || tok.startsWith('#osd2-') || tok.startsWith('#osm1-')) && parseDisplayToken(tok) !== null;
}

function isCanonicalFamily(key: string): key is 'display' | 'anim' | 'light' | 'model' {
  return key === 'display' || key === 'anim' || key === 'light' || key === 'model';
}

function resolveBehaviorDef(
  behavior: string | ModBehaviorDef | ModObjectDef,
  registry?: ModFeatureRegistry,
): ModBehaviorDef | ModObjectDef | null {
  if (typeof behavior !== 'string') return behavior;
  if (!registry) return null;
  const entry = registry.getById(behavior);
  if (entry && 'tag' in entry && 'params' in entry) return entry;
  return registry.getBehaviors().find((b) => b.tag.prefix === behavior) ?? null;
}

function matchesRemovalKey(tok: string, key: string, registry?: ModFeatureRegistry): boolean {
  if (tok === key) return true;
  if (isCanonicalFamily(key)) {
    return matchesCanonicalFamily(tok, key);
  }
  const beh = resolveBehaviorDef(key, registry);
  if (beh) {
    if (beh.tag.family !== 'custom') return matchesCanonicalFamily(tok, beh.tag.family);
    return tok === beh.tag.prefix || tok.startsWith(`${beh.tag.prefix}-`);
  }
  if (key.startsWith('#osm1-x-')) {
    return tok === key || tok.startsWith(`${key}-`);
  }
  return false;
}

/**
 * Adds, updates, or replaces a single behavior tag in `group` while preserving the room prefix,
 * sibling tags, system markers, and unrecognized `#osm*` / `#osd*` tokens verbatim.
 * Enforces the exact 127-byte UTF-8 budget without truncating.
 */
export function upsertBehaviorTag(
  group: string | null | undefined,
  behavior: string | ModBehaviorDef | ModObjectDef,
  value: TagUpsertValue,
  registry?: ModFeatureRegistry,
): UpsertTagResult {
  const raw = group ?? '';
  const def = resolveBehaviorDef(behavior, registry);
  const key = typeof behavior === 'string' ? behavior : behavior.tag.family === 'custom' ? behavior.tag.prefix : behavior.tag.family;

  if (value === null) {
    const next = removeBehaviorTag(raw, key, registry);
    return { ok: true, group: next, byteLength: utf8ByteLength(next) };
  }

  let nextToken: string;
  if (typeof value === 'string') {
    const trimmed = value.trim();
    if (trimmed.length === 0) {
      const next = removeBehaviorTag(raw, key, registry);
      return { ok: true, group: next, byteLength: utf8ByteLength(next) };
    }
    if (/\s/.test(trimmed)) {
      return { ok: false, error: 'Tag token must not contain whitespace.', byteLength: utf8ByteLength(raw) };
    }
    nextToken = trimmed;
  } else if (def && def.tag.family === 'custom') {
    const formatted = formatCustomTag(def, value as Readonly<Record<string, ModParamValue>>);
    if (!formatted.ok) {
      return { ok: false, error: formatted.error, byteLength: utf8ByteLength(raw) };
    }
    nextToken = formatted.tag;
  } else if (def && def.tag.family === 'display') {
    const v = value as Record<string, ModParamValue>;
    if (typeof v['kind'] === 'string') {
      nextToken = formatDisplayTag(v as unknown as DisplayTagInput);
    } else {
      const pfx = def.tag.prefix;
      const osd = pfx.startsWith('#osd1-') || pfx.startsWith('#osd2-') ? pfx.slice(6) : null;
      const osdVer = pfx.startsWith('#osd2-') ? 2 : undefined;
      const osm = pfx.startsWith('#osm1-') ? pfx.slice(6) : null;
      const dashIdx = osm ? osm.indexOf('-') : -1;
      const pack = osm && dashIdx > 0 ? osm.slice(0, dashIdx) : null;
      const kind = osd ?? (osm && dashIdx > 0 ? osm.slice(dashIdx + 1) : '');
      nextToken = formatDisplayTag({
        kind,
        ...(osdVer ? { version: osdVer } : {}),
        pack,
        look: v['look'] !== undefined ? Number(v['look']) : undefined,
        high: Boolean(v['high']),
        scale100: v['scale'] !== undefined ? Number(v['scale']) : undefined,
        raise10: v['raise10'] !== undefined ? Number(v['raise10']) : undefined,
        holo: Boolean(v['holo']),
        up: Boolean(v['up']),
      });
    }
  } else if (def && def.tag.family === 'model') {
    const v = value as Record<string, ModParamValue>;
    if (typeof v['pack'] === 'string' && typeof v['rigId'] === 'string') {
      nextToken = formatModelTag(v as unknown as ModelTagInput);
    } else {
      const rest = def.tag.prefix.startsWith('#osm1-model-') ? def.tag.prefix.slice(12) : '';
      const dash = rest.indexOf('-');
      const pack = dash > 0 ? rest.slice(0, dash) : '';
      const rigId = dash > 0 ? rest.slice(dash + 1) : '';
      nextToken = formatModelTag({
        pack,
        rigId,
        trigger: (v['trigger'] as ModTriggerValue | undefined) ?? 'always',
      });
    }
  } else if (key === 'display') {
    nextToken = formatDisplayTag(value as DisplayTagInput);
  } else if (key === 'anim' || (def && def.tag.family === 'anim')) {
    nextToken = formatAnimTag(value as AnimTagInput);
  } else if (key === 'light' || (def && def.tag.family === 'light')) {
    nextToken = formatLightTag(value as LightTagInput);
  } else if (key === 'model') {
    nextToken = formatModelTag(value as ModelTagInput);
  } else {
    return { ok: false, error: `Unknown mod behavior "${key}".`, byteLength: utf8ByteLength(raw) };
  }

  const tokens = raw.trim().split(/\s+/).filter((p) => p.length > 0);
  const out: string[] = [];
  let replaced = false;

  for (const tokRaw of tokens) {
    const clean = trimToken(tokRaw);
    if (matchesRemovalKey(clean, key, registry)) {
      if (!replaced) {
        const trailing = tokRaw.slice(clean.length);
        out.push(nextToken + trailing);
        replaced = true;
      }
      continue;
    }
    out.push(tokRaw);
  }

  if (!replaced) {
    out.push(nextToken);
  }

  const nextGroup = out.join(' ');
  const byteLength = utf8ByteLength(nextGroup);
  if (byteLength > MAX_MOD_GROUP_BYTES) {
    return {
      ok: false,
      error: `Group name exceeds ${MAX_MOD_GROUP_BYTES} UTF-8 bytes (${byteLength} / ${MAX_MOD_GROUP_BYTES}).`,
      byteLength,
    };
  }
  return { ok: true, group: nextGroup, byteLength };
}

/**
 * Removes all tokens matching `key` (canonical family `'display'|'anim'|'light'|'model'`,
 * registered behavior id/qualifiedId, custom prefix, or exact raw token), preserving room prefix,
 * sibling tags, system markers, and unrecognized tokens verbatim.
 */
export function removeBehaviorTag(
  group: string | null | undefined,
  key: string,
  registry?: ModFeatureRegistry,
): string {
  const raw = group ?? '';
  const tokens = raw.trim().split(/\s+/).filter((p) => p.length > 0);
  if (tokens.length === 0) return '';
  const out = tokens.filter((tokRaw) => !matchesRemovalKey(trimToken(tokRaw), key, registry));
  return out.join(' ');
}
