// SPDX-License-Identifier: MIT
// Claude's tools for sheets, marks, panel lines, displays and lenses, in forms of their own over the core's edits and
// questions (core-rs/src/api/sheets.ts). Here a caller names a strip by its name, a font by its file and a ship's outline by
// its side, and gives of a strip only what changes; the core gets the whole recipe, the font's hash and the outline itself.
// add_layer and set_layer (paint.ts) take their texts and displays through layerFields.
import {
  addMark, addPanelLines, addScreen, copyToDecal, editPanelLines, EDIT_DOCS, flatAreas, fontFiles, makeLens, mapToBest, mapToStrip, markSpot, mirrorTwin, placeDecal,
  previewPanelLines, proposeTrim, refitStrip, renderTexture, resizeToLimit, setDesignColors, setMark, setScreenStyle, setTrimBands, setTrimSheet, shipOutline, snapToStrip, surfaceOf, trimOf as trimInfoOf,
  type EditOp, type FontName, type MarkSpec, type OwnScreenStyle, type ShipOutline, type StripInput, type SurfaceEntry, type SurfaceTexture, type TrimBandsInput, type TrimRecipe, type TrimStrip, type UvSelection, type Vec3,
} from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { wholeSelections } from './faces';

/** The edits whose tools take a form of their own: those here, and set_layer (paint.ts). apply_edits names them all. */
export const SHEET_TOOL_OPS: readonly EditOp[] = Object.freeze([
  'setTrimSheet', 'mapToStrip', 'snapToStrip', 'setTrimBands', 'refitStrip', 'mapToBest', 'mirrorTwin', 'addScreen', 'setScreenStyle', 'setDesignColors', 'addMark', 'setMark', 'placeDecal', 'copyToDecal', 'makeLens', 'addPanelLines', 'editPanelLines', 'setLayer',
]);

/** What those edits take in apply_edits and scripts, where it isn't what their tools take. */
export const SHEET_FORMS =
  "setTrimSheet(texture or null, { name?, strips, density?, widthFt?, into? }): each strip whole every time, { id? (which strip that is there it is; on a new sheet, the id it gets), name, heightFt, color: { name } or { rgba }, picture?: { texture, widthFt } or { keep: true }, lines?: [{ at, widthFt, kind, tone }], pattern?: { kind, spacingFt, sizeFt, at, tone }, kind? }; into by strip id. " +
  "mapToStrip(faces, texture, strip id, { flip?, turn?, along?, lay?: 'proportions', 'fit' (what it does with none), 'true' or 'like', taper?, from?, cut?, scale? }); mapToBest(faces, texture, { strips?: [id], attempt?, within?, allowTurn?, leaveTextured?, lay?, cut? }?); setTrimBands(texture, { size: [w, h], pxPerFt?, bands: [{ id?, name, top, bottom }], boxes?: [{ id?, name, rect }] } or null); refitStrip(texture, strip id, { was? }?); snapUVsToStrip(target, texture, strip id); copyToOtherSide(part, { axis, at }?). " +
  "addScreen(sheet or null, { layout, style: 'lcars', 'plain' or { own: name }, on?: faces, sizePx?: [w, h], title?, labels?, values?, panelFt?, distanceFt?, seed?, silhouette?: api.shipOutline(design, 'top') }). " +
  'addLettering({ what: { text, font? } or { texture }, at, heightFt, normal?, up?, color?: [r, g, b], mirror?: { axis, at }, offsetFt?, overBends? }); setLettering(part, { text?, font?, color?, heightFt? }); placeDecal(texture, { faces } or { at, normal, up?, sizeFt }, { proudFt? }?). ' +
  'makeShipLight(parts, kind, color, { axis?, matchOthers? }?). addPanelLines({ points } or { edges }, { inkFt?, opacity?, color?, mirror?, join?: part }?); editPanelLines(part, { move?, remove?, inkFt?, opacity?, color?, rebuild? }). ' +
  "A font here is 'sans', 'lcars' or { file, sha256 }.";

type Obj = Record<string, unknown>;
const isObj = (v: unknown): v is Obj => v !== null && typeof v === 'object' && !Array.isArray(v) && !(v instanceof Uint8Array);
const num = (x: number): string => String(Math.round(x * 1000) / 1000);
const point = (p: readonly number[]): string => `[${p.map(num).join(', ')}]`;
/** `o` without the fields that are undefined, or undefined when none is left. */
const some = <T extends Obj>(o: T): T | undefined => {
  const kept = Object.entries(o).filter(([, v]) => v !== undefined);
  return kept.length ? (Object.fromEntries(kept) as T) : undefined;
};
const given = <T extends Obj>(o: T): T => some(o) ?? ({} as T);
const NOTHING = 'Nothing was changed.';

const entryOf = (s: Session, tool: string): SurfaceEntry => {
  const doc = s.requireDoc(tool);
  return surfaceOf(doc.design as never, doc.companion as never);
};
const facesOf = (s: Session, tool: string, faces: unknown): UvSelection[] => wholeSelections(s.requireDoc(tool).design, faces as UvSelection[]);

const POINT: JsonSchema = { type: 'array', items: { type: 'number' }, minItems: 3, maxItems: 3 };
const RGB: JsonSchema = { type: 'array', items: { type: 'integer', minimum: 0, maximum: 255 }, minItems: 3, maxItems: 3 };
const FACES: JsonSchema = EDIT_DOCS.applyTexture.params.faces as JsonSchema;
const PLANE: JsonSchema = { type: 'object', properties: { axis: { enum: ['x', 'y', 'z'] }, at: { type: 'number', description: '0 by default' } }, required: ['axis'], additionalProperties: false };

/** The mirror plane as the core takes it: `at` is 0 when left out, the middle of most ships. */
function planeOf(tool: string, v: unknown): { axis: 'x' | 'y' | 'z'; at: number } | undefined {
  if (v === undefined) return undefined;
  const { axis, at = 0, ...rest } = v as { axis?: unknown; at?: unknown };
  if ((axis !== 'x' && axis !== 'y' && axis !== 'z') || typeof at !== 'number' || Object.keys(rest).length) throw new ToolRefused(`${tool}: mirror is { axis: 'x', 'y' or 'z', at?: feet }. ${NOTHING}`);
  return { axis, at };
}

// ------------------------------------------------------------------ fonts and outlines

/**
 * The font a caller names: a built-in one, one the design has already (by its file as sheet_info gives it), or a font file. The session
 * takes a file's bytes, gives them to the core and writes them into the textures folder at the next save, so that nothing is left behind
 * when the edit is refused.
 */
async function fontOf(s: Session, tool: string, v: unknown): Promise<FontName> {
  if (isObj(v)) return v as unknown as FontName;
  if (v === 'sans' || v === 'lcars') return v;
  if (typeof v !== 'string' || !/\.(ttf|otf)$/i.test(v)) throw new ToolRefused(`${tool}: font is 'sans', 'lcars' or a .ttf or .otf file, not ${JSON.stringify(v)}. ${NOTHING}`);
  const own = fontFiles(s.requireDoc(tool).companion as never);
  const known = own.find((f) => f.file === v);
  if (known) return { file: known.file, sha256: known.sha256 };
  const taken = await s.takeFont(v);
  const same = own.find((f) => f.sha256 === taken.sha256);
  if (same) return { file: same.file, sha256: taken.sha256 };
  // Another font the design names may have the file's name.
  const [stem, end] = [taken.file.slice(0, -4), taken.file.slice(-4)];
  let file = taken.file;
  for (let n = 2; own.some((f) => f.file === file); n++) file = `${stem} ${n}${end}`;
  return { file, sha256: taken.sha256 };
}

const VIEWS = ['top', 'side', 'front'];
const styleOf = (v: unknown): unknown => (typeof v !== 'string' || v === 'lcars' || v === 'plain' ? v : { own: v });

