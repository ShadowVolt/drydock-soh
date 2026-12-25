// @vitest-environment node
// Whole faces in edit mode, and what a drag shows of a fold.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { EditSelection, topologyOf } from '../src/renderer/model/edit-selection';
import { foldedNow } from '../src/renderer/view/fold-preview';

describe('a face of several stored faces', () => {
  // Two squares side by side, joined: one face with six points on its outline.
  const faces = (api.mesh([[0, 0, 0], [1, 0, 0], [2, 0, 0], [0, 1, 0], [1, 1, 0], [2, 1, 0]], [[0, 1, 4, 3], [1, 2, 5, 4]]) as api.Face[]).map((f) => ({ ...f, group: 0 }));

  it('is picked whole, by a click and by its outline', () => {
    const s = new EditSelection(1, topologyOf(faces), 'faces');
    s.click(1, false);
    expect([...s.picked].sort()).toEqual([0, 1]);
    expect(s.pickedCount).toBe(1);
    s.setMode('edges');
    expect(s.picked).toHaveLength(6); // not the line between the two
  });
});

describe('a fold in a drag', () => {
  const t = topologyOf(api.mesh([[0, 0, 0], [2, 0, 0], [3, 1, 0], [2, 2, 0], [0, 2, 0]], [[0, 1, 2, 3, 4]]) as api.Face[]);
  const flat = Float32Array.from(t.points.flat());
  const folds = { faces: Uint32Array.of(0), creases: Uint32Array.of(1, 3), starts: Uint32Array.of(0, 3), triangles: Uint32Array.of(0, 1, 3, 1, 2, 3, 0, 3, 4) };

  it('shows once a point has left the plane, and not before', () => {
    expect(foldedNow(folds, t, flat).creases).toEqual([]);
    const lifted = flat.slice();
    lifted[3 * 2 + 2] = 0.5;
    expect(foldedNow(folds, t, lifted).creases).toEqual([[1, 3]]);
  });
});
