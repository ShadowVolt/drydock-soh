// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { PaintStack, Raster } from './surface-paint';
import type { LineNetwork, MarkEntry, OwnScreenStyle, SheetFrom, TrimRecipe } from './surface-sheets';
import type { TrimBands } from './surface-trim';
import type { FaceDetail, FaceOwn, PendingSeam, UvPin } from './surface-uv';

/** Where a texture's picture comes from: a file in the design's folder (a PNG, with the original beside it when that wasn't one), a library texture, a palette slot's stored image, or a stack of layers (surface-paint.ts). */
export type TextureSource = {
    readonly file: string;
    readonly original?: string;
} | {
    readonly library: number;
} | {
    readonly slot: number;
} | {
    readonly stack: string;
};

/** The part of its source file a texture's piece of a sheet holds: what its faces use, or all of it. */
export interface SourceCrop {
    /** The source file it was measured on: for any other file it says nothing. */
    readonly file: string;
    /** The whole picture's size in px. */
    readonly size: readonly [number, number];
    /** The part the piece holds: x, y, w, h in the picture's px, y down from the top. */
    readonly rect: readonly [number, number, number, number];
}

/** What a texture's source file held when Drydock last knew it: a file that holds something else now was changed since. */
export interface SourceHash {
    /** The file it is of: for any other file it says nothing. */
    readonly file: string;
    /** The SHA-256 of its bytes, as lower-case hex. */
    readonly sha256: string;
}

/** A part of a palette image of a prop library, or of another design parts were pasted from, and where it lies in a texture's picture. */
export interface LibraryPicture {
    /** The SHA-256 of the image's PNG as that design stores it, as lower-case hex. */
    readonly sha256: string;
    /** The whole image's size in px. */
    readonly size: readonly [number, number];
    /** The part of it: x, y, w, h in px, y down from the top. */
    readonly rect: readonly [number, number, number, number];
    /** Where that part starts in the texture's own picture, x and y in px. */
    readonly at: readonly [number, number];
    /** Its size there, when the picture was made smaller here to save room. */
    readonly to?: readonly [number, number];
    /** The size `at` and `to` are counted in, when a sheet painted in layers grew since: the part lies on that share of it, whatever its size is now. */
    readonly sheet?: readonly [number, number];
    /** Of a trim sheet: its strips as that design had them, less their looks. The faces that show the image were laid for these. */
    readonly strips?: TrimRecipe;
}

/** One texture of the list. */
export interface SurfaceTexture {
    /** 'tex-1', 'tex-2', ...: unique in the list; a new texture takes one above the highest. */
    readonly id: string;
    readonly name: string;
    readonly source: TextureSource;
    /** The depth it is stored at: 'auto' picks 1-bit for two tones and 8-bit otherwise (previewImage's defaultDepth). */
    readonly depth: 'auto' | 1 | 8 | 32;
    readonly dither: boolean;
    /** A Surface (it repeats across faces) or a Picture (laid once, aspect kept). */
    readonly repeats: boolean;
    /** Its palette slot and, on a shared sheet, its rectangle there: x, y, w, h in pixels. Null until faces use it. */
    readonly place: {
        readonly slot: number;
        readonly rect?: readonly [number, number, number, number];
    } | null;
    /**
     * The part of the source file its place shows: recorded for every piece of a sheet, a whole picture too, so one known
     * to be whole is told from one not known. Left out for a whole picture in a slot of its own, and by versions before
     * 2026-12-20, whose pieces are found in the source by their pixels (texture/source-crop.ts). It sits
     * beside the place, not in it: those versions refuse a place with a key they don't know, and keep one here.
     */
    readonly crop?: SourceCrop;
    /** The source file as Drydock last knew it: a host records it with a save (DesignDocument.savedPixels). Beside the source for crop's reason. Left out until then, and by versions before 2026-12-20. */
    readonly sourceHash?: SourceHash;
    /** The library pictures it holds, by which a prop placed again finds them, and a placed one's update and revert (build/pictures.rs). Left out when none is known. */
    readonly pictures?: readonly LibraryPicture[];
    /** The library sheet it came as, for Update Props. */
    readonly from?: SheetFrom;
    /** The strips and pieces marked on a finished picture. A sheet that Drydock draws has its strips in its layers' recipe, which goes before these. */
    readonly trim?: TrimBands;
    /** The ids of the game's library textures its picture was made from: the companion's file then carries the notice of their license. */
    readonly gameTextures?: readonly number[];
    /** Set when its source file couldn't be read, so the stored image stands in. */
    readonly noSource?: true;
    /** Keys this version doesn't know, kept as read and written back. Never applied. */
    readonly extra?: Readonly<Record<string, unknown>>;
}

