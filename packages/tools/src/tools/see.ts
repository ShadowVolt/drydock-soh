// SPDX-License-Identifier: MIT
// The tool that shows the open design: one named view, or several tiled in a contact sheet, as a PNG with the core's
// text description of it for a reader that can't see the picture; or the user's own view, from their design tab's camera. Here is the way in: the fields, what goes with what, and the plain render.
// A section, a join, parts in colors, kept cameras and before and after have files of their own in see/.
import { committedDesign, contactSheetWithDescription, MAX_IMAGE_PIXELS, pngSize, renderWithDescription, sketchMissWhy, sketchShown, sketchStrokesWorld, VIEW_NAMES, type CustomView, type RenderOptions, type Vec3, type ViewName } from '@drydock-soh/core/api';
import type { Session, WindowView } from '../session';
import { HIDDEN, questions } from '../questions';
import { readPlanePicture } from './references';
import { FileRefused } from '../files';
import { readSketch } from '../sketch-files';
import { hashOf } from '../layer-files';
import { basename, normalize, relative, resolve } from 'node:path';
import { objectSchema, readInput, ToolRefused, type ToolDef, type ToolResult } from '../tool';
import { beforeAfter } from './see/before-after';
import { cameraNamed } from './see/cameras';
import { JOIN_SCHEMA, joinArgs, joinView } from './see/join-view';
import { partLooks } from './see/part-looks';
import { SECTION_SCHEMA, sectionArgs, sectionView } from './see/section-view';

