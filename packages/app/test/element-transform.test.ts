// SPDX-License-Identifier: MIT
// G, R and S on points, edges and faces, merge and dissolve, without the DOM (renderer/model/element-transform.ts and
// the M and X menus in edit-menus.ts): the preview moves only the picked points and keeps clipped ones on their plane,
// the confirmed edit is core's moveElements (with uv: 'correct' when the toggle is on), merge and dissolve are one core
// edit each, the status bar hears refusals as problems and core's notes as notes, and the pick follows a move and its
// undo. Points are found by position, never by assuming the welded view's order.
import { FEET_PER_METER } from '../src/renderer/core-root';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { deleteEdit, dissolveEdit, ElementPreview, elementEdit, mergeEdit, mergeMoves, MoveMemory } from '../src/renderer/model/element-transform';
import { byDistanceStatus, deleteChoices, mergedLine, MERGE_DISTANCE_FT, mergeChoices, mergeDistanceText } from '../src/renderer/model/edit-menus';
import { parseLength } from '../src/renderer/units';
import { EditSelection, topologyOf, type PickSnapshot } from '../src/renderer/model/edit-selection';
import { TransformSession, type TransformStart } from '../src/renderer/view/transform';
import { commitEditsOrReport, commitOrReport, postConfirmed, reportRefusal } from '../src/renderer/workspaces';
import { pickEntries } from '../src/renderer/view/item-math';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { importedNames } from './helpers/imports';
import { loopHost } from './helpers/loop-host';
import type { Topology, Welded } from '../src/shared/packed-topology';

type V3 = [number, number, number];
const appDir = join(__dirname, '..');

const same = (p: readonly number[], q: readonly number[], eps = 1e-9): boolean => p.every((x, k) => Math.abs(x - q[k]!) < eps);
const pointAt = (t: Welded, p: V3): number => {
  const i = t.points.findIndex((q) => same(q, p));
  if (i < 0) throw new Error(`no point at ${p}`);
  return i;
};

/** An n by m grid of unit quad faces on z = 0 from (x0, 0), facing +z; each corner's UV uv(x, y). */
function grid(n: number, m: number, x0 = 0, uv: (x: number, y: number) => [number, number] = () => [0, 0]): api.Face[] {
  const vs: V3[] = [];
  for (let i = 0; i <= m; i++) for (let j = 0; j <= n; j++) vs.push([x0 + j, i, 0]);
  const polys: number[][] = [];
  for (let i = 0; i < m; i++) {
    for (let j = 0; j < n; j++) {
      const k = i * (n + 1) + j;
      polys.push([k, k + 1, k + n + 2, k + n + 1]);
    }
  }
  return (api.mesh(vs, polys) as api.Face[]).map((f) => ({
    ...f,
    tris: f.tris.map((tri) => tri.map((v) => ({ ...v, uv: uv(v.pos[0], v.pos[1]) }))),
  })) as api.Face[];
}

/** A design holding one Hull part, part 1, made of `faces` and lit smooth. */
function bytesWith(faces: readonly api.Face[]): Uint8Array {
  const d = api.applyEdit(api.newDesign('spacecraft', 'Elements'), api.addPartOfType('Hull', { faces: faces as api.Face[] })).design;
  return api.saveDesign(api.applyEdit(d, api.smoothParts([1])).design);
}

// A 2 ft box: whole-number corners, so the preview's 32-bit floats hold them exactly.
const t = topologyOf(api.box([0, 0, 0], [2, 2, 2]) as api.Face[]);
// A strip across x = 0 from x = -2 to 2: its points on x = 0 are on the seam of a symmetry about x.
const symT = topologyOf(grid(4, 1, -2));
const seamIndex = pointAt(symT, [0, 0, 0]);

// A lofted tube, part 1: 16 points round, along y from 0 to 8 ft.
const LOFT: api.SectionLoftSpec = {
  frames: [0, 4, 8].map((y) => ({ origin: [0, y, 0] as api.Vec3, u: [0, 0, 1] as api.Vec3, v: [1, 0, 0] as api.Vec3, profile: api.ellipseProfile(6, 6, 16) })),
  caps: 'none',
};
const loftedBytes = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Loft'), api.addSectionLoft(LOFT)).design);
const loftT = api.meshTopology(api.facesOf(api.loadDesign(loftedBytes), 1) as api.Face[]);
const corner = [...loftT.points.find((p) => p[1] === 4)!] as V3;
const up1 = (p: V3): V3 => [p[0], p[1], p[2] + 1];
/** The part's welded points. */
const pointsOf = (d: api.Design, id: number): V3[] => api.meshTopology(api.getPart(d, id)!.faces).points.map((p) => [p[0], p[1], p[2]]);
const near = (ps: readonly V3[], p: V3): boolean => ps.some((q) => same(q, p, 1e-6));

// The flat textured grid: 4 by 4 on z = 0, u = x / 4, v = y / 4 (as core's Task 3 test's `tex`).
const texturedGridBytes = bytesWith(grid(4, 4, 0, (x, y) => [x / 4, y / 4]));
const inner: V3 = [2, 2, 0];
const right = (p: V3, d: number): V3 => [p[0] + d, p[1], p[2]];
/** Within 1e-9 of x as a UV is stored (a 32-bit float). */
const closeTo = (x: number) => expect.closeTo(Math.fround(x), 9);
/** The UVs of the corners at p, one per island. */
function uvsAt(d: api.Design, id: number, p: V3): [number, number][] {
  const out: [number, number][] = [];
  for (const f of api.getPart(d, id)!.faces) {
    for (const tri of f.tris) {
      for (const v of tri) {
        if (!same(v.pos, p, 1e-6)) continue;
        if (!out.some((u) => Math.abs(u[0] - v.uv[0]) <= 1e-6 && Math.abs(u[1] - v.uv[1]) <= 1e-6)) out.push([v.uv[0], v.uv[1]]);
      }
    }
  }
  return out;
}

function start(mode: TransformStart['mode']): TransformStart {
  return {
    mode, ids: [1], pivot: [0, 0, 0], viewRight: [1, 0, 0], viewUp: [0, 0, 1], viewToward: [0, -1, 0],
    ftPerPx: 0.1, pivotPx: [100, 100], startPx: [150, 100], units: 'm', snapFt: 0.5 * FEET_PER_METER,
  };
}
/** A move session the pointer has moved 20 px to the right: 2 ft along x. */
const movedSession = (() => {
  const s = new TransformSession(start('move'));
  s.pointer([170, 100], { ctrl: false, shift: false });
  return s;
})();
const sohError = (m: string): Error => Object.assign(new Error(m), { name: 'SohError' });

