// SPDX-License-Identifier: MIT
// Surface sampling tool: casts rays against a part's surface to inspect exact hit points, normals, and face indices.
import { sampleSurface, type SurfaceRay, type Vec3 } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

const NAME = 'sample_surface';

const VEC3_SCHEMA = {
  type: 'array',
  items: { type: 'number' },
  minItems: 3,
  maxItems: 3,
} as const;

const FIELDS = {
  part: { type: 'integer', required: true, description: 'the part id to sample' },
  rays: {
    type: 'array',
    required: true,
    description: 'rays to cast, each { origin: [x, y, z], dir: [dx, dy, dz] } in feet',
    schema: {
      type: 'array',
      minItems: 1,
      items: {
        type: 'object',
        properties: {
          origin: { ...VEC3_SCHEMA, description: 'ray origin [x, y, z] in feet' },
          dir: { ...VEC3_SCHEMA, description: 'ray direction [dx, dy, dz]' },
        },
        required: ['origin', 'dir'],
        additionalProperties: false,
      },
    },
  },
} as const;

const sampleSurfaceTool: ToolDef = {
  name: NAME,
  description: 'Casts rays against a part surface and returns hit points, normals, face indices, and distances.',
  inputSchema: objectSchema(FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const v = readInput(NAME, FIELDS, input);
    const doc = s.requireDoc(NAME);
    const rays = v.rays as readonly SurfaceRay[];
    void (sampleSurface as (d: typeof doc.design, part: number, rays: readonly { readonly origin: Vec3; readonly dir: Vec3 }[]) => unknown);
    throw new ToolRefused(`${NAME}: not yet implemented (part ${v.part}, ${rays.length} rays)`);
  },
};

export const sampleTools: readonly ToolDef[] = Object.freeze([sampleSurfaceTool]);
