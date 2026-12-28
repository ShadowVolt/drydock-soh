// SPDX-License-Identifier: MIT
// The edit tools made from the core's edit registry, and apply_edits.
import { describe, expect, it } from 'vitest';
import { scriptName } from '../src/names';
import { addRoom, applyEdit, box, commandOf, commandWithCompanion, isHidden, sectionLoft, setPartFlags, commandOfCompanionEdit, EDIT_DOCS, EDIT_OPS, EDIT_SIGNATURES, setPartName, PART_TYPES, facesOf, staleNormalCorners, EXTRUDE_FIN_NOTE, DOOR_SIDES_NOTE, DOOR_MOTION_WITH_KEPT_STATES, doorRecordOf } from '@drydock-soh/core/api';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { CLIP_TOOL_OPS, editTools, LOFT_TOOL_OPS, PATH_TOOL_OPS, ROOM_TOOL_OPS, THING_TOOL_OPS, TURRET_TOOL_OPS, WRAPPER_OPS } from '../src/tools/edits';
import { newParts } from '../src/tool';
import { toolName } from '../src/names';
import { thinTools } from '../src/tools/thin';
import { contentsTools } from '../src/tools/contents';
import { GEAR_EDIT_TEXTS, gearTools } from '../src/tools/gear';
import { thingTools } from '../src/tools/things';
import { copyPartsTools } from '../src/tools/copy-parts';
import { pipelineTools } from '../src/tools/pipeline';
import { drawTools } from '../src/tools/draw';
import { paintTools } from '../src/tools/paint';
import { SHEET_TOOL_OPS, sheetTools } from '../src/tools/sheets';
import { surfaceTools } from '../src/tools/surface';
import { uvTools } from '../src/tools/uvs';
import { referenceTools } from '../src/tools/references';
import { symmetryTools } from '../src/tools/symmetry';
import { systemsTools } from '../src/tools/systems';
import { linkTools } from '../src/tools/links';
import { measurePictureTools } from '../src/tools/measure-picture';
import { propTools } from '../src/tools/props';
import { partNameTools } from '../src/tools/part-names';
import { previewTools } from '../src/tools/preview';
import { hideElementTools } from '../src/tools/hide-elements';
import { fileTools } from '../src/tools/file';
import { inspectTools } from '../src/tools/inspect';
import { handTools } from '../src/tools/hands';
import { interiorTools } from '../src/tools/interior';
import { seeTools } from '../src/tools/see';
import { scriptTools } from '../src/tools/script';
import { guideTools } from '../src/tools/guide';
import { jointTools } from '../src/tools/joints';
import { roomTools } from '../src/tools/rooms';
import { sampleTools } from '../src/tools/sample';
import { useTools } from '../src/tools/uses';
import { turretTools } from '../src/tools/turrets';
import { tools } from '../src/index';
import { withoutExtensions, type JsonSchema, type ToolDef } from '../src/tool';

