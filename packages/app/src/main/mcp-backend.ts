// SPDX-License-Identifier: MIT
// The app as a tool host for the MCP server (@drydock-soh/mcp's createToolServer): the same tools as the standalone
// server, run on the document of the active tab of the window the user used last. While that window has no tab, only
// new_design and open_design work, and they start a tab there; nothing reaches an older window. Most calls go to the
// tab's document worker; the three file tools go to its page, so the user's own questions (save first? changed on
// disk?) show there.
// The tab is read once as a call starts: the call, and all it waits on, stays on that tab if the user switches.
// request_file_access asks with the app's own dialog. add_reference_from_url runs in main too: main downloads after the
// user's approval in the tab, and its page adds the pictures. No Electron here: main.ts passes the tabs in.
import { basename, isAbsolute, resolve } from 'node:path';
import { GUIDE_WORDS, requestFileWith, TOOL_WORDS, type FileRequests, type FileRequestWords, type ToolHost } from '@drydock-soh/mcp';
import { COPY_NEEDS_PATH, helpTool, listedTool, NO_ACCEPT, ToolRefused, toolName, tools, urlArgs, viewTools, type JsonSchema, type Session, type ToolDef, type ToolResult } from '@drydock-soh/tools';
import { APP_FILE_TOOLS } from '../shared/doc-protocol';
import { INTERNAL_CATALOG_KEY, listModFeaturesTool, MOD_MCP_TOOLS } from '../shared/mods/mcp-mod-tools';
import type { ModFeatureCatalog } from '../shared/mods/protocol';
import { EMPTY_MOD_FEATURE_CATALOG } from '../renderer/mods/feature-registry';
import type { ClaudeFileCommand } from '../shared/ipc';
import type { LibraryListView } from '../shared/library';
import { TEXT } from '../shared/text';
import type { TabId, WinId } from './tabs';
import type { WindowFiles } from './window-files';

/** What the app's server tells Claude Code about itself when it connects. */
export const APP_INSTRUCTIONS =
  'Drydock designs spaceships for Shores of Hazeron. This server works on the design in the active tab of the Drydock window the user used last, ' +
  "and every answer starts with that design's name. open_design and new_design may open a new tab or switch to the tab that has the file, and the calls after them work there. " +
  'While that window has no tab, only new_design and open_design work for designs (read-only reference tools — get_guide, tool_help, list_part_types, describe_part_type, and catalog list_modules — still work): new_design starts a design in a new tab there, and open_design opens the file in a new tab there or switches to the tab that has it. ' +
  `${GUIDE_WORDS} ${TOOL_WORDS} What the user has picked in their window: get_selection; to show them a part: render_view with highlight.`;

/** request_file_access's words in the app. */
export const APP_FILE_WORDS: Readonly<FileRequestWords> = {
  ...TEXT.claude.fileWords,
  // askFileAccess shows the first line as the question and the rest under it.
  prompt: (file, reason, companion) =>
    [TEXT.claude.wantsFile(basename(file)), file, TEXT.claude.fileReason(reason), TEXT.claude.fileAllows(companion === null ? null : basename(companion))].join('\n\n'),
};

const IN_WINDOW =
  'Drydock asks the user its own questions there (save first? the file changed outside Drydock?), and the answer says what they chose. ' +
  'discard_changes, put_notes_back and replace_changed do nothing in the app: the user decides.';

