// SPDX-License-Identifier: MIT
// Surface sampling and cut inspection tools.
import { cutsOf, drawingOf, sampleSurface, type Design, type SurfaceHit, type SurfaceRay, type Vec3 } from '@drydock-soh/core/api';
import { questions } from '../questions';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';

const NAME = 'measure_surface';

type AxisName = 'x' | 'y' | 'z';
type SideName = 'positive' | 'negative';

const VEC3_SCHEMA = {
  type: 'array',
  items: { type: 'number' },
  minItems: 3,
  maxItems: 3,
} as const;

const VEC2_SCHEMA = {
  type: 'array',
  items: { type: 'number' },
  minItems: 2,
  maxItems: 2,
} as const;

const FIELDS = {
  part: { type: 'integer', required: true, description: 'part id' },
  rays: {
    type: 'array',
    description: 'explicit rays { origin, dir } in feet (mutually exclusive with points/axis)',
    schema: {
      type: 'array',
      minItems: 1,
      items: {
        type: 'object',
        properties: {
          origin: { ...VEC3_SCHEMA, description: 'origin [x, y, z] ft' },
          dir: { ...VEC3_SCHEMA, description: 'direction [dx, dy, dz]' },
        },
        required: ['origin', 'dir'],
        additionalProperties: false,
      },
    },
  },
  points: {
    type: 'array',
    description: '2D points [u, v] ft on plane normal to axis ([y,z] for x, [x,z] for y, [x,y] for z); requires axis',
    schema: {
      type: 'array',
      minItems: 1,
      items: VEC2_SCHEMA,
    },
  },
  axis: {
    type: 'string',
    description: 'axis for points ("x", "y", or "z")',
    schema: { type: 'string', enum: ['x', 'y', 'z'] },
  },
  side: {
    type: 'string',
    description: 'box side for points ("positive" shoots along -axis, "negative" along +axis; default "positive")',
    schema: { type: 'string', enum: ['positive', 'negative'] },
  },
} as const;

function readVec3(value: unknown, label: string): Vec3 {
  if (!Array.isArray(value) || value.length !== 3 || value.some((x) => typeof x !== 'number' || !Number.isFinite(x))) {
    throw new ToolRefused(`${NAME}: ${label} must be [x, y, z], three finite numbers`);
  }
  return [value[0] + 0, value[1] + 0, value[2] + 0];
}

function readVec2(value: unknown, label: string): readonly [number, number] {
  if (!Array.isArray(value) || value.length !== 2 || value.some((x) => typeof x !== 'number' || !Number.isFinite(x))) {
    throw new ToolRefused(`${NAME}: ${label} must be [u, v], two finite numbers`);
  }
  return [value[0] + 0, value[1] + 0];
}

function readRays(raw: unknown[]): SurfaceRay[] {
  if (raw.length === 0) {
    throw new ToolRefused(`${NAME}: rays must contain at least one ray`);
  }
  return raw.map((item, i) => {
    if (!item || typeof item !== 'object' || Array.isArray(item)) {
      throw new ToolRefused(`${NAME}: rays[${i}] must be { origin, dir }`);
    }
    const obj = item as Record<string, unknown>;
    for (const k of Object.keys(obj)) {
      if (k !== 'origin' && k !== 'dir') {
        throw new ToolRefused(`${NAME}: rays[${i}] has unknown field "${k}"; expected origin and dir`);
      }
    }
    const origin = readVec3(obj.origin, `rays[${i}].origin`);
    const dir = readVec3(obj.dir, `rays[${i}].dir`);
    return { origin, dir };
  });
}

function axisIndex(axis: string): 0 | 1 | 2 {
  if (axis === 'x') return 0;
  if (axis === 'y') return 1;
  if (axis === 'z') return 2;
  throw new ToolRefused(`${NAME}: axis must be "x", "y", or "z"`);
}

function readSide(side: string | undefined): SideName {
  if (side === undefined || side === 'positive') return 'positive';
  if (side === 'negative') return 'negative';
  throw new ToolRefused(`${NAME}: side must be "positive" or "negative"`);
}

function raysFromPoints(
  rawPoints: unknown[],
  axis: AxisName,
  side: SideName,
  box: { readonly min: Vec3; readonly max: Vec3 },
): SurfaceRay[] {
  if (rawPoints.length === 0) {
    throw new ToolRefused(`${NAME}: points must contain at least one [u, v] pair`);
  }
  const a = axisIndex(axis);
  const span = box.max[a] - box.min[a];
  const margin = Math.max(1, span * 0.25 + 1);
  const startCoord = side === 'positive' ? box.max[a] + margin : box.min[a] - margin;
  const dir: [number, number, number] = [0, 0, 0];
  dir[a] = side === 'positive' ? -1 : 1;

  return rawPoints.map((item, i) => {
    const [u, v] = readVec2(item, `points[${i}]`);
    const origin: [number, number, number] =
      a === 0 ? [startCoord, u, v]
      : a === 1 ? [u, startCoord, v]
      : [u, v, startCoord];
    return { origin, dir };
  });
}

