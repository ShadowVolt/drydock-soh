// SPDX-License-Identifier: MIT
// The UV tools of Surface B: uv_islands reads the islands of picked faces, so Claude can name islands between calls
// (pin_u_vs and the edits' { islands } targets take their ids); render_u_v draws the picked faces' UVs as the 2D editor
// shows them; atlas_textures reports the atlas's plan before it atlases (registered as pack_palette is). The UV edits
// themselves (unwrap, mark_seams, seams_from_angle, clear_pending_seams, pin_u_vs, pack_islands, transform_u_v,
// stitch_u_vs, weld_u_vs, flip_u_vs, align_u_vs, snap_u_vs_to_texel, project_u_v, strip_u_v, set_detail,
// set_own_texels) are generated from the core's registry (tools/edits.ts).
import { atlasTextures, EDIT_DOCS, planAtlas, pngSize, renderUV, surfaceOf, uvIslands, uvLayoutImage, type UvSelection } from '@drydock-soh/core/api';
import type { Session } from '../session';
import { objectSchema, readInput, ToolRefused, type JsonSchema, type ToolDef, type ToolResult } from '../tool';
import { wholeSelections } from './faces';

const UV_FACES_SCHEMA: JsonSchema = EDIT_DOCS.unwrap.params.faces as JsonSchema;
const round = (x: number, k = 4): number => Number(x.toFixed(k));

const ISLANDS_FIELDS = {
  faces: { type: 'array', required: true, description: 'the faces: UV selections, e.g. [{ part: 12, faces: [0, 3] }]', schema: UV_FACES_SCHEMA },
  layer: { type: 'string', description: "'base' (the faces' UVs, the default) or 'effect' (their effect UVs)" },
  offset: { type: 'integer', description: 'how many islands to skip; an answer lists 20' },
  face_numbers: { type: 'boolean', description: "each island's stored faces too" },
} as const;
/** How many islands one answer lists, and at most this many runs of face numbers for each. */
const ISLANDS = 20, FACE_RUNS = 40;
/** [0, 1, 2, 5] as "0 to 2, 5"; past FACE_RUNS runs, how many more faces. */
function faceRuns(faces: readonly number[]): string {
  const runs: [number, number][] = [];
  for (const f of faces) {
    const last = runs.at(-1);
    if (last && f === last[1] + 1) last[1] = f;
    else runs.push([f, f]);
  }
  const more = runs.slice(FACE_RUNS).reduce((n, [a, b]) => n + b - a + 1, 0);
  return `${runs.slice(0, FACE_RUNS).map(([a, b]) => (a === b ? `${a}` : `${a} to ${b}`)).join(', ')}${more ? ` and ${more} more (its id names it whole)` : ''}`;
}

const uvIslandsTool: ToolDef = {
  name: 'uv_islands',
  description:
    "The UV islands of picked faces: faces joined where their two sides' UVs agree, cut at seams marked by hand. First the lowest, middle and highest texture pixels per foot and the stretch (0 is none) of all, " +
    "then 20 islands, those that stand out most from the rest first: id (part/state/lowest face/layer, stable while the faces don't change, for pin_u_vs), px per foot, stretch, faces, UV bounds [u0, v0, u1, v1], pinned. Changes nothing.",
  inputSchema: objectSchema(ISLANDS_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const f = readInput('uv_islands', ISLANDS_FIELDS, input);
    if (f.layer !== undefined && f.layer !== 'base' && f.layer !== 'effect') throw new ToolRefused("uv_islands: layer is 'base' or 'effect'");
    const doc = s.requireDoc('uv_islands');
    const islands = uvIslands(doc.design, doc.companion as never, wholeSelections(doc.design, f.faces as UvSelection[]), (f.layer ?? 'base') as 'base' | 'effect');
    const offset = f.offset ?? 0;
    if (offset < 0 || (offset > 0 && offset >= islands.length)) throw new ToolRefused(`uv_islands: offset is from 0 to ${Math.max(islands.length - 1, 0)} here`);
    if (!islands.length) return { text: '0 islands.' };
    const px = islands.flatMap((i) => (i.pxPerFt === null ? [] : [i.pxPerFt])).sort((a, b) => a - b);
    const stretch = islands.map((i) => i.stretch).sort((a, b) => a - b);
    const middle = (l: readonly number[]): number => l[Math.floor(l.length / 2)]!;
    // How far its density is from the middle one, half and double alike, and its stretch.
    const off = (i: (typeof islands)[number]): number => i.stretch + (i.pxPerFt !== null && i.pxPerFt > 0 && middle(px) > 0 ? Math.abs(Math.log(i.pxPerFt / middle(px))) : 0);
    const by = islands.map((i) => ({ i, off: off(i) })).sort((a, b) => b.off - a.off);
    const page = by.slice(offset, offset + ISLANDS);
    const end = offset + page.length;
    const pinned = islands.filter((i) => i.pinned).length;
    const count = (n: number, one: string): string => `${n} ${n === 1 ? one : `${one}s`}`;
    return {
      text: [
        `${count(islands.length, 'island')} of ${count(islands.reduce((n, i) => n + i.faces.length, 0), 'stored face')}. Px per foot: ${px.length ? `lowest ${round(px[0]!, 2)}, middle ${round(middle(px), 2)}, highest ${round(px.at(-1)!, 2)}` : 'none'}. Stretch: middle ${round(middle(stretch), 3)}, highest ${round(stretch.at(-1)!, 3)}.${pinned ? ` ${pinned} pinned.` : ''}`,
        ...(islands.length > ISLANDS ? [`Islands ${offset + 1} to ${end}, the most unlike the rest first${end < islands.length ? `; offset ${end} gives the next` : ''}:`] : []),
        ...page.map(({ i }) => `- ${i.id}: ${i.pxPerFt === null ? 'no px per foot' : `${round(i.pxPerFt, 2)} px per foot`}, stretch ${round(i.stretch, 3)}, ${count(i.faces.length, 'face')}, bounds [${i.bounds.map((x) => round(x, 3)).join(', ')}]${i.pinned ? ', pinned' : ''}${f.face_numbers ? `, stored faces ${faceRuns(i.faces)}` : ''}`),
      ].join('\n'),
    };
  },
};

