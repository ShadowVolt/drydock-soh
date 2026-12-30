// SPDX-License-Identifier: MIT
// Declarative Display Pack Builder (`displays.json` + `.png` assets) matching displays.schema.json,
// shared/mods/protocol.ts, and display-pack-renderer.ts. Uses only theme.ts / CSS var(--...) tokens.
import {
  DISPLAY_BAR_METRICS,
  DISPLAY_COLOR_REF_NAMES,
  DISPLAY_IMAGE_FITS,
  DISPLAY_TELEMETRY_PLACEHOLDERS,
  DISPLAY_WIDGET_TYPES,
  type DisplayAlertBannerWidget,
  type DisplayBarMetric,
  type DisplayBarWidget,
  type DisplayColorRefName,
  type DisplayDef,
  type DisplayImageFit,
  type DisplayImageWidget,
  type DisplayLabelWidget,
  type DisplayLookDef,
  type DisplayPackDef,
  type DisplayProjectionDef,
  type DisplayRectWidget,
  type DisplayShieldRingWidget,
  type DisplaySystemListWidget,
  type DisplayWidgetDef,
  type DisplayWidgetType,
} from '../../shared/mods/protocol';
import { MAX_ASSET_PACK_BYTES, MAX_PNG_DIM } from '../../shared/mods/limits';
import {
  renderDisplayPackToCanvas,
  type DisplayTelemetryState,
} from '../preview/display-pack-renderer';
import { css, VIEW_COLOURS } from '../theme';
import {
  createPackBuilderFrame,
  formatPackBytes,
  getPackBuilderContent,
  type PackBuilderDraft,
  type PackBuilderFile,
} from './pack-builder-common';

export interface DisplayPackBuilderHandle {
  readonly element: HTMLElement;
  dispose: () => void;
}

export const DISPLAY_KIND_RE = /^[a-z][a-z0-9_]{0,31}$/;
export const DISPLAY_HEX6_RE = /^[0-9a-fA-F]{6}$/;
export const DISPLAY_PNG_FILE_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}\.png$/;

export const MAX_DISPLAYS_COUNT = 32;
export const MAX_DISPLAY_LOOKS = 16;
export const MAX_DISPLAY_WIDGETS = 64;
export const MAX_DISPLAY_JSON_BYTES = 256 * 1024;
export const MAX_DISPLAY_PACK_BYTES = MAX_ASSET_PACK_BYTES;
export const MAX_DISPLAY_PNG_DIM = MAX_PNG_DIM;

export const DISPLAY_COLOR_REFS = DISPLAY_COLOR_REF_NAMES;
export type DisplayColorRef = DisplayColorRefName;

export { DISPLAY_BAR_METRICS, type DisplayBarMetric };

export interface DisplayPackPaletteDraft {
  bg: string;
  primary: string;
  accent: string;
  warn: string;
  crit: string;
  text: string;
}

export interface DisplayPackLookDraft extends DisplayPackPaletteDraft {
  id: number;
  name: string;
  h?: DisplayPackPaletteDraft;
}

export interface DisplayPackProjectionDraft {
  height_ft: number;
  spin_dps: number;
  opacity: number;
  tilt_deg: number;
}

