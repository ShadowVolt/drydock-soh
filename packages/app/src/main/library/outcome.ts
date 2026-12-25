// SPDX-License-Identifier: MIT
// The hook's answers in plain words (Systems S1 Task 7, after the 12-07 library plan's Task 3): one LibraryOutcome per
// finalize, media save or library export, and the library list as the panel shows it. Every field is read as
// untrusted: a value of the wrong type counts as missing, the hook's own sentences are cut to one plain line, and the
// game's report (HTML) becomes plain text lines. Nothing here reads a path from a result.
import type { HookResult, LibraryDesign, LibraryListView, LibraryOutcome } from '../../shared/library';
import { TEXT } from '../../shared/text';
import { plainLine } from './status';

/** The most lines of the game's report shown under an outcome. */
export const REPORT_LINES = 8;
/** The most designs taken from one list. */
export const MAX_LIST = 5000;

const NAMED: Readonly<Record<string, string>> = { amp: '&', lt: '<', gt: '>', quot: '"', apos: "'", nbsp: ' ', '#39': "'" };

/** One HTML character reference as its character; a code point that isn't a plain character reads as a space. */
function entity(ref: string): string {
  const named = NAMED[ref.toLowerCase()];
  if (named !== undefined) return named;
  const m = /^#(x[0-9a-f]{1,6}|[0-9]{1,7})$/i.exec(ref);
  if (!m) return `&${ref};`;
  const n = m[1]![0] === 'x' || m[1]![0] === 'X' ? parseInt(m[1]!.slice(1), 16) : parseInt(m[1]!, 10);
  if (!Number.isFinite(n) || n < 0x20 || (n >= 0x7f && n < 0xa0) || n > 0x10ffff || (n >= 0xd800 && n <= 0xdfff)) return ' ';
  return String.fromCodePoint(n);
}

/**
 * The game's report as plain text lines: the contents of script and style elements dropped, a line break at each
 * <br> and at the end of each block element, every other tag dropped, character references decoded, each line one
 * plain line (plainLine), blank lines dropped, at most `max` lines. The text never holds markup, so the page can show
 * it as text.
 */
