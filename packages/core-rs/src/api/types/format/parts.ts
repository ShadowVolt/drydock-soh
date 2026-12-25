// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Face } from './geometry';

export interface PartHeader {
    /** Hide/lock/omit/seal flags (low nibble). */
    bits: number;
    version: number;
    /** True when stored as 0xF0|bits followed by a version byte. */
    longBits: boolean;
    /** Architect id (versions 0x03..0x11). */
    archId: number;
    /** Architect's 64-bit account id (version >= 0x12). */
    steamId: bigint;
    archName: string | null;
    group: string | null;
}

/**
 * Where a part keeps its geometry, which decides how much of it is decoded. 'list': a face list (AuScMeshBase,
 * AuScVoid, AuScBarrier); 'quad': one quad face (AuScScreen and everything derived from it); 'state': state meshes
 * (AuScStatePart); 'path': a segment (AuScPath, AuScFence).
 */
export type PartKind = 'list' | 'quad' | 'state' | 'path';

export interface Part {
    id: number;
    /** Fixed: the body layout depends on it. The game's PART_TYPE, which a stored 90 or 91 is read as (see storedType). */
    readonly type: number;
    /**
     * The type byte as the file stored it, when it isn't `type`: 90 or 91 for a Hazeron Starship item or vehicle spot,
     * which the game reads as 92 or 93 (StarshipPartType, OpenShoresMain@5972fc2
     * src/lib/data/designs/auscparts.cpp:776-786). writeParts writes it back, so an unchanged file stays byte for byte
     * the same; the game reads either number the same way.
     */
    readonly storedType?: number;
    header: PartHeader;
    /**
     * Part version the opaque suffix/body was read at; absent for newly built
     * parts. writePart refuses a header version that differs from it.
     */
    readonly readVersion?: number;
    kind: PartKind;
    /** Decoded geometry for 'list' and 'quad'; empty otherwise. */
    faces: Face[];
    /** Raw type-specific bytes after the geometry ('list' and 'quad'). */
    suffix: Uint8Array;
    /** Raw body after the header for 'state' and 'path'; null otherwise. */
    body: Uint8Array | null;
}

/**
 * The base a part's class derives from (below AuScPart), which reads the fields its subclasses share:
 * - meshBase: AuScMeshBase, the face list;
 * - void, barrier: AuScVoid and AuScBarrier, the face list and the tie to a part's state;
 * - screen: AuScScreen, one quad face; icon: AuScIcon, a screen that adds nothing;
 * - station: AuScStation, a screen with an operator; console: AuScConsole, an icon with a module;
 * - post: AuScPost, an icon with an occupant position;
 * - statePart: AuScStatePart, the state meshes;
 * - path: AuScPath, a path segment and the tie; fence: AuScFence, a segment and a style.
 * Their operator<<s, in that order: OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:8802, 22774, 24828, 13699, 16878, 15567, 16958, 18073, 10278,
 * OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:23827, 26538.
 */
export type Family = 'meshBase' | 'void' | 'barrier' | 'screen' | 'icon' | 'station' | 'console' | 'post' | 'statePart' | 'path' | 'fence';

/** The base a part type's class derives from (see Family). */
export type PartFamily = Family;
