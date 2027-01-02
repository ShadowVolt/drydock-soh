// SPDX-License-Identifier: MIT
// Every string the app shows, so that one test can read them all (test/text.test.ts). Plain strings, and makers for
// the ones built from a value.
import type { GuideStageId, GuideStepId, GuideStepWords } from './guide';
import type { HullToolOp } from './hull-tool-list';
import type { Binding, ListedActionId } from './keys';

/** What the ship run as in the game is called, everywhere (the `play` and `preview` blocks, the menus, the keys and Preferences). Drafts, all of it, for the owner's text pass. */
const PREVIEW = 'Preview';

/**
 * The 3D cursor (renderer/actions/cursor-actions.ts): Shift+right-click, View › Center Cursor and Frame All (Shift+C),
 * and the 3D Cursor menu (Shift+S, Object › 3D Cursor and Mesh › 3D Cursor), as Blender's Snap. A cursor move adds no undo step. Kept apart
 * so the action labels below read the same words (one place to change each).
 */
const CURSOR = {
  /** The submenu of the Object and Mesh menus, and the Shift+S menu's title. */
  snap: '3D Cursor',
  toSelected: 'Cursor to Selected',
  toOrigin: 'Cursor to World Origin',
  toGrid: 'Cursor to Grid',
  /** Its menu entry and its undo step. */
  selectionToCursor: 'Selection to Cursor',
  /** View › Center Cursor and Frame All. */
  centerFrame: 'Center Cursor and Frame All',
  /** Shift+right-click found no surface, no ground and no plane facing the camera under the pointer. */
  nowhere: "There's nowhere under the pointer to put the 3D cursor.",
  /** Selection to Cursor with only parts selected that can't be moved (canTransform false; since turrets move, no part type today). */
  cantMoveSelected: "The selected parts can't be moved in Drydock yet, so Selection to Cursor has nothing to move.",
  /** Selection to Cursor moved the parts that can move; `n` of the selected ones can't and stayed. */
  someStayed: (n: number) => `${n} selected ${Number(n) === 1 ? "part can't" : "parts can't"} be moved in Drydock yet and stayed where ${Number(n) === 1 ? 'it was' : 'they were'}.`,
} as const;

/**
 * The menu bar's headings and the entries it names otherwise than their actions (shared/model-menus.ts, main/menu.ts).
 * Drafts for the owner's text pass.
 */
const BAR = {
  select: 'Select',
  tools: 'Tools',
  /** The right-click entry that opens the tools at the pointer. */
  toolsAtPointer: 'Tools…',
  movingParts: 'Moving Parts',
  uv: 'UV',
  viewFrom: 'View From',
  headDoor: 'Door',
  headGear: 'Landing gear',
  headTurret: 'Turret',
  headLayout: 'Layout',
  headFurnish: 'Furnish',
  headCrew: 'Crew',
  selectEvery: 'All',
  selectNothing: 'None',
  selectInvert: 'Invert',
  selectSimilar: 'Similar…',
  selectLinked: 'Linked…',
  selectBy: 'By Surface…',
  pickRun: 'Face Run',
  unwrap: 'Unwrap…',
  seams: 'Seams…',
  packIslands: 'Pack Islands…',
  weldStitch: 'Weld…',
  uvSnap: 'Snap…',
  alignFlipTurn: 'Align…',
} as const;

/** The header's Snap button (renderer/model/transform-header.ts) and what a move says on a target, as Blender's Snapping. Drafts for the owner's text pass. */
const SNAPPING = {
  /** The header button, naming what it snaps to while it is on. */
  button: (to: readonly string[]) => (to.length ? `Snap: ${to.join(', ')}` : 'Snap: Off'),
  /** The menu's title. */
  menu: 'Snap To',
  on: 'Snap',
  grid: 'Grid Step',
  point: 'Point',
  edge: 'Edge',
  face: 'Face',
  /** The menu's second part: which place of the selection is put on the target. */
  withMenu: 'Snap With',
  closest: 'Closest Point',
  pivot: 'Pivot',
  tip: 'Snap: what a move stops at. {key:snapping.toggle} turns it on or off, and Ctrl held does the opposite.',
  /** The status line's note while a move is on a target. */
  onto: { point: 'On a point', edge: 'On an edge', face: 'On a face' },
  /** The same, where the point lands on another of its own part. */
  merges: 'On a point of the same part: the two become one',
  /** The same, where a lock keeps the move from getting there. */
  level: { point: 'Level with a point', edge: 'Level with an edge', face: 'Level with a face' },
  /** The menu's last entry: the switch itself. */
  switch: 'Snap',
} as const;

/** The header's Proportional button, as Blender's Proportional Editing. Drafts for the owner's text pass. */
const PROPORTIONAL = {
  /** The header button: off, or the falloff's name. */
  button: (shape: string | null) => `Proportional: ${shape ?? 'Off'}`,
  on: 'Proportional Editing',
  /** The falloff menu's title. */
  menu: 'Falloff',
  smooth: 'Smooth',
  sphere: 'Sphere',
  root: 'Root',
  sharp: 'Sharp',
  linear: 'Linear',
  constant: 'Constant',
  connected: 'Connected Only',
  tip: 'Proportional editing ({key:proportional.toggle}): points near the selected ones move along with them, less the farther away they are.',
  /** The status line's note during a move: how far it reaches, and how many points are in reach. */
  reach: (length: string, points: number) => `Reaches ${length}, ${points === 1 ? '1 point' : `${points} points`}. Turn the wheel to change it.`,
  /** The status line's note with Individual Origins chosen. */
  median: 'All of it goes about the median point.',
} as const;

/**
 * The header's Pivot choice (renderer/model/transform-header.ts): where G, R and S, the handles, Deform and Array turn
 * and resize about, as Blender's Pivot Point menu. Kept apart so the action labels below read the same words.
 */
const PIVOT = {
  /** The header button, naming the choice now. */
  button: (name: string) => `Pivot: ${name}`,
  /** The menu's title. */
  menu: 'Pivot Point',
  median: 'Median Point',
  individual: 'Individual Origins',
  cursor: '3D Cursor',
  active: 'Active Element',
  tip: "Pivot point: where {key:transform.rotate} and {key:transform.scale}, the handles, Deform and Array turn and resize about. A choice made during a move counts from the next one.",
  /** Active Element with no part or element active: the move went about the median. */
  noActive: 'Nothing is active, so it goes about the median point.',
  /** Individual Origins on picked points or edges: islands are made of faces. */
  medianInMode: 'Individual Origins needs selected faces, so it goes about the median point.',
} as const;

/**
 * The header's Orientation choice (renderer/view/orientation.ts): which way X, Y and Z point for G, R, S and the
 * handles, as Blender's Transform Orientation menu. Kept apart so the action labels below read the same words.
 */
const ORIENTATION = {
  /** The header button, naming the choice now. */
  button: (name: string) => `Orientation: ${name}`,
  /** The menu's title. */
  menu: 'Transform Orientation',
  global: 'Global',
  local: 'Local',
  normal: 'Normal',
  tip: "Orientation: which way X, Y and Z point for {key:transform.move}, {key:transform.rotate}, {key:transform.scale} and the handles. Global is the world's axes. Local is a linked copy's own axes as it was turned; any other part's Local is Global. Normal, in edit mode, points Z out of the selected faces; on parts it is Local. Press an axis key twice for the other orientation, and a third time to free it. A choice made during a move counts from the next one.",
  /** The choice has no axes to give here (Local on a part that isn't a turned linked copy, Normal with no picked area). */
  asGlobal: (name: string) => `${name} has no axes of its own here, so it works as Global.`,
  /** Several parts selected: one part's axes serve all of them. */
  activeOnly: "With several parts selected, they all use the active part's axes.",
  /** The tooltip with a line after it. */
  tipWith: (tip: string, note: string) => `${tip} ${note}`,
} as const;

/**
 * The Add menu's entries (shared/add-menu.ts: Shift+A, and Add in the menu bar in object mode), as Blender's Add menu.
 * Kept apart so the action labels, the panel's titles and the undo steps read the same words.
 */
const ADD = {
  box: 'Box',
  wedge: 'Wedge',
  cylinder: 'Cylinder',
  cone: 'Cone',
  sphere: 'Sphere',
  capsule: 'Capsule',
  torus: 'Torus',
  kitPiece: 'Kit Piece',
  prop: 'Prop',
  furniture: 'Furniture',
  /** Draft for the owner's text pass: the tick under the shapes that adds the next ones as Mesh parts. */
  asMesh: 'As Mesh',
} as const;

/**
 * Copy and paste of parts through the app clipboard (renderer/actions/clip-actions.ts), as Blender's Copy and Paste
 * Objects. Kept apart so the menu items and the action labels read the same words.
 */
const CLIP = {
  /** The Edit menu's name, which the menu and Copy's line read. */
  edit: 'Edit',
  copy: 'Copy',
  paste: 'Paste',
  pastePlain: 'Paste as Plain Copy',
} as const;

/**
 * The prop library's menu words (renderer/props/prop-actions.ts): Object › Prop in a library design and File › Prop
 * Library. Kept apart so the menus, the action labels and the reasons that point at them read the same words.
 */
const PROP = {
  object: 'Object',
  file: 'File',
  /** Object › Prop, the submenu. */
  menu: 'Prop',
  /** File › Prop Library, the submenu. */
  library: 'Prop Library',
  make: 'Make Prop',
  update: 'Update Prop',
  dissolve: 'Dissolve Prop',
  makeLocal: 'Make Local',
  revert: 'Revert Overrides',
  open: 'Open Prop Library',
  reload: 'Reload Library',
  relocate: 'Relocate Library',
} as const;

/** What the Checks say of one finding: what is wrong, what one notices in the game, what to do. */
export interface CauseWords {
  readonly title: string;
  readonly play: string;
  readonly fix: string;
}

const cause = (title: string, play: string, fix: string): CauseWords => ({ title, play, fix });

/** The same words for several checks. */
function each(ids: readonly string[], words: CauseWords): Record<string, CauseWords> {
  return Object.fromEntries(ids.map((id) => [id, words]));
}

const SIX_SIDES = ['port', 'starboard', 'aft', 'forward', 'below', 'aloft'];
const TOO_BIG_A_BLUEPRINT = cause(
  'Blueprint too large',
  "The game won't finalize a ship whose blueprint is over its limit.",
  'Use smaller or fewer images, and fewer faces. The Surface tab shows which images are the largest.',
);
const SIZE_IS_FINE = cause('Blueprint size', 'It is within what the game can take.', 'Nothing to do.');
const TOO_FEW_BERTHS = cause(
  'Too few berths',
  'Each berth brings one person aboard. With fewer berths than stations or guns, some have nobody at them.',
  'Add berths of the kind that is short, or leave it so if players will fill those places.',
);
const WRONG_LIGHT = cause(
  'Wrong shading',
  'They look too dark, too bright or oddly creased as the ship turns in the light.',
  'Shade those parts anew: Shade Smooth or Shade Flat, under Mesh › Shading.',
);
const BROKEN_WALKED_SPACE = cause(
  'Broken walkable space',
  'The game takes people to be outside the room at some places in it. They are stopped by nothing they can see, or slip out of the ship.',
  'Have the walkable space fitted to the room again.',
);
const LOST_TIE = cause('Tie to a deleted part', "The game won't finalize a ship with a part tied to one it doesn't have.", 'Select it and choose another part, or Nothing, under Belongs to, or delete it.');
const TOO_MANY = cause('Too many stations of one kind', "The game won't finalize the ship.", 'Delete some of them. The details name the kind and the limit.');
const WRONG_SEAT = cause('Wrong crew position at a station', 'Someone at a station sits in the floor or on air, stands in a wall, or faces away from the screen.', "Move the person's place, the seat or the screen. The details tell which it is for each station.");

/** Every check's words, by its id. */
const CAUSE_WORDS: Readonly<Record<string, CauseWords>> = {
  // ---- the blueprint
  'name-blank': cause('No ship name', "The game won't finalize a ship without one.", 'Give it a name in the Systems tab.'),
  'name-invalid': cause('Invalid ship name', 'The game takes names of up to 30 characters, without / \\ : ! | % < > & and without extra spaces.', 'Change the name in the Systems tab.'),
  'memory-size-exceeded': TOO_BIG_A_BLUEPRINT,
  'compressed-size-exceeded': TOO_BIG_A_BLUEPRINT,
  'compressed-size-near-limit': cause(
    'Blueprint size near the limit',
    'The game measures images and door states a little differently than Drydock, so it may refuse the ship.',
    'Make one image smaller, or remove some faces, to have room to spare.',
  ),
  'memory-size-high': cause('Blueprint nearly full', 'It still fits. There is little room for more.', 'Nothing to do now. Watch the size as you add images and faces.'),
  'compressed-size-high': cause('Blueprint nearly full', 'It still fits. There is little room for more.', 'Nothing to do now. Watch the size as you add images and faces.'),
  'memory-size': SIZE_IS_FINE,
  'compressed-size': SIZE_IS_FINE,
  'triangle-budget': cause('Triangle count', 'More triangles take more of the blueprint and are slower to draw.', 'Nothing to do.'),
  ...each(['ground-spawn-all', 'ground-spawn-sides'], cause('Ship built in space only', 'It is too large to be built on the ground, so order it where ships are built in orbit. It can land all the same.', 'Nothing to do, unless you want it built on the ground: then make it smaller.')),
  ...each(['skipping-remainder-of-analysis', 'skipping-detailed-analysis'], cause('Game check stopped here', 'It finds something that stops the ship and says no more. Drydock went on and checked the rest.', 'Mend what stops the ship.')),
  success: cause('No blocking problems', "The game's own checks found nothing that stops it.", 'Nothing to do.'),

  // ---- the hull
  ...each(['no-hull', 'no-hull-parts'], cause('No hull', 'Without a hull there is nothing to fly, and nothing for the systems to stand in.', 'Add a hull shape, or import a model as a hull.')),
  ...each(
    ['hull-too-big', ...SIX_SIDES.map((s) => `hull-out-of-bounds-${s}`), ...SIX_SIDES.map((s) => `model-out-of-bounds-${s}`)],
    cause('Ship too large', "It reaches past the largest size the game allows, so the game won't finalize it.", 'Scale the ship down, or bring in the parts that stand far out.'),
  ),
  ...each(
    SIX_SIDES.map((s) => `cg-outside-${s}`),
    cause('Center of gravity outside the hull', "The game takes the middle of the view for the ship's center of gravity, and the hull has to be around it.", 'Move the whole ship so that the hull surrounds the middle.'),
  ),
  'hull-separate': cause('Loose hull part', "It touches nothing else of the hull, so the game won't finalize the ship.", 'Move it until it touches the rest, or join the two with another piece of hull.'),
  ...each(['outside-hull', 'mesh-outside-hull', 'loose-part-outside-hull'], cause('Part outside the hull', "The game wants everything but the hull itself inside the hull's outline, and won't finalize the ship.", 'Move it in, make the hull reach around it, or turn it into a part of the hull.')),
  'lift-outside-hull-older-clients': cause('Lift outside the hull (old game versions)', 'The lift stands outside the hull at the stop it is stored at. The game of today accepts that.', 'Nothing to do. To please old versions too, move the lift to a stop inside the hull.'),
  'duplicate-part': cause('Duplicate part', "The game won't finalize a ship with the same part twice in one place.", 'Delete one of them.'),
  'duplicate-berth-or-path': cause('Duplicate berth or path', 'The game accepts it. Two people share the one place.', 'Nothing to do if you meant it. Otherwise delete one of them.'),
  'associated-part-missing': LOST_TIE,
  'service-panel-unassociated': cause('Service panel without a station', "The game won't finalize the ship until it does.", 'Select the panel and choose its station under Belongs to, or delete it.'),
  'hull-unstreamlined': cause('Unstreamlined hull', "Its hull is Unstreamlined. It flies at about two thirds of the speed it could have in air, and is soon lost in water or in a gas giant's thick air.", 'Set Streamlining to Atmospheric in the Systems tab. The hull gets a little heavier and stronger.'),
  'piece-inside-out': cause('Inside-out part', 'You look through its near side and see the back of its far side.', 'Turn its faces outward.'),
  ...each(['degenerate-faces', 'hull-t-junctions', 'sliver-faces'], cause('Thin or badly joined faces', 'Nothing in play. A tiny spark of light may show along such an edge.', 'Nothing to do. Clean them up if you see one.')),

  // ---- systems
  'volumes-over-hull': cause('System volumes over hull volume', "Together they are larger than the ship, so Drydock won't finalize it.", 'Fit the volumes to the hull in the Systems tab, or make the hull larger.'),
  'no-maneuver-drive': cause('No maneuver drive', "It couldn't move, and the game won't finalize it.", 'Give the maneuver drive some volume in the Systems tab.'),
  'no-power-plant': cause('No power plant', "Nothing aboard would run, and the game won't finalize it.", 'Give the power plant some volume in the Systems tab.'),
  'no-capacitor': cause('No capacitor', "It can't store any power, and the game won't finalize it.", 'Give the capacitor some volume in the Systems tab.'),
  'no-fuel': cause('No fuel', "It wouldn't fly anywhere, and the game won't finalize it.", 'Give fuel some volume in the Systems tab.'),
  'no-life-support': cause('No life support', "Nobody could breathe aboard, and the game won't finalize it.", 'Give life support some volume in the Systems tab.'),
  'life-support-inadequate': cause('Too little life support', "It can't keep as many people alive as there are berths, and the game won't finalize the ship.", 'Give life support more volume in the Systems tab, or remove some berths.'),
  'no-gravity': cause('No gravity', 'The life support has no gravity, so nobody has any weight out of an atmosphere: they drift off the floors.', 'Choose the life support with gravity in the Systems tab, unless the ship is meant to be weightless.'),
  'hangar-no-gravity': cause('Hangar without gravity', 'Without gravity aboard, a ship that lands in the hangar can stay there only while you are in an atmosphere.', 'Choose the life support with gravity in the Systems tab.'),
  'no-helm': cause('No helm', "It has no helm, and the game won't finalize a ship without one.", 'Add a helm station.'),
  'starship-no-ftl': cause('Starship without FTL drive', "It has no drive for it, so the game won't finalize it.", 'Add an engineer station with a warp or wormhole drive and give it volume, or make the ship a spaceship.'),
  'ftl-drive-inadequate': cause('FTL drive too small', "It couldn't start, and the game won't finalize the ship.", 'Give the drive more volume in the Systems tab.'),
  'ftl-drive-barely-adequate': cause('FTL drive just large enough', 'It works. A larger hull would need a larger drive.', 'Nothing to do.'),
  ...each(['multiple-wormhole-drives', 'multiple-warp-drives'], cause('Too many FTL drives', "A ship can have one warp drive and one wormhole drive. With more, the game won't finalize it.", 'Delete an engineer station, or give it another module.')),
  'ftl-capacitor-inadequate': cause('Capacitor too small for the FTL drive', "It can't hold enough power to start the FTL drive, and the game won't finalize the ship.", 'Give the capacitor more volume in the Systems tab.'),
  ...each(
    ['energy-bay-capacitor-inadequate', 'harvester-bay-capacitor-inadequate', 'tractor-beam-capacitor-inadequate'],
    cause('Capacitor too small for a bay', "It can't hold the power the bay needs to work once, and the game won't finalize the ship.", 'Give the capacitor more volume in the Systems tab, or make the bay smaller.'),
  ),
  'capacitor-inadequate': cause('Capacitor lasts under a minute', 'With the power plant off or damaged, the lights and systems go out soon after.', 'Give the capacitor more volume in the Systems tab.'),
  ...each(['energy-bay-capacitor-once', 'harvester-bay-capacitor-once'], cause('Capacitor holds one bay use', 'The capacitor holds enough for one full use. After each, the bay has to wait until it is charged again.', 'Give the capacitor more volume in the Systems tab, if once is too little.')),
  'power-plant-inadequate': cause('Power plant too small', 'It makes less power than the ship uses standing still, so the capacitor slowly empties and the systems stop.', 'Give the power plant more volume in the Systems tab, or make life support, sensors, shields or the maneuver drive smaller.'),
  'warp-not-sustained': cause('Warp not sustained', 'The warp drive uses power faster than it comes back, so warp ends by itself after a while.', 'Give the power plant or the capacitor more volume in the Systems tab. The details tell which one is short.'),
  'vertical-acceleration-weak': cause('Weak vertical thrust', 'On a world with ordinary gravity it rises slowly or not at all.', 'Give the maneuver drive more volume in the Systems tab, or make the ship lighter.'),
  'engineer-needed': cause('No engineer station', 'Power plant and maneuver drive are over 100 m³ together, so thrust, turning and power slip below full until someone at an engineer station tunes them. At worst most of the thrust is gone, a quarter of the power and a fifth of the turning.', 'Add an engineer station, or bring the two down to 100 m³ together.'),
  'sensor-no-station': cause('Sensors without a station', "They have volume but no sensor station, and the game won't finalize the ship.", 'Add a sensor station, or set the sensor volume to zero.'),
  'sensor-no-volume': cause('Sensors without volume', 'There is a sensor station, but the sensors have no volume.', 'Give the sensors some volume in the Systems tab.'),
  'shield-no-station': cause('Shields without a station', "They have volume but no shield station, and the game won't finalize the ship.", 'Add a shield station, or set the shield volume to zero.'),
  'shield-no-volume': cause('Shields without volume', 'There is a shield station, but the shields have no volume.', 'Give the shields some volume in the Systems tab.'),
  'bay-needs-sensor': cause('Weapons without sensors', "Weapon bays need sensors to lock on to a target, and the game won't finalize the ship without them.", 'Add a sensor station and give the sensors some volume.'),
  'weapon-bay-no-volume': cause('Weapon bay without volume', "It has no volume, so it can't fire, and the game won't finalize the ship.", 'Give the bay some volume in the Systems tab, or delete its station.'),
  ...each(['too-many-command-stations', 'too-many-transporters', 'too-many-stations-of-type', 'too-many-turrets'], TOO_MANY),
  'transporters-share-room': cause('Two transporters in one room', "The game allows one a room and won't finalize the ship.", 'Move one into a room of its own.'),
  'transporter-not-working': cause('Incomplete transporter', 'It lacks its transporter module, its pads, or the sensors that give it range, so nobody can beam in or out.', 'Give it what is missing. The details tell which it is.'),
  'transporter-pad-no-room': cause('Blocked transporter pad', "A transporter's pad stands where there is no room. The game puts people there all the same. They can't get into a room, and in space a player without a closed suit suffocates.", "Move the pads onto the floor of the transporter's room. The details tell which pads."),
  'laid-on-edge': cause('Part on edge in the floor', 'Whoever or whatever the game puts there is tipped over with it and half under the floor. Earlier versions of Drydock could place them this way for Claude.', 'Place it flat on the floor.'),
  'hold-no-access': cause('Cargo hold without access', 'The ship has a hold, but players can open it only in a room that is set to be a hold, and there is none.', 'In the Interior tab under Furnish, click Storage, then a room people can walk into.'),
  'no-mission-status': cause('No Mission Status display', 'The time to arrival shows at the helm and nowhere else.', 'Nothing to do. A Mission Status display or a console elsewhere would show it too.'),

  // ---- rooms
  'no-room-voids': cause('No walkable room', "It has no room with a walkable space, and the game won't finalize it.", 'Make a room inside the hull.'),
  'room-not-walked': cause('Room without walkable space', 'It looks like a room, but the game knows of no floor or air in it.', 'Have its walkable space fitted to the room again. If it is only to look at, set it to have no walkable space.'),
  'void-not-closed': BROKEN_WALKED_SPACE,
  'void-not-planar': cause(
    'Bent side of a walkable space',
    "Near the bend, the game may take people to be outside the room, or let them through. Its own report calls this an error, and finalizes the ship all the same.",
    'Split the bent faces into triangles, or have the walkable space fitted to the room again.',
  ),
  ...each(['walked-faces-coincide', 'walked-stacked', 'void-shell-open'], cause('Overlapping or open walkable space', 'The game takes people to be outside the room at some places in it, where they get stopped or fall.', 'Have the walkable space fitted to the room again.')),
  'patch-gap': cause('Seam gap in a walkable space', 'Someone who walks over the seam is outside the ship for a moment, and is left behind in flight.', 'Have the walkable space fitted to the room again.'),
  'void-faces-not-planar': cause('Slightly bent side of a walkable space', 'It finalizes the ship all the same, and the bend is too slight to notice.', 'Nothing to do.'),
  'environment-void': cause('Environment void', 'It is meant for buildings. The game calls it an error, and finalizes the ship all the same.', 'Delete it.'),
  'void-past-wall': cause('Walkable space past a wall', "The walkable space reaches through the wall there, so their view goes through it, and they see what is behind.", "Set the room's walkable space back inside its walls."),
  'void-without-room': cause('Walkable space without a room', "Drydock can't tell whether it stays inside its room. Doorways and lift shafts are often like this on purpose.", 'Nothing to do if you meant it.'),
  'walked-off-ship': cause('Open edge to the outside', 'In flight, whoever does is left behind in space.', 'Use Add Outer Barrier, which puts a barrier around the room.'),
  'floor-on-room-below': cause('No slab between floors', 'Nothing lies between this floor and the room below it, so whoever steps on it drops down.', 'Leave a slab between the two rooms, or lay a barrier in the floor.'),
  'floor-thin': cause('Thin floor', 'The game sees through a floor this thin. Crew may set out for a path in the other room, which they never reach.', 'Make the slab between the rooms thicker, or lay a barrier floor in it.'),
  'walked-short': cause('Mismatched walkable space', 'Part of the room has no floor or air for the game, or two in one place, so people fall or float there.', 'Have the walkable space fitted to the room again.'),
  'rooms-apart': cause('Gap between rooms', 'People are stopped where one room is cut out of the other.', 'Have the walkable space of the outer room fitted to it again.'),
  'trim-short': cause('Half-trimmed room', 'The walls are trimmed to the hull and the walkable space is not, so people can walk out through the hull.', 'Trim the room again.'),
  'platform-outside': cause('Platform outside its room', 'The part of it past the room holds nobody.', 'Move the platform back into the room, or make it smaller.'),
  'room-not-checked': cause('Room not fully checked', "Drydock couldn't work out some checks of the room, so problems of it may be missing from this list.", 'Move or change the room a little, and it is checked again.'),
  'filled-kept': cause('Room not following its hull part', 'The hull part has changed and the room has not, so its walkable space no longer keeps to the hull.', 'Change the part until it can be a room again, or draw the room by hand.'),
  'rooms-gap': cause('Separated rooms', "Nobody can walk from one to the other: their connection couldn't follow when a room moved.", 'Move the room back, draw the hallway another way, or delete the connection.'),
  'rooms-overlap': cause('Overlapping rooms', "Whoever stands there may get the other room's light and name, and its gravity where that differs.", 'Move one of them, or put the inner room inside the outer one.'),
  'corridor-folds': cause('Self-crossing hallway', 'Its walls stand in its own way there, and people can fall out of it.', 'Move its corners, make it narrower, or draw it again.'),
  'steps-not-walked': cause('Blocked stairs or slope', 'People fall through or are stopped on the way, and crew sent there never arrive.', 'Delete the steps and add them again, or move what stands in the way.'),
  'barrier-tied': cause('Barrier tied to a door or gear', 'They are tied to a door or to landing gear. The game never lets such a barrier stop anyone, so people walk through it at all times.', 'To untie a barrier that should stop people, turn on Show Game Parts, select it and choose Nothing under Belongs to. A shut door needs none: it stops people by itself.'),
  'barrier-past-hull': cause('Barrier outside the hull', "It is outside the ship's box, where the game doesn't test barriers, so people walk through it.", 'Move it in, or make the hull reach around it.'),
  'room-void-no-group': cause('Room without a name', "You can't sit down at a station in a room without a name. Only the crew can.", 'Give the room a name.'),
  ...each(['room-mesh-no-group', 'lift-no-group', 'window-no-group'], cause('Wall, window or lift without a name', "The game goes by names: without one, they don't share their room's light.", 'Give each the name of its room.')),
  'room-named-hull': cause('Room named “Hull”', 'The game keeps that name for the hull itself, so nobody can be sent to this room by name.', 'Give the room another name.'),
  'kit-unlit': cause('Furniture without room light', 'It is lit as if it stood outside, and stays the same when the lights are dimmed.', "Give its room a Room part, or put the furniture into a room that has one."),
  'room-turned-unlit': cause('Dark floors in a turned room', "The game lights everything from the ship's own up, so floors that face another way get little light.", 'Use Bake Room Light.'),
  'room-no-way-in': cause('Room without an entrance', 'No door, opening, stairs, ladder, ramp or lift leads into it.', 'Put a door in a wall that it shares with another room.'),
  'room-dark-ceiling': cause('Dark ceiling', "The game's room light comes from above only, so a plain ceiling that doesn't glow stays black.", 'Use Add Ceiling Glow, or hang a lamp in the room with its lit face down.'),
  'pieces-cross': cause('Crossing pieces', 'It looks wrong where one comes out of the other, and faces that lie on each other flicker.', 'Move one of them, or leave it if you meant it.'),
  'wall-gap': cause('Wall gap', 'You look through it into the space behind the wall, or out of the ship.', 'Move their edges together.'),
  'face-turned': cause('Reversed surface', "The game doesn't draw a face from behind, so it can't be seen from here.", 'Turn the piece round, so that its front faces the room.'),
  'room-outgrown': cause('Changed part out of place in its room', 'The room changed after you made it by hand, so walls, floor or walkable space no longer meet.', 'Let Drydock keep the part again, or change it by hand.'),
  'floor-not-meant': cause('Hidden ledge in a floor', 'Somewhere in the room the walked floor has a small ledge, and nothing there looks like one.', 'Have the walkable space fitted to the room again, or draw it as a step.'),
  'void-state-only': cause('Space tied to a door or gear', 'People can stand in it only then. Ways out beside landing gear are often made like this.', 'Nothing to do if you meant it. Otherwise turn on Show Game Parts, select the space and choose Nothing under Belongs to.'),
  'launcher-exit-inside': cause('Launcher exit inside the hull', 'What it launches flies into the ship.', 'Move its exit out past the hull.'),
  'launcher-door-shared': cause('Shared launcher door', 'The game opens the door for one of them only.', 'Give each launcher a door of its own.'),
  'runway-no-spot': cause('Runway without a parking spot', 'The runway brings them to a free parking spot of their kind, and there is none.', 'Add a parking spot for space vehicles or rockets.'),
  'parking-not-in-room': cause('Parking spot outside a room', 'Vehicles park only inside a room, and no room is over this spot.', 'Put the spot on the floor of a room.'),

  // ---- doors, ramps and lifts
  'void-gap': cause('Doorway gap', 'Between the two rooms lies a stretch that belongs to neither, and it is as solid as the hull.', 'Make the door again, or stretch the walkable spaces until they meet in the doorway.'),
  'door-open-no-room-void': cause('Doorway without its own space', 'People get through, as the rooms meet there. The door may shut on them, and takes its light from no room.', 'Nothing to do if the door works for you. Making the door again gives it one.'),
  'door-no-open-state': cause('Door without an open position', 'It has no open position.', 'Give it a motion with Moving Parts › Edit Motion, or make it a door that is only for show.'),
  'no-doors': cause('No doors', 'People walk freely from room to room.', 'Nothing to do if you meant it.'),
  ...each(['hull-door-open-no-hull-void', 'hull-door-outside', 'hull-door-not-boardable'], cause('Hull door without outside access', 'Someone standing outside is stopped by the hull, has no floor to step on, or finds no switch in reach.', 'Make the door again as an entrance, which gives it its way in, its floor and its switches.')),
  ...each(['door-no-collision', 'door-shut-void-passes'], cause('Shut door without collision', "The game finds nothing solid there, though the door is seen to be shut.", 'Make the door again.')),
  ...each(['door-switch-origin', 'door-switch-unset', 'door-switch-unreachable'], cause('Door switch out of reach', "Nobody can open or shut the door from that side by hand.", 'Put a switch on each side of the door, at the height of a hand.')),
  'door-switch-far': cause('Automatic door switch too far away', 'It opens for people who come near its switches, and these are too far from the way through. People stop at the shut door.', 'Move a switch nearer to the middle of the doorway.'),
  'remote-door-no-inside-path': cause('Hangar door without inside remote', 'The door answers a remote from outside, but not from a ship inside.', 'Add a crew path through the door that ends in the hangar, tied to the open door.'),
  'door-leaf-hits': cause('Door movement through a part', 'As it opens or shuts, you see it pass through a wall, a console or another door. It still works.', 'Change how it moves with Moving Parts › Edit Motion, or move what is in its way.'),
  'door-wall-uncut': cause('No opening behind a door', 'The door works, but the wall behind it has no opening.', 'Cut an opening in the wall behind the door.'),
  'door-state-empty': cause('Invisible shut door', 'The doorway looks open, and yet people are stopped in it.', 'Give the door its motion again with Moving Parts › Edit Motion.'),
  'door-states-missing': cause('Door without in-between positions', 'It goes from shut to open in one step or a few, as most doors made in the game do.', 'Nothing to do. For a smooth door, use Moving Parts › Edit Motion.'),
  'door-leaf-outside-wall': cause('Door in front of its wall', "Open, it stands before the wall and not inside it.", 'Nothing to do if you like it so. A pocket in the wall would hide it.'),
  'doorway-low': cause('Low doorway', 'Whoever walks through sees the inside of the wall over the door for a moment.', 'Raise the top of the doorway, or lower the floor there.'),
  'door-low': cause('Low opening', 'People walk through, but see the wall over it from inside for a moment.', 'Make the opening taller, unless it is meant for crawling.'),
  'low-headroom': cause('Low ceiling', 'People walk on with their eyes in the ceiling or just below it. Nothing in the game makes them duck.', 'Raise the ceiling, unless the room is meant for crawling.'),
  'door-narrow': cause('Narrow door', 'People get through a door of any width in the game.', 'Nothing to do.'),
  'ramp-side-step': cause('Walkable air beside a ramp', 'Whoever steps off its side stays in the air, still aboard, until they step back or walk on.', 'Make the ramp again with Drydock, or make the hull reach along its sides.'),
  'ramp-boarding-snap': cause('Sudden step at a ramp', "At its foot their feet are set onto the ramp's floor at once.", 'Make the ramp again with Drydock, so that it meets the ground.'),
  'ramp-boarding-air': cause('No floor beside a ramp', 'They count as aboard there. It looks the same as standing on the ground.', 'Nothing to do.'),
  ...each(['lift-no-stops', 'lift-stop-no-door', 'lift-door-no-stop'], cause('Lift stop and door mismatch', "Each stop of a lift needs a door of the same name, and each lift door a stop. The game won't finalize the ship.", 'Give the door and the stop the same name, or delete the one that is left over.')),
  'lift-stop-name-twice': cause('Duplicate lift stop name', 'Both have a stop of the same name, and the game gives both the same door.', 'Give each stop a name of its own, and its door the same name.'),
  ...each(['lift-doorway-in-car', 'lift-doorway-idle'], cause('Lift doorway inside the car', "It doesn't move while someone is in one of its doorways, and here someone standing in the car, or at their post, can be.", "End the doorway at the car's wall, and keep posts out of it.")),

  // ---- crew
  'no-paths': cause('No crew paths', 'There are no crew paths, so they stay where they are unless they see where they are going.', 'Use Interior › Lay Crew Paths.'),
  ...each(['path-blocked-both-ends', 'path-end-blocked'], cause('Blocked crew path end', "The game won't finalize the ship.", 'Move the end into a room, or lay the crew paths again with Interior › Lay Crew Paths.')),
  'network-split': cause('Separate crew path networks', 'The crew paths there join nothing else, so whoever is on one side never gets to the other.', 'Use Interior › Lay Crew Paths, or join the ends of the paths.'),
  'room-node-dead-end': cause('Dead-end crew path', 'The path nearest to them leads nowhere, and the game never tries another.', 'Use Interior › Lay Crew Paths, or join that path to the rest.'),
  'room-no-crossing': cause('No crew path across a room', 'They come in at one door, and no path leads on to the others.', 'Use Interior › Lay Crew Paths, or add a path from door to door.'),
  'lift-stop-dropped': cause('Lift stop without a crew path', "They never ride to it or from it. Players can still use it.", 'Give the door at that stop a crew path into the car, tied to the open door.'),
  'station-unreachable': cause('Unreachable station', 'Nobody but a player will ever sit there.', 'Use Interior › Lay Crew Paths, or end a path in sight of the station.'),
  'berth-unreachable': cause('Unreachable berth', 'Whoever sleeps there never gets to work, and nobody goes there to sleep.', 'Use Interior › Lay Crew Paths, or end a path in sight of the berth.'),
  'post-unreachable': cause('Unreachable post', 'Nobody will ever stand there.', 'Use Interior › Lay Crew Paths, or end a path in sight of the post.'),
  'path-near-miss': cause('Gap between crew paths', "To the game they don't meet at all, so crew never step from one to the other.", 'Snap their ends together.'),
  'room-uncovered': cause('Crew paths out of sight in a room', 'From a good part of it they see no path to follow, so whoever ends up there stays.', 'Use Interior › Lay Crew Paths, or end a path where it can be seen from there.'),
  'room-coverage-unchecked': cause('Unchecked tilted room', "Its floor isn't level, so Drydock can't tell where people stand in it.", 'Nothing to do, unless you see crew get stuck there.'),
  'path-through-solid': cause('Crew path through something solid', 'A crew path leads through a wall, a barrier or the hull.', 'Lay the path around it, or use Interior › Lay Crew Paths.'),
  'door-path-end-in-door-void': cause('Crew path end in a shut doorway', 'Their path ends in the doorway itself, which is solid while the door is shut, and a path there is not tied to the door or none leads on.', "Move the end of the path out of the doorway, into the room, or tie every path that meets there to the open door."),
  'hatch-crossed-open': cause('Crew path over an open hatch', 'Their path crosses the hatch and is tied to it, so they open it first and then step on.', 'Lay the path around the hatch, or untie it.'),
  'door-path-untied': cause('Crew path not tied to its door', 'They walk up to it and stop, as their path is not tied to the door.', "Tie the path to the open door."),
  'decor-door-blocks-path': cause('Crew path through a decorative door', 'Their path leads through it, and they stop there while it is shut.', 'Make it an ordinary door, or one for show that opens by itself.'),
  'door-no-path': cause('Door without a crew path', 'No crew path leads through it, so they take another way between the two rooms, or none.', 'Use Interior › Lay Crew Paths, or add a path through the door.'),
  'door-unused': cause('Door for players only', 'No crew path leads through it. A door of a hangar or one for show needs none.', 'Nothing to do if you meant it.'),
  'exit-unreachable': cause('No crew path out of the ship', 'No crew path leads out, so crew and passengers stay aboard. Players can still walk out.', 'Add a crew path from the inside out through a hull door, or down a ladder.'),
  'no-hull-doors': cause('No entrance', 'The ship has no hull door and no transporter.', 'Add an entrance.'),
  'no-walk-exit': cause('No landing gear', 'It has no landing gear, so there may be nothing to walk out to.', 'Nothing to do if people come and go another way.'),
  'ladder-points-down': cause('Upside-down ladder', 'The ladder is stored with its top as its foot.', "Swap the ladder's two ends."),
  'weightless-climb': cause('Crew climb without gravity', 'Their path rises through a weightless room, and without a floor to walk on they only push themselves along level.', 'Use a ladder there, or give the room gravity.'),
  'seat-arrival': cause("Crew path end outside a seat's space", 'Their path ends outside the walkable space their seat is in, so the game thinks they have not arrived.', "End a path in the same walkable space as the seat, or make the two into one."),
  'lift-no-backup': cause('Lift without a second way', 'If it is damaged, crew are cut off from the floors it serves.', 'Nothing to do. A ladder or stairs beside it would be a second way.'),
  'no-captain-berth': cause("No captain's berth", 'The captain has no place of their own aboard.', "Add a captain's berth."),
  'no-officer-berth': cause("No officer's berth", "An officer can't be brought aboard.", "Add an officer's berth."),
  'crew-berths-short': TOO_FEW_BERTHS,
  'troop-berths-short': TOO_FEW_BERTHS,
  ...each(['too-many-citizen-posts', 'too-many-troop-posts', 'too-many-livestock-posts'], cause('Too many posts', "The game allows a set number, for troops one a berth, and won't finalize the ship.", 'Delete some posts. The details tell how many.')),
  'livestock-posts-random': cause('More than two livestock posts', 'With more than two, the game picks two by chance.', 'Nothing to do.'),
  ...each(
    ['operator-in-wall', 'operator-seated-at-floor', 'operator-no-seat', 'operator-off-floor', 'operator-faces-away', 'operator-screen-hidden', 'operator-below-screen', 'operator-below-window'],
    WRONG_SEAT,
  ),

  // ---- landing gear
  'gear-out': cause('Landing gear in pieces', "Its pieces are out to be worked on, so Drydock won't finalize the ship.", 'Put the pieces back into the gear, or delete them to leave the gear as it was.'),
  'gear-refused': cause('Landing gear stored folded', "It is stored folded, where it doesn't touch the hull, so the game won't finalize the ship.", 'Use Store Gear Landed. Every new ship starts that way.'),
  'gear-blocks-way': cause('Landing gear in the way out', 'Whoever leaves the ship there walks into it. The game takes gear to be thicker than it looks.', 'Move the gear or the way out, or split gear with several legs into one part for each.'),
  'gear-no-obstruction': cause('Landing gear without collision', 'The game has no solid shape for it.', "Have the gear's solid shapes made."),
  'gear-below-hull': cause('Hull below the landing gear', 'Something hangs lower than the landing gear, so it stands on the ground or sinks into it.', 'Make the gear longer when landed, or raise what hangs below it.'),
  'gear-uneven': cause('Uneven landing gear', 'The ship stands level on its longest leg, and the others end above the ground.', 'Make the legs end at one height.'),
  'gear-flying-apart': cause('Folded landing gear apart from the hull', 'In flight it is seen next to the hull, touching nothing.', 'Change how the gear folds, so that it ends in or against the hull.'),
  'gear-covers-opening': cause('Folded landing gear over an opening', 'In flight there is nothing to see through the window but gear, or the door is blocked.', 'Change where the gear ends when folded, or move the window or door.'),
  'gear-through-hull': cause('Landing gear movement through the hull', 'You see it go through a wall on its way. It still works.', 'Widen the bay, or change how the gear folds.'),
  'gear-pieces-cross': cause('Crossing landing gear pieces', 'You see it as the gear folds or while it stands. It still works.', 'Change when or how one of them moves.'),
  'gear-step-old': cause('Outdated landing gear step', 'A step you shaped by hand no longer fits the way the gear moves now.', 'Let Drydock make the step again, or shape it to fit.'),

  // ---- turrets
  'turret-no-module': cause('Turret without a weapon', "The game won't finalize the ship until it has.", 'Select the turret and choose its module.'),
  'turret-no-screen': cause('Turret without a gunner screen', 'It has no screen for a gunner to sit at, so it never turns and never fires.', 'Give the turret a gunner.'),
  'turret-shots-unknown': cause('Turret without a line of fire', 'Its axes or its line of fire are not set, so its shots go nowhere sensible.', "Set the turret's points in its panel."),
  'turret-view-turned': cause('Upside-down gunner view', 'The turret was mirrored in the game. Its view hangs over, and a crew gunner turns away from the target.', "Turn the turret's view the right way up."),
  'turret-piece-out': cause('Missing turret piece', "It fires all the same, but its base or its gun can't be seen.", 'Put the piece back into the turret, or make a new one.'),
  'turret-unused-frames': cause('Unused turret pictures', 'They only take up room in the blueprint.', 'Remove them.'),

  // ---- the look
  'face-empty-slot': cause('Faces without a texture', 'Their place in the palette is empty, so they show plain.', 'Give them a texture, or fill that place in the palette.'),
  'texture-library-unknown': cause('Unknown texture', 'The faces that use it show plain.', 'Choose another texture for that place in the palette.'),
  ...each(['image-over-designer-limit', 'image-over-write-limit'], cause('Image too large', 'The game makes it smaller, so it looks less sharp than here.', 'Use an image of 2048 pixels a side or less.')),
  'effect-unknown': cause('Unknown effect', 'The faces that use it show no effect.', 'Choose another effect for them.'),
  'image-undecodable': cause('Unreadable image', 'It may show in the game all the same.', 'Nothing to do if it looks right in the game. Otherwise put the image in again.'),
  'texture-state-unreadable': cause('Unreadable part position', "So the textures there weren't checked.", 'Nothing to do if it looks right in the game.'),
  'normal-against-facing': WRONG_LIGHT,
  'normals-stale': WRONG_LIGHT,
  'inconsistent-winding': cause(
    'Faces turned opposite ways',
    'Two faces meeting at an edge face opposite ways, so some vanish from outside or show dark creases.',
    'Flip the backwards faces, then shade them anew under Mesh › Shading.',
  ),
  'ragged-seam': cause(
    'Ragged seam',
    'The edge of a cut or a union runs in small teeth where it should be straight. You see it close up.',
    'Make the cut or the union again, or merge the points that stand off the line into the next ones.',
  ),
  'thin-wedges': cause('Thin wedges', 'Long, narrow faces side by side catch the light as a fan of streaks.', 'Shade the part anew: Shade Smooth, under Mesh › Shading.'),
  'flat-bands': cause('Flat bands', 'A round wall shows flat stripes, while the rest of the part is smooth.', 'Pick the faces of that wall and use Shade Smooth, under Mesh › Shading.'),
  'light-breaks': cause('Shading line', 'A line shows in the light where the surface has no edge.', 'Shade the part anew: Shade Smooth, under Mesh › Shading.'),
};

/** The app's words, by place; TEXT below adds the keymap's. */
const BASE = {
  app: {
    name: 'Drydock',
    /** A worker's file isn't the one built with this copy of Drydock (src/main/worker-pins.ts): shown at start, then it quits. */
    changedFiles:
      "Some of Drydock's program files have changed since this copy was built, so Drydock won't run them. Install Drydock again, or, from a checkout, build it again.",
  },
  units: {
    m: 'm',
    ft: 'ft',
    metres: 'Meters',
    feet: 'Feet',
    notALength: (typed: string) => `"${typed}" isn't a length. Type a number, with m or ft after it for the other unit.`,
  },
  menu: {
    ...BAR,
    file: PROP.file,
    edit: CLIP.edit,
    view: 'View',
    units: 'Units',
    help: 'Help',
    quit: 'Quit',
    new: 'New',
    open: 'Open…',
    openInNewWindow: 'Open in New Window…',
    openFolder: 'Open Folder…',
    import: 'Import…',
    export: 'Export…',
    save: 'Save',
    saveAs: 'Save As…',
    /** File › Finalize… and File › Save to Library…. Draft for the owner's text pass. */
    shipProperties: 'Ship Properties',
    finalize: 'Finalize…',
    saveToLibrary: 'Save to Library…',
    bringBackNotes: 'Restore Notes…',
    close: 'Close Tab',
    undo: 'Undo',
    redo: 'Redo',
    copy: CLIP.copy,
    paste: CLIP.paste,
    pastePlain: CLIP.pastePlain,
    undoThis: (what: string) => `Undo ${what}`,
    redoThis: (what: string) => `Redo ${what}`,
    repeatLast: 'Repeat Last',
    undoHistory: 'Undo History…',
    /** Door › Edit Motion…, and the door rows' button. */
    editMotion: 'Edit Motion…',
    search: 'Search…',
    frameAll: 'Frame All',
    frameSelected: 'Frame Selected',
    front: 'Front',
    back: 'Back',
    right: 'Right',
    left: 'Left',
    top: 'Top',
    bottom: 'Bottom',
    flip: 'Opposite Side',
    ortho: 'Perspective / Orthographic',
    /** The View pie's projection entry names the mode it switches to, so the label stays short. */
    toOrtho: 'Orthographic',
    toPerspective: 'Perspective',
    saveImage: 'Save View as Image…',
    /** View › Animate Effects: plays or pauses the surface effects, a setting kept between sessions (Surface A Task 6). Draft for the owner's text pass. */
    animateEffects: 'Animate Effects',
    /** View › Show Game Parts, and the app menu of the Interior tab's own actions. Drafts for the owner's text pass. */
    gameParts: 'Show Game Parts',
    interior: 'Interior',
    /** View › View Pie… (`), as Blender's View pie: the views round the pointer, for a keyboard without a numpad. */
    viewPie: 'View Pie…',
    keys: 'Keys and Mouse',
    connectClaude: 'Connect AI Assistant…',
    /** Help › About Drydock, last in the Help menu. */
    about: 'About Drydock',
    letClaudeConnect: 'Claude Code connection',
    /** Edit › Preferences…, last in the Edit menu. */
    preferences: 'Preferences…',
    devTools: 'Developer Tools',
    /**
     * The Object menu (object mode) and the Mesh menu (edit mode), after View in the app menu and at the pointer on a
     * right click in the Model tab, as Blender's header and context menus. An entry ending in "…" opens a menu of its own.
     */
    object: PROP.object,
    mesh: 'Mesh',
    /** The Add menu after View in object mode on the Model tab, and the title of Shift+A's menu (as Blender's Add). */
    add: 'Add',
    /** Object › Prop in a prop library: Make Prop from Selection, Update Prop from Selection, Dissolve Prop. */
    prop: PROP.menu,
    /** File › Prop Library: Open Prop Library, Reload Library and Relocate Library…. */
    propLibrary: PROP.library,
    /** File › Prop Library › Relocate Library…: it asks for the file first. */
    relocateLibrary: `${PROP.relocate}…`,
    objectDelete: 'Delete',
    /** Object › Duplicate (Shift+D), Duplicate Linked (Alt+D) and Unlink, as Blender's Duplicate Objects, Duplicate Linked and Make Single User. */
    objectDuplicate: 'Duplicate',
    objectDuplicateLinked: 'Duplicate Linked',
    objectMirrorTwin: 'Mirror Copy',
    mirrorTwinStep: 'mirror copy',
    makeWindow: 'Make Window',
    objectUnlink: 'Unlink',
    /** Object › Join (Ctrl+J) and Separate by Loose Parts, as Blender's; Mesh › Separate… (P) opens Separate's menu. */
    objectJoin: 'Join',
    objectSeparateLoose: 'Separate by Loose Parts',
    meshSeparate: 'Separate…',
    /** Mesh › Extrude (E), as Blender's: a strip grows out of picked edges, or a new segment out of picked faces, and follows the pointer. */
    meshExtrude: 'Extrude',
    /** Mesh › Select More and Select Less (Ctrl+Numpad + and -, or Ctrl+= and Ctrl+-), as Blender's. */
    selectMore: 'Select More',
    selectLess: 'Select Less',
    /** Their undo steps (Unlink's is core's own label). */
    duplicateStep: 'Duplicate',
    duplicateLinkedStep: 'Duplicate Linked',
    /** Duplicate Linked with parts that can't be linked among those selected: they were copied on their own. */
    notLinked: 'Only Hull and Mesh parts can be linked duplicates, so the other parts were copied on their own.',
    meshDelete: 'Delete…',
    meshMerge: 'Merge…',
    meshDissolve: 'Dissolve…',
    /** Object › Delete's undo step. */
    deleteStep: 'Delete',
    /** Object › Show/Hide, as Blender's: H, Shift+H and Alt+H, then Drydock's lock (the game's own part flags). Mesh › Show/Hide
     * in edit mode uses the first three labels. */
    showHide: 'Show/Hide',
    /** Mesh › Join Faces, and Join Flat Faces in the Mesh and Object menus. Drafts for the owner's text pass. */
    joinFaces: 'Join Faces',
    joinFlatFaces: 'Join Flat Faces',
    /** Mesh › Shading: Shade Smooth, Shade Flat, Mark Sharp and Clear Sharp. */
    shading: 'Shading',
    /** Mesh › Lines and Areas: what the picked points, lines and areas are. */
    bodyShape: 'Shape',
    hideSelected: 'Hide Selected',
    hideUnselected: 'Hide Unselected',
    showHidden: 'Show Hidden',
    lockSelected: 'Lock Selected',
    unlockAll: 'Unlock All',
    /** Their undo steps, the same names as core's setPartFlags gives them. */
    hideStep: 'Hide Parts',
    showStep: 'Show Parts',
    lockStep: 'Lock Parts',
    unlockStep: 'Unlock Parts',
    /** View › Local View (Numpad / or /). */
    localView: 'Local View',
    /** View › As in Game and Ship State…: the ship as it is seen once it is built, and what happens to it (renderer/view/game-look.ts). */
    asInGame: 'As in Game',
    shipState: 'Ship State…',
    /** View › Form: the ship's shape alone, in one gray (renderer/view/form-look.ts). */
    form: 'Form',
    /** View › Wireframe (Shift+Z), X-Ray (Alt+Z) and Face Orientation, as Blender names them. */
    wireframe: 'Wireframe',
    xray: 'X-Ray',
    faceOrientation: 'Face Orientation',
    /** View › Floor View, Floor Up (Page Up), Floor Down (Page Down), Height Cut and Clipping Box (Alt+B): the cuts. */
    floorView: 'Floor View',
    floorUp: 'Floor Up',
    floorDown: 'Floor Down',
    heightCut: 'Height Cut',
    clipBox: 'Clipping Box',
    /** View › Stand Here (Alt+double-click a floor) and Walk Navigation (Shift+`): the camera moves. */
    standHere: 'Stand Here',
    walk: 'First-Person View',
    /** View › Preview (F5). */
    preview: PREVIEW,
    /** Why a grayed entry is grayed (the right-click menu's tooltip; the app menu can't show it). */
    needsParts: 'Select a part first.',
    needsLinked: 'Select a linked duplicate first.',
    /** The right click's row in the Keys and Mouse list. */
    contextRow: {
      what: 'Opens the Object menu at the pointer in object mode, or the Mesh menu in edit mode. {key:nav.orbit} turns the view, and {key:nav.pan} slides it.',
    },
  },
  /** Hide, show and lock in object mode, and local view (renderer/view/part-flags.ts). */
  flags: {
    /** Shift+H with every shown part selected. */
    nothingToHide: 'Every shown part is selected, so there is nothing else to hide.',
    /** Alt+H with no part hidden. */
    nothingHidden: 'No part is hidden.',
    /** Unlock All with no part locked. */
    nothingLocked: 'No part is locked.',
    /** Local view with nothing selected. */
    localNeedsParts: 'Select parts for local view.',
  },
  /** The view's display modes (renderer/view/display-modes.ts): the header's toggles, and the Keys and Mouse list's rows. */
  display: {
    /** The header's toggles: their words, and their tooltips. */
    asInGame: 'As in Game',
    form: 'Form',
    wireframe: 'Wireframe',
    xray: 'X-Ray',
    faceOrientation: 'Face Orientation',
    asInGameTip: "As in Game: draws the finished ship. Every room has its own light, windows glow, and screens and names show what they show in flight. Parts only the designer shows, such as spots and light bulbs, are out of sight (View › As in Game).",
    formTip: 'Form: draws everything in one gray, with light that comes along as you turn the view and a dark line where the surface bends. It shows what the shape alone does, with no paint (View › Form).',
    wireframeTip: "Wireframe: draws each part's edges with no faces, so clicks and boxes reach the parts behind ({key:view.wireframe} or View › Wireframe).",
    xrayTip: 'X-Ray: draws the faces see-through, so clicks and boxes take the parts behind too ({key:view.xray} or View › X-Ray).',
    faceOrientationTip: "Face Orientation: shows the back of every face in red. The game doesn't draw a face from behind, so red seen from outside marks a face built inside out (View › Face Orientation).",
    /** Core couldn't work the look out. */
    cantLook: (why: string) => `The view can't show this ship as in the game, so it stays solid: ${why}`,
    /** The game's tables and consoles, whose files are bundled with Drydock. */
    noModels: "Some of the game's tables and console seats couldn't be read, so they are missing or plain gray in the view.",
    /** View › Ship State… and the button beside As in Game: what happens to the ship in that look (renderer/view/ship-state.ts). */
    shipState: {
      title: 'Ship state',
      tip: 'Ship State: what the ship is doing in this look, and what its alert screens show (View › Ship State…). Animate Effects sets it moving.',
      what: 'Shows the ship as in the game at rest, flying, in warp or a wormhole, damaged or with its shields up, and sets what the alert screens show. Turns As in Game on. Only the view changes: no undo step, nothing saved.',
      states: {
        rest: 'At rest', flight: 'Flying', warp: 'Warp', 'wormhole+': 'Wormhole, positive', 'wormhole-': 'Wormhole, negative', wormhole0: 'Wormhole, neutral', damaged: 'Damaged', shields: 'Shields up',
      },
      alerts: { off: 'Screens: no crew', green: 'Screens: green alert', yellow: 'Screens: yellow alert', red: 'Screens: red alert' },
    },
    /** The Keys and Mouse list's rows. */
    asInGameWhat: 'Switches between solid and the ship as the game draws it: each room by its own light, with glowing windows and working screens. Only the view changes: no undo step, nothing saved.',
    formWhat: 'Switches between solid and the shape alone: one gray for everything, light that comes along as the view turns, and a dark line where the surface bends. Only the view changes: no undo step, nothing saved.',
    wireframeWhat: "Switches between solid and wireframe: each part's edges with no faces. Clicks and boxes take the parts behind. Only the view changes: no undo step, nothing saved.",
    xrayWhat: 'Turns X-Ray on or off: the faces drawn see-through, and clicks and boxes take the parts behind too. Only the view changes: no undo step, nothing saved.',
    faceOrientationWhat: "Turns Face Orientation on or off: the back of every face in red, where the game draws nothing. Only the view changes: no undo step, nothing saved.",
  },
  /** The floor view, the height cut and the clipping box (renderer/view/cut-view.ts): view state only. */
  cut: {
    /** What a floor is called: by its rooms, or by its height where none is left on it. */
    floorOf: (rooms: readonly string[]) => (rooms.length < 3 ? rooms.join(' and ') : `${rooms[0]} and ${rooms.length - 1} more rooms`),
    floorAt: (height: string) => `the floor at ${height}`,
    /** The floor view is on; `floor` is what floorOf or floorAt calls it. */
    floor: (floor: string) => `Floor view: ${floor}`,
    floorOff: 'Floor view off.',
    noFloors: 'There are no rooms with a level floor yet, so there is no floor to cut over.',
    /** Page Up on the highest floor, Page Down on the lowest. */
    top: 'This is the highest floor.',
    bottom: 'This is the lowest floor.',
    floorGone: 'The floor shown is gone, so the floor view is off.',
    heightOff: 'Height cut off.',
    /** Alt+B: the drag it waits for, the box set, and the box cleared. */
    boxPrompt: 'Drag a rectangle in the view: only what lies inside it stays drawn. {key:tool.cancel} or another mouse button calls it off.',
    boxOn: 'Clipping box on: only what lies inside it is drawn. {key:view.clipBox} clears it.',
    boxOff: 'Clipping box cleared.',
    /** The status bar's note of what is cut, kept while it lasts. `cut` is the floor or height note. */
    shows: {
      floor: (floor: string) => `Floor view: ${floor}`,
      height: (height: string) => `Height cut at ${height}`,
      box: 'Clipping box',
      withBox: (cut: string) => `${cut}, clipping box`,
      /** Standing or walking: the cut sits higher than set (the next floor up, or over the eye) until the camera moves away. */
      raised: (cut: string) => `${cut}, raised while you stand or walk`,
    },
    /** The height cut's strip over the view: its label and tooltip. */
    stripLabel: 'Cut height',
    stripTip: 'Everything above this height is cut away from the view. View › Height Cut turns the cut off.',
    /** The floor cut's strip: how high over the floor shown the ship is cut. */
    floorStripLabel: 'Cut above floor',
    floorStripTip: "How high above this floor the ship is cut. At the slider's right end nothing of its rooms is cut. The height stays as you go from floor to floor. In Interior, a selected room is cut above its walls, and a height you set grows with the room.",
    floorStripBack: 'Default',
    floorStripBackTip: 'Cuts above the walls of the selected room again, or {length:floorCut} above the floor with none selected. A double click on the slider does the same.',
  },
  /** Stand here and walk navigation (renderer/view/stand-here.ts, walk.ts): camera moves only. */
  camera: {
    /** View › Stand Here waits for a click. */
    standPrompt: 'Click a floor to stand there. {key:tool.cancel} calls it off.',
    /** Stand here over something that is no floor, or over nothing. */
    notFloor: "That isn't a floor: Stand Here needs a surface facing up.",
    nothingThere: 'Nothing there to stand on.',
    /** While a walk runs. */
    walking: 'Walking: {key:walk.forward}, {key:walk.left}, {key:walk.back} and {key:walk.right} move, {key:walk.up} and {key:walk.down} go up and down, {key:walk.fast} goes faster, and the mouse looks. {keyList:walk.keep} or a left click keeps the view; {keyList:walk.cancel} or a right click goes back.',
  },
  /** The frame of Preview (renderer/play/): the button, the choices before the start, the bar and Tune. What is said over the running ship is in `preview` below. */
  play: {
    name: PREVIEW,
    /** The button at the right end of the tab row, and the arrow beside it. */
    tip: 'Starts the ship as the game runs it ({key:view.preview})',
    choicesTip: 'Preview options',
    choices: {
      title: `${PREVIEW} options`,
      setting: 'Ship location',
      stands: 'Start position',
      standing: { aboard: 'Aboard', outside: 'Outside', view: 'Camera' },
      quality: 'Ship quality',
      qualityTip: '1 to 255. The Systems tab uses the same number.',
      enemy: 'Enemy ship',
      pickEnemy: 'Choose Ship…',
      anotherEnemy: 'Change Ship…',
      noEnemy: 'Remove',
      does: 'Enemy behavior',
      enemyQuality: 'Enemy quality',
      ownQuality: 'As designed',
      range: 'Range',
      meters: (m: string) => `${m} m`,
      openSpace: 'Ships with a crew fight in open space only. Both start there.',
      ready: 'Both ships start powered, with shields charged and crew at their stations.',
      noStandInAir: 'In the air you start aboard.',
      clouds: 'Clouds',
      planets: 'Planets',
    },
    bar: {
      title: PREVIEW,
      setting: 'Location',
      /** Over the parts of its menu: where the ship is, and how its planets are drawn. */
      place: 'Ship location',
      clouds: 'Clouds',
      planets: 'Planets',
      ship: 'Ship',
      crew: 'Crew',
      fight: 'Fight',
      tune: 'Tune',
      leave: 'Leave',
      power: 'Instant power',
      /** Why the switch for the power does nothing now. */
      plantRuns: 'The power plant is already running.',
      gear: 'Landing gear down',
      brighter: 'Brighter room lights',
      darker: 'Darker room lights',
      noBrighter: 'Brightest setting',
      noDarker: 'Darkest setting',
      suitLight: 'Suit light',
      crewList: 'Crew list',
      mission: 'Spacecraft orders',
      units: 'Unit orders',
      chat: 'Crew chat',
    },
    tune: {
      title: 'Tune',
      module: 'Changing a module restarts the ship. Power, charge, damage, target and orders are reset, and the crew return to their berths. You stay where you are.',
      /** The other ship is one of the choices before the start. */
      moduleKeepsEnemy: 'Changing a module restarts the ship. Power, charge, damage and orders are reset, the crew return to their berths, and the other ship is loaded again. You stay where you are.',
      startOver: 'Change and Restart',
      keep: 'Cancel',
      undo: 'Undo',
      redo: 'Redo',
      /** Undo and Redo stop at the step where Preview began (drafts for the owner's text pass). */
      noUndo: `Nothing to undo since ${PREVIEW} started. Leave ${PREVIEW} to undo older steps.`,
      noRedo: `Nothing to redo since ${PREVIEW} started.`,
      /** The core couldn't take the new volumes while the ship runs. */
      notTaken: 'This change needs a restart: {key:preview.again}.',
    },
    /** What Claude did in Launch, by its call, while the ship runs over the whole window. `waits`: the user has to answer there. */
    claude: {
      finalize: { done: 'Claude finalized the ship. The report is in Launch.', refused: 'Claude tried to finalize the ship, and it was refused. The reasons are in Launch.' },
      'library-save': { waits: 'Claude wants to save this ship to the Game library. {key:preview.leave} takes you to Launch, where you can answer.', done: 'The ship is saved to the Game library.', refused: "The ship wasn't saved to the Game library." },
      'library-open': { waits: 'Claude wants to open a ship from the Game library. {key:preview.leave} takes you to Launch, where you can answer.', done: 'The ship from the Game library is open.', refused: 'No ship was opened from the Game library.' },
      'library-media': { waits: "Claude wants to save a blueprint to storage media. {key:preview.leave} takes you to Launch, where you can answer.", done: "The blueprint is saved to storage media.", refused: "No blueprint was saved to storage media." },
    },
  },
  /**
   * Preview: the ship run by the game's rules (renderer/preview/). With `play` above it, all that Preview shows. Drafts for the owner's text pass.
   * **Whoever plays knows the game,** so nothing here teaches it. What is said: what differs from the game or is Drydock's own, why something doesn't go when that can't be seen, and figures.
   */
  preview: {
    /** The status bar, while the copy is made. */
    starting: 'Getting the ship ready. {key:preview.leave} cancels.',
    /** The same with how far it is: the shaders of its pictures. The first time after an update of the app or the graphics driver they take some seconds. */
    gettingReady: (share: number) => `Getting the ship ready, ${Math.floor(share * 100)}%. {key:preview.leave} cancels.`,
    /** Why it didn't start, or stopped. `why` is the core's own sentence. */
    refused: (why: string) => `${PREVIEW} can't run this ship: ${why}`,
    stale: `The design was still changing. Try ${PREVIEW} again.`,
    failed: `${PREVIEW} stopped because of an error in Drydock. Your design is as it was.`,
    otherDesign: `${PREVIEW} ended because another design was opened.`,
    /** The graphics card or its driver started over, as after some sleeps (draft for the owner's text pass). */
    graphicsLost: `${PREVIEW} ended because the graphics card was reset. Your design is as it was. You can start ${PREVIEW} again.`,
    /** The ship's own thread gave no answer for some seconds. */
    stuck: `${PREVIEW} ended because the ship stopped responding. Your design is as it was.`,
    midMove: `Finish the move first, then start ${PREVIEW}.`,
    /** The ship runs on without them to be seen. `why` is the core's own sentence. */
    noPeople: (why: string) => `The people aboard can't be shown: ${why}`,
    /** A menu command while Preview runs. */
    leaveFirst: `Leave ${PREVIEW} first ({key:preview.leave}).`,
    /** The first line, on a cold ship: the switch is Drydock's own. */
    cold: '{key:preview.power}: instant power.',
    /** Rooms laid out before the hull. */
    noHull: `No hull yet. ${PREVIEW} keeps you inside the rooms; in the game you would fall out.`,
    /** Where the walk began, when that isn't where the view was. */
    began: {
      /** They are outside, where the view was, until they go aboard. */
      outside: '{key:preview.again}: go aboard.',
      station: (part: string) => `Starting at ${part}.`,
      firstRoom: (room: string) => `Starting in ${room}.`,
    },
    /** While the window or the tab was left. */
    paused: 'Paused. Click: resume. {key:preview.leave}: leave.',
    /** The browser wouldn't give the mouse yet, as it does after an Esc: it does at a click (draft for the owner's text pass). */
    clickToLook: 'Click the view to look around.',
    /** The design moved on while the ship runs as it was entered. */
    changed: {
      claude: 'Claude changed the design. {key:preview.again}: restart with the change.',
      user: 'The design changed. {key:preview.again}: restart with the change.',
    },
    /** What is in reach. */
    prompt: {
      ladder: '{key:preview.use}: climb ladder',
      onLadder: '{key:preview.use}: let go',
      /** Where the use key would sit them down. */
      station: '{key:preview.use}: sit down',
      doorOpen: '{key:preview.use} or {key:preview.door}: close door',
      doorClosed: '{key:preview.use} or {key:preview.door}: open door',
      /** Looking at the door's switch and not at the door, where the use key doesn't work it. */
      doorOpenSwitch: '{key:preview.door}: close door',
      doorClosedSwitch: '{key:preview.door}: open door',
      locked: 'Locked. {key:preview.lock}: unlock',
      jammed: 'Door jammed. {key:preview.door}: free',
      callLift: '{key:preview.use} or {key:preview.door}: call lift',
      /** At the lift door's switch, where the use key doesn't work it. */
      callLiftSwitch: '{key:preview.door}: call lift',
      /** Above a lift's stops, inside the car. */
      chooseStop: 'Stops',
      /** Below the first ten, which are all a digit can choose. */
      moreStops: (n: number) => `${n} more without a number key`,
      /** A lift's stop beside the number that chooses it. */
      stop: (n: number, stop: string, here: boolean) => (here ? `${n}: ${stop} (here)` : `${n}: ${stop}`),
    },
    /** What just happened (core-rs PreviewSaid). */
    said: {
      unjammed: 'Door freed.',
      heldOpen: 'Someone is in the doorway.',
      doorLocked: 'Door locked.',
      locked: 'Locked.',
      unlocked: 'Unlocked.',
      noLock: "A jammed door can't be locked.",
      willNotOpen: "The door won't open.",
      willNotClose: "The door won't close.",
      liftComing: 'Lift coming.',
      liftNoDoor: 'That stop has no door.',
      liftStuck: 'The lift door is stuck.',
      liftBlocked: 'Someone is standing in the lift door.',
      liftBroken: 'The lift is broken.',
      leftShip: 'You are outside. {key:preview.again}: go back inside.',
      /** After that, where the room they were in reaches past the hull's shape: the ship holds nobody there. Over a ramp that is as it should be. */
      outsideHull: (room: string) => `${room} extends past the hull here, so you fell out.`,
      /** The same where a Hull Void part lies in the room. */
      inHullVoid: (room: string, part: number) => `Hull Void ${part} cuts through ${room} here, so you are outside the ship.`,
      backAboard: 'Back aboard.',
      hardHit: 'In the game, this fall would hurt.',
      noGear: 'This ship has no landing gear.',
      /** The user or one of the crew is outside where the ship is going, up, down or any other way. */
      heldUp: 'Someone outside is in the way of the ship.',
      /** The station of the game's designer, and a game table (draft). */
      stationNotYet: `You can't use this station in ${PREVIEW}.`,
      ladderBlocked: 'Something is between you and the ladder.',
      /** The ship floats them: only an atmosphere or the module gives it gravity. */
      weightless: 'Weightless: life support has no gravity module (Systems tab).',
      lifeSupportEmpty: 'Weightless: life support has a volume of 0 (Systems tab).',
      lifeSupportOut: 'Weightless: life support is destroyed.',
      /** One room does, whose gravity setting is Zero. */
      weightlessIn: (room: string) => `Weightless: ${room} has zero gravity.`,
      /** The ground was chosen, by the user or as the start. */
      noGround: 'The ship is in the air. It needs a hull or landing gear to stand on the ground.',
      /** A ship with no room, where the setting asked for would need one. The two are the settings' names below. Draft for the owner's text pass. */
      noRoom: (asked: string, now: string) => `This ship has no rooms, so it can't start ${asked}. It is ${now} instead.`,
      /** Fewer than about 20 pictures a second for a while. */
      slow: 'Low frame rate: you walk slower than in the game.',
      noCharacter: 'No character file chosen (Preferences › View).',
      noAir: 'No air here.',
      roomsOverlap: (a: string, b: string) => `${a} overlaps ${b} here. The game may use either one.`,
      /** A room as the lines above name it: at the start of a sentence, and inside one. Rooms with no group have no name. */
      room: (name: string) => (name === '' ? 'An unnamed room' : `The room ${name}`),
      otherRoom: (name: string) => (name === '' ? 'an unnamed room' : `the room ${name}`),
    },
    /** Displays of mods on the ship: a note once a run for each face that can't show one, by why (core-rs TagRefused), and for a mod that ended (drafts for the owner's text pass). `part`: what Drydock calls it. */
    mods: {
      refused: {
        version: (part: string) => `${part}: this display needs a newer Drydock.`,
        form: (part: string) => `${part}: the display tag isn't complete.`,
        pack: (part: string, _kind: string, pack: string) => `${part}: the mod ${pack} isn't installed.`,
        kind: (part: string, kind: string) => `${part}: no mod has a ${kind} display.`,
        other: (part: string) => `${part}: a display must be a Mesh part.`,
        unpainted: (part: string) => `${part}: a display needs a painted face.`,
        bent: (part: string) => `${part}: a display must be flat.`,
        outline: (part: string) => `${part}: a display must be a rectangle.`,
        tilted: (part: string) => `${part}: this display must be level and face up.`,
        many: (part: string) => `${part}: no display, as a ship shows 32 at a time.`,
      },
      stopped: (mod: string) => `${mod} stopped working. Its displays are off until you start ${PREVIEW} again.`,
      cantStart: (mod: string) => `${mod} can't run in ${PREVIEW}.`,
    },
    setting: { ground: 'On the ground', space: 'In space', air: 'In the air', water: 'Under water' },
    power: { on: 'Instant power on', off: 'Instant power off' },
    gear: { down: 'Landing gear down', up: 'Landing gear up' },
    view: { first: 'First person', third: 'Third person', above: 'Top view' },
    /** What the game's hull stress says (flying.warns), and what Preview makes of it: the hits are counted and nothing is lost. */
    strain: {
      tooFast: 'Too fast for this hull, and it is heating up.',
      damaged: 'Damaged by excess hull stress.',
      disintegrated: 'Disintegrated by extreme hull stress.',
      buckling: 'Hull buckling due to atmospheric pressure.',
      counted: (hits: number) => (hits > 0 ? `In the game, the ship would have taken ${hits.toLocaleString('en-US')} ${hits === 1 ? 'hit' : 'hits'} by now. ${PREVIEW} only counts them.` : `${PREVIEW} doesn't damage the ship.`),
    },
    /** At the helm of a ship whose drive hasn't worked yet, and which has nothing under it. */
    held: 'Held until the drive runs. In the game the ship would fall.',
    /** At the helm, why throttle, turn and thrust do nothing (drafts for the owner's text pass). */
    moored: 'The ship is moored.',
    onHold: 'The drive is on Hold.',
    driveOff: 'The gravity drive is off. {key:preview.helm.drive}: turn on.',
    /** They are outside and the ship is going away. */
    leftBehind: 'The ship is leaving without you. {key:preview.again}: go back inside.',
    /** In the status bar, while nothing is drawn over the view. */
    screenOff: 'Display hidden. {key:preview.screen}: show.',
    /** Whose body one walks in: the game's default human, or the user's own character. */
    body: { default: 'Default human', mine: 'My character' },
    /** Which of the game's two sets of keys. */
    keys: { classic: 'Classic keys', modern: 'Modern keys' },
    /** For one who sits at a station. */
    seat: {
      /** At a turret whose shot would hit the ship itself, by the part's name (draft). */
      blocked: (part: string) => `${part} is in the line of fire.`,
    },
    /** The buttons at the right edge of the view (renderer/preview/side-buttons.ts), in the game's words. */
    side: {
      title: 'Available actions',
      door: 'Door', lock: 'Lock', unlock: 'Unlock', headlight: 'Headlight', hullDoors: 'Hull Doors', camera: 'Camera', next: 'Next', previous: 'Previous',
      dim: 'Dim', bright: 'Bright', dark: 'Dark', lightOn: 'Light On', lightOff: 'Light Off',
      /** The stations a command seat can become. */
      chair: { command: 'Command', engineer: 'Engineer', fireControl: 'Fire Control', helm: 'Helm', navigation: 'Navigator', sensors: 'Sensors', shields: 'Shields' },
      /** Why it can't be that station now (drafts for the owner's text pass). */
      cannot: {
        wrecked: 'This seat is destroyed.',
        noBay: 'This ship has no weapon bay.',
        noStation: {
          command: '', engineer: 'This ship has no engineer station.', fireControl: 'This ship has no fire control station.', helm: 'This ship has no helm.',
          navigation: 'This ship has no navigator station.', sensors: 'This ship has no sensor station.', shields: 'This ship has no shield station.',
        },
        noCrew: {
          command: '', engineer: 'Nobody is at an engineer station.', fireControl: 'Nobody is at a fire control station.', helm: 'Nobody is at the helm.',
          navigation: 'Nobody is at a navigator station.', sensors: 'Nobody is at a sensor station.', shields: 'Nobody is at a shield station.',
        },
      },
    },
    /** The two windows of orders (draft). Orders, buttons and unit orders keep the game's names. */
    orders: {
      mission: {
        title: 'Spacecraft',
        tab: 'Mission',
        listTitle: 'Mission',
        giveTitle: 'Available orders',
        buttons: { complete: 'Order Complete', activate: 'Activate', hold: 'Hold', new: 'New', add: 'Add', delete: 'Delete', clear: 'Clear' },
        none: 'No orders.',
        noWorld: 'The ship is not ready.',
        active: 'The mission is active.',
        onHold: 'The mission is on hold.',
        /** As the game lists them (OpenShoresMain@063e763 src/lib/global/missions/aumission.cpp:3424-3459). */
        order: {
          travelDirect: (to: string) => `Travel direct to ${to}.`,
          orbit: (to: string) => `Orbit ${to}.`,
          landOn: (to: string) => `Land on the surface of ${to}.`,
          stay: 'Wait forever.',
          attack: 'Attack the target.', // draft
        },
        range: (km: string) => `${km} km`,
        far: 'Too far. Travel Direct first.',
        arrives: (to: string, time: string) => `To ${to}: ${time}.`,
        atRest: 'the ship is not moving',
        navPoint: 'Nav Point',
        elsewhere: (to: string) => `${to}, in another system`,
        time: {
          seconds: (s: number) => `${s} s`,
          minutes: (m: number, s: number) => `${m} min ${s} s`,
          hours: (h: number, m: number) => `${h} h ${m} min`,
        },
        con: (who: string) => `${who} has the con.`,
        someone: 'An officer',
        /** Why the order that stands isn't carried out, or takes long (rust: orders.rs Lacks). */
        lacks: {
          noPilot: 'Nobody is at the helm.',
          userFlies: 'You are at the helm.',
          noNavigator: 'Nobody is at navigation.',
          userNavigates: 'You are at navigation.',
          onHold: 'The mission is on hold.',
          noFuel: 'The ship has no fuel.',
          notCharged: 'The drive has no charge yet.',
          noDrive: 'The maneuver drive is missing or has no power.',
          noWarp: "Warp can't engage. Using the maneuver drive.",
          warpTooWeak: 'The warp drive is too weak for this ship.',
          tooWeakToLift: 'Not enough thrust to lift off here.',
          far: 'The target is far away. The crew do not warp for this order.',
          mayNotLeave: 'Leaving a system needs you or an officer aboard.',
          noCon: 'Nobody has the con.',
          noTarget: 'No target. Load one in the Fight panel.', // draft
          byAPlanet: 'The crew attack in open space only. A ship is near a planet.', // draft
        },
        hint: '{key:preview.windowLeft}, {key:preview.windowRight}: button. {key:preview.crewUp}, {key:preview.crewDown}: order. {key:preview.cursor}: press. {key:preview.mission}: close.',
      },
      units: {
        title: 'Unit Orders',
        listTitle: 'Aboard',
        roomsTitle: 'Rooms',
        buttons: { select: 'Select', stations: 'Stations', goToRoom: 'Go To Room', stay: 'Stay', takeCon: 'Take The Con', releaseCon: 'Release The Con' },
        groups: { everyone: 'Everyone', officers: 'All officers', crew: 'All crew', troops: 'All troops', passengers: 'All passengers', nobody: 'Nobody' },
        selected: (n: number) => (Number(n) === 0 ? 'No units selected' : Number(n) === 1 ? '1 unit selected' : `${n} units selected`),
        goesTo: (who: string) => `Orders go to: ${who}`,
        several: (n: number) => `${n} units`,
        selectFirst: 'Select a unit first.',
        nobodyAboard: 'Nobody is aboard.',
        noOfficer: 'Only an officer can take the con.',
        passengers: "Passengers don't man stations.",
        noRooms: 'No named rooms.',
        hint: '{key:preview.windowLeft}, {key:preview.windowRight}: button. {key:preview.crewUp}, {key:preview.crewDown}: row. {key:preview.cursor}: press. {key:preview.units}: close.',
        hintRooms: '{key:preview.crewUp}, {key:preview.crewDown}: room. {key:preview.cursor}: send. Esc with the cursor free: back.',
      },
    },
    /** The chat of the crew (renderer/preview/chat.ts). Drafts for the owner's text pass, but for the line, which is the game's. */
    chat: {
      title: 'Crew chat',
      line: (who: string, text: string, times: number) => `${who ? `${who}: ` : ''}${text}${times > 1 ? ` (×${times})` : ''}`,
      /** Who speaks for a ship whose design has no name. */
      ship: 'Ship',
      on: 'Crew chat on.',
      off: 'Crew chat off. {key:preview.chat}: turn on.',
    },
    /**
     * What the crew say on the Crew channel, in the game's words (OpenShoresMain@063e763 src/lib/atom/entities/actors/danpc.cpp:1130-1610; dasentient.cpp:15112, :15563-16094, :20025-20237, :23970-24070).
     */
    says: {
      navigator: 'Navigator',
      helmsman: 'Helmsman',
      answers: {
        officer: {
          stations: (many: boolean) => (many ? "Aye sir. We'll man stations." : "Aye sir. I'll man a station."),
          goToRoom: (many: boolean, room: string) => (many ? `Aye sir. We'll move to ${room}.` : `Aye sir. I'll move to ${room}.`),
          stay: (many: boolean) => (many ? "Aye sir. We'll stay here." : "Aye sir. I'll stay here."),
          takeCon: (many: boolean) => (many ? 'Aye sir. We have the con.' : 'Aye sir. I have the con.'),
          releaseCon: 'Aye sir. You have the con.',
        },
        crew: {
          stations: (many: boolean) => (many ? "Aye sir. We'll man stations." : "Aye sir. I'll man a station."),
          goToRoom: (many: boolean, room: string) => (many ? `Aye sir. We'll move to ${room}.` : `Aye sir. I'll move to ${room}.`),
          stay: (many: boolean) => (many ? "Aye sir. We'll stay here." : "Aye sir. I'll stay here."),
          takeCon: (many: boolean) => (many ? "Sir, we're not officer material." : "Sir, I'm not officer grade."),
          releaseCon: (many: boolean) => (many ? "Sir, we're not in command. Aren't you in command?" : "Sir, I'm not in command. Is anyone in command?"),
        },
        troop: {
          stations: (many: boolean) => (many ? "Yes sir. We're manning the guns." : "Yes sir. I'm manning the guns."),
          goToRoom: (many: boolean, room: string) => (many ? `Yes sir. We're moving to ${room}.` : `Yes sir. I'll move to ${room}.`),
          stay: (many: boolean) => (many ? "Yes sir. We're staying here." : "Yes sir. I'm staying here."),
          takeCon: (many: boolean) => (many ? "Sir, we're just GIs. Maybe you'd rather we kill something for you." : 'Sir, I failed the Navy entrance exam.'),
          releaseCon: (many: boolean) => (many ? "Sir, we're not in charge." : "Sir, I'm not in charge."),
        },
        passenger: {
          stations: "I'm not manning any station.",
          goToRoom: (_many: boolean, room: string) => `I'll move to ${room}, sounds fun.`,
          stay: "I'll stay here.",
          takeCon: "I don't have the con. It was that other dude who looks just like me.",
          releaseCon: "I certainly hope you don't think I had it.",
        },
      },
      reads: {
        travelDirect: (navigator: string, pilot: string, to: string) => `${navigator} plot a course direct to ${to}. Best speed ${pilot}.`,
        orbit: (navigator: string, pilot: string, to: string) => `${navigator} plot a course to ${to}. Give me a standard orbit there ${pilot}.`,
        landOn: (navigator: string, pilot: string, to: string) => `${navigator} plot a course to ${to}. Put us on the planet's surface ${pilot}. Look for a level site in daylight.`,
        stay: (pilot: string) => `${pilot} hold our position until further notice.`,
        attack: (target: string | null) => `Battle stations! Attack ${target ?? 'the target'}. Destroy it!`,
      },
      done: (order: string, found: boolean) => `${order} ${found ? 'Arrived, sir.' : 'Destination world not here, sir.'}`,
      courseDirect: (to: string) => `Course laid direct to ${to}.`,
      courseTo: (to: string) => `Plotting course to planet ${to}.`,
      outerReaches: 'We are approaching the outer reaches of the destination system.',
      attack: (target: string | null) => `Attack ${target ?? 'the target'}.`,
      /** The game writes the order before each of these. */
      attackOver: {
        destroyed: 'Target destroyed, sir.', notHere: 'Target not here. Breaking off, sir.',
        yellow: 'Yellow alert! Breaking off the attack, sir.', red: 'Red alert! Breaking off the attack, sir.',
      },
      contact: (name: string, range: string, clock: number, high: number) => `Sensor contact! Tracking enemy unit ${name}. Range is ${range}m ${clock} o'clock${high > 0 ? ' high' : high < 0 ? ' low' : ''}.`,
      contactLost: 'Sensor contact lost. Scope is clear.',
      lockedOn: 'Enemy weapon lock-on detected!',
      lockLost: 'Enemy weapon lock signal lost.',
      shields: (up: boolean, why: string) => (up ? `${why} Raising the shields, sir. I'll do my best to keep them balanced.` : `${why} Switching shields off, sir.`),
      shieldsWhy: { lowOnFuel: 'Ship is low on fuel.', inoperative: 'Shields are inoperative.', ordered: 'Captain ordered shields up at all times.' },
      stressed: 'Damaged by excess hull stress.',
      buckling: 'Hull buckling due to atmospheric pressure.',
      away: {
        missile: (round: string, count: number, to: string) => `${count > 1 ? `${count} ` : ''}${round} away, locked on ${to}.`,
        rocket: (round: string, count: number, to: string) => `${count > 1 ? `${count} ` : ''}${round} away, vectors to ${to}.`,
        bomb: (round: string, count: number, _to: string) => `${count > 1 ? `${count} ` : ''}${round} away.`,
        shell: (round: string, count: number, to: string) => `${count > 1 ? `${count} ` : ''}${round} fired at ${to}.`,
      },
      hit: {
        head: (crits: number, name: string) => `${crits === 1 ? 'Critical Hit' : crits === 2 ? 'Double Critical Hit' : 'Hit'} ${name}!`,
        of: (hits: number, effect: string) => `${hits} hits of ${effect} damage`,
        and: ' and ',
        inflicted: (what: string) => `Inflicted ${what}.`,
        absorbed: (what: string) => `${what} absorbed.`,
        destroyed: (name: string) => `${name} destroyed!`,
        /** The game's names of the effects (EffectName). */
        effects: {
          acid: 'Acid', suffocate: 'Suffocation', stun: 'Stun', poison: 'Poison', radiation: 'Radiation', disease: 'Disease', electric: 'Electrical', bludgeon: 'Bludgeon', cold: 'Freezing', crush: 'Crushing',
          sonic: 'Sonic', heat: 'Burning', pierce: 'Piercing', implant: 'Implant', slash: 'Slashing',
        } as Readonly<Record<string, string>>,
      },
      orbiting: (to: string) => `We are orbiting ${to}.`,
      near: (to: string) => `We are in orbital proximity of ${to}.`,
      warpOn: (factor: number, to: string | null) => (to === null ? `Warp drive engaged, warp factor ${factor}.` : `Warp drive engaged, warp factor ${factor}, destination ${to}.`),
      warpOff: {
        arrived: (to: string | null) => `Warp drive disengaged${to === null ? '' : ` in ${to}`}. Switching to maneuver drive.`,
        fullStop: (to: string | null) => `Warp drive disengaged${to === null ? '' : ` in ${to}`}. Make ready for full stop.`,
        tooFast: (to: string | null) => `Warp drive disengaged${to === null ? '' : ` in ${to}`}. This could get bumpy.`,
        close: (to: string | null) => `Warp drive disengaged in proximity to destination${to === null ? '' : ` in ${to}`}. Plotting approach.`,
      },
    },
    /** The keys along the bottom: Drydock's own. What each of the first changes stands after it. */
    foot: {
      setting: '{key:preview.setting}',
      power: '{key:preview.power}',
      gear: '{key:preview.gear}',
      body: '{key:preview.body}',
      keys: '{key:preview.keys}',
      /** The list of all keys, the game's among them (draft for the owner's text pass). */
      list: '{key:help.keys} Keys and Mouse',
      freeCursor: '{key:preview.cursor} or right-click: Free cursor',
      /** While the cursor is free: until then no key reaches the station they sit at (draft for the owner's text pass). */
      takeCursor: '{key:preview.cursor} or right-click: Look around',
      /** While a window of orders is open, which has the key that takes it back (draft for the owner's text pass). */
      takeCursorWindow: 'Right-click: Look around',
      /** The game's own keys, each only while the user has it on another key than the game. */
      view: '{key:preview.view}',
      above: '{key:preview.above} Top view',
      /** While they look from above. */
      down: '{key:preview.above} Leave top view',
      light: '{key:preview.light} Suit light',
      brighter: '{key:preview.brighter} Brighter room lights',
      darker: '{key:preview.darker} Darker room lights',
      mission: '{key:preview.mission} Spacecraft orders',
      units: '{key:preview.units} Unit orders',
      again: '{key:preview.again} Restart',
      /** For one who is outside: it takes them back in. */
      againInside: '{key:preview.again} Restart inside',
      leaveHere: '{key:preview.leaveHere} Leave here',
      leave: '{key:preview.leave} Leave',
      crew: '{key:preview.crew} Crew list',
      fight: '{key:preview.fight} Fight',
      tune: '{key:preview.tune} Tune',
      /** While they float tilted in space (draft). */
      level: '{key:preview.level} Hold: level out',
    },
    /** The fight panel (renderer/preview/fight-panel.ts): firing at a second ship. Drafts for the owner's text pass. */
    fight: {
      title: 'Fight',
      pages: ['Target', 'Guns', 'Results'] as readonly string[],
      /** What is Preview's own, over the game's rules. */
      ours: "The target stands still and doesn't shoot back. Tractor beams and harvesters have no effect. In air, rounds fly as in space.",
      waiting: 'Loading the ship.',
      hint: '{key:preview.crewUp}, {key:preview.crewDown}: row. {key:preview.windowLeft}, {key:preview.windowRight}: value or page. {key:preview.cursor}: press. {key:preview.fight}: close.',
      target: {
        load: 'Load Target…',
        another: 'Change Target…',
        again: (name: string) => `Reload ${name}`,
        loading: 'Loading the target.',
        range: (m: string) => `Range: ${m} m`,
        bearing: (degrees: number) => `Bearing: ${degrees}°${degrees === 0 ? ', ahead' : degrees === 90 ? ', to starboard' : degrees === 180 ? ', astern' : degrees === 270 ? ', to port' : ''}`,
        quality: (q: number | null) => `Enemy quality: ${q === null ? 'as designed' : q}`,
        qualityNote: 'Applies when a target is loaded.',
        place: 'Move Target',
        mend: 'Repair Both Ships',
        remove: 'Remove Target',
        is: (name: string, kind: string) => `Target: ${name} (${kind})`,
        away: (m: string) => `${m} m away`,
        structure: (left: string, of: string) => `Structure: ${left} of ${of} hit points`,
        destroyed: 'Target destroyed. Repair Both Ships brings it back.',
        tooBig: (name: string) => `${name} is over 64 MiB, too large for a ship design.`,
        unreadable: (name: string, why: string) => `${name} couldn't be read. ${why}`,
        building: (name: string) => `${name} is a building. Choose a ship.`,
        undrawn: "The target can't be drawn, but you can still fire at it.",
      },
      guns: {
        holding: 'Crew fire: Off',
        firing: 'Crew fire: On',
        quality: (q: number) => `Ammunition quality: ${q}`,
        skill: (s: string) => `Turret reload, your crew: ${s} s`,
        /** With a target that has a crew (draft). */
        skillTheirs: 'Turret reload, enemy crew: 2 s',
        none: 'No turrets or weapon bays.',
        gun: (name: string, round: string) => `${name}: ${round}`,
        nothing: 'no ammunition',
        left: (n: number) => `${n} rounds loaded.`,
        noTarget: 'Has no effect on a target.',
        held: (who: string, why: string) => `Manned by ${who}. ${why}`,
        bears: (who: string) => `Manned by ${who}. Can fire.`,
        waits: (who: string) => `Manned by ${who}.`,
        youTried: (why: string) => `Last shot: ${why}`,
        /** The crew's aim is good, but its beam ends before the target. */
        fallsShort: (who: string) => `Manned by ${who}. The target is beyond the beam's range.`,
        you: 'Manned by you.',
        nobody: 'Unmanned.',
        /** Of a gun with you at it, or with nobody: nothing keeps its shots from the target. */
        couldFire: 'Target in reach.',
      },
      /** Why a gun doesn't fire, by the core's names. */
      why: {
        noWeapon: 'Not a weapon.',
        noTarget: 'No target selected.',
        stunned: 'The ship is stunned.',
        cloaked: 'The ship is cloaked, or just was.',
        dead: 'No power, or destroyed.',
        noCharge: 'Not enough charge in the capacitor.',
        noRounds: 'No ammunition.',
        rearming: 'Still firing.',
        cantTell: 'Aim unknown.',
        holdFire: 'Crew fire is off.',
        /** Said in place of `holdFire` once the user's ship is lost. */
        stopped: 'The fight has stopped.',
        outOfRange: 'The target is out of range.',
        pastSensors: 'Too far for the crew: beyond 90% of the range, or beyond the sensors.',
        sensorsOff: 'The sensors are off.',
        behindBase: 'The target is behind the base of the turret.',
        turning: 'Still turning.',
        userHasIt: 'You are at the only bay.',
        bombs: "The crew don't drop bombs.",
        destroyed: 'The target is destroyed.',
        noOfficer: 'The crew need you or an officer aboard to fire.', // draft
        unhurt: 'The crew only return fire.', // draft
        hidden: 'The target is cloaked.', // draft
        blocked: 'Something is in the way.',
        misses: 'The shot would miss.',
        blockedBy: (part: string) => `${part} is in the way.`,
      },
      results: {
        noTarget: 'Load a target on the Target page.',
        soFar: (shots: number, met: number, missed: number, nothing: number, under: number) => `Shots: ${shots}. Hit: ${met}. Missed: ${missed}.${nothing ? ` No effect: ${nothing}.` : ''}${under ? ` In flight: ${under}.` : ''}`,
        bySystem: 'Target damage by system',
        structure: 'Structure',
        lost: (what: string, hurt: string, of: string) => `${what}: ${hurt} of ${of} hit points lost`,
        onFire: 'On fire',
        acid: 'Acid damage',
        bySide: 'Target shields by side',
        noShields: 'The target has no working shields.',
        sides: { front: 'front', back: 'back', left: 'left', right: 'right', top: 'top', bottom: 'bottom' },
        side: (name: string, charge: string, full: string) => `${name.charAt(0).toUpperCase()}${name.slice(1)} side: ${charge} of ${full} left`,
        took: (n: string) => `Damage taken: ${n}`,
        scrambled: (s: number) => `Scrambled: ${s} s`,
        /** Shields too small to stop anything, and one side that has too little left (drafts for the owner's text pass). */
        weak: (full: string) => `Each shield side holds only ${full}. A side needs more than 2 to stop a shot.`,
        tooLow: 'Too low to stop a shot.',
        own: 'Hits on your ship',
        ownEnded: 'In the game, your ship would be destroyed.',
        overTime: 'Shots',
        noShots: 'No shots yet.',
        shot: (ago: number, gun: string, count: number, round: string, yours: boolean) => `${ago} s ago, ${gun}, ${yours ? 'you' : 'crew'}: ${count} × ${round}`,
        came: {
          under: 'In flight.',
          nothing: 'Hit nothing.',
          tooFar: 'The target was out of range.',
          dud: 'All duds.',
          stunned: 'Lost: the ship was stunned.',
          stayed: 'The bomb did not fall.',
          shotDown: 'Shot down.', // draft
          stopped: 'Hit a round in flight.', // draft
          missed: (chance: number) => `Missed (${chance}% chance to hit).`,
          met: (target: boolean, side: string | null) => `Hit ${target ? 'the target' : 'your own ship'}${side === null ? '' : `, ${side}`}.`,
          side: (name: string) => `${name} side`,
          reachedNothing: 'The blast hit nothing.',
          onBubble: 'Stopped by the shield.',
          amounts: (hits: number, shield: string, armor: string, damage: string) => `${hits > 1 ? `${hits} hits. ` : ''}Shield ${shield}, armor ${armor}, damage ${damage}.`,
          critical: 'Critical hit.',
          sideDown: 'Shield side down.',
          setFire: 'Started a fire.',
          setAcid: 'Left acid.',
          stuns: 'Stunned the ship.',
          ownEnded: 'In the game, this would destroy your ship.',
        },
      },
      estimate: {
        title: 'Estimate',
        working: 'Calculating.',
        checked: (date: string) => `Damage formulas checked against the game's code on ${date}.`,
        unchecked: "Damage formulas not yet checked against the game's code.",
        of: (m: string) => `Energy weapon bays only, at full power and ${m} m, over 1,000 simulated fights.`,
        noTurrets: 'Turrets are not included.',
        hits: (n: number) => `Chance to hit: ${n}%`,
        shieldDown: 'One shield side down',
        destroyed: 'Target destroyed',
        seconds: 'Time to destroy',
        byVolley: (n: string) => `by volley ${n}`,
        bySecond: (n: string) => `by ${n} s`,
        spread: (half: string | null, most: string | null, never: string) =>
          half === null ? `Under half of the fights (${never} never).` : `50% ${half}, ${most === null ? `under 90% ever (${never} never)` : `90% ${most}`}.`,
        direct: (bay: string, round: string) => `${bay} (${round}), one direct hit`,
        directly: (shieldLow: string, shieldHigh: string, hullLow: string, hullHigh: string) => `Full shield side: ${shieldLow} to ${shieldHigh} hit points. Bare hull, after armor: ${hullLow} to ${hullHigh}.`,
        notCounted: 'Not included:',
      },
      /** The game's names of the rounds, by commodity number. */
      rounds: {
        11: 'Heavy Arms Ammunition Pi', 12: 'Bomb Bl Black Cat', 55: 'Small Missile Bl Zipper', 56: 'Large Missile Bl Thumper', 67: 'Small Rocket Bl Partypopper', 68: 'Large Rocket Bl Thud',
        297: 'Small Rocket BlBu Firecracker', 298: 'Large Rocket BlBu Molotov', 299: 'Small Missile BlBu Barnburner', 300: 'Large Missile BlBu Fireball', 301: 'Small Rocket SlPi Meathook', 302: 'Large Rocket BuDi Scudpox',
        303: 'Small Missile CrFr Snowball', 304: 'Large Missile SlPo Sideviper', 306: 'Heavy Arms Ammunition PiRa', 307: 'Heavy Arms Ammunition PiBl', 308: 'Heavy Arms Ammunition PiAc', 309: 'Stasis Beam Lens',
        310: 'Neutron Beam Lens', 311: 'Electron Beam Lens', 312: 'Erg Ray Lens', 313: 'Freeze Ray Lens', 314: 'Compressor Beam Lens', 315: 'Disruptor Beam Lens', 316: 'Heat Ray Lens', 317: 'Proton Beam Lens',
        318: 'Disintegrator Ray Lens', 320: 'Bomb BlRa Los Alamos', 321: 'Bomb BlPi Porcupine', 322: 'Bomb ElSt Tesla', 323: 'Bomb SuPo Muffler', 324: 'Bomb SlCr Meat Slicer',
      } as Readonly<Record<number, string>>,
    },
    /** A target with a crew of its own, in the fight panel (renderer/preview/fight-panel.ts). Drafts for the owner's text pass. */
    enemy: {
      ours: 'Tractor beams and harvesters have no effect. In air, rounds fly as in space. Ships with a crew fight in open space only.',
      does: (what: string) => `Enemy behavior: ${what}`,
      behaves: { fightsOn: 'attacks until badly damaged', attacks: 'attacks until damaged', firesBack: 'returns fire', standsStill: 'stands still' },
      openSpaceNote: 'Applies when a target is loaded. Both ships are moved to open space.',
      cleared: 'Both ships were moved to open space.',
      left: 'The other ship was removed: a fight needs open space. Load it again to continue.',
      leftSaid: 'The other ship was removed: a fight needs open space. Load it again in the Fight panel ({key:preview.fight}).',
      alert: { green: 'Green alert', yellow: 'Yellow alert', red: 'Red alert' },
      /** Why it isn't seen (draft for the owner's text pass). */
      cloaked: 'Cloaked, too far away to see.',
      /** Still cloaked, near enough to be detected. */
      detected: 'Cloaked, near enough to detect. Its shields are down.',
      attacking: 'Attacking you',
      noOfficer: "No officer aboard: it won't fire.",
      unmanned: (stations: string) => `Unmanned: ${stations}`,
      manned: 'All stations manned',
      stations: (what: string, count: number) => (count > 1 ? `${what} (${count})` : what),
      work: {
        command: 'command', engineer: 'engineering', fireControl: 'fire control', helm: 'the helm', navigator: 'navigation',
        powerRelay: 'power relay', sensor: 'sensors', shield: 'shields', turret: 'turret',
      },
      lost: 'Your ship was destroyed and the fight stopped. Repair Both Ships on the Target page continues it.',
      lostSaid: 'Your ship was destroyed and the fight stopped. Repair both ships in the Fight panel ({key:preview.fight}) to continue.',
      soFar: (shots: number, met: number, missed: number, nothing: number, under: number) => `Enemy shots: ${shots}. Hit: ${met}. Missed: ${missed}.${nothing ? ` No effect: ${nothing}.` : ''}${under ? ` In flight: ${under}.` : ''}`,
      own: 'Your ship',
      ownSides: 'Your shields by side',
      shot: (ago: number, gun: string, count: number, round: string) => `${ago} s ago, ${gun}, theirs: ${count} × ${round}`,
      met: (side: string | null) => `Hit your ship${side === null ? '' : `, ${side}`}.`,
      outOfRange: 'Your ship was out of range.',
    },
    /** The crew: the list of who is aboard (renderer/preview/crew-list.ts), and the line for the one the user looks at. */
    crew: {
      title: 'Crew',
      nobody: 'Nobody is aboard.',
      /** Under the title. */
      summary: (aboard: number, inTrouble: number) => (inTrouble === 0 ? `${aboard} aboard` : `${aboard} aboard, ${inTrouble} in trouble`),
      /** While the list is open. */
      hint: `{key:preview.crewUp}, {key:preview.crewDown}: select. {key:preview.cursor}: leave ${PREVIEW} and show the place. {key:preview.crew}: close.`,
      /** The same with the cursor free, when the key above takes the cursor back. */
      hintFree: `Click a person: leave ${PREVIEW} and show the place.`,
      /** After the game's name for them, whose rank says it only to who knows the ranks. */
      role: { officer: 'officer', crew: 'crew', troop: 'troop', passenger: 'passenger' },
      who: (name: string, role: string) => `${name} (${role})`,
      /** A person and what they are doing. */
      row: (who: string, doing: string) => `${who}: ${doing}`,
      doing: {
        at: (part: string) => `at ${part}`,
        goingTo: (place: string) => `going to ${place}`,
        goingToBunk: (bunk: string) => `going to bed (${bunk})`,
        goingToClose: (door: string) => `going to close ${door}`,
        waitsForLift: (lift: string) => `waiting for ${lift}`,
        looks: 'choosing a station',
        naps: 'waiting',
        stays: 'staying put',
      },
      /** A room with no name. */
      unnamedRoom: 'an unnamed room',
      /** What a crew member at the power relay or the transporter set back after you left the station, under their line. */
      undid: {
        shunt: (n: number) => `Turned off shunt ${n}.`,
        link: (system: string) => `Reset the power link of ${system}.`,
        overclock: (system: string) => `Removed the overclock from ${system}.`,
        transporter: (part: string) => `Switched off ${part}.`,
        /** By the game's number of the kind of system, for a ship that has one of it. */
        system: [
          'command and control', 'the fuel system', 'the maneuver drive', 'the hold', 'the hull', 'the vehicle launcher', 'life support', 'the power plant', 'the sensors',
          'the shields', 'the surgery unit', 'the transporter', 'the turrets', 'the weapons', 'the FTL drive', 'the capacitor', 'the vehicle landing system',
        ] as readonly string[],
        /** A kind with no name above. */
        other: 'a system',
      },
      /** Why the crew don't do their duty now (draft). The first four are about the whole ship and stand under the title; the others stand under a person's line. */
      kept: {
        plantOff: 'No power: the power plant is off.',
        noFuel: 'No power: out of fuel.',
        notCharged: 'The capacitor is still empty.',
        noEngineer: 'The power plant or maneuver drive needs an engineer at a station.',
        waitsForCharge: 'Waiting for power.',
        userHasIt: 'You are at a station of this kind.',
        dead: (system: string) => `Nothing to do: ${system} is missing or has no power.`,
        savesFuel: 'Shields off to save fuel.',
        moored: 'Off while the ship is moored.',
        blind: "Can't aim: the sensors are off or have no power.",
        jammedDoor: (door: string) => `Bad air. Trying to close ${door}, which is jammed.`,
      },
      /** A jammed door that isn't known by name. */
      aDoor: 'a door',
      /** What stopped them, under the person's line. */
      trouble: {
        stuck: (part: string) => `Blocked by ${part}.`,
        stuckUnknown: 'Blocked.',
        noWay: (place: string) => `No walk path to ${place}.`,
        noWayPast: (place: string, part: string) => `No way to ${place} past ${part}.`,
        liftWaits: (lift: string) => `Waiting for ${lift}.`,
        liftNoDoor: (lift: string) => `${lift} has no door at their stop.`,
        liftStuck: (lift: string) => `The door of ${lift} is stuck.`,
        liftBlocked: (lift: string) => `Someone stands in the door of ${lift}.`,
        liftBroken: (lift: string) => `${lift} is broken.`,
        liftFailed: (lift: string) => `${lift} didn't take them.`,
        /** Draft for the owner's text pass. A lift that stands at their stop doesn't open its door for them, as in the game. */
        doorShut: (door: string) => `${door} stays shut until you open it once.`,
        tooLong: (place: string) => `Gave up on the way to ${place}.`,
        stationTaken: (station: string) => `Someone else took ${station}.`,
        noStation: 'No free station.',
        leftShip: 'Fell out of the ship. Returned to berth.',
      },
      times: (n: number) => `(${n} times)`,
      past: 'Resolved.',
      /** Under one who is outside as the ship flies away (draft for the owner's text pass). */
      behind: 'Left behind. {key:preview.setting} or {key:preview.again}: bring back aboard.',
    },
  },
  /** Things: a part with what belongs to it, and the groups the user makes (view/things.ts, actions/group-actions.ts). Drafts for the owner's text pass. */
  things: {
    /** After a part's name at the pointer and in the parts list: what it is a piece of. */
    linesOf: (hull: string) => `panel lines of ${hull}`,
    linesOfSeveral: (n: number) => `panel lines of ${n} hull parts`,
    setOf: (station: string) => `goes with ${station}`,
    inGroup: (name: string) => `in ${name}`,
    /** The status bar's selection. */
    group: (name: string, n: number) => `${name}, a group of ${n} ${Number(n) === 1 ? 'part' : 'parts'}`,
    withLines: (label: string) => `${label} with its panel lines`,
    withSet: (label: string, n: number) => `${label} and ${n} ${Number(n) === 1 ? 'part' : 'parts'} that ${Number(n) === 1 ? 'goes' : 'go'} with it`,
    alone: (label: string) => `${label} by itself`,
    inside: (name: string) => `Inside ${name}:`,
    /** After the status bar's group, and after a step on it: parts of the group that are hidden or locked. */
    leftOut: (n: number) => `(${n} hidden or locked ${Number(n) === 1 ? 'part is' : 'parts are'} not selected)`,
    stayed: (name: string, n: number, how: 'changed' | 'copied') =>
      `${n} hidden or locked ${Number(n) === 1 ? 'part' : 'parts'} of ${name} ${how === 'copied' ? (Number(n) === 1 ? "wasn't copied" : "weren't copied") : 'stayed as before'}.`,
    /** Ctrl+G's box for the name. */
    groupTitle: 'New Group',
    groupButton: 'Group',
    nameTip: 'The name of the group. Enter makes it.',
    newName: (n: number) => `Group ${n}`,
    alreadyGroup: (name: string) => `This is the group ${name} already. Double-click its name in the parts list to change it.`,
    notGroup: 'The selection is no group. Click a group first, or select it in the parts list.',
    ungrouped: (names: string) => `Ungrouped: ${names}. The parts stay where they are.`,
    /** Undo steps. */
    groupStep: 'Group',
    ungroupStep: 'Ungroup',
    renameStep: 'Rename Group',
    detachStep: 'Detach from Hull',
    attachStep: 'Attach to Hull',
    /** The Object menu's submenu. */
    linesMenu: 'Panel Lines',
    noLines: 'The selection has no panel lines.',
    noneToAttach: 'Select a Mesh or Decal part that lies on a hull and moves by itself.',
    linesPicked: (n: number) => `${Number(n) === 1 ? 'The panel lines are' : `${n} parts of panel lines are`} selected without the hull. A click on the hull selects both again.`,
    detached: (n: number) => `${Number(n) === 1 ? 'It stays' : `${n} parts stay`} where ${Number(n) === 1 ? 'it is' : 'they are'} when the hull moves now. Object › Panel Lines › Attach to Hull undoes that.`,
    attached: (n: number) => `${Number(n) === 1 ? 'It goes' : `${n} parts go`} with the hull now.`,
    onNoHull: (label: string, n: number) => `${label}${Number(n) === 1 ? '' : ` and ${Number(n) - 1} more`} will follow a hull once ${Number(n) === 1 ? 'it lies' : 'they lie'} on one, within about 2 inches.`,
    /** After Delete on a hull, for its panel lines that are hidden, locked or outside local view. */
    linesStayed: (n: number) => `${Number(n) === 1 ? "One part of panel lines wasn't" : `${n} parts of panel lines weren't`} deleted, as ${Number(n) === 1 ? "it's" : "they're"} hidden, locked or outside local view.`,
    /** A copy of a hull whose panel lines are one part with those of other hulls. */
    linesNotCopied: (n: number) => `${Number(n) === 1 ? "Its panel lines weren't copied, as they are" : `${n} parts of panel lines weren't copied, as each is`} one part with the lines of other hulls. Copy those hulls along to take them.`,
    /** A group's row in the parts list. */
    rowTip: 'Click to select the group, Ctrl+click to add it or take it out. Double-click to rename.',
    mark: 'Group',
    count: (n: number) => (Number(n) === 1 ? '1 part' : `${n} parts`),
    hideTip: 'Hide the whole group (one undo step).',
    showTip: 'Show the whole group (one undo step).',
    lockTip: 'Lock the whole group, so clicks and boxes in the view pass over it (one undo step).',
    unlockTip: 'Unlock the whole group (one undo step).',
  },
  outliner: {
    group: 'Parts',
    filter: 'Search',
    allFilter: 'All',
    roomsFilter: 'Rooms',
    allFilterTip: 'Show rooms, groups, and standalone parts together.',
    roomsFilterTip: 'Show rooms and their child parts only.',
    noRoomDrop: 'No Room (Exterior)',
    groupTip: 'Group selected parts ({key:object.group}).',
    ungroupTip: 'Ungroup selected group ({key:object.ungroup}).',
    collectionsView: 'Collections',
    collectionsViewTip: 'Show collections and standalone parts.',
    roomsView: 'Rooms',
    roomsViewTip: 'Show rooms and room groups.',
    openingsSubgroup: 'Openings & Connections',
    plumbingSubgroup: 'Voids & Barriers',
    ungroupedDrop: 'Ungrouped',
    groupDisabledEdit: 'Exit Edit Mode to change groups.',
    groupRenameTip: 'Type a collection name and press Enter. Esc keeps the old one.',
    groupEyeTip: 'Show or hide every part in this collection (one undo step).',
    groupLockTip: 'Lock or unlock every part in this collection (one undo step).',
    subgroupEyeTip: 'Show or hide every part in this subgroup (one undo step).',
    subgroupLockTip: 'Lock or unlock every part in this subgroup (one undo step).',
    ungroupPartsOnly: 'Removed parts from group; room group kept.',
    partialSelected: 'Partially selected',
    roles: {
      innerWalls: 'Inner Walls',
      walkableSpace: 'Walkable Space',
      light: 'Light',
      walls: 'Walls',
      floor: 'Floor',
      ceiling: 'Ceiling',
      barriers: 'Barriers',
    },
    badges: {
      auto: 'Auto',
      autoTip: 'Managed by Drydock. Updates with hull and room edits.',
      custom: 'Custom',
      customTip: 'Changed by hand or detached. Drydock leaves it alone.',
    },
    roomGroupChip: (g: string) => `Group: ${g}`,
    roomGroupTip: (name: string, g: string) => `This room's game group is "${g}" instead of "${name}".`,
    syncGroups: 'Match groups',
    syncGroupsTip: 'Match every part in this room to one game group so in-game lighting works together.',
    partGroupChip: (g: string) => `Group: ${g}`,
    noPartGroupChip: 'No group',
    groupMismatchTip: (partGroup: string, roomGroup: string) =>
      partGroup
        ? `Game group is "${partGroup}", but this room uses "${roomGroup}". In-game lighting may not match. Click Match groups or drag onto the room to fix.`
        : `This part has no game group, while this room uses "${roomGroup}". In-game lighting may not match. Click Match groups or drag onto the room to fix.`,
    modTagTip: 'Mod tag on this part.',
    insideStatus: (room: string, role: string) => `Inside ${room}: ${role}`,
    emptyWalkedAfterDelete: (room: string) => `${room} has no walkable space left. Open Interior to refit or delete it.`,
    sortByCost: 'Sort by cost',
    standHere: 'Stand here',
    entrances: 'Entrances',
    lifts: 'Lifts',
    liftLabel: (n: number) => `Lift #${n}`,
    gamePartsHidden: (n: number) => `${n} game ${Number(n) === 1 ? 'part' : 'parts'} hidden`,
    showGameParts: 'Show Game Parts',
    /** The handle under the list. */
    taller: 'Drag to change the height of the list. The up and down arrow keys do the same.',
    filterTip: 'Search by kind, place, room or name, such as door, port or cockpit. A part is found by its group too.',
    /** No part in the design. */
    none: 'No parts yet.',
    /** The filter left no row. */
    noMatch: (filter: string) => `No part matches "${filter}".`,
    rowTip: 'Click to select, Ctrl+click to add or take out, Shift+click to select a range. Double-click to rename.',
    hideTip: 'Hide this part (one undo step).',
    showTip: 'Show this part (one undo step).',
    lockTip: 'Lock this part, so clicks and boxes in the view pass over it (one undo step).',
    unlockTip: 'Unlock this part, so it can be selected again (one undo step).',
    renameTip: 'Type a name and press Enter. An empty name clears it; Esc keeps the old one.',
    /** A click on a hidden or locked row, or one outside local view: nothing is selected. */
    cantSelectHidden: "This part is hidden, so it can't be selected. Click its eye to show it.",
    cantSelectLocked: "This part is locked, so it can't be selected. Click its lock to unlock it.",
    cantSelectOutside: "This part is outside local view, so it can't be selected. {key:view.localView} shows every part again.",
    /** A rename of a part taken out of the design meanwhile (by Claude or an undo). */
    partGone: 'That part is gone, so it was not renamed.',
    /** The marks of a part that belongs to a prop (Outliner rows, the status bar and the hover name). */
    prop: {
      /** The link mark's face on a placed part, and the warning mark's, and the dot after the link mark for an override. */
      linkMark: 'L',
      warnMark: '!',
      overrideMark: '\u2022',
      /** Short names for a screen reader; the long lines below are the tooltips. */
      linkName: 'Linked',
      overrideName: 'Overridden',
      warnName: 'Library problem',
      /** A placed part's tooltip lines: where it comes from, then what differs, then the library's standing. */
      linked: (name: string) => `Linked to the prop ${name}. Its shape and paint follow the library.`,
      overridePaint: 'Painted here, so its paint stays yours. Revert Overrides takes the library paint back.',
      overrideShape: 'Reshaped here, so its shape stays yours. Revert Overrides takes the library shape back.',
      overrideBoth: 'Painted and reshaped here. Revert Overrides takes the library version back.',
      /** A station's, console's or turret's module swapped on this copy. Draft for the owner's text pass. */
      overrideModule: 'Module swapped here, so the swap stays yours. Revert Overrides takes the library module back.',
      /** A station's or console's crew spot (where its operator stands and faces) moved on this copy. Draft for the owner's text pass. */
      overrideSpots: 'Crew spot moved here, so it stays yours. Revert Overrides takes the library spot back.',
      /** Two or more kinds changed on this copy, when a module or crew spot is among them; `kinds` is the list (overrideKinds). Draft for the owner's text pass. */
      overrideMany: (kinds: string) => `Its ${kinds} were changed here and stay yours. Revert Overrides takes the library version back.`,
      /** The kinds overrideMany lists, joined as "shape, paint and module". Draft for the owner's text pass. */
      overrideKinds: { shape: 'shape', paint: 'paint', module: 'module', spots: 'crew spot' },
      /** In a library design, the prop a part belongs to (the tooltip of the name shown after its label). */
      member: (name: string) => `Part of the prop ${name}.`,
      /** The library's standing, as a tooltip line for the warning mark; a current prop has none. */
      outOfDate: 'The library changed. Reload Library updates this prop.',
      missing: "The prop library isn't there. This prop keeps its last known parts; Relocate Library finds the file.",
      otherLibrary: 'The file at the library path is another library. Relocate Library chooses the right one.',
      notInLibrary: 'The library no longer has this prop. The part stays as it is; Make Local turns it into a plain part.',
      outside: "The prop library is outside this project, so it isn't read. Relocate Library chooses the file.",
      unreadable: "The prop library is there but couldn't be read. Reload Library tries again once it is fixed.",
      noProject: 'This design has no folder yet, so its prop library has nowhere to be read from. Save the design, or open a project folder.',
    },
  },
  /** A placed part's prop and the library's standing, said after its label in the status bar and the hover name. */
  placedStatus: {
    /** `standing` is one of the words below. */
    after: (label: string, name: string, standing: string) => `${label}, prop ${name}: ${standing}`,
    current: 'up to date',
    outOfDate: 'out of date',
    missing: 'library missing',
    otherLibrary: 'another library',
    notInLibrary: 'not in the library',
    outside: 'library outside the project',
    unreadable: 'library unreadable',
    noProject: 'no folder to read the library from',
  },
  /**
   * A part in words, what it is and where (renderer/view/part-names.ts): "Hull, port, aft", "Door, Corridor". Drafts for the
   * owner's text pass.
   */
  parts: {
    /** A part whose type the app doesn't know. */
    unknown: (_part: number) => 'Part',
    /** The helm station, which needs no more than that. */
    helm: 'Helm',
    /** Where on the ship, by -1, 0 and 1. */
    side: ['port', 'center', 'starboard'] as readonly string[],
    long: ['aft', 'middle', 'fore'] as readonly string[],
    top: 'top',
    bottom: 'bottom',
    /** The second and later of parts that read the same: "Hull, port, aft 2". */
    twin: (words: string, n: number) => `${words} ${n}`,
    /** With Show Game Parts on: the part's number, and its group in the game's file. */
    numbered: (words: string, id: number) => `${words} #${id}`,
    grouped: (words: string, group: string) => `${words} (${group})`,
    /** A part that was taken out of the design meanwhile. */
    gone: 'a part that is gone',
  },
  /** The words of a key or chord as F1, the menus and tooltips show it (shared/keys.ts chordText, shownOf). */
  keys: {
    /** An action whose keys were all taken off. */
    none: 'no key',
    ctrl: 'Ctrl',
    shift: 'Shift',
    alt: 'Alt',
    /** A numpad key: 'Numpad 1', 'Numpad .'. */
    numpad: (key: string) => `Numpad ${key}`,
    named: {
      space: 'Space',
      enter: 'Enter',
      esc: 'Esc',
      backspace: 'Backspace',
      delete: 'Delete',
      tab: 'Tab',
      home: 'Home',
      end: 'End',
      pageUp: 'Page Up',
      pageDown: 'Page Down',
      insert: 'Insert',
      capsLock: 'Caps Lock',
      up: 'Up',
      down: 'Down',
      left: 'Left',
      right: 'Right',
    },
    /** Between two chords of one action: 'X or Delete'. */
    or: ' or ',
    /** Between the keys of a list the words end with "or" and one more way: 'Enter, Numpad Enter or a left click'. */
    listComma: ', ',
    /** Between an action's way and its keys in F1: 'Object › Delete, or X'. */
    orWay: ', or ',
    /** In F1 in place of a key, for what only the Modern set has one for; gone once the action has a key. */
    noClassic: 'No key in the Classic set',
    /** After the keys of a mode's or a layer's action in F1. */
    context: {
      object: ' in object mode',
      edit: ' in edit mode',
      loft: ' over a loft ring',
      toolMenu: ' in the tool menu',
      walk: ' while walking',
      preview: ` in ${PREVIEW}`,
      helm: ` at the helm in ${PREVIEW}`,
      command: ` at a command seat in ${PREVIEW}`,
      navigation: ` at the navigation station in ${PREVIEW}`,
      engineer: ` at the engineer station in ${PREVIEW}`,
      fireControl: ` at fire control in ${PREVIEW}`,
      power: ` at the power relay in ${PREVIEW}`,
      sensors: ` at the sensors in ${PREVIEW}`,
      shields: ` at the shields in ${PREVIEW}`,
      surgery: ` at the surgery station in ${PREVIEW}`,
      transporter: ` at the transporter in ${PREVIEW}`,
      uv: ' in the UV editor',
      knife: ' with the Knife open',
    },
    /** A mouse button or wheel chord's words: the button, then "-click", "-drag" or "-double-click" ('Left-click', 'Button 4-drag'). */
    mouse: {
      buttons: ['Left', 'Middle', 'Right', 'Button 4', 'Button 5'],
      click: 'click',
      drag: 'drag',
      double: 'double-click',
      wheelUp: 'Wheel up',
      wheelDown: 'Wheel down',
    },
    /** Why a row can't be rebound. */
    fixed: {
      typed: 'These keys type the amount while you move, turn or resize.',
      liftStop: "Each number is a stop on the lift's list.",
      held: 'Held down while you move, turn or resize, not pressed.',
      selectButton: 'Follows the select button, wherever it is bound.',
      hover: 'The pointer at rest, with no button pressed.',
      projectList: 'A click in the project list, not in the view.',
      field: 'A text field keeps these for its own editing, as Blender does.',
    },
  },
  /** Words F3 finds an action by besides its name. */
  searchAlso: { 'view.preview': 'Play', 'interior.steps': 'Ladder Ramp' },
  /** The F1 list's group headings, by the group each keymap row names (shared/keys.ts Binding.group). */
  keyGroups: {
    File: 'File',
    Edit: 'Edit',
    View: 'View',
    Preview: PREVIEW,
    Selection: 'Selection',
    'Edit mode': 'Edit mode',
    Transform: 'Transform',
    'UV editor': 'UV editor',
    Interior: 'Interior',
    Layers: 'Layers',
    Help: 'Help',
  } satisfies Readonly<Record<Binding['group'], string>>,
  /** What a key of Preview's is called and does where the game's Modern set has it otherwise (shared/keys.ts keymapOf); the words above and in the keymap are Classic's. */
  modernKeys: {
    'preview.jump': { label: 'Jump or Move Up', what: 'Jumps. On a ladder, in water or without gravity, moves up while held.' },
    'preview.crouch': { label: 'Crouch or Move Down', what: 'Crouches while held. On a ladder, in water or without gravity, moves down instead.' },
    'preview.sit': { label: 'Stop or Sit', what: 'Stops you while held, and sits down or stands up again.' },
    'preview.fire': { what: 'At a turret, the left mouse button fires it. This set has no key for it unless you give it one.' },
  },
  /** Each action's short name, as F3 and the keymap editor list it. The hull tools keep TEXT.hullTools. */
  actions: {
    'file.new': 'New',
    'file.open': 'Open',
    'file.openInNewWindow': 'Open in New Window',
    'file.openFolder': 'Open Folder',
    'file.import': 'Import',
    'file.export': 'Export',
    'file.save': 'Save',
    'file.saveAs': 'Save As',
    'file.shipProperties': 'Ship Properties',
    'file.finalize': 'Finalize',
    'file.saveToLibrary': 'Save to Library',
    'problem.next': 'Next Problem',
    'problem.previous': 'Previous Problem',
    'file.bringBackNotes': 'Restore Notes',
    'file.close': 'Close Tab',
    'job.first': 'Tool Set 1',
    'job.second': 'Tool Set 2',
    'job.third': 'Tool Set 3',
    'tab.next': 'Next Tab',
    'tab.previous': 'Previous Tab',
    'edit.undo': 'Undo',
    'edit.redo': 'Redo',
    'view.frameAll': 'Frame All',
    'view.frameSelected': 'Frame Selected',
    'view.front': 'Front View',
    'view.back': 'Back View',
    'view.right': 'Right View',
    'view.left': 'Left View',
    'view.top': 'Top View',
    'view.bottom': 'Bottom View',
    'view.ortho': 'Perspective / Orthographic',
    'view.flip': 'Opposite Side',
    'view.saveImage': 'Save View as Image',
    'view.animateEffects': 'Animate Effects', // Surface A Task 6; draft for the owner's text pass
    'view.pie': 'View Pie',
    'nav.orbit': 'Orbit',
    'nav.pan': 'Pan',
    'nav.zoomIn': 'Zoom In',
    'nav.zoomOut': 'Zoom Out',
    'select.click': 'Select',
    'select.add': 'Add to Selection',
    'select.behind': 'Select Behind',
    'select.hover': 'Show Part Name',
    'mode.toggle': 'Toggle Edit Mode',
    'select.points': 'Point Select',
    'select.edges': 'Edge Select',
    'select.faces': 'Face Select',
    'select.loop': 'Select Loop',
    'select.loopAdd': 'Add Loop to Selection',
    'select.box': 'Box Select',
    'select.boxRemove': 'Box Deselect',
    'select.drag': 'Drag Select',
    'select.tweak': 'Tweak',
    'select.all': 'Select All',
    'select.none': 'Select None',
    'select.invert': 'Invert Selection',
    'select.similar': 'Select Similar',
    'select.linked': 'Select Linked',
    'mesh.merge': 'Merge',
    'mesh.delete': 'Delete',
    'mesh.dissolve': 'Dissolve',
    'mesh.joinFaces': 'Join Faces',
    'mesh.joinFlat': 'Join Flat Faces',
    'object.joinFlat': 'Join Flat Faces',
    'mesh.showTriangles': 'Show Triangles',
    'mesh.slide': 'Slide',
    'slide.start': 'Switch to Slide',
    'slide.even': 'Even Slide',
    'slide.flip': 'Flip Slide',
    'slide.clamp': 'Clamp Slide',
    'snapping.toggle': SNAPPING.on,
    'snapping.grid': `Snap to ${SNAPPING.grid}`,
    'snapping.point': `Snap to ${SNAPPING.point}`,
    'snapping.edge': `Snap to ${SNAPPING.edge}`,
    'snapping.face': `Snap to ${SNAPPING.face}`,
    'snapping.closest': `Snap with ${SNAPPING.closest}`,
    'snapping.pivot': `Snap with ${SNAPPING.pivot}`,
    'proportional.toggle': PROPORTIONAL.on,
    'proportional.connected': PROPORTIONAL.connected,
    'proportional.menu': 'Falloff Menu',
    'proportional.smooth': `Falloff: ${PROPORTIONAL.smooth}`,
    'proportional.sphere': `Falloff: ${PROPORTIONAL.sphere}`,
    'proportional.root': `Falloff: ${PROPORTIONAL.root}`,
    'proportional.sharp': `Falloff: ${PROPORTIONAL.sharp}`,
    'proportional.linear': `Falloff: ${PROPORTIONAL.linear}`,
    'proportional.constant': `Falloff: ${PROPORTIONAL.constant}`,
    'transform.reachUp': 'Increase Radius',
    'transform.reachDown': 'Decrease Radius',
    'tool.knife': 'Knife',
    'knife.cut': 'Cut',
    'knife.axisX': 'Lock Line to X',
    'knife.axisY': 'Lock Line to Y',
    'knife.axisZ': 'Lock Line to Z',
    'mesh.shadeSmooth': 'Shade Smooth',
    'mesh.shadeFlat': 'Shade Flat',
    'mesh.markSharp': 'Mark Sharp',
    'mesh.clearSharp': 'Clear Sharp',
    // ---- W: what points, lines and areas are
    'body.runsOn': 'Continuous',
    'body.corner': 'Corner',
    'body.straight': 'Straight',
    'body.curved': 'Curved',
    'body.soft': 'Soft',
    'body.hard': 'Hard',
    'body.flat': 'Flat',
    'body.oneWay': 'Single Curve',
    'body.smooth': 'Smooth',
    'body.turnDiagonal': 'Turn Diagonal',
    'mesh.correctUvs': 'Correct UVs',
    'object.delete': 'Delete',
    'view.contextMenu': 'Context Menu',
    'object.duplicate': 'Duplicate',
    'object.duplicateLinked': 'Duplicate Linked',
    'object.mirrorTwin': 'Mirror Copy',
    'object.unlink': 'Unlink',
    'object.group': 'Group',
    'object.ungroup': 'Ungroup',
    'select.panelLines': 'Select Panel Lines',
    'object.detachLines': 'Detach from Hull',
    'object.attachLines': 'Attach to Hull',
    'select.inside': 'Enter Group',
    'object.join': 'Join',
    'object.separateLoose': 'Separate by Loose Parts',
    'mesh.separate': 'Separate',
    'mesh.extrude': 'Extrude',
    'repeat.last': 'Repeat Last',
    'history.list': 'Undo History',
    'select.more': 'Select More',
    'select.less': 'Select Less',
    'mesh.hide': 'Hide Selected',
    'mesh.hideUnpicked': 'Hide Unselected',
    'mesh.showHidden': 'Show Hidden',
    'object.hide': 'Hide Selected',
    'object.hideUnselected': 'Hide Unselected',
    'object.showHidden': 'Show Hidden',
    'object.lock': 'Lock Selected',
    'object.unlockAll': 'Unlock All',
    'view.localView': 'Local View',
    'view.asInGame': 'As in Game',
    'view.shipState': 'Ship State',
    'view.form': 'Form',
    'view.wireframe': 'Wireframe',
    'view.xray': 'X-Ray',
    'view.faceOrientation': 'Face Orientation',
    'view.floorView': 'Floor View',
    'floor.up': 'Floor Up',
    'floor.down': 'Floor Down',
    'view.heightCut': 'Height Cut',
    'view.clipBox': 'Clipping Box',
    'view.standHere': 'Stand Here',
    'view.walk': 'First-Person View',
    'walk.forward': 'Walk Forward',
    'walk.back': 'Walk Back',
    'walk.left': 'Walk Left',
    'walk.right': 'Walk Right',
    'walk.up': 'Walk Up',
    'walk.down': 'Walk Down',
    'walk.fast': 'Walk Faster',
    'walk.keep': 'Keep View',
    'walk.cancel': 'Restore View',
    'view.preview': PREVIEW,
    'preview.forward': 'Walk Forward',
    'preview.back': 'Walk Back',
    'preview.left': 'Walk Left',
    'preview.right': 'Walk Right',
    'preview.run': 'Run',
    'preview.up': 'Move Up',
    'preview.down': 'Move Down',
    'preview.jump': 'Jump or Brake',
    'preview.crouch': 'Crouch',
    'preview.sit': 'Sit Down',
    'preview.prone': 'Lie Down',
    'preview.keepGoing': 'Keep Walking',
    'preview.use': 'Use Door or Ladder',
    'preview.light': 'Suit Light',
    'preview.door': 'Open or Close Door',
    'preview.lock': 'Lock or Unlock Door',
    'preview.brighter': 'Brighter Room Lights',
    'preview.darker': 'Darker Room Lights',
    'preview.stop': 'Choose Lift Stop',
    'preview.cursor': 'Free Cursor',
    'preview.hand': 'Free Cursor (Hold)',
    'preview.setting': 'Change Ship Location',
    'preview.power': 'Instant Power',
    'preview.gear': 'Landing Gear Up or Down',
    'preview.level': 'Level Out', // draft for the owner's text pass
    'preview.view': 'First or Third Person',
    'preview.body': 'Change Body',
    'preview.keys': 'Change Key Set',
    'preview.again': 'Restart',
    'preview.leave': `Leave ${PREVIEW}`,
    'preview.leaveHere': 'Leave Here',
    'preview.crew': 'Crew List',
    'preview.crewUp': 'Previous Row',
    'preview.crewDown': 'Next Row',
    'preview.mission': 'Spacecraft Orders',
    'preview.units': 'Unit Orders',
    'preview.windowLeft': 'Previous Button',
    'preview.windowRight': 'Next Button',
    'preview.fight': 'Fight',
    'preview.tune': 'Tune',
    'preview.fire': 'Fire Turret',
    'preview.above': 'Top View',
    'preview.viewNearer': 'Camera Closer',
    'preview.viewFarther': 'Camera Farther',
    'preview.viewAngleDown': 'Lower Camera Angle',
    'preview.viewAngleUp': 'Raise Camera Angle',
    'preview.hudDimmer': 'Dimmer Head-Up Display',
    'preview.hudBrighter': 'Brighter Head-Up Display',
    'preview.chat': 'Crew Chat',
    'preview.screen': 'Show/Hide Display',
    'preview.helm.pitchUp': 'Nose Up',
    'preview.helm.pitchDown': 'Nose Down',
    'preview.helm.turnLeft': 'Turn Left',
    'preview.helm.turnRight': 'Turn Right',
    'preview.helm.rollLeft': 'Roll Left',
    'preview.helm.rollRight': 'Roll Right',
    'preview.helm.ahead': 'Thrust Forward',
    'preview.helm.back': 'Thrust Backward',
    'preview.helm.left': 'Thrust Left',
    'preview.helm.right': 'Thrust Right',
    'preview.helm.thrustUp': 'Thrust Up',
    'preview.helm.thrustDown': 'Thrust Down',
    'preview.helm.brakes': 'Brake',
    'preview.helm.brakesAcross': 'Brake Drift',
    'preview.helm.allStop': 'All Stop',
    'preview.helm.throttleUp': 'Increase Throttle',
    'preview.helm.throttleDown': 'Decrease Throttle',
    'preview.helm.throttleFull': 'Full Throttle Forward',
    'preview.helm.throttleFullBack': 'Full Throttle Reverse',
    'preview.helm.moorings': 'Moorings',
    'preview.helm.headlight': 'Headlight',
    'preview.helm.navigationLights': 'Navigation Lights',
    'preview.helm.beacons': 'Rotating Beacons',
    'preview.helm.strobes': 'Strobes',
    'preview.helm.gear': 'Helm Landing Gear',
    'preview.helm.drive': 'Gravity Drive',
    'preview.helm.driveHold': 'Gravity Drive Hold',
    'preview.helm.plant': 'Power Plant',
    'preview.helm.reference': 'Change Reference',
    'preview.helm.closeHullDoors': 'Close Hull Doors',
    'preview.helm.hullDoor': 'Hull Door Switch',
    'preview.helm.ftlEngage': 'Engage FTL Drive',
    'preview.helm.ftlSelect': 'Select FTL Drive',
    'preview.helm.lookRound': 'Look Around',
    'preview.helm.getUp': 'Leave Helm',
    'preview.command.headlight': 'Command Seat: Headlight',
    'preview.command.closeHullDoors': 'Command Seat: Close Hull Doors',
    'preview.command.hullDoor': 'Command Seat: Hull Door Switch',
    'preview.command.camera': 'Remote Camera',
    'preview.command.cameraNext': 'Next Camera',
    'preview.command.cameraBefore': 'Previous Camera',
    'preview.command.asCommand': 'Command Seat: Command',
    'preview.command.asEngineer': 'Command Seat: Engineer',
    'preview.command.asFireControl': 'Command Seat: Fire Control',
    'preview.command.asHelm': 'Command Seat: Helm',
    'preview.command.asNavigator': 'Command Seat: Navigator',
    'preview.command.asSensors': 'Command Seat: Sensors',
    'preview.command.asShields': 'Command Seat: Shields',
    'preview.panel.scopeUp': 'Scope: Tilt Up',
    'preview.panel.scopeDown': 'Scope: Tilt Down',
    'preview.panel.scopeLeft': 'Scope: Turn Left',
    'preview.panel.scopeRight': 'Scope: Turn Right',
    'preview.panel.scopeTop': 'Scope: Top View',
    'preview.panel.scopeToTarget': 'Scope: Target View',
    'preview.panel.scopeZoomIn': 'Scope: Zoom In',
    'preview.panel.scopeZoomOut': 'Scope: Zoom Out',
    'preview.panel.scopeZoomNormal': 'Scope: Normal Zoom',
    'preview.panel.sensorsPower': 'Sensors',
    'preview.panel.lockOn': 'Lock On',
    'preview.panel.unlock': 'Release Lock',
    'preview.panel.scan': 'Scan',
    'preview.panel.bayNext': 'Next Weapon Bay',
    'preview.panel.bayBefore': 'Previous Weapon Bay',
    'preview.panel.bayPowerLeast': 'Minimum Bay Power',
    'preview.panel.bayPowerMost': 'Maximum Bay Power',
    'preview.panel.bayPowerLess': 'Decrease Bay Power',
    'preview.panel.bayPowerMore': 'Increase Bay Power',
    'preview.panel.fire': 'Fire',
    'preview.panel.transporterPower': 'Transporter',
    'preview.panel.transporterWorld': 'Transporter: World Mode',
    'preview.panel.transporterRooms': 'Transporter: Room Mode',
    'preview.panel.transporterSensors': 'Transporter: Sensor Mode',
    'preview.panel.padsFewer': 'Fewer Transporter Pads',
    'preview.panel.padsMore': 'More Transporter Pads',
    'preview.panel.beamFrom': 'Transport From',
    'preview.panel.beamTo': 'Transport To',
    'preview.panel.transporterCenter': 'Transporter: Center Map',
    'preview.panel.ftlPower': 'Engineer: FTL Drive',
    'preview.panel.ftlSetting': 'Engineer: FTL Drive Setting',
    'preview.panel.ftlEngage': 'Engineer: Engage FTL Drive',
    'preview.panel.ftlSelect': 'Engineer: Select FTL Drive',
    'preview.panel.drive': 'Engineer: Gravity Drive',
    'preview.panel.driveHold': 'Engineer: Gravity Drive Hold',
    'preview.panel.turnTuneUp': 'Turn Rate Tuning Up',
    'preview.panel.turnTuneDown': 'Turn Rate Tuning Down',
    'preview.panel.turnTuneLeft': 'Turn Rate Tuning Left',
    'preview.panel.turnTuneRight': 'Turn Rate Tuning Right',
    'preview.panel.turnTuneHold': 'Hold Turn Rate Tuning',
    'preview.panel.accelerationTuneLeft': 'Acceleration Tuning Left',
    'preview.panel.accelerationTuneRight': 'Acceleration Tuning Right',
    'preview.panel.accelerationTuneHold': 'Hold Acceleration Tuning',
    'preview.panel.plant': 'Engineer: Power Plant',
    'preview.panel.plantTuneUp': 'Power Plant Tuning Up',
    'preview.panel.plantTuneDown': 'Power Plant Tuning Down',
    'preview.panel.plantTuneHold': 'Hold Power Plant Tuning',
    'preview.panel.shieldsPower': 'Shields',
    'preview.panel.shieldsBalance': 'Balance Shields',
    'preview.panel.supplier1': 'Power Source 1',
    'preview.panel.supplier2': 'Power Source 2',
    'preview.panel.supplier3': 'Power Source 3',
    'preview.panel.supplier4': 'Power Source 4',
    'preview.panel.supplier5': 'Power Source 5',
    'preview.panel.supplier6': 'Power Source 6',
    'preview.panel.supplier7': 'Power Source 7',
    'preview.panel.supplier8': 'Power Source 8',
    'preview.panel.consumer1': 'Power Consumer 1',
    'preview.panel.consumer2': 'Power Consumer 2',
    'preview.panel.consumer3': 'Power Consumer 3',
    'preview.panel.consumer4': 'Power Consumer 4',
    'preview.panel.consumer5': 'Power Consumer 5',
    'preview.panel.consumer6': 'Power Consumer 6',
    'preview.panel.consumer7': 'Power Consumer 7',
    'preview.panel.consumer8': 'Power Consumer 8',
    'preview.panel.antidote': 'Give Antidote',
    'preview.panel.antitoxin': 'Give Antitoxin',
    'preview.panel.decontaminate': 'Decontaminate',
    'preview.panel.defibrillate': 'Defibrillate',
    'preview.panel.bandage': 'Bandage',
    'preview.panel.surgery': 'Operate',
    'preview.panel.physicalTherapy': 'Physical Therapy',
    'preview.panel.conditionBefore': 'Previous Condition',
    'preview.panel.conditionNext': 'Next Condition',
    // The navigation chart: drafts for the owner's text pass (J4's).
    'preview.panel.chartNeighbors': 'Chart: Neighbor Sectors',
    'preview.panel.chartNames': 'Chart: System Names',
    'preview.panel.chartRings': 'Chart: Orbit Rings',
    'preview.panel.chartWormholes': 'Chart: Wormholes',
    'preview.panel.chartLeft': 'Chart: Move Left',
    'preview.panel.chartRight': 'Chart: Move Right',
    'preview.panel.chartUp': 'Chart: Move Up',
    'preview.panel.chartDown': 'Chart: Move Down',
    'preview.panel.chartCenter': 'Chart: Center on Star',
    'preview.panel.chartToShip': 'Chart: Follow Ship',
    'preview.panel.chartZoomIn': 'Chart: Zoom In',
    'preview.panel.chartZoomOut': 'Chart: Zoom Out',
    // The UV editor (Surface B): drafts for the owner's text pass (mine).
    'uv.editor': 'UV Editor',
    'uv.unwrapMenu': 'Unwrap',
    'uv.pin': 'Pin',
    'uv.unpin': 'Unpin',
    'uv.pack': 'Pack Islands',
    'uv.stitch': 'Stitch',
    'uv.weldMenu': 'Weld',
    'uv.align': 'Align',
    'uv.snapMenu': 'Snap',
    'uv.pickIsland': 'Select Island',
    'uv.modeCorners': 'Select Corners',
    'uv.modeEdges': 'Select Edges',
    'uv.modeIslands': 'Select Islands',
    'uv.flip': 'Flip',
    'uv.rotate90': 'Rotate 90°',
    'uv.pan': 'Pan UV Editor',
    'mesh.seamMenu': 'Seams',
    'surface.mark': 'Mark Tool',
    'surface.lines': 'Panel Lines Tool',
    'surface.linesFromEdges': 'Panel Lines from Edges',
    'surface.makeLens': 'Make Lens',
    'surface.selectBy': 'Select by Surface',
    'uv.saveLayout': 'Save UV Layout as Image',
    'paint.viewSource': 'Show Source View',
    'paint.viewGame': 'Show Game View',
    'paint.commitNow': 'Commit',
    'paint.startLayers': 'Start Layers',
    'paint.addLayer': 'Add Layer',
    'paint.addFillLayer': 'Add Fill Layer',
    'paint.addImageLayer': 'Add Image Layer',
    'paint.duplicateLayer': 'Duplicate Layer',
    'paint.deleteLayer': 'Delete Layer',
    'paint.layerUp': 'Move Layer Up',
    'paint.layerDown': 'Move Layer Down',
    'sheet.newTrim': 'New Trim Sheet',
    'sheet.newScreen': 'New Display',
    'sheet.newText': 'New Text',
    'sheet.mapStrip': 'Map to Last Strip',
    'sheet.trimPicture': 'Use as Trim Sheet',
    'sheet.mapBest': 'Map to Best Strips',
    'sheet.tryAnother': 'Try Other Strips',
    'sheet.pickRun': 'Select Face Run',
    // Interior's own actions, and the switch for the parts only the game reads. Drafts for the owner's text pass.
    'view.gameParts': 'Show Game Parts',
    'interior.block': 'New Room',
    'interior.outline': 'Room by Corners',
    'interior.useShape': 'Room from Model or Hull',
    'interior.platformBox': 'Platform Box',
    'interior.platformCorners': 'Platform by Corners',
    'interior.wholeFloor': 'Whole Floor Platform',
    'interior.behind': 'Next Behind',
    'interior.markEntrance': 'Mark Entrance',
    'interior.door': 'Door',
    'interior.opening': 'Opening',
    'interior.window': 'Window',
    'interior.corridor': 'Hallway',
    'interior.steps': 'Stairs',
    'interior.lift': 'Lift',
    'interior.joinRooms': 'Join Rooms',
    'interior.mergeRooms': 'Merge Rooms',
    'interior.splitRoom': 'Split Room',
    'interior.tryShip': 'Test Ship Fit',
    'interior.viewFromFloor': 'Align View to Floor',
    'interior.bakeLight': 'Bake Room Light',
    'interior.clearLight': 'Clear Baked Light',
    'interior.deleteRoom': 'Delete Room',
    'interior.layPaths': 'Lay Crew Paths',
    'interior.route': 'Test Route',
    'interior.snap': 'Snap Rooms',
    'interior.putOnFloor': 'Put on Floor',
    'interior.putOnWall': 'Put on Wall',
    'interior.hang': 'Hang from Ceiling',
    'interior.row': 'Row of Copies',
    'interior.ring': 'Ring of Copies',
    'interior.mirror': 'Mirror Objects',
    'interior.align': 'Align Objects',
    'interior.space': 'Space Evenly',
    'interior.finishInSurface': 'Open in Surface',
    'interior.saveRoom': 'Save Room',
    'interior.revertRoom': 'Revert Room',
    'interior.keepTurn': 'Keep Rotation',
    'transform.move': 'Move',
    'transform.rotate': 'Rotate',
    'transform.scale': 'Scale',
    'transform.axisX': 'Constrain to X',
    'transform.axisY': 'Constrain to Y',
    'transform.axisZ': 'Constrain to Z',
    'transform.planeX': 'Exclude X',
    'transform.planeY': 'Exclude Y',
    'transform.planeZ': 'Exclude Z',
    'transform.typed': 'Type Amount',
    'transform.snap': 'Snap',
    'transform.fine': 'Fine Steps',
    'transform.confirm': 'Confirm',
    'transform.cancel': 'Cancel',
    'tool.select': 'Select Tool',
    'tool.move': 'Move Tool',
    'tool.rotate': 'Rotate Tool',
    'tool.scale': 'Scale Tool',
    'transform.handle': 'Drag Handle',
    'tool.measure': 'Measure',
    'measure.angle': 'Measure Angle',
    'tool.annotate': 'Annotate',
    'tool.eraser': 'Eraser',
    'add.menu': 'Add Menu',
    'add.box': ADD.box,
    'add.wedge': ADD.wedge,
    'add.cylinder': ADD.cylinder,
    'add.cone': ADD.cone,
    'add.sphere': ADD.sphere,
    'add.capsule': ADD.capsule,
    'add.torus': ADD.torus,
    'add.kitPiece': ADD.kitPiece,
    'add.prop': ADD.prop,
    'add.furniture': ADD.furniture,
    'add.asMesh': ADD.asMesh,
    'door.make': 'Make Door',
    'door.editMotion': 'Edit Motion',
    'door.play': 'Play Door',
    'gear.make': 'Make Landing Gear',
    'gear.editMotion': 'Edit Gear Motion',
    'gear.play': 'Play Gear',
    'gear.takeOut': 'Remove Gear Pieces',
    'gear.putBack': 'Restore Gear Pieces',
    'gear.addPieces': 'Add Gear Pieces',
    'gear.mirror': 'Mirror Gear',
    'turret.make': 'Make Turret',
    'turret.edit': 'Edit Turret',
    'turret.takeOutBase': 'Detach Turret Base',
    'turret.takeOutGun': 'Detach Turret Gun',
    'turret.useAsBase': 'Use as Turret Base',
    'turret.useAsGun': 'Use as Turret Gun',
    'prop.make': PROP.make,
    'prop.update': PROP.update,
    'prop.dissolve': PROP.dissolve,
    'prop.makeLocal': PROP.makeLocal,
    'prop.revert': PROP.revert,
    'library.open': PROP.open,
    'library.reload': PROP.reload,
    'library.relocate': PROP.relocate,
    'tool.loft': 'Loft',
    'loft.drag': 'Move Section',
    'loft.remove': 'Delete Section',
    'tool.menu': 'Tool Menu',
    'tool.hull': 'Tools',
    'tool.cancel': 'Cancel Tool',
    'tool.apply': 'Apply Tool',
    'tool.loopCut': 'Loop Cut',
    'tool.pushPull': 'Push-Pull',
    'tool.inset': 'Inset',
    'tool.bevel': 'Bevel',
    'help.keys': 'Keys and Mouse',
    'help.connectClaude': 'Connect AI Assistant',
    'help.about': 'About Drydock',
    // Drafts for the owner's text pass: the welcome, the guide and help with bug reports.
    'help.welcome': 'Welcome',
    'help.guide': 'Getting-Started Guide',
    'help.wiki': 'Guide',
    'help.buildGuide': 'Building Guide',
    'help.claudePane': 'Claude',
    'help.checkUpdates': 'Check for Updates',
    'help.diagnostics': 'Copy Diagnostics',
    'help.logFolder': 'Open Log Folder',
    'app.preferences': 'Preferences',
    'search.menu': 'Search',
    'cursor.place': 'Place 3D Cursor',
    'view.cursorCenterFrame': CURSOR.centerFrame,
    'snap.menu': '3D Cursor Menu',
    'cursor.toSelected': CURSOR.toSelected,
    'cursor.toOrigin': CURSOR.toOrigin,
    'cursor.toGrid': CURSOR.toGrid,
    'selection.toCursor': CURSOR.selectionToCursor,
    'pivot.median': PIVOT.button(PIVOT.median),
    'pivot.individual': PIVOT.button(PIVOT.individual),
    'pivot.cursor': PIVOT.button(PIVOT.cursor),
    'pivot.active': PIVOT.button(PIVOT.active),
    'orientation.global': ORIENTATION.button(ORIENTATION.global),
    'orientation.local': ORIENTATION.button(ORIENTATION.local),
    'orientation.normal': ORIENTATION.button(ORIENTATION.normal),
    'object.copy': CLIP.copy,
    'object.paste': CLIP.paste,
    'object.pastePlain': CLIP.pastePlain,
  } satisfies Readonly<Record<ListedActionId, string>>,
  /** F3's search box (renderer/view/search-box.ts). */
  search: {
    title: 'Search',
    placeholder: 'Search by name or key',
    noMatch: 'No action matches the search.',
  },
  /** Help › About Drydock (about.html, src/about/about.ts), top to bottom: the header, then one short heading a section. */
  about: {
    title: 'About Drydock',
    tagline: 'A ship designer for Shores of Hazeron.',
    /** The build is the commit and the date, with + after the commit for a build made with uncommitted changes. */
    version: (version: string, build: string) => `Version ${version} (build ${build})`,
    copyright: '© 2026 ShadowVolt',
    licenseTitle: 'License',
    licenseLine: 'Drydock is free and open source, under the MIT License. A few parts have their own licenses, listed below.',
    licenseShow: 'MIT License',
    gameTitle: 'Shores of Hazeron',
    creditsGame: 'Shores of Hazeron was created by David Hoeft ("Haxus"), © Hazeron Freehold LLC.',
    noticeLine: "Some of Drydock's game rules are ported from the game's source code, and some of its textures ship with Drydock. Both are used under the Shores of Hazeron License.",
    noticeShow: 'Notices and licenses',
    openShoresTitle: 'OpenShores',
    creditsOpenShores: 'Made for OpenShores, the community revival of Shores of Hazeron.',
    otherTitle: 'Other software',
    otherLine: 'Drydock is built on Electron and Chromium, and uses the open source packages listed here.',
    thirdPartyShow: 'Package licenses',
    openChromium: "View Chromium's Licenses",
    /** The footer's line, beside Close. */
    unofficial: "Drydock is a fan-made tool. It isn't affiliated with OpenShores or Hazeron Freehold LLC.",
    /** An about file the build didn't write (main/about-window.ts readAboutInfo). */
    missing: (file: string) => `${file} isn't in this copy of Drydock.`,
    close: 'Close',
  },
  /**
   * Help › Copy Diagnostics and its window (main/diagnostics.ts, src/reader). Drafts for the owner's text pass.
   */
  /** The guide's window, round its pages (drafts for the owner's text pass). */
  wiki: {
    title: 'Guide',
    back: 'Back',
    contents: 'Contents',
    search: 'Search',
    pages: 'Pages',
    found: (n: number) => (n === 1 ? '1 place found' : `${n} places found`),
    first: (n: number, of: number) => `The first ${n} of ${of} places`,
    none: (words: string) => `Nothing in the guide has all of “${words}”.`,
  },
  report: {
    title: 'Diagnostics',
    note: 'Read this, then copy it into your bug report. Drydock sends nothing anywhere.',
    heading: 'Drydock diagnostics',
    contains: 'In this text: versions, your computer and graphics card, some settings, counts and sizes of the open design, and the last errors. Left out: names, file names and folders, and your design itself. Error messages have paths and quoted text taken out, but check them before you share.',
    copy: 'Copy to Clipboard',
    copied: 'Copied',
    close: 'Close',
  },
  /** The first run's welcome in an empty window (src/shell/strip.ts). Drafts for the owner's text pass. */
  welcome: {
    guideTitle: 'Getting started',
    /** The tooltip of the start page's Keys and Mouse button. */
    mouse: 'In the 3D view, drag with the middle or right button to orbit, hold Shift as you drag to pan, and turn the wheel to zoom. Click to select.',
  },
  /** The Preferences window (src/prefs): its sections, the keymap editor and the rows of the other sections. */
  prefs: {
    title: 'Preferences',
    sections: { view: 'View', input: 'Input', files: 'Files', claude: 'Claude', units: 'Units', grid: 'Grid and snap', rooms: 'Rooms', updates: 'Updates' },
    /** The Updates section. Drafts for the owner's text pass. */
    checkForUpdates: 'Daily update check',
    checkForUpdatesNote: 'Drydock asks GitHub, where its versions are published, which one is newest. GitHub sees your internet address, as it does for any download. Nothing about you or your ships is sent, and nothing is installed until you say so.',
    /** The View section: the display a new design tab starts in. */
    viewNote: 'A new tab starts in this display. Each open tab keeps its own, changed with View › As in Game, Wireframe, X-Ray and Face Orientation or the buttons over the view.',
    shading: 'Shading',
    solid: 'Solid',
    /** The View section's icon parts switch, off by default, and its note. Drafts for the owner's text pass. */
    iconPartsGame: 'Game icons',
    iconPartsNote: "Berths, posts, spots and other icon parts show Drydock's own icons. Turn this on to see the pictures the game's designer shows.",
    /** The View section's camera rows: zoom to the mouse, and the eye height Stand Here puts the camera at. */
    zoomToMouse: 'Zoom to mouse position',
    zoomToMouseNote: 'When on, the wheel zooms toward the surface under the pointer, so the view can close in on a spot inside the ship. When off, it zooms toward the depth the view turns around.',
    eyeHeight: 'Eye height',
    eyeHeightNote: "Stand Here puts the camera this high above the floor you select. The default is the eye height of the game's default character.",
    /** Whose body Preview starts with; the same choice as the key in Preview. */
    previewBody: `Body in ${PREVIEW}`,
    previewBodies: { default: 'Default human', mine: 'My character' },
    previewBodyNote: "To walk through your ship at your own height and speed, choose the .chr file you saved in the game's character creator. Drydock keeps a copy on this PC and puts nothing of it into your ships.",
    /** The user's own character: its file's name and how high its eyes are. */
    previewCharacter: 'Character file',
    characterNone: 'None',
    characterEyes: (file: string, height: string) => `${file} (eye height ${height})`,
    characterFlies: `Your character can fly in the game. In ${PREVIEW} it can't yet, so you walk.`,
    noCharacterFile: (file: string) => `${file} isn't a character file from the game. Choose a .chr file you saved in the character creator.`,
    characterNotRead: (file: string) => `${file} couldn't be read. Check that it is still there and that you can open it.`,
    /** Which of the game's two sets of keys Preview has; the same choice as the key in Preview. */
    previewKeys: `Keys in ${PREVIEW}`,
    previewKeySets: { classic: 'Classic', modern: 'Modern' },
    previewKeysNote: `The game has two sets of keys, and ${PREVIEW} has both. Choose the one you play with. Keys you changed yourself in the keymap stay as they are.`,
    /** How much of its planets Preview draws (draft for the owner's text pass). */
    previewPlanets: `Planets in ${PREVIEW}`,
    previewPlanetLevels: { auto: 'Automatic', full: 'Full', medium: 'Medium', simple: 'Simple' },
    previewPlanetsNote: `Full has the finest ground. Medium has smoother ground. Simple also has plainer air and always the old clouds, and suits older graphics cards. Automatic starts with Full and steps down if ${PREVIEW} runs slowly. A change shows at once, also while you fly.`,
    previewClouds: `Clouds in ${PREVIEW}`,
    previewCloudKinds: { old: 'Old', new: 'New' },
    previewCloudsNote: 'The game has the same two. Old is one flat layer. New has clouds with depth that you can fly through, their shadows on the ground and a bluer sky, and asks more of your graphics card. A change shows at once, also while you fly.',
    /** The keymap editor's groups, in their order: each context's title, then the keys a text field keeps. */
    contexts: {
      window: 'Window',
      object: 'Object mode',
      edit: 'Edit mode',
      loft: 'Loft',
      transform: 'Transform',
      toolMenu: 'Tool menu',
      walk: 'First-Person View',
      preview: PREVIEW,
      helm: `${PREVIEW}: helm`,
      command: `${PREVIEW}: command seat`,
      navigation: `${PREVIEW}: navigator`,
      engineer: `${PREVIEW}: engineer`,
      fireControl: `${PREVIEW}: fire control`,
      power: `${PREVIEW}: power relay`,
      sensors: `${PREVIEW}: sensors`,
      shields: `${PREVIEW}: shields`,
      surgery: `${PREVIEW}: surgery`,
      transporter: `${PREVIEW}: transporter`,
      uv: 'UV editor',
      knife: 'Knife',
      field: 'Text fields',
    },
    /** The text fields' own chords (FIELD_CHORDS), in its order. */
    field: { undo: 'Undo Typing', redo: 'Redo Typing', selectAll: 'Select All Text', copy: 'Copy', cut: 'Cut', paste: 'Paste' },
    keymap: 'Keymap',
    filter: 'Search by name or key',
    noMatch: 'No action or key matches the search.',
    capture: 'Press a key or mouse button',
    escCancels: 'Esc to cancel',
    /** The button after a row's keys that adds one more. */
    addKey: 'Add Key',
    /** The small button on a key that takes it off the action. */
    removeKey: (key: string) => `Remove ${key}`,
    /** A key's button: a click changes it. */
    changeKey: (key: string) => `Click, then press the new key or button for ${key}`,
    reset: 'Reset',
    resetTip: (label: string) => `Puts back the keys ${label} had at first`,
    resetAll: 'Reset All',
    resetAllAsk: 'Put every key and mouse button back as it was at first?',
    resetAllYes: 'Reset All',
    cancel: 'Cancel',
    /** Under a row whose key another action in a live context also has ("Also Save in Window"). Both keep it. */
    alsoBound: (label: string, context: string) => `Also ${label} in ${context}`,
    /** The press doesn't fit the row ("Frame All takes a key"); `kind` is one of `kinds`. */
    takes: (label: string, kind: string) => `${label} takes ${kind}`,
    kinds: { key: 'a key', button: 'a mouse button', keyOrWheel: 'a key or a wheel turn' },
    /** A tool menu row given a chord with Ctrl, Shift or Alt. */
    plainOnly: (label: string) => `${label} takes a key with no Ctrl, Shift or Alt: the tool menu matches plain keys.`,
    /** The zoom rows' note. */
    wheelNote: "An open tool's own use of the wheel comes first (Loop cut's count over an edge).",
    /** Under Select bound to the right button. */
    rightSelect: 'With Select on the right button, a right click keeps a handle drag but cancels a move, turn or resize, and Shift+right-click places the 3D cursor, so Shift+click no longer adds to the selection on that button.',
    /** Under a Ctrl+Alt chord on a key that types: AltGr is Ctrl+Alt on Windows. */
    altGr: 'Some keyboard layouts type a character with Ctrl+Alt and this key, so a text field may not get it.',
    emulate: 'Emulate 3-button mouse',
    emulateNote: 'When on, Alt+drag orbits and Shift+Alt+drag pans, for a mouse or trackpad with no middle button.',
    defaultProject: 'Default project folder',
    defaultProjectNone: 'Last project',
    hookFolder: 'Library hook folder',
    hookFolderNone: 'None',
    hookFolderNote: 'The library hook runs inside the game and saves your final copy to the game library. Choose the folder it writes its hook.log in.',
    choose: 'Choose…',
    clear: 'Clear',
    recentCount: 'Recent files',
    claudeNote: 'Claude Code can then work on the design in the active tab of the window you used last. Help › Connect AI Assistant… shows how to add it.',
    unitsNote: 'Lengths are shown and typed in this unit. Designs keep theirs in feet.',
    gridSize: 'Grid size',
    snapStep: 'Snap step',
    useDefault: 'Reset',
    gridNote: 'The grid size sets the lines on the ground and where points put on the ground land. The snap step sets how far G, the handles and the plane gizmo move while Ctrl is held. The defaults are 1 m and 0.5 m, or 1 ft for both.',
    /** A grid or snap value outside what is allowed; `lo` and `hi` are the limits as shown, with the unit. */
    gridRange: (what: string, lo: string, hi: string) => `${what} must be from ${lo} to ${hi}.`,
    notALength: (what: string) => `${what} needs a length, such as 0.5 or 2 ft.`,
    /** A change main refused or couldn't save. */
    notSaved: (why: string) => `The change wasn't saved: ${why}`,
  },
  dialogs: {
    designs: 'Designs (.SoH)',
    openTitle: 'Open Design',
    openFolderTitle: 'Choose Project Folder',
    saveAsTitle: 'Save Design As',
    saveCopyTitle: 'Save a Copy',
    pictureTitle: 'Add Reference Image',
    characterTitle: 'Choose Character File',
    characters: 'Characters from the game (.chr)',
    pictures: 'Images (PNG, JPEG, WebP)',
    /** Add › Kit Piece…: the open dialog for the library design the pieces come from. */
    kitTitle: 'Choose Kit Design',
    /** Preview's fight panel: the open dialog for the target's design. */
    targetTitle: 'Choose Enemy Ship',
    /** File › Import…: the open dialog for a model file. */
    modelTitle: 'Import Model',
    models: 'Models (OBJ, glTF, GLB, STL)',
    /** File › Export…: the save dialog for the model file, and its filter for each format. */
    exportTitle: 'Export Model',
    exportFilters: { obj: 'OBJ model (.obj)', glb: 'glTF binary model (.glb)' },
    /** View › Save View as Image: the save dialog for the PNG, and its filter. */
    imageTitle: 'Save View as Image',
    imageFilter: 'PNG image (.png)',
  },
  /** The question when a tab with unsaved changes is closed. */
  closeAsk: (name: string) => `Save changes to ${name} before closing?`,
  buttons: {
    save: 'Save',
    dontSave: "Don't save",
    cancel: 'Cancel',
    /** The window's close question with several unsaved tabs: saves each in turn. */
    saveAll: 'Save All',
    /** A box that only tells something. */
    ok: 'OK',
  },
  document: {
    /** The name a new design starts with. */
    untitled: 'Untitled',
    /** Shown when something edits a design that was replaced by another. */
    closedHost: 'This design was closed; the edit was not applied.',
    /** The checks failed; said once, not again for each version that fails the same way. */
    checksFailed: (error: string) => `The checks couldn't run: ${error}. The design is unchanged.`,
    /** The document worker stopped again and again, so main stopped starting it. */
    workerKeepsStopping:
      "The design's background worker keeps stopping, so Drydock has stopped starting it for this tab. Edits and saves here won't work; close the tab and open the design again.",
    /** Why the document worker stopped when it ran out of memory (shown inside workerRestarted). */
    outOfMemory: 'the last change needed more memory than this computer could give it, so it was not made',
    /** Why the document worker stopped when the core failed inside a change (shown inside workerRestarted). */
    coreFailed: 'an error in Drydock itself stopped it in the middle of a change',
    /** The document worker stopped and a new one was started with the design as the page showed it. */
    workerRestarted: (reason: string) =>
      `The design's background worker stopped (${reason}). Your design is as you see it; the undo history was lost.`,
    // The page on the Rust core: drafts for the owner's text pass (mine).
    /** The page's own part of the core stopped and was started again; the design came back from its background worker. */
    viewRestarted: 'The view stopped because of an error in Drydock and was started again. Your design, your selection and the undo history are as they were.',
    /** It stopped again and again, so it is left stopped. */
    viewKeepsStopping: 'The view keeps stopping because of an error in Drydock, so it was left stopped. Your design is safe: save it, close this tab, then open the design again.',
  },
  /** Why a check failed, when it is the app's doing. Shown to the user (checksFailed) and given to Claude. */
  checks: {
    /** The check worker stopped again and again, so main stopped starting it for this tab. A new tab starts a fresh one. */
    unavailable: 'the check worker kept stopping, so checks are off for this tab',
    /** The list's header while a newer check is on its way; the rows stay, dimmed. */
    updating: 'Checking…',
    /** Above the last good list when the newest check failed. */
    failed: (error: string) => `The last check couldn't run (${error}). The list below is from the check before it.`,
    /** A jump left out parts that are no longer in the design (deleted, or taken back by an undo). */
    partsGone: (n: number | string) =>
      Number(n) === 1 ? 'One part of this problem is no longer in the design.' : `${n} parts of this problem are no longer in the design.`,
    /** A jump left out parts the view doesn't draw (voids, say). */
    notDrawn: (n: number | string) =>
      Number(n) === 1 ? "One part of this problem isn't drawn in the view, so it isn't selected." : `${n} parts of this problem aren't drawn in the view, so they aren't selected.`,
    /** A jump left out parts hidden or locked (they are framed, not selected), and the key that shows hidden ones. */
    /** `anyHidden`: one of them is hidden, so the key that shows hidden parts is named (none for locked parts alone). */
    hiddenOrLocked: (n: number | string, anyHidden: boolean) =>
      `${n} of the parts ${Number(n) === 1 ? 'is' : 'are'} hidden or locked.${anyHidden ? ' {key:object.showHidden} shows hidden parts.' : ''}`,
    /** A jump left out parts outside local view (not framed either), and the key that ends local view. */
    outsideLocal: (n: number | string) => `${n} of the parts ${Number(n) === 1 ? 'is' : 'are'} outside local view. {key:view.localView} shows every part again.`,
    shapeNotes: 'Shape notes',
    shapeNotesTip: 'Also check the shape: faces lit from behind, slivers, T-junctions, ragged seams, shading lines and the triangle budget. Slower on big designs.',
    notChecked: 'Not checked',
    isNew: 'new',
    blocksFinalize: 'Blocks finalize',
    /**
     * The compressed size within 1% below the game's limit: the game re-encodes images and orders door states its own
     * way, so its figure can be a little higher. Draft for the owner's text pass.
     */
    compressedNearLimit: 'The game measures images and door states slightly differently, so it may refuse this design.',
    fix: 'To fix:',
    error: 'Error',
    warning: 'Warning',
    note: 'Note',
  },
  /**
   * What the Checks say of a ship, a line a cause (api.problemCauses): `words` has for each check what is wrong, what one notices in the game,
   * and what to do. No numbers and no part numbers: the rooms, the count and the distance stand beside the title, and the details have
   * the rest. Drafts for the owner's text pass.
   */
  causes: {
    ready: 'Ready for the game',
    /** `n` things keep the ship from being finalized. */
    notReady: (n: number) => (Number(n) === 1 ? 'Not ready: one thing stops this ship' : `Not ready: ${n} things stop this ship`),
    /** Some checks couldn't run, and one of them could stop the ship. */
    unsure: 'Not everything could be checked, so this ship may not be ready',
    /** The headings over the causes. */
    groups: { stops: 'Blocks finalize', breaks: 'Problems in play', shows: 'Visual problems', detail: 'Details' } as Readonly<Record<'stops' | 'breaks' | 'shows' | 'detail', string>>,
    /** What has nothing to say about it, in one line: "Fine: size, hull and doors". */
    fine: (topics: readonly string[]) => `Fine: ${topics.length > 1 ? `${topics.slice(0, -1).join(', ')} and ${topics[topics.length - 1]}` : topics.join('')}`,
    topics: { size: 'size', hull: 'hull', systems: 'systems', rooms: 'rooms', doors: 'doors', crew: 'crew', gear: 'landing gear', turrets: 'turrets', look: 'textures' } as Readonly<Record<string, string>>,
    /** Beside a title: how many findings it stands for, the rooms they are in, and the largest distance measured. */
    places: (n: number) => `${n} places`,
    rooms: (names: readonly string[]) => (names.length > 4 ? `${names.slice(0, 3).join(', ')} and ${names.length - 3} more rooms` : names.join(', ')),
    upTo: (length: string) => `up to ${length}`,
    details: (n: number) => (Number(n) === 1 ? 'Show 1 detail' : `Show ${n} details`),
    hideDetails: 'Hide details',
    /** A finding of a check with no words here: core's own title stands in for `title`. */
    words: CAUSE_WORDS,
  },
  /** What Claude is told by the window's tools. */
  claude: {
    /** A tool call that was running when the design's worker stopped. */
    workerStopped: "The design's background worker stopped before this call finished, so it may not have been applied. A new one has started with the design as the user sees it; call get_design_summary to see where it stands.",
    /** A tool call the document worker ran out of memory on. */
    workerOutOfMemory: "This call needed more memory than the user's computer could give Drydock, so it was not applied. The design is as it was before the call; a new background worker has started with it. Try a smaller model or import it in pieces.",
    /** A tool call with no window to work on. */
    noWindow: 'No Drydock window is open. Open a design in Drydock first.',
    /** A tool call while the window used last has no tab: only new_design and open_design work there. */
    noDesign: 'No design is open in the Drydock window the user used last. Call new_design or open_design to start one there.',
    /** The window with no tab closed while new_design or open_design waited to start there. */
    emptyWindowClosed: 'The Drydock window closed before it answered, so nothing was done there.',
    /** The tab closed (alone or with its window) before it answered a file call. */
    windowClosed: 'The Drydock tab closed before it answered, so nothing more was done there.',
    /** The launcher's answer to a call while it can't reach the app (launcher/drydock-mcp-app-core.cjs keeps a copy). */
    notRunning:
      "Drydock isn't running, or Claude Code connection is off in its Preferences. Call start_drydock to open it, or ask the user to start Drydock and turn that on, then try again.",
    /** The launcher's answer to a call that was under way when the app went (launcher/drydock-mcp-app-core.cjs keeps a copy). */
    lostConnection:
      'Drydock closed, or Claude Code connection was turned off, before this call finished, so it may or may not have been applied. Once Drydock is back, call get_design_summary to see where the design stands.',
    /** The launcher's answer to a call Drydock didn't answer within 15 minutes (launcher/drydock-mcp-app-core.cjs keeps a copy). */
    callTimedOut:
      "Drydock didn't answer this call within 15 minutes, so the wait was given up. It may still finish in Drydock: call get_design_summary to see where the design stands.",
    /**
     * The answer when the launcher and the app are different versions that can't connect: a launcher in the Claude
     * desktop extension older than the app, or newer (launcher/drydock-mcp-app-core.cjs keeps a copy; the app says it
     * to the older launchers itself).
     */
    outOfStep:
      "Drydock and the Drydock extension in Claude are different versions, so Claude can't work in Drydock. Ask the user to update Drydock, or to install the extension again from Help › Connect AI Assistant… in Drydock, then try again.",
    /**
     * The launcher's start_drydock tool and its answers (launcher/drydock-mcp-app-core.cjs keeps a copy). It starts the
     * app from where the app last recorded itself, and never takes a path from Claude.
     */
    start: {
      title: 'Start Drydock',
      description:
        "Opens the Drydock app on this computer if it isn't open yet, from where it was last started, and waits until Claude can work in it. Call it when another call says Drydock isn't running. It takes no arguments.",
      /** Drydock was open and connected before the call. Said after the design's line. */
      alreadyOpen: 'Drydock is already open and Claude can work in it.',
      /** Drydock was started and is connected now. Said after the design's line. */
      started: 'Drydock is open now and Claude can work in it.',
      /** Started, but the endpoint never came up: the connection is switched off. */
      connectOff:
        "Drydock is open, but Claude Code connection is off, so Claude can't reach it. Ask the user to turn on Claude Code connection in Drydock under Edit › Preferences, then try again.",
      /** No location recorded: Drydock never ran on this computer (or its settings folder is new). */
      noRecord:
        "Drydock hasn't been started on this computer yet, so it can't be opened from here. Ask the user to start Drydock once by hand; after that, start_drydock can open it.",
      /** The recorded location isn't a usable Drydock any more. */
      badRecord:
        "Drydock isn't where it was last started from any more (it may have been moved, updated or removed), so it can't be opened from here. Ask the user to start Drydock once by hand, so it notes where it is now.",
      /** The start itself failed. */
      failed: "Drydock couldn't be started from here. Ask the user to start it by hand.",
      /** It started and closed again at once. */
      closed: 'Drydock started but closed again straight away. Ask the user to start it by hand to see what is wrong.',
    },
    /** The Connect Claude Code box. */
    connectTitle: 'Connect Claude Code',
    isOn: 'Claude Code can connect to Drydock now.',
    /** The next step on Windows: the Claude desktop app. The button "Show the extension file" sits beside it. */
    desktopRoute: 'Using the Claude desktop app? Install the Drydock extension once (Settings › Extensions › Advanced settings › Install Extension…).',
    /** Said right after desktopRoute: the app loads extensions as it starts. */
    restartClaude: 'Then quit the Claude app (from the tray icon too) and open it again, so it loads the extension.',
    /** The next step where there is no desktop app (Linux). The command follows on the next line. */
    commandRoute: 'In Claude Code in a terminal, run this command ("Copy command" copies it):',
    /** The other-ways box. */
    otherWays: 'Other ways to connect…',
    otherTitle: 'Other ways to connect',
    jsonRoute: 'Or put this in the .mcp.json of a project, inside its mcpServers object ("Copy .mcp.json entry" copies it):',
    showExtension: 'Show Extension File',
    copyCommand: 'Copy command',
    copyJson: 'Copy .mcp.json entry',
    /** The extension file isn't where the app looks for it (a checkout that hasn't been built). */
    noExtension: "Drydock couldn't find its desktop extension (Drydock.mcpb). Build the app again to make it, or use the command instead.",
    turnOff: 'Turn off',
    close: 'Close',
    /** Switching the connection on failed. */
    couldNotStart: (why: string) => `Drydock couldn't let Claude Code connect: ${why}`,
    /** The first line of every box that one of Claude's tools brought up. */
    asks: 'Claude is asking',
    /** What Claude wants, under that line; what it is about follows. */
    wantsReplace: (file: string) => `Claude wants to replace ${file}.`,
    replaceOther: (design: string) => `${design} would be saved over it. That file isn't from the open design, so what is in it now would be lost.`,
    replaceChanged: (design: string) => `${design} would be saved over it. Another program changed that file since the design was last saved there, and those changes would be lost.`,
    replace: 'Replace',
    dontReplace: "Don't Replace",
    wantsOpen: (file: string) => `Claude wants to open ${file}.`,
    openUnsaved: (design: string) => `It would take the place of ${design}, which has unsaved changes.`,
    saveAndOpen: 'Save and Open',
    openUnsavedAnyway: 'Open Without Saving',
    dontOpen: "Don't Open",
    wantsFinalize: (design: string) => `Claude wants to finalize ${design}.`,
    saveAndFinalize: 'Save and Finalize',
    dontFinalize: "Don't Finalize",
    /** The title of the save dialog when Claude saves a design that has no file. */
    saveDialog: 'Claude is asking: Save Design As',
    /** request_file_access's box: the file, its place, Claude's reason, and what Allow File does. */
    wantsFile: (file: string) => `Claude wants to open ${file}, a file outside the project folder.`,
    fileReason: (reason: string) => `Claude's reason: ${reason}`,
    fileAllows: (companion: string | null) =>
      `Allow File lets Claude read and change exactly this file${companion === null ? '' : ` and its older notes file, ${companion},`} until Drydock closes.`,
    /** The dialog that asks about a file Claude wants (request_file_access). */
    allowFile: 'Allow File',
    keepClosed: "Don't Allow",
    /** request_file_access's wording in the app (FileRequestWords). */
    fileWords: {
      hint: 'They can also open it themselves with File › Open in Drydock.',
      copyInstead: 'Copy the file into the project folder instead, or ask the user to open it with File › Open in Drydock.',
      askLater: 'If they want it opened after all, they can open it with File › Open in Drydock.',
      restart: 'until Drydock restarts',
      untilAsked: 'until Drydock closes',
      untilGranted: 'until Drydock closes',
      yes: 'Allow File',
      no: "Don't Allow",
    },
    /** fileWords.copyInstead for a window with no project folder, where there is no folder to copy into. */
    copyInsteadNoProject: 'Open a project folder in Drydock (File › Open Folder) and copy the file into it, or ask the user to open it with File › Open in Drydock.',
    /** Said after a refusal of a file outside the project folder, with a project and without one. */
    outsideHint: 'If the user wants this file opened, ask them with request_file_access. They can also open it themselves with File › Open in Drydock.',
    noProjectHint: 'Open a project folder in Drydock (File › Open Folder), or ask the user with request_file_access.',
    /**
     * Said after open_design's refusal in a window with no tab, in place of the two above: request_file_access can't
     * help there (it needs a design open).
     */
    emptyHint: 'Call new_design first, or ask the user to open the file with File › Open in Drydock.',
    /** The window's project folder can't be read any more: every file is refused until the user opens one again. */
    projectMissing:
      "The project folder open in this Drydock window can't be read any more (it may have been moved or deleted), so no files can be used. Ask the user to open it again with File › Open Folder.",
    /** The status bar while one of Claude's tools waits for the user's move to end, or runs. */
    waiting: (name: string) => `Claude's ${name} is waiting for you to finish the move`,
    running: (name: string) => `Claude is running ${name}`,
    /** What the tab tells Claude after new_design, open_design and save_design; `said` is what the open said, a line each. */
    opened: (path: string, said: readonly string[] = []) => `Opened ${path}.${said.map((l) => ` ${l}`).join('')}`,
    /** What the design's builder wrote of it, after `opened`. */
    described: (text: string) => `Its builder describes it as ${JSON.stringify(text)}.`,
    /** What became of the ship's notes as it was opened, after `opened`. `held` counts them ("12 rooms and 3 named parts"). Drafts for the owner's text pass. */
    notesLost: (when: string, held: string | null) =>
      `The ship is open without the rooms, names and notes Drydock had for it. Drydock's copy from ${when}${held === null ? '' : ` has ${held}`}. The user can put it back with File › Restore Notes.`,
    notesPutBack: (when: string, held: string) => `The user put the ship's notes back from Drydock's copy of ${when}: ${held}.`,
    notesOutside: (held: string) => `The ship's rooms, names and notes came from outside its file: ${held}. The next save puts them inside.`,
    keptDesign: 'The user kept the design that was open, so nothing was opened.',
    keptForNew: 'The user kept the design that was open, so no new design was started.',
    /** The open said why it failed, a line each. */
    openFailed: (said: readonly string[]) => `Nothing was opened: ${said.join(' ')}`,
    /** open_design of a file open in another tab (in any window): that tab is shown, its window brought forward. */
    switchedTo: (path: string) => `${path} was already open in another tab, so Drydock switched to that tab.`,
    started: (name: string) => `Started a new design, ${name}. It has no file until it is saved.`,
    saved: (path: string) => `Saved to ${path}.`,
    copied: (path: string, own: string | null) => `Saved a copy to ${path}. The design ${own === null ? 'still has no file of its own' : `still has its own file, ${own}`}.`,
    saveFailed: (why: string) => `The design wasn't saved: ${why}`,
    /** A save the user said no to, and one that ended with neither a no nor a reason. */
    notReplaced: (path: string) => `The user said no to replacing ${path}, so nothing was saved. Ask them where to save instead.`,
    saveDialogClosed: 'The user closed the save dialog without choosing a file, so nothing was saved.',
    saveNoReason: "Drydock gave no reason, and the user wasn't asked anything. Try again.",
    /** save_design answers this while a question or dialog waits for the user. */
    saveWaiting: (question: string) => `Not saved yet. The save waits for the user, who has to answer in the Drydock window: ${question} Tell them. Once they have answered, call save_design again the same way.`,
    /** Another save_design came while that one waits. */
    saveBehind: (question: string) => `This save wasn't started, because an earlier one still waits for the user, who has to answer in the Drydock window: ${question} Tell them, then try again.`,
    /** What waits, in the two above. */
    waitsQuestion: (question: string, buttons: readonly string[]) => `"${question}" (${buttons.join(', ')}).`,
    waitsDialog: 'the save dialog is open, for them to choose a file.',
    /** A file command that came while the user was moving, turning or resizing parts. */
    midMove: 'The user is in the middle of moving parts in Drydock, so nothing was done. Try again in a moment.',
  },
  /** Asked before a dirty design is replaced by a new one, an opened one or a reload. */
  replaceAsk: (name: string) => `Save changes to ${name} first?`,
  /** Asked when the file changed on disk after the design was opened. */
  overwriteAsk: (name: string) =>
    `${name} was changed outside Drydock since you opened it. Saving now would replace those changes.`,
  overwriteButtons: {
    saveOver: 'Overwrite',
    saveAs: 'Save as…',
  },
  /** The status line while G, R or S runs, and the undo step it makes. */
  transform: {
    move: 'Move',
    rotate: 'Rotate',
    scale: 'Scale',
    /** `amount` is the typed text or the value, already with its unit. */
    free: (mode: string, amount: string) => `${mode}: ${amount}`,
    alongAxis: (mode: string, axis: string, amount: string) => `${mode} along ${axis}: ${amount}`,
    aboutAxis: (mode: string, axis: string, amount: string) => `${mode} about ${axis}: ${amount}`,
    offAxis: (mode: string, axis: string, amount: string) => `${mode} off ${axis}: ${amount}`,
    /** The status line with a note after it (a pivot that fell back to the median, say). */
    withNote: (line: string, note: string) => `${line}. ${note}`,
    /** Two notes after the status line, one after the other. */
    bothNotes: (first: string, second: string) => `${first} ${second}`,
    /** An axis in a frame other than Global: its letter and the orientation's name ("Z (Normal)"). */
    frameAxis: (letter: string, name: string) => `${letter} (${name})`,
    /** The step name and status line of a move, turn or resize of one piece of a turret: "Move the gun". */
    onPiece: (mode: string, piece: string) => `${mode} the ${piece}`,
    pieces: { base: 'base', gun: 'gun', screen: 'gunner screen', gunner: "gunner's place" },
  },
  /** The toolbar on the view's left edge: which handles the selection shows. The F1 list shows the same names. */
  tools: {
    label: 'Tools',
    select: 'Select',
    move: 'Move',
    rotate: 'Rotate',
    scale: 'Scale',
    /** A tool button's tooltip: its name, then what it does (the F1 list's words). */
    tip: (name: string, what: string) => `${name}. ${what}`,
    /** What a drag in the view does with each tool: in its tooltip, and in the status bar when it is picked. */
    drag: {
      select: 'Drag a part, or in edit mode a point, edge or face, to select it and move it; drag empty space to box select.',
      move: 'Drag the selection to move it; drag empty space to box select.',
      rotate: 'Drag the selection to turn it; drag empty space to box select.',
      scale: 'Drag the selection to resize it evenly; drag empty space to box select.',
    },
    /** What a drag does while the handles are hidden (the Surface tab), where Move, Rotate and Scale act as Select. Draft for the owner's text pass. */
    dragBox: 'Drag in the view to draw a selection box; what is inside it is selected.',
    /** The Select tool's tip where the handles are hidden (the Surface tab): the whole text, so a reword of the usual one cannot break it. Draft for the owner's text pass. */
    selectNoHandles: 'Shows no handles. Drag in the view to draw a selection box; what is inside it is selected.',
    /** The Shift+Space menu's title. */
    menu: 'Tools',
    /** The shelf's two groups: select, move, rotate, scale, measure, annotate and the eraser; then Loft and the hull tools. */
    viewGroup: 'View tools',
    shapeGroup: 'Shape tools',
    /** A shelf button's tooltip ends with its group's name. */
    inGroup: (tip: string, group: string) => `${tip} (${group})`,
  },
  /** The Model workspace's right panel: its title and its groups, which open and close. */
  model: {
    properties: 'Properties',
    item: 'Item',
    references: 'References',
    tool: 'Tool options',
    /** The splitter between the view and the right panel. */
    resize: 'Drag to resize the panel',
    /** A loop pick (select.loop, Alt+click by default) on an edge with no loop through it; the pick stays as it was. */
    noLoop: 'No loop runs through that edge.',
    /** The status line in edit mode: `label` is the part as partLabel names it ('Hull #7'), then how many points, edges or faces are picked. */
    picked: (label: string, n: number, mode: 'points' | 'edges' | 'faces') =>
      `${label}: ${n} ${n === 1 ? { points: 'point', edges: 'edge', faces: 'face' }[mode] : mode} selected`,
    /** Tab with no part, or more than one and none active. */
    editNeedsOne: 'Select one part first, then press {key:mode.toggle} to edit its points, edges and faces.',
    /** Shown on entering edit mode so the user immediately sees how to pick and move geometry. */
    editHint: 'Edit mode: click points, edges or faces, then drag or press G, R or S. 1 Points, 2 Edges, 3 Faces, Tab Done.',
    /** Tab on a part edit mode can't open. */
    editWrongType: (label: string) => `${label} has no points to edit. Edit mode opens on hull, mesh, window and room parts, and on game parts.`,
    /** The part being edited was deleted (by an undo or by Claude). */
    partGone: 'The part you were editing is gone, so the view is back in object mode.',
    /** The part being edited was hidden or locked (by hand, by Claude or by an undo). */
    leftHidden: 'The part you were editing was hidden or locked, so the view is back in object mode.',
    /** The header's note while local view is on (View › Local View), and its tooltip. */
    localView: 'Local view',
    localViewTip: 'Only the parts you chose are shown. {key:view.localView} or View › Local View shows the rest again.',
    /** After Select Linked. */
    /** `unseen`: see-through hull parts out of sight that share it and aren't selected. */
    linkedByMaterial: (n: number, unseen = 0) => `${n === 1 ? (unseen ? 'No other part in sight uses its materials.' : 'Only the active part uses its materials.') : `${n} parts share a material with the active part.`}${unseen ? ` So ${unseen === 1 ? 'does 1 see-through hull part' : `do ${unseen} see-through hull parts`} out of sight: View › Show Game Parts shows ${unseen === 1 ? 'it' : 'them'}.` : ''}`,
    /** The header's mode switch and select modes, with their tooltips. */
    objectMode: 'Object',
    editMode: 'Edit',
    objectModeTip: 'Object mode: select, move, turn and resize whole parts ({key:mode.toggle}).',
    editModeTip: 'Edit mode: select the points, edges and faces of the selected part ({key:mode.toggle}).',
    points: 'Points',
    edges: 'Edges',
    faces: 'Faces',
    pointsTip: 'Select points ({key:select.points}).',
    edgesTip: 'Select edges ({key:select.edges}).',
    facesTip: 'Select faces ({key:select.faces}).',
    /** The header's toggle in edit mode, for G, R and S on points, edges and faces. */
    correctUvs: 'Correct UVs',
    correctUvsTip: 'Slides the points over the texture instead of stretching it with them.',
    showTriangles: 'Show Triangles',
    showTrianglesTip: 'Draws the lines inside faces.',
    quadNoTopology: 'Single-quad part: transform only.',
    makeFaceIntoPart: 'Make Face into Part…',
    makeFaceIntoPartTip: 'Extract selected face or faces into a new part.',
    // ---- a hull's forms, drawn as cross-sections that stay open to change, a block for each of its writers. Lengths come with their unit.
    form: {
      // ---- F: the pane beside the view, and the form's card (renderer/model/form/)
      pane: {
        none: 'No form selected',
        /** What comes next, in the pane's second row. */
        pick: 'Click a form, here or on the hull.',
        noForms: 'No part of this ship has sections yet. New Form draws the first one.',
        between: 'Pull a dot between two sections, in the side view above, for another one.',
        corner: 'Drag a corner, an edge for a new corner, or the inside for the whole section.',
        cornerPicked: 'Ctrl: larger steps. Shift: fine. Esc: cancel.',
        /** While edit mode is on, which works on the part itself. */
        editing: 'Its sections wait until you leave edit mode.',
        /** Over the ship from the side: in a wide pane, and in a narrow one. */
        side: (n: number) => `${Number(n)} sections. Drag a line along, a square up or down, a dot for a new section.`,
        sideShort: 'Drag lines, squares or dots.',
        section: 'Section',
        of: (n: number, all: number) => `${Number(n)} of ${Number(all)}`,
        before: 'The section before (Page Down).',
        after: 'The next section (Page Up).',
        moves: 'Scope',
        movesTip: 'What goes along when you move a corner.',
        reach: { one: 'This Section', near: 'Nearby', all: 'All' },
        reachTip: { one: 'Only the section you see changes.', near: 'The sections near it go along, less the farther they are.', all: 'The same corner moves in every section.' },
        undo: 'Undo',
        undoTip: 'Takes back the last step ({key:edit.undo}).',
        fit: 'Fit',
        fitTip: 'Shows the whole section. {key:view.frameAll} does the same while the pointer is over the pane.',
        close: 'Close',
        closeTip: 'Puts the pane away. The form stays as it is.',
        radius: 'Radius',
        radiusTip: 'Rounds the corner.',
        deleteCorner: 'Delete Corner',
        deleteCornerTip: 'Takes it out of this section (Delete). The other sections keep theirs.',
        deleteSection: 'Delete Section',
        deleteSectionTip: 'Takes the section out of the form.',
        /** At a corner in hand: how far from the middle, and how high in the section. */
        at: (across: string, up: string) => `${across} from the middle, ${up} up`,
        /** The same across the ship's width, in a form whose halves differ: there it is fore and aft. */
        atAlong: (along: string, up: string) => `${along} along the ship, ${up} up`,
        /** The same in a section that lies flat. */
        atFlat: (across: string, along: string) => `${across} from the middle, ${along} along the ship`,
        stern: 'Stern',
        bow: 'Bow',
        /** The two sections beside this one, in the color each is drawn in. */
        beside: { y: ['aft', 'forward'], x: ['to port', 'to starboard'], z: ['below', 'above'] },
        /** Under the drawing. */
        figures: (wide: string, high: string, corners: number) => `This section: ${wide} wide, ${high} high, ${Number(corners) === 1 ? 'round' : `${Number(corners)} corners`}.`,
        step: 'It stands on the same spot as the one before it, which makes a step in the hull.',
        crosses: "The section's line crosses itself, so nothing can be made of it. Drag the corner back.",
        all: (forms: number, sections: number) => `${Number(forms) === 1 ? '1 form' : `${Number(forms)} forms`}, ${Number(sections)} sections in all.`,
        drawing: 'Section',
        sideDrawing: 'The ship from the side',
        /** Why something stays as it is. */
        lastSections: 'A form needs two sections.',
        lastCorners: 'A section needs its last corners.',
        /** Why both halves can't be alike. */
        noHalf: 'There is no half to take for both: a section has too few corners there.',
        outside: 'A section goes between two others. Drag the first or last one to make the form longer.',
        /** `gap` is 1 cm in the shown unit. */
        tooClose: (gap: string) => `There is a section closer than ${gap} to that place already.`,
        rounded: 'That is a rounded corner. Change its radius, or add the corner beside it.',
      },
      /** The status bar, after a step. */
      did: {
        corner: { one: 'Moved a corner.', near: 'Moved a corner, and the sections near it with it.', all: 'Moved a corner in every section.' },
        pulledCorner: 'Added a corner, in every section.', pulledSection: 'Added a section.',
        edge: { one: 'Changed the height.', near: 'Changed the height, and the sections near it.', all: 'Changed the height of every section.' },
        section: (at: string) => `The section stands at ${at} now.`,
        /** One dragged by its inside. */
        whole: { one: 'Moved the section.', near: 'Moved the section, and those near it with it.', all: 'Moved every section.' },
        alike: 'Both halves are alike. What you change on one happens on the other.',
        /** They weren't alike: which half is on both sides now. */
        alikeNow: { starboard: 'The starboard half is on both sides now, so the shape has changed.', forward: 'The forward half is on both sides now, so the shape has changed.', right: 'The half at the right of the drawing is on both sides now, so the shape has changed.' },
        apart: 'Each half has its own corners now. The shape is the same until you move one.',
        across: 'The copy stands across the ship from it again.',
        addSection: (at: string) => `Another section at ${at}. The form keeps its shape until you change it.`,
        addCorner: 'Another corner, in every section of the form. Drag it.',
        smooth: 'The hull runs in a curve through the sections.',
        straight: 'Straight from section to section.',
        begun: 'A block of two sections. Drag its corners, and add sections between them.',
        redrawn: 'The form is as its sections have it again.',
        deleteSection: 'Deleted the section.',
        deleteCorner: 'Took the corner out of this section. The other sections keep theirs.',
        /** After the words for the step, when something that stands on the form moved with it. */
        along: 'What stands on it went along.',
        /** What couldn't go along, after the core's own words for each; Show picks those parts. */
        left: (n: number) => (Number(n) === 1 ? "1 thing on this form couldn't go along." : `${Number(n)} things on this form couldn't go along.`),
        show: 'Show',
      },
      card: {
        title: 'Form',
        section: 'Section',
        open: 'Edit Sections',
        openTip: 'Shows the form from the side and its sections beside the view.',
        smooth: 'Smooth',
        smoothTip: 'The hull runs in a curve through the sections, not straight from one to the next.',
        alike: 'Symmetry',
        /** While they are; and while they aren't, by the half that would count. */
        alikeOffTip: 'You draw one half of a section, and the other is its mirror image. Untick it to give each half its own corners.',
        alikeTip: { starboard: 'Takes the starboard half of every section for both.', forward: 'Takes the forward half of every section for both.', right: 'Takes the half at the right of the drawing for both.' },
        bothSides: 'Both Sides',
        bothSidesTip: 'A linked mirrored copy that follows every change and move.',
        /** Under it, once one of the two was moved. */
        strayed: 'Its linked copy isn\'t across from it anymore, but still follows every change of the sections. Tick the box to put it back there.',
        /** Why there can be no copy. */
        overMiddle: 'It reaches over the middle of the ship, so it is on both sides already.',
        ends: 'Closed ends',
        endsTip: 'Which ends of the form are closed.',
        end: { both: 'Both', start: 'Start', end: 'End', none: 'None' },
        /** Where the section stands along the form, by the way its sections stand. */
        along: { y: 'Position', x: 'Position', z: 'Position' },
        /** The first or last section typed back past its neighbor goes into the form. */
        alongTip: 'Where the section stands. Typed back past its neighbor, the first or last one makes a dish.',
        width: 'Width',
        height: 'Height',
        /** The height of the section's middle; of one that lies flat, where its middle is along the ship. */
        center: { y: 'Center Height', x: 'Center Height', z: 'Center' },
        /** How far across the section's middle is, where the halves differ. */
        across: { y: 'Center offset', x: 'Center offset', z: 'Center offset' },
        name: 'Name',
        addSection: 'Add Section',
        addSectionTip: 'Halfway to the next one.',
        all: 'All Sections',
        addPast: 'Add End Section',
        addPastTip: 'Another section 2 m past the current end, the same size.',
        removeTip: 'Takes this section out.',
        /** Column heads over the table of sections. */
        columns: { along: 'Position', width: 'Width', height: 'Height', across: 'Offset', center: 'Center' },
        /** What goes along, said before anything is touched. */
        stands: (what: string, n: number) => `${what} ${Number(n) === 1 ? 'stands on it and goes along when you change it.' : 'stand on it and go along when you change it.'}`,
        plates: (n: number) => (Number(n) === 1 ? '1 plate' : `${Number(n)} plates`),
        ribs: (n: number) => (Number(n) === 1 ? '1 rib' : `${Number(n)} ribs`),
        others: (n: number) => (Number(n) === 1 ? '1 other piece' : `${Number(n)} other pieces`),
        and: (list: readonly string[]) => (list.length < 2 ? list.join('') : `${list.slice(0, -1).join(', ')} and ${list.at(-1)}`),
        byHand: 'Shaped by hand since it was drawn.',
        /** Why its fields are gray: it was shaped by hand, or edit mode is on. */
        locked: 'Go back to the sections first, or leave edit mode.',
        redraw: 'Restore Sections',
        redrawTip: 'Makes the form from its sections again.',
        redrawAsk: 'Go back to the sections? What was shaped by hand since is lost. Undo brings it back.',
        redrawYes: 'Restore',
        cancel: 'Cancel',
        cuts: 'Cuts',
        clearCuts: 'Clear Cuts',
        clearCutsTip: 'Removes every recorded cut from this form.',
        clearCutsStep: 'Clear Cuts',
        makeWindow: 'Make Window',
        makeWindowTip: 'Turns this lofted form into a translucent 3D canopy window while keeping its cross-sections editable in Loft.',
      },
      /** The 3D view while a form is new. */
      view: {
        /** A click straight along the form gives no place along it. */
        noPlace: 'Click from the side or the top to place a section.',
        dragging: (n: number, what: string, value: string) => `Section ${Number(n)}: ${what} ${value}`,
        /** In the pane's line meanwhile. */
        taking: 'Click along the form in the view for another section, or drag the rings and dots there. Esc ends that.',
        takingTip: 'Dots on the sides set the width, those on top and bottom the height, and the one in the middle its height. Shift for fine steps, Ctrl for the grid. {key:loft.remove} over a ring takes its section out.',
      },
      /** New Form, and the three it starts as. */
      start: {
        title: 'New Form',
        tip: 'Draws a hull form from sections, which stay open to change.',
        block: 'Block',
        ellipse: 'Ellipse',
        roundedBox: 'Rounded Box',
        blockTip: 'Two square sections, to draw from.',
        ellipseTip: 'Round sections, for a nacelle or a tank.',
        roundedBoxTip: 'Two sections with rounded corners.',
        way: 'Direction',
        ways: { y: 'Bow to Stern', x: 'Center to Side', z: 'Bottom to Top' },
        waysTip: { y: 'One after the other from bow to stern, as in a hull.', x: 'One after the other from the middle out, as in a pylon.', z: 'One over the other, as in a dome.' },
        points: 'Points per Section',
        pointsTip: 'How many points each section has. A rounded box of 20 has corners whose radius you can change later; with another count each point is a corner of its own.',
        pointsRange: (least: number, most: number) => `Use a whole number of points from ${Number(least)} to ${Number(most)}.`,
        corner: 'Corner radius',
        cornerTip: "The corners' radius, as a share of the section's shorter side. 0 is square, 50 is fully round.",
        cornerRange: 'Use a share from 0 to 50 %.',
        name: (n: number) => `Form ${Number(n)}`,
      },
      /** The undo steps. */
      label: {
        add: 'New Form', corner: 'Move Corner', section: 'Move Section', addSection: 'Add Section', deleteSection: 'Delete Section', addCorner: 'Add Corner', deleteCorner: 'Delete Corner', radius: 'Round Corner',
        size: 'Resize Section', edge: 'Move Section Edge', shift: 'Shift Section', alike: 'Symmetry', apart: 'Remove Symmetry', smooth: 'Smooth', bothSides: 'Both Sides', ends: 'Change Ends', redraw: 'Restore Sections',
      },
      // ---- L: the parts list, and Stands On in the picked part's card (renderer/model/outliner-rows.ts, renderer/view/stands-on-row.ts)
      list: {
        sections: (n: number) => `${Number(n)} sections`,
        bothSides: (n: number) => `both sides, ${Number(n)} sections`,
        byHand: 'shaped by hand',
      },
      standsOn: {
        title: 'Attached to',
        tip: 'The hull part this goes along with when that one changes.',
        /** What it touches, as for every part at first; and with nothing there. */
        touches: (form: string) => `Automatic (${form})`,
        nothingNear: 'Automatic',
        none: 'Nothing',
        label: 'Change Attachment',
        circle: "That one stands on this one already, so this one can't stand on it.",
      },
    },
    /** Bodies: Hull and Mesh parts that keep the points, lines and areas they were shaped with (renderer/model/body/). */
    body: {
      // ---- W: the group Shape in the right column, while something is picked in edit mode (body-card.ts)
      card: {
        title: 'Shape',
        /** Over the buttons: what they work on. */
        picked: (n: number, kind: 'points' | 'edges' | 'faces') => `${Number(n)} ${{ points: 'point', edges: 'edge', faces: 'face' }[kind]}${Number(n) === 1 ? '' : 's'}`,
        runsOnTip: 'Edges go through the selected points in one curve.',
        cornerTip: 'Edges end at the selected points, so the shape can break there.',
        straightTip: 'The selected edges run straight from point to point.',
        curvedTip: 'The selected edges curve through their points, in the direction of the edges they go on into.',
        softTip: 'The faces on both sides run into each other, with no crease to be seen.',
        hardTip: 'A sharp edge. It can curve like any other edge.',
        steps: 'Segments',
        stepsTip: 'How many straight pieces the edge is drawn in. Empty: as many as it bends for.',
        /** In the empty field: the count it has by itself. */
        stepsAuto: (n: number) => `${Number(n)} (automatic)`,
        /** In the empty field when the picked lines differ. */
        stepsDiffer: 'Mixed',
        stepsRange: (most: number) => `Use a whole number from 1 to ${Number(most)}, or leave it empty.`,
        /** One picked line's two handles, each three lengths from its end; `unit` is m or ft. */
        handles: (unit: string) => `Handles, ${unit}`,
        handlesTip: 'Which way each end of the edge sets off, and how far it goes before it bends away. Type them to bend the edge, or press Curved to let it find them again.',
        handle: (n: number) => (Number(n) === 1 ? 'First End' : 'Second End'),
        /** The undo step. */
        bend: 'Bend Edge',
        flatTip: 'Levels the selected faces. Their points move onto one plane, and edges that bulge out of it get straight.',
        oneWayTip: 'Straight one way and bent the other, like the side of a barrel. Point at a half to see its direction.',
        /** One Way's two halves. */
        along: 'Along',
        across: 'Across',
        alongTip: 'Straight along the ship, as far as the faces allow.',
        acrossTip: 'Straight across it.',
        /** One Way under Mesh › Lines and Areas, and the small menu it opens there, with Along and Across. */
        oneWayMenu: 'Single Curve…',
        whichWay: 'Straight Direction',
        smoothTip: 'Curves the edges of the selected faces and softens those between them. The border of the selection stays as hard or soft as it is.',
        /** The slider under Flat, One Way and Smooth, for areas that are smooth; its name is the undo step's too. */
        round: 'Roundness',
        roundTip: 'Moves the points inside the selection until its end is round. The border of the selection, points on hard edges and the length stay as they are. Let go, and the slider is back at 0 for another pull.',
        turnDiagonalTip: "A face that isn't level is two triangles. This parts them along the other diagonal.",
        plainLines: 'Straight new edges',
        plainLinesTip: 'What you cut, pull and draw on this part gets straight edges. Those it has stay as they are.',
        /** What the whole body costs before anything is cut from it. */
        triangles: (n: string) => `${n} triangles`,
      },
      // ---- W: the Item panel, and what a tool says that can't keep the lines (body-parts.ts)
      parts: {
        size: 'Size',
        sizeTip: 'Width, length and height. The part is scaled from its middle.',
        sizeStep: 'Set Size',
        sizeRange: 'A size must be more than 0.',
        /** Across the ship, along it, and up. */
        sizes: ['Width', 'Length', 'Height'],
        /** A field of a part without any thickness that way. */
        noSize: 'The part is flat this way, so there is nothing to scale.',
        cuts: 'Cuts',
        /** A cut's name in the list, by what it did. */
        cut: { pocket: 'Pocket', hole: 'Hole', subtract: 'Subtract', intersect: 'Intersection', union: 'Joined Shape', trim: 'Slice', split: 'Edge Cut', plates: 'Plates' },
        clearCuts: 'Clear Cuts',
        clearCutsTip: 'Removes every recorded cut from this part.',
        clearCutsStep: 'Clear Cuts',
        open: 'Open',
        openTip: 'Shows the body that made this cut, to move it and change its shape.',
        /** Two pockets are Pocket 1 and Pocket 2. */
        numbered: (name: string, n: number) => `${name} ${Number(n)}`,
        /** Over the list while the body of a cut is open in edit mode. */
        back: 'Back to Part',
        backTip: 'Goes on with the part itself. A click on it in the view does the same.',
        /** One made with a part that keeps no lines, a slice or plates. */
        cantOpen: 'Made with plain faces, so it can only be taken out.',
        takeOut: 'Remove Cut',
        takeOutStep: 'Remove Cut',
        /** One that can't be made in the part as it is now: it misses the part, or would break through it. It stays in the list and is made again as soon as it can be. */
        notMade: 'Not made',
        notMadeTip: 'Change the part or the cut back and it is made again.',
        changed: 'Another program changed this part since it was shaped here.',
        keep: 'Keep Current Shape',
        keepTip: 'Goes on from the part as it is now, with straight edges.',
        goBack: 'Restore Original Shape',
        goBackTip: 'Makes the part from its own points and edges again. What the other program did is lost.',
        /** In the panel of Subdivide, Decimate, Fillet, Shell and their like, before they run. */
        linesLost: 'This tool can\'t keep the curves of this part: afterward all its edges are straight. Undo brings them back.',
      },
      // ---- E: edit mode on a body (body-state.ts, body-drag.ts)
      edit: {
        /** The status bar's count, as `picked` of the parts without lines of their own. */
        picked: (label: string, n: number, mode: 'points' | 'edges' | 'faces') =>
          `${label}: ${Number(n)} ${{ points: 'point', edges: 'edge', faces: 'face' }[mode]}${Number(n) === 1 ? '' : 's'} selected`,
        /** The status bar when a cut's wall was clicked, and when the hull was clicked again. */
        cutOpened: 'You are shaping the body that made this cut. Click the hull to go back.',
        bodyAgain: 'Back on the hull.',
        /** A drag that was let go where the core can't make the part: its reason goes after it. */
        putBack: (why: string) => `Everything is back where it was: ${why}`,
        /** The undo step for a change of a cutter. */
        cutStep: 'Change Cut',
        /** Mesh › Shading › Shade Smooth with no two picked areas side by side. */
        softBetween: 'Shade Smooth softens the edges between faces. Select two or more that touch, or select an edge and use Soft.',
      },
    },
  },
  /**
   * The ship's directions, as the game's designer labels its grid: +y fore, -y aft, +x starboard, -x port, +z up
   * (OpenShoresMain@5972fc2 src/lib/atom/entities/design/dadesignplane.cpp:555-573). Said beside X, Y and Z wherever
   * the app reads a direction out; numeric fields keep their X, Y and Z.
   */
  ship: {
    /** One side of a plane square to `axis`: 'starboard (+x)', 'aft (-y)'. */
    side: (axis: 'x' | 'y' | 'z', sign: 1 | -1) =>
      `${({ x: ['port', 'starboard'], y: ['aft', 'fore'], z: ['down', 'up'] }[axis] ?? [axis, axis])[sign > 0 ? 1 : 0]} (${sign > 0 ? '+' : '-'}${axis})`,
    /** An axis by its index, for the status line while G, R or S runs: 'X (port and starboard)'. */
    axisName: (k: number) => ['X (port and starboard)', 'Y (fore and aft)', 'Z (up and down)'][k] ?? 'X',
    /** A location field's tooltip: which way its number grows. */
    axisTip: (k: number) => ['X: port is minus, starboard is plus.', 'Y: aft is minus, fore is plus.', 'Z: down is minus, up is plus.'][k] ?? '',
    /** The corner axis gizmo's tooltip on each axis end: the axis and its side of the ship. */
    endTip: { starboard: 'X: starboard', port: 'X: port', fore: 'Y: fore', aft: 'Y: aft', up: 'Z: up', down: 'Z: down' },
    /** The ship's directions on the view's horizon, like compass points, as the game's grid names them. */
    horizon: { fore: 'Fore', aft: 'Aft', starboard: 'Starboard', port: 'Port' },
    gizmoLabel: 'Axes. Click an end to look from that side.',
    /** The marker at the bow end of the ground's green line. */
    bow: 'Bow',
    bowTip: 'The bow: fore, +Y.',
  },
  /** The header's live symmetry switch (Model workspace). */
  symmetry: {
    label: 'Symmetry',
    /** The switch's tooltip with symmetry on: core's liveSymmetryText ("x = 0 m, +x kept"), the kept side in ship terms. */
    onTip: (text: string) =>
      `Symmetry on: ${text.replace(/([+-])([xyz]) kept$/, (_m, sign: string, axis: string) => `${TEXT.ship.side(axis as 'x' | 'y' | 'z', sign === '+' ? 1 : -1)} kept`)}. Every edit on the part is mirrored across the plane.`,
    offTip: 'Keep the part symmetric as you edit it: each edit on one half is mirrored to the other.',
    needsPart: 'Select one Hull or Mesh part first, then turn symmetry on.',
    axisTip: 'The axis square to the symmetry plane.',
    /** The tooltip of the chosen axis while symmetry is off: `word` is TEXT.symmetry.axisX and so on. */
    axisChosenTip: (word: string) => `${word} is the axis Symmetry will use when you turn it on.`,
    /** The plane choice beside the switch, in ship terms. */
    axisX: 'X',
    axisY: 'Y',
    axisZ: 'Z',
    axisXTip: "Mirror port and starboard, across the ship's middle, or the part's own middle if it sits to one side.",
    axisYTip: "Mirror fore and aft, across the ship's middle, or the part's own middle if it sits to one side.",
    axisZTip: "Mirror up and down, across the ship's middle, or the part's own middle if it sits to one side.",
    /** Turning it on over a part whose halves differ: `kept` and `other` as TEXT.ship.side gives them. */
    halvesDiffer: (label: string, kept: string, other: string) =>
      `${label}'s two halves differ. With symmetry on, the next edit rebuilds the ${other} half from the ${kept} half.`,
    makeSymmetric: 'Symmetrize',
    turnOnAnyway: 'Turn On',
    cancel: 'Cancel',
    /** The undo steps. */
    makeSymmetricStep: 'Symmetrize',
  },
  /** Edit mode's select menus. */
  /** Faces on hulls: Join Flat Faces, and the line over the view when joined faces came apart. Drafts for the owner's text pass. */
  faces: {
    /** Join Flat Faces with no part it works on in the selection. */
    needsPart: 'Select a Hull or Mesh part first.',
    /** Another program changed the shape, so these joined faces weren't found again; `parts` is how many parts had them. */
    apart: (faces: number, parts: number) =>
      `Another program changed this ship, and ${faces.toLocaleString('en-US')} joined ${faces === 1 ? 'face' : 'faces'} on ${parts === 1 ? 'one part' : `${parts.toLocaleString('en-US')} parts`} came apart.`,
    join: 'Join Flat Faces',
    joinTip: (parts: number) =>
      `Makes one face of every flat area with one look on ${parts === 1 ? 'that part' : 'those parts'}, in one undo step. That can also join faces you had left apart.`,
    dismiss: 'Close',
    dismissTip: 'Leaves the faces as they are.',
  },
  edit: {
    similarTitle: 'Select Similar',
    linkedTitle: 'Select Linked',
    byPaint: 'Paint',
    byMaterial: 'Material',
    byAttributes: 'All Settings',
    /** Select Linked's first entry: every material the active part uses. */
    everyMaterial: 'Material',
    /** A Select Linked entry for one palette slot, as the palette names it. */
    slot: (slot: number, name: string) => `Slot ${slot}: ${name}`,
    /** A palette slot's name when it holds no library texture and no named image. */
    emptySlot: 'empty',
    customImage: 'custom image',
    similarNeedsFaces: 'Switch to face select ({key:select.faces}) and select a face first.',
    linkedNeedsPart: 'Select a part with faces first.',
    /** Merge (M): its title and entries, each also the undo step's name. */
    mergeTitle: 'Merge',
    /** Mesh › Dissolve…: the Delete menu's three dissolves in a menu of their own. */
    dissolveTitle: 'Dissolve',
    atCentre: 'At center',
    atFirst: 'At first',
    atLast: 'At last',
    collapse: 'Collapse',
    byDistance: 'By distance',
    /** At first and At last greyed, and why. */
    firstLastNeedPoints: 'At first and At last work on points. Switch to point select ({key:select.points}).',
    firstLastNeedOrder: 'Click the points one by one, so the first and the last are known.',
    /** By distance's field: what it holds, and what a length that won't do gets. */
    distanceTip: 'Points closer than this are merged.',
    /** After a step that changed faces hidden in edit mode (moved a corner, cut or deleted them): they match no face now. */
    hiddenShown: (n: number) => (n === 1 ? "A hidden face was changed by this step, so it isn't hidden anymore." : `${n} hidden faces were changed by this step, so they aren't hidden anymore.`),
    /** After a merge: how many points it took away, as Blender's "Removed N vertices". */
    removedPoints: (n: number) => `Removed ${n} ${n === 1 ? 'point' : 'points'}.`,
    removedPointsMirrored: (n: number) => `Removed ${n} ${n === 1 ? 'point' : 'points'} on this half, mirrored to the other.`,
    /** By distance found no points closer than the length, as shown in the field's unit ("2 m"). */
    nothingWithin: (length: string) => `nothing within ${length}`,
    /**
     * The Delete menu (X or Delete), Blender's: delete points, edges or faces, then the dissolves and Collapse (Merge's
     * own entry). A dissolve's entry is also its undo step's name; a delete's step is named in deleteStep.
     */
    deleteTitle: 'Delete',
    deletePoints: 'Points',
    deleteEdges: 'Edges',
    deleteFaces: 'Faces',
    deleteStep: { points: 'Delete points', edges: 'Delete edges', faces: 'Delete faces' },
    /** A Delete menu entry whose kind the pick, read as edges or faces, holds none of. */
    noWhole: { edges: 'No edge has both its ends selected.', faces: "The selection doesn't cover a whole face." },
    dissolvePoints: 'Dissolve points',
    dissolveEdges: 'Dissolve edges',
    dissolveFaces: 'Dissolve faces',
    /** M or X with nothing picked. */
    nothingPicked: 'Select some points, edges or faces first.',
  },
  /** G, R or S with nothing among the selected parts that can be moved; `label` names the first part refused. */
  cantMove: (label: string) => `${label} can't be moved, turned or resized in Drydock yet.`,
  /** The item panel: the selection's location, a move, a turn and the way a screen faces. */
  /** The row of a part that is tied to another (view/belongs-row.ts). Draft for the owner's text pass. */
  belongs: {
    head: 'Belongs to',
    nothing: 'Nothing',
    gone: 'Deleted part',
    pick: 'Select in View',
    prompt: 'Click the station it belongs to. {key:tool.cancel} cancels.',
    notOne: "It can't belong to that. Click one of the stations in the list.",
    noEngineer: 'The ship has no engineer station for it. Add one first.',
    noFireControl: 'The ship has no fire control station for it. Add one first.',
    tieStep: 'Tie Part',
    untieStep: 'Untie Part',
  },
  stationLink: {
    label: 'Station link',
    attachedTo: (name: string) => `Attached to ${name}`,
    attachTo: (name: string) => `Attach to ${name}`,
    detach: 'Detach',
    detachTip: 'Remove this part from its station or turret set.',
    attachTip: 'Add this part to a station or turret set.',
    attachedCount: (n: number) => `${n} attached ${Number(n) === 1 ? 'part' : 'parts'}`,
  },
  partType: {
    label: 'Type',
    changeTip: 'Change part type.',
    searchPlaceholder: 'Search part types',
    categories: {
      structure: 'Structure',
      lights: 'Lights',
      voidsBarriers: 'Voids & Barriers',
      stationsConsoles: 'Stations & Consoles',
      screensSigns: 'Screens & Signs',
      berthsSpots: 'Berths & Spots',
      movingParts: 'Moving Parts',
      paths: 'Paths',
    },
    multiFaceTitle: 'Convert multi-face part',
    fitQuad: 'Fit to single quad',
    fitQuadTip: 'Replace mesh with one quad fitted to its bounds.',
    addFront: 'Add front quad',
    addFrontTip: 'Keep the mesh and add a new part on its front face.',
    changeStep: 'Change Part Type',
    extractStep: 'Make Face into Part',
    incompatible: 'Incompatible part type.',
    empty: 'No matching part types.',
  },
  item: {
    title: 'Item',
    nothing: 'Nothing selected.',
    /**
     * With one turret selected: which piece G, R, S and the handles act on. Whole is the turret as one part. Draft for the
     * owner's text pass.
     */
    piece: {
      label: 'Piece',
      tip: "Which piece of the turret G, R, S and the handles move, turn or resize. Whole moves the turret as one part. The other choices leave the rest of the turret where it is, and each turns and resizes about its own point: the base about its pivot, the gun about its gun pivot, the gunner screen about its center, the gunner's place about that spot. The 3D view shows the turret moving while you drag, and Esc leaves it as it was. The choice goes back to Whole when the selection changes.",
      whole: 'Whole',
      base: 'Base',
      gun: 'Gun',
      screen: 'Gunner screen',
      gunner: 'Gunner',
      pieceTip: {
        whole: 'The whole turret, as the game moves it.',
        base: 'The base the gun turns on.',
        gun: 'The gun and its firing frames.',
        screen: "The gunner's screen. The turret's set follows it.",
        gunner: "Where the gunner stands or sits, and where they look. The turret's set follows it.",
      },
    },
    location: 'Location',
    moveBy: 'Move',
    turn: 'Rotate Z',
    faces: 'Facing',
    apply: 'Apply',
    applyTip: 'Applies every value typed above as one step. Enter in a field applies its row.',
    notAnAngle: (typed: string) => `"${typed}" isn't an angle. Type a number of degrees.`,
    /** A selected reference picture's rows. */
    width: 'Width',
    picture: (file: string) => `Picture: ${file}`,
    /** Edit mode's first row: the picked points' middle, or the one picked point, as Blender's N panel. */
    median: 'Median',
    medianTip: 'The middle of the selected points. Type a new value to move them all.',
    point: 'Point',
    pointTip: 'Where the selected point is. Type a new value to move it.',
  },
  /** The References group: pictures on planes in the view, kept in the design's references folder. */
  reference: {
    add: 'Add Image…',
    addTip: 'Choose a PNG, JPEG or WebP image. A copy goes in the references folder beside the design.',
    addOn: 'View',
    none: 'No images yet.',
    /** The six views a new picture can go on, and a plane turned off them. */
    views: { front: 'Front', back: 'Back', left: 'Left', right: 'Right', top: 'Top', bottom: 'Bottom' },
    chosen: 'Custom',
    viewLabel: 'View',
    opacity: 'Opacity',
    width: 'Width',
    showTip: 'Show or hide this image in the view.',
    lockTip: 'Lock this image so it can\'t be selected, moved or resized.',
    unlockTip: 'Unlock this image.',
    lockedTip: 'This image is locked. Unlock it to move or resize it.',
    removeTip: 'Takes the image out of the design. Its file stays in the references folder.',
    setScale: 'Set scale…',
    setScaleTip: 'Click two points on the image, then type the real distance between them.',
    scalePrompt: 'Click two points on the image a known distance apart. {key:tool.cancel} stops.',
    scaleSecond: 'Now click the second point.',
    scaleLength: 'Distance',
    scaleOk: 'Scale',
    scaleOffPlane: 'Click on the image itself.',
    alignToView: 'Align to view',
    alignTip: 'Turns the selected image to face the camera, keeping its center.',
    /** The status line when a picture is picked in the view. */
    pickedPlane: (file: string) => `Image ${file}`,
    needsFolder: 'Save the design or open a project folder first, so the image has a folder to go in.',
    notImage: (name: string) => `${name} isn't a PNG, JPEG or WebP image, so it wasn't added.`,
    downscaled: (name: string, from: readonly [number, number], to: readonly [number, number]) =>
      `${name} was ${from[0]} × ${from[1]} px; it is kept at ${to[0]} × ${to[1]}.`,
    missing: (file: string) => `The image ${file} is missing, so its plane shows as an empty frame.`,
    missingShort: 'Image missing',
    notInFolder: (file: string) => `${file} isn't a file directly in the references folder, so it isn't read.`,
    isLink: (file: string) => `${file} is a link, so it isn't read.`,
    tooBig: (file: string) => `${file} is over 64 MB, so it isn't read.`,
    /** Main's own checks on a picture the page asks it to keep. */
    notPng: (name: string) => `${name} isn't a PNG image, so it wasn't kept.`,
    tooBigToKeep: (name: string) => `${name} is over 64 MB, so it wasn't kept.`,
    unreadable: (file: string, why: string) => `Couldn't read ${file}. ${why}`,
    folderIsLink: (folder: string) => `${folder} is a link or not a folder, so no images are kept there.`,
    noFreeName: (name: string) => `There are too many images named like ${name} in the references folder.`,
    notStored: (name: string, why: string) => `Couldn't keep ${name} in the references folder. ${why}`,
    notCopied: (file: string, why: string) => `${file} wasn't copied beside the new file. ${why}`,
    badCall: "The image didn't reach the app whole. Try again.",
    cantRead: (name: string) => `${name} couldn't be read as an image, so it wasn't added.`,
    cantReadSized: (name: string, size: readonly [number, number]) =>
      `${name} is ${size[0]} × ${size[1]} px and couldn't be read at that size, so it wasn't added.`,
    /** Add from link…: links typed or pasted, one a line, then one list to approve before anything is downloaded. */
    addFromLink: 'Add from link…',
    addFromLinkTip: 'Download images from web links. You see each link\'s site and size, and choose which to download, before anything is downloaded.',
    linksLabel: 'Image links (one per line)',
    linksPlaceholder: 'https://example.com/side.png',
    getLinks: 'Download',
    cancelLinks: 'Cancel',
    noLinks: 'Paste at least one link first.',
    fetching: 'Downloading…',
    approveTitle: 'Download Images',
    approveNote: 'Nothing is downloaded until you choose. Only the checked links are downloaded.',
    /** The approval's first line when Claude's add_reference_from_url asked for it. */
    claudeAsked: 'Claude asked to download these images.',
    /** The approval when every one of Claude's links was refused after its size was asked: nothing to choose. */
    refusedTitle: 'Refused Links',
    refusedNote: 'Drydock refused the links below before downloading anything. Nothing was downloaded.',
    refusedHeading: 'Refused',
    refusedOk: 'OK',
    approve: 'Download',
    decline: 'Cancel',
    sizeUnknown: 'size unknown',
    /** A size in bytes as the list shows it: 180 KB, 2.4 MB. */
    size: (bytes: number) => (Number(bytes) < 1024 * 1024 ? `${Math.max(1, Math.round(Number(bytes) / 1024))} KB` : `${(Number(bytes) / (1024 * 1024)).toFixed(1)} MB`),
    /** The list's total: the known sizes added up, and how many links didn't say. */
    total: (size: string, unknown: number) =>
      Number(unknown) > 0 ? `Total ${size}, plus ${unknown} of unknown size` : `Total ${size}`,
    added: (url: string, file: string) => `${url}: added as ${file}.`,
    addedCount: (n: number) => (Number(n) === 1 ? 'Added 1 image.' : `Added ${n} images.`),
    /** Why one link wasn't added. */
    badLink: (text: string) => `${text} isn't a web link, so it wasn't downloaded.`,
    notHttps: (url: string) => `${url} isn't an https link, so it wasn't downloaded.`,
    redirectNotHttps: (url: string) => `${url} redirects away from https, so it wasn't downloaded.`,
    tooManyRedirects: (url: string) => `${url} redirects too many times, so it wasn't downloaded.`,
    serverSaid: (url: string, status: number) => `${url} answered with code ${status}, so nothing was downloaded.`,
    tooManyLinks: (max: number) => `That's more than ${max} links, so nothing was downloaded. Add up to ${max} at a time.`,
    linkTooBig: (url: string) => `${url} is over 64 MB, so it wasn't downloaded.`,
    batchTooBig: (url: string) => `${url} would take this batch over 256 MB, so it wasn't downloaded.`,
    timedOut: (url: string) => `${url} took over 30 seconds, so it was stopped.`,
    notAPicture: (url: string) => `${url} isn't a PNG, JPEG or WebP image, so it wasn't added.`,
    samePicture: (url: string, first: string) => `${url} is the same image as ${first}, so it was added once.`,
    /** Claude's answer for a link refused after its size was asked: the user saw the reason, Claude gets this. */
    refusedBeforeDownload: (url: string) => `${url} was refused before download.`,
    /** Claude's answer for a link of its own on a local network, refused before any request to it. */
    localAddress: (url: string) => `${url} was refused: a local-network address.`,
    /** The same link as the user sees it in the approval: blocked, and why. */
    localBlocked: (url: string) => `Blocked: ${url} is on a local network. Links Claude asks for can't reach local addresses.`,
    /** Claude's answer for a link of its own whose host couldn't be looked up, refused before any request to it. */
    noAddress: (url: string) => `${url} was refused: its address couldn't be looked up.`,
    /** The same link as the user sees it in the approval. */
    noAddressBlocked: (url: string) => `Blocked: the address of ${url} couldn't be looked up, so it can't be checked for a local network.`,
    notApproved: (url: string) => `${url} wasn't downloaded: the download wasn't approved.`,
    /** A link not yet in when its tab closed. */
    windowClosed: (url: string) => `${url} wasn't downloaded: its tab closed.`,
    /** Pictures that came in after another design was opened in the window: one line a link, and one for the status bar. */
    otherDesign: (url: string) => `${url} wasn't added: another design was opened while it downloaded.`,
    designChanged: 'Another design was opened while the images downloaded, so they weren\'t added.',
    notChosen: (url: string) => `${url} wasn't checked, so it wasn't downloaded.`,
    linkFailed: (url: string, why: string) => `${url} couldn't be downloaded. ${why}`,
  },
  /**
   * The Surface workspace's textures (Surface A). Drafts for the owner's text pass (mine, 2026-12-14): the import
   * preview's labels and the textures folder's refusals and notes.
   */
  surface: {
    needsFolder: 'Save the design or open a project folder first, so the texture has a folder to go in.',
    notPng: (name: string) => `${name} isn't a PNG, and no copy of its pixels came with it, so it wasn't kept.`,
    notStored: (name: string, why: string) => `Couldn't keep ${name} in the textures folder. ${why}`,
    notCopied: (file: string, why: string) => `The texture ${file} wasn't copied beside the new file. ${why}`,
    /** Why a texture wasn't copied: the textures folder it is in. Draft for the owner's text pass. */
    folderNotRead: 'The textures folder it is in is missing, or is a link, which Drydock doesn\'t follow.',
    renamedOnCopy: (file: string, to: string) => `Another file named like ${file} was already beside the new file, so this texture was kept as ${to}.`,
    /**
     * Layered textures on the Surface tab (Surface C Task 18B): the header's Source and Game and Commit now, the Layers
     * list, the texture row's extras, Save UV Layout as Image, what another program's change to a file asks, and what F3
     * says of each. Draft for the owner's text pass.
     */
    layers: {
      header: {
        sheet: 'Texture',
        source: 'Source',
        game: 'Game',
        sourceTip: 'Show each texture as its layers make it, in full color, while you work on it.',
        gameTip: 'Show each texture as the game gets it: the sheet from the last commit.',
        commit: 'Commit',
        commitTip: 'Draw the layers of each changed texture onto its sheet now, as one undo step. Saving does the same.',
        nothingTip: 'Nothing to commit: every sheet already matches its layers.',
        checkingTip: 'Checking which sheets are behind their layers.',
        committing: 'Committing',
        committingTip: 'Drawing the sheets from their layers. A large texture can take a few seconds, and you can keep working.',
      },
      panel: {
        tools: 'Layer actions',
        more: 'More for this layer',
        list: 'Layers, top first',
        add: 'Add Layer',
        addTip: 'Add an empty paint layer above the selected layer.',
        addFill: 'Add Fill Layer',
        addFillTip: 'Add a layer of one color above the selected layer. Choose the color above this list, or make it a gradient. With a mask, it becomes worn edges or dust in the corners.',
        addImage: 'Add Image Layer',
        addImageTip: 'Add an image file as a layer above the selected layer. You can also drop a file on this list.',
        duplicate: 'Duplicate Layer',
        duplicateTip: 'Copy the selected layer, with its settings, just above it.',
        delete: 'Delete Layer',
        deleteTip: 'Delete the selected layer. Undo brings it back.',
        up: 'Move Layer Up',
        upTip: 'Move the selected layer up one place, in front of the layer above it.',
        down: 'Move Layer Down',
        downTip: 'Move the selected layer down one place, behind the layer under it.',
        start: 'Start Layers',
        startTip: "Paint this texture in layers. Its picture becomes the bottom layer, with an empty paint layer above it, and nothing on the ship changes.",
        startTipGame: "Paint this texture in layers. The game's picture is copied into this design as the bottom layer, with an empty paint layer above it.",
        none: 'Select a texture in the list above to see its layers.',
        plain: (name: string) => `${name} is one picture. Start layers to work on it in layers, with its picture kept as the bottom one.`,
        plainGame: (name: string) => `${name} is one of the game's own textures. Start layers to copy its picture into this design and work on the copy, which then counts toward the design's memory.`,
        size: (w: number, h: number) => `${w} x ${h} px`,
        /** The slot these layers were on is another texture's now. `why` is the end of a sentence, in core's words. */
        misplaced: (why: string) => `These layers aren't shown on the ship: ${why}.`,
        gameBehind: 'The Game view shows the last commit, not these layers. Switch to Source to see them, or use Commit.',
        rowTip: (kind: string) => `${kind} layer. Click to select it, drag it to move it, double-click its name to rename it.`,
        kinds: { paint: 'Paint', fill: 'Fill', image: 'Image', strips: 'Strips', text: 'Text', screen: 'Display' },
        hide: 'Hide Layer',
        show: 'Show Layer',
        hideTip: 'Hide this layer',
        showTip: 'Show this layer',
        nameTip: (name: string) => `${name}. Double-click to rename it.`,
        /** A layer's file, as the user finds it in the design's folder; a layer's row tooltip and its menu's first line. */
        fileTip: (file: string) => `File: ${file}.`,
        fileLine: (file: string) => `File: ${file}`,
        fileNone: 'No file yet. Saving the design gives this layer one.',
        /** A layer read from a file the design has no record of: a save leaves that file alone. */
        fileOffRecord: (file: string) => `File: ${file}. The design has no record of this file, so the next save writes the layer to a new one.`,
        opacity: 'Opacity',
        opacityTip: 'How much of the selected layer shows. Let go to keep the new opacity, or press Esc while you drag to go back.',
        figure: 'Opacity in percent',
        figureTip: 'Opacity of the selected layer. Click to type one from 0 to 100.',
        blend: 'Blend',
        blendTip: 'How the selected layer mixes with the layers under it.',
        /** A layer's opacity and blend on its row: each only when it isn't 100% or Normal. */
        about: (percent: number, blend: 'normal' | 'multiply' | 'screen' | 'overlay') => [...(percent === 100 ? [] : [`${percent}%`]), ...(blend === 'normal' ? [] : [{ multiply: 'Multiply', screen: 'Screen', overlay: 'Overlay' }[blend]])].join(' '),
        blends: { normal: 'Normal', multiply: 'Multiply', screen: 'Screen', overlay: 'Overlay' },
        menu: { title: 'Layer', add: 'Add Layer', addFill: 'Add Fill Layer', addImage: 'Add Image Layer…', mask: 'Mask…', duplicate: 'Duplicate', delete: 'Delete', up: 'Move Up', down: 'Move Down', rename: 'Rename' },
        noSources: "The texture's picture couldn't be read, so its layers weren't started.",
        sizeAsk: (name: string, w: number, h: number, sw: number, sh: number) => `${name} is ${w} x ${h} px, and these layers are ${sw} x ${sh} px. Fit the picture to the layers, or keep its pixels as they are at the middle of the layer?`,
        fit: 'Fit',
        keepPixels: 'Keep Pixels',
        cancel: 'Cancel',
      },
      steps: {
        blend: (name: string) => `Set blend of ${name}`,
        hide: (name: string) => `Hide ${name}`,
        show: (name: string) => `Show ${name}`,
        opacity: (name: string) => `Set opacity of ${name}`,
        mask: (name: string) => `Set mask of ${name}`,
        noMask: (name: string) => `Remove mask of ${name}`,
        rename: (name: string) => `Rename ${name}`,
        add: 'Add layer',
        addFill: 'Add fill',
        fill: (name: string) => `Change fill of ${name}`,
        duplicate: (name: string) => `Duplicate ${name}`,
        remove: (name: string) => `Delete ${name}`,
        move: (name: string) => `Move ${name}`,
        start: (name: string) => `Start layers on ${name}`,
        addImage: (name: string) => `Add ${name} as layer`,
      },
      /** The picked fill layer's color or gradient, under its mask. Draft for the owner's text pass. */
      fill: {
        title: 'Layer fill',
        kind: { label: 'Fill', tip: 'One color all over, or a gradient between two. A gradient runs across the ship, over all the faces with this texture, and uses many of the 256 colors its sheet can hold.' },
        kinds: { color: 'Solid color', linear: 'Linear gradient', radial: 'Radial gradient' },
        color: 'Color',
        from: 'From',
        to: 'To',
        middle: 'Middle',
        rim: 'Rim',
        toward: { label: 'Direction', tip: 'The side of the ship where the gradient reaches its second color.' },
        fit: 'Fit to Faces',
        fitTip: 'Run the gradient over all the faces with this texture as they are now. Use this after you change the hull or put the texture on other faces.',
        noFaces: 'No face shows this texture yet, so a gradient has nothing to run across. Put the texture on some faces first.',
        flat: 'The faces with this texture are flat that way, so a gradient has nothing to run across. Choose another direction.',
        /** A texture stored in two colors gets more: its sheet's memory now, and at most after the next commit. */
        grows: (name: string, now: string, then: string) => `${name} is stored in two colors now. With more than two, its sheet grows from ${now} to ${then} bytes of the game's memory at the next commit.`,
      },
      /** The mask form under the picked layer's controls (M2): where a layer shows, by the ship's shape. Draft for the owner's text pass. */
      mask: {
        button: (now: string) => `Mask: ${now}`,
        buttonTip: 'Where on the ship the selected layer shows: near edges, in corners, by height, by the way a surface faces, or on selected faces.',
        none: 'None',
        paintedShort: 'Painted',
        title: (name: string) => `Mask of ${name}`,
        painted: 'This layer has a painted mask. A mask made here takes its place; undo brings the painted one back.',
        about: 'A mask only decides where the layer shows. It adds no shading, and it follows the shape of the ship: change the hull, and the next commit draws the mask to fit.',
        how: 'Rule combination',
        hows: { both: 'And', either: 'Or', not: 'Except' },
        firstHows: { both: 'Show', either: 'Show', not: 'Hide' },
        kind: 'Rule type',
        kinds: { 'outer-edge': 'Outer edges', 'inner-corner': 'Inner corners', height: 'Height', facing: 'Facing', faces: 'Selected faces' },
        reach: { label: 'Reach', tip: 'How far from the edge the layer shows.' },
        soft: { label: 'Fade', tip: 'Over what distance the layer fades out before it ends. 0 gives a hard border.' },
        softAngle: { label: 'Fade', tip: 'Over how many degrees the layer fades out before it ends. 0 gives a hard border.' },
        sharper: { label: 'Minimum angle', tip: 'Edges that turn less than this are left out, so the facets of a round hull do not count. A box has edges of 90°.' },
        from: { label: 'From', tip: 'The lower end. Leave it empty to start at the bottom.' },
        to: { label: 'To', tip: 'The upper end. Leave it empty to go up to the top.' },
        noEnd: 'no end',
        over: 'Height origin',
        overs: { ship: 'Ship origin', floor: 'Room floor' },
        toward: 'Surface direction',
        towards: { up: 'Up', down: 'Down', fore: 'Fore', aft: 'Aft', port: 'Port', starboard: 'Starboard', other: 'Custom direction' },
        within: { label: 'Maximum angle', tip: 'How far a surface may lean away from that direction and still show the layer.' },
        faceCount: (n: number) => (n === 1 ? '1 face' : `${n} faces`),
        usePicked: 'Use Selected Faces',
        usePickedTip: 'Put the faces selected in the view in this mask, in place of the ones it has.',
        nonePicked: 'No faces are selected in the view.',
        rough: 'Rough borders',
        roughTip: 'Break up the borders of the mask with a random pattern, so that none of them is a straight line.',
        size: { label: 'Size', tip: 'How large the blotches of the pattern are.' },
        amount: { label: 'Depth', tip: 'How deep the pattern eats into the mask. On selected faces alone, how much of them it takes out.' },
        again: 'New Pattern',
        againTip: 'Try another random pattern of the same size and depth.',
        addRule: 'Add Rule',
        addRuleTip: 'Add another rule under these.',
        removeRule: 'Remove Rule',
        apply: 'Apply',
        applyTip: 'Keep this mask, as one undo step.',
        cancel: 'Cancel',
        cancelTip: 'Go back to the mask the layer had (Esc).',
        remove: 'Remove Mask',
        removeTip: 'Take the mask off, so the layer shows everywhere.',
        badNumber: 'A number marked red is out of range or is not a number.',
        faults: {
          noRule: 'Add a rule first.',
          noFaces: 'Select faces in the view, then choose Use Selected Faces.',
          noHeight: 'Type a height in From, in To or in both.',
          upsideDown: 'From has to be lower than To.',
        },
      },
      /** Why a layer action is gray, or why the layers can't be shown. */
      why: {
        noneHere: 'No layer is selected.',
        layerGone: 'That layer is gone, so nothing was changed.',
        maskedCopy: "A layer with a painted mask can't be copied here, since its mask would not come with it.",
        lastLayer: 'A texture keeps at least one layer.',
        alreadyTop: 'This layer is the top one already.',
        alreadyBottom: 'This layer is the bottom one already.',
        unknown: "This texture's layers hold something this version of Drydock can't use. They are kept as they are, and can't be changed here.",
        copyNotLoaded: "This layer's picture isn't loaded, so the layer can't be copied.",
        /** Why none of a texture's layers show, by the layers at fault. `others`: there are layers besides them. */
        notLoaded: (names: readonly string[], others: boolean) => `${names.length === 1 ? `The picture of ${names[0]!} isn't` : `The pictures of ${layerList(names)} aren't`} loaded, so the ship shows the last sheet and not these layers.${freesOthers(names, others)}`,
        wrongSize: (names: readonly string[], w: number, h: number, others: boolean) => `${names.length === 1 ? `The picture of ${names[0]!} isn't` : `The pictures of ${layerList(names)} aren't`} ${w} x ${h} px like the texture's layers, so the ship shows the last sheet and not these layers.${freesOthers(names, others)}`,
        noColor: (names: readonly string[], others: boolean) => `${layerList(names)} ${names.length === 1 ? 'uses' : 'use'} a design color this design doesn't have, so the ship shows the last sheet and not these layers.${freesOthers(names, others)}`,
      },
      commit: {
        step: 'Commit',
        nothing: 'Nothing to commit: every sheet already matches its layers.',
        working: (n: number) => `Drawing ${n < 2 ? 'the sheet' : `${n} sheets`} from the layers. A large texture can take a few seconds.`,
      },
      /** The texture row's menu and the UV editor's Layout menu. */
      rowMenu: {
        start: 'Start Layers',
        layout: 'Save UV Layout as Image…',
        layoutPicture: 'Save UV Layout with Picture…',
        noFaces: 'No face uses this texture yet, so it has no layout.',
        noPicture: 'The design has no picture of its own for this texture, so there is nothing to put under the lines.',
      },
      uvMenu: {
        button: 'Layout',
        tip: 'Save the UV layout as a picture to paint over in another program.',
        title: 'UV layout',
        pick: 'Select a texture in the palette first.',
      },
      layout: {
        noTexture: "The texture isn't in the list.",
        noFaces: (name: string) => `No face uses ${name} yet, so it has no layout.`,
        drawing: (name: string) => `Drawing the UV layout of ${name}.`,
        notSaved: "The UV layout wasn't saved.",
        saved: (name: string) => `Saved the UV layout as ${name}.`,
        file: 'uv layout',
        fileWithPicture: 'uv layout with picture',
      },
      actions: {
        noLayers: 'No texture is painted in layers yet. Select a texture and use Start Layers.',
        notLayered: "The selected texture isn't painted in layers yet.",
        pickTexture: 'Select a texture in the palette first.',
        alreadyLayered: 'This texture is painted in layers already.',
        working: 'A commit is running.',
      },
      /** The mark on the row of a texture or a layer whose file another program changed, by what stands in the way. Its tooltip and menu ask the whole question (paint.outside below). */
      outside: {
        conflict: 'File changed',
        size: 'Image size changed',
        unreadable: 'File unreadable',
        gone: 'File missing',
      },
    },
    /** A font file the user picks. Drafts for the owner's text pass. */
    fonts: {
      dialog: 'Choose a Font File',
      filter: 'Fonts',
      tooBig: (name: string) => `${name} is larger than 8 MB, the most Drydock takes for a font.`,
      unreadable: (name: string, why: string) => `${name} couldn't be read (${why}).`,
      missing: (files: readonly string[]) => {
        const one = files.length === 1;
        return `The font ${one ? 'file' : 'files'} ${files.join(', ')} ${one ? "isn't" : "aren't"} in the textures folder, or ${one ? 'holds' : 'hold'} other bytes than the design was made with. The sheets with that lettering stay as they are, and their text can't be changed until you put ${one ? 'the file' : 'the files'} back and open the design again.`;
      },
      notAFont: (name: string, why: string) => `${name} can't be used: ${why.replace(/\.$/, '')}. Drydock reads TrueType and OpenType fonts (.ttf, .otf).`,
    },
    /** Painting in layers (Surface C). Drafts for the owner's text pass. */
    paint: {
      /** A layer's old file stays as it is and the layer goes into a new one: why, by what stood in the way. */
      layerKept: {
        changed: (file: string, to: string) => `${file} isn't as Drydock last read or saved it for this design, so it was left as it is and the layer was saved as ${to}.`,
        link: (file: string, to: string) => `${file} is a link, so it was left as it is and the layer was saved as ${to}.`,
        notOurs: (file: string, to: string) => `Drydock can't be sure that ${file} is its own file for this design, so it was left as it is and the layer was saved as ${to}.`,
        shared: (file: string, to: string) => `${file} may belong to another picture or design in this folder too, so it was left as it is and the layer was saved as ${to}.`,
        refused: (file: string, to: string, why: string) => `${file} couldn't be replaced${why ? ` (${why})` : ''}, so the layer was saved as ${to}. Another program may have the file open.`,
        // Draft for the owner's text pass.
        outside: (file: string, to: string) => `Another program saved ${file} last, so it was left as it is and the layer was saved as ${to}. That is the layer's file now, so edit ${to} in other programs from here on.`,
      },
      // Draft for the owner's text pass (Surface C Task 18A): a texture file another program changed while the design is open.
      outside: {
        /** The undo step of a file loaded. */
        step: (file: string) => `Load ${file}`,
        /** A layer as the notices name it. */
        layer: (layer: string, texture: string) => `${layer} on ${texture}`,
        conflict: (file: string, what: string) => `Another program saved ${file}, and ${what} has changed in Drydock too. Use the file, or keep what Drydock has? If you keep it, the next save writes the layer to a new file and leaves this one as it is.`,
        undone: (file: string, what: string) => `Another program saved ${file}. An earlier version was loaded into ${what} and then undone, so nothing was loaded this time. Use the file, or keep what Drydock has? If you keep it, the next save writes the layer to a new file and leaves this one as it is.`,
        /** After a question whose answer loads the file, while there are steps to redo. */
        dropsRedo: ' Loading it now also drops the steps you can still redo.',
        redo: (file: string, what: string) => `Another program saved ${file}. Loading it into ${what} now would drop the steps you can still redo. It loads once there is nothing left to redo, or right away if you choose Use File.`,
        moved: (file: string, what: string, now: string) => `Another program saved ${file}, and Drydock keeps ${what} in ${now}. Use the file to load it and keep the layer in it again, or keep what Drydock has and edit ${now} in other programs from here on.`,
        part: (file: string, texture: string) => `Another program saved ${file}. Drydock has no record of which part of it ${texture} shows, so nothing was loaded. Use the file to put all of it on ${texture}, or keep the picture it has.`,
        /** Another program also put a picture in the ship since Drydock last saved it. Draft for the owner's text pass. */
        ship: (file: string, texture: string) => `Another program saved ${file}, and the picture of ${texture} in the ship has changed outside Drydock too. Use the file, or keep the picture the ship has?`,
        /** A source file changed while the design was closed: a note, as nobody asked. */
        partClosed: (file: string, texture: string) => `Another program changed ${file} while this design was closed. Drydock has no record of which part of it ${texture} shows, so nothing was loaded. Replace image puts all of it on ${texture}.`,
        /** A source file nobody knows to be newer holds another picture than the ship: a note when the design was opened. */
        differs: (file: string, texture: string) => `${file} holds another picture than ${texture} shows, and Drydock can't tell which is newer, so the ship keeps the picture it has. To use the file instead, choose it with Replace image.`,
        /** The same where the two pictures can't be compared: the file has changed, and the design was saved by another program too. */
        unsure: (file: string, texture: string) => `${file} has changed, and Drydock can't tell whether the picture ${texture} has now is older or newer, so the ship keeps that one. To use the file instead, choose it with Replace image.`,
        size: (file: string, size: string, what: string, layers: string, mine: boolean, own: boolean) => `Another program saved ${file} at ${size} px, and ${what} is ${layers} px. Resample the file to that size, or keep what Drydock has?${mine ? ' The layer has changed in Drydock too, and resampling replaces that.' : ''}${own ? ' Either way, the next save writes the layer to a new file and leaves this one as it is.' : ''}`,
        px: (w: number, h: number) => `${w.toLocaleString('en-US')} x ${h.toLocaleString('en-US')}`,
        unreadable: (file: string, why: string, what: string) => `Another program changed ${file}, and Drydock can't load it, as ${why}. ${what} stays as it is.`,
        goneLayer: (file: string, what: string) => `${file} is gone from the textures folder. Drydock still has ${what}, and the next save writes it again.`,
        goneSource: (file: string, texture: string) => `${file} is gone from the textures folder. ${texture} keeps the picture stored in the design.`,
        use: 'Use File',
        keep: 'Keep Current',
        resample: 'Resample File',
        again: 'Try again',
        dismiss: 'Dismiss',
        more: (n: number) => `${n} more ${n === 1 ? 'file' : 'files'}`,
        /** Why a file can't be loaded, as the end of a sentence about it. */
        why: {
          link: "it is a link, which Drydock doesn't follow",
          large: 'it is larger than 64 MB',
          busy: 'another program has it open or is still writing it',
          notWhole: "it isn't a whole PNG",
        },
        linkedFolder: "The textures folder is a link, so Drydock doesn't watch it. Changes other programs save there don't come in while the design is open.",
        /** A notice answered twice, or about a layer that has gone since. */
        settled: 'That file needs no answer any more.',
        /** A save to another folder while a notice waited. */
        leftBehind: (files: string) => `What another program saved in ${files} stays in the folder this design was in before. It wasn't loaded.`,
        sheetStays: (texture: string, why: string) => `${texture} keeps its last committed sheet, as ${why}.`,
      },
      layerUnsaved: (file: string, why: string) => `The layer ${file} couldn't be saved (${why}). The design still has unsaved changes; save it again where its textures folder can be written.`,
      /** Main asked for a layer's pixels twice and they never came. */
      layerGone: (file: string) => `The layer file ${file} is missing and its paint couldn't be read, so it wasn't saved.`,
      /** The companion file names the layers, so without it the design opens without them. */
      companionUnsaved: 'The design still has unsaved changes: the list of its paint layers is in no file yet.',
      /** A texture whose layers can't be drawn, or don't fit their sheet. `why` is the end of a sentence, in core's words. */
      lastSheet: (name: string, why: string) => `${name}'s last committed sheet was saved, as ${why}.`,
    },
    badCall: "The texture didn't reach the app whole. Try again.",
    // The Surface workspace (Surface A Task 5). Drafts for the owner's text pass.
    tab: 'Surface',
    properties: 'Surface',
    /** The right column's groups. */
    groups: { palette: 'Palette', layers: 'Layers', finish: 'Finish', costs: 'Slots and memory', item: 'Item' },
    /**
     * The forms and cards on the Surface tab: trim sheets, displays, lettering and design colors. Draft for the owner's text
     * pass.
     */
    sheets: {
      apply: 'Apply',
      applyTip: 'Make this change as one undo step (Enter).',
      cancel: 'Cancel',
      cancelTip: 'Close without changing the design (Esc).',
      moved: 'The design changed while this was open. What you typed is kept, and the other fields show the design as it is now.',
      leave: {
        ask: "The open form has changes that aren't applied yet. Drop them?",
        drop: 'Discard changes',
        keep: 'Keep editing',
      },
      /** Esc in the view on another tab than Surface, with such changes in the form. */
      notApplied: "The sheet form has changes that aren't applied yet. Press Apply or Cancel in it.",
      /** Another tool took the form's place, or it was closed, with such changes in it. */
      kept: 'What you changed in the sheet form is kept. The Surface tab shows it again.',
      gone: 'What you were editing is no longer in the design, so its form was closed.',
      badField: "A field holds something that can't be used. It is marked.",
      previewAlt: 'Sheet preview',
      auto: 'Automatic',
      pickTexture: 'Click a texture in the list first. Lettering is a layer on its sheet.',
      layersFirst: 'Press Start Layers under the list of textures first. Lettering is a layer on the sheet.',
      pickFaces: 'Select faces in the view first.',
      noLastStrip: 'Map faces to a strip first. This then maps the same strip again.',
      edit: 'Edit',
      editTip: (name: string) => `Edit ${name}`,
      placeTip: 'Fit this sheet on the selected faces.',
      decalTip: 'Make a decal part that shows this sheet over the selected faces.',
      followStrip: 'Follow Strip…',
      snapStrip: (strip: string) => `Snap to strip: ${strip}`,
      /** The strips as faces take them, on a drawn sheet and on a picture alike. Draft for the owner's text pass. */
      strips: {
        ways: 'Strip layout',
        lays: { proportions: 'Keep proportions', fit: 'Stretch to height', true: 'True size' },
        layTips: {
          proportions: 'The strip is made larger or smaller evenly until it fills the height, so nothing in it is stretched and round holes stay round. A run of faces gets one size.',
          fit: 'The strip is stretched to the height of the faces alone. Good for flat colors and lines.',
          true: 'The strip keeps its own size everywhere, so the detail is the same on every face. Faces taller than the strip have to be cut.',
        },
        taper: 'Tapering faces',
        taperTip: 'What the strip does on faces that are not as high all along.',
        tapers: { auto: 'Automatic', straight: 'Straight', both: 'Tapered' },
        noScale: 'True size needs the scale of the picture. Open Edit Strips and type its pixels per foot.',
        cutAsk: (faces: number, strip: string, high: string, tallest: string) => `${faces === 1 ? `1 face is taller than ${strip}` : `${faces} faces are taller than ${strip}`}, which is ${high} high (the tallest is ${tallest}). Cut ${faces === 1 ? 'it' : 'them'} into rows of that height?`,
        cut: 'Cut and Map',
        litTip: (name: string) => `${name}. Selected faces lie on it.`,
        tick: (name: string) => `Use ${name}`,
        tickTip: 'Whether Map to Best Strips may use it.',
        best: 'Map to Best Strips',
        bestTip: 'Lay each run of the selected faces along the ticked strip that fits its height best, as one undo step. Select a whole part or a room to do it all at once.',
        bestNoScale: 'Drydock needs the scale of the picture to tell which strip fits. Open Edit Strips and type its pixels per foot.',
        bestStep: 'map to best strips',
        another: 'Try Other Strips',
        anotherTip: 'Make another choice where several strips fit about as well. It takes the place of the last one.',
        noOther: 'No other strip fits these faces as well.',
        noLastBest: 'Use Map to Best Strips first. Try Other Strips works until the next change to the design.',
        noneTicked: 'Tick at least one strip in the list.',
        noStrips: 'Open a texture with strips first.',
        laid: (faces: string, n: number, strips: number, none: string, noneCount: number) => `Laid ${faces} ${n === 1 ? 'face' : 'faces'} on ${strips === 1 ? '1 strip' : `${strips} strips`}.${noneCount ? ` ${none} fit none.` : ''}`,
        nothingLaid: (none: string, n: number) => (n ? `Nothing was laid: ${n === 1 ? '1 face fits' : `${none} faces fit`} none of the ticked strips.` : 'Nothing was laid.'),
        textured: (faces: string, n: number) => `${n === 1 ? '1 face keeps its' : `${faces} faces keep their`} own texture.`,
        pinned: (faces: string, n: number) => `${n === 1 ? '1 face stays: it has' : `${faces} faces stay: they have`} pinned corners.`,
        fitNone: (faces: string, n: number) => (n === 1 ? '1 face fits no strip' : `${faces} faces fit no strip`),
        pickThem: 'Select Faces',
        pickThemTip: 'Select the faces that fit no strip.',
        leaveTip: 'Map to Best Strips leaves faces that show another texture, such as windows and signs. Faces on this sheet, on a default texture or on Plain are free.',
        run: 'Select Face Run',
        runTip: 'Select the rest of the run each selected face is in, across parts and round corners, as far as the faces stay as high.',
        runNeedsFaces: 'Select at least one face first (Faces in the row over the view).',
        laidOn: (faces: number, strip: string) => `Laid ${faces === 1 ? '1 face' : `${faces} faces`} on ${strip}.`,
        wereCut: (faces: number, into: number) => `Cut ${faces === 1 ? '1 face' : `${faces} faces`} into ${into}.`,
        moreStrips: (n: number) => (n === 1 ? 'and 1 more strip' : `and ${n} more strips`),
        laidLike: (strip: string) => `Laid on ${strip}, like the face you read.`,
        /** How the eyedropper's face lies: "Wall panel, fit height, flipped". */
        placed: (strip: string, lay: 'fit' | 'proportions' | 'true' | null, flip: boolean, turn: boolean) => [strip, lay === null ? 'at its own scale' : { proportions: 'not stretched', fit: 'stretched to the height', true: 'true size' }[lay], ...(flip ? ['flipped'] : []), ...(turn ? ['turned'] : [])].join(', '),
      },
      /** A finished picture as a trim sheet: its strips marked on it. Draft for the owner's text pass. */
      picture: {
        menu: 'Use as Trim Sheet…',
        menuTip: 'Mark strips on this picture, so that faces can be mapped to them. The picture is not changed.',
        edit: 'Edit Strips',
        editTip: 'Show the picture large and change its strips. Faces stay where they are.',
        title: (name: string) => `Strips on ${name}`,
        canvas: 'Texture and strips',
        pickTexture: 'Select a texture under Textures first.',
        drawnSheet: 'Drydock draws this sheet from its strips. Change them with Edit Strips.',
        noPicture: 'The hull material has no picture to mark strips on.',
        shared: 'This picture shares a sheet with others, and strips need a picture of their own. Add the picture again as a repeating texture, and use that one.',
        tools: { strip: 'Strip', piece: 'Piece' },
        toolTips: { strip: 'Drag up or down to make a strip. It runs over the whole width and repeats along the faces.', piece: 'Drag a box around something that is laid once, such as a vent or a hatch.' },
        scale: 'Scale',
        scaleTip: 'How many pixels of the picture make one foot on the ship. True size needs it.',
        unknownScale: 'Not known',
        badScale: 'The scale is a number of pixels per foot, up to 4096.',
        fit: 'Fit',
        fitTip: 'Put the whole picture back at its place (Home).',
        done: 'Done',
        doneTip: 'Stop editing the strips (Esc). They are kept.',
        remove: 'Remove (Delete)',
        next: 'The strips are kept. Select faces, then press Map beside a strip.',
        stripName: (n: number) => `Strip ${n}`,
        pieceName: (n: number) => `Piece ${n}`,
        looking: 'Looking for strips.',
        stripHint: 'Drag up or down on a free place to make a strip. Drag an edge to move it.',
        pieceHint: 'Drag a box around something that is laid once. Drag an edge or a corner to change it.',
        fromFaces: (strips: number, pieces: number, faces: string, n: number) => `${stripsAnd(strips, pieces)}, read from ${n === 1 ? 'the 1 face that uses' : `the ${faces} faces that use`} this picture.`,
        fromPicture: (strips: number, pieces: number) => `${stripsAnd(strips, pieces)}, guessed from the colors of the picture. If that is too many, press Clear and draw your own.`,
        leftOut: (faces: string, n: number) => (n === 1 ? '1 face lies across several and was left out.' : `${faces} faces lie across several and were left out.`),
        use: 'Use Strips',
        useTip: 'Keep these strips as one undo step. You can change them after.',
        clear: 'Clear',
        clearTip: 'Start with no strips.',
        loose: (faces: string, n: number, names: readonly string[]) => `${n === 1 ? '1 face lies' : `${faces} faces lie`} on ${layerList(names)}, whose edges you moved.`,
        fitAgain: 'Refit Faces',
        fitAgainTip: 'Lay these faces on the strips as they are now, as one undo step.',
        steps: {
          use: 'use as trim sheet',
          addStrip: 'add strip',
          addPiece: 'add piece',
          move: (name: string) => `move edges of ${name}`,
          rename: (name: string) => `rename strip to ${name}`,
          remove: (name: string) => `remove ${name}`,
          scale: 'set scale of the picture',
          fit: 'refit faces',
        },
      },
      steps: {
        map: (strip: string) => `map faces to ${strip}`,
        place: (sheet: string) => `put ${sheet} on faces`,
        decal: (sheet: string) => `place ${sheet} as a decal`,
        snap: (strip: string) => `snap to ${strip}`,
      },
      cost: {
        newSheet: (w: number, h: number, kb: number) => `A new sheet, ${w} × ${h} px (about ${kb} KB in the game).`,
        resized: (w: number, h: number, toW: number, toH: number, kb: number) => `The sheet goes from ${w} × ${h} to ${toW} × ${toH} px (about ${kb} KB in the game).`,
        sameSize: (w: number, h: number) => `The sheet stays ${w} × ${h} px.`,
        newSlot: (slot: string) => `Takes palette slot ${slot}.`,
        fewerSlots: 'Frees a palette slot.',
        noNewSlot: 'Takes no new palette slot.',
        slotLater: 'Takes a palette slot when faces are first put on it.',
      },
      colors: {
        heading: 'Design colors',
        name: (n: number) => `Color ${n}`,
        follow: (name: string, layers: number, faces: number) => `${name} is used by ${layers === 1 ? '1 sheet layer' : `${layers} sheet layers`} and ${faces === 1 ? '1 face' : `${faces} faces`}. Change them too?`,
        update: 'Change All',
        colorOnly: 'Change Color Only',
        setStep: (name: string) => `set color ${name}`,
        removeStep: (name: string) => `remove color ${name}`,
        change: (name: string) => `Change ${name}`,
        remove: 'Remove',
        removeTip: 'Take this color off the list. What uses it keeps the color it shows.',
        add: 'Add color',
        addTip: 'A new color that sheets and faces can share.',
        addRead: 'Add to Design Colors',
        addReadTip: 'Add this paint color to the design colors.',
      },
      trim: {
        newName: 'Trim sheet',
        /** Map's line for faces of another height than the strip. */
        stretched: (strip: string, height: string, face: string, faces: number) =>
          `${strip} is ${height} high and ${faces === 1 ? `this face is ${face}, so it is` : `${faces} of the faces aren't (up to ${face}), so it is`} stretched. Use Keep proportions, or cut the face to the strip's height.`,
        /** The same with the strip kept in its proportions. */
        madeLarger: (strip: string, height: string, face: string, faces: number, times: string) =>
          `${strip} is ${height} high and ${faces === 1 ? `this face is ${face}` : `${faces} of the faces aren't (up to ${face})`}, so it is drawn at ${times} times its size. To show it at its own size, cut the face to the strip's height.`,
        newTitle: 'New trim sheet',
        title: (name: string) => `Strips of ${name}`,
        create: 'Make sheet',
        newStep: 'new trim sheet',
        step: 'change trim sheet',
        noStrips: 'A trim sheet needs at least one strip.',
        noName: 'Every strip needs a name.',
        gamePicture: "No picture or size here: a strip uses one of the game's textures, which Drydock only reads when you apply. One undo takes it back.",
        name: 'Sheet name',
        nameTip: 'The name of the texture in the list.',
        add: 'Add strip',
        addTip: 'A new strip under the last one.',
        stripName: (n: number) => `Strip ${n}`,
        stripNameLabel: 'Strip name',
        openStrip: (name: string) => `Settings of ${name}`,
        openTip: 'Show the color, lines and pattern of this strip.',
        closeTip: 'Close this strip.',
        up: 'Move up',
        down: 'Move down',
        remove: 'Remove strip',
        into: (name: string) => `Replacement for ${name}`,
        intoTip: 'Where faces go that show the strip you removed.',
        height: 'Height',
        heightTip: 'How tall the strip is on the ship.',
        color: 'Color',
        kind: 'Kind',
        kindTip: 'A band repeats along its length. A row of pictures is laid once.',
        kinds: { band: 'Repeating band', pictures: 'Row of pictures' },
        line: 'Line',
        highlight: 'Highlight line',
        removeItem: 'Remove',
        at: 'Position',
        atTip: '0% is the bottom of the strip and 100% is the top.',
        lineWidth: 'Width',
        lineWidthTip: 'How wide the line is on the ship.',
        tone: 'Tone',
        toneTip: 'Below 0 is darker than the strip, above 0 is lighter.',
        addLine: 'Add line',
        addLineTip: 'A dark line along the strip.',
        addHighlight: 'Add highlight',
        addHighlightTip: 'A light line along the strip.',
        pattern: 'Pattern',
        patternTip: 'A shape that repeats along the strip.',
        patterns: { none: 'None', holes: 'Holes', ribs: 'Ribs', rivets: 'Rivets' },
        spacing: 'Spacing',
        spacingTip: 'From one to the next, on the ship.',
        size: 'Size',
        sizeTip: 'How big each one is, on the ship.',
        picture: 'Picture',
        pictureTip: 'A grain or weave from the list of textures, repeated along the strip. It makes the sheet wider.',
        noPicture: 'None',
        pictureFrom: { library: 'From library…', file: 'From file…' },
        pictureFromTip: 'Add a picture to the design and use it in this strip. Adding it is an undo step of its own.',
        keepPicture: 'Current picture',
        pictureWidth: 'Picture width',
        pictureWidthTip: 'How much of the ship one copy of the picture covers.',
        density: 'Density',
        densityTip: 'Pixels for each foot of strip. Leave empty to let Drydock choose.',
        pxFt: 'px/ft',
        width: 'Sheet width',
        widthTip: 'How much strip the sheet holds before it repeats. Leave empty for the narrowest that will do.',
        map: 'Map',
        mapTip: (name: string) => `Lay the selected faces along ${name}.`,
        flip: 'Flip',
        flipTip: 'Lay the strip upside down.',
        turn: 'Rotate',
        turnTip: 'Lay the strip a quarter turn round.',
      },
      fonts: {
        lcars: 'LCARS',
        sans: 'Sans',
        file: 'Font file…',
        fileTip: 'Use a font of your own. A copy goes with the design, so anyone you share the design with gets the font too.',
      },
      text: {
        newText: 'TEXT',
        newTitle: 'New text',
        title: 'Text',
        create: 'Add text',
        newStep: 'add text',
        step: 'change text',
        noText: 'Type the text first.',
        text: 'Text',
        textTip: 'One line. The capitals are as large as fits the box.',
        font: 'Font',
        fontTip: 'The letters to draw with.',
        color: 'Color',
        align: 'Align',
        alignTip: 'Where the line sits in its box.',
        aligns: { left: 'Left', center: 'Center', right: 'Right' },
        hard: 'Hard edges',
        hardTip: 'No soft edges, for a sheet of two colors.',
        box: 'Text box',
        boxTip: 'In pixels from the top left of the sheet.',
        left: 'Left',
        top: 'Top',
        boxWidth: 'Width',
        boxHeight: 'Height',
        onStrip: 'Strip',
        onStripTip: 'Fills the box in with a strip of this trim sheet. The text sits in the middle of its height.',
        noStrip: 'None',
        widens: (every: string, from: number, to: number) =>
          `On this sheet a text would come again every ${every}, so Apply widens it from ${from.toLocaleString('en-US')} to ${to.toLocaleString('en-US')} px. For a smaller sheet, first type a Sheet width under Edit Strips.`,
      },
      screen: {
        newTitle: 'New display',
        title: 'Display',
        create: 'Make display',
        newStep: 'add a display',
        step: 'change a display',
        bothSizes: 'Give both a width and a height, or neither.',
        layout: 'Layout',
        layouts: { frame: 'Frame', header: 'Header', sidebarMenu: 'Side menu', split: 'Split', schematic: 'Schematic', readoutGrid: 'Readouts', keypad: 'Keypad', alert: 'Alert', doorPanel: 'Door panel', consoleStrip: 'Console strip', wallDisplay: 'Wall display' },
        style: 'Style',
        styleTip: 'How the parts of the layout are drawn.',
        lcars: 'LCARS',
        plain: 'Plain',
        palette: 'Colors',
        paletteTip: 'The color set of the style.',
        defaultPalette: 'Default',
        palettes: { classic: 'Classic', blue: 'Blue', red: 'Red', cyan: 'Cyan', amber: 'Amber', mono: 'Gray' },
        heading: 'Title',
        headingTip: "Leave empty for the layout's own title.",
        labels: 'Labels',
        labelsTip: 'One on each line. Leave empty for filler.',
        values: 'Values',
        valuesTip: 'One on each line. Leave empty for filler.',
        shuffle: 'Shuffle filler',
        shuffleTip: 'Other filler numbers and words.',
        panel: 'Panel size',
        panelTip: 'The shorter side of the panel on the ship.',
        distance: 'Reading distance',
        distanceTip: 'How far away the crew read it from. It sets the smallest letters.',
        wide: 'Width',
        high: 'Height',
        sizeTip: 'In pixels. Leave both empty to let Drydock choose.',
        place: (n: number) => (n ? 'Apply to selected faces' : 'Apply to selected faces'),
        placeTip: 'The selected faces show the display, lit by itself. Needs selected faces.',
        view: 'Ship view',
        viewTip: 'Which side of the ship the outline shows.',
        views: { top: 'Top', side: 'Side', front: 'Front' },
        useOutline: 'Add Outline',
        updateOutline: 'Update outline',
        outlineTip: 'Take the outline from the ship as it is now. It does not change by itself later.',
        dropOutline: 'Remove outline',
        dropOutlineTip: 'Draw a plain stand-in instead.',
      },
      style: {
        heading: 'Display styles',
        add: 'New style',
        addTip: 'Your own colors, corners, font and bars for displays.',
        name: (n: number) => `Style ${n}`,
        newTitle: 'New display style',
        title: (name: string) => `Style ${name}`,
        noName: 'Give the style a name.',
        taken: (name: string) => `There is already a style named ${name}.`,
        step: (name: string) => `set display style ${name}`,
        removeStep: (name: string) => `remove display style ${name}`,
        nameLabel: 'Name',
        nameTip: 'The name you choose the style by.',
        background: 'Background',
        textColor: 'Text',
        ink: 'Bar text',
        dim: 'Dim',
        accent: (n: number) => `Accent ${n}`,
        corners: 'Corners',
        cornersTip: 'The shape of bars and boxes.',
        cornerKinds: { square: 'Square', round: 'Round', cut: 'Cut' },
        font: 'Font',
        fontTip: 'The letters of this style.',
        bar: 'Bar thickness',
        barTip: 'From half to twice the usual bars.',
        remove: 'Remove style',
        removeTip: 'Take this style off the design.',
      },
    },
    texturesHead: 'Textures',
    slotsHead: 'Slots',
    /** Where a texture sits on the palette: a slot of its own, a piece of a shared sheet, or nowhere yet. */
    place: {
      own: (slot: number) => `slot ${slot}`,
      sheet: (slot: number) => `shared slot ${slot}`,
      none: 'no slot',
    },
    faces: (n: number) => `${n} ${n === 1 ? 'face' : 'faces'}`,
    cost: (bytes: string) => `${bytes} bytes`,
    /** A library texture costs the design nothing: the game ships it. */
    noCost: 'free',
    noCostTip: 'The game ships this texture, so it costs the design no memory.',
    noSource: 'Its source file is gone, so the stored image stands in.',
    /** A Picture in the list whose faces run past its edge: the game tiles it, and the list keeps the kind it was given. */
    kindDiffers: 'Listed as a Picture, but its faces run past its edge, so the game repeats it. Set it to Surface if it should repeat.',
    // Draft for the owner's text pass: the double click on the picture and View image are new.
    rowTip: 'Click to choose it for Apply. With nothing selected, this also selects its faces. Drag it onto the view to put it on the face under the pointer, or on the selection when you drop it there. Double-click the name to rename it, or the picture to see it at full size. Right-click for View image and more.',
    renameTitle: 'Rename texture',
    renameLabel: (name: string) => `Rename ${name}`,
    empty: 'No textures yet. Add one from the library, a file or the clipboard.',
    /** What a slot holds, as the slots list says it. */
    holds: { texture: 'texture', sheet: 'sheet', library: 'library texture', material: 'hull material', free: 'free' },
    /** A slot that only untouched floors and ceilings of rooms show: Draft for the owner's text pass. */
    lent: (what: string) => `${what} (default floors and ceilings)`,
    depthWords: { one: '1-bit', indexed: 'indexed', full: 'full color' },
    slotSize: (w: number, h: number, depth: string) => `${w} x ${h}, ${depth}`,
    slotLabel: (slot: number) => `Slot ${slot}`,
    pinned: 'pinned',
    // Draft for the owner's text pass: View image is new.
    slotTip: 'Right-click for View image, Pin, Move, Merge, Free and Replace.',
    slotMenu: {
      // Draft for the owner's text pass.
      view: 'View image',
      pin: 'Pin',
      unpin: 'Unpin',
      move: 'Swap with Slot',
      merge: 'Merge into',
      free: 'Free',
      replace: 'Replace image…',
      gameTerms: 'Show Game Palette Entry',
    },
    /** One confirm before a slot change runs; each runs as one undo step. */
    confirm: {
      move: (from: number, to: number) => `Swap slot ${from} with slot ${to}? Every face on either slot follows, in every state.`,
      merge: (from: number, into: number) => `Move the faces of slot ${from} onto slot ${into}, and free slot ${from}?`,
      free: (slot: number) => `Free slot ${slot}? It goes back to the game's default texture for that number.`,
      /** Draft for the owner's text pass. */
      freeLent: (slot: number) => `Free slot ${slot}? The default floors and ceilings on it will show the same picture as the walls.`,
      freeInto: (slot: number, into: number, faces: number) => `Move the ${faces} ${faces === 1 ? 'face' : 'faces'} on slot ${slot} onto slot ${into}, then free slot ${slot}?`,
      yes: { move: 'Swap', merge: 'Merge', free: 'Free' },
      no: 'Cancel',
    },
    steps: {
      apply: (name: string) => `Apply ${name}`,
      add: (name: string) => `Add texture ${name}`,
      pin: (slot: number) => `Pin slot ${slot}`,
      unpin: (slot: number) => `Unpin slot ${slot}`,
      move: (from: number, to: number) => `Swap slots ${from} and ${to}`,
      merge: (from: number, into: number) => `Merge slot ${from} into ${into}`,
      free: (slot: number) => `Free slot ${slot}`,
      replace: (name: string) => `Replace image of ${name}`,
      pack: 'Pack palette',
      rename: (name: string) => `Rename texture to ${name}`,
    },
    /** Show in game terms: what the game's own Palette dialog shows for the slot. */
    gameTerms: (slot: number, what: string) => `In the game's Palette dialog, slot ${slot} shows ${what}.`,
    gameLibrary: (name: string, id: number) => `the library texture ${name}, library id ${id}`,
    gameImage: (name: string) => `the custom image named ${name}`,
    gameImageUnnamed: 'a custom image with no name',
    gameMaterial: 'the hull material',
    dropNotImage: (name: string) => `${name} has no picture of its own to replace. Drop the file on the panel to add it as a new texture.`,
    dropFirstOnly: (name: string, n: number) => `${n} files were dropped; only ${name} was taken. Drop the others one at a time.`,
    /** A texture row's right-click menu. View image: Draft for the owner's text pass. */
    rowMenu: {
      view: 'View image', replace: 'Replace image…', rename: 'Rename',
      free: 'Free Slot', freeInUse: 'Faces still use it.', freeShared: 'It shares a sheet with a texture that faces use.', freeNoSlot: "It isn't on a slot.",
      freeGame: "It's one of the game's own textures. Drydock takes its slot when it needs one.",
    },
    // Draft for the owner's text pass (UI follow-up Task 3): the full-size image view and why View image can be grayed.
    imageView: {
      title: (name: string, w: number, h: number, depth: string | null, piece: boolean) => `${name}: ${w} x ${h} pixels${depth ? `, ${depth}` : ''}${piece ? ', one piece of a shared sheet' : ''}`,
      fit: 'Fit',
      fitTip: 'Fit the whole picture in the window (Home).',
      actual: '1:1',
      actualTip: 'Show one image pixel per screen pixel (1).',
      wholeSheet: 'Whole sheet',
      thisPiece: 'This piece',
      close: 'Close',
      hint: 'The wheel zooms, a drag pans, 1 shows one image pixel per screen pixel, Home fits the picture and Esc closes.',
      zoom: (percent: number) => `${percent}%`,
      /** Why View image is grayed. */
      noImageMaterial: 'The hull material has no picture of its own.',
      noImageYet: 'This texture has no picture to show yet.',
      // Draft for the owner's text pass: the grayed View image on a slot says slot.
      noImageSlot: 'This slot holds no picture yet.',
      cantRead: (name: string) => `Couldn't read the picture of ${name}.`,
    },
    /** What a texture dropped on a door, gear, lift or turret did. */
    drop: {
      everyState: 'Put on that face in every state of the part.',
      /** `name` is the state as the door and gear rows name it; null on a part whose states have no names (a turret). */
      oneState: (name: string | null) => `Put on that face in ${name === null ? 'the state shown' : `the ${name} state`} only; the part's other states are unchanged.`,
      noFace: "Couldn't tell which face of that part is under the pointer. Select the part and use Apply.",
    },
    /** The meters at the panel's foot: a share of each of the game's limits. */
    meters: {
      memory: (pct: string) => `Memory ${pct}%`,
      compressed: (pct: string) => `Compressed ${pct}%`,
      memoryTip: (bytes: string, limit: string) => `${bytes} of the game's ${limit} byte memory limit.`,
      compressedTip: (shown: string, limit: string) => `${shown} of ${limit} bytes, as the game measures the compressed design.`,
      /** After compressedTip when the figure is the quick estimate (the edit path's), not the game's own (Surface A minor, Surface B Task 4). */
      compressedQuick: 'This is an estimate. Drydock works out the exact figure when it could matter, and at Finalize.',
      noCompressed: "The compressed size can't be worked out for this design.",
      slots: (used: number) => `${used} of 15 slots used`,
    },
    add: {
      button: 'Add',
      tip: 'Add a texture. With faces selected it goes on them.',
      library: 'From library…',
      file: 'From file…',
      clipboard: 'From clipboard',
      noClipboard: 'The clipboard holds no picture.',
      clipboardName: 'Clipboard picture',
    },
    apply: 'Apply',
    applyTip: 'Put the selected texture on the selected faces. With parts selected, every face of every state, except sign overlays, effect faces and flat paint unless the switch below says otherwise.',
    includeAll: 'Include overlays, effects and paint',
    includeAllTip: 'A whole part skips sign overlays, effect faces and faces with flat paint, so they keep their look. Tick this to texture them too.',
    size: 'Repeat size',
    // Draft for the owner's text pass (Surface C Task 13): the size is a width.
    sizeTip: 'How wide one repeat of a Surface texture is on the faces. Its height follows the shape of the image.',
    pack: 'Pack Palette',
    packTip: "Pack the palette again: each repeating texture in a slot of its own, pictures shared on sheets, colors shared only where the change can't be seen.",
    pickFirst: 'Select parts, or faces in edit mode, first.',
    /** Apply on what the click on the texture's own row picked. `parts`: how many whole parts that is, 0 for faces of one part. Draft for the owner's text pass. */
    layAgain: {
      ask: (name: string, faces: string, parts: number) => `The click on its row selected everything that shows ${name}: ${faces} faces${parts ? ` on ${parts === 1 ? '1 part' : `${parts} parts`}` : ''}. Apply would lay all of them anew${parts ? `, and put ${name} on the other faces of ${parts === 1 ? 'that part' : 'those parts'}` : ''}. To lay only some faces, cancel and select those first.`,
      yes: 'Redo Layout',
      no: 'Cancel',
    },
    /** Draft for the owner's text pass (Surface C Task 13): said when a repeating texture of another shape is put on faces. */
    proportionsKept: (n: number) => `Kept the texture's proportions on ${n} ${n === 1 ? 'face' : 'faces'}, because the new image has a different shape.`,
    pickTexture: 'Select a texture in the list first.',
    working: 'Working…',
    library: {
      title: 'Library textures',
      filter: 'Filter',
      none: 'No library texture matches.',
      // Draft for the owner's text pass (Surface C Task 13): a texture's game name and size, and that a long one is cut into columns to fit.
      tip: (name: string, w: number, h: number, columns: number) => `${name}, ${w} x ${h} pixels${columns > 1 ? `. It is cut into ${columns} columns here, from the top down.` : ''}`,
      cancel: 'Cancel',
    },
    /** Asked when an edit needs more palette slots than there are, once Drydock has done all that changes nothing on the ship. */
    room: {
      title: 'Make Room for Textures',
      working: 'Looking for what can make room…',
      /** The game gives a design 15 slots. */
      needs: (slots: number) => `This needs ${plural(slots, 'more texture slot')} than the 15 a ship has, even with everything packed. Choose what may change to make room.`,
      heads: { unpin: 'Unpin slots', repeat: 'Stop repeating images', library: 'Copy game textures', smaller: 'Shrink pictures' },
      about: {
        unpin: 'An unpinned slot can be used again, and its pictures can move to a shared sheet.',
        repeat: 'The part the faces show is drawn out once, as a picture on a shared sheet. The ship looks the same, but the picture takes more memory.',
        library: "The part the faces show is copied onto a shared sheet. The ship looks the same, but its file holds the copy, with the notice that the game's license asks for.",
        smaller: 'Smaller pictures fit on fewer sheets. They lose detail, and undo is the only way back to the pixels they had on the ship.',
      },
      slot: (slot: number, names: string) => (names ? `Slot ${slot}: ${names}` : `Slot ${slot}`),
      unused: 'No face uses it.',
      faces: (n: number) => plural(n, 'face'),
      size: (w: number, h: number) => `${w} x ${h} px`,
      shrinks: (from: string, to: string) => `${from} to ${to}`,
      perFoot: (from: string, to: string) => `${from} to ${to} pixels a foot`,
      alsoUnpins: (slot: number) => `Unpins slot ${slot} too.`,
      props: 'Placed props show it. Their faces will count as painted here, so updating a prop leaves them as they are.',
      /** What a row, or all that is ticked, adds or saves; the sizes come as text, like "120 KB". */
      adds: (memory: string, file: string) => `adds about ${memory} of memory, ${file} in the file`,
      saves: (memory: string, file: string) => `saves about ${memory} of memory, ${file} in the file`,
      free: 'costs nothing',
      nothing: 'Nothing is ticked.',
      total: (what: string) => `Together this ${what}.`,
      never: 'Even all of this together would not make enough room. Use fewer textures that repeat, or fewer large pictures.',
      gives: (what: string, slots: number) => `${what}: ${slots ? `frees ${plural(slots, 'slot')}` : 'frees no slot'}`,
      notEnough: 'That does not make enough room yet. Tick more.',
      ok: 'Make Room',
      cancel: 'Cancel',
      close: 'Close',
    },
    packPlan: {
      title: 'Pack Palette',
      sheet: (slot: number, n: number) => `Sheet in slot ${slot}: ${n} ${n === 1 ? 'picture' : 'pictures'}`,
      reduction: (names: string, worst: number) => `${names} share colors (largest change ${worst} of 255).`,
      apart: (names: string, why: string) => `${names} kept apart: ${why}`,
      freed: (slots: string) => `Slots freed: ${slots}.`,
      nothingFreed: 'No slot is freed.',
      before: 'Before',
      after: 'After',
      apply: 'Pack',
      cancel: 'Cancel',
    },
    import: {
      title: 'Import texture',
      /** The depth choices: 1-bit, indexed (8-bit) and full color (32-bit). */
      depthNames: { one: 'Two colors (1-bit)', indexed: 'Indexed (256 colors)', full: 'Full color' },
      dither: 'Dither',
      ditherTip: 'Spreads the color change over smooth gradients so they band less.',
      /** The kind choices: a Surface repeats across faces, a Picture is laid once. */
      kindNames: { surface: 'Surface', picture: 'Picture' },
      kindTip: 'A Surface repeats across the faces. A Picture is laid once, its shape kept.',
      colorError: (worst: string) => `Largest color change: ${worst} of 255`,
      memory: (bytes: string, share: string) => `Memory: ${bytes} bytes (${share} of the limit)`,
      compressed: (bytes: string) => `Compressed: about ${bytes} bytes`,
      sizeOk: 'No change you can see.',
      downscaled: (from: string, to: string) => `Over the game's 2048 pixel limit: ${from} comes in at ${to}.`,
      suggestFull: (colors: string, worst: string) =>
        `Indexed color changes this picture where it shows (largest change ${worst} of 255). Full color keeps all ${colors} colors and takes four times the memory.`,
      useFull: 'Use full color',
      before: 'Before',
      after: 'After',
      depth: 'Depth',
      kind: 'Kind',
      colors: (before: string, after: string) => `Colors: ${before} before, ${after} after`,
      size: (w: number, h: number) => `Size: ${w} x ${h} pixels`,
      changeShows: 'The change shows. Choose another depth, or turn on Dither.',
      add: 'Add',
      apply: 'Apply',
      cancel: 'Cancel',
      cantRead: (name: string) => `${name} couldn't be read as a picture.`,
    },
    /** What Replace image adds to the import preview (wave 5, P6). */
    replacing: {
      now: 'Current',
      faces: (n: number) => (n === 0 ? 'No face shows this texture yet.' : n === 1 ? 'Apply changes the 1 face that shows this texture.' : `Apply changes all ${n.toLocaleString('en-US')} faces that show this texture.`),
    },
    // The finish panel, the header strip and the eyedropper (Surface A Task 6). Drafts for the owner's text pass.
    /** A field whose value differs across the picked faces. */
    mixed: 'mixed',
    finish: {
      picked: (n: number) => `${n} ${n === 1 ? 'face' : 'faces'} selected`,
      none: 'Select parts, or faces in edit mode, to set their finish.',
      // Draft for the owner's text pass: the Finish panel's headings, row labels and look prompt (UI follow-up Task 3).
      headings: { texture: 'Texture', paint: 'Paint', surface: 'Surface', glow: 'Glow', system: 'System', look: 'Look' },
      color: 'Color',
      noColor: 'None',
      stationLabel: 'Station',
      chooseLook: 'Look…',
      texture: 'Texture',
      textureTip: 'The texture on the selected faces. Choose another to put it on them.',
      noTexture: 'None',
      mapping: 'Mapping',
      // Draft for the owner's text pass (Surface C Task 13): By facing is the game's own, which doesn't follow the image's shape.
      mappingTip: 'How the texture is laid on the faces. Automatic keeps the UVs. When a repeating image has a different shape from the one on the faces, Automatic changes the height of a repeat to match, so the texture keeps its proportions. When some UVs can\'t be used, it lays all the selected faces again. Typing a size lays the faces again at that size. Keep leaves the UVs exactly as they are. Choose it when you laid them for this image. By facing works as it does in the game, where one repeat is always as high as it is wide. Box, Cylinder, Plane and Fit follow the shape of the image.',
      mappings: { auto: 'Automatic', keep: 'Keep', facing: 'By facing', box: 'Box', cylinder: 'Cylinder', plane: 'Plane', fit: 'Fit' },
      size: 'Repeat size',
      // Draft for the owner's text pass (Surface C Task 13): the size is a width, and a height too under By facing.
      sizeTip: 'How wide one repeat of the texture is on the faces. Its height follows the shape of the image, except with By facing, where it is the same as the width.',
      paint: 'Paint',
      paintTip: 'The color mixed over the texture.',
      blend: 'Blend',
      blendTip: 'How much of the paint covers the texture.',
      bare: 'No paint',
      bareTip: 'No paint: the texture shows as it is. On a plain shape or room, tick it to show the default texture.',
      ownColor: 'Custom color',
      // Draft for the owner's text pass: was Theme.
      theme: 'Theme color',
      themeTip: "A theme color shows your empire's colors in game.",
      themes: ['Exterior primary', 'Exterior secondary', 'Exterior tertiary', 'Interior primary', 'Interior secondary', 'Interior tertiary'] as readonly string[],
      opacity: 'Opacity',
      shine: 'Shine',
      reflectivity: 'Reflectivity',
      selfLit: 'Self-lit',
      selfLitTip: 'Lifts the face toward white, so it shows lit whatever the light.',
      glow: 'Glow',
      glowTip: "Light added to the faces' corners. Black is none.",
      at: 'Target',
      atFaces: 'Selected faces',
      atCorners: 'Selected corners',
      atCornersTip: 'Only the corners selected in points mode.',
      fade: 'Fade',
      fades: { none: 'None', linear: 'Linear', radial: 'Radial' },
      fadeTip: "Linear runs from the row's value to the Fade to value along the selected faces' longest side. Radial spreads out from their middle.",
      fadeEnd: 'Fade to',
      // Drafts for the owner's text pass (review of Tasks 3 and 4): why Fade and Fade to send nothing over mixed values, and why Apply to picked is grayed.
      fadeMixedGlow: 'The selected faces glow in different colors, so the fade has no start. Set the Glow color first, then the fade.',
      fadeMixedIntensity: 'The selected faces have different intensities, so the fade has no start. Set Intensity first, then the fade.',
      // Drafts for the owner's text pass: None chosen over mixed values, with no fade from here to take off.
      noneMixedGlow: 'The selected faces glow in different colors. To give them all the same glow, set the Glow color.',
      noneMixedIntensity: 'The selected faces have different intensities. To give them all the same one, set Intensity.',
      applyNeedsFaces: 'Select faces first. Apply to Selected then gives them what the eyedropper read.',
      system: 'System',
      systemTip: 'Ties the faces to a ship system, so they show its surface effect in game.',
      // Draft for the owner's text pass: was Effect layout.
      layout: 'Layout',
      layouts: { frame: 'Frame', flat: 'Flat' },
      layoutTip: 'Frame lays the whole effect frame over each face. Flat gives an even tint.',
      intensity: 'Intensity',
      intensityTip: 'How strongly the effect shows at the corners. 1 is the game\'s default.',
      // Drafts for the owner's text pass: the label lost its "while tied", so the tip says when it applies.
      dimOwnGlow: 'Dim own glow',
      dimOwnGlowTip: "Lowers the faces' own glow when you tie them to a system, so it doesn't hide the effect.",
      preview: 'Preview',
      // Draft for the owner's text pass: was Look, now the heading over it.
      look: 'Apply Look',
      lookTip: 'Gives the selected faces a named look in one step.',
      // Draft for the owner's text pass: was "name, part 3".
      station: (name: string, id: number) => `${name} #${id}`,
      index: (n: number) => `Number ${n}`,
      noStations: (station: string) => `This ship has no ${station} station yet, so choose a number.`,
      stationNames: { ftl: 'engineer', transporter: 'transporter', weapon: 'fire control' },
      fromFace: 'Eyedropper',
      pickTexture: 'Select a texture in the Texture row first.',
      /** A texture or a size chosen while the Texture row holds the hull material. */
      fromFaceTip: 'What the eyedropper read. Apply to Selected puts it on the selected faces.',
      applyPicked: 'Apply to Selected',
      steps: {
        finish: 'Set finish',
        texture: (name: string) => `Apply ${name}`,
        glow: 'Set corner glow',
        intensity: 'Set effect intensity',
        tie: (name: string) => `Tie to ${name}`,
        untie: 'Untie from systems',
        look: (name: string) => `Apply look ${name}`,
        fromFace: 'Apply eyedropper finish',
      },
    },
    /** The ship systems a face can be tied to, as the System row lists them. */
    systems: {
      none: 'None',
      ftl: 'FTL drives',
      lifeSupport: 'Life support',
      maneuver: 'Maneuver drive',
      powerPlant: 'Power plant',
      sensor: 'Sensors',
      shield: 'Shields',
      transporter: 'Transporter pads',
      weapon: 'Weapons',
      capacitor: 'Capacitor',
    },
    /** The named looks (core's LOOKS), as the Look menu lists them. */
    looks: { lamp: 'Lamp', 'light strip': 'Light strip', 'flat colour': 'Flat color', glass: 'Glass', 'animated sign': 'Animated sign' } as Readonly<Record<string, string>>,
    /** The header strip over the view. */
    header: {
      parts: 'Parts',
      faces: 'Faces',
      levelTip: 'Select whole parts, or single faces in edit mode. {key:mode.toggle} switches.',
      select: 'Select',
      selectTip: 'Select faces by their texture, slot, paint, effect or look.',
      play: 'Play',
      pause: 'Pause',
      playTip: 'Plays the surface effects as the game does, six frames a second, or pauses them on their first frame.',
      effects: 'Effects',
      // Draft for the owner's text pass: the label of the UV display group.
      show: 'UV view',
      states: { live: 'Live', off: 'Off', low: 'Low', high: 'High' },
      stateTip:
        "How surface effects show in the view. Live is how the game's designer shows them, with Low and High taking turns each second. Drydock starts the turn at the top of each second; in game it falls wherever the computer's own timer puts it. Only the view changes: nothing is saved.",
    },
    /** The Select menu's entries: each selects the faces of every part and state that match. */
    selectBy: {
      texture: (name: string) => `Texture: ${name}`,
      slot: (n: number) => `Slot ${n}`,
      paint: (hex: string) => `Paint ${hex}`,
      effect: (name: string) => `Effect: ${name}`,
      look: (name: string) => `Look: ${name}`,
      noPaint: 'Select a painted face to select by its paint.',
      none: 'Nothing matches.',
      picked: (n: number) => `${n} ${n === 1 ? 'face' : 'faces'} selected`,
    },
    eyedropper: {
      name: 'Eyedropper',
      // Draft for the owner's text pass: the row holds words (the texture and its color), not a swatch.
      tip: "Click a face to read its texture and finish. The Finish panel's Eyedropper row shows what it read.",
      missed: 'No face under the pointer.',
      read: (what: string) => `Read ${what}.`,
    },
    /** The UV editor beside the view and the face pick across parts (Surface B Task 4). Drafts for the owner's text pass (mine). */
    uv: {
      button: 'UV Editor',
      buttonTip: 'Shows the selected faces over their texture in an editor beside the view ({key:uv.editor}).',
      title: 'UV editor',
      layers: { base: 'Base', effect: 'Effects' },
      layerTip: 'Base lays out the texture. Effects lays out the surface effect drawn over it, as the game keeps them apart.',
      modes: { corners: 'Corners', edges: 'Edges', islands: 'Islands' },
      modeTip: 'What a click selects: corners, edges or whole islands ({key:uv.modeCorners}, {key:uv.modeEdges}, {key:uv.modeIslands}).',
      syncTip: 'On, a selection here selects the same faces in the view, and a selection in the view selects them here. Off, the view decides which faces show.',
      repeat: 'Repeat',
      // Draft for the owner's text pass (UI follow-up Task 7): Repeat tiles the whole view, and starts on for a Surface.
      repeatTip: 'Draws the texture again across the whole view, as it repeats on the faces. The image itself keeps an outline and its copies are a little dimmer.',
      // Draft for the owner's text pass (UI follow-up Task 5): the switch for the lines, and the figures line's count.
      linesTip: 'Draws the edges and corners of the faces over the texture. When off, only what you selected and the island under the pointer show.',
      underPointer: (n: number) => `${n} ${n === 1 ? 'face' : 'faces'} under the pointer`,
      // Draft for the owner's text pass (Surface C Task 15): where a click is among the faces stacked at one place.
      hereOf: (i: number, n: number) => `${i} of ${n} here`,
      // Draft for the owner's text pass (Surface C Task 15): the first click in Corners takes every copy's corners at the spot.
      allTogether: (n: number) => `All ${n} together`,
      clickAgain: 'Click again for the next one',
      // Draft for the owner's text pass (Surface C Task 15): the Pan button. The tip names the other ways with the keys now bound.
      pan: 'Pan',
      panTip: (ways: string) => `Slides the texture with a left drag, and a click still selects. Other ways to pan: ${ways}. Esc turns this off.`,
      panHold: (key: string) => `hold ${key} and drag`,
      panEmulate: 'Alt and a left drag',
      panJoin: '; ',
      sameInAllStatesTip: "Copies each change to the part's other states whose face matches, so a door shows it open and closed.",
      effect: 'Effect',
      effectTip: 'The surface effect the selected faces show. Choosing one sets it on them.',
      noEffect: 'None',
      /** The figures line: density, stretch, waste and the texture's memory. */
      figures: (density: string, stretch: string, waste: string, bytes: string) => `${density} · ${stretch} · ${waste} · ${bytes} bytes`,
      stretch: (pct: string, worst: string, mean: string) => `evenly stretched: ${pct}% of the area; worst island ${worst} ${mean}`,
      noStretch: 'no stretch figure',
      figuresTip: 'Density, how evenly the shown faces are stretched (the share of their area in islands the game would call even, and the worst island), the unused share of the image, and its memory. Faces mapped to one texel are left out of these.',
      oneTexel: (n: number) => `${n} ${n === 1 ? 'face shows' : 'faces show'} one texel`,
      pickTexture: 'Select a texture to see its faces here.',
      /** P: the pane before any texture was opened in this window. */
      openOne: 'Click a texture in the list on the right, or select a part on the ship.',
      density: (px: string) => `${px} px per foot`,
      noDensity: 'no density',
      waste: (pct: string) => `${pct}% unused`,
      noWaste: 'repeats',
      move: (u: string, v: string) => `Move UVs: U ${u}, V ${v}`,
      rotate: (deg: string) => `Rotate UVs: ${deg}°`,
      scale: (su: string, sv: string) => `Scale UVs: ${su} by ${sv}`,
      along: { u: 'along U', v: 'along V' },
      typed: (text: string) => `typed ${text}`,
      liveUnwrap: 'Live unwrap: the pinned corners lead and the rest follows.',
      // Task 6 fix round 1, the owner's R29 ruling: drafts for the owner's text pass (mine).
      repeatsPastEdge: 'The picture now repeats past its edge. It is alone on its slot, so the game tiles it.',
      nothingPicked: 'Select corners in the UV editor first.',
      noFaces: 'Select faces in the view first.',
      picked: (n: number) => `${n} ${n === 1 ? 'corner' : 'corners'} selected`,
      otherPartsLeft: (n: number) => `${n} ${n === 1 ? 'face' : 'faces'} of other parts left the selection: edit mode works on one part.`,
      unsavedKept: (file: string, why: string) => `The new source image ${file} couldn't be written (${why}), so it stays unsaved; save again where its textures folder can be written.`,
      /**
       * The buttons in the UV editor's second row: what each opens or does, with its key. Draft for the owner's text
       * pass.
       */
      commands: {
        label: 'UV commands',
        unwrap: 'Unwrap',
        unwrapTip: 'The ways to unwrap or project the faces shown ({key:uv.unwrapMenu}).',
        seams: 'Seams',
        seamsTip: 'Mark or clear seams on the edges selected in the view, or set them by angle or from the islands ({key:mesh.seamMenu} in edit mode).',
        pack: 'Pack Islands',
        packTip: "Packs the islands into their texture as tightly as they fit. Pinned islands stay where they are ({key:uv.pack}).",
        weld: 'Weld',
        weldTip: 'Weld or stitch the selected corners ({key:uv.weldMenu}, {key:uv.stitch}).',
        snap: 'Snap',
        snapTip: 'Snap the selected corners to texels, or their islands to a strip of a trim sheet ({key:uv.snapMenu}).',
        align: 'Align',
        alignTip: 'Align, flip or turn the selected corners. {key:uv.align} aligns them at once.',
        pin: 'Pin',
        pinTip: 'Holds the selected corners where they are in every unwrap and pack ({key:uv.pin}).',
        unpin: 'Unpin',
        unpinTip: 'Lets the selected corners move again ({key:uv.unpin}).',
      },
      /** The Unwrap menu's title (U); its entries are unwrap.items. */
      unwrapMenu: 'Unwrap',
      menus: {
        weld: 'Weld',
        stitch: 'Stitch',
        snapTexel: 'Snap to texels',
        alignAuto: 'Align',
        alignU: 'Align U',
        alignV: 'Align V',
        flipU: 'Flip U',
        flipV: 'Flip V',
        rotate90: 'Rotate 90°',
        rotateBack: 'Rotate −90°',
      },
      steps: {
        move: 'Move UVs',
        rotate: 'Rotate UVs',
        scale: 'Scale UVs',
        unwrap: 'Live unwrap',
        pin: 'Pin UVs',
        unpin: 'Unpin UVs',
        stitch: 'Stitch UVs',
        weld: 'Weld UVs',
        align: 'Align UVs',
        snap: 'Snap UVs to texels',
        flip: 'Flip UVs',
        rotate90: 'Rotate UVs 90°',
        effect: (name: string) => `Effect: ${name}`,
        unwrapBy: (method: string) => `Unwrap: ${method}`,
      },
      // Surface B Task 5: drafts for the owner's text pass (mine).
      /** U's Unwrap menu, in the view and the editor, and its options after the action (Blender's Adjust Last Operation). */
      unwrap: {
        items: {
          conformal: 'Unwrap',
          painting: 'Unwrap for Painting',
          facing: 'By Facing',
          face: 'By Face',
          edges: 'Edges',
          horizontal: 'Edges Horizontally',
          vertical: 'Edges Vertically',
          view: 'Project from View',
          plane: 'Plane',
          cylinder: 'Cylinder',
          sphere: 'Sphere',
          box: 'Box',
          neighbors: 'Continue from Neighbors',
        },
        partsTip: 'At Parts level the menu lays every face of the selected parts, in every state.',
        baseOnly: 'This lays the Base layer. Switch the UV editor to Base first.',
        noNeighbors: 'Faces without such a neighbor stayed as they are. It needs a face next to them, on the same part, with the same texture.',
        options: 'Adjust',
        optionsTip: 'Changing an option lays the faces again in the same undo step.',
        size: 'Repeat size',
        sizeTip: "The length one repeat of the texture covers. Left empty, each island keeps the size it has.",
        sizeOwn: 'current',
        angle: 'Angle tolerance',
        angleTip: 'Faces turned less than this many degrees from each other are laid as one.',
        align: 'Align to grid',
        alignTip: "Turns the texture's up toward this grid axis, as the game's Unwrap dialog does.",
        axis: 'Axis',
        relax: 'Minimize stretch',
        relaxTip: 'Relaxes the unwrap so each triangle keeps its shape as well as it can.',
        density: 'Density',
        densityTip: 'Auto aims at one texel per screen pixel from boarding distance for the hull, or standing distance for kit pieces and props, then keeps within the budget. Keep leaves the faces at the size they have.',
        densities: { keep: 'Keep', auto: 'Auto', px: 'px per foot' },
        mirror: 'Mirror',
        mirrorTip: 'Share lets mirrored faces use the same texels. Own gives each side texels of its own, so the two can be painted apart.',
        mirrors: { share: 'Share texels', own: 'Own texels' },
        layer: 'Layer',
        keepLook: 'Keep look',
        keepLookTip: 'Moves the picture with the UVs, so the faces look as they did. Off, the UVs move over the picture as it is.',
        close: 'Done',
      },
      /** Ctrl+P: Pack islands, with its figures before and after. */
      pack: {
        title: 'Pack Islands',
        density: 'Density',
        densities: { uniform: 'Uniform', keep: 'Keep' },
        densityTip: 'Uniform gives every island the same texels per foot. Keep packs them at the size they have.',
        rotate: 'Rotate islands',
        rotateTip: 'Turns islands a quarter turn where that packs them tighter.',
        // Draft for the owner's text pass (UI follow-up Task 3): the switch that sets overlapping islands apart.
        separate: 'Separate overlapping islands',
        separateTip: 'Moves overlapping islands apart. When off, islands that overlap stay together, as mirrored faces do to share one picture.',
        figure: (waste: string, density: string, sheet: string, bytes: string) => `${waste}, ${density}, ${sheet}, ${bytes} bytes`,
        before: (figure: string) => `Before: ${figure}`,
        after: (figure: string) => `After: ${figure}`,
        sheet: (w: number, h: number) => `${w} x ${h} px`,
        noSheet: 'no picture',
        effects: "Effect islands aren't packed: the effect's frame repeats. Switch the UV editor to Base.",
        step: 'Pack Islands',
      },
      /** Ctrl+E in edit mode: the seams for the next unwrap. */
      seams: {
        title: 'Seams',
        mark: 'Mark Seam',
        clear: 'Clear Seam',
        fromAngle: 'Seams from Angle',
        angleTip: 'Marks every edge between the selected faces sharper than this many degrees.',
        fromIslands: 'Seams from Islands',
        fromIslandsTip: 'Clears the seams marked or cleared by hand on the selected faces, so the islands are the UVs\' own again.',
        needEdges: 'Select edges in edit mode first: 2 selects edges.',
        needFaces: 'Select faces first.',
        badAngle: 'Type an angle between 0 and 180 degrees.',
        steps: {
          mark: 'Mark Seam',
          clear: 'Clear Seam',
          angle: (deg: string) => `Seams from Angle: ${deg}°`,
          islands: 'Seams from Islands',
        },
      },
      /** The palette's Atlas into one sheet, and its preview before anything changes. */
      atlas: {
        menu: 'Combine into One Sheet',
        menuTip: 'Puts this texture on one new sheet, with every texture on the selected parts when parts are selected.',
        title: 'Combine into One Sheet',
        textures: (n: number) => `${n} ${n === 1 ? 'texture' : 'textures'} on one new sheet`,
        density: (px: string) => `${px} px per foot`,
        waste: (pct: string) => `${pct}% of the sheet unused`,
        sheet: (w: number, h: number) => `Sheet ${w} x ${h} px`,
        cost: (bytes: string) => `${bytes} bytes of memory`,
        compressed: (bytes: string) => `about ${bytes} bytes compressed`,
        freed: (slots: string) => `Slots freed: ${slots}`,
        nothingFreed: 'No slot is freed.',
        tilingLost: (name: string, px: string) => `${name} repeats on its faces; on the sheet it is drawn out flat at ${px} px per foot.`,
        keepTiled: 'Large areas of a repeating texture are better left on a slot of their own.',
        refused: (part: string, why: string) => `Part ${part} left out: ${why}`,
        apply: 'Apply',
        cancel: 'Cancel',
        step: 'Combine into One Sheet',
      },
      /** The projection gizmo: Plane, Cylinder, Sphere and Box placed by hand in the view. */
      projection: {
        kinds: { plane: 'Plane', cylinder: 'Cylinder', sphere: 'Sphere', box: 'Box' },
        start: (kind: string) => `${kind} projection applied: drag the arrows to move it, the rings to turn it, the outer circle to size it. Enter or a click elsewhere keeps it, Esc takes it back.`,
        kept: 'Projection kept.',
        reverted: 'Projection taken back.',
        notReverted: 'Another step came after the projection, so it stays applied; undo takes it back.',
        cancelledNone: 'Projection put away; it was never applied.',
        atEdge: "The size stops here: past it the faces would leave their picture, and a picture on a shared sheet isn't tiled.",
        repeats: 'The picture now repeats past its edge. It is alone on its slot, so the game tiles it.',
        cancelled: 'Drag put back.',
        step: (kind: string) => `Project UVs: ${kind}`,
      },
      /** The Surface header's view displays: drawn in the view only, never saved. */
      displays: {
        checker: 'Checker',
        checkerTip: 'Draws a numbered grid on the selected faces in place of their texture, to show stretch and turns. Only the view changes.',
        density: 'Density',
        densityTip: "Colors the selected faces by texels per foot: blue under, green near, red over. A picture is measured against one texel a screen pixel from boarding distance for the hull, or standing distance for kit pieces and props, before Auto's budget. A repeating texture is measured against its own repeat size.",
        stretch: 'Stretch',
        stretchTip: 'Colors the selected faces white where the texture keeps its shape and red where it is drawn out.',
        seams: 'Seams',
        seamsTip: 'Draws where the selected faces\' UVs break, and the seams marked for the next unwrap dashed.',
        // Draft for the owner's text pass: said in the status bar when a display takes more than a moment, with the names of the displays being worked out.
        working: (names: string) => `Working out ${names} for the selected faces…`,
      },
      /** The note after an edit carried parts along with the hull under them. */
      overlay: {
        followed: (names: string) => `${names} moved with the part under it.`,
        mark: 'Attach to Hull',
        markTip: 'It keeps following the hull in every edit, and moves with it at Parts level too.',
        never: 'Detach from Hull',
        neverTip: 'It stays where it is when the hull under it moves.',
        steps: { mark: (name: string) => `Attach ${name} to hull`, never: (name: string) => `Detach ${name} from hull` },
      },
      /** The face menu at Surface's Faces level (right click): Detail and Own texels. */
      face: {
        title: 'Faces',
        detail: { high: 'Detail: High', normal: 'Detail: Normal', low: 'Detail: Low' },
        detailTip: 'High gives the faces twice the texels per foot when unwrapped for painting or packed; Low half.',
        own: 'Own texels',
        share: 'Share texels',
        ownTip: 'Own keeps these faces apart from their mirror image when unwrapped for painting, so each side can be painted on its own.',
        steps: { detail: (w: string) => `Detail: ${w}`, own: 'Own Texels', share: 'Share Texels' },
        /** The same in the Finish group, as two rows. Draft for the owner's text pass. */
        row: { detail: 'Detail', high: 'High', normal: 'Normal', low: 'Low', texels: 'Texels', own: 'Own', share: 'Shared' },
      },
    },
    // ------------------------------------------------ the trim tab (2026-12-23): a block for each who writes it
    // Drafts for the owner's text pass, all four.

    /** C: what a texture's strips are used for, made into words by surface/use-words.ts. The texture list, the pane, the cards and the view say it. */
    use: {
      strips: (n: number) => `${n} ${n === 1 ? 'strip' : 'strips'}`,
      pieces: (n: number) => `${n} ${n === 1 ? 'piece' : 'pieces'}`,
      and: (a: string, b: string) => `${a} and ${b}`,
      /** In the texture list, for one that no face shows. */
      notUsed: 'not used',
      area: (n: string, unit: 'm' | 'ft') => `${n} ${unit}²`,
      length: (n: string, unit: 'm' | 'cm' | 'ft' | 'in') => `${n} ${unit}`,
      kinds: { walls: 'Walls', floors: 'Floors', ceilings: 'Ceilings', slopes: 'Sloped faces', tops: 'Flat tops', doors: 'Doors', furniture: 'Furniture', other: 'Other faces' },
      /** The second of two, after "and". */
      kindsAfter: { walls: 'walls', floors: 'floors', ceilings: 'ceilings', slopes: 'sloped faces', tops: 'flat tops', doors: 'doors', furniture: 'furniture', other: 'other faces' },
      mixed: 'Mixed',
      none: 'Not used',
      everyRoom: 'Every room',
      /** After the number of doors. */
      everyRoomAfter: 'every room',
      doors: (n: number) => `${n} ${n === 1 ? 'door' : 'doors'}`,
      /** Between the rooms, and between the doors and the rooms. */
      comma: ', ',
      laid: { trueSize: 'True size', even: 'Not stretched', partly: 'Partly stretched', stretched: 'Stretched' },
      high: (length: string) => `about ${length} high`,
      wide: (length: string) => `about ${length} wide`,
      /** What the open texture is. `holds`: "22 strips", "6 strips and 25 pieces". */
      sheet: (holds: string) => `Trim sheet, ${holds}`,
      picture: (holds: string) => `Picture, ${holds}`,
      pictureSize: (w: number, h: number) => `Picture, ${w} × ${h} px`,
      /** Before its size is known. */
      plainPicture: 'Picture',
      game: 'Game texture',
    },
    /** P: the pane beside the view (surface/pane): looking at a texture's strips, laying faces on them, and editing them in place. */
    pane: {
      strips: 'Strips',
      stripsTip: 'Shows the strips beside the picture, with what each one is used for on the ship. When off, the picture has the whole pane.',
      faces: 'Faces',
      facesTip: 'Draws the faces that show this texture over the picture.',
      options: 'Options',
      optionsTip: 'Settings for how the faces are shown and edited here.',
      option: { sync: 'Sync selection', lines: 'Face edges', repeat: 'Repeat texture', states: 'All states', effect: 'Effect layout' },
      /** The second row while nothing is picked: what to do next. */
      say: {
        point: 'Point at a strip to see where it is on the ship. Click it to keep it lit.',
        held: (strip: string) => `${strip} stays lit. The Up and Down keys go to the next strip, and Esc lets go.`,
        /** The same for the row of all pieces, and for a spot of a picture without strips. */
        heldPieces: 'The pieces stay lit. The Up and Down keys go to the next strip, and Esc lets go.',
        heldSpot: 'The faces that show this spot stay lit. Esc lets go.',
        stripsOff: 'Strips is off, so the picture has the whole pane.',
        picture: 'Point at the picture to see what shows that spot on the ship.',
        game: 'The game brings this texture, so it costs the design nothing. It repeats over the faces.',
        unused: 'No face shows it.',
      },
      /** Over the columns of the rows. */
      heads: { strip: 'Strip and faces', area: 'Area on the ship', laid: 'Layout', areaShort: 'Area' },
      list: 'Strips, from the top of the picture down',
      /** The second line of a row whose strip has a name: what it is on, and in which rooms. */
      onIn: (kinds: string, rooms: string) => `${kinds}: ${rooms}`,
      /** The second line of the row of pieces. */
      onParts: (parts: number) => `On ${parts} ${parts === 1 ? 'part' : 'parts'}`,
      /** On the picture, over a hatched run. */
      unusedRows: (rows: number) => `${rows} ${rows === 1 ? 'row' : 'rows'} unused`,
      /** The line under the pane while nothing is picked. */
      share: (percent: string) => `The strips take ${percent}% of the picture.`,
      hatched: (rows: number) => `Hatched: ${rows === 1 ? '1 row that no face shows' : `${rows} rows that no face shows`}.`,
      /** The same line for a texture without strips. */
      covers: (faces: string, n: number, area: string) => `${faces} ${n === 1 ? 'face' : 'faces'}, ${area}`,
      /** Over the rows while faces are picked. The ways, Flip, Turn and the lower faces have their words in sheets.strips and sheets.trim. */
      mapAs: 'Layout',
      leave: 'Skip textured faces',
      /** The row of pieces: opens them as pictures to choose from. */
      choose: 'Choose Piece',
      chooseTip: 'Show the pieces as pictures. A click on one maps the selected faces to it.',
      choosing: 'Click a piece to map the selected faces to it.',
      back: 'Back to Strips',
      backTip: 'Show the strips again (Esc).',
      /** The line under the pane while faces are picked, in parts, as a texture's name in it is a button: "3 faces picked, on 2 strips; 1 shows Hull, 1 has no texture." */
      picked: (faces: string, n: number) => `${faces} ${n === 1 ? 'face' : 'faces'} selected`,
      /** `holds`: "2 strips", "1 strip and 1 piece". */
      on: (holds: string) => `, on ${holds}`,
      others: '; ',
      shows: (faces: string, n: number) => `${faces} ${n === 1 ? 'shows' : 'show'} `,
      noTexture: (faces: string, n: number) => `${faces} ${n === 1 ? 'has' : 'have'} no texture`,
      /** Past the first few textures, the rest together. */
      showOthers: (faces: string, n: number) => `${faces} ${n === 1 ? 'shows another' : 'show others'}`,
      openTip: (texture: string) => `Open ${texture}`,
      comma: ', ',
      end: '.',
    },
    /** V: the view while one texture is open (surface/ship-pointer.ts), its chip, and what the pointer says there. */
    ship: {
      only: (texture: string) => `Only ${texture} is shown`,
      showAll: 'Show Everything',
      showAllTip: 'Show the whole ship again. Only This Texture, in the row over the view, turns this back on.',
      onlyThis: 'Only This Texture',
      onlyThisTip: 'Shows the faces of the open texture as they are, and the rest of the ship as clear glass. Only the view changes. Wireframe always shows the whole ship.',
      noneOpen: 'Click a texture in the list first.',
      /** The tip at the pointer: the strip by its number and what it is on, or by the name it was given, and under it the part's type and the room. */
      strip: (n: number, kinds: string) => `${n} ${kinds}`,
      where: (type: string, room: string) => `${type}, ${room}`,
      noTexture: 'No texture',
    },
    /** C: the right column in Detailing: what is new in it, and the cards of the open texture and of the lit strip (surface/sheets). */
    column: {
      groups: { textures: 'Textures', marks: 'Marks and panel lines', styles: 'Display styles and colors' },
      make: {
        button: 'New',
        tip: 'Add a texture, or make a trim sheet, a display, lettering, a screen style or a design color.',
        items: { file: 'Texture from File…', trim: 'Trim Sheet…', screen: 'Display…', text: 'Text…', style: 'Display Style…', color: 'Design Color…' },
      },
      /** On a texture's row, in Detailing. */
      rowTip: 'Click to open it. The pane shows its picture and strips, and the view shows it alone. Nothing is selected. Drag it onto the view to put it on the face under the pointer. Double-click the name to rename it. Right-click for more.',
      route: { label: 'Workflow', step: 'Step', stepTip: 'Opens the place where this step is done.', choose: 'Step…' },
      lens: { button: 'Lens', tip: 'Turns the selected parts into light, nav, beacon or strobe lenses.', needsPart: 'Select a part that can become a lens first.' },
      texture: {
        /** `holds`: "22 strips", "6 strips and 25 pieces". */
        found: (holds: string) => `Drydock found ${holds} from how the faces lie on it. Nothing is saved until you use it as a trim sheet.`,
        kept: (holds: string) => `${holds}. Double-click a strip to name it.`,
        /** A sheet that Drydock makes from its strips. */
        drawn: (holds: string) => `${holds}, drawn by Drydock. Edit Strips opens its form.`,
        picture: (parts: number, area: string) => `On ${parts} ${parts === 1 ? 'part' : 'parts'}, ${area}.`,
        unused: 'No face shows it.',
        use: 'Use as Trim Sheet',
        useTip: 'Keep these strips with the design, as one undo step. The picture is not changed.',
        notTrim: 'Dismiss Strips',
        notTrimTip: 'Put this guess away until the window is closed.',
        edit: 'Edit Strips',
        editTip: 'Change the strips on the picture. Faces stay where they are.',
        pickAll: 'Select Faces',
        pickAllTip: 'Select every face that shows this texture.',
        startLayers: 'Start Layers',
        place: 'Apply to Selected Faces',
        decal: 'Place as Decal',
      },
      strip: {
        /** The names of its lines. */
        onShip: 'Ship area',
        onPicture: 'Picture area',
        atTrueSize: 'True size',
        faces: 'Face size',
        laid: 'Layout',
        share: (area: string, percent: number) => `${area}, ${percent}% of what this sheet covers`,
        shareUnder: (area: string) => `${area}, under 1% of what this sheet covers`,
        rows: (first: number, last: number, high: number) => `rows ${first} to ${last}, ${high} px high`,
        high: (length: string) => `${length} high`,
        /** `flat`: most of it is floor, ceiling or flat tops, which are so wide and not so high. */
        about: (length: string, flat: boolean) => `about ${length} ${flat ? 'wide' : 'high'}`,
        between: (least: string, most: string, flat: boolean) => `${least} to ${most} ${flat ? 'wide' : 'high'}`,
        /** After how it is laid, at which size against the sheet's own. */
        larger: (times: string) => `${times}× larger than drawn`,
        smaller: (times: string) => `${times}× smaller than drawn`,
        asDrawn: 'about as large as drawn',
        comma: ', ',
        rooms: 'Rooms',
        /** Beside the rooms, as a door is in none. */
        doors: 'Doors',
        doorsTip: 'Click to light only the doors. Click again for all of it.',
        roomTip: 'Click to light only what is in this room. Click again for all of it.',
        /** A piece, and all pieces together. */
        pieceLaid: (times: number) => (times === 1 ? 'laid once' : `laid ${times} times`),
        pieceSize: (w: number, h: number) => `${w} × ${h} px`,
        piecesOn: (pieces: string, parts: number) => `${pieces}, on ${parts} ${parts === 1 ? 'part' : 'parts'}`,
        show: 'Show on Ship',
        showTip: 'Move the view to these faces.',
        pick: 'Select Faces',
        pickTip: 'Select the lit faces, to map them or change them.',
        rename: 'Rename',
        renameTip: 'Give this strip a name.',
        up: 'Previous strip',
        down: 'Next strip',
        letGo: 'Deselect (Esc)',
      },
    },
    /** The design's textures as a row, over the UV editor and the layers on other tabs than Surface. Draft for the owner's text pass. */
    textureSelect: { label: 'Texture', tip: 'The texture to work on, as selected in the Palette on the Surface tab.', none: 'None' },
    /** The "..." button on a row, which opens the row's right-click menu. Draft for the owner's text pass. */
    more: (name: string) => `More for ${name}`,
    /** Marks, panel lines, lenses and the two routes (Surface D). Draft for the owner's text pass. */
    marks: {
      markTool: 'Mark',
      markTip: 'Puts lettering or a picture on the hull. Click the button again or press Esc to put the tool away.',
      lineTool: 'Panel Lines',
      lineTip: 'Draws panel lines on the hull. Click the button again or press Esc to put the tool away.',
      what: 'Content',
      whats: { text: 'Text', picture: 'Picture', decal: 'Decal', name: 'Game name' },
      text: 'Text',
      font: 'Font',
      fonts: { sans: 'Sans', lcars: 'LCARS' },
      picture: 'Picture',
      noPictures: 'No pictures yet. Add one first, with New over the list of textures.',
      height: 'Height',
      width: 'Width',
      color: 'Color',
      turn: 'Rotation (degrees)',
      mirror: 'Mirror',
      mirrorTip: 'Puts a second mark on the other side that reads the right way. It follows the part\'s live symmetry until you set it here.',
      bends: 'Follow curved surface',
      bendsTip: 'For gently curved hulls. The mark is stretched over the bends, and the line below says by how much.',
      room: 'Show free areas',
      roomTip: 'Lights the flat places where a mark of this size would fit.',
      onPicked: 'Place on Selected Faces',
      names: { ShipName: 'Spacecraft name', EmpireName: 'Empire name', CaptName: "Captain's name", BerthName: 'Berth name', EmpireFlag: 'Empire flag' },
      nameNote: 'The game fills this in. A Berth name also needs its berth: select the part and choose it under Belongs to.',
      markHint: 'Click to place. Shift and the wheel change the height, {key:transform.rotate} turns, Esc puts the tool away.',
      typeFirst: 'Type the text first.',
      choosePicture: 'Choose a picture first.',
      offHull: 'Point at the hull.',
      why: { bent: 'The hull bends here.', edge: 'The hull ends or steps here.', blocked: 'Something stands in the way here.' },
      otherSide: (why: string) => `On the other side: ${why}`,
      fits: (h: string) => `A height of ${h} fits here.`,
      noHeight: 'No height fits here.',
      tryBends: 'Follow curved surface may help on a gently curved hull.',
      useHeight: (h: string) => `Use ${h}`,
      stretch: (pct: string) => `Stretched by up to ${pct}%.`,
      over: (n: number) => `Sits on top of ${n} ${n === 1 ? 'mark' : 'marks'}.`,
      pickHint: 'Click to select this mark. Shift+click puts a mark on top of it.',
      picked: 'Selected mark',
      onHull: 'Marks on selected parts',
      markRow: (name: string) => `Mark: ${name}`,
      linesRow: (n: number) => `Panel lines: ${n} ${n === 1 ? 'line' : 'lines'}`,
      mode: 'Draw',
      modes: { lines: 'Panel lines', area: 'Decal from hull' },
      ink: 'Ink width',
      inkAuto: 'Automatic',
      opacity: 'Opacity',
      fromEdges: 'Panel Lines from Edges',
      needEdges: 'Select edges in edit mode first.',
      lineHint: 'Click points. Enter or a double click ends a line, Backspace takes back a point, Esc drops the line. Drag a point of selected lines to move it.',
      areaHint: 'Click the outline on the hull. Enter copies what is inside, Backspace takes back a point, Esc drops the outline.',
      areaNeeds: 'An outline needs three points or more.',
      lineNeeds: 'A line needs two points or more.',
      network: 'Selected panel lines',
      ownNetwork: 'These settings differ from the selected lines, so the next line will not join them.',
      removeLine: (n: number) => `Remove line ${n}`,
      rebuildAsk: 'These strips were changed by hand. Building the lines anew replaces those changes.',
      rebuild: 'Rebuild',
      cancel: 'Cancel',
      lens: {
        title: 'Make lens',
        kinds: { light: 'Light', nav: 'Nav', beacon: 'Beacon', strobe: 'Strobe' },
        note: 'A Lamp look is a painted lamp that is always lit. A lens glows with the ship\'s light switch.',
        needsParts: 'Select the parts to make into lenses.',
        hull: 'A hull part made into a lens no longer counts as hull.',
        ask: (kind: string) => `This ship has other ${kind} lenses in another color. The game shows all ${kind} lenses in one color. Change them all to this color?`,
        all: 'Change all',
        only: 'Change These Only',
      },
      routes: {
        title: 'Workflow',
        none: 'None',
        names: { exterior: 'Exterior', interior: 'Interior' },
        steps: {
          block: 'Base color and lamps',
          unwrap: 'Unwrap for painting',
          paint: 'Paint the sheet',
          glow: 'Glow and system effects',
          marks: 'Marks and lettering',
          lines: 'Panel lines',
          pack: 'Pack and check',
          trim: 'Trim sheet',
          map: 'Map faces to strips',
          screens: 'Displays',
          decals: 'Labels and signs',
        },
        unavailable: "This step can't open right now.",
      },
      steps: {
        mark: 'Add Mark', setMark: 'Change Mark', decal: 'Place Decal', name: 'Add Name', area: 'Make Decal from Hull',
        lines: 'Add Panel Lines', editLines: 'Edit Panel Lines', lens: 'Make Lens',
      },
    },
  },
  /** The 3D cursor's words (CURSOR above). */
  cursor: CURSOR,
  /** The header's Pivot choice (PIVOT above). */
  pivot: PIVOT,
  /** Drafts for the owner's text pass: the Snap button, proportional editing, and what a slide and the knife say in the status bar. */
  snapping: SNAPPING,
  proportional: PROPORTIONAL,
  slide: {
    /** The status line while a slide runs: `amount` is the factor or the typed text. */
    status: (amount: string) => `Slide: ${amount}`,
    even: 'Even',
    flipped: 'Even, by the other side',
    unclamped: 'Can go past the ends',
    /** Points that came to the end of their way, onto another point. */
    merges: 'At the end: the points there become one',
    /** The keys that count during a slide. */
    keys: '{key:slide.even} slides evenly, {key:slide.flip} evenly by the other side, {key:slide.clamp} past the ends or not, {key:slide.start} moves freely again.',
    /** During a move of points or edges. */
    hint: 'Press {key:slide.start} to slide.',
    /** Slide on a part with no faces. */
    nowhere: 'There is nothing here to slide along.',
    /** Slide with faces picked. */
    faces: 'Slide works on points and edges. Select the edges of these faces instead.',
    /** The undo step. */
    step: 'Slide',
  },
  knife: {
    /** The panel's row of lines. */
    lines: (n: number) => (n === 1 ? '1 line' : `${n} lines`),
    /** A click that isn't on the part being edited. */
    offPart: 'Click on the part you are editing.',
    /** A click where the line from the last point can't go: `why` is the core's. */
    stopped: (why: string) => `The line can't get there: ${why}`,
    /** The note while a loose end would be left off. */
    looseEnd: 'A line that ends inside a face cuts nothing there. Go on to an edge, or close the outline.',
    /** The status line's pieces while points are down, joined by spaces. */
    points: (n: number) => (n === 1 ? '1 point.' : `${n} points.`),
    cutKey: '{key:knife.cut} cuts.',
    closes: 'Double-click closes the outline.',
    otherKeys: '{key:edit.undo} takes one back, {key:knife.axisX}, {key:knife.axisY} and {key:knife.axisZ} hold an axis, {key:tool.cancel} cancels.',
    held: (axis: string) => `Held to ${axis}.`,
    /** Cut with fewer than two points. */
    needTwo: 'Click two points or more to cut.',
  },
  /** The header's Orientation choice (ORIENTATION above). */
  orientation: ORIENTATION,
  /** The measure tool: a drag or two clicks for a distance, a third click for the angle at the second. */
  measure: {
    tool: 'Measure',
    tip: 'Measure. Drag, or click two points, for the distance; a third click gives the angle at the second. Hold Ctrl to snap to points, edges or the grid. {key:tool.cancel} clears.',
    start: 'Drag, or click two points, to measure. A third click gives the angle. Ctrl snaps.',
    second: 'Click the second point.',
    /** A click that found no point: the points so far stay. */
    missed: 'Nothing in range there. Ctrl snaps to the nearest corner or edge.',
    /** A Ctrl click that found no corner, edge or surface near enough: the points so far stay. */
    missedSnap: 'Nothing within reach to snap to.',
    /** `d` and the three parts come already in the shown unit. */
    distance: (d: string, dx: string, dy: string, dz: string) => `${d} (x ${dx}, y ${dy}, z ${dz})`,
    angle: (deg: number) => `${Number(deg).toFixed(1)}°`,
  },
  /**
   * Sketching over the reference pictures and in the view: the Annotate tool and the Eraser on the tool shelf (Blender's
   * Annotate tools), and the Sketches group in the right panel, which hides, locks, erases and removes each sketch.
   */
  sketch: {
    tool: 'Annotate',
    tip: 'Annotate. Drag to draw over the picture under the pointer, or in the view facing you. Hold Ctrl to erase the strokes you drag across. Each stroke is one undo step.',
    start: 'Drag to draw over a picture or in the view. Ctrl+drag erases.',
    eraser: 'Eraser',
    eraserTip: 'Eraser. Drag across sketch strokes to take them out, one undo step a drag. Locked and hidden sketches keep theirs.',
    eraseStart: 'Drag across sketch strokes to erase them.',
    /** A drawing press that landed nowhere (a ray along the view's plane): nothing is drawn. */
    nowhere: 'Nothing to draw on there.',
    /** An erase drag that crossed a locked sketch's strokes and no other: they stay. */
    lockedKept: 'Locked sketches keep their strokes. Unlock one in the Sketches group to erase from it.',
    /** The right panel's group. */
    group: 'Sketches',
    /** A sketch's row: its id, then where it is drawn and how many strokes it has. */
    row: (id: string, where: string, strokes: number) => `${id}, ${where}, ${strokes} ${strokes === 1 ? 'stroke' : 'strokes'}`,
    /** Where a sketch is drawn: over a picture (its file's name) or in the view. */
    onPicture: (name: string) => `on ${name}`,
    inView: 'in the view',
    /** A sketch on a picture taken out of the design. */
    pictureGone: (id: string) => `on ${id}, which is gone`,
    showTip: 'Show or hide this sketch.',
    /** A sketch left shown on a picture that is hidden: it hides with its picture, as the view and render_view draw it. */
    withPicture: 'hidden with its image',
    withPictureTip: 'This sketch is hidden with its image. Show the image in References to see it, or click to hide the sketch as well.',
    lockTip: 'Lock this sketch so its strokes stay as they are.',
    unlockTip: 'Unlock this sketch so it can be drawn on and erased.',
    eraseAllTip: 'Erase every stroke of this sketch, as one undo step.',
    lockedTip: 'This sketch is locked. Unlock it to erase its strokes.',
    removeTip: 'Remove this sketch and its strokes.',
  },
  /**
   * Door › Make Door from Selection (renderer/model/door-panel.ts): the selected Mesh or Hull parts become one door as
   * one undo step, and the panel in the tool slot changes its motion, size, access and sides in place until another
   * step. Why the menu item is grayed (renderer/model/door-selection.ts), the rows and the lines under them.
   */
  door: {
    /** The panel's title. */
    makeTitle: 'Make Door',
    /** The undo step, as core names it. */
    makeStep: 'Make Door',
    nothingSelected: 'Select the Mesh or Hull parts to make the door of.',
    /** A selected part that can't be a leaf: a Room, a void, a Mesh with no faces. The part's label ("Room #4 (Bridge)"). */
    notLeaf: (part: string) => `${part} can't be part of a door. Only Mesh and Hull parts with faces can.`,
    linked: (part: string) => `${part} is a linked copy. Unlink it before making a door of it.`,
    symmetry: (part: string) => `Turn Symmetry off on ${part} before making a door of it.`,
    /** A door selected with other parts. */
    doorAmong: (part: string) => `${part} is a door already. Select only the Mesh or Hull parts for a new door.`,
    isDoor: 'This is a door already. Select Mesh or Hull parts to make a new door.',
    isLiftDoor: "This is a lift's door. Lifts have their own tool.",
    motion: 'Motion',
    motionTip: 'How the door opens: it slides, swings on a hinge, or splits, its two halves sliding apart.',
    motions: { slide: 'Slide', swing: 'Swing', split: 'Split' },
    direction: 'Direction',
    directionTip: 'Which way it slides, as seen from its front.',
    directions: { left: 'Left', right: 'Right', up: 'Up', down: 'Down' },
    distance: 'Distance',
    distanceTip: 'How far it slides to be open.',
    hinge: 'Hinge',
    hingeTip: 'The edge it turns on, as seen from its front.',
    hinges: { left: 'Left', right: 'Right', top: 'Top', bottom: 'Bottom' },
    angle: 'Angle',
    angleTip: 'How far it swings open, in degrees, from 1 to 180.',
    angleRange: 'The angle must be from 1 to 180 degrees.',
    opensInto: 'Swing side',
    opensIntoTip: 'The side it swings toward.',
    faces: { front: 'Front', back: 'Back' },
    size: 'Size',
    sizeTip: "The play-tested size this panel's note holds the leaf to. A smaller leaf gets a note; it isn't resized. Checks go by the door's kind: a hull door against the hatch size, any other against the interior size.",
    sizes: { hatch: 'Hatch 40 × 80 in', interior: 'Interior door 38 × 80 in' },
    access: 'Access',
    accessTip: 'Who can open it, and whether it opens by itself when someone comes near.',
    accesses: { 0: 'Automatic', 1: 'Standard', 5: 'Decor', 6: 'Decor Automatic' },
    /** In place of the Access choice when a side is Outside. */
    hull: 'Hull, set by the game from the voids. It turns a Decor choice into Hull too.',
    hullTip: 'A door with a hull void and a room void tied to its Open state is a hull door in the game, whatever access it was given.',
    front: 'Front',
    frontTip: 'The room in front of the door, or Outside for a door out of the ship.',
    back: 'Back',
    backTip: 'The room behind the door, or Outside for a door out of the ship.',
    outside: 'Outside',
    /** A side the door builder couldn't find, until one is picked. */
    pickSide: 'Not set',
    /** A room void as a side: its room's name (or group) and the void's id. */
    sideLabel: (room: string, voidId: number) => `${room} (void ${voidId})`,
    /** A room void with no room. */
    voidLabel: (voidId: number) => `Room void ${voidId}`,
    /** Under the grayed rows while the door builder reads the opening around the selected parts. */
    reading: 'Reading the opening…',
    /** Under the rows, when the latest check found nothing wrong with the door. */
    noProblems: 'No door problems',
    /** The door rows (renderer/model/door-rows.ts): the item panel's Door group, and under the Make Door panel's rows. */
    group: 'Door',
    state: 'State',
    stateTip: "Shows the door in each of its stored states, in the view only. The design doesn't change.",
    /**
     * A door state by its number: 0 Closed, 1 to 9 Open 10 % to Open 90 %, 10 Open, then the stuck and locked four, and
     * past them "Invalid State N" (AuScDoor::StateName, OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:11474-11477).
     */
    stateName: (state: number) =>
      state === 0 ? 'Closed' : state === 10 ? 'Open' : state === 11 ? 'Stuck Closed' : state === 12 ? 'Stuck Open' : state === 13 ? 'Locked Closed' : state === 14 ? 'Locked Open' : state > 14 ? `Invalid State ${state}` : `Open ${state * 10} %`,
    /** Under the slider, when the state it shows is stored with no faces. */
    emptyState: 'This state is stored with no faces, so nothing is drawn, as in the game.',
    /** In place of the slider, when the door stores none of the states from Closed to Open. */
    noStates: 'This door stores none of the states from Closed to Open.',
    play: 'Play',
    playTip: "Plays the door open and closed at the game's timing, one stored state every 50 ms.",
    stop: 'Stop',
    stopTip: 'Stops playing the door.',
    storedLine: 'Outside this preview, the view shows the door in the state selected under Stored state. A new door is stored Closed.',
    /** The Stored row: the state the design holds, picked from the states the door stores (renderer/model/door-rows.ts). */
    stored: 'Stored state',
    storedTip: 'The state the design keeps the door in, and the one a save writes. Selecting one is a step you can undo.',
    /** Its undo step. */
    storeStep: 'Set Door State',
    /** Under the Stored row, when the game's Finalize changes the stored state. `name` is the state it ends up in (stateName). */
    finalizedAs: (name: string) => `The game stores this door as ${name} when the ship is finalized.`,
    /** In the Stored row, a stored state the door has no mesh for (a file can store one). `name` is its stateName. */
    noMesh: (name: string) => `${name} (no mesh stored)`,
    /** The door marks' legend under the door rows (renderer/view/door-marks.ts draws the marks while one door is selected). */
    marksLegend:
      "The dashed orange box is the door's collision box, its shut leaf grown by 2 ft. Outside the voids it stops a player in every state but Open, Stuck Open and Locked Open, wherever the leaf is drawn. Teal lines are the voids and walk paths tied to the door's Open state. The dots are its switches; a hollow dot is unset and drawn where the game puts it. The faint circle around each is its 3 m reach, on the floor: a player farther away can't use it.",
    /** Why Door › Play Door is grayed. */
    playNeedsDoor: 'Select one door to play it.',
    /** Door › Edit Motion…'s panel title. */
    editTitle: 'Edit Motion',
    /** Its undo step, as core names it. */
    editStep: 'Edit Door Motion',
    /** Why Door › Edit Motion… is grayed (a lift's door says TEXT.door.isLiftDoor). */
    editNeedsDoor: 'Select one door to edit its motion.',
    /** The tooltip of the door rows' Edit Motion… button (its word is TEXT.menu.editMotion). */
    editMotionTip: "Opens this door's motion, size, access and sides in the tool panel. Nothing changes until you change a value.",
    /** The Edit Motion panel's first line on a door with no record (made in the game, or by hand). */
    keepsStates:
      "Drydock has no motion on record for this door, so Size, Access and the sides leave its states as they are. Changing the motion rebuilds states 1 to 10 from its Closed state.",
  },
  /**
   * Landing gear: the item panel's Landing Gear group (renderer/model/door-rows.ts, with the door's own words where they
   * fit), the Gear menu (shared/gear-menu.ts) and the gear panel (renderer/model/gear-panel.ts, gear-timeline.ts). The
   * user reads Landed, Flying, piece, hinge, slide, rides on, there and back.
   */
  gear: {
    group: 'Landing Gear',
    /**
     * A gear state by its number: the game's 0 (extended) is Landed, its 10 (retracted) is Flying, 1 to 9 the steps
     * between, then the two stuck ones (AuScLandingGear::StateName, OpenShoresMain@1c4a45c src/lib/data/designs/auscparts.cpp:12277-12280).
     */
    stateName: (state: number) =>
      state === 0 ? 'Landed' : state === 10 ? 'Flying' : state === 11 ? 'Stuck Landed' : state === 12 ? 'Stuck Flying' : state > 12 ? `Invalid State ${state}` : `Step ${state}`,
    stateTip: "Shows the landing gear in each of its stored states, in the view only. The design doesn't change.",
    /** Under the slider, when the state it shows is stored with no faces. */
    emptyState: 'This state is stored with no faces, so nothing is drawn, as in the game.',
    /** In place of the slider, when the gear stores none of the states from Landed to Flying. */
    noStates: 'This landing gear stores none of the states from Landed to Flying.',
    playTip: "Plays the landing gear up and down at the game's timing, one stored state every 50 ms.",
    stopTip: 'Stops playing the landing gear.',
    storedLine: 'Outside this preview, the view shows the landing gear in the state selected under Stored state. New landing gear is stored Landed.',
    storedTip: 'The state the design keeps the landing gear in, and the one a save writes. Selecting one is a step you can undo.',
    /** The Stored row's undo step. */
    storeStep: 'Set Landing Gear State',
    /** In the Stored row, a stored state the gear has no mesh for. `name` is its stateName. */
    noMesh: (name: string) => `${name} (no mesh stored)`,
    /** Under the Stored row, when the game's Finalize changes the stored state. `name` is the state it ends up in (stateName). */
    finalizedAs: (name: string) => `The game stores this landing gear as ${name} when the ship is finalized.`,
    /** The Gear menu's own entries (Edit Motion… is TEXT.menu.editMotion), and the panel's buttons. */
    make: 'Make Landing Gear',
    takeOut: 'Remove Pieces',
    putBack: 'Restore Pieces',
    addPieces: 'Add Pieces',
    mirror: 'Mirror Gear',
    play: 'Play Gear',
    /** Undo steps the app names itself. */
    makeStep: 'Make Landing Gear',
    editStep: 'Edit Gear Motion',
    takeOutStep: 'Remove Gear Pieces',
    takeOutOneStep: (n: number) => `Remove ${n === 10 ? 'Flying Pose' : `Step ${n}`}`,
    putBackStep: 'Restore Gear Pieces',
    addPiecesStep: 'Add Gear Pieces',
    /** In the panel, when Mesh or Hull parts are selected while it is open. */
    addSelected: (n: number) => (n === 1 ? 'Add Selected Part' : `Add ${n} Selected Parts`),
    addHint: 'To add a piece, select a Mesh or Hull part while this panel is open.',
    mirrorStep: 'Mirror Gear',
    madeStep: 'Regenerate Gear Step',
    emptyStep: 'Clear Gear Step',
    tieStep: 'Tie to Landing Gear',
    untieStep: 'Untie from Landing Gear',
    nothingSelected: 'Select the Mesh or Hull parts that should become landing gear.',
    needsGear: 'Select one landing gear.',
    needsOut: 'Select a landing gear with something taken out, or one of its taken-out parts.',
    needsExtra: 'Select the landing gear, or one of its taken-out parts, and the new Mesh or Hull parts to add to it.',
    notLeaf: (label: string) => `${label} is not a Mesh or Hull part with faces. Landing gear is made of those.`,
    gearIsOut: 'Pieces of this landing gear are taken out. Put them back first.',
    /** Said after Remove Pieces from Gear and Remove Step. */
    outStatus: 'The pieces are out as Mesh parts. When you are done, select one and choose Moving Parts › Restore Pieces.',
    stepOutStatus: 'The step is out as a Mesh part. When you are done, select it and choose Moving Parts › Restore Pieces. The step then stays as you made it.',
    /** The panel's titles. */
    makeTitle: 'Make Landing Gear',
    editTitle: 'Gear Motion',
    reading: 'Looking at the selected parts…',
    /** Before the gear is made: the pose each picked part was modeled in. */
    askTitle: 'Modeled pose',
    askLine: 'Landed is how the ship sits on the ground. Flying is how it looks in flight. A leg is usually modeled landed, and a bay cover that is shut is modeled flying.',
    modeled: 'Modeled',
    modeledTip: 'The pose the part is in now. It stays exactly as you made it, and the other pose follows from its hinges and slides.',
    landed: 'Landed',
    flying: 'Flying',
    withLines: (n: number) => (n === 1 ? 'Its 1 panel line goes with it.' : `Its ${n} panel lines go with it.`),
    changesTitle: 'Changes',
    volume: (before: string, after: string, percent: string) => `Hull volume goes from ${before} to ${after} m³ (${percent}% less). Landing gear isn't hull.`,
    blocks: 'Landing gear blocks more than its shape: the game pads it by 2 ft on every side.',
    standing: (names: string) => `These don't move with the gear: ${names}.`,
    unlinked: (names: string) => `Linked copies and live symmetry end for: ${names}.`,
    atOnce: 'Height and blocking change at once, while the picture still moves for about half a second.',
    makeButton: 'Make Gear',
    makeTip: 'Makes the selected parts one landing gear, one piece each, as one undo step. Then you give each piece its hinges and slides here.',
    /** The timeline. */
    timeline: 'Timeline',
    timelineLine: 'Left is landed, right is flying. The gear goes up from left to right and comes down the other way. Drag a bar or its ends to change when a piece moves.',
    at: (name: string) => `Showing: ${name}`,
    play_: 'Play',
    stop: 'Stop',
    scrubTip: 'Click or drag to see the gear at any step. This changes nothing in the design.',
    landedEnd: 'Landed',
    flyingEnd: 'Flying',
    /** A piece's row on the timeline when it has no moves. */
    still: 'No moves',
    turns: (deg: number) => `Turns ${deg}°`,
    slides: (length: string) => `Slides ${length}`,
    turnsBack: 'Turns back',
    slidesBack: 'Slides back',
    shuts: 'Shuts',
    barTip: (what: string, from: number, to: number) => `${what}, from step ${from} to step ${to}. Drag to move it, or drag an end to stretch it.`,
    ridesUnder: (name: string) => `Rides on ${name}`,
    skipped: (name: string) => `${name} has a move that no stored step shows under way. Store more steps, or make the move longer.`,
    /** The cells under the ruler: whose each stored state is. */
    cellDrydock: (name: string) => `${name}: made by Drydock from the landed pose and the moves.`,
    cellYours: (name: string) => `${name}: yours. Drydock doesn't change it.`,
    cellEmpty: (name: string) => `${name}: empty. The game shows the state before it.`,
    cellNotStored: (name: string) => `${name}: not stored.`,
    cellLanded: 'Landed: the pose everything else is made from.',
    differs: (name: string) => `${name} was changed by another program. The next change to this gear keeps it as yours.`,
    takeOutStepButton: 'Remove Step',
    takeOutStepTip: 'Gives this state to you as a Mesh part to model on. Put it back and Drydock leaves it as you made it.',
    madeButton: 'Regenerate Step',
    madeTip: 'Drydock makes this state again from the landed pose and the moves. Your changes to it are lost.',
    emptyButton: 'Clear Step',
    emptyTip: 'Stores this state with no faces, so the game shows the one before it.',
    /** The picked piece. */
    piece: (name: string) => `Piece: ${name}`,
    pieceDefault: (n: number) => `Piece ${n}`,
    name: 'Name',
    nameTip: 'What this piece is called on the timeline.',
    ridesOn: 'Attached to',
    ridesOnTip: 'A piece that rides on another moves with it, and then does its own moves. A foot rides on its leg.',
    ridesNothing: 'Ship',
    addHinge: 'Add Hinge',
    addHingeTip: 'The piece turns about a line, as a leg folds up or a cover swings open.',
    addSlide: 'Add Slide',
    addSlideTip: 'The piece moves straight, as a strut goes up into the hull.',
    noMoves: 'This piece has no moves, so it stays where it is.',
    hinge: (n: number) => `Hinge ${n}`,
    slide: (n: number) => `Slide ${n}`,
    angle: 'Angle',
    angleTip: 'How far it turns from landed to flying, up to 360 degrees.',
    pointAt: 'Hinge position',
    pointAtTip: 'A point on the hinge line, with the gear landed.',
    axis: 'Axis',
    axisTip: 'The direction of the hinge line. The turn is counterclockwise, seen from the end the axis points to.',
    reverse: 'Reverse Direction',
    reverseTip: 'Turns the hinge axis around, so that the piece turns the other way.',
    by: 'Slide distance',
    byTip: 'How far and which way it moves from landed to flying, in x, y and z.',
    pick: 'Select in View',
    pickTip: 'Click an edge, two points or a round end of the piece, where it turns.',
    pickHint: 'Click an edge, two points or a round end on the piece. Esc stops.',
    from: 'Steps',
    fromTip: 'The step where it starts and the step where it ends. Step 0 is landed and step 10 is flying.',
    backFrom: 'Return steps',
    thereAndBack: 'Return move',
    thereAndBackTip: 'It goes out and then comes back, as a bay cover opens for the leg and shuts again.',
    removeMove: 'Remove',
    removeMoveTip: 'Takes this move away.',
    leaveOut: 'Remove from Gear',
    leaveOutTip: 'A piece that never moves is stored in every state for nothing. Out of the gear it is an ordinary Mesh part again.',
    cantLeave: (name: string) => `${name} rides on it, so it can't leave yet.`,
    lastPiece: "The last piece can't leave.",
    /** Said when Drydock changed other moves' times to make room for a cover. */
    madeRoom: 'Moves that took the whole time now run from step 3 to step 7, while the cover is open.',
    /** The whole gear. */
    gearTitle: 'Whole gear',
    covers: 'Keep covers open',
    coversTip: 'Off, a cover shuts again once the gear is down. On, it stays open while the ship is landed.',
    steps: 'Stored steps',
    stepsTip: 'The states between landed and flying. Fewer make the ship smaller and the move faster, and a short move may not show.',
    stepsCount: (n: number, size: string) => `${n} (${size})`,
    size: (size: string, limit: string) => `This gear takes ${size} of the ship's ${limit}.`,
    hingesStay: "Pieces are out. Moving them doesn't move the hinges.",
    outNotice: 'Pieces are out, so the gear is hidden and the ship can\'t be finalized until they are back.',
    stepOutNotice: 'A step is out as a Mesh part. The ship can\'t be finalized until it is back.',
    noRecord: "Drydock has no record of how this gear moves. It is one piece, and the states it has are yours. Remove Pieces splits it by its loose parts.",
    twin: 'This gear has a mirror copy on the other side. Mirror Gear brings it up to date.',
    /** Voids, walk paths and ladders that exist in one pose. */
    tiesTitle: 'Tied parts',
    tiesLine: 'A walk path, ladder or room tied to the gear exists only while the gear is in that pose. A floor that drops down needs one.',
    tiedLanded: (name: string) => `${name}: Landed`,
    tiedFlying: (name: string) => `${name}: Flying`,
    tiedState: (name: string, state: string) => `${name}: ${state}`,
    untie: 'Untie',
    tieLanded: 'Tie Selected to Landed',
    tieFlying: 'Tie Selected to Flying',
    tieNeeds: 'Select the walk paths, ladders or voids to tie, then press one of these.',
    noProblems: 'No landing gear problems',
  },
  /** Turrets: the Turret menu (shared/turret-menu.ts), the panel (renderer/model/turret-panel.ts) and the marks in the view (renderer/view/turret-drag.ts). */
  turret: {
    make: 'Make Turret',
    edit: 'Edit Turret',
    takeOutBase: 'Detach Base',
    takeOutGun: 'Detach Gun',
    useAsBase: 'Use as Base',
    useAsGun: 'Use as Gun',
    nothingSelected: 'Select the Mesh or Hull parts that should become a turret.',
    needsTurret: 'Select one turret.',
    needsExtra: 'Select one turret and the Mesh or Hull parts to put into it.',
    notLeaf: (label: string) => `${label} is not a Mesh or Hull part with faces. A turret's base and gun are made of those.`,
    makeStep: 'Make Turret',
    editStep: 'Edit Turret',
    gunnerStep: 'Place Gunner',
    reproposed: 'The selected parts moved or changed, so the points are proposed again and your changes to them are gone.',
    framesStep: 'Remove Turret Frames',
    takeOutStep: { base: 'Detach Turret Base', gun: 'Detach Turret Gun' },
    useAsStep: { base: 'Use as Turret Base', gun: 'Use as Turret Gun' },
    outStatus: 'The piece is out as a Mesh part. Model on it, then select it with the turret and put it back.',
    makeTitle: 'Make Turret',
    editTitle: 'Turret',
    partsTitle: 'Base and gun',
    partsLine: 'The base turns. The gun turns with the base and also tilts.',
    baseWord: 'Base',
    gunWord: 'Gun',
    swap: 'Swap Base and Gun',
    swapTip: 'The gun becomes the base and the base becomes the gun. The points are proposed again.',
    noGun: 'All base and no gun: it fires forward from the front of the base.',
    needsBase: 'A turret needs a base. Make at least one part the base.',
    changesTitle: 'Changes',
    volume: (before: string, after: string) => `Hull volume goes from ${before} to ${after} m³. A turret isn't hull.`,
    unlinked: (names: string) => `Linked copies and symmetry end for: ${names}.`,
    makeButton: 'Make Turret',
    makeTip: 'Makes the selected parts one turret, as one undo step.',
    pointsTitle: 'Pivots and muzzle',
    pointsLine: 'Drag a dot in the view, select an edge of the shape, or type a position.',
    basePivot: 'Base pivot',
    basePivotTip: 'A place on the line the base turns about.',
    baseAxis: 'Base axis',
    baseAxisTip: 'The direction of that line, away from the hull. Crew shoot only at what is on this side.',
    pickBase: 'Select Base Axis',
    pickBaseTip: 'Click an edge or a round end of the base, where it turns.',
    gunPivot: 'Gun pivot',
    gunPivotTip: 'A place on the line the gun tilts about.',
    gunAxis: 'Gun axis',
    gunAxisTip: 'The direction of the line the gun tilts about. Either way along does.',
    pickGun: 'Select Gun Axis',
    pickGunTip: 'Click an edge or a round end, where the gun tilts.',
    autoAxis: 'Detect Automatically',
    autoAxisTip: 'Sets the gun axis from the barrel and the base axis again.',
    noGunAxis: "The barrel runs along the base axis, so Drydock can't tell which way the gun tilts. Use Select Gun Axis.",
    muzzle: 'Muzzle',
    muzzleTip: 'Where shots leave.',
    barrel: 'Barrel direction',
    barrelTip: 'The way shots go, as the gun is modeled.',
    pickMuzzle: 'Select Muzzle',
    pickMuzzleTip: 'Click the round end of the barrel. A click elsewhere on the shape moves the muzzle there and keeps the direction.',
    sight: 'Gunner camera',
    sightTip: "The place the gunner's view comes from. Left alone, it is at the muzzle.",
    sightMuzzle: 'At the muzzle',
    sightOwn: 'Set Position',
    sightReset: 'Move to Muzzle',
    hintBase: 'Click an edge or a round end on the base. Esc stops.',
    hintGun: 'Click an edge or a round end where the gun tilts. Esc stops.',
    hintMuzzle: 'Click the end of the barrel. Esc stops.',
    nothingThere: 'Nothing there to select. Click the base or the gun.',
    noLine: 'There is no line to turn on there. Click an edge or a round end.',
    dots: {
      basePivot: 'Drag to move where the base turns.',
      gunPivot: 'Drag to move where the gun tilts.',
      muzzle: 'Drag to move the muzzle.',
      sight: 'Drag to move the gunner camera.',
      turn: "Drag to turn the gun. The design doesn't change.",
      tilt: "Drag to tilt the gun. The design doesn't change.",
    },
    turnsTitle: 'Facing',
    unmanned: 'Unmanned',
    manned: 'Manned',
    ringLine: 'Drag the ring in the view to turn the gun and the arc to tilt it. This changes nothing in the design.',
    pose: (turn: string, tilt: string) => `Turned ${turn}°, tilted ${tilt}°.`,
    /** `way` is one of `ways`. */
    turnsTo: (way: string, seated: boolean) => `When someone ${seated ? 'sits down' : 'stands'} here, the gun turns ${way}.`,
    turnsStay: (way: string, seated: boolean) => `When someone ${seated ? 'sits down' : 'stands'} here, the gun stays pointing ${way}.`,
    turnsLittle: (way: string, seated: boolean) => `When someone ${seated ? 'sits down' : 'stands'} here, the gun turns a little and still points ${way}.`,
    /** Where a gun turns to, and where it points. */
    ways: {
      to: { forward: 'forward', aft: 'aft', port: 'to port', starboard: 'to starboard', up: 'to point up', down: 'to point down' },
      at: { forward: 'forward', aft: 'aft', port: 'to port', starboard: 'to starboard', up: 'up', down: 'down' },
    },
    nobody: 'It has no gunner screen, so nobody can sit at it yet.',
    viewUpsideDown: "The gunner sees the ship upside down. Aiming still works.",
    gunnerTitle: 'Gunner',
    placeGunner: 'Place Gunner',
    placeGunnerTip: 'Click a floor. The gunner and their screen go there.',
    placeHint: 'Click a floor inside the ship. Hide hull parts or cut the view to see in. Esc stops.',
    noPlace: 'Click a floor or another surface of the ship.',
    posture: 'Posture',
    postureTip: 'How the gunner sits or stands. The gun turns with all of them.',
    postures: { Sit: 'Sit', 'Sit Swivel 3D': 'Sit Swivel 3D', 'Sit Stationary': 'Sit Stationary', Stand: 'Stand', 'Stand Stationary': 'Stand Stationary' },
    faceScreen: 'Face the Screen',
    gunnerLine: 'On the Interior tab you can drag the gunner and turn them.',
    piecesTitle: 'Pieces',
    faces: (piece: string, n: number) => `${piece}: ${n} ${Number(n) === 1 ? 'face' : 'faces'}`,
    pieceOut: (piece: string) => `${piece}: taken out`,
    pieceNone: (piece: string) => `${piece}: none`,
    useSelected: (piece: string) => `Use Selected as ${piece}`,
    addHint: 'To change a piece, take it out or select Mesh or Hull parts along with this turret.',
    module: (name: string) => `Module: ${name}. Change it in Systems.`,
    noModule: 'No module Drydock knows. Choose one in Systems.',
    frames: (n: number, size: string) => `It stores ${n} firing and reloading ${Number(n) === 1 ? 'frame' : 'frames'} (${size}). The game never shows them on a ship.`,
    framesKept: 'You can keep them, in case a later game version shows them.',
    dropFrames: 'Remove Frames',
    dropFramesTip: 'Removes the firing and reloading frames, as one undo step.',
  },
  /** Folding gear in the view: the hinge lines and arrows of the selected gear (renderer/view/gear-view.ts). */
  gearView: {
    noHinge: 'Nothing of this gear is there to turn on. Click one of its edges or a round end.',
    dragHinge: (angle: string) => `Hinge: ${angle}\u00b0. Ctrl steps by 5\u00b0, Shift by tenths.`,
    dragSlide: (distance: string) => `Slide: ${distance}. Ctrl snaps to the grid, Shift moves finely.`,
  },
  /**
   * Add › a shape or Kit Piece… (renderer/model/add-panel.ts): the new part lands at the 3D cursor as one undo step, and
   * the panel in the right panel's tool slot changes it in place (Blender's Adjust Last Operation) until another step.
   */
  add: {
    ...ADD,
    /** The undo step: "Add Cylinder". */
    label: (name: string) => `Add ${name}`,
    /** Stands where the Add panel was, after something else was done to the ship. */
    over: 'Shape settings stay live in the Item panel. Press {key:mode.toggle} to edit points directly.',
    convertToLoft: 'Convert to Loft',
    convertToLoftTip: 'Turns this shape into editable Loft cross-sections.',
    /** A length in the Add panel at 0 or less: its row's label ("Radius", "Size"). */
    moreThanZero: (label: string) => `${label} must be more than 0.`,
    /** A capsule's height under twice its radius: twice the radius, in the window's unit ("1.00 m"). */
    atLeastTwiceRadius: (length: string) => `The height must be at least twice the radius (${length}).`,
    /** A capsule's radius over half its height: half the height, in the window's unit. */
    atMostHalfHeight: (length: string) => `The radius can be at most half the height (${length}).`,
    /** A torus tube as wide as its ring or wider: the ring radius, in the window's unit. */
    lessThanRing: (length: string) => `The tube radius must be less than the ring radius (${length}).`,
    /** A torus ring as narrow as its tube or narrower: the tube radius, in the window's unit. */
    moreThanTube: (length: string) => `The ring radius must be more than the tube radius (${length}).`,
    size: 'Size',
    sizeTip: 'How big the shape is along X, Y and Z, before it is turned to its axis.',
    radius: 'Radius',
    radiusTip: 'The radius round its axis.',
    height: 'Height',
    heightTip: 'How tall it is along its axis, end to end.',
    ringRadius: 'Ring radius',
    ringRadiusTip: 'From the middle of the ring to the middle of the tube.',
    tubeRadius: 'Tube radius',
    tubeRadiusTip: 'The radius of the tube.',
    /** Of every round shape: empty is round, which the field says. */
    sides: 'Sides',
    sidesTip: 'Leave it empty for a round shape. A number from 3 to 64 makes that many flat sides, as for a six-sided prism.',
    round: 'Round',
    axis: 'Axis',
    axisTip: 'The axis it is built along.',
    slope: 'Slope',
    slopeTip: 'The side that rises to full height.',
    slopes: { 'x+': 'X+', 'x-': 'X-', 'y+': 'Y+', 'y-': 'Y-' },
    axes: { x: 'X', y: 'Y', z: 'Z' },
    type: 'Part type',
    typeTip: "Hull parts are the ship's body and count toward its volume; Mesh parts are detail and don't.",
    hull: 'Hull',
    mesh: 'Mesh',
    // Drafts for the owner's text pass.
    look: 'Texture',
    lookTip: 'Plain is one flat color with no texture. A texture you put on it later shows as usual. The next shape starts with what you select here.',
    looks: { plain: 'Plain', texture: 'Default texture' },
    piece: 'Piece',
    pieceTip: 'The kit piece to place: the parts of the library sharing one group name.',
    group: 'Group',
    groupTip: 'The group its parts go in here. It starts as the piece\'s own name.',
    /** Kit Piece…: the picked library is over 64 MiB. */
    kitTooBig: (name: string) => `${name} is over 64 MiB, too big for a kit library.`,
    /** Kit Piece…: the picked library couldn't be read from disk. */
    kitUnreadable: (name: string, why: string) => `${name} couldn't be read. ${why}`,
    /** Kit Piece…: core couldn't read the picked library as a design. */
    kitNotDesign: (name: string, why: string) => `${name} couldn't be read as a design. ${why}`,
    /** Kit Piece…: the library has no group names, so no pieces. */
    noPieces: (name: string) => `${name} has no kit pieces. A piece is the parts sharing one group name.`,
  },
  /**
   * Edit › Copy and Paste (Ctrl+C, Ctrl+V in object mode): the selected parts go on Drydock's own clipboard, which every
   * window reads, and a paste puts them at the window's 3D cursor as one undo step.
   */
  clip: {
    /** Copy put `n` parts on the clipboard. */
    copied: (n: number) => `Copied ${n} ${Number(n) === 1 ? 'part' : 'parts'}. ${CLIP.edit} › ${CLIP.paste} puts ${Number(n) === 1 ? 'it' : 'them'} at the 3D cursor, in this design or another.`,
    /** Paste with nothing copied since Drydock started. */
    empty: 'There are no copied parts to paste. Select parts and copy them first.',
    /** The copied parts make a clip past the 64 MiB the clipboard holds. */
    tooBig: 'The selected parts come to more than 64 MiB, too much to copy at once. Copy fewer parts.',
    /** The undo step, as core names it: "Paste", or "Paste 3 parts". */
    step: (n: number) => (Number(n) === 1 ? 'Paste' : `Paste ${n} parts`),
    /** A paste of `n` parts copied from design `from`. */
    pasted: (n: number, from: string) => `Pasted ${n} ${Number(n) === 1 ? 'part' : 'parts'} from ${from} at the 3D cursor.`,
    /** The same, with core's notes on it (a texture put in another slot, ties to parts not copied cleared). */
    /** A paste core left empty (a captain's berth onto the design's hidden or locked one), with core's reason. */
    nothingPasted: (notes: string) => `Nothing was pasted: ${String(notes).replace(/\.$/, '')}.`,
    pastedWith: (n: number, from: string, notes: string) =>
      `Pasted ${n} ${Number(n) === 1 ? 'part' : 'parts'} from ${from} at the 3D cursor; ${String(notes).replace(/\.$/, '')}.`,
    /**
     * A copy in the prop library of parts other than whole props pastes plain. `prop` names the first prop only some of
     * whose parts were copied; null when every prop was whole but some parts belong to no prop.
     */
    notWholeProps: (prop: string | null) =>
      prop === null
        ? 'They pasted as plain parts, since some of the copied parts belong to no prop. Only whole props paste linked to the prop library.'
        : `They pasted as plain parts, since the copy held only some of the prop "${prop}". Copy all of its parts to paste it linked to the prop library.`,
    /** A copy in the prop library of parts none of which is in a prop pastes plain. */
    noPropsCopied: 'They pasted as plain parts, since none of the copied parts belongs to a prop. Only whole props paste linked to the prop library.',
    /** A linked paste of props copied while the library's tab had changes not saved. */
    libraryUnsaved:
      'The prop library had unsaved changes when they were copied. Save the library, or the next update sets these props back to the library as saved.',
    /** A paste of props into the prop library itself. */
    plainInLibrary: "They pasted as plain parts, since props can't be placed inside the prop library.",
  },
  /**
   * The prop library: one Props.SoH per project, whose props are placed into designs. A design keeps where its library is
   * as a path from its own folder (a ref, like ../Props.SoH).
   */
  props: {
    /**
     * What a prop costs the palette (core's placingCost), a row of Add › Prop's panel. Draft for the owner's text pass.
     */
    palette: {
      name: 'Palette',
      tip: 'What this prop does to the texture palette. Its pictures go onto shared sheets, and pictures the ship already has are used again. Repeating textures each take a slot of their own.',
      /** The row's value: slots in use after placing, and what that adds. */
      slots: (before: number, after: number) => `${after} of 15 slots${after > before ? `, ${after - before} more than now` : after < before ? `, ${before - after} fewer than now` : ', the same as now'}`,
      /** Every picture is on the ship already. */
      nothingNew: 'No new pictures',
      pictures: (n: number, had: number) => `${plural(n, 'new picture')}${had > 0 ? `, ${had} already on the ship` : ''}`,
      /** The palette's part of the memory limit; the sizes come as text, like "3.2 MB". */
      memory: (before: string, after: string) => (before === after ? `${after} of image memory, the same as now` : `${after} of image memory, ${before} now`),
      /** Against a slot for each picture. Left out at 0. */
      saved: (slots: number) => `Sharing sheets saves ${plural(slots, 'slot')}.`,
      allPacked: 'Too few slots are free, so placing it packs the whole palette. Pinned slots stay as they are.',
    },
    /** The prop library that ships with Drydock (Add › Furniture): its name in messages. */
    furnitureName: "Drydock's furniture set",
    /** Make Prop's and Update Prop's panel titles. */
    makeTitle: 'Make Prop',
    updateTitle: 'Update Prop',
    /** The panel's one row: the prop's name. */
    name: 'Name',
    nameTip: "The prop's name, as Add › Prop lists it. A change renames it in the same undo step.",
    /** The name a new prop starts with: the first "Prop N" no prop has. */
    defaultName: (n: number) => `Prop ${n}`,
    /** Object › Prop's entries in a design that isn't a prop library. */
    notLibrary: `Props are made in the project's prop library. Open it from ${PROP.file} › ${PROP.library} › ${PROP.open}.`,
    /** Make Prop with a part of a prop selected. `part` is the part's label. */
    inProp: (part: string, prop: string) =>
      `${part} belongs to the prop "${prop}". To change that prop, use ${PROP.object} › ${PROP.menu} › ${PROP.update}.`,
    /** Update Prop and Dissolve Prop with no part of a prop selected. */
    noProp: `None of the selected parts belongs to a prop. ${PROP.make} makes a new one.`,
    /** Update Prop and Dissolve Prop with parts of two or more props selected. */
    twoProps: 'The selection holds parts of two or more props. Select the parts of one prop.',
    /** Dissolve Prop with parts outside the prop selected too. `part` is the first such part's label. */
    notAllInProp: (part: string, prop: string) => `${part} isn't in the prop "${prop}". Select only that prop's parts to dissolve it.`,
    /** Open Prop Library with no project folder open in the window. */
    openNoProject: `The prop library lives in a project folder. Open one with ${PROP.file} › Open Folder first.`,
    /** Dissolve Prop's line in the status bar. */
    dissolved: (prop: string) => `The prop "${prop}" is dissolved. Its parts stay as they are.`,
    /** Making the project's library asks first. */
    createAsk: (project: string) => `Make a prop library for ${project}? Drydock adds Props.SoH to the project folder and opens it in a tab.`,
    /** The question's button that makes it. */
    create: 'Create',
    /** The project already has a library file (or its companion file) at that name: nothing is written over it. */
    createExists: (file: string) => `${file} is already in the project folder, so Drydock didn't make a new one. Open the library from File › Prop Library.`,
    /** The library's files couldn't be written. */
    createFailed: (file: string, why: string) => `Couldn't make ${file}. ${why}`,
    /** Relocate picked a library on another drive than the design: a design can only keep a path from its own folder. */
    otherDrive: (file: string) =>
      `${file} is on another drive than this design, and a design keeps its library as a path from its own folder. Move the library to this drive, or save the design beside it.`,
    /** Save As into another folder couldn't keep a library ref (the library is on another drive): Relocate fixes it. */
    notRebased: (ref: string) =>
      `The design moved to another drive than its prop library at ${ref}, so its props can't find that library from here. Relocate the library to link them again.`,
    /** A library file (or its companion) past the 64 MiB Drydock reads. */
    tooBig: (file: string) => `${file} is over 64 MiB, too big for a prop library.`,
    /** The library's companion file is a link: Drydock reads and writes companion files only as plain files. */
    companionLink: "Its companion file is a link, and Drydock reads a library's companion only as a plain file.",
    /** The library's companion file name holds a folder or a device, not a file. */
    companionNotFile: "Its companion file isn't a plain file.",
    /** Paste of a library clip into a design with no folder and no project: pasted plain. */
    plainNoFolder: "The props pasted as plain parts, not linked to the library: this design has no folder yet. Save it, or open a project folder, then paste again to link them.",
    /** Paste of a library clip into a design on another drive than the library: pasted plain. */
    plainOtherDrive: (file: string) =>
      `The props pasted as plain parts, not linked to ${file}: the library is on another drive than this design, and a design keeps its library as a path from its own folder.`,
    /** A library clip whose library's companion file couldn't be read when it was copied: pasted plain. */
    plainUnread: (file: string, why: string) => `The props pasted as plain parts, not linked to ${file}: its props couldn't be read when they were copied. ${why}`,
    /** A linked paste whose library lies outside the folders this design reads libraries from (another project). */
    pastedOutside: (ref: string) =>
      `The props are linked to the library at ${ref}, which is outside this design's project, so they won't update from it until you choose it with Relocate.`,
    /** Add › Prop's panel rows and their tooltips. */
    prop: 'Prop',
    propTip: 'The prop to place, from the project\'s prop library.',
    /** Once a prop or a piece of furniture is in the ship, on the picked room's floor or at the 3D cursor: the next click moves it. */
    clickPlace: 'Click where it goes, or press {key:tool.cancel} to leave it where it is.',
    clickNothing: 'Nothing is there to stand on.',
    link: 'Link',
    linkTip: 'Linked parts follow the library when it changes. Appended parts are plain parts, and forget the library.',
    linked: 'Linked',
    appended: 'Appended',
    room: 'Room',
    roomTip: "The room this prop's decor belongs to. It starts as the room the prop stands in. Changing it doesn't move the prop.",
    front: 'Front',
    frontTip: "The room on the door's front: its doorway, lining and decor on that side go in it.",
    back: 'Back',
    backTip: "The room behind the door: its decor on that side goes in it.",
    /** The Room rows' last choice: the parts keep the group they have in the library. */
    keepLibrary: 'Library group',
    savedRoom: (name: string) => `${name} (room)`,
    mirror: 'Mirror',
    mirrorTip: 'Places the saved room as it was saved, or with its left and right changed round.',
    asSaved: 'As saved',
    mirrored: 'Mirrored',
    /** Add › Prop's undo steps, as core names them: linked, and appended. */
    place: 'Place Prop',
    append: 'Append Prop',
    /** Make Local and Revert Overrides with no part of a placed prop selected. */
    needsPlaced: 'Select parts of a placed prop first. Add › Prop places props from the library.',
    /** Revert Overrides on placed parts with no local paint or shape, and no deleted parts to bring back. */
    noOverrides: "The selected placed parts match the library as this design last read it, so there's nothing to revert.",
    /** Revert Overrides on part of a placed prop with parts deleted from it: those come back only with the whole prop selected. */
    selectWholeToRevert: 'Parts were deleted from this placed prop. Select all of its parts, then Revert Overrides brings them back.',
    /** Duplicate Linked with parts of placed props and other parts selected. */
    mixedDuplicate:
      "Duplicate Linked can't copy placed props and other parts in one go. Select only parts of placed props, or use Duplicate for plain copies.",
    /** Duplicate Linked with only some parts of a placed prop selected: the whole prop is copied. `prop` is its name. */
    duplicatedWhole: (prop: string) => `Duplicate Linked copies whole props, so all of "${prop}" was copied, not only the selected parts.`,
    /** Add › Prop in a prop library: props don't go inside props. */
    noNesting: "Props can't be placed into the prop library itself. Open a ship design to place them.",
    /** Add › Prop with no project folder open in the window. */
    noProject: `Add › Prop places props from the project's prop library. Open a project folder with ${PROP.file} › Open Folder first.`,
    /** Add › Prop on a library with no prop to place. */
    noLibrary: 'This project has no prop library yet.',
    openButton: PROP.open,
    makeLibraryButton: 'Make Prop Library',
    openFolderButton: 'Open Folder',
    /** The prop panel in the library's own tab. */
    thisIsLibrary: 'This is the prop library. Select parts here to make a prop of them.',
    noPlaceable: `The prop library has no props to place yet. Make some in its tab with ${PROP.object} › ${PROP.menu} › ${PROP.make}.`,
    /** Add › Prop made a new, empty library: the next step, said in the status line. */
    createdNext: `The prop library is open in its own tab. Make props there with ${PROP.object} › ${PROP.menu} › ${PROP.make}, save it, then use Add › Prop again.`,
    /** Add › Prop read a library whose tab has changes not saved yet: the list is the file as saved. */
    libraryUnsaved: "The prop library's tab has changes not saved yet, so Add › Prop lists its props as last saved. Save the library to place its new props.",
    /** A prop in Add › Prop's list core can't place: its name and core's reason. */
    cantPlace: (prop: string, why: string) => `The prop "${prop}" can't be placed: ${String(why).replace(/\.$/, '')}.`,
    /** The undo step that brings placed props up to their library, as core names it. */
    updateStep: 'Update Props',
    /** A library change waits for a move, or edit mode on a placed prop it changes, to end before it updates the props. */
    updateWaits: "The prop library changed. Its props here update once you finish the move or leave edit mode.",
    /** After an update: the design's file holds the old parts until it is saved. */
    saveToKeep: 'Save the design to put the updated props in its .SoH file for the game.',
    /** Reload Library found every placed prop matching its library. */
    reloadCurrent: 'The placed props match their library, so there was nothing to update.',
    /** The file at a library ref is another library, or no library at all: the props keep their last known parts. */
    otherLibrary: (ref: string) =>
      `The file at ${ref} isn't the prop library this design's props came from, so they keep their last known parts. Use ${PROP.file} › ${PROP.library} › ${PROP.relocate} to choose the library they came from.`,
    /** Relocate picked a design that isn't a prop library. */
    relocateNotLibrary: "The file you chose isn't a prop library. Choose the library the props came from.",
    /** Relocate with more than one library not found: the first is relocated. `refs` are their paths, the first first. */
    relocateSeveral: (refs: readonly string[]) =>
      `This design can't find ${refs.length} prop libraries: ${refs.join(', ')}. Relocate chooses a file for the first one, ${refs[0] ?? ''}.`,
    /** Reload Library with no placed props in the design. */
    reloadNeedsPlaced: 'This design has no placed props to reload. Add › Prop places props from the library.',
    /** Relocate Library with every library found. */
    nothingToRelocate: "Every prop library this design uses was found, so there's nothing to relocate.",
    /** Why a library couldn't be read (LibraryRead's reasons), said in the status line. `ref` is the library's path from the design's folder. */
    why: {
      noProject: 'This design has no folder for a prop library yet. Save it, or open a project folder with File › Open Folder.',
      none: 'This project has no prop library yet. File › Prop Library makes one.',
      missing: (ref: string) => `The prop library at ${ref} isn't there. Its props keep their last known parts; Relocate finds the library where it went.`,
      outside: (ref: string) =>
        `The prop library at ${ref} is outside the project and this design's folder, so Drydock doesn't read it. Relocate it to choose the file yourself.`,
      notLibrary: (ref: string) => `${ref} is a design, but not a prop library.`,
      otherDrive: (file: string) =>
        `The project's ${file} is on another drive than this design, and a design keeps its library as a path from its own folder. Save the design on the project's drive to place props from it.`,
      unreadable: (ref: string, why: string) => `The prop library at ${ref} couldn't be read. ${why}`,
    },
  },
  /** Edit › Undo History, as Blender's: the steps to jump back or on to (renderer/view/history-list.ts). */
  history: {
    title: 'Undo History',
    /** The first entry: the design before the first step undo can take back. */
    original: 'Original',
    /** A step Claude made, by its undo label. */
    byClaude: (label: string) => `${label} (Claude)`,
    /** The list opened on a design with no step to undo or redo. */
    empty: 'There are no steps to undo or redo yet.',
    /** A move, turn, resize or extrude was running when an entry was chosen. */
    busy: 'Finish or cancel the move first, then choose a step.',
    /** A step came (Claude's, or another by hand) after the list opened, so its places are out of date. */
    outOfDate: 'The history changed after the list opened, so nothing was undone or redone. Open it again.',
    /** A step came while the jump ran: it stopped where it was, partway there. */
    stopped: 'The history changed during the jump, so it stopped partway. Open the list again to go on.',
    /** The design's worker restarted or another design was opened. */
    lost: "The undo history couldn't be read. Try again.",
  },
  /** Edit › Repeat Last (Shift+R), as Blender's (renderer/actions/repeat.ts). */
  repeat: {
    /** Nothing repeatable has run in this window yet. */
    nothing: "There's nothing to repeat yet.",
    /** The last action (`what`, its label) or move works in the other mode: object mode's parts or edit mode's pick. */
    otherMode: (what: string) => `${what} works in the other mode, so it can't be repeated here.`,
    /** In edit mode with a move, turn or resize of parts last: only those of whole parts repeat, in object mode. */
    partsOnly: 'Repeat Last repeats moves, turns and resizes of whole parts, in object mode only. Those in edit mode are not repeated yet.',
    /** The last move, turn or resize can't be repeated: none of the selected parts can be moved. */
    cantMove: "None of the selected parts can be moved in Drydock yet, so there's nothing to repeat on.",
  },
  /**
   * Object › Join (Ctrl+J): the selected Hull and Mesh parts' faces go into the active part, as one undo step
   * (renderer/model/join-separate.ts). The page refuses before core is asked; core's notes follow a join.
   */
  join: {
    /** Fewer than two parts selected. */
    needsTwo: 'Select two or more parts to join.',
    /** No active part to join into. */
    needsActive: 'Join needs an active part to take the others: select that part last.',
    /** A part of the selection isn't a Hull or Mesh part (`label`, partLabel's words). */
    notHullOrMesh: (label: string) => `${label} can't be joined: only Hull and Mesh parts can.`,
    /** A part of the selection is a linked duplicate. */
    linked: (label: string) => `${label} is a linked duplicate. Unlink it before joining.`,
    /** A part of the selection has live symmetry on. */
    symmetry: (label: string) => `${label} has live symmetry on. Turn Symmetry off on it before joining.`,
    /** The undo step, as core names it. */
    step: 'Join',
    /** `n` parts joined into one. */
    joined: (n: number) => `Joined ${n} parts into the active one.`,
    /** The same, with core's notes on it (the hull volume, walking). */
    joinedWith: (n: number, notes: string) => `Joined ${n} parts into the active one; ${String(notes).replace(/\.$/, '')}.`,
  },
  /**
   * Object › Separate by Loose Parts and Mesh › Separate… (P): faces move to new parts, as one undo step
   * (renderer/model/join-separate.ts).
   */
  separate: {
    /** P's menu: its title and entries, as Blender's. */
    title: 'Separate',
    selection: 'Selection',
    loose: 'By Loose Parts',
    /** The undo step, as core names it. */
    step: 'Separate',
    /** `n` new parts made. */
    made: (n: number) => `Made ${n} new ${Number(n) === 1 ? 'part' : 'parts'}.`,
    /** The same, with core's notes on it (the hull volume). */
    madeWith: (n: number, notes: string) => `Made ${n} new ${Number(n) === 1 ? 'part' : 'parts'}; ${String(notes).replace(/\.$/, '')}.`,
    /** Core made no part (each part is one piece), with its reason. */
    none: (notes: string) => `Nothing was separated: ${String(notes).replace(/\.$/, '')}.`,
  },
  /**
   * Mesh › Extrude (E) on picked edges or faces: what grows out of them follows the pointer as G moves, faces straight out,
   * and a click or Enter makes one undo step (renderer/model/edge-extrude.ts).
   */
  extrude: {
    /** The undo step, as core names it. */
    step: 'Extrude',
    /** Points mode: no edge runs between the picked points (two opposite corners of a face, say). */
    noEdge: 'No edge runs between the selected points. Select both ends of an edge to extrude it.',
    /** `n` edges grew a strip. */
    made: (n: number) => `Extruded ${n} ${Number(n) === 1 ? 'edge' : 'edges'}.`,
    /** `n` faces went out, with new sides behind them. */
    madeFaces: (n: number) => `Extruded ${n} ${Number(n) === 1 ? 'face' : 'faces'}.`,
    /** The same, where an edge had faces on both sides: its new face is a fin, seen from one side only in the game. */
    madeFin: (n: number) =>
      `Extruded ${n} ${Number(n) === 1 ? 'edge' : 'edges'}. The new face is a fin: the game shows it from one side only, so give it a back face or use Shell.`,
    /** The part was changed while E ran, by Claude say. */
    changed: 'The part has changed. Nothing was extruded.',
  },
  /**
   * File › Import… (renderer/model/import-panel.ts): an OBJ, glTF or STL file, previewed in the tool slot with the file's
   * origin on the 3D cursor; Apply makes one undo step.
   */
  importer: {
    /** The picked file is past the 64 MiB an import reads; `size` in bytes. */
    tooBig: (size: number) => `The file is ${(Math.ceil(Number(size) / (1024 * 1024) * 10) / 10).toFixed(1)} MiB, and an import reads at most 64 MiB.`,
    /** The picked file's ending isn't one the import reads. */
    notModel: (name: string) => `${name} isn't a model file Drydock imports. It reads .obj, .gltf, .glb and .stl files.`,
    /** The picked file couldn't be read from disk. */
    unreadable: (name: string, why: string) => `${name} couldn't be read. ${why}`,
    /** The worker no longer holds the file (it restarted, or the panel closed). */
    lost: 'The file is no longer loaded. Import it again.',
    unit: 'Unit',
    unitTip: "The length one unit in the file stands for. Most tools write meters; check the size below.",
    units: { m: 'Meters', cm: 'Centimeters', mm: 'Millimeters', ft: 'Feet', in: 'Inches' },
    upAxis: 'Up axis',
    upAxisTip: "The file's up direction. glTF and most OBJ files are Y up; STL files are usually Z up.",
    axes: { y: 'Y', z: 'Z' },
    type: 'Part type',
    typeTip: "Hull parts are the ship's body and count toward its volume; Mesh parts are detail and don't.",
    hull: 'Hull',
    mesh: 'Mesh',
    winding: 'Winding',
    windingTip: 'Which way the faces face. The game shows only the front of a face.',
    orient: {
      keep: 'Majority',
      outward: 'Outward',
      file: 'Unchanged',
    },
    orientTips: {
      keep: 'Each piece keeps the way most of its faces face; faces turned the other way are turned to match.',
      outward: 'Closed pieces face out, and a piece inside another faces in.',
      file: 'No face is turned.',
    },
    split: 'Separate loose parts',
    splitTip: 'Makes a part of each piece that shares no corner with another, in place of one part.',
    /** The heading over what the import makes. */
    makes: 'Result',
    /** Faces on hulls, drafts for the owner's text pass. Under the counts, where the file's polygons make faces. */
    faces: (faces: number) => (faces === 1 ? 'That is 1 face, kept whole as the file has it.' : `Those are ${faces.toLocaleString('en-US')} faces, each kept whole as the file has it.`),
    /** Polygons of the file that aren't flat, so they can't each be one face. */
    bent: (n: number) => (n === 1 ? "1 polygon in the file isn't flat, so it is split." : `${n.toLocaleString('en-US')} polygons in the file aren't flat, so they are split.`),
    /** For STL and glTF files. */
    trianglesOnly: 'This file has triangles only. After the import, Object › Join Flat Faces makes faces of the flat areas.',
    /** The preview's box, width (x) by length (y) by height (z). */
    size: (w: string, l: string, h: string, unit: string) => `Size ${w} × ${l} × ${h} ${unit}`,
    /** The report's counts: triangles, parts and the faces the import turned. */
    report: (triangles: number, parts: number, turned: number) =>
      `${triangles.toLocaleString('en-US')} ${triangles === 1 ? 'triangle' : 'triangles'} in ${parts.toLocaleString('en-US')} ${parts === 1 ? 'part' : 'parts'}, ${turned.toLocaleString('en-US')} ${turned === 1 ? 'face' : 'faces'} turned.`,
    /** The memory the import adds and what is left of the game's limit after. */
    memory: (added: string, left: string) => `Adds ${added} of memory, leaving ${left} of the limit.`,
    /** The memory the import adds when it goes past the game's limit, and by how much. */
    memoryOver: (added: string, over: string) => `Adds ${added} of memory, ${over} past the limit.`,
    /** A memory figure in bytes, as the game counts them against its 120,000,000-byte limit: "1.2 MB". */
    bytes: (n: number) => `${(Number(n) / 1_000_000).toFixed(1)} MB`,
    /** The undo step, in core's own words for each part type. */
    step: { hull: 'Import hull', mesh: 'Import mesh' },
    /** Shown in place of the figures while the first report is on its way. */
    reading: 'Reading the file',
  },
  /** File › Export…: parts written to an OBJ or GLB file for other 3D tools (Model workspace, tool options). */
  exporter: {
    /** The panel's title. */
    title: 'Export',
    parts: 'Parts',
    partsTip: 'Which parts go in the file. Hidden parts and parts outside local view are left out.',
    selected: 'Selected',
    selectedTip: 'The selected parts.',
    whole: 'Whole design',
    wholeTip: 'Every Hull and Mesh part shown.',
    format: 'Format',
    formatTip: 'OBJ is plain text almost every 3D tool reads, and it keeps faces whole. GLB is glTF in one file, with triangles only.',
    /** Faces on hulls, drafts for the owner's text pass. With GLB chosen. */
    glbTriangles: 'GLB holds triangles only, so faces are not kept. To keep them, choose OBJ.',
    /** With OBJ chosen: faces with holes, which OBJ can't write. */
    holes: (faces: number) =>
      faces === 1
        ? "1 face has a hole, which OBJ can't write, so it goes out as several polygons. After an import, Join Faces makes it whole again."
        : `${faces.toLocaleString('en-US')} faces have holes, which OBJ can't write, so each goes out as several polygons. After an import, Join Faces makes each whole again.`,
    /** Faces cut because they bend or their picture runs unevenly. */
    uneven: (faces: number) =>
      faces === 1
        ? '1 face goes out in pieces, because it bends or its texture runs unevenly.'
        : `${faces.toLocaleString('en-US')} faces go out in pieces, because they bend or their texture runs unevenly.`,
    /** Parts too large to look for faces in. */
    tooLarge: (parts: number) =>
      parts === 1 ? '1 part is too large to look for faces in, so it goes out as triangles.' : `${parts.toLocaleString('en-US')} parts are too large to look for faces in, so they go out as triangles.`,
    formats: { obj: 'OBJ', glb: 'GLB' },
    unit: 'Unit',
    unitTip: 'The length one unit in the file stands for. Most tools work in meters.',
    upAxis: 'Up axis',
    upAxisTip: 'The up direction the file is written with. glTF is Y up, and so are most OBJ files.',
    /** Under the rows: what the file holds, and how its materials are named. */
    holds: (parts: number) => `${parts.toLocaleString('en-US')} ${parts === 1 ? 'part' : 'parts'}. Each palette slot used becomes a material named after it.`,
    /** Selected is chosen with no part selected. */
    nothingSelected: 'Select the parts to export, or choose Whole design.',
    /** Whole design with no Hull or Mesh part shown. */
    nothingShown: 'No Hull or Mesh part is shown to export.',
    export: 'Export',
    exportTip: 'Asks where to save the file, then writes it.',
    /** The file was written; `name` is its file name. */
    saved: (name: string) => `Exported ${name}.`,
    /** The file couldn't be written; `why` is the system's words. */
    failed: (name: string, why: string) => `${name} couldn't be written. ${why}`,
    /** The page asked main to write something that isn't an OBJ or GLB file. */
    notModel: "Only .obj and .glb files are exported.",
    /** The save window gave a name without the ending, and the file with it is already there: nothing is written. */
    exists: (name: string) => `${name} is already there, so nothing was written. To replace it, export again and choose it in the save window.`,
  },
  /** View › Save View as Image: the view written to a PNG file. */
  viewImage: {
    /** The view can't be drawn: WebGL didn't start, or the view has no size. */
    cantDraw: "The view can't be drawn now, so there is nothing to save.",
    /** The drawn view couldn't be turned into a PNG. */
    notEncoded: "The view couldn't be turned into an image.",
    /** Main didn't answer the save. */
    notSaved: "The image couldn't be saved.",
    /** The file was written; `name` is its file name. */
    saved: (name: string) => `Saved ${name}.`,
    /** The page asked main to write something that isn't a PNG file. */
    notPng: 'Only .png files are saved here.',
    /** The save window gave a name without the ending, and the file with it is already there: nothing is written. */
    exists: (name: string) => `${name} is already there, so nothing was written. To replace it, save again and choose it in the save window.`,
  },
  /** Loft on the shelf and in the menus. What it opens has its words under model.form. */
  loft: {
    tool: 'Loft',
    /** Why taking a cross-section out in the view can't run: no form is new there. */
    notOpen: 'Start a form with Loft first.',
    tip: 'Loft. Draws a hull form from sections, which stay open to change ({key:add.menu} in object mode).',
  },
  /** Each hull tool's name: its shelf button, menus and undo step. */
  hullTools: {
    subdivideParts: 'Subdivide',
    slicePart: 'Slice',
    cutPart: 'Cut',
    addPlates: 'Plates',
    loopCut: 'Loop cut',
    pushPull: 'Push-pull',
    inset: 'Inset',
    bevelEdges: 'Bevel',
    knifeCut: 'Knife',
    bridge: 'Bridge',
    decimateParts: 'Decimate',
    shellPart: 'Shell',
    deformPart: 'Deform',
    arrayPart: 'Array',
    symmetrizePart: 'Symmetrize',
    filletParts: 'Fillet',
    conformToSurface: 'Conform to surface',
    smoothParts: 'Smooth by angle',
  } satisfies Record<HullToolOp, string>,
  /** The hull tools' options panel, made from the edit's schema (look brief §5.6). */
  toolPanel: {
    /** The panel closed after a step on the design (an undo, or Claude's edit): a part it edits is gone. */
    /** A row the edit must have is empty; `row` is its name in the panel (wave 5, P6). */
    emptyRow: (row: string) => `Nothing is set for ${row} yet.`,
    partGone: 'The tool closed: the part it was editing is gone.',
    /** The same, when a part it edits was hidden or locked (by hand, by Claude or by an undo). */
    partHidden: 'The tool closed: the part it was editing was hidden or locked.',
    /** The same, when the faces its rows named changed and can't be found again. */
    pickLost: "The tool closed: the part changed, so the faces it was set to couldn't be found again.",
    /** Inset's status line when a press lands too near the middle of the faces to drag the width from. */
    insetNearMiddle: 'Press farther from the middle of the faces to drag the width, or type it in the panel.',
    /** Each tool's tooltip on the shelf and in the menus, after its name. */
    tips: {
      subdivideParts: 'Splits every face of the selected Hull or Mesh parts into four-sided faces, rounding the shape off or keeping it as it is. Each level makes about four times the triangles.',
      slicePart: 'Cuts a Hull or Mesh part along a plane. It takes off one side and closes the cut, or takes off neither and only draws an edge there, for a panel line or a chine.',
      cutPart: 'Cuts a Hull or Mesh part with another part or a shape: a pocket, a hole through it, subtract, only what lies inside both, or the two joined.',
      addPlates: "Adds raised plates or blocks on a Hull or Mesh part's skin where you click it, in a new Hull part.",
      loopCut: 'Cuts new loops around a ring of four-sided faces, across the edge you click. Turn the wheel over the edge for more loops, or drag along it to slide one.',
      pushPull: 'Pushes or pulls the selected faces straight in or out, growing walls from their edge. Drag the arrow to set the distance.',
      inset: 'Grows a border inward from the edge of the selected faces, on the surface they already make. Drag the white dot to set the width.',
      bevelEdges: 'Rounds or chamfers the selected edges, or every edge sharper than an angle. Drag the white dot to set the width.',
      knifeCut: 'Cuts lines you click into the faces of a Hull or Mesh part. The shape stays as it is; a closed outline on a flat face becomes a face of its own, ready to push or pull.',
      bridge: 'Joins two sets of faces, or two openings, with a tube. End B can be on a second part, which then joins this one.',
      decimateParts: 'Takes triangles out of the selected Hull or Mesh parts while keeping their shape. No point moves; flat areas give theirs up first.',
      shellPart: 'Gives an open surface an even thickness: a copy of its faces behind them, joined around each open edge.',
      deformPart: 'Tapers, twists or bends a Hull or Mesh part over a stretch along an axis. Drag the two marks on the axis to set where it starts and ends.',
      arrayPart: 'Copies a part along a line or around an axis, as new parts or as more faces in the same part.',
      symmetrizePart: 'Rebuilds a Hull or Mesh part from one half and its mirror image, or mirrors it into a new part on the other side.',
      filletParts: 'Rounds the join where two Hull or Mesh parts meet. The active part keeps the result, and the other is deleted.',
      conformToSurface: 'Wraps a Hull or Mesh part, or its selected faces, onto the surface of another part.',
      smoothParts: 'Shades the selected Hull or Mesh parts so round shapes look round: an edge that bends by the crease angle or less looks smooth, a sharper one stays sharp.',
    } satisfies Record<HullToolOp, string>,
    /** A line a tool's panel always shows: what its edit changes and what it doesn't keep. */
    notes: {
      smoothParts: 'Only the shading changes. It replaces your Shade Flat and Mark Sharp; panel lines keep their own shading.',
    },
    /** What the status bar says while a tool is open: what to do in the view. */
    hints: {
      slicePart: 'Draw a line across the part; it comes out straight if it nearly is, and Ctrl leaves it as drawn. Then drag the arrow to move the plane and the rings to tilt it.',
      cutPart: 'Select the cutter, then Shift+click the part to cut. With one part selected, the gizmo places a shape to cut with.',
      addPlates: 'Click the part to add a plate there.',
      loopCut: 'Hover an edge to see the loop and turn the wheel for more loops. A click chooses the loop, and Apply cuts it. Drag along the edge to slide one loop and cut it where you let go.',
      pushPull: 'Drag the arrow to pull the faces out or push them in, and let go to keep it; Shift for fine steps, Ctrl for even ones. Or type an exact distance and press Enter.',
      inset: 'Drag the white dot inward to widen the border, and let go to keep it; Shift for fine steps, Ctrl for even ones. Or type an exact width and press Enter.',
      bevelEdges: 'Drag the white dot away from the edge to widen the bevel, and let go to keep it; Shift for fine steps, Ctrl for even ones. Or type an exact width and press Enter.',
      knifeCut: 'Click points, edges or faces to draw the cut, then Apply cuts it in. Drag a point you placed to move it, and click the first one to close an outline. Shift takes the middle of an edge, Ctrl stops snapping.',
      bridge: 'Select faces or an open edge in edit mode, then press Use Selection on End A or End B.',
      deformPart: 'Drag the marks on the axis to set where the change starts and where it is full; the ring turns the axis.',
      arrayPart: 'Drag the arrow to set where the next copy goes, or choose Radial to copy around an axis.',
      filletParts: 'Select the part to join, then Shift+click the part to keep; it takes the result.',
      conformToSurface: 'Drag up or down to adjust surface offset, or pick a target surface in the panel.',
    } satisfies Partial<Record<HullToolOp, string>>,
    /** Slice's plane row: draw the plane as a line across the view. */
    drawLine: 'Draw Line',
    drawLineTip: 'Drag across the view to set the plane: it runs along the line you draw, straight into the screen.',
    /** Cut's cutter row: another part, or a shape made here. */
    cutter: { part: 'Part', shape: 'Shape' },
    /** A section row, named for what it shapes, and its shapes as the loft's. */
    section: { cutter: 'Cutter shape', plate: 'Plate shape' },
    ellipse: 'Ellipse',
    roundedBox: 'Rounded box',
    width: 'Width',
    height: 'Height',
    radius: 'Corner radius',
    /** Where a cutter's shape or a plate sits: its center ('0, 0, 1.52 m'). */
    frame: 'Center',
    depth: 'Depth',
    /** A plate's own rows. */
    plate: (n: number) => `Plate ${Number(n)}`,
    lift: 'Lift',
    sink: 'Sink',
    kind: 'Kind',
    kinds: { plate: 'Plate', block: 'Block' },
    chamfer: 'Chamfer',
    removeTip: 'Takes this plate away.',
    /** What the status bar says of a bevel once it is made: the first few `places` ("at (1.2, 0, 3.05) m"), `more` for the rest, and the least `width` there ("4.7 cm"). */
    bevel: {
      /** With no room for a bevel. */
      sharp: (places: readonly string[], more: number) => `Edges left sharp: ${places.join(', ')}${Number(more) ? ` and ${Number(more)} more` : ''}.`,
      /** Nowhere as wide as asked for. */
      narrower: (width: string, places: readonly string[], more: number) => `Narrower edges, down to ${width}: ${places.join(', ')}${Number(more) ? ` and ${Number(more)} more` : ''}.`,
      /** Tight spots on edges that are as wide as asked for elsewhere. */
      spots: (width: string, places: readonly string[], more: number) => `Narrower spots, down to ${width}: ${places.join(', ')}${Number(more) ? ` and ${Number(more)} more` : ''}.`,
      /** Corners with no room for a round one. */
      flat: (places: readonly string[], more: number) => `Corners closed flat: ${places.join(', ')}${Number(more) ? ` and ${Number(more)} more` : ''}.`,
      fewer: (places: readonly string[], more: number) => `Edges in fewer segments: ${places.join(', ')}${Number(more) ? ` and ${Number(more)} more` : ''}.`,
    },
    /** Bevel with no edge picked. */
    pickEdges: 'Select the edges to bevel in the view.',
    /** The closed group holding the options a tool can do without. */
    moreOptions: 'More options',
    /** Field names that read badly as labelOf makes them, by op and path. */
    labels: {
      'subdivideParts.ids': 'Parts',
      'knifeCut.cut': 'Lines',
      'symmetrizePart.sym': 'Plane',
      'subdivideParts.opts.creaseDeg': 'Crease angle',
      'subdivideParts.opts.creases': 'Sharp edges',
      'bevelEdges.edges.sharperThanDeg': 'Minimum angle',
      'bevelEdges.edges.within.0': 'Low corner',
      'bevelEdges.edges.within.1': 'High corner',
      'deformPart.deform.taper.scale.0': 'Scale 1',
      'deformPart.deform.taper.scale.1': 'Scale 2',
      'cutPart.opts.mergeFlat#0': 'Within 0.3°',
      'cutPart.opts.mergeFlat#1': 'Custom angle',
      'pushPull.opts.direction#0': 'Normals',
      'pushPull.opts.direction#1': 'Fixed direction',
      'symmetrizePart.sym.twin#0': 'Existing part',
      'symmetrizePart.sym.twin#1': 'New part',
      'deformPart.deform.taper.scale#0': 'Even',
      'deformPart.deform.taper.scale#1': 'Per axis',
      // labelOf's bare abbreviations: a part's id, Max, A and B, U, the face attributes' texIndex
      'slicePart.id': 'Part',
      'cutPart.id': 'Part',
      'loopCut.id': 'Part',
      'knifeCut.id': 'Part',
      'pushPull.id': 'Part',
      'inset.id': 'Part',
      'bevelEdges.id': 'Part',
      'symmetrizePart.id': 'Part',
      'arrayPart.id': 'Part',
      'bridge.id': 'Part',
      'deformPart.id': 'Part',
      'shellPart.id': 'Part',
      'deleteElements.id': 'Part',
      'decimateParts.ids': 'Parts',
      'smoothParts.ids': 'Parts',
      'smoothParts.opts.keepFlat': 'Keep flat faces',
      'filletParts.a': 'First part',
      'filletParts.b': 'Second part',
      'cutPart.opts.mergeFlat.maxDeg': 'Angle',
      'slicePart.opts.within.u': 'U direction',
      'slicePart.opts.within.halfU': 'Half width',
      'slicePart.opts.within.halfV': 'Half height',
      'slicePart.opts.capAttributes.texIndex': 'Palette slot',
      'cutPart.opts.faceAttributes.texIndex': 'Palette slot',
      'addPlates.opts.faceAttributes.texIndex': 'Palette slot',
      'bridge.opts.faceAttributes.texIndex': 'Palette slot',
      'loopCut.opts.count': 'Loops',
      'loopCut.opts.at': 'Position on edge',
      'pushPull.region': 'Faces',
      'inset.region': 'Faces',
      'decimateParts.opts.target#1': 'Ratio',
      'decimateParts.opts.target#2': 'Maximum error',
      'decimateParts.opts.target.ratio': 'Ratio',
      'decimateParts.opts.target.maxErrorFt': 'Maximum error',
      'decimateParts.opts.maxErrorFt': 'Error limit',
      'decimateParts.opts.creaseDeg': 'Crease angle',
      'decimateParts.opts.locked': 'Locked points',
      'arrayPart.spec': 'Copies',
      'arrayPart.spec.radial.sweepDeg': 'Arc',
      'deformPart.deform': 'Kind',
      'deformPart.deform.bend.toward': 'Bend direction',
      'arrayPart.opts': 'Copy placement',
      'filletParts.opts.paint': 'Paint source',
      'filletParts.opts.radius#0': 'Fixed',
      'filletParts.opts.radius#1': 'Largest',
      'subdivideParts.opts.creases.weight': 'Crease weight',
      'conformToSurface.part': 'Part',
      'conformToSurface.target': 'Target surface',
      'conformToSurface.opts.faces': 'Faces',
      'conformToSurface.opts.offset': 'Surface offset',
      'conformToSurface.opts.thickness': 'Thickness',
      'conformToSurface.opts.direction': 'Projection direction',
      'conformToSurface.opts.maxDistance': 'Distance limit',
    } as Readonly<Record<string, string>>,
    creaseWeight: 'Crease weight',
    creaseWeightTip: 'From 0 (smooth) to 1 (sharp).',
    conformDirection: {
      nearest: 'Nearest',
      down: 'Down',
      up: 'Up',
      custom: 'Custom',
    },
    /** A choice between forms with no better name: the field's label and the form's number. */
    formNumber: (label: string, n: number) => `${label} ${Number(n)}`,
    /** A true-or-false form. */
    formOn: 'On',
    /** A field left as the tool's default, in its empty field or dropdown. */
    unset: 'Default',
    /** The fixed parts of a list's rows, when the schema names none. */
    item: (n: number) => ['First', 'Second', 'Third', 'Fourth'][Number(n) - 1] ?? `Item ${Number(n)}`,
    // ---- H: the handles in the view (view/pull-arrow.ts, view/plane-gizmo.ts, model/knife-tool.ts) and what stands for them in the panel
    handles: {
      /** At the pointer over the arrow out of picked faces, and over it where it points at the eye and stands upright. */
      pull: 'Drag to pull the faces out or push them in',
      pullUp: 'Drag up to pull the faces out, down to push them in',
      insetDot: 'Drag to set the width',
      bevelDot: 'Drag to set the width',
      /** In the panel once a drag was let go: its options now change the step it made. */
      made: 'Done, as one undo step. What you set here still changes it, until you do something else.',
      done: 'Close',
      doneTip: 'Closes these options. What you made stays.',
      /** Slice, without More options: how the plane stands, its place along its arrow and its two angles. */
      plane: 'Plane',
      planeTip: 'Sets the plane straight. Its arrow moves it, and its two rings tilt it.',
      across: 'Across',
      acrossTip: 'Stands the plane square to the length of the ship.',
      along: 'Along',
      alongTip: 'Stands the plane upright along the ship.',
      level: 'Level',
      levelTip: 'Lays the plane level.',
      place: 'Position',
      placeTip: 'How far the plane is along its arrow from the middle of the part.',
      tilt: 'Tilt',
      turn: 'Turn',
      /** The same two of a level plane. */
      foreTilt: 'Fore Tilt',
      sideTilt: 'Side Tilt',
      angleTip: 'In degrees, 0 is straight. The two rings in the view do the same.',
      /** Which side of the plane goes. */
      takeOff: 'Remove',
      takeOffTip: 'Which side of the plane goes. It is shaded in the view.',
      sides: { this: 'This Side', other: 'Other Side', neither: 'Neither' },
      sidesTip: { this: 'Takes off the side that the arrow points to.', other: 'Takes off the side behind the arrow.', neither: 'Takes nothing off, and only draws an edge along the plane.' },
      /** Beside the pointer while a ring turns: '12.5°'. */
      angle: (deg: string) => `${deg}°`,
      /** The status bar while the pointer is on a placed point of the knife, while one is dragged, and over the first one when a click closes the outline. */
      knifePoint: 'Drag the point to move it.',
      knifeMoves: 'Let go where the point is to be. {key:tool.cancel} puts it back.',
      knifeCloses: 'Click to close the outline.',
      knifeClosed: 'The outline is closed. {key:knife.cut} cuts it in, and its points can still be dragged. {key:edit.undo} opens it again.',
      /** The knife's line at the pointer takes a length and an angle. */
      knifeTypes: 'Type a length, Tab, and an angle for an exact line.',
    },
    pick: 'Select in View',
    /** A bridge end's button: it takes the pick as it is now, once. */
    setFromPick: 'Use Selection',
    setFromPickTip: "Fills this end from the faces or the open edge selected in edit mode now. Selected on another part, End B joins that part to this one.",
    /** A bridge end picked on another part than the one bridged: '6 faces on Hull #2'. */
    pickedOn: (what: string, part: string) => `${what} on ${part}`,
    pickTip: 'Fills this row from what is selected in the view, and keeps following the selection until you click it again.',
    clearTip: 'Empties this row.',
    nothingPicked: 'Nothing selected',
    parts: (n: number) => `${Number(n)} parts`,
    /** What a picked row holds, in words: '12 faces', '1 edge', '1 open edge'. */
    picked: (n: number, what: 'face' | 'edge' | 'open edge') => `${Number(n)} ${what}${Number(n) === 1 ? '' : 's'}`,
    /** Why the selection can't fill a picked row, under the row. */
    pickRefused: {
      noEdit: (what: 'faces' | 'edges') => `Open edit mode ({key:mode.toggle}) to select ${what}.`,
      none: (what: 'face' | 'edge') => `No ${what} is selected.`,
      /** An edge row takes exactly one edge. */
      one: (n: number) => (Number(n) === 0 ? 'No edge is selected; select one.' : `${Number(n)} edges are selected; select one.`),
      bridgeNone: 'Select faces, or one open edge.',
      bridgeMany: (n: number) => `${Number(n)} edges are selected; select one open edge.`,
      bridgeShut: 'This edge has faces on both sides; select an open edge.',
      noPart: 'Select a Hull or Mesh part.',
      noCutter: 'Select a second Hull or Mesh part to cut with.',
      cutters: (n: number) => `${Number(n)} other parts are selected; keep one to cut with.`,
      cutterIsCut: "That's the part being cut; select another to cut with.",
      noSecond: 'Select a second Hull or Mesh part where it joins the first.',
      seconds: (n: number) => `${Number(n)} other parts are selected; keep the one that joins the first.`,
      secondIsFirst: "That's the first part; select the part it joins.",
      noTarget: 'Select a target Hull or Mesh surface to conform onto.',
      targets: (n: number) => `${Number(n)} other parts are selected; keep one target surface.`,
      targetIsPart: "That's the part being conformed; select another part as the target surface.",
    },
    /** An axis row turned off the world axes: the way it runs ('0.71, 0, 0.71'). */
    axisAlong: (dir: string) => `Along ${dir}`,
    /** A plane row: the point it passes through, in the panel's units ('0, 2.5, 1 m'). */
    planeAt: (point: string) => `Through ${point}`,
    points: (n: number) => (Number(n) === 1 ? '1 point' : `${Number(n)} points`),
    /** A picked row the panel can't fill by hand yet; Claude can. */
    notByHand: 'Set by Claude',
    /** The footer while the preview is out of date for more than 150 ms. */
    updating: 'Updating preview',
    noPreview: 'No preview',
    /** The preview request itself failed (the document worker gone, say), not a refusal. */
    previewFailed: 'Preview failed; change a field to try again',
    /** The footer with a preview: the design's triangles after (grouped, '12 480') and the change from now ('+2 300'), when known. */
    preview: (triangles: string, change: string) => `Preview: ${triangles} triangles${change ? ` (${change})` : ''}`,
    /** The button in a refusal that sets the value it names: 'Use 0.25 m', 'Use 48'. */
    use: (value: string) => `Use ${value}`,
    useTip: 'Sets this value and shows the preview again.',
    /** A typed value outside the field's own limits, or not a number. */
    atLeast: (v: string) => `Use a value of ${v} or more.`,
    atMost: (v: string) => `Use a value of ${v} or less.`,
    whole: 'Use a whole number.',
    notANumber: (typed: string) => `"${typed}" isn't a number.`,
    apply: 'Apply',
    applyTip: 'Makes the change shown in the preview, as one undo step.',
    applyWait: 'Apply waits for a preview of these options.',
    cancel: 'Cancel',
    cancelTip: 'Closes the tool and leaves the design as it was.',
    /** The picked part has live symmetry on, and this tool's edit isn't one live symmetry follows. */
    notMirrored: "Live symmetry doesn't apply to this tool; the other half stays as it is.",
  },
  /** The View's own warnings. */
  view: {
    libraryTexturesMissing: "Some library textures couldn't be read from Drydock's files, so their faces show flat colors.",
    /** A screen's, station's, name's or icon part's picture couldn't be made: core's plain panel shows instead. Draft for the owner's text pass. */
    ownPicturesMissing: "Some part pictures couldn't be read from Drydock's files, so those parts show plain panels.",
    /**
     * A Sketch part's image isn't drawn; its faces show their colors. `file` is the image as the design names it, the home
     * folder shown as ~ and a long path cut. Drafts for the owner's text pass.
     */
    sketchNotShown: (file: string, why: 'refused' | 'missing' | 'tooLarge' | 'unreadable'): string =>
      `The sketch image ${file} isn't shown: ${
        why === 'refused' ? "it's outside the project folder." : why === 'missing' ? "the file wasn't found." : why === 'tooLarge' ? "it's larger than 64 MB." : "Drydock can't read that image."
      }`,
    /** Shown once when a design with faces in theme colors opens. */
    themedFaces: "Theme colors are shown as the designer shows them. Your empire's colors apply in game.",
  },
  status: {
    nothingSelected: 'Nothing selected',
    /** Draft for the owner's text pass. An edit whose result no save could write; `why` is core's reason. */
    cannotKeep: (why: string) => `Drydock can't save the design with this change, so nothing was changed. The reason: ${why}`,
    /** `unseen` of them are out of sight: the parts only the game reads, and those nothing draws. */
    selected: (count: number, active: string, unseen = 0) => (count === 1 ? active : `${count} parts selected${unseen ? `, ${unseen} of them out of sight` : ''}, last ${active}`),
    noWebGL: "The 3D view can't start: this computer's graphics driver gave Drydock no WebGL. Files still open and save.",
    /** The budget at the bar's right end, from the last check. `triangles` comes grouped ('12 480'), `percent` rounded. */
    budget: (triangles: string, percent: string) => `${triangles} ${triangles === '1' ? 'triangle' : 'triangles'}, ${percent}% of the memory limit`,
    /** The palette line after the budget, from the Surface tab's last palette report: slots used and both shares. */
    palette: (used: number, memoryPct: string, compressedPct: string) => `${used} of 15 slots, memory ${memoryPct}%, compressed ${compressedPct}%`,
    /** The budget's tooltip: the design's memory by kind, as the game counts it at Finalize. Figures come grouped. */
    memory: {
      parts: (bytes: string) => `Parts: ${bytes} bytes`,
      images: (bytes: string) => `Textures and thumbnail: ${bytes} bytes`,
      design: (bytes: string) => `Design data: ${bytes} bytes`,
      ship: (bytes: string) => `Ship data: ${bytes} bytes`,
      total: (bytes: string, limit: string) => `Total: ${bytes} of ${limit} bytes`,
    },
    /** Hull volume appended to the status bar budget, from the last check's ShipReport. */
    hullVolume: {
      figure: (m3: string) => `hull ${m3} m³`,
      overLimit: (m3: string) => `hull ${m3} m³ (over limit)`,
      notComputed: 'hull over 800 m limit',
      tip: (m3: string, limit: string) => `Hull volume: ${m3} of ${limit} m³`,
      tipOver: 'Over the hull volume limit.',
      tipZero: 'Add a Hull part to get hull volume.',
      tipNotComputed: 'Hull volume: not computed (a hull reaches past the 800 m limit).',
    },
  },
  /** The banner when the open design's file changed or went away outside Drydock. */
  diskChanged: (name: string) => `${name} was changed outside Drydock.`,
  diskDeleted: (name: string) => `${name} was deleted or moved outside Drydock. Save to write it again.`,
  diskButtons: {
    reload: 'Reload',
    keepMine: 'Keep Open Version',
  },
  /**
   * The Interior workspace (renderer/interior/). A section for each part of it, and each writer keeps to theirs
   * (renderer/interior/OUTLINE.md). The words void, tie, group and fingerprint stay out; a tip may give the game's own.
   * Lengths come in as the page formats them. Draft for the owner's text pass.
   */
  interior: {
    // ---- shared: change only with the others
    tab: 'Interior',
    /** A room with no name of its own the page knows. */
/** Several names as one: all but the last, and the last. */
    listed: (first: readonly string[], last: string) => `${first.join(', ')} and ${last}`,
        aRoom: 'the room',
    needs: { room: 'Select a room first.', toDelete: 'Select a room or an object first.', twoRooms: 'Select two rooms or more first.', things: 'Select something that stands in a room first.', twoThings: 'Select two things or more first.' },
    /** What a room costs: the room panel's section. */
    cost: {
      title: 'Cost',
      triangles: (n: number) => `${n.toLocaleString('en-US')} triangles`,
      memory: (bytes: string, share: string) => `${bytes} of memory, ${share} of what the game can take`,
      /** On the closed row, where there is room for a few words. */
      closed: (bytes: string, share: string) => `${bytes}, ${share}`,
      image: (slot: number, bytes: string, others: number) => `Image ${slot}: ${bytes}${Number(others) === 0 ? ', this room only' : `, shared with ${others} other ${Number(others) === 1 ? 'room' : 'rooms'}`}`,
      hidden: (parts: number, faces: number) => `Hidden parts: ${parts}, with ${faces.toLocaleString('en-US')} faces`,
      drawn: (times: number) => `The game draws what stands here ${Number(times) === 1 ? 'once' : `${times} times`}.`,
      large: 'This one room takes more than a tenth of what the game can take.',
    },
    /** Saved rooms: the room panel's section. */
    saved: {
      save: 'Save room',
      confirm: 'Save',
      cancel: 'Cancel',
      name: 'Name',
      shared: 'Fixed names',
      sharedTip: 'A copy numbers a name that is taken, as in Cabin 2. Names listed here stay the same in every copy. Separate them with commas.',
      sharedPlaceholder: 'None',
      needsName: 'Give the room a name first.',
      keepFirst: 'This room was made outside Drydock. Have Drydock keep track of it first.',
      notACopy: 'This room is not a copy of a saved room.',
      notSent: 'The room could not be sent to the library. Nothing was changed.',
      /** Save with no project folder open; the form has an Open Folder button under it. Draft for the owner's text pass. */
      needsFolder: 'A room is saved in the project’s prop library, so a project folder has to be open. Open one, then press Save again.',
      /** The library's file couldn't be opened, or the user kept what its tab had. Draft for the owner's text pass. */
      notTaken: (name: string) => `The library couldn't be opened, so the room “${name}” wasn't added to it. Save the room again once the library opens.`,
      notRead: 'The ship’s rooms could not be read, so nothing was added to the library.',
      /** What the ship's own tab says of a room it sent. Drafts for the owner's text pass. */
      onItsWay: (name: string) => `Adding “${name}” to the library. Its tab is open.`,
      nowInLibrary: (name: string) => `“${name}” is in the library now. Save the library in its own tab to make the room available to ships.`,
      refused: (name: string, why: string) => `“${name}” was not saved to the library: ${why}`,
      libraryClosed: (name: string) => `The library’s tab closed while “${name}” was being added. Open the library to see whether the room is there, and save it again if it isn’t.`,
      inLibrary: (name: string) => `“${name}” is in this library now. Save the library to make the room available to ships.`,
      revert: 'Revert to Saved Room',
      copyOf: (name: string) => `A copy of the saved room “${name}”.`,
      renamed: (was: string, now: string) => `${was} is ${now}`,
      took: (renamed: readonly string[]) => `Names taken here: ${renamed.join(', ')}.`,
      own: (parts: readonly string[]) => `Changed in this ship: ${parts.join(', ')}.`,
      parts: { shape: 'shape', surfaces: 'surfaces', light: 'light', rules: 'rules' },
      label: { save: 'Save room', revert: 'Revert to saved room' },
    },
    /** What stands in rooms: placing and arranging it. */
    contents: {
      buttons: {
        'interior.putOnFloor': 'Put on floor', 'interior.putOnWall': 'Put on wall', 'interior.hang': 'Hang from ceiling',
        'interior.row': 'Row', 'interior.ring': 'Ring', 'interior.mirror': 'Mirror', 'interior.align': 'Align', 'interior.space': 'Space evenly',
        'interior.finishInSurface': 'Open in Surface',
      },
      note: (room: string, note: string) => `Note on ${room}: ${note}`,
      keepTurn: 'Keep rotation',
      keepTurnTip: 'Things move without turning, by dragging and by Put on floor, wall or ceiling.',
      title: { row: 'Row of copies', ring: 'Ring of copies', mirror: 'Mirror', align: 'Align', space: 'Space evenly' },
      apply: 'Apply',
      count: 'Count',
      across: 'Step sideways',
      deep: 'Step forward',
      up: 'Step up',
      alongRoom: 'The steps follow the room. Click a wall to run the row along it.',
      alongWall: 'The row runs along the wall you clicked. Sideways is to your right as you face it, forward is into it.',
      noWallAlong: 'Clear Wall',
      sweep: 'Arc',
      middleSet: 'The dot is the middle of the ring. Click again to move it.',
      clickMiddle: 'Click the middle of the ring.',
      flip: 'Flip',
      leftRight: 'Left to right',
      frontBack: 'Front to back',
      acrossRoom: 'Flips across the middle of the room. No copy is made.',
      acrossShip: 'These stand in no room, so they flip across the middle of the ship. No copy is made.',
      along: 'Direction',
      axis: { x: 'Sideways', y: 'Forward', z: 'Up' },
      to: 'Alignment',
      low: 'Low ends',
      middle: 'Middles',
      high: 'High ends',
      gaps: 'Gaps',
      evenGaps: 'Equal',
      setGap: 'Fixed gap',
      gap: 'Gap',
      stays: 'The boxed thing, selected first, stays where it is.',
      endsStay: 'The two at the ends stay where they are.',
      rowPrompt: 'Set the row, then Apply. A click on a wall runs the row along it.',
      formPrompt: 'The view shows the result. Apply makes it.',
      clickWall: 'Click the wall to set them against.',
      noWall: 'There is nothing there to set them against.',
      inNoRoom: 'These stand in no room. Drag them onto what they should stand on.',
      dragging: 'Let go to stand it there. Esc leaves it where it was.',
      label: { place: 'Place', floor: 'Put on floor', wall: 'Put on wall', ceiling: 'Hang from ceiling', row: 'Row of copies', ring: 'Ring of copies', mirror: 'Mirror', align: 'Align', space: 'Space evenly' },
    },
    /** The headings of the panels, in the order they stand. */
    groups: {
      light: 'Baked light', crew: 'Crew', finish: 'Surfaces',
      // What a picked hull part was drawn with.
      form: 'Form',
    },
    /** The picked rooms, at the left of the status bar; `last` was picked last. */
    picked: (count: number, last: string) => (Number(count) === 1 ? last : `${count} rooms selected, last ${last}`),
    // ---- T: the shelf, the list and the empty ship (renderer/interior/shelf.ts, outliner/scene-outliner.ts).
    shelf: {
      /** A way in was clicked where no room is behind the hull. */
      marked: 'No room is behind the hull here, so the place is only marked. Make a room there, then press Build on the card of the entrance.',
      /** What Snap over the view names while rooms snap: "Snap: Rooms". */
      snap: 'Rooms',
      /** The buttons. A click on one lists its kinds. */
      buttons: { room: 'Room', hallway: 'Hallway', platform: 'Platform', opening: 'Opening', window: 'Window', between: 'Stairs and Lifts', wayIn: 'Entrance' },
      tips: {
        room: 'New room', hallway: 'By corners, or from room to room', platform: 'Floor with its own gravity, in a room', opening: 'Doors and openings in a wall, floor or ceiling',
        window: 'Wall windows and 3D canopies',
        between: 'Within a room or between rooms', wayIn: 'Ramps, stairs, ladders, hatches and hangar doors from outside',
      },
      kinds: {
        room: { box: 'Box', round: 'Round', dome: 'Dome', ball: 'Ball', corners: 'By Corners', model: 'From Model', hull: 'Hull Interior' },
        platform: { box: 'Box', corners: 'By Corners', floor: 'Whole Floor' },
        opening: { gap: 'Opening', door: 'Door', window: 'Window' },
        window: { wall: 'Wall Window', canopy: 'Canopy Window' },
        between: { stairs: 'Stairs', ramp: 'Ramp', ladder: 'Ladder', lift: 'Lift' },
        wayIn: { ramp: 'Ramp', stairs: 'Stairs', ladder: 'Ladder', hatch: 'Hatch', open: 'Open to Space', mark: 'Placeholder' },
      },
      kindTips: {
        ball: 'Walked on the inside, weightless in the middle', model: 'The whole inside of a hull part, or of a model', hull: 'The space that several hull parts enclose', floor: 'Reaches the walls all around',
        gap: 'Open, no door', wallWindow: 'Cut a window into a wall, floor or ceiling', canopyWindow: 'Turn a hull or mesh shape into a 3D window',
        hatch: 'Hull door or hatch without a ramp or ladder', open: 'Open to space, no door', mark: 'Reserves the place without building it',
      },
      /** The doors to choose from, in this order. */
      doors: { yours: 'Your doors', library: 'Library', ship: 'This Ship', pick: 'Select in View', plain: 'Plain door', plainTip: 'Placeholder door' },
    },
    /** In the middle of the view while the ship has no room. */
    empty: 'Drag to draw a room',
    roomsList: {
      search: 'Search rooms and groups', group: (name: string, rooms: number) => `${name}, ${Number(rooms) === 1 ? '1 room' : `${rooms} rooms`}`, waysIn: 'Entrances', noWayIn: 'None yet', noMatch: 'Nothing has that name.',
      open: 'Expand group', close: 'Collapse group', marked: 'marked', noName: 'A group needs a name.', label: { name: 'Rename Group' }, renameTip: 'Double-click or press F2 to rename.',
    },
    // ---- end T
    // ---- P: the hands (renderer/interior/hands/)
    hands: {
      /** The one line at the pointer: what a pull of the thing there would mean. */
      over: {
        wall: 'Out: bay, hallway. In: ledge, raised floor.', wallPlatform: 'Out: hallway. In: platform.', sillPlatform: 'Platform', floor: 'Move room', ceiling: 'Ceiling height', end: 'Extend. Up first: climb.',
        edge: 'Move edge', break: 'Along: landing. Up or down: slope.', post: 'Widen into a room', rim: 'Resize. Along the wall: slide.',
        sill: 'Balcony', middle: 'Bend', stretch: 'Width of the pull',
      },
      /** Of a wall picked whole, a floor's and a ceiling's edge and a ledge's, where the pull means something of its own. */
      wholeWall: 'Move wall', floorEdge: 'Up or down: slope. Out: move wall. Double-click: add corner.', ceilingEdge: 'Up or down: height. Out: move wall. Double-click: add corner.', ledgeEdge: 'Out: depth. Down: stairs.', raisedEdge: 'Up or down: height. Out: depth.', platformEdge: 'Out: move edge. Up or down: move platform. Double-click: add corner.', platformFloor: 'Move platform',
      area: 'Move area', line: 'Move line', floorHeight: 'Floor height',
      /** At the ring round a hallway's end. */
      ring: 'Twist',
      /** What a pull makes, on the line while it is held, on the card and in the menu. */
      as: {
        bay: 'Bay', hallway: 'Hallway', room: 'Room', ledge: 'Ledge', raised: 'Raised Floor', platform: 'Platform', wall: 'Move Wall', slope: 'Slope', stairs: 'Stairs', tiers: 'Tiers', balcony: 'Balcony', height: 'Height', opening: 'Opening', move: 'Move', longer: 'Length', bend: 'Bend', twist: 'Twist',
        closed: 'Close Ring',
      },
      holding: (what: string, length: string) => `${what}, ${length}`,
      joins: (room: string) => `joins ${room}`,
      degrees: (deg: string) => `${deg}°`,
      /** What a bend or a twist costs the game. */
      parts: (n: number) => (Number(n) === 1 ? '1 walkable part' : `${Number(n).toLocaleString('en-US')} walkable parts`),
      crewLost: 'players only',
      /** A hallway that is closed after half a turn, or three: added to the line, and said again once it is made. */
      turnsOver: "Down flips at the seam, so nobody can walk past it. A full turn has no seam",
      /** Before a pull: where on its wall it begins. */
      lined: { middle: 'Middle of wall', opening: 'In line with an opening', room: 'In line with a room' },
      caught: { wall: 'in line with a wall', floor: 'level with a floor', hull: 'in line with the hull', middle: 'in the middle', ends: 'the ends meet', turn: (deg: number) => `at ${deg}°`, upright: 'upright', onSide: 'on its side', upsideDown: 'upside down', ceiling: (room: string) => `on the ceiling of ${room}` },
      /** The plane that the end of a hallway goes in, which the first way of the pointer tells. */
      plane: { floor: 'along the floor', across: 'up and to the side', along: 'up and ahead' },
      free: 'Ctrl: no snap. Shift: slow, no snap. Esc: cancel. Type a length.',
      /** The same for a bend and a twist. */
      freeTurn: 'Ctrl: no snap. Shift: slow, no snap. Esc: cancel. Type degrees.',
      /** Delete with a wall or a floor picked. */
      onlyPart: 'Nothing deleted: only part of the room is selected. Esc selects the room.',
      /** The spaces a second click goes through. */
      space: { both: 'Whole room', seen: 'Visible space', walked: 'Walkable space' },
      /** One of them is held by itself: in front of what the line says. */
      only: { seen: 'Visible only', walked: 'Walkable only' },
      hullTurns: "This room is the hull's own inside. Move the part in Model.",
      /** While something is placed, at the edge of the view after the name of what is lit; the key goes in (shared/keys.ts withKeys). */
      behind: '{key:interior.behind}: behind',
      /** The same key where nothing is. */
      nothingPlaced: 'Nothing is being placed at the pointer.',
      /** A drag that made nothing. */
      tooShort: 'Nothing drawn: the drag was too short.', edgeOn: 'Nothing drawn: the floor is seen from its edge. Turn the view.',
      /** Undo steps that the page names itself. */
      label: {
        pull: {
          bay: 'Pull Bay', hallway: 'Pull Hallway', room: 'Pull Room', ledge: 'Pull Ledge', raised: 'Pull Raised Floor', platform: 'Pull Platform', wall: 'Move Wall', slope: 'Slope Floor', stairs: 'Pull Stairs', tiers: 'Make Tiers', balcony: 'Pull Balcony', height: 'Change Height', opening: 'Change Opening', move: 'Move Room',
          longer: 'Change Length', bend: 'Bend Hallway', twist: 'Twist Hallway', closed: 'Close Ring',
        },
        move: (n: number) => (Number(n) === 1 ? 'Move Room' : 'Move Rooms'), turn: (n: number) => (Number(n) === 1 ? 'Turn Room' : 'Turn Rooms'), scale: (n: number) => (Number(n) === 1 ? 'Resize Room' : 'Resize Rooms'), duplicate: (n: number) => (Number(n) === 1 ? 'Duplicate Room' : 'Duplicate Rooms'), linked: (n: number) => (Number(n) === 1 ? 'Duplicate Linked Room' : 'Duplicate Linked Rooms'), takeBack: { bay: 'Delete Bay', raised: 'Delete Raised Floor', platform: 'Delete Platform' }, unlink: (n: number) => (Number(n) === 1 ? 'Unlink Room' : 'Unlink Rooms'), array: 'Array of Rooms', group: 'Group Rooms', ungroup: 'Ungroup Rooms', cutOut: 'Cut Out Room', newRoom: 'New Room',
      },
      /** While a new room is drawn: its width and length stand at the pointer. */
      newRoom: 'Type width, Tab, length, Tab, floor height. Ctrl: no snap. Esc: cancel.',
      /** The same on a floor that shows or on a solid hull, where the floor's height is given and has no field. */
      newRoomOnFloor: 'Type width, Tab, length. Ctrl: no snap. Esc: cancel.',
      /** Ctrl+C with rooms or platforms picked: they have no clipboard. */
      noCopy: 'Copy works on parts only. Duplicate copies rooms and platforms.',
      /** Added while the drag began over a hull that is glass. The name in it is the button's. */
      throughHull: 'Drawing inside the hull. Turn on Solid Hull to draw on it.',
      /** The switch over the view, for rooms. */
      bothSides: { label: 'Mirror Rooms', on: 'Symmetry is on: pulls are mirrored across the ship.', off: 'Mirror pulls across the ship.' },
      portalHover: (name: string) => `${name} (click to select)`,
      spaceBadge: (what: string) => `${what} · Esc`,
      needsRoomOrThings: 'Select a room, or something that stands in one, first.', alreadyGroup: (name: string) => `These rooms are the group ${name} already.`, notGroup: 'The selected rooms are in no group.', notLinked: 'The selected room has no linked copies.',
      groupTitle: 'New Group',
      /** The form that repeats rooms. The room picked is the first of them. */
      array: { row: 'Row of Rooms', ring: 'Ring of Rooms', prompt: 'Copies are linked.', middle: 'Ring center from room center',
        /** The dots in the view. */
        over: { apart: 'Spacing', up: 'Rise per copy', many: 'Count', middle: 'Ring center' },
        said: (n: number, apart: string) => `${n} in all, ${apart} apart`, middleAt: (far: string) => `The middle, ${far} from the room`,
        free: 'Ctrl: no snap. Shift: fine. Esc: cancel.',
      },
      /** The right click over a thing of a room. */
      menu: {
        pull: { bay: 'Bay…', hallway: 'Hallway…', platform: 'Platform…', ledge: 'Ledge…', wall: 'Move Wall…', slope: 'Slope Floor…', height: 'Height…', floorHeight: 'Floor Height…', stairs: 'Stairs', tiers: 'Make Tiers', balcony: 'Balcony…', opening: 'Resize Opening…', slide: 'Slide Opening…', move: 'Move Room…', longer: 'Length…', climb: 'Raise End…', room: 'Widen into Room…', bendSide: 'Bend Sideways…', bendUp: 'Bend Up or Down…', twist: 'Twist…', closed: 'Close Ring', landing: 'Move Landing…', deeper: 'Deepen Ledge…', slopeCeiling: 'Slope Ceiling…' },
        door: 'Door…', window: 'Window', opening: 'Opening', stand: 'Stand Here', levelOff: 'Turn Off Level View', edit: 'Edit Shape', duplicate: 'Duplicate', linked: 'Duplicate Linked', unlink: 'Unlink', turnOver: 'Turn Upside Down', group: 'Group…', row: 'Row of Rooms…', ring: 'Ring of Rooms…', cutOut: 'Cut Out of Outer Room',
        length: 'Distance', angle: 'Degrees',
      },
    },
    // ---- end P
    // ---- B: Tab on a room (renderer/interior/hands/edit-room.ts)
    shapeRoom: {
      /** Before the first change to a hallway. */
      hallway: "After the first change here this hallway no longer has a path, so it can't be bent or twisted anymore.",
      model: 'This room is a model. Its model is open.', hull: "This room is the hull's own inside. Shape the hull to change it.", bare: 'This room has no walls to shape. Turn them on first, on its card under Shape.',
      label: (tool: string) => `${tool} (Room)`,
    },
    // ---- end B
    // ---- T: the card (renderer/interior/column/)
    card: {
      rows: { what: 'Shape', down: 'Gravity', light: 'Light', edges: 'Edges', joined: 'Connections', uses: 'Equipment', who: 'Crew Access', cost: 'Cost', yours: 'Manual Edits' },
      name: 'Name', size: 'Size', note: 'Note', several: (n: number) => `${n} rooms`, differs: 'Differs', open: 'Show more', close: 'Show less',
      /** After a pull: what it was taken for, and the other things it could be. */
      tookFor: 'Made as', orMake: 'Change to',
      kind: { bay: 'Bay', hallway: 'Hallway', room: 'Room' },
      /** The sides of a floor, each Open or Held. */
      edges: {
        all: 'All Edges', side: (n: number) => `Edge ${n}`, open: 'Open', held: 'Held', joined: 'Joined', openTip: 'People can step off.', heldTip: 'An unseen barrier stops people.', heldBy: (part: string) => `Held by ${part}`,
        /** In the closed row. */
        said: (held: number, sides: number) => `${held} of ${sides} held`, label: { open: 'Open Edge', hold: 'Hold Edge' },
      },
      slope: { slope: 'Slope', stairs: 'Stairs', tiers: 'Tiers' },
      sees: {
        title: 'Visible', floor: 'Plain floor', walls: 'Plain walls', ceiling: 'Plain ceiling', model: 'Model', nothing: 'Nothing',
        /** In the closed row, `what` in small letters. */
        said: (what: string) => `visible: ${what}`,
        tip: 'Room parts that follow the shape of the room.', modelTip: 'A built or imported model.',
      },
      people: {
        title: 'Walkable', same: 'Same as visible', own: 'Separate shape', nowhere: 'None',
        tip: 'The room void.', nowhereTip: 'No room void: scenery only.',
        said: (where: string) => `walkable: ${where}`,
      },
      hull: {
        title: 'Hull overlap', whole: 'Ignore hull', cut: 'Cut hull', trim: 'Trim room',
        tip: 'Ignore hull: hull stays solid where it crosses this room. Cut hull: carve crossing hulls around this room. Trim room: clip this room to fit inside the hull.',
      },
      down: {
        ship: 'Ship', own: 'Room', away: 'Outward', toward: 'Inward', floor: 'Floor', none: 'None',
        ownTip: "Follows the room when it is turned.", leans: 'Tilted', curve: 'Curve',
        smoothest: 'Smoothest, with the most walkable parts.',
        facets: (deg: number) => `From one walkable part to the next, down turns by up to ${deg}°.`,
        dark: "The game lights floors by the ship's own up, so floors that face another way stay dark. Baked light, under Light, gives this room the light an upright one has.",
        players: (patches: number) => `Players only: ${patches} walkable parts are too many for crew paths. Change it under Crew Access.`,
       
        /** Of a model that nobody can be in yet. */
        before: 'Not walkable yet. Set its down, then choose Same as visible under Shape.',
        /** How the room lies in the ship. */
        lies: {
          title: 'Orientation', upright: 'Upright', side: 'On Its Side', upside: 'Upside Down',
          tip: 'Turns the room about the middle of its floor, with what is in it.', upsideTip: 'Turns the room about the middle of its floor, with what is in it. If it stands over another room, it goes onto the ceiling of that one.',
          says: { side: 'This room lies on its side.', upside: 'This room is upside down.' }, tilted: (deg: number) => `This room is tilted by ${deg}°.`,
          short: { side: 'on its side', upside: 'upside down', tilted: (deg: number) => `tilted by ${deg}°` },
        },
        smooth: 'Smooth', cheap: 'Fewer parts', costs: (parts: number) => `${Number(parts).toLocaleString('en-US')} walkable parts`,
      },
      light: { bright: 'Bright', dim: 'Dim', dark: 'Dark', sunlit: 'Sunlit', baked: 'Baked light', asMade: 'Unchanged' },
      areas: (n: number) => `${n} areas`,
      uses: { nothing: 'None', many: (what: string, n: number) => (Number(n) === 1 ? what : `${what} × ${n}`), wrong: (n: number) => (Number(n) === 1 ? '1 problem' : `${n} problems`) },
      joined: { flares: 'Separate hull size', flaresTip: 'The way out widens or narrows from the room to the hull.', hullWidth: 'Width at hull', hullHeight: 'Height at hull', opacity: 'Opacity', editShape: 'Edit Shape', editShapeTip: 'Reshape this portal mesh in edit mode (Tab).', labelOpacity: 'Set window opacity', doorIn: 'Add Door', doorOut: 'Remove Door', more: (n: number) => (Number(n) === 1 ? '1 connection' : `${n} connections`), apart: (n: number) => (Number(n) === 1 ? '1 came apart' : `${n} came apart`), linked: (n: number) => (Number(n) === 1 ? 'Has 1 linked copy' : `Has ${n} linked copies`), linkedTo: 'Linked rooms', linkedTip: 'What you change in one of them changes in the others too.', linkedMore: (n: number) => `and ${n} more`, unlink: 'Unlink', unlinkTip: 'This room no longer follows the others, and they no longer follow it.' },
      who: {
        title: 'Used by', everyone: 'Crew and players', players: 'Players only', nobody: 'Scenery',
        /** Under the choice: what it does in the game. */
        does: { everyone: 'NPC crew walk into this room and through it.', players: 'NPC crew stay out of this room. Players can still go in.' },
        /** The closed row's word for it, and the box's. */
        crawl: 'Crawlspace', lowOnPurpose: 'Crawlspace', sight: 'Sight blockers',
      },
      yours: { said: (n: number) => (Number(n) === 1 ? '1 part changed by hand' : `${n} parts changed by hand`), back: 'Reset', backTip: 'Rebuilds the part from the room and drops the manual change.' },
    },
    // ---- end T
    // ---- L: Furnish and Crew (renderer/interior/things/, crew/)
    things: {
      buttons: { workplace: 'Station', people: 'Crew & Passengers', ships: 'Vehicles', furniture: 'Furniture', prop: 'Prop', shape: 'Shape', import: 'Import', mods: 'Mods' },
      tips: {
        workplace: 'Station with desk, screen and seat', people: 'Seats, berths, posts, pads, storage, screens', ships: 'Hangar, launcher, runway, parking', furniture: 'From the library', prop: 'From the library',
        shape: 'Basic shapes', import: 'Model file',
        mods: 'Place displays, holograms, lights, 3D rigs, and custom objects from enabled mods.',
      },
      cutOut: { word: (room: string) => `Cut Out of ${room}`, tip: 'The room gets larger by this shape, as a niche or a recess. The shape goes with the cut.', label: 'Cut Out of Room' },
      hanging: (what: string) => `${what}: click where it goes. Esc puts it away.`, nowhere: 'It has nothing to stand on here.',
      /** A station with no desk and no seat, among the working places. */
      screenAlone: 'Screen Only',
      /** The panel of what hangs at the pointer. */
      which: 'Item', reading: 'Reading the library…', unread: "The library can't be read.", noPieces: 'There is nothing in the library that can be put down.', turnKey: '{key:transform.rotate} turns it by 15 degrees, and with Shift the other way.',
      moreChoices: 'Prop Options…', openLibrary: 'Open Prop Library', makeLibrary: 'Make Prop Library', imported: 'Imported model',
      caught: { flush: 'flush', back: 'back to back', middle: 'in line', gap: 'equal gaps' },
      walk: { through: 'People walk through it', solid: 'It stops people' }, worker: { fine: 'Can work here', cannot: "Can't work here" },
      label: { place: (what: string) => `Add ${what}`, drag: 'Move' },
    },
    crewView: {
      everybody: 'All crew can reach their stations.', nobody: 'No berths, no crew.', lost: (n: number) => (Number(n) === 1 ? "1 can't get there" : `${n} can't get there`), noStation: 'No station', way: 'Show Route',
      door: { open: 'Open', closed: 'Closed', locked: 'Locked' }, doorTip: 'Click to see what the crew would do with this door open, closed or locked. The ship stays as it is.', lift: (stop: string) => `Held at ${stop}`, liftFree: 'Goes everywhere', reset: 'Reset Doors and Lifts',
    },
    // ---- end L
    /** The points at a picked room's corners (renderer/interior/hands/room-corners.ts). */
    corners: { over: 'Drag: move corner. Double-click: remove corner.', label: 'Move Corner', add: 'Add Corner', remove: 'Remove Corner', holds: 'Another section opens here, so this corner stays.' },
    /** A hallway's cross-sections, in the pane that a form has (renderer/interior/hall/). */
    hallShape: {
      title: 'Sections', open: 'Edit Sections', openTip: 'Shows the hallway from the front, to shape it.', closeTip: 'Puts the pane away. The hallway stays as it is.',
      /** What a new hallway's ends are where they meet a room. */
      newEnds: 'New hallway ends', endsWord: 'Ends', open_: 'Open', walled: 'Closed', endsTip: 'Closed leaves the walls whole, so that you cut the way through yourself, with Opening or Door.',
      ends: ['Start', 'End'], alike: 'Symmetry', smooth: 'Smooth',
      label: { start: 'Reset Hallway Shape' },
    },
    // ---- V: looking in (renderer/interior/look/)
    look: { glass: 'Solid Hull', glassTip: 'Solid hull. Off: glass, and clicks pass through.' },
    // ---- end V
    /** The right column shows nothing for the pick in this job, but does in another, whose name is on the switch. */
    shownIn: (job: string, panels: string) => `${job}: ${panels}`,
    shownInTip: (job: string) => `Turns the switch over the view to ${job}.`,
    /** The ship's interior in figures, at the right while nothing is picked. */
    /** Who the ship is for, in the right column while nothing is picked. */
    players: {
      title: 'Player size', eye: 'Eye height', eyeTip: "As the game's character screen shows it. New rooms, hallways, doors and desks are sized for it. Existing ones stay as they are.",
      largest: 'Largest eye height', largestTip: 'Of the largest player. New ceilings and doorways are sized for it.',
      file: 'From File…', fileTip: "Reads the size from a character file (.chr).", human: 'Reset to Human', notAllowed: 'The game allows eye heights from 0.5 to 7.5 ft.',
      label: 'Player Size',
    },
    ship: {
      title: 'Interior summary', rooms: 'Rooms', corridors: 'Hallways', platforms: 'Platforms', problems: 'Rooms with problems',
      noHull: 'No hull yet. Wrap a hull around your rooms, or build one on Model.',
      wrapHull: 'Wrap Hull',
      wrapHullTip: 'Create an editable hull form wrapped around all rooms.',
      shrinkwrapHull: 'Shrinkwrap Hull',
      shrinkwrapHullTip: 'Shrinkwrap and decimate a tight hull around all rooms.',
      toModel: 'Build Hull in Model',
      toModelTip: 'Switch to the Model tab to create hulls and exterior shapes.',
      toFurnish: 'Furnish Rooms',
      toFurnishTip: 'Switch to Furnish to place stations, consoles, and furniture inside rooms.',
    },
    /** Something new, or picked, that the floor's cut leaves out. */
    aboveCut: "The cut leaves this out of sight. Raise the cut, or press Whole ship.",
    /** The tools on the shelf. */
    tools: {
      'interior.block': 'Block', 'interior.outline': 'Outline', 'interior.useShape': 'Use a shape', 'interior.markEntrance': 'Mark an entrance',
      'interior.platformBox': 'Platform Box', 'interior.platformCorners': 'Platform by Corners', 'interior.wholeFloor': 'Whole Floor',
      'interior.door': 'Door', 'interior.opening': 'Opening', 'interior.window': 'Window', 'interior.corridor': 'Hallway', 'interior.steps': 'Stairs', 'interior.lift': 'Lift',
      'interior.layPaths': 'Lay Crew Paths', 'interior.route': 'Test Route', 'interior.snap': 'Snap Rooms',
      'add.furniture': 'Furniture', 'add.prop': 'Prop', 'file.import': 'Import a model',
    },
    /** The first change to rooms that were made elsewhere; `n` of them. */
    found: {
      ask: (n: number) => (Number(n) === 1 ? 'This room was made outside Drydock. Let Drydock keep track of it? Its parts stay as they are.' : `${n} of these rooms were made outside Drydock. Let Drydock keep track of them? Their parts stay as they are.`),
      keep: 'Track Rooms',
      cancel: 'Cancel',
      prefs: {
        title: 'Walkable space made elsewhere',
        leave: 'Keep walkable space and warn',
        remake: 'Rebuild walkable space',
        note: 'The walkable space is where people can walk. It has to be made again when you resize its room or add a platform to it. For a platform, this includes one you changed by hand. Claude asks you before it replaces one, whatever you choose here.',
      },
    },
    movedOn: 'The design changed while the question was open, so nothing was done. Try again.',
    dragEnded: 'The design changed, so the drag was called off.',
    /** Undo steps made by more than one part. */
    label: {
      merge: 'Merge rooms',
      delete: (n: number) => (Number(n) === 1 ? 'Delete room' : 'Delete rooms'),
    },
    /** Delete Room on `n` rooms made elsewhere, whose parts are the user's. */
    deleteRooms: {
      /** First, where the rooms aren't in sight: "Bridge and Mess". */
      askNamed: (names: string) => `Delete ${names}?`,
      ask: (n: number) => (Number(n) === 1 ? 'This room was made outside Drydock. Delete it?' : `${n} of these rooms were made outside Drydock. Delete them?`),
      parts: {
        walked: (n: number) => (Number(n) === 1 ? '1 walkable space' : `${n} walkable spaces`), room: (n: number) => (Number(n) === 1 ? '1 Room part' : `${n} Room parts`),
        mesh: (n: number) => (Number(n) === 1 ? '1 Mesh' : `${n} Meshes`), other: (n: number) => (Number(n) === 1 ? '1 other part' : `${n} other parts`),
      },
      goes: (parts: string) => `Goes from the ship: ${parts}.`, went: (parts: string) => `Deleted: ${parts}.`, stayed: (n: number) => (Number(n) === 1 ? 'The 1 other part in it stayed.' : `The ${n} other parts in it stayed.`), stay: (n: number) => (Number(n) === 1 ? 'Stays: the 1 other part in it.' : `Stays: the ${n} other parts in it.`),
      stillThere: (n: number) => (Number(n) === 1 ? 'Drydock no longer keeps track of the room. All its parts are still in the ship.' : 'Drydock no longer keeps track of the rooms. All their parts are still in the ship.'),
      letGoStays: (n: number) => (Number(n) === 1 ? 'If Drydock only stops keeping track, every part stays, and the room is listed as one made outside Drydock.' : 'If Drydock only stops keeping track, every part stays, and the rooms are listed as made outside Drydock.'),
      delete: 'Delete', withParts: (n: number) => (Number(n) === 1 ? 'Delete with Parts' : 'Delete with Parts'), letGo: 'Stop Tracking', cancel: 'Cancel', letGoLabel: 'Stop tracking room',
      deleteRoomAndParts: 'Delete Room & Parts',
      deleteRoomOnlyKeepMeshes: 'Delete Room Only (Keep Meshes)',
      askKeepMeshes: (n: number) => (Number(n) === 1 ? 'This room has inner walls or custom parts. Choose what to delete.' : `${n} of these rooms have inner walls or custom parts. Choose what to delete.`),
      keptMeshes: (n: number) => (Number(n) === 1 ? 'Deleted the room record and kept its inner wall and custom meshes.' : 'Deleted the room records and kept their inner wall and custom meshes.'),
    },
    roomPart: {
      room: 'Room',
      none: 'None',
      mixed: 'Mixed',
      roomTip: 'Assign this part to a room lighting group, or choose None for exterior.',
      detach: 'Detach from Room',
      detachTip: 'Stop Drydock from overwriting this part while keeping its room lighting group.',
      regenerateInnerWalls: 'Regenerate Inner Walls',
      regenerateInnerWallsTip: 'Copy the inner wall mesh from the hull again and reset it to Auto.',
      generateInnerWalls: 'Generate Inner Walls from Hull',
      generateInnerWallsTip: 'Create an inner wall mesh from the enclosing closed hull without replacing this room shape.',
      editWalkableSpace: 'Edit Walkable Space',
      editWalkableSpaceTip: 'Edit this hull room walkable-space mesh directly.',
      paintedOverwriteAsk: (room: string) => `The inner walls of ${room} are painted. Regenerate them from the hull and lose that paint? Undo brings it back.`,
      overwrite: 'Regenerate',
      cancel: 'Cancel',
      removeFromRoom: 'Remove from room',
      moveToRoom: (name: string | null) => `Move to ${name ?? 'room'}`,
      syncGroups: (room: string | null) => (room ? `Match game groups in ${room}` : 'Match room game groups'),
    },
    emptyWalked: {
      banner: 'This room has no walkable space left.',
      refit: 'Refit Walkable Space',
      deleteEmpty: 'Delete Empty Room',
    },
    // ---- working places (renderer/interior/workplace-tool.ts)
    workplace: {
      /** The shelf's buttons, one for each kind of work. */
      kinds: {
        helm: 'Helm', navigator: 'Navigator', engineer: 'Engineer', fireControl: 'Fire Control', sensor: 'Sensors', shield: 'Shields', medic: 'Medic', transporter: 'Transporter', command: 'Command', powerRelay: 'Power Relay',
      },
      /** What each is for, and after it `whole`. */
      tips: {
        helm: 'The pilot flies the ship from here. The game needs one.', navigator: "The navigator sets the ship's course from here.", engineer: 'The engineer keeps the engines in tune, and runs an FTL drive if you choose one.',
        fireControl: 'The gunner works a weapon bay or another bay from here. Choose which one afterward.', sensor: "Whoever sits here works the ship's sensors.", shield: 'Whoever sits here works the shields. Choose which kind afterward.',
        medic: 'The medic stands here and treats people. Choose the equipment afterward.', transporter: 'Whoever stands here beams people in and out. Choose the module and the pads afterward.', command: 'The captain or an officer commands the ship from here.', powerRelay: 'Whoever works here connects systems that were cut off again.',
      },
      whole: 'Puts the desk, the screen, the seat and the place of whoever works here in with one click. Each can be moved by itself afterward.',
      /** Of the medic and the transporter, whose people stand. */
      wholeStanding: 'Puts the desk, the screen and the place of whoever works here in with one click. Each can be moved by itself afterward.',
      prompt: (kind: string) => `${kind}: click a wall or the floor where it goes.`,
      noPlace: "There isn't room for it here.",
      more: 'Click another place for one more, or press Esc.',
      label: (kind: string) => `Add ${kind}`,
    },
    // ---- standing in a room (renderer/interior/stand-in.ts)
    stand: {
      /** On the small person at the end of a room's row. */
      standIn: (room: string) => `Stand in ${room}`,
      /** Keys as they are set: W A S D. */
      inRoom: (room: string) => `In ${room}. Drag to look, {key:walk.forward} {key:walk.left} {key:walk.back} {key:walk.right} to walk.`,
      back: 'Back',
    },
    // ---- lane A: rooms and people
    rooms: {
      list: 'Rooms',
      byCost: 'Sort by cost', byCostTip: 'Lists the rooms by the memory they take, the largest first.',
      search: 'Search rooms', reading: 'Reading the rooms…', none: 'No rooms yet. Drag one out in the view, or take Room on the shelf in Layout.', noneButMeshes: "There are no rooms here that people walk in. Meshes alone aren't listed. To make one a room, select it, then take Room on the shelf in Layout, From Model.", noMatch: 'No room has that name.',
      corridor: 'Hallway', lookOnly: 'Scenery', wrong: 'Something is wrong here', renameTip: 'Double-click to rename.',
      /** What tells rooms of one name apart, beside the name: "port, aft". */
      apart: {
        sides: { port: 'port', center: 'amidships', starboard: 'starboard' }, fore: 'fore', aft: 'aft', upper: 'upper', lower: 'lower',
        fromBow: (n: number) => `${n} from the bow`, fromTop: (n: number) => `${n} from the top`,
      },
      newer: "This ship's rooms were made by a newer Drydock, so they can't be changed here. They stay as they are, and you can change the rest of the ship.",
      unread: "Drydock's own record of this ship's rooms can't be read, so the rooms can't be changed. The record stays as it is, and you can change the rest of the ship.",
      label: { name: 'Rename room' },
    },
    room: {
      name: 'Name', noName: 'A room needs a name.', nameTaken: (name: string) => `Another room is called ${name}.`,
      several: (n: number) => `${n} rooms selected. A change here is made to all of them.`,
      looksOnly: 'This room is for looks. Nobody walks in it.',
      mixed: 'Differs', reading: 'Reading the room…', oneRoom: 'Select one room for this.', movedOn: 'The room has changed. Type the size again.',
      /** Rooms Drydock found in the ship and has no record of. */
      madeElsewhere: (n: number) => (Number(n) === 1 ? 'This room was made outside Drydock. Its parts stay as they are until you change it.' : `${n} of these rooms were made outside Drydock. Their parts stay as they are until you change them.`),
      keepApart: (n: number) => `Track as ${n} Rooms`, keepApartTip: 'The room has several walkable spaces. This makes a room of each one.',
      width: 'Width', length: 'Length', height: 'Height', overZero: 'A size has to be more than 0.',
      hullSize: "This room is the hull's own inside. Change the part in Model to change its size.", corridorLength: 'A hallway is as long as its path. Pull its end to change that.',
      walls: 'Walls', floor: 'Floor', sides: 'Walls', ceiling: 'Ceiling', plain: 'Plain', none: 'None',
      plainOnes: 'Plain', plainTip: 'Drydock draws the ones you tick as plain surfaces that follow the room. Leave out the ones you model yourself.',
      paintLost: { ask: (what: string) => `This takes away your work on ${what}. Undo brings it back. Go on?`, yes: 'Remove', no: 'Cancel', of: (what: string, room: string) => `${what} in ${room}` },
      crew: 'Crew access', crewTip: 'Crew paths are laid through the room. Turn it off for a room only players go to.',
      crewCost: (n: number) => (Number(n) === 1 ? 'With crew access on, the ship gets 1 more path segment.' : `With crew access on, the ship gets ${n} more path segments.`),
      crawl: 'Crawlspace', crawlTip: "For a crawlspace: Drydock doesn't warn about its height. Players crouch in it. Crew walk upright, so their heads go through the ceiling.",
      corridor: 'Hallway', corridorTip: 'A hallway stretches when a room at its end moves.', maybeCorridor: 'This room is long and has two doors.',
      sight: 'Blocks sight', sightTip: "Modeled walls don't stop sight or shots in the game.",
      place: 'Position', placeTip: "Where the middle of the room's floor is in the ship: across, along and up. What is joined to it follows.", hullPlace: "This room is the hull's own inside. Move the part in Model.",
      floorHeight: 'Floor height', floorHeightTip: 'Floor elevation without moving the ceiling.',
      noFlatFloor: 'No flat floor area found to move. Use Edit Shape to adjust sloped floors.',
      editShape: 'Edit Shape', editShapeTip: 'Edit this room in 3D edit mode (Tab).',
      doneEditing: 'Done Editing', doneEditingTip: 'Leave edit mode (Tab).',
      kindBadge: {
        parametric: 'Parametric',
        parametricRoomTip: 'Auto-managed room template. Handles, size fields, and wall openings stay live; Edit Shape switches walls to custom mesh.',
        loft: 'Loft',
        loftTip: 'Driven by Loft cross-sections. Editing in Edit Shape marks it Edited Mesh until restored.',
        loftWindow: 'Loft Window',
        loftWindowTip: 'Driven by Loft cross-sections. Hull cutout updates automatically.',
        autoPortal: 'Auto Opening',
        autoPortalTip: 'Moving or resizing updates the wall cutout and lining automatically.',
        editedMesh: 'Edited Mesh',
        editedRoomTip: 'Walls were edited by hand. Room handles leave custom walls intact while hull and opening cuts stay live.',
        editedFormTip: 'Edited by hand. Loft handles stay locked until you Restore from sections.',
        editedPortalTip: 'Opening lining or glass was edited by hand.',
        customMesh: 'Custom Mesh',
        customRoomTip: 'Built from custom parts outside Drydock room templates.',
        customWindowTip: 'Freeform window mesh. Edit directly in Edit Shape; hull cutout stays live when Cut hull is on.',
      },
      wrapHull: 'Wrap Hull', wrapHullTip: 'Create an editable hull form wrapped around the selected rooms.',
      shrinkwrapHull: 'Shrinkwrap Hull', shrinkwrapHullTip: 'Shrinkwrap and decimate a tight hull around the selected rooms.',
      moreActions: 'More…', moreActionsTip: 'Duplicate, flip, cut out, or repeat rooms.',
      storage: 'Storage', storageTip: 'The storage people reach from this room.',
      storageNames: { Inaccessible: 'None', Armory: 'Armory', Bar: 'Bar', Feeder: 'Feeder', 'Fuel Coupling': 'Fuel coupling', 'Vehicle Bay': 'Vehicle bay', Hold: 'Hold', Pantry: 'Pantry', Pharmacy: 'Pharmacy', Wardrobe: 'Wardrobe' },
      note: 'Note', noteTip: 'What the room is meant to be. Only people and Claude read it.', notePlaceholder: 'What this room is meant to be',
      axes: { x: 'X', y: 'Y', z: 'Z' },
      /** Where a room's doors and openings lead: `to` is a list in words, "Bridge and Corridor". Most rooms are open to each other, with no door between. */
      doors: (to: string, _n: number) => `Leads to ${to}`, noDoor: 'No door or opening', outside: 'the outside',
      level: 'Level View', levelTip: 'Shows a tilted room as if it stood level, however you turn the view.',
      stand: 'Stand Here', standTip: "Shows the room from a person's eyes.",
      letGo: 'Unlink Mirror Copy', letGoTip: 'The room on the other side stays as it is, and the two no longer follow each other.',
      viewFromFloor: 'View from its floor',
      scale: 'Scale', scaleTip: 'Scales the room with everything in it.', half: 'Half', double: 'Double', scaleBy: 'Scale by', notAScale: 'Type a number above 0, such as 0.1 for a tenth.',
      setWhat: { pictures: 'room textures', floor: 'plain floor', walls: 'plain walls', ceiling: 'plain ceiling', atHull: 'hull overlap', innerWalls: 'inner walls', inset: 'distance to hull', crew: 'crew access', crawl: 'crawlspace', sight: 'sight blockers', storage: 'storage', note: 'room note' },
      label: { set: (what: string) => `Set ${what}`, hallway: 'Change to hallway', roomAgain: 'Change to room', resize: 'Resize room', place: 'Move room', floorHeight: 'Change floor height', letGo: 'Unlink mirror copy', scale: 'Scale room and contents', keep: 'Track room' },
    },
    newRoom: {
      plain: 'Walls', none: 'No walls',
      // What the plain surfaces of a room show. Drafts for the owner's text pass.
      pictures: 'Textures', ownPictures: 'Separate', asWalls: 'Same as walls', flat: 'Plain',
      ownTip: 'Floor and ceiling have textures of their own. Uses up to 2 of the 15 slots.', wallsTip: 'One texture on every surface.', flatTip: 'One color, no texture.',
      picturesCost: 'Separate gives floor and ceiling textures of their own and uses up to 2 of the 15 texture slots.',
      name: (n: number) => `Room ${n}`, corridorName: (n: number) => `Hallway ${n}`, platformName: (n: number) => `Platform ${n}`,
      prefs: { walls: 'Walls of new rooms', pictures: 'Textures of new rooms', light: 'Light in new rooms', bright: 'Bright', dim: 'Dim', dark: 'Dark', note: 'Rooms you have already made stay as they are.' },
    },
    problems: {
      none: 'Nothing is wrong here.', checking: 'Checking', /** The check couldn't run; the Launch tab has the reason. */ notChecked: 'Check failed. See the Launch tab.', more: (n: number) => `${n} more`, fewer: 'Show Less', showMe: 'Show', gotIt: 'Dismiss',
      peeked: "Some of these parts are the game's and are usually out of sight. They show until you select something else.",
      lost: (what: string) => `Drydock's own file for this design couldn't be read. The rooms were read from the ship, and these are not in it: ${what}.`,
      route: (name: string) => `The saved route ${name} no longer gets there.`,
      about: (subject: string, problem: string) => `${subject}: ${problem}`,
      outgrown: (room: string) => `Something you changed by hand in ${room} no longer fits the room.`, outgrownWalked: (room: string) => `Where people walk in ${room} no longer fits the room.`,
      /** What a problem calls a part, in place of its number. */
      parts: {
        outside: 'the outside', goneRoom: 'a deleted room', thing: 'part',
        joint: (kind: string, ends: readonly string[]) => {
          const what = { door: 'door', opening: 'opening', window: 'window', lift: 'lift', ladder: 'ladder', stairs: 'stairs', slope: 'ramp', entrance: 'entrance' }[kind] ?? 'connection';
          return ends.length > 1 ? `the ${what} between ${ends.slice(0, -1).join(', ')} and ${ends[ends.length - 1]!}` : `the ${what} of ${ends[0] ?? ''}`;
        },
        alone: (kind: string) => `the ${kind}`, inRoom: (kind: string, room: string) => `the ${kind} in ${room}`,
      },
      /** A remedy's button, by the edit that mends the problem. */
      mend: { refitWalked: 'Refit Walkable Space', letDrydockKeep: 'Reset Manual Edit', fitRoomToWalked: 'Fit Room to Walkable Space', keepInside: 'Cut Out Room', layBarrierFloor: 'Add Floor Barrier', keepAboard: 'Add Outer Barrier', bakeRoomLight: 'Bake Room Light', setRoom: 'Add Ceiling Glow' },
    },
    uses: {
      /** Core's own sentence (interior/uses.rs no_module_said), which is no trouble: the panel shows it as a note. */
      engineerTunes: "The engineer keeps the engines in tune from here. A module is an FTL drive; without one the ship can't go faster than light.",
      which: 'Kind', inNoRoom: 'That is in no room. Click in a room.', attach: 'Attach to…', attachTip: 'It takes its place from an object you click, and moves with that object.', attachPrompt: 'Click the object it takes its place from.', attachNothing: 'Select a station, screen, seat or berth first.',
      remove: (n: number) => (Number(n) === 1 ? 'Remove' : `Remove all ${n}`), removeTip: 'Deletes it from the ship, as one undo step.',
      detach: 'Detach', attachedTo: (name: string) => `Attached to ${name}`, systems: 'Show in Systems', show: 'Show', done: 'Done', none: 'No stations, seats or other uses.', aDoor: 'A door',
      placing: (what: string) => `${what}: click where it goes`, placePrompt: 'Click a floor, a wall or an object. On an object it is attached and moves with it.', outOfSight: (what: string) => `Added: ${what}. A figure shows where they start. The part itself shows with View › Show Game Parts.`,
      storageThere: 'Select the storage people reach from this room.', hangarThere: "The room's entrance is selected. Hangar door is on its card.", hangarMark: 'Click the hull where ships come in. Then build the entrance with a hangar door.',
      launcherDoor: 'A launcher needs a door of its own in the hull, in line with it. Is the door there?', newDoor: 'Add Door', hasDoor: 'Use Existing Door', doorFirst: "Click the wall for the launcher's door. Then add the launcher.",
      kinds: { station: 'Station', screen: 'Screen', seat: 'Seat', berth: 'Berth', post: 'Post', pads: 'Transporter pads', storage: 'Storage', hangar: 'Hangar', launcher: 'Launcher', runway: 'Runway', parking: 'Parking' },
      tips: {
        station: 'A place where someone works. Most kinds have a module, chosen under Equipment on the card of the room, or in Systems. Helm, navigator, command and power relay stations need none.', screen: 'A display to look at.', seat: 'A station that has no module yet, so it runs none of the equipment of the ship.', berth: 'Where one crew member starts. It can be put right at a station, in the panel of that station.',
        post: 'A place where a troop, citizen or animal stays.', pads: 'Pads belong to a transporter station. Their number is set in the Systems tab, with the station selected.', storage: 'The storage people reach from this room.', hangar: 'A door in the hull for ships to land through.',
        launcher: 'Sends out the two fighters, the transport and the rocket, through a door of its own.', runway: 'Brings a vehicle near its line outside straight to a free parking spot. It needs no door.', parking: 'A spot for a vehicle on the floor of a room.',
      },
      label: { add: (what: string) => `Add ${what}`, attach: 'Attach to object', detach: 'Detach from object' },
    },
    people: {
      title: 'Collision', through: 'Walk through', block: 'Solid', shape: 'Exact shape',
      tips: { through: 'People walk through it.', block: 'One simple box stops people. They can stand on a low one.', shape: 'A few flat pieces along its shape stop people, so they can pass under an arch.' },
      several: (n: number) => `${n} objects selected`, onlySome: (n: number) => (Number(n) === 1 ? 'This is set for 1 of them. The rest are walls, or stand in no room.' : `This is set for ${n} of them. The rest are walls, or stand in no room.`),
      inRoom: (name: string) => `In ${name}`, toRoom: 'Select Room', inNoRoom: 'It stands in no room.',
      berthHere: 'Add Berth', berthTip: 'Adds a berth where this station is worked, so one crew member starts there with no walk. They still need crew paths to go anywhere else.',
      berths: (n: number) => (Number(n) === 1 ? 'One crew member starts here.' : `${n} crew members start here.`),
      label: { solid: 'Set collision', berth: 'Add berth' },
    },
    /** Who works a station, and where: in the picked object's panel and in the bar while they are dragged. */
    operator: {
      title: 'Operator',
      sits: { screen: 'Sits facing the screen.', own: 'Sits, turned by hand.' }, stands: { screen: 'Stands facing the screen.', own: 'Stands, turned by hand.' },
      hint: { move: 'Drag to move the operator.', turn: 'Drag to turn the operator. They follow the screen again when you turn them to it.', height: 'Drag to raise or lower the operator.' },
      drags: 'Drag the figure in the view to move the operator, or the dot in front of them to turn them.',
      console: 'Whoever works a console sits right at it, so move the console instead.', turret: 'Drag the figure in the view to move the gunner, or the dot in front of them to turn them. The gun turns with them.',
      addSeat: 'Add Seat', addSeatTip: 'Adds a plain block with its top at their hips. Shape it, or put furniture in its place.',
      faceScreen: 'Face Screen', faceScreenTip: 'Turns the operator to the screen, and keeps them turned to it when either is moved.',
      toFloor: 'Move to Floor', toSeat: 'Move to Seat Height',
      facesScreen: 'Faces the screen',
      wrong: {
        low: 'They sit too low and sink into the floor.', noSeat: 'There is no seat under them.', offFloor: 'They stand above the floor.', noRoom: 'They are in no room, so nobody can work here.',
        inWall: (what: string | null) => (what ? `This goes through them: ${what}.` : 'Something goes through them.'), away: 'They face away from the screen.', hidden: "They can't see the screen.",
        belowScreen: 'The screen is above their eyes.', belowWindow: 'The window ahead is above their eyes.', unreached: 'Crew have no way to get to them.',
      },
      label: { move: 'Move operator', turn: 'Turn operator', seat: 'Add seat' },
    },
    crew: {
      layIn: (n: number) => (Number(n) === 1 ? 'Lay crew paths in this room' : `Lay crew paths in ${n} rooms`), layTip: 'Lays the paths that are missing or no longer pass. Paths you laid by hand stay.', nobodyWalks: 'Nobody walks in a room for looks.',
      anew: 'Rebuild All Paths', anewTip: 'Lays every path of Drydock again from the start. Paths you laid by hand stay.',
      keep: 'Automatic crew paths', keepTip: "Once paths are laid, changing a room lays that room's paths again in the same step. This is kept with the ship.", noneKept: 'No room of this ship is one Drydock keeps track of yet.', noLegs: 'No crew paths were laid: there are no two places here to walk between.', leftAlone: "The crew paths stayed as they were, because new ones didn't fit here. Lay Crew Paths says why.",
      unreached: (n: number) => (Number(n) === 1 ? "1 trip between a berth and a station can't be walked." : `${n} trips between berths and stations can't be walked.`),
      stopped: (n: number) => (Number(n) === 1 ? '1 trip between a berth and a station runs into something on the way.' : `${n} trips between berths and stations run into something on the way.`),
      reached: (joints: string) => `Crew can walk from every berth to every station, with ${joints} stops on the way on average.`, noTrips: 'There are no berths and stations with a way between them yet.',
      who: 'Walkers', walkers: { crew: 'Crew and troops', passengers: 'Passengers' },
      runsInto: (what: string) => `They run into something on the way: ${what}.`, runsIntoWhy: 'The crew path there goes through it. Lay the crew paths again, or move what is in the way.',
      stopsAt: (door: string) => `They stop at a door: ${door}.`, notTied: "It doesn't open when they come near, and the crew path through it isn't tied to it.", lockedFor: (door: string) => `Locked: ${door}. Only the ship's crew and troops open it.`,
      from: 'From', to: 'To', prompt: 'Click where the crew start, then where they go.', clickFrom: 'Click the start', clickTo: 'Click the destination', notPicked: 'Not selected yet', nothingThere: 'There is nothing to stand on there.', aPlace: 'A place outside the rooms',
      inTheOpen: 'No hull is around either place. In the open crew walk straight there, so this says nothing about the rooms and doors between.',
      walking: 'Finding the way…', onFoot: (n: number) => (Number(n) === 0 ? 'They walk straight there.' : Number(n) === 1 ? 'They walk there, with 1 stop on the way.' : `They walk there, with ${n} stops on the way.`),
      needsLift: (name: string) => `The way takes the lift ${name}.`, breaks: "They can't get there.",
      failures: { 'no-path-end-in-sight': 'No crew path can be seen from one of the two places.', 'no-hull-exit': 'There is no way out of the hull from here.', 'separate-pieces': 'The crew paths are in two parts that nothing joins. The dashed line shows the gap.' },
      letCrewUse: (room: string) => `Allow Crew in ${room}`, letCrewRide: 'Allow Crew on Lift',
      doorBetween: (from: string, to: string) => `Door, ${from} to ${to}`, doorIs: { open: 'Open', closed: 'Closed', locked: 'Locked' }, doorTip: 'For this test alone. The door in the design stays as it is. People open a closed door on their way. Crew and troops open a locked one too, passengers don\'t.', anyStop: 'All stops', liftTip: 'Where the lift stands for this test alone.',
      routeName: 'Route name', routeBetween: (from: string, to: string) => `${from} to ${to}`, save: 'Save Route', routeSaved: (name: string) => `Saved the route ${name}. It is tested again after every change.`,
      replaceRoute: (name: string) => `There is a saved route called ${name}. Replace it?`, replace: 'Replace', close: 'Close',
      saved: 'Saved routes', openRoute: 'Shows this route in the view', getsThere: 'Gets there', byLift: 'Takes a lift', broken: 'Broken', forget: 'Delete', forgetTip: 'Deletes the saved route. The design stays as it is.',
      label: { lay: 'Lay crew paths', keep: 'Turn on automatic crew paths', leave: 'Turn off automatic crew paths', save: 'Save route', rideLift: 'Allow crew on lift' },
    },
    // ---- the steps from floor to floor, and the lifts (renderer/interior/floor-steps.ts)
    floors: {
      whole: 'Whole ship', wholeTip: 'Shows the ship uncut again.', up: 'Floor up', down: 'Floor down',
      lifts: 'Lifts', liftNone: (name: string) => `${name}: everyone can walk instead`,
      lift: (name: string, berths: number, stations: number) => `${name}: ${berths} ${Number(berths) === 1 ? 'berth' : 'berths'} and ${stations} ${Number(stations) === 1 ? 'station' : 'stations'} depend on it`,
    },
    // ---- platforms (renderer/interior/platform-tool.ts)
    platform: {
      prompt: 'Draw a platform inside a room. Esc closes the tool.',
      boxPrompt: 'Drag a platform inside a room. Esc closes the tool.', floorPrompt: 'Click at a height inside a room. Esc closes the tool.',
      noRoom: 'A platform stands in a room, and there is none here.', noFloor: 'This room has no floor from wall to wall at this height.',
      gravityHeight: 'Gravity Height', jumpOut: 'Jump Out', fullHeight: 'Full Height', height: 'Height',
      jumpOutTip: "Gravity ends a little above the middle of the largest player, so a jump leaves the platform. The game's default human can't jump out at any height.",
      fullTip: 'Gravity goes up to the ceiling or the platform above, so nobody leaves by jumping.',
      label: { height: 'Set Gravity Height' },
    },
    // ---- the firing point (renderer/interior/firing-tool.ts)
    firing: {
      title: 'Firing Point', prompt: 'Click a place on the ship. Esc keeps the old point.',
      atStation: 'At Station', pick: 'Pick', place: ['Across', 'Along', 'Up'], on: (part: string) => `On ${part}`, lost: 'Its part was deleted', nowhere: 'There is no surface there.',
      label: { set: 'Set Firing Point' },
    },
    // ---- lane C: drawing and dragging
    place: {
      title: 'Room', shape: 'Shape', box: 'Box', round: 'Round', dome: 'Dome', width: 'Width', length: 'Length', height: 'Height', turn: 'Turn',
      prompt: 'Click to place the room.', nowhere: "There's nothing under the pointer to stand a room on.", label: { add: 'Add room' },
    },
    outline: {
      title: { room: 'Room by Corners', platform: 'Platform by Corners', walked: 'Walkable Area', ramp: 'Ramp Path', tube: 'Tube Path', gravity: 'Gravity Curve' },
      prompt: 'Click the corners. Enter: close. Backspace: remove last corner.', walked: 'Click the corners of the walkable area on the floor. Enter: finish.', path: 'Click the path. Enter: finish.',
      closed: 'Drag a corner to move it, or a side to bend it. Enter: create the room.', walkedClosed: 'Drag a corner to move it, or a side to bend it. Enter: finish.', bend: 'Drag a segment to bend it.',
      platform: 'Click the corners of the platform. Enter: close. Backspace: remove last corner.', platformClosed: 'Drag a corner to move it, or a side to bend it. Enter: create the platform.',
      makePlatform: 'Create Platform', noHost: 'A platform stands in a room, and there is none here.',
      noRoom: 'Select the room first.', waiting: "The room's shape is on its way.", offSurface: 'That place is off the surface being drawn on.',
      tooFew: 'An outline needs three corners or more.', shortPath: 'A path needs two points or more.', unfinished: 'Close the outline first: press Enter, or click the first corner.',
      piece: 'Add Piece', pieces: 'Pieces', pieceNumber: (n: number) => String(n), removePiece: 'Remove Piece', floor: 'Floor height', ceiling: 'Ceiling height', slope: 'Slope', slopeOf: { none: 'Off', floor: 'Floor', ceiling: 'Ceiling' },
      make: 'Create Room', finish: 'Finish', close: 'Close Outline', use: 'End Path', label: { walked: 'Draw walkable space', platform: 'Add Platform' },
    },
    shape: {
      title: 'Room from Model or Hull', from: 'Source', parts: 'Selected parts', hull: 'Hull interior', prompt: 'Click a hull part to make it a room. Shift+click: select several parts. Or click inside the hull.',
      /** A hull part's whole inside as a room: the one click, and its card. */
      pointAt: 'Click a hull part to make it a room. Shift+click: select several parts.',
      /** `insetAuto` stands in the empty field: the distance then goes by the part's width. */
      inset: 'Distance to Hull', insetTip: (near: string) => `How far people stay from the hull. Closer than ${near}, they can get out through some walls.`, insetAuto: 'Automatic',
      hasRoom: 'That part has a room already. It is selected.', /** With Mirror Rooms on. */ oneSide: 'No matching part on the other side.', seeThrough: 'From inside, one sees out through the hull.', stopsAt: (far: string) => `People stop up to ${far} from the hull.`, refit: 'Refit Walkable Space',
      /** Of a model: where people are to be, and what is there while it is worked out. */
      onModel: 'Model surface', onModelTip: 'Drydock finds where people can stand on it, by the down below.', nowhere: 'None', nowhereTip: 'A room only to look into. You can let people in later, on its card.',
      fits: 'The view shows where people will be.', takes: (n: number) => (Number(n) === 1 ? 'It takes 1 walkable part.' : `It takes ${Number(n).toLocaleString('en-US')} walkable parts.`), noStand: 'Nobody can stand on this model with that down. Choose another down, or draw where people walk.',
      curveGoes: 'The curve was put at the height of the middle of the model. Change it under Up.',
      pickParts: 'Click the parts that make up the room. Shift adds more.', picked: (n: number) => `${n} ${Number(n) === 1 ? 'part' : 'parts'} selected. They stay as they are.`, use: 'Create Room',
      clickInside: 'Click a floor inside the hull. Select a room, or press Page Up, to see inside.', looking: 'Looking at the space…',
      asIs: 'Use Hull Walls', asIsTip: "The hull's inside is the room. It can't be moved, and its walls take the light from outside.", line: 'Add Inner Walls', lineTip: "The hull's inner faces are copied as the room's own walls. They take the room's light.",
      space: 'Create Room Without Walls', spaceTip: 'The space shown becomes a room with no walls of its own.',
      noHull: "The hull's own faces can't be this room's walls here.",
      people: 'Walkable space', shown: 'Shown space', draw: 'Drawn', leaks: (n: number) => `The space has ${n} ${Number(n) === 1 ? 'opening, marked' : 'openings, marked'} in the view. People can get out there until a door or a wall closes ${Number(n) === 1 ? 'it' : 'them'}.`, label: { use: 'Create room' },
    },
    /** A line of places while it is drawn, in every tool that draws one (interior/line-end.ts). */
    line: {
      drawing: 'Double-click: finish. Right-click: pause.', right: 'Right-click: pause.',
      stopped: 'Paused. Enter: finish. Click the last corner: continue. Esc: cancel.',
      stoppedStop: 'Paused. Enter: create the lift. Click the last stop: continue. Esc: cancel.',
      stoppedFloor: 'Paused. Click the first floor: continue. Esc: start over.',
      end: 'End Path',
    },
    /** A corner's sides as they are drawn or dragged (interior/side-guide.ts). */
    sides: {
      figures: (length: string, deg: string) => `${length}, ${deg}°`,
      side: (length: string, deg: string) => `This side is ${length}, at ${deg}°.`,
      length: (typed: string, two: boolean) => (two ? `Length of the lit side: ${typed}.` : `Length: ${typed}.`),
      angle: (typed: string, two: boolean) => (two ? `Angle of the lit side: ${typed}°.` : `Angle: ${typed}°.`),
      tabAngle: 'Tab types an angle.', tabLength: 'Tab types a length.',
      noMeet: 'There is no corner with both of these. Change one of them, or press Backspace.',
      drag: 'Type a length, or press Tab and type an angle. Ctrl switches snapping on or off.',
    },
    split: {
      title: 'Split Room', prompt: 'Click a line across the room. Enter: split.', noRoom: 'Select the room to split.', modelStays: "The room's model stays whole. What is divided is where people walk.", notDrawn: "This room's walls are a model, so there is no outline to split.",
      more: 'Click to bend the line. Enter: split.', split: 'Split', needsLine: 'Click two points or more.', label: { split: 'Split room' },
    },
    drag: {
      move: (by: string) => `Moved ${by}`, turn: (deg: string) => `Turned ${deg}°`, up: (by: string) => `Moved up ${by}`,
      typeIt: 'Type an amount, Shift for fine steps, Ctrl to switch snapping on or off, Esc to call it off.',
    },
    fit: { outside: 'Outside the hull', headroom: (h: string) => `Lowest headroom ${h}`, overlaps: (name: string) => `Overlaps ${name}`, tooNear: (name: string) => `Too close to ${name}`, edge: 'Nothing holds people here' },
    bay: {
      title: 'Test Ship Fit', prompt: 'Choose a ship file, type a size, or choose a vehicle.', noRoom: 'Select the room to try it in.', craft: 'Test with', kinds: { file: 'Ship', box: 'Size', vehicle: 'Vehicle' }, file: 'Choose Ship…', chosen: (name: string) => `Trying ${name}.`,
      width: 'Width', length: 'Length', height: 'Height', vehicle: 'Vehicle', vehicles: { ground: 'Ground', water: 'Water', space: 'Space', rocket: 'Rocket' }, gear: 'Landing gear', gearDown: 'Gear down', gearUp: 'Gear up', wayIn: 'Approach', straight: 'Straight', drawn: 'Drawn', drawWay: 'Click the approach, from outside to the resting place. Enter ends it.',
      drag: 'Drag the ship to move it, or the dot by its bow to turn it.', noPlace: 'There is no place on this floor where it can rest, so no ship is shown.', back: 'Center', working: 'Trying…', gone: 'The ship file is no longer held. Choose it again.',
      lets: 'The game lets it in.', letsNot: (why: string) => `The game doesn't let it in: ${why}`, letsBut: (what: string) => `The game lets it in. ${what}`, pressEnter: 'End Path',
      why: { 'pivot-not-in-room': "its pivot isn't in the room.", 'no-floor': "It doesn't rest on the floor there.", 'starts-inside-hull': 'the approach starts inside the ship.', 'door-shut-on-line': 'The door has to be opened first.', 'line-blocked': 'something solid stands on the approach.', 'height-not-known': "The vehicle's height isn't known, so the ceiling isn't checked." },
      noHold: "The ship has no gravity module, so away from an atmosphere nothing holds it to the floor.",
      /** Before why it doesn't fit, where no place on the floor takes it and the one that comes nearest is shown. */
      noneOf: (n: number, where: string) => `The whole ship fits at none of ${n} places on the floor. At the nearest to fitting, ${where}`,
      fits: (gap: string) => `The whole ship fits, with ${gap} or more free all around.`, fitsNot: (where: string) => `The whole ship doesn't fit: ${where}`,
      touchesAtRest: 'it touches something where it rests, marked in the view.', nearAtRest: (gap: string) => `only ${gap} is free at the tightest place where it rests.`, touchesOnWay: (along: string) => `it touches something on the approach, ${along} from the start.`, nearOnWay: (gap: string, along: string) => `the approach gets too tight ${along} from the start, and ${gap} is left at the tightest place.`,
      launchers: (clear: number, all: number) => `${clear} of ${all} launchers have a clear way out.`,
      pivotOnly: (gap: string) => `The game checks only the ship's pivot. Whether the whole ship fits is Drydock's own check, with ${gap} kept free all around.`, standIn: "A stand-in size, as the vehicle's own isn't known yet.",
    },
    // ---- lane D: joints
    links: {
      prompt: {
        door: 'Click a wall for the door. Esc closes the tool.',
        opening: 'Click a wall, a floor or a ceiling for the opening. Esc closes the tool.',
        window: 'Click a wall for the window. Esc closes the tool.',
        picked: 'Click the parts of the door, then press Enter.',
        windowPicked: 'Select a hull or mesh part, then press Enter.',
      },
      door: 'Door', plainDoor: 'Plain', doorProp: 'Door prop', pickedDoor: 'Selected part', pickedTip: 'Click a door that is in the ship already, or the parts that should become one.',
      window: 'Window', wallWindow: 'On wall', fromShape: 'From shape', fromShapeTip: '3D window from a hull or mesh', needsShape: 'Select a hull or mesh part.', useWindow: 'Make Window',
      loftCanopy: 'Loft New Canopy', loftCanopyTip: 'Creates a new lofted canopy window and opens its cross-sections in Loft.',
      canopyOpacity: 'Opacity', canopyCutHull: 'Cut hull', canopyKeepSource: 'Keep original', canopyRoom: 'Room', canopyRoomNone: 'None',
      canopyStyle: 'Style', canopyStyles: { flush: 'Flush cutout', canopy: 'Raised canopy' },
      needsPicked: 'Click a door, or the parts of its leaf, first.', useIt: 'Use as Door', prop: 'Prop', noDoorProps: 'The prop library has no doors in it.',
      rimBarrier: 'Rim Barrier', rimBarrierTip: 'An unseen barrier keeps people from stepping off the rim of an opening to space. A ship comes in over it.',
      shape: 'Shape', shapes: { square: 'Straight', arched: 'Rounded top', round: 'Round' },
      width: 'Width', height: 'Height', lineUp: 'Align doors', lineUpTip: 'Moves a new door a little so that it is in line with another door of the room. Crew take fewer turns between doors in line.',
      inLine: 'In line with another door.', inMiddle: 'Middle of wall.', between: (a: string, b: string) => `${a} to ${b}`, outside: 'Outside', solid: 'the inside of the hull', noRoom: 'no room',
      cantCut: (why: string) => `This wall can't be cut: ${why} The connection is made all the same, and the hole is yours to make.`,
      canCut: 'The wall is cut to fit.', noWall: 'There is nothing to cut here.', hatch: 'This is a hatch in the floor. Add a ladder through it for people to use it.',
      nowhere: 'Point at a wall of a room, or at the floor beside it.', nothingBehind: "There's no room on the other side of this wall. Make that room first, or select a wall with the outside behind it.",
      /** The panel of the picked room's joints. */
      none: 'Nothing is joined to this room yet. Pull a hallway out of a wall, or take Opening on the shelf in Layout.',
      kinds: { door: 'Door', opening: 'Opening', window: 'Window', lift: 'Lift', ladder: 'Ladder', stairs: 'Stairs', slope: 'Ramp', entrance: 'Entrance' },
      to: (kind: string, where: string) => `${kind} to ${where}`, planned: 'Marked, not built yet.', gone: 'a room that is gone',
      /** What happens to a joint when the room moves. */
      follows: {
        stretches: 'The hallway stretches to follow when the room moves.', apart: 'Comes apart when only one of the two rooms moves.', along: 'Goes along when the room moves.',
        steps: 'Built again to fit when a floor moves.', stop: "The room's stop goes along when it moves.",
      },
      crew: 'Crew access', crewTip: 'Off, crew take another way. Players can still use it.',
      along: 'Distance from left', alongTip: "From the wall's left end to the middle, as seen from inside the room named first.", over: 'Height above floor',
      remove: 'Remove', join: 'Join', way: 'Reroute Hallway', slope: 'Ramp', stairs: 'Stairs', ladder: 'Ladder', lift: 'Lift',
      gap: (why: string) => `Not joined: ${why}`,
      /** Why two rooms are no longer joined. */
      gaps: {
        'far-end-gone': 'the room at the other end is gone.', 'not-a-corridor': "there is no hallway between the two rooms, so nothing stretched to follow.", edited: 'the part between them was changed by hand, and Drydock leaves it as it is.', 'no-wall': 'a room has no wall there anymore.', height: 'the floors are at different heights.',
        'too-short': 'there is too little wall or hallway left there.', 'turns-back': 'the hallway would turn back on itself.', 'too-narrow': 'the hallway would be too narrow for people.', 'through-room': 'another room is in the way.', 'through-hull': 'the hull is in the way.',
      },
      /** During a drag, on what follows. */
      stretches: 'Stretches', closes: 'Rejoined', builtAgain: 'Rebuilt', stopMoves: 'Lift stop moves too',
      /** Join rooms: the menu, and why an entry is gray. */
      joinTitle: 'Join rooms', twoOnly: 'Select two rooms, no more.', notBeside: "The two rooms don't share a stretch of wall wide enough. A hallway can join them.", noFacing: 'Neither room has a wall that faces the other.', beside: 'The two rooms touch, so a door or an opening joins them.',
      label: { add: { door: 'Add door', opening: 'Add opening', window: 'Add window', canopy: 'Make window' }, set: 'Change connection', remove: 'Remove connection', close: 'Join rooms', way: 'Reroute hallway' },
    },
    corridor: {
      prompt: 'Click two doorways, or click a path. Enter: finish.', next: 'Click the other doorway or the next corner. Backspace: remove last corner.', nextWay: 'Click the next corner. Enter: finish. Click the start: close into a ring. Backspace: remove last corner.',
      width: 'Width', height: 'Height', leg: 'Next segment', straight: 'Straight', curved: 'Curved', curvedTip: 'The next segment continues from the last one in a curve.', end: 'Finish Hallway', needsTwo: 'A hallway needs two places or more.',
      start: 'Start height', finish: 'End height', heightTip: "Over the hallway's own level. Ends at different heights make it slope.", roll: (n: number) => `Roll, segment ${n}`, rollTip: 'How far the hallway turns about its own length by the end of this segment, in degrees.', moved: (by: string) => `Moved ${by}`,
      hint: 'Drag the white dot to bend a segment, or a corner to move it.', leastBend: 'The tightest bend for this width', bendNeeds: (far: string) => `There is no room to curve into this doorway from here. The corner before it has to be about ${far} away, or the hallway narrower.`, noBend: "No curve leads into this doorway from here. First click a corner in front of the doorway, or set the segment to Straight.", way: 'Path',
      label: { add: 'Add hallway', bend: 'Bend hallway', roll: 'Roll hallway', height: 'Raise hallway', size: 'Resize hallway' },
    },
    steps: {
      prompt: 'Click one floor, then the other. Page Up, Page Down: change floor.', joins: { stairs: 'Stairs', ladder: 'Ladder', slope: 'Ramp', lift: 'Lift' }, second: (room: string) => `From ${room}. Click the other floor. Page Up, Page Down: change floor.`, kind: 'Kind', ladder: 'Ladder', stairs: 'Stairs', slope: 'Ramp', width: 'Width', riser: 'Maximum step height', riserTip: 'Each step is as high as the others, and none is higher than this.',
      noFloor: "There's no room's floor here.", from: (room: string, h: string) => `From ${room}, ${h} to climb.`, label: { add: { ladder: 'Add ladder', stairs: 'Add stairs', slope: 'Add ramp' } },
    },
    lift: {
      prompt: 'Click the floor by a wall for each stop. Enter: finish. Page Up, Page Down: change floor.', add: 'Click the floor by a wall for the new stop.', stop: (n: number, room: string) => `Stop ${n}: ${room}`, needsTwo: 'A lift needs two stops or more.', tooMany: 'A lift has 31 stops at most.', make: 'Create Lift',
      width: 'Car width', depth: 'Car depth', height: 'Car height', name: 'Name', nameTip: "The game's lift menu shows this name. It follows the room's name until you type one.",
      stops: 'Stops', addStop: 'Add Stop', removeStop: 'Remove Stop', showCar: 'Show Car', showCarTip: 'Draws the car at this stop. It is a look only: the design stays as it is.', crew: 'Crew access', crewTip: "Crew walk where they can. Turn this on where walking isn't reasonable.", players: 'For players. Crew walk.',
      oneWait: "All of a ship's lifts share one wait of 10 seconds between moves, so a second lift for crew moves them no faster.", noShaft: 'The car steps from stop to stop, so it needs no shaft.', remove: 'Remove Lift', nowhere: 'A stop stands at a wall. Point at a wall of a room, or at the floor beside it.',
      label: { add: 'Add lift', stops: 'Change lift stops', name: 'Rename lift stop', size: 'Resize lift car', crew: 'Set lift crew access', move: 'Move lift stop', remove: 'Remove lift' },
    },
    windowCard: {
      title: 'Window',
      editShape: 'Edit Shape',
      editShapeTip: 'Reshape this window in edit mode (Tab).',
      editLoftTip: 'Reshape this window cutter in Loft.',
      doneEditing: 'Done Editing',
      doneEditingTip: 'Leave edit mode (Tab).',
      opacity: 'Opacity',
      style: 'Style',
      styles: { flush: 'Flush cutout', canopy: 'Raised canopy' },
      room: 'Room',
      noRoom: 'None',
      cutHull: 'Cut hull',
      cutHullTip: 'Carve crossing hulls around this window.',
      cutsHull: 'Cuts crossing hulls',
      makeWindow: 'Make Window',
      makeWindowTip: 'Turn this hull or mesh part into a 3D window.',
      label: { opacity: 'Set window opacity', room: 'Set window room', cutHull: 'Set window hull cut', style: 'Set window style' },
    },
    entrance: {
      prompt: 'Click a hull wall, belly or roof where the entrance goes.',
      surface: 'Surface',
      surfaces: { auto: 'Auto', wall: 'Wall', hatch: 'Floor / Ceiling' },
      hatchNoRamp: 'Ramps and stairs need a vertical wall. Use Ladder or Hatch here.',
      width: 'Width', height: 'Height', drop: (h: string) => `${h} down to the ground when landed.`, level: 'At the ground when landed.', noGear: "The ship has no landing gear and no hull to stand on yet, so the ground isn't known.", blocked: 'Something is in the way down.',
      into: (room: string) => `Into ${room}`, noRoom: 'No room is behind it yet', tooFar: (room: string) => `${room} is too far behind the hull here. Move the room closer, or drag its wall toward the hull.`, needsRoom: 'No room is close enough behind this mark. Make or move one, then mark the entrance again.', noHull: 'Point at the hull.', marked: (n: number) => `Placeholder ${n}`,
      build: 'Build', unmark: 'Remove Placeholder', remove: 'Remove', down: 'Ground access', by: { none: 'None', ladder: 'Ladder', ramp: 'Ramp', stairs: 'Stairs' }, wayWidth: 'Width', withGear: 'Landing gear down only', hangar: 'Hangar door', hangarTip: 'Ships can open it by remote, from inside and from outside.', vehicles: 'Vehicle access',
      reaches: (by: string) => `The ${by} reaches the ground.`, short: (by: string) => `The ${by} doesn't reach the ground.`, noWay: 'No way down is built.',
      label: { mark: 'Add placeholder', unmark: 'Remove placeholder', build: 'Build entrance', remove: 'Remove entrance' },
    },
    // ---- lane E: walked space, gravity, the game's parts
    space: {
      people: 'Walkable space', walls: 'Same as walls', fitted: 'Fitted', drawn: 'Drawn',
      wallsTip: 'People can walk wherever the walls enclose, and it changes with them.',
      fittedTip: 'Drydock finds the floors of the model and lays the walkable space on them.',
      drawnTip: 'Draw where people can walk. The drawing takes the place of what is there now.',
      found: 'This room was made outside Drydock. Where people walk can be changed here once Drydock keeps track of it. Its parts stay as they are.',
      nobody: 'Nobody can walk in this room yet. Choose how people get a floor.',
      headroom: 'Headroom', headroomTip: 'People walk where at least this much is free over the floor.',
      slope: 'Maximum slope', slopeTip: 'Steeper places are left out.',
      fitting: 'Fitting…', coarse: 'A first, rough fit is shown. The exact one is on its way.',
      off: (h: string, kept: string, faces: number) => `The floor is off by ${h} at most, and ${kept} of it was kept. The fit has ${Number(faces) === 1 ? '1 face' : `${faces} faces`}.`,
      turned: 'Down turns in this room, so each walkable part is fitted along its own down. The view shows them all.',
      dropped: 'The design changed, so this fit was dropped.', noFit: 'There is no fit yet.', left: "You selected something else before pressing Apply, so the fit was dropped.",
      /** Why drawing the space by hand is the better way. */
      poor: {
        'little-floor': 'Much of the floor was too steep, too low or too narrow to keep.',
        'split-floors': 'No step joins the parts of the floor, so people need a ladder, stairs or a lift between them.',
        'rough-floor': "The model's floor is rough, so people will stand a little over or under it.",
        leaky: 'The model has holes, and the walkable space was closed across them.',
        'no-floor': "People couldn't stand anywhere on this model.",
        edge: 'People can fall out at some of its edges.',
      },
      poorEnd: 'You can use the fit as it is, or draw the walkable space yourself.',
      again: 'Refit', stop: 'Stop', drawInstead: 'Draw by Hand', useFit: 'Apply', leave: 'Cancel',
      /** What a room costs the game. Each count reads "12 walked parts", with "instead of 3" when a change is being shown. */
      cost: {
        number: (n: number) => Number(n).toLocaleString('en-US'),
        walkedParts: (n: number) => (Number(n) === 1 ? '1 walkable part' : `${Number(n).toLocaleString('en-US')} walkable parts`),
        walkedFaces: (n: number) => (Number(n) === 1 ? '1 face' : `${Number(n).toLocaleString('en-US')} faces`),
        pathSegments: (n: number) => (Number(n) === 1 ? '1 path segment' : `${Number(n).toLocaleString('en-US')} path segments`),
        instead: (now: string, was: string) => `${now} instead of ${was}`,
        /** As the game counts them, 1,000 to a KB: a single room is often under a megabyte. */
        bytes: (n: number) => (Number(n) < 1_000_000 ? `${(Number(n) / 1000).toFixed(Number(n) < 10_000 ? 1 : 0)} KB` : `${(Number(n) / 1_000_000).toFixed(1)} MB`),
        line: (counts: string) => `This room: ${counts}.`,
        /** A share from 0 to 1. */
        share: (x: number) => (Number(x) > 0 && Number(x) < 0.01 ? 'under 1%' : `${Math.round(Number(x) * 100)}%`),
        shipNow: (bytes: string, memory: string, parts: string) => `The whole ship: ${bytes}, ${memory} of the memory the game allows, and ${parts} of the parts.`,
        shipThen: (bytes: string, memory: string, parts: string) => `The whole ship would take ${bytes}, ${memory} of the memory the game allows, and ${parts} of the parts. No palette slot is used.`,
        over: "That is over the game's limit, so something else has to come out.",
        tip: 'Each walkable part is one more place the game looks through for everyone aboard, each time they move. Each path segment makes every crew route longer to work out. The counts say how much work that is. How a room feels to walk in can only be judged in the game.',
        counting: 'Counting what this would cost…',
        players: (patches: number | null) => `${patches === null ? 'So many walkable parts' : `${patches} walkable parts`} are too many for crew to find their way, so this room becomes one for players only in the same step. Crew Access lets crew in again.`,
      },
      label: { fit: 'Fit walkable space', walls: 'Set walkable space to walls', nowhere: 'Remove walkable space' },
    },
    gravity: {
      down: 'Down',
      tips: {
        flat: 'One down for the whole area.',
        out: 'People stand all around the inside, with their heads toward the middle.',
        in: 'People stand all around the outside, with their feet toward the middle.',
        floor: 'Down follows the floor wherever it slopes or twists.',
        curve: 'Draw a curve, and down goes to its nearest place, or away from it.',
        none: 'No gravity here. People float.',
      },
      found: "This room was made outside Drydock. Its gravity and light can be changed here once Drydock keeps track of it. Its parts stay as they are.",
      center: 'Center', point: 'Point', pointTip: 'For a ball: down turns every way.', line: 'Line', lineTip: 'For a ring or a tube: down turns around the line.',
      runs: 'Line direction', axes: ['Width', 'Length', 'Height'],
      place: ['Across', 'Along', 'Up'], dragIt: 'Drag its arrows in the view, or type its place in the room.', redraw: 'Redraw Curve',
      grip: 'Drag to move where down goes. Shift for fine steps.', moved: (by: string) => `Moved ${by}`,
      curveLost: 'Another room is selected now, so the curve was not used.',
      middle: 'Middle', nobody: 'Not walkable', nobodyTip: 'The middle belongs to no walkable part.', weightless: 'Weightless', weightlessTip: 'People can float through the middle. It takes one more walkable part.',
      turn: 'Degrees per part', turnTip: 'The game has one down for each part of a room (a patch). A larger turn makes fewer parts and costs the game less.',
      area: 'Area', rest: 'Rest of room', restTip: 'Every piece left over by the other areas.', areaOf: (n: number) => `Area ${n}`, areaTip: (pieces: string) => `Pieces: ${pieces}`,
      pieces: 'Separate Gravity Area…', lightPieces: 'Separate Light Area…', giveUp: 'Remove Area', areaMade: 'Now choose what sets this area apart.',
      dropped: 'The room changed, so what was being set for it was dropped.', left: 'The selection changed during the drag, so the gravity change was dropped.',
      pick: {
        title: 'Select pieces', prompt: 'Click the pieces that go together, in the view or by number. Enter makes an area of them.', piece: (n: number) => `Piece ${n}`,
        make: 'Create Area', none: 'Select a piece first.', all: 'Leave at least one piece for the rest of the room.',
      },
      light: 'Light', bright: 'Brightness', yes: 'Yes', no: 'No',
      shared: (names: string) => `The same light is on in: ${names}. A change here changes it there too.`,
      label: { gravity: 'Set gravity', light: 'Set light' },
    },
    // Drafts for the owner's text pass.
    light: {
      strength: 'Strength', strengthTip: 'How strong the lights are: 1 is as they glow, 2 twice that.', notAStrength: (most: number) => `Type a number from 0 to ${most}.`,
      bounce: 'Bounce light', bounceTip: 'Adds a little light from below, so that ceilings and the undersides of things are not black.',
      turned: 'Upright light', turnedTip: "The game's room light always comes from the ship's own up. This gives a room that is turned another way the light it would have upright.",
      dim: 'Set rooms to Dim', dimTip: 'A Bright room is lit evenly already, so baked light hardly shows in it. In a Dim one it stands out. Clear Baked Light gives the rooms their light back.', dimAlready: 'These rooms are Dim already.',
      found: (faces: number, parts: number) => (Number(faces) === 0 ? 'No face here gives light.' : `Light comes from ${Number(faces).toLocaleString('en-US')} ${Number(faces) === 1 ? 'face' : 'faces'} on ${Number(parts) === 1 ? '1 part' : `${parts} parts`}.`),
      foundTip: 'Every face with Self-lit at 50% or more counts as a light. Set it under Finish on the Surface tab.',
      bakeTip: "Writes the light into the glow of each corner. The game shows it whatever the room's own light is, so it stays on when the crew turn the room dark.",
      clearTip: 'Takes the baked light off again. Glow you painted since stays.', nothingBaked: 'No light is baked here.',
      baking: (percent: number) => `Baking: ${percent}%`, stop: 'Stop', stopped: 'The bake was stopped. Nothing was changed.', busy: 'This is still being worked out.',
      fixes: 'Bright spots', kinds: { window: 'Window', seat: 'Seat' }, made: 'This is made. Remove it with the button beside it.',
      wouldCost: (parts: number, faces: number, bytes: number) => `It adds ${lightCost(parts, faces, bytes)}.`, costs: (parts: number, faces: number, bytes: number) => `It takes ${lightCost(parts, faces, bytes)}.`,
      makeThese: 'Create Selected', makeTheseTip: 'Makes the ticked ones, as one undo step. The view shows where each goes.', noneTicked: 'Tick a window or a seat first.',
      takeAway: 'Remove', takeAwayTip: 'Everything this changed is as it was before.',
      label: { bake: 'Bake room light', clear: 'Clear baked light', fixes: 'Add bright spots', remove: 'Remove bright spot' },
    },
    kept: {
      follows: 'Follows the room', painted: 'Painted', yours: 'Edited', notMade: 'Made elsewhere', gone: 'Deleted',
      again: 'Let Drydock keep this again', againTip: 'Drydock makes it again to suit the room, and what was changed by hand is lost. Undo brings it back.', bringBack: 'Restore',
      refit: 'Refit to Room', refitNote: 'Makes the whole walkable space again in place of what was changed.',
      showMe: 'Show', part: (id: number) => `Part ${id}`, ofLink: 'Selected connection',
      more: (n: number) => `${n} more were changed by hand.`,
      many: (what: string, n: number) => `${what}: ${Number(n).toLocaleString('en-US')}`,
      surface: (of: 'floor' | 'ceiling' | 'wall', piece: number, wall: number | null) => `${{ floor: 'Floor', ceiling: 'Ceiling', wall: 'Wall' }[of]}${wall === null ? '' : ` ${wall}`} of piece ${piece}`,
      edge: (piece: number, wall: number) => `Edge barrier, wall ${wall} of piece ${piece}`,
      jobs: {
        walked: 'Walkable space', surfaces: 'Floors, walls and ceilings', light: 'Light', edge: 'Edge barriers', sight: 'Sight blockers', solid: 'Object barriers',
        doorway: 'Doorway', path: 'Crew paths', lining: 'Opening lining', steps: 'Steps', use: 'Equipment parts', aboard: 'Outer barrier',
      },
      tips: {
        walked: 'Rebuilds the invisible volume where players can walk and breathe.',
        surfaces: 'Rebuilds the plain floor, wall, and ceiling meshes for this room.',
        light: 'Restores the invisible room lighting marker so this room is lit in game.',
        edge: 'Rebuilds the invisible barriers that keep players from falling off edges.',
        sight: 'Rebuilds the invisible panels that block line of sight.',
        solid: 'Rebuilds the invisible blockers around solid hull parts.',
        doorway: 'Rebuilds the doorway frame and threshold parts.',
        path: 'Rebuilds the crew walk paths for this room.',
        lining: 'Copies the room inner wall mesh from the hull again.',
        steps: 'Rebuilds the steps or ramp parts.',
        use: 'Rebuilds the working parts behind room equipment.',
        aboard: 'Rebuilds the outer barrier shell.',
      },
      restoredLight: (room: string) => `Restored lighting marker for ${room}.`,
      label: { again: 'Reset part', back: 'Restore part', refit: 'Refit walkable space to room' },
    },
    /** The kinds of parts only the game reads, as the legend, the lists and a hover name them. */
    game: { walked: 'Walkable space', path: 'Crew path', barrier: 'Barrier', hullVoid: 'Hull cutout', switch: 'Switch point', seat: 'Berth or post', clearHull: 'See-through hull', volume: 'Volume hull' },
    /** The switch over all tabs, View › Show Game Parts (view/part-flags.ts). */
    gameParts: {
      /** Turned on: what shows now, as a list of `many`. */
      shown: (list: string) => `Now showing: ${list}.`,
      none: 'This design has no game parts yet.',
      many: {
        walked: (n: number) => `${n} ${Number(n) === 1 ? 'walkable space' : 'walkable spaces'}`,
        path: (n: number) => `${n} ${Number(n) === 1 ? 'crew path' : 'crew paths'}`,
        barrier: (n: number) => `${n} ${Number(n) === 1 ? 'barrier' : 'barriers'}`,
        hullVoid: (n: number) => `${n} ${Number(n) === 1 ? 'space cut from the hull' : 'spaces cut from the hull'}`,
        switch: (n: number) => `${n} ${Number(n) === 1 ? 'switch point' : 'switch points'}`,
        seat: (n: number) => `${n} ${Number(n) === 1 ? 'berth or post' : 'berths and posts'}`,
        clearHull: (n: number) => `${n} see-through ${Number(n) === 1 ? 'hull part' : 'hull parts'}`,
        volume: (n: number) => `${n} ${Number(n) === 1 ? 'part' : 'parts'} added for volume`,
      },
      /** Turned off with some of them picked, or with one open in edit mode. */
      dropped: (n: number) => (Number(n) === 1 ? 'The game part you had selected is out of sight now, so it is no longer selected.' : `The ${n} game parts you had selected are out of sight now, so they are no longer selected.`),
      leftEdit: 'Edit mode closed, as its part is out of sight now. View › Show Game Parts shows it again.',
      /** A picked hull part lost its last visible face. */
      lingers: 'Nobody can see this hull part any more, so it counts as a game part. It goes out of sight when you select something else; View › Show Game Parts shows it.',
      /** Something picked parts that aren't shown: one just added, say. */
      cantPick: (n: number) => (Number(n) === 1 ? 'Only the game reads this part, so it stays out of sight. View › Show Game Parts shows it.' : 'Only the game reads these parts, so they stay out of sight. View › Show Game Parts shows them.'),
      /** After a move, a change, a copy or a delete: parts out of sight inside the parts it was about stayed as they were. `on`: game parts show, so these are parts nothing draws. */
      left: (n: number, how: 'changed' | 'copied', on: boolean) => {
        const one = Number(n) === 1;
        const what = one ? '1 part out of sight inside' : `${n} parts out of sight inside`;
        const did = how === 'copied' ? (one ? "wasn't copied" : "weren't copied") : 'stayed as before';
        return `${what} ${did}. To take ${one ? 'it' : 'them'} too, ${on ? '' : 'turn on View › Show Game Parts and '}select ${one ? 'it' : 'them'} in the parts list${on ? '' : ' or with a box'}.`;
      },
      /** Edit mode on a crew path or ladder: as it opens, and a menu that works on faces. */
      pathEnds: "Drag either end of the path. Close to another path's end it joins that end.",
      pathOnly: 'A path has only its two ends to move.',
      hiddenOnly: 'Only game parts are hidden. View › Show Game Parts brings them into view first.',
      lockedOnly: 'Only game parts are locked. View › Show Game Parts brings them into view first.',
      /** Under the parts list while they are out of sight, with the button beside it; and when the filter fits only them. */
      notListed: (n: number) => (Number(n) === 1 ? "1 part only the game reads isn't listed." : `${n} parts only the game reads aren't listed.`),
      onlyThese: (filter: string, n: number) => `No part you can see matches "${filter}". ${n} ${Number(n) === 1 ? 'game part does' : 'game parts do'}.`,
      show: 'Show',
      showTip: 'Turns on View › Show Game Parts, on every tab.',
      /** A row's or a hover's word on one: its kind (`game`), and what it is for. */
      tips: {
        walked: 'People can walk inside this space. Its bottom is their floor.',
        path: 'The crew walk along this line.',
        barrier: "People can't pass this, and nobody sees it.",
        hullVoid: 'The game treats the hull as open here.',
        switch: 'People stand near this point to work the door.',
        seat: 'A crew member starts or stands here.',
        clearHull: 'Every face of this hull is see-through, so nobody sees it.',
        volume: 'This adds volume to the ship and nothing to its looks.',
      },
    },
  },
  /**
   * The Systems workspace (Systems S1 Task 5): the chosen quality, the volume sliders, the module pickers and the game's
   * report. Draft for the owner's text pass. Makers take figures already grouped by the page ("1,250,000").
   */
  /**
   * The Ship section of the Systems tab: the fields of the game's Design Properties dialog that are neither module nor volume.
   * Draft for the owner's text pass.
   */
  shipPage: {
    head: 'Ship',
    name: 'Name',
    nameTip: 'The name the game shows for this design. At most 30 characters, without / \\ : ! | % < > or &.',
    noName: "This ship has no name yet. The game won't finalize it without one.",
    nameTrouble: (why: string) => `Not saved in the design yet: ${why}.`,
    description: 'Description',
    descriptionTip: 'What the game shows when someone looks at the design. Bold text, colors and the like that were set in the game stay as long as you leave the words alone.',
    structure: 'Structure',
    /** By the game's number. */
    structureIs: {
      1: 'Flies between stars. It needs an Engineer station with an FTL drive.',
      2: 'Has no FTL drive, so it stays in its solar system or travels aboard another ship.',
      4: 'Is built in orbit and stays there. Small maneuver drives are enough.',
    } as Readonly<Record<number, string>>,
    unfit: {
      noFtlDrive: 'This ship has no FTL drive, so Finalize would refuse it as a Starship.',
      noFtlVolume: 'The FTL drive has no volume yet, so Finalize would refuse this ship as a Starship. Give it some under Volumes and modules.',
      hasFtl: 'This ship has an FTL drive. The game takes it as a Spaceship but lists it among ships that have none.',
      lands: 'This ship has landing gear or an entrance at the ground. A Station never lands.',
    } as Readonly<Record<'noFtlDrive' | 'noFtlVolume' | 'hasFtl' | 'lands', string>>,
    structureOdd: "This design is stored as a hull without drives, which can't be chosen in the game's own designer. Choose what it is.",
    instead: (name: string) => `Change to ${name}`,
    streamlining: 'Streamlining',
    /** By the game's number. */
    streamliningIs: {
      0: "Safe up to 152 m/s in a home world's air. Water takes 2% of its hits every second. Very dense air, as many gas giants have low down, destroys it in about ten seconds.",
      1: "Safe up to 215 m/s in a home world's air, and in air of any density. Water takes 2% of its hits a minute.",
      2: 'Safe up to 240 m/s. Floating on water costs 1% of its hits an hour, but more than 3 m down it is 2% a minute.',
      3: 'Safe up to 263 m/s. Water costs 1% of its hits an hour at any depth.',
    } as Readonly<Record<number, string>>,
    mass: (tons: string) => `This ship: ${tons} t`,
    massAndHits: (tons: string, hits: string) => `This ship: ${tons} t, ${hits} structural hits`,
    landing: 'Preferred landing orientation',
    landingTip: 'How the ship stands when it lands. Stations never land.',
    landings: { 0: 'Belly down', 1: 'Tail down' } as Readonly<Record<number, string>>,
    orbit: 'Preferred orbit orientation',
    orbitTip: 'Which way a Station is turned toward the planet when it is put in orbit.',
    orbits: {
      0: 'Random', 1: 'Upright', 2: 'Upside down', 3: 'Nose down', 4: 'Tail down', 5: 'Port side down', 6: 'Starboard side down',
    } as Readonly<Record<number, string>>,
    npcCrew: 'NPC Crew',
    npcCrewAuto: 'Auto',
    npcCrewTip: 'NPC crew count from 0 to 120, or Auto.',
    /** The undo steps' names. */
    label: {
      name: 'Set ship name',
      nameFromFile: 'Set ship name from file',
      description: 'Set description',
      structure: (name: string) => `Structure: ${name}`,
      streamlining: (name: string) => `Streamlining: ${name}`,
      landing: (name: string) => `Landing orientation: ${name}`,
      orbit: (name: string) => `Orbit orientation: ${name}`,
      npcCrew: (count: string) => `NPC Crew: ${count}`,
    },
    namedFromFile: (name: string) => `The ship had no name, so it is now called ${name}, after its file. Undo takes the name off again.`,
  },
  systems: {
    tab: 'Systems',
    badQuality: 'The quality is a whole number from 1 to 255.',
    noProps: "This design's properties can't be read, so there are no systems to show.",
    working: 'Working out the numbers...',
    failed: (why: string) => `The numbers couldn't be worked out. ${why}`,
    /** The header: the chosen quality, the design's own minimum quality, and the comparison. */
    quality: 'Chosen quality',
    qualityTip: 'Every figure here is worked out at this quality, from 1 to 255, and the ship flies at it in Preview. It is saved with the design. The minimum quality stays as it is.',
    minQuality: 'Minimum quality',
    minQualityHelp: 'Saved in the design file. The game checks the design at this quality when it is finalized.',
    minQualityTip: 'The game checks the design at this quality when it is finalized. It is saved in the file.',
    showAtMin: 'Show at minimum quality',
    showAtChosen: 'Show at Chosen Quality',
    raiseMin: (q: string) => `Set minimum quality to ${q}`,
    raiseMinTip: 'Finalize then checks the design at this quality, and the ship can only be built from parts this good or better.',
    shownAtMin: (min: string) => `The numbers are shown at minimum quality ${min}. The chosen quality is unchanged.`,
    gapHead: (q: string, min: string) => `At Q${q} this design passes, but at minimum quality ${min} Finalize would refuse it:`,
    /** The half Volumes and modules. */
    hullVolume: 'Hull volume',
    hullFigure: (m3: string) => `${m3} m³`,
    byGrid: 'Counted from the grid points.',
    byOutlines: 'Counted from the hull outlines.',
    byBox: 'Counted from the box around the hulls.',
    byOldPlan: 'Taken from the Old Plan.',
    shareOfBox: (pct: string) => `${pct}% of the box around the hulls.`,
    storedDiffers: (stored: string, measured: string) => `The file holds ${stored} m³. The next save writes ${measured} m³.`,
    zeroParts: (n: number) => (n === 1 ? '1 Hull part adds no grid points.' : `${n} Hull parts add no grid points.`),
    noHull: 'This design has no hull volume yet. Add a Hull part to set volumes.',
    notComputed: "The hull volume isn't worked out because a hull reaches past the 800 m limit. Bring it back in to set volumes.",
    frameworkTip: "Framework takes whatever the other systems leave, as in the game. Dragging it down on its own does nothing, because the volume has nowhere else to go. Raise another slider to take from it.",
    sliderTip: (name: string) => `${name} volume in cubic meters. Typed values are held between 0 and the hull volume.`,
    spare: (m3: string) => `${m3} m³ isn't given to any system yet. The game's designer puts spare volume into the framework.`,
    spareMove: (from: string, to: string) => `Framework ${from} m³ to ${to} m³`,
    apply: 'Apply',
    over: (total: string, hull: string) => `Allocated ${total} m³ of ${hull} m³`,
    overWhy: "Drydock's Finalize refuses volumes above the hull volume. Fit them to the hull, or make the hull bigger.",
    fit: 'Fit to hull volume',
    finalizeTip: 'Checks the design, works on a copy to add volume, and writes the final copy beside the design. The design itself is never changed.',
    /** The row figures a slider's own system gives. */
    berths: (n: string) => `${n} cryo berths`,
    /** Every module of the ship, in one section under the sliders. */
    modules: 'Modules',
    /** At a slider whose module is missing or doesn't fit: a click goes to it, under Modules. */
    lacksModule: 'No module',
    wrongModule: 'Wrong module',
    lacksModuleTip: 'Opens its choices, under Modules.',
    /** At a slider nothing on the ship can have a module for. */
    lacksStation: 'No station',
    slots: {
      cnc: 'Command and Control',
      hull: 'Hull',
      lifeSupport: 'Life Support',
      maneuverDrive: 'Maneuver Drive',
      powerPlant: 'Power Plant',
      capacitor: 'Capacitor',
    },
    slotTip: (slot: string) => `The ${slot} module of the design. Swapping it is one undo step.`,
    /** The stations, consoles and turrets that hold a module, by what they do. */
    places: { ftl: 'FTL drive', bay: 'Bay', sensors: 'Sensors', shields: 'Shields', transporter: 'Transporter', medic: 'Medic', turret: 'Turrets' } as const,
    placeTip: (place: string) => `${place}: click to choose the module. Swapping it is one undo step.`,
    placeCount: (place: string, n: number) => `${place} (${n})`,
    kindAt: (station: string, module: string) => `${station}: ${module}`,
    moduleKinds: (n: number) => `${n} kinds of module`,
    kindAll: (n: number) => `All ${n}`,
    kindAllTip: 'A module you choose below goes into every one of them.',
    /** Those picked in the view, while the ship has more of them. */
    kindPicked: (n: number) => (n === 1 ? 'Selected' : `${n} selected`),
    kindOf: (n: number, module: string) => `${n} × ${module}`,
    /** What changes, in a row and in the report: "206 to 231". */
    fromTo: (was: string, now: string) => `${was} to ${now}`,
    sliderFine: 'Hold Shift while you drag to move it ten times finer.',
    /** Over what a drag changes that no slider's row shows. */
    changesHead: 'Other changes',
    toNameTip: 'Goes to the name, under Ship.',
    /** A ship whose volumes are all 0. */
    starterWhy: "No system has any volume yet, so the ship can't fly.",
    starterSet: 'Set starter volumes',
    starterTip: "Gives each system enough for the hull, the stations and the berths this ship has now, going by the checks Finalize makes. What is left goes to the framework. It is one undo step.",
    starterDone: 'The ship has its first volumes. Move the sliders until it flies the way you want.',
    /** What the hull has no room for, by system names; `slow`: the report would call its acceleration SLOW. */
    starterShort: (systems: string, slow: boolean) =>
      `The ship has its first volumes, but the hull has too little volume for: ${systems}. The hull's own size counts: for more volume, make the hull larger.${slow ? ' The ship also stays slow, under 200 m/sec²: raise the maneuver drive too.' : ''}`,
    starterSlow: 'The ship has its first volumes, but it stays slow, under 200 m/sec². Raise the maneuver drive, and lower a system that can spare the volume if none is left. A larger hull makes the ship heavier, and slower.',
    starterNone: 'There is no hull volume to share yet. Add a Hull part first.',
    /** At the foot of the sliders, with such a part picked: the way to what the half Ship shows of it. */
    turretInShip: 'Firing Map',
    padsInShip: 'Transporter Pads',
    fullReport: 'Full report',
    fullReportTip: "The game's whole report, beside the sliders. Lines that change while you drag say from what to what.",
    closeReport: 'Close',
    /** A bay or FTL drive row: its name, numbered only when the design has more than one; the station it sits on goes in the tip and the second line. */
    rowName: { bay: 'Bay', ftl: 'FTL drive' },
    rowNumbered: (name: string, n: number) => `${name} ${n}`,
    rowStation: (station: string) => `On ${station}`,
    noModule: 'None',
    /**
     * The module row of a station, console or turret (Systems S2 Task 3), in the Systems panel and the View's item panel.
     * Draft for the owner's text pass.
     */
    partModule: {
      head: 'Module',
      current: 'Current module',
      none: 'None',
      optionTip: 'Point at it to see what would change. A click fits it, as one undo step.',
      many: (n: number) => `${n} parts are selected. They change together.`,
      mixed: "These parts belong to different systems, so they can't swap together. Select one kind at a time.",
      notCounted: (first: string) => `The ship uses the module of ${first}, so a swap here changes nothing yet.`,
      notCountedGame: 'The game picks between two such stations in an order of its own, which can differ from this one.',
      oldTurret: "This turret was saved by an older version of the game, which kept no module for it. There is nothing to swap.",
      pads: 'Pads',
      padsTip: 'How many people it can send or bring at once. Up to 255.',
      padsHelp: "Each pad is a spot on the floor for one person, and takes one unit from the capacitor each time. New pads go on the free floor of the station's room. The pads themselves are not drawn, so model something to stand on.",
      padsLabel: (n: number) => (n === 1 ? 'Set 1 transporter pad' : `Set ${n} transporter pads`),
      noneFitted: 'No module is fitted yet. The part was added without one.',
      label: (name: string, count: number) => (count === 1 ? `Swap the module to ${name}` : `Swap the modules of ${count} parts to ${name}`),
      gone: 'The part is gone.',
    },
    /** The Crew section, under the volumes: who crews the ship. Draft for the owner's text pass. */
    crew: {
      /** Draft for the owner's text pass: shown in place of the Crew section while its checks run, which takes seconds on a large ship. */
      working: 'Working out who crews the ship. This follows the checks, which can take a few seconds on a large ship.',
      /** Draft for the owner's text pass: `why` is the reason the checks gave. */
      failed: (why: string) => `Who crews the ship can't be worked out now. ${why}`,
      fliesYes: 'The ship can fly itself. Its navigator, helm and engineer stations all have crew who can reach them.',
      /** `jobs` are the missing jobs in lower case, one to three: "no helm station", "no navigator or helm station", "no navigator, helm or engineer station". */
      fliesMissing: (jobs: readonly string[], parts: string) => `The ship can't fly itself yet. It has no ${jobs.length < 2 ? jobs.join('') : `${jobs.slice(0, -1).join(', ')} or ${jobs.at(-1)}`} station. Add ${parts}.`,
      fliesReach: "The ship can't fly itself yet. Each flight job has a station, but crew can't reach all of them. Crew reach a station by a berth beside it, a clear line from a berth, or walk paths.",
      officerReady: 'An officer can run the ship\'s orders from a command seat.',
      officerNone: (seats: number, berths: number) =>
        `No officer runs the orders, which is fine. An officer is optional. It takes a command seat and an officer berth, and this ship has ${seats} and ${berths}.`,
      jobs: {
        navigator: 'Navigator', helm: 'Helm', engineer: 'Engineer', command: 'Command', fireControl: 'Fire control', shields: 'Shields', sensors: 'Sensors',
        transporter: 'Transporter', medic: 'Medic', powerRelay: 'Power relay', turret: 'Turret',
      } as const,
      jobPart: { navigator: 'a Navigator Station', helm: 'a Helm Station', engineer: 'an Engineer Station' } as const,
      stations: 'Stations',
      noStations: 'This ship has no stations, consoles or turrets yet.',
      rowRoom: (room: string) => `in ${room}`,
      rowTip: (name: string) => `Select ${name} and show it in the view.`,
      rowNoModule: 'No module',
      rowProblems: (n: number) => (n === 1 ? '1 problem' : `${n} problems`),
      bays: (crewed: number, of: number) => (of === 0 ? 'This ship has no weapon bays.' : `Bays crewed: ${crewed} of ${of}`),
      transporter: (pads: number, range: string) => `Transporter: ${pads} ${pads === 1 ? 'pad' : 'pads'}, range ${range} m`,
      transporterNeeds: (list: string) => `It still needs ${list}.`,
      needs: { module: 'a transporter module', pads: 'transporter pads', sensors: 'a sensor station with a module', operator: 'a reachable station' } as const,
      berths: 'Berths',
      berthKinds: { captain: 'Captain', officer: 'Officer', crew: 'Crew', passenger: 'Passenger', troop: 'Troop', cryo: 'Cryo' } as const,
      lifeSupport: (n: number) => `Life support keeps ${n} ${n === 1 ? 'person' : 'people'}.`,
      lifeSupportUnknown: "Drydock has no figures for this life support module.",
      doors: 'Doors',
      noDoors: 'No doors.',
      doorKinds: { hull: 'Hull', remote: 'Remote', lift: 'Lift', launcher: 'Launcher' } as const,
      doorLine: (n: number, kinds: string) => (kinds === '' ? `${n} ${n === 1 ? 'door' : 'doors'}` : `${n} ${n === 1 ? 'door' : 'doors'}: ${kinds}`),
      selectedTip: 'Selects this part and shows it in the view.',
    },
    /** The report. */
    report: (q: string) => `Report at Q${q}`,
    copyReport: 'Copy report',
    reportCopied: 'The report was copied.',
    typedUnclear: 'The dots or commas in that number are unclear. Type whole cubic meters, with commas if you like, as in 1,250,000. Nothing was changed.',
    reportNone: 'There is no report to show for this design.',
    drydockLine: "Drydock's own line. The game's report doesn't print it.",
    previewHead: 'Changes at pointer',
    previewNone: 'No report line changes.',
    previewChanged: (now: string, was: string) => `${now} (was ${was})`,
    previewAdded: (now: string) => `New: ${now}`,
    previewGone: (was: string) => `Gone: ${was}`,
    /** A check the previewed change would start or clear, by its title. */
    previewStarts: (title: string) => `Starts: ${title}`,
    previewClears: (title: string) => `Clears: ${title}`,
    sections: {
      hull: 'Hull',
      engineering: 'Engineering',
      fuel: 'Fuel',
      sensors: 'Sensors',
      shields: 'Shields',
      weapons: 'Weapons',
      /** Draft for the owner's text pass: the game's own heading is CREW. */
      crew: 'Crew',
      damage: 'Damage Control',
      quarters: 'Quarters and Hold',
    },
    /** The names of the undo steps. */
    label: {
      starter: 'Set starter volumes',
      volume: (name: string) => `Set ${name} volume`,
      apply: 'Apply spare volume',
      fit: 'Fit volumes to the hull',
      module: (slot: string, name: string) => `Swap the ${slot} module to ${name}`,
      minQuality: 'Set minimum quality',
    },
  },
  /**
   * The final copy, Name.final.SoH, written beside the design (Systems S1 Task 7). `file` is the final copy's name and
   * `name` the design's. Draft for the owner's text pass.
   */
  /**
   * Weapons in Systems with a turret picked: the map of where it can shoot (renderer/systems/turret-view.ts). Draft for
   * the owner's text pass.
   */
  turretMap: {
    head: 'Firing map',
    stateLabel: 'Ship state',
    states: { flight: 'In flight', landed: 'Landed', stored: 'As stored' } as const,
    stateTip: 'In flight: gear up and doors shut. Landed: gear down and doors open. As stored: gear and doors as the file has them. The view keeps showing the ship as stored.',
    stop: 'Stop',
    run: 'Run again',
    working: 'Working out where this turret can shoot.',
    refining: 'This first map is coarse. A finer one is on its way.',
    stopped: 'Stopped before there was a map.',
    stoppedCoarse: 'Stopped. This is the coarse map.',
    old: 'The ship changed, so this map is out of date. Run it again.',
    mapLabel: "Map of this turret's shots, with turn across and tilt up. Arrow keys turn the gun, Shift with an arrow turns it farther, Home shows it as modeled, and Escape puts it back.",
    legend: { clear: 'Clear', hits: 'Hits the ship', held: 'Crew hold fire' } as const,
    ways: { forward: 'forward', aft: 'aft', port: 'port', starboard: 'starboard', up: 'up', down: 'down' } as const,
    tiltTick: (deg: number) => (deg > 0 ? `+${deg}°` : `${deg}°`),
    turnWords: (deg: number) => (deg === 0 ? 'Turn 0°' : `Turn ${Math.abs(deg)}° ${deg > 0 ? 'left' : 'right'}`),
    tiltWords: (deg: number) => (deg === 0 ? 'level' : `tilt ${Math.abs(deg)}° ${deg > 0 ? "toward the mount's side" : "away from the mount's side"}`),
    cell: (turn: string, tilt: string, way: string, what: string) => `${turn}, ${tilt}, pointing ${way}: ${what}.`,
    cellHint: 'Point at the map, or use the arrow keys on it, to turn the gun there.',
    cellClear: 'clear',
    cellHits: (part: string, ft: string) => `hits ${part}, ${ft} ft from the muzzle`,
    cellHeld: (part: string | null) => (part === null ? 'crew hold fire' : `crew hold fire because of ${part}, and a player's shot passes`),
    percent: (n: string) => `${n}%`,
    underOne: 'under 1%',
    player: (clear: string, hits: string) => `A player can aim anywhere: ${clear} clear, ${hits} hits the ship.`,
    crew: (clear: string) => `Crew fire only on the mount's side, inside the dashed line: ${clear} clear.`,
    crewNever: "The gun never points to the mount's side, so crew never fire it.",
    blockersHead: 'Obstructions',
    blockersNone: 'Nothing on the ship is in the way.',
    blocker: (part: string, share: string) => `${part}: ${share}`,
    blockerTip: 'Outlines this part in the view.',
    note: 'Only energy turrets can hit their own ship. Mesh parts stop no shot.',
    gone: 'a part that is gone',
  },
  finalize: {
    noFile: 'Save the design to a file first. The final copy is written beside it.',
    unsaved: 'Save your changes first. The final copy is made from the design as it is saved.',
    designChanged: (name: string) => `${name} changed on disk after Finalize looked at it, so no final copy was written. Run Finalize again.`,
    notAllowed: (file: string) => `Drydock may not write ${file} for this design, so no final copy was written.`,
    link: (file: string) => `${file} is a link to somewhere else, so Drydock left it alone and wrote no final copy.`,
    notAFile: (file: string) => `${file} is a folder or some other item, not a file, so no final copy was written.`,
    changedAsk: (file: string) => `${file} was changed outside Drydock since Drydock wrote it. Replace it with the new final copy?`,
    changedDetail: 'If you edited the final copy in the game designer or another tool, those changes are lost when it is replaced.',
    replace: 'Replace',
    keep: 'Keep Old Copy',
    kept: (file: string) => `${file} was kept as it is, and no new final copy was written.`,
    writeFailed: (file: string, why: string) => `${file} couldn't be written. ${why} The old final copy, if there was one, is as it was.`,
    busy: 'A final copy of this design is being written already.',
    unreadable: (file: string, why: string) => `${file} couldn't be read, so Drydock didn't replace it. ${why}`,
    stopped: 'Finalize was stopped. Nothing was written.',
    /** Finalize on a design opened from a final copy: the same words finalize_design gives. */
    isFinalCopy: (name: string) => `${name} is a final copy already, so it isn't finalized again. Open the design it was made from and finalize that one. Nothing was written.`,
    /** Save or Save As to a name ending in .final.SoH: that name is kept for Finalize's copy. */
    notForSave: (file: string) => `${file} wasn't saved. Names ending in .final.SoH are kept for the final copy Finalize writes, so choose another name for the design.`,
    running: 'Finalize is running on this design already. Wait for it to end, or stop it.',
    /**
     * Finalize in the Launch column, three stages: what refuses it, the pass on a copy, the file and the library. Draft for the
     * owner's text pass. Makers take figures already grouped by the page ("1,250,000").
     */
    title: (name: string) => `Finalize ${name}`,
    close: 'Close',
    saveAsk: (name: string) => `Finalize works on the saved design. Save ${name} first?`,
    saveAskDetail: 'The final copy is made from the saved file. Your working design stays as it is.',
    saveFailed: "The design wasn't saved, so Finalize didn't start. Nothing was written.",
    cancelled: 'Finalize was canceled. Nothing was written.',
    closedAfterWrite: (file: string) => `Finalize is closed. ${file} was written.`,
    checking: 'Checking the design...',
    checkFailed: (why: string) => `The checks couldn't run. ${why}`,
    refusalsHead: 'Problems blocking Finalize',
    refusalsFollow: 'This list follows the design as you fix it.',
    show: 'Show',
    moreRows: (n: number | string) => (n === 1 ? '1 more problem blocks Finalize.' : `${n} more problems block Finalize.`),
    openChecks: 'Show All Problems',
    /** Under the Fit to hull volume row: who refuses. */
    fitNote: "Drydock's Finalize refuses volumes above the hull volume.",
    passHead: 'The pass works on a copy. The design stays as it is.',
    step: {
      design: 'Checking the design',
      offset: 'Looking for an offset to add volume',
      framework: 'Fitting the volumes',
      check: 'Checking the copy',
    },
    stepOf: (name: string, n: number | string, of: number | string) => `${name}, step ${n} of ${of}`,
    stepWithin: (name: string, n: number | string, of: number | string, done: number | string, total: number | string) => `${name}, step ${n} of ${of} (${done} of ${total})`,
    stop: 'Stop',
    stale: 'Updating the copy...',
    again: 'Restart',
    restarted: 'The design changed, so Finalize started over.',
    offsetMoved: (by: string, gain: string) => `Moved the whole ship by ${by}: +${gain} m³. The grid points decide the volume here, so a move under a meter adds some.`,
    offsetNextBest: (used: string, best: string) => `The best offset would add a check problem, so the next best was used: +${used} m³ instead of +${best} m³.`,
    offsetNone: 'The ship stays where it is.',
    volumeAfter: (after: string, before: string) => `Hull volume after: ${after} m³ (was ${before} m³)`,
    frameworkAfter: (from: string, to: string) =>
      from === to ? `Framework on the copy: ${from} m³, as it was.` : `Framework on the copy: ${from} m³ to ${to} m³. The gain goes to the framework.`,
    checksClean: 'Checks on the copy: nothing stops it, goes wrong in play or looks wrong.',
    /** Over the problems of the copy, a line a cause in the groups of the list of problems. */
    checksHead: 'Checks on the copy',
    /** Under the checks on the copy: `n` lines are left out. */
    ignoredToo: (n: number) => (Number(n) === 1 ? 'One problem you ignore is left out.' : `${n} problems you ignore are left out.`),
    refusedAfter: (step: string) => `Finalize refuses the copy after the step "${step}", so nothing can be written:`,
    stoppedLine: 'Stopped. Nothing was written.',
    write: (file: string) => `Write ${file}`,
    writing: 'Writing...',
    nearAsk: "The copy is close to the size the game takes, so the game may refuse it.",
    nearDetail: (detail: string) => `${detail} Write it anyway?`,
    writeAnyway: 'Write anyway',
    dontWrite: "Don't write",
    wrote: (file: string, design: string) => `Wrote ${file} beside ${design}.`,
    changedAfter: 'The design changed after this copy was made. Finalize again before you send it.',
    finalizeAgain: 'Finalize again',
    /** The final copy's thumbnail and the library save, stage 3. */
    thumbnail: 'Thumbnail',
    reframe: 'Reframe',
    mode: 'Save from',
    modeAnywhere: 'Anywhere',
    modeDesigner: 'Designer',
    saveToLibrary: 'Save to library',
    sendingHead: (name: string) => `Saving ${name} to your library`,
    waitingForGame: 'Waiting for the game.',
    stopWaiting: 'Stop waiting',
    stopWaitingNote: "Stopping ends Drydock's wait only. The game's own window stays open.",
    fileStays: (path: string) => `The final copy is at ${path}. When the game is ready, press Save to library again, or open the file in the game's designer.`,
    /** What Claude is told. */
    claudeWrote: (path: string) => `Wrote ${path}. The design itself is unchanged.`,
    claudeRefused: (what: string) => `Finalize wasn't done. ${what}`,
    claudeClosed: 'The user closed Finalize, so nothing was written.',
  },
  /**
   * The game library, through the library hook in the game client (Systems S1 Task 7, after the 12-07 library plan).
   * The hook's own error and note sentences are shown as the hook wrote them. Draft for the owner's text pass.
   */
  /** The Launch tab's own words, beside `causes`, `finalize` and `library`. Draft for the owner's text pass. */
  launch: {
    tie: 'Link to Station',
    checking: 'Checking the ship…',
    /** The buttons between the places of a cause, and the number of the one looked at. */
    previous: 'Previous',
    next: 'Next',
    previousTip: 'Goes to the previous place ({key:problem.previous} from any tab)',
    nextTip: 'Goes to the next place ({key:problem.next} from any tab)',
    show: 'Show',
    placeOf: (n: number | string, of: number | string) => `${n} of ${of}`,
    /** The status bar after Next Problem. */
    at: (title: string, where: string, n: number, of: number) => `${title}${where ? `: ${where}` : ''}${Number(of) > 1 ? ` (${n} of ${of})` : ''}.`,
    /** The parts of one place, by their words, which hold commas; `more` are left out. */
    partList: (names: readonly string[], more: number) => `${names.join('; ')}${more > 0 ? `; ${more} more` : ''}`,
    nothing: 'There is no problem to go to.',
    fix: 'Fix',
    fixThis: 'Fix This One',
    fixAll: 'Fix All',
    /** A mend that can't be used at every place of its cause. */
    someOf: (word: string, n: number | string, of: number | string) => `${word} (${n} of ${of} places)`,
    /** After Fix All: `n` places are as they were. The reason is in the tooltip. */
    notAll: (n: number) => (Number(n) === 1 ? "One place couldn't be fixed this way. Fix it by hand." : `${n} places couldn't be fixed this way. Fix them by hand.`),
    /** A Fix that was refused: nothing changed. Why, in the core's words, is in the tooltip. */
    cantMend: "Drydock couldn't fix this one, so nothing changed. Fix it by hand.",
    /** What a repair does, by its id: beside its Fix button, and the undo step's name. */
    mend: {
      'snap-path-ends': 'Join Path Ends',
      'tie-path-to-door': 'Link Paths to Door',
      'shrink-void-inside-room': 'Shrink Walkable Space to Room',
      'close-void-shell': 'Close Walkable Space',
      'join-network': 'Join Crew Paths',
      'turn-turret-view': 'Rotate Turret View Upright',
      'store-gear-landed': 'Store Gear Landed',
      'make-gear-solid': 'Add Gear Collision',
      'streamline-hull': 'Set Streamlining to Atmospheric',
      'turn-piece-outward': 'Flip Faces Outward',
      'clear-turret-frames': 'Remove Unused Pictures',
      'lay-flat': 'Place Flat on Floor',
      'name-room': 'Name Room',
    } as Readonly<Record<string, string>>,
    openTab: (tab: string) => `Open ${tab}`,
    /** The buttons that take a problem off the list: with one place, for the place looked at, and for the whole kind on this ship. */
    ignore: 'Ignore',
    ignoreThis: 'Ignore This One',
    ignoreThese: (n: number | string) => `Ignore These ${n}`,
    ignoreAll: 'Ignore All',
    ignoreTip: 'Takes it off the list and out of the count. It stays under Ignored at the end of the list, and you can bring it back there.',
    ignoreTheseTip: 'These are about the same parts, so they are ignored together. You can bring them back under Ignored at the end of the list.',
    ignoreAllTip: 'Ignores every problem of this kind on this ship, and any that come later. You can bring them back under Ignored at the end of the list.',
    /** The status bar after any of them. */
    nowIgnored: 'Ignored. To bring it back, open Ignored at the end of the list.',
    /** The line at the end of the list that unfolds them. */
    ignored: (n: number | string) => `Ignored (${n})`,
    /** Under the title of an ignored kind: how many there are now, the details apart as in the list. */
    ignoredKind: (places: number, details: number) => {
      const p = Number(places) === 1 ? '1 place' : `${places} places`;
      const d = Number(details) === 1 ? '1 detail' : `${details} details`;
      return `All of this kind: ${[...(Number(places) ? [p] : []), ...(Number(details) ? [d] : [])].join(' and ')} now`;
    },
    bringBack: 'Restore',
    /** The button for the details when there are none yet: the shape's check is in there. */
    details: 'Show details',
    finalize: 'Finalize',
    saveTip: 'Sends the final copy to your game library, and finalizes first when the design has changed.',
    noFolder: "No folder was chosen for the library hook, so nothing was sent.",
    claudeThere: 'Claude started something in the Launch tab.',
  },
  library: {
    linux: 'Saving to the game library goes through the library hook, which runs on Windows for now.',
    noFolder: 'Set the library hook folder in Preferences first.',
    notLocal: (path: string) => `${path} isn't a path with a drive letter on this computer, and the library hook takes only those.`,
    folderMissing: (path: string) => `The library hook folder ${path} isn't there.`,
    folderLink: (path: string) => `${path} in the library hook folder is a link to somewhere else, so Drydock won't use it.`,
    notRunning: "The game isn't running with the library hook, so nothing was sent.",
    tooOld: 'This library hook is too old for Drydock. Build it again from its repository.',
    unknownBuild: (build: string) => `The library hook doesn't know this client build (${build}), so it does nothing until it is ported to it. Nothing was sent.`,
    oneAtATime: 'Another library action is still waiting for the game. Wait for it to end, or cancel it, then try again.',
    needsStudio: "This works in a design studio or at a ship's designer terminal. Go there in the game first.",
    needsFinalize: 'Finalize the design first: Drydock sends the final copy to the library, and this design has none made from it as it is saved.',
    saveFirst: 'Save your changes first. Drydock sends the final copy made from the design as it is saved.',
    changedWhileDrawn: 'The design changed while its picture was being drawn, so nothing was sent. Finalize it again, then send it.',
    couldntSend: (why: string) => `The request couldn't be written to the library hook folder, so nothing was sent. ${why}`,
    resultUnreadable: "The game's answer couldn't be read, so Drydock can't tell what happened. Look in the game before you send again.",
    resultRefused: "The game's answer was too large or wasn't a plain file, so Drydock didn't read it. Look in the game before you send again.",
    expired: "The request was written before the client started, so the game didn't run it. Send it again.",
    changedDuringLoad: 'The file changed while the game was loading it, so nothing was saved. Send it again.',
    didntPass: "The game's Finalize didn't pass, so nothing was saved. Its report says why.",
    tooLarge: 'The game says the design is too large to send to the server, so nothing was saved.',
    offlineSave: "Finalize passed. The offline designer doesn't keep a library, so nothing was sent.",
    sent: (name: string) => `${name} was sent to your library. The server checks it and answers in the game.`,
    notSaved: (note: string) => `Not saved. ${note}`,
    notSavedNoNote: 'Not saved. The game closed the window or you said no there.',
    noAnswer: "The game answered without saying what happened. Look in the game before you send again.",
    origin: {
      thisFile: 'The thumbnail was rendered from this file.',
      anotherFile: 'The thumbnail was made from another version of this file, or from another design.',
      notMarked: "The thumbnail doesn't say which file it was made from.",
      designerView: 'The thumbnail is what the designer view showed just before finalize.',
    },
    media: {
      saved: 'The blueprint was written to the storage media.',
      mediaDefective: 'The media was defective, so the write failed and the media was used up.',
      noFreeSpace: 'The storage media has no free space left, so nothing was written.',
      alreadyStored: 'The storage media holds this blueprint already.',
      sameNameAndArchitect: 'The storage media holds another blueprint with the same name and architect.',
      mediaError: "The server couldn't write to the storage media.",
      noMedia: 'No storage media was chosen, so nothing was written.',
      notSent: 'Nothing was written to storage media.',
    },
    wrote: (file: string) => `Wrote ${file} from your library.`,
    notWritten: "The game didn't write the design to a file, so nothing was opened.",
    notOpened: (why: string) => `Nothing was opened. ${why}`,
    pickCancelled: 'No file was named for it.',
    /** The name the save dialog starts with for a design from the library. */
    exportName: 'From the library',
    notSoh: 'The file has to be a .SoH file.',
    nameTaken: (file: string) => `${file} is there already, and Drydock never has the game write over a file.`,
    freshName: (file: string, why: string) => `The design came from the library as ${file}, but it couldn't replace the file you chose. ${why}`,
    incomplete: 'The server may still be adding designs to this list.',
    loadingStarted: 'The server has started loading your library. Press Refresh again to fetch it.',
    askAgain: 'Refresh from server',
    withdrawn: 'Canceled. The game never saw the request.',
    stillWithGame: 'The game has the request already, so what happens now is up to the game. Drydock stopped waiting.',
    gameStopped: 'The game stopped answering, so Drydock stopped waiting. If the game is still running, check its window before you send again.',
    waitingForYou: 'Waiting for you in the game.',
    waitingFor: (why: string) => `The game holds other requests for now: ${why}.`,
    notAnswering: "The game isn't answering. Drydock stops waiting after 30 seconds of this.",
    oldHook: 'This library hook is older than Drydock expects. Update it so Drydock can tell when the game stops answering.',
    oldHookWait: "This library hook can't tell Drydock whether the game is still there, so Drydock keeps waiting until the game answers. If the game closed, press Cancel, then update the hook.",
    pickInGame: "Select the design in the game's Open from Library window and click Open.",
    mediaInGame: "Select the blueprint and media in the game's window, then confirm there.",
    noView: 'The view has no camera yet, so there is no picture to send.',
    noDesign: 'No design is open in this tab.',
    /** The Library panel in the project list. Draft for the owner's text pass. */
    title: 'Game library',
    saveButton: 'Save to library…',
    refreshButton: 'Refresh',
    openButton: 'Open from library…',
    mediaButton: 'Save to media…',
    chooseFolder: 'Choose hook folder…',
    listEmpty: 'Press Refresh to read your library.',
    listLine: (name: string, state: string, architect: string) => `${name} (${state}), architect ${architect}`,
    working: 'Working. Watch the game.',
    /** Claude asked for a library action: nothing happens until the user presses its button. */
    claudeAsks: (button: string) => `Claude asked for this. Nothing is sent until you press ${button}.`,
    dismiss: 'Dismiss',
    dismissed: 'The user chose not to, so nothing was sent.',
    /** Claude asked for a second library action while the user hasn't answered the first: not a refusal by the user. */
    askPending: 'Another library request from Claude is waiting for the user already, so nothing was sent for this one. Ask again after it is answered.',
    /** The user pressed the other studio button while Claude's ask was waiting. */
    askInstead: 'The user pressed a different library button instead, so nothing was sent for this request.',
    boxClosed: 'The user closed the box, so nothing was sent.',
    gamePicture: 'Thumbnail from designer view',
    listMore: (n: number | string) => `and ${n} more`,
    listLineClaude: (id: number | string, name: string, state: string, architect: string) => `${id} ${name} (${state}), architect ${architect}`,
    askAgainLater: 'A later call may ask once more.',
    listNone: 'The library list is empty.',
    noPicture: (why: string) => `There is no picture for the library. ${why}`,
    /** The folder dialog's title. */
    folderTitle: 'Library hook folder',
    noHookLog: "There's no hook.log in that folder yet. The hook writes one the first time the game starts with it.",
    /** The status bar's words. `build` is the hook's label for the client, or its md5 when the hook doesn't know it. */
    status: {
      checking: 'Game: checking...',
      notRunning: 'Game: not running with the hook',
      /** An older hook during a library action: it answers no status until the action ends. Draft for the owner's text pass. */
      oldHookJob: "Game: no answer while the request runs, since this library hook can't answer then (update the hook)",
      ready: (build: string) => `Game: hook ready (${build})`,
      inGame: 'Game: in the world',
      inStudio: 'Game: in a design studio',
      offline: 'Game: in the offline designer',
      busy: 'Game: waiting for you in the game',
      waiting: (why: string) => `Game: holding requests (${why})`,
      oldHook: (line: string) => `${line} (update the library hook so Drydock can tell when the game stops answering)`,
      tooOld: 'Game: this library hook is too old for Drydock. Build it again from its repository.',
      refused: (build: string) => `Game: the hook doesn't know this client build (${build}), so it does nothing.`,
    },
  },
  /** The frame every tab shares: the tab row, the left column, the switch over the view. */
  frame: {
    /** Loft greyed in the tool menu and on the shelf in edit mode. */
    loftObjectMode: 'Loft opens in object mode.',
    /** Edit mode's menu at the end of the row over the view. */
    editOptions: 'Options',
    editOptionsTip: 'Correct UVs and Show Triangles',
    /** The grip on the tool shelf's right edge. */
    shelfGrip: 'Drag to show the tool names. Double-click switches.',
    /** After Build it on an entrance with a way down; `play` is the menu path of Play Door. */
    wayDownShows: (play: string) => `The way down shows while the door is open: select the door, then ${play}.`,
    /** Object and Mesh › 3D Cursor's entry for the cursor at a click, and what the status line asks for. */
    placeCursor: 'Cursor to Click',
    placeCursorPrompt: 'Click where the 3D cursor goes. {key:tool.cancel} stops.',
    launchTab: 'Launch',
    /** The Launch tab with the count of what stops the ship or goes wrong in play, when above 0. */
    launchTabCount: (n: number | string) => `Launch (${n})`,
    foldLeft: 'Collapse column',
    unfoldLeft: 'Expand column',
    jobs: 'Tool sets',
    job: { materials: 'Materials', detailing: 'Detailing', layout: 'Layout', furnish: 'Furnish', crew: 'Crew', volumes: 'Volumes and modules', ship: 'Ship' },
    jobTip: (name: string, action: string) => `${name} ({key:${action}})`,
    noJob: "This tab doesn't have that many sets of tools.",
  },
  /** The page's own labels. */
  page: {
    modelTab: 'Model',
    project: 'Project',
    noProject: 'No project folder. File › Open Folder chooses one.',
    keysTitle: 'Keys and mouse',
    keysClose: '{key:help.keys} closes this list.',
  },
  /** The project list's groups. */
  project: {
    /** Recovery copies of designs that were never saved, kept in the project folder. */
    recovered: 'Recovered designs',
    open: 'Open',
    discard: 'Discard',
  },
  /** The design tabs above the workspace tabs. */
  tabs: {
    /** The new tab's status bar once a window holds more than MANY_TABS tabs (main/tabs.ts). */
    many: (count: number) =>
      `This window now has ${count} tabs. Each tab uses about as much memory as a window, so closing the ones you don't need frees some.`,
    /** The strip's tooltips. Each key they name follows the user's keymap (withKeys, built in main at each push). */
    add: 'New design ({key:file.new})',
    close: 'Close ({key:file.close})',
    /** Every other tab's close button: no key, since Close Tab's key closes the shown tab. */
    closeOther: 'Close',
    /** An unsaved tab's state, said in its tooltip (tabTip) beside the dot it shows where its close button sits. */
    unsaved: 'Unsaved changes',
    /** A tab's tooltip: its file's path (or its design's name), then `state` (tabs.unsaved) on its own line when there is one. */
    tabTip: (where: string, state: string | null) => (state === null ? where : `${where}\n${state}`),
    /** The dot a tab shows while Claude waits for the user there. */
    waiting: 'Claude is waiting for you in this tab',
    /** Closing a window, or quitting, with two or more unsaved tabs in it: one question for them all. */
    closeWindowAsk: 'Save changes to these designs before closing the window?',
    /** The question's detail: the unsaved designs' names, one a line, in strip order. */
    closeWindowList: (names: readonly string[]) => names.join('\n'),
    /** Save in a close question, for a tab whose page stopped (a crash loop) or is still loading: said in another tab's status line, or in a box. */
    notSaved: (name: string) => `The tab with ${name} couldn't be saved: it stopped or is still loading.`,
  },
  /**
   * The start page under the strip of a window with no tab (shell.html, src/shell/strip.ts): at start with no file, and
   * after the last tab closes. Its tooltips name their keys through the user's keymap (withKeys, built in main). Drafts
   * for the owner's text pass.
   */
  empty: {
    tagline: 'A ship designer for Shores of Hazeron.',
    newDesign: 'New Design',
    open: 'Open…',
    sample: 'Open Sample Ship',
    newTip: 'Start a new design in a tab ({key:file.new})',
    openTip: 'Open a design file in a tab ({key:file.open})',
    guide: 'Getting-Started Guide',
    keys: 'Keys and Mouse…',
    claude: 'Connect AI Assistant…',
    modsTitle: 'Mod Manager',
    modsOpen: 'Manage Mods…',
    modsHint: 'Enable, disable, and configure mods before opening a ship.',
    modsSummary: (enabled: number, total: number) => `${enabled} of ${total} mod${total === 1 ? '' : 's'} enabled`,
    /** Over the first run's settings. */
    settingsTitle: 'Settings',
    mouse: 'Mouse',
    updates: 'Updates',
    /** Under the daily check's box, before the first question is asked. */
    updatesNote: 'GitHub sees your internet address. Nothing about you or your ships is sent.',
    /** The heading over the recent files; each one's tooltip is its full path. */
    recentTitle: 'Recent files',
    /** A recent file was moved or deleted since the page listed it. `name` is the design's name. */
    recentGone: (name: string) => `${name} is no longer there.`,
    recentGoneDetail: "It may have been moved or deleted, or be on a drive that isn't connected.",
    takeOff: 'Remove from List',
    keepIt: 'Keep in List',
    /** The heading over the copies kept of designs never saved. */
    keptTitle: 'Recovered designs',
    /** When a copy written today was written. `time` as the system shows times. */
    today: (time: string) => `${time} today`,
    keptRow: (name: string, when: string | null) => (when === null ? name : `${name}, ${when}`),
    keptOpen: 'Open',
    keptDiscard: 'Discard',
    /** What a screen reader says of a row's two buttons. */
    keptOpenOf: (row: string) => `Open ${row}`,
    keptDiscardOf: (row: string) => `Discard ${row}`,
  },
  /** Recovery copies: what Drydock keeps of unsaved work in case the app or the computer stops. */
  recovery: {
    /** Opening a design whose recovery copy is newer than the file. `when` is the copy's time, as the system shows times. */
    ask: (name: string, when: string) => `Drydock has unsaved work on ${name} from ${when}. Restore it?`,
    restore: 'Restore',
    openSaved: 'Open Saved Design',
    /** Opening such a copy by itself. Draft for the owner's text pass. */
    openedWithoutNotes:
      "This recovery copy has no rooms, names or notes, because Drydock couldn't read them in the design it was made of. If you save it over that design, the ones there stay as they are.",
    /** Restore, where the file beside the copy is there but the system wouldn't give it up. Draft for the owner's text pass. */
    notesUnread: (name: string, reason: string) =>
      `The file with the unsaved paint, rooms and other notes of ${name} couldn't be read (${reason}). Another program may have it open. Try again, or restore the design without them? Drydock keeps the recovery copy either way.`,
    tryAgain: 'Try again',
    restoreWithout: 'Restore Without Notes',
    /** Said when the design was opened all the same: nothing removes a copy that wasn't read whole. Draft for the owner's text pass. */
    copyStays: "Drydock kept the recovery copy, because the file with its paint, rooms and other notes couldn't be read. Opening the design again offers it.",
    /** The copy couldn't be written beside the design (a read-only folder, say), so it went to the settings folder. */
    elsewhere: (file: string) =>
      `Drydock couldn't write the recovery copy of your unsaved work beside the design, so it keeps it in ${file}. Opening the design again offers it.`,
    /** A recovery copy this tab didn't write is already beside the design, so this tab's copy went elsewhere. */
    elsewhereTaken: (file: string, there: string) =>
      `${there} is a recovery copy this tab didn't write, so Drydock keeps this tab's copy of your unsaved work in ${file}. Opening the design again offers the newer one.`,
    /** A recovery copy leaves out the design's texture list, which its companion file holds in a form Drydock couldn't read. Said once per design. Draft for the owner's text pass. */
    textureListLeftOut:
      "The texture list in this design's companion file couldn't be read, so Drydock's recovery copy of your unsaved work leaves it out. Saving keeps it as it was. A copy restored after Drydock stops won't have it.",
    /** The same for anything a copy leaves out: parts of the companion kept as read, and paint past what one copy holds. Draft for the owner's text pass. */
    leftOut: (what: readonly ('textures' | 'props' | 'library' | 'layers')[]): string => {
      const names = { textures: 'texture list', props: 'placed props', library: 'prop library' } as const;
      const kept = (['textures', 'props', 'library'] as const).filter((k) => what.includes(k)).map((k) => names[k]);
      const list = kept.length > 1 ? `${kept.slice(0, -1).join(', ')} and ${kept.at(-1)}` : (kept[0] ?? '');
      const many = kept.length > 1 || kept[0] === names.props;
      return [
        ...(kept.length ? [`The ${list} in this design's companion file couldn't be read, so Drydock's recovery copy of your unsaved work leaves ${many ? 'them' : 'it'} out. Saving keeps ${many ? 'them as they were' : 'it as it was'}. A copy restored after Drydock stops won't have ${many ? 'them' : 'it'}.`] : []),
        ...(what.includes('layers') ? ["This design has more unsaved paint than one recovery copy holds, so some layers aren't in it. Save the design to keep all of its paint."] : []),
      ].join(' ');
    },
    /** No copy could be written anywhere. */
    notKept: (name: string) =>
      `Drydock couldn't write a recovery copy of your unsaved work on ${name} anywhere, so it isn't kept if Drydock stops. Save it as soon as you can.`,
    /** A crash flush that took longer than main waited, written once the window had reopened. */
    lateCopy: (file: string) =>
      `Drydock finished writing your latest unsaved changes to ${file} after this tab opened again. To get them back, open that file with File › Open.`,
    /** At start: the settings folder holds copies of designs never saved, from a window with no project, after Drydock stopped. */
    keptAtStart: (n: number) =>
      `Drydock stopped before ${n === 1 ? 'a design was' : `${n} designs were`} saved, and kept ${n === 1 ? 'a copy' : 'copies'}. Open or discard ${n === 1 ? 'it' : 'them'} under "Recovered designs" in the project list.`,
    /** A crash flush that never came or couldn't be written, with no earlier copy. */
    lostLatest: (name: string) =>
      `This tab stopped, and Drydock couldn't save your latest unsaved changes to ${name}. There is no earlier copy of them.`,
    /** The same, with an earlier copy kept. */
    lostLatestOlder: (name: string, file: string) =>
      `This tab stopped, and Drydock couldn't save your latest unsaved changes to ${name}. An earlier copy of them is kept in ${file}.`,
    /** Opening a design whose recovery copy is older than the saved file. */
    askOlder: (name: string, when: string) =>
      `There is an older recovery copy of ${name} from ${when}, made before the design was last saved. Restore it, or discard it?`,
    discard: 'Discard Copy',
    /** The design's other recovery copies, still on disk, named under the offer. */
    othersKept: (files: string) => `Drydock also keeps other recovery copies of this design: ${files}. Opening it again offers the next one.`,
    /** A copy another tab is keeping for its own unsaved design. */
    inUse: (file: string) => `${file} is the recovery copy of a design open in another tab, so it can't be opened or deleted here.`,
    /** Discard on the copy this tab keeps for its own design. */
    heldHere: (file: string) => `${file} holds the unsaved work open in this tab, so it wasn't deleted. Save the design, or close it with Don't save.`,
    /** After a crash, a design never saved whose copy is in the project folder. */
    afterCrashProject: (file: string) =>
      `This tab stopped and was opened again. Your unsaved design is kept in ${file}; open it from "Recovered designs" in the project list.`,
    /** After a crash, a copy the tab can't offer by itself (no project folder). */
    afterCrashFile: (file: string) =>
      `This tab stopped and was opened again. Your unsaved design is kept in ${file}; open it with File › Open.`,
    /** A tab's page crashed twice within a minute, so it isn't loaded again. The box names the tab's design: it may not be the tab shown. */
    crashLoop: (name: string, file: string) =>
      `The tab with ${name} stopped twice within a minute, so it wasn't opened again. Your unsaved work is kept in ${file}. Close that tab, then open that file with File › Open.`,
    crashLoopLost: (name: string) =>
      `The tab with ${name} stopped twice within a minute, so it wasn't opened again. Drydock couldn't save its unsaved changes. Close that tab and open the design again.`,
    crashLoopNothing: (name: string) =>
      `The tab with ${name} stopped twice within a minute, so it wasn't opened again. It had no unsaved changes. Close that tab and open the design again.`,
    /** Discard in the project list's recovered group asks first. */
    discardAsk: (file: string) => `Delete ${file}? The unsaved work in it can't be brought back.`,
    delete: 'Delete',
  },
  /** A file that isn't a design this version reads. */
  cantOpen: (file: string, why: string) => `Couldn't open ${file}. ${why}`,
  files: {
    notAllowed: (path: string) =>
      `Drydock opens and saves files in the project folder, or ones you select in a dialog. ${path} is neither; use File › Open to select it.`,
    openElsewhere: (path: string) => `${path} is open in another tab. Save it there, or close that tab first.`,
    /** The name the Save a Copy dialog starts with. */
    copyName: (name: string) => `${name} copy`,
    noFile: 'This design has no file yet.',
    openFailed: (path: string, code: string) => `Couldn't open ${path}. ${readReason(code)}`,
  },
  /** What Drydock keeps for a design (rooms and the like): inside its file, or in a file beside an older ship. `file` is a path. */
  companion: {
    /** It couldn't be read when the design was opened, so a save leaves it as it is. */
    leftAlone: (file: string) =>
      `${file} couldn't be read when the design was opened, so Drydock left it as it was. What it would have held from this session wasn't saved.`,
    /** The same, with paint or notes made since. Draft for the owner's text pass. */
    leftAloneUnsaved: (file: string) =>
      `${file} couldn't be read when the design was opened, so Drydock left it as it was. The paint, rooms and other notes from this session aren't in any file, so the design still counts as unsaved. To keep them, use Save As with another name or folder.`,
    /** A save that should have begun a companion file, and got nothing to put in it. Draft for the owner's text pass. */
    sessionNotKept: (file: string) =>
      `The design is saved, but the paint, rooms and other notes from this session couldn't be written into ${file}. They are only in the open design, so it still counts as unsaved.`,
    /** A save to a place with no companion file, of a design whose own couldn't be read (`old`, null when not known). Draft for the owner's text pass. */
    begunAnew: (file: string, old: string | null) =>
      `The design's companion file couldn't be read when the design was opened, so ${file} has only the paint, rooms and other notes from this session. The older ones aren't in it. ${old === null ? 'The old file was left as it was.' : `They are still in ${old}.`}`,
    /** Opening: the file is there but the system wouldn't give it up. */
    unread: (file: string, reason: string) =>
      `${file} couldn't be read (${reason}), so the design opened without it. Drydock won't write over that file.`,
    // The notes inside the ship's file. Drafts for the owner's text pass.
    /** A newer Drydock wrote what is inside; the end of a sentence in parentheses. */
    newer: 'a newer version of Drydock wrote it',
    /** Opening such a ship. */
    newerOpened: (name: string) =>
      `A newer version of Drydock wrote the rooms, names and notes in the file of ${name}, so they can't be shown here. Drydock keeps them as they are when you save.`,
    /** The same, with paint or notes made since. */
    newerUnsaved: (file: string) =>
      `A newer version of Drydock wrote the names, rooms and notes in ${file}, so they were kept as they are. What you painted or noted in this session isn't in any file, and the design still counts as unsaved.`,
    /** A save over a file whose notes stay, as the open design's couldn't be read. `unsaved`: with paint or notes made since. */
    leftInside: (file: string, unsaved: boolean) =>
      `The rooms, names and notes in ${file} were left as they are, because the open design's couldn't be read when it was opened.${unsaved ? " What you painted or noted in this session isn't in any file, and the design still counts as unsaved." : ''}`,
    /** A save took out of the file notes that the open design didn't come from. `unread`: where they are, when they couldn't be read. */
    goneKept: (file: string, unread: string | null) =>
      unread === null
        ? `Drydock keeps a copy of the rooms, names and notes that were in ${file}. File › Restore Notes lists it.`
        : `The rooms, names and notes that were in ${file} couldn't be read. Drydock kept them as they were in ${unread}.`,
    /** The same, where that copy can't be made: nothing is saved. */
    goneNotKept: (file: string, reason: string) =>
      `${file} wasn't saved. It holds rooms, names and notes that this save would remove, and Drydock couldn't keep a copy of them on this PC (${reason}). Use Save As to save the design under another name, or try again.`,
    /** Opening: what is inside the file is cut off or changed. */
    damaged: (name: string) =>
      `The rooms, names and notes in the file of ${name} are damaged and can't be read, so the design opened without them. The next save writes over them, and Drydock keeps the damaged data in its settings folder.`,
    /** The end of a sentence about a file whose notes are damaged. */
    damagedShort: 'its notes are damaged',
    /** The question for a ship whose notes a save outside Drydock dropped. `when` is the time of the copy, as the system shows times. */
    lostAsk: (when: string) =>
      `The rooms, names and notes of this ship are no longer in its file, as happens when it is saved outside Drydock. Drydock has them from ${when}.`,
    damagedAsk: (when: string) =>
      `The rooms, names and notes in this ship's file are damaged and can't be read. Drydock has them from ${when}.`,
    putBack: 'Restore Notes',
    openWithout: 'Open Without Notes',
    /** Said once they are back. */
    backAgain: (when: string) => `The rooms, names and notes from ${when} are back. Save the ship to put them in its file.`,
    /** The first save of a ship that had its notes in a file beside it. */
    takenIn: (file: string, to: string) => `The rooms, names and notes are inside the ship's file now. ${file} isn't needed anymore and is called ${to}.`,
    /** Another ship's notes lay beside the place saved to. */
    othersRenamed: (file: string, to: string) => `${file} was there from another ship. It is called ${to} now, so its entries aren't used for this one.`,
    notRenamed: (file: string, reason: string) => `${file} isn't used anymore, but it couldn't be renamed (${reason}).`,
    /** The save is done; only the copy on this PC failed. */
    copyNotKept: (reason: string) => `The ship is saved with all its notes, but Drydock couldn't keep its own copy of them on this PC (${reason}).`,
    /** A save whose notes couldn't be had (the design's worker stopped, say). `why` is a sentence or its end, without the period. */
    withoutAsk: (name: string, why: string) =>
      `Drydock couldn't get the notes of ${name} ready to save: ${why}. You can save the ship without them. The file will then lack its rooms, part names, paint layers, joined faces, prop links and other notes. They stay in the open design, and Drydock keeps a copy on this PC of the ones that are in the file now.`,
    saveWithout: 'Save Without Notes',
    /** The status line after it: over the design's own file. */
    savedWithout: (file: string) =>
      `${file} is saved without its rooms, names and notes. Those of the open design aren't in any file, so it still counts as unsaved. Save again to put them in the file.`,
    /** The same where the file's notes couldn't be read, and stay. */
    savedUnread: (file: string) =>
      `${file} is saved, and the rooms, names and notes in it, which couldn't be read, were kept as they are. What you painted or noted in this session isn't in any file, so the design still counts as unsaved.`,
    /** The same to another file: the open design stays where it was. */
    copiedWithout: (file: string) =>
      `${file} now has the ship without its rooms, names and notes. The open design keeps its own file and still counts as unsaved.`,
    /** What Claude is told in place of the question. */
    withoutForClaude: (name: string, why: string) =>
      `Drydock couldn't get the notes of ${name} ready to save (${why}), so nothing was written. Try save_design once more. If it fails again, tell the user that the file would lack the ship's rooms, part names, paint layers, joined faces, prop links and other notes, and ask whether to save it that way. If they agree, call save_design with without_notes: true.`,
    // File › Restore Drydock's Notes
    bringBack: {
      title: 'Restore Notes',
      intro: "Drydock keeps a copy of each ship's rooms, names and notes on this PC. Select one to put it into the open design. You can undo it.",
      none: 'There are no copies on this PC yet. Drydock makes one when you open or save a ship that has notes.',
      use: 'Restore',
      gone: "That copy can't be read anymore.",
    },
  },
  save: {
    /** While a design with paint layers is saved, which can take a few seconds. Draft for the owner's text pass. */
    saving: 'Saving the design and its paint layers. Changes made now may wait until it is done.',
    /** A save that failed, named by the design's path (never the temporary file the save went through). */
    failed: (path: string, reason: string) => `Couldn't save ${path}. ${reason}`,
    readOnly: 'The file is read-only. Turn that off in its properties, or use Save As to save a copy.',
    folder: (folder: string) => `Drydock isn't allowed to write in ${folder}. Use Save As to save the design somewhere else.`,
    /** Windows Security's controlled folder access blocks apps it doesn't know from Documents and other folders. */
    folderWindows: (folder: string) =>
      `Drydock isn't allowed to write in ${folder}. If controlled folder access is on in Windows Security, it may be blocking Drydock there. Save As can put the design somewhere else.`,
    busy: 'Another program has the file open (a virus scanner, OneDrive or the game, say). Wait a moment and try again.',
    /** The system's own description of an error the app has no words for. */
    system: (said: string) => `The system said: ${said}.`,
    // Why a companion wasn't written, inside companion.notWritten's words. Drafts for the owner's text pass.
    workerStopped: "the design's background worker stopped during the save",
    tabClosed: 'its tab closed during the save',
    replaced: 'another design was opened in its place during the save',
    companionNotGiven: "the design's background worker didn't give its contents",
    /** The paths to the prop libraries can't be changed for a new folder; the rest of the companion is written. */
    librariesKept: (reason: string) =>
      `The design is saved, but the paths to its prop libraries couldn't be changed for the new folder (${reason}). Relocate the libraries to link its props again.`,
  },
  // Each block below is one writer's (GUIDE-AND-RELEASE.md). All of it is a draft for the owner's text pass.
  /**
   * Job G1: the guide panel's stages and steps, for a person (shared/guide.ts GuideStepWords). A draft for the owner's
   * text pass, all of it. Tabs, menus, panels and buttons are named in `where` alone, so that a new layout changes only
   * those lines; the other fields say what to do in plain words.
   */
  guide: {
    stages: {
      plan: 'Planning',
      hull: 'Hull',
      colors: 'Colors and materials',
      textures: 'Textures',
      rooms: 'Rooms',
      furnishing: 'Furniture, crew and light',
      systems: 'Systems',
      finish: 'Test flight',
    } satisfies Readonly<Record<GuideStageId, string>>,
    steps: {
      'references-and-scale': {
        title: 'Choose the purpose and size',
        todo: [
          'Write one sentence about what the ship is for and who flies it. Put it in the ship\'s description.',
          'If it is after something that exists, add images: side, top, front, and one from an angle above. Set the scale of each one.',
          'Count the floors you want. Allow about 3 m (10 ft) from one floor to the next: 2.7 m for the room and the rest for the slab.',
          'To build it on the ground, keep the hull within 36 m (119 ft) of the design\'s zero point on every side. Larger ships are built in space.',
        ],
        doneWhen: [
          'The images agree on how long the ship is.',
          'You know its length, width and height, and how many floors fit.',
          'You know whether it is built on the ground or in space.',
        ],
        where: [
          'Systems tab, in the Ship half: Name and Description',
          'Model tab, References: Add Image…, then Set scale…',
          'Model tab, tool shelf: Measure and Annotate',
        ],
        why: 'The size is yours to choose, and play should decide it. On the ship this guide grew out of, doors as narrow as the film set\'s felt cramped, and wider ones felt right.',
      },
      'ship-roles': {
        title: "List the ship's jobs",
        todo: [
          'Think through an ordinary day with the ship and write down each job it does: travel, cargo, beaming people up, a shuttle, a fight.',
          'Add what every ship needs: a helm, a maneuver drive, a power plant, a capacitor, life support and fuel.',
          'Write beside each job everything it takes. An FTL drive, for example, takes an engineer station, hull volume of its own and a large capacitor.',
          'Cross out whole jobs until the list suits the size you want.',
        ],
        doneWhen: [
          'Every job has its stations, crew and systems beside it.',
          'You know what you left out, and you can live without it.',
        ],
        where: [
          'The note under this step, for the list',
          'Systems tab, both halves: Volumes and modules, and Ship with its crew, where the list goes later',
        ],
        why: 'All of it shares one hull, so dropping a whole job helps more than shaving a little off each. And a system with one piece missing takes up room for nothing.',
      },
      'other-ships': {
        title: 'Start from another ship',
        todo: [
          'Save the ship under a new name before you change anything.',
          'Read its description, then walk through it once.',
          'Leave odd parts alone until you know what they do. A door nobody uses may be an animation, and a hull part you can\'t see may be a floor.',
          'Change one thing at a time, and look for new problems after each.',
        ],
        doneWhen: [
          'The original file is untouched.',
          'The list shows no problem that wasn\'t there before.',
          'The builder\'s name is still in the description.',
        ],
        where: [
          'File › Open…, then File › Save As…',
          'Systems tab, in the Ship half: Description',
          `${PREVIEW}, at the right end of the row of tabs`,
          'View › Show Game Parts, for the parts nobody sees in the game',
          'Launch tab: Blocks finalize, and the mark "new"',
        ],
        why: 'Builders use parts for more than their names say, so what looks like a mistake is often a trick. Ask the builder before you share your version.',
      },
      'anchor-entry-and-cockpit': {
        title: 'Place the entrances and cockpit',
        todo: [
          'Add one plain block at the size you chose. It stands in for the hull until the next step.',
          'Choose the height of the main floor. Rooms are drawn at the design\'s zero point first. Position, under Shape on the card of the room, sets their height.',
          'Look from above ({key:view.top}) and put in plain rooms for the cockpit, the transporter and any bay. Leave the walls off for now.',
          'Mark each entrance on the hull. The mark shows how far down the ground is: 2 m (6.5 ft) at most if crew should board on foot.',
          'Look at these places again after every big change to the hull.',
        ],
        doneWhen: [
          'The large rooms stand in the hull at their real size.',
          'Nothing crosses an entrance or the pilot\'s view ahead.',
          'People can get in from outside with nobody aboard.',
        ],
        where: [
          'Model tab, Add menu: Box, with Part type at Hull',
          'Interior tab, Layout, on the shelf: Room. The ticks beside Visible, under Shape on the card, take its walls away',
          'Interior tab, Layout, on the shelf: Entrance, Placeholder',
          'Interior › Test Ship Fit, for a bay',
        ],
        why: 'These few places decide whether the ship works in play, and they are the hardest to squeeze in later. A curve that is a little off does less harm than a ship nobody can board.',
      },
      'hull-form': {
        title: 'Build the big shapes',
        todo: [
          'Name the big shapes: the body, each wing, pod, neck or tower. Five to ten are plenty.',
          'Make each one a separate Hull part, simple and at its true size. For most bodies, set sections in a row and let Drydock stretch a skin over them.',
          'Build one half and let symmetry make the other.',
          'Color the faces by the way they look. Red on the outside means that piece is inside out, so fix it before you copy it.',
          'Check each shape from the top ({key:view.top}), the side ({key:view.right}), the front ({key:view.front}) and an angle above.',
        ],
        doneWhen: [
          'Every big shape is a part with a name, and no red shows outside.',
          'The ship looks right from all four directions.',
          'The design\'s zero point is inside the hull, near its middle.',
        ],
        where: [
          'Model tab, tool shelf: Loft',
          'Model tab, Add menu: Box, Cylinder, Sphere and the other shapes',
          'Model tab, over the view: Symmetry',
          'Parts list, at the top of the right column on Model: double-click a name to change it',
          'View › Face Orientation',
        ],
        why: 'One wrong big shape spoils the ship from every side, while an outline a few centimeters off the drawing hardly shows. Settle the shapes while there are only a few points to move.',
      },
      'hull-detail': {
        title: 'Add hull detail',
        todo: [
          'Bevel the large edges: wide on the body, narrow on a hatch.',
          'Select a face and push it in or out, draw a border inside it, or cut across it. The knife ({key:tool.knife}) cuts out any shape you click, such as a hatch. {key:edit.undo} takes any step back.',
          'Work where shapes meet, around openings, and where people walk. Keep one flat stretch free for the ship\'s name.',
          'Check the shape for slivers and faces lit from the wrong side, and clean them up.',
        ],
        doneWhen: [
          'The big shapes still look right from all sides.',
          'It holds up from close by where people will stand.',
          'The shape check lists nothing you can\'t live with.',
        ],
        where: [
          'Model tab, over the view: Edit, then Points, Edges or Faces',
          'The Tools menu, or the Model tab\'s shelf: Bevel, Push-pull, Inset, Loop cut, Knife, Slice, Cut, Bridge, Plates',
          'Launch tab, Show details: Shape notes',
          'Status bar, right end: triangles and memory',
        ],
        why: 'Detail spread evenly turns into noise. A few busy places on a calm hull give the eye somewhere to go, and leave memory for the inside.',
      },
      'hull-from-blender': {
        title: 'Import a hull',
        todo: [
          'Set the scene to meters, with Z up, the bow along +Y and the origin inside the hull.',
          'Model hard edges and relief for real. Normal maps, materials and marked sharp edges don\'t come along.',
          'Leave out landing gear, doors and glass, and export as .glb or .obj with scale and modifiers applied.',
          'Bring it into an empty design first. If the size it reports is wrong, change the unit. If it lies on its side, change the up axis.',
        ],
        doneWhen: [
          'The ship points the right way and has the length you planned.',
          'No red shows on the outside.',
        ],
        where: [
          'File › Import…: Unit, Up axis, Part type, Winding, Separate loose parts',
          'View › Face Orientation',
        ],
        why: 'The game draws each face from one side only. Drydock works out the shading anew: an edge that bends more than 40 degrees looks sharp, and a gentler one looks smooth.',
      },
      'landing-gear': {
        title: 'Build the landing gear',
        todo: [
          'Model the gear as it stands on the ground, with the top of each leg reaching into the hull. Every piece that moves is a part of its own.',
          'Select the pieces without the hull and make gear of them. Gear that never folds is done at this point.',
          'For gear that folds, give each leg a hinge or a slide and let the foot ride on it. Then play it.',
          'Keep legs away from entrances and ramps, and look at the height of each entrance again.',
        ],
        doneWhen: [
          'All the feet are at one height, and nothing of the hull hangs lower.',
          'If it folds, you watched it go up and down, and nothing ran into anything.',
          'You know how high each entrance is above the ground.',
        ],
        where: [
          'Moving Parts menu: Make Landing Gear, Edit Motion…, Mirror Gear',
          'Model tab, right column, Landing Gear: Play Gear',
          'Interior tab, the card of the room, Connections: the entrance, with the distance to the ground',
          'Launch tab',
        ],
        why: 'A landed ship stands level on its lowest point. Gear also stops people about 0.6 m (2 ft) before they touch it, so a leg beside a door can block the door.',
      },
      'shape-freeze': {
        title: 'Finish the shape',
        todo: [
          'Go around the ship once more: from every side, from far away, and from where a person would stand.',
          'Look inside. Check that every floor, the cockpit and the bay still fit.',
          'Compare the hull volume with your list of systems. Making the ship larger gets harder after this.',
          'Save, then make a copy of the file with a name like "My Ship shape". Go on in the original.',
        ],
        doneWhen: [
          'You found nothing left to change.',
          'The volume is enough for your list.',
          'A copy of the shape is safe in a file of its own.',
        ],
        where: [
          `View › Stand Here, or ${PREVIEW}, starting outside (the arrow beside ${PREVIEW})`,
          'Systems tab, Volumes and modules: Hull volume',
          'File › Save. Make the copy in the ship\'s folder on your computer',
        ],
        why: 'Textures are laid on these faces, rooms are fitted to these walls, and systems are sized to this volume. A change to the shape after this means doing some of that again.',
      },
      'texture-brief': {
        title: 'Choose the materials',
        todo: [
          'List the materials and where each one is. Look for what is held, sat on, walked on or looked through.',
          'For materials that touch, write down what tells them apart: color, pattern, shine.',
          'Choose one or two places people should look at first. The rest stays calm.',
          'Decide what has worn the ship, and from how far away people usually see each part.',
        ],
        doneWhen: [
          'Every material has a place, a viewing distance, and something that sets it apart from its neighbors.',
          'You know where the eye should go.',
        ],
        where: [
          'The note under this step, for the list',
          'Model tab, References, for images to take colors from',
        ],
        why: 'Write what you see: "dark gray, a little blue, with fine lines along its length" can be drawn, and "metal" can\'t. Compare several photos for a color, because each one shows the light of its day too.',
      },
      'face-colour': {
        title: 'Paint the base colors',
        todo: [
          'Select a part and give it the plain color of its material. Select single faces where a part has two materials.',
          'Try two or three candidates for the main color on the ship before you settle.',
          'Use a theme color where the ship should carry its owner\'s empire colors.',
          'Look from far away. If two materials run together, make one lighter or darker.',
        ],
        doneWhen: [
          'Every face has an even color, with no shading painted in.',
          'You can tell the materials apart from far away.',
          'Your eye goes where you wanted it to go.',
        ],
        where: [
          'Surface tab, over the view: Parts or Faces',
          'Surface tab, Materials, Finish, under Paint: Color, Blend and Theme color',
          'Surface tab, tool shelf: the eyedropper, then Apply to Selected, to copy a color',
        ],
        why: 'Flat color is quick to change and survives small changes to the shape, so settle the colors here. It isn\'t the finished surface: left like this, everything looks like the same smooth plastic.',
      },
      'texture-carriers': {
        title: 'Choose the texture types',
        todo: [
          'Give each large area with a fine pattern a repeating texture.',
          'Put long pieces, such as rails, frames and wall panels, on strips of one shared sheet: a trim sheet.',
          'Plan marks for names and signs, and panel lines for fine seams.',
          'Keep a sheet painted just for it for the one part everybody looks at.',
          'Add up the slots and the memory. You have 15 texture slots, and a picture of 1024 x 1024 with 256 colors takes about 1 percent of the memory.',
        ],
        doneWhen: [
          'Every material on your list has its way of being shown.',
          'Slots and memory are enough, with some left for the inside.',
        ],
        where: [
          'Surface tab, Materials: the textures, then Slots and memory',
          'Surface tab, top of the right column: Workflow, a short list of the jobs',
        ],
        why: 'An empty slot at the end wins you nothing. Spend one whenever it helps people tell a material from the one beside it.',
      },
      'texture-uvs': {
        title: 'Map the textures',
        todo: [
          'Apply a repeating texture and set the width of one repeat. Drydock lays the faces on the picture for you. That link is called UVs.',
          'Set how fine it is by your viewing distance: about 230 pixels per foot at 1.5 m (5 ft), 60 at 6 m (20 ft), 25 at 15 m (50 ft).',
          'For a sheet of its own, unwrap the faces for painting. Put seams on edges, or where nobody looks.',
          'Give faces with lettering their own place on the sheet, or it reads backward on the mirrored side.',
          'Lay the checker over the ship and look for squares that are stretched, or much larger than their neighbors.',
        ],
        doneWhen: [
          'The checker is even from face to face.',
          'No seam runs across a smooth face in plain sight.',
        ],
        where: [
          'Surface tab, Materials: Apply, and Repeat size for the width',
          'UV menu › Unwrap › Unwrap for Painting, with Own texels under Mirror',
          'Surface tab, Detailing, over the view, UV view: Checker, Density, Stretch and Seams',
        ],
        why: 'People don\'t notice a texture that is a little coarse everywhere. They do notice a sharp panel beside a blurred one.',
      },
      'texture-picture': {
        title: 'Paint the textures',
        todo: [
          'Write five short notes for each material: color, how the color varies, finest pattern, joins, wear. No two materials should share all five.',
          'Save the layout of the faces and paint over it in an image program such as Krita, which is free. Bring the picture back as a layer.',
          'Go from large to small, one layer each, and look at the ship after every layer. Take off any that doesn\'t show.',
          'Give every bit of wear a cause: hands rub edges, dust settles in corners. A mask finds those places for you.',
        ],
        doneWhen: [
          'You can name each material from your viewing distance.',
          'You can\'t count the repeats.',
          'No shadow or highlight is painted in.',
        ],
        where: [
          'Surface tab: a texture\'s "..." button, for Start Layers and Save UV Layout with Picture…',
          'Surface tab, Detailing, Layers: Add Image Layer, Opacity, Blend and Mask',
          'Surface tab, Materials: Add › From file…, for a picture that repeats',
        ],
        why: 'Color is only one of the things you know a material by. And the game lights the ship itself, so painted shadows end up looking like dirt.',
      },
      'texture-sheets': {
        title: 'Add trim sheets and marks',
        todo: [
          'Make a trim sheet with a strip for each long piece, as high as the faces it covers. Then map the faces to it.',
          'Place names and numbers on flat, unbroken hull. The box under the pointer turns green where one fits.',
          'For a display, decide who reads it and from where, and type the words that person needs.',
          'Draw panel lines where plates would meet, and only a few on calm areas.',
        ],
        doneWhen: [
          'Every word reads the right way round on both sides.',
          'Strips run along a wall without a jump.',
          'You can read each sign from where people will stand.',
        ],
        where: [
          'Surface tab, Detailing, Textures: New',
          'Surface tab, Detailing, tool shelf: Mark and Panel Lines',
        ],
        why: 'Drydock draws all of these from settings, so you can change a word, a color or a height at any time. The game itself fills in the names of the ship, its captain and its empire.',
      },
      'texture-script': {
        title: 'Change many textures at once',
        todo: [
          'Finish one texture first and get it right.',
          'By hand, duplicate its layers, or let your image program run the same steps over the files.',
          'With Claude, ask for a script. Say which textures, what should change, and what has to stay.',
        ],
        doneWhen: [
          'Every texture you meant to change has changed, and no other.',
          'They look as good on the ship as the first one.',
        ],
        where: [
          'Surface tab, Detailing, Layers: Duplicate Layer',
          'The textures folder beside the ship\'s file',
          'Help › Connect AI Assistant…',
        ],
      },
      'texture-finish': {
        title: 'Set shine, glow and glass',
        todo: [
          'Sort the materials into rough, in between and polished. Rough gets no shine, polished a small bright one.',
          'Make lamps, screens and light strips lit by themselves. Give ceilings in rooms a little of that too.',
          'Tie a glow to a ship system if it should show only while that system works.',
          'Keep glass a single pane, with no second one behind it.',
        ],
        doneWhen: [
          'Ceilings and undersides in rooms aren\'t black.',
          'Apart from those, only things that give light look lit.',
        ],
        where: [
          'Surface tab, Materials, Finish: Shine, Reflectivity, Self-lit, Opacity, Glow and System',
          'Surface tab, Materials, Finish: Apply Look, for a lamp, a light strip or glass in one step',
          'View › As in Game',
        ],
        why: 'Shine needs a sun or a lamp, so in a closed room it does nothing and the pictures have to do the work. Room light comes from above only, and a ceiling gets none of it.',
      },
      'texture-judge': {
        title: 'Check the textures',
        todo: [
          'Show the ship as the game draws it, and look from your viewing distance. Then go to half of it, and to four times as far.',
          'If it all looks like plastic, go back and add pattern, joins and wear.',
          'If raised parts have dark smudges around them, take out the layer with the painted shadows.',
          'If a sharp panel sits beside a blurred one, lay those faces out again.',
        ],
        doneWhen: [
          'Someone who doesn\'t know your list can say what each part is made of.',
          'The last layer you tried made no difference, and you took it off.',
          'The design is saved, and its memory is below the limit.',
        ],
        where: [
          'View › As in Game, and View › Stand Here',
          'Surface tab, over the view, Texture: Game, for the picture the game gets',
          'Surface tab, Materials, Slots and memory: the Memory and Compressed meters',
        ],
      },
      'interior-rooms': {
        title: 'Make the rooms',
        todo: [
          'List the rooms you want, the ones you will spend time in first. The others can stay plain, or wait.',
          'Drag out a room for each, or pull it out of the wall of another. With Snap on, it lines up with its neighbors.',
          'Give each room its name, and choose for each one: walls that Drydock draws, or walls you model.',
          'Read what Drydock says is wrong with a room, and use the button that fixes it.',
        ],
        doneWhen: [
          'Every room is there, inside the hull, with a name.',
          'No room in the list is marked as having a problem.',
        ],
        where: [
          'Interior tab, right column: Rooms, with the card of the selected one under it',
          'Interior tab, Layout, on the shelf: Room, for a round one, one drawn by its corners, or one from a model',
          'Interior tab, the card of the room: its name and size, Shape for its walls, and Cost',
          'Interior tab, the strip below the view: Show, and the buttons that fix things',
        ],
        why: 'In the game people walk in an unseen space, not on the floor you see. Drydock makes that space with the room, so move and resize the room itself, and not its parts one by one.',
      },
      'interior-decks': {
        title: 'Join the floors',
        todo: [
          'Check the height of every floor before you furnish anything.',
          'Join every two floors the crew use with stairs, a ramp or a ladder.',
          'Add a lift if you like, but only beside another way.',
          'In a shaft without gravity, run a ladder from end to end.',
        ],
        doneWhen: [
          'You can get from any floor to any other without a lift.',
          'Every floor has its headroom, and a slab thick enough below it.',
        ],
        where: [
          'Interior tab, the card of the room, Shape: Position, for the height of a room',
          'Interior tab, Layout, on the shelf: Stairs and Lifts',
          'Interior tab, the card of the room, Gravity',
        ],
        why: 'After every move, all the lifts of the ship wait 10 seconds together, and someone standing in a lift\'s doorway holds it. Crew who have only a lift get stuck behind it.',
      },
      'interior-access': {
        title: 'Add doors and entrances',
        todo: [
          'Put an opening or a door in the wall between two rooms that only touch, or nobody gets through. A hallway you pull out of a wall is open already.',
          'Select an entrance you marked earlier, choose its way down, and build it. Do this after the landing gear, which decides where the ground is.',
          'Slide the door to Open and look at it. A ramp or stairs show only while the door is open.',
          'Keep passages about 1.1 m (42 in) wide or more, and doorways clear.',
        ],
        doneWhen: [
          'You can get out of every room.',
          'The way down reaches the ground.',
          'One entrance opens from outside with nobody aboard.',
        ],
        where: [
          'Interior tab, Layout, on the shelf: Hallway, Opening and Entrance',
          'Interior tab, the card of the room, Connections: the entrance, Ground access, then Build',
          'Model tab, right column, Door: State, with the door selected',
          'Launch tab',
        ],
        why: 'The transporter needs someone at its station, so an empty ship needs a real door. Players walk up ramps, but nobody has proven yet that crew do.',
      },
      'interior-bays': {
        title: 'Add bays and holds',
        todo: [
          'Select a room and let it open the hold. Without such a room, nobody can reach the cargo.',
          'For a shuttle, make the bay a room with space around the largest ship it takes, and try that ship in it.',
          'Build the bay\'s entrance as a hangar door, then try the ship again on its way in.',
          'Give each vehicle a parking spot near where it comes to a stop.',
        ],
        doneWhen: [
          'Every ship you want to carry fits at rest and on its way in.',
          'You can reach every store from a room.',
        ],
        where: [
          'Interior tab, the card of the room, Equipment: Storage',
          'Interior › Test Ship Fit',
          'Interior tab, the card of the room, Connections: the entrance, Hangar door',
          'Interior tab, Furnish, on the shelf: Vehicles',
        ],
        why: 'The game checks only one point of a ship that flies in, never its size, so wings can go through walls. Drydock checks the whole ship. The pilot opens the hangar door from the helm.',
      },
      'interior-contents': {
        title: 'Furnish the rooms',
        todo: [
          'Select one room and stand its largest pieces in it: from Drydock\'s furniture set, a prop of your own, a model, or a plain shape.',
          'Say for each piece whether people walk through it or it stops them.',
          'Repeat pieces in rows and rings. Keep about 1.1 m (42 in) of floor free where people pass.',
          'Save a room that comes back, such as a cabin, and place copies of it.',
        ],
        doneWhen: [
          'Everything stands on something, and nothing blocks a door.',
          'Tables, beds and rails stop people.',
          'No room takes more memory than it is worth to you.',
        ],
        where: [
          'Model tab, Add menu: Furniture',
          'Interior tab, Furnish, on the shelf: Furniture, Prop, Shape and Import',
          'Interior tab, Furnish, Arrange: Put on floor, Row, Ring, Mirror, Align, Space evenly',
          'Interior tab, the card of the selected thing: Walk through, Solid, Exact shape',
          'Interior tab, the card of the room, Shape: Save room. Cost is below it',
        ],
        why: 'Furniture is only a picture to the game until you make it solid. Keep seats, desks and doors at the size of real ones, even if you made the ship larger.',
      },
      'interior-crew': {
        title: 'Add stations and berths',
        todo: [
          'Put the helm in the cockpit. Helm on the shelf of Furnish places it with its console and seat in one click.',
          'Add the other stations from your list, each with its seat.',
          'Add a berth for each crew member. A berth is where that person starts, not a bed, and you won\'t see it in the view.',
          'Lay the crew paths last, when walls, doors and furniture are in. Then test the way from a berth to its station.',
        ],
        doneWhen: [
          'Every operator has a seat and can see the screen.',
          'Every crew member can walk to a station.',
          'Drydock says the ship can fly itself, if you wanted that.',
        ],
        where: [
          'Interior tab, Furnish, on the shelf: Station and Crew & Passengers',
          'Interior tab, the card of the selected station: Operator',
          'Interior tab, Crew, on the shelf: Lay Crew Paths and Test Route',
          'Systems tab, in the Ship half: Crew',
          'View › Show Game Parts, to see berths and paths',
        ],
        why: 'A ship that flies itself needs crew at a navigator, a helm and an engineer station. Two command stations suit most ships, one for you and one for an officer. From yours you see the displays of every station that has crew.',
      },
      'interior-light': {
        title: 'Light the rooms',
        todo: [
          'Decide where the light comes from, and make those faces lit by themselves, at half strength or more.',
          'Give the rest of the ceiling a little, about 0.2 to 0.4, so that it isn\'t black.',
          'Set the room to Dim and bake its light. Look at it from eye height.',
          'Keep the windows and seats of a Dim room bright if they turn out too dark.',
        ],
        doneWhen: [
          'You can see where the light comes from, and no ceiling is black.',
          'People at their stations aren\'t in the dark.',
          'No closed room is sunlit.',
        ],
        where: [
          'Surface tab, Materials, Finish: Self-lit',
          'Interior tab, the card of the room, Light: Bake Room Light, Set rooms to Dim, and Bright spots',
          'Interior tab, the card of the room, Light: Bright, Dim, Dark and Sunlit',
          'View › Stand Here and View › As in Game',
        ],
        why: 'The game gives a whole room one even light and has no lamps. Baking writes the glow of your lamps onto the walls around them. In a Bright room it hardly shows. Bake again after you change a wall.',
      },
      'ship-systems': {
        title: 'Allocate the volume',
        todo: [
          'Choose Spaceship for a ship without an FTL drive, or Starship for one with it.',
          'Set the quality of parts you can get. If you don\'t know, leave it at 125.',
          'Give volume to the FTL drive first if there is one, then the capacitor, maneuver drive, power plant, fuel and life support. Add the rest from your list.',
          'Read the report after each change: how fast the ship is, how long the fuel lasts.',
          'Choose the modules, for the ship and for each station that takes one.',
        ],
        doneWhen: [
          'No problem about power, fuel, life support or modules is left.',
          'It also passes at the minimum quality.',
          'You are happy with the speed and the time between refuels.',
        ],
        where: [
          'Systems tab: Volumes and modules, Ship, and Full report',
          'Systems tab: Chosen quality over the sliders, Minimum quality under Ship',
          'Systems tab: the module button in a slider\'s row, or under a station in the Ship half',
          'Help › Getting-Started Guide, for the volumes of a small ship that flies',
        ],
        why: 'A new ship starts with every volume at zero, so the list of problems is long at first. It gets shorter with each system you fill. What you don\'t give away goes into the framework and makes the ship tougher.',
      },
      'ship-ftl': {
        title: 'Add an FTL drive and a transporter',
        todo: [
          'Select the engineer station and give it a warp or a wormhole drive. Then give that drive its volume.',
          'Raise the capacitor until the ship can fire the drive, and the power plant until it can keep a warp drive going.',
          'For a transporter, put the station and its pads in one room, and fit its module.',
          'Give the ship a sensor station with a module, and volume for the sensors.',
        ],
        doneWhen: [
          'No problem about the FTL drive or its capacitor is left.',
          'The ship can stay in warp.',
          'The transporter has pads, someone to work it, and enough range.',
        ],
        where: [
          'Systems tab, in the Ship half, with the station selected: the module and Pads',
          'Systems tab, Volumes and modules: FTL drive, Capacitor, Power plant and Sensors',
          'Systems tab, in the Ship half, Crew: Transporter',
          'Launch tab: how much volume the drive needs',
        ],
        why: 'The hull decides how large a drive has to be: 317 m³ for a hull of 1,000 m³, but only twice that for a hull eight times as large. That is why small ships often do without. A transporter never reaches farther than the sensors.',
      },
      'volume': {
        title: 'Add hull volume',
        todo: [
          'See whether you need more at all. If everything on your list fits, go on to the next step.',
          'Read what the hull volume is counted from. That tells you what helps.',
          'Outlines: close the gaps between parts.',
          'The box around the hull: only a larger ship helps. Or drop a job from your list.',
        ],
        doneWhen: [
          'Everything on your list has its volume.',
          'Nothing you added shows from outside or gets in the way inside.',
          'The FTL drive is still large enough for the hull.',
        ],
        where: [
          'Systems tab, Volumes and modules: Hull volume and its tooltip',
          'Launch tab, Finalize…',
        ],
        why: 'More volume also means more mass, a slower ship and a larger FTL drive. Rooms don\'t take any volume away. The last bit comes by itself, because Drydock shifts the final copy to where the game counts the most.',
      },
      'memory': {
        title: 'Reduce memory use',
        todo: [
          'Look at the two figures. Below 90 percent there is nothing to do here.',
          'Take out what nobody sees: pictures no face uses, and parts inside other parts.',
          'Give pictures 256 colors in place of full color, and make those smaller that people see only from far away.',
          'Simplify the things you repeat most. A chair used forty times counts forty times.',
        ],
        doneWhen: [
          'Both figures are below 90 percent.',
          'The ship looks the same as before from where people stand.',
        ],
        where: [
          'Surface tab, Materials: the Memory and Compressed meters, and the cost beside each texture',
          'Status bar, right end: point at the percentage to see what takes the memory',
          'Interior tab, over the list of rooms: Sort by cost',
          'Tools menu: Decimate',
        ],
        why: 'Do this at the end, when you know what is large. Build the ship as good as you want it first. Memory left over doesn\'t make a ship any better.',
      },
      'test-in-game': {
        title: 'Finalize and fly the ship',
        todo: [
          'Walk through the ship in the preview ({key:view.preview}). If you start outside, {key:preview.again} takes you aboard. Try every door, stair and seat.',
          'Give the ship a name of 30 characters or less and a description, fix what blocks it, and save.',
          'Finalize it. Drydock writes a second file for the game and leaves your design as it is.',
          'Open that file in the game\'s designer and finalize it there. Then fly the ship.',
          'Write down what you find and fix it in your design, never in the final copy. Then finalize again.',
        ],
        doneWhen: [
          'You boarded it, walked it, flew it and landed it in the game.',
          'The crew find their stations.',
          'Everything you found is fixed, or you decided to live with it.',
        ],
        where: [
          `${PREVIEW}, at the right end of the row of tabs`,
          'Launch tab: Blocks finalize',
          'Launch tab: Finalize…',
          'In the game\'s designer: File › Open…, Preview People and Blueprint › Finalize…',
          'Launch tab: Save to Library…, if you have the library plugin',
        ],
        why: 'One walk through the ship finds more than any list. If the game shows a figure that differs from Drydock\'s, report it.',
      },
    } satisfies Readonly<Record<GuideStepId, GuideStepWords>>,
  },
  /** Job G2: the guide panel's own buttons, headings and facts (renderer/guide). */
  guidePanel: {
    title: 'Building Guide',
    allSteps: 'All Steps',
    close: 'Close',
    closeLabel: 'Close the Building Guide',
    back: 'Back',
    next: 'Next',
    stepOf: (stage: string, n: number, of: number) => `${stage}, step ${n} of ${of}`,
    ticked: (n: number, of: number) => `${n} of ${of} steps done`,
    stageTicked: (n: number, of: number) => `${n} of ${of}`,
    optional: 'Optional',
    optionalNote: "Optional. Many ships don't need this step.",
    doneMark: 'Done',
    done: 'Done',
    doneHelp: 'The check mark is saved with the ship, so anyone you give the file to can see it.',
    cantTick: "Drydock couldn't read this design's saved notes and settings, so it can't change which steps are done.",
    viewStopped: "The view has stopped, so the design can't be changed right now.",
    todo: 'Tasks',
    doneWhen: 'Goals',
    where: 'Location',
    why: 'Reason',
    facts: 'Current design',
    notKnown: 'Not known yet',
    fact: {
      references: 'Reference images',
      hulls: 'Hull parts',
      gear: 'Landing gear',
      doors: 'Doors',
      lifts: 'Lifts',
      rooms: 'Rooms',
      parts: 'Parts',
      triangles: 'Triangles',
      memory: 'Memory',
      slots: 'Palette slots used',
      volume: 'Hull volume',
      problems: 'Problems',
    },
    percent: (p: string) => `${p}%`,
    cubicMeters: (v: string) => `${v} m³`,
    problemCount: (stops: number, breaks: number) => `${stops} ${Number(stops) === 1 ? 'stops' : 'stop'} the ship, ${breaks} ${Number(breaks) === 1 ? 'goes' : 'go'} wrong in play`,
    note: 'Notes',
    noteKept: 'Notes stay on this computer. They are not saved in the ship.',
    noteUnsaved: 'Save the design to keep your notes. Until then they last only as long as this tab is open.',
    notesUnreadable: "Drydock couldn't read your guide notes file, so it leaves the file as it is.",
    notesNotSaved: "Drydock couldn't save your note.",
    log: {
      title: 'Usage log',
      stateNone: 'not started',
      stateOn: 'on',
      stateOff: 'off',
      about: 'A log of one build shows where the time goes. It records which step was open and for how long, the names of your edits and of the tools Claude used and how they went, token counts where known, and figures such as the triangle count. It never records prompts, replies, file names or shapes. It stays on this computer and is never sent.',
      label: 'Log name (optional)',
      start: 'Start Log',
      running: (name: string, since: string) => (name ? `Logging “${name}” since ${since}.` : `Logging since ${since}.`),
      paused: (name: string, since: string) => (name ? `The log “${name}”, started ${since}, is turned off.` : `The log started ${since} is turned off.`),
      turnOff: 'Turn Off Log',
      turnOn: 'Turn On Log',
      show: 'Show Log File',
      remove: 'Delete Log…',
      tokens: (input: string, output: string, read: string, write: string) => `Claude tokens: ${input} input, ${output} output, ${read} read from cache, ${write} written to cache.`,
      unknown: 'unknown',
    },
  },
  /** Job G3: what the usage log says of itself (main/usage-log.ts, and the panel's line of it). */
  usage: {
    deleteAsk: "Delete this build's usage log? It can't be brought back. The ship and your notes stay.",
    deleteYes: 'Delete Log',
    cantStart: "The usage log couldn't be started. Check that the disk has room and that Drydock can write to its settings folder.",
    cantDelete: "The log file couldn't be deleted. Close any program that has it open, then try again.",
  },
  /** Job G4: the Claude pane (src/claude, main/claude-pane.ts). */
  claudePane: {
    title: 'Claude',
    /** The page's name for a screen reader, and the terminal's. */
    terminal: 'Claude Code terminal',
    /** The head's middle: who has the keys now. */
    keysHere: 'Your keys go to Claude. F6 goes back to the ship.',
    keysIdle: 'F6 goes back to the ship.',
    keysAway: 'Your keys go to the ship. Click here to type to Claude.',
    hide: 'Hide',
    hideTip: 'Hides this pane. Claude goes on with its work.',
    end: 'Stop',
    endTip: 'Stops Claude in this window, and everything it started. The ship stays as it is.',
    resize: 'Claude pane height',
    introTitle: 'Claude Code',
    intro: [
      'This pane runs the Claude Code installed on this computer, connected to Drydock. It works on the ship you have open. You see each change as it is made, and you can undo it.',
      'It has the same access to your files as in any other terminal, and it asks you in the same way before it uses that access. Signing in is between you and Claude Code: Drydock never sees it.',
      'Claude reads what is written in a ship, such as its name and description. If the ship came from someone you do not know, read what Claude asks to do before you allow it.',
    ],
    introNote: 'Starting it also turns on Claude Code connection in Preferences.',
    start: 'Start Claude',
    starting: 'Starting Claude…',
    missingTitle: 'Claude Code not installed',
    missing: [
      'Claude Code is a program from Anthropic. You install it yourself, and it needs a paid Claude plan or an Anthropic Console account.',
      'The installation page explains each step. Come back here when it is done and choose Check Again.',
    ],
    install: 'Open Installation Page',
    lookAgain: 'Check Again',
    ended: 'Claude has ended.',
    endedCode: (code: number) => `Claude ended with code ${code}. The terminal above may say why.`,
    startAgain: 'Start Again',
    failedTitle: 'Claude not started',
    failed: (why: string) => `The reason given: ${why}`,
    failedOther: 'You can still use Claude Code in a terminal of your own beside Drydock: Help › Connect AI Assistant… shows how.',
    noTerminal: (why: string) => `the terminal part of Drydock doesn't work on this computer (${why})`,
    /** Windows 10 before version 1903. */
    oldWindows: 'this version of Windows is too old for the pane, which needs Windows 10 version 1903 or later. Windows Update has a newer one.',
    /** The thread that reads Claude's output (main/claude-pane.ts readerStarts). */
    noReader: "the part that reads what Claude writes doesn't start on this computer. A virus scanner may be holding its file.",
    noConnection: (why: string) => `the connection for Claude Code couldn't be turned on (${why})`,
    /** What a link opens, before the whole address or path. */
    opens: {
      design: 'Opens this ship in a tab:',
      picture: 'Opens this image in your image viewer:',
      text: 'Opens this text in your text editor:',
      folder: 'Opens this folder:',
      show: 'Shows this file in its folder. Drydock does not open it:',
      web: 'Opens this address in your browser:',
    },
    opensNothing: "Drydock doesn't open this:",
    linkHow: 'Click for a button that opens it, or hold Ctrl and click to open it at once.',
    open: 'Open',
    openFolder: 'Show in Folder',
    cancel: 'Cancel',
    copy: 'Copy',
    paste: 'Paste',
  },
  /** Job B1: a newer version (main/update.ts), and what the About window and the tab strip show of it. */
  updates: {
    // Drafts for the owner's text pass.
    /** The About window's line, one for each state. */
    noAddress: "This build can't look for newer versions yet: no address for them is built in.",
    neverAsked: "Drydock hasn't looked for a newer version yet.",
    asked: (when: string) => `Last looked for a newer version: ${when}.`,
    dailyOff: 'It looks only when you ask. You can turn on the daily check in Preferences › Updates.',
    checking: 'Looking for a newer version…',
    current: 'You have the newest version.',
    available: (version: string, size: string) => `Drydock ${version} is out (${size}).`,
    byHand: "This copy can't replace itself. The download page has the new version.",
    fetching: (version: string, percent: number) => `Downloading Drydock ${version}: ${percent}%`,
    ready: (version: string) => `Drydock ${version} is downloaded and checked. Drydock asks about unsaved designs before it closes.`,
    size: (bytes: number) => `${Math.max(1, Math.round(bytes / (1024 * 1024)))} MB`,
    /** Buttons, in the About window and at the right end of the tab strip. */
    checkNow: 'Check Now',
    download: 'Download',
    openPage: 'Open Download Page',
    restart: 'Update and Restart',
    getVersion: (version: string) => `Download Drydock ${version}`,
    /** The strip button's tips. */
    getTip: 'Downloads the new version. Nothing is installed until you choose Update and Restart.',
    pageTip: 'Opens the download page in your browser.',
    restartTip: 'Closes Drydock, installs the new version and starts it again. You are asked about unsaved designs first.',
    /** Why no update came of it. The version in use goes on working after each. */
    noKey: "This build can't check whether an update is genuine, so it doesn't fetch any.",
    noNetwork: "Drydock couldn't reach the server. Check your internet connection and try again.",
    silent: 'The server stopped answering. Try again later.',
    serverSaid: (status: number) => `The server answered with error ${status}. Try again later.`,
    elsewhere: "The server pointed to an address Drydock doesn't know, so nothing was downloaded.",
    badSignature: "The list of versions doesn't carry Drydock's signature, so it was ignored. If this happens again tomorrow, please report it.",
    badList: "Drydock couldn't read the list of versions. Try again later.",
    olderThanBefore: (version: string, newest: string) => `The server offered ${version}, but ${newest} was already out, so the offer was ignored.`,
    notForThisSystem: (version: string) => `Drydock ${version} is out, but not for this system yet.`,
    cutOff: 'The download stopped before it was complete. Try again.',
    wrongFile: "The downloaded file isn't the one that was published, so it was deleted.",
    changed: "The downloaded file changed after it was checked, so it wasn't installed. Check again to download a new copy.",
    diskFull: "There isn't enough free disk space for the update. Free some space and try again.",
    notSaved: "The update couldn't be saved on this PC. Check that you can write to Drydock's settings folder.",
    notPutIn: (version: string) => `Drydock ${version} was downloaded but couldn't be installed. Check again to retry, or install it from the download page.`,
    windowTitle: 'Updates',
    dailyCheck: 'Check for updates daily',
    dailyCheckNote: 'Drydock checks at most once a day when started. Nothing downloads until you ask.',
    close: 'Close',
    versionLine: (version: string) => `Version ${version}`,
  },
  /** Parametric primitive card in ItemPanel and Convert to Loft controls. */
  primitive: {
    badge: 'Parametric',
    badgeTip: 'Dimensions stay editable after moving or rotating. Editing points by hand turns it into a freeform body.',
    editShape: 'Edit Shape',
    editShapeTip: 'Open Edit Mode to move points, edges, and faces directly.',
    convertToLoft: 'Convert to Loft',
    convertToLoftTip: 'Break this shape into editable Loft cross-sections.',
    sections: 'Sections',
    axis: 'Axis',
    convert: 'Convert',
    cancel: 'Cancel',
    sidesRange: (min: number, max: number) => `Enter a whole number from ${min} to ${max}.`,
    sectionsRange: (min: number, max: number) => `Enter a whole number of sections from ${min} to ${max}.`,
  },
  /** Multi-hole Loft controls in FormCard and FormPane. */
  formHoles: {
    title: 'Holes',
    addHole: 'Add Hole',
    addAnother: 'Add Another Hole',
    addTip: 'Creates an inner hole inside this Loft and opens closed ends as needed.',
    remove: 'Remove',
    removeTip: 'Removes this hole from the Loft.',
    modeFollow: 'Match Outer',
    modeCustom: 'Custom',
    wallThickness: 'Wall thickness',
    wallThicknessTip: 'Distance from the outer wall to the inner hole.',
    backWall: 'Back wall',
    backWallTip: 'Solid wall thickness kept at the closed end of a recessed pocket.',
    symmetry: 'Symmetry',
    symmetryTip: 'Mirrors centerline holes as one loop or off-center holes as a twin-bore pair.',
    editIn2d: 'Edit in 2D',
    editIn2dTip: 'Focuses this hole in the 2D section editor.',
    outer: 'Outer',
    holeName: (n: number) => `Hole ${n}`,
  },
  /** Unified AI Assistant pane, Antigravity plugin installer, and Preferences labels. */
  aiAssistant: {
    menuPane: 'AI Assistant',
    menuConnect: 'Connect AI Assistant',
    sectionTitle: 'AI Assistant',
    allowConnect: 'Allow AI assistants to connect',
    connectButton: 'Connect…',
    defaultLabel: 'Default assistant',
    auto: 'Auto',
    claude: 'Claude Code',
    antigravity: 'Antigravity',
    pluginTitle: 'Antigravity Plugin',
    pluginNotInstalled: 'Not installed',
    pluginInstalled: 'Installed',
    pluginOutdated: 'Update needed',
    installPlugin: 'Install Plugin',
    updatePlugin: 'Update Plugin',
    removePlugin: 'Remove Plugin',
    installPluginFull: 'Install Antigravity Plugin',
    updatePluginFull: 'Update Antigravity Plugin',
    removePluginFull: 'Remove Antigravity Plugin',
    removePluginFailed: 'The Antigravity plugin could not be removed.',
    copyMcpJson: 'Copy MCP JSON',
    mcpJsonRoute: 'Universal MCP JSON (Claude .mcp.json and Antigravity mcp_config.json):',
    agyIntroTitle: 'Antigravity',
    agyIntro: [
      'This pane runs the Antigravity CLI installed on this computer, connected to Drydock. It works on the ship you have open. You see each change as it is made, and you can undo it.',
      'It has the same access to your files as in any other terminal, and it asks you in the same way before it uses that access. Signing in is between you and Antigravity: Drydock never sees it.',
      'Antigravity reads what is written in a ship, such as its name and description. If the ship came from someone you do not know, read what it asks to do before you allow it.',
    ],
    agyIntroNote: 'Starting it turns on the local connection and installs the toggleable Drydock Antigravity plugin.',
    agyStart: 'Start Antigravity',
    agyStarting: 'Starting Antigravity…',
    agyMissingTitle: 'Antigravity CLI not installed',
    agyMissing: [
      'Antigravity CLI (agy) is a program from Google. Install it yourself, then come back here and choose Check Again.',
    ],
    agyEnded: 'Antigravity has ended.',
    agyEndedCode: (code: number) => `Antigravity ended with code ${code}. The terminal above may say why.`,
    agyFailedTitle: 'Antigravity not started',
    agyFailedOther: 'You can still connect Antigravity in its own app or terminal: Help › Connect AI Assistant… shows how.',
    agyTerminal: 'Antigravity terminal',
    agyKeysHere: 'Your keys go to Antigravity. F6 goes back to the ship.',
    agyKeysAway: 'Your keys go to the ship. Click here to type to Antigravity.',
    agyHideTip: 'Hides this pane. Antigravity goes on with its work.',
    agyEndTip: 'Stops Antigravity in this window, and everything it started. The ship stays as it is.',
    agyPluginNote: 'Installs a toggleable Drydock plugin in your Antigravity plugins folder without changing your Antigravity settings.',
  },
  modsManager: {
    title: 'Mods',
    close: 'Close',
    tabs: {
      installed: 'Installed',
      catalog: 'Catalog',
      advanced: 'Advanced',
    },
    launch: {
      playWithMods: 'Play with Mods',
      playWithoutMods: 'Play Without Mods',
      launching: 'Launching OpenShores…',
      hookReady: 'Mod loader ready',
      hookMissing: 'Mod loader not installed',
      buildSupported: 'Client build supported',
      buildUnsupported: (build: string) => `Unsupported client build (${build})`,
      buildUnknown: 'Client build not checked',
      noClient: 'Choose your OpenShores executable to launch with mods.',
    },
    installed: {
      empty: 'No mods or asset packs are installed in the managed folder.',
      signed: 'Signed',
      unsigned: 'Unsigned (Preview and local servers only)',
      broken: (why: string) => `Broken: ${why}`,
      remove: 'Remove',
      enabled: 'Enabled',
      kindAssets: 'Asset pack',
      kindMod: 'Mod',
      configure: 'Configure…',
      backToList: '← Back to Installed',
      resetDefaults: 'Reset to Defaults',
      modified: 'Modified',
      defaultValue: 'Default',
      noOptions: 'This mod has no configurable options.',
      sourceKit: 'Built-in',
      sourceDev: 'Dev folder',
      optIn: 'Opt-in',
      modifiedCount: (count: number) => `${count} modified`,
    },
    catalog: {
      empty: 'No cached catalog is loaded yet.',
      updated: (date: string) => `Catalog updated ${date}`,
      install: 'Install',
      installed: 'Installed',
      previewReady: 'Works in Preview',
      usesLabel: 'Uses',
      uses: {
        ship: 'Ship status',
        shape: 'Ship hull shape',
        contacts: 'Sensor contacts',
        events: 'Ship events',
        panels: 'Flat display panels',
        holograms: '3D hologram displays',
        mixins: 'Game hooks',
        audio: 'Sound and voice playback',
        effects: 'Particles and ship effects',
        lights: 'Dynamic lights',
        parts: 'Moving 3D parts',
        packs: 'Installed asset packs',
        actors: 'Animated characters and NPCs',
        world: 'World and city terrain data',
        ui: 'Dialog cards and interaction prompts',
        storage: 'Saved mod data on this computer',
      },
    },
    advanced: {
      folderLabel: 'Managed mods folder',
      serversLabel: 'Local servers allowed to run unsigned mods',
      serversHint: 'One private IPv4 address per line (10.x, 172.16-31.x, or 192.168.x).',
      saveServers: 'Save Allowlist',
      serversSaved: 'Allowlist saved.',
      linuxDisplayLabel: 'Linux Display',
      useXwayland: 'Use XWayland (X11)',
      logLabel: 'Mod loader log',
      openLog: 'Open Log File',
      logEmpty: 'No log lines yet.',
    },
    bundled: {
      banner: (count: number) => (count === 1 ? 'This ship includes 1 bundled mod pack.' : `This ship includes ${count} bundled mod packs.`),
      installSelected: 'Install Bundled Packs',
      dismiss: 'Not Now',
      status: {
        installed: 'Installed',
        outdated: 'Update available',
        missing: 'Not installed',
        unsigned: 'Unsigned',
        invalid: 'Invalid',
      },
    },
  },
  modEffects: {
    title: 'Mod Effects',
    empty: 'Select one part to edit mod effect tags.',
    currentGroup: 'Group tags',
    noGroupEditHint: 'Copy the updated tags into the game group field until direct group editing is wired.',
    copyTag: 'Copy Tags',
    copied: 'Tags copied.',
    apply: 'Apply Tags',
    clear: 'Clear',
    sections: {
      display: 'Display',
      anim: '3D Motion',
      light: 'Dynamic Light',
      model: 'Custom Model Rig',
    },
    eligibility: {
      ok: 'Face is eligible for a mod display.',
      notFlat: 'Pick a flat, rectangular face for a mod display.',
      notPainted: 'Give this face a flat painted color or material before tagging it as a display.',
      glowHint: 'Tip: turning on face glow makes displays stay bright in dim rooms.',
      notLevel: 'Hologram displays need a level face (top pointing up).',
    },
    display: {
      kind: 'Kind',
      pack: 'Pack (optional)',
      look: 'Look',
      high: 'High contrast',
      scale: 'Scale (%)',
      up: 'Rising plate (-up)',
    },
    anim: {
      motion: 'Motion',
      axis: 'Axis',
      speed: 'Speed (tenths)',
      range: 'Range (tenths)',
      trigger: 'Trigger',
      pivot: 'Pivot',
    },
    light: {
      color: 'Color (hex)',
      range: 'Range (ft)',
      behavior: 'Behavior',
      cone: 'Spot cone (deg, optional)',
    },
    model: {
      pack: 'Model pack',
      rig: 'Rig ID',
      trigger: 'Trigger',
    },
    previewNote: 'Static preview of the generated tags below.',
  },
  // The end of the writers' blocks.
} as const;

/** How F1 shows an edit-mode hull tool's way: its shelf button and menu. The key follows it (shownOf). */
const hullToolWay = (op: HullToolOp): string => `${BASE.hullTools[op]} on the tool shelf or in ${BASE.menu.tools}`;

/** How F1 shows the way to a choice of the header's Snap menu. */
const SNAP_WAY = 'Snap in the header';

type FalloffName = 'smooth' | 'sphere' | 'root' | 'sharp' | 'linear' | 'constant';
/** The falloffs' rows, all reached the same way. */
const falloffRows = (what: Readonly<Record<FalloffName, string>>): Readonly<Record<`proportional.${FalloffName}`, { way: string; what: string }>> =>
  Object.fromEntries(Object.entries(what).map(([k, w]) => [`proportional.${k}`, { way: `{key:proportional.menu}, or Proportional in the header`, what: w }])) as Record<`proportional.${FalloffName}`, { way: string; what: string }>;

/**
 * The F1 list's words for each action, in the keymap's order (shared/keys.ts KEYMAP). `way` is how to reach it without
 * its key (a menu, the shelf, a button), shown before the key; `what` is what it does. A bindable key the words name is
 * written {key:<action>}, and a drag on a mouse button {drag:<action>}, so a rebinding shows in them.
 */
const KEYMAP_TEXT = {
  // File
  'file.new': {
    what: 'Starts a new design in a new tab.',
  },
  'file.open': {
    what: 'Opens a design in a new tab, or shows the tab where it is already open.',
  },
  'file.openInNewWindow': {
    way: 'Ctrl+click in the project list',
    what: 'Opens a design in another window.',
  },
  'file.openFolder': {
    what: 'Chooses the project folder the design list shows.',
  },
  'library.open': {
    way: `${BASE.menu.file} › ${PROP.library} › ${PROP.open}`,
    what: "Opens the project's prop library, Props.SoH, in a tab of its own. With none there yet, asks to make one.",
  },
  'library.reload': {
    way: `${BASE.menu.file} › ${PROP.library} › ${PROP.reload}`,
    what: "Reads the prop libraries this design's placed props come from again, and brings the props the library changed up to date, as one undo step.",
  },
  'library.relocate': {
    way: `${BASE.menu.file} › ${PROP.library} › ${BASE.menu.relocateLibrary}`,
    what: "Asks where a prop library went when the design can't find it, then links the placed props to the file you choose, as one undo step. Only the library they came from can be chosen.",
  },
  'file.import': {
    way: `${BASE.menu.file} › ${BASE.menu.import}`,
    what: "Imports an OBJ, glTF or STL model with a preview: the file's origin lands on the 3D cursor, as one undo step.",
  },
  'file.export': {
    way: `${BASE.menu.file} › ${BASE.menu.export}`,
    what: 'Writes the selected parts or the whole design to an OBJ or GLB file for other 3D tools.',
  },
  'file.save': {
    what: 'Saves the design.',
  },
  'file.saveAs': {
    what: 'Saves the design under a new name.',
  },
  'file.shipProperties': {
    way: `${BASE.menu.file} › ${BASE.menu.shipProperties}`,
    what: "Opens the Systems tab at the ship's name, description, kind and streamlining.",
  },
  'file.finalize': {
    way: `${BASE.menu.file} › ${BASE.menu.finalize}`,
    what: 'Opens Finalize in the Launch tab. It checks the design, works on a copy to add volume, and writes Name.final.SoH beside the design. The design itself is never changed.',
  },
  'file.bringBackNotes': {
    way: `${BASE.menu.file} › ${BASE.menu.bringBackNotes}`,
    what: "Lists the copies of ships' rooms, names and notes that Drydock keeps on this PC, and puts the one you select into the open design as one undo step. For a ship that was moved or renamed after a save in the game's designer.",
  },
  'file.saveToLibrary': {
    way: `${BASE.menu.file} › ${BASE.menu.saveToLibrary}`,
    what: 'Sends the final copy of the design to your game library through the library hook. Runs Finalize first when the design changed since its final copy was made.',
  },
  'problem.next': {
    what: `Goes to the next place where something is wrong with the ship: the camera moves there, and the place is marked. It works on every tab and passes over the details. In ${PREVIEW}, {key:preview.tune} opens the sliders.`,
  },
  'problem.previous': {
    what: 'Goes to the previous place where something is wrong with the ship.',
  },
  'file.close': {
    what: 'Closes this tab, asking first if there are unsaved changes. Closing the last tab leaves the window open, ready to start or open a design.',
  },
  'job.first': {
    way: 'First name in the row over the view',
    what: 'Shows Materials on Surface, Layout on Interior, or Volumes and modules on Systems.',
  },
  'job.second': {
    way: 'Second name in the row over the view',
    what: 'Shows Detailing on Surface, Furnish on Interior, or Ship on Systems.',
  },
  'job.third': {
    way: 'Third name in the row over the view',
    what: 'Shows Crew on Interior.',
  },
  'tab.next': {
    way: 'Tab strip',
    what: 'Shows the next design tab, and the first after the last.',
  },
  'tab.previous': {
    way: 'Tab strip',
    what: 'Shows the previous design tab, and the last before the first.',
  },
  // Edit
  'edit.undo': {
    what: 'Takes back the last change.',
  },
  'edit.redo': {
    what: 'Puts back the change you took back.',
  },
  'repeat.last': {
    way: `${BASE.menu.edit} › ${BASE.menu.repeatLast}`,
    what: 'Does the last action again (a duplicate, an Add, a paste, a join, a separate, a hide, Selection to Cursor), or the last move, turn or resize of parts again on the parts selected now, about the pivot as it is now. One undo step each time. In a text field the key types as usual.',
  },
  'history.list': {
    way: `${BASE.menu.edit} › ${BASE.menu.undoHistory}`,
    what: "Lists the design's undo steps, Claude's marked, with the one it is at now. Choosing one undoes or redoes every step between, one at a time.",
  },
  'object.copy': {
    way: `${BASE.menu.edit} › ${BASE.menu.copy}`,
    what: "Copies the selected parts to Drydock's own clipboard, which every Drydock window can paste from. In a text field the key copies text as usual.",
  },
  'object.paste': {
    way: `${BASE.menu.edit} › ${BASE.menu.paste}`,
    what: "Pastes the copied parts with their center on the 3D cursor, as one undo step, and selects them. Pictures the design doesn't have go onto shared sheets of its palette, and repeating textures into free slots. Whole props copied in the prop library paste linked to it. In a text field the key pastes text as usual.",
  },
  'object.pastePlain': {
    way: `${BASE.menu.edit} › ${BASE.menu.pastePlain}`,
    what: 'Pastes the copied parts as Paste does, but always as plain parts: props copied from the prop library come without their link to it.',
  },
  'search.menu': {
    way: `${BASE.menu.edit} › ${BASE.menu.search}`,
    what: "Opens a search of every action and its key at the pointer. Enter runs the lit one; those that can't run now are grayed, with the reason.",
  },
  'add.menu': {
    way: `the ${BASE.menu.add} menu in the menu bar`,
    what: `Opens the Add menu at the pointer, on Model and Interior: the shapes, furniture, ${BASE.actions['tool.loft']}, ${ADD.kitPiece} and ${ADD.prop}. A shape lands at the 3D cursor.`,
  },
  'add.box': {
    way: `${BASE.menu.add} › ${ADD.box}`,
    what: 'Adds a box 2 m a side, centered on the 3D cursor, as one undo step. Its panel changes the size and part type until the next step.',
  },
  'add.wedge': {
    way: `${BASE.menu.add} › ${ADD.wedge}`,
    what: 'Adds a wedge 2 m a side, centered on the 3D cursor and rising toward +Y, as one undo step. Its panel changes the size, slope, axis and part type until the next step.',
  },
  'add.cylinder': {
    way: `${BASE.menu.add} › ${ADD.cylinder}`,
    what: 'Adds a cylinder 1 m in radius and 2 m tall, centered on the 3D cursor, as one undo step. Its panel changes the size, segments, axis and part type until the next step.',
  },
  'add.cone': {
    way: `${BASE.menu.add} › ${ADD.cone}`,
    what: 'Adds a cone 1 m in radius and 2 m tall, centered on the 3D cursor, as one undo step. Its panel changes the size, segments, axis and part type until the next step.',
  },
  'add.sphere': {
    way: `${BASE.menu.add} › ${ADD.sphere}`,
    what: 'Adds a sphere 1 m in radius, centered on the 3D cursor, as one undo step. Its panel changes the radius, segments, rings, axis and part type until the next step.',
  },
  'add.capsule': {
    way: `${BASE.menu.add} › ${ADD.capsule}`,
    what: 'Adds a capsule 0.5 m in radius and 2 m tall, centered on the 3D cursor, as one undo step. Its panel changes the size, segments, axis and part type until the next step.',
  },
  'add.torus': {
    way: `${BASE.menu.add} › ${ADD.torus}`,
    what: 'Adds a torus with a 1 m ring and a 0.25 m tube, centered on the 3D cursor, as one undo step. Its panel changes the sizes, segments, sides, axis and part type until the next step.',
  },
  'add.kitPiece': {
    way: `${BASE.menu.add} › ${ADD.kitPiece}`,
    what: "Asks for a library design, then places its first kit piece with the bottom of its box on the 3D cursor, as one undo step. Its panel chooses another piece and the group until the next step.",
  },
  'add.prop': {
    way: `${BASE.menu.add} › ${ADD.prop}`,
    what: "Places a prop from the project's prop library, linked to the library, as one undo step. The next click in the view says where it stands. Until then it is on the floor of the chosen room or the floor shown, or at the 3D cursor. Its panel chooses another prop, Linked or Appended, and the rooms its parts go in until the next step.",
  },
  'add.furniture': {
    way: `${BASE.menu.add} › ${ADD.furniture}`,
    what: "Places a piece of Drydock's furniture set, as plain parts, in one undo step. The next click in the view says where it stands. Until then it is on the floor of the chosen room or the floor shown, or at the 3D cursor. Its panel chooses another piece and the room it goes in until the next step.",
  },
  'add.asMesh': {
    way: `${BASE.menu.add} › ${ADD.asMesh}`,
    what: "Ticks or unticks adding the next shapes as Mesh parts, which are detail and don't count toward the hull volume. The tick stays with this tab, adds nothing, and goes into the design with the next shape added, in the same undo step.",
  },
  'door.make': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headDoor} › ${BASE.actions['door.make']}`,
    what: 'Makes the selected Mesh or Hull parts into one door, with all its motion states, its doorway void, walk path and switches, as one undo step. Its panel changes the motion, size, access and sides until the next step.',
  },
  'door.editMotion': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headDoor} › ${BASE.menu.editMotion}`,
    what: "Opens the selected door's motion, size, access and sides in a panel, as they are now. Nothing changes until a value does; the first change is one undo step, and later ones change that step. A door made in the game keeps its states until its motion is changed.",
  },
  'door.play': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headDoor} › ${BASE.actions['door.play']}`,
    what: "Plays the selected door from Closed to Open and back in the view, one stored state every 50 ms as the game moves it. Run again, it stops. The design doesn't change: no undo step, nothing saved.",
  },
  'gear.make': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headGear} › ${BASE.actions['gear.make']}`,
    what: 'Makes the selected Mesh or Hull parts into one landing gear that folds, a piece each. Its panel first asks which pose each was modeled in, then shows the timeline with the hinges and slides.',
  },
  'gear.editMotion': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headGear} › ${BASE.menu.editMotion}`,
    what: "Opens the selected landing gear's timeline, pieces and moves in the panel. Nothing changes until a value does; the first change is one undo step, and later ones change that step.",
  },
  'gear.play': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headGear} › ${BASE.actions['gear.play']}`,
    what: "Plays the selected landing gear from Landed to Flying and back in the view, one stored state every 50 ms as the game moves it. Run again, it stops. The design doesn't change.",
  },
  'gear.takeOut': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headGear} › ${BASE.actions['gear.takeOut']}`,
    what: 'Hides the selected landing gear and gives you its landed pieces as Mesh parts, for any modeling tool, as one undo step.',
  },
  'gear.putBack': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headGear} › Restore Pieces`,
    what: "Puts what was taken out of a landing gear back into it, as it is now, and makes the gear's states again, as one undo step.",
  },
  'gear.addPieces': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headGear} › Add Pieces`,
    what: 'Adds the Mesh or Hull parts selected beside a landing gear, or beside its taken-out parts, as new pieces of it, as one undo step.',
  },
  'gear.mirror': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headGear} › Mirror Gear`,
    what: "Makes the same landing gear on the other side of the ship, or brings the one it made before up to date, as one undo step.",
  },
  'turret.make': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headTurret} › ${BASE.actions['turret.make']}`,
    what: 'Makes the selected Mesh or Hull parts into one turret, a base that turns and a gun that tilts on it. Its panel says which part is which and shows where it turns and fires before anything is made.',
  },
  'turret.edit': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headTurret} › ${BASE.actions['turret.edit']}`,
    what: "Opens the selected turret's panel: where it turns and fires, its gunner, and a ring and an arc in the view that turn the gun. Turning it changes nothing in the design.",
  },
  'turret.takeOutBase': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headTurret} › Detach Base`,
    what: 'Takes the base out of the selected turret as a Mesh part, for any modeling tool, as one undo step. The turret keeps where it turns and fires.',
  },
  'turret.takeOutGun': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headTurret} › Detach Gun`,
    what: 'Takes the gun out of the selected turret as a Mesh part, for any modeling tool, as one undo step. The turret keeps where it turns and fires.',
  },
  'turret.useAsBase': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headTurret} › Use as Base`,
    what: 'Puts the selected Mesh or Hull parts into the selected turret as its base, as one undo step. A base that was there comes out as a Mesh part.',
  },
  'turret.useAsGun': {
    way: `${BASE.menu.movingParts} › ${BASE.menu.headTurret} › Use as Gun`,
    what: 'Puts the selected Mesh or Hull parts into the selected turret as its gun, as one undo step. A gun that was there comes out as a Mesh part.',
  },
  'prop.make': {
    way: `${BASE.menu.object} › ${PROP.menu} › ${PROP.make}`,
    what: "In the prop library, makes the selected parts one new prop, with a door's helpers brought along, as one undo step. Its panel names the prop until the next step.",
  },
  'prop.update': {
    way: `${BASE.menu.object} › ${PROP.menu} › ${PROP.update}`,
    what: "In the prop library, makes a prop of the selection: the parts of one prop, with any free parts to add. Its parts left out leave it, but hidden and locked ones stay. One undo step; its panel renames the prop until the next step.",
  },
  'prop.dissolve': {
    way: `${BASE.menu.object} › ${PROP.menu} › ${PROP.dissolve}`,
    what: "In the prop library, ends the selected prop: its parts stay as plain parts, as one undo step. Designs that placed it keep their copies.",
  },
  'prop.makeLocal': {
    way: `${BASE.menu.object} › ${PROP.menu} › ${PROP.makeLocal}`,
    what: "Cuts the link between each placed prop in the selection and the library: its parts stay as they are, as plain parts, and stop following library changes. A prop goes local whole, even with only one of its parts selected. One undo step.",
  },
  'prop.revert': {
    way: `${BASE.menu.object} › ${PROP.menu} › ${PROP.revert}`,
    what: "Gives the selected placed parts the library's paint and shape again, as this design last read the library. With all of a placed prop selected, the parts deleted from it come back too. Placement, rooms and settings stay. One undo step.",
  },
  'tool.loft': {
    way: 'Loft on the tool shelf',
    what: 'Starts a new hull form at the 3D cursor and shows its sections beside the view. Until you change it there, each click along it in the view adds a section.',
  },
  'loft.drag': {
    way: "{drag:select.click} a loft's ring or dots",
    what: 'While a form is new: a ring dragged along it moves its section; the side dots set its width, the top and bottom dots its height, the middle dot its center height. Shift gives fine steps, Ctrl puts the value on the grid.',
  },
  'object.delete': {
    way: `${BASE.menu.object} › ${BASE.menu.objectDelete}`,
    what: 'Deletes the selected parts, as one undo step.',
  },
  'object.duplicate': {
    way: `${BASE.menu.object} › ${BASE.menu.objectDuplicate}`,
    what: 'Copies the selected parts, and the copies follow the pointer until a click puts them down. {key:transform.cancel} or a right click makes no copies. One undo step.',
  },
  'object.duplicateLinked': {
    way: `${BASE.menu.object} › ${BASE.menu.objectDuplicateLinked}`,
    what: 'Copies the selected Hull and Mesh parts as linked duplicates, which share one surface: a change to the shape or paint of one changes them all, each in its own place. The copies follow the pointer as with {key:object.duplicate} until a click puts them down; {key:transform.cancel} or a right click makes no copies. Other parts are copied on their own. Parts of a placed prop are copied as the whole prop, still linked to the prop library.',
  },
  'object.mirrorTwin': {
    way: `${BASE.menu.object} › ${BASE.menu.objectMirrorTwin}`,
    what: 'Copies the selected parts to the other side so that their text and pictures read right there. The mirror plane is the one a part is kept symmetric about, or else the centerline of the ship. One undo step.',
  },
  'object.unlink': {
    way: `${BASE.menu.object} › ${BASE.menu.objectUnlink}`,
    what: 'Takes the selected linked duplicates out of their group: each keeps its shape and is changed on its own from then on. One undo step.',
  },
  'object.group': {
    way: `${BASE.menu.object} › ${BASE.actions['object.group']}…`,
    what: 'Makes one group of the selected parts and asks for its name. A click then takes the whole group. A group selected with other parts stays a group inside the new one. One undo step.',
  },
  'object.ungroup': {
    way: `${BASE.menu.object} › ${BASE.actions['object.ungroup']}`,
    what: 'Takes the selected group apart. Its parts, and the groups in it, stay as they are. One undo step.',
  },
  'object.detachLines': {
    way: `${BASE.menu.object} › ${BASE.things.linesMenu} › ${BASE.actions['object.detachLines']}`,
    what: 'Takes the panel lines off their hull: they stay where they are when it moves, and a click takes them by themselves. One undo step.',
  },
  'object.attachLines': {
    way: `${BASE.menu.object} › ${BASE.things.linesMenu} › ${BASE.actions['object.attachLines']}`,
    what: 'Makes the selected Mesh or Decal parts panel lines of the hull they lie on: one click takes both, and they follow every change of it. One undo step.',
  },
  'select.panelLines': {
    way: `${BASE.menu.object} › ${BASE.things.linesMenu} › ${BASE.actions['select.panelLines']}`,
    what: 'Selects the panel lines of the selected hull without the hull, to paint or change them alone. A double click on them does the same.',
  },
  'select.inside': {
    way: 'Two clicks of {key:select.click} in place',
    what: 'Goes inside a group, where a click takes one thing of it; {key:tool.cancel} or a click elsewhere leaves. On a hull or a station: takes the part under the pointer alone, such as panel lines without their hull.',
  },
  'object.join': {
    way: `${BASE.menu.object} › ${BASE.menu.objectJoin}`,
    what: "Joins the selected Hull and Mesh parts into the active one, as one undo step. The active part keeps its settings, and the other parts are gone. Linked duplicates and parts with live symmetry on can't be joined.",
  },
  'object.separateLoose': {
    way: `${BASE.menu.object} › ${BASE.menu.objectSeparateLoose}`,
    what: 'Splits each selected Hull or Mesh part into one part for each loose piece (faces sharing no corner), as one undo step. The new parts keep the settings of the part they came from.',
  },
  'object.hide': {
    way: `${BASE.menu.object} › ${BASE.menu.showHide} › ${BASE.menu.hideSelected}`,
    what: 'Hides the selected parts with the game\'s own hide flag, saved in the file, as one undo step. A hidden part is not drawn, selected or snapped to; the checks still count it.',
  },
  'object.hideUnselected': {
    way: `${BASE.menu.object} › ${BASE.menu.showHide} › ${BASE.menu.hideUnselected}`,
    what: 'Hides every shown part but the selected ones, as one undo step.',
  },
  'object.showHidden': {
    way: `${BASE.menu.object} › ${BASE.menu.showHide} › ${BASE.menu.showHidden}`,
    what: 'Shows every hidden part again and adds them to the selection, as one undo step.',
  },
  'object.lock': {
    way: `${BASE.menu.object} › ${BASE.menu.showHide} › ${BASE.menu.lockSelected}`,
    what: "Locks the selected parts with the game's own lock flag, as one undo step. A locked part is still drawn and snapped to, but a click or a box passes it by. The game's designer only refuses to change it.",
  },
  'object.unlockAll': {
    way: `${BASE.menu.object} › ${BASE.menu.showHide} › ${BASE.menu.unlockAll}`,
    what: 'Unlocks every locked part, as one undo step.',
  },
  'tool.hull': {
    way: `The tool shelf, the ${BASE.menu.tools} menu, right click ({key:view.contextMenu}) or the tool menu ({key:tool.menu})`,
    what: "Opens a hull tool's options beside the view, with a preview of the change. Apply makes it as one undo step; Cancel or {key:tool.cancel} leaves the design as it was.",
  },
  'tool.apply': {
    way: 'Apply in the options',
    what: "Applies the open hull tool with the values it shows, as one undo step.",
  },
  'tool.cancel': {
    what: "Calls off what a tool is doing: a stroke or a box being drawn, B's wait, the measure's points, Set scale…, Loft's clicks in the view (mid-drag, the section goes back) or an open hull tool. With none of those, takes the problem markers away.",
  },
  'loft.remove': {
    way: "The x on a section's row in the form's card",
    what: 'While a form is new: takes that section out of it. Until Loft ends, {key:loft.remove} away from a ring does nothing, so it never deletes parts.',
  },
  // View
  'view.frameAll': {
    what: 'Fits the whole design in the view.',
  },
  'view.frameSelected': {
    what: 'Fits the selected parts in the view.',
  },
  'view.localView': {
    way: `${BASE.menu.view} › ${BASE.menu.localView}`,
    what: 'Shows the selected parts alone, framed; pressed again, shows every part with the view as it was. It changes only the view: no undo step, nothing saved.',
  },
  'view.asInGame': {
    way: `${BASE.menu.view} › ${BASE.menu.asInGame}, or ${BASE.display.asInGame} over the view`,
    what: BASE.display.asInGameWhat,
  },
  'view.shipState': {
    way: `${BASE.menu.view} › ${BASE.menu.shipState}, or the button beside ${BASE.display.asInGame} over the view`,
    what: BASE.display.shipState.what,
  },
  'view.form': {
    way: `${BASE.menu.view} › ${BASE.menu.form}, or ${BASE.display.form} over the view`,
    what: BASE.display.formWhat,
  },
  'view.wireframe': {
    way: `${BASE.menu.view} › ${BASE.menu.wireframe}, or ${BASE.display.wireframe} over the view`,
    what: BASE.display.wireframeWhat,
  },
  'view.xray': {
    way: `${BASE.menu.view} › ${BASE.menu.xray}, or ${BASE.display.xray} over the view`,
    what: BASE.display.xrayWhat,
  },
  'view.faceOrientation': {
    way: `${BASE.menu.view} › ${BASE.menu.faceOrientation}, or ${BASE.display.faceOrientation} over the view`,
    what: BASE.display.faceOrientationWhat,
  },
  'view.floorView': {
    way: `${BASE.menu.view} › ${BASE.menu.floorView}`,
    what: "Turns the floor view on or off: the view is cut {length:floorCut} above the floor under the view's center, so its walls read as a plan, and the floors below stay in view. The strip over the view sets another height. The status bar names the floor's rooms while it is on. While you stand or walk, the cut rises to the next floor up, so the rooms of the floor shown appear whole, ceilings included; on the highest floor it lifts. Only the view changes: no undo step, nothing saved.",
  },
  'floor.up': {
    way: `${BASE.menu.view} › ${BASE.menu.floorUp}`,
    what: "Shows the next floor up, by the heights of the rooms' floors. The floor view turns on at the floor under the view's center when it is off.",
  },
  'floor.down': {
    way: `${BASE.menu.view} › ${BASE.menu.floorDown}`,
    what: "Shows the next floor down, by the heights of the rooms' floors. The floor view turns on at the floor under the view's center when it is off.",
  },
  'view.heightCut': {
    way: `${BASE.menu.view} › ${BASE.menu.heightCut}`,
    what: 'Turns the height cut on or off: everything above a height is cut away from the view, set in the strip over the view by typing or with its slider. It replaces the floor view. Only the view changes: no undo step, nothing saved.',
  },
  'view.standHere': {
    way: `${BASE.menu.view} › ${BASE.menu.standHere}, then a click on a floor`,
    what: 'Puts the camera at eye height over the floor point, looking level the way the view faced, in perspective. The eye height is in Preferences › View. With the floor view on, the cut rises to the next floor up while you stand; a height cut rises to at least {length:standCut} over your eye. Moving the camera away puts the cut back. Only the view changes: no undo step, nothing saved.',
  },
  'view.walk': {
    way: `${BASE.menu.view} › ${BASE.menu.walk}`,
    what: "Walks or flies the camera through the ship, as Blender's Walk Navigation: {key:walk.forward}, {key:walk.left}, {key:walk.back} and {key:walk.right} move, {key:walk.up} and {key:walk.down} go up and down, {key:walk.fast} goes faster, and the mouse looks around. Nothing stops the camera at a wall. {keyList:walk.keep} or a left click keeps the view; {keyList:walk.cancel} or a right click puts the camera back. Leaving the tab or the window puts it back too. Only the view changes: no undo step, nothing saved.",
  },
  'walk.forward': { what: 'Moves the camera the way it looks, while held.' },
  'walk.back': { what: 'Moves the camera back from the way it looks, while held.' },
  'walk.left': { what: 'Moves the camera to the left, while held.' },
  'walk.right': { what: 'Moves the camera to the right, while held.' },
  'walk.up': { what: 'Moves the camera straight up, while held.' },
  'walk.down': { what: 'Moves the camera straight down, while held.' },
  'walk.fast': { what: 'Moves three times faster while held.' },
  'walk.keep': { way: 'Left click while walking', what: 'Ends the walk and keeps the view where it is.' },
  'walk.cancel': { way: 'Right click while walking', what: 'Ends the walk and puts the camera back where it was.' },
  // Preview (renderer/preview/): drafts for the owner's text pass.
  'view.preview': {
    way: `${BASE.menu.view} › ${BASE.menu.preview}`,
    what: "Runs the ship by the game's own rules, so you can walk through it: walls stop you, doors open, ladders and lifts work. It runs a copy, so nothing you do there changes the design. {keyList:preview.leave} brings you back to the view as it was.",
  },
  'preview.forward': { what: 'Walks forward, while held.' },
  'preview.back': { what: 'Walks backward, while held.' },
  'preview.left': { what: 'Steps to the left, while held.' },
  'preview.right': { what: 'Steps to the right, while held.' },
  'preview.run': { what: 'Runs instead of walking, while held.' },
  'preview.up': { what: 'On a ladder, in water or without gravity, moves up while held.' },
  'preview.down': { what: 'On a ladder, in water or without gravity, moves down while held.' },
  'preview.jump': { what: 'Jumps. In space, in water or wherever else you can\'t jump, brakes while held.' },
  'preview.crouch': { what: 'Crouches while held.' },
  'preview.sit': { what: 'Sits down, or stands up again.' },
  'preview.prone': { what: 'Lies down, or stands up again.' },
  'preview.keepGoing': { what: 'Keeps you walking forward with no key held.' },
  'preview.use': { what: 'Opens or closes the door you look at. With no door there, takes hold of the ladder in reach, or lets go of it.' },
  'preview.light': { what: "Turns the light of your suit on or off. The ship's lights are off until it has power." },
  'preview.door': { what: 'Opens or closes the door whose button you look at.' },
  'preview.lock': { what: 'Locks or unlocks the door whose button you look at.' },
  'preview.brighter': { what: 'Turns up the lights of the room you are in.' },
  'preview.darker': { what: 'Turns down the lights of the room you are in.' },
  'preview.stop': { what: 'In a lift, sends it to the stop with that number.' },
  'preview.cursor': { what: 'Frees the cursor so you can use the panels while the ship runs on, or takes it back. A right click in the view does the same.' },
  'preview.hand': { what: 'Frees the cursor for as long as you hold it.' },
  'preview.setting': { what: 'Changes where the ship is: on the ground, in space, in the air or under water.' },
  'preview.power': { what: "Turns the ship's power on or off. This switch is Drydock's own: in the game the crew brings the power up." },
  'preview.gear': { what: 'Folds or lowers all the landing gear at once. In the game, the pilot does this at the helm.' },
  'preview.level': { what: 'While you float tilted in space, turns you level with the ship, still facing the same way, for as long as you hold it.' },
  'preview.view': { what: 'Changes between your own eyes and a camera behind you. From above, goes back to the one you had.' },
  'preview.body': { what: "Changes between the body of the game's default human and that of your own character, whose file you choose in Preferences › View. Drydock remembers your choice." },
  'preview.keys': { what: "Changes between the game's two sets of keys, Classic and Modern. Keys you changed yourself stay as they are, and Drydock remembers your choice." },
  'preview.again': { what: 'Starts again from where you are, in the design as it is now. From outside the ship it takes you aboard.' },
  'preview.leave': { what: `Leaves ${PREVIEW}, with the view as it was before. The key that starts ${PREVIEW} leaves it, too.` },
  'preview.leaveHere': { what: `Leaves ${PREVIEW} with the view where you are, and selects the part you look at.` },
  'preview.crew': { what: 'Opens or closes the list of everyone aboard, with what each is doing and what stopped them.' },
  'preview.crewUp': { what: 'Chooses the row above, in the crew list or in an open window of orders.' },
  'preview.crewDown': { what: 'Chooses the row below, in the crew list or in an open window of orders.' },
  'preview.mission': { what: 'Opens or closes the Spacecraft window, where you give the ship its mission.' },
  'preview.units': { what: 'Opens or closes the Unit Orders window, where you give orders to the people aboard.' },
  'preview.windowLeft': { what: 'In a window of orders, chooses the button to the left.' },
  'preview.windowRight': { what: 'In a window of orders, chooses the button to the right.' },
  'preview.tune': { what: "Opens the Systems tab's sliders over the running ship and frees the cursor for them. Volumes and the quality of the parts change while it flies, and each drag is one undo step in your design. The key again closes them. In the editor, {key:problem.next} goes to the next problem." },
  'preview.fight': { what: 'Opens or closes the fight panel, where you load a target, choose rounds and read what your shots did.' },
  'preview.fire': { what: 'At a turret, fires it for as long as you hold the key. The left mouse button does the same.' },
  'preview.above': { what: 'Looks straight down on you from above, with the way you face at the top. Press it again to go back.' },
  'preview.viewNearer': { what: 'In first or third person, moves the camera half a foot closer. From above, halves the height, and below 75 ft goes round to 2,400 ft.' },
  'preview.viewFarther': { what: 'In first or third person, moves the camera half a foot farther back. From above, doubles the height, and past 2,400 ft goes round to 75 ft.' },
  'preview.viewAngleDown': { what: 'In first or third person, brings the camera down by one degree. Hold it to go on.' },
  'preview.viewAngleUp': { what: 'In first or third person, raises the camera by one degree, once it stands back from your eyes. Hold it to go on.' },
  'preview.hudDimmer': { what: 'Makes the head-up display at the helm fainter. At zero it is off.' },
  'preview.hudBrighter': { what: 'Makes the head-up display at the helm stronger.' },
  'preview.chat': { what: 'Hides the chat of the crew, or shows it again. Free the cursor to scroll back in it.' },
  'preview.screen': { what: 'Hides everything drawn over the view: the crosshair, the lines of text and the head-up display. Press it again to show them.' },
  'preview.helm.pitchUp': { what: 'Raises the nose while held.' },
  'preview.helm.pitchDown': { what: 'Lowers the nose while held.' },
  'preview.helm.turnLeft': { what: 'Turns the ship to the left while held.' },
  'preview.helm.turnRight': { what: 'Turns the ship to the right while held.' },
  'preview.helm.rollLeft': { what: 'Rolls the ship to the left while held.' },
  'preview.helm.rollRight': { what: 'Rolls the ship to the right while held.' },
  'preview.helm.ahead': { way: BASE.keys.noClassic, what: 'Pushes the ship forward while held.' },
  'preview.helm.back': { way: BASE.keys.noClassic, what: 'Pushes the ship backward while held.' },
  'preview.helm.left': { what: 'Pushes the ship to the left while held.' },
  'preview.helm.right': { what: 'Pushes the ship to the right while held.' },
  'preview.helm.thrustUp': { what: 'Pushes the ship up while held.' },
  'preview.helm.thrustDown': { what: 'Pushes the ship down while held.' },
  'preview.helm.brakes': { what: 'Brakes the ship while held.' },
  'preview.helm.brakesAcross': { what: 'Stops the ship drifting sideways and up or down while held, and leaves its speed ahead.' },
  'preview.helm.allStop': { what: 'Sets every throttle to zero.' },
  'preview.helm.throttleUp': { what: 'Raises the throttle by one step.' },
  'preview.helm.throttleDown': { what: 'Lowers the throttle by one step.' },
  'preview.helm.throttleFull': { what: 'Sets the throttle to full ahead.' },
  'preview.helm.throttleFullBack': { what: 'Sets the throttle to full reverse.' },
  'preview.helm.moorings': { what: 'Secures or casts off the moorings.' },
  'preview.helm.headlight': { what: 'Turns the headlight on or off.' },
  'preview.helm.navigationLights': { what: 'Turns the navigation lights on or off.' },
  'preview.helm.beacons': { what: 'Turns the rotating beacons on or off.' },
  'preview.helm.strobes': { what: 'Turns the strobes on or off.' },
  'preview.helm.gear': { what: 'Extends or retracts the landing gear from the helm.' },
  'preview.helm.drive': { what: 'Turns the gravity drive on or off.' },
  'preview.helm.driveHold': { what: 'Changes the gravity drive between full power and holding.' },
  'preview.helm.plant': { what: 'Turns the power plant on or off.' },
  'preview.helm.reference': { what: 'Changes what the helm instruments read against: the planet, the system or the sector.' },
  'preview.helm.closeHullDoors': { what: 'Closes every hull door.' },
  'preview.helm.hullDoor': { what: 'Works the hull door from the helm, as a remote switch.' },
  'preview.helm.ftlEngage': { way: BASE.keys.noClassic, what: 'Engages or disengages the FTL drive.' },
  'preview.helm.ftlSelect': { way: BASE.keys.noClassic, what: 'Chooses which FTL drive the helm works.' },
  'preview.helm.lookRound': { way: BASE.keys.noClassic, what: 'While held, the mouse looks around and leaves the ship alone. Press it twice to look level again.' },
  'preview.helm.getUp': { way: BASE.keys.noClassic, what: 'Gets up from the helm.' },
  'preview.command.headlight': { what: 'Turns the headlight on or off.' },
  'preview.command.closeHullDoors': { what: 'Closes every hull door.' },
  'preview.command.hullDoor': { what: 'Works the hull door from the command seat, as a remote switch.' },
  'preview.command.camera': { what: 'Looks through a camera of the ship, or through your own eyes again.' },
  'preview.command.cameraNext': { what: 'Looks through the next camera.' },
  'preview.command.cameraBefore': { what: 'Looks through the camera before.' },
  'preview.command.asCommand': { what: 'Makes the command seat a command seat again.' },
  'preview.command.asEngineer': { what: 'Makes the command seat an engineer station. Someone must sit at a real one.' },
  'preview.command.asFireControl': { what: 'Makes the command seat a fire control station. Someone must sit at a real one.' },
  'preview.command.asHelm': { what: 'Makes the command seat the helm. Someone must sit at a real one.' },
  'preview.command.asNavigator': { what: 'Makes the command seat a navigator station. Someone must sit at a real one.' },
  'preview.command.asSensors': { what: 'Makes the command seat a sensor station. Someone must sit at a real one.' },
  'preview.command.asShields': { what: 'Makes the command seat a shield station. Someone must sit at a real one.' },
  'preview.panel.scopeUp': { what: 'Turns the view of the scope up while held.' },
  'preview.panel.scopeDown': { what: 'Turns the view of the scope down while held.' },
  'preview.panel.scopeLeft': { what: 'Turns the view of the scope left while held.' },
  'preview.panel.scopeRight': { what: 'Turns the view of the scope right while held.' },
  'preview.panel.scopeTop': { what: 'Shows the scope from above.' },
  'preview.panel.scopeToTarget': { what: 'Turns the view of the scope toward the target.' },
  'preview.panel.scopeZoomIn': { what: 'Zooms the scope in while held.' },
  'preview.panel.scopeZoomOut': { what: 'Zooms the scope out while held.' },
  'preview.panel.scopeZoomNormal': { what: 'Puts the zoom of the scope back to normal.' },
  'preview.panel.sensorsPower': { what: 'Turns the sensors on or off.' },
  'preview.panel.lockOn': { what: 'Locks on to the selected target.' },
  'preview.panel.unlock': { what: 'Releases the lock on the target.' },
  'preview.panel.scan': { what: 'Scans with the sensors.' },
  'preview.panel.bayNext': { what: 'Shows the next weapon bay.' },
  'preview.panel.bayBefore': { what: 'Shows the weapon bay before.' },
  'preview.panel.bayPowerLeast': { what: 'Sets the power of the bay to its lowest.' },
  'preview.panel.bayPowerMost': { what: 'Sets the power of the bay to its highest.' },
  'preview.panel.bayPowerLess': { what: 'Lowers the power of the bay while held.' },
  'preview.panel.bayPowerMore': { what: 'Raises the power of the bay while held.' },
  'preview.panel.fire': { what: 'Fires the weapon bay at the target chosen on its scope.' },
  'preview.panel.transporterPower': { what: 'Turns the transporter on or off.' },
  'preview.panel.transporterWorld': { what: 'Shows the world below on the transporter.' },
  'preview.panel.transporterRooms': { what: 'Shows the rooms you can transport to.' },
  'preview.panel.transporterSensors': { what: 'Shows what the sensors see on the transporter.' },
  'preview.panel.padsFewer': { what: 'Uses one transporter pad fewer.' },
  'preview.panel.padsMore': { what: 'Uses one transporter pad more.' },
  'preview.panel.beamFrom': { what: `Sets where to transport from. It does nothing in ${PREVIEW}.` },
  'preview.panel.beamTo': { what: `Sets where to transport to. It does nothing in ${PREVIEW}.` },
  'preview.panel.transporterCenter': { what: `Centers the map of the transporter. It does nothing in ${PREVIEW}.` },
  'preview.panel.ftlPower': { what: 'Turns the FTL drive on or off.' },
  'preview.panel.ftlSetting': { what: 'Changes the setting of the FTL drive.' },
  'preview.panel.ftlEngage': { what: 'Engages or disengages the FTL drive.' },
  'preview.panel.ftlSelect': { what: 'Chooses which FTL drive you work.' },
  'preview.panel.drive': { what: 'Turns the gravity drive on or off.' },
  'preview.panel.driveHold': { what: 'Changes the gravity drive between full power and holding.' },
  'preview.panel.turnTuneUp': { what: 'Adjusts the turn rate tuning of the drive while held.' },
  'preview.panel.turnTuneDown': { what: 'Adjusts the turn rate tuning of the drive while held.' },
  'preview.panel.turnTuneLeft': { what: 'Adjusts the turn rate tuning of the drive while held.' },
  'preview.panel.turnTuneRight': { what: 'Adjusts the turn rate tuning of the drive while held.' },
  'preview.panel.turnTuneHold': { what: 'Holds the turn rate tuning.' },
  'preview.panel.accelerationTuneLeft': { what: 'Adjusts the acceleration tuning of the drive while held.' },
  'preview.panel.accelerationTuneRight': { what: 'Adjusts the acceleration tuning of the drive while held.' },
  'preview.panel.accelerationTuneHold': { what: 'Holds the acceleration tuning.' },
  'preview.panel.plant': { what: 'Turns the power plant on or off.' },
  'preview.panel.plantTuneUp': { what: 'Adjusts the tuning of the power plant while held.' },
  'preview.panel.plantTuneDown': { what: 'Adjusts the tuning of the power plant while held.' },
  'preview.panel.plantTuneHold': { what: 'Holds the tuning of the power plant.' },
  'preview.panel.shieldsPower': { what: 'Turns the shields on or off.' },
  'preview.panel.shieldsBalance': { what: 'Balances the power of the six shields.' },
  'preview.panel.supplier1': { what: 'Selects power source 1 of those shown on the power relay.' },
  'preview.panel.supplier2': { what: 'Selects power source 2 of those shown on the power relay.' },
  'preview.panel.supplier3': { what: 'Selects power source 3 of those shown on the power relay.' },
  'preview.panel.supplier4': { what: 'Selects power source 4 of those shown on the power relay.' },
  'preview.panel.supplier5': { what: 'Selects power source 5 of those shown on the power relay.' },
  'preview.panel.supplier6': { what: 'Selects power source 6 of those shown on the power relay.' },
  'preview.panel.supplier7': { what: 'Selects power source 7 of those shown on the power relay.' },
  'preview.panel.supplier8': { what: 'Selects power source 8 of those shown on the power relay.' },
  'preview.panel.consumer1': { what: 'Selects power consumer 1 of those shown on the power relay.' },
  'preview.panel.consumer2': { what: 'Selects power consumer 2 of those shown on the power relay.' },
  'preview.panel.consumer3': { what: 'Selects power consumer 3 of those shown on the power relay.' },
  'preview.panel.consumer4': { what: 'Selects power consumer 4 of those shown on the power relay.' },
  'preview.panel.consumer5': { what: 'Selects power consumer 5 of those shown on the power relay.' },
  'preview.panel.consumer6': { what: 'Selects power consumer 6 of those shown on the power relay.' },
  'preview.panel.consumer7': { what: 'Selects power consumer 7 of those shown on the power relay.' },
  'preview.panel.consumer8': { what: 'Selects power consumer 8 of those shown on the power relay.' },
  'preview.panel.antidote': { what: 'Treats the patient with antidote.' },
  'preview.panel.antitoxin': { what: 'Treats the patient with antitoxin.' },
  'preview.panel.decontaminate': { what: 'Decontaminates the patient.' },
  'preview.panel.defibrillate': { what: 'Uses the defibrillator on the patient.' },
  'preview.panel.bandage': { what: 'Bandages the patient.' },
  'preview.panel.surgery': { what: 'Operates on the patient.' },
  'preview.panel.physicalTherapy': { what: 'Gives the patient physical therapy.' },
  'preview.panel.conditionBefore': { what: 'Shows the condition of the patient before.' },
  'preview.panel.conditionNext': { what: 'Shows the next condition of the patient.' },
  // The navigation chart: drafts for the owner's text pass (J4's).
  'preview.panel.chartNeighbors': { what: `Shows or hides the sectors next to yours. ${PREVIEW} has no chart of the sector, so nothing changes there.` },
  'preview.panel.chartNames': { what: `Changes which systems have their names on the chart of the sector. ${PREVIEW} has no chart of the sector, so nothing changes there.` },
  'preview.panel.chartRings': { what: 'Shows the orbits of the planets, then those of the moons too, then none.' },
  'preview.panel.chartWormholes': { what: `Shows or hides wormholes on the chart. There are none in ${PREVIEW}.` },
  'preview.panel.chartLeft': { what: 'Moves the view of the chart left while held.' },
  'preview.panel.chartRight': { what: 'Moves the view of the chart right while held.' },
  'preview.panel.chartUp': { what: 'Moves the view of the chart up while held.' },
  'preview.panel.chartDown': { what: 'Moves the view of the chart down while held.' },
  'preview.panel.chartCenter': { what: 'Puts the star in the middle of the chart.' },
  'preview.panel.chartToShip': { what: 'Puts your ship in the middle of the chart and keeps it there.' },
  'preview.panel.chartZoomIn': { what: 'Zooms the chart in while held.' },
  'preview.panel.chartZoomOut': { what: 'Zooms the chart out while held.' },
  // The UV editor (Surface B): drafts for the owner's text pass (mine).
  'uv.editor': { way: 'UVs in the Surface header', what: 'Opens or closes the UV editor beside the view, on any tab. It shows the selected faces over their texture.' },
  'uv.unwrapMenu': { way: 'Unwrap in the UV editor', what: 'Opens the Unwrap menu for the selected faces or parts, in the UV editor and in the view.' },
  'uv.pin': { way: 'Pin in the UV editor', what: 'Pins the selected corners, so no unwrap moves them. Pins show red.' },
  'uv.unpin': { way: 'Unpin in the UV editor', what: 'Unpins the selected corners.' },
  'uv.pack': { way: 'Pack Islands in the UV editor', what: "Packs the selected faces' islands into their texture as tightly as they fit, pinned islands left where they are." },
  'uv.stitch': { way: 'Weld › Stitch in the UV editor', what: 'Moves the island across each selected edge so its corners meet the selected ones, keeping the look.' },
  'uv.weldMenu': { way: 'Weld in the UV editor', what: 'Opens the Weld menu: put the selected corners at each spot on their middle, or stitch.' },
  'uv.align': { way: 'Align in the UV editor', what: 'Lines the selected corners up across the way they spread least.' },
  'uv.snapMenu': { way: 'Snap in the UV editor', what: 'Opens the Snap menu: put the selected corners on the nearest texel corner.' },
  'uv.pickIsland': { way: 'Double click in the UV editor', what: 'Selects the whole island under the pointer; with Shift it adds it.' },
  'uv.modeCorners': { way: 'Corners in the UV editor', what: 'Clicks select corners.' },
  'uv.modeEdges': { way: 'Edges in the UV editor', what: 'Clicks select edges: their two corners.' },
  'uv.modeIslands': { way: 'Islands in the UV editor', what: 'Clicks select whole islands.' },
  'uv.flip': { way: 'Align › Flip in the UV editor', what: 'Mirrors the selected corners across U or V, over the same image.' },
  'uv.rotate90': { way: 'Align › Rotate 90° in the UV editor', what: 'Turns the selected corners a quarter turn, over the same image.' },
  'uv.pan': { what: 'Holding it, a left drag slides the texture. From F3 it turns the Pan button on or off.' },
  'mesh.seamMenu': { way: 'Seams in the UV editor', what: 'Opens the Seams menu: mark or clear seams on the selected edges for the next unwrap, or mark them by angle or along the islands.' },
  'surface.mark': { way: 'Mark on the Surface tool shelf', what: 'Puts lettering, a picture or a name from the game on the hull. Green shows where it fits.' },
  'surface.lines': { way: 'Panel Lines on the Surface tool shelf', what: 'Draws panel lines on the hull through the points you click, or copies an area of the hull to a decal.' },
  'surface.linesFromEdges': { way: 'Lines from selected edges, in the Panel Lines tool', what: 'Draws panel lines along the edges selected in edit mode.' },
  'surface.selectBy': { way: 'Select in the header of the Surface tab', what: 'Opens a menu of the textures, slots, paint, effects and looks on the ship, and selects every face with the one you choose.' },
  'surface.makeLens': { way: 'Lens on the Surface tool shelf', what: 'Makes the selected parts into Light, Nav, Beacon or Strobe lenses.' },
  'uv.saveLayout': { way: 'Layout › Save UV Layout as Image in the UV editor', what: "Saves the selected texture's islands as a PNG at the texture's own size, clear behind the lines, to paint over in another program. The Layout menu also saves it with the texture's picture under the lines." },
  'paint.viewSource': { way: 'Source in the header', what: 'Shows each texture painted in layers as its layers make it, in full color. Only the view changes: no undo step, nothing saved.' },
  'paint.viewGame': { way: 'Game in the header', what: 'Shows each texture painted in layers as the game gets it: the sheet from the last commit. Only the view changes: no undo step, nothing saved.' },
  'paint.commitNow': { way: 'Commit in the header', what: 'Draws the layers of each texture that has changed onto its sheet, as one undo step. Saving does the same. Gray when every sheet matches its layers.' },
  'paint.startLayers': { way: 'Start Layers in the Layers panel', what: "Paints the selected texture in layers: its picture becomes the bottom layer, with an empty paint layer above it. The ship looks the same, with two exceptions for the game's textures, which are copied into the design. One over 2048 px on a side is scaled to fit (256 x 8192 becomes 64 x 2048) and looks a little softer up close. One with more than 256 colors can shift some of them slightly." },
  'paint.addLayer': { way: 'Add Layer in the Layers panel', what: 'Adds an empty paint layer above the selected layer, as one undo step.' },
  'paint.addFillLayer': { way: 'Add Fill Layer in the Layers panel', what: 'Adds a layer of one color above the selected layer, as one undo step. Its color can be changed at any time, or made a gradient, and a mask makes wear or dust of it.' },
  'paint.addImageLayer': { way: 'Add Image Layer in the Layers panel', what: 'Adds an image file as a layer above the selected layer, as one undo step. An image of another size asks whether to fit it or keep its pixels at the middle.' },
  'paint.duplicateLayer': { way: 'Duplicate Layer in the Layers panel', what: 'Copies the selected layer, with its settings, just above it, as one undo step.' },
  'paint.deleteLayer': { way: 'Delete Layer in the Layers panel', what: 'Deletes the selected layer, as one undo step. A texture keeps at least one layer.' },
  'paint.layerUp': { way: 'Move Layer Up in the Layers panel', what: 'Moves the selected layer up one place, as one undo step.' },
  'paint.layerDown': { way: 'Move Layer Down in the Layers panel', what: 'Moves the selected layer down one place, as one undo step.' },
  'sheet.newTrim': { way: 'New over the list of textures, then Trim Sheet…', what: 'Opens the form for a sheet of strips that many faces share. Make sheet makes it as one undo step.' },
  'sheet.newScreen': { way: 'New over the list of textures, then Display…', what: 'Opens the form for a console or wall display. Make display makes it as one undo step.' },
  'sheet.newText': { way: 'New over the list of textures, then Text…', what: 'Opens the form for a line of lettering on the selected texture. Add text makes it as one undo step.' },
  'sheet.trimPicture': { way: "Use as Trim Sheet or Edit Strips under the list of textures, or on a texture's menu", what: 'Opens the strips of the selected texture for editing in the UV editor. Mark its strips and pieces there, and faces can then be mapped to them. The picture is not changed.' },
  'sheet.mapBest': { way: 'Map to Best Strips under the strips in the UV editor', what: 'Lays each run of the selected faces along the strip that fits its height best, as one undo step. Only strips with a tick take part.' },
  'sheet.tryAnother': { way: 'Try Other Strips under the strips in the UV editor', what: 'Makes another choice of strips in place of the one Map to Best Strips just made. It stays one undo step.' },
  'sheet.pickRun': { way: 'Select Face Run under the strips in the UV editor, or Face Run in the Select menu', what: 'Selects the rest of the run each selected face is in: on along the wall, round corners and across parts, as far as the faces stay as high.' },
  'sheet.mapStrip': { way: 'Map beside a strip in the UV editor, or Follow Strip in the Unwrap menu', what: 'Lays the selected faces along the strip you mapped last, flipped and turned as set there, as one undo step.' },
  'view.clipBox': {
    way: `${BASE.menu.view} › ${BASE.menu.clipBox}`,
    what: 'Then drag a rectangle in the view: only what lies inside it is drawn and can be clicked, and the box stays put as the camera moves. Pressed while a box is set, it clears the box. Only the view changes: no undo step, nothing saved.',
  },
  'view.front': {
    what: 'Looks at the bow.',
  },
  'view.back': {
    what: 'Looks at the stern.',
  },
  'view.right': {
    what: 'Looks at the starboard side.',
  },
  'view.left': {
    what: 'Looks at the port side.',
  },
  'view.top': {
    what: 'Looks down from above, bow up.',
  },
  'view.bottom': {
    what: 'Looks up from below, bow up.',
  },
  'view.ortho': {
    what: 'Switches between perspective and orthographic.',
  },
  // Interior. Drafts for the owner's text pass.
  'view.gameParts': {
    way: `${BASE.menu.view} › ${BASE.menu.gameParts}`,
    what: "Shows the parts only the game reads, inside and on the hull, each kind in a color of its own: walkable spaces, crew paths, barriers, hull voids, see-through hull and switch points. They can then be selected and edited, and names of parts end in their numbers. Drydock keeps the choice for next time.",
  },
  'interior.block': { way: 'Room on the shelf, Interior › Layout', what: 'Click where a new room goes: a box, a round or a domed room, or a ball. It stands on the floor shown, and without one inside the room or hull part under the pointer.' },
  'interior.outline': { way: 'Room, By Corners on the shelf, Interior › Layout', what: "Click a room's corners on the floor, and drag a side to bend it. Backspace takes the last corner back. Enter, or a click on the first corner, closes the outline. With Snap on, sides go to steps of 15 degrees; or type a length, press Tab and type an angle. A double click ends it there, and a right click or Esc stops it from following the pointer." },
  'interior.useShape': { way: 'Room, From Model or Hull Interior on the shelf, Interior › Layout', what: 'From Model makes a room of a hull part\'s whole inside at one click, or of parts you modeled. Hull Interior makes one of a space that several parts enclose.' },
  'interior.platformBox': { way: 'Platform, Box on the shelf, Interior › Layout', what: 'Drag inside a room to draw a floor with its own gravity.' },
  'interior.platformCorners': { way: 'Platform, By Corners on the shelf, Interior › Layout', what: "Click a platform's corners inside a room. Enter closes the outline." },
  'interior.wholeFloor': { way: 'Platform, Whole Floor on the shelf, Interior › Layout', what: 'Click a height in a room to put a platform there that reaches the walls all around.' },
  'interior.behind': { way: 'While a room, hallway or platform is being placed', what: 'Goes on to the next part or room behind the one under the pointer.' },
  'interior.markEntrance': { way: 'Entrance on the shelf, Interior › Layout', what: 'Click the hull where people come in. With Ramp, Stairs or Ladder, Drydock cuts the hull there and builds the door and the way down. Placeholder adds no parts: the mark moves with its room, and shows how far down the ground is when the ship has landed.' },
  'interior.door': { way: 'Opening, Door on the shelf, Interior › Layout', what: 'Click a wall to put a door in it. The view shows both sides first, and whether the wall can be cut.' },
  'interior.opening': { way: 'Opening on the shelf, Interior › Layout', what: 'Click a wall to cut an open doorway through it.' },
  'interior.window': { way: 'Opening, Window on the shelf, Interior › Layout', what: 'Click a wall to put a window in it.' },
  'interior.corridor': { way: 'Hallway on the shelf, Interior › Layout', what: 'Click two doorways to join them, or click the corners of the way the hallway takes. It stretches when a room at its end moves. With Snap on, its stretches go to steps of 15 degrees; or type a length, press Tab and type an angle. A double click ends it there, and a right click or Esc stops it from following the pointer.' },
  'interior.steps': { way: 'Stairs and Lifts on the shelf, Interior › Layout', what: 'Click a floor, then another at a different height, to join them on foot.' },
  'interior.lift': { way: 'Stairs and Lifts, Lift on the shelf, Interior › Layout', what: 'Click the floor of each room where the lift stops.' },
  'interior.joinRooms': { way: 'Interior › Join Rooms', what: 'Joins the two selected rooms by a door, an opening or a hallway.' },
  'interior.mergeRooms': { way: 'Interior › Merge Rooms', what: 'Makes the selected rooms one room.' },
  'interior.splitRoom': { way: 'Interior › Split Room', what: 'Click a line across the selected room to make two rooms of it. Each half keeps what stands in it. With Snap on, the line goes to steps of 15 degrees; or type a length, press Tab and type an angle. A double click ends it there, and a right click or Esc stops it from following the pointer.' },
  'interior.tryShip': { way: 'Interior › Test Ship Fit', what: 'Shows whether a ship or a vehicle fits the selected room, at rest and on its way in, and the place on the floor nearest the opening where it does. The design stays as it is.' },
  'interior.viewFromFloor': { way: 'Interior › Align View to Floor', what: "Turns the view and the cut square to the selected room's own floor." },
  'interior.bakeLight': { way: 'Interior › Bake Room Light, or Light on the card of the room', what: 'Writes the light of the glowing faces in the selected rooms into the walls and objects around them, as the card has it set. Paint and textures stay as they are.' },
  'interior.clearLight': { way: 'Interior › Clear Baked Light, or Light on the card of the room', what: 'Takes the baked light off the selected rooms again. Glow you painted since stays, and rooms the bake set to Dim get their light back.' },
  'interior.deleteRoom': { way: 'Interior › Delete Room', what: 'Deletes the selected rooms with the parts Drydock keeps for them. What stands in them stays.' },
  'interior.layPaths': { way: 'Lay Crew Paths on the shelf, Interior › Crew', what: 'Lays the paths the crew walk, through the whole ship. Paths you laid by hand stay.' },
  'interior.route': { way: 'Test Route on the shelf, Interior › Crew', what: 'Click two places to see the way the crew take between them, or where it breaks and why.' },
  'interior.snap': { way: 'Snap in the row over the view, Interior tab', what: 'Turns snapping to rooms, their floors and the hull on or off in the Interior tab. Ctrl does the opposite while you drag.' },
  'interior.putOnFloor': { way: 'Interior › Put on Floor', what: 'Stands the selected things on the floor of their room. A thing also drags onto whatever is under the pointer.' },
  'interior.putOnWall': { way: 'Interior › Put on Wall', what: 'Click a wall to set the selected things against it, upright.' },
  'interior.hang': { way: 'Interior › Hang from Ceiling', what: 'Puts the selected things up under the ceiling of their room.' },
  'interior.row': { way: 'Interior › Row of Copies', what: 'Copies the selected things in a straight row, across the room or along a wall.' },
  'interior.ring': { way: 'Interior › Ring of Copies', what: 'Copies the selected things around a point you click.' },
  'interior.mirror': { way: 'Interior › Mirror Objects', what: 'Flips the selected things to the other side of their room. It makes no copy.' },
  'interior.align': { way: 'Interior › Align Objects', what: 'Lines the selected things up with the first one you selected, which stays where it is.' },
  'interior.space': { way: 'Interior › Space Evenly', what: 'Makes the gaps between the selected things equal, or sets every gap to a length.' },
  'interior.saveRoom': { way: 'Interior › Save Room', what: 'Keeps the selected rooms in the project library, with what stands in them, to place again in any ship.' },
  'interior.keepTurn': { way: 'The Arrange panel, or Interior › Keep Rotation', what: 'With it on, dragging and Put on move things without turning them.' },
  'interior.revertRoom': { way: 'Interior › Revert Room', what: 'Puts a placed copy of a saved room back as the library has it.' },
  'interior.finishInSurface': { way: 'Interior › Open in Surface', what: 'Opens the Surface tab with the same things selected, for UVs and painting.' },
  // Surface A Task 6. Draft for the owner's text pass.
  'view.animateEffects': {
    way: `${BASE.menu.view} › ${BASE.menu.animateEffects}, or Play in the header of the Surface tab`,
    what: 'Plays the surface effects as the game does, six frames a second, or pauses them on their first frame. Drydock keeps the choice for next time. The view redraws only while an effect is in sight.',
  },
  'view.saveImage': {
    way: `${BASE.menu.view} › ${BASE.menu.saveImage}`,
    what: 'Saves the view as a PNG, drawn as you see it with the 3D cursor and outlines in. The axis gizmo in the corner is left out.',
  },
  'view.flip': {
    what: 'Shows the opposite side of the current view.',
  },
  'view.pie': {
    way: `${BASE.menu.view} › ${BASE.menu.viewPie}`,
    what: `Opens the view pie around the pointer, as Blender's View pie: ${BASE.menu.left}, ${BASE.menu.right}, ${BASE.menu.bottom}, ${BASE.menu.top}, ${BASE.menu.front}, ${BASE.menu.back}, the projection switch (${BASE.menu.toPerspective} or ${BASE.menu.toOrtho}, whichever the view is not in), ${BASE.menu.frameSelected} and ${BASE.menu.walk}. Move the pointer toward one and click, or press its shortcut. With the key held, letting go selects the one you point at. Esc or a click away from the pie closes it. It works in both modes, so the views need no numpad.`,
  },
  // The 3D cursor, as Blender's: a point in the view new things go to. It moves no part and adds no undo step.
  'cursor.place': {
    way: `${BASE.menu.object} › ${BASE.cursor.snap} or ${BASE.menu.mesh} › ${BASE.cursor.snap} ({key:snap.menu})`,
    what: 'Puts the 3D cursor on the surface under the pointer, or on the ground where there is none, passing through hidden parts. A cursor move adds no undo step; the next save keeps it with the design.',
  },
  'view.cursorCenterFrame': {
    way: `${BASE.menu.view} › ${BASE.cursor.centerFrame}`,
    what: 'Puts the 3D cursor back at the world origin and fits the whole design in the view.',
  },
  'snap.menu': {
    way: `${BASE.menu.object} › ${BASE.cursor.snap}, or ${BASE.menu.mesh} › ${BASE.cursor.snap}`,
    what: `Opens the 3D Cursor menu at the pointer: ${BASE.cursor.toSelected}, ${BASE.cursor.toOrigin}, ${BASE.cursor.toGrid} and ${BASE.cursor.selectionToCursor}.`,
  },
  'cursor.toSelected': {
    way: `${BASE.menu.object} › ${BASE.cursor.snap} › ${BASE.cursor.toSelected}, or ${BASE.menu.mesh} › ${BASE.cursor.snap} › ${BASE.cursor.toSelected}`,
    what: 'Puts the 3D cursor at the center of the selected parts, or in edit mode of the selected points, edges or faces.',
  },
  'cursor.toOrigin': {
    way: `${BASE.menu.object} › ${BASE.cursor.snap} › ${BASE.cursor.toOrigin}, or ${BASE.menu.mesh} › ${BASE.cursor.snap} › ${BASE.cursor.toOrigin}`,
    what: 'Puts the 3D cursor at the world origin.',
  },
  'cursor.toGrid': {
    way: `${BASE.menu.object} › ${BASE.cursor.snap} › ${BASE.cursor.toGrid}, or ${BASE.menu.mesh} › ${BASE.cursor.snap} › ${BASE.cursor.toGrid}`,
    what: 'Moves the 3D cursor to the nearest grid crossing on all three axes. The grid size is set in Preferences, under Grid and snap.',
  },
  'selection.toCursor': {
    way: `${BASE.menu.object} › ${BASE.cursor.snap} › ${BASE.cursor.selectionToCursor}, or ${BASE.menu.mesh} › ${BASE.cursor.snap} › ${BASE.cursor.selectionToCursor}`,
    what: 'Moves the selected parts so their center sits on the 3D cursor, keeping their places to each other, as one undo step. In edit mode it moves the selected points, edges or faces the same way.',
  },
  'nav.orbit': {
    what: 'Turns the view around the design.',
  },
  'nav.pan': {
    what: 'Slides the view sideways.',
  },
  'nav.zoomIn': {
    what: "Zooms in: the wheel toward the pointer, a key about the view's center. An open tool's own use of the wheel comes first (Loop cut's count over an edge).",
  },
  'nav.zoomOut': {
    what: "Zooms out: the wheel from the pointer, a key from the view's center. An open tool's own use of the wheel comes first (Loop cut's count over an edge).",
  },
  'view.contextMenu': {
    what: BASE.menu.contextRow.what,
  },
  // Selection
  'select.click': {
    what: 'Selects the part under the cursor.',
  },
  'select.add': {
    way: 'Shift+{key:select.click}',
    what: 'Adds the part to the selection, or takes it out.',
  },
  'select.behind': {
    way: '{key:select.click} again in the same place',
    what: 'Selects the part behind the one selected.',
  },
  'select.hover': {
    way: 'Hover',
    what: 'Names the part under the cursor.',
  },
  'select.all': {
    what: 'Selects everything: every part, or in edit mode every point, edge or face.',
  },
  'select.none': {
    what: 'Clears the selection.',
  },
  'select.invert': {
    what: 'Selects what was not selected, and clears what was.',
  },
  'select.drag': {
    way: '{drag:select.click} from empty space',
    what: 'Draws a box: what is inside it and in sight replaces the selection. Shift adds, Ctrl takes away. In edit mode it selects points, edges or faces the same way.',
  },
  'select.tweak': {
    way: '{drag:select.click} a part, or selected points, edges or faces',
    what: 'With the Select tool, selects the part and moves it. With Move, Rotate or Scale, a drag on the selection moves it, turns it or resizes it evenly, and a drag from anything else draws a box. Pictures move the same way, and so do points, edges and faces in edit mode. Letting go keeps the change.',
  },
  'select.box': {
    what: 'Draws a box with the next drag: what is inside it and in sight is added to the selection. With Shift held, or with the middle button, it is taken out instead.',
  },
  'select.boxRemove': {
    what: 'Draws a box with the next drag: what is inside it and in sight is taken out of the selection.',
  },
  'select.linked': {
    what: 'Selects the parts that share a material with the active part.',
  },
  // Edit mode
  'mode.toggle': {
    what: 'Switches between object mode and edit mode for the selected part.',
  },
  'select.points': {
    what: 'Selects points.',
  },
  'select.edges': {
    what: 'Selects edges.',
  },
  'select.faces': {
    what: 'Selects faces.',
  },
  'select.loop': {
    what: 'Selects the loop through the edge nearest the pointer.',
  },
  'select.loopAdd': {
    what: 'Adds the loop through the edge nearest the pointer to the selection.',
  },
  'select.similar': {
    what: 'Selects faces like the selected ones, by paint, material or every setting.',
  },
  'mesh.merge': {
    way: `${BASE.menu.mesh} › ${BASE.menu.meshMerge}`,
    what: 'Merges the selected points: at their center, at the first or last selected, each joined group at its own center, or those closer than a length.',
  },
  'mesh.delete': {
    way: `${BASE.menu.mesh} › ${BASE.menu.meshDelete}`,
    what: "Opens the Delete menu: Points, Edges and Faces delete the faces using what is selected, moving nothing; then come the dissolves and Collapse. Blender's Only Edges & Faces and Only Faces are left out: a ship's mesh has no loose points or edges, so they would do what Edges and Faces do.",
  },
  'mesh.hide': {
    way: `${BASE.menu.mesh} › ${BASE.menu.showHide} › ${BASE.menu.hideSelected}`,
    what: "Hides the selected points, edges or faces, as one undo step: a point or edge hides every face using it. Hidden faces can't be selected; object mode and the game still show them. Kept with the design in its file.",
  },
  'mesh.hideUnpicked': {
    way: `${BASE.menu.mesh} › ${BASE.menu.showHide} › ${BASE.menu.hideUnselected}`,
    what: 'Hides the faces the unselected elements use, as one undo step. In faces mode that is every face but the selected ones; with points or edges selected, the faces round them stay shown.',
  },
  'mesh.showHidden': {
    way: `${BASE.menu.mesh} › ${BASE.menu.showHide} › ${BASE.menu.showHidden}`,
    what: "Shows the part's hidden faces again and selects them, as one undo step.",
  },
  'mesh.dissolve': {
    way: `${BASE.menu.mesh} › ${BASE.menu.meshDissolve}, or Dissolve in the Delete menu`,
    what: 'Dissolves the selected points, edges or faces: the faces round them join, keeping their outline.',
  },
  // Drafts for the owner's text pass.
  'mesh.joinFaces': {
    way: `${BASE.menu.mesh} › ${BASE.menu.joinFaces}`,
    what: 'Makes the selected faces one face, which you then select, push, cut and paint as one. They have to touch, lie flat together and have the same paint, texture and settings. The shape does not change. One undo step.',
  },
  'mesh.joinFlat': {
    way: `${BASE.menu.mesh} › ${BASE.menu.joinFlatFaces}`,
    what: 'Makes one face of every flat area with one look on the part you are editing. Nothing has to be selected, and the shape does not change. One undo step.',
  },
  'object.joinFlat': {
    way: `${BASE.menu.object} › ${BASE.menu.joinFlatFaces}`,
    what: 'Makes one face of every flat area with one look on each selected Hull and Mesh part. The shapes do not change. One undo step.',
  },
  'mesh.showTriangles': {
    way: `${BASE.menu.mesh} › ${BASE.actions['mesh.showTriangles']}, or Options in the view's header`,
    what: 'Draws the lines inside faces, which edit mode hides, or hides them again. They cannot be selected, and the shape does not change.',
  },
  'mesh.shadeSmooth': {
    way: `${BASE.menu.mesh} › ${BASE.menu.shading} › ${BASE.actions['mesh.shadeSmooth']}`,
    what: 'Lights the selected faces as one smooth surface. Edges to faces you did not select keep their look, and so do edges you marked sharp between smooth faces. The shape does not change. One undo step.',
  },
  'mesh.shadeFlat': {
    way: `${BASE.menu.mesh} › ${BASE.menu.shading} › ${BASE.actions['mesh.shadeFlat']}`,
    what: 'Lights each selected face by itself, with a clear edge all around it. The shape does not change. One undo step.',
  },
  'mesh.markSharp': {
    way: `${BASE.menu.mesh} › ${BASE.menu.shading} › ${BASE.actions['mesh.markSharp']}`,
    what: 'Makes the selected edges look sharp, however little they bend, and later edits keep them sharp. Select a whole line of edges, up to another sharp edge or an open one, or all the way round. An edge inside a flat surface can\'t keep a mark: sharp and smooth look the same there, so bend it first.',
  },
  'mesh.clearSharp': {
    way: `${BASE.menu.mesh} › ${BASE.menu.shading} › ${BASE.actions['mesh.clearSharp']}`,
    what: 'Makes the light run smoothly over the selected edges, however far they bend, and later edits keep them smooth. One undo step.',
  },
  // ---- W: Mesh › Lines and Areas, and the group Shape in the column
  'body.runsOn': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.runsOn']}`,
    what: 'Lets edges go through the selected points in one curve. One undo step.',
  },
  'body.corner': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.corner']}`,
    what: 'Ends the edges at the selected points, so that the shape can break there. One undo step.',
  },
  'body.straight': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.straight']}`,
    what: 'Makes the selected edges straight. One undo step.',
  },
  'body.curved': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.curved']}`,
    what: 'Curves the selected edges through their points, in the direction of the edges they go on into. An edge that has nothing to go on into stays straight. One undo step.',
  },
  'body.soft': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.soft']}`,
    what: 'Lets the faces on both sides of the selected edges run into each other, with no crease to be seen. One undo step.',
  },
  'body.hard': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.hard']}`,
    what: 'Makes the selected edges sharp, straight or curved. One undo step.',
  },
  'body.flat': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.flat']}`,
    what: 'Levels the selected faces: their points move onto one plane, and edges that bulge out of it get straight. One undo step.',
  },
  'body.oneWay': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.model.body.card.oneWayMenu}`,
    what: 'Bends the selected faces one way and keeps them straight the other, like the side of a barrel. It asks which way is to be straight, and the column has a button for each. One undo step.',
  },
  'body.smooth': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.smooth']}`,
    what: 'Curves the edges of the selected faces and softens those between them. The border of the selection stays as hard or soft as it is. One undo step.',
  },
  'body.turnDiagonal': {
    way: `${BASE.menu.mesh} › ${BASE.menu.bodyShape} › ${BASE.actions['body.turnDiagonal']}`,
    what: 'Parts the selected faces of two triangles along their other diagonal. One undo step.',
  },
  'mesh.separate': {
    way: `${BASE.menu.mesh} › ${BASE.menu.meshSeparate}`,
    what: `Opens the Separate menu. ${BASE.separate.selection} moves the faces the selection covers whole to a new part; ${BASE.separate.loose} splits the part into one part for each loose piece. One undo step.`,
  },
  'mesh.extrude': {
    way: `${BASE.menu.mesh} › ${BASE.menu.meshExtrude}`,
    what: 'Extrudes the selected faces or edges (in points mode, the edges between selected points): they follow the pointer until a click puts them down, and the axis keys, typed values and Ctrl snapping work as for a move. Faces go straight out, with new sides behind them. {key:transform.cancel} or a right click extrudes nothing. One undo step.',
  },
  'select.more': {
    way: `${BASE.menu.mesh} › ${BASE.menu.selectMore}`,
    what: 'Grows the selection by one ring, as Blender does with Face Step on: points and edges grow to everything on the faces around them, faces to the faces that share a point. Hidden faces are left out. Not an undo step.',
  },
  'select.less': {
    way: `${BASE.menu.mesh} › ${BASE.menu.selectLess}`,
    what: 'Shrinks the selection by one ring: takes away a selected element when a face around it has something not selected. The edge of an open part takes nothing by itself, and hidden faces count as neither a neighbor nor a hole. Not an undo step.',
  },
  'tool.loopCut': {
    way: hullToolWay('loopCut'),
    what: 'Opens Loop cut: hover an edge to see the loop and turn the wheel for more loops. A click chooses the loop, and Apply cuts it. A drag along the edge slides one loop and cuts it where you let go.',
  },
  'tool.pushPull': {
    way: hullToolWay('pushPull'),
    what: 'Opens Push-pull on the selected faces: drag the arrow to pull them straight out or push them in, and let go to keep it. The arrow is there without the tool, too. One undo step, which the options still change until you do something else.',
  },
  'tool.inset': {
    way: hullToolWay('inset'),
    what: 'Opens Inset on the selected faces: drag the white dot inward to widen the border, and let go to keep it. One undo step, which the options still change until you do something else.',
  },
  'tool.bevel': {
    way: hullToolWay('bevelEdges'),
    what: 'Opens Bevel on the selected edges: drag the white dot away from the edge to widen the bevel, and let go to keep it. One undo step, which the options still change until you do something else.',
  },
  // Detail tools. Drafts for the owner's text pass.
  'mesh.slide': {
    way: `${BASE.menu.mesh} › ${BASE.actions['mesh.slide']}`,
    what: 'Slides the selected points along an edge, or the selected edges along the faces beside them. The texture stays in place. {key:slide.even} keeps the shape of the edges beside it, {key:slide.flip} takes the other side for that, and {key:slide.clamp} lets the points go past the ends. A typed number is the share of the way; Ctrl moves in tenths.',
  },
  'slide.start': {
    what: 'While a move of points or edges runs, slides them along the edges and faces beside them instead. Pressed again, it moves them freely.',
  },
  'slide.even': {
    what: 'During a slide, keeps every point as far from the end of its way as the first one, so the edges take the shape of those they slide toward. Pressed again, each point goes the same share of its own way.',
  },
  'slide.flip': {
    what: 'During a slide, keeps every point as far from the end on the other side as the first one, so the edges take the shape of those over there. Pressed again, it goes back to the first side.',
  },
  'slide.clamp': {
    what: 'During a slide, lets the points go past the ends of their way, or stops them there again.',
  },
  'proportional.toggle': {
    way: 'Proportional in the header',
    what: 'While on, points near the selected ones follow a move, a turn or a resize, less the farther away they are. The circle shows how far it reaches; turn the wheel to change that.',
  },
  'proportional.connected': {
    way: `${BASE.proportional.connected} in the header's Proportional menu`,
    what: 'Measures the distance over the surface, so points close by on another piece stay where they are.',
  },
  'proportional.menu': {
    what: 'Opens the falloff menu: how the change fades with the distance.',
  },
  ...falloffRows({
    smooth: 'Fades gently at both ends, for a soft bump.',
    sphere: 'Fades like the side of a ball: full and round, with a steep edge.',
    root: 'Stays strong for most of the way, with a sharp point in the middle.',
    sharp: 'Fades fast, for a thin spike.',
    linear: 'Fades evenly, for a cone.',
    constant: 'Moves everything in reach by the same amount.',
  }),
  'transform.reachUp': {
    way: 'Wheel during the move',
    what: 'Makes proportional editing reach farther.',
  },
  'transform.reachDown': {
    way: 'Wheel during the move',
    what: 'Makes proportional editing reach less far.',
  },
  'tool.knife': {
    way: hullToolWay('knifeCut'),
    what: 'Opens the Knife: click points, edges or faces to draw lines over the part, then {key:knife.cut} cuts them in. Lines take to the directions of the edges and to square corners, and a length and an angle can be typed. Drag a point you placed to move it. Shift takes the middle of an edge, Ctrl stops snapping, {key:edit.undo} takes back a click, a click on the first point closes the outline, and {key:tool.cancel} or a right click leaves the part as it was.',
  },
  'knife.cut': {
    way: 'Apply in the options',
    what: 'Cuts the lines you drew into the part. One undo step.',
  },
  'knife.axisX': {
    what: 'Holds the next line of the knife to the x axis. Pressed again, it lets go.',
  },
  'knife.axisY': {
    what: 'Holds the next line of the knife to the y axis. Pressed again, it lets go.',
  },
  'knife.axisZ': {
    what: 'Holds the next line of the knife to the z axis. Pressed again, it lets go.',
  },
  'mesh.correctUvs': {
    way: 'Options in the header, then Correct UVs',
    what: 'While on, {key:transform.move}, {key:transform.rotate} and {key:transform.scale} slide the points over the texture instead of stretching it with them.',
  },
  // Transform
  'transform.move': {
    what: 'Moves the selected parts, or in edit mode the selected points, edges or faces.',
  },
  'transform.rotate': {
    what: 'Turns the selected parts, or in edit mode the selected points, edges or faces.',
  },
  'transform.scale': {
    what: 'Resizes the selected parts, or in edit mode the selected points, edges or faces.',
  },
  // The header's Pivot choice: view state, kept per window and never saved.
  'pivot.median': {
    way: 'Pivot in the header over the view',
    what: 'Turns and resizes about the center of the selection, or in edit mode the mean of the selected points.',
  },
  'pivot.individual': {
    way: 'Pivot in the header over the view',
    what: 'Turns and resizes each selected part about its own center, or in edit mode each group of touching selected faces about its own center.',
  },
  'pivot.cursor': {
    way: 'Pivot in the header over the view',
    what: 'Turns and resizes about the 3D cursor. Deform and Array start their center there too.',
  },
  'pivot.active': {
    way: 'Pivot in the header over the view',
    what: 'Turns and resizes about the active part, or in edit mode the active point, edge or face.',
  },
  // Snapping. Drafts for the owner's text pass.
  'snapping.toggle': {
    way: 'Snap in the header',
    what: 'Turns snapping on or off for moves. While a move runs, holding Ctrl does the opposite.',
  },
  'snapping.grid': {
    way: SNAP_WAY,
    what: 'Moves go in steps. The snap step is set in Preferences, under Grid and snap.',
  },
  'snapping.point': {
    way: SNAP_WAY,
    what: 'Moves stop at the points of other parts, and at those of the same part that are not moving.',
  },
  'snapping.edge': {
    way: SNAP_WAY,
    what: 'Moves stop at edges.',
  },
  'snapping.face': {
    way: SNAP_WAY,
    what: 'Moves stop on the face under the pointer.',
  },
  'snapping.closest': {
    way: SNAP_WAY,
    what: 'Puts the point of the selection nearest the target on it.',
  },
  'snapping.pivot': {
    way: SNAP_WAY,
    what: 'Puts the pivot on the target.',
  },
  // The header's Orientation choice: view state, kept per window and never saved.
  'orientation.global': {
    way: 'Orientation in the header over the view',
    what: "X, Y and Z are the world's axes. Pressed twice, an axis key switches to Local, or in edit mode to Normal.",
  },
  'orientation.local': {
    way: 'Orientation in the header over the view',
    what: "X, Y and Z follow a linked copy's own axes as it was turned; any other part's are the world's.",
  },
  'orientation.normal': {
    way: 'Orientation in the header over the view',
    what: 'In edit mode Z points out of the selected faces; on parts it works as Local.',
  },
  'transform.axisX': {
    what: 'Keeps the move, turn or resize to the x axis of the header\'s orientation; pressed again, to the other orientation\'s; a third time, it frees it.',
  },
  'transform.axisY': {
    what: 'Keeps the move, turn or resize to the y axis of the header\'s orientation; pressed again, to the other orientation\'s; a third time, it frees it.',
  },
  'transform.axisZ': {
    what: 'Keeps the move, turn or resize to the z axis of the header\'s orientation; pressed again, to the other orientation\'s; a third time, it frees it.',
  },
  'transform.planeX': {
    what: 'Keeps the move or resize off the x axis, to the other two, in the header\'s orientation; pressed again, in the other orientation; a third time, it frees it.',
  },
  'transform.planeY': {
    what: 'Keeps the move or resize off the y axis, to the other two, in the header\'s orientation; pressed again, in the other orientation; a third time, it frees it.',
  },
  'transform.planeZ': {
    what: 'Keeps the move or resize off the z axis, to the other two, in the header\'s orientation; pressed again, in the other orientation; a third time, it frees it.',
  },
  'transform.typed': {
    way: 'Digits, -, . and Backspace',
    what: 'Types an exact amount.',
  },
  'transform.snap': {
    way: 'Hold Ctrl',
    what: 'Snaps to steps while held: a move by the snap step and a turn by 15 degrees. The snap step is set in Preferences, under Grid and snap.',
  },
  'transform.fine': {
    way: 'Hold Shift',
    what: 'Gives fine steps: while it is held, the pointer counts a tenth of its travel. Letting go keeps the amount reached.',
  },
  'transform.confirm': {
    way: 'Left click',
    what: 'Keeps the change.',
  },
  'transform.cancel': {
    way: 'Right click',
    what: 'Puts the parts, or the points, back where they were.',
  },
  'tool.select': {
    way: BASE.tools.select,
    what: `Shows no handles. ${BASE.tools.drag.select}`,
  },
  'tool.move': {
    way: BASE.tools.move,
    what: `Shows arrows that move the selected parts, or in edit mode the selected points, edges or faces, along an axis. ${BASE.tools.drag.move}`,
  },
  'tool.rotate': {
    way: BASE.tools.rotate,
    what: `Shows rings that turn the selected parts, or in edit mode the selected points, edges or faces, about an axis. ${BASE.tools.drag.rotate}`,
  },
  'tool.scale': {
    way: BASE.tools.scale,
    what: `Shows boxes to resize the selected parts, or in edit mode the selected points, edges or faces, along an axis, with a white circle around them to resize them evenly. Hold Shift as you press a box to resize along the other two axes. {key:transform.scale} resizes evenly too. ${BASE.tools.drag.scale}`,
  },
  'tool.menu': {
    what: 'Opens the tool menu at the pointer: {key:tool.select} Select, {key:tool.move} Move, {key:tool.rotate} Rotate, {key:tool.scale} Scale, {key:tool.measure} Measure, Annotate, Eraser, {key:tool.loft} Loft.',
  },
  'transform.handle': {
    way: '{drag:select.click} a handle',
    what: 'Moves, turns or resizes along that axis; the release keeps the change. The scale tool\'s white circle resizes evenly. Shift held as you press a box resizes the other two axes; Shift held during the drag gives fine steps.',
  },
  'tool.measure': {
    way: 'Measure on the tool shelf',
    what: 'Drag, or click two points, to measure the distance between them. Over empty space a point lands on the ground. Hold Ctrl to snap to points, edges, image corners or the ground grid, whose size is set in Preferences, under Grid and snap.',
  },
  'measure.angle': {
    way: '{key:select.click} a third point',
    what: 'With the measure tool, gives the angle at the second point.',
  },
  'tool.annotate': {
    way: `${BASE.sketch.tool} on the tool shelf`,
    what: 'Drag in the view to draw a stroke over the image under the pointer, or on a plane facing you through the middle of the view. A stroke on an image moves, turns and resizes with it. Hold Ctrl to erase the strokes you drag across. Each stroke is one undo step; the Sketches group in the right panel hides, locks and erases them.',
  },
  'tool.eraser': {
    way: `${BASE.sketch.eraser} on the tool shelf, or Ctrl+{drag:select.click} with ${BASE.sketch.tool}`,
    what: 'Takes out every sketch stroke a drag crosses, as one undo step. Locked and hidden sketches keep their strokes.',
  },
  // Help
  'help.keys': {
    what: 'Lists every key and mouse action.',
  },
  'help.connectClaude': {
    way: 'Help › Connect AI Assistant…',
    what: 'Lets Claude Code work on the design in the active tab of the window you used last, and shows the command that connects it.',
  },
  'help.about': {
    way: `${BASE.menu.help} › ${BASE.menu.about}`,
    what: "Shows Drydock's version and build, its licenses, the credits and the notices for the code it bundles.",
  },
  // Drafts for the owner's text pass: the welcome, the guide and help with bug reports.
  'help.welcome': {
    way: `${BASE.menu.help} › Welcome`,
    what: 'Shows the welcome from the first start again, in an empty window.',
  },
  'help.guide': {
    way: `${BASE.menu.help} › Getting-Started Guide`,
    what: 'Opens the getting-started guide in a window of its own.',
  },
  'help.wiki': {
    way: `${BASE.menu.help} › Guide`,
    what: 'Opens the whole guide in a window of its own, with its list of pages and a search.',
  },
  'help.buildGuide': {
    way: `${BASE.menu.help} › Building Guide`,
    what: 'Shows or hides the guide at the side: the steps for building a whole ship, from the first references to the test in the game.',
  },
  'help.claudePane': {
    way: `${BASE.menu.help} › Claude`,
    what: 'Shows or hides your own Claude Code in a pane at the bottom of the window. It goes on with its work while it is hidden.',
  },
  'help.checkUpdates': {
    way: `${BASE.menu.help} › Check for Updates…`,
    what: 'Asks whether there is a newer version of Drydock.',
  },
  'help.diagnostics': {
    way: `${BASE.menu.help} › Copy Diagnostics…`,
    what: 'Shows facts about Drydock, this computer, the open design in numbers and the last errors, for a bug report. You read them first, then copy them. Nothing is sent anywhere.',
  },
  'help.logFolder': {
    way: `${BASE.menu.help} › Open Log Folder`,
    what: 'Opens the folder of the error log, which stays on this computer.',
  },
  'app.preferences': {
    way: `${BASE.menu.edit} › ${BASE.menu.preferences}`,
    what: 'Opens the Preferences window: the keys and mouse buttons, files, Claude and units.',
  },
} satisfies Readonly<Record<ListedActionId, { readonly way?: string; readonly what: string }>>;

/** "9 strips and 2 pieces". */
const stripsAnd = (strips: number, pieces: number): string => [...(strips || !pieces ? [strips === 1 ? '1 strip' : `${strips} strips`] : []), ...(pieces ? [pieces === 1 ? '1 piece' : `${pieces} pieces`] : [])].join(' and ');
/** Layer names in a sentence: "A", "A and B", "A, B and 3 more". */
const layerList = (names: readonly string[]): string => (names.length < 2 ? names.join('') : names.length > 3 ? `${names.slice(0, 2).join(', ')} and ${names.length - 2} more` : `${names.slice(0, -1).join(', ')} and ${names.at(-1)!}`);
/** What shows a texture's other layers again when `names` can't be drawn; nothing when there are no others. */
const freesOthers = (names: readonly string[], others: boolean): string => (!others ? '' : names.length === 1 ? ` Delete or hide ${names[0]!} and the others show again.` : ' Delete or hide those layers and the others show again.');


/** Every string the app shows: BASE above, and the keymap's words. */
export const TEXT = { ...BASE, keymap: KEYMAP_TEXT } as const;

/** "1 error", "3 errors". */
function plural(n: number | string, word: string): string {
  return `${n} ${word}${Number(n) === 1 ? '' : 's'}`;
}

/** What an error code means when a file couldn't be read. */
function readReason(code: string): string {
  if (code === 'ENOENT' || code === 'ENOTDIR') return "The file isn't there any more.";
  if (code === 'EACCES' || code === 'EPERM') return "Drydock isn't allowed to read it.";
  if (code === 'EISDIR') return "That's a folder, not a file.";
  return `The system gave the error ${code || 'with no code'}.`;
}

/**
 * Why a save failed, in words: from what the save found out (`failure`: the file is read-only, the folder refuses
 * writing, another program holds the file) and else from the error code; for a code with no words here, the system's
 * own description (`said`, from its message, without the paths it names).
 */
export function saveReason(
  why: { failure?: string; code: string; folder?: string; said?: string },
  platform: string,
): string {
  const folder = why.folder ?? '';
  if (why.failure === 'read-only') return TEXT.save.readOnly;
  if (why.failure === 'folder') return platform === 'win32' ? TEXT.save.folderWindows(folder) : TEXT.save.folder(folder);
  if (why.failure === 'busy') return TEXT.save.busy;
  switch (why.code) {
    case 'EACCES':
    case 'EPERM':
      return "Drydock isn't allowed to write there.";
    case 'EBUSY':
      return TEXT.save.busy;
    case 'ENOSPC':
      return 'The disk is full.';
    case 'EROFS':
      return 'That disk is read-only.';
    case 'ENOENT':
    case 'ENOTDIR':
      return "The folder isn't there any more.";
    case 'EISDIR':
      return "That's a folder, not a file.";
    default:
      return why.said ? TEXT.save.system(why.said) : `The system gave the error ${why.code || 'with no code'}.`;
  }
}

/** What a light of a Dim room's window or seat costs, in words. */
function lightCost(parts: number, faces: number, bytes: number): string {
  const n = (x: number, one: string): string => `${Number(x).toLocaleString('en-US')} ${Number(x) === 1 ? one : `${one}s`}`;
  return `${n(parts, 'part')}, ${n(faces, 'face')} and ${n(Math.round(bytes), 'byte')} of the memory limit`;
}
