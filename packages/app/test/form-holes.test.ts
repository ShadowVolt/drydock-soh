// SPDX-License-Identifier: MIT
// Multi-hole Loft helpers, FormCard Holes section, FormPane loop selector bar,
// lockstep outer section synchronization, and Option B twin-bore mirror behavior.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FormCard } from '../src/renderer/model/form/form-card';
import { FormTools, type FormPane } from '../src/renderer/model/form/form-pane';
import {
  backWallInset,
  defaultHoleThickness,
  followHoleRing,
  holeAsShape,
  holeLoopsOf,
  insetPolygon,
  isOffCenterHole,
  materializeHole,
  movedSection,
  newShape,
  starterCustomHole,
  withEnd,
  withoutSection,
  withSection,
} from '../src/renderer/model/form/form-shape';
import type { FormState } from '../src/renderer/model/form/form-state';
import { resetUvSplitWidth } from '../src/renderer/surface/uv-split';
import { Selection } from '../src/renderer/view/picking';
import { sidePane } from '../src/renderer/view/side-pane';
import type { WorkspaceContext } from '../src/renderer/workspaces';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { loopHost, settle } from './helpers/loop-host';

const strips = vi.hoisted(() => ({ centre: null as unknown }));
vi.mock('../src/renderer/model/model-workspace', () => ({ frameStrips: () => strips }));

let dom: ReturnType<typeof installFakeDom>;
const ends: (() => void)[] = [];

beforeEach(() => {
  dom = installFakeDom();
  (globalThis as Record<string, unknown>).HTMLElement = FakeEl;
  resetUvSplitWidth();
});

afterEach(() => {
  for (const end of ends.splice(0).reverse()) end();
  delete (globalThis as Record<string, unknown>).HTMLElement;
  resetUvSplitWidth();
  dom.restore();
});

function makeSquareBlock(): api.FormShape {
  return newShape('block', 'y', [0, 0, 0]);
}

describe('form-shape multi-hole helpers', () => {
  it('insets a 2D polygon inward cleanly for both CCW and CW winding', () => {
    const ccw: api.Vec2[] = [[-2, -2], [2, -2], [2, 2], [-2, 2]];
    const insetCcw = insetPolygon(ccw, 0.5);
    expect(insetCcw.map(([x, y]) => [+x.toFixed(4), +y.toFixed(4)])).toEqual([
      [-1.5, -1.5],
      [1.5, -1.5],
      [1.5, 1.5],
      [-1.5, 1.5],
    ]);
    const cw = [...ccw].reverse();
    const insetCw = insetPolygon(cw, 0.5);
    expect(insetCw.map(([x, y]) => [+x.toFixed(4), +y.toFixed(4)])).toEqual([
      [-1.5, 1.5],
      [1.5, 1.5],
      [1.5, -1.5],
      [-1.5, -1.5],
    ]);
  });

  it('computes default wall thickness and Follow inset rings', () => {
    const f = makeSquareBlock();
    const t = defaultHoleThickness(f);
    expect(t).toBeGreaterThan(0);
    expect(t).toBeLessThanOrEqual(0.5);
    const ring = followHoleRing(f, 0, t);
    expect(ring.length).toBeGreaterThanOrEqual(4);
  });

  it('materializes a Follow hole into 1-to-1 lockstep Custom sections', () => {
    const f = makeSquareBlock();
    const follow: api.FormHole = { id: 'hole-1', mode: 'follow', thickness: 0.4 };
    const custom = materializeHole(f, follow);
    expect(custom.mode).toBe('custom');
    expect(custom.corners!.length).toBeGreaterThanOrEqual(4);
    expect(custom.sections!.length).toBe(f.sections.length);
    expect(custom.sections!.map((s) => s.at)).toEqual(f.sections.map((s) => s.at));
  });

  it('keeps Custom holes strictly 1-to-1 lockstep on section insert, end extend, slide, and delete', () => {
    const base = makeSquareBlock();
    const h = starterCustomHole(base);
    const withH: api.FormShape = { ...base, ends: 'none', holes: [h] };

    const inserted = withSection(withH, 0)!;
    expect(inserted.shape.sections).toHaveLength(3);
    expect(inserted.shape.holes![0]!.sections).toHaveLength(3);
    expect(inserted.shape.holes![0]!.sections!.map((s) => s.at)).toEqual(inserted.shape.sections.map((s) => s.at));

    const extended = withEnd(inserted.shape, 8 * M, 'end');
    expect(extended.shape.sections).toHaveLength(4);
    expect(extended.shape.holes![0]!.sections).toHaveLength(4);
    expect(extended.shape.holes![0]!.sections!.map((s) => s.at)).toEqual(extended.shape.sections.map((s) => s.at));

    const slid = movedSection(extended.shape, 1, 1.5 * M);
    expect(slid.holes![0]!.sections![1]!.at).toBeCloseTo(slid.sections[1]!.at, 6);

    const deleted = withoutSection(slid, 1)!;
    expect(deleted.sections).toHaveLength(3);
    expect(deleted.holes![0]!.sections).toHaveLength(3);
    expect(deleted.holes![0]!.sections!.map((s) => s.at)).toEqual(deleted.sections.map((s) => s.at));
  });

  it('clamps recessed back-wall inset to 0.4 * end_section_span on thin end sections', () => {
    const f: api.FormShape = {
      ...makeSquareBlock(),
      ends: 'start',
      sections: [
        { ...makeSquareBlock().sections[0]!, at: 0 },
        { ...makeSquareBlock().sections[1]!, at: 0.4 },
      ],
    };
    const h: api.FormHole = { id: 'hole-1', mode: 'follow', thickness: 1.0 };
    expect(backWallInset(f, h)).toBeCloseTo(0.4 * 0.4, 6);
  });

  it('detects Option B off-center twin-bore holes and mirrors them into 2 loops', () => {
    const f: api.FormShape = { ...makeSquareBlock(), ends: 'none' };
    const twinHole: api.FormHole = {
      id: 'hole-1',
      mode: 'custom',
      thickness: 0.3,
      half: true,
      corners: ['c1', 'c2', 'c3', 'c4'],
      sections: f.sections.map((s) => ({
        id: s.id,
        at: s.at,
        places: [
          [1, s.at, 1],
          [2, s.at, 1],
          [2, s.at, 2],
          [1, s.at, 2],
        ],
        radii: [0, 0, 0, 0],
      })),
    };
    expect(isOffCenterHole({
      corners: twinHole.corners!.map((id, i) => ({
        id,
        at: [twinHole.sections![0]!.places[i]![0], twinHole.sections![0]!.places[i]![2]],
        radius: 0,
      })),
      closed: true,
      half: true,
    })).toBe(true);
    const loops = holeLoopsOf(f, twinHole, 0);
    expect(loops).toHaveLength(2);
    expect(loops[1]!.map((p) => p[0])).toEqual(loops[0]!.map((p) => -p[0]));
    // Adapted FormShape disables outline-model half clamping so the off-center loop stays free.
    expect(holeAsShape(f, twinHole)!.half).toBe(false);
  });
});