/** The app's descriptions of the file tools; their names and schemas are the tools package's. */
export const APP_DESCRIPTIONS: Readonly<Record<string, string>> = {
  new_design:
    'Starts a new, empty spacecraft design, named `name` ("Untitled" when left out), in a new tab of the Drydock window the user used last, ' +
    "which becomes the window's active tab. It has no file until save_design is given a path. " +
    IN_WINDOW,
  open_design:
    'Opens a .SoH spacecraft design, with a fresh undo history, in a new tab of the Drydock window the user used last, and answers with its summary. ' +
    'The new tab becomes the active tab, and a file already open in a tab (in any window) is switched to there instead. ' +
    "The file must be inside the window's project folder or one the user allowed (request_file_access asks them). " +
    "In a ship the user didn't build, parts that look odd or unused are often meant: read its description, and ask before you repair or delete them. " +
    IN_WINDOW,
  save_design:
    'Saves the design in the active tab of the Drydock window the user used last. Given a path (inside the project folder, or a file the user allowed) it saves there, and that file becomes the design\'s file, or not with copy: true; ' +
    "without one it saves over the design's file, or shows the user the Save As dialog when it has none. The user is asked before it replaces a file this design wasn't opened from or saved to, or one changed since. Names, rooms, textures and the rest that the game has no place for go inside the same file. " +
    'Should Drydock fail to get those ready, nothing is written and the answer says so; without_notes: true then saves the ship without them, once the user agreed. ' +
    IN_WINDOW,
  finalize_design:
    "Opens Finalize in Drydock's Launch tab on the design in the active tab and runs it, which writes the final copy as Name.final.SoH beside the design's file; the design itself stays as it is. " +
    'It commits the paint, fits the volumes to the measured hull volume and runs every check on the copy. ' +
    'Refused, writing nothing, when the design is a final copy already or a check refuses Finalize (the answer lists them, and Finalize stays open for the user). ' +
    'Drydock asks the user its own questions in the tab (save first? replace a final copy changed elsewhere?); replace does nothing in the app.',
  save_to_library:
    "Opens Finalize in Drydock's Launch tab at its library step, with a thumbnail of the user's view, and runs Finalize first when the design changed since its final copy was made. " +
    "Nothing is sent until the user presses Save to library there and confirms in the game. Answers with what the game said, or that the user closed the box.",
  list_library:
    "The user's game library, one design a line. It sends nothing when the Library panel holds a list already. With none it sends one library request, as the panel's Refresh does, never twice in one call and never with refresh. " +
    'The panel shows the list it brings.',
  open_from_library:
    "Opens the Library panel and asks the user to press Open from library. The user names the file and picks the design in the game's own window. Nothing is sent until they press. Answers with what the game said.",
  media_save:
    "Opens the Library panel and asks the user to press Save to media. The user picks the blueprint and the media in the game's own window, in a design studio. Nothing is sent until they press. Answers with what the game said.",
};

/** The four game library tools' inputs: the app's own, never the standalone server's. */
const LIBRARY_TOOL_SCHEMAS: Readonly<Record<string, { type: 'object' } & JsonSchema>> = {
  save_to_library: {
    type: 'object',
    properties: { mode: { type: 'string', enum: ['anywhere', 'designer'], description: 'Where the game finalizes: anywhere (the default), or in the designer.' } },
    additionalProperties: false,
  } as { type: 'object' } & JsonSchema,
  list_library: { type: 'object', properties: {}, additionalProperties: false } as { type: 'object' } & JsonSchema,
  open_from_library: { type: 'object', properties: {}, additionalProperties: false } as { type: 'object' } & JsonSchema,
  media_save: { type: 'object', properties: {}, additionalProperties: false } as { type: 'object' } & JsonSchema,
};

/** What new_design and open_design ask of a window with no tab. */
export type StartCommand = { kind: 'new'; name?: string } | { kind: 'open'; path: string };

/** A call of Claude's that ended, for the usage log: its name and figures, never its arguments or its answer. */
export interface EndedCall {
  /** The tab it worked on; null in a window with none. */
  tab: TabId | null;
  tool: string;
  ok: boolean;
  ms: number;
  /** The length of the answer, pictures included. */
  bytes: number;
  /** Whether it changed parts. */
  edited: boolean;
  /** The check problems it brought and cleared, or null when it said nothing of them. */
  brought: number | null;
  cleared: number | null;
}

