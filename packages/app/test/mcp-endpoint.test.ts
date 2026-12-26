// SPDX-License-Identifier: MIT
import { spawn, type ChildProcessWithoutNullStreams } from 'node:child_process';
import { createHash, createHmac, randomBytes } from 'node:crypto';
import { createRequire } from 'node:module';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { connect as netConnect, type Socket } from 'node:net';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createToolServer, FileRequests } from '@drydock-soh/mcp';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import type { Transport } from '@modelcontextprotocol/sdk/shared/transport.js';
import { appToolHost } from '../src/main/mcp-backend';
import { asTab, asWin } from '../src/main/tabs';
import { appFiles, appLocation, appProof, HANDSHAKE, helloAuth, recordAppLocation, clearStaleEndpoint, connectBox, LOCATION_FILE, writeAppLocation, otherWaysBox, connectCommand, EndpointSwitch, ENDPOINT_FILE, mcpJsonEntry, HANDSHAKE_WAIT_MS, MAX_WAITING, socketTransport, startEndpoint, type EndpointInfo } from '../src/main/mcp-endpoint';
import { DEFAULT_SETTINGS } from '../src/main/settings';
import { WindowFiles } from '../src/main/window-files';
import type { Settings } from '../src/shared/ipc';
import { TEXT } from '../src/shared/text';

const LAUNCHER = fileURLToPath(new URL('../launcher/drydock-mcp-app.cjs', import.meta.url));
// A launcher run from a checkout has no list file, so it says its own copies (launcher.test.ts holds them to TEXT).
const said = createRequire(import.meta.url)('../launcher/drydock-mcp-app-core.cjs') as { NOT_RUNNING: string; LOST_CONNECTION: string };

