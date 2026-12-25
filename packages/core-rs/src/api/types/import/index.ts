// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** The file formats read. */
export type MeshFormat = 'obj' | 'stl' | 'gltf' | 'glb';

/** How a model file is imported. */
export interface ImportOptions {
    /** The file's format. */
    format: MeshFormat;
    /** Feet per file unit: 3.28083989501312 (FEET_PER_METER) for metres, 1 for feet, 1/12 for inches. */
    unitsToFeet: number;
    /** The file's up axis: 'y' (glTF's, and Blender's OBJ export by default) is turned to the game's z. */
    upAxis: 'y' | 'z';
    /** 'hull' makes Hull parts, which block walking; 'mesh' makes Mesh parts, which don't (as the game's import). */
    target: 'hull' | 'mesh';
    /** One part per connected piece (pieces that share no corner) instead of one part. */
    splitComponents?: boolean;
    /** The crease angle for smoothNormals, 0 to 180 degrees: SMOOTH_CREASE_DEG (40) by default. */
    creaseDeg?: number;
    /**
     * 'keep' (the default): each shell keeps the winding most of its area has, as the file wrote it, and only faces
     * wound against it are turned, so a room box wound to be seen from inside stays so. 'outward': a closed shell is also
     * turned to face out, or into the hollow when it lies wholly inside another (a solidified hull's inner skin). By the
     * same parity rule, any closed shell wholly inside an odd number of other closed shells is turned to face in,
     * furniture included: a closed console box inside a closed hull, with no closed room shell round it, faces in.
     * 'file': no face is turned; each keeps the winding the file gives it (after the counter-clockwise to clockwise
     * conversion every import makes), for pieces wound exactly as wanted, like interior kit pieces seen from one side.
     */
    orient?: 'keep' | 'outward' | 'file';
    /**
     * Material name to palette slot, 0 to 14: the faces of each listed material show that slot. A face whose material
     * isn't listed, or that has none, stays on slot 0. A slot the design doesn't have (past 14) is refused. OBJ's usemtl
     * and glTF's primitive materials name them; STL has none. Materials are told apart by name only: two glTF materials
     * with one name are one material here (one slot, one entry in materialsUsed), since the map can't name them apart.
     * A glTF material with no name is called 'material <i>' (its index), or 'material <i> (unnamed)' when a named
     * material already has that name.
     */
    materials?: Record<string, number>;
    /**
     * Material name to the face attributes its faces take, each 0 to 1: `selfIllumination` (1 shows the texture at its
     * own brightness whatever the light, as a screen: OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.v.glsl:66-67) and `opacity`
     * (below 1 the face is blended, so a decal's soft edges show: OpenShoresMain@5972fc2 src/lib/math/auscface.cpp:2265-2276).
     * Texels at alpha 0.01 or below are cut out whatever these are (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/Sc.f.glsl:75-76).
     */
    materialAttributes?: Record<string, MaterialAttributes>;
    /** The group every part made is put in (a room's name puts Mesh parts in its light: OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3347-3401). */
    group?: string;
    /**
     * 'smooth' (the default): normals from smoothNormals at `creaseDeg`. 'file': the file's own normals where it gives
     * them (OBJ vn, glTF NORMAL), flipped with any face that is turned; corners without one are smoothed. Not for STL.
     */
    normals?: 'smooth' | 'file';
    /**
     * glTF's vertex colour 0 (COLOR_0) becomes each corner's glow, added to its lit colour (alpha ignored). COLOR_0 is
     * linear; each channel is encoded to sRGB, the values the game draws with, so the glow looks as it did in Blender.
     * Glow can only add light: a channel below 0 is made 0 and its corner counted (glowClampedCorners), and one above 1
     * is made 1, which draws the same. Only glTF carries colours this reads.
     */
    glow?: boolean;
    /**
     * A point in feet added to every corner after the unit and up-axis change, so the file's origin lands there (File ›
     * Import puts it on the 3D cursor). Normals, winding and the report are the same with it as without.
     */
    offset?: Readonly<Vec3>;
}

/** The face attributes a material's faces take (ImportOptions.materialAttributes). */
export interface MaterialAttributes {
    /** 0 (lit by the room and suns, the default) to 1 (the texture as it is). */
    selfIllumination?: number;
    /** 0 (invisible) to 1 (opaque, the default). */
    opacity?: number;
}

/** What an import makes, and what it costs. */
export interface ImportReport {
    /** Triangle faces made. */
    triangles: number;
    /** Those as the user has them: a polygon of the file, or a flat side of one that bends, is one, and so is a triangle alone. */
    faces: number;
    /** The file's polygons split because they bend. */
    bent: number;
    /** Degenerate triangles dropped (the game's test, at the final scale). */
    dropped: number;
    /**
     * Triangles wound against the rest of their shell (with orient 'outward', also a closed shell's outside) and turned
     * round; 0 with orient 'file'.
     */
    flippedToCw: number;
    /** Parts made. */
    parts: number;
    /** The bytes the new parts add to the game's memory figure (checks/memory.ts), hull silhouettes included. */
    bytesEstimate: number;
    /**
     * The 120,000,000-byte limit less the design's memory with the parts added: below 0 is over it. The import is made
     * either way, with a warning past the limit: the game's Finalize refuses a design from 101 % (OVER_LIMIT_BYTES,
     * 121,200,000), and edits and imports never refuse for the game's limit.
     */
    budgetLeftAfter: number;
    /** Set when the design comes out over the 120,000,000-byte limit: what Finalize will make of it. */
    warning?: string;
    /** The materials the faces made carry, in the order the file first gives each (listed in `materials` or not). */
    materialsUsed: string[];
    /** With `glow`, the corners whose colour had a channel below 0, made 0 (glow can only brighten). 0 without. */
    glowClampedCorners: number;
    /**
     * With `normals: 'file'`, the file's corner normals that pointed against their face (its facing comes from the
     * winding) and were negated to face it. Normals turned with a face that was turned round aren't counted. 0 without.
     */
    fileNormalsFlipped: number;
}
