// SPDX-License-Identifier: MIT
// measure_picture: a drawing or a photo measured by the pixel, by the core's reading of it (pictureZoom, pictureEdges,
// pictureOutline), with feet beside the pixels where a scale is known: two points and their real distance, or a reference
// picture in the scene, which has its own size and place. It changes nothing, and never guesses a scale.
import { pictureEdges, pictureOutline, pictureSize, readPicture, pictureZoom, type ReferencePlane, type Vec3 } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { planeById, readPlanePicture } from './references';

const NAME = 'measure_reference';
/** The largest file read: what the app takes for a reference picture. */
const MAX_BYTES = 64 * 1024 * 1024;
/** The most edges told; a line over a rough photo can meet hundreds. */
const MAX_EDGES = 100;
/** A fade of so many pixels is told of: a sharp edge has one, an antialiased one two. */
const SOFT_PX = 3;

type Pair = [number, number];
const POINT: JsonSchema = { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 };
const NUMBER: JsonSchema = { type: 'number' };
const shape = (properties: Record<string, JsonSchema>, required: string[] = []): JsonSchema => ({ type: 'object', properties, ...(required.length ? { required } : {}), additionalProperties: false });
const LINE = { row: NUMBER, column: NUMBER, from: POINT, to: POINT };
const OUTLINE = { along: { type: 'string', enum: ['rows', 'columns'] }, stations: { type: 'integer' }, every: NUMBER, range: POINT, background: POINT } as const;
const SCALE = { a: POINT, b: POINT, feet: NUMBER, zero: POINT };
const FIELDS = {
  file: { type: 'string', description: 'a PNG or JPEG' },
  reference: { type: 'string', description: 'or its id, ref-1' },
  zoom: { type: 'array', schema: { type: 'array', items: { type: 'number' }, minItems: 4, maxItems: 4 }, description: '[x, y, width, height]' },
  line: { type: 'object', schema: shape(LINE), description: 'one row or column, or from and to' },
  outline: { type: 'object', schema: shape(OUTLINE, ['along']), description: '24 stations, or one every N pixels, over range; background: a point on it' },
  contrast: { type: 'number', description: 'edge threshold; 40 by default' },
  scale: { type: 'object', schema: shape(SCALE, ['a', 'b', 'feet']), description: 'two points, the feet between them, and the point at 0 ft' },
} as const;

const no = (why: string): never => {
  throw new ToolRefused(`${NAME}: ${why}`);
};
const rounded = (x: number, digits: number): string => String(Number(x.toFixed(digits)) + 0);
const px = (x: number): string => rounded(x, 1);
const ft = (x: number): string => rounded(x, 2);
const color = (c: readonly number[]): string => `(${c.join(', ')})`;

/** A list of so many numbers, or the refusal. */
function numbers(v: unknown, n: number, field: string): number[] {
  if (!Array.isArray(v) || v.length !== n || !v.every((x) => typeof x === 'number' && Number.isFinite(x))) no(`${field} must be ${n} numbers`);
  return v as number[];
}
const pair = (v: unknown, field: string): Pair => numbers(v, 2, field) as Pair;
/** `v`'s fields that were given, refusing one it doesn't have. */
function given(v: Record<string, unknown>, has: object, field: string): Record<string, unknown> {
  const out = Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined && x !== null));
  for (const k of Object.keys(out)) if (!Object.hasOwn(has, k)) no(`${field} has no field "${k}"; its fields are ${Object.keys(has).join(', ')}`);
  return out;
}

/** What a pixel is in feet. */
interface Scale {
  /** What the answer says of it. */
  readonly note: string;
  /** Feet a pixel, across and up. */
  readonly each: Pair;
  /** A place across (0) or down (1) the picture, as a named distance; null on a plane that isn't square to the ship. */
  place(axis: 0 | 1, at: number): { name: string; feet: number } | null;
  /** The ship's point there, for such a plane. */
  point(x: number, y: number): string;
}

function scaleByPoints(v: Record<string, unknown>, height: number): Scale {
  const s = given(v, SCALE, 'scale');
  if (s.a === undefined || s.b === undefined || s.feet === undefined) no('scale is { a, b, feet }: two points of the picture and the feet between them');
  const a = pair(s.a, 'scale.a'), b = pair(s.b, 'scale.b');
  const apart = Math.hypot(a[0] - b[0], a[1] - b[1]);
  if (apart < 1e-6) no("scale's two points are at the same place");
  if (typeof s.feet !== 'number' || !(s.feet > 0 && Number.isFinite(s.feet))) no('scale.feet is the distance between a and b in feet, above 0');
  const each = (s.feet as number) / apart;
  const zero = s.zero === undefined ? null : pair(s.zero, 'scale.zero');
  const [x0, y0] = zero ?? [0, height];
  return {
    note: `1 pixel is ${rounded(each, 4)} ft; right and up count from ${zero ? `(${px(x0)}, ${px(y0)})` : "the picture's bottom left corner"}`,
    each: [each, each],
    place: (axis, at) => (axis === 0 ? { name: 'right', feet: (at - x0) * each } : { name: 'up', feet: (y0 - at) * each }),
    point: () => '',
  };
}

