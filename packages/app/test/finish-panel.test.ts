// SPDX-License-Identifier: MIT
// The Surface tab's finish panel (Surface A Task 6): a row for each field the game stores on a face or its corners,
// "mixed" where the picked faces differ, every change one step through the host (a slider at its release only), the
// Look menu, and the System row, which lists the ship's own stations for the numbered systems.
import * as api from '@drydock-soh/core/api';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { labelOf as partLabelOf } from '../src/renderer/view/picking';
import { TEXT } from '../src/shared/text';
import { FinishPanel, stationWords, type FinishDeps } from '../src/renderer/surface/finish-panel';
import { partWords } from '../src/renderer/view/part-names';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
// Test-only deep import: a small PNG for a palette slot.
import { encodePng } from '../../../tools/test/png';

/** A host over design `d` that records each edit and applies it, as the worker would. */
function host(d: api.Design, companion: api.Companion = api.EMPTY_COMPANION) {
  const sent: { label: string; edits: api.Edit[] }[] = [];
  const amended: { version: number; label: string; edits: api.Edit[] }[] = [];
  const h = {
    design: d,
    companion,
    mark: 'm1',
    sent,
    amended,
    lastVersion: null as number | null,
    async edit(label: string, edits: readonly api.Edit[]) {
      sent.push({ label, edits: [...edits] });
      h.lastVersion = sent.length + 40;
      return { kind: 'design', notes: [] } as unknown as api.ChangeEvent;
    },
    async amend(version: number, label: string, edits: readonly api.Edit[]) {
      amended.push({ version, label, edits: [...edits] });
      return { kind: 'design', notes: [] } as unknown as api.ChangeEvent;
    },
    onChange: () => () => undefined,
  };
  return h;
}

function deps(h: ReturnType<typeof host>, o: Partial<FinishDeps> = {}): FinishDeps & { said: string[]; previews: string[] } {
  const said: string[] = [];
  const previews: string[] = [];
  return {
    host: () => h as never,
    status: (t: string) => void said.push(t),
    units: () => 'm',
    readSources: async () => ({}),
    setPreview: (s) => void previews.push(s),
    said,
    previews,
    ...o,
  };
}

const quad = (x: number): api.Face => {
  const c = (px: number, py: number) => ({ pos: [px, py, 0], uv: [px / 2, py / 2], normal: [0, 0, 1], extra: new Uint8Array([0]) });
  const a = c(x, 0), b = c(x, 1), cc = c(x + 1, 1), d = c(x + 1, 0);
  return { type: 2, attr: new Uint8Array([0]), tris: [[a, b, cc], [a, cc, d]], edges: [] } as unknown as api.Face;
};

/** A Mesh part of two faces: face 0 at opacity 0.5 painted red, face 1 at opacity 1 painted red, both shine 0.3. */
function twoFaces(): api.Design {
  return api.applyEdits(api.newDesign('spacecraft', 'T'), [
    api.addPartOfType('Mesh', { faces: [quad(0), quad(2)] }),
    api.setFaceAttributes(1, 'all', { shine: 0.3, paint: { spec: 1, a: 65535, r: 65535, g: 0, b: 0, pad: 0 } } as never),
    api.setFaceAttributes(1, [0], { opacity: 0.5 } as never),
  ]).design;
}

const ALL = [{ part: 1, faces: 'all' as const }];