/** The map a step carries the pick by, as onPartChanged takes it; undefined for a restore or no step. */
const mapOf = (r: ReturnType<MoveMemory['stepped']>): ((p: api.Vec3) => api.Vec3) | undefined => (r && 'map' in r ? r.map : undefined);

describe('ElementPreview', () => {
  it('the preview moves the picked points and no others', () => {
    const p = new ElementPreview(t, [0, 5], []);
    const pos = p.positions(api.translation([0, 0, 1]));
    expect(pos[2]).toBeCloseTo(t.points[0]![2] + 1, 9);
    expect(pos[3 * 1 + 2]).toBe(t.points[1]![2]);
    expect(pos[3 * 5 + 2]).toBeCloseTo(t.points[5]![2] + 1, 9);
    expect(pos.length).toBe(3 * t.points.length);
    // Every point not picked stays exactly where it is.
    t.points.forEach((q, i) => {
      if (i !== 0 && i !== 5) expect([pos[3 * i], pos[3 * i + 1], pos[3 * i + 2]]).toEqual([...q]);
    });
  });

  it("the preview path can't run core: element-transform.ts imports no edit maker or applier", () => {
    const names = importedNames('src/renderer/model/element-transform.ts', '@drydock-soh/core/api');
    for (const n of ['applyEdit', 'applyEdits', 'commandOf', 'commandOfEdits']) expect(names).not.toContain(n);
    expect(readFileSync(join(appDir, 'src/renderer/model/element-transform.ts'), 'utf8')).not.toMatch(/class ElementPreview[\s\S]*?api\.(apply|commandOf)/);
  });

  it('clipped points stay on the plane in the preview too', () => {
    const p = new ElementPreview(symT, [seamIndex], [{ axis: 'x' }]);
    const pos = p.positions(api.translation([1, 0, 0]));
    expect(pos[3 * seamIndex]).toBe(0);
    // Along the plane the seam point still moves.
    expect(p.positions(api.translation([1, 0.5, 0]))[3 * seamIndex + 1]).toBe(0.5);
    // A point off the plane is not held.
    const off = pointAt(symT, [1, 0, 0]);
    expect(new ElementPreview(symT, [off], [{ axis: 'x' }]).positions(api.translation([1, 0, 0]))[3 * off]).toBe(2);
  });

  it('ElementPreview moves the mirror partner of each moved kept-half point', () => {
    // The lofted tube is a 16-point ellipse round the y axis, symmetric about x = 0. Keep +x; pick one +x point off
    // the seam on the middle ring and one seam point there; G by [0.5, 0, 0].
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const kept = loftT.points.findIndex((p) => p[1] === 4 && p[0] > 1);
    const seam = loftT.points.findIndex((p) => p[1] === 4 && p[0] === 0);
    const partner = loftT.points.findIndex((p) => same(p, api.mirrorPoint(loftT.points[kept]!, sym), 1e-6));
    expect([kept, seam, partner].every((i) => i >= 0) && partner !== kept).toBe(true);
    const preview = new ElementPreview(loftT, [kept, seam], [sym], sym);
    const pos = preview.positions(api.translation([0.5, 0, 0]));
    const at = (i: number): number[] => [pos[3 * i]!, pos[3 * i + 1]!, pos[3 * i + 2]!];
    const moved = api.applyPoint(api.translation([0.5, 0, 0]), loftT.points[kept]!);
    at(kept).forEach((x, k) => expect(x).toBeCloseTo(moved[k]!, 5));
    // The partner on -x goes to the mirror of where its kept point went.
    at(partner).forEach((x, k) => expect(x).toBeCloseTo(api.mirrorPoint(moved, sym)[k]!, 5));
    // The seam point moves only in the plane, and has no partner of its own.
    expect(at(seam)[0]).toBe(0);
    // Every other point stays where it is.
    loftT.points.forEach((q, i) => {
      if (i !== kept && i !== seam && i !== partner) expect(at(i)).toEqual([...q].map(Math.fround));
    });
    // Without the mirror the partner stays put.
    const plain = new ElementPreview(loftT, [kept, seam], [sym]).positions(api.translation([0.5, 0, 0]));
    expect(plain[3 * partner]).toBe(Math.fround(loftT.points[partner]![0]));
  });

  it('with the port half kept, its picked point moves with the pointer and its partner to the mirror, as confirm makes it', () => {
    const sym = { axis: 'x', at: 0, keep: 'negative' } as const;
    const bytes = bytesWith(api.box([-2, -2, -2], [2, 2, 2]) as api.Face[]);
    const boxT = api.meshTopology(api.facesOf(api.loadDesign(bytes), 1) as api.Face[]);
    const [port, starboard] = [-2, 2].map((x) => pointAt(boxT, [x, 2, 2])) as [number, number];
    const m = api.translation([-0.5, 0, 0]);
    const pos = new ElementPreview(boxT, [port], [sym], sym).positions(m);
    expect([pos[3 * port], pos[3 * starboard]]).toEqual([-2.5, 2.5]);
    const after = pointsOf(api.applyEdit(api.loadDesign(bytes), elementEdit(1, { points: [[...boxT.points[port]!] as V3] }, m, { '1': sym }, 'keep')[0]!).design, 1);
    expect([near(after, [-2.5, 2, 2]), near(after, [2.5, 2, 2])]).toEqual([true, true]);
    // Both picked: each half goes its own way.
    const both = new ElementPreview(boxT, [port, starboard], [sym], sym).positions(m);
    expect([both[3 * port], both[3 * starboard]]).toEqual([-2.5, 2.5]);
  });

  it('with a picked face that spans the mirror plane, the preview of both halves is what confirm makes', () => {
    // A box from -2 to 2, live symmetry on x = 0 keeping +x; the top face spans the plane, so all four of its corners
    // are picked, the -x ones too. G by [0.5, 0, 0]: confirm rebuilds -x from +x, so the -x corners go to -2.5, not -1.5.
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const bytes = bytesWith(api.box([-2, -2, -2], [2, 2, 2]) as api.Face[]);
    const boxT = api.meshTopology(api.facesOf(api.loadDesign(bytes), 1) as api.Face[]);
    const top = boxT.points.flatMap((p, i) => (p[2] === 2 ? [i] : []));
    expect(top).toHaveLength(4);
    const m = api.translation([0.5, 0, 0]);
    const preview = new ElementPreview(boxT, top, [sym], sym);
    const pos = preview.positions(m);
    // The pick follows the -x corners to where confirm puts them.
    expect(preview.moves(m).map((x) => x.to[0]).sort((a, b) => a - b)).toEqual([-2.5, -2.5, 2.5, 2.5]);
    const r = api.applyEdit(api.loadDesign(bytes), elementEdit(1, { points: top.map((i) => [...boxT.points[i]!] as V3) }, m, { '1': sym }, 'keep')[0]!);
    const after = pointsOf(r.design, 1);
    for (let i = 0; i < boxT.points.length; i++) {
      const p: V3 = [pos[3 * i]!, pos[3 * i + 1]!, pos[3 * i + 2]!];
      expect(near(after, p), `point ${i} previewed at ${p}`).toBe(true);
    }
    // Off the seam (the rebuild cuts the top at x = 0), the top corners are at -2.5 and 2.5.
    expect(after.filter((p) => p[2] === 2 && p[0] !== 0).map((p) => p[0]).sort((a, b) => a - b)).toEqual([-2.5, -2.5, 2.5, 2.5]);
  });

  it('movedSides counts the points the last preview moved on each side of x = 0, each once, seam points left out', () => {
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const kept = loftT.points.findIndex((p) => p[1] === 4 && p[0] > 1);
    const seam = loftT.points.findIndex((p) => p[1] === 4 && p[0] === 0);
    const loft = new ElementPreview(loftT, [kept, seam], [sym], sym);
    loft.positions(api.translation([0.5, 0, 0]));
    expect(loft.movedSides()).toEqual({ plusX: 1, minusX: 1 });
    loft.positions(api.translation([0, 0, 0]));
    expect(loft.movedSides()).toEqual({ plusX: 0, minusX: 0 });
    // A face across the plane: its -x corners are picked and are the +x corners' partners too, counted once.
    const boxT = api.meshTopology(api.facesOf(api.loadDesign(bytesWith(api.box([-2, -2, -2], [2, 2, 2]) as api.Face[])), 1) as api.Face[]);
    const top = boxT.points.flatMap((p, i) => (p[2] === 2 ? [i] : []));
    const box = new ElementPreview(boxT, top, [sym], sym);
    box.positions(api.translation([0.5, 0, 0]));
    expect(box.movedSides()).toEqual({ plusX: 2, minusX: 2 });
  });

  it('positionsBy moves each group by its own matrix, points in no group stay; movesBy joins the groups', () => {
    const a = pointAt(symT, [-2, 0, 0]);
    const b = pointAt(symT, [2, 1, 0]);
    const p = new ElementPreview(symT, [a, b, seamIndex], []);
    const pos = p.positionsBy([{ points: [a], m: api.translation([0, 0, 1]) }, { points: [b], m: api.translation([0, 0, 2]) }]);
    expect([pos[3 * a + 2], pos[3 * b + 2], pos[3 * seamIndex + 2]]).toEqual([1, 2, 0]);
    symT.points.forEach((q, i) => {
      if (i !== a && i !== b) expect([pos[3 * i], pos[3 * i + 1], pos[3 * i + 2]]).toEqual([...q]);
    });
    // A point in no group goes back after an earlier preview moved it.
    p.positions(api.translation([0, 0, 5]));
    expect(p.positionsBy([{ points: [a], m: api.translation([0, 0, 1]) }])[3 * seamIndex + 2]).toBe(0);
    expect(p.movesBy([{ points: [a], m: api.translation([0, 0, 1]) }, { points: [b], m: api.translation([0, 0, 2]) }])).toEqual([
      { from: [-2, 0, 0], to: [-2, 0, 1] },
      { from: [2, 1, 0], to: [2, 1, 2] },
    ]);
  });

  it("positionsBy with a mirror moves a picked partner by its kept point's group", () => {
    const sym = { axis: 'x', at: 0, keep: 'positive' } as const;
    const kept = loftT.points.findIndex((q) => q[1] === 4 && q[0] > 1);
    const partner = loftT.points.findIndex((q) => same(q, api.mirrorPoint(loftT.points[kept]!, sym), 1e-6));
    const preview = new ElementPreview(loftT, [kept], [sym], sym);
    const m = api.translation([0.5, 0, 0]);
    const pos = preview.positionsBy([{ points: [kept], m }]);
    const moved = api.mirrorPoint(api.applyPoint(m, loftT.points[kept]!), sym);
    [0, 1, 2].forEach((k) => expect(pos[3 * partner + k]).toBeCloseTo(moved[k]!, 5));
  });

  it('the preview of a turn lands each point where core puts it', () => {
    const host = api.loadDesign(loftedBytes);
    const ids = loftT.points.flatMap((q, i) => (q[1] === 4 ? [i] : []));
    const m = api.multiply(api.translation([0, 4, 0]), api.multiply(api.rotation([0, 1, 0], 30), api.translation([0, -4, 0])));
    const pos = new ElementPreview(loftT, ids, []).positions(m);
    const r = api.applyEdit(host, elementEdit(1, { points: ids.map((i) => [...loftT.points[i]!] as V3) }, m, {}, 'keep')[0]!);
    const after = pointsOf(r.design, 1);
    for (const i of ids) expect(near(after, [pos[3 * i]!, pos[3 * i + 1]!, pos[3 * i + 2]!])).toBe(true);
  });
});

