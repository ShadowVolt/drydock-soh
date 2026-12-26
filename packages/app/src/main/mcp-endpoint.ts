// SPDX-License-Identifier: MIT
// The app's MCP endpoint for Claude Code: a local socket (Linux, Mac) or named pipe (Windows), never a TCP port, that
// only a connection sending this launch's token first gets through. It is off until the user switches it on
// (EndpointSwitch, the one place it is started and stopped); while off nothing listens and no endpoint file exists.
// Claude Code reaches it through the launcher (launcher/drydock-mcp-app.cjs), which reads the endpoint file. No
// Electron here: main.ts passes the folder and what to do with a connection.
import { createHash, createHmac, randomBytes, timingSafeEqual } from 'node:crypto';
import { chmodSync, createReadStream, lstatSync, mkdirSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, type Server as NetServer, type Socket } from 'node:net';
import { dirname, join } from 'node:path';
import { ReadBuffer, serializeMessage } from '@modelcontextprotocol/sdk/shared/stdio.js';
import type { Transport } from '@modelcontextprotocol/sdk/shared/transport.js';
import { LATEST_PROTOCOL_VERSION, type JSONRPCMessage } from '@modelcontextprotocol/sdk/types.js';
import type { Settings } from '../shared/ipc';
import { TEXT } from '../shared/text';
import { PINNED_WORKERS, type PinnedWorker } from './worker-pins';

/**
 * What the endpoint file holds: where to connect, the token both sides prove they hold, the app's process id, and the
 * handshake it speaks (HANDSHAKE), so a launcher of another version can tell before it sends anything.
 */
export interface EndpointInfo {
  pipe: string;
  token: string;
  pid: number;
  handshake: typeof HANDSHAKE;
}

/**
 * The handshake this app speaks (launcher/drydock-mcp-app-core.cjs keeps the same number): 2 is helloAuth and
 * appProof, with the token never sent. Older launchers sent the token itself and named no handshake.
 */
export const HANDSHAKE = 2;

export const ENDPOINT_FILE = 'mcp-endpoint.json';
/** How long a new connection has to send its token line. */
export const HANDSHAKE_WAIT_MS = 5000;
/** The longest token line taken; a connection that sends more before a newline is dropped. */
const MAX_HANDSHAKE_BYTES = 1024;
/** The socket's name in the settings folder (not Windows, which uses a named pipe). */
const SOCKET_NAME = 'mcp.sock';
/** The most connections that may wait on the handshake at once; more are closed as they arrive. */
export const MAX_WAITING = 8;

/**
 * Removes an endpoint file and socket left in `dir` by a run that crashed or quit mid-start, so none is there while the
 * endpoint is off. Safe while no other copy of the app runs on this folder (the single-instance lock).
 */
export function clearStaleEndpoint(dir: string): void {
  rmSync(join(dir, ENDPOINT_FILE), { force: true });
  try {
    if (!lstatSync(join(dir, SOCKET_NAME)).isDirectory()) rmSync(join(dir, SOCKET_NAME), { force: true });
  } catch {
    // Not there.
  }
}

const message = (e: unknown): string => (e instanceof Error ? e.message : String(e));

/** Writes `text` to `file` through a temporary file and a rename, readable and writable by the user alone. */
function writePrivate(file: string, text: string): void {
  const tmp = `${file}.${randomBytes(6).toString('hex')}.tmp`;
  try {
    writeFileSync(tmp, text, { mode: 0o600, flag: 'wx' });
    renameSync(tmp, file);
  } catch (e) {
    rmSync(tmp, { force: true });
    throw e;
  }
}

/**
 * The file where the app records its own executable at each start (writeAppLocation), so the launcher's start_drydock
 * can start it while it is closed. The launcher reads it with the same care as the endpoint file.
 */
export const LOCATION_FILE = 'app-location.json';

/**
 * What starts this app again: its own executable (process.execPath), or, run from an AppImage, the AppImage file
 * (APPIMAGE), since the executable sits in a mount that goes when the app closes. From a checkout (electron .) it is
 * Electron's executable; the launcher adds the app folder it finds beside it, never an argument from the file.
 */
export function appLocation(o: { execPath: string; env: Record<string, string | undefined> }): string {
  const image = o.env['APPIMAGE'];
  return image !== undefined && image !== '' ? image : o.execPath;
}

