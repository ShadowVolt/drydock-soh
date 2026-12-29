// SPDX-License-Identifier: MIT
// Single PartKind-backed capability helper replacing scattered typeName allowlists.
import * as api from '@drydock-soh/core/api';

export interface PartCapabilities {
  readonly kind: api.PartKind | null;
  readonly family: api.PartFamily | null;
  /** True for all 4 geometry kinds ('list', 'quad', 'state', 'path'). */
  readonly canEdit: boolean;
  /** True for all 'list' and 'state' types; false for 'quad' and 'path'. */
  readonly canEditTopology: boolean;
  /** True for non-void/non-barrier mesh-base ('list') and 'state' parts. */
  readonly canPullFace: boolean;
  /** True for all 'list' and 'state' types (including voids/barriers for face joining). */
  readonly canJoinFaces: boolean;
  /** True for non-room, non-void, non-barrier 'list' mesh-base parts (Hull, Mesh, Window, Decal, lenses, etc.). */
  readonly canSymmetry: boolean;
  /** True for non-room, non-void, non-barrier 'list' mesh-base parts (Hull, Mesh, Window, Decal, lenses, etc.). */
  readonly canJoinSeparate: boolean;
  /** True for 'state' parts (Door, LandingGear, Lift, Turret). */
  readonly isStateEditable: boolean;
  /** True for 'path' parts (PathWalk, PathLadder, Fence). */
  readonly isPathEditable: boolean;
}

const UNKNOWN_CAPABILITIES: PartCapabilities = {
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
};

/** Computes capabilities for a numeric `.SoH` part type from core's `partKindOf` and `partFamilyOf`. */
export function partCapabilities(type: number): PartCapabilities {
  const kind = api.partKindOf(type);
  if (kind === null) return UNKNOWN_CAPABILITIES;
  const family = api.partFamilyOf(type);
  const isStructuralExclusion = family === 'void' || family === 'barrier';
  const isRoom = family === 'meshBase' && api.partTypeName(type) === 'Room';
  const isMeshSurface = kind === 'list' && family === 'meshBase' && !isStructuralExclusion;
  const isMeshLike = isMeshSurface && !isRoom;
  const canEditTopology = kind === 'list' || kind === 'state';
  return {
    kind,
    family,
    canEdit: true,
    canEditTopology,
    canPullFace: isMeshSurface || kind === 'state',
    canJoinFaces: canEditTopology,
    canSymmetry: isMeshLike,
    canJoinSeparate: isMeshLike,
    isStateEditable: kind === 'state',
    isPathEditable: kind === 'path',
  };
}

/** True for non-room, non-void, non-barrier mesh-base list parts (Hull, Mesh, Window, Decal, lenses, etc.). */
export function isHullOrMeshLike(type: number): boolean {
  return partCapabilities(type).canJoinSeparate;
}

/** True for parts whose panel-line overlay faces can be trimmed on delete. */
export function canDeleteLines(type: number): boolean {
  return partCapabilities(type).canJoinSeparate;
}

/** True for parts that core's `makeWindowFromPart` accepts (`Hull` and `Mesh`). */
export function canMakeWindow(type: number): boolean {
  if (!partCapabilities(type).canJoinSeparate) return false;
  const name = api.partTypeName(type);
  return name === 'Hull' || name === 'Mesh';
}

/** True for parts whose vertices/edges/faces can be snapped to in the 3D view. */
export function canSnapGeometry(type: number): boolean {
  const caps = partCapabilities(type);
  return caps.canPullFace || caps.kind === 'quad';
}
