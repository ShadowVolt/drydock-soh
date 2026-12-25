// SPDX-License-Identifier: MIT
// The card's "Equipment": a line for each use of the room with what is wrong with it and, for a station, its module; and the storage people reach from it. A new use comes
// from the shelf (addUse). Crew roles lead to the Systems tab. A hangar has Try a Ship in It.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type RoomId, type RoomUse } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import { el, setText, syncChildren } from '../../systems/dom';
import { ModuleRow } from '../../systems/module-row';
import { deleteParts } from '../../view/context-menu';
import { partWords } from '../../view/part-names';
import { rowOf } from '../../view/part-rows';
import { nameIn } from '../../view/picking';
import type { InteriorDeps } from '../deps';
import { button, Choice, field } from '../fields';
import { Follower } from '../follow';
import { frameWorked, isManned } from '../operator-place';
import { commitRooms } from '../room-edits';
import { RoomLook } from '../room-look';
import type { InteriorChange } from '../state';
import { ATTACHABLE, attachedTo, objectName, showInSystems, typeTitle } from '../things/attach-tool';
import type { CardRow, MakeRow } from './card-row';
import { ofAll, setRooms, waiting } from './room-set';

/** A room's access in the game: its low four bits are the storage reached from it. The high ones, who may be put there, are kept as they are. */
export const STORAGE = 0x0f;
/** The kinds of storage by their number, in the user's words. */
export function storages(): readonly { readonly value: string; readonly label: string }[] {
  const names: Readonly<Record<string, string>> = TEXT.interior.room.storageNames;
  return (api.CHOICES.hold ?? []).map((x, i) => ({ value: String(i), label: names[x] ?? x }));
}

/** What core says of an engineer's station with no module (rust interior/uses.rs), word for word: it is known by this, and shown in the app's own words (TEXT.interior.uses.engineerTunes). */
export const CORE_ENGINEER_TUNES = "The engineer keeps the engines in tune from here. A module is an FTL drive; without one the ship can't go faster than light.";

/** What the closed row says: what is wrong first, then what is there by kind: "Station, 4 berths, Pantry". */
export function usesWords(lines: readonly Pick<UseLine, 'kind' | 'troubles' | 'count'>[], storage: string | null): string {
  const [t, c] = [TEXT.interior.uses, TEXT.interior.card.uses];
  const by = new Map<api.UseKind, number>();
  for (const l of lines) by.set(l.kind, (by.get(l.kind) ?? 0) + l.count);
  const wrong = lines.filter((l) => l.troubles.some((x) => x !== CORE_ENGINEER_TUNES)).length;
  const what = [...[...by].map(([kind, n]) => c.many(t.kinds[kind], n)), ...(storage === null ? [] : [storage])];
  return [...(wrong ? [`${c.wrong(wrong)}.`] : []), what.join(', ')].filter(Boolean).join(' ') || c.nothing;
}

/** A line of the list: a station or a seat has its own, as each has an operator; other uses of one name stand in one, with their number. */
interface UseLine {
  readonly key: string;
  readonly kind: api.UseKind;
  readonly name: string;
  readonly troubles: readonly string[];
  readonly parts: readonly number[];
  readonly count: number;
}

class UsesRow implements CardRow {
  readonly id = 'uses';
  readonly element = el('div', 'uses-panel');
  private readonly none = el('p', 'message', TEXT.interior.uses.none);
  private readonly list = el('div', 'lines');
  private readonly failed = el('p', 'refused');
  private readonly lines = new Map<string, { readonly root: HTMLElement; readonly words: HTMLElement; readonly at: HTMLElement; readonly troubles: HTMLElement; readonly buttons: HTMLElement; module: ModuleRow | null; remove: HTMLButtonElement | null; line: UseLine }>();
  private uses: readonly RoomUse[] = [];
  private of: RoomId | null = null;
  private readonly follower: Follower<'uses'>;

  private readonly storage: Choice<string>;
  private readonly storageRow: HTMLElement;
  private readonly held: ReturnType<typeof RoomLook.hold>;

