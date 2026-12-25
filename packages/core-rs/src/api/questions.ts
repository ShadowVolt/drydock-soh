// SPDX-License-Identifier: MIT
// The page's and the tools' questions, in place of reading a design's parts, faces and corners (SWITCH.md, "Questions").
//
// Each is asked with the design and companion its caller has.
import { op } from './core';
import type { DragFigures, DrawArrays, DrawnFace, FaceFinish, Figures, FiguresAsk, FinishValues, FoldsShown, KnifeShown, On, PackedTopology, PaletteRow, PartTable, PlacedRoom, ShipPage, SlideShown, SnapPoints, UvDisplayItem, UvDisplayUnit, UvUnit, WireEdges } from './ops';
import type { FollowPlan, RoomMove, RoomRef } from './types/interior';
import type { Alert, DoorButtons, EngineStreaks, GameModels, GamePicture, GameScreens, ShieldBubble, ShipState, ShownEffect } from './types/render/game';
import type { ShipLamps, ShipLook, ShipPicture } from './types/render/look';
import type { Box, Face, KnifeCut, MeshElements, UvLayer, UvSelection, Vec3 } from './types/api';

export interface Questions {
  /** The parts the view draws, in file order. */
  drawList(on: On): Uint32Array;
  /** Null for a part that draws nothing. `state`: that state's mesh, for a part that has states. */
  drawPart(on: On, part: number, state?: number | null): DrawArrays | null;
  drawFaces(faces: readonly Face[], slots: readonly number[]): DrawArrays;
  /** By drawn corner, its welded point. */
  drawnToPoint(on: On, part: number, state?: number | null): Int32Array | null;
  wireEdges(on: On, part: number, state?: number | null): WireEdges | null;
  topology(on: On, part: number, state?: number | null): PackedTopology | null;
  /** Which faces fold, and where, once `elements` leave their plane: asked when a drag starts. */
  folds(on: On, part: number, elements: MeshElements): FoldsShown | null;
  /** The rails of a slide of `elements` (points or edges), `side` being ahead: asked when it starts. Refuses as the edit does. */
  slide(on: On, part: number, elements: MeshElements, side?: Vec3 | null): SlideShown | null;
  /** By point of `topology`, how far it is from the nearest of `elements`, in feet; Infinity where nothing leads. Asked once, when a proportional move starts. */
  reach(on: On, part: number, elements: MeshElements, connected: boolean): Float64Array | null;
  /** How the knife's lines run over the surface, and where one can't go on. For the line under the pointer, ask with that one alone. */
  knife(on: On, part: number, cut: KnifeCut): KnifeShown | null;
  /** The flat surface stored face `face` lies in, as stored faces, over borders of paint and texture: the double click. */
  flatSurface(on: On, part: number, face: number): Uint32Array | null;
  partTable(on: On): PartTable;
  figures(on: On, ask: Omit<FiguresAsk, 'on'>): Figures;
  /** The corners of the part's stored faces (a state part's: of its stored state), three numbers each, triangle by triangle. */
  corners(on: On, part: number, faces?: readonly number[] | null): Float64Array;
  /** What the game's Design Properties dialog holds of a ship; the hits at `quality` (null: the design's Min Quality). Null for a building. */
  shipPage(on: On, quality?: number | null): ShipPage | null;
  finishValues(on: On, faces: readonly UvSelection[]): FinishValues;
  cornerValues(on: On, faces: readonly UvSelection[], what: 'glow' | 'intensity', at?: readonly Vec3[] | null): Float32Array;
  paletteRows(on: On): readonly PaletteRow[];
  paletteImage(on: On, slot: number): Uint8Array | null;
  uvView(on: On, faces: readonly UvSelection[], layer: UvLayer): readonly UvUnit[];
  uvDisplay(on: On, items: readonly UvDisplayItem[]): readonly (readonly UvDisplayUnit[])[];
  figuresSign(on: On): string;
  /** Which stored face each of `faces` (by number in the view's list of part `part`) is; null for one that is none. */
  drawnFaces(on: On, part: number, faces: readonly number[]): readonly (DrawnFace | null)[];
  /** Face `face` of the part's own mesh, or of state `state`'s; null when it isn't there. */
  faceRead(on: On, part: number, state: number | null, face: number): FaceFinish | null;
  /** The interior's, for every move of the pointer. The api's snapPoints, roomPlaced and planFollow give the same as plain lists. */
  snapPoints(on: On, near: Box): SnapPoints;
  roomPlaced(on: On, room: RoomRef): PlacedRoom;
  /** `start`: the state at the drag's start. `shown`: the trial the drag's own edit made of it (`op('trial.make')`). */
  dragFigures(start: On, shown: On, rooms: readonly RoomRef[]): DragFigures;
  planFollow(on: On, moves: readonly RoomMove[]): FollowPlan;
  /** What the game draws of a ship and its designer doesn't (types/render/game.ts). */
  gameModels(on: On, commandScreens?: boolean): GameModels;
  gameEffects(on: On, state: ShipState, damage: number | null, clock: { readonly step: number; readonly rand: number }): readonly ShownEffect[];
  gameShield(on: On, seconds: number): ShieldBubble | null;
  gameStreaks(on: On, state: ShipState, toward: Vec3, contrail?: Vec3 | null): EngineStreaks | null;
  gameScreens(alert: Alert | null, damage: number, seconds: number): GameScreens;
  gameButtons(on: On, at: Vec3): readonly DoorButtons[];
  gamePicture(file: string): GamePicture | null;
  /** The ship as the game lights and draws it (types/render/look.ts). */
  lookShip(on: On): ShipLook;
  /** drawPart as a ship draws the part: its own picture as in flight, a flag at its own shape, the effect of the hull. Null for a part a ship doesn't show. */
  lookPart(on: On, part: number): DrawArrays | null;
  /** By corner of lookPart's drawing, its welded point. */
  lookToPoint(on: On, part: number): Int32Array | null;
  /** The picture of a part's own that a ship shows, by its files: the document worker's to ask. */
  lookPicture(on: On, part: number): ShipPicture | null;
  /** Whether an eye there is in one of the rooms. */
  lookAboard(on: On, eye: Vec3): boolean;
  /** The ship's lamps outside, by the switches that light them. */
  lookLamps(on: On): ShipLamps;
}