/** The files that hold the app's code, beside what starts it (appLocation), as appFiles finds them. */
export interface AppFiles {
  exe: string;
  /** From a checkout, the build's entry, dist/main/main.js, which Electron runs. */
  main: string | null;
  /** Packaged (not an AppImage), resources/app.asar beside the executable, which holds main.js. */
  asar: string | null;
  /** The worker threads' files and the script sandbox's .wasm, by name (PINNED_WORKERS); none in an AppImage. */
  workers: Record<PinnedWorker, string> | null;
}

/**
 * The app's files, by the same fixed rule the launcher uses from the executable alone (startPlan in
 * launcher/drydock-mcp-app-core.cjs): an AppImage is one file; packaged, resources/app.asar and the workers in
 * resources/app.asar.unpacked/dist/main beside the executable; from a checkout, the app folder's dist/main/main.js and
 * the workers beside it.
 */
export function appFiles(o: { execPath: string; env: Record<string, string | undefined>; packaged: boolean; appPath: string }): AppFiles {
  const exe = appLocation(o);
  if (exe !== o.execPath) return { exe, main: null, asar: null, workers: null };
  const code = o.packaged ? join(dirname(o.execPath), 'resources', 'app.asar.unpacked', 'dist', 'main') : join(o.appPath, 'dist', 'main');
  const workers = Object.fromEntries(PINNED_WORKERS.map((w) => [w, join(code, w)])) as Record<PinnedWorker, string>;
  return o.packaged
    ? { exe, main: null, asar: join(dirname(o.execPath), 'resources', 'app.asar'), workers }
    : { exe, main: join(code, 'main.js'), asar: null, workers };
}

/**
 * What LOCATION_FILE holds: the executable and its SHA-256, taken at this start, and the SHA-256 of each file that
 * holds the app's code (AppFiles): from a checkout the build's entry, packaged app.asar, and the workers. The launcher
 * hashes the files again just before it starts the app and refuses on any difference, so a file swapped or edited
 * since (an update or a new build included) isn't run until Drydock is started by hand once more.
 */
export interface LocationRecord {
  drydock: 1;
  exe: string;
  sha256: string;
  mainSha256?: string;
  asarSha256?: string;
  workerSha256?: Record<PinnedWorker, string>;
}

/** Records `rec` as the app's location in `dir` (LOCATION_FILE), atomically and readable by the user alone. */
export function writeAppLocation(dir: string, rec: LocationRecord): void {
  mkdirSync(dir, { recursive: true });
  writePrivate(join(dir, LOCATION_FILE), `${JSON.stringify(rec)}\n`);
}

/**
 * A file's SHA-256 in hex, read as a stream so the app's start isn't held up. Electron's own file calls treat an .asar
 * file as a folder, so main.ts passes `open` from original-fs.
 */
export function sha256File(file: string, open: (f: string) => NodeJS.ReadableStream = createReadStream): Promise<string> {
  return new Promise((resolve, reject) => {
    const h = createHash('sha256');
    open(file)
      .on('error', reject)
      .on('data', (b) => h.update(b))
      .on('end', () => resolve(h.digest('hex')));
  });
}

/**
 * Hashes the app's files (appFiles) and records them in `dir` (writeAppLocation). Run in the background at each start.
 * When a file can't be hashed or the record can't be written, an older record is removed, so start_drydock doesn't
 * start an earlier copy.
 */
export async function recordAppLocation(
  dir: string,
  at: Pick<AppFiles, 'exe' | 'main'> & Partial<Pick<AppFiles, 'asar' | 'workers'>>,
  hash: (file: string) => Promise<string> = sha256File,
): Promise<void> {
  try {
    const sha256 = await hash(at.exe);
    const rec: LocationRecord = { drydock: 1, exe: at.exe, sha256 };
    if (at.main != null) rec.mainSha256 = await hash(at.main);
    if (at.asar != null) rec.asarSha256 = await hash(at.asar);
    if (at.workers != null) {
      const w = {} as Record<PinnedWorker, string>;
      for (const name of PINNED_WORKERS) w[name] = await hash(at.workers[name]);
      rec.workerSha256 = w;
    }
    writeAppLocation(dir, rec);
  } catch (e) {
    rmSync(join(dir, LOCATION_FILE), { force: true });
    throw e;
  }
}

