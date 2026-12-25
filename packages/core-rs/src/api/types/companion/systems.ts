// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** The companion's `systems` entry: the chosen quality, 1 to 255, and the keys this version doesn't know, kept as read. */
export interface SystemsEntry {
    readonly quality: number;
    readonly extra?: Readonly<Record<string, unknown>>;
}
