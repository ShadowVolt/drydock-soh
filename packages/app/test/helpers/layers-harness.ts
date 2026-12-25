// SPDX-License-Identifier: MIT
// A real core document behind the stand-ins of the Surface tab's layered textures (Surface C Task 18B): edits go through
// core as they do through the worker, one undo step each, so a test sees what the screen would. The
// designs are tools/test/designs.ts's.
import * as api from '@drydock-soh/core/api';
import { Image } from '../../../../tools/test/image';
import { addMesh, blank, blocks, boxes, entryOf, flats, onSlot, panel, pictured, QUAD_UV, stackIn, withPalette, withUVsFrom } from '../../../../tools/test/designs';

export interface LayeredHost {
  readonly design: api.Design;
  readonly companion: api.Companion;
  /** The labels of the steps made since the start, newest last. */
  readonly steps: string[];
  onChange(fn: () => void): () => void;
  /** The change, with core's notes, as the worker's reply gives it. */
  edit(label: string, edits: readonly api.Edit[]): Promise<api.ChangeEvent | null>;
  undo(): Promise<void>;
}

export interface LayeredDoc {
  host: LayeredHost;
  doc: api.DesignDocument;
}

/**
 * Texture tex-3 on slot 2: a picture `w` x `h` laid on two quads, painted in layers from the start unless `plain`. With
 * `rect`, tex-3 is that piece of the sheet `sheet` (128 x 64 by default) instead, the quad lying on it.
 */
export function layeredDoc(o: { w?: number; h?: number; plain?: boolean; rect?: readonly [number, number, number, number]; sheet?: Image } = {}): LayeredDoc {
  const [w, h] = [o.w ?? 300, o.h ?? 200];
  let p: { d: never; c: never };
  if (o.rect) {
    const faces = withUVsFrom(flats([0, 0, 1, 1]), (q) => [0.05 + q[0] * 0.4, 0.1 + q[1] * 0.8]);
    const { d, id } = addMesh(blank(), faces);
    p = pictured(onSlot(d, id, 2), o.sheet ?? blocks(2, 128, 64), o.rect) as never;
  } else p = panel(blocks(1, w, h)) as never;
  const doc = new api.DesignDocument(p.d, { companion: p.c });
  if (!o.plain) doc.apply(api.commandOfEdits([api.startStack('tex-3', {})], 'Start layers') as never);
  return hostOver(doc);
}

/** The page's host over core's document `doc`. */
function hostOver(doc: api.DesignDocument): LayeredDoc {
  const fns = new Set<() => void>();
  const steps: string[] = [];
  const host: LayeredHost = {
    get design() {
      return doc.design as unknown as api.Design;
    },
    get companion() {
      return doc.companion as unknown as api.Companion;
    },
    steps,
    onChange: (fn) => (fns.add(fn), () => void fns.delete(fn)),
    async edit(label, edits) {
      const was = [doc.design, doc.companion];
      const change = doc.apply(api.commandOfEdits(edits, label) as never) as unknown as api.ChangeEvent;
      if (doc.design !== was[0] || doc.companion !== was[1]) {
        steps.push(label);
        for (const fn of [...fns]) fn();
      }
      return change;
    },
    async undo() {
      doc.undo();
      steps.pop();
      for (const fn of [...fns]) fn();
    },
  };
  return { host, doc };
}

/** `n` pictures, each on a slot of its own (or on one shared sheet with `pack`) and painted in layers: a host whose sheets can all be behind at once. */
export function manyLayered(n: number, pack = false): LayeredDoc {
  const pics = Array.from({ length: n }, (_, k) => blocks(k + 1, 40 + k * 4, 40));
  let d = withPalette(boxes(1), Object.fromEntries(pics.map((im, k) => [2 + k, im.toPng()])));
  pics.forEach((_, f) => {
    d = api.applyEdit(d as never, api.setUVs({ part: 1, face: f }, QUAD_UV as never)).design as never;
    d = onSlot(d, 1, 2 + f, [f]);
  });
  const textures = pics.map((_, k) => ({ id: `tex-${k + 1}`, name: `pic ${k + 1}`, source: { file: `textures/p${k + 1}.png` }, depth: 'auto' as const, dither: false, repeats: false, place: { slot: 2 + k } }));
  const sources = Object.fromEntries(pics.map((im, k) => [`tex-${k + 1}`, im.toPng()]));
  const doc = new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, surface: { textures, pins: [0, 1], repeatSize: null } } as never });
  for (const t of textures) doc.apply(api.commandOfEdits([api.startStack(t.id, { sources })], 'Start') as never);
  if (pack) doc.apply(api.commandOfEdits([api.packPalette({ sources })], 'Pack') as never);
  return hostOver(doc);
}

export const stackOfDoc = (h: { companion: api.Companion }): api.PaintStack => stackIn(h.companion as never) as unknown as api.PaintStack;
export const entryOfDoc = (h: { companion: api.Companion }): ReturnType<typeof entryOf> => entryOf(h.companion as never);

/** A PNG of `w` x `h` for an image layer: seeded blocks with some see-through, or `fill` over all of it. */
export function pictureBytes(w: number, h: number, seed = 5, fill?: readonly [number, number, number, number]): Uint8Array {
  const img = fill ? new Image(w, h).fill(fill as never) : blocks(seed, w, h, 6, 7, true);
  return img.toPng();
}