describe('confirming an element move', () => {
  it('a confirmed element move posts its edit before busy goes off, and a refusal reaches the status bar', async () => {
    const told: string[] = [];
    const said: string[] = [];
    const host = { tell: (m: { on: boolean }) => told.push(`busy ${m.on}`) };
    await postConfirmed(host as never, movedSession, (text) => said.push(text), () => told.push('posted'), async () => {
      told.push('edit');
    });
    expect(told).toEqual(['edit', 'posted', 'busy false']);
    const refusing = { edit: async () => { throw sohError("edit 1 (moveElements): can't move points of part 1: it would have a triangle with no area at (0, 0, 0)"); } };
    await commitEditsOrReport(refusing as never, 'Move', [], (text) => said.push(text)); // never rejects
    expect(said).toEqual(["can't move points of part 1: it would have a triangle with no area at (0, 0, 0)"]);
  });

  it('a refusal is said as a problem; a routine note leaves the pick count, a warning shows short with the full text as its tooltip', async () => {
    const kinds: [string, string | undefined, string?][] = [];
    const refusing = { edit: async () => { throw sohError('edit 1 (mergePoints): can\'t merge points of part 1: no'); } };
    await commitEditsOrReport(refusing as never, 'Merge', [], (text, kind) => kinds.push([text, kind]));
    expect(kinds).toEqual([["can't merge points of part 1: no", 'problem']]);
    const host = await loopHost(loftedBytes);
    kinds.length = 0;
    // The whole ring at y = 4 slid along the tube: every side stays flat, so the one note is the routine count, and
    // nothing is said over the pick count the step put in the bar.
    const ring = loftT.points.filter((p) => p[1] === 4) as V3[];
    await commitEditsOrReport(host, 'Move', elementEdit(1, { points: ring }, api.translation([0, 1, 0]), {}, 'keep'), (text, kind) => kinds.push([text, kind]));
    expect(host.undoLabel).toBe('Move');
    expect(kinds).toEqual([]);
    // One corner lifted 1 ft: the quads round it bend, which core warns of. The bar says it short; the tooltip has
    // core's whole sentence, the count included.
    await commitEditsOrReport(await loopHost(loftedBytes), 'Move', elementEdit(1, { points: [corner] }, api.translation([0, 0, 1]), {}, 'keep'), (text, kind, title) => kinds.push([text, kind, title]));
    expect(kinds).toHaveLength(1);
    expect(kinds[0]![0]).toMatch(/^\d+ quads split into triangles$/);
    expect(kinds[0]![1]).toBe('warning');
    expect(kinds[0]![2]).toMatch(/^moved 1 point of part 1; \d+ quads bent out of flat and are now stored as two triangles$/);
    // commitOrReport (object mode) goes through the same path: a refusal is a problem there too.
    kinds.length = 0;
    const s = new TransformSession(start('scale'));
    s.modal({ typed: '0' });
    await commitOrReport(host, s, (text, kind) => kinds.push([text, kind]));
    expect(kinds[0]![1]).toBe('problem');
  });

  it('a merge by distance that finds nothing to merge says so in the status bar and adds no step', async () => {
    const host = await loopHost(loftedBytes);
    const said: [string, string | undefined, string?][] = [];
    await commitEditsOrReport(host, 'By distance', mergeEdit(1, { points: [corner] }, { distanceFt: 0.1 / 304.8 }, {}), (text, kind, title) => said.push([text, kind, title]));
    expect(said).toHaveLength(1);
    expect(said[0]![0]).toBe('nothing within 0.1 mm');
    expect(said[0]![1]).toBe('warning');
    expect(said[0]![2]).toMatch(/^no points were closer than 0.1 mm/);
    expect(host.undoLabel).toBeNull();
  });

  it("by distance's nothing-found warning reads in the shown unit, as the field does", async () => {
    const host = await loopHost(loftedBytes);
    const said: [string, string | undefined, string?][] = [];
    const status = (text: string, kind?: string, title?: string): void => void said.push([text, kind, title]);
    // 0.2 m among one picked point: nothing to merge. Core says "nothing within 200 mm"; the bar says 0.2 m.
    await commitEditsOrReport(host, 'By distance', mergeEdit(1, { points: [corner] }, { distanceFt: parseLength('0.2', 'm')! }, {}), byDistanceStatus(status as never, parseLength('0.2', 'm')!, 'm'));
    expect(said[0]![0]).toBe(TEXT.edit.nothingWithin('0.2 m'));
    expect(said[0]![1]).toBe('warning');
    expect(said[0]![2]).toMatch(/^no points were closer than/);
    said.length = 0;
    await commitEditsOrReport(host, 'By distance', mergeEdit(1, { points: [corner] }, { distanceFt: 0.5 }, {}), byDistanceStatus(status as never, 0.5, 'ft'));
    expect(said[0]![0]).toBe(TEXT.edit.nothingWithin('0.5 ft'));
    // Anything else passes as it was.
    said.length = 0;
    byDistanceStatus(status as never, 0.5, 'm')('a problem', 'problem');
    expect(said[0]).toEqual(['a problem', 'problem', undefined]);
  });

  it('the confirmed edit is the core edit the preview showed', async () => {
    const host = await loopHost(loftedBytes);
    const e = elementEdit(1, { points: [corner] }, api.translation([0, 0, 1]), {}, 'keep');
    await host.edit('Move', e);
    expect(pointsOf(host.design, 1)).toContainEqual(up1(corner));
    expect(host.undoLabel).toBe('Move');
    expect(api.staleNormalCorners(api.getPart(host.design, 1)!.faces)).toBe(0);
  });

  it('a move on a linked duplicate is carried to its copy, which is relit; a part with no link is not wrapped', () => {
    const d = api.applyEdits(api.loadDesign(loftedBytes), [api.duplicatePart(1, api.translation([0, 40, 0]))]).design;
    const links = { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 2, matrix: api.translation([0, 40, 0]) }] } };
    const e = elementEdit(1, { points: [corner] }, api.translation([0, 0, 1]), {}, 'keep', links);
    expect(e.map((x) => x.op)).toEqual(['withLinked']);
    const after = api.applyEdits(d, e).design;
    expect(pointsOf(after, 2)).toContainEqual(up1([corner[0], corner[1] + 40, corner[2]] as V3));
    expect(api.staleNormalCorners(api.getPart(after, 2)!.faces)).toBe(0);
    expect(elementEdit(1, { points: [corner] }, api.translation([0, 0, 1]), {}, 'keep', {})[0]!.op).toBe('moveElements');
    expect(deleteEdit(1, { faces: [0] }, {}, links)[0]!.op).toBe('withLinked');
    expect(dissolveEdit(1, { faces: [0] }, {}, links)[0]!.op).toBe('withLinked');
    expect(mergeEdit(1, { points: [corner] }, 'centre', {}, links)[0]!.op).toBe('withLinked');
  });

  it('with live symmetry on the part the edit is wrapped and clipped', () => {
    const w = elementEdit(1, { points: [corner] }, api.translation([0, 0, 1]), { '1': { axis: 'x', at: 0, keep: 'positive' } }, 'keep')[0]!;
    expect(w.op).toBe('withSymmetry');
    expect((w.args[1] as api.Edit[])[0]!.args[3]).toEqual({ clip: [{ axis: 'x', at: 0, keep: 'positive' }] });
    // Without an entry for the part, the move is as it was.
    expect(elementEdit(1, { points: [corner] }, api.translation([0, 0, 1]), { '2': { axis: 'x', at: 0, keep: 'positive' } }, 'keep')[0]!.op).toBe('moveElements');
  });

  it('Correct UVs on passes uv: correct, beside the clip when symmetry is on, and off passes nothing', () => {
    expect(elementEdit(1, { points: [corner] }, api.translation([0.2, 0, 0]), {}, 'correct')[0]!.args[3]).toEqual({ uv: 'correct' });
    expect(elementEdit(1, { points: [corner] }, api.translation([0.2, 0, 0]), {}, 'keep')[0]!.args[3]).toBeUndefined();
    const w = elementEdit(1, { points: [corner] }, api.translation([0.2, 0, 0]), { '1': { axis: 'x', at: 0, keep: 'positive' } }, 'correct')[0]!;
    expect((w.args[1] as api.Edit[])[0]!.args[3]).toEqual({ uv: 'correct', clip: [{ axis: 'x', at: 0, keep: 'positive' }] });
  });

  it('a corrected move through the host keeps the texture and relights', async () => {
    const host = await loopHost(texturedGridBytes);
    await host.edit('Move', elementEdit(1, { points: [inner] }, api.translation([0.2, 0, 0]), {}, 'correct'));
    expect(uvsAt(host.design, 1, right(inner, 0.2))).toEqual([[closeTo((inner[0] + 0.2) / 4), closeTo(inner[1] / 4)]]); // the texture's UV where the point now is
    expect(api.staleNormalCorners(api.getPart(host.design, 1)!.faces)).toBe(0);
    // Without it the corner keeps its UV, so the texture stretches with the move.
    const kept = await loopHost(texturedGridBytes);
    await kept.edit('Move', elementEdit(1, { points: [inner] }, api.translation([0.2, 0, 0]), {}, 'keep'));
    expect(uvsAt(kept.design, 1, right(inner, 0.2))).toEqual([[0.5, 0.5]]);
  });
});

