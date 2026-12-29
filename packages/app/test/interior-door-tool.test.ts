// SPDX-License-Identifier: MIT
// Which door the Door tool begins with (renderer/interior/link-tool.ts): the one used last, else the user's own first, the library's, one picked in the ship, and the plain one last.
import * as api from '@drydock-soh/core/api';
import * as THREE from 'three';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { col, facing, outlineOf } from '../src/shared/joint-math';
import { partRows } from '../src/renderer/view/part-rows';
import { collinearSpan, doorwayAt } from '../src/worker/interior/joints';
import { installFakeDom, type FakeEl } from './helpers/fake-dom';
import { furnishRig } from './helpers/furnish-rig';

/** A library with one door prop, as the main process reads it. */
function library(id: string, name: string): { ok: true; bytes: Uint8Array; companionText: string; ref: string; key: string } {
  const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Props') as never, { companion: { ...api.EMPTY_COMPANION, library: { id, next: 1, props: {} } } } as never);
  /** The lowest number among what it added. */
  const does = (e: api.Edit): number => {
    const before = new Set(partRows(doc.design as never).map((p) => p.id));
    doc.apply(api.commandOf(e) as never);
    return Math.min(...partRows(doc.design as never).map((p) => p.id).filter((x) => !before.has(x)));
  };
  const bridge = does(api.addRoom({ box: [[0, 20, 0], [20, 36, 12]] }, { name: 'Bridge' }));
  const hold = does(api.addRoom({ box: [[21.5, 20, 0], [41.5, 36, 12]] }, { name: 'Hold' }));
  does(api.addDoorBetween(bridge, hold, { center: [20.75, 28, 4] }));
  const door = partRows(doc.design as never).find((p) => p.type === api.PART_TYPES.Door)!.id;
  doc.apply(api.commandOfCompanionEdit(api.makeProp(name, [door])) as never);
  const companion = doc.companion as unknown as api.Companion;
  return { ok: true, bytes: api.saveDesign(doc.design as never), companionText: api.writeCompanion(companion), ref: `${name}.SoH`, key: Object.keys(api.libraryOf(companion)!.props)[0]! };
}

let dom: ReturnType<typeof installFakeDom>;
let end: () => void = () => undefined;
beforeEach(() => void (dom = installFakeDom()));
afterEach(() => {
  end();
  dom.restore();
});

/** The tool of a window that was just opened, over these libraries: each null for none. */
async function open(yours: ReturnType<typeof library> | null, furniture: ReturnType<typeof library> | null) {
  vi.resetModules();
  const { LinkTool, doorFrom, doorNow } = await import('../src/renderer/interior/link-tool');
  const { TEXT: text } = await import('../src/shared/text');
  const t = await furnishRig();
  Object.assign(t.view.viewport, {
    onAfterRender: () => () => undefined,
    feetPerPixelAt: () => 0.05,
    inFront: () => true,
    project: () => [0, 0] as const,
  });
  end = () => t.end();
  const readLibrary = vi.fn(async (ref: string | null) => (ref === null ? yours : furniture) ?? { ok: false, reason: 'none' });
  Object.assign(window.drydock, {
    readLibrary,
    onSettings: () => () => undefined,
    settings: async () => ({}),
  });
  const door = async (from?: Parameters<typeof doorFrom>[0]) => {
    if (from) doorFrom(from);
    const tool = new LinkTool(t.d, 'door');
    await t.wait(4);
    return tool;
  };
  return { ...t, door, doorNow, readLibrary, text };
}

describe('the door that the tool begins with', () => {
  it("is the user's own, then the library's, then the plain one", async () => {
    const [mine, theirs] = [library('mine', 'Airlock'), library('theirs', 'Hatch')];
    for (const [a, b, now] of [[mine, theirs, { of: 'yours', key: mine.key }], [null, theirs, { of: 'library', key: theirs.key }], [null, null, { of: 'plain' }]] as const) {
      const t = await open(a, b);
      const tool = await t.door();
      expect(t.doorNow()).toEqual(now);
      tool.dispose();
      end();
      end = () => undefined;
    }
  });
  it('is the one that was chosen last, and the libraries are read only once', async () => {
    const t = await open(library('mine', 'Airlock'), null);
    (await t.door()).dispose();
    const asked = t.readLibrary.mock.calls.length;
    (await t.door({ of: 'plain' })).dispose();
    const tool = await t.door();
    expect(t.doorNow()).toEqual({ of: 'plain' });
    expect(t.readLibrary.mock.calls.length).toBe(asked);
    tool.dispose();
  });
  it('is one that is picked in the ship where the libraries have none', async () => {
    const t = await open(null, null);
    await t.host.edit('door', [api.addPartOfType('Door', { faces: api.box([0, 0, 0], [4, 0.3, 7]) })]);
    t.ctx.selection.ids = partRows(t.host.design).filter((p) => p.type === api.PART_TYPES.Door).map((p) => p.id);
    expect(t.ctx.selection.ids).toHaveLength(1);
    const tool = await t.door();
    expect(t.doorNow()).toEqual({ of: 'picked' });
    tool.dispose();
  });
});

