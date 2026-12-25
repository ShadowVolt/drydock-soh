// SPDX-License-Identifier: MIT
// Built modules, kept by the fingerprint of everything that decides their bytes: a build whose fingerprint is kept is
// taken from there, and any other is made for real. local.mjs keeps its modules this way on this machine, and
// other scripts their own.
//
// A fingerprint covers:
//   - every file under rust/ by its path and its content, whatever its kind (the sources, Cargo.toml with the
//     profiles, Cargo.lock, .cargo/config.toml, the vendored crates), but for rust/target;
//   - the build scripts named by the caller, and this file;
//   - what the caller says of the rest, as text: the compiler, the arguments (target, profile, features, path remaps),
//     the environment and any cargo config from outside the crate.
// A kept module is given back only when its bytes still have the sha256 written when it was kept.
// By hand: node cache.mjs fingerprint <crate> <script>[,<script>...] <text>...
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, readdirSync, renameSync, rmSync, statSync, utimesSync, writeFileSync } from 'node:fs';
import { basename, dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const sha256 = (b) => createHash('sha256').update(b).digest('hex');

/** Every file under `dir` but rust/target's, by its path from there with forward slashes, sorted. */
function files(dir, at = '') {
  const out = [];
  for (const e of readdirSync(join(dir, at), { withFileTypes: true })) {
    const p = at ? `${at}/${e.name}` : e.name;
    if (p === 'target') continue;
    // A link's target can change with no file here changing, so none is followed.
    if (e.isDirectory()) out.push(...files(dir, p));
    else if (e.isFile()) out.push(p);
    else throw new Error(`cache.mjs: ${p} is neither a file nor a folder`);
  }
  return at ? out : out.sort((a, b) => (a < b ? -1 : 1));
}

/**
 * The fingerprint of a build of `crate` (the folder rust/) by `scripts` (files), where `said` (a list of texts) is
 * everything else that decides the result.
 */
export function fingerprint({ crate, scripts, said }) {
  const h = createHash('sha256');
  // Each piece with its length first, so no two lists of pieces read the same.
  const put = (...xs) => { for (const x of xs) { h.update(`${Buffer.byteLength(x)}:`); h.update(x); } };
  const list = files(crate);
  put('crate', String(list.length));
  for (const f of list) put(f, sha256(readFileSync(join(crate, f))));
  const all = [...scripts, fileURLToPath(import.meta.url)];
  put('scripts', String(all.length));
  for (const f of all) put(basename(f), sha256(readFileSync(f)));
  put('said', String(said.length), ...said);
  return h.digest('hex');
}

/** The module kept under a fingerprint, or null. One whose bytes are no longer what was kept is thrown away. */
export function take(dir, print) {
  const [file, sum] = [join(dir, `${print}.wasm`), join(dir, `${print}.sha256`)];
  let bytes, want;
  try {
    [bytes, want] = [readFileSync(file), readFileSync(sum, 'utf8')];
  } catch {
    return null;
  }
  if (sha256(bytes) !== want) {
    for (const f of [sum, file]) rmSync(f, { force: true });
    return null;
  }
  // The oldest used go first (keep, below).
  try { utimesSync(sum, new Date(), new Date()); } catch { /* another build is throwing it out: the bytes are read */ }
  return bytes;
}

/** Keeps a module under its fingerprint, and the `most` last used in all. The sum is written last: without it there is no module. */
export function keep(dir, print, bytes, most = 24) {
  mkdirSync(dir, { recursive: true });
  for (const [name, data] of [[`${print}.wasm`, bytes], [`${print}.sha256`, sha256(bytes)]]) {
    const tmp = join(dir, `${name}.${process.pid}.new`);
    writeFileSync(tmp, data);
    renameSync(tmp, join(dir, name));
  }
  const kept = readdirSync(dir).filter((f) => f.endsWith('.sha256')).map((f) => ({ f, at: statSync(join(dir, f), { throwIfNoEntry: false })?.mtimeMs ?? 0 }));
  for (const { f } of kept.sort((a, b) => b.at - a.at).slice(most)) for (const g of [f, f.replace(/sha256$/, 'wasm')]) rmSync(join(dir, g), { force: true });
}

/** The cargo configs outside the crate that a build in it would read too: those of the folders above it and of cargo's home. */
export function outerConfigs(crate, cargoHome) {
  const out = [];
  const add = (d) => { for (const n of ['config.toml', 'config']) { const f = join(d, n); if (existsSync(f)) out.push(readFileSync(f, 'utf8')); } };
  for (let d = dirname(crate); ; d = dirname(d)) {
    add(join(d, '.cargo'));
    if (dirname(d) === d) break;
  }
  add(cargoHome);
  return out;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1] && process.argv[2] === 'fingerprint') {
  const [crate, scripts, ...said] = process.argv.slice(3);
  console.log(fingerprint({ crate, scripts: scripts.split(','), said }));
}
