// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export type DoorMotion = {
    kind: 'slide';
    direction: 'left' | 'right' | 'up' | 'down';
    distanceFt: number;
} | {
    kind: 'swing';
    hinge: 'left' | 'right' | 'top' | 'bottom';
    angleDeg: number;
    opensTo: 'front' | 'back';
} | {
    kind: 'split';
    distanceFt?: number;
};
