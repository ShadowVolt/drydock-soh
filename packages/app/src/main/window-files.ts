// SPDX-License-Identifier: MIT
// What Claude's tools may read and write in one window: the window's project folder and the files the user allowed
// (picked in the open dialog or Save As, or said yes to in request_file_access). The document worker's Session holds
// the same rule; main keeps this copy so it can check open_design and save_design paths without asking the worker, and
// the one `files` message (tellWorker) is how the two stay in step.
import { dirname, resolve } from 'node:path';
import { FileRefused, rootedFiles, type FileAccess } from '@drydock-soh/tools';
import { TEXT } from '../shared/text';

/** A FileAccess that refuses everything with `why`, as the worker's is when its project folder can't be used. */
const refusing = (why: string): FileAccess => ({
  read: () => Promise.reject(new FileRefused(why)),
  locate: () => Promise.reject(new FileRefused(why)),
  full: (p) => resolve(p),
  write: () => Promise.reject(new FileRefused(why)),
  writeNew: () => Promise.reject(new FileRefused(why)),
  storeLayers: () => Promise.reject(new FileRefused(why)),
  allow: () => undefined,
  check: () => {
    throw new FileRefused(why);
  },
  sameFile: (a, b) => resolve(a) === resolve(b),
});

/** One per window: the same rule the worker's Session has, kept in step with it. */
export class WindowFiles {
  private root: string | null = null;
  private readonly allowed: string[] = [];
  private current: FileAccess;
  /** files.allow(abs) is allow(abs), so requestFileWith's yes reaches the grants and the worker. */
  readonly files: FileAccess;

  /**
   * open_design's rule for a window with no tab: its project and nothing allowed beyond it, telling no worker and
   * granting nothing (the tab the file opens in is granted its start file as it is made). Its refusals end with
   * TEXT.claude.emptyHint: request_file_access needs a design open, so it can't help there.
   */
  static forEmptyWindow(project: string | null): WindowFiles {
    const f = new WindowFiles({ tellWorker: () => undefined, grant: () => undefined, hint: TEXT.claude.emptyHint });
    f.setProject(project);
    return f;
  }

  constructor(
    private readonly o: {
      tellWorker(root: string | null, allow: string[], hint: string): void;
      /** Grants a file to the window's PathGrants. */
      grant(file: string): void;
      /** The file the open design was opened from, or null: a relative path is taken from its folder, by rootedFiles' rule. */
      design?(): string | null;
      /** Said after every refusal, in place of the outside and no-project hints. */
      hint?: string;
    },
  ) {
    this.current = this.make();
    this.files = {
      read: (p) => this.current.read(p),
      locate: (p) => this.current.locate!(p),
      full: (p) => this.current.full!(p),
      write: (p, b, o) => this.current.write(p, b, o),
      writeNew: (p, b) => this.current.writeNew(p, b),
      storeLayers: (...a) => this.current.storeLayers(...a),
      allow: (p) => this.allow(p),
      check: (p) => this.current.check(p),
      sameFile: (a, b) => this.current.sameFile(a, b),
    };
  }

  /**
   * The project folder, which relative paths are taken from when the open design has none in it. Null with none, when only the files the user allowed pass,
   * relative paths are refused, and no refusal names a folder.
   */
  get base(): string | null {
    return this.root;
  }

  private get hint(): string {
    return this.o.hint ?? (this.root === null ? TEXT.claude.noProjectHint : TEXT.claude.outsideHint);
  }

  /** Sets or clears the project folder; allowed files stay allowed. Tells the worker. */
  setProject(root: string | null): void {
    this.root = root === null ? null : resolve(root);
    this.current = this.make();
    this.tell();
  }

  /** Allows exactly this file (and a design's companion) for Claude, grants it to the window, and tells the worker. */
  allow(file: string): void {
    const abs = resolve(file);
    if (!this.allowed.includes(abs)) this.allowed.push(abs);
    this.current.allow(abs);
    this.o.grant(abs);
    this.tell();
  }

  private make(): FileAccess {
    try {
      const beside = (): string | null => {
        const design = this.o.design?.() ?? null;
        return design === null ? null : dirname(design);
      };
      const f = rootedFiles(this.root, { outsideHint: this.hint, beside });
      for (const a of this.allowed) f.allow(a);
      return f;
    } catch {
      // The project folder is gone: refused in plain words naming no folder, as the worker does.
      return refusing(TEXT.claude.projectMissing);
    }
  }

  private tell(): void {
    this.o.tellWorker(this.base, [...this.allowed], this.hint);
  }
}
