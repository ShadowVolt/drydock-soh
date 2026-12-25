// SPDX-License-Identifier: MIT
// Symmetry for rooms: what is pulled on one side of the ship is made on the other too and stays its twin. It is the switch over the view (model/model-workspace.ts), which
// is a part's while one is picked and the rooms' while none is. Kept while the window is open; nothing of it is saved, since a twin remembers by itself that it is one.
let on = false;
const listeners = new Set<() => void>();

export const bothSides = (): boolean => on;
export function setBothSides(to: boolean): void {
  if (to === on) return;
  on = to;
  for (const fn of [...listeners]) fn();
}
export function onBothSides(fn: () => void): () => void {
  listeners.add(fn);
  return () => void listeners.delete(fn);
}