export interface DisplayPackWidgetBaseDraft {
  type: DisplayWidgetType;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface DisplayPackRectWidgetDraft extends DisplayPackWidgetBaseDraft {
  type: 'rect';
  fill?: string;
  border?: string;
  radius?: number;
}

export interface DisplayPackLabelWidgetDraft extends DisplayPackWidgetBaseDraft {
  type: 'label';
  text: string;
  color?: string;
  size?: number;
  align?: 'left' | 'center' | 'right';
  bold?: boolean;
}

export interface DisplayPackBarWidgetDraft extends DisplayPackWidgetBaseDraft {
  type: 'bar';
  metric: DisplayBarMetric;
  label?: string;
  orientation?: 'horizontal' | 'vertical';
  color?: string;
}

export interface DisplayPackAlertBannerWidgetDraft extends DisplayPackWidgetBaseDraft {
  type: 'alert_banner';
  text_green?: string;
  text_yellow?: string;
  text_red?: string;
}

export interface DisplayPackSystemListWidgetDraft extends DisplayPackWidgetBaseDraft {
  type: 'system_list';
  max_rows?: number;
  compact?: boolean;
}

export interface DisplayPackShieldRingWidgetDraft extends DisplayPackWidgetBaseDraft {
  type: 'shield_ring';
  show_labels?: boolean;
  color?: string;
}

export interface DisplayPackImageWidgetDraft extends DisplayPackWidgetBaseDraft {
  type: 'image';
  file: string;
  opacity?: number;
  fit?: DisplayImageFit;
}

export type DisplayPackWidgetDraft =
  | DisplayPackRectWidgetDraft
  | DisplayPackLabelWidgetDraft
  | DisplayPackBarWidgetDraft
  | DisplayPackAlertBannerWidgetDraft
  | DisplayPackSystemListWidgetDraft
  | DisplayPackShieldRingWidgetDraft
  | DisplayPackImageWidgetDraft;

export interface DisplayPackDisplayDraft {
  kind: string;
  name: string;
  hologram: boolean;
  background: string;
  looks: DisplayPackLookDraft[];
  widgets: DisplayPackWidgetDraft[];
  projection: DisplayPackProjectionDraft;
}

export interface DisplayPackDraft {
  displays: DisplayPackDisplayDraft[];
  assets: Map<string, Uint8Array>;
}

export interface DisplayTelemetrySimState {
  alert: number;
  hullPct: number;
  shieldPct: number;
  ftlState: number;
  highContrast: boolean;
  lookIndex: number;
}

const HASH_PREFIX = String.fromCharCode(35);
const COLOR_REF_SET = new Set<string>(DISPLAY_COLOR_REFS);
const BAR_METRIC_SET = new Set<string>(DISPLAY_BAR_METRICS);
const WIDGET_TYPE_SET = new Set<string>(DISPLAY_WIDGET_TYPES);
const IMAGE_FIT_SET = new Set<string>(DISPLAY_IMAGE_FITS);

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

function hasOnlyKeys(obj: Record<string, unknown>, allowed: ReadonlySet<string>): string | null {
  for (const k of Object.keys(obj)) {
    if (!allowed.has(k)) return k;
  }
  return null;
}

function isSafePngName(name: string): boolean {
  return DISPLAY_PNG_FILE_RE.test(name) && !name.includes('..');
}

const THEME_HEX = {
  bg: css(VIEW_COLOURS.uvDim).slice(1),
  primary: css(VIEW_COLOURS.game.walked).slice(1),
  accent: css(VIEW_COLOURS.doorHelper).slice(1),
  warn: css(VIEW_COLOURS.warning).slice(1),
  crit: css(VIEW_COLOURS.marker).slice(1),
  text: css(VIEW_COLOURS.sheet.text).slice(1),
  hcBg: css(VIEW_COLOURS.black).slice(1),
  hcText: css(VIEW_COLOURS.light).slice(1),
  hcAccent: css(VIEW_COLOURS.outlineActive).slice(1),
} as const;

export const DEFAULT_DISPLAY_TELEMETRY: Readonly<DisplayTelemetrySimState> = Object.freeze({
  alert: 0,
  hullPct: 82,
  shieldPct: 68,
  ftlState: 1,
  highContrast: false,
  lookIndex: 0,
});

function cleanHex6(raw: string): string {
  return raw.trim().replace(/^#/, '').toLowerCase();
}

function isValidColorRef(raw: string): boolean {
  return COLOR_REF_SET.has(raw) || DISPLAY_HEX6_RE.test(raw);
}

function isFiniteIn(v: number, min: number, max: number): boolean {
  return typeof v === 'number' && Number.isFinite(v) && v >= min && v <= max;
}

function round4(n: number): number {
  return Math.round(n * 10000) / 10000;
}

/** Validates PNG signature and IHDR dimensions (1..2048 x 1..2048) matching osm_image_decode caps. */
export function inspectPngHeader(bytes: Uint8Array): { width: number; height: number } | null {
  if (bytes.length < 24) return null;
  const sig = [137, 80, 78, 71, 13, 10, 26, 10];
  for (let i = 0; i < sig.length; i++) {
    if (bytes[i] !== sig[i]) return null;
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const ihdrLen = view.getUint32(8, false);
  if (ihdrLen !== 13) return null;
  const ihdrType =
    bytes[12] === 73 && bytes[13] === 72 && bytes[14] === 68 && bytes[15] === 82;
  if (!ihdrType) return null;
  const width = view.getUint32(16, false);
  const height = view.getUint32(20, false);
  if (width < 1 || height < 1 || width > MAX_DISPLAY_PNG_DIM || height > MAX_DISPLAY_PNG_DIM) {
    return null;
  }
  return { width, height };
}

export function createDefaultPalette(): DisplayPackPaletteDraft {
  return {
    bg: THEME_HEX.bg,
    primary: THEME_HEX.primary,
    accent: THEME_HEX.accent,
    warn: THEME_HEX.warn,
    crit: THEME_HEX.crit,
    text: THEME_HEX.text,
  };
}

export function createDefaultHighContrastPalette(): DisplayPackPaletteDraft {
  return {
    bg: THEME_HEX.hcBg,
    primary: THEME_HEX.hcText,
    accent: THEME_HEX.hcAccent,
    warn: THEME_HEX.warn,
    crit: THEME_HEX.crit,
    text: THEME_HEX.hcText,
  };
}

export function createDefaultLook(id = 0, name = 'Standard'): DisplayPackLookDraft {
  return {
    id,
    name,
    ...createDefaultPalette(),
  };
}

export function createDefaultProjection(): DisplayPackProjectionDraft {
  return {
    height_ft: 2.5,
    spin_dps: 0,
    opacity: 0.85,
    tilt_deg: 0,
  };
}

export function createDefaultWidget(type: DisplayWidgetType): DisplayPackWidgetDraft {
  switch (type) {
    case 'rect':
      return {
        type: 'rect',
        x: 0.02,
        y: 0.02,
        w: 0.96,
        h: 0.96,
        fill: 'bg',
        border: 'accent',
        radius: 0.04,
      };
    case 'label':
      return {
        type: 'label',
        x: 0.05,
        y: 0.06,
        w: 0.9,
        h: 0.12,
        text: 'HULL {hull_pct} | SHD {shield_pct} | {alert}',
        color: 'text',
        size: 0.08,
        align: 'center',
        bold: true,
      };
    case 'bar':
      return {
        type: 'bar',
        x: 0.05,
        y: 0.22,
        w: 0.45,
        h: 0.1,
        metric: 'hull',
        label: 'HULL',
        orientation: 'horizontal',
        color: 'primary',
      };
    case 'alert_banner':
      return {
        type: 'alert_banner',
        x: 0.05,
        y: 0.36,
        w: 0.9,
        h: 0.11,
        text_green: 'GREEN ALERT',
        text_yellow: 'YELLOW ALERT',
        text_red: 'RED ALERT',
      };
    case 'system_list':
      return {
        type: 'system_list',
        x: 0.05,
        y: 0.52,
        w: 0.48,
        h: 0.42,
        max_rows: 6,
        compact: false,
      };
    case 'shield_ring':
      return {
        type: 'shield_ring',
        x: 0.58,
        y: 0.52,
        w: 0.36,
        h: 0.42,
        show_labels: true,
      };
    case 'image':
      return {
        type: 'image',
        x: 0.58,
        y: 0.2,
        w: 0.36,
        h: 0.14,
        file: 'badge.png',
        opacity: 1,
        fit: 'contain',
      };
  }
}

export function createDefaultDisplayDef(
  kind = 'status_panel',
  name = 'Status Panel',
): DisplayPackDisplayDraft {
  return {
    kind,
    name,
    hologram: false,
    background: THEME_HEX.bg,
    looks: [
      {
        ...createDefaultLook(0, 'Standard'),
        h: createDefaultHighContrastPalette(),
      },
    ],
    projection: createDefaultProjection(),
    widgets: [
      createDefaultWidget('rect'),
      createDefaultWidget('label'),
      createDefaultWidget('bar'),
      createDefaultWidget('alert_banner'),
      createDefaultWidget('system_list'),
      createDefaultWidget('shield_ring'),
    ],
  };
}

export function createDefaultDisplayPackDraft(): DisplayPackDraft {
  return {
    displays: [createDefaultDisplayDef()],
    assets: new Map<string, Uint8Array>(),
  };
}

/** Converts a DisplayPackDisplayDraft into a DisplayDef suitable for renderDisplayPackToCanvas. */
export function toDisplayDef(d: DisplayPackDisplayDraft): DisplayDef {
  const looks: DisplayLookDef[] = d.looks.map((l) => ({
    id: l.id,
    name: l.name,
    bg: l.bg,
    primary: l.primary,
    accent: l.accent,
    warn: l.warn,
    crit: l.crit,
    text: l.text,
    ...(l.h ? { h: { ...l.h } } : {}),
  }));

  const widgets: DisplayWidgetDef[] = d.widgets.map((w) => {
    const base = {
      x: round4(w.x),
      y: round4(w.y),
      w: round4(w.w),
      h: round4(w.h),
    };
    switch (w.type) {
      case 'rect': {
        const rw: DisplayRectWidget = {
          ...base,
          type: 'rect',
          ...(w.fill !== undefined ? { fill: w.fill } : {}),
          ...(w.border !== undefined ? { border: w.border } : {}),
          ...(w.radius !== undefined ? { radius: round4(w.radius) } : {}),
        };
        return rw;
      }
      case 'label': {
        const lw: DisplayLabelWidget = {
          ...base,
          type: 'label',
          text: w.text,
          ...(w.color !== undefined ? { color: w.color } : {}),
          ...(w.size !== undefined ? { size: w.size } : {}),
          ...(w.align !== undefined ? { align: w.align } : {}),
          ...(w.bold !== undefined ? { bold: w.bold } : {}),
        };
        return lw;
      }
      case 'bar': {
        const bw: DisplayBarWidget = {
          ...base,
          type: 'bar',
          metric: w.metric,
          ...(w.label !== undefined && w.label.length > 0 ? { label: w.label } : {}),
          ...(w.orientation !== undefined ? { orientation: w.orientation } : {}),
          ...(w.color !== undefined ? { color: w.color } : {}),
        };
        return bw;
      }
      case 'alert_banner': {
        const aw: DisplayAlertBannerWidget = {
          ...base,
          type: 'alert_banner',
          ...(w.text_green !== undefined && w.text_green.length > 0 ? { text_green: w.text_green } : {}),
          ...(w.text_yellow !== undefined && w.text_yellow.length > 0 ? { text_yellow: w.text_yellow } : {}),
          ...(w.text_red !== undefined && w.text_red.length > 0 ? { text_red: w.text_red } : {}),
        };
        return aw;
      }
      case 'system_list': {
        const sw: DisplaySystemListWidget = {
          ...base,
          type: 'system_list',
          ...(w.max_rows !== undefined ? { max_rows: Math.round(w.max_rows) } : {}),
          ...(w.compact !== undefined ? { compact: w.compact } : {}),
        };
        return sw;
      }
      case 'shield_ring': {
        const srw: DisplayShieldRingWidget = {
          ...base,
          type: 'shield_ring',
          ...(w.show_labels !== undefined ? { show_labels: w.show_labels } : {}),
          ...(w.color !== undefined ? { color: w.color } : {}),
        };
        return srw;
      }
      case 'image': {
        const iw: DisplayImageWidget = {
          ...base,
          type: 'image',
          file: w.file,
          ...(w.opacity !== undefined ? { opacity: round4(w.opacity) } : {}),
          ...(w.fit !== undefined ? { fit: w.fit } : {}),
        };
        return iw;
      }
    }
  });

  const projection: DisplayProjectionDef | undefined = d.hologram
    ? {
        height_ft: d.projection.height_ft,
        spin_dps: d.projection.spin_dps,
        opacity: d.projection.opacity,
        tilt_deg: d.projection.tilt_deg,
      }
    : undefined;

  return {
    kind: d.kind,
    name: d.name,
    hologram: d.hologram,
    background: d.background,
    looks,
    widgets,
    ...(projection !== undefined ? { projection } : {}),
  };
}

/** Builds deterministic, formatted `displays.json` matching `DisplayPackDef` and `displays.schema.json`. */
export function buildDisplaysJson(draft: DisplayPackDraft): string {
  const pack: DisplayPackDef = {
    displays: draft.displays.map((d) => toDisplayDef(d)),
  };
  return `${JSON.stringify(pack, null, 2)}\n`;
}

function validatePalette(p: DisplayPackPaletteDraft, where: string, errors: string[]): void {
  for (const key of DISPLAY_COLOR_REFS) {
    if (!DISPLAY_HEX6_RE.test(p[key])) {
      errors.push(`${where}.${key} must be a 6-digit hex color (no leading ${HASH_PREFIX}).`);
    }
  }
}

/** Validates a DisplayPackDraft against displays.schema.json rules and pack limits. */
export function validateDisplayPackDraft(draft: DisplayPackDraft): string[] {
  const errors: string[] = [];

  if (draft.displays.length < 1 || draft.displays.length > MAX_DISPLAYS_COUNT) {
    errors.push(`Pack must contain 1..${MAX_DISPLAYS_COUNT} displays (currently ${draft.displays.length}).`);
  }

  const seenKinds = new Set<string>();
  const referencedImages = new Set<string>();

  for (let i = 0; i < draft.displays.length; i++) {
    const d = draft.displays[i]!;
    const where = `displays[${i}]`;

    if (!DISPLAY_KIND_RE.test(d.kind)) {
      const hint = d.kind.includes('-') ? ' (hyphens are not allowed; use underscores)' : '';
      errors.push(`${where}.kind "${d.kind}" must match ${DISPLAY_KIND_RE.source}${hint}.`);
    } else if (seenKinds.has(d.kind)) {
      errors.push(`${where}.kind "${d.kind}" is duplicated.`);
    } else {
      seenKinds.add(d.kind);
    }

    if (d.name.trim().length < 1 || d.name.length > 60) {
      errors.push(`${where}.name must be 1..60 characters.`);
    }

    if (!DISPLAY_HEX6_RE.test(d.background)) {
      errors.push(`${where}.background must be a 6-digit hex color.`);
    }

    if (d.hologram) {
      const proj = d.projection;
      if (!isFiniteIn(proj.height_ft, 0.1, 50)) {
        errors.push(`${where}.projection.height_ft must be between 0.1 and 50.`);
      }
      if (!isFiniteIn(proj.spin_dps, -360, 360)) {
        errors.push(`${where}.projection.spin_dps must be between -360 and 360.`);
      }
      if (!isFiniteIn(proj.opacity, 0.05, 1)) {
        errors.push(`${where}.projection.opacity must be between 0.05 and 1.`);
      }
      if (!isFiniteIn(proj.tilt_deg, -89, 89)) {
        errors.push(`${where}.projection.tilt_deg must be between -89 and 89.`);
      }
    }

    if (d.looks.length < 1 || d.looks.length > MAX_DISPLAY_LOOKS) {
      errors.push(`${where}.looks must contain 1..${MAX_DISPLAY_LOOKS} entries.`);
    }
    const seenLookIds = new Set<number>();
    for (let j = 0; j < d.looks.length; j++) {
      const l = d.looks[j]!;
      const lWhere = `${where}.looks[${j}]`;
      if (!Number.isInteger(l.id) || l.id < 0 || l.id > 99) {
        errors.push(`${lWhere}.id must be an integer between 0 and 99.`);
      } else if (seenLookIds.has(l.id)) {
        errors.push(`${lWhere}.id ${l.id} is duplicated.`);
      } else {
        seenLookIds.add(l.id);
      }
      if (l.name.trim().length < 1 || l.name.length > 40) {
        errors.push(`${lWhere}.name must be 1..40 characters.`);
      }
      validatePalette(l, lWhere, errors);
      if (l.h) {
        validatePalette(l.h, `${lWhere}.h`, errors);
      }
    }

    if (d.widgets.length < 1 || d.widgets.length > MAX_DISPLAY_WIDGETS) {
      errors.push(`${where}.widgets must contain 1..${MAX_DISPLAY_WIDGETS} entries.`);
    }
    for (let j = 0; j < d.widgets.length; j++) {
      const w = d.widgets[j]!;
      const wWhere = `${where}.widgets[${j}]`;
      if (!WIDGET_TYPE_SET.has(w.type)) {
        errors.push(`${wWhere}.type "${String(w.type)}" is unknown.`);
        continue;
      }
      if (!isFiniteIn(w.x, 0, 1)) errors.push(`${wWhere}.x must be in 0..1.`);
      if (!isFiniteIn(w.y, 0, 1)) errors.push(`${wWhere}.y must be in 0..1.`);
      if (!isFiniteIn(w.w, 0, 1)) errors.push(`${wWhere}.w must be in 0..1.`);
      if (!isFiniteIn(w.h, 0, 1)) errors.push(`${wWhere}.h must be in 0..1.`);

      switch (w.type) {
        case 'rect':
          if (w.fill !== undefined && w.fill !== '' && !isValidColorRef(w.fill)) {
            errors.push(`${wWhere}.fill must be a color ref or 6-digit hex.`);
          }
          if (w.border !== undefined && w.border !== '' && !isValidColorRef(w.border)) {
            errors.push(`${wWhere}.border must be a color ref or 6-digit hex.`);
          }
          if (w.radius !== undefined && !isFiniteIn(w.radius, 0, 0.5)) {
            errors.push(`${wWhere}.radius must be in 0..0.5.`);
          }
          break;
        case 'label':
          if (w.text.length < 1 || w.text.length > 120) {
            errors.push(`${wWhere}.text must be 1..120 characters.`);
          }
          if (w.color !== undefined && w.color !== '' && !isValidColorRef(w.color)) {
            errors.push(`${wWhere}.color must be a color ref or 6-digit hex.`);
          }
          if (w.size !== undefined && !isFiniteIn(w.size, 0.01, 1)) {
            errors.push(`${wWhere}.size must be in 0.01..1.`);
          }
          if (w.align !== undefined && w.align !== 'left' && w.align !== 'center' && w.align !== 'right') {
            errors.push(`${wWhere}.align must be left, center, or right.`);
          }
          break;
        case 'bar':
          if (!BAR_METRIC_SET.has(w.metric)) {
            errors.push(`${wWhere}.metric "${String(w.metric)}" is invalid.`);
          }
          if (w.label !== undefined && (w.label.length < 1 || w.label.length > 40)) {
            errors.push(`${wWhere}.label must be 1..40 characters.`);
          }
          if (w.orientation !== undefined && w.orientation !== 'horizontal' && w.orientation !== 'vertical') {
            errors.push(`${wWhere}.orientation must be horizontal or vertical.`);
          }
          if (w.color !== undefined && w.color !== '' && !isValidColorRef(w.color)) {
            errors.push(`${wWhere}.color must be a color ref or 6-digit hex.`);
          }
          break;
        case 'alert_banner':
          if (w.text_green !== undefined && (w.text_green.length < 1 || w.text_green.length > 60)) {
            errors.push(`${wWhere}.text_green must be 1..60 characters.`);
          }
          if (w.text_yellow !== undefined && (w.text_yellow.length < 1 || w.text_yellow.length > 60)) {
            errors.push(`${wWhere}.text_yellow must be 1..60 characters.`);
          }
          if (w.text_red !== undefined && (w.text_red.length < 1 || w.text_red.length > 60)) {
            errors.push(`${wWhere}.text_red must be 1..60 characters.`);
          }
          break;
        case 'system_list':
          if (w.max_rows !== undefined && (!Number.isInteger(w.max_rows) || w.max_rows < 1 || w.max_rows > 16)) {
            errors.push(`${wWhere}.max_rows must be an integer 1..16.`);
          }
          break;
        case 'shield_ring':
          if (w.color !== undefined && w.color !== '' && !isValidColorRef(w.color)) {
            errors.push(`${wWhere}.color must be a color ref or 6-digit hex.`);
          }
          break;
        case 'image':
          if (!isSafePngName(w.file)) {
            errors.push(`${wWhere}.file "${w.file}" must be a safe .png filename.`);
          } else {
            referencedImages.add(w.file);
            if (!draft.assets.has(w.file)) {
              errors.push(`${wWhere}.file "${w.file}" is missing from pack assets.`);
            }
          }
          if (w.opacity !== undefined && !isFiniteIn(w.opacity, 0, 1)) {
            errors.push(`${wWhere}.opacity must be in 0..1.`);
          }
          if (w.fit !== undefined && !IMAGE_FIT_SET.has(w.fit)) {
            errors.push(`${wWhere}.fit must be contain, cover, or stretch.`);
          }
          break;
      }
    }
  }

  let totalBytes = new TextEncoder().encode(buildDisplaysJson(draft)).byteLength;
  if (totalBytes > MAX_DISPLAY_JSON_BYTES) {
    errors.push(`displays.json exceeds 256 KB (${totalBytes} bytes).`);
  }

  for (const [name, bytes] of draft.assets.entries()) {
    if (!isSafePngName(name)) {
      errors.push(`Asset "${name}" is not a valid .png filename.`);
      continue;
    }
    if (!inspectPngHeader(bytes)) {
      errors.push(`Asset "${name}" is not a valid PNG within ${MAX_DISPLAY_PNG_DIM}x${MAX_DISPLAY_PNG_DIM}.`);
    }
    totalBytes += bytes.byteLength;
  }

  if (totalBytes > MAX_DISPLAY_PACK_BYTES) {
    errors.push(`Pack total size exceeds ${formatPackBytes(MAX_DISPLAY_PACK_BYTES)} (${totalBytes} bytes).`);
  }

  // Referenced image check already flagged missing files above.
  void referencedImages;

  return errors;
}

function parsePaletteObject(raw: unknown, allowedKeys: ReadonlySet<string>): DisplayPackPaletteDraft | string {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return 'palette must be an object';
  const o = raw as Record<string, unknown>;
  const badKey = hasOnlyKeys(o, allowedKeys);
  if (badKey !== null) return `unknown field "${badKey}"`;
  const pick = (key: DisplayColorRef): string | null => {
    const v = o[key];
    if (typeof v !== 'string') return null;
    return cleanHex6(v);
  };
  const bg = pick('bg');
  const primary = pick('primary');
  const accent = pick('accent');
  const warn = pick('warn');
  const crit = pick('crit');
  const text = pick('text');
  if (bg === null || primary === null || accent === null || warn === null || crit === null || text === null) {
    return 'palette must define bg, primary, accent, warn, crit, and text hex6 strings';
  }
  return { bg, primary, accent, warn, crit, text };
}

function parseWidgetObject(raw: unknown): DisplayPackWidgetDraft | string {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return 'widget must be an object';
  const o = raw as Record<string, unknown>;
  const type = o['type'];
  if (typeof type !== 'string' || !WIDGET_TYPE_SET.has(type)) {
    return `unknown widget type "${String(type)}"`;
  }
  const x = typeof o['x'] === 'number' ? o['x'] : NaN;
  const y = typeof o['y'] === 'number' ? o['y'] : NaN;
  const w = typeof o['w'] === 'number' ? o['w'] : NaN;
  const h = typeof o['h'] === 'number' ? o['h'] : NaN;
  const base: DisplayPackWidgetBaseDraft = {
    type: type as DisplayWidgetType,
    x,
    y,
    w,
    h,
  };

  switch (type as DisplayWidgetType) {
    case 'rect': {
      const badKey = hasOnlyKeys(o, DISPLAY_RECT_KEYS);
      if (badKey !== null) return `unknown rect field "${badKey}"`;
      return {
        ...base,
        type: 'rect',
        ...(typeof o['fill'] === 'string' ? { fill: o['fill'] } : {}),
        ...(typeof o['border'] === 'string' ? { border: o['border'] } : {}),
        ...(typeof o['radius'] === 'number' ? { radius: o['radius'] } : {}),
      };
    }
    case 'label': {
      const badKey = hasOnlyKeys(o, DISPLAY_LABEL_KEYS);
      if (badKey !== null) return `unknown label field "${badKey}"`;
      const align = o['align'] === 'left' || o['align'] === 'center' || o['align'] === 'right' ? o['align'] : undefined;
      return {
        ...base,
        type: 'label',
        text: typeof o['text'] === 'string' ? o['text'] : '',
        ...(typeof o['color'] === 'string' ? { color: o['color'] } : {}),
        ...(typeof o['size'] === 'number' ? { size: o['size'] } : {}),
        ...(align !== undefined ? { align } : {}),
        ...(typeof o['bold'] === 'boolean' ? { bold: o['bold'] } : {}),
      };
    }
    case 'bar': {
      const badKey = hasOnlyKeys(o, DISPLAY_BAR_KEYS);
      if (badKey !== null) return `unknown bar field "${badKey}"`;
      const rawMetric = typeof o['metric'] === 'string' ? o['metric'] : '';
      const orient = o['orientation'] === 'horizontal' || o['orientation'] === 'vertical' ? o['orientation'] : undefined;
      return {
        ...base,
        type: 'bar',
        metric: rawMetric as DisplayBarMetric,
        ...(typeof o['label'] === 'string' ? { label: o['label'] } : {}),
        ...(orient !== undefined ? { orientation: orient } : {}),
        ...(typeof o['color'] === 'string' ? { color: o['color'] } : {}),
      };
    }
    case 'alert_banner': {
      const badKey = hasOnlyKeys(o, DISPLAY_ALERT_KEYS);
      if (badKey !== null) return `unknown alert_banner field "${badKey}"`;
      return {
        ...base,
        type: 'alert_banner',
        ...(typeof o['text_green'] === 'string' ? { text_green: o['text_green'] } : {}),
        ...(typeof o['text_yellow'] === 'string' ? { text_yellow: o['text_yellow'] } : {}),
        ...(typeof o['text_red'] === 'string' ? { text_red: o['text_red'] } : {}),
      };
    }
    case 'system_list': {
      const badKey = hasOnlyKeys(o, DISPLAY_SYSTEM_LIST_KEYS);
      if (badKey !== null) return `unknown system_list field "${badKey}"`;
      return {
        ...base,
        type: 'system_list',
        ...(typeof o['max_rows'] === 'number' ? { max_rows: o['max_rows'] } : {}),
        ...(typeof o['compact'] === 'boolean' ? { compact: o['compact'] } : {}),
      };
    }
    case 'shield_ring': {
      const badKey = hasOnlyKeys(o, DISPLAY_SHIELD_RING_KEYS);
      if (badKey !== null) return `unknown shield_ring field "${badKey}"`;
      return {
        ...base,
        type: 'shield_ring',
        ...(typeof o['show_labels'] === 'boolean' ? { show_labels: o['show_labels'] } : {}),
        ...(typeof o['color'] === 'string' ? { color: o['color'] } : {}),
      };
    }
    case 'image': {
      const badKey = hasOnlyKeys(o, DISPLAY_IMAGE_KEYS);
      if (badKey !== null) return `unknown image field "${badKey}"`;
      const rawFit = o['fit'];
      if (rawFit !== undefined && (typeof rawFit !== 'string' || !IMAGE_FIT_SET.has(rawFit))) {
        return `invalid image fit "${String(rawFit)}"`;
      }
      return {
        ...base,
        type: 'image',
        file: typeof o['file'] === 'string' ? o['file'] : '',
        ...(typeof o['opacity'] === 'number' ? { opacity: o['opacity'] } : {}),
        ...(rawFit !== undefined ? { fit: rawFit as DisplayImageFit } : {}),
      };
    }
  }
}

/**
 * Parses an existing Display Pack (`PackBuilderDraft` from `Open Existing Pack…`) back into
 * an editable `DisplayPackDraft` strictly matching `api/displays.schema.json`.
 */
export function parseDisplayPackDraft(pack: PackBuilderDraft): {
  draft: DisplayPackDraft;
  errors: string[];
} {
  const errors: string[] = [];
  const assets = new Map<string, Uint8Array>();
  let displaysFile: PackBuilderFile | undefined;

  for (const f of pack.files) {
    if (f.name === 'displays.json') {
      displaysFile = f;
    } else if (f.name.toLowerCase().endsWith('.png')) {
      assets.set(f.name, f.bytes.slice());
    }
  }

  if (!displaysFile) {
    return {
      draft: createDefaultDisplayPackDraft(),
      errors: ['Pack is missing displays.json.'],
    };
  }

  let parsed: unknown;
  try {
    parsed = JSON.parse(new TextDecoder().decode(displaysFile.bytes));
  } catch {
    return {
      draft: createDefaultDisplayPackDraft(),
      errors: ['displays.json is not valid JSON.'],
    };
  }

  if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) {
    return {
      draft: createDefaultDisplayPackDraft(),
      errors: ['displays.json must be a JSON object.'],
    };
  }

  const rootBad = hasOnlyKeys(parsed as Record<string, unknown>, DISPLAY_ROOT_KEYS);
  if (rootBad !== null) {
    errors.push(`displays.json has unknown field "${rootBad}".`);
  }

  const rawDisplays = (parsed as Record<string, unknown>)['displays'];
  if (!Array.isArray(rawDisplays) || rawDisplays.length === 0) {
    return {
      draft: createDefaultDisplayPackDraft(),
      errors: [...errors, 'displays.json must contain a non-empty "displays" array.'],
    };
  }

  const displays: DisplayPackDisplayDraft[] = [];
  for (let i = 0; i < rawDisplays.length; i++) {
    const entry = rawDisplays[i];
    if (!entry || typeof entry !== 'object' || Array.isArray(entry)) {
      errors.push(`displays[${i}] must be an object.`);
      continue;
    }
    const d = entry as Record<string, unknown>;
    const dispBad = hasOnlyKeys(d, DISPLAY_KEYS);
    if (dispBad !== null) {
      errors.push(`displays[${i}] has unknown field "${dispBad}".`);
    }
    const kind = typeof d['kind'] === 'string' ? d['kind'] : '';
    const name = typeof d['name'] === 'string' ? d['name'] : '';
    const hologram = Boolean(d['hologram']);
    const background = typeof d['background'] === 'string' ? cleanHex6(d['background']) : THEME_HEX.bg;

    const rawLooks = Array.isArray(d['looks']) ? d['looks'] : [];
    const looks: DisplayPackLookDraft[] = [];
    for (let j = 0; j < rawLooks.length; j++) {
      const rl = rawLooks[j];
      const basePal = parsePaletteObject(rl, DISPLAY_LOOK_KEYS);
      if (typeof basePal === 'string') {
        errors.push(`displays[${i}].looks[${j}]: ${basePal}.`);
        continue;
      }
      const lo = rl as Record<string, unknown>;
      const id = typeof lo['id'] === 'number' ? lo['id'] : NaN;
      const lName = typeof lo['name'] === 'string' ? lo['name'] : '';
      const rawH = lo['h'];
      let hPal: DisplayPackPaletteDraft | undefined;
      if (rawH !== undefined) {
        const parsedH = parsePaletteObject(rawH, DISPLAY_PALETTE_KEYS);
        if (typeof parsedH === 'string') {
          errors.push(`displays[${i}].looks[${j}].h: ${parsedH}.`);
        } else {
          hPal = parsedH;
        }
      }
      looks.push({
        id,
        name: lName,
        ...basePal,
        ...(hPal ? { h: hPal } : {}),
      });
    }

    const rawWidgets = Array.isArray(d['widgets']) ? d['widgets'] : [];
    const widgets: DisplayPackWidgetDraft[] = [];
    for (let j = 0; j < rawWidgets.length; j++) {
      const pw = parseWidgetObject(rawWidgets[j]);
      if (typeof pw === 'string') {
        errors.push(`displays[${i}].widgets[${j}]: ${pw}.`);
      } else {
        widgets.push(pw);
      }
    }

    const rawProj =
      d['projection'] && typeof d['projection'] === 'object' && !Array.isArray(d['projection'])
        ? (d['projection'] as Record<string, unknown>)
        : undefined;
    if (d['projection'] !== undefined && !rawProj) {
      errors.push(`displays[${i}].projection must be an object.`);
    } else if (rawProj) {
      const projBad = hasOnlyKeys(rawProj, DISPLAY_PROJECTION_KEYS);
      if (projBad !== null) {
        errors.push(`displays[${i}].projection has unknown field "${projBad}".`);
      }
    }
    const projection: DisplayPackProjectionDraft = {
      height_ft: typeof rawProj?.['height_ft'] === 'number' ? rawProj['height_ft'] : 2.5,
      spin_dps: typeof rawProj?.['spin_dps'] === 'number' ? rawProj['spin_dps'] : 0,
      opacity: typeof rawProj?.['opacity'] === 'number' ? rawProj['opacity'] : 0.85,
      tilt_deg: typeof rawProj?.['tilt_deg'] === 'number' ? rawProj['tilt_deg'] : 0,
    };

    displays.push({ kind, name, hologram, background, looks, widgets, projection });
  }

  const draft: DisplayPackDraft = { displays, assets };
  const validationErrors = validateDisplayPackDraft(draft);
  return { draft, errors: [...errors, ...validationErrors] };
}

/** Builds a DisplayTelemetryState from the builder's interactive preview controls. */
export function buildSampleTelemetry(sim: DisplayTelemetrySimState): DisplayTelemetryState {
  const hull = Math.max(0, Math.min(1, sim.hullPct / 100));
  const shield = Math.max(0, Math.min(1, sim.shieldPct / 100));
  return {
    structure: hull,
    shields: [
      shield,
      Math.max(0, shield - 0.1),
      Math.min(1, shield + 0.08),
      Math.max(0, shield - 0.05),
      shield,
      Math.max(0, shield - 0.15),
    ],
    alert: sim.alert,
    ftlState: sim.ftlState,
    ftlCharge: sim.ftlState === 1 ? 0.65 : sim.ftlState === 2 || sim.ftlState === 3 ? 1 : 0,
    power: 0.92,
    powerOn: true,
    fuel: 0.74,
    capacitor: 0.58,
    worstSystem: Math.min(hull, 0.45),
    systems: [
      { key: 'power', name: 'Power', left: 0.95, on: true },
      { key: 'shields', name: 'Shields', left: shield, on: shield > 0.05 },
      { key: 'ftl', name: 'FTL', left: sim.ftlState === 0 ? 0.5 : 0.9, on: sim.ftlState !== 0 },
      { key: 'fuel', name: 'Fuel', left: 0.74, on: true },
      { key: 'capacitor', name: 'Capacitor', left: 0.58, on: true },
      { key: 'life_support', name: 'Life Support', left: Math.max(0.2, hull), on: true },
    ],
  };
}

/* ---------------- Scoped CSS (theme tokens only, zero literal colors) ---------------- */

const STYLE_ID = 'drydock-display-pack-builder-style';

function ensureStyles(): void {
  if (typeof document === 'undefined' || document.getElementById(STYLE_ID)) return;
  const style = document.createElement('style');
  style.id = STYLE_ID;
  style.textContent = `
.dpb-root { display: grid; grid-template-columns: minmax(260px, 1fr) minmax(300px, 1.15fr); gap: 12px; font-size: 12px; color: var(--text); }
.dpb-col { display: flex; flex-direction: column; gap: 8px; min-width: 0; }
.dpb-section { display: flex; flex-direction: column; gap: 6px; padding: 8px; border: 1px solid var(--line); border-radius: 6px; background: var(--bg-field); }
.dpb-section-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; font-weight: 600; color: var(--text-strong); }
.dpb-row { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.dpb-grid2 { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; }
.dpb-grid4 { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 4px; }
.dpb-field { display: flex; flex-direction: column; gap: 2px; min-width: 0; font-size: 11px; color: var(--text-dim); }
.dpb-field input, .dpb-field select, .dpb-field textarea { background: var(--bg-panel); color: var(--text); border: 1px solid var(--line-strong); border-radius: 4px; padding: 3px 6px; font-size: 12px; min-width: 0; }
.dpb-check { display: inline-flex; align-items: center; gap: 4px; font-size: 11px; color: var(--text); cursor: pointer; }
.dpb-btn { background: var(--bg-hover); color: var(--text); border: 1px solid var(--line-strong); border-radius: 4px; padding: 3px 8px; font-size: 11px; cursor: pointer; }
.dpb-btn:hover { background: var(--bg-pressed); }
.dpb-btn-accent { background: var(--accent); color: var(--on-accent); border-color: var(--accent); font-weight: 600; }
.dpb-btn-danger { color: var(--problem); border-color: var(--problem); background: transparent; }
.dpb-color-row { display: flex; align-items: center; gap: 4px; }
.dpb-color-row input[type="color"] { width: 28px; height: 22px; padding: 0; border: 1px solid var(--line-strong); background: transparent; cursor: pointer; }
.dpb-list { display: flex; flex-direction: column; gap: 4px; max-height: 180px; overflow-y: auto; }
.dpb-item { display: flex; align-items: center; justify-content: space-between; gap: 6px; padding: 4px 6px; border: 1px solid var(--line); border-radius: 4px; background: var(--bg-panel); cursor: pointer; }
.dpb-item.active { border-color: var(--accent); color: var(--text-strong); }
.dpb-canvas-wrap { display: flex; align-items: center; justify-content: center; padding: 8px; border: 1px solid var(--line-strong); border-radius: 4px; background: var(--bg-tooltip); }
.dpb-canvas { width: 100%; height: auto; aspect-ratio: 16 / 9; display: block; border: 1px solid var(--line); }
.dpb-token-bar { display: flex; flex-wrap: wrap; gap: 4px; }
.dpb-token-btn { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 10px; padding: 2px 5px; background: var(--bg-panel); color: var(--accent); border: 1px solid var(--line-strong); border-radius: 3px; cursor: pointer; }
.dpb-errors { margin: 0; padding: 6px 8px 6px 20px; border: 1px solid var(--problem); border-radius: 4px; background: var(--bg-tooltip); color: var(--problem); font-size: 11px; max-height: 120px; overflow-y: auto; }
.dpb-ok { padding: 4px 8px; border: 1px solid var(--ok); border-radius: 4px; color: var(--ok); font-size: 11px; }
.dpb-meta-note { font-size: 11px; color: var(--text-dim); }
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

function makeLabeledField(labelText: string, control: HTMLElement): HTMLElement {
  const wrap = el('label', 'dpb-field');
  wrap.append(el('span', '', labelText), control);
  return wrap;
}

function makeTextInput(value: string, onInput: (val: string) => void, placeholder = ''): HTMLInputElement {
  const input = el('input');
  input.type = 'text';
  input.value = value;
  if (placeholder) input.placeholder = placeholder;
  input.addEventListener('input', () => onInput(input.value));
  return input;
}

function makeNumberInput(
  value: number,
  opts: { min?: number; max?: number; step?: number },
  onChange: (val: number) => void,
): HTMLInputElement {
  const input = el('input');
  input.type = 'number';
  input.value = String(value);
  if (opts.min !== undefined) input.min = String(opts.min);
  if (opts.max !== undefined) input.max = String(opts.max);
  if (opts.step !== undefined) input.step = String(opts.step);
  input.addEventListener('input', () => {
    const n = Number(input.value);
    if (Number.isFinite(n)) onChange(n);
  });
  return input;
}

function makeCheckbox(labelText: string, checked: boolean, onChange: (val: boolean) => void): HTMLElement {
  const label = el('label', 'dpb-check');
  const box = el('input');
  box.type = 'checkbox';
  box.checked = checked;
  box.addEventListener('change', () => onChange(box.checked));
  label.append(box, el('span', '', labelText));
  return label;
}

function makeSelect<T extends string>(
  options: readonly { readonly value: T; readonly label: string }[],
  value: T,
  onChange: (val: T) => void,
): HTMLSelectElement {
  const sel = el('select');
  for (const o of options) {
    const opt = el('option');
    opt.value = o.value;
    opt.textContent = o.label;
    if (o.value === value) opt.selected = true;
    sel.append(opt);
  }
  sel.addEventListener('change', () => onChange(sel.value as T));
  return sel;
}

function makeHex6Control(
  value: string,
  onChange: (hex6: string) => void,
): HTMLElement {
  const row = el('div', 'dpb-color-row');
  const picker = el('input');
  picker.type = 'color';
  const clean = cleanHex6(value);
  picker.value = DISPLAY_HEX6_RE.test(clean) ? `${HASH_PREFIX}${clean}` : `${HASH_PREFIX}${THEME_HEX.primary}`;

  const text = el('input');
  text.type = 'text';
  text.value = value;
  text.maxLength = 6;
  text.style.flex = '1';

  picker.addEventListener('input', () => {
    const next = cleanHex6(picker.value);
    text.value = next;
    onChange(next);
  });
  text.addEventListener('input', () => {
    const next = cleanHex6(text.value);
    if (DISPLAY_HEX6_RE.test(next)) picker.value = `${HASH_PREFIX}${next}`;
    onChange(next);
  });

  row.append(picker, text);
  return row;
}

function makeColorRefControl(
  value: string | undefined,
  fallbackHex: string,
  onChange: (val: string) => void,
): HTMLElement {
  const row = el('div', 'dpb-color-row');
  const mode = el('select');
  for (const ref of DISPLAY_COLOR_REFS) {
    const o = el('option');
    o.value = ref;
    o.textContent = ref;
    mode.append(o);
  }
  const customOpt = el('option');
  customOpt.value = '__hex__';
  customOpt.textContent = 'hex';
  mode.append(customOpt);

  const isRef = value !== undefined && COLOR_REF_SET.has(value);
  mode.value = isRef ? value! : '__hex__';

  const hexInput = makeHex6Control(isRef ? fallbackHex : (value ?? fallbackHex), (h) => {
    mode.value = '__hex__';
    onChange(h);
  });
  hexInput.style.display = mode.value === '__hex__' ? 'flex' : 'none';

  mode.addEventListener('change', () => {
    if (mode.value === '__hex__') {
      hexInput.style.display = 'flex';
      onChange(fallbackHex);
    } else {
      hexInput.style.display = 'none';
      onChange(mode.value);
    }
  });

  row.append(mode, hexInput);
  return row;
}

/**
 * Creates the interactive Display Pack Builder panel reusing `createPackBuilderFrame`
 * and `renderDisplayPackToCanvas`.
 */
export function createDisplayPackBuilder(opts?: {
  onChanged?: () => void;
  onBundled?: (id: string) => void;
}): DisplayPackBuilderHandle {
  ensureStyles();

  let draft: DisplayPackDraft = createDefaultDisplayPackDraft();
  let selectedDisplayIdx = 0;
  let selectedLookIdx = 0;
  let selectedWidgetIdx = 0;
  let sim: DisplayTelemetrySimState = { ...DEFAULT_DISPLAY_TELEMETRY };
  let disposed = false;

  const imageElements = new Map<string, HTMLImageElement>();
  const imageUrls = new Map<string, string>();

  const root = el('div', 'dpb-root');
  const leftCol = el('div', 'dpb-col');
  const rightCol = el('div', 'dpb-col');
  root.append(leftCol, rightCol);

  const previewCanvas = el('canvas', 'dpb-canvas');
  previewCanvas.width = 512;
  previewCanvas.height = 288;
  const validationHost = el('div');

  const frame = createPackBuilderFrame({
    kind: 'displays',
    title: 'Display Pack Builder',
    getDraft: (): PackBuilderDraft => {
      const files: PackBuilderFile[] = [
        {
          name: 'displays.json',
          bytes: new TextEncoder().encode(buildDisplaysJson(draft)),
        },
      ];
      for (const [name, bytes] of draft.assets.entries()) {
        files.push({ name, bytes });
      }
      return {
        kind: 'displays',
        meta: frame.getMeta(),
        files,
      };
    },
    validate: () => validateDisplayPackDraft(draft),
    onLoadDraft: (loaded) => {
      const result = parseDisplayPackDraft(loaded);
      draft = result.draft;
      selectedDisplayIdx = 0;
      selectedLookIdx = 0;
      selectedWidgetIdx = 0;
      sim.lookIndex = 0;
      rebuildImageCache();
      renderAll();
      opts?.onChanged?.();
    },
    onChanged: opts?.onChanged,
    onBundled: opts?.onBundled,
  });

  getPackBuilderContent(frame.element).append(root);

  function revokeImageCache(): void {
    for (const url of imageUrls.values()) {
      if (typeof URL.revokeObjectURL === 'function') URL.revokeObjectURL(url);
    }
    imageUrls.clear();
    imageElements.clear();
  }

  function rebuildImageCache(): void {
    revokeImageCache();
    if (typeof Image === 'undefined' || typeof URL.createObjectURL !== 'function') return;
    for (const [name, bytes] of draft.assets.entries()) {
      try {
        const blob = new Blob([bytes as BlobPart], { type: 'image/png' });
        const url = URL.createObjectURL(blob);
        const img = new Image();
        img.addEventListener('load', () => {
          if (!disposed) drawPreview();
        });
        img.src = url;
        imageUrls.set(name, url);
        imageElements.set(name, img);
      } catch {
        // Ignore preview decode errors in headless environments.
      }
    }
  }

  function activeDisplay(): DisplayPackDisplayDraft {
    if (selectedDisplayIdx >= draft.displays.length) selectedDisplayIdx = Math.max(0, draft.displays.length - 1);
    return draft.displays[selectedDisplayIdx]!;
  }

  function activeLook(d: DisplayPackDisplayDraft): DisplayPackLookDraft {
    if (selectedLookIdx >= d.looks.length) selectedLookIdx = Math.max(0, d.looks.length - 1);
    return d.looks[selectedLookIdx]!;
  }

  function activeWidget(d: DisplayPackDisplayDraft): DisplayPackWidgetDraft | undefined {
    if (d.widgets.length === 0) return undefined;
    if (selectedWidgetIdx >= d.widgets.length) selectedWidgetIdx = Math.max(0, d.widgets.length - 1);
    return d.widgets[selectedWidgetIdx];
  }

  function notifyChange(): void {
    drawPreview();
    renderValidation();
    frame.refreshStatus();
    opts?.onChanged?.();
  }

  function drawPreview(): void {
    const ctx = previewCanvas.getContext('2d');
    if (!ctx || draft.displays.length === 0) return;
    const def = toDisplayDef(activeDisplay());
    const lookIdx = Math.max(0, Math.min(def.looks.length - 1, sim.lookIndex));
    const telemetry = buildSampleTelemetry(sim);
    const readyImages = new Map<string, CanvasImageSource>();
    for (const [name, img] of imageElements.entries()) {
      if (img.complete && img.naturalWidth > 0) readyImages.set(name, img);
    }
    renderDisplayPackToCanvas(
      def,
      lookIdx,
      sim.highContrast,
      telemetry,
      ctx,
      previewCanvas.width,
      previewCanvas.height,
      readyImages,
    );
  }

  function renderValidation(): void {
    validationHost.replaceChildren();
    const errs = validateDisplayPackDraft(draft);
    if (errs.length === 0) {
      validationHost.append(el('div', 'dpb-ok', 'Schema valid (displays.schema.json)'));
      return;
    }
    const ul = el('ul', 'dpb-errors');
    for (const err of errs) ul.append(el('li', '', err));
    validationHost.append(ul);
  }

  function renderDisplaysSection(): HTMLElement {
    const sec = el('div', 'dpb-section');
    const head = el('div', 'dpb-section-head');
    head.append(el('span', '', `Displays (${draft.displays.length}/${MAX_DISPLAYS_COUNT})`));

    const addBtn = el('button', 'dpb-btn dpb-btn-accent', '+ Add Display');
    addBtn.type = 'button';
    addBtn.disabled = draft.displays.length >= MAX_DISPLAYS_COUNT;
    addBtn.addEventListener('click', () => {
      let n = draft.displays.length + 1;
      let kind = `display_${n}`;
      while (draft.displays.some((x) => x.kind === kind)) {
        n++;
        kind = `display_${n}`;
      }
      draft.displays.push(createDefaultDisplayDef(kind, `Display ${n}`));
      selectedDisplayIdx = draft.displays.length - 1;
      selectedLookIdx = 0;
      selectedWidgetIdx = 0;
      renderAll();
      notifyChange();
    });
    head.append(addBtn);
    sec.append(head);

    const list = el('div', 'dpb-list');
    draft.displays.forEach((d, idx) => {
      const item = el('div', `dpb-item${idx === selectedDisplayIdx ? ' active' : ''}`);
      const label = el('span', '', `${d.name || d.kind} (${d.kind})`);
      item.addEventListener('click', () => {
        selectedDisplayIdx = idx;
        selectedLookIdx = 0;
        selectedWidgetIdx = 0;
        sim.lookIndex = 0;
        renderAll();
        drawPreview();
      });
      const del = el('button', 'dpb-btn dpb-btn-danger', 'Delete Display');
      del.type = 'button';
      del.disabled = draft.displays.length <= 1;
      del.addEventListener('click', (e) => {
        e.stopPropagation();
        if (draft.displays.length <= 1) return;
        draft.displays.splice(idx, 1);
        selectedDisplayIdx = Math.max(0, Math.min(selectedDisplayIdx, draft.displays.length - 1));
        selectedLookIdx = 0;
        selectedWidgetIdx = 0;
        renderAll();
        notifyChange();
      });
      item.append(label, del);
      list.append(item);
    });
    sec.append(list);

    const d = activeDisplay();
    const grid = el('div', 'dpb-grid2');
    grid.append(
      makeLabeledField(
        'Kind (a-z, 0-9, _ — no hyphens)',
        makeTextInput(d.kind, (v) => {
          d.kind = v;
          notifyChange();
        }),
      ),
      makeLabeledField(
        'Display Name',
        makeTextInput(d.name, (v) => {
          d.name = v;
          notifyChange();
        }),
      ),
      makeLabeledField(
        'Background (hex6)',
        makeHex6Control(d.background, (v) => {
          d.background = v;
          notifyChange();
        }),
      ),
    );
    sec.append(grid);

    const holoRow = el('div', 'dpb-row');
    holoRow.append(
      makeCheckbox('Hologram projection', d.hologram, (checked) => {
        d.hologram = checked;
        renderAll();
        notifyChange();
      }),
    );
    sec.append(holoRow);

    if (d.hologram) {
      const projGrid = el('div', 'dpb-grid4');
      projGrid.append(
        makeLabeledField(
          'Height (ft)',
          makeNumberInput(d.projection.height_ft, { min: 0.1, max: 50, step: 0.1 }, (v) => {
            d.projection.height_ft = v;
            notifyChange();
          }),
        ),
        makeLabeledField(
          'Spin (deg/s)',
          makeNumberInput(d.projection.spin_dps, { min: -360, max: 360, step: 5 }, (v) => {
            d.projection.spin_dps = v;
            notifyChange();
          }),
        ),
        makeLabeledField(
          'Opacity',
          makeNumberInput(d.projection.opacity, { min: 0.05, max: 1, step: 0.05 }, (v) => {
            d.projection.opacity = v;
            notifyChange();
          }),
        ),
        makeLabeledField(
          'Tilt (deg)',
          makeNumberInput(d.projection.tilt_deg, { min: -89, max: 89, step: 1 }, (v) => {
            d.projection.tilt_deg = v;
            notifyChange();
          }),
        ),
      );
      sec.append(projGrid);
    }

    return sec;
  }

  function renderPaletteEditor(p: DisplayPackPaletteDraft): HTMLElement {
    const grid = el('div', 'dpb-grid2');
    for (const key of DISPLAY_COLOR_REFS) {
      grid.append(
        makeLabeledField(
          key,
          makeHex6Control(p[key], (hex6) => {
            p[key] = hex6;
            notifyChange();
          }),
        ),
      );
    }
    return grid;
  }

  function renderLooksSection(): HTMLElement {
    const d = activeDisplay();
    const sec = el('div', 'dpb-section');
    const head = el('div', 'dpb-section-head');
    head.append(el('span', '', `Palette Looks (${d.looks.length}/${MAX_DISPLAY_LOOKS})`));

    const addBtn = el('button', 'dpb-btn dpb-btn-accent', '+ Add Look');
    addBtn.type = 'button';
    addBtn.disabled = d.looks.length >= MAX_DISPLAY_LOOKS;
    addBtn.addEventListener('click', () => {
      let nextId = d.looks.length;
      while (d.looks.some((l) => l.id === nextId)) nextId++;
      d.looks.push(createDefaultLook(nextId, `Look ${nextId + 1}`));
      selectedLookIdx = d.looks.length - 1;
      sim.lookIndex = selectedLookIdx;
      renderAll();
      notifyChange();
    });
    head.append(addBtn);
    sec.append(head);

    const list = el('div', 'dpb-row');
    d.looks.forEach((l, idx) => {
      const btn = el('button', `dpb-btn${idx === selectedLookIdx ? ' dpb-btn-accent' : ''}`, `${l.id}: ${l.name}`);
      btn.type = 'button';
      btn.addEventListener('click', () => {
        selectedLookIdx = idx;
        sim.lookIndex = idx;
        renderAll();
        drawPreview();
      });
      list.append(btn);
    });
    sec.append(list);

    const look = activeLook(d);
    const metaGrid = el('div', 'dpb-grid2');
    metaGrid.append(
      makeLabeledField(
        'Look ID (0..99)',
        makeNumberInput(look.id, { min: 0, max: 99, step: 1 }, (v) => {
          look.id = Math.round(v);
          notifyChange();
        }),
      ),
      makeLabeledField(
        'Look Name',
        makeTextInput(look.name, (v) => {
          look.name = v;
          notifyChange();
        }),
      ),
    );
    sec.append(metaGrid, renderPaletteEditor(look));

    const hcRow = el('div', 'dpb-row');
    hcRow.append(
      makeCheckbox('High-contrast variant (h)', Boolean(look.h), (enabled) => {
        look.h = enabled ? createDefaultHighContrastPalette() : undefined;
        renderAll();
        notifyChange();
      }),
    );
    if (d.looks.length > 1) {
      const del = el('button', 'dpb-btn dpb-btn-danger', 'Delete Look');
      del.type = 'button';
      del.addEventListener('click', () => {
        d.looks.splice(selectedLookIdx, 1);
        selectedLookIdx = Math.max(0, Math.min(selectedLookIdx, d.looks.length - 1));
        sim.lookIndex = selectedLookIdx;
        renderAll();
        notifyChange();
      });
      hcRow.append(del);
    }
    sec.append(hcRow);

    if (look.h) {
      sec.append(el('div', 'dpb-meta-note', 'High-contrast palette (h):'), renderPaletteEditor(look.h));
    }
    return sec;
  }

  function renderWidgetSpecificEditor(w: DisplayPackWidgetDraft): HTMLElement {
    const wrap = el('div', 'dpb-col');

    switch (w.type) {
      case 'rect': {
        const grid = el('div', 'dpb-grid2');
        grid.append(
          makeLabeledField(
            'Fill',
            makeColorRefControl(w.fill, THEME_HEX.bg, (v) => {
              w.fill = v;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Border',
            makeColorRefControl(w.border, THEME_HEX.accent, (v) => {
              w.border = v;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Corner Radius (0..0.5)',
            makeNumberInput(w.radius ?? 0, { min: 0, max: 0.5, step: 0.01 }, (v) => {
              w.radius = v;
              notifyChange();
            }),
          ),
        );
        wrap.append(grid);
        break;
      }
      case 'label': {
        const textInput = makeTextInput(w.text, (v) => {
          w.text = v;
          notifyChange();
        });
        wrap.append(makeLabeledField('Label Text (1..120 chars)', textInput));

        const tokenBar = el('div', 'dpb-token-bar');
        for (const token of DISPLAY_TELEMETRY_PLACEHOLDERS) {
          const btn = el('button', 'dpb-token-btn', token);
          btn.type = 'button';
          btn.title = `Insert ${token}`;
          btn.addEventListener('click', () => {
            const start = textInput.selectionStart ?? textInput.value.length;
            const end = textInput.selectionEnd ?? textInput.value.length;
            const next = `${textInput.value.slice(0, start)}${token}${textInput.value.slice(end)}`;
            textInput.value = next;
            w.text = next;
            notifyChange();
          });
          tokenBar.append(btn);
        }
        wrap.append(tokenBar);

        const grid = el('div', 'dpb-grid2');
        grid.append(
          makeLabeledField(
            'Color',
            makeColorRefControl(w.color, THEME_HEX.text, (v) => {
              w.color = v;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Size (0.01..1)',
            makeNumberInput(w.size ?? 0.08, { min: 0.01, max: 1, step: 0.01 }, (v) => {
              w.size = v;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Align',
            makeSelect(
              [
                { value: 'left', label: 'Left' },
                { value: 'center', label: 'Center' },
                { value: 'right', label: 'Right' },
              ],
              w.align ?? 'left',
              (v) => {
                w.align = v;
                notifyChange();
              },
            ),
          ),
        );
        wrap.append(
          grid,
          makeCheckbox('Bold', Boolean(w.bold), (checked) => {
            w.bold = checked;
            notifyChange();
          }),
        );
        break;
      }
      case 'bar': {
        const grid = el('div', 'dpb-grid2');
        grid.append(
          makeLabeledField(
            'Metric',
            makeSelect(
              DISPLAY_BAR_METRICS.map((m) => ({ value: m, label: m })),
              w.metric,
              (v) => {
                w.metric = v;
                notifyChange();
              },
            ),
          ),
          makeLabeledField(
            'Label',
            makeTextInput(w.label ?? '', (v) => {
              w.label = v || undefined;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Orientation',
            makeSelect(
              [
                { value: 'horizontal', label: 'Horizontal' },
                { value: 'vertical', label: 'Vertical' },
              ],
              w.orientation ?? 'horizontal',
              (v) => {
                w.orientation = v;
                notifyChange();
              },
            ),
          ),
          makeLabeledField(
            'Color',
            makeColorRefControl(w.color, THEME_HEX.primary, (v) => {
              w.color = v;
              notifyChange();
            }),
          ),
        );
        wrap.append(grid);
        break;
      }
      case 'alert_banner': {
        const grid = el('div', 'dpb-grid2');
        grid.append(
          makeLabeledField(
            'Green Text',
            makeTextInput(w.text_green ?? 'GREEN ALERT', (v) => {
              w.text_green = v || undefined;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Yellow Text',
            makeTextInput(w.text_yellow ?? 'YELLOW ALERT', (v) => {
              w.text_yellow = v || undefined;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Red Text',
            makeTextInput(w.text_red ?? 'RED ALERT', (v) => {
              w.text_red = v || undefined;
              notifyChange();
            }),
          ),
        );
        wrap.append(grid);
        break;
      }
      case 'system_list': {
        const grid = el('div', 'dpb-grid2');
        grid.append(
          makeLabeledField(
            'Max Rows (1..16)',
            makeNumberInput(w.max_rows ?? 6, { min: 1, max: 16, step: 1 }, (v) => {
              w.max_rows = Math.round(v);
              notifyChange();
            }),
          ),
        );
        wrap.append(
          grid,
          makeCheckbox('Compact', Boolean(w.compact), (checked) => {
            w.compact = checked;
            notifyChange();
          }),
        );
        break;
      }
      case 'shield_ring': {
        const grid = el('div', 'dpb-grid2');
        grid.append(
          makeLabeledField(
            'Color',
            makeColorRefControl(w.color, THEME_HEX.primary, (v) => {
              w.color = v;
              notifyChange();
            }),
          ),
        );
        wrap.append(
          grid,
          makeCheckbox('Show quadrant labels (F/B/L/R/T/D)', Boolean(w.show_labels), (checked) => {
            w.show_labels = checked;
            notifyChange();
          }),
        );
        break;
      }
      case 'image': {
        const fileNames = [...draft.assets.keys()];
        const fileInput = makeTextInput(w.file, (v) => {
          w.file = v.trim();
          notifyChange();
        }, 'badge.png');
        wrap.append(
          makeLabeledField('PNG Asset Filename', fileInput),
          makeLabeledField(
            'Opacity (0..1)',
            makeNumberInput(w.opacity ?? 1, { min: 0, max: 1, step: 0.05 }, (v) => {
              w.opacity = v;
              notifyChange();
            }),
          ),
          makeLabeledField(
            'Fit Mode',
            makeSelect(
              [
                { value: 'contain', label: 'Contain' },
                { value: 'cover', label: 'Cover' },
                { value: 'stretch', label: 'Stretch' },
              ],
              w.fit ?? 'contain',
              (v) => {
                w.fit = v;
                notifyChange();
              },
            ),
          ),
        );

        const pickerRow = el('div', 'dpb-row');
        const upload = el('input');
        upload.type = 'file';
        upload.accept = '.png,image/png';
        upload.addEventListener('change', async () => {
          const file = upload.files?.[0];
          if (!file) return;
          const bytes = new Uint8Array(await file.arrayBuffer());
          const safeName = file.name.replace(/[^A-Za-z0-9_.-]/g, '_');
          const finalName = safeName.toLowerCase().endsWith('.png') ? safeName : `${safeName}.png`;
          draft.assets.set(finalName, bytes);
          w.file = finalName;
          rebuildImageCache();
          renderAll();
          notifyChange();
        });
        pickerRow.append(el('span', 'dpb-meta-note', 'Import .png:'), upload);
        wrap.append(pickerRow);

        if (fileNames.length > 0) {
          const chips = el('div', 'dpb-row');
          for (const fname of fileNames) {
            const chip = el('button', 'dpb-btn', fname);
            chip.type = 'button';
            chip.addEventListener('click', () => {
              w.file = fname;
              renderAll();
              notifyChange();
            });
            chips.append(chip);
          }
          wrap.append(chips);
        }
        break;
      }
    }
    return wrap;
  }

  function renderWidgetsSection(): HTMLElement {
    const d = activeDisplay();
    const sec = el('div', 'dpb-section');
    const head = el('div', 'dpb-section-head');
    head.append(el('span', '', `Widgets (${d.widgets.length}/${MAX_DISPLAY_WIDGETS})`));

    const addSelect = makeSelect(
      DISPLAY_WIDGET_TYPES.map((t) => ({ value: t, label: t })),
      'label',
      () => undefined,
    );
    const addBtn = el('button', 'dpb-btn dpb-btn-accent', '+ Add');
    addBtn.type = 'button';
    addBtn.disabled = d.widgets.length >= MAX_DISPLAY_WIDGETS;
    addBtn.addEventListener('click', () => {
      const type = addSelect.value as DisplayWidgetType;
      d.widgets.push(createDefaultWidget(type));
      selectedWidgetIdx = d.widgets.length - 1;
      renderAll();
      notifyChange();
    });
    const addWrap = el('div', 'dpb-row');
    addWrap.append(addSelect, addBtn);
    head.append(addWrap);
    sec.append(head);

    const list = el('div', 'dpb-list');
    d.widgets.forEach((w, idx) => {
      const item = el('div', `dpb-item${idx === selectedWidgetIdx ? ' active' : ''}`);
      item.addEventListener('click', () => {
        selectedWidgetIdx = idx;
        renderAll();
      });
      const summary =
        w.type === 'label'
          ? `label: ${w.text.slice(0, 22)}`
          : w.type === 'bar'
            ? `bar: ${w.metric}`
            : w.type === 'image'
              ? `image: ${w.file}`
              : w.type;
      item.append(el('span', '', `${idx + 1}. ${summary}`));

      const ops = el('div', 'dpb-row');
      const up = el('button', 'dpb-btn', 'Up');
      up.type = 'button';
      up.disabled = idx === 0;
      up.addEventListener('click', (e) => {
        e.stopPropagation();
        const prev = d.widgets[idx - 1]!;
        d.widgets[idx - 1] = w;
        d.widgets[idx] = prev;
        selectedWidgetIdx = idx - 1;
        renderAll();
        notifyChange();
      });
      const del = el('button', 'dpb-btn dpb-btn-danger', 'X');
      del.type = 'button';
      del.addEventListener('click', (e) => {
        e.stopPropagation();
        d.widgets.splice(idx, 1);
        selectedWidgetIdx = Math.max(0, Math.min(selectedWidgetIdx, d.widgets.length - 1));
        renderAll();
        notifyChange();
      });
      ops.append(up, del);
      item.append(ops);
      list.append(item);
    });
    sec.append(list);

    const w = activeWidget(d);
    if (w) {
      const rectGrid = el('div', 'dpb-grid4');
      rectGrid.append(
        makeLabeledField(
          'x',
          makeNumberInput(w.x, { min: 0, max: 1, step: 0.01 }, (v) => {
            w.x = v;
            notifyChange();
          }),
        ),
        makeLabeledField(
          'y',
          makeNumberInput(w.y, { min: 0, max: 1, step: 0.01 }, (v) => {
            w.y = v;
            notifyChange();
          }),
        ),
        makeLabeledField(
          'w',
          makeNumberInput(w.w, { min: 0, max: 1, step: 0.01 }, (v) => {
            w.w = v;
            notifyChange();
          }),
        ),
        makeLabeledField(
          'h',
          makeNumberInput(w.h, { min: 0, max: 1, step: 0.01 }, (v) => {
            w.h = v;
            notifyChange();
          }),
        ),
      );
      sec.append(rectGrid, renderWidgetSpecificEditor(w));
    }

    return sec;
  }

  function renderPreviewSection(): HTMLElement {
    const d = activeDisplay();
    const sec = el('div', 'dpb-section');
    const head = el('div', 'dpb-section-head');
    head.append(el('span', '', 'Live Telemetry Preview'));
    sec.append(head);

    const canvasWrap = el('div', 'dpb-canvas-wrap');
    canvasWrap.append(previewCanvas);
    sec.append(canvasWrap);

    const controls = el('div', 'dpb-grid2');
    controls.append(
      makeLabeledField(
        'Alert Level',
        makeSelect(
          [
            { value: '0', label: 'Green' },
            { value: '1', label: 'Yellow' },
            { value: '2', label: 'Red' },
          ],
          String(sim.alert),
          (v) => {
            sim.alert = Number(v);
            drawPreview();
          },
        ),
      ),
      makeLabeledField(
        'FTL State',
        makeSelect(
          [
            { value: '0', label: 'OFF' },
            { value: '1', label: 'CHARGING' },
            { value: '2', label: 'READY' },
            { value: '3', label: 'ENGAGED' },
            { value: '4', label: 'COOLING' },
          ],
          String(sim.ftlState),
          (v) => {
            sim.ftlState = Number(v);
            drawPreview();
          },
        ),
      ),
    );

    const hullSlider = el('input');
    hullSlider.type = 'range';
    hullSlider.min = '0';
    hullSlider.max = '100';
    hullSlider.value = String(sim.hullPct);
    const hullLabel = el('span', '', `Hull: ${sim.hullPct}%`);
    hullSlider.addEventListener('input', () => {
      sim.hullPct = Number(hullSlider.value);
      hullLabel.textContent = `Hull: ${sim.hullPct}%`;
      drawPreview();
    });

    const shieldSlider = el('input');
    shieldSlider.type = 'range';
    shieldSlider.min = '0';
    shieldSlider.max = '100';
    shieldSlider.value = String(sim.shieldPct);
    const shieldLabel = el('span', '', `Shields: ${sim.shieldPct}%`);
    shieldSlider.addEventListener('input', () => {
      sim.shieldPct = Number(shieldSlider.value);
      shieldLabel.textContent = `Shields: ${sim.shieldPct}%`;
      drawPreview();
    });

    const hullWrap = el('label', 'dpb-field');
    hullWrap.append(hullLabel, hullSlider);
    const shieldWrap = el('label', 'dpb-field');
    shieldWrap.append(shieldLabel, shieldSlider);
    controls.append(hullWrap, shieldWrap);

    if (d.looks.length > 0) {
      controls.append(
        makeLabeledField(
          'Preview Look',
          makeSelect(
            d.looks.map((l, idx) => ({ value: String(idx), label: `${l.id}: ${l.name}` })),
            String(Math.min(sim.lookIndex, d.looks.length - 1)),
            (v) => {
              sim.lookIndex = Number(v);
              drawPreview();
            },
          ),
        ),
      );
    }

    sec.append(
      controls,
      makeCheckbox('High Contrast (use look.h)', sim.highContrast, (checked) => {
        sim.highContrast = checked;
        drawPreview();
      }),
      validationHost,
    );
    return sec;
  }

  function renderAll(): void {
    leftCol.replaceChildren(renderDisplaysSection(), renderLooksSection());
    rightCol.replaceChildren(renderPreviewSection(), renderWidgetsSection());
    renderValidation();
    drawPreview();
  }

  renderAll();

  return {
    element: frame.element,
    dispose: () => {
      disposed = true;
      revokeImageCache();
      frame.dispose();
    },
  };
}