function fmt(x: number): string {
  const r = Math.round(x * 1e5) / 1e5;
  return String(r === 0 ? 0 : r);
}

function fmtVec3(v: Vec3): string {
  return `[${fmt(v[0])}, ${fmt(v[1])}, ${fmt(v[2])}]`;
}

function formatHit(index: number, hit: SurfaceHit | null): string {
  if (!hit) return `[${index}] null`;
  return `[${index}] point ${fmtVec3(hit.point)}, normal ${fmtVec3(hit.normal)}, face ${hit.face}, distance ${fmt(hit.distance)} ft`;
}

/** The rays for `v` on part `part`: those given, or one for each point along the axis, from outside the part's box. */
export function surfaceRays(d: Design, part: number, v: { rays?: unknown[]; points?: unknown[]; axis?: string; side?: string }): SurfaceRay[] {
  const hasRays = v.rays !== undefined;
  const hasPoints = v.points !== undefined;
  if (hasRays && hasPoints) {
    throw new ToolRefused(`${NAME}: give either rays or points with axis, not both`);
  }
  if (!hasRays && !hasPoints) {
    throw new ToolRefused(`${NAME}: give either rays or points with axis`);
  }
  if (hasRays) {
    if (v.axis !== undefined || v.side !== undefined) {
      throw new ToolRefused(`${NAME}: axis and side are only used with points, not rays`);
    }
    return readRays(v.rays!);
  }
  if (v.axis === undefined) {
    throw new ToolRefused(`${NAME}: axis ("x", "y", or "z") is required when sampling with points`);
  }
  const axis = v.axis as AxisName;
  axisIndex(axis);
  const side = readSide(v.side);
  const shape = questions.shape(d, part);
  if (!shape.box) {
    throw new ToolRefused(`${NAME}: part ${part} has no faces to sample`);
  }
  return raysFromPoints(v.points!, axis, side, shape.box);
}

const sampleSurfaceTool: ToolDef = {
  name: NAME,
  description:
    'Casts rays against a part surface and returns hit points, outward normals, face numbers and distances. ' +
    'Pass rays ({ origin, dir }) or 2D points with axis ("x"|"y"|"z") and optional side.',
  inputSchema: objectSchema(FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const v = readInput(NAME, FIELDS, input);
    const doc = s.requireDoc(NAME);
    const d = doc.design;
    const part = v.part;

    if (!questions.part(d, part)) {
      throw new ToolRefused(`${NAME}: the design has no part ${part}; list_parts shows the ids`);
    }

    const rays = surfaceRays(d, part, v);
    let hits: readonly (SurfaceHit | null)[];
    try {
      hits = sampleSurface(d, part, rays);
    } catch (e) {
      throw new ToolRefused(`${NAME}: ${(e as Error).message}`);
    }

    const hitCount = hits.filter((h) => h !== null).length;
    const lines = [
      `Sampled part ${part}: ${hitCount} of ${hits.length} ${hits.length === 1 ? 'ray' : 'rays'} hit.`,
      ...hits.map((h, i) => formatHit(i, h)),
    ];
    return { text: lines.join('\n') };
  },
};

const LIST_CUTS_FIELDS = {
  part: { type: 'integer', required: true, description: 'part id of a form or body' },
} as const;

const listCutsTool: ToolDef = {
  name: 'list_cuts',
  description:
    'Lists the cuts, slices and plates a loft, form or body keeps, by step, to take out or change one with change_or_remove_cut. Changes nothing.',
  more: 'A cut that doesn\'t fit after a change of the shape stays in the list as "not made now" and is made again as soon as it fits; a slice or plates that don\'t fit are left out for good. change_or_remove_cut with a step and shape: null takes that cut out, with no new loft; with a BodyShape it cuts with that instead. In a script: api.cutsOf(design, null, part) and api.changeOrRemoveCut(part, step, api.shapeBody(\'box\', [min, max])).',
  inputSchema: objectSchema(LIST_CUTS_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const { part } = readInput('list_cuts', LIST_CUTS_FIELDS, input);
    const doc = s.requireDoc('list_cuts');
    if (!questions.part(doc.design, part)) throw new ToolRefused(`list_cuts: the design has no part ${part}; list_parts shows the ids`);
    const rows = cutsOf(doc.design, doc.companion as never, part);
    if (!rows.length) {
      const kept = drawingOf(doc.companion as never, part) !== null;
      return { text: kept ? `Part ${part} has no recorded cuts.` : `Part ${part} keeps no record of cuts, so none can be taken out. Lofts along an axis or on frames, forms and bodies keep them; lofts along a path and other parts don't.` };
    }
    const lines = [
      `Recorded cuts on part ${part} (${rows.length}):`,
      ...rows.map((r) => `- step ${r.step}: ${r.op}${r.mode ? ` (${r.mode})` : ''}, ${r.open ? 'can be changed or taken out' : 'can only be taken out'}, ${r.fits ? 'made' : "not made now, as it doesn't fit; it comes back as soon as it does"}`),
    ];
    return { text: lines.join('\n') };
  },
};

export const sampleTools: readonly ToolDef[] = Object.freeze([sampleSurfaceTool, listCutsTool]);
