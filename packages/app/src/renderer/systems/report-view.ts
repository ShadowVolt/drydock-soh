// SPDX-License-Identifier: MIT
// The Systems tab's report: the game's report lines in its sections and order, their figures in a column of their own, and the same
// lines as plain text for Copy report. The lines come from core through the worker; nothing here works out a figure.
import { TEXT } from '../../shared/text';
import type { SystemsView } from '../../shared/doc-protocol';
import { fromTo } from './volume-rows';

type Report = NonNullable<SystemsView['report']>;

/** The section's heading as the game's report words it. */
const heading = (section: Report[number]['section']): string => TEXT.systems.sections[section];

/** The figure a line begins with, its unit on it and, in a change, what it was: "3,820m³", "206 to 231m/sec²", "0.0541". */
const FIGURE = /^[+-]?\d[\d.,]*(?: to [+-]?\d[\d.,]*)?[^\s\d]*(?= |$)/;

/** A line in its two columns: the figure it begins with, if any, and its words. */
function columns(text: string): HTMLElement[] {
  const figure = FIGURE.exec(text)?.[0] ?? '';
  return [figure, text.slice(figure.length)].map((t, i) => Object.assign(document.createElement('span'), { className: i ? 'words' : 'figure', textContent: t }));
}

/** The report as plain lines for sharing: each section's heading, then its lines indented as the report nests them. */
export function reportText(report: SystemsView['report']): string {
  return (report ?? [])
    .map((s) => [heading(s.section), ...s.lines.map((l) => `${'  '.repeat(l.indent + 1)}${l.text}`)].join('\n'))
    .join('\n\n');
}

/**
 * Draws `report` into `into`, replacing what it held; with `was`, the report before the change on show, a line that changed says
 * from what to what. A line Drydock added says so in its tooltip.
 */
export function drawReport(into: HTMLElement, report: SystemsView['report'], was: SystemsView['report'] = null): void {
  const before = new Map((was ?? []).flatMap((s) => s.lines.map((l) => [l.key, l.text] as const)));
  const parts: HTMLElement[] = [];
  for (const s of report ?? []) {
    const sec = document.createElement('section');
    sec.className = 'report-section';
    sec.dataset.section = s.section;
    const h = document.createElement('h4');
    h.textContent = heading(s.section);
    sec.append(h);
    for (const l of s.lines) {
      const row = document.createElement('div');
      row.className = `line indent-${l.indent}${l.tone ? ` ${l.tone}` : ''}${l.from === 'drydock' ? ' drydock' : ''}`;
      row.dataset.key = l.key;
      const then = before.get(l.key);
      const changed = was !== null && then !== l.text;
      row.classList.toggle('changed', changed);
      row.append(...columns(changed && then !== undefined ? fromTo(then, l.text, TEXT.systems.fromTo) : l.text));
      if (l.from === 'drydock') row.title = TEXT.systems.drydockLine;
      sec.append(row);
    }
    parts.push(sec);
  }
  if (!parts.length) {
    const none = document.createElement('p');
    none.className = 'message';
    none.textContent = TEXT.systems.reportNone;
    parts.push(none);
  }
  into.replaceChildren(...parts);
}
