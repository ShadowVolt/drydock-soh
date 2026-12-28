// SPDX-License-Identifier: MIT
// What a run_script script sees while it runs: a trial of the design and its companion together, as the one undo step
// it becomes would leave them. Every test goes through the real run_script; the trial's end state is read from the
// run's own bridge and compared with what the commit made.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { Bridge, SCRIPT_BUDGET } from '../src/sandbox/bridge';
import { SCRIPT_LIMITS } from '../src/sandbox/run';
import { runScript } from '../src/tools/script';

const ROOMY = Object.freeze({ ...SCRIPT_LIMITS, timeMs: 20_000 });

let base: string;
let bridge: Bridge | null = null;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-trial-'));
  const call = Bridge.prototype.call;
  vi.spyOn(Bridge.prototype, 'call').mockImplementation(function (this: Bridge, name, args) {
    bridge = this;
    return call.call(this, name, args);
  });
});
afterEach(() => {
  vi.restoreAllMocks();
  bridge = null;
  rmSync(base, { recursive: true, force: true });
});

/** The prop library: one prop, Box, of one Mesh part. */
function library(): { design: api.Design; companion: api.Companion; path: string } {
  const d = api.applyEdit(api.newDesign('spacecraft', 'Props'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design;
  const doc = new api.DesignDocument(d as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } as never });
  doc.apply(api.commandOfCompanionEdit(api.makeProp('Box', [1])) as never);
  return { design: doc.design as never, companion: doc.companion as never, path: 'Props.SoH' };
}

interface Ship {
  s: Session;
  hull: number;
  follows: number;
  never: number;
  /** A Mesh box with live symmetry on x = 20. */
  mirrored: number;
  /** A Mesh box and its linked copy. */
  linked: number;
  copy: number;
  texture: string;
  placed: string;
}

/**
 * A design whose companion holds something of each kind: an overlay set never to follow, a part name, live symmetry,
 * a linked copy, a texture, and a placed prop.
 */
async function ship(): Promise<Ship> {
  const s = new Session(rootedFiles(base));
  s.projectRoot = base;
  s.attach(new api.DesignDocument(api.newDesign('spacecraft', 'Trial') as never), null, { companionUnreadable: false });
  s.setBaseline(s.doc!.design, api.allChecks(s.doc!.design).problems);
  const added = async (e: api.Edit): Promise<number> => {
    const had = new Set(s.doc!.design.parts.map((p) => p.id));
    await s.edit('setup', [e]);
    return s.doc!.design.parts.find((p) => !had.has(p.id))!.id;
  };
  const hull = await added(api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [10, 10, 2]) }));
  const plate = (x: number): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x, 4.5, 1], [x + 1, 5.5, 2.03]).filter((f) => f.tris.every((t) => t.every((c) => c.pos[2] > 2))) });
  const follows = await added(plate(2));
  const never = await added(plate(7));
  const mirrored = await added(api.addPartOfType('Mesh', { faces: api.box([18, 0, 0], [22, 4, 4]) }));
  const linked = await added(api.addPartOfType('Mesh', { faces: api.box([30, 0, 0], [34, 4, 4]) }));
  const copy = await added(api.duplicateLinked(linked, api.translation([0, 10, 0])));
  const png = api.generateTexture('grating', { sizePx: 64 } as never).png;
  mkdirSync(join(base, 'textures'));
  writeFileSync(join(base, 'textures/plate.png'), png);
  await s.edit('setup', [api.setOverlay(never, 'never')]);
  await s.edit('setup', [api.addTexture({ png, file: 'textures/plate.png', name: 'Plate' } as never)]);
  await s.edit('setup', [api.placeProps(library() as never, [{ prop: 'prop-1', matrix: api.translation([40, 0, 0]), roomGroup: null }])]);
  await s.companionEdit(api.setPartName(hull, 'Slab'));
  await s.companionEdit(api.setLiveSymmetry(mirrored, { axis: 'x', at: 20, keep: 'positive' }));
  const texture = api.surfaceOf(s.doc!.design as never, s.doc!.companion as never).textures.at(-1)!.id;
  const placed = Object.keys(api.placedPropsOf(s.doc!.companion as never).placed)[0]!;
  return { s, hull, follows, never, mirrored, linked, copy, texture, placed };
}

const run = (s: Session, code: string, inputs?: Record<string, Uint8Array>) => runScript(s, { code: `${HELPERS}\n${code}`, description: 'trial', ...(inputs ? { inputs } : {}) }, ROOMY);

/** The script's own reads: a part's extent on an axis, in a design. */
const HELPERS = `
const span = (d, id, axis) => {
  const v = api.facesOf(d, id).flatMap((f) => f.tris.flat().map((c) => c.pos[axis]));
  return [Math.round(Math.min(...v) * 100) / 100, Math.round(Math.max(...v) * 100) / 100];
};
const up = (id, z) => api.transformParts([id], api.translation([0, 0, z]));
const face = (id, axis, at) => api.facesOf(design, id).findIndex((f) => f.tris.every((t) => t.every((c) => Math.abs(c.pos[axis] - at) < 1e-6)));
const refused = (f) => { try { f(); return null; } catch (e) { return e.message; } };
`;

const spanOf = (s: Session, id: number, axis: 0 | 1 | 2): number[] => {
  const v = api.facesOf(s.doc!.design as never, id).flatMap((f) => f.tris.flat().map((c) => c.pos[axis]));
  return [Math.round(Math.min(...v) * 100) / 100, Math.round(Math.max(...v) * 100) / 100];
};

