// SPDX-License-Identifier: MIT
// Pure Canvas 2D declarative renderer for data-only Display Packs (`displays.json`),
// matching api/displays.schema.json, shared/mods/protocol.ts, and the hook's display_packs.cpp.
import type { PreviewModShip } from '@drydock-soh/core-rs';
import {
  DISPLAY_BAR_METRICS,
  DISPLAY_COLOR_REF_NAMES,
  DISPLAY_IMAGE_FITS,
  DISPLAY_WIDGET_TYPES,
  type DisplayBarMetric,
  type DisplayDef,
  type DisplayImageFit,
  type DisplayLookDef,
  type DisplayPackDef,
  type DisplayPaletteColors,
  type DisplayProjectionDef,
  type DisplayWidgetDef,
  type DisplayWidgetType,
  type SystemMarkerKey,
} from '../../shared/mods/protocol';
import { css, VIEW_COLOURS } from '../theme';

const DEFAULT_PRIMARY = css(VIEW_COLOURS.game.walked);
const DEFAULT_ACCENT = css(VIEW_COLOURS.doorHelper);
const DEFAULT_WARN = css(VIEW_COLOURS.warning);
const DEFAULT_CRIT = css(VIEW_COLOURS.marker);
const DEFAULT_BG = css(VIEW_COLOURS.uvDim);
const DEFAULT_TEXT = css(VIEW_COLOURS.sheet.text);

const OSM_HAS_ALERT = 1;
const OSM_HAS_ON = 2;
const OSM_HAS_STRUCTURE = 4;
const OSM_HAS_WORST_SYSTEM = 8;
const OSM_HAS_FUEL = 16;
const OSM_HAS_CAPACITOR = 32;
const OSM_HAS_SHIELDS = 64;
const OSM_HAS_FTL = 16384;

const OSM_POWER_PLANT = 1;

const OSM_SYSTEM_NAME_BY_KIND: Readonly<Record<number, { readonly key: SystemMarkerKey; readonly label: string }>> = {
  1: { key: 'hold', label: 'Console' },
  2: { key: 'fuel', label: 'Fuel' },
  3: { key: 'maneuver', label: 'Maneuver' },
  4: { key: 'hold', label: 'Cargo Hold' },
  5: { key: 'hold', label: 'Hull' },
  7: { key: 'life_support', label: 'Life Support' },
  8: { key: 'power', label: 'Power Plant' },
  9: { key: 'sensors', label: 'Sensors' },
  10: { key: 'shields', label: 'Shields' },
  15: { key: 'ftl', label: 'FTL Drive' },
  16: { key: 'capacitor', label: 'Capacitor' },
};

const SYSTEM_LABELS: Readonly<Record<SystemMarkerKey, string>> = {
  power: 'Power',
  shields: 'Shields',
  capacitor: 'Capacitor',
  maneuver: 'Maneuver',
  sensors: 'Sensors',
  life_support: 'Life Support',
  fuel: 'Fuel',
  hold: 'Hold',
  ftl: 'FTL',
};

const HEX6_RE = /^[0-9a-fA-F]{6}$/;
const DISPLAY_KIND_RE = /^[a-z][a-z0-9_]{0,31}$/;
const DISPLAY_PNG_FILE_RE = /^[A-Za-z0-9_][A-Za-z0-9_.-]{0,99}\.png$/;
const WIDGET_TYPE_SET = new Set<string>(DISPLAY_WIDGET_TYPES);
const COLOR_REF_SET = new Set<string>(DISPLAY_COLOR_REF_NAMES);
const BAR_METRIC_SET = new Set<string>(DISPLAY_BAR_METRICS);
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

export interface DisplaySystemStatus {
  readonly key?: SystemMarkerKey;
  readonly kind?: number;
  readonly name?: string;
  readonly left: number;
  readonly placed?: boolean;
  readonly on?: boolean;
}

export interface DisplayTelemetryState {
  readonly has?: number;
  readonly structure?: number;
  readonly worstSystem?: number;
  readonly shields?: readonly number[];
  readonly alert?: number;
  readonly ftlState?: number;
  readonly ftlCharge?: number;
  readonly power?: number;
  readonly powerOn?: boolean;
  readonly fuel?: number;
  readonly capacitor?: number;
  readonly name?: string;
  readonly systems?: readonly DisplaySystemStatus[];
}

export type ResolvedDisplayPalette = DisplayPaletteColors;

export interface DisplayProjectionInfo {
  readonly isHologram: boolean;
  readonly heightFt: number;
  readonly opacity: number;
  readonly spinDegS: number;
  readonly tiltDeg: number;
}

