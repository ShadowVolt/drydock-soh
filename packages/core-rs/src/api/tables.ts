// SPDX-License-Identifier: MIT
// The api's long tables and texts, apart from constants.ts so that a bundle that reads none of them holds none. The same
// rules.
import { DETAIL_DOCS, DETAIL_WRITTEN, MOVE_FALLOFF, type DetailOp } from './detail-docs';
import { BODY_DOCS } from './bodies';
import { FORM_DOCS } from './forms';
import { GEAR_DOCS } from './gear';
import { GROUP_DOCS } from './groups';
import { HAND_DOCS } from './hands';
import { LAYER_SCREEN, LAYER_TEXT, SHEET_DOCS } from './sheets';
import { INTERIOR_DOCS } from './interior-docs';
import { SMOOTHING_DOCS } from './smoothing-docs';
import { TURRET_DOCS } from './turret';
import { freeze } from './plain';
import type { EditDoc, EditOp, EditParam, ParamSchema, TextureKind } from './types/api';
import type { ProblemIdInfo } from './types/checks/catalogue';
import type { GuideStep as CoreGuideStep } from './types/knowledge/guide';
import type { PartReference as CorePartReference } from './types/knowledge/parts';
import type { LibraryTexture, TextureTechnique } from './types/knowledge/textures';

/** The interior's edits, which a wrapper runs as it does the others. */
const INTERIOR_OPS: readonly string[] = Object.keys(INTERIOR_DOCS);
/** Smoothing by hand, as the interior's. */
const SMOOTHING_OPS: readonly string[] = Object.keys(SMOOTHING_DOCS);
/** The detail tools that are written. */
const DETAIL_OPS: readonly string[] = (Object.keys(DETAIL_DOCS) as DetailOp[]).filter((op) => DETAIL_WRITTEN[op]);
const GROUP_OPS: readonly string[] = Object.keys(GROUP_DOCS);
/** Rooms by hand, as the interior's. */
const HAND_OPS: readonly string[] = Object.keys(HAND_DOCS);
const GEAR_OPS: readonly string[] = Object.keys(GEAR_DOCS);
const FORM_OPS: readonly string[] = Object.keys(FORM_DOCS);
const BODY_OPS: readonly string[] = Object.keys(BODY_DOCS);
const TURRET_OPS: readonly string[] = Object.keys(TURRET_DOCS);
const SHEET_OPS: readonly string[] = Object.keys(SHEET_DOCS);

/** The forms that name faces of a part, for the edits that take faces alone. */
const FACE_FORMS: readonly ParamSchema[] = [
  {
    type: 'object',
    properties: {
      faces: {
        type: 'array',
        items: { type: 'integer', minimum: 0, description: 'a face number' },
        minItems: 1,
        description: 'the faces',
      },
    },
    required: ['faces'],
    additionalProperties: false,
    description: 'faces by number; a number takes the whole face',
  },
  {
    type: 'object',
    properties: {
      seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
      maxAngleDeg: {
        type: 'number',
        exclusiveMinimum: 0,
        maximum: 180,
        description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
      },
    },
    required: ['seed'],
    additionalProperties: false,
    description: 'the faces reached from one face across gentle bends',
  },
  {
    type: 'object',
    properties: {
      box: {
        type: 'array',
        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]' },
        minItems: 2,
        maxItems: 2,
        description: 'the low corner, then the high corner',
      },
    },
    required: ['box'],
    additionalProperties: false,
    description: 'the faces wholly inside a box',
  },
  {
    type: 'object',
    properties: {
      like: {
        anyOf: [
          { type: 'integer', minimum: 0, description: 'a face number' },
          {
            type: 'array',
            items: { type: 'integer', minimum: 0, description: 'a face number' },
            minItems: 1,
            description: 'faces; any face alike to one of them is picked',
          },
        ],
        description: 'the face or faces to match; they are picked too',
      },
      by: {
        enum: ['paint', 'material', 'attributes'],
        description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
      },
    },
    required: ['like', 'by'],
    additionalProperties: false,
    description: 'the faces alike to some faces, by paint, material or every setting',
  },
];

/**
 * Each edit for a caller that sees only JSON (a model calling tools): a one-line summary, and the JSON schema of each
 * argument of kind object, any or part in EDIT_SIGNATURES, with the names, types and required flags the edit reads, and
 * additionalProperties false where the edit refuses other names. Frozen plain data, written beside the builders
 * (api/edit-docs.ts). Bytes (face attributes, palette images, model files) can't be carried in JSON; their schemas say so.
 * The hull tools' lengths and angles carry `x-unit` ('ft' or 'deg') for a form; a tool schema for a model leaves `x-` keys out.
 */
export const EDIT_DOCS: Readonly<Record<EditOp, EditDoc>> = freeze({
  addPart: {
    summary: 'Adds a whole part under a free id. Its fields are bytes; with only JSON, use add_part_of_type or duplicate_part.',
    params: {
      part: {
        type: 'object',
        properties: {
          id: { type: 'integer', minimum: 0, maximum: 65535, description: 'its id, which must be free' },
          type: { type: 'integer', description: 'its part type number' },
          header: {
            type: 'object',
            properties: {
              bits: { type: 'integer', description: 'hide, lock, omit and seal flags' },
              version: { type: 'integer', description: 'the part version' },
              longBits: { type: 'boolean', description: 'stored with the long header' },
              archId: { type: 'integer', description: 'architect id' },
              steamId: {
                anyOf: [{ type: 'integer', minimum: 0 }, { type: 'string', pattern: '^[0-9]+$' }],
                description: "the architect's account id: a whole number or its digits",
              },
              archName: { anyOf: [{ type: 'string' }, { type: 'null' }], description: "the architect's name, or null" },
              group: { anyOf: [{ type: 'string' }, { type: 'null' }], description: 'its group name, or null' },
            },
            required: ['bits', 'version', 'longBits', 'archId', 'steamId', 'archName', 'group'],
            description: "the part's header",
          },
          readVersion: { type: 'integer', description: 'the part version its bytes were read at; left out for a new part' },
          kind: { enum: ['list', 'quad', 'state', 'path'], description: 'where it keeps its geometry' },
          faces: {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                tris: {
                  type: 'array',
                  items: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        pos: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its position [x, y, z], feet' },
                        uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                        normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                        extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                      },
                      required: ['pos', 'uv', 'normal', 'extra'],
                      description: 'a triangle corner',
                    },
                    minItems: 3,
                    maxItems: 3,
                    description: 'three corners',
                  },
                  description: 'its triangles',
                },
                edges: {
                  type: 'array',
                  items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                  description: "a polygon's edges; empty for a triangle or a quad",
                },
                group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
              },
              required: ['type', 'attr', 'tris', 'edges'],
              description: 'a face as the shape builders (box, mesh, loft, ...) make it',
            },
            description: 'its faces',
          },
          suffix: { description: "its type-specific fields (bytes, a Uint8Array; JSON can't carry them)" },
          body: {
            anyOf: [{ description: "its body (bytes, a Uint8Array; JSON can't carry them)" }, { type: 'null' }],
            description: 'its body bytes (a Uint8Array) for a state or path part, else null',
          },
        },
        required: ['id', 'type', 'header', 'kind', 'faces', 'suffix', 'body'],
        description: 'a whole part, as newPart or getPart gives it',
      },
    },
  },
  deletePart: { summary: 'Deletes a part; refused while another part, a bay or an FTL list still names it.', params: {} },
  duplicatePart: { summary: 'Copies a part, moved by the matrix.', params: {} },
  duplicateLinked: { summary: 'duplicatePart, linked: an edit to either Hull or Mesh part changes both.', params: {} },
  transformParts: { summary: 'Moves, turns or scales parts.', params: {} },
  transformDesign: { summary: 'Moves, turns or scales the whole design, doors and references included.', params: {} },
  moveTurretPiece: {
    summary: "Moves one piece of a turret by a matrix; the gunner screen or place brings the turret's set.",
    params: {
      piece: {
        enum: ['base', 'gun', 'screen', 'gunner'],
        description: "'base', 'gun' (with muzzle and sight), 'screen' (gunner's) or 'gunner' (place and facing)",
      },
    },
  },
  setPartSettings: {
    summary: "Changes a part's settings by name; a choice takes its number.",
    params: {
      values: {
        type: 'object',
        additionalProperties: {
          anyOf: [{ type: 'number' }, { type: 'boolean' }, { type: 'string' }, { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 }],
          description: 'number, boolean, text or [x, y, z] (point, or color 0 to 1)',
        },
        description: "settings by name, as settingSpecs or partReference lists them for the part's type (or the game's field name, with or without m_); a choice takes its number. A name the part does not have is refused.",
      },
    },
  },
  setPartState: { summary: 'Puts a door, gear or lift in a state (door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted).', params: {} },
  setPartFlags: {
    summary: "Hides, shows, locks or unlocks parts with the game's own designer flags. Hidden: not drawn or snapped to. Locked: Drydock won't pick it, the game's designer won't change it. Checks, volume and Finalize still count them.",
    params: {
      flags: {
        type: 'object',
        properties: {
          hidden: { type: 'boolean', description: 'true hides the parts, false shows them' },
          locked: { type: 'boolean', description: 'true locks the parts, false unlocks them' },
        },
        additionalProperties: false,
        description: 'the flags to set: true sets one, false clears it; give either or both',
      },
    },
  },
  setPathEnds: {
    summary: "Moves a path's or fence's two ends.",
    params: {
      ends: {
        type: 'array',
        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' },
        minItems: 2,
        maxItems: 2,
        description: 'the two ends [from, to]',
      },
    },
  },
  setOperatorPlace: {
    summary: "Moves or turns a station's operator or turret's gunner.",
    params: {
      place: {
        type: 'object',
        properties: {
          at: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: "the operator's place [x, y, z]: a seated one's hips, a standing one's feet",
          },
          facing: {
            anyOf: [
              { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a direction [x, y, z] along the floor' },
              { const: 'screen' },
            ],
            description: "a direction to face, stored a meter out and leveled; or 'screen' to face the screen",
          },
        },
        additionalProperties: false,
        description: 'where the operator is and the way they face; either or both',
      },
    },
  },
  setFaceAttributes: {
    summary: 'Sets paint, texture slot, theme color, shine, glow or opacity on faces. A face number takes its whole joined face.',
    params: {
      patch: {
        type: 'object',
        properties: {
          colorTheme: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a theme color index, 0 to 255' },
          texIndex: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'the palette slot (0 to 14 in a design)' },
          surfaceEffect: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a surface effect, 0 to 255' },
          opacity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (invisible) to 1 (opaque)' },
          reflectivity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'reflectivity' },
          selfIllumination: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (lit by the room) to 1 (shown at its own brightness)' },
          shine: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'shine' },
          paint: {
            anyOf: [
              {
                type: 'object',
                properties: {
                  spec: { type: 'integer', minimum: -128, maximum: 127, description: '1 for RGB' },
                  a: { type: 'integer', minimum: 0, maximum: 65535, description: 'alpha, 0 to 65535' },
                  r: { type: 'integer', minimum: 0, maximum: 65535, description: 'red, 0 to 65535' },
                  g: { type: 'integer', minimum: 0, maximum: 65535, description: 'green, 0 to 65535' },
                  b: { type: 'integer', minimum: 0, maximum: 65535, description: 'blue, 0 to 65535' },
                  pad: { type: 'integer', minimum: 0, maximum: 65535, description: '0' },
                },
                required: ['spec', 'a', 'r', 'g', 'b', 'pad'],
                description: 'a color as the file stores it',
              },
              { type: 'null' },
            ],
            description: 'a paint color as the file stores it',
          },
        },
        additionalProperties: false,
        description: 'the attributes to set; null clears one',
      },
      opts: {
        type: 'object',
        properties: {
          state: {
            anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
            description: "a state, or 'all' (default)",
          },
        },
        description: 'which state',
      },
    },
  },
  replaceGeometry: {
    summary: 'New faces for a part or one of its states.',
    params: {
      faces: {
        anyOf: [
          {
            type: 'object',
            properties: {
              shapes: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    shape: {
                      enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'sectionLoft', 'twisted'],
                      description: 'the builder',
                    },
                    args: {
                      type: 'array',
                      description: "its arguments in order (points are [x, y, z] in feet): box(min, max); wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height; cylinder(c, r, h, segments?, opts?): about +z, its base centered on c; cone(c, r, h, segments?, opts?); sphere(c, r, segments?, rings?, opts?); capsule(c, r, h, segments?, opts?): its bottom pole at c; torus(c, R, r, segments?, sides?, opts?); extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default); loft(sections, axis?, opts?): sections [{ profile, at }, ...]; revolve(profile, axis, segments?, sweepDeg?, opts?); mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside; sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec; twisted(a, b, depth, steps?): the twisted face between edges a [p, q, ...] and b, point to point, as a solid depth feet deep behind it",
                    },
                  },
                  required: ['shape', 'args'],
                  additionalProperties: false,
                  description: 'one shape',
                },
                minItems: 1,
                description: 'the shapes; their faces follow one another in this order',
              },
            },
            required: ['shapes'],
            additionalProperties: false,
            description: "faces made by the api's shape builders, for a caller with only JSON",
          },
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                tris: {
                  type: 'array',
                  items: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        pos: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its position [x, y, z], feet' },
                        uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                        normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                        extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                      },
                      required: ['pos', 'uv', 'normal', 'extra'],
                      description: 'a triangle corner',
                    },
                    minItems: 3,
                    maxItems: 3,
                    description: 'three corners',
                  },
                  description: 'its triangles',
                },
                edges: {
                  type: 'array',
                  items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                  description: "a polygon's edges; empty for a triangle or a quad",
                },
                group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
              },
              required: ['type', 'attr', 'tris', 'edges'],
              description: 'a face as the shape builders (box, mesh, loft, ...) make it',
            },
            description: 'faces as the shape builders return them (their bytes need a host that can pass bytes)',
          },
        ],
        description: "the faces: { shapes: [{ shape: 'box', args: [[x, y, z], [x, y, z]] }, ...] }, or faces as the shape builders return them",
      },
      opts: {
        type: 'object',
        properties: {
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        description: 'which state',
      },
    },
  },
  smoothParts: {
    summary: "Smooths parts' normals; edges sharper than the crease angle stay sharp.",
    params: {
      opts: {
        type: 'object',
        properties: {
          creaseDeg: { type: 'number', minimum: 0, maximum: 180, description: 'degrees, 40 by default' },
          keepFlat: { type: 'boolean', description: 'a flat field much larger than what it bends into keeps its own light; off by default' },
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        description: 'how to smooth',
      },
    },
  },
  flattenParts: {
    summary: "Makes parts' faces show their facets.",
    params: {
      opts: {
        type: 'object',
        properties: {
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        description: 'which state',
      },
    },
  },
  projectPartUV: {
    summary: 'Projects texture onto parts, planar, cylindrical or spherical.',
    params: {
      opts: {
        type: 'object',
        properties: {
          size: { type: 'number', description: 'feet per tile; needed for planar, cylindrical' },
          reps: { type: 'integer', minimum: 0, maximum: 65535, description: 'per turn; 10 by default' },
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        description: 'the projection',
      },
    },
  },
  importMesh: {
    summary: 'Imports a model file (OBJ, STL, glTF or GLB) as Hull or Mesh parts.',
    params: {
      data: { description: "the model file's bytes (bytes, a Uint8Array; JSON can't carry them)" },
      opts: {
        type: 'object',
        properties: {
          format: { enum: ['obj', 'stl', 'gltf', 'glb'], description: "the file's format" },
          unitsToFeet: { type: 'number', exclusiveMinimum: 0, description: 'feet per file unit: 3.28083989501312 for meters, 1 for feet' },
          upAxis: { enum: ['y', 'z'], description: "the file's up axis; 'y' is turned to the game's z" },
          target: { enum: ['hull', 'mesh'], description: "'hull' makes Hull parts, which block walking; 'mesh' makes Mesh parts, which don't" },
          splitComponents: { type: 'boolean', description: 'one part per connected piece' },
          creaseDeg: { type: 'number', minimum: 0, maximum: 180, description: 'the crease angle for smoothing, 0 to 180; 40 by default' },
          orient: { enum: ['keep', 'outward', 'file'], description: "how faces are turned: 'keep' (the default), 'outward' or 'file'" },
          materials: { type: 'object', additionalProperties: { type: 'integer', minimum: 0, maximum: 14 }, description: 'material name to palette slot, 0 to 14' },
          materialAttributes: {
            type: 'object',
            additionalProperties: {
              type: 'object',
              properties: {
                selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 to 1' },
                opacity: { type: 'number', minimum: 0, maximum: 1, description: '0 to 1' },
              },
              additionalProperties: false,
              description: "a material's face attributes",
            },
            description: 'material name to the self-illumination and opacity its faces take',
          },
          group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" },
          normals: { enum: ['smooth', 'file'], description: "'smooth' (the default) or the file's own normals" },
          glow: { type: 'boolean', description: "glTF's COLOR_0 becomes each corner's glow" },
          offset: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: "where the file's origin lands [x, y, z], feet: added to every corner after the units and the up axis",
          },
        },
        required: ['format', 'unitsToFeet', 'upAxis', 'target'],
        additionalProperties: false,
        description: 'how to read the file',
      },
    },
  },
  setDesignProperties: {
    summary: "Changes the game's Design Properties: name, description, structure, streamlining and more.",
    params: {
      patch: {
        type: 'object',
        properties: {
          name: { anyOf: [{ type: 'string' }, { type: 'null' }], description: 'the name: at most 30 characters, single spaces, none of / \\ : ! | % < > &' },
          description: { anyOf: [{ type: 'string' }, { type: 'null' }], description: 'the description, as plain text (lines and all) or an HTML document' },
          structure: { anyOf: [{ type: 'string' }, { type: 'integer' }], description: 'Starship (1): needs an Engineer station with an FTL drive that has volume, or Finalize refuses it; Spaceship (2): for a ship with no FTL drive; Station (4): spawns in orbit and stays there, for minimal maneuver drives' },
          streamlining: { anyOf: [{ type: 'string' }, { type: 'integer' }], description: "how the hull stands air and liquid; each step adds a tenth of the plain hull's mass and hits. Speeds are the safe ones in a home world's air (50%). Unstreamlined (0): 152 m/s; water takes 2% of its hits a second, and very dense air (many gas giants, never a livable world) destroys it in about ten seconds. Atmospheric (1), what new ships start with: 215 m/s, safe in any density; water takes 2% a minute. Sea Surface (2): 240 m/s; floating costs 1% an hour, more than 3 m down 2% a minute. Submersible (3): 263 m/s; 1% an hour at any depth" },
          landingOrientation: { anyOf: [{ type: 'string' }, { type: 'integer' }], description: 'how a ship (not a station) stands when it lands: Belly (0), with +z up, or Tail (1), with +y up' },
          orbitOrientation: { anyOf: [{ type: 'string' }, { type: 'integer' }], description: 'which way a Station is turned when it is put in orbit: Random (0), Upright (1), Upside Down (2), Nose Down (3), Tail Down (4), Port Side Down (5) or Starboard Side Down (6)' },
          props: { type: 'object', description: "any of the design's properties, by the game's field names" },
        },
        additionalProperties: false,
        description: 'what to change',
      },
    },
  },
  setPaletteSlot: {
    summary: 'Sets a palette slot (0 to 14) to a library id or PNG.',
    params: {
      slot: {
        type: 'object',
        properties: {
          texLibId: { type: 'integer', minimum: 0, maximum: 65535, description: 'a texture library id' },
          image: {
            anyOf: [{ description: "a PNG (bytes, a Uint8Array; JSON can't carry them)" }, { type: 'null' }],
            description: 'PNG bytes, or null',
          },
          imageName: { anyOf: [{ type: 'string' }, { type: 'null' }], description: "the image's name, or null" },
        },
        required: ['texLibId', 'image', 'imageName'],
        description: 'the slot',
      },
    },
  },
  addTexture: {
    summary: "Adds a texture to the design's texture list; it takes no slot until faces use it.",
    params: {
      source: {
        description: "the texture's source: { png, file, original?, name? } (a PNG's bytes and its path from the design's folder, like textures/plates.png) or { library, name? }",
        anyOf: [
          {
            type: 'object',
            properties: {
              png: { description: "the PNG (bytes, a Uint8Array; JSON can't carry them)" },
              file: { type: 'string', description: "its path from the design's folder, like textures/plates.png" },
              original: { type: 'string', description: 'the file it was made from, when that was not a PNG' },
              name: { type: 'string', description: "the texture's name; the file's when left out" },
            },
            required: ['png', 'file'],
            description: 'a PNG kept in the textures folder',
          },
          {
            type: 'object',
            properties: {
              library: { type: 'integer', minimum: 0, maximum: 128, description: 'a texture library id' },
              name: { type: 'string', description: "the texture's name; the library's when left out" },
            },
            required: ['library'],
            description: 'a library texture',
          },
        ],
      },
      opts: {
        type: 'object',
        properties: {
          depth: {
            anyOf: [{ const: 'auto' }, { enum: [1, 8, 32] }],
            description: "'auto' (1-bit for two tones, else 8-bit indexed), 1, 8, or 32 for full color",
          },
          dither: { type: 'boolean', description: 'dither the color reduction' },
          repeats: {
            type: 'boolean',
            description: 'true for a Surface that repeats across faces, false for a Picture laid once; guessed from the image when left out',
          },
        },
        description: 'how it is stored',
      },
    },
  },
  renameTexture: { summary: "Renames a texture of the design's list.", params: {} },
  setTextureKind: {
    summary: 'Makes a texture a Surface that repeats (repeats true) or a Picture laid once.',
    params: { repeats: { type: 'boolean', description: 'true for a Surface, false for a Picture' } },
  },
  applyTexture: {
    summary: "Puts a texture on picked faces in one step: added when new, placed in a free slot or by an automatic repack, the faces' UVs kept or projected.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      texture: {
        description: "the texture: an id of the list (like tex-3), { library } (a library texture id), or { png, name?, file?, original?, repeats?, depth?, dither? } (a new picture's bytes)",
        anyOf: [
          { type: 'string', description: 'an id of the texture list, like tex-3' },
          {
            type: 'object',
            properties: { library: { type: 'integer', minimum: 0, maximum: 128, description: 'a texture library id' } },
            required: ['library'],
            description: 'a library texture',
          },
          {
            type: 'object',
            properties: {
              png: { description: "the PNG (bytes, a Uint8Array; JSON can't carry them)" },
              name: { type: 'string', description: "the texture's name" },
              file: { type: 'string', description: "its path from the design's folder, like textures/sign.png" },
              repeats: { type: 'boolean', description: 'true for a Surface that repeats, false for a Picture fitted to the faces; guessed when left out' },
              depth: {
                anyOf: [{ const: 'auto' }, { const: 1 }, { const: 8 }, { const: 32 }],
                description: "the depth it is stored at: 'auto' (1-bit for two tones whose change doesn't show, else indexed), 1, 8 or 32 (full color)",
              },
              dither: { type: 'boolean', description: 'dither when its colors are reduced' },
              original: { type: 'string', description: "the original file it was made from when that isn't a PNG, like textures/sign.jpg" },
            },
            required: ['png'],
            description: 'a new picture',
          },
        ],
      },
      opts: {
        type: 'object',
        properties: {
          projection: {
            enum: ['keep', 'repeat', 'facing', 'box', 'cylinder', 'plane', 'fit'],
            description: "'keep' the UVs, or project them; left out, usable UVs are kept, with v scaled for a Surface whose shape isn't that of the image the faces show now (so it keeps its proportions), else 'repeat' (by facing, the image's shape kept) for a Surface and 'fit' for a Picture. 'keep' never changes a UV: use it for UVs laid for this image before it is put on. 'facing' is the game's By Facing, which makes a repeat as high as it is wide",
          },
          size: {
            type: 'number',
            exclusiveMinimum: 0,
            description: "feet across one repeat, for a Surface (refused for a Picture); its height follows the image's shape; the list's repeat size, else 2; a size sent becomes the list's repeat size",
          },
          slot: {
            anyOf: [{ const: 'auto' }, { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' }],
            description: "'auto' (its slot, a free one, else a repack) or a slot, 0 to 14",
          },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'how it is laid',
      },
    },
  },
  packPalette: {
    summary: 'Packs every unpinned texture faces use again: a Surface in its own slot, a Picture on a shared sheet, sharing colors only where nothing shows.',
    params: {
      opts: {
        type: 'object',
        properties: {
          maxSheetPx: { type: 'integer', minimum: 1, maximum: 2048, description: 'the largest sheet side in pixels, 1 to 2048 (2048 by default)' },
          budget: {
            type: 'object',
            properties: {
              memoryShare: { type: 'number', description: 'of the 120,000,000-byte memory limit' },
              compressedShare: { type: 'number', description: 'of the compressed-size limit' },
            },
            description: 'share of each game limit, 0 to 1',
          },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'how it packs',
      },
    },
  },
  clearSlots: {
    summary: 'Makes room on the palette by offers a refusal named (roomOffers): put it first, before the edits that need the room, once the user agreed.',
    params: {
      offers: { type: 'array', items: { type: 'string', description: "an offer's name, like 'unpin:3', 'sheet:tex-5' or 'shrink:tex-4:256x128'" }, description: 'the offers to take, by name' },
    },
  },
  moveSlot: { summary: "Swaps two slots' textures and faces.", params: {} },
  mergeSlots: {
    summary: "Moves slot from's faces to into and frees from.",
    params: {
      opts: {
        type: 'object',
        properties: {
          usePicture: { type: 'boolean', description: "true gives `from`'s faces `into`'s picture as it is, where an image repeats and can't share a sheet" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'how it merges',
      },
    },
  },
  freeSlot: {
    summary: "Frees an unused slot (the game's default texture returns). With into, its faces merge there first.",
    params: {
      opts: {
        type: 'object',
        properties: {
          into: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'where its faces go',
      },
    },
  },
  pinSlot: {
    summary: 'Pins a slot so Pack and repacking never move it, or unpins it.',
    params: { on: { type: 'boolean', description: 'true to pin, false to unpin' } },
  },
  replaceTextureImage: {
    summary: 'Shows a new image for a texture: on its own slot the image swaps and no UV moves; on a sheet its rect is redrawn.',
    params: {
      target: {
        anyOf: [
          { type: 'string', description: 'a texture id, like tex-3' },
          {
            type: 'object',
            properties: { slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' } },
            required: ['slot'],
            description: 'the texture on a slot',
          },
        ],
        description: 'the texture: its id, or { slot }',
      },
      png: { description: "the new PNG (bytes, a Uint8Array; JSON can't carry them)" },
      opts: {
        type: 'object',
        properties: {
          depth: {
            anyOf: [{ const: 'auto' }, { enum: [1, 8, 32] }],
            description: "'auto' (1-bit for two tones, else 8-bit indexed), 1, 8, or 32 for full color",
          },
          dither: { type: 'boolean', description: 'dither the color reduction' },
          file: { type: 'string', description: "the new source's path in the textures folder, set by the host after placing it" },
          original: { type: 'string', description: "the original file it was made from when that isn't a PNG, like textures/sign.jpg" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'how it is stored',
      },
    },
  },
  startStack: {
    summary: 'Starts layers on a texture, its picture the lowest; a game texture is copied into the design.',
    params: {
      opts: {
        type: 'object',
        properties: { sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' } },
        description: 'its picture',
      },
    },
  },
  addLayer: {
    summary: 'Adds a layer to texture `texture` (its id, like tex-3), or with `like` a copy of a layer. Its sheet changes at the next commit (commitTexture).',
    params: {
      layer: {
        type: 'object',
        properties: {
          kind: {
            enum: ['paint', 'fill', 'image', 'text', 'screen'],
            description: "'paint' (empty), 'fill' (one color or a gradient), 'image' (a picture), 'text' (a line of text) or 'screen' (a display); left out for a copy",
          },
          like: {
            type: 'string',
            description: 'the id of the layer to copy, like layer-2: its kind, pixels, fill, text or display, and settings; a layer with a painted mask is not copied, nor are trim strips',
          },
          name: { type: 'string', description: 'the layer\'s name; its kind\'s when left out (a copy\'s is the original\'s and "copy")' },
          fill: {
            anyOf: [
              {
                anyOf: [
                  {
                    type: 'object',
                    properties: { name: { type: 'string', description: "the design color's name" } },
                    required: ['name'],
                    description: 'a design color',
                  },
                  {
                    type: 'object',
                    properties: {
                      rgba: {
                        type: 'array',
                        items: { type: 'integer', minimum: 0, maximum: 255, description: 'a channel' },
                        minItems: 4,
                        maxItems: 4,
                        description: 'red, green, blue and alpha, each 0 to 255',
                      },
                    },
                    required: ['rgba'],
                    description: 'a color of its own',
                  },
                ],
                description: '{ rgba } or { name } (a design color)',
              },
              {
                type: 'object',
                properties: {
                  kind: { enum: ['linear', 'radial'], description: "'linear' (along the line) or 'radial' (outward from the first point)" },
                  from: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                  to: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                  colors: {
                    type: 'array',
                    items: {
                      anyOf: [
                        {
                          type: 'object',
                          properties: { name: { type: 'string', description: "the design color's name" } },
                          required: ['name'],
                          description: 'a design color',
                        },
                        {
                          type: 'object',
                          properties: {
                            rgba: {
                              type: 'array',
                              items: { type: 'integer', minimum: 0, maximum: 255, description: 'a channel' },
                              minItems: 4,
                              maxItems: 4,
                              description: 'red, green, blue and alpha, each 0 to 255',
                            },
                          },
                          required: ['rgba'],
                          description: 'a color of its own',
                        },
                      ],
                      description: 'a color: { rgba } or a design color, { name }',
                    },
                    minItems: 2,
                    maxItems: 2,
                    description: 'the colors at the two points',
                  },
                },
                required: ['kind', 'from', 'to', 'colors'],
                description: 'a gradient between two points on the hull',
              },
            ],
            description: "a fill layer's color or gradient",
          },
          mask: {
            anyOf: [
              {
                type: 'object',
                properties: {
                  faces: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        part: { type: 'integer', minimum: 0, description: 'its part id' },
                        state: { type: 'integer', minimum: 0, maximum: 255, description: "a door's, gear's, lift's or turret's state" },
                        at: {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                          minItems: 3,
                          description: "the face's corners, three or more",
                        },
                      },
                      required: ['part', 'at'],
                      description: 'a face by its corners',
                    },
                    minItems: 1,
                    description: 'the faces',
                  },
                },
                required: ['faces'],
                description: 'the faces it shows on',
              },
              {
                type: 'object',
                properties: {
                  rules: {
                    type: 'array',
                    items: {
                      anyOf: [
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['outer-edge', 'inner-corner'], description: "'outer-edge': near edges where the surface turns away, which get rubbed; 'inner-corner': near corners it turns into, the foot of a wall among them, where dust settles" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                            within: { type: 'number', minimum: 0.001, maximum: 100, description: 'how far from the edge it reaches, in feet' },
                            fade: { type: 'number', minimum: 0, maximum: 100, description: 'over how many feet of that reach it dies away, measured back from its end; 0 is a hard border; the whole reach when left out' },
                            sharper: { type: 'number', minimum: 1, maximum: 179, description: 'only edges where the surface turns by more than this many degrees (a box has 90); 30 when left out' },
                          },
                          required: ['kind', 'within'],
                          description: 'near the edges of the ship, those between two parts that touch among them',
                        },
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['height'], description: "'height': between two heights" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                            from: { type: 'number', description: 'the lower end, in feet; left out, there is none' },
                            to: { type: 'number', description: 'the upper end, in feet; left out, there is none. One of the two is needed' },
                            over: { enum: ['ship', 'floor'], description: "what the heights are counted from: 'ship' (z in the design; the default) or 'floor' (the floor of the room a face is in; a face in no room is left out)" },
                            fade: { type: 'number', minimum: 0, maximum: 100, description: 'over how many feet it dies away inside each end; 0.5 when left out' },
                          },
                          required: ['kind'],
                          description: 'by height',
                        },
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['facing'], description: "'facing': where the surface looks a way" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                            toward: {
                              anyOf: [
                                { enum: ['up', 'down'], description: 'straight up or down' },
                                { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a direction [x, y, z]; its length does not count' },
                              ],
                              description: 'the way',
                            },
                            within: { type: 'number', minimum: 1, maximum: 180, description: 'how many degrees off that way it still shows; 60 when left out' },
                            fade: { type: 'number', minimum: 0, maximum: 180, description: 'over how many of those degrees it dies away; 20 when left out' },
                          },
                          required: ['kind', 'toward'],
                          description: 'by the way the surface faces',
                        },
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['faces'], description: "'faces': on the mask's list of faces. One rule at most, and the list has to be there with it" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                          },
                          required: ['kind'],
                          description: 'on the faces listed in `faces`',
                        },
                      ],
                      description: 'one rule',
                    },
                    minItems: 1,
                    maxItems: 16,
                    description: 'the rules, taken in order',
                  },
                  noise: {
                    type: 'object',
                    properties: {
                      size: { type: 'number', minimum: 0.01, maximum: 1000, description: 'the size of a blotch, in feet' },
                      amount: { type: 'number', minimum: 0, maximum: 1, description: 'how deep it eats: a share of the reach of each rule; on faces alone, the share of them it takes out in patches; 0.5 when left out' },
                      seed: { type: 'integer', minimum: 0, maximum: 4294967295, description: 'the same number gives the same noise; 1 when left out' },
                    },
                    required: ['size'],
                    description: 'eats into the mask from its borders, so that no border is a straight line',
                  },
                  faces: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        part: { type: 'integer', minimum: 0, description: 'its part id' },
                        state: { type: 'integer', minimum: 0, maximum: 255, description: "a door's, gear's, lift's or turret's state" },
                        at: {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                          minItems: 3,
                          description: "the face's corners, three or more",
                        },
                      },
                      required: ['part', 'at'],
                      description: 'a face by its corners',
                    },
                    minItems: 1,
                    description: 'the faces',
                  },
                },
                required: ['rules'],
                description:
                  "worked out from the ship's shape, in feet, whenever the sheet is drawn, so it follows a change of the shape at the next commit. It only says where the layer shows: no shadow or light comes of it",
              },
            ],
            description: 'where it shows: { faces }, or { rules, noise?, faces? } (by the shape of the ship: near edges, in corners, by height, by facing); everywhere when left out',
          },
          png: { description: "an image layer's PNG, at the layers' own size unless fit is given (bytes, a Uint8Array; JSON can't carry them)" },
          fit: {
            enum: ['resample', 'middle'],
            description: "what becomes of a picture that isn't the layers' size: 'resample' stretches it over all of them, 'middle' keeps its pixels, centered; left out, it is refused",
          },
          text: LAYER_TEXT(true),
          screen: LAYER_SCREEN(true),
          at: { type: 'integer', minimum: 0, description: 'its place from the bottom, 0 the lowest; on top when left out' },
        },
        description: 'the layer',
      },
    },
  },
  setLayer: {
    summary: 'Changes layer `layer` (its id, like layer-2) of texture `texture`: its name, whether it shows, its opacity, blend, mask, fill, text or display.',
    params: {
      patch: {
        type: 'object',
        properties: {
          name: { type: 'string', description: 'its name' },
          visible: { type: 'boolean', description: 'true to show it' },
          opacity: { type: 'number', minimum: 0, maximum: 1, description: '0 (clear) to 1' },
          blend: { enum: ['normal', 'multiply', 'screen', 'overlay'], description: 'how it mixes with the layers under it' },
          mask: {
            anyOf: [
              { type: 'null' },
              {
                type: 'object',
                properties: {
                  faces: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        part: { type: 'integer', minimum: 0, description: 'its part id' },
                        state: { type: 'integer', minimum: 0, maximum: 255, description: "a door's, gear's, lift's or turret's state" },
                        at: {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                          minItems: 3,
                          description: "the face's corners, three or more",
                        },
                      },
                      required: ['part', 'at'],
                      description: 'a face by its corners',
                    },
                    minItems: 1,
                    description: 'the faces',
                  },
                },
                required: ['faces'],
                description: 'the faces it shows on',
              },
              {
                type: 'object',
                properties: {
                  rules: {
                    type: 'array',
                    items: {
                      anyOf: [
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['outer-edge', 'inner-corner'], description: "'outer-edge': near edges where the surface turns away, which get rubbed; 'inner-corner': near corners it turns into, the foot of a wall among them, where dust settles" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                            within: { type: 'number', minimum: 0.001, maximum: 100, description: 'how far from the edge it reaches, in feet' },
                            fade: { type: 'number', minimum: 0, maximum: 100, description: 'over how many feet of that reach it dies away, measured back from its end; 0 is a hard border; the whole reach when left out' },
                            sharper: { type: 'number', minimum: 1, maximum: 179, description: 'only edges where the surface turns by more than this many degrees (a box has 90); 30 when left out' },
                          },
                          required: ['kind', 'within'],
                          description: 'near the edges of the ship, those between two parts that touch among them',
                        },
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['height'], description: "'height': between two heights" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                            from: { type: 'number', description: 'the lower end, in feet; left out, there is none' },
                            to: { type: 'number', description: 'the upper end, in feet; left out, there is none. One of the two is needed' },
                            over: { enum: ['ship', 'floor'], description: "what the heights are counted from: 'ship' (z in the design; the default) or 'floor' (the floor of the room a face is in; a face in no room is left out)" },
                            fade: { type: 'number', minimum: 0, maximum: 100, description: 'over how many feet it dies away inside each end; 0.5 when left out' },
                          },
                          required: ['kind'],
                          description: 'by height',
                        },
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['facing'], description: "'facing': where the surface looks a way" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                            toward: {
                              anyOf: [
                                { enum: ['up', 'down'], description: 'straight up or down' },
                                { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a direction [x, y, z]; its length does not count' },
                              ],
                              description: 'the way',
                            },
                            within: { type: 'number', minimum: 1, maximum: 180, description: 'how many degrees off that way it still shows; 60 when left out' },
                            fade: { type: 'number', minimum: 0, maximum: 180, description: 'over how many of those degrees it dies away; 20 when left out' },
                          },
                          required: ['kind', 'toward'],
                          description: 'by the way the surface faces',
                        },
                        {
                          type: 'object',
                          properties: {
                            kind: { enum: ['faces'], description: "'faces': on the mask's list of faces. One rule at most, and the list has to be there with it" },
                            how: { enum: ['both', 'either', 'not'], description: "how it goes with the rules before it: 'both' (where they are and this is too; the default), 'either' (where they are or this is) or 'not' (where they are and this isn't; as the first rule, everywhere it isn't)" },
                          },
                          required: ['kind'],
                          description: 'on the faces listed in `faces`',
                        },
                      ],
                      description: 'one rule',
                    },
                    minItems: 1,
                    maxItems: 16,
                    description: 'the rules, taken in order',
                  },
                  noise: {
                    type: 'object',
                    properties: {
                      size: { type: 'number', minimum: 0.01, maximum: 1000, description: 'the size of a blotch, in feet' },
                      amount: { type: 'number', minimum: 0, maximum: 1, description: 'how deep it eats: a share of the reach of each rule; on faces alone, the share of them it takes out in patches; 0.5 when left out' },
                      seed: { type: 'integer', minimum: 0, maximum: 4294967295, description: 'the same number gives the same noise; 1 when left out' },
                    },
                    required: ['size'],
                    description: 'eats into the mask from its borders, so that no border is a straight line',
                  },
                  faces: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        part: { type: 'integer', minimum: 0, description: 'its part id' },
                        state: { type: 'integer', minimum: 0, maximum: 255, description: "a door's, gear's, lift's or turret's state" },
                        at: {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                          minItems: 3,
                          description: "the face's corners, three or more",
                        },
                      },
                      required: ['part', 'at'],
                      description: 'a face by its corners',
                    },
                    minItems: 1,
                    description: 'the faces',
                  },
                },
                required: ['rules'],
                description:
                  "worked out from the ship's shape, in feet, whenever the sheet is drawn, so it follows a change of the shape at the next commit. It only says where the layer shows: no shadow or light comes of it",
              },
              {
                type: 'object',
                properties: { file: { type: 'string', description: "the mask's file in the textures folder, already loaded" } },
                required: ['file'],
                description: 'a painted mask',
              },
            ],
            description: 'where it shows: { faces }, { rules, noise?, faces? } (by the shape of the ship: near edges, in corners, by height, by facing), a painted mask { file }, or null for everywhere',
          },
          fill: {
            anyOf: [
              {
                anyOf: [
                  {
                    type: 'object',
                    properties: { name: { type: 'string', description: "the design color's name" } },
                    required: ['name'],
                    description: 'a design color',
                  },
                  {
                    type: 'object',
                    properties: {
                      rgba: {
                        type: 'array',
                        items: { type: 'integer', minimum: 0, maximum: 255, description: 'a channel' },
                        minItems: 4,
                        maxItems: 4,
                        description: 'red, green, blue and alpha, each 0 to 255',
                      },
                    },
                    required: ['rgba'],
                    description: 'a color of its own',
                  },
                ],
                description: 'a color: { rgba } or a design color, { name }',
              },
              {
                type: 'object',
                properties: {
                  kind: { enum: ['linear', 'radial'], description: "'linear' (along the line) or 'radial' (outward from the first point)" },
                  from: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                  to: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z] in feet' },
                  colors: {
                    type: 'array',
                    items: {
                      anyOf: [
                        {
                          type: 'object',
                          properties: { name: { type: 'string', description: "the design color's name" } },
                          required: ['name'],
                          description: 'a design color',
                        },
                        {
                          type: 'object',
                          properties: {
                            rgba: {
                              type: 'array',
                              items: { type: 'integer', minimum: 0, maximum: 255, description: 'a channel' },
                              minItems: 4,
                              maxItems: 4,
                              description: 'red, green, blue and alpha, each 0 to 255',
                            },
                          },
                          required: ['rgba'],
                          description: 'a color of its own',
                        },
                      ],
                      description: 'a color: { rgba } or a design color, { name }',
                    },
                    minItems: 2,
                    maxItems: 2,
                    description: 'the colors at the two points',
                  },
                },
                required: ['kind', 'from', 'to', 'colors'],
                description: 'a gradient between two points on the hull',
              },
            ],
            description: "a fill layer's color or gradient",
          },
          text: LAYER_TEXT(false),
          screen: LAYER_SCREEN(false),
        },
        additionalProperties: false,
        description: 'what to change; what is left out stays',
      },
    },
  },
  removeLayer: { summary: 'Removes a layer; a texture keeps at least one.', params: {} },
  moveLayer: { summary: 'Moves a layer to place to, from the bottom (0).', params: {} },
  resizeStack: {
    summary: 'Resizes every layer of a texture, 1 to 2048 pixels a side.',
    params: {
      size: {
        type: 'array',
        items: { type: 'integer', minimum: 1, maximum: 2048, description: 'pixels' },
        minItems: 2,
        maxItems: 2,
        description: '[width, height]',
      },
    },
  },
  setLayerImage: {
    summary: 'Replaces the pixels of a paint or image layer, `layer` (its id, like layer-2) of texture `texture`, with a PNG.',
    params: {
      png: { description: "the PNG, at the layers' own size unless fit is given (bytes, a Uint8Array; JSON can't carry them)" },
      opts: {
        type: 'object',
        properties: {
          fit: {
            enum: ['resample', 'middle'],
            description: "what becomes of a picture that isn't the layers' size: 'resample' stretches it over all of them, 'middle' keeps its pixels, centered; left out, it is refused",
          },
        },
        description: 'for a picture of another size',
      },
    },
  },
  commitTexture: {
    summary: "Commits a texture's layers to its sheet, keeping the palette unless that shows.",
    params: {
      opts: {
        type: 'object',
        properties: {
          depth: {
            anyOf: [{ const: 'auto' }, { enum: [1, 8, 32] }],
            description: "'auto' (1-bit for two tones, else 8-bit indexed), 1, 8, or 32 for full color; as it is set when left out",
          },
          dither: { type: 'boolean', description: 'dither smooth gradients' },
        },
        description: 'how it is stored from now on',
      },
    },
  },
  commitTextures: {
    summary: "Commits every texture whose layers changed to its sheet; one that can't be drawn is named.",
    params: {},
  },
  unwrap: {
    summary: "Lays picked faces' UVs again: conformal or a game method; pins and look kept.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      opts: {
        type: 'object',
        properties: {
          method: {
            enum: ['conformal', 'facing', 'face', 'edges', 'horizontal', 'vertical', 'view', 'painting', 'neighbors'],
            description: "'conformal' (the default), the game's By Facing or By Face, 'edges' (the game's Edges with its sign fixed, so breaks close), 'horizontal' or 'vertical' (the game's Edges across only the edges joining faces side by side, or one above the other), 'view' (as a view from its eye sees them), 'painting' (every face texels of its own on a new sheet), or 'neighbors' (carry on the texture of the faces round them)",
          },
          relax: { type: 'boolean', description: 'even out stretch after the conformal map (true by default)' },
          layer: { enum: ['base', 'effect'], description: "the faces' UVs ('base', the default) or their effect UVs ('effect')" },
          keepLook: {
            type: 'boolean',
            description: 'keep how the faces look on a picture by re-laying its pixels (true there by default); false moves the UVs over the picture as it is',
          },
          sizeFt: {
            type: 'number',
            exclusiveMinimum: 0,
            description: "feet a repeat for the game's methods and 'view'; left out, the faces' own size from their UVs, else the list's repeat size, else 2",
          },
          angleTolDeg: { type: 'number', minimum: 0, maximum: 180, description: "By Facing's and Edges' angle in degrees (2 by default)" },
          alignAxis: {
            anyOf: [{ enum: [0, 1, 2] }, { type: 'null' }],
            description: "the game's methods: the texture's up turned to grid axis 0 (x), 1 (y, the default) or 2 (z); null leaves it unaligned",
          },
          grid: {
            type: 'array',
            items: { type: 'number' },
            minItems: 16,
            maxItems: 16,
            description: "the game's methods: the designer's grid plane, 16 numbers, a 4x4 matrix row by row taking grid coordinates to the design's (the move is the 4th, 8th and 12th); left out, the design's own axes",
          },
          view: {
            type: 'object',
            properties: {
              eye: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the eye [x, y, z]' },
              right: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'right [x, y, z]' },
              up: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'up [x, y, z]' },
            },
            required: ['eye', 'right', 'up'],
            description: "for 'view': where it looks from, and its right and up; it looks along up x right, and a corner at or behind the eye is placed straight on (the note says how many)",
          },
          allStates: {
            type: 'boolean',
            description: "copy the result to every other state's same face (a door's leaves, say), naming the states that can't take it",
          },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
          density: {
            anyOf: [{ const: 'auto' }, { type: 'number', exclusiveMinimum: 0 }],
            description: "'painting': 'auto' (the default: by viewing distance, capped by the budget) or px per foot",
          },
          mirror: { enum: ['share', 'own'], description: "'painting': mirror images share texels ('share', the default) or keep their own" },
          role: { enum: ['hull', 'kit'], description: "'painting': whose sheet, for Auto: 'hull' unless every picked part is a kit piece or prop" },
          drag: {
            type: 'object',
            properties: {
              corners: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                    corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                  },
                  required: ['part', 'face', 'corner'],
                  description: 'a corner',
                },
                description: 'the corners dragged, usually pinned ones',
              },
              offset: { type: 'array', items: { type: 'number', description: 'a UV' }, minItems: 2, maxItems: 2, description: 'the move [du, dv]' },
              rotateDeg: { type: 'number', description: 'a turn in degrees, counter-clockwise' },
              scale: { type: 'array', items: { type: 'number', description: 'a factor' }, minItems: 2, maxItems: 2, description: 'the scale [su, sv]' },
              pivot: {
                type: 'array',
                items: { type: 'number', description: 'a UV' },
                minItems: 2,
                maxItems: 2,
                description: "what a turn or scale goes about [u, v]; the corners' middle by default",
              },
              aspect: { type: 'number', description: "the image's width over its height, for a turn (1 by default)" },
            },
            required: ['corners'],
            description: 'live unwrap (conformal only): these corners move, turn or scale first, their pins with them, and the faces unwrap round them',
          },
        },
        description: 'how it unwraps',
      },
    },
  },
  markSeams: {
    summary: 'Marks (on true) or clears seams for the next unwrap: edges picked faces share, or edges by ends.',
    params: {
      target: {
        anyOf: [
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                faces: {
                  anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                  description: "'all' (the default) or face numbers; a number takes the whole face",
                },
                state: {
                  anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                  description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                },
                include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
              },
              required: ['part'],
              description: "one part's faces to lay out",
            },
            description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
          },
          {
            type: 'object',
            properties: {
              part: { type: 'integer', minimum: 0, description: 'a part id' },
              state: {
                type: 'integer',
                minimum: 0,
                maximum: 255,
                description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
              },
              edges: {
                type: 'array',
                items: {
                  type: 'array',
                  items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'an end [x, y, z]' },
                  minItems: 2,
                  maxItems: 2,
                  description: 'an edge [a, b]',
                },
                description: 'the edges',
              },
            },
            required: ['part', 'edges'],
            description: 'edges by their ends',
          },
        ],
        description: 'faces, or { part, state?, edges }',
      },
      on: { type: 'boolean', description: 'true to mark, false to clear' },
    },
  },
  seamsFromAngle: {
    summary: 'Seams every edge picked faces share that is sharper than deg (30).',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
    },
  },
  clearPendingSeams: {
    summary: 'Clears hand-marked seams on picked faces.',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
    },
  },
  pinUVs: {
    summary: 'Pins (on false unpins) corners or islands so unwrap and pack leave them.',
    params: {
      target: {
        anyOf: [
          {
            type: 'object',
            properties: {
              corners: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                    corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                  },
                  required: ['part', 'face', 'corner'],
                  description: 'a corner',
                },
                description: 'the corners',
              },
            },
            required: ['corners'],
            description: 'corners',
          },
          {
            type: 'object',
            properties: {
              islands: { type: 'array', items: { type: 'string', description: 'an island id as uv_islands gives it, like 7/-/0/b' }, description: 'the islands' },
              faces: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                    faces: {
                      anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                      description: "'all' (the default) or face numbers; a number takes the whole face",
                    },
                    state: {
                      anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                      description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                    },
                    include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
                  },
                  required: ['part'],
                  description: "one part's faces to lay out",
                },
                description: "the faces uv_islands was given, so an id read from some of a part's faces names that island; left out, the island holding the id's face",
              },
            },
            required: ['islands'],
            description: 'islands',
          },
        ],
        description: '{ corners } or { islands }',
      },
      on: { type: 'boolean', description: 'true to pin, false to unpin' },
      opts: {
        type: 'object',
        properties: {
          allStates: { type: 'boolean', description: "do the same in every other state's same face (a door's leaves, say), naming the states that can't take it" },
        },
        description: 'where',
      },
    },
  },
  packIslands: {
    summary: "Lays a texture's islands out again, pinned ones and look kept.",
    params: {
      target: {
        anyOf: [
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                faces: {
                  anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                  description: "'all' (the default) or face numbers; a number takes the whole face",
                },
                state: {
                  anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                  description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                },
                include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
              },
              required: ['part'],
              description: "one part's faces to lay out",
            },
            description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
          },
          {
            type: 'object',
            properties: { textures: { type: 'array', items: { type: 'string', description: 'a texture id, like tex-3' }, description: 'the textures' } },
            required: ['textures'],
            description: 'textures',
          },
        ],
        description: 'faces, or { textures }',
      },
      opts: {
        type: 'object',
        properties: {
          density: {
            anyOf: [{ const: 'uniform' }, { const: 'keep' }, { type: 'number', exclusiveMinimum: 0 }],
            description: "'uniform' (the default: one px per foot, the most that fits), 'keep' (only moved), or px per foot",
          },
          rotate: { type: 'boolean', description: 'turn islands a quarter where that fits better (true by default)' },
          sheetPx: {
            anyOf: [
              { type: 'integer', minimum: 1, maximum: 2048, description: 'the longer side in pixels' },
              {
                type: 'array',
                items: { type: 'integer', minimum: 1, maximum: 2048, description: 'a side in pixels' },
                minItems: 2,
                maxItems: 2,
                description: '[width, height]',
              },
            ],
            description: 'a new size for a texture with a slot of its own, 1 to 2048 px a side: one number is the longer side and the picture keeps its shape; [width, height] sets both',
          },
          keepLook: { type: 'boolean', description: 'keep the look on a picture (true there by default); false moves the UVs over the picture as it is' },
          overlaps: {
            enum: ['keep', 'separate'],
            description: "islands that share texels: 'keep' (the default) moves each such group as one block, so they stay stacked; 'separate' lays each island on its own",
          },
          layer: { enum: ['base', 'effect'], description: "'base' (the default); the Effects layer is refused, its frames repeat" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'how it packs',
      },
    },
  },
  stitchUVs: {
    summary: 'Joins islands across edges of two faces, moving the partner to meet; look kept.',
    params: {
      target: {
        anyOf: [
          {
            type: 'object',
            properties: {
              corners: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                    corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                  },
                  required: ['part', 'face', 'corner'],
                  description: 'a corner',
                },
                description: 'the corners',
              },
            },
            required: ['corners'],
            description: 'corners',
          },
          {
            type: 'object',
            properties: {
              edges: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    a: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'one end [x, y, z]' },
                    b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other end' },
                  },
                  required: ['part', 'a', 'b'],
                  description: 'an edge',
                },
                description: 'the edges',
              },
            },
            required: ['edges'],
            description: 'edges by their ends',
          },
        ],
        description: '{ corners } (their side moves) or { edges }',
      },
      opts: {
        type: 'object',
        properties: {
          layer: { enum: ['base', 'effect'], description: "the faces' UVs ('base', the default) or their effect UVs ('effect')" },
          aspect: {
            type: 'number',
            description: "the image's width over its height, so the island keeps its shape on an image that isn't square (1 by default: fitted in plain UV)",
          },
          keepLook: { type: 'boolean', description: "keep how a picture's faces look (true there by default)" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
          allStates: { type: 'boolean', description: "do the same in every other state's same face (a door's leaves, say), naming the states that can't take it" },
        },
        description: 'how it stitches',
      },
    },
  },
  weldUVs: {
    summary: 'Puts picked corners at each 3D spot on their mean UV.',
    params: {
      target: {
        anyOf: [
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                faces: {
                  anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                  description: "'all' (the default) or face numbers; a number takes the whole face",
                },
                state: {
                  anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                  description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                },
                include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
              },
              required: ['part'],
              description: "one part's faces to lay out",
            },
            description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
          },
          {
            type: 'object',
            properties: {
              islands: { type: 'array', items: { type: 'string', description: 'an island id as uv_islands gives it, like 7/-/0/b' }, description: 'the islands' },
            },
            required: ['islands'],
            description: 'islands',
          },
          {
            type: 'object',
            properties: {
              corners: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                    corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                  },
                  required: ['part', 'face', 'corner'],
                  description: 'a corner',
                },
                description: 'the corners',
              },
            },
            required: ['corners'],
            description: 'corners',
          },
        ],
        description: 'the faces, { islands } or { corners }',
      },
      opts: {
        type: 'object',
        properties: {
          layer: { enum: ['base', 'effect'], description: "the faces' UVs ('base', the default) or their effect UVs ('effect')" },
          keepLook: { type: 'boolean', description: "keep how a picture's faces look (true there by default)" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
          allStates: { type: 'boolean', description: "do the same in every other state's same face (a door's leaves, say), naming the states that can't take it" },
        },
        description: 'how it welds',
      },
    },
  },
  flipUVs: {
    summary: "Mirrors picked corners' u or v about their middle.",
    params: {
      target: {
        anyOf: [
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                faces: {
                  anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                  description: "'all' (the default) or face numbers; a number takes the whole face",
                },
                state: {
                  anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                  description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                },
                include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
              },
              required: ['part'],
              description: "one part's faces to lay out",
            },
            description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
          },
          {
            type: 'object',
            properties: {
              islands: { type: 'array', items: { type: 'string', description: 'an island id as uv_islands gives it, like 7/-/0/b' }, description: 'the islands' },
            },
            required: ['islands'],
            description: 'islands',
          },
          {
            type: 'object',
            properties: {
              corners: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                    corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                  },
                  required: ['part', 'face', 'corner'],
                  description: 'a corner',
                },
                description: 'the corners',
              },
            },
            required: ['corners'],
            description: 'corners',
          },
        ],
        description: 'the faces, { islands } or { corners }',
      },
      opts: {
        type: 'object',
        properties: {
          layer: { enum: ['base', 'effect'], description: "the faces' UVs ('base', the default) or their effect UVs ('effect')" },
          allStates: { type: 'boolean', description: "do the same in every other state's same face (a door's leaves, say), naming the states that can't take it" },
        },
        description: 'which UVs',
      },
    },
  },
  alignUVs: {
    summary: "Sets picked corners' u or v to their mean.",
    params: {
      target: {
        anyOf: [
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                faces: {
                  anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                  description: "'all' (the default) or face numbers; a number takes the whole face",
                },
                state: {
                  anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                  description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                },
                include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
              },
              required: ['part'],
              description: "one part's faces to lay out",
            },
            description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
          },
          {
            type: 'object',
            properties: {
              islands: { type: 'array', items: { type: 'string', description: 'an island id as uv_islands gives it, like 7/-/0/b' }, description: 'the islands' },
            },
            required: ['islands'],
            description: 'islands',
          },
          {
            type: 'object',
            properties: {
              corners: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                    corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                  },
                  required: ['part', 'face', 'corner'],
                  description: 'a corner',
                },
                description: 'the corners',
              },
            },
            required: ['corners'],
            description: 'corners',
          },
        ],
        description: 'the faces, { islands } or { corners }',
      },
      opts: {
        type: 'object',
        properties: {
          layer: { enum: ['base', 'effect'], description: "the faces' UVs ('base', the default) or their effect UVs ('effect')" },
          aspect: {
            type: 'number',
            description: "the image's width over its height, so auto reads the spread as an image that isn't square shows it (1 by default: in plain UV)",
          },
          allStates: { type: 'boolean', description: "do the same in every other state's same face (a door's leaves, say), naming the states that can't take it" },
        },
        description: 'which UVs',
      },
    },
  },
  snapUVsToTexel: {
    summary: "Snaps picked corners to the nearest texel corner of their face's image.",
    params: {
      target: {
        anyOf: [
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                faces: {
                  anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                  description: "'all' (the default) or face numbers; a number takes the whole face",
                },
                state: {
                  anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                  description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                },
                include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
              },
              required: ['part'],
              description: "one part's faces to lay out",
            },
            description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
          },
          {
            type: 'object',
            properties: {
              islands: { type: 'array', items: { type: 'string', description: 'an island id as uv_islands gives it, like 7/-/0/b' }, description: 'the islands' },
            },
            required: ['islands'],
            description: 'islands',
          },
          {
            type: 'object',
            properties: {
              corners: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    part: { type: 'integer', minimum: 0, description: 'a part id' },
                    state: {
                      type: 'integer',
                      minimum: 0,
                      maximum: 255,
                      description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                    },
                    face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                    corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                  },
                  required: ['part', 'face', 'corner'],
                  description: 'a corner',
                },
                description: 'the corners',
              },
            },
            required: ['corners'],
            description: 'corners',
          },
        ],
        description: 'the faces, { islands } or { corners }',
      },
      opts: {
        type: 'object',
        properties: {
          layer: { enum: ['base'], description: "'base': effect frames are the game's own images" },
          allStates: { type: 'boolean', description: "do the same in every other state's same face (a door's leaves, say), naming the states that can't take it" },
        },
        description: 'which UVs',
      },
    },
  },
  projectUV: {
    summary: "Projects faces' UVs by the game's plane, cylinder, sphere or box gizmo; pinned islands stay.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      projection: {
        type: 'object',
        properties: {
          kind: { enum: ['plane', 'cylinder', 'sphere', 'box'], description: 'the kind' },
          center: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'where the gizmo sits [x, y, z] in feet' },
          axis: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: 'plane and box: the way it faces; cylinder: along its length; sphere: pole to pole',
          },
          up: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: "plane and box: v's way up; cylinder: where its seam lies; sphere: where u starts (the design's up by default)",
          },
          size: {
            anyOf: [
              { type: 'number', exclusiveMinimum: 0 },
              { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'two numbers' },
            ],
            description: "plane and box: feet across a repeat, its height following the image's shape, or [across, up]; cylinder: feet along a repeat, or [repeats round, feet along]; sphere: repeats round, a whole number",
          },
        },
        required: ['kind', 'center', 'axis', 'size'],
        description: 'the projection',
      },
      opts: {
        type: 'object',
        properties: {
          layer: { enum: ['base', 'effect'], description: "the faces' UVs ('base', the default) or their effect UVs ('effect')" },
          allStates: { type: 'boolean', description: "copy the result to every other state's same face" },
          keepLook: { type: 'boolean', description: "re-lay a picture's pixels so the faces keep their look (false by default: the projection places the image)" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'how it projects',
      },
    },
  },
  stripUV: {
    summary: "Lays faces along a repeating texture's strip: U along shared edges, V across.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      strip: {
        type: 'object',
        properties: {
          texture: { type: 'string', description: 'a texture id, like tex-3: one that repeats, with a slot of its own' },
          v: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: "the strip's rows [v0, v1] in the texture's 0 to 1" },
          repeatFt: { type: 'number', exclusiveMinimum: 0, description: 'feet one repeat covers along U' },
        },
        required: ['texture', 'v', 'repeatFt'],
        description: 'the strip',
      },
      opts: {
        type: 'object',
        properties: {
          flip: { type: 'boolean', description: 'turn the strip upside down' },
          along: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: "the way U runs [x, y, z] (the band's long way by default)",
          },
        },
        description: 'how it lays',
      },
    },
  },
  setDetail: {
    summary: "Sets faces' Detail (high, normal or low): their share of px per foot.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
    },
  },
  setOverlay: {
    summary: "A part's overlay mode: 'follow' moves with the hull under it, 'never' stays, 'auto' unmarks.",
    params: {},
  },
  setOwnTexels: {
    summary: 'Faces keep texels of their own when unwrapped for painting, not shared with a mirror.',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      own: { type: 'boolean', description: "false: may share a mirror's" },
    },
  },
  atlasTextures: {
    summary: "Puts the faces' (or the textures named) looks on one new sheet at one density, freeing the slots it empties; overlays refused.",
    params: {
      target: {
        anyOf: [
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
                faces: {
                  anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
                  description: "'all' (the default) or face numbers; a number takes the whole face",
                },
                state: {
                  anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
                  description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
                },
                include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
              },
              required: ['part'],
              description: "one part's faces to lay out",
            },
            description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
          },
          {
            type: 'object',
            properties: { textures: { type: 'array', items: { type: 'string', description: 'a texture id, like tex-3' }, description: 'the textures' } },
            required: ['textures'],
            description: 'textures',
          },
        ],
        description: 'the faces, or { textures }',
      },
      opts: {
        type: 'object',
        properties: {
          density: {
            anyOf: [{ const: 'auto' }, { type: 'number', exclusiveMinimum: 0 }],
            description: "'auto' (the default: by viewing distance, capped by the budget) or px per foot",
          },
          depth: { enum: ['auto', 1, 8, 32], description: "'auto' (the default: the richest its textures are stored at), 1, 8 or 32" },
          name: { type: 'string', description: "the sheet's name on the texture list ('Atlas' by default)" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'the sheet',
      },
    },
  },
  makeDoorFromPart: {
    summary: 'Turns a part into a door, its faces the Closed state.',
    params: {
      opts: {
        type: 'object',
        properties: {
          group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" },
          switch1: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the first switch location; [0, 0, 0] is none' },
          switch2: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the second switch location; [0, 0, 0] is none' },
          access: { type: 'integer', minimum: 0, maximum: 6, description: 'Automatic 0, Standard 1, Lift 2, Hull Lift 3, Hull 4, Decor 5, Decor Automatic 6' },
          stop: { type: 'string', description: 'the lift stop a lift door opens onto' },
          doorBits: { type: 'integer', minimum: 0, maximum: 7, description: 'InitLocked 1, RemoteSpacecraft 2, RemoteVehicle 4, added together' },
        },
        additionalProperties: false,
        description: "the door's options; left out: a new door's",
      },
    },
  },
  makeDoor: {
    summary: 'Makes Mesh or Hull leaf parts into a door with all 11 motion states, its doorway void, walk path and switches, or rebuilds one door\'s motion; one undo step.',
    params: {
      opts: {
        type: 'object',
        properties: {
          motion: {
            oneOf: [
              {
                type: 'object',
                properties: {
                  kind: { const: 'slide', description: "'slide'" },
                  direction: { enum: ['left', 'right', 'up', 'down'], description: 'the way it slides, seen from the front' },
                  distanceFt: { type: 'number', description: 'how far, feet, over 0' },
                },
                required: ['kind', 'direction', 'distanceFt'],
                additionalProperties: false,
                description: 'a slide along the wall, into its pocket',
              },
              {
                type: 'object',
                properties: {
                  kind: { const: 'swing', description: "'swing'" },
                  hinge: { enum: ['left', 'right', 'top', 'bottom'], description: 'the hinge edge, seen from the front' },
                  angleDeg: { type: 'number', minimum: 1, maximum: 180, description: 'how far it turns, degrees, 1 to 180' },
                  opensTo: { enum: ['front', 'back'], description: 'the side it swings into' },
                },
                required: ['kind', 'hinge', 'angleDeg', 'opensTo'],
                additionalProperties: false,
                description: 'a swing about a hinge edge',
              },
              {
                type: 'object',
                properties: {
                  kind: { const: 'split', description: "'split'" },
                  distanceFt: { type: 'number', description: 'how far each slides, feet, over 0; the leaf width when left out' },
                },
                required: ['kind'],
                additionalProperties: false,
                description: 'two leaves, each sliding out by its own width',
              },
            ],
            description: "how it opens; left out: the motion the door's record keeps (a rebuild), else a slide into the wall's pocket, or a swing when there is none",
          },
          preset: {
            enum: ['hatch', 'interior'],
            description: "the play-tested size the step's narrow note compares the leaf with, kept in the door's record: 'hatch' (40 by 80 in) or 'interior' (38 by 80 in); a hatch when a side is Outside. The door-narrow check goes by the door's kind instead: a hull door against the hatch size, any other against the interior size",
          },
          access: {
            enum: [0, 1, 5, 6],
            description: 'who can use it: 0 Automatic, 1 Standard, 5 Decor, 6 Decor Automatic; a door with a hull void and a room void tied to Open stores Hull (4) whatever is given',
          },
          sides: {
            type: 'array',
            items: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 65535, description: 'a Room part or room void id' }, { const: 'outside' }, { type: 'null' }],
            },
            minItems: 2,
            maxItems: 2,
            description: "the front and the back: a Room part or room void id, 'outside' (a hull door) or null to find that side",
          },
          helpers: { type: 'boolean', description: 'make the doorway void, hull void and walk path (true, the default); false leaves them out' },
          states: {
            type: 'boolean',
            description: 'on a rebuild: false keeps every state as it is; true builds states 1 to 10 from the motion. Left out, they are built, except on a door made elsewhere whose own states were kept (its record holds no motion), which keeps them until a motion or states true is given. Not with a motion and false together. A new door always gets its states',
          },
        },
        additionalProperties: false,
        description: 'what to make; every field is optional (the defaults come from the leaf and its walls)',
      },
    },
  },
  addDoor: {
    summary: 'Adds a door from its Closed faces; Open is empty.',
    params: {
      faces: {
        anyOf: [
          {
            type: 'object',
            properties: {
              shapes: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    shape: {
                      enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'sectionLoft', 'twisted'],
                      description: 'the builder',
                    },
                    args: {
                      type: 'array',
                      description: "its arguments in order (points are [x, y, z] in feet): box(min, max); wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height; cylinder(c, r, h, segments?, opts?): about +z, its base centered on c; cone(c, r, h, segments?, opts?); sphere(c, r, segments?, rings?, opts?); capsule(c, r, h, segments?, opts?): its bottom pole at c; torus(c, R, r, segments?, sides?, opts?); extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default); loft(sections, axis?, opts?): sections [{ profile, at }, ...]; revolve(profile, axis, segments?, sweepDeg?, opts?); mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside; sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec; twisted(a, b, depth, steps?): the twisted face between edges a [p, q, ...] and b, point to point, as a solid depth feet deep behind it",
                    },
                  },
                  required: ['shape', 'args'],
                  additionalProperties: false,
                  description: 'one shape',
                },
                minItems: 1,
                description: 'the shapes; their faces follow one another in this order',
              },
            },
            required: ['shapes'],
            additionalProperties: false,
            description: "faces made by the api's shape builders, for a caller with only JSON",
          },
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                tris: {
                  type: 'array',
                  items: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        pos: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its position [x, y, z], feet' },
                        uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                        normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                        extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                      },
                      required: ['pos', 'uv', 'normal', 'extra'],
                      description: 'a triangle corner',
                    },
                    minItems: 3,
                    maxItems: 3,
                    description: 'three corners',
                  },
                  description: 'its triangles',
                },
                edges: {
                  type: 'array',
                  items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                  description: "a polygon's edges; empty for a triangle or a quad",
                },
                group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
              },
              required: ['type', 'attr', 'tris', 'edges'],
              description: 'a face as the shape builders (box, mesh, loft, ...) make it',
            },
            description: 'faces as the shape builders return them (their bytes need a host that can pass bytes)',
          },
        ],
        description: "the faces: { shapes: [{ shape: 'box', args: [[x, y, z], [x, y, z]] }, ...] }, or faces as the shape builders return them",
      },
      opts: {
        type: 'object',
        properties: {
          group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" },
          switch1: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the first switch location; [0, 0, 0] is none' },
          switch2: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the second switch location; [0, 0, 0] is none' },
          access: { type: 'integer', minimum: 0, maximum: 6, description: 'Automatic 0, Standard 1, Lift 2, Hull Lift 3, Hull 4, Decor 5, Decor Automatic 6' },
          stop: { type: 'string', description: 'the lift stop a lift door opens onto' },
          doorBits: { type: 'integer', minimum: 0, maximum: 7, description: 'InitLocked 1, RemoteSpacecraft 2, RemoteVehicle 4, added together' },
        },
        additionalProperties: false,
        description: "the door's options; each left out takes a new door's value",
      },
    },
  },
  addLandingGear: {
    summary: 'Adds landing gear from its Extended faces.',
    params: {
      faces: {
        anyOf: [
          {
            type: 'object',
            properties: {
              shapes: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    shape: {
                      enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'sectionLoft', 'twisted'],
                      description: 'the builder',
                    },
                    args: {
                      type: 'array',
                      description: "its arguments in order (points are [x, y, z] in feet): box(min, max); wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height; cylinder(c, r, h, segments?, opts?): about +z, its base centered on c; cone(c, r, h, segments?, opts?); sphere(c, r, segments?, rings?, opts?); capsule(c, r, h, segments?, opts?): its bottom pole at c; torus(c, R, r, segments?, sides?, opts?); extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default); loft(sections, axis?, opts?): sections [{ profile, at }, ...]; revolve(profile, axis, segments?, sweepDeg?, opts?); mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside; sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec; twisted(a, b, depth, steps?): the twisted face between edges a [p, q, ...] and b, point to point, as a solid depth feet deep behind it",
                    },
                  },
                  required: ['shape', 'args'],
                  additionalProperties: false,
                  description: 'one shape',
                },
                minItems: 1,
                description: 'the shapes; their faces follow one another in this order',
              },
            },
            required: ['shapes'],
            additionalProperties: false,
            description: "faces made by the api's shape builders, for a caller with only JSON",
          },
          {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                tris: {
                  type: 'array',
                  items: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        pos: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its position [x, y, z], feet' },
                        uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                        normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                        extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                      },
                      required: ['pos', 'uv', 'normal', 'extra'],
                      description: 'a triangle corner',
                    },
                    minItems: 3,
                    maxItems: 3,
                    description: 'three corners',
                  },
                  description: 'its triangles',
                },
                edges: {
                  type: 'array',
                  items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                  description: "a polygon's edges; empty for a triangle or a quad",
                },
                group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
              },
              required: ['type', 'attr', 'tris', 'edges'],
              description: 'a face as the shape builders (box, mesh, loft, ...) make it',
            },
            description: 'faces as the shape builders return them (their bytes need a host that can pass bytes)',
          },
        ],
        description: "the faces: { shapes: [{ shape: 'box', args: [[x, y, z], [x, y, z]] }, ...] }, or faces as the shape builders return them",
      },
      opts: {
        type: 'object',
        properties: { group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" } },
        description: 'its options',
      },
    },
  },
  addPartOfType: {
    summary: "Adds a part of any type (number or name, e.g. 'StationHelm'), with defaults.",
    params: {
      geom: {
        anyOf: [
          {
            type: 'object',
            properties: {
              faces: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      shapes: {
                        type: 'array',
                        items: {
                          type: 'object',
                          properties: {
                            shape: {
                              enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'sectionLoft', 'twisted'],
                              description: 'the builder',
                            },
                            args: {
                              type: 'array',
                              description: "its arguments in order (points are [x, y, z] in feet): box(min, max); wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height; cylinder(c, r, h, segments?, opts?): about +z, its base centered on c; cone(c, r, h, segments?, opts?); sphere(c, r, segments?, rings?, opts?); capsule(c, r, h, segments?, opts?): its bottom pole at c; torus(c, R, r, segments?, sides?, opts?); extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default); loft(sections, axis?, opts?): sections [{ profile, at }, ...]; revolve(profile, axis, segments?, sweepDeg?, opts?); mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside; sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec; twisted(a, b, depth, steps?): the twisted face between edges a [p, q, ...] and b, point to point, as a solid depth feet deep behind it",
                            },
                          },
                          required: ['shape', 'args'],
                          additionalProperties: false,
                          description: 'one shape',
                        },
                        minItems: 1,
                        description: 'the shapes; their faces follow one another in this order',
                      },
                    },
                    required: ['shapes'],
                    additionalProperties: false,
                    description: "faces made by the api's shape builders, for a caller with only JSON",
                  },
                  {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                        attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                        tris: {
                          type: 'array',
                          items: {
                            type: 'array',
                            items: {
                              type: 'object',
                              properties: {
                                pos: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its position [x, y, z], feet' },
                                uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                                normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                                extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                              },
                              required: ['pos', 'uv', 'normal', 'extra'],
                              description: 'a triangle corner',
                            },
                            minItems: 3,
                            maxItems: 3,
                            description: 'three corners',
                          },
                          description: 'its triangles',
                        },
                        edges: {
                          type: 'array',
                          items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                          description: "a polygon's edges; empty for a triangle or a quad",
                        },
                        group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
                      },
                      required: ['type', 'attr', 'tris', 'edges'],
                      description: 'a face as the shape builders (box, mesh, loft, ...) make it',
                    },
                    description: 'faces as the shape builders return them (their bytes need a host that can pass bytes)',
                  },
                ],
                description: "the faces: { shapes: [{ shape: 'box', args: [[x, y, z], [x, y, z]] }, ...] }, or faces as the shape builders return them",
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces, for a part placed by its faces',
          },
          {
            type: 'object',
            properties: {
              at: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the quad's center" },
              facing: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the way it faces' },
              size: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[width, height], feet' },
              up: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its up' },
            },
            required: ['at', 'facing'],
            additionalProperties: false,
            description: 'a quad, for floor, wall and point parts',
          },
          {
            type: 'object',
            properties: {
              from: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "one end (a ladder's bottom)" },
              to: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the other end (a ladder's top)" },
              facing: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the way a ladder's climber faces" },
            },
            required: ['from', 'to'],
            additionalProperties: false,
            description: 'a segment, for a walk path, ladder or fence',
          },
        ],
        description: "where it goes, by the type's placement (partReference(type).placement): { faces }, { at, facing, size?, up? } or { from, to, facing? }",
      },
      settings: {
        type: 'object',
        additionalProperties: {
          anyOf: [{ type: 'number' }, { type: 'boolean' }, { type: 'string' }, { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 }],
          description: 'a number, true or false, text, or [x, y, z] (a point, or a color 0 to 1 each)',
        },
        description: "settings by name, as settingSpecs or partReference lists them for the part's type (or the game's field name, with or without m_); a choice takes its number. A name the part does not have is refused.",
      },
      opts: {
        type: 'object',
        properties: {
          group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" },
          operator: {
            type: 'object',
            properties: {
              distance: { type: 'number', description: "feet in front of the screen's center, along the floor" },
              height: { type: 'number', description: 'feet above the floor there' },
              at: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the place itself, instead of distance and height' },
              facing: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a point they face instead of the screen' },
            },
            additionalProperties: false,
            description: "operator, if not the station's own",
          },
          flatColor: { type: 'boolean', description: 'a flat color, no texture or slot' },
        },
        description: "its group, where a station's operator is, and a flat color",
      },
    },
  },
  addScreenPlate: {
    summary: 'Adds a screen as a Mesh plate; put its image in the slot yourself.',
    params: {
      screen: {
        type: 'object',
        properties: {
          size: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: "the image's [width, height] in pixels" },
          outline: {
            type: 'object',
            properties: {
              polygon: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v], 0 to 1' },
                minItems: 3,
                description: 'counterclockwise corners',
              },
            },
            required: ['polygon'],
            description: 'its outline',
          },
          flat: {
            anyOf: [{ type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' }, { type: 'null' }],
            description: 'a point of plain background, or null',
          },
        },
        required: ['size', 'outline'],
        description: "the drawn screen: renderScreen's result has all of it",
      },
      opts: {
        type: 'object',
        properties: {
          at: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the middle of the plate's back" },
          facing: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the way the screen faces' },
          up: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the way its top points' },
          widthFt: { type: 'number', exclusiveMinimum: 0, description: 'its width, feet' },
          heightFt: { type: 'number', description: 'its height, feet, within a twentieth of what its shape gives' },
          thicknessFt: { type: 'number', description: 'its thickness, feet' },
          slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
          glow: { type: 'number', minimum: 0, maximum: 1, description: "the front's self-illumination, 0 to 1; 1 by default" },
          group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" },
        },
        required: ['at', 'facing', 'widthFt', 'slot'],
        additionalProperties: false,
        description: 'where the plate goes',
      },
    },
  },
  addRoom: {
    summary: 'Adds a room: its inner walls, floor and ceiling, and its room void. An older edit that keeps no room: add_room (makeRoom) does.',
    params: {
      spec: {
        anyOf: [
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' },
                minItems: 2,
                maxItems: 2,
                description: '[min, max] corners, feet',
              },
            },
            required: ['box'],
            description: 'a box',
          },
          {
            type: 'object',
            properties: {
              footprint: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[x, y]' },
                minItems: 3,
                description: 'the corners, either winding, convex or not',
              },
              floor: { type: 'number', description: "the floor's height" },
              ceiling: {
                anyOf: [
                  { type: 'number' },
                  {
                    type: 'object',
                    properties: {
                      z: { type: 'number', description: 'height at x = y = 0' },
                      slopeX: { type: 'number', description: 'rise per foot of x' },
                      slopeY: { type: 'number', description: 'rise per foot of y' },
                    },
                    required: ['z', 'slopeX', 'slopeY'],
                    description: 'a sloped plane: the height z + slopeX·x + slopeY·y',
                  },
                ],
                description: "the ceiling's height, or a sloped plane",
              },
            },
            required: ['footprint', 'floor', 'ceiling'],
            description: 'a footprint polygon on a flat floor',
          },
        ],
        description: 'the room: { box: [min, max] } or { footprint, floor, ceiling }',
      },
      opts: {
        type: 'object',
        properties: {
          name: { type: 'string', description: 'the room\'s group name; "Room N" by default' },
          light: { enum: ['Bright', 'Dim', 'Dark'], description: 'its light when the ship starts; Bright by default' },
          lighting: { type: 'string', description: 'the same as light, any case' },
          sunlit: { type: 'boolean', description: 'whether the suns reach it; true by default' },
          walls: { enum: ['none'], description: "'none' for a room dressed with kit pieces" },
          gravity: { type: 'string', description: "its void's gravity: 'Natural' (the default), 'Artificial' or 'Zero', any case" },
        },
        description: "the room's options",
      },
    },
  },
  addBarrierBox: {
    summary: 'Adds an invisible Barrier box; run it from floor to head height.',
    params: {
      min: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'one corner [x, y, z], feet' },
      max: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the opposite corner [x, y, z], feet' },
      opts: {
        type: 'object',
        properties: { group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" } },
        additionalProperties: false,
        description: 'its options',
      },
    },
  },
  generateRoomVoid: { summary: "Rebuilds a room's void from its walls.", params: {} },
  editRoom: {
    summary: 'Reshapes a room, and rebuilds its void to fit, in one undo step; the room and its voids keep their ids. For a room Drydock keeps: set_room_shape.',
    params: {
      spec: {
        anyOf: [
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' },
                minItems: 2,
                maxItems: 2,
                description: '[min, max] corners, feet',
              },
            },
            required: ['box'],
            description: 'a box',
          },
          {
            type: 'object',
            properties: {
              footprint: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[x, y]' },
                minItems: 3,
                description: 'the corners, either winding, convex or not',
              },
              floor: { type: 'number', description: "the floor's height" },
              ceiling: {
                anyOf: [
                  { type: 'number' },
                  {
                    type: 'object',
                    properties: {
                      z: { type: 'number', description: 'height at x = y = 0' },
                      slopeX: { type: 'number', description: 'rise per foot of x' },
                      slopeY: { type: 'number', description: 'rise per foot of y' },
                    },
                    required: ['z', 'slopeX', 'slopeY'],
                    description: 'a sloped plane: the height z + slopeX·x + slopeY·y',
                  },
                ],
                description: "the ceiling's height, or a sloped plane",
              },
            },
            required: ['footprint', 'floor', 'ceiling'],
            description: 'a footprint polygon on a flat floor',
          },
        ],
        description: 'the room: { box: [min, max] } or { footprint, floor, ceiling }',
      },
    },
  },
  deleteRoom: { summary: "Deletes a room and its voids. Doors and walk paths that ended in it stay, and the result's notes name them. For a room Drydock keeps: delete_room.", params: {} },
  addLift: {
    summary: "Adds a lift with Artificial gravity (the game's own default is Natural), from its car, room void and stops. Each stop needs a door and a path. An older edit that records no joint: add_lift sends addLiftLink.",
    params: {
      spec: {
        type: 'object',
        properties: {
          car: {
            anyOf: [
              {
                type: 'object',
                properties: {
                  shapes: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        shape: {
                          enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'sectionLoft', 'twisted'],
                          description: 'the builder',
                        },
                        args: {
                          type: 'array',
                          description: "its arguments in order (points are [x, y, z] in feet): box(min, max); wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height; cylinder(c, r, h, segments?, opts?): about +z, its base centered on c; cone(c, r, h, segments?, opts?); sphere(c, r, segments?, rings?, opts?); capsule(c, r, h, segments?, opts?): its bottom pole at c; torus(c, R, r, segments?, sides?, opts?); extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default); loft(sections, axis?, opts?): sections [{ profile, at }, ...]; revolve(profile, axis, segments?, sweepDeg?, opts?); mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside; sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec; twisted(a, b, depth, steps?): the twisted face between edges a [p, q, ...] and b, point to point, as a solid depth feet deep behind it",
                        },
                      },
                      required: ['shape', 'args'],
                      additionalProperties: false,
                      description: 'one shape',
                    },
                    minItems: 1,
                    description: 'the shapes; their faces follow one another in this order',
                  },
                },
                required: ['shapes'],
                additionalProperties: false,
                description: "faces made by the api's shape builders, for a caller with only JSON",
              },
              {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                    attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                    tris: {
                      type: 'array',
                      items: {
                        type: 'array',
                        items: {
                          type: 'object',
                          properties: {
                            pos: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its position [x, y, z], feet' },
                            uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                            normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                            extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                          },
                          required: ['pos', 'uv', 'normal', 'extra'],
                          description: 'a triangle corner',
                        },
                        minItems: 3,
                        maxItems: 3,
                        description: 'three corners',
                      },
                      description: 'its triangles',
                    },
                    edges: {
                      type: 'array',
                      items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                      description: "a polygon's edges; empty for a triangle or a quad",
                    },
                    group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
                  },
                  required: ['type', 'attr', 'tris', 'edges'],
                  description: 'a face as the shape builders (box, mesh, loft, ...) make it',
                },
                description: 'faces as the shape builders return them (their bytes need a host that can pass bytes)',
              },
            ],
            description: "the car, in the lift's own frame: where it stands at a stop with offset (0, 0, 0)",
          },
          roomVoid: {
            anyOf: [
              {
                type: 'object',
                properties: {
                  shapes: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        shape: {
                          enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'sectionLoft', 'twisted'],
                          description: 'the builder',
                        },
                        args: {
                          type: 'array',
                          description: "its arguments in order (points are [x, y, z] in feet): box(min, max); wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height; cylinder(c, r, h, segments?, opts?): about +z, its base centered on c; cone(c, r, h, segments?, opts?); sphere(c, r, segments?, rings?, opts?); capsule(c, r, h, segments?, opts?): its bottom pole at c; torus(c, R, r, segments?, sides?, opts?); extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default); loft(sections, axis?, opts?): sections [{ profile, at }, ...]; revolve(profile, axis, segments?, sweepDeg?, opts?); mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside; sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec; twisted(a, b, depth, steps?): the twisted face between edges a [p, q, ...] and b, point to point, as a solid depth feet deep behind it",
                        },
                      },
                      required: ['shape', 'args'],
                      additionalProperties: false,
                      description: 'one shape',
                    },
                    minItems: 1,
                    description: 'the shapes; their faces follow one another in this order',
                  },
                },
                required: ['shapes'],
                additionalProperties: false,
                description: "faces made by the api's shape builders, for a caller with only JSON",
              },
              {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                    attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                    tris: {
                      type: 'array',
                      items: {
                        type: 'array',
                        items: {
                          type: 'object',
                          properties: {
                            pos: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its position [x, y, z], feet' },
                            uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                            normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                            extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                          },
                          required: ['pos', 'uv', 'normal', 'extra'],
                          description: 'a triangle corner',
                        },
                        minItems: 3,
                        maxItems: 3,
                        description: 'three corners',
                      },
                      description: 'its triangles',
                    },
                    edges: {
                      type: 'array',
                      items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                      description: "a polygon's edges; empty for a triangle or a quad",
                    },
                    group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
                  },
                  required: ['type', 'attr', 'tris', 'edges'],
                  description: 'a face as the shape builders (box, mesh, loft, ...) make it',
                },
                description: 'faces as the shape builders return them (their bytes need a host that can pass bytes)',
              },
            ],
            description: "the space people stand in while riding, in the lift's own frame as the car is",
          },
          stops: {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                name: { type: 'string', description: 'its name, which the door that opens onto it is given (door_stop)' },
                offset: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: "how far the car and room void move from the lift's own frame to stand at this stop [x, y, z], feet",
                },
                matrix: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 16,
                  maxItems: 16,
                  description: "the stop's whole transform, 16 numbers in the order a lift's stops read back (the translation is the 13th to 15th); use it to keep a turned stop as it is",
                },
              },
              required: ['name'],
              additionalProperties: false,
              description: 'a stop: its name and exactly one of offset or matrix',
            },
            maxItems: 31,
            description: 'the stops, at most 31, each with a name of its own; stored in name order',
          },
        },
        required: ['car', 'roomVoid', 'stops'],
        additionalProperties: false,
        description: 'the lift',
      },
      opts: {
        type: 'object',
        properties: { group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" } },
        additionalProperties: false,
        description: 'its options',
      },
    },
  },
  setLiftStops: {
    summary: "Replaces a lift's stops; they read back in name order.",
    params: {
      stops: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            name: { type: 'string', description: 'its name, which the door that opens onto it is given (door_stop)' },
            offset: {
              type: 'array',
              items: { type: 'number' },
              minItems: 3,
              maxItems: 3,
              description: "how far the car and room void move from the lift's own frame to stand at this stop [x, y, z], feet",
            },
            matrix: {
              type: 'array',
              items: { type: 'number' },
              minItems: 16,
              maxItems: 16,
              description: "the stop's whole transform, 16 numbers in the order a lift's stops read back (the translation is the 13th to 15th); use it to keep a turned stop as it is",
            },
          },
          required: ['name'],
          additionalProperties: false,
          description: 'a stop: its name and exactly one of offset or matrix',
        },
        maxItems: 31,
        description: 'the stops, at most 31, each with a name of its own; stored in name order',
      },
    },
  },
  addDoorBetween: {
    summary: 'Adds a door between two rooms or a room and a Hull part, at a point on their wall. On a room Drydock keeps: join_rooms.',
    params: {
      at: {
        type: 'object',
        properties: {
          center: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: 'a point on the shared wall; the door stands on the floor below it',
          },
          width: { type: 'number', description: 'its width, feet; 38 in (3.17 ft) by default, 40 in (3.33 ft) for a hull door; at least 38 in' },
          height: { type: 'number', description: 'its height from the floor, feet; 80 in (6.67 ft) by default; at least 2 m (6.56 ft)' },
        },
        required: ['center'],
        additionalProperties: false,
        description: 'where the door goes',
      },
      opts: {
        type: 'object',
        properties: {
          hull: { type: 'boolean', description: 'the second part is a Hull: a door out of the ship' },
          texIndex: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
        },
        additionalProperties: false,
        description: "the door's options",
      },
    },
  },
  addBoardingRamp: {
    summary: "Makes a hull door's open stair a ramp the game boards.",
    params: {
      spec: {
        type: 'object',
        properties: {
          out: { enum: ['+x', '-x', '+y', '-y'], description: "the axis it runs along and which way is out of the ship: '-y' for a stern ramp" },
          surface: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[along, z]' },
            minItems: 2,
            description: 'the walking surface from the sill outward, each point further out than the one before',
          },
          roomInner: { type: 'number', description: "where the ramp's room void starts inside the doorway" },
          roomTop: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[along, z]' },
            description: "the room void's top, from roomInner outward",
          },
          shutInner: { type: 'number', description: 'where the shut-state hull void starts, outside the shut door' },
          shutTop: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[along, z]' },
            description: "that void's top, from shutInner outward",
          },
          pathPastFootFt: { type: 'number', minimum: 0, description: 'no longer used; a finite number, 0 or more' },
          switches: {
            type: 'object',
            properties: {
              inside: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the inside switch, put at hand height over the sill' },
              outside: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: 'the outside switch, put at hand height over the ground',
              },
            },
            description: "the door's switches, [x, y, z] with z ignored; left out, each stays where it is",
          },
          ground: { type: 'number', description: "the ground's z; where the landed ship stands by default" },
          across: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: "the ramp's extent across; the door's by default" },
          group: { type: 'string', description: "the group the barrier and room void go in; the doorway void's by default" },
          laterScale: { type: 'number', description: 'the scale the design is given afterwards with scaleShip; 1 by default' },
        },
        required: ['out', 'surface', 'roomInner', 'roomTop', 'shutInner', 'shutTop', 'pathPastFootFt'],
        description: 'the ramp, in its own terms: "along" values are coordinates on the axis it runs along, and each profile is [along, z] points',
      },
    },
  },
  addRampPath: {
    summary: "Lays the crew path down a hull door's ramp, after generateWalkPaths, with addBoardingRamp's spec.",
    params: {
      spec: {
        type: 'object',
        properties: {
          out: { enum: ['+x', '-x', '+y', '-y'], description: "the axis it runs along and which way is out of the ship: '-y' for a stern ramp" },
          surface: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[along, z]' },
            minItems: 2,
            description: 'the walking surface from the sill outward, each point further out than the one before',
          },
          roomInner: { type: 'number', description: "where the ramp's room void starts inside the doorway" },
          roomTop: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[along, z]' },
            description: "the room void's top, from roomInner outward",
          },
          shutInner: { type: 'number', description: 'where the shut-state hull void starts, outside the shut door' },
          shutTop: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[along, z]' },
            description: "that void's top, from shutInner outward",
          },
          pathPastFootFt: { type: 'number', minimum: 0, description: 'no longer used; a finite number, 0 or more' },
          switches: {
            type: 'object',
            properties: {
              inside: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the inside switch, put at hand height over the sill' },
              outside: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: 'the outside switch, put at hand height over the ground',
              },
            },
            description: "the door's switches, [x, y, z] with z ignored; left out, each stays where it is",
          },
          ground: { type: 'number', description: "the ground's z; where the landed ship stands by default" },
          across: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: "the ramp's extent across; the door's by default" },
          group: { type: 'string', description: "the group the barrier and room void go in; the doorway void's by default" },
          laterScale: { type: 'number', description: 'the scale the design is given afterwards with scaleShip; 1 by default' },
        },
        required: ['out', 'surface', 'roomInner', 'roomTop', 'shutInner', 'shutTop', 'pathPastFootFt'],
        description: 'the ramp, in its own terms: "along" values are coordinates on the axis it runs along, and each profile is [along, z] points',
      },
    },
  },
  addWindow: {
    summary: 'Cuts a lined, glazed window through a room wall, hull or both. For a room Drydock keeps: join_rooms.',
    params: {
      where: {
        type: 'object',
        properties: {
          room: { type: 'integer', description: 'the Room part whose wall it opens' },
          hull: {
            anyOf: [{ type: 'integer' }, { type: 'array', items: { type: 'integer' } }],
            description: 'the Hull part whose skin it opens, or several that meet edge to edge (the first takes the lining)',
          },
          through: { type: 'array', items: { type: 'integer' }, description: 'Mesh walls or linings between the two, cut too' },
        },
        additionalProperties: false,
        description: 'what the window goes through: a room, a hull, or both',
      },
      at: {
        type: 'object',
        properties: {
          center: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: "the opening's middle, on the wall or skin or within 4 ft of it",
          },
          width: { type: 'number', description: 'width, feet' },
          height: { type: 'number', description: 'height, feet' },
          radius: { type: 'number', description: 'corner radius, feet; 0 by default' },
          polygon: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[across, up]' },
            minItems: 3,
            description: 'corners in feet from the middle, across to the right as seen from outside',
          },
          direction: {
            anyOf: [{ enum: ['skin', 'straight'] }, { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' }],
            description: "which way it runs out: 'skin' (the default), 'straight', or a vector out of the ship",
          },
          up: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'which way is up on it' },
        },
        required: ['center'],
        additionalProperties: false,
        description: 'rectangle (width, height, radius) or polygon',
      },
      opts: {
        type: 'object',
        properties: {
          glass: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              opacity: { type: 'number', minimum: 0, maximum: 1, description: '0 (clear) to 1 (opaque); 0.25 by default' },
              inset: { type: 'number', description: 'feet in from the skin; 0 by default' },
              plating: { type: 'boolean', description: "keep the plating's texture and paint, as the game's jig does" },
              smooth: { type: 'boolean', description: "shade it as one curved pane (the default); false keeps the skin's own shading" },
            },
            additionalProperties: false,
            description: 'the glass',
          },
          jamb: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              splay: { type: 'number', minimum: -70, maximum: 70, description: 'degrees it opens inwards, -70 to 70' },
              eye: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: 'a point in the room: the jamb runs along the lines of sight from there',
              },
            },
            additionalProperties: false,
            description: "the lining between the walls; the hull's looks unless given",
          },
          frame: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              width: { type: 'number', description: 'how wide, feet' },
              depth: { type: 'number', description: 'how far it stands off the wall, feet; 0.15 by default' },
              side: { enum: ['outside', 'inside', 'both'], description: 'where; outside by default' },
            },
            required: ['width'],
            additionalProperties: false,
            description: 'a raised rim round the opening, a Mesh part',
          },
          mullions: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              vertical: { type: 'integer', description: 'how many up and down' },
              horizontal: { type: 'integer', description: 'how many across' },
              width: { type: 'number', description: 'how wide, feet; 0.2 by default' },
              depth: { type: 'number', description: 'how deep, feet; 0.3 by default' },
            },
            additionalProperties: false,
            description: 'bars across the glass, a Mesh part',
          },
          row: {
            type: 'object',
            properties: {
              count: { type: 'integer', description: 'how many' },
              spacing: { type: 'number', description: 'feet from middle to middle' },
              along: { enum: ['across', 'up'], description: 'which way the row runs; across by default' },
            },
            required: ['count', 'spacing'],
            additionalProperties: false,
            description: 'a row of windows, its middle at center',
          },
          panes: {
            enum: ['each', 'all', 'pane'],
            description: "'each' window its own Window part (the default), 'all' one part, or each 'pane' between bars its own",
          },
          blind: { enum: ['refuse', 'allow'], description: "'allow' makes a window that sees nothing all the same; 'refuse' by default" },
          group: { type: 'string', description: "the glass's group; the room's by default" },
        },
        additionalProperties: false,
        description: "the window's options",
      },
    },
  },
  addWindscreen: {
    summary: 'Cuts the window a seat needs to see out.',
    params: {
      where: {
        type: 'object',
        properties: {
          room: { type: 'integer', description: 'the Room part whose wall it opens' },
          hull: {
            anyOf: [{ type: 'integer' }, { type: 'array', items: { type: 'integer' } }],
            description: 'the Hull part whose skin it opens, or several that meet edge to edge (the first takes the lining)',
          },
          through: { type: 'array', items: { type: 'integer' }, description: 'Mesh walls or linings between the two, cut too' },
        },
        additionalProperties: false,
        description: 'what the window goes through: a room, a hull, or both',
      },
      at: {
        type: 'object',
        properties: {
          eye: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the eye: a point in the room' },
          aim: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'which way it looks; [0, 1, 0] by default' },
          up: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'which way is up to it; [0, 0, 1] by default' },
          left: { type: 'number', minimum: 1, maximum: 75, description: 'degrees, 1 to 75' },
          right: { type: 'number', minimum: 1, maximum: 75, description: 'degrees, 1 to 75' },
          upward: { type: 'number', minimum: 1, maximum: 75, description: 'degrees, 1 to 75' },
          downward: { type: 'number', minimum: 1, maximum: 75, description: 'degrees, 1 to 75' },
          radius: { type: 'number', description: 'corner radius, feet; 0 by default' },
        },
        required: ['eye', 'left', 'right', 'upward', 'downward'],
        additionalProperties: false,
        description: 'the eye and how far it sees',
      },
      opts: {
        type: 'object',
        properties: {
          glass: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              opacity: { type: 'number', minimum: 0, maximum: 1, description: '0 (clear) to 1 (opaque); 0.25 by default' },
              inset: { type: 'number', description: 'feet in from the skin; 0 by default' },
              plating: { type: 'boolean', description: "keep the plating's texture and paint, as the game's jig does" },
              smooth: { type: 'boolean', description: "shade it as one curved pane (the default); false keeps the skin's own shading" },
            },
            additionalProperties: false,
            description: 'the glass',
          },
          jamb: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              splay: { type: 'number', minimum: -70, maximum: 70, description: 'degrees it opens inwards, -70 to 70' },
              eye: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: 'a point in the room: the jamb runs along the lines of sight from there',
              },
            },
            additionalProperties: false,
            description: "the lining between the walls; the hull's looks unless given",
          },
          frame: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              width: { type: 'number', description: 'how wide, feet' },
              depth: { type: 'number', description: 'how far it stands off the wall, feet; 0.15 by default' },
              side: { enum: ['outside', 'inside', 'both'], description: 'where; outside by default' },
            },
            required: ['width'],
            additionalProperties: false,
            description: 'a raised rim round the opening, a Mesh part',
          },
          mullions: {
            type: 'object',
            properties: {
              slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
              colour: {
                type: 'array',
                items: { type: 'number', minimum: 0, maximum: 1 },
                minItems: 3,
                maxItems: 3,
                description: 'a paint color [r, g, b], 0 to 1 each',
              },
              color: { type: 'array', items: { type: 'number', minimum: 0, maximum: 1 }, minItems: 3, maxItems: 3, description: 'the same as colour' },
              colourTheme: { type: 'integer', description: 'a theme color index' },
              colorTheme: { type: 'integer', description: 'the same as colourTheme' },
              selfIllumination: { type: 'number', minimum: 0, maximum: 1, description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { type: 'number', description: 'shine' },
              reflectivity: { type: 'number', description: 'reflectivity' },
              vertical: { type: 'integer', description: 'how many up and down' },
              horizontal: { type: 'integer', description: 'how many across' },
              width: { type: 'number', description: 'how wide, feet; 0.2 by default' },
              depth: { type: 'number', description: 'how deep, feet; 0.3 by default' },
            },
            additionalProperties: false,
            description: 'bars across the glass, a Mesh part',
          },
          panes: {
            enum: ['each', 'all', 'pane'],
            description: "'each' window its own Window part (the default), 'all' one part, or each 'pane' between bars its own",
          },
          blind: { enum: ['refuse', 'allow'], description: "'allow' makes a window that sees nothing all the same; 'refuse' by default" },
          group: { type: 'string', description: "the glass's group; the room's by default" },
        },
        additionalProperties: false,
        description: "the windscreen's options (as addWindow's, without row)",
      },
    },
  },
  generateWalkPaths: {
    summary: 'Builds a joined walk-path network through the rooms and doors to every station, berth and post. An older edit: the generate_walk_paths tool sends layCrewPaths.',
    params: {
      opts: {
        type: 'object',
        properties: { replace: { type: 'boolean', description: 'remove the walk paths it can rebuild first; false keeps and joins them' } },
        description: 'its options',
      },
    },
  },
  repair: {
    summary: 'Fixes a check problem with its repair.',
    params: {
      problem: {
        type: 'object',
        properties: {
          id: { type: 'string', description: "the problem's id" },
          severity: { enum: ['error', 'warning', 'note'], description: 'how bad it is' },
          blocksFinalize: { type: 'boolean', description: 'whether it stops Finalize' },
          source: { enum: ['game', 'designer'], description: 'who raises it' },
          shownByGame: { type: 'boolean', description: 'whether the game shows it' },
          title: { type: 'string', description: 'its title' },
          detail: { type: 'string', description: 'its detail' },
          fix: { type: 'string', description: 'how to fix it' },
          parts: { type: 'array', items: { type: 'integer' }, description: 'the parts it is about' },
          points: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' },
            description: 'the points it is about',
          },
          repair: { type: 'string', description: 'its repair' },
        },
        required: ['id', 'severity', 'blocksFinalize', 'source', 'shownByGame', 'title', 'detail', 'fix', 'parts'],
        description: 'as checkDesign gave it, whole',
      },
    },
  },
  placeKit: {
    summary: 'Copies kit pieces from a library design into this one, each moved by its matrix and put in a group.',
    params: {
      library: { type: 'object', description: 'the library design, as loadDesign gives it (it holds bytes, so JSON cannot carry it)' },
      placements: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            piece: { type: 'string', description: "the piece's name (its group in the library)" },
            matrix: {
              type: 'array',
              items: { type: 'number' },
              minItems: 16,
              maxItems: 16,
              description: 'a transform: 16 numbers, a 4x4 matrix row by row, bottom row 0, 0, 0, 1',
            },
            group: { type: 'string', description: "the group its parts go in, a room's name" },
          },
          required: ['piece', 'matrix', 'group'],
          description: 'one copy of a piece',
        },
        description: 'the copies to place',
      },
    },
  },
  placeProps: {
    summary: "Places props from a prop library, each moved from its prop's frame by its matrix, linked to the library or appended.",
    params: {
      lib: {
        type: 'object',
        description: "the prop library: { design, companion, path }, its design as loadDesign gives it (it holds bytes, so JSON cannot carry it) and its path from this design's folder",
      },
      placements: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            prop: { type: 'string', description: "the prop's key in the library, like prop-1" },
            matrix: {
              type: 'array',
              items: { type: 'number' },
              minItems: 16,
              maxItems: 16,
              description: 'a transform: 16 numbers, a 4x4 matrix row by row, bottom row 0, 0, 0, 1',
            },
            roomGroup: { anyOf: [{ type: 'string' }, { type: 'null' }], description: "the group its room parts take (a room's name); null keeps the library's" },
            backGroup: { anyOf: [{ type: 'string' }, { type: 'null' }], description: "a door prop's back room group; null keeps the library's" },
          },
          required: ['prop', 'matrix', 'roomGroup'],
          description: 'one copy of a prop',
        },
        description: 'the props to place',
      },
      linked: { type: 'boolean', description: 'true (the default) keeps the props linked to the library; false appends plain copies' },
    },
  },
  revertPropOverrides: {
    summary: "Resets a placed prop or part to the library's; deleted parts come back. Not in run_script.",
    params: {
      target: {
        oneOf: [
          {
            type: 'object',
            properties: { placed: { type: 'string', description: "the placed prop's key, like placed-1" } },
            required: ['placed'],
            additionalProperties: false,
            description: 'a whole placed prop',
          },
          {
            type: 'object',
            properties: { part: { type: 'integer', minimum: 0, maximum: 65535, description: "the part's id" } },
            required: ['part'],
            additionalProperties: false,
            description: 'one placed part',
          },
        ],
        description: '{ placed } or { part }',
      },
    },
  },
  updateProps: {
    summary: 'Brings out-of-date placed props up to their library, keeping local changes, with a note for each change kept back. Needs the companion: not in run_script.',
    params: {
      libs: {
        type: 'object',
        description: "the libraries as read now, by library ref key: { 'lib-1': { design, companion, path } }, each design as loadDesign gives it (it holds bytes, so JSON cannot carry it)",
      },
      only: {
        type: 'array',
        items: { type: 'string', description: "a prop's key in the library, like prop-1" },
        description: 'the props to update; all of them when left out',
      },
    },
  },
  duplicatePlacedProps: {
    summary: 'Copies placed props, moved by the matrix, each a new placed copy. Not in run_script.',
    params: {
      placed: {
        type: 'array',
        items: { type: 'string', description: "a placed prop's key, like placed-1" },
        minItems: 1,
        description: 'the placed props to duplicate',
      },
    },
  },
  pasteParts: {
    summary: "Copies a clip's parts (clipOf) into this design under new ids, moved by the matrix, their palette slots carried.",
    params: { clip: { type: 'object', description: 'the clip, as clipOf gives it: a design (it holds bytes, so JSON cannot carry it)' } },
  },
  scaleShip: { summary: 'Scales the ship about the origin, allocations and references too.', params: {} },
  setVolumes: {
    summary: "Sets volumes in order as the game's dialog takes each slider: over the hull volume the others give way, framework first; under it framework takes the spare.",
    params: {
      set: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            key: {
              type: 'string',
              description: "the volume: armor, framework, capacitor, cryo, fuel, hold, lifeSupport, maneuverDrive, powerPlant, sensors or shields, or 'bay:<part id>' or 'ftl:<part id>'",
            },
            m3: { type: 'integer', minimum: 0, description: 'whole cubic meters' },
          },
          required: ['key', 'm3'],
          additionalProperties: false,
          description: 'one volume',
        },
        minItems: 1,
        description: 'the volumes to set, in order',
      },
      opts: {
        type: 'object',
        properties: {
          rebalance: {
            type: 'boolean',
            description: "true (the default): the game's rule after each; false: stored as given, and a total over the hull volume is refused",
          },
        },
        additionalProperties: false,
        description: 'how they are set',
      },
    },
  },
  fitVolumes: { summary: 'Fits volumes to the measured hull volume; the framework gives way or takes the spare.', params: {} },
  setModule: {
    summary: 'Swaps one of the six design-level modules (cnc, hull, lifeSupport, maneuverDrive, powerPlant, capacitor) for another of that system.',
    params: {},
  },
  setStationPads: {
    summary: "Sets a transporter station's pads, where people beam from and to: how many (those there stay), or where each is.",
    params: {
      pads: {
        anyOf: [
          { type: 'integer', minimum: 0, maximum: 255 },
          { type: 'array', items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 }, maxItems: 255 },
        ],
        description: "how many pads, or the place [x, y, z] of each, on the floor of the station's own room. One pad carries one person a transport and takes one unit of capacitor power",
      },
    },
  },
  setFiringPoint: {
    summary: "Sets where a fire control station or console fires from: its own middle, or a place anywhere on the ship, such as the tip of a crystal in front of the bay.",
    params: {
      to: {
        anyOf: [
          { enum: ['station'], description: "the station's own middle, which goes with it" },
          {
            type: 'object',
            properties: {
              at: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the place in the ship, feet; it stays there when the station moves' },
              part: { type: 'integer', minimum: 0, description: 'a part the point goes with when that one moves' },
            },
            required: ['at'],
            additionalProperties: false,
            description: 'a place in the ship',
          },
        ],
        description: "'station', or a place",
      },
    },
  },
  setPartModule: {
    summary: "Swaps the module of a station, console or turret for another of its system (partModule's fits); nothing else in the part changes.",
    params: {},
  },
  autoUV: {
    summary: "Lays UVs, charts or a wrap round a lofted shape, a repeat tileFt wide; set the slot's image first.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      opts: {
        type: 'object',
        properties: {
          tileFt: { type: 'number', exclusiveMinimum: 0, description: 'feet across one texture repeat' },
          slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
          creaseDeg: { type: 'number', minimum: 0, maximum: 180, description: 'neighbors within this share a chart; 0 to 180, 30 by default' },
          material: { type: 'string', description: "'library:<name>' puts the faces on a slot holding that library texture" },
          stagger: { anyOf: [{ type: 'boolean' }, { type: 'integer' }], description: 'move each chart by a seeded offset: true, or a whole-number seed' },
          rotatable: {
            type: 'boolean',
            description: 'with stagger, also turn each chart a seeded number of quarter turns (half turns on an image that is not square)',
          },
          projection: { enum: ['charts', 'wrap'], description: "'charts' (the default) or 'wrap' for lofted and swept shapes" },
          axis: {
            anyOf: [{ enum: ['x', 'y', 'z'] }, { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' }],
            description: 'wrap only: the axis along the shape; found when left out',
          },
          seam: {
            anyOf: [
              { enum: ['front', 'back', 'left', 'right', 'top', 'bottom'] },
              { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' },
            ],
            description: 'wrap only: which side the seam lies; underneath by default',
          },
          repeats: { type: 'number', description: 'wrap only: repeats round the section' },
          evenDensity: { type: 'boolean', description: 'wrap only: split at hard creases across the axis' },
          keepShape: { type: 'boolean', description: 'wrap only: let the texture shrink along as it does round' },
        },
        required: ['tileFt'],
        description: 'the layout',
      },
    },
  },
  transformUV: {
    summary: 'Scales, turns and moves UVs, islands or corners about a pivot.',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      t: {
        type: 'object',
        properties: {
          offset: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v] to move by' },
          rotateDeg: { type: 'number', description: 'degrees to turn, counter-clockwise' },
          scale: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[su, sv], neither 0' },
          target: {
            anyOf: [
              { const: 'faces' },
              {
                type: 'object',
                properties: {
                  islands: {
                    type: 'array',
                    items: { type: 'string', description: 'an island id as uv_islands gives it, like 7/-/0/b' },
                    description: 'the islands',
                  },
                },
                required: ['islands'],
                description: 'islands',
              },
              {
                type: 'object',
                properties: {
                  corners: {
                    type: 'array',
                    items: {
                      type: 'object',
                      properties: {
                        part: { type: 'integer', minimum: 0, description: 'a part id' },
                        state: {
                          type: 'integer',
                          minimum: 0,
                          maximum: 255,
                          description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
                        },
                        face: { type: 'integer', minimum: 0, description: 'a stored face, just that one (list_faces numbers gives a face its stored faces)' },
                        corner: { type: 'integer', minimum: 0, description: 'the corner in tris order, 3 a triangle' },
                      },
                      required: ['part', 'face', 'corner'],
                      description: 'a corner',
                    },
                    description: 'the corners',
                  },
                },
                required: ['corners'],
                description: 'corners',
              },
            ],
            description: "what moves: 'faces' (the default: every corner of the faces), { islands } read from the faces, or { corners }",
          },
          pivot: {
            anyOf: [{ enum: ['bounds', 'each'] }, { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'a UV [u, v]' }],
            description: "about what: 'bounds' (the default: the middle of the target's UV bounds), 'each' (every island about its own), or a UV",
          },
          layer: { enum: ['base', 'effect'], description: "the faces' UVs ('base', the default) or their effect UVs ('effect')" },
          aspect: {
            type: 'number',
            description: "the image's width over its height, so a turn keeps the faces' shape on an image that isn't square (1 by default: the game's own turn, in plain UV)",
          },
          allStates: { type: 'boolean', description: "copy the result to every other state's same face (a door's leaves, say)" },
          keepLook: { type: 'boolean', description: "re-lay a picture's pixels so the faces keep their look (false by default: the UVs slide over the image)" },
          sources: { type: 'object', description: 'the source PNGs by texture id; the host fills these from the textures folder' },
        },
        description: 'the transform, in repeats',
      },
    },
  },
  splitLengthwise: {
    summary: 'Divides flat four-sided faces into strips along the part, for straight panel lines.',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      opts: {
        type: 'object',
        properties: {
          strips: { anyOf: [{ type: 'integer', minimum: 2, maximum: 16 }, { const: 'auto' }], description: "2 to 16 strips, or 'auto' (the default)" },
          axis: {
            anyOf: [{ enum: ['x', 'y', 'z'] }, { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' }],
            description: "the part's length; found when left out",
          },
        },
        description: 'the split',
      },
    },
  },
  setUVs: {
    summary: "Sets one face's UVs, [u, v] per triangle corner.",
    params: {
      face: {
        type: 'object',
        properties: {
          part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
          face: { type: 'integer', minimum: 0, description: "a stored face of the part (or the state), just that one" },
        },
        required: ['part', 'face'],
        description: 'the face',
      },
      uvs: {
        type: 'array',
        items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
        description: 'one [u, v] per triangle corner, three per triangle in order',
      },
    },
  },
  atlasUV: {
    summary: 'Packs faces as islands on one sheet at one density.',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      opts: {
        type: 'object',
        properties: {
          slot: { type: 'integer', minimum: 0, maximum: 14, description: 'a palette slot, 0 to 14' },
          imagePx: {
            type: 'integer',
            minimum: 1,
            maximum: 2048,
            description: "the sheet's side in pixels, 1 to 2048 (the game scales a larger palette image down); 512 by default",
          },
          marginPx: { type: 'integer', minimum: 0, description: 'pixels between islands; 8 by default, or a quarter of the side on a smaller sheet' },
        },
        required: ['slot'],
        description: 'the sheet',
      },
    },
  },
  setEffectUV: {
    summary: "Effect UVs: 'frame' each face, or 'flat' for an even pulse.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
    },
  },
  applyLook: {
    summary: "Named look: 'light strip', 'animated sign', 'flat colour', 'glass' or 'lamp'.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
    },
  },
  setFinish: {
    summary: 'Sets paint, color theme, opacity, shine, reflectivity and self-illumination.',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      patch: {
        type: 'object',
        properties: {
          paint: {
            anyOf: [
              {
                type: 'object',
                properties: {
                  spec: { type: 'integer', minimum: -128, maximum: 127, description: '1 for RGB' },
                  a: { type: 'integer', minimum: 0, maximum: 65535, description: 'alpha, 0 to 65535' },
                  r: { type: 'integer', minimum: 0, maximum: 65535, description: 'red, 0 to 65535' },
                  g: { type: 'integer', minimum: 0, maximum: 65535, description: 'green, 0 to 65535' },
                  b: { type: 'integer', minimum: 0, maximum: 65535, description: 'blue, 0 to 65535' },
                  pad: { type: 'integer', minimum: 0, maximum: 65535, description: '0' },
                },
                required: ['spec', 'a', 'r', 'g', 'b', 'pad'],
                description: 'a color as the file stores it',
              },
              { type: 'null' },
            ],
            description: 'the paint, a color as the file stores it (its alpha is how much it covers the texture); null clears it',
          },
          colorTheme: {
            anyOf: [{ type: 'integer', minimum: 0, maximum: 5 }, { type: 'null' }],
            description: "a theme color: 0 to 2 the exterior's primary, secondary, tertiary, 3 to 5 the interior's; it takes the paint's alpha; null clears it",
          },
          opacity: { type: 'number', description: '0 (invisible) to 1 (opaque)' },
          shine: { type: 'number', description: 'how tight the highlight is' },
          reflectivity: { type: 'number', description: 'how strong the highlight is' },
          selfIllumination: { type: 'number', description: '0 (lit by its surroundings) to 1 (shown at its own brightness)' },
        },
        additionalProperties: false,
        description: 'those left out stay',
      },
    },
  },
  setCornerGlow: {
    summary: "Glow color added to faces' corners, or a two-color fade; black clears.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      glow: {
        anyOf: [
          {
            type: 'array',
            items: { type: 'number', minimum: 0, maximum: 255 },
            minItems: 3,
            maxItems: 3,
            description: 'a color [r, g, b], 0 to 255 each',
          },
          {
            anyOf: [
              {
                type: 'object',
                properties: {
                  from: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'where it starts [x, y, z] in feet' },
                  to: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'where it ends' },
                  values: {
                    type: 'array',
                    items: {
                      type: 'array',
                      items: { type: 'number', minimum: 0, maximum: 255 },
                      minItems: 3,
                      maxItems: 3,
                      description: 'a color [r, g, b], 0 to 255 each',
                    },
                    minItems: 2,
                    maxItems: 2,
                    description: '[start, end]',
                  },
                },
                required: ['from', 'to', 'values'],
                description: 'a linear fade, held beyond each end',
              },
              {
                type: 'object',
                properties: {
                  center: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its center [x, y, z] in feet' },
                  radius: { type: 'number', exclusiveMinimum: 0, description: 'feet to the end value' },
                  values: {
                    type: 'array',
                    items: {
                      type: 'array',
                      items: { type: 'number', minimum: 0, maximum: 255 },
                      minItems: 3,
                      maxItems: 3,
                      description: 'a color [r, g, b], 0 to 255 each',
                    },
                    minItems: 2,
                    maxItems: 2,
                    description: '[start, end]',
                  },
                },
                required: ['center', 'radius', 'values'],
                description: 'a radial fade, held beyond the radius',
              },
            ],
            description: 'a fade of two values across the corners',
          },
        ],
        description: 'a color [r, g, b] (0 to 255 each), or a fade: { from, to, values: [start, end] } along a line, or { center, radius, values } outward',
      },
      at: {
        type: 'array',
        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a point [x, y, z] in feet' },
        description: 'only the corners at these points (within 0.0001 ft); every corner of the faces when left out',
      },
    },
  },
  setEffectIntensity: {
    summary: "Surface effect strength at faces' corners (game default 1), or a fade.",
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      value: {
        anyOf: [
          { type: 'number', description: 'the intensity' },
          {
            anyOf: [
              {
                type: 'object',
                properties: {
                  from: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'where it starts [x, y, z] in feet' },
                  to: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'where it ends' },
                  values: { type: 'array', items: { type: 'number', description: 'an intensity' }, minItems: 2, maxItems: 2, description: '[start, end]' },
                },
                required: ['from', 'to', 'values'],
                description: 'a linear fade, held beyond each end',
              },
              {
                type: 'object',
                properties: {
                  center: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its center [x, y, z] in feet' },
                  radius: { type: 'number', exclusiveMinimum: 0, description: 'feet to the end value' },
                  values: { type: 'array', items: { type: 'number', description: 'an intensity' }, minItems: 2, maxItems: 2, description: '[start, end]' },
                },
                required: ['center', 'radius', 'values'],
                description: 'a radial fade, held beyond the radius',
              },
            ],
            description: 'a fade of two values across the corners',
          },
        ],
        description: 'a number, or a fade: { from, to, values: [start, end] } along a line, or { center, radius, values } outward',
      },
      at: {
        type: 'array',
        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a point [x, y, z] in feet' },
        description: 'only the corners at these points (within 0.0001 ft); every corner of the faces when left out',
      },
    },
  },
  tieToSystem: {
    summary: 'Ties faces to a ship system, to show its surface effect; null unties.',
    params: {
      faces: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the part id' },
            faces: {
              anyOf: [{ const: 'all' }, { type: 'array', items: { type: 'integer', minimum: 0 } }],
              description: "'all' (the default) or face numbers; a number takes the whole face",
            },
            state: {
              anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { const: 'all' }],
              description: "for a door, landing gear, lift or turret: one state's faces, or 'all' (the default)",
            },
            include: { enum: ['default', 'all'], description: "'all' also takes the flat-color, overlay and effect faces a whole part otherwise skips" },
          },
          required: ['part'],
          description: "one part's faces to lay out",
        },
        description: 'the faces: one entry per part, e.g. [{ part: 12 }]',
      },
      system: {
        anyOf: [
          { enum: ['ftl', 'lifeSupport', 'maneuver', 'powerPlant', 'sensor', 'shield', 'transporter', 'weapon', 'capacitor'], description: 'the system' },
          { type: 'null' },
        ],
        description: 'the system, or null to untie (effect 0; effect UVs and intensity left)',
      },
      opts: {
        type: 'object',
        properties: {
          station: {
            type: 'integer',
            minimum: 0,
            maximum: 65535,
            description: "for 'ftl', 'weapon' and 'transporter': the engineer, fire control or transporter station whose effect number the faces follow, by part id",
          },
          index: { type: 'integer', minimum: 1, maximum: 10, description: "or the number itself: 1 to 4 for 'ftl', 1 to 10 for 'weapon' and 'transporter'" },
          layout: { enum: ['frame', 'flat'], description: "'frame' (the default) lays the effect frame over each face; 'flat' one texel, an even pulse" },
          intensity: { type: 'number', description: "the corners' effect intensity; 1 by default" },
          dimOwnGlow: { type: 'boolean', description: "lower the faces' own self-illumination and corner glow to at most 0.15 so the effect reads; true by default" },
        },
        additionalProperties: false,
        description: 'how the faces are tied',
      },
    },
  },
  addSectionLoft: {
    summary: "Lofts sections along an axis, frames or a path into a new or replaced Hull or Mesh part. Along an axis, a profile's [u, v] is [y, z] for x, [z, x] for y, [x, y] for z.",
    params: {
      spec: {
        anyOf: [
          {
            type: 'object',
            properties: {
              axis: { enum: ['x', 'y', 'z'], description: 'the axis the loft runs along' },
              sections: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    profile: {
                      anyOf: [
                        {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                          minItems: 3,
                          maxItems: 512,
                          description: "the section's [u, v] points in feet, in order round it (at most 512)",
                        },
                        {
                          type: 'object',
                          properties: {
                            roundedRect: {
                              type: 'object',
                              properties: {
                                width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                                height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                                radius: {
                                  anyOf: [
                                    { type: 'number', minimum: 0 },
                                    { type: 'array', items: { type: 'number', minimum: 0 }, minItems: 4, maxItems: 4, description: 'four radii' },
                                  ],
                                  description: 'the corner radius in feet, or four: the +u+v, -u+v, -u-v and +u-v corners; 0 leaves a corner square',
                                },
                                segments: { type: 'integer', minimum: 0, description: 'steps round each rounded corner; 4 by default' },
                              },
                              required: ['width', 'height', 'radius'],
                              additionalProperties: false,
                              description: 'the rectangle',
                            },
                          },
                          required: ['roundedRect'],
                          additionalProperties: false,
                          description: 'a rectangle centered on the origin with rounded corners (roundedRectProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            ellipse: {
                              type: 'object',
                              properties: {
                                width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                                height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                                segments: {
                                  type: 'integer',
                                  minimum: 3,
                                  maximum: 256,
                                  description: 'how many points the section has, counter-clockwise from (width / 2, 0); 16 by default. Give every section of a loft the same count and its sides are quads',
                                },
                              },
                              required: ['width', 'height'],
                              additionalProperties: false,
                              description: 'the ellipse',
                            },
                          },
                          required: ['ellipse'],
                          additionalProperties: false,
                          description: 'an ellipse centered on the origin (ellipseProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            spline: {
                              type: 'object',
                              properties: {
                                control: {
                                  type: 'array',
                                  items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                  minItems: 3,
                                  maxItems: 512,
                                  description: "the control points [u, v]; for 'bezier', end, handle, handle, end, ... (a multiple of 3, at least 6)",
                                },
                                points: {
                                  type: 'integer',
                                  minimum: 3,
                                  maximum: 512,
                                  description: 'how many points the section has, at least the number of spans, at most 512',
                                },
                                kind: {
                                  enum: ['catmull-rom', 'bezier'],
                                  description: "'catmull-rom' (the default) passes through every control point; 'bezier' through every third",
                                },
                              },
                              required: ['control', 'points'],
                              additionalProperties: false,
                              description: 'the curve',
                            },
                          },
                          required: ['spline'],
                          additionalProperties: false,
                          description: 'a smooth closed curve through control points (splineProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            mirror: {
                              type: 'object',
                              properties: {
                                half: {
                                  type: 'array',
                                  items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                  minItems: 3,
                                  maxItems: 512,
                                  description: 'points from the axis round one side back to it, both ends on the axis',
                                },
                                axis: { enum: ['u', 'v'], description: "the axis mirrored across: 'v' (the default) or 'u'" },
                              },
                              required: ['half'],
                              additionalProperties: false,
                              description: 'the half',
                            },
                          },
                          required: ['mirror'],
                          additionalProperties: false,
                          description: 'one half of a section, mirrored to make the whole (mirrorProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            chamfered: {
                              type: 'object',
                              properties: {
                                points: {
                                  type: 'array',
                                  items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                  minItems: 3,
                                  maxItems: 512,
                                  description: 'its corners [u, v]',
                                },
                                chamfer: {
                                  anyOf: [{ type: 'number', minimum: 0 }, { type: 'array', items: { type: 'number', minimum: 0 } }],
                                  description: 'feet cut from every corner, or one number per corner (0 leaves a corner sharp)',
                                },
                              },
                              required: ['points', 'chamfer'],
                              additionalProperties: false,
                              description: 'the polygon',
                            },
                          },
                          required: ['chamfered'],
                          additionalProperties: false,
                          description: 'a polygon with its corners cut (chamferedProfile)',
                        },
                      ],
                      description: 'a section: [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered }',
                    },
                    at: { type: 'number', description: 'its place along the axis, feet' },
                  },
                  required: ['profile', 'at'],
                  additionalProperties: false,
                  description: 'a section',
                },
                minItems: 2,
                description: 'the sections in order along the axis, ascending or descending; two at one place make a step',
              },
              caps: {
                enum: ['both', 'start', 'end', 'none'],
                description: "the ends closed: 'both' (the default), 'start' (the first section's), 'end' or 'none'; an open loft is added with a note",
              },
              shading: { enum: ['smooth', 'flat'], description: "'smooth' (the default) or 'flat' sides; caps are flat" },
              uv: {
                enum: ['along', 'none'],
                description: "'along' (the default): u round each section, v along the loft; 'none': each face's own planar UVs",
              },
              uvTileFt: { type: 'number', minimum: 0.0001, description: "feet along the loft that v runs 0 to 1 over, with one tile round it; left out, tiles of 2 m both ways, whole ones round" },
              match: {
                enum: ['exact', 'arc-length'],
                description: "'exact' (the default): every section has the same number of points; 'arc-length': points are added to the smaller ones, shared among their edges by length",
              },
              round: { type: 'object', properties: { start: { type: 'number', exclusiveMinimum: 0, description: 'radius, feet' }, end: { type: 'number', exclusiveMinimum: 0, description: 'radius, feet' } }, additionalProperties: false, description: 'an end rounded by a radius in feet, for a closed end; the loft keeps its length' },
            },
            required: ['axis', 'sections'],
            additionalProperties: false,
            description: 'sections across a world axis',
          },
          {
            type: 'object',
            properties: {
              frames: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    origin: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the section's origin [x, y, z], feet" },
                    u: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the section's u direction, unit length" },
                    v: {
                      type: 'array',
                      items: { type: 'number' },
                      minItems: 3,
                      maxItems: 3,
                      description: "the section's v direction, unit length and square to u; the loft runs along u × v",
                    },
                    profile: {
                      anyOf: [
                        {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                          minItems: 3,
                          maxItems: 512,
                          description: "the section's [u, v] points in feet, in order round it (at most 512)",
                        },
                        {
                          type: 'object',
                          properties: {
                            roundedRect: {
                              type: 'object',
                              properties: {
                                width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                                height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                                radius: {
                                  anyOf: [
                                    { type: 'number', minimum: 0 },
                                    { type: 'array', items: { type: 'number', minimum: 0 }, minItems: 4, maxItems: 4, description: 'four radii' },
                                  ],
                                  description: 'the corner radius in feet, or four: the +u+v, -u+v, -u-v and +u-v corners; 0 leaves a corner square',
                                },
                                segments: { type: 'integer', minimum: 0, description: 'steps round each rounded corner; 4 by default' },
                              },
                              required: ['width', 'height', 'radius'],
                              additionalProperties: false,
                              description: 'the rectangle',
                            },
                          },
                          required: ['roundedRect'],
                          additionalProperties: false,
                          description: 'a rectangle centered on the origin with rounded corners (roundedRectProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            ellipse: {
                              type: 'object',
                              properties: {
                                width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                                height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                                segments: {
                                  type: 'integer',
                                  minimum: 3,
                                  maximum: 256,
                                  description: 'how many points the section has, counter-clockwise from (width / 2, 0); 16 by default. Give every section of a loft the same count and its sides are quads',
                                },
                              },
                              required: ['width', 'height'],
                              additionalProperties: false,
                              description: 'the ellipse',
                            },
                          },
                          required: ['ellipse'],
                          additionalProperties: false,
                          description: 'an ellipse centered on the origin (ellipseProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            spline: {
                              type: 'object',
                              properties: {
                                control: {
                                  type: 'array',
                                  items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                  minItems: 3,
                                  maxItems: 512,
                                  description: "the control points [u, v]; for 'bezier', end, handle, handle, end, ... (a multiple of 3, at least 6)",
                                },
                                points: {
                                  type: 'integer',
                                  minimum: 3,
                                  maximum: 512,
                                  description: 'how many points the section has, at least the number of spans, at most 512',
                                },
                                kind: {
                                  enum: ['catmull-rom', 'bezier'],
                                  description: "'catmull-rom' (the default) passes through every control point; 'bezier' through every third",
                                },
                              },
                              required: ['control', 'points'],
                              additionalProperties: false,
                              description: 'the curve',
                            },
                          },
                          required: ['spline'],
                          additionalProperties: false,
                          description: 'a smooth closed curve through control points (splineProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            mirror: {
                              type: 'object',
                              properties: {
                                half: {
                                  type: 'array',
                                  items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                  minItems: 3,
                                  maxItems: 512,
                                  description: 'points from the axis round one side back to it, both ends on the axis',
                                },
                                axis: { enum: ['u', 'v'], description: "the axis mirrored across: 'v' (the default) or 'u'" },
                              },
                              required: ['half'],
                              additionalProperties: false,
                              description: 'the half',
                            },
                          },
                          required: ['mirror'],
                          additionalProperties: false,
                          description: 'one half of a section, mirrored to make the whole (mirrorProfile)',
                        },
                        {
                          type: 'object',
                          properties: {
                            chamfered: {
                              type: 'object',
                              properties: {
                                points: {
                                  type: 'array',
                                  items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                  minItems: 3,
                                  maxItems: 512,
                                  description: 'its corners [u, v]',
                                },
                                chamfer: {
                                  anyOf: [{ type: 'number', minimum: 0 }, { type: 'array', items: { type: 'number', minimum: 0 } }],
                                  description: 'feet cut from every corner, or one number per corner (0 leaves a corner sharp)',
                                },
                              },
                              required: ['points', 'chamfer'],
                              additionalProperties: false,
                              description: 'the polygon',
                            },
                          },
                          required: ['chamfered'],
                          additionalProperties: false,
                          description: 'a polygon with its corners cut (chamferedProfile)',
                        },
                      ],
                      description: 'a section: [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered }',
                    },
                  },
                  required: ['origin', 'u', 'v', 'profile'],
                  additionalProperties: false,
                  description: 'a section on its frame',
                },
                minItems: 2,
                description: 'the sections in order; neighbors must not cross',
              },
              caps: {
                enum: ['both', 'start', 'end', 'none'],
                description: "the ends closed: 'both' (the default), 'start' (the first section's), 'end' or 'none'; an open loft is added with a note",
              },
              shading: { enum: ['smooth', 'flat'], description: "'smooth' (the default) or 'flat' sides; caps are flat" },
              uv: {
                enum: ['along', 'none'],
                description: "'along' (the default): u round each section, v along the loft; 'none': each face's own planar UVs",
              },
              uvTileFt: { type: 'number', minimum: 0.0001, description: "feet along the loft that v runs 0 to 1 over, with one tile round it; left out, tiles of 2 m both ways, whole ones round" },
              match: {
                enum: ['exact', 'arc-length'],
                description: "'exact' (the default): every section has the same number of points; 'arc-length': points are added to the smaller ones, shared among their edges by length",
              },
              round: { type: 'object', properties: { start: { type: 'number', exclusiveMinimum: 0, description: 'radius, feet' }, end: { type: 'number', exclusiveMinimum: 0, description: 'radius, feet' } }, additionalProperties: false, description: 'an end rounded by a radius in feet, for a closed end; the loft keeps its length' },
            },
            required: ['frames'],
            additionalProperties: false,
            description: 'sections on given frames',
          },
          {
            type: 'object',
            properties: {
              path: {
                anyOf: [
                  {
                    type: 'array',
                    items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' },
                    minItems: 2,
                    description: 'a section at each of these points',
                  },
                  {
                    type: 'object',
                    properties: {
                      through: {
                        type: 'array',
                        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: '[x, y, z]' },
                        minItems: 2,
                        description: 'the points the curve passes through',
                      },
                      points: { type: 'integer', minimum: 2, description: 'how many sections, spaced evenly along it' },
                    },
                    required: ['through', 'points'],
                    additionalProperties: false,
                    description: 'a smooth curve',
                  },
                ],
                description: 'the path: [x, y, z] points, or { through, points } for a smooth curve through them',
              },
              profile: {
                anyOf: [
                  {
                    anyOf: [
                      {
                        type: 'array',
                        items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                        minItems: 3,
                        maxItems: 512,
                        description: "the section's [u, v] points in feet, in order round it (at most 512)",
                      },
                      {
                        type: 'object',
                        properties: {
                          roundedRect: {
                            type: 'object',
                            properties: {
                              width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                              height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                              radius: {
                                anyOf: [
                                  { type: 'number', minimum: 0 },
                                  { type: 'array', items: { type: 'number', minimum: 0 }, minItems: 4, maxItems: 4, description: 'four radii' },
                                ],
                                description: 'the corner radius in feet, or four: the +u+v, -u+v, -u-v and +u-v corners; 0 leaves a corner square',
                              },
                              segments: { type: 'integer', minimum: 0, description: 'steps round each rounded corner; 4 by default' },
                            },
                            required: ['width', 'height', 'radius'],
                            additionalProperties: false,
                            description: 'the rectangle',
                          },
                        },
                        required: ['roundedRect'],
                        additionalProperties: false,
                        description: 'a rectangle centered on the origin with rounded corners (roundedRectProfile)',
                      },
                      {
                        type: 'object',
                        properties: {
                          ellipse: {
                            type: 'object',
                            properties: {
                              width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                              height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                              segments: {
                                type: 'integer',
                                minimum: 3,
                                maximum: 256,
                                description: 'how many points the section has, counter-clockwise from (width / 2, 0); 16 by default. Give every section of a loft the same count and its sides are quads',
                              },
                            },
                            required: ['width', 'height'],
                            additionalProperties: false,
                            description: 'the ellipse',
                          },
                        },
                        required: ['ellipse'],
                        additionalProperties: false,
                        description: 'an ellipse centered on the origin (ellipseProfile)',
                      },
                      {
                        type: 'object',
                        properties: {
                          spline: {
                            type: 'object',
                            properties: {
                              control: {
                                type: 'array',
                                items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                minItems: 3,
                                maxItems: 512,
                                description: "the control points [u, v]; for 'bezier', end, handle, handle, end, ... (a multiple of 3, at least 6)",
                              },
                              points: {
                                type: 'integer',
                                minimum: 3,
                                maximum: 512,
                                description: 'how many points the section has, at least the number of spans, at most 512',
                              },
                              kind: {
                                enum: ['catmull-rom', 'bezier'],
                                description: "'catmull-rom' (the default) passes through every control point; 'bezier' through every third",
                              },
                            },
                            required: ['control', 'points'],
                            additionalProperties: false,
                            description: 'the curve',
                          },
                        },
                        required: ['spline'],
                        additionalProperties: false,
                        description: 'a smooth closed curve through control points (splineProfile)',
                      },
                      {
                        type: 'object',
                        properties: {
                          mirror: {
                            type: 'object',
                            properties: {
                              half: {
                                type: 'array',
                                items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                minItems: 3,
                                maxItems: 512,
                                description: 'points from the axis round one side back to it, both ends on the axis',
                              },
                              axis: { enum: ['u', 'v'], description: "the axis mirrored across: 'v' (the default) or 'u'" },
                            },
                            required: ['half'],
                            additionalProperties: false,
                            description: 'the half',
                          },
                        },
                        required: ['mirror'],
                        additionalProperties: false,
                        description: 'one half of a section, mirrored to make the whole (mirrorProfile)',
                      },
                      {
                        type: 'object',
                        properties: {
                          chamfered: {
                            type: 'object',
                            properties: {
                              points: {
                                type: 'array',
                                items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                minItems: 3,
                                maxItems: 512,
                                description: 'its corners [u, v]',
                              },
                              chamfer: {
                                anyOf: [{ type: 'number', minimum: 0 }, { type: 'array', items: { type: 'number', minimum: 0 } }],
                                description: 'feet cut from every corner, or one number per corner (0 leaves a corner sharp)',
                              },
                            },
                            required: ['points', 'chamfer'],
                            additionalProperties: false,
                            description: 'the polygon',
                          },
                        },
                        required: ['chamfered'],
                        additionalProperties: false,
                        description: 'a polygon with its corners cut (chamferedProfile)',
                      },
                    ],
                    description: 'a section: [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered }',
                  },
                  {
                    type: 'object',
                    properties: {
                      perPoint: {
                        type: 'array',
                        items: {
                          anyOf: [
                            {
                              type: 'array',
                              items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                              minItems: 3,
                              maxItems: 512,
                              description: "the section's [u, v] points in feet, in order round it (at most 512)",
                            },
                            {
                              type: 'object',
                              properties: {
                                roundedRect: {
                                  type: 'object',
                                  properties: {
                                    width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                                    height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                                    radius: {
                                      anyOf: [
                                        { type: 'number', minimum: 0 },
                                        { type: 'array', items: { type: 'number', minimum: 0 }, minItems: 4, maxItems: 4, description: 'four radii' },
                                      ],
                                      description: 'the corner radius in feet, or four: the +u+v, -u+v, -u-v and +u-v corners; 0 leaves a corner square',
                                    },
                                    segments: { type: 'integer', minimum: 0, description: 'steps round each rounded corner; 4 by default' },
                                  },
                                  required: ['width', 'height', 'radius'],
                                  additionalProperties: false,
                                  description: 'the rectangle',
                                },
                              },
                              required: ['roundedRect'],
                              additionalProperties: false,
                              description: 'a rectangle centered on the origin with rounded corners (roundedRectProfile)',
                            },
                            {
                              type: 'object',
                              properties: {
                                ellipse: {
                                  type: 'object',
                                  properties: {
                                    width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet' },
                                    height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet' },
                                    segments: {
                                      type: 'integer',
                                      minimum: 3,
                                      maximum: 256,
                                      description: 'how many points the section has, counter-clockwise from (width / 2, 0); 16 by default. Give every section of a loft the same count and its sides are quads',
                                    },
                                  },
                                  required: ['width', 'height'],
                                  additionalProperties: false,
                                  description: 'the ellipse',
                                },
                              },
                              required: ['ellipse'],
                              additionalProperties: false,
                              description: 'an ellipse centered on the origin (ellipseProfile)',
                            },
                            {
                              type: 'object',
                              properties: {
                                spline: {
                                  type: 'object',
                                  properties: {
                                    control: {
                                      type: 'array',
                                      items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                      minItems: 3,
                                      maxItems: 512,
                                      description: "the control points [u, v]; for 'bezier', end, handle, handle, end, ... (a multiple of 3, at least 6)",
                                    },
                                    points: {
                                      type: 'integer',
                                      minimum: 3,
                                      maximum: 512,
                                      description: 'how many points the section has, at least the number of spans, at most 512',
                                    },
                                    kind: {
                                      enum: ['catmull-rom', 'bezier'],
                                      description: "'catmull-rom' (the default) passes through every control point; 'bezier' through every third",
                                    },
                                  },
                                  required: ['control', 'points'],
                                  additionalProperties: false,
                                  description: 'the curve',
                                },
                              },
                              required: ['spline'],
                              additionalProperties: false,
                              description: 'a smooth closed curve through control points (splineProfile)',
                            },
                            {
                              type: 'object',
                              properties: {
                                mirror: {
                                  type: 'object',
                                  properties: {
                                    half: {
                                      type: 'array',
                                      items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                      minItems: 3,
                                      maxItems: 512,
                                      description: 'points from the axis round one side back to it, both ends on the axis',
                                    },
                                    axis: { enum: ['u', 'v'], description: "the axis mirrored across: 'v' (the default) or 'u'" },
                                  },
                                  required: ['half'],
                                  additionalProperties: false,
                                  description: 'the half',
                                },
                              },
                              required: ['mirror'],
                              additionalProperties: false,
                              description: 'one half of a section, mirrored to make the whole (mirrorProfile)',
                            },
                            {
                              type: 'object',
                              properties: {
                                chamfered: {
                                  type: 'object',
                                  properties: {
                                    points: {
                                      type: 'array',
                                      items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                                      minItems: 3,
                                      maxItems: 512,
                                      description: 'its corners [u, v]',
                                    },
                                    chamfer: {
                                      anyOf: [{ type: 'number', minimum: 0 }, { type: 'array', items: { type: 'number', minimum: 0 } }],
                                      description: 'feet cut from every corner, or one number per corner (0 leaves a corner sharp)',
                                    },
                                  },
                                  required: ['points', 'chamfer'],
                                  additionalProperties: false,
                                  description: 'the polygon',
                                },
                              },
                              required: ['chamfered'],
                              additionalProperties: false,
                              description: 'a polygon with its corners cut (chamferedProfile)',
                            },
                          ],
                          description: 'a section: [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered }',
                        },
                        description: 'one per path point, or per through point',
                      },
                    },
                    required: ['perPoint'],
                    additionalProperties: false,
                    description: 'one section per point',
                  },
                ],
                description: 'the section for every point, or { perPoint: [...] }; on a curve each section is taken from a smooth curve through them (see blend)',
              },
              scale: {
                anyOf: [
                  { type: 'number', exclusiveMinimum: 0 },
                  { type: 'array', items: { type: 'number', exclusiveMinimum: 0 }, minItems: 2, maxItems: 2, description: '[u, v]' },
                  {
                    type: 'object',
                    properties: {
                      perPoint: {
                        type: 'array',
                        items: {
                          anyOf: [
                            { type: 'number', exclusiveMinimum: 0 },
                            { type: 'array', items: { type: 'number', exclusiveMinimum: 0 }, minItems: 2, maxItems: 2, description: '[u, v]' },
                          ],
                          description: 'a size factor: one number for both directions, or [u, v]',
                        },
                        description: 'one per path point, or per through point',
                      },
                    },
                    required: ['perPoint'],
                    additionalProperties: false,
                    description: 'one scale per point',
                  },
                ],
                description: 'a size factor for the sections: a number, [u, v], or { perPoint: [...] }; 1 by default',
              },
              up: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: "which way the first section's v points; world z by default, or y when the path starts along z",
              },
              maxMitre: { type: 'number', minimum: 1, description: 'the most a bend may stretch a section across itself; 2 (a 120 degree bend) by default' },
              blend: {
                enum: ['smooth', 'linear'],
                description: "on a { through, points } path with perPoint profiles or scales: 'smooth' (the default) takes each section from a curve through the controls' sections, with no crease round the loft at a control; 'linear' mixes each pair of neighboring controls in a straight line",
              },
              caps: {
                enum: ['both', 'start', 'end', 'none'],
                description: "the ends closed: 'both' (the default), 'start' (the first section's), 'end' or 'none'; an open loft is added with a note",
              },
              shading: { enum: ['smooth', 'flat'], description: "'smooth' (the default) or 'flat' sides; caps are flat" },
              uv: {
                enum: ['along', 'none'],
                description: "'along' (the default): u round each section, v along the loft; 'none': each face's own planar UVs",
              },
              uvTileFt: { type: 'number', minimum: 0.0001, description: "feet along the loft that v runs 0 to 1 over, with one tile round it; left out, tiles of 2 m both ways, whole ones round" },
              match: {
                enum: ['exact', 'arc-length'],
                description: "'exact' (the default): every section has the same number of points; 'arc-length': points are added to the smaller ones, shared among their edges by length",
              },
              round: { type: 'object', properties: { start: { type: 'number', exclusiveMinimum: 0, description: 'radius, feet' }, end: { type: 'number', exclusiveMinimum: 0, description: 'radius, feet' } }, additionalProperties: false, description: 'an end rounded by a radius in feet, for a closed end; the loft keeps its length' },
            },
            required: ['path', 'profile'],
            additionalProperties: false,
            description: 'sections along a path, on twist-free frames mitered at the bends',
          },
        ],
        description: '{ axis, sections }, { frames } or { path, profile }, each with caps, shading, uv, uvTileFt, match',
      },
      opts: {
        type: 'object',
        properties: {
          type: { enum: ['Hull', 'Mesh'], description: "'Hull' (the default) blocks walking and holds the ship's volume; 'Mesh' does neither" },
          group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" },
          replace: {
            type: 'integer',
            minimum: 0,
            maximum: 65535,
            description: 'a Hull or Mesh part whose faces the loft takes, in place of a new part; it keeps its id, type, group and cuts',
          },
          flatColor: {
            type: 'boolean',
            description: 'one flat color with no texture, taking no palette slot',
          },
          clearCuts: {
            type: 'boolean',
            description: 'with replace on a form, clears its recorded cuts, slices and plates instead of replaying them',
          },
        },
        additionalProperties: false,
        description: 'where the loft goes',
      },
    },
  },
  slicePart: {
    summary: 'Slices a Hull or Mesh part with a plane: trims and caps a side, or splits for a panel line or chine.',
    params: {
      plane: {
        type: 'object',
        properties: {
          point: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a point on the plane [x, y, z]', "x-unit": 'ft' },
          normal: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: 'its normal [x, y, z], any length; a trim removes the side it points to',
          },
        },
        required: ['point', 'normal'],
        additionalProperties: false,
        description: 'the plane',
      },
      opts: {
        type: 'object',
        properties: {
          mode: {
            enum: ['trim', 'split'],
            description: "'trim' (the default) keeps the side the normal points away from and caps the cut; 'split' adds the cut's edges and removes nothing",
          },
          within: {
            type: 'object',
            properties: {
              u: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: "the rectangle's first direction [x, y, z], taken square to the normal",
              },
              halfU: { type: 'number', exclusiveMinimum: 0, description: 'half its size along u, in feet', "x-unit": 'ft' },
              halfV: { type: 'number', exclusiveMinimum: 0, description: 'half its size along normal x u, in feet', "x-unit": 'ft' },
            },
            required: ['u', 'halfU', 'halfV'],
            additionalProperties: false,
            description: 'split only: keep the cut to a rectangle on the plane, centered on its point',
          },
          capAttributes: {
            type: 'object',
            properties: {
              colorTheme: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a theme color index, 0 to 255' },
              texIndex: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'the palette slot (0 to 14 in a design)' },
              surfaceEffect: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a surface effect, 0 to 255' },
              opacity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (invisible) to 1 (opaque)' },
              reflectivity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'reflectivity' },
              selfIllumination: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'shine' },
              paint: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      spec: { type: 'integer', minimum: -128, maximum: 127, description: '1 for RGB' },
                      a: { type: 'integer', minimum: 0, maximum: 65535, description: 'alpha, 0 to 65535' },
                      r: { type: 'integer', minimum: 0, maximum: 65535, description: 'red, 0 to 65535' },
                      g: { type: 'integer', minimum: 0, maximum: 65535, description: 'green, 0 to 65535' },
                      b: { type: 'integer', minimum: 0, maximum: 65535, description: 'blue, 0 to 65535' },
                      pad: { type: 'integer', minimum: 0, maximum: 65535, description: '0' },
                    },
                    required: ['spec', 'a', 'r', 'g', 'b', 'pad'],
                    description: 'a color as the file stores it',
                  },
                  { type: 'null' },
                ],
                description: 'a paint color as the file stores it',
              },
            },
            additionalProperties: false,
            description: 'the attributes to set; null clears one',
          },
        },
        additionalProperties: false,
        description: 'how to slice',
      },
    },
  },
  cutPart: {
    summary: 'Cuts a Hull or Mesh part with a solid: pocket, hole, subtract, intersect or union.',
    params: {
      cutter: {
        anyOf: [
          {
            type: 'object',
            properties: {
              shapes: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    shape: {
                      enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'extrude', 'loft', 'revolve', 'mesh', 'sectionLoft', 'twisted'],
                      description: 'the builder',
                    },
                    args: {
                      type: 'array',
                      description: "its arguments in order (points are [x, y, z] in feet): box(min, max); wedge(min, max, slope): slope 'x+', 'x-', 'y+' or 'y-', the side at full height; cylinder(c, r, h, segments?, opts?): about +z, its base centered on c; cone(c, r, h, segments?, opts?); sphere(c, r, segments?, rings?, opts?); capsule(c, r, h, segments?, opts?): its bottom pole at c; torus(c, R, r, segments?, sides?, opts?); extrude(profile, from, to, axis?): profile [[u, v], ...] swept from 'from' to 'to' along axis ('z' by default); loft(sections, axis?, opts?): sections [{ profile, at }, ...]; revolve(profile, axis, segments?, sweepDeg?, opts?); mesh(vertices, polys): vertices [[x, y, z], ...], polys lists of vertex indices, counter-clockwise from outside; sectionLoft(spec): spec { axis, sections: [{ profile, at }] }, { frames: [{ origin, u, v, profile }] } or { path, profile }, as addSectionLoft's spec; twisted(a, b, depth, steps?): the twisted face between edges a [p, q, ...] and b, point to point, as a solid depth feet deep behind it",
                    },
                  },
                  required: ['shape', 'args'],
                  additionalProperties: false,
                  description: 'one shape',
                },
                minItems: 1,
                description: 'the shapes; their faces follow one another in this order',
              },
            },
            required: ['shapes'],
            additionalProperties: false,
            description: "faces made by the api's shape builders, for a caller with only JSON",
          },
          {
            type: 'object',
            properties: { part: { type: 'integer', minimum: 0, maximum: 65535, description: 'its id; not the part being cut' } },
            required: ['part'],
            additionalProperties: false,
            description: 'a Hull or Mesh part of the design',
          },
          {
            type: 'object',
            properties: {
              profile: {
                anyOf: [
                  {
                    type: 'array',
                    items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                    minItems: 3,
                    maxItems: 512,
                    description: "the section's [u, v] points in feet, in order round it (at most 512)",
                    "x-unit": 'ft',
                  },
                  {
                    type: 'object',
                    properties: {
                      roundedRect: {
                        type: 'object',
                        properties: {
                          width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet', "x-unit": 'ft' },
                          height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet', "x-unit": 'ft' },
                          radius: {
                            anyOf: [
                              { type: 'number', minimum: 0 },
                              { type: 'array', items: { type: 'number', minimum: 0 }, minItems: 4, maxItems: 4, description: 'four radii' },
                            ],
                            description: 'the corner radius in feet, or four: the +u+v, -u+v, -u-v and +u-v corners; 0 leaves a corner square',
                            "x-unit": 'ft',
                          },
                          segments: { type: 'integer', minimum: 0, description: 'steps round each rounded corner; 4 by default' },
                        },
                        required: ['width', 'height', 'radius'],
                        additionalProperties: false,
                        description: 'the rectangle',
                      },
                    },
                    required: ['roundedRect'],
                    additionalProperties: false,
                    description: 'a rectangle centered on the origin with rounded corners (roundedRectProfile)',
                  },
                  {
                    type: 'object',
                    properties: {
                      ellipse: {
                        type: 'object',
                        properties: {
                          width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet', "x-unit": 'ft' },
                          height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet', "x-unit": 'ft' },
                          segments: {
                            type: 'integer',
                            minimum: 3,
                            maximum: 256,
                            description: 'how many points the section has, counter-clockwise from (width / 2, 0); 16 by default. Give every section of a loft the same count and its sides are quads',
                          },
                        },
                        required: ['width', 'height'],
                        additionalProperties: false,
                        description: 'the ellipse',
                      },
                    },
                    required: ['ellipse'],
                    additionalProperties: false,
                    description: 'an ellipse centered on the origin (ellipseProfile)',
                  },
                  {
                    type: 'object',
                    properties: {
                      spline: {
                        type: 'object',
                        properties: {
                          control: {
                            type: 'array',
                            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                            minItems: 3,
                            maxItems: 512,
                            description: "the control points [u, v]; for 'bezier', end, handle, handle, end, ... (a multiple of 3, at least 6)",
                          },
                          points: {
                            type: 'integer',
                            minimum: 3,
                            maximum: 512,
                            description: 'how many points the section has, at least the number of spans, at most 512',
                          },
                          kind: {
                            enum: ['catmull-rom', 'bezier'],
                            description: "'catmull-rom' (the default) passes through every control point; 'bezier' through every third",
                          },
                        },
                        required: ['control', 'points'],
                        additionalProperties: false,
                        description: 'the curve',
                      },
                    },
                    required: ['spline'],
                    additionalProperties: false,
                    description: 'a smooth closed curve through control points (splineProfile)',
                  },
                  {
                    type: 'object',
                    properties: {
                      mirror: {
                        type: 'object',
                        properties: {
                          half: {
                            type: 'array',
                            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                            minItems: 3,
                            maxItems: 512,
                            description: 'points from the axis round one side back to it, both ends on the axis',
                          },
                          axis: { enum: ['u', 'v'], description: "the axis mirrored across: 'v' (the default) or 'u'" },
                        },
                        required: ['half'],
                        additionalProperties: false,
                        description: 'the half',
                      },
                    },
                    required: ['mirror'],
                    additionalProperties: false,
                    description: 'one half of a section, mirrored to make the whole (mirrorProfile)',
                  },
                  {
                    type: 'object',
                    properties: {
                      chamfered: {
                        type: 'object',
                        properties: {
                          points: {
                            type: 'array',
                            items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                            minItems: 3,
                            maxItems: 512,
                            description: 'its corners [u, v]',
                          },
                          chamfer: {
                            anyOf: [{ type: 'number', minimum: 0 }, { type: 'array', items: { type: 'number', minimum: 0 } }],
                            description: 'feet cut from every corner, or one number per corner (0 leaves a corner sharp)',
                            "x-unit": 'ft',
                          },
                        },
                        required: ['points', 'chamfer'],
                        additionalProperties: false,
                        description: 'the polygon',
                      },
                    },
                    required: ['chamfered'],
                    additionalProperties: false,
                    description: 'a polygon with its corners cut (chamferedProfile)',
                  },
                ],
                description: 'a section: [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered }',
              },
              frame: {
                type: 'object',
                properties: {
                  origin: {
                    type: 'array',
                    items: { type: 'number' },
                    minItems: 3,
                    maxItems: 3,
                    description: "the section's origin [x, y, z], feet",
                    "x-unit": 'ft',
                  },
                  u: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the section's u direction, unit length" },
                  v: {
                    type: 'array',
                    items: { type: 'number' },
                    minItems: 3,
                    maxItems: 3,
                    description: "the section's v direction, unit length and square to u; the loft runs along u × v",
                  },
                },
                required: ['origin', 'u', 'v'],
                additionalProperties: false,
                description: "the section's frame",
              },
              depth: { type: 'number', exclusiveMinimum: 0, description: "feet the prism reaches inside the frame's plane, against u × v", "x-unit": 'ft' },
              standoff: { type: 'number', minimum: 0, description: "feet the prism starts outside the frame's plane, along u × v; 1 by default", "x-unit": 'ft' },
            },
            required: ['profile', 'frame', 'depth'],
            additionalProperties: false,
            description: 'a section made into a prism square to its frame',
          },
          {
            type: 'object',
            properties: {
              faces: {
                type: 'array',
                items: {
                  type: 'object',
                  properties: {
                    type: { enum: [1, 2, 3], description: '1 a triangle, 2 a quad, 3 a polygon' },
                    attr: { description: "the face's attribute block (bytes, a Uint8Array; JSON can't carry them)" },
                    tris: {
                      type: 'array',
                      items: {
                        type: 'array',
                        items: {
                          type: 'object',
                          properties: {
                            pos: {
                              type: 'array',
                              items: { type: 'number' },
                              minItems: 3,
                              maxItems: 3,
                              description: 'its position [x, y, z], feet',
                              "x-unit": 'ft',
                            },
                            uv: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: 'its texture coordinates [u, v]' },
                            normal: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'its normal [x, y, z]' },
                            extra: { description: "the corner's trailing data (bytes, a Uint8Array; JSON can't carry them)" },
                          },
                          required: ['pos', 'uv', 'normal', 'extra'],
                          description: 'a triangle corner',
                        },
                        minItems: 3,
                        maxItems: 3,
                        description: 'three corners',
                      },
                      description: 'its triangles',
                    },
                    edges: {
                      type: 'array',
                      items: { description: "one edge (bytes, a Uint8Array; JSON can't carry them)" },
                      description: "a polygon's edges; empty for a triangle or a quad",
                    },
                    group: { type: 'integer', minimum: 0, description: 'the same number for the faces of the list that are one face to the user; left out for one that stands alone' },
                  },
                  required: ['type', 'attr', 'tris', 'edges'],
                  description: 'a face as the shape builders (box, mesh, loft, ...) make it',
                },
                description: 'the faces',
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces making a closed solid (their bytes need a host that can pass bytes)',
          },
        ],
        description: 'what to cut with: { shapes: [{ shape, args }, ...] }, { part: id }, or { profile, frame: { origin, u, v }, depth, standoff? }',
      },
      opts: {
        type: 'object',
        properties: {
          mode: {
            enum: ['pocket', 'hole', 'subtract', 'intersect', 'union'],
            description: "'pocket' (stops inside: one seam), 'hole' (runs through: two seams or more), 'subtract' (removes the cutter volume regardless of seam count), 'intersect' (keeps what is inside both) or 'union' (joins them)",
          },
          faceAttributes: {
            type: 'object',
            properties: {
              colorTheme: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a theme color index, 0 to 255' },
              texIndex: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'the palette slot (0 to 14 in a design)' },
              surfaceEffect: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a surface effect, 0 to 255' },
              opacity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (invisible) to 1 (opaque)' },
              reflectivity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'reflectivity' },
              selfIllumination: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'shine' },
              paint: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      spec: { type: 'integer', minimum: -128, maximum: 127, description: '1 for RGB' },
                      a: { type: 'integer', minimum: 0, maximum: 65535, description: 'alpha, 0 to 65535' },
                      r: { type: 'integer', minimum: 0, maximum: 65535, description: 'red, 0 to 65535' },
                      g: { type: 'integer', minimum: 0, maximum: 65535, description: 'green, 0 to 65535' },
                      b: { type: 'integer', minimum: 0, maximum: 65535, description: 'blue, 0 to 65535' },
                      pad: { type: 'integer', minimum: 0, maximum: 65535, description: '0' },
                    },
                    required: ['spec', 'a', 'r', 'g', 'b', 'pad'],
                    description: 'a color as the file stores it',
                  },
                  { type: 'null' },
                ],
                description: 'a paint color as the file stores it',
              },
            },
            additionalProperties: false,
            description: "over the attributes of the part's first cut face for the faces the cutter adds; in a union, without it the cutter's faces keep their own",
          },
          keepCutter: {
            type: 'boolean',
            description: 'for a part cutter: keep it (the default after pocket, hole and intersect) or delete it (the default after subtract and union)',
          },
          mergeFlat: {
            anyOf: [
              { type: 'boolean' },
              {
                type: 'object',
                properties: {
                  maxDeg: {
                    type: 'number',
                    minimum: 0,
                    maximum: 5,
                    description: 'the most a face may turn from its region, in degrees; 0.3 by default',
                    "x-unit": 'deg',
                  },
                },
                required: ['maxDeg'],
                additionalProperties: false,
                description: 'how flat',
              },
            ],
            description: 'merge flat faces after the cut, only where the cut touched them: true (within 0.3 degrees), or { maxDeg }',
          },
        },
        required: ['mode'],
        additionalProperties: false,
        description: 'how to cut',
      },
    },
  },
  addPlates: {
    summary: "Adds raised plates or blocks on a Hull or Mesh part's skin, in a new or given Hull part.",
    params: {
      plates: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            outline: {
              anyOf: [
                {
                  type: 'array',
                  items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                  minItems: 3,
                  maxItems: 512,
                  description: "the section's [u, v] points in feet, in order round it (at most 512)",
                  "x-unit": 'ft',
                },
                {
                  type: 'object',
                  properties: {
                    roundedRect: {
                      type: 'object',
                      properties: {
                        width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet', "x-unit": 'ft' },
                        height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet', "x-unit": 'ft' },
                        radius: {
                          anyOf: [
                            { type: 'number', minimum: 0 },
                            { type: 'array', items: { type: 'number', minimum: 0 }, minItems: 4, maxItems: 4, description: 'four radii' },
                          ],
                          description: 'the corner radius in feet, or four: the +u+v, -u+v, -u-v and +u-v corners; 0 leaves a corner square',
                          "x-unit": 'ft',
                        },
                        segments: { type: 'integer', minimum: 0, description: 'steps round each rounded corner; 4 by default' },
                      },
                      required: ['width', 'height', 'radius'],
                      additionalProperties: false,
                      description: 'the rectangle',
                    },
                  },
                  required: ['roundedRect'],
                  additionalProperties: false,
                  description: 'a rectangle centered on the origin with rounded corners (roundedRectProfile)',
                },
                {
                  type: 'object',
                  properties: {
                    ellipse: {
                      type: 'object',
                      properties: {
                        width: { type: 'number', exclusiveMinimum: 0, description: 'across u, feet', "x-unit": 'ft' },
                        height: { type: 'number', exclusiveMinimum: 0, description: 'across v, feet', "x-unit": 'ft' },
                        segments: {
                          type: 'integer',
                          minimum: 3,
                          maximum: 256,
                          description: 'how many points the section has, counter-clockwise from (width / 2, 0); 16 by default. Give every section of a loft the same count and its sides are quads',
                        },
                      },
                      required: ['width', 'height'],
                      additionalProperties: false,
                      description: 'the ellipse',
                    },
                  },
                  required: ['ellipse'],
                  additionalProperties: false,
                  description: 'an ellipse centered on the origin (ellipseProfile)',
                },
                {
                  type: 'object',
                  properties: {
                    spline: {
                      type: 'object',
                      properties: {
                        control: {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                          minItems: 3,
                          maxItems: 512,
                          description: "the control points [u, v]; for 'bezier', end, handle, handle, end, ... (a multiple of 3, at least 6)",
                        },
                        points: {
                          type: 'integer',
                          minimum: 3,
                          maximum: 512,
                          description: 'how many points the section has, at least the number of spans, at most 512',
                        },
                        kind: {
                          enum: ['catmull-rom', 'bezier'],
                          description: "'catmull-rom' (the default) passes through every control point; 'bezier' through every third",
                        },
                      },
                      required: ['control', 'points'],
                      additionalProperties: false,
                      description: 'the curve',
                    },
                  },
                  required: ['spline'],
                  additionalProperties: false,
                  description: 'a smooth closed curve through control points (splineProfile)',
                },
                {
                  type: 'object',
                  properties: {
                    mirror: {
                      type: 'object',
                      properties: {
                        half: {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                          minItems: 3,
                          maxItems: 512,
                          description: 'points from the axis round one side back to it, both ends on the axis',
                        },
                        axis: { enum: ['u', 'v'], description: "the axis mirrored across: 'v' (the default) or 'u'" },
                      },
                      required: ['half'],
                      additionalProperties: false,
                      description: 'the half',
                    },
                  },
                  required: ['mirror'],
                  additionalProperties: false,
                  description: 'one half of a section, mirrored to make the whole (mirrorProfile)',
                },
                {
                  type: 'object',
                  properties: {
                    chamfered: {
                      type: 'object',
                      properties: {
                        points: {
                          type: 'array',
                          items: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2, description: '[u, v]' },
                          minItems: 3,
                          maxItems: 512,
                          description: 'its corners [u, v]',
                        },
                        chamfer: {
                          anyOf: [{ type: 'number', minimum: 0 }, { type: 'array', items: { type: 'number', minimum: 0 } }],
                          description: 'feet cut from every corner, or one number per corner (0 leaves a corner sharp)',
                          "x-unit": 'ft',
                        },
                      },
                      required: ['points', 'chamfer'],
                      additionalProperties: false,
                      description: 'the polygon',
                    },
                  },
                  required: ['chamfered'],
                  additionalProperties: false,
                  description: 'a polygon with its corners cut (chamferedProfile)',
                },
              ],
              description: 'a section: [u, v] points, or { roundedRect }, { ellipse }, { spline }, { mirror } or { chamfered }',
            },
            frame: {
              type: 'object',
              properties: {
                origin: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: "the section's origin [x, y, z], feet",
                  "x-unit": 'ft',
                },
                u: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: "the section's u direction, unit length" },
                v: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: "the section's v direction, unit length and square to u; the loft runs along u × v",
                },
              },
              required: ['origin', 'u', 'v'],
              additionalProperties: false,
              description: "the outline's frame; the outline is projected along -(u × v) onto the host",
            },
            lift: { type: 'number', exclusiveMinimum: 0, description: "the plate's height above the skin, feet", "x-unit": 'ft' },
            sink: { type: 'number', exclusiveMinimum: 0, description: 'how deep its base goes below the skin, feet; lift by default', "x-unit": 'ft' },
            kind: { enum: ['plate', 'block'], description: "'plate' (the default): walls at chamferDeg to the top; 'block': upright walls and a top chamfer" },
            chamferDeg: {
              type: 'number',
              exclusiveMinimum: 0,
              maximum: 90,
              description: "a plate's wall angle, degrees: 45 by default, 90 for upright walls",
              "x-unit": 'deg',
            },
            chamfer: { type: 'number', minimum: 0, description: "a block's top chamfer, feet; lift / 4 by default, under lift", "x-unit": 'ft' },
          },
          required: ['outline', 'frame', 'lift'],
          additionalProperties: false,
          description: 'a plate',
        },
        minItems: 1,
        maxItems: 500,
        description: 'the plates, 1 to 500',
      },
      opts: {
        type: 'object',
        properties: {
          into: {
            type: 'integer',
            minimum: 0,
            maximum: 65535,
            description: 'a Hull or Mesh part to add the plates to, after its own faces, in place of a new part',
          },
          group: { type: 'string', description: "a group name (a room's name puts the part in that room's light)" },
          faceAttributes: {
            type: 'object',
            properties: {
              colorTheme: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a theme color index, 0 to 255' },
              texIndex: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'the palette slot (0 to 14 in a design)' },
              surfaceEffect: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a surface effect, 0 to 255' },
              opacity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (invisible) to 1 (opaque)' },
              reflectivity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'reflectivity' },
              selfIllumination: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'shine' },
              paint: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      spec: { type: 'integer', minimum: -128, maximum: 127, description: '1 for RGB' },
                      a: { type: 'integer', minimum: 0, maximum: 65535, description: 'alpha, 0 to 65535' },
                      r: { type: 'integer', minimum: 0, maximum: 65535, description: 'red, 0 to 65535' },
                      g: { type: 'integer', minimum: 0, maximum: 65535, description: 'green, 0 to 65535' },
                      b: { type: 'integer', minimum: 0, maximum: 65535, description: 'blue, 0 to 65535' },
                      pad: { type: 'integer', minimum: 0, maximum: 65535, description: '0' },
                    },
                    required: ['spec', 'a', 'r', 'g', 'b', 'pad'],
                    description: 'a color as the file stores it',
                  },
                  { type: 'null' },
                ],
                description: 'a paint color as the file stores it',
              },
            },
            additionalProperties: false,
            description: 'over the attributes of the host face under each plate',
          },
        },
        additionalProperties: false,
        description: 'where the plates go',
      },
    },
  },
  loopCut: {
    summary: 'Cuts loops round the ring of four-sided faces through an edge of a Hull or Mesh part.',
    params: {
      edge: {
        anyOf: [
          {
            type: 'object',
            properties: {
              a: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                "x-unit": 'ft',
              },
              b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]', "x-unit": 'ft' },
            },
            required: ['a', 'b'],
            additionalProperties: false,
            description: 'its two corners',
          },
          {
            type: 'object',
            properties: {
              near: {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                "x-unit": 'ft',
              },
            },
            required: ['near'],
            additionalProperties: false,
            description: 'a point by it',
          },
        ],
        description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
      },
      opts: {
        type: 'object',
        properties: {
          count: { type: 'integer', minimum: 1, maximum: 64, description: 'loops, evenly spaced; 1 by default' },
          at: {
            type: 'number',
            exclusiveMinimum: 0,
            exclusiveMaximum: 1,
            description: "one loop at this fraction of each crossed edge, from the edge's a end (with near, from its end nearer the point); not with count",
          },
        },
        additionalProperties: false,
        description: 'how many loops, or where one goes',
      },
    },
  },
  pushPull: {
    summary: 'Pushes or pulls faces of a Hull or Mesh part, growing walls from their edge.',
    params: {
      region: {
        anyOf: [
          {
            type: 'object',
            properties: {
              faces: {
                type: 'array',
                items: { type: 'integer', minimum: 0, description: 'a face number' },
                minItems: 1,
                description: 'the faces',
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces by number; a number takes the whole face',
          },
          {
            type: 'object',
            properties: {
              seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
              maxAngleDeg: {
                type: 'number',
                exclusiveMinimum: 0,
                maximum: 180,
                description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                "x-unit": 'deg',
              },
            },
            required: ['seed'],
            additionalProperties: false,
            description: 'the faces reached from one face across gentle bends',
          },
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]', "x-unit": 'ft' },
                minItems: 2,
                maxItems: 2,
                description: 'the low corner, then the high corner',
              },
            },
            required: ['box'],
            additionalProperties: false,
            description: 'the faces wholly inside a box',
          },
          {
            type: 'object',
            properties: {
              like: {
                anyOf: [
                  { type: 'integer', minimum: 0, description: 'a face number' },
                  {
                    type: 'array',
                    items: { type: 'integer', minimum: 0, description: 'a face number' },
                    minItems: 1,
                    description: 'faces; any face alike to one of them is picked',
                  },
                ],
                description: 'the face or faces to match; they are picked too',
              },
              by: {
                enum: ['paint', 'material', 'attributes'],
                description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
              },
            },
            required: ['like', 'by'],
            additionalProperties: false,
            description: 'the faces alike to some faces, by paint, material or every setting',
          },
        ],
        description: 'faces of the part: { faces: [i, ...] }, { seed, maxAngleDeg? }, { box: [low, high] } or { like, by }',
      },
      opts: {
        type: 'object',
        properties: {
          distance: { type: 'number', description: 'feet, + out, - in; not 0', "x-unit": 'ft' },
          direction: {
            anyOf: [
              { const: 'normals' },
              {
                type: 'array',
                items: { type: 'number' },
                minItems: 3,
                maxItems: 3,
                description: 'one world direction [x, y, z] the whole region moves along, keeping its shape',
              },
            ],
            description: "'normals' (default), each face square to itself, or [x, y, z]",
          },
          walls: { enum: ['flat', 'smooth'], description: "'flat' (default) or 'smooth' walls" },
          segment: { type: 'boolean', description: 'true: new sides where neighbors would stretch' },
        },
        required: ['distance'],
        additionalProperties: false,
        description: 'how far and which way',
      },
    },
  },
  inset: {
    summary: "Insets faces of a Hull or Mesh part, from the region's edge or each face's own.",
    params: {
      region: {
        anyOf: [
          {
            type: 'object',
            properties: {
              faces: {
                type: 'array',
                items: { type: 'integer', minimum: 0, description: 'a face number' },
                minItems: 1,
                description: 'the faces',
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces by number; a number takes the whole face',
          },
          {
            type: 'object',
            properties: {
              seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
              maxAngleDeg: {
                type: 'number',
                exclusiveMinimum: 0,
                maximum: 180,
                description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                "x-unit": 'deg',
              },
            },
            required: ['seed'],
            additionalProperties: false,
            description: 'the faces reached from one face across gentle bends',
          },
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]', "x-unit": 'ft' },
                minItems: 2,
                maxItems: 2,
                description: 'the low corner, then the high corner',
              },
            },
            required: ['box'],
            additionalProperties: false,
            description: 'the faces wholly inside a box',
          },
          {
            type: 'object',
            properties: {
              like: {
                anyOf: [
                  { type: 'integer', minimum: 0, description: 'a face number' },
                  {
                    type: 'array',
                    items: { type: 'integer', minimum: 0, description: 'a face number' },
                    minItems: 1,
                    description: 'faces; any face alike to one of them is picked',
                  },
                ],
                description: 'the face or faces to match; they are picked too',
              },
              by: {
                enum: ['paint', 'material', 'attributes'],
                description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
              },
            },
            required: ['like', 'by'],
            additionalProperties: false,
            description: 'the faces alike to some faces, by paint, material or every setting',
          },
        ],
        description: 'faces of the part: { faces: [i, ...] }, { seed, maxAngleDeg? }, { box: [low, high] } or { like, by }',
      },
      opts: {
        type: 'object',
        properties: {
          width: {
            type: 'number',
            exclusiveMinimum: 0,
            description: "feet from the edge to the border's inner line, measured across the surface; refused with the widest that fits where the border would fold a face or meet another border",
            "x-unit": 'ft',
          },
          mode: {
            enum: ['region', 'each'],
            description: "'region' (the default): one border round the faces' outer edge, and round any hole in them; 'each': a border round every face on its own (the whole part may be given)",
          },
        },
        required: ['width'],
        additionalProperties: false,
        description: 'how wide, and round what',
      },
    },
  },
  subdivideParts: {
    summary: 'Subdivides Hull or Mesh parts into four-sided faces, rounding (smooth) or keeping the shape (flat).',
    params: {
      opts: {
        type: 'object',
        properties: {
          levels: {
            type: 'integer',
            minimum: 1,
            maximum: 4,
            description: "levels, each splitting every face again; 1 by default. The triangles grow about four times a level. A thin triangle (about 0.04 ft or less across) splits into slivers: where they lie on a flat area it's triangulated again, and one that can't be cleared is refused, saying where",
          },
          mode: {
            enum: ['smooth', 'flat'],
            description: "'smooth' (the default): points move toward their neighbors, so the shape rounds off and shrinks toward the old faces, a box with no sharp edge becoming a rounded lump inside it; 'flat': no point moves, the shape and its lighting stay exactly as they were with more faces",
          },
          creaseDeg: {
            type: 'number',
            minimum: 0,
            maximum: 180,
            description: 'edges whose faces bend more than this many degrees stay sharp, and are lit sharp; 40 by default. A corner where three sharp edges meet stays put, one on two slides along them, and a sharp edge that ends among smooth ones fades out over the next faces',
            "x-unit": 'deg',
          },
          creases: {
            type: 'array',
            items: {
              anyOf: [
                {
                  type: 'object',
                  properties: {
                    a: {
                      type: 'array',
                      items: { type: 'number' },
                      minItems: 3,
                      maxItems: 3,
                      description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                      "x-unit": 'ft',
                    },
                    b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]', "x-unit": 'ft' },
                    weight: { type: 'number', minimum: 0, maximum: 1, description: 'crease sharpness from 0 (smooth) to 1 (fully sharp, the default)' },
                  },
                  required: ['a', 'b'],
                  additionalProperties: false,
                  description: 'its two corners, with optional crease weight',
                },
                {
                  type: 'object',
                  properties: {
                    near: {
                      type: 'array',
                      items: { type: 'number' },
                      minItems: 3,
                      maxItems: 3,
                      description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                      "x-unit": 'ft',
                    },
                    weight: { type: 'number', minimum: 0, maximum: 1, description: 'crease sharpness from 0 (smooth) to 1 (fully sharp, the default)' },
                  },
                  required: ['near'],
                  additionalProperties: false,
                  description: 'a point by it, with optional crease weight',
                },
              ],
              description: 'an edge of the part: { a, b, weight? }, its two corners, or { near, weight? }, a point by it',
            },
            description: "edges kept sharp or semi-sharp whatever their bend (weight 0 to 1, 1 by default; not the diagonal across a four-sided face); with several parts, { a, b } goes to the parts that have that edge and { near } to the part with the nearest edge. Open edges are always sharp, and an open sheet's corner with one face stays put",
          },
          maxTriangles: {
            type: 'integer',
            minimum: 1,
            description: "the most triangles all the parts may have after it; refused past it, or past Drydock's safety limit, with the levels that fit or the maxTriangles the levels need",
          },
        },
        additionalProperties: false,
        description: 'how to subdivide',
      },
    },
  },
  bevelEdges: {
    summary: 'Bevels edges of a Hull or Mesh part, round or chamfered, named or picked by angle.',
    params: {
      edges: {
        anyOf: [
          {
            type: 'object',
            properties: {
              edges: {
                type: 'array',
                items: {
                  anyOf: [
                    {
                      type: 'object',
                      properties: {
                        a: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                          "x-unit": 'ft',
                        },
                        b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]', "x-unit": 'ft' },
                      },
                      required: ['a', 'b'],
                      additionalProperties: false,
                      description: 'its two corners',
                    },
                    {
                      type: 'object',
                      properties: {
                        near: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                          "x-unit": 'ft',
                        },
                      },
                      required: ['near'],
                      additionalProperties: false,
                      description: 'a point by it',
                    },
                  ],
                  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                },
                minItems: 1,
                description: 'the edges to bevel',
              },
            },
            required: ['edges'],
            additionalProperties: false,
            description: 'edges by name',
          },
          {
            type: 'object',
            properties: {
              sharperThanDeg: {
                type: 'number',
                minimum: 1,
                exclusiveMaximum: 180,
                description: "every edge whose two faces bend more than this many degrees is beveled. It picks the edges of the faces as Drydock's tools see them: where two triangles pair into a four-sided face (they bend under 40 degrees, as loop cut and subdivision treat them), their shared edge is that face's diagonal and is never picked by angle; to bevel such an edge, name it in edges",
                "x-unit": 'deg',
              },
              within: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]', "x-unit": 'ft' },
                minItems: 2,
                maxItems: 2,
                description: 'only edges with both corners inside this box: the low corner, then the high corner; left out for no box. Every sharp edge with both corners inside is taken, short uprights included',
              },
            },
            required: ['sharperThanDeg'],
            additionalProperties: false,
            description: 'every edge sharper than an angle',
          },
        ],
        description: 'the edges to bevel: { edges: [{ a, b } or { near }, ...] }, or { sharperThanDeg, within? }',
      },
      opts: {
        type: 'object',
        properties: {
          width: {
            type: 'number',
            exclusiveMinimum: 0,
            description: "feet from the edge to where the bevel begins on either side, measured over the surface. A place with less room gets a narrower strip there alone; an edge with no room stays sharp. The note names both. A bevel that stops where the edge goes on runs out to a point over about twice its width. Refused where no edge has room, with the widest that fits. A body takes one width for all its edges, and is refused where that doesn't fit",
            "x-unit": 'ft',
          },
          segments: {
            type: 'integer',
            minimum: 1,
            maximum: 32,
            description: "a round's steps across; by default enough that each turns at most 20 degrees. A chamfer is one",
          },
          profile: { enum: ['round', 'chamfer'], description: "'round' (the default): a curved strip lit smooth into its faces; 'chamfer': one flat band" },
        },
        required: ['width'],
        additionalProperties: false,
        description: 'how wide and what shape',
      },
    },
  },
  filletParts: {
    summary: 'Rounds the join of two Hull or Mesh parts with a strip; the first takes the result, the second is deleted.',
    params: {
      opts: {
        type: 'object',
        properties: {
          radius: {
            anyOf: [
              { type: 'number', exclusiveMinimum: 0, "x-unit": 'ft', description: 'feet, of a ball rolled along the join' },
              { const: 'max', description: 'largest that fits' },
            ],
            description: "feet; the radius of the ball that rolls along the join. Refused with a radius that builds where a fixed radius is too large for the bend in the join or runs into the part; where none builds, the strip narrows to nothing there and the note says where. Or 'max' for the largest radius that fits",
          },
          segments: { type: 'integer', minimum: 1, maximum: 64, description: 'steps across the round strip; by default enough that each turns at most 20 degrees' },
          paint: {
            enum: ['a', 'b', 'split'],
            description: "whose paint the strip takes: by default the fillet takes the first part's paint; 'b' takes the second's; 'split' meets in the middle, each part's paint on its own half. It is taken along the join from the faces beside the strip, so a part painted in several colors carries them into it",
          },
        },
        required: ['radius'],
        additionalProperties: false,
        description: "how big and how smooth. Each call fillets one pair, and a second fillet runs on the result of the first: for three parts joined in a chain, fillet the middle one to the base first, then the end one to the result. Filleting over an earlier fillet's strip isn't detected yet, so fillet the joins of a part before adding parts whose fillets would reach it",
      },
    },
  },
  symmetrizePart: {
    summary: 'Makes a Hull or Mesh part symmetric about a plane, rebuilt from one half or as a twin part.',
    params: {
      sym: {
        type: 'object',
        properties: {
          axis: { enum: ['x', 'y', 'z'], description: "the axis square to the plane: 'x' (the default), 'y' or 'z'" },
          at: { type: 'number', description: 'feet; 0 by default', "x-unit": 'ft' },
          keep: { enum: ['positive', 'negative'], description: "the side kept and mirrored onto the other: 'positive' (the default) or 'negative'" },
          twin: {
            anyOf: [
              { type: 'integer', minimum: 0, maximum: 65535, description: 'a Hull or Mesh part, not this one, whose faces become the mirror image' },
              { const: 'new' },
            ],
            description: "make a mirrored twin in place of rebuilding the part: 'new' adds one as a copy of the part, a part id gives that part the mirror; the part must lie on one side of the plane, and keep isn't used",
          },
        },
        additionalProperties: false,
        description: 'the plane (x = 0 by default) and the side kept (+x by default). Without twin the part is split at the plane, the far side dropped and the kept half mirrored; corners within 3.1 mm of the plane are moved onto it, faces lying in it are dropped, and the seam is lit smooth where the halves meet at under 40 degrees. The mirrored half carries the same UVs, so a texture shows mirrored there',
      },
    },
  },
  arrayPart: {
    summary: 'Copies a part along a line or round an axis, as new parts or faces.',
    params: {
      spec: {
        anyOf: [
          {
            type: 'object',
            properties: {
              line: {
                type: 'object',
                properties: {
                  count: { type: 'integer', minimum: 2, maximum: 1000, description: 'how many copies in all, the part itself the first: 2 to 1000' },
                  step: {
                    type: 'array',
                    items: { type: 'number' },
                    minItems: 3,
                    maxItems: 3,
                    description: 'how far each copy is from the one before, [x, y, z] in feet; not zero',
                    "x-unit": 'ft',
                  },
                },
                required: ['count', 'step'],
                additionalProperties: false,
                description: 'the copies',
              },
            },
            required: ['line'],
            additionalProperties: false,
            description: 'copies along a line',
          },
          {
            type: 'object',
            properties: {
              radial: {
                type: 'object',
                properties: {
                  count: { type: 'integer', minimum: 2, maximum: 1000, description: 'how many copies in all, the part itself the first: 2 to 1000' },
                  axis: {
                    anyOf: [
                      { enum: ['x', 'y', 'z'] },
                      { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a direction [x, y, z], not zero' },
                    ],
                    description: "the axis the copies turn about: 'x', 'y', 'z' or a direction [x, y, z]",
                  },
                  through: {
                    type: 'array',
                    items: { type: 'number' },
                    minItems: 3,
                    maxItems: 3,
                    description: 'a point the axis passes through; the origin by default',
                    "x-unit": 'ft',
                  },
                  sweepDeg: {
                    type: 'number',
                    minimum: -360,
                    maximum: 360,
                    description: 'the angle the copies are spread over, degrees, from -360 to 360 and not 0; 360 (the default) puts them evenly round a full circle with none at the end, a smaller angle puts a copy at each end',
                    "x-unit": 'deg',
                  },
                },
                required: ['count', 'axis'],
                additionalProperties: false,
                description: 'the copies',
              },
            },
            required: ['radial'],
            additionalProperties: false,
            description: 'copies round an axis',
          },
        ],
        description: 'how the copies are placed: { line: { count, step } } or { radial: { count, axis, through?, sweepDeg? } }. The first copy is the part as it is',
      },
      opts: {
        type: 'object',
        properties: {
          into: {
            enum: ['parts', 'same'],
            description: "'parts' (the default): each copy is a new part, a copy of the part (group kept, references to other parts cleared) in its place, as the game's Paste At and Paste Radial make them, and any part that can be moved will do; 'same': the copies' faces all go into this Hull or Mesh part, refused when two copies meet (touching counts) or come within 3.1 mm of each other",
          },
          linked: {
            type: 'boolean',
            description: "true: the Hull or Mesh part and its copies become linked copies sharing one surface, as duplicateLinked makes them; with into 'parts' only. False by default",
          },
        },
        additionalProperties: false,
        description: 'where the copies go',
      },
    },
  },
  bridge: {
    summary: 'Joins two face regions or openings of Hull or Mesh parts with a tube; a second part on endB is joined in and deleted.',
    params: {
      endA: {
        anyOf: [
          {
            type: 'object',
            properties: {
              part: {
                type: 'integer',
                minimum: 0,
                maximum: 65535,
                description: 'the part the faces are on; left out, the part being edited. Only endB may name another part, which is joined to it and deleted',
              },
              region: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      faces: {
                        type: 'array',
                        items: { type: 'integer', minimum: 0, description: 'a face number' },
                        minItems: 1,
                        description: 'the faces',
                      },
                    },
                    required: ['faces'],
                    additionalProperties: false,
                    description: 'faces by number; a number takes the whole face',
                  },
                  {
                    type: 'object',
                    properties: {
                      seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
                      maxAngleDeg: {
                        type: 'number',
                        exclusiveMinimum: 0,
                        maximum: 180,
                        description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                        "x-unit": 'deg',
                      },
                    },
                    required: ['seed'],
                    additionalProperties: false,
                    description: 'the faces reached from one face across gentle bends',
                  },
                  {
                    type: 'object',
                    properties: {
                      box: {
                        type: 'array',
                        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]', "x-unit": 'ft' },
                        minItems: 2,
                        maxItems: 2,
                        description: 'the low corner, then the high corner',
                      },
                    },
                    required: ['box'],
                    additionalProperties: false,
                    description: 'the faces wholly inside a box',
                  },
                  {
                    type: 'object',
                    properties: {
                      like: {
                        anyOf: [
                          { type: 'integer', minimum: 0, description: 'a face number' },
                          {
                            type: 'array',
                            items: { type: 'integer', minimum: 0, description: 'a face number' },
                            minItems: 1,
                            description: 'faces; any face alike to one of them is picked',
                          },
                        ],
                        description: 'the face or faces to match; they are picked too',
                      },
                      by: {
                        enum: ['paint', 'material', 'attributes'],
                        description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
                      },
                    },
                    required: ['like', 'by'],
                    additionalProperties: false,
                    description: 'the faces alike to some faces, by paint, material or every setting',
                  },
                ],
                description: 'faces of the part: { faces: [i, ...] }, { seed, maxAngleDeg? }, { box: [low, high] } or { like, by }',
              },
            },
            required: ['region'],
            additionalProperties: false,
            description: "faces of a part, removed; their edge must go round once and is the end's loop",
          },
          {
            type: 'object',
            properties: {
              part: {
                type: 'integer',
                minimum: 0,
                maximum: 65535,
                description: 'the part the opening is on; left out, the part being edited. Only endB may name another part, which is joined to it and deleted',
              },
              opening: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      a: {
                        type: 'array',
                        items: { type: 'number' },
                        minItems: 3,
                        maxItems: 3,
                        description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                        "x-unit": 'ft',
                      },
                      b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]', "x-unit": 'ft' },
                    },
                    required: ['a', 'b'],
                    additionalProperties: false,
                    description: 'its two corners',
                  },
                  {
                    type: 'object',
                    properties: {
                      near: {
                        type: 'array',
                        items: { type: 'number' },
                        minItems: 3,
                        maxItems: 3,
                        description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                        "x-unit": 'ft',
                      },
                    },
                    required: ['near'],
                    additionalProperties: false,
                    description: 'a point by it',
                  },
                ],
                description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
              },
            },
            required: ['opening'],
            additionalProperties: false,
            description: 'an opening: the open loop through an edge with a face on one side only',
          },
        ],
        description: 'one end of the tube: { part?, region } (faces, removed) or { part?, opening } (an open loop by one of its edges)',
      },
      endB: {
        anyOf: [
          {
            type: 'object',
            properties: {
              part: {
                type: 'integer',
                minimum: 0,
                maximum: 65535,
                description: 'the part the faces are on; left out, the part being edited. Only endB may name another part, which is joined to it and deleted',
              },
              region: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      faces: {
                        type: 'array',
                        items: { type: 'integer', minimum: 0, description: 'a face number' },
                        minItems: 1,
                        description: 'the faces',
                      },
                    },
                    required: ['faces'],
                    additionalProperties: false,
                    description: 'faces by number; a number takes the whole face',
                  },
                  {
                    type: 'object',
                    properties: {
                      seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
                      maxAngleDeg: {
                        type: 'number',
                        exclusiveMinimum: 0,
                        maximum: 180,
                        description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                        "x-unit": 'deg',
                      },
                    },
                    required: ['seed'],
                    additionalProperties: false,
                    description: 'the faces reached from one face across gentle bends',
                  },
                  {
                    type: 'object',
                    properties: {
                      box: {
                        type: 'array',
                        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]', "x-unit": 'ft' },
                        minItems: 2,
                        maxItems: 2,
                        description: 'the low corner, then the high corner',
                      },
                    },
                    required: ['box'],
                    additionalProperties: false,
                    description: 'the faces wholly inside a box',
                  },
                  {
                    type: 'object',
                    properties: {
                      like: {
                        anyOf: [
                          { type: 'integer', minimum: 0, description: 'a face number' },
                          {
                            type: 'array',
                            items: { type: 'integer', minimum: 0, description: 'a face number' },
                            minItems: 1,
                            description: 'faces; any face alike to one of them is picked',
                          },
                        ],
                        description: 'the face or faces to match; they are picked too',
                      },
                      by: {
                        enum: ['paint', 'material', 'attributes'],
                        description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
                      },
                    },
                    required: ['like', 'by'],
                    additionalProperties: false,
                    description: 'the faces alike to some faces, by paint, material or every setting',
                  },
                ],
                description: 'faces of the part: { faces: [i, ...] }, { seed, maxAngleDeg? }, { box: [low, high] } or { like, by }',
              },
            },
            required: ['region'],
            additionalProperties: false,
            description: "faces of a part, removed; their edge must go round once and is the end's loop",
          },
          {
            type: 'object',
            properties: {
              part: {
                type: 'integer',
                minimum: 0,
                maximum: 65535,
                description: 'the part the opening is on; left out, the part being edited. Only endB may name another part, which is joined to it and deleted',
              },
              opening: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      a: {
                        type: 'array',
                        items: { type: 'number' },
                        minItems: 3,
                        maxItems: 3,
                        description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                        "x-unit": 'ft',
                      },
                      b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]', "x-unit": 'ft' },
                    },
                    required: ['a', 'b'],
                    additionalProperties: false,
                    description: 'its two corners',
                  },
                  {
                    type: 'object',
                    properties: {
                      near: {
                        type: 'array',
                        items: { type: 'number' },
                        minItems: 3,
                        maxItems: 3,
                        description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                        "x-unit": 'ft',
                      },
                    },
                    required: ['near'],
                    additionalProperties: false,
                    description: 'a point by it',
                  },
                ],
                description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
              },
            },
            required: ['opening'],
            additionalProperties: false,
            description: 'an opening: the open loop through an edge with a face on one side only',
          },
        ],
        description: 'one end of the tube: { part?, region } (faces, removed) or { part?, opening } (an open loop by one of its edges)',
      },
      opts: {
        type: 'object',
        properties: {
          segments: {
            type: 'integer',
            minimum: 1,
            description: 'rows of faces along the tube; 1 by default, and for a smooth tube enough that each step turns at most 20 degrees',
          },
          curve: {
            enum: ['straight', 'smooth'],
            description: "'straight' (the default): each rail a straight line; 'smooth': each rail leaves its end along the way that end faces and curves round to the other",
          },
          strength: {
            type: 'number',
            exclusiveMinimum: 0,
            description: "how far a smooth rail's handles reach, as a share of a third of the ends' distance apart; 1 by default. The rings stay parallel to the end planes, so the tube narrows where its path turns across them. Too long on ends close together and the tube folds or runs into itself, refused with a strength that builds",
          },
          twist: {
            type: 'integer',
            description: 'how many points round the loop the pairing is turned from the best match; 0 by default, negative the other way. A tube that folds over is refused with a twist that builds',
          },
          faceAttributes: {
            type: 'object',
            properties: {
              colorTheme: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a theme color index, 0 to 255' },
              texIndex: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'the palette slot (0 to 14 in a design)' },
              surfaceEffect: { anyOf: [{ type: 'integer', minimum: 0, maximum: 255 }, { type: 'null' }], description: 'a surface effect, 0 to 255' },
              opacity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (invisible) to 1 (opaque)' },
              reflectivity: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'reflectivity' },
              selfIllumination: { anyOf: [{ type: 'number' }, { type: 'null' }], description: '0 (lit by the room) to 1 (shown at its own brightness)' },
              shine: { anyOf: [{ type: 'number' }, { type: 'null' }], description: 'shine' },
              paint: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      spec: { type: 'integer', minimum: -128, maximum: 127, description: '1 for RGB' },
                      a: { type: 'integer', minimum: 0, maximum: 65535, description: 'alpha, 0 to 65535' },
                      r: { type: 'integer', minimum: 0, maximum: 65535, description: 'red, 0 to 65535' },
                      g: { type: 'integer', minimum: 0, maximum: 65535, description: 'green, 0 to 65535' },
                      b: { type: 'integer', minimum: 0, maximum: 65535, description: 'blue, 0 to 65535' },
                      pad: { type: 'integer', minimum: 0, maximum: 65535, description: '0' },
                    },
                    required: ['spec', 'a', 'r', 'g', 'b', 'pad'],
                    description: 'a color as the file stores it',
                  },
                  { type: 'null' },
                ],
                description: 'a paint color as the file stores it',
              },
            },
            additionalProperties: false,
            description: 'the attributes to set; null clears one',
          },
        },
        additionalProperties: false,
        description: 'how the tube is built',
      },
    },
  },
  deformPart: {
    summary: 'Tapers, twists or bends a Hull or Mesh part over a range along an axis.',
    params: {
      deform: {
        anyOf: [
          {
            type: 'object',
            properties: {
              taper: {
                type: 'object',
                properties: {
                  scale: {
                    anyOf: [
                      { type: 'number', exclusiveMinimum: 0, description: 'the scale across the axis at to, above 0; 1 leaves the part as it is' },
                      {
                        type: 'array',
                        items: { type: 'number' },
                        minItems: 2,
                        maxItems: 2,
                        description: 'two scales, above 0, across a world axis: x→(y, z), y→(z, x), z→(x, y)',
                      },
                    ],
                    description: 'the scale the part has across the axis at to and past it: a number, or [across1, across2] on a world axis',
                  },
                },
                required: ['scale'],
                additionalProperties: false,
                description: 'the taper',
              },
            },
            required: ['taper'],
            additionalProperties: false,
            description: 'a taper',
          },
          {
            type: 'object',
            properties: {
              twist: {
                type: 'object',
                properties: {
                  angleDeg: { type: 'number', description: 'the turn about the axis at to and past it, degrees; negative turns the other way', "x-unit": 'deg' },
                },
                required: ['angleDeg'],
                additionalProperties: false,
                description: 'the twist',
              },
            },
            required: ['twist'],
            additionalProperties: false,
            description: 'a twist',
          },
          {
            type: 'object',
            properties: {
              bend: {
                type: 'object',
                properties: {
                  angleDeg: {
                    type: 'number',
                    minimum: -360,
                    maximum: 360,
                    description: 'the angle the stretch from from to to bends through, degrees, -360 to 360; negative bends away from toward. The arc is circular, of radius (to - from) / angle, and must be wider than the part reaches toward its inside',
                    "x-unit": 'deg',
                  },
                  toward: {
                    type: 'array',
                    items: { type: 'number' },
                    minItems: 3,
                    maxItems: 3,
                    description: 'the way it bends, [x, y, z]; made square to the axis, so it must not run along it',
                  },
                },
                required: ['angleDeg', 'toward'],
                additionalProperties: false,
                description: 'the bend',
              },
            },
            required: ['bend'],
            additionalProperties: false,
            description: 'a bend',
          },
        ],
        description: 'what the deformer does: { taper: { scale } }, { twist: { angleDeg } } or { bend: { angleDeg, toward } }',
      },
      range: {
        type: 'object',
        properties: {
          axis: {
            anyOf: [
              { enum: ['x', 'y', 'z'] },
              { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a direction [x, y, z], not zero' },
            ],
            description: "the axis: 'x', 'y', 'z' or a direction [x, y, z]",
          },
          through: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: 'a point the axis passes through, where from and to are measured from; the origin by default',
            "x-unit": 'ft',
          },
          from: { type: 'number', description: 'where the deformation starts, feet along the axis', "x-unit": 'ft' },
          to: { type: 'number', description: 'where it is full, feet along the axis; above from', "x-unit": 'ft' },
          ease: {
            enum: ['linear', 'smooth'],
            description: "how a taper or twist grows from from to to: 'linear' (the default) or 'smooth' (starting and ending gently); a bend takes none",
          },
        },
        required: ['axis', 'from', 'to'],
        additionalProperties: false,
        description: 'where along an axis the deformer acts: before from nothing moves; from from to to it grows; past to a taper keeps its scale, a twist its full turn, and a bend carries the part on rigidly',
      },
    },
  },
  decimateParts: {
    summary: 'Takes triangles out of Hull or Mesh parts, keeping the shape within 1 cm by default. autoUV stock shapes first.',
    params: {
      opts: {
        type: 'object',
        properties: {
          target: {
            anyOf: [
              {
                type: 'object',
                properties: {
                  triangles: {
                    type: 'integer',
                    minimum: 0,
                    description: 'the triangles all the parts together should come down to; refused when they have that many or fewer already. Flat areas give up their points first, so a flat part gives up more than a curved one',
                  },
                },
                required: ['triangles'],
                additionalProperties: false,
                description: 'a triangle count',
              },
              {
                type: 'object',
                properties: {
                  ratio: {
                    type: 'number',
                    exclusiveMinimum: 0,
                    exclusiveMaximum: 1,
                    description: 'the share of the triangles now to keep, above 0 and below 1: 0.5 halves them',
                  },
                },
                required: ['ratio'],
                additionalProperties: false,
                description: 'a share',
              },
              {
                type: 'object',
                properties: {
                  maxErrorFt: {
                    type: 'number',
                    minimum: 0,
                    description: 'feet: take out every point that can go while each stays within this of the surface left',
                    "x-unit": 'ft',
                  },
                },
                required: ['maxErrorFt'],
                additionalProperties: false,
                description: 'an error bound',
              },
            ],
            description: "{ triangles }, { ratio } or { maxErrorFt }. A count or share the bound won't allow stops early, and the notes say at how many and why",
          },
          maxErrorFt: {
            type: 'number',
            minimum: 0,
            description: 'with a triangles or ratio target, the furthest in feet any point taken out may be left from the surface; 1 cm (0.0328 ft) by default. Open rims and creases follow it; UV seams, color lines and hard lines in the shading keep within the bound or 1 cm, whichever is smaller. Leave it out with a { maxErrorFt } target',
            "x-unit": 'ft',
          },
          creaseDeg: {
            type: 'number',
            minimum: 0,
            maximum: 180,
            description: 'edges whose faces bend more than this many degrees are creases, which only shorten along themselves; 40 by default',
            "x-unit": 'deg',
          },
          locked: {
            type: 'array',
            items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a point [x, y, z]', "x-unit": 'ft' },
            description: 'points that stay, matched within 0.00001 ft',
          },
          keepJoins: {
            type: 'boolean',
            description: 'true (the default): every point lying on another Hull or Mesh part (within 3.1 mm) stays, and so do the corners of each face a corner of another part stands on, so parts that meet still meet point to point and a fin stays on its hull; false lets them go, which can leave cracks and T-junctions at the joins',
          },
        },
        required: ['target'],
        additionalProperties: false,
        description: 'what to decimate to and how',
      },
    },
  },
  shellPart: {
    summary: 'Gives an open surface in a Hull or Mesh part a thickness, with a rim round open edges.',
    params: {
      opts: {
        type: 'object',
        properties: {
          thickness: {
            type: 'number',
            exclusiveMinimum: 0,
            description: 'feet: the thickness each face gets, square to itself; a corner on a crease moves up to 4 times as far. At least 3.1 mm, or the rims would be slivers. Refused where the surface curves tighter than this, has faces too narrow for it, or comes this close to itself, naming a thinner shell that builds where one does',
            "x-unit": 'ft',
          },
          side: {
            enum: ['in', 'out', 'both'],
            description: "'in' (the default): the faces stay where they are and the copy goes behind them; 'out': the copy goes in front and the faces themselves turn to face in; 'both': each side moves half the thickness",
          },
          rim: {
            enum: ['flat', 'smooth'],
            description: "'flat' (the default): each rim face lit as one flat face; 'smooth': lit smooth round the loop where it turns less than 40 degrees",
          },
        },
        required: ['thickness'],
        additionalProperties: false,
        description: 'how thick, and which way',
      },
    },
  },
  moveElements: {
    summary: 'Moves points, edges or faces of a Hull or Mesh part by a transform; clip keeps points on a plane; uv: correct keeps the texture still; falloff is proportional editing.',
    params: {
      elements: {
        anyOf: [
          {
            type: 'object',
            properties: {
              points: {
                type: 'array',
                items: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: 'a corner [x, y, z], within 0.003 mm of a corner of the part',
                  "x-unit": 'ft',
                },
                minItems: 1,
                description: 'the points',
              },
            },
            required: ['points'],
            additionalProperties: false,
            description: 'points by position',
          },
          {
            type: 'object',
            properties: {
              edges: {
                type: 'array',
                items: {
                  anyOf: [
                    {
                      type: 'object',
                      properties: {
                        a: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                          "x-unit": 'ft',
                        },
                        b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]', "x-unit": 'ft' },
                      },
                      required: ['a', 'b'],
                      additionalProperties: false,
                      description: 'its two corners',
                    },
                    {
                      type: 'object',
                      properties: {
                        near: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                          "x-unit": 'ft',
                        },
                      },
                      required: ['near'],
                      additionalProperties: false,
                      description: 'a point by it',
                    },
                  ],
                  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                },
                minItems: 1,
                description: 'the edges',
              },
            },
            required: ['edges'],
            additionalProperties: false,
            description: 'edges',
          },
          {
            type: 'object',
            properties: {
              faces: {
                type: 'array',
                items: { type: 'integer', minimum: 0, description: 'a face number' },
                minItems: 1,
                description: 'the faces',
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces by number; a number takes the whole face',
          },
          {
            type: 'object',
            properties: {
              seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
              maxAngleDeg: {
                type: 'number',
                exclusiveMinimum: 0,
                maximum: 180,
                description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                "x-unit": 'deg',
              },
            },
            required: ['seed'],
            additionalProperties: false,
            description: 'the faces reached from one face across gentle bends',
          },
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]', "x-unit": 'ft' },
                minItems: 2,
                maxItems: 2,
                description: 'the low corner, then the high corner',
              },
            },
            required: ['box'],
            additionalProperties: false,
            description: 'the faces wholly inside a box',
          },
          {
            type: 'object',
            properties: {
              like: {
                anyOf: [
                  { type: 'integer', minimum: 0, description: 'a face number' },
                  {
                    type: 'array',
                    items: { type: 'integer', minimum: 0, description: 'a face number' },
                    minItems: 1,
                    description: 'faces; any face alike to one of them is picked',
                  },
                ],
                description: 'the face or faces to match; they are picked too',
              },
              by: {
                enum: ['paint', 'material', 'attributes'],
                description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
              },
            },
            required: ['like', 'by'],
            additionalProperties: false,
            description: 'the faces alike to some faces, by paint, material or every setting',
          },
        ],
        description: 'elements of the part: { points: [[x, y, z], ...] }, { edges: [edge, ...] } or faces as a face selector',
      },
      opts: {
        type: 'object',
        properties: {
          clip: {
            type: 'array',
            items: {
              type: 'object',
              properties: {
                axis: { enum: ['x', 'y', 'z'], description: "the axis square to the plane: 'x' (the default), 'y' or 'z'" },
                at: { type: 'number', description: 'where the plane crosses the axis, feet; 0 by default', "x-unit": 'ft' },
                keep: { enum: ['positive', 'negative'], description: "the side kept and mirrored onto the other: 'positive' (the default) or 'negative'" },
              },
              additionalProperties: false,
              description: 'a plane whose points stay on it: a point within 3.1 mm of it keeps its coordinate across it and slides in it',
            },
            description: 'planes whose points stay on them',
          },
          uv: {
            enum: ['keep', 'correct'],
            description: 'keep: the texture moves and stretches with the points (the default); correct: the texture stays and the points slide over it',
          },
          ...MOVE_FALLOFF,
        },
        additionalProperties: false,
        description: 'how to move',
      },
    },
  },
  mergePoints: {
    summary: 'Merges points of a Hull or Mesh part: at center, first or last picked, or per connected group.',
    params: {
      elements: {
        anyOf: [
          {
            type: 'object',
            properties: {
              points: {
                type: 'array',
                items: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: 'a corner [x, y, z], within 0.003 mm of a corner of the part',
                },
                minItems: 1,
                description: 'the points',
              },
            },
            required: ['points'],
            additionalProperties: false,
            description: 'points by position',
          },
          {
            type: 'object',
            properties: {
              edges: {
                type: 'array',
                items: {
                  anyOf: [
                    {
                      type: 'object',
                      properties: {
                        a: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                        },
                        b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]' },
                      },
                      required: ['a', 'b'],
                      additionalProperties: false,
                      description: 'its two corners',
                    },
                    {
                      type: 'object',
                      properties: {
                        near: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                        },
                      },
                      required: ['near'],
                      additionalProperties: false,
                      description: 'a point by it',
                    },
                  ],
                  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                },
                minItems: 1,
                description: 'the edges',
              },
            },
            required: ['edges'],
            additionalProperties: false,
            description: 'edges',
          },
          {
            type: 'object',
            properties: {
              faces: {
                type: 'array',
                items: { type: 'integer', minimum: 0, description: 'a face number' },
                minItems: 1,
                description: 'the faces',
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces by number; a number takes the whole face',
          },
          {
            type: 'object',
            properties: {
              seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
              maxAngleDeg: {
                type: 'number',
                exclusiveMinimum: 0,
                maximum: 180,
                description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
              },
            },
            required: ['seed'],
            additionalProperties: false,
            description: 'the faces reached from one face across gentle bends',
          },
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]' },
                minItems: 2,
                maxItems: 2,
                description: 'the low corner, then the high corner',
              },
            },
            required: ['box'],
            additionalProperties: false,
            description: 'the faces wholly inside a box',
          },
          {
            type: 'object',
            properties: {
              like: {
                anyOf: [
                  { type: 'integer', minimum: 0, description: 'a face number' },
                  {
                    type: 'array',
                    items: { type: 'integer', minimum: 0, description: 'a face number' },
                    minItems: 1,
                    description: 'faces; any face alike to one of them is picked',
                  },
                ],
                description: 'the face or faces to match; they are picked too',
              },
              by: {
                enum: ['paint', 'material', 'attributes'],
                description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
              },
            },
            required: ['like', 'by'],
            additionalProperties: false,
            description: 'the faces alike to some faces, by paint, material or every setting',
          },
        ],
        description: 'elements of the part: { points: [[x, y, z], ...] }, { edges: [edge, ...] } or faces as a face selector',
      },
      opts: {
        type: 'object',
        properties: {
          at: {
            enum: ['centre', 'first', 'last', 'collapse'],
            description: 'centre: all to their middle; first or last: to the first or last point picked (give { points } in order); collapse: each joined group to its own middle',
          },
        },
        required: ['at'],
        additionalProperties: false,
        description: 'where the points go',
      },
    },
  },
  mergeByDistance: {
    summary: 'Merges points of a Hull or Mesh part closer than a distance.',
    params: {
      opts: {
        type: 'object',
        properties: {
          distanceFt: {
            type: 'number',
            exclusiveMinimum: 0.00001,
            maximum: 1,
            description: 'feet: points closer than this to a lower-numbered point go into it; more than 0.003 mm, at most 1 ft',
          },
          elements: {
            anyOf: [
              {
                type: 'object',
                properties: {
                  points: {
                    type: 'array',
                    items: {
                      type: 'array',
                      items: { type: 'number' },
                      minItems: 3,
                      maxItems: 3,
                      description: 'a corner [x, y, z], within 0.003 mm of a corner of the part',
                    },
                    minItems: 1,
                    description: 'the points',
                  },
                },
                required: ['points'],
                additionalProperties: false,
                description: 'points by position',
              },
              {
                type: 'object',
                properties: {
                  edges: {
                    type: 'array',
                    items: {
                      anyOf: [
                        {
                          type: 'object',
                          properties: {
                            a: {
                              type: 'array',
                              items: { type: 'number' },
                              minItems: 3,
                              maxItems: 3,
                              description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                            },
                            b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]' },
                          },
                          required: ['a', 'b'],
                          additionalProperties: false,
                          description: 'its two corners',
                        },
                        {
                          type: 'object',
                          properties: {
                            near: {
                              type: 'array',
                              items: { type: 'number' },
                              minItems: 3,
                              maxItems: 3,
                              description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                            },
                          },
                          required: ['near'],
                          additionalProperties: false,
                          description: 'a point by it',
                        },
                      ],
                      description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                    },
                    minItems: 1,
                    description: 'the edges',
                  },
                },
                required: ['edges'],
                additionalProperties: false,
                description: 'edges',
              },
              {
                type: 'object',
                properties: {
                  faces: {
                    type: 'array',
                    items: { type: 'integer', minimum: 0, description: 'a face number' },
                    minItems: 1,
                    description: 'the faces',
                  },
                },
                required: ['faces'],
                additionalProperties: false,
                description: 'faces by number; a number takes the whole face',
              },
              {
                type: 'object',
                properties: {
                  seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
                  maxAngleDeg: {
                    type: 'number',
                    exclusiveMinimum: 0,
                    maximum: 180,
                    description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                  },
                },
                required: ['seed'],
                additionalProperties: false,
                description: 'the faces reached from one face across gentle bends',
              },
              {
                type: 'object',
                properties: {
                  box: {
                    type: 'array',
                    items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]' },
                    minItems: 2,
                    maxItems: 2,
                    description: 'the low corner, then the high corner',
                  },
                },
                required: ['box'],
                additionalProperties: false,
                description: 'the faces wholly inside a box',
              },
              {
                type: 'object',
                properties: {
                  like: {
                    anyOf: [
                      { type: 'integer', minimum: 0, description: 'a face number' },
                      {
                        type: 'array',
                        items: { type: 'integer', minimum: 0, description: 'a face number' },
                        minItems: 1,
                        description: 'faces; any face alike to one of them is picked',
                      },
                    ],
                    description: 'the face or faces to match; they are picked too',
                  },
                  by: {
                    enum: ['paint', 'material', 'attributes'],
                    description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
                  },
                },
                required: ['like', 'by'],
                additionalProperties: false,
                description: 'the faces alike to some faces, by paint, material or every setting',
              },
            ],
            description: 'only these points take part; all of them when left out',
          },
        },
        required: ['distanceFt'],
        additionalProperties: false,
        description: 'how close, and which points',
      },
    },
  },
  dissolve: {
    summary: 'Dissolves points, edges or faces of a face-list or state-mesh part: the faces round them become one.',
    params: {
      elements: {
        anyOf: [
          {
            type: 'object',
            properties: {
              points: {
                type: 'array',
                items: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: 'a corner [x, y, z], within 0.003 mm of a corner of the part',
                },
                minItems: 1,
                description: 'the points',
              },
            },
            required: ['points'],
            additionalProperties: false,
            description: 'points by position',
          },
          {
            type: 'object',
            properties: {
              edges: {
                type: 'array',
                items: {
                  anyOf: [
                    {
                      type: 'object',
                      properties: {
                        a: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                        },
                        b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]' },
                      },
                      required: ['a', 'b'],
                      additionalProperties: false,
                      description: 'its two corners',
                    },
                    {
                      type: 'object',
                      properties: {
                        near: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                        },
                      },
                      required: ['near'],
                      additionalProperties: false,
                      description: 'a point by it',
                    },
                  ],
                  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                },
                minItems: 1,
                description: 'the edges',
              },
            },
            required: ['edges'],
            additionalProperties: false,
            description: 'edges',
          },
          {
            type: 'object',
            properties: {
              faces: {
                type: 'array',
                items: { type: 'integer', minimum: 0, description: 'a face number' },
                minItems: 1,
                description: 'the faces',
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces by number; a number takes the whole face',
          },
          {
            type: 'object',
            properties: {
              seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
              maxAngleDeg: {
                type: 'number',
                exclusiveMinimum: 0,
                maximum: 180,
                description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
              },
            },
            required: ['seed'],
            additionalProperties: false,
            description: 'the faces reached from one face across gentle bends',
          },
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]' },
                minItems: 2,
                maxItems: 2,
                description: 'the low corner, then the high corner',
              },
            },
            required: ['box'],
            additionalProperties: false,
            description: 'the faces wholly inside a box',
          },
          {
            type: 'object',
            properties: {
              like: {
                anyOf: [
                  { type: 'integer', minimum: 0, description: 'a face number' },
                  {
                    type: 'array',
                    items: { type: 'integer', minimum: 0, description: 'a face number' },
                    minItems: 1,
                    description: 'faces; any face alike to one of them is picked',
                  },
                ],
                description: 'the face or faces to match; they are picked too',
              },
              by: {
                enum: ['paint', 'material', 'attributes'],
                description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
              },
            },
            required: ['like', 'by'],
            additionalProperties: false,
            description: 'the faces alike to some faces, by paint, material or every setting',
          },
        ],
        description: 'points, edges or faces. An edge also takes an end point left with two edges, as in Blender',
      },
      opts: {
        type: 'object',
        properties: {
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        additionalProperties: false,
        description: 'which state',
      },
    },
  },
  deleteElements: {
    summary: 'Deletes points, edges or faces of a face-list or state-mesh part, with the faces using them.',
    params: {
      elements: {
        anyOf: [
          {
            type: 'object',
            properties: {
              points: {
                type: 'array',
                items: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: 'a corner [x, y, z], within 0.003 mm of a corner of the part',
                  "x-unit": 'ft',
                },
                minItems: 1,
                description: 'the points',
              },
            },
            required: ['points'],
            additionalProperties: false,
            description: 'points by position',
          },
          {
            type: 'object',
            properties: {
              edges: {
                type: 'array',
                items: {
                  anyOf: [
                    {
                      type: 'object',
                      properties: {
                        a: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                          "x-unit": 'ft',
                        },
                        b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]', "x-unit": 'ft' },
                      },
                      required: ['a', 'b'],
                      additionalProperties: false,
                      description: 'its two corners',
                    },
                    {
                      type: 'object',
                      properties: {
                        near: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                          "x-unit": 'ft',
                        },
                      },
                      required: ['near'],
                      additionalProperties: false,
                      description: 'a point by it',
                    },
                  ],
                  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                },
                minItems: 1,
                description: 'the edges',
              },
            },
            required: ['edges'],
            additionalProperties: false,
            description: 'edges',
          },
          {
            type: 'object',
            properties: {
              faces: {
                type: 'array',
                items: { type: 'integer', minimum: 0, description: 'a face number' },
                minItems: 1,
                description: 'the faces',
              },
            },
            required: ['faces'],
            additionalProperties: false,
            description: 'faces by number; a number takes the whole face',
          },
          {
            type: 'object',
            properties: {
              seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
              maxAngleDeg: {
                type: 'number',
                exclusiveMinimum: 0,
                maximum: 180,
                description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                "x-unit": 'deg',
              },
            },
            required: ['seed'],
            additionalProperties: false,
            description: 'the faces reached from one face across gentle bends',
          },
          {
            type: 'object',
            properties: {
              box: {
                type: 'array',
                items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]', "x-unit": 'ft' },
                minItems: 2,
                maxItems: 2,
                description: 'the low corner, then the high corner',
              },
            },
            required: ['box'],
            additionalProperties: false,
            description: 'the faces wholly inside a box',
          },
          {
            type: 'object',
            properties: {
              like: {
                anyOf: [
                  { type: 'integer', minimum: 0, description: 'a face number' },
                  {
                    type: 'array',
                    items: { type: 'integer', minimum: 0, description: 'a face number' },
                    minItems: 1,
                    description: 'faces; any face alike to one of them is picked',
                  },
                ],
                description: 'the face or faces to match; they are picked too',
              },
              by: {
                enum: ['paint', 'material', 'attributes'],
                description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
              },
            },
            required: ['like', 'by'],
            additionalProperties: false,
            description: 'the faces alike to some faces, by paint, material or every setting',
          },
        ],
        description: 'points, edges or faces; a point or edge takes its faces',
      },
      opts: {
        type: 'object',
        properties: {
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        additionalProperties: false,
        description: 'which state',
      },
    },
  },
  extrudeEdges: {
    summary: 'Extrudes edges of a Hull or Mesh part by an offset: an open edge grows a strip, an inner one a fin.',
    params: {
      elements: {
        anyOf: [
          {
            type: 'object',
            properties: {
              points: {
                type: 'array',
                items: {
                  type: 'array',
                  items: { type: 'number' },
                  minItems: 3,
                  maxItems: 3,
                  description: 'a corner [x, y, z], within 0.003 mm of a corner of the part',
                },
                minItems: 1,
                description: 'the points',
              },
            },
            required: ['points'],
            additionalProperties: false,
            description: 'points by position',
          },
          {
            type: 'object',
            properties: {
              edges: {
                type: 'array',
                items: {
                  anyOf: [
                    {
                      type: 'object',
                      properties: {
                        a: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                        },
                        b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]' },
                      },
                      required: ['a', 'b'],
                      additionalProperties: false,
                      description: 'its two corners',
                    },
                    {
                      type: 'object',
                      properties: {
                        near: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                        },
                      },
                      required: ['near'],
                      additionalProperties: false,
                      description: 'a point by it',
                    },
                  ],
                  description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                },
                minItems: 1,
                description: 'the edges',
              },
            },
            required: ['edges'],
            additionalProperties: false,
            description: 'edges',
          },
        ],
        description: '{ edges: [edge, ...] } or { points: [[x, y, z], ...] } (edges with both ends picked); not faces, which push_pull moves',
      },
      opts: {
        type: 'object',
        properties: {
          offset: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: '[x, y, z] in feet: how far and which way the new edges sit from the picked ones; it needs a part square to every edge, at least 3.1 mm',
          },
        },
        required: ['offset'],
        additionalProperties: false,
        description: 'where the edges go',
      },
    },
  },
  joinFaces: {
    summary: 'Makes faces of a face-list or state-mesh part one face. They must touch, look alike and lie flat together.',
    params: {
      elements: { anyOf: FACE_FORMS, description: 'a number takes its whole joined face' },
      opts: {
        type: 'object',
        properties: {
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        additionalProperties: false,
        description: 'which state',
      },
    },
  },
  joinFlatFaces: {
    summary: 'Joins faces of face-list or state-mesh parts that touch, look alike and lie flat together.',
    params: {
      opts: {
        type: 'object',
        properties: {
          state: {
            type: 'integer',
            minimum: 0,
            maximum: 255,
            description: "a door's, landing gear's, lift's or turret's state (a door: 0 Closed, 10 Open; gear: 0 Extended, 10 Retracted)",
          },
        },
        additionalProperties: false,
        description: 'which state',
      },
    },
  },
  joinParts: {
    summary: "Joins Hull and Mesh parts into one: the others' faces and ties move to part into, and they go.",
    params: {},
  },
  separateParts: {
    summary: 'Separates faces of a Hull or Mesh part into new parts: those picked, or all loose pieces but the first.',
    params: {
      how: {
        anyOf: [
          {
            type: 'object',
            properties: {
              elements: {
                anyOf: [
                  {
                    type: 'object',
                    properties: {
                      points: {
                        type: 'array',
                        items: {
                          type: 'array',
                          items: { type: 'number' },
                          minItems: 3,
                          maxItems: 3,
                          description: 'a corner [x, y, z], within 0.003 mm of a corner of the part',
                        },
                        minItems: 1,
                        description: 'the points',
                      },
                    },
                    required: ['points'],
                    additionalProperties: false,
                    description: 'points by position',
                  },
                  {
                    type: 'object',
                    properties: {
                      edges: {
                        type: 'array',
                        items: {
                          anyOf: [
                            {
                              type: 'object',
                              properties: {
                                a: {
                                  type: 'array',
                                  items: { type: 'number' },
                                  minItems: 3,
                                  maxItems: 3,
                                  description: 'one corner [x, y, z], within 0.003 mm of a corner of the part; a loop cut measures `at` from this end',
                                },
                                b: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'the other corner [x, y, z]' },
                              },
                              required: ['a', 'b'],
                              additionalProperties: false,
                              description: 'its two corners',
                            },
                            {
                              type: 'object',
                              properties: {
                                near: {
                                  type: 'array',
                                  items: { type: 'number' },
                                  minItems: 3,
                                  maxItems: 3,
                                  description: 'a point [x, y, z]; the edge nearest it is used, and a loop cut measures `at` from its end nearer the point',
                                },
                              },
                              required: ['near'],
                              additionalProperties: false,
                              description: 'a point by it',
                            },
                          ],
                          description: 'an edge of the part: { a, b }, its two corners, or { near }, a point by it',
                        },
                        minItems: 1,
                        description: 'the edges',
                      },
                    },
                    required: ['edges'],
                    additionalProperties: false,
                    description: 'edges',
                  },
                  {
                    type: 'object',
                    properties: {
                      faces: {
                        type: 'array',
                        items: { type: 'integer', minimum: 0, description: 'a face number' },
                        minItems: 1,
                        description: 'the faces',
                      },
                    },
                    required: ['faces'],
                    additionalProperties: false,
                    description: 'faces by number; a number takes the whole face',
                  },
                  {
                    type: 'object',
                    properties: {
                      seed: { type: 'integer', minimum: 0, description: 'the face number to start from' },
                      maxAngleDeg: {
                        type: 'number',
                        exclusiveMinimum: 0,
                        maximum: 180,
                        description: 'the most two neighboring faces may bend and still join, degrees; 20 by default',
                      },
                    },
                    required: ['seed'],
                    additionalProperties: false,
                    description: 'the faces reached from one face across gentle bends',
                  },
                  {
                    type: 'object',
                    properties: {
                      box: {
                        type: 'array',
                        items: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3, description: 'a corner [x, y, z]' },
                        minItems: 2,
                        maxItems: 2,
                        description: 'the low corner, then the high corner',
                      },
                    },
                    required: ['box'],
                    additionalProperties: false,
                    description: 'the faces wholly inside a box',
                  },
                  {
                    type: 'object',
                    properties: {
                      like: {
                        anyOf: [
                          { type: 'integer', minimum: 0, description: 'a face number' },
                          {
                            type: 'array',
                            items: { type: 'integer', minimum: 0, description: 'a face number' },
                            minItems: 1,
                            description: 'faces; any face alike to one of them is picked',
                          },
                        ],
                        description: 'the face or faces to match; they are picked too',
                      },
                      by: {
                        enum: ['paint', 'material', 'attributes'],
                        description: "'paint': the same theme or paint color and its amount, and every face with no paint alike; 'material': the same palette slot shown; 'attributes': every setting the face stores",
                      },
                    },
                    required: ['like', 'by'],
                    additionalProperties: false,
                    description: 'the faces alike to some faces, by paint, material or every setting',
                  },
                ],
                description: 'elements of the part: { points: [[x, y, z], ...] }, { edges: [edge, ...] } or faces as a face selector',
              },
            },
            required: ['elements'],
            additionalProperties: false,
            description: 'the faces the elements take whole: points the faces with every corner picked, edges the faces with every edge picked, faces the faces',
          },
          {
            type: 'object',
            properties: { loose: { enum: [true], description: 'true' } },
            required: ['loose'],
            additionalProperties: false,
            description: 'each loose piece but the first becomes a part',
          },
        ],
        description: '{ elements } or { loose: true }',
      },
    },
  },
  withSymmetry: {
    summary: 'Runs edits as one step, then rebuilds linked parts so the mirrored half follows.',
    params: {
      links: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            part: { type: 'integer', minimum: 0, maximum: 65535, description: 'the Hull or Mesh part kept symmetric' },
            axis: { enum: ['x', 'y', 'z'], description: "the axis square to the plane: 'x' (the default), 'y' or 'z'" },
            at: { type: 'number', description: 'where the plane crosses the axis, feet; 0 by default' },
            keep: { enum: ['positive', 'negative'], description: "the side kept and mirrored onto the other: 'positive' (the default) or 'negative'" },
            twin: {
              type: 'integer',
              minimum: 0,
              maximum: 65535,
              description: "a Hull or Mesh part, not this one, that follows as the mirror image of the part; it must exist already ('new' is not allowed here). The part must lie on one side of the plane; keep isn't used",
            },
          },
          required: ['part'],
          additionalProperties: false,
          description: 'a part to keep symmetric while the edits run, and its plane',
        },
        minItems: 1,
        description: 'the parts to keep symmetric, each with its plane (x = 0 by default) and kept side (+x by default); a part may be linked once. Without twin the far half is rebuilt from the kept half; with twin the twin part becomes the mirror image. An edit that changes only the far half is refused, so say which half to edit, or keep the other side. When every edit is a deformPart, corners that lay on the plane before the edits and that they move off it by up to 5 cm are put back on it, and the notes say how many and how far; past that they are left where the edits put them. UVs, paint and glow on the far half always come from the kept half, mirrored; the notes say when the far half had its own before',
      },
      edits: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            op: {
              enum: [
                'addPart',
                'deletePart',
                'duplicatePart',
                'duplicateLinked',
                'transformParts',
                'transformDesign',
                'moveTurretPiece',
                'setPartSettings',
                'setPartState',
                'setPartFlags',
                'setPathEnds',
                'setOperatorPlace',
                'setFaceAttributes',
                'replaceGeometry',
                'smoothParts',
                'flattenParts',
                'projectPartUV',
                'importMesh',
                'setDesignProperties',
                'setPaletteSlot',
                'addTexture',
                'renameTexture',
                'setTextureKind',
                'applyTexture',
                'packPalette',
                'clearSlots',
                'moveSlot',
                'mergeSlots',
                'freeSlot',
                'pinSlot',
                'replaceTextureImage',
                'startStack',
                'addLayer',
                'setLayer',
                'removeLayer',
                'moveLayer',
                'resizeStack',
                'setLayerImage',
                'commitTexture',
                'commitTextures',
                'unwrap',
                'markSeams',
                'seamsFromAngle',
                'clearPendingSeams',
                'pinUVs',
                'packIslands',
                'stitchUVs',
                'weldUVs',
                'flipUVs',
                'alignUVs',
                'snapUVsToTexel',
                'projectUV',
                'stripUV',
                'setDetail',
                'setOverlay',
                'setOwnTexels',
                'atlasTextures',
                'makeDoorFromPart',
                'makeWindowFromPart',
                'setCanopyWindow',
                'wrapHull',
                'setPrimitive',
                'convertToForm',
                'makeDoor',
                'addDoor',
                'addLandingGear',
                'addPartOfType',
                'addScreenPlate',
                'addRoom',
                'addBarrierBox',
                'generateRoomVoid',
                'editRoom',
                'deleteRoom',
                'addLift',
                'setLiftStops',
                'addDoorBetween',
                'addBoardingRamp',
                'addRampPath',
                'addWindow',
                'addWindscreen',
                'generateWalkPaths',
                'repair',
                'placeKit',
                'placeProps',
                'revertPropOverrides',
                'updateProps',
                'duplicatePlacedProps',
                'pasteParts',
                'scaleShip',
                'setVolumes',
                'fitVolumes',
                'setModule',
                'setPartModule',
                'setStationPads',
                'setFiringPoint',
                'autoUV',
                'transformUV',
                'splitLengthwise',
                'setUVs',
                'atlasUV',
                'setEffectUV',
                'applyLook',
                'setFinish',
                'setCornerGlow',
                'setEffectIntensity',
                'tieToSystem',
                'addSectionLoft',
                'slicePart',
                'cutPart',
                'addPlates',
                'loopCut',
                'pushPull',
                'inset',
                'subdivideParts',
                'bevelEdges',
                'filletParts',
                'symmetrizePart',
                'arrayPart',
                'bridge',
                'deformPart',
                'decimateParts',
                'shellPart',
                'moveElements',
                'mergePoints',
                'mergeByDistance',
                'dissolve',
                'deleteElements',
                'extrudeEdges',
                'conformToSurface',
                'joinFaces',
                'joinFlatFaces',
                'joinParts',
                'separateParts',
                'withLinked',
                ...INTERIOR_OPS,
                ...HAND_OPS,
                ...SMOOTHING_OPS,
                ...DETAIL_OPS,
                ...GROUP_OPS,
                ...FORM_OPS,
                ...BODY_OPS,
                ...GEAR_OPS,
                ...TURRET_OPS,
                ...SHEET_OPS,
              ],
              description: "the edit's name",
            },
            args: { type: 'array', items: {}, description: "the edit's arguments in order, as its own tool takes them" },
          },
          required: ['op', 'args'],
          additionalProperties: false,
          description: 'one edit, as applyEdits takes it',
        },
        minItems: 1,
        description: 'the edits to run, in order, as one step, at least one; any edit but editWithSymmetry itself. The far half of each linked part is rebuilt from the kept half afterwards, so face selectors by number must be read again. Far-half changes made alongside kept-half changes are rebuilt over',
      },
    },
  },
  withLinked: {
    summary: 'Runs edits as one step, then gives the other linked copies of each group the shape the edits gave one of them.',
    params: {
      groups: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            parts: {
              type: 'array',
              items: {
                type: 'object',
                properties: {
                  id: { type: 'integer', minimum: 0, maximum: 65535, description: 'the Hull or Mesh part' },
                  matrix: {
                    type: 'array',
                    items: { type: 'number' },
                    minItems: 16,
                    maxItems: 16,
                    description: "the copy's placement against the group's first shape: 16 numbers, a 4x4 matrix row by row, bottom row 0, 0, 0, 1",
                  },
                },
                required: ['id', 'matrix'],
                additionalProperties: false,
                description: 'one copy',
              },
              minItems: 2,
              description: 'the copies, two or more different parts',
            },
          },
          required: ['parts'],
          additionalProperties: false,
          description: 'parts that are linked copies',
        },
        description: "the groups, as the design's companion keeps them; a part may be in one group. None: the edits only count as one, so what lies on the parts they move follows once, and a part that one of them moves itself doesn't follow another as well",
      },
      edits: {
        type: 'array',
        items: {
          type: 'object',
          properties: {
            op: {
              enum: [
                'addPart',
                'deletePart',
                'duplicatePart',
                'duplicateLinked',
                'transformParts',
                'transformDesign',
                'moveTurretPiece',
                'setPartSettings',
                'setPartState',
                'setPartFlags',
                'setPathEnds',
                'setOperatorPlace',
                'setFaceAttributes',
                'replaceGeometry',
                'smoothParts',
                'flattenParts',
                'projectPartUV',
                'importMesh',
                'setDesignProperties',
                'setPaletteSlot',
                'addTexture',
                'renameTexture',
                'setTextureKind',
                'applyTexture',
                'packPalette',
                'clearSlots',
                'moveSlot',
                'mergeSlots',
                'freeSlot',
                'pinSlot',
                'replaceTextureImage',
                'startStack',
                'addLayer',
                'setLayer',
                'removeLayer',
                'moveLayer',
                'resizeStack',
                'setLayerImage',
                'commitTexture',
                'commitTextures',
                'unwrap',
                'markSeams',
                'seamsFromAngle',
                'clearPendingSeams',
                'pinUVs',
                'packIslands',
                'stitchUVs',
                'weldUVs',
                'flipUVs',
                'alignUVs',
                'snapUVsToTexel',
                'projectUV',
                'stripUV',
                'setDetail',
                'setOverlay',
                'setOwnTexels',
                'atlasTextures',
                'makeDoorFromPart',
                'makeWindowFromPart',
                'setCanopyWindow',
                'wrapHull',
                'setPrimitive',
                'convertToForm',
                'makeDoor',
                'addDoor',
                'addLandingGear',
                'addPartOfType',
                'addScreenPlate',
                'addRoom',
                'addBarrierBox',
                'generateRoomVoid',
                'editRoom',
                'deleteRoom',
                'addLift',
                'setLiftStops',
                'addDoorBetween',
                'addBoardingRamp',
                'addRampPath',
                'addWindow',
                'addWindscreen',
                'generateWalkPaths',
                'repair',
                'placeKit',
                'placeProps',
                'revertPropOverrides',
                'updateProps',
                'duplicatePlacedProps',
                'pasteParts',
                'scaleShip',
                'setVolumes',
                'fitVolumes',
                'setModule',
                'setPartModule',
                'setStationPads',
                'setFiringPoint',
                'autoUV',
                'transformUV',
                'splitLengthwise',
                'setUVs',
                'atlasUV',
                'setEffectUV',
                'applyLook',
                'setFinish',
                'setCornerGlow',
                'setEffectIntensity',
                'tieToSystem',
                'addSectionLoft',
                'slicePart',
                'cutPart',
                'addPlates',
                'loopCut',
                'pushPull',
                'inset',
                'subdivideParts',
                'bevelEdges',
                'filletParts',
                'symmetrizePart',
                'arrayPart',
                'bridge',
                'deformPart',
                'decimateParts',
                'shellPart',
                'moveElements',
                'mergePoints',
                'mergeByDistance',
                'dissolve',
                'deleteElements',
                'extrudeEdges',
                'conformToSurface',
                'joinFaces',
                'joinFlatFaces',
                'joinParts',
                'separateParts',
                'withSymmetry',
                ...INTERIOR_OPS,
                ...HAND_OPS,
                ...SMOOTHING_OPS,
                ...DETAIL_OPS,
                ...GROUP_OPS,
                ...FORM_OPS,
                ...BODY_OPS,
                ...GEAR_OPS,
                ...TURRET_OPS,
                ...SHEET_OPS,
              ],
              description: "the edit's name",
            },
            args: { type: 'array', items: {}, description: "the edit's arguments in order, as its own tool takes them" },
          },
          required: ['op', 'args'],
          additionalProperties: false,
          description: 'one edit, as applyEdits takes it',
        },
        minItems: 1,
        description: "the edits to run, in order, as one step, at least one; any edit but withLinked itself. Afterwards each group's other copies get the shape the edits gave one of them; an edit that moves a copy whole and changes the shape its group shares is refused",
      },
    },
  },
  conformToSurface: {
    summary: 'Projects a Hull or Mesh part (or faces) onto a target surface.',
    params: {
      opts: {
        type: 'object',
        properties: {
          faces: { anyOf: FACE_FORMS, description: 'faces of the part to conform; all faces when left out' },
          offset: { type: 'number', 'x-unit': 'ft', description: 'standoff distance from the target surface, feet (0 by default)' },
          thickness: { type: 'number', exclusiveMinimum: 0, 'x-unit': 'ft', description: 'extrude the conformed sheet into a solid shell of this thickness, feet' },
          direction: {
            type: 'array',
            items: { type: 'number' },
            minItems: 3,
            maxItems: 3,
            description: 'projection direction [x, y, z]; uses surface normals or nearest target point when left out',
          },
          maxDistance: { type: 'number', exclusiveMinimum: 0, 'x-unit': 'ft', description: 'maximum projection distance, feet' },
        },
        additionalProperties: false,
        description: 'optional face selection, standoff offset, shell thickness, projection direction and maxDistance',
      },
    },
  },
  makeWindowFromPart: {
    summary: 'Makes a Hull or Mesh part a 3D Window part, such as a canopy, optionally cutting the hull.',
    params: {
      opts: {
        type: 'object',
        properties: {
          room: {
            anyOf: [{ type: 'string' }, { type: 'integer', minimum: 0, maximum: 65535 }],
            description: "room name or key (like 'room-1') or Room part id for group and lighting",
          },
          opacity: { type: 'number', minimum: 0, maximum: 1, description: 'glass opacity, 0 (clear) to 1 (opaque)' },
          cutHull: { type: 'boolean', description: 'cut a matching opening in the enclosing hull' },
          keepSource: { type: 'boolean', description: 'keep the source part instead of replacing it' },
          style: { type: 'string', enum: ['flush', 'canopy'], description: "'flush' (default) or 'canopy'" },
        },
        additionalProperties: false,
        description: 'optional room, opacity, cutHull and keepSource',
      },
    },
  },
  setCanopyWindow: {
    summary: "Changes a 3D Window part's hull cutting, glass opacity or room.",
    params: {
      opts: {
        type: 'object',
        properties: {
          cutHull: { type: 'boolean', description: 'true to cut intersecting closed hulls, false to heal hull cutouts while keeping the Window part' },
          opacity: { type: 'number', minimum: 0, maximum: 1, description: 'glass opacity, 0 (clear) to 1 (opaque)' },
          room: {
            anyOf: [{ type: 'string' }, { type: 'integer', minimum: 0, maximum: 65535 }, { type: 'null' }],
            description: "room name, key (like 'room-1'), or part id for group and lighting; null clears the group",
          },
          style: { type: 'string', enum: ['flush', 'canopy'], description: "'flush' (default) or 'canopy'" },
        },
        additionalProperties: false,
        description: 'optional; room null clears it',
      },
    },
  },
  wrapHull: {
    summary: 'Wraps rooms in a closed, editable Form Hull part.',
    params: {
      rooms: {
        type: 'array',
        items: { anyOf: [{ type: 'string' }, { type: 'integer', minimum: 0, maximum: 65535 }] },
        description: "rooms to wrap (names, keys like 'room-1', or part ids); omit or empty to wrap all rooms",
      },
      opts: {
        type: 'object',
        properties: {
          paddingFt: { type: 'number', exclusiveMinimum: 0.05, maximum: 20, 'x-unit': 'ft', description: 'feet (0.75)' },
          sections: { type: 'integer', minimum: 3, maximum: 15, description: 'cross-section stations along Y for loft style, 3 to 15 (default 7)' },
          style: { enum: ['loft', 'shrinkwrap'], description: "'loft' (default, editable) or 'shrinkwrap' (tight hull hugging the rooms)" },
          flatColor: { type: 'boolean', description: 'flat color, no slot (default true); false: hull material' },
          name: { type: 'string', description: 'display name for the new Hull part' },
        },
        additionalProperties: false,
        description: 'optional paddingFt, sections, flatColor and name',
      },
    },
  },
  setPrimitive: {
    summary: 'Rebuilds an Added primitive in place, with its frame, cuts and steps.',
    params: {
      part: { type: 'integer', minimum: 0, maximum: 65535, description: 'part id of a Body with a primitive recipe' },
      primitive: {
        type: 'object',
        properties: {
          kind: { enum: ['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus'] },
          sizeFt: { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 },
          radiusFt: { type: 'number', exclusiveMinimum: 0 },
          heightFt: { type: 'number', exclusiveMinimum: 0 },
          ringRadiusFt: { type: 'number', exclusiveMinimum: 0 },
          tubeRadiusFt: { type: 'number', exclusiveMinimum: 0 },
          sides: { anyOf: [{ type: 'integer', minimum: 3, maximum: 64 }, { type: 'null' }] },
          axis: { enum: ['x', 'y', 'z'] },
          slope: { enum: ['x+', 'x-', 'y+', 'y-'] },
        },
        required: ['kind'],
        additionalProperties: false,
        description: 'parametric primitive recipe',
      },
    },
  },
  convertToForm: {
    summary: 'Makes a primitive (not torus) or one-loop Mesh or Body an editable Form.',
    params: {
      part: { type: 'integer', minimum: 0, maximum: 65535, description: 'part id to convert' },
      opts: {
        type: 'object',
        properties: {
          axis: { enum: ['x', 'y', 'z'], description: "local axis the sections stack along ('z' by default)" },
          sections: { type: 'integer', minimum: 2, maximum: 15, description: 'sections (3; sphere and capsule 5)' },
          corners: { type: 'integer', minimum: 4, maximum: 32, description: 'optional corner count override' },
          smooth: { type: 'boolean', description: 'smooth curve interpolation between sections' },
        },
        additionalProperties: false,
        description: 'optional conversion settings',
      },
    },
  },
  ...INTERIOR_DOCS,
  ...HAND_DOCS,
  ...SMOOTHING_DOCS,
  ...DETAIL_DOCS,
  ...GROUP_DOCS,
  ...FORM_DOCS,
  ...BODY_DOCS,
  ...GEAR_DOCS,
  ...TURRET_DOCS,
  ...SHEET_DOCS,
  changePartType: {
    summary: 'Change a part to a different spacecraft-legal part type in place (or add a front quad for multi-face sources when quadMode is addFront).',
    params: {
      part: { type: 'integer', description: 'id of the part to convert' },
      targetType: { anyOf: [{ type: 'integer' }, { type: 'string' }], description: 'target part type number or name' },
      opts: {
        type: 'object',
        properties: {
          quadMode: { type: 'string', enum: ['fit', 'addFront'] },
          state: { type: 'integer' },
        },
        additionalProperties: false,
        description: 'optional conversion options',
      },
    },
  },
  extractFaceToPart: {
    summary: 'Extract selected faces of a part into a new part of targetType (or convert in place when extracting all faces).',
    params: {
      part: { type: 'integer', description: 'id of the source part' },
      faces: { type: 'array', items: { type: 'integer' }, description: 'face indices to extract' },
      targetType: { anyOf: [{ type: 'integer' }, { type: 'string' }], description: 'target part type number or name' },
      opts: {
        type: 'object',
        properties: {
          state: { type: 'integer' },
        },
        additionalProperties: false,
        description: 'optional extraction options',
      },
    },
  },
  setPartGroup: {
    summary: 'Sets or clears the game group name on a part (empty text or null clears it).',
    params: {
      id: { type: 'integer', description: 'id of the part' },
      group: { anyOf: [{ type: 'string' }, { type: 'null' }], description: 'group name (empty text or null clears it)' },
    },
  },
});

/** Each edit's arguments in order, as plain data: what a host needs to describe the edit to a caller. */
export const EDIT_SIGNATURES: Readonly<Record<EditOp, readonly EditParam[]>> = freeze({
  addPart: [{ name: 'part', kind: 'part', optional: false }],
  deletePart: [{ name: 'id', kind: 'id', optional: false }],
  duplicatePart: [{ name: 'id', kind: 'id', optional: false }, { name: 'matrix', kind: 'matrix', optional: true }],
  duplicateLinked: [{ name: 'id', kind: 'id', optional: false }, { name: 'matrix', kind: 'matrix', optional: true }],
  transformParts: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'matrix', kind: 'matrix', optional: false }],
  transformDesign: [{ name: 'matrix', kind: 'matrix', optional: false }],
  moveTurretPiece: [{ name: 'id', kind: 'id', optional: false }, { name: 'piece', kind: 'any', optional: false }, { name: 'matrix', kind: 'matrix', optional: false }],
  setPartSettings: [{ name: 'id', kind: 'id', optional: false }, { name: 'values', kind: 'object', optional: false }],
  setPartState: [{ name: 'id', kind: 'id', optional: false }, { name: 'state', kind: 'whole', optional: false }],
  setPartFlags: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'flags', kind: 'object', optional: false }],
  setPathEnds: [{ name: 'id', kind: 'id', optional: false }, { name: 'ends', kind: 'any', optional: false }],
  setOperatorPlace: [{ name: 'id', kind: 'id', optional: false }, { name: 'place', kind: 'object', optional: false }],
  setFaceAttributes: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'faces', kind: 'faceIndices', optional: false },
    { name: 'patch', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  replaceGeometry: [{ name: 'id', kind: 'id', optional: false }, { name: 'faces', kind: 'faces', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  smoothParts: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  flattenParts: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  projectPartUV: [
    { name: 'ids', kind: 'ids', optional: false },
    { name: 'mode', kind: 'text', optional: false },
    { name: 'grid', kind: 'matrix', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  importMesh: [{ name: 'data', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  setDesignProperties: [{ name: 'patch', kind: 'object', optional: false }],
  setPaletteSlot: [{ name: 'index', kind: 'whole', optional: false }, { name: 'slot', kind: 'object', optional: false }],
  addTexture: [{ name: 'source', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  renameTexture: [{ name: 'id', kind: 'text', optional: false }, { name: 'name', kind: 'text', optional: false }],
  setTextureKind: [{ name: 'id', kind: 'text', optional: false }, { name: 'repeats', kind: 'any', optional: false }],
  applyTexture: [
    { name: 'faces', kind: 'any', optional: false },
    { name: 'texture', kind: 'any', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  packPalette: [{ name: 'opts', kind: 'object', optional: true }],
  clearSlots: [{ name: 'offers', kind: 'any', optional: false }],
  moveSlot: [{ name: 'from', kind: 'whole', optional: false }, { name: 'to', kind: 'whole', optional: false }],
  mergeSlots: [
    { name: 'from', kind: 'whole', optional: false },
    { name: 'into', kind: 'whole', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  freeSlot: [{ name: 'slot', kind: 'whole', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  pinSlot: [{ name: 'slot', kind: 'whole', optional: false }, { name: 'on', kind: 'any', optional: false }],
  replaceTextureImage: [{ name: 'target', kind: 'any', optional: false }, { name: 'png', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  startStack: [{ name: 'texture', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addLayer: [{ name: 'texture', kind: 'text', optional: false }, { name: 'layer', kind: 'object', optional: false }],
  setLayer: [
    { name: 'texture', kind: 'text', optional: false },
    { name: 'layer', kind: 'text', optional: false },
    { name: 'patch', kind: 'object', optional: false },
  ],
  removeLayer: [{ name: 'texture', kind: 'text', optional: false }, { name: 'layer', kind: 'text', optional: false }],
  moveLayer: [
    { name: 'texture', kind: 'text', optional: false },
    { name: 'layer', kind: 'text', optional: false },
    { name: 'to', kind: 'whole', optional: false },
  ],
  resizeStack: [{ name: 'texture', kind: 'text', optional: false }, { name: 'size', kind: 'any', optional: false }],
  setLayerImage: [
    { name: 'texture', kind: 'text', optional: false },
    { name: 'layer', kind: 'text', optional: false },
    { name: 'png', kind: 'any', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  commitTexture: [{ name: 'texture', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  commitTextures: [],
  unwrap: [{ name: 'faces', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  markSeams: [{ name: 'target', kind: 'any', optional: false }, { name: 'on', kind: 'any', optional: false }],
  seamsFromAngle: [{ name: 'faces', kind: 'any', optional: false }, { name: 'deg', kind: 'number', optional: true }],
  clearPendingSeams: [{ name: 'faces', kind: 'any', optional: false }],
  pinUVs: [
    { name: 'target', kind: 'any', optional: false },
    { name: 'on', kind: 'any', optional: false },
    { name: 'layer', kind: 'text', optional: true },
    { name: 'opts', kind: 'object', optional: true },
  ],
  packIslands: [{ name: 'target', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  stitchUVs: [{ name: 'target', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  weldUVs: [{ name: 'target', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  flipUVs: [{ name: 'target', kind: 'any', optional: false }, { name: 'axis', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  alignUVs: [{ name: 'target', kind: 'any', optional: false }, { name: 'axis', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  snapUVsToTexel: [{ name: 'target', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  projectUV: [
    { name: 'faces', kind: 'any', optional: false },
    { name: 'projection', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  stripUV: [
    { name: 'faces', kind: 'any', optional: false },
    { name: 'strip', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  setDetail: [{ name: 'faces', kind: 'any', optional: false }, { name: 'weight', kind: 'text', optional: false }],
  setOverlay: [{ name: 'part', kind: 'id', optional: false }, { name: 'mode', kind: 'text', optional: false }],
  setOwnTexels: [{ name: 'faces', kind: 'any', optional: false }, { name: 'own', kind: 'any', optional: false }],
  atlasTextures: [{ name: 'target', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  makeDoorFromPart: [{ name: 'id', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  makeWindowFromPart: [{ name: 'part', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setCanopyWindow: [{ name: 'part', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  wrapHull: [{ name: 'rooms', kind: 'any', optional: true }, { name: 'opts', kind: 'object', optional: true }],
  setPrimitive: [{ name: 'part', kind: 'id', optional: false }, { name: 'primitive', kind: 'object', optional: false }],
  convertToForm: [{ name: 'part', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  makeDoor: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addDoor: [{ name: 'faces', kind: 'faces', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addLandingGear: [{ name: 'faces', kind: 'faces', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addPartOfType: [
    { name: 'type', kind: 'typeName', optional: false },
    { name: 'geom', kind: 'object', optional: false },
    { name: 'settings', kind: 'object', optional: true },
    { name: 'opts', kind: 'object', optional: true },
  ],
  addScreenPlate: [{ name: 'screen', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  addRoom: [{ name: 'spec', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addBarrierBox: [{ name: 'min', kind: 'any', optional: false }, { name: 'max', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  generateRoomVoid: [{ name: 'roomId', kind: 'id', optional: false }],
  editRoom: [{ name: 'roomId', kind: 'id', optional: false }, { name: 'spec', kind: 'object', optional: false }],
  deleteRoom: [{ name: 'roomId', kind: 'id', optional: false }],
  addLift: [{ name: 'spec', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setLiftStops: [{ name: 'liftId', kind: 'id', optional: false }, { name: 'stops', kind: 'any', optional: false }],
  addDoorBetween: [
    { name: 'roomA', kind: 'id', optional: false },
    { name: 'roomB', kind: 'id', optional: false },
    { name: 'at', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  addBoardingRamp: [{ name: 'hatch', kind: 'id', optional: false }, { name: 'spec', kind: 'object', optional: false }],
  addRampPath: [{ name: 'hatch', kind: 'id', optional: false }, { name: 'spec', kind: 'object', optional: false }],
  addWindow: [
    { name: 'where', kind: 'object', optional: false },
    { name: 'at', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  addWindscreen: [
    { name: 'where', kind: 'object', optional: false },
    { name: 'at', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  generateWalkPaths: [{ name: 'opts', kind: 'object', optional: true }],
  repair: [{ name: 'repairId', kind: 'text', optional: false }, { name: 'problem', kind: 'object', optional: false }],
  placeKit: [{ name: 'library', kind: 'any', optional: false }, { name: 'placements', kind: 'any', optional: false }, { name: 'game', kind: 'text', optional: true }],
  placeProps: [
    { name: 'lib', kind: 'any', optional: false },
    { name: 'placements', kind: 'any', optional: false },
    { name: 'linked', kind: 'any', optional: true },
  ],
  revertPropOverrides: [{ name: 'target', kind: 'object', optional: false }],
  updateProps: [{ name: 'libs', kind: 'any', optional: false }, { name: 'only', kind: 'any', optional: true }],
  duplicatePlacedProps: [{ name: 'placed', kind: 'any', optional: false }, { name: 'matrix', kind: 'matrix', optional: false }],
  pasteParts: [{ name: 'clip', kind: 'any', optional: false }, { name: 'matrix', kind: 'matrix', optional: false }, { name: 'game', kind: 'text', optional: true }, { name: 'sheets', kind: 'text', optional: true }],
  scaleShip: [{ name: 's', kind: 'number', optional: false }],
  setVolumes: [{ name: 'set', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  fitVolumes: [],
  setModule: [{ name: 'slot', kind: 'text', optional: false }, { name: 'cid', kind: 'whole', optional: false }],
  setStationPads: [{ name: 'part', kind: 'id', optional: false }, { name: 'pads', kind: 'any', optional: false }],
  setFiringPoint: [{ name: 'station', kind: 'id', optional: false }, { name: 'to', kind: 'any', optional: false }],
  setPartModule: [{ name: 'id', kind: 'id', optional: false }, { name: 'cid', kind: 'whole', optional: false }],
  autoUV: [{ name: 'faces', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  transformUV: [{ name: 'faces', kind: 'any', optional: false }, { name: 't', kind: 'object', optional: false }],
  splitLengthwise: [{ name: 'faces', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setUVs: [{ name: 'face', kind: 'object', optional: false }, { name: 'uvs', kind: 'any', optional: false }],
  atlasUV: [{ name: 'faces', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  setEffectUV: [{ name: 'faces', kind: 'any', optional: false }, { name: 'mode', kind: 'text', optional: false }],
  applyLook: [{ name: 'faces', kind: 'any', optional: false }, { name: 'look', kind: 'text', optional: false }],
  setFinish: [{ name: 'faces', kind: 'any', optional: false }, { name: 'patch', kind: 'object', optional: false }],
  setCornerGlow: [{ name: 'faces', kind: 'any', optional: false }, { name: 'glow', kind: 'any', optional: false }, { name: 'at', kind: 'any', optional: true }],
  setEffectIntensity: [{ name: 'faces', kind: 'any', optional: false }, { name: 'value', kind: 'any', optional: false }, { name: 'at', kind: 'any', optional: true }],
  tieToSystem: [{ name: 'faces', kind: 'any', optional: false }, { name: 'system', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addSectionLoft: [{ name: 'spec', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addForm: [{ name: 'shape', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setForm: [{ name: 'part', kind: 'id', optional: false }, { name: 'shape', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  redraw: [{ name: 'part', kind: 'id', optional: false }],
  setStandsOn: [{ name: 'part', kind: 'id', optional: false }, { name: 'on', kind: 'any', optional: true }],
  setBothSides: [{ name: 'part', kind: 'id', optional: false }, { name: 'on', kind: 'any', optional: false }],
  addBody: [{ name: 'shape', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setPoints: [{ name: 'part', kind: 'id', optional: false }, { name: 'points', kind: 'object', optional: false }, { name: 'to', kind: 'object', optional: false }],
  setLines: [{ name: 'part', kind: 'id', optional: false }, { name: 'lines', kind: 'object', optional: false }, { name: 'to', kind: 'object', optional: false }],
  setAreas: [{ name: 'part', kind: 'id', optional: false }, { name: 'areas', kind: 'object', optional: false }, { name: 'to', kind: 'object', optional: false }],
  setBody: [{ name: 'part', kind: 'id', optional: false }, { name: 'to', kind: 'object', optional: false }],
  setCutter: [{ name: 'part', kind: 'id', optional: false }, { name: 'step', kind: 'whole', optional: false }, { name: 'shape', kind: 'any', optional: true }],
  slicePart: [{ name: 'id', kind: 'id', optional: false }, { name: 'plane', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  cutPart: [{ name: 'id', kind: 'id', optional: false }, { name: 'cutter', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  addPlates: [{ name: 'host', kind: 'id', optional: false }, { name: 'plates', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  loopCut: [{ name: 'id', kind: 'id', optional: false }, { name: 'edge', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  pushPull: [{ name: 'id', kind: 'id', optional: false }, { name: 'region', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  inset: [{ name: 'id', kind: 'id', optional: false }, { name: 'region', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  subdivideParts: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  bevelEdges: [{ name: 'id', kind: 'id', optional: false }, { name: 'edges', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  filletParts: [{ name: 'a', kind: 'id', optional: false }, { name: 'b', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  symmetrizePart: [{ name: 'id', kind: 'id', optional: false }, { name: 'sym', kind: 'object', optional: false }],
  arrayPart: [{ name: 'id', kind: 'id', optional: false }, { name: 'spec', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  bridge: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'endA', kind: 'object', optional: false },
    { name: 'endB', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  deformPart: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'deform', kind: 'object', optional: false },
    { name: 'range', kind: 'object', optional: false },
  ],
  decimateParts: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  shellPart: [{ name: 'id', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  moveElements: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'matrix', kind: 'matrix', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  mergePoints: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: false },
  ],
  mergeByDistance: [{ name: 'id', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: false }],
  dissolve: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  deleteElements: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  extrudeEdges: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: false },
  ],
  joinFaces: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  joinFlatFaces: [
    { name: 'ids', kind: 'ids', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  slideElements: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: false },
  ],
  knifeCut: [{ name: 'id', kind: 'id', optional: false }, { name: 'cut', kind: 'object', optional: false }],
  conformToSurface: [
    { name: 'part', kind: 'id', optional: false },
    { name: 'target', kind: 'id', optional: false },
    { name: 'opts', kind: 'object', optional: true },
  ],
  joinParts: [{ name: 'into', kind: 'id', optional: false }, { name: 'ids', kind: 'ids', optional: false }],
  separateParts: [{ name: 'id', kind: 'id', optional: false }, { name: 'how', kind: 'object', optional: false }],
  withSymmetry: [{ name: 'links', kind: 'any', optional: false }, { name: 'edits', kind: 'any', optional: false }],
  withLinked: [{ name: 'groups', kind: 'any', optional: false }, { name: 'edits', kind: 'any', optional: false }],
  makeRoom: [{ name: 'shape', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  reshapeRoom: [{ name: 'room', kind: 'any', optional: false }, { name: 'shape', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setRoom: [{ name: 'room', kind: 'any', optional: false }, { name: 'patch', kind: 'object', optional: false }],
  removeRoom: [{ name: 'room', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  letDrydockKeep: [{ name: 'owner', kind: 'text', optional: false }, { name: 'job', kind: 'text', optional: false }, { name: 'key', kind: 'text', optional: false }],
  setRoomEdge: [{ name: 'room', kind: 'any', optional: false }, { name: 'edge', kind: 'text', optional: false }, { name: 'open', kind: 'any', optional: false }],
  setPlayers: [{ name: 'players', kind: 'object', optional: false }],
  refitWalked: [{ name: 'room', kind: 'any', optional: false }],
  fitRoomToWalked: [{ name: 'room', kind: 'any', optional: false }],
  regenerateInnerWalls: [{ name: 'room', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  detachRoomPart: [{ name: 'room', kind: 'any', optional: false }, { name: 'part', kind: 'id', optional: false }],
  setPartRoom: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'room', kind: 'any', optional: true }],
  syncRoomGroups: [{ name: 'room', kind: 'any', optional: false }],
  moveRooms: [{ name: 'rooms', kind: 'any', optional: false }, { name: 'matrix', kind: 'any', optional: false }],
  resizeRoom: [{ name: 'room', kind: 'any', optional: false }, { name: 'side', kind: 'text', optional: false }, { name: 'byFt', kind: 'number', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  moveWalls: [{ name: 'moves', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  scaleRoom: [{ name: 'room', kind: 'any', optional: false }, { name: 'by', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  splitRoom: [{ name: 'room', kind: 'any', optional: false }, { name: 'cut', kind: 'any', optional: false }],
  mergeRooms: [{ name: 'rooms', kind: 'any', optional: false }, { name: 'name', kind: 'text', optional: true }],
  pairRooms: [{ name: 'a', kind: 'any', optional: false }, { name: 'b', kind: 'any', optional: false }],
  unpairRooms: [{ name: 'room', kind: 'any', optional: false }],
  keepInside: [{ name: 'inner', kind: 'any', optional: false }, { name: 'outer', kind: 'any', optional: true }],
  adoptRoom: [{ name: 'parts', kind: 'ids', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addCorridor: [{ name: 'spec', kind: 'object', optional: false }],
  editCorridor: [{ name: 'room', kind: 'any', optional: false }, { name: 'run', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  findAnotherWay: [{ name: 'link', kind: 'text', optional: false }],
  layBarrierFloor: [{ name: 'lower', kind: 'any', optional: false }, { name: 'upper', kind: 'any', optional: false }],
  addRoomLink: [{ name: 'spec', kind: 'object', optional: false }],
  setRoomLink: [{ name: 'link', kind: 'text', optional: false }, { name: 'patch', kind: 'object', optional: false }],
  removeRoomLink: [{ name: 'link', kind: 'text', optional: false }],
  closeGap: [{ name: 'link', kind: 'text', optional: false }],
  addLiftLink: [{ name: 'spec', kind: 'object', optional: false }],
  setLiftLink: [{ name: 'link', kind: 'text', optional: false }, { name: 'patch', kind: 'object', optional: false }],
  addSteps: [{ name: 'spec', kind: 'object', optional: false }],
  markEntrance: [{ name: 'room', kind: 'any', optional: true }, { name: 'at', kind: 'any', optional: false }, { name: 'size', kind: 'any', optional: false }],
  unmarkEntrance: [{ name: 'link', kind: 'text', optional: false }],
  addEntrance: [{ name: 'spec', kind: 'object', optional: false }, { name: 'down', kind: 'object', optional: false }],
  addUse: [{ name: 'room', kind: 'any', optional: false }, { name: 'spec', kind: 'object', optional: false }],
  attachUse: [{ name: 'part', kind: 'id', optional: false }, { name: 'to', kind: 'any', optional: true }],
  berthHere: [{ name: 'station', kind: 'id', optional: false }],
  setSolid: [{ name: 'parts', kind: 'ids', optional: false }, { name: 'how', kind: 'text', optional: false }],
  keepAboard: [{ name: 'room', kind: 'any', optional: false }],
  layCrewPaths: [{ name: 'opts', kind: 'object', optional: true }],
  keepCrewPaths: [{ name: 'on', kind: 'any', optional: false }],
  shadeFaces: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: false },
  ],
  markEdges: [
    { name: 'id', kind: 'id', optional: false },
    { name: 'elements', kind: 'object', optional: false },
    { name: 'opts', kind: 'object', optional: false },
  ],
  pullRoom: [{ name: 'grab', kind: 'object', optional: false }, { name: 'to', kind: 'object', optional: false }],
  roomToBody: [{ name: 'room', kind: 'any', optional: false }],
  duplicateRooms: [{ name: 'rooms', kind: 'any', optional: false }, { name: 'matrix', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  arrayRooms: [{ name: 'rooms', kind: 'any', optional: false }, { name: 'spec', kind: 'object', optional: false }],
  unlinkRooms: [{ name: 'rooms', kind: 'any', optional: false }],
  groupRooms: [{ name: 'rooms', kind: 'any', optional: false }, { name: 'name', kind: 'text', optional: false }],
  groupParts: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'name', kind: 'text', optional: false }],
  setGroup: [{ name: 'group', kind: 'text', optional: false }, { name: 'patch', kind: 'object', optional: false }],
  ungroup: [{ name: 'group', kind: 'text', optional: false }],
  setTrimSheet: [{ name: 'texture', kind: 'any', optional: false }, { name: 'o', kind: 'object', optional: false }],
  mapToStrip: [{ name: 'faces', kind: 'any', optional: false }, { name: 'texture', kind: 'text', optional: false }, { name: 'strip', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  snapToStrip: [{ name: 'target', kind: 'any', optional: false }, { name: 'texture', kind: 'text', optional: false }, { name: 'strip', kind: 'text', optional: false }],
  setTrimBands: [{ name: 'texture', kind: 'text', optional: false }, { name: 'bands', kind: 'any', optional: false }],
  refitStrip: [{ name: 'texture', kind: 'text', optional: false }, { name: 'strip', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  mapToBest: [{ name: 'faces', kind: 'any', optional: false }, { name: 'texture', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  mirrorTwin: [{ name: 'part', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addScreen: [{ name: 'sheet', kind: 'any', optional: false }, { name: 'o', kind: 'object', optional: false }],
  setScreenStyle: [{ name: 'name', kind: 'text', optional: false }, { name: 'style', kind: 'any', optional: false }],
  setDesignColors: [{ name: 'set', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addMark: [{ name: 'mark', kind: 'object', optional: false }],
  setMark: [{ name: 'part', kind: 'id', optional: false }, { name: 'patch', kind: 'object', optional: false }],
  placeDecal: [{ name: 'texture', kind: 'text', optional: false }, { name: 'where', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  copyToDecal: [{ name: 'parts', kind: 'ids', optional: false }, { name: 'outline', kind: 'any', optional: false }],
  makeLens: [{ name: 'parts', kind: 'ids', optional: false }, { name: 'kind', kind: 'text', optional: false }, { name: 'color', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  addPanelLines: [{ name: 'lines', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  editPanelLines: [{ name: 'part', kind: 'id', optional: false }, { name: 'patch', kind: 'object', optional: false }],
  changePartType: [{ name: 'part', kind: 'id', optional: false }, { name: 'targetType', kind: 'typeName', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  extractFaceToPart: [{ name: 'part', kind: 'id', optional: false }, { name: 'faces', kind: 'faceIndices', optional: false }, { name: 'targetType', kind: 'typeName', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setPartGroup: [{ name: 'id', kind: 'id', optional: false }, { name: 'group', kind: 'any', optional: false }],
  makeGear: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'spec', kind: 'object', optional: true }],
  setGearMotion: [{ name: 'id', kind: 'id', optional: false }, { name: 'spec', kind: 'object', optional: false }],
  takeOutGear: [{ name: 'id', kind: 'id', optional: false }, { name: 'what', kind: 'any', optional: false }],
  putBackGear: [{ name: 'id', kind: 'id', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setGearStep: [{ name: 'id', kind: 'id', optional: false }, { name: 'state', kind: 'whole', optional: false }, { name: 'how', kind: 'text', optional: false }],
  mirrorGear: [{ name: 'id', kind: 'id', optional: false }, { name: 'plane', kind: 'object', optional: true }],
  makeTurret: [{ name: 'base', kind: 'ids', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setTurretPoints: [{ name: 'id', kind: 'id', optional: false }, { name: 'points', kind: 'object', optional: false }],
  setTurretGunner: [{ name: 'id', kind: 'id', optional: false }, { name: 'gunner', kind: 'object', optional: false }],
  takeOutTurretPiece: [{ name: 'id', kind: 'id', optional: false }, { name: 'piece', kind: 'text', optional: false }],
  useAsTurretPiece: [{ name: 'id', kind: 'id', optional: false }, { name: 'piece', kind: 'text', optional: false }, { name: 'ids', kind: 'ids', optional: false }],
  clearTurretFrames: [{ name: 'id', kind: 'id', optional: false }],
  placeOn: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'on', kind: 'object', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  arrayContents: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'spec', kind: 'object', optional: false }],
  mirrorContents: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'plane', kind: 'object', optional: false }],
  alignContents: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'axis', kind: 'text', optional: false }, { name: 'to', kind: 'text', optional: false }, { name: 'ref', kind: 'any', optional: true }, { name: 'frame', kind: 'any', optional: true }],
  spaceContents: [{ name: 'ids', kind: 'ids', optional: false }, { name: 'axis', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  saveRoom: [{ name: 'rooms', kind: 'any', optional: false }, { name: 'name', kind: 'text', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  placeRoom: [{ name: 'lib', kind: 'any', optional: false }, { name: 'prop', kind: 'text', optional: false }, { name: 'at', kind: 'matrix', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  setPropFoot: [{ name: 'prop', kind: 'text', optional: false }, { name: 'foot', kind: 'any', optional: false }],
  bakeRoomLight: [{ name: 'on', kind: 'any', optional: false }, { name: 'opts', kind: 'object', optional: true }],
  clearBakedLight: [{ name: 'on', kind: 'any', optional: false }],
  applyDimFixes: [{ name: 'room', kind: 'any', optional: false }, { name: 'keys', kind: 'any', optional: false }],
  removeDimFix: [{ name: 'room', kind: 'any', optional: false }, { name: 'key', kind: 'text', optional: false }],
});

/**
 * The game's texture library, by id (0 to 128; 122 up, clientOnly, have their images bundled with the core): each texture's TEX_LIBRARY name, shown name, image file, typical role
 * (informational), whether it tiles and whether it may be turned a quarter turn. Frozen.
 */
export const TEXTURE_LIBRARY: readonly LibraryTexture[] = freeze([
  {
    id: 0,
    name: 'ConstructionZone',
    label: 'Construction Zone',
    file: 'ConstructionZone.png',
    size: [256, 256],
    role: 'sign sheet: a MEN WORKING sign, a DANGER sign and two hazard stripes on a clear background (70% clear)',
    tiles: false,
    rotatable: false,
  },
  {
    id: 1,
    name: 'ConcreteHeavy',
    label: 'Concrete Heavy',
    file: 'ConcreteHeavy.png',
    size: [256, 256],
    role: 'ground or wall: rough concrete',
    tiles: true,
    rotatable: true,
  },
  { id: 2, name: 'Tarmac', label: 'Tarmac', file: 'Tarmac.png', size: [256, 256], role: 'ground: tarmac, landing pads', tiles: true, rotatable: true },
  {
    id: 3,
    name: 'DirtSmooth',
    label: 'Dirt Smooth',
    file: 'DirtSmooth.png',
    size: [256, 256],
    role: 'ground: smooth dirt',
    tiles: true,
    rotatable: true,
  },
  {
    id: 4,
    name: 'CobblestoneLight',
    label: 'Cobblestone Light',
    file: 'CobblestoneLight.png',
    size: [256, 256],
    role: 'ground: light cobblestones',
    tiles: true,
    rotatable: true,
  },
  {
    id: 5,
    name: 'DirtCrackedSmooth',
    label: 'Dirt Cracked Smooth',
    file: 'DirtCrackedSmooth.png',
    size: [256, 256],
    role: 'ground: cracked dirt',
    tiles: true,
    rotatable: true,
  },
  { id: 6, name: 'RockTan', label: 'Rock Tan', file: 'RockTan.png', size: [256, 256], role: 'ground or wall: tan rock', tiles: true, rotatable: true },
  { id: 7, name: 'SnowModerate', label: 'Snow', file: 'SnowModerate.png', size: [256, 256], role: 'ground: snow', tiles: true, rotatable: true },
  { id: 8, name: 'IceModerate', label: 'Ice Moderate', file: 'IceModerate.png', size: [256, 256], role: 'ground: ice', tiles: true, rotatable: true },
  {
    id: 9,
    name: 'ConcreteDarkModerate',
    label: 'Concrete Dark Moderate',
    file: 'ConcreteDarkModerate.png',
    size: [256, 256],
    role: 'ground or wall: dark concrete (the AEC samples paint it on Decal parts)',
    tiles: true,
    rotatable: true,
  },
  {
    id: 10,
    name: 'DirtCoarse',
    label: 'Dirt Coarse',
    file: 'DirtCoarse.png',
    size: [256, 256],
    role: 'ground: coarse dirt',
    tiles: true,
    rotatable: true,
  },
  { id: 11, name: 'DirtGray', label: 'Dirt Gray', file: 'DirtGray.png', size: [256, 256], role: 'ground: gray dirt', tiles: true, rotatable: true },
  { id: 12, name: 'DirtHeavy', label: 'Dirt Heavy', file: 'DirtHeavy.png', size: [256, 256], role: 'ground: heavy dirt', tiles: true, rotatable: true },
  {
    id: 13,
    name: 'DirtModerate',
    label: 'Dirt Moderate',
    file: 'DirtModerate.png',
    size: [256, 256],
    role: 'ground: dirt',
    tiles: true,
    rotatable: true,
  },
  { id: 14, name: 'Pebbles', label: 'Pebbles', file: 'Pebbles.png', size: [256, 256], role: 'ground: pebbles', tiles: true, rotatable: true },
  {
    id: 15,
    name: 'RockBrown',
    label: 'Rock Brown',
    file: 'RockBrown.png',
    size: [256, 256],
    role: 'ground or wall: brown rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 16,
    name: 'RockBrownModerate',
    label: 'Rock Brown Moderate',
    file: 'RockBrownModerate.png',
    size: [256, 256],
    role: 'ground or wall: brown rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 17,
    name: 'RockGrayCoarse',
    label: 'Rock Gray Coarse',
    file: 'RockGrayCoarse.png',
    size: [256, 256],
    role: 'ground or wall: coarse gray rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 18,
    name: 'RockGrayHeavy',
    label: 'Rock Gray Heavy',
    file: 'RockGrayHeavy.png',
    size: [256, 256],
    role: 'ground or wall: gray rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 19,
    name: 'RockGrayModerate',
    label: 'Rock Gray Moderate',
    file: 'RockGrayModerate.png',
    size: [256, 256],
    role: 'ground or wall: gray rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 20,
    name: 'RockGraySmooth',
    label: 'Rock Gray Smooth',
    file: 'RockGraySmooth.png',
    size: [256, 256],
    role: 'ground or wall: smooth gray rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 21,
    name: 'RockRedHeavy',
    label: 'Rock Red Heavy',
    file: 'RockRedHeavy.png',
    size: [256, 256],
    role: 'ground or wall: red rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 22,
    name: 'RockRedModerate',
    label: 'Rock Red Moderate',
    file: 'RockRedModerate.png',
    size: [256, 256],
    role: 'ground or wall: red rock',
    tiles: true,
    rotatable: true,
  },
  {
    id: 23,
    name: 'RockRedSmooth',
    label: 'Rock Red Smooth',
    file: 'RockRedSmooth.png',
    size: [256, 256],
    role: 'ground or wall: smooth red rock',
    tiles: true,
    rotatable: true,
  },
  { id: 24, name: 'SandSmooth', label: 'Sand', file: 'SandSmooth.png', size: [256, 256], role: 'ground: sand', tiles: true, rotatable: true },
  {
    id: 25,
    name: 'Magma',
    label: 'Lava',
    file: 'Magma.png',
    size: [256, 256],
    role: 'ground: lava (every texel partly transparent)',
    tiles: true,
    rotatable: true,
  },
  { id: 26, name: 'SeaWater', label: 'Sea Water', file: 'SeaWater.png', size: [256, 256], role: 'water surface', tiles: true, rotatable: true },
  {
    id: 27,
    name: 'SupercooledLiquid',
    label: 'Supercooled Liquid',
    file: 'SupercooledLiquidMedium.png',
    size: [256, 256],
    role: 'liquid surface',
    tiles: true,
    rotatable: true,
  },
  {
    id: 28,
    name: 'AlabasterTile1',
    label: 'Tile White Diagonal',
    file: 'AlabasterTile1.png',
    size: [256, 256],
    role: 'floor or wall: white tiles laid on the diagonal',
    tiles: true,
    rotatable: true,
  },
  {
    id: 29,
    name: 'AlabasterTile2',
    label: 'Tile White Square',
    file: 'AlabasterTile2.png',
    size: [256, 256],
    role: 'floor or wall: white square tiles',
    tiles: true,
    rotatable: true,
  },
  {
    id: 30,
    name: 'BlackRoundDots',
    label: 'Black Round Dots',
    file: 'BlackRoundDots.png',
    size: [256, 256],
    role: 'floor: black studded (round dots) flooring',
    tiles: true,
    rotatable: true,
  },
  {
    id: 31,
    name: 'BlackRoundDotsBig',
    label: 'Black Round Dots Big',
    file: 'BlackRoundDotsBig.png',
    size: [256, 256],
    role: 'floor: black studded flooring, large dots',
    tiles: true,
    rotatable: true,
  },
  {
    id: 32,
    name: 'BlackTechnoGothicTile',
    label: 'Black Techno Gothic Tile',
    file: 'BlackTechnoGothicTile.png',
    size: [256, 256],
    role: 'floor or wall: black techno-gothic tile',
    tiles: true,
    rotatable: false,
  },
  {
    id: 33,
    name: 'BlueWhiteWallPanel',
    label: 'Wall Blue White',
    file: 'BlueWhiteWallPanel.png',
    size: [256, 256],
    role: 'interior wall: blue wall over white wainscot paneling; repeats across, floor to wall top within one tile',
    tiles: true,
    rotatable: false,
  },
  {
    id: 34,
    name: 'BrickLight',
    label: 'Brick Light',
    file: 'BrickLight.png',
    size: [256, 256],
    role: 'wall: light brick',
    tiles: true,
    rotatable: false,
  },
  { id: 35, name: 'BrickWall', label: 'Brick Wall', file: 'BrickWall.png', size: [256, 256], role: 'wall: brick', tiles: true, rotatable: false },
  {
    id: 36,
    name: 'BronzeMetal',
    label: 'Gold',
    file: 'BronzeMetal.png',
    size: [256, 256],
    role: 'metal: gold color (shown as Gold)',
    tiles: true,
    rotatable: true,
  },
  {
    id: 37,
    name: 'CeilingMetal',
    label: 'Ceiling Metal',
    file: 'CeilingMetal.png',
    size: [256, 256],
    role: 'ceiling: metal',
    tiles: true,
    rotatable: false,
  },
  { id: 38, name: 'Concrete', label: 'Concrete', file: 'Concrete.png', size: [256, 256], role: 'ground or wall: concrete', tiles: true, rotatable: true },
  {
    id: 39,
    name: 'ConcretePrestressed',
    label: 'Wall Concrete',
    file: 'ConcretePrestressed.png',
    size: [256, 256],
    role: 'wall: concrete panels (shown as Wall Concrete)',
    tiles: true,
    rotatable: false,
  },
  {
    id: 40,
    name: 'CopperTubes',
    label: 'Copper Tubes',
    file: 'CopperTubes.png',
    size: [256, 256],
    role: 'pipes: copper tubes',
    tiles: true,
    rotatable: false,
  },
  {
    id: 41,
    name: 'DirtCrackedModerate',
    label: 'Dirt Cracked Moderate',
    file: 'DirtCrackedModerate.png',
    size: [256, 256],
    role: 'ground: cracked dirt',
    tiles: true,
    rotatable: true,
  },
  { id: 42, name: 'DirtRocky', label: 'Dirt Rocky', file: 'DirtRocky.png', size: [256, 256], role: 'ground: rocky dirt', tiles: true, rotatable: true },
  {
    id: 43,
    name: 'DryWall',
    label: 'Wall Gypsum',
    file: 'DryWall.png',
    size: [256, 256],
    role: 'interior wall: gypsum board',
    tiles: true,
    rotatable: false,
  },
  {
    id: 44,
    name: 'FloorMetal',
    label: 'Tile Metal',
    file: 'FloorMetal.png',
    size: [256, 256],
    role: 'floor: metal tiles (shown as Tile Metal)',
    tiles: true,
    rotatable: true,
  },
  { id: 45, name: 'Grass', label: 'Grass', file: 'Grass.png', size: [256, 256], role: 'ground: grass', tiles: true, rotatable: true },
  { id: 46, name: 'IceSmooth', label: 'Ice Smooth', file: 'IceSmooth.png', size: [256, 256], role: 'ground: smooth ice', tiles: true, rotatable: true },
  { id: 47, name: 'Logs', label: 'Logs', file: 'Logs.png', size: [256, 256], role: 'wall: logs', tiles: true, rotatable: false },
  {
    id: 48,
    name: 'LogsRough',
    label: 'Logs Rough',
    file: 'LogsRough.png',
    size: [256, 256],
    role: 'wall: rough logs; slot 1 shows it on a wood hull',
    tiles: true,
    rotatable: false,
  },
  {
    id: 49,
    name: 'MarbleGreenGold',
    label: 'Marble Green Gold',
    file: 'MarbleGreenGold.png',
    size: [256, 256],
    role: 'floor or wall: green and gold marble',
    tiles: true,
    rotatable: true,
  },
  { id: 50, name: 'Marble', label: 'Marble', file: 'Marble.png', size: [256, 256], role: 'floor or wall: marble', tiles: true, rotatable: true },
  {
    id: 51,
    name: 'MarbleTileWhiteBlackSquares',
    label: 'Tile White Black',
    file: 'MarbleTileWhiteBlackSquares.png',
    size: [256, 256],
    role: 'floor: white and black tiles',
    tiles: true,
    rotatable: true,
  },
  {
    id: 52,
    name: 'MetalBeaten',
    label: 'Magmium',
    file: 'MetalBeaten.png',
    size: [256, 256],
    role: 'metal: beaten (shown as Magmium)',
    tiles: true,
    rotatable: true,
  },
  {
    id: 53,
    name: 'MetalCeilingGold',
    label: 'Ceiling Gold',
    file: 'MetalCeilingGold.png',
    size: [256, 256],
    role: 'ceiling: gold metal panels',
    tiles: true,
    rotatable: false,
  },
  {
    id: 54,
    name: 'MetalCeilingSilver',
    label: 'Ceiling Silver',
    file: 'MetalCeilingSilver.png',
    size: [256, 256],
    role: 'ceiling: silver metal panels',
    tiles: true,
    rotatable: false,
  },
  {
    id: 55,
    name: 'MetalGreenShiny',
    label: 'Vulcium',
    file: 'MetalGreenShiny.png',
    size: [256, 256],
    role: 'metal: green and shiny (shown as Vulcium)',
    tiles: true,
    rotatable: false,
  },
  {
    id: 56,
    name: 'MetalGrillHoles',
    label: 'Grill Metal Holes',
    file: 'MetalGrillHoles.png',
    size: [256, 256],
    role: 'grille: metal with round holes',
    tiles: true,
    rotatable: true,
  },
  {
    id: 57,
    name: 'MetalPlateBox',
    label: 'Plate Metal Box',
    file: 'MetalPlateBox.png',
    size: [256, 256],
    role: 'hull or deck plating: metal plates, box pattern; slot 1 shows it on a metal hull',
    tiles: true,
    rotatable: true,
  },
  {
    id: 58,
    name: 'MetalPlateSquares',
    label: 'Plate Metal Squares',
    file: 'MetalPlateSquares.png',
    size: [256, 256],
    role: 'hull or deck plating: metal plates, squares',
    tiles: true,
    rotatable: true,
  },
  {
    id: 59,
    name: 'MetalPlateX',
    label: 'Plate Metal X',
    file: 'MetalPlateX.png',
    size: [256, 256],
    role: 'hull or deck plating: metal plates, X bracing',
    tiles: true,
    rotatable: true,
  },
  {
    id: 60,
    name: 'MetalScratchBumps',
    label: 'Metal Scratch Bumps',
    file: 'MetalScratchBumps.png',
    size: [256, 256],
    role: 'metal: scratched and bumped',
    tiles: true,
    rotatable: true,
  },
  {
    id: 61,
    name: 'MetalScratchRust',
    label: 'Metal Scratch Rust',
    file: 'MetalScratchRust.png',
    size: [256, 256],
    role: 'metal: scratched and rusty (Normandy uses it under gray paint for its light-strip accents)',
    tiles: true,
    rotatable: true,
  },
  {
    id: 62,
    name: 'MetalTread',
    label: 'Metal Tread',
    file: 'MetalTread.png',
    size: [256, 256],
    role: 'floor: metal tread plate',
    tiles: true,
    rotatable: false,
  },
  {
    id: 63,
    name: 'Obsidian',
    label: 'Marble Obsidian',
    file: 'Obsidian.png',
    size: [256, 256],
    role: 'floor or wall: obsidian (shown as Marble Obsidian)',
    tiles: true,
    rotatable: true,
  },
  { id: 64, name: 'OSB', label: 'OSB', file: 'OSB.png', size: [256, 256], role: 'wood: oriented strand board', tiles: true, rotatable: true },
  {
    id: 65,
    name: 'PopcornCeilingHeavy',
    label: 'Popcorn Ceiling Heavy',
    file: 'PopcornCeilingHeavy.png',
    size: [256, 256],
    role: 'ceiling: heavy popcorn plaster',
    tiles: true,
    rotatable: true,
  },
  {
    id: 66,
    name: 'PopcornCeilingLight',
    label: 'Popcorn Ceiling Light',
    file: 'PopcornCeilingLight.png',
    size: [256, 256],
    role: 'ceiling: light popcorn plaster',
    tiles: true,
    rotatable: true,
  },
  {
    id: 67,
    name: 'RedWhiteWallPanel',
    label: 'Wall Red White',
    file: 'RedWhiteWallPanel.png',
    size: [256, 256],
    role: 'interior wall: red wall over white wainscot paneling; repeats across, floor to wall top within one tile',
    tiles: true,
    rotatable: false,
  },
  { id: 68, name: 'SeaDark', label: 'Sea Dark', file: 'SeaDark.png', size: [256, 256], role: 'water surface, dark', tiles: true, rotatable: true },
  { id: 69, name: 'SeaLight', label: 'Sea Light', file: 'SeaLight.png', size: [256, 256], role: 'water surface, light', tiles: true, rotatable: true },
  { id: 70, name: 'SeaMedium', label: 'Sea Medium', file: 'SeaMedium.png', size: [256, 256], role: 'water surface', tiles: true, rotatable: true },
  {
    id: 71,
    name: 'ShakeShingles',
    label: 'Shingles Shake',
    file: 'ShakeShingles.png',
    size: [256, 256],
    role: 'roof: shake shingles',
    tiles: true,
    rotatable: false,
  },
  {
    id: 72,
    name: 'ShinglesAsphalt',
    label: 'Shingles Asphalt',
    file: 'ShinglesAsphalt.png',
    size: [256, 256],
    role: 'roof: asphalt shingles',
    tiles: true,
    rotatable: false,
  },
  {
    id: 73,
    name: 'StainedGlassAbstract',
    label: 'Stained Glass Abstract',
    file: 'StainedGlassAbstract.png',
    size: [256, 256],
    role: 'window: an abstract stained-glass picture (every texel partly transparent)',
    tiles: false,
    rotatable: false,
  },
  {
    id: 74,
    name: 'StainedGlassAngels',
    label: 'Stained Glass Angels',
    file: 'StainedGlassAngels.png',
    size: [256, 256],
    role: 'window: a stained-glass picture of angels (every texel partly transparent)',
    tiles: false,
    rotatable: false,
  },
  {
    id: 75,
    name: 'StainedGlassAnimals',
    label: 'Stained Glass Animals',
    file: 'StainedGlassAnimals.png',
    size: [256, 256],
    role: 'window: a stained-glass picture of animals',
    tiles: false,
    rotatable: false,
  },
  {
    id: 76,
    name: 'StainedGlassDeity',
    label: 'Stained Glass Deity',
    file: 'StainedGlassDeity.png',
    size: [256, 256],
    role: 'window: a stained-glass picture of a deity (every texel partly transparent)',
    tiles: false,
    rotatable: false,
  },
  {
    id: 77,
    name: 'StainedGlassLaborers',
    label: 'Stained Glass Laborers',
    file: 'StainedGlassLaborers.png',
    size: [256, 256],
    role: 'window: a stained-glass picture of laborers (every texel partly transparent)',
    tiles: false,
    rotatable: false,
  },
  {
    id: 78,
    name: 'StainedGlassSunMoon',
    label: 'Stained Glass Sun Moon',
    file: 'StainedGlassSunMoon.png',
    size: [256, 256],
    role: 'window: a stained-glass picture of the sun and moon (every texel partly transparent)',
    tiles: false,
    rotatable: false,
  },
  {
    id: 79,
    name: 'StoneFloorTileSquares',
    label: 'Tile Stone',
    file: 'StoneFloorTileSquares.png',
    size: [256, 256],
    role: 'floor: square stone tiles',
    tiles: true,
    rotatable: true,
  },
  {
    id: 80,
    name: 'StoneTileGreenTanTriangles',
    label: 'Tile Green Tan Triangles',
    file: 'StoneTileGreenTanTriangles.png',
    size: [256, 256],
    role: 'floor: green and tan triangle tiles',
    tiles: true,
    rotatable: false,
  },
  {
    id: 81,
    name: 'StuccoPaintPlaster',
    label: 'Stucco Light',
    file: 'StuccoPaintPlaster.png',
    size: [256, 256],
    role: 'wall: light stucco',
    tiles: true,
    rotatable: true,
  },
  {
    id: 82,
    name: 'StuccoWallPlaster',
    label: 'Stucco Heavy',
    file: 'StuccoWallPlaster.png',
    size: [256, 256],
    role: 'wall: heavy stucco',
    tiles: true,
    rotatable: true,
  },
  {
    id: 83,
    name: 'TanMarble',
    label: 'Marble Tan',
    file: 'TanMarble.png',
    size: [256, 256],
    role: 'floor or wall: tan marble',
    tiles: true,
    rotatable: true,
  },
  {
    id: 84,
    name: 'TerraCottaRoof',
    label: 'Shingles Terra Cotta',
    file: 'TerraCottaRoof.png',
    size: [256, 256],
    role: 'roof: terracotta shingles',
    tiles: true,
    rotatable: false,
  },
  {
    id: 85,
    name: 'ThomasCole1Savage',
    label: 'Artwork Thomas Cole 1.Savage',
    file: 'ThomasCole.1.Savage.png',
    size: [256, 256],
    role: 'artwork: a painting, Thomas Cole, The Course of Empire: The Savage State',
    tiles: false,
    rotatable: false,
  },
  {
    id: 86,
    name: 'ThomasCole2Pastoral',
    label: 'Artwork Thomas Cole 2.Pastoral',
    file: 'ThomasCole.2.Pastoral.png',
    size: [256, 256],
    role: 'artwork: a painting, Thomas Cole, The Course of Empire: The Arcadian or Pastoral State',
    tiles: false,
    rotatable: false,
  },
  {
    id: 87,
    name: 'ThomasCole3Consummation',
    label: 'Artwork Thomas Cole 3.Consummation',
    file: 'ThomasCole.3.Consummation.png',
    size: [256, 256],
    role: 'artwork: a painting, Thomas Cole, The Course of Empire: The Consummation of Empire',
    tiles: false,
    rotatable: false,
  },
  {
    id: 88,
    name: 'ThomasCole4Destruction',
    label: 'Artwork Thomas Cole 4.Destruction',
    file: 'ThomasCole.4.Destruction.png',
    size: [256, 256],
    role: 'artwork: a painting, Thomas Cole, The Course of Empire: Destruction',
    tiles: false,
    rotatable: false,
  },
  {
    id: 89,
    name: 'ThomasCole5Desolation',
    label: 'Artwork Thomas Cole 5.Desolation',
    file: 'ThomasCole.5.Desolation.png',
    size: [256, 256],
    role: 'artwork: a painting, Thomas Cole, The Course of Empire: Desolation',
    tiles: false,
    rotatable: false,
  },
  {
    id: 90,
    name: 'TileJade',
    label: 'Tile Jade',
    file: 'TileJade.png',
    size: [256, 256],
    role: 'floor or wall: jade tiles',
    tiles: true,
    rotatable: true,
  },
  { id: 91, name: 'VentBlack', label: 'Grill Black', file: 'VentBlack.png', size: [256, 256], role: 'grille: black vent', tiles: true, rotatable: false },
  {
    id: 92,
    name: 'VentCopper',
    label: 'Grill Copper',
    file: 'VentCopper.png',
    size: [256, 256],
    role: 'grille: copper vent',
    tiles: true,
    rotatable: false,
  },
  { id: 93, name: 'VentWhite', label: 'Grill White', file: 'VentWhite.png', size: [256, 256], role: 'grille: white vent', tiles: true, rotatable: false },
  {
    id: 94,
    name: 'WallCargo',
    label: 'Wall Cargo',
    file: 'WallCargo.png',
    size: [256, 256],
    role: 'interior wall: cargo bay wall',
    tiles: true,
    rotatable: false,
  },
  {
    id: 95,
    name: 'WallKnockdown',
    label: 'Knockdown',
    file: 'WallKnockdown.png',
    size: [256, 256],
    role: 'wall: knockdown plaster',
    tiles: true,
    rotatable: true,
  },
  {
    id: 96,
    name: 'WallMetal',
    label: 'Wall Metal',
    file: 'WallMetal.png',
    size: [256, 256],
    role: 'wall or hull: metal wall panels (Normandy stretches it under paint on most faces)',
    tiles: true,
    rotatable: false,
  },
  { id: 97, name: 'WallPipes', label: 'Wall Pipes', file: 'WallPipes.png', size: [256, 256], role: 'wall: pipework', tiles: true, rotatable: false },
  { id: 98, name: 'WoodBare', label: 'Wood Bare', file: 'WoodBare.png', size: [256, 256], role: 'wood: bare boards', tiles: true, rotatable: false },
  {
    id: 99,
    name: 'WoodFloorTile',
    label: 'Tile Wood',
    file: 'WoodFloorTile.png',
    size: [256, 256],
    role: 'floor: wood parquet',
    tiles: true,
    rotatable: true,
  },
  { id: 100, name: 'WoodLattice', label: 'Wood Lattice', file: 'WoodLattice.png', size: [256, 256], role: 'wood: lattice', tiles: true, rotatable: true },
  {
    id: 101,
    name: 'WoodPlanksBeams',
    label: 'Wood Planks Beams',
    file: 'WoodPlanksBeams.png',
    size: [256, 256],
    role: 'wood: planks and beams',
    tiles: true,
    rotatable: false,
  },
  {
    id: 102,
    name: 'WoodSidingPainted',
    label: 'Wood Siding Painted',
    file: 'WoodSidingPainted.png',
    size: [256, 256],
    role: 'wall: painted wood siding',
    tiles: true,
    rotatable: false,
  },
  {
    id: 103,
    name: 'WoodSiding',
    label: 'Wood Siding',
    file: 'WoodSiding.png',
    size: [256, 256],
    role: 'wall: wood siding; slot 1 shows it on a lumber hull',
    tiles: true,
    rotatable: false,
  },
  {
    id: 104,
    name: 'WoodTileRustic',
    label: 'Tile Wood Rustic',
    file: 'WoodTileRustic.png',
    size: [256, 256],
    role: 'floor: rustic wood tiles',
    tiles: true,
    rotatable: false,
  },
  {
    id: 105,
    name: 'WoodWallStuds',
    label: 'Wall Wood Studs',
    file: 'WoodWallStuds.png',
    size: [256, 256],
    role: 'wall: bare wood studs',
    tiles: true,
    rotatable: false,
  },
  {
    id: 106,
    name: 'MetalBrushed',
    label: 'Metal Brushed',
    file: 'MetalBrushed.png',
    size: [256, 256],
    role: 'metal: brushed (the grain runs one way)',
    tiles: true,
    rotatable: false,
  },
  {
    id: 107,
    name: 'GrillBlackOblongHoles',
    label: 'Grill Black Oblong Holes',
    file: 'GrillBlackOblongHoles.png',
    size: [256, 256],
    role: 'grille: black with oblong holes',
    tiles: true,
    rotatable: false,
  },
  {
    id: 108,
    name: 'MagmiumPlateBox',
    label: 'Plate Magmium Box',
    file: 'MagmiumPlateBox.png',
    size: [256, 256],
    role: 'hull or deck plating: magmium plates, box pattern; slot 1 shows it on a magmium hull',
    tiles: true,
    rotatable: true,
  },
  {
    id: 109,
    name: 'MagmiumPlateSquares',
    label: 'Plate Magmium Squares',
    file: 'MagmiumPlateSquares.png',
    size: [256, 256],
    role: 'hull or deck plating: magmium plates, squares',
    tiles: true,
    rotatable: true,
  },
  {
    id: 110,
    name: 'MagmiumPlateX',
    label: 'Plate Magmium X',
    file: 'MagmiumPlateX.png',
    size: [256, 256],
    role: 'hull or deck plating: magmium plates, X bracing',
    tiles: true,
    rotatable: true,
  },
  {
    id: 111,
    name: 'VulciumPlateBox',
    label: 'Plate Vulcium Box',
    file: 'VulciumPlateBox.png',
    size: [256, 256],
    role: 'hull or deck plating: vulcium plates, box pattern; slot 1 shows it on a vulcium hull',
    tiles: true,
    rotatable: true,
  },
  {
    id: 112,
    name: 'VulciumPlateSquares',
    label: 'Plate Vulcium Squares',
    file: 'VulciumPlateSquares.png',
    size: [256, 256],
    role: 'hull or deck plating: vulcium plates, squares',
    tiles: true,
    rotatable: true,
  },
  {
    id: 113,
    name: 'VulciumPlateX',
    label: 'Plate Vulcium X',
    file: 'VulciumPlateX.png',
    size: [256, 256],
    role: 'hull or deck plating: vulcium plates, X bracing',
    tiles: true,
    rotatable: true,
  },
  {
    id: 114,
    name: 'Decals',
    label: 'Decals and Signs',
    file: 'Decals.png',
    size: [1024, 1024],
    role: 'decal sheet: signs and markings in one 1024x1024 atlas, mostly clear; a face shows one by its UVs',
    tiles: false,
    rotatable: false,
  },
  {
    id: 115,
    name: 'Fabric',
    label: 'Fabric',
    file: 'Fabric.png',
    size: [256, 256],
    role: 'upholstery or fabric (AEC Draco layers it over its Steel Walls slot)',
    tiles: true,
    rotatable: true,
  },
  {
    id: 116,
    name: 'StoneWall',
    label: 'Stone',
    file: 'StoneWall.png',
    size: [256, 256],
    role: 'wall: stone; slot 1 shows it on a stone hull',
    tiles: true,
    rotatable: false,
  },
  {
    id: 117,
    name: 'AdamantinePlateBox',
    label: 'Plate Adamantine Box',
    file: 'AdamantinePlateBox.png',
    size: [256, 256],
    role: 'hull or deck plating: adamantine plates, box pattern; slot 1 shows it on a adamantine hull',
    tiles: true,
    rotatable: true,
  },
  {
    id: 118,
    name: 'AdamantinePlateSquares',
    label: 'Plate Adamantine Squares',
    file: 'AdamantinePlateSquares.png',
    size: [256, 256],
    role: 'hull or deck plating: adamantine plates, squares',
    tiles: true,
    rotatable: true,
  },
  {
    id: 119,
    name: 'AdamantinePlateX',
    label: 'Plate Adamantine X',
    file: 'AdamantinePlateX.png',
    size: [256, 256],
    role: 'hull or deck plating: adamantine plates, X bracing',
    tiles: true,
    rotatable: true,
  },
  {
    id: 120,
    name: 'ChainLink',
    label: 'Chain Link Fence',
    file: 'ChainLinkFence.png',
    size: [173, 206],
    role: 'fence: chain link, 90% clear (a cut-out), 173x206',
    tiles: true,
    rotatable: false,
  },
  {
    id: 121,
    name: 'SandBags',
    label: 'Sand Bags',
    file: 'SandBagWall.png',
    size: [512, 256],
    role: 'wall: sandbags, 512x256',
    tiles: true,
    rotatable: false,
  },
  {
    id: 122,
    name: 'OldSpacecraft',
    label: 'Old Spacecraft',
    file: 'txSpacecraft0Lit.png',
    size: [256, 8192],
    role: 'a tall sheet of small tiles (256 by 8192) that repeats sideways only',
    tiles: false,
    rotatable: false,
    clientOnly: true,
  },
  {
    id: 123,
    name: 'OldBuildingWood',
    label: 'Old Building Wood',
    file: 'txBuildingWood.png',
    size: [256, 8192],
    role: 'a tall sheet of small tiles (256 by 8192) that repeats sideways only',
    tiles: false,
    rotatable: false,
    clientOnly: true,
  },
  {
    id: 124,
    name: 'OldBuildingLumber',
    label: 'Old Building Lumber',
    file: 'txBuildingLumber.png',
    size: [256, 8192],
    role: 'a tall sheet of small tiles (256 by 8192) that repeats sideways only',
    tiles: false,
    rotatable: false,
    clientOnly: true,
  },
  {
    id: 125,
    name: 'OldBuildingStone',
    label: 'Old Building Stone',
    file: 'txBuildingStone.png',
    size: [256, 8192],
    role: 'a tall sheet of small tiles (256 by 8192) that repeats sideways only',
    tiles: false,
    rotatable: false,
    clientOnly: true,
  },
  {
    id: 126,
    name: 'OldBuildingMetal',
    label: 'Old Building Metal',
    file: 'txBuildingMetal.png',
    size: [256, 8192],
    role: 'a tall sheet of small tiles (256 by 8192) that repeats sideways only',
    tiles: false,
    rotatable: false,
    clientOnly: true,
  },
  {
    id: 127,
    name: 'OldBuildingMagmium',
    label: 'Old Building Magmium',
    file: 'txBuildingMagmium.png',
    size: [256, 8192],
    role: 'a tall sheet of small tiles (256 by 8192) that repeats sideways only',
    tiles: false,
    rotatable: false,
    clientOnly: true,
  },
  {
    id: 128,
    name: 'OldBuildingVulcium',
    label: 'Old Building Vulcium',
    file: 'txBuildingVulcium.png',
    size: [256, 8192],
    role: 'a tall sheet of small tiles (256 by 8192) that repeats sideways only',
    tiles: false,
    rotatable: false,
    clientOnly: true,
  },
]);

/** The texturing techniques the community samples use: where each is seen (sample and part ids) and how to make it. Frozen. */
export const TEXTURE_TECHNIQUES: readonly TextureTechnique[] = freeze([
  {
    name: 'paint over a cheap texture',
    seenIn: [
      'Normandy: Hull parts 33-36 (WallMetal at about 246 ft a repeat, painted at alpha 0.6-0.8)',
      'AEC Draco: Hull part 8921',
      'AEC Starseeker: Hull parts 8982, 8983, 9020',
      'Lancer: Mesh faces (1,702 HSV-painted)',
    ],
    how: 'Paint mixes over the texel by the paint alpha before lighting. Stretch a library or generated texture large and paint at alpha 0.6-0.9: the color is the paint, and the texture shows through as grime. At alpha 1 the paint replaces the texture.',
  },
  {
    name: 'zero UVs as flat color',
    seenIn: [
      'Normandy: Mesh parts 770-776 (121 of its Mesh parts)',
      'AEC Draco: Mesh 8642, and slot 0 across its hull',
      'AEC Starseeker: Mesh 9431, 9441',
      'Lancer: Mesh 608',
    ],
    how: "Set every UV of the face to (0, 0): it samples one texel, so it shows one flat color; paint it the color you want. The 'flat colour' look does this.",
  },
  {
    name: 'thin offset overlays (decals and inlays)',
    seenIn: [
      'Pelican: Hull faces on slot 4 (its decal sheet), 0.005-0.03 ft above the skin',
      'AEC Draco: Decal parts 8904-8910 (56 in all)',
      'AEC Starseeker: Decal parts 9022, 9453, 9454 (106 in all)',
      'Regalia: inlay faces over its base slot 10',
    ],
    how: 'Lay a second face 0.005-0.15 ft over the surface, facing the same way, carrying a cut-out sheet. A Decal part is always drawn blended with a polygon offset, so it may lie in the very plane; other parts blend only when their opacity is below 1. decal() and markingLayer() make these, at opacity 0.99.',
  },
  {
    name: 'effects used as lights (light strips)',
    seenIn: [
      'Normandy: Room part 1533 (64 of its 67 capacitor faces are white at self-illumination 1, effect UVs over the frame)',
      'Lancer: Mesh parts 142, 277 (64 capacitor faces, no effect UVs)',
      'AEC Starseeker: Mesh 9118, 9190, 9409',
      'AEC Draco: Mesh 8942',
    ],
    how: "Give the face the capacitor effect (30): it animates whenever the ship has capacitor charge, at 6 frames a second. Add self-illumination 1 and lay the effect UVs over the frame. The 'light strip' look does this. Power Plant (7) and Life Support (5) also loop while their systems run. The frame is 32 x 32 texels of blue cells, about half covered, mixed over whatever the face shows, and 'frame' lays a whole one over each face, so on many small faces it reads as speckle. Drydock's STARFLEET_PRESETS nacelleGrille and deflectorGlow are blue and drawn to wear this look; give bussardGlow self-illumination 1 alone, or the cells cover its red.",
  },
  {
    name: 'self-illumination for interiors',
    seenIn: ['Pelican: every Room face (4,149)', 'AEC Starseeker: Room faces (3,589)', 'Normandy: Room faces (1,133)'],
    how: 'Self-illumination mixes the lit color toward white before the texture multiplies it, so 1 shows the texture at full brightness whatever the room light. Use 0.4-1 on room surfaces that would otherwise sit dark.',
  },
  {
    name: 'turret as a detailed prop',
    seenIn: [
      "Lancer: turrets 928 and 929, the two 'sentry' stormtroopers (3,452 faces each in state 0 on one 256x256 atlas; working weapon turrets)",
      'Normandy: turret 1589, the galaxy map (1,560 faces in state 0 on its Milky Way image)',
    ],
    how: "A turret holds its own meshes, and the game draws them whatever the weapon. Build or import a model into the turret's base mesh (state 0), atlas-map it onto one custom image, keep the gun mesh tiny, and choose its role: a working weapon dressed as a figure, or a static display. Whether the base turns to track targets is unverified.",
  },
  {
    name: 'own image, animating',
    seenIn: [
      'Lancer: Mesh parts 142, 277 (its intr_medicalroof_a image under the capacitor effect, effect UVs all zero)',
      'Normandy: Room part 1533 (MetalScratchRust under the capacitor effect, effect UVs a thin sliver)',
    ],
    how: "The image itself can't animate (the surface shaders use time only to flicker the windows of a face look), but the capacitor frames play over it: put the image on the face and set the capacitor effect (30). Effect UVs over the frame give the moving cell pattern; all zero gives a pulsing tint. STARFLEET_PRESETS lcarsPanel draws a screen image for this. The 'animated sign' look sets opacity 0.8 in front of a white backing face: below 1 the face is blended, so the white shows through and brightens it, and the effect lifts the alpha so it stays strong. Make the backing's opacity exactly 1: blended faces aren't sorted, so one behind another may be lost.",
  },
  {
    name: "set dressing in the room's group",
    seenIn: ['Normandy: all 142 Mesh parts (770-776, ...)', 'Lancer: 59 of 61 Mesh parts (93, 95, 384, ...)', 'AEC Starseeker: 138 of 266 Mesh parts'],
    how: 'Give furniture and fittings the group name of the Room they stand in: such meshes are drawn with the room and lit by its Bright, Dim or Dark state. Meshes in another group, or none, get the outside light, as do screens, panels and Decals. A sunlit room (the default) also gets the suns, through its walls: the game casts no shadows unless the player turns them on. A Room whose group has no room void is Dark.',
  },
  {
    name: 'per-vertex glow for mood light',
    seenIn: ['Normandy: Mesh 770-776, Room 750, 751, 993, Door 613, 622, Turret 1530, 1589', 'AEC Draco: Room 8727, landing gear 8784, 8802'],
    how: 'Each vertex carries an RGB glow added after lighting and self-illumination, blended across the triangle. Room light is only Dark, Dim or Bright and never colored, so colored mood light comes from glow. It only adds: a dark glow does nothing in a bright room.',
  },
  {
    name: 'self-lit ceilings',
    seenIn: [
      'AEC Starseeker: Room 8985 (self-illumination 0.6 on 89 of its 90 faces), 9432, 9434',
      'Normandy: Room 753 (108 of its 186 faces self-lit), 750, 1052, 1053',
      'Regalia: Room 317, 319, 322',
      'Lancer: Room 117, 119',
    ],
    how: 'Ambient light is hemispherical: up-facing faces get all of it, ceilings none. Give ceiling faces self-illumination (0.4-1) or glow, or they look near black.',
  },
  {
    name: 'lenses as glow props',
    seenIn: [
      "Lancer: NavLightLens 514-529 (34, group 'lights')",
      'Regalia: LightLens 210, 226, 228 (60 in all)',
      'Pelican: StrobeLens 235, 237, 239; NavLightLens 231-236',
    ],
    how: 'A lens is a Mesh drawn with a glow color while its switch is on: every LightLens, StrobeLens or RotatingBeaconLens in a design shares one color, and each NavLightLens keeps its own. They glow but light nothing else. A StrobeLens flashes about once a second.',
  },
  {
    name: 'name, flag and world-map parts as signs',
    seenIn: [
      'Normandy: BerthName 827-845 (19), EmpireFlag 172, 176, ShipName 177, 179, EmpireName 170, 175',
      'AEC Starseeker: StatusWorldMap 8961, 8968 (86 in all), StatusAlert 8962, 8966',
      'AEC Draco: EmpireFlag 8660, 8690, ShipName 8599, 8827',
    ],
    how: "These quads draw live text or pictures: the ship's, captain's, berth occupant's or empire's name, the empire's flag, the current planet's map, the alert state. Place them as signs and give them self-illumination 1 so they read in a dark room (a flag loses it on a ship, where its quad is remade to the flag's shape). They can't be bent, and the game picks the font. A BerthName shows only when it names a berth.",
  },
  {
    name: 'door frames as animated props',
    seenIn: [
      'AEC Starseeker: Door 9005, 9093, 9435 (self-lit; 50 doors)',
      'Normandy: Door 613, 622, 996, 1004 (self-lit and glowing)',
      'AEC Draco: Door 8652, 8661',
    ],
    how: 'A door draws the mesh of its current state, stepping back to the nearest earlier state that has one: Closed, Open10 to Open90, Open. Meshes in the in-between states make it sweep, and a prop can appear only when open. It moves only when used, and with no Open mesh it vanishes when open.',
  },
  {
    name: 'glass',
    seenIn: ['Normandy: Window 1298, 1317, 1321', 'AEC Starseeker: Window 8989, 8991 (92 in all)', 'Regalia: Window 266, 268'],
    how: "Opacity below 1 sends a face to the blended pass; about 0.6 reads as glass. A Window in a Room's group also takes that room's light as a glow; one whose group is no room's is a facade, lit at random (60% bright, 15% dim, 25% dark). Glass shows from its front only. A Window is drawn before the hull's blended faces and decals below opacity 1, and writes depth, so such markings seen through it are hidden. The 'glass' look sets 0.6.",
  },
]);

/** The part reference for every part type, by number: what it is for, what it needs, its placement, states and settings. */
export const PART_REFERENCE: Readonly<Record<number, CorePartReference>> = freeze({
  1: {
    type: 1,
    name: 'Mesh',
    title: 'Mesh',
    family: 'mesh',
    purpose: 'Plain visible geometry with no special role, for furniture, trim and fittings. It adds no collision, so it does not stop people walking through it.',
    requires: ['every vertex inside the hull (mesh-outside-hull)'],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9401 (constructor), 9491 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1260-1281',
  },
  2: {
    type: 2,
    name: 'DoorJig',
    title: 'Jig, Door',
    family: 'mesh',
    purpose: 'A cutting shape that makes a door: jig-cutting a hull or room with it cuts the opening and builds a door from the faces inside the jig. Jigs are removed when the design is finalized.',
    requires: ['a hull or room part to cut'],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9528 (constructor), 9582 (TypeName), 1938-2066 (JigCutParts); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:3815-3833',
  },
  3: {
    type: 3,
    name: 'WindowJig',
    title: 'Jig, Window',
    family: 'mesh',
    purpose: 'A cutting shape that makes a window: jig-cutting a hull or room with it cuts the opening and builds window panes inside the jig. Jigs are removed when the design is finalized.',
    requires: ['a hull or room part to cut'],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9597 (constructor), 9651 (TypeName), 2066-2165 (JigCutParts)',
  },
  4: {
    type: 4,
    name: 'Hull',
    title: 'Hull',
    family: 'mesh',
    purpose: 'The outer shell of the craft, which defines its shape, its volume and its collision. Every design needs at least one hull part, and every other part must sit inside the hull.',
    requires: [
      'at least one hull part in the design (no-hull)',
      'all hull parts joined into one body (hull-separate)',
      'inside the build limits (hull-out-of-bounds-*)',
    ],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9666 (constructor), 9730 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:516-525, 667-743, 1318-1415',
  },
  5: {
    type: 5,
    name: 'Room',
    title: 'Room',
    family: 'mesh',
    purpose: 'The visible inside walls, floor and ceiling of a room. A room adds no collision, so it needs a room void inside it for people to walk in.',
    requires: [
      'a group name, which names the room for lighting (room-mesh-no-group)',
      'a room void inside it, a little in from its walls',
      'at least one vertex inside the hull (outside-hull)',
    ],
    placement: 'faces',
    settings: [
      {
        name: 'light',
        kind: 'int',
        choices: ['Dark', 'Bright', 'Dim'],
        default: 1,
        meaning: 'How the room is lit when the ship is first built: Dark, Bright or Dim.',
      },
      {
        name: 'sunlit',
        kind: 'bool',
        default: true,
        meaning: 'Whether the room is lit by the sun as well as by its own lights ("Interior is sunlit" in the room properties).',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10021-10025 (constructor: INTLIGHT_Bright, sunlit), 10039-10046 (operator>>), 10102 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1171-1175',
  },
  6: {
    type: 6,
    name: 'Door',
    title: 'Door',
    family: 'state',
    purpose: 'A door that opens and closes, with a mesh for its Closed and Open states. People pass through it when it is open, and closing it blocks the way.',
    requires: [
      'an Open state (door-no-open-state)',
      'a room void tied to its Open state, filling the doorway (door-open-no-room-void)',
      'for a hull door, a hull void tied to its Open state reaching outside (hull-door-open-no-hull-void)',
      'a walk path through it tied to its Open state, with each end in a void not tied to the door',
      'switches within reach of a walk-path node, unless it is automatic',
      'for a lift door, a stop name that a lift has (lift-door-no-stop)',
    ],
    placement: 'state-faces',
    states: [{ id: 0, name: 'Closed' }, { id: 10, name: 'Open' }],
    settings: [
      {
        name: 'door_access',
        kind: 'int',
        choices: ['Automatic', 'Standard', 'Lift', 'Hull Lift', 'Hull', 'Decor', 'Decor Automatic'],
        default: 0,
        meaning: 'How the door works: Automatic doors open when someone is near and close when clear; Standard doors only open from a switch; Lift doors open onto a lift stop; Hull and Hull Lift doors lead outside; Decor and Decor Automatic doors are for show: NPCs never work them, they have no stop name and never serve a lift stop, and the door checks in the game skip them (a Decor Automatic door still opens by itself, unless it starts locked).',
      },
      { name: 'door_locked', kind: 'bool', default: false, meaning: 'The door starts locked when the ship is built (not used on hull and lift doors).' },
      { name: 'door_remote_ship', kind: 'bool', default: false, meaning: 'The door opens on a remote door request from a spacecraft.' },
      { name: 'door_remote_vehicle', kind: 'bool', default: false, meaning: 'The door opens on a remote door request from a vehicle.' },
      { name: 'door_stop', kind: 'string', default: '', meaning: 'For a lift door: the name of the lift stop it opens onto; empty for any other door.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11204-11208 (constructor: DOOR_Automatic, no bits), 11228-11372 (stream), 3296-3332 (MakeDoor); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4482-4519; OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1524-1596',
  },
  7: {
    type: 7,
    name: 'Window',
    title: 'Window',
    family: 'mesh',
    purpose: "Glass panes, usually made by cutting with a window jig. A window keeps a silhouette that the game's IsPathBlocked test checks, so a path through it counts as blocked.",
    requires: ['a group name if it is transparent, so room lighting lights it (window-no-group)', 'at least one vertex inside the hull (outside-hull)'],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12005 (constructor), 12083 (TypeName), 2066-2165 (JigCutParts); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4727 (m_Silhouette, used by IsPathBlocked); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1176-1180',
  },
  8: {
    type: 8,
    name: 'LandingGear',
    title: 'Landing Gear',
    family: 'state',
    purpose: 'Gear the craft stands on when landed, with a mesh for its Extended and Retracted states. Its Extended state blocks movement like the hull.',
    requires: ['an Extended and a Retracted state'],
    placement: 'state-faces',
    states: [{ id: 0, name: 'Extended' }, { id: 10, name: 'Retracted' }],
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12184 (constructor), 12197-12229 (stream), 12265 (TypeName), 3453-3489 (MakeLandingGear); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4823-4839',
  },
  9: {
    type: 9,
    name: 'Lift',
    title: 'Turbo Lift',
    family: 'state',
    purpose: 'A turbo lift car that carries people between named stops, each served by a lift door. The designer checks note a lift that has no other route between its stops (lift-no-backup).',
    requires: [
      'at least one stop (lift-no-stops)',
      'a lift door at each stop, named after the stop (lift-stop-no-door)',
      'a group name for lighting and air pressure (lift-no-group)',
      'a room void state inside the car',
    ],
    placement: 'state-faces',
    states: [{ id: 0, name: 'Car' }, { id: 1, name: 'DoorJig' }, { id: 2, name: 'CarOriginal' }, { id: 3, name: 'RoomVoid' }],
    settings: [
      {
        name: 'lift_gravity',
        kind: 'int',
        choices: ['Natural', 'Artificial', 'Zero'],
        default: 0,
        meaning: 'The gravity in the lift car: Natural (from the surroundings), Artificial or Zero.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:12541-12544 (constructor: G_Natural), 12561-12636 (stream), 12680 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4997-5013; OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1161-1165, 1474-1504; checks/catalogue.ts lift-no-backup',
  },
  10: {
    type: 10,
    name: 'StatusAlert',
    title: 'Alert Status',
    family: 'screen',
    purpose: "A screen that shows the craft's alert status.",
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14670 (constructor), 14724 (TypeName); OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3534',
  },
  11: {
    type: 11,
    name: 'StatusLifeSupport',
    title: 'Room Life Support Status',
    family: 'screen',
    purpose: 'A screen that shows the air pressure in one room, and whether life support works.',
    requires: ['tied to the room void whose status it shows (per the OpenShores wiki)'],
    placement: 'wall-quad',
    settings: [{ name: 'assoc_part', kind: 'partRef', default: 0, meaning: 'The room void whose life support status the screen shows; 0 for none.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14739-14742 (constructor: m_PartId 0), 14800 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:5657',
  },
  12: {
    type: 12,
    name: 'StatusMission',
    title: 'Mission Status',
    family: 'screen',
    purpose: "A screen that shows where the craft is, where it goes and when it arrives, its worst system and what is left of its structure.",
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14827 (constructor), 14881 (TypeName); OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3152',
  },
  13: {
    type: 13,
    name: 'PanelFTLDrive',
    title: 'FTL Drive Service Panel',
    family: 'screen',
    purpose: 'A service panel for an FTL drive, which crew use to repair it.',
    requires: ['tied to an engineer station (service-panel-unassociated)'],
    placement: 'wall-quad',
    settings: [
      {
        name: 'assoc_part',
        kind: 'partRef',
        default: 0,
        meaning: 'The engineer station whose FTL drive this panel services; 0 for none, which blocks finalize.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14971-14974 (constructor: m_PartId 0), 15035 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1598-1613',
  },
  14: {
    type: 14,
    name: 'PanelLifeSupport',
    title: 'Life Support Service Panel',
    family: 'screen',
    purpose: 'A service panel for the life support system, which crew use to repair it.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15063 (constructor), 15117 (TypeName)',
  },
  15: {
    type: 15,
    name: 'PanelManeuverDrive',
    title: 'Maneuver Drive Service Panel',
    family: 'screen',
    purpose: 'A service panel for the maneuver drive, which crew use to repair it.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15138 (constructor), 15192 (TypeName)',
  },
  16: {
    type: 16,
    name: 'PanelPowerPlant',
    title: 'Power Plant Service Panel',
    family: 'screen',
    purpose: 'A service panel for the power plant, which crew use to repair it.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15213 (constructor), 15267 (TypeName)',
  },
  17: {
    type: 17,
    name: 'PanelSensor',
    title: 'Sensor Service Panel',
    family: 'screen',
    purpose: 'A service panel for the sensors, which crew use to repair them.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15288 (constructor), 15342 (TypeName)',
  },
  18: {
    type: 18,
    name: 'PanelShield',
    title: 'Shield Service Panel',
    family: 'screen',
    purpose: 'A service panel for the shields, which crew use to repair them.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15363 (constructor), 15417 (TypeName)',
  },
  19: {
    type: 19,
    name: 'PanelWeapon',
    title: 'Weapon Service Panel',
    family: 'screen',
    purpose: 'A service panel for a weapon, which crew use to repair it.',
    requires: ['tied to a fire control station (service-panel-unassociated)'],
    placement: 'wall-quad',
    settings: [
      {
        name: 'assoc_part',
        kind: 'partRef',
        default: 0,
        meaning: 'The fire control station whose weapon this panel services; 0 for none, which blocks finalize.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15438-15441 (constructor: m_PartId 0), 15502 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1598-1613',
  },
  20: {
    type: 20,
    name: 'StationCommand',
    title: 'Command Station',
    family: 'station',
    purpose: "The captain's command station: a screen with an operator position in front of it.",
    requires: [
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'no more than the station limit (too-many-command-stations)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15530-15534 (AuScStation constructor), 15552-15565 (stream), 15772, 15826 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1017-1021',
  },
  21: {
    type: 21,
    name: 'StationEngineer',
    title: 'Engineer Station',
    family: 'station',
    purpose: "An engineer's station: a screen with an operator position. It is recommended once the power plant and maneuver drive together exceed 100 m³, and the finalize report warns without one.",
    requires: [
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'recommended when the power plant and maneuver drive together exceed 100 m³; without one the report warns (engineer-needed)',
      'an FTL drive service panel tied to it, for each FTL drive panel',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      { name: 'effect', kind: 'int', default: 0, meaning: 'Which of the 4 FTL surface effects this station animates, counting from 0.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15908-15911 (constructor: m_WhichEffect 0), 15969 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:863-867; OpenShoresMain@5972fc2 src/lib/designer/spacecraft/systems/auscconsolemoduledlg.cpp:39-62',
  },
  22: {
    type: 22,
    name: 'StationFireControl',
    title: 'Fire Control Station',
    family: 'station',
    purpose: "A gunner's station: a screen with an operator position, from which a weapon is fired. It stores the point the weapon fires from.",
    requires: [
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'a weapon service panel tied to it, for each weapon panel',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      { name: 'effect', kind: 'int', default: 0, meaning: 'Which of the 10 weapon surface effects this station animates, counting from 0.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15995-15998 (constructor: m_WhichEffect 0), 16063 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:6657-6658',
  },
  23: {
    type: 23,
    name: 'StationHelm',
    title: 'Helm Station',
    family: 'station',
    purpose: "The pilot's station: a screen with an operator position, from which the craft is flown. Every spacecraft needs one.",
    requires: [
      'at least one helm station or helm console in the design (no-helm)',
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16128 (constructor), 16182 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:320-326 (HasHelm), 564-568',
  },
  24: {
    type: 24,
    name: 'StationMedic',
    title: 'Medic Station',
    family: 'station',
    purpose: "A medic's station: a screen with an operator position and a patient position, where the injured are treated.",
    requires: [
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      {
        name: 'patient_posture',
        kind: 'int',
        choices: ['Sit', 'Sit Stationary', 'Stand', 'Stand Stationary', 'Prone'],
        default: 2,
        meaning: 'How the patient sits, stands or lies at the medic station.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16196-16199 (constructor: Patient_Stand), 16224-16237 (stream), 16278 (TypeName)',
  },
  25: {
    type: 25,
    name: 'StationNavigator',
    title: 'Navigator Station',
    family: 'station',
    purpose: "The navigator's station: a screen with an operator position.",
    requires: [
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16436 (constructor), 16490 (TypeName)',
  },
  26: {
    type: 26,
    name: 'StationPowerRelay',
    title: 'Power Relay Station',
    family: 'station',
    purpose: 'A power relay station: a screen with an operator position.',
    requires: [
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16504 (constructor), 16558 (TypeName)',
  },
  27: {
    type: 27,
    name: 'StationSensor',
    title: 'Sensor Station',
    family: 'station',
    purpose: 'The station that runs the sensors: a screen with an operator position.',
    requires: [
      'needed when the design has sensors (sensor-no-station)',
      'hull volume allocated to sensors (sensor-no-volume)',
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16572 (constructor), 16626 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:883-891',
  },
  28: {
    type: 28,
    name: 'StationShield',
    title: 'Shield Station',
    family: 'station',
    purpose: 'The station that runs the shields: a screen with an operator position.',
    requires: [
      'needed when the design has shields (shield-no-station)',
      'hull volume allocated to shields (shield-no-volume)',
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16645 (constructor), 16699 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:893-901',
  },
  29: {
    type: 29,
    name: 'StationTransporter',
    title: 'Transporter Station',
    family: 'station',
    purpose: 'The station that runs a transporter: a screen with an operator position and the transporter pad locations.',
    requires: [
      'no other transporter station in the same room void (transporters-share-room)',
      'no more than the station limit (too-many-transporters)',
      'an operator position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      { name: 'effect', kind: 'int', default: 0, meaning: 'Which of the 10 transporter surface effects this station animates, counting from 0.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16713-16716 (constructor: m_WhichEffect 0), 16739-16752 (stream), 16791 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1022-1026, 1645-1652',
  },
  30: {
    type: 30,
    name: 'ConsoleCommand',
    title: 'Command Console',
    family: 'console',
    purpose: 'A command station of the older kind: the point where a swivel chair and screen stand, the screen itself coming from a 3D model. It is shown as an icon on the floor.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [{ name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:7322-7327; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939 (AuScConsole constructor: CID_Invalid), 17102, 17156 (TypeName)',
  },
  31: {
    type: 31,
    name: 'ConsoleEngineer',
    title: 'Engineer Console',
    family: 'console',
    purpose: 'An engineer station of the older kind, shown as a chair-and-screen icon on the floor.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      { name: 'effect', kind: 'int', default: 0, meaning: 'Which of the 4 FTL surface effects this console animates, counting from 0.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17163-17166 (constructor: m_WhichEffect 0), 17224 (TypeName)',
  },
  32: {
    type: 32,
    name: 'ConsoleFireControl',
    title: 'Fire Control Console',
    family: 'console',
    purpose: 'A fire control station of the older kind, shown as a chair-and-screen icon on the floor.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      { name: 'effect', kind: 'int', default: 0, meaning: 'Which of the 10 weapon surface effects this console animates, counting from 0.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17243-17246 (constructor: m_WhichEffect 0), 17311 (TypeName)',
  },
  33: {
    type: 33,
    name: 'ConsoleHelm',
    title: 'Helm Console',
    family: 'console',
    purpose: 'A helm of the older kind, shown as a chair-and-screen icon on the floor. It counts as the helm the design needs.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [{ name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17369 (constructor), 17423 (TypeName)',
  },
  34: {
    type: 34,
    name: 'ConsoleMedic',
    title: 'Medic Console',
    family: 'console',
    purpose: 'A medic station of the older kind, shown as a chair-and-screen icon on the floor, with a patient position.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      {
        name: 'patient_posture',
        kind: 'int',
        choices: ['Sit', 'Sit Stationary', 'Stand', 'Stand Stationary', 'Prone'],
        default: 2,
        meaning: 'How the patient sits, stands or lies at the medic station.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17430-17433 (constructor: Patient_Stand), 17512 (TypeName)',
  },
  35: {
    type: 35,
    name: 'ConsoleNavigator',
    title: 'Navigator Console',
    family: 'console',
    purpose: 'A navigator station of the older kind, shown as a chair-and-screen icon on the floor.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [{ name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17662 (constructor), 17716 (TypeName)',
  },
  36: {
    type: 36,
    name: 'ConsolePowerRelay',
    title: 'Power Relay Console',
    family: 'console',
    purpose: 'A power relay station of the older kind, shown as a chair-and-screen icon on the floor.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [{ name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17723 (constructor), 17777 (TypeName)',
  },
  37: {
    type: 37,
    name: 'ConsoleSensor',
    title: 'Sensor Console',
    family: 'console',
    purpose: 'A sensor station of the older kind, shown as a chair-and-screen icon on the floor.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [{ name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17784 (constructor), 17838 (TypeName)',
  },
  38: {
    type: 38,
    name: 'ConsoleShield',
    title: 'Shield Console',
    family: 'console',
    purpose: 'A shield station of the older kind, shown as a chair-and-screen icon on the floor.',
    requires: [
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [{ name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17850 (constructor), 17904 (TypeName)',
  },
  39: {
    type: 39,
    name: 'ConsoleTransporter',
    title: 'Transporter Console',
    family: 'console',
    purpose: 'A transporter station of the older kind, shown as a chair-and-screen icon on the floor, with the pad locations.',
    requires: [
      'no other transporter station in the same room void (transporters-share-room)',
      'a position crew reach: a walk-path node in sight of it, a berth of the right kind under 4 ft from it, or a clear straight line from a berth (station-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
      { name: 'effect', kind: 'int', default: 0, meaning: 'Which of the 10 transporter surface effects this console animates, counting from 0.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16936-16939, 17911-17914 (constructor: m_WhichEffect 0), 17989 (TypeName)',
  },
  40: {
    type: 40,
    name: 'EnvironmentVoid',
    title: 'Environment Void',
    family: 'void',
    purpose: 'A hull void that holds a breathable natural environment, used in enclosures such as biodomes and platforms. It is not allowed in a spacecraft.',
    requires: ['a building or platform design, not a spacecraft (environment-void)', 'a closed, flat-faced shell'],
    placement: 'faces',
    settings: [
      { name: 'assoc_state', kind: 'int', default: 0, meaning: 'The state of the tied part in which the void is open (a door is Open at 10).' },
      {
        name: 'assoc_part',
        kind: 'partRef',
        default: 0,
        meaning: 'The door or landing gear this void is tied to; 0 for none. A tied void is only open in the tied state.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13913-13914; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22741-22745 (AuScVoid constructor), 28506 (constructor), 28558 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1417-1418',
  },
  41: {
    type: 41,
    name: 'Camera',
    title: 'Camera',
    family: 'icon',
    purpose: 'Marks the location of a remote camera, a viewpoint that can be watched from elsewhere.',
    requires: [],
    placement: 'point',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:27804 (constructor), 27857 (TypeName); OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/systems/ddscremotecamera.cpp:32 ("Remote Camera location"); OpenShoresMain@5972fc2 src/lib/atom/entities/structures/dabd.cpp:42163',
  },
  42: {
    type: 42,
    name: 'TroopPost',
    title: 'Troop Post',
    family: 'icon',
    purpose: 'A place where a troop stands guard, shown as an icon for the position and posture they take.',
    requires: ['no more troop posts than troop berths (too-many-troop-posts)', 'a walk-path node that can reach it (post-unreachable)'],
    placement: 'floor-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Stand', 'Sit', 'Stand Stationary', 'Sit Stationary', 'Prone'],
        default: 0,
        meaning: 'How the occupant stands, sits or lies at the post.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:8123-8135; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18052-18055 (AuScPost constructor: Occupant_Stand), 18278, 18332 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1441-1450',
  },
  43: {
    type: 43,
    name: 'GroundVehicleParkingSpot',
    title: 'Ground Vehicle Parking Spot',
    family: 'icon',
    purpose: 'A spot where a ground vehicle parks aboard. Leave walk-path nodes outside the spot itself.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18481 (constructor), 18536 (TypeName)',
  },
  44: {
    type: 44,
    name: 'SpaceVehicleParkingSpot',
    title: 'Space Vehicle Parking Spot',
    family: 'icon',
    purpose: 'A spot where a space vehicle parks aboard. Keep walk-path nodes out of the spot itself.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18946 (constructor), 19001 (TypeName)',
  },
  45: {
    type: 45,
    name: 'SpaceVehicleLauncher',
    title: 'Space Vehicle Launcher',
    family: 'icon',
    purpose: 'A launch pad for space vehicles, with the point where a launched vehicle leaves the hull.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19071 (constructor), 19138 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:8880; src/lib/designer/commands/spacecraft/systems/ddsclaunchtube.cpp',
  },
  46: {
    type: 46,
    name: 'BerthCapt',
    title: 'Captain Berth',
    family: 'icon',
    purpose: 'Where the captain starts aboard, shown as an icon: a spawn point, not furniture. A spacecraft should have one.',
    requires: ['one in the design (no-captain-berth)', 'a walk-path node that can reach it (berth-unreachable)'],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19313 (constructor), 19367 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:999-1000; src/lib/designer/commands/spacecraft/interiors/ddscberth.cpp',
  },
  47: {
    type: 47,
    name: 'BerthCrew',
    title: 'Crew Berth',
    family: 'icon',
    purpose: "Where one NPC crew member starts aboard, shown as an icon: a spawn point, not furniture. A new crew member whose berth is under 4 ft from its station sits down there without walking, and goes back to its berth's room only when every station is taken.",
    requires: [
      'the game warns when there are fewer crew berths than crew stations (crew-berths-short), and that is only a warning',
      'a walk-path node that can reach it, unless its crew member sits at a station from it or walks a clear straight line there (berth-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19374 (constructor), 19428 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1005-1007',
  },
  48: {
    type: 48,
    name: 'BerthOfficer',
    title: 'Officer Berth',
    family: 'icon',
    purpose: 'Where an NPC officer starts aboard, shown as an icon: a spawn point, not furniture. A spacecraft with an NPC officer should have one.',
    requires: [
      'one in the design (no-officer-berth)',
      'a walk-path node that can reach it, unless its officer sits at a command seat from it or walks a clear straight line there (berth-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19435 (constructor), 19489 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1002-1003',
  },
  49: {
    type: 49,
    name: 'BerthPassenger',
    title: 'Passenger Berth',
    family: 'icon',
    purpose: 'Where one passenger starts aboard, shown as an icon: a spawn point, not furniture.',
    requires: ['a walk-path node that can reach it (berth-unreachable)'],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19496 (constructor), 19550 (TypeName)',
  },
  50: {
    type: 50,
    name: 'BerthTroop',
    title: 'Troop Berth',
    family: 'icon',
    purpose: 'Where one troop starts aboard, shown as an icon: a spawn point, not furniture.',
    requires: [
      'no more troop posts than troop berths (too-many-troop-posts); the game also warns when there are fewer troop berths than turrets and troop posts (troop-berths-short), and that is only a warning',
      'a walk-path node that can reach it, unless its troop sits at a turret from it or walks a clear straight line there (berth-unreachable)',
    ],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19557 (constructor), 19611 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1009-1012',
  },
  51: {
    type: 51,
    name: 'GameTable',
    title: 'Game Table',
    family: 'icon',
    purpose: 'A table where people sit to play card games, marked as an icon with its seats.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19618 (constructor), 19672 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9317-9334; OpenShoresMain@5972fc2 src/lib/atom/entities/structures/dabd.cpp:14668',
  },
  52: {
    type: 52,
    name: 'ContrailEmitter',
    title: 'Contrail Emitter',
    family: 'icon',
    purpose: 'Marks a point the craft trails a contrail from.',
    requires: [],
    placement: 'point',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19788 (constructor), 19842 (TypeName); src/lib/designer/commands/spacecraft/systems/ddsccontrailemitter.cpp',
  },
  53: {
    type: 53,
    name: 'HeadlightLens',
    title: 'Headlight Lens',
    family: 'mesh',
    purpose: 'The lens of a headlight; the game marks this type deprecated (Part_HeadlightLens_Deprecated).',
    requires: ['at least one vertex inside the hull (loose-part-outside-hull)'],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1341, 9477; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:19897 (constructor), 19956 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259',
  },
  54: {
    type: 54,
    name: 'NavLightLens',
    title: 'Nav Light Lens',
    family: 'mesh',
    purpose: 'The lens of a navigation light, which glows in its color.',
    requires: ['at least one vertex inside the hull (loose-part-outside-hull)'],
    placement: 'faces',
    settings: [{ name: 'color', kind: 'color', default: [1, 0, 0], meaning: 'The light color as [red, green, blue], each from 0 to 1.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9561; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20122-20125 (constructor: QColor(255,0,0)), 20183 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259',
  },
  55: {
    type: 55,
    name: 'RotatingBeaconLens',
    title: 'Rotating Beacon Lens',
    family: 'mesh',
    purpose: 'The lens of a rotating beacon light, which turns about its axis.',
    requires: ['at least one vertex inside the hull (loose-part-outside-hull)'],
    placement: 'faces',
    settings: [{ name: 'color', kind: 'color', default: [1, 0, 0], meaning: 'The light color as [red, green, blue], each from 0 to 1.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9656; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20235-20239 (constructor: QColor(255,0,0), axis +z), 20312 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259',
  },
  56: {
    type: 56,
    name: 'StrobeLens',
    title: 'Strobe Lens',
    family: 'mesh',
    purpose: 'The lens of a strobe light, which flashes.',
    requires: ['at least one vertex inside the hull (loose-part-outside-hull)'],
    placement: 'faces',
    settings: [
      {
        name: 'color',
        kind: 'color',
        default: [1, 0.9921568627450981, 0.9803921568627451],
        meaning: 'The light color as [red, green, blue], each from 0 to 1.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9754; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20361-20364 (constructor: ColorXenonStrobe), 20422 (TypeName); OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:40, 200-203',
  },
  57: {
    type: 57,
    name: 'Turret',
    title: 'Turret',
    family: 'state',
    purpose: 'A gun turret, with meshes for its swiveling base, its gun and its firing and reloading frames. It needs an integrated gunner station, which gives it its module.',
    requires: ['a module, from creating an integrated gunner station (turret-no-module)', 'no more than 30 turrets (too-many-turrets)'],
    placement: 'state-faces',
    states: [
      { id: 0, name: 'Base' },
      { id: 1, name: 'Gun' },
      { id: 2, name: 'GunnerScreen' },
      { id: 3, name: 'GunFire1' },
      { id: 4, name: 'GunFire2' },
      { id: 5, name: 'GunFire3' },
      { id: 6, name: 'GunFire4' },
      { id: 7, name: 'GunFire5' },
      { id: 8, name: 'GunFire6' },
      { id: 9, name: 'GunFire7' },
      { id: 10, name: 'GunFire8' },
      { id: 11, name: 'GunFire9' },
      { id: 12, name: 'GunFire10' },
      { id: 13, name: 'GunReload1' },
      { id: 14, name: 'GunReload2' },
      { id: 15, name: 'GunReload3' },
      { id: 16, name: 'GunReload4' },
      { id: 17, name: 'GunReload5' },
      { id: 18, name: 'GunReload6' },
      { id: 19, name: 'GunReload7' },
      { id: 20, name: 'GunReload8' },
      { id: 21, name: 'GunReload9' },
      { id: 22, name: 'GunReload10' },
    ],
    settings: [
      { name: 'module', kind: 'int', default: 0, meaning: "The commodity id of the turret's gunner station module; 0 for none, which blocks finalize." },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9971-10010 (states); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20469-20477 (constructor: CID_Invalid), 20517-20578 (stream), 20659 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:869-881, 1051-1056',
  },
  58: {
    type: 58,
    name: 'PodBay',
    title: 'Pod Bay',
    family: 'icon',
    purpose: 'Marks the base point of a pod bay. It does nothing in play: no code of the running game reads it, so it only shows in the designer.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21233 (constructor), 21287 (TypeName); OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/systems/ddscpodbay.cpp:33 ("Base point of pod bay"); at OpenShoresMain@063e763 the only files under src/lib that name it are data/designs/auscparts.cpp and .h and the designer folder, and none under src/lib/atom',
  },
  59: {
    type: 59,
    name: 'Sketch',
    title: 'Sketch',
    family: 'screen',
    purpose: 'A reference picture shown in the designer for tracing over. It is not part of the final design.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:10398-10402; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21339 (constructor), 21399 (TypeName)',
  },
  60: {
    type: 60,
    name: 'LaunchTubeJig',
    title: 'Jig, Launch Tube',
    family: 'mesh',
    purpose: 'A cutting shape that makes a launch tube door: it cuts one room and one hull, and builds a two-sided door from the hull faces inside it. Jigs are removed when the design is finalized.',
    requires: ['exactly one room and one hull part to cut'],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21438 (constructor), 21492 (TypeName), 1990-2018, 2166-2239 (JigCutParts)',
  },
  61: {
    type: 61,
    name: 'CuttingJig',
    title: 'Jig, Cutting',
    family: 'mesh',
    purpose: 'A general cutting shape that cuts the parts it overlaps and keeps nothing from the cut. Jigs are removed when the design is finalized.',
    requires: [],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:10586; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21508 (constructor), 21562 (TypeName)',
  },
  62: {
    type: 62,
    name: 'SpaceVehicleLandingSystem',
    title: 'Runway',
    family: 'icon',
    purpose: 'A runway that brings space vehicles back aboard, placed by the end where it terminates.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21577 (constructor), 21637-21640 (TypeName: "Runway"); OpenShoresMain@5972fc2 src/lib/designer/commands/spacecraft/systems/ddsclandingsystem.cpp:34 ("Terminating end of runway")',
  },
  63: {
    type: 63,
    name: 'LightBulb',
    title: 'Light Bulb',
    family: 'icon',
    purpose: 'The ship\'s headlight, placed at a point and aimed at another. It lights what is outside the ship, not a room; a ship has one at most.',
    requires: [],
    placement: 'point',
    settings: [
      {
        name: 'color',
        kind: 'color',
        default: [1, 0.9803921568627451, 0.9568627450980393],
        meaning: 'The light color as [red, green, blue], each from 0 to 1.',
      },
      { name: 'fade_linear', kind: 'float', default: 0.004999999888241291, meaning: 'How fast the light fades with distance (the linear term).' },
      { name: 'fade_square', kind: 'float', default: 0.000002322576165170176, meaning: 'How fast the light fades with the square of the distance.' },
      {
        name: 'inner_cone',
        kind: 'angle',
        default: 180,
        meaning: 'Half-angle in degrees of the fully lit cone around the aim direction; 180 lights every direction.',
      },
      {
        name: 'outer_cone',
        kind: 'angle',
        default: 180,
        meaning: 'Half-angle in degrees beyond which the light gives none; 180 lights every direction.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21718-21725 (constructor: ColorCarbonArc, kL .005, kQ 1/d_SpacecraftLight², cones -1), 21755-21769 (stream), 21814 (TypeName); OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:39, 55-58',
  },
  64: {
    type: 64,
    name: 'StatusWorldMap',
    title: 'World Map',
    family: 'screen',
    purpose: 'A screen that shows a map of the planet or moon the craft is at, and stars in open space.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:21962 (constructor), 22016 (TypeName); OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3548',
  },
  65: {
    type: 65,
    name: 'Decal',
    title: 'Decal',
    family: 'mesh',
    purpose: 'A picture laid on a surface, usually made with a decal jig.',
    requires: [],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22040 (constructor), 22094 (TypeName), 2240-2278 (JigCutParts)',
  },
  66: {
    type: 66,
    name: 'EmpireFlag',
    title: 'Empire Flag',
    family: 'screen',
    purpose: "A rectangle that shows the owning empire's flag.",
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22132 (constructor), 22186 (TypeName); src/lib/designer/commands/spacecraft/appearance/ddscempireflag.cpp',
  },
  67: {
    type: 67,
    name: 'EmpireName',
    title: 'Empire Name',
    family: 'screen',
    purpose: "A rectangle that shows the owning empire's name.",
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22270 (constructor), 22324 (TypeName)',
  },
  68: {
    type: 68,
    name: 'ShipName',
    title: 'Spacecraft Name',
    family: 'screen',
    purpose: "A name decal that shows the craft's name.",
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22404 (constructor), 22458 (TypeName); src/lib/designer/commands/spacecraft/interiors/ddscshipname.cpp',
  },
  69: {
    type: 69,
    name: 'CaptName',
    title: "Captain's Name",
    family: 'screen',
    purpose: "A name decal that shows the captain's name.",
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22538 (constructor), 22592 (TypeName)',
  },
  70: {
    type: 70,
    name: 'DecalJig',
    title: 'Jig, Decal',
    family: 'mesh',
    purpose: 'A shape that makes a decal from the surface it covers, without cutting the surface. Jigs are removed when the design is finalized.',
    requires: [],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22672 (constructor), 22726 (TypeName), 2240-2278 (JigCutParts)',
  },
  71: {
    type: 71,
    name: 'HullVoid',
    title: 'Hull Void',
    family: 'void',
    purpose: "Removes collision from part of the hull so people can pass through it, as they must at a hull door's opening. The finalize report warns when a hull door's Open state has no hull void tied to it.",
    requires: ['a closed, flat-faced shell (void-faces-not-planar, void-not-closed)', "for a hull door: tied to the door's Open state"],
    placement: 'faces',
    settings: [
      { name: 'assoc_state', kind: 'int', default: 0, meaning: 'The state of the tied part in which the void is open (a door is Open at 10).' },
      {
        name: 'assoc_part',
        kind: 'partRef',
        default: 0,
        meaning: 'The door or landing gear this void is tied to; 0 for none. A tied void is only open in the tied state.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:22741-22745 (AuScVoid constructor), 23416 (constructor), 23469 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1104-1113, 1552-1575',
  },
  72: {
    type: 72,
    name: 'RoomVoid',
    title: 'Room Void',
    family: 'void',
    purpose: 'The walkable, breathable space inside a room; a room part on its own adds no space to stand in. Its group name ties it to a room for lighting and air pressure, and the finalize report warns when it has none.',
    requires: [
      'at least one room void in the design (no-room-voids)',
      'a group name for lighting and air pressure (room-void-no-group)',
      'set inside its room, short of the walls, floor and ceiling (per the OpenShores wiki: roughly 0.5 m, 0.1 m and 3 m of headroom)',
      'a closed, flat-faced shell (void-faces-not-planar, void-not-closed)',
      'a walk-path node that people inside can see in a straight line (room-uncovered)',
    ],
    placement: 'faces',
    settings: [
      { name: 'assoc_state', kind: 'int', default: 0, meaning: 'The state of the tied part in which the void is open (a door is Open at 10).' },
      {
        name: 'assoc_part',
        kind: 'partRef',
        default: 0,
        meaning: 'The door or landing gear this void is tied to; 0 for none. A tied void is only open in the tied state.',
      },
      {
        name: 'gravity',
        kind: 'int',
        choices: ['Natural', 'Artificial', 'Zero'],
        default: 0,
        meaning: 'The gravity in the room void: Natural (from the surroundings), Artificial (towards the floor whenever power or life support with gravity is on) or Zero.',
      },
      {
        name: 'gravity_up',
        kind: 'vec3',
        default: [0, 0, 1],
        meaning: "The up direction for artificial gravity, as [x, y, z]; [0, 0, 1] is the design's +z.",
      },
      {
        name: 'access',
        kind: 'int',
        default: 0,
        meaning: 'A byte: its low 4 bits pick the hold that can be reached from the void (0 Inaccessible, 1 Armory, 2 Bar, 3 Feeder, 4 Fuel Coupling, 5 Vehicle Bay, 6 Hold, 7 Pantry, 8 Pharmacy, 9 Wardrobe); its high 4 bits restrict who may enter (0x10 captain and officers, 0x20 crew, 0x40 passengers, 0x80 troops), and 0 there lets everyone in.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23476-23480 (constructor: m_Access 0, G_Natural), 23497-23543 (stream), 23643 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:11836-11841; OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1166-1170, 1427-1431',
  },
  73: {
    type: 73,
    name: 'PathWalk',
    title: 'Walk Path',
    family: 'path',
    purpose: 'One segment of the path network NPCs use to get around inside the craft, joined to others where an end of one meets an end of another. Without any paths the finalize report warns that NPCs cannot find their way inside.',
    requires: [
      'joined end to end with other segments into one network (network-split)',
      'segment ends raised off the floor (per the OpenShores wiki, at least 0.5 m)',
      'a clear straight line from each room to one of its nodes (room-uncovered)',
      'not running through walls (path-through-solid), and ends not blocked (path-end-blocked)',
      "through a closable door: tied to the door (its Open state), or crew don't open it (door-path-untied)",
      'across a floor hatch: not tied to the hatch in a state other than Open, or crew open the hatch and walk over the hole (hatch-crossed-open)',
      'not through a door with Decor access, or a Decor Automatic one that starts locked: crew never open one, so they stop at it while it is shut (decor-door-blocks-path)',
    ],
    placement: 'segment',
    settings: [
      {
        name: 'assoc_state',
        kind: 'int',
        default: 0,
        meaning: "The state of the tied door in which the segment can be used: the door's Open state, 10.",
      },
      { name: 'assoc_part', kind: 'partRef', default: 0, meaning: 'The door this segment passes through; 0 for none. NPCs open the door to pass.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23791-23795 (AuScPath constructor), 23812-23852 (stream), 24480, 24534 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1189-1230, 1656-1657',
  },
  74: {
    type: 74,
    name: 'PathLadder',
    title: 'Ladder Path',
    family: 'path',
    purpose: 'Crew climb a ladder from end 1, the bottom, to end 2, the top, so a ladder with its top end first climbs down. It joins the walk network at its ends.',
    requires: [
      'joined to the walk network at its ends',
      'its top end raised past the ledge it reaches, so climbers can get off (per the OpenShores wiki)',
      'set a little away from the ladder mesh (per the OpenShores wiki)',
      'not through a door with Decor access, or a Decor Automatic one that starts locked: crew never open one, so they stop at it while it is shut (decor-door-blocks-path)',
    ],
    placement: 'segment',
    settings: [
      { name: 'assoc_state', kind: 'int', default: 0, meaning: "The state of the tied door in which the ladder can be used: the door's Open state, 10." },
      { name: 'assoc_part', kind: 'partRef', default: 0, meaning: 'The door this ladder passes through; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24541-24544 (constructor: m_Ladder), 24562 (stream: m_Facing), 24620 (TypeName); src/lib/designer/commands/spacecraft/interiors/ddscladderpath.cpp',
  },
  75: {
    type: 75,
    name: 'PanelCapacitor',
    title: 'Capacitor Service Panel',
    family: 'screen',
    purpose: 'A service panel for the capacitor, which crew use to repair it.',
    requires: [],
    placement: 'wall-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:14896 (constructor), 14950 (TypeName)',
  },
  76: {
    type: 76,
    name: 'WaterVehicleParkingSpot',
    title: 'Water Vehicle Parking Spot',
    family: 'icon',
    purpose: 'A spot where a water vehicle parks. Keep walk-path nodes out of the spot itself.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24663 (constructor), 24718 (TypeName)',
  },
  77: {
    type: 77,
    name: 'Barrier',
    title: 'Barrier',
    family: 'barrier',
    purpose: 'An invisible collision shape that people cannot pass through, which can also serve as a floor or a ramp. Tied to a door or landing gear, it stops nobody in the game, whatever state that is in: people walk through it. It still catches a fall, as a floor does, and stops shots and sight.',
    requires: [],
    placement: 'faces',
    settings: [
      { name: 'assoc_state', kind: 'int', default: 0, meaning: 'The state of the tied part that the barrier names. The game never finds the part in it, so a tied barrier does not block people in any state.' },
      { name: 'assoc_part', kind: 'partRef', default: 0, meaning: 'The door or landing gear this barrier is tied to; 0 for none, which a barrier needs to block people.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:24792-24796 (constructor), 24811-24842 (stream), 25475 (TypeName)',
  },
  78: {
    type: 78,
    name: 'RocketParkingSpot',
    title: 'Space Rocket Parking Spot',
    family: 'icon',
    purpose: 'A spot where a space rocket parks. Keep walk-path nodes out of the spot itself.',
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25541 (constructor), 25595 (TypeName)',
  },
  79: {
    type: 79,
    name: 'Site',
    title: 'Site',
    family: 'mesh',
    purpose: 'The ground a building stands on: how the terrain under it is graded and paved, and what happens to the grass, shrubs, trees and rocks there. Site meshes are not visible in the final model.',
    requires: [],
    placement: 'faces',
    settings: [
      {
        name: 'grade',
        kind: 'int',
        choices: ['Terrain', 'Level', 'Fill', 'Cut'],
        default: 1,
        meaning: 'How the ground under the site is shaped: Terrain (left as it is), Level, Fill or Cut.',
      },
      {
        name: 'grass',
        kind: 'int',
        choices: ['Remove', 'Leave', 'Mow', 'Lawn'],
        default: 0,
        meaning: 'What happens to grass on the site: Remove, Leave, Mow or Lawn.',
      },
      { name: 'pavement', kind: 'int', default: 0, meaning: 'The pavement texture, a WORLDTEX_TYPE number; 0 is Construction Zone.' },
      { name: 'shrubs', kind: 'int', choices: ['Remove', 'Leave'], default: 0, meaning: 'Whether natural shrubs on the site are removed or left.' },
      {
        name: 'blend',
        kind: 'int',
        choices: ['Linear', 'Cosine'],
        default: 0,
        meaning: 'How the ground texture blends where faces glow: Linear or Cosine.',
      },
      { name: 'trees', kind: 'int', choices: ['Remove', 'Leave'], default: 0, meaning: 'Whether natural trees on the site are removed or left.' },
      { name: 'rocks', kind: 'int', choices: ['Remove', 'Leave'], default: 0, meaning: 'Whether natural rocks on the site are removed or left.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25664-25673 (constructor: Level, WORLDTEX_ConstructionZone, the rest 0), 25697-25767 (stream), 25833 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:12822-12840',
  },
  80: {
    type: 80,
    name: 'Tree',
    title: 'Tree',
    family: 'icon',
    purpose: 'Marks where a tree grows on a site.',
    requires: [],
    placement: 'floor-quad',
    settings: [{ name: 'plant', kind: 'int', default: 0, meaning: 'The commodity id of the plant; 0 picks one at random.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:26218-26221 (constructor: CID_Invalid), 26278 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13022',
  },
  81: {
    type: 81,
    name: 'Shrub',
    title: 'Shrub',
    family: 'icon',
    purpose: 'Marks where a shrub grows on a site.',
    requires: [],
    placement: 'floor-quad',
    settings: [{ name: 'plant', kind: 'int', default: 0, meaning: 'The commodity id of the plant; 0 picks one at random.' }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:26360-26363 (constructor: CID_Invalid), 26420 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13103',
  },
  82: {
    type: 82,
    name: 'Fence',
    title: 'Fence',
    family: 'other',
    purpose: 'One segment of a fence or wall around a building site, in one of the fence styles.',
    requires: [],
    placement: 'segment',
    settings: [
      {
        name: 'fence_style',
        kind: 'int',
        choices: [
          'Posts',
          'Posts T',
          'Wire',
          'Wire T',
          'Range',
          'Range T',
          'Chain Link',
          'Chain Link Razor Wire',
          'Split Rail',
          'Wood Yard',
          'Sand Bag Wall',
          'Brick Wall',
          'Stone Wall',
          'Custom',
        ],
        default: 3,
        meaning: 'The look of the fence: posts, wire, chain link, rails or walls, or Custom.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:26502-26506 (constructor: WireT), 26523-26555 (stream), 26586 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13184-13204',
  },
  83: {
    type: 83,
    name: 'CitizenPost',
    title: 'Citizen Post',
    family: 'icon',
    purpose: 'A place where a citizen stands or sits in a building, shown as an icon for the position and posture they take.',
    requires: ['no more than 100 citizen posts (too-many-citizen-posts)'],
    placement: 'floor-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Stand', 'Sit', 'Stand Stationary', 'Sit Stationary', 'Prone'],
        default: 0,
        meaning: 'How the occupant stands, sits or lies at the post.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18052-18055 (AuScPost constructor: Occupant_Stand), 18339, 18393 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1433-1439',
  },
  84: {
    type: 84,
    name: 'LivestockPost',
    title: 'Livestock Post',
    family: 'icon',
    purpose: 'A place where livestock stands, shown as an icon. Up to 2 are used at a time, picked at random.',
    requires: ['no more than 10 livestock posts (too-many-livestock-posts)'],
    placement: 'floor-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Stand', 'Sit', 'Stand Stationary', 'Sit Stationary', 'Prone'],
        default: 0,
        meaning: 'How the animal stands, sits or lies at the post.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18052-18055 (AuScPost constructor: Occupant_Stand), 18400, 18454 (TypeName); OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1452-1461',
  },
  85: {
    type: 85,
    name: 'SpacecraftParkingSpot',
    title: 'Spacecraft Parking Spot',
    family: 'icon',
    purpose: "Marks a spot where a spacecraft parks, but only on a building: the game reads it from a building for its airport beacon and for where visiting ships land. On a ship it does nothing in play, and the ship's report only counts it.",
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: "OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:27677 (constructor), 27732 (TypeName); read from a building by OpenShoresMain@063e763 src/lib/atom/entities/structures/dabd.cpp:9548-9638 and 30645-30650, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:7362-7428 and OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldll.cpp:4649; counted in a ship's report only, OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:3042-3045",
  },
  86: {
    type: 86,
    name: 'StationDesigner',
    title: 'Designer Station',
    family: 'station',
    purpose: 'A station for working the designer: a screen with an operator position.',
    requires: [
      'Mesh furniture under it: the game draws only the screen, with no desk or chair, so stand it on a desk, level or tilted back, about 2.6 ft (0.8 m) above the floor (stationDeskHeightFt; not checked), with a seat 20 inches (1.67 ft) high under an operator who sits (a new station puts them at that height; operatorNotes says when one is badly placed). A console of the same role, where there is one, is furnished by the game',
    ],
    placement: 'wall-quad',
    settings: [
      {
        name: 'posture',
        kind: 'int',
        choices: ['Sit', 'Sit Swivel 3D', 'Sit Stationary', 'Stand', 'Stand Stationary'],
        default: 0,
        meaning: 'How the operator sits or stands at the station, and whether they can turn.',
      },
      { name: 'module', kind: 'int', default: 0, meaning: 'The commodity id of the module fitted here; 0 for none.' },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:15840 (constructor), 15894 (TypeName)',
  },
  87: {
    type: 87,
    name: 'LightLens',
    title: 'Light Lens',
    family: 'mesh',
    purpose: 'The lens of a light, which glows in its color.',
    requires: ['at least one vertex inside the hull (loose-part-outside-hull)'],
    placement: 'faces',
    settings: [
      {
        name: 'color',
        kind: 'color',
        default: [1, 0.7058823529411765, 0.4392156862745098],
        meaning: 'The light color as [red, green, blue], each from 0 to 1.',
      },
    ],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9873; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:20006-20009 (constructor: ColorSodiumVapor), 20072 (TypeName); OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:31, 170-173',
  },
  88: {
    type: 88,
    name: 'BerthName',
    title: "Berth Assignee's Name",
    family: 'screen',
    purpose: 'A name decal that shows the name of whoever is assigned the berth it is tied to.',
    requires: ['tied to a berth (per the OpenShores wiki)'],
    placement: 'wall-quad',
    settings: [{ name: 'assoc_part', kind: 'partRef', default: 0, meaning: "The berth whose occupant's name the decal shows; 0 for none." }],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13814-13816; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28354-28357 (constructor: m_PartId 0), 28414 (TypeName)',
  },
  89: {
    type: 89,
    name: 'BuildZone',
    title: 'Build Zone',
    family: 'mesh',
    purpose: 'Marks the areas of a platform where buildings can be built.',
    requires: [],
    placement: 'faces',
    settings: [],
    source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13982; OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28614 (constructor), 28672 (TypeName)',
  },
  92: {
    type: 92,
    name: 'ItemSpot',
    title: 'Item Spot',
    family: 'icon',
    purpose: 'A placement spot that holds an item, by its commodity, at a rotation, with a switch.',
    requires: [],
    placement: 'floor-quad',
    settings: [
      {
        name: 'commodity',
        kind: 'int',
        default: 0,
        meaning: 'The commodity the spot holds, 0 for none. The game reads a stored value outside its commodity list (1 to 673) as none.',
      },
      {
        name: 'rotation',
        kind: 'float',
        default: 0,
        meaning: 'The rotation of the item at the spot, a number as the client stores it (radians, by its values).',
      },
      {
        name: 'switch',
        kind: 'int',
        choices: ['Off', 'On', 'None'],
        default: 2,
        meaning: "The spot's switch: Off, On or None (None in all but one of the Lancer's spots).",
      },
    ],
    source: 'AuScItemSpot (AuScPart::Create, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:222-223; Part_ItemSpot = 92, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1385). A Hazeron Starship file stores the spots as types 90 and 91, which the game reads at part version 0x12 or newer as 92 and 93 (StarshipPartType, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:776-786); Drydock reads them the same way and writes the stored number back. Defaults from its constructor (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18610-18615): commodity CID_Invalid (0, OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:258), rotation 0, switch None',
  },
  93: {
    type: 93,
    name: 'VehicleSpot',
    title: 'Vehicle Spot',
    family: 'icon',
    purpose: 'A placement spot that holds a vehicle, by its commodity, at a rotation.',
    requires: [],
    placement: 'floor-quad',
    settings: [
      {
        name: 'commodity',
        kind: 'int',
        default: 0,
        meaning: 'The commodity the spot holds, 0 for none. The game reads a stored value outside its commodity list (1 to 673) as none.',
      },
      {
        name: 'rotation',
        kind: 'float',
        default: 0,
        meaning: 'The rotation of the item at the spot, a number as the client stores it (radians, by its values).',
      },
    ],
    source: 'AuScVehicleSpot (AuScPart::Create, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:224-225; Part_VehicleSpot, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1386). A Hazeron Starship file stores the spots as types 90 and 91, which the game reads at part version 0x12 or newer as 92 and 93 (StarshipPartType, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:776-786); Drydock reads them the same way and writes the stored number back. Defaults from its constructor (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:18783-18787): commodity CID_Invalid (0, OpenShoresMain@5972fc2 src/lib/global/world/dbcommodity.h:258), rotation 0',
  },
  94: {
    type: 94,
    name: 'OldPlan',
    title: 'Old Plan',
    family: 'icon',
    purpose: "Carries a whole pre-Starship ship design, and the game client turns it into hull, room and door parts each time it loads the design, without saving them. The game skips the door checks, the path-end checks and the no-paths warning for any plan, and without those parts it takes the hull volume and the rooms' light from a compact plan; Drydock reads a plan and follows those rules, but can't build one or the parts the client makes from it.",
    requires: [],
    placement: 'floor-quad',
    settings: [],
    source: 'AuScOldPlan (AuScPart::Create, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:318-319; Part_OldPlan, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:1387); its record, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:28010-28063; TypeName, :28301-28304',
  },
});

/** The guided session's steps, in order: what each does, its route, tools, checks, what to show and the docs section it comes from. */
export const GUIDE_STEPS: readonly CoreGuideStep[] = freeze([
  {
    id: 'references-and-scale',
    title: 'References and scale',
    summary: 'Learn what the user wants and what there is to go on, lay the pictures in the scene, and settle one size for the ship, so that people can walk it and it can be built where the user wants.',
    does: 'Settle what the ship is, which pictures decide its shape, and how large it is built.',
    route: 'native',
    routeWhy: 'Pictures lie in the scene as planes the hull is judged against, and the size is arithmetic on a few limits of the game.',
    tools: ['new_design', 'add_reference_from_url', 'add_or_change_reference', 'list_references', 'read_reference', 'measure_reference', 'list_sketches', 'set_design_properties', 'scale_ship'],
    page: `
## Ask first
A ship that nobody can walk, crew or build misses the point, however good it looks. Before any shape, ask:
- What is it for: travel, cargo, a fight, a home, a set to walk through? Who flies it: the user alone, friends, hired crew?
- Is it after something that exists, or their own idea? What pictures, drawings or sizes are there?
- Must it land? Carry smaller ships? Be built on the ground?
- How much time do they want to spend, and on what: outside, inside, or how it plays?

Write the answers down in a few lines, show them, and keep to them.

    new_design { "name": "Name" }
    set_design_properties { "patch": { "description": "What it is for, in the user's words." } }

## Lay the pictures in the scene
In the Drydock app, add_reference_from_url puts pictures from links on planes, once the user has said yes to the download. They can add files of their own in the References panel, and add_or_change_reference takes a PNG or JPEG from the project folder. list_references lists them, and read_reference shows you one.

    add_or_change_reference { "id": "ref-1", "view": "left", "width_ft": 120 }

view is front, back, left, right, top or bottom (from below, nose up, so starboard is on the picture's left). Give the width at the size the ship will have, so all planes agree. Put each picture on its own side of the ship: front ahead of the bow (+y), back astern (−y), top above (+z), bottom below (−z), left to port (−x), right to starboard (+x). The user may also draw over a picture in the app: list_sketches reads what they drew, and a drawn line says more than ten words.

## Read them well
- Measure before the first section: measure_reference gives a drawing's outline station by station and its edges to a tenth of a pixel, in feet once the picture has its size. Build from those numbers, not from what the eye makes of the picture.
- Check every claim about the shape in the top, side and front views together. A shape can look right from one side and be wrong from above.
- Side and front views hide how a body is rounded. Take that from pictures at an angle from above, or end-on. Have at least one such picture among those you judge by.
- Two drawings often disagree. Pick the one that decides heights, the one that decides widths, and so on, tell the user, and keep to it.
- Photos of a studio model show its form and paint. Its lights were often added later: take those from frames of the film.
- If there are no pictures, describe the big forms back to the user in words, build them as plain blocks, and let them point.

For the score in the hull step, a drawing must be a PNG of one view, cropped to the ship, a solid dark shape on a light ground, about 1,000 pixels long or more, the top and bottom views with their nose up.

## Choose the size
Published dimensions give proportions. The size is a choice, made for play. One factor for the whole ship; stretching one axis changes the shape.

Work it out from the inside:
- A floor needs 9 to 10 ft from floor to ceiling to feel right, and 1 ft of slab. Count the floors at the ship's height.
- Doors are 38 in wide inside and 40 in to the outside, passages at least 42 in, and all doors 80 in high. Sets built for film are tighter than this, and felt so in play.
- Walls, arches and ceilings may grow with the ship. Chairs, desks, screens and doors stay at real size.

Then check it against the game:
- Built on the ground: no side of the hull may be more than 119 ft from the origin, up, down or sideways. That is a ship of 238 ft at most, with its origin in the middle. A larger one has to be built in space. Ask which the user needs before the hull is drawn, since it is hard to change later.
- Built at all: within 800 m (2,624 ft) of the origin on every side.
- Systems: the hull's volume is all the room there is for power, drives and cargo. A drive for faster-than-light travel takes about a third of a hull of 1,000 m3, but a smaller share of a larger one (ship-ftl). A small ship that must travel far is short of volume.
- Cost: a larger ship is heavier and asks for more of everything.

Write the factor down. It goes into a hull import as unitsToFeet (3.28083989501312 times the factor, for a model in meters). A design that is there already is scaled whole:

    scale_ship { "s": 1.25 }

That scales people's doors and seats too, so do it before there are any.
`,
    checks: [
      'The user has agreed to what the ship is for, its length, width and height, and where it will be built.',
      'For each kind of measurement, one picture decides, and it is written down.',
      'Every plane has the size the ship will have, so that they agree with each other.',
    ],
    show: [
      'The pictures you go by, with which one decides what.',
      'The size, the number of floors it holds, and whether it can be built on the ground.',
    ],
    source: [{ file: 'docs/blender-workflow.md', heading: '8. Fit the hull to drawings' }],
  },
  {
    id: 'ship-roles',
    title: 'What the ship must carry',
    summary: 'Turn what the ship is for into stations, systems and volume: what each job needs, what depends on what, and what is given up for it. It decides the size, and comes back for the crew and the systems.',
    does: 'Agree on the jobs the ship does, and list the stations, modules and volumes that they need.',
    route: 'native',
    routeWhy: "The game's report, worked out by Drydock, says what each choice does to the ship before it is made.",
    tools: ['systems_report', 'list_modules', 'list_crew_roles', 'hull_volume', 'set_design_properties'],
    page: `
Ask what the ship does on an ordinary day with this user. Then go through the list with them. No ship does it all: volume, crew and power are shared by everything on board.

## Every ship
- A helm station. Without one the design is refused.
- Volume for power plant, capacitor, maneuver drive, life support and fuel. A solar plant needs no fuel, unless the maneuver drive is a rocket.
- An engineer station once the power plant and the maneuver drive together are over 100 m3.
- Life support: 1 m3 for each berth, a little less at high quality. The kind that gives gravity costs no more than the kind that does not, so take it, unless the user wants people to float.
- A way in that works with nobody aboard.

## By job
Each line says what must be there together. Leave one out, and the rest is dead weight.

- Travel between stars: an FTL drive in an engineer station, with volume of its own, and a capacitor large enough to fire it (ship-ftl).
- Flying itself while the user does something else: navigator, helm and engineer stations, each with a crew berth.
- Taking orders in the user's absence: a command station and an officer berth too.
- Beaming people: a transporter station with its module and pads, plus sensors. Its range is never more than the sensors' (ship-ftl).
- Seeing far: a sensor station with its module, plus sensor volume. Range grows with volume and quality.
- Cargo: hold volume, and a room set to open it (interior-bays).
- Small ships and vehicles: a bay with a hangar door, or parking spots, launchers, runways (interior-bays).
- Healing: a medic station with its module, and a place for the patient.
- Gathering from worlds and stars: a fire control station with a harvester module that fits what is gathered, bay volume, sensors, and a capacitor for at least one full shot.
- Towing: the same with a tractor beam module.
- Staying out long: fuel, hold, berths, and rooms worth living in.

## A ship that fights
What does it fight, and does it want to win, to escape, or to last until help comes?
- Weapon bays: a fire control station for each, with its module and volume. They need sensors to lock on. More volume means more rounds at a time. Each station keeps the point its weapon fires from, which may lie anywhere, inside the hull too: its shots pass through your own ship, and the bay fires to every side.
- Bay types: ballistic and launcher bays use ammunition. An energy bay draws on the capacitor for every shot. A deployment bay drops bombs.
- Turrets: a module and a gunner with a troop berth, no volume. They follow a target, reach much less far than bays, and reach farther outside gravity. Unlike a bay, a turret worked by crew holds fire while your own hull is in the way. At most 30.
- Shields: a shield station with its module, and volume. Energy shields hold energy weapons better, kinetic shields hold solid hits better, a cloaking shield holds a little less of everything. They draw power all the time.
- Armor volume makes the hull harder to hurt and multiplies its hits, and its mass with them.
- Framework volume adds structural hits. It is also what is left when nothing else asks for the volume.
- Repair and spares: people who can walk everywhere, a second way round each important room, and stations that are not all in one place.

## What is given up
- More hull volume: room for everything, but more mass, so the ship is slower, and it needs a larger drive.
- More armor: more hits, and much more mass.
- A larger maneuver drive or shield: more power at rest, so a larger plant and capacitor.
- More crew stations: more berths, more life support, more walks that must work.
- A gravity drive runs on power. A rocket runs on fuel, and keeps drifting when it stops.
- Solar power: no fuel, but about a tenth of a hydrogen plant's output, none in the dark, and none while an FTL drive is hot.

Drydock publishes no figures for what a good warship or freighter has: they depend on the player's enemies and purse. If the user has a ship that they like, open it, read systems_report, and measure the new one against it.

## Write the list
For each system: station, module, volume wanted. Compare the sum with hull_volume once there is a hull; before that, let it help to choose the size. If it is too much, let the user drop a job rather than shave a little off each.

Then say what the ship is with set_design_properties: "structure" is "Starship" for a ship with an FTL drive, "Spaceship" for one without, or "Station" for one that stays in orbit. list_modules shows what each module changes in the report, and list_crew_roles who is missing once the stations stand.
`,
    checks: [
      'The user has agreed to the jobs, and to what was left out.',
      'For each job, everything on its line is on the list.',
      'The volumes on the list fit in the hull volume.',
    ],
    show: [
      'The list: job, stations, modules, volume, and what the ship gives up for it.',
    ],
    source: [],
  },
  {
    id: 'anchor-entry-and-cockpit',
    title: 'Place the entrances and cockpit',
    summary: 'Put the entrances, the cockpit and any bay in place as marks and plain rooms before the hull closes round them, since they decide whether the ship works in play.',
    does: 'Fix the few places that decide how the ship plays, so that the hull is shaped round them and not across them.',
    route: 'native',
    routeWhy: 'A marked entrance and a plain room are kept in the design, move with it, and can be tested against the hull after every change.',
    tools: ['add_entrance', 'add_room', 'move_rooms', 'check_rooms_in_hull', 'render_view', 'list_rooms', 'try_ship_in_room', 'delete_room_joint', 'measure'],
    page: `
## What to place
Ask the user how people will come aboard and who flies, then place these and nothing more.

- The ways in. At least one entrance that a person can use from outside with nobody aboard. If it is to be used on the ground, plan how high the sill is over the feet of the landing gear, since those are what the ship stands on. Crew can board on foot only when that is at most 6.56 ft (2 m).
- The cockpit or bridge. Room for the seats and desks, and for whoever flies by hand a clear view straight ahead along the bow.
- The transporter room. Most people arrive there, so a short and simple walk from it to the bridge.
- A bay, if smaller ships are to come aboard: a room larger than the largest of them, and a straight way in with nothing across it (interior-bays).
- The engine, cargo or other large thing the user says must be inside.

## Put them in the design
A mark for each entrance. It has no parts. Without a room yet, say which way is into the ship:

    add_entrance { "at": [12, 0, 2], "facing": [-1, 0, 0], "mark_only": true }

A plain room for each space, at its real size:

    add_room { "name": "Bridge", "walls": "none", "light": "Dim", "at": [0, 70, 8], "size": [16, 20, 9] }

Walls "none" leaves nothing to see, so the hull can be judged alone. These rooms stay: later they get their shape, their walls and their doors (interior-rooms). Problems that list_rooms names now, such as people who would fall out, come from there being no hull yet.

## Test them after every change of the hull
Do this each time a large form was moved, cut or added, not at the end.

1. Rooms in the hull: the answer names each room with corners outside, and those too low.

    check_rooms_in_hull {}

2. The way through: look at each entrance and along the bow, with the hull cut open.

    render_view { "view": "left", "cutaway": true, "overlays": ["voids"] }

No form may lie across an entrance, the cockpit's view, or the way into a bay. try_ship_in_room says it exactly for a bay.

3. The height of each sill over the planned feet of the gear: measure, with the two points.

When a form and an anchor meet, one has to give. Show the user both, and let them choose: a ship they cannot board is worse than a curve that is a little off. Then move the anchor with its tool (move_rooms for a room; for a mark, delete_room_joint, then mark it anew), so that the design holds what was decided.
`,
    checks: [
      'Every entrance, the bridge, the transporter room and each bay the user wants is in the design, at its real size.',
      'After the last change of the hull, check_rooms_in_hull shows them inside it and nothing lies across a way in or the view ahead.',
      "Each sill's height over the planned gear feet is known, and is under 6.56 ft where crew are to board on foot.",
    ],
    show: [
      'The plan of the ship with only these places in it, before the hull is made.',
      'A cut through each entrance and the bridge, after each large change of the hull.',
    ],
    source: [],
  },
  {
    id: 'hull-form',
    title: 'Hull form',
    summary: 'Build the outer shape from the largest forms down, prove that one piece faces outward before making more, and judge every step against the references from several sides.',
    does: 'Get the big forms of the hull right, each as a part of its own, before any detail.',
    route: 'native',
    routeWhy: "Drydock's hull tools build the shape in the design itself, where each change can be seen, measured and undone.",
    tools: ['add_section_loft', 'add_loft_by_corners', 'add_part_of_type', 'render_view', 'keep_symmetric', 'keep_on_both_sides', 'copy_parts_to_point', 'duplicate_linked', 'name_part', 'compare_with_reference', 'set_design_properties'],
    page: `
## Large to small
A wrong form breaks the look of a ship; an outline a few inches off does not. So:
1. Name the big forms with the user, in their words for this ship: the few masses that make its outline, and what stands out from them. Often five to ten; a simple ship has fewer.
2. Make each as a part of its own, simple, at its true place and size.
3. Look from the top, the side, the front and one angle from above. Correct the forms until these views agree.
4. Only then cut, bevel and add (hull-detail).

Settle a form while it has few faces.

## Make a form
Use the hull tools before a script: they get facing, light and seams right. A script is for what repeats by a rule.

Most bodies are a loft: outlines across the ship, one behind the other. For a body that runs along y, toward the bow, the first number of an outline is its height (z) and the second its breadth (x). So "width" below is how high the body is, and "height" how broad.

    add_section_loft { "spec": { "axis": "y", "sections": [{ "profile": { "ellipse": { "width": 6, "height": 10, "segments": 16 } }, "at": -40 }, { "profile": { "ellipse": { "width": 9, "height": 16, "segments": 16 } }, "at": 0 }, { "profile": { "ellipse": { "width": 2, "height": 4, "segments": 16 } }, "at": 45 }] } }

- Give every section the same number of points, in the same order, or the sides twist.
- Put a section where the shape changes, and none where it runs straight.
- A profile can also be a rounded rectangle, a smooth curve, half a shape to mirror, or plain points; tool_help has the rest.
- Change a loft with the same call and "opts": { "replace": 1 }: it keeps its name, twin, smoothing and cuts.

When a section must lean, a form must be hollow or have a pocket, or a corner needs a true radius, use add_loft_by_corners.

A plain solid, such as a cylinder for a pipe, from its base:

    add_part_of_type { "type": "Hull", "geom": { "faces": { "shapes": [{ "shape": "cylinder", "args": [[0, 0, 0], 2, 12, 16] }] } } }

Hull parts stop people and shots and give the ship its volume. Mesh parts are only seen, and must stay inside the hull (mesh-outside-hull blocks Finalize): outside it use Hull, or Window for canopies. Close every body: gaps cost volume.

Keep the origin [0, 0, 0] inside the hull, best near its middle. The game takes it as the ship's center of gravity and refuses a ship without it.

## Prove the first piece
The game draws one side of each face, and a copy copies the fault. After the first piece, and after a script or import:

    render_view { "display": "face_orientation" }

Red is a face's back. Mend any seen from outside before you copy the piece.

## Two sides alike
Build one half, and have the other follow:

    keep_symmetric { "part": 1, "on": true }

From then on every edit keeps both halves alike. For a pair of separate parts (two pods), keep_on_both_sides gives one a twin that follows it:

    keep_on_both_sides { "part": 2, "on": true }

duplicate_linked makes a copy that changes with the first, copy_parts_to_point copies that do not. name_part names each form for you and the user; a script finds it with api.partsNamed.

## Judge it
After each form, four views in one picture:

    render_view { "views": ["top", "left", "front", "three-quarter"] }

With drawings, score the outline at the size agreed:

    compare_with_reference { "from_planes": true }

- A thin even red edge is the drawing's soft edge. Thick red is hull missing; blue is hull too much.
- Stop when a round no longer raises the scores.

## Before you call it done
A high outline score proves nothing about what lies inside the outline. Look at each join the answer names, and at one section where parts meet:

    render_view { "join": { "parts": [1, 2] } }
    render_view { "section": { "y": 0 } }

A join is shown close, 20 ft high or so. For a wider look, say how high: "join": { "parts": [1, 2], "height_ft": 120 }.

What the references don't show, ask the user; don't guess. highlight marks parts in a picture. In the app, view "window" shows what the user sees, get_selection what they picked.

After each large change, test the entrances and bridge (anchor-entry-and-cockpit).

## Say what air it can stand
Streamlining is set on the ship, not by its shape. Unstreamlined, it is destroyed within seconds in very dense air. Water needs Sea Surface or Submersible. Each step adds mass:

    set_design_properties { "patch": { "streamlining": "Atmospheric" } }
`,
    checks: [
      'Every loft has the same number of points in each section, and no side twists.',
      'Every big form is there, as its own named part, and the user has agreed to them in the top, side, front and angled views.',
      'face_orientation shows no red on the outside, check lists no piece-inside-out, and find_shape_faults lists nothing about faces lit from behind.',
      'Every join the answers name has been looked at, and one section where parts meet.',
      'measure gives the length, width and height that were agreed.',
      'The entrances and the bridge are still clear, and the origin is inside the hull.',
    ],
    show: [
      'The four views after each big form, beside the reference.',
      'The score for each drawing, and which form the thick red or blue belongs to.',
    ],
    source: [],
  },
  {
    id: 'hull-detail',
    title: 'Hull detail',
    summary: 'Shape the finished forms by their faces and edges: how to name a face, which tool for which change, edges and shading, joining and cutting parts, and what each triangle costs.',
    does: 'Bring the big forms to their final shape with cuts, bevels and raised or sunk detail, without breaking what is right.',
    route: 'native',
    routeWhy: 'Each hull tool makes one kind of change, relights the faces round it, and refuses what would leave slivers or holes.',
    tools: ['list_faces', 'measure_surface', 'push_pull', 'inset', 'loop_cut', 'slice_part', 'cut_part', 'list_cuts', 'change_or_remove_cut', 'bevel_edges', 'fillet_parts', 'subdivide_parts', 'conform_to_surface', 'make_canopy_window', 'bridge_openings', 'extrude_edges', 'shell_part', 'add_plates', 'deform_part', 'array_part', 'join_parts', 'separate_parts', 'join_flat_faces', 'move_elements', 'slide_elements', 'knife_cut', 'decimate_parts', 'find_shape_faults', 'get_design_summary'],
    page: `
## Name a face
Shaping tools accept spatial selectors or face numbers:
- { "faces": [14, 15] }: face numbers from list_faces (each names the whole joined face).
- { "box": [[x0, y0, z0], [x1, y1, z1]] }: every face wholly inside the box.
- { "seed": 14, "maxAngleDeg": 20 }: connected faces reached across gentle bends.
- { "like": 14, "by": "paint" | "material" | "attributes" }: faces matching paint, material or all settings.
- { "areas": [3, 4] }: body net areas by id.
- Edges: two corners ({ "a": [x, y, z], "b": [x, y, z] }) or a nearby point ({ "near": [0, 40, 6] }).

    list_faces { "part": 1, "facing": "+z" }
    push_pull { "id": 1, "region": { "box": [[-2, 10, 7], [2, 14, 9]] }, "opts": { "distance": 1.5 } }

Face numbers change whenever an edit adds, cuts or removes faces—never reuse old numbers; re-list with list_faces (use near for one face) or select with { box } / { seed }. join_flat_faces merges coplanar fragments into one face.

## Hard-surface workflow
Detail the hull skin directly instead of stacking separate lofts:
1. Inspect exact surface points, normals and faces with measure_surface, or cut outlines into flat or curved faces with knife_cut ({ project: true } projects off-surface 3D points) or loop_cut.
2. Select new faces spatially with { box } or { seed, maxAngleDeg }.
3. Frame and recess or raise panels with inset, push_pull and bevel_edges (or subdivide_parts with weighted creases).
4. Drape flush cowls, fairings or armor shells onto a hull with conform_to_surface.
5. Shape a Hull or Mesh canopy shell and convert it into a 3D Window with make_canopy_window.
6. Inspect or edit recorded cuts on a form or body with list_cuts and change_or_remove_cut (shape: null removes a step).

## Tools by change
- Surface sampling: measure_surface.
- Extrude or border faces: push_pull; inset then push_pull.
- Split topology: loop_cut (quad ring), knife_cut (custom outline, project: true for 3D points), slice_part (plane trim or chine split).
- Booleans and joins: cut_part (pocket, hole, subtract, intersect, union; union makes two parts one skin, and on a loft, form or body change_or_remove_cut takes it out again), fillet_parts (radius: "max" for largest fit), bridge_openings (tube between openings).
- Edges, shells and smoothing: bevel_edges, subdivide_parts (weighted creases), extrude_edges (lip/flange), shell_part (wall thickness), add_plates (raised plates/blocks), conform_to_surface, make_canopy_window.
- Bevels: bevel_edges takes any number of edges at once, those beside a cut or a union too, and closes every corner. A tight spot narrows only itself, an edge between two narrow corners is even, and an edge with no room stays sharp. The note names the places.
- Turned shapes with a groove (nozzle, collar): a profile with the groove in it, revolved (add_part_of_type's shape "revolve", or api.revolve in a script).
- Whole-part and element edits: deform_part (taper/twist/bend), array_part (line/radial), move_elements (with falloff for soft bulges), slide_elements (keeps flat sides flat), join_parts, separate_parts.

    bevel_edges { "id": 1, "edges": { "sharperThanDeg": 60 }, "opts": { "width": 0.4, "segments": 3 } }
    cut_part { "id": 1, "cutter": { "part": 5 }, "opts": { "mode": "hole" } }
    knife_cut { "id": 1, "cut": { "lines": [{ "points": [[-1, 10, 8], [1, 10, 8], [1, 14, 8], [-1, 14, 8], [-1, 10, 8]], "along": [0, 0, -1] }] } }

A refused edit changes nothing and says why (often the max width that fits); read it before retrying.

## Edges, detail and budget
- Edges bending over 40 degrees shade sharp; gentler bends shade smooth. Round forms need at least 10 sides. Narrow bevels catch light (3+ segments rounded, 1 chamfered); scale bevel width to the feature.
- Concentrate detail where forms meet, around openings and near walkways. Real geometry catches light from all sides; put fine hull seams on a separate thin part in texture steps, and leave a flat stretch for markings.
- Each triangle costs 171-243 bytes of the 120,000,000-byte ship limit (1,000 triangles ≈ 0.2%). Check get_design_summary after each round, and run decimate_parts before texturing to strip unneeded triangles while keeping hard edges.

## After each round
    find_shape_faults {}

Look at each join the answer names before you call the hull clean (hull-form). Fix lit-from-behind, inconsistent-winding, or collapsed faces at once. A ragged seam, thin wedges, flat bands on a round wall or a shading line name the part and the place: look there in Preview. Slivers and T-junctions cause streaks or cracks—usually from cuts just missing an edge; move cuts onto edges. Inspect from four views and close up; undo rather than patching a bad cut.
`,
    checks: [
      'find_shape_faults lists nothing that the user has not seen and accepted.',
      'The big forms still look right from the four views, and the scores against the drawings have not dropped.',
      'The triangle count is within the share agreed for the hull.',
    ],
    show: [
      'The hull close up where people will stand, and from the angle above.',
      'The triangle count and its share of the limit.',
    ],
    source: [],
  },
  {
    id: 'hull-from-blender',
    title: 'A hull from Blender or another program',
    summary: 'Only when the user would rather model elsewhere: how to set up the scene, what the game can draw, how to export, and how to bring the file in and check it.',
    does: 'Bring in a hull modeled in another program, right way round, at the right size, with nothing the game cannot draw.',
    route: 'blender',
    routeWhy: 'The user models in the program they know; Drydock reads the file, checks it, and does all that belongs to the game.',
    tools: ['import_mesh', 'render_view', 'find_shape_faults', 'measure'],
    page: `
Drydock has hull tools of its own (hull-form), and the ship is easier to keep right when it is made there. Take this way when the user has a model already or asks for it.

## In the scene
- Units metric, scale 1, z up. The bow points along +Y and starboard along +X. In Blender the Back view then shows the bow.
- The origin of the world lies inside the hull. The game takes it as the center of gravity.
- Boxes for the entrances and the bridge stand in a collection that is not rendered, so they are not exported.
- Landing gear, doors and glass are made in Drydock. Models of them can stand in for sizes, and stay out of the export.

## What the game can draw
- One side of each face. Turn on Face Orientation: the outside of the ship is all blue. A single sheet needs a back (Solidify).
- Triangles. A quad is two. A mirror doubles them, and each level of subdivision makes four times as many. A triangle costs 171 to 243 bytes of 120,000,000.
- Shading is worked out anew: an edge that bends more than 40 degrees is sharp, a gentler one smooth. Marks for sharp edges are lost, so make a hard edge with real shape, and give round things at least 10 sides.
- No normal maps, no materials but colors and pictures, no loose edges.
- After a boolean, merge by distance and dissolve what is flat, or thin triangles show as streaks.
- Apply the scale of each object before bevels and thickness.

## Export
glTF Binary (.glb): only renderable objects, +Y up, modifiers applied, UVs on, no compression (neither Draco nor Meshopt).

Or Wavefront (.obj), which keeps faces of four and more sides whole: Forward -Z, Up Y, modifiers and transforms applied, not triangulated.

Keep pieces that are separate as separate, closed meshes. Names of objects do not come through.

## Bring it in
Into a new design first, so that it can be replaced as often as needed. Ask what it would cost before anything changes:

    import_mesh { "path": "ship.glb", "unitsToFeet": 3.28083989501312, "upAxis": "y", "target": "hull", "splitComponents": true, "preview": true }

- unitsToFeet is 3.28083989501312 for meters, times the factor agreed for the size.
- target "hull" makes parts that stop people and count as volume, "mesh" parts that are only seen.
- splitComponents makes a part of each separate piece.
- creaseDeg sets another angle than 40 for sharp edges. "glow": true brings vertex colors in as glow.

Then the same without preview, and check it as if it had been made here:

    render_view { "display": "face_orientation" }
    find_shape_faults {}

Red on the outside is a piece turned inside out: turn it in the other program and import again, or import with "orient": "outward" for closed pieces. measure gives the size: compare it with the one agreed.

If the user goes on modeling, import again into a design with nothing else in it. Move on only when the shape is frozen (shape-freeze): what is added in Drydock, such as rooms and doors, is not in their file.
`,
    checks: [
      'The bow is along +y, up is +z, and the size is the one agreed.',
      'face_orientation shows no red on the outside, and find_shape_faults lists nothing the user has not accepted.',
      'The user knows that the design in Drydock is the ship from now on, and the model file is not.',
    ],
    show: [
      'The four views of the imported hull, and what it takes of the memory.',
    ],
    source: [{ file: 'docs/blender-workflow.md', heading: '1. Set up the scene' }, { file: 'docs/blender-workflow.md', heading: '6. Export' }, { file: 'docs/blender-workflow.md', heading: '7. Import' }],
  },
  {
    id: 'landing-gear',
    title: 'Landing gear',
    summary: 'Give a ship that lands the legs it stands on: model them landed, make them one gear whose pieces fold on hinges and slides, and check that it stands level and leaves the ways out free. Skip it for a ship that never lands.',
    does: "Make gear that holds the ship at the right height, folds into the hull, and does not stand in anybody's way.",
    route: 'native',
    routeWhy: 'Drydock makes every state between landed and flying from the hinges and slides you name, and its checks look at both poses.',
    tools: ['preview_gear', 'find_hinge_line', 'make_gear', 'gear_info', 'set_gear_motion', 'take_gear_apart', 'put_back_gear', 'mirror_gear', 'set_door_or_gear_state', 'render_view', 'check'],
    page: `
## What the game does with gear
- A landed ship rests on the lowest point of its hull and its gear, and stays level. So the longest leg carries it, and every other leg must be as long, or it hangs in the air.
- The height of the feet decides the height of every sill. Crew board on foot only where the sill is at most 6.56 ft over the ground.
- Gear blocks people by its outline, 2 ft wider on every side than it looks. One part with several legs also blocks the space between them. So keep legs away from entrances, ramps and ladders, and make legs that stand far apart separate gears.
- The game shows the gear by stored states: landed, up to nine steps, flying. Each costs its triangles.
- Gear is no hull: Hull parts that become gear no longer count for the hull volume.

## Model it landed
Ask how the ship should stand: how high, on how many feet, and where the legs go when it flies. Look for room in the hull for them; a leg that goes nowhere has to pass through a wall.

Make each thing that moves by itself a Mesh part of its own, in the place where it is when the ship has landed: leg, foot, cover. A cover may be modeled shut, as it is in flight.

## Say how it folds
First what it would do, then the line of each hinge, from an edge or two corners of the part:

    preview_gear { "ids": [40, 41, 42] }
    find_hinge_line { "part": 40, "points": [[6, -10, 2], [6, -8, 2]] }

Then make it. Time runs from 0, landed, to 1, flying:

    make_gear { "ids": [40, 41, 42], "spec": { "pieces": [{ "piece": 40, "name": "leg", "moves": [{ "kind": "hinge", "at": [6, -10, 2], "axis": [0, 1, 0], "angleDeg": 90, "go": [0.3, 0.7] }] }, { "piece": 41, "name": "foot", "on": 40 }, { "piece": 42, "name": "cover", "modeled": "flying", "moves": [{ "kind": "slide", "by": [4, 0, 0], "go": [0, 0.3], "back": [0.7, 1] }] }] } }

- In make_gear a piece is named by its part. Later it goes by its key, which gear_info gives.
- "on" makes a piece ride on another: the foot goes where the leg goes.
- "back" is for a cover: it opens, waits while the leg passes, and shuts.
- Every place and direction is given as the gear stands landed, also for a piece modeled flying.
- The turn is counterclockwise, seen from the end that the axis points to. If it goes the wrong way, negate the axis.

Read gear_info after every change: the box round each piece, landed and flying, shows whether it ends where you meant.

    gear_info { "id": 50, "at": 0.5 }

## Look at it on its way
State 0 is landed and 10 is flying; put it back to 0 when you have looked.

    set_door_or_gear_state { "id": 50, "state": 5 }
    render_view { "view": "front" }

Look at a few steps, not only at the ends: the leg must clear its cover, and both must clear the hull.

- To change the timing or a hinge: set_gear_motion. A piece that you name keeps what you leave out, except its moves, which are given whole.
- To change a shape: take_gear_apart with what "pieces" gives the pieces as parts; model on them, then put_back_gear. The hinges stay where they were. Finalize waits until all pieces are back.
- For the other side of the ship: mirror_gear. Used again after a change, it brings that side up to date.
- Gear somebody else made has no record, only its states. gear_info says so. Ask before you change how it moves.
- To save memory, give fewer steps with "between". The gear then moves in larger jumps.

## Check the stand
check looks at the gear in both poses. Its problems all start with "gear-": the hull hangs lower than the feet, legs of unequal length, gear away from the hull in flight, a way out that is blocked, a window that is covered, a leg that goes through a wall on its way.

Then look at the entrances again. Building one with add_entrance gives the height of its sill over the ground, now that there is ground to measure from; measure gives it for a mark. If a sill is too high, shorten the legs, lower the entrance, or give it a ramp or stairs (interior-access).
`,
    checks: [
      'check shows no gear problem that the user has not accepted, and nothing is left taken out of the gear.',
      'Landed, all feet are on one level and nothing of the hull hangs lower.',
      'Every step of the way was looked at, and no piece goes through another or through the hull.',
      'Each sill has its height over the feet written down.',
    ],
    show: [
      'The ship standing on its gear, from the side and the front, with the height of each sill.',
      'The gear landed, half way and in flight.',
    ],
    source: [{ file: 'docs/guide/landing-gear.md', heading: 'Landing gear' }],
  },
  {
    id: 'shape-freeze',
    title: 'Freeze the shape',
    summary: 'Look at the hull one last time from every side, with its entrances and rooms in place, and have the user say that it is finished before any color or interior work rests on it.',
    does: 'Settle that the shape is finished, because every later step is built on it.',
    route: 'native',
    routeWhy: 'Renders, notes and scores come from the open design.',
    tools: ['render_view', 'find_shape_faults', 'check_rooms_in_hull', 'check', 'hull_volume', 'compare_with_reference', 'save_design'],
    page: `
After this step, textures are laid on the faces, rooms are cut to the walls, and systems are sized to the volume. Each change of shape then costs all of that again. So look hard now.

1. The shape, from all sides, and at the height of a person beside the ship:

    render_view { "views": ["top", "left", "front", "back", "three-quarter"] }
    render_view { "display": "face_orientation" }

Ask yourself of each view what looks invented, too thin, or flat where the reference is round. With drawings, compare_with_reference once more.

2. The surface: find_shape_faults, for what is lit from behind, collapsed or cracked, and check, for closed pieces turned inside out (piece-inside-out, which has a repair). Neither can tell which way an open sheet should look: face_orientation shows that.

3. The use: check_rooms_in_hull, for the bridge, the bays and the other rooms placed so far. Is there height for every floor that was planned? Are the entrances clear?

4. The volume: hull_volume. Compare it with what the ship must carry (ship-roles, ship-systems). This is the last cheap moment to make the hull larger. If a drive or a hold will not fit, say so now.

5. The rest of check, for the hull alone. Problems about rooms, crew and systems belong to later steps; leave them.

Show the user the views, the size and the volume, and ask in plain words: "Is the shape finished? After this, a change to it means doing work twice." Small changes stay possible. Panel lines follow the hull when it is bent, rooms can be resized, and unwrapping can be done again on a few faces.

With a yes, save twice: under a name that says so, the point to come back to, then under the ship's own name again. A save makes the file it writes the design's file, so without the second call every later save would write over that point.

    save_design { "path": "Ship shape.SoH" }
    save_design { "path": "Ship.SoH" }

Give the ship's own path in the second call. The app asks the user there whether to save over that file: tell them beforehand that it is their ship, and that yes is right. To come back to the shape, open_design the first file, then save it at once under another name.
`,
    checks: [
      'The user has said that the shape is finished.',
      "The shape is saved in a file of its own, and the last save was to the ship's own file.",
      "find_shape_faults and the hull's part of check show nothing they have not accepted.",
      'The volume is enough for what the ship must carry, or the user has chosen what to leave out.',
    ],
    show: [
      'The five views, the size, the hull volume and the triangle count.',
    ],
    source: [],
  },
  {
    id: 'texture-brief',
    title: 'Texture: read what is wanted',
    summary: 'To give a finished ship or object its surface, start here. From the references and the user: the materials, how they differ, where the eye goes, how used it is, from where and in what light it is seen. What to ask when there is nothing.',
    does: 'Write down what the surface has to show before any color is set: the materials, what tells them apart, where the eye goes, how used the thing is, and where it is seen from. The user decides how it looks. This page is how to find that out and keep it.',
    route: 'native',
    routeWhy: 'Reading references and asking the user needs no tool but the renders.',
    tools: ['render_view', 'list_parts'],
    page: `
The shape is finished (shape-freeze) before this starts: a shape change after paint means the paint is done again. The pages from here on are one procedure, in order: texture-brief, face-colour, texture-carriers, texture-uvs, texture-picture (with texture-sheets and texture-script), texture-finish, texture-judge.

## What to find out
Read every reference and every word the user gave, and write the brief as a short list. It is the measure for all later pages, so the user reads it and agrees before you go on.
1. The materials. Name each one and the parts or faces it is on (list_parts, and a render_view to point at). A thing of one material is rare: look for what is held, sat on, walked on, looked through, bolted on.
2. How they differ. For each pair of neighbors, say what tells them apart: color, how much the color varies, how fine or coarse the surface pattern is, how much it shines. Two neighbors that differ in nothing will read as one, so find the difference in the references or ask.
3. Where the eye goes. Which one or two places should be looked at first, and which large areas are calm. Detail everywhere is the same as detail nowhere: the calm areas are what makes the busy ones show.
4. How used. New, kept, worn or neglected, and by what: hands, feet, weather, heat, cargo. This sets how much wear there is and where (texture-picture).
5. Where it is seen from, and in what light. The nearest distance a player ordinarily sees it from, in feet, and whether that is outside, in a closed room, or in a room with sun. The distance sets the density of every texture (texture-uvs). The light decides whether shine can show at all (texture-finish).
6. What must be read: names, numbers, signs, and whether the owner's empire colors belong on it. Ask in what lettering: the user can name a font file, or take one of the two built in, a plain one and a narrow one.
7. Displays and controls: what each is for, who reads it and from how far, and which words belong on it. Their style is read from the references like everything else. Offer LCARS (colored bars with round ends) only where the references call for it.

## Reading references
- Take color from several pictures in different light, never from one. A photo's color is the material's color times that day's light. Offer the user two or three candidates for each base and let them pick.
- Take the lit parts (lamps, screens, glows) from pictures where they are on.
- When two references disagree, ask which one governs, and write it down.
- Write what you see, not what the thing is called. "Dark gray, a little blue, even, with fine lines along its length" can be drawn. "Metal" cannot.

## When there is nothing to go on
Ask, in a few plain questions, and draw nothing until they are answered:
- What is it made of, part by part?
- New or used? By whom, and for what?
- What should someone notice first?
- Plain or busy? Is there something it should remind them of? (A description is enough; you copy no other design.)
- Where will players stand when they see it?
Do not fill a gap with a look of your own. When the user has no wish for some part, show two or three flat-color candidates on the thing itself (face-colour) and let them choose. Two users who ask for different things must get different things.

## Keep it
Say the brief back as the list above. Later pages ask of it: is this material in the brief, does this wear have its cause there, is this the distance it named. A new wish from the user changes the brief first, and then the work.
`,
    checks: [
      'The brief names every material and where it is, and says for each pair of neighbors what tells them apart.',
      'It names where the eye goes, how used the thing is and by what, the nearest ordinary viewing distance in feet, and the light it is seen in.',
      'Each base color was chosen by the user from candidates, or is theirs.',
      'The user has read the brief and agreed to it.',
    ],
    show: ['The brief, as a list.', 'A render of the bare shape with the materials pointed out.'],
    source: [{ file: 'docs/texturing.md', heading: '1. Write the brief' }],
  },
  {
    id: 'face-colour',
    title: 'Texture: block in the color',
    summary: 'Put each material\'s base color on its faces as flat paint and judge the whole from the distance of the brief, before any texture is planned. It is the first look, not the finished surface.',
    does: "Give every face its material's base color as flat paint, so the user sees the whole thing in its colors early and can change them cheaply. This is the first of the layers, and what comes after it is what makes the materials look like themselves.",
    route: 'native',
    routeWhy: "Paint is a face's own color, set with paint_faces. No picture is involved.",
    tools: ['paint_faces', 'list_faces', 'apply_look', 'render_view'],
    page: `
## Why first
A flat color on a face needs no UVs, survives small shape edits, and is changed in one call. So the questions that are cheap to answer now are answered now: are the bases right, do neighbors differ enough, does the eye go where the brief says. Answer them before any picture exists.

It is not the surface. A thing left at this stage is all one smooth plastic, because color is one of five things a material is known by (texture-picture). Do not stop here, and do not count it a gain that flat paint uses no texture slot: the slots are there to be used (texture-carriers).

## How
Paint is a color with an alpha, each from 0 to 65535 (multiply 0 to 255 by 257). The alpha is how much the paint covers the face's texture: 65535 covers it wholly.

    paint_faces { "faces": [{ "part": 12, "faces": [0, 1, 4] }], "patch": { "paint": { "spec": 1, "a": 65535, "r": 30840, "g": 30840, "b": 30840, "pad": 0 } } }

- list_faces { "part": 12 } gives the face numbers, with size and the way each looks. A whole part is { "part": 12 }.
- Faces that already show a texture take apply_look { "faces": [{ "part": 12 }], "look": "flat colour" } first, so the paint shows plainly.
- For faces that should take the colors of the owner's empire in the game, set "colorTheme" in the patch in place of a color of your own: 0 to 2 are the exterior's primary, secondary and tertiary, 3 to 5 the interior's. Ask the user; a themed face changes color with its owner.
- Set no shine and no glow yet (texture-finish), and paint no shade: a face is one even color.

## Judge it
Render from the distance of the brief, from the side people come from, and once from much farther (render_view with a camera, as texture-judge shows).
- Can each material be pointed at? If two neighbors merge from far off, move them apart in light and dark first, in hue second. Light and dark is what still reads at a distance.
- Does the eye go where the brief says? The strongest contrast on the thing draws it. If that is somewhere else, lower it there.
- Are the large areas calm? They should be.
Show the user, change what they ask, and go on when they agree.

## What becomes of the paint
When a face gets a texture later, paint at full alpha would hide it. Then either clear the paint ("paint": null), or keep it at a low alpha as a tint: the same texture with a slightly different tint from panel to panel breaks a repeat and costs nothing (texture-picture). Small faces that will never hold more than a texel or two of a texture can keep their flat paint for good.
`,
    checks: [
      'Every face has the base color of its material, with no shade painted in.',
      'From the distance of the brief and from far off, a render shows each material apart from its neighbors.',
      'The user has seen it and agreed to the colors.',
    ],
    show: ['Renders from the distance of the brief and from far off, with each color and the faces it is on.'],
    source: [{ file: 'docs/texturing.md', heading: '2. Block in the color' }],
  },
  {
    id: 'texture-carriers',
    title: 'Texture: what carries what',
    summary: 'What carries each material and feature: geometry, paint, a repeating texture, a trim sheet, a painted sheet, marks, panel lines, displays, finish. What each gives and costs, and when a slot is well spent.',
    does: 'Make the plan: for every material and feature of the brief, the carrier that shows it at its distance for the least cost. The plan is a short table the user sees before any UV is laid.',
    route: 'native',
    routeWhy: 'Every carrier is made with Drydock\'s own tools, and palette_report and memory_breakdown give the costs.',
    tools: ['palette_report', 'memory_breakdown', 'draw_picture', 'pack_palette', 'atlas_textures', 'set_trim_sheet', 'add_lettering', 'place_decal', 'add_panel_lines', 'add_screen', 'make_ship_light'],
    page: `
## The budget
A design has 15 texture slots, 120,000,000 bytes of memory and 14,000,000 bytes compressed, for everything in it. A picture costs its pixels times its depth: 1 byte a pixel stored indexed (256 colors, the default), an eighth of that at 1 bit (two colors), 4 bytes in full color. A picture is 1 to 2048 pixels a side, in any shape.
- 256 x 256 indexed: 65,536 bytes. 1024 x 1024: 1,048,576. 2048 x 2048: 4,194,304, which is 3.5% of the memory.
- A long thin thing takes a long thin picture: 1024 x 64 costs a sixteenth of the square.
- Noisy pictures compress badly, and press on the compressed limit first.
palette_report lists the slots and textures; memory_breakdown gives the design's figures. Slot 1 shows the hull material until it is given a picture.

A slot is there to be used: a free one at the end is no gain. Spend it when it lets a material be told from its neighbors at the brief's distance and nothing cheaper does. Hold back only for what the rest of the ship still needs.

## The carriers
- Geometry: for whatever changes the outline or catches the light at the brief's distance (steps, frames, handles, deep gaps). It costs triangles, about 200 bytes each. Do not model what is flatter than a texel is wide.
- Paint on the face (face-colour): one even color. Right for the block-in, for faces too small to hold a picture, and as a light tint over a texture. It gives no variation, grain, joins or wear.
- A repeating texture, in a slot of its own: for a material that covers much area and whose grain is too fine for a sheet. Many texels a foot for few bytes; draw_picture draws one from steps and puts it on faces (texture-picture). It cannot carry anything there is only one of.
- A shared sheet: several small pictures laid once (signs, panels, patches) packed on one sheet in one slot. pack_palette { "dry_run": true } shows what a pack would do, and atlas_textures puts the looks of named textures on one new sheet.
- A trim sheet (set_trim_sheet): strips one above the other, each a material, border or rail that runs on along its length, with its own grain, lines and pattern. Many materials in one slot, for few bytes, and changed later in one place. Right for rooms, frames, edges and anything built of long pieces.
- Marks (add_lettering): names, numbers and emblems on flat hull. They stay sharp close up at an eighth of a byte a pixel, and many share a slot. place_decal lays any picture over a face in the same way.
- Panel lines (add_panel_lines): lines finer than a sheet can hold, as thin strips off the hull. All share one tiny picture in one slot, however many there are; they cost triangles.
- Displays (add_screen): lit panels with words, several on one sheet.
- A sheet painted for this one thing (texture-uvs, texture-picture): every face has its own texels. Right for what is unique: wear placed by its cause, variation over the whole thing, marks. It costs a slot and the most bytes, and its density is its pixels spread over all the faces, so fine grain does not fit on it.
- Finish and glow (texture-finish): numbers on the faces. They cost nothing and add what no picture can: the answer to light. A lamp that follows the ship's light switch is a part (make_ship_light).

## Choosing
Go down the brief. A material that covers a lot, or has fine grain: a repeating texture, with paint tints and geometry for its joins. Long pieces and edges: a trim sheet. Many small pictures: a shared sheet. The one place the eye goes, and anything with a history: a painted sheet. Most things want two or three carriers together.

Two orders of work, with the pages that tell how:
- The outside of a ship: colors (face-colour), UVs (texture-uvs), layers (texture-picture), glow (texture-finish), then marks and panel lines (texture-sheets), and a pack at the end.
- A room and what stands in it: a trim sheet, the faces laid on its strips, displays, then labels (all in texture-sheets), and a pack at the end.

Write the plan as a table: material or feature, carrier, the slot it uses, picture size and depth, bytes. Add up slots and bytes and set them against what the design has left.
`,
    checks: [
      'Every material and feature of the brief has a carrier, and no material is left as flat paint without a reason.',
      'The plan adds up: the slots it needs are free or can be freed, and its bytes fit the memory left (memory_breakdown, palette_report).',
      'The user has seen the plan.',
    ],
    show: ['The plan as a table: what, carrier, slot, picture size and depth, bytes.', 'The slots and memory in use before, and expected after.'],
    source: [{ file: 'docs/texturing.md', heading: '3. Carriers' }],
  },
  {
    id: 'texture-uvs',
    title: 'Texture: UVs and density',
    summary: 'Choose the texels a foot from the distance of the brief and hold it everywhere; where seams go; faces on a trim sheet; when sharing and mirroring shows; stretch; and the checks, with numbers.',
    does: 'Lay the faces on their pictures so that every texture has the density its distance asks for, no pattern is stretched, and no seam or shared texel shows.',
    route: 'native',
    routeWhy: 'Drydock unwraps, marks seams, packs and measures density and stretch itself.',
    tools: ['uv_islands', 'render_u_v', 'apply_texture', 'unwrap', 'seams_from_angle', 'mark_seams', 'pack_islands', 'set_texel_detail', 'set_own_texels', 'map_to_strip', 'snap_u_vs_to_strip', 'copy_to_other_side'],
    page: `
## The density
Density is texels a foot (px per foot). The right density puts about one texel on one screen pixel at the nearest ordinary view from the brief. At 1080p:
    px per foot = 1158 / distance in feet
So 232 at 5 ft (in a room), 58 at 20 ft, 23 at 50 ft (hull from the boarding ramp). More wastes bytes; less blurs.

Pick it once and hold it: mismatched neighboring densities show more than low density. Keep neighbors within 25%, giving more only to close-up hero areas and less to far or hidden faces.

Cost: area (sq ft) × (px/ft)² = texels needed. 200 sq ft at 23 px/ft is 106,000 texels (fits a 512 sheet). At 232 px/ft it is 10.8 million—use a repeating texture (texture-carriers).

## A repeating texture
Density is pixel width divided by repeat size in feet:
    apply_texture { "faces": [{ "part": 12 }], "texture": "tex-4", "size": 2 }
puts a 256 px image at 128 px/ft. Repeat height follows image aspect ratio (except projection "facing", which squares it like the game). Pre-laid UVs need "projection": "keep".

## A trim sheet
    map_to_strip { "faces": [{ "part": 12 }, { "part": 13 }], "texture": "tex-5", "strip": "tall" }
lays faces along a strip across parts—give a whole wall one row of faces at a time.
- Strip height maps across face height; beyond 25% difference it suggests a closer strip, or set "keep_proportions": true so round holes stay round.
- A closed band jumps once; lay the hidden side last in its own call so the jump lands there.
- Unwrap bent/odd shapes first, then fit islands with snap_u_vs_to_strip.

## A painted sheet
    unwrap { "faces": [{ "part": 12 }], "opts": { "method": "painting", "density": 58, "role": "kit" } }
gives each face unique texels on a new sheet, returning its texture, slot, size and achieved density. "density": "auto" targets 50 ft for hulls and 5 ft for kit/props within remaining memory. Unseen faces get 1 texel. Whole-part unwrap skips flat-color, effect and decal/panel-line faces unless "include": "all" is set beside "part".
- Put seams on sharp corners, material joins or hidden sides—not across smooth visible faces. seams_from_angle { "faces": [{ "part": 12 }], "deg": 40 } marks sharp edges; mark_seams marks chosen edges for the next unwrap.
- Mirrored faces share texels by default, halving bytes—fine unless sides differ (text reverses, stains repeat; copy_to_other_side copies read right). Give unique texels before unwrap: set_own_texels { "faces": [{ "part": 12, "faces": [7] }], "own": true }.
- set_texel_detail { "faces": [{ "part": 12, "faces": [7] }], "weight": "high" } doubles density ("low" halves it).
- pack_islands { "target": [{ "part": 12 }], "opts": { "rotate": false } } repacks without rotating islands, keeping directional grain aligned.

## Up and down
On a picture, u runs left (0) to right (1) and v runs bottom (0) to top (1); script pixel row 0 is v = 1 (texture-script).

## Check
- uv_islands { "faces": [{ "part": 12 }] } reports min/median/max px/ft, stretch (0 is none), and the 20 worst outliers. Keep density within 25% of target and stretch low.
- render_u_v { "faces": [{ "part": 12 }], "checker": true } reveals squeeze or shear against checker squares.
- render_u_v { "texture": "tex-3", "picture": true } shows island orientation for drawing grain.
`,
    checks: [
      'The density was worked out from the distance of the brief, and the user was told the figure.',
      'uv_islands shows every island within a quarter of it, but for faces marked high or low on purpose, and no island with a stretch that shows on a checker.',
      'No seam crosses a smooth face in view. Faces that must differ from their mirror image have their own texels.',
      'The slots and bytes are what the plan said (palette_report).',
    ],
    show: ['The density and what it was worked out from.', 'The UV layout over a checker.'],
    source: [{ file: 'docs/texturing.md', heading: '4. UVs and density' }],
  },
  {
    id: 'texture-picture',
    title: 'Texture: make the picture',
    summary: 'What a material is known by, and how to draw it in layers from large to small (fills, drawn pictures, masks by face and by shape); wear by its cause, and a repeat nobody can count. Trim sheets, lettering and lines: texture-sheets.',
    does: 'Draw each sheet and each repeating texture of the plan, so that every material of the brief can be told from the others at the distance it is seen from.',
    route: 'native',
    routeWhy: 'Drydock paints a texture in layers: fills, masks by face and by the shape of the ship, and pictures it draws from a list of steps. The game gets the sheet the layers make. A picture painted in another program comes in as a layer too.',
    tools: ['start_texture_layers', 'add_layer', 'set_layer', 'list_faces', 'render_view', 'render_u_v', 'draw_picture', 'tool_help'],
    page: `
## What a material is known by
A flat color gives one of five things, so cloth, metal, wood and plastic all look like the same smooth plastic. Before you draw, write a line on each, for every material:
- Base: its color in even light.
- Variation: how far the color drifts over feet of surface.
- Grain: its smallest pattern, with a size in inches and a direction (a weave, brush marks, pores, or none).
- Joins: how pieces of it meet (gaps, seams, laps, fasteners), and how far apart.
- Wear: what has happened to it, and what did it.
Two materials with the same five lines look like one: change a line until they differ. Finish (texture-finish) shows only under a sun or a lamp, so the picture carries the difference.

## Large to small, a look after each layer
A sheet is painted in layers, largest shapes first, each on its own layer. Contrast falls with size: bases differ most, grain least. After each layer, look from the distance chosen in texture-uvs (render_view draws the layers with no commit). One that does not show from there comes off.

1. Base. Start the layers, then one fill layer for each material, on its faces only:
    start_texture_layers { "texture": "tex-3" }
    add_layer { "texture": "tex-3", "layer": { "kind": "fill", "name": "base: cloth", "fill": { "rgba": [128, 128, 128, 255] }, "mask": { "faces": [{ "part": 12, "at": [[0, 0, 3], [2, 0, 3], [2, 1.5, 3], [0, 1.5, 3]] }] } } }
  A mask names a face by its corners in feet (list_faces { "part": 12, "numbers": [4, 5] } gives them). add_layer answers with the layer's id.
2. Variation and joins. draw_picture draws from a list of steps: noise, lines, threads, shapes. With px_per_ft every length is in inches, so give it the sheet's density and the picture fits the thing. With texture it becomes a new layer:
    draw_picture { "texture": "tex-3", "px_per_ft": 58, "name": "variation", "steps": [{ "kind": "noise", "size": 30, "octaves": 2, "ramp": [[0, [112, 112, 112]], [1, [144, 144, 144]]] }] }
  Then set_layer with "patch": { "blend": "overlay", "opacity": 0.3 }: gray under overlay changes only light and dark, so each base keeps its color. tool_help { "name": "draw_picture" } lists every step. With neither texture nor faces, the call only shows the picture: try there.
3. Grain. Its size in texels is its inches, times the px per foot, divided by 12. Under 2 texels it cannot be drawn on this sheet: leave it out, or give the material a repeating texture of its own (texture-carriers), which draw_picture makes when it gets faces:
    draw_picture { "width": 256, "height": 256, "px_per_ft": 128, "steps": [{ "kind": "fill", "color": [128, 128, 128] }, { "kind": "noise", "size": [6, 0.4], "color": [100, 100, 100], "opacity": 0.3 }], "faces": [{ "part": 12 }], "projection": "repeat", "name": "brushed" }
  A noise size of [6, 0.4] is streaks. The picture repeats without a seam. Projection repeat lays it at its true size; without it, faces keep the UVs they have and may show it at another. Grain follows the piece: see which way the faces lie (render_u_v) first.

## Wear by its cause
Every mark needs a cause the user could name; a new thing has almost none. A layer's mask finds the place of a cause on the shape, in feet:
- Rubbing (hands, feet, cargo) thins the coat on outer edges: { "kind": "outer-edge", "within": 0.1 }.
- Sun and heat act on what faces them: "toward": [x, y, z].
- Settling (dust, soot) lies in inner corners, low down, and on what looks up: { "kind": "inner-corner", "within": 0.4 }, { "kind": "height", "to": 0.5, "over": "floor" }, { "kind": "facing", "toward": "up" }.
    add_layer { "texture": "tex-3", "layer": { "kind": "fill", "name": "rubbed edges", "fill": { "rgba": [170, 170, 170, 255] }, "mask": { "rules": [{ "kind": "outer-edge", "within": 0.1, "sharper": 40 }], "noise": { "size": 0.3 } } } }
Rules go in order: "how": "either" adds a place, "not" takes one away. The noise breaks up the border. A rule { "kind": "faces" }, with a faces list beside rules, keeps the wear to one material.
An inner-corner mask is for what settles there, never for shade. Shade is the light's work, and the game does it: never darken a recess, an underside or the surround of raised detail to make it look deep (texture-finish).

## Lines and lettering
A line under 2 texels wide breaks into steps on a sheet: finer ones are panel lines. A text is a layer of its own that stays editable, its capitals at least 10 texels high:
    add_layer { "texture": "tex-3", "layer": { "kind": "text", "text": { "text": "12", "rect": [16, 16, 128, 32] } } }
texture-sheets has more on both.

## A repeat nobody can count
The tile has no landmark (nothing there is only one of) and is quiet at the scale of one repeat; large variation goes on the faces as paint (face-colour). Render ten repeats in one view: if you can count them, take out what the eye counts by.
`,
    checks: [
      'Every material of the brief has its five lines, and no two materials have the same five.',
      'A render from the chosen distance shows which faces are which material, and every layer shows from there.',
      'Every kind of wear has a cause the user was told. No layer darkens recesses or undersides as shade.',
    ],
    show: ['A render at the chosen distance after the bases, and one at the end.', "Each material's five lines."],
    source: [{ file: 'docs/texturing.md', heading: '5. Make the picture' }],
  },
  {
    id: 'texture-sheets',
    title: 'Texture: trim sheets, lettering, displays and lines',
    summary: 'Make a trim sheet and change it later, put lettering on the hull and on things, make displays with words on them, draw panel lines that meet, and name colors that change together. Opened from texture-carriers and texture-picture.',
    does: 'Make the things Drydock draws from a few settings. They stay editable: change the words, a height or a color later, and what shows them follows.',
    route: 'native',
    routeWhy: 'Strips, texts, displays, marks and panel lines are kept as settings, and Drydock draws them and places them on the faces.',
    tools: ['set_trim_sheet', 'map_to_strip', 'list_sheets_and_marks', 'add_layer', 'set_layer', 'add_lettering', 'set_lettering', 'place_decal', 'add_screen', 'set_screen_style', 'add_panel_lines', 'edit_panel_lines', 'design_colors'],
    page: `
## A trim sheet
One strip for each long material, border and rail of the plan, as high as the faces it will cover:
    set_trim_sheet { "name": "trim", "strips": [{ "name": "tall", "heightFt": 4, "color": { "rgba": [128, 128, 128, 255] }, "picture": { "texture": "tex-4", "widthFt": 2 }, "lines": [{ "at": 0.9 }] }, { "name": "low", "heightFt": 0.5, "color": { "rgba": [96, 96, 96, 255] }, "pattern": { "kind": "ribs", "spacingFt": 0.25, "sizeFt": 0.1 } }] }
- "picture" is the strip's grain: without it every strip is smooth and reads as plastic. It takes a repeating texture; draw_picture makes one on the very faces the strip is for (texture-picture). Its picture is copied in, so it needs no slot once the faces are on the strip.
- "lines" are joins and edges along the strip, "at" from 0 (bottom) to 1 (top). A "kind": "highlight" is a lighter edge of the material, never painted light.
- A strip has no landmark: everything on it comes again.
Then map_to_strip puts faces on each strip (texture-uvs).

To change it, name every strip in order, each with only what changes. One left out is removed:
    set_trim_sheet { "texture": "tex-5", "strips": [{ "name": "tall", "heightFt": 5 }, { "name": "low" }] }
Faces stay on their strips. list_sheets_and_marks lists what a sheet has, for this and for everything below.

## Lettering
Take the words, the lettering and the color from the brief. "font" is "sans", "lcars" (narrow) or the user's font file.
- On the hull, a mark. Try the place first:
    add_lettering { "text": "12", "at": [6, 20, 4], "height_ft": 1.5, "dry_run": true }
  It answers whether the hull is flat and free there, the largest height that fits, and where else there is room. Send it again without dry_run to make it. "mirror": { "axis": "x" } puts one on the other side that reads right. "over_bends" is for a gently curved hull; set_lettering changes the words later. For the name of the ship, its captain or its empire, take the game's own name decals, which it fills in.
- On a sheet, a layer: add_layer with kind text, as texture-picture shows. The text is as large as fits its box.
- On one face of a thing, as a label: put the picture there with place_decal { "texture": "tex-6", "faces": [{ "part": 12, "faces": [3] }] }. What is under it keeps its texture.

## Displays
Ask what the display is for, who reads it and from where. The words come from that; what you leave out is filler nobody can read.
    add_screen { "faces": [{ "part": 12, "faces": [3] }], "layout": "readoutGrid", "style": "plain", "labels": ["A", "B"], "values": ["1", "2"], "distance_ft": 4 }
- The layout has to fit the shape of the face; a refusal names those that do.
- The style is the references'. When they show displays, make a style from their colors, corners and font with set_screen_style and name it. Take "lcars" only when the references are of that kind, and "plain" when there are none.
- Put further displays on the same sheet ("sheet": "tex-7"): they share its slot.
- To change words: set_layer { "texture": "tex-7", "layer": "layer-1", "patch": { "screen": { "labels": ["C", "D"] } } }.

## Panel lines
Lines go where the references have them, or where plates would be joined: along the structure, few on calm areas. Give all lines that meet in one call, and the point where they meet to each of them:
    add_panel_lines { "points": [[[6, 0, 4], [6, 5, 4], [6, 10, 4]], [[6, 5, 4], [6, 5, 8]]], "mirror": { "axis": "x" }, "dry_run": true }
Points lie on the hull, and the line runs over its bends between them. The width comes from the ship's length; look before you change it. edit_panel_lines moves points and removes lines by the numbers list_sheets_and_marks gives, and changes the look of all of them.

## Colors that change together
design_colors { "set": { "base": [128, 128, 128] } } names a color. Give { "name": "base" } in place of rgba in fills, strips and texts, and a later design_colors with "repaint": true changes them all, with the faces painted in it. Ask before you repaint.
`,
    checks: [
      'Every strip has a height that suits its faces and a grain of its own, and list_sheets_and_marks shows what the plan says.',
      'A render shows no jump along a wall, every word reads the right way round on both sides, and no display has filler where the user expected words.',
      'Fonts, words and the style of displays are the user\'s or their references\'.',
    ],
    show: ['A render of the strips on their faces.', 'Each mark and display from the distance it is read at.'],
    source: [{ file: 'docs/texturing.md', heading: '6. Trim sheets, lettering, displays and lines' }],
  },
  {
    id: 'texture-script',
    title: 'Texture: draw a picture in a script',
    summary: 'When a script is the right way to draw, and what it has: api.drawPicture, api.tileNoise and api.pixelsPng, a picture onto a layer or as a new texture, how it fits, and the limits. Opened from texture-picture.',
    does: 'Draw in run_script what draw_picture cannot: work that repeats over many textures, pictures that depend on the design, and pixels that follow a rule of your own.',
    route: 'native',
    routeWhy: 'A script works out or asks for the pixels, and a layer or a new texture takes the PNG as it is. No file and no other program is needed.',
    tools: ['run_script', 'draw_picture', 'set_layer', 'resize_texture_layers', 'start_texture_layers', 'uv_islands'],
    page: `
## When a script is right
draw_picture (texture-picture) draws most pictures from its steps and needs no script. Write a script when:
- the same work repeats over many textures, layers or parts, and should be one undo step;
- the picture depends on the design, which the script can read (api.facesOf(design, 12), api.uvIslands);
- a pixel needs a rule the steps do not have: two noises compared, a count, a formula of your own.
If none of these holds, use draw_picture. It is shorter, and it shows the picture before anything changes.

## The three calls
- api.drawPicture({ width, height, pxPerFt, repeats, steps }) draws the same steps as the tool (here the field is pxPerFt) and answers { png, size, colors, bytes, notes }. Read notes: they say when a spacing was moved to make the picture repeat.
- api.tileNoise(width, height, cells, { seed, octaves }) gives soft gray noise, a byte a pixel, that repeats at the picture's edges. cells is how many blotches lie along the longer side, or [across, down]: few one way and many the other is streaks.
- api.pixelsPng(width, height, pixels) makes a PNG of bytes you worked out, rows from the top: one byte a pixel is gray, 3 are red, green and blue, 4 add alpha (0 is clear). A fourth argument is a palette (red, green, blue, alpha for each color); then each pixel is the number of its color.

A PNG goes on a layer with api.addLayer(texture, { kind: 'image', name, png, mask }), into a layer again with api.setLayerImage(texture, layer, png), or onto faces as a new repeating texture with api.applyTexture(faces, { png, name, repeats: true }, { size, projection: 'repeat' }).

## A rule of your own
This script makes patches where two noises are both high, as alpha over one color, and puts them on a new layer of tex-3 that shows low on the walls only. The layers are 512 x 512 here; start_texture_layers told their size.

    const w = 512, h = 512, a = api.tileNoise(w, h, 5, { seed: 3 }), b = api.tileNoise(w, h, 40, { seed: 4, octaves: 2 });
    const px = new Uint8Array(w * h * 4);
    for (let i = 0; i < w * h; i++) {
      const both = Math.min(a[i], b[i]);
      px[i * 4] = 96; px[i * 4 + 1] = 92; px[i * 4 + 2] = 84;
      px[i * 4 + 3] = both > 150 ? 255 : both > 120 ? (both - 120) * 8.5 : 0;
    }
    api.addLayer('tex-3', { kind: 'image', name: 'settled', png: api.pixelsPng(w, h, px), mask: { rules: [{ kind: 'height', to: 1, over: 'floor' }] } });
    return 'drawn';

run_script takes { "code": "...", "description": "settled dust, low on the walls" }. Layers are numbered as they are made: start_texture_layers leaves layer-1 and layer-2, so the first one added is layer-3.

## The same work many times
    for (const t of ['tex-3', 'tex-4', 'tex-5']) {
      const p = api.drawPicture({ width: 512, height: 512, pxPerFt: 58, steps: [{ kind: 'noise', size: 30, ramp: [[0, [112, 112, 112]], [1, [144, 144, 144]]] }] });
      api.addLayer(t, { kind: 'image', name: 'variation', png: p.png, fit: 'resample' });
    }
Blend and opacity are set afterwards, with set_layer or api.setLayer(texture, layer, { blend: 'overlay', opacity: 0.3 }).

## It has to fit
- On a layer, a picture must be the layers' size, unless fit is given: 'resample' stretches it, 'middle' keeps its pixels, centered. Stretch only soft variation: anything with an edge in it blurs. resize_texture_layers { "texture": "tex-3", "size": [512, 512] } changes the layers' size.
- Lengths are true only when pxPerFt is the density the faces really have (uv_islands gives it, texture-uvs).
- A new repeating texture is at its true size when size is its width in pixels over its px per foot, and projection is 'repeat'. Faces that keep older UVs show it at whatever size those give.
- On a picture v runs up, and a script's rows run down: row 0 is the top.

## Limits
- The script's own work has 1 second and 64 MB. The time drawPicture takes does not count, so let it and tileNoise make the pixels, and loop yourself only to combine. A loop of your own over every pixel of a large picture may not finish: make the picture smaller, or do less for each pixel.
- One tileNoise call gives at most 512 x 512 pixels, and a run 1,048,576 in all. A run's drawPicture pictures come to 20 times 1024 x 1024 pixels times steps.
- One call takes 8 MB of bytes, a run 32 MB.
- A refused edit throws and is not made; a script that throws changes nothing.
`,
    checks: [
      'draw_picture could not have done it, and the user was told why a script was used.',
      'The script ran without an error, and its layer or texture shows in a render at its true size.',
      'Nothing that was stretched has an edge in it.',
    ],
    show: [],
    source: [{ file: 'docs/texturing.md', heading: '5. Make the picture' }],
  },
  {
    id: 'texture-finish',
    title: 'Texture: finish, light and glass',
    summary: "What the game's light does with a face: shine and reflectivity, self-illumination, glow, opacity and cut-outs, and why a room changes all of it. What a picture must never hold: shade, shadows, highlights.",
    does: 'Set how each material answers light, face by face, and keep out of the pictures everything the light does by itself.',
    route: 'native',
    routeWhy: 'Finish is numbers on faces and corners, set with paint_faces and set_corner_glow, and render_view lights the result as the game does.',
    tools: ['paint_faces', 'set_corner_glow', 'apply_look', 'set_system_effect', 'make_ship_light', 'render_view', 'list_parts'],
    page: `
## What the light does
For every face the game adds up three things, caps the sum at full light, and multiplies the picture by it:
- Ambient light, by the way the face looks: all of it looking up, half on a wall, none looking straight down.
- Light from suns and lamps, by how squarely it falls on the face.
- A highlight from those same suns and lamps.
Three things follow.
1. A picture's color is the most a face can ever show. Light only takes away. So draw every base as it is in full even light.
2. Painted shade is multiplied by the game's own, and stays when the light moves. It reads as dirt round every raised part. So no picture holds shade: no darkened recesses or undersides, no dark surround of raised detail, no cast shadows, no painted highlights. The cause of a dark place may be drawn (soot, a stain: texture-picture); the lack of light may not.
3. The underside of anything, and a ceiling, get no ambient light, and in a room no sun either. They come out near black however light the picture is. The cure is self-illumination, below.

## Shine
Two numbers make the highlight. shine is how tight it is: under 1 there is none, 4 to 10 is a broad sheen, 30 to 100 a small hard glint. reflectivity is how strong it is, from 0 to 1.

    paint_faces { "faces": [{ "part": 12, "faces": [0, 1] }], "patch": { "shine": 40, "reflectivity": 0.7 } }

Sort the materials of the brief into three kinds first: rough (no highlight), between (broad and weak) and polished (tight and strong). Rubbed places are more polished.
- A highlight needs a sun or a lamp. Outside there is one. In a room there is none, unless the room is marked sunlit: in a closed room shine does nothing at all, and the materials differ by their pictures alone.
- The highlight is multiplied by the picture too: on a dark material it is faint, and on a face already in full light it adds nothing. It shows on faces turned partly away from the light.
- With per-pixel lighting off, a client works the highlight out at the corners of a face only: a tight glint on a large face is lost.

## Light of its own
- selfIllumination, 0 to 1, lifts the face's light toward full whatever falls on it: at 1 it shows its picture at full brightness everywhere, in shadow too. Use it for what gives light and, at 0.4 to 1, for ceilings and undersides in rooms. At 1 a face has no shading left, so it is wrong for an ordinary material.
- Glow is a color added at the corners of faces, after the light: set_corner_glow { "faces": [{ "part": 12, "faces": [3] }], "glow": [255, 140, 40] }. It fades between corners, so it can make a pool of colored light on a wall. It shows little on dark texels and in a bright room.
- A display (add_screen) has 1 already.
- make_ship_light { "parts": [40], "kind": "light", "color": [255, 240, 210] } makes a lamp that goes on and off with the ship's light switch. The game shows all light lenses of a ship in one color, all beacons in one and all strobes in one; only nav lenses keep their own. If others have another color, ask the user which holds.
- apply_look gives faces a ready set: "lamp", "light strip", "glass", "animated sign", "flat colour". set_system_effect { "faces": [{ "part": 12, "faces": [3] }], "system": "maneuver" } makes faces show a ship system's effect, so a strip glows only while the drive runs.

## Glass and cut-outs
- opacity under 1 makes a face see-through and puts it among the blended faces: "opacity": 0.3 in a paint_faces patch. Panes one behind another may be drawn in the wrong order, so keep glass one layer deep. Marks have 0.99, as their soft edges blend only under 1.
- A texel whose alpha is 0 is cut out of the face, which is how a grille or a mesh is made from one flat face. On an opaque face a half-clear texel is drawn solid, so the edges of cut-outs are hard.

## In a room
A thing is lit with its room (bright, dim or dark, as the crew switch it) only when its parts are in the room's group; list_parts shows each part's group in brackets. A part outside the group is lit like the outside of the ship, whatever its finish (interior-rooms). Room light is near white and cannot be colored: warmth in a room comes from paint, pictures and glow.

## Look
render_view with "look": "preview" shows the ship under three suns with its rooms lit, and "flight" under one sun. Render both, from two sides.
`,
    checks: [
      'No picture holds shade, shadow or highlight: every layer was checked, and any picture from another program.',
      'Each material is rough, between or polished, as the brief has it, and the user was told which of these can show where the thing stands.',
      'Ceilings and undersides in rooms are not black in a render. Nothing ordinary is self-lit at 1.',
      'Things in a room are in the room\'s group.',
    ],
    show: ['The same view under two lights.', 'Which faces shine, glow or are lit of themselves, and why.'],
    source: [{ file: 'docs/texturing.md', heading: '7. Finish, light and glass' }],
  },
  {
    id: 'texture-judge',
    title: 'Texture: judge and mend',
    summary: 'Which views, distances and lights to render, a table from what is seen to its cause and its mend, and when to stop. The last texturing page; it sends work back to the page that mends it.',
    does: 'Look at the surface the way a player will, find what is wrong by what is seen, mend it at its cause, and stop when the brief is met.',
    route: 'native',
    routeWhy: 'render_view draws the design with the game\'s light and its layers as they are, and the measuring tools name the cause.',
    tools: ['render_view', 'render_u_v', 'render_texture', 'uv_islands', 'add_lettering', 'palette_report', 'memory_breakdown', 'commit_texture', 'commit_all_textures', 'save_design'],
    page: `
## What to render
A render through a camera at the brief's distance shows what a player sees. Put the eye that many feet from the thing, at the height of a head (about 5.5 feet over the floor), and look at its middle:

    render_view { "camera": { "eye": [20, -6, 5.5], "target": [0, 0, 4], "fovDeg": 50 }, "size": 1024 }

Render this set and look at each:
1. At the brief's distance, from the side people come from and from one other side.
2. At half that distance: does it fall apart into blur or steps?
3. At four times the distance: can the materials still be told apart, and can a repeat be counted?
4. Under the other light: "look": "flight" as well as "preview" (texture-finish). For a thing in a room, a render from inside the room.
5. render_u_v with "checker": true for the faces, when anything looks stretched.
render_view shows the layers without a commit.

## Seen, cause, mend
- Everything is one smooth plastic. The materials differ in base color only. Give each its variation, grain, joins and wear (texture-picture), and its kind of finish (texture-finish).
- Two materials read as one from afar. Bases too close in light and dark. Move them apart (face-colour).
- Dark smudges round raised parts or in recesses, the same under every light. Shade painted into a picture. Take that layer out (texture-finish).
- One part blurred beside a sharp one. Two densities. uv_islands names them; unwrap or pack to one (texture-uvs).
- A line in steps, or broken. It is under 2 texels wide. Make it wider, or a panel line (texture-sheets).
- A dark spot where panel lines meet. They were given apart, with two looks. Give them in one call, sharing the point where they meet.
- Letters unreadable. Under 10 texels high, or over a seam. Make them larger, or a mark.
- A mark refused. add_lettering with "dry_run": true says what is in the way, the height that fits and where there is room.
- Letters backwards, or one stain in two places. Mirror images share texels. Give the faces their own and unwrap again; copy a part with copy_to_other_side (texture-uvs).
- Round holes gone oval. A strip over faces of another height. Map again with keep_proportions, or on a nearer strip.
- A jump in a strip. The parts share no edge there, or the way round closes there. Lay the hidden side last.
- The repeats can be counted. The tile has a landmark, or too much contrast. Take it out, and vary the faces by paint (texture-picture).
- A pattern squeezed or sheared. Stretch in the UVs, or a picture that is not square laid by "facing". Unwrap again (texture-uvs).
- Grain running two ways on one piece. Islands were turned in packing. Pack with "rotate": false, or draw the grain for each island's own direction.
- A break along an edge. A seam on a smooth face. Move it to a real edge.
- Bands or speckle after a commit. The layers ask for more than the sheet's 256 colors: compare render_texture { "texture": "tex-3", "game": true } with the same call without game. Lower the contrast, or use full color, commit_texture { "texture": "tex-3", "opts": { "depth": 32 } }, at four times the bytes.
- A black ceiling or underside, shine or glow that does not show, a thing in a room lit wrongly: texture-finish has each cause.
- No dust where one part runs into another. A mask finds an inner corner only where parts lie on one another. Use a height or a faces rule there.
- Wear that ends at a straight line. The mask has no noise, or the line is the border of the layer's texture or of the mask's faces list: give the neighbor the same layer.
- Too many bytes, or no slot left. memory_breakdown and palette_report say where. Full-color sheets go to indexed, oversized ones down to their density, small pictures onto a shared sheet.
Mend the cause, then render the same view again.

## When to stop
- Someone who was not told could name each material from the brief's distance.
- Everything in the brief can be pointed at in a render, and nothing is there that the brief does not have.
- None of the faults above is seen in the set of renders.
- The last layer you added made a difference at the brief's distance. If not, take it off.
Then draw the sheets and save: commit_all_textures { } draws every sheet that is out of date, and save_design writes the design and its layers. Read the notes of both: they say which colors a sheet could not hold. Show the user the renders and the figures of memory_breakdown. The last word is theirs, and after that the game's (test-in-game).
`,
    checks: [
      'The set of renders was made and looked at: the brief\'s distance from two sides, half and four times that distance, and both lights.',
      'None of the faults of the table is seen, or the user has seen the one that stays and accepted it.',
      'Everything in the brief can be pointed at in a render.',
      'The sheets are committed and the design saved, with their notes read, and memory_breakdown is within the limits.',
    ],
    show: ['The set of renders.', 'The brief, with each line met or open.', 'Memory and slots in use.'],
    source: [{ file: 'docs/texturing.md', heading: '8. Judge the result' }],
  },
  {
    id: 'interior-rooms',
    title: 'Interior: rooms',
    summary: "Give the ship the spaces people walk in: agree which ones and at what cost, make each from a size, the hull's own inside or a model, and mend what list_rooms says is wrong.",
    does: 'Make the spaces people walk in, each a room that Drydock keeps track of, with the hidden parts the game needs.',
    route: 'native',
    routeWhy: 'The room tools make a room with its walkable space, walls, light and barriers, keep them right as the room changes, and name the mend for each problem.',
    tools: ['preview_room', 'add_room', 'add_room_from_hull', 'add_platform', 'set_room_edges', 'fit_walked_space', 'set_room_shape', 'resize_room', 'move_rooms', 'set_room', 'pull_room_wall', 'convert_room_to_shape', 'duplicate_rooms', 'array_rooms', 'take_over_room', 'list_rooms', 'fix_room', 'room_cost'],
    page: `
## What a room is to the game
- People walk inside an unseen walkable space—visible floors and walls hold nobody. Drydock creates and updates that space with the room.
- Parts grouped under a room's name take its light. Never name a room "Hull" (the game omits it).
- Every room must lie inside the Hull parts' bounding box; outside it people aren't held and rooms can vanish.
- Rooms may touch but not overlap; keep 1 ft of floor or wall between them.

## Agree before you build
Agree with the user on which spaces to model, in what order, and their share of the 120,000,000-byte triangle limit (171-243 bytes/triangle, paid again per copy). room_cost lists rooms dearest first.

Ask for the two choices add_room needs:
- walls: "plain" (Drydock draws and maintains floor/walls/ceiling) or "none" (open space for modeled walls).
- light: "Bright", "Dim" or "Dark" (changeable later in interior-light).

Build only what the room's name, note and user specify.

## Make a room
From empty space—give size or outline + height (at is floor center, ft):

    add_room { "name": "Room A", "walls": "plain", "light": "Dim", "at": [0, 20, 4], "size": [14, 10, 9] }

shape can be "round" or "dome"; outline corners are [x, y] about at (optional 3rd bulge bends the following edge).

Inside a hull—inspect from ~3 ft above the floor first:

    preview_room { "at": [0, 20, 7] }
    add_room { "name": "Room A", "walls": "none", "light": "Dim", "inside": [0, 20, 7] }

With "line": true, Drydock copies the hull's inner faces as room-lit walls.

All of one hull part's inside (a cupola, a pod), at any size. People float unless gravity is given, and nothing shows unless inner_walls is true. The room goes with the part:

    add_room_from_hull { "part": 25, "name": "Room A" }

A platform is a floor with its own gravity in such a room, or in any room that floats or whose down is another way. Give size, outline or whole_floor; at is the middle of its top. Other room tools take its name:

    add_platform { "room": "Room A", "at": [0, 20, 7], "size": [12, 8] }

From already-modeled parts—name them, then test-fit the walkable space:

    add_room { "name": "Room A", "walls": "none", "light": "Dim", "parts": [40, 41] }
    fit_walked_space { "room": "Room A", "try": true }

Run without try to apply, or use set_room_shape with an outline and height if fit is poor. For a "found" room made outside Drydock, ask before calling take_over_room.

## Change a room
Always use room tools (not transform_parts) so walkable space, doors and contents move together; hand-edited parts stay untouched:

    resize_room { "room": "Room A", "side": "front", "by": 2 }
    move_rooms { "rooms": ["Room A"], "by": [0, 4, 0], "try": true }

set_room_shape changes outline, height or scale; set_room changes name, walls, light, gravity, note and crew access. pull_room_wall pulls walls into bays/hallways, floor edges into slopes, or widens openings—run with try first and report what it makes:

    pull_room_wall { "room": "Room A", "of": "p1.1", "stretch": [-4, 4], "out": 20, "try": true }

duplicate_rooms and array_rooms copy rooms with contents (linked copies stay synchronized). convert_room_to_shape converts a room for hull tools (ask first: hallways lose path bending). Gravity defaults straight down; weightless rooms need ladders (interior-decks), and space gravity requires a suitable life support module (ship-systems).

## Read what is wrong, then mend it
list_rooms puts rooms with problems first; for one room it names the mend call or explain_problem key:

    list_rooms { "room": "Room A" }
    fix_room { "room": "Room A", "how": "refit" }

- refit: rebuild missing/bad walkable space from the room.
- fit_room: fit the room to a good walkable space.
- keep_again: let Drydock rebuild a hand-edited part.
- set_room_edges: hold people at edges, or leave them open. A platform's edges and the rim of a floor opening to space are open until held.
- cut_out: resolve overlapping rooms; thicken: thicken a thin floor slab.
- keep_aboard: prevent crew being left behind in flight.

replace_theirs and replace_walked discard external geometry—ask the user first.
`,
    checks: [
      'list_rooms shows no problem that the user has not accepted.',
      'Each room the user asked for is there, with the walls and light they chose, inside the box of the hull.',
      'No room made outside Drydock was taken over without a yes.',
      'room_cost shows the interior within the agreed share.',
    ],
    show: [
      'Each floor from above (render_view with view "top" and cut_height), and each room from inside, with a camera at eye height.',
      'What each room costs, and what is left of the share.',
    ],
    source: [],
  },
  {
    id: 'interior-decks',
    title: 'Interior: floors and the ways between them',
    summary: 'Put rooms at common heights, and join floors with stairs, ladders, ramps and lifts, so that crew never depend on a lift. Skip it for a ship with one floor.',
    does: "Set the ship's floors at heights that fit, and give people a way between them that works when a lift does not.",
    route: 'native',
    routeWhy: "The game knows floors by their heights alone, and add_steps and add_lift make each way with the holes, doors and paths it needs.",
    tools: ['list_rooms', 'move_rooms', 'add_steps', 'add_lift', 'set_lift', 'set_room', 'check_crew_route', 'render_view'],
    page: `
## Floors
A floor is a height that rooms share. list_rooms gives the height of each room's floor.

- A floor needs three heights: the headroom, the slab under it (1 ft or more, or the game can see through it), and room for whatever is modeled in the ceiling. Set the floor heights before you furnish: move_rooms moves the rooms of a floor together, but what joins them to other floors has to follow.
- render_view { "view": "top", "cut_height": 15 } shows one floor from above: cut about 5 ft over it.

A room whose down turns round a line, a point or a curve is cut into patches. Each patch is one more walked part for the game to test, and crew find their way badly over many of them: past 24, a room starts with crew kept out. add_room with up makes a room that leans; set_room gravity says where its down goes.

## Choose the way
- Stairs or a ramp, where crew go often. They need length: past 45 degrees the answer says they are too steep.
- A ladder, for small spaces, weightless shafts and a second way.
- From a platform, any of the three carries gravity of its own.
- A lift, for players and many floors. After each move it stands still for 10 seconds, and all lifts of the ship share that wait.

Give crew stairs or a ladder between every two floors they use. A lift alone fails them: somebody standing in one of its doorways holds it, and a second lift moves nobody faster, since they share the wait.

## Make it
add_steps joins two rooms, or two levels of one room. Both places are on the floor, in feet. Plain floors and ceilings are cut for it; a modeled floor you cut yourself where the answer says so.

    add_steps { "kind": "stairs", "from": "Room A", "from_at": [0, 10, 0], "to": "Room B", "to_at": [0, 22, 10] }

kind is "stairs", "ladder" or "ramp". An opening in a floor is a hatch: people use it only with a ladder through it.

add_lift takes two stops or more. at is the middle of the car's floor, just behind a wall of the room; the door goes in that wall.

    add_lift { "stops": [{ "room": "Room A", "at": [0, 14, 0] }, { "room": "Room B", "at": [0, 14, 10] }] }

The car moves from stop to stop at once, so nothing is needed between the stops. list_rooms with one of its rooms gives a lift's stops as set_lift takes them; give all of them back to add or move one. Stops take the names of their rooms. A lift is for players unless crew is true. Leave it so where crew can walk. set_lift { "link": "link-4", "crew": true } is for floors that crew cannot reach any other way; tell the user what it means. A car less than 2 ft deep leaves crew standing in the doorway, which holds the lift.

## Weightless spaces
Crew cannot move up or down in a weightless room, except on a ladder. In a weightless shaft:
- Put a ladder along its full height.
- Let both ends of the ladder stand in rooms with gravity.
- Keep the shaft about 6 ft wide or less, so that a person floating in it can still reach the ladder.

    set_room { "room": "Shaft", "gravity": { "down": "none" } }

## Prove it
Crew walk on paths, which the crew step lays (interior-crew). Once they are laid, walk each floor to the next:

    check_crew_route { "from": { "room": "Room A" }, "to": { "room": "Room B" } }

The answer says whether crew get there on foot or by which lift, and where the way breaks if they do not. list_rooms names each lift that crew depend on, with how many berths and stations need it.
`,
    checks: [
      'Every two floors that crew use are joined by stairs, a ramp or a ladder, or the user knows that crew depend on a lift there.',
      'Floors have 1 ft of slab between them, and no room is at another height by accident.',
      'Each weightless space that crew cross has a ladder from end to end.',
      'list_rooms shows no joint that has come apart.',
    ],
    show: [
      'Each floor from above, with the names of its rooms.',
      'A list of the ways between floors, each with who can use it.',
    ],
    source: [],
  },
  {
    id: 'interior-access',
    title: 'Interior: doors and ways in',
    summary: 'Join rooms by doors, openings, windows and corridors, and build the entrances people board by, with the sill measured against the ground the ship really stands on.',
    does: 'Make every way through the ship and into it work, for players and crew.',
    route: 'native',
    routeWhy: 'join_rooms and add_entrance make a door with its switches, doorway and path in one step and cut the walls, and check tests each as the game does.',
    tools: ['join_rooms', 'add_corridor', 'set_room_joint', 'rejoin_rooms', 'add_entrance', 'place_prop', 'set_part_settings', 'set_door_or_gear_state', 'check', 'list_rooms'],
    page: `
## Join two rooms
Two rooms that touch let nobody through until they are joined. join_rooms cuts the walls and adds what the game needs: the doorway, the crew path and a switch on each side.

    join_rooms { "from": "Room A", "to": "Room B", "by": "door" }
    join_rooms { "from": "Room A", "to": "Room C", "by": "corridor" }

To space without a door, as an open bay has: interior-bays.

- by is "door", "opening", "window" or "corridor". to may be "outside". No tool puts in a door that was not asked for: a corridor opens into its rooms, and set_room_joint with door true or false puts a door into an opening or takes it out. So ask the user where they want doors.
- To the outside, outer gives the shape the opening has at the hull. The shaft between the two is made again when the hull is reshaped.
- It goes in the middle of the wall they share, unless at says where, on the floor in that wall.
- Left alone, a door inside is 38 by 80 in and one to the outside 40 by 80 in: sizes proven in play. Keep passages at least 42 in wide. People catch on less.
- If the answer says a wall is not cut, cut it yourself (cut_part), or the door opens onto a wall.
- A window to the outside makes a room sunlit, and a new room without one is not (interior-light).
- add_corridor lays a corridor along points of your choice. Crew stop at every turn, so give it few corners.

A door the user keeps in their prop library is placed whole with place_prop; list_rooms then tells whether both rooms have it.

Joints have keys. list_rooms with a room lists them with their place and size; set_room_joint moves or resizes one. When a room moves, corridors stretch, and a joint that cannot follow is kept as a gap with its reason. rejoin_rooms joins it again, and "another_way": true lays a blocked corridor round what is in its way.

## How a door behaves
- An Automatic door opens when somebody comes within about 6.5 ft of one of its switches, and people can work a switch from less than about 10 ft. So the switches decide it, not the leaf. They belong on the door itself.
- A door that should stay shut to people walking past is a Standard one, which opens only by hand:

    set_part_settings { "id": 12, "values": { "door_access": 1 } }

- To keep people out of a room, lock its door: the setting "door_locked", true. A room's own setting for who may enter stops nobody at the door. Crew and troops open locked doors; passengers do not.
- A shut door is solid. A barrier tied to a door is not: it stops nobody, open or shut.
- A door stays open while somebody stands in its doorway, so nothing that people use belongs there.

## Ways into the ship
Mark each entrance as soon as its place is known. A mark is kept in the design, adds no parts, and moves with its room.

    add_entrance { "room": "Room A", "at": [6, 20, 0], "mark_only": true }
    add_entrance { "link": "link-7", "way_down": "ramp" }

The second call builds it, with the key the first one gave. at is the middle of the sill. way_down is "none", "ladder", "ramp" or "stairs".

- The ground is where the landing gear's feet stand, not the designer's grid. Put the gear in first (landing-gear). The answer then gives the drop from the sill, and says whether something is in the way.
- For crew to board on foot, the sill is at most 6.56 ft (2 m) over the ground.
- "with_gear": true makes a ladder that is there only while the gear is down. A ramp or stairs come with the door: land, put the gear down, then open it.
- Players walk ramps. Whether crew come up a ramp from the ground has not been proven in the game, so do not promise it. Most boarding goes by transporter.
- The transporter needs somebody at its station. So give every ship at least one entrance that a person outside can open and walk through with nobody aboard.
- An entrance in an old ship that has only a ramp or a stair modeled into its door: add_boarding_ramp and add_ramp_path lay the floor and the path over it.

A bay for smaller ships is an entrance too, with more to it: interior-bays.

## Look at both states
Set a door to 10 (Open), look, and set it back to 0 (Closed):

    set_door_or_gear_state { "id": 12, "state": 10 }

The leaf must not swing or slide through a wall, a station or another door. check tests this, and also whether crew can work the switches.
`,
    checks: [
      'check shows no warning on a door, an entrance or a ramp that the user has not accepted.',
      'Every room can be left: the game puts some passengers and boarders in a room at random.',
      'Every entrance has its sill measured with the landing gear in place, and at least one can be used with nobody aboard.',
      'No joint is left apart, unless it is a gap the user wants.',
    ],
    show: [
      'Each entrance from outside, open and shut, with the height of its sill.',
      'A list of doors that are locked, by hand only, or for show, so the user can object.',
    ],
    source: [],
  },
  {
    id: 'interior-bays',
    title: 'Interior: bays and holds',
    summary: 'Hangars that ships fly into, places for vehicles, launchers and runways, and the rooms where people open the hold and other stores. Skip what the ship does not carry.',
    does: 'Make the places where ships and vehicles come aboard, and give people a room from which to open each store.',
    route: 'native',
    routeWhy: 'add_entrance makes a hangar door that opens from the cockpit, join_rooms an open bay without a door, try_ship_in_room tests a craft against the room, and set_room opens a store.',
    tools: ['add_entrance', 'join_rooms', 'try_ship_in_room', 'add_station_or_berth', 'set_firing_point', 'set_room'],
    page: `
## How a ship comes aboard
The game follows one point of the arriving ship, its pivot. The ship is aboard when that point goes from outside the hull to a place inside it with nothing solid on the line between. It then stands on its own gear on the floor of the room it is in, and is carried along.

Three things follow:
- The game never compares the ship's size with the door or the bay. Wings go through walls. Whether it fits to the eye is yours to check.
- The bay is a room, inside the hull.
- It rests in place only while the carrier has gravity: a gravity life support module, or an atmosphere.

## Build it
Ask which ships or vehicles it must take. Plan the bay round the largest of them, before the hull closes round it.

1. Make the bay as a room (interior-rooms).
2. Try the craft in it. One of file (a design file), size or vehicle:

    try_ship_in_room { "room": "Bay", "file": "Shuttle.SoH" }
    try_ship_in_room { "room": "Bay", "size": [30, 45, 14] }

try_ship_in_room tries places all over the floor and gives the nearest to the opening that works, with the way in, or why none does.

The answer gives two verdicts. The game's rule is about the pivot alone. Drydock's rule is the whole hull with 1 ft to spare, at rest and all the way in, with the tightest place. Work to the second.

3. Build the door as an entrance with an outline as large as the way in needs:

    add_entrance { "room": "Bay", "at": [0, -40, 0], "facing": [0, 1, 0], "outline": [[-18, 0], [18, 0], [18, 16], [-18, 16]], "way_down": "none", "hangar": "ships" }

at is the middle of the sill, facing points into the ship, and the outline stands on the sill. hangar is "ships" or "ships_and_vehicles". It lets the door answer the pilot's Door Remote, from inside the bay as well.

4. Try the craft again, now with the door.

Tell the user how it is flown: the pilot presses Door Remote before flying in. It works the nearest such door, within 1500 ft of the ship, and a second press shuts it. The door does not open by itself for a ship. A raised shield throws back a craft that comes in fast.

## A bay without a door
join_rooms opens a bay to space:

    join_rooms { "from": "Bay", "to": "outside", "by": "opening", "at": [0, 0, -40], "width": 55, "height": 120 }

at may lie in a wall, on a floor or on a ceiling (in says which, where a wall is near), and shape gives any outline, seen from above in a floor or a ceiling. The bay keeps its air: the game lets air out only through open hull doors. Its rim is open: with hold true an unseen barrier 6 ft high stands round a rim in a floor, or across the foot of an opening in a wall, so nobody steps off. The game moves a ship by its pivot alone, so a ship comes up through the middle, goes over the barrier, aside and down.

## Vehicles
- parking holds one vehicle of the spot's kind. The game takes a vehicle to the nearest spot of its kind within 7 m (23 ft), if its middle is from 0 to 3.5 m over the spot. So put spots near where vehicles come to a stop. A room has to be over each spot.
- launcher: throws a small craft out along a line. That line must run through one door only, and each launcher needs a door of its own: the game opens a door for one launcher.
- runway: brings a craft aboard to a free spot of its kind. No door is needed, but a spot is.

One call makes all three. type names the kind of spot; leave it out, and the refusal lists the kinds.

    add_station_or_berth { "room": "Bay", "kind": "launcher", "at": [0, 10, 1], "facing_deg": 90 }

facing_deg is 0 along the ship's +x and 90 along +y, the bow.

## Firing point
A bay's shots start at its fire control station unless moved. Put the point on what should fire, such as a crystal:

    set_firing_point { "station": 72, "at": [0, 90, 4], "part": 31 }

## Stores
Volume alone does not let anybody reach the hold. A person opens it while standing in a room that is set to it:

    set_room { "room": "Room A", "store": "Hold" }

- A room opens one store: Hold, Vehicle Bay, Armory, Pantry, Pharmacy, Wardrobe, Fuel Coupling, Bar or Feeder.
- "Vehicle Bay" shows vehicles, not cargo. A ship that carries both needs two rooms.
- Any room that people can walk into will do. It needs no crates.
- The hold's volume is set in ship-systems.
`,
    checks: [
      "Every craft the bay is for has been tried with the door in place, and Drydock's rule says clear, or the user has accepted where it is not.",
      "The bay has a hangar door or is open to space, and check shows nothing on it, its launchers or parking spots.",
      'Every store the ship has volume for can be opened from a room people reach (no hold-no-access note).',
    ],
    show: [
      'The bay with its door open, from outside and from inside.',
      'For each craft tried, both verdicts and the tightest place.',
      'Which room opens which store.',
    ],
    source: [],
  },
  {
    id: 'interior-contents',
    title: 'Interior: what stands in a room',
    summary: "Put furniture and fittings where they belong: the user's own props first, then models; stand, line up and repeat them, make them solid where people should be stopped, and save a room to use it again.",
    does: 'Furnish the rooms the user wants furnished, with things that stand right, stop people where they should, and are paid for once in work, not once for each room.',
    route: 'native',
    routeWhy: 'Props, saved rooms and the arranging tools place and repeat things without a matrix, and set_collision makes the barrier a thing needs.',
    tools: ['list_props', 'place_prop', 'import_mesh', 'add_part_of_type', 'place_on', 'arrange_in_room', 'set_collision', 'room_cost', 'save_room_to_library', 'place_saved_room', 'reload_library', 'list_assemblies'],
    page: `
## Before anything goes in
- Read the room's note (list_rooms with the room) and what the user said of it. A name is not an order: a room called a store may be meant empty. Ask.
- A room that holds only working parts (stations, berths, a way through) can be finished as it is.
- Look at what the user has: list_props lists the furniture, terminals, doors and rooms in their prop library. Use those first.

    list_props {}

## Where things come from
1. A prop from the library. at is the middle of its base; it takes the room it stands in.

    place_prop { "prop": "prop-3", "at": [4, 22, 4] }

A placed prop follows its library: reload_library brings a change here and keeps what was painted or shaped here. "linked": false makes plain parts that follow nothing. Edit a thing that is repeated in the library, not in each copy.

2. A model file: import_mesh with "target": "mesh" and the room's name as group. "preview": true says first what it costs. Ask for the file's unit and which axis is up if nobody said.

3. Shapes made here, as Mesh parts in the room's group, shaped with the hull's tools (hull-form):

    add_part_of_type { "type": "Mesh", "geom": { "faces": { "shapes": [{ "shape": "box", "args": [[0, 0, 0], [3, 2, 2.5]] }] } }, "opts": { "group": "Room A" } }

Group is what lights a thing: a Mesh takes a room's light only when its group is the room's name. In no group, or another, it is lit from outside the ship. Decal parts always are, so inside use a thin Mesh in the room's group, with a small gap behind it.

Make a set of pieces that share textures, and repeat it. Real sizes for what people touch: a seat 20 in high, a desk about 2.6 ft. If the ship was scaled, scale the walls and arches with it, not the chairs.

## Stand it and line it up
place_on puts things on a room's floor, ceiling or wall, or on the face of another thing, base to surface. A wall is named by its key from list_rooms.

    place_on { "ids": [51], "on": { "room": "Room A", "side": "floor" } }
    place_on { "ids": [52], "on": { "room": "Room A", "side": "p1.3" } }
    arrange_in_room { "parts": [51], "how": "row", "count": 4, "step": [3, 0, 0] }

- how is "row", "ring", "mirror", "align" or "space". What belongs to a thing comes along: its prop, or a station with its desk and seat.
- For a row, count includes the first one. step is in the room's own axes: x across, y forward. For a turned room, list_rooms says where they point.
- list_assemblies lists what counts as one thing.

Leave people their way: 42 in of clear floor where they pass, and the floor in front of each door free.

## Say what stops people
To the game a Mesh is a picture: people walk through it. Decide it for each kind of thing.

    set_collision { "parts": [51, 52], "how": "block" }

- "block": one unseen box. For a table, a crate, a bed.
- "shape": a few flat pieces along the shape. For an arch, or anything people pass under or round.
- "through": nothing. For cables, plants, whatever hangs high, and everything small.

People step onto whatever is lower than about their middle, without jumping. A low bench is a step; a rail must be higher than that. Solid things block crew paths too: put them in before the paths are laid (interior-crew).

A wall that you model needs no barrier, since the walkable space ends there. But sight and shots pass through it, unless set_room is given "blocks_sight": true.

## Save a room, use it again
A cabin or a corridor that comes back many times is made once. The library is a design of its own, Props.SoH in the project folder. If list_props finds none, ask the user to make it: in the app, File > Prop Library > Open Prop Library. No tool makes one, and a new_design under that name is no library.

1. In the ship: save_design.
2. open_design the library, then take the room from the ship's file:

    save_room_to_library { "rooms": ["Room A"], "name": "Cabin", "from": "Ship.SoH" }

3. save_design the library, and open_design the ship again.
4. Place it. at is the middle of its floor. Each copy gets a name of its own, and "mirror": true swaps left and right.

    place_saved_room { "prop": "Cabin", "at": [0, 40, 4], "turn_deg": 180 }

Doors to rooms not saved with it are gaps in the copy; join each (interior-access). A copy saves work, not memory: every copy costs all of its triangles.

## Watch the cost
After each room, room_cost says its share of the ship's memory, its triangles and its hidden parts. Tell the user. A thing nobody sees up close wants fewer triangles, not more texture.
`,
    checks: [
      'Nothing stands in a room that the user did not ask for or agree to.',
      "Everything stands on something, nothing cuts through a wall, a door's path or another thing (seen in a render from inside).",
      'Every thing that should stop people is solid, and check shows no kit-unlit note.',
      'The rooms are inside the agreed share of memory.',
    ],
    show: [
      'Each room from its door at eye height (render_view with camera), and from above.',
      'What was placed, what is solid, and what the room costs.',
    ],
    source: [],
  },
  {
    id: 'interior-crew',
    title: 'Interior: crew, stations and paths',
    summary: 'Give the crew their places: stations at desks and seats of your own, berths as starting points, a transporter with its pads; then lay the crew paths and prove that everyone gets to work.',
    does: 'Put in the places people work from, so that the ship can be flown and commanded, and make sure the crew reach them.',
    route: 'native',
    routeWhy: 'add_station_or_berth makes a station or a berth with what it needs, generate_walk_paths lays the paths, and list_crew_roles and check_crew_route say who gets where and why not.',
    tools: ['add_station_or_berth', 'set_firing_point', 'attach_to_object', 'set_operator_place', 'list_crew_spots', 'list_crew_roles', 'generate_walk_paths', 'check_crew_route', 'walk_crew', 'set_station_pads', 'fix_dim_room'],
    page: `
## What the game's places are
A station, a berth and a post are markers. They say where somebody works, starts or stands guard.
- A station has a screen and a spot for its operator, no desk and no chair. Make both yourself, and do not count on the station's own picture being seen in flight.
- A berth is the point where one crew member starts. It is not a bed, and the ship needs one for each person, not a room for each.
- A post is where a troop, a citizen or an animal stays.

## Which stations
Ask what the ship should do with nobody but the user aboard, then give it the stations for that. ship-roles says which system needs which.
- To fly itself: a navigator, a helm and an engineer station, each reached by a crew member with a crew berth.
- For an officer to run its orders: a command station and an officer berth. This is optional.
- For the user: a command station of their own is enough. From it they see the display of every station that is crewed at that moment, so other stations for the player are waste. Two command stations, one for the user and one for the officer, suit most ships.
- Whoever flies by hand needs a clear view straight ahead.
- Somebody besides the pilot should see the time to arrival: a command station does it, or a Mission Status screen.

list_crew_roles names the station that a missing job needs.

A fire control station or console fires from its own middle unless set_firing_point moves that (interior-bays).

## Put one in
Model the desk and seat first (interior-contents), then the station on it:

    add_station_or_berth { "room": "Room A", "kind": "station", "type": "StationHelm", "at": [0, 44, 7], "facing_deg": 270, "attach_to": 61 }

- at is the middle of the screen, and facing_deg the way the screen looks, toward its operator: 270 is toward the stern, so the operator looks forward. 0 is the ship's +x, 90 its +y.
- attach_to makes it move with the desk. attach_to_object does this later.
- list_crew_spots gives the operator's place. A sitting body has its hips 20 in over the floor; put the seat there, or it floats. set_operator_place moves or turns the operator.
- A station's module (a drive, a weapon, sensors) comes in ship-systems.

Berths: one for each crew member.

    add_station_or_berth { "room": "Room B", "kind": "berth", "type": "BerthCrew", "at": [6, 10, 0] }

Several berths can stand in a small space. A berth can also go on a station: "on_station": 70 in place of at. That crew member sits down at once and never walks to work. It is a fair choice for a small ship, but tell the user the price: crew with no paths cannot close a jammed door, go to the sick bay or face an intruder. So lay the paths all the same.

## The transporter room
Most people arrive by transporter, so put it a short walk from the bridge, and let the pads be plain to see from the door.
- The station and its pads must be in one room, and a room holds one transporter station. If the operator should be out of sight, make the room an outline that takes in the side space too, not two rooms.
- Give the station its pads: each is a point on the floor.

    set_station_pads { "part": 72, "pads": [[0, 8, 0], [3, 8, 0]] }

A model of the pads is yours to make.

## Crew paths
Players walk anywhere. Crew take the straight line when nothing is in the way, and otherwise follow paths from room to room. Lay them last, when walls, doors, solid things, stations and berths are in:

    generate_walk_paths {}

- Paths laid by hand stay. "replace": true lays all of Drydock's again. They are laid again by themselves when a room changes, unless "keep" was set to false.
- set_room with "crew": false keeps paths out of a room.
- Then test the walks that matter, by part or by room:

    check_crew_route { "from": { "part": 80 }, "to": { "part": 70 } }

The answer says where a walk breaks. Usual causes: no door or steps between two rooms, a solid thing across the only way, a lift that is for players, or two sets of paths that do not meet.

Last, walk_crew runs the whole crew and says who reached a station and what stopped the others.

## Light on the crew
People take the light of the walkable space they are in. In a Dim room, fix_dim_room can light each seat and says what it adds (interior-light).

Then ask the user to walk it: Play in Drydock (F5) for doors, heights and sight lines, and the game's own Preview People for the crew.
`,
    checks: [
      'list_crew_roles says the ship does what the user asked for: flies itself, has an officer, or neither.',
      'check shows no station-unreachable, berth-unreachable or no-mission-status problem, and nothing on a badly placed operator.',
      'Every station has a desk and a seat, unless the user wants it bare.',
      'check_crew_route gets from each berth to its station, and from each entrance and the transporter to the bridge.',
    ],
    show: [
      'Who crews what (list_crew_roles), and which stations nobody will crew.',
      "The view from each command station and the helm: render_view with a camera at the operator's eyes.",
    ],
    source: [],
  },
  {
    id: 'interior-light',
    title: 'Interior: light',
    summary: 'The game gives a room one even light and no lamps. Make lamps of bright faces, bake their light into the room, then set it to Dim and keep windows and seats readable. Do it when the room is furnished.',
    does: 'Give each room light that has a place and a source, with nothing important left black.',
    route: 'native',
    routeWhy: "bake_room_light works out what lamp faces give and writes it into the room's corners, and fix_dim_room offers what a Dim room needs.",
    tools: ['set_room', 'paint_faces', 'list_faces', 'list_rooms', 'bake_room_light', 'clear_baked_light', 'fix_dim_room', 'subdivide_parts', 'render_view'],
    page: `
## What the game does
- A room is Bright, Dim or Dark, all of it alike. Bright is strong and cool, and hides any light you add. Dim is weak and a little warm. Dark is next to nothing. The crew's light switch changes it in play.
- The light comes from above only: floors get all of it, walls half, ceilings none. A ceiling with nothing done to it is black.
- No part lights a room. A Light Bulb is the ship's headlight; lenses shine and light nothing round them.
- A face can show itself bright (self-illumination), and a corner can carry added light (glow). Neither lights its surroundings in the game. The bake is what makes a lamp seem to.
- A sunlit room gets the sun and the light from outside even through a closed hull, which washes it out. A new room is sunlit only while it has a window to the outside, until you set it yourself with set_room. A room made elsewhere may be sunlit with no window; list_rooms tells, and this mends it:

    set_room { "room": "Room A", "sunlit": false }

## In this order
Do it after the room is furnished and painted. A wall or thing that changes shape later loses its light, and is baked again.

1. Lamps. Give the faces that should shine a self-illumination of 0.5 or more; those are what the bake takes for lamps. Their paint or texture is the color of their light. Find the faces with list_faces (facing "-z" for those that look down):

    list_faces { "part": 90, "facing": "-z" }
    paint_faces { "faces": [{ "part": 90, "faces": [5] }], "patch": { "selfIllumination": 1 } }

2. Ceilings. Give the rest of the ceiling a self-illumination of about 0.2 to 0.4: enough to be seen, and under the 0.5 that would make the whole ceiling a lamp. The ceiling is in the room's Room part, or in your model of it; list_rooms with "parts": true gives the ids.

3. Bake, and set the room to Dim with it:

    bake_room_light { "rooms": ["Room A"], "dim": true }

Every bake replaces the last one there and is one undo step. Paint and textures stay as they are.
- strength is 1 when left out. Change it before you change the lamps.
- lights names the lamps yourself, if some bright faces (a screen, say) should give no light.
- bounce, on when left out, is the little that comes back off the floor.

4. Look at it as the game shows it, from eye height, toward the lamps and away from them.

    render_view { "camera": { "eye": [0, 12, 9.5], "target": [0, 24, 8] } }

5. Keep it readable. A Dim room leaves its windows dull and the people in its seats dark. Ask what can be done, and what each fix costs:

    fix_dim_room { "room": "Room A" }

Nothing changes until make is given the keys from the answer. Offer them to the user; each adds parts.

## When it does not look right
- No pool of light under a lamp, only a smooth change from wall to wall: baked light sits in corners, and a large face has only those at its ends. Give a Mesh more of them (subdivide_parts with mode "flat", which is about four times the triangles for each level), only where a pool should show.
- The bake hardly shows: the room is still Bright, or the surface is dark. Added light is multiplied by the texture, so it shows on light colors and is lost on dark ones.
- A thing stays dark or looks lit from space: its group is not the room's name (interior-contents).
- A floor that does not face the ship's top is dark in the game. The bake puts back the light such a room lacks, even with no lamps in it.
- Dark rooms still glow: baked light and bright faces stay on whatever the switch says. That is right for lamps that never go off. Tell the user.
- Take it all off with clear_baked_light, and the room has the light it had.

Never paint light or shade into a texture to help. The game lights the surface as well, and painted shade looks like dirt.
`,
    checks: [
      'Every room has the light the user chose, and no room without a window is sunlit.',
      'No ceiling is black in a render from eye height.',
      'Each baked room was looked at from two sides after the bake, and again after its last change of shape.',
      'The user was asked about windows and seats in Dim rooms.',
    ],
    show: [
      'Each room from eye height, before and after the bake.',
      'The fixes offered for windows and seats, with what each adds.',
    ],
    source: [],
  },
  {
    id: 'ship-systems',
    title: 'Ship systems: volumes, modules and quality',
    summary: "Share the hull's volume among the systems, fit the modules, and size everything for the quality of parts the user will really have, not for the worst or the best.",
    does: 'Give the ship power, fuel, life support and drive in the right proportion, and modules for its stations.',
    route: 'native',
    routeWhy: "set_volumes follows the rule of the game's own dialog, and systems_report gives the game's report at any quality.",
    tools: ['hull_volume', 'systems_report', 'set_parts_quality', 'set_design_properties', 'set_volumes', 'fit_volumes', 'list_modules', 'swap_module', 'check', 'list_crew_roles', 'make_turret', 'set_turret', 'edit_turret_piece', 'check_turret_arcs'],
    page: `
## Two qualities, and why it matters
Every module has a quality from 1 to 255, and most figures grow with it: slowly from 1 to about 200, steeply near the top. The game works a design out twice, in effect:
- For Finalize, at the design's Min Quality, which starts at 1, the worst case.
- In play, at the quality of the parts that were really fitted.

Ask what quality of parts the user can get. If they do not know, take 125, a fair floor for bought or made parts, and what Drydock uses when nobody has chosen.

    set_parts_quality { "quality": 125 }
    systems_report {}

That only sets what Drydock's figures show. If the ship passes at 125 but not at 1, there are two ways. Give the system more volume, or raise Min Quality, which stops Finalize from judging by parts nobody will use:

    set_design_properties { "patch": { "props": { "minQuality": 125 } } }

It has a price: the ship is then manufactured at that quality or better, so the user must be able to get such materials. Ask before you raise it. Do not fill a hull with capacitor to pass at quality 1.

## Share out the volume
hull_volume is all there is. The framework takes what is left over, and gives way first when another system grows.

    set_volumes { "volumes": { "powerPlant": 60, "capacitor": 90, "fuel": 30, "lifeSupport": 8, "maneuverDrive": 40 } }

The figures are whole cubic meters; those here only show the form. The answer says what moved. FTL drives and weapon bays are given by the id of their station: "ftl": { "70": 317 }.

Work in this order, reading systems_report after each:
1. The FTL drives, since the hull decides their size and they are the largest single need (ship-ftl).
2. The capacitor: it must fire the drive, and carry a minute of the ship at rest with its shields up.
3. The maneuver drive: read acceleration and turn rate, and ask whether the ship feels as the user wants. Mass decides it, so more armor or volume means looking again.
4. The power plant: it must cover the ship at rest with shields up, and keep a warp drive firing.
5. Fuel: ask how long the ship should stay out. The report gives the time it lasts.
6. Life support for the berths. Then sensors, shields, bays, armor, hold.
7. What is left stays in the framework, where it adds hits.

If the hull has changed since, fit_volumes brings the sum back within it by the game's rule. Look at what it took.

## Modules
Six belong to the ship: hull, cnc, lifeSupport, maneuverDrive, powerPlant, capacitor. The others belong to a station, a console or a turret, by its id. A new station has none.

    list_modules { "slot": "powerPlant" }
    swap_module { "part": 70, "module": "Warp 1 FTL Drive Module", "dry_run": true }

- list_modules names what fits and which lines of the report would change. dry_run says the same for one, and changes nothing.
- Helm, navigator, command and power relay stations take no module.
- The ship uses one shield module and one sensor module, those of the first such station. A second station of the kind adds an operator, not strength.
- What is fitted in the design is a plan. The player buys the modules in the game, and may fit others. Tell them how many: an FTL drive takes one for each full 7.25 m3 of its volume; the maneuver drive, power plant, life support, sensors and shields take one for each 7.25 m3 or part of it.

## Turrets
make_turret makes Mesh and Hull parts into a turret. set_turret places its gunner and moves where it turns and fires. check_turret_arcs says where it can shoot and what of the ship is in the way. edit_turret_piece takes its base or gun out, to model it further. swap_module fits its weapon.

## Read the result
check names what is refused or short: no-power-plant, no-capacitor, no-fuel, power-plant-inadequate, capacitor-inadequate, engineer-needed. list_crew_roles names every station's module and what is still missing. The answer to set_volumes gives new and cleared problems at once.

An error at Min Quality that is gone at the user's quality is the gap described above. The report names it.
`,
    checks: [
      'check shows no error about power, capacitor, fuel, life support or modules at Min Quality, and Min Quality is one the user can build at.',
      "systems_report at the user's quality shows acceleration, endurance and range that the user has seen and accepts.",
      'The volumes add up to no more than the hull volume.',
      'list_crew_roles shows every station with the module that ship-roles asked for.',
    ],
    show: [
      "Each system: its volume, its module, and what it gives at the user's quality and at Min Quality.",
      'How many of each module to buy.',
    ],
    source: [],
  },
  {
    id: 'ship-ftl',
    title: 'Ship systems: FTL drives and the transporter',
    summary: 'Size a warp or wormhole drive and its capacitor from the hull volume, at both qualities, keep warp from dropping out, and make a transporter that has range. Skip what the ship does not have.',
    does: 'Make sure that the ship can leave its system and stay in warp, and that people can beam aboard.',
    route: 'native',
    routeWhy: "check works out the drive and the capacitor by the game's formulas and names the figure that is missing.",
    tools: ['add_station_or_berth', 'swap_module', 'set_volumes', 'hull_volume', 'systems_report', 'check', 'set_station_pads', 'generate_walk_paths', 'list_crew_roles'],
    page: `
## Which drive
- Warp travels at a warp factor, 1 to 9 by its module. Warp 1 is slow.
- A wormhole drive jumps from point to point.
- A ship that has only warp 1 does well to carry a wormhole drive too. With a faster warp drive, one is enough. A ship may carry one of each, never two of a kind.

Each drive is a module in an engineer station or console of its own, which crew must reach:

    add_station_or_berth { "room": "Room A", "kind": "station", "type": "StationEngineer", "at": [4, -20, 7], "facing_deg": 90 }
    swap_module { "part": 70, "module": "Warp 2 FTL Drive Module" }

Ask which module the player will really buy: the warp factor comes from that.

## The volume of a drive
It depends on the hull volume alone. Below the figure the drive does not engage; more than the figure adds nothing. In m3, for a hull of V m3 (hull_volume gives it):

    256 x cube root(0.75 x 3.1416 x V x 35.3147) / 35.3147, rounded up

- V = 1,000: 317 m3
- V = 8,000: 633 m3
- V = 27,000: 949 m3

So a hull eight times as large needs only twice the drive. In a small ship the drive takes a third of everything; that is why small ships are often built without.

    set_volumes { "volumes": { "ftl": { "70": 317 } } }

Every change of the hull changes the figure. check says ftl-drive-inadequate and names what is needed. ftl-drive-barely-adequate means there is no margin: add 1 m3.

## The capacitor
It must hold more than one firing. Quality counts here twice, in the drive and in the capacitor. For the 1,000 m3 hull above:

- One firing (wormhole drive, or warp 1): 387 m3 at quality 1, about 290 m3 at quality 125.
- Three firings (warp 2): 1,159 m3 at quality 1, about 870 m3 at quality 125.
- Five firings (warp 3), and two more for each factor after that.

Warp 2 at quality 1 needs more capacitor than that whole hull. This is where a small ship fails, and where Min Quality matters (ship-systems). Before you tell the user that something cannot be done, look at it at the quality they will use:

    systems_report { "quality": 200, "sections": ["engineering"] }

## Staying in warp
Passing Finalize is not enough. The drive fires again and again, and the ship stops where the capacitor runs dry. check has a note, warp-not-sustained: give it more power plant, or a smaller load (shields, sensors, a gravity drive).

A solar plant gives nothing while an FTL drive is hot. A solar ship therefore always has that note, and flies on what its capacitor holds. Tell the user how long that is, and let them decide.

## The transporter
All of these, or it does nothing (note transporter-not-working):
- a transporter station with a module: "Personnel Transporter Module" for people, "Vehicle Transporter Module" for a vehicle on its parking spot;
- pads, on the floor of the same room as the station. A pad in no room puts people in a wall or outside the ship (warning transporter-pad-no-room);
- sensor volume, and a sensor station with its module.

    set_station_pads { "part": 72, "pads": [[0, 8, 0], [3, 8, 0]] }

- Its range is 10 km at ordinary quality, but never more than the range of the sensors. The report gives that range: compare it with the distance the user has in mind, such as from orbit to the ground.
- Each pad moves one person at a time, for one unit of the capacitor.
- Somebody has to be at the station to accept a request from outside. That is why the ship also needs a door (interior-access).
- At most 10 transporter stations, and one to a room. The room's place in the ship is in interior-crew.

After adding a station, lay the crew's paths again:

    generate_walk_paths {}

list_crew_roles then says whether each of these is worked, and what the transporter still lacks.
`,
    checks: [
      'check shows no ftl-drive-inadequate, ftl-capacitor-inadequate, multiple-warp-drives or multiple-wormhole-drives problem.',
      'warp-not-sustained is gone, or the user knows how far the ship gets before it stops.',
      'transporter-not-working is gone, and the range is enough for what the user wants.',
      'Every engineer, sensor and transporter station is reached by crew.',
    ],
    show: [
      'For each drive: its module, its volume, the volume it needs, and how many modules to buy.',
      "The capacitor needed at the user's quality and at Min Quality, beside what the ship has.",
    ],
    source: [],
  },
  {
    id: 'volume',
    title: 'Hull volume',
    summary: "When the systems do not fit: find which of the game's three estimates sets the volume, and gain where it counts, weighed against the mass and the larger drive that come with it.",
    does: 'Get the volume that the systems need from the shape there is, without spoiling its look.',
    route: 'native',
    routeWhy: "hull_volume gives the game's three estimates and says which one decides; the last gains are made by finalize_design on a copy only.",
    tools: ['hull_volume', 'fit_volumes', 'suggest_hull_volume', 'check'],
    page: `
## How the game measures
    hull_volume {}

The volume is the least of three estimates:
- the box round all Hull parts;
- the outlines: each part's solid, judged from its outlines on three sides, all added up;
- the grid: points one meter apart that lie inside some Hull part.

Only Hull parts count. Rooms, Mesh parts and voids add nothing and take nothing away: a room inside the hull does not make it smaller.

Do you need more at all? More volume means more mass, so a slower ship, and a larger FTL drive. Compare with the list from ship-roles. If the systems fit, leave the hull alone.

## Gain by what decides
- The box decides: the ship fills its box. Only a larger ship has more.
- The outlines decide: close the gaps between parts. A part made of a frame or thin struts counts for little.
- The grid decides: something is hollow or open. Thin skins with nothing between them hold few points.

What works, from the least change to the most:
1. Close the body. Parts that should touch, touch. Openings that nobody sees are closed.
2. Thicken the thin forms a little where the look allows. Ask the user.
3. Make the whole ship larger. Before the interior is made this is easy (references-and-scale); afterwards it is not.

Hull that cannot be seen, outside the visible shape, also counts, but it stops people and shots, and other players bump into nothing. Do that only when the user asks for it.

## The last gains come by themselves
Faces that lie exactly on whole meters lose their points: a cube 10 m wide counts 729 m3 there, and 1,000 m3 when moved a little. Do not move the ship for that. When the ship is done, finalize_design finds the best small shift and makes it in the final copy.

    suggest_hull_volume {}

This says what the shift would gain (test-in-game).

## After every gain
The volume changes what the drives need. So:

    fit_volumes {}
    check {}

The framework takes the new volume. Move it to the systems that need it with set_volumes, and raise the FTL drive if check says that it is too small now.
`,
    checks: [
      'hull_volume covers the systems on the list, at a size and mass that the user accepts.',
      'Nothing that was added can be seen from outside or gets in the way inside (render_view, with a cutaway).',
      'check shows no ftl-drive-inadequate or power problem after the last change.',
    ],
    show: [
      'The volume before and after, with the estimate that decides it.',
      'What was added and where, and what it did to the mass and the acceleration.',
    ],
    source: [],
  },
  {
    id: 'memory',
    title: 'Memory',
    summary: "Keep the design under the game's two limits, 120,000,000 bytes in memory and 14,000,000 compressed: see what takes the most, and cut first what nobody will miss.",
    does: 'Bring the ship under both limits with cuts that do not show.',
    route: 'native',
    routeWhy: 'memory_breakdown counts both as the game does, by part type and by picture, and room_cost does it by room.',
    tools: ['memory_breakdown', 'room_cost', 'palette_report', 'decimate_parts'],
    page: `
## See where it goes
    memory_breakdown {}
    room_cost {}

The first gives both figures, then the part types and the pictures, the largest first. The second does it for the rooms. The game warns from 90 percent and refuses what is over. Below that there is nothing to gain by cutting: memory left over does not make a ship faster.

What things cost:
- A triangle: 171 bytes, and up to 243 where it is shaded smooth. One percent of the limit is some 5,000 to 7,000 triangles.
- Every copy costs all its triangles again. A chair of 2,000 triangles, forty times, is 80,000.
- A door costs its triangles in each state that it stores, up to eleven times.
- A picture costs its size unpacked: 4 bytes a pixel in full color, 1 with a palette, an eighth with two colors. A texture of the game's own library costs next to nothing.

Watch the compressed limit too. What repeats exactly packs well; noise and photographs pack badly.

## Cut in this order
Take the first line that applies, measure again, and stop when it is enough.
1. What nobody sees: pictures no face uses, a second sheet that is nearly the first, parts inside other parts. palette_report lists the pictures and what uses them.
2. Color depth: a full-color picture turned into one with a palette costs a quarter, mostly with no visible change.
3. Pictures larger than they are seen: a sheet for a thing across the room does not need the texels of a sign at arm's length. Halving both sides saves three quarters.
4. Things repeated most: take triangles out of the chair, not out of the hull. The library is the place, when they came from one.
5. Round things with more sides than their size needs, and flat areas with triangles left from cuts:

    decimate_parts { "ids": [51], "opts": { "target": { "maxErrorFt": 0.03 } } }

It takes away every point that the surface does not miss by more than 0.03 ft (1 cm). Do it before the UVs are laid, or look at the texture again afterwards.

6. Rooms few people enter: plainer, or fewer things.
7. Last, and only with the user: leaving a thing out.

Do not cut while the ship is still being made. Build it as good as it should be, watch the figure, and cut at the end, when you know what is really large.

After each cut, make the same render as before it, from where people stand, and compare the two. Undo a cut that shows.
`,
    checks: [
      'memory_breakdown shows both figures under their limits, best under 90 percent.',
      'For each cut that touched something visible, the renders before and after look the same from where people stand.',
    ],
    show: [
      'Both figures against their limits, before and after.',
      'What was cut, and what each cut saved.',
    ],
    source: [],
  },
  {
    id: 'test-in-game',
    title: 'Final copy, library and test in the game',
    summary: "Finish the job: a last check, finalize_design for the copy that goes into the game, the way into the player's library, and a test flight whose findings go back to their steps.",
    does: 'Turn the design into the file the game takes, get it there, and learn from flying it.',
    route: 'native',
    routeWhy: "Finalize runs in Drydock and writes the copy; saving to the library and flying the ship are the user's to do.",
    tools: ['check', 'save_design', 'suggest_hull_volume', 'finalize_design', 'systems_report'],
    page: `
## Before the copy
1. check, and go through every error and warning with the user: mended, or accepted. An error marked as blocking stops Finalize.
2. The name, at most 30 characters, and the description, which other players read: what the ship is for, what is unusual about it, and whose work it rests on (set_design_properties).
3. The user walks through the ship once in Drydock's Play (F5): every door, stair and lift, to each seat, and in from outside. This finds more than any check.
4. save_design. Finalize works on what is saved.

## The final copy
See what Finalize can gain, and make the copy:

    suggest_hull_volume {}
    finalize_design {}

The copy gets the paint layers drawn into their sheets, the best small shift for volume, and a full check of its own. It is written beside the design as Name.final.SoH. If it is refused, nothing is written, and the answer says which problem stopped it and at which step.

Two files now, and they are not the same:
- Name.SoH is the design. All further work happens here.
- Name.final.SoH is what goes into the game. Never edit it. After any change to the design, make it again.

## Into the game
There are two ways. Ask which one the user has.
- With Drydock's library hook installed (Windows), and working in the Drydock app: save_to_library opens Finalize in Drydock's Launch tab at its library step. The user presses Save to library there and confirms in the game. You cannot do it for them, and need not try again if they close it: ask.
- Without it: the user opens Name.final.SoH in the game's designer and runs the game's own Finalize there.

Either way it is the final copy that goes in, not the design. Give the user its full path. The game works out its own report: compare its hull volume, mass and power with systems_report.

## The first flight
The user tests; you write down. Give them this list in parts, not all at once:
- Outside: from all sides in the game's light, near and far. Markings, glows, anything that vanishes from one side.
- Boarding: landed, in by each entrance and out again. In space, float in and out. By transporter, both ways.
- Inside: every door from both sides. Stairs, ladders, lifts. Places where one gets stuck, falls, or bumps into nothing. Light in each room, and on people in their seats.
- Crew: in the game's Preview People, does everyone reach their station and sit?
- Systems: the FTL drive engages and stays on, the hold and other stores open, bays take their ships, weapons fire past the hull.

What Drydock cannot know for sure, so look at it first: whether crew come aboard over a ramp, how a round floor feels to walk on, and how baked light looks at night and with the power off.

## Take the findings home
For each finding, write what was seen, where, and the step it belongs to, in the user's words. Mend them in the design, a step at a time, starting with the earliest step, since a change of shape can move all that follows. Then check, save, finalize, and send it again.

If the game disagrees with a figure of Drydock's, do not explain it away: tell the user which figure, both values, and that it is worth reporting.
`,
    checks: [
      "finalize_design wrote the final copy, and the user has it in the game's library.",
      'The user has flown it, and every finding is written down with its step, mended, or accepted.',
      'The design, not the final copy, holds every change.',
    ],
    show: [
      'The path of the final copy, what Finalize added, and the hull volume before and after.',
      "The report's main figures, to compare with the game's.",
      'The findings, each with its step.',
    ],
    source: [{ file: 'docs/claude-tools.md', heading: 'Systems, Finalize and the game library' }],
  },
  {
    id: 'other-ships',
    title: 'Working on a ship that is there',
    summary: 'For a ship somebody has built already, perhaps not the user: read its description and its rooms first, take odd parts as meant, ask before mending or deleting, and credit its builder. Start here instead of at step 1.',
    does: "Change somebody's ship without spoiling what they meant by it.",
    route: 'native',
    routeWhy: 'Everything here is reading the open design, and asking.',
    tools: ['open_design', 'get_design_summary', 'list_assemblies', 'list_rooms', 'check', 'explain_problem', 'check_crew_route', 'get_part', 'delete_part', 'fix_problem', 'take_over_room', 'save_design', 'set_design_properties', 'undo', 'render_view'],
    page: `
## Read before you touch
1. open_design, then get_design_summary: size, crew, volumes, problems. The name and the description say what the ship is for and what its builder thought unusual about it. Read them first; they outrank every guess of yours.
2. render_view from a few sides, and one cutaway. list_assemblies names hulls with their panel lines, and stations with the furniture that goes with them.
3. list_rooms. Rooms marked "found" were made outside Drydock.
4. check. Read its list as facts about the ship, not as a list of work.

    open_design { "path": "Ship.SoH" }
    get_design_summary {}
    list_rooms {}

Then tell the user in a few lines what you see, and ask who built the ship, what they want changed, and what must stay as it is.

## Odd parts are usually meant
The game has few kinds of part, so builders use them for more than their names say. Some things you may meet:
- A turret with no crew, or one that is no weapon at all, as a piece of decoration that moves or a figure.
- A door that nobody walks through, as an animation.
- A berth on top of a station, so that its crew member starts at work.
- Many berths on one spot: each is only a starting point.
- A Hull part that cannot be seen: a floor to stand on, something to stop people, or volume for the ship's systems.
- Thin parts lying just over a hull: its panel lines, kept apart so that they can use a cheap two-color picture.
- Rooms with no way in, or a sealed small space: it may carry the light of a window or a seat.
- Stations with no desk, or a ship with few crew paths.

If you cannot say what a part does, say so: "Part 212 is a turret with no gunner, inside the hall. Is it decoration?" Do not call it unused, and do not call it a mistake.

## Ask before
Undo brings back anything in this session, but only what somebody notices. Ask first, naming the parts and what will change to the eye or in play, before:
- fix_problem, on any problem the user did not bring up;
- delete_part, on anything you did not make;
- take_over_room: Drydock then keeps track of that room. Its parts stay as they are, yet later changes to the room move them;
- joining, simplifying or smoothing parts, or packing textures, across the ship;
- finalize or save over the file. Save to a new name first, so the ship as it came is still there:

    save_design { "path": "Ship 2.SoH" }

Some of what check finds stops the game's Finalize ("blocks Finalize"). Tell the user about those, and offer to mend each. The rest are notes, and a builder may have chosen them.

## Mend one thing
1. explain_problem with the number check gave: what is wrong, and what the player would see.
2. get_part on each part it names, and a look at the place (render_view with highlight).
3. For a walk that fails, check_crew_route between the two places.
4. Say what you would change, and wait for the answer.
5. Change that. Then check again: the answer to every edit lists the problems it added and cleared. If it added one, undo it.

Follow the ship's own habits: its names for groups, its colors, its door sizes. New work should look as if the first builder had done it.

## Credit
The ship is its builder's work. Leave the name of the builder where it stands in the description. If the user wants to share a changed version, propose a line such as "Based on (ship) by (builder)" in the description (set_design_properties with patch and description), and suggest that they ask the builder. Taking a whole room, a texture or a shape from a ship into another design calls for the same.
`,
    checks: [
      'The user has heard what the description says and which odd parts you found, and has said what may change.',
      'Nothing was repaired, deleted, taken over or saved over without a yes.',
      'The last check shows no problem that was not there when the ship was opened.',
      "The builder's credit is still in the description.",
    ],
    show: [
      'The ship as it came and as it is now, from the same views.',
      'A list of what was changed, part by part.',
    ],
    source: [{ file: 'docs/claude-tools.md', heading: 'Rooms made outside Drydock' }],
  },
]);

/** Problem ids and where each comes from (the game's check site, or the designer diagnostic's spec row). */
export const PROBLEM_IDS: Readonly<Record<string, ProblemIdInfo>> = freeze({
  "name-blank": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:454-458', severity: 'error', blocksFinalize: true },
  "name-invalid": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:459-463', severity: 'error', blocksFinalize: true },
  "memory-size-exceeded": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:471-477', severity: 'error', blocksFinalize: true },
  "memory-size-high": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:479-484', severity: 'warning', blocksFinalize: false },
  "memory-size": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:485-489', severity: 'note', blocksFinalize: false },
  "compressed-size-exceeded": { source: 'OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:494-501', severity: 'error', blocksFinalize: true },
  "compressed-size-high": { source: 'OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:502-507', severity: 'warning', blocksFinalize: false },
  "compressed-size": { source: 'OpenShoresMain@1c4a45c src/lib/data/designs/auscreport.cpp:508-513', severity: 'note', blocksFinalize: false },
  "no-hull": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:516-520', severity: 'error', blocksFinalize: true },
  "hull-too-big": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:521-525', severity: 'error', blocksFinalize: true },
  "no-maneuver-drive": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:527-531', severity: 'error', blocksFinalize: true },
  "no-power-plant": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:533-537', severity: 'error', blocksFinalize: true },
  "no-capacitor": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:539-543', severity: 'error', blocksFinalize: true },
  "no-fuel": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:545-549', severity: 'error', blocksFinalize: true },
  "no-life-support": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:551-555', severity: 'error', blocksFinalize: true },
  "life-support-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:556-562', severity: 'error', blocksFinalize: true },
  "no-helm": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:564-568', severity: 'error', blocksFinalize: true },
  "starship-no-ftl": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:570-578', severity: 'error', blocksFinalize: true },
  "model-out-of-bounds-port": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:622-627', severity: 'error', blocksFinalize: true },
  "model-out-of-bounds-starboard": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:629-634', severity: 'error', blocksFinalize: true },
  "model-out-of-bounds-aft": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:636-641', severity: 'error', blocksFinalize: true },
  "model-out-of-bounds-forward": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:643-648', severity: 'error', blocksFinalize: true },
  "model-out-of-bounds-below": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:650-655', severity: 'error', blocksFinalize: true },
  "model-out-of-bounds-aloft": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:657-662', severity: 'error', blocksFinalize: true },
  "hull-out-of-bounds-port": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:667-672', severity: 'error', blocksFinalize: true },
  "cg-outside-port": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:673-678', severity: 'error', blocksFinalize: true },
  "hull-out-of-bounds-starboard": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:680-685', severity: 'error', blocksFinalize: true },
  "cg-outside-starboard": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:686-691', severity: 'error', blocksFinalize: true },
  "hull-out-of-bounds-aft": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:693-698', severity: 'error', blocksFinalize: true },
  "cg-outside-aft": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:699-704', severity: 'error', blocksFinalize: true },
  "hull-out-of-bounds-forward": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:706-711', severity: 'error', blocksFinalize: true },
  "cg-outside-forward": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:712-717', severity: 'error', blocksFinalize: true },
  "hull-out-of-bounds-below": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:719-724', severity: 'error', blocksFinalize: true },
  "cg-outside-below": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:725-730', severity: 'error', blocksFinalize: true },
  "hull-out-of-bounds-aloft": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:732-737', severity: 'error', blocksFinalize: true },
  "cg-outside-aloft": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:738-743', severity: 'error', blocksFinalize: true },
  "ground-spawn-all": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:757-766', severity: 'warning', blocksFinalize: false },
  "ground-spawn-sides": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:767-798', severity: 'warning', blocksFinalize: false },
  "vertical-acceleration-weak": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:799-806', severity: 'warning', blocksFinalize: false },
  "power-plant-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:810-812', severity: 'warning', blocksFinalize: false },
  "capacitor-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:814-816', severity: 'warning', blocksFinalize: false },
  "ftl-drive-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:826-831', severity: 'error', blocksFinalize: true },
  "ftl-drive-barely-adequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:832-834', severity: 'warning', blocksFinalize: false },
  "ftl-capacitor-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:836-841', severity: 'error', blocksFinalize: true },
  "multiple-wormhole-drives": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:849-854', severity: 'error', blocksFinalize: true },
  "multiple-warp-drives": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:856-861', severity: 'error', blocksFinalize: true },
  "engineer-needed": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:863-867', severity: 'warning', blocksFinalize: false },
  "turret-no-module": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:869-881', severity: 'error', blocksFinalize: true },
  "sensor-no-station": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:883-888', severity: 'error', blocksFinalize: true },
  "sensor-no-volume": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:889-891', severity: 'warning', blocksFinalize: false },
  "shield-no-station": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:893-898', severity: 'error', blocksFinalize: true },
  "shield-no-volume": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:899-901', severity: 'warning', blocksFinalize: false },
  "bay-needs-sensor": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:903-908', severity: 'error', blocksFinalize: true },
  "energy-bay-capacitor-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:921-939', severity: 'error', blocksFinalize: true },
  "energy-bay-capacitor-once": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:921-939', severity: 'warning', blocksFinalize: false },
  "harvester-bay-capacitor-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:946-968', severity: 'error', blocksFinalize: true },
  "harvester-bay-capacitor-once": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:946-968', severity: 'warning', blocksFinalize: false },
  "tractor-beam-capacitor-inadequate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:970-982', severity: 'error', blocksFinalize: true },
  "weapon-bay-no-volume": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:988-993', severity: 'error', blocksFinalize: true },
  "no-captain-berth": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:999-1000', severity: 'warning', blocksFinalize: false },
  "no-officer-berth": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1002-1003', severity: 'warning', blocksFinalize: false },
  "crew-berths-short": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1005-1007', severity: 'warning', blocksFinalize: false },
  "troop-berths-short": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1009-1012', severity: 'warning', blocksFinalize: false },
  "too-many-command-stations": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1017-1021', severity: 'error', blocksFinalize: true },
  "too-many-transporters": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1022-1026', severity: 'error', blocksFinalize: true },
  "too-many-stations-of-type": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1037-1049', severity: 'error', blocksFinalize: true },
  "too-many-turrets": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1051-1056', severity: 'error', blocksFinalize: true },
  "void-faces-not-planar": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1104-1113', severity: 'error', blocksFinalize: false },
  "outside-hull": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1134-1157', severity: 'error', blocksFinalize: true },
  "lift-outside-hull-older-clients": { source: 'OpenShoresMain@6d747b4 src/lib/data/designs/auscreport.cpp:1150-1162', severity: 'warning', blocksFinalize: false },
  "lift-no-group": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1161-1165', severity: 'warning', blocksFinalize: false },
  "room-void-no-group": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1166-1170', severity: 'warning', blocksFinalize: false },
  "room-mesh-no-group": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1171-1175', severity: 'warning', blocksFinalize: false },
  "window-no-group": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1176-1180', severity: 'warning', blocksFinalize: false },
  "path-blocked-both-ends": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1193-1205', severity: 'error', blocksFinalize: true },
  "path-end-blocked": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1203-1230', severity: 'error', blocksFinalize: true },
  "loose-part-outside-hull": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1233-1259', severity: 'error', blocksFinalize: true },
  "mesh-outside-hull": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1260-1281', severity: 'error', blocksFinalize: true },
  "duplicate-berth-or-path": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1294-1301', severity: 'warning', blocksFinalize: false },
  "duplicate-part": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1302-1310', severity: 'error', blocksFinalize: true },
  "skipping-remainder-of-analysis": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1314-1315', severity: 'warning', blocksFinalize: false },
  "hull-separate": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1318-1409', severity: 'error', blocksFinalize: true },
  "no-hull-parts": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1410-1415', severity: 'error', blocksFinalize: true },
  "environment-void": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1417-1418', severity: 'error', blocksFinalize: false },
  "no-room-voids": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1427-1431', severity: 'error', blocksFinalize: true },
  "too-many-citizen-posts": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1433-1439', severity: 'error', blocksFinalize: true },
  "too-many-troop-posts": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1441-1450', severity: 'error', blocksFinalize: true },
  "too-many-livestock-posts": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1452-1458', severity: 'error', blocksFinalize: true },
  "livestock-posts-random": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1459-1461', severity: 'note', blocksFinalize: false },
  "lift-no-stops": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1474-1479', severity: 'error', blocksFinalize: true },
  "lift-stop-no-door": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1484-1504', severity: 'error', blocksFinalize: true },
  "door-no-open-state": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1524-1529', severity: 'warning', blocksFinalize: false },
  "door-open-no-room-void": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1546-1550', severity: 'warning', blocksFinalize: false },
  "hull-door-open-no-hull-void": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1552-1575', severity: 'warning', blocksFinalize: false },
  "lift-door-no-stop": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1579-1596', severity: 'error', blocksFinalize: true },
  "service-panel-unassociated": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1598-1613', severity: 'error', blocksFinalize: true },
  "associated-part-missing": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1636-1641', severity: 'error', blocksFinalize: true },
  "transporters-share-room": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1645-1652', severity: 'error', blocksFinalize: true },
  "no-paths": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1656-1657', severity: 'warning', blocksFinalize: false },
  "no-doors": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1659-1660', severity: 'warning', blocksFinalize: false },
  "no-hull-doors": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1662-1663', severity: 'warning', blocksFinalize: false },
  "skipping-detailed-analysis": { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1666-1667', severity: 'warning', blocksFinalize: false },
  success: { source: 'OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:1669-1670', severity: 'note', blocksFinalize: false },
  "void-past-wall": { source: "spec §5.5b: Popping out of the interior: room void extends past its room's walls", severity: 'warning', blocksFinalize: false },
  "void-without-room": { source: 'spec §5.5b: Matching a room void to its room: a room void inside no Room part is a separate note', severity: 'note', blocksFinalize: false },
  "kit-unlit": {
    source: "spec §5.5b: designer diagnostics: Mesh parts in a room's group with no Room part in it, drawn with the hull in the outside light (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3347-3364, 3402-3407, 17650-17651, 17844-17845)",
    severity: 'note',
    blocksFinalize: false,
  },
  "barrier-past-hull": {
    source: "spec §5.5b: designer diagnostics: a barrier reaching past the Hull parts' box plus 2 ft, where the game doesn't test walking (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4833-4842, 4890-4895, 4963-5023)",
    severity: 'note',
    blocksFinalize: false,
  },
  "void-gap": {
    source: 'spec §5.5b: Popping out of the interior: gaps between voids along walk paths and through doorways',
    severity: 'warning',
    severities: ['warning', 'note'],
    blocksFinalize: false,
  },
  "void-not-closed": { source: 'spec §5.5b: Popping out of the interior: void not a closed shell', severity: 'warning', blocksFinalize: false },
  "void-not-planar": { source: 'spec §5.5b: Popping out of the interior: void not a planar shell', severity: 'warning', blocksFinalize: false },
  "void-state-only": { source: 'spec §5.5b: Popping out of the interior: void only exists in a door/gear state', severity: 'note', blocksFinalize: false },
  "room-uncovered": {
    source: 'spec §5.5b: Crew stuck in a room: room with no path node visible in a straight line from inside it (coverage sampling)',
    severity: 'warning',
    severities: ['warning', 'note'],
    blocksFinalize: false,
  },
  "room-node-dead-end": {
    source: 'spec §5.5b: Crew stuck in a room: a room whose nearest visible node is not connected to the main network',
    severity: 'warning',
    blocksFinalize: false,
  },
  "room-coverage-unchecked": {
    source: "spec §5.5b: (coverage limits): a room void with tilted artificial gravity (its floor isn't level) or past the 800 m size limit isn't sampled",
    severity: 'note',
    blocksFinalize: false,
  },
  "room-no-crossing": { source: 'spec §5.5b: Crew stuck in a room: no path across the room linking its doors', severity: 'warning', blocksFinalize: false },
  "network-split": {
    source: "spec §5.5b: Crew stuck in a room: path network split into disconnected pieces (from the main network: the hull exit's or the largest piece, or on a gear-less transporter ship the transporter's piece)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "path-through-solid": {
    source: 'spec §5.5b: Walking into walls: path segment crosses solid along its length (outside the stretches a void-gap covers)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "station-unreachable": {
    source: "spec §5.5b: Never reaching their station: station, console or turret operator position with no visible reachable node (flight), unless the game seats its crew with none: a berth of the right kind whose occupant picks it as the closest free station and stands strictly under 4 ft from it in the station's frame, height left out (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3582-3601, 3375-3391, 3709-3726; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:2187-2368), or a clear straight line from that berth (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7655-7663, 7808-7820)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "berth-unreachable": {
    source: 'spec §5.5b: Never reaching their station: berth with no visible reachable node (flight), unless its occupant sits at a station from it or walks a clear straight line there (as for station-unreachable); the game places crew at their berth with no walking (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:6764-6774) and sends them back to it only when every station is taken (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:3603-3643)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "post-unreachable": { source: 'spec §5.5b: Never reaching their station: post with no visible reachable node (flight)', severity: 'warning', blocksFinalize: false },
  "exit-unreachable": {
    source: 'spec §5.5b: Which game state the pathing checks assume: hull exits and external ladders reachable when landed (a design with landing gear)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "no-walk-exit": {
    source: 'spec §5.5b: Which game state the pathing checks assume: exits on a design with no landing gear, and no transporter',
    severity: 'note',
    blocksFinalize: false,
  },
  "lift-stop-dropped": { source: 'spec §5.5b: Lost at lifts: lift stops the game would drop without a warning, with the reason', severity: 'warning', blocksFinalize: false },
  "path-near-miss": { source: 'spec §5.5b: (all): path ends that nearly meet but miss the 1e-5 ft tolerance', severity: 'note', blocksFinalize: false },
  "low-headroom": {
    source: "spec §5.5b: (all): headroom along walk paths under 2 m, floor to ceiling of the room void (Drydock's figure, from the eyes of the game's default human; the game has no rule)",
    severity: 'note',
    blocksFinalize: false,
  },
  "lift-no-backup": { source: 'spec §5.5b: Severity of designer diagnostics: a lift with no backup corridor', severity: 'note', blocksFinalize: false },
  "door-no-path": {
    source: "spec §5.5b: Door wiring: a closable door with no walk-path segment through it, standing between two room voids, that the game doesn't already warn about",
    severity: 'warning',
    blocksFinalize: false,
  },
  "door-unused": {
    source: 'spec §5.5b: Door wiring: any other closable door with no walk-path segment through it (not between two room voids, or already warned about by the game)',
    severity: 'note',
    blocksFinalize: false,
  },
  "door-path-untied": {
    source: "spec §5.5b: Door wiring: a path segment through a door that isn't tied to the door at all, so crew don't open it (a path tied to the door in any state carries its id and the walker opens it: OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7668-7690, 7785-7787, 7807-7809; OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4273-4281)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "decor-door-blocks-path": {
    source: 'spec §5.5b: Door wiring: a walk or ladder path through a plain Decor (5) door, which NPCs never open: it is manual and never on a route step (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7004-7006, 7786, 7808; OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:75-78); or through a Decor Automatic (6) door that starts locked shut, which is not automatic while locked (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7031; OpenShoresMain@5972fc2 src/lib/data/designs/auscreporthelpers.cpp:75-78, 90-104)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "hatch-crossed-open": {
    source: 'spec §5.5b: Door wiring: a walk path across a floor hatch tied to the hatch in a state other than Open, so crew open the hatch and walk over the hole (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:7785-7787, 7807-7809; OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4273-4281; OpenShoresMain@5972fc2 src/lib/data/designs/auscroute.cpp:90-97)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "door-path-end-in-door-void": { source: 'spec §5.5b: Door wiring: a path end through a door lies in a void tied to the door, where a path not tied to the door meets it or none leads on (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:8043-8069, OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4273-4291)', severity: 'warning', blocksFinalize: false },
  "door-switch-unreachable": { source: 'spec §5.5b: Door wiring: a door switch (operator location) that no walk-path node can reach', severity: 'warning', blocksFinalize: false },
  "hull-door-outside": {
    source: 'spec §5.5b: Door wiring: a hull door with no hull void tied to its Open state, or its outside path end unreachable while closed',
    severity: 'warning',
    blocksFinalize: false,
  },
  "door-no-collision": {
    source: "spec §5.5b: Door wiring: a door whose Closed state mesh doesn't block (no collision silhouette)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "ladder-points-down": {
    source: "spec §5.5b: (all): a ladder path whose end 2 is lower than end 1; the game's climber goes from end 1 to end 2",
    severity: 'warning',
    blocksFinalize: false,
  },
  "weightless-climb": {
    source: 'play: a walk path that climbs more than 5 ft inside weightless room voids: crew on a walk path only push themselves level (OpenShoresMain@5972fc2 src/lib/atom/entities/actors/daperson.cpp:14822-14830, OpenShoresMain@5972fc2 src/lib/atom/entities/actors/dasentient.cpp:4175-4193, OpenShoresMain@5972fc2 src/lib/data/designs/auscroute.cpp:41-49)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "hold-no-access": {
    source: 'play: hold volume with no room void of Hold access (OpenShoresMain@5972fc2 src/lib/util/audef.h:413-426, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6310-6314, OpenShoresMain@5972fc2 src/lib/client/inventory/auaccesshold.cpp:224-290)',
    severity: 'note',
    blocksFinalize: false,
  },
  "no-gravity": {
    source: 'play: life support without the gravity module, so people aboard have no weight out of an atmosphere (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:5620-5641)',
    severity: 'note',
    blocksFinalize: false,
  },
  "room-named-hull": {
    source: 'play: a room void in the group "Hull", which the game leaves out of its list of rooms (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7266-7279)',
    severity: 'note',
    blocksFinalize: false,
  },
  "transporter-not-working": {
    source: 'play: a transporter station without a transporter module, without pads, or with no sensor range (OpenShoresMain@5972fc2 src/lib/data/designs/auscdesign.cpp:2084-2095, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:16731-16737, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/davessel.h:4825)',
    severity: 'note',
    blocksFinalize: false,
  },
  "transporter-pad-no-room": {
    source: 'play: a transporter pad with no room over it: whoever arrives is put there untested, in the hull or outside the ship (OpenShoresMain@063e763 src/lib/atom/entities/units/dacapsule.cpp:422-431, OpenShoresMain@063e763 src/lib/atom/entities/base/dateleporter.cpp:465-474, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8409-8424)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "laid-on-edge": {
    source: 'play: a berth, post, console, parking spot or launcher on edge with its middle on the floor, so what the game puts there by the part\'s own axes is tipped over and half under it (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:17308-17349, 18391-18403, 18820-18829, 19460-19471, 19551-19563)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "warp-not-sustained": {
    source: 'play: a warp drive the power plant or capacitor cannot keep firing (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:4258-4347, OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:4591-4616; a solar array makes no power while an FTL drive is hot, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3924-3934, 3992-4002)',
    severity: 'note',
    blocksFinalize: false,
  },
  "ramp-boarding-snap": {
    source: 'play: walking in along the ground, the first point inside the ship has its floor off the ground, and the game moves the feet to it in one step (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1755-1812; OpenShoresMain@5972fc2 src/lib/atom/entities/base/daatom.cpp:621-647, 3298-3362)',
    severity: 'note',
    blocksFinalize: false,
  },
  "ramp-boarding-air": {
    source: "play: a step out of one of a hull door's hull voids, or along the hull across its ramp, joins the ship in no room void, where the game finds no floor (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:5097-5117; OpenShoresMain@5972fc2 src/lib/atom/core/auqueryenvironment.h:170)",
    severity: 'note',
    blocksFinalize: false,
  },
  "ramp-side-step": {
    source: "play: on a hull door's ramp, a side step leaves the room voids tied to its Open state while still in the hull's collision shape, where the game keeps the person aboard and finds no floor (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4958-5086, 5125-5143; OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1725-1753, 5097-5117; OpenShoresMain@5972fc2 src/lib/atom/core/auqueryenvironment.h:170); a warning, as a person gets stuck there in play",
    severity: 'warning',
    blocksFinalize: false,
  },
  "door-shut-void-passes": {
    source: "play: a void tied to a door's Closed state reaches into the shut door, and the game tests no solid but a barrier at a step inside an active void, so a walk goes through the shut door (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5049-5082, 23312-23339, 11585-11609)",
    severity: 'note',
    blocksFinalize: false,
  },
  "door-state-empty": {
    source: "play: a door stores one of states 0-10 with no faces, which the game counts as there and draws as nothing; a warning when Closed is, as the shut door can't be seen, and a note for the others, as the game's designer leaves Open empty and an empty state on the way shows the one before it (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11521-11533, 11850-11861; OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:13768-13784)",
    severity: 'warning',
    severities: ['warning', 'note'],
    blocksFinalize: false,
  },
  "door-states-missing": {
    source: 'play: a door stores Closed and Open and not every state between; the client steps through stored states only, so a door with some missing moves in bigger steps and one with none between snaps (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17553-17581, 13768-13784)',
    severity: 'note',
    blocksFinalize: false,
  },
  "door-leaf-outside-wall": {
    source: "play: a door whose Open state is its Closed leaf moved in its own plane, with no wall face on both sides of the open leaf at the wall's depth; only the Closed mesh collides and every state is drawn as stored (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11550-11558, 11850-11861)",
    severity: 'note',
    blocksFinalize: false,
  },
  "door-leaf-hits": {
    source: "play: a door's leaf in one of states 1-10 crosses a wall, a station or console, another door or another door's doorway void; only the Closed mesh collides and every state is drawn as stored (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11550-11558, 11850-11861)",
    severity: 'warning',
    severities: ['warning', 'note'],
    blocksFinalize: false,
  },
  "door-wall-uncut": {
    source: 'play: a door with a room void tied to its Open state whose way across meets a Room or Hull face before the room in front, so its doorway void and path run through uncut wall (the game asks a door for that void, OpenShoresMain@ae5f268 src/lib/data/designs/auscreport.cpp:1546-1550)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "door-narrow": {
    source: "play: a door narrower than its play-tested size (40 in for a hatch, 38 in for an interior door) by more than 0.5 in, or lower than 2 m (Drydock's minimum)",
    severity: 'note',
    blocksFinalize: false,
  },
  "door-switch-unset": {
    source: "play: a door with both switches unset, which the game puts at the Closed mesh's center (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11820-11847)",
    severity: 'note',
    blocksFinalize: false,
  },
  "door-switch-origin": {
    source: "play: a door with one switch unset, which the game leaves at the ship's origin, and the automatic close measures from it (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:11820-11847; OpenShoresMain@ae5f268 src/lib/atom/entities/vehicles/dasc.cpp:12088-12100)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "door-switch-far": {
    source: 'play: an automatic door with both switches more than 2 m from the straight way through it, which it opens by (OpenShoresMain@063e763 src/lib/data/designs/auscreporthelpers.cpp:724-750, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:7421-7434)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "hull-door-not-boardable": {
    source: 'play: a hull door open to the ground with no tied boarding room void, or no switch reachable from the ground (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:1725-1812, 6866, 4905, 4927)',
    severity: 'note',
    blocksFinalize: false,
  },
  "no-mission-status": {
    source: 'play: no Mission Status display, no console and no Command Station, so only the pilot sees the ETE (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:15196, 2988-3003; OpenShoresMain@5972fc2 src/lib/atom/parts/dpconsole.cpp:440-469; the command chair sidebar; OpenShoresMain@5972fc2 src/lib/data/designs/austation.h:141-146; OpenShoresMain@5972fc2 src/lib/atom/entities/actors/daperson.cpp:3158-3166)',
    severity: 'note',
    blocksFinalize: false,
  },
  "turret-view-turned": {
    source: "play: a turret with a Gun shape (a turret all in its Base shape, as a decor figure is, gets none) whose gunner's up (-firing direction × gun axis, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21401-21422) points against its base axis, as the game's Symmetrical Copy leaves a mirrored turret (OpenShoresMain@063e763 src/lib/data/designs/audesign.cpp:1399-1431, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:20895-20910); a crew gunner's base turn worked out around that up and applied about the base axis, so it turns away from the target (OpenShoresMain@063e763 src/lib/atom/entities/actors/dasentient.cpp:4744-4789, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21383-21389 and 21424-21443). From the source, not yet tried in the game",
    severity: 'note',
    blocksFinalize: false,
  },
  "doorway-low": {
    source: "play: a door whose doorway's head hangs lower than the picture of the game's default human reaches as they walk, 0.87 ft over level eyes: a near plane half as far off as the client sets it, as its matrix halves it (OpenShoresMain@063e763 src/lib/atom/entities/actors/dacreature.cpp:3388-3395, 3567-3573, OpenShoresMain@063e763 src/lib/math/aumatrix4x4.h:774-802)",
    severity: 'note',
    blocksFinalize: false,
  },
  "gear-below-hull": {
    source: "play: a part that hangs lower than the landed gear; a landed ship rests on the lowest point of its hull and gear alone (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7373-7387, 12750-12765)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "gear-uneven": {
    source: "play: a landed leg that ends more than 3 in above the longest one (Drydock's figure); the ship rests on its lowest point and stays level (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:7373-7387)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "gear-flying-apart": {
    source: "play: gear whose flying pose touches no hull, by the game's own test, which it makes of the stored pose alone (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1332-1424, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12703-12714)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "gear-through-hull": {
    source: "play: gear that is drawn through the hull or a room in a step between, where neither pose touches it; every state is drawn as stored (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:17610-17660)",
    severity: 'note',
    blocksFinalize: false,
  },
  "gear-blocks-way": {
    source: "play: landed gear in every way on from a hull door or an outside ladder; gear blocks by its outline from three sides, grown by 2 ft (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12606-12613)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "gear-covers-opening": {
    source: "play: flying gear less than 3 ft before half of a window or a hull door or more (Drydock's figures)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "gear-refused": {
    source: "play: gear stored Retracted that touches the hull only when Extended; Finalize tests the stored pose (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:1332-1424, OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12703-12714)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "gear-no-obstruction": {
    source: "play: gear with faces in a pose and no collision shape for it, which Finalize makes only when a stored one isn't valid (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:12615-12628)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "gear-out": {
    source: "drydock: landing gear with pieces or a step taken out as Mesh parts, which Drydock's Finalize refuses (gearProblems, by the notes Drydock keeps)",
    severity: 'error',
    blocksFinalize: true,
  },
  "gear-pieces-cross": {
    source: "play: two pieces of one landing gear that go through each other where the poses don't join them (gearProblems, by the notes Drydock keeps)",
    severity: 'note',
    blocksFinalize: false,
  },
  "gear-step-old": {
    source: "play: a step the user modeled that is further off the gear's motion than the steps beside it, and 1 ft (gearProblems, by the notes Drydock keeps)",
    severity: 'note',
    blocksFinalize: false,
  },
  "turret-piece-out": {
    source: "play: a turret whose Base or Gun state is there without faces, as Take Out leaves it; the game draws none and still fires (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21299-21309)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "turret-no-screen": {
    source: "play: a turret without a gunner screen, which gives no station to sit at (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21320-21324); a note for one without a Gun state, which may be decor",
    severity: 'warning',
    severities: ['warning', 'note'],
    blocksFinalize: false,
  },
  "turret-shots-unknown": {
    source: "play: a turret whose axes or firing direction are zero or run along each other, so that the muzzle's frame is made of nothing (OpenShoresMain@063e763 src/lib/data/designs/auscparts.cpp:21445-21466)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "turret-unused-frames": {
    source: "play: firing or reloading frames, which a ship never shows: its turrets are always in the state Gun (OpenShoresMain@063e763 src/lib/atom/core/auschelpers.cpp:315-318, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:14008-14031)",
    severity: 'note',
    blocksFinalize: false,
  },
  "hull-unstreamlined": {
    source: 'play: a Starship or Spaceship below Atmospheric streamlining, a warning when it has landing gear or a hull door that opens to the ground and a note otherwise; half the drag of an Atmospheric hull (OpenShoresMain@063e763 src/lib/data/designs/auscreport.cpp:4359-4370, OpenShoresMain@063e763 src/lib/atom/entities/vehicles/dasc.cpp:8237-8255), 1/50 of its hits lost every second in water instead of every minute (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:15832-15890), and air denser than .95 takes a tenth of its structural hits every second (OpenShoresMain@063e763 src/lib/atom/entities/vehicles/davessel.cpp:11612-11636, OpenShoresMain@063e763 src/lib/atom/entities/base/daatom.cpp:857-863), which gas giants and a few worlds nobody can live on have (OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldgasgiant.cpp:501, OpenShoresMain@063e763 src/lib/atom/entities/celestial/daworldglobe.cpp:2291-2381)',
    severity: 'warning',
    severities: ['warning', 'note'],
    blocksFinalize: false,
  },
  "piece-inside-out": {
    source: "play: a closed piece of a Hull part (a warning) or a Mesh part (a note) whose faces look inward, and that isn't the inner side of a hollow or a room's lining (Drydock's test); the game draws a face only from the side its corners go clockwise on (OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:3282-3284)",
    severity: 'warning',
    severities: ['warning', 'note'],
    blocksFinalize: false,
  },
  "face-empty-slot": {
    source: 'spec §5.7: a face using an empty slot (slot 15, or a slot with no image and an unknown library id: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:72-73, OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:822-823)',
    severity: 'note',
    blocksFinalize: false,
  },
  "texture-library-unknown": {
    source: "spec §5.7: a library id the game doesn't know (OpenShoresMain@5972fc2 src/lib/graphics/autexturelib.h:13-145, OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:822-823)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "image-over-designer-limit": {
    source: 'spec §5.7: image-over-designer-limit, an image over 2048 px (MaxImageDimension; 256 before 1c4a45c), which the game scales down to fit 2048 px when it opens or finalizes the design and on a palette edit (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:46-79, OpenShoresMain@1c4a45c src/lib/data/designs/auscdesign.cpp:2819, OpenShoresMain@1c4a45c src/lib/client/core/auapp.cpp:5373-5376, OpenShoresMain@1c4a45c src/lib/atom/core/auatominterface.cpp:1190-1196)',
    severity: 'note',
    blocksFinalize: false,
  },
  "image-over-write-limit": {
    source: "spec §5.7: an image over our write limit (IMAGE_WRITE_LIMIT_PX, 2048, the game's own MaxImageDimension: OpenShoresMain@1c4a45c src/lib/data/designs/audesign.cpp:56-59)",
    severity: 'warning',
    blocksFinalize: false,
  },
  "image-undecodable": { source: "spec §5.7: a palette image Drydock can't decode (geometry/png.ts)", severity: 'note', blocksFinalize: false },
  "effect-unknown": {
    source: 'spec §5.7: an out-of-range effect number (OpenShoresMain@5972fc2 src/lib/math/auscface.h:32-67, OpenShoresMain@5972fc2 src/lib/graphics/augleffects.cpp:771-809)',
    severity: 'warning',
    blocksFinalize: false,
  },
  "texture-state-unreadable": {
    source: "spec §5.7: the texture checks never throw on a design that loads; a state part whose body doesn't decode is skipped with this note",
    severity: 'note',
    blocksFinalize: false,
  },
  "compressed-size-near-limit": {
    source: "spec §5.7: the compressed size within 1% below the limit it is shown against: the game re-writes custom images with Qt's PNG writer and door, gear, lift and turret states in its own order when it opens a file (OpenShoresMain@1c4a45c src/lib/data/designs/audesign.h:61-73, OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:10272-10283), so its figure can sit a little above Drydock's",
    severity: 'warning',
    blocksFinalize: false,
  },
  "volumes-over-hull": {
    source: "drydock: the volumes add up to no more than the hull volume measured now, as the sliders of the game's Spacecraft Design Properties dialog have it (OpenShoresMain@1c4a45c src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:1064-1434); Drydock's Finalize refuses a design over it",
    severity: 'error',
    blocksFinalize: true,
  },
  "normal-against-facing": {
    source: "shape: a corner normal pointing away from its triangle's side, lit from behind (facing: OpenShoresMain@5972fc2 src/lib/math/auscface.h:797-821; culling: OpenShoresMain@5972fc2 src/lib/designer/core/audesignerview.cpp:3299-3301, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17757-17759; light: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:218-246, 285-298, 371; suns off in rooms: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13208-13216)",
    severity: 'note',
    blocksFinalize: false,
  },
  "inconsistent-winding": {
    source: 'shape: two visible faces sharing a manifold edge wound in opposite directions (backface culling: OpenShoresMain@063e763 src/lib/designer/core/audesignerview.cpp:3282-3284)',
    severity: 'note',
    blocksFinalize: false,
  },
  "normals-stale": {
    source: "shape: a stored corner normal far from the one its surface gives, which the client lights by (stored normal: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:22, 53; per corner, the default: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:62-64; per pixel, when the client setting is on: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:55-61, OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:85-87; the setting, off by default: OpenShoresMain@5972fc2 src/app/clients/scene/main.cpp:95; light: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:218-246, 285-298, 371; Drydock's 25° threshold)",
    severity: 'note',
    blocksFinalize: false,
  },
  "degenerate-faces": {
    source: 'shape: collapsed faces, kept on load and dropped on the next rebuild, colliding until then (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487-500, 3805-3825, 3894-3910; OpenShoresMain@5972fc2 src/lib/math/auscsilhouette.cpp:21-75)',
    severity: 'note',
    blocksFinalize: false,
  },
  "hull-t-junctions": { source: "shape: a hull corner lying on another face's edge (Drydock's test; the game source has none)", severity: 'note', blocksFinalize: false },
  "sliver-faces": {
    source: "shape: a triangle under 0.01 ft at its narrowest (Drydock's threshold; facing from the corners, OpenShoresMain@5972fc2 src/lib/math/auscface.h:797-805; Smooth Vertices, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:4808-4882; kept until exactly in a line, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:487-500)",
    severity: 'note',
    blocksFinalize: false,
  },
  "void-shell-open": {
    source: "shape: a vertical line crossing a void's faces an odd number of times, three or more, which the straight-down parity test misreads (OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:3995-4019; OpenShoresMain@5972fc2 src/lib/math/aupoint.h:1952-1961)",
    severity: 'note',
    blocksFinalize: false,
  },
  "ragged-seam": {
    source: "shape: a crisp line whose points go to and fro about it in teeth of about one size (Drydock's test; the game source has none)",
    severity: 'note',
    blocksFinalize: false,
  },
  "thin-wedges": {
    source: "shape: long narrow triangles side by side with a jump in the light over both of their long sides, in a part that is otherwise lit smooth (Drydock's test; the game source has none)",
    severity: 'note',
    blocksFinalize: false,
  },
  "flat-bands": {
    source: "shape: rows of edges with a small bend that are lit flat, in a part that is otherwise lit smooth (Drydock's test; the game source has none)",
    severity: 'note',
    blocksFinalize: false,
  },
  "light-breaks": {
    source: "shape: an edge with next to no bend whose stored normals differ by more than that, in a part that is otherwise lit smooth (Drydock's test; the game source has none)",
    severity: 'note',
    blocksFinalize: false,
  },
  "triangle-budget": {
    source: 'shape: the triangle count and the memory left (OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:351-354; OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2374-2379)',
    severity: 'note',
    blocksFinalize: false,
  },
});

/** Each texture kind's options as a JSON schema (closed: other names are refused), for a caller that only sees JSON. Frozen. */
export const TEXTURE_OPTION_SCHEMAS: Readonly<Record<TextureKind, ParamSchema>> = freeze({
  hullPlating: {
    type: 'object',
    properties: {
      panelFt: { type: 'number', description: 'a panel side in feet' },
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      tone: {
        type: 'array',
        items: { type: 'number', minimum: 0, maximum: 255 },
        minItems: 3,
        maxItems: 4,
        description: 'the base color [r, g, b] or [r, g, b, a], 0-255',
      },
      panels: { type: 'integer', description: 'panels across one repeat' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048, a whole number of panels: as high as it is wide when left out' },
    },
    additionalProperties: false,
    description: "hullPlating's options",
  },
  grating: {
    type: 'object',
    properties: {
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      tone: {
        type: 'array',
        items: { type: 'number', minimum: 0, maximum: 255 },
        minItems: 3,
        maxItems: 4,
        description: 'the base color [r, g, b] or [r, g, b, a], 0-255',
      },
      cells: { type: 'integer', description: 'cells across one repeat (default 4)' },
      cellFt: { type: 'number', description: 'a cell side in feet (default 0.5)' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048, a whole number of cells: as high as it is wide when left out' },
    },
    additionalProperties: false,
    description: "grating's options",
  },
  windowStrip: {
    type: 'object',
    properties: {
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      hull: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the hull color' },
      glow: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: "the lit windows' color" },
      dark: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the dark glass color' },
      windows: { type: 'integer', description: 'windows across one repeat' },
      lit: { type: 'number', description: 'the share of windows lit, 0 to 1' },
      windowFt: { type: 'number', description: "a window's spacing in feet" },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048: a quarter of its width when left out' },
    },
    additionalProperties: false,
    description: "windowStrip's options",
  },
  stripes: {
    type: 'object',
    properties: {
      colours: {
        type: 'array',
        items: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4 },
        description: 'the colors in turn, at least two',
      },
      widths: { type: 'array', items: { type: 'number' }, description: "each color's relative width (equal by default)" },
      direction: { enum: ['diagonal', 'horizontal', 'vertical'], description: 'which way the stripes run (diagonal by default)' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048: as wide as it is high when left out' },
      tileFt: { type: 'number', description: 'feet across one repeat (default 4)' },
    },
    required: ['colours'],
    additionalProperties: false,
    description: "stripes's options",
  },
  lettering: {
    type: 'object',
    properties: {
      text: { type: 'string', description: 'the text' },
      font: {
        type: 'string',
        enum: ['sans', 'lcars', 'pixel'],
        description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)",
      },
      colour: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the text color' },
      background: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the background color' },
      outline: {
        anyOf: [{ type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4 }, { type: 'null' }],
        description: 'an outline color, or null for none',
      },
      outlinePx: { type: 'number', description: 'the outline width in pixels' },
      shadow: {
        anyOf: [
          {
            type: 'object',
            properties: {
              colour: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4 },
              dx: { type: 'number' },
              dy: { type: 'number' },
            },
            required: ['colour', 'dx', 'dy'],
            additionalProperties: false,
          },
          { type: 'null' },
        ],
        description: 'a shadow { colour, dx, dy } in pixels, or null for none',
      },
      sizePx: { type: 'number', description: "the capital letters' height in pixels (default 48)" },
      sizeFt: { type: 'number', description: "the capital letters' height in feet (default 1.5)" },
      tracking: { type: 'number', description: 'ems of extra space between letters' },
      weight: { type: 'number', description: 'bolder strokes above 1' },
      antialias: { type: 'boolean', description: 'false gives two flat colors' },
      upper: { type: 'boolean', description: 'upper-case the text' },
      paddingPx: { type: 'number', description: 'padding round the text in pixels' },
      heightFt: { type: 'number', description: "the image's height in feet (instead of sizeFt)" },
      scale: { type: 'number', description: 'pixel font: pixels a dot' },
      smooth: { type: 'boolean', description: 'pixel font: rounded, antialiased dots' },
    },
    required: ['text'],
    additionalProperties: false,
    description: "lettering's options",
  },
  aztecPlating: {
    type: 'object',
    properties: {
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      tone: {
        type: 'array',
        items: { type: 'number', minimum: 0, maximum: 255 },
        minItems: 3,
        maxItems: 4,
        description: 'the base color [r, g, b] or [r, g, b, a], 0-255',
      },
      cells: { type: 'integer', description: 'cells across one repeat (default 32)' },
      cellFt: { type: 'number', description: 'a cell side in feet (instead of scale)' },
      scale: { enum: ['fine', 'standard', 'broad'], description: '1, 1.5 or 3 ft cells' },
      contrast: { type: 'number', description: '0 to 3 (default 1)' },
      run: { enum: ['across', 'up'], description: 'which way the strakes run' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048, a whole number of cells: as high as it is wide when left out' },
    },
    additionalProperties: false,
    description: "aztecPlating's options",
  },
  smoothHullPlating: {
    type: 'object',
    properties: {
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      tone: {
        type: 'array',
        items: { type: 'number', minimum: 0, maximum: 255 },
        minItems: 3,
        maxItems: 4,
        description: 'the base color [r, g, b] or [r, g, b, a], 0-255',
      },
      panels: { type: 'integer', description: 'panels across one repeat' },
      panelFt: { type: 'number', description: 'a panel side in feet' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048, a whole number of panels: as high as it is wide when left out' },
    },
    additionalProperties: false,
    description: "smoothHullPlating's options",
  },
  lcarsPanel: {
    type: 'object',
    properties: {
      rows: { type: 'integer', description: 'rows of buttons' },
      labels: { type: 'array', items: { type: 'string' }, description: 'the button labels' },
      title: { type: 'string', description: 'the title' },
      font: {
        type: 'string',
        enum: ['sans', 'lcars', 'pixel'],
        description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)",
      },
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      widthPx: { type: 'integer', description: 'width in pixels' },
      heightPx: { type: 'integer', description: 'height in pixels' },
      widthFt: { type: 'number', description: 'width in feet' },
    },
    additionalProperties: false,
    description: "lcarsPanel's options",
  },
  lcarsLabel: {
    type: 'object',
    properties: {
      text: { type: 'string', description: 'the text' },
      colour: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the label color' },
      font: {
        type: 'string',
        enum: ['sans', 'lcars', 'pixel'],
        description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)",
      },
      heightPx: { type: 'integer', description: 'height in pixels' },
      heightFt: { type: 'number', description: 'height in feet' },
      widthPx: { type: 'integer', description: 'width in pixels' },
    },
    required: ['text'],
    additionalProperties: false,
    description: "lcarsLabel's options",
  },
  windowRow: {
    type: 'object',
    properties: {
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      windows: { type: 'integer', description: 'windows across one repeat' },
      lit: { type: 'number', description: 'the share lit, 0 to 1' },
      windowFt: { type: 'number', description: "a window's spacing in feet" },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048: a quarter of its width when left out' },
      hull: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the hull color' },
      glow: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: "the lit windows' color" },
    },
    additionalProperties: false,
    description: "windowRow's options",
  },
  nacelleGrille: {
    type: 'object',
    properties: {
      slats: { type: 'integer', description: 'slats across one repeat' },
      slatFt: { type: 'number', description: "a slat's spacing in feet" },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048, a whole number of slats: as high as it is wide when left out' },
      glow: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the glow color' },
    },
    additionalProperties: false,
    description: "nacelleGrille's options",
  },
  bussardGlow: {
    type: 'object',
    properties: {
      colour: { enum: ['red', 'orange'], description: 'the glow' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048: as wide as it is high when left out' },
      diameterFt: { type: 'number', description: 'the diameter in feet' },
    },
    additionalProperties: false,
    description: "bussardGlow's options",
  },
  deflectorGlow: {
    type: 'object',
    properties: {
      colour: { enum: ['blue', 'amber'], description: 'the glow' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048: as wide as it is high when left out' },
      diameterFt: { type: 'number', description: 'the diameter in feet' },
    },
    additionalProperties: false,
    description: "deflectorGlow's options",
  },
  escapePodHatch: {
    type: 'object',
    properties: {
      number: { type: 'string', description: 'the hatch number' },
      tone: {
        type: 'array',
        items: { type: 'number', minimum: 0, maximum: 255 },
        minItems: 3,
        maxItems: 4,
        description: 'the base color [r, g, b] or [r, g, b, a], 0-255',
      },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048: as wide as it is high when left out' },
      widthFt: { type: 'number', description: 'width in feet' },
      font: {
        type: 'string',
        enum: ['sans', 'lcars', 'pixel'],
        description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)",
      },
    },
    additionalProperties: false,
    description: "escapePodHatch's options",
  },
  deckPlating: {
    type: 'object',
    properties: {
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      tone: {
        type: 'array',
        items: { type: 'number', minimum: 0, maximum: 255 },
        minItems: 3,
        maxItems: 4,
        description: 'the base color [r, g, b] or [r, g, b, a], 0-255',
      },
      tiles: { type: 'integer', description: 'tiles across one repeat' },
      tileFt: { type: 'number', description: 'a tile side in feet' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      heightPx: { type: 'integer', description: 'the image height in pixels, 1 to 2048, a whole number of tiles: as high as it is wide when left out' },
    },
    additionalProperties: false,
    description: "deckPlating's options",
  },
  wallPanels: {
    type: 'object',
    properties: {
      seed: { type: 'integer', description: 'the seed: the same seed draws the same texture' },
      wall: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the wall color' },
      accent: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the accent color' },
      panels: { type: 'integer', description: 'panels across one repeat' },
      panelFt: { type: 'number', description: 'a panel width in feet' },
      wallFt: { type: 'number', description: 'the wall height in feet' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
    },
    additionalProperties: false,
    description: "wallPanels's options",
  },
  registry: {
    type: 'object',
    properties: {
      text: { type: 'string', description: 'the text' },
      font: {
        type: 'string',
        enum: ['sans', 'lcars', 'pixel'],
        description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)",
      },
      colour: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the text color' },
      shadow: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the shadow color' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      sizeFt: { type: 'number', description: "the letters' height in feet" },
    },
    required: ['text'],
    additionalProperties: false,
    description: "registry's options",
  },
  deckLabel: {
    type: 'object',
    properties: {
      text: { type: 'string', description: 'the text' },
      font: {
        type: 'string',
        enum: ['sans', 'lcars', 'pixel'],
        description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)",
      },
      colour: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the text color' },
      plate: { type: 'array', items: { type: 'number', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 4, description: 'the plate color' },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      sizeFt: { type: 'number', description: "the letters' height in feet" },
      depth: { enum: [1, 8], description: 'the image depth: 1 (two colors) or 8 (indexed)' },
    },
    required: ['text'],
    additionalProperties: false,
    description: "deckLabel's options",
  },
  warningSign: {
    type: 'object',
    properties: {
      text: { type: 'string', description: 'the text' },
      font: {
        type: 'string',
        enum: ['sans', 'lcars', 'pixel'],
        description: "'sans' or 'lcars' (bundled), 'pixel', or a font's bytes (a font file read by the host; never its path)",
      },
      sizePx: { type: 'integer', description: 'the image width in pixels, 1 to 2048' },
      widthFt: { type: 'number', description: 'width in feet' },
      depth: { enum: [1, 8], description: 'the image depth: 1 (two colors) or 8 (indexed)' },
    },
    required: ['text'],
    additionalProperties: false,
    description: "warningSign's options",
  },
});