/** The trial's end state is the committed one: the design's bytes and the companion's text. */
function expectTrialIsCommit(s: Session): void {
  expect(api.saveDesign(bridge!.working)).toEqual(api.saveDesign(s.doc!.design as never));
  expect(api.writeCompanion(bridge!.workingCompanion as never)).toBe(api.writeCompanion(s.doc!.companion as never));
}

describe('run_script reads a trial of the design and its companion', () => {
  it('a hull move leaves an overlay set never to follow where it is, as the commit does', async () => {
    const { s, hull, follows, never } = await ship();
    const r = await run(s, `api.transformParts([${hull}], api.translation([0, 0, 1])); return [span(design, ${follows}, 2)[1], span(design, ${never}, 2)[1]];`);
    expect(r.value).toEqual([3.03, 2.03]);
    expect([spanOf(s, follows, 2)[1], spanOf(s, never, 2)[1]]).toEqual([3.03, 2.03]);
    expectTrialIsCommit(s);
  });

  it('takes renameTexture, setTextureKind and duplicatePlacedProps, as the real step does', async () => {
    const { s, texture, placed } = await ship();
    const parts = s.doc!.design.parts.length;
    const r = await run(
      s,
      `api.renameTexture('${texture}', 'Nose');
       api.setTextureKind('${texture}', false);
       api.duplicatePlacedProps(['${placed}'], api.translation([0, 8, 0]));
      `,
    );
    expect(r.value).toBeNull();
    expect(s.doc!.design.parts).toHaveLength(parts + 1);
    expect(api.surfaceOf(s.doc!.design as never, s.doc!.companion as never).textures.at(-1)!.name).toBe('Nose');
    expectTrialIsCommit(s);
  });

  it('runs an edit on a part with live symmetry, or on a linked copy, as the commit does', async () => {
    const { s, mirrored, linked, copy } = await ship();
    const r = await run(
      s,
      `const half = api.facesOf(design, ${mirrored}).findIndex((f) => f.tris.every((t) => t.every((c) => c.pos[0] === 22)));
       api.pushPull(${mirrored}, { faces: [half] }, { distance: 1 });
       const top = api.facesOf(design, ${linked}).findIndex((f) => f.tris.every((t) => t.every((c) => c.pos[2] === 4)));
       api.pushPull(${linked}, { faces: [top] }, { distance: 2 });
       return [span(design, ${mirrored}, 0), span(design, ${copy}, 2)];`,
    );
    expect(r.value).toEqual([[17, 23], [0, 6]]);
    expect([spanOf(s, mirrored, 0), spanOf(s, copy, 2)]).toEqual([[17, 23], [0, 6]]);
    expectTrialIsCommit(s);
  });

  it('mirrors faces named on the far half of a live part, edit after edit, as the commit does', async () => {
    const { s, mirrored } = await ship();
    const r = await run(
      s,
      `const far = api.facesOf(design, ${mirrored}).findIndex((f) => f.tris.every((t) => t.every((c) => c.pos[0] === 18)));
       api.pushPull(${mirrored}, { faces: [far] }, { distance: 1 });
       api.pushPull(${mirrored}, { box: [[16.9, -0.1, -0.1], [17.1, 4.1, 4.1]] }, { distance: 1 });
       return span(design, ${mirrored}, 0);`,
    );
    expect(r.value).toEqual([16, 24]);
    expectTrialIsCommit(s);
  });

  it('a list of edits that touch links, symmetry, overlays, names, layers and placed props ends where the commit does', async () => {
    const k = await ship();
    const before = api.writeCompanion(k.s.doc!.companion as never);
    const png = api.generateTexture('hullPlating', { sizePx: 64 } as never).png;
    await run(
      k.s,
      `api.transformParts([${k.hull}], api.translation([0, 0, 1]));
       api.duplicateLinked(${k.linked}, api.translation([0, 20, 0]));
       api.duplicatePart(${k.mirrored}, api.translation([0, 20, 0]));
       const top = api.facesOf(design, ${k.linked}).findIndex((f) => f.tris.every((t) => t.every((c) => c.pos[2] === 4)));
       api.pushPull(${k.linked}, { faces: [top] }, { distance: 2 });
       api.deletePart(${k.hull});
       api.setOverlay(${k.follows}, 'never');
       api.addTexture({ png: inputs.png, file: 'textures/more.png', name: 'More' });
       api.renameTexture('${k.texture}', 'Nose');
       api.startStack('${k.texture}');
       api.duplicatePlacedProps(['${k.placed}'], api.translation([0, 8, 0]));
       api.deletePart(${k.copy});`,
      { png },
    );
    expect(api.writeCompanion(k.s.doc!.companion as never)).not.toBe(before);
    expectTrialIsCommit(k.s);
  });

  it("an edit's geometry sees the companion as the edits before it left it, in the script as in the commit", async () => {
    const { s, hull, follows } = await ship();
    const r = await run(s, `api.setOverlay(${follows}, 'never'); api.transformParts([${hull}], api.translation([0, 0, 1])); return span(design, ${follows}, 2)[1];`);
    expect(r.value).toBe(2.03);
    expect(spanOf(s, follows, 2)[1]).toBe(2.03);
    expectTrialIsCommit(s);
  });

  it('a group that symmetry wraps is built with the companion as the edits before it left it, after a read too', async () => {
    const { s, hull, follows } = await ship();
    await s.companionEdit(api.setLiveSymmetry(hull, { axis: 'x', at: 5, keep: 'positive' }));
    const r = await run(
      s,
      `api.setOverlay(${follows}, 'never');
       const top = face(${hull}, 2, 2);
       api.pushPull(${hull}, { faces: [top] }, { distance: 1 });
       return span(design, ${follows}, 2)[1];`,
    );
    expect(r.value).toBe(2.03);
    expect(spanOf(s, follows, 2)[1]).toBe(2.03);
    expectTrialIsCommit(s);
  });

  it('a refused edit leaves the trial as it was, whether the design or the companion step refuses it', async () => {
    const { s, hull, linked, copy, never, texture } = await ship();
    const r = await run(
      s,
      `api.renameTexture('${texture}', 'Nose');
       const a = refused(() => api.renameTexture('tex-99', 'x'));
       const b = refused(() => api.joinParts(${hull + 0}, [${linked}]));
       const c = refused(() => api.joinParts(${never}, [${copy}]));
       const mid = api.saveDesign(design).length;
       api.transformParts([${hull}], api.translation([0, 0, 1]));
       return [a !== null, b !== null, c, span(design, ${never}, 2)[1], api.facesOf(design, ${copy}).length];`,
    );
    const [a, b, c, z, faces] = r.value as [boolean, boolean, string, number, number];
    expect([a, b, z, faces]).toEqual([true, true, 2.03, 12 / 2]);
    expect(c).toMatch(/linked/);
    expect(bridge!.edits.map((e) => e.op)).toEqual(['renameTexture', 'transformParts']);
    expectTrialIsCommit(s);
  });

  it('each design handle carries its own companion', async () => {
    const { s, hull, follows, texture } = await ship();
    const lib = api.saveDesign(api.applyEdit(api.newDesign('spacecraft', 'Lib'), api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) })).design);
    const png = api.generateTexture('hullPlating', { sizePx: 64 } as never).png;
    const r = await run(
      s,
      // Edit data written out: calling an edit builder in a script makes the edit on the open design.
      `const never = { op: 'setOverlay', args: [${follows}, 'never'] };
       const move = { op: 'transformParts', args: [[${hull}], api.translation([0, 0, 1])] };
       const rename = { op: 'renameTexture', args: ['tex-17', 'Aft'] };
       const stays = api.applyEdit(design, never).design;
       const top = (d) => span(api.applyEdit(d, move).design, ${follows}, 2)[1];
       const added = api.applyEdits(design, [{ op: 'addTexture', args: [{ png: inputs.png, file: 'textures/more.png', name: 'More' }] }]).design;
       const onAdded = refused(() => api.applyEdit(added, rename));
       const onWorking = refused(() => api.applyEdit(design, rename));
       const loaded = api.loadDesign(inputs.lib);
       const onLoaded = refused(() => api.applyEdit(loaded, { op: 'renameTexture', args: ['${texture}', 'x'] }));
       api.addTexture({ png: inputs.png, file: 'textures/other.png', name: 'Other' });
       return [top(stays), top(design), onAdded, onWorking, onLoaded];`,
      { png, lib },
    );
    const [stays, moves, onAdded, onWorking, onLoaded] = r.value as [number, number, string | null, string | null, string | null];
    expect([stays, moves]).toEqual([2.03, 3.03]);
    expect(onAdded).toBeNull();
    expect(onWorking).toMatch(/no texture/);
    expect(onLoaded).toMatch(/no texture/);
    expectTrialIsCommit(s);
  });

  it("an edit that redraws a picture is given the session's source pictures, in the script as in the commit", async () => {
    const { s, hull } = await ship();
    const r = await run(s, `api.applyTexture([{ part: ${hull} }], 'tex-1'); api.startStack('tex-1'); return null;`);
    expect(r.value).toBeNull();
    expectTrialIsCommit(s);
  });

  it('a prop update that drops a member records no deletion, in the script as in the commit', async () => {
    const box = (x: number): api.Edit => api.addPartOfType('Mesh', { faces: api.box([x, 0, 0], [x + 1, 1, 1]) });
    const made = api.applyEdits(api.newDesign('spacecraft', 'Props'), [box(0), box(2)]).design;
    const lib = new api.DesignDocument(made as never, { companion: { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } as never });
    const change = (e: api.CompanionEdit): void => void lib.apply(api.commandOfCompanionEdit(e) as never);
    change(api.makeProp('Pair', [1, 2]));
    const v1 = { design: lib.design as never, companion: lib.companion as never, path: 'Props.SoH' };
    const key = Object.keys((lib.companion as never as api.Companion).library!.props)[0]!;
    const s = new Session(rootedFiles(base));
    s.projectRoot = base;
    s.attach(new api.DesignDocument(api.newDesign('spacecraft', 'Trial') as never), null, { companionUnreadable: false });
    s.setBaseline(s.doc!.design, api.allChecks(s.doc!.design).problems);
    await s.edit('place', [api.placeProps(v1 as never, [{ prop: key, matrix: api.translation([0, 0, 0]), roomGroup: null }])]);
    change(api.updateProp(key, 'Pair', [1], []));
    const [ref] = Object.keys(api.placedPropsOf(s.doc!.companion as never).libraries);
    const text = JSON.stringify(api.writeCompanion(lib.companion as never));
    await run(
      s,
      `api.updateProps({ '${ref}': { design: api.loadDesign(inputs.lib), companion: api.readCompanion(${text}).companion, path: 'Props.SoH' } });`,
      { lib: api.saveDesign(lib.design as never) },
    );
    expect(s.doc!.design.parts).toHaveLength(1);
    expect(Object.values(api.placedPropsOf(s.doc!.companion as never).placed)[0]!.removed).toEqual([]);
    expectTrialIsCommit(s);
  });

  it('an edit refused for its triangles is not in the trial', async () => {
    const d = api.newDesign('spacecraft') as api.Design;
    const b = new Bridge(d, { ...SCRIPT_BUDGET, runTriangles: 10 });
    const add = api.addPartOfType('Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) });
    expect(() => b.call('addPartOfType', [add.args[0], add.args[1]])).toThrow(/the edit wasn't made/);
    expect([b.edits.length, b.working === d]).toEqual([0, true]);
  });

  it('an edit is given the pictures it would be given in a call of its own, whatever edit comes after it', () => {
    const given: string[][] = [];
    const b = new Bridge(api.newDesign('spacecraft') as api.Design, undefined, {
      prepare: (list) => {
        given.push(list.map((e) => e.op));
        return list.map((e) => (e.op === 'setDesignProperties' ? api.setDesignProperties({ name: 'With pictures' }) : e));
      },
    });
    b.call('setDesignProperties', [{ name: 'Without' }]);
    b.call('addPartOfType', ['Mesh', { faces: api.box([0, 0, 0], [1, 1, 1]) }]);
    expect(given).toEqual([['setDesignProperties'], ['addPartOfType']]);
    expect(b.working.name).toBe('With pictures');
    expect(b.steps[0]!.wrapped[0]).toEqual(api.setDesignProperties({ name: 'With pictures' }));
  });

  it('a read that takes a companion gets the open design companion when the script leaves it out or gives null', async () => {
    const k = await ship();
    await k.s.edit('room', [api.addRoom({ box: [[0, 20, 0], [12, 30, 8]] }, { name: 'Mess' })]);
    await k.s.edit('helm', [api.addPartOfType('StationHelm', { at: [6, 28, 2.4], facing: [0, 1, 0] })]);
    const parts = k.s.doc!.design.parts;
    const helm = parts.find((p) => p.type === api.PART_TYPES.StationHelm)!.id;
    const mess = parts.find((p) => p.type === api.PART_TYPES.RoomVoid)!.id;
    await k.s.companionEdit(api.setStationSet(helm, { add: [mess], remove: [] }));
    const r = await run(k.s, `const of = (x) => x.sets.find((s) => s.station === ${helm}).members.includes(${mess}); return [of(api.stationSets(design)), of(api.stationSets(design, null))];`);
    // Null in its place is the same as leaving it out (sandbox/bridge.ts COMPANION_AT).
    expect(r.value).toEqual([true, true]);
  });
});

