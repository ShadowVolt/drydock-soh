// SPDX-License-Identifier: MIT
// Claude's sketches (plan 1b-2b Task 18): list_sketches, set_sketch and remove_sketch, each a companion edit as the
// hand's Annotate tool makes, and render_view's sketches. Prior art: Blender's Annotate tool and Grease Pencil layers.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { readPng } from './helpers/png';
import { companionTool } from '../src/tools/companion-tool';

const design = api.applyEdits(api.newDesign('spacecraft', 'Sketch'), [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design;
const plane: api.ReferencePlane = {
  id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 0, 0], ...api.referenceFrame('left'),
  widthFt: 60, heightFt: 30, opacity: 0.5, locked: false, shown: true,
};

let base: string;
let doc: api.DesignDocument;
let s: Session;
beforeEach(() => {
  base = mkdtempSync(join(tmpdir(), 'drydock-sketch-'));
  doc = new api.DesignDocument(design as never, { companion: { ...api.EMPTY_COMPANION, references: [plane] } as api.Companion } as never);
  s = new Session(rootedFiles(base));
  s.attach(doc as never, null, { companionUnreadable: false });
  s.setBaseline(doc.design, api.allChecks(doc.design).problems);
});
afterEach(() => rmSync(base, { recursive: true, force: true }));

const run = async (name: string, args: unknown): Promise<string> => {
  const t = tools.find((x) => x.name === name);
  if (!t) throw new Error(`no tool ${name}`);
  return (await t.handler(s, args)).text;
};
const STROKES = [[[0, 0], [5, 2], [9, -1]], [[-3, -3], [-1, 4]]];

describe('the sketch tools', () => {
  it('list_sketches answers one line a sketch, and says when there are none', async () => {
    expect(await run('list_sketches', {})).toBe('There are no sketches.');
    await run('set_sketch', { on: 'ref-1', strokes: STROKES });
    await run('set_sketch', { on: 'world', strokes: [[[0, 0, 10], [4, 0, 10]]], hidden: true, locked: true });
    const lines = (await run('list_sketches', {})).split('\n');
    expect(lines).toEqual([
      'sketch-1: on reference picture ref-1, 2 strokes, shown, not locked',
      'sketch-2: in the view (world feet), 1 stroke, hidden, locked',
    ]);
  });

  it('set_sketch answers in one line, and gives the companion the hand gives with setSketch', async () => {
    const said = await run('set_sketch', { on: 'ref-1', strokes: STROKES });
    expect(said.split('\n')).toHaveLength(1);
    expect(said).toMatch(/sketch-1/);
    const hand = new api.DesignDocument(design as never, { companion: { ...api.EMPTY_COMPANION, references: [plane] } as api.Companion } as never);
    hand.apply(api.commandOfCompanionEdit(api.setSketch({ id: 'sketch-1', on: { reference: 'ref-1' }, strokes: STROKES as never, hidden: false, locked: false })));
    expect(doc.companion).toEqual(hand.companion);
  });

  it("set_sketch's one line ends with the sketch's id in brackets, since the undo label names none", async () => {
    expect(await run('set_sketch', { on: 'ref-1', strokes: STROKES })).toBe('Draw sketch: the sketches changed (sketch-1).');
    expect(await run('set_sketch', { on: 'world', strokes: [[[0, 0, 10], [4, 0, 10]]] })).toBe('Draw sketch: the sketches changed (sketch-2).');
    expect(await run('set_sketch', { id: 'sketch-1', hidden: true })).toBe('Hide sketch: the sketches changed (sketch-1).');
    expect(await run('set_sketch', { id: 'sketch-1', hidden: true })).toBe('Change sketch: nothing changed, so no undo step was added (sketch-1).');
  });

  it("companionTool's about names what the edit was made on after the first line, and only there", async () => {
    const edit = (): api.CompanionEdit => api.setSketch({ id: 'sketch-7', on: 'world', strokes: [[[0, 0, 0], [1, 0, 0]]], hidden: false, locked: false });
    const plain = companionTool('t_plain', 'A test tool.', {}, edit);
    const about = companionTool('t_about', 'A test tool.', {}, edit, { about: (e) => `${(e.args[0] as api.Sketch).id} here` });
    const oneLine = companionTool('t_one', 'A test tool.', {}, edit, { oneLine: true, about: () => 'x' });
    const first = (await plain.handler(s, {})).text.split('\n');
    const twin = new api.DesignDocument(design as never, { companion: { ...api.EMPTY_COMPANION, references: [plane] } as api.Companion } as never);
    const s2 = new Session(rootedFiles(base));
    s2.attach(twin as never, null, { companionUnreadable: false });
    s2.setBaseline(twin.design, api.allChecks(twin.design).problems);
    const named = (await about.handler(s2, {})).text.split('\n');
    expect(first[0]).toMatch(/\.$/);
    expect(named[0]).toBe(`${first[0]!.replace(/\.$/, '')} (sketch-7 here).`);
    expect(named.slice(1)).toEqual(first.slice(1));
    const twin3 = new api.DesignDocument(design as never, { companion: { ...api.EMPTY_COMPANION, references: [plane] } as api.Companion } as never);
    const s3 = new Session(rootedFiles(base));
    s3.attach(twin3 as never, null, { companionUnreadable: false });
    s3.setBaseline(twin3.design, api.allChecks(twin3.design).problems);
    expect((await oneLine.handler(s3, {})).text).toBe(`${first[0]!.replace(/\.$/, '')} (x).`);
  });

  it('set_sketch with locked true, then a change of strokes, is refused; hiding it is not', async () => {
    await run('set_sketch', { on: 'ref-1', strokes: STROKES, locked: true });
    await expect(run('set_sketch', { id: 'sketch-1', strokes: [STROKES[0]] })).rejects.toThrow(/set_sketch: .*sketch-1 is locked/);
    expect(doc.companion.sketches[0]!.strokes).toHaveLength(2);
    await run('set_sketch', { id: 'sketch-1', hidden: true });
    expect(doc.companion.sketches[0]).toMatchObject({ hidden: true, locked: true });
    // Erasing a stroke (setting the strokes without it) works once unlocked.
    await run('set_sketch', { id: 'sketch-1', strokes: [STROKES[0]], locked: false });
    expect(doc.companion.sketches[0]!.strokes).toEqual([STROKES[0]]);
  });

  it('remove_sketch, then list_sketches is empty; one undo brings it back', async () => {
    await run('set_sketch', { on: 'ref-1', strokes: STROKES });
    expect((await run('remove_sketch', { id: 'sketch-1' })).split('\n')).toHaveLength(1);
    expect(await run('list_sketches', {})).toBe('There are no sketches.');
    await expect(run('remove_sketch', { id: 'sketch-1' })).rejects.toThrow(/remove_sketch: .*no sketch/);
    doc.undo();
    expect(doc.companion.sketches.map((x) => x.id)).toEqual(['sketch-1']);
  });

  it('set_sketch refuses a new sketch without on or strokes, and a picture point with three numbers', async () => {
    await expect(run('set_sketch', { strokes: STROKES })).rejects.toThrow(/set_sketch: .*on/);
    await expect(run('set_sketch', { on: 'world' })).rejects.toThrow(/set_sketch: .*strokes/);
    await expect(run('set_sketch', { on: 'ref-1', strokes: [[[0, 0, 0], [1, 1, 1]]] })).rejects.toThrow(/set_sketch: /);
  });

  it("set_sketch refuses an on that is neither a picture's id nor 'world', in words Claude can act on", async () => {
    for (const on of ['foo', 'ref-0', 'World']) {
      await expect(run('set_sketch', { on, strokes: STROKES })).rejects.toThrow("set_sketch: on must be a reference picture's id, like ref-1, or 'world'");
    }
    await run('set_sketch', { on: 'ref-1', strokes: STROKES });
    await expect(run('set_sketch', { id: 'sketch-1', on: 'nope' })).rejects.toThrow("on must be a reference picture's id, like ref-1, or 'world'");
  });

  it('a sketch on a hidden picture is hidden with it in render_view, and list_sketches says so', async () => {
    const t = tools.find((x) => x.name === 'render_view')!;
    const lines = [[[-30, -30], [30, 30]], [[-30, 30], [30, -30]]];
    await run('set_sketch', { on: 'ref-1', strokes: lines });
    doc.apply(api.commandOfCompanionEdit(api.setReference({ ...plane, shown: false })));
    const plain = await t.handler(s, { view: 'left', size: 128 });
    const drawn = await t.handler(s, { view: 'left', size: 128, sketches: true });
    expect(Buffer.from(drawn.images![0]!.png).equals(Buffer.from(plain.images![0]!.png))).toBe(true);
    expect(await run('list_sketches', {})).toBe('sketch-1: on reference picture ref-1, which is hidden, so the sketch is too; 2 strokes, shown, not locked');
    // Shown again, the picture's sketch draws.
    doc.apply(api.commandOfCompanionEdit(api.setReference(plane)));
    const again = await t.handler(s, { view: 'left', size: 128, sketches: true });
    expect(Buffer.from(again.images![0]!.png).equals(Buffer.from(plain.images![0]!.png))).toBe(false);
  });

  it('render_view with sketches draws their lines over what a render without them shows', async () => {
    await run('set_sketch', { on: 'world', strokes: [[[-30, -30, 0], [30, 30, 0]], [[-30, 30, 0], [30, -30, 0]]] });
    const t = tools.find((x) => x.name === 'render_view')!;
    const plain = await t.handler(s, { view: 'top', size: 128 });
    const drawn = await t.handler(s, { view: 'top', size: 128, sketches: true });
    const a = readPng(plain.images![0]!.png);
    const b = readPng(drawn.images![0]!.png);
    let differ = 0;
    for (let y = 0; y < 128; y++) for (let x = 0; x < 128; x++) if (a.at(x, y).some((c, i) => Math.abs(c - b.at(x, y)[i]!) > 24)) differ++;
    expect(differ).toBeGreaterThan(100);
    expect(drawn.text).toMatch(/sketches \(2 strokes\)/);
  });
});
