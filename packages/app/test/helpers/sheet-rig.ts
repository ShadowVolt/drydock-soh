// SPDX-License-Identifier: MIT
// The pane on a trim sheet, for its tests: uv-rig.ts's design with a picture of 64 x 256 px on slot 4, which six faces of its two
// Mesh parts show, and the core's answer on it by hand (trim-use.ts) in those parts' numbers. Edits are kept, not made, unless
// `edits` says so.
import * as api from '@drydock-soh/core/api';
import { SurfaceFacePick } from '../../src/renderer/surface/face-pick';
import type { SheetsDeps } from '../../src/renderer/surface/sheets/form';
import { bandsOf } from '../../src/renderer/surface/use-faces';
import { UvEditor, type UvEditorOptions } from '../../src/renderer/surface/uv-editor';
import { FakeEl } from './fake-dom';
import { sampleUse } from './trim-use';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigDesign, rigHost, rigOpen } from './uv-rig';
// Test-only deep import: a small PNG for the palette slot.
import { encodePng } from '../../../../tools/test/png';

export const tick = (): Promise<void> => new Promise((res) => setTimeout(res, 0));

export interface SheetRigOptions {
  /** The strips stand in the design's notes; else they are found. */
  notes?: boolean;
  /** The strips in the notes, made from the sample's. */
  strips?: (b: api.TrimBandsInput) => api.TrimBandsInput;
  /** What the core answers in place of the sample; null: nothing yet, or a refusal. */
  use?: ((u: api.TrimUse) => api.TrimUse) | null;
  /** Edits change the design, as in the app. */
  edits?: boolean;
  /** The UVs of part a's face 0. */
  uvs?: readonly (readonly [number, number])[];
  /** The texture that is open; tex-1, the sheet, when left out. */
  open?: string | null;
  /** Size of the pane under its rows. */
  size?: readonly [number, number];
  editor?: Partial<UvEditorOptions>;
  sheets?: Partial<SheetsDeps>;
}

/** Textures: tex-1 "trim.png" is the sheet, tex-2 "Hull" slot 0's. Faces 5 of parts a and b show slot 7, which no texture of the list is on. */
export async function sheetRig(o: SheetRigOptions = {}) {
  const r = rigDesign();
  const png = encodePng(64, 256, new Uint8Array(64 * 256 * 3).fill(120));
  const d = api.applyEdits(r.d, [
    api.setPaletteSlot(4, { texLibId: 0, image: png, imageName: 'trim' }),
    api.setFaceAttributes(r.a, [0, 1, 2], { texIndex: 4 }),
    api.setFaceAttributes(r.b, [0, 1, 2], { texIndex: 4 }),
    api.setFaceAttributes(r.a, [5], { texIndex: 7 }),
    ...(o.uvs ? [api.setUVs({ part: r.a, face: 0 }, api.facesOf(r.d, r.a)[0]!.tris.flat().map((_, k): [number, number] => [...o.uvs![k % o.uvs!.length]!] as [number, number]))] : []),
  ]).design;
  const sample = sampleUse(o.notes ? { from: 'notes' } : {});
  // The sample's parts 1, 2 and 3 are the rig's a, b and door.
  const rows = Int32Array.from(sample.storedRows);
  for (let i = 0; i < rows.length; i += 4) rows[i] = [r.a, r.b, r.door][rows[i]! - 1]!;
  const mine = { ...sample, storedRows: rows };
  const tex = (id: string, name: string, slot: number, trim?: unknown) => ({ id, name, source: { slot }, depth: 32 as const, dither: false, repeats: true, place: { slot }, ...(trim ? { trim } : {}) });
  const companion = { ...api.EMPTY_COMPANION, surface: { textures: [tex('tex-1', 'trim.png', 4, o.notes ? (o.strips ?? ((b) => b))(bandsOf(sample)) : undefined), tex('tex-2', 'Hull', 0)], pins: [], repeatSize: null } } as unknown as api.Companion;
  const host = rigHost(d, companion);
  host.use = o.use === null ? null : (o.use?.(mine) ?? mine);
  const edit = fakeEdit(r.a);
  const w = rigCtx(host, edit);
  const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => w.selection.ids, ctrl: () => false, status: () => undefined });
  const s = manualSchedule();
  const sent: { label: string; edits: readonly api.Edit[] }[] = [];
  const { open, sheets, texture } = rigOpen(host, o.open === undefined ? 'tex-1' : o.open, {
    faces: () => pick.faces(),
    pick: (faces) => pick.set(faces),
    picture: () => ({ url: 'blob:trim', size: [64, 256], rect: null }),
    commit: async (label, edits) => {
      sent.push({ label, edits });
      if (o.edits) await host.edit(label, edits);
      return true;
    },
    ...o.sheets,
  });
  // As surface-tools.ts has it: the open texture hears of a step before the editor, which is made after this.
  host.onChange(() => open.stepped());
  const el = new FakeEl('div');
  const ed = new UvEditor(w.ctx, el as never, pick, {
    renderer: () => new CountingRenderer(), schedule: s.schedule, chosen: () => texture.now, onChosen: (fn) => texture.onChange(fn), open, sheets, faces: () => pick.faces(),
    commands: { unwrap: () => undefined, seams: () => undefined, pack: () => undefined }, saveLayout: () => undefined, ...o.editor,
  });
  ed.resized(...(o.size ?? [1000, 600]));
  await tick();
  s.flush();
  const area = el.querySelector('.uv-area')!;
  const ev = (px: readonly [number, number], x: Record<string, unknown> = {}) => ({ button: 0, buttons: 1, pointerId: 1, clientX: px[0], clientY: px[1], shiftKey: false, ctrlKey: false, metaKey: false, altKey: false, ...x });
  return {
    ...r, d, host, edit, w, pick, open, sheets, texture, ed, el, area, sent, flush: s.flush,
    /** Row `id` of the strips ('pieces' for that of the pieces), and all of them from the top. */
    row: (id: string) => el.querySelector('.strip-body')!.querySelector(`.strip-row[data-strip="${id}"]`),
    rows: () => el.querySelectorAll('.strip-row').map((x) => x.dataset.strip),
    /** The pointer over the pane at `px`, with no button down; and a click there. */
    over: (px: readonly [number, number]) => area.fire('pointermove', ev(px, { buttons: 0 })),
    click: (px: readonly [number, number]) => (area.fire('pointerdown', ev(px)), area.fire('pointerup', ev(px, { buttons: 0 }))),
    /** Where px `x`, `y` of the sheet stands in the pane. */
    at: (x: number, y: number) => ed.uvCanvas.toPx([x / 64, 1 - y / 256]),
    pickFaces: async (faces: readonly api.UvSelection[]) => {
      pick.set(faces);
      await tick();
      s.flush();
    },
  };
}

/** A key press, as the page hands it on. */
export const key = (code: string, target: unknown = null) => ({ code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, repeat: false, target, preventDefault: () => undefined, stopPropagation: () => undefined }) as never;
