// SPDX-License-Identifier: MIT
// Wave 2 Lane C viewport & discoverability polish:
// 1. GlassHull keeps hulls translucent during markEntrance while letting clicks hit the hull (pickHull: true).
// 2. Marks shows the hallway Twist ring without needing Rotate mode, and distinguishes bend (diamond) vs stretch (square) handles.
// 3. toolMenuChoices lists Interior job tools when `interior` is set, while keeping Model behavior unchanged.
// 4. RoomCorners hover hints share the unified PointerLine (`.hands-line`) pill with Hands.
import * as THREE from 'three';
import * as api from '@drydock-soh/core/api';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { KEYMAP } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { INK } from '../src/renderer/interior/draw';
import { dotStyle, Marks } from '../src/renderer/interior/hands/marks';
import { RoomCorners } from '../src/renderer/interior/hands/room-corners';
import { GlassHull, glassOf } from '../src/renderer/interior/look/glass-hull';
import { portalAt } from '../src/renderer/interior/hands/portal-hit';
import { ToolSlot } from '../src/renderer/frame/tool-slot';
import { toolMenuAction, toolMenuChoices } from '../src/renderer/view/tool-menu';
import { hitsAt } from '../src/renderer/view/picking';
import type { FakeEl } from './helpers/fake-dom';
import { handsRig, PX, wall, type HandsRig } from './helpers/hands-rig';
import { fakePage, HULL, room, standRig } from './helpers/stand-rig';

const core = vi.hoisted(() => ({ roomGrab: vi.fn(), pullMeans: vi.fn(), pullMade: vi.fn() }));
vi.mock('@drydock-soh/core/api', async (own) => ({ ...(await own<typeof import('@drydock-soh/core/api')>()), ...core }));

describe('GlassHull pickHull during Entrance / Hatch placement', () => {
  let page: ReturnType<typeof fakePage> | null = null;
  afterEach(() => {
    page?.restore();
    page = null;
  });

  it('glassOf with pickHull: true keeps hull faces in faces while excluding hull parts from through', async () => {
    page = fakePage();
    const r = await standRig(page, [HULL, room('Cabin', 0, -3, 0, 4, 6)]);
    const { design, companion } = r.host;
    const rooms = r.state.view!.rooms;

    const normal = glassOf(design, companion, rooms, () => [], new Set(), { hull: true, walls: false });
    expect(normal.faces.some((f) => f.part === 1)).toBe(true);
    expect(normal.through.has(1)).toBe(true);

    const pick = glassOf(design, companion, rooms, () => [], new Set(), { hull: true, walls: false, pickHull: true });
    expect(pick.faces.some((f) => f.part === 1)).toBe(true);
    expect(pick.through.has(1)).toBe(false);

    // Crew walls still remain in `through` even when `pickHull` is true.
    const crewPick = glassOf(design, companion, rooms, () => [], new Set(), { hull: true, walls: true, pickHull: true });
    expect(crewPick.faces.some((f) => f.part === 1)).toBe(true);
    expect(crewPick.through.has(1)).toBe(false);
    const cabinWall = rooms.find((x) => x.name === 'Cabin')!.own.find((id) => r.scene.object(id) !== null)!;
    expect(crewPick.through.has(cabinWall)).toBe(true);
    r.close();
  });

  it('GlassHull keeps hulls translucent during markEntrance while clicks can hit the hull', async () => {
    page = fakePage();
    const r = await standRig(page, [HULL, room('Cabin', 0, -3, 0, 4, 6)]);
    (r.d.ctx as { slot?: ToolSlot }).slot = new ToolSlot();
    const glass = new GlassHull(r.d);
    const off = r.state.onChange((what) => glass.update(what));
    r.element.append(glass.element as unknown as FakeEl);
    Object.defineProperty(glass.element, 'isConnected', { value: true, configurable: true });
    r.draw();

    // Outside any room, a ray hitting the hull passes through normally.
    const outerRay = new THREE.Ray(new THREE.Vector3(200, 39, 10), new THREE.Vector3(-1, 0, 0));
    expect(r.scene.glass(1, 0)).toBe(true);
    expect(r.scene.passes(1)).toBe(true);
    expect(hitsAt(r.scene, outerRay)).toEqual([]);

    // With markEntrance open, the hull stays translucent glass, but clicks hit it instead of passing through.
    r.state.openTool('markEntrance');
    r.draw();
    expect(r.scene.onlyBy).toBe('rooms');
    expect(r.scene.glass(1, 0)).toBe(true);
    expect(r.scene.passes(1)).toBe(false);
    expect(hitsAt(r.scene, outerRay)).toContain(1);

    // useShape still forces the hull solid.
    r.state.openTool('useShape');
    r.draw();
    expect(r.scene.glass(1, 0)).toBe(false);

    // Back to default interior tool, opening conformToSurface in ctx.slot makes the hull clickable while staying glass.
    r.state.openTool(null);
    r.draw();
    expect(r.scene.passes(1)).toBe(true);
    r.d.ctx.slot.open('conformToSurface', { element: null, dispose: () => undefined });
    r.draw();
    expect(r.scene.glass(1, 0)).toBe(true);
    expect(r.scene.passes(1)).toBe(false);
    expect(hitsAt(r.scene, outerRay)).toContain(1);
    r.d.ctx.slot.close('conformToSurface');
    r.draw();
    expect(r.scene.passes(1)).toBe(true);

    off();
    glass.dispose();
    r.close();
  });
});

