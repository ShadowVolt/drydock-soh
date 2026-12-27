// SPDX-License-Identifier: MIT
// request_file_access: Claude asks for one file outside the project folder, and the server asks the user through the
// client's own confirmation prompt (an MCP elicitation). Only the user's accept in that prompt allows the file, and only
// for this server process. Claude can ask, but nothing it sends can approve: the tool's arguments are a path and a
// reason, and the answer is read from the client's reply alone. A client that can't show the prompt gets a refusal.
// Host behaviour, not game knowledge, so it lives here and not in @drydock-soh/tools.
import { realpathSync, statSync } from 'node:fs';
import { resolve, sep } from 'node:path';
import { companionPathOf, deviceName, networkOrDevicePath, type FileAccess, type JsonSchema } from '@drydock-soh/tools';
import type { Server } from '@modelcontextprotocol/sdk/server/index.js';
import { ErrorCode, McpError } from '@modelcontextprotocol/sdk/types.js';

export const REQUEST_FILE_TOOL = 'request_file_access';

/** How long the server waits for the user's answer before it takes the silence as a no. */
export const ANSWER_WAIT_MS = 10 * 60_000;
/** The most characters of Claude's reason the prompt shows. */
export const REASON_MAX_CHARS = 300;

/** What a prompt returns: the user's answer, or 'timeout' when none came in time. */
export type FilePrompt = (message: string, timeoutMs: number) => Promise<'accept' | 'decline' | 'cancel' | 'timeout'>;

/** Every piece of wording that is about the stand-alone server. SERVER_WORDS holds today's text, so the server's messages stay byte-identical. */
export interface FileRequestWords {
  hint: string;
  copyInstead: string;
  askLater: string;
  restart: string;
  untilAsked: string;
  untilGranted: string;
  yes: string;
  no: string;
  /** The whole prompt in the host's own words; left out, the stand-alone server's. `companion`: the design's older notes file, if it may have one. */
  prompt?(file: string, reason: string, companion: string | null): string;
}

export const SERVER_WORDS: Readonly<FileRequestWords> = {
  hint: 'To open it without asking, start the server with --allow <file>.',
  copyInstead: 'Copy the file into the project folder instead, or start the server with --allow <file>.',
  askLater: 'If they want it opened after all, they can start the server with --allow <file>.',
  restart: 'until the server restarts',
  untilAsked: 'until the server stops',
  untilGranted: 'until this server stops',
  yes: 'Accept',
  no: 'Decline',
};

/** After this many noes in one server process, request_file_access stops asking until the server restarts. */
export const MAX_DECLINES = 3;

/**
 * The most prompts one server process shows, whatever the answers: client errors and accepted requests that are then
 * refused (a link, a missing file) aren't noes, so without this a model could keep prompting.
 */
export const MAX_PROMPTS = 10;

/**
 * What one server's request_file_access remembers, so a model can't wear the user down with prompts: whether a prompt
 * is open now, and the paths the user said no to. It lasts as long as the server process.
 */
export class FileRequests {
  /** True while a prompt waits for the user's answer. */
  open = false;
  /** The paths declined so far, compared without case on Windows. */
  readonly declined = new Set<string>();
  /** The prompts shown so far. */
  prompts = 0;
}

/** `p` as the declined set and the link check compare it: without case on Windows, whose paths ignore it. */
const samePath = (p: string): string => (process.platform === 'win32' ? p.toLowerCase() : p);

export const requestFileTool = {
  name: REQUEST_FILE_TOOL,
  description:
    'Ask the user to open one file outside the project folder, such as a reference image or a design kept elsewhere. ' +
    "The user sees the full path and your reason in their client's confirmation prompt, and only their yes opens the " +
    'file, for this session. Ask only for a file the user has named or agreed to. Network paths and folders are refused.',
  inputSchema: {
    type: 'object',
    properties: {
      path: { type: 'string', description: "The file, as a full path or relative to the design's folder; a .SoH design's relative path counts from the project folder, as in open_design." },
      reason: { type: 'string', description: 'Why you need it, in a sentence. The user sees it as your reason.' },
    },
    required: ['path', 'reason'],
    additionalProperties: false,
  } as { type: 'object' } & JsonSchema,
};

