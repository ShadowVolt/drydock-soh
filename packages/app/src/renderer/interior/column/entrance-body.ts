// SPDX-License-Identifier: MIT
// What a way into the ship has on the card besides a joint's own fields: how far down it is to the ground and whether what was built reaches it; and for one that is only marked,
// what it is built with: the way down (none, ladder, ramp, stairs), with the landing gear or not, and a hangar door that vehicles can open too.
import * as api from '@drydock-soh/core/api';
import type { LinkView } from '../../../shared/interior-protocol';
import { col, outlineBox, outlineSize, placed, facing } from '../../../shared/joint-math';
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { formatLength } from '../../units';
import { partRows } from '../../view/part-rows';
import type { InteriorDeps } from '../deps';
import { dropWords } from '../entrance-tool';
import { allow, button, Choice, type Field, form, lengthField, Lines, shown, Switch, type Tone } from '../joint-form';
import { commitJoint, linkRecord, madeOf } from '../joint-record';

const T = TEXT.interior.entrance;
type By = api.WayDown['by'];

/** What a marked entrance will be built with, kept while the panel stands. */
interface Plan {
  by: By;
  width: number | null;
  withGear: boolean;
  hangar: boolean;
  vehicles: boolean;
}

/** The gear changes a ladder alone (core's way_down): a ramp and stairs come out with the door. A ship with no gear has none to wait for. */
const byGear = (d: InteriorDeps, by: By): boolean => by === 'ladder' && partRows(d.host().design).some((p) => p.type === api.PART_TYPES.LandingGear);

/** Default ground access for an entrance frame: ventral hatches with ground default to ladder, dorsal/no-ground hatches to none, vertical walls to ramp. */
function defaultBy(at: api.Mat4, drop: api.EntranceDrop | null): By {
  if (Math.abs(at[10]!) > 0.8) return at[10]! > 0.8 && drop?.groundFt !== null ? 'ladder' : 'none';
  return 'ramp';
}

export class EntranceBody {
  readonly el = el('div');
  private readonly lines = new Lines();
  private readonly by = new Choice<By>(T.down, (['none', 'ladder', 'ramp', 'stairs'] as const).map((k) => [k, T.by[k]] as const), (by) => this.set({ by }));
  private readonly width: Field<number>;
  private readonly gear = new Switch(T.withGear, (withGear) => this.set({ withGear }));
  private readonly hangar = new Switch(T.hangar, (hangar) => this.set({ hangar }), T.hangarTip);
  private readonly vehicles = new Switch(T.vehicles, (vehicles) => this.set({ vehicles }));
  private readonly buildButton: HTMLButtonElement;
  private readonly body: HTMLElement;
  private readonly plan: Plan = { by: 'ramp', width: null, withGear: true, hangar: false, vehicles: false };
  private key: string | null = null;
  private userPickedBy = false;
  private l!: LinkView;
  private open = false;
  /** How far down it is, and the design that is of. */
  private drop: { readonly key: string; readonly found: api.EntranceDrop | null; readonly mark: unknown } | null = null;
  /** What core said as it was built, until the next step. */
  private said: { readonly words: readonly string[]; readonly mark: unknown } | null = null;

  constructor(private readonly d: InteriorDeps) {
    this.width = lengthField(() => d.ctx.units(), T.wayWidth, (width) => this.set({ width }), { least: 1 });
    this.buildButton = button(T.build, () => void this.build(this.down()), 'primary');
    this.body = form(this.by, this.width, this.gear, this.hangar, this.vehicles, this.buildButton);
    this.el.append(this.lines.el, this.body);
  }

  /** Builds a marked way in with its way down: one step. */
  async build(down: api.WayDown): Promise<boolean> {
    const made = await commitJoint(this.d, T.label.build, this.l.rooms, [api.addEntrance({ link: this.l.key }, down)]);
    if (!made) return false;
    // A way down is part of the door and shows only while it is open: with the door built shut, nothing new is in sight.
    const words = [...made.notes, ...(down.by === 'none' ? [] : [TEXT.frame.wayDownShows(`${TEXT.menu.movingParts} › ${TEXT.actions['door.play']}`)])];
    this.said = { words, mark: this.d.host().mark };
    if (words.length) this.d.ctx.status(words.join(' '), 'note');
    this.show(this.l, this.open);
    return true;
  }

