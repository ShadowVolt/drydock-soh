// SPDX-License-Identifier: MIT
// The document worker's part of a save, for tests of main's handlers that have no worker: `saveText` gives the text of the
// companion last sent (`of`), each file under the name main says it has now. `asked` is what main said was written.
import type { HandlerDeps } from '../../src/main/ipc-handlers';
import type { SaveWritten } from '../../src/shared/doc-protocol';

export function renamer(): { of<C extends { text: string | null; overExisting: string }>(c: C): C; asked: SaveWritten[]; saveText: NonNullable<HandlerDeps['saveText']> } {
  let sent = { text: null as string | null, overExisting: '{}' };
  const asked: SaveWritten[] = [];
  return {
    asked,
    of: (c) => ((sent = c), c),
    saveText: async (_tab, w) => {
      asked.push(w);
      const names = { ...w.renamed, ...w.written, ...w.libraryPaths };
      const text = sent.text === null ? null : Object.entries(names).reduce((t, [from, to]) => t.split(JSON.stringify(from)).join(JSON.stringify(to)), sent.text);
      return { companionText: text, companionTextOverExisting: text ?? sent.overExisting };
    },
  };
}
