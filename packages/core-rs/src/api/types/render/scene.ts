// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** AuScDoor::STATES (OpenShoresMain@5972fc2 src/lib/data/designs/auscparts.h:4501-4518) by the two names a picture is asked for; LockedOpen, the last, is 14. */
export type DoorsShown = Readonly<Record<string, 'open' | 'closed' | number>>;
