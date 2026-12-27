// SPDX-License-Identifier: MIT
// The third-party notices are written at build time from the packages each bundle holds (vite-licenses.ts records
// them, scripts/third-party-notices.ts writes them). The About page shows what these produce.
import { existsSync, copyFileSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { ACCEPTED_LICENSES, collectNotices, SHIPPED_POINTERS, shippedNotice, writeAboutFiles } from '../scripts/third-party-notices';
import { guidePages } from '../src/main/guide-pages';
import { packageOf } from '../vite-licenses';

let root: string;
let modules: string;
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), 'notices-'));
  modules = join(root, 'node_modules');
  mkdirSync(modules);
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

function pkg(folder: string, json: Record<string, unknown>, files: Record<string, string> = {}): void {
  const dir = join(modules, folder);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, 'package.json'), JSON.stringify(json));
  for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, name), text);
}
function list(name: string, entries: { name: string; version: string; folder: string }[]): string {
  const file = join(root, `${name}.json`);
  writeFileSync(file, JSON.stringify({ packages: entries }));
  return file;
}
/** Electron is always listed, so each fixture has one. */
function electron(): void {
  pkg('electron', { name: 'electron', version: '9.9.9', license: 'MIT' }, { LICENSE: 'Electron license text' });
}

describe('collectNotices', () => {
  it('reads a fixture node_modules: a package with LICENSE, one with LICENCE.md, one with only COPYING, a scoped package', () => {
    electron();
    pkg('alpha', { name: 'alpha', version: '1.0.0', license: 'MIT' }, { LICENSE: 'alpha text' });
    pkg('beta', { name: 'beta', version: '2.0.0', license: 'ISC' }, { 'LICENCE.md': 'beta text' });
    pkg('gamma', { name: 'gamma', version: '3.0.0', licenses: [{ type: 'MIT' }, { type: 'ISC' }] }, { COPYING: 'gamma text' });
    pkg('@sc/delta', { name: '@sc/delta', version: '4.0.0', license: 'ISC' }, { LICENSE: 'delta text', NOTICE: 'delta notice', 'index.js': 'x' });
    const entries = collectNotices(
      [
        list('a', [
          { name: 'alpha', version: '1.0.0', folder: 'alpha' },
          { name: 'beta', version: '2.0.0', folder: 'beta' },
        ]),
        list('b', [
          { name: 'gamma', version: '3.0.0', folder: 'gamma' },
          { name: '@sc/delta', version: '4.0.0', folder: '@sc/delta' },
        ]),
      ],
      modules,
    );
    const by = Object.fromEntries(entries.map((e) => [e.name, e]));
    expect(Object.keys(by).sort()).toEqual(['@sc/delta', 'alpha', 'beta', 'electron', 'gamma']);
    expect(by.alpha).toMatchObject({ version: '1.0.0', license: 'MIT' });
    expect(by.alpha!.text).toContain('alpha text');
    expect(by.beta!.text).toContain('beta text');
    expect(by.gamma!.license).toBe('MIT OR ISC');
    expect(by.gamma!.text).toContain('gamma text');
    // An Apache-2.0 NOTICE is reproduced beside the license.
    expect(by['@sc/delta']!.text).toContain('delta text');
    expect(by['@sc/delta']!.text).toContain('delta notice');
    expect(by['@sc/delta']!.text).not.toContain('x\n');
    // Electron's own text, with the pointer to Chromium's licenses.
    expect(by.electron!.version).toBe('9.9.9');
    expect(by.electron!.text).toContain('Electron license text');
    expect(by.electron!.text).toContain('LICENSES.chromium.html');
  });

  it('adds a package that ships outside the bundles, once, and stops when it is not installed', () => {
    electron();
    pkg('pty', { name: 'pty', version: '1.1.0', license: 'MIT' }, { LICENSE: 'pty text' });
    const inList = list('a', [{ name: 'pty', version: '1.1.0', folder: 'pty' }]);
    for (const lists of [[], [inList]]) expect(collectNotices(lists, modules, ['pty']).map((e) => `${e.name} ${e.version}`)).toEqual(['electron 9.9.9', 'pty 1.1.0']);
    expect(() => collectNotices([], modules, ['gone'])).toThrow(/gone/);
  });

  it('throws naming a bundled package with no license text', () => {
    electron();
    pkg('bare', { name: 'bare', version: '1.2.3', license: 'MIT' }, { 'README.md': 'no license here' });
    expect(() => collectNotices([list('a', [{ name: 'bare', version: '1.2.3', folder: 'bare' }])], modules)).toThrow(/bare@1\.2\.3/);
  });

  it('throws naming a listed package whose folder is missing', () => {
    electron();
    expect(() => collectNotices([list('a', [{ name: 'gone', version: '1.0.0', folder: 'gone' }])], modules)).toThrow(/gone@1\.0\.0/);
  });

  it('leaves out @drydock-soh packages and lists each package once across bundles', () => {
    electron();
    pkg('alpha', { name: 'alpha', version: '1.0.0', license: 'MIT' }, { LICENSE: 'alpha text' });
    const a = { name: 'alpha', version: '1.0.0', folder: 'alpha' };
    const ours = { name: '@drydock-soh/core-rs', version: '0.1.0', folder: '@drydock-soh/core-rs' };
    const entries = collectNotices([list('a', [a, ours]), list('b', [a])], modules);
    expect(entries.map((e) => e.name)).toEqual(['alpha', 'electron']);
  });

  it('lists a nested copy of a package beside the top-level one', () => {
    electron();
    pkg('x', { name: 'x', version: '1.0.0', license: 'MIT' }, { LICENSE: 'x one' });
    pkg('y/node_modules/x', { name: 'x', version: '2.0.0', license: 'MIT' }, { LICENSE: 'x two' });
    const entries = collectNotices(
      [
        list('a', [
          { name: 'x', version: '1.0.0', folder: 'x' },
          { name: 'x', version: '2.0.0', folder: 'y/node_modules/x' },
        ]),
      ],
      modules,
    );
    expect(entries.filter((e) => e.name === 'x').map((e) => e.version)).toEqual(['1.0.0', '2.0.0']);
  });
});

