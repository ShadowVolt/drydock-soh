// SPDX-License-Identifier: MIT
// Claude Code's stdio server for the Drydock app. It answers Claude Code itself (initialize, the tool, resource and
// prompt lists) and passes everything else to the running app's MCP endpoint (src/main/mcp-endpoint.ts), connecting on
// the first call that needs the app and again after the app has gone. So it starts and stays up whether Drydock runs or
// not, and leaves only when Claude Code closes its input; a call made while the app can't be reached is answered with
// what to do. To connect it reads the endpoint file in the app's settings folder, connects to the local socket or named
// pipe it names (never a network port), and the two prove to each other that they read the same token, which never
// goes on the wire (helloAuth, appProof): so whoever took the name of a pipe left by a crashed Drydock neither learns
// the token nor passes for the app. Then it introduces itself to the app with Claude Code's own initialize. While the app isn't there it lists
// what this build of the app lists: the build writes that beside it (drydock-mcp-app.json, from src/main/launcher-list.ts). Plain CommonJS with Node's built-ins
// only, so it runs from the packaged app (ELECTRON_RUN_AS_NODE), from Node, or as the Claude desktop extension.
// One tool is its own: start_drydock starts the app while it is closed, from the location the app records in its
// settings folder at each start (app-location.json, src/main/mcp-endpoint.ts), and waits for its endpoint. It takes
// nothing from Claude: no path and no argument.
// This file only defines it: drydock-mcp-app.cjs beside it is the entry that runs it, and tests load this one for its
// helpers without starting a server.
'use strict';
const { spawn } = require('node:child_process');
const { createHash, createHmac, randomBytes, timingSafeEqual } = require('node:crypto');
const { closeSync, fstatSync, lstatSync, openSync, readFileSync, readSync, realpathSync, statSync } = require('node:fs');
const { connect } = require('node:net');
const { homedir } = require('node:os');
const { join, posix, win32 } = require('node:path');

const ENDPOINT_FILE = 'mcp-endpoint.json';
/** The socket's name in the settings folder (not Windows, which uses a named pipe). */
const SOCKET_NAME = 'mcp.sock';
const LIST_FILE = 'drydock-mcp-app.json';
// Copies of TEXT.claude.notRunning, lostConnection, callTimedOut and outOfStep (src/shared/text.ts;
// test/launcher.test.ts keeps them the same).
// The list file carries the build's own, which win.
const NOT_RUNNING =
  "Drydock isn't running, or Claude Code connection is off in its Preferences. Call start_drydock to open it, or ask the user to start Drydock and turn that on, then try again.";
const LOST_CONNECTION =
  'Drydock closed, or Claude Code connection was turned off, before this call finished, so it may or may not have been applied. Once Drydock is back, call get_design_summary to see where the design stands.';
const CALL_TIMED_OUT =
  "Drydock didn't answer this call within 15 minutes, so the wait was given up. It may still finish in Drydock: call get_design_summary to see where the design stands.";
const OUT_OF_STEP =
  "Drydock and the Drydock extension in Claude are different versions, so Claude can't work in Drydock. Ask the user to update Drydock, or to install the extension again from Help › Connect AI Assistant… in Drydock, then try again.";
/**
 * The handshake the endpoint file says its app speaks (src/main/mcp-endpoint.ts, HANDSHAKE). An app that says another,
 * or none, is older and wants the token itself, which this launcher never sends: Claude is told to update.
 */
const HANDSHAKE = 2;
/** start_drydock: its name, the file the app records its location in, and that file's largest size. */
const START_TOOL = 'start_drydock';
const LOCATION_FILE = 'app-location.json';
const MAX_LOCATION_BYTES = 4096;
/** The longest path taken from the location file. */
const MAX_PATH = 1024;
/** The largest package.json read when checking a checkout's app folder. */
const MAX_PACKAGE_BYTES = 64 * 1024;
/** The checkout's app package (packages/app/package.json), which Electron's executable runs from a checkout. */
const APP_PACKAGE = '@drydock-soh/app';
/**
 * The worker threads the app starts with full Node, and the script sandbox's QuickJS module the doc worker loads, beside
 * the build's entry (src/main/worker-pins.ts, PINNED_WORKERS): the app records their hashes too, and checks them against
 * the ones the build wrote into its entry.
 */
const WORKERS = ['doc-worker.mjs', 'check-worker.mjs', 'emscripten-module.wasm', 'core-rs.wasm'];
/** Its "main", the build's entry, as package.json names it. */
const MAIN_ENTRY = 'dist/main/main.js';
/** The largest resource section read for an executable's ProductName (Windows). */
const MAX_RESOURCES = 32 * 1024 * 1024;
/**
 * How long start_drydock waits for the started app's endpoint (DRYDOCK_LAUNCHER_START_MS sets it for a test), and how
 * often it looks.
 */
const START_MS = 30_000;
const START_EVERY_MS = 250;
/** How long start_drydock waits for get_design_summary's answer, for the design's name. */
const NAME_MS = 10_000;
// Copies of TEXT.claude.start (src/shared/text.ts; test/launcher.test.ts keeps them the same). The list file's win.
const START_TEXT = {
  title: 'Start Drydock',
  description:
    "Opens the Drydock app on this computer if it isn't open yet, from where it was last started, and waits until Claude can work in it. Call it when another call says Drydock isn't running. It takes no arguments.",
  alreadyOpen: 'Drydock is already open and Claude can work in it.',
  started: 'Drydock is open now and Claude can work in it.',
  connectOff:
    "Drydock is open, but Claude Code connection is off, so Claude can't reach it. Ask the user to turn on Claude Code connection in Drydock under Edit › Preferences, then try again.",
  noRecord:
    "Drydock hasn't been started on this computer yet, so it can't be opened from here. Ask the user to start Drydock once by hand; after that, start_drydock can open it.",
  badRecord:
    "Drydock isn't where it was last started from any more (it may have been moved, updated or removed), so it can't be opened from here. Ask the user to start Drydock once by hand, so it notes where it is now.",
  failed: "Drydock couldn't be started from here. Ask the user to start it by hand.",
  closed: 'Drydock started but closed again straight away. Ask the user to start it by hand to see what is wrong.',
};
/** The longest the app's ok line may be. */
const MAX_LINE = 1024;
/**
 * The longest line the app may send after it (64 MiB, far above the largest tool answer); a longer one drops the
 * connection. DRYDOCK_LAUNCHER_MAX_APP_LINE sets it for a test.
 */
