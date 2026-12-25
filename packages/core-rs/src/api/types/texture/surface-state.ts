// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** The source images a host read from the design's textures folder, by texture id (tools surfaceSources). */
export type SurfaceSources = ReadonlyMap<string, Uint8Array>;
