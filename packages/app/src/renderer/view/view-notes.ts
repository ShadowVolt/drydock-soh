// SPDX-License-Identifier: MIT
// The view's one-time notes about a loaded design, for the status line. A note shows when its condition first holds
// (a design opens with it, or a step brings it about), never on every redraw, and once per open document: drawing
// it afresh (a tab switch away and back) says nothing more.
import { TEXT } from '../../shared/text';

/** The status note for a design with `count` faces painted in theme colors; null with none. */
export function themedNote(count: number): string | null {
  return count > 0 ? TEXT.view.themedFaces : null;
}

/**
 * When the themed-faces note shows: once for each open document (`key`, its DocumentHost: a tab switch and back, or a
 * redraw, brings the same one), when it opens holding themed faces (opened) or when a step first brings some
 * (stepped). Each answers the note to show, or null.
 */
export class ThemedNotes {
  private count = 0;
  private readonly said = new WeakSet<object>();
  private readonly saidKeys = new Set<unknown>();

  opened(count: number, key: unknown = ''): string | null {
    this.count = count;
    return this.say(key, count);
  }

  stepped(count: number, key: unknown = ''): string | null {
    const was = this.count;
    this.count = count;
    return was === 0 ? this.say(key, count) : null;
  }

  private say(key: unknown, count: number): string | null {
    const note = themedNote(count);
    const obj = typeof key === 'object' && key !== null;
    if (!note || (obj ? this.said.has(key) : this.saidKeys.has(key))) return null;
    if (obj) this.said.add(key);
    else this.saidKeys.add(key);
    return note;
  }
}

/**
 * The overlay note's line for one part an edit carried along with the hull under it without being marked as an overlay
 * (core's ChangeEvent overlays.followed, pre-flight ruling R23): "<part> followed the hull.", and its two buttons, each
 * one setOverlay: Mark as overlay ('follow') and Never follow ('never'). Surface B Task 5.
 */
export function overlayNoteRow(name: string): { text: string; buttons: readonly { mode: 'follow' | 'never'; label: string; tip: string }[] } {
  const t = TEXT.surface.uv.overlay;
  return {
    text: t.followed(name),
    buttons: [
      { mode: 'follow', label: t.mark, tip: t.markTip },
      { mode: 'never', label: t.never, tip: t.neverTip },
    ],
  };
}

/** The parts an edit's change carried along unmarked (its overlays.followed), each once, in order; none for any other change. */
export function followedParts(e: { overlays?: { followed?: readonly number[] } } | null | undefined): number[] {
  return [...new Set(e?.overlays?.followed ?? [])];
}
