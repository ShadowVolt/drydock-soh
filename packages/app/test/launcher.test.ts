// SPDX-License-Identifier: MIT
// The launcher as Claude Code runs it: protocol, handshake, reconnecting. (start_drydock is in launcher-start-*.test.ts.)
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, type Socket } from 'node:net';
import { createHmac, randomBytes } from 'node:crypto';
import { tmpdir } from 'node:os';
import { basename, join, win32 } from 'node:path';
import { pathToFileURL } from 'node:url';
import { describe, expect, it } from 'vitest';
import { createToolServer } from '@drydock-soh/mcp';
import { tools, viewTools } from '@drydock-soh/tools';
import { LAUNCHER_LIST_FILE } from '../src/main/launcher-list';
import { MOD_MCP_TOOLS } from '../src/shared/mods/mcp-mod-tools';
import { APP_INSTRUCTIONS } from '../src/main/mcp-backend';
import { appProof, helloAuth, startEndpoint } from '../src/main/mcp-endpoint';
import { TEXT } from '../src/shared/text';
import { FAKE_TOKEN, START_TOOL, alive, copyLauncher, fakeApp, fakeHost, isError, list, require, rig, setupLauncherTests, textOf, withStart } from './launcher-helpers';

/** What main calls the settings folder (main.ts FOLDER_NAME), which the launcher looks for by the same name. */
const FOLDER = 'Drydock';

setupLauncherTests();

