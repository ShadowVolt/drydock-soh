// SPDX-License-Identifier: MIT
// GUI Dev Mod Folders panel for the Mod Manager ("Create & Dev" tab):
// add/remove local dev mod folders, run Validate & Reload All with per-mod OK / Unsigned / Error status table,
// and trigger live refresh of Editor Registry, Overlays, and Preview workers.
import type { DevFolderValidationView, ModsBridge } from '../../preload/mods-bridge';

export interface DevFoldersPanelHandle {
  readonly element: HTMLElement;
  refresh: () => Promise<void>;
  dispose: () => void;
}

interface ModsWindowLike {
  drydockMods?: ModsBridge;
}

function getModsBridge(): ModsBridge | null {
  return (globalThis as unknown as ModsWindowLike).drydockMods ?? null;
}

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = '',
  text?: string,
  cssText = '',
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  if (cssText && node.style) node.style.cssText = cssText;
  return node;
}

function clearChildren(node: HTMLElement): void {
  while (node.firstChild) {
    node.removeChild(node.firstChild);
  }
}

function statusLabel(status: DevFolderValidationView['status']): string {
  if (status === 'ok') return 'OK';
  if (status === 'unsigned') return 'Unsigned';
  return 'Error';
}

function statusColor(status: DevFolderValidationView['status']): string {
  if (status === 'ok') return 'var(--ok, var(--text-strong))';
  if (status === 'unsigned') return 'var(--warning, var(--accent))';
  return 'var(--problem, var(--accent-strong))';
}

function modTitleOf(row: DevFolderValidationView): string {
  if (row.name && row.id) return `${row.name} (${row.id})`;
  return row.name ?? row.id ?? '—';
}

function buildStatusTable(results: readonly DevFolderValidationView[]): HTMLElement {
  const table = el(
    'table',
    'mods-dev-status-table',
    undefined,
    'width:100%;border-collapse:collapse;font-size:12px;margin-top:4px;',
  );
  table.setAttribute('data-testid', 'dev-folders-status-table');

  const thead = el('thead');
  const headRow = el('tr');
  const thStyle =
    'text-align:left;padding:6px 8px;border-bottom:1px solid var(--line-strong);color:var(--text-dim);font-weight:600;';
  for (const label of ['Mod', 'Folder', 'Status', 'Details']) {
    headRow.append(el('th', '', label, thStyle));
  }
  thead.append(headRow);
  table.append(thead);

  const tbody = el('tbody');
  const tdStyle = 'padding:6px 8px;border-bottom:1px solid var(--line);vertical-align:top;color:var(--text);';

  for (const row of results) {
    const tr = el('tr');
    tr.setAttribute('data-dev-folder', row.folder);
    tr.setAttribute('data-dev-status', row.status);

    const modCell = el('td', '', undefined, tdStyle);
    const modText = row.version ? `${modTitleOf(row)} v${row.version}` : modTitleOf(row);
    modCell.append(el('span', '', modText, 'font-weight:500;color:var(--text-strong);'));

    const folderCell = el(
      'td',
      '',
      row.folder,
      `${tdStyle}font-family:ui-monospace,SFMono-Regular,Menlo,monospace;word-break:break-all;`,
    );

    const statusCell = el('td', '', undefined, tdStyle);
    const tone = statusColor(row.status);
    const badge = el(
      'span',
      `mods-dev-badge mods-dev-badge-${row.status}`,
      statusLabel(row.status),
      `display:inline-block;padding:2px 8px;border-radius:999px;font-size:11px;font-weight:600;border:1px solid ${tone};color:${tone};background:var(--bg-field, var(--bg-app));`,
    );
    statusCell.append(badge);

    const detailCell = el('td', '', undefined, tdStyle);
    if (row.status === 'ok' && row.errors.length === 0) {
      detailCell.append(el('span', '', 'Valid & signed. Loaded for Editor, Preview, and Play with Mods.', 'color:var(--text-dim);'));
    } else if (row.status === 'unsigned' && row.errors.length === 0) {
      detailCell.append(
        el(
          'span',
          '',
          'Valid local dev mod (unsigned). Allowed only in Editor, Preview, and RFC1918 local servers.',
          'color:var(--text-dim);',
        ),
      );
    } else if (row.errors.length > 0) {
      if (row.status === 'unsigned') {
        detailCell.append(el('div', '', 'Unsigned (local-only):', 'color:var(--text-dim);margin-bottom:2px;'));
      }
      const list = el('ul', 'mods-dev-error-list', undefined, 'margin:0;padding-left:16px;color:var(--text);');
      for (const err of row.errors) {
        list.append(el('li', '', err, 'margin:2px 0;word-break:break-word;'));
      }
      detailCell.append(list);
    } else {
      detailCell.append(el('span', '', 'Validation failed with no details reported.', 'color:var(--text-dim);'));
    }

    tr.append(modCell, folderCell, statusCell, detailCell);
    tbody.append(tr);
  }

  table.append(tbody);
  return table;
}

