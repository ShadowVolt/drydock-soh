// SPDX-License-Identifier: MIT
// Packs release/linux-unpacked into release/Drydock-<version>-linux.tar.gz using tar + pigz (falling back to gzip).
// electron-builder's built-in tar.gz target hardcodes single-threaded 7za -mx=9 (~10 min on ~500 MB); streaming tar | pigz
// finishes in ~2 s on multi-core build hosts while keeping the identical Drydock-<version>-linux/ archive layout.
import { spawn, spawnSync } from 'node:child_process';
import { createWriteStream, existsSync, readFileSync, renameSync, rmSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const APP = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const OUT = join(APP, 'release');
const UNPACKED = join(OUT, 'linux-unpacked');

function fail(msg) {
  console.error(`pack-linux-tarball: ${msg}`);
  process.exit(1);
}

if (process.platform !== 'linux') {
  fail(`expected linux, got ${process.platform}.`);
}
if (!existsSync(UNPACKED)) {
  fail(`${UNPACKED} is missing; run electron-builder first.`);
}

const pkg = JSON.parse(readFileSync(join(APP, 'package.json'), 'utf8'));
const version = pkg.version;
if (typeof version !== 'string' || !/^\d+\.\d+\.\d+(-[A-Za-z0-9.-]+)?$/.test(version)) {
  fail(`unexpected package.json version: ${String(version)}`);
}

const prefix = `Drydock-${version}-linux`;
const staged = join(OUT, prefix);
const outFile = join(OUT, `${prefix}.tar.gz`);
const tmpFile = `${outFile}.tmp`;

if (existsSync(staged)) {
  fail(`${staged} already exists; remove it before packing.`);
}

const hasPigz = spawnSync('pigz', ['--version'], { stdio: 'ignore' }).status === 0;
const compressor = hasPigz ? 'pigz' : 'gzip';

rmSync(tmpFile, { force: true });
rmSync(outFile, { force: true });

// Temporarily rename linux-unpacked -> Drydock-<version>-linux (O(1) on same filesystem) so tar writes the exact
// top-level prefix without --transform mangling internal symlink targets.
renameSync(UNPACKED, staged);
try {
  await new Promise((resolveDone, rejectDone) => {
    const tar = spawn('tar', ['--owner=0', '--group=0', '--numeric-owner', '-C', OUT, '-cf', '-', prefix], {
      stdio: ['ignore', 'pipe', 'inherit'],
    });
    const gz = spawn(compressor, ['-6', '-c'], {
      stdio: ['pipe', 'pipe', 'inherit'],
    });
    const out = createWriteStream(tmpFile);

    let settled = false;
    const abort = (err) => {
      if (settled) return;
      settled = true;
      tar.kill();
      gz.kill();
      out.destroy();
      rejectDone(err);
    };

    tar.on('error', abort);
    gz.on('error', abort);
    tar.stdout.on('error', abort);
    gz.stdin.on('error', abort);
    gz.stdout.on('error', abort);
    out.on('error', abort);

    tar.stdout.pipe(gz.stdin);
    gz.stdout.pipe(out);

    let tarCode = null;
    let gzCode = null;
    let outClosed = false;

    const checkDone = () => {
      if (settled || tarCode === null || gzCode === null || !outClosed) return;
      if (tarCode !== 0) return abort(new Error(`tar exited with code ${tarCode}`));
      if (gzCode !== 0) return abort(new Error(`${compressor} exited with code ${gzCode}`));
      settled = true;
      resolveDone();
    };

    tar.on('close', (code) => {
      tarCode = code ?? 1;
      checkDone();
    });
    gz.on('close', (code) => {
      gzCode = code ?? 1;
      checkDone();
    });
    out.on('close', () => {
      outClosed = true;
      checkDone();
    });
  });

  renameSync(tmpFile, outFile);
  console.log(`  • packed tar.gz (${compressor} -6)  file=release/${prefix}.tar.gz`);
} catch (err) {
  rmSync(tmpFile, { force: true });
  throw err;
} finally {
  if (existsSync(staged) && !existsSync(UNPACKED)) {
    renameSync(staged, UNPACKED);
  }
}
