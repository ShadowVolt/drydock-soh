// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Companion } from '../companion/index';
import type { Design } from '../format/design';
import type { Mat4 } from '../model/mat4';
import type { Bounds } from './kit';

/** A library as read: its design, its companion and its ref from this design's folder. */
export interface LibraryInput {
  /** Its pictures come whole, each sheet once, when a placed piece uses it: Drydock's furniture set. Left out, what each face shows. */
  whole?: boolean;
    readonly design: Design;
    readonly companion: Companion;
    readonly path: string;
    /** The layer files its companion names, by file, as read from its own textures folder. A sheet painted in layers whose files aren't among them comes as a picture. */
    readonly layers?: Readonly<Record<string, Uint8Array>>;
    /** The font files its sheets are lettered with, each with the SHA-256 of its bytes. The core keeps them. */
    readonly fonts?: readonly { readonly sha256: string; readonly bytes: Uint8Array }[];
}

/**
 * One placement: the prop's key, the matrix that moves it from the prop's frame, the room group its room parts take
 * (null keeps the library's), and for a door prop the group of the room behind it (its Back; null keeps the library's).
 */
export interface PropPlacement {
    readonly prop: string;
    readonly matrix: Mat4;
    readonly roomGroup: string | null;
    readonly backGroup?: string | null;
}

/** A prop as listed for placing: its key, name, the library part ids of its members, its box in its own frame, and why it can't be placed (null when it can). */
export interface PropListing {
    readonly key: string;
    readonly name: string;
    readonly partIds: readonly number[];
    readonly bounds: Bounds;
    readonly problem: string | null;
}

/** What placing props costs the palette (placingCost). `apart`: what it would be with a palette slot for each new picture, which may be more slots than there are. */
export interface PlacingCost {
    /** Pictures that come onto shared sheets. */
    readonly new: number;
    /** Pictures of theirs that the design has already. */
    readonly had: number;
    /** Palette slots in use. */
    readonly slots: { readonly before: number; readonly after: number; readonly apart: number };
    /** The palette's images, in bytes of the game's memory limit. */
    readonly bytes: { readonly before: number; readonly after: number; readonly apart: number };
    /** Too few slots are free, so the whole palette gets packed to make room. */
    readonly allPacked: boolean;
}

/** Where a prop would stand: the rooms its room parts take, front and back, and the sides no room was found for. */
export interface PlacedRooms {
    /** The room group its room parts take (a door prop's front side), or null to keep the library's. */
    readonly room: string | null;
    /** A door prop's back side's room group; null for a prop with no door, or a back with no room. */
    readonly back: string | null;
    /** The sides no room was found for: 'front' for a prop with no door outside every room. */
    readonly unfound: readonly ('front' | 'back')[];
    /** Whether the prop holds a Door part: its `room` and `back` are then the two sides of the door. */
    readonly door: boolean;
}
