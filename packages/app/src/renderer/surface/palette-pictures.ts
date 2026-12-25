// SPDX-License-Identifier: MIT
// The palette as the Surface tab reads it: a row a slot, asked once a design, and a slot's picture (its PNG), asked for
// once a picture. A picture has a number (PaletteRow.image) that stays while the picture does, so a new design with the
// same pictures brings no bytes over, and whoever keeps something by the bytes themselves (a thumbnail's URL, a decoded
// texture) meets the same object again.
import * as api from '@drydock-soh/core/api';
import { onLost, type PaletteRow } from '@drydock-soh/core-rs';
import { questions } from '../../shared/questions';

const rowsOf = new WeakMap<object, readonly PaletteRow[]>();
/** By a picture's number. Whoever shows a picture holds its bytes; one nobody holds is asked for again. */
const pictures = new Map<number, WeakRef<Uint8Array>>();
/** The pictures of a design's slots, held as long as the design is. */
const heldBy = new WeakMap<object, Map<number, Uint8Array>>();
const gone = new FinalizationRegistry<number>((n) => {
  if (pictures.get(n)?.deref() === undefined) pictures.delete(n);
});
// A core started again numbers its pictures from the start.
onLost(() => pictures.clear());

/** The 15 slots' rows. */
export function paletteRows(d: api.Design): readonly PaletteRow[] {
  let rows = rowsOf.get(d);
  if (!rows) rowsOf.set(d, (rows = questions.paletteRows({ design: d, companion: api.EMPTY_COMPANION })));
  return rows;
}

/** Slot `slot`'s row, or undefined past the palette. */
export const paletteRow = (d: api.Design, slot: number): PaletteRow | undefined => paletteRows(d)[slot];

/** Whether slot `slot` holds a picture of its own. */
export const hasPicture = (d: api.Design, slot: number): boolean => (paletteRow(d, slot)?.image ?? 0) !== 0;

/** Slot `slot`'s stored picture; null for none. The same object for the same picture while anyone holds it. */
export function slotPicture(d: api.Design, slot: number): Uint8Array | null {
  const n = paletteRow(d, slot)?.image ?? 0;
  if (n === 0) return null;
  let png = pictures.get(n)?.deref();
  if (!png) {
    const got = questions.paletteImage({ design: d, companion: api.EMPTY_COMPANION }, slot);
    if (!got) return null;
    png = got;
    pictures.set(n, new WeakRef(png));
    gone.register(png, n);
  }
  (heldBy.get(d) ?? heldBy.set(d, new Map()).get(d)!).set(n, png);
  return png;
}