describe('the MCP endpoint', () => {
  let dir: string;
  let settings: { read(): Settings; update(patch: Partial<Settings>): Settings };
  let started: number;
  let connected: Transport[];
  let timers: { fn: () => void; ms: number; fire(): void; cancelled: boolean }[];
  let sw: EndpointSwitch;
  let children: ChildProcessWithoutNullStreams[];
  let wf: WindowFiles;
  const log = (): void => undefined;
  /** A tool call waits on this while it is set; toolCalled hears each call start. */
  let toolGate: Promise<void> | null = null;
  let toolCalled: (() => void) | null = null;
  const setTimer = (fn: () => void, ms: number): (() => void) => {
    const t = { fn, ms, cancelled: false, fire: () => void (t.cancelled || fn()) };
    timers.push(t);
    return () => void (t.cancelled = true);
  };
  const connect = (t: Transport): void => {
    connected.push(t);
    const host = appToolHost({
      target: () => ({ win: asWin(1), tab: asTab(2) }),
      nameOf: () => 'Sample',
      tool: async (_id, name) => {
        toolCalled?.();
        if (toolGate) await toolGate;
        return { text: `${name} ran` };
      },
      page: async () => ({ ok: true, text: 'done' }),
      files: () => wf,
      emptyFiles: () => wf,
      startIn: async () => ({ ok: false, text: 'no empty window here' }),
      ask: async () => 'decline',
      requests: new FileRequests(),
    });
    void createToolServer(host).connect(t);
  };
  const start = () => {
    started++;
    return startEndpoint({ dir, connect, log, setTimer });
  };
  const info = (): EndpointInfo => JSON.parse(readFileSync(join(dir, ENDPOINT_FILE), 'utf8')) as EndpointInfo;

  /** A socket to the endpoint that sends `first`; `closing` settles when the socket closes, with what it was sent. */
  const rawConnect = (first: string): Promise<{ closing: Promise<{ closed: boolean; received: string }> }> => {
    const s = netConnect(info().pipe);
    let received = '';
    s.on('data', (b: Buffer) => (received += b.toString('utf8')));
    s.on('error', () => undefined);
    const closing = new Promise<{ closed: boolean; received: string }>((resolve) => s.on('close', () => resolve({ closed: true, received })));
    if (first !== '') s.write(first);
    return Promise.resolve({ closing });
  };

  /** A client that sent the right token, over socketTransport; `closed` settles when its socket closes. */
  const handshake = (): Promise<{ client: Client; closed: Promise<void> }> =>
    new Promise((resolve, reject) => {
      let i: EndpointInfo;
      try {
        i = info();
      } catch (e) {
        reject(e);
        return;
      }
      const s: Socket = netConnect(i.pipe);
      const closed = new Promise<void>((r) => s.on('close', () => r()));
      let buf = '';
      const fail = (e: unknown): void => reject(e instanceof Error ? e : new Error(String(e)));
      s.on('error', fail);
      s.on('close', () => fail(new Error('closed before the ok line')));
      const onData = (b: Buffer): void => {
        buf += b.toString('utf8');
        const nl = buf.indexOf('\n');
        if (nl < 0) return;
        s.off('data', onData);
        s.pause();
        if (JSON.parse(buf.slice(0, nl)).ok !== true) return fail(new Error('no ok line'));
        const client = new Client({ name: 'test', version: '0' });
        client.connect(socketTransport(s)).then(() => resolve({ client, closed }), fail);
      };
      s.on('data', onData);
      const nonce = randomBytes(32).toString('hex');
      s.write(`${JSON.stringify({ drydock: 1, nonce, auth: helloAuth(i.token, nonce) })}\n`);
    });

  const spawnLauncher = (env: Record<string, string>): ChildProcessWithoutNullStreams => {
    const c = spawn(process.execPath, [LAUNCHER], { env: { ...process.env, ...env }, stdio: 'pipe' });
    children.push(c);
    return c;
  };
  /** A line-by-line JSON-RPC talk with a launcher: send a message, or wait for the answer with an id. */
  const talk = (c: ChildProcessWithoutNullStreams) => {
    let out = '';
    const got = new Map<unknown, Record<string, any>>();
    c.stdout.on('data', (b: Buffer) => {
      out += b.toString('utf8');
      for (let nl = out.indexOf('\n'); nl >= 0; nl = out.indexOf('\n')) {
        const m = JSON.parse(out.slice(0, nl)) as Record<string, any>;
        out = out.slice(nl + 1);
        if (m.id !== undefined) got.set(m.id, m);
      }
    });
    let id = 0;
    return {
      send: (m: object): void => void c.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', ...m })}\n`),
      async ask(method: string, params: object): Promise<Record<string, any>> {
        const mine = ++id;
        c.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: mine, method, params })}\n`);
        for (let i = 0; i < 400 && !got.has(mine); i++) await new Promise((r) => setTimeout(r, 25));
        if (!got.has(mine)) throw new Error(`no answer to ${method}`);
        return got.get(mine)!;
      },
    };
  };
  const exited = (c: ChildProcessWithoutNullStreams): Promise<{ code: number | null }> => new Promise((resolve) => c.on('close', (code) => resolve({ code })));

  beforeEach(() => {
    toolGate = null;
    toolCalled = null;
    dir = mkdtempSync(join(tmpdir(), 'drydock-endpoint-'));
    let stored: Settings = { ...DEFAULT_SETTINGS, recentProjects: [] };
    settings = { read: () => stored, update: (p) => (stored = { ...stored, ...p }) };
    started = 0;
    connected = [];
    timers = [];
    children = [];
    wf = new WindowFiles({ tellWorker: () => undefined, grant: () => undefined });
    wf.setProject(null);
    sw = new EndpointSwitch({ settings, start });
  });
  afterEach(async () => {
    for (const c of children) c.kill();
    await sw.set(false).catch(() => undefined);
    rmSync(dir, { recursive: true, force: true });
  });

  it('off by default: nothing listens and there is no endpoint file', async () => {
    const sw = new EndpointSwitch({ settings, start });
    await sw.init();
    expect(sw.on).toBe(false);
    expect(started).toBe(0);
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
    expect(settings.read().claudeEndpoint).toBe(false);
  });

  it('switching it on starts it and is remembered; the next start brings it up again', async () => {
    const changes: boolean[] = [];
    const sw = new EndpointSwitch({ settings, start, changed: (on) => changes.push(on) });
    await sw.set(true);
    expect(sw.on).toBe(true);
    expect(changes).toEqual([true]);
    expect(settings.read().claudeEndpoint).toBe(true);
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(true);
    const next = new EndpointSwitch({ settings, start });
    await next.init();
    expect(next.on).toBe(true);
    await next.set(false);
    await sw.set(false);
  });

  it('switching it off drops the connections and removes the file and the socket, and stays off at the next start', async () => {
    await sw.set(true);
    const { closed } = await handshake();
    await sw.set(false);
    await closed;
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
    if (process.platform !== 'win32') expect(existsSync(join(dir, 'mcp.sock'))).toBe(false);
    await expect(handshake()).rejects.toThrow();
    expect(settings.read().claudeEndpoint).toBe(false);
    const next = new EndpointSwitch({ settings, start });
    await next.init();
    expect(next.on).toBe(false);
  });

  it('a start that fails leaves it off and says why', async () => {
    const bad = new EndpointSwitch({ settings, start: () => Promise.reject(new Error('address in use')) });
    await expect(bad.set(true)).rejects.toThrow('address in use');
    expect(bad.on).toBe(false);
    expect(settings.read().claudeEndpoint).toBe(false);
  });

  it('a client with the token lists the tools and calls one', async () => {
    await sw.set(true);
    const { client } = await handshake();
    const names = (await client.listTools()).tools.map((t) => t.name);
    expect(names).toEqual(expect.arrayContaining(['get_selection', 'request_file_access', 'open_design']));
    const r = await client.callTool({ name: 'get_part', arguments: { id: 1 } });
    expect(r.isError).not.toBe(true);
    expect((r.content as { text: string }[])[0]!.text).toBe('Design: Sample\nget_part ran');
    expect(connected.length).toBe(1);
    await client.close();
  });

  it('no token, a wrong token or other bytes first: the connection is closed and nothing runs', async () => {
    await sw.set(true);
    for (const first of ['{"drydock":1,"token":"00"}\n', '{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n', 'x'.repeat(2000)]) {
      const got = await (await rawConnect(first)).closing;
      expect(got.closed).toBe(true);
      expect(got.received).toBe('');
    }
    // The right token with one character changed, at the right length.
    const t = info().token;
    const wrong = `${t.slice(0, -1)}${t.endsWith('0') ? '1' : '0'}`;
    const got = await (await rawConnect(`${JSON.stringify({ drydock: 1, token: wrong })}\n`)).closing;
    expect(got).toEqual({ closed: true, received: '' });
    expect(connected.length).toBe(0);
  });

  it("each side proves it holds the token without sending it: the hello's labelled HMAC, then the app's over both nonces; anything else is closed with nothing sent", async () => {
    await sw.set(true);
    const { token } = info();
    /** The first line the app sends after `first`, or null when it closes with none. */
    const firstLine = (first: string): Promise<string | null> =>
      new Promise((resolve) => {
        const s = netConnect(info().pipe);
        let buf = '';
        s.on('error', () => undefined);
        s.on('close', () => resolve(null));
        s.on('data', (b: Buffer) => {
          buf += b.toString('utf8');
          const nl = buf.indexOf('\n');
          if (nl < 0) return;
          resolve(buf.slice(0, nl));
          s.destroy();
        });
        s.write(first);
      });
    const nonce = randomBytes(32).toString('hex');
    const hmac = (data: string): string => createHmac('sha256', token).update(data).digest('hex');
    const auth = hmac(`drydock-client\n${nonce}`);
    expect(auth).toBe(helloAuth(token, nonce));
    const ok = JSON.parse((await firstLine(`${JSON.stringify({ drydock: 1, nonce, auth })}\n`))!) as Record<string, string>;
    expect(Object.keys(ok).sort()).toEqual(['drydock', 'nonce', 'ok', 'proof']);
    expect(ok.nonce).toMatch(/^[0-9a-f]{64}$/);
    expect(ok.nonce).not.toBe(nonce);
    expect(ok.proof).toBe(hmac(`drydock-server\n${nonce}\n${ok.nonce}`));
    expect(ok.proof).toBe(appProof(token, nonce, ok.nonce!));
    // A fresh nonce of the app's own each time.
    const again = JSON.parse((await firstLine(`${JSON.stringify({ drydock: 1, nonce, auth })}\n`))!) as Record<string, string>;
    expect(again.nonce).not.toBe(ok.nonce);
    // No hello the app answers can be made without the token: the server's label, another nonce, the bare nonce's
    // HMAC, another key, or no proof at all.
    const other = randomBytes(32).toString('hex');
    for (const [what, hello] of [
      ["under the app's label", { drydock: 1, nonce, auth: hmac(`drydock-server\n${nonce}`) }],
      ['for another nonce', { drydock: 1, nonce: other, auth }],
      ["the nonce's HMAC with no label", { drydock: 1, nonce, auth: hmac(nonce) }],
      ['under another key', { drydock: 1, nonce, auth: createHmac('sha256', 'x'.repeat(64)).update(`drydock-client\n${nonce}`).digest('hex') }],
      ['in capitals', { drydock: 1, nonce, auth: auth.toUpperCase() }],
      ['with no proof', { drydock: 1, nonce }],
      ['with a malformed nonce', { drydock: 1, nonce: 'short', auth: hmac('drydock-client\nshort') }],
      ['with the nonce in capitals', { drydock: 1, nonce: nonce.toUpperCase(), auth: hmac(`drydock-client\n${nonce.toUpperCase()}`) }],
    ] as const) {
      expect(await firstLine(`${JSON.stringify(hello)}\n`), what).toBe(null);
    }
    // Only the two good hellos got through.
    expect(connected.length).toBe(2);
  });

  it('a launcher older than this handshake, which sends the token itself, is told to update and never reaches the tools', async () => {
    await sw.set(true);
    const { token } = info();
    for (const hello of [{ drydock: 1, token }, { drydock: 1, token, nonce: randomBytes(32).toString('hex') }]) {
      const s: Socket = netConnect(info().pipe);
      s.on('error', () => undefined);
      const first = await new Promise<Record<string, unknown>>((resolve, reject) => {
        let buf = '';
        const onData = (b: Buffer): void => {
          buf += b.toString('utf8');
          const nl = buf.indexOf('\n');
          if (nl < 0) return;
          s.off('data', onData);
          s.pause();
          resolve(JSON.parse(buf.slice(0, nl)) as Record<string, unknown>);
        };
        s.on('data', onData);
        s.on('close', () => reject(new Error('closed before the ok line')));
        s.write(`${JSON.stringify(hello)}\n`);
      });
      // Its own ok line, so it goes on to say what to do: the old proof when it sent a nonce.
      expect(first).toEqual({ drydock: 1, ok: true, ...(hello.nonce ? { proof: createHmac('sha256', token).update(hello.nonce).digest('hex') } : {}) });
      const client = new Client({ name: 'old-launcher', version: '0' });
      await client.connect(socketTransport(s));
      expect(client.getInstructions()).toBe(TEXT.claude.outOfStep);
      // One tool, so that Claude has something to reach for: its description and its answer are the update text.
      const { tools } = await client.listTools();
      expect(tools).toEqual([{ name: 'drydock_needs_update', description: TEXT.claude.outOfStep, inputSchema: { type: 'object', properties: {} } }]);
      for (const name of ['drydock_needs_update', 'get_part']) {
        const r = await client.callTool({ name, arguments: name === 'get_part' ? { id: 1 } : {} });
        expect(r.isError, name).toBe(true);
        expect((r.content as { text: string }[])[0]!.text, name).toBe(TEXT.claude.outOfStep);
      }
      await expect(client.listResources()).rejects.toThrow(TEXT.claude.outOfStep);
      await client.close();
    }
    // A wrong token in the old form is closed as before.
    const got = await (await rawConnect(`${JSON.stringify({ drydock: 1, token: 'f'.repeat(64) })}\n`)).closing;
    expect(got).toEqual({ closed: true, received: '' });
    expect(connected.length).toBe(0);
  });

  it('a client that says nothing is dropped when the wait runs out', async () => {
    await sw.set(true);
    const n = timers.length;
    const s = await rawConnect('');
    // The timer is set when the connection arrives.
    for (let i = 0; i < 50 && timers.length === n; i++) await new Promise((r) => setImmediate(r));
    expect(timers.at(-1)!.ms).toBe(HANDSHAKE_WAIT_MS);
    timers.at(-1)!.fire();
    expect((await s.closing).closed).toBe(true);
    expect(connected.length).toBe(0);
  });

  it("the endpoint file is the user's alone and goes when the endpoint closes", async () => {
    const e = await startEndpoint({ dir, connect, log, setTimer });
    if (process.platform !== 'win32') expect(statSync(join(dir, ENDPOINT_FILE)).mode & 0o077).toBe(0);
    if (process.platform !== 'win32') expect(statSync(join(dir, 'mcp.sock')).mode & 0o077).toBe(0);
    expect(JSON.parse(readFileSync(join(dir, ENDPOINT_FILE), 'utf8'))).toEqual(e.info);
    expect(e.info.token).toMatch(/^[0-9a-f]{64}$/);
    expect(e.info.pid).toBe(process.pid);
    // The handshake it speaks, as the launcher knows it, so a launcher of another version can tell before it sends anything.
    expect(e.info.handshake).toBe(HANDSHAKE);
    expect((createRequire(import.meta.url)('../launcher/drydock-mcp-app-core.cjs') as { HANDSHAKE: number }).HANDSHAKE).toBe(HANDSHAKE);
    if (process.platform === 'win32') expect(e.info.pipe).toMatch(/^\\\\\.\\pipe\\drydock-[0-9a-f]{16}$/);
    else expect(e.info.pipe).toBe(join(dir, 'mcp.sock'));
    await e.close();
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
  });

  it('a stale endpoint file and socket from a crashed run are replaced', async () => {
    writeFileSync(join(dir, ENDPOINT_FILE), JSON.stringify({ pipe: 'old', token: 'old', pid: 1 }));
    if (process.platform !== 'win32') writeFileSync(join(dir, 'mcp.sock'), '');
    const e = await startEndpoint({ dir, connect, log, setTimer });
    expect(JSON.parse(readFileSync(join(dir, ENDPOINT_FILE), 'utf8')).token).toBe(e.info.token);
    await e.close();
  });

  it('the launcher reaches the app through the endpoint, stays up while it is switched off, and works again once it is on', async () => {
    await sw.set(true);
    const c = spawnLauncher({ DRYDOCK_USER_DATA: dir });
    const done = exited(c);
    const t = talk(c);
    expect((await t.ask('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 't', version: '0' } })).result.serverInfo).toBeDefined();
    t.send({ method: 'notifications/initialized' });
    const call = () => t.ask('tools/call', { name: 'get_design_summary', arguments: {} });
    const ran = 'Design: Sample\nget_design_summary ran';
    expect((await call()).result.content[0].text).toBe(ran);
    await sw.set(false);
    // Under load the first call can still ride the connection that is closing and get lostConnection; the launcher
    // can't be watched seeing the close, so that answer is taken on the first try only, and the next must be notRunning.
    let off = (await call()).result;
    expect(off.isError).toBe(true);
    if (off.content[0].text === said.LOST_CONNECTION) {
      await new Promise((r) => setTimeout(r, 50));
      off = (await call()).result;
      expect(off.isError).toBe(true);
    }
    expect(off.content[0].text).toBe(said.NOT_RUNNING);
    await sw.set(true);
    expect((await call()).result.content[0].text).toBe(ran);
    c.stdin.end();
    expect((await done).code).toBe(0);
  });

  it('the connect command is built for this install: the app itself as Node when packaged, node from a checkout', () => {
    const exe = join(tmpdir(), 'Drydock', 'Drydock.exe');
    const launcher = join(tmpdir(), 'Drydock', 'resources', 'app.asar.unpacked', 'dist', 'launcher', 'drydock-mcp-app.cjs');
    expect(connectCommand({ packaged: true, execPath: exe, launcher })).toBe(`claude mcp add drydock -e ELECTRON_RUN_AS_NODE=1 -- "${exe}" "${launcher}"`);
    expect(connectCommand({ packaged: false, execPath: exe, launcher })).toBe(`claude mcp add drydock -- node "${launcher}"`);
  });

  it('the .mcp.json entry runs the same launcher the same way as the command and clears NODE_OPTIONS', () => {
    const exe = join(tmpdir(), 'Drydock', 'Drydock.exe');
    const launcher = join(tmpdir(), 'Drydock', 'resources', 'app.asar.unpacked', 'dist', 'launcher', 'drydock-mcp-app.cjs');
    expect(JSON.parse(mcpJsonEntry({ packaged: true, execPath: exe, launcher }))).toEqual({
      mcpServers: { 'drydock': { command: exe, args: [launcher], env: { ELECTRON_RUN_AS_NODE: '1', NODE_OPTIONS: '' } } },
    });
    expect(JSON.parse(mcpJsonEntry({ packaged: false, execPath: exe, launcher }))).toEqual({
      mcpServers: { 'drydock': { command: 'node', args: [launcher], env: { NODE_OPTIONS: '' } } },
    });
  });

  it('the Connect AI Assistant box shows the right Antigravity plugin action alongside Claude on Windows', () => {
    const installBox = connectBox({ command: 'THE-COMMAND', platform: 'win32', agStatus: { installed: false, upToDate: false } });
    expect(installBox.choices).toEqual(['agInstall', 'show', 'others', 'turnOff', 'close']);
    expect(installBox.buttons).toEqual([
      TEXT.aiAssistant.installPluginFull,
      TEXT.claude.showExtension,
      TEXT.claude.otherWays,
      TEXT.claude.turnOff,
      TEXT.claude.close,
    ]);
    expect(installBox.detail).toContain(TEXT.aiAssistant.pluginNotInstalled);
    expect(installBox.detail).toContain(TEXT.claude.desktopRoute);
    expect(installBox.detail).toContain(TEXT.claude.restartClaude);
    expect(installBox.detail).not.toContain('THE-COMMAND');

    const updateBox = connectBox({ command: 'THE-COMMAND', platform: 'win32', agStatus: { installed: true, upToDate: false } });
    expect(updateBox.choices[0]).toBe('agUpdate');
    expect(updateBox.buttons[0]).toBe(TEXT.aiAssistant.updatePluginFull);
    expect(updateBox.detail).toContain(TEXT.aiAssistant.pluginOutdated);

    const removeBox = connectBox({ command: 'THE-COMMAND', platform: 'win32', agStatus: { installed: true, upToDate: true } });
    expect(removeBox.choices[0]).toBe('agRemove');
    expect(removeBox.buttons[0]).toBe(TEXT.aiAssistant.removePluginFull);
    expect(removeBox.detail).toContain(TEXT.aiAssistant.pluginInstalled);
  });

  it('Other ways to connect shows the Claude command and universal MCP JSON with Copy MCP JSON', () => {
    const box = otherWaysBox({ command: 'THE-COMMAND', json: 'THE-JSON' });
    expect(box.choices).toEqual(['copyCommand', 'copyJson', 'close']);
    expect(box.buttons).toEqual([TEXT.claude.copyCommand, TEXT.aiAssistant.copyMcpJson, TEXT.claude.close]);
    expect(box.detail.indexOf(TEXT.claude.commandRoute)).toBeLessThan(box.detail.indexOf('THE-COMMAND'));
    expect(box.detail.indexOf(TEXT.aiAssistant.mcpJsonRoute)).toBeLessThan(box.detail.indexOf('THE-JSON'));
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('each route names its copy button, and the .mcp.json one the key it goes under', () => {
    expect(TEXT.claude.jsonRoute).toContain('mcpServers');
    expect(TEXT.claude.jsonRoute).toContain(`"${TEXT.claude.copyJson}"`);
    expect(TEXT.claude.commandRoute).toContain(`"${TEXT.claude.copyCommand}"`);
  });

  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)('the box text has no em dashes and the status line is one plain sentence', () => {
    for (const k of ['isOn', 'desktopRoute', 'restartClaude', 'commandRoute', 'jsonRoute', 'otherWays'] as const) expect(TEXT.claude[k]).not.toContain('—');
    expect(TEXT.claude.isOn).toMatch(/^[A-Z][^.\n]*\.$/);
  });

  it('elsewhere, with no Claude desktop app, the next step is the command with Antigravity action', () => {
    const box = connectBox({ command: 'THE-COMMAND', platform: 'linux', agStatus: { installed: false, upToDate: false } });
    expect(box.choices).toEqual(['agInstall', 'copyCommand', 'others', 'turnOff', 'close']);
    expect(box.buttons).toEqual([
      TEXT.aiAssistant.installPluginFull,
      TEXT.claude.copyCommand,
      TEXT.claude.otherWays,
      TEXT.claude.turnOff,
      TEXT.claude.close,
    ]);
    expect(box.detail).toContain(TEXT.claude.commandRoute + '\nTHE-COMMAND');
    expect(box.detail).not.toContain(TEXT.claude.desktopRoute);
  });

  it('closing on quit removes the file at once and leaves the setting on', async () => {
    await sw.set(true);
    const closing = sw.close();
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
    await closing;
    expect(sw.on).toBe(false);
    expect(settings.read().claudeEndpoint).toBe(true);
  });

  it('while it is off a stale endpoint file and socket from a crashed run are removed, and when a start fails', async () => {
    const leave = (): void => {
      writeFileSync(join(dir, ENDPOINT_FILE), JSON.stringify({ pipe: 'old', token: 'old', pid: 1 }));
      writeFileSync(join(dir, 'mcp.sock'), '');
    };
    const clearStale = (): void => clearStaleEndpoint(dir);
    leave();
    const off = new EndpointSwitch({ settings, start, clearStale });
    await off.init();
    expect(off.on).toBe(false);
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
    expect(existsSync(join(dir, 'mcp.sock'))).toBe(false);
    // The setting on, and the start fails: the leftovers go too.
    settings.update({ claudeEndpoint: true });
    leave();
    const failing = new EndpointSwitch({ settings, start: () => Promise.reject(new Error('address in use')), clearStale });
    await expect(failing.init()).rejects.toThrow('address in use');
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
    expect(existsSync(join(dir, 'mcp.sock'))).toBe(false);
    leave();
    await expect(failing.set(true)).rejects.toThrow('address in use');
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
  });

  it('switching off finishes when removing the endpoint file fails: connections and the listener go, and the setting is off', async () => {
    const changes: boolean[] = [];
    const sw = new EndpointSwitch({
      settings,
      start: () =>
        startEndpoint({
          dir,
          connect,
          log,
          setTimer,
          remove: (p) => {
            if (p.endsWith(ENDPOINT_FILE)) throw Object.assign(new Error('EBUSY: the file is held'), { code: 'EBUSY' });
            rmSync(p, { force: true });
          },
        }),
      changed: (on) => changes.push(on),
    });
    await sw.set(true);
    const { closed } = await handshake();
    await expect(sw.set(false)).rejects.toThrow('EBUSY');
    await closed;
    expect(sw.on).toBe(false);
    expect(settings.read().claudeEndpoint).toBe(false);
    expect(changes.at(-1)).toBe(false);
    // The file is still there (it couldn't be removed), but nothing listens behind it.
    await expect(handshake()).rejects.toThrow();
  });

  it('a switch that fails tells the menu, so the checkbox shows off', async () => {
    const changes: boolean[] = [];
    const bad = new EndpointSwitch({ settings, start: () => Promise.reject(new Error('address in use')), changed: (on) => changes.push(on) });
    await expect(bad.set(true)).rejects.toThrow();
    expect(changes).toEqual([false]);
  });

  it('at most MAX_WAITING connections wait on the handshake; more are closed at once', async () => {
    await sw.set(true);
    const n = timers.length;
    const waiting = [];
    // One after another, each once the endpoint has the one before (its timer is set then), so the first timer is the first connection's.
    for (let i = 1; i <= MAX_WAITING; i++) {
      waiting.push(await rawConnect(''));
      await vi.waitFor(() => expect(timers.length).toBe(n + i), { timeout: 10_000, interval: 5 });
    }
    const extra = await rawConnect('');
    expect(await extra.closing).toEqual({ closed: true, received: '' });
    expect(timers.length).toBe(n + MAX_WAITING);
    // One wait runs out: a client with the token gets in again.
    timers[n]!.fire();
    await waiting[0]!.closing;
    const { client } = await handshake();
    expect((await client.listTools()).tools.length).toBeGreaterThan(0);
    await client.close();
    for (const t of timers.slice(n)) t.fire();
  }, 60_000);

  it('a call in flight when the endpoint is switched off ends for the client with a closed connection', async () => {
    await sw.set(true);
    const { client, closed } = await handshake();
    let release!: () => void;
    toolGate = new Promise<void>((r) => (release = r));
    const called = new Promise<void>((r) => (toolCalled = r));
    const call = client.callTool({ name: 'get_part', arguments: { id: 1 } });
    await called;
    await sw.set(false);
    await closed;
    await expect(call).rejects.toThrow();
    release();
  });

  it('a switch-off whose file removal fails tries the stale clean-up again, so the file goes with the switch', async () => {
    let fails = 1;
    const remove = (p: string): void => {
      if (p.endsWith(ENDPOINT_FILE) && fails-- > 0) throw Object.assign(new Error('EBUSY: the file is held'), { code: 'EBUSY' });
      rmSync(p, { force: true });
    };
    const sw = new EndpointSwitch({
      settings,
      start: () => startEndpoint({ dir, connect, log, setTimer, remove }),
      clearStale: () => clearStaleEndpoint(dir),
    });
    await sw.set(true);
    await sw.set(false);
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
    expect(sw.on).toBe(false);
    expect(settings.read().claudeEndpoint).toBe(false);
  });

  it('the clean-up after a failed settings write also tries again, and the write failure is still reported', async () => {
    let fails = 1;
    const remove = (p: string): void => {
      if (p.endsWith(ENDPOINT_FILE) && fails-- > 0) throw Object.assign(new Error('EBUSY: the file is held'), { code: 'EBUSY' });
      rmSync(p, { force: true });
    };
    const broken = {
      read: settings.read,
      update: (p: Partial<Settings>): Settings => {
        if (p.claudeEndpoint === true) throw new Error('the settings file is locked');
        return settings.update(p);
      },
    };
    const sw = new EndpointSwitch({
      settings: broken,
      start: () => startEndpoint({ dir, connect, log, setTimer, remove }),
      clearStale: () => clearStaleEndpoint(dir),
    });
    await expect(sw.set(true)).rejects.toThrow('the settings file is locked');
    expect(sw.on).toBe(false);
    expect(existsSync(join(dir, ENDPOINT_FILE))).toBe(false);
  });

  it("the app's location is written at start, atomically, for start_drydock: the executable, packaged or not, and the AppImage file", () => {
    const sha256 = 'a'.repeat(64);
    writeAppLocation(dir, { drydock: 1, exe: appLocation({ execPath: 'C:\\Apps\\Drydock\\Drydock.exe', env: {} }), sha256 });
    const file = join(dir, LOCATION_FILE);
    expect(JSON.parse(readFileSync(file, 'utf8'))).toEqual({ drydock: 1, exe: 'C:\\Apps\\Drydock\\Drydock.exe', sha256 });
    if (process.platform !== 'win32') expect(statSync(file).mode & 0o777).toBe(0o600);
    // A new start replaces it, and leaves no temporary file behind.
    writeAppLocation(dir, { drydock: 1, exe: appLocation({ execPath: '/opt/Drydock/drydock', env: {} }), sha256 });
    expect(JSON.parse(readFileSync(file, 'utf8')).exe).toBe('/opt/Drydock/drydock');
    expect(readdirSync(dir).filter((f) => f.includes(LOCATION_FILE))).toEqual([LOCATION_FILE]);
    // Run from an AppImage, the executable is inside a mount that goes with it: the AppImage file is what starts it again.
    expect(appLocation({ execPath: '/tmp/.mount_DrydoXYZ/drydock', env: { APPIMAGE: '/home/u/Apps/Drydock.AppImage' } })).toBe('/home/u/Apps/Drydock.AppImage');
    // From a checkout (electron .), Electron's own executable: the launcher adds the app folder it finds beside it.
    expect(appLocation({ execPath: '/c/node_modules/electron/dist/electron', env: {} })).toBe('/c/node_modules/electron/dist/electron');
  });

  it("at each start the app records its executable's SHA-256 for start_drydock, and removes an older record when it can't", async () => {
    const exe = join(dir, 'Drydock.exe');
    writeFileSync(exe, 'the app');
    await recordAppLocation(dir, { exe, main: null });
    const file = join(dir, LOCATION_FILE);
    const sha256 = createHash('sha256').update('the app').digest('hex');
    expect(JSON.parse(readFileSync(file, 'utf8'))).toEqual({ drydock: 1, exe, sha256 });
    // The launcher's own hash of the file is the same.
    const { fileHash } = createRequire(import.meta.url)('../launcher/drydock-mcp-app-core.cjs') as { fileHash(f: string, p: string): string | null };
    expect(fileHash(exe, process.platform)).toBe(sha256);
    // A file that can't be read: no record is left that names an earlier copy.
    await expect(recordAppLocation(dir, { exe: join(dir, 'gone.exe'), main: null })).rejects.toThrow();
    expect(existsSync(file)).toBe(false);
    // From a checkout, the build's entry too; one that can't be read leaves no record either.
    const main = join(dir, 'main.js');
    writeFileSync(main, 'the build');
    await recordAppLocation(dir, { exe, main });
    expect(JSON.parse(readFileSync(file, 'utf8'))).toEqual({ drydock: 1, exe, sha256, mainSha256: createHash('sha256').update('the build').digest('hex') });
    await expect(recordAppLocation(dir, { exe, main: join(dir, 'gone.js') })).rejects.toThrow();
    expect(existsSync(file)).toBe(false);
  });

  it("the app's code is found beside the executable by the launcher's fixed rule, and its app.asar and workers are recorded too", async () => {
    const { startPlan, WORKERS } = createRequire(import.meta.url)('../launcher/drydock-mcp-app-core.cjs') as {
      startPlan(exe: string, platform: string): { asar?: string; workers?: string[] } | null;
      WORKERS: string[];
    };
    // Packaged: resources/app.asar and the unpacked workers beside the executable.
    const exe = join(dir, 'Drydock', process.platform === 'win32' ? 'Drydock.exe' : 'drydock');
    const files = appFiles({ execPath: exe, env: {}, packaged: true, appPath: join(dir, 'Drydock', 'resources', 'app.asar') });
    const unpacked = join(dir, 'Drydock', 'resources', 'app.asar.unpacked', 'dist', 'main');
    expect(files).toEqual({
      exe,
      main: null,
      asar: join(dir, 'Drydock', 'resources', 'app.asar'),
      workers: Object.fromEntries(WORKERS.map((w) => [w, join(unpacked, w)])),
    });
    expect(Object.keys(files.workers!)).toEqual(WORKERS);
    // From a checkout: the build's entry and the workers beside it.
    const appPath = join(dir, 'packages', 'app');
    expect(appFiles({ execPath: join(dir, 'node_modules', 'electron', 'dist', 'electron'), env: {}, packaged: false, appPath })).toMatchObject({
      main: join(appPath, 'dist', 'main', 'main.js'),
      asar: null,
      workers: Object.fromEntries(WORKERS.map((w) => [w, join(appPath, 'dist', 'main', w)])),
    });
    // An AppImage is one file: nothing beside it.
    expect(appFiles({ execPath: '/tmp/.mount_x/drydock', env: { APPIMAGE: '/home/u/Drydock.AppImage' }, packaged: true, appPath: '/tmp/.mount_x/resources/app.asar' })).toEqual({
      exe: '/home/u/Drydock.AppImage',
      main: null,
      asar: null,
      workers: null,
    });
    // The launcher finds the same files from the executable alone (Windows needs the real ProductName; elsewhere the name).
    if (process.platform !== 'win32') {
      mkdirSync(dirname(exe), { recursive: true });
      writeFileSync(exe, '');
      chmodSync(exe, 0o755);
      expect(startPlan(exe, process.platform)).toMatchObject({ asar: files.asar, workers: Object.values(files.workers!) });
    }
    // Recorded: each file's hash.
    mkdirSync(unpacked, { recursive: true });
    writeFileSync(files.exe, 'the exe');
    writeFileSync(files.asar!, 'the asar');
    for (const w of WORKERS) writeFileSync(join(unpacked, w), w);
    await recordAppLocation(dir, files);
    const h = (t: string): string => createHash('sha256').update(t).digest('hex');
    expect(JSON.parse(readFileSync(join(dir, LOCATION_FILE), 'utf8'))).toEqual({
      drydock: 1,
      exe,
      sha256: h('the exe'),
      asarSha256: h('the asar'),
      workerSha256: Object.fromEntries(WORKERS.map((w) => [w, h(w)])),
    });
    // A worker that can't be read leaves no record.
    rmSync(join(unpacked, 'check-worker.mjs'));
    await expect(recordAppLocation(dir, files)).rejects.toThrow();
    expect(existsSync(join(dir, LOCATION_FILE))).toBe(false);
  });
});