export const questions: Questions = {
  drawList: (on) => op('draw.list', { on }),
  drawPart: (on, part, state = null) => op('draw.part', { on, part, state }),
  drawFaces: (faces, slots) => op('draw.faces', { faces, slots }),
  drawnToPoint: (on, part, state = null) => op('draw.toPoint', { on, part, state }),
  wireEdges: (on, part, state = null) => op('draw.wire', { on, part, state }),
  topology: (on, part, state = null) => op('draw.topology', { on, part, state }),
  folds: (on, part, elements) => op('draw.folds', { on, part, elements }),
  slide: (on, part, elements, side = null) => op('draw.slide', { on, part, elements, side }),
  reach: (on, part, elements, connected) => op('draw.reach', { on, part, elements, connected }),
  knife: (on, part, cut) => op('draw.knife', { on, part, cut }),
  flatSurface: (on, part, face) => op('draw.flatSurface', { on, part, face }),
  partTable: (on) => op('ask.partTable', { on }),
  figures: (on, ask) => op('ask.figures', { ...ask, on }),
  corners: (on, part, faces = null) => op('ask.corners', { on, part, faces }),
  shipPage: (on, quality = null) => op('ship.page', { on, quality }),
  finishValues: (on, faces) => op('surface.finishValues', { on, faces }),
  cornerValues: (on, faces, what, at = null) => op('surface.cornerValues', { on, faces, what, at }),
  paletteRows: (on) => op('surface.paletteRows', { on }),
  paletteImage: (on, slot) => op('surface.paletteImage', { on, slot }),
  uvView: (on, faces, layer) => op('surface.uvView', { on, faces, layer }),
  uvDisplay: (on, items) => op('surface.uvDisplay', { on, items }),
  figuresSign: (on) => op('surface.figuresSign', { on }),
  drawnFaces: (on, part, faces) => op('surface.drawnFaces', { on, part, faces }),
  faceRead: (on, part, state, face) => op('surface.faceRead', { on, part, state, face }),
  snapPoints: (on, near) => op('interior.snapPoints', { on, near }),
  roomPlaced: (on, room) => op('interior.roomPlaced', { on, room }),
  dragFigures: (start, shown, rooms) => op('interior.dragFigures', { start, shown, rooms }),
  planFollow: (on, moves) => op('interior.planFollow', { on, moves }),
  gameModels: (on, commandScreens = false) => op('game.models', { on, commandScreens }),
  gameEffects: (on, state, damage, { step, rand }) => op('game.effects', { on, state, damage, step, rand }),
  gameShield: (on, seconds) => op('game.shield', { on, seconds }),
  gameStreaks: (on, state, toward, contrail = null) => op('game.streaks', { on, state, toward, contrail }),
  gameScreens: (alert, damage, seconds) => op('game.screens', { alert, damage, seconds }),
  gameButtons: (on, at) => op('game.buttons', { on, at }),
  gamePicture: (file) => op('game.picture', { file }),
  lookShip: (on) => op('look.ship', { on }),
  lookPart: (on, part) => op('look.part', { on, part }),
  lookToPoint: (on, part) => op('look.toPoint', { on, part }),
  lookPicture: (on, part) => op('look.picture', { on, part }),
  lookAboard: (on, eye) => op('look.aboard', { on, eye }),
  lookLamps: (on) => op('look.lamps', { on }),
};
