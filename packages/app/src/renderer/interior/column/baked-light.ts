// SPDX-License-Identifier: MIT
// Baked light: bakes the light of lamps and panels into the glow of a room's corners, takes it off again, and keeps the windows and
// seats of a Dim room bright. For the picked rooms, or for picked objects in them. It stands under the card's "Light", in the column for picked objects, and as a form in the
// tool slot on the other tabs.
//
// The game gives a room one even light and no lamps, so light with a place has to be in the ship's own faces. A bake writes the glow
// that corners store, never paint and never a texture's pixels, and Clear takes off just what it wrote. A bake takes a while in a
// large room: it is worked out ahead in slices, with a way to stop, and only then made, as one step.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type InteriorAsks, type RoomId } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import { rowOf } from '../../view/part-rows';
import { bareMessage, commitEditsOrReport, reportRefusal } from '../../workspaces';
import { foldedAway, onFold } from '../costs';
import type { InteriorDeps, InteriorPanel } from '../deps';
import { INK, Sketchpad, type Stroke } from '../draw';
import { button, Check, field, gray, TypedField } from '../fields';
import { Follower } from '../follow';
import { commitRooms, roomsLocked } from '../room-edits';
import type { InteriorChange } from '../state';

type Facts = InteriorAsks['roomLight']['answer'];
/** The most a light can be made stronger (core-rs: room_light.rs). */
const STRONGEST = 10;

/** Whether "Set these rooms to Dim" starts ticked: when a picked room isn't Dim, as baked light hardly shows in a brighter one. */
export const dimTicked = (facts: Pick<Facts, 'dim'> | null, chosen: boolean | null): boolean => (facts === null || facts.dim ? false : (chosen ?? true));

/** The strength typed, 0 to 10; or why it is none. */
export function typedStrength(text: string): number | string {
  const n = Number(text.trim().replace(',', '.'));
  return text.trim() !== '' && n >= 0 && n <= STRONGEST ? n : TEXT.interior.light.notAStrength(STRONGEST);
}

/** What a fix's outline is drawn as: whole and lit up while it is ticked, dashed and quiet while it isn't, and quiet once it is made. */
export function fixStrokes(fixes: readonly api.DimFix[], off: ReadonlySet<string>): Stroke[] {
  return fixes.flatMap((f) => {
    const on = !f.made && !off.has(f.key);
    const out: Stroke[] = [];
    for (let i = 0; i + 1 < f.outline.length; i += 2) out.push({ points: [f.outline[i]!, f.outline[i + 1]!], color: on ? INK.shape : INK.quiet, dashed: !on && !f.made });
    return out;
  });
}

interface FixRow {
  readonly root: HTMLElement;
  readonly check: Check;
  readonly note: HTMLElement;
  readonly remove: HTMLButtonElement;
}

/** Takes the baked light off `on`, one step. */
export const clearLight = (d: InteriorDeps, on: api.BakeOn): Promise<void> => commitLight(d, TEXT.interior.light.label.clear, api.clearBakedLight(on));

/** Light is baked onto a room Drydock doesn't keep track of as well: its parts stay whose they are, so nothing is asked. */
async function commitLight(d: InteriorDeps, label: string, edit: api.Edit): Promise<void> {
  const host = d.host();
  await commitEditsOrReport(host, label, () => api.handEdits([edit], host.companion), d.ctx.status, (notes) => notes.join(' ') || null);
}

/** How the next bake goes, kept while the window is open: the panel's and the form's are one. */
const how = { strength: 1, bounce: true, turned: true };

