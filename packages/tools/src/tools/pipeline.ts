// SPDX-License-Identifier: MIT
// The tools for what the core gained after the first tool design: mesh import, fitting to reference drawings, the
// interior kit, the texture planner and atlas bake, and the hull volume, memory and shape-note reports. Each path goes
// through the session's file access, which hands the core bytes; every figure and score comes from the core api.
// A tool that changes the design is one undo step with a check delta (Session.edit); the reports change nothing.
import {
  applyEdits, ATLAS_DEFAULTS, ATLAS_MARK_SCHEMA, ATLAS_MATERIAL_SCHEMA, atlasMark, atlasMaterial, atlasUV, bakeAtlas, EDIT_DOCS, faceFigures, fitToReference, hullVolumeParts, imageBudget, importMesh, kitPieces,
  compressedSizeCheck, type CompressedSizeCheck, freeSlot, memoryBreakdown, gameTexturesOf, paletteReport, partsOnSlots, placeKit, PLANNER_DEFAULTS, planPalette, previewImport, REFERENCE_VIEWS, setFaceAttributes, setPaletteSlot, shapeNotes, slotReport, surfaceOf,
  TEXTURE_OPTION_SCHEMAS, TEXTURE_REQUEST_SCHEMA, type AtlasMark, type Design, type Edit, type ImageCallBudget, type ImportOptions, type KitPlacement,
  pngSize, type ReferenceImage, type ReferencePlane, type ReferenceView, type TextureKind, type TextureRequest, type UvSelection,
} from '@drydock-soh/core/api';
import { op } from '@drydock-soh/core-rs';
import { edgesText, isOpen, placesIn, placesText, placeWords } from '../open-places';
import { partText } from '../part-words';
import { questions } from '../questions';
import { OpenedAnother, type Session } from '../session';
import { volumeLines } from './part-distances';
import { readPlanePicture } from './references';
import { wholeSelections } from './faces';
import { objectSchema, readInput, refuseFinalCopyName, ToolRefused, withoutExtensions, type JsonSchema, type ToolDef, type ToolResult } from '../tool';

const NL = '\n';
const plural = (n: number, one: string, many = `${one}s`): string => `${n} ${n === 1 ? one : many}`;
const num = (x: number): string => (Math.abs(x) >= 10000 ? Math.round(x).toLocaleString('en-US') : String(Math.round(x * 100) / 100));
const bytes = (n: number): string => `${Math.round(n).toLocaleString('en-US')} bytes`;
const pct = (x: number): string => `${(100 * x).toFixed(1)} %`;

/** An edit option bag's schema from the core's EDIT_DOCS, as a tool schema (its x- keys left out). */
const docSchema = (op: keyof typeof EDIT_DOCS, param: string): JsonSchema => withoutExtensions(EDIT_DOCS[op].params[param] as JsonSchema);
const UV_FACES = docSchema('atlasUV', 'faces');

/** A part of the input that must be a plain object, or a refusal naming the tool and where. */
export function objectAt(tool: string, where: string, v: unknown): Record<string, unknown> {
  if (v === null || typeof v !== 'object' || Array.isArray(v)) throw new ToolRefused(`${tool}: ${where} must be an object`);
  return v as Record<string, unknown>;
}
/** Refuses a name in `o` that `known` doesn't list, naming the tool and where. */
function onlyNames(tool: string, where: string, o: Record<string, unknown>, known: readonly string[]): void {
  for (const k of Object.keys(o)) {
    if (!known.includes(k)) throw new ToolRefused(`${tool}: ${where} has no field "${k}"; its fields are ${known.join(', ')}`);
  }
}

// ------------------------------------------------------------------ images: a file, or one the core generates

/** The fonts a tool may name. The core takes a font's name or bytes, never a path; a tool takes the bundled names only. */
const TOOL_FONTS = ['sans', 'lcars', 'pixel'];

/** { kind, options } for each generator, its options the core's schema for that kind; a tool puts it in its $defs once. */
const GENERATE_DEF: JsonSchema = {
  description: "a texture the core draws: { kind, options }, the options as that kind takes them (a font is 'sans', 'lcars' or 'pixel')",
  anyOf: Object.entries(TEXTURE_OPTION_SCHEMAS).map(([kind, options]) => ({
    type: 'object',
    properties: { kind: { const: kind }, options: options as JsonSchema },
    required: ['kind'],
    additionalProperties: false,
  })),
};
const GENERATE_SCHEMA: JsonSchema = { $ref: '#/$defs/generate' };
/** A tool's input schema with the generator schema in its $defs, for the GENERATE_SCHEMA references in it. */
export const withGenerate = (schema: JsonSchema): JsonSchema => ({ ...schema, $defs: { generate: GENERATE_DEF } });

/**
 * A generated texture from { kind, options }, counted in the call's `budget` before it is drawn: the function returned
 * draws it. Refuses naming `where`.
 */
function generated(budget: ImageCallBudget, tool: string, where: string, spec: unknown): () => { png: Uint8Array; tileFt: number } {
  const g = objectAt(tool, where, spec);
  onlyNames(tool, where, g, ['kind', 'options']);
  const kind = g.kind;
  if (typeof kind !== 'string' || !Object.hasOwn(TEXTURE_OPTION_SCHEMAS, kind)) {
    throw new ToolRefused(`${tool}: ${where}.kind must be one of ${Object.keys(TEXTURE_OPTION_SCHEMAS).join(', ')}`);
  }
  const options = g.options === undefined || g.options === null ? {} : objectAt(tool, `${where}.options`, g.options);
  if ('font' in options && !(typeof options.font === 'string' && TOOL_FONTS.includes(options.font))) {
    throw new ToolRefused(`${tool}: ${where}.options.font must be one of ${TOOL_FONTS.join(', ')}; a font file can't be named here`);
  }
  return budget.reserve(kind as TextureKind, options as never, where);
}

