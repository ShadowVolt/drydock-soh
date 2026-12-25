// SPDX-License-Identifier: MIT
// The page's one action registry (renderer/actions/registry.ts): runs by id with a mode's handler first, says why a
// refused run can't go, lets a workspace shadow an action while it is mounted, and holds every keyed action of the
// keymap; the right-click menu's graying is held to the app menu's (menuEntries) for the same state.
import { readFileSync } from 'node:fs';
import { JOB_ACTIONS } from '../src/renderer/frame/job-switch';
import { registerPaintActions } from '../src/renderer/surface/paint/paint-screen';
import { registerSeamMenu } from '../src/renderer/surface/seam-menu';
import { registerUvActions } from '../src/renderer/surface/uv-actions';
import { describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { ActionRegistry, keyContexts, runsFromField } from '../src/renderer/actions/registry';
import { registerInteriorActions } from '../src/renderer/interior/actions';
import { registerPreviewAction } from '../src/renderer/preview/preview-action';
import { registerGameParts } from '../src/renderer/view/game-parts';
import { registerAppActions } from '../src/renderer/actions/app-actions';
import { registerViewActions } from '../src/renderer/actions/view-actions';
import { registerTransformChoiceActions } from '../src/renderer/actions/transform-choice-actions';
import { registerClipActions } from '../src/renderer/actions/clip-actions';
import { registerRepeatActions } from '../src/renderer/actions/repeat';
import { registerImageActions } from '../src/renderer/actions/image-actions';
import { registerEffectActions } from '../src/renderer/view/effect-clock';
import { registerHistoryList } from '../src/renderer/view/history-list';
import { TransformChoices } from '../src/renderer/view/transform-choices';
import { registerEditActions } from '../src/renderer/model/edit-actions';
import { registerCursorActions } from '../src/renderer/actions/cursor-actions';
import { registerViewPie } from '../src/renderer/actions/view-pie';
import { registerAddActions, registerAddMenu, registerToolCancel } from '../src/renderer/model/model-workspace';
import { installFakeDom } from './helpers/fake-dom';
import { ToolSlot } from '../src/renderer/frame/tool-slot';
import { registerDoorActions } from '../src/renderer/model/door-selection';
import { registerGroupActions } from '../src/renderer/actions/group-actions';
import { gearSelection, registerGearActions } from '../src/renderer/model/gear-selection';
import { registerSheetActions } from '../src/renderer/surface/sheets/sheets-panel';
import { registerTurretActions, turretSelection } from '../src/renderer/model/turret-selection';
import { registerShipState } from '../src/renderer/view/ship-state';
import { propDissolveAvailable, propMakeAvailable, propUpdateAvailable, registerLibraryActions, registerPropActions } from '../src/renderer/props/prop-actions';
import { ModelMenus } from '../src/renderer/view/context-menu';
import { joinPlan } from '../src/renderer/model/join-separate';
import { actionFor, KEYMAP, type ActionId } from '../src/shared/keys';
import { MAIN_ACTIONS } from '../src/shared/ipc';
import { menuEntries, type ModelMenuState } from '../src/shared/model-menus';
import { HULL_TOOL_LIST } from '../src/shared/hull-tool-list';
import { NO_PROPS, propMenuState } from '../src/shared/prop-menu';
import { TEXT } from '../src/shared/text';
import { DEFAULT_DISPLAY, type DisplayState } from '../src/shared/display-state';
import { registryFor } from './helpers/registry-for';

/** A status bar that keeps what it was told. */
function spy(): { (text: string): void; last: string | undefined; all: string[] } {
  const f = ((text: string) => {
    f.all.push(text);
    f.last = text;
  }) as { (text: string): void; last: string | undefined; all: string[] };
  f.all = [];
  f.last = undefined;
  return f;
}

/** Two Hull parts, 1 and 2, for Join's graying (joinPlan reads the parts). */
const TWO_HULLS = api.applyEdits(api.newDesign('spacecraft', 'R'), [
  api.addPartOfType('Hull', { faces: api.box([0, 0, 0], [2, 2, 2]) }),
  api.addPartOfType('Hull', { faces: api.box([5, 0, 0], [7, 2, 2]) }),
]).design;

/** A prop library with no props yet: the companion of a state whose props say library, else the empty one. */
const LIBRARY = { ...api.EMPTY_COMPANION, library: { id: 'lib-test', next: 1, props: {} } } as api.Companion;
const companionOf = (s: ModelMenuState): api.Companion => (s.props?.library ? LIBRARY : api.EMPTY_COMPANION);

/** ModelMenus over a state the test sets: mode, parts selected, points picked, whether one is linked, and whether the design is a library. */
function menusFor(s: () => ModelMenuState, opened: string[] = []): ModelMenus {
  return new ModelMenus({
    element: {} as HTMLElement,
    edit: {
      get on() {
        return s().mode === 'edit';
      },
      get selection() {
        return { picked: Array.from({ length: s().picked }, (_, i) => i) };
      },
    } as never,
    host: () => ({ design: TWO_HULLS, companion: { ...companionOf(s()), links: s().linked ? { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 9, matrix: api.identity() }] } } : {} } }) as never,
    selection: {
      get ids() {
        return Array.from({ length: s().parts }, (_, i) => i + 1);
      },
      get active() {
        return s().parts || null;
      },
    } as never,
    status: () => undefined,
    menuPx: () => [0, 0],
    send: () => undefined,
    keymap: () => KEYMAP,
    hull: (op) => void opened.push(op),
  });
}

