// SPDX-License-Identifier: MIT
// Every colour the renderer code draws with, as numbers for three.js: the 3D view's background, grid and axes, the
// outlines, the problem markers and the edit-mode colours. The values are the look brief's; where one is also a page token in index.html's :root, the theme test
// holds the two to the same value. No other renderer file names a colour (test/theme.test.ts).

export const VIEW_COLOURS = {
  /** The view's vertical gradient, top and bottom (§2.4). */
  backgroundTop: 0x3d4046,
  backgroundBottom: 0x2b2d31,
  /** Ground grid lines, every 1 m, and every 10 m; drawn at VIEW_ALPHA's grid and gridMajor. */
  grid: 0xffffff,
  gridMajor: 0xffffff,
  /** X, Y and Z: the ground's axis lines and the handles. */
  axisX: 0xe8545c,
  axisY: 0x7fbf3f,
  axisZ: 0x4f8fe8,
  /** The corner gizmo's letters: each axis color lightened (look A), and its small center dot's light gray. */
  axisXLight: 0xf2a1a5,
  axisYLight: 0xb9dc95,
  axisZLight: 0x9ec1f2,
  /** The axis-lock lines: each axis color brightened, so a line on the ground's own axis line still reads. */
  lockX: 0xff8087,
  lockY: 0xa8ff5a,
  lockZ: 0x73b2ff,
  gizmoDot: 0xc8ccd2,
  /** A face with no image in its slot (1a's grey, the brief's --text-dim). */
  part: 0x9aa0a6,
  /** The selection outline and the active part's (--accent, --accent-strong). */
  outline: 0xf0a030,
  outlineActive: 0xffd27a,
  /** The dashed outline of the parts Claude just changed (--claude). */
  claude: 0xa98bf5,
  /** The problem markers (--problem). */
  marker: 0xff5c5c,
  /** Edit mode: points and edges, selected, active (--bg-field, --accent, --accent-strong). */
  point: 0x1d1f22,
  pointSelected: 0xf0a030,
  pointActive: 0xffd27a,
  /** The fill over a selected face, in --accent at this alpha. */
  faceSelectedAlpha: 0.2,
  /** A reference plane's frame, and when it is selected (--line-strong, --accent). */
  referenceFrame: 0x575b62,
  referenceFrameSelected: 0xf0a030,
  /** A tool preview's new edges, at VIEW_ALPHA.preview (--accent). */
  preview: 0xf0a030,
  /** The measure line: the brief names no colour, and amber is for selection only, so it takes --text-strong. */
  measure: 0xf4f5f7,
  /** The 3D cursor's ring and ticks: the measure line's white (--text-strong), with a dark edge (--bg-field) so it reads on a light hull. */
  cursor: 0xf4f5f7,
  cursorEdge: 0x1d1f22,
  /** Face orientation's back faces (--problem): the side the game culls, so a face built inside out shows red. */
  backFace: 0xff5c5c,
  /** Sketch strokes (the Annotate tool): the brief names no colour, so --ok's green, which reads apart from the amber pick, the red markers and the white measure line. */
  sketch: 0x5cc469,
  /** A door's collision box, the game's blocking outline (door builder plan): an orange apart from the amber pick. */
  doorBlock: 0xe8a05c,
  /** The voids and walk paths tied to a door (the door marks): a teal apart from the door's orange, the amber pick and the green sketch. */
  doorHelper: 0x6fc3c9,
  /**
   * The UV editor (Surface B Task 4): its background (--bg-app), a tile with no texture (--line-strong), the sheet round
   * a piece dimmed to --bg-tooltip, inner edges (--text-dim), island edges and the hovered island in 3D (--accent),
   * the hovered island in the editor (white), and picked (--accent-strong) and pinned (--problem, render_u_v's pin red)
   * corners and edges.
   */
  uvBackground: 0x222428,
  uvNoTexture: 0x575b62,
  uvDim: 0x17181b,
  /** The thin outline round the image itself (UV 0 to 1) while Repeat shows its copies. */
  uvImageOutline: 0xc8ccd2,
  uvFaceEdge: 0x9aa0a6,
  uvIslandEdge: 0xf0a030,
  uvHovered: 0xffffff,
  /** The dark edge round the hovered island's outline in the 3D view, so white shows on the hull's light gray. */
  uvHoveredCasing: 0x14161a,
  uvCornerPicked: 0xffd27a,
  uvCornerPinned: 0xff5c5c,
  /**
   * The view's UV displays (Surface B Task 5): Density's under, near and over the texels per foot Auto aims at (blue,
   * green, red, the heat-map convention), a face without a density in --line-strong; Stretch from none (white) to
   * drawn out (--problem); the Checker's two squares.
   */
  uvDensityUnder: 0x3d7bff,
  uvDensityNear: 0x3ccf5a,
  uvDensityOver: 0xff4d4d,
  uvStretchNone: 0xffffff,
  uvStretchMost: 0xff5c5c,
  uvCheckerLight: 0xd8dadd,
  uvCheckerDark: 0x5a5e66,
  /** The grid on the Interior's shown floor, a cool gray-blue apart from the amber pick. */
  floorGrid: 0x9ec1f2,
  /** One texture alone in the view (view/only-texture.ts): the clear glass the rest of the ship turns to, what the faces that aren't lit are dimmed toward, and the outline of the lit ones: white, as amber is the pick's. */
  glass: 0xa8bdd6,
  dimFloor: 0x0d0e10,
  litEdge: 0xffffff,
  /** A drawing beside the view (drawing/): what is drawn, words and the plate under them. Pointing at something is white, a pick amber. */
  sheet: {
    hull: 0x7fa7d6, light: 0xffffff, room: 0xd2d8e0, wall: 0xc4cad1, gap: 0x25282c, wayIn: 0x8fd0a0,
    middle: 0xe8555c, bow: 0x7fbf4d, picked: 0xf0a030, pickedText: 0xffd27a, plate: 0x17181b, text: 0xeef1f4, dim: 0x9aa1a9,
  },
  /** The look Form (view/form-look.ts): the one gray of every face at full light, and the line where the surface bends. */
  formGray: 0xa8adb5,
  formLine: 0x14171a,
  /** A face in the one flat color of a new shape or form, at full light: the core's own (build/fresh_look.rs PLAIN_GRAY). */
  flatPart: 0xa8a8a8,
  /** White light, and the colour a textured face is multiplied by: untinted. Not brief colours. */
  light: 0xffffff,
  textureTint: 0xffffff,
  /** The black a sky picture is cleared to, and the ink a new panel line starts with. */
  black: 0x000000,
  /** The knife's clicked points and where its line stops. */
  knifeClicked: 0xffd24a,
  knifeStop: 0xff4d4d,
  /** A mark being placed where it fits. */
  markFits: 0x6cc24a,
  /** The turret sweep map's clear and held cells (--bg-hover, --warning). */
  sweepClear: 0x3a3d43,
  warning: 0xe8c84a,
  /** The parts only the game reads, a color a kind (view/game-parts.ts): apart from the pick's amber, the markers' red, the sketches' green and Claude's violet. */
  game: { walked: 0x5fb8e8, path: 0xf2e36b, barrier: 0xe07a9a, hullVoid: 0x6fc3c9, switch: 0xe8a05c, seat: 0xcfd3da, clearHull: 0x9fb4d8, volume: 0xa9b87a },
} as const;

