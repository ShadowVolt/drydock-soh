// SPDX-License-Identifier: MIT
// Layout's buttons: Room, Hallway, Platform, Opening, Between Floors and Way In, each with its kinds. They are for whoever looks for a button, and for what no pull can start. The kinds
// open today's tools with what they are to be: what ToolWith has no word for is told to the tool's own file first (blockOf, doorFrom, shapeFrom, entranceWith).
import type * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { InteriorDeps } from './deps';
import { entranceBuilds, entranceWith } from './entrance-tool';
import { doorFrom, doorNow, doorsKnown, readDoors, windowFrom, windowNow } from './link-tool';
import { blockNow, blockOf, type BlockKind } from './place-tool';
import { shapeFrom, shapeNow } from './shape-tool';
import type { ShelfButton, ShelfKind } from './shelf-kinds';
import type { ToolId, ToolWith } from './state';

const T = TEXT.interior.shelf;

/** Opens a tool anew, as the kind may differ from the one it is open as. */
function begin(d: InteriorDeps, tool: ToolId, w: ToolWith = {}): void {
  if (d.ctx.view.edit.on) d.ctx.view.edit.toggle();
  d.state.openTool(tool, w);
}

const block = (kind: BlockKind, icon: ShelfKind['icon']): ShelfKind => ({
  id: kind,
  word: T.kinds.room[kind],
  ...(kind === 'ball' ? { tip: T.kindTips.ball } : {}),
  icon,
  run: (d) => {
    blockOf(kind);
    begin(d, 'block');
  },
  on: (d) => d.state.tool === 'block' && blockNow() === kind,
});
const shape = (id: 'model' | 'hull', from: 'parts' | 'hull', icon: ShelfKind['icon']): ShelfKind => ({
  id,
  word: T.kinds.room[id],
  tip: T.kindTips[id],
  icon,
  run: (d) => {
    shapeFrom(from);
    begin(d, 'useShape');
  },
  on: (d) => d.state.tool === 'useShape' && shapeNow() === from,
});
const ROOMS: readonly ShelfKind[] = [
  block('box', 'block'), block('round', 'round'), block('dome', 'dome'), block('ball', 'ball'),
  { id: 'corners', word: T.kinds.room.corners, icon: 'outline', run: (d) => begin(d, 'outline'), on: (d) => d.state.tool === 'outline' },
  shape('model', 'parts', 'shape'), shape('hull', 'hull', 'hull'),
];

const HALLWAY: readonly ShelfKind[] = [{ id: 'hallway', word: T.buttons.hallway, icon: 'corridor', run: (d) => begin(d, 'corridor'), on: (d) => d.state.tool === 'corridor' }];

/** A platform stands in a room, so a ship with none has no place for one. */
const platform = (id: NonNullable<ToolWith['platform']>, icon: ShelfKind['icon'], tip?: string): ShelfKind => ({
  id,
  word: T.kinds.platform[id],
  ...(tip ? { tip } : {}),
  icon,
  run: (d) => begin(d, 'platform', { platform: id }),
  on: (d) => d.state.tool === 'platform' && (d.state.toolWith.platform ?? 'box') === id,
  can: (d) => (d.state.view?.rooms.length === 0 ? TEXT.interior.platform.noRoom : true),
});
const PLATFORMS: readonly ShelfKind[] = [platform('box', 'platform'), platform('corners', 'outline'), platform('floor', 'wholeFloor', T.kindTips.floor)];

/** An opening to the outside is the same tool as a gap between rooms, opened to go there. */
const gap = (space: boolean): Pick<ShelfKind, 'icon' | 'run' | 'on'> => ({
  icon: 'opening',
  run: (d) => begin(d, 'opening', { space }),
  on: (d) => d.state.tool === 'opening' && (d.state.toolWith.space ?? false) === space,
});

