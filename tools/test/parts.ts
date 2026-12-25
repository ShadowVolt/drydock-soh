// SPDX-License-Identifier: MIT
// Parts with a mesh for each state, taken apart and made by the core's own codec, and a face's stored attributes: for tests
// that need a part no edit of the api makes.
import type { Design, Face, Part, Vec3 } from '../../packages/core-rs/src/api/index';
import { box } from '../../packages/core-rs/src/api/index';
import { inner } from './inner';

/** The six faces of a box. */
export const boxFaces = (min: Vec3, max: Vec3): Face[] => box(min, max) as Face[];

export interface StateMesh { readonly state: number; readonly faces: readonly Face[] }
/** `p`, a door, landing gear, lift or turret, with these meshes for its own. */
export const withStateMeshes = (p: Part, meshes: readonly StateMesh[]): Part => inner('state-parts.withStateMeshes', p, meshes);
export const decodeStateMeshes = (p: Part): { readonly current: number; readonly meshes: readonly StateMesh[] } | null => inner('state-parts.decodeStateMeshes', p);

/** A turret's body (AuScTurret, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:9972-10028). */
export interface TurretBody {
  readonly current: number;
  readonly meshes: readonly StateMesh[];
  readonly baseAxis: Vec3; readonly basePivot: Vec3; readonly basePivotMax: number; readonly basePivotMin: number;
  readonly gunAxis: Vec3; readonly gunEmitLoc: Vec3; readonly gunEmitVec: Vec3;
  readonly gunPivot: Vec3; readonly gunPivotMax: number; readonly gunPivotMin: number;
  readonly gunnerLocation: Vec3; readonly gunnerPosition: number;
  readonly module: number | null; readonly gunnerFacing: Vec3 | null; readonly gunSightLoc: Vec3 | null;
}
export const decodeTurret = (p: Part): TurretBody => inner('state-parts.decodeTurret', p);
export const encodeTurret = (p: Part, body: TurretBody): Part => inner('state-parts.encodeTurret', p, body);

/** What a face's attribute bytes hold; a field they leave out has the game's own value. */
export interface FaceAttr {
  readonly colorTheme?: number; readonly texIndex?: number; readonly opacity?: number; readonly reflectivity?: number; readonly selfIllumination?: number; readonly shine?: number;
  readonly surfaceEffect?: number;
}
export const decodeFaceAttr = (attr: Uint8Array): FaceAttr => inner('geometry.decodeFaceAttr', attr);
/** The modules of a design's stored properties. */
export const modulesOf = (d: Design): Readonly<Record<string, unknown>> => inner<{ readonly modules: Readonly<Record<string, unknown>> }>('props.decodeProps', d).modules;
