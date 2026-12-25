// SPDX-License-Identifier: MIT
// The cache of built modules (build/cache.mjs) never hands out a module of another source: a change to anything the
// fingerprint covers misses it, and so does a kept file that is no longer what was kept. local.mjs says the rest of what
// decides a build, and its texts are held here too.
import { cpSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, describe, expect, it } from 'vitest';
import { fingerprint, keep, outerConfigs, take } from '../build/cache.mjs';

const root = mkdtempSync(join(tmpdir(), 'core-rs-cache-'));
afterAll(() => rmSync(root, { recursive: true, force: true }));
const PKG = fileURLToPath(new URL('../', import.meta.url));

const FILES: Record<string, string> = {
  'Cargo.toml': '[profile.release]\nopt-level = 3\n', 'Cargo.lock': 'version = 4\n', '.cargo/config.toml': 'rustflags = []\n',
  'src/lib.rs': 'fn a() {}\n', 'src/deep/er/b.rs': 'fn b() {}\n', 'src/table.bin': '\0\r\n', 'vendor/z-1.0.0/src/lib.rs': 'fn z() {}\n',
};
let made = 0;
function build(): { crate: string; scripts: string[]; said: string[] } {
  const dir = join(root, String(made++));
  const crate = join(dir, 'rust');
  for (const [f, text] of Object.entries(FILES)) { mkdirSync(join(crate, f, '..'), { recursive: true }); writeFileSync(join(crate, f), text); }
  writeFileSync(join(dir, 'build.sh'), 'cargo build\n');
  return { crate, scripts: [join(dir, 'build.sh')], said: ['rustc 1.100.1', '--profile release --target wasm32', '/core', 'CARGO_INCREMENTAL=0'] };
}

describe('the cache of built modules', () => {
  it('gives the same fingerprint for the same build in another folder, whatever is in target', () => {
    const [a, b] = [build(), build()];
    mkdirSync(join(b.crate, 'target'));
    writeFileSync(join(b.crate, 'target', 'x.wasm'), 'x');
    expect(fingerprint(b)).toBe(fingerprint(a));
  });

  it('gives another for a change to each thing it covers', () => {
    const first = fingerprint(build());
    const changed = new Map<string, string>();
    const after = (what: string, f: (b: ReturnType<typeof build>) => void): void => { const b = build(); f(b); changed.set(what, fingerprint(b)); };
    for (const f of Object.keys(FILES)) after(`content of ${f}`, (b) => writeFileSync(join(b.crate, f), `${FILES[f]} `));
    after('a new file', (b) => writeFileSync(join(b.crate, 'build.rs'), ''));
    after('a file gone', (b) => rmSync(join(b.crate, 'src/table.bin')));
    after('a file renamed', (b) => renameSync(join(b.crate, 'src/lib.rs'), join(b.crate, 'src/main.rs')));
    after('a build script', (b) => writeFileSync(b.scripts[0]!, 'cargo build --release\n'));
    ['the compiler', 'the arguments', 'the path remaps', 'the environment'].forEach((what, i) => after(what, (b) => { b.said[i] += '1'; }));
    after('a config from outside', (b) => b.said.push('[profile.release]'));
    after('the same words cut elsewhere', (b) => { b.said = [b.said.join('')]; });
    expect(new Set([first, ...changed.values()]).size, [...changed.keys()].join(', ')).toBe(changed.size + 1);
  });

  it("takes the caching script itself into the fingerprint", async () => {
    const dir = join(root, 'script');
    mkdirSync(dir);
    cpSync(join(PKG, 'build/cache.mjs'), join(dir, 'cache.mjs'));
    writeFileSync(join(dir, 'other.mjs'), `${readFileSync(join(PKG, 'build/cache.mjs'), 'utf8')}\n// changed\n`);
    mkdirSync(join(dir, 'o'));
    renameSync(join(dir, 'other.mjs'), join(dir, 'o', 'cache.mjs'));
    const prints = await Promise.all(['cache.mjs', 'o/cache.mjs'].map(async (f) => ((await import(/* @vite-ignore */ `file://${join(dir, f).replace(/\\/g, '/').replace(/^(?=\w)/, '/')}`)) as { fingerprint: typeof fingerprint }).fingerprint(build())));
    expect(prints[0]).toBe(fingerprint(build()));
    expect(prints[1]).not.toBe(prints[0]);
  });

  it('reads the cargo configs of the folders above the crate and of cargo\'s home', () => {
    const b = build();
    const home = join(b.crate, '../home');
    const none = outerConfigs(b.crate, home).length;
    for (const d of [join(b.crate, '../.cargo'), home]) { mkdirSync(d); writeFileSync(join(d, 'config.toml'), d); }
    expect(outerConfigs(b.crate, home).length).toBe(none + 2);
  });

  it('gives back what was kept, only under its own fingerprint and only while its bytes are the kept ones', () => {
    const dir = join(root, 'kept');
    const [a, b] = ['a'.repeat(64), 'b'.repeat(64)];
    expect(take(dir, a)).toBeNull();
    keep(dir, a, Buffer.from('module a'));
    expect(take(dir, a)?.toString()).toBe('module a');
    expect(take(dir, b)).toBeNull();
    writeFileSync(join(dir, `${a}.wasm`), 'module x');
    expect(take(dir, a)).toBeNull();
    keep(dir, b, Buffer.from('module b'));
    rmSync(join(dir, `${b}.sha256`)); // a build that ended between the two files
    expect(take(dir, b)).toBeNull();
  });

  it('keeps no more than the number asked for', () => {
    const dir = join(root, 'most');
    for (const c of 'abcd') keep(dir, c.repeat(64), Buffer.from(c), 2);
    expect([...'abcd'].filter((c) => take(dir, c.repeat(64)))).toHaveLength(2);
  });

  it('is told by local.mjs of the compiler, its arguments, the environment and configs from outside', () => {
    const text = readFileSync(join(PKG, 'build/local.mjs'), 'utf8');
    const said = /said: \[([\s\S]*?)\n {2}\],/.exec(text)?.[1] ?? '';
    for (const what of ['compiler,', 'args.join', 'remaps.map', 'Object.keys(env)', 'outerConfigs(']) expect(said).toContain(what);
  });
});