describe('the launcher', () => {
  it('the launcher finds the settings folder where Electron keeps it', () => {
    const { settingsDir } = require('../launcher/drydock-mcp-app-core.cjs') as {
      settingsDir(env: NodeJS.ProcessEnv, platform: NodeJS.Platform, home: string, appName?: string): string;
    };
    expect(settingsDir({ DRYDOCK_USER_DATA: '/t' }, 'linux', '/h')).toBe('/t');
    expect(settingsDir({ APPDATA: 'C:/A' }, 'win32', 'C:/H')).toBe(join('C:/A', FOLDER));
    expect(settingsDir({}, 'linux', '/h')).toBe(join('/h', '.config', FOLDER));
    expect(settingsDir({ XDG_CONFIG_HOME: '/x' }, 'linux', '/h')).toBe(join('/x', FOLDER));
    expect(settingsDir({}, 'darwin', '/h')).toBe(join('/h', 'Library', 'Application Support', FOLDER));
    // Requiring the core ran nothing: only the entry file beside it runs it.
    expect(process.exitCode ?? 0).toBe(0);
  });

  it('on Windows the launcher looks in %APPDATA% first, then in the per-user Roaming folder, once each', () => {
    const { settingsDirs } = require('../launcher/drydock-mcp-app-core.cjs') as {
      settingsDirs(env: NodeJS.ProcessEnv, platform: NodeJS.Platform, home: string): string[];
    };
    const roaming = win32.join('C:/H', 'AppData', 'Roaming', FOLDER);
    expect(settingsDirs({ APPDATA: 'C:/A' }, 'win32', 'C:/H')).toEqual([join('C:/A', FOLDER), roaming]);
    expect(settingsDirs({ APPDATA: join('C:/H', 'AppData', 'Roaming') }, 'win32', 'C:/H')).toEqual([join('C:/H', 'AppData', 'Roaming', FOLDER)]);
    expect(settingsDirs({ APPDATA: join('c:/h', 'appdata', 'roaming') }, 'win32', 'C:/H')).toEqual([join('c:/h', 'appdata', 'roaming', FOLDER)]);
    expect(settingsDirs({}, 'win32', 'C:/H')).toEqual([join('C:/H', 'AppData', 'Roaming', FOLDER)]);
    expect(settingsDirs({ DRYDOCK_USER_DATA: '/t', APPDATA: 'C:/A' }, 'win32', 'C:/H')).toEqual(['/t']);
    expect(settingsDirs({}, 'linux', '/h')).toEqual([join('/h', '.config', FOLDER)]);
  });

  it.runIf(process.platform === 'win32')('with no endpoint where %APPDATA% points, the launcher finds the one in the per-user Roaming folder', async () => {
    const home = mkdtempSync(join(tmpdir(), 'drydock-launcher-home-'));
    const elsewhere = mkdtempSync(join(tmpdir(), 'drydock-launcher-appdata-'));
    try {
      const r = await rig({ env: { DRYDOCK_USER_DATA: '', APPDATA: elsewhere, USERPROFILE: home } });
      const roaming = join(home, 'AppData', 'Roaming', FOLDER);
      const app = await startEndpoint({
        dir: roaming,
        connect: (t) => void createToolServer(fakeHost(), { instructions: APP_INSTRUCTIONS }).connect(t),
        log: () => undefined,
      });
      try {
        expect(textOf(await r.call('get_design_summary'))).toBe('ran get_design_summary');
      } finally {
        await app.close();
      }
    } finally {
      rmSync(home, { recursive: true, force: true });
      rmSync(elsewhere, { recursive: true, force: true });
    }
  });

  it('a long line streamed in small chunks is split in linear time, and lines around it come through whole', async () => {
    const { lines } = require('../launcher/drydock-mcp-app-core.cjs') as {
      lines(stream: NodeJS.ReadableStream, onLine: (l: string) => void, max?: number, tooLong?: () => void): void;
    };
    const { PassThrough } = await import('node:stream');
    const s = new PassThrough();
    const got: string[] = [];
    lines(s, (l) => got.push(l));
    const chunk = 'x'.repeat(4096);
    const count = 8192; // 32 MiB in one line: a splitter that searches the whole buffer again per chunk takes minutes
    const started = performance.now();
    s.write('first\r\nsec');
    s.write('ond\n');
    for (let i = 0; i < count; i++) s.write(chunk);
    s.write('\nlast\n');
    await new Promise((res) => setImmediate(res));
    expect(performance.now() - started).toBeLessThan(5000);
    expect(got.map((l) => (l.length > 100 ? l.length : l))).toEqual(['first', 'second', chunk.length * count, 'last']);
  });

  it('the line cap counts a line across chunks, and stops reading once it is passed', async () => {
    const { lines } = require('../launcher/drydock-mcp-app-core.cjs') as {
      lines(stream: NodeJS.ReadableStream, onLine: (l: string) => void, max?: number, tooLong?: () => void): void;
    };
    const { PassThrough } = await import('node:stream');
    const s = new PassThrough();
    const got: string[] = [];
    let over = 0;
    lines(s, (l) => got.push(l), 10, () => over++);
    s.write('short\n123456');
    s.write('7890');
    s.write('X\nlater\n');
    await new Promise((res) => setImmediate(res));
    expect(got).toEqual(['short']);
    expect(over).toBe(1);
  });

  // The copies are the English ones.
  it.skipIf(process.env.DRYDOCK_OTHER_WORDS)("the launcher's own copies of its messages are text.ts's", () => {
    const { NOT_RUNNING, LOST_CONNECTION, CALL_TIMED_OUT, OUT_OF_STEP, START_TEXT } = require('../launcher/drydock-mcp-app-core.cjs') as {
      NOT_RUNNING: string;
      LOST_CONNECTION: string;
      CALL_TIMED_OUT: string;
      OUT_OF_STEP: string;
      START_TEXT: Record<string, string>;
    };
    expect(OUT_OF_STEP).toBe(TEXT.claude.outOfStep);
    expect(list.text.outOfStep).toBe(TEXT.claude.outOfStep);
    expect(TEXT.claude.outOfStep).not.toContain('\u2014');
    expect(NOT_RUNNING).toBe(TEXT.claude.notRunning);
    expect(START_TEXT).toEqual(TEXT.claude.start);
    expect(list.text.start).toEqual(TEXT.claude.start);
    // The not-running answer points Claude at the tool that fixes it.
    expect(TEXT.claude.notRunning).toContain('start_drydock');
    for (const t of [TEXT.claude.notRunning, ...Object.values(TEXT.claude.start)]) expect(t).not.toContain('\u2014');
    expect(LOST_CONNECTION).toBe(TEXT.claude.lostConnection);
    expect(CALL_TIMED_OUT).toBe(TEXT.claude.callTimedOut);
  });

  it("the build's list is what the app's server lists: every tool, the view tools and request_file_access", () => {
    // The app's own mod authoring and game library tools come after the shared ones.
    expect(list.tools.map((t) => t.name)).toEqual([...tools, ...viewTools, ...MOD_MCP_TOOLS].map((t) => t.name).concat(['save_to_library', 'list_library', 'open_from_library', 'media_save'], 'request_file_access'));
    expect(list.instructions).toBe(APP_INSTRUCTIONS);
    expect(list.resources.length).toBe(1);
    expect(list.prompts.length).toBe(1);
    expect(list.protocolVersions.length).toBeGreaterThan(0);
  });

  it('with the app absent the launcher stays up, lists the tools and answers a call with what to do', async () => {
    const r = await rig();
    expect(r.client.getInstructions()).toBe(APP_INSTRUCTIONS);
    expect((await r.client.listTools()).tools).toEqual(withStart(list.tools));
    expect((await r.client.listResources()).resources).toEqual(list.resources);
    expect((await r.client.listPrompts()).prompts).toEqual(list.prompts);
    const answer = await r.call('get_design_summary');
    expect(isError(answer)).toBe(true);
    expect(textOf(answer)).toBe(TEXT.claude.notRunning);
    // A second call does the same: nothing was left half-open.
    expect(textOf(await r.call('get_selection'))).toBe(TEXT.claude.notRunning);
    expect(alive(r.transport)).toBe(true);
    expect(r.stderr).toBe('');
  });

  it('the app starts mid-session and the next call works, with no reconnect', async () => {
    const r = await rig();
    expect(textOf(await r.call('get_design_summary'))).toBe(TEXT.claude.notRunning);
    await r.startApp();
    const answer = await r.call('get_design_summary');
    expect(isError(answer)).toBe(false);
    expect(textOf(answer)).toBe('ran get_design_summary');
    // Calls after it use the same connection.
    expect(textOf(await r.call('get_selection'))).toBe('ran get_selection');
  });

  it('the app closes: a call fails cleanly, then works again once the app is back', async () => {
    const r = await rig();
    const first = await r.startApp();
    expect(textOf(await r.call('get_design_summary'))).toBe('ran get_design_summary');
    await first.close();
    const gone = await r.call('get_design_summary');
    expect(isError(gone)).toBe(true);
    expect([TEXT.claude.notRunning, TEXT.claude.lostConnection]).toContain(textOf(gone));
    expect(alive(r.transport)).toBe(true);
    // The app is back with a new pipe and a new token.
    await r.startApp();
    expect(textOf(await r.call('get_selection'))).toBe('ran get_selection');
  });

  it('a call under way when the app goes is answered with the lost-connection message', async () => {
    const r = await rig();
    let release!: () => void;
    const app = await r.startApp(fakeHost(undefined, new Promise<void>((res) => (release = res))));
    const pending = r.call('apply_edits');
    // Wait until the call has reached the app (the connection is made on the call).
    await new Promise((res) => setTimeout(res, 300));
    await app.close();
    const answer = await pending;
    release();
    expect(isError(answer)).toBe(true);
    expect(textOf(answer)).toBe(TEXT.claude.lostConnection);
    expect(alive(r.transport)).toBe(true);
  });

  it("an app whose handshake never answers gets the plain message, which names neither the pipe nor the token", async () => {
    const dir = mkdtempSync(join(tmpdir(), 'drydock-launcher-hung-'));
    const pipe = process.platform === 'win32' ? `\\\\.\\pipe\\drydock-${randomBytes(8).toString('hex')}` : join(dir, 'mcp.sock');
    const held: Socket[] = [];
    const server = createServer((s) => void held.push(s)); // accepts, and never says ok
    await new Promise<void>((res) => server.listen(pipe, () => res()));
    const token = 'b'.repeat(64);
    try {
      const r = await rig({ env: { DRYDOCK_LAUNCHER_WAIT_MS: '100', DRYDOCK_USER_DATA: dir } });
      writeFileSync(join(dir, 'mcp-endpoint.json'), JSON.stringify({ pipe, token, pid: process.pid, handshake: 2 }));
      const answer = await r.call('get_design_summary');
      expect(textOf(answer)).toBe(TEXT.claude.notRunning);
      expect(held.length).toBe(1);
      const seen = JSON.stringify(answer) + r.stderr;
      expect(seen).not.toContain(token);
      expect(seen).not.toContain(pipe);
      expect(alive(r.transport)).toBe(true);
    } finally {
      for (const s of held) s.destroy();
      await new Promise<void>((res) => server.close(() => res()));
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it('only the pipe or socket name the app writes passes the check: no .., no UNC, no other folder', () => {
    const { localPipe } = require('../launcher/drydock-mcp-app-core.cjs') as { localPipe(pipe: unknown, platform: NodeJS.Platform, dir: string): boolean };
    const hex = '0123456789abcdef';
    const win = 'C:\\A\\Drydock';
    expect(localPipe(`\\\\.\\pipe\\drydock-${hex}`, 'win32', win)).toBe(true);
    for (const bad of [
      `\\\\.\\pipe\\..\\pipe\\drydock-${hex}`,
      `\\\\.\\pipe\\..\\UNC\\host\\pipe\\drydock-${hex}`,
      `\\\\host\\pipe\\drydock-${hex}`,
      `\\\\?\\pipe\\drydock-${hex}`,
      `\\\\.\\pipe\\drydock-${hex}\\..\\x`,
      `\\\\.\\pipe\\other-${hex}`,
      `\\\\.\\pipe\\drydock-${hex.toUpperCase()}`,
      '127.0.0.1:80',
      { host: '127.0.0.1', port: 80 },
      '',
    ]) expect(localPipe(bad, 'win32', win), String(JSON.stringify(bad))).toBe(false);
    expect(localPipe('/c/Drydock/mcp.sock', 'linux', '/c/Drydock')).toBe(true);
    for (const bad of ['/c/Drydock/../Drydock/mcp.sock', '/c/x/../Drydock/mcp.sock', '/tmp/mcp.sock', 'mcp.sock', '/c/Drydock/mcp.sock/..', { path: '/c/Drydock/mcp.sock' }]) {
      expect(localPipe(bad, 'linux', '/c/Drydock'), String(JSON.stringify(bad))).toBe(false);
    }
  });

  it("an app line longer than the launcher's cap drops the connection, and the call gets the lost-connection message", async () => {
    const r = await rig({ env: { DRYDOCK_LAUNCHER_MAX_APP_LINE: '100000' } });
    const app = await fakeApp(r.dir, (m, write) => {
      if (m.method === 'tools/call') write('x'.repeat(300_000)); // and never a newline
    });
    try {
      const answer = await r.call('get_design_summary');
      expect(isError(answer)).toBe(true);
      expect(textOf(answer)).toBe(TEXT.claude.lostConnection);
      await expect.poll(() => app.closed, { timeout: 5000 }).toBe(true);
      expect(alive(r.transport)).toBe(true);
    } finally {
      await app.close();
    }
  });

  it('a call the app never answers gets a plain answer after the wait, the app is told it was cancelled, and a late answer is dropped', async () => {
    const r = await rig({ env: { DRYDOCK_LAUNCHER_CALL_MS: '400' } });
    let first: { id?: unknown } | null = null;
    let write: ((s: string) => void) | null = null;
    const app = await fakeApp(r.dir, (m, w) => {
      if (first === null) {
        first = m; // never answered in time
        write = w;
        return;
      }
      w(`${JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { content: [{ type: 'text', text: 'second' }] } })}\n`);
    });
    try {
      const answer = await r.call('apply_edits');
      expect(isError(answer)).toBe(true);
      expect(textOf(answer)).toBe(TEXT.claude.callTimedOut);
      await expect.poll(() => app.seen.some((m) => m.method === 'notifications/cancelled' && m.params?.requestId === first!.id), { timeout: 5000 }).toBe(true);
      // The app answers late: nothing reaches Claude Code for it, and the next call is answered as itself.
      write!(`${JSON.stringify({ jsonrpc: '2.0', id: first!.id, result: { content: [{ type: 'text', text: 'late' }] } })}\n`);
      expect(textOf(await r.call('get_selection'))).toBe('second');
      expect(alive(r.transport)).toBe(true);
    } finally {
      await app.close();
    }
  });

  it("an app whose list_changed is followed by a tools/list answer with no array leaves the list as it was", async () => {
    const r = await rig();
    let notify: ((s: string) => void) | null = null;
    let lists = 0;
    const app = await fakeApp(r.dir, (m, w) => {
      notify = w;
      w(`${JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { content: [{ type: 'text', text: 'ok' }] } })}\n`);
    });
    try {
      await r.call('get_design_summary');
      // From here on the fake answers tools/list with no array.
      const seenBefore = app.seen.filter((m) => m.method === 'tools/list').length;
      app.badList = true;
      notify!(`${JSON.stringify({ jsonrpc: '2.0', method: 'notifications/tools/list_changed' })}\n`);
      await expect.poll(() => (lists = app.seen.filter((m) => m.method === 'tools/list').length), { timeout: 5000 }).toBe(seenBefore + 1);
      await new Promise((res) => setTimeout(res, 100));
      expect((await r.client.listTools()).tools).toEqual(withStart(list.tools));
      expect(lists).toBe(seenBefore + 1);
    } finally {
      await app.close();
    }
  });

  it('a call Claude Code cancels while the launcher is still connecting is never sent to the app', async () => {
    const r = await rig();
    const answer = (m: { id?: unknown }, w: (s: string) => void): void =>
      w(`${JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { content: [{ type: 'text', text: 'ran' }] } })}\n`);
    const app = await fakeApp(r.dir, answer, undefined, 600);
    const calls = (): number => app.seen.filter((m) => m.method === 'tools/call').length;
    try {
      const abort = new AbortController();
      const pending = r.client.callTool({ name: 'apply_edits', arguments: {} }, undefined, { signal: abort.signal });
      pending.catch(() => undefined);
      await new Promise((res) => setTimeout(res, 150)); // the handshake is still waiting on the ok line
      abort.abort();
      await expect(pending).rejects.toThrow();
      await new Promise((res) => setTimeout(res, 900)); // the connection is made by now
      expect(calls()).toBe(0);
      expect(textOf(await r.call('get_selection'))).toBe('ran');
      expect(calls()).toBe(1);
    } finally {
      await app.close();
    }
  });

  it("an endpoint that says ok without proving it holds the token is not Drydock, even one that makes its answer from the launcher's hello: it gets no request", async () => {
    const mac = (key: string, data: string): string => createHmac('sha256', key).update(data).digest('hex');
    const ok = (o: object): string => `${JSON.stringify({ drydock: 1, ok: true, ...o })}\n`;
    const own = 'a'.repeat(64);
    const derived: [string, string | ((said: Record<string, any>) => string)][] = [
      ['no proof', ok({})],
      ['no nonce of its own', (said) => ok({ proof: appProof(FAKE_TOKEN, said.nonce, '') })],
      // What a listener on the pipe can make from the launcher's line: the old proof from a token sent with it, the
      // hello echoed back (with the launcher's nonce or its own), and every HMAC keyed by what it saw.
      ['the old proof, from a token in the hello', (said) => ok({ proof: mac(String(said.token ?? ''), said.nonce) })],
      ['the hello echoed', (said) => ok({ nonce: said.nonce, proof: said.auth })],
      ['the hello echoed, with its own nonce', (said) => ok({ nonce: own, proof: said.auth })],
      ['keyed by the hello', (said) => ok({ nonce: own, proof: appProof(String(said.auth), said.nonce, own) })],
      ['keyed by the nonce', (said) => ok({ nonce: own, proof: appProof(String(said.nonce), said.nonce, own) })],
      ["the hello's HMAC of the nonce", (said) => ok({ nonce: own, proof: mac(String(said.auth), said.nonce) })],
      ['the client label, keyed by the hello', (said) => ok({ nonce: said.nonce, proof: helloAuth(String(said.auth), said.nonce) })],
      ['another key', (said) => ok({ nonce: own, proof: appProof('x'.repeat(64), said.nonce, own) })],
      // The right proof for another nonce: an old answer replayed.
      ['a replayed answer', ok({ nonce: own, proof: appProof(FAKE_TOKEN, 'f'.repeat(64), own) })],
    ];
    for (const [what, okLine] of derived) {
      const r = await rig();
      const app = await fakeApp(r.dir, () => undefined, okLine);
      try {
        expect(textOf(await r.call('get_design_summary')), what).toBe(TEXT.claude.notRunning);
        expect(app.seen, what).toEqual([]);
      } finally {
        await app.close();
      }
    }
  });

  it('a running Drydock older than this handshake is sent nothing; each call, start_drydock included, says to update', async () => {
    const r = await rig();
    const app = await fakeApp(r.dir, (m, w) => w(`${JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { content: [{ type: 'text', text: 'ran' }] } })}\n`));
    try {
      const info = JSON.parse(readFileSync(join(r.dir, 'mcp-endpoint.json'), 'utf8')) as Record<string, unknown>;
      expect(info.handshake).toBe((require('../launcher/drydock-mcp-app-core.cjs') as { HANDSHAKE: number }).HANDSHAKE);
      for (const handshake of [undefined, 1, '2', 3]) {
        writeFileSync(join(r.dir, 'mcp-endpoint.json'), JSON.stringify({ ...info, handshake }));
        const answer = await r.call('get_design_summary');
        expect(isError(answer), String(handshake)).toBe(true);
        expect(textOf(answer), String(handshake)).toBe(TEXT.claude.outOfStep);
        expect(textOf(await r.call('start_drydock')), String(handshake)).toBe(TEXT.claude.outOfStep);
        await expect(r.client.readResource({ uri: 'drydock://guide' })).rejects.toThrow(TEXT.claude.outOfStep);
      }
      // Not even a connection: nothing reached the app.
      expect(app.hellos).toEqual([]);
      expect(app.seen).toEqual([]);
      // Once the app speaks this handshake (updated), the same launcher works with it.
      writeFileSync(join(r.dir, 'mcp-endpoint.json'), JSON.stringify(info));
      expect(isError(await r.call('get_design_summary'))).toBe(false);
      expect(app.hellos).toHaveLength(1);
    } finally {
      await app.close();
    }
  });

  it("the launcher's hello never carries the token: only its nonce and the nonce's labelled HMAC", async () => {
    const r = await rig();
    const app = await fakeApp(r.dir, (m, w) => w(`${JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { content: [{ type: 'text', text: 'ran' }] } })}\n`));
    try {
      expect(textOf(await r.call('get_design_summary'))).toBe('ran');
      expect(app.hellos).toHaveLength(1);
      const hello = app.hellos[0]!;
      expect(hello).not.toContain(FAKE_TOKEN);
      const said = JSON.parse(hello) as Record<string, string>;
      expect(Object.keys(said).sort()).toEqual(['auth', 'drydock', 'nonce']);
      expect(said.nonce).toMatch(/^[0-9a-f]{64}$/);
      expect(said.auth).toBe(helloAuth(FAKE_TOKEN, said.nonce!));
    } finally {
      await app.close();
    }
  });

  it('an endpoint file whose process has ended is passed over, even when something answers on its pipe', async () => {
    const ended = spawn(process.execPath, ['-e', '']);
    const pid = ended.pid!;
    await new Promise((res) => ended.on('exit', res));
    const r = await rig();
    const app = await fakeApp(r.dir, (m, w) => w(`${JSON.stringify({ jsonrpc: '2.0', id: m.id, result: { content: [{ type: 'text', text: 'ran' }] } })}\n`));
    try {
      const info = JSON.parse(readFileSync(join(r.dir, 'mcp-endpoint.json'), 'utf8')) as { pipe: string; token: string };
      writeFileSync(join(r.dir, 'mcp-endpoint.json'), JSON.stringify({ ...info, pid }));
      expect(textOf(await r.call('get_design_summary'))).toBe(TEXT.claude.notRunning);
      expect(app.seen).toEqual([]);
      for (const bad of [0, -1, 'x', null]) {
        writeFileSync(join(r.dir, 'mcp-endpoint.json'), JSON.stringify({ ...info, pid: bad }));
        expect(textOf(await r.call('get_design_summary'))).toBe(TEXT.claude.notRunning);
      }
      expect(app.seen).toEqual([]);
      // The same file naming a process that runs: connected.
      writeFileSync(join(r.dir, 'mcp-endpoint.json'), JSON.stringify({ ...info, pid: process.pid }));
      expect(isError(await r.call('get_design_summary'))).toBe(false);
    } finally {
      await app.close();
    }
  });

  it('an ok line longer than 1024 bytes is refused even when its newline comes in the same chunk', async () => {
    const r = await rig();
    const app = await fakeApp(r.dir, () => undefined, `${JSON.stringify({ drydock: 1, ok: true, pad: 'p'.repeat(2000) })}\n`);
    try {
      expect(textOf(await r.call('get_design_summary'))).toBe(TEXT.claude.notRunning);
    } finally {
      await app.close();
    }
  });

  it('an endpoint file whose name reaches the real pipe or socket through .. is not connected to', async () => {
    const r = await rig();
    const hex = randomBytes(8).toString('hex');
    const real = process.platform === 'win32' ? `\\\\.\\pipe\\drydock-${hex}` : join(r.dir, 'mcp.sock');
    const roundabout = process.platform === 'win32' ? `\\\\.\\pipe\\..\\pipe\\drydock-${hex}` : `${r.dir}/../${basename(r.dir)}/mcp.sock`;
    const reached: Socket[] = [];
    const server = createServer((s) => void reached.push(s));
    await new Promise<void>((res) => server.listen(real, () => res()));
    try {
      writeFileSync(join(r.dir, 'mcp-endpoint.json'), JSON.stringify({ pipe: roundabout, token: 'c'.repeat(64), pid: process.pid, handshake: 2 }));
      expect(textOf(await r.call('get_design_summary'))).toBe(TEXT.claude.notRunning);
      expect(reached.length).toBe(0);
    } finally {
      for (const s of reached) s.destroy();
      await new Promise<void>((res) => server.close(() => res()));
    }
  });

  it("when the app lists other tools than the build's, the launcher switches to the app's list and says so", async () => {
    const older = { ...list, tools: list.tools.filter((t) => t.name !== 'get_selection') };
    const r = await rig({ list: older });
    expect((await r.client.listTools()).tools.map((t) => t.name)).not.toContain('get_selection');
    await r.startApp();
    expect(textOf(await r.call('get_design_summary'))).toBe('ran get_design_summary');
    await expect.poll(() => r.listChanged, { timeout: 5000 }).toBe(1);
    expect((await r.client.listTools()).tools).toEqual(withStart(list.tools));
  });

  it('with the same list in the app and the build, nothing is announced', async () => {
    const r = await rig();
    await r.startApp();
    expect(textOf(await r.call('get_design_summary'))).toBe('ran get_design_summary');
    await new Promise((res) => setTimeout(res, 200));
    expect(r.listChanged).toBe(0);
  });

  it('without its list file the launcher still starts, and takes the list from the app once it connects', async () => {
    const r = await rig({ list: null });
    // With no list there is only the launcher's own copy of the start tool's words.
    const { START_TEXT: own } = require('../launcher/drydock-mcp-app-core.cjs') as { START_TEXT: { title: string; description: string } };
    const start = { ...START_TOOL, title: own.title, description: own.description, annotations: { ...START_TOOL.annotations, title: own.title } };
    expect((await r.client.listTools()).tools).toEqual([start]);
    await r.startApp();
    await r.call('get_design_summary');
    await expect.poll(() => r.listChanged, { timeout: 5000 }).toBe(1);
    expect((await r.client.listTools()).tools).toEqual([...list.tools, start]);
  });

  it('the guide resource is read through the app, and fails plainly without it', async () => {
    const r = await rig();
    await expect(r.client.readResource({ uri: 'drydock://guide' })).rejects.toThrow(TEXT.claude.notRunning);
    await r.startApp();
    const read = await r.client.readResource({ uri: 'drydock://guide' });
    expect((read.contents[0] as { text: string }).text).toBe('ran get_guide');
  });

  it('the launcher exits by itself, with code 0, when Claude Code closes its input, connected or not', async () => {
    for (const withApp of [false, true]) {
      const dir = mkdtempSync(join(tmpdir(), 'drydock-launcher-exit-'));
      const apps: { close(): Promise<void> }[] = [];
      try {
        copyLauncher(dir);
        writeFileSync(join(dir, LAUNCHER_LIST_FILE), JSON.stringify(list));
        if (withApp) {
          apps.push(await startEndpoint({ dir, connect: (t) => void createToolServer(fakeHost(), { instructions: APP_INSTRUCTIONS }).connect(t), log: () => undefined }));
        }
        const c = spawn(process.execPath, [join(dir, 'drydock-mcp-app.cjs')], { env: { ...process.env, DRYDOCK_USER_DATA: dir }, stdio: 'pipe' });
        let out = '';
        c.stdout.on('data', (b: Buffer) => (out += b.toString('utf8')));
        const send = (m: object): void => void c.stdin.write(`${JSON.stringify(m)}\n`);
        send({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: list.protocolVersions[0], capabilities: {}, clientInfo: { name: 't', version: '0' } } });
        send({ jsonrpc: '2.0', method: 'notifications/initialized' });
        send({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'get_design_summary', arguments: {} } });
        await expect.poll(() => out.includes('"id":2'), { timeout: 10_000 }).toBe(true);
        const exited = new Promise<number | null>((res) => c.on('exit', res));
        c.stdin.end();
        const code = await Promise.race([exited, new Promise<'still running'>((res) => setTimeout(() => res('still running'), 1500))]);
        if (code === 'still running') c.kill();
        expect(code).toBe(0);
        expect(out).toContain(withApp ? 'ran get_design_summary' : JSON.stringify(TEXT.claude.notRunning).slice(1, -1));
      } finally {
        for (const a of apps) await a.close();
        rmSync(dir, { recursive: true, force: true });
      }
    }
  });
  // The Claude desktop app runs the extension's entry file through a wrapper of its own, so the launcher is not the main
  // module there: it must start however it is loaded.
  for (const how of ['require', 'import'] as const) {
    it(`loaded by a host's wrapper with ${how}(), the launcher starts and answers initialize`, async () => {
      const dir = mkdtempSync(join(tmpdir(), 'drydock-launcher-wrapped-'));
      const host = mkdtempSync(join(tmpdir(), 'drydock-launcher-host-'));
      try {
        const launcher = copyLauncher(dir);
        writeFileSync(join(dir, LAUNCHER_LIST_FILE), JSON.stringify(list));
        const wrapper = join(host, how === 'require' ? 'wrapper.cjs' : 'wrapper.mjs');
        writeFileSync(wrapper, how === 'require' ? 'require(process.argv[2]);\n' : 'await import(process.argv[2]);\n');
        const target = how === 'require' ? launcher : pathToFileURL(launcher).href;
        const c = spawn(process.execPath, [wrapper, target], { env: { ...process.env, DRYDOCK_USER_DATA: dir }, stdio: 'pipe' });
        let out = '';
        c.stdout.on('data', (b: Buffer) => (out += b.toString('utf8')));
        const exited = new Promise<number | null>((res) => c.on('exit', res));
        try {
          c.stdin.write(`${JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: list.protocolVersions[0], capabilities: {}, clientInfo: { name: 't', version: '0' } } })}\n`);
          await expect.poll(() => out.includes('"id":1'), { timeout: 5000 }).toBe(true);
          const answer = JSON.parse(out.split('\n').find((l) => l.includes('"id":1'))!) as { result?: { serverInfo?: { name?: string } } };
          expect(answer.result?.serverInfo?.name).toBeTruthy();
          c.stdin.end();
          expect(await exited).toBe(0);
        } finally {
          c.kill();
        }
      } finally {
        rmSync(dir, { recursive: true, force: true });
        rmSync(host, { recursive: true, force: true });
      }
    });
  }
});
