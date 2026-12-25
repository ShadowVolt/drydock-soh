// SPDX-License-Identifier: MIT
// The finish panel's Fade rows over a host that applies every edit and shows the faces again, as the window does: once a
// fade is on the faces their corners differ, so the panel has to know the value the fade started from. Undo, another
// edit and another pick never bring back a start the faces no longer have.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { TEXT } from '../src/shared/text';
import { FinishPanel } from '../src/renderer/surface/finish-panel';
import { FakeEl, installFakeDom } from './helpers/fake-dom';

const quad = (x: number): api.Face => {
  const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [px / 2, py / 2], normal: [0, 0, 1], extra: new Uint8Array([0]) });
  const a = c(x, 0), b = c(x, 1), cc = c(x + 1, 1), d = c(x + 1, 0);
  return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
};
const ALL: api.UvSelection[] = [{ part: 1, faces: 'all' }];
const FIRST: api.UvSelection[] = [{ part: 1, faces: [0] }];
const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
const t = TEXT.surface.finish;

/** Two quads, at x 0 to 1 and 2 to 3, with `edits` made on them. */
const design = (...edits: api.Edit[]): api.Design => api.applyEdits(api.newDesign('spacecraft', 'T'), [api.addPartOfType('Mesh', { faces: [quad(0), quad(2)] }), ...edits]).design;

/** `d` with a hull beside it, whose volume the design has never been told: a save has something to store. */
const unmeasured = (d: api.Design): api.Design => api.applyEdits(d, [api.addPartOfType('Hull', { faces: api.box([10, 0, 0], [30, 20, 10]) })]).design;

/** A host over `d` as the window's: each edit is applied as one undo step, the mark names the state, and changes are told. */
function liveHost(d: api.Design) {
  const doc = new api.DesignDocument(d as never);
  const seen = new Map<unknown, number>();
  const fns = new Set<() => void>();
  const h = {
    sent: [] as { label: string; value: unknown }[],
    lastVersion: null as number | null,
    /** As the worker host's: the last change was a save's own settling, no step. */
    inPlace: false,
    get design() {
      return doc.design as unknown as api.Design;
    },
    get companion() {
      return doc.companion as unknown as api.Companion;
    },
    get mark() {
      if (!seen.has(doc.design)) seen.set(doc.design, seen.size);
      return `m${seen.get(doc.design)}`;
    },
    async edit(label: string, edits: readonly api.Edit[]) {
      h.sent.push({ label, value: edits[0]!.args[1] });
      const before = doc.design;
      const change = doc.apply(edits.length === 1 ? api.commandOf(edits[0]!) : api.commandOfEdits(edits, label));
      if (doc.design !== before) for (const fn of [...fns]) fn();
      return change as unknown as api.ChangeEvent;
    },
    /** A save's own settling: a change in place to the design (no step, redo kept), under a new mark. */
    async settle() {
      const before = doc.design;
      doc.settle(api.settleHullVolume());
      h.inPlace = doc.design !== before;
      if (h.inPlace) for (const fn of [...fns]) fn();
      h.inPlace = false;
    },
    undo() {
      doc.undo();
      for (const fn of [...fns]) fn();
    },
    redo() {
      doc.redo();
      for (const fn of [...fns]) fn();
    },
    onChange: (fn: () => void) => (fns.add(fn), () => void fns.delete(fn)),
  };
  return h;
}

