// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** What a host gives for a layer's file: its bytes, 'missing' when it isn't there or can't be read, or 'many' when it wasn't read as the design has too many. */
export type LayerBytes = Uint8Array | 'missing' | 'many';

/**
 * A layer file the user should know of, and the texture that shows it. 'changed' and 'unrecorded' load: their bytes
 * aren't those the design recorded, or it recorded none. The others don't: the file is missing, isn't a picture, has
 * another size than its layers (`size`, then `layers`), or is past what is read or held at once. `past`: only another
 * state of the history uses the file, so the user meets it with Undo or Redo.
 */
export interface LayerTrouble {
    file: string;
    texture: string;
    why: 'changed' | 'unrecorded' | 'missing' | 'unreadable' | 'size' | 'cap' | 'many';
    size?: readonly [number, number];
    layers?: readonly [number, number];
    past?: true;
}
