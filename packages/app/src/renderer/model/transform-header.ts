// SPDX-License-Identifier: MIT
// The header's Pivot, Orientation, Snap and Proportional buttons over the view: text buttons naming the window's choices ("Pivot: Median
// Point", "Orientation: Global"), each opening a small menu, as Blender's header Pivot Point and Transform Orientation
// menus. A pick runs the action through the registry, so the keys, F3 and the menu do one thing. The buttons and their
// menus pass a running move's grab (passesGrab, as the display toggles do): a choice made mid-move doesn't confirm the
// move, and counts from the next one. The Orientation tooltip says when the choice works as Global for what is
// selected, and that several parts share the active one's axes.
import { offered } from '../../shared/detail-tools';
import { withKeys, type ActionId } from '../../shared/keys';
import { TEXT } from '../../shared/text';
import type { WorkspaceContext } from '../workspaces';
import { FALLOFF_ACTIONS, ORIENTATION_ACTIONS, PIVOT_ACTIONS, SNAP_ACTIONS, SNAP_WITH_ACTIONS } from '../actions/transform-choice-actions';
import { FloatingMenu } from '../view/floating-menu';
import { ORIENTATION_NAMES, orientationTip } from '../view/orientation';
import type { PivotKind } from '../view/transform-choices';

type HeaderContext = Pick<WorkspaceContext, 'choices' | 'actions' | 'keymap' | 'keyTip' | 'selection'> & {
  view: Pick<WorkspaceContext['view'], 'element' | 'mode' | 'frames'> & { edit?: Pick<WorkspaceContext['view']['edit'], 'onChange'> };
};
type Menu = Pick<FloatingMenu, 'show'>;

/** What a tab has that snaps besides, as the rooms of Interior do: a word for the Snap button while it is on, and an entry of its own at the head of the menu. */
export interface TabSnap {
  readonly action: ActionId;
  /** On the button. */
  readonly word: string;
  readonly tip: string;
  on(): boolean;
}
let tabSnap: TabSnap | null = null;
const tabSnapTold = new Set<() => void>();
/** Snap over the view stands for the tab's too, in object mode, until the answer is called. */
export function snapsToo(s: TabSnap): { changed(): void; off(): void } {
  const changed = (): void => tabSnapTold.forEach((fn) => fn());
  tabSnap = s;
  changed();
  return {
    changed,
    off: () => {
      if (tabSnap !== s) return;
      tabSnap = null;
      changed();
    },
  };
}

const NAMES: Readonly<Record<PivotKind, string>> = {
  median: TEXT.pivot.median,
  individual: TEXT.pivot.individual,
  cursor: TEXT.pivot.cursor,
  active: TEXT.pivot.active,
};

/** The header's transform choices (Pivot, Orientation, then detailChoices), following the window's choices until disposed. */
export function transformHeader(ctx: HeaderContext, menu: Menu = new FloatingMenu()): { element: HTMLElement; dispose(): void } {
  const seg = document.createElement('div');
  seg.className = 'seg';
  seg.dataset.group = 'transform';
  /** A text button opening `title`'s menu of `entries` under it. */
  const choiceButton = (choice: string, title: string, entries: () => { id: ActionId; label: string; enabled: boolean }[]): HTMLButtonElement => {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.choice = choice;
    b.dataset.passesGrab = '';
    // The keys stay with the view: the button never takes the focus.
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', () => {
      const v = ctx.view.element.getBoundingClientRect();
      const r = b.getBoundingClientRect();
      menu.show(ctx.view.element, [r.left - v.left, 0], title, entries(), (c) => void ctx.actions.run(c.id, ctx.view.mode), { passesGrab: true });
    });
    seg.append(b);
    return b;
  };
  const pivot = choiceButton('pivot', TEXT.pivot.menu, () => PIVOT_ACTIONS.map(([id, kind]) => ({ id, label: NAMES[kind], enabled: true })));
  ctx.keyTip(pivot, () => withKeys(TEXT.pivot.tip, ctx.keymap()));
  const orientation = choiceButton('orientation', TEXT.orientation.menu, () => ORIENTATION_ACTIONS.map(([id, kind]) => ({ id, label: ORIENTATION_NAMES[kind], enabled: true })));
  // Read when shown: what is selected now decides whether Local or Normal works as Global.
  const orientationText = (): string => {
    const several = ctx.view.mode === 'object' && ctx.selection.ids.length > 1;
    return orientationTip(withKeys(TEXT.orientation.tip, ctx.keymap()), ctx.view.frames(), several);
  };
  const tipOrientation = (): void => void ctx.keyTip(orientation, orientationText);
  tipOrientation();
  orientation.addEventListener('mouseenter', tipOrientation);
  const show = (): void => {
    pivot.textContent = TEXT.pivot.button(NAMES[ctx.choices.pivot]);
    orientation.textContent = TEXT.orientation.button(ORIENTATION_NAMES[ctx.choices.orientation]);
    // A narrow row shows the value alone (index.html); the whole words stay the button's name.
    pivot.dataset.value = NAMES[ctx.choices.pivot];
    orientation.dataset.value = ORIENTATION_NAMES[ctx.choices.orientation];
    pivot.ariaLabel = pivot.textContent;
    orientation.ariaLabel = orientation.textContent;
    tipOrientation();
  };
  show();
  const off = ctx.choices.onChange(show);
  const detail = detailChoices(ctx, menu);
  seg.append(...detail.buttons);
  return {
    element: seg,
    dispose: () => {
      off();
      detail.dispose();
    },
  };
}

