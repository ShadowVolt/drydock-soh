// SPDX-License-Identifier: MIT
// The Surface workspace's tools (design 2026-12-14 §7): add_texture puts an image (a PNG file or one the core draws) in
// the design's textures folder unchanged and adds it to the texture list; preview_image says what an image becomes at
// a depth, whether the change shows and what it costs, changing nothing. Every file goes through the session's
// FileAccess; every figure comes from the core api (previewImage). apply_texture, pack_palette, replace_texture_image and
// palette_report (Surface A Task 3) place, pack and report; the Session fills the source images the edits redraw from.
import { join } from 'node:path';
import {
  addTexture, applyTexture, commandOf, EDIT_DOCS, imageBudget, layerFiles, packPalette, paletteReport, planPack, pngSize, previewImage, replaceTextureImage,
  type AddTextureOptions, type ApplyTextureOptions, type PaletteReport, type UvSelection,
} from '@drydock-soh/core/api';
import { FileRefused } from '../files';
import type { Session } from '../session';
import { TEXTURE_FOLDER } from '../surface-sources';
import { wholeSelections } from './faces';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { IMAGE_SOURCE, imageOf, withGenerate } from './pipeline';

const NL = '\n';
const thousands = (n: number): string => Math.round(n).toLocaleString('en-US');
const plural = (n: number, one: string, many = `${one}s`): string => `${thousands(n)} ${n === 1 ? one : many}`;
/** How many `<name> 2.png`, `<name> 3.png`… are tried before giving up, as the references folder does. */
const MAX_NUMBERED = 999;

const DEPTH_SCHEMA: JsonSchema = { anyOf: [{ const: 'auto' }, { enum: [1, 8, 32] }], description: "'auto' (1-bit for two tones, else 8-bit indexed, the default), 1, 8, or 32 for full color" };

/** A tool's input schema from its fields, with `depth` (one of several types, so read apart from them) and the generator schema. */
const withDepth = (fields: Parameters<typeof objectSchema>[0]): JsonSchema => {
  const o = objectSchema(fields);
  return withGenerate({ ...o, properties: { ...o.properties, depth: DEPTH_SCHEMA } });
};

/** The input's depth: 'auto', 1, 8 or 32, or a refusal naming the tool. Left out is undefined. */
function depthOf(tool: string, v: unknown): 'auto' | 1 | 8 | 32 | undefined {
  if (v === undefined || v === null) return undefined;
  if (v === 'auto' || v === 1 || v === 8 || v === 32) return v;
  throw new ToolRefused(`${tool}: depth must be 'auto', 1, 8 or 32`);
}

/** `input` without `depth`, and its depth: readInput's fields hold one type each. */
function splitDepth(tool: string, input: unknown): { rest: unknown; depth: 'auto' | 1 | 8 | 32 | undefined } {
  if (input === null || typeof input !== 'object' || Array.isArray(input)) return { rest: input, depth: undefined };
  const { depth, ...rest } = input as Record<string, unknown>;
  return { rest, depth: depthOf(tool, depth) };
}

