// SPDX-License-Identifier: MIT
// Use a shape: a click on a hull part makes its whole inside a room, picked parts become a room as they are, or a click inside the hull offers the space there, As it is or
// Line it. The model's own parts are never changed.
//
// With nothing picked the hull part under the pointer lights up with its name, and one click makes the room: how it is to be stands in the options before. A decal, a panel
// line or a pane on a hull counts as that hull, and the key for the part behind goes on past what is in the way (land-aim.ts).
//
// For a model the down is asked for in the same step, since where people can stand on it goes by that: a ball walked on its outside has a floor all round only once down goes
// to its middle. Where they will be is shown before anything is made (model-fit.ts). Or the outline tool opens after it to draw that, or nobody can be there for now.
//
// The space round a click is drawn before anything is made, with the openings it leaks through marked. Where no closed
// hull lies round it (a hull of loose plates, say), the space itself is offered as a room with no walls of its own. Where people
// walk is the space shown, unless the user would draw it.
import * as api from '@drydock-soh/core/api';
import type { RoomId } from '../../shared/interior-protocol';
import { withKeys } from '../../shared/keys';
import { questions } from '../../shared/questions';
import { TEXT } from '../../shared/text';
import type { StatusFn } from '../status-message';
import { formatLength, parseLength } from '../units';
import { bareMessage } from '../workspaces';
import { partHit } from '../view/landing';
import { rowOf } from '../view/part-rows';
import { labelOf } from '../view/picking';
import { range } from './column/area-rows';
import { chosen, choiceOf, turnOf, type DownChoice } from './column/card-down';
import { downRows, forModel, middleRows } from './column/down-rows';
import type { InteriorDeps, Mods, Px } from './deps';
import { INK, Sketchpad, column, into, pieceLines, placed, plus, times, undone } from './draw';
import { settingsSoFar } from './app-settings';
import { Check, TypedField, field, lengthText } from './fields';
import { downStrokes, hasPlace, movedTo, placeOf, type PlacedDown } from './gravity-grips';
import { bothSides } from './hands/both-sides';
import { releasePointerHint, showPointerHint } from './hands/line';
import { alongLine, behindAt } from './land-aim';
import { downTurns, fitModel, offWords, poorWords, type ModelAnswer } from './model-fit';
import { freeName, roomNames, SIDES } from './new-room';
import { partAcross } from './part-across';
import { FLAT } from './room-areas';
import { makeOne } from './made-room';
import { NEAR_HULL_FT } from './room-edits';
import { landOn } from './place-tool';
import type { InteriorChange } from './state';
import { ToolForm } from './tool-form';
import type { InteriorTool } from './tools';

/** How far over the clicked floor the space is looked for: a standing body's middle. From a wall or ceiling, less, and square to it. */
const OVER_FLOOR_FT = 3;
const OFF_WALL_FT = 1;
const NO_WALLS: api.RoomSurfaces = { floor: 'none', walls: 'none', ceiling: 'none' };
/** What is picked and set has been still for this long before it is tried. */
const REST_MS = 300;
/** Straighter than this a curve was drawn on the level. */
const LEVEL = 1 - 1e-6;

/** Who can be on a model: where Drydock finds they can stand, where the user draws it, or nobody. */
type OnModel = 'fit' | 'draw' | 'nowhere';
interface ModelSet {
  readonly people: OnModel;
  readonly area: api.GravityArea;
}
const FIRST: ModelSet = { people: 'fit', area: FLAT };
/** What the tool goes on with once a curve was drawn for it, and the parts it was drawn for. */
let goesOn: { readonly set: ModelSet; readonly ids: readonly number[] } | null = null;

/** What lies this near over a hull part, as a decal does, counts as that part. */
const LIES_FT = 0.5;
/** And so does a hull part with less than this of the pointer's line in it, as a pane has: nobody could be in it. */
const THIN_FT = 1;

/** The hull part that a click makes a room of. */
interface Aim {
  readonly part: number;
  /** Halfway through it, on the pointer's line. */
  readonly at: api.Vec3;
  /** Something else lies along that line. */
  readonly more: boolean;
  /** While Mirror Rooms is on: the part on the other side that gets a room as well; null for none there, undefined where none is wanted. */
  readonly across?: number | null;
}
/** How a hull part's whole inside is to be a room. */
interface Whole {
  /** The ship's down, or none. */
  readonly down: boolean;
  readonly walls: boolean;
  /** How far people stay from the hull; null: as the core has it for the part. */
  readonly insetFt: number | null;
}

