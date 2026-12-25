// SPDX-License-Identifier: MIT
// Surface B Task 5's test rig: the UV editor's rig design with face 0 of part A on a Picture (or a repeating Surface),
// and a host that keeps an undo history as the worker does: each edit a step, each amend the last step made again at
// the version its reply gave (stale once another step came after it).
import * as api from '@drydock-soh/core/api';
import { rigDesign, rigHost } from './uv-rig';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../../tools/test/png';

/** The rig design with part A's faces 0 and 1 on slot 4, a 256 px picture listed as texture tex-1 (repeating when `repeats`). */
/** `shared`: the picture placed as a piece of its sheet (a rect), not alone on its slot (the owner's R29 ruling). */
export function pictureRig(repeats = false, shared = false): ReturnType<typeof rigDesign> & { companion: api.Companion } {
  const base = rigDesign();
  const png = encodePng(256, 256, new Uint8Array(256 * 256 * 3).map((_, i) => (i * 37) % 251));
  // Faces 0 and 1 on the picture, each laid small inside it (its own corner of it); the rest stay on their library slot.
  const fs = api.facesOf(base.d, base.a);
  const inside = (f: number) => {
    const pts = fs[f]!.tris.flat().map((v) => v.uv);
    const lo = [0, 1].map((k) => Math.min(...pts.map((p) => p[k]!))), hi = [0, 1].map((k) => Math.max(...pts.map((p) => p[k]!)));
    const s = 0.35 / Math.max(hi[0]! - lo[0]!, hi[1]! - lo[1]!, 1e-9);
    return pts.map((p): [number, number] => [0.1 + f * 0.45 + (p[0]! - lo[0]!) * s, 0.1 + f * 0.45 + (p[1]! - lo[1]!) * s]);
  };
  const d = api.applyEdits(base.d, [
    api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'Sign' }),
    api.setFaceAttributes(base.a, [0, 1], { texIndex: 4 }),
    api.setUVs({ part: base.a, face: 0 }, inside(0)),
    api.setUVs({ part: base.a, face: 1 }, inside(1)),
  ]).design;
  const companion = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Sign', source: { slot: 4 }, depth: 32 as const, dither: false, repeats, place: { slot: 4, ...(shared ? { rect: [0, 0, 256, 256] } : {}) } }], pins: [0, 1], repeatSize: null } } as unknown as api.Companion;
  return { ...base, d, companion };
}

/** rigHost with an undo history: `steps` the labels on it, `amends` each amend's edits. */
export function steppedHost(d: api.Design, companion: api.Companion = api.EMPTY_COMPANION) {
  const h = rigHost(d, companion);
  const history: { label: string; before: { design: api.Design; companion: api.Companion } }[] = [];
  const amends: { version: number; label: string; edits: api.Edit[] }[] = [];
  let version = 0;
  const edit0 = h.edit.bind(h);
  const host = Object.assign(h, {
    lastVersion: null as number | null,
    history,
    amends,
    async edit(label: string, edits: readonly api.Edit[]) {
      const before = { design: h.design, companion: h.companion };
      const change = await edit0(label, edits);
      history.push({ label, before });
      host.lastVersion = ++version;
      return change;
    },
    async undo() {
      const top = history.pop();
      if (!top) return null;
      h.design = top.before.design;
      h.companion = top.before.companion;
      h.sent.pop();
      version++;
      return { kind: 'design' } as api.ChangeEvent;
    },
    async amend(v: number, label: string, edits: readonly api.Edit[]) {
      if (v !== version || !history.length) return 'stale' as const;
      amends.push({ version: v, label, edits: [...edits] });
      const top = history.pop()!;
      h.design = top.before.design;
      h.companion = top.before.companion;
      h.sent.pop();
      const change = await host.edit(label, edits);
      return change;
    },
  });
  // The version an amend is taken at now: the last step's, or null with none (a live getter, as the page's host has).
  Object.defineProperty(host, 'lastStepVersion', { get: () => (history.length ? version : null) });
  return host as typeof host & { readonly lastStepVersion: number | null };
}

/** An edit's op and arguments. */
export const opOf = (e: api.Edit): { op: string; args: unknown[] } => e as unknown as { op: string; args: unknown[] };
