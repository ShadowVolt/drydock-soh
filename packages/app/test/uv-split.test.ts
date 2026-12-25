// SPDX-License-Identifier: MIT
// The UV editor beside the view (Surface B Task 4): the header's UVs button and Alt+U open it left of the view, its
// width kept for the window, and closing it disposes its renderer.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { actionFor, KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { ActionRegistry } from '../src/renderer/actions/registry';
import { SurfaceHeader } from '../src/renderer/surface/surface-header';
import { SurfaceFacePick } from '../src/renderer/surface/face-pick';
import { UvEditor } from '../src/renderer/surface/uv-editor';
import { registerUvActions } from '../src/renderer/surface/uv-actions';
import { editorWidth, resetUvSplitWidth, UV_SPLIT_START_PX, UvSplit } from '../src/renderer/surface/uv-split';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { CountingRenderer, fakeEdit, manualSchedule, rigCtx, rigDesign, rigHost, rigOpen } from './helpers/uv-rig';

const HEADER = {
  playing: () => false, setPlaying: () => undefined, state: () => 'live' as const, setState: () => undefined, onEffects: () => () => undefined,
  level: () => 'faces' as const, toggleLevel: () => undefined, openSelect: () => undefined,
};

function layout() {
  const space = new FakeEl('div');
  const frame = new FakeEl('div');
  frame.id = 'model-centre';
  space.append(frame);
  const editor = new FakeEl('div');
  return { space, frame, editor };
}