/** The room that hull part `id` is already: all of its inside, or a model made of it. A room drawn in it is another, and so is a space that several hulls enclose. */
export function roomOfPart(c: api.Companion, id: number): RoomId | null {
  const has = (s: api.Space): boolean => (s.kind === 'filled' || s.kind === 'fit' ? s.of.includes(id) : s.kind === 'parts' ? s.ids.includes(id) : s.kind === 'hull' && s.ids.length === 1 && s.ids[0] === id);
  return Object.entries(c.rooms?.rooms ?? {}).find(([, r]) => has(r.seen) || (r.walked !== null && r.walked !== 'seen' && has(r.walked)))?.[0] ?? null;
}

/** A place in the open that was clicked: `behind` is the one behind the face there, for a click on the hull from outside. */
interface Place {
  readonly at: api.Vec3;
  readonly behind: api.Vec3 | null;
}
interface Space {
  readonly at: api.Vec3;
  /** Null: no closed space was found, for the reason `why`. */
  readonly found: (api.RoomProposal & { readonly frame: api.Mat4 }) | null;
  readonly why: string | null;
  readonly hull: readonly number[];
}

/** Which of the two ways the tool opens in next, for whoever opens it as one: the shelf. Null: by what is picked. */
let opensAs: 'parts' | 'hull' | null = null;
let fromNow: 'parts' | 'hull' = 'parts';
export function shapeFrom(from: 'parts' | 'hull'): void {
  opensAs = from;
}
/** What the open tool makes a room from. */
export const shapeNow = (): 'parts' | 'hull' => opensAs ?? fromNow;

