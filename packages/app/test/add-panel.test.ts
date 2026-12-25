// SPDX-License-Identifier: MIT
// The adjust-last panel's run without the DOM (renderer/model/add-panel.ts AddRun): the first add is one step, each
// row change amends that step in place, one amend at a time, at the version the panel's own last reply gave. Another
// step (the user's, Claude's, an undo) closes it; a save, a cursor move or a reference rename leaves it open, and its
// own amend's step event coming before the reply doesn't close it (pre-flight F2).
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { AddMemory, AddPanel, AddRun, shapeRows, shapeRun } from '../src/renderer/model/add-panel';
import { addDefaults, type AddOptions } from '../src/renderer/model/add-shapes';
import { FEET_PER_METER } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';
import { loopDoc, settle } from './helpers/loop-host';
import { sampleBytes } from './helpers/sample';

type ChangeFn = (e: api.ChangeEvent, by: 'user' | 'claude') => void;

/**
 * A host that keeps a version as the check host does: an edit or an amend at the last step's version makes a step one
 * version on, sends its step event and then replies; a step of Claude's (`claudeStep`) moves it on too. `eventFirst`
 * sends an amend's step event before its reply sets lastVersion (F2); `stale` answers the next amend 'stale'.
 */
function stubHost(o: { eventFirst?: boolean } = {}) {
  const fns = new Set<ChangeFn>();
  const h = {
    version: 0,
    lastVersion: null as number | null,
    lastStepVersion: null as number | null,
    companion: api.EMPTY_COMPANION,
    cursor: [0, 0, 0] as api.Vec3,
    stale: false,
    edits: [] as string[],
    amends: [] as { version: number; label: string; edits: readonly api.Edit[] }[],
    saves: 0,
    onChange(fn: ChangeFn) {
      fns.add(fn);
      return () => void fns.delete(fn);
    },
    step(by: 'user' | 'claude', change: api.ChangeEvent) {
      h.version += 1;
      h.lastStepVersion = h.version;
      for (const fn of [...fns]) fn(change, by);
    },
    async edit(label: string) {
      h.edits.push(label);
      await Promise.resolve();
      h.step('user', { kind: 'parts', added: [7], removed: [], changed: [] });
      h.lastVersion = h.version;
      return { kind: 'parts', added: [7], removed: [], changed: [] } as api.ChangeEvent;
    },
    async amend(version: number, label: string, edits: readonly api.Edit[]) {
      h.amends.push({ version, label, edits });
      await Promise.resolve();
      if (h.stale || version !== h.lastStepVersion) return 'stale' as const;
      const change: api.ChangeEvent = { kind: 'parts', added: [], removed: [], changed: [7] };
      if (o.eventFirst) {
        h.step('user', change);
        await Promise.resolve();
        h.lastVersion = h.version;
      } else {
        h.version += 1;
        h.lastVersion = h.version;
        // The event comes a moment after the reply.
        void Promise.resolve().then(() => {
          h.lastStepVersion = h.version;
          for (const fn of [...fns]) fn(change, 'user');
        });
      }
      return change;
    },
    async save() {
      h.saves++;
    },
    async setCursor(at: api.Vec3) {
      h.cursor = at;
      return true;
    },
  };
  return h;
}

/** A cylinder's run over `host`, with what it was told kept. */
function cylinder(host: ReturnType<typeof stubHost>) {
  const told = { closed: 0, took: [] as api.ChangeEvent[] };
  const run = shapeRun(host as never, 'cylinder', [0, 0, 0], {
    closed: () => told.closed++,
    took: (c) => told.took.push(c),
  });
  return { run, told };
}

/** The heights of the points of the body that an edit adds, lowest first. */
const heightsOf = (e: readonly api.Edit[]): number[] => {
  const { frame, points } = e[0]!.args[0] as api.BodyShape;
  return points.map((p) => api.applyPoint(frame, p.at)[2]).sort((a, b) => a - b);
};
const tallOf = (e: readonly api.Edit[]): number => heightsOf(e).at(-1)! - heightsOf(e)[0]!;

