// SPDX-License-Identifier: MIT
// drydock-mcp --root <project folder>: the Drydock tools over stdio. Stdout carries protocol messages and nothing else;
// every note and error goes to stderr.
import { StdioServerTransport } from '@modelcontextprotocol/sdk/server/stdio.js';
import { allowFrom, rootFrom } from './args';
import { drydockFolder } from '@drydock-soh/tools';
import { createDrydockServer } from './server';

const USAGE = 'usage: drydock-mcp --root <project folder> [--allow <file>]...\nThe tools read and write only inside that folder, the files named with --allow, and any file you allow when Claude asks.';

async function main(): Promise<void> {
  const root = rootFrom(process.argv.slice(2));
  if (root === null) {
    process.stderr.write(`drydock-mcp: --root is needed.\n${USAGE}\n`);
    process.exit(1);
  }
  let made: ReturnType<typeof createDrydockServer>;
  try {
    made = createDrydockServer({ root, allow: allowFrom(process.argv.slice(2)), copies: drydockFolder() });
  } catch (e) {
    process.stderr.write(`drydock-mcp: ${e instanceof Error ? e.message : String(e)}\n`);
    process.exit(1);
  }
  await made.server.connect(new StdioServerTransport());
  process.stderr.write(`drydock-mcp: serving the tools, project folder ${root}\n`);
}

main().catch((e: unknown) => {
  process.stderr.write(`drydock-mcp: ${e instanceof Error ? (e.stack ?? e.message) : String(e)}\n`);
  process.exit(1);
});
