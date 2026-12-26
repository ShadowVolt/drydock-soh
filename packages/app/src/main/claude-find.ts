// SPDX-License-Identifier: MIT
// Finds the user's own Claude Code and says how to start it, always by an absolute path and never through a shell: a
// command prompt would read the text of the --mcp-config again by its own rules. An app started from the desktop may
// have an older PATH than a terminal (Claude Code installed since), so the installers' own folders are looked at too
// (https://code.claude.com/docs/en/setup).
import { readFileSync, statSync } from 'node:fs';
import { posix, win32 } from 'node:path';
import type { AiProvider, InstalledAgents } from '../shared/claude-pane';

export interface ClaudeStart {
  file: string;
  /** What goes before Claude's own arguments: the script, for an older npm installation that Node runs. */
  args: string[];
}

export interface FindDeps {
  platform: NodeJS.Platform;
  env: Readonly<Record<string, string | undefined>>;
  home: string;
  /** Whether `path` is a file, and on Linux one that may be run. */
  isProgram(path: string): boolean;
  /** A small text file, or null. */
  read(path: string): string | null;
}

/** A variable by name; on Windows, whatever its case. */
export function envOf(env: Readonly<Record<string, string | undefined>>, name: string, platform: NodeJS.Platform): string | undefined {
  if (platform !== 'win32') return env[name];
  const k = Object.keys(env).find((x) => x.toUpperCase() === name);
  return k === undefined ? undefined : env[k];
}

/** The folders looked in, in order: PATH's, then the installers' own. A folder that isn't absolute is left out: it would mean the ship's folder. */
export function claudeFolders(d: Pick<FindDeps, 'platform' | 'env' | 'home'>): string[] {
  const windows = d.platform === 'win32';
  const p = windows ? win32 : posix;
  const v = (name: string): string | undefined => envOf(d.env, name, d.platform);
  const path = (v('PATH') ?? '').split(windows ? ';' : ':').map((x) => x.replace(/^"(.*)"$/, '$1'));
  const own = windows
    ? [
        p.join(d.home, '.local', 'bin'),
        p.join(v('APPDATA') ?? p.join(d.home, 'AppData', 'Roaming'), 'npm'),
        p.join(v('LOCALAPPDATA') ?? p.join(d.home, 'AppData', 'Local'), 'Microsoft', 'WinGet', 'Links'),
      ]
    : [p.join(d.home, '.local', 'bin'), p.join(d.home, '.claude', 'local'), '/usr/local/bin', '/usr/bin', p.join(d.home, '.npm-global', 'bin')];
  // Windows' folder of app aliases: a "claude" there is the desktop app, not Claude Code.
  const seen = [...path, ...own].filter((x) => (windows ? /^(?:[a-z]:[\\/]|\\\\)/i.test(x) && !/[\\/]Microsoft[\\/]WindowsApps[\\/]?$/i.test(x) : x.startsWith('/')));
  return [...new Set(seen)];
}

/** How to start Claude Code on this PC, or null when it isn't there. */
export function findClaude(d: FindDeps): ClaudeStart | null {
  const folders = claudeFolders(d);
  if (d.platform !== 'win32') {
    for (const f of folders) if (d.isProgram(posix.join(f, 'claude'))) return { file: posix.join(f, 'claude'), args: [] };
    return null;
  }
  for (const f of folders) {
    const exe = win32.join(f, 'claude.exe');
    if (d.isProgram(exe)) return { file: exe, args: [] };
    // npm puts a claude.cmd there, which only a command prompt runs; what it starts is in the package beside it.
    if (!d.isProgram(win32.join(f, 'claude.cmd'))) continue;
    const dir = win32.join(f, 'node_modules', '@anthropic-ai', 'claude-code');
    const bin = binOf(d.read(win32.join(dir, 'package.json')));
    if (bin === null) continue;
    const file = win32.resolve(dir, bin);
    if (!file.toLowerCase().startsWith(`${dir.toLowerCase()}\\`) || !d.isProgram(file)) continue;
    if (/\.exe$/i.test(file)) return { file, args: [] };
    if (!/\.[cm]?js$/i.test(file)) continue;
    const node = folders.map((x) => win32.join(x, 'node.exe')).find((x) => d.isProgram(x));
    if (node !== undefined) return { file: node, args: [file] };
  }
  return null;
}

function binOf(json: string | null): string | null {
  if (json === null) return null;
  try {
    const bin = (JSON.parse(json) as { bin?: unknown }).bin;
    const one = typeof bin === 'object' && bin !== null ? (bin as Record<string, unknown>).claude : bin;
    return typeof one === 'string' ? one : null;
  } catch {
    return null;
  }
}

/** findClaude's looks at the real disk. */
export const ON_DISK: Pick<FindDeps, 'isProgram' | 'read'> = {
  isProgram: (path) => {
    try {
      const s = statSync(path);
      return s.isFile() && (process.platform === 'win32' || (s.mode & 0o111) !== 0);
    } catch {
      return false;
    }
  },
  read: (path) => {
    try {
      return readFileSync(path, 'utf8');
    } catch {
      return null;
    }
  },
};

/**
 * What Claude gets as its environment: the user's own as Drydock has it, less what would mislead it. Drydock started by
 * Claude Code (start_drydock) has that session's marks, with which a new one takes itself for its child; the terminal's
 * name is ours; and an AppImage puts its own folders before the system's libraries and programs.
 */
