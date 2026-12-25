// SPDX-License-Identifier: MIT
// Make Room for Textures: an edit needed more palette slots than there are, though Drydock did all that changes nothing on
// the ship. The dialog lists what may be done besides, each with its price, the cheapest that is enough ticked; one button
// does that and the edit in one undo step. Cancel or Esc leaves the ship and the refusal as they were. What there is, what it
// costs and what is enough is core's (roomOffers).
//
// Prior art: the storage managers of phones and consoles (what holds the room, sized, with a suggestion ticked, when an
// install doesn't fit), and HTML's own modal dialog.
import type * as api from '@drydock-soh/core/api';
import type { RoomAnswer } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import type { RoomAsker } from '../worker-host';
import { bareMessage } from '../workspaces';

const STEPS = ['unpin', 'repeat', 'library', 'smaller'] as const;

/** A number of bytes in the largest unit it fills: "340 bytes", "12 KB", "3.4 MB". */
export function sizeWords(bytes: number): string {
  const n = Math.abs(bytes);
  if (n < 1000) return `${Math.round(n)} bytes`;
  return n < 999_500 ? `${Math.round(n / 1000)} KB` : `${(n / 1e6).toFixed(1)} MB`;
}

/** What some offers cost together, in words. `notice`: the license notice's bytes, which come once with any texture of the game's. */
export function priceWords(offers: readonly Pick<api.RoomOffer, 'bytes' | 'fileBytes' | 'step'>[], notice = 0): string {
  const t = TEXT.surface.room;
  const [memory, file] = [offers.reduce((a, o) => a + o.bytes, 0), offers.reduce((a, o) => a + o.fileBytes, offers.some((o) => o.step === 'library') ? notice : 0)];
  if (memory === 0 && file === 0) return t.free;
  return (memory + file < 0 ? t.saves : t.adds)(sizeWords(memory), sizeWords(file));
}

/** The lines under an offer's name. */
export function offerDetails(o: api.RoomOffer, notice = 0): string[] {
  const t = TEXT.surface.room;
  if (o.step === 'unpin') return o.faces ? [] : [t.unused];
  const size = o.size ? t.size(o.size[0], o.size[1]) : '';
  const facts = [t.faces(o.faces), o.was ? t.shrinks(t.size(o.was[0], o.was[1]), size) : size];
  if (o.perFt) facts.push(t.perFoot(o.perFt[1].toFixed(o.perFt[1] < 10 ? 1 : 0), o.perFt[0].toFixed(o.perFt[0] < 10 ? 1 : 0)));
  facts.push(priceWords([o], notice));
  return [facts.join(', '), ...(o.pinned ? [t.alsoUnpins(o.slot)] : []), ...(o.props ? [t.props] : [])];
}

const line = (text: string, className = ''): HTMLParagraphElement => Object.assign(document.createElement('p'), { textContent: text, className });

/** The one that is open, if any: a second waits for it. */
let shown: Promise<unknown> = Promise.resolve();

export const openRoomDialog: RoomAsker = (ask) => {
  const next = shown.then(() => show(ask));
  shown = next.catch(() => undefined);
  return next;
};

function show({ offers, take }: Parameters<RoomAsker>[0]): Promise<boolean> {
  const t = TEXT.surface.room;
  return new Promise((resolve) => {
    const dialog = document.createElement('dialog');
    dialog.className = 'surface-dialog make-room';
    dialog.setAttribute('aria-label', t.title);
    const title = Object.assign(document.createElement('h2'), { textContent: t.title });
    const intro = line(t.working);
    const list = document.createElement('div');
    list.className = 'offers';
    list.hidden = true;
    const total = line('', 'total');
    const problem = line('', 'problem');
    problem.setAttribute('role', 'alert');
    const buttons = document.createElement('div');
    buttons.className = 'row';
    const ok = Object.assign(document.createElement('button'), { type: 'button', className: 'primary', textContent: t.ok, disabled: true });
    const cancel = document.createElement('button');
    cancel.type = 'button';
    cancel.textContent = t.cancel;
    buttons.append(ok, cancel);
    dialog.append(title, intro, list, total, problem, buttons);

    const ticks = new Map<HTMLInputElement, api.RoomOffer>();
    let busy = false;
    let notice = 0;
    const chosen = (): api.RoomOffer[] => [...ticks].filter(([box]) => box.checked).map(([, o]) => o);
    const finish = (made: boolean): void => {
      dialog.close();
      dialog.remove();
      resolve(made);
    };
    const retotal = (): void => {
      const now = chosen();
      total.textContent = now.length ? t.total(priceWords(now, notice)) : t.nothing;
      ok.disabled = busy || now.length === 0;
    };
    const fill = (a: RoomAnswer): void => {
      if (!dialog.isConnected) return;
      // The design moved on meanwhile, or the edit goes through now: what was asked is over.
      if (!a.ok || a.offers === null) return finish(false);
      const found = a.offers;
      notice = found.notice;
      intro.textContent = t.needs(found.short);
      const enough = new Set(found.enough ?? []);
      for (const step of STEPS) {
        const of = found.offers.filter((o) => o.step === step);
        if (!of.length) continue;
        const group = document.createElement('fieldset');
        group.append(Object.assign(document.createElement('legend'), { textContent: t.heads[step] }), line(t.about[step], 'about'));
        for (const o of of) {
          const row = document.createElement('label');
          const box = Object.assign(document.createElement('input'), { type: 'checkbox', checked: enough.has(o.name), disabled: found.enough === null });
          box.addEventListener('change', () => {
            problem.textContent = '';
            retotal();
          });
          ticks.set(box, o);
          const name = Object.assign(document.createElement('span'), { className: 'name', textContent: step === 'unpin' ? t.slot(o.slot, o.textures.join(', ')) : o.textures.join(', ') });
          row.append(box, name, ...offerDetails(o, notice).map((d) => Object.assign(document.createElement('span'), { className: 'detail', textContent: d })));
          group.append(row);
        }
        list.append(group);
      }
      list.hidden = !found.offers.length;
      if (found.enough === null) {
        // Nothing to choose: what there is, and what each would have given.
        intro.textContent = bareMessage(found.refused);
        total.textContent = [t.never, ...found.gives.map((g) => t.gives(t.heads[g.step], g.slots))].join(' ');
        ok.hidden = true;
        cancel.textContent = t.close;
        cancel.focus();
        return;
      }
      retotal();
      ok.focus();
    };
    ok.addEventListener('click', () => {
      busy = true;
      problem.textContent = '';
      retotal();
      for (const box of ticks.keys()) box.disabled = true;
      cancel.disabled = true;
      void take(chosen().map((o) => o.name)).then((why) => {
        if (why === null) return finish(true);
        busy = false;
        for (const box of ticks.keys()) box.disabled = false;
        cancel.disabled = false;
        problem.textContent = (why as { noRoom?: number }).noRoom ? t.notEnough : bareMessage(why.message);
        retotal();
      });
    });
    cancel.addEventListener('click', () => finish(false));
    dialog.addEventListener('cancel', (e) => {
      e.preventDefault();
      if (!busy) finish(false);
    });
    // The keys typed here are the dialog's, none a shortcut of the page.
    dialog.addEventListener('keydown', (e) => e.stopPropagation());
    document.body.append(dialog);
    dialog.showModal();
    offers.then(fill, () => finish(false));
  });
}