function scaleOfPlane(p: ReferencePlane, [w, h]: Pair): Scale {
  const each: Pair = [p.widthFt / w, p.heightFt / h];
  const across = (x: number): number => (x - w / 2) * each[0], up = (y: number): number => (h / 2 - y) * each[1];
  const axisOf = (v: Vec3): number => (v.filter((c) => Math.abs(c) > 1e-9).length === 1 ? v.findIndex((c) => Math.abs(c) > 1e-9) : -1);
  const [iu, iv] = [axisOf(p.u), axisOf(p.v)];
  const square = iu >= 0 && iv >= 0;
  return {
    note: `1 pixel is ${rounded(each[0], 4)} ft across and ${rounded(each[1], 4)} ft up; places are the ship's own`,
    each,
    place: (axis, at) => {
      if (!square) return null;
      const [i, way, d] = axis === 0 ? [iu, p.u, across(at)] : [iv, p.v, up(at)];
      return { name: `ship ${'xyz'[i]}`, feet: p.origin[i]! + way[i]! * d };
    },
    point: (x, y) => `(${p.origin.map((o, i) => ft(o + p.u[i]! * across(x) + p.v[i]! * up(y))).join(', ')}) ft`,
  };
}

/** The core's refusals without its function's name. */
function asked<T>(f: () => T): T {
  try {
    return f();
  } catch (e) {
    return no((e as Error).message.replace(/^picture\w+: /, ''));
  }
}

function lineOf(v: Record<string, unknown>, [w, h]: Pair): { from: Pair; to: Pair; said: string; axis: 0 | 1 | null } {
  const l = given(v, LINE, 'line');
  const keys = Object.keys(l).sort().join();
  // A whole number is a row or column of pixels, whose middle is half a pixel on.
  const middle = (x: unknown, field: string): number => (typeof x !== 'number' || !Number.isFinite(x) ? no(`line.${field} must be a number`) : Number.isInteger(x) ? x + 0.5 : x);
  if (keys === 'row') {
    const y = middle(l.row, 'row');
    return { from: [0, y], to: [w, y], said: `Edges along row ${String(l.row)}, from the left`, axis: 0 };
  }
  if (keys === 'column') {
    const x = middle(l.column, 'column');
    return { from: [x, 0], to: [x, h], said: `Edges along column ${String(l.column)}, from the top`, axis: 1 };
  }
  if (keys !== 'from,to') no('line is { row }, { column } or { from, to }');
  const from = pair(l.from, 'line.from'), to = pair(l.to, 'line.to');
  return { from, to, said: `Edges from (${from.map(px).join(', ')}) to (${to.map(px).join(', ')})`, axis: null };
}

function tellLine(bytes: Uint8Array, v: Record<string, unknown>, size: Pair, contrast: number | undefined, scale: Scale | null): string {
  const { from, to, said, axis } = lineOf(v, size);
  const edges = asked(() => pictureEdges(bytes, from, to, contrast === undefined ? {} : { contrast }));
  if (!edges.length) return `${said}: none of that contrast.`;
  const dir = [to[0] - from[0], to[1] - from[1]];
  const long = Math.hypot(...dir);
  const rows = edges.slice(0, MAX_EDGES).map((e, i) => {
    const [x, y] = e.at;
    const at = axis === 0 ? `x ${px(x)}` : axis === 1 ? `y ${px(y)}` : `x ${px(x)}, y ${px(y)}`;
    let feet = '';
    if (scale) {
      const places = (axis === null ? [0, 1] as const : [axis]).map((a) => scale.place(a, e.at[a]));
      feet = places.some((p) => p === null) ? ` (${scale.point(x, y)})` : ` (${places.map((p) => `${p!.name} ${ft(p!.feet)} ft`).join(', ')})`;
    }
    const since = i === 0 ? null : e.along - edges[i - 1]!.along;
    const gap = since === null ? '' : `, ${px(since)} px after the last${scale ? ` (${ft((since * Math.hypot(dir[0]! * scale.each[0], dir[1]! * scale.each[1])) / long)} ft)` : ''}`;
    return `${at}${feet}${gap}: ${color(e.before)} to ${color(e.after)}`;
  });
  if (edges.length > rows.length) rows.push(`and ${edges.length - rows.length} more; a higher contrast leaves out the weak ones.`);
  return `${said}:\n${rows.join('\n')}`;
}

