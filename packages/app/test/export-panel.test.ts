// SPDX-License-Identifier: MIT
// File › Export's choices without the DOM: the defaults, core's options, which parts go in (what the user sees), and
// the file name the save dialog starts at.
import * as api from '@drydock-soh/core/api';
import { describe, expect, it } from 'vitest';
import { exportDefaults, exportFileName, exportIds, exportOptions, facesLines } from '../src/renderer/model/export-panel';
import { FEET_PER_METER } from '../src/shared/grid-snap';
import { TEXT } from '../src/shared/text';

/** A design with a Hull part, a Mesh part and a room void. */
function design(): { d: api.Design; hull: number; mesh: number; room: number } {
  let d = api.newDesign('spacecraft');
  const add = (type: string, at: number): number => {
    d = api.applyEdit(d, api.addPartOfType(type, { faces: api.box([at, 0, 0], [at + 2, 2, 2]) })).design;
    return d.parts[d.parts.length - 1]!.id;
  };
  return { hull: add('Hull', 0), mesh: add('Mesh', 4), room: add('RoomVoid', 8), d };
}

describe('export choices', () => {
  it('opens on the selection when there is one, else the whole design; GLB in meters, Y up', () => {
    expect(exportDefaults(2)).toEqual({ parts: 'selected', format: 'glb', unit: 'm', upAxis: 'y' });
    expect(exportDefaults(0).parts).toBe('whole');
    expect(exportOptions(exportDefaults(0))).toEqual({ format: 'glb', unitsToFeet: FEET_PER_METER, upAxis: 'y' });
    expect(exportOptions({ parts: 'whole', format: 'obj', unit: 'in', upAxis: 'z' })).toEqual({ format: 'obj', unitsToFeet: 1 / 12, upAxis: 'z' });
  });

  it('Whole design takes the shown Hull and Mesh parts; Selected takes the shown selection; none is refused in words', () => {
    const { d, hull, mesh, room } = design();
    const whole = exportDefaults(0);
    expect(exportIds(d, whole, [], new Set())).toEqual({ ids: [hull, mesh] });
    // A hidden part, or one outside local view, is left out.
    expect(exportIds(d, whole, [], new Set([mesh]))).toEqual({ ids: [hull] });
    expect(exportIds(d, whole, [], new Set([hull, mesh]))).toEqual({ refused: TEXT.exporter.nothingShown });
    const sel = exportDefaults(1);
    expect(exportIds(d, sel, [room, hull, hull], new Set())).toEqual({ ids: [room, hull] });
    expect(exportIds(d, sel, [hull], new Set([hull]))).toEqual({ refused: TEXT.exporter.nothingSelected });
    // What it lists core writes.
    const bytes = api.exportMesh(d, (exportIds(d, whole, [], new Set()) as { ids: number[] }).ids, exportOptions(whole));
    expect(new TextDecoder().decode(bytes.subarray(0, 4))).toBe('glTF');
  });

  it("the file name is the design's with the format's ending", () => {
    expect(exportFileName('Scout', 'obj')).toBe('Scout.obj');
    expect(exportFileName('Scout.SoH', 'glb')).toBe('Scout.glb');
    expect(exportFileName('', 'glb')).toBe(`${TEXT.document.untitled}.glb`);
  });
});

describe('what an OBJ export says of its faces', () => {
  it('counts holes apart from the faces cut for another reason, and says nothing of faces that go whole', () => {
    const none = { faces: 9, cut: 0, pieces: 0, holes: 0, trianglesOnly: 0 };
    expect(facesLines(none)).toEqual([]);
    expect(facesLines({ ...none, cut: 3, pieces: 8, holes: 2 })).toEqual([TEXT.exporter.holes(2), TEXT.exporter.uneven(1)]);
  });
});
