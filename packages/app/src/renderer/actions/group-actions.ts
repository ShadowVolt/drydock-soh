// SPDX-License-Identifier: MIT
// Object › Group (Ctrl+G, which asks for a name) and Ungroup, and the panel lines' own actions: Select Panel Lines, which takes them
// without their hull (to paint them, say), Detach from Hull and Attach to Hull. What a click takes is view/things.ts's.
//
// Prior art: Ctrl+G and Ctrl+Shift+G for group and ungroup in Figma, Illustrator and Inkscape.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import type { DocumentHost } from '../document';
import type { StatusFn } from '../status-message';
import { FloatingMenu } from '../view/floating-menu';
import { labelOf, type Selection } from '../view/picking';
import { groupOfAll, groupParts, groupsOf, wholeGroups, type Groups, type Things } from '../view/things';
import { partCapabilities } from '../view/part-capabilities';
import { rowOf } from '../view/part-rows';
import { commitEditsOrReport } from '../workspaces';
import type { ActionRegistry, Availability } from './registry';

export interface GroupDeps {
  host(): DocumentHost;
  readonly selection: Selection;
  readonly things: Things;
  /** The view's element, for the box that asks for a name, and where it opens. */
  readonly element: HTMLElement;
  place(at?: readonly [number, number]): readonly [number, number];
  status: StatusFn;
  acted(): void;
}

/** "Group 3": a first name no group has. */
export function firstName(g: Groups): string {
  const taken = new Set(Object.values(g).map((x) => x.name));
  let n = Object.keys(g).length + 1;
  while (taken.has(TEXT.things.newName(n))) n++;
  return TEXT.things.newName(n);
}

