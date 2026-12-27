// SPDX-License-Identifier: MIT
/** `text` with `root` written <root> and forward slashes: what shows that an answer names a file by its full path. */
export const rooted = (text: string, root: string): string => text.split(root).join('<root>').replace(/\\/g, '/');
