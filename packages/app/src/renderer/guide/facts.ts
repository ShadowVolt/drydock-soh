// SPDX-License-Identifier: MIT
// The open design's figures for the panel, read from what the page has already: the design and companion it shows and
// the check worker's last result. Nothing is measured here, so it costs nothing as the design changes.
import * as api from '@drydock-soh/core/api';
import { shownCauses } from '../checks/interior-checks';
import type { DocumentHost } from '../document';
import { slotsOf } from '../status-budget';
import { partRows } from '../view/part-rows';
import type { DesignFacts } from './model';

export function factsOf(host: DocumentHost): DesignFacts {
  const rows = partRows(host.design);
  const count = (type: string): number => rows.reduce((n, r) => (r.typeName === type ? n + 1 : n), 0);
  const result = host.checks.result;
  const report = result?.report ?? null;
  const memory = result?.memory ?? null;
  const causes = shownCauses(host)?.causes ?? null;
  const bytes = memory?.bytes ?? null;
  return {
    parts: rows.length,
    hulls: count('Hull'),
    gear: count('LandingGear'),
    doors: count('Door'),
    lifts: count('Lift'),
    rooms: count('Room'),
    references: host.companion.references.length,
    triangles: report ? report.triangleCount : null,
    bytes,
    memory: bytes === null ? null : api.memoryPercent(bytes, memory!.limit),
    slots: slotsOf(host.design, host.companion),
    // 0 where it isn't measured (a hull past the game's size limit).
    volume: report && report.hullVolume > 0 ? report.hullVolume : null,
    stops: causes ? causes.filter((c) => c.weight === 'stops').length : null,
    breaks: causes ? causes.filter((c) => c.weight === 'breaks').length : null,
  };
}