/** Converts a PreviewModShip snapshot into DisplayTelemetryState. */
export function telemetryFromPreviewShip(ship: PreviewModShip): DisplayTelemetryState {
  const hasPower = (ship.has & OSM_HAS_ON) !== 0;
  const powerOn = hasPower ? (ship.on & OSM_POWER_PLANT) !== 0 : undefined;
  return {
    has: ship.has,
    structure: ship.structure,
    worstSystem: ship.worstSystem,
    shields: ship.shields,
    alert: ship.alert,
    ftlState: ship.ftlState,
    ftlCharge: ship.ftlCharge,
    powerOn,
    fuel: ship.fuel,
    capacitor: ship.capacitor,
    name: ship.name,
    systems: ship.systems.map((s) => {
      const meta = OSM_SYSTEM_NAME_BY_KIND[s.kind];
      return {
        key: meta?.key,
        kind: s.kind,
        name: meta?.label ?? `SYS ${s.kind}`,
        left: s.left,
        placed: s.at !== null,
      };
    }),
  };
}

function clamp01(v: number): number {
  if (!Number.isFinite(v)) return 0;
  return Math.max(0, Math.min(1, v));
}

function formatPct(value: number | undefined): string {
  if (value === undefined || !Number.isFinite(value)) return '--';
  return `${Math.round(clamp01(value) * 100)}%`;
}

function hasBit(state: DisplayTelemetryState, bit: number): boolean {
  return state.has === undefined || (state.has & bit) !== 0;
}

function averageShield(state: DisplayTelemetryState): number | undefined {
  if (!hasBit(state, OSM_HAS_SHIELDS) || !state.shields || state.shields.length === 0) return undefined;
  let sum = 0;
  let count = 0;
  for (let i = 0; i < Math.min(6, state.shields.length); i++) {
    const v = state.shields[i];
    if (v !== undefined && Number.isFinite(v)) {
      sum += clamp01(v);
      count++;
    }
  }
  return count > 0 ? sum / count : undefined;
}

function alertTextOf(state: DisplayTelemetryState): string {
  if (!hasBit(state, OSM_HAS_ALERT) || state.alert === undefined) return 'UNKNOWN';
  if (state.alert >= 2) return 'RED';
  if (state.alert === 1) return 'YELLOW';
  return 'GREEN';
}

function ftlTextOf(state: DisplayTelemetryState): string {
  if (!hasBit(state, OSM_HAS_FTL) || state.ftlState === undefined) return 'OFF';
  switch (state.ftlState) {
    case 1:
      return state.ftlCharge !== undefined && Number.isFinite(state.ftlCharge)
        ? `CHARGING ${Math.round(clamp01(state.ftlCharge) * 100)}%`
        : 'CHARGING';
    case 2:
      return 'READY';
    case 3:
      return 'ENGAGED';
    case 4:
      return 'COOLING';
    default:
      return 'OFF';
  }
}

function powerValueOf(state: DisplayTelemetryState): number | undefined {
  if (state.power !== undefined && Number.isFinite(state.power)) return clamp01(state.power);
  if (state.powerOn !== undefined) return state.powerOn ? 1 : 0;
  return undefined;
}

function powerTextOf(state: DisplayTelemetryState): string {
  if (state.power !== undefined && Number.isFinite(state.power)) return formatPct(state.power);
  if (state.powerOn !== undefined) return state.powerOn ? 'ONLINE' : 'OFFLINE';
  return '--';
}

/**
 * Replaces the 7 canonical Display Pack telemetry placeholders:
 * `{hull_pct}`, `{shield_pct}`, `{alert}`, `{ftl}`, `{power}`, `{fuel}`, `{capacitor}`.
 */
export function formatDisplayTelemetry(template: string, state: DisplayTelemetryState): string {
  if (!template.includes('{')) return template;
  const hull = hasBit(state, OSM_HAS_STRUCTURE) ? formatPct(state.structure) : '--';
  const shield = formatPct(averageShield(state));
  const alert = alertTextOf(state);
  const ftl = ftlTextOf(state);
  const power = powerTextOf(state);
  const fuel = hasBit(state, OSM_HAS_FUEL) ? formatPct(state.fuel) : '--';
  const capacitor = hasBit(state, OSM_HAS_CAPACITOR) ? formatPct(state.capacitor) : '--';
  return template
    .replaceAll('{hull_pct}', hull)
    .replaceAll('{shield_pct}', shield)
    .replaceAll('{alert}', alert)
    .replaceAll('{ftl}', ftl)
    .replaceAll('{power}', power)
    .replaceAll('{fuel}', fuel)
    .replaceAll('{capacitor}', capacitor);
}