/** The doors: the user's own first, then the library's, then those in the ship, and the plain one last. */
function doorKinds(): readonly ShelfKind[] {
  const one = (id: string, word: string, under: string, from: Parameters<typeof doorFrom>[0], tip?: string): ShelfKind => ({
    id: `door ${id}`,
    word,
    ...(tip ? { tip } : {}),
    icon: 'door',
    under,
    run: (d) => {
      doorFrom(from);
      begin(d, 'door');
    },
    on: (d) => {
      const now = doorNow();
      return d.state.tool === 'door' && now.of === from.of && now.key === from.key;
    },
  });
  const known = doorsKnown();
  return [
    ...known.yours.map((x) => one(`yours ${x.key}`, x.name, T.doors.yours, { of: 'yours', key: x.key })),
    ...known.library.map((x) => one(`library ${x.key}`, x.name, T.doors.library, { of: 'library', key: x.key })),
    one('ship', T.doors.pick, T.doors.ship, { of: 'picked' }, TEXT.interior.links.pickedTip),
    one('plain', T.doors.plain, T.kinds.opening.door, { of: 'plain' }, T.doors.plainTip),
  ];
}

const WINDOWS: readonly ShelfKind[] = [
  {
    id: 'wall',
    word: T.kinds.window.wall,
    tip: T.kindTips.wallWindow,
    icon: 'window',
    run: (d) => {
      windowFrom('wall');
      begin(d, 'window');
    },
    on: (d) => d.state.tool === 'window' && windowNow() === 'wall',
  },
  {
    id: 'canopy',
    word: T.kinds.window.canopy,
    tip: T.kindTips.canopyWindow,
    icon: 'window',
    run: (d) => {
      windowFrom('picked');
      begin(d, 'window');
    },
    on: (d) => d.state.tool === 'window' && windowNow() === 'picked',
  },
];

const steps = (kind: api.StepsSpec['kind'], word: string, icon: ShelfKind['icon']): ShelfKind => ({ id: kind, word, icon, run: (d) => begin(d, 'steps', { steps: kind }), on: (d) => d.state.tool === 'steps' && (d.state.toolWith.steps ?? 'stairs') === kind });
const BETWEEN: readonly ShelfKind[] = [
  steps('stairs', T.kinds.between.stairs, 'stairs'), steps('slope', T.kinds.between.ramp, 'ramp'), steps('ladder', T.kinds.between.ladder, 'ladder'),
  { id: 'lift', word: T.kinds.between.lift, icon: 'lift', run: (d) => begin(d, 'lift'), on: (d) => d.state.tool === 'lift' },
];

const way = (by: 'ramp' | 'stairs' | 'ladder'): ShelfKind => ({
  id: by,
  word: T.kinds.wayIn[by],
  icon: 'entrance',
  run: (d) => {
    entranceWith(by);
    begin(d, 'markEntrance');
  },
  on: (d) => d.state.tool === 'markEntrance' && entranceBuilds() === by,
});
const WAYS_IN: readonly ShelfKind[] = [
  way('ramp'), way('stairs'), way('ladder'),
  {
    id: 'hatch',
    word: T.kinds.wayIn.hatch,
    tip: T.kindTips.hatch,
    icon: 'entrance',
    run: (d) => {
      (entranceWith as (by: 'ramp' | 'stairs' | 'ladder' | 'none' | null) => void)('none');
      begin(d, 'markEntrance');
    },
    on: (d) => d.state.tool === 'markEntrance' && (entranceBuilds() as string | null) === 'none',
  },
  { id: 'open', word: T.kinds.wayIn.open, tip: T.kindTips.open, ...gap(true) },
  { id: 'mark', word: T.kinds.wayIn.mark, tip: T.kindTips.mark, icon: 'entrance', run: (d) => (entranceWith(null), begin(d, 'markEntrance')), on: (d) => d.state.tool === 'markEntrance' && entranceBuilds() === null },
];

const button = (id: 'room' | 'hallway' | 'platform' | 'opening' | 'window' | 'between' | 'wayIn', icon: ShelfButton['icon'], kinds: ShelfButton['kinds'], ready?: ShelfButton['ready']): ShelfButton => ({ id, word: T.buttons[id], tip: T.tips[id], icon, kinds, ...(ready ? { ready } : {}) });

export const LAYOUT_BUTTONS: readonly ShelfButton[] = [
  button('room', 'block', () => ROOMS),
  button('hallway', 'corridor', () => HALLWAY),
  button('platform', 'platform', () => PLATFORMS),
  button('opening', 'opening', () => [{ id: 'gap', word: T.kinds.opening.gap, tip: T.kindTips.gap, ...gap(false) }, ...doorKinds()], () => readDoors()),
  button('window', 'window', () => WINDOWS),
  button('between', 'stairs', () => BETWEEN),
  button('wayIn', 'entrance', () => WAYS_IN),
];
