// SPDX-License-Identifier: MIT
// Another design opened in the window while the Surface tab stays mounted. Texture ids are tex-N and part ids small
// numbers in every design, so whatever the tab holds by id (the open picture, the picked row, the eyedropper's
// reading, the fades, menus, an answer still on its way) must not reach the new design, where the same id is another thing.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { ToolSlot } from '../src/renderer/frame/tool-slot';
import { FinishPanel } from '../src/renderer/surface/finish-panel';
import { rememberedRow } from '../src/renderer/surface/chosen-texture';
import { TEXTURE_DRAG } from '../src/renderer/surface/palette-panel';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { Selection } from '../src/renderer/view/picking';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';

const frame = new FakeEl('div');
vi.mock('../src/renderer/model/model-workspace', async (load) => ({
  ...(await load<typeof import('../src/renderer/model/model-workspace')>()),
  viewFrame: () => frame,
  splitter: () => new FakeEl('div'),
  frameStrips: () => null,
}));
vi.mock('../src/renderer/view/item-panel', () => ({
  ItemPanel: class {
    element = new FakeEl('section');
    dispose(): void {}
  },
}));

const quad = (x: number): api.Face => {
  const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [px / 2, py / 2], normal: [0, 0, 1], extra: new Uint8Array([0]) });
  const a = c(x, 0), b = c(x, 1), cc = c(x + 1, 1), d = c(x + 1, 0);
  return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
};
const png = (v: number): Uint8Array => encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(v));
const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 5));

/** A host over a design named `name`: its list holds a picture on the part and a spare picture with a file, each named after the design. */
function host(name: string, v: number) {
  const doc = new api.DesignDocument(api.applyEdits(api.newDesign('spacecraft', name), [api.addPartOfType('Mesh', { faces: [quad(0), quad(2)] })]).design as never);
  doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0] }], { png: png(v), name: `${name} plates`, repeats: true })));
  doc.apply(api.commandOf(api.addTexture({ png: png(v + 1), name: `${name} spare`, file: `textures/${name}.png` })));
  // As saved: the spare's picture is the file's, no longer held unsaved.
  const c = structuredClone(doc.companion) as unknown as { surface: { unsaved?: unknown; textures: { id: string; name: string }[] } };
  delete c.surface.unsaved;
  // The two of its own trade ids with the new design's first two, so both designs hold their own tex-1 and tex-2.
  for (const [id, own] of [['tex-1', `${name} plates`], ['tex-2', `${name} spare`]] as const) {
    const t = c.surface.textures.find((x) => x.name === own)!, was = c.surface.textures.find((x) => x.id === id);
    if (was) was.id = t.id;
    t.id = id;
  }
  const sent: { label: string; edits: readonly api.Edit[] }[] = [];
  const h = {
    design: doc.design as unknown as api.Design,
    companion: c as unknown as api.Companion,
    mark: `${name}1`,
    sent,
    lastVersion: null as number | null,
    onChange: () => () => undefined,
    async edit(label: string, edits: readonly api.Edit[]) {
      sent.push({ label, edits });
      return { kind: 'design', notes: [] } as unknown as api.ChangeEvent;
    },
    paletteReport: async () => ({ ok: true as const, report: api.paletteReport(h.design, h.companion) }),
    libraryTexture: async () => ({ ok: false as const, reason: 'missing' as const }),
  };
  return h;
}
const idOf = (h: ReturnType<typeof host>, name: string): string => api.surfaceOf(h.design, h.companion).textures.find((t) => t.name === name)!.id;