describe('Marks Twist ring & distinct bend vs stretch handles', () => {
  let r: HandsRig | null = null;
  afterEach(() => {
    r?.end();
    r = null;
    for (const fn of Object.values(core)) fn.mockReset();
  });

  it('shows the Twist ring on hallway ends without needing Rotate mode, alongside the Extend arrow', async () => {
    const endGrab = wall({ held: 'end', of: 'end', at: [10, 0, 4], out: [1, 0, 0], up: [0, 0, 1] });
    core.roomGrab.mockImplementation(() => null);
    r = await handsRig(core);
    const marks = new Marks(r.d, r.held);
    r.state.pickRooms(['room-1']);
    r.held.pick(endGrab);

    // In Select mode (not Rotate!), both the pull arrow (+x from [500, 300] to [554, 300]) and the Twist ring (radius >= 56 px along y) are hit-testable.
    expect(r.pane.activeTool).toBe('select');
    expect(marks.at([530, 300])?.kind).toBe('arrow');
    expect(marks.at([500, 244])?.kind).toBe('ring');
    expect(marks.at([500, 356])?.kind).toBe('ring');
    expect(r.hands.says([500, 244])).toBe(TEXT.interior.hands.ring);

    // In Rotate mode, the ring stays visible and the pull arrow hides.
    r.pane.activeTool = 'rotate';
    r.state.pickRooms(['room-1']);
    marks.update(new Set(['rooms']));
    expect(marks.at([530, 300])).toBeNull();
    expect(marks.at([500, 244])?.kind).toBe('ring');

    marks.dispose();
  });

  it('distinguishes bend (diamond, gold) vs stretch (square, cyan) handle styles and highlights to INK.hot on hover', async () => {
    const bendGrab = wall({ held: 'middle', of: 'l1' });
    const stretchGrab = wall({ held: 'stretch', of: 'p1.1' });

    expect(dotStyle({ grab: bendGrab }, false)).toEqual({ shape: 'diamond', color: INK.bend });
    expect(dotStyle({ grab: bendGrab }, true)).toEqual({ shape: 'diamond', color: INK.hot });
    expect(dotStyle({ grab: stretchGrab, end: 0 }, false)).toEqual({ shape: 'square', color: INK.stretch });
    expect(dotStyle({ grab: stretchGrab, end: 1 }, true)).toEqual({ shape: 'square', color: INK.hot });
    expect(INK.bend).not.toBe(INK.stretch);

    // Verify Marks renders outline segments in 'hand dots' for both stretch and bend marks.
    const hallway = {
      name: 'Hallway', frame: api.identity(), gravity: [], parts: [], inside: [], walked: 'seen',
      seen: { kind: 'run', run: { start: [0, 0, 0], closed: false, width: 6, height: 8, legs: [{ id: 'l1', to: [0, 20, 0], roll: 0 }] } },
    };
    core.roomGrab.mockImplementation((_d: unknown, _c: unknown, a: api.GrabAsk) => (a.of === 'l1' ? bendGrab : null));
    r = await handsRig(core, { rooms: { 'room-1': hallway } });
    r.state.pickRooms(['room-1']);
    r.held.pick(wall({ held: 'wall', of: 'p1.1', whole: true }));

    // 'hand dots' holds the Sketchpad's solid LineSegments (diamond for l1 + 2 squares for wall stretch ends = 3 * 4 = 12 segments = 24 vertices).
    const dotsGroup = r.overlay.getObjectByName('hand dots')!;
    const lines = dotsGroup.children.find((o) => o instanceof THREE.LineSegments && o.visible) as THREE.LineSegments | undefined;
    expect(lines).toBeDefined();
    expect(lines!.geometry.getAttribute('position').count).toBe(24);
  });
});

