// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { Vec2 } from './shapes';

/** Which parts a window goes through. At least a room or a hull. */
export interface WindowIn {
    /** The Room part whose wall it opens. */
    room?: number;
    /** The Hull part whose skin it opens, or several that meet edge to edge under the opening. The first takes the lining. */
    hull?: number | number[];
    /** Mesh walls or linings between the two (or behind the hull, when there is no Room), cut too. */
    through?: number[];
}

export interface WindowAt {
    /** The opening's middle: a point on the room's wall or the hull's skin, or within 4 ft of it. */
    center: Vec3;
    /** A rectangle's width and height, in feet, and the radius its corners are rounded to (default 0). */
    width?: number;
    height?: number;
    radius?: number;
    /** Or any outline: [across, up] corners in feet from the middle, across running to the right as seen from outside. */
    polygon?: Vec2[];
    /**
     * Which way the opening runs out: 'skin' (the default), square to the skin, on average over the opening; 'straight',
     * straight out of the room's wall; or a vector pointing out of the ship. Through a raked nose a straight opening is a
     * deep tunnel.
     */
    direction?: Vec3 | 'skin' | 'straight';
    /** Which way is up on it (default: up, or the bow on a window that looks straight up or down). */
    up?: Vec3;
}

/** A face's looks, over what it would otherwise have: the texture slot, a paint colour (0 to 1 each) or theme colour. */
export interface WindowPaint {
    slot?: number;
    colour?: readonly [number, number, number];
    /** The same as colour. */
    color?: readonly [number, number, number];
    colourTheme?: number;
    /** The same as colourTheme. */
    colorTheme?: number;
    selfIllumination?: number;
    shine?: number;
    reflectivity?: number;
}

export interface AddWindowOptions {
    /** The glass: GLASS_COLOUR unless a colour, theme colour or slot is given; the rest stays as the faces cut out have it. */
    glass?: WindowPaint & {
        /** 0 (clear) to 1 (opaque). Default 0.25, or 1 where there is only one pane, as the jig makes them. */
        opacity?: number;
        /** How far in from the skin the glass stands, in feet (default 0, flush, as the jig makes it). */
        inset?: number;
        /** Keep the plating's texture and paint on it, as the jig does (default false). */
        plating?: boolean;
        /** Shade it as one curved pane, as the jig does (default true); false keeps the skin's own shading. */
        smooth?: boolean;
    };
    /**
     * The lining between the walls. What isn't given is the hull's. `splay` opens the jamb inwards by that many degrees on
     * every side (-70, which narrows it, to 70). `eye`, a point in the room, runs the jamb along the lines of sight from
     * there instead of straight, so an eye there sees all of the glass and none of the jamb; the opening's size is then as
     * the eye sees it at its middle, and `splay` opens it further than the lines of sight. Either way the first 0.1 ft
     * behind the skin runs square to it, so no edge is a knife's.
     */
    jamb?: WindowPaint & {
        splay?: number;
        eye?: Vec3;
    };
    /** A raised rim round the opening: how wide, how far it stands off the wall (default 0.15 ft), and where (default outside). */
    frame?: WindowPaint & {
        width: number;
        depth?: number;
        side?: 'outside' | 'inside' | 'both';
    };
    /** Bars across the glass: how many up and down and how many across, how wide (default 0.2 ft) and how deep (default 0.3 ft). */
    mullions?: WindowPaint & {
        vertical?: number;
        horizontal?: number;
        width?: number;
        depth?: number;
    };
    /** A row of `count` windows, `spacing` feet apart from middle to middle, across (or 'up'), the row's middle at `center`. */
    row?: {
        count: number;
        spacing: number;
        along?: 'across' | 'up';
    };
    /** How the glass is parted: 'each' window its own Window part (the default), 'all' one part, or each 'pane' between mullions its own. */
    panes?: 'each' | 'all' | 'pane';
    /** What to do about a window that sees nothing, or can't be seen into, for a part before or behind it: 'refuse' (the default) or 'allow'. */
    blind?: 'refuse' | 'allow';
    /** The glass's group (default: the room's, whose light it then glows with; without a room, the first wall's or the hull's). */
    group?: string;
}

export interface WindscreenAt {
    /** The pilot's eye: a point in the room. */
    eye: Vec3;
    /** Which way it looks (default forward, [0, 1, 0]), and which way is up to it (default [0, 0, 1]). */
    aim?: Vec3;
    up?: Vec3;
    /** How far it is to see, in degrees off the aim, 1 to 75 each way. */
    left: number;
    right: number;
    upward: number;
    downward: number;
    /** Rounds its corners, in feet where the aim meets the skin (default 0). */
    radius?: number;
}
