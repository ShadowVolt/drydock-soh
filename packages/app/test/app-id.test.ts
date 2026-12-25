// SPDX-License-Identifier: MIT
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';
import { APP_ID } from '../src/main/app-id';

const appDir = fileURLToPath(new URL('..', import.meta.url));

describe("the app's identity on Windows", () => {
  it("the taskbar id main.ts sets is electron-builder's appId", () => {
    const yml = readFileSync(join(appDir, 'electron-builder.yml'), 'utf8');
    expect(/^appId: (.+)$/m.exec(yml)?.[1]?.trim()).toBe(APP_ID);
    expect(readFileSync(join(appDir, 'src', 'main', 'main.ts'), 'utf8')).toMatch(/app\.setAppUserModelId\(APP_ID\)/);
  });

  it("the exe's company and copyright name ShadowVolt, as the LICENSE does", () => {
    const pkg = JSON.parse(readFileSync(join(appDir, 'package.json'), 'utf8')) as { author?: string | { name?: string } };
    const author = typeof pkg.author === 'string' ? pkg.author : pkg.author?.name;
    expect(author).toBe('ShadowVolt');
    expect(readFileSync(join(appDir, '..', '..', 'LICENSE'), 'utf8')).toContain('ShadowVolt');
    expect(readFileSync(join(appDir, 'electron-builder.yml'), 'utf8')).toMatch(/^copyright: .*ShadowVolt/m);
  });
});
