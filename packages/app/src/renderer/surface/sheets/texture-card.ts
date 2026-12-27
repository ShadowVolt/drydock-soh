// SPDX-License-Identifier: MIT
// The open texture's card, under the list of textures in Detailing: what it holds, and what is done with it as a whole. A guess at
// its strips is shown as such, and goes in the design's notes with Use as Trim Sheet. It follows the open texture; what it needs
// of the pick and the pictures it is told (redraw).
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../../shared/text';
import { noAnswer } from '../../core-log';
import { headedGroup } from '../headed-group';
import { linkedEdits } from '../linked-paint';
import type { OpenTexture } from '../open-texture';
import { listOf, startChoice } from '../paint/layer-rules';
import { bandsOf } from '../use-faces';
import { areaWords, countsOf, holdsWords } from '../use-words';
import { button, el, type SheetsDeps } from './form';
import { stripsOn } from './strips';
import { whyNoTrim } from './trim-picture';

/** Whether the card is folded, kept while the window is open. */
const shut = new Set<string>();

/** `run` behind a button that is gray with `why`, its reason, for a tip. */
function act(label: string, tip: string, why: string | null, run: () => void): HTMLButtonElement {
  const b = button(label, why ?? tip, run);
  b.disabled = why !== null;
  return b;
}

export class TextureCard {
  readonly element = el('div', 'surface-card');
  private readonly group = headedGroup('surface-texture', '', shut);
  private readonly off: () => void;

  constructor(private readonly d: SheetsDeps, private readonly open: OpenTexture) {
    this.element.id = 'texture-card';
    this.off = open.onChange((what) => {
      if (what === 'texture' || what === 'use') this.redraw();
    });
    this.redraw();
  }

  /** The faces picked, the design, the unit or a picture is another. */
  redraw(): void {
    const texture = listOf(this.d.host())?.textures.find((x) => x.id === this.open.id);
    if (!texture) return this.element.replaceChildren();
    const name = el('span', 'is', texture.name);
    name.title = texture.name;
    this.group.title(name);
    const acts = el('div', 'sc-acts');
    acts.append(...this.acts(texture));
    this.group.body.replaceChildren(...this.lines(texture).map((x) => el('p', '', x)), acts);
    if (!this.element.contains(this.group.el)) this.element.append(this.group.el);
  }

  /** What it holds. While the core counts, a texture without strips in the notes says nothing yet. */
  private lines(texture: api.SurfaceTexture): string[] {
    const c = TEXT.surface.column.texture;
    const { use, sheet } = this.open;
    const kept = stripsOn(this.d.host(), texture.id);
    const out: string[] = [];
    if (kept) {
      const pieces = kept.strips.filter((s) => s.kind === 'piece').length;
      out.push((kept.marked ? c.kept : c.drawn)(holdsWords(kept.strips.length - pieces, pieces)));
    } else if (sheet) {
      const n = countsOf(sheet);
      out.push(c.found(holdsWords(n.strips, n.pieces)));
    } else if (use?.faces) out.push(c.picture(use.parts, areaWords(use.area, this.d.units())));
    if (use && !use.faces) out.push(c.unused);
    return out;
  }

  private acts(texture: api.SurfaceTexture): HTMLElement[] {
    const c = TEXT.surface.column.texture, t = TEXT.surface.sheets;
    const h = this.d.host();
    const { use, sheet } = this.open;
    const kept = stripsOn(h, texture.id);
    // A sheet that Drydock draws opens its form, so nothing about its picture stands in the way.
    const no = kept && !kept.marked ? null : whyNoTrim(h, texture.id);
    const edit = (): void => this.d.openPicture?.(texture.id);
    const out: HTMLElement[] = [];
    if (kept) out.push(act(c.edit, c.editTip, no, edit));
    else if (sheet) out.push(act(c.use, c.useTip, no, () => this.keep(texture.id, sheet)), act(c.notTrim, c.notTrimTip, null, () => this.open.putAway()));
    else out.push(act(c.use, t.picture.menuTip, no, edit));
    const all = button(c.pickAll, use && !use.faces ? c.unused : c.pickAllTip, () => this.d.pick?.(this.open.selection('all')));
    all.disabled = !use?.faces;
    out.push(all);
    const stack = 'stack' in texture.source ? h.companion.surface?.stacks?.[texture.source.stack] : undefined;
    if (!stack) out.push(this.start(texture));
    const drawn = (stack?.layers ?? []).filter((l) => l.screen || l.text);
    // A repeating sheet isn't fitted: its strips are laid by Map.
    if (drawn.length && !texture.repeats) out.push(...this.place(texture, drawn.some((l) => l.text)));
    return out;
  }

  /** The guess goes in the notes as it stands, as one step; undo makes it a guess again. */
  private keep(id: string, found: api.TrimUse): void {
    void this.d.commit(TEXT.surface.sheets.picture.steps.use, [api.setTrimBands(id, bandsOf(found))], this.d.host());
  }

  private start(texture: api.SurfaceTexture): HTMLElement {
    const { tip, why } = startChoice(this.d.host(), texture);
    return act(TEXT.surface.column.texture.startLayers, tip, why, () => {
      const on = this.d.host();
      void this.d.sources().then(
        (sources) => this.d.commit(TEXT.surface.layers.steps.start(texture.name), [api.startStack(texture.id, { sources })], on),
        () => this.d.status(TEXT.surface.layers.panel.noSources, 'problem'),
      );
    });
  }

  /** What puts the sheet's displays and lettering on the ship. */
  private place(texture: api.SurfaceTexture, lettering: boolean): HTMLElement[] {
    const c = TEXT.surface.column.texture, t = TEXT.surface.sheets;
    const faces = this.d.faces();
    const put = (label: string, tip: string, step: string, edit: (sources: api.SurfaceSources) => api.Edit): HTMLButtonElement =>
      act(label, tip, faces.length ? null : t.pickFaces, () => {
        const h = this.d.host();
        // For the repack when no slot is free. Without them it draws from the pictures as the design stores them.
        const read = this.d.sources().catch((err: unknown): api.SurfaceSources => (noAnswer('the source pictures', err), {}));
        void read.then((sources) => this.d.host() === h && this.d.commit(step, linkedEdits(h.companion, [edit(sources)]), h));
      });
    const out = [put(c.place, t.placeTip, t.steps.place(texture.name), (sources) => api.applyTexture(faces, texture.id, { projection: 'fit', sources }))];
    if (lettering) out.push(put(c.decal, t.decalTip, t.steps.decal(texture.name), (sources) => api.placeDecal(texture.id, { faces }, { sources })));
    return out;
  }

  dispose(): void {
    this.off();
    this.element.remove();
  }
}