export interface AppToolHostOptions {
  /** Told after each call. What it throws is the caller's to catch: a call never fails for it. */
  ended?(c: EndedCall): void;
  /** The window used last and its active tab (null when it has none: TabModel.claudeTarget), or null with no window open. */
  target(): { win: WinId; tab: TabId | null } | null;
  /** The tab's design name, as its title shows it. */
  nameOf(id: TabId): string;
  /** Runs a tool in the tab's document worker. */
  tool(id: TabId, name: string, args: Record<string, unknown>): Promise<ToolResult>;
  /**
   * Runs a file command for tab `id` (open and new may land in another tab: claude-open.ts): whether it did it, what to
   * tell Claude, and `tab`, the tab the answer is about when it isn't `id`.
   */
  page(id: TabId, cmd: ClaudeFileCommand): Promise<{ ok: boolean; text: string; tab?: TabId }>;
  files(id: TabId): WindowFiles;
  /** Window `win`'s project rule, for open_design's path while it has no tab: its project and nothing allowed beyond it. */
  emptyFiles(win: WinId): WindowFiles;
  /**
   * new_design or open_design (the path already checked by emptyFiles) in window `win` with no tab (claude-open.ts
   * claudeNewIn, claudeOpenIn): whether it did it, what to tell Claude, and `tab`, the tab the answer is about.
   */
  startIn(win: WinId, cmd: StartCommand): Promise<{ ok: boolean; text: string; tab?: TabId }>;
  /** The app's dialog on the window. Electron answers Esc and the title-bar close with the cancel button (Keep it closed), so main gives 'decline' for those too. */
  ask(id: TabId, message: string): Promise<'accept' | 'decline' | 'cancel'>;
  /** One for the app's whole run. */
  requests: FileRequests;
  /**
   * add_reference_from_url for the window: main downloads after the user's approval in the window, the page adds the
   * pictures; one line a link. Left out, the tool is refused.
   */
  pictures?(id: TabId, urls: string[], view: string): Promise<string[]>;
  /** Optional callback returning the live ModFeatureCatalog (enabled mods, packs, displays, model rigs, objects, behaviors). */
  modCatalog?(): Promise<ModFeatureCatalog>;
  /**
   * The game library tools (Systems S1 Task 8). Left out, the four tools say the library runs on Windows only.
   * `unavailable` is why no library action can start now (not Windows, no hook folder), or null; `lastList` the list the
   * panel holds; `list` sends one `library` request for the tab, as the panel's Refresh does (never with refresh), and
   * `listed` tells the tab's page the list it got, for the panel.
   */
  library?: {
    unavailable(): string | null;
    lastList(): LibraryListView | null;
    list(id: TabId): Promise<LibraryListView>;
    listed?(id: TabId, view: LibraryListView): void;
  };
}

/** The tool main runs itself, not the document worker: the download and the user's approval are main's. */
const PICTURE_TOOL = 'add_reference_from_url';

/** It tells of the file tools as the list does: here the user is asked what the stand-alone server's Claude is asked. */
const HELP_TOOL = helpTool(() => [...tools, ...viewTools, ...MOD_MCP_TOOLS].map((t) => ({ ...t, description: APP_DESCRIPTIONS[t.name] ?? t.description })));

/** Mod authoring tools whose handlers accept `__modCatalog` injected by main. */
const MOD_TOOLS_SET: ReadonlySet<string> = new Set(MOD_MCP_TOOLS.map((t) => t.name));

/** Read-only reference/catalog tools that can run when the active window has no design tab open. */
const NO_TAB_TOOLS: ReadonlySet<string> = new Set(['get_guide', 'list_part_types', 'describe_part_type']);
const NO_TAB_TOOL_MAP: ReadonlyMap<string, ToolDef> = new Map(
  tools.filter((t) => NO_TAB_TOOLS.has(t.name) || t.name === 'list_modules').map((t) => [t.name, t]),
);

/** Minimal read-only session stub for reference/catalog tools when no tab is open. */
const EMPTY_TAB_SESSION = {
  doc: null,
  view: null,
  requireDoc(tool: string): never {
    throw new ToolRefused(`${tool}: no design is open; open one with open_design or start one with new_design`);
  },
} as unknown as Session;

function isNoTabTool(name: string, args: Record<string, unknown>): boolean {
  return NO_TAB_TOOLS.has(name) || (name === 'list_modules' && args.part === undefined);
}

async function runNoTabTool(name: string, args: Record<string, unknown>): Promise<ToolResult> {
  const tool = NO_TAB_TOOL_MAP.get(name);
  if (!tool) throw new ToolRefused(`There is no tool "${name}".`);
  return await tool.handler(EMPTY_TAB_SESSION, args);
}

