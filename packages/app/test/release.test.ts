// SPDX-License-Identifier: MIT
// scripts/release.mjs `files`, in a pretended checkout: what it refuses to sign. It never gets as far as a key: a set of
// packages that may be signed ends at "there is no key", and none is made here.
import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { afterEach, beforeEach, expect, it } from 'vitest';

const APP = resolve(__dirname, '..');
const HOME = 'https://github.com/someone/drydock/releases';
const SETUP = 'Drydock-1.0.0-setup.exe';

let base: string;
let app: string;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'release-'));
  app = join(base, 'repo', 'packages', 'app');
  for (const d of ['scripts', 'src/main', 'release']) mkdirSync(join(app, d), { recursive: true });
  mkdirSync(join(base, 'repo', 'node_modules', '@drydock-soh'), { recursive: true });
  cpSync(join(APP, 'scripts', 'release.mjs'), join(app, 'scripts', 'release.mjs'));
  writeFileSync(join(base, 'repo', '.gitignore'), 'node_modules/\npackages/app/release/\n');
  git('init', '-q');
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

function git(...args: string[]): string {
  const r = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@example.com', '-c', 'commit.gpgsign=false', ...args], { cwd: join(base, 'repo'), encoding: 'utf8' });
  if (r.status !== 0) throw new Error(r.stderr);
  return r.stdout.trim();
}

/** The source with these two built in, committed. */
function source(releases: string, key: string, version = '1.0.0'): void {
  writeFileSync(join(app, 'package.json'), JSON.stringify({ version }));
  const real = readFileSync(join(APP, 'src', 'main', 'update.ts'), 'utf8');
  writeFileSync(join(app, 'src', 'main', 'update.ts'), real.replace(/^(export const RELEASES: string = )'.*';/m, `$1'${releases}';`).replace(/^(export const UPDATE_KEY: string = )'.*';/m, `$1'${key}';`));
  git('add', '-A');
  git('commit', '-q', '--allow-empty', '-m', 'x');
}

/** The installer as "package" leaves it, of the source as it is now. */
function packaged(releases: string, key: string): void {
  writeFileSync(join(app, 'release', SETUP), 'installer');
  const files = { [SETUP]: createHash('sha256').update('installer').digest('hex') };
  writeFileSync(join(app, 'release', 'packaged-win32.json'), JSON.stringify({ system: 'win32', version: '1.0.0', commit: git('rev-parse', 'HEAD'), releases, key, files }));
}

function files(...more: string[]): string {
  const r = spawnSync(process.execPath, [join(app, 'scripts', 'release.mjs'), 'files', '--key', join(base, 'no-key'), ...more], { encoding: 'utf8' });
  expect(r.status).toBe(1);
  return r.stderr;
}
const MAY_BE_SIGNED = /there is no key at/;

it('signs only what was packaged from this very source, so no app goes out that can never update itself', () => {
  source(HOME, 'KEY');
  packaged(HOME, 'KEY');
  expect(files()).toMatch(MAY_BE_SIGNED);
  // The bytes are another build's.
  writeFileSync(join(app, 'release', SETUP), 'another');
  expect(files()).toMatch(/another SHA-256/);
  // Packaged before the key was set, then before the address was, then at an older commit, then by hand.
  packaged(HOME, '');
  expect(files()).toMatch(/another update key/);
  packaged('', 'KEY');
  expect(files()).toMatch(/another update address/);
  packaged(HOME, 'KEY');
  source(HOME, 'KEY');
  expect(files()).toMatch(/another commit/);
  rmSync(join(app, 'release', 'packaged-win32.json'));
  expect(files()).toMatch(/packaged-win32\.json isn't beside/);
});

it('refuses an address no app could look at, and one on this PC but for a try', () => {
  source('', 'KEY');
  packaged('', 'KEY');
  expect(files()).toMatch(/no address in RELEASES/);
  const here = 'http://127.0.0.1:8099';
  source(here, 'KEY');
  packaged(here, 'KEY');
  expect(files()).toMatch(/never find a newer version/);
  expect(files('--try')).toMatch(MAY_BE_SIGNED);
});

it("takes the updater's own rule for a version", () => {
  source(HOME, 'KEY', '01.0.0');
  expect(files()).toMatch(/no usable version/);
  source(HOME, 'KEY', '1.0.0-aprereleasenamethatistoolong');
  expect(files()).toMatch(/no usable version/);
});
