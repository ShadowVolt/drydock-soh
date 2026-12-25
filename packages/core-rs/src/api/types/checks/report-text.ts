// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

export type ReportSection = 'hull' | 'engineering' | 'fuel' | 'sensors' | 'shields' | 'weapons' | 'crew' | 'damage' | 'quarters';

export interface ReportLine {
    /** What the line shows, with a part id where several parts print it ('weapons.bay.263.count'). */
    readonly key: string;
    readonly text: string;
    /** How deep the report nests it under its heading; the report's fourth level is shown at 2. */
    readonly indent: 0 | 1 | 2;
    /** The report's red and yellow. */
    readonly tone?: 'bad' | 'warn';
    /** 'drydock' marks a line the game's report doesn't have. */
    readonly from: 'game' | 'drydock';
}