/** A refusal from request_file_access: the tool's answer, sent as the call's error. */
export class FileRequestRefused extends Error {
  override name = 'FileRequestRefused';
}

/** Control characters, and the bidirectional marks that can make text read in another order than it is stored. */
const HIDDEN = /[\u0000-\u001f\u007f-\u009f\u200e\u200f\u2028\u2029\u202a-\u202e\u2066-\u2069]/;
const HIDDEN_ALL = new RegExp(HIDDEN.source, 'g');

/** Claude's reason as the prompt shows it: one line, hidden marks gone, at most REASON_MAX_CHARS characters. */
function shownReason(reason: string): string {
  const line = reason.replace(HIDDEN_ALL, ' ').replace(/\s+/g, ' ').trim();
  return line.length > REASON_MAX_CHARS ? `${line.slice(0, REASON_MAX_CHARS - 3)}...` : line;
}

/** The prompt of `server`'s client (an MCP form elicitation), or null when the client has none. A wait that runs out is 'timeout'; any other failure throws. */
export function elicitPrompt(server: Server): FilePrompt | null {
  if (!server.getClientCapabilities()?.elicitation?.form) return null;
  return async (message, timeoutMs) => {
    try {
      const answer = await server.elicitInput({ mode: 'form', message, requestedSchema: { type: 'object', properties: {} } }, { timeout: timeoutMs });
      return answer.action;
    } catch (e) {
      if (e instanceof McpError && e.code === ErrorCode.RequestTimeout) return 'timeout';
      throw e;
    }
  };
}

/** The stand-alone server's file request: `server`'s client asks, in the server's words. */
export function requestFile(server: Server, files: FileAccess, base: string, args: Record<string, unknown>, state?: FileRequests): Promise<string> {
  return requestFileWith(elicitPrompt(server), files, base, args, state, SERVER_WORDS);
}

/**
 * Asks the user, through `ask`, to allow the file `args.path` (relative: a design from `base`, another file as `files` takes it), and allows
 * it on `files` only when the user accepts. Returns the text for Claude; throws FileRequestRefused otherwise. Every check
 * that needs no answer from the user comes first, and a network or device path is refused on its text alone, so neither
 * the prompt nor this function makes Windows contact another machine.
 */
