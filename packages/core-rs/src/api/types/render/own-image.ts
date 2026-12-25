// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** What a part shows on its slot-0 faces instead of the palette, as the game's designer draws it (ownPicture). */
export interface OwnPicture {
    /**
     * 'picture:<file>' (a screen's type icon, a station's console bitmap, 'picture:ImperiumFlag.png' for every Empire
     * Flag), 'name:<the part's own text>' ('name:Spacecraft Name' and the like), 'icon:<PartTypeName>' for an icon part
     * drawn with Drydock's icons ('icon:ItemSpot+c_Hammer.png' for a spot holding a commodity) or 'sketch:<stored path>':
     * one key per picture or text.
     */
    readonly key: string;
    /** Self-illumination 1 on every face of the part: the screens and stations whose RenderTriangles set it (isBrightOwn), not the life-support screen. */
    readonly bright: boolean;
}

/** The picture's pixels as core samples it in the 'edit' look (ownTextureImage). */
export interface OwnTextureImage {
    readonly key: string;
    readonly w: number;
    readonly h: number;
    /** RGBA, top row first. */
    readonly px: Uint8Array;
    readonly wrapU: 'repeat' | 'clamp';
    readonly wrapV: 'repeat' | 'clamp';
    readonly mipmaps: boolean;
    /** What core's 'edit' look says of the picture, if anything. */
    readonly note?: string;
}
