// SPDX-License-Identifier: MIT
// The application menu, its keys from the effective keymap (MenuOptions.keymap). Items show their key
// (registerAccelerator: false) but don't act on it: the page handles every key, so Ctrl+S or Ctrl+Z never fires twice,
// and test key presses (which never reach menu accelerators) take the same path as a person's. Clicking an item sends
// its action, as the key would.
import type { MenuItemConstructorOptions } from 'electron';
import { ADD_ENTRIES, addEntryAvailable } from '../shared/add-menu';
import { actionFor, menuAccelerator, type ActionId, type Binding } from '../shared/keys';
import { interiorRows, menuEntries, movingPartRows, selectRows, UV_ROWS, type BarRow, type HullToolEntry, type ModelMenuState } from '../shared/model-menus';
import { actionOn } from '../shared/switches';
import { TEXT } from '../shared/text';

export interface MenuOptions {
  platform: NodeJS.Platform;
  /** Adds the developer tools item (unpackaged runs only). */
  dev: boolean;
  /**
   * The developer tools item: main opens the tools of the tab the menu acts on. (The item's toggleDevTools role would
   * open those of the focused webContents, which may be the window's tab strip.)
   */
  devTools?: () => void;
  /** Undo and redo labels of the focused window's design; null greys the item out. Leave out when unknown. */
  undoLabel?: string | null;
  redoLabel?: string | null;
  /** The focused window's mode and counts: the Select, Add, Object or Mesh, Tools, Moving Parts and UV menus. Null or left out, none of them shows. */
  model?: ModelMenuState | null;
  command(action: ActionId): void;
  /** The keymap with the user's overrides (effectiveKeymap): each item shows the key of its action's first row that has one. */
  keymap: readonly Binding[];
  /** Whether the app clipboard holds a clip: Edit › Paste is grayed without one. */
  clip: boolean;
  /**
   * The menu's window has no tab (the empty pane): every item that needs a design is grayed, F1 too (its list is a
   * design page's). Left on: EMPTY_MENU_ACTIONS (About and Preferences among them) and Quit.
   */
  empty?: boolean;
  /**
   * A question is up over the menu's window: Quit and File › Close are grayed until it is answered, as the native box
   * blocked its window's menu. (The other items already do nothing then: main's command() returns.) The macOS app
   * menu's own Quit is the system's and stays on.
   */
  questionUp?: boolean;
  /** Whether surface effects play (Settings.effectsPlay): View › Animate Effects shows it checked. */
  effectsPlay?: boolean;
  /**
   * View › Animate Effects was clicked: play (true) or pause. Electron has flipped the checkbox before this runs, so main
   * builds the menu again when it can't take the change (a question up).
   */
  setEffectsPlay?(on: boolean): void;
  /** Whether the parts only the game reads show (Settings.gameParts): View › Show Game Parts shows it checked. */
  gameParts?: boolean;
  /** View › Show Game Parts was clicked: show or hide them, as setEffectsPlay takes its own. */
  setGameParts?(on: boolean): void;
  /** Whether editor mod overlays show (default true): View › Show Mod Overlays shows it checked. */
  modOverlays?: boolean;
  /** View › Show Mod Overlays was clicked: show or hide them. */
  setModOverlays?(on: boolean): void;
  /** Tools › Mods… was clicked: asks the active window to open the Mod Manager dialog. */
  openModsManager?(): void;
  /** Help › Mod Authoring Guide was clicked: opens the offline Mod Authoring Guide in the built-in reader window. */
  openModGuide?(): void;
}

/**
 * The items a window with no tab keeps on: main does them without a design. New, Open and Preferences are the empty
 * window's own (empty-window.ts EMPTY_WINDOW_ACTIONS); Open in New Window, Connect Claude Code and About need no tab either.
 */
const EMPTY_MENU_ACTIONS: readonly ActionId[] = ['file.new', 'file.open', 'app.preferences', 'file.openInNewWindow', 'help.connectClaude', 'help.about', 'help.welcome', 'help.guide', 'help.wiki', 'help.diagnostics', 'help.logFolder', 'help.claudePane', 'help.checkUpdates'];

