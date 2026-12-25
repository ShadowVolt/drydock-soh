// SPDX-License-Identifier: MIT
// The small in-place DOM helpers the Systems and Launch tabs share: make an element, and make a parent
// hold exactly the wanted children while touching only what differs. A panel that follows a changing design updates
// through these, so a field or button the user is in keeps its focus, its caret and its pointer.

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls?: string, text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

/**
 * Makes `parent` hold exactly `wanted`, in that order, touching only what differs: a node already in its place isn't
 * removed or moved (a removed or moved node loses keyboard focus, a pointer drag and a caret), and what is no longer wanted goes.
 */
export function syncChildren(parent: HTMLElement, wanted: readonly HTMLElement[]): void {
  const keep = new Set<Element>(wanted);
  for (const c of Array.from(parent.children)) if (!keep.has(c)) c.remove();
  wanted.forEach((w, i) => {
    if (parent.children[i] !== w) parent.insertBefore(w, parent.children[i] ?? null);
  });
}

/** Sets an element's text only when it differs, so a node the user is selecting in isn't rewritten for nothing. */
export function setText(e: HTMLElement, text: string): void {
  if (e.textContent !== text) e.textContent = text;
}

/** A PNG as a data URL (in chunks, so a large picture can't overflow the call stack). */
export function pngDataUrl(png: Uint8Array): string {
  let s = '';
  for (let i = 0; i < png.length; i += 0x8000) s += String.fromCharCode(...png.subarray(i, i + 0x8000));
  return `data:image/png;base64,${btoa(s)}`;
}