/** A layer's or patch's `text` and `screen` as the core takes them: a font by its file, an own style by its name, the ship's outline by its side. */
export async function layerFields<T extends Obj>(s: Session, tool: string, layer: T): Promise<T> {
  const out: Obj = { ...layer };
  if (isObj(out.text) && out.text.font !== undefined && out.text.font !== null) out.text = { ...out.text, font: await fontOf(s, tool, out.text.font) };
  if (isObj(out.screen)) out.screen = screenOf(s, tool, out.screen);
  return out as T;
}
function screenOf(s: Session, tool: string, v: Obj): Obj {
  const side = v.silhouette;
  if (typeof side === 'string' && !VIEWS.includes(side)) throw new ToolRefused(`${tool}: silhouette is 'top', 'side' or 'front'. ${NOTHING}`);
  return {
    ...v,
    ...(v.style === undefined ? {} : { style: styleOf(v.style) }),
    ...(typeof side === 'string' ? { silhouette: shipOutline(s.requireDoc(tool).design, side as ShipOutline['view']) } : {}),
  };
}

const FONT: JsonSchema = { type: 'string', description: "'sans' (the default), 'lcars' (narrow) or a .ttf or .otf file" };
const LAYOUT: JsonSchema = { enum: ['frame', 'header', 'sidebarMenu', 'split', 'schematic', 'readoutGrid', 'keypad', 'alert', 'doorPanel', 'consoleStrip', 'wallDisplay'] };
const STYLE: JsonSchema = { type: 'string', description: "'plain', 'lcars' or one of your own (set_screen_style), as the user's references have it" };
const SIDE: JsonSchema = { enum: ['top', 'side', 'front'], description: "a schematic's ship: this one's outline as it is now, from this side" };
const BOX: JsonSchema = { type: 'array', items: { type: 'integer' }, minItems: 4, maxItems: 4, description: '[x, y, width, height] in px from the top left; the whole sheet by default' };

/** `s` with an empty description on each of its fields, which the list's briefs leave empty (briefs.ts); a tuple keeps the names of its places. */
const bare = (s: JsonSchema): JsonSchema => Object.fromEntries(Object.entries({ description: '', ...s }).map(([k, v]) => [k,
  k === 'description' ? /\[(?:[a-z]+, ){2,}[a-z]+\]/.exec(s.type === 'array' ? String(v) : '')?.[0] ?? ''
  : k === 'properties' ? Object.fromEntries(Object.entries(v as Record<string, JsonSchema>).map(([n, p]) => [n, bare(p)]))
  : k === 'anyOf' || k === 'oneOf' ? (v as JsonSchema[]).map(bare) : k === 'items' ? bare(v as JsonSchema) : v])) as JsonSchema;

/**
 * The core's form of a layer or patch with `text` and `screen` in these tools' form. `fresh`: a new layer's. A patch has its larger
 * fields without words: add_layer has them, and the list is sent whole with every request where a client holds no tools back.
 */
export function layerSchema(core: JsonSchema, fresh: boolean): JsonSchema {
  const p = core.properties as Record<string, JsonSchema & { properties: Record<string, JsonSchema> }>;
  const { text, screen } = p as { text: JsonSchema & { properties: Record<string, JsonSchema> }; screen: JsonSchema & { properties: Record<string, JsonSchema> } };
  const side: JsonSchema = fresh ? SIDE : { anyOf: [SIDE, { type: 'null' }], description: SIDE.description as string };
  const whole: JsonSchema = {
    ...core,
    properties: {
      ...p,
      text: { ...text, properties: { ...text.properties, font: FONT } },
      screen: { ...screen, ...(fresh ? { required: ['layout', 'style'] } : {}), properties: { ...screen.properties, style: STYLE, silhouette: side } },
    },
  } as JsonSchema;
  if (fresh) return whole;
  return { ...whole, properties: Object.fromEntries(Object.entries(whole.properties!).map(([k, v]) => [k, ['mask', 'fill', 'text', 'screen'].includes(k) ? bare(v) : v])) };
}

// ------------------------------------------------------------------ what is there: sheet_info

const stackOf = (e: SurfaceEntry, t: SurfaceTexture) => ('stack' in t.source ? e.stacks?.[t.source.stack] : undefined);
const trimOf = (e: SurfaceEntry, t: SurfaceTexture): TrimRecipe | undefined => stackOf(e, t)?.layers.find((l) => l.strips)?.strips;
const textureOf = (e: SurfaceEntry, tool: string, id: string): SurfaceTexture => {
  const t = e.textures.find((x) => x.id === id);
  if (!t) throw new ToolRefused(`${tool}: there is no texture ${id}; palette_report lists them. ${NOTHING}`);
  return t;
};

/** A recipe as it can be given back to these tools. */
const shown = (o: object): string => JSON.stringify(o, (k, v: unknown) => {
  if (k === 'silhouette' && isObj(v)) return v.view;
  if (k === 'font' && isObj(v)) return v.file;
  if (k === 'style' && isObj(v)) return v.own;
  if (k === 'picture' && isObj(v)) return { widthFt: v.widthFt };
  return typeof v === 'number' ? Math.round(v * 1e4) / 1e4 : v;
});

function sheetLines(e: SurfaceEntry, t: SurfaceTexture): string[] {
  const head = `${t.id} ${t.name}: ${t.repeats ? 'repeats' : 'a picture'}, ${t.place ? `slot ${t.place.slot}${t.place.rect ? ' (on a shared sheet)' : ''}` : 'no slot yet'}`;
  const stack = stackOf(e, t);
  const marked = t.trim ? [`Trim sheet marked on a picture, ${t.trim.size.join(' x ')} px${t.trim.pxPerFt ? `, ${num(t.trim.pxPerFt)} px a foot` : ''}. Strips, top first: ${t.trim.bands.map((b) => `"${b.name}" ${b.top}-${b.bottom}`).join(', ') || 'none'}${t.trim.boxes?.length ? `; pieces: ${t.trim.boxes.map((b) => `"${b.name}" [${b.rect.join(', ')}]`).join(', ')}` : ''}`] : [];
  if (!stack) return [`${head}; not painted in layers (start_texture_layers makes it so).`, ...marked];
  if (stack.unknown) return [`${head}; its layers can't be read by this version of Drydock, so it shows as it was last drawn and can't be edited.`];
  const lines = [`${head}, ${stack.size.join(' x ')} px. Layers, top first:`];
  for (const l of [...stack.layers].reverse()) {
    const set = [l.kind, ...(l.visible ? [] : ['hidden']), ...(l.opacity === 1 ? [] : [`opacity ${num(l.opacity)}`]), ...(l.blend === 'normal' ? [] : [l.blend]), ...(l.mask ? ['masked'] : [])].join(', ');
    lines.push(`- ${l.id} "${l.name}": ${set}${l.text ? ` ${shown(l.text)}` : l.screen ? ` ${shown(l.screen)}` : l.fill ? ` ${shown(l.fill)}` : ''}`);
    if (!l.strips) continue;
    lines.push(`  trim sheet at ${num(l.strips.pxPerFt)} px a foot (density ${l.strips.density}), width_ft ${l.strips.widthFt}. Strips, top first:`);
    for (const x of l.strips.strips) lines.push(`  ${shown(x)}`);
  }
  return lines;
}

