// SPDX-License-Identifier: MIT
// What the workspace hands every panel, tool and drawing of the Interior tab, and the shape a panel has. A module of the
// tab reaches another only through these: the state, the preview board, the window's own context.
import type * as THREE from 'three';
import type * as api from '@drydock-soh/core/api';
import type { DocumentHost } from '../document';
import type { WorkspaceContext } from '../workspaces';
import type { LevelSurface } from './level-surface';
import type { PreviewBoard } from './drag';
import type { HeldThing } from './hands/held';
import type { InteriorChange, InteriorState } from './state';

export type Px = readonly [number, number];
export interface Mods {
  readonly ctrl: boolean;
  readonly shift: boolean;
}

export interface InteriorDeps {
  readonly ctx: WorkspaceContext;
  readonly state: InteriorState;
  /** The open design: read it at each use, as another can be opened under a panel. */
  host(): DocumentHost;
  /** The surface of the floor shown, which rooms are drawn and land on; null with none (floor-cut.ts). */
  surface(): LevelSurface | null;
  /** The preview shown now: marks and figures listen to it (drag.ts). */
  readonly previews: PreviewBoard;
  /** The tab's own drawings over the ship: add a group once, and empty it on dispose. `ctx.view.viewport.invalidate()` draws again. */
  readonly overlay: THREE.Group;
  /** What of a room is pointed at, picked and held (hands/held.ts). */
  readonly held: HeldThing;
  /** Pulls what is picked by an amount, as one step (hands/hands.ts): the card and the right click use it. False when nothing came of it, which the status bar has said. */
  pull(to: api.PullTo): Promise<boolean>;
  /** Makes what was just pulled into something else that the pull could mean: the card's Bay, Hallway, Room. */
  instead(what: api.As): Promise<boolean>;
}

/** A panel of the tab. It updates in place (systems/dom.ts), so a half-typed name and the focus survive every update. */
export interface InteriorPanel {
  readonly element: HTMLElement;
  /** The state changed (InteriorState.onChange). A panel with nothing to show hides its element. */
  update(what: ReadonlySet<InteriorChange>): void;
  dispose(): void;
}
/** A drawing of the tab in the view, or a mark. */
export interface InteriorDrawing {
  update(what: ReadonlySet<InteriorChange>): void;
  dispose(): void;
}
