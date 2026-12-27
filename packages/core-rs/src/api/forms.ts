// SPDX-License-Identifier: MIT
// Parts that keep what they were drawn with: a hull's form its cross-sections (rust/src/build/hull/forms.rs, bodies.rs). First the edits, each a builder that makes `{ op, args }` and changes nothing, then the questions, which
// Rust answers (rust/src/api/forms.rs). Rust alone has them.
import { ask } from './core';
import { edit } from './plain';
import type { Companion, Design, Edit, EditDoc, EditOp, Face, Mat4, ParamSchema as S, Vec3 } from './types/api';
import type { Drawing, FormShape, PlacesOn } from './types/companion/drawings';
import type { RoomRef } from './types/interior';

// ------------------------------------------------------------------ the edits

export interface NewFormOptions {
  /** 'Hull' when left out. */
  readonly type?: 'Hull' | 'Mesh' | 'Window';
  readonly group?: string;
  /** A linked mirrored copy across the ship's middle, which follows every change. */
  readonly bothSides?: boolean;
  /** One flat color with no texture, as addPartOfType's; a Hull has it when left out, and is on the hull material with false. */
  readonly flatColor?: boolean;
  /**
   * What the sections' places are: the form's corners, as when left out, or with 'edge' where its rounded edge passes. A round corner's edge lies inside the
   * corner, so with 'edge' the corners are moved out until it passes there, and those are what the part keeps.
   */
  readonly placesOn?: PlacesOn;
}
/**
 * Edit addForm(shape, opts?): a new Hull or Mesh part from drawn sections, which it keeps. addSectionLoft along an axis makes such a form too. `placesOn`
 * 'edge' takes the places for where the rounded edge passes, not for the corners.
 */
export function addForm(shape: FormShape, opts?: NewFormOptions): Edit {
  return edit('addForm', shape, opts);
}

/**
 * Edit setForm(part, shape, opts?): changes the sections a form was drawn with and makes it again in place. What stands on it goes along, its paint
 * stays with its faces, its doors and windows are cut where their rooms have them, and its cuts and slices are made again; the notes name what couldn't
 * follow. `bothSides` makes the linked mirrored copy, or takes it away, each with what stands on the form; left out, it is as it was. What an edit
 * puts onto a form that is on both sides goes onto the other side in the same step. On a part shaped by hand since, that is
 * lost: ask first (formState). For a linked copy the shape is given as that copy has it (drawingOf). `placesOn` is as in addForm; a shape read back from
 * the part has its corners, so it goes back without it.
 */
export function setForm(part: number, shape: FormShape, opts?: { readonly bothSides?: boolean; readonly placesOn?: PlacesOn }): Edit {
  return edit('setForm', part, shape, opts);
}

/** Edit redraw(part): makes a form from its sections again, or a body from its points, lines and areas. What was done to it by hand is lost; cuts, slices, plates, doors and windows stay. */
export function redraw(part: number): Edit {
  return edit('redraw', part);
}

/** Edit setStandsOn(part, on): what a part goes along with: a form's id, 'none' for nothing, or null for the form it touches, as for every part at first. A form stands on another only when it is set, and never in a circle. */
export function setStandsOn(part: number, on: number | 'none' | null): Edit {
  return edit('setStandsOn', part, on);
}

/**
 * Edit setBothSides(part, on): puts a Hull or Mesh part of any make on both sides of the ship, as a linked copy that is its mirror image across the middle and
 * follows every change and every move; false takes the other one away. Each goes with what stands on it. Live symmetry to port and starboard goes off, and a mirrored
 * copy that was moved elsewhere comes back in place of a second one. Refused for a part that reaches over the middle.
 */
export function setBothSides(part: number, on: boolean): Edit {
  return edit('setBothSides', part, on);
}

const object = (properties: Readonly<Record<string, S>>, description: string, optional: readonly string[] = []): S => ({
  type: 'object', properties, required: Object.keys(properties).filter((k) => !optional.includes(k)), additionalProperties: false, description,
});
const numbers = (n: number, description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: n, maxItems: n, description });
const list = (items: S, description: string): S => ({ type: 'array', items, description });
const flag = (description: string): S => ({ type: 'boolean', description });

