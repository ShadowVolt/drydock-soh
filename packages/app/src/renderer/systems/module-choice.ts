// SPDX-License-Identifier: MIT
// The button of a module's place: its picture and its name, and under it, once clicked, every module that fits. Pointing at
// one shows what it would change; a click fits it, as one undo step. Where the stations of one kind hold different modules the
// button says how many, and the list starts with them: one kind is changed alone, or all of them together. With some of them
// picked in the view, a choice is for those alone until the user says otherwise.
import * as api from '@drydock-soh/core/api';
import { TEXT } from '../../shared/text';
import { el, setText, syncChildren } from './dom';
import { moduleIcon, setModuleIcon } from './module-icons';
import { moduleEdits, modulesOf, partsOf, type ForParts, type ModulePlace } from './module-places';

export interface ModuleChoiceDeps {
  /** The button was pressed. */
  toggle(id: string): void;
  /** Module `m` was chosen for the parts `which` says. */
  fit(p: ModulePlace, which: ForParts, m: api.ModuleInfo): void;
  /** The pointer or the keys rest on a module; null: they left. */
  preview(edits: api.Edit[] | null): void;
  /** A part's name in words. */
  nameOf(id: number): string | null;
}

export const moduleName = (cid: number): string => (cid === 0 ? TEXT.systems.noModule : (api.moduleInfo(cid)?.name ?? TEXT.systems.noModule));

export class ModuleChoice {
  readonly element = el('div', 'module');
  private readonly button = el('button', 'module-open');
  private readonly icon = moduleIcon();
  private readonly slotName = el('span', 'module-slot');
  private readonly name = el('span', 'module-name');
  private readonly list = el('div', 'module-list');
  private readonly kindsEl = el('div', 'module-kinds');
  private readonly optionsEl = el('div', 'options');
  private readonly kinds = new Map<number | 'picked' | null, HTMLButtonElement>();
  private readonly options = new Map<number, HTMLButtonElement>();
  private place: ModulePlace | null = null;
  /** What a choice changes: a kind, the parts picked in the view, or all (null). */
  private kind: number | 'picked' | null = null;
  /** The place's parts that are picked, while others of it aren't; else none. */
  private picked: readonly number[] = [];
  private open = false;

  constructor(id: string, private readonly d: ModuleChoiceDeps) {
    this.element.dataset.slot = id;
    this.button.type = 'button';
    const words = el('span', 'module-words');
    words.append(this.slotName, this.name);
    this.button.append(this.icon, words);
    this.button.addEventListener('click', () => d.toggle(id));
    this.element.append(this.button);
    this.list.append(this.kindsEl, this.optionsEl);
  }

  /** `picked`: the parts picked in the view. */
  draw(p: ModulePlace, open: boolean, picked: readonly number[]): void {
    const t = TEXT.systems;
    this.place = p;
    const all = partsOf(p, null);
    const some = all.filter((id) => picked.includes(id));
    const alone = some.length < all.length ? some : [];
    if (alone.join() !== this.picked.join()) {
      this.picked = alone;
      this.kind = alone.length ? 'picked' : null;
    }
    const one = p.kinds.length === 1 ? p.kinds[0]! : null;
    setText(this.slotName, one && one.parts.length > 1 ? t.placeCount(p.name, one.parts.length) : p.name);
    const says = one ? moduleName(one.cid) : t.moduleKinds(p.kinds.length);
    setText(this.name, says);
    setModuleIcon(this.icon, one ? one.cid : p.kinds[0]!.cid);
    const stations = p.kinds.flatMap((k) => k.parts.map((id) => t.kindAt(this.d.nameOf(id) ?? t.partModule.gone, moduleName(k.cid))));
    this.button.title = [p.slot !== null ? t.slotTip(p.name) : t.placeTip(p.name), ...stations.slice(0, 12)].join('\n');
    this.button.setAttribute('aria-label', `${p.name}: ${says}`);
    this.button.setAttribute('aria-expanded', String(open));
    this.element.classList.toggle('none', one?.cid === 0);
    this.element.classList.toggle('open', open);
    if (!open) {
      if (this.open) {
        this.list.remove();
        this.optionsEl.replaceChildren();
        this.options.clear();
        this.kind = this.picked.length ? 'picked' : null;
      }
      this.open = false;
      return;
    }
    if (!this.open) this.element.append(this.list);
    this.open = true;
    if (typeof this.kind === 'number' && !p.kinds.some((k) => k.cid === this.kind)) this.kind = null;
    this.drawKinds(p);
    const chosen = modulesOf(p, this.which());
    const wanted = p.fits.map((m) => {
      const b = this.options.get(m.cid) ?? this.option(m);
      const now = chosen.length === 1 && chosen[0] === m.cid;
      b.classList.toggle('current', now);
      b.setAttribute('aria-pressed', String(now));
      return b;
    });
    syncChildren(this.optionsEl, wanted);
  }