const MAX_APP_LINE = 64 * 1024 * 1024;
/** How long the app has to answer the token with its ok line, and its initialize; DRYDOCK_LAUNCHER_WAIT_MS sets it for a test. */
const WAIT_MS = 10_000;
/**
 * How long a request passed to the app may wait for its answer: 15 minutes, past the 10 a file request gives the user
 * to answer (ANSWER_WAIT_MS in packages/mcp) and far past any tool's work. Then the call is answered with
 * CALL_TIMED_OUT and the app is told it was cancelled. DRYDOCK_LAUNCHER_CALL_MS sets it for a test.
 */
const CALL_MS = 15 * 60_000;
/** JSON-RPC's code for an internal error: what a request other than a tool call gets while the app can't be reached. */
const INTERNAL_ERROR = -32603;

/**
 * The app's settings folder, where its endpoint file is. Electron's userData rule for an app named `appName`, repeated
 * here because the launcher runs without Electron; DRYDOCK_USER_DATA overrides it, as it does for the app.
 */
function settingsDir(env, platform, home, appName = 'Drydock') {
  if (env.DRYDOCK_USER_DATA) return env.DRYDOCK_USER_DATA;
  if (platform === 'win32') return join(env.APPDATA || join(home, 'AppData', 'Roaming'), appName);
  if (platform === 'darwin') return join(home, 'Library', 'Application Support', appName);
  return join(env.XDG_CONFIG_HOME || join(home, '.config'), appName);
}

/**
 * The folders to look in for the endpoint file, in order: settingsDir, then on Windows the per-user Roaming folder
 * under the home folder (USERPROFILE), when %APPDATA% names another place. That covers a launcher started with a
 * changed or missing APPDATA, as a packaged (MSIX) host may give it. Each folder's file is held to the same rules.
 */
function settingsDirs(env, platform, home, appName = 'Drydock') {
  const first = settingsDir(env, platform, home, appName);
  if (env.DRYDOCK_USER_DATA || platform !== 'win32') return [first];
  const roaming = win32.join(home, 'AppData', 'Roaming', appName);
  return win32.resolve(first).toLowerCase() === win32.resolve(roaming).toLowerCase() ? [first] : [first, roaming];
}

/**
 * Whether `pipe` is exactly what the app writes (src/main/mcp-endpoint.ts): on Windows a named pipe
 * `\\.\pipe\drydock-<16 hex digits>`, elsewhere the socket `mcp.sock` in the settings folder `dir`. Anything else is
 * refused, `..` and UNC forms included, since Windows resolves `\\.\pipe\..\UNC\host\...` to a pipe on another machine.
 */
function localPipe(pipe, platform, dir) {
  if (typeof pipe !== 'string' || pipe === '') return false;
  if (platform === 'win32') return /^\\\\\.\\pipe\\drydock-[0-9a-f]{16}$/.test(pipe);
  if (!posix.isAbsolute(pipe) || pipe.split('/').includes('..')) return false;
  return pipe === posix.join(dir, SOCKET_NAME);
}

/**
 * A small regular file's text, read through one handle so what is checked is what is read: null when it isn't a
 * regular file, is larger than `max` bytes, fails `ok` (given the file's stat), or can't be read.
 */
