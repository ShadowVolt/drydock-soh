// SPDX-License-Identifier: MIT
// The build's last step (package.json "build", run with tsx after the launcher is copied to dist/launcher): writes the
// launcher's list beside it (src/main/launcher-list.ts) and packs the Claude desktop extension, dist/mcpb/Drydock.mcpb.
// The extension is an MCPB bundle (https://github.com/anthropics/mcpb, MANIFEST.md, manifest_version 0.3): a zip with
// manifest.json, the icon and the launcher (its entry and core files) with its list under server/, the same files the app runs. The desktop app runs it with
// its own Node, so it needs no Electron and works with a packaged Drydock or one built from a checkout alike.
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { crc32, deflateRawSync } from 'node:zlib';
import { LAUNCHER_LIST_FILE, launcherList, type LauncherList } from '../src/main/launcher-list';
import { SERVER_NAME } from '../src/main/mcp-endpoint';

/** The launcher's entry file, which only starts it, and the file beside it that holds the server (launcher/). */
export const LAUNCHER_FILE = 'drydock-mcp-app.cjs';
export const LAUNCHER_CORE_FILE = 'drydock-mcp-app-core.cjs';
export const MCPB_FILE = 'Drydock.mcpb';
/** The extension's icon in the bundle, and where the build reads it from (build/icon, `npm run icon`). */
export const MCPB_ICON_FILE = 'icon.png';
export const MCPB_ICON_SOURCE = join('build', 'icon', 'png', '512x512.png');

/** The extension's manifest.json, for app version `version`. */
export function mcpbManifest(version: string, list: LauncherList): Record<string, unknown> {
  return {
    manifest_version: '0.3',
    name: SERVER_NAME,
    display_name: 'Drydock',
    version,
    description: 'Lets Claude work on the ship design open in the Drydock app.',
    long_description:
      'Drydock designs spaceships for Shores of Hazeron. This extension connects Claude to the active tab of the Drydock window you used last: ' +
      "Claude sees what you have selected and the view you are looking at, and its edits land in the same undo history as yours.\n\n" +
      'Drydock must be running with Claude Code connection turned on in its Preferences (Help › Connect AI Assistant… turns it on). ' +
      "The extension stays on either way: while Drydock isn't there, each tool call says what to do, and the next call after you start Drydock works. " +
      'Once Drydock has run on this computer, Claude can also open it with start_drydock.',
    author: { name: 'ShadowVolt' },
    icon: MCPB_ICON_FILE,
    server: {
      type: 'node',
      entry_point: `server/${LAUNCHER_FILE}`,
      mcp_config: { command: 'node', args: [`\${__dirname}/server/${LAUNCHER_FILE}`] },
    },
    // A snapshot of this build's list: the app's own, after an update, may differ.
    tools_generated: true,
    // The app's tools, then the launcher's own start_drydock, as the launcher lists them.
    tools: [...list.tools, { name: 'start_drydock', description: list.text.start.description }].map((t) => ({
      name: t.name,
      ...(t.description ? { description: firstSentence(t.description) } : {}),
    })),
    keywords: ['drydock', 'shores of hazeron', 'spaceship', 'design', '3d'],
    license: 'MIT',
    compatibility: {
      // The Claude desktop app runs on Windows and macOS; Drydock is built for Windows and Linux.
      platforms: ['win32'],
      runtimes: { node: '>=18.0.0' },
    },
  };
}

/** A tool description's first sentence, for the extension's tool list. */
function firstSentence(s: string): string {
  const m = /^[\s\S]*?[.!?](?=\s|$)/.exec(s);
  return (m ? m[0] : s).trim();
}

/**
 * A zip of `files` (path in the zip, bytes), deflated, dated 1980-01-01 so the same files give the same bytes. Only
 * what an MCPB needs: no folders as entries, no zip64.
 */
export function zip(files: readonly { name: string; data: Buffer }[]): Buffer {
  const local: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  const DOS_DATE = (0 << 9) | (1 << 5) | 1; // 1980-01-01
  for (const f of files) {
    const name = Buffer.from(f.name, 'utf8');
    const packed = deflateRawSync(f.data, { level: 9 });
    const crc = crc32(f.data) >>> 0;
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(20, 4); // version needed
    head.writeUInt16LE(0x0800, 6); // UTF-8 names
    head.writeUInt16LE(8, 8); // deflate
    head.writeUInt16LE(0, 10);
    head.writeUInt16LE(DOS_DATE, 12);
    head.writeUInt32LE(crc, 14);
    head.writeUInt32LE(packed.length, 18);
    head.writeUInt32LE(f.data.length, 22);
    head.writeUInt16LE(name.length, 26);
    head.writeUInt16LE(0, 28);
    local.push(head, name, packed);
    const dir = Buffer.alloc(46);
    dir.writeUInt32LE(0x02014b50, 0);
    dir.writeUInt16LE(20, 4); // made by
    dir.writeUInt16LE(20, 6);
    dir.writeUInt16LE(0x0800, 8);
    dir.writeUInt16LE(8, 10);
    dir.writeUInt16LE(0, 12);
    dir.writeUInt16LE(DOS_DATE, 14);
    dir.writeUInt32LE(crc, 16);
    dir.writeUInt32LE(packed.length, 20);
    dir.writeUInt32LE(f.data.length, 24);
    dir.writeUInt16LE(name.length, 28);
    // extra, comment, disk, internal attributes, external attributes: all 0
    dir.writeUInt32LE(offset, 42);
    central.push(dir, name);
    offset += head.length + name.length + packed.length;
  }
  const cd = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(cd.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...local, cd, end]);
}

/** Writes dist/launcher's list and dist/mcpb/Drydock.mcpb, for the app at `appDir`. */
export async function buildLauncher(appDir: string): Promise<void> {
  const launcherDir = join(appDir, 'dist', 'launcher');
  const list = await launcherList();
  const listText = `${JSON.stringify(list)}\n`;
  writeFileSync(join(launcherDir, LAUNCHER_LIST_FILE), listText);
  const version = (JSON.parse(readFileSync(join(appDir, 'package.json'), 'utf8')) as { version: string }).version;
  const bundle = zip([
    { name: 'manifest.json', data: Buffer.from(`${JSON.stringify(mcpbManifest(version, list), null, 2)}\n`) },
    { name: MCPB_ICON_FILE, data: readFileSync(join(appDir, MCPB_ICON_SOURCE)) },
    { name: `server/${LAUNCHER_FILE}`, data: readFileSync(join(launcherDir, LAUNCHER_FILE)) },
    { name: `server/${LAUNCHER_CORE_FILE}`, data: readFileSync(join(launcherDir, LAUNCHER_CORE_FILE)) },
    { name: `server/${LAUNCHER_LIST_FILE}`, data: Buffer.from(listText) },
  ]);
  mkdirSync(join(appDir, 'dist', 'mcpb'), { recursive: true });
  writeFileSync(join(appDir, 'dist', 'mcpb', MCPB_FILE), bundle);
}

// Run as a script (tsx scripts/build-launcher.ts); a test imports it and runs nothing.
if (/build-launcher\.ts$/.test(process.argv[1] ?? '')) {
  await buildLauncher(join(dirname(fileURLToPath(import.meta.url)), '..'));
}