export class BakedLight implements InteriorPanel {
  readonly element = el('div', 'light-panel');
  private readonly strength: TypedField<string>;
  private readonly bounce: Check;
  private readonly turned: Check;
  private readonly dim: Check;
  private readonly found = el('p', 'note');
  private readonly bakeButton: HTMLButtonElement;
  private readonly clearButton: HTMLButtonElement;
  private readonly stopButton: HTMLButtonElement;
  private readonly progress = el('p', 'note');
  private readonly notes = el('div');
  private readonly head = el('div', 'head', TEXT.interior.light.fixes);
  private readonly list = el('div', 'dim-fixes');
  private readonly makeButton: HTMLButtonElement;
  private readonly rows = new Map<string, FixRow>();
  private readonly pad: Sketchpad;

  /** What the user said of Dim for the rooms picked now; null: nothing yet. */
  private chosenDim: boolean | null = null;
  private facts: Facts | null = null;
  private refused = '';
  private fixes: readonly api.DimFix[] = [];
  /** The fixes the user unticked. */
  private readonly off = new Set<string>();
  private target = '';
  private baking: { stopped: boolean } | null = null;
  private making = false;
  private readonly factsOf: Follower<'roomLight'>;
  private readonly fixesOf: Follower<'dimFixes'>;
  private readonly offs: (() => void)[];

