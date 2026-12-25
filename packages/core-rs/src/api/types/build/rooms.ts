// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export interface RoomOptions {
    /** The room's group name, which its void shares. Default: "Room N", N the room's part id (or the next free name). */
    name?: string;
    /**
     * The room's light when the ship starts, its Room part's m_InitLight: 'Bright' (the game's default, AuScRoom's
     * constructor, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10021-10024), 'Dim' or 'Dark' (INTERIOR_LIGHT, OpenShoresMain@5972fc2 src/lib/util/audef.h:428-434). The game
     * seeds each room void name's light from the Room part of that group (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13663-13672;
     * AuScParts::RoomLight, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:6067-6083) and lights the room with a fixed ambient from it,
     * with the ship powered (DaSc::InteriorAmbientLight, OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6455-6492): Bright 0.7 of the daylight tube colour, Dim 0.2 of the
     * cool white tube, Dark 12/256 (OpenShoresMain@5972fc2 src/lib/graphics/augllight.h:165-169, 195-204; colours OpenShoresMain@5972fc2 src/lib/graphics/augllight.cpp:61-71). The
     * ambient comes from above, ship +z (OpenShoresMain@5972fc2 src/lib/graphics/resources/shaders/H_SunLight.glsl:369-370;
     * OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17625): floors get all of it, walls
     * half and ceilings none. The crew's light switch changes it in play.
     */
    light?: 'Bright' | 'Dim' | 'Dark';
    /** The same as `light`, any case; the older name, kept. Given with `light`, the two must agree. */
    lighting?: string;
    /**
     * Whether the suns reach the room, m_IsSunlit: true is the game's default (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:10024). A room that isn't
     * sunlit is drawn with the suns switched off (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3366-3397, 13208-13250); a sunlit
     * one keeps them and adds 0.85 of the outside's ambient (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:6494-6509). With shadows off (the default) sunlight reaches a sunlit room
     * through the hull.
     */
    sunlit?: boolean;
    /**
     * 'none': no visible walls, floor or ceiling, for a room whose look comes from kit pieces (Mesh parts in its group).
     * The room void is the same as a walled room's. The Room part is a single small triangle on the room's floor, facing
     * down: from inside the room its back is turned, and the game culls back faces (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17752-17759).
     * It is there to carry the light: the game draws Mesh parts with the room's light only when a Room part shares their
     * group (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3347-3361). Every Mesh part is also drawn with the hull in the outside light
     * (OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:3402-3407, 17651, 17697-17703; that branch has no group test), so a room's Mesh parts
     * are drawn twice; the room-lit copy is drawn first and wins the GL_LESS depth test (restored at
     * OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:17762), and without a Room part only the hull copy is left. Sight between rooms: Room
     * walls block it (AuScMeshBase::Sight, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9348-9356) and Mesh parts don't
     * (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:9507-9518), so such a room no longer blocks sight, lines of fire included, to the next
     * room; a barrier box along the wall does (AuScBarrier::Sight, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:25377-25385). Walking is
     * unaffected, as the hull is solid between voids (IsPathBlocked, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.cpp:4831-4872). generateRoomVoid can't rebuild such a room's void, as it has no walls to
     * build it from.
     */
    walls?: 'none';
    /** The void's gravity: 'Natural' (the game's default), 'Artificial' or 'Zero' (GRAVITY). */
    gravity?: string;
}
