// SPDX-License-Identifier: MIT
// What opens under a lift on the card: a row for each stop with its room, name and door, Show the Car Here, Add a Stop, the car's size, who rides it, and the door's stored
// state. With two or more lifts crew ride, it says that all of a ship's lifts share one wait between moves. It shows the lift that is picked (InteriorState.link).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { storedOptions, storeStep } from '../../model/stored-state';
import { el, setText, syncChildren } from '../../systems/dom';
import { commitEditsOrReport, reportRefusal } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { allow, button, type Field, form, lengthField, Lines, nameField, Select, shown, Switch, type Tone } from '../joint-form';
import { commitJoint, Joints, stopsOf } from '../joint-record';
import { LiftCars } from '../lift-cars';
import { MOST_STOPS, pickedLift } from '../lift-tool';

const T = TEXT.interior.lift;

type Picked = NonNullable<ReturnType<typeof pickedLift>>;

/** One stop. */
class StopRow {
  readonly el = el('section', 'joint');
  private readonly head = el('div', 'joint-stop');
  private readonly name: Field<string>;
  private readonly door: Select;
  private readonly car: HTMLButtonElement;
  private readonly remove: HTMLButtonElement;
  private doorId: number | null = null;

  constructor(private readonly d: InteriorDeps, o: { rename(name: string): void; show(): void; remove(): void }) {
    this.name = nameField(T.name, o.rename, T.nameTip);
    this.door = new Select(TEXT.door.stored, (state) => void this.store(Number(state)), TEXT.door.storedTip);
    this.car = button(T.showCar, o.show);
    this.car.title = T.showCarTip;
    this.remove = button(T.removeStop, o.remove);
    const buttons = el('div', 'seg');
    buttons.append(this.car, this.remove);
    this.el.append(this.head, form(this.name, this.door, buttons));
  }
  show(p: Picked, i: number, here: boolean): void {
    const room = p.l.rooms[i] ?? null;
    setText(this.head, `${i + 1}. ${p.l.names[i] ?? TEXT.interior.links.gone}`);
    const s = p.made.stops[i];
    this.name.show(room === null ? null : (s?.name ?? null), `${p.l.key} ${room}`);
    this.car.classList.toggle('on', here);
    this.car.setAttribute('aria-pressed', String(here));
    this.doorId = s?.door ?? null;
    const stored = this.doorId === null ? null : api.storedStates(this.d.host().design, this.doorId);
    shown(this.door, stored !== null);
    if (stored) this.door.show(storedOptions(stored).map((x) => [String(x.value), x.label] as const), String(stored.current));
    allow(this.remove, p.l.at.length > 2 ? true : T.needsTwo);
  }
  /** The door of this stop kept in another state: a step of its own, as in the Model tab. */
  private async store(state: number): Promise<void> {
    if (this.doorId === null) return;
    const host = this.d.host();
    try {
      const step = storeStep(host.design, this.doorId, state);
      if (step) await commitEditsOrReport(host, step.label, [step.edit], this.d.ctx.status);
    } catch (e) {
      reportRefusal(e, this.d.ctx.status);
    }
  }
}

export class LiftBody {
  readonly element = el('div', 'joint-panel');
  private readonly cars: LiftCars;
  private readonly offCars: () => void;
  private readonly stops = el('div');
  private readonly rows: StopRow[] = [];
  private readonly size: Field<number>[];
  private readonly add: HTMLButtonElement;
  private readonly crew: Switch;
  private readonly lines = new Lines();

  constructor(private readonly d: InteriorDeps, private readonly joints: Joints) {
    this.cars = LiftCars.of(d);
    this.offCars = this.cars.onShown(() => this.show());
    this.size = (['width', 'depth', 'height'] as const).map((k, i) => lengthField(() => d.ctx.units(), T[k], (v) => {
      const p = this.picked();
      if (p) this.set(p, T.label.size, { size: p.size.map((x, j) => (j === i ? v : x)) as unknown as api.Vec3 });
    }, { least: 2 }));
    this.crew = new Switch(T.crew, (crew) => {
      const p = this.picked();
      if (p) this.set(p, T.label.crew, { crew });
    }, T.crewTip);
    this.add = button(T.addStop, () => {
      const p = this.picked();
      if (p) d.state.openTool('lift', { lift: p.l.key });
    });
    this.element.append(el('h4', undefined, T.stops), this.stops, form(this.add, ...this.size, this.crew, this.lines));
    this.show();
  }

  dispose(): void {
    this.offCars();
    this.element.remove();
  }

  private picked(): Picked | null {
    return pickedLift(this.d, this.joints);
  }
  private set(p: Picked, label: string, patch: api.LiftLinkPatch): void {
    void commitJoint(this.d, label, p.l.rooms, [api.setLiftLink(p.l.key, patch)]).then((made) => {
      // Refused: every field shows what the design has again.
      if (!made) this.show();
    });
  }
  /** The stops with one of them changed, or left out with null. */
  private change(i: number, label: string, to: ((s: api.LiftLinkStop) => api.LiftLinkStop) | null): void {
    const p = this.picked();
    if (!p || p.l.rooms[i] === null) return;
    const at = p.l.rooms.slice(0, i).filter((r) => r !== null).length;
    this.set(p, label, { stops: stopsOf(p.l, p.made).flatMap((s, k) => (k !== at ? [s] : to ? [to(s)] : [])) });
  }

  private row(i: number): StopRow {
    return (this.rows[i] ??= new StopRow(this.d, {
      rename: (name) => this.change(i, T.label.name, (s) => ({ ...s, name })),
      show: () => {
        const p = this.picked();
        if (p) this.cars.show(p.l, i);
      },
      remove: () => this.change(i, T.label.stops, null),
    }));
  }
  show(): void {
    const p = this.picked();
    this.element.hidden = !p;
    if (!p) return;
    const here = this.cars.stop(p.l);
    syncChildren(this.stops, p.l.at.map((_, i) => {
      const r = this.row(i);
      r.show(p, i, i === here);
      return r.el;
    }));
    this.size.forEach((f, i) => {
      f.show(p.size[i]!, p.l.key);
      shown(f, p.made.size !== null);
    });
    this.crew.show(p.l.crew);
    allow(this.add, p.l.at.length < MOST_STOPS ? true : T.tooMany);
    const riding = this.joints.all?.filter((l) => l.kind === 'lift' && l.crew).length ?? 0;
    const lines: [string, Tone][] = [];
    if (p.l.gap) lines.push([T.needsTwo, 'problem']);
    if (!p.l.crew) lines.push([T.players, 'plain']);
    if (riding > 1) lines.push([T.oneWait, 'plain']);
    this.lines.show(lines);
  }
}
