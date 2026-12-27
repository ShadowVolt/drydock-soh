// SPDX-License-Identifier: MIT
// The build's last step (package.json "build", run with tsx): merges the lists each bundle recorded in dist/licenses
// (vite-licenses.ts), reads every package's license text from the installed package, and writes
// dist/about/third-party-notices.txt with the app's own LICENSE and NOTICE beside it. The About window (Help › About
// Drydock) reads these. Nothing is downloaded: a package with no license text stops the build, so none ships unlisted.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { BESIDE_THE_GUIDE } from '../src/main/guide-pages';

export interface NoticeEntry {
  name: string;
  version: string;
  license: string;
  text: string;
}

/** A license file by name: LICENSE, LICENCE, COPYING or NOTICE, with an optional suffix ("-MIT", ".md", ".txt"); not source files. */
const LICENSE_FILE = /^(licen[sc]e|copying|notice)([.-][^.]*)*$/i;
const SOURCE_EXT = /\.(c?js|mjs|ts|json|d\.ts)$/i;
const ELECTRON_POINTER = "Electron's builds include Chromium and other components under their own licenses, listed in LICENSES.chromium.html beside the app.";

/**
 * The licenses we have accepted for bundled packages. Every listed package's license (each alternative of an OR, each
 * part of an AND) must be one of these: anything else, GPL and UNKNOWN included, stops the build until it is decided.
 */
export const ACCEPTED_LICENSES: ReadonlySet<string> = new Set(['MIT', 'BSD-3-Clause', 'ISC']);

/** True when every license named in an SPDX-style expression is accepted. */
function accepted(license: string): boolean {
  const names = license.split(/\s+(?:OR|AND)\s+|[()]/).map((s) => s.trim()).filter((s) => s.length > 0);
  return names.length > 0 && names.every((n) => ACCEPTED_LICENSES.has(n));
}

/**
 * What ships without being in any bundle's list: node-pty goes into the package as it is (electron-builder.yml), and its
 * native files are compiled with node-addon-api's headers. xterm.js and its addons are in the Claude pane's bundle; named
 * here too, a build that lost that list stops instead of shipping them unnamed.
 */
const SHIPPED_ANYWAY: readonly string[] = ['node-pty', 'node-addon-api', '@xterm/xterm', '@xterm/addon-fit'];

interface Listed {
  name: string;
  version: string;
  folder: string;
}

function licenseField(json: { license?: unknown; licenses?: unknown }): string {
  const one = (v: unknown): string | null => (typeof v === 'string' ? v : v && typeof v === 'object' && typeof (v as { type?: unknown }).type === 'string' ? (v as { type: string }).type : null);
  const single = one(json.license);
  if (single) return single;
  if (Array.isArray(json.licenses)) {
    const all = json.licenses.map(one).filter((s): s is string => s !== null);
    if (all.length > 0) return all.join(' OR ');
  }
  return 'UNKNOWN';
}

/** The package's license texts, each file under its own heading when there are several; '' when it holds none. */
function licenseText(dir: string): string {
  const files = readdirSync(dir)
    .filter((f) => LICENSE_FILE.test(f) && !SOURCE_EXT.test(f) && statSync(join(dir, f)).isFile())
    .sort((a, b) => Number(/^notice/i.test(a)) - Number(/^notice/i.test(b)) || a.localeCompare(b));
  const parts = files.map((f) => readFileSync(join(dir, f), 'utf8').trim()).filter((t) => t.length > 0);
  return parts.join('\n\n');
}