export function createDevFoldersPanel(opts?: {
  onReloaded?: () => void;
}): DevFoldersPanelHandle {
  let disposed = false;
  let busy = false;
  let folders: string[] = [];
  let validations: DevFolderValidationView[] = [];
  let notice = '';
  let noticeTone: 'dim' | 'ok' | 'problem' = 'dim';

  const root = el(
    'section',
    'mods-dev-folders-panel',
    undefined,
    'display:flex;flex-direction:column;gap:8px;padding:12px;border-radius:6px;border:1px solid var(--line);background:var(--bg-panel);color:var(--text);',
  );
  root.setAttribute('role', 'region');
  root.setAttribute('aria-label', 'Dev Mod Folders');

  const header = el(
    'div',
    'mods-dev-folders-head',
    undefined,
    'display:flex;flex-wrap:wrap;align-items:center;justify-content:space-between;gap:8px;',
  );
  const title = el('h3', '', 'Dev Mod Folders', 'margin:0;font-size:14px;font-weight:600;color:var(--text-strong);');
  const actions = el('div', 'mods-dev-folders-actions', undefined, 'display:flex;flex-wrap:wrap;gap:8px;');

  const addBtn = el(
    'button',
    'mods-dev-add-btn',
    'Add Dev Folder…',
    'padding:4px 12px;border-radius:4px;border:1px solid var(--line-strong);background:var(--bg-hover);color:var(--text-strong);cursor:pointer;font-size:12px;',
  );
  addBtn.type = 'button';
  addBtn.setAttribute('data-testid', 'dev-folders-add');

  const reloadBtn = el(
    'button',
    'mods-dev-reload-btn',
    'Validate & Reload All',
    'padding:4px 12px;border-radius:4px;border:1px solid var(--accent-strong);background:var(--accent);color:var(--on-accent);cursor:pointer;font-size:12px;font-weight:600;',
  );
  reloadBtn.type = 'button';
  reloadBtn.setAttribute('data-testid', 'dev-folders-reload');

  actions.append(addBtn, reloadBtn);
  header.append(title, actions);

  const infoNote = el(
    'p',
    'mods-dev-folders-note',
    'Dev Mod Folders load directly from disk and run unsigned/local-only in Editor, Preview, and Play with Mods (RFC1918 local servers only — never allowed on public servers).',
    'margin:0;font-size:12px;color:var(--text-dim);line-height:1.4;',
  );

  const noticeEl = el('p', 'mods-dev-folders-status', '', 'margin:0;font-size:12px;min-height:16px;color:var(--text-dim);');
  noticeEl.setAttribute('role', 'status');
  noticeEl.setAttribute('data-testid', 'dev-folders-notice');

  const listWrap = el('div', 'mods-dev-folders-list', undefined, 'display:flex;flex-direction:column;gap:4px;');
  listWrap.setAttribute('data-testid', 'dev-folders-list');

  const tableWrap = el('div', 'mods-dev-folders-table-wrap');
  tableWrap.setAttribute('data-testid', 'dev-folders-results');

  root.append(header, infoNote, noticeEl, listWrap, tableWrap);

  const setNotice = (msg: string, tone: 'dim' | 'ok' | 'problem' = 'dim'): void => {
    notice = msg;
    noticeTone = tone;
    noticeEl.textContent = notice;
    if (noticeEl.style) {
      noticeEl.style.color =
        noticeTone === 'ok'
          ? 'var(--ok, var(--text-strong))'
          : noticeTone === 'problem'
            ? 'var(--problem, var(--accent-strong))'
            : 'var(--text-dim)';
    }
  };

  const renderFolders = (): void => {
    clearChildren(listWrap);
    if (folders.length === 0) {
      listWrap.append(
        el(
          'div',
          'mods-dev-folders-empty',
          'No dev mod folders configured yet. Click "Add Dev Folder…" to point Drydock at a local mod folder.',
          'padding:8px 10px;border-radius:4px;border:1px dashed var(--line);color:var(--text-dim);font-size:12px;',
        ),
      );
      return;
    }

    for (const folder of folders) {
      const row = el(
        'div',
        'mods-dev-folder-row',
        undefined,
        'display:flex;align-items:center;justify-content:space-between;gap:8px;padding:6px 8px;border-radius:4px;border:1px solid var(--line);background:var(--bg-field, var(--bg-app));',
      );
      row.setAttribute('data-folder-row', folder);

      const pathEl = el(
        'span',
        'mods-dev-folder-path',
        folder,
        'font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12px;color:var(--text);word-break:break-all;',
      );

      const removeBtn = el(
        'button',
        'mods-dev-remove-btn',
        'Remove',
        'padding:2px 8px;border-radius:4px;border:1px solid var(--line-strong);background:var(--bg-panel);color:var(--text);cursor:pointer;font-size:11px;flex-shrink:0;',
      );
      removeBtn.type = 'button';
      removeBtn.setAttribute('data-remove-folder', folder);
      removeBtn.setAttribute('aria-label', `Remove dev folder ${folder}`);
      removeBtn.addEventListener('click', () => {
        void handleRemove(folder);
      });

      row.append(pathEl, removeBtn);
      listWrap.append(row);
    }
  };

  const renderValidations = (): void => {
    clearChildren(tableWrap);
    if (validations.length === 0) return;
    tableWrap.append(buildStatusTable(validations));
  };

  const setBusy = (next: boolean): void => {
    busy = next;
    addBtn.disabled = next;
    reloadBtn.disabled = next;
  };

  const refresh = async (): Promise<void> => {
    if (disposed) return;
    const bridge = getModsBridge();
    if (!bridge?.listDevFolders) {
      folders = [];
      renderFolders();
      setNotice('Dev Mod Folders are unavailable in this window.', 'dim');
      return;
    }
    try {
      const listed = await bridge.listDevFolders();
      if (disposed) return;
      folders = [...listed];
      renderFolders();
      renderValidations();
    } catch (err) {
      if (disposed) return;
      setNotice(`Could not load dev mod folders: ${err instanceof Error ? err.message : String(err)}`, 'problem');
    }
  };

  const handleAdd = async (): Promise<void> => {
    if (disposed || busy) return;
    const bridge = getModsBridge();
    if (!bridge?.addDevFolder) {
      setNotice('Adding dev folders is unavailable in this window.', 'problem');
      return;
    }
    setBusy(true);
    try {
      const res = await bridge.addDevFolder();
      if (disposed) return;
      if (!res.ok) {
        if (res.reason && res.reason !== 'cancelled') {
          setNotice(res.reason, 'problem');
        }
        return;
      }
      folders = [...res.devFolders];
      if (res.validation) {
        const next = validations.filter((v) => v.folder !== res.validation!.folder);
        next.push(res.validation);
        validations = next;
      }
      renderFolders();
      renderValidations();
      if (res.validation?.status === 'error') {
        setNotice(`Added folder, but validation reported ${res.validation.errors.length} issue(s).`, 'problem');
      } else if (res.validation) {
        setNotice(`Added ${res.validation.folder} (${statusLabel(res.validation.status)}).`, 'ok');
      } else {
        setNotice('Added dev folder.', 'ok');
      }
      opts?.onReloaded?.();
    } catch (err) {
      if (disposed) return;
      setNotice(`Could not add dev folder: ${err instanceof Error ? err.message : String(err)}`, 'problem');
    } finally {
      if (!disposed) setBusy(false);
    }
  };

  const handleRemove = async (folder: string): Promise<void> => {
    if (disposed || busy) return;
    const bridge = getModsBridge();
    if (!bridge?.removeDevFolder) {
      setNotice('Removing dev folders is unavailable in this window.', 'problem');
      return;
    }
    setBusy(true);
    try {
      const res = await bridge.removeDevFolder(folder);
      if (disposed) return;
      if (!res.ok) {
        setNotice(res.reason ?? 'Could not remove dev folder.', 'problem');
        return;
      }
      folders = [...res.devFolders];
      validations = validations.filter((v) => v.folder !== folder);
      renderFolders();
      renderValidations();
      setNotice(`Removed ${folder}.`, 'dim');
      opts?.onReloaded?.();
    } catch (err) {
      if (disposed) return;
      setNotice(`Could not remove dev folder: ${err instanceof Error ? err.message : String(err)}`, 'problem');
    } finally {
      if (!disposed) setBusy(false);
    }
  };

  const handleReloadAll = async (): Promise<void> => {
    if (disposed || busy) return;
    const bridge = getModsBridge();
    if (!bridge?.validateDevFolders) {
      setNotice('Validation is unavailable in this window.', 'problem');
      return;
    }
    setBusy(true);
    try {
      const results = await bridge.validateDevFolders();
      if (disposed) return;
      validations = [...results];
      renderValidations();

      const okCount = validations.filter((r) => r.status === 'ok').length;
      const unsignedCount = validations.filter((r) => r.status === 'unsigned').length;
      const errorCount = validations.filter((r) => r.status === 'error').length;
      if (validations.length === 0) {
        setNotice('No dev mod folders to validate.', 'dim');
      } else if (errorCount > 0) {
        setNotice(
          `Validated ${validations.length} folder(s): ${okCount} OK, ${unsignedCount} Unsigned, ${errorCount} Error.`,
          'problem',
        );
      } else {
        setNotice(
          `Reloaded ${validations.length} folder(s): ${okCount} OK, ${unsignedCount} Unsigned.`,
          'ok',
        );
      }
      opts?.onReloaded?.();
    } catch (err) {
      if (disposed) return;
      setNotice(`Validation failed: ${err instanceof Error ? err.message : String(err)}`, 'problem');
    } finally {
      if (!disposed) setBusy(false);
    }
  };

  const onAddClick = (): void => {
    void handleAdd();
  };
  const onReloadClick = (): void => {
    void handleReloadAll();
  };

  addBtn.addEventListener('click', onAddClick);
  reloadBtn.addEventListener('click', onReloadClick);

  renderFolders();

  return {
    element: root,
    refresh,
    dispose: () => {
      if (disposed) return;
      disposed = true;
      addBtn.removeEventListener('click', onAddClick);
      reloadBtn.removeEventListener('click', onReloadClick);
    },
  };
}
