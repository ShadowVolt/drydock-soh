// SPDX-License-Identifier: MIT
// Types of the api: those its names reach, and no others.

/** A JSON schema as plain data (draft 2020-12 keywords, a plain subset). */
export type ParamSchema = Readonly<Record<string, unknown>>;

/** One edit for a caller: what it does, in a line, and the schema of each structured argument, by name. */
export interface EditDoc {
    readonly summary: string;
    readonly params: Readonly<Record<string, ParamSchema>>;
}
