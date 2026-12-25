// SPDX-License-Identifier: MIT
import type { GuideBridge } from '../../src/shared/guide';
import { NO_USAGE } from '../../src/shared/usage';

/** The guide panel's bridge with no notes and no log. */
export const noGuide = (): GuideBridge => ({
  notes: async () => ({}),
  setNote: async () => undefined,
  moved: () => undefined,
  usage: async () => NO_USAGE,
  startBuild: async () => NO_USAGE,
  setLogging: async () => NO_USAGE,
  showLog: () => undefined,
  deleteLog: async () => NO_USAGE,
  onUsage: () => () => undefined,
});
