// SPDX-License-Identifier: MIT
// Furnish's buttons: Working Place, For People, For Ships, Furniture, Prop, Shape and Import, each with its kinds. What is chosen hangs at the pointer (things/hang-tool.ts;
// a working place, workplace-tool.ts; a use, things/attach-tool.ts).
import type * as api from '@drydock-soh/core/api';
import type { ListedActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { ADD_KINDS, type AddKind } from '../model/add-shapes';
import { asMeshNow } from '../model/new-part-choice';
import type { InteriorDeps } from './deps';
import type { ShelfIcon } from './shelf-icons';
import type { ShelfButton, ShelfKind } from './shelf-kinds';
import { addUse } from './things/attach-tool';
import { hangImport, type Hanging } from './things/hang-tool';
import { WORK_KINDS, WORKPLACES } from './workplace-tool';

const t = TEXT.interior;

/** Begins a tool, or ends it where it is the one open. Edit mode has the view's clicks to itself, so it ends first. */
const toggled = (on: (d: InteriorDeps) => boolean, begin: (d: InteriorDeps) => void) => (d: InteriorDeps): void => {
  if (on(d)) return d.state.openTool(null);
  if (d.ctx.view.edit.on) d.ctx.view.edit.toggle();
  begin(d);
};

const work: readonly ShelfKind[] = [
  ...WORK_KINDS.map((id): ShelfKind => {
    const on = (d: InteriorDeps): boolean => d.state.tool === 'workplace' && d.state.toolWith.work === id;
    return {
      id, on, icon: id, word: t.workplace.kinds[id], tip: `${t.workplace.tips[id]} ${WORKPLACES[id].sits ? t.workplace.whole : t.workplace.wholeStanding}`,
      run: toggled(on, (d) => d.state.openTool('workplace', { work: id })),
    };
  }),
  // The screen by itself, for a desk or a seat of one's own.
  use('station', t.things.screenAlone),
];

function use(id: api.UseKind & ShelfIcon, word: string = t.uses.kinds[id]): ShelfKind {
  const on = (d: InteriorDeps): boolean => d.state.tool === 'attach' && d.state.toolWith.use?.kind === id;
  return { id, on, icon: id, word, tip: t.uses.tips[id], run: toggled(on, (d) => void addUse(d, id)) };
}
function hang(id: string, icon: ShelfIcon, word: string, thing: Hanging, tip?: string): ShelfKind {
  const same = (h: Hanging | undefined): boolean => h !== undefined && ('shape' in thing ? 'shape' in h && h.shape === thing.shape : 'from' in thing && 'from' in h && h.from === thing.from);
  const on = (d: InteriorDeps): boolean => d.state.tool === 'thing' && same(d.state.toolWith.thing);
  return { id, icon, word, on, ...(tip === undefined ? {} : { tip }), run: toggled(on, (d) => d.state.openTool('thing', { thing })) };
}
/** Something with an action of its own, which knows whether it can run. */
function act(id: ListedActionId, icon: ShelfIcon): ShelfKind {
  return {
    id, icon, word: TEXT.actions[id], tip: TEXT.keymap[id].what,
    run: (d) => void d.ctx.actions.run(id, d.ctx.view.mode),
    can: (d) => {
      const can = d.ctx.actions.available(id, d.ctx.view.mode);
      return can === true || typeof can === 'string' ? can : '';
    },
    ...(id === 'add.asMesh' ? { stays: true as const, on: (d: InteriorDeps) => asMeshNow(d.host()) } : {}),
  };
}

const b = t.things.buttons;
const tips = t.things.tips;
const shape = (kind: AddKind): ShelfKind => hang(kind, 'add', TEXT.add[kind], { shape: kind });

export const FURNISH_BUTTONS: readonly ShelfButton[] = [
  { id: 'workplace', word: b.workplace, tip: tips.workplace, icon: 'helm', kinds: () => work },
  { id: 'people', word: b.people, tip: tips.people, icon: 'seat', kinds: () => [use('seat'), use('berth'), use('post'), use('pads'), use('storage'), use('screen')] },
  { id: 'ships', word: b.ships, tip: tips.ships, icon: 'hangar', kinds: () => [use('hangar'), use('launcher'), use('runway'), use('parking')] },
  { id: 'furniture', word: b.furniture, tip: tips.furniture, icon: 'furniture', kinds: () => [hang('furniture', 'furniture', b.furniture, { from: 'furniture' }, tips.furniture)] },
  { id: 'prop', word: b.prop, tip: tips.prop, icon: 'prop', kinds: () => [hang('prop', 'prop', b.prop, { from: 'prop' }, tips.prop)] },
  { id: 'shape', word: b.shape, tip: tips.shape, icon: 'add', kinds: () => [...ADD_KINDS.map(shape), act('tool.loft', 'add'), act('add.kitPiece', 'add'), act('add.asMesh', 'add')] },
  { id: 'import', word: b.import, tip: tips.import, icon: 'import', kinds: () => [{ id: 'import', word: b.import, tip: tips.import, icon: 'import', run: hangImport }] },
];