/** Resolves hologram projection metadata with safe defaults. */
export function getDisplayProjection(def: DisplayDef): DisplayProjectionInfo {
  const proj = def.projection;
  const heightFt = proj?.height_ft !== undefined && Number.isFinite(proj.height_ft) ? Math.max(0.1, Math.min(50, proj.height_ft)) : 2.5;
  const opacity = proj?.opacity !== undefined && Number.isFinite(proj.opacity) ? Math.max(0.05, Math.min(1, proj.opacity)) : 0.85;
  const spinDegS = proj?.spin_dps !== undefined && Number.isFinite(proj.spin_dps) ? Math.max(-360, Math.min(360, proj.spin_dps)) : 0;
  const tiltDeg = proj?.tilt_deg !== undefined && Number.isFinite(proj.tilt_deg) ? Math.max(-89, Math.min(89, proj.tilt_deg)) : 0;
  return { isHologram: def.hologram, heightFt, opacity, spinDegS, tiltDeg };
}

function normalizeHexColor(raw: string | undefined): string | null {
  if (!raw) return null;
  return HEX6_RE.test(raw) ? `#${raw}` : null;
}

/** Selects the active palette from `def.looks[lookIndex]`, switching to `.h` when `highContrast` is true. */
export function resolveDisplayPalette(def: DisplayDef, lookIndex: number, highContrast: boolean): ResolvedDisplayPalette {
  const fallback: DisplayPaletteColors = {
    bg: def.background || DEFAULT_BG.slice(1),
    primary: DEFAULT_PRIMARY.slice(1),
    accent: DEFAULT_ACCENT.slice(1),
    warn: DEFAULT_WARN.slice(1),
    crit: DEFAULT_CRIT.slice(1),
    text: DEFAULT_TEXT.slice(1),
  };
  const look: DisplayLookDef | undefined =
    def.looks.length > 0 ? def.looks[Math.max(0, Math.min(def.looks.length - 1, Math.floor(lookIndex)))] : undefined;
  const chosen: DisplayPaletteColors = highContrast && look?.h ? look.h : look ?? fallback;
  return {
    bg: chosen.bg,
    primary: chosen.primary,
    accent: chosen.accent,
    warn: chosen.warn,
    crit: chosen.crit,
    text: chosen.text,
  };
}

function resolveColor(ref: string | undefined, palette: ResolvedDisplayPalette, fallbackHex: string): string {
  if (!ref) return normalizeHexColor(fallbackHex) ?? DEFAULT_PRIMARY;
  switch (ref) {
    case 'bg':
      return normalizeHexColor(palette.bg) ?? DEFAULT_BG;
    case 'primary':
      return normalizeHexColor(palette.primary) ?? DEFAULT_PRIMARY;
    case 'accent':
      return normalizeHexColor(palette.accent) ?? DEFAULT_ACCENT;
    case 'warn':
      return normalizeHexColor(palette.warn) ?? DEFAULT_WARN;
    case 'crit':
      return normalizeHexColor(palette.crit) ?? DEFAULT_CRIT;
    case 'text':
      return normalizeHexColor(palette.text) ?? DEFAULT_TEXT;
    default:
      return normalizeHexColor(ref) ?? normalizeHexColor(fallbackHex) ?? DEFAULT_PRIMARY;
  }
}

function metricValueOf(metric: string, state: DisplayTelemetryState): number {
  switch (metric) {
    case 'hull':
      return hasBit(state, OSM_HAS_STRUCTURE) && state.structure !== undefined ? clamp01(state.structure) : 0;
    case 'shield':
      return averageShield(state) ?? 0;
    case 'fuel':
      return hasBit(state, OSM_HAS_FUEL) && state.fuel !== undefined ? clamp01(state.fuel) : 0;
    case 'capacitor':
      return hasBit(state, OSM_HAS_CAPACITOR) && state.capacitor !== undefined ? clamp01(state.capacitor) : 0;
    case 'power':
      return powerValueOf(state) ?? 0;
    case 'ftl':
      return hasBit(state, OSM_HAS_FTL) && state.ftlCharge !== undefined ? clamp01(state.ftlCharge) : 0;
    case 'worst_system':
      return hasBit(state, OSM_HAS_WORST_SYSTEM) && state.worstSystem !== undefined ? clamp01(state.worstSystem) : 0;
    default:
      return 0;
  }
}

function drawRoundedRectPath(
  ctx: CanvasRenderingContext2D,
  x: number,
  y: number,
  w: number,
  h: number,
  radius: number,
): void {
  const r = Math.max(0, Math.min(radius, Math.abs(w) / 2, Math.abs(h) / 2));
  ctx.beginPath();
  if (r <= 0 || typeof ctx.moveTo !== 'function' || typeof ctx.quadraticCurveTo !== 'function') {
    ctx.rect(x, y, w, h);
    return;
  }
  ctx.moveTo(x + r, y);
  ctx.lineTo(x + w - r, y);
  ctx.quadraticCurveTo(x + w, y, x + w, y + r);
  ctx.lineTo(x + w, y + h - r);
  ctx.quadraticCurveTo(x + w, y + h, x + w - r, y + h);
  ctx.lineTo(x + r, y + h);
  ctx.quadraticCurveTo(x, y + h, x, y + h - r);
  ctx.lineTo(x, y + r);
  ctx.quadraticCurveTo(x, y, x + r, y);
  ctx.closePath();
}

