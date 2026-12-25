// SPDX-License-Identifier: MIT
// EDIT_DOCS' rows for smoothing by hand (tables.ts): shadeFaces and markEdges
// (rust/src/build/hull/shade.rs reads their arguments).
import type { EditDoc, ParamSchema as S } from './types/api';

/** An object of exactly these fields, `optional` ones aside. */
const object = (properties: Readonly<Record<string, S>>, description: string, optional: readonly string[] = []): S => ({
  type: 'object',
  properties,
  required: Object.keys(properties).filter((k) => !optional.includes(k)),
  additionalProperties: false,
  description,
});
const point = (description: string): S => ({ type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description, 'x-unit': 'ft' });
const FACE: S = { type: 'integer', minimum: 0, description: 'a face number' };
const faces = (description: string): S => ({ type: 'array', items: FACE, minItems: 1, description });

const FACE_FORMS: readonly S[] = [
  object({ faces: faces('the faces') }, 'faces by number; a number takes the whole face'),
  object(
    {
      seed: { ...FACE, description: 'the face number to start from' },
      maxAngleDeg: { type: 'number', exclusiveMinimum: 0, maximum: 180, description: 'the most two neighboring faces may bend and still join, degrees; 20 by default', 'x-unit': 'deg' },
    },
    'the faces reached from one face across gentle bends',
    ['maxAngleDeg'],
  ),
  object({ box: { type: 'array', items: point('a corner [x, y, z]'), minItems: 2, maxItems: 2, description: 'the low corner, then the high corner' } }, 'the faces wholly inside a box'),
  object(
    {
      like: { anyOf: [FACE, faces('faces; any face alike to one of them is picked')], description: 'the face or faces to match; they are picked too' },
      by: { enum: ['paint', 'material', 'attributes'], description: "'paint': the same paint color and its amount; 'material': the same palette slot shown; 'attributes': every setting the face stores" },
    },
    'the faces alike to some faces, by paint, material or every setting',
  ),
];
const EDGE: S = {
  anyOf: [
    object({ a: point('one corner [x, y, z], within 0.003 mm of a corner of the part'), b: point('the other corner [x, y, z]') }, 'its two corners'),
    object({ near: point('a point [x, y, z]; the edge nearest it is used') }, 'a point by it'),
  ],
  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
};

export type SmoothingOp = 'shadeFaces' | 'markEdges';

export const SMOOTHING_DOCS: Readonly<Record<SmoothingOp, EditDoc>> = {
  shadeFaces: {
    summary: "Shades faces of a Hull or Mesh part smooth or flat (Blender's Shade Smooth and Shade Flat). Only normals change. For whole parts by an angle, use smoothParts.",
    params: {
      elements: {
        anyOf: FACE_FORMS,
        description: 'the faces: { faces: [i, ...] }, { seed, maxAngleDeg? }, { box: [low, high] } or { like, by }. Smooth joins them over the edges between them, so name the faces on both sides of an edge; edges to other faces keep their look',
      },
      opts: object(
        { how: { enum: ['smooth', 'flat'], description: "'smooth': lit as one surface, but for edges marked sharp between faces that are smooth already; 'flat': each face lit by itself" } },
        'how to shade them',
      ),
    },
  },
  markEdges: {
    summary: "Makes edges of a Hull or Mesh part sharp or smooth (Blender's Mark Sharp and Clear Sharp). Only normals change, and later edits keep the marks however far an edge bends.",
    params: {
      elements: {
        anyOf: [
          object({ points: { type: 'array', items: point('a corner [x, y, z], within 0.003 mm of a corner of the part'), minItems: 1, description: 'the points' } }, 'points by position: the edges between them'),
          object({ edges: { type: 'array', items: EDGE, minItems: 1, description: 'the edges' } }, 'edges'),
          ...FACE_FORMS,
        ],
        description: 'the edges: { edges: [edge, ...] }, { points: [[x, y, z], ...] } for the edges between them, or faces for all their edges. Mark a whole line at once: a sharp edge shows only where the line reaches another sharp edge, an open edge or its own start',
      },
      opts: object(
        { how: { enum: ['sharp', 'smooth'], description: "'sharp': the light breaks at the edge; 'smooth': it runs on over it. An edge between two faces in one plane can't keep a sharp mark, and the note counts those" } },
        'how to mark them',
      ),
    },
  },
};