describe('the finish panel', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
  });
  afterEach(() => dom.restore());

  /** The panel over `d`, showing `faces`. */
  function panel(d: api.Design, faces: api.UvSelection[] = ALL, o: Partial<FinishDeps> = {}, companion?: api.Companion) {
    const h = host(d, companion);
    const dp = deps(h, o);
    const el = new FakeEl('div');
    const p = new FinishPanel({} as never, el as never, dp);
    p.show(faces);
    const field = (name: string): FakeEl => el.querySelector(`[data-field="${name}"]`)!;
    const shown = (name: string): string => el.querySelector(`[data-value="${name}"]`)!.textContent;
    return { p, h, dp, el, field, shown };
  }

  it('mixed values read as mixed', () => {
    const { el, shown, field } = panel(twoFaces());
    expect(el.text()).toContain(TEXT.surface.finish.picked(2));
    // Opacity differs between the two faces; shine is the same.
    expect(shown('opacity')).toBe(TEXT.surface.mixed);
    expect(shown('shine')).not.toBe(TEXT.surface.mixed);
    expect(shown('shine')).toBe('30%');
    expect(field('paint').value).toBe('#ff0000');
    // One face alone reads its own value.
    const one = panel(twoFaces(), [{ part: 1, faces: [0] }]);
    expect(one.shown('opacity')).toBe('50%');
    // Theme and System differ too (face 0 themed and tied, face 1 neither): both rows read mixed, not a value.
    const d = api.applyEdits(twoFaces(), [api.setFaceAttributes(1, [0], { colorTheme: 2 } as never), api.tieToSystem([{ part: 1, faces: [0] }], 'shield')]).design;
    const both = panel(d);
    for (const f of ['theme', 'system']) {
      const sel = both.field(f);
      expect(sel.value, f).toBe('mixed');
      expect(sel.children.find((o) => o.value === 'mixed')?.textContent, f).toBe(TEXT.surface.mixed);
    }
    // A value picked, the mixed entry goes.
    const same = panel(d, [{ part: 1, faces: [0] }]);
    expect(same.field('system').value).toBe('shield');
    expect(same.field('theme').value).toBe('2');
    expect(same.field('system').children.some((o) => o.value === 'mixed')).toBe(false);
  });

  it('the Station row shows the station the faces follow', () => {
    // Two fire control stations, effect numbers 0 and 3; the faces tied through the second (effect 23).
    const at = (x: number) => ({ at: [x, 0, 0], facing: [0, 0, 1], size: [2, 2], up: [0, 1, 0] });
    let d = api.applyEdits(twoFaces(), [api.addPartOfType('StationFireControl' as never, at(5) as never), api.addPartOfType('StationFireControl' as never, at(9) as never)]).design;
    const [s1, s2] = d.parts.slice(-2).map((p) => p.id);
    d = api.applyEdits(d, [api.setPartSettings(s2!, { effect: 3 } as never), api.tieToSystem([{ part: 1, faces: 'all' }], 'weapon', { station: s2! })]).design;
    const p = panel(d);
    expect(p.field('system').value).toBe('weapon');
    expect(p.field('station').value).toBe(`s:${s2}`);
    // Tied by number to one no station gives: that number is listed and chosen.
    const byIndex = api.applyEdit(d, api.tieToSystem([{ part: 1, faces: 'all' }], 'weapon', { index: 7 })).design;
    const q = panel(byIndex);
    expect(q.field('station').value).toBe('i:7');
    expect(q.field('station').children.map((o) => o.value)).toEqual([`s:${s1}`, `s:${s2}`, 'i:7']);
  });

  it('Mapping says what was last laid on the faces, and a mapping change with no texture chosen says why', async () => {
    const png = encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(90));
    const doc = new api.DesignDocument(twoFaces() as never);
    doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: 'all' }], { png, name: 'Plates', repeats: true })));
    const { p, h, field } = panel(doc.design as unknown as api.Design, ALL, {}, doc.companion as unknown as api.Companion);
    field('mapping').value = 'box';
    field('mapping').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent.at(-1)!.edits[0]!.args[2]).toMatchObject({ projection: 'box' });
    p.show(ALL);
    expect(field('mapping').value).toBe('box');
    p.show([{ part: 1, faces: [0] }]);
    expect(field('mapping').value).toBe('auto');
    // A pick of faces showing different textures: the mapping can't be laid without one, and the panel says so.
    const mixed = panel(twoFaces());
    mixed.field('texture').value = '';
    mixed.field('mapping').value = 'box';
    mixed.field('mapping').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(mixed.h.sent).toHaveLength(0);
    expect(mixed.dp.said).toContain(TEXT.surface.finish.pickTexture);
  });

  it('a texture of another shape: Automatic says the proportions were kept, and Keep is sent by name', async () => {
    const doc = new api.DesignDocument(twoFaces() as never);
    doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: 'all' }], { png: encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(90)), name: 'Plates', repeats: true })));
    doc.apply(api.commandOf(api.addTexture({ library: 121 }))); // 512 x 256
    const { h, dp, field } = panel(doc.design as unknown as api.Design, ALL, {}, doc.companion as unknown as api.Companion);
    const plain = h.edit;
    h.edit = async (label, edits) => {
      await plain(label, edits);
      return new api.DesignDocument(doc.design, { companion: doc.companion }).apply(api.commandOfEdits(edits, label)) as never;
    };
    const wide = doc.companion.surface!.textures.find((t) => 'library' in t.source && t.source.library === 121)!.id;
    for (const mapping of ['auto', 'keep']) {
      dp.said.length = 0;
      field('texture').value = wide;
      field('mapping').value = mapping;
      field('texture').fire('change');
      await new Promise((r) => setTimeout(r, 0));
      expect((h.sent.at(-1)!.edits[0]!.args[2] as { projection?: string }).projection).toBe(mapping === 'keep' ? 'keep' : undefined);
      expect(dp.said).toEqual(mapping === 'keep' ? [] : [TEXT.surface.proportionsKept(2)]);
    }
    // A size typed under Automatic is laid, by 'repeat'.
    field('mapping').value = 'auto';
    field('size').value = '3 m';
    field('size').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent.at(-1)!.edits[0]!.args[2]).toMatchObject({ projection: 'repeat', size: expect.closeTo(3 / 0.3048, 9) as number });
  });

  it('after a unit switch Automatic doesn\'t take the old Size text for a typed size', async () => {
    const doc = new api.DesignDocument(twoFaces() as never);
    doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: 'all' }], { png: encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(90)), name: 'Plates', repeats: true })));
    let unit: 'ft' | 'm' = 'ft';
    const listeners: (() => void)[] = [];
    const { h, p, field } = panel(doc.design as unknown as api.Design, ALL, { units: () => unit, onUnits: (fn) => (listeners.push(fn), () => listeners.splice(listeners.indexOf(fn), 1)) }, doc.companion as unknown as api.Companion);
    const id = doc.companion.surface!.textures[0]!.id;
    const switchTo = (u: 'ft' | 'm'): void => {
      unit = u;
      for (const fn of [...listeners]) fn();
    };
    field('texture').value = id;
    const before = field('size').value;
    switchTo('m');
    // The field shows the same length in the new unit, so Automatic has no size to lay.
    expect(field('size').value).not.toBe(before);
    field('mapping').value = 'auto';
    field('texture').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent.at(-1)!.edits[0]!.args[2]).not.toHaveProperty('size');
    // A size typed stays the user's across a switch, and is laid.
    field('size').value = '7';
    switchTo('ft');
    expect(field('size').value).toBe('7');
    field('texture').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent.at(-1)!.edits[0]!.args[2]).toMatchObject({ projection: 'repeat', size: 7 });
    // A panel that is gone no longer hears the switch.
    p.dispose();
    expect(listeners).toHaveLength(0);
  });

  it('Lamp and its color are one step', async () => {
    const { h, field } = panel(twoFaces());
    field('paint').click = () => undefined;
    field('look').value = 'lamp';
    field('look').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent).toHaveLength(1);
    const version = h.lastVersion!;
    // The color picked: the lamp's step made again with the color in it, not a second step.
    field('paint').value = '#ffa000';
    field('paint').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent).toHaveLength(1);
    expect(h.amended).toHaveLength(1);
    expect(h.amended[0]!.version).toBe(version);
    expect(h.amended[0]!.label).toBe(TEXT.surface.finish.steps.look(TEXT.surface.looks.lamp!));
    expect(h.amended[0]!.edits.map((e) => e.op)).toEqual(['applyLook', 'setFinish']);
    expect(h.amended[0]!.edits[1]!.args[1]).toEqual({ paint: { spec: 1, a: 65535, r: 255 * 257, g: 160 * 257, b: 0, pad: 0 }, colorTheme: null });
    // A later color change is its own step again.
    field('paint').value = '#00ff00';
    field('paint').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(h.sent).toHaveLength(2);
    expect(h.amended).toHaveLength(1);
  });

  // Final review triage T6-1: a picker closed without a color leaves no Lamp armed, so a later color is its own step.
  for (const how of ['cancel', 'click'] as const) {
    it(`a lamp picker ${how === 'cancel' ? 'cancelled' : 'left for a click of its own'} leaves the next color its own step`, async () => {
      const { h, field } = panel(twoFaces());
      field('paint').click = () => undefined;
      field('look').value = 'lamp';
      field('look').fire('change');
      await new Promise((r) => setTimeout(r, 0));
      expect(h.sent).toHaveLength(1);
      // The picker closed with no color (cancel), or the user opened it again later for a color of its own (click).
      field('paint').fire(how);
      field('paint').value = '#00ff00';
      field('paint').fire('change');
      await new Promise((r) => setTimeout(r, 0));
      expect(h.amended).toHaveLength(0);
      expect(h.sent).toHaveLength(2);
      expect(h.sent[1]!.edits.map((e) => e.op)).toEqual(['setFinish']);
    });
  }

  it('a paint change sends one setFinish', async () => {
    const { h, field } = panel(twoFaces());
    field('paint').value = '#00ff80';
    field('paint').fire('change');
    await Promise.resolve();
    expect(h.sent).toHaveLength(1);
    expect(h.sent[0]!.label).toBe(TEXT.surface.finish.steps.finish);
    expect(h.sent[0]!.edits).toHaveLength(1);
    const e = h.sent[0]!.edits[0]!;
    expect(e.op).toBe('setFinish');
    expect(e.args[0]).toEqual(ALL);
    expect(e.args[1]).toEqual({ paint: { spec: 1, a: 65535, r: 0, g: 65535, b: 128 * 257, pad: 0 }, colorTheme: null });
  });

  it('a slider drag commits once at release', async () => {
    const { h, field, shown } = panel(twoFaces());
    const s = field('opacity');
    for (const v of ['0.9', '0.8', '0.7']) {
      s.value = v;
      s.fire('input');
    }
    // The value follows the drag; nothing is sent until the release.
    expect(shown('opacity')).toBe('70%');
    expect(h.sent).toHaveLength(0);
    s.fire('change');
    await Promise.resolve();
    expect(h.sent).toHaveLength(1);
    expect(h.sent[0]!.edits[0]!.op).toBe('setFinish');
    expect(h.sent[0]!.edits[0]!.args[1]).toEqual({ opacity: 0.7 });
  });

  it('Lamp opens the paint picker and sends applyLook lamp', async () => {
    const { h, field } = panel(twoFaces());
    let opened = 0;
    field('paint').click = () => void opened++;
    const look = field('look');
    look.value = 'lamp';
    look.fire('change');
    await Promise.resolve();
    expect(h.sent).toHaveLength(1);
    expect(h.sent[0]!.label).toBe(TEXT.surface.finish.steps.look(TEXT.surface.looks.lamp!));
    expect(h.sent[0]!.edits[0]!.op).toBe('applyLook');
    expect(h.sent[0]!.edits[0]!.args).toEqual([ALL, 'lamp']);
    expect(opened).toBe(1);
    // Another look opens no picker.
    look.value = 'glass';
    look.fire('change');
    await Promise.resolve();
    expect(opened).toBe(1);
    expect(h.sent[1]!.edits[0]!.args).toEqual([ALL, 'glass']);
  });

  it("System lists the ship's stations for weapons and says when there are none", async () => {
    // No fire control station yet: the numbers 1 to 10, and a line saying why.
    const none = panel(twoFaces());
    none.field('system').value = 'weapon';
    none.field('system').fire('change');
    await Promise.resolve();
    const opts = none.field('station').children.map((c) => c.textContent);
    expect(opts).toEqual(Array.from({ length: 10 }, (_, i) => TEXT.surface.finish.index(i + 1)));
    expect(none.el.text()).toContain(TEXT.surface.finish.noStations(TEXT.surface.finish.stationNames.weapon));
    expect(none.h.sent[0]!.edits[0]!.op).toBe('tieToSystem');
    expect(none.h.sent[0]!.edits[0]!.args[1]).toBe('weapon');
    expect(none.h.sent[0]!.edits[0]!.args[2]).toMatchObject({ index: 1, layout: 'frame', dimOwnGlow: true });
    // With a fire control station: it is listed, and the tie follows it.
    const d = api.applyEdit(twoFaces(), api.addPartOfType('StationFireControl' as never, { at: [5, 0, 0], facing: [0, 0, 1], size: [2, 2], up: [0, 1, 0] } as never)).design;
    const station = d.parts.at(-1)!.id;
    const withOne = panel(d);
    withOne.field('system').value = 'weapon';
    withOne.field('system').fire('change');
    await Promise.resolve();
    const listed = withOne.field('station').children;
    expect(listed[0]!.textContent).toBe(partWords(d, api.EMPTY_COMPANION, station));
    expect(withOne.el.text()).not.toContain(TEXT.surface.finish.noStations(TEXT.surface.finish.stationNames.weapon));
    expect(withOne.h.sent[0]!.edits[0]!.args[2]).toMatchObject({ station });
  });

  it('a size typed for the hull material is laid as for any texture', async () => {
    const d = twoFaces();
    const hull = api.surfaceOf(d, api.EMPTY_COMPANION).textures.find((t) => t.name === 'Hull material')!;
    const x = panel(d);
    x.field('texture').value = hull.id;
    x.field('size').value = '3 m';
    x.field('size').fire('change');
    await new Promise((r) => setTimeout(r, 0));
    expect(x.h.sent[0]!.edits[0]!.args).toMatchObject([[{ part: 1, faces: 'all' }], hull.id, { size: expect.closeTo(9.8425, 3) }]);
  });

  it('Size shows for a Surface and not for a Picture', () => {
    // Slot 2 holds a texture of its own that repeats; slot 3 a picture.
    const png = encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(90));
    const doc = new api.DesignDocument(twoFaces() as never);
    doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0] }], { png, name: 'Plates', repeats: true })));
    doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [1] }], { png: encodePng(8, 4, new Uint8Array(8 * 4 * 3).fill(30)), name: 'Sign', repeats: false })));
    const d = doc.design as unknown as api.Design;
    const c2 = doc.companion as unknown as api.Companion;
    const surface = panel(d, [{ part: 1, faces: [0] }], {}, c2);
    expect(surface.el.querySelector('[data-row="size"]')!.hidden).toBe(false);
    expect(surface.field('mapping').children.map((o) => o.value)).toContain('facing');
    const picture = panel(d, [{ part: 1, faces: [1] }], {}, c2);
    expect(picture.el.querySelector('[data-row="size"]')!.hidden).toBe(true);
    expect(picture.field('mapping').children.map((o) => o.value)).toContain('fit');
    expect(picture.field('mapping').children.map((o) => o.value)).not.toContain('facing');
  });

  // The panel's layout (UI follow-up Task 3): headings, one property per row (label, control), and "mixed" inside the control.
  describe('layout', () => {
    const labelOf = (e: FakeEl): string | undefined => (e as unknown as { htmlFor?: string }).htmlFor;

    /** A design whose two faces differ in every field the panel shows. */
    function allMixed(): { d: api.Design; c: api.Companion } {
      const png = encodePng(16, 16, new Uint8Array(16 * 16 * 3).fill(90));
      const doc = new api.DesignDocument(twoFaces() as never);
      doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [0] }], { png, name: 'Plates', repeats: true })));
      doc.apply(api.commandOf(api.applyTexture([{ part: 1, faces: [1] }], { png: encodePng(8, 4, new Uint8Array(8 * 4 * 3).fill(30)), name: 'Sign', repeats: false })));
      const f0 = [{ part: 1, faces: [0] }], f1 = [{ part: 1, faces: [1] }];
      doc.apply(api.commandOf(api.setFinish(f0, { paint: { spec: 1, a: 65535, r: 65535, g: 0, b: 0, pad: 0 }, colorTheme: 2, opacity: 0.5, shine: 0.2, reflectivity: 0.4, selfIllumination: 0.6 })));
      doc.apply(api.commandOf(api.setFinish(f1, { paint: { spec: 1, a: 20000, r: 0, g: 65535, b: 0, pad: 0 }, colorTheme: null, opacity: 1, shine: 0.7, reflectivity: 0.1, selfIllumination: 0 })));
      doc.apply(api.commandOf(api.setCornerGlow(f0, [255, 0, 0])));
      doc.apply(api.commandOf(api.tieToSystem(f0, 'shield')));
      doc.apply(api.commandOf(api.setEffectIntensity(f0, 0.5)));
      return { d: doc.design as unknown as api.Design, c: doc.companion as unknown as api.Companion };
    }

    it('reads in the order of its headings and rows', () => {
      const { el } = panel(twoFaces());
      const t = TEXT.surface.finish;
      const seen = el.all().filter((e) => e.classList.contains('fin-heading') || (e.classList.contains('fin-row') && e.dataset.row !== 'fromFace'))
        .map((e) => (e.classList.contains('fin-heading') ? `# ${e.textContent}` : e.dataset.row!));
      expect(seen).toEqual([
        `# ${t.headings.texture}`, 'texture', 'mapping', 'size', 'detail', 'texels',
        `# ${t.headings.paint}`, 'paint', 'blend', 'bare', 'theme', 'design',
        `# ${t.headings.surface}`, 'opacity', 'shine', 'reflectivity', 'selfLit',
        `# ${t.headings.glow}`, 'glow', 'glowAt', 'glowFade', 'glowEnd',
        `# ${t.headings.system}`, 'system', 'station', 'layout', 'intensity', 'intensityFade', 'intensityEnd', 'dimOwnGlow', 'preview',
        `# ${t.headings.look}`, 'look',
      ]);
    });

    it('each row holds one label and one control, and the label is tied to it', () => {
      const { el } = panel(twoFaces());
      const rows = el.querySelectorAll('.fin-row');
      expect(rows.length).toBe(28);
      for (const row of rows) {
        const name = row.dataset.row;
        // The design's own colors: out of sight, and empty, while it has none.
        if (name === 'design') {
          expect(row.hidden).toBe(true);
          continue;
        }
        expect(row.children.map((c) => c.className.split(' ')[0]), name).toEqual(['fin-label', 'fin-control']);
        const [label, control] = row.children as [FakeEl, FakeEl];
        expect(label.tagName, name).toBe('label');
        expect(label.textContent, name).not.toBe('');
        // One field per control: a slider and its value box count as one.
        expect(control.querySelectorAll('[data-field]').length, name).toBeLessThanOrEqual(1);
        // Tied to the field by for, or to a group of buttons by aria-labelledby.
        const target = control.querySelector('[data-field]') ?? control.querySelector('[data-group]') ?? control.all().find((e) => e.getAttribute('role') === 'group') ?? null;
        expect(target, name).not.toBeNull();
        if (target!.dataset.field) expect(labelOf(label), name).toBe(target!.id);
        else expect(target!.getAttribute('aria-labelledby'), name).toBe(label.id);
        expect(target!.id || label.id, name).not.toBe('');
      }
      // Ids are one each.
      const ids = el.all().map((e) => e.id).filter(Boolean);
      expect(new Set(ids).size).toBe(ids.length);
    });

    it('mixed is inside the control: an option, a slider\'s value box, the text of a color button', () => {
      const { d, c } = allMixed();
      const { el, field, shown } = panel(d, ALL, {}, c);
      const m = TEXT.surface.mixed;
      expect(field('texture').children[0]!.textContent).toBe(m);
      for (const f of ['theme', 'system']) expect(field(f).children.find((o) => o.value === 'mixed')?.textContent, f).toBe(m);
      for (const v of ['blend', 'opacity', 'shine', 'reflectivity', 'selfIllumination', 'intensity']) expect(shown(v), v).toBe(m);
      for (const v of ['paint', 'glow']) {
        expect(shown(v), v).toBe(m);
        expect(el.querySelector(`[data-value="${v}"]`)!.parent!.classList.contains('fin-color'), v).toBe(true);
      }
      // No loose "mixed" text anywhere else.
      for (const e of el.all().filter((x) => x.textContent === m)) {
        const inside = e.tagName === 'option' || e.classList.contains('fin-value');
        expect(inside, `${e.tagName}.${e.className}`).toBe(true);
      }
    });

    it('nothing mixed shows no mixed text', () => {
      const { el } = panel(twoFaces(), [{ part: 1, faces: [0] }]);
      expect(el.all().filter((x) => x.textContent === TEXT.surface.mixed)).toEqual([]);
    });

    it('the system rows follow the system, and Fade end follows its Fade', () => {
      const { el, field } = panel(twoFaces());
      const row = (n: string): FakeEl => el.querySelector(`[data-row="${n}"]`)!;
      const system = ['station', 'layout', 'intensity', 'intensityFade', 'intensityEnd', 'dimOwnGlow', 'preview'];
      for (const n of system) expect(row(n).hidden, n).toBe(true);
      expect(row('system').hidden).toBe(false);
      expect(row('glowEnd').hidden).toBe(true);
      field('glowFade').value = 'linear';
      field('glowFade').fire('change');
      expect(row('glowEnd').hidden).toBe(false);
      // A numbered system lists its stations; a one-effect system has no Station row.
      field('system').value = 'weapon';
      field('system').fire('change');
      for (const n of ['station', 'layout', 'intensity', 'intensityFade', 'dimOwnGlow', 'preview']) expect(row(n).hidden, n).toBe(false);
      expect(row('intensityEnd').hidden).toBe(true);
      field('intensityFade').value = 'radial';
      field('intensityFade').fire('change');
      expect(row('intensityEnd').hidden).toBe(false);
      field('system').value = 'shield';
      field('system').fire('change');
      expect(row('station').hidden).toBe(true);
      expect(row('layout').hidden).toBe(false);
      field('system').value = 'none';
      field('system').fire('change');
      for (const n of system) expect(row(n).hidden, n).toBe(true);
    });

    it("a station's option reads in words, not by its type name", () => {
      const d = api.applyEdit(twoFaces(), api.addPartOfType('StationFireControl' as never, { at: [5, 0, 0], facing: [0, 0, 1], size: [2, 2], up: [0, 1, 0] } as never)).design;
      const id = d.parts.at(-1)!.id;
      const { field } = panel(d, ALL);
      field('system').value = 'weapon';
      field('system').fire('change');
      expect(field('station').children[0]!.textContent).toBe(partLabelOf({ design: d, companion: api.EMPTY_COMPANION }, id));
      expect(field('station').children[0]!.textContent).not.toMatch(/StationFireControl/);
      expect(stationWords('ConsoleEngineer')).toBe('Console Engineer');
    });

    it('the station row is labeled Station, and the look select starts with its prompt', () => {
      const { el, field } = panel(twoFaces());
      expect(el.querySelector('[data-row="station"]')!.children[0]!.textContent).toBe(TEXT.surface.finish.stationLabel);
      expect(field('look').children[0]!.textContent).toBe(TEXT.surface.finish.chooseLook);
      expect(field('look').children[0]!.value).toBe('');
    });
  });

  describe('choosing a Fade does the work at once (review of Tasks 3 and 4, item 5)', () => {
    const settle = (): Promise<void> => new Promise((r) => setTimeout(r, 0));
    const tied = (): api.Design => api.applyEdits(twoFaces(), [api.tieToSystem(ALL, 'shield')]).design;

    // What a fade, a new end and None do to faces that follow the edits: finish-fade.test.ts.
    it("Linear or Radial on Glow applies the faces' value and Fade to as one step each", async () => {
      const { h, field } = panel(api.applyEdits(twoFaces(), [api.setCornerGlow(ALL, [0x33, 0x66, 0x99])]).design);
      field('glowEnd').value = '#ffffff';
      field('glowFade').value = 'linear';
      field('glowFade').fire('change');
      await settle();
      expect(h.sent).toHaveLength(1);
      expect(h.sent[0]!.label).toBe(TEXT.surface.finish.steps.glow);
      expect(h.sent[0]!.edits).toHaveLength(1);
      expect(h.sent[0]!.edits[0]!.op).toBe('setCornerGlow');
      expect(h.sent[0]!.edits[0]!.args[1]).toMatchObject({ values: [[0x33, 0x66, 0x99], [255, 255, 255]] });
      field('glowFade').value = 'radial';
      field('glowFade').fire('change');
      await settle();
      expect(h.sent).toHaveLength(2);
      expect(h.sent[1]!.edits[0]!.args[1]).toMatchObject({ values: [[0x33, 0x66, 0x99], [255, 255, 255]], radius: expect.any(Number) });
    });

    it('the same for the effect intensity', async () => {
      const { h, field } = panel(api.applyEdits(tied(), [api.setEffectIntensity(ALL, 0.8)]).design);
      field('intensityEnd').value = '0.2';
      field('intensityFade').value = 'linear';
      field('intensityFade').fire('change');
      await settle();
      expect(h.sent).toHaveLength(1);
      expect(h.sent[0]!.label).toBe(TEXT.surface.finish.steps.intensity);
      expect(h.sent[0]!.edits[0]!.op).toBe('setEffectIntensity');
      expect(h.sent[0]!.edits[0]!.args[1]).toMatchObject({ values: [0.8, 0.2] });
    });

    it('with mixed values shown a Fade sends nothing and says why', async () => {
      const d = api.applyEdits(tied(), [api.setCornerGlow([{ part: 1, faces: [0] }], [255, 0, 0]), api.setEffectIntensity([{ part: 1, faces: [0] }], 0.5)]).design;
      const { h, dp, field, shown } = panel(d);
      expect(shown('glow')).toBe(TEXT.surface.mixed);
      expect(shown('intensity')).toBe(TEXT.surface.mixed);
      for (const v of ['linear', 'none']) {
        field('glowFade').value = v;
        field('glowFade').fire('change');
      }
      await settle();
      expect(h.sent).toEqual([]);
      expect(dp.said).toEqual([TEXT.surface.finish.fadeMixedGlow, TEXT.surface.finish.noneMixedGlow]);
      dp.said.length = 0;
      field('intensityFade').value = 'radial';
      field('intensityFade').fire('change');
      await settle();
      expect(h.sent).toEqual([]);
      expect(dp.said).toEqual([TEXT.surface.finish.fadeMixedIntensity]);
    });
  });

  describe("the eyedropper's reading shows with nothing picked (review of Tasks 3 and 4, item 6)", () => {
    const read = { texture: null, textureName: 'Deck sign', finish: { opacity: 0.5 } } as never;
    it('the From face row shows outside the hidden rows, Apply to picked grayed with the reason until faces are picked', () => {
      const { p, el } = panel(twoFaces(), []);
      const row = el.querySelector('[data-row="fromFace"]')!;
      const apply = el.querySelector('[data-action="applyRead"]')!;
      expect(row.hidden).toBe(true);
      p.fromFace(read);
      expect(el.querySelector('.fin-rows')!.hidden).toBe(true);
      expect(el.querySelector('.fin-rows')!.querySelector('[data-row="fromFace"]')).toBeNull();
      expect(row.hidden).toBe(false);
      expect(el.querySelector('.from-face')!.textContent).toContain('Deck sign');
      expect(apply.disabled).toBe(true);
      expect(apply.title).toBe(TEXT.surface.finish.applyNeedsFaces);
      // Faces picked: the same row, Apply ready.
      p.show(ALL);
      expect(row.hidden).toBe(false);
      expect(apply.disabled).toBe(false);
      expect(apply.title).toBe('');
      // And picked away again.
      p.show([]);
      expect(apply.disabled).toBe(true);
      p.fromFace(null);
      expect(row.hidden).toBe(true);
    });

    it("the eyedropper's tip names the From face row, not a swatch", () => {
      expect(TEXT.surface.eyedropper.tip).not.toMatch(/swatch/i);
      expect(TEXT.surface.eyedropper.tip).toContain(TEXT.surface.finish.fromFace);
    });
  });

  it('the preview buttons set the view state, never the design, and show the state now', () => {
    let state: api.EffectState = 'live';
    const { el, h, dp, p } = panel(twoFaces(), ALL, { effectState: () => state, setPreview: (s) => void (state = s) });
    const on = (): string[] => el.querySelectorAll('[data-preview]').filter((b) => b.classList.contains('on')).map((b) => b.dataset.preview!);
    expect(on()).toEqual([]);
    for (const s of ['off', 'low', 'high'] as const) {
      el.querySelector(`[data-preview="${s}"]`)!.click();
      expect(on()).toEqual([s]);
    }
    expect(h.sent).toHaveLength(0);
    void dp;
    // The header set it back to Live: the panel follows when told.
    state = 'live';
    p.refreshPreview();
    expect(on()).toEqual([]);
  });
});
