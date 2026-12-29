// SPDX-License-Identifier: MIT
// Interior discoverability: floor-height handle hint, default open Shape row, whatWords atHull summary,
// Edit Shape button, space-isolation viewport badge, entranceWith('none'), horizontal hatch probing without wall-snap hijack,
// and EntranceBody horizontal hatch defaults.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { FEET_PER_METER as M } from '../src/shared/grid-snap';
import { outlineOf } from '../src/shared/joint-math';
import { TEXT } from '../src/shared/text';
import { doorwayAt } from '../src/worker/interior/joints';
import { CardHead } from '../src/renderer/interior/column/card-head';
import { EntranceBody } from '../src/renderer/interior/column/entrance-body';
import { whatWords } from '../src/renderer/interior/column/card-what';
import { cardRowOpen } from '../src/renderer/interior/column/open-rows';
import { EntranceTool, entranceBuilds, entranceWith } from '../src/renderer/interior/entrance-tool';
import { lineFor } from '../src/renderer/interior/hands/line';
import { markFloorHeight } from '../src/renderer/interior/hands/ways';
import { FakeEl, installFakeDom } from './helpers/fake-dom';
import { columnsOf, hullBox, roomAt, saying, settle, under } from './helpers/column-ship';
import { handsRig, wall } from './helpers/hands-rig';

vi.mock('../src/renderer/interior/app-settings', () => ({
  appSettings: async () => ({ resizeWalked: 'leave', newRoomPictures: 'own' }),
  settingsSoFar: () => null,
  changeSettings: async () => true,
  hallwayEnds: () => ({}),
}));

const low = (s: string): string => s.charAt(0).toLowerCase() + s.slice(1);

describe('open-rows default', () => {
  it('opens the Shape (what) accordion by default while keeping other rows closed', () => {
    expect(cardRowOpen('what')).toBe(true);
    expect(cardRowOpen('down')).toBe(false);
    expect(cardRowOpen('light')).toBe(false);
    expect(cardRowOpen('joined')).toBe(false);
  });
});

describe('whatWords atHull summary', () => {
  const all = ['floor', 'walls', 'ceiling'] as const;
  const c = TEXT.interior.card;

  it('omits whole and includes non-default cut and trim hull overlap modes', () => {
    expect(whatWords({ hallway: false, plain: all, model: false, people: 'same', atHull: 'whole' })).toBe(c.kind.room);
    expect(whatWords({ hallway: false, plain: all, model: false, people: 'same', atHull: 'cut' })).toBe(`${c.kind.room}, ${low(c.hull.cut)}`);
    expect(whatWords({ hallway: false, plain: all, model: false, people: 'same', atHull: 'trim' })).toBe(`${c.kind.room}, ${low(c.hull.trim)}`);
    expect(whatWords({ hallway: true, plain: all, model: false, people: 'same', atHull: 'mixed' })).toBe(c.kind.hallway);
  });
});

describe('lineFor floor-height hint', () => {
  const T = TEXT.interior.hands;

  it('always displays Floor height for a marked floor-height handle, even on body area grabs (a\\d+)', () => {
    const piecesFloor = wall({ held: 'floor', of: 'p1.floor' });
    const bodyFloor = wall({ held: 'floor', of: 'a7' });
    expect(lineFor(piecesFloor, null, 'ft')).toBe(T.over.floor);
    expect(lineFor(bodyFloor, null, 'ft')).toBe(T.area);
    expect(lineFor(markFloorHeight(piecesFloor), null, 'ft')).toBe(T.floorHeight);
    expect(lineFor(markFloorHeight(bodyFloor), null, 'ft')).toBe(T.floorHeight);
  });
});

describe('Hands space-isolation badge', () => {
  it('shows a clickable badge when state.space !== both and resets to both on click', async () => {
    const core = { roomGrab: vi.fn(), pullMeans: vi.fn(), pullMade: vi.fn() };
    const r = await handsRig(core);
    try {
      const badge = r.element.querySelector('.hands-space-badge')!;
      expect(badge).toBeTruthy();
      expect(badge.hidden).toBe(true);

      r.state.setSpace('walked');
      expect(badge.hidden).toBe(false);
      expect(badge.textContent).toBe(TEXT.interior.hands.spaceBadge(TEXT.interior.hands.only.walked));

      r.state.setSpace('seen');
      expect(badge.hidden).toBe(false);
      expect(badge.textContent).toBe(TEXT.interior.hands.spaceBadge(TEXT.interior.hands.only.seen));

      badge.fire('click');
      expect(r.state.space).toBe('both');
      expect(badge.hidden).toBe(true);
    } finally {
      r.end();
    }
  });
});