export function reportLines(html: unknown, max = REPORT_LINES): string[] {
  if (typeof html !== 'string') return [];
  const src = html.length > 1_000_000 ? html.slice(0, 1_000_000) : html;
  const text = src
    .replace(/<!--[\s\S]*?(-->|$)/g, '')
    .replace(/<(script|style)\b[\s\S]*?(<\/\1\s*>|$)/gi, '')
    .replace(/<br\s*\/?>/gi, '\n')
    .replace(/<\/(p|div|tr|li|h[1-6]|table|ul|ol|blockquote|pre|center)\s*>/gi, '\n')
    // [^<>]: a scan for the tag's end stops at the next <, so broken markup (openers with no >) costs one pass, not one
    // pass per opener.
    .replace(/<(p|div|tr|li|h[1-6]|table)\b[^<>]*>/gi, '\n')
    .replace(/<[^>]*>?/g, '')
    .replace(/&([a-z]+|#x?[0-9a-f]+);/gi, (_, ref: string) => entity(ref));
  const out: string[] = [];
  for (const raw of text.split('\n')) {
    // A stray < or > left by a broken tag goes, so a line can never read as markup.
    const line = plainLine(raw.replace(/[<>]/g, ' '));
    if (line === null) continue;
    out.push(line);
    if (out.length >= max) break;
  }
  return out;
}

const ORIGIN: Readonly<Record<string, string>> = {
  'this file': TEXT.library.origin.thisFile,
  'another file': TEXT.library.origin.anotherFile,
  'not marked': TEXT.library.origin.notMarked,
  'designer view': TEXT.library.origin.designerView,
};

const MEDIA: Readonly<Record<string, string>> = TEXT.library.media;

/** A field of a result object, or of an object field of it. */
const field = (r: Record<string, unknown>, k: string): unknown => (Object.hasOwn(r, k) ? r[k] : undefined);

/** The design's name for a sentence: the name the hook read, else the name of the file Drydock sent. */
function nameFor(r: HookResult, sent: string | null): string {
  return plainLine(field(r, 'designName'), 120) ?? plainLine(field(r, 'fileDesignName'), 120) ?? sent ?? 'The design';
}

/**
 * What a finalize, media save or library export came to, first match wins: expired; the hook's refusal of the client
 * or an op it doesn't know; any other error, as the hook wrote it; the file changed during the load; cancelled, with
 * the hook's note; then each op's own cases. `sent` is the name of the file Drydock sent (finalize), for the sentence.
 */
export function outcomeOf(op: 'finalize' | 'media-save' | 'library-export', r: HookResult, sent: string | null = null): LibraryOutcome {
  const o = (kind: LibraryOutcome['kind'], text: string, lines: string[] = []): LibraryOutcome => ({ kind, text, lines });
  if (field(r, 'expired') === true) return o('refused', TEXT.library.expired);
  if (r.ok !== true) {
    const error = plainLine(field(r, 'error'));
    if (error?.startsWith('Unknown op')) return o('refused', TEXT.library.tooOld);
    if (error?.startsWith('The hook refused this client')) return o('refused', error);
    return o('notDone', error ?? TEXT.library.noAnswer);
  }
  if (field(r, 'designChangedDuringLoad') === true) return o('notDone', TEXT.library.changedDuringLoad);
  if (field(r, 'cancelled') === true) {
    const note = plainLine(field(r, 'note'));
    return o('notDone', note ? TEXT.library.notSaved(note) : TEXT.library.notSavedNoNote);
  }
  if (op === 'finalize') {
    const report = reportLines(field(r, 'messages'));
    if (field(r, 'passed') !== true) return o('notDone', TEXT.library.didntPass, report);
    if (field(r, 'sizeOk') === false) return o('notDone', TEXT.library.tooLarge, report);
    if (field(r, 'saveCalled') !== true) return o('notDone', TEXT.library.noAnswer, report);
    const mode = field(r, 'runMode');
    if (mode === 5 || mode === 6) return o('done', TEXT.library.offlineSave, report);
    const thumb = field(r, 'thumbnail');
    const origin = thumb !== null && typeof thumb === 'object' ? ORIGIN[String((thumb as Record<string, unknown>).origin)] : undefined;
    return o('done', TEXT.library.sent(nameFor(r, sent)), origin ? [...report, origin] : report);
  }
  if (op === 'media-save') {
    const outcome = field(r, 'serverOutcome');
    if (typeof outcome === 'string' && Object.hasOwn(MEDIA, outcome) && outcome !== 'notSent') return o(outcome === 'saved' ? 'done' : 'notDone', MEDIA[outcome]!);
    const note = plainLine(field(r, 'note'));
    if (field(r, 'sent') === true) return o('notDone', note ?? TEXT.library.noAnswer);
    return o('notDone', note ?? TEXT.library.media.notSent);
  }
  // library-export: the file is the one Drydock named; the result's own path is never used.
  if (field(r, 'written') === true) return o('done', TEXT.library.wrote(sent ?? nameFor(r, null)));
  return o('notDone', TEXT.library.notWritten);
}

/**
 * The library list as the panel shows it: the designs in the hook's order, each one's text as plain lines, and its
 * picture through `picture` (the client's bare-name read: a checked PNG or null). For a list from a server, `text`
 * says it may still be incomplete. No list: the hook's error, or that the server has started loading when the hook may
 * ask once more by itself; `nextIsRefresh` when it won't.
 */
export function listOf(r: HookResult, picture: (name: unknown) => Uint8Array | null): LibraryListView {
  const raw = field(r, 'designs');
  if (r.ok === true && Array.isArray(raw)) {
    const designs: LibraryDesign[] = [];
    for (const d of raw.slice(0, MAX_LIST)) {
      if (d === null || typeof d !== 'object' || Array.isArray(d)) continue;
      const e = d as Record<string, unknown>;
      if (typeof e.id !== 'number' || !Number.isSafeInteger(e.id) || e.id < 0) continue;
      designs.push({
        id: e.id,
        name: plainLine(e.name, 120) ?? '',
        state: plainLine(e.stateName, 60) ?? '',
        architect: plainLine(e.architect, 120) ?? '',
        thumbnail: e.thumbnail === undefined ? null : picture(e.thumbnail),
      });
    }
    return { designs, text: field(r, 'mayBeIncomplete') === false ? null : TEXT.library.incomplete, nextIsRefresh: false };
  }
  const more = field(r, 'oneMoreAllowed') === true;
  const error = plainLine(field(r, 'error'));
  return { designs: [], text: more ? TEXT.library.loadingStarted : error ?? TEXT.library.noAnswer, nextIsRefresh: !more };
}
