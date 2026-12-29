// SPDX-License-Identifier: MIT
// Unified PartKind-backed capability helper and 4-kind editTarget tests.
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { KEYMAP, withKeys } from '../src/shared/keys';
import { TEXT } from '../src/shared/text';
import { editTarget } from '../src/renderer/model/edit-mode';
import { canDeleteLines, canMakeWindow, canSnapGeometry, isHullOrMeshLike, partCapabilities } from '../src/renderer/view/part-capabilities';

const PART_TYPE_IDS = {
  Mesh: 1,
  Hull: 4,
  Room: 5,
  Door: 6,
  Window: 7,
  LandingGear: 8,
  Lift: 9,
  PanelSensor: 17,
  StationHelm: 23,
  Turret: 57,
  Decal: 65,
  RoomVoid: 72,
  PathWalk: 73,
  PathLadder: 74,
  Barrier: 77,
  Fence: 82,
  LightLens: 87,
} as const;

describe('partCapabilities', () => {
  it('maps mesh-base list parts to full edit and mesh capabilities', () => {
    for (const name of ['Hull', 'Mesh', 'Window', 'Decal', 'LightLens'] as const) {
      const id = PART_TYPE_IDS[name];
      expect(api.partTypeName(id)).toBe(name);
      expect(partCapabilities(id)).toMatchObject({
        kind: 'list',
        family: 'meshBase',
        canEdit: true,
        canEditTopology: true,
        canPullFace: true,
        canJoinFaces: true,
        canSymmetry: true,
        canJoinSeparate: true,
        isStateEditable: false,
        isPathEditable: false,
      });
      expect(isHullOrMeshLike(id)).toBe(true);
      expect(canDeleteLines(id)).toBe(true);
      expect(canSnapGeometry(id)).toBe(true);
      expect(canMakeWindow(id)).toBe(name === 'Hull' || name === 'Mesh');
    }
  });

  it('excludes Room from symmetry, join/separate, and makeWindow while keeping topology editable', () => {
    const id = PART_TYPE_IDS.Room;
    expect(api.partTypeName(id)).toBe('Room');
    expect(partCapabilities(id)).toMatchObject({
      kind: 'list',
      family: 'meshBase',
      canEdit: true,
      canEditTopology: true,
      canPullFace: true,
      canJoinFaces: true,
      canSymmetry: false,
      canJoinSeparate: false,
      isStateEditable: false,
      isPathEditable: false,
    });
    expect(canMakeWindow(id)).toBe(false);
  });

  it('excludes voids and barriers from mesh-surface actions while keeping topology and joinFaces editable', () => {
    for (const name of ['RoomVoid', 'Barrier'] as const) {
      const id = PART_TYPE_IDS[name];
      expect(api.partTypeName(id)).toBe(name);
      expect(partCapabilities(id)).toMatchObject({
        kind: 'list',
        canEdit: true,
        canEditTopology: true,
        canPullFace: false,
        canJoinFaces: true,
        canSymmetry: false,
        canJoinSeparate: false,
        isStateEditable: false,
        isPathEditable: false,
      });
      expect(isHullOrMeshLike(id)).toBe(false);
      expect(canDeleteLines(id)).toBe(false);
      expect(canMakeWindow(id)).toBe(false);
      expect(canSnapGeometry(id)).toBe(false);
    }
  });

  it('marks quad parts as editable without topology ops', () => {
    for (const name of ['StationHelm', 'PanelSensor'] as const) {
      const id = PART_TYPE_IDS[name];
      expect(api.partTypeName(id)).toBe(name);
      expect(partCapabilities(id)).toMatchObject({
        kind: 'quad',
        canEdit: true,
        canEditTopology: false,
        canPullFace: false,
        canJoinFaces: false,
        canSymmetry: false,
        canJoinSeparate: false,
        isStateEditable: false,
        isPathEditable: false,
      });
      expect(canSnapGeometry(id)).toBe(true);
      expect(canMakeWindow(id)).toBe(false);
    }
  });

  it('marks state parts as state-editable with topology, pullFace, and joinFaces enabled', () => {
    for (const name of ['Door', 'LandingGear', 'Turret', 'Lift'] as const) {
      const id = PART_TYPE_IDS[name];
      expect(api.partTypeName(id)).toBe(name);
      expect(partCapabilities(id)).toMatchObject({
        kind: 'state',
        family: 'statePart',
        canEdit: true,
        canEditTopology: true,
        canPullFace: true,
        canJoinFaces: true,
        canSymmetry: false,
        canJoinSeparate: false,
        isStateEditable: true,
        isPathEditable: false,
      });
      expect(canSnapGeometry(id)).toBe(true);
      expect(canMakeWindow(id)).toBe(false);
    }
  });

  it('marks path and fence parts as path-editable without topology ops', () => {
    for (const name of ['PathWalk', 'PathLadder', 'Fence'] as const) {
      const id = PART_TYPE_IDS[name];
      expect(api.partTypeName(id)).toBe(name);
      expect(partCapabilities(id)).toMatchObject({
        kind: 'path',
        canEdit: true,
        canEditTopology: false,
        canPullFace: false,
        canJoinFaces: false,
        canSymmetry: false,
        canJoinSeparate: false,
        isStateEditable: false,
        isPathEditable: true,
      });
      expect(canSnapGeometry(id)).toBe(false);
      expect(canMakeWindow(id)).toBe(false);
    }
  });

  it('returns all-false capabilities for an unknown part type', () => {
    expect(partCapabilities(999)).toEqual({
      kind: null,
      family: null,
      canEdit: false,
      canEditTopology: false,
      canPullFace: false,
      canJoinFaces: false,
      canSymmetry: false,
      canJoinSeparate: false,
      isStateEditable: false,
      isPathEditable: false,
    });
  });

  it('satisfies canEditTopology === (kind === list || kind === state) across all tested types', () => {
    for (const id of Object.values(PART_TYPE_IDS)) {
      const caps = partCapabilities(id);
      expect(caps.canEdit).toBe(true);
      expect(caps.canEditTopology).toBe(caps.kind === 'list' || caps.kind === 'state');
    }
  });
});

describe('editTarget across all 4 kinds', () => {
  it('accepts list, quad, state, and path parts and refuses empty selections', () => {
    const box = api.box([0, 0, 0], [2, 2, 2]);
    const d = api.applyEdits(api.newDesign('spacecraft', 'Caps'), [
      api.addPartOfType('Hull', { faces: box }),
      api.addPartOfType('Decal', { faces: box }),
      api.addPartOfType('StationHelm', { at: [6, 12, 2.4], facing: [0, 1, 0] }),
      api.addPartOfType('PanelSensor', { at: [0, 0, 2], facing: [0, 1, 0] }),
      api.addPartOfType('Door', { faces: box }),
      api.addPartOfType('LandingGear', { faces: box }),
      api.addPartOfType('PathWalk', { from: [0, 0, 0], to: [4, 0, 0] }),
    ]).design;

    for (const p of d.parts) {
      expect(editTarget(d, [p.id], p.id)).toEqual({ part: p.id });
    }
    expect(editTarget(d, [], null)).toEqual({ refused: withKeys(TEXT.model.editNeedsOne, KEYMAP) });
  });
});