describe('toolMenuChoices on Interior vs Model', () => {
  it('returns the active Interior job tools with a separator and without Loft/Hull tools', () => {
    const layout = toolMenuChoices({ loft: false, hull: 'object', interior: 'layout' }, KEYMAP);
    expect(layout.some((c) => c.id === 'loft' || c.id.startsWith('hull.'))).toBe(false);
    const layoutTools = layout.filter((c) => c.id.startsWith('interior.'));
    expect(layoutTools.map((c) => c.id)).toEqual([
      'interior.block',
      'interior.outline',
      'interior.platformBox',
      'interior.platformCorners',
      'interior.wholeFloor',
      'interior.corridor',
      'interior.door',
      'interior.opening',
      'interior.window',
      'interior.steps',
      'interior.lift',
      'interior.markEntrance',
    ]);
    expect(layoutTools[0]).toMatchObject({ separator: true, label: TEXT.actions['interior.block'] });
    expect(layoutTools.slice(1).every((c) => !c.separator)).toBe(true);

    const furnish = toolMenuChoices({ loft: false, interior: 'furnish' }, KEYMAP);
    expect(furnish.some((c) => c.id === 'loft' || c.id.startsWith('hull.'))).toBe(false);
    const furnishTools = furnish.filter((c) => c.id.startsWith('interior.'));
    expect(furnishTools.map((c) => c.id)).toEqual([
      'interior.putOnFloor',
      'interior.putOnWall',
      'interior.hang',
      'interior.row',
      'interior.ring',
      'interior.mirror',
      'interior.align',
      'interior.space',
    ]);
    expect(furnishTools[0]).toMatchObject({ separator: true, label: TEXT.actions['interior.putOnFloor'] });

    const crew = toolMenuChoices({ loft: false, interior: 'crew' }, KEYMAP);
    expect(crew.some((c) => c.id === 'loft' || c.id.startsWith('hull.'))).toBe(false);
    const crewTools = crew.filter((c) => c.id.startsWith('interior.'));
    expect(crewTools.map((c) => c.id)).toEqual(['interior.layPaths', 'interior.route']);
    expect(crewTools[0]).toMatchObject({ separator: true, label: TEXT.actions['interior.layPaths'] });

    // Every Interior entry routes directly to its ActionId.
    for (const c of [...layoutTools, ...furnishTools, ...crewTools]) expect(toolMenuAction(c.id)).toBe(c.id);
  });

  it('keeps Model behavior unchanged when interior is omitted', () => {
    const model = toolMenuChoices({ loft: true, hull: 'object' }, KEYMAP);
    expect(model.some((c) => c.id === 'loft')).toBe(true);
    expect(model.some((c) => c.id.startsWith('hull.'))).toBe(true);
    expect(model.some((c) => c.id.startsWith('interior.'))).toBe(false);
  });
});

