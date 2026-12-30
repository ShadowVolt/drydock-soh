// SPDX-License-Identifier: MIT
// Every key and mouse action the app has, in one list kept as data: the renderer matches keys against it, the menu
// shows its accelerators, and the F1 list prints it. Each binding names one context and a list of chords; the user's
// changes are overrides of a binding's chords, merged by effectiveKeymap. The keys follow Blender's where Blender has one.
//
// Prior art: Blender's keymap: per-editor keymaps whose items are an operator, an event type and modifiers, with the
// user's changes kept as a difference from the default (Preferences › Keymap).
import { offered } from './detail-tools';
import type { HullToolOp } from './hull-tool-list';
import { actionOn } from './switches';
import { TEXT } from './text';

/** Every action but the hull tools' (`hull.<op>`, one a tool of HULL_TOOL_LIST), as a list a test can walk. */
export const ACTION_IDS = Object.freeze([
  'file.new', 'file.open', 'file.openInNewWindow', 'file.openFolder', 'file.import', 'file.export', 'file.save', 'file.saveAs',
  'file.shipProperties', 'file.finalize', 'file.saveToLibrary', 'file.bringBackNotes', 'problem.next', 'problem.previous', 'file.close', 'edit.undo', 'edit.redo', 'view.frameAll', 'view.frameSelected', 'view.front', 'view.back',
  'view.right', 'view.left', 'view.top', 'view.bottom', 'view.ortho', 'view.flip', 'nav.orbit', 'nav.pan',
  'nav.zoomIn', 'nav.zoomOut', 'select.click', 'select.add', 'select.behind', 'select.hover', 'mode.toggle',
  'select.points', 'select.edges', 'select.faces', 'select.loop', 'select.loopAdd', 'select.box', 'select.boxRemove', 'select.drag',
  'select.tweak', 'select.all', 'select.none', 'select.invert', 'select.similar', 'select.linked', 'mesh.merge',
  'mesh.delete', 'mesh.dissolve', 'mesh.correctUvs', 'object.delete', 'view.contextMenu', 'object.duplicate',
  'object.duplicateLinked', 'object.mirrorTwin', 'object.unlink', 'transform.move', 'transform.rotate', 'transform.scale',
  'transform.axisX', 'transform.axisY', 'transform.axisZ', 'transform.planeX', 'transform.planeY', 'transform.planeZ', 'transform.typed', 'transform.snap', 'transform.fine', 'transform.confirm',
  'transform.cancel', 'tool.select', 'tool.move', 'tool.rotate', 'tool.scale', 'transform.handle', 'tool.measure',
  'measure.angle', 'tool.annotate', 'tool.eraser', 'add.menu', 'tool.loft', 'loft.drag', 'loft.remove', 'tool.menu',
  'tool.hull', 'tool.cancel', 'tool.apply', 'tool.loopCut', 'tool.pushPull', 'tool.inset', 'tool.bevel', 'help.keys', 'help.connectClaude', 'help.about',
  'help.welcome', 'help.guide', 'help.wiki', 'help.diagnostics', 'help.logFolder',
  'help.buildGuide', 'help.claudePane', 'help.checkUpdates',
  'app.preferences', 'search.menu', 'object.hide', 'object.hideUnselected', 'object.showHidden', 'object.lock',
  'object.unlockAll', 'view.localView', 'mesh.hide', 'mesh.hideUnpicked', 'mesh.showHidden',
  'view.asInGame', 'view.shipState', 'view.form', 'view.wireframe', 'view.xray', 'view.faceOrientation', 'cursor.place', 'view.cursorCenterFrame', 'snap.menu',
  'cursor.toSelected', 'cursor.toOrigin', 'cursor.toGrid', 'selection.toCursor',
  'pivot.median', 'pivot.individual', 'pivot.cursor', 'pivot.active',
  'orientation.global', 'orientation.local', 'orientation.normal',
  'add.box', 'add.wedge', 'add.cylinder', 'add.cone', 'add.sphere', 'add.capsule', 'add.torus', 'add.kitPiece', 'add.prop', 'add.furniture', 'add.asMesh', 'door.make', 'door.editMotion', 'door.play',
  'gear.make', 'gear.editMotion', 'gear.play', 'gear.takeOut', 'gear.putBack', 'gear.addPieces', 'gear.mirror',
  'turret.make', 'turret.edit', 'turret.takeOutBase', 'turret.takeOutGun', 'turret.useAsBase', 'turret.useAsGun',
  'prop.make', 'prop.update', 'prop.dissolve', 'prop.makeLocal', 'prop.revert', 'library.open', 'library.reload', 'library.relocate',
  'object.copy', 'object.paste', 'object.pastePlain', 'object.join', 'object.separateLoose', 'mesh.separate', 'mesh.extrude',
  'repeat.last',
  'mesh.shadeSmooth', 'mesh.shadeFlat', 'mesh.markSharp', 'mesh.clearSharp',
  'mesh.joinFaces', 'mesh.joinFlat', 'object.joinFlat',
  'mesh.showTriangles',
  // What points, lines and areas are (renderer/model/body/body-card.ts).
  'body.runsOn', 'body.corner', 'body.straight', 'body.curved', 'body.soft', 'body.hard', 'body.flat', 'body.oneWay', 'body.smooth', 'body.turnDiagonal',
  // Detail tools (detail-tools.ts).
  'mesh.slide', 'slide.start', 'slide.even', 'slide.flip', 'slide.clamp',
  'snapping.toggle', 'snapping.grid', 'snapping.point', 'snapping.edge', 'snapping.face', 'snapping.closest', 'snapping.pivot',
  'proportional.toggle', 'proportional.connected', 'proportional.menu',
  'proportional.smooth', 'proportional.sphere', 'proportional.root', 'proportional.sharp', 'proportional.linear', 'proportional.constant',
  'transform.reachUp', 'transform.reachDown',
  'tool.knife', 'knife.cut', 'knife.axisX', 'knife.axisY', 'knife.axisZ',
  'history.list', 'select.more', 'select.less', 'view.saveImage', 'view.animateEffects', 'view.pie', 'tab.next', 'tab.previous', 'job.first', 'job.second', 'job.third',
  'view.floorView', 'floor.up', 'floor.down', 'view.heightCut', 'view.clipBox',
  'view.standHere', 'view.walk', 'walk.forward', 'walk.back', 'walk.left', 'walk.right', 'walk.up', 'walk.down', 'walk.fast',
  'walk.keep', 'walk.cancel',
  'view.preview', 'preview.forward', 'preview.back', 'preview.left', 'preview.right', 'preview.run', 'preview.up', 'preview.down', 'preview.jump', 'preview.crouch', 'preview.sit', 'preview.prone', 'preview.keepGoing', 'preview.use',
  'preview.light', 'preview.door', 'preview.lock', 'preview.brighter', 'preview.darker', 'preview.stop', 'preview.cursor', 'preview.hand', 'preview.setting', 'preview.power', 'preview.gear', 'preview.level', 'preview.view', 'preview.body', 'preview.keys', 'preview.again', 'preview.leave', 'preview.leaveHere',
  'preview.crew', 'preview.crewUp', 'preview.crewDown',
  'preview.above', 'preview.viewNearer', 'preview.viewFarther', 'preview.viewAngleDown', 'preview.viewAngleUp', 'preview.hudDimmer', 'preview.hudBrighter', 'preview.chat', 'preview.screen',
  'preview.mission', 'preview.units', 'preview.windowLeft', 'preview.windowRight', 'preview.fight', 'preview.tune', 'preview.fire',
  'preview.helm.pitchUp', 'preview.helm.pitchDown', 'preview.helm.turnLeft', 'preview.helm.turnRight', 'preview.helm.rollLeft', 'preview.helm.rollRight', 'preview.helm.ahead', 'preview.helm.back', 'preview.helm.left', 'preview.helm.right',
  'preview.helm.thrustUp', 'preview.helm.thrustDown', 'preview.helm.brakes', 'preview.helm.brakesAcross', 'preview.helm.allStop', 'preview.helm.throttleUp', 'preview.helm.throttleDown', 'preview.helm.throttleFull', 'preview.helm.throttleFullBack',
  'preview.helm.moorings', 'preview.helm.headlight', 'preview.helm.navigationLights', 'preview.helm.beacons', 'preview.helm.strobes', 'preview.helm.gear', 'preview.helm.drive', 'preview.helm.driveHold', 'preview.helm.plant', 'preview.helm.reference',
  'preview.helm.closeHullDoors', 'preview.helm.hullDoor', 'preview.helm.ftlEngage', 'preview.helm.ftlSelect', 'preview.helm.lookRound', 'preview.helm.getUp',
  'preview.command.headlight', 'preview.command.closeHullDoors', 'preview.command.hullDoor', 'preview.command.camera', 'preview.command.cameraNext', 'preview.command.cameraBefore',
  'preview.command.asCommand', 'preview.command.asEngineer', 'preview.command.asFireControl', 'preview.command.asHelm', 'preview.command.asNavigator', 'preview.command.asSensors', 'preview.command.asShields',
  'preview.panel.scopeUp', 'preview.panel.scopeDown', 'preview.panel.scopeLeft', 'preview.panel.scopeRight', 'preview.panel.scopeTop', 'preview.panel.scopeToTarget',
  'preview.panel.scopeZoomIn', 'preview.panel.scopeZoomOut', 'preview.panel.scopeZoomNormal', 'preview.panel.sensorsPower', 'preview.panel.lockOn', 'preview.panel.unlock',
  'preview.panel.scan', 'preview.panel.bayNext', 'preview.panel.bayBefore', 'preview.panel.bayPowerLeast', 'preview.panel.bayPowerMost', 'preview.panel.bayPowerLess',
  'preview.panel.bayPowerMore', 'preview.panel.fire', 'preview.panel.transporterPower', 'preview.panel.transporterWorld', 'preview.panel.transporterRooms', 'preview.panel.transporterSensors',
  'preview.panel.padsFewer', 'preview.panel.padsMore', 'preview.panel.beamFrom', 'preview.panel.beamTo', 'preview.panel.transporterCenter', 'preview.panel.ftlPower',
  'preview.panel.ftlSetting', 'preview.panel.ftlEngage', 'preview.panel.ftlSelect', 'preview.panel.drive', 'preview.panel.driveHold', 'preview.panel.turnTuneUp',
  'preview.panel.turnTuneDown', 'preview.panel.turnTuneLeft', 'preview.panel.turnTuneRight', 'preview.panel.turnTuneHold', 'preview.panel.accelerationTuneLeft', 'preview.panel.accelerationTuneRight',
  'preview.panel.accelerationTuneHold', 'preview.panel.plant', 'preview.panel.plantTuneUp', 'preview.panel.plantTuneDown', 'preview.panel.plantTuneHold', 'preview.panel.shieldsPower',
  'preview.panel.shieldsBalance', 'preview.panel.supplier1', 'preview.panel.supplier2', 'preview.panel.supplier3', 'preview.panel.supplier4', 'preview.panel.supplier5',
  'preview.panel.supplier6', 'preview.panel.supplier7', 'preview.panel.supplier8', 'preview.panel.consumer1', 'preview.panel.consumer2', 'preview.panel.consumer3',
  'preview.panel.consumer4', 'preview.panel.consumer5', 'preview.panel.consumer6', 'preview.panel.consumer7', 'preview.panel.consumer8', 'preview.panel.antidote',
  'preview.panel.antitoxin', 'preview.panel.decontaminate', 'preview.panel.defibrillate', 'preview.panel.bandage', 'preview.panel.surgery', 'preview.panel.physicalTherapy',
  'preview.panel.conditionBefore', 'preview.panel.conditionNext',
  'preview.panel.chartNeighbors', 'preview.panel.chartNames', 'preview.panel.chartRings', 'preview.panel.chartWormholes', 'preview.panel.chartLeft', 'preview.panel.chartRight',
  'preview.panel.chartUp', 'preview.panel.chartDown', 'preview.panel.chartCenter', 'preview.panel.chartToShip', 'preview.panel.chartZoomIn', 'preview.panel.chartZoomOut',
  'uv.editor', 'uv.unwrapMenu', 'uv.pin', 'uv.unpin', 'uv.pack', 'uv.stitch', 'uv.weldMenu', 'uv.align', 'uv.snapMenu', 'uv.pickIsland',
  'uv.modeCorners', 'uv.modeEdges', 'uv.modeIslands', 'uv.flip', 'uv.rotate90', 'uv.pan', 'mesh.seamMenu',
  'uv.saveLayout', 'paint.viewSource', 'paint.viewGame', 'paint.commitNow', 'paint.startLayers', 'paint.addLayer', 'paint.addFillLayer', 'paint.addImageLayer',
  'paint.duplicateLayer', 'paint.deleteLayer', 'paint.layerUp', 'paint.layerDown',
  'sheet.newTrim', 'sheet.newScreen', 'sheet.newText', 'sheet.mapStrip', 'sheet.trimPicture', 'sheet.mapBest', 'sheet.tryAnother', 'sheet.pickRun',
  'view.gameParts',
  'surface.mark', 'surface.lines', 'surface.linesFromEdges', 'surface.makeLens', 'surface.selectBy',
  'object.group', 'object.ungroup', 'select.panelLines', 'object.detachLines', 'object.attachLines', 'select.inside',
  'interior.block', 'interior.outline', 'interior.useShape', 'interior.markEntrance', 'interior.door', 'interior.opening', 'interior.window',
  'interior.platformBox', 'interior.platformCorners', 'interior.wholeFloor', 'interior.behind',
  'interior.corridor', 'interior.steps', 'interior.lift', 'interior.joinRooms', 'interior.mergeRooms', 'interior.splitRoom', 'interior.tryShip',
  'interior.viewFromFloor', 'interior.bakeLight', 'interior.clearLight', 'interior.deleteRoom', 'interior.layPaths', 'interior.route', 'interior.snap',
  'interior.saveRoom', 'interior.revertRoom', 'interior.keepTurn',
  'interior.putOnFloor', 'interior.putOnWall', 'interior.hang', 'interior.row', 'interior.ring', 'interior.mirror', 'interior.align', 'interior.space', 'interior.finishInSurface',
] as const);