/** Color `hex` as CSS writes it. */
export function css(hex: number): string {
  return `#${hex.toString(16).padStart(6, '0')}`;
}

/** Color `hex` as three numbers of a shader, 0 to 1. */
export function channels(hex: number): string {
  return [16, 8, 0].map((s) => (((hex >> s) & 255) / 255).toFixed(4)).join(', ');
}

/** How strongly the view's thin overlays draw (§2.4, §2.2). */
export const VIEW_ALPHA = {
  grid: 0.06,
  gridMajor: 0.12,
  axisLine: 0.6,
  preview: 0.7,
  /** X-Ray's faces: see-through, so the parts behind show and can be picked. */
  xray: 0.35,
  /** The look Form's lines. */
  formLine: 0.6,
  /** The glass round one texture alone: where a face looks at the eye, and how much more where it turns away. */
  glass: 0.04,
  glassEdge: 0.38,
  /** The outline of the lit faces, the same where something stands before it, and what is left of either on a face turned away. */
  litEdge: 0.92,
  litEdgeBehind: 0.26,
  litEdgeAway: 0.3,
} as const;

/** The world axes' colours in X, Y, Z order. */
export const AXIS_COLOURS = [VIEW_COLOURS.axisX, VIEW_COLOURS.axisY, VIEW_COLOURS.axisZ] as const;
/** The axis-lock lines' colors (lockX, lockY, lockZ). */
export const LOCK_COLOURS = [VIEW_COLOURS.lockX, VIEW_COLOURS.lockY, VIEW_COLOURS.lockZ] as const;

/** Claude's outline dashes: 4 px drawn, 3 px gap (§2.3). */
export const CLAUDE_DASH_PX = { dash: 4, gap: 3 } as const;
