// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** Where a step's text comes from: a file in the repository's docs folder and a heading in it. */
export interface GuideSource {
    /** Repo-relative path, e.g. docs/texturing.md. */
    readonly file: string;
    /** The heading's text without the leading #s, e.g. "5. Hull volume". */
    readonly heading: string;
}

export interface GuideStep {
    /** Short and stable, kebab-case; what get_guide takes. */
    readonly id: string;
    readonly title: string;
    /** The step in one or two lines, for the index get_guide gives when no id is asked for. At most 240 characters. */
    readonly summary: string;
    /** What the step achieves for the user. */
    readonly does: string;
    /** Who does the work today: Drydock's own tools, or the user in Blender with Drydock checking the result. */
    readonly route: 'native' | 'blender';
    /** Why that route, in words the session can say to the user. */
    readonly routeWhy: string;
    /** Names of tools in the tools registry that the step uses. */
    readonly tools: readonly string[];
    /** How the session confirms the step is done: tool results, or things to look at. */
    readonly checks: readonly string[];
    /** What to show the user: renders and numbers. */
    readonly show: readonly string[];
    /** The sections of the docs the step's text comes from: for our own upkeep, never shown. */
    readonly source: readonly GuideSource[];
    /**
     * The step written out as a page: how to do it, with the calls
     * where they are used. Plain text with `## ` headings, `- ` lists and calls on lines of their own. It has to stand
     * alone: its reader has Drydock's tools and this guide and nothing else, so it names no file, and sends the reader
     * on only to another step by its id. With `does`, `checks` and `show` it is at most 900 words. It is shown as
     * the page, then its checks and what to show; its tools are named in the page where they are used.
     */
    readonly page: string;
}
