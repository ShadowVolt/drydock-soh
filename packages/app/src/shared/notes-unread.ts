// SPDX-License-Identifier: MIT
/**
 * What stands for the notes in a recovery copy of a design whose own couldn't be read. This is a mark, and no text of the app's: Drydock knows such a copy by these very words, also one
 * that is years old, and never takes it for a ship's notes. It must never change and never be translated, so it isn't in text.ts. The same as NOTES_UNREAD in packages/tools
 * (companion-inside.ts), which a page can't import; a test holds the two together.
 */
export const NOTES_UNREAD =
  "Drydock couldn't read this design's companion file (.drydock.json) when the design was opened, so this recovery copy has no rooms, paint layers or other notes. The companion file itself was left as it was.\n";
