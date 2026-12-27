// SPDX-License-Identifier: MIT
// Lofts with a step and with a rounded end, and what Claude is told of a point that jumps, through the tools. The shapes themselves are held in rust
// (build/hull/loft.rs, loft_round.rs, loft_jumps.rs).
import { beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';

type Answer = { readonly text: string; readonly said: string };
type P2 = readonly [number, number];
let s: Session;
beforeEach(async () => {
  s = new Session(rootedFiles('.'));
  await call('new_design', {});
});

async function call(name: string, input: unknown): Promise<Answer> {
  const r = await tools.find((t) => t.name === name)!.handler(s, input as never);
  return { text: r.text, said: (r.warnings ?? []).join('\n') };
}
const doc = (): { readonly design: api.Design; readonly companion: api.Companion } => s.requireDoc('test') as never;
const spots = (part = 1): readonly api.Vec3[] => api.facesOf(doc().design, part).flatMap((f) => f.tris.flat().map((c) => c.pos));
const sizeAt = (y: number): readonly number[] => {
  const l = spots().filter((p) => Math.abs(p[1] - y) < 1e-6);
  return ([0, 2] as const).map((k) => +(Math.max(...l.map((p) => p[k])) - Math.min(...l.map((p) => p[k]))).toFixed(3));
};
/** Along y a profile is [up, across]. */
const box = (h: number, w: number): readonly P2[] => [[-h / 2, -w / 2], [h / 2, -w / 2], [h / 2, w / 2], [-h / 2, w / 2]];
const loft = (sections: readonly (readonly [number, readonly P2[]])[], more: object = {}): object => ({ axis: 'y', sections: sections.map(([at, profile]) => ({ at, profile })), ...more });
const stepped = (at: number): object => loft([[0, box(10, 16)], [at, box(10, 16)], [at, box(6, 10)], [40, box(6, 10)]]);
const plain = (more: object = {}): object => loft([[0, box(10, 16)], [40, box(10, 16)]], more);
const pocket = { shapes: [{ shape: 'box', args: [[1, 4, 2], [4, 9, 16]] }] };

describe('loft steps, rounded ends and jumps', () => {
  it('two sections at one place make a step', async () => {
    const r = await call('add_section_loft', { spec: stepped(20) });
    expect(r.said).not.toMatch(/sideways/);
    expect(sizeAt(20)).toEqual([16, 10]);
    expect(sizeAt(40)).toEqual([10, 6]);
    expect(api.formState(doc().design, doc().companion, 1)).toBe('drawn');
    expect(api.openEdges(api.facesOf(doc().design, 1))).toHaveLength(0);
  });

  it('round makes a closed end round and keeps the length', async () => {
    await call('add_section_loft', { spec: plain({ round: { end: 2 } }) });
    expect([sizeAt(0), sizeAt(38), sizeAt(40)]).toEqual([[16, 10], [16, 10], [12, 6]]);
    expect(Math.max(...spots().map((p) => p[1]))).toBe(40);
    await expect(call('add_section_loft', { spec: plain({ caps: 'start', round: { end: 2 } }) })).rejects.toThrow(/open at its end/);
  });

  it('a radius too large is refused with the largest that fits', async () => {
    const e = await call('add_section_loft', { spec: plain({ round: { start: 8 } }) }).then(() => '', (x: Error) => x.message);
    const most = Number(/the start can be rounded by ([\d.]+) ft at the most, not 8/.exec(e)?.[1]);
    expect(most).toBeGreaterThan(4.9);
    expect(most).toBeLessThan(5);
    await call('add_section_loft', { spec: plain({ round: { start: most } }) });
  });

  it.each([
    ['with a step', stepped(20), stepped(24)],
    ['with a rounded end', plain({ round: { end: 1 } }), plain({ round: { end: 3 } })],
  ])('replace keeps the cuts on a loft %s', async (_, first, second) => {
    await call('add_section_loft', { spec: first });
    await call('cut_part', { id: 1, cutter: pocket, opts: { mode: 'pocket' } });
    expect((await call('add_section_loft', { spec: second, opts: { replace: 1 } })).said).toMatch(/1 saved cut was replayed on part 1/);
    expect(api.cutsOf(doc().design, doc().companion, 1)).toHaveLength(1);
    expect(api.formState(doc().design, doc().companion, 1)).toBe('drawn');
  });

  const jump = (): object => loft([[0, box(10, 16)], [20, box(10, 16)], [22, [[-5, -8], [35, -8], [5, 8], [-5, 8]]], [40, box(10, 16)]]);

  it('a point that jumps is told, and a flare is not', async () => {
    expect((await call('add_section_loft', { spec: jump() })).said).toContain('Point 1 moves 30.0 ft sideways between sections 1 and 2, which are 2.0 ft apart, from (-8.0, 20.0, 5.0) to (-8.0, 22.0, 35.0).');
    expect((await call('add_section_loft', { spec: loft([[0, box(10, 16)], [1, box(40, 64)]]) })).said).not.toMatch(/sideways/);
  });

  it("the change's notes, which the app shows, are as before", () => {
    const { change } = api.applyEdit(doc().design, api.addSectionLoft(jump() as unknown as api.SectionLoftSpec));
    expect(change.notes ?? []).toEqual([]);
    expect((change as { told?: readonly string[] }).told).toHaveLength(1);
  });
});
