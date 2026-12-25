// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Mat4 } from '../model/mat4';
import type { DoorRecord } from './doors';

/** A placed part: its id here, the library member (stable id) it came from, and its placement (prop frame coordinates to here, as LinkMember's). */
export interface PlacedPart {
    readonly id: number;
    readonly from: string;
    readonly matrix: Mat4;
}

export interface PlacedProp {
    /** A key of PlacedProps.libraries ('lib-1', ...). */
    readonly library: string;
    /** The library's prop key ('prop-3'). */
    readonly prop: string;
    /** Where the prop's frame went: members new in the library are placed by it. */
    readonly frame: Mat4;
    /** The room group the placement chose (a door prop's front); null when the library's groups were kept. */
    readonly roomGroup: string | null;
    /** A door prop's back room group; null for other props. */
    readonly backGroup: string | null;
    readonly parts: readonly PlacedPart[];
    /** Stable ids the user deleted here. */
    readonly removed: readonly string[];
    /** Library palette slot to this design's slot, as placed, for a slot whose whole image or library texture is there. A picture on a shared sheet isn't here: the texture list knows where it is (SurfaceTexture.pictures). */
    readonly slots: Readonly<Record<string, number>>;
}

/** A door record's helper parts by stable id, as a cached door record keeps them. */
export interface CachedDoorMade {
    readonly voids: readonly string[];
    readonly paths: readonly string[];
    readonly lining: readonly string[];
}

/**
 * A door record as a cached prop keeps it: as DoorRecord, in the prop's frame, its helpers by stable id ('m4'), and no
 * sides (a placed door finds its own).
 */
export type CachedDoorRecord = Omit<DoorRecord, 'made' | 'sides'> & {
    readonly sides: null;
    readonly made: CachedDoorMade;
};

/**
 * A prop as last read: its name, its members in its frame (stable id to base64 of a one-part design under a blank
 * header), its door records by stable id, and its palette: library slot to that slot's contents as read with it
 * (cacheSlot), only the slots its members use.
 */
export interface CachedProp {
    readonly name: string;
    readonly parts: Readonly<Record<string, string>>;
    readonly doors: Readonly<Record<string, CachedDoorRecord>>;
    readonly palette: Readonly<Record<string, string>>;
}

/** A library the design places from: its path from the design's folder, its id, and each prop as last read. */
export interface LibraryRef {
    readonly path: string;
    readonly id: string;
    readonly cache: Readonly<Record<string, CachedProp>>;
}

/** The design's placed props: the libraries by key ('lib-1', ...) and the placed props by key ('placed-1', ...). */
export interface PlacedProps {
    readonly libraries: Readonly<Record<string, LibraryRef>>;
    readonly placed: Readonly<Record<string, PlacedProp>>;
    /** The cached images that hold pictures made from the game's textures, as text of the core's own. */
    readonly game?: string;
}