const FILE_TOOLS: ReadonlySet<string> = new Set(APP_FILE_TOOLS);
/** The tools whose command goes to the tab's page and waits there for the user. */
const PAGE_TOOLS: ReadonlySet<string> = new Set(['finalize_design', 'save_to_library', 'open_from_library', 'media_save']);

/** The most designs list_library names. */
const LIST_LIMIT = 50;

/** list_library's answer: one line a design, at most LIST_LIMIT, then how many more, and the view's own sentence. */
export function libraryListText(v: LibraryListView): string {
  const lines = v.designs.slice(0, LIST_LIMIT).map((d) => TEXT.library.listLineClaude(d.id, d.name, d.state, d.architect));
  if (v.designs.length > LIST_LIMIT) lines.push(TEXT.library.listMore(v.designs.length - LIST_LIMIT));
  if (v.text) lines.push(v.text);
  if (v.designs.length === 0 && !v.text) lines.push(TEXT.library.listNone);
  if (v.designs.length === 0 && v.text) lines.push(TEXT.library.askAgainLater);
  return lines.join('\n');
}
/** The file tools whose answer may be about another tab than the one called. */
const OPENING: ReadonlySet<string> = new Set(['new_design', 'open_design']);

export function appToolHost(o: AppToolHostOptions): ToolHost {
  const listed = [
    ...[...tools, ...viewTools, ...MOD_MCP_TOOLS].map((t) => listedTool(t, APP_DESCRIPTIONS[t.name])),
    ...Object.entries(LIBRARY_TOOL_SCHEMAS).map(([name, inputSchema]) => ({ name, description: APP_DESCRIPTIONS[name]!, inputSchema })),
  ];
  const known = new Set(listed.map((t) => t.name));

  const targetOrRefuse = (): { win: WinId; tab: TabId | null } => {
    const t = o.target();
    if (t === null) throw new ToolRefused(TEXT.claude.noWindow);
    return t;
  };

  /** The tab the call works on; refused while the window used last has none. */
  const tabOrRefuse = (): TabId => {
    const { tab } = targetOrRefuse();
    if (tab === null) throw new ToolRefused(TEXT.claude.noDesign);
    return tab;
  };

  /** The path argument in full, a relative one from the project folder whatever design is open, checked by the rule and then allowed (granted) by it. */
  const checkedPath = (rule: () => WindowFiles, tool: string, p: unknown): string => {
    if (typeof p !== 'string' || p.trim() === '') throw new ToolRefused(`${tool} needs a file path (a non-empty string).`);
    const wf = rule();
    // With no project folder the rule itself refuses a relative path, naming no folder.
    if (wf.base === null) wf.files.check(p);
    const abs = resolve(wf.base ?? '.', p);
    wf.files.check(abs);
    wf.allow(abs);
    return abs;
  };

  /** new_design's and open_design's page call from tab `id`: the answer, and the tab it is about. */
  const opening = async (id: TabId, name: string, args: Record<string, unknown>): Promise<{ ok: boolean; text: string; about: TabId }> => {
    const r = await o.page(id, await startCommand(name, args, () => o.files(id)));
    return { ok: r.ok, text: r.text, about: r.tab ?? id };
  };

  /** new_design's or open_design's command, its name or path checked (the path by `rule`). */
  const startCommand = async (name: string, args: Record<string, unknown>, rule: () => WindowFiles): Promise<StartCommand> => {
    if (name === 'new_design') {
      const n = args.name;
      if (n !== undefined && typeof n !== 'string') throw new ToolRefused('new_design: name is a string.');
      return n === undefined ? { kind: 'new' } : { kind: 'new', name: n };
    }
    return { kind: 'open', path: checkedPath(rule, 'open_design', args.path) };
  };

  /** The answer about tab `about`, named after the design it holds now; an open that opened adds that tab's summary. */
  const openingAnswer = async (name: string, p: { ok: boolean; text: string; about: TabId }): Promise<ToolResult> => {
    if (name !== 'open_design' || !p.ok) return { text: `Design: ${o.nameOf(p.about)}\n${p.text}` };
    const summary = await o.tool(p.about, 'get_design_summary', {});
    return { ...summary, text: `Design: ${o.nameOf(p.about)}\n${p.text}\n\n${summary.text}` };
  };

  /** finalize_design and the library tools: the page runs them, the user's own windows and questions. */
  const pageTool = async (id: TabId, name: string, args: Record<string, unknown>): Promise<ToolResult> => {
    if (name === 'finalize_design') {
      if (args.accept !== undefined) throw new ToolRefused(NO_ACCEPT);
      return { text: (await o.page(id, { kind: 'finalize' })).text };
    }
    const why = o.library ? o.library.unavailable() : TEXT.library.linux;
    if (why !== null) return { text: why };
    if (name === 'save_to_library') {
      const mode = args.mode;
      if (mode !== undefined && mode !== 'anywhere' && mode !== 'designer') throw new ToolRefused('save_to_library: mode is "anywhere" or "designer".');
      return { text: (await o.page(id, mode === undefined ? { kind: 'library-save' } : { kind: 'library-save', mode })).text };
    }
    return { text: (await o.page(id, name === 'open_from_library' ? { kind: 'library-open' } : { kind: 'library-media' })).text };
  };

  /** list_library: the list the panel holds, else one library request, as the panel's Refresh sends it. */
  const listTool = async (id: TabId): Promise<ToolResult> => {
    const why = o.library ? o.library.unavailable() : TEXT.library.linux;
    if (why !== null || !o.library) return { text: why ?? TEXT.library.linux };
    const held = o.library.lastList();
    if (held) return { text: libraryListText(held) };
    const view = await o.library.list(id);
    o.library.listed?.(id, view);
    return { text: libraryListText(view) };
  };

  const saveTool = async (id: TabId, args: Record<string, unknown>): Promise<ToolResult> => {
    const withoutNotes = args.without_notes === true;
    const copy = args.copy === true;
    if (copy && args.path === undefined) throw new ToolRefused(COPY_NEEDS_PATH);
    const cmd: ClaudeFileCommand = args.path === undefined ? { kind: 'save', withoutNotes } : { kind: 'save', path: checkedPath(() => o.files(id), 'save_design', args.path), withoutNotes, ...(copy ? { copy } : {}) };
    return { text: (await o.page(id, cmd)).text };
  };

  const pictureTool = async (id: TabId, args: Record<string, unknown>): Promise<ToolResult> => {
    const { urls, view } = urlArgs(args);
    if (!o.pictures) throw new ToolRefused(`${PICTURE_TOOL}: this tab can't download pictures.`);
    return { text: (await o.pictures(id, urls, view)).join('\n') };
  };

  // One call at a time per tab, as ToolHost requires. The worker's tools and the page's file commands are two paths,
  // so without this a save sent with an edit could write the design before the edit lands, and both answers would be wrong.
  const inTurn = turns<TabId>();
  // A window with no tab takes its calls one at a time too, in a queue of its own: a window's number may be a tab's.
  const inWindowTurn = turns<WinId>();

  /**
   * A call while window `win` has no tab: new_design and open_design start a tab there (open_design's path checked by
   * the window's project rule), and their answer and summary are about that tab, in its turn; everything else is refused.
   */
  const emptyCall = async (win: WinId, name: string, args: Record<string, unknown>): Promise<ToolResult> => {
    const r = await inWindowTurn(win, async () => {
      if (!known.has(name)) throw new ToolRefused(`There is no tool "${name}".`);
      if (!OPENING.has(name)) throw new ToolRefused(TEXT.claude.noDesign);
      return o.startIn(win, await startCommand(name, args, () => o.emptyFiles(win)));
    });
    // Nothing opened: no design to name.
    if (r.tab === undefined) return { text: r.text };
    const about = r.tab;
    return await inTurn(about, () => openingAnswer(name, { ok: r.ok, text: r.text, about }));
  };

  const host: ToolHost = {
    listed,
    async call(asked, args) {
      const name = toolName(asked);
      // Read once: the call stays on this tab (or empty window) whatever the user switches to while it runs.
      const t = targetOrRefuse();
      // About the tools, not a design: it needs no tab and waits behind no call.
      if (name === HELP_TOOL.name) return HELP_TOOL.handler(null as never, args);
      // Mod feature catalog is global to the app (works with or without a design tab open).
      if (name === listModFeaturesTool.name) {
        const catalog = o.modCatalog ? await o.modCatalog() : EMPTY_MOD_FEATURE_CATALOG;
        return listModFeaturesTool.handler(EMPTY_TAB_SESSION, { ...args, [INTERNAL_CATALOG_KEY]: catalog });
      }
      if (t.tab === null) {
        if (isNoTabTool(name, args)) return runNoTabTool(name, args);
        return emptyCall(t.win, name, args);
      }
      const id = t.tab;
      const first = await inTurn(id, async (): Promise<{ done: ToolResult } | { elsewhere: { ok: boolean; text: string; about: TabId } }> => {
        if (!known.has(name)) throw new ToolRefused(`There is no tool "${name}".`);
        if (OPENING.has(name)) {
          const p = await opening(id, name, args);
          return p.about === id ? { done: await openingAnswer(name, p) } : { elsewhere: p };
        }
        // Named before the call: the tab it acted on, whatever the call does to the name.
        const design = o.nameOf(id);
        const r = PAGE_TOOLS.has(name)
          ? await pageTool(id, name, args)
          : name === 'list_library'
            ? await listTool(id)
            : FILE_TOOLS.has(name)
              ? await saveTool(id, args)
              : name === PICTURE_TOOL
                ? await pictureTool(id, args)
                : MOD_TOOLS_SET.has(name)
                  ? await o.tool(id, name, { ...args, [INTERNAL_CATALOG_KEY]: o.modCatalog ? await o.modCatalog() : EMPTY_MOD_FEATURE_CATALOG })
                  : await o.tool(id, name, args);
        return { done: { ...r, text: `Design: ${design}\n${r.text}` } };
      });
      if ('done' in first) return first.done;
      // The design opened in, or switched to, another tab: its summary runs in that tab's turn, after a call already
      // there, and after this tab's turn has ended, so two tabs never wait on each other.
      const p = first.elsewhere;
      return await inTurn(p.about, () => openingAnswer(name, p));
    },
    async requestFile(_server, args) {
      // With no tab there is no design to allow a file for.
      const id = tabOrRefuse();
      const wf = o.files(id);
      // With no project folder there is nothing to take a relative path from: the rule refuses it in its own words.
      if (wf.base === null && typeof args.path === 'string' && args.path.trim() !== '' && !isAbsolute(args.path)) wf.files.check(args.path);
      // With no project folder there is no folder to copy a file into.
      const words = wf.base === null ? { ...APP_FILE_WORDS, copyInstead: TEXT.claude.copyInsteadNoProject } : APP_FILE_WORDS;
      return requestFileWith((message) => o.ask(id, message), wf.files, wf.base ?? resolve('/'), args, o.requests, words);
    },
  };  return o.ended ? told(host, o.target, o.ended) : host;
}