/** How many pixels the color takes to go from a tenth to nine tenths of a piece's own at its ends: the middle one of all of them. */
function fadeAtEnds(bytes: Uint8Array, background: readonly number[], stations: readonly { at: number; spans: readonly (readonly [number, number])[] }[], rows: boolean): number {
  const { width, height, pixels } = readPicture(bytes);
  const long = rows ? width : height;
  const fades: number[] = [];
  for (const s of stations) {
    const line = Math.floor(s.at);
    const far = (k: number): number => {
      if (k < 0 || k >= long) return 0;
      const i = 4 * (rows ? line * width + k : k * width + line);
      return Math.hypot(...background.map((b, c) => pixels[i + c]! - b));
    };
    for (const [a, b] of s.spans) {
      for (const [first, into] of [[Math.floor(a), 1], [Math.ceil(b) - 1, -1]] as const) {
        let top = first;
        while (Math.abs(top - first) < 32 && far(top + into) - far(top) > 0.05 * far(top + into)) top += into;
        const full = far(top);
        let fade = 0;
        // Outward from the full color, down to the ground.
        for (let k = top; Math.abs(top - k) < 32 && far(k) > 0.1 * full && far(k) <= far(k + into); k -= into) if (far(k) < 0.9 * full) fade++;
        fades.push(fade);
      }
    }
  }
  fades.sort((x, y) => x - y);
  return fades[Math.floor(fades.length / 2)] ?? 0;
}

function tellOutline(bytes: Uint8Array, v: Record<string, unknown>, contrast: number | undefined, scale: Scale | null): { unclear: string } | { text: string } {
  const o = given(v, OUTLINE, 'outline');
  if (o.along !== 'rows' && o.along !== 'columns') no('outline.along is rows or columns');
  for (const k of ['range', 'background']) if (o[k] !== undefined) pair(o[k], `outline.${k}`);
  for (const k of ['stations', 'every']) if (o[k] !== undefined && typeof o[k] !== 'number') no(`outline.${k} must be a number`);
  const r = asked(() => pictureOutline(bytes, { ...o, ...(contrast === undefined ? {} : { contrast }) } as Parameters<typeof pictureOutline>[1]));
  if ('unclear' in r) return { unclear: r.unclear };
  const rows = o.along === 'rows';
  // A station lies at a place down the picture, its pieces across it, or the other way round.
  const [station, across, wide] = rows ? [1, 0, 'wide'] as const : [0, 1, 'high'] as const;
  const name = ['x', 'y'] as const;
  const piece = (at: number, [a, b]: readonly [number, number]): string => {
    const said = `${name[across]} ${px(a)} to ${px(b)}, ${px(b - a)} px ${wide}`;
    if (!scale) return said;
    const [p, q] = [scale.place(across, a), scale.place(across, b)];
    const ends = p && q ? `${p.name} ${ft(p.feet)} to ${ft(q.feet)} ft` : rows ? `${scale.point(a, at)} to ${scale.point(b, at)}` : `${scale.point(at, a)} to ${scale.point(at, b)}`;
    return `${said} (${ends}, ${ft((b - a) * scale.each[across])} ft ${wide})`;
  };
  const lines = r.stations.map((s) => {
    const place = scale?.place(station, s.at);
    return `${name[station]} ${px(s.at)}${place ? ` (${place.name} ${ft(place.feet)} ft)` : ''}: ${s.spans.length ? s.spans.map((x) => piece(s.at, x)).join('; ') : 'nothing'}${s.faint.map(([a, b]) => `; faint traces in the gap ${name[across]} ${px(a)} to ${px(b)}`).join('')}`;
  });
  const faint = r.stations.filter((s) => s.faint.length).length;
  if (faint) lines.unshift(`At ${faint} of ${r.stations.length} stations a gap holds faint traces, so it may be a pale part of the shape and no gap: look with zoom, and try a lower contrast.`);
  const fade = fadeAtEnds(bytes, r.background, r.stations, rows);
  if (fade >= SOFT_PX) lines.unshift(`The edges are soft, fading over about ${fade} px${scale ? ` (${ft(fade * scale.each[across])} ft)` : ''}: each is told half way through its fade, and may be up to ${px(fade / 2)} px either way.`);
  return { text: `Outline along ${String(o.along)}, against the background ${color(r.background)}; ${Math.round(r.unsure * 100)}% of the edge is unsure:\n${lines.join('\n')}` };
}