describe('CardHead Edit Shape button', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    vi.stubGlobal('Element', FakeEl);
    vi.stubGlobal('HTMLElement', FakeEl);
    vi.stubGlobal('window', new EventTarget());
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    dom.restore();
  });

  it('runs mode.toggle for an editable room and grays with a reason for a hull-interior room', async () => {
    const x = await columnsOf([hullBox(), roomAt('Bridge', [4, 4, 2.7], [0, 8, 0.5])]);
    const head = x.put(new CardHead(x.d));
    x.state.pickRooms([x.room('Bridge')]);
    await settle();
    await settle();

    const btn = saying(head.element, TEXT.interior.room.editShape).find((e) => e.tagName.toLowerCase() === 'button')!;
    expect(btn).toBeTruthy();
    expect(btn.disabled).toBe(false);
    btn.fire('click');
    expect(x.ran).toContain('mode.toggle');

    // Simulate a hull-interior room record with a walked void part (remains editable via that void part).
    const key = x.room('Bridge');
    const rooms = x.host.companion.rooms!.rooms as Record<string, api.RoomRecord>;
    const original = rooms[key]!;
    rooms[key] = { ...original, seen: { kind: 'hull', ids: [1], at: [0, 0, 0] } };
    head.update(new Set(['rooms']));
    expect(btn.disabled).toBe(false);

    // Without a walked void part, a hull-interior room disables Edit Shape with the hull reason.
    const row = x.state.row(key)!;
    const origRow = x.state.row.bind(x.state);
    vi.spyOn(x.state, 'row').mockImplementation((id) => (id === key ? { ...row, walked: [] } : origRow(id)));
    rooms[key] = { ...original, seen: { kind: 'hull', ids: [1], at: [0, 0, 0] }, parts: original.parts.filter((p) => p.job !== 'walked') };
    head.update(new Set(['rooms']));
    expect(btn.disabled).toBe(true);
    expect(btn.title).toBe(TEXT.interior.shapeRoom.hull);
  });
});

describe('entranceWith("none") and EntranceTool', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    vi.stubGlobal('Element', FakeEl);
    vi.stubGlobal('HTMLElement', FakeEl);
    vi.stubGlobal('window', new EventTarget());
  });
  afterEach(() => {
    entranceWith(null);
    vi.unstubAllGlobals();
    dom.restore();
  });

  it('tracks entranceWith("none") via entranceBuilds(), renders Surface selector, warns on ramp/hatch, and sends { by: "none" }', async () => {
    const x = await columnsOf([hullBox(), roomAt('Bridge', [4, 4, 2.7], [0, 8, 0.5])]);
    Object.assign(x.d.ctx.view, { element: new FakeEl('div') });
    Object.assign(x.d.ctx.view.viewport, {
      onAfterRender: () => () => undefined,
      inFront: () => false,
      project: () => [0, 0],
      orbit: { target: [0, 0, 0] },
      feetPerPixelAt: () => 0.1,
    });
    entranceWith('none');
    expect(entranceBuilds()).toBe('none');

    const fakeHatch = {
      at: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -4 * M, 0, 0, 0, 1] as unknown as api.Mat4,
      outline: outlineOf('square', [4, 4], true),
      from: x.room('Bridge'),
      to: 'outside' as const,
      names: ['Bridge', null] as const,
      walls: [],
      line: null,
      hatch: true,
      drop: { groundFt: 6, blocked: false },
      tooFar: null,
    };

    const tool = new EntranceTool(x.d);
    try {
      expect(entranceBuilds()).toBe('none');
      const T = TEXT.interior.entrance;
      for (const label of [T.surfaces.auto, T.surfaces.wall, T.surfaces.hatch]) {
        expect(saying(tool.panel, label)).toHaveLength(1);
      }
      // Clicking with by === 'none' commits addEntrance with { by: 'none' }.
      const sent: api.Edit[] = [];
      vi.spyOn(x.host, 'edit').mockImplementation(async (_label, edits) => {
        if (typeof edits !== 'function') sent.push(...edits);
        return { kind: 'design', notes: [], warnings: [] };
      });
      vi.spyOn((tool as unknown as { aim: { at: () => Promise<unknown> } }).aim, 'at').mockResolvedValue(fakeHatch);
      tool.click([10, 10], { ctrl: false, shift: false });
      await settle();
      expect(sent).toHaveLength(1);
      expect(sent[0]!.op).toBe('addEntrance');
      expect(sent[0]!.args[1]).toEqual({ by: 'none' });

      // Hovering a horizontal hatch when opened as 'ramp' shows hatchNoRamp warning.
      tool.dispose();
      entranceWith('ramp');
      const rampTool = new EntranceTool(x.d);
      (rampTool as unknown as { aim: { now: unknown }; got(w: unknown, why: null): void }).aim.now = fakeHatch;
      (rampTool as unknown as { got(w: unknown, why: null): void }).got(fakeHatch, null);
      const tones = under(rampTool.panel).filter((e) => e.textContent === T.hatchNoRamp);
      expect(tones).toHaveLength(1);
      expect(tones[0]!.dataset.tone).toBe('warning');
      rampTool.dispose();
    } finally {
      tool.dispose();
    }
  });
});

