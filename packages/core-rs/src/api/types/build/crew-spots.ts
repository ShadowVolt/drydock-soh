// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/**
 * What a spot is: a station's operator, a console's seated user, a turret's gunner, a berth's sleeper, a post's
 * occupant (troop, citizen or livestock post), or the patient at a medic station or console.
 */
export type CrewSpotKind = 'operator' | 'console' | 'gunner' | 'berth' | 'post' | 'patient';

export interface CrewSpot {
    /** The part whose spot it is. */
    partId: number;
    kind: CrewSpotKind;
    /** Where the body's origin is: a seated body's hips, a standing one's feet (DaCreature::ConsolePoseOffset). */
    at: Vec3;
    /** The way the body faces, a unit vector. */
    facing: Vec3;
    /** The posture by its name (CHOICES); null when the stored value names none. */
    posture: string | null;
    /**
     * True when the body faces its screen because no other facing is stored: a station's operator (m_OperatorFacing
     * equal to m_Location, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:6371-6373), a medic station's patient, and a turret's gunner facing its gunner
     * screen. False for a console, berth or post, whose frame comes from the face alone, and for a medic console's patient.
     */
    facesScreen: boolean;
}
