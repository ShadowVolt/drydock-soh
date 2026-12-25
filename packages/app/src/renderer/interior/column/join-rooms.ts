// SPDX-License-Identifier: MIT
// Joining two picked rooms by an opening, a door or a hallway, and what mends a joint that came apart: the same offers on the card and in the line under the view.
import * as api from '@drydock-soh/core/api';
import { roomRefOf, type LinkView, type RoomId } from '../../../shared/interior-protocol';
import { outlineOf } from '../../../shared/joint-math';
import { TEXT } from '../../../shared/text';
import { FloatingMenu } from '../../view/floating-menu';
import type { InteriorDeps } from '../deps';
import { corridorOptions, newRoomOptions } from '../new-room';
import { commitRooms } from '../room-edits';
import type { ToolWith } from '../state';

const T = TEXT.interior.links;
const C = TEXT.interior.corridor;

const menu = new FloatingMenu();
const DOOR: api.Vec2 = [api.DOOR_PLAY_SIZES.interior.widthFt, api.DOOR_PLAY_SIZES.interior.heightFt];

/** Joins the two picked rooms: a menu of Opening, Door and Corridor, each grayed with its reason when it can't be. */
export function joinPicked(d: InteriorDeps): void {
  void joinRooms(d);
}
async function joinRooms(d: InteriorDeps): Promise<void> {
  const { view, status } = d.ctx;
  const [a, b, more] = d.state.rooms;
  if (a === undefined || b === undefined || more !== undefined) return status(T.twoOnly, 'problem');
  const outline = outlineOf('square', DOOR);
  const refs = [roomRefOf(a), roomRefOf(b)] as const;
  const host = d.host();
  const mark = host.mark;
  const found = await host.interior<'joining'>({ kind: 'joining', rooms: refs, outline });
  if (!found.ok) return 'refused' in found ? status(found.refused, 'problem') : status(TEXT.interior.movedOn, 'warning');
  const { door, corridor } = found.found;
  const can = { door: door !== null, opening: door !== null, corridor: corridor !== null };
  const why = { door: T.notBeside, opening: T.notBeside, corridor: door ? T.beside : T.noFacing };
  const px = view.pointer ?? ([view.viewport.cssSize[0] / 2, view.viewport.cssSize[1] / 2] as const);
  const choices = (['opening', 'door', 'corridor'] as const).map((id) => ({ id, label: id === 'corridor' ? TEXT.interior.tools['interior.corridor'] : T.kinds[id], enabled: can[id], ...(can[id] ? {} : { why: why[id] }) }));
  menu.show(view.element, px, T.joinTitle, choices, (c) => {
    // The places are of the design the menu was opened on.
    if (d.host() !== host || host.mark !== mark) return status(TEXT.interior.movedOn, 'warning');
    if (c.id !== 'corridor') return void commitRooms(d, T.label.add[c.id], [a, b], [api.addRoomLink({ kind: c.id, from: refs[0], to: refs[1], at: door!, outline })]);
    void newRoomOptions(d, { corridor: true }).then((o) => {
      if (!o || host.mark !== mark) return;
      const spec: api.CorridorSpec = { join: corridor!, rooms: refs, outline, ...corridorOptions(o) };
      void commitRooms(d, C.label.add, [a, b], [api.addCorridor(spec)]);
    });
  });
}

// ------------------------------------------------------------------ a gap

/** What an offer of a gap does: the edits, or the tool it opens. */
export function gapOffer(l: LinkView, offer: LinkView['offers'][number]): { readonly edits: readonly api.Edit[] } | { readonly tool: 'steps' | 'lift'; readonly with?: ToolWith } {
  if (offer === 'join') return { edits: [api.closeGap(l.key)] };
  if (offer === 'way') return { edits: [api.findAnotherWay(l.key)] };
  // A lift with one stop left is mended by another stop of its own.
  if (offer === 'lift') return { tool: 'lift', with: l.kind === 'lift' ? { lift: l.key } : { gap: l.key } };
  return { tool: 'steps', with: { steps: offer, gap: l.key } };
}

/** The names of what a joint goes to, seen from `room`. */
export function whereTo(l: LinkView, room: RoomId | null): string {
  const others = l.names.filter((_, i) => l.rooms[i] !== room || room === null);
  const words = (l.kind === 'lift' ? others : others.slice(0, 1)).map((n) => n ?? (l.gap?.why === 'far-end-gone' ? T.gone : T.outside));
  return [...new Set(words.length ? words : l.names.slice(1, 2).map((n) => n ?? T.outside))].join(', ');
}
