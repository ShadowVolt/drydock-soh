// SPDX-License-Identifier: MIT
// Where people can be in a room that is a model, fitted to it: a coarse form first, then the fit with how far it is off and how many faces, the headroom and the steepest floor
// to set, and the way to draw it by hand when it fits poorly. A fit runs in the worker's own thread, and a step drops it. It is an offer: it is shown with its counts before and
// after, and its button makes it, one step. Where down turns the walked parts themselves are tried and shown, as no fit along one down says anything of them. It stands in the card's "Shape" (card-what.ts) while such a room is picked.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type FitShown, type RoomCost } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { el, setText } from '../../systems/dom';
import { FEET_PER_METER } from '../../../shared/grid-snap';
import { formatLength } from '../../units';
import { canTake, costRows, CostBook, foldedAway, offerOf, panelForm, pickedRoom, type Offer } from '../costs';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { Sketchpad } from '../draw';
import { downTurns, fitModel, offWords, poorWords } from '../model-fit';
import { commitRooms } from '../room-edits';
import type { InteriorChange } from '../state';
import type { ToolForm } from '../tool-form';

export type WalkedAs = 'walls' | 'fitted' | 'drawn';

/** What the sliders reach. A floor steeper than 60° isn't one people stand on; under 1 m nobody fits, crawling or not. */
const HEADROOM_FT: readonly [number, number] = [1 * FEET_PER_METER, 4 * FEET_PER_METER];
const SLOPE_DEG: readonly [number, number] = [5, 60];

/** How a room's walked space is made now; null while nobody can walk there. */
export function walkedAs(r: api.RoomRecord): WalkedAs | null {
  const { seen, walked } = r;
  if (walked === null) return null;
  if (walked === 'seen') return seen.kind === 'fit' ? 'fitted' : isModel(seen) ? null : 'walls';
  return walked.kind === 'fit' ? 'fitted' : 'drawn';
}
/** Whether what one sees is a model, or the hull's inside: it has no floor of its own that Drydock drew. A room shaped by its points has. */
export const isModel = (seen: api.Space): boolean => seen.kind === 'parts' || seen.kind === 'fit' || seen.kind === 'hull';
/** The parts a fit of the room goes by: its model's, or the hull's round it. Null for a room with drawn walls, which has none. */
export function modelOf(r: Pick<api.RoomRecord, 'seen'>): readonly number[] | null {
  const s = r.seen;
  return s.kind === 'fit' ? s.of : s.kind === 'parts' || s.kind === 'hull' ? s.ids : null;
}
/** The options of the fit a room has. */
export function fitOptionsOf(r: api.RoomRecord): api.FitOptions | null {
  const { seen, walked } = r;
  return walked !== null && walked !== 'seen' && walked.kind === 'fit' ? walked.options : walked === 'seen' && seen.kind === 'fit' ? seen.options : null;
}

interface Fitting {
  /** 'dropped': the design changed under it; a string elsewhere is `why`. */
  readonly at: 'running' | 'done' | 'failed' | 'dropped';
  readonly shown: FitShown | null;
  readonly why?: string;
}

export class WalkedFit implements InteriorPanel {
  readonly element = el('div');
  private readonly form: ToolForm;
  private readonly pad: Sketchpad;
  private readonly book: CostBook;
  private readonly ranges: (() => void)[] = [];
  private readonly off: () => void;
  /** The room the choices below are about. */
  private room: string | null = null;
  /** The design it is of. */
  private host: DocumentHost | null = null;
  /** A fit is offered in place of what the room has. */
  private draft = false;
  private options: api.FitOptions = api.FIT_DEFAULTS;
  private fitting: Fitting | null = null;
  private run: { readonly stop: () => void } | null = null;
  private live: api.GameLoad | null = null;
  /** This panel's own step is on its way: it ends the offer, and nothing was dropped. */
  private making = false;