  constructor(private readonly d: InteriorDeps, private readonly again: () => void) {
    const t = TEXT.interior.room;
    this.held = RoomLook.hold(d, () => this.draw());
    this.storage = new Choice<string>((v) => void setRooms(d, this.held.look, (r) => ({ access: (r.access & ~STORAGE) | Number(v) }), t.label.set(t.setWhat.storage), true).then(() => this.draw()));
    this.storage.element.dataset.field = 'storage';
    this.storageRow = field(t.storage, this.storage.element, t.storageTip);
    this.follower = new Follower<'uses'>({
      host: () => d.host(),
      ask: () => (this.room() === null ? null : { kind: 'uses', room: roomRefOf(this.room()!) }),
      got: (u) => {
        this.uses = u;
        this.of = this.room();
        this.failed.hidden = true;
        this.draw();
      },
      failed: (why) => {
        setText(this.failed, why);
        this.failed.hidden = false;
      },
    });
    this.failed.hidden = true;
    this.element.append(this.failed, this.none, this.list, this.storageRow);
    this.follower.changed();
    this.draw();
  }

  says(): string | null {
    const { state } = this.d;
    const { uses } = this;
    const looks = state.rooms.every((id) => state.row(id)?.kind === 'look-only');
    if (looks && !uses.length) return null;
    const kind = ofAll(this.d, this.held.look, (r) => String(r.access & STORAGE));
    return usesWords(this.of === this.room() ? this.linesOf(uses) : [], kind === 'mixed' || kind === '0' ? null : (storages()[Number(kind)]?.label ?? null));
  }
  update(what: ReadonlySet<InteriorChange>): void {
    this.held.look.update(what);
    if (what.has('rooms') || what.has('view') || what.has('design')) this.follower.changed();
    if (what.has('rooms') || what.has('view') || what.has('game') || what.has('tool')) this.draw();
  }

  dispose(): void {
    for (const e of this.lines.values()) e.module?.dispose();
    this.follower.stop();
    this.held.drop();
    this.element.remove();
  }

  /** The one picked room, or null: a use belongs to one room. */
  private room(): RoomId | null {
    const { rooms } = this.d.state;
    return rooms.length === 1 ? rooms[0]! : null;
  }

  private draw(): void {
    const id = this.room();
    const row = id === null ? null : this.d.state.row(id);
    const uses = this.of === id ? this.uses : [];
    // Nobody walks in a room for looks, so it isn't asked what it does; what somebody put there anyway is listed.
    this.storageRow.hidden = row?.kind === 'look-only';
    this.storage.show(storages(), ofAll(this.d, this.held.look, (r) => String(r.access & STORAGE)), waiting(this.d, this.held.look));
    const lines = this.linesOf(uses);
    this.none.hidden = lines.length > 0 || id === null || this.of !== id;
    for (const [key, e] of [...this.lines]) {
      if (lines.some((l) => l.key === key)) continue;
      e.module?.dispose();
      this.lines.delete(key);
    }
    syncChildren(this.list, lines.map((l) => this.lineEl(l)));
    this.again();
  }

  private linesOf(uses: readonly RoomUse[]): readonly UseLine[] {
    const { companion, design } = this.d.host();
    const numbers = this.d.state.gameParts;
    const out = new Map<string, UseLine>();
    for (const u of uses) {
      if (u.kind === 'storage') continue; // it has its field
      const part = u.parts[0];
      const type = part === undefined ? undefined : rowOf(design, part)?.type;
      const kind = (part === undefined ? null : nameIn(companion, part)) ?? (type === undefined ? (u.name ?? '') : typeTitle(type));
      const own = u.kind === 'station' || u.kind === 'seat';
      const plain = u.kind === 'hangar' || u.kind === 'pads' ? '' : kind;
      // Core names a door by its number, which is shown only with the game's parts.
      const troubles = numbers ? u.troubles : u.troubles.map((x) => x.replace(/^Door \d+/, TEXT.interior.uses.aDoor));
      const attached = part === undefined ? undefined : attachedTo(this.d, part);
      const key = JSON.stringify([u.kind, plain, troubles, attached ?? null, own || numbers ? part : null]);
      const had = out.get(key);
      // One by itself is told from the others of its kind; several alike stand in one line, by their kind.
      const one = plain !== '' && part !== undefined ? (partWords(design, companion, part) ?? plain) : plain;
      out.set(key, had ? { ...had, name: plain, parts: [...had.parts, ...u.parts], count: had.count + 1 } : { key, kind: u.kind, name: one, troubles, parts: u.parts, count: 1 });
    }
    return [...out.values()];
  }

