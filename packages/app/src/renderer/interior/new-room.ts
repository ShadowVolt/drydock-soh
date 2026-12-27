// SPDX-License-Identifier: MIT
// What a new room comes with: the user's settings for walls, textures and light. Every tool that makes a room asks here.
import type * as api from '@drydock-soh/core/api';
import type { Settings } from '../../shared/ipc';
import { TEXT } from '../../shared/text';
import { appSettings, changeSettings, settingsSoFar } from './app-settings';
import type { InteriorDeps } from './deps';
import type { ToolForm } from './tool-form';

/** How a new room comes by its options. */
export interface NewRoomHow {
  /** It is named as a corridor ("Corridor 2") and marked as one. */
  readonly corridor?: boolean;
}

/**
 * What makeRoom takes besides the shape: walls and light by the settings, and a name no room has yet. Null when another design was opened meanwhile.
 * A corridor made by addCorridor takes what `corridorOptions` has of this.
 */
export async function newRoomOptions(d: InteriorDeps, o?: NewRoomHow): Promise<api.MakeRoomOptions | null> {
  const host = d.host();
  const s = await appSettings();
  const walls = s.newRoomWalls;
  // Another design was opened meanwhile.
  if (d.host() !== host) return null;
  return {
    name: freeName(roomNames(d), o?.corridor),
    surfaces: { floor: walls, walls, ceiling: walls },
    ...picturesOf(s.newRoomPictures),
    light: s.newRoomLight,
    ...(o?.corridor ? { corridor: true } : {}),
  };
}

/** What addCorridor takes of a new room's options. */
export function corridorOptions(o: api.MakeRoomOptions): Pick<api.MakeRoomOptions, 'name' | 'surfaces' | 'ownPictures' | 'flatColor' | 'light'> {
  return {
    ...(o.name ? { name: o.name } : {}),
    ...(o.surfaces ? { surfaces: o.surfaces } : {}),
    ...(o.ownPictures === undefined ? {} : { ownPictures: o.ownPictures }),
    ...(o.flatColor ? { flatColor: true } : {}),
    ...(o.light ? { light: o.light } : {}),
  };
}

/** The choice as the core takes it, for a new room and for one that is there. */
export const picturesOf = (v: Settings['newRoomPictures']): Pick<api.MakeRoomOptions, 'ownPictures' | 'flatColor'> => (v === 'plain' ? { flatColor: true } : { ownPictures: v === 'own' });

/** The choice of what walls, floor and ceiling show, in the form of a tool that makes rooms. It is the setting itself, so the next room has it too. */
export function picturesChoice(form: ToolForm): void {
  const t = TEXT.interior.newRoom;
  const plain = (): boolean => settingsSoFar()?.newRoomWalls !== 'none';
  form.choice<Settings['newRoomPictures']>(t.pictures, [['own', t.ownPictures, t.ownTip], ['walls', t.asWalls, t.wallsTip], ['plain', t.flat, t.flatTip]], () => settingsSoFar()?.newRoomPictures ?? 'own', (v) => void changeSettings({ newRoomPictures: v }).then(() => form.show()), plain);
  void appSettings().then(() => form.show(), () => undefined);
}

/** Every room's name now: the list's, and the record's, which has a room made a moment ago before the list does. */
export function roomNames(d: InteriorDeps): readonly string[] {
  return [...(d.state.view?.rooms ?? []).map((r) => r.name), ...Object.values(d.host().companion.rooms?.rooms ?? {}).map((r) => r.name)];
}

/** The two sides as core writes them after the names of twins (rust/src/interior/twins.rs): they are read there again, so they are no words of the app's. */
export const SIDES = { starboard: ', starboard', port: ', port' } as const;
/** A name without the side of a twin. */
export function withoutSide(name: string): string {
  const side = Object.values(SIDES).find((s) => name.toLowerCase().endsWith(s));
  return side ? name.slice(0, -side.length) : name;
}

/** "Room 4": the first number free, ignoring case. Two twins have their number together. */
export function freeName(taken: readonly string[], as: boolean | ((n: number) => string) = false): string {
  const have = new Set(taken.map((n) => withoutSide(n.trim()).toLowerCase()));
  const name = typeof as === 'function' ? as : as ? TEXT.interior.newRoom.corridorName : TEXT.interior.newRoom.name;
  for (let n = 1; ; n++) if (!have.has(name(n).toLowerCase())) return name(n);
}