/** Removes whatever is at `p` (a stale socket or file), unless it is a folder. */
function removeStale(p: string): void {
  try {
    if (lstatSync(p).isDirectory()) throw new Error(`${p} is a folder, so the endpoint can't use that name`);
  } catch (e) {
    if ((e as NodeJS.ErrnoException).code === 'ENOENT') return;
    throw e;
  }
  rmSync(p, { force: true });
}

/**
 * The handshake's labels, one per direction, so neither side's message can be made from the other's. The token never
 * goes on the wire: each side sends an HMAC-SHA256 keyed by it. The launcher (launcher/drydock-mcp-app-core.cjs) makes
 * the same.
 */
const HELLO_LABEL = 'drydock-client';
const OK_LABEL = 'drydock-server';
/** A nonce as both sides send it: 32 random bytes in hex. */
const NONCE = /^[0-9a-f]{64}$/;

/** The launcher's hello: HMAC-SHA256, keyed by the token, of the client label and the launcher's nonce, in hex. */
export function helloAuth(token: string, nonce: string): string {
  return createHmac('sha256', token).update(`${HELLO_LABEL}\n${nonce}`).digest('hex');
}

/**
 * The app's answer: HMAC-SHA256, keyed by the token, of the server label, the launcher's nonce and the app's own, in
 * hex. It shows the launcher that this is the app that wrote the endpoint file, not a process that took the name of a
 * pipe left by a crashed run.
 */
export function appProof(token: string, nonce: string, appNonce: string): string {
  return createHmac('sha256', token).update(`${OK_LABEL}\n${nonce}\n${appNonce}`).digest('hex');
}

/** Whether `a` is the hex string `b`, compared in constant time. */
function sameHex(a: unknown, b: string): boolean {
  if (typeof a !== 'string') return false;
  const x = Buffer.from(a, 'utf8');
  const y = Buffer.from(b, 'utf8');
  return x.length === y.length && timingSafeEqual(x, y);
}

/**
 * The handshake `line`, when it proves the sender holds `token`: `{ nonce }`, the launcher's nonce to answer. A line
 * of the launchers before this handshake (`{ token }`, the token itself, with or without a nonce) is `{ legacy }`.
 * Null for any other line, a wrong proof or token and a malformed nonce included.
 */
function goodHandshake(line: Buffer, token: string): { nonce: string } | { legacy: string | null } | null {
  let said: unknown;
  try {
    said = JSON.parse(line.toString('utf8'));
  } catch {
    return null;
  }
  if (said === null || typeof said !== 'object' || Array.isArray(said)) return null;
  const o = said as Record<string, unknown>;
  if (o.drydock !== 1) return null;
  if (o.token !== undefined) {
    if (!sameHex(o.token, token)) return null;
    if (o.nonce === undefined) return { legacy: null };
    return typeof o.nonce === 'string' && NONCE.test(o.nonce) ? { legacy: o.nonce } : null;
  }
  if (typeof o.nonce !== 'string' || !NONCE.test(o.nonce)) return null;
  return sameHex(o.auth, helloAuth(token, o.nonce)) ? { nonce: o.nonce } : null;
}

/**
 * The ok line for a good hello: for a current launcher a nonce of the app's own and appProof over both; for an older
 * one, its own form (the old proof, HMAC of its nonce keyed by the token, when it sent one).
 */
function okLine(token: string, hello: { nonce: string } | { legacy: string | null }): string {
  if ('nonce' in hello) {
    const mine = randomBytes(32).toString('hex');
    return `${JSON.stringify({ drydock: 1, ok: true, nonce: mine, proof: appProof(token, hello.nonce, mine) })}\n`;
  }
  const proof = hello.legacy !== null ? { proof: createHmac('sha256', token).update(hello.legacy).digest('hex') } : {};
  return `${JSON.stringify({ drydock: 1, ok: true, ...proof })}\n`;
}

/**
 * The MCP transport over a socket that has passed the handshake: newline-delimited JSON, read with the SDK's
 * ReadBuffer and written with its serializeMessage, as its stdio transport does.
 */
