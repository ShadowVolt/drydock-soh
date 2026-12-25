// SPDX-License-Identifier: MIT
// What the guide panel works out without a page: the step it opens at, its neighbours, how a step ended, and the facts
// of a design that stand beside a step. A fact is help only; none of them ticks or locks anything.
import { GUIDE_STAGES, GUIDE_STEP_IDS, OPTIONAL_STEPS, type DesignFigures, type GuideStageId, type GuideStepId, type StepEnd } from '../../shared/guide';

/** Where a design opens the panel for the first time: the first step without a tick that isn't optional, else the last. */
export function firstOpenStep(done: ReadonlySet<string>): GuideStepId {
  return GUIDE_STEP_IDS.find((s) => !done.has(s) && !OPTIONAL_STEPS.has(s)) ?? GUIDE_STEP_IDS[GUIDE_STEP_IDS.length - 1]!;
}

/** The step before (`by` -1) or after (1) `step`, or null at an end. */
export function neighbour(step: GuideStepId, by: 1 | -1): GuideStepId | null {
  return GUIDE_STEP_IDS[GUIDE_STEP_IDS.indexOf(step) + by] ?? null;
}

export function stageOf(step: GuideStepId): GuideStageId {
  return GUIDE_STAGES.find((s) => (s.steps as readonly GuideStepId[]).includes(step))!.id;
}

/** How many of `steps` are ticked; ids a newer guide ticked don't count. */
export function tickedIn(steps: readonly GuideStepId[], done: ReadonlySet<string>): number {
  return steps.filter((s) => done.has(s)).length;
}

/** How a step was left: ticked is done; going on without the tick skips it. */
export function endOf(ticked: boolean, onward: boolean): StepEnd {
  return ticked ? 'done' : onward ? 'skipped' : 'left';
}

/** A design's figures as the page has them; null for one it doesn't have. */
export interface DesignFacts {
  parts: number;
  hulls: number;
  gear: number;
  doors: number;
  lifts: number;
  rooms: number;
  references: number;
  triangles: number | null;
  bytes: number | null;
  /** The memory limit's share in whole percent. */
  memory: number | null;
  /** Palette slots that faces use. */
  slots: number | null;
  /** The hull volume as the last check measured it, m³. */
  volume: number | null;
  /** Causes that stop the ship, and those that go wrong in play: what the Checks tab counts. */
  stops: number | null;
  breaks: number | null;
}

export type FactKey = 'references' | 'hulls' | 'gear' | 'doors' | 'lifts' | 'rooms' | 'parts' | 'triangles' | 'memory' | 'slots' | 'volume' | 'problems';

/** The facts beside each step; a step left out has none. */
export const STEP_FACTS: Readonly<Partial<Record<GuideStepId, readonly FactKey[]>>> = Object.freeze({
  'references-and-scale': ['references'],
  'anchor-entry-and-cockpit': ['doors'],
  'hull-form': ['hulls', 'triangles'],
  'hull-detail': ['triangles', 'memory'],
  'hull-from-blender': ['hulls', 'triangles'],
  'landing-gear': ['gear'],
  'shape-freeze': ['triangles', 'problems'],
  'face-colour': ['slots'],
  'texture-carriers': ['slots', 'memory'],
  'texture-uvs': ['slots'],
  'texture-picture': ['slots', 'memory'],
  'texture-sheets': ['slots', 'memory'],
  'texture-script': ['slots', 'memory'],
  'texture-finish': ['slots', 'memory'],
  'texture-judge': ['slots', 'memory'],
  'interior-rooms': ['rooms'],
  'interior-decks': ['rooms'],
  'interior-access': ['doors', 'lifts'],
  'interior-bays': ['rooms'],
  'interior-contents': ['rooms', 'parts'],
  'interior-crew': ['rooms'],
  'interior-light': ['rooms'],
  'ship-systems': ['volume'],
  'ship-ftl': ['volume'],
  'volume': ['volume'],
  'memory': ['triangles', 'memory'],
  'test-in-game': ['problems'],
});

/** The figures the usage log keeps as a step ends. */
export function figuresOf(f: DesignFacts): DesignFigures {
  return {
    parts: f.parts,
    triangles: f.triangles,
    bytes: f.bytes,
    hullVolume: f.volume,
    problems: f.stops === null || f.breaks === null ? null : f.stops + f.breaks,
  };
}