const LINE_POINTS = 60;
/** The most of one kind an answer writes out, and the most points of one line: the rest is counted. */
const OF_A_KIND = 40;
const POINTS_OF_A_LINE = 20;
const capped = <T>(list: readonly T[], most = OF_A_KIND): { shown: readonly T[]; more: number } => ({ shown: list.slice(0, most), more: Math.max(0, list.length - most) });
const andMore = (more: number, what: string): string[] => (more ? [`and ${more} more ${what}`] : []);
type LineNetwork = NonNullable<SurfaceEntry['lines']>[string];
function networkLines(id: string, n: LineNetwork, near?: Vec3): string[] {
  const head = `Part ${id}: panel lines, ${n.lines.length} lines over ${n.points.length} points, ink_ft ${num(n.inkFt)}, opacity ${num(n.opacity)}, color [${n.color.join(', ')}]${n.mirror ? `, mirrored at ${n.mirror.axis} = ${num(n.mirror.at)} (the points are one side's)` : ''}.`;
  const far = (p: Vec3): number => (near ? Math.hypot(p[0] - near[0], p[1] - near[1], p[2] - near[2]) : 0);
  const all = n.points.map((p, i) => ({ p, i, d: far(p) })).sort((a, b) => a.d - b.d || a.i - b.i);
  const some = all.slice(0, LINE_POINTS);
  const on = new Set(some.map((x) => x.i));
  const lines = n.lines.map((l, i) => ({ l, i })).filter(({ l }) => l.some((x) => on.has(x)));
  const listed = capped(lines);
  const pointsOf = (l: readonly number[]): string => {
    const p = capped(l, POINTS_OF_A_LINE);
    return `${p.shown.join('-')}${p.more ? ` and ${p.more} more points` : ''}`;
  };
  return [
    head,
    `Points: ${some.map(({ p, i }) => `${i} ${point(p)}`).join(', ')}${all.length > some.length ? `; ${all.length - some.length} more (near gives those round a place)` : ''}`,
    `Lines, by their points: ${[...listed.shown.map(({ l, i }) => `${i}: ${pointsOf(l)}`), ...andMore(listed.more, 'lines (near gives those round a place)')].join(', ')}`,
  ];
}

function markLine(e: SurfaceEntry, id: string): string {
  const m = e.marks![id]!;
  const t = e.textures.find((x) => x.id === m.texture);
  const text = t && stackOf(e, t)?.layers.find((l) => l.text)?.text;
  return `Part ${id}: mark ${text ? `"${text.text}"` : `of ${m.texture}${t ? ` ${t.name}` : ''}`}, height_ft ${num(m.capFt)}${text ? `, font ${typeof text.font === 'string' ? text.font : text.font.file}` : ''}${m.overBends ? ', over bends' : ''}${m.twin === undefined ? '' : `, twin ${m.twin}`}.`;
}

const INFO = {
  texture: { type: 'string', description: 'one texture (tex-3), layer by layer' },
  part: { type: 'integer', description: 'one mark, or panel lines with points and lines by number' },
  near: { type: 'array', description: 'with part: the points nearest [x, y, z]', schema: POINT },
} as const;

const infoTool: ToolDef = {
  name: 'list_sheets_and_marks',
  description:
    'Lists textures in layers, trim sheets with their strips, marks, panel lines, design colors and own screen styles; or tells one whole, in the form the tools take it back. Read it before you change one. Changes nothing.',
  inputSchema: objectSchema(INFO),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'list_sheets_and_marks';
    const f = readInput(tool, INFO, input);
    const e = entryOf(s, tool);
    if (f.texture !== undefined && f.part !== undefined) throw new ToolRefused(`${tool}: give texture or part, not both`);
    if (f.near !== undefined && f.part === undefined) throw new ToolRefused(`${tool}: near goes with part`);
    if (f.texture !== undefined) return { text: sheetLines(e, textureOf(e, tool, f.texture)).join('\n') };
    if (f.part !== undefined) {
      const id = String(f.part);
      if (e.marks?.[id]) return { text: markLine(e, id) };
      if (e.lines?.[id]) return { text: networkLines(id, e.lines[id]!, f.near as Vec3 | undefined).join('\n') };
      throw new ToolRefused(`${tool}: part ${id} is neither a mark nor panel lines that Drydock keeps a record of; without part it lists those`);
    }
    const lines: string[] = [];
    const painted = capped(e.textures.filter((t) => stackOf(e, t)));
    for (const t of painted.shown) {
      const stack = stackOf(e, t)!;
      const trim = trimOf(e, t);
      const kinds = stack.layers.filter((l) => l.text || l.screen).length;
      lines.push(`- ${t.id} ${t.name}: ${stack.unknown ? "layers this version can't read" : trim ? `trim sheet: ${[...capped(trim.strips).shown.map((x) => `${x.name} ${num(x.heightFt)} ft`), ...andMore(capped(trim.strips).more, 'strips')].join(', ')}` : `${stack.layers.length} layers`}, ${stack.size.join(' x ')} px${kinds ? `, ${kinds} texts and displays` : ''}${t.place ? '' : ', no slot yet'}`);
    }
    lines.push(...andMore(painted.more, 'textures painted in layers; palette_report lists all textures.'));
    if (lines.length) lines.unshift('Painted in layers:');
    const trims = capped(e.textures.filter((t) => t.trim));
    lines.push(...trims.shown.map((t) => `- ${t.id} ${t.name}: a picture with ${t.trim!.bands.length} strips and ${t.trim!.boxes?.length ?? 0} pieces marked on it`), ...andMore(trims.more, 'pictures with strips'));
    const marks = capped(Object.keys(e.marks ?? {}));
    lines.push(...marks.shown.map((id) => markLine(e, id)), ...andMore(marks.more, 'marks; list_parts has their parts.'));
    const networks = capped(Object.entries(e.lines ?? {}));
    lines.push(...networks.shown.map(([id, n]) => networkLines(id, n)[0]!), ...andMore(networks.more, 'parts of panel lines; list_parts has them.'));
    if (e.colors) lines.push(colorsLine(e));
    if (e.screenStyles) {
      const styles = capped(Object.entries(e.screenStyles));
      lines.push(`Screen styles: ${[...styles.shown.map(([k, v]) => `${k} ${shown(v)}`), ...andMore(styles.more, 'styles')].join('; ')}`);
    }
    return { text: lines.length ? lines.join('\n') : 'No texture is painted in layers, and there are no marks, panel lines, design colors or screen styles of your own.' };
  },
};

/** `r` with the texture an edit made or changed told in full: the one that is new since `before`, else `id`. */
function withSheet(s: Session, tool: string, before: SurfaceEntry, r: ToolResult, id?: string): ToolResult {
  const now = entryOf(s, tool);
  const t = now.textures.find((x) => (id === undefined ? !before.textures.some((y) => y.id === x.id) : x.id === id));
  return t ? { ...r, text: [r.text, ...sheetLines(now, t)].join('\n') } : r;
}

// ------------------------------------------------------------------ trim sheets

const COLOR: JsonSchema = (EDIT_DOCS.addLayer.params.layer as { properties: { fill: { anyOf: JsonSchema[] } } }).properties.fill.anyOf[0]!;
const STRIP: JsonSchema = {
  type: 'object',
  properties: {
    name: { type: 'string' },
    id: { type: 'string', description: 'only to rename a strip' },
    heightFt: { type: 'number', description: 'of the faces it is for' },
    color: COLOR,
    picture: {
      anyOf: [{ type: 'object', properties: { texture: { type: 'string', description: 'a repeating one, copied in' }, widthFt: { type: 'number', description: 'of one repeat' } }, required: ['widthFt'], additionalProperties: false }, { type: 'null' }],
      description: 'its grain',
    },
    lines: {
      type: 'array',
      items: { type: 'object', properties: { at: { type: 'number', description: '0 bottom to 1 top' }, widthFt: { type: 'number', description: '0.03 by default' }, kind: { enum: ['line', 'highlight'] }, tone: { type: 'number', description: '-1 black to 1 white' } }, required: ['at'], additionalProperties: false },
      description: 'along it',
    },
    pattern: {
      anyOf: [{ type: 'object', properties: { kind: { enum: ['holes', 'ribs', 'rivets'] }, spacingFt: { type: 'number' }, sizeFt: { type: 'number' }, at: { type: 'number', description: '0.5 by default' }, tone: { type: 'number' } }, additionalProperties: false }, { type: 'null' }],
    },
    kind: { enum: ['band', 'pictures'], description: "'pictures': for displays" },
  },
  additionalProperties: false,
};