const SECTION: S = object(
  { id: { type: 'string', description: 'its own among them' }, at: { type: 'number', description: 'where it is along the axis, feet' }, places: list(numbers(3, '[x, y, z]'), 'where each corner is, in its own frame'), radii: list({ type: 'number', minimum: 0 }, 'a radius for each corner, 0 for a sharp one. A corner that is round in any section adds four points in every section, eight on a half') },
  'a section',
);
const HOLE: S = object(
  {
    id: { type: 'string', description: 'unique id for this hole' },
    mode: { enum: ['follow', 'custom'], description: 'follow insets outer rings by thickness; custom uses its own lockstep sections' },
    thickness: { type: 'number', minimum: 0, description: 'wall thickness (follow) or recessed back-wall thickness at closed Start/End cap, feet' },
    corners: list({ type: 'string' }, 'corner ids for custom holes'),
    half: flag('mirror centerline holes as one loop or off-center holes as a twin-bore pair'),
    sections: list(SECTION, 'lockstep sections matching outer section count and at stations for custom holes'),
  },
  'an inner hole loop',
  ['corners', 'half', 'sections'],
);
const SHAPE: S = object(
  {
    axis: { enum: ['x', 'y', 'z'], description: 'which way the sections stand one after the other, in its own frame' },
    frame: numbers(16, 'from its own frame to the ship: 16 numbers, a 4x4 matrix row by row'),
    corners: list({ type: 'string' }, 'the ids of the corners all sections share, in order round them'),
    half: flag('drawn on one side alone, mirrored across the middle of its own frame'),
    sections: list(SECTION, 'two or more, in order; two in one place are a step, and one that goes back makes a dish. A form can have 8,192 points in all and 512 a section; a smooth form counts each section four times'),
    smooth: flag('a curve through all sections; false: straight from one to the next'),
    ends: { enum: ['both', 'start', 'end', 'none'], description: 'which ends are closed' },
    holes: list(HOLE, 'optional inner holes for hollow tubes, twin-bore pairs, or recessed pockets'),
  },
  'the form',
  ['holes'],
);
const PLACES_ON: S = {
  enum: ['corners', 'edge'],
  description: "what the sections' places are: the corners, the default, or 'edge' for where the rounded edge passes, which lies inside a round corner; the corners are then moved out to fit. A hole's corners stay as given",
};
export type FormOp = Extract<EditOp, 'addForm' | 'setForm' | 'redraw' | 'setStandsOn' | 'setBothSides'>;
export const FORM_DOCS: Readonly<Record<FormOp, EditDoc>> = {
  addForm: {
    summary: 'Makes a hull form from drawn sections that stay open to change. addSectionLoft along an axis does so from profiles.',
    params: {
      shape: SHAPE,
      opts: object({ type: { enum: ['Hull', 'Mesh', 'Window'], description: "the new part's type; 'Hull' by default" }, group: { type: 'string', description: "the new part's group" }, bothSides: flag('a linked mirrored copy on the other side of the ship'), flatColor: flag('one flat color with no texture, which takes no slot'), placesOn: PLACES_ON }, 'options', ['type', 'group', 'bothSides', 'flatColor', 'placesOn']),
    },
  },
  setForm: {
    summary: 'Changes the sections of a hull form in place. What stands on it goes along, and its paint, doors and cuts stay.',
    params: { shape: SHAPE, opts: object({ bothSides: flag('make the linked mirrored copy, or take it away'), placesOn: PLACES_ON }, 'options', ['bothSides', 'placesOn']) },
  },
  redraw: { summary: 'Makes a part from its drawn sections, or from its points, edges and faces, again. What was shaped by hand since is lost.', params: {} },
  setStandsOn: {
    summary: 'Sets which hull form a part goes along with when the form changes.',
    params: { on: { anyOf: [{ type: 'integer', minimum: 0 }, { enum: ['none'] }, { type: 'null' }], description: "the form's part id, 'none', or null for the form it touches" } },
  },
  setBothSides: {
    summary: 'Puts a Hull or Mesh part on both sides of the ship: a linked mirrored copy across the middle follows every change and move. false takes the other one away.',
    params: { on: flag('true for both sides, false for this one alone') },
  },
};

// ------------------------------------------------------------------ the questions

/** A part's drawing: `part` has it, the part asked for or a linked copy of it, and `matrix` leads from that one to the part asked for. */
export interface DrawingOf {
  readonly part: number;
  readonly drawing: Drawing;
  readonly matrix: Mat4;
}
/** drawingOf(companion, part): what a part was drawn with, a form's sections, a piece's outline or a body's points, lines and areas; null for a part that wasn't drawn. */
export function drawingOf(c: Companion, part: number): DrawingOf | null {
  return ask('drawingOf', [c, part]);
}

/** formState(design, companion, part): whether a form is as its sections have it, or a body as its lines have it ('drawn'), or was shaped by hand or changed elsewhere since ('byHand'); null for a part with neither. Cuts, slices, plates, doors and windows don't count. */
export function formState(d: Design, c: Companion, part: number): 'drawn' | 'byHand' | null {
  return ask('formState', [d, c, part]);
}

/** formFaces(shape): the faces a drawn form has, in the ship, before anything is cut from it. */
export function formFaces(shape: FormShape): readonly Face[] {
  return ask('formFaces', [shape]);
}

/** What stands on a form: how many closed bodies, by what they look like, and the parts they are of. */
export interface StandsOnForm {
  readonly plates: number;
  /** In a row of three or more alike. */
  readonly ribs: number;
  readonly others: number;
  readonly parts: readonly number[];
}
/** standsOn(design, companion, form): what stands on a form and goes along when it changes. */
export function standsOn(d: Design, c: Companion, form: number): StandsOnForm {
  return ask('standsOn', [d, c, form]);
}

