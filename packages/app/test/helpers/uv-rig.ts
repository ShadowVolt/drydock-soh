// SPDX-License-Identifier: MIT
// The UV editor's test rig (Surface B Task 4): a design of two Mesh parts and a sliding door, a host that records its
// edits and answers uvIslands as the worker does, edit mode's pick as a stand-in, and a window context round them. No
// WebGL: the canvas draws with a renderer that counts its draws, on a schedule the test runs by hand.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { KEYMAP } from '../../src/shared/keys';
import { ActionRegistry } from '../../src/renderer/actions/registry';
import { Selection } from '../../src/renderer/view/picking';
import { FakeEl } from './fake-dom';
import { ChosenTexture } from '../../src/renderer/surface/chosen-texture';
import { OpenTexture } from '../../src/renderer/surface/open-texture';
import type { SheetsDeps } from '../../src/renderer/surface/sheets/form';
import type { CanvasRenderer } from '../../src/renderer/surface/uv-canvas';
import { uvFigures } from '../../src/worker/doc-server';

/** A box of faces laid By Facing at 2 ft, so each part's faces carry real UVs. */
export function rigDesign(): { d: api.Design; a: number; b: number; door: number } {
  let d = api.applyEdits(api.newDesign('spacecraft', 'Rig'), [
    api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 2, 1]) }),
    api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [12, 2, 2]) }),
    api.addPartOfType('Mesh', { faces: api.box([30, 0, 0], [31, 4, 7]) }),
  ]).design;
  const [a, b, c] = d.parts.slice(-3).map((p) => p.id) as [number, number, number];
  d = api.applyEdits(d, [api.unwrap([{ part: a }, { part: b }], { method: 'facing', sizeFt: 2 }), api.makeDoor([c], { motion: { kind: 'slide', direction: 'left', distanceFt: 3 }, states: true } as never)]).design;
  const door = d.parts.find((p) => (p as { kind?: string }).kind === 'state')!.id;
  return { d, a, b, door };
}

/** A renderer that draws nothing and counts its draws. */
export class CountingRenderer implements CanvasRenderer {
  readonly domElement = new FakeEl('canvas') as unknown as HTMLElement;
  renders = 0;
  disposed = false;
  setSize(): void {}
  render(): void {
    this.renders++;
  }
  dispose(): void {
    this.disposed = true;
  }
}

/** A schedule run by hand: flush() runs what is waiting. */
export function manualSchedule(): { schedule: (fn: () => void) => void; flush: () => number } {
  const q: (() => void)[] = [];
  return {
    schedule: (fn) => void q.push(fn),
    flush: () => {
      const n = q.length;
      for (const fn of q.splice(0)) fn();
      return n;
    },
  };
}

/** Edit mode as the face pick sees it: open on `part` in faces mode, its pick a list. */
export function fakeEdit(part: number | null) {
  const fns = new Set<() => void>();
  const pickFns = new Set<() => void>();
  const sel = {
    mode: 'faces',
    picked: [] as number[],
    setMany(is: readonly number[], how: 'replace' | 'add' | 'remove') {
      const s = new Set(how === 'replace' ? [] : sel.picked);
      for (const i of is) (how === 'remove' ? s.delete(i) : s.add(i));
      sel.picked = [...s].sort((x, y) => x - y);
      for (const fn of [...pickFns]) fn();
    },
    elementsAs: () => ({ faces: sel.picked }) as unknown as api.MeshElements,
    onChange: (fn: () => void) => (pickFns.add(fn), () => void pickFns.delete(fn)),
  };
  const e = {
    on: part !== null,
    part,
    selection: part === null ? null : sel,
    onChange: (fn: () => void) => (fns.add(fn), () => void fns.delete(fn)),
    facePick: null as unknown,
    sel,
  };
  return e;
}

/** A companion whose one texture, tex-1, sits on slot 0 (where the rig's faces are): the row the editor follows. */
export const ROW_COMPANION = { ...api.EMPTY_COMPANION, surface: { textures: [{ id: 'tex-1', name: 'Hull', source: { slot: 0 }, depth: 32 as const, dither: false, repeats: true, place: { slot: 0 } }], pins: [], repeatSize: null } } as unknown as api.Companion;
/** The editor's options for that row picked. */
export const ROW_PICKED = { chosen: () => 'tex-1' as string | null, onChosen: () => () => undefined };

