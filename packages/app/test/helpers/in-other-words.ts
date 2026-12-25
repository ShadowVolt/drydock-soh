// SPDX-License-Identifier: MIT
// Runs before a test file with DRYDOCK_OTHER_WORDS=1 (vitest.config.ts): what is imported after it finds the texts changed.
import { TEXT } from '../../src/shared/text';
import { toOtherWords } from './other-words';

toOtherWords(TEXT as unknown as Record<string, unknown>);
