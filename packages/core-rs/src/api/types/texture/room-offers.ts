// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** One way to make room on the palette that changes the ship or costs something, so that it is done only when the user says so. */
export interface RoomOffer {
    /** What clearSlots takes it by: 'unpin:3', 'sheet:tex-5', 'shrink:tex-4:256x128'. Good for the ship it was asked of. */
    name: string;
    /**
     * 'unpin': the slot is unpinned, so that what it holds is packed or let go like the rest. 'repeat': an image that repeats is
     * drawn out once, as often as its faces show it, as a picture on a shared sheet. 'library': the same with a texture of the
     * game's library, so that the ship's file holds a copy of its pixels. 'smaller': a picture with fewer pixels.
     */
    step: 'unpin' | 'repeat' | 'library' | 'smaller';
    /** The slot it is on now. */
    slot: number;
    /** The textures it is about, by name; for a pin those on the slot, which may be none. */
    textures: string[];
    /** The faces that show them. */
    faces: number;
    /** The slot is pinned, and is unpinned with it. */
    pinned: boolean;
    /** Placed props show it, and read as repainted there afterwards. */
    props: boolean;
    /** The picture's size in px afterwards, for all but a pin, and for a smaller one what it was. */
    size?: [number, number];
    was?: [number, number];
    /** For a smaller one: its pixels a foot on its faces afterwards, and before. */
    perFt?: [number, number];
    /** About the memory it adds, in bytes, and the bytes it adds to the file; below 0 for what it saves. */
    bytes: number;
    fileBytes: number;
}

/** What can make room for edits that were refused for want of palette slots (roomOffers). */
export interface RoomOffers {
    /** The slots that are missing, and the refusal's own words. */
    short: number;
    refused: string;
    /** In the order they are to be tried, the cheapest of each step first. */
    offers: RoomOffer[];
    /** The names of the cheapest that are enough together, tried with the edits; null when all of them aren't. */
    enough: string[] | null;
    /** The bytes that the notice of the game's license adds to the file, once, when a 'library' offer is taken; 0 for a ship that has it. */
    notice: number;
    /** When none are enough: the slots each step would free by itself. Else empty. */
    gives: { step: RoomOffer['step']; slots: number }[];
}