  /** `of`: what it is about; left out, whichever is picked. On the tab the rooms have it on their card, and objects in the column. */
  constructor(private readonly d: InteriorDeps, private readonly of?: 'rooms' | 'objects') {
    const t = TEXT.interior.light;
    this.pad = new Sketchpad(d, 'dim fixes');
    this.strength = new TypedField<string>({
      take: (text) => {
        const n = typedStrength(text);
        if (typeof n === 'string') return n;
        how.strength = n;
        this.draw();
        return null;
      },
    });
    this.bounce = new Check(t.bounce, (on) => void (how.bounce = on), t.bounceTip);
    this.turned = new Check(t.turned, (on) => void (how.turned = on), t.turnedTip);
    this.dim = new Check(t.dim, (on) => {
      this.chosenDim = on;
      this.draw();
    });
    this.bakeButton = button(TEXT.actions['interior.bakeLight'], () => this.run('interior.bakeLight'));
    this.clearButton = button(TEXT.actions['interior.clearLight'], () => this.run('interior.clearLight'));
    this.stopButton = button(t.stop, () => {
      if (this.baking) this.baking.stopped = true;
    });
    this.makeButton = button(t.makeThese, () => void this.makeFixes());
    this.makeButton.title = t.makeTheseTip;
    this.progress.setAttribute('aria-live', 'polite');
    this.factsOf = new Follower<'roomLight'>({
      host: () => d.host(),
      ask: () => (this.awake ? { kind: 'roomLight', on: this.on() } : null),
      got: (f) => {
        [this.facts, this.refused] = [f, ''];
        this.draw();
      },
      failed: (why) => {
        [this.facts, this.refused] = [null, why];
        this.draw();
      },
    });
    this.fixesOf = new Follower<'dimFixes'>({
      host: () => d.host(),
      ask: () => {
        const room = this.oneRoom();
        return room !== null && this.awake ? { kind: 'dimFixes', room: roomRefOf(room) } : null;
      },
      got: (f) => {
        this.fixes = this.oneRoom() === null ? [] : f;
        this.draw();
      },
      failed: () => {
        this.fixes = [];
        this.draw();
      },
    });
    this.offs = [onFold(this.element, () => this.follow(true)), d.ctx.selection.onChange(() => this.follow(false))];
    this.follow(true);
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('design') || what.has('view')) this.follow(what.has('design'));
  }

  dispose(): void {
    if (this.baking) this.baking.stopped = true;
    this.strength.enter();
    this.factsOf.stop();
    this.fixesOf.stop();
    for (const off of this.offs) off();
    this.pad.dispose();
    this.element.remove();
  }

  // ------------------------------------------------------------------ what it is about

  /** The rooms picked, or the picked objects that a room's light falls on. */
  private on(): api.BakeOn {
    const { rooms } = this.d.state;
    return rooms.length ? rooms.map(roomRefOf) : this.objects().map((part) => ({ part }));
  }
  private objects(): readonly number[] {
    const design = this.d.host().design;
    return this.d.ctx.selection.ids.filter((id) => ['Room', 'Mesh'].includes(rowOf(design, id)?.typeName ?? ''));
  }
  private oneRoom(): RoomId | null {
    return this.d.state.rooms.length === 1 ? this.d.state.activeRoom : null;
  }
  private get awake(): boolean {
    return !this.element.hidden && !foldedAway(this.element);
  }

  /** The pick or the design may have changed: another pick starts with nothing chosen. */
  private follow(stepped: boolean): void {
    const { rooms } = this.d.state;
    const target = rooms.length ? `rooms ${rooms.join(' ')}` : `parts ${this.objects().join(' ')}`;
    const another = target !== this.target;
    if (another) {
      this.target = target;
      this.chosenDim = null;
      this.facts = null;
      this.refused = '';
      this.fixes = [];
      this.off.clear();
    }
    this.element.hidden = target === 'parts ' || (this.of !== undefined && (this.of === 'rooms') !== rooms.length > 0) || (rooms.length > 0 && roomsLocked(this.d.host().companion) !== null);
    this.draw();
    if (another || stepped) {
      this.factsOf.changed();
      this.fixesOf.changed();
    }
  }

  // ------------------------------------------------------------------ baking

  private run(a: 'interior.bakeLight' | 'interior.clearLight'): void {
    if (a === 'interior.bakeLight') void this.bake();
    else void this.clear();
  }

  /** Bakes the light of what is picked: worked out ahead, then made as one step. */
  async bake(): Promise<void> {
    const { d } = this;
    const { status } = d.ctx;
    const t = TEXT.interior.light;
    if (this.baking) return;
    this.strength.enter();
    const host = d.host();
    const mark = host.mark;
    const on = this.on();
    const { rooms } = d.state;
    const opts: api.BakeRoomLightOptions = { ...how, ...(rooms.length ? { dim: await this.toDim(on) } : {}) };
    const mine = { stopped: false };
    this.baking = mine;
    this.draw();
    try {
      for (;;) {
        const a = await host.interior<'bakeStep'>({ kind: 'bakeStep', on, opts });
        if (mine.stopped) return status(t.stopped);
        if (d.host() !== host || host.mark !== mark || (!a.ok && 'stale' in a)) return status(TEXT.interior.movedOn, 'warning');
        if (!a.ok) return status(bareMessage(a.refused), 'problem');
        const { done, of } = a.found;
        setText(this.progress, t.baking(of > 0 ? Math.floor((done / of) * 100) : 100));
        if (done >= of) break;
      }
      await commitLight(d, t.label.bake, api.bakeRoomLight(on, opts));
    } catch (e) {
      reportRefusal(e, status);
    } finally {
      this.baking = null;
      this.draw();
    }
  }

  /** Takes the baked light off what is picked. */
  async clear(): Promise<void> {
    if (!this.baking) await clearLight(this.d, this.on());
  }

  /** As its box shows; from a menu, with the panel folded away, how the rooms are has to be asked first. */
  private async toDim(on: api.BakeOn): Promise<boolean> {
    if (this.facts === null) {
      const a = await this.d.host().interior<'roomLight'>({ kind: 'roomLight', on });
      if (a.ok) this.facts = a.found;
    }
    return dimTicked(this.facts, this.chosenDim);
  }

  // ------------------------------------------------------------------ the fixes of a Dim room

  private wanted(): readonly api.DimFix[] {
    return this.fixes.filter((f) => !f.made && !this.off.has(f.key));
  }
  private async makeFixes(): Promise<void> {
    const room = this.oneRoom();
    const keys = this.wanted().map((f) => f.key);
    if (room !== null && keys.length) await this.change(room, TEXT.interior.light.label.fixes, api.applyDimFixes(roomRefOf(room), keys));
  }
  private async takeAway(key: string): Promise<void> {
    const room = this.oneRoom();
    if (room !== null) await this.change(room, TEXT.interior.light.label.remove, api.removeDimFix(roomRefOf(room), key));
  }
  private async change(room: RoomId, label: string, edit: api.Edit): Promise<void> {
    if (this.making) return;
    this.making = true;
    this.draw();
    try {
      await commitRooms(this.d, label, [room], [edit]);
    } finally {
      this.making = false;
      this.draw();
    }
  }

  // ------------------------------------------------------------------ drawing

  private draw(): void {
    const t = TEXT.interior.light;
    const { facts } = this;
    const rooms = this.d.state.rooms.length;
    const busy = this.baking !== null;
    this.strength.show(String(how.strength), 'strength', busy ? t.busy : null);
    this.bounce.show(how.bounce, busy ? t.busy : null);
    this.turned.show(how.turned, busy ? t.busy : null);
    this.dim.show(dimTicked(facts, this.chosenDim), busy ? t.busy : facts === null || facts.dim ? '' : null);
    this.dim.element.title = facts?.dim ? t.dimAlready : t.dimTip;
    setText(this.found, facts ? t.found(facts.lights.faces, facts.lights.parts) : this.refused);
    this.found.title = t.foundTip;
    gray(this.bakeButton, busy ? t.busy : null, t.bakeTip);
    gray(this.clearButton, busy ? t.busy : facts && !facts.baked ? t.nothingBaked : null, t.clearTip);
    this.stopButton.hidden = this.progress.hidden = !busy;
    if (!busy) setText(this.progress, '');
    syncChildren(this.notes, (facts?.notes ?? []).map((n) => el('p', 'note', n)));

    const keys = new Set(this.fixes.map((f) => f.key));
    for (const key of [...this.rows.keys()]) if (!keys.has(key)) this.rows.delete(key);
    syncChildren(this.list, this.fixes.map((f) => this.row(f).root));
    const some = this.fixes.length > 0;
    this.head.hidden = this.list.hidden = !some;
    this.makeButton.hidden = !this.fixes.some((f) => !f.made);
    gray(this.makeButton, this.making ? t.busy : this.wanted().length ? null : t.noneTicked, t.makeTheseTip);
    this.pad.lines(this.awake ? fixStrokes(this.fixes, this.off) : []);

    const acts = this.acts;
    syncChildren(acts, [this.bakeButton, this.clearButton, this.stopButton]);
    syncChildren(this.element, [this.strengthRow, this.bounce.element, this.turned.element, ...(rooms ? [this.dim.element] : []), this.found, acts, this.progress, this.notes, this.head, this.list, this.makeButton]);
  }
  private readonly acts = el('div', 'buttons');
  private strengthMade: HTMLElement | null = null;
  private get strengthRow(): HTMLElement {
    return (this.strengthMade ??= field(TEXT.interior.light.strength, this.strength.element, TEXT.interior.light.strengthTip));
  }

  private row(f: api.DimFix): FixRow {
    const t = TEXT.interior.light;
    let r = this.rows.get(f.key);
    if (!r) {
      const { key } = f;
      r = {
        root: el('div', 'dim-fix'),
        check: new Check(t.kinds[f.kind], (on) => {
          if (on) this.off.delete(key);
          else this.off.add(key);
          this.draw();
        }),
        note: el('p', 'note'),
        remove: button(t.takeAway, () => void this.takeAway(key)),
      };
      r.remove.title = t.takeAwayTip;
      r.root.append(r.check.element, r.note, r.remove);
      this.rows.set(key, r);
    }
    r.check.show(f.made || !this.off.has(f.key), f.made ? t.made : this.making ? t.busy : null);
    r.check.element.title = f.made ? t.made : '';
    setText(r.note, `${f.note} ${(f.made ? t.costs : t.wouldCost)(f.cost.parts, f.cost.faces, f.cost.bytes)}`);
    r.remove.hidden = !f.made;
    r.remove.disabled = this.making;
    return r;
  }
}
