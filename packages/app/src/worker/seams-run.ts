// SPDX-License-Identifier: MIT
// The seams of a very large part, for the view's UV displays, in a thread of their own (doc-worker.ts): the core finds a
// mesh's seams in one call that can't be interrupted, about 10 ms for each thousand triangles, and the document worker
// answers nothing meanwhile. No Node APIs in this file.
import * as api from '@drydock-soh/core/api';
import { designFrom } from '../shared/design-bytes';
import { op, questions, type RustDocument } from '@drydock-soh/core-rs';
import type { UvDisplayItem, UvDisplayUnit } from '../shared/uv-display';

/** A part of more triangles than this has its seams found in that thread: up to it the wait is shorter than what sending the design there takes. */
export const SEAMS_HERE = 12_000;

/** The design's file and its companion's text (which seams are marked), and what is asked of them: seams alone. */
export interface SeamsAsk {
  readonly bytes: Uint8Array;
  readonly companionText: string;
  readonly items: readonly UvDisplayItem[];
}
export type SeamsAnswer = { readonly ok: true; readonly items: readonly (readonly UvDisplayUnit[])[] } | { readonly ok: false; readonly refused: string };

/** The items whose seams are found apart: those of a part too large, that ask for them. */
export function largeSeams(doc: RustDocument, items: readonly UvDisplayItem[]): ReadonlySet<UvDisplayItem> {
  const large = ({ part, faces }: api.UvSelection): boolean => {
    if (Array.isArray(faces) && faces.length <= SEAMS_HERE / 2) return false;
    try {
      return op('tools.shape', { on: doc.handle, part }).triangles > SEAMS_HERE;
    } catch {
      return false; // no such part: the answer says so
    }
  };
  return new Set(items.filter((i) => i.seams && large(i.sel)));
}

/** That thread's work. */
export function seamsApart(ask: SeamsAsk): SeamsAnswer {
  try {
    const on = { design: designFrom(ask.bytes), companion: api.readCompanion(ask.companionText).companion };
    return { ok: true, items: questions.uvDisplay(on as never, ask.items) as readonly (readonly UvDisplayUnit[])[] };
  } catch (e) {
    return { ok: false, refused: (e instanceof Error ? e.message : String(e)) || 'unknown error' };
  }
}
