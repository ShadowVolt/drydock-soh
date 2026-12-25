// SPDX-License-Identifier: MIT
// Pack's preview (design 2026-12-14 §6.3): before the palette is packed again, a dialog says what Pack would do, in
// words (each sheet and its pictures, every sharing of colors with its error, the pictures kept apart and why, the
// slots freed), shows each sheet with its pieces outlined, and the meters before and after. Pack answers yes, Cancel or
// Esc no. Nothing changes until Pack is pressed (Review Focus 2: nothing visible happens without being asked). Every
// figure is core's planPack, worked out in the document worker.
//
// Prior art: texture atlas packers' preview (TexturePacker's sheet view with each sprite's frame outlined).
import type { PackPlanView } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import { meters, type Meter } from './meters';

/** The plan in words: each sheet and its pictures, each sharing of colors with its largest error, what was kept apart, the slots freed. */
export function packLines(plan: Pick<PackPlanView, 'sheets' | 'reductions' | 'apart' | 'freed'>, names: ReadonlyMap<string, string>): string[] {
  const t = TEXT.surface.packPlan;
  const named = (ids: readonly string[]): string => ids.map((id) => names.get(id) ?? id).join(', ');
  return [
    ...plan.sheets.map((s) => t.sheet(s.slot, s.pieces.length)),
    ...plan.reductions.map((r) => t.reduction(named(r.ids), r.error.worst)),
    ...plan.apart.map((a) => t.apart(named(a.ids), a.why)),
    plan.freed.length ? t.freed(plan.freed.join(', ')) : t.nothingFreed,
  ];
}

/** The one pack preview open in the window, if any: a second waits for it. */
let shown: Promise<unknown> = Promise.resolve();

export class PackPreview {
  /** `names` gives each texture id's name, for the plan's words. */
  constructor(private readonly names: () => ReadonlyMap<string, string>) {}

  /** Shows `plan` and answers whether to pack. */
  open(plan: PackPlanView): Promise<boolean> {
    const next = shown.then(() => this.show(plan));
    shown = next.catch(() => undefined);
    return next;
  }

  private show(plan: PackPlanView): Promise<boolean> {
    const t = TEXT.surface.packPlan;
    return new Promise((resolve) => {
      const urls: string[] = [];
      const dialog = document.createElement('dialog');
      dialog.className = 'surface-dialog pack-preview';
      const title = document.createElement('h2');
      title.textContent = t.title;
      const words = document.createElement('div');
      words.className = 'lines';
      for (const l of packLines(plan, this.names())) words.append(Object.assign(document.createElement('p'), { textContent: l }));
      const sheets = document.createElement('div');
      sheets.className = 'sheets';
      for (const s of plan.sheets) {
        const fig = document.createElement('figure');
        const box = document.createElement('div');
        box.className = 'sheet';
        const img = document.createElement('img');
        const url = URL.createObjectURL(new Blob([s.png as Uint8Array<ArrayBuffer>], { type: 'image/png' }));
        urls.push(url);
        img.src = url;
        box.append(img);
        // Each piece outlined, placed in shares of the sheet so it follows the drawn size.
        img.addEventListener('load', () => {
          const w = img.naturalWidth || 1, h = img.naturalHeight || 1;
          for (const p of s.pieces) {
            const o = document.createElement('div');
            o.className = 'piece';
            o.title = this.names().get(p.id) ?? p.id;
            Object.assign(o.style, { left: `${(p.rect[0] / w) * 100}%`, top: `${(p.rect[1] / h) * 100}%`, width: `${(p.rect[2] / w) * 100}%`, height: `${(p.rect[3] / h) * 100}%` });
            box.append(o);
          }
        });
        const cap = document.createElement('figcaption');
        cap.textContent = t.sheet(s.slot, s.pieces.length);
        fig.append(box, cap);
        sheets.append(fig);
      }
      const table = document.createElement('div');
      table.className = 'meters-compare';
      const row = (label: string, ms: Meter[]): HTMLElement => {
        const r = document.createElement('p');
        r.textContent = `${label}: ${ms.map((m) => m.text).join(', ')}`;
        return r;
      };
      table.append(row(t.before, meters(plan.before)), row(t.after, meters(plan.after)));
      const buttons = document.createElement('div');
      buttons.className = 'row';
      const ok = document.createElement('button');
      ok.type = 'button';
      ok.className = 'primary';
      ok.textContent = t.apply;
      const cancel = document.createElement('button');
      cancel.type = 'button';
      cancel.textContent = t.cancel;
      buttons.append(ok, cancel);
      dialog.append(title, words, sheets, table, buttons);
      const finish = (v: boolean): void => {
        dialog.close();
        dialog.remove();
        for (const u of urls) URL.revokeObjectURL(u);
        resolve(v);
      };
      ok.addEventListener('click', () => finish(true));
      cancel.addEventListener('click', () => finish(false));
      dialog.addEventListener('cancel', (e) => {
        e.preventDefault();
        finish(false);
      });
      document.body.append(dialog);
      dialog.showModal();
    });
  }
}
