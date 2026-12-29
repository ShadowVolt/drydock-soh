// SPDX-License-Identifier: MIT
// Explicit station-set Attach/Detach row shared by Model ItemPanel and Interior ThingCard (Object Mode).
// Reads only explicit `companion.stationSets` entries and commits changes via `api.setStationSet`.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { el } from '../systems/dom';
import type { StatusFn } from '../status-message';
import { reportRefusal } from '../workspaces';
import { rowLabel } from './picking';
import { rowOf } from './part-rows';

export interface StationLinkRowOptions {
  readonly host: () => {
    readonly design: api.Design;
    readonly companion: api.Companion;
    companionEdit(edit: api.CompanionEdit): Promise<unknown>;
  };
  readonly status?: StatusFn;
  readonly onChanged?: () => void;
}

/** Whether part `id` is a station, console, or turret anchor that can own a station set. */
export function isStationAnchor(design: api.Design, id: number): boolean {
  const row = rowOf(design, id);
  if (!row) return false;
  const fam = api.partFamilyOf(row.type);
  return fam === 'station' || fam === 'console' || row.type === api.PART_TYPES.Turret;
}

/** The explicit members attached to anchor `stationId` in `companion.stationSets` that still exist in `design`. */
export function explicitStationMembers(design: api.Design, companion: api.Companion, stationId: number): number[] {
  const entry = companion.stationSets?.[stationId];
  if (!entry) return [];
  const removed = new Set(entry.remove ?? []);
  const out: number[] = [];
  const seen = new Set<number>();
  for (const id of entry.add ?? []) {
    if (id === stationId || removed.has(id) || seen.has(id) || !rowOf(design, id)) continue;
    seen.add(id);
    out.push(id);
  }
  return out;
}

/** The anchor station/console/turret id whose explicit `stationSets` entry contains `partId`, or null. */
export function explicitOwnerOf(design: api.Design, companion: api.Companion, partId: number): number | null {
  const sets = companion.stationSets;
  if (!sets) return null;
  for (const [key, entry] of Object.entries(sets)) {
    const stationId = Number(key);
    if (!Number.isInteger(stationId) || !isStationAnchor(design, stationId)) continue;
    if (entry.remove?.includes(partId)) continue;
    if (entry.add?.includes(partId) && partId !== stationId) return stationId;
  }
  return null;
}

/** Builds the replacement `StationSetChange` for `stationId` by merging `delta` with its existing override. */
export function nextStationSetChange(
  companion: api.Companion,
  stationId: number,
  delta: { readonly add?: readonly number[]; readonly remove?: readonly number[] },
): api.StationSetChange | null {
  const existing = companion.stationSets?.[stationId];
  const add = new Set(existing?.add ?? []);
  const remove = new Set(existing?.remove ?? []);
  for (const id of delta.add ?? []) {
    add.add(id);
    remove.delete(id);
  }
  for (const id of delta.remove ?? []) {
    if (add.has(id)) add.delete(id);
    else remove.add(id);
  }
  if (add.size === 0 && remove.size === 0) return null;
  const out: { add?: number[]; remove?: number[] } = {};
  if (add.size > 0) out.add = [...add].sort((a, b) => a - b);
  if (remove.size > 0) out.remove = [...remove].sort((a, b) => a - b);
  return out;
}

function labelFor(design: api.Design, companion: api.Companion, id: number): string {
  const row = rowOf(design, id);
  return row ? rowLabel(row, companion) : `#${id}`;
}

export class StationLinkRow {
  readonly element: HTMLElement;
  private readonly head: HTMLElement;
  private readonly body: HTMLElement;
  private shownIds: readonly number[] = [];

  constructor(private readonly opts: StationLinkRowOptions) {
    this.element = el('section', 'module-row station-link-row');
    this.element.hidden = true;
    this.head = el('h4', '', TEXT.stationLink.label);
    this.body = el('div', 'station-link-body');
    this.element.append(this.head, this.body);
  }

  dispose(): void {
    this.element.remove();
  }

