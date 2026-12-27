// SPDX-License-Identifier: MIT
// list_faces and whole faces by number in the UV and texture edits (faces job 12).
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { Session } from '../src/session';
import { rootedFiles } from '../src/files';
import { tools } from '../src/index';
import { KEEPS_NUMBERS, wholeEdits, wholeSelections } from '../src/tools/faces';

const D = api.applyEdits(api.newDesign('spacecraft', 'Faces'), [api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [4, 2, 1]) })]).design;
const HULL = D.parts[0]!.id;

const list = async (input: object) => {
  const s = new Session(rootedFiles('.'));
  s.attach(api.DesignDocument.load(api.saveDesign(D)), null, { companionUnreadable: false });
  return (await tools.find((t) => t.name === 'list_faces')!.handler(s, { part: HULL, ...input })).text.split('\n');
};

describe('list_faces', () => {
  it('lists the largest first, a number a face, and narrows by the way they look', async () => {
    const all = await list({});
    expect(all[0]).toContain('6 faces, largest first.');
    expect(all[1]).toMatch(/^\d+: 4 x 2 ft, [+-]z, at \(2, 1, [01]\), 4 corners$/);
    const up = await list({ facing: '+z' });
    expect(up).toHaveLength(2);
    expect(up[1]).toContain('+z, at (2, 1, 1)');
  });

  it('pages with a count and the next offset', async () => {
    expect((await list({ limit: 4 }))[0]).toContain('showing 4 from offset 0. Call again with offset 4 for the next.');
  });
});

describe('whole faces by number', () => {
  // A square of two loose triangles is one face to the user.
  const panel = api.mesh([[0, 0, 0], [1, 0, 0], [1, 1, 0], [0, 1, 0]], [[0, 1, 2], [0, 2, 3]]);
  const P = api.applyEdits(api.newDesign('spacecraft', 'Panel'), [api.addPartOfType('Hull', { faces: panel })]).design;
  const id = P.parts[0]!.id;
  const selection = [{ part: id, faces: [1] }];

  it('brings every stored face of a face named, in UV edits up to the first that changes the shape', () => {
    expect(wholeSelections(P, selection)).toEqual([{ part: id, faces: [0, 1] }]);
    const unwrap = api.unwrap(selection);
    expect(wholeEdits(P, [unwrap])[0]).toEqual(wholeSelections(P, unwrap));
    expect(wholeEdits(P, [api.deletePart(id), unwrap])[1]).toBe(unwrap);
    // A palette or layer edit first is an ordinary list for texture work, and changes no shape.
    const [slot, flags, project] = [{ op: 'setPaletteSlot', args: [2] }, { op: 'setPartFlags', args: [[id]] }, { op: 'projectUV', args: [selection] }] as unknown as api.Edit[];
    expect(wholeEdits(P, [slot!, flags!, project!])[2]).toEqual(wholeSelections(P, project));
  });

  it('knows of every edit whether faces keep their numbers past it', () => {
    const changes = [
      'deletePart', 'setPartState', 'replaceGeometry', 'importMesh', 'makeDoorFromPart', 'makeWindowFromPart', 'setCanopyWindow', 'makeDoor', 'addRoom', 'generateRoomVoid', 'editRoom',
      'deleteRoom', 'addLift', 'setLiftStops', 'addDoorBetween', 'addBoardingRamp', 'addRampPath', 'addWindow', 'addWindscreen', 'generateWalkPaths',
      'repair', 'placeProps', 'revertPropOverrides', 'updateProps', 'splitLengthwise', 'addSectionLoft', 'slicePart', 'cutPart', 'addPlates',
      'loopCut', 'pushPull', 'inset', 'subdivideParts', 'bevelEdges', 'filletParts', 'symmetrizePart', 'arrayPart', 'bridge', 'deformPart',
      'decimateParts', 'shellPart', 'moveElements', 'mergePoints', 'mergeByDistance', 'dissolve', 'deleteElements', 'extrudeEdges', 'joinFaces',
      'joinFlatFaces', 'slideElements', 'knifeCut', 'joinParts', 'separateParts', 'withSymmetry', 'withLinked', 'makeRoom', 'reshapeRoom', 'setRoom', 'removeRoom',
      'letDrydockKeep', 'setRoomEdge', 'setPlayers', 'refitWalked', 'fitRoomToWalked', 'moveRooms', 'resizeRoom', 'moveWalls', 'scaleRoom', 'splitRoom', 'mergeRooms', 'pairRooms', 'unpairRooms',
      'setForm', 'redraw', 'setBothSides',
      'pullRoom', 'roomToBody', 'duplicateRooms', 'arrayRooms',
      'setPrimitive', 'convertToForm', 'setPoints', 'setLines', 'setAreas', 'setBody', 'setCutter', 'conformToSurface',
      'keepInside', 'adoptRoom',
      'addCorridor', 'editCorridor', 'findAnotherWay', 'layBarrierFloor', 'addRoomLink', 'setRoomLink', 'removeRoomLink', 'closeGap', 'addLiftLink',
      'setLiftLink', 'addSteps', 'markEntrance', 'unmarkEntrance', 'addEntrance', 'addUse', 'attachUse', 'berthHere', 'setSolid', 'keepAboard',
      'layCrewPaths', 'keepCrewPaths', 'makeGear', 'setGearMotion', 'takeOutGear', 'putBackGear', 'setGearStep', 'mirrorGear', 'placeOn',
      'arrayContents', 'mirrorContents', 'alignContents', 'spaceContents', 'saveRoom', 'placeRoom', 'applyDimFixes', 'removeDimFix',
      'makeTurret', 'setTurretGunner', 'takeOutTurretPiece', 'useAsTurretPiece', 'clearTurretFrames', 'setMark', 'makeLens', 'addPanelLines', 'editPanelLines',
    ];
    expect([...KEEPS_NUMBERS, ...changes].sort()).toEqual([...api.EDIT_OPS].sort());
  });
});
