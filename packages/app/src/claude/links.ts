// SPDX-License-Identifier: MIT
// Finds what may be a link in a line of the terminal: web addresses, and paths of files and folders. It only proposes;
// main looks at each and says what it is, or that it is nothing (main/claude-links.ts).
import type { IBufferLine, ILink, ILinkProvider, Terminal } from '@xterm/xterm';
import type { PaneTarget } from '../shared/claude-pane';

/** One place in a line: its readings, the longest first. Main takes the first that is there. */
export type Found = readonly { readonly at: number; readonly text: string }[];

/** The longest line read, and the most places in it. */
const LONGEST = 4000;
const MOST = 24;

const WEB = /https?:\/\/[^\s"'<>`{}|\\^]+/gi;
const QUOTED = /(["'`])([^"'`]{2,400})\1/g;
/** A drive's path up to an ending we know, spaces and all. */
const DRIVE = /\b[a-z]:[\\/][^<>:"|?*]{0,400}?\.(?:soh|png|jpe?g|webp|txt|md|log)\b/gi;
/** A word with a slash in it, or with an ending. */
const WORD = /[^\s"'`<>|*?()[\]{},;]+/g;
const PATHLIKE = /^(?:file:\/\/|[a-z]:[\\/]|~[\\/]|\.{1,2}[\\/]|\/)|[^\\/][\\/][^\\/]|[^.]\.[a-z][a-z0-9]{0,5}(?::\d+){0,2}$/i;

/** An address without the full stop, comma or bracket of the sentence round it. */
function trimmed(text: string): string {
  let t = text;
  for (;;) {
    const last = t.at(-1);
    if (last === undefined) return t;
    const open = last === ')' ? '(' : last === ']' ? '[' : null;
    const more = open === null ? /[.,;:!?]/.test(last) : t.split(last).length > t.split(open).length;
    if (!more) return t;
    t = t.slice(0, -1);
  }
}

/** The places in `line` that may be links, from left to right, none over another. */
export function linksIn(line: string): Found[] {
  const text = line.slice(0, LONGEST);
  const out: Found[] = [];
  const free = (at: number, end: number): boolean => out.every((f) => end <= f[0]!.at || at >= f[0]!.at + f[0]!.text.length);
  const add = (f: Found): void => {
    const first = f[0];
    if (first && first.text.length > 1 && out.length < MOST && free(first.at, first.at + first.text.length)) out.push(f);
  };
  for (const m of text.matchAll(WEB)) add([{ at: m.index, text: trimmed(m[0]) }]);
  for (const m of text.matchAll(QUOTED)) if (PATHLIKE.test(m[2]!)) add([{ at: m.index + 1, text: m[2]! }]);
  for (const m of text.matchAll(DRIVE)) add([{ at: m.index, text: m[0] }]);
  for (const m of text.matchAll(WORD)) {
    const word = m[0].replace(/[.:!]+$/, '');
    if (!PATHLIKE.test(word)) continue;
    // A ship's file name often has spaces, and Claude shows it without quotes: the words before it are tried with it.
    const readings = [{ at: m.index, text: word }];
    if (/\.soh$/i.test(word)) {
      let at = m.index;
      for (let n = 0; n < 5; n++) {
        const before = /[^\s"'`<>|*?:]+ $/.exec(text.slice(Math.max(0, at - 100), at));
        if (!before || !free(at - before[0].length, at)) break;
        at -= before[0].length;
        readings.unshift({ at, text: text.slice(at, m.index + word.length) });
      }
    }
    add(readings);
  }
  return out.sort((a, b) => a[0]!.at - b[0]!.at);
}

/** The whole line that row `y` (from 0) belongs to, over the rows it is wrapped on, and where each of its characters stands (from 1, as xterm counts). */
function lineAt(term: Terminal, y: number): { text: string; at: { x: number; y: number }[] } {
  const buffer = term.buffer.active;
  let top = y;
  while (top > 0 && y - top < 30 && buffer.getLine(top)?.isWrapped) top--;
  let text = '';
  const at: { x: number; y: number }[] = [];
  for (let row = top; row - top < 60 && text.length < LONGEST; row++) {
    const line: IBufferLine | undefined = buffer.getLine(row);
    if (!line || (row > top && !line.isWrapped)) break;
    for (let x = 0; x < line.length; x++) {
      const cell = line.getCell(x);
      // The second half of a wide character has no width of its own.
      if (!cell || cell.getWidth() === 0) continue;
      const chars = cell.getChars() || ' ';
      for (let i = 0; i < chars.length; i++) at.push({ x: x + 1, y: row + 1 });
      text += chars;
    }
  }
  return { text, at };
}

/** The terminal's links: what linksIn proposes and main knows. */
export function linkProvider(
  term: Terminal,
  d: { target(text: string): Promise<PaneTarget | null>; hover(text: string): void; leave(): void; activate(e: MouseEvent, text: string): void },
): ILinkProvider {
  return {
    provideLinks(y, done) {
      const line = lineAt(term, y - 1);
      const here = linksIn(line.text).filter((f) => {
        const first = line.at[f[0]!.at];
        const last = line.at[f[0]!.at + f[0]!.text.length - 1];
        return first !== undefined && last !== undefined && first.y <= y && last.y >= y;
      });
      if (here.length === 0) return done(undefined);
      const one = async (f: Found): Promise<ILink | null> => {
        for (const r of f) {
          if ((await d.target(r.text)) === null) continue;
          return {
            text: r.text,
            range: { start: line.at[r.at]!, end: line.at[r.at + r.text.length - 1]! },
            hover: () => d.hover(r.text),
            leave: () => d.leave(),
            activate: (e) => d.activate(e, r.text),
          };
        }
        return null;
      };
      Promise.all(here.map(one)).then(
        (links) => done(links.filter((l) => l !== null)),
        () => done(undefined),
      );
    },
  };
}
