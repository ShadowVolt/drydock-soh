// SPDX-License-Identifier: MIT
// The guide panel's stages and steps, and what the panel and main say to each other about them. The steps are the core's
// (GUIDE_STEPS, the same that get_guide gives Claude); the words a person reads are TEXT.guide's, by the ids here. Types
// and names only: this file is in the sandboxed preload too, so nothing of the core is imported for its value.
import type { ChangeEvent } from '@drydock-soh/core/api';
import type { UsageStatus } from './usage';

/** One stage of building a ship: a heading of the panel with its steps under it, in the guide's order. */
interface Stage {
  readonly id: string;
  readonly steps: readonly string[];
}

/** Each of the core's steps in one stage. test/guide-steps.test.ts holds the two lists equal. */
export const GUIDE_STAGES = Object.freeze([
  { id: 'plan', steps: ['references-and-scale', 'ship-roles', 'other-ships'] },
  { id: 'hull', steps: ['anchor-entry-and-cockpit', 'hull-form', 'hull-detail', 'hull-from-blender', 'landing-gear', 'shape-freeze'] },
  { id: 'colors', steps: ['texture-brief', 'face-colour', 'texture-carriers', 'texture-uvs'] },
  { id: 'textures', steps: ['texture-picture', 'texture-sheets', 'texture-script', 'texture-finish', 'texture-judge'] },
  { id: 'rooms', steps: ['interior-rooms', 'interior-decks', 'interior-access', 'interior-bays'] },
  { id: 'furnishing', steps: ['interior-contents', 'interior-crew', 'interior-light'] },
  { id: 'systems', steps: ['ship-systems', 'ship-ftl', 'volume', 'memory'] },
  { id: 'finish', steps: ['test-in-game'] },
] as const satisfies readonly Stage[]);

export type GuideStageId = (typeof GUIDE_STAGES)[number]['id'];
export type GuideStepId = (typeof GUIDE_STAGES)[number]['steps'][number];

/** Whether a change is a tick in the guide or a check ignored or shown again, and nothing else: neither the ship nor a copy of it is another for it. */
export const shipAsItWas = (e: ChangeEvent): boolean => e.kind === 'companion' && e.keys.every((k) => k === 'guide' || k === 'ignored');

/** Every step in the panel's order, for Next and Back. */
export const GUIDE_STEP_IDS: readonly GuideStepId[] = Object.freeze(GUIDE_STAGES.flatMap((s): readonly GuideStepId[] => s.steps));

/** Steps that many ships don't need. The panel says so; nothing is ever locked, for any step. */
export const OPTIONAL_STEPS: ReadonlySet<GuideStepId> = new Set<GuideStepId>(['other-ships', 'hull-from-blender', 'landing-gear', 'texture-script', 'interior-bays', 'ship-ftl']);

export function isGuideStep(id: unknown): id is GuideStepId {
  return (GUIDE_STEP_IDS as readonly unknown[]).includes(id);
}

/** What the panel tells a person about a step (TEXT.guide.steps). */
export interface GuideStepWords {
  readonly title: string;
  /** What to do, a paragraph or list item each. A key it names is written {key:<action>} (withKeys). */
  readonly todo: readonly string[];
  /** When it is done, as things to look at. */
  readonly doneWhen: readonly string[];
  /** Where in the app: tab, menu or button names as the app shows them. */
  readonly where: readonly string[];
  /** Why it is done so, from what worked before; left out when there is nothing to say. */
  readonly why?: string;
}

/** How the user went from a step to the next thing. */
export type StepEnd = 'done' | 'skipped' | 'left';

/** A design in figures as a step ends, as the page has them; null for one it doesn't have at that moment. */
export interface DesignFigures {
  parts: number;
  triangles: number | null;
  bytes: number | null;
  /** The hull volume as the last check measured it, in cubic meters: the figure the panel shows. */
  hullVolume: number | null;
  /** What stops the ship or goes wrong in play, by the last check: the count beside the Checks tab's name. */
  problems: number | null;
}

/** The panel went to a step, or closed (`step` null). `was` is the step it came from. */
export interface GuideMove {
  step: GuideStepId | null;
  was: { step: GuideStepId; end: StepEnd; figures: DesignFigures } | null;
}

/** The user's own notes on one design, by step. They stay on this PC (main/guide-notes.ts), never in the .SoH. */
export type GuideNotes = Partial<Record<GuideStepId, string>>;
/** The longest note, in characters. */
export const NOTE_LIMIT = 4000;

/** The part of window.drydock the panel has (DrydockBridge.guide). All of it is about the calling tab's design. */
export interface GuideBridge {
  notes(): Promise<GuideNotes>;
  /** Saves the note of one step; empty takes it out. Refused with a sentence when the file can't be written. */
  setNote(step: GuideStepId, text: string): Promise<void>;
  /** Tells main which step is open, for the usage log. Said whether a log runs or not. */
  moved(m: GuideMove): void;
  usage(): Promise<UsageStatus>;
  /** Starts a guided build and its log, or goes on with the one this design has. */
  startBuild(label: string): Promise<UsageStatus>;
  /** Turns the log off or on again for this build. */
  setLogging(on: boolean): Promise<UsageStatus>;
  /** Shows the log's file in its folder. */
  showLog(): void;
  /** Deletes this build's log. Main asks first. */
  deleteLog(): Promise<UsageStatus>;
  onUsage(fn: (s: UsageStatus) => void): () => void;
}