export const IMAGE_SOURCE = {
  image: { type: 'string', description: "a PNG file: a full path, or relative to the design's folder" },
  generate: GENERATE_SCHEMA,
} as const;

/**
 * One of the core's schemas with its `image` (PNG bytes, which JSON can't carry) given as a file or a generated texture
 * instead, in the same place; `image` is no longer required, as either source will do. `override` replaces a property's
 * description where the tool reads it differently.
 */
function withImageSource(core: unknown, override: Readonly<Record<string, string>> = {}): JsonSchema {
  const s = core as JsonSchema & { properties: Readonly<Record<string, JsonSchema>> };
  const properties: Record<string, JsonSchema> = {};
  for (const [k, v] of Object.entries(s.properties)) {
    if (k === 'image') Object.assign(properties, IMAGE_SOURCE);
    else properties[k] = override[k] ? { ...v, description: override[k] } : v;
  }
  const { required: coreRequired, ...rest } = s;
  const required = (coreRequired ?? []).filter((k) => k !== 'image');
  return { ...rest, properties, ...(required.length ? { required } : {}) };
}

/** `o` without the fields given as null or left undefined: a tool takes null as left out. */
const given = (o: Record<string, unknown>): Record<string, unknown> =>
  Object.fromEntries(Object.entries(o).filter(([, v]) => v !== null && v !== undefined));

type Drawn = { png: Uint8Array; tileFt: number | null };

/**
 * An image given as `image` (a path) or `generate`, exactly one of them, counted in the call's `budget` (a file by its
 * header once read, a generated texture from its options) before anything is drawn; the function returned gives its
 * PNG, drawing a generated one then. A tool counts all its images this way before drawing the first, so a call that
 * asks for too much is refused with nothing drawn. Refuses naming `where`.
 */
export async function imageOf(s: Session, budget: ImageCallBudget, tool: string, where: string, o: Record<string, unknown>): Promise<() => Drawn> {
  const hasImage = o.image !== undefined && o.image !== null, hasGen = o.generate !== undefined && o.generate !== null;
  if (hasImage === hasGen) throw new ToolRefused(`${tool}: ${where} needs exactly one of image (a PNG file) and generate ({ kind, options })`);
  if (hasImage) {
    if (typeof o.image !== 'string' || o.image === '') throw new ToolRefused(`${tool}: ${where}.image must be a file path`);
    const png = await s.files.read(o.image);
    budget.png(png);
    return () => ({ png, tileFt: null });
  }
  const draw = generated(budget, tool, `${where}.generate`, o.generate);
  return () => {
    const g = draw();
    return { png: g.png, tileFt: g.tileFt };
  };
}

// ------------------------------------------------------------------ import_mesh

const IMPORT_OPTS = docSchema('importMesh', 'opts') as { properties: Record<string, JsonSchema> };
const FORMAT_OF: Readonly<Record<string, string>> = { obj: 'obj', stl: 'stl', gltf: 'gltf', glb: 'glb' };

const importMeshTool: ToolDef = {
  name: 'import_mesh',
  description:
    "Imports a model file (OBJ, STL, glTF with its buffers inside, or GLB) as Hull parts (target hull, which block walking) or Mesh parts (target mesh). Give the file's units in feet per unit and its up axis. ",
  more: "preview: true says what the import would make and cost against the memory limit, and changes nothing. " +
    "The memory limit is 120,000,000 bytes. For interior kit pieces, import each into a library design with a group, then use place_kit.",
  inputSchema: {
    type: 'object',
    properties: {
      path: { type: 'string', description: "the model file: a full path, or relative to the design's folder" },
      preview: { type: 'boolean', description: 'true to report what the import would make and cost, changing nothing' },
      ...IMPORT_OPTS.properties,
      format: { ...IMPORT_OPTS.properties.format!, description: "the file's format; taken from the file's extension when left out" },
    },
    required: ['path', 'unitsToFeet', 'upAxis', 'target'],
    additionalProperties: false,
  },
  async handler(s, input): Promise<ToolResult> {
    const o = objectAt('import_mesh', 'the input', input ?? {});
    onlyNames('import_mesh', 'the input', o, ['path', 'preview', ...Object.keys(IMPORT_OPTS.properties)]);
    const { path, preview, ...rest } = o;
    if (typeof path !== 'string' || path === '') throw new ToolRefused('import_mesh: path is needed: the model file');
    if (preview !== undefined && preview !== null && typeof preview !== 'boolean') throw new ToolRefused('import_mesh: preview must be true or false');
    const opts: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(rest)) if (v !== null && v !== undefined) opts[k] = v;
    if (opts.format === undefined) {
      const ext = /\.([a-z0-9]+)$/i.exec(path)?.[1]?.toLowerCase() ?? '';
      if (!FORMAT_OF[ext]) throw new ToolRefused(`import_mesh: format is needed, as ${path} has no .obj, .stl, .gltf or .glb ending`);
      opts.format = FORMAT_OF[ext];
    }
    const doc = s.requireDoc('import_mesh');
    const data = await s.files.read(path);
    if (preview === true) {
      const r = previewImport(doc.design, data, opts as unknown as ImportOptions);
      const lines = [
        `Preview of ${await s.readPath(path)} (nothing changed): ${plural(r.parts, 'part')}, ${plural(r.triangles, 'triangle')}${r.dropped ? `, ${r.dropped} degenerate dropped` : ''}${r.flippedToCw ? `, ${r.flippedToCw} turned to match their shell` : ''}.`,
        `It adds about ${bytes(r.bytesEstimate)} to the design's memory, leaving ${bytes(r.budgetLeftAfter)} of the 120,000,000-byte limit${r.budgetLeftAfter < 0 ? ' (over it)' : ''}.`,
        ...(r.materialsUsed.length ? [`Materials: ${r.materialsUsed.join(', ')}.`] : []),
        ...(r.warning ? [`Warning: ${r.warning}`] : []),
      ];
      return { text: lines.join(NL) };
    }
    const r = await s.edit(`import ${path}`, [importMesh(data, opts as unknown as ImportOptions)]);
    return { ...r, text: `Read ${await s.readPath(path)}.${NL}${r.text}` };
  },
};