/** A part's overlay mark: it follows the hull under it, or never does. */
export type OverlayMode = 'follow' | 'never';

export interface SurfaceEntry {
    readonly textures: readonly SurfaceTexture[];
    /** Slots Pack and the automatic repack never move. */
    readonly pins: readonly number[];
    /** The repeat size in feet the Surface workspace last sent, or null. */
    readonly repeatSize: number | null;
    /** Seams marked or cleared by hand, waiting for the next unwrap of their faces (surface-uv.ts). Left out when none. */
    readonly seams?: readonly PendingSeam[];
    /** Corners pinned in UV, which an unwrap never moves (surface-uv.ts). Left out when none. */
    readonly uvPins?: readonly UvPin[];
    /** Faces with a Detail weight other than Normal, by their corners (surface-uv.ts). Left out when none. */
    readonly detail?: readonly FaceDetail[];
    /** Faces that keep texels of their own, never shared with a mirror image (surface-uv.ts). Left out when none. */
    readonly ownTexels?: readonly FaceOwn[];
    /**
     * Parts marked by hand as overlays ('follow': they move with the hull under them in every edit that moves it) or never
     * to follow ('never'), by part id (build/hull/overlay-follow.ts). Left out when none.
     */
    readonly overlays?: Readonly<Record<string, OverlayMode>>;
    /**
     * New source images an edit made (a keep-look unwrap or pack), by file in the textures folder ('textures/x-relaid-1.png'):
     * the PNG as base64. A host writes each on save and then drops it (DesignDocument.dropSavedSources); never written to
     * the companion file. Left out when none.
     */
    readonly unsaved?: Readonly<Record<string, string>>;
    /** The paint stacks by id ('stack-1', ...): what the textures with a { stack } source are painted in (surface-paint.ts). Left out when none. */
    readonly stacks?: Readonly<Record<string, PaintStack>>;
    /** The design colors by name, each channel 0 to 255. Left out when none. */
    readonly colors?: Readonly<Record<string, readonly [number, number, number]>>;
    /** The stacks' pixels by layer file. In memory only: a host loads and saves them, and writeSurface never writes them. Left out when none. */
    readonly pixels?: Readonly<Record<string, Raster>>;
    // Sheets (surface-sheets.ts). Each is left out when there is none.
    /** By Decal part's id: lettering and pictures on the hull. */
    readonly marks?: Readonly<Record<string, MarkEntry>>;
    /** By Decal part's id: the panel lines it is. */
    readonly lines?: Readonly<Record<string, LineNetwork>>;
    /** By name: the user's own screen styles. */
    readonly screenStyles?: Readonly<Record<string, OwnScreenStyle>>;
    /** By texture's id: the pictures another program put in the ship since the last save, for takeOutside to ask about; not to be read. Left out when none. */
    readonly shown?: Readonly<Record<string, string>>;
    /** What the last bake of room light changed, by part id, for Clear and for baking again; `corners` is packed, to hand on and never to read. `dimmed`: the rooms it set to Dim, with the light each had. Left out when none. */
    readonly bakedLight?: {
        readonly parts: Readonly<Record<string, readonly { readonly state?: number; readonly turned?: boolean; readonly corners: string }[]>>;
        readonly dimmed: readonly { readonly room?: string; readonly part?: number; readonly group: string; readonly light: 'Bright' | 'Dim' | 'Dark' }[];
    };
}
