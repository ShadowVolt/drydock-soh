// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { CrewSpot } from './crew-spots';

export interface StationSet {
    /** The station, console or turret the set is built round. */
    station: number;
    /** What `station` is: a station or console, or a turret. A room's move can leave a turret's set where it is. */
    kind: 'station' | 'turret';
    /** The station first, then the other parts by ascending id, with the companion's adds and removes applied. */
    members: number[];
    /** What the rule gives, the station left out, by id, before the companion. */
    derived: number[];
    /** Parts the companion put in that the rule didn't, by id. */
    added: number[];
    /** Parts the rule gave that the companion took out, by id. */
    removed: number[];
    /** The station's operator, the console's seated user or the turret's gunner (not a medic's patient); null when it has none. */
    spot: CrewSpot | null;
}