// ------------------------------------------------------------------ fit_to_reference

const FIT_FIELDS = {
  references: {
    type: 'array',
    description: 'the drawings, one a view: [{ view, path }]; a drawing is a solid shape on a plain background; not with from_planes',
    schema: {
      type: 'array',
      items: {
        type: 'object',
        properties: {
          view: { enum: REFERENCE_VIEWS, description: 'front (from ahead), back, left (from port, nose left), right (nose right), top (from above, nose up) or bottom (from below, nose up, starboard on the left)' },
          path: { type: 'string', description: 'the PNG file' },
        },
        required: ['view', 'path'],
        additionalProperties: false,
      },
    },
  },
  from_planes: { type: 'boolean', description: "true to fit to the shown reference planes on axis views, each at its own scale (its width over its picture's width), so references, length_ft and beam_ft may be left out" },
  length_ft: { type: 'number', description: "the ship's length as chosen, nose to tail; side, top and bottom drawings are scaled to it (needed unless from_planes)" },
  beam_ft: { type: 'number', description: 'its width; front and back drawings are scaled to it, so they need it' },
  height_ft: { type: 'number', description: 'its height: only checked against the side and front drawings, not used to scale' },
  parts: { type: 'string', description: "'hull' (the default) or 'hull+mesh' to count Mesh parts in the outline too", schema: { enum: ['hull', 'hull+mesh'] } },
  by_place: { type: 'boolean', description: 'with from_planes: true lays the ship on each picture by its coordinates, not center on center, so that one part can be compared before the rest is there' },
  part_ids: { type: 'array', items: { type: 'integer' }, description: 'these parts alone, in place of parts' },
  background: { type: 'array', items: { type: 'number' }, description: "a pixel [x, y] on the background, for one drawing whose corners don't show it" },
  contrast: { type: 'number', description: 'how far from the background color counts as ship; 40' },
  save_overlays: { type: 'string', description: 'a folder to write <view>-overlay.png in, as well as returning them' },
} as const;

/** The shown planes on an axis view, one a view; refused when there is none or two share a view. */
function shownAxisPlanes(s: Session): ReferencePlane[] {
  const planes = s.requireDoc('compare_with_reference').companion.references.filter((p) => p.shown && p.view !== null);
  if (!planes.length) throw new ToolRefused('compare_with_reference: there is no shown reference plane on an axis view; set one with add_or_change_reference or the References panel');
  const byView = new Map<string, ReferencePlane>();
  for (const p of planes) {
    const other = byView.get(p.view!);
    if (other) throw new ToolRefused(`compare_with_reference: ${other.id} and ${p.id} are both on the ${p.view} view; hide one`);
    byView.set(p.view!, p);
  }
  return planes;
}

/** The shown planes a fit by the planes can't use, as they are on no axis view: said, so none is taken to be in the score. */
function leftOut(s: Session): string[] {
  const off = s.requireDoc('compare_with_reference').companion.references.filter((p) => p.shown && p.view === null).map((p) => p.id);
  if (!off.length) return [];
  return [`Left out: ${off.join(', ')}, on a chosen plane. Only planes on an axis view are compared.`];
}