const NL = '\n';
const LOOKS = ['preview', 'edit', 'flight', 'form'] as const;
const EFFECT_STATES = ['live', 'off', 'low', 'high'] as const;
const ALERTS = ['green', 'yellow', 'red'] as const;
const SHIP_STATES = ['rest', 'flight', 'warp', 'wormhole+', 'wormhole-', 'wormhole0', 'damaged', 'shields'] as const;
const GEAR_STATES = ['stored', 'extended', 'retracted'] as const;
type LookChoice = (typeof LOOKS)[number];
type GearStateChoice = (typeof GEAR_STATES)[number];
/** The display modes Claude can draw, by the tool's names, and core's for each. X-Ray isn't one: a render sees every part. */
const DISPLAYS = { solid: 'solid', wireframe: 'wireframe', face_orientation: 'faceOrientation' } as const;
type DisplayChoice = keyof typeof DISPLAYS;
const CAMERA_SCHEMA = {
  type: 'object',
  properties: {
    eye: { type: 'array', items: { type: 'number' }, description: 'where the camera is, [x, y, z] in feet' },
    target: { type: 'array', items: { type: 'number' }, description: 'the point it looks at, [x, y, z] in feet' },
    up: { type: 'array', items: { type: 'number' }, description: 'the direction that is up on the picture; [0, 0, 1] when left out' },
    fovDeg: { type: 'number', description: 'the vertical field of view in degrees, 1 to 170; 70 when left out' },
    orthoHeight: { type: 'number', description: "an orthographic view instead: the feet seen from the picture's bottom to its top, centered on the target" },
  },
  required: ['eye', 'target'],
  additionalProperties: false,
} as const;
const FIELDS = {
  view: { type: 'string', description: `one view: ${VIEW_NAMES.join(', ')}; three-quarter when left out; 'window' for the camera of the user's design tab, with their selection highlighted (in the app)` },
  views: { type: 'array', items: { type: 'string' }, description: 'several views, drawn together in one contact sheet at one scale; not with view' },
  camera: { type: 'object', schema: CAMERA_SCHEMA, description: 'a camera of your own in place of a named view: { eye, target, up?, fovDeg?, orthoHeight? } in feet; not with view or views' },
  look: { type: 'string', schema: { type: 'string', enum: LOOKS }, description: "how it is lit: 'preview' (the designer's Preview, the default), 'edit', 'flight' (as the game draws it under way), or 'form' (one gray, light that goes with the camera, dark lines at bends: for judging a shape, undersides too)" },
  size: { type: 'integer', description: "the picture's width and height in pixels (768 when left out; 512 for each tile of a sheet)" },
  cutaway: { type: 'boolean', description: 'cut the design in half along the view, to see inside; not with cut_height' },
  cut_height: { type: 'number', description: 'a height in feet: everything above it is cut away, as the app\'s height cut shows it; not with cutaway' },
  overlays: { type: 'array', items: { type: 'string', enum: ['voids', 'paths', 'problems'] }, description: "what to draw over it: 'voids', 'paths', 'problems' (marks the check's problems with numbers the description lists)" },
  highlight: { type: 'array', items: { type: 'integer' }, description: 'part ids to draw in orange, seen through whatever hides them' },
  color_parts: { type: 'array', items: { type: 'integer' }, description: 'part ids to draw each in a color of its own; the text names the colors' },
  only: { type: 'array', items: { type: 'integer' }, description: 'part ids to draw alone, the others as faint outlines' },
  ruler: { type: 'boolean', description: 'true for marks in feet along the edges, the ship\'s own numbers in a view along an axis; not with views' },
  camera_name: { type: 'string', description: 'with view or camera, keeps that camera under this name until the session ends; alone, draws from the one kept' },
  before_after: { type: 'boolean', description: 'true to draw the ship before the last change beside the ship now, from one camera; not with views' },
  join: { type: 'object', schema: JOIN_SCHEMA, description: 'where two parts meet, close from both sides, in two colors: { parts: [12, 14], at?, height_ft? }, at a point near the spot; height_ft is how many feet high each picture is, 1 to 5000, for a wider look; goes with look, size and save alone' },
  section: { type: 'object', schema: SECTION_SCHEMA, description: "the ship sliced, in place of a view: { x }, { y } or { z } in feet, or { point, normal }; parts: these ids only; numbers: the outlines as points too; reference: a reference picture's id, its outline drawn in. Goes with size and save alone" },
  references: { type: 'boolean', description: 'true to draw the shown reference pictures in the scene (list_references lists them); false when left out' },
  sketches: { type: 'boolean', description: 'true to draw the shown sketches as lines over the design (list_sketches lists them); false when left out' },
  as_user: { type: 'boolean', description: "true to draw what the user sees: the parts hidden with the game's designer flag (hide_or_lock_parts) are left out, and while the user's tab is in local view, the parts outside it; with view: 'window', drawn in the tab's display mode (As in Game too, with its ship state) and cut as the tab's view is cut (its floor view, height cut and clipping box) too. false when left out: every part is drawn" },
  icon_parts: { type: 'string', schema: { type: 'string', enum: ['drydock', 'game'] }, description: "with look 'edit', the pictures icon parts (berths, posts, spots and the like) show: 'drydock', Drydock's own icons, or 'game', the game designer's pictures; when left out, the user's setting in the app, else 'drydock'" },
  display: { type: 'string', schema: { type: 'string', enum: Object.keys(DISPLAYS) }, description: "how the surfaces are drawn: 'solid' (the default), 'wireframe' (face outlines only, no fill), or 'face_orientation' (back faces, which the game doesn't draw, in red: finds faces built inside out)" },
  effects: { type: 'string', schema: { type: 'string', enum: EFFECT_STATES }, description: "how surface effects show: 'live' (the default, as the game's designer shows them: FTL drives, the maneuver drive and transporter pads at Low on odd seconds), 'low', 'high' or 'off'" },
  effect_time: { type: 'number', description: "the moment on the game's clock to draw the effects at, in seconds (0 or more): six frames a second, the random ones repeatable for the same time; left out, every effect's first frame" },
  models: { type: 'boolean', description: "true to draw the furniture the game adds in a room and its designer doesn't show: a table and four chairs at each GameTable, a seat and a screen at each old-style console; false when left out" },
  alert: { type: 'string', schema: { type: 'string', enum: ALERTS }, description: 'the alert the ship\'s screens show, as for somebody aboard; heavy damage raises it' },
  ship_state: { type: 'string', schema: { type: 'string', enum: SHIP_STATES }, description: "the state the ship is in: 'rest' (parked), 'flight' (engine streaks), 'warp', a wormhole of each polarity ('wormhole+', 'wormhole-', 'wormhole0'), 'damaged', or 'shields' (the shield bubble, twice the ship's size: give a camera far enough back to see it whole). Drawn on a dark background, as the glows need one. Faces show it by their surface effects; when left out, the Preview's idling ship" },
  gear_state: { type: 'string', schema: { type: 'string', enum: GEAR_STATES }, description: "landing gear state to draw: 'stored' (the default, honors each part's state from set_door_or_gear_state), 'extended', or 'retracted'" },
  damage: { type: 'number', description: "the share of the hull that is lost, 0 to 1: the damage its faces with the hull effect show, and what the screens say; half when ship_state is 'damaged' and this is left out" },
  save: { type: 'string', description: "a .png file to write the picture to as well, like 'renders/top.png' in the design's folder; a file that is there is written over only if this session saved it" },
  show: { type: 'boolean', description: 'false, with save: the picture is only saved and not sent back' },
} as const;