function metricColor(value: number, explicit: string | undefined, palette: ResolvedDisplayPalette): string {
  if (explicit) return resolveColor(explicit, palette, palette.primary);
  if (value <= 0.2) return resolveColor('crit', palette, palette.crit);
  if (value <= 0.5) return resolveColor('warn', palette, palette.warn);
  return resolveColor('primary', palette, palette.primary);
}

function renderWidget(
  widget: DisplayWidgetDef,
  palette: ResolvedDisplayPalette,
  state: DisplayTelemetryState,
  ctx: CanvasRenderingContext2D,
  cw: number,
  ch: number,
  images?: ReadonlyMap<string, CanvasImageSource>,
): void {
  const x = widget.x * cw;
  const y = widget.y * ch;
  const w = widget.w * cw;
  const h = widget.h * ch;
  if (w <= 0 || h <= 0) return;

  ctx.save();

  switch (widget.type) {
    case 'rect': {
      const rad = widget.radius !== undefined ? widget.radius * Math.min(w, h) : 0;
      drawRoundedRectPath(ctx, x, y, w, h, rad);
      if (widget.fill !== undefined) {
        ctx.fillStyle = resolveColor(widget.fill, palette, palette.bg);
        ctx.fill();
      }
      if (widget.border !== undefined) {
        ctx.strokeStyle = resolveColor(widget.border, palette, palette.accent);
        ctx.lineWidth = Math.max(1, Math.min(cw, ch) * 0.01);
        ctx.stroke();
      }
      break;
    }
    case 'label': {
      const fontPx = Math.max(8, widget.size !== undefined ? widget.size * ch : Math.max(10, h * 0.72));
      const text = formatDisplayTelemetry(widget.text, state);
      ctx.fillStyle = resolveColor(widget.color, palette, palette.text);
      ctx.font = `${widget.bold ? 'bold ' : ''}${Math.round(fontPx)}px Arial, sans-serif`;
      ctx.textBaseline = 'middle';
      const align = widget.align ?? 'left';
      ctx.textAlign = align;
      const tx = align === 'center' ? x + w / 2 : align === 'right' ? x + w : x;
      ctx.fillText(text, tx, y + h / 2, w);
      break;
    }
    case 'bar': {
      const frac = clamp01(metricValueOf(widget.metric, state));
      const track = resolveColor('bg', palette, palette.bg);
      const fill = metricColor(frac, widget.color, palette);
      const border = resolveColor('accent', palette, palette.accent);

      ctx.fillStyle = track;
      ctx.fillRect(x, y, w, h);

      ctx.fillStyle = fill;
      if (widget.orientation === 'vertical') {
        const fh = h * frac;
        ctx.fillRect(x, y + (h - fh), w, fh);
      } else {
        ctx.fillRect(x, y, w * frac, h);
      }

      ctx.strokeStyle = border;
      ctx.lineWidth = 1;
      ctx.strokeRect(x, y, w, h);

      if (widget.label) {
        const fontPx = Math.max(8, Math.min(h * 0.65, 18));
        ctx.fillStyle = resolveColor('text', palette, palette.text);
        ctx.font = `bold ${Math.round(fontPx)}px Arial, sans-serif`;
        ctx.textAlign = 'left';
        ctx.textBaseline = 'middle';
        ctx.fillText(formatDisplayTelemetry(widget.label, state), x + 4, y + h / 2, Math.max(1, w - 8));
      }
      break;
    }
    case 'alert_banner': {
      const alert = state.alert ?? 0;
      const bg =
        alert >= 2
          ? resolveColor('crit', palette, palette.crit)
          : alert === 1
            ? resolveColor('warn', palette, palette.warn)
            : resolveColor('primary', palette, palette.primary);
      ctx.fillStyle = bg;
      ctx.fillRect(x, y, w, h);
      const text =
        alert >= 2
          ? widget.text_red ?? 'RED ALERT'
          : alert === 1
            ? widget.text_yellow ?? 'YELLOW ALERT'
            : widget.text_green ?? 'GREEN ALERT';
      const fontPx = Math.max(9, Math.min(h * 0.62, 24));
      ctx.fillStyle = resolveColor('bg', palette, palette.bg);
      ctx.font = `bold ${Math.round(fontPx)}px Arial, sans-serif`;
      ctx.textAlign = 'center';
      ctx.textBaseline = 'middle';
      ctx.fillText(text, x + w / 2, y + h / 2, w);
      break;
    }
    case 'system_list': {
      const source = state.systems ?? [];
      const rows = source.slice(0, widget.max_rows ?? 8);
      const rowCount = Math.max(1, rows.length);
      const rowH = h / rowCount;
      const fontPx = Math.max(8, Math.min(rowH * 0.62, 16));
      ctx.font = `${Math.round(fontPx)}px Arial, sans-serif`;
      ctx.textBaseline = 'middle';

      for (let i = 0; i < rows.length; i++) {
        const row = rows[i]!;
        const ry = y + i * rowH;
        const pct = clamp01(row.left);
        const label = row.name ?? (row.key ? SYSTEM_LABELS[row.key] : `SYS ${i + 1}`);
        const nameW = w * (widget.compact ? 0.48 : 0.36);
        const pctW = widget.compact ? 0 : w * 0.18;
        const barX = x + nameW + 2;
        const barW = Math.max(0, w - nameW - pctW - 4);
        const barH = Math.max(4, rowH * 0.5);
        const barY = ry + (rowH - barH) / 2;

        ctx.fillStyle = resolveColor('text', palette, palette.text);
        ctx.textAlign = 'left';
        ctx.fillText(label, x + 2, ry + rowH / 2, nameW);

        ctx.fillStyle = resolveColor('bg', palette, palette.bg);
        ctx.fillRect(barX, barY, barW, barH);
        const fillCol = metricColor(pct, undefined, palette);
        ctx.fillStyle = fillCol;
        ctx.fillRect(barX, barY, barW * pct, barH);

        if (!widget.compact) {
          ctx.fillStyle = fillCol;
          ctx.textAlign = 'right';
          ctx.fillText(`${Math.round(pct * 100)}%`, x + w - 2, ry + rowH / 2, pctW);
        }
      }
      break;
    }
    case 'shield_ring': {
      const cx = x + w / 2;
      const cy = y + h / 2;
      const rOuter = Math.max(4, Math.min(w, h) * 0.44);
      const sw = Math.max(2, rOuter * 0.14);
      const shields = state.shields ?? [1, 1, 1, 1, 1, 1];
      // Front(0), Back(1), Left(2), Right(3), Top(4), Bottom(5)
      const arcs: readonly { readonly idx: number; readonly a0: number; readonly a1: number; readonly r: number; readonly lbl: string; readonly lx: number; readonly ly: number }[] = [
        { idx: 0, a0: -Math.PI * 0.72, a1: -Math.PI * 0.28, r: rOuter, lbl: 'F', lx: cx, ly: cy - rOuter * 0.65 },
        { idx: 3, a0: -Math.PI * 0.22, a1: Math.PI * 0.22, r: rOuter, lbl: 'R', lx: cx + rOuter * 0.65, ly: cy },
        { idx: 1, a0: Math.PI * 0.28, a1: Math.PI * 0.72, r: rOuter, lbl: 'B', lx: cx, ly: cy + rOuter * 0.65 },
        { idx: 2, a0: Math.PI * 0.78, a1: Math.PI * 1.22, r: rOuter, lbl: 'L', lx: cx - rOuter * 0.65, ly: cy },
        { idx: 4, a0: -Math.PI * 0.9, a1: -Math.PI * 0.1, r: rOuter * 0.42, lbl: 'T', lx: cx, ly: cy - rOuter * 0.18 },
        { idx: 5, a0: Math.PI * 0.1, a1: Math.PI * 0.9, r: rOuter * 0.42, lbl: 'D', lx: cx, ly: cy + rOuter * 0.18 },
      ];
      ctx.lineWidth = sw;
      ctx.lineCap = 'round';
      for (const a of arcs) {
        const val = clamp01(shields[a.idx] ?? 0);
        ctx.strokeStyle = widget.color ? resolveColor(widget.color, palette, palette.primary) : metricColor(val, undefined, palette);
        ctx.beginPath();
        ctx.arc(cx, cy, a.r, a.a0, a.a1);
        ctx.stroke();
        if (widget.show_labels) {
          ctx.fillStyle = resolveColor('text', palette, palette.text);
          ctx.font = `bold ${Math.max(8, Math.round(rOuter * 0.18))}px Arial, sans-serif`;
          ctx.textAlign = 'center';
          ctx.textBaseline = 'middle';
          ctx.fillText(a.lbl, a.lx, a.ly);
        }
      }
      break;
    }
    case 'image': {
      const img = images?.get(widget.file);
      if (!img) break;
      if (widget.opacity !== undefined && Number.isFinite(widget.opacity)) {
        ctx.globalAlpha = clamp01(widget.opacity);
      }
      const iw = (img as { readonly width?: number }).width ?? 0;
      const ih = (img as { readonly height?: number }).height ?? 0;
      const fit = widget.fit ?? 'contain';
      if (fit === 'stretch' || iw <= 0 || ih <= 0) {
        ctx.drawImage(img, x, y, w, h);
      } else {
        const scale = fit === 'cover' ? Math.max(w / iw, h / ih) : Math.min(w / iw, h / ih);
        const dw = iw * scale;
        const dh = ih * scale;
        const dx = x + (w - dw) / 2;
        const dy = y + (h - dh) / 2;
        ctx.save();
        if (fit === 'cover' && typeof ctx.clip === 'function') {
          ctx.beginPath();
          ctx.rect(x, y, w, h);
          ctx.clip();
        }
        ctx.drawImage(img, dx, dy, dw, dh);
        ctx.restore();
      }
      break;
    }
  }

  ctx.restore();
}

