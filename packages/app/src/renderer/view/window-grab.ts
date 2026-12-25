// SPDX-License-Identifier: MIT
// The window taking the pointer (and keys) for a while, in the capture phase, as a move, turn or resize and a drag the
// select button started do: the listeners go on together and come off together.

/** Puts each of `on`'s listeners on the window in the capture phase; the answer takes them all off again. */
export function grabWindow(on: Readonly<Record<string, (e: Event) => void>>): () => void {
  const opts = { capture: true };
  const pairs = Object.entries(on);
  for (const [type, fn] of pairs) window.addEventListener(type, fn, opts);
  return () => {
    for (const [type, fn] of pairs) window.removeEventListener(type, fn, opts);
  };
}

/**
 * Whether a press on `target` goes past a session's grab to the page: a control marked data-passes-grab (the header's
 * display toggles), which acts on the view's drawing only, so a move, turn or resize goes on through it.
 */
export function passesGrab(target: EventTarget | null): boolean {
  const t = target as { closest?: (sel: string) => unknown } | null;
  return typeof t?.closest === 'function' && t.closest('[data-passes-grab]') !== null;
}

/**
 * Swallows the click and context menu that follow the press which ended a session: they are not for the page.
 * `released`: the button is already up (a handle drag ends on its release), so they come now and the wait starts at
 * once. It stops at the next press, or 100 ms after the release; the answer stops it at once (calling it again does
 * nothing).
 */
export function swallowClicks(released: boolean): () => void {
  const eat = (e: Event): void => {
    e.preventDefault();
    e.stopPropagation();
  };
  const opts = { capture: true };
  const types = ['click', 'auxclick', 'contextmenu'];
  for (const t of types) window.addEventListener(t, eat, opts);
  // They arrive right after the release; the timer covers a press that never gets a click (it was dragged away).
  let timer: ReturnType<typeof setTimeout> | undefined;
  const arm = (): void => {
    window.removeEventListener('pointerup', arm, opts);
    timer = setTimeout(done, 100);
  };
  const done = (): void => {
    for (const t of types) window.removeEventListener(t, eat, opts);
    window.removeEventListener('pointerup', arm, opts);
    window.removeEventListener('pointerdown', done, opts);
    clearTimeout(timer);
  };
  if (released) arm();
  else window.addEventListener('pointerup', arm, opts);
  window.addEventListener('pointerdown', done, opts);
  return done;
}

/** Holds the swallower of the last session's trailing click: a new one stops the old. */
export class ClickSwallower {
  private stopNow: () => void = () => undefined;
  /** The click and context menu that follow the press which ended a session are not for the page (swallowClicks). */
  rest(released = false): void {
    this.stop();
    this.stopNow = swallowClicks(released);
  }
  stop(): void {
    this.stopNow();
  }
}