/** The pictures each session wrote: where, and the hash of what it left there. */
const ownPictures = new WeakMap<Session, { readonly path: string; sha256: string }[]>();

/** The folders of a design's own pictures and paint. */
const KEPT_FOLDERS = /^(references|textures)[. ]*$/i;

/**
 * Where `save` puts the picture, and whether nothing is there yet. Refused when it can't go there: only a picture this session wrote, unchanged since, is written over, and nothing goes into
 * the folders of the design's reference pictures and textures, as no undo brings a file back.
 */
async function savePlace(s: Session, path: string): Promise<{ readonly at: string; readonly isNew: boolean }> {
  if (!/\.png$/i.test(path)) throw new ToolRefused(`render_view: save is the name of a .png file, not ${path}`);
  let at: string;
  try {
    at = s.files.full?.(path) ?? path;
  } catch (e) {
    throw new ToolRefused(`render_view: ${(e as Error).message}`);
  }
  const folders = (s.projectRoot === null ? normalize(path) : relative(resolve(s.projectRoot), at)).split(/[\\/]/).slice(0, -1);
  if (folders.some((f) => KEPT_FOLDERS.test(f))) throw new ToolRefused(`render_view: save can't write into the references or textures folder, which hold the design's own pictures; take another folder, like 'renders/${basename(path)}'`);
  let old: Uint8Array;
  try {
    s.files.check(at);
    old = await s.files.read(at);
  } catch (e) {
    if (e instanceof FileRefused && e.missing) return { at, isNew: true };
    throw new ToolRefused(`render_view: ${(e as Error).message}`);
  }
  const own = ownPictures.get(s)?.find((p) => s.files.sameFile(p.path, at));
  if (own?.sha256 !== hashOf(old)) throw new ToolRefused(`render_view: there is a file ${at} already, and it isn't a picture saved in this session; give save another name`);
  return { at, isNew: false };
}

/** Writes the picture where savePlace lets it go, asked again now as drawing took time: its full path, and whether one saved before was there. */
async function savePicture(s: Session, path: string, png: Uint8Array): Promise<{ readonly at: string; readonly over: boolean }> {
  const { at, isNew } = await savePlace(s, path);
  if (!isNew) await s.files.write(at, png, { whole: true });
  else if (!(await s.files.writeNew(at, png))) throw new ToolRefused(`render_view: there is a file ${at} already; give save another name`);
  const own = ownPictures.get(s) ?? [];
  ownPictures.set(s, [...own.filter((p) => !s.files.sameFile(p.path, at)), { path: at, sha256: hashOf(png) }]);
  return { at, over: !isNew };
}

/** Refuses the fields of `f` that don't go with `field`, which draws a picture of its own kind. */
function goesWith(field: string, f: Readonly<Record<string, unknown>>, others: readonly string[]): void {
  const odd = Object.keys(f).find((k) => f[k] !== undefined && k !== field && !others.includes(k));
  if (odd !== undefined) throw new ToolRefused(`render_view: ${field} goes with ${others.join(', ')} alone, not with ${odd}`);
}

function viewName(v: unknown): ViewName {
  if (v === 'window') throw new ToolRefused("render_view: 'window' can't be one of views; draw it on its own with view: 'window'");
  if (typeof v !== 'string' || !(VIEW_NAMES as readonly string[]).includes(v)) {
    throw new ToolRefused(`render_view: there is no view ${typeof v === 'string' ? `"${v}"` : String(v)}; the views are ${VIEW_NAMES.join(', ')}`);
  }
  return v as ViewName;
}

/** A camera being read, its fields still to be set. */
type Camera = { -readonly [K in keyof CustomView]: CustomView[K] };

/** A point given as three finite numbers, or a refusal naming the camera's field. */
function point(v: unknown, field: string): Vec3 {
  if (!Array.isArray(v) || v.length !== 3 || !v.every((x) => typeof x === 'number' && Number.isFinite(x))) {
    throw new ToolRefused(`render_view: camera.${field} must be three numbers, [x, y, z] in feet`);
  }
  return [v[0], v[1], v[2]];
}

