// SPDX-License-Identifier: MIT
// Use a shape: picked parts become a room as they are, or a click inside the hull offers the space there, As it is or Line
// it. The model's own parts are never changed.
//
// For a model the down is asked for in the same step, since where people can stand on it goes by that: a ball walked on its outside has a floor all round only once down goes
// to its middle. Where they will be is shown before anything is made (model-fit.ts). Or the outline tool opens after it to draw that, or nobody can be there for now.
//
// The space round a click is drawn before anything is made, with the openings it leaks through marked. Where no closed
// hull lies round it (a hull of loose plates, say), the space itself is offered as a room with no walls of its own. Where people
// walk is the space shown, unless the user would draw it.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { bareMessage } from '../workspaces';
import { partHit } from '../view/landing';
import { range } from './column/area-rows';
import { chosen, choiceOf, turnOf, type DownChoice } from './column/card-down';
import { downRows, forModel, middleRows } from './column/down-rows';
import type { InteriorDeps, Px } from './deps';
import { INK, Sketchpad, column, into, pieceLines, placed, plus, times, undone } from './draw';
import { settingsSoFar } from './app-settings';
import { downStrokes, hasPlace, movedTo, placeOf, type PlacedDown } from './gravity-grips';
import { downTurns, fitModel, offWords, poorWords, type ModelAnswer } from './model-fit';
import { freeName, roomNames } from './new-room';
import { FLAT } from './room-areas';
import { makeOne } from './made-room';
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
  private lookingAt: api.Vec3 | null = null;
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
    }
    this.from = opensAs ?? (d.ctx.selection.ids.length || !d.surface() ? 'parts' : 'hull');
    opensAs = null;
    const parts = (): boolean => this.from === 'parts';
    const space = (): Space | null => (parts() || this.lookingAt ? null : this.space);
    this.form = new ToolForm(d, t.title);
    this.form.choice<'parts' | 'hull'>(t.from, [['parts', t.parts], ['hull', t.hull]], () => this.from, (v) => {
      this.from = v;
      this.show();
      d.ctx.status(this.prompt());
    });
    this.form.words(() => (parts() ? (d.ctx.selection.ids.length ? t.picked(d.ctx.selection.ids.length) : t.pickParts) : this.lookingAt ? t.looking : space() ? '' : t.clickInside));
    this.form.words(() => space()?.why ?? '', () => 'problem');
    this.form.words(() => (space()?.found?.leaks.length ? t.leaks(space()!.found!.leaks.length) : ''));
    this.form.words(() => (space() && !space()!.hull.length ? t.noHull : ''));
    this.form.choice<'shown' | 'draw'>(t.people, [['shown', t.shown], ['draw', t.draw]], () => this.people, (v) => (this.people = v), () => space()?.found != null && space()!.hull.length > 0);
    this.slide = this.modelRows();
    this.form.button(t.use, () => void this.use({ parts: d.ctx.selection.ids }), { primary: true, can: () => (parts() ? this.canUse() : null) });
    const hull = (): true | null => (space()?.hull.length ? true : null);
    this.form.button(t.asIs, () => void this.use({ hull: this.space!.at, line: false }), { can: hull });
    this.form.button(t.line, () => void this.use({ hull: this.space!.at, line: true }), { can: hull });
    this.form.words(() => (hull() ? `${t.asIs}: ${t.asIsTip} ${t.line}: ${t.lineTip}` : ''));
    this.form.button(t.space, () => void this.useSpace(), { primary: true, can: () => (space()?.found && !space()!.hull.length ? true : null) });
    this.form.words(() => (space()?.found && !space()!.hull.length ? t.spaceTip : ''));
    let had = d.ctx.selection.ids.join();
    this.offPick = d.ctx.selection.onChange(() => {
      const { ids } = d.ctx.selection;
      if (ids.length) this.from = 'parts';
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
    return this.from === 'parts' ? t.pickParts : t.clickInside;
  }

  click(px: Px): boolean {
    // Parts are picked as anywhere else.
    if (this.from === 'parts') return false;
    if (this.making) return true;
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
    // The space was found in the design before, or is still looked for in it: it is looked for again.
    const at = this.lookingAt ?? this.space?.at;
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
    const pieces = this.people === 'shown' ? s?.found?.pieces : undefined;
    const seen: api.Space = { kind: 'hull', ids: s?.hull ?? [], at: into(frame, at) };
    return this.make({ seen, walked: pieces ? { kind: 'pieces', pieces } : null, frame }, line ? { line } : {}, !pieces);
  }

  dispose(): void {
    this.gone = true;
    this.stopTrying();
    this.offPick();
    this.offDraw();
    this.pad.dispose();
    this.form.dispose();
  }

  /** The space found as a room of its own: the hull round it isn't closed, so the room has no walls of its own either. */
  private useSpace(): Promise<boolean> {
    const f = this.space!.found!;
    return this.make({ seen: { kind: 'pieces', pieces: f.pieces }, frame: f.frame }, {}, false);
  }

  private async make(shape: api.SpaceShape, more: api.MakeRoomOptions, draw: boolean): Promise<boolean> {
    if (this.making) return false;
    this.making = true;
    try {
      // A shape is its own walls: plain ones are never put where a room has some.
      const key = await makeOne(this.d, TEXT.interior.shape.label.use, (o) => api.makeRoom(shape, { ...o, ...more, surfaces: NO_WALLS }));
      if (key === null) return false;
      this.space = null;
    } finally {
      this.making = false;
    }
    if (!this.gone) this.d.state.openTool(draw ? 'walkedSpace' : null);
    return true;
  }

  /** A place in the open where the pointer is: over the floor under it, or off the wall. */
  private inside(px: Px): api.Vec3 | null {
    const v = this.d.ctx.view;
    if (this.d.surface()) {
      const land = landOn(this.d, px);
      return land && land.on.toShip(land.uv, OVER_FLOOR_FT);
    }
    const hit = partHit(v.scene, v.viewport.ray(px), v.shown.snapSkip());
    return hit && plus(hit.point, hit.normal, hit.normal[2] > 0.7 ? OVER_FLOOR_FT : OFF_WALL_FT);
  }

  private async look(at: api.Vec3): Promise<void> {
    const mine = ++this.asked;
    const host = this.d.host();
    this.lookingAt = at;
    this.space = null;
    this.show();
    const [found, hull] = await Promise.all([host.interior<'propose'>({ kind: 'propose', at }), host.interior<'hullRound'>({ kind: 'hullRound', at })]);
    if (this.gone || mine !== this.asked) return;
    // Stale: a step is on its way, and `update` looks again when it is here.
    if ([found, hull].some((a) => !a.ok && !('refused' in a))) return;
    this.lookingAt = null;
    const refused = [found, hull].find((a) => !a.ok && 'refused' in a);
    this.space = {
      at,
      found: found.ok && found.found.frame && found.found.pieces.length ? { ...found.found, frame: found.found.frame } : null,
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
