// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.
import type { Image } from '../image';
import type { Box, FrameSpec, ScreenCtx } from './draw';

export interface Resolved {
    title: string;
    /** Whether the title is the style's filler, so it may be left out, and whether the labels and values were given. */
    ownTitle: boolean;
    given: boolean;
    givenValues: boolean;
    values: readonly string[];
    labels: readonly string[];
    value(i: number): string;
    /** The next of the values given to be shown; every pane of a screen goes on from the last. */
    cursor: {
        v: number;
    };
    /** What a layout couldn't draw of its own, for the notes. */
    lost: string[];
    silhouette?: Image;
    /** Where the layout is a pane of a screen: the edges another pane is against. */
    joins?: FrameSpec['joins'];
}

export type Draw = (ctx: ScreenCtx, b: Box, o: Resolved) => void;

/** The layouts, each with the aspect ratios (width ÷ height) it fits. */
export declare const SCREEN_LAYOUTS: {
    frame: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    header: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    sidebarMenu: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    split: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    schematic: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    readoutGrid: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    keypad: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    alert: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    doorPanel: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    consoleStrip: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
    wallDisplay: {
        aspect: [number, number];
        draw: Draw;
        title: string;
    };
};

export type ScreenLayoutName = keyof typeof SCREEN_LAYOUTS;