/** Merges the lists, reads each package's license field and its LICENSE, LICENCE, COPYING or NOTICE files, adds Electron's (its LICENSE and a line pointing to LICENSES.chromium.html beside the app) and those of `alsoShipped` that no list has; throws naming any package with no license text. */
export function collectNotices(lists: readonly string[], nodeModules: string, alsoShipped: readonly string[] = []): NoticeEntry[] {
  const wanted = new Map<string, Listed>();
  for (const file of lists) {
    const { packages } = JSON.parse(readFileSync(file, 'utf8')) as { packages: Listed[] };
    for (const p of packages) {
      if (p.name.startsWith('@drydock-soh/')) continue;
      wanted.set(`${p.name}@${p.version}\0${p.folder}`, p);
    }
  }
  const listed = new Set([...wanted.values()].map((p) => p.name));
  for (const name of alsoShipped) if (!listed.has(name)) wanted.set(name, { name, version: '', folder: name });
  wanted.set('electron', { name: 'electron', version: '', folder: 'electron' });
  const entries: NoticeEntry[] = [];
  const missing: string[] = [];
  const refused: string[] = [];
  for (const p of wanted.values()) {
    const dir = join(nodeModules, p.folder);
    const pj = join(dir, 'package.json');
    if (!existsSync(pj)) {
      missing.push(`${p.name}@${p.version} (not installed at ${p.folder})`);
      continue;
    }
    const json = JSON.parse(readFileSync(pj, 'utf8')) as { version?: string; license?: unknown; licenses?: unknown };
    const version = p.version || json.version || 'unknown';
    let text = licenseText(dir);
    if (text === '') {
      missing.push(`${p.name}@${version}`);
      continue;
    }
    if (p.name === 'electron') text = `${text}\n\n${ELECTRON_POINTER}`;
    const license = licenseField(json);
    if (!accepted(license)) refused.push(`${p.name}@${version} (${license})`);
    entries.push({ name: p.name, version, license, text });
  }
  if (refused.length > 0) throw new Error(`third-party-notices: license not accepted for ${refused.join(', ')}; accepted: ${[...ACCEPTED_LICENSES].join(', ')}`);
  if (missing.length > 0) throw new Error(`third-party-notices: no license text for ${missing.join(', ')}; a bundled package must ship its license`);
  return entries.sort((a, b) => a.name.localeCompare(b.name) || a.version.localeCompare(b.version));
}

/**
 * The pointers in NOTICE, and what each reads as in the packaged app: the repo's folders aren't in the package, so the
 * shipped copy names where the files sit, relative to the folder holding about/ (the app's dist folder). Order matters:
 * the longer text goes first.
 */
