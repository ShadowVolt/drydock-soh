// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** The empire a ship is drawn for; what is left out is a neutral placeholder, no empire's. */
export interface EmpireOptions {
    /** Drawn by Empire Name parts on a ship. Default 'Empire Name', the part's own text (OpenShoresMain@ae5f268 src/lib/data/designs/auscparts.cpp:22390), which the edit view always shows. */
    readonly name?: string;
    /** Drawn by Empire Flag parts: a PNG. Default a plain bordered panel of greys, of our own. */
    readonly flag?: Uint8Array;
    /** The colour of engine glow, [r, g, b] from 0 to 255. Default a new empire's, [128, 128, 255] (OpenShoresMain@ae5f268 src/lib/data/core/dgempire.cpp:133-134, OpenShoresMain@ae5f268 src/lib/data/core/dgempire.h:1117-1122). */
    readonly contrail?: readonly [number, number, number];
}
