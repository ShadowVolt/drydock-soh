// SPDX-License-Identifier: MIT
import { describe, expect, it } from 'vitest';
import { FEET_PER_METER } from '../src/renderer/core-root';
import { inner } from '../../../tools/test/inner';
import { formatLength, fromDisplay, parseLength, toDisplay } from '../src/renderer/units';

describe('units', () => {
  it("has the core's feet to a meter", () => {
    expect(FEET_PER_METER).toBe(inner('units.FEET_PER_METER'));
  });

  it('shows metres by default and converts exactly', () => {
    expect(formatLength(2 * FEET_PER_METER, 'm')).toBe('2.00 m');
    expect(formatLength(3, 'ft')).toBe('3.00 ft');
    expect(fromDisplay(toDisplay(12.345, 'm'), 'm')).toBeCloseTo(12.345, 12);
  });

  it('reads typed lengths in the shown unit unless a unit is typed', () => {
    expect(parseLength('2', 'm')).toBeCloseTo(2 * FEET_PER_METER, 12);
    expect(parseLength('-1.5', 'ft')).toBe(-1.5);
    expect(parseLength('3ft', 'm')).toBe(3);
    expect(parseLength('2 m', 'ft')).toBeCloseTo(2 * FEET_PER_METER, 12);
    for (const junk of ['', '-', '.', 'abc', '1..2', '2 yd', 'Infinity', 'NaN']) expect(parseLength(junk, 'm')).toBeNull();
  });
});