export function socketTransport(s: Socket): Transport {
  const buffer = new ReadBuffer();
  let started = false;
  const t: Transport = {
    async start() {
      if (started) throw new Error('this socket transport has already started');
      started = true;
      s.on('data', (chunk: Buffer) => {
        try {
          buffer.append(chunk);
        } catch (e) {
          t.onerror?.(e instanceof Error ? e : new Error(message(e)));
          s.destroy();
          return;
        }
        for (;;) {
          let m: JSONRPCMessage | null;
          try {
            m = buffer.readMessage();
          } catch (e) {
            t.onerror?.(e instanceof Error ? e : new Error(message(e)));
            continue;
          }
          if (m === null) break;
          t.onmessage?.(m);
        }
      });
      s.on('error', (e) => t.onerror?.(e));
      s.on('close', () => {
        buffer.clear();
        t.onclose?.();
      });
      s.resume();
    },
    send(m) {
      return new Promise<void>((resolve, reject) => {
        if (s.destroyed || !s.writable) return reject(new Error('the connection is closed'));
        s.write(serializeMessage(m), (e) => (e ? reject(e) : resolve()));
      });
    },
    async close() {
      s.destroy();
    },
  };
  return t;
}

/** The one tool an out-of-step launcher lists: a name no Drydock tool has, so an old list's names can't match it. */
const OUT_OF_STEP_TOOL = 'drydock_needs_update';

/**
 * A connection from a launcher older than this handshake, one that sends the token itself (so whatever holds a stale
 * pipe's name learns it). It isn't served, so that it gets replaced: initialize carries TEXT.claude.outOfStep as the
 * server's instructions, the tool list is one stub tool (OUT_OF_STEP_TOOL) described by it, every tool call is answered
 * with it, and any other request is refused with it. With no tool at all, Claude would likely say it has no Drydock
 * tools; a tool is what it reaches for, and a tool's answer gets passed on.
 */
function refuseOutOfStep(s: Socket): void {
  const text = TEXT.claude.outOfStep;
  const t = socketTransport(s);
  const send = (m: JSONRPCMessage): void => void t.send(m).catch(() => undefined);
  t.onmessage = (m) => {
    if (!('method' in m) || !('id' in m)) return;
    const { id } = m;
    if (m.method === 'initialize') {
      const asked = (m.params as { protocolVersion?: unknown } | undefined)?.protocolVersion;
      const protocolVersion = typeof asked === 'string' ? asked : LATEST_PROTOCOL_VERSION;
      return send({ jsonrpc: '2.0', id, result: { protocolVersion, capabilities: { tools: {} }, serverInfo: { name: SERVER_NAME, version: '0' }, instructions: text } });
    }
    if (m.method === 'ping') return send({ jsonrpc: '2.0', id, result: {} });
    if (m.method === 'tools/list') {
      return send({ jsonrpc: '2.0', id, result: { tools: [{ name: OUT_OF_STEP_TOOL, description: text, inputSchema: { type: 'object', properties: {} } }] } });
    }
    if (m.method === 'tools/call') return send({ jsonrpc: '2.0', id, result: { isError: true, content: [{ type: 'text', text }] } });
    send({ jsonrpc: '2.0', id, error: { code: -32603, message: text } });
  };
  void t.start();
}

export interface EndpointOptions {
  /** The settings folder: the socket and the endpoint file go here. */
  dir: string;
  platform?: NodeJS.Platform;
  /** A connection that passed the handshake, as an MCP transport. */
  connect(t: Transport): void;
  log(m: string): void;
  /** The handshake's timer; default setTimeout/clearTimeout. Returns its cancel. Tests pass their own and fire it. */
  setTimer?(fn: () => void, ms: number): () => void;
  /** Removes a file; default rmSync with force. Tests pass one that fails. */
  remove?(path: string): void;
}

const defaultTimer = (fn: () => void, ms: number): (() => void) => {
  const t = setTimeout(fn, ms);
  t.unref?.();
  return () => clearTimeout(t);
};

/**
 * Starts listening: a socket `<dir>/mcp.sock` (an old one is removed first; the user's alone) or, on Windows, a named
 * pipe with a random name. Then writes the endpoint file with a new token. A connection must send
 * `{"drydock":1,"nonce":"<64 hex digits>","auth":"<helloAuth(token, nonce)>"}` and a newline first, within
 * HANDSHAKE_WAIT_MS and 1024 bytes; anything else and it is closed with nothing sent. After a good line the app answers
 * `{"drydock":1,"ok":true,"nonce":"<its own>","proof":"<appProof(token, nonce, its own)>"}` and the rest is MCP.
 * `close` ends every connection, stops listening and removes the socket and the endpoint file.
 */
