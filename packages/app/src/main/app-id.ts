// SPDX-License-Identifier: MIT
// The app's id on Windows: main.ts sets it as the AppUserModelID, so the taskbar groups Drydock's windows under
// Drydock's own name and icon, not Electron's, and electron-builder.yml's appId is the same string.
export const APP_ID = 'soh.drydock.app';