describe('the adjust-last panel', () => {
  it('a row change amends the step; a stale answer closes the panel and sends nothing more', async () => {
    const host = stubHost();
    const { run, told } = cylinder(host);
    expect(await run.start()).toBe(true);
    expect(host.edits).toEqual([TEXT.add.label(TEXT.add.cylinder)]);
    expect(told.took).toHaveLength(1);
    await run.set('heightFt', 8);
    expect(host.amends).toHaveLength(1);
    expect(host.amends[0]!.version).toBe(1);
    expect(host.amends[0]!.label).toBe(TEXT.add.label(TEXT.add.cylinder));
    // The body is made anew from the number.
    expect(host.amends[0]!.edits.map((e) => e.op)).toEqual(['addBody']);
    expect(tallOf(host.amends[0]!.edits)).toBeCloseTo(8, 9);
    await settle();
    expect(run.open).toBe(true);
    // The next one is asked at the version its own reply gave.
    await run.set('heightFt', 9);
    expect(host.amends[1]!.version).toBe(2);
    await settle();
    host.stale = true;
    await run.set('heightFt', 10);
    expect(run.open).toBe(false);
    expect(told.closed).toBe(1);
    await run.set('heightFt', 12);
    expect(host.amends).toHaveLength(3);
  });

  it('sends one amend at a time: changes made while one is out go in one more amend after it, with the latest values', async () => {
    const host = stubHost();
    const { run } = cylinder(host);
    await run.start();
    const a = run.set('heightFt', 8);
    const b = run.set('heightFt', 9);
    const c = run.set('radiusFt', 2);
    await Promise.all([a, b, c]);
    await settle();
    expect(host.amends.map((x) => x.version)).toEqual([1, 2]);
    expect(run.values.heightFt).toBe(9);
    expect(run.values.radiusFt).toBe(2);
    expect(run.open).toBe(true);
  });

  it('a value core refuses shows its words under the row and keeps the last part built', async () => {
    const host = stubHost();
    const told = { closed: 0 };
    const run = shapeRun(host as never, 'capsule', [0, 0, 0], { closed: () => told.closed++, took: () => undefined });
    await run.start();
    await run.set('heightFt', 0.5);
    // The panel's own check comes first: nothing was sent, the row says core's words, and the rows show the part as built.
    expect(host.amends).toHaveLength(0);
    expect(run.refusal?.key).toBe('heightFt');
    expect(run.refusal?.say('ft')).toBe(TEXT.add.atLeastTwiceRadius('3.281 ft'));
    expect(run.values.heightFt).toBe(addDefaults('capsule').heightFt);
    expect(run.open).toBe(true);
    // The next good change clears it and amends.
    await run.set('heightFt', 10);
    expect(run.refusal).toBeNull();
    expect(host.amends).toHaveLength(1);
    // A refusal the panel doesn't check first is core's words, without the call that names it.
    const wedge = shapeRun(stubHost() as never, 'wedge', [0, 0, 0], { closed: () => undefined, took: () => undefined });
    await wedge.start();
    await wedge.set('slope', 'up');
    expect(wedge.refusal?.key).toBe('slope');
    expect(wedge.refusal?.say('m')).toMatch(/slope/i);
    expect(wedge.refusal?.say('m')).not.toMatch(/shapeBody/);
  });

  // Final review I1: the panel shows lengths in the window's unit, so a length it refuses is said in that unit too,
  // rounded as the rows show it, never core's feet.
  it("a refused length is said in the window's unit, rounded as the rows show it, with the unit", async () => {
    const m = (x: number) => x * FEET_PER_METER;
    const host = stubHost();
    const run = shapeRun(host as never, 'capsule', [0, 0, 0], { closed: () => undefined, took: () => undefined });
    await run.start();
    await run.set('radiusFt', m(0.5)); // the default: one amend, the same part
    await run.set('heightFt', m(0.6));
    expect(run.refusal?.key).toBe('heightFt');
    expect(run.refusal?.say('m')).toBe(TEXT.add.atLeastTwiceRadius('1.00 m'));
    expect(run.refusal?.say('ft')).toBe(TEXT.add.atLeastTwiceRadius('3.281 ft'));
    // The radius past half the height (2 m): said under the radius.
    await run.set('radiusFt', m(1.5));
    expect(run.refusal?.key).toBe('radiusFt');
    expect(run.refusal?.say('m')).toBe(TEXT.add.atMostHalfHeight('1.00 m'));
    // A length of 0 or less.
    await run.set('radiusFt', m(-1));
    expect(run.refusal?.say('m')).toBe(TEXT.add.moreThanZero(TEXT.add.radius));
    expect(host.amends).toHaveLength(1);
    expect(run.values).toEqual(addDefaults('capsule'));

    const torus = shapeRun(stubHost() as never, 'torus', [0, 0, 0], { closed: () => undefined, took: () => undefined });
    await torus.start();
    await torus.set('tubeRadiusFt', m(1.2));
    expect(torus.refusal?.key).toBe('tubeRadiusFt');
    expect(torus.refusal?.say('m')).toBe(TEXT.add.lessThanRing('1.00 m'));
    await torus.set('ringRadiusFt', m(0.2));
    expect(torus.refusal?.key).toBe('ringRadiusFt');
    expect(torus.refusal?.say('m')).toBe(TEXT.add.moreThanTube('0.25 m'));

    const box = shapeRun(stubHost() as never, 'box', [0, 0, 0], { closed: () => undefined, took: () => undefined });
    await box.start();
    await box.set('sizeFt', [m(2), 0, m(2)]);
    expect(box.refusal?.say('m')).toBe(TEXT.add.moreThanZero(TEXT.add.size));
  });

  it("a save and a cursor move leave the panel open; Claude's step closes it", async () => {
    const host = stubHost();
    const { run, told } = cylinder(host);
    await run.start();
    await host.save();
    await host.setCursor([4, 5, 6]);
    await run.set('heightFt', 8);
    await settle();
    expect(host.amends).toHaveLength(1);
    expect(run.open).toBe(true);
    // The part stays where it was added: the cursor's move doesn't move it.
    expect(heightsOf(host.amends[0]!.edits)[0]).toBeCloseTo(-4, 9);
    host.step('claude', { kind: 'parts', added: [], removed: [], changed: [2] });
    expect(run.open).toBe(false);
    expect(told.closed).toBe(1);
    await run.set('heightFt', 9);
    expect(host.amends).toHaveLength(1);
  });

  it("its own amend's step event may come before the reply: the panel stays open (pre-flight F2)", async () => {
    const host = stubHost({ eventFirst: true });
    const { run } = cylinder(host);
    await run.start();
    await run.set('heightFt', 8);
    await run.set('heightFt', 9);
    await settle();
    expect(run.open).toBe(true);
    expect(host.amends.map((x) => x.version)).toEqual([1, 2]);
    // A step that comes while an amend is out, after it, closes the panel once the reply is in.
    const p = run.set('heightFt', 10);
    host.step('claude', { kind: 'parts', added: [], removed: [], changed: [2] });
    await p;
    expect(run.open).toBe(false);
  });

  it('a host that is gone (its worker restarted) closes the panel; it never amends a later host', async () => {
    const host = stubHost();
    const { run, told } = cylinder(host);
    await run.start();
    host.amend = async () => {
      throw new Error('This design was closed.');
    };
    await run.set('heightFt', 8);
    expect(run.open).toBe(false);
    expect(told.closed).toBe(1);
  });

  it('a refused first add makes no panel', async () => {
    const host = stubHost();
    host.edit = async () => {
      throw Object.assign(new Error('edit 1 (addPartOfType): no room'), { name: 'SohError' });
    };
    const { run } = cylinder(host);
    await expect(run.start()).rejects.toThrow(/no room/);
    expect(run.open).toBe(false);
  });

  it('a save that renames pictures leaves the panel open; an undo closes it', async () => {
    const doc = loopDoc();
    const { host } = await doc.open(sampleBytes(), null);
    await settle();
    const told = { closed: 0, took: [] as api.ChangeEvent[] };
    const run = shapeRun(host, 'box', [300, 0, 0], { closed: () => told.closed++, took: (c) => told.took.push(c) });
    expect(await run.start()).toBe(true);
    const id = (told.took[0] as unknown as { added: number[] }).added[0]!;
    await settle();
    const parts = host.design.parts.length;
    // The rename's step event comes, and it moves no history.
    await host.renameReferences({ 'a.png': 'references/a.png' });
    await settle();
    expect(run.open).toBe(true);
    await run.set('sizeFt', [10, 10, 10]);
    await settle();
    expect(run.open).toBe(true);
    expect(host.design.parts).toHaveLength(parts);
    expect(host.undoLabel).toBe(TEXT.add.label(TEXT.add.box));
    const p = api.getPart(host.design, id)!;
    const xs = p.faces.flatMap((f) => f.tris.flatMap((t) => t.map((v) => v.pos[0])));
    expect(Math.max(...xs) - Math.min(...xs)).toBeCloseTo(10, 9);
    await run.set('type', 'Mesh');
    await settle();
    expect(api.partTypeName(api.getPart(host.design, id)!.type)).toBe('Mesh');
    expect(host.undoLabel).toBe(TEXT.add.label(TEXT.add.box));
    // One undo takes the add away whole, and closes the panel.
    await host.undo();
    await settle();
    expect(run.open).toBe(false);
    expect(api.getPart(host.design, id) ?? null).toBeNull();
  });

  it('a kit piece run places the first piece and a change of piece or group amends it', async () => {
    const lib = api.applyEdits(api.newDesign('spacecraft', 'Kit'), [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 1]) }, undefined, { group: 'chair' }),
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 2, 1]) }, undefined, { group: 'table' }),
    ]).design;
    const host = stubHost();
    const run = AddRun.kit(host as never, lib, [10, 0, 5], { closed: () => undefined, took: () => undefined });
    expect(run.pieces.map((p) => p.name)).toEqual(['chair', 'table']);
    expect(run.values).toEqual({ piece: 'chair', group: 'chair' });
    await run.start();
    expect(host.edits).toEqual([TEXT.add.label(TEXT.add.kitPiece)]);
    // A new piece takes its own name as the group while the group was the old piece's name.
    await run.set('piece', 'table');
    expect(run.values).toEqual({ piece: 'table', group: 'table' });
    await run.set('group', 'Mess table');
    await run.set('piece', 'chair');
    expect(run.values).toEqual({ piece: 'chair', group: 'Mess table' });
    const last = host.amends.at(-1)!.edits[0]!;
    expect(last.op).toBe('placeKit');
    expect(last.args[1]).toEqual([{ piece: 'chair', matrix: api.translation([9, -1, 5]), group: 'Mess table' }]);
  });
});

