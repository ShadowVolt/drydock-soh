// SPDX-License-Identifier: MIT
// draw_picture: a picture the core draws from a list of simple steps (drawPicture), of any size, put where the caller says:
// a new layer of a texture, a layer's picture, a new repeating texture on faces, or nowhere, to try it. It is drawn before
// anything is changed or written, by the session's `drawer` where the host has one (the app's runs it in a thread of its
// own, since a large picture takes seconds).
import {
  addLayer, applyTexture, commandOf, drawPicture, setLayerImage, surfaceOf,
  type ApplyTextureOptions, type DrawnFrom, type DrawnPicture, type SurfaceEntry, type UvSelection,
} from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { wholeSelections } from './faces';
import { APPLY_PROJECTION, placeTexture, UV_FACES_SCHEMA } from './surface';

const count = (n: number): string => Math.round(n).toLocaleString('en-US');
const feet = (n: number): string => String(Math.round(n * 1000) / 1000);
/** The longest side of the small picture in the answer. */
const PREVIEW_PX = 384;

const ONE_OR_TWO = { anyOf: [{ type: 'number' }, { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 }] };
const TWO = { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 } as const;
const MASK = { anyOf: [{ type: 'string' }, { type: 'object', properties: { step: { type: 'string' }, invert: { type: 'boolean' } }, required: ['step'], additionalProperties: false }] };

/** One step: every kind's fields in one list, since one a kind would say the common ones ten times. The core refuses a field a kind doesn't have. */
const STEP: JsonSchema = {
  type: 'object',
  properties: {
    kind: { enum: ['fill', 'gradient', 'noise', 'lines', 'threads', 'shape', 'scatter', 'blur', 'levels', 'warp'] },
    name: { type: 'string', description: 'so that later steps can use its gray; a step with neither color nor ramp is only that' },
    color: { description: "[r, g, b] or [r, g, b, a], 0 to 255, or the name of one of the design's colors: laid as strongly as the gray says" },
    ramp: { type: 'array', items: { type: 'array' }, description: '[[0, color], ..., [1, color]]: the gray picks the color; in place of color' },
    blend: { enum: ['normal', 'multiply', 'screen', 'overlay'] },
    opacity: { type: 'number' },
    mask: { anyOf: [...MASK.anyOf, { type: 'array', items: MASK }], description: "an earlier step's name, { step, invert: true }, or a list, multiplied" },
    of: { type: 'string', description: 'blur, levels, warp: the step whose gray to change; left out, the picture so far' },
    seed: { type: 'integer' },
    size: { ...ONE_OR_TWO, description: 'noise, warp: a blotch, or [across, down]; box, ellipse: [width, height]' },
    form: { enum: ['soft', 'ridges', 'cells', 'edges'], description: 'noise' },
    octaves: { type: 'integer', description: 'noise, warp: 1 to 8, each finer and fainter' },
    from: { ...TWO, description: 'gradient: the place where it is 0; levels: [dark, light] as they are' },
    to: { ...TWO, description: 'gradient: the place where it is 1; levels: [dark, light] as they become' },
    round: { type: 'boolean', description: 'gradient: from the middle out' },
    middle: { type: 'number', description: 'levels: over 1 lifts the middle grays' },
    spacing: { ...ONE_OR_TWO, description: 'lines; threads: [of those that run down, of those that run across]' },
    width: { ...ONE_OR_TWO, description: 'lines, a path; threads: as spacing' },
    angle: { type: 'number', description: 'lines: degrees clockwise; 0 runs across' },
    profile: { enum: ['flat', 'round', 'ramp'], description: 'lines: across one, all light, light in the middle, or dark to light' },
    over: { type: 'integer', description: 'threads: how many a down thread goes over' },
    under: { type: 'integer', description: 'threads: how many it then goes under' },
    shift: { type: 'number', description: 'threads: how many threads the next one is moved on; lines; a grid: every second row' },
    show: { enum: ['both', 'down', 'across'], description: 'threads: whose gray this is' },
    shape: { enum: ['box', 'ellipse', 'polygon', 'path'], description: 'shape, scatter' },
    corner: { type: 'number' },
    points: { type: 'array', items: TWO, description: "polygon, path: from the shape's place" },
    closed: { type: 'boolean' },
    outline: { type: 'number', description: 'only a rim this wide' },
    at: { type: 'array', description: 'shape: [x, y], or a list of them' },
    every: { ...ONE_OR_TWO, description: 'shape: a grid over the whole picture, [across, down]' },
    turn: { ...ONE_OR_TWO, description: 'degrees clockwise; scatter: [least, most]' },
    count: { type: 'integer', description: 'scatter' },
    grow: { ...TWO, description: 'scatter: [least, most] times its size' },
    tone: { ...TWO, description: 'scatter: [least, most] of its gray' },
    where: { type: 'string', description: "scatter: a step's name; where that is light, a shape is likely" },
    by: { ...ONE_OR_TWO, description: 'blur, warp: how far, or [across, down]' },
    soft: { type: 'number', description: 'over what length an edge fades' },
    vary: { type: 'number', description: 'lines, threads, shape: 0 to 1, a gray of its own for each, from 1 - vary to 1' },
  },
  required: ['kind'],
  additionalProperties: false,
};