/** An action of ACTION_IDS (the hull tools' own actions left out): TEXT.actions has a label for each. */
export type ListedActionId = (typeof ACTION_IDS)[number];
export type ActionId = ListedActionId | `hull.${HullToolOp}`;

/**
 * Where a binding is live. `window`: everywhere in the window, under the two modes. `object` and `edit`: the view's
 * mode, over `window` (a mode's binding and a window's on one chord clash). `loft` (the pointer over a loft ring),
 * `transform` (a move, turn or resize running), `toolMenu` (the Shift+Space menu open), `walk` (walk navigation
 * running) and `preview` (the ship running in Preview) are layers above the rest: while one is live its keys come first, so they never clash with what is under them.
 * `uv` (the pointer over the Surface tab's UV editor, Surface B) is one too, over the window's: the editor's own keys
 * and the window's G, R, S, A, Alt+A and B, which it runs on its own pick. `knife` (the knife open) lies over edit mode's and the window's as well. A station's (StationContext) are Preview's while one sits
 * at that kind of station with the cursor taken: their keys go before `preview`'s, as the station's go before the person's in the game.
 */
export type KeyContext = 'window' | 'object' | 'edit' | 'loft' | 'transform' | 'toolMenu' | 'walk' | 'preview' | StationContext | 'uv' | 'knife';

/** Preview's layers at a station, by the names the core has for the kinds of station (PreviewPanelKind). */
export type StationContext = 'helm' | 'command' | 'navigation' | 'engineer' | 'fireControl' | 'sensors' | 'shields' | 'surgery' | 'transporter' | 'power';
export const STATION_CONTEXTS: readonly StationContext[] = ['helm', 'command', 'navigation', 'engineer', 'fireControl', 'sensors', 'shields', 'surgery', 'transporter', 'power'];

/** Whether `c` is Preview's own layer or a station's in it. */
export const ofPreview = (c: KeyContext): boolean => c === 'preview' || (STATION_CONTEXTS as readonly KeyContext[]).includes(c);

/**
 * One key or mouse press: a KeyboardEvent code (`KeyS`, `Numpad1`, `F1`), a mouse button (`Mouse0` to `Mouse4`) or a
 * wheel direction (`WheelUp`, `WheelDown`), with the Ctrl, Shift and Alt it needs. `gesture` tells a button's click
 * from its drag and its double click (two presses within 400 ms and 4 px: mouse-map.ts DoublePress). Ctrl is Cmd on a
 * Mac (ctrlHeld).
 */
export interface Chord {
  readonly code: string;
  readonly ctrl?: boolean;
  readonly shift?: boolean;
  readonly alt?: boolean;
  readonly gesture?: 'click' | 'drag' | 'double';
}

export interface Binding {
  readonly action: ActionId;
  /** Its F1 group, an id: the heading shown is TEXT.keyGroups[group]. */
  readonly group: 'File' | 'Edit' | 'View' | 'Preview' | 'Selection' | 'Edit mode' | 'Transform' | 'Interior' | 'UV editor' | 'Layers' | 'Help';
  readonly context: KeyContext;
  /** The way to it without a key ("Object › Delete", "Measure on the tool shelf"); left out when the chords are the only way (mouse gestures). */
  readonly way?: string;
  /** What it does, for the F1 list and tooltips. A bindable key it names is written `{key:<action>}` (withKeys). */
  readonly what: string;
  readonly chords: readonly Chord[];
  /** Why it can't be rebound; left out when it can. */
  readonly fixed?: string;
  /** What the row can be bound to: keys, mouse buttons, or keys and a wheel direction (the zoom rows). */
  readonly input: 'key' | 'button' | 'keyOrWheel';
  /** Matches with any Ctrl, Shift or Alt held (a transform's confirm and cancel, as today). */
  readonly anyModifiers?: true;
  /** Its short name where that isn't its action's (TEXT.actions): Preview's Modern keys do other things together. */
  readonly label?: string;
  /** Preview's: these are the user's own keys, which go before the defaults of either set. */
  readonly usersOwn?: true;
}

/** The user's change to one binding: the chords it has now in place of its own. Kept in settings.json. */
export interface KeyOverride {
  readonly action: string;
  readonly context: KeyContext;
  readonly chords: readonly Chord[];
}

/** A chord list of plain keys, one chord a code. */
const keys = (...codes: string[]): Chord[] => codes.map((code) => ({ code }));
/** A chord list of keys, each with the same modifiers. */
const withMods = (m: { ctrl?: true; shift?: true; alt?: true }, ...codes: string[]): Chord[] => codes.map((code) => ({ code, ...m }));

const DIGITS = [...Array.from({ length: 10 }, (_, i) => `Digit${i}`), ...Array.from({ length: 10 }, (_, i) => `Numpad${i}`)];
/** The digit on key `code`, above the letters or on the numpad; null for any other key. */
export const digitOf = (code: string): number | null => (DIGITS.includes(code) ? DIGITS.indexOf(code) % 10 : null);

/** Fallback NPC-interact key codes accepted in Preview when no stock prompt blocks interaction. */
const PREVIEW_NPC_FALLBACK_CODES: ReadonlySet<string> = new Set(['KeyB', 'KeyN', 'F6']);
/** Whether `code` is one of Preview's fallback NPC-interact keys. */
export const isPreviewNpcFallbackKey = (code: string): boolean => PREVIEW_NPC_FALLBACK_CODES.has(code);

/**
 * The keys of the panels at the other stations (the constructors' tables of atom/parts/dpstation{sensor,weapon,transporter,engineer,shield,power,surgery}.cpp, OpenShoresMain@063e763 src/lib).
 * Each is named after the control the core presses (PreviewPanelKey), so `preview.panel.<name>`. Which go on while held is the core's to say (PREVIEW_KEYS_REPEAT).
 */
type PanelKey = Extract<ActionId, `preview.panel.${string}`> extends `preview.panel.${infer N}` ? N : never;
const panelRows = (context: StationContext, rows: readonly (readonly [PanelKey, Chord[]])[]): Omit<Binding, 'way' | 'what'>[] =>
  rows.map(([name, chords]) => ({ action: `preview.panel.${name}`, group: 'Preview', context, chords, input: 'key' }));
/** The three scopes turn and zoom their view by the same keys. */
const SCOPE_KEYS: readonly (readonly [PanelKey, Chord[]])[] = [
  ['scopeUp', keys('KeyW')], ['scopeDown', keys('KeyS')], ['scopeLeft', keys('KeyA')], ['scopeRight', keys('KeyD')], ['scopeTop', keys('KeyX')], ['scopeToTarget', keys('KeyQ')], ['scopeZoomIn', keys('PageUp')], ['scopeZoomOut', keys('PageDown')], ['scopeZoomNormal', keys('Home')],
];

/**
 * The keymap. Named views follow core's VIEW_NAMES: front looks at the bow, right at the starboard side, top down on
 * the ship from above with the bow up; Ctrl gives the opposite side, as in Blender.
 * The number keys above the letters do the same as the numpad in object mode (Blender's Emulate Numpad). In edit
 * mode 1, 2 and 3 pick points, edges or faces instead, as Blender's do, and the numpad keeps the views; 7, 5 and 9 are
 * views in both modes. While a transform runs the same keys type values. Front and right have two bindings each, the
 * window's numpad first, so the menu shows the numpad key and F1 lists both.
 * Every numpad key has a twin off the numpad, for keyboards without one: / for local view, Ctrl+= and Ctrl+- for
 * Select More and Less, and in edit mode, where 1 and 3 pick, the view pie on ` (Blender's View pie) for the views.
 * The rows here have no words: each one's way and what are TEXT.keymap[action] (shared/text.ts), added in KEYMAP.
 */
