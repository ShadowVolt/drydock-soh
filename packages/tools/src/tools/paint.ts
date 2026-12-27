// SPDX-License-Identifier: MIT
// The paint tools that read a picture file (Surface C Task 18A): add_layer, whose image layers take a PNG, and
// set_layer_image, which puts one in a layer that is there. Both are core's edits (addLayer, setLayerImage), whose pictures are
// bytes JSON can't carry; the file is read through the session's FileAccess. A picture of another size than the layers is
// refused, with both sizes and what `fit` can do, so the choice is the caller's. set_layer is here too, since a text's font is a
// file and a display's ship is its outline (sheets.ts layerFields). The other layer edits are generated from the
// core's registry (tools/edits.ts).
import { addLayer, EDIT_DOCS, pngSize, setLayer, setLayerImage, surfaceOf, type LayerPatch, type NewLayer } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { layerFields, layerSchema } from './sheets';

/** The largest picture read, as every other read of one. */
const MAX_IMAGE_BYTES = 64 * 1024 * 1024;
const px = (w: number, h: number): string => `${w.toLocaleString('en-US')} x ${h.toLocaleString('en-US')}`;

const FIT = { type: 'string', description: "for a picture that isn't the layers' size: 'resample' stretches it over all of them, 'middle' keeps its pixels, centered, cut at the edges; left out, such a picture is refused" } as const;
type Fit = 'resample' | 'middle';

/** The PNG at `path`, for a layer of texture `texture`; refused when it isn't the layers' size and no `fit` says what to do. */
async function pictureFor(s: Session, tool: string, texture: string, path: string, fit: Fit | undefined): Promise<Uint8Array> {
  const png = await s.files.read(path, { maxBytes: MAX_IMAGE_BYTES });
  const doc = s.requireDoc(tool);
  const entry = surfaceOf(doc.design as never, doc.companion as never);
  const t = entry.textures.find((x) => x.id === texture);
  const stack = t && 'stack' in t.source ? entry.stacks?.[t.source.stack] : undefined;
  const [w, h] = pngSize(png);
  // With no layers there, the edit's own refusal says so.
  if (stack && fit === undefined && (w !== stack.size[0] || h !== stack.size[1])) {
    throw new ToolRefused(`${tool}: ${await s.readPath(path)} is ${px(w, h)} px, and the layers of ${t!.name} are ${px(stack.size[0], stack.size[1])}. Call again with fit: 'resample' to stretch it over them, or 'middle' to keep its pixels, centered. Nothing was changed.`);
  }
  return png;
}

function fitOf(tool: string, v: string | undefined): Fit | undefined {
  if (v !== undefined && v !== 'resample' && v !== 'middle') throw new ToolRefused(`${tool}: fit is 'resample' or 'middle'`);
  return v;
}

/** addLayer's layer as the core documents it, less its picture, which comes from a file here. */
const LAYER_SCHEMA = ((): JsonSchema => {
  const doc = EDIT_DOCS.addLayer.params.layer as JsonSchema & { properties: Record<string, JsonSchema> };
  const { png: _png, fit: _fit, ...properties } = doc.properties;
  void [_png, _fit];
  return layerSchema({ ...doc, properties } as JsonSchema, true);
})();

const ADD_FIELDS = {
  texture: { type: 'string', required: true, description: 'the texture, by id (like tex-3); it has to be painted in layers (start_texture_layers)' },
  layer: { type: 'object', required: true, description: "the layer; an 'image' layer takes its picture from image", schema: LAYER_SCHEMA },
  image: { type: 'string', description: "an image layer's picture: a PNG file, a full path or relative to the design's folder" },
  fit: FIT,
} as const;

