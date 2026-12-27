// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../../format/binary';
import type { Axis, Shading, Vec2 } from '../shapes';
import type { Frame } from './frames';
import type { ProfileSpec } from './profiles';

/** Which ends of a loft are capped. */
export type LoftCaps = 'both' | 'start' | 'end' | 'none';

/** The options every form of the section loft takes. */
export interface LoftCommon {
    /** The ends capped: 'both' (the default), 'start' (section 0's), 'end' (the last section's) or 'none'. */
    caps?: LoftCaps;
    /** 'smooth' (the default): sides lit by the lofted surface (loftNormal); 'flat': each triangle by its own normal. Caps are flat. */
    shading?: Shading;
    /**
     * 'along' (the default): u runs round each section from point 0 (0) by its perimeter to point 0 again (1, or without uvTileFt a whole number of 2 m tiles); v is the
     * distance along the sections' centres over uvTileFt. 'none': each polygon's own planar UVs (planarUV).
     */
    uv?: 'along' | 'none';
    /** The distance along the loft that v runs 0 to 1 over (left out: 2 m, with whole tiles round the loft). */
    uvTileFt?: number;
    /**
     * 'exact' (the default): every section must have the same number of points. 'arc-length': sections with fewer
     * points get more (resampleProfile, on their longest edges) up to the largest count, every original point kept.
     */
    match?: 'exact' | 'arc-length';
    /** An end rounded by a radius in feet; the loft keeps its length. */
    round?: {
        start?: number;
        end?: number;
    };
}

/**
 * Sections along a path: at each point of `path`, or at `points` points spaced evenly along a centripetal Catmull-Rom
 * curve `through` the given ones. `perPoint` lists have one entry per `path` point, or per `through` control point.
 * `up` sets which way the start section's v points (default world z, or y when the path starts along z); `maxMitre`
 * is the most a bend may stretch a section across itself (default 2, a 120 degree bend). See sectionLoft.
 */
export interface PathLoft {
    path: readonly Vec3[] | {
        through: readonly Vec3[];
        points: number;
    };
    profile: ProfileSpec | {
        perPoint: readonly ProfileSpec[];
    };
    scale?: number | Vec2 | {
        perPoint: readonly (number | Vec2)[];
    };
    up?: Vec3;
    maxMitre?: number;
    /**
     * On a `through` path with `perPoint` profiles or scales: how each section is made from the controls'. 'smooth'
     * (the default): a curve through them with no change of slope at a control; 'linear': straight from each control
     * to the next, which leaves a crease round the loft at every control where the sections change.
     */
    blend?: 'smooth' | 'linear';
}

/** A section loft: sections at places along a world axis, sections on given frames, or sections along a path. */
export type SectionLoftSpec = (LoftCommon & {
    axis: Axis;
    sections: readonly {
        profile: ProfileSpec;
        at: number;
    }[];
}) | (LoftCommon & {
    frames: readonly (Frame & {
        profile: ProfileSpec;
    })[];
}) | (LoftCommon & PathLoft);