describe('the UV editor split', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    resetUvSplitWidth();
  });
  afterEach(() => dom.restore());

  it('the UVs button opens the editor left of the view and keeps the width per window', () => {
    const { space, frame, editor } = layout();
    const split = new UvSplit(frame as never, editor as never);
    const header = new SurfaceHeader(new FakeEl('div') as never, { ...HEADER, uvs: { open: () => split.open, toggle: () => split.toggle() } });
    const b = header.element.querySelector('[data-action="uvs"]') as unknown as FakeEl;
    expect(b.textContent).toBe(TEXT.surface.uv.button);
    expect(b.getAttribute('aria-pressed')).toBe('false');
    b.click();
    expect(split.open).toBe(true);
    expect(b.getAttribute('aria-pressed')).toBe('true');
    // Left of the view: the editor, the divider, then the view's frame.
    expect(space.children).toEqual([editor, split.dividerElement as unknown as FakeEl, frame]);
    expect(split.widthPx).toBe(UV_SPLIT_START_PX);
    // A divider drag sets the width; the window keeps it for the next split (the tab shown again).
    (split.dividerElement as unknown as FakeEl).fire('pointerdown', { clientX: 400, pointerId: 1 });
    (split.dividerElement as unknown as FakeEl).fire('pointermove', { clientX: 480 });
    (split.dividerElement as unknown as FakeEl).fire('pointerup', {});
    expect(split.widthPx).toBe(UV_SPLIT_START_PX + 80);
    expect(editor.style.width).toBe(`${UV_SPLIT_START_PX + 80}px`);
    b.click();
    expect(split.open).toBe(false);
    expect(space.children).toEqual([frame]);
    const again = layout();
    const split2 = new UvSplit(again.frame as never, again.editor as never);
    split2.toggle();
    expect(split2.widthPx).toBe(UV_SPLIT_START_PX + 80);
    expect(again.editor.style.width).toBe(`${UV_SPLIT_START_PX + 80}px`);
    header.dispose();
  });

  it('first open takes 45% of a wide frame, 420 px of a narrow one', () => {
    const wide = layout();
    wide.space.getBoundingClientRect = () => ({ left: 0, top: 0, right: 2000, bottom: 900, width: 2000, height: 900 });
    const s1 = new UvSplit(wide.frame as never, wide.editor as never);
    s1.toggle();
    expect(s1.widthPx).toBe(900);
    expect(wide.editor.style.width).toBe('900px');
    s1.toggle();
    // Kept after that: a later open (even in a narrower frame) takes what the window kept.
    resetUvSplitWidth();
    const narrow = layout();
    narrow.space.getBoundingClientRect = () => ({ left: 0, top: 0, right: 800, bottom: 900, width: 800, height: 900 });
    const s2 = new UvSplit(narrow.frame as never, narrow.editor as never);
    s2.toggle();
    expect(s2.widthPx).toBe(420);
    // A small frame still gets the 420 px minimum.
    resetUvSplitWidth();
    const tiny = layout();
    tiny.space.getBoundingClientRect = () => ({ left: 0, top: 0, right: 500, bottom: 900, width: 500, height: 900 });
    const s3 = new UvSplit(tiny.frame as never, tiny.editor as never);
    s3.toggle();
    expect(s3.widthPx).toBe(420);
    resetUvSplitWidth();
  });

  describe('the view keeps the width its header needs (UI follow-up Task 3, step 7c)', () => {
    // 1000 px frame, a 4 px divider, a view that needs 300 px for its widest header group.
    const DIV = 4;
    it("shares the rest: the editor takes what it is given, up to what leaves the view's least", () => {
      expect(editorWidth(450, 1000, 300)).toBe(450);
      // Asking for more than there is room for: the view keeps 300, the divider 4, the editor the rest.
      expect(editorWidth(900, 1000, 300)).toBe(1000 - DIV - 300);
      // The editor's own bounds hold as before: no wider than three quarters of the frame, no narrower than 200.
      expect(editorWidth(1800, 2000, 300)).toBe(1500);
      expect(editorWidth(50, 2000, 300)).toBe(200);
      // Nothing asked of the view: as before.
      expect(editorWidth(900, 1000, 0)).toBe(750);
    });

    it('below the width both need, the editor gives way first, to its floor; past that the view gives way', () => {
      // 500 px: 300 for the view leaves 196 for the editor, below its usual 200 least.
      expect(editorWidth(450, 500, 300)).toBe(500 - DIV - 300);
      // 400 px: the editor stops at its floor of 120 and the view takes what is left.
      expect(editorWidth(450, 400, 300)).toBe(120);
      expect(editorWidth(450, 100, 300)).toBe(120);
    });

    it('a divider drag stops where the view would go narrower than it needs, and the window narrowing refits the editor', () => {
      const { space, frame, editor } = layout();
      let room = 1000;
      space.getBoundingClientRect = () => ({ left: 0, top: 0, right: room, bottom: 900, width: room, height: 900 });
      const split = new UvSplit(frame as never, editor as never, { viewMin: () => 300 });
      split.toggle();
      expect(split.widthPx).toBe(450);
      const d = split.dividerElement as unknown as FakeEl;
      d.fire('pointerdown', { clientX: 450, pointerId: 1 });
      d.fire('pointermove', { clientX: 900 });
      expect(split.widthPx).toBe(1000 - DIV - 300);
      expect(editor.style.width).toBe(`${1000 - DIV - 300}px`);
      d.fire('pointerup', {});
      // The window narrows: the editor gives way at once, and takes its wish back when the window widens again.
      room = 800;
      split.fit();
      expect(split.widthPx).toBe(800 - DIV - 300);
      expect(editor.style.width).toBe(`${800 - DIV - 300}px`);
      room = 1000;
      split.fit();
      expect(split.widthPx).toBe(1000 - DIV - 300);
      // Opening in a frame that is already too narrow for the first width fits it too.
      split.toggle();
      resetUvSplitWidth();
      room = 700;
      split.toggle();
      expect(split.widthPx).toBe(700 - DIV - 300);
    });
  });

  describe('the view keeps its least when the frame changes by itself (review of Tasks 3 and 4, item 3)', () => {
    /** A ResizeObserver that records what it watches and lets the test say the size changed. */
    function fakeObserver() {
      const watching: unknown[] = [];
      const live: { fn: () => void; gone: boolean }[] = [];
      const saved = (globalThis as { ResizeObserver?: unknown }).ResizeObserver;
      (globalThis as { ResizeObserver?: unknown }).ResizeObserver = class {
        private readonly me: { fn: () => void; gone: boolean };
        constructor(fn: () => void) {
          this.me = { fn, gone: false };
          live.push(this.me);
        }
        observe(e: unknown) {
          watching.push(e);
        }
        disconnect() {
          this.me.gone = true;
        }
        unobserve() {}
      };
      return {
        watching,
        live,
        fire: () => live.filter((o) => !o.gone).forEach((o) => o.fn()),
        restore: () => ((globalThis as { ResizeObserver?: unknown }).ResizeObserver = saved),
      };
    }

    it("a change of the frame's width with no window resize (the right panel's splitter) refits the editor, and closing stops watching", () => {
      const ro = fakeObserver();
      try {
        const { space, frame, editor } = layout();
        let room = 1280;
        space.getBoundingClientRect = () => ({ left: 0, top: 0, right: room, bottom: 900, width: room, height: 900 });
        const split = new UvSplit(frame as never, editor as never, { viewMin: () => 300 });
        split.toggle();
        expect(ro.watching).toEqual([space]);
        expect(split.widthPx).toBe(576);
        // The right panel is dragged wider: the middle shrinks under the editor, with no window resize.
        room = 800;
        ro.fire();
        expect(split.widthPx).toBe(800 - 4 - 300);
        expect(editor.style.width).toBe(`${800 - 4 - 300}px`);
        // And back: the wish returns.
        room = 1280;
        ro.fire();
        expect(split.widthPx).toBe(576);
        split.toggle();
        expect(ro.live.every((o) => o.gone)).toBe(true);
        // A closed split ignores the observer's late call.
        room = 500;
        ro.fire();
        expect(editor.style.width).toBe('576px');
      } finally {
        ro.restore();
      }
    });

    it('a width kept in a wider window stays inside three quarters of a narrower one, by the one clamp', () => {
      const { space, frame, editor } = layout();
      let room = 2000;
      space.getBoundingClientRect = () => ({ left: 0, top: 0, right: room, bottom: 900, width: room, height: 900 });
      const split = new UvSplit(frame as never, editor as never);
      split.toggle();
      split.widthPx = 1400;
      expect(split.widthPx).toBe(1400);
      room = 1000;
      split.fit();
      expect(split.widthPx).toBe(editorWidth(1400, 1000, 0));
      expect(split.widthPx).toBe(750);
      // A small frame still gets the 420 px first width.
      expect(editorWidth(UV_SPLIT_START_PX, 500, 0)).toBe(UV_SPLIT_START_PX);
    });
  });

  it('Alt+U toggles it', () => {
    const { frame, editor } = layout();
    const split = new UvSplit(frame as never, editor as never);
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const off = registerUvActions(r, { toggle: () => split.toggle(), open: () => null, unwrapMenu: () => undefined, pack: () => undefined });
    const a = actionFor({ code: 'KeyU', ctrl: false, shift: false, alt: true }, ['object', 'window'], KEYMAP);
    expect(a).toBe('uv.editor');
    expect(actionFor({ code: 'KeyU', ctrl: false, shift: false, alt: true }, ['edit', 'window'], KEYMAP)).toBe('uv.editor');
    expect(r.run(a!, 'object')).toBe(true);
    expect(split.open).toBe(true);
    expect(r.run(a!, 'edit')).toBe(true);
    expect(split.open).toBe(false);
    // The editor's own actions open it first, and run on it. Align's key aligns at once; from a menu it opens the menu.
    const did: string[] = [];
    const r2 = new ActionRegistry({ status: () => undefined, busy: () => false });
    const editorIn = { runAction: (id: string) => void did.push(id), openMenu: (m: string) => void did.push(`menu ${m}`) };
    const off2 = registerUvActions(r2, { toggle: () => undefined, open: () => (did.push('open'), editorIn as never), unwrapMenu: () => undefined, pack: () => undefined });
    expect(r2.run('uv.pin', 'edit')).toBe(true);
    expect(r2.run('uv.align', 'object')).toBe(true);
    expect(did).toEqual(['open', 'uv.pin', 'open', 'menu uv']);
    off();
    off2();
    expect(r.run('uv.editor', 'object')).toBe(false);
  });

  it("closing disposes the editor's renderer", async () => {
    const { d, a } = rigDesign();
    const host = rigHost(d);
    const edit = fakeEdit(a);
    edit.sel.setMany(api.facesOf(d, a).map((_, i) => i), 'replace');
    const w = rigCtx(host, edit);
    const pick = new SurfaceFacePick({ design: () => host.design, edit, hitAt: () => null, facesInBox: () => [], parts: () => [a], ctrl: () => false, status: () => undefined });
    const { frame, editor } = layout();
    const renderers: CountingRenderer[] = [];
    let ed: UvEditor | null = null;
    const s = manualSchedule();
    const split = new UvSplit(frame as never, editor as never, {
      opened: () => (ed = new UvEditor(w.ctx, editor as never, pick, { renderer: () => (renderers.push(new CountingRenderer()), renderers.at(-1)!), schedule: s.schedule, ...rigOpen(host) })),
      closed: () => {
        ed?.dispose();
        ed = null;
      },
    });
    split.toggle();
    await new Promise((res) => setTimeout(res, 0));
    expect(renderers).toHaveLength(1);
    expect(renderers[0]!.disposed).toBe(false);
    split.toggle();
    expect(renderers[0]!.disposed).toBe(true);
    expect(editor.children).toEqual([]);
    // Opened again: a new renderer, the old one never drawn with again.
    split.toggle();
    expect(renderers).toHaveLength(2);
    const drawn = renderers[0]!.renders;
    s.flush();
    expect(renderers[0]!.renders).toBe(drawn);
    split.close();
    expect(renderers[1]!.disposed).toBe(true);
  });
});