describe('another design opens while the Surface tab is mounted', () => {
  let dom: ReturnType<typeof installFakeDom>;
  let unmount: () => void = () => undefined;
  beforeEach(() => {
    dom = installFakeDom();
    const doc = (globalThis as unknown as { document: { createElement(t: string): FakeEl } }).document;
    const make = doc.createElement.bind(doc);
    doc.createElement = (t: string): FakeEl => (t === 'dialog' ? Object.assign(make(t), { showModal: () => undefined, close: () => undefined }) : make(t));
    Object.assign(globalThis.window, { addEventListener: () => undefined, removeEventListener: () => undefined, devicePixelRatio: 1 });
  });
  afterEach(() => {
    unmount();
    vi.restoreAllMocks();
    dom.restore();
  });

  async function mounted(a: ReturnType<typeof host>, readSources: (files: string[]) => Promise<Record<string, Uint8Array>> = async () => ({})) {
    (globalThis.window as unknown as { drydock: unknown }).drydock = { textureSources: readSources };
    const { surfaceWorkspace } = await import('../src/renderer/surface/surface-workspace');
    const shown = vi.spyOn(FinishPanel.prototype, 'show');
    const states = new Set<() => void>();
    const said: string[] = [];
    const selection = new Selection();
    const session = { host: a, onState: (fn: () => void) => (states.add(fn), () => void states.delete(fn)), outsideEdits: () => [], onOutsideEdits: () => () => undefined, answerOutsideEdit: async () => null };
    const ctx = {
      session, selection, status: (t: string) => void said.push(t), units: () => 'm' as const, keymap: () => [],
      view: { element: new FakeEl('div'), onUnits: () => () => undefined, setHandlesOff: () => undefined, viewport: { invalidate: () => undefined, isShown: true, onShown: () => () => undefined }, scene: { texturesArrived: () => undefined }, edit: { on: false, part: null, selection: null, onChange: () => () => undefined } },
      actions: new ActionRegistry({ status: () => undefined, busy: () => false }), slot: new ToolSlot(), row: { put: () => () => undefined }, jobs: { surface: { element: null, now: 'materials', set: () => undefined, onChange: () => () => undefined } },
    };
    const el = new FakeEl('main');
    surfaceWorkspace.mount(el as never, ctx as never);
    const viewEl = ctx.view.element;
    unmount = () => {
      surfaceWorkspace.unmount();
      unmount = () => undefined;
    };
    await settle();
    return {
      el, said, selection, viewEl,
      finish: shown.mock.contexts.at(-1) as FinishPanel,
      row: (id: string): FakeEl => el.querySelectorAll('.tex-row').find((r) => r.dataset.texture === id)!,
      on: (): string[] => el.querySelectorAll('.tex-row').filter((r) => r.classList.contains('on')).map((r) => r.dataset.texture!),
      /** The window opens `h`: the selection clears, then each listener hears it, as the view's own handler does first. */
      open: (h: ReturnType<typeof host>): void => {
        session.host = h;
        selection.click(null);
        for (const fn of [...states]) fn();
      },
    };
  }
  const dialogs = (): number => dom.body.querySelectorAll('dialog').length;

  it('the two designs hold the same ids for different textures', () => {
    const a = host('A', 10), b = host('B', 90);
    expect([idOf(a, 'A plates'), idOf(b, 'B plates')]).toEqual(['tex-1', 'tex-1']);
    expect([idOf(a, 'A spare'), idOf(b, 'B spare')]).toEqual(['tex-2', 'tex-2']);
  });

  it('closes the picture that is open, and a late answer opens nothing', async () => {
    const a = host('A', 10), b = host('B', 90);
    let give!: (b: Record<string, Uint8Array>) => void;
    const w = await mounted(a, () => new Promise((r) => (give = r)));
    w.row(idOf(a, 'A plates')).querySelector('.thumb')!.fire('dblclick');
    expect(dialogs()).toBe(1);
    w.open(b);
    expect(dialogs()).toBe(0);
    await settle();
    // Asked on A, answered on B.
    w.open(a);
    await settle();
    w.row(idOf(a, 'A spare')).querySelector('.thumb')!.fire('dblclick');
    w.open(b);
    give({ 'textures/A.png': png(11) });
    await settle();
    expect(dialogs()).toBe(0);
  });

  it("the picked row stays with its design, and the other design's own row comes back", async () => {
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    const spare = idOf(a, 'A spare'), plates = idOf(a, 'A plates');
    w.row(spare).click();
    expect(w.on()).toEqual([spare]);
    w.open(b);
    // Until B's report comes, none of A's rows stands there to be clicked.
    expect(w.el.querySelectorAll('.tex-row')).toEqual([]);
    await settle();
    expect(w.on()).toEqual([]);
    expect(rememberedRow(a as never)).toBe(spare);
    expect(rememberedRow(b as never)).toBeNull();
    // The same id clicked in B is B's.
    w.row(spare).click();
    expect(w.on()).toEqual([spare]);
    w.row(plates).click();
    w.open(a);
    await settle();
    expect(w.on()).toEqual([spare]);
    expect(rememberedRow(b as never)).toBe(plates);
    w.open(b);
    await settle();
    expect(w.on()).toEqual([plates]);
  });

  it("the eyedropper's reading goes, so Apply to picked can't put another texture on the faces", async () => {
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    w.finish.fromFace({ texture: idOf(a, 'A plates'), textureName: 'A plates', finish: {} });
    const row = w.el.querySelector('[data-row="fromFace"]')!;
    expect(row.hidden).toBe(false);
    w.open(b);
    expect(row.hidden).toBe(true);
    w.selection.set([1]);
    w.el.querySelector('[data-action="applyRead"]')!.click();
    await settle();
    expect(b.sent).toEqual([]);
  });

  it('the Fade rows start again at None', async () => {
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    const fade = w.el.querySelector('[data-field="glowFade"]')!;
    fade.value = 'linear';
    w.open(b);
    expect(fade.value).toBe('none');
  });

  it('a change still reading its source images when the design goes never lands on the new one', async () => {
    const a = host('A', 10), b = host('B', 90);
    let give: ((b: Record<string, Uint8Array>) => void)[] = [];
    const w = await mounted(a, () => new Promise((r) => void give.push(r)));
    const answer = async (): Promise<void> => {
      w.open(b);
      for (const g of give.splice(0)) g({});
      await settle();
      w.open(a);
      await settle();
    };
    // The Finish panel's texture.
    w.selection.set([1]);
    const texture = w.el.querySelector('[data-field="texture"]')!;
    texture.value = idOf(a, 'A spare');
    texture.fire('change');
    expect(give).toHaveLength(1);
    await answer();
    // The Palette's Apply.
    w.row(idOf(a, 'A spare')).click();
    w.selection.set([1]);
    w.el.querySelector('.pal-tools')!.children.find((x) => x.textContent === TEXT.surface.apply)!.click();
    // Apply first sees whether it has to ask.
    await settle();
    expect(give).toHaveLength(1);
    await answer();
    expect(b.sent).toEqual([]);
    expect(a.sent).toHaveLength(2);
  });

  it("a texture row picked up in the old design drops nothing on the new one", async () => {
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    const id = idOf(a, 'A spare');
    const data = new Map<string, string>();
    const dataTransfer = { types: [TEXTURE_DRAG], setData: (k: string, v: string) => void data.set(k, v), getData: (k: string) => data.get(k) ?? '', files: [], effectAllowed: '', dropEffect: '' };
    w.row(id).fire('dragstart', { dataTransfer });
    expect(data.get(TEXTURE_DRAG)).toBe(id);
    // The faces it would land on are picked, in the design that is open when the drop comes.
    w.open(b);
    w.selection.set([1]);
    w.viewEl.fire('drop', { dataTransfer, preventDefault: () => undefined, clientX: 0, clientY: 0 });
    await settle();
    expect(w.said.at(-1)).toBe(TEXT.document.closedHost);
    expect(b.sent).toEqual([]);
    expect(a.sent).toEqual([]);
  });

  it('a name being typed and an open menu are dropped', async () => {
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    const id = idOf(a, 'A spare');
    const row = w.row(id);
    row.querySelector('.name')!.fire('dblclick');
    const field = row.querySelector('.rename')!;
    field.value = 'New name';
    w.row(id).fire('contextmenu');
    expect(w.el.querySelector('.floating-menu')).not.toBeNull();
    w.open(b);
    expect(w.el.querySelector('.floating-menu')).toBeNull();
    // The page takes the field away, which blurs it.
    field.fire('blur');
    await settle();
    expect(b.sent).toEqual([]);
  });

  it("faces picked on other parts are the old design's parts", async () => {
    const picks = vi.spyOn(SurfaceFacePick.prototype, 'hook');
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    const pick = picks.mock.contexts.at(-1) as SurfaceFacePick;
    pick.set([{ part: 1, faces: [1] }]);
    expect(pick.faces()).toEqual([{ part: 1, faces: [1] }]);
    w.open(b);
    expect(pick.faces()).toEqual([]);
    expect(w.said).toEqual([]);
  });

  /** The window's own question box and the design that closed since: its host refuses an edit and says so, as a real one does. */
  const retire = (h: ReturnType<typeof host>): void => {
    h.edit = async () => {
      throw new Error(TEXT.document.closedHost);
    };
  };
  const menuButton = (w: { el: FakeEl }, id: string): FakeEl => w.el.querySelector('.floating-menu')!.querySelectorAll('button').find((b) => b.dataset.id === id)!;

  it('a question box waiting when the design goes: Yes lands on neither design, and the status bar says so', async () => {
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    let answer!: (button: number) => void;
    const asked: string[] = [];
    Object.assign((globalThis.window as unknown as { drydock: object }).drydock, { ask: (o: { message: string }) => (asked.push(o.message), new Promise<number>((r) => (answer = r))) });
    // The real path: a slot's menu, Move to, the slot to go to, then the question.
    w.el.querySelectorAll('.slot-row').find((r) => r.dataset.slot === '2')!.fire('contextmenu', { preventDefault: () => undefined, clientX: 0, clientY: 0 });
    menuButton(w, 'move').click();
    menuButton(w, '3').click();
    await settle();
    expect(asked).toHaveLength(1);
    w.open(b);
    retire(a);
    answer(0);
    await settle();
    expect(b.sent).toEqual([]);
    expect(a.sent).toEqual([]);
    expect(w.said.at(-1)).toBe(TEXT.document.closedHost);
  });

  it('the library picker open when the design goes: a pick lands on neither design, and the status bar says so', async () => {
    (globalThis as unknown as { IntersectionObserver: unknown }).IntersectionObserver = class {
      observe(): void {}
      unobserve(): void {}
      disconnect(): void {}
    };
    const a = host('A', 10), b = host('B', 90);
    const w = await mounted(a);
    const add = w.el.querySelector('.pal-tools')!.children.find((x) => x.textContent.includes(TEXT.surface.add.button))!;
    add.click();
    menuButton(w, 'library').click();
    await settle();
    const pick = dom.body.querySelector('.tex')!;
    w.open(b);
    retire(a);
    pick.click();
    await settle();
    expect(b.sent).toEqual([]);
    expect(a.sent).toEqual([]);
    expect(w.said.at(-1)).toBe(TEXT.document.closedHost);
  });
});