const fitToReferenceTool: ToolDef = {
  name: 'compare_with_reference',
  description:
    "Scores how well the open design's outline matches reference drawings, one view at a time. The score is the overlap of the two outlines over their union, laid center on center at the size given: 1 is a perfect match. Returns an overlay for each view and says where, and by how many feet, the edges are off. Changes nothing.",
  more: "An overlay is gray where both are, red the reference only, blue the design only. from_planes: true uses the shown reference planes, each at its own scale. " +
    "A drawing's soft edge keeps the score a little under 1. Edges off by under 1 ft, or two pixels of the drawing, are not listed. The score is center on center. For the edges and the overlay the reference is slid to where most edges agree, unless by_place, and the answer says how far; where the sizes differ and neither end agrees better, it says that each end shows half. A part of the drawing nearly as pale as the paper is read as background: the answer warns how far it goes on and names a contrast that reads it, and an edge line ends with '(the drawing is pale there)'. White on white can't be found. Only the outer edge is compared, so a floor and an opening inside the outline score alike: look at those with render_view's section and look: 'form'.",
  inputSchema: objectSchema(FIT_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('compare_with_reference', FIT_FIELDS, input);
    const d = s.requireDoc('compare_with_reference').design;
    if (f.parts !== undefined && f.parts !== 'hull' && f.parts !== 'hull+mesh') throw new ToolRefused("compare_with_reference: parts must be 'hull' or 'hull+mesh'");
    // The overlay files, checked before anything is read, so a folder it may not write is refused first.
    const folder = f.save_overlays?.replace(/[\\/]+$/, '');
    const overlayFile = (view: unknown): string => `${folder}/${String(view)}-overlay.png`;
    if (f.from_planes === true && f.references !== undefined) throw new ToolRefused('compare_with_reference: give references or from_planes, not both');
    if (f.from_planes !== true && f.references === undefined) throw new ToolRefused('compare_with_reference: give references, or from_planes: true to use the shown reference planes');
    if (f.from_planes !== true && f.length_ft === undefined) throw new ToolRefused("compare_with_reference: length_ft is needed (the ship's length as chosen, nose to tail)");
    if (f.by_place === true && f.from_planes !== true) throw new ToolRefused('compare_with_reference: by_place goes with from_planes: true, as a file has no place in the ship');
    const planes = f.from_planes === true ? shownAxisPlanes(s) : [];
    const views: unknown[] = f.from_planes === true ? planes.map((p) => p.view) : f.references!.map((r) => (r as { view?: unknown } | null)?.view);
    if (folder !== undefined) {
      for (const v of views) s.files.check(overlayFile(v));
    }
    const refs: ReferenceImage[] = [];
    // A plane is scored at its own scale: its width over its picture's width in pixels.
    for (const p of planes) {
      const png = await readPlanePicture(s, 'compare_with_reference', p);
      let w: number;
      try {
        [w] = pngSize(png);
      } catch (e) {
        throw new ToolRefused(`compare_with_reference: ${s.fullPath(p.file)} can't be read: ${(e as Error).message}`);
      }
      refs.push({ view: p.view as ReferenceView, png, ftPerPx: p.widthFt / w, origin: p.origin });
    }
    for (const [i, r] of (f.references ?? []).entries()) {
      const o = objectAt('compare_with_reference', `references[${i}]`, r);
      onlyNames('compare_with_reference', `references[${i}]`, o, ['view', 'path']);
      if (typeof o.path !== 'string' || o.path === '') throw new ToolRefused(`compare_with_reference: references[${i}].path must be a file path`);
      refs.push({ view: o.view as ReferenceView, png: await s.files.read(o.path) });
    }
    const fit = fitToReference(d, refs, {
      ...(f.length_ft === undefined ? {} : { lengthFt: f.length_ft }),
      ...(f.beam_ft === undefined ? {} : { beamFt: f.beam_ft }),
      ...(f.height_ft === undefined ? {} : { heightFt: f.height_ft }),
      ...(f.parts === undefined ? {} : { parts: f.parts as 'hull' | 'hull+mesh' }),
      ...(f.part_ids === undefined ? {} : { only: f.part_ids as number[] }),
      ...(f.by_place === undefined ? {} : { byPlace: f.by_place }),
      ...(f.background === undefined ? {} : { background: f.background as unknown as [number, number] }),
      ...(f.contrast === undefined ? {} : { contrast: f.contrast }),
    });
    const written: string[] = [];
    if (folder !== undefined) {
      for (const v of fit.views) {
        const file = overlayFile(v.view);
        await s.files.write(file, v.overlay);
        written.push(file);
      }
    }
    const text = [fit.description, ...(f.from_planes === true ? leftOut(s) : []), '', ...fit.views.map((v) => v.description), ...(written.length ? ['', `Wrote ${written.map((f) => s.files.full?.(f) ?? f).join(', ')}.`] : [])].join(NL);
    return { text, images: fit.views.map((v) => ({ png: v.overlay, description: v.description })) };
  },
};

// ------------------------------------------------------------------ place_kit

const KIT_PLACEMENTS = docSchema('placeKit', 'placements');
const KIT_FIELDS = {
  library: { type: 'string', required: true, description: 'the kit library design (.SoH): each group of its parts is a piece' },
  placements: { type: 'array', description: 'the copies to place: [{ piece, matrix, group }]; left out, the library\'s pieces are listed and nothing changes', schema: KIT_PLACEMENTS },
} as const;

const placeKitTool: ToolDef = {
  name: 'place_kit',
  description:
    'Copies interior kit pieces from a library design into the open design, each moved by its matrix and put in a group (a room\'s name puts it in that room\'s light). ' +
    "Pictures the design doesn't have go onto shared palette sheets, and repeating or library textures into free slots. Without placements, lists the library's pieces with their sizes and changes nothing.",
  inputSchema: objectSchema(KIT_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('place_kit', KIT_FIELDS, input);
    s.requireDoc('place_kit');
    // With its joined faces, which loadDesign leaves.
    const bytes = await s.files.read(f.library);
    const library = op('inside.design', { bytes }) as unknown as Design;
    if (f.placements === undefined) {
      const pieces = kitPieces(library);
      const rows = pieces.map((p) => {
        const size = [0, 1, 2].map((a) => num(p.bounds.max[a]! - p.bounds.min[a]!)).join(' x ');
        return `- ${p.name === '' ? '(no group)' : `"${p.name}"`}: ${plural(p.partIds.length, 'part')}, ${size} ft, from (${p.bounds.min.map(num).join(', ')})`;
      });
      return { text: [`${await s.readPath(f.library)}: ${plural(pieces.length, 'kit piece')} (nothing changed).`, ...rows].join(NL) };
    }
    const r = await s.edit(`place kit from ${f.library}`, [placeKit(library, f.placements as unknown as KitPlacement[], gameTexturesOf(bytes))]);
    return { ...r, text: `Read ${await s.readPath(f.library)}.${NL}${r.text}` };
  },
};

// ------------------------------------------------------------------ plan_textures

const REQUEST_SCHEMA: JsonSchema = withImageSource(TEXTURE_REQUEST_SCHEMA);
const { maxSheetPx: SHEET_PX, maxSheetPxLimit: SHEET_PX_MOST } = PLANNER_DEFAULTS;