/**
 * Renders one declarative Display Pack frame onto a Canvas 2D context.
 * Supports all 7 widget types (`rect`, `label`, `bar`, `alert_banner`, `system_list`, `shield_ring`, `image`)
 * and `looks[]` + high-contrast `h` palette switching.
 */
export function renderDisplayPackToCanvas(
  def: DisplayDef,
  lookIndex: number,
  highContrast: boolean,
  state: DisplayTelemetryState,
  ctx: CanvasRenderingContext2D,
  w: number,
  h: number,
  images?: ReadonlyMap<string, CanvasImageSource>,
): void {
  const cw = Math.max(1, w);
  const ch = Math.max(1, h);
  const palette = resolveDisplayPalette(def, lookIndex, highContrast);

  ctx.clearRect(0, 0, cw, ch);
  ctx.fillStyle = resolveColor(palette.bg, palette, def.background);
  ctx.fillRect(0, 0, cw, ch);

  for (const widget of def.widgets) {
    renderWidget(widget, palette, state, ctx, cw, ch, images);
  }
}

function isObj(x: unknown): x is Record<string, unknown> {
  return typeof x === 'object' && x !== null && !Array.isArray(x);
}

function isFiniteIn(x: unknown, lo: number, hi: number): x is number {
  return typeof x === 'number' && Number.isFinite(x) && x >= lo && x <= hi;
}

