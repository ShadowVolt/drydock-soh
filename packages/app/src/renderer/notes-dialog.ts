// SPDX-License-Identifier: MIT
// File › Bring Back Drydock's Notes: the copies of ships' companions that Drydock keeps on this PC, the newest first, to put
// one into the open design. It is for a ship that was moved or renamed after a save in the game's designer, which opening it
// can't match with its copy; for one that wasn't, opening it asks by itself.
//
// Prior art: HTML's own modal dialog (Esc closes it, the focus stays in it and goes back after).
import type { DrydockBridge } from '../shared/ipc';
import { TEXT } from '../shared/text';
import type { DocumentSession } from './document';

export interface NotesDialogDeps {
  bridge: Pick<DrydockBridge, 'notesCopies'>;
  session: Pick<DocumentSession, 'bringBackNotes'>;
}

/** Shows the list and answers once it is closed, the copy picked put into the design. One that is open already stays. */
export async function openNotesDialog(d: NotesDialogDeps): Promise<void> {
  if (document.querySelector('dialog.notes-copies')) return;
  const t = TEXT.companion.bringBack;
  const copies = await d.bridge.notesCopies();
  if (document.querySelector('dialog.notes-copies')) return;
  const el = document.createElement('dialog');
  el.className = 'notes-copies';
  el.setAttribute('aria-label', t.title);
  const line = (tag: 'h2' | 'p' | 'span', text: string, className = ''): HTMLElement => {
    const x = document.createElement(tag);
    x.textContent = text;
    if (className) x.className = className;
    return x;
  };
  const cancel = document.createElement('button');
  cancel.type = 'button';
  cancel.className = 'cancel';
  cancel.textContent = TEXT.buttons.cancel;
  const list = document.createElement('div');
  list.className = 'list';
  // The keys typed here are the dialog's, none a shortcut of the page.
  el.addEventListener('keydown', (e) => e.stopPropagation());
  const picked = new Promise<(typeof copies)[number] | null>((done) => {
    el.addEventListener('close', () => done(null));
    cancel.addEventListener('click', () => el.close());
    for (const c of copies) {
      const b = document.createElement('button');
      b.type = 'button';
      b.title = c.file;
      b.append(line('span', c.name, 'name'), line('span', new Date(c.savedAt).toLocaleString(), 'when'), line('span', c.file, 'file'));
      b.setAttribute('aria-label', `${t.use}: ${c.name}, ${new Date(c.savedAt).toLocaleString()}`);
      b.addEventListener('click', () => {
        done(c);
        el.close();
      });
      list.append(b);
    }
  });
  el.append(line('h2', t.title), line('p', copies.length ? t.intro : t.none), ...(copies.length ? [list] : []), cancel);
  document.body.append(el);
  el.showModal();
  const c = await picked;
  el.remove();
  if (c) await d.session.bringBackNotes(c.id, c.savedAt);
}