const PLAN_FIELDS = {
  requests: { type: 'array', required: true, description: 'the textures: each needs exactly one of image (a PNG file) and generate', schema: { type: 'array', items: REQUEST_SCHEMA } },
  keep_existing: { type: 'boolean', description: 'leave alone the slots faces use (the default): a slot no face uses is free, whatever it holds; false lets replace_slots name a slot faces use too' },
  replace_slots: { type: 'array', items: { type: 'integer' }, description: 'slots the plan may take first, pinned ones too' },
  pins: { type: 'array', items: { type: 'integer' }, description: "slots the plan never takes unless replace_slots names them (the texture list's pins, else 0 and 1)" },
  max_sheet_px: { type: 'integer', description: `a shared sheet's largest side (${SHEET_PX} by default, ${SHEET_PX_MOST} at most)` },
  apply: { type: 'boolean', description: 'true to apply the plan as one undo step; left out, the plan is only reported' },
} as const;

const planTexturesTool: ToolDef = {
  name: 'plan_textures',
  description:
    "Plans the open design's textures into its 15 palette slots: each tiling texture a slot of its own, the rest packed into shared sheets with their faces' UVs moved onto them, under the memory budget. " +
    'Reports each slot, the memory used and the notes. With apply: true the plan is applied; without it nothing changes. ' +
    'A plan that does not fit is refused with suggestions.',
  more: "A slot no face uses is free, whatever it holds; the pinned slots (0 and 1 unless the texture list says otherwise) are taken only when replace_slots names them.",
  inputSchema: withGenerate(objectSchema(PLAN_FIELDS)),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('plan_textures', PLAN_FIELDS, input);
    const d = s.requireDoc('plan_textures').design;
    const known = Object.keys(REQUEST_SCHEMA.properties!);
    // Every image counted (files by their headers, generated textures from their options) before any is drawn.
    const budget = imageBudget('plan_textures');
    const pending: { rest: Record<string, unknown>; draw: () => Drawn }[] = [];
    for (const [i, r] of f.requests.entries()) {
      const where = `requests[${i}]`;
      const o = objectAt('plan_textures', where, r);
      onlyNames('plan_textures', where, o, known);
      const { image: _image, generate: _generate, ...rest } = o;
      pending.push({ rest, draw: await imageOf(s, budget, 'plan_textures', where, o) });
    }
    // The planner checks each field itself.
    const requests = pending.map(({ rest, draw }) => ({ ...given(rest), image: draw().png }) as unknown as TextureRequest);
    const pins = f.pins === undefined ? surfaceOf(d, s.requireDoc('plan_textures').companion as never).pins : (f.pins as number[]);
    const plan = planPalette(d, requests, {
      pins,
      ...(f.keep_existing === undefined ? {} : { keepExisting: f.keep_existing }),
      ...(f.replace_slots === undefined ? {} : { replaceSlots: f.replace_slots as number[] }),
      ...(f.max_sheet_px === undefined ? {} : { maxSheetPx: f.max_sheet_px }),
    }, s.requireDoc('plan_textures').companion as never);
    const lines = [
      `${f.apply ? 'Plan' : 'Plan (not applied)'}: ${plural(plan.usedSlots, 'slot')} used; the palette's images take ${pct(plan.memoryShare)} of the 120,000,000-byte memory limit` +
        `${plan.designMemoryShare === null ? '' : `, the whole design ${pct(plan.designMemoryShare)}`}; ${pct(plan.compressedShare)} of the 14,000,000-byte compressed limit.`,
      ...plan.slots.map((sl) => `- slot ${sl.slot} (${sl.kind}): ${sl.contents.join(', ') || 'nothing'}; ${sl.size[0]} x ${sl.size[1]} px${sl.depth === null ? '' : `, ${sl.depth}-bit`}, ${bytes(sl.memoryBytes)}`),
      ...plan.notes.map((n) => `Note: ${n}`),
    ];
    if (!f.apply) return { text: [...lines, 'Nothing changed; call again with apply: true to apply it.'].join(NL) };
    const r = await s.edit('plan textures', plan.edits as Edit[]);
    return { ...r, text: `${lines.join(NL)}${NL}${r.text}` };
  },
};

// ------------------------------------------------------------------ bake_textures

const MATERIAL_SCHEMA: JsonSchema = withImageSource(ATLAS_MATERIAL_SCHEMA, {
  tileFt: "the feet across one repeat of the image, its height following the image's shape; a generated texture's own when left out",
});
const MARK_SCHEMA: JsonSchema = withImageSource(ATLAS_MARK_SCHEMA);

const BAKE_FIELDS = {
  faces: { type: 'array', required: true, description: 'the faces of the sheet: UV selections, e.g. [{ part: 12 }]', schema: UV_FACES },
  slot: { type: 'integer', required: true, description: 'the palette slot the sheet goes in, 0 to 14; one that other faces show is refused unless replace is true' },
  replace: { type: 'boolean', description: 'true to use the slot though faces outside `faces` show it: they show pieces of the new sheet from then on' },
  material: { type: 'object', required: true, description: 'what to paint the faces with', schema: MATERIAL_SCHEMA },
  marks: { type: 'array', description: 'markings to place on the ship', schema: { type: 'array', items: MARK_SCHEMA } },
  image_px: { type: 'integer', description: `the sheet's side in pixels, 1 to ${ATLAS_DEFAULTS.maxImagePx} (${ATLAS_DEFAULTS.imagePx} by default)` },
  margin_px: { type: 'integer', description: `pixels between islands (${ATLAS_DEFAULTS.marginPx} by default, or a quarter of the side on a smaller sheet)` },
  padding_px: { type: 'integer', description: `pixels each island grows by (${ATLAS_DEFAULTS.paddingPx} by default)` },
  translucent: { type: 'boolean', description: 'keep the sheet\'s alpha; it is opaque by default' },
  layout: { type: 'boolean', description: 'lay the faces out as an atlas first (the default); false when they already are one' },
  save_png: { type: 'string', description: 'a PNG file to write the sheet to as well' },
} as const;

