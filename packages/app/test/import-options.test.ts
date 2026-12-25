// SPDX-License-Identifier: MIT
// File › Import's choices: the defaults by format, the core options they make (the file's origin on the 3D cursor),
// and the size line from the preview's box.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { FEET_PER_METER } from '../src/shared/grid-snap';
import { IMPORT_UNITS, importDefaults, importOptions, previewBox, sizeText } from '../src/renderer/model/import-options';
import { TEXT } from '../src/shared/text';

describe('import options', () => {
  it('defaults by format, and options carry the unit, the placeholder part type and the cursor', () => {
    expect(importDefaults('gltf')).toMatchObject({ unit: 'm', upAxis: 'y' });
    expect(importDefaults('glb')).toMatchObject({ unit: 'm', upAxis: 'y' });
    expect(importDefaults('obj')).toEqual({ unit: 'm', upAxis: 'y', target: 'hull', orient: 'keep', split: false });
    expect(importDefaults('stl').upAxis).toBe('z');
    // The part type the next shape is added as decides the target; Hull when none is given.
    expect(importDefaults('obj', 'Mesh').target).toBe('mesh');
    expect(importDefaults('obj', 'Hull').target).toBe('hull');
    expect(importOptions('obj', { ...importDefaults('obj'), unit: 'cm' }, [1, 2, 3])).toMatchObject({ unitsToFeet: FEET_PER_METER / 100, offset: [1, 2, 3], target: 'hull' });
    expect(importOptions('stl', { unit: 'in', upAxis: 'z', target: 'mesh', orient: 'outward', split: true }, [0, 0, 0])).toEqual({
      format: 'stl', unitsToFeet: 1 / 12, upAxis: 'z', target: 'mesh', orient: 'outward', splitComponents: true, offset: [0, 0, 0],
    });
    expect(IMPORT_UNITS).toEqual({ m: FEET_PER_METER, cm: FEET_PER_METER / 100, mm: FEET_PER_METER / 1000, ft: 1, in: 1 / 12 });
  });

  it("the options core takes: a cube's import lands with its origin on the cursor", () => {
    const obj = new TextEncoder().encode(['v 0 0 0', 'v 1 0 0', 'v 1 1 0', 'v 0 1 0', 'v 0 0 1', 'v 1 0 1', 'v 1 1 1', 'v 0 1 1', 'f 1 4 3 2', 'f 5 6 7 8', 'f 1 2 6 5', 'f 2 3 7 6', 'f 3 4 8 7', 'f 4 1 5 8'].join('\n'));
    const d = api.applyEdit(api.newDesign('spacecraft'), api.importMesh(obj, importOptions('obj', { ...importDefaults('obj'), upAxis: 'z' }, [10, 20, 30]))).design;
    const corners = d.parts.at(-1)!.faces.flatMap((f) => f.tris.flat().map((v) => v.pos));
    expect(Math.min(...corners.map((p) => p[0]))).toBeCloseTo(10, 9);
    expect(Math.max(...corners.map((p) => p[0]))).toBeCloseTo(10 + FEET_PER_METER, 9);
    expect(Math.min(...corners.map((p) => p[2]))).toBeCloseTo(30, 9);
  });

  it("the size line: the preview's box, width by length by height, in the window's unit or its smaller one under 1", () => {
    const box = previewBox([{ positions: new Float32Array([0, 0, 0, 2, 4, 6, 1, 1, 1]) }, { positions: new Float32Array([-1, 0, 0]) }]);
    expect(box).toEqual({ min: [-1, 0, 0], max: [2, 4, 6] });
    expect(previewBox([{ positions: new Float32Array(0) }])).toBeNull();
    const m = FEET_PER_METER;
    expect(sizeText({ min: [0, 0, 0], max: [m, 2 * m, 0.5 * m] }, 'm')).toBe(TEXT.importer.size('1', '2', '0.5', 'm'));
    // Under 1 m on every side: centimeters; under 1 ft: inches.
    expect(sizeText({ min: [0, 0, 0], max: [m / 100, m / 100, m / 100] }, 'm')).toBe(TEXT.importer.size('1', '1', '1', 'cm'));
    expect(sizeText({ min: [0, 0, 0], max: [0.5, 0.25, 0.5] }, 'ft')).toBe(TEXT.importer.size('6', '3', '6', 'in'));
    expect(sizeText({ min: [0, 0, 0], max: [3, 1.5, 0.125] }, 'ft')).toBe(TEXT.importer.size('3', '1.5', '0.13', 'ft'));
  });
});
