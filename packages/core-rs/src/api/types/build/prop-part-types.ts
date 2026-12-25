// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * What a part does in a prop: `shape` (a Hull part, the prop's own body), `roomDecor` (a Mesh part, decor that belongs
 * in the room it is placed in), `door`, `doorHelper` (a door's doorway void, hull void or walk path, there only with its
 * door), `station` (a station or console, with its module), `fitting` (a panel, display, berth, light or name plate a
 * station or room goes with) and `turret`.
 */
export type PropRole = 'shape' | 'roomDecor' | 'door' | 'doorHelper' | 'station' | 'fitting' | 'turret';

/** A part type a prop may hold: its role, and whether a placed copy keeps its library group or takes the room's. */
export interface PropPartType {
    readonly role: PropRole;
    readonly group: 'keep' | 'room';
}
