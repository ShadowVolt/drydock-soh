// SPDX-License-Identifier: MIT
// The hand-edit note: what Claude reads at the start of a call about the edits the user made by hand since its last one.
import { beforeEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { HandEdits } from '../src/hand-edits';

/** The app's sample design: Hull #1, a 20 x 40 x 10 ft box, and Mesh #2 "Fin", a 2 x 4 x 4 ft box beside it. */
function sampleBytes(): Uint8Array {
  const { design } = api.applyEdits(api.newDesign('spacecraft', 'Sample'), [
    api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) }),
    api.addPartOfType('Mesh', { faces: api.box([12, -2, -2], [14, 2, 2]) }, undefined, { group: 'Fin' }),
  ]);
  return api.saveDesign(design);
}
const sample = sampleBytes();

type Doc = ReturnType<typeof api.DesignDocument.load>;
type Cmd = Parameters<Doc['apply']>[0];
const moveCmd = (ids: number[]): Cmd => api.commandOfEdits([api.transformParts(ids, api.translation([1, 0, 0]))], 'Move');
/** Applies `cmd` to `doc` and records it in `h` as one hand edit, with the design before and after it. */
function rec(h: HandEdits, doc: Doc, ops: readonly string[], cmd: Cmd): void {
  const before = doc.design;
  const change = doc.apply(cmd);
  h.edit(ops, change, before, doc.design);
}
/** An undo by hand of `doc`'s last step, made by `by`, recorded in `h` as the worker records it. */
function undo(h: HandEdits, doc: Doc, by: 'user' | 'claude' | null): void {
  const before = doc.design;
  const change = doc.undo()!;
  h.undo(doc.redoLabel!, by, change, before, doc.design);
}
/** A redo by hand, recorded as undo() records an undo. */
function redo(h: HandEdits, doc: Doc, by: 'user' | 'claude' | null): void {
  const before = doc.design;
  const change = doc.redo()!;
  h.redo(doc.undoLabel!, by, change, before, doc.design);
}
const TAIL = " These are the user's own changes; build on them.";

let h: HandEdits;
beforeEach(() => {
  h = new HandEdits();
});