describe('a fade keeps the value it started from', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  function live(d: api.Design) {
    const h = liveHost(d);
    const said: string[] = [];
    let picked = ALL;
    let corners: api.Vec3[] = [];
    const el = new FakeEl('div');
    const p = new FinishPanel({} as never, el as never, {
      host: () => h as never, status: (x: string) => void said.push(x), units: () => 'm', readSources: async () => ({}), setPreview: () => undefined, pickedCorners: () => corners,
    });
    h.onChange(() => p.show(picked));
    p.show(picked);
    const field = (n: string): FakeEl => el.querySelector(`[data-field="${n}"]`)!;
    return {
      p, h, said, field,
      pick: (s: api.UvSelection[]) => p.show((picked = s)),
      pickCorners: (c: api.Vec3[]) => void (corners = c),
      set: async (n: string, v: string) => {
        field(n).value = v;
        field(n).fire('change');
        await settle();
      },
      /** The glow at each corner of the first triangle of the first face, then of the second's, as hex. */
      glows: (): string[] => [...new Set(h.design.parts.flatMap((x) => api.facesOf(h.design, x.id)).flatMap((f) => f.tris.flat().map((v) => api.cornerGlow(v.extra as Uint8Array).map((c) => Math.round(c * 255)).join(','))))],
    };
  }
  const RED = [255, 0, 0], BLUE = [0, 0, 255], BLACK = [0, 0, 0];
  const red = (): api.Design => design(api.setCornerGlow(ALL, RED as never));

  it('red glow, Linear, Fade to blue runs red to blue; Radial keeps both; None gives red everywhere', async () => {
    const { h, said, set, field, glows } = live(red());
    await set('glowFade', 'linear');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, BLACK], from: expect.anything() });
    await set('glowEnd', '#0000ff');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, BLUE], from: expect.anything() });
    await set('glowFade', 'radial');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, BLUE], radius: expect.any(Number) });
    expect(field('glowFade').value).toBe('radial');
    await set('glowFade', 'none');
    expect(h.sent.at(-1)!.value).toEqual(RED);
    expect(glows()).toEqual(['255,0,0']);
    expect(h.sent).toHaveLength(4);
    expect(said).toEqual([]);
  });

  it('a radial fade over one face, whose corners all get the end color, still gives its start back', async () => {
    const { h, set, pick } = live(red());
    pick(FIRST);
    await set('glowFade', 'radial');
    await set('glowEnd', '#0000ff');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, BLUE] });
    await set('glowFade', 'none');
    expect(h.sent.at(-1)!.value).toEqual(RED);
  });

  it('and still does after undo and redo, though the corners alone no longer show it', async () => {
    const { h, said, set, pick, field, glows } = live(red());
    pick(FIRST);
    await set('glowFade', 'radial');
    await set('glowEnd', '#0000ff');
    h.undo();
    h.redo();
    // The face is all blue: only the state of the design tells that its fade started from red.
    expect(glows()).toEqual(['0,0,255', '255,0,0']);
    expect([field('glowFade').value, field('glowEnd').value]).toEqual(['radial', '#0000ff']);
    await set('glowEnd', '#00ff00');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, [0, 255, 0]], radius: expect.any(Number) });
    await set('glowFade', 'none');
    expect(h.sent.at(-1)!.value).toEqual(RED);
    expect(said).toEqual([]);
  });

  it('a save that settles the state in place keeps the radial fade on one face, so Fade to and None still start from red', async () => {
    const { h, said, set, pick, field } = live(unmeasured(red()));
    pick(FIRST);
    await set('glowFade', 'radial');
    await set('glowEnd', '#0000ff');
    const before = h.mark;
    // The save stores the hull volume: the design takes a new mark, the faces keep their glow.
    await h.settle();
    expect(h.mark).not.toBe(before);
    expect([field('glowFade').value, field('glowEnd').value]).toEqual(['radial', '#0000ff']);
    await set('glowEnd', '#00ff00');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, [0, 255, 0]], radius: expect.any(Number) });
    await set('glowFade', 'none');
    expect(h.sent.at(-1)!.value).toEqual(RED);
    expect(said).toEqual([]);
  });

  it('a settling in place does not make another design state hold the fade: an undone fade stays gone', async () => {
    const { h, set, pick, field } = live(unmeasured(red()));
    pick(FIRST);
    await set('glowFade', 'radial');
    await set('glowEnd', '#0000ff');
    h.undo();
    h.undo();
    expect(field('glowFade').value).toBe('none');
    const before = h.mark;
    await h.settle();
    expect(h.mark).not.toBe(before);
    expect(field('glowFade').value).toBe('none');
  });

  it('the same for the effect intensity', async () => {
    const { h, said, set } = live(design(api.tieToSystem(ALL, 'shield'), api.setEffectIntensity(ALL, 0.8)));
    await set('intensityFade', 'linear');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [0.8, 0] });
    await set('intensityEnd', '0.2');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [0.8, 0.2] });
    await set('intensityFade', 'radial');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [0.8, 0.2], radius: expect.any(Number) });
    await set('intensityFade', 'none');
    expect(h.sent.at(-1)!.value).toBe(0.8);
    expect(said).toEqual([]);
  });

  it('undo in between: the rows and the start follow the fade the faces have then', async () => {
    const { h, said, set, field } = live(red());
    await set('glowFade', 'linear');
    await set('glowEnd', '#0000ff');
    await set('glowFade', 'radial');
    h.undo();
    // Back on Linear to blue: the rows say it, so Radial can be chosen again.
    expect([field('glowFade').value, field('glowEnd').value]).toEqual(['linear', '#0000ff']);
    await set('glowEnd', '#00ff00');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, [0, 255, 0]], from: expect.anything() });
    h.undo();
    h.undo();
    h.undo();
    // The red the faces had before any fade.
    expect(field('glowFade').value).toBe('none');
    h.redo();
    expect(field('glowFade').value).toBe('linear');
    await set('glowFade', 'none');
    expect(h.sent.at(-1)!.value).toEqual(RED);
    expect(said).toEqual([]);
  });

  it("another edit of the glow, or another pick, never brings a start back that the faces don't have", async () => {
    const { h, said, set, pick } = live(red());
    await set('glowFade', 'linear');
    await set('glowEnd', '#0000ff');
    // Someone else (Claude) lights one face green: the corners differ and no fade the panel knows is on them.
    await h.edit('x', [api.setCornerGlow(FIRST, [0, 255, 0])]);
    let n = h.sent.length;
    await set('glowFade', 'linear');
    await set('glowEnd', '#ffffff');
    expect(h.sent).toHaveLength(n);
    expect(said).toEqual([t.fadeMixedGlow, t.fadeMixedGlow]);
    // All blue from elsewhere: blue is the start, not the red of a radial fade that left the faces blue.
    await h.edit('x', [api.setCornerGlow(ALL, RED as never)]);
    pick(FIRST);
    await set('glowFade', 'radial');
    await set('glowEnd', '#0000ff');
    h.undo();
    await h.edit('x', [api.setCornerGlow(FIRST, BLUE as never)]);
    await set('glowFade', 'linear');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [BLUE, expect.anything()] });
    // Another pick holding the faded faces and more has no fade of its own.
    n = h.sent.length;
    pick(ALL);
    said.length = 0;
    await set('glowEnd', '#00ffff');
    expect(h.sent).toHaveLength(n);
    expect(said).toEqual([t.fadeMixedGlow]);
  });

  it('an edit of something else keeps the fade, and the pick that comes back finds it', async () => {
    const { h, set, pick } = live(red());
    await set('glowFade', 'linear');
    await set('glowEnd', '#0000ff');
    await h.edit('x', [api.setFinish(ALL, { opacity: 0.5 })]);
    pick(FIRST);
    pick(ALL);
    await set('glowEnd', '#00ff00');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, [0, 255, 0]] });
  });

  it('mixed with nothing remembered: Fade to sends nothing and says why, for glow and intensity', async () => {
    const { h, said, set } = live(design(api.tieToSystem(ALL, 'shield'), api.setCornerGlow(FIRST, RED as never), api.setEffectIntensity(FIRST, 0.5)));
    await set('glowFade', 'linear');
    await set('glowEnd', '#0000ff');
    await set('intensityFade', 'linear');
    await set('intensityEnd', '0.3');
    expect(h.sent).toEqual([]);
    expect(said).toEqual([t.fadeMixedGlow, t.fadeMixedGlow, t.fadeMixedIntensity, t.fadeMixedIntensity]);
  });

  it('None over mixed values with no fade from here says what to set instead', async () => {
    const { h, said, set } = live(design(api.tieToSystem(ALL, 'shield'), api.setCornerGlow(FIRST, RED as never), api.setEffectIntensity(FIRST, 0.5)));
    await set('glowFade', 'none');
    await set('intensityFade', 'none');
    expect(h.sent).toEqual([]);
    expect(said).toEqual([t.noneMixedGlow, t.noneMixedIntensity]);
  });

  it('unlit faces: Linear changes nothing, so it sends nothing; Fade to blue then runs from no glow', async () => {
    const { h, said, set, field } = live(design());
    await set('glowFade', 'linear');
    expect(h.sent).toEqual([]);
    expect(said).toEqual([]);
    expect(field('glowFade').value).toBe('linear');
    await set('glowEnd', '#0000ff');
    expect(h.sent).toHaveLength(1);
    expect(h.sent[0]!.value).toMatchObject({ values: [BLACK, BLUE] });
    // The same end again changes nothing either.
    await set('glowEnd', '#0000ff');
    expect(h.sent).toHaveLength(1);
  });

  it('the picked corners have a fade of their own: theirs is not the faces', async () => {
    const { h, said, set, field, pickCorners } = live(red());
    pickCorners([[0, 0, 0], [3, 0, 0]]);
    await set('glowAt', 'corners');
    await set('glowFade', 'linear');
    await set('glowEnd', '#0000ff');
    expect(h.sent.at(-1)!.value).toMatchObject({ values: [RED, BLUE] });
    expect(said).toEqual([]);
    const n = h.sent.length;
    await set('glowAt', 'faces');
    field('glowFade').value = 'linear';
    await set('glowEnd', '#00ff00');
    expect(h.sent).toHaveLength(n);
    expect(said).toEqual([t.fadeMixedGlow]);
  });

  it('two quick changes: the second waits for the first, and None still takes the fade off', async () => {
    const { h, field, glows } = live(red());
    for (const v of ['linear', 'none']) {
      field('glowFade').value = v;
      field('glowFade').fire('change');
    }
    await settle();
    expect(glows()).toEqual(['255,0,0']);
    expect(h.sent.at(-1)!.value).toEqual(RED);
  });
});
