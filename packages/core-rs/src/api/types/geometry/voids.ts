// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * What a void is: a room void (72) or a lift's room void, a hull void (71), or an environment void (40). `'hull'` is
 * AuScHullVoid alone. The game's IsHullVoid is also true for environment voids (AuScEnvironmentVoid derives from
 * AuScHullVoid, OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:13916), so where the game asks IsHullVoid, pass HULL_VOID_KINDS.
 */
export type VoidKind = 'room' | 'hull' | 'environment';
