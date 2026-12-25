import { describe, expect, it } from 'vitest';
import type * as THREE from 'three';
import { groundGrid } from '../src/renderer/view/viewport';
import { FEET_PER_METER as CORE_FEET_PER_METER } from '../src/renderer/core-root';
import { FEET_PER_METER, GRID_LIMITS_FT, gridSnapOf, shownLimit, snapTo } from '../src/shared/grid-snap';

describe('grid and snap', () => {
  it('null takes the unit default; a set value is kept in feet whatever the unit', () => {
    expect(gridSnapOf({ units: 'm', grid: { sizeFt: null, snapFt: null } })).toEqual({ gridFt: FEET_PER_METER, snapFt: 0.5 * FEET_PER_METER });
    expect(gridSnapOf({ units: 'ft', grid: { sizeFt: null, snapFt: null } })).toEqual({ gridFt: 1, snapFt: 1 });
    expect(gridSnapOf({ units: 'ft', grid: { sizeFt: 2, snapFt: 0.25 } })).toEqual({ gridFt: 2, snapFt: 0.25 });
    expect(gridSnapOf({ units: 'm', grid: { sizeFt: 2, snapFt: null } })).toEqual({ gridFt: 2, snapFt: 0.5 * FEET_PER_METER });
    expect(FEET_PER_METER).toBe(CORE_FEET_PER_METER);
  });

  it('snapTo takes the nearest multiple and never answers -0', () => {
    expect(snapTo(1.1, 0.25)).toBeCloseTo(1.0, 12);
    expect(snapTo(1.2, 0.25)).toBeCloseTo(1.25, 12);
    expect(Object.is(snapTo(-0.01, 0.25), 0)).toBe(true);
  });

  it('the limits are grid 0.1 m to 100 m and snap 1 mm to 100 m', () => {
    expect(GRID_LIMITS_FT.grid).toEqual([0.1 * FEET_PER_METER, 100 * FEET_PER_METER]);
    expect(GRID_LIMITS_FT.snap).toEqual([0.001 * FEET_PER_METER, 100 * FEET_PER_METER]);
  });

  it('the drawn grid has lines every gridFt, a stronger one every 10, 200 each side', () => {
    const xs = (g: THREE.Group, child: number): number[] => {
      const pos = (g.children[child] as THREE.LineSegments).geometry.getAttribute('position');
      const out = new Set<number>();
      for (let i = 0; i < pos.count; i += 2) if (pos.getX(i) === pos.getX(i + 1)) out.add(Math.round(pos.getX(i) * 1e6) / 1e6);
      return [...out].sort((a, b) => a - b);
    };
    const g = groundGrid(2);
    const thin = xs(g, 0);
    const major = xs(g, 1);
    expect(thin.filter((x) => x > 0).slice(0, 3)).toEqual([2, 4, 6]);
    expect(thin).not.toContain(20); // a tenth line is a major one
    expect(major.filter((x) => x > 0).slice(0, 2)).toEqual([20, 40]);
    expect(Math.max(...major)).toBe(400); // 200 lines each side of the origin, 2 ft apart
    expect(xs(groundGrid(1), 0).filter((x) => x > 0).slice(0, 2)).toEqual([1, 2]);
  });

  it('a limit is shown rounded inward, so the shown number is accepted', () => {
    expect(shownLimit(GRID_LIMITS_FT.grid[0], 'm', 'low')).toBe('0.1');
    expect(shownLimit(GRID_LIMITS_FT.grid[1], 'm', 'high')).toBe('100');
    expect(shownLimit(GRID_LIMITS_FT.snap[0], 'm', 'low')).toBe('0.001');
    const low = shownLimit(GRID_LIMITS_FT.grid[0], 'ft', 'low'); // 0.328084 ft shows as 0.329, not 0.328
    expect(low).toBe('0.329');
    expect(Number(low)).toBeGreaterThanOrEqual(GRID_LIMITS_FT.grid[0]);
    expect(shownLimit(GRID_LIMITS_FT.snap[0], 'ft', 'low')).toBe('0.00329');
    expect(shownLimit(GRID_LIMITS_FT.grid[1], 'ft', 'high')).toBe('328');
    expect(Number(shownLimit(GRID_LIMITS_FT.grid[1], 'ft', 'high'))).toBeLessThanOrEqual(GRID_LIMITS_FT.grid[1]);
  });
});