const AUTO: JsonSchema = { anyOf: [{ type: 'number' }, { const: 'auto' }] };
const TRIM = {
  texture: { type: 'string', description: 'the trim sheet to change (tex-3); left out, a new one' },
  strips: { type: 'array', required: true, description: 'every strip, top first; one left out is removed. Of one that is there, its name and what changes', items: STRIP },
  name: { type: 'string', description: "a new sheet's" },
  density: { type: 'number', description: 'px a foot; for a room by default', schema: AUTO },
  width_ft: { type: 'number', description: 'the narrowest that does by default', schema: AUTO },
  into: { type: 'object', description: 'where the faces of a removed strip go: { its name: a strip }', schema: { type: 'object', additionalProperties: { type: 'string' } } },
} as const;

/** A strip of `trim` by its id or its name, or a refusal that lists them. */
function stripOf(tool: string, t: SurfaceTexture, trim: TrimRecipe | undefined, by: string): TrimStrip {
  if (!trim) throw new ToolRefused(`${tool}: ${t.id} ${t.name} is no trim sheet; set_trim_sheet makes one. ${NOTHING}`);
  const named = trim.strips.filter((x) => x.name === by);
  const one = trim.strips.find((x) => x.id === by) ?? (named.length === 1 ? named[0] : undefined);
  if (!one) throw new ToolRefused(`${tool}: ${t.id} has ${named.length ? `${named.length} strips named "${by}"; give the id` : `no strip "${by}"`}; its strips are ${trim.strips.map((x) => `"${x.name}" (${x.id})`).join(', ')}. ${NOTHING}`);
  return one;
}

/** The id of a strip or piece of a trim sheet, drawn or marked on a picture, by its id or its name. */
function stripId(s: Session, tool: string, t: SurfaceTexture, by: string): string {
  const doc = s.requireDoc(tool);
  const trim = trimInfoOf(doc.design, doc.companion as never, t.id);
  if (!trim) throw new ToolRefused(`${tool}: ${t.id} ${t.name} is no trim sheet; set_trim_sheet draws one, and mark_strips makes one of a finished picture. ${NOTHING}`);
  const named = trim.strips.filter((x) => x.name === by);
  const one = trim.strips.find((x) => x.id === by) ?? (named.length === 1 ? named[0] : undefined);
  if (!one) throw new ToolRefused(`${tool}: ${t.id} has ${named.length ? `${named.length} strips named "${by}"; give the id` : `no strip "${by}"`}; its strips are ${trim.strips.map((x) => `"${x.name}" (${x.id})`).join(', ')}. ${NOTHING}`);
  return one.id;
}

/** The strips as the core takes them: each that is there with what was left out, and the defaults of lines and patterns put in. */
function stripsOf(tool: string, t: SurfaceTexture | null, trim: TrimRecipe | undefined, list: readonly unknown[]): StripInput[] {
  const taken = new Set<string>();
  return list.map((v, i) => {
    const what = `strips[${i}]`;
    if (!isObj(v)) throw new ToolRefused(`${tool}: ${what} is { name, heightFt, color, picture?, lines?, pattern?, kind? }. ${NOTHING}`);
    const odd = Object.keys(v).find((k) => !Object.hasOwn(STRIP.properties!, k));
    if (odd) throw new ToolRefused(`${tool}: ${what} has no field "${odd}"; it takes ${Object.keys(STRIP.properties!).join(', ')}. ${NOTHING}`);
    const was = trim && (typeof v.id === 'string' ? stripOf(tool, t!, trim, v.id) : trim.strips.find((x) => x.name === v.name && !taken.has(x.id)));
    if (typeof v.id === 'string' && !was) throw new ToolRefused(`${tool}: ${what}: a new sheet's strips have no id yet; Drydock gives it. ${NOTHING}`);
    if (was && taken.has(was.id)) throw new ToolRefused(`${tool}: ${what}: the strip "${was.name}" is in the list twice. ${NOTHING}`);
    if (was) taken.add(was.id);
    if (!was) for (const k of ['name', 'heightFt', 'color']) if (v[k] === undefined || v[k] === null) throw new ToolRefused(`${tool}: ${what}: a new strip needs its ${k}${trim ? `; the strips that are there are ${trim.strips.map((x) => `"${x.name}"`).join(', ')}` : ''}. ${NOTHING}`);
    const lines = Array.isArray(v.lines) ? v.lines.map((l) => (isObj(l) ? { kind: 'line', widthFt: 0.03, tone: l.kind === 'highlight' ? 0.25 : -0.35, ...l } : l)) : v.lines;
    const pattern = v.pattern === undefined ? was?.pattern : isObj(v.pattern) ? { at: 0.5, tone: -0.35, ...was?.pattern, ...v.pattern } : undefined;
    const picture = v.picture === undefined ? (was?.picture ? { keep: true } : undefined) : isObj(v.picture) ? (v.picture.texture === undefined ? { keep: true, ...v.picture } : v.picture) : undefined;
    if (isObj(picture) && 'keep' in picture && !was?.picture) throw new ToolRefused(`${tool}: ${what}: its picture needs a texture, the one whose picture is copied in. ${NOTHING}`);
    return given({
      id: was?.id, name: v.name ?? was?.name, kind: v.kind ?? was?.kind, heightFt: v.heightFt ?? was?.heightFt, color: v.color ?? was?.color, picture, lines: lines ?? was?.lines, pattern,
    }) as unknown as StripInput;
  });
}

const trimTool: ToolDef = {
  name: 'set_trim_sheet',
  description:
    'Makes or changes a trim sheet: strips one above the other in one picture and one slot, each a material, border or rail that runs on along its length. map_to_strip lays faces on them. ' +
    'When a strip is made taller or moved, the faces stay on it.',
  more:
    "Give a strip the height of the faces it is for, in feet: the strip is stretched to the height of the faces it is laid on. A strip's lines are drawn along it: 'line' darker, 'highlight' lighter, each mixed with the strip's color by tone. A pattern (holes, ribs, rivets) needs spacingFt and sizeFt, and keeps its spacing exactly; ribs run up the whole strip. " +
    'A picture gives a strip its grain: the picture of a texture of the list that repeats (draw_picture makes one), widthFt feet wide a repeat, copied into the sheet, so the texture itself needs no slot afterwards. null takes a picture or a pattern off. ' +
    'With flat strips the sheet is only 8 px wide; patterns and pictures widen it, and the answer gives the size. When the strips do not fit in 2048 rows the density is lowered, with a note; a sheet holds 85 strips at most. A sheet keeps its density when "auto" is sent again: to have it worked out anew, set a number first and then "auto". Layers that lie over the strips (add_layer, add_screen) move with them, and widen a narrow sheet first; what lies over a strip that is removed goes with it. ' +
    "A sheet gets its slot when faces are first laid on it. A strip that is removed while faces show it is refused unless into names the strip they go to. Wrong: sending only the strip that changes, which removes the others.",
  inputSchema: objectSchema(TRIM),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'set_trim_sheet';
    // 'auto' puts a density or a width back to what Drydock works out.
    const auto = isObj(input) ? Object.keys(input).filter((k) => (k === 'density' || k === 'width_ft') && input[k] === 'auto') : [];
    const f = readInput(tool, TRIM, auto.length ? Object.fromEntries(Object.entries(input as Obj).filter(([k]) => !auto.includes(k))) : input);
    const before = entryOf(s, tool);
    const t = f.texture === undefined ? null : textureOf(before, tool, f.texture);
    const trim = t ? trimOf(before, t) : undefined;
    if (t && !trim) stripOf(tool, t, trim, '');
    const strips = stripsOf(tool, t, trim, f.strips);
    const into = f.into && Object.fromEntries(Object.entries(f.into).map(([from, to]) => {
      if (!t) throw new ToolRefused(`${tool}: into is for a sheet that is there. ${NOTHING}`);
      return [stripOf(tool, t, trim, from).id, stripOf(tool, t, trim, String(to)).id];
    }));
    const r = await s.edit('trim sheet', [setTrimSheet(f.texture ?? null, given({
      name: f.name, strips, density: auto.includes('density') ? 'auto' as const : f.density ?? trim?.density, widthFt: auto.includes('width_ft') ? 'auto' as const : f.width_ft ?? trim?.widthFt, into,
    }))]);
    const gone = trim?.strips.filter((x) => !strips.some((y) => y.id === x.id)) ?? [];
    return withSheet(s, tool, before, gone.length ? { ...r, text: `${r.text}\nStrips removed: ${gone.map((x) => `"${x.name}"`).join(', ')}.` } : r, f.texture);
  },
};

