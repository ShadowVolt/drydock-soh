// SPDX-License-Identifier: MIT
// What the form pane does to a hallway: FormActs, whose steps give the hallway another shape (editCorridor). While something is dragged the view shows the hallway as it would be.
import * as api from '@drydock-soh/core/api';
import { roomRefOf } from '../../../shared/interior-protocol';
import { TEXT } from '../../../shared/text';
import type { DocumentHost } from '../../document';
import { FormActs, type Begun } from '../../model/form/form-acts';
import type { FormStart } from '../../model/form/form-shape';
import type { InteriorDeps } from '../deps';
import { StepPreview } from '../joint-preview';
import { adoptions } from '../room-edits';
import { endsKept, runOfForm, startOf } from './hall-shape';
import type { HallState } from './hall-state';

const STARTS: readonly FormStart[] = ['block', 'ellipse', 'roundedBox'];

export class HallActs extends FormActs {
  private preview: StepPreview | null = null;
  private d: InteriorDeps | null = null;
  private readonly off: () => void;

  constructor(readonly hall: HallState) {
    super(hall);
    this.off = hall.onChange((what) => {
      if (what === 'shape' || what === 'form') this.show();
    });
  }
  here(d: InteriorDeps | null): void {
    this.preview?.dispose();
    this.d = d;
    this.preview = d && new StepPreview(d, () => {
      const why = this.preview?.said?.refused;
      if (why) d.ctx.status(why, 'warning');
    });
  }
  private shown = false;
  /** The view shows what is drawn ahead of the record, and the ship when nothing is. */
  private show(): void {
    const { hall } = this;
    const h = hall.hallway;
    const ahead = hall.isAhead && h !== null && hall.shape !== null;
    if (!ahead && !this.shown) return;
    this.shown = ahead;
    this.preview?.want(ahead ? [h.room] : [], ahead ? [api.editCorridor(roomRefOf(h.room), this.runOf(hall.shape!))] : null);
  }
  private runOf(shape: api.FormShape): api.Run {
    const { run, long } = this.hall.laid!;
    return runOfForm(run, this.kept(shape), long);
  }
  /** Of a ring's two sections at the seam the one in hand counts. */
  private kept(shape: api.FormShape): api.FormShape {
    const { run, long } = this.hall.laid!;
    return endsKept(shape, long, run.closed, this.hall.section !== shape.sections.length - 1);
  }

  override put(label: string, shape: api.FormShape, o: { readonly says?: string } = {}): Promise<boolean> {
    return this.hall.laid ? super.put(label, this.kept(shape), o) : Promise.resolve(false);
  }
  protected override send(host: DocumentHost, label: string, _: number, shape: api.FormShape): Promise<api.ChangeEvent | null> {
    const h = this.hall.hallway;
    if (!h || !this.d) return Promise.resolve(null);
    return host.edit(label, api.handEdits([...adoptions(this.d, [h.room]), api.editCorridor(roomRefOf(h.room), this.runOf(shape))], host.companion));
  }

  /** A hallway can be begun anew from any start at any time. */
  override get begun(): Begun | null {
    const { hall } = this;
    const { laid, part, shape } = hall;
    if (!laid || part === null || !shape) return null;
    const is = STARTS.find((s) => same(startOf(s, laid.run, laid.long), shape));
    return { part, version: 0, start: is ?? 'block', axis: 'y', at: [0, 0, 0], name: '', points: 0, corner: 0, ...(is ? {} : { other: true }) };
  }
  override beginAs(o: Partial<Pick<Begun, 'start' | 'axis' | 'points' | 'corner'>>): Promise<boolean> {
    const { laid } = this.hall;
    return laid && o.start ? this.put(TEXT.interior.hallShape.label.start, startOf(o.start, laid.run, laid.long)) : Promise.resolve(false);
  }
  override begin(): Promise<boolean> {
    return Promise.resolve(false);
  }

  override dispose(): void {
    this.off();
    this.preview?.dispose();
    super.dispose();
  }
}

function same(a: api.FormShape, b: api.FormShape): boolean {
  const near = (x: number, y: number): boolean => Math.abs(x - y) < 1e-3;
  return a.half === b.half && a.corners.length === b.corners.length && a.sections.length === b.sections.length && a.sections.every((s, i) => {
    const t = b.sections[i]!;
    return s.radii.every((r, k) => near(r, t.radii[k]!)) && s.places.every((p, k) => p.every((x, j) => near(x, t.places[k]![j]!)));
  });
}
