// SPDX-License-Identifier: MIT
// Where the tests of every package find what isn't in the repository: the sample ships, the game's own designs and the two
// trees of the game's source. A test that needs one that isn't there fails, by one message (`missing`): a run that
// compared nothing must not look like one that passed.
import { existsSync, readdirSync, readFileSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { it } from 'vitest';

const RESOURCES = fileURLToPath(new URL('../../resources', import.meta.url));

/** The one message for a file that a test needs and this machine lacks. */
export const missing = (what: string): string =>
  `${what} is not here, so nothing was tested. Sample ships go in resources/ or the folder $SOH_SAMPLES names; the game's designs in resources/Shores-of-Hazeron-v.7b2/Blueprints or the folder $SOH_FIXTURES names.`;

/** `path`, or the shared failure when it is null. */
export function need(path: string | null, what: string): string {
  if (path === null) throw new Error(missing(what));
  return path;
}

/** What two samples were called before 2026-11-24. A resources/ folder that still has the old names is read as it is. */
const OLD_SAMPLE_NAMES: Readonly<Record<string, string>> = { 'Lancer.SoH': 'testship.SoH', 'AEC Observatory.SoH': 'testbuilding.SoH' };

/** The path of a sample file in resources/ (or $SOH_SAMPLES), under its old name if only that is there, or null. */
export function sampleFile(name: string): string | null {
  const dir = process.env.SOH_SAMPLES ? resolve(process.env.SOH_SAMPLES) : RESOURCES;
  for (const n of [name, OLD_SAMPLE_NAMES[name]]) if (n !== undefined && existsSync(join(dir, n))) return join(dir, n);
  return null;
}

/** The community designs that the time budgets run on, by file name. */
export const COMMUNITY_SAMPLES: readonly string[] = ['Normandy.SoH', 'Pelican.SoH', 'AEC Draco.SoH', 'AEC Starseeker.SoH', 'Regalia.SoH'];

/** The folder of the game's own designs, or null when it is missing. */
export function fixtureRoot(): string | null {
  const root = process.env.SOH_FIXTURES ? resolve(process.env.SOH_FIXTURES) : join(RESOURCES, 'Shores-of-Hazeron-v.7b2', 'Blueprints');
  return existsSync(root) ? root : null;
}

/** The path of one of the game's own designs, from their folder, or null. */
export function fixtureFile(rel: string): string | null {
  const root = fixtureRoot();
  return root && existsSync(join(root, rel)) ? join(root, rel) : null;
}

/** Every .SoH file of the game's own designs, sorted; none when the folder is missing. */
export function listFixtures(): string[] {
  const root = fixtureRoot(), out: string[] = [];
  const walk = (dir: string): void => {
    for (const name of readdirSync(dir)) {
      const p = join(dir, name);
      if (statSync(p).isDirectory()) walk(p);
      else if (name.toLowerCase().endsWith('.soh')) out.push(p);
    }
  };
  if (root) walk(root);
  return out.sort();
}

export const readFixture = (path: string): Uint8Array => new Uint8Array(readFileSync(path));

/** it() for a test that needs `files`: where one is null, the test fails by the shared message. */
export function itWith(name: string, files: readonly unknown[], fn: () => void | Promise<void>): void {
  it(name, async () => {
    if (!files.every((f) => f)) throw new Error(missing('A file this test reads'));
    await fn();
  });
}

/** The archived source tree the core reads the single-user empire from (core-rs/src/host-files.ts), or null. */
export function gameSourceDir(): string | null {
  const env = process.env.SOH_FIXTURES;
  const dirs = [join(RESOURCES, 'Shores-of-Hazeron-v.7b2'), ...(env ? [resolve(env), dirname(resolve(env))] : [])];
  return dirs.find((d) => existsSync(join(d, 'augl', 'augleffects.cpp'))) ?? null;
}

/**
 * The official source tree (resources/OpenShoresMain), by a plain look for one of its files beside the repository or round
 * $SOH_FIXTURES; null when absent. Tests compare bundled copies of its files against it.
 */
export function officialSourceDir(): string | null {
  const env = process.env.SOH_FIXTURES;
  const dirs = [join(RESOURCES, 'OpenShoresMain')];
  if (env) for (let d = resolve(env), i = 0; i < 4; i++, d = dirname(d)) dirs.push(join(d, 'OpenShoresMain'), join(d, 'resources', 'OpenShoresMain'));
  return dirs.find((d) => existsSync(join(d, 'src', 'lib', 'graphics', 'augleffects.cpp'))) ?? null;
}
