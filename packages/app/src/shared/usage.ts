// SPDX-License-Identifier: MIT
// The usage log of a guided build (main/usage-log.ts): the lines of its file and what the panel shows of it. The types
// are the rule for what may be in the file. There is no field for a prompt, a reply, a tool's arguments or result, a
// path, a name of a ship, folder or account, a key or token of a login, or a shape, and none may be added.
import type { DesignFigures, GuideStepId, StepEnd } from './guide';

export const USAGE_VERSION = 1;

/** Tokens by kind. A kind the source doesn't give is null, never 0. */
export interface TokenCount {
  input: number | null;
  output: number | null;
  cacheRead: number | null;
  cacheWrite: number | null;
}

/** The file's first line. */
export interface UsageHead {
  kind: 'build';
  version: typeof USAGE_VERSION;
  /** Random, of this log alone. It is not in the ship. */
  build: string;
  /** What the user typed for it. */
  label: string;
  app: string;
  /** SHA-256 of the core's guide steps: two logs with different ones aren't compared step by step. */
  guide: string;
  system: NodeJS.Platform;
}

/** A line of the file, JSON, with the time it was written in ms since 1970. */
export type UsageLine = { at: number } & (
  | UsageHead
  /** The app opened the design again, or the log was turned off or on. */
  | { kind: 'opened' }
  | { kind: 'logging'; on: boolean }
  | { kind: 'step'; step: GuideStepId | null }
  /** `activeMs`: the time with something done at most IDLE_MS before; `idleMs` is that limit, so the file says it. */
  | { kind: 'stepEnd'; step: GuideStepId; end: StepEnd; openMs: number; activeMs: number; idleMs: number; figures: DesignFigures }
  /** The user's own edits since the last such line: each op's name and how often. A drag is one. */
  | { kind: 'hand'; ops: Record<string, number>; undos: number; redos: number }
  /** One call of Claude's. `bytes` is the length of its answer; `edited` whether it changed the design; the check problems it brought and cleared, where it said so. */
  | { kind: 'call'; tool: string; ok: boolean; ms: number; bytes: number; edited: boolean; brought: number | null; cleared: number | null; from: 'pane' | 'other' }
  /** Tokens since the last such line, a line a model. `source` 'telemetry' for Claude in the pane; other routes have no line. */
  | { kind: 'tokens'; model: string; source: 'telemetry'; tokens: TokenCount }
);

/** The time without a call or an edit after which the user counts as away. */
export const IDLE_MS = 5 * 60_000;

export interface UsageStatus {
  /** 'none': this design has no build. 'off': it has one whose log is turned off. */
  state: 'none' | 'on' | 'off';
  label: string;
  /** When the build was started, ms since 1970; null with none. */
  since: number | null;
  /** What Claude used so far, or null while nothing told. */
  tokens: TokenCount | null;
}

export const NO_USAGE: UsageStatus = Object.freeze({ state: 'none', label: '', since: null, tokens: null });