describe('RoomCorners unified PointerLine hover hint', () => {
  let r: HandsRig | null = null;
  afterEach(() => {
    r?.end();
    r = null;
    for (const fn of Object.values(core)) fn.mockReset();
  });

  it('displays corner hover hints in the shared .hands-line pill without spamming ctx.status, and hides cleanly when moving off', async () => {
    const square = {
      name: 'Cabin',
      frame: api.identity(),
      gravity: [],
      parts: [],
      inside: [],
      walked: 'seen',
      seen: {
        kind: 'pieces',
        pieces: [{ id: 'p1', outline: [[-5, -4], [5, -4], [5, 4], [-5, 4]].map((at) => ({ at })), floor: { z: 0, x: 0, y: 0 }, ceiling: { z: 8, x: 0, y: 0 } }],
      },
    };
    core.roomGrab.mockImplementation(() => null);
    r = await handsRig(core, { rooms: { 'room-1': square } });
    // RoomCorners hooks edit.onChange, jobs.interior.onChange, and viewport.onAfterRender.
    Object.assign(r.pane.edit, { onChange: () => () => undefined });
    Object.assign(r.pane.viewport, { onAfterRender: () => () => undefined });
    Object.assign(r.d.ctx.jobs.interior, { onChange: () => () => undefined });

    const corners = new RoomCorners(r.d);
    r.state.pickRooms(['room-1']);
    corners.update(new Set(['rooms']));

    // Corner at [5, 4, 0] projects to [400 + 5 * PX, 300 - 4 * PX] = [450, 260].
    const cornerPx = [400 + 5 * PX, 300 - 4 * PX] as const;
    const pill = r.element.querySelector('.hands-line')!;
    expect(pill).not.toBeNull();
    expect(pill.hidden).toBe(true);

    r.said.length = 0;
    corners.hover(cornerPx);
    // Single shared .hands-line pill, visible with corner hint; status bar untouched.
    expect(r.element.querySelectorAll('.hands-line')).toHaveLength(1);
    expect(pill.hidden).toBe(false);
    expect(pill.textContent).toBe(TEXT.interior.corners.over);
    expect(r.said).toEqual([]);

    // Resting Hands.tell() does not overwrite the active corner hover hint.
    r.hands.tell('Some room behind');
    expect(pill.hidden).toBe(false);
    expect(pill.textContent).toBe(TEXT.interior.corners.over);
    expect(r.hands.says(cornerPx)).toBe(TEXT.interior.corners.over);

    // Moving off hides the pill cleanly and gives resting Hands.tell() control again.
    corners.hover(null);
    expect(pill.hidden).toBe(true);
    r.hands.tell('Cabin');
    expect(pill.hidden).toBe(false);
    expect(pill.textContent).toBe('Cabin');

    corners.dispose();
  });

  it('works standalone without Hands by lazily managing a .hands-line pill and cleaning it up on dispose', async () => {
    const square = {
      name: 'Cabin', frame: api.identity(), gravity: [], parts: [], inside: [], walked: 'seen',
      seen: { kind: 'pieces', pieces: [{ id: 'p1', outline: [[-5, -4], [5, -4], [5, 4], [-5, 4]].map((at) => ({ at })), floor: { z: 0, x: 0, y: 0 }, ceiling: { z: 8, x: 0, y: 0 } }] },
    };
    core.roomGrab.mockImplementation(() => null);
    r = await handsRig(core, { rooms: { 'room-1': square } });
    // Dispose Hands first so no PointerLine is bound for this view element.
    r.hands.dispose();
    expect(r.element.querySelector('.hands-line')).toBeNull();
    Object.assign(r.pane.edit, { onChange: () => () => undefined });
    Object.assign(r.pane.viewport, { onAfterRender: () => () => undefined });
    Object.assign(r.d.ctx.jobs.interior, { onChange: () => () => undefined });

    const corners = new RoomCorners(r.d);
    r.state.pickRooms(['room-1']);
    corners.update(new Set(['rooms']));

    const cornerPx = [400 + 5 * PX, 300 - 4 * PX] as const;
    corners.hover(cornerPx);
    const pill = r.element.querySelector('.hands-line');
    expect(pill).not.toBeNull();
    expect(pill!.hidden).toBe(false);
    expect(pill!.textContent).toBe(TEXT.interior.corners.over);

    corners.hover(null);
    expect(pill!.hidden).toBe(true);
    corners.dispose();
    expect(r.element.querySelector('.hands-line')).toBeNull();
  });
});

describe('Direct portal cutout picking (portalAt)', () => {
  it('hits a room wall opening cutout directly through its open center without needing the rim edge', () => {
    // Portal in plane y = 5, spanning x in [-2, 2], z in [0, 7] (u = +X, v = +Z, n = +Y, origin = [0, 5, 0]).
    const portalMat: api.Mat4 = [
      1, 0, 0, 0,
      0, 0, 1, 5,
      0, 1, 0, 0,
      0, 0, 0, 1,
    ];
    const outline: api.Corner[] = [{ at: [-2, 0] }, { at: [2, 0] }, { at: [2, 7] }, { at: [-2, 7] }];
    const d = {
      host: () => ({
        companion: {
          rooms: {
            v: 1,
            next: 3,
            rooms: {
              'room-1': { name: 'Bridge', frame: api.identity() },
              'room-2': { name: 'Hall', frame: api.identity() },
            },
            links: {
              'link-1': {
                kind: 'opening',
                ends: [{ room: 'room-1', at: portalMat }, { room: 'room-2', at: portalMat }],
                outline,
                part: null,
                planned: false,
                gap: null,
                crew: true,
                parts: [],
              },
            },
          },
        },
      }),
      state: { floor: null, row: () => null },
      ctx: {
        view: {
          viewport: {
            // Ray aimed straight through the center of the opening at (0, 5, 3.5) from (0, -5, 3.5).
            ray: (px: readonly [number, number]) =>
              px[0] === 100
                ? new THREE.Ray(new THREE.Vector3(0, -5, 3.5), new THREE.Vector3(0, 1, 0))
                : new THREE.Ray(new THREE.Vector3(10, -5, 3.5), new THREE.Vector3(0, 1, 0)),
          },
        },
      },
    } as never;

    const hit = portalAt(d, [100, 100], 50);
    expect(hit).not.toBeNull();
    expect(hit!.link).toBe('link-1');
    expect(hit!.room).toBe('room-1');
    expect(hit!.label).toContain('Bridge');
    expect(hit!.label).toContain('Hall');

    // Ray outside the opening misses.
    expect(portalAt(d, [200, 100], 50)).toBeNull();
    // Ray blocked by a closer wall (maxDistFt = 2 < 10) misses.
    expect(portalAt(d, [100, 100], 2)).toBeNull();
  });
});