const RENDER_FIELDS = {
  texture: { type: 'string', description: "instead of faces, a texture by id (like tex-3): its UV layout at its own size, the islands of every face that shows it, clear behind the lines (a piece of a shared sheet: the piece), for painting over in another program" },
  picture: { type: 'boolean', description: "with texture: the texture's picture under the lines" },
  save_png: { type: 'string', description: "a new PNG file to save the picture as, relative to the design's folder (the project folder with no design file); a file that is there is never written over" },
  faces: { type: 'array', description: 'the faces: UV selections, e.g. [{ part: 12, faces: [0, 3] }]', schema: UV_FACES_SCHEMA },
  layer: { type: 'string', description: "'base' (the faces' UVs, the default) or 'effect' (their effect UVs, over the first face's effect frame)" },
  checker: { type: 'boolean', description: 'a checker in place of the texture, to judge stretch' },
  size: { type: 'integer', description: 'px on the longer side, 16 to 2048 (512 by default); the picture keeps the proportions of the texture' },
} as const;

const renderUvTool: ToolDef = {
  name: 'render_u_v',
  description:
    "Draws the picked faces' UVs as the 2D UV editor shows them: their texture (the slot's image, dimmed outside a sheet piece's rect) or a checker, each face's outline, " +
    'the edges where islands end in orange, pinned corners in red. Only the faces picked; UV 0 to 1 fills the image, at the proportions of the texture, v up. Changes nothing in the design. ',
  more: "Give texture instead of faces for that texture's whole UV layout at its own size, clear behind the lines; with save_png the picture is saved as a file too.",
  inputSchema: objectSchema(RENDER_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'render_u_v';
    const f = readInput(tool, RENDER_FIELDS, input);
    if (f.layer !== undefined && f.layer !== 'base' && f.layer !== 'effect') throw new ToolRefused(`${tool}: layer is 'base' or 'effect'`);
    const doc = s.requireDoc(tool);
    if ((f.faces === undefined) === (f.texture === undefined)) throw new ToolRefused(`${tool}: give exactly one of faces and texture`);
    if (f.texture === undefined && f.picture !== undefined) throw new ToolRefused(`${tool}: picture goes with texture; faces are drawn over their texture already`);
    const save = async (png: Uint8Array): Promise<string> => {
      if (f.save_png === undefined) return '';
      if (!/\.png$/i.test(f.save_png)) throw new ToolRefused(`${tool}: save_png is a file name that ends in .png`);
      if (!(await s.files.writeNew(f.save_png, png))) throw new ToolRefused(`${tool}: there is a file at ${f.save_png} already, and it stays as it is. Give another name.`);
      return ` Saved as ${s.files.full?.(f.save_png) ?? f.save_png}.`;
    };
    if (f.texture !== undefined) {
      const other = (['layer', 'checker', 'size'] as const).find((k) => f[k] !== undefined);
      if (other) throw new ToolRefused(`${tool}: ${other} is for faces; a texture's layout is its Base UVs at its own size`);
      const { png, size } = uvLayoutImage(doc.design, doc.companion as never, f.texture, f.picture === undefined ? {} : { picture: f.picture });
      const name = surfaceOf(doc.design as never, doc.companion as never).textures.find((x) => x.id === f.texture)!.name;
      const description = `The UV layout of ${name}, ${size.join(' x ')} px, ${f.picture ? "over the texture's picture" : 'clear behind the lines'}.`;
      return { text: `${description}${await save(png)}`, images: [{ png, description }] };
    }
    const size = f.size ?? 512;
    const { png, slots, background, frame } = renderUV(doc.design, doc.companion as never, wholeSelections(doc.design, f.faces as UvSelection[]), { ...(f.layer ? { layer: f.layer as 'base' | 'effect' } : {}), ...(f.checker === undefined ? {} : { checker: f.checker }), size });
    const several = slots.length > 1 ? ` (the faces show slots ${slots.join(', ')}: those of the others are drawn over a texture not theirs; pick one slot's faces to see theirs)` : '';
    const over = frame !== null ? `the effect frame ${frame}, as the view shows it paused` : background === null ? `a checker${f.checker ? '' : f.layer === 'effect' ? ' (no picked face shows an effect)' : ` (slot ${slots[0]} holds no image to draw)`}${several}` : slots.length > 1 ? `slot ${background}'s image${several}` : 'their texture';
    const description = `The picked faces' ${f.layer === 'effect' ? 'effect ' : ''}UVs over ${over}, ${pngSize(png).join(' x ')} px.`;
    return { text: `${description}${await save(png)}`, images: [{ png, description }] };
  },
};

