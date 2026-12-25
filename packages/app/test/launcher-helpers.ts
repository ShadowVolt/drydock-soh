// SPDX-License-Identifier: MIT
// Shared by the launcher's test files (launcher*.test.ts): the rig that runs a real launcher, the hand-made app, and the
// stand-in for the packaged app.
import { chmodSync, chownSync, copyFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { createServer, type Socket } from 'node:net';
import { createHash, randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, afterEach, beforeAll, expect } from 'vitest';
import { createToolServer, type ToolHost } from '@drydock-soh/mcp';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { ToolListChangedNotificationSchema, type CallToolResult } from '@modelcontextprotocol/sdk/types.js';
import { LAUNCHER_LIST_FILE, launcherList, type LauncherList } from '../src/main/launcher-list';
import { APP_INSTRUCTIONS } from '../src/main/mcp-backend';
import { appProof, startEndpoint } from '../src/main/mcp-endpoint';
import { TEXT } from '../src/shared/text';

export const require = createRequire(import.meta.url);
/** The launcher's folder as the build copies it (package.json "build"): the entry file and what it loads. */
export const SOURCE_DIR = fileURLToPath(new URL('../launcher', import.meta.url));
/** Copies the launcher's folder into `dir`, as the build lays it out, and returns its entry file there. */
export function copyLauncher(dir: string): string {
  cpSync(SOURCE_DIR, dir, { recursive: true });
  return join(dir, 'drydock-mcp-app.cjs');
}

/** The build's list, read once per file by setupLauncherTests. */
export let list: LauncherList;

/** A stand-in for the app's tool host: it answers every call with the tool's name, or waits while `hold` is set. */
export function fakeHost(listed = list.tools.filter((t) => t.name !== 'request_file_access') as ToolHost['listed'], hold?: Promise<void>): ToolHost {
  return {
    listed,
    call: async (name) => {
      if (hold) await hold;
      return { text: `ran ${name}` };
    },
    requestFile: async () => 'no',
  };
}

/** start_drydock as the launcher lists it, after the app's tools. */
export const START_TOOL = {
  name: 'start_drydock',
  title: TEXT.claude.start.title,
  description: TEXT.claude.start.description,
  inputSchema: { type: 'object', properties: {}, additionalProperties: false },
  annotations: { title: TEXT.claude.start.title, readOnlyHint: false, destructiveHint: false, idempotentHint: true, openWorldHint: false },
};
export const withStart = (t: readonly unknown[]): unknown[] => [...t, START_TOOL];

export const textOf = (r: unknown): string => ((r as CallToolResult).content[0] as { text: string }).text;
export const isError = (r: unknown): boolean => (r as CallToolResult).isError === true;

/** One launcher, copied with its list into a folder as the build lays them out, and that folder as its settings folder. */
export interface Rig {
  dir: string;
  client: Client;
  transport: StdioClientTransport;
  listChanged: number;
  stderr: string;
  /** Starts the app's endpoint in the folder, on `host`. */
  startApp(host?: ToolHost): Promise<{ close(): Promise<void>; token: string; pipe: string }>;
  call(name: string): Promise<unknown>;
}

const rigs: { rig: Rig; apps: { close(): Promise<void> }[] }[] = [];

/** Call once at the top of a launcher test file: reads the build's list, and closes every rig after each test. */
export function setupLauncherTests(): void {
  beforeAll(async () => {
    list = await launcherList();
  });
  afterEach(async () => {
    for (const { rig, apps } of rigs.splice(0)) {
      await rig.client.close().catch(() => undefined);
      for (const a of apps) await a.close().catch(() => undefined);
      rmSync(rig.dir, { recursive: true, force: true });
    }
  });
}

export async function rig(o: { list?: LauncherList | null; env?: Record<string, string> } = {}): Promise<Rig> {
  const dir = mkdtempSync(join(tmpdir(), 'drydock-launcher-'));
  const launcher = copyLauncher(dir);
  const l = o.list === undefined ? list : o.list;
  if (l) writeFileSync(join(dir, LAUNCHER_LIST_FILE), JSON.stringify(l));
  const env = Object.fromEntries(Object.entries(process.env).filter((e): e is [string, string] => e[1] !== undefined));
  const transport = new StdioClientTransport({ command: process.execPath, args: [launcher], env: { ...env, DRYDOCK_USER_DATA: dir, ...o.env }, stderr: 'pipe' });
  const client = new Client({ name: 'launcher-test', version: '0' });
  const apps: { close(): Promise<void> }[] = [];
  const r: Rig = {
    dir,
    client,
    transport,
    listChanged: 0,
    stderr: '',
    async startApp(host = fakeHost()) {
      const app = await startEndpoint({
        dir,
        connect: (t) => void createToolServer(host, { instructions: APP_INSTRUCTIONS }).connect(t),
        log: () => undefined,
      });
      apps.push(app);
      return { close: () => app.close(), token: app.info.token, pipe: app.info.pipe };
    },
    call: (name) => client.callTool({ name, arguments: {} }, undefined, { timeout: 20_000 }),
  };
  rigs.push({ rig: r, apps });
  client.setNotificationHandler(ToolListChangedNotificationSchema, () => void r.listChanged++);
  await client.connect(transport);
  transport.stderr?.on('data', (b: Buffer) => (r.stderr += b.toString('utf8')));
  return r;
}

/**
 * A hand-made app on the real pipe or socket name, with its endpoint file in `dir` (naming this process, which runs):
 * it takes any hello, says `okLine` (made from the launcher's hello as it came; by default the app's own answer, a
 * nonce and the proof over both made with the file's token), answers initialize and tools/list, and hands every other
 * request to `onRequest`. `hellos` keeps each first line as the launcher sent it.
 */
/** The token fakeApp's endpoint file holds. */
export const FAKE_TOKEN = 'd'.repeat(64);

export async function fakeApp(
  dir: string,
  onRequest: (m: { id?: unknown; method?: string }, write: (s: string) => void) => void,
  okLine: string | ((said: Record<string, any>) => string) = (said) => {
    const mine = randomBytes(32).toString('hex');
    return `${JSON.stringify({ drydock: 1, ok: true, nonce: mine, proof: appProof(FAKE_TOKEN, String(said.nonce), mine) })}\n`;
  },
  okDelayMs = 0,
): Promise<{ readonly closed: boolean; badList: boolean; seen: { id?: unknown; method?: string; params?: any }[]; hellos: string[]; close(): Promise<void> }> {
  const pipe = process.platform === 'win32' ? `\\\\.\\pipe\\drydock-${randomBytes(8).toString('hex')}` : join(dir, 'mcp.sock');
  const seen: { id?: unknown; method?: string; params?: any }[] = [];
  const hellos: string[] = [];
  const sockets: Socket[] = [];
  let closed = false;
  const state = { badList: false };
  const server = createServer((s) => {
    sockets.push(s);
    s.on('error', () => undefined);
    s.on('close', () => void (closed = true));
    let buf = '';
    let shook = false;
    s.on('data', (b: Buffer) => {
      buf += b.toString('utf8');
      for (let nl = buf.indexOf('\n'); nl >= 0; nl = buf.indexOf('\n')) {
        const line = buf.slice(0, nl);
        buf = buf.slice(nl + 1);
        if (!shook) {
          shook = true;
          hellos.push(line);
          const said = typeof okLine === 'string' ? okLine : okLine(JSON.parse(line) as Record<string, any>);
          if (okDelayMs > 0) setTimeout(() => s.write(said), okDelayMs);
          else s.write(said);
          continue;
        }
        const m = JSON.parse(line) as { id?: unknown; method?: string };
        const reply = (result: unknown): void => void s.write(`${JSON.stringify({ jsonrpc: '2.0', id: m.id, result })}\n`);
        if (m.method === 'initialize') reply({ protocolVersion: list.protocolVersions[0], capabilities: { tools: {} }, serverInfo: { name: 'fake', version: '0' } });
        else if (m.method === 'tools/list') reply(state.badList ? { tools: 'none' } : { tools: list.tools });
        else if (m.id !== undefined) onRequest(m, (t) => void s.write(t));
        seen.push(m);
      }
    });
  });
  await new Promise<void>((res) => server.listen(pipe, () => res()));
  writeFileSync(join(dir, 'mcp-endpoint.json'), JSON.stringify({ pipe, token: FAKE_TOKEN, pid: process.pid, handshake: 2 }));
  return {
    seen,
    hellos,
    get badList() {
      return state.badList;
    },
    set badList(v: boolean) {
      state.badList = v;
    },
    get closed() {
      return closed;
    },
    close: async () => {
      for (const s of sockets) s.destroy();
      await new Promise<void>((res) => server.close(() => res()));
    },
  };
}

export const alive = (t: StdioClientTransport): boolean => t.pid !== null && (() => {
  try {
    process.kill(t.pid!, 0);
    return true;
  } catch {
    return false;
  }
})();

export type Core = {
  plainAbsolute(p: unknown, platform: NodeJS.Platform): boolean;
  readLocation(dirs: string[], platform: NodeJS.Platform): { exe: string } | 'none' | 'bad';
  resolved(p: string, platform: NodeJS.Platform): string | null;
  startPlan(exe: string, platform: NodeJS.Platform): { file: string; args: string[]; cwd: string; main?: string } | null;
  versionString(file: string, key: string): { text: string; offset: number } | null;
  appEnv(env: NodeJS.ProcessEnv): Record<string, string>;
  ownedSafely(st: { uid: number; mode: number }, uid: number, root?: boolean): boolean;
  fileHash(file: string, platform: NodeJS.Platform): string | null;
  intact(
    plan: { file: string; args: string[]; cwd: string; main?: string; asar?: string; workers?: string[] },
    rec: { sha256: string; mainSha256: string | null; asarSha256?: string | null; workerSha256?: Record<string, string> | null },
    platform: NodeJS.Platform,
  ): boolean;
  holdIntact(
    plan: { file: string; args: string[]; cwd: string },
    rec: { sha256: string; mainSha256: string | null },
    platform: NodeJS.Platform,
  ): { file: string; close(): void } | null;
  LOCATION_FILE: string;
  WORKERS: string[];
};
export const core = (): Core => require('../launcher/drydock-mcp-app-core.cjs') as Core;
export const onWindows = process.platform === 'win32';

/** Lays out a packaged app's code in `folder`, beside its executable: resources/app.asar and the unpacked workers. */
export const layout = (folder: string): void => {
  const unpacked = join(folder, 'resources', 'app.asar.unpacked', 'dist', 'main');
  mkdirSync(unpacked, { recursive: true });
  writeFileSync(join(folder, 'resources', 'app.asar'), 'the app');
  for (const w of core().WORKERS) writeFileSync(join(unpacked, w), `the ${w}`);
};

/**
 * A stand-in for the app: a copy of Node named as Drydock's executable (on Windows with its ProductName changed from
 * Node.js to Drydock, the same length, so the version resource keeps its shape). With no script argument and
 * NODE_OPTIONS requiring STAND_IN, it plays the app: a fake endpoint in its settings folder, as STANDIN_MODE says.
 */
export let standInDir: string;
export let standInExe: string;
export let standInScript: string;
/** Call once at the top of a file that starts the stand-in: builds it before the tests and removes it after. */
export function setupStandIn(): void {
  beforeAll(() => {
    standInDir = mkdtempSync(join(tmpdir(), 'drydock-standin-'));
    layout(standInDir);
    standInExe = join(standInDir, onWindows ? 'Drydock.exe' : 'drydock');
    copyFileSync(process.execPath, standInExe);
    if (onWindows) {
      const at = core().versionString(standInExe, 'ProductName');
      expect(at?.text).toBe('Node.js');
      const bytes = readFileSync(standInExe);
      Buffer.from('Drydock', 'utf16le').copy(bytes, at!.offset);
      writeFileSync(standInExe, bytes);
      expect(core().versionString(standInExe, 'ProductName')?.text).toBe('Drydock');
    } else {
      // Made the user's own, as an installed app is: run as root (the Linux machine), Node's copy keeps the source's owner,
      // here Node's tarball's account, and the launcher rightly refuses another account's file.
      chownSync(standInExe, process.getuid!(), process.getgid!());
      chmodSync(standInExe, 0o755);
    }
    standInScript = join(standInDir, 'stand-in.cjs');
    writeFileSync(
      standInScript,
      `'use strict';
  // Only the stand-in app: Node with no script. The launcher, which gets the same NODE_OPTIONS, has its script.
  if (process.argv.length === 1 && process.env.DRYDOCK_USER_DATA) {
  const fs = require('node:fs');
  const net = require('node:net');
  const path = require('node:path');
  const crypto = require('node:crypto');
  const dir = process.env.DRYDOCK_USER_DATA;
  const mode = process.env.STANDIN_MODE || 'on';
  fs.writeFileSync(path.join(dir, 'standin.pid'), String(process.pid));
  fs.appendFileSync(path.join(dir, 'standin.runs'), 'x');
  fs.writeFileSync(path.join(dir, 'standin.args'), JSON.stringify({ argv: process.argv, cwd: process.cwd(), runAsNode: process.env.ELECTRON_RUN_AS_NODE ?? null }));
  const watch = Number(process.env.STANDIN_WATCH);
  setInterval(() => {
    try {
      process.kill(watch, 0);
    } catch {
      process.exit(0);
    }
  }, 500);
  setTimeout(() => process.exit(0), 60000);
  if (mode === 'crash') process.exit(3);
  if (mode === 'exit0') process.exit(0);
  if (mode === 'on' || mode === 'late') {
    // 'late': the first two calls find no window yet, as just after a real start.
    let early = mode === 'late' ? 2 : 0;
    setTimeout(() => {
      const pipe = process.platform === 'win32' ? '\\\\\\\\.\\\\pipe\\\\drydock-' + crypto.randomBytes(8).toString('hex') : path.join(dir, 'mcp.sock');
      const tools = JSON.parse(fs.readFileSync(path.join(dir, 'drydock-mcp-app.json'), 'utf8')).tools;
      const server = net.createServer((s) => {
        let buf = '';
        let shook = false;
        s.on('error', () => undefined);
        s.on('data', (b) => {
          buf += b.toString('utf8');
          for (let nl = buf.indexOf('\\n'); nl >= 0; nl = buf.indexOf('\\n')) {
            const line = buf.slice(0, nl);
            buf = buf.slice(nl + 1);
            if (!shook) {
              shook = true;
              const nonce = JSON.parse(line).nonce;
              const mine = crypto.randomBytes(32).toString('hex');
              const proof = crypto.createHmac('sha256', 'e'.repeat(64)).update('drydock-server\\n' + nonce + '\\n' + mine).digest('hex');
              s.write(JSON.stringify({ drydock: 1, ok: true, nonce: mine, proof }) + '\\n');
              continue;
            }
            const m = JSON.parse(line);
            if (m.id === undefined) continue;
            const reply = (result) => s.write(JSON.stringify({ jsonrpc: '2.0', id: m.id, result }) + '\\n');
            if (m.method === 'initialize') reply({ protocolVersion: m.params.protocolVersion, capabilities: { tools: {} }, serverInfo: { name: 'stand-in', version: '0' } });
            else if (m.method === 'tools/list') reply({ tools });
            else if (m.method === 'tools/call' && early > 0 && early--) reply({ isError: true, content: [{ type: 'text', text: 'No Drydock window is open.' }] });
            else if (m.method === 'tools/call') reply({ content: [{ type: 'text', text: 'Design: Stand-in.SoH\\nran ' + m.params.name }] });
            else reply({});
          }
        });
      });
      server.listen(pipe, () => fs.writeFileSync(path.join(dir, 'mcp-endpoint.json'), JSON.stringify({ pipe, token: 'e'.repeat(64), pid: process.pid, handshake: 2 })));
    }, 300);
  }
  }
  `,
    );
  });
  afterAll(() => rmSync(standInDir, { recursive: true, force: true }));
}

/** Ends the stand-in that started in `dir`, if one did. */
export const stopStandIn = (dir: string): void => {
  const file = join(dir, 'standin.pid');
  if (!existsSync(file)) return;
  try {
    process.kill(Number(readFileSync(file, 'utf8')));
  } catch {
    // Gone already.
  }
};

/**
 * A rig whose launcher can start the stand-in, in STANDIN_MODE `mode`. The stand-in's settings folder is the rig's
 * (DRYDOCK_USER_DATA, which the started app inherits). ELECTRON_RUN_AS_NODE is set as the packaged route sets it.
 */
export const standInRig = (mode: 'on' | 'late' | 'off' | 'crash' | 'exit0', startMs = 15_000): Promise<Rig> =>
  rig({
    env: {
      NODE_OPTIONS: `--require "${standInScript.replaceAll("\\", "/")}"`,
      STANDIN_MODE: mode,
      STANDIN_WATCH: String(process.pid),
      DRYDOCK_LAUNCHER_START_MS: String(startMs),
      ELECTRON_RUN_AS_NODE: '1',
    },
  });
/** The file's SHA-256, as the app records it; a made-up one for a path that isn't a file. */
const standInHash = new Map<string, string>();
export const sha = (file: unknown): string => {
  try {
    // The stand-in itself is never changed once it is built (the tests change copies of it), so its hash is taken once.
    if (file === standInExe && standInHash.has(standInExe)) return standInHash.get(standInExe)!;
    const hash = createHash('sha256').update(readFileSync(file as string)).digest('hex');
    if (file === standInExe) standInHash.set(standInExe, hash);
    return hash;
  } catch {
    return '0'.repeat(64);
  }
};
/** The packaged app's code beside an executable, as electron-builder lays it out (startPlan's fixed rule). */
export const codeOf = (exe: string): { asar: string; workers: Record<string, string> } => {
  const resources = join(dirname(exe), 'resources');
  return { asar: join(resources, 'app.asar'), workers: Object.fromEntries(core().WORKERS.map((w) => [w, join(resources, 'app.asar.unpacked', 'dist', 'main', w)])) };
};
/** Records `exe` as the app does, with its hash as it is now (or `hash`), and its app.asar's and workers'. */
export const record = (dir: string, exe: unknown, hash = sha(exe)): void => {
  const code = typeof exe === 'string' ? codeOf(exe) : null;
  const hashes = code ? { asarSha256: sha(code.asar), workerSha256: Object.fromEntries(Object.entries(code.workers).map(([w, f]) => [w, sha(f)])) } : {};
  writeFileSync(join(dir, core().LOCATION_FILE), JSON.stringify({ drydock: 1, exe, sha256: hash, ...hashes }));
};
export const start = (r: Rig, args: Record<string, unknown> = {}): Promise<unknown> => r.client.callTool({ name: 'start_drydock', arguments: args }, undefined, { timeout: 30_000 });