/** `host` with each call's figures told as it ends. */
function told(host: ToolHost, target: AppToolHostOptions['target'], ended: NonNullable<AppToolHostOptions['ended']>): ToolHost {
  const tell = (c: EndedCall): void => {
    try {
      ended(c);
    } catch (e) {
      console.warn(`a call couldn't be logged: ${String(e)}`);
    }
  };
  return {
    ...host,
    async call(asked, args) {
      const name = toolName(asked);
      const tab = target()?.tab ?? null;
      const from = performance.now();
      const ms = (): number => Math.round(performance.now() - from);
      // A name that is no tool is Claude's own text: it isn't kept.
      const tool = host.listed.some((t) => t.name === name) ? name : 'unknown';
      try {
        const r = await host.call(name, args);
        const bytes = Buffer.byteLength(r.text) + (r.images ?? []).reduce((n, i) => n + i.png.length, 0);
        tell({ tab, tool, ok: true, ms: ms(), bytes, edited: (r.changed?.length ?? 0) > 0 || r.delta !== undefined, brought: r.delta?.added.length ?? null, cleared: r.delta?.resolved.length ?? null });
        return r;
      } catch (e) {
        tell({ tab, tool, ok: false, ms: ms(), bytes: Buffer.byteLength(e instanceof Error ? e.message : String(e)), edited: false, brought: null, cleared: null });
        throw e;
      }
    },
  };
}