/** The camera field read: eye and target, and up, fovDeg and orthoHeight when given (the core checks their ranges). */
function cameraOf(c: Record<string, unknown>): CustomView {
  for (const k of Object.keys(c)) {
    if (!['eye', 'target', 'up', 'fovDeg', 'orthoHeight'].includes(k)) throw new ToolRefused(`render_view: camera has no field "${k}"; its fields are eye, target, up, fovDeg, orthoHeight`);
  }
  const out: Camera = { eye: point(c.eye, 'eye'), target: point(c.target, 'target') };
  if (c.up != null) out.up = point(c.up, 'up');
  for (const k of ['fovDeg', 'orthoHeight'] as const) {
    const v = c[k];
    if (v == null) continue;
    if (typeof v !== 'number' || !Number.isFinite(v)) throw new ToolRefused(`render_view: camera.${k} must be a number`);
    out[k] = v;
  }
  return out;
}

/**
 * The refusal when cut_height comes with view: 'window' and as_user while the user's tab is cut already (its
 * floor view, height cut or clipping box): the two cuts together could show something else than was asked for.
 */
export const TAB_CUT_REFUSAL =
  "render_view: the user's tab is cut already (its floor view, height cut or clipping box), so a cut_height of your own could show something else; leave out as_user to cut the tab's camera view your way, or leave out cut_height to see the tab as it is cut";

/** The window's camera, its vertical field of view kept; the picture stays square. */
const windowCamera = ({ camera: c }: WindowView): CustomView => ({ eye: c.eye, target: c.target, up: c.up, fovDeg: c.fovDeg, ...(c.orthoHeight === null ? {} : { orthoHeight: c.orthoHeight }) });

