// SPDX-License-Identifier: MIT
// What View image shows for a texture row or a slot (UI follow-up Task 3): the stored picture of its slot (a piece of a
// shared sheet on its rectangle), the library texture the game shows there, the file of a texture not on the palette
// yet, or a reason there is none (the hull material, a texture with nothing stored).
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { slotImage, textureImage } from '../src/renderer/surface/image-source';
import { textureRows } from '../src/renderer/surface/texture-rows';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';

const quad = (x: number): api.Face => {
  const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [px / 2, py / 2], normal: [0, 0, 1], extra: new Uint8Array([0]) });
  const a = c(x, 0), b = c(x, 1), cc = c(x + 1, 1), d = c(x + 1, 0);
  return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
};

/** Plates (an image of its own on slot 2), a library floor on slot 3, a spare file not on the palette and a library texture not on it. */
function design() {
  const d0 = api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Mesh', { faces: [quad(0), quad(2)] })]).design;
  const doc = new api.DesignDocument(d0 as never);
  const png = encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(90));
  doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0] }], { png, name: 'Plates', repeats: true })));
  doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [1] }], { library: 12 })));
  doc.apply(api.commandOf(api.addTexture({ png, name: 'Spare', file: 'textures/spare.png' })));
  doc.apply(api.commandOf(api.addTexture({ library: 20 })));
  const d = doc.design as unknown as api.Design, c = doc.companion as unknown as api.Companion;
  const report = api.paletteReport(d, c);
  const row = (name: string) => textureRows(report, 'ft').find((r) => r.name === name)!;
  return { d, c, report, row, png };
}

describe('what View image shows', () => {
  it('a texture with a picture of its own shows the picture stored on its slot, with its size and depth', () => {
    const { d, c, report, row } = design();
    const src = textureImage(d, c, row('Plates'), report.slots);
    expect(src).toMatchObject({ kind: 'slot', rect: null, size: [16, 16], depth: 'one' });
    expect((src as { png: Uint8Array }).png).toEqual(d.palette[2]!.image);
  });

  it('a piece of a shared sheet opens on its rectangle of the sheet', () => {
    const { d, c, report, row } = design();
    const piece = { ...row('Plates'), rect: [4, 0, 8, 16] as const };
    expect(textureImage(d, c, piece, report.slots)).toMatchObject({ kind: 'slot', rect: [4, 0, 8, 16], size: [16, 16] });
  });

  it('a library texture shows the library texture the game draws there, at its full size', () => {
    const { d, c, report, row } = design();
    expect(textureImage(d, c, row('DirtHeavy'), report.slots)).toEqual({ kind: 'library', id: 12 });
    // Not on the palette yet: its source says which.
    expect(textureImage(d, c, { ...row('DirtHeavy'), slot: null, id: report.textures.at(-1)!.id }, report.slots)).toEqual({ kind: 'library', id: 20 });
  });

  it('a texture not on the palette yet shows its file', () => {
    const { d, c, report, row } = design();
    expect(row('Spare').slot).toBeNull();
    expect(textureImage(d, c, row('Spare'), report.slots)).toEqual({ kind: 'file', file: 'textures/spare.png' });
  });

  it('the hull material, and a texture with nothing to show, are grayed with a reason', () => {
    const { d, c, report, row } = design();
    expect(textureImage(d, c, row('Hull material'), report.slots)).toEqual({ kind: 'none', why: TEXT.surface.imageView.noImageMaterial });
    // A texture of a slot that holds no picture and has no file.
    const empty = textureImage(d, c, row('WallPipes'), report.slots);
    expect(empty).toEqual({ kind: 'none', why: TEXT.surface.imageView.noImageYet });
  });

  it('a slot shows its whole picture (a sheet whole), its library texture, or says why not', () => {
    const { d, report } = design();
    const slot = (n: number) => report.slots[n]!;
    expect(slotImage(d, slot(2))).toMatchObject({ kind: 'slot', rect: null, size: [16, 16], depth: 'one' });
    expect(slotImage(d, slot(3))).toEqual({ kind: 'library', id: 12 });
    // A free slot with nothing, and the hull material's slot: grayed.
    expect(slotImage(d, { ...slot(9), holds: 'free', size: null })).toEqual({ kind: 'none', why: TEXT.surface.imageView.noImageSlot });
    expect(slotImage(d, { ...slot(1), holds: 'material' })).toEqual({ kind: 'none', why: TEXT.surface.imageView.noImageMaterial });
  });
});
