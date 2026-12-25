// SPDX-License-Identifier: MIT
// The door panel's starting rows come from api.doorDefaults, which plans the door's make once (door builder plan, Task
// 11), in the document worker while the panel shows "Reading the opening…". The page never waits on it, so the budget
// guards against it getting slower, not against a frozen window: on Scout, a mid-size community-sized ship, under 300 ms
// (about 95 ms on the main machine, so a slower or loaded machine doesn't fail it); Atlantis (the largest fixture, a
// stress design), Turbo and BasicDesign are reported. A leaf is added in the middle of each design. Best of 3 after a
// warm-up, in the perf group, one file at a time.
import { expect } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { fixtureFile, itWith, readFixture } from '../../../tools/test/files';

const DESIGNS = ['Atlantis', 'Scout', 'Turbo', 'BasicDesign'] as const;
const paths = DESIGNS.map((n) => fixtureFile(`Spacecraft/${n}.SoH`));

/** doorDefaults' best time of 3 on design file `path`, with a 38 in by 80 in leaf, 0.5 ft thick, at its middle. */
function timed(path: string): { ms: number; parts: number } {
  let d = api.loadDesign(readFixture(path));
  const ps = d.parts.flatMap((p) => (p.kind === 'list' ? p.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos))) : []));
  const mid = [0, 1, 2].map((i) => (Math.min(...ps.map((p) => p[i]!)) + Math.max(...ps.map((p) => p[i]!))) / 2) as [number, number, number];
  d = api.applyEdits(d, [api.addPartOfType('Mesh', { faces: api.box([mid[0] - 0.25, mid[1] - 19 / 12, mid[2]], [mid[0] + 0.25, mid[1] + 19 / 12, mid[2] + 80 / 12]) })]).design;
  const leaf = d.parts[d.parts.length - 1]!.id;
  api.doorDefaults(d, api.EMPTY_COMPANION, [leaf]); // warm up
  let best = Infinity;
  for (let k = 0; k < 3; k++) {
    const t0 = performance.now();
    api.doorDefaults(d, api.EMPTY_COMPANION, [leaf]);
    best = Math.min(best, performance.now() - t0);
  }
  return { ms: best, parts: d.parts.length };
}

itWith('doorDefaults answers in under 300 ms on Scout; Atlantis, Turbo and BasicDesign are reported', paths, () => {
  const times = DESIGNS.map((n, i) => ({ n, ...timed(paths[i]!) }));
  for (const t of times) console.log(`doorDefaults on ${t.n} (${t.parts} parts): ${t.ms.toFixed(1)} ms (best of 3)`);
  expect(times.find((t) => t.n === 'Scout')!.ms).toBeLessThan(300);
});
