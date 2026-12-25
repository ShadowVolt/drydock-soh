// SPDX-License-Identifier: MIT
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, cpSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateRawSync } from 'node:zlib';
import { describe, expect, it } from 'vitest';
import { buildLauncher, LAUNCHER_CORE_FILE, LAUNCHER_FILE, MCPB_FILE, MCPB_ICON_FILE, MCPB_ICON_SOURCE, mcpbManifest, zip } from '../scripts/build-launcher';
import { LAUNCHER_LIST_FILE, launcherList } from '../src/main/launcher-list';
import { TEXT } from '../src/shared/text';

/** The files in a zip, read from its central directory. */
function unzip(z: Buffer): Map<string, Buffer> {
  const end = z.lastIndexOf(Buffer.from([0x50, 0x4b, 0x05, 0x06]));
  const count = z.readUInt16LE(end + 10);
  let at = z.readUInt32LE(end + 16);
  const out = new Map<string, Buffer>();
  for (let i = 0; i < count; i++) {
    expect(z.readUInt32LE(at)).toBe(0x02014b50);
    const method = z.readUInt16LE(at + 10);
    const size = z.readUInt32LE(at + 20);
    const nameLen = z.readUInt16LE(at + 28);
    const extra = z.readUInt16LE(at + 30);
    const comment = z.readUInt16LE(at + 32);
    const local = z.readUInt32LE(at + 42);
    const name = z.subarray(at + 46, at + 46 + nameLen).toString('utf8');
    const start = local + 30 + z.readUInt16LE(local + 26) + z.readUInt16LE(local + 28);
    const packed = z.subarray(start, start + size);
    out.set(name, method === 8 ? inflateRawSync(packed) : packed);
    at += 46 + nameLen + extra + comment;
  }
  return out;
}