/** How many faces besides `faces` show slot `slot`, and the parts they are on: those left there once `faces` are on another. */
function othersOn(d: Design, c: Parameters<typeof faceFigures>[1], faces: UvSelection[], slot: number): { count: number; parts: readonly number[] } {
  const on = (x: Design): number => slotReport(x).find((r) => r.slot === slot)?.faces ?? 0;
  if (on(d) === 0) return { count: 0, parts: [] };
  const mine = new Map<string, { part: number; state?: number; faces: number[] }>();
  for (const { part, state, face } of faceFigures(d, c, faces)) {
    const key = `${part}/${state ?? ''}`;
    const m = mine.get(key) ?? { part, ...(state === undefined ? {} : { state }), faces: [] };
    m.faces.push(face);
    mine.set(key, m);
  }
  const away = [...mine.values()].map((m) => setFaceAttributes(m.part, m.faces, { texIndex: slot === 0 ? 1 : 0 }, m.state === undefined ? undefined : { state: m.state }));
  const left = away.length ? applyEdits(d, away).design : d;
  return { count: on(left), parts: partsOnSlots(left, [slot]) };
}

const bakeTexturesTool: ToolDef = {
  name: 'paint_atlas_sheet',
  description:
    'Paints an atlas sheet for faces and puts it in a palette slot. ' +
    'The material is a flat color, procedural hull plating or a tiling image. ' +
    'No shading is baked in. Returns the sheet with a description. ',
  more: "By default the faces are first laid out as islands on one sheet at one texel density (atlas_u_v), and the sheet is then painted from the material: a flat color, procedural hull plating, or a tiling image (a PNG file or a generated texture) projected at world scale. Markings land on every island they cross. A call that is refused, or whose save_png cannot be written, changes nothing.",
  inputSchema: withGenerate(objectSchema(BAKE_FIELDS)),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('paint_atlas_sheet', BAKE_FIELDS, input);
    const d = s.requireDoc('paint_atlas_sheet').design;
    const tool = 'paint_atlas_sheet';
    // The file it writes, checked before anything else.
    if (f.save_png !== undefined) {
      refuseFinalCopyName(tool, 'save_png', f.save_png);
      s.files.check(f.save_png);
    }
    // The material: its image source here (a file or a generated texture), its fields checked by the core.
    const m = given(f.material);
    onlyNames(tool, 'material', m, Object.keys(MATERIAL_SCHEMA.properties!));
    const kinds = ['colour', 'pattern', 'image', 'generate'].filter((k) => m[k] !== undefined);
    if (kinds.length !== 1) throw new ToolRefused(`${tool}: material needs exactly one of colour, pattern, image and generate`);
    const { image: _image, generate: _generate, ...fields } = m;
    // Every image, the material's and the marks', counted (files by their headers, generated textures from their
    // options) before any is drawn.
    const budget = imageBudget(tool);
    const materialImage = kinds[0] === 'image' || kinds[0] === 'generate' ? await imageOf(s, budget, tool, 'material', m) : null;
    const pendingMarks: { rest: Record<string, unknown>; where: string; draw: () => Drawn }[] = [];
    for (const [i, mk] of (f.marks ?? []).entries()) {
      const where = `marks[${i}]`;
      const o = given(objectAt(tool, where, mk));
      onlyNames(tool, where, o, Object.keys(MARK_SCHEMA.properties!));
      const { image: _img, generate: _gen, ...rest } = o;
      pendingMarks.push({ rest, where, draw: await imageOf(s, budget, tool, where, o) });
    }
    let spec: Record<string, unknown> = fields;
    if (materialImage) {
      const img = materialImage();
      const tileFt = fields.tileFt ?? img.tileFt ?? undefined;
      spec = { ...fields, image: img.png, ...(tileFt === undefined ? {} : { tileFt }) };
    }
    const material = atlasMaterial(spec as never, `${tool}: material`);
    const what =
      kinds[0] === 'colour' ? `the color [${(material as readonly number[]).join(', ')}]`
      : kinds[0] === 'pattern' ? `procedural ${String(m.pattern)}`
      : `${kinds[0] === 'image' ? await s.readPath(String(m.image)) : `a generated ${String((m.generate as { kind?: unknown }).kind)}`} tiled every ${num((material as { tileFt: number }).tileFt)} ft`;
    const marks: AtlasMark[] = pendingMarks.map(({ rest, where, draw }) => atlasMark({ ...rest, image: draw().png } as never, `${tool}: ${where}`));
    const faces = wholeSelections(s.requireDoc(tool).design, f.faces as unknown as UvSelection[]);
    // Default floors and ceilings of rooms make way for the sheet.
    let lent = false;
    if (f.replace !== true) {
      const { count, parts } = othersOn(d, s.requireDoc(tool).companion as never, faces, f.slot);
      if (count > 0) {
        const report = paletteReport(d, s.requireDoc(tool).companion as never);
        lent = f.layout !== false && !!report.slots[f.slot]?.lent;
        const free = report.slots.filter((x) => (x.faces === 0 || x.lent) && !x.pinned).map((x) => x.slot);
        const named = parts.length > 12 ? `${parts.slice(0, 12).join(', ')} and ${parts.length - 12} more` : parts.join(', ');
        if (!lent) throw new ToolRefused(
          `${tool}: ${plural(count, 'face')} outside faces ${count === 1 ? 'shows' : 'show'} slot ${f.slot} (${parts.length === 1 ? 'part' : 'parts'} ${named}) and would show pieces of the new sheet. ` +
          `${free.length ? `Slots no face uses: ${free.join(', ')}` : 'No other slot is free; pack_palette may free one'}. To use slot ${f.slot} all the same, give replace: true. Nothing was changed.`,
        );
      }
    }
    const edits: Edit[] = lent ? [freeSlot(f.slot)] : [];
    let laid: Design = d;
    if (f.layout !== false) {
      const layout = atlasUV(faces, { slot: f.slot, ...(f.image_px === undefined ? {} : { imagePx: f.image_px }), ...(f.margin_px === undefined ? {} : { marginPx: f.margin_px }) });
      edits.push(layout);
      laid = applyEdits(d, [layout]).design;
    }
    const sheet = bakeAtlas(laid, faces, {
      material: () => material,
      marks,
      ...(f.image_px === undefined ? {} : { imagePx: f.image_px }),
      ...(f.padding_px === undefined ? {} : { paddingPx: f.padding_px }),
      ...(f.margin_px === undefined ? {} : { marginPx: f.margin_px }),
      ...(f.translucent === undefined ? {} : { translucent: f.translucent }),
    });
    edits.push(setPaletteSlot(f.slot, { texLibId: 0, image: sheet.png, imageName: `atlas ${f.slot}` }));
    // All or nothing: the edit is worked out, the sheet written, and only then the edit applied.
    let wrote = false;
    let r: ToolResult;
    try {
      r = await s.editThenWrite(`bake textures into slot ${f.slot}`, edits, async () => {
        if (f.save_png !== undefined) {
          await s.files.write(f.save_png, sheet.png);
          wrote = true;
        }
      });
    } catch (e) {
      // The user opened another design while the sheet was written: the design is untouched, the file stays.
      if (e instanceof OpenedAnother && wrote && f.save_png !== undefined) throw s.openedAnother(s.files.full?.(f.save_png) ?? f.save_png);
      throw e;
    }
    const shown = slotReport(s.requireDoc(tool).design).find((x) => x.slot === f.slot)?.faces ?? 0;
    const description =
      `The baked atlas sheet for palette slot ${f.slot}: ${sheet.size[0]} x ${sheet.size[1]} px, ${bytes(sheet.png.length)} as PNG, painted with ${what}` +
      `${marks.length ? ` and ${plural(marks.length, 'marking')}` : ''}. ${plural(shown, 'face')} of the design show the slot` +
      `${shown === 0 ? ": none were laid out on it (a whole part skips flat-color faces with no UVs unless its selection has include: 'all')" : ''}. ` +
      "Space between the islands takes the nearest island's color." +
      `${sheet.notes.length ? ` Notes: ${sheet.notes.join(' ')}` : ''}`;
    return { ...r, text: `${description}${f.save_png ? ` Wrote ${s.files.full?.(f.save_png) ?? f.save_png}.` : ''}${NL}${r.text}`, images: [{ png: sheet.png, description }] };
  },
};

