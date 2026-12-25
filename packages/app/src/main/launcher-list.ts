// SPDX-License-Identifier: MIT
// What the Claude Code launcher (launcher/drydock-mcp-app.cjs) answers while the app isn't there: the app's own server
// (createToolServer over appToolHost, as main.ts starts it) asked for its tools, resources and prompts over an in-memory
// pair, plus the launcher's messages from text.ts (start_drydock's among them: the launcher answers that tool itself). The build writes it beside the launcher (scripts/launcher-list.ts),
// so the list is the one this build of the app serves. No Electron here.
import { createToolServer, FileRequests } from '@drydock-soh/mcp';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { InMemoryTransport } from '@modelcontextprotocol/sdk/inMemory.js';
import { LATEST_PROTOCOL_VERSION, SUPPORTED_PROTOCOL_VERSIONS } from '@modelcontextprotocol/sdk/types.js';
import { TEXT } from '../shared/text';
import { APP_INSTRUCTIONS, appToolHost } from './mcp-backend';

/** The file the build writes beside the launcher. */
export const LAUNCHER_LIST_FILE = 'drydock-mcp-app.json';

export interface LauncherList {
  drydock: 1;
  /** The protocol versions the app's SDK takes, newest first. */
  protocolVersions: string[];
  serverInfo: { name: string; version: string };
  capabilities: Record<string, unknown>;
  instructions: string;
  tools: { name: string; description?: string; inputSchema: unknown }[];
  resources: unknown[];
  prompts: unknown[];
  text: { notRunning: string; lostConnection: string; callTimedOut: string; outOfStep: string; start: Record<keyof typeof TEXT.claude.start, string> };
}

const nothing = (): never => {
  throw new Error('the launcher list only lists');
};

/** The app's server, asked what it lists. */
export async function launcherList(): Promise<LauncherList> {
  const host = appToolHost({
    target: () => null,
    nameOf: nothing,
    tool: nothing,
    page: nothing,
    files: nothing,
    emptyFiles: nothing,
    startIn: nothing,
    ask: nothing,
    requests: new FileRequests(),
  });
  const server = createToolServer(host, { instructions: APP_INSTRUCTIONS });
  const client = new Client({ name: 'drydock-launcher-list', version: '0' });
  const [a, b] = InMemoryTransport.createLinkedPair();
  await server.connect(a);
  await client.connect(b);
  try {
    const info = client.getServerVersion();
    if (!info) throw new Error("the app's server gave no name");
    return {
      drydock: 1,
      protocolVersions: [LATEST_PROTOCOL_VERSION, ...SUPPORTED_PROTOCOL_VERSIONS.filter((v) => v !== LATEST_PROTOCOL_VERSION)],
      serverInfo: { name: info.name, version: info.version },
      capabilities: client.getServerCapabilities() ?? {},
      instructions: client.getInstructions() ?? '',
      tools: (await client.listTools()).tools,
      resources: (await client.listResources()).resources,
      prompts: (await client.listPrompts()).prompts,
      text: {
        notRunning: TEXT.claude.notRunning,
        lostConnection: TEXT.claude.lostConnection,
        callTimedOut: TEXT.claude.callTimedOut,
        outOfStep: TEXT.claude.outOfStep,
        start: { ...TEXT.claude.start },
      },
    };
  } finally {
    await client.close();
    await server.close();
  }
}