const addLayerTool: ToolDef = {
  name: 'add_layer',
  description:
    `${EDIT_DOCS.addLayer.summary} Texts and displays stay editable: set_layer changes their words. An 'image' layer's picture is read from a PNG file (image) and kept in full color; ` +
    'one of another size than the layers is refused unless fit says what to do with it.',
  more: "The PNG file itself is left as it is: the layer gets a file of its own in the textures folder at the next save. A text is drawn as large as fits its box; draw it to measure with a rect as high as 1.4 times the capitals you want. A font file is copied into the textures folder.",
  inputSchema: objectSchema(ADD_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'add_layer';
    const f = readInput(tool, ADD_FIELDS, input);
    const fit = fitOf(tool, f.fit);
    s.requireDoc(tool);
    const given = f.layer as Record<string, unknown>;
    for (const k of ['png', 'fit']) if (Object.hasOwn(given, k)) throw new ToolRefused(`${tool}: give ${k === 'png' ? 'the picture as image, a PNG file' : 'fit'} beside layer, not in it`);
    if ((given.kind === 'image') !== (f.image !== undefined)) throw new ToolRefused(`${tool}: ${given.kind === 'image' ? 'an image layer needs image, a PNG file' : "image is for a layer of kind 'image'"}`);
    if (given.kind === 'screen' && (given.screen as { style?: unknown } | undefined)?.style == null) throw new ToolRefused(`${tool}: a display needs its style: 'plain', 'lcars' or one of your own, as the user's references have it. Nothing was changed.`);
    if (f.image === undefined) return s.edit('add layer', [addLayer(f.texture, (await layerFields(s, tool, given)) as unknown as NewLayer)]);
    const png = await pictureFor(s, tool, f.texture, f.image, fit);
    const stem = (f.image.split(/[\\/]/).pop() ?? '').replace(/\.[^.]*$/, '').trim();
    return s.edit('add layer', [addLayer(f.texture, { ...(stem && given.name === undefined ? { name: stem } : {}), ...given, png, ...(fit ? { fit } : {}) } as unknown as NewLayer)]);
  },
};

const PATCH_FIELDS = {
  texture: { type: 'string', required: true, description: 'the texture, by id (like tex-3)' },
  layer: { type: 'string', required: true, description: 'the layer, by id (like layer-2)' },
  patch: { type: 'object', required: true, description: 'what to change; what is left out stays', schema: layerSchema(EDIT_DOCS.setLayer.params.patch as JsonSchema, false) },
} as const;

const setLayerTool: ToolDef = {
  name: 'set_layer',
  description: `${EDIT_DOCS.setLayer.summary} mask, fill, text and screen are as add_layer tells; of text and screen, too, only what you give changes, and null puts a field back.`,
  more: 'tool_help add_layer tells what each field of mask, fill, text and screen is. The sheet the game gets changes at the next commit or save.',
  inputSchema: objectSchema(PATCH_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'set_layer';
    const f = readInput(tool, PATCH_FIELDS, input);
    s.requireDoc(tool);
    return s.edit('set layer', [setLayer(f.texture, f.layer, (await layerFields(s, tool, f.patch)) as LayerPatch)]);
  },
};

const SET_FIELDS = {
  texture: { type: 'string', required: true, description: 'the texture, by id (like tex-3)' },
  layer: { type: 'string', required: true, description: 'the layer, by id (like layer-2): a paint or an image layer' },
  image: { type: 'string', required: true, description: "the picture: a PNG file, a full path or relative to the design's folder" },
  fit: FIT,
} as const;

const setLayerImageTool: ToolDef = {
  name: 'set_layer_image',
  description:
    "Replaces the pixels of a paint or image layer with a PNG file: a picture changed in another program, say. The texture's sheet changes at the next commit or save.",
  inputSchema: objectSchema(SET_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'set_layer_image';
    const f = readInput(tool, SET_FIELDS, input);
    const fit = fitOf(tool, f.fit);
    s.requireDoc(tool);
    const png = await pictureFor(s, tool, f.texture, f.image, fit);
    return s.edit('set layer image', [setLayerImage(f.texture, f.layer, png, fit ? { fit } : undefined)]);
  },
};

/** The paint tools that read files, and set_layer. */
export const paintTools: readonly ToolDef[] = Object.freeze([addLayerTool, setLayerTool, setLayerImageTool]);
