// SPDX-License-Identifier: MIT
// What the check worker thread starts from. Node does run --import from a worker's execArgv, but tsx registers its
// loader hooks in a worker thread only on Node 22.22.3+ and 24.11.1+, so `--import tsx` fails with "Unknown file
// extension .ts" on Node 20, earlier 22 and 23, and in Electron. This file is plain JavaScript and loads the TypeScript
// entry through tsx's own loader (tsImport), which works on all of those. This package's tsconfig.json says which core the
// tools run on, so it is named here: tsx would take the one of the folder the process was started in.
import { fileURLToPath } from 'node:url';
import { tsImport } from 'tsx/esm/api';

await tsImport('./check-worker-entry.ts', { parentURL: import.meta.url, tsconfig: fileURLToPath(new URL('../../tsconfig.json', import.meta.url)) });
