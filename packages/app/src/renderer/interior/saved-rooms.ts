// SPDX-License-Identifier: MIT
// Saved rooms in the Interior tab, a section of the room panel. Save room asks for a name; in a prop library it is one
// edit of that design, and in a ship the room goes to the project library's tab, which adds it to its own document: a
// design is only ever written by the save of its own document. A room that is a copy of a saved room says so here, with
// the names it took, what it has of its own, and Revert to the saved room.
//
// Placing a saved room is Add > Prop, which lists saved rooms with the props.
import * as api from '@drydock-soh/core/api';
import { op } from '@drydock-soh/core-rs';
import { LIBRARY_FILE, type DrydockBridge, type SentRoom } from '../../shared/ipc';
import { isFound, roomRefOf, type RoomId } from '../../shared/interior-protocol';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { el, setText, syncChildren } from '../systems/dom';
import { bareMessage, reportRefusal } from '../workspaces';
import type { InteriorDeps, InteriorPanel } from './deps';
import { button, field, gray } from './fields';
import type { InteriorChange } from './state';

const isLibrary = (c: api.Companion): boolean => api.libraryOf(c) !== null;

/** What a ship sends for Save Room: the ship itself, which the library takes the rooms from. */
function shipOf(host: DocumentHost): { readonly design: Uint8Array; readonly companion: string } {
  const on = { design: host.design as never, companion: host.companion as never };
  return { design: api.saveDesign(host.design), companion: op('inside.text', { on, cursor: [0, 0, 0], layers: [] }).text };
}

/** The room a ship sent, added to this library's document as one undo step. Answers why it wasn't, for the ship's tab, or null once it is in. */
export async function takeRoom(host: DocumentHost, room: SentRoom, status: StatusFn): Promise<string | null> {
  try {
    const taken = op('inside.takeIn', { design: api.loadDesign(room.design) as never, text: room.companion });
    if (!taken.readable) {
      status(TEXT.interior.saved.notRead, 'problem');
      return TEXT.interior.saved.notRead;
    }
    // The design crosses to the worker whole, as a paste's does. The companion goes as its text, which saveRoom takes too
    // (core-rs save_room.rs, ShipInput), though its type here doesn't say so: a room sent this way has no layers' pixels.
    const companion = api.writeCompanion(taken.companion as unknown as api.Companion) as unknown as api.Companion;
    const from = { design: taken.design as unknown as api.Design, companion };
    const change = await host.edit(TEXT.interior.saved.label.save, [api.saveRoom(room.rooms, room.name, { shared: room.shared, from })]);
    status([TEXT.interior.saved.inLibrary(room.name), ...(change?.notes ?? [])].join(' '), 'note');
    return null;
  } catch (e) {
    reportRefusal(e, status);
    return e instanceof Error ? bareMessage(e.message) : String(e);
  }
}

/**
 * Takes the rooms ships send: asked when main says one is held, and whenever this tab's design becomes another, since a
 * library opened for the purpose hears of nothing. Only a library asks, and a file in the library's place that is none, so
 * that the ship's tab hears why. What became of each goes back to the tab it came from.
 */
export function receiveRooms(bridge: Pick<DrydockBridge, 'takeSentRoom' | 'roomTaken' | 'onRoomSent'>, session: { readonly host: DocumentHost; readonly path: string | null; onState(fn: () => void): () => void }, status: StatusFn): void {
  let seen: DocumentHost | null = null;
  const ask = async (): Promise<void> => {
    const host = session.host;
    const inItsPlace = session.path?.split(/[\\/]/).pop()?.toLowerCase() === LIBRARY_FILE.toLowerCase();
    if (!isLibrary(host.companion) && !inItsPlace) return;
    const room = await bridge.takeSentRoom();
    if (room) bridge.roomTaken(room.sent, await takeRoom(host, room, status));
  };
  const changed = (): void => {
    if (session.host === seen) return;
    seen = session.host;
    void ask();
  };
  bridge.onRoomSent(() => void ask());
  session.onState(changed);
  changed();
}

/** The saved room a copy's room is of, and which of its rooms; null for a room that is no copy. */
export function copyOf(c: api.Companion, design: api.Design, room: RoomId): { readonly copy: api.RoomCopy; readonly of: api.RoomCopy['rooms'][number] } | null {
  if (!Object.keys(api.placedPropsOf(c).placed).length) return null;
  for (const copy of api.roomCopies(design, c)) {
    const of = copy.rooms.find((r) => r.room === room);
    if (of) return { copy, of };
  }
  return null;
}

/** Puts a copy back to the saved room as the library has it. */
export async function revertRoom(d: InteriorDeps): Promise<void> {
  const room = d.state.activeRoom;
  if (room === null) return;
  const host = d.host();
  const found = copyOf(host.companion, host.design, room);
  if (!found) return void d.ctx.status(TEXT.interior.saved.notACopy, 'warning');
  try {
    const change = await host.edit(TEXT.interior.saved.label.revert, [api.revertPropOverrides({ placed: found.copy.placed })]);
    if (change?.notes?.length) d.ctx.status(change.notes.join(' '), 'note');
  } catch (e) {
    reportRefusal(e, d.ctx.status);
  }
}

/** What a copy of a saved room says of itself, and the way to Save room and Revert. */
export class SavedRooms implements InteriorPanel {
  readonly element = el('div', 'saved-rooms');
  private readonly copy = el('p');
  private readonly names = el('p', 'note');
  private readonly own = el('p', 'note');
  private readonly revert: HTMLButtonElement;
  private readonly start: HTMLButtonElement;

