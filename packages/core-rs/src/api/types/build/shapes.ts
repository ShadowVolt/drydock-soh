// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export type Vec2 = readonly [number, number];

export type Axis = 'x' | 'y' | 'z';

export type WedgeSlope = 'x+' | 'x-' | 'y+' | 'y-';

/** How a round builder lights its corners: 'smooth' (the default) by the surface's normal there, or 'flat' by its face's own. */
export type Shading = 'smooth' | 'flat';