function hasOnlyKeys(obj: Record<string, unknown>, allowed: ReadonlySet<string>): boolean {
  for (const k of Object.keys(obj)) {
    if (!allowed.has(k)) return false;
  }
  return true;
}

function isColorRef(v: unknown): v is string {
  return typeof v === 'string' && (COLOR_REF_SET.has(v) || HEX6_RE.test(v));
}

function cpLen(s: string): number {
  let n = 0;
  for (const _ of s) n++;
  return n;
}

function isValidPalette(raw: unknown): raw is DisplayPaletteColors {
  if (!isObj(raw) || !hasOnlyKeys(raw, DISPLAY_PALETTE_KEYS)) return false;
  return (
    typeof raw['bg'] === 'string' && HEX6_RE.test(raw['bg']) &&
    typeof raw['primary'] === 'string' && HEX6_RE.test(raw['primary']) &&
    typeof raw['accent'] === 'string' && HEX6_RE.test(raw['accent']) &&
    typeof raw['warn'] === 'string' && HEX6_RE.test(raw['warn']) &&
    typeof raw['crit'] === 'string' && HEX6_RE.test(raw['crit']) &&
    typeof raw['text'] === 'string' && HEX6_RE.test(raw['text'])
  );
}

/** Strict renderer-safe parser for `displays.json` matching `api/displays.schema.json`. */
export function parseDisplayPackJson(input: Uint8Array | string): DisplayPackDef | null {
  let text: string;
  try {
    text = typeof input === 'string' ? input : new TextDecoder().decode(input);
  } catch {
    return null;
  }
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    return null;
  }
  if (!isObj(raw) || !hasOnlyKeys(raw, DISPLAY_ROOT_KEYS)) return null;
  const rawDisplays = raw['displays'];
  if (!Array.isArray(rawDisplays) || rawDisplays.length < 1 || rawDisplays.length > 32) return null;

  const displays: DisplayDef[] = [];
  const seenKinds = new Set<string>();
  for (const entry of rawDisplays) {
    if (!isObj(entry) || !hasOnlyKeys(entry, DISPLAY_KEYS)) return null;
    const kind = entry['kind'];
    if (typeof kind !== 'string' || !DISPLAY_KIND_RE.test(kind) || seenKinds.has(kind)) return null;
    seenKinds.add(kind);
    const name = entry['name'];
    if (typeof name !== 'string' || cpLen(name) < 1 || cpLen(name) > 60) return null;
    if (typeof entry['hologram'] !== 'boolean') return null;
    const background = entry['background'];
    if (typeof background !== 'string' || !HEX6_RE.test(background)) return null;
    const rawLooks = entry['looks'];
    if (!Array.isArray(rawLooks) || rawLooks.length < 1 || rawLooks.length > 16) return null;
    const rawWidgets = entry['widgets'];
    if (!Array.isArray(rawWidgets) || rawWidgets.length < 1 || rawWidgets.length > 64) return null;

    const looks: DisplayLookDef[] = [];
    for (const l of rawLooks) {
      if (!isObj(l) || !hasOnlyKeys(l, DISPLAY_LOOK_KEYS)) return null;
      const lid = l['id'];
      const lName = l['name'];
      if (typeof lid !== 'number' || !Number.isInteger(lid) || lid < 0 || lid > 99) return null;
      if (typeof lName !== 'string' || cpLen(lName) < 1 || cpLen(lName) > 40) return null;
      if (
        typeof l['bg'] !== 'string' || !HEX6_RE.test(l['bg']) ||
        typeof l['primary'] !== 'string' || !HEX6_RE.test(l['primary']) ||
        typeof l['accent'] !== 'string' || !HEX6_RE.test(l['accent']) ||
        typeof l['warn'] !== 'string' || !HEX6_RE.test(l['warn']) ||
        typeof l['crit'] !== 'string' || !HEX6_RE.test(l['crit']) ||
        typeof l['text'] !== 'string' || !HEX6_RE.test(l['text'])
      ) {
        return null;
      }
      if (l['h'] !== undefined && !isValidPalette(l['h'])) return null;
      looks.push({
        id: lid,
        name: lName,
        bg: l['bg'],
        primary: l['primary'],
        accent: l['accent'],
        warn: l['warn'],
        crit: l['crit'],
        text: l['text'],
        ...(l['h'] !== undefined ? { h: l['h'] as DisplayPaletteColors } : {}),
      });
    }

    const widgets: DisplayWidgetDef[] = [];
    for (const w of rawWidgets) {
      if (!isObj(w)) return null;
      const type = w['type'];
      if (typeof type !== 'string' || !WIDGET_TYPE_SET.has(type)) return null;
      if (!isFiniteIn(w['x'], 0, 1) || !isFiniteIn(w['y'], 0, 1) || !isFiniteIn(w['w'], 0, 1) || !isFiniteIn(w['h'], 0, 1)) return null;
      const base = { x: w['x'], y: w['y'], w: w['w'], h: w['h'] };

      switch (type as DisplayWidgetType) {
        case 'rect':
          if (!hasOnlyKeys(w, DISPLAY_RECT_KEYS)) return null;
          if (w['fill'] !== undefined && !isColorRef(w['fill'])) return null;
          if (w['border'] !== undefined && !isColorRef(w['border'])) return null;
          if (w['radius'] !== undefined && !isFiniteIn(w['radius'], 0, 0.5)) return null;
          widgets.push({
            ...base,
            type: 'rect',
            ...(w['fill'] !== undefined ? { fill: w['fill'] as string } : {}),
            ...(w['border'] !== undefined ? { border: w['border'] as string } : {}),
            ...(w['radius'] !== undefined ? { radius: w['radius'] as number } : {}),
          });
          break;
        case 'label':
          if (!hasOnlyKeys(w, DISPLAY_LABEL_KEYS)) return null;
          if (typeof w['text'] !== 'string' || cpLen(w['text']) < 1 || cpLen(w['text']) > 120) return null;
          if (w['color'] !== undefined && !isColorRef(w['color'])) return null;
          if (w['size'] !== undefined && !isFiniteIn(w['size'], 0.01, 1)) return null;
          if (w['align'] !== undefined && w['align'] !== 'left' && w['align'] !== 'center' && w['align'] !== 'right') return null;
          if (w['bold'] !== undefined && typeof w['bold'] !== 'boolean') return null;
          widgets.push({
            ...base,
            type: 'label',
            text: w['text'],
            ...(w['color'] !== undefined ? { color: w['color'] as string } : {}),
            ...(w['size'] !== undefined ? { size: w['size'] as number } : {}),
            ...(w['align'] !== undefined ? { align: w['align'] as 'left' | 'center' | 'right' } : {}),
            ...(w['bold'] !== undefined ? { bold: w['bold'] as boolean } : {}),
          });
          break;
        case 'bar':
          if (!hasOnlyKeys(w, DISPLAY_BAR_KEYS)) return null;
          if (typeof w['metric'] !== 'string' || !BAR_METRIC_SET.has(w['metric'])) return null;
          if (w['label'] !== undefined && (typeof w['label'] !== 'string' || cpLen(w['label']) < 1 || cpLen(w['label']) > 40)) return null;
          if (w['orientation'] !== undefined && w['orientation'] !== 'horizontal' && w['orientation'] !== 'vertical') return null;
          if (w['color'] !== undefined && !isColorRef(w['color'])) return null;
          widgets.push({
            ...base,
            type: 'bar',
            metric: w['metric'] as DisplayBarMetric,
            ...(w['label'] !== undefined ? { label: w['label'] as string } : {}),
            ...(w['orientation'] !== undefined ? { orientation: w['orientation'] as 'horizontal' | 'vertical' } : {}),
            ...(w['color'] !== undefined ? { color: w['color'] as string } : {}),
          });
          break;
        case 'alert_banner':
          if (!hasOnlyKeys(w, DISPLAY_ALERT_KEYS)) return null;
          if (w['text_green'] !== undefined && (typeof w['text_green'] !== 'string' || cpLen(w['text_green']) < 1 || cpLen(w['text_green']) > 60)) return null;
          if (w['text_yellow'] !== undefined && (typeof w['text_yellow'] !== 'string' || cpLen(w['text_yellow']) < 1 || cpLen(w['text_yellow']) > 60)) return null;
          if (w['text_red'] !== undefined && (typeof w['text_red'] !== 'string' || cpLen(w['text_red']) < 1 || cpLen(w['text_red']) > 60)) return null;
          widgets.push({
            ...base,
            type: 'alert_banner',
            ...(w['text_green'] !== undefined ? { text_green: w['text_green'] as string } : {}),
            ...(w['text_yellow'] !== undefined ? { text_yellow: w['text_yellow'] as string } : {}),
            ...(w['text_red'] !== undefined ? { text_red: w['text_red'] as string } : {}),
          });
          break;
        case 'system_list':
          if (!hasOnlyKeys(w, DISPLAY_SYSTEM_LIST_KEYS)) return null;
          if (w['max_rows'] !== undefined && (typeof w['max_rows'] !== 'number' || !Number.isInteger(w['max_rows']) || w['max_rows'] < 1 || w['max_rows'] > 16)) return null;
          if (w['compact'] !== undefined && typeof w['compact'] !== 'boolean') return null;
          widgets.push({
            ...base,
            type: 'system_list',
            ...(w['max_rows'] !== undefined ? { max_rows: w['max_rows'] as number } : {}),
            ...(w['compact'] !== undefined ? { compact: w['compact'] as boolean } : {}),
          });
          break;
        case 'shield_ring':
          if (!hasOnlyKeys(w, DISPLAY_SHIELD_RING_KEYS)) return null;
          if (w['show_labels'] !== undefined && typeof w['show_labels'] !== 'boolean') return null;
          if (w['color'] !== undefined && !isColorRef(w['color'])) return null;
          widgets.push({
            ...base,
            type: 'shield_ring',
            ...(w['show_labels'] !== undefined ? { show_labels: w['show_labels'] as boolean } : {}),
            ...(w['color'] !== undefined ? { color: w['color'] as string } : {}),
          });
          break;
        case 'image':
          if (!hasOnlyKeys(w, DISPLAY_IMAGE_KEYS)) return null;
          if (typeof w['file'] !== 'string' || !DISPLAY_PNG_FILE_RE.test(w['file']) || w['file'].includes('..')) return null;
          if (w['opacity'] !== undefined && !isFiniteIn(w['opacity'], 0, 1)) return null;
          if (w['fit'] !== undefined && (typeof w['fit'] !== 'string' || !IMAGE_FIT_SET.has(w['fit']))) return null;
          widgets.push({
            ...base,
            type: 'image',
            file: w['file'],
            ...(w['opacity'] !== undefined ? { opacity: w['opacity'] as number } : {}),
            ...(w['fit'] !== undefined ? { fit: w['fit'] as DisplayImageFit } : {}),
          });
          break;
      }
    }

    let projection: DisplayProjectionDef | undefined;
    if (entry['projection'] !== undefined) {
      const p = entry['projection'];
      if (!isObj(p) || !hasOnlyKeys(p, DISPLAY_PROJECTION_KEYS)) return null;
      if (p['height_ft'] !== undefined && !isFiniteIn(p['height_ft'], 0.1, 50)) return null;
      if (p['spin_dps'] !== undefined && !isFiniteIn(p['spin_dps'], -360, 360)) return null;
      if (p['opacity'] !== undefined && !isFiniteIn(p['opacity'], 0.05, 1)) return null;
      if (p['tilt_deg'] !== undefined && !isFiniteIn(p['tilt_deg'], -89, 89)) return null;
      projection = {
        ...(p['height_ft'] !== undefined ? { height_ft: p['height_ft'] as number } : {}),
        ...(p['spin_dps'] !== undefined ? { spin_dps: p['spin_dps'] as number } : {}),
        ...(p['opacity'] !== undefined ? { opacity: p['opacity'] as number } : {}),
        ...(p['tilt_deg'] !== undefined ? { tilt_deg: p['tilt_deg'] as number } : {}),
      };
    }

    displays.push({
      kind,
      name,
      hologram: entry['hologram'],
      background,
      looks,
      widgets,
      ...(projection !== undefined ? { projection } : {}),
    });
  }
  return { displays };
}
