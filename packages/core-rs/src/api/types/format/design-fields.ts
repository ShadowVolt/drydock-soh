// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/**
 * The structures the dialog offers (OpenShoresMain@5972fc2 src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:67-71), with the game's numbers (SPACECRAFT_STRUCTURE,
 * OpenShoresMain@5972fc2 src/lib/util/audef.h:729-737). The others are SC_Hull 0, a powerless hull, and SC_Deprecated 3: the dialog finds no entry
 * for them, so its Structure box is empty and its Ok button stays off until one is picked (EnableControls,
 * OpenShoresMain@5972fc2 src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:826-834), and the design analysis calls the design INVALID (lib/data/designs/auscreport.cpp:
 * 1741-1755).
 */
export declare const SPACECRAFT_STRUCTURES: Readonly<{
    Starship: 1;
    Spaceship: 2;
    Station: 4;
}>;

/**
 * The streamlining the dialog offers, by the names it shows (StreamlineName, OpenShoresMain@5972fc2 src/lib/util/audef.h:2137-2151; STREAMLINE,
 * OpenShoresMain@5972fc2 src/lib/util/audef.h:719-727). It leaves out SLINE_Subterranean 4 (OpenShoresMain@5972fc2 src/lib/designer/spacecraft/workflow/auscdesignprops.cpp:95-97).
 */
export declare const STREAMLINING: Readonly<{
    Unstreamlined: 0;
    Atmospheric: 1;
    'Sea Surface': 2;
    Submersible: 3;
}>;

export type StructureName = keyof typeof SPACECRAFT_STRUCTURES;

export type StreamliningName = keyof typeof STREAMLINING;

export type LandingOrientationName = 'Belly' | 'Tail';

export type OrbitOrientationName = 'Random' | 'Upright' | 'Upside Down' | 'Nose Down' | 'Tail Down' | 'Port Side Down' | 'Starboard Side Down';

/** The fields as the dialog shows them; a value it can't show comes back as its number. The orientations are null in a design of a version that stores none. */
export interface DesignFields {
    name: string;
    description: string;
    structure: StructureName | number;
    streamlining: StreamliningName | number;
    landingOrientation: LandingOrientationName | number | null;
    orbitOrientation: OrbitOrientationName | number | null;
}