/** A one-at-a-time queue per key: each run starts after the key's run before it has settled; a key's last run leaves no entry. */
function turns<K>(): <T>(key: K, run: () => Promise<T>) => Promise<T> {
  const queues = new Map<K, Promise<unknown>>();
  return <T>(key: K, run: () => Promise<T>): Promise<T> => {
    const next = (queues.get(key) ?? Promise.resolve()).then(run, run);
    const tail: Promise<unknown> = next.catch(() => undefined);
    queues.set(key, tail);
    void tail.then(() => {
      if (queues.get(key) === tail) queues.delete(key);
    });
    return next;
  };
}

/** The longest answer text taken from a page. */
const MAX_PAGE_TEXT = 20_000;

/**
 * The file commands sent to windows' pages and not yet answered. Each is answered once, by the window it went to; a
 * window that closes (or whose page is gone) refuses the calls it had.
 */
export class PageCalls {
  private tokens = 0;
  private readonly waiting = new Map<number, { id: TabId; cmd: ClaudeFileCommand; resolve(v: { ok: boolean; text: string }): void; reject(e: Error): void }>();

  constructor(private readonly send: (id: TabId, token: number, cmd: ClaudeFileCommand) => void) {}

  /** What Claude asked of the tab and waits for, the first of them; null for nothing. */
  of(id: TabId): ClaudeFileCommand | null {
    return [...this.waiting.values()].find((w) => w.id === id)?.cmd ?? null;
  }

