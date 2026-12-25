// SPDX-License-Identifier: MIT
// The Annotate tool without the DOM (plan 1b-2b Task 18): a drag draws one stroke, simplified with Ramer-Douglas-Peucker
// at 1 px, on the picture under the pointer or on the plane facing the camera, as one setSketch; Ctrl+drag erases the
// strokes it crosses, as one step; Claude's set_sketch with the same strokes gives the same companion. Prior art:
// Blender's Annotate tool (placement "View") and Grease Pencil layers; Ramer 1972, Douglas and Peucker 1973.
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { mkdtempSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import * as api from '@drydock-soh/core/api';
import { rootedFiles, Session, tools } from '@drydock-soh/tools';
import { AnnotateTool, crossedStrokes, eraseEdit, simplify, type AnnotateTarget, type Px } from '../src/renderer/model/annotate';
import { sketchRowWords } from '../src/renderer/model/sketches-panel';
import { TEXT } from '../src/shared/text';

const design = api.applyEdits(api.newDesign('spacecraft', 'Annotate'), [api.addPartOfType('Hull', { faces: api.box([-10, -20, -5], [10, 20, 5]) })]).design;
const plane: api.ReferencePlane = {
  id: 'ref-1', file: 'references/side.png', view: 'left', origin: [0, 0, 0], ...api.referenceFrame('left'),
  widthFt: 60, heightFt: 30, opacity: 0.5, locked: false, shown: true,
};
const docOf = (sketches: readonly api.Sketch[] = []): api.DesignDocument =>
  new api.DesignDocument(design as never, { companion: { ...api.EMPTY_COMPANION, references: [plane], sketches } as api.Companion } as never);

/** The picture seen square on at 10 px a foot, its center at the screen's (300, 200), up the screen being up. */
const onPicture: AnnotateTarget = { on: { reference: 'ref-1' }, at: (px) => [(px[0] - 300) / 10, (200 - px[1]) / 10] };
/** Where a picture point falls on that screen. */
const shown = (p: readonly number[]): Px => [300 + p[0]! * 10, 200 - p[1]! * 10];

/** A drag through `pts` with the tool, ended; the edit it gives. */
function drag(tool: AnnotateTool, target: AnnotateTarget, pts: Px[], c: api.Companion): api.CompanionEdit | null {
  tool.begin(pts[0]!, target);
  for (const p of pts.slice(1)) tool.move(p);
  return tool.end(c).edit;
}

describe('the Sketches group', () => {
  it('a sketch left shown on a hidden picture says it is hidden with its picture; shown or hidden itself, it says nothing more', () => {
    const sketch: api.Sketch = { id: 'sketch-1', on: { reference: 'ref-1' }, strokes: [[[0, 0], [1, 1]]], hidden: false, locked: false };
    expect(sketchRowWords(sketch, [plane])).toEqual({ text: TEXT.sketch.row('sketch-1', TEXT.sketch.onPicture('side.png'), 1), eyeTip: TEXT.sketch.showTip });
    expect(sketchRowWords(sketch, [{ ...plane, shown: false }])).toEqual({ text: `${TEXT.sketch.row('sketch-1', TEXT.sketch.onPicture('side.png'), 1)}, ${TEXT.sketch.withPicture}`, eyeTip: TEXT.sketch.withPictureTip });
    expect(sketchRowWords({ ...sketch, hidden: true }, [{ ...plane, shown: false }]).text).toBe(TEXT.sketch.row('sketch-1', TEXT.sketch.onPicture('side.png'), 1));
    expect(sketchRowWords({ ...sketch, on: { reference: 'ref-4' } }, [plane]).text).toBe(TEXT.sketch.row('sketch-1', TEXT.sketch.pictureGone('ref-4'), 1));
    expect(sketchRowWords({ ...sketch, on: 'world', strokes: [[[0, 0, 0], [1, 0, 0]]] }, [{ ...plane, shown: false }]).text).toBe(TEXT.sketch.row('sketch-1', TEXT.sketch.inView, 1));
  });
});

describe('Ramer-Douglas-Peucker at 1 px', () => {
  it('keeps the ends, drops points within 1 px of the line, keeps a corner', () => {
    expect(simplify([[0, 0], [5, 0.4], [10, -0.6], [20, 0]])).toEqual([0, 3]);
    expect(simplify([[0, 0], [10, 0], [10, 10]])).toEqual([0, 1, 2]);
    expect(simplify([[0, 0], [1, 1]])).toEqual([0, 1]);
    // A closed loop's ends meet; its far points stay.
    expect(simplify([[0, 0], [10, 0], [10, 10], [0, 10], [0, 0]])).toEqual([0, 1, 2, 3, 4]);
  });
});

describe('erasing', () => {
  it('takes only the strokes the path crosses, or comes within a few pixels of', () => {
    const strokes: Px[][] = [[[0, 0], [100, 0]], [[0, 50], [100, 50]], [[0, 100], [100, 100]]];
    expect(crossedStrokes([[50, 40], [50, 60]], strokes)).toEqual([false, true, false]);
    expect(crossedStrokes([[50, -20], [50, 120]], strokes)).toEqual([true, true, true]);
    expect(crossedStrokes([[150, 0], [150, 100]], strokes)).toEqual([false, false, false]);
    expect(crossedStrokes([[50, 98]], strokes)).toEqual([false, false, true]);
    // A stroke behind the camera (no point on screen) is never crossed.
    expect(crossedStrokes([[50, -20], [50, 120]], [[null, null]])).toEqual([false]);
  });

  it('one erase drag is one edit over every sketch it crossed; hidden and locked sketches keep theirs', () => {
    const a: api.Sketch = { id: 'sketch-1', on: { reference: 'ref-1' }, strokes: [[[-5, 0], [5, 0]], [[-5, 5], [5, 5]]], hidden: false, locked: false };
    const b: api.Sketch = { id: 'sketch-2', on: 'world', strokes: [[[0, 0, -1], [0, 0, 1]]], hidden: false, locked: false };
    const locked: api.Sketch = { ...a, id: 'sketch-3' };
    const hidden: api.Sketch = { ...a, id: 'sketch-4', hidden: true };
    const doc = docOf([a, b, { ...locked, locked: true }, hidden]);
    // The world stroke on the picture's plane is at right 0 (y = 0), from up -1 to 1; the left view's right is -y.
    const project = (p: api.Vec3): Px => shown([-p[1], p[2]]);
    const out = eraseEdit(doc.companion, [shown([-2, -3]), shown([2, 3])], project);
    expect(out.erased).toBe(2);
    expect(out.lockedKept).toBe(true);
    doc.apply(api.commandOfCompanionEdit(out.edit!));
    expect(doc.companion.sketches.map((s) => s.strokes.length)).toEqual([1, 0, 2, 2]);
    expect(doc.companion.sketches[0]!.strokes).toEqual([[[-5, 5], [5, 5]]]);
    // Crossing nothing makes no edit.
    expect(eraseEdit(doc.companion, [shown([20, 20]), shown([21, 21])], project).edit).toBeNull();
  });

  it('a sketch on a hidden picture is hidden with it, so an erase leaves its strokes', () => {
    const a: api.Sketch = { id: 'sketch-1', on: { reference: 'ref-1' }, strokes: [[[-5, 0], [5, 0]]], hidden: false, locked: false };
    const c = { ...api.EMPTY_COMPANION, references: [{ ...plane, shown: false }], sketches: [a] } as api.Companion;
    const project = (p: api.Vec3): Px => shown([-p[1], p[2]]);
    const path = [shown([0, -3]), shown([0, 3])];
    expect(eraseEdit(c, path, project)).toEqual({ edit: null, erased: 0, lockedKept: false });
    // Shown, the same drag erases it.
    expect(eraseEdit({ ...c, references: [plane] }, path, project).erased).toBe(1);
  });
});

describe('a drag draws one stroke', () => {
  let base: string;
  beforeEach(() => {
    base = mkdtempSync(join(tmpdir(), 'drydock-annotate-'));
  });
  afterEach(() => rmSync(base, { recursive: true, force: true }));

  it("on a picture: one setSketch, simplified, and Claude's set_sketch with the same strokes gives the same companion", async () => {
    const tool = new AnnotateTool();
    const doc = docOf();
    const path: Px[] = [shown([0, 0]), shown([1, 0.02]), shown([2, -0.03]), shown([3, 0]), shown([3, 2]), shown([3, 4])];
    const edit = drag(tool, onPicture, path, doc.companion)!;
    expect(edit.op).toBe('setSketch');
    doc.apply(api.commandOfCompanionEdit(edit));
    const strokes = doc.companion.sketches[0]!.strokes;
    expect(strokes).toEqual([[[0, 0], [3, 0], [3, 4]]]);

    const claudeDoc = docOf();
    const s = new Session(rootedFiles(base));
    s.attach(claudeDoc as never, null, { companionUnreadable: false });
    s.setBaseline(claudeDoc.design, api.allChecks(claudeDoc.design).problems);
    await tools.find((t) => t.name === 'set_sketch')!.handler(s, { on: 'ref-1', strokes });
    expect(claudeDoc.companion).toEqual(doc.companion);
  });

  it('a second stroke on the same picture joins its sketch; one in the view starts a sketch of its own', () => {
    const tool = new AnnotateTool();
    const doc = docOf();
    doc.apply(api.commandOfCompanionEdit(drag(tool, onPicture, [shown([0, 0]), shown([2, 2])], doc.companion)!));
    doc.apply(api.commandOfCompanionEdit(drag(tool, onPicture, [shown([0, 2]), shown([2, 0])], doc.companion)!));
    const world: AnnotateTarget = { on: 'world', at: (px) => [px[0] / 10, 0, -px[1] / 10] };
    doc.apply(api.commandOfCompanionEdit(drag(tool, world, [[0, 0], [40, 0]], doc.companion)!));
    expect(doc.companion.sketches.map((s) => [s.id, s.strokes.length])).toEqual([['sketch-1', 2], ['sketch-2', 1]]);
    expect(doc.companion.sketches[1]!.strokes).toEqual([[[0, 0, 0], [4, 0, 0]]]);
  });

  it('a press and release in place draws nothing, and a locked sketch refuses the stroke', () => {
    const tool = new AnnotateTool();
    const doc = docOf([{ id: 'sketch-1', on: { reference: 'ref-1' }, strokes: [], hidden: false, locked: true }]);
    expect(drag(tool, onPicture, [shown([0, 0]), [shown([0, 0])[0] + 2, shown([0, 0])[1]]], doc.companion)).toBeNull();
    const edit = drag(tool, onPicture, [shown([0, 0]), shown([2, 2])], doc.companion)!;
    expect(() => doc.apply(api.commandOfCompanionEdit(edit))).toThrow(/locked/);
    expect(doc.companion.sketches[0]!.strokes).toEqual([]);
  });

  it('the stroke drawn so far is there to preview, and a cancel leaves no edit', () => {
    const tool = new AnnotateTool();
    tool.begin(shown([0, 0]), onPicture);
    tool.move(shown([1, 1]));
    expect(tool.live).toEqual({ on: { reference: 'ref-1' }, points: [[0, 0], [1, 1]] });
    tool.cancel();
    expect(tool.live).toBeNull();
    expect(tool.end(docOf().companion).edit).toBeNull();
  });
});
