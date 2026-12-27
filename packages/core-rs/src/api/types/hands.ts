// SPDX-License-Identifier: MIT
// What a hand takes hold of on a room, and what a pull of it makes (rust/src/interior/hands). Lengths are feet and turns degrees. Names that a file
// or an edit carries are the ones Rust reads; a new one goes into both.
import type { Vec2, Vec3 } from './api';
import type { RoomRef } from './interior';

/** What of a room is under the pointer. */
export type Held =
  | 'wall' | 'floor' | 'ceiling'
  /** The end wall of a hallway. */
  | 'end'
  /** Where a wall meets a floor or a ceiling, and the open edge of a ledge. */
  | 'edge'
  /** The line where a slope begins or ends. */
  | 'break'
  /** The upright edge beside a hallway's end. */
  | 'post'
  /** A side of an opening's rim. */
  | 'rim'
  /** The foot of an opening whose room's floor is more than 3 ft lower, or where people float. */
  | 'sill'
  /** The middle of a hallway's leg. */
  | 'middle'
  /** An end of a stretch picked on a wall. The page alone moves it: it changes `stretch`, and the next pull has it. */
  | 'stretch';

/** What a pull makes, or is told to make. */
export type As =
  /** 'raised': a part of the floor that lies higher, solid beneath. 'platform': a floor that stands in the room by itself, with a gravity of its own. */
  | 'bay' | 'hallway' | 'room' | 'ledge' | 'raised' | 'platform' | 'wall' | 'slope' | 'stairs' | 'tiers' | 'balcony' | 'height' | 'opening' | 'move' | 'longer' | 'bend' | 'twist' | 'closed';

/** Where the pointer is. */
export interface GrabAsk {
  /** A place in the ship, and the way back to the viewer from there. */
  readonly at: Vec3;
  readonly toward: Vec3;
  /** How near to an edge still takes the edge. */
  readonly nearFt: number;
  /** Of several rooms there, this one. */
  readonly room?: RoomRef;
  /** The wall is picked, so all of it is meant. */
  readonly whole?: boolean;
  /** This one thing of `room`, wherever the pointer is: how a pick is found again after a step. */
  readonly of?: string;
  /** The stretch of a wall that was set by its ends. */
  readonly stretch?: Vec2;
  /** The space that is meant: what one sees, which is the one when left out, or where people can be. */
  readonly space?: 'seen' | 'walked';
}

/** A thing of a room that can be pulled. pullRoom takes it back as it was given. */
export interface Grab {
  readonly held: Held;
  /** The room's key, or for one that Drydock doesn't keep yet the lowest id of its parts. */
  readonly room: RoomRef;
  /** What of it: 'p1.2' a wall, 'p1.floor', 'p1.2/floor' an edge, 'l3' a leg, 'start' or 'end', 'link-4.top', 'a7' an area of a body, 'hull' a wall of a model, by its place alone. */
  readonly of: string;
  readonly at: Vec3;
  /** Out of the room, and the up there. */
  readonly out: Vec3;
  readonly up: Vec3;
  /** From where to where along the thing it goes, in feet from its middle. */
  readonly stretch: Vec2;
  /** What turns white, in the ship. */
  readonly lines: readonly (readonly Vec3[])[];
  /** Drydock doesn't keep the room yet: the first pull takes it over, once the user said yes. */
  readonly found: boolean;
  /** The whole wall is meant, not a stretch of it. */
  readonly whole: boolean;
  /** Which of the room's two spaces it is of: the seen one when left out. */
  readonly space?: 'seen' | 'walked';
}

/** How far a thing was pulled. What is left out is none. */
export interface PullTo {
  /** In the ship. */
  readonly by?: Vec3;
  /** Of a hallway's end, about its way. */
  readonly turnDeg?: number;
  /** Of a hallway's middle: to the side, and up. */
  readonly bendDeg?: Vec2;
  /** What it is to be, where a pull can mean several. */
  readonly as?: As;
  /** On both sides of the ship, as twins. */
  readonly twin?: boolean;
  /** A hallway's ends stay closed where they meet a room. */
  readonly walled?: boolean;
  /** Where a platform comes of it: a walked space of the room that was made outside Drydock is made again, with the platform cut out of it. Without it such a pull is refused. */
  readonly walkedToo?: boolean;
}

/** What a pull will make, before it is let go. */
export interface PullMeans {
  readonly what: As;
  /** What one click could make of it instead. */
  readonly others: readonly As[];
  /** The length, or the turn in degrees, that stands at the pointer and can be typed. */
  readonly feet: number;
  /** The key of the room it will join. */
  readonly joins: string | null;
  /** Where a bend or a twist decides it: how many walked parts the room will have, and whether crew still go there. */
  readonly walked: { readonly parts: number; readonly crew: boolean } | null;
  /** Nothing comes of it here, in a sentence. The pull itself would refuse in the same words. */
  readonly why: string | null;
}

export interface DuplicateRoomsOptions {
  /** The copies follow each other from now on, in shape, light, looks and what stands in them. */
  readonly linked?: boolean;
}
