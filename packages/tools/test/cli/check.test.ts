// SPDX-License-Identifier: MIT
// `soh check` and `soh paths`: what they print of a ship.
import { expect, it } from 'vitest';
import { fixtureFile, itWith, sampleFile } from '../../../../tools/test/files';
import { soh } from './soh';

const SCOUT = fixtureFile('Spacecraft/Scout.SoH'), LANCER = sampleFile('Lancer.SoH'), BUILDING = sampleFile('AEC Observatory.SoH');

itWith("soh check prints Scout's report and exits 0", [SCOUT], () => {
  const { code, out } = soh('check', SCOUT!);
  expect(code).toBe(0);
  // Every check that can block runs, so "not blocked" stands unqualified.
  expect(out).toMatch(/^Finalize: not blocked$/m);
  expect(out).not.toMatch(/could not run/);
  expect(out).toMatch(/\[game\]|no problems/);
  expect(out).toMatch(/Not checked here/);
});

it('soh check exits 1 on a file that is not there', () => {
  expect(soh('check', 'no-such-file.SoH').code).toBe(1);
});

itWith('soh check prints designer problems with their parts and first three points', [LANCER], () => {
  const { code, out } = soh('check', LANCER!);
  expect(code).toBe(0);
  expect(out).toMatch(/\[designer\] .+(\n {6}.+)*\n {6}Parts: \d+(, \d+)*$/m);
  expect(out).toMatch(/^ {6}At: \(-?\d+\.\d, -?\d+\.\d, -?\d+\.\d\)/m);
  // A problem with more than three points says how many more there are.
  expect(out).toMatch(/^ {6}At: (\([^)]*\), ){2}\([^)]*\) ft \(and \d+ more\)$/m);
});

itWith('soh check prints the shape notes only with --shape, before or after the file', [LANCER], () => {
  expect(soh('check', LANCER!).out).not.toMatch(/sliver face|[\d,]+ triangles; /);
  for (const args of [['--shape', LANCER!], [LANCER!, '--shape']]) {
    const { out } = soh('check', ...args);
    expect(out).toMatch(/\[designer\] [\d,]+ sliver faces in /);
    expect(out).toMatch(/\[designer\] [\d,]+ triangles; /);
  }
});

itWith("soh check refuses a building: this tool doesn't support buildings yet", [BUILDING], () => {
  expect(soh('check', BUILDING!)).toEqual({ code: 1, out: '', err: `error: ${BUILDING} is a building design: this tool doesn't support buildings yet\n` });
});

itWith("soh paths lists Scout's walk and ladder paths in feet and meters, with their ties", [SCOUT], () => {
  const { code, out } = soh('paths', SCOUT!);
  expect(code).toBe(0);
  const lines = out.split('\n');
  expect(lines.filter((l) => /^ {2}(walk|ladder) path \d+: /.test(l)).length).toBe(4);
  expect(lines).toContain('  walk path 46: (-0.1, 5.7, 4.9) to (0.2, -10.7, 4.9) ft = (-0.04, 1.74, 1.50) to (0.06, -3.26, 1.50) m');
  expect(lines.some((l) => /^ {2}walk path 47: .* m, tied to part 7 state 10$/.test(l))).toBe(true);
});