export async function startEndpoint(o: EndpointOptions): Promise<{ info: EndpointInfo; close(): Promise<void> }> {
  const platform = o.platform ?? process.platform;
  const setTimer = o.setTimer ?? defaultTimer;
  const remove = o.remove ?? ((p: string): void => rmSync(p, { force: true }));
  const token = randomBytes(32).toString('hex');
  const onWindows = platform === 'win32';
  const pipe = onWindows ? `\\\\.\\pipe\\drydock-${randomBytes(8).toString('hex')}` : join(o.dir, SOCKET_NAME);
  const file = join(o.dir, ENDPOINT_FILE);
  const sockets = new Set<Socket>();
  /** The connections that haven't passed the handshake yet. */
  let waiting = 0;
  let closed = false;

  const server: NetServer = createServer({ pauseOnConnect: false }, (s) => {
    if (closed || waiting >= MAX_WAITING) return void s.destroy();
    waiting++;
    sockets.add(s);
    s.on('close', () => sockets.delete(s));
    s.on('error', () => undefined);
    let line = Buffer.alloc(0);
    let done = false;
    const settle = (): void => {
      done = true;
      waiting--;
      cancel();
    };
    s.on('close', () => {
      if (!done) settle();
    });
    const drop = (): void => {
      if (done) return;
      settle();
      s.destroy();
    };
    const cancel = setTimer(drop, HANDSHAKE_WAIT_MS);
    const onData = (chunk: Buffer): void => {
      if (done) return;
      line = Buffer.concat([line, chunk]);
      const nl = line.indexOf(0x0a);
      if (nl < 0) {
        if (line.length > MAX_HANDSHAKE_BYTES) drop();
        return;
      }
      const hello = nl > MAX_HANDSHAKE_BYTES ? null : goodHandshake(line.subarray(0, nl), token);
      if (hello === null) return drop();
      settle();
      s.off('data', onData);
      s.pause();
      const rest = line.subarray(nl + 1);
      if (rest.length > 0) s.unshift(rest);
      s.write(okLine(token, hello));
      if ('legacy' in hello) {
        o.log('a Claude Code launcher from an older Drydock extension connected; it was told to update');
        return refuseOutOfStep(s);
      }
      try {
        o.connect(socketTransport(s));
      } catch (e) {
        o.log(`a Claude Code connection couldn't start: ${message(e)}`);
        s.destroy();
      }
    };
    s.on('data', onData);
  });

  mkdirSync(o.dir, { recursive: true });
  if (!onWindows) removeStale(pipe);
  await new Promise<void>((resolve, reject) => {
    const failed = (e: Error): void => reject(e);
    server.once('error', failed);
    // The socket is made with no access for others (umask), then chmod makes sure of it.
    let umask: number | null = null;
    try {
      if (!onWindows) umask = process.umask(0o177);
    } catch {
      umask = null;
    }
    try {
      server.listen(pipe, () => {
        server.off('error', failed);
        resolve();
      });
    } finally {
      if (umask !== null) process.umask(umask);
    }
  });
  server.on('error', (e) => o.log(`the Claude Code endpoint failed: ${message(e)}`));
  const info: EndpointInfo = { pipe, token, pid: process.pid, handshake: HANDSHAKE };
  try {
    if (!onWindows) chmodSync(pipe, 0o600);
    writePrivate(file, `${JSON.stringify(info)}\n`);
  } catch (e) {
    closed = true;
    await new Promise<void>((r) => server.close(() => r()));
    if (!onWindows) rmSync(pipe, { force: true });
    throw e;
  }

  return {
    info,
    async close() {
      if (closed) return;
      closed = true;
      // Every step runs whatever the one before did; the first failure is thrown at the end.
      let failure: unknown = null;
      const step = (fn: () => void): void => {
        try {
          fn();
        } catch (e) {
          failure ??= e;
        }
      };
      // The file first, so no launcher reads it while the endpoint goes.
      step(() => remove(file));
      step(() => {
        for (const s of sockets) s.destroy();
        sockets.clear();
      });
      await new Promise<void>((r) => server.close(() => r()));
      if (!onWindows) step(() => remove(pipe));
      if (failure !== null) throw failure;
    },
  };
}

/** The server's name on every route: the extension's manifest name, the command's and the .mcp.json entry's. */
export const SERVER_NAME = 'drydock';

