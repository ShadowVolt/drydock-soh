// SPDX-License-Identifier: MIT
// The page: opens the window's design, mounts the workspace, and wires the keys, the menu's commands, the status bar,
// the disk banner, the project list and the F1 list. `document.body.dataset.state` says where the page is ('empty'
// while it starts, 'ready', 'transforming' during G/R/S), for tests and people alike.
import '../shared/composing';
import * as api from '@drydock-soh/core/api';
import { CoreLost, ready } from '@drydock-soh/core-rs';
import { DEFAULT_SETTINGS, type ClaudeFileCommand, type DrydockBridge, type ProjectInfo, type RecoveredPlace, type Settings, type Units } from '../shared/ipc';
import { actionFor, chordKind, ctrlHeld, withKeys, type Binding } from '../shared/keys';
import { SWITCHES } from '../shared/switches';
import { TEXT } from '../shared/text';
import { GuidePanel } from './guide/panel';
import { ModsManagerDialog } from './mods/mods-manager-dialog';
import { ModFeatureRegistry } from './mods/feature-registry';
import { ModOverlays } from './view/mod-overlays';
import { keepsSelectionOut } from './press-selection';
import { followsPresses } from './pressed-control';
import { givePageFonts } from './page-fonts';
import { ClaudeSaves } from './claude-save';
import { DocumentSession } from './document';
import { facesBanner } from './faces-banner';
import { outsideBanner } from './outside-banner';
import { changedFields, keyTips, LiveSettings } from './settings-live';
import { bridgePort, WindowDoc } from './worker-host';
import { partsInWords } from './view/part-names';
import { labelWithProp, rowLabel, Selection } from './view/picking';
import { rowOf } from './view/part-rows';
import { placeOverFeet } from './view/room-down';
import { ViewPane } from './view/view-pane';
import { registerEffectActions, viewEffects } from './view/effect-clock';
import { GameLook } from './view/game-look';
import { registerShipState } from './view/ship-state';
import { installTestHooks } from './test-hooks';
import { CameraMoves } from './view/camera-moves';
import { partHit } from './view/landing';
import { ToolSlot } from './frame/tool-slot';
import { JOB_ACTIONS, jobSwitches, turnTo } from './frame/job-switch';
import { ToolShelf } from './frame/tool-shelf';
import { LayoutStore } from './frame/layout-store';
import { LeftColumn } from './frame/left-column';
import { pageTakers, startPage } from './frame/page-parts';
import { TabRow } from './frame/tab-row';
import { ViewRow } from './frame/view-row';
import { launchWorkspace } from './launch/launch-workspace';
import { ActionRegistry, keyContexts, runsFromField } from './actions/registry';
import { registerAppActions, undoAndRedo } from './actions/app-actions';
import { searchEntries } from './actions/search';
import { SearchBox } from './view/search-box';
import { registerViewActions } from './actions/view-actions';
import { registerImageActions } from './actions/image-actions';
import { registerCursorActions, viewCursorDeps } from './actions/cursor-actions';
import { registerViewPie } from './actions/view-pie';
import { PieMenu } from './view/pie-menu';
import { registerTransformChoiceActions } from './actions/transform-choice-actions';
import { registerPreviewAction } from './preview/preview-action';
import type { PlanetsPatch } from './play/planet-rows';
import { ChoicesPanel } from './play/choices-panel';
import { StartChoices } from './play/start';
import { volumeSliders } from './systems/volume-sliders';
import { pickTarget, PreviewMode } from './preview/preview-mode';
import { shiftStays } from './preview/wishes';
import { registerClipActions } from './actions/clip-actions';
import { forgetRepeats, registerRepeatActions } from './actions/repeat';
import { HistoryList, registerHistoryList } from './view/history-list';
import { pivotKindFor } from './view/pivot';
import { TransformChoices } from './view/transform-choices';
import { CursorMark, followCursor } from './view/cursor-mark';
import { hostWires } from './view/display-modes';
import { registerEditActions } from './model/edit-actions';
import { gridSnapOf, type GridSnap } from '../shared/grid-snap';
import { keyList } from './key-list';
import { keyGroups, registerWorkspace, workspaces, type EffectsControl, type GamePartsControl, type TabId, type Workspace, type WorkspaceContext } from './workspaces';
import { interiorWorkspace } from './interior/interior-workspace';
import { onPickedRooms, pickedRoomsWords, registerInteriorActions } from './interior/actions';
import { registerGameParts } from './view/game-parts';
import { registerGroupActions } from './actions/group-actions';
import { showShipProperties, systemsWorkspace } from './systems/systems-workspace';
import { wireFinalize } from './library/finalize-wiring';
import { selectsNumbers } from './number-click';
import { takeTyped } from './typed-field';
import { onShownChecks, shownCauses } from './checks/interior-checks';
import { checksTabTitle } from './checks/problem-list';
import { receiveRooms } from './interior/saved-rooms';
import { applyStartRightWidth, doorTabShown, exportModel, importModel, modelViewBack, modelWorkspace, registerToolCancel, setModFeatureRegistry, setModMotionPlayback } from './model/model-workspace';
import { setFurnishModRegistry } from './interior/shelf-furnish';
import { bindExclusive, planeOf, ReferenceSelection } from './model/reference-selection';
import { addPictures } from './model/references-panel';
import { approveLinks } from './view/link-approval';
import { breakdownText, budgetOf, budgetText, hullVolumeOf, hullVolumeText, hullVolumeTip, paletteFromChecks, paletteText, paletteTip, statusBudgetLevel } from './status-budget';
import { lastPalette, onPalette, surfaceWorkspace } from './surface/surface-workspace';
import { OverlayNote } from './surface/overlay-note';
import { openRoomDialog } from './surface/room-dialog';
import { setRoomAsker } from './worker-host';
import { messageLook, withSwap, type MessageKind, type StatusFn } from './status-message';
import { placesIn } from './units';
import { inField, isFunctionKey, typingInField, onControl } from './typing';
import { openPropLibrary, registerLibraryActions } from './props/prop-actions';
import { PropLibraries } from './props/libraries';
import { noAnswer } from './core-log';
import { openNotesDialog } from './notes-dialog';

// The tabs, in the order a ship is built.
setRoomAsker(openRoomDialog);
registerWorkspace(modelWorkspace);
registerWorkspace(surfaceWorkspace);
registerWorkspace(interiorWorkspace);
registerWorkspace(systemsWorkspace);
registerWorkspace(launchWorkspace);

declare global {
  interface Window {
    drydock: DrydockBridge;
  }
}

const $ = (id: string): HTMLElement => {
  const el = document.getElementById(id);
  if (!el) throw new Error(`index.html has no #${id}`);
  return el;
};

/** So long without a key or the pointer, in ms, before work is done that nobody asked for. */
const QUIET_MS = 3_000;

