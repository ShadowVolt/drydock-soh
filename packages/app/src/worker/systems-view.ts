// SPDX-License-Identifier: MIT
// The Systems tab's view of a design (Systems S1 Task 5): the volumes, the game's report at a quality and the modules,
// all of it worked out here in the document worker, so the page never runs core math. A pure function of the design and
// the quality; the doc server answers a 'systems' request with it.
import * as api from '@drydock-soh/core/api';
import { questions } from '@drydock-soh/core-rs';
import type { SystemsView } from '../shared/doc-protocol';

/**
 * The view of `d` at `quality` (1 to 255), with no Crew section: `crew` is null, because crewOf needs the design's checks
 * and those take seconds on a large ship (the doc server answers the view first and the Crew section when its checks are
 * done). Null when the design's properties can't be read (a building, or a file the report can't take): the caller says
 * so in words. Core's own refusals throw as they do everywhere.
 */
export function systemsView(d: api.Design, quality: number): SystemsView | null {
  const r = api.shipReport(d);
  if (!r) return null;
  const hull = api.hullVolumeParts(d);
  const allocations = api.allocations(d);
  const total = api.allocatedTotal(allocations);
  // The volumes as the game's rule leaves them when nothing is held: more to give or take only when they differ from a measured volume.
  // Whether the design has a station or console of `types`, with a module or with none yet.
  const has = (...types: number[]): boolean => d.parts.some((p) => types.includes(p.type) && api.partModule(d, p.id) !== null);
  const T = api.PART_TYPES;
  const fit = hull.volume !== null && hull.volume > 0 && total !== hull.volume ? api.fitToHull(allocations, hull.volume) : null;
  return {
    ship: questions.shipPage(d as never, quality),
    hull,
    stored: r.storedHullVolume,
    zeroParts: [...hull.zeroParts],
    allocations,
    total,
    fit,
    report: api.reportLines(d, { quality }),
    gap: api.qualityGap(d, quality),
    minQuality: r.quality,
    modules: {
      cnc: r.cncModule,
      hull: r.hull.module,
      lifeSupport: r.lifeSupport.module,
      maneuverDrive: r.maneuverDrive.module,
      powerPlant: r.powerPlant.module,
      capacitor: r.capacitor.module,
    },
    crew: null,
    // The game's dialog shows the sensors and shields sliders only with a station that has a module (OpenShoresMain@1c4a45c
    // src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:451, 480). Here the station is enough: its slider says the
    // module is missing and leads to the choices, as the other sliders do.
    stations: { sensors: has(T.StationSensor, T.ConsoleSensor), shields: has(T.StationShield, T.ConsoleShield) },
  };
}

/**
 * Who crews `d` at `quality` (the Crew section), from `problems`, the design's checks as the check worker made them
 * (allChecks: checkDesign's problems with the operator notes after them, which name stations but are no fault of
 * theirs, so they are left out here as checkDesign leaves them out). Null when the design's properties can't be read.
 */
export function crewOf(d: api.Design, quality: number, problems: readonly api.Problem[]): api.CrewRoles | null {
  return api.crewRoles(d, { quality, problems: problems.filter((p) => !p.id.startsWith('operator-')) });
}