const ROWS: readonly Omit<Binding, 'way' | 'what'>[] = [
  // File
  { action: 'file.new', group: 'File', context: 'window', chords: withMods({ ctrl: true }, 'KeyN'), input: 'key' },
  { action: 'file.open', group: 'File', context: 'window', chords: withMods({ ctrl: true }, 'KeyO'), input: 'key' },
  { action: 'file.openInNewWindow', group: 'File', context: 'window', chords: [], fixed: TEXT.keys.fixed.projectList, input: 'button' },
  { action: 'file.openFolder', group: 'File', context: 'window', chords: withMods({ ctrl: true, shift: true }, 'KeyO'), input: 'key' },
  { action: 'file.import', group: 'File', context: 'window', chords: [], input: 'key' },
  { action: 'file.export', group: 'File', context: 'window', chords: [], input: 'key' },
  // File › Prop Library › Open Prop Library: no default key; the menu and F3 reach it, from any tab.
  { action: 'library.open', group: 'File', context: 'window', chords: [], input: 'key' },
  // File › Prop Library › Reload Library and Relocate Library…: no default key either.
  { action: 'library.reload', group: 'File', context: 'window', chords: [], input: 'key' },
  { action: 'library.relocate', group: 'File', context: 'window', chords: [], input: 'key' },
  { action: 'file.save', group: 'File', context: 'window', chords: withMods({ ctrl: true }, 'KeyS'), input: 'key' },
  { action: 'file.saveAs', group: 'File', context: 'window', chords: withMods({ ctrl: true, shift: true }, 'KeyS'), input: 'key' },
  // File › Ship Properties: no default key; the menu and F3 reach it, from any tab.
  { action: 'file.shipProperties', group: 'File', context: 'window', chords: [], input: 'key' },
  // Finalize and Save to Library: no default key; the menu, F3 and the Launch tab's buttons reach them, from any tab.
  { action: 'file.finalize', group: 'File', context: 'window', chords: [], input: 'key' },
  { action: 'file.saveToLibrary', group: 'File', context: 'window', chords: [], input: 'key' },
  { action: 'file.bringBackNotes', group: 'File', context: 'window', chords: [], input: 'key' },
  // From problem to problem on any tab, on the keys code editors use for it (Visual Studio Code's Go to Next Problem).
  { action: 'problem.next', group: 'File', context: 'window', chords: keys('F8'), input: 'key' },
  { action: 'problem.previous', group: 'File', context: 'window', chords: withMods({ shift: true }, 'F8'), input: 'key' },
  { action: 'file.close', group: 'File', context: 'window', chords: withMods({ ctrl: true }, 'KeyW'), input: 'key' },
  // The design tabs, as a browser's: Ctrl+Tab and Ctrl+Shift+Tab, with Ctrl+Page Down and Ctrl+Page Up beside them for one hand, wrapping at the ends. Main takes them (keyForMain).
  { action: 'tab.next', group: 'File', context: 'window', chords: withMods({ ctrl: true }, 'Tab', 'PageDown'), input: 'key' },
  { action: 'tab.previous', group: 'File', context: 'window', chords: [...withMods({ ctrl: true, shift: true }, 'Tab'), ...withMods({ ctrl: true }, 'PageUp')], input: 'key' },
  // Edit
  { action: 'edit.undo', group: 'Edit', context: 'window', chords: withMods({ ctrl: true }, 'KeyZ'), input: 'key' },
  { action: 'edit.redo', group: 'Edit', context: 'window', chords: [...withMods({ ctrl: true, shift: true }, 'KeyZ'), ...withMods({ ctrl: true }, 'KeyY')], input: 'key' },
  // Blender's Repeat Last. Its id has no edit. prefix (runsFromField), so Shift+R in a text field types R.
  { action: 'repeat.last', group: 'Edit', context: 'window', chords: withMods({ shift: true }, 'KeyR'), input: 'key' },
  // Blender's Edit › Undo History: no key of its own, as in Blender.
  { action: 'history.list', group: 'Edit', context: 'window', chords: [], input: 'key' },
  // Blender's Copy and Paste Objects, through the app clipboard every window reads (main/app-clipboard.ts). Object mode's,
  // so a text field, which asks the window's keys only, keeps its own Ctrl+C and Ctrl+V.
  { action: 'object.copy', group: 'Edit', context: 'object', chords: withMods({ ctrl: true }, 'KeyC'), input: 'key' },
  { action: 'object.paste', group: 'Edit', context: 'object', chords: withMods({ ctrl: true }, 'KeyV'), input: 'key' },
  // Paste with no link to the prop library: the clip's props come as plain parts.
  { action: 'object.pastePlain', group: 'Edit', context: 'object', chords: withMods({ ctrl: true, shift: true }, 'KeyV'), input: 'key' },
  // Blender's Menu Search (F3): every action of the mode by name or key, grayed with the reason when it can't run now.
  { action: 'search.menu', group: 'Edit', context: 'window', chords: keys('F3'), input: 'key' },
  // Blender's Add menu, in the Model workspace: the shapes, the loft and a kit piece (shared/add-menu.ts ADD_ENTRIES).
  { action: 'add.menu', group: 'Edit', context: 'object', chords: withMods({ shift: true }, 'KeyA'), input: 'key' },
  // Its entries, each from Shift+A or Add in the menu bar; no key of their own, as in Blender.
  ...(['box', 'wedge', 'cylinder', 'cone', 'sphere', 'capsule', 'torus', 'kitPiece', 'prop', 'furniture', 'asMesh'] as const).map((k): Omit<Binding, 'way' | 'what'> => ({ action: `add.${k}`, group: 'Edit', context: 'object', chords: [], input: 'key' })),
  // Door › Make Door from Selection: no default key; the Door menu and F3 reach it.
  { action: 'door.make', group: 'Edit', context: 'object', chords: [], input: 'key' },
  // Door › Edit Motion…: no default key; the Door menu, F3 and the door rows' Edit Motion… button reach it.
  { action: 'door.editMotion', group: 'Edit', context: 'object', chords: [], input: 'key' },
  // Door › Play Door: no default key either; the door rows' Play button runs it too.
  { action: 'door.play', group: 'Edit', context: 'object', chords: [], input: 'key' },
  // The Gear menu's: no default keys; the menu, F3, the gear rows and the gear panel reach them.
  ...(['make', 'editMotion', 'play', 'takeOut', 'putBack', 'addPieces', 'mirror'] as const).map((k): Omit<Binding, 'way' | 'what'> => ({ action: `gear.${k}`, group: 'Edit', context: 'object', chords: [], input: 'key' })),
  // The Turret menu's: no default keys either; the menu, F3 and the turret panel reach them.
  ...(['make', 'edit', 'takeOutBase', 'takeOutGun', 'useAsBase', 'useAsGun'] as const).map((k): Omit<Binding, 'way' | 'what'> => ({ action: `turret.${k}`, group: 'Edit', context: 'object', chords: [], input: 'key' })),
  // Object › Prop in the prop library: no default keys; the menu and F3 reach them.
  { action: 'prop.make', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'prop.update', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'prop.dissolve', group: 'Edit', context: 'object', chords: [], input: 'key' },
  // Object › Prop on placed props: no default keys either; the menu and F3 reach them.
  { action: 'prop.makeLocal', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'prop.revert', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'tool.loft', group: 'Edit', context: 'toolMenu', chords: keys('KeyL'), input: 'key' },
  { action: 'loft.drag', group: 'Edit', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  // Blender's X and Delete in object mode, and Object › Delete. Core refuses a part another part names.
  { action: 'object.delete', group: 'Edit', context: 'object', chords: keys('KeyX', 'Delete'), input: 'key' },
  // Blender's Shift+D and Alt+D in object mode: the copies follow the pointer at once, as a G does, and are put down by a
  // click. Esc or a right click makes no copies, where Blender leaves them on top of the parts: a cancelled move adds
  // no step here. Unlink is Blender's Make Single User. The right click there is a running transform's own cancel by
  // the mouse (transform.cancel's way), which stays fixed, so the words name it outright (plan E1 Task 3's decision).
  { action: 'object.duplicate', group: 'Edit', context: 'object', chords: withMods({ shift: true }, 'KeyD'), input: 'key' },
  { action: 'object.duplicateLinked', group: 'Edit', context: 'object', chords: withMods({ alt: true }, 'KeyD'), input: 'key' },
  { action: 'object.mirrorTwin', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'object.unlink', group: 'Edit', context: 'object', chords: [], input: 'key' },
  // Blender's Join (Ctrl+J) into the active part, Separate by Loose Parts in object mode and Separate (P) in edit mode,
  // whose menu offers Selection and By Loose Parts. Hull and Mesh parts only (renderer/model/join-separate.ts).
  { action: 'object.join', group: 'Edit', context: 'object', chords: withMods({ ctrl: true }, 'KeyJ'), input: 'key' },
  // Ctrl+G or Shift+G to group and Ctrl+Shift+G to ungroup; the panel lines' actions are in the Object menu and F3 alone.
  { action: 'object.group', group: 'Edit', context: 'object', chords: [...withMods({ ctrl: true }, 'KeyG'), ...withMods({ shift: true }, 'KeyG')], input: 'key' },
  { action: 'object.ungroup', group: 'Edit', context: 'object', chords: withMods({ ctrl: true, shift: true }, 'KeyG'), input: 'key' },
  { action: 'object.detachLines', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'object.attachLines', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'object.separateLoose', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'object.joinFlat', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'mesh.separate', group: 'Edit', context: 'edit', chords: keys('KeyP'), input: 'key' },
  // Blender's Object › Show/Hide (H, Shift+H, Alt+H), on the game's own hide flag; then Drydock's lock on its lock flag,
  // which keeps a part drawn and snappable but out of clicks and boxes (Blender has no lock in that menu).
  { action: 'object.hide', group: 'Edit', context: 'object', chords: keys('KeyH'), input: 'key' },
  { action: 'object.hideUnselected', group: 'Edit', context: 'object', chords: withMods({ shift: true }, 'KeyH'), input: 'key' },
  { action: 'object.showHidden', group: 'Edit', context: 'object', chords: withMods({ alt: true }, 'KeyH'), input: 'key' },
  { action: 'object.lock', group: 'Edit', context: 'object', chords: [], input: 'key' },
  { action: 'object.unlockAll', group: 'Edit', context: 'object', chords: [], input: 'key' },
  // The hull tools (shared/hull-tool-list.ts), each opened by its shelf button, Shift+Space or the menus; hull.<op> opens one.
  // The menus' keys come after a colon or in brackets, so an unbound one reads "(no key)", never "in no key" (plan E1 Task 5).
  { action: 'tool.hull', group: 'Edit', context: 'window', chords: [], input: 'key' },
  // A tool's Esc, as Blender's modal maps keep it: rebindable (controller ruling), unlike a field's or a floating menu's.
  { action: 'tool.cancel', group: 'Edit', context: 'window', chords: keys('Escape'), input: 'key' },
  // Enter applies an open hull tool, as it cuts with the knife (whose own layer goes before this one).
  { action: 'tool.apply', group: 'Edit', context: 'window', chords: keys('Enter', 'NumpadEnter'), input: 'key' },
  // Over a loft ring, X or Delete take its cross-section out; while the loft is open they never reach object.delete.
  { action: 'loft.remove', group: 'Edit', context: 'loft', chords: keys('KeyX', 'Delete'), input: 'key' },
  // View
  { action: 'view.frameAll', group: 'View', context: 'window', chords: keys('Home'), input: 'key' },
  { action: 'view.frameSelected', group: 'View', context: 'window', chords: keys('Period', 'NumpadDecimal'), input: 'key' },
  // Blender's Local View: view state only, never saved and never an undo step. / is its key without a numpad.
  { action: 'view.localView', group: 'View', context: 'window', chords: keys('NumpadDivide', 'Slash'), input: 'key' },
  // The display modes, Blender's keys: view state only, and they run mid-drag (the drawing changes, the drag goes on).
  { action: 'view.asInGame', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'view.shipState', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'view.form', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'view.wireframe', group: 'View', context: 'window', chords: withMods({ shift: true }, 'KeyZ'), input: 'key' },
  { action: 'view.xray', group: 'View', context: 'window', chords: withMods({ alt: true }, 'KeyZ'), input: 'key' },
  { action: 'view.faceOrientation', group: 'View', context: 'window', chords: [], input: 'key' },
  // The cuts: view state only, per tab. Page Up and Down go from floor to floor; Alt+B is Blender's clipping region.
  { action: 'view.floorView', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'floor.up', group: 'View', context: 'window', chords: keys('PageUp'), input: 'key' },
  { action: 'floor.down', group: 'View', context: 'window', chords: keys('PageDown'), input: 'key' },
  { action: 'view.heightCut', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'view.clipBox', group: 'View', context: 'window', chords: withMods({ alt: true }, 'KeyB'), input: 'key' },
  // The camera moves: Stand here (Alt+double-click a floor, or View › Stand Here and a click) and Blender's Walk
  // Navigation on Shift+` (not the numpad). View state only, per tab.
  { action: 'view.standHere', group: 'View', context: 'object', chords: [{ code: 'Mouse0', alt: true, gesture: 'double' }], input: 'button' },
  { action: 'view.walk', group: 'View', context: 'window', chords: withMods({ shift: true }, 'Backquote'), input: 'key' },
  // While a walk runs its keys are a layer of their own, held rather than pressed (view/walk.ts): any Ctrl, Shift or Alt
  // may be held with them, so Shift with W walks faster. A left click keeps the view and a right click goes back, as
  // in Blender and as a transform's confirm and cancel: those buttons are fixed behavior, named in the rows' ways, and
  // the keys stay rebindable.
  ...([['forward', 'KeyW'], ['back', 'KeyS'], ['left', 'KeyA'], ['right', 'KeyD'], ['up', 'KeyE'], ['down', 'KeyQ']] as const).map(
    ([a, code]): Omit<Binding, 'way' | 'what'> => ({ action: `walk.${a}`, group: 'View', context: 'walk', chords: keys(code), input: 'key', anyModifiers: true }),
  ),
  { action: 'walk.fast', group: 'View', context: 'walk', chords: keys('ShiftLeft', 'ShiftRight'), input: 'key', anyModifiers: true },
  { action: 'walk.keep', group: 'View', context: 'walk', chords: keys('Enter', 'NumpadEnter'), input: 'key', anyModifiers: true },
  { action: 'walk.cancel', group: 'View', context: 'walk', chords: keys('Escape'), input: 'key', anyModifiers: true },
  // Preview: F5 runs the ship, as it runs the program in most editors. While it runs, its keys are a layer of their own. They are
  // the game's own default keys (OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:100-300, :367-402), with any modifier
  // held but where the game tells two apart by Shift. The last ones are Drydock's.
  ...(['first', 'second', 'third'] as const).map((n, i): Omit<Binding, 'way' | 'what'> => ({ action: `job.${n}`, group: 'View', context: 'window', chords: withMods({ alt: true }, `Digit${i + 1}`), input: 'key' })),
  { action: 'view.preview', group: 'View', context: 'window', chords: keys('F5'), input: 'key' },
  { action: 'preview.forward', group: 'Preview', context: 'preview', chords: keys('KeyW'), input: 'key', anyModifiers: true },
  { action: 'preview.back', group: 'Preview', context: 'preview', chords: keys('KeyS'), input: 'key', anyModifiers: true },
  { action: 'preview.left', group: 'Preview', context: 'preview', chords: keys('KeyA'), input: 'key', anyModifiers: true },
  { action: 'preview.right', group: 'Preview', context: 'preview', chords: keys('KeyD'), input: 'key', anyModifiers: true },
  { action: 'preview.run', group: 'Preview', context: 'preview', chords: keys('ShiftLeft', 'ShiftRight'), input: 'key', anyModifiers: true },
  { action: 'preview.up', group: 'Preview', context: 'preview', chords: keys('KeyC'), input: 'key', anyModifiers: true },
  { action: 'preview.down', group: 'Preview', context: 'preview', chords: keys('KeyZ'), input: 'key', anyModifiers: true },
  { action: 'preview.jump', group: 'Preview', context: 'preview', chords: keys('Space'), input: 'key', anyModifiers: true },
  { action: 'preview.crouch', group: 'Preview', context: 'preview', chords: keys('CapsLock'), input: 'key', anyModifiers: true },
  { action: 'preview.sit', group: 'Preview', context: 'preview', chords: withMods({ shift: true }, 'KeyS'), input: 'key' },
  { action: 'preview.prone', group: 'Preview', context: 'preview', chords: keys('KeyX'), input: 'key', anyModifiers: true },
  { action: 'preview.keepGoing', group: 'Preview', context: 'preview', chords: keys('KeyQ'), input: 'key', anyModifiers: true },
  { action: 'preview.use', group: 'Preview', context: 'preview', chords: keys('KeyE'), input: 'key', anyModifiers: true },
  { action: 'preview.light', group: 'Preview', context: 'preview', chords: keys('KeyU'), input: 'key', anyModifiers: true },
  { action: 'preview.door', group: 'Preview', context: 'preview', chords: keys('KeyO'), input: 'key' },
  { action: 'preview.lock', group: 'Preview', context: 'preview', chords: withMods({ shift: true }, 'KeyO'), input: 'key' },
  { action: 'preview.brighter', group: 'Preview', context: 'preview', chords: withMods({ shift: true }, 'KeyL'), input: 'key' },
  { action: 'preview.darker', group: 'Preview', context: 'preview', chords: withMods({ shift: true }, 'KeyK'), input: 'key' },
  { action: 'preview.stop', group: 'Preview', context: 'preview', chords: keys(...DIGITS), fixed: TEXT.keys.fixed.liftStop, input: 'key' },
  { action: 'preview.cursor', group: 'Preview', context: 'preview', chords: keys('Enter'), input: 'key' },
  { action: 'preview.hand', group: 'Preview', context: 'preview', chords: keys('ControlLeft', 'ControlRight'), input: 'key', anyModifiers: true },
  { action: 'preview.setting', group: 'Preview', context: 'preview', chords: keys('KeyG'), input: 'key', anyModifiers: true },
  { action: 'preview.power', group: 'Preview', context: 'preview', chords: keys('KeyP'), input: 'key', anyModifiers: true },
  // The game has it at the helm alone, on N (OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:300), which is Preview's key for the set of keys. Nothing of one who walks is on I, in either set.
  { action: 'preview.gear', group: 'Preview', context: 'preview', chords: keys('KeyI'), input: 'key', anyModifiers: true },
  { action: 'preview.level', group: 'Preview', context: 'preview', chords: keys('KeyR'), input: 'key', anyModifiers: true },
  { action: 'preview.view', group: 'Preview', context: 'preview', chords: [...withMods({ shift: true }, 'Backspace'), ...keys('KeyV')], input: 'key' },
  { action: 'preview.body', group: 'Preview', context: 'preview', chords: keys('KeyB'), input: 'key', anyModifiers: true },
  { action: 'preview.keys', group: 'Preview', context: 'preview', chords: keys('KeyN'), input: 'key', anyModifiers: true },
  { action: 'preview.again', group: 'Preview', context: 'preview', chords: withMods({ shift: true }, 'F5'), input: 'key' },
  { action: 'preview.leave', group: 'Preview', context: 'preview', chords: keys('F5', 'Escape'), input: 'key', anyModifiers: true },
  { action: 'preview.leaveHere', group: 'Preview', context: 'preview', chords: [...withMods({ shift: true }, 'Enter'), ...keys('NumpadEnter')], input: 'key' },
  // The crew list. Its key is one the game gives neither a person, in either set, nor any station (atom/parts/dpstation*.cpp, dpconsole.cpp; every letter is
  // taken somewhere, and Tab opens a console in the designer's view). Up, Down and, above, Enter are the list's only while it is open: the game has thrust on
  // Up and Down at the helm (dpstationhelm.cpp:83-86), so with the list closed they go on to the run. No modifier on F4: Alt+F4 stays the window's.
  { action: 'preview.crew', group: 'Preview', context: 'preview', chords: keys('F4'), input: 'key' },
  { action: 'preview.crewUp', group: 'Preview', context: 'preview', chords: keys('ArrowUp'), input: 'key', anyModifiers: true },
  { action: 'preview.crewDown', group: 'Preview', context: 'preview', chords: keys('ArrowDown'), input: 'key', anyModifiers: true },
  // The view from above, how far off and how high each view is, and the screen: the game's view keys (s_ViewDefaults, OpenShoresMain@063e763
  // src/lib/designer/core/audesignerview.cpp:328-407). A station's own key goes before them, as in the game (Backspace at the sensors).
  { action: 'preview.above', group: 'Preview', context: 'preview', chords: keys('Backspace'), input: 'key' },
  { action: 'preview.viewNearer', group: 'Preview', context: 'preview', chords: keys('BracketLeft'), input: 'key' },
  { action: 'preview.viewFarther', group: 'Preview', context: 'preview', chords: keys('BracketRight'), input: 'key' },
  { action: 'preview.viewAngleDown', group: 'Preview', context: 'preview', chords: withMods({ ctrl: true }, 'BracketLeft'), input: 'key' },
  { action: 'preview.viewAngleUp', group: 'Preview', context: 'preview', chords: withMods({ ctrl: true }, 'BracketRight'), input: 'key' },
  { action: 'preview.hudDimmer', group: 'Preview', context: 'preview', chords: keys('Comma'), input: 'key' },
  { action: 'preview.hudBrighter', group: 'Preview', context: 'preview', chords: keys('Period'), input: 'key' },
  // The game's Screen Message Intensity (CI_MessageIntensity, :343-348 there), which goes through four strengths; here on and off.
  { action: 'preview.chat', group: 'Preview', context: 'preview', chords: keys('Slash'), input: 'key' },
  // F7 is Drydock's own: the browser takes Esc with any modifier while it holds the pointer.
  { action: 'preview.screen', group: 'Preview', context: 'preview', chords: [...withMods({ shift: true }, 'Escape'), ...keys('F7')], input: 'key' },
  // The windows of orders. F9 is the game's Spacecraft window; F2 is its mail, which Preview has not. Shift+F3 is its Unit Orders
  // (OpenShoresMain@063e763 src/lib/client/gameplay/auunitorders.cpp). While one is open, the crew list's arrows, these two and Enter are the window's.
  { action: 'preview.mission', group: 'Preview', context: 'preview', chords: keys('F9', 'F2'), input: 'key' },
  { action: 'preview.units', group: 'Preview', context: 'preview', chords: withMods({ shift: true }, 'F3'), input: 'key' },
  { action: 'preview.windowLeft', group: 'Preview', context: 'preview', chords: keys('ArrowLeft'), input: 'key', anyModifiers: true },
  { action: 'preview.windowRight', group: 'Preview', context: 'preview', chords: keys('ArrowRight'), input: 'key', anyModifiers: true },
  // The fight panel is Drydock's own, on a key that neither a person nor a station has. A turret's trigger is the game's Fire Weapon: F and the left button in its
  // Classic set; in Modern F uses the item in hand and the button alone fires (CI_FireItem, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:209-212, :385-389).
  // The button is read by preview-mode.ts, like the middle one.
  { action: 'preview.fight', group: 'Preview', context: 'preview', chords: keys('F6'), input: 'key' },
  // Tune is Drydock's own as well, on another function key that neither a person nor a station has.
  { action: 'preview.tune', group: 'Preview', context: 'preview', chords: keys('F8'), input: 'key' },
  { action: 'preview.fire', group: 'Preview', context: 'preview', chords: keys('KeyF'), input: 'key', anyModifiers: true },
  // At the helm and at a command seat, the game's keys for those stations (s_PilotConsoleDefaults, OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:41-262;
  // s_CommandConsoleDefaults, dpstationempty.cpp:25-57). What has no chord here has one in the Modern set alone.
  { action: 'preview.helm.pitchUp', group: 'Preview', context: 'helm', chords: keys('KeyW'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.pitchDown', group: 'Preview', context: 'helm', chords: keys('KeyS'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.turnLeft', group: 'Preview', context: 'helm', chords: keys('KeyA'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.turnRight', group: 'Preview', context: 'helm', chords: keys('KeyD'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.rollLeft', group: 'Preview', context: 'helm', chords: keys('KeyZ'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.rollRight', group: 'Preview', context: 'helm', chords: keys('KeyC'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.ahead', group: 'Preview', context: 'helm', chords: [], input: 'key' },
  { action: 'preview.helm.back', group: 'Preview', context: 'helm', chords: [], input: 'key' },
  { action: 'preview.helm.left', group: 'Preview', context: 'helm', chords: keys('ArrowLeft'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.right', group: 'Preview', context: 'helm', chords: keys('ArrowRight'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.thrustUp', group: 'Preview', context: 'helm', chords: keys('ArrowUp'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.thrustDown', group: 'Preview', context: 'helm', chords: keys('ArrowDown'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.brakes', group: 'Preview', context: 'helm', chords: keys('Space'), input: 'key', anyModifiers: true },
  { action: 'preview.helm.brakesAcross', group: 'Preview', context: 'helm', chords: keys('KeyQ'), input: 'key' },
  { action: 'preview.helm.allStop', group: 'Preview', context: 'helm', chords: keys('Delete'), input: 'key' },
  { action: 'preview.helm.throttleUp', group: 'Preview', context: 'helm', chords: keys('PageUp'), input: 'key' },
  { action: 'preview.helm.throttleDown', group: 'Preview', context: 'helm', chords: keys('PageDown'), input: 'key' },
  { action: 'preview.helm.throttleFull', group: 'Preview', context: 'helm', chords: withMods({ shift: true }, 'PageUp'), input: 'key' },
  { action: 'preview.helm.throttleFullBack', group: 'Preview', context: 'helm', chords: withMods({ shift: true }, 'PageDown'), input: 'key' },
  { action: 'preview.helm.moorings', group: 'Preview', context: 'helm', chords: keys('KeyO'), input: 'key' },
  { action: 'preview.helm.headlight', group: 'Preview', context: 'helm', chords: keys('KeyL'), input: 'key' },
  { action: 'preview.helm.navigationLights', group: 'Preview', context: 'helm', chords: withMods({ shift: true }, 'KeyN'), input: 'key' },
  { action: 'preview.helm.beacons', group: 'Preview', context: 'helm', chords: withMods({ shift: true }, 'KeyB'), input: 'key' },
  { action: 'preview.helm.strobes', group: 'Preview', context: 'helm', chords: withMods({ shift: true }, 'KeyS'), input: 'key' },
  { action: 'preview.helm.gear', group: 'Preview', context: 'helm', chords: withMods({ shift: true }, 'KeyG'), input: 'key' },
  { action: 'preview.helm.drive', group: 'Preview', context: 'helm', chords: keys('KeyG'), input: 'key' },
  { action: 'preview.helm.driveHold', group: 'Preview', context: 'helm', chords: keys('KeyH'), input: 'key' },
  { action: 'preview.helm.plant', group: 'Preview', context: 'helm', chords: keys('KeyP'), input: 'key' },
  { action: 'preview.helm.reference', group: 'Preview', context: 'helm', chords: keys('KeyN'), input: 'key' },
  { action: 'preview.helm.closeHullDoors', group: 'Preview', context: 'helm', chords: keys('KeyB'), input: 'key' },
  { action: 'preview.helm.hullDoor', group: 'Preview', context: 'helm', chords: keys('KeyM'), input: 'key' },
  { action: 'preview.helm.ftlEngage', group: 'Preview', context: 'helm', chords: [], input: 'key' },
  { action: 'preview.helm.ftlSelect', group: 'Preview', context: 'helm', chords: [], input: 'key' },
  { action: 'preview.helm.lookRound', group: 'Preview', context: 'helm', chords: [], input: 'key' },
  { action: 'preview.helm.getUp', group: 'Preview', context: 'helm', chords: [], input: 'key' },
  { action: 'preview.command.headlight', group: 'Preview', context: 'command', chords: keys('KeyL'), input: 'key' },
  { action: 'preview.command.closeHullDoors', group: 'Preview', context: 'command', chords: keys('KeyB'), input: 'key' },
  { action: 'preview.command.hullDoor', group: 'Preview', context: 'command', chords: keys('KeyM'), input: 'key' },
  { action: 'preview.command.camera', group: 'Preview', context: 'command', chords: keys('Home'), input: 'key' },
  { action: 'preview.command.cameraNext', group: 'Preview', context: 'command', chords: keys('PageUp'), input: 'key' },
  { action: 'preview.command.cameraBefore', group: 'Preview', context: 'command', chords: keys('PageDown'), input: 'key' },
  // What the command seat is to become. They work whatever it shows, before that station's own keys (preview-mode.ts chairKey; OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:321-350).
  { action: 'preview.command.asCommand', group: 'Preview', context: 'command', chords: withMods({ alt: true }, 'KeyC'), input: 'key' },
  { action: 'preview.command.asEngineer', group: 'Preview', context: 'command', chords: withMods({ alt: true }, 'KeyE'), input: 'key' },
  { action: 'preview.command.asFireControl', group: 'Preview', context: 'command', chords: withMods({ alt: true }, 'KeyF'), input: 'key' },
  { action: 'preview.command.asHelm', group: 'Preview', context: 'command', chords: withMods({ alt: true }, 'KeyH'), input: 'key' },
  { action: 'preview.command.asNavigator', group: 'Preview', context: 'command', chords: withMods({ alt: true }, 'KeyN'), input: 'key' },
  { action: 'preview.command.asSensors', group: 'Preview', context: 'command', chords: withMods({ alt: true }, 'KeyS'), input: 'key' },
  { action: 'preview.command.asShields', group: 'Preview', context: 'command', chords: withMods({ alt: true }, 'KeyD'), input: 'key' },
  // The chart (s_NavConsoleDefaults, OpenShoresMain@063e763 src/lib/atom/parts/dpstationnav.cpp:40-104), without the sector's four side views: Preview has no sector to show.
  ...panelRows('navigation', [['chartLeft', keys('KeyA')], ['chartRight', keys('KeyD')], ['chartUp', keys('KeyW')], ['chartDown', keys('KeyS')], ['chartZoomIn', keys('PageUp')], ['chartZoomOut', keys('PageDown')], ['chartCenter', keys('KeyK')], ['chartToShip', keys('Home')], ['chartRings', keys('KeyO')], ['chartWormholes', keys('KeyH')], ['chartNames', keys('KeyY')], ['chartNeighbors', keys('KeyN')]]),
  ...panelRows('sensors', [...SCOPE_KEYS, ['sensorsPower', keys('KeyP')], ['lockOn', keys('KeyL')], ['unlock', keys('Backspace')], ['scan', keys('KeyI')]]),
  ...panelRows('fireControl', [...SCOPE_KEYS, ['bayNext', keys('KeyN')], ['bayBefore', keys('KeyB')], ['bayPowerLeast', keys('ArrowDown')], ['bayPowerMost', keys('ArrowUp')], ['bayPowerLess', keys('ArrowLeft')], ['bayPowerMore', keys('ArrowRight')], ['fire', withMods({ shift: true }, 'KeyF')]]),
  ...panelRows('transporter', [...SCOPE_KEYS, ['transporterPower', keys('KeyP')], ['transporterWorld', keys('KeyL')], ['transporterRooms', keys('KeyI')], ['transporterSensors', keys('KeyO')], ['padsFewer', keys('KeyH')], ['padsMore', keys('KeyJ')], ['beamFrom', keys('KeyN')], ['beamTo', keys('KeyM')], ['transporterCenter', keys('KeyK')]]),
  ...panelRows('engineer', [['ftlPower', keys('KeyO')], ['ftlSetting', keys('KeyN')], ['ftlEngage', keys('KeyC')], ['ftlSelect', keys('KeyF')], ['drive', keys('KeyG')], ['driveHold', keys('KeyH')], ['turnTuneUp', keys('ArrowUp')], ['turnTuneDown', keys('ArrowDown')], ['turnTuneLeft', keys('ArrowLeft')], ['turnTuneRight', keys('ArrowRight')], ['turnTuneHold', keys('Home')], ['accelerationTuneLeft', keys('KeyA')], ['accelerationTuneRight', keys('KeyD')], ['accelerationTuneHold', keys('KeyZ')], ['plant', keys('KeyP')], ['plantTuneUp', keys('KeyW')], ['plantTuneDown', keys('KeyS')], ['plantTuneHold', keys('KeyX')]]),
  ...panelRows('shields', [['shieldsPower', keys('KeyP')], ['shieldsBalance', keys('KeyO')]]),
  ...panelRows('power', [['supplier1', keys('KeyA')], ['supplier2', keys('KeyS')], ['supplier3', keys('KeyD')], ['supplier4', keys('KeyF')], ['supplier5', keys('KeyG')], ['supplier6', keys('KeyH')], ['supplier7', keys('KeyJ')], ['supplier8', keys('KeyK')], ['consumer1', keys('KeyZ')], ['consumer2', keys('KeyX')], ['consumer3', keys('KeyC')], ['consumer4', keys('KeyV')], ['consumer5', keys('KeyB')], ['consumer6', keys('KeyN')], ['consumer7', keys('KeyM')], ['consumer8', keys('Comma')]]),
  ...panelRows('surgery', [['antidote', keys('KeyA')], ['antitoxin', keys('KeyX')], ['decontaminate', keys('KeyQ')], ['defibrillate', keys('KeyD')], ['bandage', keys('KeyW')], ['surgery', keys('KeyS')], ['physicalTherapy', keys('KeyQ')], ['conditionBefore', keys('KeyZ')], ['conditionNext', keys('KeyC')]]),
  { action: 'view.front', group: 'View', context: 'window', chords: keys('Numpad1'), input: 'key' },
  { action: 'view.front', group: 'View', context: 'object', chords: keys('Digit1'), input: 'key' },
  { action: 'view.back', group: 'View', context: 'window', chords: withMods({ ctrl: true }, 'Numpad1', 'Digit1'), input: 'key' },
  { action: 'view.right', group: 'View', context: 'window', chords: keys('Numpad3'), input: 'key' },
  { action: 'view.right', group: 'View', context: 'object', chords: keys('Digit3'), input: 'key' },
  { action: 'view.left', group: 'View', context: 'window', chords: withMods({ ctrl: true }, 'Numpad3', 'Digit3'), input: 'key' },
  { action: 'view.top', group: 'View', context: 'window', chords: keys('Numpad7', 'Digit7'), input: 'key' },
  { action: 'view.bottom', group: 'View', context: 'window', chords: withMods({ ctrl: true }, 'Numpad7', 'Digit7'), input: 'key' },
  { action: 'view.ortho', group: 'View', context: 'window', chords: keys('Numpad5', 'Digit5'), input: 'key' },
  { action: 'view.flip', group: 'View', context: 'window', chords: keys('Numpad9', 'Digit9'), input: 'key' },
  // Blender's View pie (the key left of 1): the named views, ortho and Frame Selected round the pointer, in both modes.
  { action: 'view.pie', group: 'View', context: 'window', chords: keys('Backquote'), input: 'key' },
  // Writes the view to a PNG through main's save dialog; no key by default.
  { action: 'view.saveImage', group: 'View', context: 'window', chords: [], input: 'key' },
  // Plays or pauses the surface effects (Settings.effectsPlay); no key by default: View › Animate Effects and the Surface header's Play.
  { action: 'view.animateEffects', group: 'View', context: 'window', chords: [], input: 'key' },
  // The parts only the game reads (Settings.gameParts), on every tab; no key by default: View › Show Game Parts.
  { action: 'view.gameParts', group: 'View', context: 'window', chords: [], input: 'key' },
  // Interior's own actions (shared/interior-menu.ts), no default keys: its tool row, Shift+A there, a right click and the Interior menu have them.
  ...(['block', 'outline', 'useShape', 'platformBox', 'platformCorners', 'wholeFloor', 'markEntrance', 'door', 'opening', 'window', 'corridor', 'steps', 'lift', 'joinRooms', 'mergeRooms', 'splitRoom', 'tryShip', 'viewFromFloor', 'bakeLight', 'clearLight', 'deleteRoom', 'layPaths', 'route', 'snap', 'putOnFloor', 'putOnWall', 'hang', 'row', 'ring', 'mirror', 'align', 'space', 'finishInSurface', 'saveRoom', 'revertRoom', 'keepTurn'] as const).map(
    (k): Omit<Binding, 'way' | 'what'> => ({ action: `interior.${k}`, group: 'Interior', context: 'window', chords: [], input: 'key' }),
  ),
  // While something is being placed: what lies behind the thing at the pointer (renderer/interior/session.ts).
  { action: 'interior.behind', group: 'Interior', context: 'window', chords: keys('KeyT'), input: 'key' },
  // Blender's 3D cursor: Shift+right-click places it (a click; Shift+right-drag still pans), Shift+C centers it and frames
  // all, Shift+S opens the Snap menu, whose four entries are rows of their own (Object › Snap and Mesh › Snap). With the
  // select button on the right button, Shift+right-click stays the cursor's: a row's chord comes before the select
  // button's own presses (mouse-map.ts pressRoles).
  { action: 'cursor.place', group: 'View', context: 'window', chords: [{ code: 'Mouse2', shift: true, gesture: 'click' }], input: 'button' },
  { action: 'view.cursorCenterFrame', group: 'View', context: 'window', chords: withMods({ shift: true }, 'KeyC'), input: 'key' },
  { action: 'snap.menu', group: 'View', context: 'window', chords: withMods({ shift: true }, 'KeyS'), input: 'key' },
  { action: 'cursor.toSelected', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'cursor.toOrigin', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'cursor.toGrid', group: 'View', context: 'window', chords: [], input: 'key' },
  { action: 'selection.toCursor', group: 'View', context: 'window', chords: [], input: 'key' },
  // The mouse, as Blender's: the middle button orbits and pans, and the right drag does too for a mouse without a usable
  // middle button. Emulate 3-button mouse (Preferences) makes Alt+left-drag the middle drag.
  { action: 'nav.orbit', group: 'View', context: 'window', chords: [{ code: 'Mouse1', gesture: 'drag' }, { code: 'Mouse2', gesture: 'drag' }], input: 'button' },
  { action: 'nav.pan', group: 'View', context: 'window', chords: [{ code: 'Mouse1', shift: true, gesture: 'drag' }, { code: 'Mouse2', shift: true, gesture: 'drag' }], input: 'button' },
  { action: 'nav.zoomIn', group: 'View', context: 'window', chords: [{ code: 'WheelUp' }], input: 'keyOrWheel' },
  { action: 'nav.zoomOut', group: 'View', context: 'window', chords: [{ code: 'WheelDown' }], input: 'keyOrWheel' },
  { action: 'view.contextMenu', group: 'View', context: 'window', chords: [{ code: 'Mouse2', gesture: 'click' }], input: 'button' },
  // Selection
  // The select button. The gestures riding on it (Shift+click, a click again, the drags, a third measure click) are
  // fixed rows that follow it wherever it is bound: their ways name it through {key:select.click} and {drag:select.click}.
  { action: 'select.click', group: 'Selection', context: 'window', chords: [{ code: 'Mouse0', gesture: 'click' }], input: 'button' },
  { action: 'select.add', group: 'Selection', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  { action: 'select.behind', group: 'Selection', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  { action: 'select.inside', group: 'Selection', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  { action: 'select.panelLines', group: 'Selection', context: 'object', chords: [], input: 'key' },
  { action: 'select.hover', group: 'Selection', context: 'window', chords: [], fixed: TEXT.keys.fixed.hover, input: 'button' },
  { action: 'select.all', group: 'Selection', context: 'window', chords: keys('KeyA'), input: 'key' },
  { action: 'select.none', group: 'Selection', context: 'window', chords: withMods({ alt: true }, 'KeyA'), input: 'key' },
  { action: 'select.invert', group: 'Selection', context: 'window', chords: withMods({ ctrl: true }, 'KeyI'), input: 'key' },
  { action: 'select.drag', group: 'Selection', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  { action: 'select.tweak', group: 'Selection', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  { action: 'select.box', group: 'Selection', context: 'window', chords: keys('KeyB'), input: 'key' },
  { action: 'select.boxRemove', group: 'Selection', context: 'window', chords: withMods({ shift: true }, 'KeyB'), input: 'key' },
  { action: 'select.linked', group: 'Selection', context: 'object', chords: withMods({ shift: true }, 'KeyL'), input: 'key' },
  // Blender's Select More and Less (face step on): the pick grows or shrinks by one ring in edit mode. Ctrl+= and Ctrl+-
  // are their keys without a numpad (the keys under + and -).
  { action: 'select.more', group: 'Selection', context: 'edit', chords: withMods({ ctrl: true }, 'NumpadAdd', 'Equal'), input: 'key' },
  { action: 'select.less', group: 'Selection', context: 'edit', chords: withMods({ ctrl: true }, 'NumpadSubtract', 'Minus'), input: 'key' },
  // Edit mode
  { action: 'mode.toggle', group: 'Edit mode', context: 'window', chords: keys('Tab'), input: 'key' },
  { action: 'select.points', group: 'Edit mode', context: 'edit', chords: keys('Digit1'), input: 'key' },
  { action: 'select.edges', group: 'Edit mode', context: 'edit', chords: keys('Digit2'), input: 'key' },
  { action: 'select.faces', group: 'Edit mode', context: 'edit', chords: keys('Digit3'), input: 'key' },
  { action: 'select.loop', group: 'Edit mode', context: 'edit', chords: [{ code: 'Mouse0', alt: true, gesture: 'click' }], input: 'button' },
  // Blender's extend item for the loop pick, a row of its own.
  { action: 'select.loopAdd', group: 'Edit mode', context: 'edit', chords: [{ code: 'Mouse0', alt: true, shift: true, gesture: 'click' }], input: 'button' },
  { action: 'select.similar', group: 'Edit mode', context: 'edit', chords: withMods({ shift: true }, 'KeyG'), input: 'key' },
  { action: 'mesh.merge', group: 'Edit mode', context: 'edit', chords: keys('KeyM'), input: 'key' },
  // X and Delete open Blender's Delete menu. Its Only Edges & Faces and Only Faces entries are left out: the game's mesh
  // has no loose points or edges, so they would do what Edges and Faces do.
  { action: 'mesh.delete', group: 'Edit mode', context: 'edit', chords: keys('KeyX', 'Delete'), input: 'key' },
  // Blender's Mesh › Show/Hide in edit mode (H, Shift+H, Alt+H). The game has no flag for a face, so the design's
  // companion file keeps what is hidden; object mode, the checks and the game still see every face.
  { action: 'mesh.hide', group: 'Edit mode', context: 'edit', chords: keys('KeyH'), input: 'key' },
  { action: 'mesh.hideUnpicked', group: 'Edit mode', context: 'edit', chords: withMods({ shift: true }, 'KeyH'), input: 'key' },
  { action: 'mesh.showHidden', group: 'Edit mode', context: 'edit', chords: withMods({ alt: true }, 'KeyH'), input: 'key' },
  { action: 'mesh.dissolve', group: 'Edit mode', context: 'edit', chords: [], input: 'key' },
  // Faces on hulls. F is Blender's key that makes a face of what is picked; Join Flat Faces does a whole part, from either mode.
  { action: 'mesh.joinFaces', group: 'Edit mode', context: 'edit', chords: keys('KeyF'), input: 'key' },
  { action: 'mesh.joinFlat', group: 'Edit mode', context: 'edit', chords: [], input: 'key' },
  { action: 'mesh.showTriangles', group: 'Edit mode', context: 'edit', chords: [], input: 'key' },
  // Smoothing by hand (Mesh › Shading): no keys by default, as in Blender.
  ...(['shadeSmooth', 'shadeFlat', 'markSharp', 'clearSharp'] as const).map((s): Omit<Binding, 'way' | 'what'> => ({ action: `mesh.${s}`, group: 'Edit mode', context: 'edit', chords: [], input: 'key' })),
  // Mesh › Points, Lines, Areas: the column's buttons, without keys of their own.
  ...(['runsOn', 'corner', 'straight', 'curved', 'soft', 'hard', 'flat', 'oneWay', 'smooth', 'turnDiagonal'] as const).map((b): Omit<Binding, 'way' | 'what'> => ({ action: `body.${b}`, group: 'Edit mode', context: 'edit', chords: [], input: 'key' })),
  // Blender's Extrude in edit mode: picked edges or faces grow and follow the pointer.
  { action: 'mesh.extrude', group: 'Edit mode', context: 'edit', chords: keys('KeyE'), input: 'key' },
  // The everyday hull tools' keys, as Blender's in edit mode; each opens its tool's options (TEXT.hullTools). Push-pull
  // gave E to Extrude and keeps its row with no key, so a user can bind one.
  { action: 'tool.loopCut', group: 'Edit mode', context: 'edit', chords: withMods({ ctrl: true }, 'KeyR'), input: 'key' },
  { action: 'tool.pushPull', group: 'Edit mode', context: 'edit', chords: [], input: 'key' },
  { action: 'tool.inset', group: 'Edit mode', context: 'edit', chords: keys('KeyI'), input: 'key' },
  { action: 'tool.bevel', group: 'Edit mode', context: 'edit', chords: withMods({ ctrl: true }, 'KeyB'), input: 'key' },
  { action: 'mesh.correctUvs', group: 'Edit mode', context: 'edit', chords: [], input: 'key' },
  // Detail tools (detail-tools.ts), on Blender's keys: Shift+V slides, or G again while a move runs, whose keys E, F and C are then
  // the slide's; O, Alt+O and Shift+O are proportional editing's; K is the knife's, whose own keys are a layer while it is open.
  { action: 'mesh.slide', group: 'Edit mode', context: 'edit', chords: withMods({ shift: true }, 'KeyV'), input: 'key' },
  { action: 'slide.start', group: 'Edit mode', context: 'transform', chords: keys('KeyG'), input: 'key' },
  { action: 'slide.even', group: 'Edit mode', context: 'transform', chords: keys('KeyE'), input: 'key' },
  { action: 'slide.flip', group: 'Edit mode', context: 'transform', chords: keys('KeyF'), input: 'key' },
  { action: 'slide.clamp', group: 'Edit mode', context: 'transform', chords: keys('KeyC'), input: 'key' },
  { action: 'proportional.toggle', group: 'Edit mode', context: 'edit', chords: keys('KeyO'), input: 'key' },
  { action: 'proportional.connected', group: 'Edit mode', context: 'edit', chords: withMods({ alt: true }, 'KeyO'), input: 'key' },
  { action: 'proportional.menu', group: 'Edit mode', context: 'edit', chords: withMods({ shift: true }, 'KeyO'), input: 'key' },
  ...(['smooth', 'sphere', 'root', 'sharp', 'linear', 'constant'] as const).map((s): Omit<Binding, 'way' | 'what'> => ({ action: `proportional.${s}`, group: 'Edit mode', context: 'edit', chords: [], input: 'key' })),
  // The wheel does the same during a move.
  { action: 'transform.reachUp', group: 'Edit mode', context: 'transform', chords: keys('PageUp'), input: 'key' },
  { action: 'transform.reachDown', group: 'Edit mode', context: 'transform', chords: keys('PageDown'), input: 'key' },
  { action: 'tool.knife', group: 'Edit mode', context: 'edit', chords: keys('KeyK'), input: 'key' },
  { action: 'knife.cut', group: 'Edit mode', context: 'knife', chords: keys('Enter', 'NumpadEnter'), input: 'key' },
  ...(['X', 'Y', 'Z'] as const).map((a): Omit<Binding, 'way' | 'what'> => ({ action: `knife.axis${a}`, group: 'Edit mode', context: 'knife', chords: keys(`Key${a}`), input: 'key' })),
  // Blender's Edge menu key in edit mode: here the Seams menu (Surface B Task 5), on the Surface tab.
  { action: 'mesh.seamMenu', group: 'Edit mode', context: 'edit', chords: withMods({ ctrl: true }, 'KeyE'), input: 'key' },
  // Transform
  { action: 'transform.move', group: 'Transform', context: 'window', chords: keys('KeyG'), input: 'key' },
  { action: 'transform.rotate', group: 'Transform', context: 'window', chords: keys('KeyR'), input: 'key' },
  { action: 'transform.scale', group: 'Transform', context: 'window', chords: keys('KeyS'), input: 'key' },
  // The header's Pivot choice: no key by default, as in Blender (whose pie is on the period key).
  ...(['median', 'individual', 'cursor', 'active'] as const).map((p): Omit<Binding, 'way' | 'what'> => ({ action: `pivot.${p}`, group: 'Transform', context: 'window', chords: [], input: 'key' })),
  // The header's Orientation choice: no key by default (Blender's pie is on the comma key).
  ...(['global', 'local', 'normal'] as const).map((o): Omit<Binding, 'way' | 'what'> => ({ action: `orientation.${o}`, group: 'Transform', context: 'window', chords: [], input: 'key' })),
  // Snapping to geometry: Blender's Shift+Tab. What it snaps to is chosen in the header's Snap menu, with no keys, as in Blender.
  { action: 'snapping.toggle', group: 'Transform', context: 'window', chords: withMods({ shift: true }, 'Tab'), input: 'key' },
  ...(['grid', 'point', 'edge', 'face', 'closest', 'pivot'] as const).map((s): Omit<Binding, 'way' | 'what'> => ({ action: `snapping.${s}`, group: 'Transform', context: 'window', chords: [], input: 'key' })),
  // Blender's Transform Modal Map: the axis and plane locks come before the typed keys, so a lock bound to a digit wins.
  ...(['X', 'Y', 'Z'] as const).map((a): Omit<Binding, 'way' | 'what'> => ({ action: `transform.axis${a}`, group: 'Transform', context: 'transform', chords: keys(`Key${a}`), input: 'key' })),
  ...(['X', 'Y', 'Z'] as const).map((a): Omit<Binding, 'way' | 'what'> => ({ action: `transform.plane${a}`, group: 'Transform', context: 'transform', chords: withMods({ shift: true }, `Key${a}`), input: 'key' })),
  { action: 'transform.typed', group: 'Transform', context: 'transform', chords: keys(...DIGITS, 'Minus', 'NumpadSubtract', 'Period', 'NumpadDecimal', 'Backspace'), fixed: TEXT.keys.fixed.typed, input: 'key' },
  { action: 'transform.snap', group: 'Transform', context: 'transform', chords: withMods({ ctrl: true }, 'ControlLeft', 'ControlRight'), fixed: TEXT.keys.fixed.held, input: 'key' },
  { action: 'transform.fine', group: 'Transform', context: 'transform', chords: [], fixed: TEXT.keys.fixed.held, input: 'key' },
  // Enter and Esc confirm and cancel whatever is held, as in Blender; left and right click stay the mouse's confirm and cancel.
  { action: 'transform.confirm', group: 'Transform', context: 'transform', chords: keys('Enter', 'NumpadEnter'), input: 'key', anyModifiers: true },
  { action: 'transform.cancel', group: 'Transform', context: 'transform', chords: keys('Escape'), input: 'key', anyModifiers: true },
  // The toolbar on the view's left edge, and their letters in the Shift+Space tool menu: which handles the selected parts show.
  { action: 'tool.select', group: 'Transform', context: 'toolMenu', chords: keys('KeyW'), input: 'key' },
  { action: 'tool.move', group: 'Transform', context: 'toolMenu', chords: keys('KeyG'), input: 'key' },
  { action: 'tool.rotate', group: 'Transform', context: 'toolMenu', chords: keys('KeyR'), input: 'key' },
  { action: 'tool.scale', group: 'Transform', context: 'toolMenu', chords: keys('KeyS'), input: 'key' },
  { action: 'tool.menu', group: 'Transform', context: 'window', chords: withMods({ shift: true }, 'Space'), input: 'key' },
  { action: 'transform.handle', group: 'Transform', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  // The measure tool: a drag or clicks pick points, Ctrl snaps, Esc clears. Nothing is stored.
  { action: 'tool.measure', group: 'Transform', context: 'toolMenu', chords: keys('KeyM'), input: 'key' },
  { action: 'measure.angle', group: 'Transform', context: 'window', chords: [], fixed: TEXT.keys.fixed.selectButton, input: 'button' },
  // Blender's Annotate and Annotate Eraser (mouse only): strokes over the reference pictures or in the view, kept in the
  // companion. Ctrl+drag with Annotate erases, as the Eraser does; the Sketches group in the right panel hides, locks and erases them.
  { action: 'tool.annotate', group: 'Transform', context: 'window', chords: [], input: 'key' },
  // Annotate's Ctrl+drag stays a fixed gesture riding on the select button, as the other drags do (plan E1 Task 3's
  // decision): Ctrl held changes what the drag does, so it is no chord of its own, and the way names the button.
  { action: 'tool.eraser', group: 'Transform', context: 'window', chords: [], input: 'key' },
  // The Surface tab's UV editor (Surface B), Blender's UV editor keys where it has one, none on the numpad. Alt+U opens
  // and closes it from anywhere in the window; U is the Unwrap menu in the editor and in the view, on every tab. The rest are the editor's own layer, live while the pointer is
  // over it; there G, R, S, A, Alt+A and B are the window's rows, run on the editor's pick.
  { action: 'uv.editor', group: 'UV editor', context: 'window', chords: withMods({ alt: true }, 'KeyU'), input: 'key' },
  { action: 'uv.unwrapMenu', group: 'UV editor', context: 'uv', chords: keys('KeyU'), input: 'key' },
  { action: 'uv.unwrapMenu', group: 'UV editor', context: 'edit', chords: keys('KeyU'), input: 'key' },
  { action: 'uv.unwrapMenu', group: 'UV editor', context: 'object', chords: keys('KeyU'), input: 'key' },
  { action: 'uv.pin', group: 'UV editor', context: 'uv', chords: keys('KeyP'), input: 'key' },
  { action: 'uv.unpin', group: 'UV editor', context: 'uv', chords: withMods({ alt: true }, 'KeyP'), input: 'key' },
  { action: 'uv.pack', group: 'UV editor', context: 'uv', chords: withMods({ ctrl: true }, 'KeyP'), input: 'key' },
  { action: 'uv.stitch', group: 'UV editor', context: 'uv', chords: keys('KeyV'), input: 'key' },
  { action: 'uv.weldMenu', group: 'UV editor', context: 'uv', chords: keys('KeyM'), input: 'key' },
  { action: 'uv.align', group: 'UV editor', context: 'uv', chords: keys('KeyW'), input: 'key' },
  { action: 'uv.snapMenu', group: 'UV editor', context: 'uv', chords: withMods({ shift: true }, 'KeyS'), input: 'key' },
  { action: 'uv.pickIsland', group: 'UV editor', context: 'uv', chords: keys('KeyL'), input: 'key' },
  { action: 'uv.modeCorners', group: 'UV editor', context: 'uv', chords: keys('Digit1'), input: 'key' },
  { action: 'uv.modeEdges', group: 'UV editor', context: 'uv', chords: keys('Digit2'), input: 'key' },
  { action: 'uv.modeIslands', group: 'UV editor', context: 'uv', chords: keys('Digit3'), input: 'key' },
  // Flip and turn by 90 degrees: the editor's menu only, as in Blender's UV › Mirror and Rotate.
  { action: 'uv.flip', group: 'UV editor', context: 'uv', chords: [], input: 'key' },
  { action: 'uv.rotate90', group: 'UV editor', context: 'uv', chords: [], input: 'key' },
  // The hand tool's key: held over the editor, a left drag pans (image and vector editors do the same). Plain Space only, so
  // Shift+Space stays the tool menu. Run from F3 or the menus it turns the header's Pan button on or off.
  { action: 'uv.pan', group: 'UV editor', context: 'uv', chords: keys('Space'), input: 'key' },
  // Layered textures on the Surface tab (Surface C Task 18B). None has a key: each is a button in the header or the Layers panel, a
  // menu entry, and F3. Save UV Layout as Image is in the UV editor's Layout menu and the texture row's menu.
  { action: 'uv.saveLayout', group: 'UV editor', context: 'uv', chords: [], input: 'key' },
  { action: 'paint.viewSource', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.viewGame', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.commitNow', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.startLayers', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.addLayer', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.addFillLayer', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.addImageLayer', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.duplicateLayer', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.deleteLayer', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.layerUp', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'paint.layerDown', group: 'Layers', context: 'window', chords: [], input: 'key' },
  // The Sheet group (Surface D). None has a key: each is a button of the group, and F3.
  { action: 'sheet.newTrim', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'sheet.newScreen', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'sheet.newText', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'sheet.mapStrip', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'sheet.trimPicture', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'sheet.mapBest', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'sheet.tryAnother', group: 'Layers', context: 'window', chords: [], input: 'key' },
  { action: 'sheet.pickRun', group: 'Layers', context: 'window', chords: [], input: 'key' },
  // Marks, panel lines, lenses and the Surface header's Select, no default keys: the shelf, the header, the menus, F3 and the Sheet group reach them.
  ...(['mark', 'lines', 'linesFromEdges', 'makeLens', 'selectBy'] as const).map((k): Omit<Binding, 'way' | 'what'> => ({ action: `surface.${k}`, group: 'Edit', context: 'window', chords: [], input: 'key' })),
  // Help
  { action: 'help.keys', group: 'Help', context: 'window', chords: keys('F1'), input: 'key' },
  { action: 'help.connectClaude', group: 'Help', context: 'window', chords: [], input: 'key' },
  { action: 'help.about', group: 'Help', context: 'window', chords: [], input: 'key' },
  // The welcome, the guide and help with bug reports.
  ...(['welcome', 'guide', 'wiki', 'diagnostics', 'logFolder'] as const).map((k): Omit<Binding, 'way' | 'what'> => ({ action: `help.${k}`, group: 'Help', context: 'window', chords: [], input: 'key' })),
  // The guide panel, the Claude pane (Ctrl+` as VS Code's terminal) and looking for a newer version.
  { action: 'help.buildGuide', group: 'Help', context: 'window', chords: withMods({ shift: true }, 'F1'), input: 'key' },
  { action: 'help.claudePane', group: 'Help', context: 'window', chords: withMods({ ctrl: true }, 'Backquote'), input: 'key' },
  { action: 'help.checkUpdates', group: 'Help', context: 'window', chords: [], input: 'key' },
  // Blender's Edit › Preferences (Ctrl+Comma there too); one window for the app, so it lives in Settings here.
  { action: 'app.preferences', group: 'Edit', context: 'window', chords: withMods({ ctrl: true }, 'Comma'), input: 'key' },
];

export const KEYMAP: readonly Binding[] = Object.freeze(
  ROWS.filter((r) => actionOn(r.action) && offered(r.action)).map((r): Binding => ({ ...r, ...TEXT.keymap[r.action as ListedActionId] })),
);

/**
 * Which of the game's two sets of keys Preview has (Settings.previewKeys). KEYMAP's rows are Classic's: the game's own table (s_PersonDefaults,
 * OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:101-330, and s_ViewDefaults, src/lib/designer/core/audesignerview.cpp:286-420).
 */
export type KeySet = 'classic' | 'modern';

/** What Modern has otherwise, laid over Classic as in the game (s_PersonModern, OpenShoresMain@063e763 src/lib/atom/entities/actors/daperson.cpp:367-412; s_ViewModern, src/lib/designer/core/audesignerview.cpp:648-659). */
const MODERN: Readonly<Partial<Record<ActionId, Pick<Binding, 'chords' | 'anyModifiers'>>>> = Object.freeze({
  'preview.crouch': { chords: keys('KeyC'), anyModifiers: true },
  'preview.sit': { chords: keys('KeyX'), anyModifiers: true },
  'preview.prone': { chords: keys('KeyZ'), anyModifiers: true },
  'preview.light': { chords: keys('KeyF'), anyModifiers: true },
  'preview.fire': { chords: [] },
  'preview.hand': { chords: keys('AltLeft', 'AltRight'), anyModifiers: true },
  // The helm's (s_PilotConsoleModern, OpenShoresMain@063e763 src/lib/atom/parts/dpstationhelm.cpp:264-313): what it doesn't name is as in Classic. E rolls, so Y gets up
  // (ModernFlightSwap, src/lib/atom/entities/actors/daperson.cpp:416-432), and Z, held, looks round while the mouse flies (audesignerview.cpp:648-659).
  'preview.helm.ahead': { chords: keys('KeyW'), anyModifiers: true },
  'preview.helm.back': { chords: keys('KeyS'), anyModifiers: true },
  'preview.helm.left': { chords: keys('KeyA'), anyModifiers: true },
  'preview.helm.right': { chords: keys('KeyD'), anyModifiers: true },
  'preview.helm.thrustUp': { chords: keys('Space'), anyModifiers: true },
  'preview.helm.thrustDown': { chords: keys('KeyC'), anyModifiers: true },
  'preview.helm.pitchUp': { chords: keys('ArrowUp'), anyModifiers: true },
  'preview.helm.pitchDown': { chords: keys('ArrowDown'), anyModifiers: true },
  'preview.helm.turnLeft': { chords: keys('ArrowLeft'), anyModifiers: true },
  'preview.helm.turnRight': { chords: keys('ArrowRight'), anyModifiers: true },
  'preview.helm.rollLeft': { chords: keys('KeyQ'), anyModifiers: true },
  'preview.helm.rollRight': { chords: keys('KeyE'), anyModifiers: true },
  'preview.helm.brakes': { chords: keys('KeyX'), anyModifiers: true },
  'preview.helm.brakesAcross': { chords: withMods({ shift: true }, 'KeyX') },
  'preview.helm.closeHullDoors': { chords: keys('KeyK') },
  'preview.helm.gear': { chords: keys('KeyN') },
  'preview.helm.reference': { chords: withMods({ shift: true }, 'KeyM') },
  'preview.helm.drive': { chords: keys('KeyV') },
  'preview.helm.driveHold': { chords: withMods({ shift: true }, 'KeyV') },
  'preview.helm.ftlEngage': { chords: keys('KeyB') },
  'preview.helm.ftlSelect': { chords: withMods({ shift: true }, 'KeyJ') },
  'preview.helm.lookRound': { chords: keys('KeyZ'), anyModifiers: true },
  'preview.helm.getUp': { chords: keys('KeyY') },
  // The other panels' three that differ.
  'preview.panel.unlock': { chords: keys('KeyU') },
  'preview.panel.fire': { chords: keys('Space') },
  'preview.panel.physicalTherapy': { chords: keys('KeyF') },
});
/** Up and down have no key of their own in Modern: they are the jump's and the crouch's. */
const NOT_IN_MODERN: readonly ActionId[] = Object.freeze(['preview.up', 'preview.down']);

const MODERN_KEYMAP: readonly Binding[] = Object.freeze(
  KEYMAP.filter((b) => !NOT_IN_MODERN.includes(b.action)).map((b): Binding => ({
    ...b,
    ...MODERN[b.action],
    ...(TEXT.modernKeys as Readonly<Partial<Record<ActionId, { readonly label?: string; readonly what: string }>>>)[b.action],
  })),
);

/** The default keymap with one set or the other. The rows outside Preview are the same. */
export const keymapOf = (set: KeySet): readonly Binding[] => (set === 'modern' ? MODERN_KEYMAP : KEYMAP);

/** The user's keymap by their settings: their own keys over the set they chose. */
export const settingsKeymap = (s: { readonly keymap: readonly KeyOverride[]; readonly previewKeys: KeySet }): readonly Binding[] => effectiveKeymap(s.keymap, keymapOf(s.previewKeys));

/** The hull tools with a key row of their own in edit mode, as Blender's: the row's action, by tool (Push-pull's has no default key). */
export const HULL_TOOL_KEYS: Readonly<Partial<Record<HullToolOp, ActionId>>> = Object.freeze({
  loopCut: 'tool.loopCut',
  pushPull: 'tool.pushPull',
  inset: 'tool.inset',
  bevelEdges: 'tool.bevel',
  knifeCut: 'tool.knife',
});

// ------------------------------------------------------------------------------------------- chords as text

/** Whether a chord is a key, a mouse button or a wheel direction, by its code. */
export function chordKind(c: Chord): 'key' | 'button' | 'wheel' {
  if (/^Mouse[0-4]$/.test(c.code)) return 'button';
  if (/^Wheel(?:Up|Down)$/.test(c.code)) return 'wheel';
  return 'key';
}

/** The punctuation keys, by code: the character on the key, in F1 and in a menu alike. */
const PUNCTUATION: Readonly<Record<string, string>> = {
  Period: '.', Comma: ',', Slash: '/', Minus: '-', Equal: '=', Semicolon: ';', Quote: "'", Backquote: '`',
  BracketLeft: '[', BracketRight: ']', Backslash: '\\',
};
/** The numpad's own keys after "Numpad": as F1 reads them, then as Electron's accelerator names them. */
const NUMPAD_KEYS: Readonly<Record<string, readonly [string, string]>> = {
  Decimal: ['.', 'numdec'], Divide: ['/', 'numdiv'], Multiply: ['*', 'nummult'], Subtract: ['-', 'numsub'], Add: ['+', 'numadd'],
};
/** Keys with a name of their own: as F1 reads them, then as Electron's accelerator names them. */
const NAMED_KEYS: Readonly<Record<string, readonly [string, string]>> = {
  Space: [TEXT.keys.named.space, 'Space'], Enter: [TEXT.keys.named.enter, 'Enter'], NumpadEnter: [TEXT.keys.numpad(TEXT.keys.named.enter), 'Enter'],
  Escape: [TEXT.keys.named.esc, 'Esc'], Backspace: [TEXT.keys.named.backspace, 'Backspace'], Delete: [TEXT.keys.named.delete, 'Delete'],
  Tab: [TEXT.keys.named.tab, 'Tab'], Home: [TEXT.keys.named.home, 'Home'], End: [TEXT.keys.named.end, 'End'],
  PageUp: [TEXT.keys.named.pageUp, 'PageUp'], PageDown: [TEXT.keys.named.pageDown, 'PageDown'], Insert: [TEXT.keys.named.insert, 'Insert'],
  CapsLock: [TEXT.keys.named.capsLock, 'Capslock'],
  ArrowUp: [TEXT.keys.named.up, 'Up'], ArrowDown: [TEXT.keys.named.down, 'Down'], ArrowLeft: [TEXT.keys.named.left, 'Left'], ArrowRight: [TEXT.keys.named.right, 'Right'],
};
/** The keys that are Ctrl, Shift and Alt themselves: held, they have no menu form. */
const MODIFIER_KEY = /^(?:Control|Shift|Alt|Meta)(?:Left|Right)$/;
/** A held modifier key's word: the modifier it is ('Ctrl' for ControlLeft and ControlRight). Meta reads as its code. */
const MODIFIER_WORDS: Readonly<Record<string, string>> = { Control: TEXT.keys.ctrl, Shift: TEXT.keys.shift, Alt: TEXT.keys.alt };

/** A mouse button's or wheel direction's words ('Left-click', 'Button 4-drag', 'Wheel up'); undefined for a key. */
function mouseWords(c: Chord): string | undefined {
  const m = /^Mouse([0-4])$/.exec(c.code);
  if (m) return `${TEXT.keys.mouse.buttons[Number(m[1])]}-${c.gesture === 'drag' ? TEXT.keys.mouse.drag : c.gesture === 'double' ? TEXT.keys.mouse.double : TEXT.keys.mouse.click}`;
  if (c.code === 'WheelUp') return TEXT.keys.mouse.wheelUp;
  if (c.code === 'WheelDown') return TEXT.keys.mouse.wheelDown;
  return undefined;
}

/** A key code's words in F1 ('S', '1', 'Numpad 1', '.', 'Home'); a code with none reads as itself. */
function keyWords(code: string): string {
  const held = MODIFIER_WORDS[code.replace(/(?:Left|Right)$/, '')];
  if (held !== undefined && MODIFIER_KEY.test(code)) return held;
  let m: RegExpExecArray | null;
  if ((m = /^Key([A-Z])$/.exec(code)) || (m = /^Digit([0-9])$/.exec(code)) || (m = /^(F[0-9]{1,2})$/.exec(code))) return m[1]!;
  if ((m = /^Numpad([0-9])$/.exec(code))) return TEXT.keys.numpad(m[1]!);
  if ((m = /^Numpad([A-Za-z]+)$/.exec(code)) && NUMPAD_KEYS[m[1]!]) return TEXT.keys.numpad(NUMPAD_KEYS[m[1]!]![0]);
  return PUNCTUATION[code] ?? NAMED_KEYS[code]?.[0] ?? code;
}

/** A key code's name in an Electron accelerator ('S', 'num1', 'Home'); undefined for a held modifier. */
function acceleratorKey(code: string): string | undefined {
  if (MODIFIER_KEY.test(code)) return undefined;
  let m: RegExpExecArray | null;
  if ((m = /^Key([A-Z])$/.exec(code)) || (m = /^Digit([0-9])$/.exec(code)) || (m = /^(F[0-9]{1,2})$/.exec(code))) return m[1]!;
  if ((m = /^Numpad([0-9])$/.exec(code))) return `num${m[1]!}`;
  if ((m = /^Numpad([A-Za-z]+)$/.exec(code)) && NUMPAD_KEYS[m[1]!]) return NUMPAD_KEYS[m[1]!]![1];
  return PUNCTUATION[code] ?? NAMED_KEYS[code]?.[1] ?? code;
}

/**
 * A chord as F1 and the menus show it: Ctrl, Shift and Alt in that order, then the key ('Ctrl+Shift+S', 'Numpad 1').
 * A held modifier key reads as its modifier once: Ctrl with ControlLeft is 'Ctrl'.
 */
export function chordText(c: Chord): string {
  const key = mouseWords(c) ?? keyWords(c.code);
  const words: string[] = [];
  if (c.ctrl && key !== TEXT.keys.ctrl) words.push(TEXT.keys.ctrl);
  if (c.shift && key !== TEXT.keys.shift) words.push(TEXT.keys.shift);
  if (c.alt && key !== TEXT.keys.alt) words.push(TEXT.keys.alt);
  return [...words, key].join('+');
}

/** A chord as an Electron accelerator ('CmdOrCtrl+Shift+S', 'num1', 'F1'); undefined for a mouse chord or a held modifier. */
export function acceleratorOf(c: Chord): string | undefined {
  if (chordKind(c) !== 'key' || c.gesture !== undefined) return undefined;
  const key = acceleratorKey(c.code);
  if (key === undefined) return undefined;
  return `${c.ctrl ? 'CmdOrCtrl+' : ''}${c.shift ? 'Shift+' : ''}${c.alt ? 'Alt+' : ''}${key}`;
}

/** The accelerator the menu shows beside a binding's item: the first of its chords a menu can show. */
export function menuAccelerator(b: Binding): string | undefined {
  for (const c of b.chords) {
    const a = acceleratorOf(c);
    if (a !== undefined) return a;
  }
  return undefined;
}

/** The default row a binding comes from: KEYMAP's row with the same action and context. */
function defaultOf(b: Binding): Binding | undefined {
  return KEYMAP.find((x) => x.action === b.action && x.context === b.context);
}

/**
 * A binding's chords as text, joined by " or " ('X or Delete'); no context words (shownOf adds them). With no chord:
 * "no key" when its default row (`base`, KEYMAP's row by default) had one, else ''.
 */
export function keysText(b: Binding, base: Binding | undefined = defaultOf(b)): string {
  if (b.chords.length) return [...new Set(b.chords.map(chordText))].join(TEXT.keys.or);
  return base && base.chords.length ? TEXT.keys.none : '';
}

/** Where a layer's or a mode's chords work, after them in F1 ('X or Delete in object mode'). */
const CONTEXT_WORDS: Readonly<Partial<Record<KeyContext, string>>> = {
  object: TEXT.keys.context.object,
  edit: TEXT.keys.context.edit,
  loft: TEXT.keys.context.loft,
  toolMenu: TEXT.keys.context.toolMenu,
  walk: TEXT.keys.context.walk,
  preview: TEXT.keys.context.preview,
  helm: TEXT.keys.context.helm,
  command: TEXT.keys.context.command,
  navigation: TEXT.keys.context.navigation,
  engineer: TEXT.keys.context.engineer,
  fireControl: TEXT.keys.context.fireControl,
  power: TEXT.keys.context.power,
  sensors: TEXT.keys.context.sensors,
  shields: TEXT.keys.context.shields,
  surgery: TEXT.keys.context.surgery,
  transporter: TEXT.keys.context.transporter,
  uv: TEXT.keys.context.uv,
  knife: TEXT.keys.context.knife,
};

/**
 * A binding's line in F1: its way, then its keys after ", or ", the keys followed by where they work ("Object ›
 * Delete, or X or Delete in object mode"). A row with no way is its keys alone; a row that never had a key is its way
 * alone; one whose keys were all taken off reads "no key" after its way. A fixed row with a way is its way alone: the
 * way names its keys. TEXT.keys.noClassic is no way: it stands only where there is no key. `base` is the default row (KEYMAP's by default). A key the way names (`{key:<action>}`) comes
 * from `keymap`, the effective keymap (KEYMAP by default).
 */
export function shownOf(b: Binding, base: Binding | undefined = defaultOf(b), keymap: readonly Binding[] = KEYMAP): string {
  const way = b.way === undefined ? undefined : withKeys(b.way, keymap);
  if (b.fixed !== undefined && way !== undefined) return way;
  const keys = keysText(b, base);
  const where = b.chords.length ? (CONTEXT_WORDS[b.context] ?? '') : '';
  const said = keys ? `${keys}${where}` : '';
  if (way === undefined || (said && way === TEXT.keys.noClassic)) return said;
  return said ? `${way}${TEXT.keys.orWay}${said}` : way;
}

/**
 * `text` with each `{key:<action>}` replaced by that action's keys in `keymap` (keysText, no context words): the
 * first row of the action with a chord, else its first row ("no key" when it lost its keys). `{drag:<action>}` reads
 * the same row's buttons as drags ('Left-drag' for the select button's click), for the gestures riding on a button.
 * `{keyList:<action>}` gives the same row's keys joined by commas, for words that end the list with "or" and one more
 * way ("Enter, Numpad Enter or a left click"). An action the keymap doesn't have is left as written.
 */
export function withKeys(text: string, keymap: readonly Binding[]): string {
  return text.replace(/\{(key|drag|keyList):([A-Za-z.]+)\}/g, (whole, kind: string, action: string) => {
    const rows = keymap.filter((b) => b.action === action);
    const row = rows.find((b) => b.chords.length > 0) ?? rows[0];
    if (!row) return whole;
    if (kind === 'keyList') return row.chords.length ? [...new Set(row.chords.map(chordText))].join(TEXT.keys.listComma) : keysText(row, defaultOf(row));
    return keysText(kind === 'drag' ? { ...row, chords: row.chords.map((c) => (chordKind(c) === 'button' ? { ...c, gesture: 'drag' as const } : c)) } : row, defaultOf(row));
  });
}

// ------------------------------------------------------------------------------------------- the user's keymap

/**
 * The keymap with the user's overrides: each replaces the chords of the `base` row with the same action and context
 * (the later one when two name the same row). An override whose action or context matches no row is ignored, and so
 * is one of a fixed row. Order and every other field come from `base`.
 */
export function effectiveKeymap(overrides: readonly KeyOverride[], base: readonly Binding[] = KEYMAP): readonly Binding[] {
  return Object.freeze(
    base.map((b) => {
      if (b.fixed !== undefined) return b;
      let chords: readonly Chord[] | undefined;
      for (const o of overrides) if (o.action === b.action && o.context === b.context) chords = o.chords;
      if (chords === undefined) return b;
      return { ...b, chords: Object.freeze(chords.map((c) => ({ ...c }))), ...(ofPreview(b.context) ? { usersOwn: true as const } : {}) };
    }),
  );
}

/** The modal keymap's locks, by action: what TransformSession.modal takes for each. */
export const MODAL_LOCKS: Readonly<Partial<Record<ActionId, 'axisX' | 'axisY' | 'axisZ' | 'planeX' | 'planeY' | 'planeZ'>>> = Object.freeze({
  'transform.axisX': 'axisX', 'transform.axisY': 'axisY', 'transform.axisZ': 'axisZ',
  'transform.planeX': 'planeX', 'transform.planeY': 'planeY', 'transform.planeZ': 'planeZ',
});

/** The keys of a running move beyond its own: into a slide and the slide's, and the reach of proportional editing. */
export type ModalExtra = 'slide.start' | 'slide.even' | 'slide.flip' | 'slide.clamp' | 'transform.reachUp' | 'transform.reachDown';
export const MODAL_EXTRAS: readonly ModalExtra[] = Object.freeze(['slide.start', 'slide.even', 'slide.flip', 'slide.clamp', 'transform.reachUp', 'transform.reachDown']);

/** What each of the typed row's keys types while a transform runs: a digit, '-', '.' or 'Backspace'. */
const TYPED: Readonly<Record<string, string>> = Object.freeze({
  ...Object.fromEntries(DIGITS.map((code) => [code, code.slice(-1)])),
  Minus: '-', NumpadSubtract: '-', Period: '.', NumpadDecimal: '.', Backspace: 'Backspace',
});

/** What a key types while a transform runs (transform.typed, a fixed row), or null when it types nothing. */
export function typedOf(code: string): string | null {
  return TYPED[code] ?? null;
}

/** Whether a key begins a number where the view has its own keys as well: a digit of the top row, never the numpad's, and with `signed` a minus or a point there. */
export function beginsNumber(code: string, signed: boolean): boolean {
  return /^Digit\d$/.test(code) || (signed && (code === 'Minus' || code === 'Period'));
}

/**
 * The chords a text field keeps for its own editing, as in Blender: Ctrl with Z, Y, A, C, X and V (undo, redo, select
 * all, copy, cut, paste). A fixed list: the keymap editor shows it read-only with its reason.
 */
export const FIELD_CHORDS: { readonly chords: readonly Chord[]; readonly fixed: string } = Object.freeze({
  chords: Object.freeze(withMods({ ctrl: true }, 'KeyZ', 'KeyY', 'KeyA', 'KeyC', 'KeyX', 'KeyV')),
  fixed: TEXT.keys.fixed.field,
});

/**
 * The View pie's entry keys, by entry: 1 to 9 on the number row or the numpad. Fixed, as a floating menu's Enter and Esc
 * are: while the pie is open every key goes to it, so they never clash with the view's own.
 */
export const PIE_KEYS: readonly (readonly string[])[] = Object.freeze(
  Array.from({ length: 9 }, (_, i) => Object.freeze([`Digit${i + 1}`, `Numpad${i + 1}`])),
);

/** Renames the row a list has its focus on. Fixed, as in every list of files: it is the list's own, and only while the focus is there. */
export const RENAME_KEY = 'F2';

/** Deletes the row a list has its focus on. */
export const DELETE_KEY = 'Delete';

/** Whether this is a Mac, where the app's Ctrl shortcuts are Cmd. */
const IS_MAC = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform);

/** Whether a key or pointer event holds the app's Ctrl: Cmd on a Mac, Ctrl elsewhere. */
export function ctrlHeld(e: { ctrlKey: boolean; metaKey: boolean }, mac = IS_MAC): boolean {
  return mac ? e.metaKey : e.ctrlKey;
}

/**
 * The action a key press does, or null when no binding has it (the page leaves the key alone). `contexts` are tried in
 * order and the first with a match answers: the page passes ['edit', 'window'] in edit mode, ['object', 'window'] in
 * object mode, ['transform'] while a transform runs, main ['window']. Ctrl, Shift and Alt must match exactly, so a
 * press with Alt is only an Alt binding's; a row with `anyModifiers` matches whatever is held. The caller passes `ctrl`
 * as Ctrl, or Cmd on a Mac.
 */
export function actionFor(
  e: { code: string; ctrl: boolean; shift: boolean; alt: boolean },
  contexts: readonly KeyContext[],
  keymap: readonly Binding[],
): ActionId | null {
  for (const context of contexts) {
    for (const b of ofPreview(context) ? inPreviewOrder(keymap, context, e) : keymap) {
      if (b.context !== context) continue;
      for (const c of b.chords) {
        if (c.gesture !== undefined || c.code !== e.code) continue;
        if (b.anyModifiers || ((c.ctrl ?? false) === e.ctrl && (c.shift ?? false) === e.shift && (c.alt ?? false) === e.alt)) return b.action;
      }
    }
  }
  return null;
}

/** Whether a chord asks for Ctrl, Shift or Alt itself. */
const asksMore = (c: Chord): boolean => c.ctrl === true || c.shift === true || c.alt === true;

/**
 * Preview's rows in the order they answer `e`: first a chord that asks for the modifiers held (Classic's Shift+S sits, though S alone goes back
 * with any), then the user's own keys, which no set of the game's takes from them, then the others.
 */
function inPreviewOrder(keymap: readonly Binding[], context: KeyContext, e: { code: string }): Binding[] {
  const rows = keymap.filter((b) => b.context === context && b.chords.some((c) => c.code === e.code));
  const own = [...rows.filter((b) => b.usersOwn), ...rows.filter((b) => !b.usersOwn)];
  const more = own.map(({ anyModifiers: _, ...b }): Binding => ({ ...b, chords: b.chords.filter(asksMore) }));
  return [...more, ...own.map((b) => ({ ...b, chords: b.chords.filter((c) => !asksMore(c)) }))];
}

/** Whether two contexts are live at once: the same one, or the window's under a mode's. The layers meet only themselves. */
export function contextsOverlap(a: KeyContext, b: KeyContext): boolean {
  const mode = (c: KeyContext) => c === 'object' || c === 'edit';
  return a === b || (a === 'window' && mode(b)) || (b === 'window' && mode(a));
}

/** Whether two chords are one press: code, Ctrl, Shift, Alt and gesture (a right-drag, a right click and a right double click are three). */
export function sameChord(a: Chord, b: Chord): boolean {
  return a.code === b.code && !!a.ctrl === !!b.ctrl && !!a.shift === !!b.shift && !!a.alt === !!b.alt && a.gesture === b.gesture;
}

/** Two controls the game itself has on one key, which then works both: Classic's Q at the surgery station (dpstationsurgery.cpp:40, :52). */
const gameShares = (a: ActionId, b: ActionId): boolean => a === 'preview.panel.decontaminate' && b === 'preview.panel.physicalTherapy';

/**
 * Each pair of rows in `map` that answer one chord in contexts live at once (the same context, or the window's and a
 * mode's), as a line of text. Empty when none do.
 */
export function clashes(map: readonly Binding[]): string[] {
  const out: string[] = [];
  map.forEach((a, i) => {
    for (const b of map.slice(i + 1)) {
      if (!contextsOverlap(a.context, b.context) || gameShares(a.action, b.action)) continue;
      for (const c of a.chords) {
        if (b.chords.some((d) => sameChord(c, d))) {
          out.push(`${a.action} and ${b.action} both answer ${chordText(c)} (${a.context === b.context ? a.context : `${a.context} and ${b.context}`})`);
        }
      }
    }
  });
  return out;
}

/** Hull tool `op`'s key as the menus show it beside the tool, from `keymap`: the app menu's accelerator and the words ('Ctrl+R'); null for none. */
export function hullToolKey(op: HullToolOp, keymap: readonly Binding[]): { accelerator: string; shown: string } | null {
  const b = keymap.find((k) => k.action === HULL_TOOL_KEYS[op]);
  const c = b?.chords.find((x) => acceleratorOf(x) !== undefined);
  return c ? { accelerator: acceleratorOf(c)!, shown: chordText(c) } : null;
}