describe('joints.ts horizontal hatch probing without wall-snap hijack', () => {
  it('places horizontal hatches on belly/roof in auto & hatch modes and respects wall mode', async () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'HatchShip') as never);
    // Hull: x in [-6m, 6m], y in [-13m, 13m], z in [-4m, 4m].
    // Room: 8m x 8m x 7m centered at (0, 0) with floor at z = -3.8m (0.2m above belly) and ceiling at z = +3.2m (0.8m below roof).
    const edits: api.Edit[] = [
      hullBox(),
      api.makeRoom(
        {
          starter: 'box',
          size: [8 * M, 8 * M, 7 * M],
          frame: [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -3.8 * M, 0, 0, 0, 1] as unknown as api.Mat4,
        },
        { name: 'Deck', surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' } },
      ),
    ];
    for (const e of edits) doc.apply(api.commandOf(e) as never);
    const on = { design: doc.design as unknown as api.Design, companion: doc.companion as unknown as api.Companion } as Parameters<typeof doorwayAt>[0];
    const outline = outlineOf('square', [4, 4], true);

    // 1. Clicking belly 3 ft inside the room rim (which previously got hijacked by reachFt=5 onto a vertical wall!)
    // Room wall is at x = 4m (~13.12 ft); hit at x = 10 ft is ~3.12 ft from wall (> 0.5 ft, < 5 ft).
    const bellyAuto = doorwayAt(on, {
      of: 'entrance',
      on: { at: [10, 0, -4 * M], normal: [0, 0, -1], part: null },
      outline,
      reachFt: 5,
      lineUpFt: null,
      surface: 'auto',
    });
    expect(bellyAuto).not.toBeNull();
    expect(bellyAuto!.hatch).toBe(true);
    expect(bellyAuto!.at[10]).toBeGreaterThan(0.8); // ventral: inward +z points up

    // 2. Clicking dorsal roof away from rim in auto mode -> dorsal hatch (inward +z points down).
    const roofAuto = doorwayAt(on, {
      of: 'entrance',
      on: { at: [0, 0, 4 * M], normal: [0, 0, 1], part: null },
      outline,
      reachFt: 5,
      lineUpFt: null,
      surface: 'auto',
    });
    expect(roofAuto).not.toBeNull();
    expect(roofAuto!.hatch).toBe(true);
    expect(roofAuto!.at[10]).toBeLessThan(-0.8); // dorsal: inward +z points down

    // 3. Clicking very close to the wall rim (~0.2 ft inside) with surface: 'hatch' -> NEVER hijacked to a wall!
    const nearRimHatch = doorwayAt(on, {
      of: 'entrance',
      on: { at: [4 * M - 0.2, 0, -4 * M], normal: [0, 0, -1], part: null },
      outline,
      reachFt: 5,
      lineUpFt: null,
      surface: 'hatch',
    });
    expect(nearRimHatch).not.toBeNull();
    expect(nearRimHatch!.hatch).toBe(true);

    // 4. Clicking center of belly (> reachFt from any wall) with surface: 'wall' -> null (no hatch fallback).
    const centerWallOnly = doorwayAt(on, {
      of: 'entrance',
      on: { at: [0, 0, -4 * M], normal: [0, 0, -1], part: null },
      outline,
      reachFt: 5,
      lineUpFt: null,
      surface: 'wall',
    });
    expect(centerWallOnly).toBeNull();
  });

  it('puts a door, an opening or a window clicked on the floor beside a wall into that wall, and away from the walls makes a hatch', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Deck') as never);
    const frame = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1] as unknown as api.Mat4;
    doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [20, 20, 10], frame }, { name: 'Deck', surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' } })) as never);
    const on = { design: api.loadDesign(api.saveDesign(doc.design as unknown as api.Design)), companion: doc.companion as unknown as api.Companion } as Parameters<typeof doorwayAt>[0];
    const floor = Object.values(on.companion.rooms!.rooms)[0]!.parts.flatMap((p) => (p.part === null ? [] : [p.part]))[0]!;
    const hatch = (of: 'door' | 'opening' | 'window', x: number): boolean | undefined =>
      doorwayAt(on, { of, on: { at: [x, 0, 0], normal: [0, 0, 1], part: floor }, outline: outlineOf('square', [3, 6.5]), reachFt: 2, lineUpFt: null })?.hatch;
    for (const of of ['door', 'opening', 'window'] as const) {
      expect(hatch(of, 9), `${of} beside the wall`).toBe(false);
      expect(hatch(of, 0), `${of} in the middle`).toBe(true);
    }
  });
});