export function menuTemplate(o: MenuOptions): MenuItemConstructorOptions[] {
  // The first row of the action with a key a menu can show: Front keeps 1 when its Numpad 1 is unbound.
  const accel = (a: ActionId): string | undefined => {
    for (const b of o.keymap) {
      const k = b.action === a ? menuAccelerator(b) : undefined;
      if (k !== undefined) return k;
    }
    return undefined;
  };
  const item = (action: ActionId, label: string, extra: Partial<MenuItemConstructorOptions> = {}) => {
    const a = accel(action);
    const it: MenuItemConstructorOptions = { label, click: () => o.command(action), ...extra };
    if (o.empty && !EMPTY_MENU_ACTIONS.includes(action)) it.enabled = false;
    if (a !== undefined) {
      it.accelerator = a;
      it.registerAccelerator = false;
    }
    return it;
  };
  // A row of a part that is switched off is left out (shared/switches.ts).
  const switched = (action: ActionId, label: string): MenuItemConstructorOptions[] => (actionOn(action) ? [item(action, label)] : []);
  const undo =
    o.undoLabel === undefined
      ? item('edit.undo', TEXT.menu.undo)
      : item('edit.undo', o.undoLabel === null ? TEXT.menu.undo : TEXT.menu.undoThis(o.undoLabel), {
          enabled: o.undoLabel !== null,
        });
  const redo =
    o.redoLabel === undefined
      ? item('edit.redo', TEXT.menu.redo)
      : item('edit.redo', o.redoLabel === null ? TEXT.menu.redo : TEXT.menu.redoThis(o.redoLabel), {
          enabled: o.redoLabel !== null,
        });
  const view: MenuItemConstructorOptions[] = [
    item('view.frameAll', TEXT.menu.frameAll),
    item('view.frameSelected', TEXT.menu.frameSelected),
    item('view.localView', TEXT.menu.localView),
    item('view.cursorCenterFrame', TEXT.cursor.centerFrame),
    { type: 'separator' },
    item('view.asInGame', TEXT.menu.asInGame),
    item('view.shipState', TEXT.menu.shipState),
    item('view.form', TEXT.menu.form),
    item('view.wireframe', TEXT.menu.wireframe),
    item('view.xray', TEXT.menu.xray),
    item('view.faceOrientation', TEXT.menu.faceOrientation),
    { type: 'separator' },
    // The cuts: plain items, as the page keeps the state per tab (its status bar and the strip over the view say what is on).
    item('view.floorView', TEXT.menu.floorView),
    item('floor.up', TEXT.menu.floorUp),
    item('floor.down', TEXT.menu.floorDown),
    item('view.heightCut', TEXT.menu.heightCut),
    item('view.clipBox', TEXT.menu.clipBox),
    { type: 'separator' },
    // The camera moves, per tab: Stand Here waits for a click on a floor, Walk Navigation runs until a click or Esc.
    // Object mode's: F3 and the registry have it nowhere else, so the item is grayed in edit mode.
    item('view.standHere', TEXT.menu.standHere, { enabled: o.model?.mode !== 'edit' }),
    item('view.walk', TEXT.menu.walk),
    item('view.preview', TEXT.menu.preview),
    { type: 'separator' },
    {
      label: TEXT.menu.viewFrom,
      submenu: [
        item('view.front', TEXT.menu.front),
        item('view.back', TEXT.menu.back),
        item('view.right', TEXT.menu.right),
        item('view.left', TEXT.menu.left),
        item('view.top', TEXT.menu.top),
        item('view.bottom', TEXT.menu.bottom),
        item('view.flip', TEXT.menu.flip),
        item('view.ortho', TEXT.menu.ortho),
        item('view.pie', TEXT.menu.viewPie),
      ],
    },
    { type: 'separator' },
    // A setting, as Animate Effects below is.
    {
      label: TEXT.menu.gameParts,
      type: 'checkbox',
      checked: o.gameParts === true,
      click: () => o.setGameParts?.(o.gameParts !== true),
      ...(o.questionUp || o.empty ? { enabled: false } : {}),
    },
    {
      label: 'Show Mod Overlays',
      type: 'checkbox',
      checked: o.modOverlays !== false,
      click: () => o.setModOverlays?.(o.modOverlays === false),
      ...(o.questionUp || o.empty ? { enabled: false } : {}),
    },
    item('view.saveImage', TEXT.menu.saveImage),
    // A setting, not a page action: its checkbox shows it, and a click asks main for the other state (setEffectsPlay).
    // Grayed while a question is up over the menu's window, as Quit and Close are.
    {
      label: TEXT.menu.animateEffects,
      type: 'checkbox',
      checked: o.effectsPlay === true,
      click: () => o.setEffectsPlay?.(o.effectsPlay !== true),
      ...(o.questionUp || o.empty ? { enabled: false } : {}),
    },
  ];
  if (o.dev) view.push({ type: 'separator' }, { label: TEXT.menu.devTools, click: () => o.devTools?.(), ...(o.empty ? { enabled: false } : {}) });
  // A row of a menu only the app menu draws (model-menus.ts BarRow). A heading is a grayed item: native menus have no other.
  const row = (r: BarRow): MenuItemConstructorOptions => {
    if (r === 'line') return { type: 'separator' };
    if ('heading' in r) return { label: r.heading, enabled: false };
    const it = item(r.action, r.label, { enabled: r.enabled && !o.empty, ...(r.checked === undefined ? {} : { type: 'checkbox' as const, checked: r.checked }) });
    if (r.keyless) delete it.accelerator;
    return it;
  };
  const top = (label: string, submenu: MenuItemConstructorOptions[]): MenuItemConstructorOptions => ({ label, submenu });
  const hullItem = (t: HullToolEntry): MenuItemConstructorOptions => item(t.action, t.label, t.key ? { accelerator: t.key.accelerator, registerAccelerator: false } : {});
  // A native item can't show why it is grayed: it keeps its key hint only. The right-click menu shows the reason.
  const model = o.model ? menuEntries(o.model, o.keymap) : null;
  const modelItems: MenuItemConstructorOptions[] = [];
  const toolItems: MenuItemConstructorOptions[] = [];
  for (const e of model?.entries ?? []) {
    if (e.kind === 'hullTools') toolItems.push(...e.tools.map(hullItem));
    else if (e.kind === 'separator') modelItems.push({ type: 'separator' });
    else if (e.inSelect) continue;
    else if (e.submenu !== undefined) {
      // Entries in a row with the same submenu go in it (Object › Show/Hide).
      const last = modelItems[modelItems.length - 1];
      const into = last?.label === e.submenu && Array.isArray(last.submenu) ? last.submenu : null;
      const it = item(e.action, e.label, { enabled: e.enabled });
      if (into) into.push(it);
      else modelItems.push({ label: e.submenu, submenu: [it] });
    } else modelItems.push(item(e.action, e.label, { enabled: e.enabled }));
  }
  // The line that stood over the tools has nothing under it here.
  if (modelItems[modelItems.length - 1]?.type === 'separator') modelItems.pop();
  // The menus of the design in the window: all there once its page has said its mode, in both modes, so the bar holds still.
  const state = o.model?.mode != null ? o.model : null;
  const selectMenu = state ? [top(TEXT.menu.select, selectRows(state).map(row))] : [];
  // Blender's Add menu, before Object: the shapes, Loft, Kit Piece, Prop and Furniture, grayed in edit mode and as
  // addEntryAvailable says for the tab's design (Prop in a prop library).
  const inLibrary = { library: state?.props?.library === true };
  const addOn = (a: (typeof ADD_ENTRIES)[number]['action']): boolean => state?.mode === 'object' && addEntryAvailable(a, inLibrary) === true;
  const addMenu = state
    ? [
        top(
          TEXT.menu.add,
          // "As Mesh (detail)" is a tick under the shapes: checked while the page says the next shapes are added as Mesh.
          ADD_ENTRIES.flatMap((e): MenuItemConstructorOptions[] =>
            e.action === 'add.asMesh'
              ? [{ type: 'separator' }, item(e.action, TEXT.actions[e.action], { type: 'checkbox', checked: state.asMesh === true, enabled: addOn(e.action) })]
              : [item(e.action, TEXT.actions[e.action], { enabled: addOn(e.action) })],
          ),
        ),
      ]
    : [];
  const modelMenu = model ? [top(model.title, modelItems)] : [];
  if (o.openModsManager) {
    if (toolItems.length) toolItems.push({ type: 'separator' });
    toolItems.push({ label: `${TEXT.modsManager.title}…`, click: () => o.openModsManager?.(), ...(o.questionUp ? { enabled: false } : {}) });
  }
  const toolMenu = toolItems.length ? [top(TEXT.menu.tools, toolItems)] : [];
  const movingMenu = state ? [top(TEXT.menu.movingParts, movingPartRows(state).map(row))] : [];
  // Interior shows on every tab, and before a page has said anything.
  const interiorMenu = top(TEXT.menu.interior, interiorRows(o.model).map(row));
  const uvMenu = state ? [top(TEXT.menu.uv, UV_ROWS.map(row))] : [];
  // Copy and Paste are object mode's, as Blender's copy buffer is: grayed in edit mode (or before the page said), Copy
  // with no part selected, and Paste with nothing on the app clipboard.
  const copyOn = o.model?.mode === 'object' && o.model.parts > 0;
  const pasteOn = o.clip && o.model?.mode === 'object';
  // Import and Export work in either mode: grayed before the page said.
  const paged = o.model?.mode != null;
  const appMenu: MenuItemConstructorOptions[] = o.platform === 'darwin' ? [{ role: 'appMenu' }] : [];
  return [
    ...appMenu,
    {
      label: TEXT.menu.file,
      submenu: [
        item('file.new', TEXT.menu.new),
        { type: 'separator' },
        item('file.open', TEXT.menu.open),
        item('file.openInNewWindow', TEXT.menu.openInNewWindow),
        item('file.openFolder', TEXT.menu.openFolder),
        item('file.import', TEXT.menu.import, { enabled: paged }),
        item('file.export', TEXT.menu.export, { enabled: paged }),
        // The project's prop library, from any tab: grayed when the page says the window has no project folder (its
        // action and F3 say why), and on before the page said.
        // Reload Library needs placed props, Relocate Library… a library the design can't find (the page's prop menu
        // state, shared/prop-menu.ts libraryWhy): both grayed until the page says.
        {
          label: TEXT.menu.propLibrary,
          submenu: [
            item('library.open', TEXT.actions['library.open'], { enabled: o.model?.props?.project !== false }),
            item('library.reload', TEXT.actions['library.reload'], { enabled: o.model?.props?.anyPlaced === true }),
            item('library.relocate', TEXT.menu.relocateLibrary, { enabled: o.model?.props?.relocatable === true }),
          ],
        },
        { type: 'separator' },
        item('file.save', TEXT.menu.save),
        item('file.saveAs', TEXT.menu.saveAs),
        item('file.bringBackNotes', TEXT.menu.bringBackNotes),
        { type: 'separator' },
        item('file.shipProperties', TEXT.menu.shipProperties),
        // Finalize and the game library: the page runs them (in the Launch column), from any tab; no default keys.
        item('file.finalize', TEXT.menu.finalize),
        item('file.saveToLibrary', TEXT.menu.saveToLibrary),
        { type: 'separator' },
        item('file.close', TEXT.menu.close, o.questionUp ? { enabled: false } : {}),
        { label: TEXT.menu.quit, role: 'quit', ...(o.questionUp ? { enabled: false } : {}) },
      ],
    },
    {
      label: TEXT.menu.edit,
      submenu: [
        undo,
        redo,
        item('repeat.last', TEXT.menu.repeatLast),
        item('history.list', TEXT.menu.undoHistory, o.undoLabel === undefined ? {} : { enabled: o.undoLabel !== null || o.redoLabel !== null }),
        { type: 'separator' },
        item('object.copy', TEXT.menu.copy, { enabled: copyOn }),
        item('object.paste', TEXT.menu.paste, { enabled: pasteOn }),
        item('object.pastePlain', TEXT.menu.pastePlain, { enabled: pasteOn }),
        { type: 'separator' },
        item('search.menu', TEXT.menu.search),
        { type: 'separator' },
        item('app.preferences', TEXT.menu.preferences),
      ],
    },
    ...selectMenu,
    { label: TEXT.menu.view, submenu: view },
    ...addMenu,
    ...modelMenu,
    ...toolMenu,
    ...movingMenu,
    interiorMenu,
    ...uvMenu,
    {
      label: TEXT.menu.help,
      submenu: [
        ...switched('help.buildGuide', TEXT.actions['help.buildGuide']),
        item('help.guide', TEXT.actions['help.guide']),
        item('help.wiki', TEXT.actions['help.wiki']),
        ...(o.openModGuide ? [{ label: 'Mod Authoring Guide', click: () => o.openModGuide?.(), ...(o.questionUp ? { enabled: false } : {}) }] : []),
        item('help.keys', TEXT.menu.keys),
        { type: 'separator' },
        ...switched('help.claudePane', TEXT.aiAssistant.menuPane),
        item('help.connectClaude', `${TEXT.aiAssistant.menuConnect}…`),
        { type: 'separator' },
        ...switched('help.checkUpdates', `${TEXT.actions['help.checkUpdates']}…`),
        item('help.diagnostics', `${TEXT.actions['help.diagnostics']}…`),
        item('help.logFolder', TEXT.actions['help.logFolder']),
        { type: 'separator' },
        item('help.welcome', TEXT.actions['help.welcome']),
        item('help.about', TEXT.menu.about),
      ],
    },
  ];
}

