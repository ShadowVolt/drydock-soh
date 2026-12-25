// SPDX-License-Identifier: MIT
// Ctrl+Shift+Z while a tool draws: the corners and stops Ctrl+Z took out of the open tool, to be put back.

/** A tool's drawing at one moment. */
export interface Drawing {
  /** Its values, each a new one when it changes: two drawings with the same are the same. */
  readonly of: readonly unknown[];
  put(): void;
}
/** A tool that can say what is drawn in it (tools.ts InteriorTool). */
export interface Sketched {
  sketch?(): Drawing;
}
const sameDrawing = (a: Drawing, b: Drawing): boolean => a.of.length === b.of.length && a.of.every((x, i) => x === b.of[i]);

/** What undo took out of the open tool's drawing, newest last. It holds only while the drawing is as that undo left it. */
export class Undone {
  private list: { readonly left: Drawing; readonly was: Drawing }[] = [];

  /** Runs `undo` on the tool and keeps what it took. */
  take(tool: Sketched, undo: () => void): void {
    const was = tool.sketch?.();
    undo();
    const left = tool.sketch?.();
    if (!was || !left || sameDrawing(was, left)) return;
    if (this.list.length && !sameDrawing(this.list.at(-1)!.left, was)) this.list = [];
    this.list.push({ left, was });
  }
  /** What putting the newest one back does; null when there is none, or something was drawn since. */
  redo(tool: Sketched): (() => void) | null {
    const last = this.list.at(-1);
    const now = last && tool.sketch?.();
    if (!last || !now || !sameDrawing(last.left, now)) return null;
    return () => {
      this.list.pop();
      last.was.put();
    };
  }
  clear(): void {
    this.list = [];
  }
}
