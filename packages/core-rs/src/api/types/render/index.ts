// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Problem } from '../checks/problem';
import type { Vec3 } from '../format/binary';
import type { DesignState } from '../geometry/state';
import type { CustomView, ViewName } from './cameras';
import type { EffectState } from './effect-clock';
import type { Alert, ShipState } from './game';
import type { IconParts } from './icon-parts';
import type { Look } from './lighting';
import type { EmpireOptions } from './own-textures';
import type { DoorsShown } from './scene';
import type { ThemeColors } from './theme';

export type Overlay = 'voids' | 'paths' | 'problems' | 'sketches';

export interface RenderOptions {
    /**
     * A named orthographic view (default three-quarter), or a camera of your own: { eye, target, up? } with fovDeg (the
     * vertical field of view, 1 to 170, default 70) for a perspective one, or orthoHeight (feet from the picture's bottom
     * to its top) for an orthographic one centred on the target.
     */
    view?: ViewName | CustomView;
    /** Width and height in pixels (default 768; a contact sheet's tiles default to 512). */
    size?: number;
    /** Cut the design in half along the view: everything nearer than its middle (or a camera's target) is removed. */
    cutaway?: boolean;
    overlays?: Overlay[];
    /** Part ids drawn in orange, outlined, and seen through whatever hides them. */
    highlight?: number[];
    /** The caption, a scale bar, the overlay legend and marker numbers (default true). */
    labels?: boolean;
    /**
     * The state doors and landing gear are drawn in. Default: each as stored, but in the Preview the landing gear is
     * extended, as a ship starts (DaSc::SetDesign,
     * OpenShoresMain@5972fc2 src/lib/atom/entities/vehicles/dasc.cpp:13655-13661).
     */
    state?: DesignState;
    /**
     * Single doors' states, by part id, whatever `state` says of the rest: 'open', 'closed', or an AuScDoor state from 0
     * (closed) through 1 to 9 (10% to 90% open) and 10 (open) to 14: { 8710: 'open' } opens that hatch alone.
     */
    doors?: DoorsShown;
    /**
     * The problems the problems overlay marks, numbered by their place in this list from 1: pass checkDesign(d).problems
     * when you already have it. Default: checkDesign(d).problems, run once per design.
     */
    problems?: readonly Problem[];
    /**
     * 'full' (the default): textures, paint, glow, self-illumination and surface effects per pixel, as the game draws
     * them in `look`. 'flat': each triangle in one colour, its texture's average with its paint over it, under one fixed
     * light, with a little depth fog.
     */
    textures?: 'full' | 'flat';
    /**
     * How surface effects show (render/effect-clock.ts): 'live' (the default) as the game's designer shows them, the FTL
     * drives, the maneuver drive and transporter pads at Low on odd seconds; 'low' or 'high' holding one; 'off' none.
     */
    effects?: EffectState;
    /**
     * The moment on the game's clock the effects are drawn at, in seconds (0 or more): which of the six frames a second
     * shows, the random frames drawn with dice seeded by the whole second, so the same time always draws the same
     * picture. Left out: the clock's start, every effect's first frame.
     */
    effectTime?: number;
    /**
     * Which of the game's drawings to show. 'preview' (the default): the designer's Preview, a powered ship with nobody
     * aboard, its rooms lit, lights on and drive idling, under the designer's three suns (no star). 'edit': the plain edit
     * view: no room light, every effect shown, the part's own placeholder texts, back faces tinted. 'flight': as 'preview'
     * with the lights off and one sun (which suns there are depends on the place). In the Preview the ship's own exterior
     * light is on too: everything but its rooms and lifts (and, from aboard, its windows and doors) is lit by it, from the
     * design's Light Bulb or else from its origin. 'form' isn't the game's: the parts the Preview shows in one gray, lit by a
     * light that goes with the camera, with dark lines where they bend.
     */
    look?: Look;
    /**
     * Rooms lit by their own lights, and windows glowing with them (default true; always false in the edit view). A cutaway
     * is for inspecting instead: unless this is given, its rooms and what is in them are lit by a lamp at the eye, their
     * darkest colours lifted, so a dark cockpit can be read. That is not how the game lights them: true shows its room
     * light, false the light from outside.
     */
    roomLight?: boolean;
    /** Light worked out at each pixel from interpolated normals (the current client's option) rather than at each corner (default false). */
    perPixelLighting?: boolean;
    /**
     * The empire's theme colours, for faces painted in them (default: the game designer's, DEFAULT_THEME: blue, near black
     * and gold; a ship in game shows its empire's instead, and the notes say so).
     */
    themeColors?: ThemeColors;
    /**
     * The empire whose name, flag and engine glow the ship shows; what isn't given is a neutral placeholder, no empire's.
     * 'single-user': the one the game's single-user designer makes (AuApp::InitDesignerMode,
     * OpenShoresMain@5972fc2 src/lib/client/core/auapp.cpp:909-915),
     * so what its Preview shows. It is the game developer's own empire, name and emblem included, so think before
     * publishing a render of it. Its flag is the ImperiumFlag.png InitDesignerMode names, bundled with the core; its name
     * is read from a game source tree (findTextureLibrary), never shipped, and is the placeholder's when not found, as the
     * notes say; its theme colours are the tree's, else the designer's (DEFAULT_THEME). themeColors go over its colours.
     */
    empire?: EmpireOptions | 'single-user';
    /**
     * Each Sketch part's image, by part id: the bytes of the file its sketchPath names, read by the caller under its own
     * file rules (core reads no path a part names). Drawn in the 'edit' look on the part's first-slot faces, as the game's
     * designer draws it; a PNG or BMP within the decode limits. A Sketch without one, or with one that doesn't decode,
     * shows its plain faces, and the notes say why.
     */
    sketchImages?: ReadonlyMap<number, Uint8Array>;
    /**
     * Why a Sketch part's image isn't in sketchImages, by part id, as the caller's own file check found it
     * (sketchMissWhy gives the words): the note names it instead of saying only that no image was given.
     */
    sketchMisses?: ReadonlyMap<number, string>;
    /**
     * Which pictures icon parts (berths, posts, spots and the rest: ICON_PART_TYPES) show in the 'edit' look: 'drydock'
     * (the default), Drydock's own icons, a spot's commodity as a badge on its icon; or 'game', the pictures the game's
     * designer shows. A runway (SpaceVehicleLandingSystem) shows the game's runway picture with either. Other looks draw no
     * icon parts.
     */
    iconParts?: IconParts;
    /** Silhouette and crease lines, which the game doesn't draw (default true). */
    outlines?: boolean;
    /**
     * 'light' (the default), or 'dark': nearly black, as space is, against which engine glow and glass read as in the
     * game. Glows are light added, so against 'light' they show only on the ship.
     */
    background?: 'light' | 'dark';
    /**
     * Reference pictures drawn in the scene, each a flat picture: centred on `origin`, its right along `u` and its up
     * along `v` (unit and square, as seen from its front), `widthFt` wide and as tall as its picture's aspect makes it, at
     * `opacity` (0 to 1). Drawn unlit, from both sides (mirrored from behind, as a picture on glass), hidden where the
     * ship is in front of it, and never counted in the framing. A cutaway cuts them as it cuts the ship. Default none.
     */
    references?: readonly RenderReference[];
    /**
     * The sketches' strokes, each a list of points in world feet (sketchStrokesWorld), drawn as lines over the ship when
     * overlays holds 'sketches', fainter where the ship is in front of them. Never counted in the framing. Default none.
     */
    sketches?: readonly (readonly Vec3[])[];
    /**
     * Part ids left out: not drawn, not framed and not described, as if the design didn't hold them (the parts the user
     * hid, for a render of what they see). The problems overlay still marks the check of the whole design. Default none.
     */
    leaveOut?: readonly number[];
    /**
     * How the surfaces are drawn, as the app's view can show them: 'solid' (the default), 'wireframe' (each part's face
     * outlines as lines, no fill: the parts behind show through), or 'faceOrientation' (the back of every face, the side
     * the game culls, drawn red over the picture where nothing nearer hides it, so a face built inside out shows).
     */
    display?: 'solid' | 'wireframe' | 'faceOrientation';
    /**
     * Clip planes, each kept side the points p with normal·p ≤ offset (feet; the normal need not be unit): only what lies
     * on the kept side of every plane is drawn, the ship, its back faces and the reference pictures cut as a cutaway cuts
     * them. The app's floor view and height cut. The framing and the overlays are
     * the whole design's. Default none.
     */
    clip?: readonly RenderClip[];
    /**
     * The furniture the game draws in a ship and its designer doesn't: a table and four chairs at every Game Table in a
     * room, a seat and a screen at every old-style console (default false). Like the three options below, only in the
     * 'preview' and 'flight' looks with textures 'full'; the notes say when it shows nothing.
     */
    models?: boolean;
    /**
     * What the ship's alert screens show, its mission screens and consoles with it, as for somebody aboard. The alert the
     * hull's damage gives stands over a lesser one asked for. Left out, with no damage: the screens of a ship at rest.
     */
    alert?: Alert;
    /**
     * The state the hull is in: what its surface effects show, the engines' glow and streaks, and the shield bubble. Not
     * `state`, which is the doors' and gear's. Streaks and the bubble are light added, so against the 'light' background
     * they show only on the ship; they are never counted in the framing. Left out: the idling ship of the Preview.
     */
    shipState?: ShipState;
    /**
     * The share of the hull that is lost, from 0 to 1: which frame of damage the faces with the hull effect show, and what
     * the screens say. Left out, 0.5 in the state 'damaged' and 0 in any other. Without shipState, the state is 'damaged'.
     */
    damage?: number;
    /** Part ids each drawn in a colour of its own, in this order (blue, yellow, green, ...), with the light on them kept. The description names the colours. */
    colorParts?: readonly number[];
    /** Part ids drawn alone, and framed; the others, but for those `leaveOut` takes, are faint outlines. */
    only?: readonly number[];
    /** Part ids outlined in orange with their numbers, seen through whatever hides them, their own surface left as it is. */
    mark?: readonly number[];
    /** Lines in the same orange, each a list of points in feet, fainter where the ship is in front of them. */
    markLines?: readonly (readonly Vec3[])[];
    /** Marks in feet along the edges of a picture without perspective, in the ship's own numbers along an axis (default false; not on a contact sheet). */
    ruler?: boolean;
}

/** A clip plane for a render (RenderOptions.clip): the points p with normal·p ≤ offset are kept. */
export interface RenderClip {
    normal: Vec3;
    offset: number;
}

/** A reference picture for a render (RenderOptions.references). */
export interface RenderReference {
    png: Uint8Array;
    origin: Vec3;
    u: Vec3;
    v: Vec3;
    widthFt: number;
    opacity: number;
    /** What the description calls it ('ref-1'); 'picture 1' and so on, by place in the list, when left out. */
    name?: string;
}