  show(ids: readonly number[]): void {
    this.shownIds = [...ids];
    const { design, companion } = this.opts.host();
    const t = TEXT.stationLink;
    this.body.replaceChildren();

    if (ids.length === 0) {
      this.element.hidden = true;
      return;
    }

    const anchors = ids.filter((id) => isStationAnchor(design, id));

    // Case 1: 1 station/console/turret + 1+ other parts selected -> Attach button.
    if (ids.length >= 2 && anchors.length === 1) {
      const stationId = anchors[0]!;
      const others = ids.filter((id) => id !== stationId && !isStationAnchor(design, id));
      const existing = new Set(explicitStationMembers(design, companion, stationId));
      const toAdd = others.filter((id) => !existing.has(id));
      if (toAdd.length === 0) {
        this.element.hidden = true;
        return;
      }
      const btn = el('button', 'station-link-attach', t.attachTo(labelFor(design, companion, stationId)));
      btn.type = 'button';
      btn.title = t.attachTip;
      btn.dataset.action = 'attach';
      btn.addEventListener('click', () => void this.commit(stationId, { add: toAdd }));
      this.body.append(btn);
      this.element.hidden = false;
      return;
    }

    // Case 2: single station/console/turret selected with attached parts -> count + member list with Detach buttons.
    if (ids.length === 1 && anchors.length === 1) {
      const stationId = anchors[0]!;
      const members = explicitStationMembers(design, companion, stationId);
      if (members.length === 0) {
        this.element.hidden = true;
        return;
      }
      const count = el('p', 'station-link-count', t.attachedCount(members.length));
      const list = el('div', 'station-link-list');
      for (const memberId of members) {
        const line = el('div', 'prop station-link-member');
        const name = el('span', 'name', labelFor(design, companion, memberId));
        const btn = el('button', 'station-link-detach', t.detach);
        btn.type = 'button';
        btn.title = t.detachTip;
        btn.dataset.action = 'detach';
        btn.dataset.partId = String(memberId);
        btn.addEventListener('click', () => void this.commit(stationId, { remove: [memberId] }));
        line.append(name, btn);
        list.append(line);
      }
      this.body.append(count, list);
      this.element.hidden = false;
      return;
    }

    // Case 3: single non-anchor part that is a member of an explicit stationSet -> Attached to + Detach button.
    if (ids.length === 1 && anchors.length === 0) {
      const partId = ids[0]!;
      const stationId = explicitOwnerOf(design, companion, partId);
      if (stationId === null) {
        this.element.hidden = true;
        return;
      }
      const line = el('div', 'prop station-link-owner');
      const name = el('span', 'name', t.attachedTo(labelFor(design, companion, stationId)));
      const btn = el('button', 'station-link-detach', t.detach);
      btn.type = 'button';
      btn.title = t.detachTip;
      btn.dataset.action = 'detach';
      btn.dataset.partId = String(partId);
      btn.addEventListener('click', () => void this.commit(stationId, { remove: [partId] }));
      line.append(name, btn);
      this.body.append(line);
      this.element.hidden = false;
      return;
    }

    this.element.hidden = true;
  }

  private async commit(
    stationId: number,
    delta: { readonly add?: readonly number[]; readonly remove?: readonly number[] },
  ): Promise<void> {
    const host = this.opts.host();
    const toAdd = delta.add ?? [];
    const change = nextStationSetChange(host.companion, stationId, delta);
    // Remove newly attached IDs from any other station's explicit `add` list before updating `stationId`
    // so ownership transfers cleanly. (True single-undo-step atomicity requires a batch CompanionEdit in core-rs.)
    const transfers: [number, api.StationSetChange | null][] = [];
    if (toAdd.length > 0 && host.companion.stationSets) {
      for (const [key, entry] of Object.entries(host.companion.stationSets)) {
        const otherId = Number(key);
        if (!Number.isInteger(otherId) || otherId === stationId) continue;
        const overlap = toAdd.filter((id) => entry.add?.includes(id));
        if (overlap.length === 0) continue;
        const nextOther = nextStationSetChange(host.companion, otherId, { remove: overlap });
        if (nextOther !== null && !isStationAnchor(host.design, otherId)) continue;
        transfers.push([otherId, nextOther]);
      }
    }
    try {
      for (const [otherId, nextOther] of transfers) {
        await host.companionEdit(api.setStationSet(otherId, nextOther));
      }
      await host.companionEdit(api.setStationSet(stationId, change));
      this.opts.onChanged?.();
      this.show(this.shownIds);
    } catch (err) {
      if (this.opts.status) reportRefusal(err, this.opts.status);
    }
  }
}
