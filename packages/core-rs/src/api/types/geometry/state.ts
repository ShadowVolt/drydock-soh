// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * The state of the doors and landing gear the geometry is evaluated in. `'stored'` means "as stored in the file" (each
 * part's current state). `canUnlockDoors`: when false, `doors: 'open'` leaves a door whose locked setting is on in
 * its stored state, which may be closed, Open or LockedOpen (LockedClosed when the state can't be read); see doorStateIn.
 */
export interface DesignState {
    doors: 'closed' | 'open' | 'stored';
    gear: 'retracted' | 'extended' | 'stored';
    canUnlockDoors: boolean;
    /** Doors set one by one, by part id; the others are as `doors` says. */
    doorIs?: Readonly<Record<number, 'open' | 'closed' | 'locked'>>;
    /** The stop each lift stands at, by the lift's part id and the stop's name; a lift not named is at every stop. */
    liftAt?: Readonly<Record<number, string>>;
}

/** A door's or landing gear's stored states, its stored state, and the state Finalize leaves it in. */
export interface StoredStates {
    kind: 'door' | 'gear';
    current: number;
    finalized: number;
    /** Each stored state below the kind's STATES_Count, ascending, and whether it has no faces (it draws nothing). */
    states: {
        state: number;
        empty: boolean;
    }[];
}
