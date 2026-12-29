// SPDX-License-Identifier: MIT
// Furnish's buttons: Working Place, For People, For Ships, Furniture, Prop, Shape and Import, each with its kinds. What is chosen hangs at the pointer (things/hang-tool.ts;
// a working place, workplace-tool.ts; a use, things/attach-tool.ts).
import type * as api from '@drydock-soh/core/api';
import type { ListedActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { ModFeatureRegistry, type RegisteredModObject } from '../mods/feature-registry';
import { ADD_KINDS, type AddKind } from '../model/add-shapes';
import { asMeshNow } from '../model/new-part-choice';
import type { InteriorDeps } from './deps';
import { isModPlaceActiveFor, openModPlaceTool } from './mod-place-tool';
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

export const MOD_SEARCH_THRESHOLD = 8;

export const MOD_SHELF_CATEGORIES = [
  'Displays & Holograms',
  'Lights',
  '3D Models',
  'Audio & Effects',
  'Other Mods',
] as const;
export type ModShelfCategory = (typeof MOD_SHELF_CATEGORIES)[number];

let furnishRegistry: ModFeatureRegistry | null = null;

/** Shared `ModFeatureRegistry` used by the Furnish `Mods` shelf button. */
export function getFurnishModRegistry(): ModFeatureRegistry {
  if (!furnishRegistry) furnishRegistry = new ModFeatureRegistry();
  return furnishRegistry;
}

/** Replaces the Furnish `Mods` shelf registry (primarily for tests or app-level wiring). */
export function setFurnishModRegistry(registry: ModFeatureRegistry | null): void {
  furnishRegistry = registry;
}

export function shouldShowModSearch(itemCount: number): boolean {
  return itemCount > MOD_SEARCH_THRESHOLD;
}

export function categoryHeadingForModObject(obj: Pick<RegisteredModObject, 'category'>): ModShelfCategory {
  switch (obj.category) {
    case 'displays':
      return 'Displays & Holograms';
    case 'lights':
      return 'Lights';
    case 'models':
      return '3D Models';
    case 'audio':
    case 'effects':
      return 'Audio & Effects';
    default:
      return 'Other Mods';
  }
}

export function filterModObjects(objects: readonly RegisteredModObject[], query: string): readonly RegisteredModObject[] {
  const q = query.trim().toLowerCase();
  if (!q) return objects;
  return objects.filter((obj) => {
    const heading = categoryHeadingForModObject(obj).toLowerCase();
    return (
      obj.name.toLowerCase().includes(q) ||
      obj.description.toLowerCase().includes(q) ||
      obj.modName.toLowerCase().includes(q) ||
      obj.modId.toLowerCase().includes(q) ||
      obj.category.toLowerCase().includes(q) ||
      heading.includes(q)
    );
  });
}

export interface ModObjectCategoryGroup {
  readonly category: ModShelfCategory;
  readonly items: readonly RegisteredModObject[];
}

export function groupModObjectsByCategory(
  objects: readonly RegisteredModObject[],
  query = '',
): readonly ModObjectCategoryGroup[] {
  const filtered = filterModObjects(objects, query);
  const buckets = new Map<ModShelfCategory, RegisteredModObject[]>();
  for (const cat of MOD_SHELF_CATEGORIES) buckets.set(cat, []);
  for (const obj of filtered) {
    buckets.get(categoryHeadingForModObject(obj))!.push(obj);
  }
  const out: ModObjectCategoryGroup[] = [];
  for (const cat of MOD_SHELF_CATEGORIES) {
    const items = buckets.get(cat)!;
    if (items.length > 0) out.push({ category: cat, items });
  }
  return out;
}

function openModManager(): void {
  (globalThis as { drydockMods?: { open?: () => unknown } }).drydockMods?.open?.();
}

/** Builds the Furnish `Mods` shelf menu items (grouped by category, or clean empty state with Mod Manager CTA). */
export function buildModShelfKinds(
  objects: readonly RegisteredModObject[],
  opts: {
    readonly query?: string;
    readonly registry?: ModFeatureRegistry;
    readonly openManager?: () => void;
  } = {},
): readonly ShelfKind[] {
  if (objects.length === 0) {
    return [
      {
        id: 'mods-empty',
        word: 'No mod objects enabled',
        tip: 'Install or enable mods, display packs, or 3D model packs in Mod Manager.',
        icon: 'mods',
        can: () => 'Enable a mod in Mod Manager to place mod objects.',
        run: () => undefined,
      },
      {
        id: 'mods-open-manager',
        word: 'Open Mod Manager…',
        tip: 'Open Tools › Mods… to manage and enable mods.',
        icon: 'mods',
        run: () => (opts.openManager ?? openModManager)(),
      },
    ];
  }

  const groups = groupModObjectsByCategory(objects, opts.query ?? '');
  if (groups.length === 0) {
    return [
      {
        id: 'mods-no-match',
        word: 'No matching mod objects',
        tip: 'Try a different search filter.',
        icon: 'mods',
        can: () => 'No mod objects match your search.',
        run: () => undefined,
      },
    ];
  }

  const reg = opts.registry ?? getFurnishModRegistry();
  const out: ShelfKind[] = [];
  for (const group of groups) {
    for (const obj of group.items) {
      const on = (d: InteriorDeps): boolean => isModPlaceActiveFor(d, obj.qualifiedId);
      out.push({
        id: obj.qualifiedId,
        word: obj.name,
        tip: `${obj.description} (${obj.modName})`,
        icon: 'mods',
        under: group.category,
        on,
        run: toggled(on, (d) => openModPlaceTool(d, obj, reg)),
      });
    }
  }
  return out;
}

/**
 * Injects a live search box inside the opened `Mods` `FloatingMenu` when more than 8 mod objects are available,
 * hiding non-matching items, empty category headings, and redundant separators as the user types.
 */
function scheduleModMenuSearchInjection(d: InteriorDeps): void {
  if (typeof document === 'undefined') return;
  queueMicrotask(() => {
    const viewEl = d.ctx.view?.element;
    if (!viewEl) return;
    const menuEl = viewEl.querySelector('.floating-menu');
    if (!menuEl || menuEl.querySelector('[data-mod-search]')) return;
    const titleEl = menuEl.querySelector('.fm-title');
    if (titleEl?.textContent !== 'Mods') return;

    const input = document.createElement('input');
    input.type = 'search';
    input.className = 'fm-mod-search';
    input.dataset.modSearch = '';
    input.placeholder = 'Search mods…';
    input.setAttribute('aria-label', 'Search mods');
    input.style.display = 'block';
    input.style.width = 'calc(100% - 12px)';
    input.style.margin = '4px 6px 6px';
    input.style.padding = '4px 6px';
    input.style.boxSizing = 'border-box';
    input.style.background = 'var(--bg-field)';
    input.style.color = 'var(--text)';
    input.style.border = '1px solid var(--line-strong)';
    input.style.borderRadius = '3px';
    input.style.font = 'inherit';

    const emptyNote = document.createElement('div');
    emptyNote.className = 'fm-note fm-mod-empty';
    emptyNote.textContent = 'No matching mod objects';
    emptyNote.hidden = true;

    titleEl.after(input);
    input.after(emptyNote);

    const reg = getFurnishModRegistry();
    const byId = new Map(reg.getObjects().map((o) => [o.qualifiedId, o]));

    const applyFilter = (): void => {
      const q = input.value.trim().toLowerCase();
      const children = [...menuEl.children] as HTMLElement[];
      let currentHeading: HTMLElement | null = null;
      let headingVisible = false;
      let anyVisible = false;

      const finishHeading = (): void => {
        if (currentHeading) currentHeading.hidden = !headingVisible;
      };

      for (const child of children) {
        if (child === titleEl || child === input || child === emptyNote) continue;
        if (child.classList.contains('fm-sep')) {
          child.hidden = true;
          continue;
        }
        if (child.classList.contains('fm-note')) {
          finishHeading();
          currentHeading = child;
          headingVisible = false;
          continue;
        }
        if (child.tagName === 'BUTTON') {
          const obj = byId.get(child.dataset.id ?? '');
          const hay = obj
            ? `${obj.name} ${obj.description} ${obj.modName} ${obj.modId} ${categoryHeadingForModObject(obj)}`.toLowerCase()
            : (child.textContent ?? '').toLowerCase();
          const show = !q || hay.includes(q);
          child.hidden = !show;
          if (show) {
            headingVisible = true;
            anyVisible = true;
          }
        }
      }
      finishHeading();
      emptyNote.hidden = anyVisible;
    };

    input.addEventListener('input', applyFilter);
    input.addEventListener('mousedown', (e) => e.stopPropagation());
    input.addEventListener('keydown', (e) => {
      if (e.code === 'Escape' || e.code === 'ArrowDown' || e.code === 'ArrowUp') return;
      e.stopPropagation();
    });
    input.focus?.({ preventScroll: true });
  });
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
  {
    id: 'mods',
    word: b.mods,
    tip: tips.mods,
    icon: 'mods',
    ready: async (d) => {
      const reg = getFurnishModRegistry();
      const hasIpc = typeof (globalThis as { drydockMods?: { catalogFeatures?: unknown } }).drydockMods?.catalogFeatures === 'function';
      if (hasIpc) {
        await reg.refresh().catch(() => undefined);
      }
      if (shouldShowModSearch(reg.getObjects().length)) {
        scheduleModMenuSearchInjection(d);
      }
    },
    kinds: () => {
      const reg = getFurnishModRegistry();
      return buildModShelfKinds(reg.getObjects(), { registry: reg });
    },
  },
];
