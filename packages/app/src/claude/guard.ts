// SPDX-License-Identifier: MIT
// What the text that Claude prints may do to the terminal, and what a paste may do to Claude. Some of the text is a
// stranger's (a ship's description), and escape sequences may be in it. One by one, for xterm.js 6.0.0:
//
// - OSC 52, writing or reading the clipboard: xterm.js has it only in an addon we don't load; it is taken here as well,
//   so that it stays so.
// - OSC 0, 1, 2, the title: only an event, which nobody hears. CSI t, the window's size, place and reports: off
//   (windowOptions), so no title can be answered back.
// - OSC 4, 10, 11, 12, colors: setting them could hide a line, so it is refused; asking for one is answered, since
//   Claude Code finds a light or dark background that way.
// - OSC 8, links: the shown text may lie, so the target is what the page shows and main judges (claude.ts).
// - What answers back: the kind of terminal (CSI c), the cursor's place (CSI n), a mode (CSI $p), a setting (DCS $q), a
//   color. Claude Code and Windows' console need them. Each answer is of xterm.js's own making, digits and fixed letters
//   from an ESC on, never the text asked with and never an Enter, so none can type a command.
// - OSC 9, 99, 777, notices; OSC 7, 133, 633, 7501, 1337, a shell's or another terminal's own: unknown to it, dropped.
// - A count in the billions (CSI b, L, M, S, T, I, Z) would keep the page busy for minutes: such a sequence is dropped.
// - The bell: main rings it, at most every two seconds.
import type { Terminal } from '@xterm/xterm';

/** The largest count a sequence may have: more than any terminal has rows or columns. */
const MOST = 2000;

/** Whether an OSC 4, 10, 11 or 12 only asks: every color in it is a question mark. */
export function onlyAsks(ident: number, data: string): boolean {
  const parts = data.split(';');
  return ident === 4 ? parts.length % 2 === 0 && parts.every((x, i) => (i % 2 === 0 ? /^\d{1,3}$/.test(x) : x === '?')) : parts.every((x) => x === '?');
}

/** Puts the rules above on `term`. A handler that answers true has taken the sequence: xterm.js's own doesn't see it. */
export function guardTerminal(term: Terminal): void {
  term.parser.registerOscHandler(52, () => true);
  for (const ident of [4, 10, 11, 12]) term.parser.registerOscHandler(ident, (data) => !onlyAsks(ident, data));
  for (const final of ['b', 'L', 'M', 'S', 'T', 'I', 'Z']) {
    term.parser.registerCsiHandler({ final }, (params) => {
      const n = params[0];
      return typeof n === 'number' && n > MOST;
    });
  }
}

/**
 * A paste as it goes to the terminal. xterm.js puts marks round it by which Claude tells a paste from typing, but passes
 * on what is in it, an end mark included: text copied from a web page could end the paste itself and then type. So no
 * control character goes along but the tab and the line break; and where the marks are off, a line break, which would
 * be Enter, is a space.
 */
export function cleanPaste(text: string, marked: boolean): string {
  const clean = text.replace(/\r\n?/g, '\n').replace(/[\x00-\x08\x0b-\x1f\x7f-\x9f]/g, '');
  return marked ? clean : clean.replace(/\n+$/, '').replace(/\n/g, ' ');
}