const FIELDS = {
  width: { type: 'integer', description: "pixels, 1 to 2048; the layers' own when left out with texture" },
  height: { type: 'integer', description: 'pixels, 1 to 2048, whatever the width is' },
  steps: { type: 'array', required: true, description: 'what to draw, from the bottom up', items: STEP },
  px_per_ft: { type: 'number', description: 'the pixels to a foot: with it every length in the steps is in inches, without it in pixels' },
  repeats: { type: 'object', description: "true (the default) for a picture without a seam, 'across' or 'down' for that way alone, false", schema: { enum: [true, false, 'across', 'down'] } },
  texture: { type: 'string', description: 'a texture painted in layers, by id (like tex-3): the picture becomes a new image layer on top' },
  layer: { type: 'string', description: 'with texture: the paint or image layer (like layer-2) whose picture it replaces' },
  faces: { type: 'array', description: 'in place of texture: the faces to put it on as a new texture, e.g. [{ part: 12 }]', schema: UV_FACES_SCHEMA },
  size: { type: 'number', description: 'with faces: feet across one repeat; width / px_per_ft when left out' },
  projection: { type: 'string', description: `with faces: ${APPLY_PROJECTION}` },
  name: { type: 'string', description: "the new layer's or texture's name" },
} as const;

/** The picture's steps with each color given by name as that color of the design's. */
function withColors(steps: readonly unknown[], entry: SurfaceEntry | null): unknown[] {
  const color = (c: unknown, n: number): unknown => {
    if (typeof c !== 'string') return c;
    const colors = entry?.colors ?? {};
    if (!Object.hasOwn(colors, c)) {
      const names = Object.keys(colors);
      throw new ToolRefused(`draw_picture: step ${n + 1} names the color "${c}", and the design has ${names.length ? `only ${names.join(', ')}` : 'no named colors'}. Give [red, green, blue]. Nothing was drawn.`);
    }
    return colors[c];
  };
  return steps.map((s, n) => {
    if (s === null || typeof s !== 'object' || Array.isArray(s)) return s;
    const { color: flat, ramp, ...rest } = s as Record<string, unknown>;
    return {
      ...rest,
      ...(flat === undefined ? {} : { color: color(flat, n) }),
      ...(ramp === undefined ? {} : { ramp: Array.isArray(ramp) ? ramp.map((r: unknown) => (Array.isArray(r) && r.length === 2 ? [r[0], color(r[1], n)] : r)) : ramp }),
    };
  });
}

