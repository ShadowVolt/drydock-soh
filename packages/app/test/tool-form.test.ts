// SPDX-License-Identifier: MIT
// The hull tools' options without the DOM (renderer/model/tool-form.ts): each edit's EDIT_DOCS schema read as form
// rows, the rows' values put back together as the edit's arguments, field names read as words, and the values a
// required field starts with.
import { describe, expect, it } from 'vitest';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { argsOf, formOf, labelOf, pathKey, startValue, type FormNode } from '../src/renderer/model/tool-form';
import { HULL_TOOL_LIST } from '../src/shared/hull-tool-list';
import { TEXT } from '../src/shared/text';

type Group = Extract<FormNode, { kind: 'group' }>;

/** Every node of `nodes`, children and forms included. */
function all(nodes: readonly FormNode[]): FormNode[] {
  return nodes.flatMap((n) => [n, ...(n.kind === 'group' ? all(n.children) : n.kind === 'forms' ? all(n.forms.map((f) => f.node)) : [])]);
}

describe('the tool form', () => {
  it('formOf(subdivideParts) gives the ids as a picked row and the options with their kinds', () => {
    const f = formOf('subdivideParts');
    expect(f[0]).toMatchObject({ kind: 'picked', pick: 'parts', path: ['ids'] });
    const opts = f[1] as Extract<FormNode, { kind: 'group' }>;
    expect(opts.children.find((n) => n.path.at(-1) === 'levels')).toMatchObject({ kind: 'number', integer: true, min: 1, max: 4 });
    expect(opts.children.find((n) => n.path.at(-1) === 'mode')).toMatchObject({ kind: 'choice', options: ['smooth', 'flat'] });
    expect(opts.children.find((n) => n.path.at(-1) === 'creaseDeg')).toMatchObject({ unit: 'angle' });
  });

  it('formOf(bevelEdges) gives forms for the edges and a length for the width', () => {
    const f = formOf('bevelEdges');
    expect(f[1]).toMatchObject({ kind: 'forms', path: ['edges'] });
    expect((f[1] as Extract<FormNode, { kind: 'forms' }>).forms.length).toBeGreaterThanOrEqual(2);
    const opts = f.find((n) => n.path[0] === 'opts') as Extract<FormNode, { kind: 'group' }>;
    expect(opts.children.find((n) => n.path.at(-1) === 'width')).toMatchObject({ kind: 'number', unit: 'length' });
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('no label a hull tool shows is a bare abbreviation', () => {
    // A bag the edit must have, at the top, is drawn as its rows with no caption, so its label is never seen. Paint's
    // raw fields (Spec, A, R, G, B, Pad) are parked: face-attribute paint isn't a hull tool's own option.
    const BARE = new Set(['ID', 'IDs', 'Max', 'Min', 'A', 'B', 'U', 'V', 'Half U', 'Half V', 'Opts', 'Tex index']);
    const seen: string[] = [];
    for (const op of ['slicePart', 'cutPart', 'addPlates', 'loopCut', 'pushPull', 'inset', 'subdivideParts', 'bevelEdges', 'filletParts', 'conformToSurface', 'symmetrizePart', 'arrayPart', 'bridge', 'deformPart', 'decimateParts', 'shellPart', 'deleteElements', 'smoothParts'] as const) {
      const top = formOf(op).filter((n) => !(n.kind === 'group' && n.required));
      const inner = formOf(op).flatMap((n) => (n.kind === 'group' && n.required ? n.children : []));
      for (const n of all([...top, ...inner])) {
        if (n.path.includes('paint')) continue;
        const labels = [n.label, ...(n.kind === 'forms' ? n.forms.map((f) => f.label) : [])];
        for (const l of labels) if (BARE.has(l)) seen.push(`${op}.${pathKey(n.path)}: ${l}`);
      }
    }
    expect(seen).toEqual([]);
    expect(all(formOf('shellPart'))[0]!.label).toBe('Part');
    expect(all(formOf('decimateParts'))[0]!.label).toBe('Parts');
  });

  it("a position is a length vector, shown in the panel's units; a direction is a vector with no unit", () => {
    const at = (op: Parameters<typeof formOf>[0], key: string): FormNode | undefined => all(formOf(op)).find((n) => pathKey(n.path) === key);
    // bevel's box corners, deform's and array's through: positions
    expect(at('bevelEdges', 'edges.within.0')).toMatchObject({ kind: 'vector', unit: 'length' });
    expect(at('bevelEdges', 'edges.within.1')).toMatchObject({ kind: 'vector', unit: 'length' });
    expect(at('deformPart', 'range.through')).toMatchObject({ kind: 'vector', unit: 'length' });
    expect(at('arrayPart', 'spec.radial.through')).toMatchObject({ kind: 'vector', unit: 'length' });
    // a direction: pushPull's one direction, bend's toward
    expect(at('pushPull', 'opts.direction')).toMatchObject({ kind: 'forms' });
    const dir = all(formOf('pushPull')).find((n) => n.kind === 'vector' && pathKey(n.path) === 'opts.direction');
    expect(dir).toMatchObject({ unit: null });
    expect(all(formOf('deformPart')).find((n) => n.kind === 'vector' && pathKey(n.path) === 'deform.bend.toward')).toMatchObject({ unit: null });
  });

  it('argsOf drops trailing optionals left unset', () => {
    expect(argsOf('subdivideParts', new Map([['ids', [2]]]))).toEqual([[2]]);
  });

  it('labelOf reads field names as words', () => {
    expect(labelOf('maxAngleDeg')).toBe('Max angle');
    expect(labelOf('uvTileFt')).toBe('UV tile');
  });

  it('every 4d-2 op gives a form with no unknown schema shape', () => {
    for (const op of ['slicePart', 'cutPart', 'addPlates', 'loopCut', 'pushPull', 'inset', 'subdivideParts', 'bevelEdges', 'filletParts', 'conformToSurface', 'symmetrizePart', 'arrayPart', 'bridge', 'deformPart', 'decimateParts', 'shellPart', 'deleteElements', 'smoothParts'] as const)
      expect(() => formOf(op)).not.toThrow();
  });

  it('the known structured schemas are picked rows, and the optional fields sit in a closed More options group', () => {
    const picks = (op: Parameters<typeof formOf>[0]): string[] => all(formOf(op)).flatMap((n) => (n.kind === 'picked' ? [`${pathKey(n.path)}:${n.pick}`] : []));
    expect(picks('loopCut')).toEqual(['id:part', 'edge:edge']);
    expect(picks('pushPull')).toEqual(['id:part', 'region:faces']);
    expect(picks('bridge')).toEqual(['id:part', 'endA:bridgeEnd', 'endB:bridgeEnd']);
    expect(picks('slicePart')).toEqual(['id:part', 'plane:plane']);
    expect(picks('cutPart')).toEqual(['id:part', 'cutter:cutter']);
    expect(picks('addPlates')).toEqual(['host:part', 'plates:plates']);
    expect(picks('deformPart')).toContain('range.axis:axis');
    expect(picks('subdivideParts')).toEqual(['ids:parts', 'opts.creases:edges']);
    expect(picks('conformToSurface')).toEqual(['part:part', 'target:part', 'opts.faces:faces']);
    expect(picks('deleteElements')).toEqual(['id:part', 'elements:faces']);
    // fillet's radius offers Fixed (length) or Largest ('max')
    const filletOpts = formOf('filletParts').find((n) => n.path[0] === 'opts') as Group;
    const radius = filletOpts.children.find((n) => n.path.at(-1) === 'radius') as Extract<FormNode, { kind: 'forms' }>;
    expect(radius.kind).toBe('forms');
    expect(radius.forms.map((f) => [f.label, f.node.kind])).toEqual([
      [TEXT.toolPanel.labels['filletParts.opts.radius#0'], 'number'],
      [TEXT.toolPanel.labels['filletParts.opts.radius#1'], 'choice'],
    ]);
    // bevel's width is required, so it shows; segments and profile wait in More options
    const opts = formOf('bevelEdges').find((n) => n.path[0] === 'opts') as Group;
    const more = opts.children.find((n) => n.kind === 'group') as Group;
    expect(more).toMatchObject({ label: TEXT.toolPanel.moreOptions, required: false });
    expect(more.children.map((n) => n.path.at(-1))).toEqual(['segments', 'profile']);
    // subdivide's options are all optional: the whole bag is More options
    expect(formOf('subdivideParts')[1]).toMatchObject({ kind: 'group', label: TEXT.toolPanel.moreOptions, required: false });
  });

  it("labels come from labelOf, with TEXT's overrides, and tooltips are the schema's words unchanged", () => {
    const opts = formOf('subdivideParts')[1] as Group;
    const levels = opts.children.find((n) => n.path.at(-1) === 'levels')!;
    expect(levels.label).toBe('Levels');
    expect(levels.tip).toMatch(/^levels, each splitting every face again; 1 by default/);
    const max = opts.children.find((n) => n.path.at(-1) === 'maxTriangles')!;
    expect(max.label).toBe('Max triangles');
    const crease = opts.children.find((n) => n.path.at(-1) === 'creaseDeg')!;
    expect(crease.label).toBe(TEXT.toolPanel.labels['subdivideParts.opts.creaseDeg']);
    expect(labelOf('endA')).toBe('End A');
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('Bevel names its least angle as the mask does', () => {
    expect(TEXT.toolPanel.labels['bevelEdges.edges.sharperThanDeg']).toBe(TEXT.surface.layers.mask.sharper.label);
  });

  it("argsOf builds nested option bags and lists from the rows, gives a required bag left unset as {}, and drops trailing unset arguments, as core's edit() does", () => {
    expect(argsOf('subdivideParts', new Map<string, unknown>([['ids', [1, 2]], ['opts.levels', 2], ['opts.mode', 'flat']]))).toEqual([[1, 2], { levels: 2, mode: 'flat' }]);
    expect(argsOf('deformPart', new Map<string, unknown>([['id', 3], ['deform.taper.scale.0', 2], ['deform.taper.scale.1', 0.5], ['range.axis', 'y'], ['range.from', 0], ['range.to', 10]]))).toEqual([
      3,
      { taper: { scale: [2, 0.5] } },
      { axis: 'y', from: 0, to: 10 },
    ]);
    // a bag the edit must have starts empty, so its defaults apply
    expect(argsOf('bevelEdges', new Map([['id', 1]]))).toEqual([1, {}, {}]);
    expect(argsOf('bevelEdges', new Map<string, unknown>([['id', 1], ['opts.width', 0.5]]))).toEqual([1, {}, { width: 0.5 }]);
    expect(argsOf('symmetrizePart', new Map([['id', 4]]))).toEqual([4, {}]);
  });

  it('startValue: a required length is 2 % of the box diagonal on a 1-2-5 step in metres; a required count its minimum; an optional field none', () => {
    const width = (formOf('inset').find((n) => n.path[0] === 'opts') as Group).children.find((n) => n.path.at(-1) === 'width')!;
    // a 10 m cube: the diagonal is 17.3 m, 2 % is 0.35 m → 0.5 m
    const s = 10 * FEET_PER_METER;
    expect(startValue(width, { min: [0, 0, 0], max: [s, s, s] }) as number).toBeCloseTo(0.5 * FEET_PER_METER, 9);
    expect(startValue(width, null)).toBeUndefined();
    const line = (formOf('arrayPart')[1] as Extract<FormNode, { kind: 'forms' }>).forms[0]!.node as Group;
    expect(startValue(line.children.find((n) => n.path.at(-1) === 'count')!, null)).toBe(2);
    const levels = (formOf('subdivideParts')[1] as Group).children.find((n) => n.path.at(-1) === 'levels')!;
    expect(startValue(levels, null)).toBeUndefined();
  });

  it('every listed hull tool has a name and its form builds', () => {
    for (const t of HULL_TOOL_LIST) {
      expect(TEXT.hullTools[t.op]).toBeTruthy();
      expect(formOf(t.op).length).toBeGreaterThan(0);
    }
  });
});
