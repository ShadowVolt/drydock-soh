// SPDX-License-Identifier: MIT
// Builds the module on this machine with the same cargo build, flags and toolchain version as the box's (build.sh):
// Rust 1.100.1 from rustup, `--release --offline --locked` for wasm32-unknown-unknown, the target features from
// rust/.cargo/config.toml, and every path that could reach the module mapped to the fixed one the box's build has, so
// the bytes are the box's where the toolchains agree (README.md, "Building it").
// Usage: node packages/core-rs/build/local.mjs [--harness | --both] [--no-embed] [--out <file>] [--loop | --merge] [--fresh]
//   --harness   the harness module (the `harness` feature) into core-rs-harness.wasm; else the main one, core-rs.wasm
//   --both      both modules, side by side, then the bytes file
//   --no-embed  don't write src/core-rs.bytes.ts afterwards (build/embed.mjs)
//   --out       write the module to <file> instead, and embed nothing
//   --loop      with --out alone: built quickly, incrementally and with less optimizing (Cargo.toml's profile `loop`), to
//               be run once and never committed
//   --merge     with --out alone: the main module in a quarter of the time and somewhat slower (Cargo.toml's profile
//               `merge`), to try by SOH_CORE_WASM=<file> (src/where.ts) and never committed
//   --fresh     build even when a module of the same fingerprint is kept
// A module built from the same fingerprint before is taken from a cache (cache.mjs says what the fingerprint covers): the
// committed modules' is <the repository's git folder>/core-rs-cache, for every worktree; one built with --out is kept in this
// crate's target folder, so a run of mutants or loops never pushes out a module others use.
// cargo is $CARGO, else ~/.cargo/bin/cargo (rustup's; PATH is not used, as rustup's folder may not be on it).
import { execFileSync, spawn } from 'node:child_process';
import { readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';
import { fingerprint, keep, outerConfigs, take } from './cache.mjs';
import { scan, writers } from './scan.mjs';
import { BINARYEN_VERSION, findWasmOpt, optimizeWasm, WASM_OPT_FLAGS } from './wasm-opt.mjs';

const pkg = fileURLToPath(new URL('..', import.meta.url));
const crate = join(pkg, 'rust');
const harness = process.argv.includes('--harness');
if (process.argv.includes('--both')) {
  if (harness || process.argv.includes('--out') || process.argv.includes('--loop') || process.argv.includes('--merge')) throw new Error('local.mjs: --both goes with --no-embed and --fresh only');
  const rest = process.argv.includes('--fresh') ? ['--fresh'] : [];
  const codes = await Promise.all([[], ['--harness']].map((a) => new Promise((done) => {
    spawn(process.execPath, [fileURLToPath(import.meta.url), '--no-embed', ...a, ...rest], { stdio: 'inherit' }).on('exit', (c) => done(c ?? 1)).on('error', () => done(1));
  })));
  if (codes.some((c) => c !== 0)) process.exit(1);
  if (!process.argv.includes('--no-embed')) execFileSync(process.execPath, [join(pkg, 'build', 'embed.mjs')], { stdio: 'inherit' });
  process.exit(0);
}
const exe = process.platform === 'win32' ? '.exe' : '';
const cargo = process.env.CARGO ?? join(homedir(), '.cargo', 'bin', `cargo${exe}`);
const rustc = join(dirname(cargo), `rustc${exe}`);
const loop = process.argv.includes('--loop');
const merge = process.argv.includes('--merge');
const useWasmOpt = !loop && !merge && !harness && !process.argv.includes('--no-wasm-opt');
if ((loop || merge) && !process.argv.includes('--out')) throw new Error('local.mjs: --loop and --merge make no module to commit, so they need --out');
if (merge && (loop || harness)) throw new Error('local.mjs: --merge is the main module, without --loop or --harness');
const env = { ...process.env, SOURCE_DATE_EPOCH: '0', CARGO_INCREMENTAL: loop ? '1' : '0', CARGO_TARGET_DIR: join(crate, 'target') };
// Any of these would replace or add to config.toml's rustflags (cargo takes them over the config file's).
for (const k of ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_RUSTFLAGS', 'CARGO_TARGET_WASM32_UNKNOWN_UNKNOWN_RUSTFLAGS']) delete env[k];
// And these would change a profile, or put another compiler in this one's place.
for (const k of Object.keys(env)) if (/^(CARGO_(PROFILE|BUILD|TARGET|UNSTABLE)_|RUSTC)/i.test(k) && !/^CARGO_(TARGET_DIR|BUILD_JOBS)$/i.test(k)) delete env[k];
const run = (cmd, args) => execFileSync(cmd, args, { cwd: crate, env, encoding: 'utf8', stdio: ['ignore', 'pipe', 'inherit'] }).trim();

const compiler = `${run(rustc, ['-vV'])}\n${run(cargo, ['-vV'])}`;
console.log(compiler.split('\n')[0]);
const sysroot = run(rustc, ['--print', 'sysroot']);
const cargoHome = process.env.CARGO_HOME ?? join(homedir(), '.cargo');

// The paths the build can write into the module: the crate (its own files are passed as relative paths, vendored ones
// as absolute), cargo's home and the toolchain. Each maps to the box's fixed one (build.sh): /core, /cargo, /rustc. On
// Windows a path has backslashes after the mapped prefix too, so every folder of the crate is mapped on its own, as a
// relative and as an absolute path, to its form with forward slashes; rustc applies the last mapping that matches, so
// deeper folders come later.
const dirs = [];
const walk = (d) => {
  for (const n of readdirSync(d)) {
    const p = join(d, n);
    if (n !== 'target' && statSync(p).isDirectory()) { dirs.push(relative(crate, p)); walk(p); }
  }
};
walk(crate);
dirs.sort((a, b) => a.split(sep).length - b.split(sep).length || (a < b ? -1 : 1));
const remaps = [[crate, '/core'], [cargoHome, '/cargo'], [sysroot, '/rustc']];
if (sep === '\\') for (const d of dirs) remaps.push([d, `${d.split(sep).join('/')}/`], [join(crate, d), `/core/${d.split(sep).join('/')}/`]);
// TOML literal strings ('...') take backslashes as they are.
for (const [from] of remaps) if (from.includes("'")) throw new Error(`local.mjs: a path with a quote can't be mapped: ${from}`);
const flags = remaps.map(([from, to]) => `'--remap-path-prefix=${from}=${to}'`).join(',');
const profile = loop ? 'loop' : harness ? 'harness' : merge ? 'merge' : 'release';
// `cargo rustc --crate-type cdylib`, not `cargo build`: the crate is an rlib too, for the documentation's tests, and with
// that in the same build rustc compiles every public function of the crate, called or not (ten times the time).
const args = ['rustc', '-p', 'drydock_core', '--lib', '--crate-type', 'cdylib', '--profile', profile, '--offline', '--locked', '--target', 'wasm32-unknown-unknown'];
if (harness) args.push('--features', 'harness');

const name = harness ? 'core-rs-harness.wasm' : 'core-rs.wasm';
const outAt = process.argv.indexOf('--out');
const out = outAt >= 0 ? process.argv[outAt + 1] : null;
if (outAt >= 0 && !out) throw new Error('local.mjs: --out needs a file');

// The paths mapped are left out of the fingerprint, as no module may hold one (the check below); what each is mapped to
// is in it, and so are the standard library's files, by name and size (rustup could have been given others).
const std = join(sysroot, 'lib', 'rustlib', 'wasm32-unknown-unknown', 'lib');
const wasmOptBin = useWasmOpt ? findWasmOpt() : null;
const print = () => fingerprint({
  crate,
  scripts: [fileURLToPath(import.meta.url), ...(useWasmOpt ? [fileURLToPath(new URL('./wasm-opt.mjs', import.meta.url)), fileURLToPath(new URL('./scan.mjs', import.meta.url))] : [])],
  said: [
    compiler, readdirSync(std).sort().map((f) => `${f} ${statSync(join(std, f)).size}`).join('\n'),
    args.join(' '), remaps.map(([, to]) => to).join('\n'),
    Object.keys(env).filter((k) => /^(CARGO|RUST|SOURCE_DATE_EPOCH)/i.test(k) && !/^(CARGO|CARGO_HOME|CARGO_TARGET_DIR|CARGO_BUILD_JOBS)$/i.test(k)).sort().map((k) => `${k}=${env[k]}`).join('\n'),
    ...(useWasmOpt ? [`binaryen:${BINARYEN_VERSION}`, `wasm-opt:${WASM_OPT_FLAGS.join(' ')}`] : []),
    ...outerConfigs(crate, cargoHome),
  ],
});
const cache = out ? join(crate, 'target', 'core-rs-cache') : join(resolve(crate, run('git', ['rev-parse', '--git-common-dir'])), 'core-rs-cache');
const before = print();
let bytes = process.argv.includes('--fresh') ? null : take(cache, before);
const from = bytes ? `the cache (${before.slice(0, 12)})` : 'its source';
if (!bytes) {
  execFileSync(cargo, [...args, '--config', `target.wasm32-unknown-unknown.rustflags=[${flags}]`], { cwd: crate, env, stdio: 'inherit' });
  bytes = readFileSync(join(crate, 'target', 'wasm32-unknown-unknown', profile, 'drydock_core.wasm'));
  if (useWasmOpt && wasmOptBin) {
    const pre = writers(bytes);
    console.log(`running wasm-opt ${BINARYEN_VERSION} (${WASM_OPT_FLAGS.join(' ')})...`);
    const t0 = performance.now();
    bytes = optimizeWasm(bytes, { bin: wasmOptBin, noInlineIndices: pre.indices });
    console.log(`wasm-opt finished in ${Math.round(performance.now() - t0)} ms (${bytes.length} bytes)`);
  }
  // The account's folder name must never reach the module (nor any other path of this machine).
  // The box's home is /root, whose name alone is no account's and is a word the module has (a field's name); the path is looked for all the same.
  for (const word of [homedir() === '/root' ? '' : basename(homedir()), homedir(), crate]) {
    if (word && bytes.includes(Buffer.from(word))) throw new Error(`local.mjs: the module holds a path of this machine; not copied`);
  }
  // A source that changed while it was built made a module of neither the old nor the new one.
  if (print() === before) keep(cache, before, bytes, out ? 6 : 24);
  else console.warn('local.mjs: the source changed during the build, so the module is not kept in the cache; build again');
}
// A kept module too: it may be from before the scan.
console.log(scan(bytes, out ?? name));
writeFileSync(out ?? join(pkg, name), bytes);
console.log(`built ${out ?? name} from ${from}: ${bytes.length} bytes`);
if (!out && !process.argv.includes('--no-embed')) execFileSync(process.execPath, [join(pkg, 'build', 'embed.mjs')], { stdio: 'inherit' });