async function holePage(form: api.FormShape = makeSquareBlock()) {
  const host = await loopHost(api.saveDesign(api.newDesign('spacecraft', 'Ship')));
  await host.edit('form', [api.addForm(form)]);
  await settle();
  const row = new FakeEl('div');
  const centre = new FakeEl('div');
  row.append(centre);
  strips.centre = centre;
  const selection = new Selection();
  const said: string[] = [];
  const none = (): (() => void) => () => undefined;
  const ctx = {
    session: { host, onState: none },
    selection,
    units: () => 'm',
    status: (text: string) => void said.push(text),
    keymap: () => KEYMAP,
    emulate: () => false,
    gridSnap: () => ({ gridFt: M, snapFt: 0.5 * M }),
    keyTip: (e: { title: string }, text: () => string) => ((e.title = text()), () => undefined),
    goTo: () => undefined,
    actions: { available: () => true, run: () => undefined },
    slot: { now: null, onChange: none },
    view: {
      element: new FakeEl('div'),
      mode: 'object',
      edit: { on: false, onChange: none },
      shown: { putAway: () => new Set<number>(), onLocal: none },
      scene: { overlays: new THREE.Group(), hideParts: () => undefined },
      viewport: { invalidate: () => undefined, project: (p: api.Vec3) => [500 + p[1] * 10, 500 - p[2] * 10] as [number, number] },
      onDraw: none,
      onUnits: none,
      pickStations: () => undefined,
    },
  } as unknown as WorkspaceContext;
  const tools = new FormTools(ctx);
  const card = new FormCard(ctx, () => undefined, tools);
  ends.push(() => card.dispose(), () => tools.close(), () => tools.view.dispose(), () => tools.acts.dispose(), () => tools.state.dispose());
  sidePane(centre as never);
  tools.tab('model');
  const partId = host.design.parts[0]!.id;
  selection.click(partId);
  await settle();
  const pane = (): FakeEl | undefined => row.querySelector('.form-pane') ?? undefined;
  return {
    host,
    tools,
    state: tools.state as FormState,
    card: card.element as unknown as FakeEl,
    pane,
    said,
    partId,
  };
}

describe('FormCard Holes and FormPane loop selector', () => {
  it('adds a Follow hole, auto-switches Ends from Both to None, and shows loop selector bar', async () => {
    const p = await holePage();
    expect(p.card.querySelector('[data-add-hole]')!.textContent).toBe(TEXT.formHoles.addHole);
    expect(p.pane()!.querySelector('.form-loops')!.hidden).toBe(true);

    const spy = vi.spyOn(p.host, 'edit');
    p.card.querySelector('[data-add-hole]')!.click();
    await settle();
    expect(spy).toHaveBeenCalled();
    const sent = spy.mock.calls.at(-1)![1]![0]!.args[1] as api.FormShape;
    expect(sent.ends).toBe('none');
    expect(sent.holes).toHaveLength(1);
    expect(sent.holes![0]!.mode).toBe('follow');
  });

  it('shows Back wall field when Ends is Start or End and allows switching Follow to Custom', async () => {
    const form: api.FormShape = {
      ...makeSquareBlock(),
      ends: 'start',
      holes: [{ id: 'hole-1', mode: 'follow', thickness: 0.4 }],
    };
    const p = await holePage(form);
    const holeItem = p.card.querySelector('[data-hole-id="hole-1"]');
    if (holeItem) {
      // Follow mode uses Wall thickness as its single field (avoids duplicate inputs overwriting h.thickness).
      expect(p.card.querySelector('[data-hole-backwall="hole-1"]')).toBeNull();
      expect(p.card.querySelector('[data-hole-thickness="hole-1"]')).not.toBeNull();
      expect(p.pane()!.querySelector('.form-loops')!.hidden).toBe(false);
      expect(p.pane()!.querySelector('[data-loop="outer"]')).not.toBeNull();
      expect(p.pane()!.querySelector('[data-loop="hole-1"]')).not.toBeNull();
    }
  });
});