const find = (list: readonly ToolDef[], name: string): ToolDef => {
  const t = list.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => find(tools, name).handler(s, input);
/** The name an edit's tool is listed under. */
const snake = (op: string): string => toolName(op.replace(/[A-Z]/g, (c) => `_${c.toLowerCase()}`));
/** The edits with a tool of their own here: all but those a path-taking tool or a room tool stands in for, and the wrapper the session adds. */
const TOOL_OPS = EDIT_OPS.filter((op) => !PATH_TOOL_OPS.includes(op) && !CLIP_TOOL_OPS.includes(op) && !WRAPPER_OPS.includes(op) && !ROOM_TOOL_OPS.includes(op) && !THING_TOOL_OPS.includes(op) && !TURRET_TOOL_OPS.includes(op) && !LOFT_TOOL_OPS.includes(op) && !SHEET_TOOL_OPS.includes(op));

async function fresh(): Promise<Session> {
  const s = new Session(rootedFiles('.'));
  await call(s, 'new_design', {});
  return s;
}
async function refusal(p: Promise<unknown>): Promise<string> {
  try {
    await p;
  } catch (e) {
    return (e as Error).message;
  }
  throw new Error('expected a refusal, got none');
}
const hold = { spec: { box: [[0, 0, 0], [12, 10, 8]] }, opts: { name: 'Hold' } };
/** A room as the older edit makes one, a step named "add room": the generated add_room gave way to the room tool of that name. */
const addRoomStep = (s: Session, room: { spec: unknown; opts?: unknown }) => call(s, 'apply_edits', { label: 'add room', edits: [{ op: 'addRoom', args: room.opts ? [room.spec, room.opts] : [room.spec] }] });
const roomAndRename = [
  { op: 'addRoom', args: [hold.spec, { name: 'A' }] },
  { op: 'setDesignProperties', args: [{ name: 'Tender' }] },
];

describe('the edit tools', () => {
  it('are one tool per edit in the registry, and apply_edits', () => {
    expect(editTools.length).toBe(TOOL_OPS.length + 1);
    expect(editTools.map((t) => t.name).sort()).toEqual([...TOOL_OPS.map(snake), 'apply_edits'].sort());
    // The edits that take bytes JSON can't carry have a tool that reads a file instead, under the same name.
    expect([...PATH_TOOL_OPS]).toEqual(['importMesh', 'placeKit', 'placeProps', 'updateProps', 'addTexture', 'applyTexture', 'replaceTextureImage', 'packPalette', 'atlasTextures', 'addLayer', 'setLayerImage', 'setVolumes', 'setModule', 'setPartModule', 'saveRoom', 'placeRoom']);
    // The Systems edits' own tools (Systems S1): set_volumes takes the volumes by name, swap_module a module by name.
    expect(systemsTools.map((t) => t.name)).toEqual(expect.arrayContaining(['set_volumes', 'swap_module']));
    for (const op of PATH_TOOL_OPS.filter((o) => o !== 'placeProps' && o !== 'updateProps' && o !== 'setVolumes' && o !== 'setModule' && o !== 'setPartModule')) expect([...pipelineTools, ...surfaceTools, ...paintTools, ...uvTools, ...propTools].map((t) => t.name)).toContain(snake(op));
    // placeProps' and updateProps' libraries are designs JSON can't carry too; their tools are place_prop and
    // reload_library (prop library plan, Task 7), not generated.
    expect(editTools.map((t) => t.name)).not.toContain('place_props');
    expect(editTools.map((t) => t.name)).not.toContain('update_props');
    // setPartModule gets no generated tool: swap_module takes a part's module by name too (Systems S2 Task 3), so
    // there is one way to do it; apply_edits still names it.
    expect(editTools.map((t) => t.name)).not.toContain('set_part_module');
    // The edits of sheets, marks and panel lines have forms of their own, under the edit's name but for these.
    const named: Readonly<Record<string, string>> = { setDesignColors: 'design_colors', setTrimBands: 'mark_strips', refitStrip: 'mark_strips', mapToBest: 'map_to_strip' };
    for (const op of SHEET_TOOL_OPS) expect([...sheetTools, ...paintTools].map((t) => t.name)).toContain(named[op] ?? snake(op));
    // pasteParts takes a clip, a whole design: copy_parts makes one from the design's own parts.
    expect([...CLIP_TOOL_OPS]).toEqual(['pasteParts']);
    expect(copyPartsTools.map((t) => t.name)).toEqual(['copy_parts_to_point']);
    // withLinked is added by the session round edits on a linked copy (api.handEdits); apply_edits still takes it.
    expect([...WRAPPER_OPS]).toEqual(['withLinked', 'clearSlots']);
    expect(new Set(tools.map((t) => t.name)).size).toBe(tools.length);
    expect(tools.length).toBe(fileTools.length + inspectTools.length + sampleTools.length + interiorTools.length + seeTools.length + editTools.length + copyPartsTools.length + pipelineTools.length + surfaceTools.length + paintTools.length + sheetTools.length + drawTools.length + uvTools.length + referenceTools.length + symmetryTools.length + systemsTools.length + linkTools.length + propTools.length + partNameTools.length + hideElementTools.length + scriptTools.length + guideTools.length + roomTools.length + jointTools.length + useTools.length + gearTools.length + contentsTools.length + thingTools.length + turretTools.length + previewTools.length + handTools.length + measurePictureTools.length + thinTools.length + 1); // tool_help
  });

  // Final review I4: a field that only bytes can fill can't be sent over MCP (JSON). Only add_part still needs one,
  // and its description names the edits that work with JSON instead.
  it('need bytes JSON cannot carry in no required field, but add_raw_part, which says what to use instead', () => {
    type S = Record<string, unknown>;
    const bytesOnly = (x: S): boolean => {
      if (Array.isArray(x.anyOf)) return (x.anyOf as S[]).every(bytesOnly);
      if (x.type === undefined && typeof x.description === 'string' && /JSON can't carry them/.test(x.description)) return true;
      if (x.type === 'array' && x.items) return bytesOnly(x.items as S);
      if (x.type === 'object' && x.properties) {
        const props = x.properties as Record<string, S>;
        return ((x.required ?? []) as string[]).some((k) => props[k] !== undefined && bytesOnly(props[k]!));
      }
      return false;
    };
    // The walk sees bytes through the core's schemas, so every argument made of faces or a part must have one.
    for (const op of TOOL_OPS) {
      for (const p of EDIT_SIGNATURES[op]) if (p.kind === 'faces' || p.kind === 'part') expect(EDIT_DOCS[op].params[p.name], `${op}.${p.name}`).toBeDefined();
    }
    const needBytes = tools.filter((t) => bytesOnly(t.inputSchema as unknown as S)).map((t) => t.name);
    expect(needBytes).toEqual(['add_raw_part']);
    expect(find(tools, 'add_raw_part').description).toMatch(/with only JSON, use add_part_of_type or duplicate_part/);
  });

  it('find_hinge_line gives a slanted direction finely enough to be given back', async () => {
    const s = await fresh();
    await call(s, 'add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'mesh', args: [[[0, 0, 0], [3, 1, 0], [0, 0, 2]], [[0, 1, 2]]] }] } } });
    const { text } = await call(s, 'find_hinge_line', { part: 1, points: [[0, 0, 0], [3, 1, 0]] });
    const axis = text.match(/axis \[(.*?)\]/)![1]!.split(', ').map(Number);
    const off = Math.hypot(axis[0]! * 1 - axis[1]! * 3, axis[2]!) / Math.hypot(3, 1);
    expect(off).toBeLessThan(1e-5);
  });

  it('add a door and landing gear from JSON alone, their faces as shapes', async () => {
    const s = await fresh();
    const plain = (v: unknown) => JSON.parse(JSON.stringify(v));
    const door = await call(s, 'add_vanishing_door', plain({ faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [0.5, 4, 7]] }] }, opts: { group: 'Hold' } }));
    const gear = await call(s, 'add_vanishing_gear', plain({ faces: { shapes: [{ shape: 'cylinder', args: [[2, 2, -3], 0.3, 3] }] } }));
    const d = s.requireDoc('t').design;
    expect(d.parts.find((p) => p.id === door.changed![0])!.type).toBe(PART_TYPES.Door);
    expect(d.parts.find((p) => p.id === gear.changed![0])!.type).toBe(PART_TYPES.LandingGear);
    expect(await refusal(call(s, 'add_vanishing_door', plain({ faces: box([0, 0, 0], [1, 1, 1]) })))).toMatch(/give the faces as shapes/);
  });

  it("list each edit's params, required or optional as the registry says", () => {
    for (const op of TOOL_OPS) {
      const t = find(editTools, snake(op));
      const params = EDIT_SIGNATURES[op];
      // add_section_loft also takes preview, which makes nothing and so is no argument of the edit.
      expect(Object.keys(t.inputSchema.properties ?? {})).toEqual([...params.map((p) => p.name), ...(op === 'addSectionLoft' ? ['preview'] : [])]);
      expect([...(t.inputSchema.required ?? [])]).toEqual(params.filter((p) => !p.optional).map((p) => p.name));
      expect(t.inputSchema.additionalProperties).toBe(false);
    }
  });

  // Task 5 review I1: a structured argument's schema comes from the core's EDIT_DOCS, never the bare kind.
  it("give each structured argument the core's schema, and each edit its summary", () => {
    for (const op of TOOL_OPS) {
      const t = find(editTools, snake(op));
      expect(t.description.startsWith(GEAR_EDIT_TEXTS[op]?.description ?? EDIT_DOCS[op].summary), op).toBe(true);
      for (const p of EDIT_SIGNATURES[op]) {
        const s = t.inputSchema.properties![p.name]!;
        expect(s.description, `${op}.${p.name}`).not.toMatch(/the edit says/);
        const doc = EDIT_DOCS[op].params[p.name];
        if (['object', 'any', 'part'].includes(p.kind)) {
          expect(doc, `${op}.${p.name}`).toBeDefined();
          const { description: a, ...rest } = s;
          const { description: b, ...want } = withoutExtensions(doc as JsonSchema);
          // A choice of edits is told in the names they are listed under.
          const listed = JSON.parse(JSON.stringify(want), (k, v: unknown) => (k === 'enum' && Array.isArray(v) && v.every((n) => (EDIT_OPS as readonly unknown[]).includes(n)) ? v.map((n) => scriptName(n as string)) : v)) as object;
          expect(rest, `${op}.${p.name}`).toEqual(listed);
          expect(a).toBe(`${p.name}: ${String(b)}`);
        }
      }
    }
    const spec = find(editTools, 'add_section_loft').inputSchema.properties!.spec!;
    expect(JSON.stringify(spec)).toContain('"sections"');
  });

  it("no tool schema carries an x- key, though the core marks the hull tools' units with one", () => {
    // Oracle: EDIT_DOCS gives bevelEdges' width an x-unit (core edit-docs.test.ts); every tool's input schema, edits,
    // pipeline and every other list, is walked to the leaves and has no key starting x-.
    expect((EDIT_DOCS.bevelEdges.params.opts as { properties: Record<string, Record<string, unknown>> }).properties.width!['x-unit']).toBe('ft');
    const found: string[] = [];
    const walk = (v: unknown, at: string): void => {
      if (Array.isArray(v)) v.forEach((x, i) => walk(x, `${at}[${i}]`));
      else if (v !== null && typeof v === 'object') {
        for (const [k, x] of Object.entries(v)) {
          if (k.startsWith('x-')) found.push(`${at}.${k}`);
          walk(x, `${at}.${k}`);
        }
      }
    };
    for (const t of tools) walk(t.inputSchema, t.name);
    expect(found).toEqual([]);
    expect(tools.length).toBeGreaterThan(editTools.length + pipelineTools.length);
    // withoutExtensions copies: the core's schema keeps its unit.
    const opts = EDIT_DOCS.bevelEdges.params.opts as JsonSchema;
    expect(withoutExtensions(opts).properties!.width).not.toHaveProperty('x-unit');
    expect((opts.properties!.width as Record<string, unknown>)['x-unit']).toBe('ft');
    // A position carries its unit too (bevel's box corners), and Claude's copy of it none.
    const within = ((EDIT_DOCS.bevelEdges.params.edges as { anyOf: JsonSchema[] }).anyOf[1]!).properties!.within as JsonSchema;
    expect((within.items as Record<string, unknown>)['x-unit']).toBe('ft');
    expect(withoutExtensions(within).items).not.toHaveProperty('x-unit');
  });

  it("add_section_loft is a tool whose schema is the core's", async () => {
    const t = find(editTools, 'add_section_loft');
    expect(t.inputSchema.required).toEqual(['spec']);
    for (const name of ['spec', 'opts']) {
      const { description, ...rest } = t.inputSchema.properties![name]!;
      const { description: core, ...want } = withoutExtensions(EDIT_DOCS.addSectionLoft.params[name] as JsonSchema);
      expect(rest, name).toEqual(want);
      expect(description).toBe(`${name}: ${String(core)}`);
    }
    // From JSON alone: a Hull part, its faces the loft's, as one undo step; and the same loft from a script.
    const spec = { axis: 'x', sections: [{ profile: { roundedRect: { width: 4, height: 3, radius: 0.5 } }, at: 0 }, { profile: [[1, 0], [0, 1], [-1, 0], [0, -1]], at: 6 }], match: 'arc-length' };
    const s = await fresh();
    const r = await call(s, 'add_section_loft', JSON.parse(JSON.stringify({ spec })));
    const doc = s.requireDoc('t');
    const part = doc.design.parts.find((p) => p.id === r.changed![0])!;
    expect(part.type).toBe(PART_TYPES.Hull);
    // The builder's geometry, painted flat by default (GAP-004); matches addPartOfType('Hull', ...).
    const geom = (faces: readonly { readonly attr: Uint8Array }[] | undefined) => faces!.map(({ attr: _, ...rest }) => rest);
    expect(geom(part.faces)).toEqual(geom(sectionLoft(spec as never)));
    expect(doc.undoLabel).toBe('add section loft');
    const s2 = await fresh();
    await call(s2, 'run_script', { code: `api.addPartOfType('Hull', { faces: api.sectionLoft(${JSON.stringify(spec)}) });`, description: 'loft' });
    expect(s2.requireDoc('t').design.parts.at(-1)!.faces).toEqual(part.faces);
  });

  it('array_part is a generated tool: copies a part round an axis from JSON as new parts in one undo step, and in the same part when asked', async () => {
    const t = find(editTools, 'array_part');
    expect(t.inputSchema.required).toEqual(['id', 'spec']);
    const s = await fresh();
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[3, -0.5, 0], [4, 0.5, 1]] }] } } })));
    const id = made.changed![0]!;
    const r = await call(s, 'array_part', JSON.parse(JSON.stringify({ id, spec: { radial: { count: 4, axis: 'z' } } })));
    expect(r.changed!.length).toBe(3);
    const doc = s.requireDoc('t');
    expect(doc.design.parts.length).toBe(4);
    expect(doc.undoLabel).toBe('array part');
    doc.undo();
    expect(doc.design.parts.length).toBe(1);
    await call(s, 'array_part', JSON.parse(JSON.stringify({ id, spec: { line: { count: 3, step: [0, 4, 0] } }, opts: { into: 'same' } })));
    expect(doc.design.parts.length).toBe(1);
    expect(doc.design.parts[0]!.faces!.length).toBe(18);
    expect(await refusal(call(s, 'array_part', { id, spec: { line: { count: 3, step: [0, 0.5, 0] } }, opts: { into: 'same' } }))).toMatch(/copies \d+ and \d+ meet/);
  });

  it('inset is a generated tool: insets a box top from JSON in one undo step, by region or face by face', async () => {
    const t = find(editTools, 'inset');
    expect(t.inputSchema.required).toEqual(['id', 'region', 'opts']);
    const s = await fresh();
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [4, 4, 4]] }] } } })));
    const id = made.changed![0]!;
    const r = await call(s, 'inset', JSON.parse(JSON.stringify({ id, region: { box: [[0, 0, 4], [4, 4, 4]] }, opts: { width: 1 } })));
    expect(r.changed).toEqual([id]);
    const doc = s.requireDoc('t');
    expect(doc.design.parts[0]!.faces!.length).toBe(10);
    expect(doc.undoLabel).toBe('inset');
    doc.undo();
    expect(doc.design.parts[0]!.faces!.length).toBe(6);
    await call(s, 'inset', JSON.parse(JSON.stringify({ id, region: { faces: [0, 1, 2, 3, 4, 5] }, opts: { width: 0.5, mode: 'each' } })));
    expect(doc.design.parts[0]!.faces!.length).toBe(30);
    expect(await refusal(call(s, 'inset', { id, region: { faces: [0] }, opts: { width: 2 } }))).toMatch(/inset is wider than the region allows/);
  });

  it('bridge_openings is a generated tool: joins two boxes from JSON in one undo step, the second part deleted', async () => {
    const t = find(editTools, 'bridge_openings');
    expect(t.inputSchema.required).toEqual(['id', 'endA', 'endB']);
    const s = await fresh();
    const one = (await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [2, 2, 2]] }] } } })))).changed![0]!;
    const two = (await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[4, 0, 0], [6, 2, 2]] }] } } })))).changed![0]!;
    const ends = { endA: { region: { box: [[2, 0, 0], [2, 2, 2]] } }, endB: { part: two, region: { box: [[4, 0, 0], [4, 2, 2]] } } };
    const r = await call(s, 'bridge_openings', JSON.parse(JSON.stringify({ id: one, ...ends, opts: { curve: 'smooth', segments: 2 } })));
    expect((r.warnings ?? []).join(' ')).toContain(`part ${one} holds the result and part ${two} is deleted`);
    const doc = s.requireDoc('t');
    expect(doc.design.parts.map((p) => p.id)).toEqual([one]);
    // The two boxes less their facing faces, and two rows of four tube faces.
    expect(doc.design.parts[0]!.faces!.length).toBe(10 + 8);
    expect(doc.undoLabel).toBe('bridge');
    doc.undo();
    expect(doc.design.parts.length).toBe(2);
    expect(await refusal(call(s, 'bridge_openings', { id: one, endA: { part: two, region: { faces: [0] } }, endB: { region: { faces: [1] } } }))).toMatch(/endA is on part \d+, the part that keeps the result/);
  });

  it('deform_part is a generated tool: bends a fin from JSON in one undo step, noting the coarse edges', async () => {
    const t = find(editTools, 'deform_part');
    expect(t.inputSchema.required).toEqual(['id', 'deform', 'range']);
    const s = await fresh();
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[0, -0.1, 0], [2, 0.1, 8]] }] } } })));
    const id = made.changed![0]!;
    const r = await call(s, 'deform_part', JSON.parse(JSON.stringify({ id, deform: { bend: { angleDeg: 60, toward: [1, 0, 0] } }, range: { axis: 'z', from: 0, to: 8 } })));
    expect(r.changed).toEqual([id]);
    expect((r.warnings ?? []).join(' ')).toContain(`edges of part ${id} run across 60° of the bend without a point`);
    const doc = s.requireDoc('t');
    expect(doc.undoLabel).toBe('deform part');
    const top = doc.design.parts[0]!.faces!.flatMap((f) => f.tris.flat()).map((v) => v.pos[2]);
    expect(Math.max(...top)).toBeLessThan(8);
    doc.undo();
    expect(Math.max(...doc.design.parts[0]!.faces!.flatMap((f) => f.tris.flat()).map((v) => v.pos[2]))).toBe(8);
    expect(await refusal(call(s, 'deform_part', { id, deform: { bend: { angleDeg: 200, toward: [1, 0, 0] } }, range: { axis: 'z', from: 0, to: 8 } }))).toMatch(/the bend turns the part inside out/);
  });

  it('decimate_parts is a generated tool: halves a divided box from JSON in one undo step, with the notes', async () => {
    const t = find(editTools, 'decimate_parts');
    expect(t.inputSchema.required).toEqual(['ids', 'opts']);
    const s = await fresh();
    // A 4 ft box as a loft with a section every foot: its sides' middle points lie on flat faces and can go at no cost.
    const loft = { axis: 'z', sections: [0, 1, 2, 3, 4].map((at) => ({ profile: [[0, 0], [4, 0], [4, 4], [0, 4]], at })) };
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'sectionLoft', args: [loft] }] } } })));
    const id = made.changed![0]!;
    const doc = s.requireDoc('t');
    const before = doc.design.parts[0]!.faces!.reduce((n, f) => n + f.tris.length, 0);
    const r = await call(s, 'decimate_parts', JSON.parse(JSON.stringify({ ids: [id], opts: { target: { ratio: 0.5 } } })));
    expect(r.changed).toEqual([id]);
    const after = doc.design.parts[0]!.faces!.reduce((n, f) => n + f.tris.length, 0);
    expect(after).toBeLessThanOrEqual(Math.floor(before / 2));
    // One part's figures come once, in the one note (final review, finding 15).
    expect((r.warnings ?? []).join(' ')).toContain(`decimated part ${id} to ${after} triangles (50% of ${before}), kept within 1 cm: ${before} triangles became ${after}, the surface moved at most 0 cm`);
    expect(doc.undoLabel).toBe('decimate parts');
    doc.undo();
    expect(doc.design.parts[0]!.faces!.reduce((n, f) => n + f.tris.length, 0)).toBe(before);
    expect(await refusal(call(s, 'decimate_parts', { ids: [id], opts: { target: { triangles: 5000 } } }))).toMatch(/already, fewer than the 5,000 asked for/);
  });

  it('the generated tool runs it, uv included', async () => {
    const t = find(editTools, 'move_elements');
    expect(t.inputSchema.required).toEqual(['id', 'elements', 'matrix']);
    expect(JSON.stringify(t.inputSchema)).toContain('"uv"');
    const s = await fresh();
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [3, 2, 1]] }] } } })));
    const h = made.changed![0]!;
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    const p00 = [0, 0, 1];
    const translation = (v: number[]) => [1, 0, 0, v[0], 0, 1, 0, v[1], 0, 0, 1, v[2], 0, 0, 0, 1];
    const r = await run('move_elements', { id: h, elements: { points: [p00] }, matrix: translation([0, 0, 1]) });
    expect(r.warnings).toEqual(expect.arrayContaining([expect.stringMatching(/^moved 1 point of part \d+$/)]));
    expect(r.changed).toEqual([h]);
    expect(s.requireDoc('t').undoLabel).toBe('move elements');
    const inner = [0, 0, 2];
    await expect(run('move_elements', { id: h, elements: { points: [inner] }, matrix: translation([0.2, 0, 0]), opts: { uv: 'correct' } })).resolves.toBeTruthy();
    expect(await refusal(run('move_elements', { id: h, elements: { points: [inner] }, matrix: translation([0.2, 0, 0]), opts: { uv: 'slide' } }))).toMatch(/uv must be 'keep' or 'correct', got "slide"/);
  });

  it('merge_points and merge_by_distance are generated tools: a merge is one undo step with its notes, and no merge adds none', async () => {
    expect(find(editTools, 'merge_points').inputSchema.required).toEqual(['id', 'elements', 'opts']);
    expect(find(editTools, 'merge_by_distance').inputSchema.required).toEqual(['id', 'opts']);
    const s = await fresh();
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [3, 2, 1]] }] } } })));
    const h = made.changed![0]!;
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    const r = await run('merge_points', { id: h, elements: { points: [[0, 0, 1], [3, 0, 1]] }, opts: { at: 'first' } });
    expect(r.warnings).toEqual(expect.arrayContaining(['merged 2 points into 1', 'removed 2 triangles']));
    expect(s.requireDoc('t').undoLabel).toBe('merge points');
    expect(await refusal(run('merge_points', { id: h, elements: { edges: [{ a: [0, 0, 0], b: [3, 0, 0] }] }, opts: { at: 'last' } }))).toMatch(/give them as \{ points \}/);
    const none = await run('merge_by_distance', { id: h, opts: { distanceFt: 0.01 } });
    expect(none.warnings).toEqual(expect.arrayContaining(['no points were closer than 3.048 mm (0.01 ft)']));
    expect(s.requireDoc('t').undoLabel).toBe('merge points');
  });

  it('delete_elements is a generated tool: the faces using a point go in one undo step with its note, and emptying the part is refused', async () => {
    const t = find(editTools, 'delete_elements');
    expect(t.inputSchema.required).toEqual(['id', 'elements']);
    expect(t.description).toContain('Deletes points, edges or faces of a Hull or Mesh part');
    const s = await fresh();
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [3, 2, 1]] }] } } })));
    const h = made.changed![0]!;
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    const doc = s.requireDoc('t');
    const r = await run('delete_elements', { id: h, elements: { points: [[0, 0, 0]] } });
    expect(r.warnings).toEqual(expect.arrayContaining(['deleted 3 faces']));
    expect(doc.undoLabel).toBe('delete elements');
    expect(doc.design.parts[0]!.faces!.length).toBe(3);
    expect(await refusal(run('delete_elements', { id: h, elements: { faces: [0, 1, 2] } }))).toMatch(/would delete every face of part \d+; delete the part instead \(deletePart\)/);
    doc.undo();
    expect(doc.design.parts[0]!.faces!.length).toBe(6);
  });

  it('extrude_edges is a generated tool: one undo step, answered in one line, faces refused in core\'s words', async () => {
    expect(find(editTools, 'extrude_edges').inputSchema.required).toEqual(['id', 'elements', 'opts']);
    const s = await fresh();
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    await run('add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [2, 2, 2]] }] } } });
    const doc = s.requireDoc('t');
    const grown = await run('extrude_edges', { id: 1, elements: { points: [[0, 0, 0], [2, 0, 0]] }, opts: { offset: [0, -1, 0] } });
    expect(doc.undoLabel).toBe('extrude edges');
    expect(doc.design.parts[0]!.faces!.length).toBe(7);
    const ownLines = (text: string): string[] => text.split('\n').filter((l) => !l.startsWith('Check: ') && !/^[-+] /.test(l));
    expect(ownLines(grown.text)).toEqual(['extrude edges: 1 part changed.']);
    // A box edge is on two faces, so it grows a fin, and the fin note reaches Claude with the edit's notes.
    expect(grown.warnings).toEqual(expect.arrayContaining(['extruded 1 edge of part 1 into 1 face', EXTRUDE_FIN_NOTE]));
    expect(staleNormalCorners(doc.design.parts[0]!.faces!)).toBe(0);
    expect(await refusal(run('extrude_edges', { id: 1, elements: { faces: [0] }, opts: { offset: [0, -1, 0] } }))).toMatch(/Push-pull/);
    expect(doc.design.parts[0]!.faces!.length).toBe(7);
  });

  it('join_parts and separate_parts are generated tools: one undo step each, answered in one line, a linked copy refused in core\'s words', async () => {
    expect(find(editTools, 'join_parts').inputSchema.required).toEqual(['into', 'ids']);
    expect(find(editTools, 'separate_parts').inputSchema.required).toEqual(['id', 'how']);
    const s = await fresh();
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    for (const x of [0, 10, 20]) await run('add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[x, 0, 0], [x + 2, 2, 2]] }] } } });
    const doc = s.requireDoc('t');
    const joined = await run('join_parts', { into: 1, ids: [1, 2] });
    expect(doc.undoLabel).toBe('join parts');
    expect(doc.design.parts.map((p) => p.id)).toEqual([1, 3]);
    // The edit's own answer is one line; the rest is the check's, as every edit tool gives it.
    const ownLines = (text: string): string[] => text.split('\n').filter((l) => !l.startsWith('Check: ') && !/^[-+] /.test(l));
    expect(ownLines(joined.text)).toEqual(['join parts: 1 part removed, 1 part changed. Gone: part 2. Changed: part 1.']);
    const split = await run('separate_parts', { id: 1, how: { loose: true } });
    expect(doc.undoLabel).toBe('separate parts');
    expect(doc.design.parts.map((p) => p.id).sort()).toEqual([1, 2, 3]);
    expect(ownLines(split.text)).toEqual(['separate parts: 1 part added, 1 part changed. New: part 2. Changed: part 1.']);
    await run('duplicate_linked', { id: 3, matrix: [1, 0, 0, 0, 0, 1, 0, 10, 0, 0, 1, 0, 0, 0, 0, 1] });
    expect(await refusal(run('join_parts', { into: 1, ids: [1, 4] }))).toMatch(/part 4 is a linked copy; Unlink it before joining/);
    expect(await refusal(run('separate_parts', { id: 3, how: { loose: true } }))).toMatch(/part 3 is a linked copy; Unlink it before separating/);
  });

  it("revert_prop_overrides and duplicate_placed_props are generated tools: a painted placed part set back in one undo step, a placed prop duplicated; a part outside a placed prop refused in core's words", async () => {
    expect(find(editTools, 'revert_prop_overrides').inputSchema.required).toEqual(['target']);
    expect(find(editTools, 'duplicate_placed_props').inputSchema.required).toEqual(['placed', 'matrix']);
    // A library of one prop (a box), built in code, placed linked into the session's design beside its part 1.
    const libDoc = new api.DesignDocument(api.applyEdit(api.newDesign('spacecraft', 'Props'), api.addPartOfType('Mesh', { faces: box([0, 0, 0], [1, 1, 1]) })).design as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib', next: 1, props: {} } } as never });
    libDoc.apply(commandOfCompanionEdit(api.makeProp('Seat', [1])) as never);
    const s = await fresh();
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    await run('add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[20, 0, 0], [22, 2, 2]] }] } } });
    const doc = s.requireDoc('t');
    doc.apply(commandOf(api.placeProps({ design: libDoc.design, companion: libDoc.companion, path: 'Props.SoH' }, [{ prop: 'prop-1', matrix: api.translation([5, 0, 0]), roomGroup: null }])) as never);
    await run('set_face_attributes', { id: 2, faces: 'all', patch: { opacity: 0.5 } });
    expect([...api.propOverrides(doc.design, doc.companion)]).toEqual([[2, { shape: false, paint: true }]]);
    await run('revert_prop_overrides', { target: { part: 2 } });
    expect(doc.undoLabel).toBe('revert prop overrides');
    expect(api.propOverrides(doc.design, doc.companion).size).toBe(0);
    expect(await refusal(run('revert_prop_overrides', { target: { part: 1 } }))).toMatch(/part 1 isn't in a linked placed prop/);
    await run('duplicate_placed_props', { placed: ['placed-1'], matrix: [1, 0, 0, 0, 0, 1, 0, 10, 0, 0, 1, 0, 0, 0, 0, 1] });
    expect(Object.keys(api.placedPropsOf(doc.companion).placed)).toEqual(['placed-1', 'placed-2']);
  });

  it('shell_part is a generated tool: gives an open-top box a wall from JSON in one undo step, with the note', async () => {
    const t = find(editTools, 'shell_part');
    expect(t.inputSchema.required).toEqual(['id', 'opts']);
    const s = await fresh();
    // A 4 ft box lofted along z with no caps: four sides, open at top and bottom.
    const loft = { axis: 'z', caps: 'none', sections: [0, 4].map((at) => ({ profile: [[0, 0], [4, 0], [4, 4], [0, 4]], at })) };
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'sectionLoft', args: [loft] }] } } })));
    const id = made.changed![0]!;
    const doc = s.requireDoc('t');
    const before = doc.design.parts[0]!.faces!.length;
    const r = await call(s, 'shell_part', JSON.parse(JSON.stringify({ id, opts: { thickness: 0.25 } })));
    expect(r.changed).toEqual([id]);
    expect((r.warnings ?? []).join(' ')).toContain(`part ${id} is now a shell 7.6 cm thick, grown in behind its faces; 2 rims close its open edges`);
    expect(doc.undoLabel).toBe('shell part');
    doc.undo();
    expect(doc.design.parts[0]!.faces!.length).toBe(before);
    expect(await refusal(call(s, 'shell_part', { id, opts: { thickness: 3 } }))).toMatch(/the faces beside the crease at .* are too narrow for the shell; try a thinner shell: .* builds/);
  });

  it('edit_with_symmetry is a generated tool whose edits schema lists the ops, and runs a list of edits from JSON as one undo step', async () => {
    const t = find(editTools, 'edit_with_symmetry');
    expect(t.inputSchema.required).toEqual(['links', 'edits']);
    const edits = t.inputSchema.properties!.edits as { items: { properties: { op: { enum: string[] } } } };
    expect([...edits.items.properties.op.enum].sort()).toEqual(EDIT_OPS.filter((op) => op !== 'withSymmetry').map(scriptName).sort());
    const s = await fresh();
    const made = await call(s, 'add_part_of_type', JSON.parse(JSON.stringify({ type: 'Hull', geom: { faces: { shapes: [{ shape: 'box', args: [[-1, -2, -2], [3, 2, 2]] }] } } })));
    const id = made.changed![0]!;
    const r = await call(s, 'edit_with_symmetry', JSON.parse(JSON.stringify({ links: [{ part: id }], edits: [{ op: 'setFaceAttributes', args: [id, 'all', { texIndex: 2 }] }] })));
    expect((r.warnings ?? []).join(" ")).toContain("the -x half rebuilt from the +x half");
    const doc = s.requireDoc('t');
    expect(doc.undoLabel).toBe('with symmetry');
    const xs = doc.design.parts.find((p) => p.id === id)!.faces!.flatMap((f) => f.tris.flatMap((tr) => tr.map((v) => v.pos[0])));
    expect([Math.min(...xs), Math.max(...xs)]).toEqual([-3, 3]);
    doc.undo();
    expect(doc.undoLabel).toBe('add part of type');
    expect(await refusal(call(s, 'edit_with_symmetry', { links: [{ part: id }], edits: [{ op: 'withSymmetry', args: [[{ part: id }], []] }] }))).toMatch(/symmetry edits don't nest/);
  });

  it('hide_or_lock_parts is a generated tool: hides parts in one undo step, answers in one line, and gives the design api.setPartFlags gives', async () => {
    const t = find(editTools, 'hide_or_lock_parts');
    expect(t.inputSchema.required).toEqual(['ids', 'flags']);
    expect(t.description).toMatch(/game's own designer flags/);
    const s = await fresh();
    await addRoomStep(s, hold);
    const doc = s.requireDoc('t');
    const before = doc.design;
    const ids = before.parts.slice(0, 2).map((p) => p.id);
    const r = await call(s, 'hide_or_lock_parts', { ids, flags: { hidden: true } });
    expect(r.text.split('\n')).toHaveLength(1);
    expect(r.changed).toEqual(ids);
    expect(doc.design).toEqual(applyEdit(before, setPartFlags(ids, { hidden: true })).design);
    expect(ids.every((id) => isHidden(doc.design.parts.find((p) => p.id === id)!))).toBe(true);
    expect(doc.undoLabel).toBe('set part flags');
    doc.undo();
    expect(doc.design).toBe(before);
    expect(await refusal(call(s, 'hide_or_lock_parts', { ids: [ids[0]], flags: { omit: true } }))).toMatch(/hidden and locked/);
  });

  it("add_door_to_raw_rooms makes the 38 in door by default, and refuses only one too small to be a door", async () => {
    const s = await fresh();
    await addRoomStep(s, { spec: { box: [[0, 0, 0], [20, 16, 12]] }, opts: { name: 'Bridge' } });
    await addRoomStep(s, { spec: { box: [[21.5, 0, 0], [41.5, 16, 12]] }, opts: { name: 'Hold' } });
    const doc = s.requireDoc('t');
    const [roomA, roomB] = doc.design.parts.filter((p) => p.type === PART_TYPES.Room).map((p) => p.id);
    const before = doc.design;
    expect(await refusal(call(s, 'add_door_to_raw_rooms', { roomA, roomB, at: { center: [20.75, 8, 4], width: 0.2 } }))).toMatch(/too small to make/);
    expect(doc.design).toBe(before);
    const r = await call(s, 'add_door_to_raw_rooms', { roomA, roomB, at: { center: [20.75, 8, 4] } });
    expect(r.text).toMatch(/^add door between:/);
    const door = doc.design.parts.find((p) => p.type === PART_TYPES.Door)!;
    const ys = facesOf(doc.design, door.id, 0).flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[1])));
    expect(Math.max(...ys) - Math.min(...ys)).toBeCloseTo(38 / 12, 9);
  });

  it('add_door_to_raw_rooms doors now carry every state', async () => {
    const s = await fresh();
    await addRoomStep(s, { spec: { box: [[0, 0, 0], [20, 16, 12]] }, opts: { name: 'Bridge' } });
    await addRoomStep(s, { spec: { box: [[21.5, 0, 0], [41.5, 16, 12]] }, opts: { name: 'Hold' } });
    const doc = s.requireDoc('t');
    const [roomA, roomB] = doc.design.parts.filter((p) => p.type === PART_TYPES.Room).map((p) => p.id);
    await call(s, 'add_door_to_raw_rooms', { roomA, roomB, at: { center: [20.75, 8, 4] } });
    const door = doc.design.parts.find((p) => p.type === PART_TYPES.Door)!;
    for (let state = 0; state <= 10; state++) expect(facesOf(doc.design, door.id, state).length, `state ${state}`).toBeGreaterThan(0);
    expect(doorRecordOf(doc.companion, door.id)).not.toBeNull();
  });

  it("make_door is a generated tool: one undo step, one-line answer with the notes, a linked leaf refused in core's words", async () => {
    const t = find(editTools, 'make_door');
    expect(t.inputSchema.required).toEqual(['ids']);
    expect(Object.keys((t.inputSchema.properties!.opts as JsonSchema).properties!)).toEqual(['motion', 'preset', 'access', 'sides', 'helpers', 'states']);
    expect(EDIT_DOCS.makeDoor.summary).toBe('Makes Mesh or Hull leaf parts into a door with all 11 motion states, its doorway void, walk path and switches, or rebuilds one door\'s motion; one undo step.');
    const s = await fresh();
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    // A 38 by 80 in leaf standing alone: no walls, so its sides can't be found.
    await run('add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [0.2, 38 / 12, 80 / 12]] }] } } });
    await run('add_part_of_type', { type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [[10, 0, 0], [10.2, 38 / 12, 80 / 12]] }] } } });
    const doc = s.requireDoc('t');
    const made = await run('make_door', { ids: [1] });
    expect(doc.undoLabel).toBe('make door');
    const door = doc.design.parts.find((p) => p.type === PART_TYPES.Door)!;
    for (let state = 0; state <= 10; state++) expect(facesOf(doc.design, door.id, state).length, `state ${state}`).toBeGreaterThan(0);
    expect(made.warnings ?? []).toContain(DOOR_SIDES_NOTE);
    expect(made.text).toMatch(/^make door:/);
    doc.undo();
    expect(doc.design.parts.some((p) => p.type === PART_TYPES.Door)).toBe(false);
    // A rebuild through the tool reads the door's record: the companion reaches the command.
    await run('make_door', { ids: [1] });
    const id = doc.design.parts.find((p) => p.type === PART_TYPES.Door)!.id;
    await run('make_door', { ids: [id], opts: { motion: { kind: 'slide', direction: 'left', distanceFt: 1 } } });
    expect(doorRecordOf(doc.companion, id)!.motion).toEqual({ kind: 'slide', direction: 'left', distanceFt: 1 });
    // A linked leaf is refused in core's words, by the door builder itself, and nothing changes.
    await run('duplicate_linked', { id: 2, matrix: [1, 0, 0, 0, 0, 1, 0, 10, 0, 0, 1, 0, 0, 0, 0, 1] });
    const before = doc.design;
    expect(await refusal(run('make_door', { ids: [2] }))).toMatch(/part 2 is a linked copy; Unlink it before making a door of it/);
    expect(doc.design).toBe(before);
  });

  it('make_door on a door made elsewhere: states false keeps them with no motion recorded, no options keeps them still, states true builds them; a motion with states false is refused', async () => {
    const s = await fresh();
    const run = (name: string, input: unknown) => call(s, name, JSON.parse(JSON.stringify(input)));
    // A door made as the game's Add Door makes one: its Closed state the leaf, its Open state empty, no record.
    await run('add_vanishing_door', { faces: { shapes: [{ shape: 'box', args: [[0, 0, 0], [0.2, 38 / 12, 80 / 12]] }] } });
    const doc = s.requireDoc('t');
    const id = doc.design.parts.find((p) => p.type === PART_TYPES.Door)!.id;
    const open = (): number => facesOf(doc.design, id, 10).length;
    expect(open()).toBe(0);
    await run('make_door', { ids: [id], opts: { states: false, preset: 'hatch' } });
    expect(open()).toBe(0);
    expect(doorRecordOf(doc.companion, id)!.motion).toBeNull();
    await run('make_door', { ids: [id], opts: { access: 1 } });
    expect(open()).toBe(0);
    expect(await refusal(run('make_door', { ids: [id], opts: { states: false, motion: { kind: 'slide', direction: 'right', distanceFt: 1 } } }))).toContain(DOOR_MOTION_WITH_KEPT_STATES);
    await run('make_door', { ids: [id], opts: { states: true } });
    for (let state = 1; state <= 10; state++) expect(facesOf(doc.design, id, state).length, `state ${state}`).toBeGreaterThan(0);
    expect(doorRecordOf(doc.companion, id)!.motion).not.toBeNull();
  });

  it('a room added on a new design reports the new part ids, a delta and the history step', async () => {
    const s = await fresh();
    const r = await addRoomStep(s, hold);
    expect(r.changed?.length).toBeGreaterThan(0);
    expect(r.delta).toBeDefined();
    expect(r.text).toMatch(/^add room:/);
    expect(s.requireDoc('t').undoLabel).toBe('add room');
    expect(s.requireDoc('t').design.parts.length).toBeGreaterThan(0);
  });

  // Re-review 2, section 3: a footprint's work grows with the square of its corners, reachable here without a script.
  it('apply_edits refuses the footprint of a room of more than 512 points, changing nothing', async () => {
    const s = await fresh();
    const before = s.requireDoc('t').design;
    const footprint = Array.from({ length: 513 }, (_, i) => [40 * Math.cos((2 * Math.PI * i) / 513), 40 * Math.sin((2 * Math.PI * i) / 513)]);
    const spec = { footprint, floor: 0, ceiling: 8 };
    expect(await refusal(call(s, 'apply_edits', { edits: [{ op: 'addRoom', args: [spec] }], label: 'round room' }))).toMatch(/a footprint may have at most 512 points, got 513/);
    expect(s.requireDoc('t').design).toBe(before);
  });

  it('refuses a missing required field and an unknown one, naming the tool', async () => {
    const s = await fresh();
    expect(await refusal(call(s, 'add_section_loft', {}))).toMatch(/^add_section_loft: spec is needed/);
    expect(await refusal(call(s, 'add_section_loft', { spec: {}, bogus: 1 }))).toMatch(/^add_section_loft: there is no field "bogus"/);
    expect(s.requireDoc('t').undoLabel).toBeNull();
  });

  it('a refused single edit changes nothing', async () => {
    const s = await fresh();
    const before = s.requireDoc('t').design;
    expect(await refusal(call(s, 'delete_part', { id: 999 }))).toMatch(/^delete_part: /);
    expect(s.requireDoc('t').design).toBe(before);
    expect(s.requireDoc('t').undoLabel).toBeNull();
  });
});

