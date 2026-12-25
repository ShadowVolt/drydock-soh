// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { MeshElements } from './elements';

/** How separateParts picks the faces: the faces `elements` takes whole, or every loose piece but the first. */
export type SeparateHow = {
    readonly elements: MeshElements;
} | {
    readonly loose: true;
};
