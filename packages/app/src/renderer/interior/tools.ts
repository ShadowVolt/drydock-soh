// SPDX-License-Identifier: MIT
// The tools of the Interior tab: each waits for clicks or drags in the view and shows its choices in the page's tool slot
// (frame/tool-slot.ts), so one tool is open at a time over all tabs. Which one is in the state; this file makes it when the state says so
// and drops it when it changes, or when the slot gives way to another tool. A tool
// sends its edit through room-edits.ts, or an EditDrag, and stays open for the next one; Esc closes it.
import { ArrangeTool, WallTool } from './arrange-tool';
import type { SlotTool } from '../frame/tool-slot';
import { el } from '../systems/dom';
import type { InteriorChange, ToolId } from './state';
import type { InteriorDeps, Mods, Px } from './deps';
import type { GripSource } from './drag';
import { CorridorTool } from './corridor-tool';
import { EntranceTool } from './entrance-tool';
import { firingTool } from './firing-tool';
import { LiftTool } from './lift-tool';
import { LinkTool } from './link-tool';
import { isModPlaceToolRequested, ModPlaceTool } from './mod-place-tool';
import { OutlineTool } from './outline-tool';
import { PiecesTool } from './pieces-tool';
import { PlaceTool } from './place-tool';
import { platformTool } from './platform-tool';
import { RouteTool } from './route-panel';
import { ShapeTool } from './shape-tool';
import { ShipInRoom } from './ship-in-room';
import { SplitTool } from './split-tool';
import { StepsTool } from './steps-tool';
import { Undone, type Drawing } from './undone';
import { AttachTool } from './things/attach-tool';
import { HangTool } from './things/hang-tool';
import { WorkplaceTool } from './workplace-tool';

export interface InteriorTool {
  /** Its choices, shown over the panels while it is open; null for none. */
  readonly panel: HTMLElement | null;
  /** What it waits for now, for the status bar as it opens. */
  prompt(): string;
  hover?(px: Px): void;
  /** What the label at the resting pointer says: the thing there that the tool goes by. */
  name?(px: Px): string | null;
  /** The pointer left the view: nothing follows it until it is back. */
  left?(): void;
  /** A right click, or the first Esc: the stretch that follows the pointer is let go (line-end.ts). False when none does. */
  letGo?(): boolean;
  /** Whether something follows the pointer that a click would put down: a right click leaves the tool then. */
  follows?(): boolean;
  /** Whether what is drawn so far could be made as it stands: a right click keeps it, and only stops following. */
  whole?(): boolean;
  /** Esc on a line let go: all of it is thrown away. False when there is none. */
  drop?(): boolean;
  /** A click in the view: true when it took it. */
  click?(px: Px, mods: Mods): boolean;
  wheel?(px: Px, dy: number): boolean;
  /** What it lets a press drag: an outline's corners, the ghost ship. */
  readonly grips?: GripSource;
  /** Enter, Backspace and typed numbers while no drag runs: true when taken. */
  key?(e: KeyboardEvent): boolean;
  /** Esc, with no line to let go or throw away: takes back the last thing (a closed outline's end) and says true, or false to close. */
  back?(): boolean;
  /** Ctrl+Z: what taking back the newest thing of its own does (a corner, a drag); null when it has none, and the step before is undone. */
  undo?(): (() => void) | null;
  /** What is drawn now, for Ctrl+Shift+Z to put back after an undo. Tools drawn by corners or stops have it. */
  sketch?(): Drawing;
  /** Its clicks pick parts now, as with no tool, so a drag draws a box round them. With any other a drag moves the view. */
  picks?(): boolean;
  /** The state changed, the design included: what it drew from the design before is worked out again. */
  update?(what: ReadonlySet<InteriorChange>): void;
  dispose(): void;
}