const MAP = {
  faces: { type: 'array', required: true, description: 'the faces: one entry per part, e.g. [{ part: 12 }]', schema: FACES },
  texture: { type: 'string', required: true, description: 'the trim sheet' },
  strip: { type: 'string', description: 'by name; left out, each run of faces takes the one that fits it best' },
  lay: { type: 'string', description: "'proportions' (nothing is stretched), 'fit' (stretched over the height; for flat colors and lines) or 'true' (as large as drawn)", schema: { enum: ['proportions', 'fit', 'true'] } },
  cut: { type: 'boolean', description: "with 'true': cut faces taller than the strip into rows; ask the user" },
  attempt: { type: 'integer', description: 'without strip: 1, 2, ... for another choice among equals' },
  keep_proportions: { type: 'boolean', description: "the same as lay 'proportions'" },
  flip: { type: 'boolean', description: 'half round, never mirrored' },
  turn: { type: 'boolean', description: 'a quarter round' },
  along: { type: 'array', description: 'the way it runs; the long way by default', schema: POINT },
} as const;

const mapTool: ToolDef = {
  name: 'map_to_strip',
  description:
    'Puts faces on a strip of a trim sheet, running on without a jump from face to face and part to part: give a whole wall or rail in one call. Bands of any other texture: mark_strips first, or strip_u_v.',
  more:
    "Give lay 'proportions' unless the strip is flat colors and lines: with no lay the strip is stretched over the faces' height and not along, and the answer says when the two differ by more than a quarter and which strip is nearer. Faces that touch only at a corner, or lie apart, each start anew. Faces that are there already on the strip are joined to. A band that closes on itself can have one jump, and the answer says where; map the hidden side last, in a call of its own, to have it there. " +
    "Without strip, faces that show another texture stay, and so do those that every strip would have to be stretched too much for: they want a repeating texture. A piece (mark_strips) is laid once on each flat place. The states of a door are laid apart. A 'pictures' strip takes no faces this way: add_screen with sheet and faces does.",
  inputSchema: objectSchema(MAP),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'map_to_strip';
    const f = readInput(tool, MAP, input);
    const t = textureOf(entryOf(s, tool), tool, f.texture);
    const faces = facesOf(s, tool, f.faces);
    if (f.strip === undefined) {
      if (f.turn !== undefined || f.along !== undefined) throw new ToolRefused(`${tool}: turn and along go with a strip. ${NOTHING}`);
      return s.edit('map to best strips', [mapToBest(faces, f.texture, some({ flip: f.flip, lay: f.keep_proportions ? 'proportions' as const : f.lay as 'fit' | undefined, cut: f.cut, attempt: f.attempt }))]);
    }
    if (f.attempt !== undefined) throw new ToolRefused(`${tool}: attempt goes without a strip. ${NOTHING}`);
    const opts = some({ flip: f.flip, turn: f.turn, along: f.along as Vec3 | undefined, lay: f.lay as 'fit' | undefined, cut: f.cut, keepProportions: f.keep_proportions });
    return s.edit('map to strip', [mapToStrip(faces, f.texture, stripId(s, tool, t, f.strip), opts)]);
  },
};

const MARK_STRIPS = {
  texture: MAP.texture,
  strips: { type: 'array', description: 'every strip: its rows in px from the top. Left out, the answer proposes them and changes nothing', items: { type: 'object', properties: { name: { type: 'string' }, top: { type: 'integer' }, bottom: { type: 'integer' } }, required: ['name', 'top', 'bottom'], additionalProperties: false } },
  pieces: { type: 'array', description: 'things laid once, a vent or a hatch: [x, y, width, height] in px', items: { type: 'object', properties: { name: { type: 'string' }, rect: { type: 'array', items: { type: 'integer' }, minItems: 4, maxItems: 4 } }, required: ['name', 'rect'], additionalProperties: false } },
  px_per_ft: { type: 'number', description: 'how many of its px make a foot' },
  refit: { type: 'boolean', description: 'lay the faces of strips whose edges you move on them again; else they stay where they are' },
} as const;

const markStripsTool: ToolDef = {
  name: 'mark_strips',
  description: 'Makes a trim sheet of a finished picture: marks its strips, for map_to_strip. The picture and the faces stay as they are. Without strips it proposes them, from the faces that show it or from its colors.',
  inputSchema: objectSchema(MARK_STRIPS),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'mark_strips';
    const f = readInput(tool, MARK_STRIPS, input);
    const t = textureOf(entryOf(s, tool), tool, f.texture);
    const doc = s.requireDoc(tool);
    const propose = async (): Promise<ReturnType<typeof proposeTrim>> => proposeTrim(doc.design, doc.companion as never, t.id, { sources: Object.fromEntries(await s.surfaceSourcesNow()) });
    if (f.strips === undefined && f.pieces === undefined) {
      const p = await propose();
      const from = p.from === 'faces' ? `from ${p.used} of the ${p.faces} faces that show it (${p.across} lie over several strips, ${p.tiled} repeat it up and down)` : "from the picture's own colors";
      return { text: `Proposed ${from}, on ${p.bands.size.join(' x ')} px${p.bands.pxPerFt ? `, px_per_ft ${num(p.bands.pxPerFt)}` : ''}. ${NOTHING}\nstrips: ${JSON.stringify(p.bands.bands.map(({ name, top, bottom }) => ({ name, top, bottom })))}${p.bands.boxes?.length ? `\npieces: ${JSON.stringify(p.bands.boxes.map(({ name, rect }) => ({ name, rect })))}` : ''}` };
    }
    const was = t.trim;
    const idOf = (list: readonly { id: string; name: string }[] | undefined, name: string): { id?: string } => { const x = list?.find((y) => y.name === name); return x ? { id: x.id } : {}; };
    const bands = (f.strips ?? was?.bands ?? []) as TrimBandsInput['bands'], boxes = (f.pieces ?? was?.boxes ?? []) as NonNullable<TrimBandsInput['boxes']>;
    const size = was?.size ?? (await propose()).bands.size;
    const o: TrimBandsInput = { size, ...(f.px_per_ft === undefined ? {} : { pxPerFt: f.px_per_ft }), bands: bands.map((b) => ({ ...idOf(was?.bands, b.name), ...b })), boxes: boxes.map((b) => ({ ...idOf(was?.boxes, b.name), ...b })) };
    const box = (b: { top: number; bottom: number } | { rect: readonly number[] }): readonly number[] => ('rect' in b ? b.rect : [0, b.top, size[0], b.bottom - b.top]);
    const old = [...was?.bands ?? [], ...was?.boxes ?? []];
    const now = [...o.bands, ...o.boxes ?? []];
    const moved = f.refit ? old.filter((b) => now.some((x) => x.id === b.id && box(x).join() !== box(b).join())) : [];
    return s.edit('mark strips', [setTrimBands(t.id, o), ...moved.map((b) => refitStrip(t.id, b.id, { was: box(b) as [number, number, number, number] }))]);
  },
};

const SNAP = {
  target: { type: 'array', required: true, description: 'faces; their islands go whole', schema: FACES },
  texture: MAP.texture,
  strip: { type: 'string', required: true, description: 'by name' },
} as const;

const snapTool: ToolDef = {
  name: 'snap_u_vs_to_strip',
  description: 'Moves UV islands onto a strip, each scaled evenly to fill its height: for odd shapes you unwrapped. map_to_strip lays plain runs of faces.',
  inputSchema: objectSchema(SNAP),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'snap_u_vs_to_strip';
    const f = readInput(tool, SNAP, input);
    const t = textureOf(entryOf(s, tool), tool, f.texture);
    return s.edit('snap to strip', [snapToStrip(facesOf(s, tool, f.target), f.texture, stripId(s, tool, t, f.strip))]);
  },
};

