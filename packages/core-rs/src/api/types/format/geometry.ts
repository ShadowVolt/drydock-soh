// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { QColor, Vec3 } from './binary';

export interface Vertex {
    pos: Vec3;
    uv: [number, number];
    normal: Vec3;
    /** Raw has-what trailer (AuScPoint, OpenShoresMain@5972fc2 src/lib/math/auscface.h:505-532): m_EffTx/m_EffTy at 0x02, m_EffInt at 0x04, m_Glow at 0x10. */
    extra: Uint8Array;
}

/** 1 = tri, 2 = quad, 3 = polygon. */
export type FaceType = 1 | 2 | 3;

export interface Face {
    type: FaceType;
    /** Raw attribute block (has-what byte plus fields; AuScFace::operator<<, OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:1157-1203). */
    attr: Uint8Array;
    /** Each triangle has exactly 3 vertices. */
    tris: Vertex[][];
    /** m_Edges: 48-byte raw AuSegments; polygons only. */
    edges: Uint8Array[];
    /**
     * The same number for the faces of one list that are one face to the user, a flat plate of many triangles, say. Left out
     * for a face that stands alone. The api gives the place in the list of the lowest of them. Kept in the companion, never
     * in the game's part of a file.
     */
    group?: number;
}

export interface FaceAttr {
    colorTheme?: number;
    texIndex?: number;
    opacity?: number;
    paint?: QColor;
    reflectivity?: number;
    selfIllumination?: number;
    shine?: number;
    surfaceEffect?: number;
}