/** A plain file name: the last part of `name` with no characters a system refuses, ending in .png. */
function pngName(name: string): string {
  const last = name.split(/[\\/]/).pop() ?? '';
  // eslint-disable-next-line no-control-regex
  const clean = last.replace(/[<>:"|?*\u0000-\u001f]/g, '_').replace(/^\.+/, '').trim();
  const stem = clean.replace(/\.[^.]*$/, '');
  return `${stem === '' ? 'texture' : stem}.png`;
}

/**
 * Puts `png` in the textures folder of `folder` under `name`, or `<name> 2.png`… when another file of that name has
 * other bytes (the same bytes reuse the file), never writing over a file. A name the design keeps a paint layer in is
 * passed over, whatever its bytes: a picture that shared it would lock the layers. Answers the path from the design's folder.
 * `avoid`: more files no picture may share.
 * save_design places the unsaved images a keep-look edit made the same way (Surface B, pre-flight ruling R11).
 */
export async function placeTexture(s: Session, tool: string, folder: string, name: string, png: Uint8Array, avoid: readonly string[] = []): Promise<string> {
  const plain = pngName(name);
  const stem = plain.slice(0, -4);
  const layers = new Set([...layerFiles(s.requireOpen(tool).companion as never), ...avoid].map((f) => f.toLowerCase()));
  for (let n = 1; n <= MAX_NUMBERED; n++) {
    const file = `${TEXTURE_FOLDER}/${n === 1 ? plain : `${stem} ${n}.png`}`;
    if (layers.has(file.toLowerCase())) continue;
    const path = join(folder, file);
    s.files.check(path);
    let there: Uint8Array | null = null;
    try {
      there = await s.files.read(path);
    } catch (e) {
      if (!(e instanceof FileRefused && e.missing)) throw new ToolRefused(`${tool}: ${(e as Error).message}`);
    }
    if (there !== null) {
      if (there.length === png.length && there.every((b, i) => b === png[i])) return file;
      continue;
    }
    if (await s.files.writeNew(path, png)) return file;
  }
  throw new ToolRefused(`${tool}: every name from ${plain} to ${stem} ${MAX_NUMBERED}.png is taken in the textures folder`);
}

// ------------------------------------------------------------------ add_texture

const ADD_FIELDS = {
  image: { type: 'string', description: IMAGE_SOURCE.image.description },
  generate: { type: 'object', description: 'a texture the core draws: { kind, options }', schema: IMAGE_SOURCE.generate as JsonSchema },
  library: { type: 'integer', description: 'a library texture id (0 to 128), instead of an image' },
  name: { type: 'string', description: "the texture's name; the file's (or the library's) when left out" },
  dither: { type: 'boolean', description: 'dither the color reduction' },
  repeats: { type: 'boolean', description: 'true for a Surface that repeats across faces, false for a Picture laid once; guessed from the image when left out' },
} as const;

const addTextureTool: ToolDef = {
  name: 'add_texture',
  description:
    "Adds a texture to the open design's texture list. An image (a PNG file, or one the core draws) is copied unchanged into the textures folder beside the design (the project folder's for a design never saved); a library texture needs no file. " +
    'The texture takes no palette slot until faces use it. ',
  more: "Answers its id and the import preview: its size, depth, memory, PNG and compressed bytes, and the color change.",
  inputSchema: withDepth(ADD_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'add_texture';
    const { rest, depth } = splitDepth(tool, input);
    const f = readInput(tool, ADD_FIELDS, rest);
    s.requireDoc(tool);
    const sources = [f.image, f.generate, f.library].filter((x) => x !== undefined).length;
    if (sources !== 1) throw new ToolRefused(`${tool}: give exactly one of image (a PNG file), generate ({ kind, options }) and library (an id)`);
    const opts: AddTextureOptions = { ...(depth === undefined ? {} : { depth }), ...(f.dither === undefined ? {} : { dither: f.dither }), ...(f.repeats === undefined ? {} : { repeats: f.repeats }) };
    if (f.library !== undefined) return s.edit('add texture', [addTexture({ library: f.library, ...(f.name === undefined ? {} : { name: f.name }) }, opts)]);
    const folder = s.designFolder();
    if (folder === null) throw new ToolRefused(`${tool}: the design has no folder yet, so it has no textures folder; save it first or open a project folder`);
    const draw = await imageOf(s, imageBudget(tool), tool, 'the input', { image: f.image, generate: f.generate });
    const { png } = draw();
    const fileName = f.image ?? `${String(f.generate?.kind ?? 'texture')}.png`;
    const name = f.name ?? pngName(fileName).slice(0, -4);
    // A generated texture tiles (the generator gives it a repeat size), so it repeats unless asked otherwise.
    const kindOpts: AddTextureOptions = f.generate !== undefined && opts.repeats === undefined ? { ...opts, repeats: true } : opts;
    // The name and options are checked before anything is written, on a library stand-in (the file is always
    // textures/<plain name>), so the image itself is previewed once, by the edit (fix round 1, M1).
    pngSize(png);
    commandOf(addTexture({ library: 0, name }, kindOpts));
    const file = await placeTexture(s, tool, folder, fileName, png);
    const r = await s.edit('add texture', [addTexture({ png, file, name }, kindOpts)]);
    return { ...r, text: `Copied ${f.image === undefined ? 'the drawn texture' : await s.readPath(f.image)} to ${s.fullPath(file)}.${NL}${r.text}` };
  },
};

// ------------------------------------------------------------------ preview_image

const PREVIEW_FIELDS = {
  image: { type: 'string', description: IMAGE_SOURCE.image.description },
  generate: { type: 'object', description: 'a texture the core draws: { kind, options }', schema: IMAGE_SOURCE.generate as JsonSchema },
  dither: { type: 'boolean', description: 'dither the color reduction' },
  max_px: { type: 'integer', description: 'the largest side it comes in at (2048, the game\'s limit, by default and at most)' },
  render: { type: 'boolean', description: 'true to return the image as it would be stored as well; only the numbers otherwise' },
} as const;

const previewImageTool: ToolDef = {
  name: 'preview_texture_import',
  description:
    'Says what an image (a PNG file, or one the core draws) becomes when it comes in at a depth (indexed by default, 1-bit for two tones, 32 for full color): its size, colors before and after, the error and whether it shows, ' +
    'its memory cost, PNG and compressed bytes, whether it looks like a Surface (it tiles) or a Picture, and whether full color is worth it. Changes nothing. With render: true the stored image comes back too.',
  inputSchema: withDepth(PREVIEW_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'preview_texture_import';
    const { rest, depth } = splitDepth(tool, input);
    const f = readInput(tool, PREVIEW_FIELDS, rest);
    const draw = await imageOf(s, imageBudget(tool), tool, 'the input', { image: f.image, generate: f.generate });
    const p = previewImage(draw().png, { ...(depth === undefined ? {} : { depth }), ...(f.dither === undefined ? {} : { dither: f.dither }), ...(f.max_px === undefined ? {} : { maxPx: f.max_px }) });
    const stored = depth === undefined || depth === 'auto' ? p.defaultDepth : depth;
    const lines = [
      `${f.image === undefined ? 'The drawn texture' : await s.readPath(f.image)}: ${thousands(p.size.to[0])} x ${thousands(p.size.to[1])} px at ${stored === 32 ? 'full color' : `${stored}-bit`} (nothing changed).`,
      `Colors: ${thousands(p.colours.before)} before, ${thousands(p.colours.after)} after; error mean ${p.error.mean.toFixed(3)}, worst ${p.error.worst} of 255; ${p.visible ? 'the change shows' : "the change doesn't show"}${p.smoothGradients ? '; it has smooth gradients' : ''}.`,
      `Cost: ${thousands(p.decodedBytes)} bytes of the 120,000,000-byte memory limit, a ${thousands(p.pngBytes)}-byte PNG, about ${thousands(p.compressedBytes)} bytes compressed.`,
      `Kind: ${p.kind === 'surface' ? 'a Surface (it tiles)' : 'a Picture (laid once)'}; ${p.twoTone ? 'two-tone, so 1-bit keeps it' : 'not two-tone'}.`,
      ...p.notes.map((n) => `Note: ${n}`),
    ];
    return { text: lines.join(NL), ...(f.render ? { images: [{ png: p.png, description: `The image as it would be stored: ${p.size.to[0]} x ${p.size.to[1]} px, ${thousands(p.colours.after)} colors.` }] } : {}) };
  },
};

// ------------------------------------------------------------------ apply_texture (Surface A Task 3)

export const UV_FACES_SCHEMA: JsonSchema = EDIT_DOCS.applyTexture.params.faces as JsonSchema;
/** What `projection` says, for each tool that puts a texture on faces. */
export const APPLY_PROJECTION =
  "'keep', 'repeat', 'facing', 'box', 'cylinder', 'plane' or 'fit'; left out, usable UVs are kept, with v scaled for a repeating texture whose shape isn't that of the image the faces show now (so it keeps its proportions), else 'repeat' (by facing, the image's shape kept) for a repeating texture and 'fit' for a picture. 'keep' never changes a UV: use it for UVs laid for this image before it is put on. 'facing' is the game's By Facing, which makes a repeat as high as it is wide, so it squeezes an image that isn't square";

const APPLY_FIELDS = {
  faces: { type: 'array', required: true, description: 'the faces: UV selections, e.g. [{ part: 12, faces: [0, 3] }]', schema: UV_FACES_SCHEMA },
  texture: { type: 'string', description: 'a texture of the list, by id (like tex-3)' },
  image: { type: 'string', description: IMAGE_SOURCE.image.description },
  generate: { type: 'object', description: 'a texture the core draws: { kind, options }', schema: IMAGE_SOURCE.generate as JsonSchema },
  library: { type: 'integer', description: 'a library texture id (0 to 128)' },
  name: { type: 'string', description: "a new picture's name; the file's when left out" },
  projection: { type: 'string', description: APPLY_PROJECTION },
  size: { type: 'number', description: "feet across one repeat, for a repeating texture (refused for a picture); its height follows the image's shape; 2 by default" },
  slot: { type: 'integer', description: 'a palette slot (0 to 14) to put it in; left out, Drydock picks one, repacking the palette when none is free' },
  dither: { type: 'boolean', description: "dither a new image's color reduction" },
} as const;

const applyTextureTool: ToolDef = {
  name: 'apply_texture',
  description:
    "Puts a texture on faces: one of the texture list (texture), a library texture (library), or a new image (image, a PNG file, or generate), which joins the list. Drydock finds it a palette slot, packing the palette again when none is free, and lays the faces' UVs unless they are usable already; projection says how. ",
  more: "Answers the slot, the faces projected, what moved and any color reduced. " +
    "A new image is copied into the textures folder beside the design; it comes in at depth (as add_texture takes it) and is shrunk to the 2048 px limit when larger, with a note. UVs are kept when usable (a repeating texture of another shape than the one shown keeps its proportions; projection 'keep' leaves UVs you laid for it as they are), else laid by 'repeat' (by facing, the image's shape kept) for a repeating texture or fitted (aspect kept, centered) for a picture.",
  inputSchema: withDepth(APPLY_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'apply_texture';
    const { rest, depth } = splitDepth(tool, input);
    const f = readInput(tool, APPLY_FIELDS, rest);
    s.requireDoc(tool);
    const given = [f.texture, f.image, f.generate, f.library].filter((x) => x !== undefined).length;
    if (given !== 1) throw new ToolRefused(`${tool}: give exactly one of texture (an id), image (a PNG file), generate ({ kind, options }) and library (an id)`);
    const opts: ApplyTextureOptions = {
      ...(f.projection === undefined ? {} : { projection: f.projection as ApplyTextureOptions['projection'] }),
      ...(f.size === undefined ? {} : { size: f.size }), ...(f.slot === undefined ? {} : { slot: f.slot }),
    };
    const faces = wholeSelections(s.requireDoc(tool).design, f.faces as unknown as UvSelection[]);
    if ((depth !== undefined || f.dither !== undefined) && f.image === undefined && f.generate === undefined) throw new ToolRefused(`${tool}: depth and dither are for a new image (image or generate); a texture of the list keeps its own`);
    if (f.texture !== undefined) return s.edit('apply texture', [applyTexture(faces, f.texture, opts)]);
    if (f.library !== undefined) return s.edit('apply texture', [applyTexture(faces, { library: f.library }, opts)]);
    const folder = s.designFolder();
    if (folder === null) throw new ToolRefused(`${tool}: the design has no folder yet, so it has no textures folder; save it first or open a project folder`);
    const draw = await imageOf(s, imageBudget(tool), tool, 'the input', { image: f.image, generate: f.generate });
    const { png } = draw();
    const fileName = f.image ?? `${String(f.generate?.kind ?? 'texture')}.png`;
    const name = f.name ?? pngName(fileName).slice(0, -4);
    // The new picture's depth and dither, as add_texture and replace_texture_image take them (final review I4).
    const stored = { ...(depth === undefined ? {} : { depth }), ...(f.dither === undefined ? {} : { dither: f.dither }), ...(f.generate !== undefined ? { repeats: true } : {}) };
    // Checked before anything is written: the edit built on the picture (the file named as it will be at the earliest).
    commandOf(applyTexture(faces, { png, name, ...stored }, opts));
    const file = await placeTexture(s, tool, folder, fileName, png);
    const r = await s.edit('apply texture', [applyTexture(faces, { png, file, name, ...stored }, opts)]);
    return { ...r, text: `Copied ${f.image === undefined ? 'the drawn texture' : await s.readPath(f.image)} to ${s.fullPath(file)}.${NL}${r.text}` };
  },
};

// ------------------------------------------------------------------ pack_palette

const PACK_FIELDS = {
  dry_run: { type: 'boolean', description: 'true to report the plan and change nothing' },
  max_sheet_px: { type: 'integer', description: "a shared sheet's largest side (2048 by default and at most)" },
  budget: { type: 'object', description: 'the most of each game limit it may take, 0 to 1: { memoryShare?, compressedShare? }' },
} as const;

/** A texture's name by id in a report, or the id. */
const nameIn = (r: PaletteReport, id: string): string => r.textures.find((t) => t.id === id)?.name ?? id;

const packPaletteTool: ToolDef = {
  name: 'pack_palette',
  description:
    'Packs the palette again: every unpinned texture faces use, a repeating one in a slot of its own and each picture a piece of a shared sheet, sharing colors only where the change would not show, from the source images in the textures folder. ' +
    'With dry_run: true it reports the plan (slots freed, each sheet and its pieces, every color reduction and its error) and changes nothing.',
  inputSchema: objectSchema(PACK_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'pack_palette';
    const f = readInput(tool, PACK_FIELDS, input);
    const doc = s.requireDoc(tool);
    const opts = { ...(f.max_sheet_px === undefined ? {} : { maxSheetPx: f.max_sheet_px }), ...(f.budget === undefined ? {} : { budget: f.budget as { memoryShare?: number; compressedShare?: number } }) };
    if (!f.dry_run) return s.edit('pack palette', [packPalette(opts)]);
    const sources = await s.surfaceSourcesNow();
    const p = planPack(doc.design, doc.companion as never, sources, opts);
    const lines = [
      'Pack (nothing changed):',
      ...p.notes,
      ...p.sheets.map((sh) => `- sheet in slot ${sh.slot}: ${sh.pieces.map((x) => nameIn(p.after, x.id)).join(', ')}`),
      'Call again without dry_run to pack.',
    ];
    return { text: lines.join(NL) };
  },
};

// ------------------------------------------------------------------ replace_texture_image

const REPLACE_FIELDS = {
  texture: { type: 'string', description: 'the texture, by id (like tex-3)' },
  slot: { type: 'integer', description: 'or the texture on this slot (0 to 14)' },
  image: { type: 'string', description: IMAGE_SOURCE.image.description },
  generate: { type: 'object', description: 'a texture the core draws: { kind, options }', schema: IMAGE_SOURCE.generate as JsonSchema },
  dither: { type: 'boolean', description: 'dither the color reduction' },
} as const;

const replaceTextureImageTool: ToolDef = {
  name: 'replace_texture_image',
  description:
    "Gives a texture a new image: the image (a PNG file, or generate) is copied into the textures folder and becomes the texture's source. On a slot of its own the image swaps and no UV moves; on a shared sheet its piece is redrawn, or that sheet packed again when it needs more room.",
  inputSchema: withDepth(REPLACE_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'replace_texture_image';
    const { rest, depth } = splitDepth(tool, input);
    const f = readInput(tool, REPLACE_FIELDS, rest);
    s.requireDoc(tool);
    if ([f.texture, f.slot].filter((x) => x !== undefined).length !== 1) throw new ToolRefused(`${tool}: give exactly one of texture (an id) and slot`);
    if ([f.image, f.generate].filter((x) => x !== undefined).length !== 1) throw new ToolRefused(`${tool}: give exactly one of image (a PNG file) and generate ({ kind, options })`);
    const folder = s.designFolder();
    if (folder === null) throw new ToolRefused(`${tool}: the design has no folder yet, so it has no textures folder; save it first or open a project folder`);
    const draw = await imageOf(s, imageBudget(tool), tool, 'the input', { image: f.image, generate: f.generate });
    const { png } = draw();
    const target = f.texture ?? { slot: f.slot! };
    const opts = { ...(depth === undefined ? {} : { depth }), ...(f.dither === undefined ? {} : { dither: f.dither }) };
    const file = await placeTexture(s, tool, folder, f.image ?? `${String(f.generate?.kind ?? 'texture')}.png`, png);
    const r = await s.edit('replace texture image', [replaceTextureImage(target, png, { ...opts, file })]);
    return { ...r, text: `Copied ${f.image === undefined ? 'the drawn texture' : await s.readPath(f.image)} to ${s.fullPath(file)}.${NL}${r.text}` };
  },
};

// ------------------------------------------------------------------ palette_report

const paletteReportTool: ToolDef = {
  name: 'palette_report',
  description:
    "Lists the open design's texture list and its 15 palette slots: what each slot holds (a texture, a shared sheet, a library texture, the hull material, or free when no face uses it), whether it is pinned, its faces, size and memory; then the memory and compressed size. Changes nothing.",
  inputSchema: objectSchema({}),
  async handler(s: Session, input): Promise<ToolResult> {
    readInput('palette_report', {}, input);
    const doc = s.requireDoc('palette_report');
    const r = paletteReport(doc.design, doc.companion as never);
    const holds = (x: PaletteReport['slots'][number]): string => {
      const names = x.ids.map((id) => nameIn(r, id)).join(', ');
      if (x.holds === 'texture') return `texture ${names}`;
      if (x.holds === 'sheet') return `sheet of ${names}`;
      return x.holds === 'library' ? `library texture${names ? ` ${names}` : ''}` : x.holds === 'material' ? 'the hull material' : 'free';
    };
    const lines = [
      `${plural(r.used, 'slot')} in use; memory ${thousands(r.memory.bytes)} bytes, ${(r.memory.share * 100).toFixed(1)}% of the ${thousands(r.memory.limit)}-byte limit` +
        `${r.compressed ? `; compressed size ${r.compressed.percent}% of the limit` : ''}.`,
      ...r.slots.map((x) => `Slot ${x.slot}: ${holds(x)}${x.pinned ? ', pinned' : ''}${x.lent ? ', lent to default floors or ceilings: free for a texture' : ''}; ${plural(x.faces, 'face')}${x.size ? `, ${x.size[0]} x ${x.size[1]} px ${x.depth === 32 ? 'full color' : `${x.depth}-bit`}, ${thousands(x.bytes)} bytes` : ''}`),
      'Textures:',
      ...r.textures.map((t) => `- ${t.id} ${t.name}: ${t.repeats ? 'repeats' : 'a picture'}, ${t.place ? `slot ${t.place.slot}${t.place.rect ? ' (on a sheet)' : ''}` : 'no slot yet'}, ${plural(t.faces, 'face')}${t.noSource ? ', no source file' : ''}${t.kindDiffers ? '; listed as a picture, but its faces run past its edge, so the game repeats it (set_texture_kind with repeats true if it should)' : ''}`),
    ];
    return { text: lines.join(NL) };
  },
};

export const surfaceTools: readonly ToolDef[] = Object.freeze([addTextureTool, previewImageTool, applyTextureTool, packPaletteTool, replaceTextureImageTool, paletteReportTool]);
