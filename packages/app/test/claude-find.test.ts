// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { agyEnv, agyFolders, detectInstalledAgents, findAgent, findAgy, type FindDeps } from '../src/main/claude-find';

function makeDeps(files: Record<string, string>, env: Record<string, string>, platform: NodeJS.Platform = 'win32'): FindDeps {
  return {
    platform,
    env,
    home: platform === 'win32' ? 'C:\\Users\\Pilot' : '/home/pilot',
    isProgram: (p) => p in files,
    read: (p) => files[p] ?? null,
  };
}

describe('findAgy and agyFolders', () => {
  it('finds %LOCALAPPDATA%\\agy\\bin\\agy.exe on Windows without a shell', () => {
    const exe = 'C:\\Users\\Pilot\\AppData\\Local\\agy\\bin\\agy.exe';
    const d = makeDeps({ [exe]: '' }, { LOCALAPPDATA: 'C:\\Users\\Pilot\\AppData\\Local', PATH: 'C:\\Windows\\System32' });
    expect(findAgy(d)).toEqual({ file: exe, args: [] });
  });

  it('finds %LOCALAPPDATA%\\Programs\\antigravity\\bin\\agy.exe and ignores WindowsApps', () => {
    const binExe = 'C:\\Users\\Pilot\\AppData\\Local\\Programs\\antigravity\\bin\\agy.exe';
    const storeExe = 'C:\\Users\\Pilot\\AppData\\Local\\Microsoft\\WindowsApps\\agy.exe';
    const d = makeDeps(
      { [storeExe]: '', [binExe]: '' },
      { LOCALAPPDATA: 'C:\\Users\\Pilot\\AppData\\Local', PATH: 'C:\\Users\\Pilot\\AppData\\Local\\Microsoft\\WindowsApps;.' },
    );
    expect(agyFolders(d).some((f) => /WindowsApps/i.test(f))).toBe(false);
    expect(findAgy(d)).toEqual({ file: binExe, args: [] });

    const onlyStore = makeDeps(
      { [storeExe]: '' },
      { LOCALAPPDATA: 'C:\\Users\\Pilot\\AppData\\Local', PATH: 'C:\\Users\\Pilot\\AppData\\Local\\Microsoft\\WindowsApps;.' },
    );
    expect(findAgy(onlyStore)).toBeNull();
  });

  it('finds ~/.local/bin/agy on Linux', () => {
    const bin = '/home/pilot/.local/bin/agy';
    const d = makeDeps({ [bin]: '' }, { PATH: '/usr/bin' }, 'linux');
    expect(findAgy(d)).toEqual({ file: bin, args: [] });
  });

  it('findAgent dispatches to claude or antigravity', () => {
    const claudeExe = '/home/pilot/.local/bin/claude';
    const agyExe = '/home/pilot/.local/bin/agy';
    const d = makeDeps({ [claudeExe]: '', [agyExe]: '' }, {}, 'linux');
    expect(findAgent('claude', d)).toEqual({ file: claudeExe, args: [] });
    expect(findAgent('antigravity', d)).toEqual({ file: agyExe, args: [] });
  });

  it('detectInstalledAgents reports both agents accurately', () => {
    expect(detectInstalledAgents(makeDeps({}, {}, 'linux'))).toEqual({ claude: false, antigravity: false });
    expect(detectInstalledAgents(makeDeps({ '/home/pilot/.local/bin/agy': '' }, {}, 'linux'))).toEqual({ claude: false, antigravity: true });
    expect(detectInstalledAgents(makeDeps({ '/home/pilot/.local/bin/claude': '' }, {}, 'linux'))).toEqual({ claude: true, antigravity: false });
    expect(
      detectInstalledAgents(makeDeps({ '/home/pilot/.local/bin/claude': '', '/home/pilot/.local/bin/agy': '' }, {}, 'linux')),
    ).toEqual({ claude: true, antigravity: true });
  });
});

describe('agyEnv', () => {
  it('strips parent-session, Electron, Node options, Drydock, and AppImage vars while preserving user auth', () => {
    const env = agyEnv(
      {
        HOME: '/home/pilot',
        GEMINI_API_KEY: 'gem-key',
        GOOGLE_API_KEY: 'goog-key',
        GOOGLE_APPLICATION_CREDENTIALS: '/secrets/sa.json',
        ANTIGRAVITY_LS_ADDRESS: '127.0.0.1:9999',
        ANTIGRAVITY_CSRF_TOKEN: 'secret-token',
        ANTIGRAVITY_AGENT_ID: 'agent-123',
        NODE_OPTIONS: '--no-experimental-fetch',
        ELECTRON_RUN_AS_NODE: '1',
        DRYDOCK_USER_DATA: '/tmp/dd',
        APPDIR: '/tmp/.mount_Drydock',
        APPIMAGE: '/home/pilot/Apps/Drydock.AppImage',
        PATH: '/tmp/.mount_Drydock/usr/bin:/usr/bin',
        LD_LIBRARY_PATH: '/tmp/.mount_Drydock/usr/lib',
        TERM: 'dumb',
      },
      'linux',
      { EXTRA_FLAG: '1' },
    );

    expect(env).toEqual({
      HOME: '/home/pilot',
      GEMINI_API_KEY: 'gem-key',
      GOOGLE_API_KEY: 'goog-key',
      GOOGLE_APPLICATION_CREDENTIALS: '/secrets/sa.json',
      PATH: '/usr/bin',
      EXTRA_FLAG: '1',
      TERM: 'xterm-256color',
      COLORTERM: 'truecolor',
      TERM_PROGRAM: 'Drydock',
    });
  });
});