export const SHIPPED_POINTERS: ReadonlyArray<readonly [string, string]> = [
  ['2. Shores of Hazeron License (parts of the core and of the app)', "2. Shores of Hazeron License (parts of the app's core module and scripts)"],
  // The folders of the source, which aren't in the package: what is made of them is.
  [' Such files are in\n\n     packages/core-rs/rust/src: build, checks, figure, format, geometry, import,\n       interior, knowledge, model, preview, render and texture (and so in the\n       module built from them, core-rs.wasm)\n     packages/core-rs/test/api\n     packages/tools/src/cli\n     packages/app/src/worker/sky and packages/app/src/renderer (the sky and the\n       light of Preview)\n\n   and each of them says so in a comment at its top:',
    ' Such code is\n   compiled into the app\'s core module (core-rs.wasm) and its scripts, and each\n   source file of it says so in a comment at its top:'],
  ['format/payload_v2.rs in\n   packages/core-rs/rust/src, with their tests in packages/core-rs/test/api)', "format/payload_v2.rs, compiled into\n   the app's core module)"],
  ['4. SIL Open Font License 1.1 (packages/core-rs/assets/fonts)', '4. SIL Open Font License 1.1 (assets/fonts)'],
  ['5. Library textures 0 to 128 (packages/core-rs/assets/textures)', '5. Library textures 0 to 128 (assets/textures)'],
  ["6. The game's own pictures (packages/core-rs/assets/pictures)", "6. The game's own pictures (assets/pictures)"],
  ["7. The game's design models (packages/core-rs/assets/models)", "7. The game's design models (assets/models)"],
  ['   (packages/core-rs/assets/bodies): 2033', '   (assets/bodies): 2033'],
  ['   (packages/app/src/worker/sky/pictures), from the same repository\n   (OpenShoresMain@063e763), are bundled under the same terms, with the\n   LICENSE and a README beside them.', '   from the same repository (OpenShoresMain@063e763) are compiled into the app\n   under the same terms (assets/pictures/LICENSE).'],
  ['land.rs, land_look.rs,\n   weather.rs and cloud_noise.rs in packages/core-rs/rust/src/preview, and\n   ground-look.ts, far-stage.ts, air-look.ts, clouds.ts, cloud-look.ts and\n   flying-look.ts in packages/app/src/renderer/preview.', 'they are\n   compiled into the app\'s core module and its scripts.'],
  ["15. CC0 1.0: Drydock's furniture set (packages/core-rs/assets/furniture)", "15. CC0 1.0: Drydock's furniture set (assets/furniture)"],
  ['8. Lucide icons, ISC licence (packages/app/src/renderer/icons)', '8. Lucide icons, ISC licence (compiled into the app)'],
  ['copied as SVG text into\n   index.ts there (only the line breaks differ)', 'copied as SVG text (only the line breaks differ)'],
  ['verbatim from packages/core-rs/assets/fonts/Inter-OFL.txt', 'verbatim from assets/fonts/Inter-OFL.txt'],
  ['beside them in LICENSE-lucide.txt:', 'in LICENSE-lucide.txt beside this file:'],
  ['11. Correctly rounded math functions (packages/core-rs/rust/src/js/jsmath)', "11. Correctly rounded math functions (compiled into the app's core module)"],
  ['quoted in full in jsmath/LICENSE.LLVM.txt', 'quoted in full in LICENSE-llvm.txt beside this file'],
  ['(c) 2026 eth100tx) jsmath/atan2.rs keeps in full.', "(c) 2026 eth100tx) the core module's source keeps in full. Its permission\n     notice is the MIT license's text, as in LICENSE beside this file."],
  ['12. BSD-3-Clause: V8 (packages/core-rs/rust/src/js)', "12. BSD-3-Clause: V8 (compiled into the app's core module)"],
  ['kept unchanged in\n   packages/core-rs/rust/src/js/LICENSE.V8.txt and quoted at the end of this\n   file:', 'kept unchanged in\n   LICENSE-v8.txt beside this file and quoted at the end of this file:'],
  ['Each of the two\n   files says so in a comment at its top, and its SPDX header reads', 'Each of the two\n   source files says so in a comment at its top, and its SPDX header reads'],
  ['(kept whole as\npackages/core-rs/rust/src/js/LICENSE.V8.txt)', '(kept whole as\nLICENSE-v8.txt beside this file)'],
  ['13. zlib License: zlib-rs (packages/core-rs/rust/vendor/zlib-rs-0.6.10)', "13. zlib License: zlib-rs (compiled into the app's core module)"],
  ['Its license file is kept beside its source:', 'Its license file is LICENSE-zlib-rs.txt beside this file:'],
  ['16. zlib License: zune-jpeg and zune-core\n   (packages/core-rs/rust/vendor/zune-jpeg-0.5.19 and zune-core-0.5.6)', "16. zlib License: zune-jpeg and zune-core (compiled into the app's core\n   module)"],
  ['The license files are kept beside their source:', 'The license file is LICENSE-zune.txt beside this file:'],
];

/** NOTICE as the package ships it: its repo paths replaced by where the files sit in the packaged app. Throws when a pointer it expects is gone. */
export function shippedNotice(text: string): string {
  let out = text;
  for (const [from, to] of SHIPPED_POINTERS) {
    if (!out.includes(from)) throw new Error(`third-party-notices: NOTICE no longer holds "${from}"; update SHIPPED_POINTERS`);
    out = out.replace(from, to);
  }
  const note = 'This copy is for the packaged app. Folders named below sit beside the about folder that holds this file.\n\n';
  return note + out;
}

