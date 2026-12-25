// SPDX-License-Identifier: MIT
// Systems S2 Task 3 fix rounds: what the Systems answer, the Crew section after it and a module hover's preview cost on
// the largest community designs. The answer (report and volumes) and the hover do not wait on the design's checks; the
// Crew section follows them. Budgets are the best of three measured at fix round 2, plus 25 %. Each design is skipped, by
// its name, when it is not found (SOH_SAMPLES, else resources/).
import { existsSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { expect, it } from 'vitest';
import type { DocumentHost } from '../src/renderer/worker-host';
import { loopDoc } from './helpers/loop-host';

const dir = process.env.SOH_SAMPLES ? resolve(process.env.SOH_SAMPLES) : resolve(__dirname, '../../../resources');
const FILES = ['Aether Starfinder (Bulked).SoH', 'Normandy.SoH', 'AEC Starseeker.SoH'] as const;
/**
 * Best-of-three figures in ms at fix round 2, each plus 25 %, rounded up: the answer on a design the worker has not checked
 * yet (the report and the volumes), the Crew section after it (the checks), a module hover's preview. Measured: Bulked 441,
 * 2713 and 3 (budget 25: a floor above timer noise); Normandy 259, 2814 and 13 (the same floor); Starseeker 1349, 7524 and 27.
 * Before the Crew section was asked apart (round 1) the answer was 2551, 2621 and 6608 ms and the Starseeker hover 192 ms.
 */
const BUDGET: Record<(typeof FILES)[number], { answer: number; crew: number; preview: number }> = {
  'Aether Starfinder (Bulked).SoH': { answer: 560, crew: 3400, preview: 25 },
  'Normandy.SoH': { answer: 330, crew: 3520, preview: 25 },
  'AEC Starseeker.SoH': { answer: 1700, crew: 9500, preview: 35 },
};

for (const name of FILES) {
  const path = join(dir, name);
  it(`${name}: the Systems answer, the Crew section after it and a module hover's preview${existsSync(path) ? '' : ' (skipped: not found; set SOH_SAMPLES)'}`, async () => {
    if (!existsSync(path)) return;
    const bytes = new Uint8Array(readFileSync(path));
    const answers: number[] = [];
    const crews: number[] = [];
    const previews: number[] = [];
    for (let i = 0; i < 3; i++) {
      const host = (await loopDoc().open(bytes, null)).host as DocumentHost;
      const t0 = performance.now();
      const a = await host.systems(125);
      answers.push(performance.now() - t0);
      expect(a.ok).toBe(true);
      if (a.ok) expect(a.view.crew).toBeNull();
      const t1 = performance.now();
      const c = await host.systemsCrew(125);
      crews.push(performance.now() - t1);
      expect(c.ok).toBe(true);
      const d = host.design;
      const part = d.parts.find((p) => api.partModule(d, p.id)?.fits.length)?.id;
      const edit = part === undefined ? api.setVolumes([{ key: 'armor', m3: 100 }]) : api.setPartModule(part, api.partModule(d, part)!.fits.at(-1)!.cid);
      const t2 = performance.now();
      const b = await host.systems(125, [edit]);
      previews.push(performance.now() - t2);
      expect(b.ok).toBe(true);
    }
    const best = (xs: number[]): number => Math.min(...xs);
    const f = (xs: number[]): string => xs.map((x) => x.toFixed(0)).join(', ');
    console.log(`${name}: answer ${best(answers).toFixed(0)} ms (${f(answers)}), crew ${best(crews).toFixed(0)} ms (${f(crews)}), preview ${best(previews).toFixed(0)} ms (${f(previews)})`);
    expect(best(answers)).toBeLessThan(BUDGET[name].answer);
    expect(best(crews)).toBeLessThan(BUDGET[name].crew);
    expect(best(previews)).toBeLessThan(BUDGET[name].preview);
  }, 120_000);
}