describe('the hand-edit note', () => {
  it('says which parts were moved, added and deleted since Claude last looked', () => {
    const doc = api.DesignDocument.load(sample);
    const seen = doc.design;
    rec(h, doc, ['transformParts'], moveCmd([1]));
    rec(h, doc, ['addPartOfType'], api.commandOfEdits([api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) })], 'Add'));
    rec(h, doc, ['deletePart'], api.commandOfEdits([api.deletePart(2)], 'Delete'));
    const now = doc.design;
    expect(api.getPart(now, 3)).not.toBeNull();
    expect(h.note(seen, now)).toBe(
      'Since your last call the user changed the design by hand: moved part 1; added part 3; deleted part 2. These are the user\'s own changes; build on them.');
  });

  it('a move that was undone names no part, but the undo is said', () => {
    const doc = api.DesignDocument.load(sample); const seen = doc.design;
    rec(h, doc, ['transformParts'], moveCmd([1])); undo(h, doc, 'user');
    expect(h.note(seen, doc.design)).toBe(`Since your last call the user undid their own step "Move", which left the parts as they were.${TAIL}`);
  });

  it('a part whose geometry an undo of Claude\'s step put back reads "reshaped", with the undo named', () => {
    const doc = api.DesignDocument.load(sample); doc.apply(moveCmd([1])); const seen = doc.design;   // Claude's step
    undo(h, doc, 'claude');                                                                          // the user's Ctrl+Z
    expect(h.note(seen, doc.design)).toBe(
      'Since your last call the user changed the design by hand: reshaped part 1. They undid your step "Move". These are the user\'s own changes; build on them.');
  });

  it('a reshape and a settings change read apart, and paint is a change', () => {
    // The sample plus a door (part 3), whose settings settingSpecs lists.
    const lit = api.applyEdits(api.loadDesign(sample), [api.addPartOfType('Door', { faces: api.box([30, 0, 0], [31, 4, 8]) })]).design;
    const settingName = 'door_locked';
    expect(api.settingSpecs(api.getPart(lit, 3)!).map((x) => x.name)).toContain(settingName);
    const value = true;
    const doc = api.DesignDocument.load(api.saveDesign(lit)); const seen = doc.design;
    const reshape = api.commandOfEdits([api.replaceGeometry(2, api.box([0, 0, 0], [3, 1, 1]))], 'Reshape');
    const setting = api.commandOfEdits([api.setPartSettings(3, { [settingName]: value })], 'Set');
    const paint = api.commandOfEdits([api.setFaceAttributes(1, 'all', { opacity: 0.5 })], 'Paint');
    rec(h, doc, ['replaceGeometry'], reshape); rec(h, doc, ['setPartSettings'], setting); rec(h, doc, ['setFaceAttributes'], paint);
    expect(h.note(seen, doc.design)).toBe(
      'Since your last call the user changed the design by hand: reshaped part 2; changed parts 1, 3. These are the user\'s own changes; build on them.');
  });

  it('more than twelve ids are cut short', () => {
    const adds = Array.from({ length: 15 }, (_, i) => api.addPartOfType('Mesh', { faces: api.box([i * 3, 0, 0], [i * 3 + 1, 1, 1]) }));
    const seen15 = api.applyEdits(api.newDesign('spacecraft', 'Fifteen'), adds).design;
    const ids = seen15.parts.map((p) => p.id);
    expect(ids).toEqual(Array.from({ length: 15 }, (_, i) => i + 1));
    const moved = api.applyEdits(seen15, [api.transformParts(ids, api.translation([1, 0, 0]))]);
    const moved15 = moved.design;
    h.edit(['transformParts'], moved.change, seen15, moved15);
    expect(h.note(seen15, moved15)).toBe(`Since your last call the user changed the design by hand: moved parts 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 and 3 more.${TAIL}`);
    // A second hand edit adds part 16, so another kind follows the cut-short list.
    const added = api.applyEdits(moved15, [api.addPartOfType('Mesh', { faces: api.box([60, 0, 0], [61, 1, 1]) })]);
    h.edit(['addPartOfType'], added.change, moved15, added.design);
    expect(h.note(seen15, added.design)).toContain('moved parts 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 and 3 more;');
    expect(h.note(seen15, added.design)).toContain('moved parts 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12 and 3 more; added part 16.');
  });

  it('only the design\'s properties changed', () => {
    const doc = api.DesignDocument.load(sample); const seen = doc.design;
    rec(h, doc, ['setDesignProperties'], api.commandOfEdits([api.setDesignProperties({ name: 'Renamed' })], 'Rename'));
    undo(h, doc, 'user'); redo(h, doc, 'user');
    expect(h.note(seen, doc.design)).toBe(`Since your last call the user changed the design by hand: the design's properties changed. They undid their own step "Rename", then redid their own step "Rename".${TAIL}`);
  });

  it("after a save, a properties change the user undid again isn't said as a change; one that stands is", () => {
    const rename = api.commandOfEdits([api.setDesignProperties({ name: 'Renamed' })], 'Rename');
    // Rename, undo it, a hull edit, and a save (headsFromEntries) before Claude's next call: the properties end as they were.
    let doc = api.DesignDocument.load(sample); let seen = doc.design;
    rec(h, doc, ['setDesignProperties'], rename); undo(h, doc, 'user'); rec(h, doc, ['transformParts'], moveCmd([1]));
    const gone = h.note(seen, doc.design, { headsFromEntries: true })!;
    expect(gone).toBe(`Since your last call the user changed the design by hand: moved part 1. They undid their own step "Rename".${TAIL}`);
    // The same with the rename left standing: the properties changed.
    h.clear(); doc = api.DesignDocument.load(sample); seen = doc.design;
    rec(h, doc, ['setDesignProperties'], rename); rec(h, doc, ['transformParts'], moveCmd([1]));
    expect(h.note(seen, doc.design, { headsFromEntries: true })).toBe(`Since your last call the user changed the design by hand: moved part 1; the design's properties changed.${TAIL}`);
    // A save between two hand edits (the design's header settled in place) breaks the run; the settle alone says nothing.
    h.clear(); doc = api.DesignDocument.load(sample); seen = doc.design;
    rec(h, doc, ['transformParts'], moveCmd([1]));
    const settled = api.applyEdit(doc.design, api.setDesignProperties({ name: 'Saved' })).design; // stands in for the save's settle
    h.edit(['transformParts'], { kind: 'parts', added: [], removed: [], changed: [2] }, settled, api.applyEdit(settled, api.transformParts([2], api.translation([1, 0, 0]))).design);
    expect(h.note(seen, api.applyEdit(settled, api.transformParts([2], api.translation([1, 0, 0]))).design, { headsFromEntries: true })).not.toContain('properties');
  });

  it('rename, save, undo the rename, then a move: the properties are not said changed, and no rename undo is blamed', () => {
    const doc = api.DesignDocument.load(sample); const seen = doc.design;
    rec(h, doc, ['setDesignProperties'], api.commandOfEdits([api.setDesignProperties({ name: 'Renamed' })], 'Rename'));
    const unsettled = doc.design;
    doc.settle(api.settleHullVolume());                                                              // the save's settle, in place
    expect(doc.design, 'the settle changed the design (else the case proves nothing)').not.toBe(unsettled);
    undo(h, doc, 'user'); rec(h, doc, ['transformParts'], moveCmd([1]));
    expect(doc.design.name).toBe(seen.name);
    expect(h.note(seen, doc.design, { headsFromEntries: true })).toBe(`Since your last call the user changed the design by hand: moved part 1. They undid their own step "Rename".${TAIL}`);
  });

  // A save's settle rewrites the hull volume inside the same stored bytes that hold the streamlining, the structure, the
  // modules and the volumes, so each kind is tried: set it, save, undo it, move a part (none is a change that stands).
  const kinds: [string, api.DesignPropertiesPatch][] = [
    ['streamlining', { streamlining: 'Unstreamlined' }],
    ['structure', { structure: 'Station' }],
    ['modules', { props: { modules: { cnc: 0, hull: 1, lifeSupport: 0, maneuverDrive: 0, powerPlant: 0, capacitor: null } } }],
    ['volumes', { props: { fuel: 4000 } }],
  ];
  for (const [kind, patch] of kinds) {
    it(`${kind}: set, save, undo it, then a move: no properties change is said`, () => {
      const doc = api.DesignDocument.load(sample); const seen = doc.design;
      rec(h, doc, ['setDesignProperties'], api.commandOfEdits([api.setDesignProperties(patch)], 'Set'));
      expect(doc.design, 'the patch changed the stored properties').not.toBe(seen);
      const unsettled = doc.design;
      doc.settle(api.settleHullVolume());
      expect(doc.design, 'the settle changed the design (else the case proves nothing)').not.toBe(unsettled);
      undo(h, doc, 'user'); rec(h, doc, ['transformParts'], moveCmd([1]));
      expect(h.note(seen, doc.design, { headsFromEntries: true })).toBe(`Since your last call the user changed the design by hand: moved part 1. They undid their own step "Set".${TAIL}`);
    });
  }

  it('move, save, then a hand change to the stored properties: the properties are said changed', () => {
    const doc = api.DesignDocument.load(sample); const seen = doc.design;
    rec(h, doc, ['transformParts'], moveCmd([1]));
    doc.settle(api.settleHullVolume());
    rec(h, doc, ['setDesignProperties'], api.commandOfEdits([api.setDesignProperties({ streamlining: 'Unstreamlined' })], 'Streamline'));
    expect(h.note(seen, doc.design, { headsFromEntries: true })).toBe(`Since your last call the user changed the design by hand: moved part 1; the design's properties changed.${TAIL}`);
  });

  it('a property a break across the entries wrote, which a hand edit then changed, is said changed', () => {
    // A hand move, something else writing the stored properties between two entries (a break, as one of Claude's steps
    // landing between them), then the user's own streamlining: the whole span can't tell the two, the entry does.
    const d0 = api.loadDesign(sample); const seen = d0;
    const d1 = api.applyEdit(d0, api.transformParts([1], api.translation([1, 0, 0]))).design;
    h.edit(['transformParts'], { kind: 'parts', added: [], removed: [], changed: [1] }, d0, d1);
    const d1b = api.applyEdit(d1, api.setDesignProperties({ structure: 'Station' })).design;       // the break's own write
    const d2 = api.applyEdit(d1b, api.setDesignProperties({ streamlining: 'Unstreamlined' })).design;
    h.edit(['setDesignProperties'], { kind: 'design', added: [], removed: [], changed: [] }, d1b, d2);
    expect(h.note(seen, d2, { headsFromEntries: true })).toBe(`Since your last call the user changed the design by hand: moved part 1; the design's properties changed.${TAIL}`);
  });

  it("the carried path judges a rename and its undo as a net no change, as the recorded path does", () => {
    const doc = api.DesignDocument.load(sample);
    rec(h, doc, ['setDesignProperties'], api.commandOfEdits([api.setDesignProperties({ name: 'Renamed' })], 'Rename'));
    undo(h, doc, 'user'); rec(h, doc, ['transformParts'], moveCmd([1]));
    h.carry(); doc.apply(api.commandOfEdits([api.setDesignProperties({ description: 'Claude wrote this' })], 'Describe')); const seen = doc.design;   // Claude's step
    expect(h.note(seen, doc.design)).toBe(`Since your last call the user changed the design by hand: moved part 1. They undid their own step "Rename".${TAIL}`);
    // The rename left standing, carried: the properties changed.
    h.clear();
    rec(h, doc, ['setDesignProperties'], api.commandOfEdits([api.setDesignProperties({ name: 'Kept' })], 'Rename'));
    h.carry(); doc.apply(api.commandOfEdits([api.setDesignProperties({ description: 'Again' })], 'Describe'));
    expect(h.note(doc.design, doc.design)).toBe(`Since your last call the user changed the design by hand: the design's properties changed.${TAIL}`);
  });

  it('a hand edit under one of Claude\'s steps is carried into the next note', () => {
    const doc = api.DesignDocument.load(sample); const seen0 = doc.design;
    let before = doc.design; doc.apply(moveCmd([1])); h.edit(['transformParts'], { kind: 'parts', added: [], removed: [], changed: [1] }, before, doc.design);   // the user, during Claude's file read
    h.carry(); doc.apply(api.commandOfEdits([api.setDesignProperties({ name: 'Claude' })], 'Rename')); const seen = doc.design;   // Claude's step, built on the move
    expect(h.note(seen, doc.design)).toBe(
      'Since your last call the user changed the design by hand: moved part 1. These are the user\'s own changes; build on them.');
    before = doc.design; doc.apply(api.commandOfEdits([api.replaceGeometry(2, api.box([0, 0, 0], [3, 1, 1]))], 'Reshape'));
    h.edit(['replaceGeometry'], { kind: 'parts', added: [], removed: [], changed: [2] }, before, doc.design);
    expect(h.note(seen, doc.design)).toMatch(/by hand: moved part 1; reshaped part 2\./);           // carried and diffed parts merge
    h.clear(); expect(h.note(doc.design, doc.design)).toBeNull(); expect(seen0).not.toBe(seen);
  });

  it("an undo by hand under one of Claude's steps is carried into the next note, by label", () => {
    const doc = api.DesignDocument.load(sample); doc.apply(moveCmd([1]));                           // Claude's earlier step
    const seen = doc.design;
    undo(h, doc, 'claude');                                                                          // the user's Ctrl+Z, during Claude's next call's wait
    h.carry(); doc.apply(api.commandOfEdits([api.setDesignProperties({ name: 'Claude' })], 'Rename')); const now = doc.design;   // that call's step
    expect(h.note(now, now)).toBe(`Since your last call the user changed the design by hand: reshaped part 1. They undid your step "Move".${TAIL}`);
    expect(seen).not.toBe(now);
  });

  it('more than twelve undos and redos are cut short', () => {
    const doc = api.DesignDocument.load(sample); const seen = doc.design;
    rec(h, doc, ['transformParts'], moveCmd([1]));
    for (let i = 0; i < 7; i++) { undo(h, doc, 'user'); redo(h, doc, 'user'); }
    expect(h.note(seen, doc.design)).toMatch(/, and 2 more undos and redos. These are/);
  });

  it("a part added and deleted by hand, both under Claude's step, is not reported", () => {
    const doc = api.DesignDocument.load(sample);
    rec(h, doc, ['addPartOfType'], api.commandOfEdits([api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) })], 'Add'));
    rec(h, doc, ['deletePart'], api.commandOfEdits([api.deletePart(3)], 'Delete'));
    h.carry(); const seen = doc.design;
    expect(h.note(seen, doc.design)).toBeNull();
    // Added under Claude's step, so Claude saw it; deleted after: that is reported.
    const doc2 = api.DesignDocument.load(sample); const h2 = new HandEdits();
    rec(h2, doc2, ['addPartOfType'], api.commandOfEdits([api.addPartOfType('Mesh', { faces: api.box([20, 0, 0], [21, 1, 1]) })], 'Add'));
    h2.carry(); const seen2 = doc2.design;
    rec(h2, doc2, ['deletePart'], api.commandOfEdits([api.deletePart(3)], 'Delete'));
    expect(h2.note(seen2, doc2.design)).toBe(`Since your last call the user changed the design by hand: deleted part 3.${TAIL}`);
  });

  it('a carried move stays in the note when the user undoes Claude\'s step built on it, and the head-only clause follows the parts', () => {
    const doc = api.DesignDocument.load(sample);
    rec(h, doc, ['transformParts'], moveCmd([1]));
    h.carry(); doc.apply(api.commandOfEdits([api.setDesignProperties({ name: 'Claude' })], 'Rename')); const seen = doc.design;   // Claude's step
    undo(h, doc, 'claude');                                                                                                        // takes back Claude's rename
    expect(h.note(seen, doc.design)).toBe(`Since your last call the user changed the design by hand: moved part 1; the design's properties changed. They undid your step "Rename".${TAIL}`);
  });
});