describe('a hand edit refused while it is built (task 17 fix round 2, N1)', () => {
  // Part 2 is a linked copy of part 1, turned 45 degrees about z: part 1 is kept symmetric about x = 0, part 2 has no
  // entry (its plane would be at a slant), so handEdits refuses an in-place edit on part 2 while it builds the edit.
  const live: api.Companion['symmetry'] = { '1': { axis: 'x', at: 0, keep: 'positive' } };
  const links = { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 2, matrix: api.multiply(api.translation([0, 40, 0]), api.rotation([0, 0, 1], 45)) }] } };
  const refusal = /^part 2 is a linked copy of part 1, which is kept symmetric.*at a slant\. Edit part 1 instead, unlink part 2, or turn symmetry off on part 1/;

  it('G, R or S confirmed on the slanted member: the refusal is shown as a problem, busy goes off, the design is unchanged', async () => {
    const host = await loopHost(loftedBytes);
    const before = { mark: host.mark, design: host.design };
    const told: string[] = [];
    const said: [string, string | undefined][] = [];
    const h = { tell: (m: { on: boolean }) => void told.push(`busy ${m.on}`), edit: (...a: Parameters<typeof host.edit>) => host.edit(...a) };
    // As view-pane.ts confirm posts an element move: the edit is built inside the post, so a refusal can't escape it.
    await postConfirmed(h as never, movedSession, (text, kind) => said.push([text, kind]), () => told.push('posted'), ((hh: typeof host, x: TransformSession, st: Parameters<typeof commitEditsOrReport>[3]) =>
      commitEditsOrReport(hh, x.label(), () => elementEdit(2, { points: [corner] }, x.matrix(), live, 'keep', links), st)) as never);
    expect(said).toHaveLength(1);
    expect(said[0]![0]).toMatch(refusal);
    expect(said[0]![1]).toBe('problem');
    expect(told).toEqual(['posted', 'busy false']);
    expect(host.mark).toBe(before.mark);
    expect(host.design).toBe(before.design);
    expect(host.undoLabel).toBeNull();
  });

  it('Merge, Delete and Dissolve on the slanted member: the refusal is shown as a problem and nothing changes', async () => {
    const host = await loopHost(loftedBytes);
    const before = { mark: host.mark, design: host.design };
    for (const build of [
      () => mergeEdit(2, { points: [corner] }, 'centre', live, links),
      () => deleteEdit(2, { faces: [0] }, live, links),
      () => dissolveEdit(2, { faces: [0] }, live, links),
    ]) {
      const said: [string, string | undefined][] = [];
      await commitEditsOrReport(host, 'Step', build, (text, kind) => said.push([text, kind]));
      expect(said).toHaveLength(1);
      expect(said[0]![0]).toMatch(refusal);
      expect(said[0]![1]).toBe('problem');
    }
    expect(host.mark).toBe(before.mark);
    expect(host.design).toBe(before.design);
    expect(host.undoLabel).toBeNull();
  });

  it("an N panel entry on the slanted member: the panel's report shows the refusal as a problem", () => {
    const at = { part: 2, elements: { points: [corner] }, median: corner, units: 'ft' as const, live, links, uv: 'keep' as const };
    let err: unknown = null;
    try {
      pickEntries([{ field: { kind: 'moveBy', axis: 0 }, text: '1' }], at);
    } catch (e) {
      err = e;
    }
    expect(err).not.toBeNull();
    const said: [string, string | undefined][] = [];
    reportRefusal(err, (text, kind) => said.push([text, kind]));
    expect(said).toHaveLength(1);
    expect(said[0]![0]).toMatch(refusal);
    expect(said[0]![1]).toBe('problem');
  });
});