describe('the Claude desktop extension', () => {
  it('its manifest has what the MCPB spec requires, and runs the launcher with Node from the bundle', async () => {
    const m = mcpbManifest('1.2.3', await launcherList()) as Record<string, any>;
    expect(m.manifest_version).toBe('0.3');
    for (const k of ['name', 'version', 'description', 'author', 'server']) expect(m[k], k).toBeDefined();
    expect(m.version).toBe('1.2.3');
    expect(m.author.name).toBeTruthy();
    // The spec's icon: a PNG, by its path in the bundle.
    expect(m.icon).toBe(MCPB_ICON_FILE);
    expect(MCPB_ICON_FILE).toMatch(/\.png$/);
    expect(m.server.type).toBe('node');
    // The app's list can change after the extension is installed, and the Claude desktop app is on Windows (and macOS) only.
    expect(m.tools_generated).toBe(true);
    expect(m.compatibility.platforms).toEqual(['win32']);
    expect(m.server.entry_point).toBe(`server/${LAUNCHER_FILE}`);
    expect(m.server.mcp_config).toEqual({ command: 'node', args: [`\${__dirname}/server/${LAUNCHER_FILE}`] });
    expect(m.tools.map((t: { name: string }) => t.name)).toContain('get_design_summary');
    // The launcher's own tool, last, as it lists it.
    expect(m.tools.at(-1)).toEqual({ name: 'start_drydock', description: TEXT.claude.start.description.split('. ')[0] + '.' });
    for (const t of m.tools) expect(Object.keys(t).every((k) => k === 'name' || k === 'description')).toBe(true);
  });

  it('the build packs the same launcher the app runs, with its list, the manifest and the icon', async () => {
    const appDir = mkdtempSync(join(tmpdir(), 'drydock-mcpb-'));
    try {
      const source = fileURLToPath(new URL('../launcher', import.meta.url));
      mkdirSync(join(appDir, 'dist'), { recursive: true });
      cpSync(source, join(appDir, 'dist', 'launcher'), { recursive: true });
      const icon = join(fileURLToPath(new URL('..', import.meta.url)), MCPB_ICON_SOURCE);
      mkdirSync(dirname(join(appDir, MCPB_ICON_SOURCE)), { recursive: true });
      cpSync(icon, join(appDir, MCPB_ICON_SOURCE));
      writeFileSync(join(appDir, 'package.json'), JSON.stringify({ version: '0.9.0' }));
      await buildLauncher(appDir);
      const files = unzip(readFileSync(join(appDir, 'dist', 'mcpb', MCPB_FILE)));
      expect([...files.keys()].sort()).toEqual([MCPB_ICON_FILE, 'manifest.json', `server/${LAUNCHER_CORE_FILE}`, `server/${LAUNCHER_FILE}`, `server/${LAUNCHER_LIST_FILE}`].sort());
      // The icon is the committed 512 px PNG, byte for byte.
      const png = files.get(MCPB_ICON_FILE)!;
      expect(png.equals(readFileSync(icon))).toBe(true);
      expect(png.subarray(0, 8).equals(Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]))).toBe(true);
      expect([png.readUInt32BE(16), png.readUInt32BE(20)]).toEqual([512, 512]);
      expect(JSON.parse(files.get('manifest.json')!.toString('utf8')).icon).toBe(MCPB_ICON_FILE);
      // Both launcher files, the entry and the core it loads, byte for byte.
      expect(files.get(`server/${LAUNCHER_FILE}`)!.equals(readFileSync(join(source, LAUNCHER_FILE)))).toBe(true);
      expect(files.get(`server/${LAUNCHER_CORE_FILE}`)!.equals(readFileSync(join(source, LAUNCHER_CORE_FILE)))).toBe(true);
      expect(readFileSync(join(source, LAUNCHER_FILE), 'utf8')).toContain(`require('./${LAUNCHER_CORE_FILE}')`);
      expect(files.get(`server/${LAUNCHER_LIST_FILE}`)!.equals(readFileSync(join(appDir, 'dist', 'launcher', LAUNCHER_LIST_FILE)))).toBe(true);
      expect(JSON.parse(files.get('manifest.json')!.toString('utf8')).version).toBe('0.9.0');
    } finally {
      rmSync(appDir, { recursive: true, force: true });
    }
  });

  it('a zip of the same files is the same bytes', () => {
    const files = [{ name: 'a.txt', data: Buffer.from('hello') }, { name: 'b/c.txt', data: Buffer.alloc(5000, 7) }];
    expect(zip(files).equals(zip(files))).toBe(true);
    const back = unzip(zip(files));
    expect(back.get('a.txt')!.toString()).toBe('hello');
    expect(back.get('b/c.txt')!.equals(files[1]!.data)).toBe(true);
  });
});

describe('one server name on every route', () => {
  it('the extension, the command and the .mcp.json entry all name the server drydock', async () => {
    const { connectCommand, mcpJsonEntry, SERVER_NAME } = await import('../src/main/mcp-endpoint');
    expect(SERVER_NAME).toBe('drydock');
    expect((mcpbManifest('1.0.0', await launcherList()) as { name: string }).name).toBe(SERVER_NAME);
    const install = { packaged: true, execPath: 'D.exe', launcher: 'l.cjs' };
    expect(connectCommand(install)).toMatch(new RegExp(`^claude mcp add ${SERVER_NAME} `));
    expect(Object.keys((JSON.parse(mcpJsonEntry(install)) as { mcpServers: object }).mcpServers)).toEqual([SERVER_NAME]);
  });
});

describe('the page for developers and the Claude tools doc keep the two servers apart', () => {
  it('the standalone server is drydock-files in every example, so it never shadows the app server drydock', () => {
    for (const doc of ['docs/development.md', 'docs/claude-tools.md']) {
      const text = readFileSync(fileURLToPath(new URL(`../../../${doc}`, import.meta.url)), 'utf8');
      expect(text, doc).toContain('claude mcp add drydock-files -- node');
      expect(text, doc).not.toMatch(/claude mcp add drydock -- node .*drydock-mcp\.mjs/);
      expect(text, doc).not.toMatch(/"drydock": \{\s*"command": "node",\s*"args": \[\s*"[^"]*drydock-mcp\.mjs/);
    }
  });
});