const TWIN = {
  part: { type: 'integer', required: true, description: 'the part to copy' },
  axis: { type: 'string', description: "'x', 'y' or 'z', square to the plane; the part's live symmetry by default" },
  at: { type: 'number', description: 'where on it, feet' },
} as const;

const twinTool: ToolDef = {
  name: 'copy_to_other_side',
  description: 'Copies a part to the other side of the ship with its letters and pictures reading right, not backward as on a plain mirrored copy. It costs no slot. The two are not linked.',
  inputSchema: objectSchema(TWIN),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('copy_to_other_side', TWIN, input);
    return s.edit('Mirror Copy', [mirrorTwin(f.part, some({ axis: f.axis as 'x' | undefined, at: f.at }))]);
  },
};

// ------------------------------------------------------------------ displays, own styles, colors

const TEXTS: JsonSchema = { type: 'array', items: { type: 'string' } };
const SCREEN = {
  layout: { type: 'string', required: true, description: 'a refusal names those that fit the shape', schema: LAYOUT },
  style: { type: 'string', required: true, description: STYLE.description as string },
  faces: { type: 'array', description: 'to show it; its shape is theirs', schema: FACES },
  sheet: { type: 'string', description: 'a texture in layers with room for it; left out, a new one' },
  title: { type: 'string', description: '' },
  labels: { type: 'array', description: 'filler words when left out', schema: TEXTS },
  values: { type: 'array', description: 'filler numbers when left out', schema: TEXTS },
  palette: { type: 'string', description: "one of its style's" },
  seed: { type: 'integer', description: 'other filler' },
  panel_ft: { type: 'number', description: "the panel's shorter side; 0.75" },
  distance_ft: { type: 'number', description: 'how far it is read from; 3.5, a doorPanel 5' },
  silhouette: { type: 'string', description: SIDE.description as string, schema: SIDE },
} as const;

const screenTool: ToolDef = {
  name: 'add_screen',
  description:
    'Draws a control display and puts it on faces, lit by itself, with your words on it. set_layer with screen changes it later. ' +
    'Ask the user what it is for. It is a still picture: the game\'s live displays are parts (list_part_types).',
  more:
    "distance_ft sets the smallest lettering, so a display read from far has fewer and larger words. The words left out are filler that reads as no language: give title, labels and values for what a player should read. Several displays on one sheet share its slot: name the first one's texture as sheet. A sheet with no room grows downward, to 2048 px, and the faces that are on it keep what they show. " +
    "On a trim sheet it goes in a strip of kind 'pictures'. silhouette is a snapshot: after the hull changed, give it again with set_layer. A shape outside what a layout fits is refused with the layouts that do fit it. 'lcars' is one well-known style of colored bars; take it only when the user's references show it.",
  inputSchema: objectSchema(SCREEN),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'add_screen';
    const f = readInput(tool, SCREEN, input);
    if (f.faces === undefined && f.sheet === undefined) throw new ToolRefused(`${tool}: give the faces to show it, or a sheet to draw it on. ${NOTHING}`);
    const before = entryOf(s, tool);
    if (f.sheet !== undefined) textureOf(before, tool, f.sheet);
    const o = screenOf(s, tool, given({
      layout: f.layout, style: f.style, palette: f.palette, title: f.title, labels: f.labels, values: f.values, seed: f.seed, panelFt: f.panel_ft, distanceFt: f.distance_ft, silhouette: f.silhouette,
      on: f.faces && facesOf(s, tool, f.faces),
    }));
    return withSheet(s, tool, before, await s.edit('add screen', [addScreen(f.sheet ?? null, o as never)]), f.sheet);
  },
};

const STYLE_FIELDS = {
  name: { type: 'string', required: true, description: 'one that is there changes in what you give' },
  colors: {
    type: 'object', description: 'each [r, g, b]',
    schema: { type: 'object', properties: { background: RGB, accents: { type: 'array', items: RGB, description: '1 to 16' }, text: RGB, ink: { ...RGB, description: 'text on an accent' }, dim: { ...RGB, description: 'rules and what is off' } }, additionalProperties: false },
  },
  corners: { type: 'string', description: '', schema: { enum: ['square', 'round', 'cut'] } },
  font: { type: 'string', description: FONT.description as string },
  bar: { type: 'number', description: 'how thick its bars are, 0.5 to 2' },
  remove: { type: 'boolean', description: 'refused while a display uses it' },
} as const;

const styleTool: ToolDef = {
  name: 'set_screen_style',
  description: "Makes or changes a display style of your own, from the user's references, for add_screen. The displays that use it are drawn again.",
  inputSchema: objectSchema(STYLE_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'set_screen_style';
    const f = readInput(tool, STYLE_FIELDS, input);
    if (f.name === 'lcars' || f.name === 'plain') throw new ToolRefused(`${tool}: ${f.name} is a built-in style; give yours another name. ${NOTHING}`);
    if (f.remove) return s.edit('set screen style', [setScreenStyle(f.name, null)]);
    const was = entryOf(s, tool).screenStyles?.[f.name];
    const colors = { ...was?.colors, ...f.colors } as Obj;
    const missing = ['background', 'accents', 'text', 'ink', 'dim'].filter((k) => colors[k] === undefined);
    if (missing.length) throw new ToolRefused(`${tool}: a new style needs all its colors; ${missing.join(', ')} ${missing.length === 1 ? 'is' : 'are'} missing. ${NOTHING}`);
    const style = { colors, corners: f.corners ?? was?.corners ?? 'square', font: f.font === undefined ? was?.font ?? 'sans' : await fontOf(s, tool, f.font), bar: f.bar ?? was?.bar ?? 1 } as unknown as OwnScreenStyle;
    return s.edit('set screen style', [setScreenStyle(f.name, style)]);
  },
};

const colorsLine = (e: SurfaceEntry): string => {
  const all = Object.entries(e.colors ?? {});
  return all.length ? `Design colors: ${all.map(([k, v]) => `${k} [${v.join(', ')}]`).join('; ')}.` : 'The design has no design colors.';
};

const COLORS = {
  set: { type: 'object', description: 'by name: [r, g, b], or null to delete one', schema: { type: 'object', additionalProperties: { anyOf: [RGB, { type: 'null' }] } } },
  repaint: { type: 'boolean', description: 'left out, what uses a changed color keeps the old one' },
} as const;

const colorsTool: ToolDef = {
  name: 'design_colors',
  description: "Lists the design's named colors, or sets some. Fills, texts and strips that take a color as { name } follow it with repaint, and so do the faces painted in it. Ask the user before you repaint.",
  inputSchema: objectSchema(COLORS),
  more: 'repaint finds painted faces by the old color itself, so a face that has the same color by chance changes too. Without repaint, and when a color is deleted, everything keeps the old color as one of its own and no longer follows the name.',
  async handler(s, input): Promise<ToolResult> {
    const tool = 'design_colors';
    const f = readInput(tool, COLORS, input);
    if (f.set === undefined) {
      if (f.repaint !== undefined) throw new ToolRefused(`${tool}: repaint goes with set`);
      return { text: colorsLine(entryOf(s, tool)) };
    }
    const r = await s.edit('design colors', [setDesignColors(f.set as never, some({ repaint: f.repaint }))]);
    return { ...r, text: `${r.text}\n${colorsLine(entryOf(s, tool))}` };
  },
};

const RENDER = {
  texture: { type: 'string', required: true, description: 'like tex-3' },
  game: { type: 'boolean', description: 'its stored sheet, as the game has it' },
  layers: { type: 'array', description: 'these alone, hidden ones too', schema: TEXTS },
  size: { type: 'integer', description: "the longest side of the picture in the answer, 64 to 2048 px; 1024 when left out, and never more than the sheet's own" },
} as const;

/** The longest side of the picture an answer carries when none is asked for, px: a larger one costs a model more than it shows. */
const RENDER_MOST_PX = 1024;

