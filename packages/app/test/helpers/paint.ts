// SPDX-License-Identifier: MIT
// Small painted designs for the save, transport and recovery tests: a box whose picture is painted in two layers, and
// edits that paint on it as a brush will, by giving a layer a new picture.
import * as api from '@drydock-soh/core/api';
import type { DocumentHost } from '../../src/renderer/worker-host';
import { workerApi } from './worker-core';

/** A `w` x `h` picture of flat colors in 16 px blocks, other ones for another seed. */
export function picture(seed: number, w = 64, h = w): Uint8Array {
  const data = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) for (let x = 0; x < w; x++) {
    const c = (Math.floor(x / 16) + Math.floor(y / 16)) % 8;
    data.set([(seed * 37 + c * 29) % 256, (seed * 91 + c * 11) % 256, (200 + c * 7) % 256, 255], (y * w + x) * 4);
  }
  return rgba(w, h, data);
}

/** The PNG of RGBA pixels, byte for byte the layer file the worker writes for them. */
export function rgba(w: number, h: number, data: Uint8Array): Uint8Array {
  const tw = Math.ceil(w / 64), th = Math.ceil(h / 64);
  const tiles = Array.from({ length: tw * th }, (_, i) => {
    const t = new Uint8Array(64 * 64 * 4);
    const x0 = (i % tw) * 64, y0 = Math.floor(i / tw) * 64;
    for (let y = 0; y < Math.min(64, h - y0); y++) t.set(data.subarray(((y0 + y) * w + x0) * 4, ((y0 + y) * w + Math.min(w, x0 + 64)) * 4), y * 256);
    return t;
  });
  return workerApi.layerPng({ w, h, tiles });
}

/** A box on slot 2 with `picture(1)` on it, from a file, as a design never painted: its bytes and companion. */
export function plated(w = 64, h = w): { bytes: Uint8Array; text: string; source: Uint8Array } {
  const source = picture(1, w, h);
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Ship') as never);
  doc.apply(api.commandOf(api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 4, 4]) })));
  const part = doc.design.parts.at(-1)!.id;
  doc.apply(api.commandOf(api.applyTexture([{ part }] as never, { png: source, file: 'textures/plate.png', name: 'Plate' } as never)));
  return { bytes: doc.save(), text: api.writeCompanion(doc.companion as never), source };
}

export const entryOf = (h: Pick<DocumentHost, 'companion'>): NonNullable<api.Companion['surface']> => h.companion.surface!;
export const paintedOf = (h: Pick<DocumentHost, 'companion'>): api.SurfaceTexture => entryOf(h).textures.find((t) => 'stack' in t.source) ?? entryOf(h).textures.at(-1)!;
export const layersOf = (h: Pick<DocumentHost, 'companion'>): readonly api.PaintLayer[] => entryOf(h).stacks![(paintedOf(h).source as { stack: string }).stack]!.layers;
export const startLayers = (h: DocumentHost): Promise<unknown> => h.edit('Start layers', [api.startStack(paintedOf(h).id)]);
/** Gives layer `n` (1, the paint layer) the picture `png`: a stroke, as far as the host can tell. */
export const paint = (h: DocumentHost, png: Uint8Array, n = 1): Promise<unknown> => h.edit('Paint', [api.setLayerImage(paintedOf(h).id, layersOf(h)[n]!.id, png)]);
/** A layer's pixels as a PNG, or null while they aren't loaded. */
export const pixelsOf = (h: Pick<DocumentHost, 'companion'>, n = 1): Uint8Array | null => {
  const r = entryOf(h).pixels?.[layersOf(h)[n]!.file!];
  return r ? workerApi.layerPng(r) : null;
};
/** The sheet the design holds. */
export const sheetOf = (h: Pick<DocumentHost, 'companion' | 'design'>): Uint8Array => h.design.palette[paintedOf(h).place!.slot]!.image!;
