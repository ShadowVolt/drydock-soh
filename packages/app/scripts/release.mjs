// SPDX-License-Identifier: MIT
// Makes the files of a release in release/: the packages, SHA256SUMS, latest.json (src/main/update.ts Latest) and their
// signatures. It uploads nothing and publishes nothing; that is the owner's to do. The key is a file outside every
// repository, whose path is given.
//
//   node scripts/release.mjs package              the packages of this system (npm run dist:win or dist:linux)
//   node scripts/release.mjs files --key <file>   the other files, for the version in package.json and what is in release/
//   node scripts/release.mjs new-key --to <file>  the owner's own step: a new key there, and the line for update.ts UPDATE_KEY
//
// The Linux packages are built on another machine: they are copied into release/ before `files`, which signs all at once.
// `package` writes down what it built beside the packages (packaged-<system>.json), which is copied along: `files` signs no
// package that isn't of this commit, or that has another update address or key than the source here. Such an app could
// never update itself, and nothing could mend that once people have it. --try (with `files`) allows an address on this very
// PC, for a try from one build to the next.
import { spawnSync } from 'node:child_process';
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from 'node:crypto';
import { createReadStream, existsSync, lstatSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, relative, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const APP = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const ROOT = resolve(APP, '..', '..');
const OUT = join(APP, 'release');

/** Ends the script with a plain sentence. */
function refuse(why) {
  console.error(`release: ${why}`);
  process.exit(1);
}

function option(name) {
  const i = process.argv.indexOf(name);
  const v = i < 0 ? undefined : process.argv[i + 1];
  if (!v || v.startsWith('--')) refuse(`${name} <file> is missing.`);
  return resolve(v);
}

/** The version in package.json, by the updater's own rule, read from there so that the two can't differ. */
function version() {
  const rule = /^const VERSION = \/(.+)\/;/m.exec(updater());
  if (!rule) refuse('src/main/update.ts has no line for VERSION that this script can read.');
  const v = JSON.parse(readFileSync(join(APP, 'package.json'), 'utf8')).version;
  if (typeof v !== 'string' || !new RegExp(rule[1]).test(v)) refuse(`package.json has no usable version: ${v}`);
  return v;
}

/**
 * A release comes from a checkout with packages of its own (npm ci). A linked node_modules is another checkout's: its
 * packages may be other versions, and the notices would list those.
 */
function refuseLinked() {
  const modules = join(ROOT, 'node_modules');
  if (!existsSync(modules)) refuse('no node_modules here; run npm ci first.');
  if (lstatSync(modules).isSymbolicLink()) refuse('node_modules is a link to another checkout. Make a release in a checkout with its own npm ci.');
  const root = realpathSync(ROOT);
  const ours = join(modules, '@drydock-soh');
  if (!existsSync(ours)) refuse("node_modules has none of Drydock's own packages; run npm ci first.");
  for (const p of readdirSync(ours)) {
    if (!realpathSync(join(ours, p)).startsWith(root + sep)) refuse(`node_modules/@drydock-soh/${p} leads to another checkout; run npm ci here.`);
  }
}

/** A key never lies where a commit could take it along. */
function refuseInRepository(file) {
  for (let dir = dirname(file); ; dir = dirname(dir)) {
    if (existsSync(join(dir, '.git'))) refuse(`${file} is inside a git repository (${dir}). Keep the key outside of every repository.`);
    if (dir === dirname(dir)) return;
  }
}

const updater = () => readFileSync(join(APP, 'src', 'main', 'update.ts'), 'utf8');

/** One of update.ts's two built-in values. */
function builtIn(name) {
  const m = new RegExp(`^export const ${name}: string = '([^']*)';`, 'm').exec(updater());
  if (!m) refuse(`src/main/update.ts has no line for ${name} that this script can read.`);
  return m[1];
}

/** Asks for a passphrase without showing it. */
function hidden(question) {
  if (!process.stdin.isTTY) refuse('the passphrase is asked for in a terminal; run this in one.');
  return new Promise((done) => {
    process.stdout.write(question);
    let text = '';
    const stop = () => {
      process.stdin.off('data', read);
      process.stdin.setRawMode(false);
      process.stdin.pause();
      process.stdout.write('\n');
    };
    const read = (data) => {
      for (const c of data) {
        if (c === '\r' || c === '\n') {
          stop();
          return done(text);
        }
        if (c === '\u0003') {
          stop();
          refuse('stopped.');
        }
        text = c === '\b' || c === '\u007f' ? text.slice(0, -1) : text + c;
      }
    };
    process.stdin.setEncoding('utf8');
    process.stdin.setRawMode(true);
    process.stdin.resume();
    process.stdin.on('data', read);
  });
}

/** What a release holds; `system` marks the two that the updater takes, `on` the system whose "package" makes the file. */
const contents = (v) => [
  { file: `Drydock-${v}-setup.exe`, on: 'win32', system: 'win32' },
  { file: `Drydock-${v}-win.zip`, on: 'win32' },
  { file: `Drydock-${v}-linux.AppImage`, on: 'linux', system: 'linux' },
  { file: `Drydock-${v}-linux.tar.gz`, on: 'linux' },
  { file: 'Drydock.mcpb', on: 'win32' },
];

/** What "package" wrote down of its packages. */
const recordOf = (system) => join(OUT, `packaged-${system}.json`);

/** The commit checked out, with nothing changed since: what is built and signed is what the repository has. */
function commit() {
  const git = (...args) => {
    const r = spawnSync('git', args, { cwd: ROOT, encoding: 'utf8' });
    if (r.status !== 0) refuse(`git ${args[0]} failed here.`);
    return r.stdout.trim();
  };
  if (git('status', '--porcelain') !== '') refuse('there are changes that are not committed. A release is built from a commit.');
  return git('rev-parse', 'HEAD');
}

async function sha256(file) {
  const hash = createHash('sha256');
  for await (const chunk of createReadStream(file)) hash.update(chunk);
  return hash.digest('hex');
}

// ------------------------------------------------------------------ package

async function makePackages() {
  refuseLinked();
  const v = version();
  const of = { system: process.platform, version: v, commit: commit(), releases: builtIn('RELEASES'), key: builtIn('UPDATE_KEY') };
  const script = { win32: 'dist:win', linux: 'dist:linux' }[process.platform];
  if (!script) refuse(`Drydock isn't packaged on ${process.platform}.`);
  // An earlier build's packages and record are none of this one's, should it fail halfway.
  for (const f of [recordOf(process.platform), ...contents(v).filter((w) => w.on === process.platform).map((w) => join(OUT, w.file))]) rmSync(f, { force: true });
  // A shell, because npm is npm.cmd on Windows; the line has nothing from outside in it.
  const built = spawnSync(`npm run ${script}`, { cwd: APP, stdio: 'inherit', shell: true, env: { ...process.env, CSC_IDENTITY_AUTO_DISCOVERY: 'false' } });
  if (built.status !== 0) refuse(`npm run ${script} failed.`);
  if (commit() !== of.commit) refuse('another commit was checked out while the packages were built. Run "package" again.');
  const files = {};
  for (const { file, on } of contents(v)) if (on === process.platform && existsSync(join(OUT, file))) files[file] = await sha256(join(OUT, file));
  writeFileSync(recordOf(process.platform), `${JSON.stringify({ ...of, files }, null, 2)}\n`);
  console.log(`\nDrydock ${v} is packaged in ${OUT}. Where the packages are copied, ${relative(OUT, recordOf(process.platform))} goes along.`);
  if (of.releases === '' || of.key === '') console.log('This build has no update address or no key: it never looks for a newer version.');
}

// ------------------------------------------------------------------ files

/** Each package must be one that "package" built from this very source: what an app has built in can't be read off the file, nor changed later. */
async function refuseOthers(there, source) {
  for (const { file, on } of there) {
    const record = recordOf(on);
    const name = relative(OUT, record);
    if (!existsSync(record)) refuse(`${name} isn't beside ${file}. "package" writes it; copy it along from the machine that built the file.`);
    const built = JSON.parse(readFileSync(record, 'utf8'));
    for (const [key, words] of [['version', 'version'], ['releases', 'update address (RELEASES)'], ['key', 'update key (UPDATE_KEY)'], ['commit', 'commit']]) {
      if (built[key] !== source[key]) refuse(`${file} was packaged with another ${words}: ${built[key] || 'none'}, and here it is ${source[key]}. Run "package" again on that system.`);
    }
    if (built.files?.[file] !== (await sha256(join(OUT, file)))) refuse(`${file} isn't the one "package" built: ${name} has another SHA-256. Run "package" again on that system.`);
  }
}

async function makeFiles() {
  refuseLinked();
  const v = version();
  const keyFile = option('--key');
  refuseInRepository(keyFile);
  const known = builtIn('UPDATE_KEY');
  if (known === '') refuse('src/main/update.ts has no UPDATE_KEY yet, so no build could check this signature.');
  const releases = builtIn('RELEASES');
  if (releases === '') refuse('src/main/update.ts has no address in RELEASES yet: the apps of this release would never look for a newer version.');
  const trying = process.argv.includes('--try') && /^http:\/\/127\.0\.0\.1(:\d+)?(\/|$)/.test(releases);
  if (!trying && !/^https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/releases\/?$/.test(releases)) refuse(`RELEASES in src/main/update.ts is ${releases}, not https://github.com/<owner>/<repository>/releases: the apps of this release would never find a newer version.`);

  const wanted = contents(v);
  const there = wanted.filter((w) => existsSync(join(OUT, w.file)));
  if (!there.some((w) => w.system)) refuse(`${OUT} has neither the installer nor the AppImage of ${v}; run "package" first.`);
  await refuseOthers(there, { version: v, commit: commit(), releases, key: known });

  if (!existsSync(keyFile)) refuse(`there is no key at ${keyFile}.`);
  const pem = readFileSync(keyFile, 'utf8');
  let key;
  try {
    key = createPrivateKey(pem.includes('ENCRYPTED') ? { key: pem, passphrase: await hidden('Passphrase of the key: ') } : pem);
  } catch {
    refuse("the key couldn't be opened: a wrong passphrase, or not a key made by new-key.");
  }
  if (key.asymmetricKeyType !== 'ed25519') refuse('the key is not an Ed25519 key.');
  const publicKey = createPublicKey(key);
  if (publicKey.export({ type: 'spki', format: 'der' }).toString('base64') !== known) refuse("the key isn't the one that UPDATE_KEY in src/main/update.ts belongs to: no installed Drydock would take this release.");

  const files = [];
  const sums = [];
  for (const { file, system } of there) {
    const at = join(OUT, file);
    const sum = await sha256(at);
    sums.push(`${sum}  ${file}\n`);
    if (system) files.push({ system, file, bytes: statSync(at).size, sha256: sum });
  }
  const latest = Buffer.from(`${JSON.stringify({ version: v, files }, null, 2)}\n`);
  const signed = [['SHA256SUMS', Buffer.from(sums.join(''))], ['latest.json', latest]].map(([name, bytes]) => {
    const signature = sign(null, bytes, key);
    if (!verify(null, bytes, publicKey, signature)) refuse("the signature just made doesn't check out.");
    return [name, bytes, signature];
  });
  for (const [name, bytes, signature] of signed) {
    writeFileSync(join(OUT, name), bytes);
    writeFileSync(join(OUT, `${name}.sig`), `${signature.toString('base64')}\n`);
  }

  for (const w of wanted) if (!there.includes(w)) console.log(`Missing: ${w.file}${w.system ? '. Drydock on that system will say that this version is not out for it yet.' : ''}`);
  console.log(`\nThe release of Drydock ${v}, in ${relative(process.cwd(), OUT) || OUT}:`);
  for (const f of [...there.map((w) => w.file), ...signed.flatMap(([name]) => [name, `${name}.sig`])]) console.log(`  ${f}`);
  console.log(`\nNothing was uploaded. The release needs the tag v${v} and all of these files, under these names, before it is published.`);
  if (v.includes('-')) console.log("This is a test version: publish it as a prerelease, which Drydock doesn't offer to anyone.");
}

// ------------------------------------------------------------------ new-key

async function makeKey() {
  const to = option('--to');
  refuseInRepository(to);
  if (existsSync(to)) refuse(`${to} is there already. A new key would leave every installed Drydock without updates, so nothing is overwritten.`);
  let passphrase = '';
  if (!process.argv.includes('--plain')) {
    passphrase = await hidden('A passphrase for the key: ');
    if (passphrase === '') refuse('no passphrase given. For a throwaway key, add --plain.');
    if ((await hidden('Once more: ')) !== passphrase) refuse('the two differ; no key was made.');
  }
  const { privateKey, publicKey } = generateKeyPairSync('ed25519');
  writeFileSync(to, privateKey.export({ type: 'pkcs8', format: 'pem', ...(passphrase === '' ? {} : { cipher: 'aes-256-cbc', passphrase }) }), { flag: 'wx', mode: 0o600 });
  console.log(`The key is in ${to}. Keep a copy, and its passphrase, somewhere else too: without them every user has to install the next version by hand.`);
  console.log('\nThe line for src/main/update.ts, which is no secret:');
  console.log(`export const UPDATE_KEY: string = '${publicKey.export({ type: 'spki', format: 'der' }).toString('base64')}';`);
}

const commands = { package: makePackages, files: makeFiles, 'new-key': makeKey };
const command = commands[process.argv[2] ?? ''];
if (!command) refuse('say package, files --key <file> or new-key --to <file>.');
await command();