  call(id: TabId, cmd: ClaudeFileCommand): Promise<{ ok: boolean; text: string }> {
    const token = ++this.tokens;
    return new Promise((resolve, reject) => {
      this.waiting.set(token, { id, cmd, resolve, reject });
      try {
        this.send(id, token, cmd);
      } catch (e) {
        this.waiting.delete(token);
        reject(e instanceof Error ? e : new Error(String(e)));
      }
    });
  }

  /** Window `id`'s page answered `token`; anything malformed, from another window or answered already is ignored. */
  done(id: TabId, token: unknown, ok: unknown, text: unknown): void {
    if (typeof token !== 'number' || typeof ok !== 'boolean' || typeof text !== 'string') return;
    const w = this.waiting.get(token);
    if (!w || w.id !== id) return;
    this.waiting.delete(token);
    w.resolve({ ok, text: text.slice(0, MAX_PAGE_TEXT) });
  }

  /** Window `id` closed or its page is gone: its calls are refused. */
  dropWindow(id: TabId): void {
    for (const [token, w] of [...this.waiting]) {
      if (w.id !== id) continue;
      this.waiting.delete(token);
      w.reject(new ToolRefused(TEXT.claude.windowClosed));
    }
  }
}

/**
 * Questions main sends a window's page, each answered once by token from that window (the approval of a download, the
 * pictures Claude downloaded). An answer from another window, or a second one, is ignored; a window that closes
 * refuses the questions it had.
 */
export class PageRequests<Q, A> {
  private tokens = 0;
  private readonly waiting = new Map<number, { id: TabId; resolve(v: A): void; reject(e: Error): void }>();

  constructor(private readonly send: (id: TabId, token: number, q: Q) => void) {}

  ask(id: TabId, q: Q): Promise<A> {
    const token = ++this.tokens;
    return new Promise((resolve, reject) => {
      this.waiting.set(token, { id, resolve, reject });
      try {
        this.send(id, token, q);
      } catch (e) {
        this.waiting.delete(token);
        reject(e instanceof Error ? e : new Error(String(e)));
      }
    });
  }

  /** Window `id` answered `token` with `a`, already checked for shape by the caller. */
  answer(id: TabId, token: unknown, a: A): void {
    if (typeof token !== 'number') return;
    const w = this.waiting.get(token);
    if (!w || w.id !== id) return;
    this.waiting.delete(token);
    w.resolve(a);
  }

  dropWindow(id: TabId): void {
    for (const [token, w] of [...this.waiting]) {
      if (w.id !== id) continue;
      this.waiting.delete(token);
      w.reject(new ToolRefused(TEXT.claude.windowClosed));
    }
  }
}