export async function requestFileWith(
  ask: FilePrompt | null,
  files: FileAccess,
  base: string,
  args: Record<string, unknown>,
  state: FileRequests = new FileRequests(),
  words: FileRequestWords = SERVER_WORDS,
): Promise<string> {
  const { path, reason } = args;
  if (typeof path !== 'string' || path.trim() === '') throw new FileRequestRefused('request_file_access needs the file\'s path (a non-empty string).');
  if (typeof reason !== 'string' || reason.trim() === '') {
    throw new FileRequestRefused('request_file_access needs a reason (a sentence the user will read).');
  }
  if (HIDDEN.test(path)) throw new FileRequestRefused('That path has control or direction characters in it, so it can\'t be shown to the user as it is.');
  // Relative as the tool that reads it takes it: a design from `base` (open_design), any other file from the design's folder, else
  // from `base`. Text alone, so nothing is looked up.
  let abs = resolve(base, path);
  try {
    if (!/\.soh$/i.test(path)) abs = files.full?.(path) ?? abs;
  } catch {
    // No folder to take it from: from `base`.
  }
  if (networkOrDevicePath(path) || networkOrDevicePath(abs)) {
    throw new FileRequestRefused(
      `${path} is a network or device path. Drydock doesn't ask about those, so Windows never contacts another machine for one. ` +
        words.copyInstead,
    );
  }
  if (process.platform === 'win32' && abs.split(/[\\/]/).some(deviceName)) {
    throw new FileRequestRefused(`${path} names a Windows device, not a file, so Drydock doesn't ask about it.`);
  }
  if (/[\\/]$/.test(path) || abs.endsWith(sep)) {
    throw new FileRequestRefused(`${path} ends in a slash, so it names a folder. Ask for one file at a time.`);
  }
  try {
    files.check(abs);
    return `${abs} can already be read and written (it is in the project folder, or was allowed before), so there was nothing to ask.`;
  } catch {
    // Not reachable yet: ask.
  }
  if (state.declined.has(samePath(abs))) {
    throw new FileRequestRefused(
      `The user declined ${abs} earlier in this session, so Drydock won't ask about it again. ` +
        words.askLater,
    );
  }
  if (state.declined.size >= MAX_DECLINES) {
    throw new FileRequestRefused(
      `The user has declined ${state.declined.size} file requests in this session, so Drydock won't show any more prompts ${words.restart}. ${words.hint}`,
    );
  }
  if (state.prompts >= MAX_PROMPTS) {
    throw new FileRequestRefused(
      `Drydock has shown ${state.prompts} file prompts in this session, the most it shows ${words.restart}, so ${abs} wasn't asked about. ${words.hint}`,
    );
  }
  if (state.open) {
    throw new FileRequestRefused(`Another file request is still waiting for the user's answer, so ${abs} wasn't asked about. Ask one file at a time.`);
  }
  if (!ask) {
    throw new FileRequestRefused(
      `Drydock can't ask you about ${abs}: this client has no confirmation prompt for servers (MCP elicitation), so the file stays closed. ${words.hint}`,
    );
  }

  // Only a design (.SoH, any case) has a companion file, and only one last saved before companions went inside the design; the same test decides which files allow() opens a companion for.
  const isDesign = /\.soh$/i.test(abs);
  let action: Awaited<ReturnType<FilePrompt>>;
  // From here to the answer nothing awaits before elicitInput, so a second call sees the prompt as open.
  state.open = true;
  state.prompts++;
  try {
    action = await ask(
      words.prompt?.(abs, shownReason(reason), isDesign ? companionPathOf(abs) : null) ?? [
        'Claude asks to open this file outside the project folder:',
        abs,
        `Claude's reason: ${shownReason(reason)}`,
        `${words.yes} lets the Drydock tools read and write exactly this file${isDesign ? `, and its Drydock companion file ${companionPathOf(abs)} (from before Drydock kept part names and the like inside the design)` : ''}, ${words.untilAsked}. ${words.no} keeps ${isDesign ? 'them' : 'it'} closed.`,
      ].join('\n\n'),
      ANSWER_WAIT_MS,
    );
  } catch (e) {
    throw new FileRequestRefused(
      `The confirmation prompt for ${abs} didn't get an answer (${e instanceof Error ? e.message : String(e)}), so the file stays closed. ${words.hint}`,
    );
  } finally {
    state.open = false;
  }
  if (action === 'timeout') {
    // The user saw the prompt and let it wait: a no, as a decline is.
    state.declined.add(samePath(abs));
    throw new FileRequestRefused(`The prompt for ${abs} got no answer in time, which counts as a no, so the file stays closed. ${words.hint}`);
  }
  if (action !== 'accept') {
    // A decline, or a prompt closed without an answer: either way a no, and not to be asked again.
    state.declined.add(samePath(abs));
    if (action === 'decline') throw new FileRequestRefused(`The user declined, so ${abs} stays closed. ${words.hint}`);
    throw new FileRequestRefused(`The prompt for ${abs} was closed without a yes, so the file stays closed. ${words.hint}`);
  }

  // Only now, with the user's yes, is the path looked up on the disk.
  let isFile: boolean;
  let real: string;
  try {
    isFile = statSync(abs).isFile();
    real = realpathSync.native(abs);
  } catch {
    throw new FileRequestRefused(`The user said yes, but ${abs} doesn't exist or can't be read, so nothing was opened.`);
  }
  // The prompt showed abs. If a link (or junction) on the way leads somewhere else, the user didn't see that place, so
  // nothing is allowed: the model can ask again for the real path, and the user sees that one.
  if (samePath(real) !== samePath(abs)) {
    throw new FileRequestRefused(
      `The user said yes, but ${abs} goes through a link and leads to ${real}, which the prompt didn't show, so nothing was opened. ` +
        'Ask for that path if it is the file you mean.',
    );
  }
  if (!isFile) throw new FileRequestRefused(`The user said yes, but ${abs} is a folder, not a file, so nothing was opened. Ask for one file at a time.`);
  files.allow(abs);
  return `The user allowed ${abs}. The tools can read and write that file${isDesign ? ` and its companion file ${companionPathOf(abs)}` : ''}, and nothing else beside ${isDesign ? 'them' : 'it'}, ${words.untilGranted}.`;
}
