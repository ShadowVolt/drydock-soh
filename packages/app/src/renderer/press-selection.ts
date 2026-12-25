// SPDX-License-Identifier: MIT
// A press in the 3D view, and a Shift+click anywhere, picks things on the ship or in a list. The browser would also stretch
// its text selection to the press, marking words elsewhere on the page. One listener for the whole page stops that: words
// are still picked by a drag on themselves.

export function keepsSelectionOut(doc: Document): void {
  doc.addEventListener(
    'mousedown',
    (e) => {
      const at = e.target as HTMLElement | null;
      // Fields keep their own selection, and Preview's chat is there to be copied from.
      if (!at?.closest || at.closest('input, textarea, select, [contenteditable], .preview-chat')) return;
      const view = at.closest('#view') !== null;
      if (!view && !e.shiftKey) return;
      // A press on a scroll bar is its own.
      if (at.clientWidth > 0 && (e.offsetX > at.clientWidth || e.offsetY > at.clientHeight)) return;
      e.preventDefault();
      if (!view) return;
      doc.getSelection()?.removeAllRanges();
      // A press on the picture itself takes the keys from a field, which the browser now leaves to us.
      if (at.tagName.toLowerCase() === 'canvas') (doc.activeElement as HTMLElement | null)?.blur();
    },
    true,
  );
}