export class ShapeTool implements InteriorTool {
  readonly panel: HTMLElement;
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly offPick: () => void;
  private from: 'parts' | 'hull';
  private people: 'shown' | 'draw' = 'shown';
  private space: Space | null = null;
  private asked = 0;
  /** The place whose space is being looked for. */
  private lookingAt: Place | null = null;
  /** Of a hull part's whole inside: what the one click makes. */
  private one: Whole = { down: false, walls: false, insetFt: null };
  private readonly walls: Check;
  private readonly inset: TypedField<'whole'>;
  private readonly wholeRows: readonly HTMLElement[];
  private aim: Aim | null = null;
  /** The mirror image of the part asked about last, for the design it was asked of. */
  private mirrored: { readonly of: api.Design; readonly part: number; readonly is: number | 'itself' | null } | null = null;
  /** The line at the edge of the view that says what `aim` is. */
  private hint: string | null = null;
  /** Why the last click made no room, in the core's words, and the hull part it was on. */
  private refusal: { readonly part: number | null; readonly why: string } | null = null;
  private making = false;
  private gone = false;
  /** Of a model: who can be there, and its down. */
  private model: ModelSet = FIRST;
  /** What was found for it, or is being looked for; `key` says for what. */
  private tried: { readonly key: string; readonly answer: ModelAnswer | null; readonly coarse: Float32Array | null } | null = null;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private run: { stop(): void } | null = null;
  private readonly slide: () => void;
  private readonly offDraw: () => void;
  /** How many feet a pixel was where the middle is, when it was drawn. */
  private drawnAt = 0;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.shape;
    this.pad = new Sketchpad(d, 'shape');
    if (goesOn) {
      this.model = goesOn.set;
      if (goesOn.ids.join() !== d.ctx.selection.ids.join()) d.ctx.selection.set(goesOn.ids);
      goesOn = null;
    } else if (opensAs === 'parts' && d.ctx.selection.ids.length === 1 && this.isHull(d.ctx.selection.ids[0]!)) {
      // From Model on the shelf points at a hull part. One that is still picked from the work on it is pointed at like any other; Shift+click picks it as a model.
      d.ctx.selection.set([]);
    }
    this.from = opensAs ?? (d.ctx.selection.ids.length || !d.surface() ? 'parts' : 'hull');
    opensAs = null;
    const parts = (): boolean => this.from === 'parts';
    const space = (): Space | null => (parts() || this.lookingAt ? null : this.space);
    this.form = new ToolForm(d, t.title);
    this.form.choice<'parts' | 'hull'>(t.from, [['parts', t.parts], ['hull', t.hull]], () => this.from, (v) => {
      this.from = v;
      this.refusal = null;
      this.point(null);
      this.show();
      d.ctx.status(this.prompt());
    });
    this.form.words(() => (parts() ? (d.ctx.selection.ids.length ? t.picked(d.ctx.selection.ids.length) : t.pointAt) : this.lookingAt ? t.looking : space() ? '' : t.clickInside));
    this.form.words(() => space()?.why ?? '', () => 'problem');
    this.form.words(() => (space()?.found?.leaks.length ? t.leaks(space()!.found!.leaks.length) : ''));
    this.form.words(() => (space() && !space()!.hull.length ? t.noHull : ''));
    this.form.choice<'shown' | 'draw'>(t.people, [['shown', t.shown], ['draw', t.draw]], () => this.people, (v) => (this.people = v), () => space()?.found != null && space()!.hull.length > 0);
    [this.walls, this.inset, this.wholeRows] = this.wholeInside();
    this.slide = this.modelRows();
    this.form.button(t.use, () => void this.use({ parts: d.ctx.selection.ids }), { primary: true, can: () => (parts() && !this.pointing() ? this.canUse() : null) });
    const hull = (): true | null => (space()?.hull.length ? true : null);
    this.form.button(t.asIs, () => void this.use({ hull: this.space!.at, line: false }), { can: hull });
    this.form.button(t.line, () => void this.use({ hull: this.space!.at, line: true }), { can: hull });
    this.form.words(() => (hull() ? `${t.asIs}: ${t.asIsTip} ${t.line}: ${t.lineTip}` : ''));
    this.form.button(t.space, () => void this.useSpace(), { primary: true, can: () => (space()?.found && !space()!.hull.length ? true : null) });
    this.form.words(() => (space()?.found && !space()!.hull.length ? t.spaceTip : ''));
    this.form.words(() => this.refusal?.why ?? '', () => 'problem');
    let had = d.ctx.selection.ids.join();
    this.offPick = d.ctx.selection.onChange(() => {
      const { ids } = d.ctx.selection;
      if (ids.length) this.from = 'parts';
      this.refusal = null;
      this.point(null);
      const { area } = this.model;
      // Another model has its middle elsewhere.
      if (ids.length && ids.join() !== had && hasPlace(area.down)) this.model = { ...this.model, area: this.about(area.down.to, { ...area, down: FLAT.down }) };
      had = ids.join();
      this.show();
    });
    // The arrows round the middle are as long in pixels however near the camera is.
    this.offDraw = d.ctx.view.onDraw(() => {
      if (this.drawnAt > 0 && Math.abs(this.pxNow() / this.drawnAt - 1) > 0.01) this.draw();
    });
    this.panel = this.form.element;
    this.show();
  }

  // ------------------------------------------------------------------ a hull part's whole inside, in one click

  /** Whether a click makes the room: nothing is picked that it would add to or let go of. */
  private pointing(): boolean {
    return this.from === 'parts' && !this.d.ctx.selection.ids.length;
  }
  private isHull(id: number): boolean {
    return rowOf(this.d.host().design, id)?.type === api.PART_TYPES.Hull;
  }

  /** The rows of what the click makes. */
  private wholeInside(): readonly [Check, TypedField<'whole'>, readonly HTMLElement[]] {
    const [t, g, c] = [TEXT.interior.shape, TEXT.interior.gravity, TEXT.interior.card];
    const { form, d } = this;
    form.choice<boolean>(c.rows.down, [[false, c.down.none, g.tips.none], [true, c.down.ship, g.tips.flat]], () => this.one.down, (down) => (this.one = { ...this.one, down }), () => this.pointing());
    const walls = new Check(t.line, (on) => (this.one = { ...this.one, walls: on }), t.lineTip);
    const inset = new TypedField<'whole'>({
      placeholder: t.insetAuto,
      unit: () => d.ctx.units(),
      take: (text) => {
        const ft = parseLength(text, d.ctx.units());
        if (ft === null && text.trim() !== '') return TEXT.units.notALength(text);
        this.one = { ...this.one, insetFt: ft };
        this.show();
        return null;
      },
    });
    const rows = [walls.element, field(t.inset, inset.element)];
    form.element.append(...rows);
    return [walls, inset, rows];
  }

  /** The hull part that is meant at `px`; null where there is none, or a model stands before it. */
  private hullAt(px: Px): Aim | null {
    const { d } = this;
    const v = d.ctx.view;
    const ray = v.viewport.ray(px);
    const met = alongLine(d, ray)
      .flatMap(({ of, madeOf, enter, leave, from, to }) => {
        const part = 'part' in of ? of.part : madeOf?.[0];
        return part === undefined || !leave ? [] : [{ part, at: [0, 1, 2].map((k) => (enter[k]! + leave[k]!) / 2) as unknown as api.Vec3, from, to }];
      })
      // A room that is drawn in a hull comes before it there; here it is the hull that is pointed at.
      .sort((a, b) => a.from - b.from);
    const hulls = met.filter((m, i) => !(m.to - m.from < THIN_FT && met[i + 1] && met[i + 1]!.from <= m.to + LIES_FT));
    const hit = partHit(v.scene, ray, v.shown.snapSkip());
    const model = hit !== null && !this.isHull(v.things.mainOf(hit.part)) && !(hulls[0] && hulls[0].from <= hit.distance + LIES_FT);
    const all = model ? [null, ...hulls] : hulls;
    const now = all.length ? all[behindAt(px) % all.length] : null;
    return now ? { part: now.part, at: now.at, more: all.length > 1, ...this.acrossOf(now.part) } : null;
  }

  /** With Mirror Rooms on, the same part on the other side; null where there is none. One that is a room by now, or lies across the middle and so is both, leaves it out. */
  private acrossOf(part: number): Pick<Aim, 'across'> {
    if (!bothSides()) return {};
    const { design, companion } = this.d.host();
    if (this.mirrored?.of !== design || this.mirrored.part !== part) this.mirrored = { of: design, part, is: partAcross(design, part) };
    const { is } = this.mirrored;
    return is === 'itself' || (is !== null && roomOfPart(companion, is) !== null) ? {} : { across: is };
  }

  /** Lights the hull part that a click would make a room of, and says its name and the key for what lies behind it. */
  private point(aim: Aim | null): void {
    const { d } = this;
    const was = this.aim;
    this.aim = aim;
    if (aim?.part !== was?.part || aim?.across !== was?.across) this.draw();
    if (aim && this.refusal && this.refusal.part !== aim.part) {
      this.refusal = null;
      this.form.show();
    }
    const words = aim ? [this.name() ?? '', ...(aim.more ? [withKeys(TEXT.interior.hands.behind, d.ctx.keymap())] : [])].filter(Boolean).join('. ') || null : null;
    if (words !== this.hint) showPointerHint(d, (this.hint = words));
  }
  hover(px: Px): void {
    if (!this.making) this.point(this.pointing() ? this.hullAt(px) : null);
  }
  left(): void {
    if (!this.making) this.point(null);
  }
  name(): string | null {
    return this.aim && labelOf(this.d.host(), this.aim.part);
  }

  /** Makes all of a hull part's inside a room. One that is a room already is picked: there is no second one. */
  private async fill({ part, at, across }: Aim): Promise<void> {
    const { d } = this;
    this.inset.enter();
    // What isn't a length is said under its field.
    if (this.inset.typing) return;
    const { down, walls, insetFt } = this.one;
    const has = roomOfPart(d.host().companion, part);
    if (has !== null) {
      d.state.pickRooms([has]);
      d.state.openTool(null);
      return d.ctx.status(TEXT.interior.shape.hasRoom, 'note');
    }
    // What the core did besides, as cutting out a room that stands in the part, is told.
    const inset = insetFt === null ? {} : { insetFt };
    const say = (notes: readonly string[]): string | null => [...(across === null ? [TEXT.interior.shape.oneSide] : []), ...notes].join(' ') || null;
    await this.make({ inside: part, at, ...inset }, { gravity: [down ? FLAT : { ...FLAT, mode: 'none' }], ...(walls ? { line: true } : {}) }, false, { part, say, ...(across == null ? {} : { across: { inside: across, at: [-at[0], at[1], at[2]], ...inset }, starboard: at[0] > 0 }) });
  }

  // ------------------------------------------------------------------ a model, who can be on it, and its down

  /** The rows of a model. Answers what writes the slider anew. */
  private modelRows(): () => void {
    const [t, g, c] = [TEXT.interior.shape, TEXT.interior.gravity, TEXT.interior.card.down];
    const { form, d } = this;
    const any = (): boolean => this.from === 'parts' && d.ctx.selection.ids.length > 0;
    const inIt = (): boolean => any() && this.model.people !== 'nowhere';
    form.choice<OnModel>(t.people, [['fit', t.onModel, t.onModelTip], ['draw', t.draw], ['nowhere', t.nowhere, t.nowhereTip]], () => this.model.people, (people) => this.setModel({ people }), any);
    form.choice<DownChoice | null>(g.down, [['ship', c.ship, g.tips.flat], ['out', c.away, g.tips.out], ['in', c.toward, g.tips.in], ['floor', c.floor, g.tips.floor], ['none', c.none, g.tips.none]], () => choiceOf(this.model.area, this.frame()), (k) => {
      const { area } = this.model;
      if (k) this.setModel({ area: this.about(k, area) });
    }, inIt);
    const of = { area: () => (inIt() ? this.model.area : null), set: (to: Partial<api.GravityArea>) => this.setModel({ area: { ...this.model.area, ...to } }), box: () => this.box(), drawCurve: () => this.drawCurve() };
    downRows(form, of);
    middleRows(form, of);
    const turns = api.TURNS_PER_PATCH_DEG;
    const slide = range(form, g.turn, [c.smooth, c.cheap], g.turnTip, {
      count: () => turns.length, now: () => turns.indexOf(turnOf(this.model.area)), word: (i) => `${turns[i] ?? turns[0]!}°`,
      set: (i) => this.setModel({ area: { ...this.model.area, turnDeg: turns[i] ?? turns[0]! } }), shown: () => inIt() && downTurns([this.model.area]),
    });
    form.words(() => this.triedWords(), () => (this.refused() === null ? 'note' : 'problem'));
    return slide;
  }
  /** An area as a choice makes it, about the middle of the model where it had none. */
  private about(k: DownChoice, was: api.GravityArea): api.GravityArea {
    return forModel(chosen(k, was, this.frame(), () => this.box()), hasPlace(was.down), () => this.box());
  }
  private setModel(to: Partial<ModelSet>): void {
    this.model = { ...this.model, ...to };
    this.show();
  }
  /** Where the room stands: under the parts' middle, as the ship does. */
  private frame(): api.Mat4 {
    const box = this.d.ctx.view.scene.boxOf(this.d.ctx.selection.ids);
    return api.translation(box ? [(box.min[0] + box.max[0]) / 2, (box.min[1] + box.max[1]) / 2, box.min[2]] : [0, 0, 0]);
  }
  /** The box round the parts, in that frame. */
  private box(): api.Box {
    const box = this.d.ctx.view.scene.boxOf(this.d.ctx.selection.ids);
    const frame = this.frame();
    return box ? { min: into(frame, box.min), max: into(frame, box.max) } : { min: [0, 0, 0], max: [0, 0, 0] };
  }
  /** Opens the drawing of a curve in this tool's place. Once it is ended the tool is back, with the curve at the height of the model's middle: what is drawn lies on a floor. */
  private drawCurve(): void {
    const { d, model } = this;
    const [ids, frame, box] = [[...d.ctx.selection.ids], this.frame(), this.box()];
    const host = d.host();
    d.state.openTool('gravityCurve', {
      drawn: ({ corners, closed, on }) => {
        if (d.host() !== host) return;
        const flat = on.outline(corners);
        const to = hasPlace(model.area.down) ? model.area.down.to : 'in';
        const curve: PlacedDown = { kind: 'curve', frame: times(undone(frame), flat.frame), path: flat.corners, closed, to };
        const level = Math.abs(column(flat.frame, 2)[2]) > LEVEL;
        const [x, y] = placeOf(curve);
        const down = level ? movedTo(curve, [x, y, (box.min[2] + box.max[2]) / 2]) : curve;
        goesOn = { set: { ...model, area: { ...model.area, mode: 'on', down } }, ids };
        shapeFrom('parts');
        d.state.openTool('useShape');
        if (level) d.ctx.status(TEXT.interior.shape.curveGoes);
      },
    });
  }

  private shapeOf(ids: readonly number[], pieces: readonly api.Piece[]): api.SpaceShape {
    const of = [...ids];
    return { seen: { kind: 'parts', ids: of }, walked: this.model.people === 'fit' ? { kind: 'fit', of, options: api.FIT_DEFAULTS, pieces } : null, frame: this.frame() };
  }
  /** What is to be tried now, in words; null: nothing. */
  private wants(): string | null {
    const { ids } = this.d.ctx.selection;
    return this.from === 'parts' && this.model.people === 'fit' && ids.length ? JSON.stringify([ids, this.model.area]) : null;
  }
  /** Tries what is picked and set, once it has been still for a moment, and drops what was tried before. */
  private follow(): void {
    const key = this.wants();
    if (key === (this.tried?.key ?? null)) return;
    this.stopTrying();
    if (key === null) return;
    this.tried = { key, answer: null, coarse: null };
    this.timer = setTimeout(() => this.tryNow(key), REST_MS);
  }
  private stopTrying(): void {
    clearTimeout(this.timer);
    this.run?.stop();
    this.run = null;
    this.tried = null;
  }
  private tryNow(key: string): void {
    const { d } = this;
    const ids = [...d.ctx.selection.ids];
    const { area } = this.model;
    const mine = (): boolean => !this.gone && this.tried?.key === key && this.run === run;
    const run = fitModel(d.host(), {
      of: ids, frame: this.frame(), gravity: [area], options: api.FIT_DEFAULTS,
      edits: (pieces) => [api.makeRoom(this.shapeOf(ids, pieces), { name: freeName(roomNames(d)), light: settingsSoFar()?.newRoomLight ?? 'Bright', surfaces: NO_WALLS, gravity: [area] })],
    }, (coarse) => {
      if (!mine()) return;
      this.tried = { key, answer: null, coarse: coarse.positions };
      this.show();
    });
    this.run = run;
    void run.end.then((answer) => {
      if (!mine()) return;
      this.run = null;
      // Dropped for a step or another preview: it is tried again.
      this.tried = 'stale' in answer ? null : { key, answer, coarse: null };
      this.show();
    });
  }
  /** Why nobody can be there; null while it is worked out, or where they can. */
  private refused(): string | null {
    const a = this.wants() === null ? null : (this.tried?.answer ?? null);
    if (!a || 'stale' in a) return null;
    if (!a.ok) return bareMessage(a.refused);
    return a.fit.poor.includes('no-floor') || !a.fit.positions.length ? TEXT.interior.shape.noStand : null;
  }
  private canUse(): true | string {
    const t = TEXT.interior.shape;
    if (!this.d.ctx.selection.ids.length) return t.pickParts;
    if (this.wants() === null) return true;
    return this.tried?.answer ? (this.refused() ?? true) : TEXT.interior.space.fitting;
  }
  private triedWords(): string {
    if (this.wants() === null) return '';
    const [t, s] = [TEXT.interior.shape, TEXT.interior.space];
    const a = this.tried?.answer;
    if (!a) return this.tried?.coarse ? s.coarse : s.fitting;
    const no = this.refused();
    if (no !== null || !a.ok) return no ?? '';
    return [t.fits, ...(a.turned ? [t.takes(a.turned.parts), ...a.turned.notes] : [offWords(a.fit, this.d.ctx.units()), poorWords(a.fit)])].filter(Boolean).join(' ');
  }

  prompt(): string {
    const t = TEXT.interior.shape;
    return this.pointing() ? t.pointAt : this.from === 'parts' ? t.pickParts : t.clickInside;
  }

  click(px: Px, mods?: Mods): boolean {
    if (this.making) return true;
    if (this.from === 'parts') {
      const aim = this.pointing() && !mods?.shift ? this.hullAt(px) : null;
      // Parts are picked as anywhere else.
      if (!aim) return false;
      this.point(aim);
      void this.fill(aim);
      return true;
    }
    const at = this.inside(px);
    if (!at) this.d.ctx.status(TEXT.interior.shape.clickInside, 'warning');
    else void this.look(at);
    return true;
  }

  picks(): boolean {
    return this.from === 'parts';
  }

  update(what: ReadonlySet<InteriorChange>): void {
    // What was tried, was tried on the design before.
    if (what.has('design') && !this.making && this.tried) {
      this.stopTrying();
      this.show();
    }
    // What is lit up is of the design before.
    if (what.has('design') && !this.making) this.point(null);
    // The space was found in the design before, or is still looked for in it: it is looked for again.
    const at = this.lookingAt ?? (this.space && { at: this.space.at, behind: null });
    if (what.has('design') && at && !this.making) void this.look(at);
  }

  /** Makes the room of `parts`, with its down and where people can be, or of the hull's inside at `at`; opens the drawing of that where it is still to be drawn. */
  async use(shape: { readonly parts: readonly number[] } | { readonly hull: api.Vec3; readonly line: boolean }): Promise<boolean> {
    if ('parts' in shape) {
      const { people, area } = this.model;
      const a = this.tried?.answer;
      if (people === 'fit' && !a?.ok) return false;
      return this.make(this.shapeOf(shape.parts, a?.ok ? a.fit.pieces : []), people === 'nowhere' ? {} : { gravity: [area] }, people === 'draw');
    }
    const { hull: at, line } = shape;
    const s = this.space && String(this.space.at) === String(at) ? this.space : null;
    const frame = s?.found?.frame ?? api.translation(at);
    const found = this.people === 'shown' ? s?.found : undefined;
    const seen: api.Space = { kind: 'hull', ids: s?.hull ?? [], at: into(frame, at) };
    return this.make({ seen, walked: found ? (found.walked ?? { kind: 'pieces', pieces: found.pieces }) : null, frame }, line ? { line } : {}, !found);
  }

  dispose(): void {
    this.gone = true;
    this.stopTrying();
    this.offPick();
    this.offDraw();
    releasePointerHint(this.d);
    this.pad.dispose();
    this.form.dispose();
  }

  /** The space found as a room of its own: the hull round it isn't closed, so the room has no walls of its own either. */
  private useSpace(): Promise<boolean> {
    const f = this.space!.found!;
    return this.make({ seen: { kind: 'pieces', pieces: f.pieces }, frame: f.frame }, {}, false);
  }

  /** `whole`: the shape is all of hull part `part`, and `say` picks a line out of the core's notes. */
  private async make(shape: api.RoomShape, more: api.MakeRoomOptions, draw: boolean, whole?: { readonly part: number; say(notes: readonly string[]): string | null; readonly across?: api.RoomShape; readonly starboard?: boolean }): Promise<boolean> {
    if (this.making) return false;
    this.making = true;
    this.refusal = null;
    const said: Parameters<StatusFn>[] = [];
    const status = (...a: Parameters<StatusFn>): void => {
      said.push(a);
      this.d.ctx.status(...a);
    };
    try {
      // A shape is its own walls: plain ones are never put where a room has some.
      const key = await makeOne(this.d, TEXT.interior.shape.label.use, (o) => {
        const room = (s: api.RoomShape, side = ''): api.Edit => api.makeRoom(s, { ...o, ...more, ...(side && o.name ? { name: o.name + side } : {}), surfaces: NO_WALLS });
        if (!whole?.across) return room(shape);
        const sides = whole.starboard ? [SIDES.starboard, SIDES.port] : [SIDES.port, SIDES.starboard];
        return [room(shape, sides[0]), room(whole.across, sides[1])];
      }, undefined, { status, ...(whole ? { say: whole.say } : {}) });
      if (key === null) {
        const why = said.at(-1)?.[0];
        if (why) this.refusal = { part: whole?.part ?? null, why };
        return false;
      }
      this.space = null;
    } finally {
      this.making = false;
      this.show();
    }
    if (this.gone) return true;
    this.d.state.openTool(draw ? 'walkedSpace' : null);
    // The end of a tool empties the status bar.
    if (!draw) for (const a of said) this.d.ctx.status(...a);
    return true;
  }

  /** A place in the open where the pointer is: over the floor under it, or off the wall, on either side of it. */
  private inside(px: Px): Place | null {
    const v = this.d.ctx.view;
    if (this.d.surface()) {
      const land = landOn(this.d, px);
      return land && { at: land.on.toShip(land.uv, OVER_FLOOR_FT), behind: null };
    }
    const hit = partHit(v.scene, v.viewport.ray(px), v.shown.snapSkip());
    return hit && { at: plus(hit.point, hit.normal, hit.normal[2] > 0.7 ? OVER_FLOOR_FT : OFF_WALL_FT), behind: plus(hit.point, hit.normal, -OFF_WALL_FT) };
  }

  private async look(place: Place): Promise<void> {
    const mine = ++this.asked;
    const host = this.d.host();
    this.lookingAt = place;
    this.space = null;
    this.show();
    const ask = (at: api.Vec3) => Promise.all([host.interior<'propose'>({ kind: 'propose', at }), host.interior<'hullRound'>({ kind: 'hullRound', at })]);
    let { at } = place;
    let [found, hull] = await ask(at);
    // In no hull, the face was met from outside, and the place behind it is meant. Loose plates close nothing, so there it is the side with a space that counts.
    if (place.behind && !this.gone && mine === this.asked && hull.ok && !hull.found.length) {
      const other = await ask(place.behind);
      if (!other[1].ok || other[1].found.length || !(found.ok && found.found.pieces.length)) [at, [found, hull]] = [place.behind, other];
    }
    if (this.gone || mine !== this.asked) return;
    // Stale: a step is on its way, and `update` looks again when it is here.
    if ([found, hull].some((a) => !a.ok && !('refused' in a))) return;
    this.lookingAt = null;
    const refused = [found, hull].find((a) => !a.ok && 'refused' in a);
    this.space = {
      at,
      found: found.ok && found.found.frame && (found.found.pieces.length || found.found.walked) ? { ...found.found, frame: found.found.frame } : null,
      why: refused && 'refused' in refused ? bareMessage(refused.refused) : null,
      hull: hull.ok ? hull.found : [],
    };
    this.show();
  }

  private show(): void {
    if (this.gone) return;
    fromNow = this.from;
    this.follow();
    this.form.show();
    this.slide();
    for (const row of this.wholeRows) row.hidden = !this.pointing();
    this.walls.show(this.one.walls);
    const u = this.d.ctx.units();
    this.inset.show(this.one.insetFt === null ? '' : lengthText(this.one.insetFt, u), 'whole');
    this.wholeRows[1]!.title = TEXT.interior.shape.insetTip(formatLength(NEAR_HULL_FT, u));
    this.draw();
  }
  private pxNow(): number {
    const { down } = this.model.area;
    return hasPlace(down) ? this.d.ctx.view.viewport.feetPerPixelAt(placed(this.frame(), placeOf(down))) : 0;
  }
  private draw(): void {
    this.drawnAt = 0;
    if (this.from === 'parts') return this.drawModel();
    this.pad.fillFaces(null);
    const f = this.space?.found;
    if (!f) return this.pad.clear();
    this.pad.lines(f.pieces.flatMap((p) => pieceLines(f.frame, p)).map((points) => ({ points, color: INK.shape })));
    this.pad.dots(f.leaks.map((l) => ({ at: l.at, color: INK.wrong })));
  }
  /** Where people will be on the model, and where its down goes. */
  private drawModel(): void {
    const { area, people } = this.model;
    const a = this.tried?.answer;
    if (this.aim) {
      this.pad.lines([]);
      this.pad.dots([]);
      const { part, across } = this.aim;
      return this.pad.fillFaces(Float32Array.from([part, ...(across == null ? [] : [across])].flatMap((id) => [...questions.corners({ design: this.d.host().design, companion: api.EMPTY_COMPANION }, id)])));
    }
    this.pad.fillFaces(this.wants() === null ? null : a?.ok ? a.fit.positions : (this.tried?.coarse ?? null));
    const there = people !== 'nowhere' && this.d.ctx.selection.ids.length > 0 && area.mode === 'on' && hasPlace(area.down);
    if (!there || !hasPlace(area.down)) {
      this.pad.lines([]);
      return this.pad.dots([]);
    }
    const frame = this.frame();
    this.drawnAt = this.pxNow();
    this.pad.lines(downStrokes(frame, area.down, this.box(), this.drawnAt));
    this.pad.dots([{ at: placed(frame, placeOf(area.down)), color: INK.shape }]);
  }
}