describe('collinear wall edges across piece seams', () => {
  it('merges contiguous collinear edges split at X = 0 without merging perpendicular walls', () => {
    const edges: api.RoomEdge[] = [
      { key: 'p3.1', holds: 'hull', a: [-4.45, -7.24, 0.23], b: [-4.32, -18.24, 0.14], by: null },
      { key: 'p3.0', holds: 'hull', a: [-4.32, -18.24, 0.14], b: [-0.03, -18.24, 0.13], by: null },
      { key: 'p1.0', holds: 'hull', a: [-0.03, -18.24, 0.13], b: [4.26, -18.24, 0.13], by: null },
      { key: 'p2.2', holds: 'hull', a: [4.26, -18.24, 0.13], b: [4.53, -7.24, 0.13], by: null },
    ];
    // Frame sitting on the rear wall at X = -0.03, Y = -18.24, facing +Y (into the room), +Z = [0, 1, 0], +X = [1, 0, 0].
    const at: api.Mat4 = [
      1, 0, 0, -0.03,
      0, 0, 1, -18.24,
      0, 1, 0, 0.13,
      0, 0, 0, 1,
    ];
    // Basis check: col(at, 0) = [1,0,0], col(at, 1) = [0,0,1], col(at, 2) = [0,1,0], col(at, 3) = [-0.03,-18.24,0.13].
    const [lo, hi] = collinearSpan(edges, { edge: edges[1]!, at: [-0.03, -18.24, 0.13], off: 0 }, at);
    expect(lo).toBeCloseTo(-4.29, 2);
    expect(hi).toBeCloseTo(4.29, 2);
    expect(hi - lo).toBeCloseTo(8.58, 2);
  });

  it('keeps a doorway centered across split collinear floor pieces instead of snapping to one side', () => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'SplitRoom') as never, { companion: api.EMPTY_COMPANION } as never);
    // Two adjacent floor pieces meeting along X = 0 forming a single 8.6 ft wide rear wall at Y = -18.24.
    const piece = (id: string, pts: readonly api.Vec2[]): api.Piece => ({
      id,
      outline: pts.map((p) => ({ at: p, bulge: 0 })),
      floor: { z: 0, x: 0, y: 0 },
      ceiling: { z: 10, x: 0, y: 0 },
    });
    doc.apply(api.commandOf(api.makeRoom({
      seen: {
        kind: 'pieces',
        pieces: [
          piece('p1', [[-4.32, -18.24], [-0.03, -18.24], [-0.03, -6.0], [-4.32, -6.0]]),
          piece('p2', [[-0.03, -18.24], [4.26, -18.24], [4.26, -6.0], [-0.03, -6.0]]),
        ],
      },
    }, { name: 'SplitHall' })) as never);
    const companion = doc.companion as unknown as api.Companion;
    const design = doc.design as unknown as api.Design;
    const on = { design, companion, handle: null as never, held: () => undefined };
    const outline = outlineOf('square', [3.5, 7]);
    const noSnap = doorwayAt(on, {
      of: 'door',
      on: { at: [-0.03, -18.24, 3], normal: [0, 1, 0], part: null },
      outline,
      reachFt: 4,
      lineUpFt: null,
    });
    expect(noSnap).not.toBeNull();
    expect(col(noSnap!.at, 3)[0]).toBeCloseTo(-0.03, 1);

    const withSnap = doorwayAt(on, {
      of: 'door',
      on: { at: [0.35, -18.24, 3], normal: [0, 1, 0], part: null },
      outline,
      reachFt: 4,
      lineUpFt: 1.0,
    });
    expect(withSnap).not.toBeNull();
    expect(col(withSnap!.at, 3)[0]).toBeCloseTo(-0.03, 1);
    expect(withSnap!.middle).toBe(true);
  });
});