const renderView: ToolDef = {
  name: 'render_view',
  description:
    'Draws the open design, textured and lit as the game\'s Preview unless look says otherwise. ' +
    'Returns the picture and a description of it in words. cutaway and cut_height look inside. ' +
    "Give camera to look from a point of your own, or view: 'window' to see what the user sees in their design tab. Every part is drawn, hidden ones too, unless as_user is true.",
  more:
    "The description gives the view, the parts that show by type, the reference pictures drawn and the parts they cover, the overlays, and the problem markers with their ids. cut_height 5 ft over a floor, from above, shows its rooms as a plan. models, alert, ship_state and damage show the ship as in play (not with look 'edit' or 'form'). " +
    "as_user also follows the user's local view and, with view: 'window', their tab's display mode and cuts.\n" +
    "section says in words which parts it cuts, the gaps between them, how deep one lies in another and how far one stands above another, and draws each part in a color of its own, overlaps hatched. { x } is seen from starboard with y right and z up, { y } from astern with x right, { z } from above with y up: the numbers are the ship's own. " +
    'join finds the place by itself when at is left out; the text says what is wrong there, if anything. Look at every join before you call a form done: an outline that fits says nothing of what happens inside it.\n' +
    "look: 'form' takes no part in how the ship looks in the game. color_parts and only work in every look. camera_name is kept for this session, not in the ship's file. before_after is of the last step, undone or done.",
  inputSchema: objectSchema(FIELDS),
  async handler(s: Session, input): Promise<ToolResult> {
    const f = readInput('render_view', FIELDS, input);
    s.requireDoc('render_view');
    if (f.section !== undefined) {
      goesWith('section', f, ['size', 'save']);
      return sectionView(s, sectionArgs(f.section), f.size ?? 1024);
    }
    if (f.before_after === true && f.views !== undefined) throw new ToolRefused('render_view: before_after draws one view; leave out views');
    if (f.ruler === true && f.views !== undefined) throw new ToolRefused('render_view: ruler is for one view; leave out views');
    if (f.camera_name !== undefined && f.views !== undefined) throw new ToolRefused('render_view: camera_name keeps one camera; give view or camera, not views');
    if (f.view !== undefined && f.views !== undefined) throw new ToolRefused('render_view: give either view or views, not both');
    if (f.camera !== undefined && (f.view !== undefined || f.views !== undefined)) throw new ToolRefused(`render_view: give either camera or ${f.view !== undefined ? 'view' : 'views'}, not both`);
    if (f.look !== undefined && !(LOOKS as readonly string[]).includes(f.look)) throw new ToolRefused(`render_view: look is one of ${LOOKS.join(', ')}, not "${f.look}"`);
    if (f.display !== undefined && !Object.hasOwn(DISPLAYS, f.display)) throw new ToolRefused(`render_view: display is one of ${Object.keys(DISPLAYS).join(', ')}, not "${f.display}"`);
    if (f.join !== undefined) {
      goesWith('join', f, ['look', 'size', 'save']);
      return joinView(s, joinArgs(f.join), { ...(f.look === undefined ? {} : { look: f.look as LookChoice }), ...(f.size === undefined ? {} : { size: f.size }) });
    }
    if (f.cut_height !== undefined && f.cutaway === true) throw new ToolRefused('render_view: give cut_height or cutaway, not both');
    const window = f.view === 'window' ? s.view : undefined;
    if (window === null) throw new ToolRefused('render_view: there is no window to take the camera from; name a view');
    const opts: { -readonly [K in keyof RenderOptions]: RenderOptions[K] } = {};
    if (f.size !== undefined) opts.size = f.size;
    if (f.cutaway !== undefined) opts.cutaway = f.cutaway;
    // The cut asked for, and the tab's own when drawing what the user sees there.
    if (window && f.as_user === true && window.clip?.length && f.cut_height !== undefined) throw new ToolRefused(TAB_CUT_REFUSAL);
    const clip: { normal: Vec3; offset: number }[] = [];
    if (f.cut_height !== undefined) clip.push({ normal: [0, 0, 1], offset: f.cut_height });
    if (window && f.as_user === true && window.clip?.length) clip.push(...window.clip);
    if (clip.length) opts.clip = clip;
    if (f.overlays !== undefined) opts.overlays = f.overlays as never;
    if (f.highlight !== undefined) opts.highlight = f.highlight as number[];
    if (f.look !== undefined) opts.look = f.look as LookChoice;
    if (f.effects !== undefined) {
      if (!(EFFECT_STATES as readonly string[]).includes(f.effects)) throw new ToolRefused(`render_view: effects is one of ${EFFECT_STATES.join(', ')}, not "${f.effects}"`);
      opts.effects = f.effects as (typeof EFFECT_STATES)[number];
    }
    if (f.effect_time !== undefined) {
      if (!(Number.isFinite(f.effect_time) && f.effect_time >= 0)) throw new ToolRefused(`render_view: effect_time is a number of seconds, 0 or more, not ${f.effect_time}`);
      opts.effectTime = f.effect_time;
    }
    if (f.alert !== undefined && !(ALERTS as readonly string[]).includes(f.alert)) throw new ToolRefused(`render_view: alert is one of ${ALERTS.join(', ')}, not "${f.alert}"`);
    if (f.ship_state !== undefined && !(SHIP_STATES as readonly string[]).includes(f.ship_state)) throw new ToolRefused(`render_view: ship_state is one of ${SHIP_STATES.join(', ')}, not "${f.ship_state}"`);
    if (f.gear_state !== undefined && !(GEAR_STATES as readonly string[]).includes(f.gear_state)) throw new ToolRefused(`render_view: gear_state is one of ${GEAR_STATES.join(', ')}, not "${f.gear_state}"`);
    if (f.damage !== undefined && !(f.damage >= 0 && f.damage <= 1)) throw new ToolRefused(`render_view: damage is the share of the hull that is lost, from 0 to 1, not ${f.damage}`);
    opts.state = { doors: 'stored', gear: (f.gear_state as GearStateChoice | undefined) ?? 'stored', canUnlockDoors: true };
    if (f.models !== undefined) opts.models = f.models;
    if (f.alert !== undefined) opts.alert = f.alert as (typeof ALERTS)[number];
    if (f.damage !== undefined) opts.damage = f.damage;
    if (f.ship_state !== undefined) {
      opts.shipState = f.ship_state as (typeof SHIP_STATES)[number];
      // Streaks, glows and the shield are light added, which a light background would swallow.
      if (f.look !== 'edit') opts.background = 'dark';
    }
    if (f.icon_parts !== undefined && f.icon_parts !== 'drydock' && f.icon_parts !== 'game') throw new ToolRefused(`render_view: icon_parts is drydock or game, not "${f.icon_parts}"`);
    opts.iconParts = (f.icon_parts as 'drydock' | 'game' | undefined) ?? s.view?.iconParts ?? 'drydock';
    if (window) {
      opts.highlight ??= [...window.selection.parts];
      // The app's look As in Game is the Preview's light, with the game's furniture and whatever the ship is doing.
      if (f.as_user === true && window.display?.shading === 'game' && f.look === undefined) {
        opts.look = 'preview';
        opts.models ??= true;
        opts.shipState ??= window.ship?.state ?? 'rest';
        opts.background = 'dark';
        if (window.ship?.alert) opts.alert ??= window.ship.alert;
      }
      opts.look ??= 'flight';
    }
    // The display asked for; else, drawing the user's own view as they see it, their window's (Form and X-Ray drawn as solid).
    const shown = window && f.as_user === true ? window.display : undefined;
    const display = f.display !== undefined ? DISPLAYS[f.display as DisplayChoice] : shown?.shading === 'wireframe' ? 'wireframe' : shown?.faceOrientation ? 'faceOrientation' : 'solid';
    if (display !== 'solid') opts.display = display;
    if (f.views?.length === 0) throw new ToolRefused('render_view: views is empty; name at least one view');
    const views = f.views?.map(viewName);
    const given = window ? windowCamera(window) : f.camera !== undefined ? cameraOf(f.camera) : f.view === undefined ? undefined : viewName(f.view);
    const from = f.camera_name === undefined ? given : cameraNamed(s, f.camera_name, given);
    const camera = typeof from === 'string' || window ? undefined : from;
    const view = typeof from === 'string' ? from : undefined;
    if (f.ruler !== undefined) opts.ruler = f.ruler;
    // The problems overlay marks the session's check, so the render never runs a check of its own. The check is of the
    // design as it is when asked for, so the design drawn is read then too, before the await: a hand edit that lands
    // while the check runs is not drawn with markers from the design before it.
    // Paint not yet on its sheet is drawn as a save would write it, on a copy: the design itself stays as it is.
    const doc = s.requireDoc('render_view');
    const d = committedDesign(doc.design as never, doc.companion as never);
    // What the user sees: the parts they hid are left out, and in local view (the window's view state) the parts outside it.
    const local = f.as_user === true && s.view?.localView ? new Set(s.view.localView) : null;
    const { id: partIds, flags } = f.as_user === true ? questions.partTable(d) : { id: [], flags: [] };
    const all = Array.from(partIds, (id, i) => ({ id, hidden: (flags[i]! & HIDDEN) !== 0 }));
    const hiddenIds = [...new Set(all.filter((p) => p.hidden).map((p) => p.id))];
    const outside = local ? [...new Set(all.filter((p) => !local.has(p.id) && !p.hidden).map((p) => p.id))] : [];
    if (hiddenIds.length || outside.length) opts.leaveOut = [...hiddenIds, ...outside];
    Object.assign(opts, partLooks(d, f, opts.leaveOut ?? []));
    // The shown reference pictures, read before the check is asked for: a picture that can't be read, or that would
    // take the pictures past one call's image budget once decoded, is left out and named.
    const left: string[] = [];
    if (f.references === true) {
      const drawn: NonNullable<RenderOptions['references']>[number][] = [];
      let pixels = 0;
      for (const p of s.requireDoc('render_view').companion.references) {
        if (!p.shown) continue;
        try {
          const png = await readPlanePicture(s, 'render_view', p);
          const [w, h] = pngSize(png);
          if (pixels + w * h > MAX_IMAGE_PIXELS) {
            left.push(`${p.id} (${s.fullPath(p.file)}) was left out: with the pictures before it, they would come to more than ${MAX_IMAGE_PIXELS.toLocaleString('en-US')} pixels once decoded, the most one render takes.`);
            continue;
          }
          pixels += w * h;
          const name = `${p.id} (${p.view === null ? 'chosen plane' : `${p.view} side`}, ${Math.round(p.opacity * 100)}% opaque)`;
          drawn.push({ png, origin: p.origin, u: p.u, v: p.v, widthFt: p.widthFt, opacity: p.opacity, name });
        } catch (e) {
          left.push(`${p.id} (${s.fullPath(p.file)}) was left out: it can't be read (${(e as Error).message.replace(/^render_view: /, '')}).`);
        }
      }
      if (drawn.length) opts.references = drawn;
    }
    // Sketch parts show their images in the edit look: each read through the session's file access, never past it, the
    // same name in the design's references folder when the stored path isn't there (readSketch).
    // One that can't be read says why in the description, as the app's view note does (sketchMissWhy).
    if (opts.look === 'edit') {
      const images = new Map<number, Uint8Array>(), misses = new Map<number, string>();
      for (const { part, path } of questions.sketches(d)) {
        const got = await readSketch(s.files, path, s.shipPath === null ? null : resolve(s.projectRoot ?? '.', s.shipPath));
        if (got.ok) images.set(part, got.bytes);
        else misses.set(part, sketchMissWhy(got.why));
      }
      if (images.size) opts.sketchImages = images;
      if (misses.size) opts.sketchMisses = misses;
    }
    if (f.sketches === true) {
      const c = s.requireDoc('render_view').companion;
      opts.overlays = [...(opts.overlays ?? []), 'sketches'];
      // A sketch on a hidden picture hides with it, as in the app's view (sketchShown).
      opts.sketches = c.sketches.filter((k) => sketchShown(k, c.references)).flatMap((k) => sketchStrokesWorld(k, c.references));
    }
    if (hiddenIds.length) left.push(`${hiddenIds.length === 1 ? '1 hidden part was' : `${hiddenIds.length} hidden parts were`} left out, as the user's view leaves ${hiddenIds.length === 1 ? 'it' : 'them'} out.`);
    if (outside.length) left.push(`${outside.length === 1 ? '1 part outside' : `${outside.length} parts outside`} the user's local view ${outside.length === 1 ? 'was' : 'were'} left out, as their view leaves ${outside.length === 1 ? 'it' : 'them'} out.`);
    const tail = left.length ? `${NL}${left.join(NL)}` : '';
    if (f.overlays?.includes('problems')) opts.problems = (await s.checkNow()).problems;
    if (views !== undefined) {
      const sheet = contactSheetWithDescription(d, views, opts);
      return {
        text: `Contact sheet of ${views.join(', ')}.${NL}${sheet.description}${tail}`,
        images: [{ png: sheet.png, description: sheet.description }],
      };
    }
    if (f.before_after === true) {
      const r = await beforeAfter(s, opts, from ?? 'three-quarter');
      return { ...r, text: `${r.text}${tail}` };
    }
    if (window) {
      const one = renderWithDescription(d, { ...opts, view: windowCamera(window) });
      return { text: `Rendered the user's view.${NL}${one.description}${tail}`, images: [{ png: one.png, description: one.description }] };
    }
    if (camera !== undefined) {
      const one = renderWithDescription(d, { ...opts, view: camera });
      const whose = given === undefined && f.camera_name !== undefined ? `kept as "${f.camera_name.trim()}"` : 'given';
      return { text: `Rendered the view from the camera ${whose}.${NL}${one.description}${tail}`, images: [{ png: one.png, description: one.description }] };
    }
    const one = renderWithDescription(d, view ? { ...opts, view } : opts);
    return { text: `Rendered the ${view ?? 'three-quarter'} view.${NL}${one.description}${tail}`, images: [{ png: one.png, description: one.description }] };
  },
};

