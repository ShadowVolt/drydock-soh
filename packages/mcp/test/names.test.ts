// SPDX-License-Identifier: MIT
// The server takes a tool's old name as its new one, and lists the new one alone.
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { NAMES } from '@drydock-soh/tools';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { InMemoryTransport } from '@modelcontextprotocol/sdk/inMemory.js';
import { expect, it } from 'vitest';
import { createDrydockServer } from '../src/server';

it('reaches the same tool by either name', async () => {
  const root = mkdtempSync(join(tmpdir(), 'drydock-mcp-names-'));
  const { server } = createDrydockServer({ root, log: () => undefined });
  const [a, b] = InMemoryTransport.createLinkedPair();
  const client = new Client({ name: 'test', version: '0' });
  await Promise.all([server.connect(a), client.connect(b)]);
  const listed = new Set((await client.listTools()).tools.map((t) => t.name));
  for (const [old, now] of NAMES) {
    expect(listed.has(now), now).toBe(true);
    expect(listed.has(old), old).toBe(false);
    // With no design open a tool says so or refuses its input: the same answer by either name.
    const said = await client.callTool({ name: old, arguments: {} });
    expect(said, old).toEqual(await client.callTool({ name: now, arguments: {} }));
    expect(JSON.stringify(said), old).not.toContain('There is no tool');
  }
  await client.close();
  rmSync(root, { recursive: true, force: true });
});