async function start(): Promise<void> {
  document.body.dataset.state = 'empty';
  // The right panels' width starts from the window's (index.html's 280 px is the fallback); a drag sets it after.
  applyStartRightWidth(document.documentElement, window.innerWidth);
  window.addEventListener('resize', () => applyStartRightWidth(document.documentElement, window.innerWidth));
  const bridge = window.drydock;
  const modRegistry = new ModFeatureRegistry();
  let readSelectedParts = (): readonly unknown[] => [];
  let bundlePack = (_id: string): void => undefined;
  const modsDialog = new ModsManagerDialog(undefined, undefined, {
    getSelectedParts: () => readSelectedParts(),
    onReloaded: () => void modRegistry.refresh().catch(() => undefined),
    onBundled: (id) => bundlePack(id),
  });
  (window as { drydockMods?: { onOpen?(fn: () => void): () => void } }).drydockMods?.onOpen?.(() => modsDialog.open());
  // What main has to tell the user about this window (where a recovery copy is kept) stays in the notice bar until they
  // close it. Listened for before the first wait, so a notice sent as the page loads isn't missed.
  const early: string[] = [];
  let notice = (text: string): void => void early.push(text);
  bridge.onNotice((text) => notice(text));
  // Main's notes for the status bar (the memory note for many tabs), and whether this tab is shown: kept until the
  // status bar and the view are made.
  const earlyNotes: string[] = [];
  let note = (text: string): void => void earlyNotes.push(text);
  bridge.onStatus((text) => note(text));
  let shownNow = true;
  let shown = (on: boolean): void => void (shownNow = on);
  bridge.onShown((on) => shown(on));
  // Main's save requests before its tab closes: listened for from the start, so one sent while the page starts waits
  // for the design instead of being lost (and leaving the close waiting).
  const earlySaves: number[] = [];
  let saveRequest = (token: number): void => void earlySaves.push(token);
  bridge.onSaveRequest((token) => saveRequest(token));
  // The page's own core, before anything of the api is called. A file that isn't this build's is refused in words (below).
  await ready();
  await givePageFonts();
  // The design lives in the window's document worker; the page follows it through the bridge.
  const session = await DocumentSession.start(bridge, new WindowDoc(() => bridgePort(bridge)));
  const selection = new Selection();
  readSelectedParts = () => {
    const d = session.host.design;
    return selection.ids.map((id) => api.getPart(d, id)).filter((p): p is api.Part => p !== null);
  };
  // The selected reference picture: picking one clears the parts, picking a part clears it.
  const references = new ReferenceSelection();
  bindExclusive(selection, references);
  // The settings main sent last (the units, the user's keymap, Emulate 3 Button Mouse), read at each use: a change made
  // in any window applies here at once (onSettings below).
  let saved: Settings = DEFAULT_SETTINGS;
  try {
    saved = await bridge.settings();
  } catch (err) {
    console.error('settings could not be read', err);
  }
  const live = new LiveSettings(saved);
  const keymap = (): readonly Binding[] => live.keymap();
  const emulate = (): boolean => live.now.emulate3Button;
  const units = (): Units => live.now.units;
  const gridSnap = (): GridSnap => gridSnapOf(live.now);
  const keyTip = keyTips(live);
  let message = '';
  /** The message as it is shown: its parts called as the list calls them. `message` stays as it was given, as others compare it. */
  let shownMessage = '';
  let messageKind: MessageKind = 'plain';
  let gridChanged = (): void => undefined;
  let unitsChanged = (): void => undefined; // the view, once it is made, is told when the unit shown changes

  const statusSel = $('status-selection');
  const statusMsg = $('status-message');
  const statusBudget = $('status-budget');
  const banner = $('disk-banner');
  const keysPanel = $('keys');

  // ---------------------------------------------------------------- the status bar

  /** The page's prop libraries, once made below (the status bar draws before then); its standings show after a part's label. */
  let propLibraries: PropLibraries | null = null;
  /** How many picked parts are out of sight, once the view is made. */
  let unseenPicked = (): number => 0;
  /** The selection as one thing in words, once the view is made: a group by its name, a hull with its panel lines. */
  let thingPicked = (_label: string): string | null => null;
  const pickedWords = (label: string): string => {
    const thing = thingPicked(label);
    // Inside a group with several of its parts picked, where one is comes before how many they are.
    const all = TEXT.status.selected(selection.ids.length, label, unseenPicked());
    return thing === null ? all : thing.endsWith(':') ? `${thing} ${all}` : thing;
  };
  const renderSelection = (): void => {
    const d = session.host.design;
    const active = selection.active;
    const p = active === null ? null : rowOf(d, active);
    const plane = p ? null : planeOf(session.host.companion, references.id);
    statusSel.textContent = p ? pickedWords(labelWithProp(rowLabel(p, session.host.companion), session.host.companion, p.id, propLibraries?.status.bind(propLibraries))) : plane ? TEXT.reference.pickedPlane(plane.file) : (pickedRoomsWords() ?? TEXT.status.nothingSelected);
  };
  const renderStatus = (): void => {
    // A problem, a warning or a note comes after its glyph, never in colour alone (look brief §2.3, §9 item 6).
    const look = messageLook(message === '' ? 'plain' : messageKind);
    statusMsg.dataset.kind = look.kind;
    const words = document.createElement('span');
    words.textContent = shownMessage;
    if (look.glyph) {
      const glyph = document.createElement('span');
      glyph.className = `glyph ${look.glyph}`;
      statusMsg.replaceChildren(glyph, words);
    } else statusMsg.replaceChildren(words);
    try {
      renderSelection();
    } catch (e) {
      // While the page's core is stopped no part can be read. The label stays, and the message, which says so, is there.
      if (!(e instanceof CoreLost)) throw e;
    }
  };
  const status: StatusFn = withSwap((text, kind = 'plain', title = '') => {
    // Core gives places in feet. While the page's core is stopped no part has a name: the words stay as they came.
    const say = (words: string): string => {
      const said = placesIn(words, units());
      try {
        return partsInWords(session.host.design, session.host.companion, said);
      } catch {
        return said;
      }
    };
    message = text;
    shownMessage = say(text);
    messageKind = kind;
    // The tooltip: the whole text when the words are a short form (core's notes after a hand edit), else the words.
    statusMsg.title = say(title || text);
    renderStatus();
  }, () => message);
  // A new pick takes the message away. That the view was left stopped is said for as long as it is so.
  const picked = (): void => (session.viewStopped ? status(TEXT.document.viewKeepsStopping, 'problem') : status(''));
  selection.onChange(picked);
  references.onChange(picked);
  onPickedRooms(renderStatus);
  session.onMessage(status);
  note = (text: string): void => status(text, 'note');
  bundlePack = (id: string): void => status(`Bundled "${id}" into open ship.`, 'note');
  for (const text of earlyNotes.splice(0)) note(text);
  /** A failure of something the user started (a save, an open) is said in the status bar. */
  const report = (p: Promise<unknown>): void => {
    p.catch((err: unknown) => status(err instanceof Error ? err.message : String(err), 'problem'));
  };

  // ---------------------------------------------------------------- the disk banner

  const bannerText = $('disk-text');
  const bannerButtons = $('disk-buttons');
  $('disk-reload').textContent = TEXT.diskButtons.reload;
  $('disk-keep').textContent = TEXT.diskButtons.keepMine;
  $('disk-reload').addEventListener('click', () => report(session.reload()));
  $('disk-keep').addEventListener('click', () => report(session.keepMine()));
  const renderBanner = (): void => {
    const disk = session.disk;
    banner.hidden = disk === null;
    if (disk === 'changed') bannerText.textContent = TEXT.diskChanged(session.name);
    if (disk === 'deleted') bannerText.textContent = TEXT.diskDeleted(session.name);
    bannerButtons.hidden = disk !== 'changed';
  };
  session.onState(() => {
    renderBanner();
    renderStatus();
  });

  // A texture file another program changed, where the user has to choose: a bar that blocks nothing while it waits.
  outsideBanner({ bar: $('outside-banner'), text: $('outside-text'), buttons: $('outside-buttons') }, session, (text) => status(text, 'problem'));
  // Joined faces that came apart under another program's changes: one line with Join Flat Faces, which may be left alone.
  facesBanner({ bar: $('faces-banner'), text: $('faces-text'), join: $('faces-join'), close: $('faces-close') }, session, status);

  // ---------------------------------------------------------------- the project list

  const projectList = $('project-list');
  const projectTitle = $('project-title');
  const libraryPanel = $('library');
  // The left column holds the project's list, the kept copies and the Game library, or the showing tab's own list.
  const layout = new LayoutStore(live.now.layout, (l) => void bridge.updateSettings({ layout: l }).catch((err: unknown) => console.error('the layout could not be saved', err)));
  const left = new LeftColumn($('project'), layout);
  projectTitle.textContent = TEXT.page.project;
  /**
   * `kept` are the settings folder's copies of designs never saved (left when the whole app stopped with no project
   * open): they are listed under "Recovered, never saved" with the project's own, with or without a project.
   */
  /** Whether the window has a project folder, as the project list last read it (File › Prop Library needs one). */
  let hasProject = false;
  /** Told each time a move or edit mode may have ended: the prop libraries' waiting update asks again. */
  const idleFns = new Set<() => void>();
  const maybeIdle = (): void => {
    for (const fn of [...idleFns]) fn();
  };
  /**
   * The page's prop libraries (props/libraries.ts): what the prop menu state reads of the window, and the libraries the
   * open design's placed props come from, read and updated on open, on a library save in any tab and on Reload. An
   * update waits while a move runs or edit mode is on a part it would change; notes for a hidden tab wait until shown.
   * The view is made below, before the first refresh asks any of this.
   */
  const libraries = new PropLibraries({
    project: () => hasProject,
    host: () => session.host,
    read: (ref) => bridge.readLibrary(ref),
    pick: () => bridge.relocateLibrary(),
    status,
    busy: (parts) => busy() || preview.on || (view.edit.part !== null && parts.includes(view.edit.part)),
    idle: (fn) => {
      idleFns.add(fn);
      return () => void idleFns.delete(fn);
    },
    shown: () => document.body.dataset.shown !== 'false',
  });
  propLibraries = libraries;
  libraries.onStatus(renderStatus); // a Reload that finds the library missing changes no document, so the selected part's line needs this
  const renderProject = (info: ProjectInfo | null, kept: readonly string[]): void => {
    hasProject = info !== null;
    left.holdsFiles(info !== null || kept.length > 0);
    libraries.projectChanged();
    projectList.replaceChildren();
    if (!info) {
      const li = document.createElement('li');
      li.className = 'none';
      li.textContent = TEXT.page.noProject;
      projectList.append(li);
      renderRecovered([], kept);
      return;
    }
    projectTitle.textContent = info.name;
    for (const rel of info.designs) {
      const li = document.createElement('li');
      li.textContent = rel;
      li.title = rel;
      const path = `${info.root}/${rel}`;
      li.dataset.path = path;
      li.addEventListener('click', (e) => {
        if (e.ctrlKey || e.metaKey) bridge.openInNewWindow(path);
        else report(session.openPath(path));
      });
      projectList.append(li);
    }
    renderRecovered(info.recovered, kept);
    markOpen();
  };
  /** The open design's row shows as selected. Paths are compared with one kind of slash, and without case on Windows. */
  const samePath = (a: string, b: string): boolean => {
    const norm = (p: string): string => (navigator.platform.startsWith('Win') ? p.replaceAll('\\', '/').toLowerCase() : p);
    return norm(a) === norm(b);
  };
  const markOpen = (): void => {
    const open = session.path;
    for (const li of projectList.querySelectorAll<HTMLElement>('li[data-path]')) li.classList.toggle('open', open !== null && samePath(li.dataset.path!, open));
  };
  session.onState(markOpen);
  // Recovery copies of designs never saved: Open makes a new unsaved design from one; Discard deletes it, after asking.
  const renderRecovered = (inProject: readonly string[], kept: readonly string[]): void => {
    const all: [string, RecoveredPlace][] = [...inProject.map((n): [string, RecoveredPlace] => [n, 'project']), ...kept.map((n): [string, RecoveredPlace] => [n, 'settings'])];
    if (all.length > 0) {
      const head = document.createElement('li');
      head.className = 'group';
      head.textContent = TEXT.project.recovered;
      projectList.append(head);
    }
    for (const [name, place] of all) {
      const li = document.createElement('li');
      li.className = 'recovered';
      li.dataset.recovered = name;
      li.dataset.place = place;
      const label = document.createElement('span');
      label.textContent = name;
      label.title = name;
      const open = document.createElement('button');
      open.textContent = TEXT.project.open;
      open.dataset.act = 'open';
      open.addEventListener('click', () => report(session.openRecovered(name, place).then(refreshProject)));
      // session.openRecovered says a refusal (a copy another window keeps) in the status bar, through onMessage.
      const discard = document.createElement('button');
      discard.textContent = TEXT.project.discard;
      discard.dataset.act = 'discard';
      discard.addEventListener('click', () =>
        report(
          bridge
            .ask({ message: TEXT.recovery.discardAsk(name), buttons: [TEXT.recovery.delete, TEXT.buttons.cancel], cancelId: 1 })
            .then(async (answer) => {
              if (answer !== 0) return;
              const why = await bridge.discardRecovered(name, place);
              if (why !== null) notice(why);
              await refreshProject();
            }),
        ),
      );
      li.append(label, open, discard);
      projectList.append(li);
    }
  };
  const refreshProject = async (): Promise<void> => {
    const [info, kept] = await Promise.all([bridge.project().catch(() => null), bridge.keptCopies().catch(() => [])]);
    renderProject(info, kept);
  };

  // ---------------------------------------------------------------- the notice bar

  const noticeBar = $('notice');
  const noticeText = $('notice-text');
  $('notice-close').textContent = TEXT.claude.close;
  $('notice-close').addEventListener('click', () => (noticeBar.hidden = true));
  notice = (text: string): void => {
    noticeText.textContent = text;
    noticeBar.hidden = false;
  };
  for (const text of early.splice(0)) notice(text);

  // ---------------------------------------------------------------- the F1 list

  const buildKeys = (): void => {
    const h = document.createElement('h2');
    h.textContent = TEXT.page.keysTitle;
    const close = document.createElement('p');
    close.className = 'hint';
    close.textContent = withKeys(TEXT.page.keysClose, keymap());
    keysPanel.replaceChildren(h, close);
    keysPanel.append(...keyList(keyGroups(keymap(), units())));
  };
  buildKeys();
  /** For Play, which may be entered with the list open behind it: it is as it was before once Play lets it go. */
  let keysHidden: typeof keysPanel.hidden = true;
  const playKeys = (on: boolean): void => {
    if (!on) {
      keysPanel.hidden = keysHidden;
      return keysPanel.blur();
    }
    keysHidden = keysPanel.hidden;
    keysPanel.hidden = false;
    keysPanel.tabIndex = -1; // it has the keys that scroll
    keysPanel.focus({ preventScroll: true });
    [...keysPanel.querySelectorAll('h3')].find((h) => h.textContent === TEXT.keyGroups.Preview)?.scrollIntoView({ block: 'start' });
  };

  // ---------------------------------------------------------------- settings

  // Only what changed is redrawn: a units change rewrites the panels (and drops a typed value not yet applied), so a
  // keymap change from another window or the Preferences must not cause one.
  live.onChange((was) => {
    const changed = changedFields(was, live.now);
    if (changed.has('units')) unitsChanged();
    if (changed.has('units') || changed.has('grid')) gridChanged(); // the drawn grid follows the size now in force
    if (changed.has('keymap') || changed.has('units')) buildKeys(); // F1 shows the keys, and its lengths in the unit, as they are now
    renderStatus();
  });
  bridge.onSettings((s) => live.set(s));

  // ---------------------------------------------------------------- the design and the workspace

  // What this tab opens as it starts, and what its open said: main hears both once the page is ready (pageReady).
  const startSaid: string[] = [];
  const offStartSaid = session.onMessage((m) => void startSaid.push(m));
  try {
    const initial = await bridge.initialFile();
    if (initial) await session.openInitial(initial);
  } finally {
    offStartSaid();
  }
  // Another tab of this window chose a project folder, or took one of its recovered copies: the list reads it again.
  bridge.onProjectChanged(() => report(refreshProject()));
  await refreshProject();

  // Every action runs by its id from here: keys, the app menu, the right-click and tool menus and the shelf. Nothing
  // cuts into a move, turn or resize; a refusal says why as a problem.
  let busy = (): boolean => false;
  const actions = new ActionRegistry({ status: (text) => status(text, 'problem'), busy: () => busy() || preview.on });
  // The Pivot choice of this window: Median at the start, never saved (as the display modes).
  const choices = new TransformChoices();
  const slot = new ToolSlot();
  const view = new ViewPane({ slot, session, selection, references, units, gridSnap, status, actions, keymap, emulate, keyTip, choices, libraries, zoomToMouse: () => live.now.zoomToMouse });
  unseenPicked = () => view.shown.unseenPicked();
  thingPicked = (label) => view.things.selected(selection, label);
  view.things.onWithin(() => renderStatus());
  view.shown.onLocal(renderStatus); // the switch turned: how many of the picked parts are out of sight
  // The smoke's parity cases read the view through window.drydockTest, only when main started the page for them.
  if (window.drydock.testHooks) installTestHooks(view);
  // Stand here and walk navigation: this page's own, so each tab keeps its own (view/camera-moves.ts).
  const moves = new CameraMoves({
    element: view.element,
    viewport: view.viewport,
    surface: (px) => partHit(view.scene, view.viewport.ray(px), view.shown.snapSkip()),
    mode: () => view.mode,
    busy: () => view.busy() || preview.on,
    lockTaken: () => preview.on,
    keymap,
    // Those of the ship's own players where it says who they are.
    eyeFt: () => session.host.companion.rooms?.players?.eyeFt ?? live.now.eyeHeightFt,
    status,
    statusNow: () => message,
    run: (id, at) => void actions.run(id, view.mode, at),
    cameraMoved: () => view.cameraMoved(false),
    onDraw: (fn) => view.onDraw(fn),
  });
  // Play, by its older name Preview: the ship run by the game's rules, over this same view (preview/preview-mode.ts).
  const playStart = new StartChoices(() => live.now.playStart, (start) => void bridge.updateSettings({ playStart: start }).catch((err: unknown) => console.error("Play's start could not be saved", err)));
  /** The tab that was asked for while the ship plays: it would have changed behind it, unseen. */
  let tabWanted: string | null = null;
  /** The guide panel, once made below, which may be called over the running ship. */
  let guideCall: { shown(): boolean; toggle(): void } | null = null;
  const savePlanets = (patch: PlanetsPatch): void => void bridge.updateSettings(patch).catch((err: unknown) => console.error("how Preview's planets are drawn could not be saved", err));
  const preview = new PreviewMode({
    element: view.element,
    scene: view.scene,
    viewport: view.viewport,
    host: () => session.host,
    holdSteps: (on) => view.steps.hold(on),
    stands: () => placeOverFeet(session.host.design, moves.standingFeet, moves.standingEye),
    surface: (ray) => partHit(view.scene, ray, view.shown.snapSkip()),
    select: (part) => {
      if (view.shown.unpickable().has(part)) return;
      if (view.mode === 'edit' && view.edit.part !== part) view.toggleMode();
      if (view.mode === 'object') selection.set([part]);
    },
    cameraMoved: () => view.cameraMoved(false),
    keymap,
    body: () => (live.now.previewBody === 'mine' ? (live.now.previewCharacter?.body ?? null) : null),
    hasCharacter: () => live.now.previewCharacter !== null,
    saveBody: (previewBody) => void bridge.updateSettings({ previewBody }).catch((err: unknown) => console.error('the body for Preview could not be saved', err)),
    views: () => live.now.previewViews,
    saveViews: (previewViews) => void bridge.updateSettings({ previewViews }).catch((err: unknown) => console.error("Preview's views could not be saved", err)),
    hudStrength: () => live.now.previewHudStrength,
    saveHudStrength: (previewHudStrength) => void bridge.updateSettings({ previewHudStrength }).catch((err: unknown) => console.error("the head-up display's strength could not be saved", err)),
    planets: () => live.now.previewPlanets,
    clouds: () => live.now.previewClouds,
    savePlanets,
    keys: () => live.now.previewKeys,
    saveKeys: (previewKeys) => void bridge.updateSettings({ previewKeys }).catch((err: unknown) => console.error('the keys for Preview could not be saved', err)),
    hasKeys: (on) => bridge.previewHasKeys(on),
    name: (id) => {
      const p = rowOf(session.host.design, id);
      return p ? rowLabel(p, session.host.companion) : String(id);
    },
    status,
    skyPlace: () => bridge.skyPlace(),
    start: playStart,
    sliders: volumeSliders,
    guide: () => guideCall,
    keyList: playKeys,
    modRegistry,
    ended: () => {
      maybeIdle();
      if (message === '') view.remindMeasure(); // a problem said on the way out stays
      // The tab they left is the one they come back to, but where something still waits for them on another.
      const to = tabWanted;
      tabWanted = null;
      if (to !== null) goTo(to);
    },
  });
  session.onMessage((text, kind) => preview.saidElsewhere(text, kind));
  // Preview's shaders take the driver some seconds the first time. They are built once the user has let the page be for a moment, or as the pointer comes to the button.
  let quiet: ReturnType<typeof setTimeout> | undefined;
  const wait = (): void => {
    clearTimeout(quiet);
    quiet = setTimeout(() => (document.body.dataset.state === 'ready' && document.body.dataset.shown !== 'false' ? prepare() : wait()), QUIET_MS);
  };
  const stir = ['pointerdown', 'pointermove', 'wheel', 'keydown'] as const;
  const prepare = (): void => {
    clearTimeout(quiet);
    for (const type of stir) window.removeEventListener(type, wait, true);
    preview.prepare();
  };
  for (const type of stir) window.addEventListener(type, wait, { capture: true, passive: true });
  wait();
  document.addEventListener('pointerover', (e) => e.target instanceof Element && e.target.closest('#tabs .play') !== null && prepare(), { passive: true });
  // The choices before the start, at the arrow beside Play's button.
  const startPanel = new ChoicesPanel({ start: playStart, host: () => session.host, planets: () => live.now, savePlanets, pick: pickTarget, play: () => void actions.run('view.preview', view.mode), refused: (err) => status(err instanceof Error ? err.message : String(err), 'problem') });
  registerPreviewAction(actions, {
    busy,
    enter: () => {
      moves.disarm();
      moves.cancelWalk();
      startPanel.close('before');
      if (preview.on) preview.leave('back');
      else preview.enter();
    },
  });
  // Tab to the other mode ends Stand Here's wait.
  view.edit.onChange(() => moves.modeChanged());
  // Another design in the tab frames itself: a walk under way ends where it is. A step leaves it going.
  let walkHost = session.host;
  session.onState(() => {
    if (session.host === walkHost) return;
    walkHost = session.host;
    moves.dropWalk();
    preview.leave('back', TEXT.preview.otherDesign);
  });
  // A tab its window doesn't show draws nothing (its view keeps drawing in Electron otherwise); data-shown tells a test.
  shown = (on: boolean): void => {
    document.body.dataset.shown = String(on);
    view.viewport.setShown(on);
    preview.shown(on); // the ship stands still while the tab is hidden
    moves.shown(on); // leaving the tab ends Stand Here's wait and puts a walk's camera back
    doorTabShown(on); // a hidden tab's door preview goes back to the door's stored state
    if (on) libraries.tabShown(); // a prop update made while hidden says its notes now
  };
  shown(shownNow);
  // The display mode a new window starts in (Preferences › View); from here the window keeps its own, so a later change
  // to the setting leaves this window as it is.
  // The wireframe's edges come from the document worker, which welds as core does; the page draws them when they arrive.
  view.scene.setWireSource(hostWires(() => session.host));
  view.scene.onRedraw(() => view.viewport.invalidate());
  view.scene.setDisplay(live.now.view);
  // Icon parts follow Preferences › View in every window at once; render_view's default follows the window (tellView).
  view.scene.setIconParts(live.now.iconParts);
  live.onChange((was) => {
    if (was.iconParts === live.now.iconParts) return;
    view.scene.setIconParts(live.now.iconParts);
    view.viewport.invalidate();
    view.tellView();
  });
  view.tellView(); // render_view's as_user draws the window as it starts
  unitsChanged = () => view.unitsChanged();
  gridChanged = () => view.viewport.setGrid(gridSnap().gridFt);
  // Surface effects in the view (Surface A Task 6): always drawn, played or paused by the effectsPlay setting (paused by
  // default), the state (Live, Off, Low, High) this window's own and never saved.
  let gameLook: GameLook | null = null;
  const fx = viewEffects({ scene: view.scene, viewport: view.viewport, onDraw: (fn) => view.onDraw(fn), fetch: (file) => session.host.effectFrame(file), ship: () => (gameLook?.shown ? gameLook : null) });
  // The look As in game, after the effects: it goes by the moment they have read for the draw.
  gameLook = new GameLook({
    scene: view.scene, viewport: view.viewport, onDraw: (fn) => view.onDraw(fn), host: () => session.host, warn: (t) => status(t, 'warning'), words: TEXT.display,
    clock: () => ({ step: fx.ticker.clock.step, rand: fx.ticker.clock.rand, seconds: fx.ticker.seconds }),
  });
  registerShipState(actions, { scene: view.scene, element: view.element, place: (at) => at ?? view.pointer ?? [view.viewport.cssSize[0] / 2, view.viewport.cssSize[1] / 2], changed: () => (view.viewport.invalidate(), view.tellView()) });
  fx.ticker.playing = live.now.effectsPlay;
  const fxListeners = new Set<() => void>();
  const fxChanged = (): void => {
    for (const fn of [...fxListeners]) fn();
  };
  live.onChange((was) => {
    if (was.effectsPlay === live.now.effectsPlay) return;
    fx.ticker.playing = live.now.effectsPlay;
    fxChanged();
  });
  const effects: EffectsControl = {
    playing: () => live.now.effectsPlay,
    // Saved by main and sent back to every window (onSettings), which is when the view and the buttons follow.
    setPlaying: (on) => void bridge.updateSettings({ effectsPlay: on }).catch((err: unknown) => console.error('the effects setting could not be saved', err)),
    state: () => fx.ticker.state,
    setState: (s) => {
      fx.ticker.state = s;
      fxChanged();
    },
    onChange: (fn) => {
      fxListeners.add(fn);
      return () => void fxListeners.delete(fn);
    },
    // The frame the view draws now, for the UV editor's Effects layer (Surface B, R10): the view's own clock, never another.
    frame: (e) => {
      const f = fx.ticker.frame(e);
      return f ? fx.frames.texture(f) : null;
    },
  };
  // View › Animate Effects from a key the user binds (the menu's checkbox goes through main, menu.ts setEffectsPlay).
  registerEffectActions(actions, effects);
  // The parts only the game reads: one setting for every tab and window, off at first (view/game-parts.ts).
  const gameParts: GamePartsControl = {
    shown: () => live.now.gameParts,
    set: (on) => void bridge.updateSettings({ gameParts: on }).catch((err: unknown) => console.error('the game parts setting could not be saved', err)),
    onChange: (fn) => live.onChange((was) => void (was.gameParts !== live.now.gameParts && fn())),
  };
  registerGameParts(actions, gameParts, view.shown);
  gameParts.onChange(renderStatus); // after the names took or dropped their part numbers
  // Shared page-level ModFeatureRegistry & viewport ModOverlays (persisted View › Show Mod Overlays toggle, default true).
  const MOD_OVERLAYS_PREF_KEY = 'drydock.view.modOverlays';
  const readModOverlaysPref = (): boolean => {
    try {
      return globalThis.localStorage?.getItem(MOD_OVERLAYS_PREF_KEY) !== 'false';
    } catch {
      return true;
    }
  };
  const writeModOverlaysPref = (on: boolean): void => {
    try {
      globalThis.localStorage?.setItem(MOD_OVERLAYS_PREF_KEY, String(on));
    } catch {
      // ignore storage errors in restricted contexts
    }
  };
  const modOverlays = new ModOverlays({
    registry: modRegistry,
    getDesign: () => session.host.design,
    invalidate: () => view.viewport.invalidate(),
    visible: readModOverlaysPref(),
  });
  view.viewport.attachModOverlays(modOverlays);
  setModFeatureRegistry(modRegistry);
  setModMotionPlayback(modOverlays);
  setFurnishModRegistry(modRegistry);
  const syncModOverlays = (): void => modOverlays.update(view.scene, selection.ids);
  syncModOverlays();
  selection.onChange(syncModOverlays);
  session.onState(syncModOverlays);
  view.scene.onRedraw(syncModOverlays);
  let lastOverlayTickMs = performance.now();
  view.viewport.onAfterRender(() => {
    if (!modOverlays.isPlayActive() || !modOverlays.isVisible() || preview.on) {
      lastOverlayTickMs = performance.now();
      return;
    }
    const nowMs = performance.now();
    const dt = Math.min(0.25, Math.max(0, (nowMs - lastOverlayTickMs) * 0.001));
    lastOverlayTickMs = nowMs;
    if (modOverlays.tick(dt)) view.viewport.invalidate();
  });
  void modRegistry.refresh().catch(() => undefined);
  const modsBridge = (window as { drydockMods?: { setModOverlays?(on: boolean): void; onModOverlays?(fn: (on: boolean) => void): () => void } }).drydockMods;
  const setModOverlaysVisible = (on: boolean): void => {
    writeModOverlaysPref(on);
    modOverlays.setVisible(on);
    if (on) syncModOverlays();
  };
  modsBridge?.onModOverlays?.(setModOverlaysVisible);
  // Ctrl+G, Ungroup and the panel lines' own actions, on every tab; the status bar says which group one is inside of.
  registerGroupActions(actions, {
    host: () => session.host, selection, things: view.things, element: view.element, status,
    place: (at) => at ?? view.pointer ?? [view.viewport.cssSize[0] / 2, view.viewport.cssSize[1] / 2],
    acted: () => view.userActed(),
  });
  registerInteriorActions(actions);
  const ctx: WorkspaceContext = { session, selection, references, units, gridSnap, status, view, actions, slot, keymap, emulate, keyTip, choices, libraries, effects, gameParts, modRegistry, row: new ViewRow(), left, shelf: new ToolShelf(layout), layout, moves, jobs: jobSwitches({ layout, keymap, keyTip }), goTo: (id) => goTo(id) };
  const host = $('workspace');
  let current: Workspace | null = null;
  const show = (w: Workspace): void => {
    if (current === w) return;
    current?.unmount();
    host.replaceChildren();
    current = w;
    tabs.mark(w.id);
    w.mount(host, ctx);
  };
  const goTo = (id: TabId | string): void => {
    if (preview.on) return void (tabWanted = id);
    const w = workspaces().find((x) => x.id === id);
    if (w) show(w);
  };
  const tabs = new TabRow($('tabs'), {
    tabs: workspaces(),
    show: goTo,
    play: () => void actions.run('view.preview', view.mode),
    choices: (arrow) => startPanel.toggle(arrow),
    keymap,
    keyTip,
  });
  // Alt+1 to 3: the sets of tools of a tab that shows one at a time.
  JOB_ACTIONS.forEach((id, i) => {
    const turned = (): (typeof ctx.jobs)[keyof typeof ctx.jobs] | null => (current && Object.hasOwn(ctx.jobs, current.id) ? ctx.jobs[current.id as keyof typeof ctx.jobs] : null);
    actions.register(id, { available: () => ((turned()?.all.length ?? 0) > i ? true : TEXT.frame.noJob), run: () => void (turned() && turnTo(turned() as never, i)) });
  });
  startPage(ctx);
  const first = workspaces()[0];
  if (first) show(first);

  // The Launch tab carries the count of errors and warnings, whichever workspace is shown, and the status bar's right
  // end the triangle count and memory share from the same result, dimmed while a newer check is on its way.
  let tabHost: typeof session.host | null = null;
  let offTab: () => void = () => undefined;
  const followTab = (): void => {
    if (session.host === tabHost) return;
    offTab();
    const h = (tabHost = session.host);
    const label = (): void => {
      tabs.name(launchWorkspace.id, checksTabTitle(shownCauses(h)));
      const b = budgetOf(h.checks);
      const v = hullVolumeOf(h.checks);
      // The palette line joins the budget on every tab: the Surface tab's last palette report for the design shown, else
      // the check result's figures with the slots counted here (no zstd on the page). Hull volume follows from the report.
      statusBudget.textContent = [budgetText(b), paletteText(lastPalette(h) ?? paletteFromChecks(h.checks, h.design, h.companion)), hullVolumeText(v)].filter(Boolean).join('; ');
      statusBudget.dataset.level = statusBudgetLevel(b, v);
      statusBudget.classList.toggle('updating', h.checks.updating);
    };
    const offChecks = h.onChecks(label);
    const offPalette = onPalette(label);
    const offInterior = onShownChecks(label);
    offTab = () => {
      offChecks();
      offPalette();
      offInterior();
    };
    label();
  };
  followTab();
  session.onState(followTab);
  // The overlay note (Surface B Task 5): after any hull edit, on any tab, that carried along a part lying over the hull
  // that isn't marked as an overlay, the view names it with Mark as overlay and Never follow.
  const overlayNote = new OverlayNote({
    host: () => session.host,
    parent: view.element,
    name: (id) => {
      const p = rowOf(session.host.design, id);
      return p ? rowLabel(p, session.host.companion) : String(id);
    },
    status,
  });
  let noteHost = session.host;
  let offNote = noteHost.onChange((e) => overlayNote.changed(e, noteHost.inPlace));
  session.onState(() => {
    if (session.host === noteHost) return;
    offNote();
    overlayNote.close();
    noteHost = session.host;
    offNote = noteHost.onChange((e) => overlayNote.changed(e, noteHost.inPlace));
  });
  // The budget's tooltip: the memory by kind, worked out by core when the pointer comes onto it, never before. The
  // compressed figure is the check worker's (zstd never runs on the page): memoryBreakdown only reads it.
  statusBudget.addEventListener('pointerenter', () => {
    const h = session.host;
    try {
      const pal = paletteTip(lastPalette(h) ?? paletteFromChecks(h.checks, h.design, h.companion));
      const hv = hullVolumeTip(hullVolumeOf(h.checks));
      statusBudget.title = [budgetOf(h.checks) ? breakdownText(api.memoryBreakdown(h.design, { compressed: h.checks.result?.compressed ?? null })) : '', pal, hv].filter(Boolean).join('\n\n');
    } catch (err) {
      noAnswer('the memory by kind', err);
      statusBudget.title = ''; // a design core can't size (the checks say why)
    }
  });

  // ---------------------------------------------------------------- actions

  // Keys go to the shared view from whichever workspace is shown, and the workspace is offered them second; busy too.
  busy = (): boolean => view.busy() || pageTakers.busy() || (current?.busy?.() ?? false);
  // F3: every action of the view's mode, with the user's keys; a rebinding or a registration while it is open shows in it.
  const search = new SearchBox({
    parent: () => view.element,
    pointer: () => view.pointer,
    entries: () => searchEntries(actions, keymap(), view.mode),
    run: (id) => void actions.run(id, view.mode),
  });
  live.onChange(() => search.refresh());
  actions.onChange(() => search.refresh());
  // Finalize and the game library's panel, both in the Launch column, and Claude's calls to both.
  const finalizing = wireFinalize({
    bridge,
    session,
    selection,
    view,
    status,
    keymap,
    dialogEl: $('finalize'),
    panelEl: libraryPanel,
    gameEl: $('status-game'),
    toLaunch: () => goTo('launch'),
  });
  registerAppActions(actions, {
    open: () => session.open(),
    openFolder: () => bridge.openFolderDialog().then((info) => info && refreshProject()),
    save: () => session.save(),
    saveAs: () => session.saveAs(),
    ...undoAndRedo({ host: () => session.host, beforeUndo: () => pageTakers.beforeUndo().then(() => current?.beforeUndo?.()) }),
    toggleKeys: () => void (keysPanel.hidden = !keysPanel.hidden),
    report,
    mainAction: (a) => bridge.mainAction(a),
    openPreferences: () => bridge.openPreferences(),
    openSearch: () => search.show(),
    importModel,
    exportModel,
    finalize: () => {
      takeTyped();
      finalizing.finalize();
    },
    shipProperties: () => {
      goTo('systems');
      showShipProperties();
    },
    bringBackNotes: () => report(openNotesDialog({ bridge, session })),
    saveToLibrary: () => report(finalizing.saveToLibrary()),
  });
  // The guide panel at the side (Help › Building Guide), on every tab of the page.
  if (SWITCHES.guide) {
    const guide = new GuidePanel({
      el: $('guide'),
      bridge: bridge.guide,
      session,
      keymap,
      status,
      open: { read: () => live.now.guidePanel, save: (on) => report(bridge.updateSettings({ guidePanel: on })) },
      shown: (on) => {
        $('guide').hidden = !on;
        $('main').classList.toggle('guided', on);
        left.crowd(on && window.innerWidth < 1700); // with the guide open the left column folds first
      },
      stepChanged: () => view.tellView(),
    });
    view.guideStep = () => guide.step;
    actions.register('help.buildGuide', { run: () => guide.toggle() });
    guideCall = { shown: () => !$('guide').hidden, toggle: () => guide.toggle() };
    live.onChange(() => guide.refresh());
    guide.start();
  }
  // File › Prop Library › Open Prop Library: the project's library in a tab of its own, from any tab.
  registerLibraryActions(actions, {
    project: () => hasProject,
    open: () => report(openPropLibrary(bridge, status)),
    anyPlaced: () => libraries.menu().anyPlaced,
    relocatable: () => libraries.menu().relocatable,
    reload: () => report(libraries.refresh('reload')),
    relocate: () => report(libraries.relocateFirst()),
  });
  // Linked props follow their library: when a design opens in this tab (the first one too), and when a library is
  // saved in any tab of any window. A move ending (data-state back to ready), edit mode closing, or a pointer or key let
  // go lets a waiting update ask again.
  new MutationObserver(maybeIdle).observe(document.body, { attributes: true, attributeFilter: ['data-state'] });
  view.edit.onChange(maybeIdle);
  for (const type of ['pointerup', 'keyup'] as const) window.addEventListener(type, () => void setTimeout(maybeIdle), true);
  // After the page's core failed and came back: what was read with the old one is let go, and the selection is told to all
  // again, as a click that met the failure may have reached the status bar and no panel.
  session.onViewBack(() => {
    preview.leave('back', TEXT.document.viewRestarted);
    modelViewBack();
    libraries.viewBack();
    selection.tell();
  });
  let libraryHost = session.host;
  session.onState(() => {
    if (session.host === libraryHost) return;
    libraryHost = session.host;
    maybeIdle(); // an update waiting on the last design's move or edit mode asks again, and finds its design gone
    report(libraries.refresh('open'));
  });
  bridge.onLibrarySaved((id) => report(libraries.refresh('saved', id)));
  receiveRooms(bridge, session, status);
  report(libraries.refresh('open'));
  registerViewActions(actions, view, { session, status, units, keymap, element: view.element, shows: $('status-cut'), onUnits: (fn) => view.onUnits(fn), floorCutFt: live.now.floorCutFt, saveFloorCut: (floorCutFt) => void bridge.updateSettings({ floorCutFt }).catch((err: unknown) => console.error('the height of the deck cut could not be saved', err)) }, moves);
  registerToolCancel(actions, view, () => slot.back(), () => moves.disarm());
  registerImageActions(actions, { viewport: view.viewport, name: () => session.name, save: (name, png) => bridge.saveImage(name, png), status, acted: () => view.userActed() });
  registerEditActions(actions, view.edit, { extrude: (what) => view.extrude(what), slide: () => view.slide(), status, host: () => session.host });
  registerTransformChoiceActions(actions, choices);
  choices.onChange(() => view.viewport.invalidate()); // the handles move to the new pivot
  // The cursor's actions and the mark's following are never taken out again: they last as long as the page, as the
  // view's and edit mode's actions above do.
  registerCursorActions(actions, viewCursorDeps(view, { host: () => session.host, run: (id, mode, at) => void actions.run(id, mode, at), status, gridFt: () => gridSnap().gridFt }));
  // The View pie (`): its entries run the view actions by id, in the mode it opened in. Letting go of its key chooses.
  const pie = new PieMenu();
  registerViewPie(actions, {
    ortho: () => view.viewport.orbit.ortho,
    keymap,
    open: (at, title, choices, mode) => {
      const px = at ?? view.pointer ?? [view.viewport.cssSize[0] / 2, view.viewport.cssSize[1] / 2];
      const liveMap = keymap();
      const openKeys = liveMap.flatMap((b) => (b.action === 'view.pie' ? b.chords.filter((c) => chordKind(c) === 'key').map((c) => c.code) : []));
      pie.show(view.element, px, title, choices, (c) => void actions.run(c.id, mode, px), openKeys, liveMap, 'view.pie');
    },
  });
  // Ctrl+C and Ctrl+V: parts through the app clipboard main holds for every window, pasted at this window's 3D cursor,
  // on the Model tab. Hidden and locked parts, and those outside local view, are left out of a copy. Whether a clip is
  // held comes from main (asked once, then told of each copy in any window), so F3 grays Paste as the menu does.
  let clipHeld = false;
  bridge.onClip((held) => {
    clipHeld = held;
    search.refresh();
  });
  void bridge.clipHeld().then((held) => {
    clipHeld ||= held;
    search.refresh();
  });
  registerClipActions(actions, {
    host: () => session.host,
    selected: () => {
      const off = view.shown.setAside();
      return view.selection.whole.filter((id) => !off.has(id));
    },
    name: () => session.name,
    dirty: () => session.dirty,
    left: (ids) => {
      const lines = view.selection.alone ? 0 : view.things.linesLeft(ids);
      return [view.shown.watchLeft(ids, 'copied')(), lines ? TEXT.things.linesNotCopied(lines) : null].filter(Boolean).join(' ') || null;
    },
    copy: (clip) => bridge.clipCopy(clip),
    paste: () => bridge.clipPaste(),
    hasClip: () => clipHeld,
    select: (ids) => view.selection.set(ids),
    status,
    acted: () => view.userActed(),
  });
  // Edit › Repeat Last (Shift+R): the last repeatable action again, or the last move, turn or resize of parts on the
  // parts selected now, about the header's pivot as it is now.
  registerRepeatActions(actions, {
    mode: () => view.mode,
    lastTransform: () => view.lastTransform,
    host: () => session.host,
    selected: () => {
      const off = view.shown.setAside();
      return view.selection.moving.filter((id) => !off.has(id));
    },
    watchLeft: (ids) => view.shown.watchLeft(ids),
    plan: (mode, ids) => view.partsPlan(pivotKindFor(choices.pivot, mode, false), ids),
    status,
  });
  // Edit › Undo History: the steps at the pointer; choosing one undoes or redoes the steps between, one at a time.
  const historyList = new HistoryList({
    host: () => session.host,
    parent: () => view.element,
    place: (at) => at ?? view.pointer ?? [view.viewport.cssSize[0] / 2, view.viewport.cssSize[1] / 2],
    busy: () => busy(),
    status,
    beforeUndo: async () => {
      await pageTakers.beforeUndo();
      await current?.beforeUndo?.();
    },
  });
  registerHistoryList(actions, historyList, () => session.host);
  let repeatHost = session.host;
  session.onState(() => {
    if (session.host === repeatHost) return;
    repeatHost = session.host;
    forgetRepeats(actions, view);
  });
  // The 3D cursor, drawn over the design at a fixed size on screen, on whichever design the window has open.
  const cursorMark = new CursorMark();
  view.scene.overlays.add(cursorMark.object);
  view.onDraw(() => cursorMark.fit((p) => view.viewport.feetPerPixelAt(p)));
  followCursor(session, cursorMark, (at) => {
    view.element.dataset.cursor = at.join(','); // read by the smoke test
    view.viewport.invalidate();
  });

  bridge.onCommand((a) => {
    // The menu is still there while Preview runs, and calls the guide and the list of keys; what else it would do to the design or the view waits for the leaving.
    if (preview.on && a === 'help.buildGuide') return preview.callGuide();
    if (preview.on && a === 'help.keys') return preview.callKeys();
    if (preview.on && a !== 'view.preview') return preview.tell(withKeys(TEXT.preview.leaveFirst, keymap()));
    actions.run(a, view.mode);
  });

  // ---------------------------------------------------------------- Claude's tools

  // While one of Claude's tools waits for the user's move to end, or runs, the status bar says so. The host changes
  // with each design opened, so the listener follows it.
  let toolHost: typeof session.host | null = null;
  let offTool: (() => void) | null = null;
  let toolSaid: string | null = null;
  const followTools = (): void => {
    if (session.host === toolHost) return;
    offTool?.();
    toolHost = session.host;
    offTool = toolHost.onTool((state, name) => {
      if (state === 'done') {
        if (message === toolSaid) status('');
        toolSaid = null;
        return;
      }
      toolSaid = state === 'waiting' ? TEXT.claude.waiting(name) : TEXT.claude.running(name);
      status(toolSaid);
    });
  };
  followTools();
  session.onState(followTools);
  // A painted design can take seconds to save: the status bar says so until it is done, or something else is said.
  let savingSaid = false;
  session.onState(() => {
    if (session.saving === savingSaid) return;
    savingSaid = session.saving;
    if (savingSaid) preview.problemOver();
    if (savingSaid) status(TEXT.save.saving);
    else if (message === TEXT.save.saving) status('');
  });

  const claudeSaves = new ClaudeSaves(session);
  /** Claude's new_design, open_design or save_design, run as the user's own File command, with the same questions. */
  const claudeFile = async (cmd: ClaudeFileCommand): Promise<{ ok: boolean; text: string }> => {
    if (busy()) return { ok: false, text: TEXT.claude.midMove };
    const said: string[] = [];
    const off = session.onMessage((m) => said.push(m));
    const notes = (): string => (said.length ? ['', ...said].join(' ') : '');
    try {
      if (cmd.kind === 'finalize' || cmd.kind === 'library-save' || cmd.kind === 'library-open' || cmd.kind === 'library-media') return await finalizing.claude(cmd);
      if (cmd.kind === 'new') {
        const ok = await session.newDesign(cmd.name);
        return { ok, text: ok ? TEXT.claude.started(session.name) + notes() : TEXT.claude.keptForNew + notes() };
      }
      if (cmd.kind === 'open') {
        const ok = await session.openPath(cmd.path, true);
        if (ok) {
          const about = session.host.design.designType === 1 ? api.designProperties(session.host.design).description.replace(/\s+/g, ' ').trim() : '';
          const lines = [...(about === '' ? [] : [TEXT.claude.described(about.length > 300 ? `${about.slice(0, 299)}…` : about)]), ...said, ...(session.notesLine === null ? [] : [session.notesLine])];
          return { ok, text: TEXT.claude.opened(session.path ?? cmd.path, lines) };
        }
        return { ok, text: said.length ? TEXT.claude.openFailed(said) : TEXT.claude.keptDesign };
      }
      return await claudeSaves.save(cmd);
    } finally {
      off();
    }
  };
  bridge.onClaudeFile((token, cmd) => {
    // While the ship plays, what Claude did in Launch is said over it; what waits there for the user is for after it (goTo).
    const played = preview.on;
    const told = played ? TEXT.play.claude[cmd.kind as keyof typeof TEXT.play.claude] : undefined;
    if (told && 'waits' in told) preview.tell(withKeys(told.waits, keymap()));
    const over = (ok: boolean): void => {
      if (!told) return;
      tabWanted = null;
      const words = ok ? told.done : told.refused;
      if (preview.on) preview.tell(words);
      else status(words, ok ? 'note' : 'problem');
    };
    claudeFile(cmd).then(
      (r) => {
        over(r.ok);
        bridge.claudeFileDone(token, r.ok, r.text);
      },
      (err: unknown) => {
        over(false);
        bridge.claudeFileDone(token, false, err instanceof Error ? err.message : String(err));
      },
    );
  });
  /** Resolves once no move, turn or resize is under way: Claude's calls wait for the user's drag to end. */
  const whenIdle = async (): Promise<void> => {
    while (busy()) await new Promise((r) => setTimeout(r, 100));
  };
  // A download's approval, for Add from link… and for Claude: one list, a tick box a link (link-approval.ts).
  // The design each of Claude's batches was approved on, by batch: its pictures are added only to that design.
  const claudeBatches = new Map<number, unknown>();
  bridge.onAskLinks((token, ask) => {
    if (ask.batch !== undefined) {
      claudeBatches.set(ask.batch, session.host);
      // A batch whose pictures never come (all refused) leaves its entry: only the last few are kept.
      for (const k of [...claudeBatches.keys()].slice(0, -8)) claudeBatches.delete(k);
    }
    whenIdle()
      .then(() => approveLinks(ask))
      .then(
        (ticks) => bridge.linksChosen(token, ticks),
        () => bridge.linksChosen(token, null),
      );
  });
  // Claude's add_reference_from_url, downloaded by main: added as Add from link adds them, all as one undo step.
  bridge.onClaudePictures((token, pictures, view, batch) => {
    const on = (api.REFERENCE_VIEWS as readonly string[]).includes(view) ? (view as api.ReferenceView) : 'left';
    const askedOn = claudeBatches.get(batch);
    claudeBatches.delete(batch);
    // Another design opened since the approval: the pictures are dropped, with one line in the status bar.
    const current = (): boolean => askedOn !== undefined && session.host === askedOn;
    whenIdle()
      .then(() => addPictures(pictures, on, { host: session.host, store: (name, png) => bridge.storeReference(name, png), current }))
      .then(
        (r) => {
          if (r.added === 0 && r.problems.includes(TEXT.reference.designChanged)) status(TEXT.reference.designChanged, 'warning');
          bridge.claudePicturesDone(token, r.lines);
        },
        (err: unknown) => bridge.claudePicturesDone(token, [err instanceof Error ? err.message : String(err)]),
      );
  });
  // Main asks for a save before the tab closes: a save that fails, is cancelled or throws keeps the tab open, and says why.
  saveRequest = (token: number): void => {
    const saving = session.save();
    report(saving);
    saving.then(
      (ok) => bridge.saveDone(token, ok === true),
      () => bridge.saveDone(token, false),
    );
  };
  for (const token of earlySaves.splice(0)) saveRequest(token);

  window.addEventListener('keydown', (e) => {
    // A modal dialog (a download's approval) has the keys: none reach the design behind it, and its Esc still cancels.
    if (document.querySelector('dialog:modal') !== null) return;
    // Preview has every key while it runs.
    if (preview.on) return preview.keyDown(e, actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey && (!preview.shiftRuns || shiftStays(e.code)), alt: e.altKey }, keyContexts({ previewing: true, transforming: false, toolMenu: false, loft: false, mode: view.mode }), keymap()));
    // A walk has every key while it runs: its own layer, and nothing under it.
    if (moves.walking) return moves.keyDown(e, actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, keyContexts({ walking: true, transforming: false, toolMenu: false, loft: false, mode: view.mode }), keymap()));
    if (view.key(e) || pageTakers.key(e) || current?.key?.(e)) return;
    if (typingInField(e)) return; // letters and editing chords typed into a field are the field's, not G, R, S or the design's undo
    // From a field, only the window's File, Edit and Help chords run (Ctrl+S, say); Ctrl+I or Ctrl+R stay the field's.
    // The function keys run as from anywhere, with what is typed taken in first.
    const field = inField(e) && !isFunctionKey(e);
    const contexts = keyContexts({ transforming: view.busy(), toolMenu: view.toolMenuOpen, loft: view.loftOpen, tool: view.toolPointer.layer, mode: view.mode, field });
    const a = actionFor({ code: e.code, ctrl: ctrlHeld(e), shift: e.shiftKey, alt: e.altKey }, contexts, keymap());
    if (a === null || (field && !runsFromField(a))) return;
    // With no tool to apply, or a control under the keys, Enter keeps what it does there.
    if (a === 'tool.apply' && (onControl(e) || actions.available(a, view.mode) === null)) return;
    e.preventDefault();
    if (e.repeat && a.startsWith('file.')) return; // a held Ctrl+S saves once
    if (isFunctionKey(e)) takeTyped();
    actions.run(a, view.mode);
  });
  window.addEventListener('keyup', (e) => {
    if (preview.on) return preview.keyUp(e);
    if (moves.walking) return moves.keyUp(e);
    view.keyUp(e);
    pageTakers.keyUp(e);
    current?.keyUp?.(e);
  });

  renderBanner();
  renderStatus();
  document.body.dataset.state = 'ready';
  // After the session's first state (sent as it started), so main never reads this tab's start state as stale.
  bridge.pageReady({ path: session.path, said: session.notesLine === null ? startSaid : [session.notesLine, ...startSaid] });
}

selectsNumbers(document);
keepsSelectionOut(document);
followsPresses(document);
void start().catch((err: unknown) => {
  console.error('the page could not start', err);
  const s = document.getElementById('status-message');
  if (s) s.textContent = err instanceof Error ? err.message : String(err);
});