/** The open texture and what the sheet commands ask of the page, over `host`, as surface-tools.ts gives them to the editor. `id`: the texture that is open. */
export function rigOpen(host: ReturnType<typeof rigHost>, id: string | null = 'tex-1', o: Partial<SheetsDeps> = {}): { open: OpenTexture; sheets: SheetsDeps; texture: ChosenTexture } {
  const texture = new ChosenTexture(() => host as never);
  const open = new OpenTexture({ host: () => host as never, texture, failed: () => undefined });
  texture.set(id);
  const sheets: SheetsDeps = {
    host: () => host as never, chosen: () => texture.now, choose: (x) => texture.set(x), status: () => undefined, units: () => 'm', faces: () => [], sources: async () => ({}), ask: async () => 0,
    commit: async (label, edits) => (await host.edit(label, edits), true),
    ...o,
  };
  return { open, sheets, texture };
}

/** A host over `d`: each edit recorded (and applied, as the worker would), uvIslands answered as the worker answers, trimUse with `use` (refused while it is null). */
export function rigHost(d: api.Design, companion: api.Companion = ROW_COMPANION) {
  const sent: { label: string; edits: api.Edit[] }[] = [];
  const fns = new Set<() => void>();
  const h = {
    design: d,
    companion,
    mark: 'm1',
    sent,
    asked: [] as { faces: readonly api.UvSelection[]; layer: api.UvLayer }[],
    use: null as api.TrimUse | null,
    async trimUse(_texture: string) {
      return h.use ? { ok: true as const, use: h.use } : { ok: false as const, refused: 'no answer is set' };
    },
    async edit(label: string, edits: readonly api.Edit[]) {
      sent.push({ label, edits: [...edits] });
      const doc = new api.DesignDocument(h.design as never, { companion: h.companion as never });
      const change = doc.apply(edits.length === 1 ? api.commandOf(edits[0]!) : api.commandOfEdits(edits, label));
      h.design = doc.design as api.Design;
      h.companion = doc.companion as api.Companion;
      h.mark = `m${sent.length + 1}`;
      for (const fn of [...fns]) fn();
      return change as api.ChangeEvent;
    },
    onChange: (fn: () => void) => (fns.add(fn), () => void fns.delete(fn)),
    async uvIslands(faces: readonly api.UvSelection[], layer: api.UvLayer) {
      h.asked.push({ faces, layer });
      const islands = api.uvIslands(h.design, h.companion, faces, layer) as api.Island[];
      return { ok: true as const, islands, ...uvFigures(h.design, layer, islands, api.paletteReport(h.design, h.companion)) };
    },
    async libraryTexture() {
      return { ok: false as const, reason: 'stale' as const };
    },
  };
  return h;
}

/** A window context round `host`, with edit mode `edit`. */
export function rigCtx(host: ReturnType<typeof rigHost>, edit: ReturnType<typeof fakeEdit>, o: { frame?: (e: number) => THREE.Texture | null } = {}) {
  const said: string[] = [];
  const selection = new Selection();
  const draws = new Set<() => void>();
  const overlays = new THREE.Group();
  let invalidated = 0;
  const actions = new ActionRegistry({ status: (t) => void said.push(t), busy: () => false });
  const ctx = {
    session: { host, onState: () => () => undefined },
    selection,
    status: (t: string) => void said.push(t),
    keymap: () => KEYMAP,
    emulate: () => false,
    actions,
    view: {
      edit,
      mode: edit.on ? 'edit' : 'object',
      scene: { overlays },
      viewport: { invalidate: () => void invalidated++ },
      onDraw: (fn: () => void) => (draws.add(fn), () => void draws.delete(fn)),
    },
    effects: { frame: o.frame ?? (() => null) },
  };
  return { ctx: ctx as never, said, selection, overlays, drawView: () => [...draws].forEach((fn) => fn()), invalidated: () => invalidated };
}
