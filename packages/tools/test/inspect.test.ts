// SPDX-License-Identifier: MIT
// get_part inspection tests for parametric BodyPrimitive recipes and FormDrawing / holes summaries.
import { describe, expect, it } from 'vitest';
import { addForm, commandOf, shapeBody, type BodyDrawing, type BodyPrimitive, type FormShape } from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import type { ToolDef } from '../src/tool';

const find = (name: string): ToolDef => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return t;
};
const call = (s: Session, name: string, input: unknown = {}) => find(name).handler(s, input);

async function fresh(): Promise<Session> {
  const s = new Session(rootedFiles('.'));
  await call(s, 'new_design', { name: 'Inspect' });
  return s;
}

const IDENTITY = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as const;

describe('get_part primitive and Loft inspection', () => {
  it('reports parametric BodyPrimitive parameters for cylinder, box, wedge, and torus', async () => {
    const s = await fresh();
    const cases: { kind: BodyPrimitive['kind']; args: unknown[]; primitive: BodyPrimitive; want: RegExp[] }[] = [
      {
        kind: 'cylinder',
        args: [[0, 0, 0], 2.5, 6],
        primitive: { kind: 'cylinder', radiusFt: 2.5, heightFt: 6, sides: null, axis: 'z' },
        want: [/Primitive: cylinder \(parametric\)/, /radius 2\.5 ft/, /height 6 ft/, /axis z/],
      },
      {
        kind: 'cylinder',
        args: [[0, 0, 0], 2, 5, 8],
        primitive: { kind: 'cylinder', radiusFt: 2, heightFt: 5, sides: 8, axis: 'z' },
        want: [/Primitive: cylinder \(parametric\)/, /8 sides/, /axis z/],
      },
      {
        kind: 'box',
        args: [[-2, -1, 0], [2, 1, 3]],
        primitive: { kind: 'box', sizeFt: [4, 2, 3] },
        want: [/Primitive: box \(parametric\)/, /size 4 x 2 x 3 ft/],
      },
      {
        kind: 'wedge',
        args: [[-2, -1, 0], [2, 1, 3], 'x+'],
        primitive: { kind: 'wedge', sizeFt: [4, 2, 3], slope: 'x+', axis: 'z' },
        want: [/Primitive: wedge \(parametric\)/, /size 4 x 2 x 3 ft/, /slope x\+/, /axis z/],
      },
      {
        kind: 'torus',
        args: [[0, 0, 0], 3, 1],
        primitive: { kind: 'torus', ringRadiusFt: 3, tubeRadiusFt: 1, axis: 'z' },
        want: [/Primitive: torus \(parametric\)/, /ring radius 3 ft/, /tube radius 1 ft/, /axis z/],
      },
    ];

    for (const c of cases) {
      const net = shapeBody(c.kind, c.args as never) as unknown as BodyDrawing;
      const shape = { ...net, primitive: c.primitive };
      const r = await call(s, 'add_shape', { shape });
      const id = r.changed![0]!;
      const info = await call(s, 'get_part', { id });
      for (const re of c.want) {
        expect(info.text, `${c.kind}: ${re}`).toMatch(re);
      }
    }
  });

  it('reports FormDrawing summary and Follow / Custom holes', async () => {
    const s = await fresh();
    const doc = s.requireDoc('test');
    const baseOuter: Omit<FormShape, 'holes'> = {
      axis: 'z',
      frame: IDENTITY,
      corners: ['c1', 'c2'],
      half: true,
      sections: [
        { id: 's1', at: 0, places: [[4, -4, 0], [4, 4, 0]], radii: [4, 4] },
        { id: 's2', at: 5, places: [[5, -5, 5], [5, 5, 5]], radii: [5, 5] },
        { id: 's3', at: 10, places: [[4, -4, 10], [4, 4, 10]], radii: [4, 4] },
      ],
      smooth: true,
      ends: 'start',
    };
    const followShape: FormShape = { ...baseOuter, holes: [{ id: 'hole-1', mode: 'follow', thickness: 0.5 }] };
    doc.apply(commandOf(addForm(followShape)) as never);
    const followId = doc.design.parts.at(-1)!.id;
    const followInfo = await call(s, 'get_part', { id: followId });
    expect(followInfo.text).toMatch(/Loft form: axis z, 3 sections, 2 corners, half, smooth, ends start/);
    expect(followInfo.text).toMatch(/Holes \(1\):/);
    expect(followInfo.text).toMatch(/hole-1: follow, thickness 0\.5 ft/);

    const customShape: FormShape = {
      ...baseOuter,
      holes: [
        {
          id: 'hole-2',
          mode: 'custom',
          thickness: 0.4,
          corners: ['h1', 'h2', 'h3', 'h4'],
          half: true,
          sections: [
            { id: 's1', at: 0, places: [[1, -0.5, 0], [2, -0.5, 0], [2, 0.5, 0], [1, 0.5, 0]], radii: [0, 0, 0, 0] },
            { id: 's2', at: 5, places: [[1, -0.5, 5], [2, -0.5, 5], [2, 0.5, 5], [1, 0.5, 5]], radii: [0, 0, 0, 0] },
            { id: 's3', at: 10, places: [[1, -0.5, 10], [2, -0.5, 10], [2, 0.5, 10], [1, 0.5, 10]], radii: [0, 0, 0, 0] },
          ],
        },
      ],
    };
    doc.apply(commandOf(addForm(customShape)) as never);
    const customId = doc.design.parts.at(-1)!.id;
    const customInfo = await call(s, 'get_part', { id: customId });
    expect(customInfo.text).toMatch(/Holes \(1\):/);
    expect(customInfo.text).toMatch(/hole-2: custom, back wall 0\.4 ft, half, 3 sections, 4 corners/);
  });
});