/** Registers the five for object mode. The answer takes them out again. */
export function registerGroupActions(r: ActionRegistry, d: GroupDeps): () => void {
  const t = TEXT.things;
  const menu = new FloatingMenu();
  const groups = (): Groups => groupsOf(d.host().companion);
  const name = (id: number): string => labelOf(d.host(), id) ?? String(id);
  /** Runs edits as one step; true when it was made. */
  const commit = async (label: string, edits: readonly api.Edit[], said?: () => string | null): Promise<boolean> => (await commitEditsOrReport(d.host(), label, edits, d.status, said)) === null;

  const canGroup = (): Availability => {
    const { ids } = d.selection;
    if (!ids.length) return TEXT.menu.needsParts;
    const one = groupOfAll(groups(), ids, d.things.off());
    return one === null ? true : t.alreadyGroup(groups()[one]!.name);
  };
  const group = (at?: readonly [number, number]): void => {
    const host = d.host();
    const ids = [...d.selection.ids];
    menu.show(d.element, d.place(at), t.groupTitle, [{ id: 'name', label: t.groupButton, enabled: true, field: { value: firstName(groups()), tip: t.nameTip } }], (_c, typed) => {
      // Another design came, or the parts are gone: nothing to group.
      if (d.host() !== host || !ids.every((id) => rowOf(host.design, id))) return;
      void commit(t.groupStep, [api.groupParts(ids, typed?.trim() || firstName(groups()))]).then((made) => {
        if (made && d.host() === host) d.selection.set(ids);
      });
    });
  };

  const lines = (): number[] => {
    const { ids } = d.selection;
    return [...new Set([...ids.filter((id) => d.things.hullsUnder(id).length), ...d.things.linesTouching(ids)])];
  };
  /** The picked parts that could be panel lines and aren't. */
  const loose = (): number[] => d.selection.ids.filter((id) => {
    const r = rowOf(d.host().design, id);
    return r !== null && partCapabilities(r.type).canJoinSeparate && (r.typeName === 'Mesh' || r.typeName === 'Decal') && !d.things.hullsUnder(id).length;
  });
  const needsLines = (): Availability => (!d.selection.ids.length ? TEXT.menu.needsParts : lines().length ? true : t.noLines);

  const partialMixedGroups = (g: Groups, ids: readonly number[], off: ReadonlySet<number>): string[] => {
    const sel = new Set(ids);
    const wholeSet = new Set(wholeGroups(g, ids, off));
    return Object.keys(g).filter((k) => !wholeSet.has(k) && (g[k]!.rooms?.length ?? 0) > 0 && g[k]!.parts.some((id) => sel.has(id)));
  };

  const add = (id: Parameters<ActionRegistry['register']>[0], available: () => Availability, run: (at?: readonly [number, number]) => void): (() => void) =>
    r.register(id, { available, run: (at) => (run(at), d.acted()) }, 'object');
  const offs = [
    add('object.group', canGroup, group),
    add('object.ungroup', () => {
      if (!d.selection.ids.length) return TEXT.menu.needsParts;
      const g = groups();
      const off = d.things.off();
      return wholeGroups(g, d.selection.ids, off).length || partialMixedGroups(g, d.selection.ids, off).length ? true : t.notGroup;
    }, () => {
      const g = groups();
      const off = d.things.off();
      const sel = new Set(d.selection.ids);
      const wholeKeys = wholeGroups(g, d.selection.ids, off);
      const wholeSet = new Set(wholeKeys);
      const partialKeys = partialMixedGroups(g, d.selection.ids, off);
      const edits: api.Edit[] = [];
      const ungroupedNames: string[] = [];
      const visited = new Set<string>();
      let touchedMixed = false;
      const collectNestedPartGroups = (parentKey: string, isWholeParent: boolean): void => {
        for (const [ck, cg] of Object.entries(g)) {
          if (cg.within !== parentKey || visited.has(ck)) continue;
          visited.add(ck);
          if ((cg.rooms?.length ?? 0) === 0) {
            const members = groupParts(g, ck);
            if (isWholeParent || (members.length > 0 && members.every((id) => sel.has(id) || off.has(id)) && members.some((id) => sel.has(id)))) {
              if (members.length > 0 || cg.parts.length > 0) {
                edits.push(api.ungroup(ck));
                ungroupedNames.push(cg.name);
              }
            }
          } else {
            const subDirect = isWholeParent ? [...cg.parts] : cg.parts.filter((id) => sel.has(id));
            if (subDirect.length > 0) {
              edits.push(api.setGroup(ck, { remove: [...new Set(subDirect)] }));
              touchedMixed = true;
            }
            collectNestedPartGroups(ck, isWholeParent);
          }
        }
      };
      for (const k of [...wholeKeys, ...partialKeys]) {
        if (visited.has(k)) continue;
        visited.add(k);
        const entry = g[k]!;
        if ((entry.rooms?.length ?? 0) > 0) {
          const isWhole = wholeSet.has(k);
          const direct = isWhole ? [...entry.parts] : entry.parts.filter((id) => sel.has(id));
          if (direct.length > 0) {
            edits.push(api.setGroup(k, { remove: [...new Set(direct)] }));
            touchedMixed = true;
          }
          collectNestedPartGroups(k, isWhole);
        } else {
          edits.push(api.ungroup(k));
          ungroupedNames.push(entry.name);
        }
      }
      if (!edits.length) return;
      void commit(t.ungroupStep, edits, () => {
        const parts: string[] = [];
        if (ungroupedNames.length) parts.push(t.ungrouped(ungroupedNames.join(', ')));
        if (touchedMixed) parts.push(TEXT.outliner.ungroupPartsOnly);
        return parts.join(' ');
      });
    }),
    add('select.panelLines', needsLines, () => {
      const off = d.things.off();
      const ids = lines().filter((id) => !off.has(id));
      d.selection.set(ids, true);
      d.status(t.linesPicked(ids.length));
    }),
    add('object.detachLines', needsLines, () => {
      const ids = lines();
      void commit(t.detachStep, ids.map((id) => api.setOverlay(id, 'never')), () => t.detached(ids.length));
    }),
    add('object.attachLines', () => (!d.selection.ids.length ? TEXT.menu.needsParts : loose().length ? true : t.noneToAttach), () => {
      const ids = loose();
      void commit(t.attachStep, ids.map((id) => api.setOverlay(id, 'follow')), () => {
        const off = ids.filter((id) => !d.things.hullsUnder(id).length);
        return off.length ? t.onNoHull(name(off[0]!), off.length) : t.attached(ids.length);
      });
    }),
  ];
  return () => {
    menu.close();
    for (const off of offs) off();
  };
}