/**
 * The actions whose keys main takes before the page sees them: it does them itself, and they open, close or switch tabs
 * and windows (Ctrl+Tab would otherwise go to whichever page has the focus, the strip's included).
 */
export const MAIN_KEYS = Object.freeze(['file.close', 'file.new', 'tab.next', 'tab.previous', 'help.claudePane'] as const satisfies readonly ActionId[]);

/** The keys main takes while the Claude pane has them. All others are the terminal's: Ctrl+W deletes a word there. */
export const PANE_KEYS = Object.freeze(['tab.next', 'tab.previous', 'help.claudePane'] as const satisfies readonly ActionId[]);

/**
 * The keys main takes before the page sees them: `actions`' (MAIN_KEYS unless given), by their chords in `keymap`, the
 * user's effective keymap. A window with no tab passes its own list (empty-window.ts emptyWindowKey). Main sees a key before the page knows whether a text field has it, so it takes
 * only presses that type and edit no text: those with Ctrl, Alt or Cmd held, and the function keys. A rebinding to a
 * plain key (a letter, Delete, Enter) goes to the page, which types it in a field and elsewhere asks main for the
 * action (MAIN_ACTIONS). `input` is Electron's before-input-event input; Cmd stands for Ctrl on a Mac.
 */
export function keyForMain(
  input: { type: string; code: string; control: boolean; meta: boolean; shift: boolean; alt: boolean; isAutoRepeat: boolean },
  platform: NodeJS.Platform,
  keymap: readonly Binding[],
  actions: readonly ActionId[] = MAIN_KEYS,
): ActionId | null {
  if (input.type !== 'keyDown' || input.isAutoRepeat) return null;
  if (!input.control && !input.alt && !input.meta && !/^F(?:[1-9]|1[0-9]|2[0-4])$/.test(input.code)) return null;
  const ctrl = platform === 'darwin' ? input.meta : input.control;
  const a = actionFor({ code: input.code, ctrl, shift: input.shift, alt: input.alt }, ['window'], keymap);
  return a !== null && actions.includes(a) ? a : null;
}
