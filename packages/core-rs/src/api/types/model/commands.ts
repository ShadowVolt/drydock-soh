// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Vec3 } from '../format/binary';
import type { LandingOrientationName, OrbitOrientationName, StreamliningName, StructureName } from '../format/design-fields';
import type { BuildingProps, SpacecraftProps } from '../format/props';
import type { Command } from './document';

/** Where a station's operator is put (setOperatorPlace): a new place, a direction to face or 'screen', or both. */
export interface OperatorPlace {
    at?: Vec3;
    facing?: Vec3 | 'screen';
}

/** A face named by its part, its state (for a door, landing gear, lift or turret) and its index in that state's mesh. */
export interface FaceRef {
    part: number;
    state?: number;
    face: number;
}

export type DesignPropsPatch = Partial<Omit<SpacecraftProps, 'kind' | 'version'>> | Partial<Omit<BuildingProps, 'kind' | 'version'>>;

/**
 * Changes what the game's Spacecraft Design Properties dialog shows: the name (trimmed and checked as the dialog does,
 * designName), the description, the structure and streamlining (by the dialog's names or the game's numbers), and
 * through `props` any of the design's properties. A description in plain text is stored as the rich text the dialog
 * keeps (descriptionHtml), so its lines show as lines in the game; an HTML document is stored as it is; one with no
 * text ('' or an empty document) is stored as the dialog stores it, a null string. Values the design already has
 * change nothing: that includes a description's text as descriptionText reads it, so a game-written description sent
 * back unedited keeps its formatting, and a structure or streamlining the dialog can't show, resent as it is.
 */
export declare function setDesignProperties(patch: {
    name?: string | null;
    description?: string | null;
    structure?: StructureName | number;
    streamlining?: StreamliningName | number;
    landingOrientation?: LandingOrientationName | number;
    orbitOrientation?: OrbitOrientationName | number;
    props?: DesignPropsPatch;
}): Command;