/** One entry of a detail menu: its action, its words, and whether it is chosen now. */
interface Entry {
  id: ActionId;
  label: string;
  current: boolean;
  separator?: boolean;
  /** Its key is shown beside it. */
  keyed?: boolean;
}

/**
 * The Snap and Proportional buttons with their menus: all that the page has of the two choices is here, so that a layout can
 * place the buttons where it likes. Each button names what is on; its menu marks what is chosen and stays open while more is
 * chosen. Proportional shows in edit mode alone, where it counts, and Falloff Menu (Shift+O) opens at it.
 */
export function detailChoices(ctx: HeaderContext, menu: Menu): { buttons: HTMLButtonElement[]; dispose(): void } {
  const offs: (() => void)[] = [];
  const buttons: HTMLButtonElement[] = [];
  const keyOf = (id: ActionId): { key?: { shown: string } } => (ctx.keymap().some((b) => b.action === id && b.chords.length) ? { key: { shown: withKeys(`{key:${id}}`, ctx.keymap()) } } : {});
  /** A button opening the menu `title`; the answer opens it. */
  const add = (choice: string, title: string, tip: () => string, entries: () => Entry[], shown: () => { text: string; on: boolean; hidden?: boolean }): (() => void) => {
    const b = document.createElement('button');
    b.type = 'button';
    b.dataset.choice = choice;
    b.dataset.passesGrab = '';
    const open = (): void => {
      const v = ctx.view.element.getBoundingClientRect();
      const r = b.getBoundingClientRect();
      const list = entries().map(({ keyed, ...e }) => ({ ...e, enabled: true, ...(keyed ? keyOf(e.id) : {}) }));
      menu.show(ctx.view.element, [Math.max(0, r.left - v.left), 0], title, list, (c) => {
        if (ctx.actions.run(c.id, ctx.view.mode)) open();
      }, { passesGrab: true });
    };
    b.addEventListener('mousedown', (e) => e.preventDefault());
    b.addEventListener('click', open);
    ctx.keyTip(b, () => withKeys(tip(), ctx.keymap()));
    const show = (): void => {
      const s = shown();
      b.textContent = s.text;
      b.classList.toggle('on', s.on);
      b.hidden = s.hidden === true;
    };
    show();
    offs.push(ctx.choices.onChange(show));
    if (choice === 'snap') {
      tabSnapTold.add(show);
      offs.push(() => void tabSnapTold.delete(show));
    }
    if (ctx.view.edit) offs.push(ctx.view.edit.onChange(show));
    buttons.push(b);
    return open;
  };
  if (offered('snapping.toggle')) {
    const t = TEXT.snapping;
    // Edit mode works on a part's own points, where the tab's snapping has no say.
    const tab = (): TabSnap | null => (ctx.view.mode === 'object' ? tabSnap : null);
    add(
      'snap',
      t.menu,
      () => [t.tip, tab()?.tip].filter(Boolean).join('\n'),
      () => {
        const { on, to, with: by } = ctx.choices.snap;
        const mine = tab();
        return [
          ...(mine ? [{ id: mine.action, label: TEXT.actions[mine.action as keyof typeof TEXT.actions], current: mine.on() }] : []),
          ...SNAP_ACTIONS.map(([id, kind], i): Entry => ({ id, label: t[kind], current: to.has(kind), ...(mine && i === 0 ? { separator: true } : {}) })),
          ...SNAP_WITH_ACTIONS.map(([id, w], i): Entry => ({ id, label: TEXT.actions[id], current: by === w, separator: i === 0 })),
          { id: 'snapping.toggle', label: t.switch, current: on, separator: true, keyed: true },
        ];
      },
      () => {
        const { on, to } = ctx.choices.snap;
        const mine = tab();
        const words = [...(mine?.on() ? [mine.word] : []), ...(on ? SNAP_ACTIONS.filter(([, kind]) => to.has(kind)).map(([, kind]) => t[kind]) : [])];
        return { text: t.button(words), on: on || words.length > 0 };
      },
    );
  }
  if (offered('proportional.toggle')) {
    const t = TEXT.proportional;
    const open = add(
      'proportional',
      t.menu,
      () => t.tip,
      () => {
        const c = ctx.choices.proportional;
        return [
          ...FALLOFF_ACTIONS.map(([id, shape]): Entry => ({ id, label: t[shape], current: c.on && c.shape === shape })),
          { id: 'proportional.connected', label: t.connected, current: c.connected, separator: true, keyed: true },
          { id: 'proportional.toggle', label: t.on, current: c.on, separator: true, keyed: true },
        ];
      },
      () => {
        const c = ctx.choices.proportional;
        return { text: t.button(c.on ? t[c.shape] : null), on: c.on, hidden: ctx.view.mode !== 'edit' };
      },
    );
    offs.push(ctx.actions.register('proportional.menu', { run: open, whileBusy: true }, 'edit'));
  }
  return { buttons, dispose: () => offs.forEach((off) => off()) };
}
