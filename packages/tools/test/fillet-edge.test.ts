// SPDX-License-Identifier: MIT
// fillet_parts on a join that has no room for the radius somewhere: the strip narrows there, the rest is round, and the
// answer says where. The shapes and their volumes are worked out in the core's own cases (build/hull/fillet/narrow_cases.rs).
import { beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';

type Answer = { readonly text: string; readonly said: string };
let s: Session;
beforeEach(async () => {
  s = new Session(rootedFiles('.'));
  await call('new_design', {});
});

async function call(name: string, input: unknown): Promise<Answer> {
  const r = await tools.find((t) => t.name === name)!.handler(s, input as never);
  return { text: r.text, said: [r.text, ...(r.warnings ?? [])].join('\n') };
}
const design = (): api.Design => s.requireDoc('test').design as never;
const hull = (faces: readonly api.Face[]): Promise<Answer> => call('apply_edits', { label: 'work', edits: [api.addPartOfType('Hull', { faces })] });
const fillet = (radius: number | 'max'): Promise<Answer> => call('fillet_parts', { a: 1, b: 2, opts: { radius } });

/** The edges of a part that aren't between just two of its triangles. */
function loose(part: number): number {
  const key = (p: readonly number[]): string => p.map((x) => (Math.round(x * 1e4) / 1e4 + 0).toFixed(4)).join();
  const uses = new Map<string, number>();
  for (const f of api.facesOf(design(), part)) {
    for (const t of f.tris) {
      for (let k = 0; k < 3; k++) {
        const e = [key(t[k]!.pos), key(t[(k + 1) % 3]!.pos)].sort().join('|');
        uses.set(e, (uses.get(e) ?? 0) + 1);
      }
    }
  }
  return [...uses.values()].filter((n) => n !== 2).length;
}

/** A floor at z = 0 with a wall behind y = 0, one part, and a block that runs out of the wall over the floor. */
async function blockAtWall(): Promise<void> {
  await hull(api.extrude([[-4, -4], [8, -4], [8, 0], [0, 0], [0, 6], [-4, 6]], -6, 6, 'x'));
  await hull(api.box([-1, -2, -1], [1, 4, 3]));
}

describe('rounding a seam that runs into an edge', () => {
  it('a seam that runs into an edge is rounded as far as the edge', async () => {
    await blockAtWall();
    const { said } = await fillet(0.5);
    expect(said).toMatch(/narrows to nothing at \(-?1\.0, 0\.0, 0\.0\) and \(-?1\.0, 0\.0, 0\.0\)/);
    const share = Number(/(\d+)% of the join has the full 0\.50 ft/.exec(said)?.[1]);
    expect(share).toBeGreaterThan(70);
    expect(share).toBeLessThan(85);
    // The ball's round, where there is room: half a foot from the line its center runs on.
    const round = api.facesOf(design(), 1).flatMap((f) => f.tris.flat()).map((c) => c.pos).filter(([x, y, z]) => y > 1.5 && y < 3.5 && x > 1.01 && x < 1.45 && z > 0.01 && z < 0.45);
    expect(round.length).toBeGreaterThan(20);
    for (const [x, , z] of round) expect(Math.hypot(x - 1.5, z - 0.5)).toBeCloseTo(0.5, 2);
  });

  it('the strip tapers out where it meets the edge, and the part stays closed', async () => {
    await blockAtWall();
    await fillet(0.5);
    expect(design().parts.length).toBe(1);
    expect(loose(1)).toBe(0);
    // On the floor its edge is half as far from the block as from the wall at most.
    const floor = api.facesOf(design(), 1).flatMap((f) => f.tris.flat()).map((c) => c.pos).filter(([x, y, z]) => Math.abs(z) < 1e-4 && x > 1.001 && x < 3 && y > 0.001 && y < 0.9);
    expect(floor.length).toBeGreaterThan(0);
    for (const [x, y] of floor) expect(x - 1).toBeLessThanOrEqual(0.5 * y + 0.02);
  });

  it('a seam that was rounded before is rounded alike', async () => {
    await hull(api.box([-6, -6, -2], [6, 6, 0]));
    await hull(api.box([-1, -1, -1], [1, 1, 3]));
    const { said } = await fillet(0.5);
    expect(said).toMatch(/filleted 1 join/);
    expect(said).not.toMatch(/narrow/);
    expect(loose(1)).toBe(0);
  });

  it('the largest radius is one that has room along half of the join or more', async () => {
    await blockAtWall();
    const { said } = await fillet('max');
    expect(said).toMatch(/Chose \d/);
    expect(Number(/(\d+)% of the join has the full/.exec(said)?.[1])).toBeGreaterThanOrEqual(50);
    expect(loose(1)).toBe(0);
  });

  it("what still can't be rounded is refused with the reason", async () => {
    // Sides that rise from the slab at under 5 degrees.
    await hull(api.box([-20, -20, -4], [20, 20, 0]));
    const square = (h: number): [number, number][] => [[-h, -h], [h, -h], [h, h], [-h, h]];
    await hull(api.loft([{ profile: square(10), at: -0.35 }, { profile: square(1), at: 0.35 }], 'z'));
    await expect(fillet(0.5)).rejects.toThrow(/almost flat/);
  });

  it('a post too short for the radius all round is refused with a smaller one that builds', async () => {
    await hull(api.box([0, 0, 0], [10, 10, 2]));
    await hull(api.box([4, 4, 1], [6, 6, 2.5]));
    await expect(fillet(0.6)).rejects.toThrow(/a radius of [\d.]+ ft builds/);
  });
});