const renderTool: ToolDef = {
  name: 'render_texture',
  description: "Shows a texture's picture flat: its layers in full color, or what the game gets after a commit. render_view shows it on the ship. Changes nothing.",
  inputSchema: objectSchema(RENDER),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'render_texture';
    const f = readInput(tool, RENDER, input);
    if (f.game && f.layers) throw new ToolRefused(`${tool}: layers goes without game: the stored sheet is one picture`);
    const { size: most = RENDER_MOST_PX } = f;
    if (most < 64 || most > 2048) throw new ToolRefused(`${tool}: size is a number of pixels from 64 to 2048`);
    const doc = s.requireDoc(tool);
    const t = textureOf(entryOf(s, tool), tool, f.texture);
    const full = renderTexture(doc.design, doc.companion as never, f.texture, given({ as: f.game ? 'game' as const : undefined, layers: f.layers as string[] | undefined }));
    const { png, from, to } = resizeToLimit(full, most);
    const size = from[0] === to[0] && from[1] === to[1] ? `${from[0]} x ${from[1]} px` : `${from[0]} x ${from[1]} px, shown here at ${to[0]} x ${to[1]}`;
    const description = `${t.name}, ${f.game ? 'as the game shows it' : f.layers ? `${(f.layers as string[]).join(', ')} alone` : 'its layers in full color'}, ${size}.`;
    // A copy that owns its buffer, as every tool result carrying PNG bytes is.
    return { text: description, images: [{ png: new Uint8Array(png), description }] };
  },
};

// ------------------------------------------------------------------ marks and decals

const MARK = {
  text: { type: 'string', description: 'one line' },
  font: { type: 'string', description: FONT.description as string },
  texture: { type: 'string', description: 'a picture, in place of text' },
  at: { type: 'array', required: true, description: 'its middle, on the hull', schema: POINT },
  height_ft: { type: 'number', required: true, description: 'of the capitals, or of the picture' },
  color: { type: 'array', description: '[r, g, b]; white by default', schema: RGB },
  up: { type: 'array', description: 'the way its top points', schema: POINT },
  normal: { type: 'array', description: "the way it faces; the hull's by default", schema: POINT },
  mirror: { type: 'object', description: 'one on the other side too', schema: PLANE },
  over_bends: { type: 'boolean', description: 'on a gently curved hull, bent with it' },
  dry_run: { type: 'boolean', description: 'only tell whether it fits, how high it could be, and where there is room' },
} as const;

const MOST_PARTS = 12;
const facesLine = (list: readonly UvSelection[]): string => {
  const said = list.slice(0, MOST_PARTS).map((x) => {
    const faces = Array.isArray(x.faces) ? x.faces : [];
    return `part ${x.part}${faces.length ? ` faces ${faces.slice(0, 12).join(', ')}${faces.length > 12 ? ` and ${faces.length - 12} more` : ''}` : ''}`;
  });
  return `${said.join('; ')}${list.length > MOST_PARTS ? `; and ${list.length - MOST_PARTS} more parts` : ''}`;
};
const WHY = { bent: 'the hull bends under it', edge: 'the hull ends or steps under it', blocked: 'something stands over the hull there' } as const;

const markTool: ToolDef = {
  name: 'add_lettering',
  description:
    'Puts lettering or a small picture on a flat place of the hull, as a Decal part just off the skin: sharp, for little memory and a shared slot. ' +
    'Refused where the hull bends, steps or ends under it or something stands over it, with the largest height that fits. Names the game fills in (ship, captain, empire) are parts (list_part_types).',
  more:
    'Try with dry_run first, on a hull with detail. The box judged is the lettering with a small margin; panel lines, decals and other marks under it do not stop it. at may lie a little off the skin; the face nearest it counts. over_bends sets the flat rule aside and says how far the mark is stretched: up to about 1.1 is hard to see. ' +
    'A two-color picture with one color clear takes color, as lettering does; any other keeps its own. With mirror, if either side does not fit neither is made, and dry_run judges only the side given. set_lettering changes it later, and transform_parts moves it.',
  inputSchema: objectSchema(MARK),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'add_lettering';
    const f = readInput(tool, MARK, input);
    if ((f.text === undefined) === (f.texture === undefined)) throw new ToolRefused(`${tool}: give exactly one of text and texture. ${NOTHING}`);
    if (f.texture !== undefined && f.font !== undefined) throw new ToolRefused(`${tool}: font goes with text. ${NOTHING}`);
    const e = entryOf(s, tool);
    if (f.texture !== undefined) textureOf(e, tool, f.texture);
    const mark = given({
      what: f.texture !== undefined ? { texture: f.texture } : given({ text: f.text!, font: f.font === undefined ? undefined : await fontOf(s, tool, f.font) }),
      at: f.at as unknown as Vec3, normal: f.normal as Vec3 | undefined, up: f.up as Vec3 | undefined, heightFt: f.height_ft, color: f.color as never, mirror: planeOf(tool, f.mirror), overBends: f.over_bends,
    }) as MarkSpec;
    if (!f.dry_run) return s.edit('add mark', [addMark(mark)]);
    // A picture's size and pixels are read from its file, as for the edit.
    const asked = f.texture === undefined ? mark : { ...mark, sources: Object.fromEntries(await s.surfaceSourcesNow()) };
    const doc = s.requireDoc(tool);
    const spot = markSpot(doc.design, doc.companion as never, asked);
    const lines = [spot.why === null ? `It fits${spot.over ? `, over ${spot.over} other marks` : ''}. ${NOTHING}` : `It does not fit: ${WHY[spot.why]}${spot.faces.length ? ` (${facesLine(spot.faces)})` : ''}. ${NOTHING}`];
    lines.push(`Its corners, from the bottom left round: ${spot.corners.map(point).join(', ')}.`);
    if (spot.stretch > 1.001) lines.push(`Over the bends it is stretched ${num(spot.stretch)} times at most.`);
    if (spot.why !== null) {
      lines.push(spot.fitsFt === null ? 'No height fits at that place.' : `Up to height_ft ${num(Math.floor(spot.fitsFt * 1000) / 1000)} it would fit there.`);
      const room = flatAreas(doc.design, doc.companion as never, asked);
      lines.push(room.length ? `At this height it fits on: ${facesLine(room)}. list_faces gives their places.` : 'At this height it fits nowhere on a side that faces this way.');
    }
    if (mark.mirror) lines.push('The mirrored side was not judged.');
    return { text: lines.join('\n') };
  },
};

const SET_MARK = {
  part: { type: 'integer', required: true, description: 'the mark (list_sheets_and_marks)' },
  text: { type: 'string', description: '' },
  font: { type: 'string', description: FONT.description as string },
  color: { type: 'array', description: '[r, g, b]', schema: RGB },
  height_ft: MARK.height_ft,
} as const;
const SET_MARK_FIELDS = { ...SET_MARK, height_ft: { type: 'number', description: MARK.height_ft.description } } as const;

const setMarkTool: ToolDef = {
  name: 'set_lettering',
  description: "Changes a mark's words, font, color or height where it is now, and its twin with it. Longer words need room as in add_lettering.",
  inputSchema: objectSchema(SET_MARK_FIELDS),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'set_lettering';
    const f = readInput(tool, SET_MARK_FIELDS, input);
    const patch = some({ text: f.text, font: f.font === undefined ? undefined : await fontOf(s, tool, f.font), color: f.color as never, heightFt: f.height_ft });
    if (!patch) throw new ToolRefused(`${tool}: give text, font, color or height_ft. ${NOTHING}`);
    return s.edit('set mark', [setMark(f.part, patch)]);
  },
};

const DECAL = {
  texture: { type: 'string', required: true, description: 'one that does not repeat' },
  faces: { type: 'array', description: 'over these, fitted', schema: FACES },
  at: { type: 'array', description: 'or its middle, with normal and size_ft', schema: POINT },
  normal: { type: 'array', description: 'the way it faces', schema: POINT },
  up: MARK.up,
  size_ft: { type: 'array', description: '[width, height]', schema: { type: 'array', items: { type: 'number' }, minItems: 2, maxItems: 2 } },
} as const;