  focus(): void {
    this.button.focus();
  }

  /** Brings it into sight, with its choices when they are open. */
  show(): void {
    this.element.scrollIntoView?.({ block: 'nearest' });
  }

  private which(): ForParts {
    return this.kind === 'picked' ? this.picked : this.kind;
  }

  /** Which of the place's parts a choice below changes: the picked ones, all, or a kind. Where there are several it says so before the click. */
  private drawKinds(p: ModulePlace): void {
    const t = TEXT.systems;
    const several = p.kinds.length > 1;
    const all = partsOf(p, null).length;
    this.kindsEl.hidden = all < 2;
    const wanted: HTMLElement[] = [];
    const want = (kind: number | 'picked' | null, text: string, tip: string): void => {
      let b = this.kinds.get(kind);
      if (!b) {
        b = el('button', 'module-kind');
        b.type = 'button';
        b.addEventListener('click', () => {
          this.kind = kind;
          if (this.place) this.draw(this.place, true, this.picked);
        });
        this.kinds.set(kind, b);
      }
      setText(b, text);
      b.title = tip;
      b.classList.toggle('on', this.kind === kind);
      b.setAttribute('aria-pressed', String(this.kind === kind));
      wanted.push(b);
    };
    const names = (ids: readonly number[]): string => ids.map((id) => this.d.nameOf(id) ?? t.partModule.gone).join('\n');
    if (this.picked.length) want('picked', t.kindPicked(this.picked.length), names(this.picked));
    if (!this.kindsEl.hidden) want(null, t.kindAll(all), t.kindAllTip);
    if (several) for (const k of p.kinds) want(k.cid, t.kindOf(k.parts.length, moduleName(k.cid)), names(k.parts));
    for (const k of [...this.kinds.keys()]) if (typeof k === 'number' && !p.kinds.some((x) => x.cid === k)) this.kinds.delete(k);
    syncChildren(this.kindsEl, wanted);
  }

  private option(m: api.ModuleInfo): HTMLButtonElement {
    const b = el('button', 'option');
    b.type = 'button';
    b.dataset.cid = String(m.cid);
    const pic = moduleIcon();
    setModuleIcon(pic, m.cid);
    b.append(pic, el('span', 'module-name', m.name));
    const rest = (): void => {
      const edits = this.place ? moduleEdits(this.place, this.which(), m.cid) : [];
      if (edits.length) this.d.preview(edits);
    };
    b.addEventListener('click', () => {
      if (this.place && moduleEdits(this.place, this.which(), m.cid).length) this.d.fit(this.place, this.which(), m);
    });
    b.addEventListener('pointerenter', rest);
    b.addEventListener('pointerleave', () => this.d.preview(null));
    // Going through the list with the keys shows the same as the pointer.
    b.addEventListener('focus', rest);
    b.addEventListener('blur', () => this.d.preview(null));
    this.options.set(m.cid, b);
    return b;
  }
}
