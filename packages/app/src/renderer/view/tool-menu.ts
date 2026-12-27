// SPDX-License-Identifier: MIT
// The Shift+Space tool menu, as Blender's: the tools at the pointer, each with the key that picks it while the menu is
// open, from the keymap's toolMenu rows (by default W Select, G Move, R Rotate, S Scale, M Measure, L Loft; Annotate and
// Eraser have none), then the hull tools of the view's mode, then in
// object mode Duplicate, Duplicate Linked and Unlink, as the Object menu has them. The same on every tab. Loft opens in
// object mode, so in edit mode it is greyed with the reason. No DOM here; FloatingMenu draws it.
import { hullToolsOf, type HullToolOp } from '../../shared/hull-tool-list';
import type { InteriorAction, InteriorJob } from '../../shared/interior-menu';
import { chordKind, chordText, type ActionId, type Binding } from '../../shared/keys';
import { menuEntries, type ModelMenuState } from '../../shared/model-menus';
import { TEXT } from '../../shared/text';
import type { MenuChoice } from '../model/edit-menus';
import type { Availability } from '../actions/registry';

/** What the shared frame lends the view from its first placing on: the loft (whether it can open now) and the hull tools. */
export interface ModelTools {
  can(): boolean;
  open(): void;
  hull(op: HullToolOp): void;
}

/** The Interior tab's Shift+Space tools, grouped by the active Interior job. */
const INTERIOR_TOOL_MENU: Readonly<Record<InteriorJob, readonly InteriorAction[]>> = {
  layout: [
    'interior.block',
    'interior.outline',
    'interior.platformBox',
    'interior.platformCorners',
    'interior.wholeFloor',
    'interior.corridor',
    'interior.door',
    'interior.opening',
    'interior.window',
    'interior.steps',
    'interior.lift',
    'interior.markEntrance',
  ],
  furnish: [
    'interior.putOnFloor',
    'interior.putOnWall',
    'interior.hang',
    'interior.row',
    'interior.ring',
    'interior.mirror',
    'interior.align',
    'interior.space',
  ],
  crew: [
    'interior.layPaths',
    'interior.route',
  ],
};

/** The Object menu's actions the tool menu lists in object mode. */
const OBJECT_ACTIONS = ['object.duplicate', 'object.duplicateLinked', 'object.unlink'] as const;
export type ToolMenuId = 'select' | 'move' | 'rotate' | 'scale' | 'measure' | 'annotate' | 'eraser' | 'loft' | `hull.${HullToolOp}` | InteriorAction | (typeof OBJECT_ACTIONS)[number];

/**
 * The menu's entries; `loft` says whether Loft can open now, and `hull`, when given, is the view's mode, whose hull tools
 * follow. When `interior` is given, the active Interior job's tools replace Loft and the hull tools. `object`, given in object mode,
 * is the Object menu's state: its Duplicate, Duplicate Linked and Unlink come last, grayed as the Object menu grays them.
 * Each tool's key is its toolMenu row's in `keymap` (the effective keymap): the first chord a plain key press can match,
 * since the menu takes its keys with no modifier held; a row with none leaves the tool with no key.
 */
export function toolMenuChoices(
  can: { loft: boolean; handles?: boolean; hull?: 'object' | 'edit'; object?: ModelMenuState; interior?: InteriorJob },
  keymap: readonly Binding[],
): MenuChoice<ToolMenuId>[] {
  const objectEntries = can.object?.mode === 'object' ? (menuEntries(can.object, keymap)?.entries ?? []) : [];
  const objectActions = OBJECT_ACTIONS.flatMap((a): MenuChoice<ToolMenuId>[] => {
    const e = objectEntries.find((x) => x.kind === 'action' && x.action === a);
    if (!e || e.kind !== 'action') return [];
    return [{ id: a, label: e.label, enabled: e.enabled, ...(e.why ? { why: e.why } : {}) }];
  });
  const keyOf = (action: ActionId | null) => {
    const row = action ? keymap.find((b) => b.action === action && b.context === 'toolMenu') : undefined;
    const c = row?.chords.find((x) => chordKind(x) === 'key' && !x.ctrl && !x.shift && !x.alt && x.gesture === undefined);
    return c ? { key: { code: c.code, shown: chordText(c) } } : {};
  };
  const entry = (id: ToolMenuId, label: string, action: ActionId | null, enabled = true, why?: string): MenuChoice<ToolMenuId> => ({
    id,
    label,
    enabled,
    ...(why ? { why } : {}),
    ...keyOf(action),
  });
  const interiorEntries: MenuChoice<ToolMenuId>[] = can.interior
    ? INTERIOR_TOOL_MENU[can.interior].map((action, i) => ({
      ...entry(action, TEXT.actions[action], action),
      ...(i === 0 ? { separator: true } : {}),
    }))
    : [];
  const modelEntries: MenuChoice<ToolMenuId>[] = can.interior
    ? []
    : [
      entry('loft', TEXT.loft.tool, 'tool.loft', can.loft, can.loft ? undefined : TEXT.frame.loftObjectMode),
      ...hullToolsOf(can.hull ?? 'object')
        .filter(() => can.hull !== undefined)
        .map((t, i): MenuChoice<ToolMenuId> => ({
          id: `hull.${t.op}`,
          label: TEXT.hullTools[t.op],
          enabled: true,
          ...(i === 0 ? { separator: true } : {}),
        })),
    ];
  return [
    entry('select', TEXT.tools.select, 'tool.select'),
    ...(can.handles === false ? [] : [entry('move', TEXT.tools.move, 'tool.move'), entry('rotate', TEXT.tools.rotate, 'tool.rotate'), entry('scale', TEXT.tools.scale, 'tool.scale')]),
    entry('measure', TEXT.measure.tool, 'tool.measure'),
    entry('annotate', TEXT.sketch.tool, null),
    entry('eraser', TEXT.sketch.eraser, null),
    ...interiorEntries,
    ...modelEntries,
    ...objectActions.map((c, i) => (i === 0 ? { ...c, separator: true } : c)),
  ];
}

/** The action each tool menu entry runs: the tools' own (tool.select, tool.loft, ...), the rest by their id. */
export function toolMenuAction(id: ToolMenuId): ActionId {
  return id.includes('.') ? (id as ActionId) : (`tool.${id}` as ActionId);
}

/**
 * `choices` grayed as `available` says (the registry's answer for each entry's action) where it answers, with its
 * reason; an entry it has nothing for keeps its own.
 */
export function grayedBy(choices: readonly MenuChoice<ToolMenuId>[], available: (a: ActionId) => Availability | null): MenuChoice<ToolMenuId>[] {
  return choices.map((c) => {
    const can = available(toolMenuAction(c.id));
    if (can === null) return c;
    const out: MenuChoice<ToolMenuId> = { ...c, enabled: can === true };
    if (can === true) delete out.why;
    else out.why = can;
    return out;
  });
}