  show(l: LinkView, open: boolean): void {
    const at = l.at.at(-1)!;
    const isHatch = Math.abs(at[10]!) > 0.8;
    if (l.key !== this.key) {
      this.key = l.key;
      this.userPickedBy = false;
      this.drop = null;
      this.plan.by = defaultBy(at, null);
    }
    this.l = l;
    this.open = open;
    if (open) void this.measure();
    const r = linkRecord(this.d, l.key);
    const room = l.names.find((x) => x !== null) ?? null;
    const drop = this.drop?.key === l.key ? this.drop.found : null;
    if (!this.userPickedBy && isHatch && drop !== null) this.plan.by = defaultBy(at, drop);
    if (isHatch && (this.plan.by === 'ramp' || this.plan.by === 'stairs')) this.plan.by = defaultBy(at, drop);
    const lines: [string, Tone][] = [];
    if (open && drop) lines.push([dropWords(drop, (ft) => formatLength(ft, this.d.ctx.units())), drop.blocked ? 'warning' : 'plain']);
    const way = open && !l.planned && r ? madeOf(r).down : null;
    if (way && !l.gap && this.drop) lines.push(this.reaches(l, way.by, drop));
    if (l.planned && !room) lines.push([T.needsRoom, 'warning']);
    if (this.said?.mark === this.d.host().mark) lines.push(...this.said.words.map((n): [string, Tone] => [n, 'plain']));
    this.lines.show(lines);
    this.body.hidden = !open || !l.planned || !r;
    if (this.body.hidden || !r) return;
    const p = this.plan;
    this.by.can('ramp', isHatch ? T.hatchNoRamp : true);
    this.by.can('stairs', isHatch ? T.hatchNoRamp : true);
    this.by.show(p.by);
    this.width.show(p.width ?? outlineSize(r.outline)[0], l.key);
    this.gear.show(p.withGear);
    this.hangar.show(p.hangar);
    this.vehicles.show(p.vehicles);
    for (const [row, on] of [[this.width, p.by === 'ramp' || p.by === 'stairs'], [this.gear, byGear(this.d, p.by)], [this.vehicles, p.hangar]] as const) shown(row, on);
    allow(this.buildButton, room ? true : T.needsRoom);
  }

  /** Asks how far down it is at the sill, once for each state of the design. */
  private async measure(): Promise<void> {
    const host = this.d.host();
    const { mark } = host;
    if (this.drop?.mark === mark && this.drop.key === this.l.key) return;
    const l = this.l;
    const outline = linkRecord(this.d, l.key)?.outline ?? [];
    this.drop = { key: l.key, found: null, mark };
    if (!outline.length) return;
    const { min, max } = outlineBox(outline);
    const at = l.at.at(-1)!;
    const sill = facing(col(at, 2), col(at, 1), placed(at, [(min[0] + max[0]) / 2, min[1], 0]));
    const a = await host.interior<'entranceDrop'>({ kind: 'entranceDrop', at: sill });
    // The design moved on, or another one is shown: it is asked again with that.
    if (this.d.host() !== host || host.mark !== mark || this.l.key !== l.key || !a.ok) return;
    this.drop = { key: l.key, found: a.found, mark };
    this.show(this.l, this.open);
  }

  /** Whether what was built gets people to the ground: core leaves its parts out where it can't. */
  private reaches(l: LinkView, by: By, drop: api.EntranceDrop | null): [string, Tone] {
    if (by === 'none') return [T.noWay, 'plain'];
    const built = linkRecord(this.d, l.key)?.parts.some((p) => p.job === 'steps' && p.part !== null) ?? false;
    const name = T.by[by].toLowerCase();
    return built && drop !== null && drop.groundFt !== null ? [T.reaches(name), 'good'] : [T.short(name), 'warning'];
  }
  private set(to: Partial<Plan>): void {
    if ('by' in to) this.userPickedBy = true;
    Object.assign(this.plan, to);
    this.show(this.l, this.open);
  }
  private down(): api.WayDown {
    const { by, width, withGear, hangar, vehicles } = this.plan;
    return { by, ...(width !== null && (by === 'ramp' || by === 'stairs') ? { width } : {}), ...(by === 'none' ? {} : { withGear: by === 'ladder' ? withGear : true }), ...(hangar ? { hangar: { remoteVehicle: vehicles } } : {}) };
  }
}
