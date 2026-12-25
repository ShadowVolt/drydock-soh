// SPDX-License-Identifier: MIT
// The rule for the problem markers and tool.cancel (Esc by default), without the DOM: the view pane asks it when the
// key runs.

/**
 * Whether tool.cancel clears the problem markers: with markers shown, outside a text field and a move, turn or
 * resize. While a box is drawn or B's box waits (`boxing`), the key cancels that first and the markers stay.
 */
export function escapeClearsMarkers(k: { markers: number; inField: boolean; transforming: boolean; boxing: boolean }): boolean {
  return k.markers > 0 && !k.inField && !k.transforming && !k.boxing;
}