function readSmall(file, max, ok = () => true) {
  let fd;
  try {
    fd = openSync(file, 'r');
    const st = fstatSync(fd);
    if (!st.isFile() || st.size > max || !ok(st)) return null;
    const buf = Buffer.alloc(st.size);
    let n = 0;
    while (n < st.size) {
      const got = readSync(fd, buf, n, st.size - n, n);
      if (got === 0) break;
      n += got;
    }
    return buf.subarray(0, n).toString('utf8');
  } catch {
    return null;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

/**
 * Whether a file with stat `st` is the user's alone to change (Linux, Mac): owned by `uid` (or, with `root`, by root,
 * as a system package installs it) and not writable by group or others. Windows has no such bits Node can read; there
 * the hash decides.
 */
function ownedSafely(st, uid, root = false) {
  return (st.uid === uid || (root && st.uid === 0)) && (st.mode & 0o022) === 0;
}

/**
 * The SHA-256 in hex of the file open as `fd`: null when it isn't a regular file, can't be read, or (not on Windows)
 * isn't the user's alone to change (ownedSafely, root allowed).
 */
function hashOf(fd, platform) {
  try {
    const st = fstatSync(fd);
    if (!st.isFile() || (platform !== 'win32' && !ownedSafely(st, process.getuid(), true))) return null;
    const h = createHash('sha256');
    const buf = Buffer.alloc(1024 * 1024);
    for (let at = 0; ; ) {
      const got = readSync(fd, buf, 0, buf.length, at);
      if (got === 0) break;
      h.update(buf.subarray(0, got));
      at += got;
    }
    return h.digest('hex');
  } catch {
    return null;
  }
}

/**
 * `file` opened for reading as the file it is on disk. Under Electron's Node (the packaged route, and the Claude
 * desktop app that runs the extension) the file calls treat an .asar file as a folder; this one never does.
 */
function openFile(file) {
  const was = process.noAsar;
  process.noAsar = true;
  try {
    return openSync(file, 'r');
  } finally {
    process.noAsar = was;
  }
}

/** `file`'s SHA-256 in hex, read once through one handle (hashOf); null when it can't be opened. */
function fileHash(file, platform) {
  let fd;
  try {
    fd = openFile(file);
  } catch {
    return null;
  }
  try {
    return hashOf(fd, platform);
  } finally {
    closeSync(fd);
  }
}

/** A Windows device name (CON, NUL, COM1 and the rest), which names the device in any folder and with any extension. */
const DEVICE = /^(con|prn|aux|nul|conin\$|conout\$|com[0-9\u00b9\u00b2\u00b3]|lpt[0-9\u00b9\u00b2\u00b3])$/i;

/**
 * Whether `p` is a plain absolute path: on Windows a drive path (`C:\...`, backslashes only, no UNC, device or
 * stream forms), elsewhere one starting at `/`; no `.` or `..` part, nothing a normalize would change, no NUL. On
 * Windows no part may end in a dot or a space, nor be a device name: Node's file calls reach such a part as it is
 * written (they use the \\?\ form), but CreateProcess strips the dots and spaces, so the file checked and the file
 * started would differ.
 */
function plainAbsolute(p, platform) {
  if (typeof p !== 'string' || p === '' || p.length > MAX_PATH || p.includes('\0')) return false;
  if (platform === 'win32') {
    if (!/^[A-Za-z]:\\/.test(p) || p.includes('/') || p.indexOf(':', 2) >= 0) return false;
    const odd = (s, i) => (s === '' ? i > 0 : i > 0 && (/[. ]$/.test(s) || DEVICE.test(s.split('.')[0].trimEnd())));
    return !p.split('\\').some(odd) && win32.normalize(p) === p;
  }
  const parts = p.split('/');
  return posix.isAbsolute(p) && !parts.some((s, i) => s === '.' || s === '..' || (s === '' && i > 0)) && posix.normalize(p) === p;
}

/**
 * `p` resolved once, links, junctions and short names followed (the system's own realpath), as a plain absolute path:
 * every check and the start then use this one string. Null when it can't be resolved, or resolves to something that
 * isn't a plain local path (a network share, say, which a mapped drive resolves to).
 */
function resolved(p, platform) {
  let real;
  try {
    real = realpathSync.native(p);
  } catch {
    return null;
  }
  if (platform === 'win32' && real.startsWith('\\\\?\\')) {
    if (/^\\\\\?\\UNC\\/i.test(real)) return null;
    real = real.slice(4);
  }
  return plainAbsolute(real, platform) ? real : null;
}

/**
 * The location the app recorded in the first of `dirs` that has the file: `{ exe, sha256, mainSha256, asarSha256,
 * workerSha256 }` (exe resolved; mainSha256, from a checkout, the build entry's hash; asarSha256, packaged, app.asar's;
 * workerSha256, the WORKERS' hashes by name; each null when the record has none of that shape), 'none' when no folder
 * has one, or 'bad' when the file
 * is there but isn't what the app writes (too big, not JSON of that shape, no hash, not a plain absolute path to a file
 * that exists; not on Windows, a file others may change).
 */
function readLocation(dirs, platform) {
  const sha = /^[0-9a-f]{64}$/;
  for (const dir of dirs) {
    const file = join(dir, LOCATION_FILE);
    try {
      lstatSync(file);
    } catch (e) {
      if (e && e.code === 'ENOENT') continue;
      return 'bad';
    }
    const text = readSmall(file, MAX_LOCATION_BYTES, (st) => platform === 'win32' || ownedSafely(st, process.getuid()));
    if (text === null) return 'bad';
    let rec;
    try {
      rec = JSON.parse(text);
    } catch {
      return 'bad';
    }
    if (rec === null || typeof rec !== 'object' || Array.isArray(rec) || rec.drydock !== 1 || !plainAbsolute(rec.exe, platform)) return 'bad';
    if (typeof rec.sha256 !== 'string' || !sha.test(rec.sha256)) return 'bad';
    const exe = resolved(rec.exe, platform);
    if (exe === null) return 'bad';
    try {
      if (!statSync(exe).isFile()) return 'bad';
    } catch {
      return 'bad';
    }
    const hash = (v) => (typeof v === 'string' && sha.test(v) ? v : null);
    const w = rec.workerSha256;
    const workers =
      w !== null && typeof w === 'object' && !Array.isArray(w) && Object.keys(w).length === WORKERS.length && WORKERS.every((k) => hash(w[k]) !== null)
        ? Object.fromEntries(WORKERS.map((k) => [k, w[k]]))
        : null;
    return { exe, sha256: rec.sha256, mainSha256: hash(rec.mainSha256), asarSha256: hash(rec.asarSha256), workerSha256: workers };
  }
  return 'none';
}

/**
 * A Windows executable's version-info string `key` (ProductName, say), read from its resource section: `{ text,
 * offset }` (the value's byte offset in the file), or null when it has none or isn't a PE file. Reads the headers and
 * that one section, not the whole file.
 */
function versionString(file, key) {
  let fd;
  try {
    fd = openSync(file, 'r');
    const head = Buffer.alloc(4096);
    const n = readSync(fd, head, 0, head.length, 0);
    if (n < 64 || head.readUInt16LE(0) !== 0x5a4d) return null;
    const pe = head.readUInt32LE(0x3c);
    if (pe + 24 > n || head.readUInt32LE(pe) !== 0x00004550) return null;
    const sections = head.readUInt16LE(pe + 6);
    const table = pe + 24 + head.readUInt16LE(pe + 20);
    for (let i = 0; i < sections; i++) {
      const at = table + i * 40;
      if (at + 40 > n) return null;
      if (head.toString('latin1', at, at + 8).replace(/\0+$/, '') !== '.rsrc') continue;
      const size = head.readUInt32LE(at + 16);
      const start = head.readUInt32LE(at + 20);
      if (size === 0 || size > MAX_RESOURCES) return null;
      const rsrc = Buffer.alloc(size);
      const got = readSync(fd, rsrc, 0, size, start);
      const name = Buffer.from(`${key}\0`, 'utf16le');
      const k = rsrc.subarray(0, got).indexOf(name);
      // A String block: wLength, wValueLength (in characters), wType, the key, padding to 4 bytes, then the value.
      if (k < 6) return null;
      const block = k - 6;
      const chars = rsrc.readUInt16LE(block + 2);
      const keyEnd = k + name.length;
      const value = keyEnd + ((4 - ((keyEnd - block) % 4)) % 4);
      if (chars === 0 || value + chars * 2 > got) return null;
      return { text: rsrc.toString('utf16le', value, value + chars * 2).replace(/\0+$/, ''), offset: start + value };
    }
    return null;
  } catch {
    return null;
  } finally {
    if (fd !== undefined) closeSync(fd);
  }
}

/** Whether `file` may be run: on Windows any file (the name and ProductName decide), elsewhere one marked executable. */
function runnable(file, platform) {
  if (platform === 'win32') return true;
  try {
    return (statSync(file).mode & 0o111) !== 0;
  } catch {
    return false;
  }
}

/**
 * How to start the app recorded at `exe` (readLocation's): `{ file, args, cwd }`, with the files that hold the app's
 * code beside the executable, each checked against its recorded hash (intact): from a checkout `main`, the build's
 * entry; packaged (not an AppImage, which is one file) `asar`, resources/app.asar; and in both `workers`, the WORKERS'
 * files. Null when it isn't Drydock. A packaged Drydock is its executable (Drydock.exe, with the ProductName Drydock;
 * drydock; or a Drydock AppImage) with no arguments, and no resources/app folder, which Electron would run instead of
 * app.asar. From a checkout (electron .) it is Electron's executable in node_modules/electron/dist, with one argument:
 * the checkout's app folder, found beside it by this fixed rule (the folder above node_modules or its packages/app,
 * whose package.json is the app's with the build's entry as its "main", and whose build is there; no link or junction
 * between). Nothing from the location file but `exe` is used.
 * The name and ProductName only catch a record that points at the wrong file by accident: anyone can give a program
 * any ProductName. What says the file is the user's own Drydock is the hash the app recorded (fileHash, checked just
 * before the start).
 */
function startPlan(exe, platform) {
  const path = platform === 'win32' ? win32 : posix;
  if (!plainAbsolute(exe, platform) || !runnable(exe, platform)) return null;
  const name = path.basename(exe);
  const lower = name.toLowerCase();
  const product = () => (platform === 'win32' ? (versionString(exe, 'ProductName') || { text: null }).text : null);
  const image = platform !== 'win32' && /^drydock[^/]*\.appimage$/i.test(name);
  if (platform === 'win32' ? lower === 'drydock.exe' && product() === 'Drydock' : name === 'drydock' || image) {
    const plan = { file: exe, args: [], cwd: path.dirname(exe) };
    // The AppImage holds the whole app, so its own hash covers it.
    if (image) return plan;
    const resources = path.join(path.dirname(exe), 'resources');
    try {
      lstatSync(path.join(resources, 'app'));
      return null;
    } catch (e) {
      if (!e || e.code !== 'ENOENT') return null;
    }
    const unpacked = path.join(resources, 'app.asar.unpacked', ...MAIN_ENTRY.split('/').slice(0, -1));
    return { ...plan, asar: path.join(resources, 'app.asar'), workers: WORKERS.map((w) => path.join(unpacked, w)) };
  }
  if (platform === 'win32' ? lower !== 'electron.exe' || product() !== 'Electron' : name !== 'electron') return null;
  const dist = path.dirname(exe);
  const pkg = path.dirname(dist);
  const modules = path.dirname(pkg);
  if (path.basename(dist) !== 'dist' || path.basename(pkg) !== 'electron' || path.basename(modules) !== 'node_modules') return null;
  const root = path.dirname(modules);
  for (const dir of [root, path.join(root, 'packages', 'app')]) {
    const text = readSmall(path.join(dir, 'package.json'), MAX_PACKAGE_BYTES);
    if (text === null) continue;
    const main = path.join(dir, ...MAIN_ENTRY.split('/'));
    try {
      // Electron runs package.json's "main", so it must be the build's entry, the file whose hash is checked.
      const app = JSON.parse(text);
      if (app === null || app.name !== APP_PACKAGE || app.main !== MAIN_ENTRY) continue;
      // No link or junction on the way: the folder and the entry are where this rule finds them.
      if (resolved(dir, platform) !== dir || resolved(main, platform) !== main || !statSync(main).isFile()) continue;
    } catch {
      continue;
    }
    return { file: exe, args: [dir], cwd: dir, main, workers: WORKERS.map((w) => path.join(path.dirname(main), w)) };
  }
  return null;
}

/**
 * Whether the files of `plan` are the ones the app hashed at its last start (`rec`, readLocation's): the build's entry
 * or app.asar, the workers, then the executable. A file the plan names with no hash in the record fails. Each is read
 * once; the start follows at once.
 */
function intact(plan, rec, platform) {
  const held = holdIntact(plan, rec, platform);
  if (held === null) return false;
  held.close();
  return true;
}

/**
 * intact's check, with the executable left open once its hash matches: `{ file, close }`, where `file` is what to
 * start. On Linux that is the open handle's /proc/self/fd entry, so the file started is the file hashed, with no second
 * lookup of its name in between (close it once spawn has returned: by then the new program runs). Elsewhere it is the
 * path itself: on Windows Node can't start a program from a handle, so the name is looked up again by the start.
 * Null when a file isn't the one recorded.
 */
function holdIntact(plan, rec, platform) {
  const same = (file, sha) => typeof sha === 'string' && fileHash(file, platform) === sha;
  if (plan.main !== undefined && !same(plan.main, rec.mainSha256)) return null;
  if (plan.asar !== undefined && !same(plan.asar, rec.asarSha256)) return null;
  if (plan.workers !== undefined && !plan.workers.every((f, i) => rec.workerSha256 != null && same(f, rec.workerSha256[WORKERS[i]]))) return null;
  let fd;
  try {
    fd = openFile(plan.file);
  } catch {
    return null;
  }
  const close = () => {
    try {
      closeSync(fd);
    } catch {
      // Closed already.
    }
  };
  if (hashOf(fd, platform) !== rec.sha256) {
    close();
    return null;
  }
  return { file: platform === 'linux' ? `/proc/self/fd/${fd}` : plan.file, close };
}

/** The environment the started app gets: the launcher's, without ELECTRON_RUN_AS_NODE, which would make it Node. */
function appEnv(env) {
  const out = {};
  for (const [k, v] of Object.entries(env)) if (v !== undefined && k.toUpperCase() !== 'ELECTRON_RUN_AS_NODE') out[k] = v;
  return out;
}

/**
 * The handshake's labels, one per direction, so neither side's message can be made from the other's. The token never
 * goes on the wire: each side sends an HMAC-SHA256 keyed by it. src/main/mcp-endpoint.ts makes the same.
 */
const HELLO_LABEL = 'drydock-client';
const OK_LABEL = 'drydock-server';
/** A nonce as both sides send it: 32 random bytes in hex. */
const NONCE = /^[0-9a-f]{64}$/;

/** The launcher's hello: HMAC-SHA256, keyed by the endpoint's token, of the client label and its nonce, in hex. */
function helloAuth(token, nonce) {
  return createHmac('sha256', token).update(`${HELLO_LABEL}\n${nonce}`).digest('hex');
}

/**
 * The app's answer: HMAC-SHA256, keyed by the token, of the server label, the launcher's nonce and the app's own, in
 * hex. Only a process that read the private endpoint file can make it, and a new nonce each time means an old answer
 * can't be replayed.
 */
function appProof(token, nonce, appNonce) {
  return createHmac('sha256', token).update(`${OK_LABEL}\n${nonce}\n${appNonce}`).digest('hex');
}

/** Whether `a` is the string `b`, compared in constant time. */
function sameText(a, b) {
  if (typeof a !== 'string') return false;
  const x = Buffer.from(a, 'utf8');
  const y = Buffer.from(b, 'utf8');
  return x.length === y.length && timingSafeEqual(x, y);
}

/**
 * Whether the process the endpoint file names still runs. A file left by a Drydock that crashed names a pipe that
 * another account could make again; such a file is passed over. A process of another account counts as running (EPERM).
 */
function processAlive(pid) {
  if (!Number.isSafeInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return !!e && e.code === 'EPERM';
  }
}

/** The build's list beside the launcher, or an empty one (the app's list replaces it at the first connection). */
function readList(dir) {
  try {
    const l = JSON.parse(readFileSync(join(dir, LIST_FILE), 'utf8'));
    if (l && l.drydock === 1 && Array.isArray(l.tools)) return l;
  } catch {
    // No list: an empty one.
  }
  return null;
}

/**
 * Splits a stream into lines (newline-delimited JSON, as the SDK's stdio transport writes it) and hands each on. With
 * `max`, a line longer than that many characters, ended or not, calls `tooLong` once and nothing more is read.
 */
function lines(stream, onLine, max = Infinity, tooLong = () => undefined) {
  // The unfinished line, as the pieces it came in: each chunk is searched once, from where the last line ended, and the
  // pieces are joined once, when the line ends. So a long line costs time in proportion to its length.
  let parts = [];
  let size = 0;
  let over = false;
  const stop = () => {
    over = true;
    parts = [];
    size = 0;
    tooLong();
  };
  stream.setEncoding('utf8');
  stream.on('data', (data) => {
    if (over) return;
    // A string after setEncoding; a Buffer only when re-emitted by hand (the rest of the handshake chunk).
    const chunk = typeof data === 'string' ? data : data.toString('utf8');
    let start = 0;
    for (let nl = chunk.indexOf('\n'); nl >= 0; nl = chunk.indexOf('\n', start)) {
      if (size + (nl - start) > max) return stop();
      parts.push(chunk.slice(start, nl));
      const line = parts.join('').replace(/\r$/, '');
      parts = [];
      size = 0;
      start = nl + 1;
      if (line.trim() !== '') onLine(line);
      if (over) return;
    }
    if (start < chunk.length) {
      parts.push(chunk.slice(start));
      size += chunk.length - start;
    }
    if (size > max) stop();
  });
}

function run() {
  const list = readList(__dirname);
  const said = {
    notRunning: list?.text?.notRunning || NOT_RUNNING,
    lostConnection: list?.text?.lostConnection || LOST_CONNECTION,
    callTimedOut: list?.text?.callTimedOut || CALL_TIMED_OUT,
    outOfStep: list?.text?.outOfStep || OUT_OF_STEP,
  };
  const startSaid = { ...START_TEXT };
  for (const k of Object.keys(START_TEXT)) if (typeof list?.text?.start?.[k] === 'string' && list.text.start[k] !== '') startSaid[k] = list.text.start[k];
  const startMs = Number(process.env.DRYDOCK_LAUNCHER_START_MS) > 0 ? Number(process.env.DRYDOCK_LAUNCHER_START_MS) : START_MS;
  /** start_drydock as Claude Code lists it: no arguments; not read-only, not destructive, idempotent. */
  const startTool = {
    name: START_TOOL,
    title: startSaid.title,
    description: startSaid.description,
    inputSchema: { type: 'object', properties: {}, additionalProperties: false },
    annotations: { title: startSaid.title, readOnlyHint: false, destructiveHint: false, idempotentHint: true, openWorldHint: false },
  };
  const versions = list?.protocolVersions?.length ? list.protocolVersions : ['2025-06-18'];
  const maxAppLine = Number(process.env.DRYDOCK_LAUNCHER_MAX_APP_LINE) > 0 ? Number(process.env.DRYDOCK_LAUNCHER_MAX_APP_LINE) : MAX_APP_LINE;
  const waitMs = Number(process.env.DRYDOCK_LAUNCHER_WAIT_MS) > 0 ? Number(process.env.DRYDOCK_LAUNCHER_WAIT_MS) : WAIT_MS;
  const callMs = Number(process.env.DRYDOCK_LAUNCHER_CALL_MS) > 0 ? Number(process.env.DRYDOCK_LAUNCHER_CALL_MS) : CALL_MS;
  /** The app's tools: the build's list, then the app's from the first connection on. tools/list adds start_drydock. */
  let tools = list?.tools ?? [];
  const listed = () => [...tools.filter((t) => t && t.name !== START_TOOL), startTool];
  /** Claude Code's initialize params, with the version agreed on; passed to the app on each connection. */
  let hello = null;
  let initialized = false;
  /** The live connection to the app (it has answered initialize): null, or { socket, own, live, send }. */
  let app = null;
  let nextId = 0;
  /** Claude Code's requests sent on to the app, by the id they have there. */
  const forwarded = new Map();
  /** The app's requests sent on to Claude Code, by the id they have there. */
  const appRequests = new Map();
  /** Claude Code's requests waiting for a connection before they are sent: { id, cancelled }. */
  const waiting = new Set();

  const toClaude = (m) => void process.stdout.write(`${JSON.stringify(m)}\n`);
  const answer = (id, result) => toClaude({ jsonrpc: '2.0', id, result });
  const refuse = (id, message, code = INTERNAL_ERROR) => toClaude({ jsonrpc: '2.0', id, error: { code, message } });
  const toolError = (id, text) => answer(id, { isError: true, content: [{ type: 'text', text }] });

  const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const setTools = (next) => {
    if (same(next, tools)) return;
    tools = next;
    if (initialized) toClaude({ jsonrpc: '2.0', method: 'notifications/tools/list_changed' });
  };

  /** Takes forwarded request `k` off the list and stops its timer; its entry, or undefined when it was answered already. */
  const settle = (k) => {
    const f = forwarded.get(k);
    if (!f) return undefined;
    forwarded.delete(k);
    clearTimeout(f.timer);
    return f;
  };

  /** The connection is gone: what was waiting on it is answered, and the next call connects again. */
  const lost = (conn) => {
    if (app !== conn) return;
    app = null;
    for (const [k, f] of [...forwarded]) {
      if (f.conn !== conn) continue;
      settle(k);
      if (f.method === 'tools/call') toolError(f.id, said.lostConnection);
      else refuse(f.id, said.lostConnection);
    }
    for (const done of [...conn.own.values()]) done({});
    for (const [k, r] of [...appRequests]) if (r.conn === conn) appRequests.delete(k);
  };

  /** A message from the app, once it has said ok. */
  const fromApp = (conn, m) => {
    if (m.id !== undefined && m.method === undefined) {
      // An answer: to one of the launcher's own requests, or to one of Claude Code's.
      if (conn.own.has(m.id)) return conn.own.get(m.id)(m);
      const f = forwarded.get(m.id);
      if (!f || f.conn !== conn) return;
      settle(m.id);
      return toClaude({ ...m, id: f.id });
    }
    if (m.method === 'notifications/tools/list_changed') return void ownRequest(conn, 'tools/list', {}).then((r) => r.result && Array.isArray(r.result.tools) && setTools(r.result.tools));
    if (m.method === 'notifications/cancelled' && m.params) {
      // The app gave up on a request it sent to Claude Code.
      for (const [k, r] of appRequests) if (r.conn === conn && r.id === m.params.requestId) return toClaude({ ...m, params: { ...m.params, requestId: k } });
      return;
    }
    if (m.id !== undefined) {
      const id = `drydock-${++nextId}`;
      appRequests.set(id, { conn, id: m.id });
      return toClaude({ ...m, id });
    }
    toClaude(m);
  };

  /**
   * A request of the launcher's own to the app; resolves with the answer, or with {} when none comes within `ms` or the
   * connection goes.
   */
  const ownRequest = (conn, method, params, ms = callMs) =>
    new Promise((resolve) => {
      const id = `drydock-launcher-${++nextId}`;
      const timer = setTimeout(() => done({}), ms);
      const done = (m) => {
        clearTimeout(timer);
        conn.own.delete(id);
        resolve(m);
      };
      conn.own.set(id, done);
      conn.send({ jsonrpc: '2.0', id, method, params });
    });

  /** A connection attempt in progress, shared by the calls that wait on it. */
  let connecting = null;
  /** Whether the last attempt found a running app of an older handshake (HANDSHAKE): its calls get said.outOfStep. */
  let outOfStep = false;
  /** What a call is told when the app can't be reached. */
  const unreachable = () => (outOfStep ? said.outOfStep : said.notRunning);

  /**
   * The connection to the app, made now if there is none: each settings folder in turn (settingsDirs) until one
   * answers. Resolves with it once the app has answered initialize, or with null.
   */
  const reach = () => {
    if (app) return Promise.resolve(app);
    if (!connecting) {
      connecting = (async () => {
        outOfStep = false;
        for (const dir of settingsDirs(process.env, process.platform, homedir())) {
          const conn = await attempt(dir);
          if (conn) return conn;
        }
        return null;
      })().finally(() => {
        connecting = null;
      });
    }
    return connecting;
  };

  /** One try at the endpoint whose file is in `dir`: the connection, live and made `app`, or null. */
  const attempt = (dir) => {
    const conn = { socket: null, own: new Map(), live: false, send: () => undefined };
    return new Promise((resolve) => {
      let settled = false;
      const give = (v) => {
        if (settled) return;
        settled = true;
        clearTimeout(timer);
        if (v === null) {
          if (conn.socket) conn.socket.destroy();
          for (const done of [...conn.own.values()]) done({});
        } else app = v;
        resolve(v);
      };
      const timer = setTimeout(() => give(null), waitMs);
      let info;
      try {
        info = JSON.parse(readFileSync(join(dir, ENDPOINT_FILE), 'utf8'));
      } catch {
        return give(null);
      }
      if (!info || !localPipe(info.pipe, process.platform, dir) || typeof info.token !== 'string' || !processAlive(info.pid)) return give(null);
      // A running app of an older handshake: nothing is sent to it, since it would want the token itself.
      if (info.handshake !== HANDSHAKE) {
        outOfStep = true;
        return give(null);
      }
      // Each side proves it read the same endpoint file; the token itself is never sent (helloAuth, appProof).
      const nonce = randomBytes(32).toString('hex');
      const socket = connect(info.pipe);
      conn.socket = socket;
      conn.send = (m) => {
        if (!socket.destroyed && socket.writable) socket.write(`${JSON.stringify(m)}\n`);
      };
      let ok = false;
      let line = Buffer.alloc(0);
      socket.on('error', () => undefined);
      socket.on('close', () => {
        give(null);
        lost(conn);
      });
      const onHandshake = (chunk) => {
        line = Buffer.concat([line, chunk]);
        const nl = line.indexOf(0x0a);
        if (nl < 0) {
          if (line.length > MAX_LINE) give(null);
          return;
        }
        if (nl > MAX_LINE) return give(null);
        try {
          const said = JSON.parse(line.subarray(0, nl).toString('utf8'));
          ok =
            said !== null &&
            typeof said === 'object' &&
            said.drydock === 1 &&
            said.ok === true &&
            typeof said.nonce === 'string' &&
            NONCE.test(said.nonce) &&
            sameText(said.proof, appProof(info.token, nonce, said.nonce));
        } catch {
          ok = false;
        }
        if (!ok) return give(null);
        socket.off('data', onHandshake);
        const rest = line.subarray(nl + 1);
        lines(socket, (l) => {
          let m;
          try {
            m = JSON.parse(l);
          } catch {
            return;
          }
          if (m && typeof m === 'object' && !Array.isArray(m)) fromApp(conn, m);
        }, maxAppLine, () => socket.destroy());
        if (rest.length > 0) socket.emit('data', rest);
        // Claude Code's own initialize, so the app sees the client it serves.
        void ownRequest(conn, 'initialize', hello).then((r) => {
          if (!r.result) return give(null);
          conn.send({ jsonrpc: '2.0', method: 'notifications/initialized' });
          conn.live = true;
          give(conn);
          void ownRequest(conn, 'tools/list', {}).then((t) => t.result && Array.isArray(t.result.tools) && setTools(t.result.tools));
        });
      };
      socket.on('data', onHandshake);
      socket.on('connect', () => socket.write(`${JSON.stringify({ drydock: 1, nonce, auth: helloAuth(info.token, nonce) })}\n`));
    });
  };

  /** Claude Code's request passed to the app, or answered with what to do when the app can't be reached. */
  const pass = async (m) => {
    const entry = { id: m.id, cancelled: false };
    waiting.add(entry);
    const conn = await reach();
    waiting.delete(entry);
    // Claude Code cancelled it while the launcher was connecting: it is not sent, and no answer goes back.
    if (entry.cancelled) return;
    if (!conn) return m.method === 'tools/call' ? toolError(m.id, unreachable()) : refuse(m.id, unreachable());
    // Gone between connecting and now: as if it went with the call under way.
    if (app !== conn) return m.method === 'tools/call' ? toolError(m.id, said.lostConnection) : refuse(m.id, said.lostConnection);
    const id = `drydock-${++nextId}`;
    const timer = setTimeout(() => {
      const f = settle(id);
      if (!f) return;
      conn.send({ jsonrpc: '2.0', method: 'notifications/cancelled', params: { requestId: id, reason: 'no answer in time' } });
      if (f.method === 'tools/call') toolError(f.id, said.callTimedOut);
      else refuse(f.id, said.callTimedOut);
    }, callMs);
    forwarded.set(id, { id: m.id, method: m.method, conn, timer });
    conn.send({ ...m, id });
  };

  /**
   * `text` after the open design's line, as get_design_summary's first line names it ("Design: <name>"); `text` alone
   * when the app gives none. Just after a start the endpoint can be up before the window has its design, so the
   * question is asked again until NAME_MS has passed; asked of an app that was open already, once.
   */
  const withDesign = async (conn, text, again = false) => {
    const until = Date.now() + NAME_MS;
    for (;;) {
      const r = await ownRequest(conn, 'tools/call', { name: 'get_design_summary', arguments: {} }, NAME_MS);
      const first = r.result && !r.result.isError && Array.isArray(r.result.content) ? r.result.content[0] : null;
      const line = first && first.type === 'text' && typeof first.text === 'string' ? first.text.split('\n')[0].trim() : '';
      if (line.startsWith('Design: ')) return `${line}\n${text}`;
      if (!again || app !== conn || Date.now() >= until) return text;
      await new Promise((res) => setTimeout(res, START_EVERY_MS));
    }
  };

  /**
   * start_drydock's work: the app if it is reachable already; otherwise the recorded location, checked, started detached
   * with no shell and no stdio of ours, then its endpoint waited for. Resolves with { text, error }.
   */
  const startApp = async () => {
    const now = await reach();
    if (now) return { text: await withDesign(now, startSaid.alreadyOpen), error: false };
    const fail = (text) => ({ text, error: true });
    // An older Drydock is open: starting another would only hand over to it.
    if (outOfStep) return fail(said.outOfStep);
    const rec = readLocation(settingsDirs(process.env, process.platform, homedir()), process.platform);
    if (rec === 'none') return fail(startSaid.noRecord);
    if (rec === 'bad') return fail(startSaid.badRecord);
    const plan = startPlan(rec.exe, process.platform);
    if (!plan) return fail(startSaid.badRecord);
    // The files as they are now must be the ones the app hashed when it last started; the start follows at once.
    const held = holdIntact(plan, rec, process.platform);
    if (held === null) return fail(startSaid.badRecord);
    /** How the started process has ended so far: null while it runs. */
    let ended = null;
    try {
      // The program keeps its own name as argv[0], whatever `held.file` is.
      const child = spawn(held.file, plan.args, { argv0: plan.file, cwd: plan.cwd, env: appEnv(process.env), detached: true, stdio: 'ignore', shell: false });
      child.on('error', () => void (ended = 'error'));
      child.on('exit', (code) => void (ended ??= code === 0 ? 'done' : 'failed'));
      child.unref();
    } catch {
      return fail(startSaid.failed);
    } finally {
      held.close();
    }
    const until = Date.now() + startMs;
    for (;;) {
      await new Promise((res) => setTimeout(res, START_EVERY_MS));
      if (ended === 'error') return fail(startSaid.failed);
      const conn = await reach();
      if (conn) return { text: await withDesign(conn, startSaid.started, true), error: false };
      if (outOfStep) return fail(said.outOfStep);
      if (ended === 'failed') return fail(startSaid.closed);
      // Ended at once with no error: a copy already open took over (the single-instance lock), with the connection off.
      if (ended === 'done' || Date.now() >= until) return fail(startSaid.connectOff);
    }
  };
  /** A start in progress, shared by the start_drydock calls that come while it runs. */
  let starting = null;

  /** start_drydock, answered by the launcher itself. Its arguments are never read. */
  const startDrydock = (m) => {
    const entry = { id: m.id, cancelled: false };
    waiting.add(entry);
    if (!starting) {
      starting = startApp()
        .catch(() => ({ text: startSaid.failed, error: true }))
        .finally(() => {
          starting = null;
        });
    }
    void starting.then((r) => {
      waiting.delete(entry);
      if (entry.cancelled) return;
      answer(m.id, { content: [{ type: 'text', text: r.text }], ...(r.error ? { isError: true } : {}) });
    });
  };

  const local = {
    initialize: (m) => {
      const asked = m.params && m.params.protocolVersion;
      const protocolVersion = versions.includes(asked) ? asked : versions[0];
      hello = { ...(m.params || {}), protocolVersion };
      answer(m.id, {
        protocolVersion,
        capabilities: { ...(list?.capabilities ?? { resources: {}, prompts: {} }), tools: { listChanged: true } },
        serverInfo: list?.serverInfo ?? { name: 'drydock', version: '0.0.0' },
        ...(list?.instructions ? { instructions: list.instructions } : {}),
      });
    },
    ping: (m) => answer(m.id, {}),
    'tools/list': (m) => answer(m.id, { tools: listed() }),
    'tools/call': (m) => (m.params && m.params.name === START_TOOL ? startDrydock(m) : pass(m)),
    // The app's lists while it is connected, the build's while it isn't.
    'resources/list': (m) => (app && app.live ? pass(m) : answer(m.id, { resources: list?.resources ?? [] })),
    'prompts/list': (m) => (app && app.live ? pass(m) : answer(m.id, { prompts: list?.prompts ?? [] })),
  };

  /** A message from Claude Code. */
  const fromClaude = (m) => {
    if (m.method !== undefined && m.id !== undefined) {
      if (!hello && m.method !== 'initialize' && m.method !== 'ping') return refuse(m.id, 'initialize comes first', -32600);
      const own = local[m.method];
      return void (own ? own(m) : pass(m));
    }
    if (m.method !== undefined) {
      // A notification.
      if (m.method === 'notifications/initialized') {
        initialized = true;
        return;
      }
      if (m.method === 'notifications/cancelled' && m.params) {
        for (const w of waiting) if (w.id === m.params.requestId) w.cancelled = true;
      }
      if (!app || !app.live) return;
      if (m.method === 'notifications/cancelled' && m.params) {
        for (const [k, f] of forwarded) {
          if (f.conn !== app || f.id !== m.params.requestId) continue;
          // Claude Code gave up on it: no answer goes back, and the app is told.
          settle(k);
          return app.send({ ...m, params: { ...m.params, requestId: k } });
        }
        return;
      }
      return app.send(m);
    }
    if (m.id !== undefined) {
      // Claude Code's answer to a request from the app.
      const r = appRequests.get(m.id);
      if (!r) return;
      appRequests.delete(m.id);
      if (app === r.conn) r.conn.send({ ...m, id: r.id });
    }
  };

  // Claude Code gone without closing our input first: nothing is left to answer.
  process.stdout.on('error', () => process.exit(0));
  lines(process.stdin, (l) => {
    let m;
    try {
      m = JSON.parse(l);
    } catch {
      return toClaude({ jsonrpc: '2.0', id: null, error: { code: -32700, message: 'Parse error' } });
    }
    if (m === null || typeof m !== 'object' || Array.isArray(m)) return toClaude({ jsonrpc: '2.0', id: null, error: { code: -32600, message: 'Invalid request' } });
    fromClaude(m);
  });
  // Claude Code closed its input: the session is over. Whatever is still on its way to Claude Code goes first.
  process.stdin.on('end', () => {
    if (app && app.socket) app.socket.destroy();
    process.stdout.write('', () => process.exit(0));
  });
}

module.exports = {
  run,
  settingsDir,
  settingsDirs,
  localPipe,
  lines,
  plainAbsolute,
  readLocation,
  resolved,
  ownedSafely,
  fileHash,
  intact,
  holdIntact,
  helloAuth,
  appProof,
  processAlive,
  startPlan,
  versionString,
  appEnv,
  NOT_RUNNING,
  LOST_CONNECTION,
  CALL_TIMED_OUT,
  OUT_OF_STEP,
  HANDSHAKE,
  START_TEXT,
  START_TOOL,
  LOCATION_FILE,
  WORKERS,
};