  constructor(private readonly d: InteriorDeps) {
    const t = TEXT.interior.saved;
    this.revert = button(t.revert, () => void d.ctx.actions.run('interior.revertRoom', d.ctx.view.mode));
    this.start = button(t.save, () => void d.ctx.actions.run('interior.saveRoom', d.ctx.view.mode));
    this.draw();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') || what.has('view') || what.has('design')) this.draw();
  }
  dispose(): void {
    this.element.remove();
  }

  private draw(): void {
    const { d } = this;
    const t = TEXT.interior.saved;
    const ids = d.state.rooms;
    this.element.hidden = ids.length === 0;
    if (!ids.length) return;
    let found: ReturnType<typeof copyOf> = null;
    try {
      found = ids.length === 1 ? copyOf(d.host().companion, d.host().design, ids[0]!) : null;
    } catch (e) {
      reportRefusal(e, d.ctx.status);
    }
    if (found) {
      setText(this.copy, t.copyOf(found.copy.name));
      setText(this.names, t.took(Object.entries(found.copy.names).map(([was, now]) => t.renamed(was, now))));
      setText(this.own, t.own(found.of.own.map((k) => t.parts[k])));
    }
    this.names.hidden = !found || !Object.keys(found.copy.names).length;
    this.own.hidden = !found || !found.of.own.length;
    gray(this.start, ids.some(isFound) ? t.keepFirst : null, TEXT.keymap['interior.saveRoom'].what);
    syncChildren(this.element, [...(found ? [this.copy, this.names, this.own, this.revert] : []), this.start]);
  }
}

/** Save room's choices, in the tool slot: the name, and the names every copy keeps. It is for the rooms picked as it opened, and closes with that pick. */
export class SaveRoomForm implements InteriorPanel {
  readonly element = el('div', 'saved-rooms');
  private readonly name = el('input');
  private readonly shared = el('input');
  /** Why there is nowhere to save to, with the way to a folder. */
  private readonly folder = el('div');
  private readonly of: string;
  /** The names to keep as the form opened with them: left as they are, they aren't sent, and the saved room keeps its own. */
  private readonly had: string;

  constructor(private readonly d: InteriorDeps, private readonly shut: () => void) {
    const t = TEXT.interior.saved;
    this.name.type = this.shared.type = 'text';
    this.shared.placeholder = t.sharedPlaceholder;
    const buttons = el('div', 'buttons');
    buttons.append(button(t.confirm, () => void this.save()), button(t.cancel, () => this.shut()));
    this.element.append(el('div', 'tool-title', TEXT.actions['interior.saveRoom']), field(t.name, this.name), field(t.shared, this.shared, t.sharedTip), this.folder, buttons);
    this.folder.hidden = true;
    this.folder.append(el('p', 'bad', t.needsFolder), button(TEXT.props.openFolderButton, () => void d.ctx.actions.run('file.openFolder', d.ctx.view.mode)));
    for (const i of [this.name, this.shared]) {
      i.addEventListener('keydown', (e) => {
        if (e.key === 'Enter') void this.save();
        else if (e.key === 'Escape') this.shut();
        else return;
        e.preventDefault();
        e.stopPropagation();
      });
    }
    const room = d.state.activeRoom;
    const saved = this.savedAs();
    this.of = d.state.rooms.join();
    this.name.value = saved?.name ?? (room === null ? '' : (d.state.row(room)?.name ?? ''));
    this.shared.value = this.had = saved?.shared.join(', ') ?? '';
  }

  shown(): void {
    this.name.focus();
    this.name.select();
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('rooms') && this.d.state.rooms.join() !== this.of) this.shut();
  }
  dispose(): void {
    this.element.remove();
  }

  /** What these rooms are saved as in this library already; null in a ship. */
  private savedAs(): api.SavedRoom | null {
    const { design, companion } = this.d.host();
    if (!isLibrary(companion)) return null;
    const ids = this.d.state.rooms;
    try {
      return api.savedRooms(design, companion).find((s) => s.rooms.some((r) => ids.includes(r.key))) ?? null;
    } catch (e) {
      reportRefusal(e, this.d.ctx.status);
      return null;
    }
  }

  private async save(): Promise<void> {
    const { d } = this;
    const t = TEXT.interior.saved;
    const name = this.name.value.trim();
    if (!name) return void d.ctx.status(t.needsName, 'warning');
    const rooms = d.state.rooms.flatMap((id) => (isFound(id) ? [] : [id]));
    if (!rooms.length) return void d.ctx.status(t.keepFirst, 'warning');
    const shared = this.shared.value.split(',').map((s) => s.trim()).filter(Boolean);
    const host = d.host();
    try {
      if (isLibrary(host.companion)) {
        const change = await host.edit(t.label.save, [api.saveRoom(rooms.map(roomRefOf), name, this.shared.value === this.had ? {} : { shared })]);
        d.ctx.status([t.inLibrary(name), ...(change?.notes ?? [])].join(' '), 'note');
      } else {
        const sent = await window.drydock.sendRoom({ ...shipOf(host), rooms, name, shared });
        this.folder.hidden = sent.ok || sent.reason !== 'noProject';
        if (!sent.ok) {
          if (sent.reason !== 'cancelled') d.ctx.status(sent.reason === 'noProject' ? t.needsFolder : sent.reason, 'problem');
          return;
        }
        // Main says here what became of it once the library's tab has told (roomTaken).
        d.ctx.status(t.onItsWay(name), 'note');
      }
      this.shut();
    } catch (e) {
      reportRefusal(e, d.ctx.status);
    }
  }
}
