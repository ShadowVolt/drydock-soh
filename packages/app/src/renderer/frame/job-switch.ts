// SPDX-License-Identifier: MIT
// The switch at the left end of the row over the view on a tab that shows one set of its tools at a time: Materials and Detailing on
// Surface, Layout, Furnish and Crew on Interior, Volumes and modules and Ship on Systems. There is one a tab for the page's life
// (WorkspaceContext.jobs), so it keeps its set while the tab is away, and any code can turn it before the tab shows. It
// decides what is on show and nothing else: every command works in each set, and what is picked and the open tool stay.
import { TEXT } from '../../shared/text';
import { withKeys, type ActionId, type Binding } from '../../shared/keys';
import { JOBS, type JobOf, type JobTab } from '../../shared/layout';
import type { LayoutStore } from './layout-store';

/** The keys' actions, by place in the switch. */
export const JOB_ACTIONS = ['job.first', 'job.second', 'job.third'] as const satisfies readonly ActionId[];

export interface JobSwitchDeps {
  readonly layout: LayoutStore;
  keymap(): readonly Binding[];
  keyTip(el: { title: string }, text: () => string): void;
}

export class JobSwitch<T extends JobTab> {
  /** What the tab puts in the row (ViewRow.put's `start`). */
  readonly element = document.createElement('div');
  private readonly buttons = new Map<JobOf<T>, HTMLButtonElement>();
  private readonly told = new Set<(now: JobOf<T>) => void>();
  private job: JobOf<T>;

  constructor(readonly tab: T, private readonly d: JobSwitchDeps) {
    this.job = d.layout.now.jobs[tab] as JobOf<T>;
    this.element.className = 'seg job-switch';
    this.element.setAttribute('role', 'radiogroup');
    this.element.setAttribute('aria-label', TEXT.frame.jobs);
    const words = TEXT.frame.job as Readonly<Record<JobOf<JobTab>, string>>;
    this.all.forEach((job, i) => {
      const b = document.createElement('button');
      b.type = 'button';
      b.dataset.job = job;
      b.setAttribute('role', 'radio');
      b.textContent = words[job];
      d.keyTip(b, () => withKeys(TEXT.frame.jobTip(words[job], JOB_ACTIONS[i]!), d.keymap()));
      b.addEventListener('mousedown', (e) => e.preventDefault()); // the keys stay with the view
      b.addEventListener('click', () => this.set(job));
      this.buttons.set(job, b);
      this.element.append(b);
    });
    this.show();
  }

  /** The tab's sets, in order. */
  get all(): readonly JobOf<T>[] {
    return JOBS[this.tab] as readonly JobOf<T>[];
  }

  get now(): JobOf<T> {
    return this.job;
  }

  set(job: JobOf<T>): void {
    if (job === this.job) return;
    this.job = job;
    this.d.layout.change({ jobs: { ...this.d.layout.now.jobs, [this.tab]: job } });
    this.show();
    for (const fn of [...this.told]) fn(job);
  }

  /** Calls `fn` after the switch turned; answers what stops it. */
  onChange(fn: (now: JobOf<T>) => void): () => void {
    this.told.add(fn);
    return () => void this.told.delete(fn);
  }

  private show(): void {
    for (const [job, b] of this.buttons) {
      b.classList.toggle('on', job === this.job);
      b.setAttribute('aria-checked', String(job === this.job));
    }
  }
}

export type JobSwitches = { readonly [T in JobTab]: JobSwitch<T> };

/** Every split tab's switch, made once for the page. */
export function jobSwitches(d: JobSwitchDeps): JobSwitches {
  return { surface: new JobSwitch('surface', d), interior: new JobSwitch('interior', d), systems: new JobSwitch('systems', d) };
}

/** Turns `s` to its set at `place`; false when it has none there. */
export function turnTo<T extends JobTab>(s: JobSwitch<T>, place: number): boolean {
  const job = s.all[place];
  if (job === undefined) return false;
  s.set(job);
  return true;
}