describe('hand changes to the companion in the note', () => {
  const d = api.loadDesign(sample);
  const dSym = api.applyEdit(d, api.symmetrizePart(1, { axis: 'x', at: 0, keep: 'positive' })).design;

  it('a hand change to the reference planes or the symmetry switch is in the note, in the companion words', () => {
    const h = new HandEdits(); h.edit(['setReference'], { kind: 'companion', keys: ['references'] }, d, d); h.edit(['setLiveSymmetry'], { kind: 'companion', keys: ['symmetry'] }, d, d);
    expect(h.note(d, d)).toBe("Since your last call the user changed the design by hand: the reference pictures changed, the live symmetry changed. These are the user's own changes; build on them.");
  });

  it('a step that changed a part and the companion names both, and a carried companion change is not lost', () => {
    const h = new HandEdits(); h.edit(['symmetrizePart'], { kind: 'parts', added: [], removed: [], changed: [1], companion: ['symmetry'] }, d, dSym); h.carry();
    expect(h.note(d, dSym)).toBe("Since your last call the user changed the design by hand: reshaped part 1; the live symmetry changed. These are the user's own changes; build on them.");
    const g = new HandEdits(); g.edit(['setReference'], { kind: 'companion', keys: ['references'] }, d, d); g.carry();
    expect(g.note(d, d)).toBe("Since your last call the user changed the design by hand: the reference pictures changed. These are the user's own changes; build on them.");
  });

  it('an undo of a companion step by hand says which step and what it changed', () => {
    const h = new HandEdits(); h.undo('Symmetry on', 'user', { kind: 'companion', keys: ['symmetry'] }, d, d);
    expect(h.note(d, d)).toMatch(/the live symmetry changed\. They undid their own step "Symmetry on"\./);
  });

  it('each companion word is said once, in the companion\'s order', () => {
    const h = new HandEdits();
    h.edit(['setLiveSymmetry'], { kind: 'companion', keys: ['symmetry'] }, d, d);
    h.edit(['setReference'], { kind: 'companion', keys: ['references'] }, d, d);
    h.edit(['setStationSet'], { kind: 'companion', keys: ['stationSets'] }, d, d);
    h.edit(['setReference'], { kind: 'companion', keys: ['references'] }, d, d);
    expect(h.note(d, d)).toBe("Since your last call the user changed the design by hand: the station sets changed, the reference pictures changed, the live symmetry changed. These are the user's own changes; build on them.");
  });
});

describe('handEdits and the edits that refuse a linked copy themselves (E2 Task 10)', () => {
  it("handEdits leaves joinParts on a linked copy unwrapped, so core's refusal is what Claude hears", () => {
    const links = { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 2, matrix: api.translation([30, 0, 0]) }] } };
    const companion = { ...api.EMPTY_COMPANION, links } as api.Companion;
    for (const e of [api.joinParts(1, [1, 2]), api.separateParts(2, { loose: true })]) {
      const wrapped = api.handEdits([e], companion);
      expect(wrapped).toEqual([e]);
      const doc = api.DesignDocument.load(sample, { companion: companion as never });
      const before = doc.design;
      expect(() => doc.apply(api.commandOfEdits(wrapped, 'Edit'))).toThrow(/is a linked copy; Unlink it before (joining|separating)/);
      expect(doc.design).toBe(before);
    }
    // Another edit on a linked copy is still wrapped.
    expect(api.handEdits([api.deleteElements(1, { faces: [0] })], companion)[0]!.op).toBe('withLinked');
  });
});
