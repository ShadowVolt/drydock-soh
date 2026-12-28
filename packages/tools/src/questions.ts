// SPDX-License-Identifier: MIT
// What the tools ask of a design in place of reading its parts and faces, and how they run edits. The answers are ops of
// core-rs (over-rust.ts).
import type { DesignDocument, ChangeEvent, Companion, CompanionEdit, CustomView, Design, Edit, LayerBytes, LayerTrouble, MeshElements, MirrorPlane, SettingSpec, SettingValue, Vec3 } from '@drydock-soh/core/api';
import type { Apart, JoinPlace, JoinsTold, LaidPicture, Mark, PartVolumes, PlaneAsk, ShipSection } from '@drydock-soh/core-rs';
import { overRust } from './over-rust';

/** A design and its companion. */
export interface Pair {
  design: Design;
  companion: Companion;
}

/** The bits of `PartTable.flags` the tools read (core-rs's PART_FLAGS). */
export const HIDDEN = 1, LOCKED = 2;

/** Every part in file order, a column each. */
export interface PartTable {
  readonly id: ArrayLike<number>;
  readonly type: ArrayLike<number>;
  readonly flags: ArrayLike<number>;
  /** Its place in `groups` and one more; 0 for none. */
  readonly group: ArrayLike<number>;
  readonly groups: readonly string[];
  /** The faces the part keeps itself: none for a door, landing gear, a lift, a turret or a path. */
  readonly faces: ArrayLike<number>;
  /** Their triangles. Not to be read of a part with no faces of its own. */
  readonly triangles: ArrayLike<number>;
}

/** One part, but for its shape. */
export interface PartFacts {
  readonly id: number;
  readonly type: number;
  /** Empty for none, as `archName` is. */
  readonly group: string;
  readonly archName: string;
  readonly bits: number;
  readonly hidden: boolean;
  readonly locked: boolean;
}

/** What the tools read of a part's welded view (core-rs's PackedTopology): its points and its faces. */
export interface Topology {
  readonly points: Float64Array;
  /** For each stored face, its welded corners: from `faceStarts[s]` on in `faceIds`. */
  readonly faceStarts: Uint32Array;
  readonly faceIds: Uint32Array;
  /** For each stored face, the number of the face it is of. */
  readonly face: Uint32Array;
  /** The outlines end to end, by point: loop k is of face `loopFaces[k]`, a face's outer loop before its holes. */
  readonly loopFaces: Uint32Array;
  readonly loopStarts: Uint32Array;
  readonly loopPoints: Uint32Array;
}

/** What differs between two designs. */
export interface Between {
  readonly added: readonly number[];
  readonly removed: readonly number[];
  readonly changed: readonly number[];
  /** Those of `changed` whose own faces have other corners. */
  readonly reshaped: readonly number[];
  /** The fields of the design other than its parts, and 'props' for its stored properties apart from the hull volume, which a save settles in the same bytes. */
  readonly head: readonly string[];
}

/** What following live symmetry did to some edits. */
export interface Followed {
  /** The parts rebuilt from their kept half, in the order the edits first name them. */
  readonly ran: readonly number[];
  /** The parts with live symmetry that a call's own withSymmetry left out, ascending. */
  readonly skipped: readonly number[];
  /** The parts with elements named on the far half, `all` of them or only some. */
  readonly mirrored: readonly { readonly part: number; readonly all: boolean }[];
}

/** What an answer says of live symmetry: what was followed, and the symmetry it was followed with. */
export interface Symmetric {
  readonly followed: Followed;
  readonly live: Companion['symmetry'];
}

/** What one undo step of edits runs, given the design and companion it starts on. */
export interface Step extends Symmetric {
  /** The edits as given. */
  readonly given: readonly Edit[];
  /** `given`, with elements named on a live part's far half mirrored onto its kept half. */
  readonly picked: readonly Edit[];
  /** The edits as they run in turn inside the wrappers, before the rebuild: `picked`, its point moves held at a live part's plane. */
  readonly inner: readonly Edit[];
  /** The edits to run: `picked` itself, or one edit holding `inner`, in withSymmetry, withLinked or both. */
  readonly wrapped: readonly Edit[];
}

/** How a script's edits run while it runs, so that it sees what its undo step will make. */
export interface TrialRuns {
  /** `edit` by itself on `pair`, the group's state before the rebuild, and what it did. Throws what the edit refuses, without a place in a list. */
  one(pair: Pair, edit: Edit): Pair & { readonly change: ChangeEvent };
  /**
   * The group `step` built: the state the steps kept so far and this one leave as one undo step. `last` is what those kept
   * leave, and `ahead` what the group's own edits made of it, one by one, before the rebuild. `keep` counts it among them.
   */
  build(step: Step, last: Pair, ahead: Pair): { readonly pair: Pair; keep(): void };
}