describe('apply_edits', () => {
  it('runs several edits as one undo step', async () => {
    const s = await fresh();
    const r = await call(s, 'apply_edits', { label: 'two things', edits: roomAndRename });
    expect(r.text).toMatch(/^two things:/);
    const doc = s.requireDoc('t');
    expect(doc.undoLabel).toBe('two things');
    expect(doc.design.name).toBe('Tender');
    doc.undo();
    expect(doc.undoLabel).toBeNull();
  });

  // Review Focus 2: a call that fails half-way leaves the design and history as they were, and names the edit.
  it('refused at edit 3 of 5: the design and history are unchanged, and the error starts "edit 3 ("', async () => {
    const s = await fresh();
    await addRoomStep(s, hold);
    const doc = s.requireDoc('t');
    const design = doc.design;
    const undoLabel = doc.undoLabel;
    const problems = s.lastProblems;
    const msg = await refusal(
      call(s, 'apply_edits', {
        edits: [
          { op: 'setDesignProperties', args: [{ name: 'One' }] },
          { op: 'addRoom', args: [{ box: [[20, 0, 0], [30, 10, 8]] }, { name: 'B' }] },
          { op: 'deletePart', args: [9999] },
          { op: 'setDesignProperties', args: [{ name: 'Four' }] },
          { op: 'setDesignProperties', args: [{ name: 'Five' }] },
        ],
      }),
    );
    expect(msg.startsWith('edit 3 (')).toBe(true);
    expect(doc.design).toBe(design);
    expect(doc.undoLabel).toBe(undoLabel);
    expect(s.lastProblems).toBe(problems);
    const h = await call(s, 'history');
    expect(h.text).toContain(`Undo would take back "${undoLabel}"`);
    expect(h.text).toContain('Nothing to redo');
  });

  it('a malformed edit before any runs is refused the same way', async () => {
    const s = await fresh();
    const doc = s.requireDoc('t');
    const design = doc.design;
    const msg = await refusal(call(s, 'apply_edits', { edits: [{ op: 'setDesignProperties', args: [{ name: 'X' }] }, { op: 'noSuchEdit', args: [] }] }));
    expect(msg).toMatch(/^edit 2 \(noSuchEdit\)/);
    expect(doc.design).toBe(design);
    expect(doc.undoLabel).toBeNull();
  });

  it('an empty list adds no undo step', async () => {
    const s = await fresh();
    const r = await call(s, 'apply_edits', { edits: [] });
    expect(r.text).toMatch(/nothing changed/);
    expect(s.requireDoc('t').undoLabel).toBeNull();
  });

  // Carried from the Task 4 review (M5): one step mixing a parts edit with a design-level one is a design-level change;
  // the core gives its part ids, and the session reports them.
  it("a room plus a rename still reports the room's parts as changed", async () => {
    const s = await fresh();
    const r = await call(s, 'apply_edits', { edits: roomAndRename });
    const ids = s.requireDoc('t').design.parts.map((p) => p.id).sort((a, b) => a - b);
    expect(ids.length).toBeGreaterThan(0);
    expect([...(r.changed ?? [])].sort((a, b) => a - b)).toEqual(ids);
    expect(r.text).not.toMatch(/no parts changed/);
  });

  it('undo and redo of a room plus a rename report the parts too', async () => {
    const s = await fresh();
    await call(s, 'apply_edits', { edits: roomAndRename });
    const ids = s.requireDoc('t').design.parts.map((p) => p.id).sort((a, b) => a - b);
    const u = await call(s, 'undo');
    expect(u.text).toMatch(/parts? removed/);
    const r = await call(s, 'redo');
    expect([...(r.changed ?? [])].sort((a, b) => a - b)).toEqual(ids);
  });

  it('a room plus a rename after an earlier room reports the new parts only, also on undo and redo', async () => {
    const s = await fresh();
    await addRoomStep(s, hold);
    const doc = s.requireDoc('t');
    const first = doc.design.parts.map((p) => p.id);
    const r = await call(s, 'apply_edits', {
      edits: [{ op: 'addRoom', args: [{ box: [[20, 0, 0], [32, 10, 8]] }, { name: 'B' }] }, { op: 'setDesignProperties', args: [{ name: 'Tender' }] }],
    });
    const made = doc.design.parts.map((p) => p.id).filter((id) => !first.includes(id)).sort((a, b) => a - b);
    expect(made.length).toBeGreaterThan(0);
    expect([...(r.changed ?? [])].sort((a, b) => a - b)).toEqual(made);
    expect(r.text).toContain(`the design changed, ${made.length} parts added.`);
    const u = await call(s, 'undo');
    expect(u.changed).toEqual([]);
    expect(u.text).toContain(`the design changed, ${made.length} parts removed.`);
    const re = await call(s, 'redo');
    expect([...(re.changed ?? [])].sort((a, b) => a - b)).toEqual(made);
  });

  it('a rename alone still says the design changed, with no parts', async () => {
    const s = await fresh();
    const r = await call(s, 'set_design_properties', { patch: { name: 'Solo' } });
    expect(r.changed).toEqual([]);
    expect(r.text).toMatch(/the design changed\./);
  });
});

