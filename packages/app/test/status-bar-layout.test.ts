// The status bar's layout rules (index.html). jsdom has no layout, so the rules are read as text.
import { readFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { describe, expect, it } from 'vitest';

const css = readFileSync(fileURLToPath(new URL('../index.html', import.meta.url)), 'utf8');
const rules = [...css.matchAll(/^\s*(#status[^{}\n]*)\{([^}]*)\}/gm)].map((m) => ({ sel: m[1]!.trim(), body: m[2]! }));

describe('the status bar', () => {
  it('keeps the budget at the right edge while the game status is hidden, which is how it starts', () => {
    const budget = rules.find((r) => r.sel === '#status-budget')!;
    expect(budget.body).toMatch(/margin-left:\s*auto/);
    // A sibling rule that clears the budget's auto margin must apply only once the game status shows; a hidden element
    // still counts as a sibling, so without the :not([hidden]) the budget sat at the left until the library opened.
    for (const r of rules.filter((x) => /#status-game[^,]*\+\s*#status-budget/.test(x.sel))) {
      expect(r.sel, r.sel).toContain('#status-game:not([hidden])');
    }
  });

  it('pushes the game status to the right when it shows', () => {
    expect(rules.find((r) => r.sel === '#status-game')!.body).toMatch(/margin-left:\s*auto/);
  });
});