/** Writes dist/about/third-party-notices.txt and copies LICENSE, NOTICE, LICENSE-lucide.txt, LICENSE-llvm.txt, LICENSE-v8.txt, LICENSE-zlib-rs.txt and LICENSE-zune.txt into dist/about. */
export function writeAboutFiles(entries: readonly NoticeEntry[], repoRoot: string, dist: string): void {
  const about = join(dist, 'about');
  mkdirSync(about, { recursive: true });
  const rule = '='.repeat(72);
  const body = entries.map((e) => `${rule}\n${e.name} ${e.version}\nLicense: ${e.license}\n${rule}\n\n${e.text}\n`).join('\n');
  const head = `Third-party notices\n\nThe app includes the ${entries.length} components below, each with its license (Electron is the app's runtime). The fonts, library textures, icons and ported Shores of Hazeron code are covered in NOTICE, beside this file.\n\n`;
  writeFileSync(join(about, 'third-party-notices.txt'), `${head}${body}`);
  cpSync(join(repoRoot, 'LICENSE'), join(about, 'LICENSE'));
  // The guide, for Help › Guide and Getting-Started Guide (main/guide-pages.ts), in the folders it has in docs/, so that
  // its links and pictures name the same files here.
  const docs = join(repoRoot, 'docs');
  for (const page of BESIDE_THE_GUIDE) if (existsSync(join(docs, page))) cpSync(join(docs, page), join(about, page));
  const wiki = join(docs, 'guide');
  if (existsSync(wiki)) for (const f of readdirSync(wiki)) if (f.endsWith('.md')) cpSync(join(wiki, f), join(about, 'guide', f));
  for (const folder of ['first-ship', 'guide']) {
    const pictures = join(docs, 'pictures', folder);
    if (existsSync(pictures)) cpSync(pictures, join(about, 'pictures', folder), { recursive: true });
  }
  writeFileSync(join(about, 'NOTICE'), shippedNotice(readFileSync(join(repoRoot, 'NOTICE'), 'utf8')));
  // Lucide's and Feather's permission texts, which NOTICE says are kept beside it.
  cpSync(join(repoRoot, 'packages', 'app', 'src', 'renderer', 'icons', 'LICENSE-lucide.txt'), join(about, 'LICENSE-lucide.txt'));
  // The LLVM Project's license, for the core module's math functions (NOTICE item 11).
  cpSync(join(repoRoot, 'packages', 'core-rs', 'rust', 'src', 'js', 'jsmath', 'LICENSE.LLVM.txt'), join(about, 'LICENSE-llvm.txt'));
  // V8's license, for the core module's hypot and toString(radix) (NOTICE item 12).
  cpSync(join(repoRoot, 'packages', 'core-rs', 'rust', 'src', 'js', 'LICENSE.V8.txt'), join(about, 'LICENSE-v8.txt'));
  // zlib-rs's license, for the core module's packing of .SoH files (NOTICE item 13).
  cpSync(join(repoRoot, 'packages', 'core-rs', 'rust', 'vendor', 'zlib-rs-0.6.10', 'LICENSE'), join(about, 'LICENSE-zlib-rs.txt'));
  // zune-jpeg's license, the same as its zune-core's, for the core module's reading of JPEG pictures (NOTICE item 16).
  cpSync(join(repoRoot, 'packages', 'core-rs', 'rust', 'vendor', 'zune-jpeg-0.5.19', 'LICENSE-ZLIB'), join(about, 'LICENSE-zune.txt'));
}

/** The whole step for the app in `appDir`: its dist/licenses lists, the repo's node_modules, its dist. */
export function writeNotices(appDir: string): NoticeEntry[] {
  const dir = join(appDir, 'dist', 'licenses');
  const lists = readdirSync(dir).filter((f) => f.endsWith('.json')).map((f) => join(dir, f));
  if (lists.length === 0) throw new Error('third-party-notices: dist/licenses holds no lists; the Vite builds record them');
  const repoRoot = join(appDir, '..', '..');
  const entries = collectNotices(lists, join(repoRoot, 'node_modules'), SHIPPED_ANYWAY);
  writeAboutFiles(entries, repoRoot, join(appDir, 'dist'));
  return entries;
}

// Run as a script (tsx scripts/third-party-notices.ts); a test imports it and runs nothing.
if (/third-party-notices\.ts$/.test(process.argv[1] ?? '')) {
  const entries = writeNotices(join(dirname(fileURLToPath(import.meta.url)), '..'));
  console.log(`third-party notices: ${entries.length} packages`);
}
