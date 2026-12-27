// SPDX-License-Identifier: MIT
// turret_sweep's blocked arcs (tools/turrets.ts), from a map made by hand: 8 columns of turn and 4 rows of tilt.
import { describe, expect, it } from 'vitest';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { Session } from '../src/session';
import { sweepArcs } from '../src/tools/turrets';

function map(marks: readonly (readonly [turn: number, tilt: number, kind: 1 | 2, part: number])[]) {
  const cells = new Uint8Array(32);
  const parts = new Int32Array(32).fill(-1);
  for (const [i, j, kind, part] of marks) {
    cells[j * 8 + i] = kind;
    parts[j * 8 + i] = part;
  }
  return { turns: 8, tilts: 4, cells, parts };
}

describe("check_turret_arcs's arcs", () => {
  it('joins the cells that touch across the back of the circle', () => {
    const [a, ...more] = sweepArcs(map([[7, 1, 1, 3], [0, 1, 1, 3]]));
    expect(more).toEqual([]);
    expect(a!.turn).toEqual({ from: 135, to: -135 });
    expect(a!.tilt).toEqual({ from: -45, to: 0 });
  });

  it('says all the way round when no column is left out', () => {
    const [a] = sweepArcs(map(Array.from({ length: 8 }, (_, i) => [i, 0, 1, 2] as const)));
    expect(a!.turn).toBeNull();
    expect(a!.tilt).toEqual({ from: -90, to: -45 });
  });

  it('keeps parts and the two ways of being stopped apart, largest first', () => {
    const arcs = sweepArcs(map([[2, 0, 1, 1], [3, 0, 1, 2], [2, 1, 2, 1], [3, 1, 2, 1]]));
    expect(arcs.map((a) => [a.part, a.hits])).toEqual([[1, false], [1, true], [2, true]]);
    // The row by the level covers more of the sphere than the row under the pole.
    expect(arcs[0]!.share).toBeGreaterThan(arcs[1]!.share + arcs[2]!.share);
  });

  it('weighs a row by how far a raised barrel moves over it', () => {
    const marked = map([[0, 2, 1, 1], [4, 1, 1, 2]]);
    // Square to the base axis, the two rows beside the level weigh the same; drawn 45 degrees up, the one over it covers less.
    const [a, b] = sweepArcs(marked);
    expect(a!.share).toBeCloseTo(b!.share);
    expect(sweepArcs(marked, (tilt) => Math.sin(tilt + Math.PI / 4)).map((x) => x.part)).toEqual([2, 1]);
  });
});

const tool = (name: string) => tools.find((t) => t.name === name)!;
const call = (s: Session, name: string, input: unknown = {}) => tool(name).handler(s, input);
const box = (lo: number[], hi: number[]) => ({ type: 'Mesh', geom: { faces: { shapes: [{ shape: 'box', args: [lo, hi] }] } } });

/** A new design with one turret of a squat box and a gun that points forward. */
async function armed(): Promise<{ s: Session; id: number }> {
  const s = new Session(rootedFiles('.'));
  await call(s, 'new_design', {});
  await call(s, 'add_part_of_type', box([-1, -1, 0], [1, 1, 1]));
  await call(s, 'add_part_of_type', box([-0.2, 0, 0.3], [0.2, 6, 0.7]));
  const [dome, gun] = s.requireDoc('t').design.parts.map((p) => p.id);
  await call(s, 'make_turret', { parts: [dome, gun], gun: [gun] });
  return { s, id: s.requireDoc('t').design.parts[0]!.id };
}

describe('the long tools and the user', () => {
  it('check_turret_arcs lets an edit in before its finer map, and says that it stopped there', async () => {
    const { s, id } = await armed();
    const sweep = call(s, 'check_turret_arcs', { id, fine: true });
    await call(s, 'add_part_of_type', box([20, 20, 0], [21, 21, 1]));
    expect((await sweep).text).toMatch(/^Cut short: the design changed .*cells of 6 degrees/);
  });

  it('walk_crew lets an edit in between its steps, ends there and says how far it came', async () => {
    const { s } = await armed();
    await call(s, 'apply_edits', { edits: [{ op: 'addRoom', args: [{ box: [[0, 0, 0], [20, 16, 12]] }, { name: 'Bridge' }] }], label: 'Room' });
    const walk = call(s, 'walk_crew', { seconds: 60 });
    await call(s, 'add_part_of_type', box([20, 20, 0], [21, 21, 1]));
    expect((await walk).text).toMatch(/Cut short after 1 of 60 s of ship time: the design changed/);
  });

  it('check_turret_arcs names the edit that opens an arc and leaves the gunner in their seat', () => {
    const { description, more } = tool('check_turret_arcs');
    expect(more).toContain("{ op: 'moveTurretPiece', args: [id, 'base', matrix] }");
    expect(`${description} ${more}`).not.toContain('raise the muzzle');
    expect(`${tool('set_turret').description} ${tool('set_turret').more}`).toContain('move_turret_piece');
  });
});
