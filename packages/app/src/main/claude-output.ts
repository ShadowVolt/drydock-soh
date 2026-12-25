// SPDX-License-Identifier: MIT
// The end of what Claude printed, kept so that a page of the pane that stopped can be drawn again. With it go the
// terminal's modes (bracketed paste, the mouse, the other screen), which were switched on long before that end: without
// the first, a pasted line break would count as Enter.

/** The most characters kept. */
const MOST = 1024 * 1024;

export class KeptOutput {
  private chunks: string[] = [];
  private size = 0;
  private readonly modes = new Map<string, boolean>();
  /** The end of the last chunk when an escape sequence may go on in the next. */
  private open = '';

  constructor(private readonly most = MOST) {}

  add(data: string): void {
    this.chunks.push(data);
    this.size += data.length;
    while (this.size > this.most && this.chunks.length > 1) this.size -= this.chunks.shift()!.length;
    if (this.size > this.most) {
      this.chunks = [this.chunks[0]!.slice(-this.most)];
      this.size = this.most;
    }
    const text = this.open + data;
    for (const m of text.matchAll(/\x1b\[\?([\d;]{1,64})([hl])/g)) for (const n of m[1]!.split(';')) if (n !== '') this.modes.set(n, m[2] === 'h');
    this.open = /\x1b(?:\[(?:\?[\d;]{0,64})?)?$/.exec(text)?.[0] ?? '';
  }

  clear(): void {
    this.chunks = [];
    this.size = 0;
    this.modes.clear();
    this.open = '';
  }

  /** What draws the terminal again: the modes that are on, the end of the output, the modes again as they are now. */
  again(): string {
    if (this.size === 0) return '';
    const on = [...this.modes].map(([n, is]) => `\x1b[?${n}${is ? 'h' : 'l'}`).join('');
    return on + this.chunks.join('') + on;
  }
}
