// SPDX-License-Identifier: MIT
// Atlas into One Sheet's preview (Surface B Task 5, design 2026-12-14 §5.3): before several textures go onto one new
// sheet, a dialog says what the atlas would do, in words (the textures taken, the sheet's size, its texels per foot,
// the share of it unused, its memory and compressed size, the slots it frees), names each repeating texture whose
// tiling would be drawn out flat on the sheet with its density, and suggests leaving large tiled areas on a slot of
// their own; faces it leaves out (overlays never go into an atlas) are named with why. It shows the sheet as a
// thumbnail. Apply answers yes; Cancel or Esc no. Nothing changes until Apply (Review Focus 1). Every figure is core's
// planAtlas, worked out in the document worker; the full sheet stays there.
//
// Prior art: texture atlas tools' bake preview (a sheet thumbnail with the fill and memory beside it), and A's Pack
// preview (pack-preview.ts), whose look this follows.
import type { AtlasPlanView } from '../../shared/doc-protocol';
import { TEXT } from '../../shared/text';
import { grouped } from '../status-budget';

/** The plan in words: what it takes, the sheet and its costs, the slots freed, the tiling lost (with the suggestion), the faces left out. */
export function atlasLines(plan: Pick<AtlasPlanView, 'textures' | 'sheetPx' | 'pxPerFt' | 'waste' | 'decodedBytes' | 'compressedBytes' | 'freedSlots' | 'tilingLost' | 'refused'>, names: ReadonlyMap<string, string>): string[] {
  const t = TEXT.surface.uv.atlas;
  const name = (id: string): string => names.get(id) ?? id;
  return [
    t.textures(plan.textures.length),
    t.sheet(plan.sheetPx[0], plan.sheetPx[1]),
    t.density(plan.pxPerFt.toFixed(1)),
    t.waste((plan.waste * 100).toFixed(1)),
    t.cost(grouped(plan.decodedBytes)),
    t.compressed(grouped(plan.compressedBytes)),
    plan.freedSlots.length ? t.freed(plan.freedSlots.join(', ')) : t.nothingFreed,
    ...plan.tilingLost.map((x) => t.tilingLost(name(x.texture), x.pxPerFt.toFixed(1))),
    ...(plan.tilingLost.length ? [t.keepTiled] : []),
    ...plan.refused.map((r) => t.refused(String(r.part), r.why)),
  ];
}

/** The one atlas preview open in the window, if any: a second waits for it. */
let shown: Promise<unknown> = Promise.resolve();

export class AtlasPreview {
  /** `names` gives each texture id's name, for the plan's words. */
  constructor(private readonly names: () => ReadonlyMap<string, string>) {}

  /** Shows `plan` and answers whether to apply it. */
  open(plan: AtlasPlanView): Promise<boolean> {
    const next = shown.then(() => this.show(plan));
    shown = next.catch(() => undefined);
    return next;
  }

  private show(plan: AtlasPlanView): Promise<boolean> {
    const t = TEXT.surface.uv.atlas;
    return new Promise((resolve) => {
      const dialog = document.createElement('dialog');
      dialog.className = 'surface-dialog pack-preview atlas-preview';
      const title = document.createElement('h2');
      title.textContent = t.title;
      const words = document.createElement('div');
      words.className = 'lines';
      for (const l of atlasLines(plan, this.names())) words.append(Object.assign(document.createElement('p'), { textContent: l }));
      const sheets = document.createElement('div');
      sheets.className = 'sheets';
      const url = typeof URL.createObjectURL === 'function' ? URL.createObjectURL(new Blob([plan.thumb as Uint8Array<ArrayBuffer>], { type: 'image/png' })) : '';
      const box = document.createElement('div');
      box.className = 'sheet';
      const img = document.createElement('img');
      img.src = url;
      img.alt = t.sheet(plan.sheetPx[0], plan.sheetPx[1]);
      box.append(img);
      sheets.append(box);
      const buttons = document.createElement('div');
      buttons.className = 'row';
      const ok = document.createElement('button');
      ok.type = 'button';
      ok.className = 'primary';
      ok.dataset.action = 'apply';
      ok.textContent = t.apply;
      const cancel = document.createElement('button');
      cancel.type = 'button';
      cancel.dataset.action = 'cancel';
      cancel.textContent = t.cancel;
      buttons.append(ok, cancel);
      dialog.append(title, words, sheets, buttons);
      const finish = (v: boolean): void => {
        dialog.close?.();
        dialog.remove();
        if (url) URL.revokeObjectURL(url);
        resolve(v);
      };
      ok.addEventListener('click', () => finish(true));
      cancel.addEventListener('click', () => finish(false));
      dialog.addEventListener('cancel', (e) => {
        e.preventDefault();
        finish(false);
      });
      document.body.append(dialog);
      dialog.showModal?.();
    });
  }
}
