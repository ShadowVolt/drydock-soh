// SPDX-License-Identifier: MIT
// What Down and Light share on the card: a room can have several areas of each, made of its pieces. Which one the rows are about, the way to make one of picked pieces and to give
// one up, and the button that makes what was set up, with its price (../room-areas.ts holds it until then).
import { TEXT } from '../../../shared/text';
import { el } from '../../systems/dom';
import { canTake, type Offer } from '../costs';
import type { InteriorDeps } from '../deps';
import { freeGroup, gravityWith, lightWith, walkedPieces, type AreaKind, FLAT, type RoomDraft } from '../room-areas';
import { commitRooms } from '../room-edits';
import type { ToolForm } from '../tool-form';

/** Which area the rows below are about. */
export function areaRows(d: InteriorDeps, draft: RoomDraft, f: ToolForm, kind: AreaKind, shown: () => boolean): void {
  const t = TEXT.interior.gravity;
  const areas = (): readonly { readonly pieces: readonly string[] | null }[] => draft.areas(kind);
  const numbers = (): ReadonlyMap<string, number> => new Map((draft.record ? walkedPieces(draft.record) : []).map((p, i) => [p.id, i + 1]));
  f.choice<number>(t.area, () => {
    const n = numbers();
    return areas().map((a, i) => [i, i === 0 ? t.rest : t.areaOf(i + 1), i === 0 ? t.restTip : t.areaTip((a.pieces ?? []).map((id) => n.get(id) ?? id).join(', '))] as const);
  }, () => draft.shown(kind), (i) => draft.show(kind, i), () => shown() && areas().length > 1);
  f.button(kind === 'gravity' ? t.pieces : t.lightPieces, () => pickPieces(d, draft, kind), { can: () => (shown() && numbers().size > 1 ? true : null) });
  f.button(t.giveUp, () => {
    const at = draft.shown(kind);
    if (kind === 'gravity') draft.set('gravity', draft.areas('gravity').filter((_, i) => i !== at), 0);
    else draft.set('light', draft.areas('light').filter((_, i) => i !== at), 0);
  }, { can: () => (shown() && draft.shown(kind) > 0 ? true : null) });
}

function pickPieces(d: InteriorDeps, draft: RoomDraft, kind: AreaKind): void {
  const { room } = draft;
  if (room === null) return;
  d.state.openTool('roomPieces', {
    pieces: {
      room,
      taken: (ids) => {
        if (draft.room !== room || !draft.record) return;
        // It starts as the area that was shown; what sets it apart is chosen next.
        const at = draft.shown(kind);
        if (kind === 'gravity') {
          const made = gravityWith(draft.areas('gravity'), ids, draft.areas('gravity')[at] ?? FLAT);
          draft.set('gravity', made, indexOf(made, ids));
        } else {
          const lit = draft.areas('light')[at] ?? { light: 'Bright' as const, sunlit: false };
          const made = lightWith(draft.areas('light'), ids, lit, freeGroup(d, draft.record.name));
          draft.set('light', made, indexOf(made, ids));
        }
        d.ctx.status(TEXT.interior.gravity.areaMade);
      },
    },
  });
}
const indexOf = (areas: readonly { readonly pieces: readonly string[] | null }[], ids: readonly string[]): number =>
  Math.max(0, areas.findIndex((a, i) => i > 0 && a.pieces?.length === ids.length && ids.every((id) => a.pieces!.includes(id))));

/** The button that makes what is set up, and the one that leaves it as it was. `made` runs once either is done. */
export function areaEnds(d: InteriorDeps, draft: RoomDraft, f: ToolForm, kind: AreaKind, word: string, label: string, offer: () => Offer | null, made: () => void): void {
  const take = async (): Promise<void> => {
    const { room } = draft;
    const o = offer();
    if (!o || room === null || draft.making) return;
    draft.making = true;
    let done = false;
    try {
      done = await commitRooms(d, label, [room], o.edits);
    } finally {
      draft.making = false;
    }
    if (done && draft.room === room) draft.drop(kind);
    draft.follow();
    made();
  };
  f.button(word, () => void take(), {
    primary: true,
    can: () => {
      const o = offer();
      return o ? canTake(o) : null;
    },
  });
  f.button(TEXT.interior.space.leave, () => draft.drop(kind), { can: () => (draft.has(kind) ? true : null) });
}

/** A slider in a form: its word goes along as it moves, and the value is set as it is let go of. Answers what writes it anew. */
export function range(f: ToolForm, label: string, ends: readonly [string, string], tip: string, o: { count(): number; now(): number; word(i: number): string; set(i: number): void; shown(): boolean }): () => void {
  const row = el('label', 'prop range');
  const slider = el('input');
  const value = el('span', 'value');
  slider.type = 'range';
  slider.min = '0';
  slider.step = '1';
  slider.setAttribute('aria-label', label);
  row.title = tip;
  row.append(el('span', 'name', ends[0]), slider, el('span', 'name', ends[1]), value);
  f.element.append(row);
  let moving = false;
  const write = (i: number): void => {
    value.textContent = o.word(i);
    slider.setAttribute('aria-valuetext', o.word(i));
  };
  slider.addEventListener('input', () => {
    moving = true;
    write(Number(slider.value));
  });
  slider.addEventListener('change', () => {
    moving = false;
    o.set(Number(slider.value));
  });
  return () => {
    row.hidden = !o.shown();
    slider.max = String(Math.max(0, o.count() - 1));
    if (!moving) slider.value = String(o.now());
    write(Number(slider.value));
  };
}
