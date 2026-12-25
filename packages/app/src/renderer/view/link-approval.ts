// SPDX-License-Identifier: MIT
// The approval before a download (Add from link…, and Claude's add_reference_from_url): one dialog over the window
// listing each link's site and size, with a tick box each and the total, as a browser's download prompt names the
// origin and size. Nothing is downloaded without its Download; Esc, the other button or closing it is a no. Main asks
// for it (fetch-references.ts) and downloads only the links ticked. Claude's ask says so, and shows the links refused
// after their size was asked; asks that overlap are shown one after another.
import type { LinkAsk, LinkToApprove } from '../../shared/ipc';
import { TEXT } from '../../shared/text';

/** The total line for the links ticked: their known sizes added up, and how many didn't give one. */
export function approvalTotal(list: readonly LinkToApprove[], ticks: readonly boolean[]): string {
  const chosen = list.filter((_, i) => ticks[i]);
  const known = chosen.reduce((sum, l) => sum + (l.bytes ?? 0), 0);
  return TEXT.reference.total(TEXT.reference.size(known), chosen.filter((l) => l.bytes === null).length);
}

/** The approval on screen, if any: a second one waits for it, so two never stack (one queue a window). */
let shown: Promise<unknown> = Promise.resolve();

/**
 * Shows the list and answers a tick a link, in its order, or null for no. Every link starts ticked. Claude's ask says
 * Claude asked, and lists the links refused after their size was asked; with nothing left to tick, it shows only
 * those, with one OK, and answers null. An ask made while another is open waits until that one is answered.
 */
export function approveLinks(ask: LinkAsk): Promise<boolean[] | null> {
  const next = shown.then(() => showApproval(ask));
  shown = next.catch(() => undefined);
  return next;
}

function showApproval({ from, list, refused }: LinkAsk): Promise<boolean[] | null> {
  return new Promise((resolve) => {
    const t = TEXT.reference;
    const onlyRefused = list.length === 0;
    const dialog = document.createElement('dialog');
    dialog.className = 'link-approval';
    dialog.dataset.from = from;
    const title = document.createElement('h2');
    title.textContent = onlyRefused ? t.refusedTitle : t.approveTitle;
    const lines: HTMLElement[] = [];
    if (from === 'claude' && !onlyRefused) {
      const who = document.createElement('p');
      who.className = 'asked-by';
      who.textContent = t.claudeAsked;
      lines.push(who);
    }
    const note = document.createElement('p');
    note.className = 'note';
    note.textContent = onlyRefused ? t.refusedNote : t.approveNote;
    lines.push(note);
    const boxes = list.map((l, i) => {
      const row = document.createElement('label');
      const box = document.createElement('input');
      box.type = 'checkbox';
      box.checked = true;
      box.dataset.link = String(i);
      const site = document.createElement('span');
      site.className = 'site';
      site.textContent = l.site;
      const size = document.createElement('span');
      size.className = 'size';
      size.textContent = l.bytes === null ? t.sizeUnknown : t.size(l.bytes);
      const url = document.createElement('span');
      url.className = 'url';
      url.textContent = l.url;
      row.append(box, site, size, document.createElement('span'), url);
      return { row, box };
    });
    const refusedRows: HTMLElement[] = [];
    if (refused.length > 0) {
      const heading = document.createElement('p');
      heading.className = 'refused-heading';
      heading.textContent = t.refusedHeading;
      refusedRows.push(heading);
      for (const r of refused) {
        const line = document.createElement('p');
        line.className = r.blocked ? 'refused blocked' : 'refused';
        line.textContent = r.why;
        refusedRows.push(line);
      }
    }
    const total = document.createElement('p');
    total.className = 'total';
    const yes = document.createElement('button');
    yes.type = 'button';
    yes.className = 'primary';
    yes.dataset.action = 'approve-links';
    yes.textContent = t.approve;
    const no = document.createElement('button');
    no.type = 'button';
    no.dataset.action = 'decline-links';
    no.textContent = t.decline;
    const ok = document.createElement('button');
    ok.type = 'button';
    ok.className = 'primary';
    ok.dataset.action = 'ok-refused-links';
    ok.textContent = t.refusedOk;
    const buttons = document.createElement('div');
    buttons.className = 'row';
    if (onlyRefused) buttons.append(ok);
    else buttons.append(no, yes);
    const ticks = (): boolean[] => boxes.map((b) => b.box.checked);
    const update = (): void => {
      total.textContent = approvalTotal(list, ticks());
      yes.disabled = !ticks().some(Boolean);
    };
    for (const b of boxes) b.box.addEventListener('change', update);
    update();
    dialog.append(title, ...lines, ...boxes.map((b) => b.row), ...(onlyRefused ? [] : [total]), ...refusedRows, buttons);

    let answered = false;
    const finish = (answer: boolean[] | null): void => {
      if (answered) return;
      answered = true;
      if (dialog.open) dialog.close();
      dialog.remove();
      resolve(answer);
    };
    yes.addEventListener('click', () => finish(ticks()));
    no.addEventListener('click', () => finish(null));
    ok.addEventListener('click', () => finish(null));
    // Esc, or the dialog closed any other way, is a no.
    dialog.addEventListener('close', () => finish(null));
    document.body.append(dialog);
    dialog.showModal();
    // The safe choice has the focus, so a stray Enter downloads nothing.
    (onlyRefused ? ok : no).focus();
  });
}