export function claudeEnv(env: Readonly<Record<string, string | undefined>>, platform: NodeJS.Platform, more: Readonly<Record<string, string>> | null): Record<string, string> {
  const out: Record<string, string> = {};
  const gone = /^(?:ELECTRON_\w+|CLAUDECODE|CLAUDE_CODE_(?:ENTRYPOINT|SSE_PORT|SESSION_ID|CHILD_SESSION|BRIDGE_SESSION_ID)|DRYDOCK_\w+|TERM|TERM_PROGRAM|TERM_PROGRAM_VERSION|TERM_SESSION_ID|COLORTERM|WT_SESSION|WT_PROFILE_ID|VSCODE_\w+|COLUMNS|LINES|APPDIR|APPIMAGE|ARGV0|OWD)$/i;
  const mount = platform === 'linux' ? env.APPDIR : undefined;
  for (const [k, v] of Object.entries(env)) {
    if (v === undefined || gone.test(k)) continue;
    if (mount && v.includes(mount)) {
      const rest = v.split(':').filter((x) => x !== '' && !x.startsWith(mount));
      if (rest.length > 0) out[k] = rest.join(':');
      continue;
    }
    out[k] = v;
  }
  return { ...out, ...more, TERM: 'xterm-256color', COLORTERM: 'truecolor', TERM_PROGRAM: 'Drydock' };
}

/** The folders looked in for Antigravity CLI (`agy`), in order: PATH's, then the installers' own. */
export function agyFolders(d: Pick<FindDeps, 'platform' | 'env' | 'home'>): string[] {
  const windows = d.platform === 'win32';
  const p = windows ? win32 : posix;
  const v = (name: string): string | undefined => envOf(d.env, name, d.platform);
  const path = (v('PATH') ?? '').split(windows ? ';' : ':').map((x) => x.replace(/^"(.*)"$/, '$1'));
  const localAppData = v('LOCALAPPDATA') ?? p.join(d.home, 'AppData', 'Local');
  const own = windows
    ? [
        p.join(localAppData, 'agy', 'bin'),
        p.join(localAppData, 'Programs', 'antigravity', 'bin'),
        p.join(localAppData, 'Programs', 'antigravity'),
        p.join(d.home, '.local', 'bin'),
        p.join(localAppData, 'Microsoft', 'WinGet', 'Links'),
      ]
    : [p.join(d.home, '.local', 'bin'), '/usr/local/bin', '/usr/bin', p.join(d.home, '.npm-global', 'bin')];
  const seen = [...path, ...own].filter((x) => (windows ? /^(?:[a-z]:[\\/]|\\\\)/i.test(x) && !/[\\/]Microsoft[\\/]WindowsApps[\\/]?$/i.test(x) : x.startsWith('/')));
  return [...new Set(seen)];
}

/** How to start Google Antigravity CLI (`agy`) on this PC, or null when it isn't there. Never goes through a shell. */
export function findAgy(d: FindDeps): ClaudeStart | null {
  const folders = agyFolders(d);
  if (d.platform !== 'win32') {
    for (const f of folders) if (d.isProgram(posix.join(f, 'agy'))) return { file: posix.join(f, 'agy'), args: [] };
    return null;
  }
  for (const f of folders) {
    const exe = win32.join(f, 'agy.exe');
    if (d.isProgram(exe)) return { file: exe, args: [] };
  }
  return null;
}

/** How to start the chosen AI assistant CLI, or null when it isn't installed. */
export function findAgent(provider: AiProvider, d: FindDeps): ClaudeStart | null {
  return provider === 'antigravity' ? findAgy(d) : findClaude(d);
}

/** Which supported AI assistant CLIs are installed on this PC. */
export function detectInstalledAgents(d: FindDeps): InstalledAgents {
  return { claude: findClaude(d) !== null, antigravity: findAgy(d) !== null };
}

/**
 * What Antigravity CLI gets as its environment: strips Electron, AppImage, Drydock, terminal, and parent-session
 * nesting/RPC variables (including NODE_OPTIONS) while preserving user auth variables such as GEMINI_API_KEY,
 * GOOGLE_API_KEY, and GOOGLE_APPLICATION_CREDENTIALS.
 */
export function agyEnv(env: Readonly<Record<string, string | undefined>>, platform: NodeJS.Platform, more: Readonly<Record<string, string>> | null): Record<string, string> {
  const out: Record<string, string> = {};
  const gone = /^(?:ELECTRON_\w+|NODE_OPTIONS|ANTIGRAVITY_LS_ADDRESS|ANTIGRAVITY_CSRF_TOKEN|ANTIGRAVITY_AGENT_\w+|CLAUDECODE|CLAUDE_CODE_(?:ENTRYPOINT|SSE_PORT|SESSION_ID|CHILD_SESSION|BRIDGE_SESSION_ID)|DRYDOCK_\w+|TERM|TERM_PROGRAM|TERM_PROGRAM_VERSION|TERM_SESSION_ID|COLORTERM|WT_SESSION|WT_PROFILE_ID|VSCODE_\w+|COLUMNS|LINES|APPDIR|APPIMAGE|ARGV0|OWD)$/i;
  const mount = platform === 'linux' ? env.APPDIR : undefined;
  for (const [k, v] of Object.entries(env)) {
    if (v === undefined || gone.test(k)) continue;
    if (mount && v.includes(mount)) {
      const rest = v.split(':').filter((x) => x !== '' && !x.startsWith(mount));
      if (rest.length > 0) out[k] = rest.join(':');
      continue;
    }
    out[k] = v;
  }
  return { ...out, ...more, TERM: 'xterm-256color', COLORTERM: 'truecolor', TERM_PROGRAM: 'Drydock' };
}
