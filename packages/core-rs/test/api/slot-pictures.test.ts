// SPDX-License-Identifier: MIT
// Freed, merged under another's picture, put on an atlas, unwrapped or written over, a slot's image stays with its texture, also where the ship came with
// no list. In place of a cargo case of build/pictures.rs: an atlas asks for the compressed size, and cargo's cases haven't got the game's compressor.
import { expect, it } from 'vitest';
import * as api from '../../src/api/index';
import { blocks, boxes, entryOf, onSlot, withPalette } from '../../../../tools/test/designs';
import { sha256 } from '../../../../tools/test/soh-file';

const [a, b] = [blocks(1, 32, 32).toPng(), blocks(2, 40, 24).toPng()];
const start = (): api.Design => onSlot(onSlot(withPalette(boxes(2), { 3: a, 4: b }), 1, 3), 2, 4);
type On = { design: api.Design; companion: api.Companion };
const after = (from: On, ...edits: api.Edit[]): On => {
  const doc = new api.DesignDocument(from.design as never, { companion: from.companion } as never);
  for (const e of edits) doc.apply(api.commandOf(e));
  return { design: doc.design as api.Design, companion: doc.companion as api.Companion };
};
const bare = (): On => ({ design: start(), companion: api.EMPTY_COMPANION });
/** The texture whose picture was `png` is in the list, without a slot, and its picture waits to be written as a file. */
function kept(s: On, png: Uint8Array, what: string): void {
  const l = entryOf(s.companion);
  const files = Object.entries((l as unknown as { unsaved?: Record<string, Uint8Array | string> }).unsaved ?? {});
  const t = l.textures.filter((x) => 'file' in x.source && !x.place);
  expect(t.length, what).toBeGreaterThan(0);
  const bytes = files.map(([, v]) => (typeof v === 'string' ? Buffer.from(v, 'base64') : v));
  expect(bytes.map((v) => sha256(v)), what).toContain(sha256(png));
}
const all = (part: number) => [{ part, faces: 'all' as const }];

it('a slot emptied by hand keeps the only copy of its picture', () => {
  const alone = after(bare(), api.deletePart(2));
  const [ia, ib] = api.surfaceOf(start(), api.EMPTY_COMPANION).textures.filter((t) => t.place && [3, 4].includes(t.place.slot)).map((t) => t.id) as [string, string];
  kept(after(alone, api.freeSlot(4)), b, 'free');
  kept(after(bare(), api.mergeSlots(4, 3, { usePicture: true })), b, 'merge');
  const atlas = after(bare(), api.atlasTextures({ textures: [ia, ib] }));
  kept(atlas, a, 'atlas');
  kept(atlas, b, 'atlas');
  kept(after(bare(), api.unwrap(all(2), { method: 'painting' } as never)), b, 'unwrap');
  kept(after(bare(), api.setPaletteSlot(4, { texLibId: 3, image: null, imageName: null } as never)), b, 'set');
  kept(after(bare(), api.autoUV(all(2), { tileFt: 4, material: 'library:MetalPlateSquares', slot: 4 } as never)), b, 'lay out');
  kept(after(alone, api.moveSlot(4, 1)), b, 'move');
});