// The options a shape run starts with are its kind's defaults.
it("a shape run starts from the kind's defaults", () => {
  const { run } = cylinder(stubHost());
  expect(run.values).toEqual(addDefaults('cylinder') satisfies AddOptions);
});

// Edit › Repeat Last adds a shape again with the values last set in its panel, as Blender reruns an operator with its
// last-used properties.
describe('what Repeat Last adds again with', () => {
  it('a run tells what it built: the first add, then each amend core took, never a refused value', async () => {
    const host = stubHost();
    const built: unknown[] = [];
    const run = shapeRun(host as never, 'cylinder', [0, 0, 0], { closed: () => undefined, took: () => undefined, built: (v) => void built.push(v) });
    await run.start();
    expect(built).toEqual([addDefaults('cylinder')]);
    await run.set('heightFt', 8);
    await settle();
    expect(built.at(-1)).toEqual({ ...addDefaults('cylinder'), heightFt: 8 });
    await run.set('radiusFt', -1); // refused: nothing new built
    await settle();
    expect(built).toHaveLength(2);
  });

  it('a shape run started from given values builds with them; a kit run starts from a given piece and group', async () => {
    const values: AddOptions = { ...addDefaults('cylinder'), heightFt: 8, radiusFt: 2 };
    const host = stubHost();
    const run = shapeRun(host as never, 'cylinder', [0, 0, 0], { closed: () => undefined, took: () => undefined }, values);
    expect(run.values).toEqual(values);
    const lib = api.applyEdits(api.newDesign('spacecraft', 'Kit'), [
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [2, 2, 1]) }, undefined, { group: 'chair' }),
      api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [4, 2, 1]) }, undefined, { group: 'table' }),
    ]).design;
    const kit = AddRun.kit(stubHost() as never, lib, [0, 0, 0], { closed: () => undefined, took: () => undefined }, { piece: 'table', group: 'Mess table' });
    expect(kit.values).toEqual({ piece: 'table', group: 'Mess table' });
    // A piece the library no longer has falls back to its first.
    const gone = AddRun.kit(stubHost() as never, lib, [0, 0, 0], { closed: () => undefined, took: () => undefined }, { piece: 'sofa', group: 'sofa' });
    expect(gone.values).toEqual({ piece: 'chair', group: 'chair' });
  });

  it("the window's memory gives each kind's last built values, its defaults before any, and the last kit piece", () => {
    const m = new AddMemory();
    expect(m.shape('sphere')).toEqual(addDefaults('sphere'));
    m.keepShape('sphere', { ...addDefaults('sphere'), radiusFt: 4 });
    expect(m.shape('sphere').radiusFt).toBe(4);
    expect(m.shape('box')).toEqual(addDefaults('box'));
    expect(m.kit()).toBeNull();
    const lib = api.newDesign('spacecraft', 'Kit');
    m.keepKit(lib, { piece: 'chair', group: 'Mess' });
    expect(m.kit()).toEqual({ library: lib, values: { piece: 'chair', group: 'Mess' } });
    // Add › Prop's last values (prop library plan, Task 10).
    expect(m.prop()).toBeNull();
    m.keepProp({ prop: 'prop-2', linked: false, roomGroup: 'Mess', backGroup: null });
    expect(m.prop()).toEqual({ prop: 'prop-2', linked: false, roomGroup: 'Mess', backGroup: null });
  });
});