  /** `changed`: whether a fit is offered may have changed. `draws`: opens the drawing of the space by hand. */
  constructor(private readonly d: InteriorDeps, private readonly changed: () => void, draws: () => void) {
    const t = TEXT.interior.space;
    this.pad = new Sketchpad(d, 'fitted space');
    this.book = new CostBook(d, () => this.show());
    const f = (this.form = panelForm(d));
    this.element.append(f.element);

    const fitted = (): boolean => this.record() !== null && (this.draft || this.now() === 'fitted');
    this.range(t.headroom, t.headroomTip, HEADROOM_FT, 0.05 * FEET_PER_METER, 'headroomFt', (ft) => formatLength(ft, d.ctx.units()), fitted);
    this.range(t.slope, t.slopeTip, SLOPE_DEG, 1, 'maxSlopeDeg', (deg) => `${Math.round(deg)}°`, fitted);
    f.words(() => this.fitWords(), () => (this.fitting?.at === 'failed' ? 'problem' : 'note'));
    f.words(() => this.poorWords());

    costRows(f, () => (this.draft ? this.costNow() : null), () => this.offer(), () => (this.draft ? this.live : null));

    f.button(t.useFit, () => void this.take(), { primary: true, can: () => this.canTake() });
    f.button(t.again, () => this.fit({}), { can: () => (this.draft && !this.run && this.fitting?.at !== 'done' ? true : null) });
    f.button(t.drawInstead, () => {
      this.leave();
      draws();
    }, { can: () => (this.draft && (this.fitting?.shown?.poor.length || this.fitting?.at === 'failed') ? true : null) });
    f.button(() => (this.run ? t.stop : t.leave), () => this.leave(), { can: () => (this.draft ? true : null) });

    this.off = d.previews.onShown((a) => {
      const live = a?.figures?.load ?? null;
      if (live === this.live) return;
      this.live = live;
      this.show();
    });
    this.show();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    const picked = pickedRoom(this.d);
    const room = picked?.record ? picked.id : null;
    if (room !== this.room) {
      // A finished fit took a while: that it goes with its room is said.
      if (this.fitting?.at === 'done' && this.d.host() === this.host) this.d.ctx.status(TEXT.interior.space.left, 'warning');
      this.host = this.d.host();
      this.reset();
      this.room = room;
    }
    if (what.has('design')) {
      this.book.clear();
      // A fit is of the model as it was. The choice and the sliders stay for another.
      if (this.draft && !this.making) this.end({ at: 'dropped', shown: null });
      if (!this.draft) this.options = this.optionsNow();
    }
    this.show();
  }

  /** Starts a fit of the picked modeled room, in place of one that runs. */
  fit(options: Partial<api.FitOptions>): void {
    const record = this.record();
    const of = record && modelOf(record);
    if (!record || !of) return;
    // All of them, and the same ones the edit names, or the fit that is kept isn't found.
    this.options = { ...this.options, ...options };
    this.draft = true;
    this.end({ at: 'running', shown: null });
    const run = fitModel(this.d.host(), { of, frame: record.frame, gravity: record.gravity, options: this.options, edits: (pieces) => this.fitted(record, of, pieces) }, (coarse) => {
      if (this.run === run) this.set({ at: 'running', shown: coarse });
    });
    this.run = run;
    void run.end.then((a) => {
      if (this.run !== run) return;
      this.run = null;
      this.set(a.ok ? { at: 'done', shown: a.fit } : 'refused' in a ? { at: 'failed', shown: null, why: a.refused } : { at: 'dropped', shown: null });
    });
    this.show();
  }

  dispose(): void {
    this.reset();
    this.off();
    this.book.dispose();
    this.pad.dispose();
    this.form.dispose();
    this.element.remove();
  }

  // ------------------------------------------------------------------ the room, and what it can have

  private record(): api.RoomRecord | null {
    return pickedRoom(this.d)?.record ?? null;
  }
  private now(): WalkedAs | null {
    const r = this.record();
    return r && walkedAs(r);
  }
  /** Whether a fit is offered, and where people can be isn't what the room has now. */
  get offers(): boolean {
    return this.draft;
  }

  /** Back to what the room has. */
  leave(): void {
    this.draft = false;
    this.end(null);
    this.options = this.optionsNow();
    this.show();
  }
  private optionsNow(): api.FitOptions {
    const r = this.record();
    return (r && fitOptionsOf(r)) ?? api.FIT_DEFAULTS;
  }
  private reset(): void {
    this.leave();
    this.book.forget();
  }
  /** Ends the fit that runs, with what stands in its place. */
  private end(f: Fitting | null): void {
    const { run } = this;
    this.run = null;
    run?.stop();
    this.set(f);
  }
  private set(f: Fitting | null): void {
    this.fitting = f;
    this.pad.fillFaces(f?.shown?.positions ?? null);
    this.show();
  }