// ------------------------------------------------------------------ hull_volume, memory_breakdown, shape_notes

const VOLUME_FIELDS = { by_part: { type: 'boolean', description: "true adds each hull part's own volume, and what is counted twice where parts overlap" } } as const;

const hullVolumeTool: ToolDef = {
  name: 'hull_volume',
  description:
    "The open design's hull volume in cubic meters as the game measures it at Finalize, with the three estimates it takes the least of: the hulls' silhouettes summed, the 1 m grid points inside them, and the box round the hulls. " +
    'Says which one sets the volume, so you can tell what to change to gain volume. Changes nothing.',
  inputSchema: objectSchema(VOLUME_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('hull_volume', VOLUME_FIELDS, input);
    const p = hullVolumeParts(s.requireDoc('hull_volume').design);
    if (p.volume === null) {
      return { text: `The hull volume isn't measured: ${plural(p.outOfBounds.length, 'hull')} (${p.outOfBounds.join(', ')}) reach past the game's size limit, and Finalize refuses the design.` };
    }
    const picks = [['silhouettes', p.silhouettes], ['grid points', p.voxels], ['box', p.box]] as const;
    const least = picks.filter(([, v]) => v === p.volume).map(([n]) => n);
    return {
      text: [
        `Hull volume: ${num(p.volume)} m3, as the game measures it at Finalize.`,
        `Estimates: silhouettes summed ${num(p.silhouettes)} m3; 1 m grid points inside ${num(p.voxels)} m3; box round the hulls ${num(p.box)} m3.`,
        `The ${least.join(' and the ')} ${least.length === 1 ? 'sets' : 'set'} it, as the least of the three.`,
        ...(f.by_part === true ? [volumeLines(s)] : []),
      ].join(NL),
    };
  },
};

/**
 * memory_breakdown's compressed line from `measure` (compressedSizeCheck): the figure as the game's check shows it, or
 * why there is none: a design that can't be written (a SohError), or any other failure, said as it is.
 */
export function compressedLine(measure: () => CompressedSizeCheck): string {
  let c: CompressedSizeCheck;
  try {
    c = measure();
  } catch (e) {
    const msg = e instanceof Error ? e.message : String(e);
    if (e instanceof Error && e.name === 'SohError') return `Compressed: not measured, as the design can't be written (${msg.replace(/\.$/, '')}).`;
    return `Compressed: not measured: the size check failed (${msg.replace(/\.$/, '')}).`;
  }
  return `Compressed: ${c.shown.toLocaleString('en-US')} of ${c.shownLimit.toLocaleString('en-US')} bytes (${c.percent}%), as the game's blueprint size check counts it${c.reportError ? ', over the limit: Finalize refuses it' : ''}.`;
}

