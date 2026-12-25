// SPDX-License-Identifier: MIT
// drydock-mcp as a process: a missing --root exits 1 with a plain message, and stdout carries only protocol frames,
// even through script runs the sandbox stops (QuickJS prints its assertions after those, to stderr). It runs on the core
// the tools run on, from whatever folder it is started.
import { spawn } from 'node:child_process';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { allChecks, newDesign } from '@drydock-soh/core/api';

const BIN = join(dirname(fileURLToPath(import.meta.url)), '..', 'bin', 'drydock-mcp.mjs');
let root: string;

/** Runs drydock-mcp to its end with `args`, as spawnSync would, but without blocking: the cases below run at once. */
const run = (args: string[]): Promise<{ status: number | null; stdout: string; stderr: string }> =>
  new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [BIN, ...args], { stdio: ['ignore', 'pipe', 'pipe'], timeout: 25_000 });
    let stdout = '';
    let stderr = '';
    child.stdout.setEncoding('utf8').on('data', (d: string) => (stdout += d));
    child.stderr.setEncoding('utf8').on('data', (d: string) => (stderr += d));
    child.on('error', reject);
    child.on('close', (status) => resolve({ status, stdout, stderr }));
  });

beforeAll(() => {
  root = mkdtempSync(join(tmpdir(), 'drydock-mcp-proc-'));
});
// Not rmSync: under Node 23 it gives up at once on a folder that a process just ended still holds, whatever its retries say.
afterAll(() => rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 }));

describe('drydock-mcp', () => {
  it.concurrent('exits 1 with a plain message when --root is missing', async () => {
    const r = await run([]);
    expect(r.status).toBe(1);
    expect(r.stdout).toBe('');
    expect(r.stderr).toContain('--root is needed');
    expect(r.stderr).toContain('usage: drydock-mcp --root <project folder>');
  });

  it.concurrent('exits 1 with a plain message when the root folder does not exist', async () => {
    const r = await run(['--root', join(root, 'no-such-folder')]);
    expect(r.status).toBe(1);
    expect(r.stdout).toBe('');
    expect(r.stderr).toContain("doesn't exist");
  });

  it.concurrent('exits 1 with a plain message when --root is a file', async () => {
    const f = join(root, 'a-file.txt');
    writeFileSync(f, 'x');
    const r = await run(['--root', f]);
    expect(r.status).toBe(1);
    expect(r.stdout).toBe('');
    expect(r.stderr).toContain('is a file, not a folder');
  });

  it.concurrent('exits 1 naming an --allow file that does not exist', async () => {
    const r = await run(['--root', root, '--allow', join(root, 'missing.SoH')]);
    expect(r.status).toBe(1);
    expect(r.stdout).toBe('');
    expect(r.stderr).toContain('missing.SoH');
    expect(r.stderr).toContain('--allow');
  });

  it.concurrent('exits 1 when --allow has no file after it', async () => {
    const r = await run(['--root', root, '--allow']);
    expect(r.status).toBe(1);
    expect(r.stderr).toContain('--allow needs a file');
  });

  it('writes only protocol frames to stdout, through script runs that are stopped, on the tools\' core from any folder', async () => {
    // Started in the project's folder, as a player's Claude does: no tsconfig there says which core the tools run on.
    const child = spawn(process.execPath, [BIN, '--root', root], { cwd: root, stdio: ['pipe', 'pipe', 'pipe'] });
    let out = '';
    let err = '';
    child.stdout.setEncoding('utf8').on('data', (d: string) => (out += d));
    child.stderr.setEncoding('utf8').on('data', (d: string) => (err += d));
    const send = (m: object): void => void child.stdin.write(`${JSON.stringify(m)}\n`);
    const frames = (): { id?: number; result?: unknown }[] => out.split('\n').filter(Boolean).map((l) => JSON.parse(l) as { id?: number });
    const waitFor = async (id: number): Promise<{ result?: { isError?: boolean; content?: { text?: string }[] } }> => {
      const until = Date.now() + 25_000;
      while (Date.now() < until) {
        const f = frames().find((x) => x.id === id);
        if (f) return f as never;
        await new Promise((r) => setTimeout(r, 50));
      }
      throw new Error(`no reply to ${id}; stderr: ${err}`);
    };
    try {
      send({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'test', version: '0' } } });
      await waitFor(1);
      send({ jsonrpc: '2.0', method: 'notifications/initialized' });
      send({ jsonrpc: '2.0', id: 2, method: 'tools/call', params: { name: 'new_design', arguments: {} } });
      await waitFor(2);
      send({ jsonrpc: '2.0', id: 5, method: 'tools/call', params: { name: 'check', arguments: { details: true } } }); // without them the size is one of the details counted
      const size = /#\d+(?= compressed-size)/.exec((await waitFor(5)).result?.content?.[0]?.text ?? '')?.[0];
      send({ jsonrpc: '2.0', id: 6, method: 'tools/call', params: { name: 'explain_problem', arguments: { key: size } } });
      const detail = allChecks(newDesign('spacecraft', 'S')).problems.find((p) => p.id === 'compressed-size')!.detail!;
      expect((await waitFor(6)).result?.content?.[0]?.text).toContain(detail);
      // A run past the time limit, and one past the memory limit: each is stopped, and each is an error result.
      send({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'run_script', arguments: { description: 'loop', code: 'while (true) {}' } } });
      const loop = await waitFor(3);
      send({ jsonrpc: '2.0', id: 4, method: 'tools/call', params: { name: 'run_script', arguments: { description: 'fill', code: 'const a = []; while (true) a.push(new Array(100000).fill(1));' } } });
      const fill = await waitFor(4);
      expect(loop.result?.isError).toBe(true);
      expect(fill.result?.isError).toBe(true);
      // Every line of stdout is one JSON-RPC message.
      const lines = out.split('\n').filter(Boolean);
      expect(lines.length).toBeGreaterThanOrEqual(4);
      for (const l of lines) expect(JSON.parse(l), l).toMatchObject({ jsonrpc: '2.0' });
    } finally {
      child.kill();
    }
  }, 60_000);
});
