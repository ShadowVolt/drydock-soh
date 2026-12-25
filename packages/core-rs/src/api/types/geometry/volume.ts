// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** The three estimates HullVolume takes the least of, m³ (for diagnostics and tests). */
export interface HullVolumeParts {
    /** Sum over hulls of each one's margin-0 silhouette volume. */
    silhouettes: number;
    /** Distinct 1 m voxel corners inside some hull's silhouette. */
    voxels: number;
    /** The box of the hulls' extents. */
    box: number;
    /**
     * HullVolume: the least of the three, as the game picks it; null when it isn't computed (see `outOfBounds`). With a
     * compact Old Plan, the plan's volume (`oldPlan`) instead.
     */
    volume: number | null;
    /**
     * The compact Old Plan's volume, which AuScParts::HullVolume returns before it looks at a hull
     * (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:5254-5256, 5289-5291); null without one.
     */
    oldPlan: number | null;
    /**
     * The hulls whose own face extents reach past HULL_SIZE_LIMIT_FT on some axis, in part order. When there are any the
     * volume isn't computed (the three estimates are 0): Finalize refuses such a design ("Hull is out of bounds",
     * OpenShoresMain@5972fc2 src/lib/data/designs/auscreport.cpp:665-702), and its 1 m voxel grid would be unbounded (a hull scaled 1000x asks for billions of
     * corners). The game itself would try.
     */
    outOfBounds: readonly number[];
    /**
     * The Hull parts that add no grid corner to `voxels`, in part order: those with no faces or no silhouette, and those
     * whose every corner an earlier hull already holds (the game counts the hulls in part order). Empty when the volume
     * isn't computed.
     */
    zeroParts: readonly number[];
}
