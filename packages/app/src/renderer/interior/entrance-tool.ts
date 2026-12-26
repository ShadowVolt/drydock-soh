// SPDX-License-Identifier: MIT
// Way In: a click on the hull makes an entrance there with its way down, or marks where one will be, and shows how far down the ground is when the ship has
// landed. A mark makes no parts, and neither does a click where no room is behind the hull yet: the place is kept until there is one.
import * as api from '@drydock-soh/core/api';
import { FittedSizes } from './players';
import { roomRefOf, type Doorway, type DoorwaySurface } from '../../shared/interior-protocol';
import { outlineOf, outlineSize } from '../../shared/joint-math';
import { TEXT } from '../../shared/text';
import { formatLength } from '../units';
import type { InteriorDeps, Mods, Px } from './deps';
import { Choice, form, lengthField, Lines, type Tone } from './joint-form';
import { JointMarks } from './joint-marks';
import { commitJoint } from './joint-record';
import type { InteriorChange } from './state';
import type { InteriorTool } from './tools';
import { doorwayMarks, sentence, WallAim } from './wall-aim';

const T = TEXT.interior.entrance;
/** Nearer than this the sill is at the ground. */
const AT_GROUND_FT = 0.1;

/** The drop in words, in the window's unit: how far, that something is in the way, or that the ship has no landing gear. */
export function dropWords(drop: api.EntranceDrop, length: (ft: number) => string): string {
  if (drop.groundFt === null) return T.noGear;
  const down = drop.groundFt < AT_GROUND_FT ? T.level : T.drop(length(drop.groundFt));
  return drop.blocked ? `${down} ${T.blocked}` : down;
}

/** What stands behind the hull where an entrance would go: the room it opens into, one too far in, or none. */
export function entranceWords(w: Pick<Doorway, 'names' | 'tooFar'>): [string, Tone] {
  if (w.names[0]) return [T.into(w.names[0]), 'plain'];
  return [w.tooFar ? T.tooFar(w.tooFar) : T.noRoom, 'warning'];
}

/** What the tool builds next, for whoever opens it with a way down: the shelf. Null: it marks the place alone. */
type Way = api.WayDown['by'];
let opensWith: Way | null = null;
let buildsNow: Way | null = null;
export function entranceWith(by: Way | null): void {
  opensWith = by;
  if (by === null) buildsNow = null;
}
/** What the tool that is open, or about to be, builds. */
export const entranceBuilds = (): Way | null => opensWith ?? buildsNow;

/** The size the next mark starts with: a hatch people play through, then the last one used. */
const size: [number, number] = [api.DOOR_PLAY_SIZES.hatch.widthFt, api.DOOR_PLAY_SIZES.hatch.heightFt];
const fitted = new FittedSizes<0 | 1>(size, [0], [1]);

export class EntranceTool implements InteriorTool {
  readonly panel: HTMLElement;
  private readonly aim: WallAim;
  private readonly marks: JointMarks;
  private readonly lines = new Lines();
  private surfaceMode: DoorwaySurface = 'auto';
  private readonly surface = new Choice<DoorwaySurface>(
    T.surface,
    (['auto', 'wall', 'hatch'] as const).map((k) => [k, T.surfaces[k]] as const),
    (mode) => {
      this.surfaceMode = mode;
      this.show();
      this.aim.again();
    },
  );
  private readonly fields = ([T.width, T.height] as const).map((label, i) => lengthField(() => this.d.ctx.units(), label, (v) => {
    size[i] = v;
    this.show();
    this.aim.again();
  }, { least: 0.5 }));
  private said: string | null = null;
  private why: string | null = null;
  private busy = false;
  private over = false;

  private readonly by: Way | null;

  constructor(private readonly d: InteriorDeps) {
    fitted.fit(d);
    this.by = buildsNow = opensWith;
    opensWith = null;
    this.marks = new JointMarks(d);
    this.aim = new WallAim(d, { kind: 'entrance', outline: () => outlineOf('square', size, true), lineUp: () => true, surface: () => this.surfaceMode, got: (w, why) => this.got(w, why) });
    this.panel = form(this.surface, ...this.fields, this.lines);
    this.show();
  }
  prompt(): string {
    return T.prompt;
  }
  hover(px: Px): void {
    this.aim.hover(px);
  }
  follows(): boolean {
    return true;
  }
  click(px: Px, _mods: Mods): boolean {
    if (!this.busy) void this.clicked(px);
    return true;
  }
  update(what: ReadonlySet<InteriorChange>): void {
    if (what.has('design')) this.aim.again();
    if (what.has('floor')) this.aim.clear();
  }
  dispose(): void {
    this.over = true;
    this.aim.dispose();
    this.marks.dispose();
  }

  private words(w: Doorway): string {
    return dropWords(w.drop!, (ft) => formatLength(ft, this.d.ctx.units()));
  }
  private noRampOnHatch(w: Doorway | null): boolean {
    return w !== null && w.hatch && (this.by === 'ramp' || this.by === 'stairs');
  }
  private got(w: Doorway | null, why: string | null): void {
    if (this.over) return;
    this.why = why && sentence(why);
    const noRamp = this.noRampOnHatch(w);
    this.marks.set(w ? [...doorwayMarks(w, { bad: noRamp }), ...(w.drop && !noRamp ? [{ words: this.words(w), at: [w.at[3]!, w.at[7]!, w.at[11]! - outlineSize(w.outline)[1] / 2] as const }] : [])] : []);
    this.show();
  }
  private show(): void {
    this.surface.show(this.surfaceMode);
    this.fields.forEach((f, i) => f.show(size[i]!));
    const w = this.aim.now;
    const lines: [string, Tone][] = [];
    if (this.why) lines.push([this.why, 'problem']);
    else if (w) {
      lines.push(entranceWords(w));
      if (this.noRampOnHatch(w)) lines.push([T.hatchNoRamp, 'warning']);
      else if (w.drop) lines.push([this.words(w), w.drop.blocked ? 'warning' : 'plain']);
    } else lines.push([this.said ?? T.noHull, 'plain']);
    this.lines.show(lines);
  }
  private async clicked(px: Px): Promise<void> {
    this.busy = true;
    try {
      const w = await this.aim.at(px);
      if (this.over) return;
      if (!w) return this.d.ctx.status(this.why ?? T.noHull, 'problem');
      if (this.noRampOnHatch(w)) return this.d.ctx.status(T.hatchNoRamp, 'warning');
      const builds = this.by !== null && w.from !== null;
      const down: api.WayDown = this.by === 'none' ? { by: 'none' } : { by: this.by!, withGear: true };
      const edit = builds ? api.addEntrance({ room: roomRefOf(w.from!), at: w.at, outline: w.outline }, down) : api.markEntrance(w.from === null ? null : roomRefOf(w.from), w.at, [size[0], size[1]]);
      const made = await commitJoint(this.d, builds ? T.label.build : T.label.mark, [w.from], [edit]);
      if (!made || this.over) return;
      if (this.by && !builds) this.d.ctx.status(TEXT.interior.shelf.marked, 'warning');
      else if (made.notes.length) this.d.ctx.status(made.notes.join(' '), 'note');
      this.said = w.drop ? this.words(w) : null;
      this.aim.clear();
      // Its panel opens on it, with Build it.
      if (made.added) this.d.state.pickLink(made.added);
    } finally {
      this.busy = false;
    }
  }
}
