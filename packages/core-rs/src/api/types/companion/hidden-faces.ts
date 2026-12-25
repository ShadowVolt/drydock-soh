// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** By part id: each hidden face as its corner positions, in feet. */
export type HiddenFaces = Readonly<Record<string, readonly (readonly Vec3[])[]>>;