const decalTool: ToolDef = {
  name: 'place_decal',
  description: 'Lays a picture over faces, or at a point, as a Decal part: a label on a console, a stain on a panel. Unlike add_lettering it does not look whether the place is flat, and set_lettering does not change it.',
  inputSchema: objectSchema(DECAL),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'place_decal';
    const f = readInput(tool, DECAL, input);
    if ((f.faces === undefined) === (f.at === undefined)) throw new ToolRefused(`${tool}: give faces, or at with normal and size_ft. ${NOTHING}`);
    if (f.at !== undefined && (f.normal === undefined || f.size_ft === undefined)) throw new ToolRefused(`${tool}: at needs normal and size_ft. ${NOTHING}`);
    if (f.faces !== undefined && (f.normal ?? f.up ?? f.size_ft) !== undefined) throw new ToolRefused(`${tool}: normal, up and size_ft go with at. ${NOTHING}`);
    textureOf(entryOf(s, tool), tool, f.texture);
    const where = f.faces ? { faces: facesOf(s, tool, f.faces) } : given({ at: f.at, normal: f.normal, up: f.up, sizeFt: f.size_ft });
    return s.edit('place decal', [placeDecal(f.texture, where as never)]);
  },
};

const COPY = {
  parts: { type: 'array', required: true, items: { type: 'integer', minimum: 0 }, description: 'the parts to copy from' },
  outline: { type: 'array', required: true, description: 'three or more points [x, y, z] on them, in order', items: POINT },
} as const;

const copyTool: ToolDef = {
  name: 'copy_to_decal',
  description: 'Copies what parts show inside an outline onto a Decal part over them, to move or to paint apart. The parts are not changed.',
  inputSchema: objectSchema(COPY),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('copy_to_decal', COPY, input);
    return s.edit('copy to decal', [copyToDecal(f.parts as number[], f.outline as unknown as Vec3[])]);
  },
};

const LENS = {
  parts: { type: 'array', required: true, items: { type: 'integer', minimum: 0 }, description: 'each only the lit piece' },
  kind: { type: 'string', required: true, description: '', schema: { enum: ['light', 'nav', 'beacon', 'strobe'] } },
  color: { type: 'array', required: true, description: '[r, g, b]', schema: RGB },
  axis: { type: 'array', description: 'what a beacon turns about; up by default', schema: POINT },
  match_others: { type: 'boolean', description: 'the others of the kind take the color too' },
} as const;

const lensTool: ToolDef = {
  name: 'make_ship_light',
  description:
    "Turns parts into lamps that glow with the ship's light switch. The game shows all light lenses of a ship in one color, all beacons in one and all strobes in one; only nav lenses keep their own. " +
    'A lamp that is always lit is a look (apply_look).',
  more: 'A Hull part that becomes a lens is no hull any more: it holds no volume and stops nobody. Red to port and green to starboard is what nav lenses are for. When other lenses of the kind have another color the answer says so: ask the user, then send it again with match_others.',
  inputSchema: objectSchema(LENS),
  async handler(s, input): Promise<ToolResult> {
    const f = readInput('make_ship_light', LENS, input);
    return s.edit('make lens', [makeLens(f.parts as number[], f.kind as 'light', f.color as never, some({ axis: f.axis as Vec3 | undefined, matchOthers: f.match_others }))]);
  },
};

// ------------------------------------------------------------------ panel lines

const LOOK = {
  ink_ft: { type: 'number', description: "its width; by the ship's length" },
  opacity: { type: 'number', description: '0 to 1; 0.25 by default' },
  color: { type: 'array', description: '[r, g, b]; black by default', schema: RGB },
} as const;
const LINES = {
  points: { type: 'array', description: 'lines, each of points on the hull', items: { type: 'array', items: POINT } },
  edges: { type: 'array', description: 'or along edges, each [a, b]', items: { type: 'array', items: POINT, minItems: 2, maxItems: 2 } },
  ...LOOK,
  mirror: { type: 'object', description: 'on the other side too', schema: PLANE },
  dry_run: { type: 'boolean', description: 'only tell how they would run, or why not' },
} as const;

const linesTool: ToolDef = {
  name: 'add_panel_lines',
  description:
    'Draws panel lines: thin strips just off the hull that run over its bends and from part to part, meet cleanly and follow the hull later. All share one tiny picture and one slot. ' +
    'Give lines that meet in one call, with the same point where they meet.',
  more:
    'Between two points a line takes the straight way over the skin; add points to lead it round something. The ends lie on the hull; where the surface ends before the next point it is refused with the place. Lines that would lie almost on one another are refused by number. New lines with the look of the ones they touch become part of them; with another look they stay apart, and a crossing is darker. ' +
    'edges that meet two by two run on as one line. ink_ft by default is a thousandth of the hull\'s length, from 0.03 to 0.5. edit_panel_lines moves points; the hull itself is never cut.',
  inputSchema: objectSchema(LINES),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'add_panel_lines';
    const f = readInput(tool, LINES, input);
    if ((f.points === undefined) === (f.edges === undefined)) throw new ToolRefused(`${tool}: give points or edges. ${NOTHING}`);
    const lines = (f.points ? { points: f.points } : { edges: f.edges }) as never;
    const look = { inkFt: f.ink_ft, opacity: f.opacity, color: f.color as never, mirror: planeOf(tool, f.mirror) };
    if (!f.dry_run) return s.edit('add panel lines', [addPanelLines(lines, some(look))]);
    const doc = s.requireDoc(tool);
    const p = previewPanelLines(doc.design, doc.companion as never, lines, some(look));
    if (p.problem !== null) return { text: `They can't be drawn: ${p.problem}` };
    const long = (r: readonly Vec3[]): number => r.reduce((n, q, i) => (i ? n + Math.hypot(...q.map((x, k) => x - r[i - 1]![k]!)) : 0), 0);
    return { text: `${p.runs.length} lines can be drawn. ${NOTHING}\n${p.runs.slice(0, 40).map((r, i) => `- ${i}: ${num(long(r))} ft over ${r.length - 1} ${r.length === 2 ? 'stretch' : 'stretches'}, ${point(r[0]!)} to ${point(r.at(-1)!)}`).join('\n')}` };
  },
};

const EDIT_LINES = {
  part: { type: 'integer', required: true, description: 'the panel lines; list_sheets_and_marks numbers their points and lines' },
  move: { type: 'array', description: '', items: { type: 'object', properties: { point: { type: 'integer' }, to: POINT }, required: ['point', 'to'], additionalProperties: false } },
  remove: { type: 'array', items: { type: 'integer' }, description: 'lines, by number' },
  ink_ft: { type: 'number', description: "the line's width" },
  opacity: { type: 'number', description: '0 to 1' },
  color: { type: 'array', description: '[r, g, b]', schema: RGB },
  rebuild: { type: 'boolean', description: 'strips cut by hand are lost; ask the user' },
} as const;

const editLinesTool: ToolDef = {
  name: 'edit_panel_lines',
  description: 'Moves points of panel lines, removes lines or changes their look, building them anew on the hull as it is, both sides. Numbers can change: read list_sheets_and_marks again after it.',
  inputSchema: objectSchema(EDIT_LINES),
  async handler(s, input): Promise<ToolResult> {
    const tool = 'edit_panel_lines';
    const f = readInput(tool, EDIT_LINES, input);
    const patch = some({ inkFt: f.ink_ft, opacity: f.opacity, color: f.color as never, move: f.move as never, remove: f.remove as number[] | undefined, rebuild: f.rebuild });
    if (!patch) throw new ToolRefused(`${tool}: give move, remove, ink_ft, opacity, color or rebuild. ${NOTHING}`);
    return s.edit('edit panel lines', [editPanelLines(f.part, patch)]);
  },
};

/** The tools for sheets, marks and panel lines. */
export const sheetTools: readonly ToolDef[] = Object.freeze([
  infoTool, trimTool, markStripsTool, mapTool, snapTool, twinTool, screenTool, styleTool, colorsTool, renderTool, markTool, setMarkTool, decalTool, copyTool, lensTool, linesTool, editLinesTool,
]);