  private lineEl(l: UseLine): HTMLElement {
    const t = TEXT.interior.uses;
    let e = this.lines.get(l.key);
    if (!e) {
      const made = { root: el('div', 'use-line'), words: el('span', 'words'), at: el('p', 'note'), troubles: el('div', 'troubles'), buttons: el('div', 'buttons'), module: null as ModuleRow | null, remove: null as HTMLButtonElement | null, line: l };
      made.root.append(made.words, made.at, made.troubles, made.buttons);
      const parts = (): readonly number[] => made.line.parts;
      const { d } = this;
      made.buttons.append(button(t.show, () => {
        // Berths and posts are the game's side: with it out of sight they are looked at, not picked, and the room stays picked.
        const { view, selection } = d.ctx;
        const peeked = view.shown.peek(parts());
        const seen = parts().filter((p) => !peeked.includes(p));
        if (seen.length) selection.set(seen);
        const box = view.scene.boxOf(parts());
        const [first] = parts();
        if (box && first !== undefined && seen.length === 1 && isManned(rowOf(d.host().design, first)?.type ?? -1)) void frameWorked(d, first, box);
        else if (box) view.frameOn(box);
        d.ctx.status(peeked.length ? TEXT.interior.problems.peeked : '');
      }));
      // Pads and a hangar's door are set elsewhere.
      if (l.parts.length && l.kind !== 'pads' && l.kind !== 'hangar') {
        const remove = button(t.remove(l.count), () => deleteParts(d.host(), { whole: parts(), alone: true }, d.ctx.status));
        remove.title = t.removeTip;
        made.buttons.append((made.remove = remove));
      }
      if (ATTACHABLE.has(l.kind) && l.parts.length === 1) {
        const on = attachedTo(d, l.parts[0]!) !== undefined;
        made.buttons.append(on ? button(t.detach, () => void this.detach(parts()[0]!)) : button(t.attach, () => d.state.openTool('attach', { part: parts()[0]! })));
      }
      if (l.kind === 'station' || l.kind === 'seat' || l.kind === 'pads') made.buttons.append(button(t.systems, () => showInSystems(d, parts())));
      if (l.kind === 'hangar') made.buttons.append(button(TEXT.actions['interior.tryShip'], () => void d.ctx.actions.run('interior.tryShip', d.ctx.view.mode)));
      if (l.kind === 'station' || l.kind === 'seat') {
        // The same choice as at its slider in Systems, folded behind the module's name.
        const box = el('details', 'use-module');
        const now = el('summary');
        made.module = new ModuleRow({ host: () => d.host(), status: d.ctx.status });
        box.append(now, made.module.element);
        made.root.append(box);
      }
      this.lines.set(l.key, (e = made));
    }
    e.line = l;
    // The button stays while the line's count changes.
    if (e.remove) setText(e.remove, t.remove(l.count));
    const kind = t.kinds[l.kind];
    setText(e.words, [l.name === '' ? kind : l.kind === 'seat' ? `${kind}: ${l.name}` : l.name, ...(l.count > 1 ? [`× ${l.count}`] : [])].join(' '));
    const to = l.parts[0] === undefined ? undefined : attachedTo(this.d, l.parts[0]);
    setText(e.at, to === undefined ? '' : t.attachedTo(objectName(this.d, to)));
    e.at.hidden = to === undefined;
    if (e.module) {
      e.module.show(l.parts);
      const id = l.parts[0] === undefined ? null : (api.partModule(this.d.host().design, l.parts[0])?.module ?? null);
      const box = e.root.querySelector<HTMLElement>('.use-module')!;
      box.hidden = id === null;
      if (id !== null) setText(box.querySelector('summary')!, `${TEXT.systems.partModule.head}: ${id === 0 ? TEXT.systems.partModule.none : (api.moduleInfo(id)?.name ?? '')}`);
    }
    if (e.troubles.childElementCount !== l.troubles.length) e.troubles.replaceChildren(...l.troubles.map((x) => (x === CORE_ENGINEER_TUNES ? el('p', 'note', t.engineerTunes) : el('p', 'trouble', x))));
    return e.root;
  }

  private async detach(part: number): Promise<void> {
    const room = this.room();
    if (room !== null) await commitRooms(this.d, TEXT.interior.uses.label.detach, [room], [api.attachUse(part, null)]);
  }
}

export const usesRow: MakeRow = (d, again) => new UsesRow(d, again);