export interface ToolQuestions {
  partTable(d: Design): PartTable;
  /** Null for an id the design hasn't. */
  part(d: Design, id: number): PartFacts | null;
  /** A part's settings, what each can be, and its pads. */
  settings(d: Design, id: number): { readonly specs: readonly SettingSpec[]; readonly values: Readonly<Record<string, SettingValue>>; readonly pads: readonly Vec3[] };
  /** A part's faces, in the state it is in, and the box round them (null for none). */
  shape(d: Design, id: number): { readonly faces: number; readonly triangles: number; readonly box: { readonly min: Vec3; readonly max: Vec3 } | null };
  /** A part's welded view (draw.topology), in a state's mesh when given; null for a part or state with no faces. */
  topology(d: Design, id: number, state: number | null): Topology | null;
  /** Where live symmetry would go on a part, and whether its halves match there. */
  symmetryPlane(d: Design, id: number, axis: MirrorPlane['axis']): { readonly plane: MirrorPlane; readonly mirrored: boolean };
  /** The corners of each face the elements reach, a list a face; null for an id the design hasn't. */
  facePoints(d: Design, id: number, elements: MeshElements): readonly (readonly Vec3[])[] | null;
  /** The Sketch parts that name an image, with its path as stored, in file order. */
  sketches(d: Design): readonly { readonly part: number; readonly path: string }[];
  /** The game's own texture a palette slot shows, by its id; null for a slot with a picture of its own. */
  slotLibrary(d: Design, slot: number): number | null;
  between(a: Design, b: Design): Between;
  /** Whether a value is a design as the api gives one. */
  isDesign(x: object): x is Design;
  /** A design's size in memory, roughly, in bytes: what a script's limit on the designs it holds is counted in. */
  weight(d: Design): number;
  /** Its triangles as a script's limit counts them. */
  triangles(d: Design): number;

  // Parts against each other and against reference pictures (core-rs's api/ops/shapes.rs). Feet, in the ship's coordinates. Each refuses in words a tool can pass on.

  /** The faults where parts meet, seen from outside. With `before`, those the change from it to `now` made. `only`: between these two parts alone. */
  joins(now: Pair, before: Pair | null, only?: readonly [number, number] | null): JoinsTold;
  /** Where to look at a join from, near `near` when given; refused when the two parts don't meet. */
  joinPlace(on: Pair, a: number, b: number, near: Vec3 | null): JoinPlace;
  /** `parts` null: every Hull and Mesh part. */
  section(on: Pair, plane: PlaneAsk, parts: readonly number[] | null): ShipSection;
  /** The same as a picture, `size` pixels a side; `reference`'s outline drawn in. `colors`: each part's by name, in the section's order. */
  sectionPicture(on: Pair, plane: PlaneAsk, parts: readonly number[] | null, reference: LaidPicture | null, size: number): { readonly png: Uint8Array; readonly section: ShipSection; readonly colors: readonly string[] };
  /** Part `a` against part `b`, once for each point; with none, once, where they are nearest. */
  apart(on: Pair, a: number, b: number, points: readonly Vec3[]): readonly Apart[];
  /** `parts` null: the closed hull parts, without overlays. */
  volumes(on: Pair, parts: readonly number[] | null): PartVolumes;
  /** A loft's profiles as a drawing, and a line for each section. `spec` as addSectionLoft takes it. */
  profiles(spec: unknown, size: number): { readonly png: Uint8Array; readonly lines: readonly string[] };
  /** 2 to 4 finished pictures from left to right in one PNG, each with its title. */
  sideBySide(pictures: readonly { readonly png: Uint8Array; readonly title: string }[]): Uint8Array;
  /** A reference with lines through a place of the ship. `px`: where it is, in the reference's own pixels. */
  markPlace(picture: LaidPicture, at: Vec3, maxSide: number): { readonly png: Uint8Array; readonly px: readonly [number, number]; readonly onPicture: boolean };
  /** The camera that sees the ship as a reference shows it, at its scale. */
  referenceCamera(picture: LaidPicture): CustomView;

  /** The step of `edits` on `on`. A script's trial adds one edit at a time: `earlier` is then the step of all but the last, and the state its `inner` edits leave, so neither is worked out again. */
  step(on: Pair, edits: readonly Edit[], earlier?: { readonly step: Step | null; readonly ahead: Pair }): Step;
  trialRuns(start: Pair): TrialRuns;
  /** Edits run on a pair with no step and nothing followed: `one` edit, refused in its own words, or a list, whose refusal names the edit. A half they leave alone is the same object. */
  applied(on: Pair, edits: { readonly one: Edit } | { readonly list: readonly Edit[] }): Pair & { readonly change: ChangeEvent };

  /** Edits as one undo step, live symmetry and linked copies followed. */
  edit(doc: DesignDocument, label: string, edits: readonly Edit[], companion?: CompanionEdit): { readonly change: ChangeEvent; readonly symmetric: Symmetric };
  /** Steps made already, as one undo step. */
  applySteps(doc: DesignDocument, label: string, steps: readonly Step[], companion?: CompanionEdit): ChangeEvent;
  /** Edits worked out on the design now, with nothing followed, so that they are refused here; the function given back applies them as one undo step, on the design as it is by then. */
  prepared(doc: DesignDocument, label: string, edits: readonly Edit[]): () => ChangeEvent;
  /**
   * Takes paint layers' files into every state of the history, with no undo step: what can't be used, the textures whose sheet
   * may be older than their layers, the files that were loaded, and the marks of the states changed, before and now.
   */
  loadLayers(doc: DesignDocument, files: Readonly<Record<string, LayerBytes>>): { readonly loaded: readonly string[]; readonly trouble: readonly LayerTrouble[]; readonly older: readonly string[]; readonly became: readonly (readonly [Mark, Mark])[] };
  /** Lets a document go that nobody uses anymore, with its history: for whoever opened it. The designs it gave can still be read. */
  close(doc: DesignDocument): void;
}

export const questions: ToolQuestions = overRust;