/** How each tool is made. */
export const TOOLS: Readonly<Record<ToolId, (d: InteriorDeps) => InteriorTool>> = {
  block: (d) => new PlaceTool(d),
  outline: (d) => new OutlineTool(d, 'room'),
  walkedSpace: (d) => new OutlineTool(d, 'walked'),
  roomPieces: (d) => new PiecesTool(d),
  gravityCurve: (d) => new OutlineTool(d, 'gravity'),
  useShape: (d) => new ShapeTool(d),
  markEntrance: (d) => new EntranceTool(d),
  door: (d) => new LinkTool(d, 'door'),
  opening: (d) => new LinkTool(d, 'opening'),
  window: (d) => new LinkTool(d, 'window'),
  corridor: (d) => new CorridorTool(d),
  steps: (d) => new StepsTool(d),
  lift: (d) => new LiftTool(d),
  splitRoom: (d) => new SplitTool(d),
  tryShip: (d) => new ShipInRoom(d),
  attach: (d) => new AttachTool(d),
  route: (d) => new RouteTool(d),
  putOnWall: (d) => new WallTool(d),
  arrange: (d) => new ArrangeTool(d, d.state.toolWith.arrange ?? 'row'),
  workplace: (d) => new WorkplaceTool(d),
  thing: (d) => (isModPlaceToolRequested(d) ? new ModPlaceTool(d) : new HangTool(d)),
  platform: (d) => platformTool(d),
  firingPoint: (d) => firingTool(d),
};

/** The open tool, following the state; its choices stand in the page's slot. */
export class ToolBox {
  private open: { readonly id: ToolId; readonly tool: InteriorTool; readonly held: SlotTool } | null = null;
  private readonly undone = new Undone();

  constructor(private readonly d: InteriorDeps) {}

  get current(): InteriorTool | null {
    return this.open?.tool ?? null;
  }

  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('tool')) this.follow();
    else this.open?.tool.update?.(what);
  }

  /** A right click: what follows the pointer goes, and the tool with it, or with something drawn worth keeping the pointer alone. False: it is the menu's. */
  rightClick(): boolean {
    const tool = this.current;
    if (!tool?.follows?.()) return false;
    if (!(tool.whole?.() && tool.letGo?.())) this.drop();
    return true;
  }
  /** What Ctrl+Z takes back in the open tool; null for nothing of its own. */
  undo(): (() => void) | null {
    const tool = this.current;
    const undo = tool?.undo?.() ?? null;
    return tool && undo && (() => this.undone.take(tool, undo));
  }
  /** What Ctrl+Shift+Z puts back in it. */
  redo(): (() => void) | null {
    return this.current && this.undone.redo(this.current);
  }

  dispose(): void {
    this.drop();
  }

  /** Esc: a line let go, then thrown away, or a step back in the tool. False when it has none of these: the slot closes it. */
  private back(tool: InteriorTool): boolean {
    if (tool.letGo?.()) return true;
    let gone = false;
    // As undone, so Ctrl+Shift+Z has it back.
    if (tool.drop) this.undone.take(tool, () => void (gone = tool.drop!()));
    return gone || (tool.back?.() ?? false);
  }

  private follow(): void {
    const id = this.d.state.tool;
    if (id === (this.open?.id ?? null)) return;
    this.drop();
    if (id === null) return;
    const tool = TOOLS[id](this.d);
    const element = tool.panel && el('div', 'interior-tool');
    element?.append(tool.panel!);
    const held: SlotTool = { element, back: () => this.back(tool), dispose: () => this.over(held) };
    this.open = { id, tool, held };
    // Edit mode has the view's presses to itself, so the tool ends as it opens, as Model's do.
    const { edit } = this.d.ctx.view;
    this.d.ctx.slot.open(`interior.${id}`, held, (close) => [edit.onChange(() => void (edit.on && close()))]);
    this.d.ctx.view.toolBegun();
    this.d.ctx.status(tool.prompt());
  }
  private drop(): void {
    if (this.open) this.d.ctx.slot.closeOf(this.open.held);
  }
  /** The slot let go of the tool: closed here, by Esc, or for another. */
  private over(held: SlotTool): void {
    const was = this.open;
    if (was?.held !== held) return;
    this.open = null;
    was.tool.dispose();
    this.undone.clear();
    this.d.previews.show(this.d, null);
    this.d.ctx.status('');
    if (this.d.state.tool === was.id) this.d.state.openTool(null);
  }
}
