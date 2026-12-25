// SPDX-License-Identifier: MIT
// For tests that read what the document worker made. It runs on the core in Rust (vitest-core.ts), whose files and PNGs hold
// the same contents in other bytes, as it packs with another DEFLATE: they are compared by what they hold.
import * as api from '@drydock-soh/core/api';
import { decodePng } from '../../../../tools/test/png';

/** The worker's own api: the module a test mocks or spies on by the path '../../core-rs/src/api/index'. */
export * as workerApi from '../../../core-rs/src/api/index';

/** A design file's contents, not packed. */
export const unpacked = (file: Uint8Array | null): Uint8Array => api.saveDesign(api.loadDesign(file!), 1);

/** A PNG's size and pixels. */
export const pixelsOf = (png: Uint8Array): unknown => decodePng(png);
