// SPDX-License-Identifier: MIT
// Interior's own tools on the shared shelf at the view's left edge, under Select to Eraser: those of the job on show, with icon and name. The shelf itself folds to icons
// (frame/tool-shelf.ts). A button with kinds (shelf-kinds.ts) lists them and begins the one that is picked, one with a single kind begins that, and while its tool is open a click
// puts it away. The others (jobs.ts) run an action, so a key, F3 and a button do the same.
import { shownOf } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import { el } from '../systems/dom';
import { FloatingMenu } from '../view/floating-menu';
import type { InteriorDeps, InteriorPanel } from './deps';
import { SHELF, type ShelfItem } from './jobs';
import { shelfIcon } from './shelf-icons';
import { BUTTONS, type ShelfButton, type ShelfKind } from './shelf-kinds';
import type { InteriorChange } from './state';

const menu = new FloatingMenu();

/** The kind of a button whose tool is open. */
const openNow = (b: ShelfButton, d: InteriorDeps): ShelfKind | undefined => b.kinds(d).find((k) => !k.stays && k.on?.(d));

export class Shelf implements InteriorPanel {
  readonly element = el('div');
  private readonly groups = el('div', 'shelf-groups');
  private readonly buttons: { readonly item: ShelfItem; readonly b: HTMLButtonElement }[] = [];
  private readonly withKinds: { readonly of: ShelfButton; readonly b: HTMLButtonElement }[] = [];
  /** The button whose kinds were listed last, and the one whose list the press that is on its way has closed. */
  private listed: string | null = null;
  private shut: string | null = null;
  private readonly offs: (() => void)[];
  /** Forget the buttons' tips. */
  private tips: (() => void)[] = [];

  /** `shelf`: the shared one, which this stands in after Select to Eraser. */
  constructor(private readonly d: InteriorDeps, shelf: HTMLElement) {
    this.element.id = 'shelf-interior';
    this.element.setAttribute('role', 'group');
    this.element.setAttribute('aria-label', TEXT.interior.tab);
    this.element.append(this.groups);
    // Before the hull tools, which come and go with a picked thing.
    const first = shelf.querySelector<HTMLElement>('#tools');
    if (first) first.after(this.element);
    else shelf.append(this.element);
    this.offs = [d.ctx.jobs.interior.onChange(() => this.fill()), d.ctx.view.edit.onChange(() => this.show()), () => menu.close()];
    // Before the menu's own, which closes it at any press outside.
    const pressed = (): void => void (this.shut = menu.open ? this.listed : null);
    window.addEventListener('pointerdown', pressed, true);
    this.offs.push(() => window.removeEventListener('pointerdown', pressed, true));
    this.fill();
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('tool') || what.has('design')) this.show();
  }
  dispose(): void {
    for (const off of [...this.offs, ...this.tips]) off();
    this.element.remove();
  }

  private fill(): void {
    this.buttons.length = this.withKinds.length = 0;
    for (const off of this.tips.splice(0)) off();
    menu.close();
    const kinds = BUTTONS[this.d.ctx.jobs.interior.now];
    if (kinds.length) {
      const group = el('div', 'shelf-group');
      group.append(...kinds.map((k) => this.makeKinds(k)));
      this.groups.replaceChildren(group);
      return this.show();
    }
    const group = el('div', 'shelf-group');
    for (const item of SHELF[this.d.ctx.jobs.interior.now]) {
      const b = this.make(item);
      this.buttons.push({ item, b });
      group.append(b);
    }
    this.groups.replaceChildren(group);
    this.show();
  }

  /** A button that lists its kinds, or begins the one it has. */
  private makeKinds(of: ShelfButton): HTMLElement {
    const { d } = this;
    const b = el('button');
    b.type = 'button';
    b.dataset.tool = b.dataset.button = of.id;
    b.append(shelfIcon(of.icon), el('span', 'label', of.word));
    b.setAttribute('aria-label', of.word);
    const one = (): ShelfKind | null => {
      const kinds = of.kinds(d);
      return kinds.length === 1 ? kinds[0]! : null;
    };
    if (!one()) b.setAttribute('aria-haspopup', 'menu');
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => {
      const shown = this.shut === of.id;
      this.shut = null;
      const k = one();
      if (openNow(of, d)) d.state.openTool(null);
      else if (k) k.run(d);
      // The press that comes with this click has closed the list.
      else if (!shown) void this.list(of, b);
      this.show();
    });
    this.tips.push(d.ctx.keyTip(b, () => {
      const tip = one()?.tip;
      return [of.word, of.tip, ...(tip && tip !== of.tip ? [tip] : [])].join('\n');
    }));
    this.withKinds.push({ of, b });
    return b;
  }
  /** The list of a button's kinds, beside it in the view. */
  private async list(of: ShelfButton, b: HTMLButtonElement): Promise<void> {
    const { d } = this;
    await of.ready?.(d);
    // Another job is on show meanwhile, or the tab is gone.
    if (!b.isConnected) return;
    const { element } = d.ctx.view;
    const [at, view] = [b.getBoundingClientRect(), element.getBoundingClientRect()];
    const kinds = of.kinds(d);
    const choices = kinds.map((k, i) => {
      const can = k.can?.(d) ?? true;
      return { id: k.id, label: k.word, enabled: can === true, ...(can === true ? {} : { why: can }), ...(k.tip ? { tip: k.tip } : {}), ...(k.on?.(d) ? { current: true } : {}), separator: i > 0 && kinds[i - 1]!.under !== k.under, ...(k.under && k.under !== k.word && kinds[i - 1]?.under !== k.under ? { heading: k.under } : {}) };
    });
    menu.show(element, [at.right - view.left + 4, at.top - view.top], of.word, choices, (c) => {
      kinds.find((x) => x.id === c.id)?.run(d);
      this.show();
    }, { scroll: kinds.length > 16 });
    this.listed = of.id;
  }

  private make({ action, icon }: ShelfItem): HTMLButtonElement {
    const { ctx } = this.d;
    const b = el('button');
    b.type = 'button';
    b.append(shelfIcon(icon), el('span', 'label', wordOf(action)));
    b.setAttribute('aria-label', wordOf(action));
    b.dataset.tool = b.dataset.action = action;
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => void ctx.actions.run(action, ctx.view.mode));
    this.tips.push(ctx.keyTip(b, () => {
      const keys = ctx.keymap().filter((k) => k.action === action && k.chords.length > 0).map((k) => shownOf(k, undefined, ctx.keymap()));
      return [wordOf(action), TEXT.keymap[action].what, ...keys].join('\n');
    }));
    return b;
  }

  private show(): void {
    const { ctx } = this.d;
    // While a room is shaped the hull tools have the shelf.
    this.element.hidden = ctx.view.edit.on;
    for (const { of, b } of this.withKinds) {
      const kinds = of.kinds(this.d);
      const on = openNow(of, this.d) !== undefined;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
      // A list has its gray entries, each with its reason.
      b.disabled = kinds.length === 1 && (kinds[0]!.can?.(this.d) ?? true) !== true;
    }
    for (const { item, b } of this.buttons) {
      const on = item.action === `interior.${this.d.state.tool}`;
      b.classList.toggle('on', on);
      b.setAttribute('aria-pressed', String(on));
      b.disabled = ctx.actions.available(item.action, ctx.view.mode) !== true;
    }
  }
}

const wordOf = (a: ShelfItem['action']): string => TEXT.interior.tools[a as keyof typeof TEXT.interior.tools];