describe('EntranceBody horizontal hatch defaults', () => {
  let dom: ReturnType<typeof installFakeDom>;
  beforeEach(() => {
    dom = installFakeDom();
    vi.stubGlobal('Element', FakeEl);
    vi.stubGlobal('HTMLElement', FakeEl);
    vi.stubGlobal('window', new EventTarget());
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    dom.restore();
  });

  it('defaults ventral hatch to ladder, dorsal hatch to none, and disables ramp & stairs with hatchNoRamp tooltip', async () => {
    const x = await columnsOf([hullBox(), roomAt('Bridge', [4, 4, 2.7], [0, 8, 0.5])]);
    const ventralAt = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, -4 * M, 0, 0, 0, 1] as unknown as api.Mat4;
    const dorsalAt = [1, 0, 0, 0, 0, -1, 0, 0, 0, 0, -1, 4 * M, 0, 0, 0, 1] as unknown as api.Mat4;
    await x.host.edit('mark-v', [api.markEntrance(x.room('Bridge'), ventralAt, [4, 4])]);
    await x.host.edit('mark-d', [api.markEntrance(x.room('Bridge'), dorsalAt, [4, 4])]);
    await settle();
    const keys = Object.keys(x.host.companion.rooms!.links);
    expect(keys).toHaveLength(2);
    const [vKey, dKey] = keys;
    const body = new EntranceBody(x.d);
    const T = TEXT.interior.entrance;
    const mkLink = (key: string, at: api.Mat4) => ({
      key, kind: 'entrance' as const, names: ['Bridge', null], rooms: [x.room('Bridge'), null], at: [at],
      gap: null, offers: [], planned: true, crew: true, part: null, owned: [], seat: null,
    });

    // Ventral hatch: defaults to Ladder, Ramp & Stairs disabled with hatchNoRamp tooltip
    body.show(mkLink(vKey!, ventralAt), true);
    const btn = (label: string) => saying(body.el, label).find((e) => e.tagName.toLowerCase() === 'button')!;
    expect(btn(T.by.ladder).classList.contains('on')).toBe(true);
    expect(btn(T.by.ramp).disabled).toBe(true);
    expect(btn(T.by.ramp).title).toBe(T.hatchNoRamp);
    expect(btn(T.by.stairs).disabled).toBe(true);
    expect(btn(T.by.stairs).title).toBe(T.hatchNoRamp);

    // Dorsal hatch: defaults to None, Ramp & Stairs disabled
    body.show(mkLink(dKey!, dorsalAt), true);
    expect(btn(T.by.none).classList.contains('on')).toBe(true);
    expect(btn(T.by.ramp).disabled).toBe(true);
    expect(btn(T.by.stairs).disabled).toBe(true);
  });
});