describe('Door tool snaps to and fills existing openings', () => {
  async function rigWithOpening(yours: ReturnType<typeof library> | null) {
    const t = await open(yours, null);
    const entry0 = t.host.companion.rooms!;
    const corrKey = Object.entries(entry0.rooms).find(([, r]) => r.name === 'Corridor')![0];
    const portKey = Object.entries(entry0.rooms).find(([, r]) => r.name === 'Port cabin')![0];
    const corrRec = entry0.rooms[corrKey]!;
    const portRec = entry0.rooms[portKey]!;
    const corrMid = col(corrRec.frame, 3);
    const portMid = col(portRec.frame, 3);
    // Corridor is centered at X=0 (1.6m = ~5.25ft wide), Port cabin at X=-3m (~-9.84ft).
    // Place opening on the wall between them at mid-X, facing +X into the Corridor.
    const wallX = (corrMid[0] + portMid[0]) / 2;
    const at = facing([1, 0, 0], [0, 0, 1], [wallX, corrMid[1], corrMid[2]]);
    await t.host.edit('opening', [api.addRoomLink({
      kind: 'opening',
      from: corrKey,
      to: portKey,
      at,
      outline: outlineOf('square', [3.5, 7]),
    })]);
    await t.wait(4);
    const linkKey = Object.keys(t.host.companion.rooms!.links)[0]!;
    const linkRec = t.host.companion.rooms!.links[linkKey]!;
    const roomEnd = linkRec.ends.find((e): e is Extract<api.LinkEnd, { room: string }> => 'room' in e)!;
    const worldAt = api.multiply(t.host.companion.rooms!.rooms[roomEnd.room]!.frame, roomEnd.at);
    const center = [
      col(worldAt, 3)[0] + col(worldAt, 1)[0] * 3.5,
      col(worldAt, 3)[1] + col(worldAt, 1)[1] * 3.5,
      col(worldAt, 3)[2] + col(worldAt, 1)[2] * 3.5,
    ] as const;
    const normal = col(worldAt, 2);
    // Shoot ray straight into the opening center from 5 ft along its normal.
    t.view.viewport.ray = () => new THREE.Ray(
      new THREE.Vector3(center[0] + normal[0] * 5, center[1] + normal[1] * 5, center[2] + normal[2] * 5),
      new THREE.Vector3(-normal[0], -normal[1], -normal[2]),
    );
    return { ...t, linkKey };
  }

  it('converts a hovered opening into a plain door in one undo step', async () => {
    const t = await rigWithOpening(null);
    const tool = await t.door({ of: 'plain' });
    tool.hover([100, 100]);
    expect((tool.panel as unknown as FakeEl).text()).toContain(t.text.interior.card.joined.doorIn);

    const beforeLinks = Object.keys(t.host.companion.rooms!.links).length;
    expect(tool.click([100, 100], { shift: false, ctrl: false })).toBe(true);
    await t.wait(6);

    const linksAfter = t.host.companion.rooms!.links;
    expect(Object.keys(linksAfter)).toHaveLength(beforeLinks);
    expect(linksAfter[t.linkKey]!.kind).toBe('door');
    expect(linksAfter[t.linkKey]!.part).not.toBeNull();

    await t.host.undo();
    await t.wait(4);
    expect(t.host.companion.rooms!.links[t.linkKey]!.kind).toBe('opening');
    tool.dispose();
  });

  it('converts a hovered opening into a door prop in one undo step', async () => {
    const mine = library('mine', 'Airlock');
    const t = await rigWithOpening(mine);
    const tool = await t.door({ of: 'yours', key: mine.key });
    tool.hover([100, 100]);
    expect((tool.panel as unknown as FakeEl).text()).toContain(t.text.interior.card.joined.doorIn);

    const beforeLinks = Object.keys(t.host.companion.rooms!.links).length;
    expect(tool.click([100, 100], { shift: false, ctrl: false })).toBe(true);
    await t.wait(6);

    const linksAfter = t.host.companion.rooms!.links;
    expect(Object.keys(linksAfter)).toHaveLength(beforeLinks);
    expect(linksAfter[t.linkKey]!.kind).toBe('door');
    expect(linksAfter[t.linkKey]!.part).not.toBeNull();

    await t.host.undo();
    await t.wait(4);
    expect(t.host.companion.rooms!.links[t.linkKey]!.kind).toBe('opening');
    tool.dispose();
  });
});