describe('a lazy run (Door › Edit Motion, door builder plan Task 14)', () => {
  /** A lazy run over `host` whose one value names the design, with what it was told kept. */
  function lazy(host: ReturnType<typeof stubHost>) {
    const told = { closed: 0, took: [] as api.ChangeEvent[], built: [] as unknown[] };
    const run = new AddRun<{ name: string }>(
      host as never,
      { label: () => TEXT.door.editStep, edits: (v) => [api.setDesignProperties({ name: v.name })] },
      { name: 'A' },
      { closed: () => told.closed++, took: (c) => told.took.push(c), built: (v) => told.built.push(v) },
      { lazy: true },
    );
    return { run, told };
  }

  it('a lazy run makes no step on start; the first change makes one edit, the next amends it', async () => {
    const host = stubHost();
    const { run, told } = lazy(host);
    // Open from the start, so the rows answer before any step.
    expect(run.open).toBe(true);
    expect(await run.start()).toBe(true);
    expect(host.edits).toEqual([]);
    expect(host.amends).toEqual([]);
    expect(told.took).toEqual([]);
    expect(told.built).toEqual([]);
    await run.set('name', 'B');
    await settle();
    expect(host.edits).toEqual([TEXT.door.editStep]);
    expect(host.amends).toEqual([]);
    expect(told.took).toHaveLength(1);
    expect(told.built).toEqual([{ name: 'B' }]);
    expect(run.open).toBe(true);
    await run.set('name', 'C');
    await settle();
    expect(host.edits).toHaveLength(1);
    expect(host.amends).toHaveLength(1);
    expect(host.amends[0]!.version).toBe(1);
    expect(host.amends[0]!.label).toBe(TEXT.door.editStep);
    expect(run.open).toBe(true);
    expect(told.closed).toBe(0);
  });

  it('a lazy run closes when another step comes before the first change', async () => {
    const host = stubHost();
    const { run, told } = lazy(host);
    await run.start();
    // A save or a cursor move makes no step: it stays open.
    await host.save();
    await host.setCursor([1, 2, 3]);
    expect(run.open).toBe(true);
    host.step('claude', { kind: 'parts', added: [9], removed: [], changed: [] });
    expect(run.open).toBe(false);
    expect(told.closed).toBe(1);
    host.step('user', { kind: 'parts', added: [10], removed: [], changed: [] });
    expect(told.closed).toBe(1);
    // Closed, a change sends nothing.
    await run.set('name', 'B');
    expect(host.edits).toEqual([]);
  });
});