const measurePicture: ToolDef = {
  name: NAME,
  description:
    'Measures a drawing or photo (a file or a reference picture) by the pixel: zoom enlarges a region with a ruler, line gives the edges along it to a tenth of a pixel, outline where the shape starts and ends, gaps kept. One of them a call. ' +
    "Pixels count from the top left. With scale, or a reference's own, answers are in feet too. Changes nothing.",
  more:
    'Pixel n covers n to n + 1, so row 50 is measured at y 50.5; a line or a station names its row or column by that middle. ' +
    'A reference picture answers in the ship\'s coordinates, by the size and place it has in the scene; scale is for files. Without a zero, scale counts right and up from the bottom left corner. ' +
    'A photo taken at an angle has no single scale: what is nearer is larger. Take only pixels and proportions from it, and feet from a drawing or a photo square to the ship.\n' +
    'contrast is the distance of two colors in red, green and blue levels, 1 to 441. zoom keeps pixels as sharp squares; a region of over about 1,000 pixels is shown smaller. ' +
    'line finds changes between two level colors, over up to a few pixels; a slow shading is no edge. Edges closer than about three pixels, going the same way, count as one. ' +
    'outline takes all that differs from the background by contrast, labels and arrows too: give range to keep to one view of a sheet. An end is told half way between the background and the line or fill there, at any contrast. Lone specks of a few pixels are paper grain, and left out. The inside of a line drawing that is as white as its paper is a gap. ' +
    'A part painted nearly as pale as the background comes out as a gap or a notch. Where traces of it show, the answer says at which stations: look there with zoom, and try a lower contrast (10, or 5 on a clean drawing), or a background point where the ground has a color of its own. Where it is quite as white as the ground no setting finds it: go by the stations beside it, the other side of the ship, or another view. ' +
    'The background is the color of the corners, or at the background point given. The unsure share is the edge that could be a pixel or more away; when the shape can\'t be told, the answer says so and gives no numbers. ' +
    'A photo is measured upright, clear pixels as white. run_script\'s api.readPicture gives the pixels themselves.',
  inputSchema: objectSchema(FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const f = readInput(NAME, FIELDS, input);
    if ((f.file === undefined) === (f.reference === undefined)) no('give file or reference, one of them');
    if ([f.zoom, f.line, f.outline].filter((x) => x !== undefined).length !== 1) no('give one of zoom, line and outline');
    if (f.reference !== undefined && f.scale !== undefined) no('a reference picture has a scale of its own; leave out scale, or change the picture\'s size with add_or_change_reference');
    const plane = f.reference === undefined ? null : planeById(s, NAME, f.reference);
    let bytes: Uint8Array;
    if (plane) bytes = await readPlanePicture(s, NAME, plane);
    else {
      try {
        bytes = await s.files.read(f.file!, { maxBytes: MAX_BYTES });
      } catch (e) {
        return no((e as Error).message);
      }
    }
    const name = plane ? `${plane.id} (${s.fullPath(plane.file)})` : await s.readPath(f.file!);
    const size = asked(() => pictureSize(bytes));
    const scale = plane ? scaleOfPlane(plane, size) : f.scale === undefined ? null : scaleByPoints(f.scale, size[1]);
    const head = `${name}, ${size[0]} x ${size[1]} pixels${scale ? `; ${scale.note}` : ''}.`;
    if (f.zoom !== undefined) {
      const [x, y, w, h] = numbers(f.zoom, 4, 'zoom') as [number, number, number, number];
      const png = asked(() => pictureZoom(bytes, [x, y, w, h]));
      const said = `${head}\nShown: x ${px(x)} to ${px(x + w)}, y ${px(y)} to ${px(y + h)}, with the picture's own pixels on the ruler.`;
      // A copy that owns its buffer, as every tool result carrying PNG bytes is.
      return { text: said, images: [{ png: new Uint8Array(png), description: said }] };
    }
    if (f.line !== undefined) return { text: `${head}\n${tellLine(bytes, f.line, size, f.contrast, scale)}` };
    const told = tellOutline(bytes, f.outline!, f.contrast, scale);
    return { text: 'unclear' in told ? `The shape in ${name} can't be told from its background: ${told.unclear}.` : `${head}\n${told.text}` };
  },
};

/** measure_picture. */
export const measurePictureTools: readonly ToolDef[] = Object.freeze([measurePicture]);
