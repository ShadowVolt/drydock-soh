// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

/** The options of a new door; each left out takes the value a new AuScDoor has (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11204-11208). */
export interface DoorOptions {
    /** The part's group name (Make Door keeps the group of the part it was made from). */
    group?: string;
    /** m_OpLoc1 and m_OpLoc2, the door's switch locations; (0, 0, 0) is none, as the game stores it
     * (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:11237-11240). */
    switch1?: Vec3;
    switch2?: Vec3;
    /**
     * m_Access, a DOOR_ACCESS value (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4482-4492): Automatic 0, Standard 1, Lift 2, Hull Lift 3, Hull 4,
     * Decor 5, Decor Automatic 6.
     */
    access?: number;
    /** m_StopName: the lift stop a lift door opens onto. A decor door (access 5 or 6) can't have one. */
    stop?: string;
    /** m_DoorBits (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4494-4499): InitLocked 0x01, RemoteSpacecraft 0x02, RemoteVehicle 0x04. */
    doorBits?: number;
}