describe('the ids of new parts', () => {
  it('are told in runs, and counted past five of them', () => {
    expect(newParts([])).toBe('');
    expect(newParts([7])).toBe('New: part 7.');
    expect(newParts([16, 14, 15, 21, 30, 31])).toBe('New: parts 14 to 16, 21, 30 and 31.');
    expect(newParts([1, 3, 5, 7, 9, 11, 12])).toBe('New: parts 1, 3, 5, 7, 9 and 2 more, which list_parts has.');
  });
});

describe('companion changes in the session', () => {
  it('undo and redo of a companion edit say what changed in the companion, with no parts', async () => {
    const s = await fresh();
    const doc = s.doc!;
    doc.apply(commandOf(addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })));
    const vid = doc.design.parts.find((p) => p.type === PART_TYPES.RoomVoid)!.id;
    doc.apply(commandOfCompanionEdit(setPartName(vid, 'Deck')));
    const undone = await call(s, 'undo');
    expect(undone.text.split('\n')[0]).toBe('Undid "Rename Part": the part names changed.');
    expect(undone.changed).toEqual([]);
    expect(undone.warnings).toBeUndefined();
    expect(doc.companion.names).toEqual({});
    const redone = await call(s, 'redo');
    expect(redone.text).toMatch(/^Redid "Rename Part": the part names changed\.\nCheck: 0 new problems, 0 resolved/);
    const both = await s.recheck('Dropped', { kind: 'companion', keys: ['names', 'stationSets', 'probes'] });
    expect(both.text.split('\n')[0]).toBe('Dropped: the part names changed, the station sets changed, the saved routes changed.');
  });

  it('a host step that changed only the companion under a parts event is not reported as nothing changed', async () => {
    const s = await fresh();
    const doc = s.doc!;
    doc.apply(commandOf(addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })));
    const vid = doc.design.parts.find((p) => p.type === PART_TYPES.RoomVoid)!.id;
    const named = commandOfCompanionEdit(setPartName(vid, 'Deck'));
    const before = doc.design;
    doc.apply(named);
    const change = { kind: 'parts', added: [], removed: [], changed: [], companion: ['names'] };
    const r = await (s as unknown as { applied(l: string, b: unknown, c: unknown): Promise<{ text: string }> }).applied('Quiet name', before, change);
    expect(r.text).not.toMatch(/nothing changed/);
    expect(r.text.split('\n')[0]).toBe('Quiet name: no parts changed, the part names changed.');
  });

  it('a step that changes parts and the companion mentions both', async () => {
    const s = await fresh();
    const doc = s.doc!;
    doc.apply(commandOf(addRoom({ box: [[0, 0, 0], [12, 10, 8]] }, { name: 'Hold' })));
    const vid = doc.design.parts.find((p) => p.type === PART_TYPES.RoomVoid)!.id;
    doc.apply(commandWithCompanion(commandOf(addRoom({ box: [[20, 0, 0], [32, 10, 8]] }, { name: 'Aft' })), setPartName(vid, 'Deck')));
    const undone = await call(s, 'undo');
    expect(undone.text.split('\n')[0]).toMatch(/, the part names changed\. Gone: parts? \d+/);
  });
});