describe('the edits between two reads are one group, built once at the read', () => {
  /** An 8 ft box kept symmetric about x = 0. */
  async function symmetricBox(faces = api.box([-4, -4, -4], [4, 4, 4])): Promise<{ s: Session; id: number }> {
    const s = new Session(rootedFiles(base));
    s.projectRoot = base;
    s.attach(new api.DesignDocument(api.newDesign('spacecraft', 'Groups') as never), null, { companionUnreadable: false });
    s.setBaseline(s.doc!.design, api.allChecks(s.doc!.design).problems);
    await s.edit('setup', [api.addPartOfType('Mesh', { faces })]);
    const id = s.doc!.design.parts.at(-1)!.id;
    await s.companionEdit(api.setLiveSymmetry(id, { axis: 'x', at: 0, keep: 'positive' }));
    return { s, id };
  }
  const box = (s: Session, id: number): number[][] => [spanOf(s, id, 0), spanOf(s, id, 1), spanOf(s, id, 2)];

  it('a face found after an earlier edit on a symmetric part is the face the next edit changes', async () => {
    const { s, id } = await symmetricBox();
    const r = await run(
      s,
      `api.pushPull(${id}, { faces: [face(${id}, 0, 4)] }, { distance: 1 });
       api.pushPull(${id}, { faces: [face(${id}, 2, 4)] }, { distance: 1 });
       return [span(design, ${id}, 0), span(design, ${id}, 1), span(design, ${id}, 2)];`,
    );
    expect(r.value).toEqual([[-5, 5], [-4, 4], [-4, 5]]);
    expect(box(s, id)).toEqual(r.value);
    expect(bridge!.steps).toHaveLength(2);
    expectTrialIsCommit(s);
  });

  it('two faces found in one read are both changed, with no read between the edits', async () => {
    const { s, id } = await symmetricBox();
    await run(
      s,
      `const side = face(${id}, 0, 4), top = face(${id}, 2, 4);
       api.pushPull(${id}, { faces: [side] }, { distance: 1 });
       api.pushPull(${id}, { faces: [top] }, { distance: 1 });`,
    );
    expect(box(s, id)).toEqual([[-5, 5], [-4, 4], [-4, 5]]);
    expect(bridge!.steps).toHaveLength(1);
    expectTrialIsCommit(s);
  });

  it('a point move on the seam is tried held at the plane, so the next edit finds the point where it is', async () => {
    // Two cells wide, so the part has points on its plane.
    let d = api.applyEdit(api.newDesign('spacecraft', 'Seam'), api.addPartOfType('Mesh', { faces: api.box([-4, -4, -4], [4, 4, 4]) })).design;
    d = api.applyEdit(d, api.loopCut(d.parts[0]!.id, { near: [0, -4, -4] }, { at: 0.5 })).design;
    const { s, id } = await symmetricBox(api.facesOf(d, d.parts[0]!.id));
    await run(
      s,
      `api.moveElements(${id}, { points: [[0, -4, 4]] }, api.translation([1, 0, 1]));
       api.moveElements(${id}, { points: [[0, -4, 5]] }, api.translation([0, 0, 1]));`,
    );
    expect(box(s, id)).toEqual([[-4, 4], [-4, 4], [-4, 6]]);
    expectTrialIsCommit(s);
  });

  it('a face found again on a linked copy, or on its mate, is the face the next edit changes', async () => {
    const { s, linked, copy } = await ship();
    await run(
      s,
      `api.loopCut(${linked}, { near: [32, 0, 0] }, { at: 0.5 });
       api.pushPull(${linked}, { faces: [face(${linked}, 0, 34)] }, { distance: 1 });
       api.pushPull(${copy}, { faces: [face(${copy}, 2, 0)] }, { distance: 2 });`,
    );
    for (const id of [linked, copy]) expect([spanOf(s, id, 0), spanOf(s, id, 2)]).toEqual([[30, 35], [-2, 4]]);
    expect([spanOf(s, linked, 1), spanOf(s, copy, 1)]).toEqual([[0, 4], [10, 14]]);
    expectTrialIsCommit(s);
  });

  it('40 point moves on a symmetric part of 512 faces are one build', { timeout: 60_000 }, async () => {
    const { s, id } = await symmetricBox(api.sphere([0, 0, 0], 8, 32, 16));
    const code = `const seen = new Set(), pts = [];
      for (const f of api.facesOf(design, ${id})) for (const t of f.tris) for (const c of t) if (c.pos[0] > 1 && !seen.has(c.pos.join())) { seen.add(c.pos.join()); pts.push(c.pos); }
      for (let i = 0; i < 40; i++) api.moveElements(${id}, { points: [pts[i]] }, api.translation([0.05, 0, 0]));`;
    // It took about 0.9 s before scripts followed symmetry, and 10 s when every edit ran the list again.
    await runScript(s, { code, description: 'trial' }, { ...ROOMY, timeMs: 5000 });
    expect(bridge!.steps).toHaveLength(1);
    expect(bridge!.edits).toHaveLength(40);
    expectTrialIsCommit(s);
  });

  it('calls that are not given the design build nothing, so the edits around them stay one group', async () => {
    const { s, id } = await symmetricBox();
    const lib = api.saveDesign(library().design);
    await run(
      s,
      `const other = api.loadDesign(inputs.lib);
       const side = face(${id}, 0, 4), top = face(${id}, 2, 4);
       api.pushPull(${id}, { faces: [side] }, { distance: 1 });
       api.facesOf(other, 1); api.checkDesign(other); api.box([0, 0, 0], [1, 1, 1]); api.PART_TYPES; console.log(design);
       api.pushPull(${id}, { faces: [top] }, { distance: 1 });
       return design;`,
      { lib },
    );
    expect(bridge!.steps).toHaveLength(1);
    expect(box(s, id)).toEqual([[-5, 5], [-4, 4], [-4, 5]]);
  });

  it('a design made from the open one starts from the edits so far, symmetry and links followed, and leaves them be', async () => {
    const { s, mirrored, hull, follows } = await ship();
    const r = await run(
      s,
      `api.pushPull(${mirrored}, { faces: [face(${mirrored}, 0, 22)] }, { distance: 1 });
       const a = api.applyEdit(design, { op: 'setOverlay', args: [${follows}, 'never'] }).design;
       api.transformParts([${hull}], api.translation([0, 0, 1]));
       const b = api.applyEdit(a, { op: 'transformParts', args: [[${hull}], api.translation([0, 0, 5])] }).design;
       return [span(a, ${mirrored}, 0), span(b, ${hull}, 2), span(b, ${follows}, 2)[1], span(design, ${hull}, 2), span(design, ${follows}, 2)[1]];`,
    );
    expect(r.value).toEqual([[17, 23], [5, 7], 2.03, [1, 3], 3.03]);
    expectTrialIsCommit(s);
  });

  it('a symmetric part moved whole, read, then edited keeps its plane with it', async () => {
    const { s, id } = await symmetricBox();
    const r = await run(
      s,
      `api.transformParts([${id}], api.translation([10, 0, 0]));
       api.pushPull(${id}, { faces: [face(${id}, 0, 14)] }, { distance: 1 });`,
    );
    expect(spanOf(s, id, 0)).toEqual([5, 15]);
    expect(r.text.split('\n')[0]).toBe(`Part ${id} has live symmetry on (x = 10 ft, +x kept), so this ran with it.`);
    expectTrialIsCommit(s);
  });

  it('a symmetric part moved whole and edited with no read between is refused at the edit, which says to read first', async () => {
    const { s, id } = await symmetricBox();
    const r = await run(
      s,
      `const side = face(${id}, 0, 4);
       api.transformParts([${id}], api.translation([10, 0, 0]));
       const said = refused(() => api.pushPull(${id}, { faces: [side] }, { distance: 1 }));
       api.pushPull(${id}, { faces: [face(${id}, 0, 14)] }, { distance: 2 });
       return said;`,
    );
    expect(r.value).toMatch(/its plane moves with the part\. Send the move in its own call\. In a script, reading the design between the move and the other edit is enough\.$/);
    expect(spanOf(s, id, 0)).toEqual([4, 16]);
    expectTrialIsCommit(s);
  });

  it('a linked copy made in the script and read follows the edits after the read', async () => {
    const { s, linked, copy } = await ship();
    const r = await run(
      s,
      `const copied = { op: 'duplicateLinked', args: [${linked}, api.translation([0, 20, 0])] };
       const made = api.applyEdit(design, copied).change.added[0];
       api.duplicateLinked(...copied.args);
       api.pushPull(${linked}, { faces: [face(${linked}, 2, 4)] }, { distance: 2 });
       return made;`,
    );
    for (const id of [linked, copy, r.value as number]) expect(spanOf(s, id, 2)).toEqual([0, 6]);
    expectTrialIsCommit(s);
  });

  /** An 8 ft square section loft, whose top crease bevelled 1.99 ft wide, all but to the plane, leaves a sliver at the seam once it is mirrored. */
  const loft = (): api.Edit => {
    const frames = [0, 4, 8].map((y) => ({ origin: [0, y, 0], u: [0, 0, 1], v: [1, 0, 0], profile: [[-2, -2], [2, -2], [2, 2], [-2, 2]] }));
    return api.addSectionLoft({ frames, caps: 'both' } as never);
  };
  // The bevel makes this one since 1.1.0. The skipped tests need another edit that only the seam refuses.
  const SLIVER = '{ edges: [{ a: [2, 0, 2], b: [2, 4, 2] }, { a: [2, 4, 2], b: [2, 8, 2] }] }, { width: 1.99 }';
  async function symmetricLoft(): Promise<{ s: Session; id: number; other: number }> {
    const { s } = await symmetricBox();
    const other = s.doc!.design.parts.at(-1)!.id;
    await s.edit('setup', [loft()]);
    const id = s.doc!.design.parts.at(-1)!.id;
    await s.companionEdit(api.setLiveSymmetry(id, { axis: 'x', at: 0, keep: 'positive' }));
    return { s, id, other };
  }

  it.skip('a refusal by the seam comes at the read, names the edits, and drops the group; the script can go on', async () => {
    const { s, id, other } = await symmetricLoft();
    const r = await run(
      s,
      `api.setDesignProperties({ name: 'Kept' });
       api.facesOf(design, ${id});
       api.pushPull(${other}, { box: [[3.9, -5, -5], [4.1, 5, 5]] }, { distance: 1 });
       api.bevelEdges(${id}, ${SLIVER});
       const many = refused(() => span(design, ${other}, 0));
       const after = [span(design, ${other}, 0), api.facesOf(design, ${id}).length];
       api.bevelEdges(${id}, ${SLIVER});
       const one = refused(() => api.checkDesign(design));
       api.pushPull(${other}, { box: [[3.9, -5, -5], [4.1, 5, 5]] }, { distance: 2 });
       return [many, after, one];`,
    );
    const [many, after, one] = r.value as [string, [number[], number], string];
    expect(many).toMatch(/^The 2 edits made since the script last read the design, edit 2 \(pushPull\) to edit 3 \(bevelEdges\), were refused together, so none of them was made: can't edit with symmetry \(part \d+\): .*sliver/);
    expect(after[0]).toEqual([-4, 4]);
    expect(one).toMatch(/^Edit 4 \(bevelEdges\) was refused when the design was read, so it wasn't made: can't edit with symmetry .*sliver.*try another width/);
    expect(s.doc!.design.name).toBe('Kept');
    expect(spanOf(s, other, 0)).toEqual([-6, 6]);
    expect(bridge!.edits.map((e) => e.op)).toEqual(['setDesignProperties', 'pushPull']);
    // The answer says what was left out, as a script may catch the refusal and say nothing.
    expect(r.warnings).toEqual(expect.arrayContaining([many, one]));
    expectTrialIsCommit(s);
  });

  it.skip('a refusal by the seam of a part that is a linked copy too names the edits, not the wrappers around them', async () => {
    const { s, id, other } = await symmetricLoft();
    await s.edit('setup', [api.duplicateLinked(id, api.translation([0, 30, 0]))]);
    const r = await run(
      s,
      `api.pushPull(${other}, { box: [[3.9, -5, -5], [4.1, 5, 5]] }, { distance: 1 });
       api.bevelEdges(${id}, ${SLIVER});
       return refused(() => api.checkDesign(design));`,
    );
    expect(r.value).toMatch(/^The 2 edits made since the script last read the design, edit 1 \(pushPull\) to edit 2 \(bevelEdges\), were refused together, so none of them was made: can't edit with symmetry/);
    expect(r.text).toMatch(/the script made no edits/);
    expect(r.warnings).toEqual([r.value]);
  });

  it.skip('the triangles of a dropped group are no longer in the design the next edit is measured against', async () => {
    const { s, id } = await symmetricLoft();
    const open = s.doc!;
    const b = new Bridge(open.design as never, undefined, { companion: open.companion as never });
    const bevel = (): unknown => b.call('bevelEdges', [id, { edges: [{ a: [2, 0, 2], b: [2, 4, 2] }, { a: [2, 4, 2], b: [2, 8, 2] }] }, { width: 1.99 }]);
    bevel();
    const once = b.spent.triangles;
    expect(once).toBeGreaterThan(0);
    expect(() => b.working).toThrow(/sliver/);
    bevel();
    expect(b.spent.triangles).toBe(2 * once);
  });

  it('a refusal inside a group names the edit the group refused, by its place among the script calls', async () => {
    // The box's plate follows the box once the whole group is built, so the move of the plate finds no corner there yet.
    const { s, id } = await symmetricBox();
    await s.edit('setup', [api.addPartOfType('Mesh', { faces: api.box([1, -1, 4], [2, 1, 4.03]).filter((f) => f.tris.every((t) => t.every((c) => c.pos[2] > 4.01))) })]);
    const plate = s.doc!.design.parts.at(-1)!.id;
    const r = await run(
      s,
      `refused(() => api.deletePart(999));
       api.pushPull(${id}, { box: [[-4.1, -4.1, 3.9], [4.1, 4.1, 4.01]] }, { distance: 1 });
       const moved = refused(() => api.moveElements(${plate}, { points: [[1, -1, 5.03]] }, api.translation([0, -0.5, 0])));
       return [moved, refused(() => api.facesOf(design, ${plate})), span(design, ${id}, 2)];`,
    );
    const [moved, said, z] = r.value as [string | null, string, number[]];
    expect(moved).toBeNull();
    expect(said).toMatch(/^Edit 3 \(moveElements\) was refused when the design was read, so none of the 2 edits made since the script last read it, edit 2 \(pushPull\) to edit 3 \(moveElements\), was made: (?!edit)/);
    expect(z).toEqual([-4, 4]);
  });

  it.skip('a script that never reads gives what the commit makes, and a refusal at its end changes nothing', async () => {
    const { s, id, other } = await symmetricLoft();
    const before = s.doc!.design;
    const push = `api.pushPull(${other}, { box: [[3.9, -5, -5], [4.1, 5, 5]] }, { distance: 1 });`;
    await expect(run(s, `${push} api.bevelEdges(${id}, ${SLIVER});`)).rejects.toThrow(/so the design is unchanged\.\n.*edit 1 \(pushPull\) to edit 2 \(bevelEdges\).*sliver/s);
    expect(s.doc!.design).toBe(before);
    const steps = s.doc!.historyStates().states.length;
    await run(s, `${push} ${push.replace('3.9', '4.9').replace('4.1', '5.1')}`);
    expect(spanOf(s, other, 0)).toEqual([-6, 6]);
    expect(s.doc!.historyStates().states.length).toBe(steps + 1);
    expectTrialIsCommit(s);
  });

  it('a face named on the far half after edits that changed the faces is refused at the edit, which says to read again', async () => {
    const { s, id } = await symmetricBox();
    const r = await run(
      s,
      `const far = face(${id}, 0, -4);
       api.inset(${id}, { faces: [face(${id}, 0, 4)] }, { width: 1 });
       const said = refused(() => api.pushPull(${id}, { faces: [far] }, { distance: 1 }));
       api.pushPull(${id}, { box: [[3.9, -3.1, -3.1], [4.1, 3.1, 3.1]] }, { distance: 1 });
       return said;`,
    );
    expect(r.value).toMatch(/can't be matched to the \+x half after the edits made since the script last read the design, so the edit wasn't made\. Name the \+x faces instead, or read the part's faces again first\.$/);
    expect(spanOf(s, id, 0)).toEqual([-5, 5]);
    expectTrialIsCommit(s);
  });

  it('the answer says once which parts ran with symmetry, what was mirrored, and which copies followed', async () => {
    const { s, mirrored, linked } = await ship();
    const r = await run(
      s,
      `api.pushPull(${mirrored}, { faces: [face(${mirrored}, 0, 22)] }, { distance: 1 });
       api.pushPull(${mirrored}, { faces: [face(${mirrored}, 0, 17)] }, { distance: 1 });
       api.setDesignProperties({ name: 'After' });
       api.pushPull(${linked}, { faces: [face(${linked}, 2, 4)] }, { distance: 1 });`,
    );
    const lines = r.text.split('\n');
    expect(lines[0]).toBe(`Part ${mirrored} has live symmetry on (x = 20 ft, +x kept), so this ran with it.`);
    expect(lines.filter((l) => /has live symmetry on/.test(l))).toHaveLength(1);
    expect(lines.filter((l) => /^The elements named are on the -x half/.test(l))).toHaveLength(1);
    expect((r.warnings ?? []).join('\n')).toMatch(/linked/);
    expect(spanOf(s, mirrored, 0)).toEqual([16, 24]);
  });

  it("a script's own withSymmetry turns the live following off for its group alone, as it does for a list of edits", async () => {
    const { s, id } = await symmetricBox();
    const other = await (async () => {
      await s.edit('setup', [api.addPartOfType('Mesh', { faces: api.box([10, 0, 0], [14, 4, 4]) })]);
      return s.doc!.design.parts.at(-1)!.id;
    })();
    const push = `api.pushPull(${id}, { box: [[3.9, -5, -5], [4.1, 5, 5]] }, { distance: 1 });`;
    const r = await run(
      s,
      `api.withSymmetry([{ part: ${other}, axis: 'x', at: 12 }], [{ op: 'pushPull', args: [${other}, { box: [[13.9, -1, -1], [14.1, 5, 5]] }, { distance: 1 }] }]);
       api.facesOf(design, ${id});
       ${push}
       const live = span(design, ${id}, 0);
       api.pushPull(${id}, { box: [[-4.1, -4.1, 3.9], [5.1, 4.1, 4.1]] }, { distance: 1 });
       api.pushPull(${id}, { faces: [face(${id}, 0, -5)] }, { distance: 1 });
       api.withSymmetry([{ part: ${other}, axis: 'x', at: 12 }], [{ op: 'pushPull', args: [${other}, { box: [[14.9, -1, -1], [15.1, 5, 5]] }, { distance: 1 }] }]);
       return live;`,
    );
    expect(r.value).toEqual([-5, 5]);
    // The push of the far face came before the withSymmetry in its group, and ran as given: the far side alone moved.
    expect(spanOf(s, id, 0)).toEqual([-6, 5]);
    expect(spanOf(s, other, 0)).toEqual([8, 16]);
    expect(r.text).toMatch(/but this call has its own edit_with_symmetry/);
    expect(r.text).toMatch(/so this ran with it/);
    expectTrialIsCommit(s);
  });

  it('a withSymmetry of the caller on a linked copy with no live symmetry is not said to have it', async () => {
    const { s, linked, copy } = await ship();
    const push = api.pushPull(linked, { box: [[33.9, -1, -1], [34.1, 5, 5]] }, { distance: 1 });
    const r = await s.edit('both sides', [api.withSymmetry([{ part: linked, axis: 'x', at: 32 }], [push])]);
    expect(r.text).not.toMatch(/has live symmetry on/);
    for (const id of [linked, copy]) expect(spanOf(s, id, 0)).toEqual([29, 35]);
  });

  it('triangles that symmetry adds count when the group is built, and a group past the budget is not made', async () => {
    const { s, id } = await symmetricBox();
    const open = s.doc!;
    const b = new Bridge(open.design as never, { ...SCRIPT_BUDGET, runTriangles: 10 }, { companion: open.companion as never });
    // A cut on the kept half alone adds 4 faces before the mirroring, and as many again on the far half.
    b.call('loopCut', [id, { near: [2, -4, -4] }, { at: 0.25 }]);
    expect(b.spent.triangles).toBe(8);
    expect(() => b.working).toThrow(/a script may build at most 10 in all/);
    expect([b.edits.length, b.working === (open.design as never)]).toEqual([0, true]);
  });
});

describe('the functions that may take a companion get the one of the design they are given', () => {
  /** The function's answer in a script with the companion left out, and outside one with it given and with none. */
  const answers = (design: api.Design, companion: api.Companion, name: string, args: unknown[]): unknown[] => {
    const f = (api as unknown as Record<string, (...a: unknown[]) => unknown>)[name]!;
    const got = (g: () => unknown): unknown => {
      try {
        return g();
      } catch (e) {
        return (e as Error).message;
      }
    };
    const at = { stationSets: 1, stationSetOf: 2, turretSetSides: 2, placedRooms: 4 }[name]!;
    const given = [design, ...args];
    expect(given).toHaveLength(at);
    return [got(() => new Bridge(design, undefined, { companion }).call(name, given)), got(() => f(...given, companion)), got(() => f(...given))];
  };
  const made = (edits: api.Edit[], companion: api.CompanionEdit[] = []): { design: api.Design; companion: api.Companion } => {
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Companions') as never);
    for (const e of edits) doc.apply(api.commandOf(e) as never);
    for (const e of companion) doc.apply(api.commandOfCompanionEdit(e) as never);
    return { design: doc.design as never, companion: doc.companion as never };
  };
  const mesh = (a: api.Vec3, b: api.Vec3): api.Edit => api.addPartOfType('Mesh', { faces: api.box(a, b) });

  it("placedRooms, by the stored front of a door that was turned round", () => {
    const rooms = [api.addRoom({ box: [[0, 0, 0], [20, 16, 9]] }, { name: 'Mess' }), api.addRoom({ box: [[21.5, 0, 0], [40, 16, 9]] }, { name: 'Galley' })];
    const [mess, galley] = made(rooms).design.parts.filter((p) => p.type === api.PART_TYPES.Room).map((p) => p.id) as [number, number];
    const door = api.addDoorBetween(mess, galley, { center: [20.75, 8, 4] });
    const opened = made([...rooms, door]).design;
    const leaf = opened.parts.find((p) => p.type === api.PART_TYPES.Door)!.id;
    const doorway = opened.parts.filter((p) => p.type === api.PART_TYPES.RoomVoid).at(-1)!.id;
    const pos = api.facesOf(opened, leaf).flatMap((f) => f.tris.flat().map((c) => c.pos));
    const mid = [0, 1, 2].map((k) => (Math.min(...pos.map((q) => q[k]!)) + Math.max(...pos.map((q) => q[k]!))) / 2) as [number, number, number];
    const turn = api.multiply(api.translation([mid[0], mid[1], 0]), api.multiply(api.rotation([0, 0, 1], 180), api.translation([-mid[0], -mid[1], 0])));
    const { design, companion } = made([...rooms, door, api.transformParts([leaf, doorway], turn)]);
    const l = library();
    const b = api.propsIn(l as never)[0]!.bounds;
    const middle = api.translation([0, 1, 2].map((k) => mid[k]! - (b.min[k]! + b.max[k]!) / 2) as never);
    const [script, given, without] = answers(design, companion, 'placedRooms', [l, 'prop-1', middle]);
    expect(script).toEqual(given);
    expect(script).not.toEqual(without);
  });

  it('stationSets, stationSetOf and turretSetSides', () => {
    const parts = [api.addPartOfType('Turret', { faces: api.box([0, 0, 0], [1, 1, 1]) }), mesh([60, 60, 0], [61, 61, 1])];
    const { design } = made(parts);
    const [turret, far] = design.parts.map((p) => p.id) as [number, number];
    // As a companion file holds it: the edit itself takes stations and consoles only.
    const companion = { ...api.EMPTY_COMPANION, stationSets: { [String(turret)]: { add: [far], remove: [] } } } as api.Companion;
    for (const [name, args] of [['stationSets', []], ['stationSetOf', [far]], ['turretSetSides', [turret]]] as const) {
      const [script, given, bare] = answers(design, companion, name, [...args]);
      expect(script, name).toEqual(given);
      expect(script, name).not.toEqual(bare);
    }
  });
});
