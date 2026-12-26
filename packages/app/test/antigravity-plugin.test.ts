// SPDX-License-Identifier: MIT
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import {
  antigravityPluginDir,
  antigravityPluginStatus,
  installAntigravityPlugin,
  removeAntigravityPlugin,
  type AntigravityPluginOpts,
} from '../src/main/antigravity-plugin';

describe('antigravity-plugin', () => {
  let root = '';
  let home = '';
  let launcherDir = '';
  let launcher = '';
  let logoSource = '';

  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'drydock-ag-plugin-'));
    home = join(root, 'home');
    launcherDir = join(root, 'launcher');
    mkdirSync(home, { recursive: true });
    mkdirSync(launcherDir, { recursive: true });
    launcher = join(launcherDir, 'drydock-mcp-app.cjs');
    writeFileSync(launcher, 'module.exports = "app";');
    writeFileSync(join(launcherDir, 'drydock-mcp-app-core.cjs'), 'module.exports = "core-v1";');
    writeFileSync(join(launcherDir, 'drydock-mcp-app.json'), JSON.stringify({ tools: ['get_part'] }));
    logoSource = join(root, 'drydock-icon.svg');
    writeFileSync(logoSource, '<svg xmlns="http://www.w3.org/2000/svg"></svg>');
  });

  afterEach(() => {
    rmSync(root, { recursive: true, force: true });
  });

  it('installs Windows packaged plugin with documented keys only, NODE_OPTIONS cleared, and never touches config.json', () => {
    const opts: AntigravityPluginOpts = {
      home,
      packaged: true,
      execPath: 'C:\\Program Files\\Drydock\\Drydock.exe',
      launcher,
      logoSource,
      platform: 'win32',
    };
    const dir = antigravityPluginDir(home);
    expect(antigravityPluginStatus(opts)).toEqual({ installed: false, upToDate: false, dir });

    const configPath = join(home, '.gemini', 'config', 'config.json');
    mkdirSync(join(home, '.gemini', 'config'), { recursive: true });
    writeFileSync(configPath, '{"keep":true}');

    const res = installAntigravityPlugin(opts);
    expect(res.dir).toBe(dir);

    const manifest = JSON.parse(readFileSync(join(dir, 'plugin.json'), 'utf8')) as Record<string, unknown>;
    expect(Object.keys(manifest).sort()).toEqual(['description', 'displayName', 'logo', 'name', 'suggestedPrompts']);
    expect(manifest.name).toBe('drydock');
    expect(manifest.logo).toBe('assets/logo.svg');

    const mcp = JSON.parse(readFileSync(join(dir, 'mcp_config.json'), 'utf8')) as {
      mcpServers: { drydock: { command: string; args: string[]; env: Record<string, string> } };
    };
    expect(mcp.mcpServers.drydock).toEqual({
      command: opts.execPath,
      args: [opts.launcher],
      env: { ELECTRON_RUN_AS_NODE: '1', NODE_OPTIONS: '' },
    });

    expect(existsSync(join(dir, 'assets', 'logo.svg'))).toBe(true);
    expect(readFileSync(configPath, 'utf8')).toBe('{"keep":true}');
    expect(antigravityPluginStatus(opts)).toEqual({ installed: true, upToDate: true, dir });
  });

  it('on Linux AppImage copies all 3 launcher files into server/, uses APPIMAGE path, and detects outdated sha256', () => {
    const appImage = '/home/pilot/Apps/Drydock.AppImage';
    const opts: AntigravityPluginOpts = {
      home,
      packaged: true,
      execPath: '/tmp/.mount_DrydocXYZ/drydock',
      launcher,
      logoSource,
      platform: 'linux',
      appImage,
    };
    const { dir } = installAntigravityPlugin(opts);

    for (const file of ['drydock-mcp-app.cjs', 'drydock-mcp-app-core.cjs', 'drydock-mcp-app.json']) {
      expect(existsSync(join(dir, 'server', file))).toBe(true);
    }

    const rawMcp = readFileSync(join(dir, 'mcp_config.json'), 'utf8');
    expect(rawMcp).not.toContain('/tmp/.mount_');
    const mcp = JSON.parse(rawMcp) as {
      mcpServers: { drydock: { command: string; args: string[]; env: Record<string, string> } };
    };
    expect(mcp.mcpServers.drydock).toEqual({
      command: appImage,
      args: [join(dir, 'server', 'drydock-mcp-app.cjs')],
      env: { ELECTRON_RUN_AS_NODE: '1', NODE_OPTIONS: '' },
    });

    expect(antigravityPluginStatus(opts)).toEqual({ installed: true, upToDate: true, dir });

    // Upgrade bundled core file: status must report installed: true, upToDate: false.
    writeFileSync(join(launcherDir, 'drydock-mcp-app-core.cjs'), 'module.exports = "core-v2";');
    expect(antigravityPluginStatus(opts)).toEqual({ installed: true, upToDate: false, dir });

    // Re-installing updates it back to upToDate: true.
    installAntigravityPlugin(opts);
    expect(antigravityPluginStatus(opts)).toEqual({ installed: true, upToDate: true, dir });
  });

  it('removes plugin only when plugin.json exists and has name === "drydock"', () => {
    const dir = antigravityPluginDir(home);
    expect(removeAntigravityPlugin({ home })).toBe(false);

    // Unrelated directory with different name: refuse to delete.
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, 'plugin.json'), JSON.stringify({ name: 'other-plugin' }));
    expect(removeAntigravityPlugin({ home })).toBe(false);
    expect(existsSync(dir)).toBe(true);

    // Missing plugin.json: refuse to delete.
    rmSync(join(dir, 'plugin.json'));
    expect(removeAntigravityPlugin({ home })).toBe(false);
    expect(existsSync(dir)).toBe(true);

    // Valid drydock plugin: removes cleanly.
    writeFileSync(join(dir, 'plugin.json'), JSON.stringify({ name: 'drydock' }));
    expect(removeAntigravityPlugin({ home })).toBe(true);
    expect(existsSync(dir)).toBe(false);
  });
});
