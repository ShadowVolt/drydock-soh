// SPDX-License-Identifier: MIT
// The palette's meters: the design's share of the game's memory limit and of its compressed-size limit (the shown
// figure against the shown limit, as the game's report has them). The words and the level are the game's: the whole
// percent truncated (core's memoryPercent; the compressed check's percent, Percent, OpenShoresMain@1c4a45c
// src/lib/data/designs/aubpv2.h:85-91), a warning from 90 and a problem only where the game reports an error (memory past
// 100, the compressed size when its check's reportError says so: OpenShoresMain@1c4a45c
// src/lib/data/designs/auscreport.cpp:388-436). Pure, so the palette panel, Pack's preview and the status bar read the
// same words.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { grouped } from '../status-budget';

/** From this whole percent of a limit a meter warns, as the game's report does. */
export const WARNING_PERCENT = 90;

export interface Meter {
  id: 'memory' | 'compressed';
  /** 'Memory 41%'. */
  text: string;
  tip: string;
  /** 0 to 1 and past it: the bar's fill. */
  share: number;
  level: 'ok' | 'warning' | 'problem';
}

/** 'problem' where the game reports an error, else 'warning' from 90%, as the game's report does. */
export function meterLevel(percent: number, error: boolean): Meter['level'] {
  if (error) return 'problem';
  return percent >= WARNING_PERCENT ? 'warning' : 'ok';
}

/** The memory and compressed meters of a palette report; the compressed one only when core could work it out. */
export function meters(r: Pick<api.PaletteReport, 'memory' | 'compressed'>): Meter[] {
  const m = TEXT.surface.meters;
  const mp = api.memoryPercent(r.memory.bytes, r.memory.limit);
  const out: Meter[] = [
    { id: 'memory', text: m.memory(String(mp)), tip: m.memoryTip(grouped(r.memory.bytes), grouped(r.memory.limit)), share: r.memory.share, level: meterLevel(mp, mp > 100) },
  ];
  const c = r.compressed;
  if (c && c.shownLimit > 0) {
    out.push({ id: 'compressed', text: m.compressed(String(c.percent)), tip: m.compressedTip(grouped(c.shown), grouped(c.shownLimit)), share: c.shown / c.shownLimit, level: meterLevel(c.percent, c.reportError) });
  }
  return out;
}
