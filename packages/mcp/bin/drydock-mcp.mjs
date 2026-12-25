#!/usr/bin/env node
// SPDX-License-Identifier: MIT
// Starts the Drydock MCP server: drydock-mcp --root <project folder>. The sources are TypeScript, so tsx's loader is
// registered first, as the core's own CLI runs through tsx. This package's tsconfig.json says which core the tools run on,
// whatever folder the server is started from.
import { fileURLToPath } from 'node:url';
import { register } from 'tsx/esm/api';

register({ tsconfig: fileURLToPath(new URL('../tsconfig.json', import.meta.url)) });
await import('../src/main.ts');