  // ------------------------------------------------------------------ the offer

  private edits(): readonly api.Edit[] | null {
    const r = this.record();
    if (!r || this.room === null) return null;
    const of = modelOf(r);
    const f = this.fitting;
    return this.draft && of && f?.at === 'done' && f.shown ? this.fitted(r, of, f.shown.pieces) : null;
  }
  /** What is seen stays the model; the fit is where people walk. */
  private fitted(r: api.RoomRecord, of: readonly number[], pieces: readonly api.Piece[]): readonly api.Edit[] {
    return [api.reshapeRoom(roomRefOf(this.room!), { seen: r.seen, walked: { kind: 'fit', of, options: this.options, pieces } })];
  }
  private offer(): Offer | null {
    const edits = this.edits();
    const r = this.record();
    return edits && r && this.room !== null ? offerOf(this.book, this.room, r, edits) : null;
  }
  private costNow(): RoomCost | string | null {
    return this.room === null ? null : this.book.of(this.room, []);
  }
  private canTake(): true | string | null {
    if (!this.draft) return null;
    const o = this.offer();
    return o ? canTake(o) : this.run ? TEXT.interior.space.fitting : TEXT.interior.space.noFit;
  }
  private async take(): Promise<void> {
    const o = this.offer();
    if (!o || this.room === null || this.making) return;
    const t = TEXT.interior.space.label;
    const { room } = this;
    this.making = true;
    let made = false;
    try {
      made = await commitRooms(this.d, t.fit, [room], o.edits);
    } finally {
      this.making = false;
    }
    if (made && this.room === room) this.leave();
  }

  // ------------------------------------------------------------------ what it shows

  private show(): void {
    const r = this.record();
    // Drawn walls are followed and not fitted: such a room has nothing here.
    this.element.hidden = r === null || modelOf(r) === null || !(this.draft || this.now() === 'fitted');
    if (this.room !== null && r && this.draft && !foldedAway(this.element)) this.book.want(this.room, this.offer()?.wants ?? [[]]);
    else this.book.forget();
    this.form.show();
    for (const fn of this.ranges) fn();
    this.changed();
  }

  private fitWords(): string {
    const t = TEXT.interior.space;
    const f = this.fitting;
    const r = this.record();
    if (!f || !r) return '';
    if (f.at === 'running') return f.shown ? t.coarse : t.fitting;
    if (f.at === 'dropped') return t.dropped;
    if (f.at === 'failed') return f.why ?? t.noFit;
    return downTurns(r.gravity) ? t.turned : offWords(f.shown!, this.d.ctx.units());
  }
  private poorWords(): string {
    const s = this.fitting?.at === 'done' ? this.fitting.shown : null;
    const words = s ? poorWords(s) : '';
    return words && `${words} ${TEXT.interior.space.poorEnd}`;
  }

  /** A slider: its value is written as it moves, and the fit is made as it is let go of. */
  private range(label: string, tip: string, [from, to]: readonly [number, number], step: number, key: 'headroomFt' | 'maxSlopeDeg', word: (v: number) => string, shown: () => boolean): void {
    const row = el('label', 'prop range');
    const slider = el('input');
    const value = el('span', 'value');
    slider.type = 'range';
    slider.min = String(from);
    slider.max = String(to);
    slider.step = String(step);
    slider.setAttribute('aria-label', label);
    row.title = tip;
    row.append(el('span', 'name', label), slider, value);
    this.form.element.append(row);
    let moving = false;
    const write = (v: number): void => {
      setText(value, word(v));
      slider.setAttribute('aria-valuetext', word(v));
    };
    slider.addEventListener('input', () => {
      moving = true;
      write(Number(slider.value));
    });
    slider.addEventListener('change', () => {
      moving = false;
      this.fit({ [key]: Number(slider.value) });
    });
    this.ranges.push(() => {
      row.hidden = !shown();
      if (moving) return;
      // One read from a file can lie past the slider's ends: the words say it as it is.
      slider.value = String(this.options[key]);
      write(this.options[key]);
    });
  }
}
