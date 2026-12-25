// SPDX-License-Identifier: MIT
// The import preview (Surface A Task 5): the depth preselected from core's preview (indexed, or 1-bit for a two-tone
// image whose change doesn't show: Task 2's ruling), the full color suggestion only when indexed color would show, and
// Add sending the choices as one edit (onto the selection, or into the texture list).
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { depthChoices, importEdit, preselectedDepth, previewLines, suggestionText } from '../src/renderer/surface/import-preview';

/** A preview as core gives it, with the fields the dialog reads. */
function preview(o: Partial<api.ImagePreview> = {}): api.ImagePreview {
  return {
    png: new Uint8Array(8), size: { from: [64, 32], to: [64, 32] }, colours: { before: 3, after: 3 }, error: { mean: 0, worst: 0 }, visible: false,
    smoothGradients: false, decodedBytes: 2048, pngBytes: 120, compressedBytes: 140, twoTone: false, kind: 'picture', defaultDepth: 8, suggestFull: null, notes: [],
    ...o,
  };
}

describe('the import preview', () => {
  it('indexed is preselected, two-tone when the image is two-tone', () => {
    expect(preselectedDepth(preview())).toBe(8);
    // Two-tone and the 1-bit change doesn't show: Two colors is preselected.
    expect(preselectedDepth(preview({ twoTone: true, defaultDepth: 1 }))).toBe(1);
    // Two-tone lettering whose 1-bit change would show stays indexed (Task 2's ruling), with Two colors offered.
    expect(preselectedDepth(preview({ twoTone: true, defaultDepth: 8 }))).toBe(8);
    expect(depthChoices(preview({ twoTone: true })).map((c) => c.depth)).toEqual([1, 8, 32]);
    expect(depthChoices(preview()).map((c) => c.label)).toEqual([TEXT.surface.import.depthNames.indexed, TEXT.surface.import.depthNames.full]);
  });

  it('the full color suggestion shows only when visible', () => {
    expect(suggestionText(preview())).toBeNull();
    const shows = preview({ visible: true, error: { mean: 3, worst: 19 }, suggestFull: { colours: 131_072, worst: 19, note: 'core' } });
    expect(suggestionText(shows)).toBe(TEXT.surface.import.suggestFull('131 072'.replace(' ', String.fromCharCode(0x2009)), '19'));
    expect(previewLines(shows)).toContain(TEXT.surface.import.changeShows);
    expect(previewLines(preview())).toContain(TEXT.surface.import.sizeOk);
    // Colors change, too little to see: said beside the figure.
    expect(previewLines(preview({ error: { mean: 0.2, worst: 2 } }))).toContain(TEXT.surface.import.sizeOk);
    expect(previewLines(shows)).not.toContain(TEXT.surface.import.sizeOk);
  });

  it('Add sends the choices', () => {
    const img = { png: Uint8Array.of(0x89, 0x50), file: 'textures/sign.png', original: 'textures/sign.jpg', name: 'sign' };
    // Nothing picked: the texture joins the list with the depth, dither and kind chosen.
    const add = importEdit({ depth: 32, dither: true, repeats: false }, img, []);
    expect(add.op).toBe('addTexture');
    expect(add.args).toEqual([{ png: img.png, file: img.file, original: img.original, name: 'sign' }, { depth: 32, dither: true, repeats: false }]);
    // Faces picked: one applyTexture puts it on them at that depth, with the sources; a Picture takes no repeat size.
    const faces = [{ part: 3, faces: 'all' as const, state: 'all' as const }];
    const on = importEdit({ depth: 1, dither: false, repeats: false }, img, faces, { size: 2, sources: { 'tex-1': img.png } });
    expect(on.op).toBe('applyTexture');
    expect(on.args[0]).toEqual(faces);
    // The JPEG's original goes with it, so the list names it and Save As copies it.
    expect(on.args[1]).toEqual({ png: img.png, name: 'sign', file: img.file, original: img.original, repeats: false, depth: 1, dither: false });
    expect(on.args[2]).toEqual({ sources: { 'tex-1': img.png } });
    // A Surface takes the repeat size.
    expect(importEdit({ depth: 8, dither: false, repeats: true }, img, faces, { size: 2 }).args[2]).toEqual({ size: 2 });
    expect(importEdit({ depth: 8, dither: false, repeats: true }, img, faces, { size: 2, projection: 'repeat' }).args[2]).toEqual({ size: 2, projection: 'repeat' });
  });
});
