// SPDX-License-Identifier: MIT
// The app's own clipboard for parts: one clip, held by the main process while the app runs and never written to disk,
// so every window reads the clip any window copied, and a clip outlives the window it came from (the clip is bytes, not
// a reference to a design). It belongs to the app, not to a window, so anything later showing several designs in one
// window reads the same clip. The system clipboard is left to text: a text field's Ctrl+C and Ctrl+V stay its own.
//
// Prior art: Blender's Copy and Paste Objects (Ctrl+C, Ctrl+V in object mode), through a copy buffer any open Blender
// reads; the game's Edit › Copy and Paste.
import type { ClipData, ClipProps } from '../shared/ipc';

/** The largest clip held: 64 MiB of design bytes, as a kit library or a model file is read. */
export const MAX_CLIP_BYTES = 64 * 1024 * 1024;
/** The longest design name a clip keeps for the status line, and the longest prop name for a copy of part of a prop. */
const MAX_FROM_LENGTH = 1000;
/** The most prop keys a clip's props may name, and the longest key. */
const MAX_PROP_KEYS = 10_000;
const MAX_KEY_LENGTH = 200;

/** The longest `game` a page may send: 15 sheets of many pieces are far below it. */
const MAX_GAME_LENGTH = 1024 * 1024;
/** A clip's size against MAX_CLIP_BYTES: its design bytes and, for a clip with props, the library's companion text. */
const sizeOf = (c: ClipData): number => c.bytes.byteLength + (c.sheets ? Buffer.byteLength(c.sheets, 'utf8') : 0) + (c.props ? Buffer.byteLength(c.props.companion, 'utf8') : 0);

/**
 * The one clip the app holds, the library file a clip with props was copied from (its source, which only main sees),
 * and who to tell when it changes (main rebuilds the menu: Edit › Paste turns on).
 */
export class AppClipboard {
  private clip: ClipData | null = null;
  private from: string | null = null;
  private readonly listeners = new Set<() => void>();

  /** Holds `c` in place of the clip before, with its library file `source` (null for none). Throws for one past MAX_CLIP_BYTES, keeping the clip as it was. */
  set(c: ClipData, source: string | null = null): void {
    const size = sizeOf(c);
    if (size > MAX_CLIP_BYTES) throw new Error(`a clip of ${size} bytes is past the ${MAX_CLIP_BYTES} a clip may hold`);
    this.clip = c;
    this.from = source;
    for (const fn of [...this.listeners]) fn();
  }

  /** The clip, or null before anything was copied. */
  get(): ClipData | null {
    return this.clip;
  }

  /** The library file the clip was copied from, or null (no clip, or one with no props). */
  source(): string | null {
    return this.from;
  }

  get has(): boolean {
    return this.clip !== null;
  }

  /** Calls `fn` after each clip set; returns the call that stops it. */
  onChange(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => void this.listeners.delete(fn);
  }
}

/** One entry of the system clipboard as Electron 45's clipboard.read() gives it (the W3C ClipboardItem's shape). */
export interface SystemClipItem {
  readonly types: readonly string[];
  getType(type: string): Promise<unknown>;
}

const PNG_HEAD = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/**
 * The system clipboard's picture as PNG bytes (the Surface tab's Add › From the clipboard): the first entry's
 * image/png, or null when there is none, it isn't a PNG, or it is past MAX_CLIP_BYTES. Pictures stay on the system
 * clipboard: the app clipboard above holds parts only.
 */
export async function clipboardPng(items: readonly SystemClipItem[]): Promise<Uint8Array | null> {
  for (const item of items) {
    if (!item.types.includes('image/png')) continue;
    try {
      const blob = (await item.getType('image/png')) as { size?: number; arrayBuffer?: () => Promise<ArrayBuffer> };
      if (typeof blob?.arrayBuffer !== 'function' || (blob.size ?? 0) > MAX_CLIP_BYTES) return null;
      const bytes = new Uint8Array(await blob.arrayBuffer());
      return bytes.length > 0 && bytes.length <= MAX_CLIP_BYTES && PNG_HEAD.every((b, i) => bytes[i] === b) ? bytes : null;
    } catch {
      return null;
    }
  }
  return null;
}

/** A clip's props as the page sent them, checked: keys a list of strings, the companion text, dirty a yes or no; any ref dropped (main sets it). Null for anything else. */
function propsFromPage(v: unknown): ClipProps | null {
  if (v === null || typeof v !== 'object') return null;
  const { keys, companion, dirty } = v as { keys?: unknown; companion?: unknown; dirty?: unknown };
  if (!Array.isArray(keys) || keys.length > MAX_PROP_KEYS || !keys.every((k) => typeof k === 'string' && k.length <= MAX_KEY_LENGTH)) return null;
  if (typeof companion !== 'string' || typeof dirty !== 'boolean') return null;
  return { keys: [...(keys as string[])], companion, dirty };
}

/**
 * A clip as a page sent it, checked for shape (bytes, a whole count of parts, a name, cut to MAX_FROM_LENGTH, and for a
 * copy of only part of a prop that prop's name, cut the same way); null for anything else. A reason to paste plain is
 * main's alone: a page-sent one is dropped. Its props are kept when well formed and when they fit with the bytes in
 * MAX_CLIP_BYTES; otherwise the clip comes without them (it pastes plain).
 */
export function clipFromPage(v: unknown): ClipData | null {
  if (v === null || typeof v !== 'object') return null;
  const { bytes, parts, from, game, sheets, props, partial } = v as { game?: unknown; sheets?: unknown; bytes?: unknown; parts?: unknown; from?: unknown; props?: unknown; partial?: unknown };
  if (!(bytes instanceof Uint8Array) || typeof from !== 'string') return null;
  if (typeof parts !== 'number' || !Number.isInteger(parts) || parts < 1) return null;
  // A copy in a library of something other than whole props: the prop it cut (or null), for the paste to say why.
  const cut = partial !== null && typeof partial === 'object' ? (partial as { prop?: unknown }).prop : undefined;
  const none = cut === null && (partial as { noProps?: unknown }).noProps === true ? { noProps: true as const } : {};
  const kept = cut === null || typeof cut === 'string' ? { partial: { prop: cut === null ? null : cut.slice(0, MAX_FROM_LENGTH), ...none } } : {};
  const clip: ClipData = { bytes, parts, from: from.slice(0, MAX_FROM_LENGTH), ...(typeof game === 'string' && game.length <= MAX_GAME_LENGTH ? { game } : {}), ...kept };
  // Without them the sheets paste as pictures, which is better than no paste.
  if (typeof sheets === 'string' && sizeOf({ ...clip, sheets }) <= MAX_CLIP_BYTES) Object.assign(clip, { sheets });
  const good = props === undefined ? null : propsFromPage(props);
  if (good === null) return clip;
  const withProps: ClipData = { ...clip, props: good };
  return sizeOf(withProps) > MAX_CLIP_BYTES ? clip : withProps;
}