describe('the Merge and Dissolve menus', () => {
  const a: V3 = [0, 0, 0];
  const b: V3 = [1, 0, 0];

  it("merge at first is offered only with points, and by distance takes the field's length in the shown unit", () => {
    expect(mergeChoices('points', 2).find((c) => c.id === 'first')!.enabled).toBe(true);
    const e = mergeChoices('edges', 2).find((c) => c.id === 'first')!;
    expect(e.enabled).toBe(false);
    expect(e.why).toBe(withKeys(TEXT.edit.firstLastNeedPoints, KEYMAP));
    expect(mergeEdit(1, { points: [a, b] }, 'first', {})[0]!.op).toBe('mergePoints');
    expect(mergeEdit(1, { points: [a] }, { distanceFt: 0.1 / 304.8 }, {})[0]!.args[1]).toEqual({ distanceFt: 0.1 / 304.8, elements: { points: [a] } });
  });

  it('the entries in order, and At first and At last greyed while the pick order is not known (Blender hides them)', () => {
    expect(mergeChoices('points', 2).map((c) => c.id)).toEqual(['centre', 'first', 'last', 'collapse', 'distance']);
    expect(mergeChoices('points', 2).map((c) => c.label)).toEqual([TEXT.edit.atCentre, TEXT.edit.atFirst, TEXT.edit.atLast, TEXT.edit.collapse, TEXT.edit.byDistance]);
    for (const id of ['first', 'last'] as const) {
      const c = mergeChoices('points', 2, false).find((x) => x.id === id)!;
      expect(c.enabled).toBe(false);
      expect(c.why).toBe(TEXT.edit.firstLastNeedOrder);
      expect(mergeChoices('faces', 2).find((x) => x.id === id)!.why).toBe(withKeys(TEXT.edit.firstLastNeedPoints, KEYMAP));
    }
    for (const id of ['centre', 'collapse', 'distance'] as const) for (const mode of ['points', 'edges', 'faces'] as const) {
      expect(mergeChoices(mode, 2, false).find((x) => x.id === id)!.enabled).toBe(true);
    }
  });

  it('with nothing picked every Merge and Dissolve entry is greyed and says why', () => {
    for (const mode of ['points', 'edges', 'faces'] as const) {
      for (const c of [...mergeChoices(mode, 0), ...deleteChoices(mode, 0)]) {
        expect(c.enabled).toBe(false);
        expect(c.why).toBe(TEXT.edit.nothingPicked);
      }
      expect(deleteChoices(mode, 3).every((c) => c.enabled)).toBe(true);
      expect(mergeChoices(mode, 3).find((c) => c.id === 'centre')!.enabled).toBe(true);
    }
  });

  it('By distance works on the picked points only, as Blender\'s does: greyed with nothing picked', () => {
    for (const mode of ['points', 'edges', 'faces'] as const) {
      const off = mergeChoices(mode, 0).find((c) => c.id === 'distance')!;
      expect(off.enabled).toBe(false);
      expect(off.why).toBe(TEXT.edit.nothingPicked);
      expect(mergeChoices(mode, 1).find((c) => c.id === 'distance')!.enabled).toBe(true);
    }
    // Its edit always names the picked points; there is no whole-part form.
    expect(mergeEdit(1, { faces: [0] }, { distanceFt: 0.001 }, {})[0]!.args[1]).toEqual({ distanceFt: 0.001, elements: { faces: [0] } });
    // The typecheck holds this one: null (the whole part) is no longer taken.
    // @ts-expect-error: mergeEdit needs the picked elements
    const wholePart = (): api.Edit[] => mergeEdit(1, null, { distanceFt: 0.001 }, {});
    expect(wholePart).toBeTypeOf('function');
  });

  it("By distance's field starts at 0.1 mm in the shown unit, and its text reads back as that length", () => {
    const d = mergeChoices('points', 2, true, 'm').find((c) => c.id === 'distance')!;
    expect(d.field?.value).toBe('0.0001 m');
    expect(parseLength(d.field!.value, 'm')).toBeCloseTo(MERGE_DISTANCE_FT, 12);
    expect(parseLength(mergeDistanceText('ft'), 'ft')).toBeCloseTo(MERGE_DISTANCE_FT, 7);
    expect(MERGE_DISTANCE_FT).toBeCloseTo(0.1 / 304.8, 15);
  });

  it('each merge is the core edit its entry names, wrapped when the part has live symmetry', () => {
    for (const at of ['centre', 'first', 'last', 'collapse'] as const) {
      expect(mergeEdit(1, { points: [a, b] }, at, {})).toEqual([api.mergePoints(1, { points: [a, b] }, { at })]);
    }
    expect(mergeEdit(1, { points: [a, b] }, 'centre', { '1': { axis: 'x', at: 0, keep: 'positive' } })[0]!.op).toBe('withSymmetry');
  });

  it("the Delete menu's deletes and dissolves are core's deleteElements and dissolve", () => {
    expect(deleteEdit(1, { faces: [0, 1] }, {})).toEqual([api.deleteElements(1, { faces: [0, 1] })]);
    expect(deleteEdit(1, { points: [a] }, { '1': { axis: 'x', at: 0, keep: 'positive' } })[0]!.op).toBe('withSymmetry');
    expect(dissolveEdit(1, { faces: [0, 1] }, {})).toEqual([api.dissolve(1, { faces: [0, 1] })]);
    expect(dissolveEdit(1, { faces: [0, 1] }, { '1': { axis: 'x', at: 0, keep: 'positive' } })[0]!.op).toBe('withSymmetry');
  });

  it('a hand merge says how many points it removed, as Blender does; other routine notes stay unsaid', async () => {
    // Oracle: two ring points merged at their centre are one point fewer; three, two fewer. The count is the merge's
    // own (merged minus the groups they went into), read from its note, not counted again by the page.
    expect(mergedLine(['merged 2 points into 1'])).toBe(TEXT.edit.removedPoints(1));
    expect(mergedLine(['merged 5 points into 2', 'removed 4 triangles'])).toBe(TEXT.edit.removedPoints(3));
    expect(mergedLine(['moved 3 points of part 1'])).toBeNull();
    // Under live symmetry the count is the kept half's, and the line says the other half follows it.
    expect(mergedLine(['merged 2 points into 1', 'part 1: the -x half rebuilt from the +x half (12 faces), 4 far-half faces replaced'])).toBe(TEXT.edit.removedPointsMirrored(1));
    const ring = loftT.points.filter((p) => p[1] === 4) as V3[];
    const said: [string, string | undefined, string?][] = [];
    const status = (text: string, kind?: string, title?: string): void => void said.push([text, kind, title]);
    const host = await loopHost(loftedBytes);
    await commitEditsOrReport(host, TEXT.edit.atCentre, mergeEdit(1, { points: ring.slice(0, 3) }, 'centre', {}), status as never, mergedLine);
    expect(said).toHaveLength(1);
    expect(said[0]![0]).toBe(TEXT.edit.removedPoints(2));
    expect(said[0]![1]).toBe('note');
    expect(said[0]![2]).toMatch(/^merged 3 points into 1/);
    // A move's routine count still isn't said.
    said.length = 0;
    await commitEditsOrReport(host, 'Move', elementEdit(1, { points: ring.slice(3) }, api.translation([0, 1, 0]), {}, 'keep'), status as never, mergedLine);
    expect(said).toEqual([]);
  });

  it('a delete through the host is one step, relit', async () => {
    const host = await loopHost(loftedBytes);
    const ring = loftT.points.filter((p) => p[1] === 4).slice(0, 1) as V3[];
    await host.edit(TEXT.edit.deleteStep.points, deleteEdit(1, { points: ring }, {}));
    expect(host.undoLabel).toBe(TEXT.edit.deleteStep.points);
    expect(near(pointsOf(host.design, 1), ring[0]!)).toBe(false);
    expect(api.staleNormalCorners(api.getPart(host.design, 1)!.faces)).toBe(0);
  });

  it('merge and dissolve through the host are one step each, relit', async () => {
    const host = await loopHost(loftedBytes);
    const ring = loftT.points.filter((p) => p[1] === 4).slice(0, 2) as V3[];
    await host.edit(TEXT.edit.atCentre, mergeEdit(1, { points: ring }, 'centre', {}));
    expect(host.undoLabel).toBe(TEXT.edit.atCentre);
    expect(pointsOf(host.design, 1)).toHaveLength(loftT.points.length - 1);
    expect(api.staleNormalCorners(api.getPart(host.design, 1)!.faces)).toBe(0);
    const g = await loopHost(texturedGridBytes);
    await g.edit(TEXT.edit.dissolvePoints, dissolveEdit(1, { points: [inner] }, {}));
    expect(g.undoLabel).toBe(TEXT.edit.dissolvePoints);
    expect(pointsOf(g.design, 1)).toHaveLength(24);
    expect(near(pointsOf(g.design, 1), inner)).toBe(false);
    expect(api.staleNormalCorners(api.getPart(g.design, 1)!.faces)).toBe(0);
  });
});