describe('the action registry', () => {
  it("runs by id, a mode's handler first, and a refused run says why", () => {
    const statusSpy = spy();
    const r = new ActionRegistry({ status: statusSpy, busy: () => false });
    const ran: string[] = [];
    r.register('select.all', { run: () => void ran.push('object') });
    r.register('select.all', { run: () => void ran.push('edit') }, 'edit');
    r.run('select.all', 'edit');
    r.run('select.all', 'object');
    expect(ran).toEqual(['edit', 'object']);
    r.register('object.delete', { available: () => TEXT.menu.needsParts, run: () => void ran.push('x') });
    expect(r.run('object.delete', 'object')).toBe(false);
    expect(statusSpy.last).toBe(TEXT.menu.needsParts);
    expect(ran).toEqual(['edit', 'object']);
    // Nothing registered: nothing runs and nothing is said.
    expect(r.run('view.flip', 'object')).toBe(false);
    expect(r.available('view.flip', 'object')).toBeNull();
    expect(statusSpy.all).toEqual([TEXT.menu.needsParts]);
  });

  it('a later registration shadows until disposed', async () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const ran: string[] = [];
    const changes: number[] = [];
    r.onChange(() => void changes.push(r.registered().length));
    const first = r.register('add.menu', { run: () => void ran.push('first') }, 'object');
    const second = r.register('add.menu', { run: () => void ran.push('second'), available: () => 'not now' }, 'object');
    // Listeners hear once per batch of registrations, after it.
    expect(changes).toEqual([]);
    await Promise.resolve();
    expect(changes).toEqual([1]);
    expect(r.available('add.menu', 'object')).toBe('not now');
    r.run('add.menu', 'object');
    second();
    expect(r.available('add.menu', 'object')).toBe(true);
    r.run('add.menu', 'object');
    second(); // a second dispose changes nothing
    expect(ran).toEqual(['first']);
    expect(r.registered()).toEqual(['add.menu']);
    await Promise.resolve();
    first();
    expect(r.available('add.menu', 'object')).toBeNull();
    expect(r.registered()).toEqual([]);
    await Promise.resolve();
    expect(changes).toEqual([1, 1, 0]);
  });

  it('nothing runs while a move, turn or resize runs, unless the handler says whileBusy; a failed run says why', async () => {
    const said = spy();
    let busy = true;
    const r = new ActionRegistry({ status: said, busy: () => busy });
    const ran: string[] = [];
    r.register('view.flip', { run: () => void ran.push('flip') });
    r.register('view.ortho', { run: () => void ran.push('ortho'), whileBusy: true });
    expect(r.run('view.flip', 'object')).toBe(false);
    expect(r.run('view.ortho', 'object')).toBe(true);
    busy = false;
    r.register('file.save', { run: () => Promise.reject(new Error('the disk is full')) });
    expect(r.run('file.save', 'object')).toBe(true);
    await new Promise((res) => setTimeout(res, 0));
    expect(ran).toEqual(['ortho']);
    expect(said.all).toEqual(['the disk is full']);
  });

  it('keyContexts puts the modal layer alone, and the loft above the mode', () => {
    expect(keyContexts({ transforming: true, toolMenu: false, loft: false, mode: 'object' })).toEqual(['transform']);
    expect(keyContexts({ transforming: false, toolMenu: false, loft: true, mode: 'object' })).toEqual(['loft', 'object', 'window']);
    expect(keyContexts({ transforming: false, toolMenu: true, loft: true, mode: 'edit' })).toEqual(['toolMenu']);
    // A walk has every key: its layer alone.
    expect(keyContexts({ walking: true, transforming: false, toolMenu: false, loft: true, mode: 'edit', field: true })).toEqual(['walk']);
    expect(keyContexts({ transforming: false, toolMenu: false, loft: false, mode: 'edit' })).toEqual(['edit', 'window']);
    // A key typed into a text field asks the window's rows only.
    expect(keyContexts({ transforming: false, toolMenu: false, loft: true, mode: 'edit', field: true })).toEqual(['window']);
  });

  it('a key typed into a text field is the field\'s: Ctrl+I, Ctrl+R and Ctrl+B in edit mode do nothing; File and Help chords still run', () => {
    const inField = (code: string, mods: { shift?: boolean } = {}) => {
      const a = actionFor({ code, ctrl: true, shift: mods.shift ?? false, alt: false }, keyContexts({ transforming: false, toolMenu: false, loft: false, mode: 'edit', field: true }), KEYMAP);
      return a !== null && runsFromField(a) ? a : null;
    };
    expect(inField('KeyI')).toBeNull();
    expect(inField('KeyR')).toBeNull();
    expect(inField('KeyB')).toBeNull();
    expect(inField('KeyS')).toBe('file.save');
    expect(inField('KeyS', { shift: true })).toBe('file.saveAs');
    expect(inField('KeyO')).toBe('file.open');
    // Outside a field the same chords are edit mode's.
    expect(actionFor({ code: 'KeyI', ctrl: true, shift: false, alt: false }, keyContexts({ transforming: false, toolMenu: false, loft: false, mode: 'edit' }), KEYMAP)).toBe('select.invert');
    expect(actionFor({ code: 'KeyR', ctrl: true, shift: false, alt: false }, keyContexts({ transforming: false, toolMenu: false, loft: false, mode: 'edit' }), KEYMAP)).toBe('tool.loopCut');
  });

  it("main's own actions (New, Open in New Window, Close Tab, the tab switches, Connect Claude Code) are asked of main, so a key, F3 or a rebinding runs them", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const asked: string[] = [];
    registerAppActions(r, { mainAction: (a: string) => void asked.push(a) } as never);
    expect([...MAIN_ACTIONS].sort()).toEqual(['file.close', 'file.new', 'file.openInNewWindow', 'help.about', 'help.checkUpdates', 'help.claudePane', 'help.connectClaude', 'help.diagnostics', 'help.guide', 'help.logFolder', 'help.welcome', 'help.wiki', 'tab.next', 'tab.previous']);
    for (const a of MAIN_ACTIONS) expect(r.run(a, 'object')).toBe(true);
    expect(asked).toEqual([...MAIN_ACTIONS]);
  });

  it('Settings › Preferences… asks main for the Preferences window, from a key, F3 or the menu', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    let opened = 0;
    registerAppActions(r, { openPreferences: () => void opened++ } as never);
    expect(r.run('app.preferences', 'edit')).toBe(true);
    expect(opened).toBe(1);
  });

  it('File › Import… and Export… open their panels on every tab', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const opened: string[] = [];
    registerAppActions(r, { importModel: () => void opened.push('import'), exportModel: () => void opened.push('export') } as never);
    for (const a of ['file.import', 'file.export'] as const) {
      expect(r.available(a, 'edit'), a).toBe(true);
      expect(r.run(a, 'object'), a).toBe(true);
    }
    expect(opened).toEqual(['import', 'export']);
  });

  it('F3 and Edit › Search… open the search box in either mode (plan E1 Task 7)', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    let opened = 0;
    registerAppActions(r, { openSearch: () => void opened++ } as never);
    expect(r.run('search.menu', 'object')).toBe(true);
    expect(r.run('search.menu', 'edit')).toBe(true);
    expect(opened).toBe(2);
  });

  it("every action with a key in window, object or edit has a handler once the app's modules register", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const state: ModelMenuState = { mode: 'object', parts: 0, picked: 0, linked: false };
    registerAppActions(r, { canImport: () => true, canExport: () => true } as never);
    registerViewActions(r, { selection: { ids: [] }, shown: { localIds: null } } as never);
    registerToolCancel(r, {} as never, () => false, () => false);
    registerEditActions(r, {} as never);
    registerGameParts(r, { shown: () => false, set: () => undefined, onChange: () => () => undefined }, { followGame: () => () => undefined });
    registerInteriorActions(r);
    registerPreviewAction(r, { busy: () => false, enter: () => undefined });
    menusFor(() => state).register(r);
    // add.menu registers when the Model workspace mounts; its registration is mounted here with a stub menu (pre-flight F4).
    registerAddMenu(r, () => undefined);
    // Add's entries register once the shared view frame is made (model-workspace.ts viewFrame).
    registerAddActions(r, () => undefined);
    // The Door menu's actions register there too (door builder plan, Task 11).
    registerDoorActions(r, { selection: () => ({ kind: 'none', why: 'none' }), make: () => undefined, editMotion: () => undefined, play: () => undefined });
    // Object › Prop's actions register there too, and File › Prop Library's with the page (prop library plan, Task 9).
    registerPropActions(r, { design: () => TWO_HULLS, companion: () => api.EMPTY_COMPANION, ids: () => [], make: () => undefined, update: () => undefined, dissolve: () => undefined, makeLocal: () => undefined, revert: () => undefined });
    registerLibraryActions(r, { project: () => false, open: () => undefined, anyPlaced: () => false, relocatable: () => false, reload: () => undefined, relocate: () => undefined });
    registerCursorActions(r, { selected: () => 0 } as never);
    registerViewPie(r, { ortho: () => false, open: () => undefined });
    registerTransformChoiceActions(r, new TransformChoices());
    registerClipActions(r, { selected: () => [], hasClip: () => false, modelTab: () => true } as never);
    registerRepeatActions(r, {} as never);
    registerImageActions(r, { viewport: { webgl: true, cssSize: [1, 1] } } as never);
    registerEffectActions(r, { playing: () => false, setPlaying: () => undefined });
    registerHistoryList(r, { show: async () => undefined }, () => ({ undoLabel: null, redoLabel: null }));
    // The UV editor's actions, and those below, register with the page (surface-tools.ts).
    registerUvActions(r, { toggle: () => undefined, open: () => null, unwrapMenu: () => undefined, pack: () => undefined });
    // Ctrl+E's Seams menu (Surface B Task 5).
    registerSeamMenu(r, { editing: () => true, open: () => undefined });
    // The layered textures' actions: the header's buttons, the Layers panel's, and Save UV Layout as Image (Surface C Task 18B).
    // Landing gear's, the groups' and panel lines', and the ship's state.
    registerGearActions(r, { selection: () => gearSelection(TWO_HULLS, api.EMPTY_COMPANION, []) } as never);
    registerGroupActions(r, { host: () => ({ design: TWO_HULLS, companion: api.EMPTY_COMPANION }) as never, selection: { ids: [] } as never, things: { hullsUnder: () => [], linesTouching: () => [], off: () => new Set<number>() } as never, element: {} as HTMLElement, place: () => [0, 0], status: () => undefined, acted: () => undefined });
    registerShipState(r, {} as never);
    registerTurretActions(r, { selection: () => turretSelection(TWO_HULLS, api.EMPTY_COMPANION, []) } as never);
    registerSheetActions(r, { forms: () => ({}) as never, pane: () => null, use: () => null, deps: { host: () => ({ design: TWO_HULLS, companion: api.EMPTY_COMPANION }), chosen: () => null, faces: () => [] } as never });
    // Marks, panel lines, lenses and the Select menu register with Surface's working half: surface-workspace.test.ts holds them.
    const onSurface = ['surface.mark', 'surface.lines', 'surface.linesFromEdges', 'surface.makeLens', 'surface.selectBy'];
    registerPaintActions(r, { companion: () => api.EMPTY_COMPANION, chosen: () => null, committing: () => false, due: () => 0, checking: () => false, setMode: () => undefined, commit: () => undefined, startLayers: () => undefined, whyNoStart: () => null, usedByFaces: () => true, available: () => true, run: () => undefined, layout: () => undefined });
    // Rows a key can be bound to: key rows and the zoom rows (keys or a wheel), in the window, a mode or over the loft.
    const rows = KEYMAP.filter((b) => b.input !== 'button' && (b.context === 'window' || b.context === 'object' || b.context === 'edit' || b.context === 'loft'));
    expect(rows.length).toBeGreaterThan(40);
    expect(rows.map((b) => b.action)).toEqual(expect.arrayContaining(['nav.zoomIn', 'nav.zoomOut', 'loft.remove']));
    const missing: string[] = [];
    for (const b of rows) {
      const modes: readonly ('object' | 'edit')[] = b.context === 'window' || b.context === 'loft' ? ['object', 'edit'] : [b.context as 'object' | 'edit'];
      if (onSurface.includes(b.action)) continue;
      for (const m of modes) if (r.available(b.action, m) === null) missing.push(`${b.action} (${m})`);
    }
    // These register with the page itself or with a panel of it, which this test doesn't make: that they do is read from the source.
    const byThePage = { 'src/renderer/checks/problems.ts': ['problem.next', 'problem.previous'], 'src/renderer/app.ts': ['help.buildGuide'], 'src/renderer/model/transform-header.ts': ['proportional.menu'], 'src/renderer/model/tool-panel.ts': ['tool.apply'] };
    for (const [file, ids] of Object.entries(byThePage)) for (const id of ids) expect(readFileSync(new URL(`../${file}`, import.meta.url), 'utf8'), id).toContain(`actions.register('${id}'`);
    expect(readFileSync(new URL('../src/renderer/app.ts', import.meta.url), 'utf8')).toMatch(/JOB_ACTIONS\.forEach\(\(id, i\) => \{[^}]*?actions\.register\(id,/);
    const there: string[] = [...Object.values(byThePage).flat(), ...JOB_ACTIONS];
    expect(missing.filter((m) => !there.includes(m.split(' ')[0]!))).toEqual([]);
    // The hull tools run by id too (hull.<op>), from every menu.
    for (const t of HULL_TOOL_LIST) expect(r.available(`hull.${t.op}` as ActionId, 'object')).not.toBeNull();
  });

  it('H during a move does nothing', () => {
    let busy = false;
    const r = new ActionRegistry({ status: () => undefined, busy: () => busy });
    const hid: string[] = [];
    const shown = { hide: (how: string) => void hid.push(how), showHidden: async () => void hid.push('show'), lock: () => void hid.push('lock'), unlockAll: () => undefined, toggleLocal: () => undefined, localIds: null, unpickable: () => new Set() };
    registerViewActions(r, { selection: { ids: [1] }, shown, userActed: () => undefined } as never);
    // A Shift+D copy following the pointer is a move running: H, Shift+H, Alt+H and Lock wait for it to end.
    busy = true;
    for (const a of ['object.hide', 'object.hideUnselected', 'object.showHidden', 'object.lock'] as const) expect(r.run(a, 'object'), a).toBe(false);
    expect(hid).toEqual([]);
    busy = false;
    expect(r.run('object.hide', 'object')).toBe(true);
    expect(r.run('object.hideUnselected', 'object')).toBe(true);
    expect(r.run('object.showHidden', 'object')).toBe(true);
    expect(hid).toEqual(['selected', 'unselected', 'show']);
    // Only in object mode: edit mode's H is its own (plan E1 Task 11).
    expect(r.available('object.hide', 'edit')).toBeNull();
  });

  it('a display toggle runs mid-drag and leaves the drag running', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => true });
    let display: DisplayState = DEFAULT_DISPLAY;
    let drawn = 0;
    let told = 0;
    // The move under way: nothing the toggles call may end or start one.
    const drag = { active: true };
    const view = {
      scene: { ids: () => [], get display() { return display; }, setDisplay: (s: DisplayState) => void (display = s) },
      viewport: { invalidate: () => void drawn++ },
      tellView: () => void told++,
      start: () => void (drag.active = false),
      cancelTool: () => ((drag.active = false), true),
      toggleMode: () => void (drag.active = false),
      userActed: () => undefined,
    };
    registerViewActions(r, view as never);
    expect(r.run('view.xray', 'object')).toBe(true);
    expect(display).toEqual({ ...DEFAULT_DISPLAY, xray: true });
    expect(r.run('view.wireframe', 'edit')).toBe(true);
    expect(r.run('view.faceOrientation', 'object')).toBe(true);
    expect(display).toEqual({ shading: 'wireframe', xray: true, faceOrientation: true });
    expect(drag.active).toBe(true);
    // Each redraws the view and tells the worker, for render_view's as_user.
    expect([drawn, told]).toEqual([3, 3]);
    // Other view actions still wait for the drag.
    expect(r.run('view.ortho', 'object')).toBe(false);
  });

  it('local view needs a selection to turn on, and none to turn off', () => {
    const said: string[] = [];
    const r = new ActionRegistry({ status: (t) => void said.push(t), busy: () => false });
    let ids: number[] = [];
    let local: number[] | null = null;
    let toggled = 0;
    registerViewActions(r, { selection: { get ids() { return ids; } }, shown: { get localIds() { return local; }, toggleLocal: () => void toggled++ }, userActed: () => undefined } as never);
    expect(r.run('view.localView', 'object')).toBe(false);
    expect(said).toEqual([TEXT.flags.localNeedsParts]);
    ids = [2];
    expect(r.run('view.localView', 'edit')).toBe(true);
    ids = [];
    local = [2];
    expect(r.run('view.localView', 'object')).toBe(true);
    expect(toggled).toBe(2);
  });

  it('tool.cancel has one handler: Stand Here, then the view, then the open tool, and nothing registered after it hides that', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const said: string[] = [];
    let armed = true;
    let viewHas = true;
    const view = { cancelTool: () => (said.push('view'), viewHas), userActed: () => void said.push('acted') };
    const dom = installFakeDom();
    const slot = new ToolSlot();
    slot.open('interior.door', { element: null, dispose: () => void said.push('closed') });
    registerToolCancel(r, view, () => slot.back(), () => armed);
    // The page registers the view's actions beside it: they have no Esc of their own, whichever comes last.
    registerViewActions(r, view as never);
    expect(r.run('tool.cancel', 'object')).toBe(true);
    expect(said).toEqual(['acted']);
    armed = false;
    said.length = 0;
    r.run('tool.cancel', 'edit');
    expect(said).toEqual(['view', 'acted']);
    expect(slot.now?.id).toBe('interior.door');
    viewHas = false;
    said.length = 0;
    r.run('tool.cancel', 'object');
    expect(said).toEqual(['view', 'closed', 'acted']);
    expect(slot.now).toBeNull();
    said.length = 0;
    r.run('tool.cancel', 'object');
    expect(said).toEqual(['view']);
    dom.restore();
  });

  it("a key bound to a zoom row steps the zoom once a press, about the view's center", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const viewport = { orbit: { target: [1, 2, 3] as [number, number, number], distance: 100, yaw: 0.4, pitch: 0.3, ortho: false }, cssSize: [800, 600] as [number, number], frameSelected: () => undefined };
    let moved = 0;
    registerViewActions(r, { viewport, onNamedView: true, cameraMoved: (named?: boolean) => { moved++; expect(named).toBe(true); }, userActed: () => undefined } as never);
    r.run('nav.zoomIn', 'object');
    expect(viewport.orbit.distance).toBeLessThan(100);
    expect(viewport.orbit.target).toEqual([1, 2, 3]);
    const closer = viewport.orbit.distance;
    r.run('nav.zoomOut', 'edit');
    r.run('nav.zoomOut', 'edit');
    expect(viewport.orbit.distance).toBeGreaterThan(closer);
    expect(viewport.orbit.distance).toBeGreaterThan(100);
    expect(moved).toBe(3);
  });

  // ModelMenus works out its availability from its own table of what each action needs (context-menu.ts), not from
  // menuEntries: this case holds the two rules to one answer for every state (pre-flight F23).
  it("the page's graying matches main's menuEntries for the same state", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    let state: ModelMenuState = { mode: 'object', parts: 0, picked: 0, linked: false };
    menusFor(() => state).register(r);
    // Object › Show/Hide's actions are the view's (view-actions.ts): they need a selection as the menu's entries do.
    registerViewActions(r, { selection: { get ids() { return Array.from({ length: state.parts }, (_, i) => i + 1); } }, shown: { localIds: null } } as never);
    // Mesh › Show/Hide's actions are edit mode's (edit-actions.ts): Hide Selected needs a pick, as its entry does.
    registerEditActions(r, { selection: { get picked() { return Array.from({ length: state.picked }); } } } as never);
    // Object › Snap and Mesh › Snap are the cursor's (cursor-actions.ts): Cursor to Selected and Selection to Cursor need
    // a part selected (object) or a pick (edit), the menus' own rule.
    registerCursorActions(r, { selected: (mode: 'object' | 'edit') => (mode === 'object' ? state.parts : state.picked) } as never);
    // Object › Prop's actions (props/prop-actions.ts): the selection in the state's design, a library or not.
    const ids = (): number[] => Array.from({ length: state.parts }, (_, i) => i + 1);
    registerPropActions(r, { design: () => TWO_HULLS, companion: () => companionOf(state), ids, make: () => undefined, update: () => undefined, dissolve: () => undefined, makeLocal: () => undefined, revert: () => undefined });
    // Object › Group, Ungroup and Panel Lines (actions/group-actions.ts): hulls in no group, with no panel lines.
    registerGroupActions(r, { host: () => ({ design: TWO_HULLS, companion: api.EMPTY_COMPANION }) as never, selection: { get ids() { return ids(); } } as never, things: { hullsUnder: () => [], linesTouching: () => [], off: () => new Set<number>() } as never, element: {} as HTMLElement, place: () => [0, 0], status: () => undefined, acted: () => undefined });
    // What main enables for any part picked and the page grays with the reason: there is nothing of the kind here.
    const GROUP_PAGE: Partial<Record<ActionId, string>> = { 'object.ungroup': TEXT.things.notGroup, 'select.panelLines': TEXT.things.noLines, 'object.detachLines': TEXT.things.noLines, 'object.attachLines': TEXT.things.noneToAttach };
    const PROP_PAGE = { 'prop.make': propMakeAvailable, 'prop.update': propUpdateAvailable, 'prop.dissolve': propDissolveAvailable } as const;
    let compared = 0;
    for (const mode of ['object', 'edit'] as const) {
      for (const parts of [0, 2]) {
        for (const picked of [0, 3]) {
          for (const linked of [false, true]) {
            for (const library of [false, true]) {
            const selected = Array.from({ length: parts }, (_, i) => i + 1);
            state = { mode, parts, picked, linked: linked && parts > 0, props: library ? propMenuState(TWO_HULLS, LIBRARY, selected, { project: false, relocatable: false }) : NO_PROPS };
            for (const e of menuEntries(state, KEYMAP)!.entries) {
              if (e.kind === 'action') {
                // Join: main sees two parts; the page grays further by joinPlan, with the reason (a linked copy here).
                const page = e.action === 'object.join' && e.enabled ? joinPlan(TWO_HULLS, { ...api.EMPTY_COMPANION, links: state.linked ? { 'link-1': { parts: [{ id: 1, matrix: api.identity() }, { id: 9, matrix: api.identity() }] } } : {} }, { ids: [1, 2], active: 2 }) : null;
                // Object › Prop: main grays each entry exactly as its action answers (the prop menu state asks the same
                // function); the reason, where it names parts, only the page gives.
                const prop = Object.hasOwn(PROP_PAGE, e.action) ? PROP_PAGE[e.action as keyof typeof PROP_PAGE](TWO_HULLS, companionOf(state), ids()) : null;
                if (prop !== null) expect(e.enabled, `${e.action} ${JSON.stringify(state)}`).toBe(prop === true);
                if (prop !== null && e.why !== undefined) expect(e.why).toBe(prop);
                const none = e.enabled ? GROUP_PAGE[e.action as ActionId] : undefined;
                const want = prop ?? none ?? (page ? ('refused' in page ? page.refused : true) : e.enabled ? true : e.why);
                expect(r.available(e.action, mode), `${e.action} ${JSON.stringify(state)}`).toEqual(want);
                compared++;
              } else if (e.kind === 'hullTools') {
                for (const t of e.tools) expect(r.available(t.action, mode)).toBe(true);
              }
            }
            }
          }
        }
      }
    }
    // 63 entries of the two menus together, ten of them of Lines and Areas, in 16 states.
    expect(compared).toBe(16 * 63);
  });

  it("edit mode's hull tool keys open their tool through hull.<op>, on any tab", () => {
    const opened: string[] = [];
    let state: ModelMenuState = { mode: 'edit', parts: 1, picked: 1, linked: false };
    const said = spy();
    const r = new ActionRegistry({ status: said, busy: () => false });
    menusFor(() => state, opened).register(r);
    registerEditActions(r, {} as never);
    expect(r.run('tool.loopCut', 'edit')).toBe(true);
    expect(opened).toEqual(['loopCut']);
    expect(r.run('tool.bevel', 'edit')).toBe(true);
    expect(opened).toEqual(['loopCut', 'bevelEdges']);
  });

  it("Add's entries run their kind in object mode", () => {
    const opened: string[] = [];
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    registerAddActions(r, (k) => void opened.push(k));
    expect(r.run('add.cylinder', 'object')).toBe(true);
    expect(r.run('add.kitPiece', 'object')).toBe(true);
    expect(r.available('add.box', 'edit')).toBeNull(); // object mode only, as Blender's Add makes objects
    expect(opened).toEqual(['cylinder', 'kitPiece']);
  });
});

