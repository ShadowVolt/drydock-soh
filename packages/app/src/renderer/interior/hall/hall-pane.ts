// SPDX-License-Identifier: MIT
// The pane of a hallway's cross-sections beside the view: the form pane (model/form/form-pane.ts) on the picked hallway. The hallway's card opens it, and it stays open while a hallway
// is picked on Interior.
import { onPageStart, takeKeys } from '../../frame/page-parts';
import { FormPane } from '../../model/form/form-pane';
import { frameStrips } from '../../model/model-workspace';
import { sidePane, type SidePane } from '../../view/side-pane';
import type { WorkspaceContext } from '../../workspaces';
import type { InteriorDeps } from '../deps';
import { HallActs } from './hall-acts';
import { HallState } from './hall-state';

/** The view keeps this much beside the pane. */
const VIEW_MIN_PX = 360;

export class HallTools {
  readonly state: HallState;
  readonly acts: HallActs;
  private pane: FormPane | null = null;
  private place: SidePane | null = null;
  private on = false;
  private tab = false;
  /** Told when the pane comes or goes. */
  private told: (() => void) | null = null;

  constructor(readonly ctx: WorkspaceContext) {
    this.state = new HallState(ctx);
    this.acts = new HallActs(this.state);
    this.state.onChange((what) => {
      if (what === 'form') this.settle();
    });
  }
  get shown(): boolean {
    return this.pane !== null;
  }
  /** Interior came or went. */
  here(d: InteriorDeps | null, told: (() => void) | null = null): void {
    this.tab = d !== null;
    this.told = told;
    this.acts.here(d);
    this.state.here(d);
    this.settle();
  }
  toggle(): void {
    this.on = !this.shown;
    this.settle();
  }

  private settle(): void {
    const want = this.on && this.tab && this.state.part !== null;
    if (want === this.shown) return;
    if (want) this.show();
    else this.hide();
    this.told?.();
  }
  private show(): void {
    const frame = frameStrips()?.centre;
    if (!frame) return;
    this.place = sidePane(frame);
    const pane = (this.pane = new FormPane(this.state, this.acts, {
      of: 'hallway', close: () => this.toggle(), newForm: () => undefined, shown: () => this.place?.shown === 'hallway', taking: () => false, letGo: () => undefined,
    }));
    this.place.show('hallway', pane.element, { changed: () => pane.resized(), viewMin: () => VIEW_MIN_PX });
  }
  private hide(): void {
    const { pane } = this;
    this.pane = null;
    this.place?.hide('hallway');
    pane?.dispose();
  }

  key(e: KeyboardEvent): boolean {
    return this.pane?.key(e) ?? false;
  }
  keyUp(e: KeyboardEvent): void {
    this.pane?.keyUp(e);
  }
  get busy(): boolean {
    return this.pane?.busy ?? false;
  }
}

let made: HallTools | null = null;
/** The page's one; null before the page has started. */
export const hallTools = (_: WorkspaceContext): HallTools | null => made;

onPageStart((ctx) => void (made ??= new HallTools(ctx)));
takeKeys({ key: (e) => made?.key(e) ?? false, keyUp: (e) => made?.keyUp(e), busy: () => made?.busy ?? false, beforeUndo: async () => made?.acts.settled() });
