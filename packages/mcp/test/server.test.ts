// SPDX-License-Identifier: MIT
// The MCP server over the SDK's in-memory transport: the tool list is the registry, a call round-trips, a picture comes
// back as image content with its description beside it, a refusal is the call's error, and the guide is a resource and a
// prompt.
import { existsSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { GUIDE_STEPS } from '@drydock-soh/core/api';
import { inlineRefs, listedTool, ToolRefused, tools } from '@drydock-soh/tools';
import type { Server } from '@modelcontextprotocol/sdk/server/index.js';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { InMemoryTransport } from '@modelcontextprotocol/sdk/inMemory.js';
import { allowFrom, rootFrom } from '../src/args';
import { createDrydockServer, createToolServer, GUIDE_PROMPT, GUIDE_URI, REQUEST_FILE_TOOL, toContent, type ToolHost } from '../src/server';

let root: string;
let client: Client;
const logged: string[] = [];

beforeEach(async () => {
  root = mkdtempSync(join(tmpdir(), 'drydock-mcp-'));
  const { server } = createDrydockServer({ root, log: (m) => logged.push(m) });
  const [a, b] = InMemoryTransport.createLinkedPair();
  client = new Client({ name: 'test', version: '0' });
  await Promise.all([server.connect(a), client.connect(b)]);
});
afterEach(async () => {
  await client.close();
  rmSync(root, { recursive: true, force: true });
  logged.length = 0;
});

const textOf = (r: unknown): string =>
  ((r as { content: unknown }).content as { type: string; text?: string }[]).filter((c) => c.type === 'text').map((c) => c.text).join('\n');

describe('tools', () => {
  it("lists exactly the registry, in its order, then the host's request_file_access, each with a schema without $ref", async () => {
    const { tools: listed } = await client.listTools();
    expect(listed.map((t) => t.name)).toEqual([...tools.map((t) => t.name), REQUEST_FILE_TOOL]);
    expect(JSON.stringify(listed.at(-1)!.inputSchema)).not.toMatch(/\$ref|\$defs/);
    for (const [i, t] of tools.entries()) {
      expect(listed[i]).toEqual(listedTool(t));
      expect(listed[i]!.inputSchema.type).toBe('object');
      expect(JSON.stringify(listed[i]!.inputSchema), t.name).not.toMatch(/\$ref|\$defs/);
    }
  });

  it('round-trips a call: a new design, then undo history through the same session', async () => {
    const made = await client.callTool({ name: 'new_design', arguments: { name: 'Test Ship' } });
    expect(made.isError).toBeFalsy();
    expect(textOf(made)).toContain('Started');
    const hist = await client.callTool({ name: 'history', arguments: {} });
    expect(hist.isError).toBeFalsy();
  });

  it('returns a picture as image content (base64 PNG) with its description in the text beside it', async () => {
    await client.callTool({ name: 'new_design', arguments: {} });
    const r = await client.callTool({ name: 'render_view', arguments: { view: 'top', size: 200 } });
    expect(r.isError).toBeFalsy();
    const content = r.content as { type: string; data?: string; mimeType?: string; text?: string }[];
    const image = content.find((c) => c.type === 'image')!;
    expect(image.mimeType).toBe('image/png');
    expect(Buffer.from(image.data!, 'base64').subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a');
    const text = content.find((c) => c.type === 'text')!;
    expect(text.text).toContain('Rendered the top view.');
  });

  it("a tool's refusal comes back as the call's error with the tool's own message", async () => {
    const r = await client.callTool({ name: 'render_view', arguments: {} });
    expect(r.isError).toBe(true);
    expect(textOf(r)).toMatch(/no design is open/);
  });

  it('an unknown tool is an error naming the tools', async () => {
    const r = await client.callTool({ name: 'fly_ship', arguments: {} });
    expect(r.isError).toBe(true);
    expect(textOf(r)).toContain('get_guide');
  });

  it('keeps the root: a path outside the project folder is refused', async () => {
    const r = await client.callTool({ name: 'open_design', arguments: { path: '../elsewhere.SoH' } });
    expect(r.isError).toBe(true);
    expect(textOf(r)).toContain(root);
  });

  it('--allow: exactly the named files can be opened, and a neighbour is refused with a hint about --allow', async () => {
    const away = mkdtempSync(join(tmpdir(), 'drydock-mcp-away-'));
    try {
      const named = join(away, 'named.SoH');
      const other = join(away, 'other.SoH');
      const second = join(away, 'second.SoH');
      for (const f of [named, other, second]) writeFileSync(f, 'not a design');
      const { server } = createDrydockServer({ root, allow: [named, second], log: () => undefined });
      const [a, b] = InMemoryTransport.createLinkedPair();
      const c2 = new Client({ name: 'test', version: '0' });
      await Promise.all([server.connect(a), c2.connect(b)]);
      const ok = await c2.callTool({ name: 'open_design', arguments: { path: named } });
      const ok2 = await c2.callTool({ name: 'open_design', arguments: { path: second } });
      const no = await c2.callTool({ name: 'open_design', arguments: { path: other } });
      // Allowed files get past the check (the content then fails as a design); the neighbour is refused at the check.
      expect(textOf(ok)).not.toContain('is outside the project folder');
      expect(textOf(ok2)).not.toContain('is outside the project folder');
      expect(no.isError).toBe(true);
      expect(textOf(no)).toContain('is outside the project folder');
      expect(textOf(no)).toContain('--allow');
      await c2.close();
    } finally {
      rmSync(away, { recursive: true, force: true });
    }
  });

  it('--allow: a file that does not exist stops the server from starting, naming the file', () => {
    expect(() => createDrydockServer({ root, allow: [join(root, 'gone.SoH')], log: () => undefined })).toThrow(/gone.SoH/);
  });

  // Final review I1: the core's notes reach the call's text as a Notes block.
  it("puts the core's notes in the call's text", async () => {
    await client.callTool({ name: 'new_design', arguments: {} });
    const r = await client.callTool({ name: 'set_palette_slot', arguments: { index: 3, slot: { texLibId: 125, image: null, imageName: null } } });
    expect(r.isError).toBeFalsy();
    expect(textOf(r)).toMatch(/\n\nNotes:\n- library texture 125 repeats sideways only/);
  });

  // Final review I3: JSON can't carry bytes, so a script's inputs come over MCP as paths in the project folder.
  it("hands a script a file's bytes when run_script's inputs name a path", async () => {
    writeFileSync(join(root, 'four.bin'), new Uint8Array([9, 8, 7, 6]));
    await client.callTool({ name: 'new_design', arguments: {} });
    const r = await client.callTool({ name: 'run_script', arguments: { code: 'return Array.from(inputs.four);', description: 'read', inputs: { four: 'four.bin' } } });
    expect(textOf(r)).toMatch(/Returned: \[\s*9,\s*8,\s*7,\s*6\s*\]/);
    expect(r.isError).toBeFalsy();
  });

  it("a picture and a script count from the folder of the ship's file: a new ship's from its first save on, and after a save elsewhere", async () => {
    const ask = async (name: string, args: Record<string, unknown>): Promise<string> => {
      const r = await client.callTool({ name, arguments: args });
      expect(r.isError, textOf(r)).toBeFalsy();
      return textOf(r);
    };
    const draw = { view: 'top', size: 64, save: 'renders/top.png' };
    const at = (...folder: string[]): string => join(root, ...folder, 'renders', 'top.png');
    await ask('new_design', {});
    expect(await ask('render_view', draw)).toContain(at());
    rmSync(join(root, 'renders'), { recursive: true });
    await ask('save_design', { path: 'ships/n/N.SoH' });
    expect(await ask('render_view', draw)).toContain(at('ships', 'n'));
    writeFileSync(join(root, 'ships', 'n', 'build.js'), 'return 7;');
    expect(await ask('run_script', { file: 'build.js', description: 'read' })).toContain('Returned: 7');
    await ask('save_design', { path: 'ships/m/M.SoH' });
    expect(await ask('render_view', draw)).toContain(at('ships', 'm'));
    expect([at(), at('ships', 'n'), at('ships', 'm')].map((p) => existsSync(p))).toEqual([false, true, true]);
  });

  it('serves calls sent together one after the other', async () => {
    writeFileSync(join(root, 'note.txt'), 'x');
    const calls = await Promise.all([
      client.callTool({ name: 'new_design', arguments: {} }),
      client.callTool({ name: 'new_design', arguments: { discard_changes: true } }),
      client.callTool({ name: 'history', arguments: {} }),
    ]);
    expect(calls.every((c) => !c.isError)).toBe(true);
  });
});

describe('the guide', () => {
  it('is the resource drydock://guide, with every step', async () => {
    const { resources } = await client.listResources();
    expect(resources.map((r) => r.uri)).toEqual([GUIDE_URI]);
    const { contents } = await client.readResource({ uri: GUIDE_URI });
    const text = (contents[0] as { text: string }).text;
    for (const s of GUIDE_STEPS) expect(text).toContain(`[${s.id}]`);
    const viaTool = await client.callTool({ name: 'get_guide', arguments: {} });
    expect(text).toBe(textOf(viaTool));
  });

  it('refuses another resource', async () => {
    await expect(client.readResource({ uri: 'drydock://other' })).rejects.toThrow(/no resource/);
  });

  it('is offered as the prompt start-guided-session, which names the guide and takes an optional ship', async () => {
    const { prompts } = await client.listPrompts();
    expect(prompts.map((p) => p.name)).toEqual([GUIDE_PROMPT]);
    const plain = await client.getPrompt({ name: GUIDE_PROMPT });
    expect(plain.messages[0]!.role).toBe('user');
    expect((plain.messages[0]!.content as { text: string }).text).toContain(GUIDE_URI);
    const named = await client.getPrompt({ name: GUIDE_PROMPT, arguments: { ship: 'a small courier' } });
    expect((named.messages[0]!.content as { text: string }).text).toContain('a small courier');
  });
});

describe('helpers', () => {
  it('inlineRefs replaces a $ref by its definition, keeping the field description, and drops $defs', () => {
    const out = inlineRefs({
      type: 'object',
      properties: { g: { $ref: '#/$defs/g', description: 'mine' } },
      $defs: { g: { description: 'theirs', anyOf: [{ type: 'string' }, { type: 'number' }] } },
    });
    expect(out).toEqual({ type: 'object', properties: { g: { description: 'mine', anyOf: [{ type: 'string' }, { type: 'number' }] } } });
  });

  it('inlineRefs refuses a loop and a reference it cannot find', () => {
    expect(() => inlineRefs({ properties: { a: { $ref: '#/$defs/a' } }, $defs: { a: { items: { $ref: '#/$defs/a' } } } })).toThrow(/refers to itself/);
    expect(() => inlineRefs({ properties: { a: { $ref: '#/$defs/zz' } } })).toThrow(/not in its \$defs/);
  });

  it('toContent adds a picture description only when the text lacks it, and lists the notes', () => {
    const png = new Uint8Array([1, 2, 3]);
    const had = toContent({ text: 'Drew it. A top view.', images: [{ png, description: 'A top view.' }] });
    expect(had).toHaveLength(2);
    expect((had[0] as { text: string }).text).toBe('Drew it. A top view.');
    const lacked = toContent({ text: 'Drew it.', images: [{ png, description: 'A top view.' }], warnings: ['careful'] });
    expect((lacked[0] as { text: string }).text).toBe('Drew it.\n\nA top view.\n\nNotes:\n- careful');
    expect(lacked[1]).toEqual({ type: 'image', data: 'AQID', mimeType: 'image/png' });
  });

  it('rootFrom reads --root with a value or after =', () => {
    expect(rootFrom(['--root', 'a b'])).toBe('a b');
    expect(rootFrom(['--root=x'])).toBe('x');
    expect(rootFrom([])).toBeNull();
    expect(rootFrom(['--root'])).toBeNull();
    expect(rootFrom(['--root', '--other'])).toBeNull();
  });

  it('allowFrom collects every --allow, with a value or after =', () => {
    expect(allowFrom(['--root', 'r', '--allow', 'a.SoH', '--allow=b c.SoH', '--allow', 'd'])).toEqual(['a.SoH', 'b c.SoH', 'd']);
    expect(allowFrom(['--root', 'r'])).toEqual([]);
    expect(() => allowFrom(['--allow'])).toThrow(/--allow needs a file/);
    expect(() => allowFrom(['--allow', '--root'])).toThrow(/--allow needs a file/);
    expect(() => allowFrom(['--allow='])).toThrow(/--allow needs a file/);
  });
});

describe('a server over a tool host', () => {
  const host: ToolHost = {
    listed: [
      { name: 'echo', description: 'e', inputSchema: { type: 'object', properties: {} } },
      { name: 'get_guide', description: 'g', inputSchema: { type: 'object', properties: {} } },
    ],
    call: async () => ({ text: 'hi' }),
    requestFile: async () => 'ok',
  };
  const connected = async (server: Server): Promise<Client> => {
    const [a, b] = InMemoryTransport.createLinkedPair();
    const c = new Client({ name: 'test', version: '0' });
    await Promise.all([server.connect(a), c.connect(b)]);
    return c;
  };
  it('lists its tools and passes calls through', async () => {
    const c = await connected(createToolServer(host));
    expect((await c.listTools()).tools.map((t) => t.name).sort()).toEqual(['echo', 'get_guide', 'request_file_access']);
    expect((await c.callTool({ name: 'echo', arguments: {} })).content).toEqual([{ type: 'text', text: 'hi' }]);
    await c.close();
  });
  it('a host without get_guide is refused when the server is made, not when the guide is first read', () => {
    expect(() => createToolServer({ ...host, listed: host.listed.filter((t) => t.name !== 'get_guide') })).toThrow(/get_guide/);
  });
  it("a host's refusal is the tool's answer, not a failure", async () => {
    const c = await connected(createToolServer({ ...host, call: async () => { throw new ToolRefused('no'); } }));
    const r = await c.callTool({ name: 'echo', arguments: {} });
    expect(r.isError).toBe(true);
    expect(r.content).toEqual([{ type: 'text', text: 'no' }]);
    await c.close();
  });
});
