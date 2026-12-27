// SPDX-License-Identifier: MIT
// The status bar's budget: the triangle count and the share of the game's memory limit, read from the check result
// the check worker sends after each step. The page only words and colours it; the numbers are core's.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { budgetLevel, budgetOf, budgetText, breakdownText, hullVolumeLevel, hullVolumeOf, hullVolumeText, hullVolumeTip, MAX_HULL_VOLUME, paletteFromChecks, paletteText, paletteTip, statusBudgetLevel } from '../src/renderer/status-budget';
import { sampleBytes } from './helpers/sample';
import { TEXT } from '../src/shared/text';
// Test-only deep imports: the api refuses buildings, so a building's check result comes from core's own check.
import { building, checkedBuilding } from '../../../tools/test/designs';

const sampleDesign = api.loadDesign(sampleBytes());
const buildingDesign = building('B');

/** A line of the app's text with a grouped figure where `line` has its stand-in. */
const around = (line: string): RegExp => new RegExp(`^${line.replace(/[.*+?^${}()|[\]\\]/g, '\\$&').replace('\u0001', '[0-9\\u2009]+')}$`);

describe('the status bar budget', () => {
  it('the budget reads in words with thin spaces, and colours at 90% and over', () => {
    // The game's limit since the new blueprint format: 120,000,000 bytes (OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:350-353).
    expect(budgetText({ triangles: 12480, bytes: 49_200_000, limit: 120_000_000 })).toBe(TEXT.status.budget('12\u2009480', '41'));
    expect(budgetLevel({ bytes: 108_000_000, limit: 120_000_000 })).toBe('warning');
    // The game's rule (final review I3): an error only when the whole percent passes 100, so from 121,200,000 bytes.
    expect(budgetLevel({ bytes: 120_000_001, limit: 120_000_000 })).toBe('warning');
    expect(budgetLevel({ bytes: 121_199_999, limit: 120_000_000 })).toBe('warning');
    expect(budgetLevel({ bytes: 121_200_000, limit: 120_000_000 })).toBe('problem');
    // Truncated, as the game's percent: 99.6% is 99, 100.5% is 100.
    expect(budgetText({ triangles: 1, bytes: 119_520_000, limit: 120_000_000 })).toBe(TEXT.status.budget('1', '99'));
    expect(budgetText({ triangles: 1, bytes: 120_600_000, limit: 120_000_000 })).toBe(TEXT.status.budget('1', '100'));
    expect(budgetLevel({ bytes: 1, limit: 120_000_000 })).toBe('ok');
    expect(budgetText(null)).toBe('');
    // more: one triangle, a million, and the level just under 90% and at the limit itself
    expect(budgetText({ triangles: 1, bytes: 0, limit: 120_000_000 })).toBe(TEXT.status.budget('1', '0'));
    expect(budgetText({ triangles: 1_234_567, bytes: 120_000_000, limit: 120_000_000 })).toBe(TEXT.status.budget('1\u2009234\u2009567', '100'));
    expect(budgetLevel({ bytes: 107_999_999, limit: 120_000_000 })).toBe('ok');
    expect(budgetLevel({ bytes: 120_000_000, limit: 120_000_000 })).toBe('warning');
    expect(budgetLevel(null)).toBe('ok');
  });

  it('the budget comes from the check result, and is nothing for a building', () => {
    const r = api.allChecks(sampleDesign);
    expect(r.memory?.bytes).toBeGreaterThan(0);
    expect(budgetOf({ result: r, newKeys: new Set(), updating: false, failed: null })).toEqual({ triangles: r.report!.triangleCount, bytes: r.memory!.bytes, limit: 120_000_000 });
    expect(budgetOf({ result: checkedBuilding('B'), newKeys: new Set(), updating: false, failed: null })).toBeNull();
    expect(budgetOf({ result: null, newKeys: new Set(), updating: true, failed: null })).toBeNull();
    // a result with a memory estimate but no report
    expect(budgetOf({ result: { ...r, report: null }, newKeys: new Set(), updating: false, failed: null })).toBeNull();
    // a result whose memory couldn't be estimated
    expect(budgetOf({ result: { ...r, memory: { bytes: null, limit: 120_000_000 } }, newKeys: new Set(), updating: false, failed: null })).toBeNull();
  });

  it("the tooltip lists the bytes by kind from core's breakdown", () => {
    const m = api.memoryBreakdown(sampleDesign);
    const lines = breakdownText(m).split('\n');
    expect(lines).toHaveLength(5);
    expect(lines[0]).toMatch(around(TEXT.status.memory.parts('\u0001')));
    expect(lines.at(-1)).toMatch(around(TEXT.status.memory.total('\u0001', '120\u2009000\u2009000')));
    expect(lines.join('')).not.toMatch(/[0-9]{4}/); // every figure grouped
  });

  it('the palette line reads slots, memory and compressed', () => {
    const r = { used: 7, memory: { bytes: 49_200_000, limit: 120_000_000, share: 0.41 }, compressed: { shown: 9_100_000, shownLimit: 14_000_000, percent: 65 } as api.CompressedSizeCheck };
    expect(paletteText(r)).toBe(TEXT.status.palette(7, '41', '65'));
    expect(paletteText(null)).toBe('');
    // The game's percents (final review I3): 99.6% of each limit reads 99, never a rounded 100.
    expect(paletteText({ used: 7, memory: { bytes: 119_520_000, limit: 120_000_000, share: 0.996 }, compressed: { shown: 13_944_000, shownLimit: 14_000_000, percent: 99 } as api.CompressedSizeCheck })).toBe(TEXT.status.palette(7, '99', '99'));
    // A design whose compressed size can't be worked out says so instead of a number.
    expect(paletteText({ ...r, compressed: null })).toBe(TEXT.status.palette(7, '41', '?'));
    // The tooltip lists both meters.
    const tip = paletteTip(r).split('\n');
    expect(tip).toEqual([TEXT.surface.meters.memoryTip('49\u2009200\u2009000', '120\u2009000\u2009000'), TEXT.surface.meters.compressedTip('9\u2009100\u2009000', '14\u2009000\u2009000')]);
  });

  it("the palette line's tooltip says when the compressed figure is the quick estimate (Surface A minor, Surface B Task 4)", () => {
    const r = { used: 7, memory: { bytes: 49_200_000, limit: 120_000_000, share: 0.41 }, compressed: { shown: 9_100_000, shownLimit: 14_000_000, percent: 65, exact: false } as api.CompressedSizeCheck };
    expect(paletteTip(r).split('\n')).toEqual([
      TEXT.surface.meters.memoryTip('49\u2009200\u2009000', '120\u2009000\u2009000'),
      `${TEXT.surface.meters.compressedTip('9\u2009100\u2009000', '14\u2009000\u2009000')} ${TEXT.surface.meters.compressedQuick}`,
    ]);
    // The game's own figure says nothing more.
    expect(paletteTip({ ...r, compressed: { ...r.compressed, exact: true } })).not.toContain(TEXT.surface.meters.compressedQuick);
  });

  it('the palette line shows on every tab from the check result, without zstd (Task 5 M1)', () => {
    // The check worker's result holds the memory and the compressed figure; the slots used are counted on the page.
    const r = api.allChecks(sampleDesign);
    const checks = { result: r, newKeys: new Set<string>(), updating: false, failed: null };
    const used = api.slotsUsed(sampleDesign);
    expect(used).toBeGreaterThan(0);
    const p = paletteFromChecks(checks, sampleDesign, api.EMPTY_COMPANION)!;
    expect(p.used).toBe(used);
    expect(p.memory).toEqual({ bytes: r.memory!.bytes, limit: r.memory!.limit, share: r.memory!.bytes! / r.memory!.limit });
    expect(p.compressed).toBe(r.compressed);
    expect(paletteText(p)).toBe(TEXT.status.palette(used!, String(api.memoryPercent(r.memory!.bytes!, r.memory!.limit!)), String(r.compressed!.percent)));
    // The same counts the palette report gives for its own line.
    expect(api.paletteReport(sampleDesign, api.EMPTY_COMPANION).used).toBe(used);
    // Nothing before a result, or for a building.
    expect(paletteFromChecks({ result: null, newKeys: new Set(), updating: true, failed: null }, sampleDesign, api.EMPTY_COMPANION)).toBeNull();
    expect(paletteFromChecks({ result: checkedBuilding('B'), newKeys: new Set(), updating: false, failed: null }, buildingDesign, api.EMPTY_COMPANION)).toBeNull();
  });

  it('hull volume reads from the check report with warnings, over-limit, and 800 m states', () => {
    const r = api.allChecks(sampleDesign);
    const checks = { result: r, newKeys: new Set<string>(), updating: false, failed: null };
    expect(hullVolumeOf(checks)).toEqual({ volume: r.report!.hullVolume, limit: MAX_HULL_VOLUME, notComputed: r.report!.hullVolumeNotComputed });
    expect(hullVolumeOf({ result: checkedBuilding('B'), newKeys: new Set(), updating: false, failed: null })).toBeNull();
    expect(hullVolumeOf({ result: null, newKeys: new Set(), updating: true, failed: null })).toBeNull();

    expect(hullVolumeText(null)).toBe('');
    expect(hullVolumeText({ volume: 1240, limit: MAX_HULL_VOLUME, notComputed: false })).toBe(TEXT.status.hullVolume.figure('1\u2009240'));
    expect(hullVolumeText({ volume: MAX_HULL_VOLUME + 1, limit: MAX_HULL_VOLUME, notComputed: false })).toBe(TEXT.status.hullVolume.overLimit('104\u2009040\u2009001'));
    expect(hullVolumeText({ volume: 0, limit: MAX_HULL_VOLUME, notComputed: true })).toBe(TEXT.status.hullVolume.notComputed);

    expect(hullVolumeLevel(null)).toBe('ok');
    expect(hullVolumeLevel({ volume: 0, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('ok');
    expect(hullVolumeLevel({ volume: MAX_HULL_VOLUME * 0.9 - 1, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('ok');
    expect(hullVolumeLevel({ volume: MAX_HULL_VOLUME * 0.9, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('warning');
    expect(hullVolumeLevel({ volume: MAX_HULL_VOLUME + 1, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('problem');
    expect(hullVolumeLevel({ volume: 0, limit: MAX_HULL_VOLUME, notComputed: true })).toBe('problem');

    expect(hullVolumeTip(null)).toBe('');
    expect(hullVolumeTip({ volume: 1240, limit: MAX_HULL_VOLUME, notComputed: false })).toBe(TEXT.status.hullVolume.tip('1\u2009240', '104\u2009040\u2009000'));
    expect(hullVolumeTip({ volume: 0, limit: MAX_HULL_VOLUME, notComputed: false })).toBe([TEXT.status.hullVolume.tip('0', '104\u2009040\u2009000'), TEXT.status.hullVolume.tipZero].join('\n'));
    expect(hullVolumeTip({ volume: MAX_HULL_VOLUME + 1, limit: MAX_HULL_VOLUME, notComputed: false })).toBe([TEXT.status.hullVolume.tip('104\u2009040\u2009001', '104\u2009040\u2009000'), TEXT.status.hullVolume.tipOver].join('\n'));
    expect(hullVolumeTip({ volume: 0, limit: MAX_HULL_VOLUME, notComputed: true })).toBe(TEXT.status.hullVolume.tipNotComputed);

    const okMem = { bytes: 1, limit: 120_000_000 };
    const warnMem = { bytes: 108_000_000, limit: 120_000_000 };
    const probMem = { bytes: 121_200_000, limit: 120_000_000 };
    expect(statusBudgetLevel(okMem, { volume: 100, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('ok');
    expect(statusBudgetLevel(okMem, { volume: MAX_HULL_VOLUME * 0.9, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('warning');
    expect(statusBudgetLevel(warnMem, { volume: 100, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('warning');
    expect(statusBudgetLevel(okMem, { volume: MAX_HULL_VOLUME + 1, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('problem');
    expect(statusBudgetLevel(probMem, { volume: 100, limit: MAX_HULL_VOLUME, notComputed: false })).toBe('problem');
  });
});