describe('the pick through G, R, S and undo', () => {
  /** The pick carried to a design's part 1. */
  const topoOf = (d: api.Design): Topology => topologyOf(api.getPart(d, 1)!.faces);

  it('a carried point takes the first of the moved points within api.FUZZ in grid-cell order, as before the shared lookup', () => {
    // Two moved points start within api.FUZZ of the query at 4 FUZZ on x. The old lookup scanned cells 4 FUZZ wide from
    // low to high and took the first match: the one at 3.5 FUZZ (cell 0), not the nearer one at 4.2 FUZZ (cell 1),
    // though that one was given first.
    const F = api.FUZZ;
    const mem = new MoveMemory();
    mem.expect([{ from: [4.2 * F, 0, 0], to: [10, 0, 0] }, { from: [3.5 * F, 0, 0], to: [20, 0, 0] }], 'a');
    expect((mem.stepped('a', 'b', 'user') as { map: (p: api.Vec3) => api.Vec3 }).map([4 * F, 0, 0])).toEqual([20, 0, 0]);
    // Within one cell the first given wins, however near the other is.
    const one = new MoveMemory();
    one.expect([{ from: [0, 0, 0], to: [10, 0, 0] }, { from: [0.9 * F, 0, 0], to: [20, 0, 0] }], 'a');
    expect((one.stepped('a', 'b', 'user') as { map: (p: api.Vec3) => api.Vec3 }).map([0.8 * F, 0, 0])).toEqual([10, 0, 0]);
  });

  it('after a confirmed move the pick follows the points, and after its undo it comes back', async () => {
    const host = await loopHost(loftedBytes);
    const t0 = topoOf(host.design);
    const s = new EditSelection(1, t0);
    const ring = t0.points.flatMap((p, i) => (p[1] === 4 ? [i] : []));
    s.setMany(ring, 'replace');
    const m = api.translation([0, 0, 1]);
    const mem = new MoveMemory();
    mem.expect(new ElementPreview(t0, s.pointIndices(), []).moves(m), 'a');
    await host.edit('Move', elementEdit(1, s.elements()!, m, {}, 'keep'));
    const t1 = topoOf(host.design);
    s.carryTo(t1, mapOf(mem.stepped('a', 'b', 'user')));
    expect(s.picked).toHaveLength(ring.length);
    for (const i of s.picked) expect(t1.points[i]![1]).toBe(4);
    await host.undo();
    s.carryTo(topoOf(host.design), mapOf(mem.stepped('b', 'a', 'user')));
    expect([...s.picked].sort((x, y) => x - y)).toEqual(ring);
    // A redo carries it forward again; an unrelated step carries nothing.
    expect(mem.stepped('a', 'b', 'user')).toHaveProperty('map');
    expect(mem.stepped('b', 'c', 'claude')).toBeUndefined();
  });

  it('a save between the move and its undo (its hull volume stored in place, a new mark) keeps the pick following', async () => {
    // The final fix wave's smoke finding: G, Ctrl+S, Ctrl+Z lost the pick, as the save's settle gave the state shown a
    // new mark that no move ended at. The settle is no step: the move now ends at the new mark.
    const host = await loopHost(loftedBytes);
    const t0 = topoOf(host.design);
    const s = new EditSelection(1, t0);
    const ring = t0.points.flatMap((p, i) => (p[1] === 4 ? [i] : []));
    s.setMany(ring, 'replace');
    const m = api.translation([0, 0, 1]);
    const mem = new MoveMemory();
    mem.expect(new ElementPreview(t0, s.pointIndices(), []).moves(m), 'a');
    await host.edit('Move', elementEdit(1, s.elements()!, m, {}, 'keep'));
    s.carryTo(topoOf(host.design), mapOf(mem.stepped('a', 'b', 'user')));
    mem.renamed('b', 'b2');
    expect(mem.stepped('b', 'a', 'user')).toBeUndefined();   // the old mark is gone
    await host.undo();
    s.carryTo(topoOf(host.design), mapOf(mem.stepped('b2', 'a', 'user')));
    expect([...s.picked].sort((x, y) => x - y)).toEqual(ring);
    // The redo lands on the settled state: forward again.
    expect(mem.stepped('a', 'b2', 'user')).toHaveProperty('map');
    // A rename of a mark no move holds changes nothing.
    mem.renamed('x', 'y');
    expect(mem.stepped('b2', 'a', 'user')).toHaveProperty('map');
    // Undone, then saved (the state before the move settled in place): the redo from there still carries forward.
    mem.renamed('a', 'a2');
    expect(mem.stepped('a2', 'b2', 'user')).toHaveProperty('map');
  });

  it('a pick made after the move stays where it is through the move\'s undo and redo', async () => {
    // The review's case: pick ring A, G Z 1, pick ring B (which the G never touched), Ctrl+Z, then Ctrl+Shift+Z.
    const host = await loopHost(loftedBytes);
    const t0 = topoOf(host.design);
    const s = new EditSelection(1, t0);
    s.setMany(t0.points.flatMap((p, i) => (p[1] === 4 ? [i] : [])), 'replace');
    const m = api.translation([0, 0, 1]);
    const mem = new MoveMemory();
    mem.expect(new ElementPreview(t0, s.pointIndices(), []).moves(m), 'a');
    await host.edit('Move', elementEdit(1, s.elements()!, m, {}, 'keep'));
    const t1 = topoOf(host.design);
    s.carryTo(t1, mapOf(mem.stepped('a', 'b', 'user')));
    const ringB = t1.points.flatMap((p, i) => (p[1] === 8 ? [i] : []));
    s.setMany(ringB, 'replace');
    const placesB = ringB.map((i) => [...t1.points[i]!]).sort();
    const placesOf = (t: Welded): number[][] => s.picked.map((i) => [...t.points[i]!]).sort();
    await host.undo();
    const t2 = topoOf(host.design);
    s.carryTo(t2, mapOf(mem.stepped('b', 'a', 'user')));
    expect(s.picked).toHaveLength(ringB.length);
    expect(placesOf(t2)).toEqual(placesB);
    await host.redo();
    const t3 = topoOf(host.design);
    s.carryTo(t3, mapOf(mem.stepped('a', 'b', 'user')));
    expect(s.picked).toHaveLength(ringB.length);
    expect(placesOf(t3)).toEqual(placesB);
  });

  it('a flatten (S 0) carries the pick forward and back through the points it moved, not through an inverse', async () => {
    // The upper half of the tube's middle ring (z > 0) flattened down onto z = 0: S Z 0, a scale with no inverse.
    // Each point really moves, and no two land on each other or on another point (each keeps its own x).
    const host = await loopHost(loftedBytes);
    const t0 = topoOf(host.design);
    const s = new EditSelection(1, t0);
    const upper = t0.points.flatMap((p, i) => (p[1] === 4 && p[2] > 1e-6 ? [i] : []));
    expect(upper.length).toBe(7);
    s.setMany(upper, 'replace');
    const m = api.scaling([1, 1, 0]);
    const mem = new MoveMemory();
    mem.expect(new ElementPreview(t0, s.pointIndices(), []).moves(m), 'a');
    await host.edit('Scale', elementEdit(1, s.elements()!, m, {}, 'keep'));
    const t1 = topoOf(host.design);
    expect(t1.points).toHaveLength(t0.points.length);
    s.carryTo(t1, mapOf(mem.stepped('a', 'b', 'user')));
    // Forward: the same points, now on z = 0 where the flatten put them.
    expect(s.picked.map((i) => [...t1.points[i]!]).sort()).toEqual(upper.map((i) => [t0.points[i]![0], 4, 0]).sort());
    await host.undo();
    s.carryTo(topoOf(host.design), mapOf(mem.stepped('b', 'a', 'user')));
    // Back: an inverse can't say where they came from; the move's own table can.
    expect([...s.picked].sort((x, y) => x - y)).toEqual(upper);
  });

  it("MoveMemory brings the pick from before back on a merge's undo", () => {
    const t0 = topologyOf(api.mesh([[0, 0, 0], [2, 0, 0], [2, 2, 0]], [[0, 1, 2]]) as api.Face[]);
    const s = new EditSelection(1, t0);
    s.setMany([0, 1], 'replace');
    const snap = s.snapshot();
    const mem = new MoveMemory();
    mem.expect(mergeMoves(t0, s.pointIndices(), 'centre'), 'A', { oneWay: true, pickBefore: snap });
    expect(mem.stepped('A', 'B', 'user')).toHaveProperty('map');
    expect(mem.stepped('B', 'A', 'user')).toEqual({ restore: snap });
    // Its redo carries forward again, by the merge's own moves.
    expect(mem.stepped('A', 'B', 'user')).toHaveProperty('map');
    // A move with no pick kept from before carries back by its points, as before.
    const g = new MoveMemory();
    g.expect([{ from: [0, 0, 0], to: [0, 0, 1] }], 'A');
    expect(g.stepped('A', 'B', 'user')).toHaveProperty('map');
    expect((g.stepped('B', 'A', 'user') as { map: (p: api.Vec3) => api.Vec3 }).map([0, 0, 1])).toEqual([0, 0, 0]);
  });

  it('Merge at centre keeps the merged point picked, as Blender does; its undo picks both points again', async () => {
    const host = await loopHost(loftedBytes);
    const t0 = topoOf(host.design);
    const s = new EditSelection(1, t0);
    // Two neighbouring points on the middle ring: the ends of one of its edges.
    const [a, b] = t0.edges.find(([i, j]) => t0.points[i]![1] === 4 && t0.points[j]![1] === 4)!;
    s.setMany([a, b], 'replace');
    const mid = [0, 1, 2].map((k) => (t0.points[a]![k]! + t0.points[b]![k]!) / 2);
    const mem = new MoveMemory();
    mem.expect(mergeMoves(t0, s.pointIndices(), 'centre'), 'a', { oneWay: true, pickBefore: s.snapshot() });
    await host.edit('At centre', mergeEdit(1, s.elements()!, 'centre', {}));
    const t1 = topoOf(host.design);
    s.carryTo(t1, mapOf(mem.stepped('a', 'b', 'user')));
    expect(s.picked).toHaveLength(1);
    t1.points[s.picked[0]!]!.forEach((x, k) => expect(x).toBeCloseTo(mid[k]!, 9));
    await host.undo();
    const back = mem.stepped('b', 'a', 'user');
    expect(back).toHaveProperty('restore');
    const t2 = topoOf(host.design);
    s.carryTo(t2);
    s.restore((back as { restore: PickSnapshot }).restore);
    expect(s.picked.map((i) => [...t2.points[i]!]).sort()).toEqual([a, b].map((i) => [...t0.points[i]!]).sort());
  });

  it('Collapse keeps one merged point picked for each joined group', async () => {
    const host = await loopHost(loftedBytes);
    const t0 = topoOf(host.design);
    const s = new EditSelection(1, t0);
    // Two edges on the middle ring that share no point: two groups, each merged at its own centre.
    const ring = t0.edges.filter(([i, j]) => t0.points[i]![1] === 4 && t0.points[j]![1] === 4);
    const first = ring[0]!;
    const second = ring.find(([i, j]) => ![i, j].some((x) => first.includes(x)) && !t0.edges.some(([p, q]) => (first.includes(p) && [i, j].includes(q)) || (first.includes(q) && [i, j].includes(p))))!;
    s.setMany([...first, ...second], 'replace');
    const moves = mergeMoves(t0, s.pointIndices(), 'collapse');
    expect(new Set(moves.map((m) => m.to.join(','))).size).toBe(2);
    const mem = new MoveMemory();
    mem.expect(moves, 'a', { oneWay: true });
    await host.edit('Collapse', mergeEdit(1, s.elements()!, 'collapse', {}));
    const t1 = topoOf(host.design);
    s.carryTo(t1, mapOf(mem.stepped('a', 'b', 'user')));
    expect(s.picked).toHaveLength(2);
  });

  it('with a clip plane the carried pick keeps the seam points core snapped back onto it', () => {
    const s = new EditSelection(1, symT);
    s.setMany([seamIndex], 'replace');
    // Moved 1 ft across the plane: core keeps the seam point at x = 0, so the pick must look for it there.
    const m = api.translation([1, 0.5, 0]);
    const mem = new MoveMemory();
    const clip: api.SymmetrySpec[] = [{ axis: 'x', at: 0, keep: 'positive' }];
    mem.expect(new ElementPreview(symT, [seamIndex], clip).moves(m), 'a');
    const r = api.applyEdit(api.loadDesign(bytesWith(grid(4, 1, -2))), api.moveElements(1, { points: [[0, 0, 0]] }, m, { clip }));
    const t1 = topoOf(r.design);
    s.carryTo(t1, mapOf(mem.stepped('a', 'b', 'user')));
    expect(s.picked).toHaveLength(1);
    expect([...t1.points[s.picked[0]!]!]).toEqual([0, 0.5, 0]);
  });
});
