// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Mat4 } from '../model/mat4';

/** A prop: its name, its frame (prop coordinates to library coordinates), its members by stable id ('m<n>') to the library's .SoH part id. */
export interface PropDef {
    readonly name: string;
    readonly frame: Mat4;
    readonly members: Readonly<Record<string, number>>;
}

/** The library key: its id (made once, by main), the never-decreasing counter for prop keys and stable ids, and its props by key ('prop-<n>'). */
export interface PropLibrary {
    readonly id: string;
    readonly next: number;
    readonly props: Readonly<Record<string, PropDef>>;
}
