// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';

export type SettingValue = number | boolean | string | Vec3;

export interface SettingSpec {
    name: string;
    /**
     * 'color' is [r, g, b] in 0..1 (stored as QColor u16s); 'angle' is degrees
     * (stored as its cosine); 'partRef' is a part id, 0 meaning none.
     */
    kind: 'int' | 'float' | 'bool' | 'string' | 'color' | 'angle' | 'partRef' | 'vec3';
    /** Names of the values 0, 1, 2, ... of an 'int' setting. */
    choices?: readonly string[];
    min?: number;
    max?: number;
}
