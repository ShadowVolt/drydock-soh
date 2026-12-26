// SPDX-License-Identifier: MIT
// EDIT_DOCS' rows for the detail tools (tables.ts): slideElements and knifeCut, and moveElements' falloff
// (rust/src/build/hull/{slide,knife,falloff}.rs read their arguments; DETAIL.md there).
import type { EditDoc, ParamSchema as S } from './types/api';

/** Whether Claude is told of these. One that is false is in the api alone, and no tool names it (packages/tools/src/tools/edits.ts). */
export const DETAIL_WRITTEN: Readonly<Record<DetailOp | 'falloff', boolean>> = Object.freeze({ falloff: true, slideElements: true, knifeCut: true });

export type DetailOp = 'slideElements' | 'knifeCut';

/** An object of exactly these fields, `optional` ones aside. */
const object = (properties: Readonly<Record<string, S>>, description: string, optional: readonly string[] = []): S => ({
  type: 'object',
  properties,
  required: Object.keys(properties).filter((k) => !optional.includes(k)),
  additionalProperties: false,
  description,
});
const point = (description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description, 'x-unit': 'ft' });
const direction = (description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description });
const flag = (description: string): S => ({ type: 'boolean', description });
const EDGE: S = {
  anyOf: [
    object({ a: point('one corner [x, y, z], within 0.003 mm of a corner of the part'), b: point('the other corner [x, y, z]') }, 'its two corners'),
    object({ near: point('a point [x, y, z]; the edge nearest it is used') }, 'a point by it'),
  ],
  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
};

const FALLOFF: S = object(
  {
    reach: { type: 'number', minimum: 0, description: 'how far from the points named a point still moves, in feet; 0 moves only those', 'x-unit': 'ft' },
    shape: { enum: ['smooth', 'sphere', 'root', 'sharp', 'linear', 'constant'], description: "how the move fades with the distance; 'smooth' by default, 'constant' moves all in reach alike" },
    connected: flag('true measures the distance over the surface, so a surface close by that is not connected stays; false by default'),
  },
  'proportional editing: points around the ones named move too, less the farther away they are',
  ['shape', 'connected'],
);

/** What moveElements' options have beside the rest. */
export const MOVE_FALLOFF: Readonly<Record<string, S>> = DETAIL_WRITTEN.falloff ? { falloff: FALLOFF } : {};

export const DETAIL_DOCS: Readonly<Record<DetailOp, EditDoc>> = {
  slideElements: {
    summary: 'Slides points along an edge, or edges along the faces beside them, on a Hull or Mesh part. The texture stays in place. Use it to shift a loop without changing the shape of flat sides.',
    params: {
      elements: {
        anyOf: [
          object({ points: { type: 'array', items: point('a corner [x, y, z], within 0.003 mm of a corner of the part'), minItems: 1, description: 'the points' } }, 'points by position; each slides along one of its edges'),
          object({ edges: { type: 'array', items: EDGE, minItems: 1, description: 'the edges' } }, 'edges in one line or loop, or several; they may not fork'),
        ],
        description: 'what slides: { points: [[x, y, z], ...] } or { edges: [edge, ...] }',
      },
      opts: object(
        {
          factor: { type: 'number', description: 'how far each point goes, as a share of the way to the end of its rail: 0 stays, 0.5 is halfway, 1 is the next point. Edges go to the other side below 0' },
          side: direction('a direction [x, y, z]: points take the edge that runs most this way, and edges go this way with a factor above 0. Give it, or the core picks'),
          even: flag('edges: true puts every point as far from the end of its rail, in feet, as the first one named is from its own, so the loop takes the shape of the loop on the side of a factor above 0. Points: true moves each as far as the first. False by default'),
          flip: flag('with even: true takes the shape of the loop on the other side. Points: each stops as far from its end as the first'),
          clamp: flag('true (the default) stops points at the end of their rail; false lets them go past it'),
          clip: {
            type: 'array',
            items: object({ axis: { enum: ['x', 'y', 'z'], description: 'square to the plane' }, at: { type: 'number', description: 'where the plane crosses the axis, feet; 0 by default', 'x-unit': 'ft' } }, 'a plane', ['axis', 'at']),
            description: 'planes whose points stay on them; live symmetry adds its own',
          },
        },
        'how far, and which way',
        ['side', 'even', 'flip', 'clamp', 'clip'],
      ),
    },
  },
  knifeCut: {
    summary: "Cuts lines into the faces of a Hull or Mesh part, as seen from a point or along a direction (with optional projection from 3D points). The shape stays as it is. A closed line makes a face of its own, ready for inset or push-pull: a hatch, panel or window outline.",
    params: {
      cut: object(
        {
          lines: {
            type: 'array',
            minItems: 1,
            items: {
              anyOf: (['eye', 'along'] as const).map((from) =>
                object(
                  {
                    points: { type: 'array', items: point('a point [x, y, z]'), minItems: 2, description: 'the points in order, on the surface within 3 mm (or anywhere in 3D space when project is true); end with the first one to close the line' },
                    [from]: from === 'eye' ? point('the point [x, y, z] the line is seen from, outside the part') : direction('the direction [x, y, z] a flat view looks in, toward the part'),
                    project: flag('true projects off-surface points onto the surface from eye or along direction before cutting; false by default'),
                  },
                  from === 'eye' ? 'a line seen from a point' : 'a line seen in a flat view',
                  ['project'],
                ),
              ),
              description: 'a line: between two of its points it follows the surface that is seen',
            },
            description: 'the lines',
          },
        },
        'the lines to cut',
      ),
    },
  },
};