describe('the license allowlist', () => {
  it('accepts MIT, BSD-3-Clause and ISC', () => {
    expect([...ACCEPTED_LICENSES].sort()).toEqual(['BSD-3-Clause', 'ISC', 'MIT']);
  });
  it.each([
    ['GPL-3.0-only', { license: 'GPL-3.0-only' }],
    ['a missing license field', {}],
    ['an unaccepted alternative in an OR', { license: 'MIT OR GPL-2.0' }],
  ])('fails the build naming a package under %s', (_what, field) => {
    electron();
    pkg('odd', { name: 'odd', version: '5.0.0', ...field }, { LICENSE: 'some text' });
    expect(() => collectNotices([list('a', [{ name: 'odd', version: '5.0.0', folder: 'odd' }])], modules)).toThrow(/odd@5\.0\.0/);
  });
});

describe('packageOf', () => {
  it('names the package folder of a module id, scoped or nested, and ignores everything else', () => {
    const nm = join(root, 'node_modules');
    expect(packageOf(`${nm}/three/build/three.module.js`, nm)).toBe('three');
    expect(packageOf(`${nm}/@modelcontextprotocol/sdk/dist/esm/server.js?x=1`.replace(/\//g, '\\'), nm)).toBe('@modelcontextprotocol/sdk');
    expect(packageOf(`${nm}/a/node_modules/b/index.js`, nm)).toBe('a/node_modules/b');
    expect(packageOf(`\0virtual:thing`, nm)).toBeNull();
    expect(packageOf(join(root, 'packages', 'core-rs', 'src', 'index.ts'), nm)).toBeNull();
  });
});

describe('writeAboutFiles', () => {
  const realRoot = join(__dirname, '..', '..', '..');
  function fixture(): { repo: string; dist: string } {
    const repo = join(root, 'repo');
    mkdirSync(join(repo, 'packages', 'app', 'src', 'renderer', 'icons'), { recursive: true });
    writeFileSync(join(repo, 'LICENSE'), 'MIT text');
    copyFileSync(join(realRoot, 'NOTICE'), join(repo, 'NOTICE'));
    writeFileSync(join(repo, 'packages', 'app', 'src', 'renderer', 'icons', 'LICENSE-lucide.txt'), 'lucide isc text');
    mkdirSync(join(repo, 'packages', 'core-rs', 'rust', 'src', 'js', 'jsmath'), { recursive: true });
    writeFileSync(join(repo, 'packages', 'core-rs', 'rust', 'src', 'js', 'jsmath', 'LICENSE.LLVM.txt'), 'llvm apache text');
    writeFileSync(join(repo, 'packages', 'core-rs', 'rust', 'src', 'js', 'LICENSE.V8.txt'), 'v8 bsd text');
    mkdirSync(join(repo, 'packages', 'core-rs', 'rust', 'vendor', 'zlib-rs-0.6.10'), { recursive: true });
    writeFileSync(join(repo, 'packages', 'core-rs', 'rust', 'vendor', 'zlib-rs-0.6.10', 'LICENSE'), 'zlib-rs text');
    mkdirSync(join(repo, 'packages', 'core-rs', 'rust', 'vendor', 'zune-jpeg-0.5.19'), { recursive: true });
    writeFileSync(join(repo, 'packages', 'core-rs', 'rust', 'vendor', 'zune-jpeg-0.5.19', 'LICENSE-ZLIB'), 'zune text');
    return { repo, dist: join(root, 'dist') };
  }
  const entries = [
    { name: 'alpha', version: '1.0.0', license: 'MIT', text: 'alpha text' },
    { name: '@sc/delta', version: '4.0.0', license: 'ISC', text: 'delta text' },
  ];

  it("writes the notices file with every entry's name, version, license and text, and copies LICENSE and the licenses NOTICE points to", () => {
    const { repo, dist } = fixture();
    writeAboutFiles(entries, repo, dist);
    const notices = readFileSync(join(dist, 'about', 'third-party-notices.txt'), 'utf8');
    for (const s of ['alpha', '1.0.0', 'MIT', 'alpha text', '@sc/delta', '4.0.0', 'ISC', 'delta text']) expect(notices).toContain(s);
    expect(notices).not.toContain(root);
    expect(readFileSync(join(dist, 'about', 'LICENSE'), 'utf8')).toBe('MIT text');
    expect(readFileSync(join(dist, 'about', 'LICENSE-lucide.txt'), 'utf8')).toBe('lucide isc text');
    expect(readFileSync(join(dist, 'about', 'LICENSE-llvm.txt'), 'utf8')).toBe('llvm apache text');
    expect(readFileSync(join(dist, 'about', 'LICENSE-v8.txt'), 'utf8')).toBe('v8 bsd text');
    expect(readFileSync(join(dist, 'about', 'LICENSE-zlib-rs.txt'), 'utf8')).toBe('zlib-rs text');
    expect(readFileSync(join(dist, 'about', 'LICENSE-zune.txt'), 'utf8')).toBe('zune text');
  });

  it("packages the guide's pictures beside it, by the paths it names them by", () => {
    const { repo, dist } = fixture();
    mkdirSync(join(repo, 'docs', 'pictures', 'first-ship'), { recursive: true });
    writeFileSync(join(repo, 'docs', 'getting-started.md'), '![The hull](pictures/first-ship/01-hull.webp)');
    writeFileSync(join(repo, 'docs', 'pictures', 'first-ship', '01-hull.webp'), 'webp');
    writeAboutFiles(entries, repo, dist);
    expect(readFileSync(join(dist, 'about', 'pictures', 'first-ship', '01-hull.webp'), 'utf8')).toBe('webp');
  });

  it("packages the guide's pages and the ones beside it, in the folders they have in docs", () => {
    const { repo, dist } = fixture();
    mkdirSync(join(repo, 'docs', 'guide'), { recursive: true });
    mkdirSync(join(repo, 'docs', 'pictures', 'guide'), { recursive: true });
    for (const page of ['guide/README.md', 'guide/doors.md', 'getting-started.md', 'building-guide.md', 'claude-pane.md', 'texturing.md', 'claude-tools.md']) writeFileSync(join(repo, 'docs', page), page);
    writeFileSync(join(repo, 'docs', 'pictures', 'guide', 'door.webp'), 'webp');
    writeAboutFiles(entries, repo, dist);
    expect(guidePages(join(dist, 'about')).map((p) => p.path)).toEqual(['guide/README.md', 'guide/doors.md', 'getting-started.md', 'building-guide.md', 'claude-pane.md', 'texturing.md']);
    expect(existsSync(join(dist, 'about', 'claude-tools.md'))).toBe(false);
    expect(readFileSync(join(dist, 'about', 'pictures', 'guide', 'door.webp'), 'utf8')).toBe('webp');
  });

  it('counts the components in the header, and points to NOTICE', () => {
    const { repo, dist } = fixture();
    writeAboutFiles(entries, repo, dist);
    const notices = readFileSync(join(dist, 'about', 'third-party-notices.txt'), 'utf8');
    expect(notices).toContain('NOTICE');
    expect(notices).toMatch(/the 2 components below/);
  });

  it('ships a NOTICE whose pointers name files that are in the package', () => {
    const { repo, dist } = fixture();
    writeAboutFiles(entries, repo, dist);
    const shipped = readFileSync(join(dist, 'about', 'NOTICE'), 'utf8');
    expect(shipped).not.toContain('packages/');
    expect(shipped).toContain('assets/fonts');
    expect(shipped).toContain('assets/textures');
    // Each numbered item's heading names the folder as it sits in the app's dist (the build copies them to
    // dist/assets/...): the headings are the rewrite's own, not copies of them.
    const headings = SHIPPED_POINTERS.filter(([from]) => /^\d+\. /.test(from));
    expect(headings.length).toBeGreaterThanOrEqual(7);
    for (const [from, to] of headings) {
      expect(shipped, to).toContain(to);
      expect(shipped, from).not.toContain(from);
    }
    // The models and their textures, counted in the folder they describe.
    const models = readdirSync(join(realRoot, 'packages', 'core-rs', 'assets', 'models'));
    const count = (re: RegExp): number => models.filter((f) => re.test(f)).length;
    expect(shipped.replace(/\s+/g, ' ')).toContain(`${count(/\.3ds[A-Z]$/)} models with their ${count(/\.(png|bmp)$/i)} textures`);
    expect(shipped).toContain('LICENSE-lucide.txt');
    expect(shipped).toContain('LICENSE-llvm.txt beside this file');
    expect(shipped).toContain('LICENSE-v8.txt beside this file');
    expect(shipped).toContain('LICENSE-zlib-rs.txt beside this file');
    expect(shipped).toContain('LICENSE-zune.txt beside this file');
    expect(shipped).toContain('Copyright 2014, the V8 project authors. All rights reserved.');
    expect(shipped).toContain('Paul Zimmermann and Alexei Sibidanov');
    // The repo's own NOTICE is left as it was.
    expect(readFileSync(join(repo, 'NOTICE'), 'utf8')).toContain('packages/core-rs/assets/fonts');
  });

  it('stops when NOTICE no longer holds a path the rewrite expects', () => {
    expect(() => shippedNotice('nothing here')).toThrow(/NOTICE/);
  });
});

describe('the build', () => {
  const app = join(__dirname, '..');
  it('every Vite config records its bundle, and the package unpacks the about folder', () => {
    for (const cfg of ['vite.main.config.ts', 'vite.preload.config.ts', 'vite.renderer.config.ts', 'vite.worker.config.ts']) {
      expect(readFileSync(join(app, cfg), 'utf8'), cfg).toMatch(/bundledPackages\(/);
    }
    const yml = readFileSync(join(app, 'electron-builder.yml'), 'utf8');
    expect(yml).toContain('- dist/about/**');
    const build = (JSON.parse(readFileSync(join(app, 'package.json'), 'utf8')) as { scripts: { build: string } }).scripts.build;
    // Nothing of an older build lingers, as the package takes the whole folder: it is cleared before the first Vite build.
    expect(build.slice(0, build.indexOf('vite build'))).toContain("rmSync('dist', {");
    expect(build.endsWith('tsx scripts/third-party-notices.ts')).toBe(true);
  });
});