describe('parametric primitives, convert_to_loft, add_loft_by_corners, and edit_loft tools', () => {
  it('exposes add_loft_by_corners, edit_loft, set_primitive, and convert_to_loft as standalone tools', () => {
    expect([...LOFT_TOOL_OPS]).toEqual([]);
    const names = editTools.map((t) => t.name);
    expect(names).toEqual(expect.arrayContaining(['add_loft_by_corners', 'edit_loft', 'set_primitive', 'convert_to_loft']));
  });

  it('includes concise EDIT_MORE usage tips for the new tools and add_shape', () => {
    for (const name of ['set_primitive', 'convert_to_loft', 'add_loft_by_corners', 'edit_loft', 'add_shape']) {
      expect(find(editTools, name).more, name).toMatch(/api\./);
    }
    expect(find(editTools, 'add_shape').more).toMatch(/primitive/);
    expect(find(editTools, 'set_primitive').more).toMatch(/radiusFt/);
    expect(find(editTools, 'convert_to_loft').more).toMatch(/local frame/);
    expect(find(editTools, 'add_loft_by_corners').more).toMatch(/holes/);
    expect(find(editTools, 'edit_loft').more).toMatch(/1-to-1/);
  });

  it('round-trips primitive cylinder -> set_primitive -> convert_to_loft -> edit_loft with Follow and twin-bore Custom holes', async () => {
    const s = await fresh();
    const added = await call(s, 'add_shape', {
      shape: {
        primitive: { kind: 'cylinder', radiusFt: 3, heightFt: 8, axis: 'z' },
      },
    });
    const id = added.changed![0]!;
    const before = await call(s, 'get_part', { id });
    expect(before.text).toMatch(/Primitive: cylinder \(parametric\)/);
    expect(before.text).toMatch(/radius 3 ft/);

    await call(s, 'set_primitive', {
      part: id,
      primitive: { kind: 'cylinder', radiusFt: 4, heightFt: 8, axis: 'z' },
    });
    const resized = await call(s, 'get_part', { id });
    expect(resized.text).toMatch(/radius 4 ft/);

    await call(s, 'convert_to_loft', { part: id, opts: { axis: 'z', sections: 3 } });
    const converted = await call(s, 'get_part', { id });
    expect(converted.text).toMatch(/Loft form: axis z, 3 sections/);

    const form = api.drawingOf(s.requireDoc('t').companion, id)!.drawing;
    expect(form.kind).toBe('form');
    if (form.kind !== 'form') return;

    await call(s, 'edit_loft', {
      part: id,
      shape: {
        axis: form.axis,
        frame: form.frame,
        corners: form.corners,
        half: form.half,
        sections: form.sections,
        smooth: form.smooth,
        ends: 'none',
        holes: [{ id: 'hole-1', mode: 'follow', thickness: 0.5 }],
      },
    });
    const hollow = await call(s, 'get_part', { id });
    expect(hollow.text).toMatch(/Holes \(1\):/);
    expect(hollow.text).toMatch(/hole-1: follow, thickness 0\.5 ft/);

    const twinSections = form.sections.map((sec) => ({
      id: sec.id,
      at: sec.at,
      places: [
        [1.2, -0.5, sec.at],
        [2.2, -0.5, sec.at],
        [2.2, 0.5, sec.at],
        [1.2, 0.5, sec.at],
      ],
      radii: [0, 0, 0, 0],
    }));
    await call(s, 'edit_loft', {
      part: id,
      shape: {
        axis: form.axis,
        frame: form.frame,
        corners: form.corners,
        half: form.half,
        sections: form.sections,
        smooth: form.smooth,
        ends: 'none',
        holes: [
          { id: 'hole-1', mode: 'custom', thickness: 0.5, corners: ['h1', 'h2', 'h3', 'h4'], half: true, sections: twinSections },
        ],
      },
    });
    const twin = await call(s, 'get_part', { id });
    expect(twin.text).toMatch(/hole-1: custom, thickness 0\.5 ft, half, 3 sections, 4 corners/);

    const checked = await call(s, 'check', { details: true });
    expect(checked.text).not.toMatch(/hull-open|hull-inside-out|hull-self-intersect/i);
  });
});