/** render_view with its picture kept, where save asks for it. */
const savedView: ToolDef = {
  ...renderView,
  async handler(s: Session, input): Promise<ToolResult> {
    const { save, show } = readInput('render_view', FIELDS, input);
    const { show: _, ...drawn } = (input ?? {}) as Record<string, unknown>;
    if (save === undefined) {
      if (show === false) throw new ToolRefused('render_view: show: false goes with save, or nothing would come of the picture');
      return renderView.handler(s, drawn);
    }
    s.requireDoc('render_view');
    await savePlace(s, save);
    const r = await renderView.handler(s, drawn);
    const { png } = r.images![0]!;
    let to: Awaited<ReturnType<typeof savePicture>>;
    try {
      to = await savePicture(s, save, png);
    } catch (e) {
      if (e instanceof ToolRefused) throw e;
      throw new ToolRefused(`render_view: the picture can't be saved: ${(e as Error).message}`);
    }
    const saved = `Saved as ${to.at}${to.over ? ', over the picture saved there before' : ''}`;
    if (show !== false) return { ...r, text: `${r.text}${NL}${saved}.` };
    const { images: _drawn, ...rest } = r;
    return { ...rest, text: `${r.text}${NL}${saved}, ${pngSize(png).join(' x ')} px; not shown here.` };
  },
};

/** The tools that show the open design. */
export const seeTools: readonly ToolDef[] = Object.freeze([savedView]);