describe("the panel's rows (AddPanel)", () => {
  /** A small stand-in for the page's DOM: enough elements for the panel to draw into, no layout. */
  class El {
    children: El[] = [];
    parent: El | null = null;
    dataset: Record<string, string> = {};
    listeners: Record<string, (e: unknown) => void> = {};
    className = '';
    id = '';
    textContent = '';
    title = '';
    value = '';
    type = '';
    spellcheck = false;
    disabled = false;
    classList = { toggle: () => undefined, add: () => undefined };
    constructor(readonly tag: string) {}
    append(...c: El[]): void {
      for (const x of c) {
        x.parent = this;
        this.children.push(x);
      }
    }
    replaceChildren(...c: El[]): void {
      this.children = [];
      this.append(...c);
    }
    remove(): void {
      if (this.parent) this.parent.children = this.parent.children.filter((x) => x !== this);
    }
    setAttribute(): void {}
    addEventListener(name: string, fn: (e: unknown) => void): void {
      this.listeners[name] = fn;
    }
    contains(): boolean {
      return false;
    }
    all(): El[] {
      return this.children.flatMap((c) => [c, ...c.all()]);
    }
    input(path: string): El {
      return this.all().find((e) => e.tag === 'input' && e.dataset.path === path)!;
    }
  }
  const g = globalThis as Record<string, unknown>;
  const saved: Record<string, unknown> = {};
  beforeEach(() => {
    for (const k of ['document', 'HTMLInputElement']) saved[k] = g[k];
    g.document = { createElement: (t: string) => new El(t), activeElement: null };
    g.HTMLInputElement = El;
  });
  afterEach(() => {
    for (const k of Object.keys(saved)) g[k] = saved[k];
  });

  const ctx = { units: () => 'm' as const } as never;
  const none = { closed: () => undefined, took: () => undefined };
  const shown = (ft: number): string => String(Math.round(ft / FEET_PER_METER * 1000) / 1000);

  it('a panel opened with no options shows each row\'s real value, and a change to Size amends the part', async () => {
    const host = stubHost();
    const run = shapeRun(host as never, 'box', [0, 0, 0], none);
    await run.start();
    const panel = new AddPanel(ctx, run as never, TEXT.add.box, shapeRows('box'));
    const root = panel.element as unknown as El;
    const size = addDefaults('box').sizeFt!;
    expect(root.all().some((e) => e.value === '[object Object]')).toBe(false);
    expect([0, 1, 2].map((i) => Number(root.input(`sizeFt.${i}`).value))).toEqual(size.map(shown).map(Number));
    const x = root.input('sizeFt.0');
    x.value = '5';
    x.listeners.change!({});
    await settle();
    expect(host.amends).toHaveLength(1);
    expect(run.values.sizeFt).toEqual([5 * FEET_PER_METER, size[1], size[2]]);
    expect(run.refusal).toBeNull();
    // The panel draws once more on a timer after a change; let it, while the stand-in DOM is still there.
    await new Promise((r) => setTimeout(r, 5));
    panel.dispose();
  });

  it('Sides is empty for a round shape and says so, takes a number, and is round again when it is emptied', async () => {
    const host = stubHost();
    const run = shapeRun(host as never, 'cylinder', [0, 0, 0], none);
    await run.start();
    const panel = new AddPanel(ctx, run as never, TEXT.add.cylinder, shapeRows('cylinder'));
    const root = panel.element as unknown as El;
    const type = async (text: string): Promise<void> => {
      const field = root.input('sides');
      field.value = text;
      field.listeners.change!({});
      await settle();
      // The panel draws once more on a timer after a change.
      await new Promise((r) => setTimeout(r, 5));
    };
    expect([root.input('sides').value, (root.input('sides') as unknown as { placeholder: string }).placeholder]).toEqual(['', TEXT.add.round]);
    await type('6');
    expect([run.values.sides, root.input('sides').value]).toEqual([6, '6']);
    expect(host.amends).toHaveLength(1);
    // Not a whole number, or none: said under the row, and nothing is sent.
    await type('6.5');
    await type('many');
    expect(host.amends).toHaveLength(1);
    // One the core refuses says why, and the shape stays as it was.
    await type('2');
    expect([run.refusal?.key, run.values.sides]).toEqual(['sides', 6]);
    expect(run.refusal?.say('m')).not.toMatch(/shapeBody/);
    expect(host.amends).toHaveLength(1);
    await type(TEXT.add.round.toLowerCase());
    expect(run.values.sides).toBeNull();
    await type('5');
    await type('');
    expect(run.values.sides).toBeNull();
    panel.dispose();
  });

  it("a panel's own valueOf still gives the rows their values", async () => {
    const host = stubHost();
    const run = shapeRun(host as never, 'box', [0, 0, 0], none);
    await run.start();
    const panel = new AddPanel(ctx, run as never, TEXT.add.box, shapeRows('box'), { valueOf: (k) => (k === 'sizeFt' ? [3 * FEET_PER_METER, 6 * FEET_PER_METER, 9 * FEET_PER_METER] : run.values[k]) });
    const root = panel.element as unknown as El;
    expect([0, 1, 2].map((i) => Number(root.input(`sizeFt.${i}`).value))).toEqual([3, 6, 9]);
    panel.dispose();
  });
});
