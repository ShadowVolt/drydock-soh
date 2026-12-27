// SPDX-License-Identifier: MIT
// The status bar's budget at its right end: the design's triangle count and its share of the game's memory limit, as
// the check worker last worked them out (report.triangleCount and memory, in each check result it sends after a
// step). Nothing here counts or estimates: the page reads core's figures, so a drag costs nothing, and the tooltip's
// breakdown is core's memoryBreakdown, asked for only when the pointer rests on the budget.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../shared/text';
import type { ChecksState } from './document';
import { noAnswer } from './core-log';

export interface Budget {
  triangles: number;
  bytes: number;
  limit: number;
}

/** Matches core's MAX_HULL_VOLUME (checks/data.rs:41). */
export const MAX_HULL_VOLUME = 255 * 255 * 1600;

export interface HullVolumeBudget {
  readonly volume: number;
  readonly limit: number;
  readonly notComputed: boolean;
}

/**
 * From 90% of the limit the budget shows as a warning, and past 100% as a problem, each a whole percent truncated (core's
 * memoryPercent), where the game's report warns and errs (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:388-404).
 */
const WARNING_PERCENT = 90;
const THIN_SPACE = String.fromCharCode(0x2009);

/** `n` rounded, its thousands grouped with thin spaces (look brief §3): 12480 → '12 480'. */
export function grouped(n: number): string {
  const s = String(Math.round(Math.abs(n)));
  const out = s.replace(/\B(?=(\d{3})+(?!\d))/g, THIN_SPACE);
  return n < 0 ? `-${out}` : out;
}

/** From the check result: null when there is none, no report (a building) or no memory estimate. */
export function budgetOf(c: ChecksState): Budget | null {
  const r = c.result;
  if (!r?.report || !r.memory || r.memory.bytes === null) return null;
  return { triangles: r.report.triangleCount, bytes: r.memory.bytes, limit: r.memory.limit };
}

/** '12 480 triangles, 41% of the memory limit' (thin spaces between thousands); '' for none. */
export function budgetText(b: Budget | null): string {
  if (!b) return '';
  return TEXT.status.budget(grouped(b.triangles), String(api.memoryPercent(b.bytes, b.limit)));
}

/** 'warning' from 90% of the limit, 'problem' from 101%: the game's rule on its truncated percent. */
export function budgetLevel(b: Pick<Budget, 'bytes' | 'limit'> | null): 'ok' | 'warning' | 'problem' {
  if (!b) return 'ok';
  const p = api.memoryPercent(b.bytes, b.limit);
  if (p > 100) return 'problem';
  return p >= WARNING_PERCENT ? 'warning' : 'ok';
}

/** Hull volume from the check result's ShipReport; null when there is no report (a building or no result yet). */
export function hullVolumeOf(c: ChecksState): HullVolumeBudget | null {
  const r = c.result?.report;
  if (!r) return null;
  return { volume: r.hullVolume, limit: MAX_HULL_VOLUME, notComputed: r.hullVolumeNotComputed };
}

/** 'hull 1 240 m³', 'hull 120 000 000 m³ (over limit)', or 'hull over 800 m limit'; '' for none. */
export function hullVolumeText(v: HullVolumeBudget | null): string {
  if (!v) return '';
  if (v.notComputed) return TEXT.status.hullVolume.notComputed;
  if (v.volume > v.limit) return TEXT.status.hullVolume.overLimit(grouped(v.volume));
  return TEXT.status.hullVolume.figure(grouped(v.volume));
}

/** 'warning' from 90% of the hull volume limit, 'problem' when over the limit or past the 800 m size limit. */
export function hullVolumeLevel(v: HullVolumeBudget | null): 'ok' | 'warning' | 'problem' {
  if (!v) return 'ok';
  if (v.notComputed || v.volume > v.limit) return 'problem';
  return v.volume >= v.limit * (WARNING_PERCENT / 100) ? 'warning' : 'ok';
}

