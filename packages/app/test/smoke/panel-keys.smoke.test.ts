// SPDX-License-Identifier: MIT
// Who has the keys after a control of a panel was used, in the built app with the browser's own focus: used with the mouse, the view has them again;
// reached with Tab, the control keeps them. Needs dist/ built first.
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import type { Locator } from 'playwright';
import { afterEach, describe, expect, it } from 'vitest';
import * as api from '@drydock-soh/core/api';
import { addDefaults, addEdit } from '../../src/renderer/model/add-shapes';
import { TEXT } from '../../src/shared/text';
import { InteriorApp } from './interior-app';

const M = 3.280839895;

describe('the keys after a control of a panel', () => {
  let app: InteriorApp | null = null;
  const dirs: string[] = [];
  afterEach(async () => {
    await app?.close();
    app = null;
    for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  });

  /** The app on a ship with a box beside its middle and two rooms over each other. */
  async function start(): Promise<InteriorApp> {
    dirs.push(mkdtempSync(join(tmpdir(), 'drydock-keys-')));
    const file = join(dirs.at(-1)!, 'Keys.SoH');
    const doc = new api.DesignDocument(api.newDesign('spacecraft', 'Keys') as never);
    doc.apply(api.commandOf(addEdit('box', addDefaults('box'), [30, 0, 0])));
    for (const [name, z] of [['Lower', 0], ['Upper', 4 * M]] as const) {
      const frame = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, z, 0, 0, 0, 1] as unknown as api.Mat4;
      doc.apply(api.commandOf(api.makeRoom({ starter: 'box', size: [5 * M, 5 * M, 3 * M], frame }, { name, surfaces: { floor: 'plain', walls: 'plain', ceiling: 'plain' }, light: 'Bright' })));
    }
    writeFileSync(file, api.saveDesign(doc.design as api.Design));
    writeFileSync(file.replace(/\.SoH$/, '.drydock.json'), api.writeCompanion(doc.companion));
    return (app = await InteriorApp.start(file));
  }
  const data = (a: InteriorApp, name: 'mode' | 'camera'): Promise<string | undefined> => a.win.evaluate((n) => document.getElementById('view')!.dataset[n], name);
  const mode = (a: InteriorApp, is: 'edit' | 'object'): Promise<void> => expect.poll(() => data(a, 'mode'), { timeout: 10_000 }).toBe(is);
  /** Presses `key` and waits for the camera to have moved and come to rest. */
  async function turns(a: InteriorApp, key: string): Promise<void> {
    const was = await data(a, 'camera');
    await a.key(key);
    await expect.poll(() => data(a, 'camera'), { timeout: 5_000, message: `${key} moves the view` }).not.toBe(was);
    let last: string | undefined;
    await expect.poll(async () => {
      const still = last === (last = await data(a, 'camera'));
      return still;
    }, { timeout: 10_000, interval: 200 }).toBe(true);
  }
  const focused = (l: Locator): Promise<boolean> => l.evaluate((e) => document.activeElement === e);
  async function part(a: InteriorApp): Promise<Locator> {
    await a.tab(TEXT.page.modelTab);
    await a.win.locator('.ol-row[data-part]').first().click();
    return a.win.locator('.both-sides-row input');
  }

  it('Both Sides ticked with the mouse: Tab shapes the part; reached with Tab, Space ticks it and Tab goes on', async () => {
    const a = await start();
    const both = await part(a);
    await both.click();
    await expect.poll(() => both.isChecked(), { timeout: 10_000 }).toBe(true);
    await a.key('Tab');
    await mode(a, 'edit');
    await a.key('Tab');
    await mode(a, 'object');
    // Its words tick it as well.
    await a.win.locator('.both-sides-row label').click({ position: { x: 40, y: 8 } });
    await expect.poll(() => both.isChecked(), { timeout: 10_000 }).toBe(false);
    await turns(a, '7');

    // By keys alone: back to it from the field after it.
    await a.win.evaluate(() => {
      const box = document.querySelector('.both-sides-row input')!;
      const fields = [...document.querySelectorAll<HTMLInputElement | HTMLSelectElement>('input, select')].filter((e) => e.offsetParent && !e.disabled);
      fields[fields.indexOf(box as HTMLInputElement) + 1]!.focus();
    });
    await a.key('Shift+Tab');
    expect(await focused(both)).toBe(true);
    const camera = await data(a, 'camera');
    await a.key('Space');
    await expect.poll(() => both.isChecked(), { timeout: 10_000 }).toBe(true);
    await a.key('7');
    await a.key('Home');
    expect(await focused(both)).toBe(true);
    await a.key('Tab');
    expect(await focused(both)).toBe(false);
    expect(await data(a, 'mode')).toBe('object');
    expect(await data(a, 'camera')).toBe(camera);
    expect(a.complaints.join('\n')).toBe('');
  });

  it('Roundness dragged: 3, 7, Home and Tab are the view\'s, and the arrows still move the slider', async () => {
    const a = await start();
    await part(a);
    await a.key('Tab');
    await mode(a, 'edit');
    await a.key('3');
    await a.key('a');
    await a.win.locator('[data-act="body.smooth"]').click();
    const round = a.win.locator('input[data-field="round"]');
    await round.waitFor({ state: 'visible', timeout: 10_000 });
    const drag = async (): Promise<void> => {
      const b = (await round.boundingBox())!;
      await a.win.mouse.move(b.x + 8, b.y + b.height / 2);
      await a.win.mouse.down();
      await a.win.mouse.move(b.x + b.width / 2, b.y + b.height / 2, { steps: 5 });
      await a.win.mouse.up();
      await a.win.waitForTimeout(800);
    };
    await drag();
    await turns(a, '7');
    await turns(a, 'Home');
    const value = (): Promise<string> => round.inputValue();
    const was = await value();
    await a.key('ArrowRight');
    expect(await value()).not.toBe(was);
    await drag();
    await a.key('Tab');
    await mode(a, 'object');
    expect(a.complaints.join('\n')).toBe('');
  });

  it('a room clicked in the list: 7 and Home are the view\'s, the arrows go through the list; reached with Tab, Home is the list\'s', async () => {
    const a = await start();
    await expect.poll(a.names, { timeout: 20_000 }).toHaveLength(2);
    const [first, last] = await a.names();
    const active = (): Promise<string | null> => a.win.locator('.sol-row.active .sol-label').textContent();
    await a.pick(last!);
    await a.win.waitForTimeout(500);
    await turns(a, 'Numpad7'); // with Num Lock off, as Playwright presses it, this one says Home
    // Nearer, so that Home has something to do.
    await a.win.locator('#view canvas').hover();
    for (let i = 0; i < 3; i++) await a.win.mouse.wheel(0, -200);
    await a.win.waitForTimeout(500);
    await turns(a, 'Home');
    expect(await active()).toBe(last);
    await a.key('ArrowUp');
    await expect.poll(active, { timeout: 5_000 }).toBe(first);
    await a.key('ArrowDown');
    await expect.poll(active, { timeout: 5_000 }).toBe(last);

    const list = a.win.locator('.sol-row').first().locator('xpath=ancestor::*[@role="tree"]');
    await list.evaluate((e: HTMLElement) => e.blur());
    await a.win.locator('.sol-root input:visible').last().focus();
    await a.key('Tab');
    expect(await focused(list)).toBe(true);
    const camera = await data(a, 'camera');
    await a.key('Home');
    await expect.poll(active, { timeout: 5_000 }).toBe(first);
    expect(await data(a, 'camera')).toBe(camera);
    expect(a.complaints.join('\n')).toBe('');
  });

  it('a menu of choices: open it has its keys, and closed again the view has them', async () => {
    const a = await start();
    await a.tab(TEXT.page.modelTab);
    await a.win.locator('.ol-row[data-part]').first().click();
    const menu = a.win.locator('select:visible:enabled').first();
    await menu.click();
    expect(await menu.evaluate((e) => [document.activeElement === e, e.matches(':open')])).toEqual([true, true]);
    const camera = await data(a, 'camera');
    await a.key('7');
    await a.win.waitForTimeout(300);
    expect(await data(a, 'camera')).toBe(camera);
    await a.key('Escape');
    await expect.poll(() => menu.evaluate((e) => e.matches(':open'))).toBe(false);
    await turns(a, '7');
  });
});
