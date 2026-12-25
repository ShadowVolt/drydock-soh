// SPDX-License-Identifier: MIT
// The version option of the builder's commands (finish-looks.ts, looks.ts): `--version 13`, `--version=V13` or
// `--version v13` all mean version 13, which names the design "Marram Light (V13)" (systems.ts shipName).

/** A version as typed, without its V; a missing value or another flag in its place is an error. */
function versionValue(raw: string | undefined): string {
  const bare = raw?.trim().replace(/^[Vv]/, '');
  if (!bare || bare.startsWith('-')) throw new Error('--version needs a version, such as --version 13');
  return bare;
}

/**
 * The version given on the command line, without its V (undefined when there is none), and the other arguments in
 * their order. Only `--version <v>` and `--version=<v>` are taken out: `--versions` stays where it is.
 */
export function splitVersion(args: readonly string[]): { version: string | undefined; rest: string[] } {
  let version: string | undefined;
  const rest: string[] = [];
  for (let i = 0; i < args.length; i++) {
    const a = args[i]!;
    if (a === '--version') version = versionValue(args[++i]);
    else if (a.startsWith('--version=')) version = versionValue(a.slice('--version='.length));
    else rest.push(a);
  }
  return { version, rest };
}

/** The version given on the command line, without its V, or undefined when there is none. */
export function parseVersion(args: readonly string[]): string | undefined {
  return splitVersion(args).version;
}
