// SPDX-License-Identifier: MIT
// The crate's licenses (the plan's rule): every crate in the build's tree, our own and each vendored one, is under MIT,
// BSD or Apache, or Zlib, and is listed in rust/LICENSES.json with the license
// expression its own Cargo.toml gives. A crate under any other license, GPL and LGPL among them, fails here. The tree
// is rust/Cargo.lock; each crate in it but ours is vendored as rust/vendor/<name>-<version> (`cargo vendor
// --versioned-dirs`, see rust/.cargo/config.toml).
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const RUST = fileURLToPath(new URL('../rust/', import.meta.url));

/** The SPDX license ids a crate may be under (any one, where its expression offers a choice). */
export const ALLOWED = new Set(['MIT', 'MIT-0', 'Apache-2.0', 'BSD-2-Clause', 'BSD-3-Clause', '0BSD', 'Zlib']);

/** Whether an SPDX expression lets us use the crate under allowed licenses: OR takes any side, AND needs both. */
export function allowedExpression(expr: string): boolean {
  // Cargo's old form "MIT/Apache-2.0" means OR.
  const tokens = expr.replace(/\//g, ' OR ').match(/\(|\)|[^\s()]+/g) ?? [];
  let at = 0;
  const fail = (): never => { throw new Error(`not an SPDX expression: ${expr}`); };
  const atom = (): boolean => {
    const t = tokens[at++] ?? fail();
    if (t === '(') {
      const v = or();
      if (tokens[at++] !== ')') fail();
      return v;
    }
    if (t === ')' || t === 'OR' || t === 'AND' || t === 'WITH') fail();
    // An exception (Apache-2.0 WITH LLVM-exception) only adds permissions: the license before it decides.
    if (tokens[at] === 'WITH') { at++; if (!tokens[at++]) fail(); }
    return ALLOWED.has(t.replace(/\+$/, ''));
  };
  const and = (): boolean => { let v = atom(); while (tokens[at] === 'AND') { at++; v = atom() && v; } return v; };
  const or = (): boolean => { let v = and(); while (tokens[at] === 'OR') { at++; v = and() || v; } return v; };
  try {
    const v = or();
    return at === tokens.length && tokens.length > 0 && v;
  } catch {
    return false;
  }
}

interface Pkg { name: string; version: string; source?: string }

/** The [[package]] entries of a Cargo.lock. */
export function lockPackages(lock: string): Pkg[] {
  return lock.split(/^\[\[package\]\]\s*$/m).slice(1).map((block) => {
    const field = (k: string): string | undefined => new RegExp(`^${k}\\s*=\\s*"([^"]*)"`, 'm').exec(block)?.[1];
    const source = field('source');
    return { name: field('name') ?? '', version: field('version') ?? '', ...(source ? { source } : {}) };
  });
}

/** The [package] table's name, version and license of a Cargo.toml (license undefined when it gives only a license-file). */
export function manifestOf(toml: string): { name?: string; version?: string; license?: string } {
  const at = toml.search(/^\[package\]\s*$/m);
  if (at < 0) return {};
  const body = toml.slice(at).split(/\r?\n/).slice(1);
  const end = body.findIndex((l) => /^\s*\[/.test(l));
  const text = (end < 0 ? body : body.slice(0, end)).join('\n');
  const field = (k: string): string | undefined => new RegExp(`^${k}\\s*=\\s*"([^"]*)"`, 'm').exec(text)?.[1];
  const name = field('name');
  const version = field('version');
  const license = field('license');
  return { ...(name ? { name } : {}), ...(version ? { version } : {}), ...(license ? { license } : {}) };
}

export interface Tree {
  /** rust/Cargo.lock's text. */
  readonly lock: string;
  /** rust/Cargo.toml's text: the root crate. */
  readonly root: string;
  /** Workspace member crates declared in rust/Cargo.toml's [workspace] members, keyed by `${name}-${version}`. */
  readonly members?: ReadonlyMap<string, string | undefined>;
  /** rust/LICENSES.json, parsed. */
  readonly licenses: { readonly crates: readonly { name: string; version: string; license: string }[] };
  /** Each folder in rust/vendor by name, with its Cargo.toml's text (undefined when it has none). */
  readonly vendored: ReadonlyMap<string, string | undefined>;
}

/** The member directories listed in a root Cargo.toml's [workspace] table (excluding "."). */
export function workspaceMemberPaths(toml: string): string[] {
  const at = toml.search(/^\[workspace\]\s*$/m);
  if (at < 0) return [];
  const body = toml.slice(at).split(/\r?\n/).slice(1);
  const end = body.findIndex((l) => /^\s*\[/.test(l));
  const text = (end < 0 ? body : body.slice(0, end)).join('\n');
  const m = /^members\s*=\s*\[([\s\S]*?)\]/m.exec(text);
  if (!m) return [];
  return [...m[1]!.matchAll(/"([^"]+)"/g)].map((x) => x[1]!).filter((p) => p !== '.');
}

/** What is wrong with the tree's licenses, one line each; empty when nothing is. */
export function licenseProblems(t: Tree): string[] {
  const out: string[] = [];
  const root = manifestOf(t.root);
  const pkgs = lockPackages(t.lock);
  const rows = new Map<string, string>();
  for (const r of t.licenses.crates) {
    const k = `${r.name}-${r.version}`;
    if (rows.has(k)) out.push(`${k}: listed twice in LICENSES.json`);
    rows.set(k, r.license);
  }
  const inLock = new Set<string>();
  for (const p of pkgs) {
    const k = `${p.name}-${p.version}`;
    inLock.add(k);
    const isRoot = !p.source && p.name === root.name && p.version === root.version;
    const isMember = !p.source && !isRoot && Boolean(t.members?.has(k));
    let given: string | undefined;
    if (isRoot) given = root.license;
    else if (isMember) {
      const toml = t.members!.get(k);
      if (toml === undefined) out.push(`${k}: workspace member has no Cargo.toml`);
      else given = manifestOf(toml).license;
    } else if (!p.source) out.push(`${k}: a path crate other than the root, which this check doesn't cover`);
    else if (!t.vendored.has(k)) out.push(`${k}: in Cargo.lock but not vendored as vendor/${k}`);
    else if (t.vendored.get(k) === undefined) out.push(`${k}: vendor/${k} has no Cargo.toml`);
    else given = manifestOf(t.vendored.get(k)!).license;
    const listed = rows.get(k);
    if (listed === undefined) { out.push(`${k}: not in LICENSES.json`); continue; }
    if (given === undefined) { if (isRoot || (isMember && t.members!.get(k)) || t.vendored.get(k)) out.push(`${k}: its Cargo.toml gives no license expression`); continue; }
    if (listed !== given) out.push(`${k}: LICENSES.json says "${listed}", its Cargo.toml says "${given}"`);
    if (!allowedExpression(given)) out.push(`${k}: "${given}" is not MIT, BSD, Apache or Zlib`);
  }
  for (const k of rows.keys()) if (!inLock.has(k)) out.push(`${k}: in LICENSES.json but not in Cargo.lock`);
  for (const k of t.vendored.keys()) if (!inLock.has(k)) out.push(`${k}: vendored but not in Cargo.lock`);
  if (t.members) for (const k of t.members.keys()) if (!inLock.has(k)) out.push(`${k}: workspace member not in Cargo.lock`);
  return out;
}

/** The crate's tree as it is on disk. */
function tree(): Tree {
  const vendor = join(RUST, 'vendor');
  const vendored = new Map<string, string | undefined>();
  if (existsSync(vendor)) {
    for (const d of readdirSync(vendor, { withFileTypes: true })) {
      if (!d.isDirectory()) continue;
      const toml = join(vendor, d.name, 'Cargo.toml');
      vendored.set(d.name, existsSync(toml) ? readFileSync(toml, 'utf8') : undefined);
    }
  }
  const root = readFileSync(join(RUST, 'Cargo.toml'), 'utf8');
  const members = new Map<string, string | undefined>();
  for (const rel of workspaceMemberPaths(root)) {
    const tomlPath = join(RUST, rel, 'Cargo.toml');
    if (!existsSync(tomlPath)) {
      members.set(rel, undefined);
      continue;
    }
    const text = readFileSync(tomlPath, 'utf8');
    const m = manifestOf(text);
    members.set(`${m.name ?? rel}-${m.version ?? '0.0.0'}`, text);
  }
  return {
    lock: readFileSync(join(RUST, 'Cargo.lock'), 'utf8'),
    root,
    members,
    licenses: JSON.parse(readFileSync(join(RUST, 'LICENSES.json'), 'utf8')),
    vendored,
  };
}

describe('licenses', () => {
  it('every crate in LICENSES.json is MIT, BSD or Apache, and matches its vendored Cargo.toml', () => {
    const t = tree();
    expect(licenseProblems(t)).toEqual([]);
    // Our own crate is in it.
    expect(t.licenses.crates.some((c) => c.name === 'drydock_core' && c.license === 'MIT')).toBe(true);
    expect(lockPackages(t.lock).length).toBe(t.licenses.crates.length);
  });

  it('reads SPDX expressions as cargo writes them', () => {
    for (const ok of ['MIT', 'Apache-2.0', 'MIT OR Apache-2.0', 'MIT/Apache-2.0', 'Zlib', 'Zlib OR Apache-2.0 OR MIT', 'BSD-3-Clause',
      'Apache-2.0 WITH LLVM-exception', '(MIT OR Apache-2.0) AND BSD-2-Clause', 'MIT OR GPL-3.0', '0BSD', 'MIT-0']) {
      expect(allowedExpression(ok), ok).toBe(true);
    }
    for (const bad of ['GPL-3.0', 'LGPL-2.1-or-later', 'MIT AND GPL-2.0', 'LGPL-3.0 WITH LGPL-3.0-linking-exception', 'MPL-2.0', 'ISC',
      'Unicode-3.0', '', 'MIT OR', '(MIT', 'AND MIT', 'GPL-2.0+', 'MIT AND (GPL-2.0 OR LGPL-3.0)']) {
      expect(allowedExpression(bad), bad).toBe(false);
    }
  });

  it('finds a crate that is unlisted, mislisted, not allowed, not vendored or stray', () => {
    const lock = (...pkgs: string[]): string => `version = 4\n\n[[package]]\nname = "drydock_core"\nversion = "0.1.0"\n${pkgs.map((p) => {
      const [name, version] = p.split('@');
      return `\n[[package]]\nname = "${name}"\nversion = "${version}"\nsource = "registry+https://github.com/rust-lang/crates.io-index"\nchecksum = "00"\n`;
    }).join('')}`;
    const root = '[package]\nname = "drydock_core"\nversion = "0.1.0"\nlicense = "MIT"\n';
    const crate = (name: string, license?: string): string => `[package]\nname = "${name}"\nversion = "1.0.0"\n${license ? `license = "${license}"\n` : 'license-file = "LICENSE"\n'}\n[dependencies]\nlicense = "x"\n`;
    const good: Tree = {
      lock: lock('ryu-js@1.0.0', 'zlib-rs@1.0.0'),
      root,
      licenses: { crates: [{ name: 'drydock_core', version: '0.1.0', license: 'MIT' }, { name: 'ryu-js', version: '1.0.0', license: 'Apache-2.0 OR BSL-1.0' }, { name: 'zlib-rs', version: '1.0.0', license: 'Zlib' }] },
      vendored: new Map([['ryu-js-1.0.0', crate('ryu-js', 'Apache-2.0 OR BSL-1.0')], ['zlib-rs-1.0.0', crate('zlib-rs', 'Zlib')]]),
    };
    expect(licenseProblems(good)).toEqual([]);
    const gpl: Tree = { ...good, licenses: { crates: [...good.licenses.crates.slice(0, 2), { name: 'zlib-rs', version: '1.0.0', license: 'GPL-3.0' }] }, vendored: new Map([...good.vendored, ['zlib-rs-1.0.0', crate('zlib-rs', 'GPL-3.0')]]) };
    expect(licenseProblems(gpl)).toEqual(['zlib-rs-1.0.0: "GPL-3.0" is not MIT, BSD, Apache or Zlib']);
    const mislisted: Tree = { ...good, licenses: { crates: [...good.licenses.crates.slice(0, 2), { name: 'zlib-rs', version: '1.0.0', license: 'MIT' }] } };
    expect(licenseProblems(mislisted)).toEqual(['zlib-rs-1.0.0: LICENSES.json says "MIT", its Cargo.toml says "Zlib"']);
    const unlisted: Tree = { ...good, licenses: { crates: good.licenses.crates.slice(0, 2) } };
    expect(licenseProblems(unlisted)).toEqual(['zlib-rs-1.0.0: not in LICENSES.json']);
    const unvendored: Tree = { ...good, vendored: new Map([...good.vendored].slice(0, 1)) };
    expect(licenseProblems(unvendored)).toEqual(['zlib-rs-1.0.0: in Cargo.lock but not vendored as vendor/zlib-rs-1.0.0']);
    const stray: Tree = { ...good, vendored: new Map([...good.vendored, ['extra-2.0.0', crate('extra', 'MIT')]]) };
    expect(licenseProblems(stray)).toEqual(['extra-2.0.0: vendored but not in Cargo.lock']);
    const extraRow: Tree = { ...good, licenses: { crates: [...good.licenses.crates, { name: 'gone', version: '1.0.0', license: 'MIT' }] } };
    expect(licenseProblems(extraRow)).toEqual(['gone-1.0.0: in LICENSES.json but not in Cargo.lock']);
    const fileOnly: Tree = { ...good, vendored: new Map([...good.vendored, ['zlib-rs-1.0.0', crate('zlib-rs')]]) };
    expect(licenseProblems(fileOnly)).toEqual(['zlib-rs-1.0.0: its Cargo.toml gives no license expression']);
    const gplRoot: Tree = { ...good, root: root.replace('"MIT"', '"GPL-2.0"'), licenses: { crates: [{ name: 'drydock_core', version: '0.1.0', license: 'GPL-2.0' }, ...good.licenses.crates.slice(1)] } };
    expect(licenseProblems(gplRoot)).toEqual(['drydock_core-0.1.0: "GPL-2.0" is not MIT, BSD, Apache or Zlib']);
    // A crate added by path (no `source` in Cargo.lock) is not the root, even when its row copies the root's license:
    // its own license is never read, so the check refuses it rather than pass it on the root's word.
    const pathCrate = `\n[[package]]\nname = "local-geo"\nversion = "0.2.0"\ndependencies = []\n`;
    const withPath: Tree = { ...good, lock: good.lock + pathCrate, licenses: { crates: [...good.licenses.crates, { name: 'local-geo', version: '0.2.0', license: 'MIT' }] } };
    expect(licenseProblems(withPath)).toEqual(["local-geo-0.2.0: a path crate other than the root, which this check doesn't cover"]);
    // The root's name with another version is not the root either.
    const rootNamed = `\n[[package]]\nname = "drydock_core"\nversion = "0.9.0"\n`;
    const twin: Tree = { ...good, lock: good.lock + rootNamed, licenses: { crates: [...good.licenses.crates, { name: 'drydock_core', version: '0.9.0', license: 'MIT' }] } };
    expect(licenseProblems(twin)).toEqual(["drydock_core-0.9.0: a path crate other than the root, which this check doesn't cover"]);
    // Workspace members declared in root Cargo.toml are checked against their own manifests and LICENSES.json.
    const memberLock = `\n[[package]]\nname = "drydock_js"\nversion = "0.1.0"\n`;
    const withMemberOk: Tree = {
      ...good,
      lock: good.lock + memberLock,
      members: new Map([['drydock_js-0.1.0', crate('drydock_js', 'MIT')]]),
      licenses: { crates: [...good.licenses.crates, { name: 'drydock_js', version: '0.1.0', license: 'MIT' }] },
    };
    expect(licenseProblems(withMemberOk)).toEqual([]);
    const withMemberGpl: Tree = {
      ...withMemberOk,
      members: new Map([['drydock_js-0.1.0', crate('drydock_js', 'GPL-3.0')]]),
      licenses: { crates: [...good.licenses.crates, { name: 'drydock_js', version: '0.1.0', license: 'GPL-3.0' }] },
    };
    expect(licenseProblems(withMemberGpl)).toEqual(['drydock_js-0.1.0: "GPL-3.0" is not MIT, BSD, Apache or Zlib']);
    const withMemberMislisted: Tree = {
      ...withMemberOk,
      members: new Map([['drydock_js-0.1.0', crate('drydock_js', 'Apache-2.0')]]),
    };
    expect(licenseProblems(withMemberMislisted)).toEqual(['drydock_js-0.1.0: LICENSES.json says "MIT", its Cargo.toml says "Apache-2.0"']);
  });
});

/** Every file under a folder, as paths relative to it with forward slashes. */
function filesUnder(dir: string, base = dir): string[] {
  return readdirSync(dir, { withFileTypes: true }).flatMap((d) => (d.isDirectory() ? filesUnder(join(dir, d.name), base) : [join(dir, d.name).slice(base.length + 1).replace(/\\/g, '/')]));
}

/** What is wrong with the notices of the code that follows V8's source (NOTICE item 12), one line each. */
export function v8NoticeProblems(files: ReadonlyMap<string, string>, notice: string, v8License: string): string[] {
  const out: string[] = [];
  if (!/^Copyright 2014, the V8 project authors\. All rights reserved\./m.test(v8License)) out.push('LICENSE.V8.txt does not hold V8\'s copyright line');
  const quote = v8License.slice(v8License.indexOf('Copyright 2014, the V8 project authors.')).trim().replace(/\s+/g, ' ');
  if (!notice.replace(/\s+/g, ' ').includes(quote)) out.push('NOTICE does not quote V8\'s license in full');
  const item1 = /^1\. MIT[^]*?\n\n   (Everything not listed under [^.]*\.)/m.exec(notice)?.[1] ?? '';
  for (const n of ['2', '9', '10', '11', '12', '13', '14']) if (!new RegExp(`\\b${n}\\b`).test(item1)) out.push(`NOTICE item 1 leaves out item ${n}`);
  for (const [file, text] of files) {
    // A file that names V8's source files follows them.
    if (!/src\/(builtins|numbers)\/\w+\.(tq|cc)/.test(text)) continue;
    const spdx = /^\/\/ SPDX-License-Identifier: (.*)$/m.exec(text)?.[1] ?? '';
    if (!/\bBSD-3-Clause\b/.test(spdx)) out.push(`${file}: follows V8's source but its SPDX header is "${spdx}"`);
    if (!text.includes('the V8 project authors')) out.push(`${file}: follows V8's source but does not carry V8's copyright`);
    if (!notice.includes(file)) out.push(`${file}: NOTICE item 12 does not name it`);
  }
  return out;
}

describe('V8 notices', () => {
  const JS = join(RUST, 'src', 'js');
  const read = (): { files: Map<string, string>; notice: string; v8: string } => ({
    files: new Map(filesUnder(JS).filter((f) => f.endsWith('.rs')).map((f) => [f, readFileSync(join(JS, f), 'utf8')])),
    notice: readFileSync(join(RUST, '..', '..', '..', 'NOTICE'), 'utf8'),
    v8: readFileSync(join(JS, 'LICENSE.V8.txt'), 'utf8'),
  });

  it('the files that follow V8 carry its copyright and BSD-3-Clause, and NOTICE names them and quotes the license', () => {
    const { files, notice, v8 } = read();
    expect([...files.keys()].filter((f) => /V8's builtin|DoubleToRadixCString/.test(files.get(f)!)).sort()).toEqual(['jsmath.rs', 'jsnum.rs']);
    expect(v8NoticeProblems(files, notice, v8)).toEqual([]);
  });

  it('finds a V8-derived file with the wrong header, a missing copyright, or no NOTICE entry, and a short item 1', () => {
    const { files, notice, v8 } = read();
    const swap = (f: string, from: string | RegExp, to: string): ReadonlyMap<string, string> => new Map(files).set(f, files.get(f)!.replace(from, to));
    expect(v8NoticeProblems(swap('jsmath.rs', 'AND BSD-3-Clause', ''), notice, v8)).toEqual([expect.stringContaining('jsmath.rs: follows V8')]);
    expect(v8NoticeProblems(swap('jsnum.rs', /the V8 project authors/g, 'someone'), notice, v8)).toEqual([expect.stringContaining('does not carry V8')]);
    expect(v8NoticeProblems(files, notice.replaceAll('jsnum.rs', 'x.rs'), v8)).toEqual(['jsnum.rs: NOTICE item 12 does not name it']);
    expect(v8NoticeProblems(files, notice.replace('10, 11, 12', '10, 12'), v8)).toEqual(['NOTICE item 1 leaves out item 11']);
    expect(v8NoticeProblems(files, notice.replace('10, 11, 12', '10, 11'), v8)).toEqual(['NOTICE item 1 leaves out item 12']);
    expect(v8NoticeProblems(files, notice.replaceAll('Copyright 2014, the V8 project authors. All rights reserved.', ''), v8)).toEqual(['NOTICE does not quote V8\'s license in full']);
  });
});