const ATLAS_FIELDS = {
  faces: { type: 'array', description: 'the faces whose looks go on the sheet: UV selections, e.g. [{ part: 12 }]', schema: UV_FACES_SCHEMA },
  textures: { type: 'array', description: 'or every face of these textures, by id (like tex-3)', schema: { type: 'array', items: { type: 'string' } } as JsonSchema },
  density: { type: 'number', description: "px per foot on the sheet; left out, Auto (one texel a screen pixel at viewing distance, capped by the budget)" },
  depth: { type: 'integer', description: "the sheet's depth, 1, 8 or 32; left out, the richest its textures are stored at" },
  name: { type: 'string', description: "the sheet's name on the texture list ('Atlas' by default)" },
  dry_run: { type: 'boolean', description: 'report the plan and change nothing' },
} as const;

const atlasTexturesTool: ToolDef = {
  name: 'atlas_textures',
  description:
    "Puts several textures' faces on one new sheet: each face's look copied in at one density (Auto by default), islands keeping their shape, a repeating texture's tiling baked flat, " +
    'the slots it empties freed, the sheet a picture of the list whose source is written beside the design on the next save. Overlays and Decal faces are refused. ',
  more: "With dry_run: true it reports the plan (sheet, density, waste, memory and compressed size, slots freed, tiling lost, faces refused) and changes nothing.",
  inputSchema: objectSchema(ATLAS_FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const tool = 'atlas_textures';
    const f = readInput(tool, ATLAS_FIELDS, input);
    const doc = s.requireDoc(tool);
    if ([f.faces, f.textures].filter((x) => x !== undefined).length !== 1) throw new ToolRefused(`${tool}: give exactly one of faces and textures`);
    if (f.depth !== undefined && ![1, 8, 32].includes(f.depth)) throw new ToolRefused(`${tool}: depth is 1, 8 or 32`);
    const target = f.faces !== undefined ? wholeSelections(doc.design, f.faces as UvSelection[]) : { textures: f.textures as string[] };
    const opts = { ...(f.density === undefined ? {} : { density: f.density }), ...(f.depth === undefined ? {} : { depth: f.depth as 1 | 8 | 32 }), ...(f.name === undefined ? {} : { name: f.name }) };
    if (!f.dry_run) return s.edit('atlas textures', [atlasTextures(target, opts)]);
    const p = planAtlas(doc.design, doc.companion as never, target, { ...opts, sources: await s.surfaceSourcesNow() });
    const lines = [
      'Atlas (nothing changed):',
      ...p.notes,
      `Sheet ${p.sheetPx[0]} x ${p.sheetPx[1]} px at ${round(p.pxPerFt, 2)} px per foot, ${round(p.waste * 100, 1)}% empty; ${p.faces} faces of ${p.textures.join(', ') || 'no texture'}.`,
      ...(p.decodedBytes ? [`${p.decodedBytes.toLocaleString('en-US')} bytes decoded; the design about ${p.compressedBytes.toLocaleString('en-US')} bytes compressed after.`] : []),
      ...(p.freedSlots.length ? [`Slots freed: ${p.freedSlots.join(', ')}.`] : []),
      ...p.tilingLost.map((t) => `Tiling baked flat: ${t.texture} at ${round(t.pxPerFt, 2)} px per foot.`),
      ...p.refused.map((r) => `Refused: part ${r.part}: ${r.why}.`),
      p.refused.length ? 'Leave the refused faces out, then call again.' : 'Call again without dry_run to atlas.',
    ];
    return { text: lines.join('\n') };
  },
};

/** The UV tools. */
export const uvTools: readonly ToolDef[] = Object.freeze([uvIslandsTool, renderUvTool, atlasTexturesTool]);
