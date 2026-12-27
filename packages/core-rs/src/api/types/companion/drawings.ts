// SPDX-License-Identifier: MIT
// What a part was drawn with, as the companion keeps it (rust/src/companion/drawings.rs, outline.rs, body.rs): a hull's form from its cross-sections,
// and a body from its points, lines and areas. Feet.
import type { Mat4, Vec3 } from '../api';

/** One cross-section. Its corners are the form's, in their order. */
export interface FormSection {
    /** Its own among the form's. */
    readonly id: string;
    /** Where it is dragged to along the form's direction; the places say where its corners are, as one that leans or isn't quite flat has them. */
    readonly at: number;
    /**
     * Each corner in the form's own frame. Drawn along y a section is seen with x across and z up; along x with y across and z up; along z with x
     * across and y up. A half is mirrored across the frame's x = 0, or y = 0 along x.
     */
    readonly places: readonly Vec3[];
    /** A radius for each corner, 0 for a sharp one. */
    readonly radii: readonly number[];
}
/** A form as somebody draws it. */
export type HoleMode = 'follow' | 'custom';
export interface FormHole {
    readonly id: string;
    readonly mode: HoleMode;
    readonly thickness: number;
    readonly corners?: readonly string[];
    readonly half?: boolean;
    readonly sections?: readonly FormSection[];
}
export interface FormShape {
    /** Which way its sections stand one after the other, in its own frame. */
    readonly axis: 'x' | 'y' | 'z';
    /** From its own frame to the ship. */
    readonly frame: Mat4;
    /** The ids of the corners that all sections share, in order: each its own, never 'middle', and in a half without a '-' at the front, as its images have them so. */
    readonly corners: readonly string[];
    readonly half: boolean;
    /** Two or more, each at or after the one before. Two in one place are a step; one that goes back makes a dish. */
    readonly sections: readonly FormSection[];
    /** A curve through all sections that never bulges past two neighbors; else straight from one to the next. */
    readonly smooth: boolean;
    /** Which ends are closed. */
    readonly ends: 'both' | 'start' | 'end' | 'none';
    /** Optional inner holes running through the form. */
    readonly holes?: readonly FormHole[];
}
/** What was done to a form after it was drawn, played again after each change: cutPart, slicePart, addPlates into it, or the wrapper one of them came in. */
export interface FormStep {
    readonly op: string;
    /** In the drawing's own frame. */
    readonly args: readonly unknown[];
    /** Only on a cut that isn't made now, as it doesn't fit: how its walls were lit when it last was. It is made again as soon as it fits. */
    readonly notMade?: 'smooth' | 'flat';
}
export interface FormDrawing extends FormShape {
    readonly kind: 'form';
    readonly steps: readonly FormStep[];
    /**
     * What its faces were when a step of Drydock's own last made or cut them: the eleven numbers of the surface, as a body's print has them, then how many
     * triangles, how many of those are joined to another in one face, and the length of all their edges in feet. Left out: it was saved before there were any.
     */
    readonly print?: readonly number[];
}
/** What the places of a form's sections are when it is given: its corners, or where its rounded edge passes. */
export type PlacesOn = 'corners' | 'edge';

/** A point of a body. Ids count up over its points, lines, areas and steps together, and none is given twice. */
export interface BodyPoint {
    readonly id: number;
    /** In the body's own frame. */
    readonly at: Vec3;
    /** No line runs on through it. Left out: false. */
    readonly corner?: boolean;
}
/** A line between two points. */
export interface BodyLine {
    readonly id: number;
    readonly ends: readonly [number, number];
    /** Left out: it is curved. */
    readonly straight?: boolean;
    /** Left out: it is soft. */
    readonly hard?: boolean;
    /** The ways from its ends to their handles, set by hand. Left out: it finds them by itself. */
    readonly handles?: readonly [Vec3, Vec3];
    /** The handles are a tool's, which kept a curve beside a cut. They go when the line is pulled. Left out: false. */
    readonly held?: boolean;
    /** How many steps it is divided into. Left out: as many as its bend asks for. */
    readonly steps?: number;
}
/** An area between lines. */
export interface BodyArea {
    readonly id: number;
    /** Its points, counterclockwise from outside. */
    readonly ring: readonly number[];
    /** How far the four inner points of its patch are from where the rules put them: what a cut kept. */
    readonly inner?: readonly [Vec3, Vec3, Vec3, Vec3];
    /** Its two triangles part the other way. Left out: false. */
    readonly turned?: boolean;
}
/** A body as somebody shapes it. */
export interface BodyShape {
    /** From its own frame to the ship. */
    readonly frame: Mat4;
    readonly points: readonly BodyPoint[];
    readonly lines: readonly BodyLine[];
    readonly areas: readonly BodyArea[];
    /** New Lines Are Straight. */
    readonly plainLines: boolean;
    /** The next id to give. */
    readonly next: number;
    /** Optional parametric primitive recipe (Add shapes). Left out when edited by hand. */
    readonly primitive?: BodyPrimitive;
}
export type PrimitiveKind = 'box' | 'wedge' | 'cylinder' | 'cone' | 'sphere' | 'capsule' | 'torus';
export interface BodyPrimitive {
    readonly kind: PrimitiveKind;
    readonly sizeFt?: Vec3;
    readonly radiusFt?: number;
    readonly heightFt?: number;
    readonly ringRadiusFt?: number;
    readonly tubeRadiusFt?: number;
    readonly sides?: number | null;
    readonly axis?: 'x' | 'y' | 'z';
    readonly slope?: 'x+' | 'x-' | 'y+' | 'y-';
}
/** What was done to a body afterward, played again after each change, as a form's step is. */
export interface BodyStep {
    readonly id: number;
    readonly op: string;
    readonly args: readonly unknown[];
    /** The body it was cut with, open to change. Its frame leads to the frame of the body that was cut: cutShape gives it in the ship. */
    readonly cutter?: BodyDrawing;
}
export interface BodyDrawing extends BodyShape {
    readonly kind: 'body';
    readonly steps: readonly BodyStep[];
    /** What its faces were when they were made: eleven numbers, by which a later Drydock knows them again. Left out: it was saved before there were any, or is a cutter. */
    readonly print?: readonly number[];
}
export type Drawing = FormDrawing | BodyDrawing;

/** The companion's `drawings`. */
export interface Drawings {
    /** By part. Of linked copies one alone has the drawing, and it is all of theirs (drawingOf). */
    readonly parts: Readonly<Record<string, Drawing>>;
    /** What the user set with Stands On, by the part that stands: a form's id, or 'none'. The others stand on what they touch. */
    readonly standsOn?: Readonly<Record<string, number | 'none'>>;
}
