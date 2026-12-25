// SPDX-License-Identifier: MIT
// The entry of Claude Code's stdio server for the Drydock app (drydock-mcp-app-core.cjs, beside it, says what it does).
// It starts the server however it is loaded: as Node's main script, or required or imported by a host's own wrapper,
// as the Claude desktop app's built-in Node does with the extension, where require.main is not this module.
'use strict';
require('./drydock-mcp-app-core.cjs').run();