const drawPictureTool: ToolDef = {
  name: 'draw_picture',
  description:
    'Draws a picture (1 to 2048 px a side) from a list of simple steps and shows it small. It goes on a new layer of a texture (texture), in place of a layer\'s picture (texture and layer), or on faces as a new repeating texture (faces); with none of these it is only drawn, to try it, and nothing changes. ' +
    "The game lights the surface, so draw no shade, shadow or highlight. Read tool_help draw_picture before the first one: it has each kind's fields.",
  more: "Each step makes a gray over the whole picture (noise, lines, crossing threads, shapes, a gradient) and lays a color or a ramp of colors by it; later steps use it by name, as a mask or to blur, level or warp. It repeats without a seam unless repeats says otherwise. How a material is put together from the steps is yours. " +
    'Lengths are pixels, or all inches with px_per_ft; x runs right and y down from the top left corner; angles are degrees, clockwise. Steps are laid from the bottom up on a clear picture. ' +
    'Every step: name, color or ramp, blend, opacity, mask. color is laid as strongly as the gray says; with ramp, [[0, color], [1, color]], the gray picks the color. A step\'s gray, as others read it, has its own mask in it. A step with neither color nor ramp is not drawn and needs a name. ' +
    'fill: gray 1 everywhere. ' +
    'gradient: from and to, [x, y]; round: true goes from the middle (from) to the rim (to). A straight one can\'t run in a direction the picture repeats in. ' +
    "noise: size of a blotch, a number or [across, down] (long one way gives streaks); form 'soft', 'ridges' (thin light lines), 'cells' (patches of one gray each) or 'edges' (dark at the borders between patches); octaves 1 to 8, 3 by default; seed. " +
    "lines: spacing, width (half the spacing), angle (0 runs across, 90 down), profile 'flat', 'round' (light in the middle) or 'ramp' (dark to light), shift, soft, vary, seed. " +
    "threads: two sets that cross; spacing and width, each a number or [of those that run down, of those that run across]; over and under, how many a down thread passes over and then under (1 and 1); shift, how many threads the next one is moved on (1); show 'both', 'down' or 'across', so that each set gets a step and a color of its own; soft, vary, seed. " +
    "shape: shape 'box' or 'ellipse' with size, corner for a box; 'polygon' or 'path' with points, width and closed for a path; outline for a rim alone; turn; soft; at, a place or a list of places, or every, a grid's spacing [across, down], with shift for every second row; vary, seed. " +
    'scatter: a shape as above, count times by seed; grow, turn and tone are [least, most]; where names a step whose light places are the likely ones. ' +
    'blur: by, how far an edge spreads. levels: from [dark, light] becomes to [dark, light], 0 to 1; the same number twice in from is a hard threshold; middle over 1 lifts the middle grays. warp: moves things by soft noise, by at most, size of the waves, octaves, seed. These three change the gray of the step named in of, or without of the picture so far. ' +
    'vary (0 to 1) gives each line, thread or shape its own gray, from 1 - vary to 1; a ramp then gives each its own color. ' +
    "Where the picture repeats, spacings and blotches move to the nearest size that comes out whole, and the answer says so when that is over 2%; what lies over an edge comes in on the other side. " +
    'The same steps give the same picture; change seed for another one like it. A named color of the design can stand for [r, g, b]. ' +
    'Twenty steps at 2048 x 2048 are within what one call may do; past that it is refused before anything is drawn, with what to make smaller. Try a picture at a small size first: with px_per_ft halved with the size, the steps stay as they are. ' +
    'A new texture comes in with at most 256 colors, a byte a pixel. A layer costs the design nothing; only its sheet does.',
  inputSchema: objectSchema(FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'draw_picture';
    // repeats is one of several types, so it is read apart from the rest.
    const { repeats, ...rest } = (input !== null && typeof input === 'object' && !Array.isArray(input) ? input : {}) as Record<string, unknown>;
    const { repeats: _several, ...plain } = FIELDS;
    void _several;
    const f = readInput(tool, plain, rest);
    if (f.texture !== undefined && f.faces !== undefined) throw new ToolRefused(`${tool}: give texture (for a layer of it) or faces (for a new texture), not both`);
    if (f.layer !== undefined && f.texture === undefined) throw new ToolRefused(`${tool}: layer needs texture, the one it is a layer of`);
    if (f.faces === undefined && (f.size !== undefined || f.projection !== undefined)) throw new ToolRefused(`${tool}: size and projection go with faces`);
    if (f.name !== undefined && (f.layer !== undefined || (f.texture === undefined && f.faces === undefined))) throw new ToolRefused(`${tool}: name is for a new layer (texture without layer) or a new texture (faces)`);

    const placed = f.texture !== undefined || f.faces !== undefined;
    const doc = placed ? s.requireDoc(tool) : s.doc;
    const entry = doc ? surfaceOf(doc.design as never, doc.companion as never) : null;
    let own: readonly [number, number] | null = null;
    if (f.texture !== undefined) {
      const t = entry!.textures.find((x) => x.id === f.texture);
      if (!t) throw new ToolRefused(`${tool}: there is no texture ${f.texture}; palette_report lists them. Nothing was drawn.`);
      const stack = 'stack' in t.source ? entry!.stacks?.[t.source.stack] : undefined;
      if (!stack) throw new ToolRefused(`${tool}: ${t.name} isn't painted in layers; start_texture_layers makes it so. Nothing was drawn.`);
      const layer = f.layer === undefined ? null : stack.layers.find((l) => l.id === f.layer);
      if (layer === undefined) throw new ToolRefused(`${tool}: ${t.name} has no layer ${f.layer}; it has ${stack.layers.map((l) => l.id).join(', ')}. Nothing was drawn.`);
      if (layer?.kind === 'fill') throw new ToolRefused(`${tool}: ${f.layer} is a fill layer, which holds no picture. Leave layer out for a new one. Nothing was drawn.`);
      own = stack.size;
    }
    const width = f.width ?? own?.[0], height = f.height ?? own?.[1];
    if (width === undefined || height === undefined) throw new ToolRefused(`${tool}: width and height are needed, in pixels`);
    if (own && (width !== own[0] || height !== own[1])) throw new ToolRefused(`${tool}: the layers of ${f.texture} are ${count(own[0])} x ${count(own[1])} px; leave width and height out, or change the layers' size with resize_texture_layers. Nothing was drawn.`);

    const from = {
      width, height, steps: withColors(f.steps, entry),
      ...(f.px_per_ft === undefined ? {} : { pxPerFt: f.px_per_ft }),
      ...(repeats === undefined || repeats === null ? {} : { repeats }),
    } as unknown as DrawnFrom;
    const repeating = from.repeats !== false;
    const across = f.size ?? (f.px_per_ft === undefined ? undefined : width / f.px_per_ft);
    let faces = f.faces === undefined ? null : wholeSelections(doc!.design, f.faces as unknown as UvSelection[]);
    const folder = faces ? s.designFolder() : null;
    if (faces && folder === null) throw new ToolRefused(`${tool}: the design has no folder yet, so it has no textures folder; save it first or open a project folder`);

    const d: DrawnPicture = await (s.drawer ?? (async (p, o) => drawPicture(p, o)))(from, { preview: PREVIEW_PX });
    const said = [
      `Drew ${count(width)} x ${count(height)} px in ${count(f.steps.length)} ${f.steps.length === 1 ? 'step' : 'steps'}: ${count(d.colors)} ${d.colors === 1 ? 'color' : 'colors'}; as a texture ${count(d.bytes)} bytes of the game's memory${d.colors > 256 ? ', in the 256 colors it is reduced to' : ''}.`,
      ...d.notes,
    ];
    const images = [
      { png: d.preview!.whole, description: `The whole picture${d.preview!.piece ? ', made smaller' : ''}.` },
      ...(d.preview!.piece ? [{ png: d.preview!.piece, description: 'A piece from its middle at its own pixels.' }] : []),
    ];
    const done = (r: ToolResult): ToolResult => ({ ...r, text: [...said, r.text].join('\n'), images });
    if (f.texture !== undefined) {
      return done(await s.edit('draw picture', [f.layer === undefined ? addLayer(f.texture, { kind: 'image', name: f.name ?? 'Drawn', png: d.png }) : setLayerImage(f.texture, f.layer, d.png)]));
    }
    if (!faces) return done({ text: 'Nothing was changed. Call again with texture (and layer) or faces to put it somewhere.' });

    const name = f.name ?? 'Drawn';
    const opts: ApplyTextureOptions = {
      ...(f.projection === undefined ? {} : { projection: f.projection as ApplyTextureOptions['projection'] }),
      ...(repeating && across !== undefined ? { size: across } : f.size === undefined ? {} : { size: f.size }),
    };
    // Checked before a file is written, and on the design as it is now: the user may have changed the part while the picture was drawn.
    faces = wholeSelections(s.requireDoc(tool).design, f.faces as unknown as UvSelection[]);
    commandOf(applyTexture(faces, { png: d.png, name, repeats: repeating }, opts));
    const file = await placeTexture(s, tool, folder!, `${name}.png`, d.png);
    const r = await s.edit('draw picture', [applyTexture(faces, { png: d.png, file, name, repeats: repeating }, opts)]);
    if (repeating && across !== undefined) {
      said.push(`One repeat is ${feet(across)} ft across.${f.projection === undefined ? " Faces whose UVs were kept show it at the size those give; projection 'repeat' lays them at this one." : ''}`);
    }
    said.push(`Its file is ${s.fullPath(file)}.`);
    return done(r);
  },
};

export const drawTools: readonly ToolDef[] = Object.freeze([drawPictureTool]);
