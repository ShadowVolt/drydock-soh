// SPDX-License-Identifier: MIT
// Pinned, offline-first Binaryen `wasm-opt` runner for optimizing Drydock's release WASM module.
// Normal builds NEVER download anything: run `node packages/core-rs/build/wasm-opt.mjs install` once per machine.
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { homedir, tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const BINARYEN_VERSION = 'version_134.a';
export const WASM_OPT_FLAGS = Object.freeze([
  '-O3',
  '--enable-simd',
  '--enable-bulk-memory',
  '--enable-nontrapping-float-to-int',
  '--enable-sign-ext',
]);

export const BINARYEN_PINS = Object.freeze({
  'win32-x64': {
    archive: `binaryen-${BINARYEN_VERSION}-x86_64-windows.tar.gz`,
    archiveSha256: 'ef0abc38c2ff255e767709ee8796597bfb728f3eb5715eed9041b6398ac7ed16',
    exe: 'wasm-opt.exe',
    binSha256: '72a4c8c2afd96d82118b95d631bad14e9f78e47f44aac728b0e65f0db8739561',
  },
  'linux-x64': {
    archive: `binaryen-${BINARYEN_VERSION}-x86_64-linux.tar.gz`,
    archiveSha256: '1d36402f83ccef82f7d53ed5cc4a1f55b73b4e9e141e469397cdcdc33d46f6dd',
    exe: 'wasm-opt',
    binSha256: '125b4f8d52b69b4192275dd06aaac77f3dafe6503916af25994ba50fc3537ffa',
  },
});

const sha256 = (data) => createHash('sha256').update(data).digest('hex');

export function binaryenCacheDir(platform = process.platform, env = process.env) {
  if (platform === 'win32') {
    const base = env.LOCALAPPDATA ?? join(homedir(), 'AppData', 'Local');
    return join(base, 'drydock-binaryen', BINARYEN_VERSION);
  }
  const base = env.XDG_CACHE_HOME ?? join(homedir(), '.cache');
  return join(base, 'drydock-binaryen', BINARYEN_VERSION);
}

/** Locate the pinned `wasm-opt` binary (or `process.env.WASM_OPT`). Never accesses the network. */
export function findWasmOpt({ platform = process.platform, arch = process.arch, env = process.env } = {}) {
  if (env.WASM_OPT) {
    if (!existsSync(env.WASM_OPT)) throw new Error(`wasm-opt.mjs: WASM_OPT does not exist: ${env.WASM_OPT}`);
    return env.WASM_OPT;
  }
  const pin = BINARYEN_PINS[`${platform}-${arch}`];
  if (!pin) {
    throw new Error(`wasm-opt.mjs: no pinned Binaryen for ${platform}-${arch}; set WASM_OPT to a wasm-opt binary`);
  }
  const bin = join(binaryenCacheDir(platform, env), 'bin', pin.exe);
  if (!existsSync(bin)) {
    throw new Error(
      `wasm-opt.mjs: pinned Binaryen ${BINARYEN_VERSION} not found at ${bin}. ` +
      'Run `node packages/core-rs/build/wasm-opt.mjs install` once (or set WASM_OPT).',
    );
  }
  const actual = sha256(readFileSync(bin));
  if (actual !== pin.binSha256) {
    throw new Error(`wasm-opt.mjs: checksum mismatch for ${bin}: expected ${pin.binSha256}, got ${actual}`);
  }
  return bin;
}

/** Optimize a finished WASM module buffer with pinned Binaryen flags and optional `--no-inline` indices. */
export function optimizeWasm(bytes, { bin = findWasmOpt(), noInlineIndices = [] } = {}) {
  const dir = mkdtempSync(join(tmpdir(), 'drydock-wasm-opt-'));
  const input = join(dir, 'in.wasm');
  const output = join(dir, 'out.wasm');
  try {
    writeFileSync(input, bytes);
    const args = [...WASM_OPT_FLAGS];
    for (const idx of noInlineIndices) args.push(`--no-inline=${idx}`);
    args.push(input, '-o', output);
    execFileSync(bin, args, { stdio: 'inherit' });
    return readFileSync(output);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

async function install() {
  const key = `${process.platform}-${process.arch}`;
  const pin = BINARYEN_PINS[key];
  if (!pin) throw new Error(`wasm-opt.mjs: unsupported platform ${key}`);
  const dest = binaryenCacheDir();
  const bin = join(dest, 'bin', pin.exe);
  if (existsSync(bin) && sha256(readFileSync(bin)) === pin.binSha256) {
    console.log(`wasm-opt ${BINARYEN_VERSION} already installed and verified at ${bin}`);
    return;
  }
  const url = `https://github.com/WebAssembly/binaryen/releases/download/${BINARYEN_VERSION}/${pin.archive}`;
  console.log(`downloading ${url}`);
  const resp = await fetch(url);
  if (!resp.ok) throw new Error(`wasm-opt.mjs: download failed with HTTP ${resp.status}`);
  const archiveBytes = Buffer.from(await resp.arrayBuffer());
  const archiveHash = sha256(archiveBytes);
  if (archiveHash !== pin.archiveSha256) {
    throw new Error(`wasm-opt.mjs: archive checksum mismatch: expected ${pin.archiveSha256}, got ${archiveHash}`);
  }
  const tmp = mkdtempSync(join(tmpdir(), 'drydock-binaryen-install-'));
  try {
    const tarFile = join(tmp, pin.archive);
    writeFileSync(tarFile, archiveBytes);
    mkdirSync(dest, { recursive: true });
    execFileSync('tar', ['-xzf', tarFile, '--strip-components=1', '-C', dest], { stdio: 'inherit' });
    const actual = sha256(readFileSync(bin));
    if (actual !== pin.binSha256) {
      throw new Error(`wasm-opt.mjs: extracted binary checksum mismatch: expected ${pin.binSha256}, got ${actual}`);
    }
    console.log(`installed wasm-opt ${BINARYEN_VERSION} at ${bin} (sha256 ${actual})`);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const cmd = process.argv[2];
  if (cmd === 'install') {
    install().catch((e) => { console.error(e.message); process.exit(1); });
  } else if (cmd === 'path') {
    console.log(findWasmOpt());
  } else {
    console.error('usage: node packages/core-rs/build/wasm-opt.mjs <install|path>');
    process.exit(2);
  }
}
