// SPDX-License-Identifier: MIT
// An end-to-end run through a real MCP client: the SDK's Client starts drydock-mcp as its own process over stdio, with a
// temporary --root, and walks the first guided steps on a scratch design. It checks each result's shape, that stdout
// carried only protocol frames (the client reports any other line as a transport error), and that the process exits
// when the client closes. A readable transcript goes to transcripts/ when that folder
// exists (a local note for the reviewer; it is not part of the checkout).
import { existsSync, readFileSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { afterAll, beforeAll, describe, expect, it } from 'vitest';
import { GUIDE_STEPS } from '@drydock-soh/core/api';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { getDefaultEnvironment, StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { ElicitRequestSchema } from '@modelcontextprotocol/sdk/types.js';

const HERE = dirname(fileURLToPath(import.meta.url));
const BIN = join(HERE, '..', 'bin', 'drydock-mcp.mjs');
const NOTES = join(HERE, '..', '..', '..', 'transcripts');

type Block = { type: string; text?: string; data?: string; mimeType?: string };
const blocks = (r: unknown): Block[] => (r as { content: Block[] }).content;
const textOf = (r: unknown): string => blocks(r).filter((c) => c.type === 'text').map((c) => c.text).join('\n');
const failed = (r: unknown): boolean => (r as { isError?: boolean }).isError === true;

let root: string;
let client: Client;
let transport: StdioClientTransport;
const transportErrors: string[] = [];
let stderr = '';
const transcript: string[] = [];
const asked: string[] = [];

const trim = (s: string, n = 700): string => (s.length > n ? `${s.slice(0, n)}\n... (${s.length - n} more characters)` : s);
const note = (title: string, request: unknown, result: string): void => {
  transcript.push(`## ${title}\n\nRequest: \`${JSON.stringify(request)}\`\n\n\`\`\`\n${trim(result)}\n\`\`\`\n`);
};
async function call(name: string, args: Record<string, unknown> = {}): Promise<{ r: unknown; text: string }> {
  const r = await client.callTool({ name, arguments: args });
  const images = blocks(r).filter((c) => c.type === 'image').map((c) => `\n[image ${c.mimeType}, ${Buffer.from(c.data ?? '', 'base64').length} bytes]`);
  const text = textOf(r) + images.join('');
  note(`tools/call ${name}${failed(r) ? ' (error result)' : ''}`, args, text);
  return { r, text };
}

beforeAll(async () => {
  root = mkdtempSync(join(tmpdir(), 'drydock-mcp-e2e-'));
  // The transport hands on a few variables alone: the core's module a run names (SOH_CORE_WASM) goes with them.
  const core = process.env['SOH_CORE_WASM'];
  transport = new StdioClientTransport({ command: process.execPath, args: [BIN, '--root', root], stderr: 'pipe', env: { ...getDefaultEnvironment(), ...(core ? { SOH_CORE_WASM: core } : {}) } });
  transport.onerror = (e) => transportErrors.push(e.message);
  transport.stderr?.on('data', (d: Buffer | string) => (stderr += String(d)));
  // The client answers the server's confirmation prompt (elicitation) as a user who says yes would.
  client = new Client({ name: 'drydock-e2e', version: '0' }, { capabilities: { elicitation: { form: {} } } });
  client.setRequestHandler(ElicitRequestSchema, async (req) => {
    asked.push((req.params as { message: string }).message);
    return { action: 'accept', content: {} };
  });
  await client.connect(transport);
}, 60_000);

afterAll(async () => {
  await client?.close().catch(() => undefined);
  if (existsSync(NOTES)) {
    const head = [
      '# Task 11: end-to-end transcript',
      '',
      'Written by packages/mcp/test/e2e.test.ts: the SDK Client starts `drydock-mcp --root <temporary folder>` as a separate process over stdio. Results are trimmed.',
      '',
    ];
    // The temporary folders are named <root> and <tmp>, as they appear plain or escaped inside the JSON requests.
    const both = (p: string): string[] => [p, JSON.stringify(p).slice(1, -1)];
    let out = [...head, ...transcript].join('\n');
    for (const p of both(root)) out = out.replaceAll(p, '<root>');
    for (const p of both(tmpdir())) out = out.replaceAll(p, '<tmp>');
    writeFileSync(join(NOTES, 'task-11-e2e-transcript.md'), out);
  }
  rmSync(root, { recursive: true, force: true });
});

describe('drydock-mcp through a real client over stdio', () => {
  it('walks the first guided steps on a scratch design and shuts down cleanly', async () => {
    expect(client.getServerVersion()?.name).toBeTruthy();

    // The tools, the guide as a resource, and the prompt.
    const { tools } = await client.listTools();
    note('tools/list', {}, tools.map((t) => t.name).join(', '));
    const names = tools.map((t) => t.name);
    for (const n of ['new_design', 'get_guide', 'add_room', 'check', 'explain_problem', 'render_view', 'undo', 'redo', 'save_design']) expect(names).toContain(n);
    for (const t of tools) {
      expect(t.description, t.name).toBeTruthy();
      expect(JSON.stringify(t.inputSchema), t.name).not.toMatch(/\$ref|\$defs/);
    }

    const { resources } = await client.listResources();
    expect(resources.map((x) => x.uri)).toEqual(['drydock://guide']);
    const guide = await client.readResource({ uri: 'drydock://guide' });
    const guideText = (guide.contents[0] as { text: string }).text;
    note('resources/read drydock://guide', {}, guideText);
    for (const s of GUIDE_STEPS) expect(guideText).toContain(`[${s.id}]`);

    const prompt = await client.getPrompt({ name: 'start-guided-session', arguments: { ship: 'a small courier' } });
    const promptText = (prompt.messages[0]!.content as { text: string }).text;
    note('prompts/get start-guided-session', { ship: 'a small courier' }, promptText);
    expect(prompt.messages[0]!.role).toBe('user');
    expect(promptText).toContain('drydock://guide');
    expect(promptText).toContain('a small courier');

    // A scratch design and the first guide steps.
    const made = await call('new_design', { name: 'Scratch Courier' });
    expect(failed(made.r)).toBe(false);
    expect(made.text).toContain('Started');
    for (const step of GUIDE_STEPS.slice(0, 3)) {
      const g = await call('get_guide', { id: step.id });
      expect(failed(g.r)).toBe(false);
      expect(g.text).toContain(`[${step.id}]`);
      expect(g.text).toContain('Done when:');
    }

    // Edits.
    const room = await call('add_room', { name: 'Hold', walls: 'plain', light: 'Bright', at: [6, 5, 0], size: [12, 10, 8] });
    expect(failed(room.r)).toBe(false);
    expect(room.text).toMatch(/^Made Hold, /);
    const room2 = await call('add_room', { name: 'Mess', walls: 'plain', light: 'Bright', at: [19, 5, 0], size: [10, 10, 8] });
    expect(failed(room2.r)).toBe(false);
    // Final review I4: a door and landing gear go in over JSON, their faces given as shapes.
    const door = await call('add_vanishing_door', { faces: { shapes: [{ shape: 'box', args: [[12, 4, 0], [12.5, 6, 7]] }] }, opts: { group: 'Hold' } });
    expect(failed(door.r)).toBe(false);
    expect(door.text).toMatch(/^add door: /);
    const gear = await call('add_vanishing_gear', { faces: { shapes: [{ shape: 'cylinder', args: [[6, 5, -3], 0.4, 3, 12] }] }, opts: { group: 'Gear' } });
    expect(failed(gear.r)).toBe(false);
    expect(gear.text).toMatch(/^add landing gear: /);
    const summary = (await call('get_design_summary')).text;
    expect(summary).toMatch(/Door/);
    expect(summary).toMatch(/LandingGear|Landing gear/i);
    await call('undo');
    await call('undo');

    const hist = await call('history');
    expect(hist.text).toContain('Undo would take back "Add room"');

    // The check lists problems with #N handles; explain_problem takes one.
    const checked = await call('check');
    expect(failed(checked.r)).toBe(false);
    expect(checked.text).toMatch(/#1 /);
    const explained = await call('explain_problem', { key: '#1' });
    expect(failed(explained.r)).toBe(false);
    expect(explained.text.length).toBeGreaterThan(20);
    const nope = await call('explain_problem', { key: '#9999' });
    expect(failed(nope.r)).toBe(true);

    // A picture: one image block and a text block.
    const view = await call('render_view', { view: 'top', size: 200 });
    const vb = blocks(view.r);
    const image = vb.find((c) => c.type === 'image')!;
    expect(image.mimeType).toBe('image/png');
    expect(Buffer.from(image.data!, 'base64').subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a');
    expect(vb.find((c) => c.type === 'text')!.text).toContain('Rendered the top view.');

    // Undo then redo, and the design is the same again.
    const before = (await call('get_design_summary')).text;
    const undone = await call('undo');
    expect(undone.text).toContain('Undid "Add room"');
    const redone = await call('redo');
    expect(redone.text).toContain('Redid "Add room"');
    expect((await call('get_design_summary')).text).toBe(before);

    // Saving: inside the root works and writes the file; outside it is refused, and the model can't widen access.
    const saved = await call('save_design', { path: 'scratch.SoH' });
    expect(failed(saved.r)).toBe(false);
    expect(saved.text).toContain('Saved');
    expect(readFileSync(join(root, 'scratch.SoH')).length).toBeGreaterThan(100);
    const outsidePath = join(tmpdir(), 'drydock-mcp-e2e-outside.SoH');
    const outside = await call('save_design', { path: outsidePath });
    expect(failed(outside.r)).toBe(true);
    expect(outside.text).toContain('outside the project folder');
    expect(existsSync(outsidePath)).toBe(false);
    const dotdot = await call('save_design', { path: '../escape.SoH' });
    expect(failed(dotdot.r)).toBe(true);

    // A file outside the folder, asked for mid-session: the user's yes (through the client's prompt) opens exactly it.
    const away = mkdtempSync(join(tmpdir(), 'drydock-mcp-e2e-away-'));
    try {
      writeFileSync(join(away, 'plan.SoH'), readFileSync(join(root, 'scratch.SoH')));
      writeFileSync(join(away, 'other.SoH'), readFileSync(join(root, 'scratch.SoH')));
      const before = await call('open_design', { path: join(away, 'plan.SoH'), discard_changes: true });
      expect(failed(before.r)).toBe(true);
      expect(before.text).toContain('request_file_access');
      const granted = await call('request_file_access', { path: join(away, 'plan.SoH'), reason: 'the plan the user keeps elsewhere' });
      expect(failed(granted.r)).toBe(false);
      expect(asked).toHaveLength(1);
      expect(asked[0]).toContain(join(away, 'plan.SoH'));
      expect(asked[0]).toContain("Claude's reason: the plan the user keeps elsewhere");
      const opened = await call('open_design', { path: join(away, 'plan.SoH'), discard_changes: true });
      expect(failed(opened.r)).toBe(false);
      const other = await call('open_design', { path: join(away, 'other.SoH'), discard_changes: true });
      expect(failed(other.r)).toBe(true);
    } finally {
      rmSync(away, { recursive: true, force: true });
    }

    // The saved file opens again through the same server.
    const reopened = await call('open_design', { path: 'scratch.SoH', discard_changes: true });
    expect(failed(reopened.r)).toBe(false);
    expect(reopened.text).toContain(`Opened ${join(root, 'scratch.SoH')}`);

    // Stdout carried only protocol frames: the client reports any line that isn't one as a transport error.
    expect(transportErrors).toEqual([]);
    expect(stderr).not.toMatch(/TypeError|ReferenceError|Unhandled/);

    // Shut down cleanly: closing the client ends the process.
    const proc = (transport as unknown as { _process?: { exitCode: number | null; once: (e: string, f: (c: number | null) => void) => void } })._process;
    const exited = new Promise<number | null>((res) => {
      if (!proc) return res(0);
      if (proc.exitCode !== null) return res(proc.exitCode);
      proc.once('exit', res);
    });
    await client.close();
    const code = await exited;
    note('shutdown', {}, `client closed; process exit code ${String(code)}`);
    expect([0, null]).toContain(code);
  }, 120_000);
});
