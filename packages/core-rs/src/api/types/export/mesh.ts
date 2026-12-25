// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** How exportMesh writes the file. */
export interface ExportOptions {
    /** 'obj' (Wavefront OBJ text) or 'glb' (glTF 2.0 binary). */
    format: 'obj' | 'glb';
    /** Feet per file unit: 3.28083989501312 (FEET_PER_METER) for meters, 1 for feet; the same number File › Import takes. */
    unitsToFeet: number;
    /** The file's up axis: 'y' turns the game's z up to y up (glTF's axis, and Blender's OBJ default); 'z' keeps it. */
    upAxis: 'y' | 'z';
}

/** How the faces of an export go into an OBJ file, which has no holes and one UV for each corner of a face (exportFaces). */
export interface ExportedFaces {
    /** The faces, as the user has them. */
    faces: number;
    /** Those that go out in several polygons each, and how many polygons that makes. */
    cut: number;
    pieces: number;
    /** How many of those have a hole. The others are cut where their picture is uneven, or because they bend. */
    holes: number;
    /** Parts too large to look for faces in: they go out as triangles, and aren't in the other counts. */
    trianglesOnly: number;
}