describe('Repeat Last: the registry remembers the repeatable action that ran last (plan E2 Task 15)', () => {
  it('the registry remembers the last repeatable action that ran', () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    r.register('object.duplicate', { repeatable: true, run: () => undefined }, 'object');
    r.register('view.frameAll', { run: () => undefined });
    r.register('object.hide', { repeatable: true, available: () => TEXT.menu.needsParts, run: () => undefined }, 'object');
    expect(r.lastRepeatable).toBeNull();
    expect(r.run('object.duplicate', 'object')).toBe(true);
    expect(r.run('view.frameAll', 'object')).toBe(true);
    expect(r.lastRepeatable).toBe('object.duplicate');
    // A refused run is not remembered.
    expect(r.run('object.hide', 'object')).toBe(false);
    expect(r.lastRepeatable).toBe('object.duplicate');
  });

  it("the actions the plan names are repeatable in the page's registry, and the rest are not", () => {
    const r = registryFor({ mode: 'object', parts: 2, picked: 2, linked: false });
    const adds = ['add.box', 'add.wedge', 'add.cylinder', 'add.cone', 'add.sphere', 'add.capsule', 'add.torus', 'add.kitPiece', 'add.prop', 'add.furniture'] as const;
    for (const a of ['object.duplicate', 'object.duplicateLinked', 'object.hide', 'object.join', 'object.separateLoose', 'object.paste', 'selection.toCursor', ...adds] as const) {
      expect(r.repeatable(a, 'object'), a).toBe(true);
    }
    for (const a of ['mesh.hide', 'mesh.separate', 'selection.toCursor'] as const) expect(r.repeatable(a, 'edit'), a).toBe(true);
    for (const a of ['add.menu', 'add.asMesh', 'object.copy', 'object.delete', 'view.frameAll', 'edit.undo', 'repeat.last', 'transform.move', 'cursor.toOrigin'] as const) {
      expect(r.repeatable(a, 'object'), a).toBe(false);
    }
  });

  it("Repeat Last runs an Add again as an Add that remembers: open is told it is a repeat", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const opened: [string, boolean][] = [];
    registerAddActions(r, (kind, again) => void opened.push([kind, again]));
    r.run('add.cylinder', 'object');
    r.run('add.cylinder', 'object', undefined, true);
    r.run('add.kitPiece', 'object', undefined, true);
    expect(opened).toEqual([['cylinder', false], ['cylinder', true], ['kitPiece', true]]);
  });

  it("Add › As Mesh (detail) runs through open as the tick, never as a repeat", () => {
    const r = new ActionRegistry({ status: () => undefined, busy: () => false });
    const opened: [string, boolean][] = [];
    registerAddActions(r, (kind, again) => void opened.push([kind, again]));
    expect(r.run('add.asMesh', 'object')).toBe(true);
    expect(opened).toEqual([['asMesh', false]]);
    expect(r.lastRepeatable).toBeNull();
    // Edit mode has no Add menu.
    expect(r.run('add.asMesh', 'edit')).toBe(false);
  });
});
