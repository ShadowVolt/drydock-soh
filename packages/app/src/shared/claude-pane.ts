// SPDX-License-Identifier: MIT
// What the Claude pane's page (claude.html, src/claude/claude.ts) and main (main/claude-pane.ts) say to each other. The
// page draws a terminal and nothing else: it never starts anything, and what it asks to open is only text it saw, which
// main reads anew and judges. Main answers these channels only from a pane's main frame, for that pane's window.

/** Supported CLI assistants in the unified bottom pane. */
export type AiProvider = 'claude' | 'antigravity';

/** Which assistant CLIs were detected on this computer. */
export interface InstalledAgents {
  readonly claude: boolean;
  readonly antigravity: boolean;
}

/** What the pane shows. */
export type ClaudePaneState =
  /** The first time: what the pane is, and that opening it lets Claude Code connect. Nothing runs yet. */
  | { is: 'intro' }
  | { is: 'starting' }
  | { is: 'running' }
  /** No `claude` was found on this PC. */
  | { is: 'missing' }
  | { is: 'ended'; code: number | null }
  | { is: 'failed'; why: string };

/** What a link in the terminal would open, as main judged it: shown to the user before the click counts. */
export interface PaneTarget {
  /** 'folder' opens in the system's file window. 'show' is anything else on the disk: shown in its folder, never opened. */
  what: 'design' | 'picture' | 'text' | 'folder' | 'show' | 'web';
  /** The whole address or path, with nothing hidden or shortened. */
  target: string;
}

/** What the page draws by, beside its own colors. */
export interface PaneLook {
  /** A screen reader (or another reader of the screen) runs: the terminal keeps its lines as text for it too. */
  screenReader: boolean;
  /** Windows' build number (its console wraps lines in its own way), or null elsewhere. */
  windowsBuild: number | null;
  /** Active assistant provider in this pane. */
  provider?: AiProvider;
  /** Installed assistant CLIs detected on disk. */
  installed?: InstalledAgents;
}

/** The pane page's only way to main (window.drydockClaude). */
export interface ClaudePaneBridge {
  /** The state now and each one after. */
  onState(fn: (s: ClaudePaneState) => void): () => void;
  /** What the terminal prints. */
  onOutput(fn: (data: string) => void): () => void;
  /** To a page loaded anew: the end of what was printed. What the terminal answers to it goes nowhere. */
  onReplay(fn: (data: string) => void): () => void;
  onLook(fn: (l: PaneLook) => void): () => void;
  /** That many characters of onOutput are on the screen: main holds the process back while too many are not. */
  drawn(chars: number): void;
  /** The terminal's bell rang. */
  bell(): void;
  /** Gives the keys back to the ship; the pane stays. */
  toShip(): void;
  /** The intro was read, or Claude is to be started again. */
  start(): void;
  /** Keys and pastes, as the terminal gives them. */
  input(data: string): void;
  size(cols: number, rows: number): void;
  /** The pane's height in CSS pixels, from a drag on its upper edge; main keeps it within its limits. `done` as the drag ends. */
  height(px: number, done: boolean): void;
  /** Reads text under the pointer: what it would open, or null when it is no link. */
  target(text: string): Promise<PaneTarget | null>;
  /** Opens what target() gave for `text`; main judges it again. */
  open(text: string): void;
  /** The page where Claude Code is installed from, in the browser. */
  install(): void;
  /** Hides the pane. Claude goes on in it. */
  hide(): void;
  /** Ends Claude in this pane. */
  end(): void;
  /** Switches the active assistant provider in this pane. */
  setProvider?(provider: AiProvider): void;
}

export const CLAUDE_CHANNELS = Object.freeze({
  start: 'drydock-claude:start',
  input: 'drydock-claude:input',
  size: 'drydock-claude:size',
  height: 'drydock-claude:height',
  target: 'drydock-claude:target',
  open: 'drydock-claude:open',
  install: 'drydock-claude:install',
  hide: 'drydock-claude:hide',
  end: 'drydock-claude:end',
  provider: 'drydock-claude:provider',
  drawn: 'drydock-claude:drawn',
  bell: 'drydock-claude:bell',
  toShip: 'drydock-claude:to-ship',
  // main to the page
  state: 'drydock-claude:state',
  output: 'drydock-claude:output',
  replay: 'drydock-claude:replay',
  look: 'drydock-claude:look',
} as const);

/** The pane's height, in DIP, that settings.json takes, and what a window always leaves its design. */
export const PANE_HEIGHTS = Object.freeze({ least: 120, most: 1200, start: 260, designKeeps: 200 } as const);
