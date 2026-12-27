// SPDX-License-Identifier: MIT
// What the window's own actions do while rooms are picked in Interior: Duplicate and Duplicate Linked, Unlink, Group and Ungroup (and why Copy doesn't), by key and by menu as with parts. Each takes
// the action only then, and leaves it to the parts otherwise.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import type { ActionHandler } from '../../actions/registry';
import { firstName } from '../../actions/group-actions';
import { FloatingMenu } from '../../view/floating-menu';
import { groupsOf } from '../../view/things';
import type { InteriorDeps } from '../deps';
import { commitRooms } from '../room-edits';
import { linked } from './menu';
import { refsOf } from './rooms-place';

/** Registers them for as long as `on` says; the answer takes them out. */
export function registerRoomActions(d: InteriorDeps, on: () => boolean): () => void {
  const t = TEXT.interior.hands;
  const { ctx, state } = d;
  const menu = new FloatingMenu();
  const takes = (): boolean => on() && state.rooms.length > 0 && !ctx.selection.ids.length && !ctx.view.edit.on;
  const groups = (): ReturnType<typeof groupsOf> => groupsOf(d.host().companion);
  /** The groups that are of the picked rooms and nothing else. */
  const whole = (): readonly string[] => Object.entries(groups()).flatMap(([key, g]) => (g.rooms?.length && !g.parts.length && g.rooms.every((r) => state.rooms.includes(r)) ? [key] : []));
  const add = (id: Parameters<typeof ctx.actions.register>[0], run: NonNullable<ActionHandler['run']>, available: ActionHandler['available'] = () => true): (() => void) => ctx.actions.register(id, { takes, available, run }, 'object');
  const offs = [
    // There is no clipboard for rooms: Duplicate is how one is copied, and Copy says so.
    add('object.copy', () => undefined, () => t.noCopy),
    add('object.duplicate', () => ctx.view.duplicate(false)),
    add('object.duplicateLinked', () => ctx.view.duplicate(true)),
    add('object.unlink', () => {
      const rooms = linked(d);
      void commitRooms(d, t.label.unlink(rooms.length), rooms, [api.unlinkRooms(refsOf(rooms))]);
    }, () => (linked(d).length ? true : t.notLinked)),
    add('object.group', (at) => {
      const host = d.host();
      const rooms = [...state.rooms];
      const px = at ?? ctx.view.pointer ?? [ctx.view.viewport.cssSize[0] / 2, ctx.view.viewport.cssSize[1] / 2];
      menu.show(ctx.view.element, px, t.groupTitle, [{ id: 'name', label: TEXT.things.groupButton, enabled: true, field: { value: firstName(groups()), tip: TEXT.things.nameTip } }], (_c, typed) => {
        if (d.host() === host) void commitRooms(d, t.label.group, rooms, [api.groupRooms(refsOf(rooms), typed?.trim() || firstName(groups()))]);
      });
    }, () => {
      const same = whole().find((key) => groups()[key]!.rooms!.length === state.rooms.length);
      return same === undefined ? true : t.alreadyGroup(groups()[same]!.name);
    }),
    add('object.ungroup', () => void commitRooms(d, t.label.ungroup, [], whole().map((key) => api.ungroup(key))), () => (whole().length ? true : t.notGroup)),
  ];
  return () => {
    menu.close();
    for (const off of offs) off();
  };
}
