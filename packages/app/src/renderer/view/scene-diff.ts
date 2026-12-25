// SPDX-License-Identifier: MIT
// Whether two designs' palettes hold the same images, for a change whose record says the palette is another
// (ShipScene.applyChange). No DOM.
import type * as api from '@drydock-soh/core/api';

const sameBytes = (a: Uint8Array | null | undefined, b: Uint8Array | null | undefined): boolean =>
  a === b || (!!a && !!b && a.length === b.length && a.every((x, i) => x === b[i]));

/** Whether every palette slot holds the same image bytes in both. A design read again has every image as a new copy. */
export function sameImages(was: api.Design, now: api.Design): boolean {
  const [a, b] = [was.palette, now.palette];
  if (a === b) return true;
  const slots = Math.max(a.length, b.length);
  for (let i = 0; i < slots; i++) if (!sameBytes(a[i]?.image as Uint8Array | null | undefined, b[i]?.image as Uint8Array | null | undefined)) return false;
  return true;
}