/** The hull volume lines for the budget tooltip; '' for none. */
export function hullVolumeTip(v: HullVolumeBudget | null): string {
  if (!v) return '';
  if (v.notComputed) return TEXT.status.hullVolume.tipNotComputed;
  if (v.volume > v.limit) return [TEXT.status.hullVolume.tip(grouped(v.volume), grouped(v.limit)), TEXT.status.hullVolume.tipOver].join('\n');
  if (v.volume <= 0) return [TEXT.status.hullVolume.tip('0', grouped(v.limit)), TEXT.status.hullVolume.tipZero].join('\n');
  return TEXT.status.hullVolume.tip(grouped(v.volume), grouped(v.limit));
}

/** Combined severity for the status bar budget from both memory and hull volume. */
export function statusBudgetLevel(b: Pick<Budget, 'bytes' | 'limit'> | null, v: HullVolumeBudget | null): 'ok' | 'warning' | 'problem' {
  const bl = budgetLevel(b);
  const vl = hullVolumeLevel(v);
  if (bl === 'problem' || vl === 'problem') return 'problem';
  if (bl === 'warning' || vl === 'warning') return 'warning';
  return 'ok';
}

/** The tooltip: core's memory breakdown by kind, one line each, then the total against the limit. */
export function breakdownText(m: api.MemoryReport): string {
  const t = TEXT.status.memory;
  return [t.parts(grouped(m.parts)), t.images(grouped(m.images)), t.design(grouped(m.design)), t.ship(grouped(m.spacecraft)), t.total(grouped(m.total), grouped(m.limit))].join('\n');
}

/**
 * The palette line that joins the budget (TEXT.status.palette): the slots faces use and the shares of the memory and
 * compressed limits, from the Surface tab's last palette report for the design shown; '' with none.
 */
export function paletteText(r: Pick<api.PaletteReport, 'used' | 'memory' | 'compressed'> | null): string {
  if (!r) return '';
  // The game's percents (final review I3): truncated, the compressed one the check's own.
  const c = r.compressed && r.compressed.shownLimit > 0 ? String(r.compressed.percent) : '?';
  return TEXT.status.palette(r.used, String(api.memoryPercent(r.memory.bytes, r.memory.limit)), c);
}

/** slotsUsed's answer per design object and the rooms it was asked with: neither is ever changed in place. */
const usedOf = new WeakMap<api.Design, { rooms: unknown; pins: unknown; used: number | null }>();

/** The slots textures have (core's slotsUsed), once per design; null with a state part that doesn't decode. */
export function slotsOf(d: api.Design, c: api.Companion): number | null {
  const had = usedOf.get(d);
  if (had && had.rooms === c.rooms && had.pins === c.surface) return had.used;
  let used: number | null = null;
  try {
    used = api.slotsUsed(d, c);
  } catch (err) {
    noAnswer('the slots in use', err);
  }
  usedOf.set(d, { rooms: c.rooms, pins: c.surface, used });
  return used;
}

/**
 * The palette line's figures on every tab (Task 5 M1): the memory and the compressed figure from the check worker's
 * last result (the compressed one is its own, so zstd never runs on the page), and the slots faces use, counted here
 * from design `d` (core's slotsUsed, once per design object). Null with no result, no memory estimate (a building) or
 * no count (a state part that doesn't decode).
 */
export function paletteFromChecks(c: ChecksState, d: api.Design, companion: api.Companion): Pick<api.PaletteReport, 'used' | 'memory' | 'compressed'> | null {
  const r = c.result;
  if (!r?.memory || r.memory.bytes === null) return null;
  const used = slotsOf(d, companion);
  if (used === null) return null;
  return { used, memory: { bytes: r.memory.bytes, limit: r.memory.limit, share: r.memory.bytes / r.memory.limit }, compressed: r.compressed ?? null };
}

/** The palette line's tooltip: both meters' figures, a line each; the compressed one says when it is the quick estimate. */
export function paletteTip(r: Pick<api.PaletteReport, 'memory' | 'compressed'> | null): string {
  if (!r) return '';
  const m = TEXT.surface.meters;
  // The edit path's figure is the quick one (exact false): the tooltip says so.
  const c = r.compressed;
  const compressed = c ? [m.compressedTip(grouped(c.shown), grouped(c.shownLimit)), ...(c.exact === false ? [m.compressedQuick] : [])].join(' ') : m.noCompressed;
  return [m.memoryTip(grouped(r.memory.bytes), grouped(r.memory.limit)), compressed].join('\n');
}