const memoryBreakdownTool: ToolDef = {
  name: 'memory_breakdown',
  description:
    "The open design's memory as the game's Finalize counts it, against its 120,000,000-byte limit: the design's own fields, the decoded palette images and thumbnail, the parts (by part type, the largest first) and the spacecraft fields, with each palette slot's image; and the compressed size as the game's blueprint size check shows it. Changes nothing.",
  inputSchema: objectSchema({}),
  async handler(s, input): Promise<ToolResult> {
    readInput('memory_breakdown', {}, input);
    const d = s.requireDoc('memory_breakdown').design;
    // The compressed figure is made here, where zstd may run, and handed in: memoryBreakdown only reads it.
    let compressed: CompressedSizeCheck | null = null;
    const line = compressedLine(() => (compressed = compressedSizeCheck(d)));
    const m = memoryBreakdown(d, { compressed });
    const lines = [
      `Memory: ${bytes(m.total)}, ${pct(m.share)} of the ${m.limit.toLocaleString('en-US')}-byte limit${m.total > m.limit ? ' (over it)' : ''}.`,
      line,
      `Parts ${bytes(m.parts)}; images ${bytes(m.images)}; design fields ${bytes(m.design)}; spacecraft fields ${bytes(m.spacecraft)}.`,
      'Parts by type:',
      ...m.byType.slice(0, 12).map((r) => `- ${r.name}: ${plural(r.parts, 'part')}, ${bytes(r.bytes)} (${pct(r.bytes / m.limit)})`),
      ...(m.byType.length > 12 ? [`- and ${m.byType.length - 12} more types, ${bytes(m.byType.slice(12).reduce((t, r) => t + r.bytes, 0))}`] : []),
    ];
    const images = slotReport(d).filter((r) => r.kind === 'custom');
    if (images.length) {
      lines.push('Palette images:');
      for (const r of images) lines.push(`- slot ${r.slot}: ${r.size ? `${r.size[0]} x ${r.size[1]} px, ` : ''}${bytes(r.memoryBytes ?? 0)} decoded, ${plural(r.faces, 'face')}`);
    }
    return { text: lines.join(NL) };
  },
};

const FAULT_FIELDS = { part: { type: 'integer', description: 'one part alone: whether it is closed, its open edges by their ends, and its faults' } } as const;

/** Of the open parts, those told with where they are open, and the numbers listed of the rest. */
const OPEN_PARTS = 5, OPEN_NUMBERS = 30;

const shapeNotesTool: ToolDef = {
  name: 'find_shape_faults',
  description:
    "The shape faults of the open design: hull parts that are open, and where; faces lit from behind (their stored normals point away from the side they show), collapsed and sliver faces, T-junctions, void shells the game's inside test misreads, ragged seams, thin wedges, flat bands on a smooth part, shading lines, and the triangle budget. " +
    "They don't block Finalize but show as dark faces, seams or holes in the game. Changes nothing.",
  more: "Pieces turned inside out are in check (piece-inside-out); an open sheet that looks the wrong way is in neither, and render_view with face_orientation shows it.",
  inputSchema: objectSchema(FAULT_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const { part } = readInput('find_shape_faults', FAULT_FIELDS, input);
    const on = s.pairNow(s.requireDoc('find_shape_faults'));
    if (part !== undefined && !questions.part(on.design, part)) throw new ToolRefused(`find_shape_faults: there is no part ${part}`);
    const notes = shapeNotes(on.design).filter((p) => part === undefined || (p.parts.includes(part) && p.id !== 'triangle-budget'));
    const lines: string[] = [];
    if (part === undefined) {
      const open = questions.joins(on, null).skipped;
      if (!notes.length && !open.length) return { text: 'No shape faults.' };
      lines.push(`${plural(notes.length + open.length, 'shape note')}:`);
      for (const id of open.slice(0, OPEN_PARTS)) {
        const places = placesIn(on.design, id);
        lines.push(`- open: ${partText(on.companion.names, id)} is open${places.length ? ` at ${placesText(places)}` : ''}. Its joins aren't looked at while it is.`);
      }
      const rest = open.slice(OPEN_PARTS);
      if (rest.length) lines.push(`- open: ${plural(rest.length, 'more part')}: ${rest.slice(0, OPEN_NUMBERS).join(', ')}${rest.length > OPEN_NUMBERS ? ` and ${rest.length - OPEN_NUMBERS} more` : ''}. part: <number> gives one's.`);
    } else {
      const places = isOpen(on, part) ? placesIn(on.design, part) : [];
      lines.push(places.length ? `${partText(on.companion.names, part).replace(/^p/, 'P')} is open at ${places.length === 1 ? '1 place' : `${places.length} places`}:` : `${partText(on.companion.names, part).replace(/^p/, 'P')} is closed.`);
      for (const p of places.slice(0, 12)) {
        lines.push(`- ${placeWords(p)}`, `  ${edgesText(p)}`);
      }
      if (places.length > 12) lines.push(`and ${places.length - 12} more places`);
      if (notes.length) lines.push(`${plural(notes.length, 'shape note')}:`);
    }
    for (const p of notes) {
      const parts = p.parts.length > 12 ? `${p.parts.slice(0, 12).join(', ')} and ${p.parts.length - 12} more` : p.parts.join(', ');
      lines.push(`- ${p.id}: ${p.title}${parts ? ` [parts ${parts}]` : ''}`, `  ${p.detail}`, `  What to do: ${p.fix}`);
    }
    return { text: lines.join(NL) };
  },
};

/** The import, reference, kit, texture and budget tools. */
export const pipelineTools: readonly ToolDef[] = Object.freeze([
  importMeshTool,
  fitToReferenceTool,
  placeKitTool,
  planTexturesTool,
  bakeTexturesTool,
  hullVolumeTool,
  memoryBreakdownTool,
  shapeNotesTool,
]);