/**
 * The command that adds the app's server to Claude Code, for this install: packaged, the app's own executable runs the
 * launcher as Node (ELECTRON_RUN_AS_NODE); from a checkout, node runs the built launcher. Built at run time from the
 * paths the app has; never stored.
 */
export function connectCommand(o: { packaged: boolean; execPath: string; launcher: string }): string {
  return o.packaged
    ? `claude mcp add ${SERVER_NAME} -e ELECTRON_RUN_AS_NODE=1 -- "${o.execPath}" "${o.launcher}"`
    : `claude mcp add ${SERVER_NAME} -- node "${o.launcher}"`;
}

/**
 * The same server as a `.mcp.json` entry to copy into a project, for this install as connectCommand has it. Built at
 * run time from the paths the app has; never stored.
 */
export function mcpJsonEntry(o: { packaged: boolean; execPath: string; launcher: string }): string {
  const server = o.packaged
    ? { command: o.execPath, args: [o.launcher], env: { ELECTRON_RUN_AS_NODE: '1', NODE_OPTIONS: '' } }
    : { command: 'node', args: [o.launcher], env: { NODE_OPTIONS: '' } };
  return JSON.stringify({ mcpServers: { [SERVER_NAME]: server } }, null, 2);
}

/** What a button of the Connect AI Assistant box does. */
export type ConnectChoice = 'agInstall' | 'agUpdate' | 'agRemove' | 'show' | 'copyCommand' | 'copyJson' | 'others' | 'turnOff' | 'close';

const LABEL = (): Record<ConnectChoice, string> => {
  const t = TEXT.claude;
  const a = TEXT.aiAssistant;
  return {
    agInstall: a.installPluginFull,
    agUpdate: a.updatePluginFull,
    agRemove: a.removePluginFull,
    show: t.showExtension,
    copyCommand: t.copyCommand,
    copyJson: a.copyMcpJson,
    others: t.otherWays,
    turnOff: t.turnOff,
    close: t.close,
  };
};

/**
 * The Connect AI Assistant box: short and calm. Offers Antigravity plugin install/update/remove alongside Claude's
 * primary route (desktop extension on Windows, CLI command elsewhere). Other routes are behind "Other ways to connect…"
 * (otherWaysBox). `choices[i]` is what button i does.
 */
export function connectBox(o: {
  command: string;
  platform: NodeJS.Platform;
  agStatus?: { installed: boolean; upToDate: boolean };
}): { detail: string; buttons: string[]; choices: ConnectChoice[] } {
  const t = TEXT.claude;
  const a = TEXT.aiAssistant;
  const desktop = o.platform === 'win32';
  const agChoice: ConnectChoice = !o.agStatus?.installed ? 'agInstall' : !o.agStatus.upToDate ? 'agUpdate' : 'agRemove';
  const agState = !o.agStatus?.installed ? a.pluginNotInstalled : !o.agStatus.upToDate ? a.pluginOutdated : a.pluginInstalled;
  const choices: ConnectChoice[] = [agChoice, ...(desktop ? (['show'] as const) : (['copyCommand'] as const)), 'others', 'turnOff', 'close'];
  const label = LABEL();
  const claudeDetail = desktop ? `${t.desktopRoute}\n${t.restartClaude}` : `${t.commandRoute}\n${o.command}`;
  return {
    detail: `${a.pluginTitle}: ${agState}. ${a.agyPluginNote}\n\n${claudeDetail}`,
    buttons: choices.map((c) => label[c]),
    choices,
  };
}

/** The box behind "Other ways to connect…": the Claude command and the universal MCP JSON entry (with NODE_OPTIONS cleared). */
export function otherWaysBox(o: { command: string; json: string }): { detail: string; buttons: string[]; choices: ConnectChoice[] } {
  const t = TEXT.claude;
  const a = TEXT.aiAssistant;
  const choices: ConnectChoice[] = ['copyCommand', 'copyJson', 'close'];
  const label = LABEL();
  return {
    detail: `${t.commandRoute}
${o.command}

${a.mcpJsonRoute}
${o.json}`,
    buttons: choices.map((c) => label[c]),
    choices,
  };
}

/**
 * The message box options for a Connect Claude Code box (connectBox, otherWaysBox): Close is both the default and the
 * cancel button, and an answer outside `choices` reads as Close (choiceOf). A window that closes while the box is up
 * over it answers the cancel button (question-overlay.ts), so Preferences closing during the box answers Close: the
 * endpoint stays as it was, nothing is copied or shown. That is kept on purpose.
 */
export function connectQuestion(box: { detail: string; buttons: string[]; choices: ConnectChoice[] }, title: string, message: string) {
  const close = box.choices.indexOf('close');
  return { type: 'info' as const, title, message, detail: box.detail, buttons: box.buttons, defaultId: close, cancelId: close, noLink: true };
}

/** The choice of a Connect Claude Code box's answer: the button's, Close for anything else. */
export function choiceOf(box: { choices: ConnectChoice[] }, response: number): ConnectChoice {
  return box.choices[response] ?? 'close';
}

/**
 * The one place the endpoint is started and stopped, and the setting that remembers it. Off until switched on; init
 * brings it up at app start only when the setting says it was on.
 */
export class EndpointSwitch {
  private running: { info: EndpointInfo; close(): Promise<void> } | null = null;
  private queue: Promise<unknown> = Promise.resolve();

  constructor(
    private readonly o: {
      settings: { read(): Settings; update(patch: Partial<Settings>): Settings };
      start(): Promise<{ info: EndpointInfo; close(): Promise<void> }>;
      /** Told after every switch, and after one that failed, with whether it is on now. */
      changed?(on: boolean): void;
      /** Removes an endpoint file and socket a crashed run left (clearStaleEndpoint); called whenever it isn't started. */
      clearStale?(): void;
    },
  ) {}

  get on(): boolean {
    return this.running !== null;
  }

  /** The endpoint's details while it is on. */
  get info(): EndpointInfo | null {
    return this.running?.info ?? null;
  }

  /** At app start: starts it only when the setting is on. A start that fails rejects and leaves the setting as it is. */
  init(): Promise<void> {
    return this.inTurn(async () => {
      if (this.running) return;
      if (this.o.settings.read().claudeEndpoint !== true) return this.clearStale();
      try {
        this.running = await this.o.start();
      } catch (e) {
        this.clearStale();
        throw e;
      } finally {
        this.o.changed?.(this.on);
      }
    });
  }

  /** Starts or closes it and remembers the choice; a start that fails leaves the setting off and rejects with the reason. */
  set(on: boolean): Promise<void> {
    return this.inTurn(async () => {
      try {
        if (on) {
          if (!this.running) {
            try {
              this.running = await this.o.start();
            } catch (e) {
              this.remember(false);
              this.clearStale();
              throw e;
            }
          }
          try {
            this.o.settings.update({ claudeEndpoint: true });
          } catch (e) {
            // Not remembered: switched off again, so what runs matches what the next start will do.
            await this.stopAndClear().catch(() => undefined);
            throw e;
          }
          return;
        }
        try {
          await this.stopAndClear();
        } finally {
          this.remember(false);
        }
      } finally {
        this.o.changed?.(this.on);
      }
    });
  }

  /**
   * Closes it without changing the setting (on quit). The endpoint file goes at once, before this returns, since quit
   * doesn't wait; a start still in progress is closed when it finishes.
   */
  close(): Promise<void> {
    const now = this.stop();
    return this.inTurn(async () => {
      await now;
      await this.stop();
    });
  }

  private async stop(): Promise<void> {
    const r = this.running;
    this.running = null;
    await r?.close();
  }

  /**
   * stop(), and when the endpoint's own close failed (its file couldn't be removed, say), the stale clean-up once more,
   * so the file goes with the switch and not at the next start. Rejects only when that fails too.
   */
  private async stopAndClear(): Promise<void> {
    try {
      await this.stop();
    } catch (e) {
      if (!this.o.clearStale) throw e;
      try {
        this.o.clearStale();
      } catch {
        throw e;
      }
    }
  }

  private clearStale(): void {
    try {
      this.o.clearStale?.();
    } catch {
      // Left for the next start, which replaces both.
    }
  }

  private remember(on: boolean): void {
    try {
      this.o.settings.update({ claudeEndpoint: on });
    } catch {
      // A settings file that can't be written is left alone (SettingsStore.update); the endpoint is off all the same.
    }
  }

  private inTurn(fn: () => Promise<void>): Promise<void> {
    const run = this.queue.then(fn, fn);
    this.queue = run.catch(() => undefined);
    return run;
  }
}
