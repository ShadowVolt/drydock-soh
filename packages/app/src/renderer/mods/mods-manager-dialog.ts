// SPDX-License-Identifier: MIT
// Mod Manager dialog (Tools > Mods...): Status & Launch bar, Installed mods with dynamic options[],
// Curated Catalog with plain-English `uses` labels, Advanced (managed folder, Dev Mod Folders,
// RFC1918 allowlist, log viewer), and .SoH bundled-pack prompt.
// (The 4 no-code Pack Builder modules remain parked in src/renderer/mods/ for a future standalone window.)
import './mods-manager.css';
import type { BundledPackView, ManagedModView, ModCatalogView, ModManagerStatus, ModsBridge } from '../../preload/mods-bridge';
import { compareSemver, type ModOption, type ModUse } from '../../shared/mods/protocol';
import { TEXT } from '../../shared/text';
import { createDevFoldersPanel } from './dev-folders-panel';

type TabKey = 'installed' | 'catalog' | 'advanced';

interface DisposableHandle {
  readonly element: HTMLElement;
  dispose: () => void;
}

interface ModsWindow {
  drydockMods?: ModsBridge;
}

export interface ModsManagerDialogOptions {
  getSelectedParts?: () => readonly unknown[];
  onReloaded?: () => void;
  onBundled?: (id: string) => void;
}

function getBridge(): ModsBridge | null {
  return (globalThis as unknown as ModsWindow).drydockMods ?? null;
}

function el<K extends keyof HTMLElementTagNameMap>(tag: K, className = '', text?: string): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

const EXTRA_USES_LABELS: Readonly<Partial<Record<ModUse, string>>> = {
  view: 'Camera and view overlays',
  starmap: 'Star map overlays',
  combat: 'Combat telemetry',
  music: 'Custom music playback',
  files: 'Selected local folder (read-only)',
};

function usesLabel(u: ModUse): string {
  const dict = TEXT.modsManager.catalog.uses as Readonly<Record<string, string>>;
  return dict[u] ?? EXTRA_USES_LABELS[u] ?? u;
}

function optionDefault(opt: ModOption): string {
  return opt.type === 'folder' ? '' : (opt.default ?? '');
}

function isOptionModified(item: ManagedModView, opt: ModOption): boolean {
  const current = item.options[opt.id] ?? '';
  if (opt.type === 'folder') return current !== '';
  return (item.options[opt.id] ?? optionDefault(opt)) !== optionDefault(opt);
}

function safeFolderStatus(value: string): string {
  if (!value) return 'Not set';
  if (value === 'true' || value === '1' || value === 'configured') return 'Folder selected';
  const base = value.split(/[\\/]/).filter((s) => s.length > 0).pop();
  return base ? `Folder selected: ${base}` : 'Folder selected';
}

function displayConflicts(list: readonly ManagedModView[]): ReadonlyArray<{ readonly kind: string; readonly mods: readonly ManagedModView[] }> {
  const byKind = new Map<string, ManagedModView[]>();
  for (const item of list) {
    if (!item.enabled || item.broken !== null || !item.manifest) continue;
    for (const d of item.manifest.displays) {
      const group = byKind.get(d.kind) ?? [];
      if (!group.some((m) => m.id === item.id)) group.push(item);
      byKind.set(d.kind, group);
    }
  }
  const conflicts: { kind: string; mods: ManagedModView[] }[] = [];
  for (const [kind, mods] of byKind) {
    if (mods.length >= 2) conflicts.push({ kind, mods });
  }
  conflicts.sort((a, b) => a.kind.localeCompare(b.kind));
  return conflicts;
}

function tabLabel(key: TabKey): string {
  return TEXT.modsManager.tabs[key];
}

export class ModsManagerDialog {
  private backdrop: HTMLElement | null = null;
  private tab: TabKey = 'installed';
  private status: ModManagerStatus | null = null;
  private catalog: ModCatalogView | null = null;
  private bundled: { readonly fileBytes: Uint8Array; readonly packs: readonly BundledPackView[] } | null = null;
  private statusNote = '';
  private clientBinaryPath = '';
  private bodyEl: HTMLElement | null = null;
  private launchBarEl: HTMLElement | null = null;
  private bannerEl: HTMLElement | null = null;
  private tabBtns = new Map<TabKey, HTMLButtonElement>();
  private configuringModId: string | null = null;
  private devFoldersHandle: DisposableHandle | null = null;
  private readonly bridge: ModsBridge | null;
  private readonly onClose?: () => void;
  private readonly opts: ModsManagerDialogOptions;

  constructor(bridge?: ModsBridge | null, onClose?: () => void, opts: ModsManagerDialogOptions = {}) {
    this.bridge = bridge ?? getBridge();
    this.onClose = onClose;
    this.opts = opts;
  }

  open(): void {
    if (this.backdrop) return;
    const t = TEXT.modsManager;
    const backdrop = el('div', 'mods-manager-backdrop');
    backdrop.setAttribute('role', 'dialog');
    backdrop.setAttribute('aria-modal', 'true');
    backdrop.setAttribute('aria-label', t.title);

    const dialog = el('div', 'mods-manager-dialog');
    const head = el('div', 'mods-manager-head');
    const title = el('h2', '', t.title);
    const closeBtn = el('button', '', t.close);
    closeBtn.type = 'button';
    closeBtn.addEventListener('click', () => this.close());
    head.append(title, closeBtn);

    const launchBar = el('div', 'mods-launch-bar');
    const banner = el('div', 'mods-bundled-banner');
    banner.hidden = true;

    const tabs = el('div', 'mods-tabs');
    for (const key of ['installed', 'catalog', 'advanced'] as const) {
      const btn = el('button', 'mods-tab-btn', tabLabel(key));
      btn.type = 'button';
      btn.dataset['tab'] = key;
      btn.addEventListener('click', () => {
        this.tab = key;
        this.configuringModId = null;
        this.renderTabs();
        this.renderBody();
      });
      this.tabBtns.set(key, btn);
      tabs.append(btn);
    }

    const body = el('div', 'mods-body');
    dialog.append(head, launchBar, banner, tabs, body);
    backdrop.append(dialog);
    backdrop.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') this.close();
    });
    backdrop.addEventListener('click', (e) => {
      if (e.target === backdrop) this.close();
    });

    this.backdrop = backdrop;
    this.launchBarEl = launchBar;
    this.bannerEl = banner;
    this.bodyEl = body;
    document.body.append(backdrop);

    this.renderTabs();
    void this.refresh();
  }

  close(): void {
    this.disposeDevFolders();
    this.backdrop?.remove();
    this.backdrop = null;
    this.bodyEl = null;
    this.launchBarEl = null;
    this.bannerEl = null;
    this.configuringModId = null;
    this.tabBtns.clear();
    this.onClose?.();
  }

  /** Shows the explicit install prompt banner for `.SoH` bundled packs; never auto-installs. */
  showBundledPacks(fileBytes: Uint8Array, packs: readonly BundledPackView[]): void {
    this.bundled = packs.length > 0 ? { fileBytes, packs } : null;
    this.renderBanner();
  }

  async refresh(): Promise<void> {
    if (!this.bridge) return;
    const [status, catalog] = await Promise.all([
      this.bridge.status(this.clientBinaryPath || undefined),
      this.bridge.catalog(),
    ]);
    this.status = status;
    this.catalog = catalog;
    if (!this.clientBinaryPath && status.clientBinaryPath) {
      this.clientBinaryPath = status.clientBinaryPath;
    }
    this.renderLaunchBar();
    this.renderBanner();
    this.renderBody();
  }

  private disposeDevFolders(): void {
    this.devFoldersHandle?.dispose();
    this.devFoldersHandle = null;
  }

  private renderTabs(): void {
    for (const [key, btn] of this.tabBtns) {
      btn.classList.toggle('active', key === this.tab);
      btn.setAttribute('aria-selected', String(key === this.tab));
    }
  }

  private renderLaunchBar(): void {
    const bar = this.launchBarEl;
    if (!bar) return;
    bar.replaceChildren();
    const t = TEXT.modsManager.launch;

    const statusWrap = el('div', 'mods-launch-status');
    const hookBadgeText = this.status?.hookInstalled
      ? this.status.hookVersion
        ? `${t.hookReady} (v${this.status.hookVersion})`
        : t.hookReady
      : t.hookMissing;
    const hookBadge = el(
      'span',
      `mods-badge ${this.status?.hookInstalled ? 'ok' : 'warn'}`,
      hookBadgeText,
    );
    statusWrap.append(hookBadge);

    const updateVer = this.status?.hookUpdateVersion;
    if (updateVer && this.bridge?.installHook) {
      const updateLabel = this.status?.hookInstalled
        ? `Update Mod Loader (v${updateVer})`
        : `Install Mod Loader (v${updateVer})`;
      const updateBtn = el('button', 'primary', updateLabel);
      updateBtn.type = 'button';
      updateBtn.dataset['action'] = 'install-hook';
      updateBtn.addEventListener('click', () => {
        if (!this.bridge?.installHook) return;
        updateBtn.disabled = true;
        this.statusNote = this.status?.hookInstalled ? 'Updating mod loader…' : 'Installing mod loader…';
        void this.bridge.installHook().then((res) => {
          this.statusNote = res.ok
            ? `Mod loader ready${res.version ? ` (v${res.version})` : ''}.`
            : (res.reason ?? 'Mod loader install failed.');
          void this.refresh();
        });
      });
      statusWrap.append(updateBtn);
    }

    if (this.status?.clientBuild) {
      const supported = this.status.buildSupported;
      const label =
        supported === true
          ? t.buildSupported
          : supported === false
            ? t.buildUnsupported(this.status.clientBuild.stampOrBuildId)
            : `${t.buildUnknown} (${this.status.clientBuild.stampOrBuildId})`;
      statusWrap.append(el('span', `mods-badge ${supported === true ? 'ok' : supported === false ? 'bad' : ''}`, label));
    }
    if (this.statusNote) {
      statusWrap.append(el('span', 'mods-note', this.statusNote));
    }

    const actions = el('div', 'mods-launch-status');
    const pathInput = el('input');
    pathInput.type = 'text';
    pathInput.placeholder = t.noClient;
    pathInput.value = this.clientBinaryPath;
    pathInput.title = this.clientBinaryPath;
    pathInput.addEventListener('change', () => {
      this.clientBinaryPath = pathInput.value.trim();
      pathInput.title = this.clientBinaryPath;
      void this.refresh();
    });

    const browseBtn = el('button', '', 'Browse…');
    browseBtn.type = 'button';
    browseBtn.dataset['action'] = 'pick-client';
    browseBtn.addEventListener('click', () => {
      if (!this.bridge?.pickClient) return;
      void this.bridge.pickClient().then((res) => {
        if (res.ok && res.path) {
          this.clientBinaryPath = res.path;
          void this.refresh();
        } else if (!res.cancelled && res.reason) {
          this.statusNote = res.reason;
          this.renderLaunchBar();
        }
      });
    });

    const playBtn = el('button', 'primary', t.playWithMods);
    playBtn.type = 'button';
    playBtn.addEventListener('click', () => void this.launch(false));
    actions.append(pathInput, browseBtn, playBtn);

    if (this.status?.buildSupported === false || !this.status?.hookInstalled) {
      const plainBtn = el('button', '', t.playWithoutMods);
      plainBtn.type = 'button';
      plainBtn.addEventListener('click', () => void this.launch(true));
      actions.append(plainBtn);
    }

    bar.append(statusWrap, actions);
  }

  private renderBanner(): void {
    const banner = this.bannerEl;
    if (!banner) return;
    if (!this.bundled || this.bundled.packs.length === 0) {
      banner.hidden = true;
      banner.replaceChildren();
      return;
    }
    const t = TEXT.modsManager.bundled;
    banner.hidden = false;
    banner.replaceChildren();

    const header = el('span', '', t.banner(this.bundled.packs.length));
    const btns = el('div', 'mods-launch-status');
    const installable = this.bundled.packs.filter((p) => p.status === 'missing' || p.status === 'outdated' || p.status === 'unsigned');

    if (installable.length > 0 && this.bridge) {
      const installBtn = el('button', 'primary', t.installSelected);
      installBtn.type = 'button';
      installBtn.addEventListener('click', () => {
        if (!this.bundled || !this.bridge) return;
        const ids = installable.map((p) => p.id);
        void this.bridge.installSohPacks(this.bundled.fileBytes, ids).then((res) => {
          this.statusNote = res.ok ? `Installed: ${res.installed.join(', ')}` : (res.reason ?? 'Install failed.');
          if (res.ok) {
            this.bundled = null;
            this.opts.onReloaded?.();
          }
          void this.refresh();
        });
      });
      btns.append(installBtn);
    }

    const dismissBtn = el('button', '', t.dismiss);
    dismissBtn.type = 'button';
    dismissBtn.addEventListener('click', () => {
      this.bundled = null;
      this.renderBanner();
    });
    btns.append(dismissBtn);

    const list = el('div', 'mods-bundled-list');
    for (const p of this.bundled.packs) {
      const row = el('div', 'mods-launch-status');
      row.append(
        el('strong', '', `${p.id} ${p.version}`),
        el('span', `mods-badge ${p.status === 'installed' ? 'ok' : p.status === 'invalid' ? 'bad' : 'warn'}`, t.status[p.status]),
      );
      if (p.why) row.append(el('span', 'mods-note', p.why));
      list.append(row);
    }

    banner.append(header, btns, list);
  }

  private renderBody(): void {
    const body = this.bodyEl;
    if (!body) return;
    if (this.tab !== 'advanced') {
      this.disposeDevFolders();
    }
    body.replaceChildren();
    if (this.tab === 'installed') this.renderInstalled(body);
    else if (this.tab === 'catalog') this.renderCatalog(body);
    else this.renderAdvanced(body);
  }

  private renderInstalled(body: HTMLElement): void {
    const t = TEXT.modsManager.installed;
    const list = this.status?.installed ?? [];
    if (this.configuringModId !== null) {
      const target = list.find((m) => m.id === this.configuringModId);
      if (target) {
        this.renderModConfig(body, target);
        return;
      }
      this.configuringModId = null;
    }
    if (list.length === 0) {
      body.append(el('p', 'mods-note', t.empty));
      return;
    }

    const catalogById = new Map((this.catalog?.entries ?? []).map((entry) => [entry.id, entry] as const));

    for (const item of list) {
      const card = el('div', 'mods-card');
      const head = el('div', 'mods-card-head');
      const left = el('div', 'mods-launch-status');
      const titleText = item.manifest ? `${item.manifest.name} (${item.manifest.version})` : item.id;
      left.append(el('span', 'mods-card-title', titleText));
      if (item.manifest) {
        left.append(el('span', 'mods-badge', item.manifest.kind === 'assets' ? t.kindAssets : t.kindMod));
      }
      if (item.source === 'kit') {
        left.append(el('span', 'mods-badge', t.sourceKit));
      } else if (item.source === 'dev') {
        left.append(el('span', 'mods-badge', t.sourceDev));
      }
      if (item.manifest?.default_enabled === false && !item.enabled) {
        left.append(el('span', 'mods-badge warn', t.optIn));
      }
      if (item.broken !== null) {
        left.append(el('span', 'mods-badge bad', t.broken(item.broken)));
      } else if (item.signed) {
        const signedText = item.signer ? `Signed: ${item.signer}` : t.signed;
        left.append(el('span', 'mods-badge ok', signedText));
      } else {
        left.append(el('span', 'mods-badge warn', t.unsigned));
      }

      const right = el('div', 'mods-launch-status');
      const toggleLabel = el('label', 'mods-option-field');
      const toggle = el('input');
      toggle.type = 'checkbox';
      toggle.checked = item.enabled;
      toggle.disabled = item.broken !== null;
      toggle.addEventListener('change', () => {
        if (!this.bridge) return;
        void this.bridge.setEnabled(item.id, toggle.checked).then(() => {
          this.opts.onReloaded?.();
          return this.refresh();
        });
      });
      toggleLabel.append(toggle, el('span', '', t.enabled));
      right.append(toggleLabel);

      const catalogEntry = item.manifest ? catalogById.get(item.id) : undefined;
      if (catalogEntry && item.manifest?.version && compareSemver(catalogEntry.version, item.manifest.version) > 0) {
        const updateBtn = el('button', 'primary', `Update v${catalogEntry.version}`);
        updateBtn.type = 'button';
        updateBtn.dataset['action'] = 'update-catalog-mod';
        updateBtn.dataset['modId'] = catalogEntry.id;
        updateBtn.disabled = !this.bridge?.installCatalogEntry;
        updateBtn.addEventListener('click', () => this.runCatalogInstall(catalogEntry.id, updateBtn, true));
        right.append(updateBtn);
      }

      if (item.manifest && item.manifest.options.length > 0) {
        const modCount = item.manifest.options.filter((opt) => isOptionModified(item, opt)).length;
        if (modCount > 0) {
          right.append(el('span', 'mods-badge warn', t.modifiedCount(modCount)));
        }
        const cfgBtn = el('button', '', t.configure);
        cfgBtn.type = 'button';
        cfgBtn.addEventListener('click', () => {
          this.configuringModId = item.id;
          this.renderBody();
        });
        right.append(cfgBtn);
      }

      if (item.source === undefined || item.source === 'managed') {
        const removeBtn = el('button', '', t.remove);
        removeBtn.type = 'button';
        removeBtn.addEventListener('click', () => {
          if (!this.bridge) return;
          void this.bridge.remove(item.id).then(() => {
            this.opts.onReloaded?.();
            return this.refresh();
          });
        });
        right.append(removeBtn);
      }
      head.append(left, right);
      card.append(head);

      if (item.manifest?.description) {
        card.append(el('p', 'mods-card-desc', item.manifest.description));
      }
      if (item.manifest?.default_enabled === false && !item.enabled && item.manifest.uses.length > 0) {
        const usesText = `${TEXT.modsManager.catalog.usesLabel}: ${item.manifest.uses.map(usesLabel).join(', ')}`;
        card.append(el('p', 'mods-note', usesText));
      }

      body.append(card);
    }

    const conflicts = displayConflicts(list);
    if (conflicts.length > 0) {
      const ownersCard = el('div', 'mods-card');
      ownersCard.dataset['section'] = 'display-owners';
      ownersCard.append(el('span', 'mods-card-title', 'Display Ownership Conflicts'));
      ownersCard.append(el('p', 'mods-card-desc', 'Choose which mod handles each display kind when multiple enabled mods provide it.'));
      const ownersList = el('div', 'mods-config-list');
      for (const conflict of conflicts) {
        const row = el('div', 'mods-config-row');
        const meta = el('div', 'mods-config-meta');
        meta.append(el('span', '', conflict.kind));
        const select = el('select');
        select.dataset['displayOwner'] = conflict.kind;
        select.setAttribute('aria-label', `Display owner for ${conflict.kind}`);
        select.append(new Option('Auto', ''));
        for (const candidate of conflict.mods) {
          select.append(new Option(`${candidate.manifest?.name ?? candidate.id} (${candidate.id})`, candidate.id));
        }
        select.value = this.status?.displayOwners?.[conflict.kind] ?? '';
        select.addEventListener('change', () => {
          if (!this.bridge?.setDisplayOwner) return;
          void this.bridge.setDisplayOwner(conflict.kind, select.value || null).then(() => {
            this.opts.onReloaded?.();
            return this.refresh();
          });
        });
        row.append(meta, select);
        ownersList.append(row);
      }
      ownersCard.append(ownersList);
      body.append(ownersCard);
    }
  }

  private renderModConfig(body: HTMLElement, item: ManagedModView): void {
    const t = TEXT.modsManager.installed;
    const head = el('div', 'mods-config-head');
    const left = el('div', 'mods-launch-status');
    const backBtn = el('button', '', t.backToList);
    backBtn.type = 'button';
    backBtn.addEventListener('click', () => {
      this.configuringModId = null;
      this.renderBody();
    });
    const titleText = item.manifest ? `${item.manifest.name} (${item.manifest.version})` : item.id;
    left.append(backBtn, el('span', 'mods-card-title', titleText));

    const right = el('div', 'mods-launch-status');
    const toggleLabel = el('label', 'mods-option-field');
    const toggle = el('input');
    toggle.type = 'checkbox';
    toggle.checked = item.enabled;
    toggle.disabled = item.broken !== null;
    toggle.addEventListener('change', () => {
      if (!this.bridge) return;
      void this.bridge.setEnabled(item.id, toggle.checked).then(() => {
        this.opts.onReloaded?.();
        return this.refresh();
      });
    });
    toggleLabel.append(toggle, el('span', '', t.enabled));
    right.append(toggleLabel);

    const options = item.manifest?.options ?? [];
    const modifiedOptions = options.filter((opt) => isOptionModified(item, opt));
    const resetBtn = el('button', '', t.resetDefaults);
    resetBtn.type = 'button';
    resetBtn.disabled = modifiedOptions.length === 0;
    resetBtn.addEventListener('click', () => {
      if (!this.bridge || modifiedOptions.length === 0) return;
      void modifiedOptions
        .reduce<Promise<unknown>>((chain, opt) => chain.then(() => this.bridge!.setOption(item.id, opt.id, optionDefault(opt))), Promise.resolve())
        .then(() => {
          this.opts.onReloaded?.();
          return this.refresh();
        });
    });
    right.append(resetBtn);
    head.append(left, right);
    body.append(head);

    if (item.manifest?.description) {
      body.append(el('p', 'mods-card-desc', item.manifest.description));
    }

    if (options.length === 0) {
      body.append(el('p', 'mods-note', t.noOptions));
      return;
    }

    const listWrap = el('div', 'mods-config-list');
    for (const opt of options) {
      const defVal = optionDefault(opt);
      const currentValue = item.options[opt.id] ?? defVal;
      const isModified = isOptionModified(item, opt);
      const row = el('div', 'mods-config-row');
      row.dataset['optionId'] = opt.id;
      row.dataset['rowType'] = opt.type ?? 'choice';
      const meta = el('div', 'mods-config-meta');
      meta.append(
        el('span', '', opt.name),
        el('span', `mods-badge ${isModified ? 'warn' : ''}`, isModified ? t.modified : t.defaultValue),
      );
      if (opt.type === 'folder') {
        const controls = el('div', 'mods-launch-status');
        const statusLabel = el('span', 'mods-note', safeFolderStatus(currentValue));
        statusLabel.dataset['folderStatus'] = opt.id;
        const chooseBtn = el('button', '', 'Choose Folder…');
        chooseBtn.type = 'button';
        chooseBtn.dataset['action'] = 'pick-option-folder';
        chooseBtn.dataset['optionId'] = opt.id;
        chooseBtn.addEventListener('click', () => {
          if (!this.bridge?.pickOptionFolder) return;
          void this.bridge.pickOptionFolder(item.id, opt.id).then((res) => {
            if (res.ok) {
              this.opts.onReloaded?.();
              return this.refresh();
            }
            if (!res.cancelled && res.reason) {
              this.statusNote = res.reason;
              this.renderLaunchBar();
            }
            return undefined;
          });
        });
        const clearBtn = el('button', '', 'Clear');
        clearBtn.type = 'button';
        clearBtn.dataset['action'] = 'clear-option-folder';
        clearBtn.dataset['optionId'] = opt.id;
        clearBtn.disabled = currentValue === '';
        clearBtn.addEventListener('click', () => {
          if (!this.bridge) return;
          void this.bridge.setOption(item.id, opt.id, '').then(() => {
            this.opts.onReloaded?.();
            return this.refresh();
          });
        });
        controls.append(statusLabel, chooseBtn, clearBtn);
        row.append(meta, controls);
      } else if (opt.type === 'pack-ref') {
        const select = el('select');
        select.dataset['optionType'] = 'pack-ref';
        select.dataset['optionId'] = opt.id;
        select.setAttribute('aria-label', opt.name);
        select.append(new Option('Default / Auto', ''));
        const matchingPacks = (this.status?.installed ?? []).filter(
          (m) =>
            m.broken === null &&
            m.manifest?.kind === 'assets' &&
            m.manifest.pack_type === opt.pack_type,
        );
        for (const pack of matchingPacks) {
          const label = pack.manifest?.name ?? pack.id;
          select.append(new Option(pack.signed ? label : `${label} (unsigned)`, pack.id));
        }
        if (currentValue && !matchingPacks.some((p) => p.id === currentValue)) {
          select.append(new Option(`${currentValue} (missing)`, currentValue));
        }
        select.value = currentValue;
        select.addEventListener('change', () => {
          if (!this.bridge) return;
          void this.bridge.setOption(item.id, opt.id, select.value).then(() => {
            this.opts.onReloaded?.();
            return this.refresh();
          });
        });
        row.append(meta, select);
      } else {
        const select = el('select');
        select.setAttribute('aria-label', opt.name);
        for (const choice of opt.choices) {
          select.append(new Option(choice.name, choice.value));
        }
        select.value = currentValue;
        select.addEventListener('change', () => {
          if (!this.bridge) return;
          void this.bridge.setOption(item.id, opt.id, select.value).then(() => {
            this.opts.onReloaded?.();
            return this.refresh();
          });
        });
        row.append(meta, select);
      }
      listWrap.append(row);
    }
    body.append(listWrap);
  }

  private runCatalogInstall(entryId: string, btn: HTMLButtonElement, isUpdate: boolean): void {
    if (!this.bridge?.installCatalogEntry) return;
    btn.disabled = true;
    this.statusNote = isUpdate ? `Updating ${entryId}…` : `Installing ${entryId}…`;
    this.renderLaunchBar();
    void this.bridge.installCatalogEntry(entryId).then((res) => {
      if (res.ok) {
        this.statusNote = res.previousVersion
          ? `Updated ${entryId} (v${res.previousVersion} → v${res.version ?? ''}).`
          : `Installed ${entryId}${res.version ? ` (v${res.version})` : ''}.`;
        this.opts.onReloaded?.();
      } else {
        this.statusNote = res.reason ?? (isUpdate ? `Failed to update ${entryId}.` : `Failed to install ${entryId}.`);
      }
      void this.refresh();
    });
  }

  private renderCatalog(body: HTMLElement): void {
    const t = TEXT.modsManager.catalog;
    const entries = this.catalog?.entries ?? [];
    if (this.catalog?.updated) {
      body.append(el('p', 'mods-note', t.updated(this.catalog.updated)));
    }
    if (entries.length === 0) {
      body.append(el('p', 'mods-note', t.empty));
      return;
    }
    const installedById = new Map((this.status?.installed ?? []).map((m) => [m.id, m] as const));

    for (const entry of entries) {
      const card = el('div', 'mods-card');
      const head = el('div', 'mods-card-head');
      const left = el('div', 'mods-launch-status');
      left.append(
        el('span', 'mods-card-title', `${entry.name} (${entry.version})`),
        el('span', 'mods-badge', entry.kind),
      );
      if (entry.preview) left.append(el('span', 'mods-badge ok', t.previewReady));

      const right = el('div', 'mods-launch-status');
      const instVer = installedById.get(entry.id)?.manifest?.version;
      if (!instVer) {
        const installBtn = el('button', 'primary', `Install (v${entry.version})`);
        installBtn.type = 'button';
        installBtn.dataset['action'] = 'install-catalog-mod';
        installBtn.dataset['modId'] = entry.id;
        installBtn.disabled = !this.bridge?.installCatalogEntry;
        installBtn.addEventListener('click', () => this.runCatalogInstall(entry.id, installBtn, false));
        right.append(installBtn);
      } else if (compareSemver(entry.version, instVer) > 0) {
        const updateBtn = el('button', 'primary', `Update (${instVer} → ${entry.version})`);
        updateBtn.type = 'button';
        updateBtn.dataset['action'] = 'update-catalog-mod';
        updateBtn.dataset['modId'] = entry.id;
        updateBtn.disabled = !this.bridge?.installCatalogEntry;
        updateBtn.addEventListener('click', () => this.runCatalogInstall(entry.id, updateBtn, true));
        right.append(updateBtn);
      } else {
        right.append(el('span', 'mods-badge ok', `Installed (v${instVer})`));
      }

      head.append(left, right);
      card.append(head, el('p', 'mods-card-desc', entry.description));

      if (entry.uses.length > 0) {
        const usesText = `${t.usesLabel}: ${entry.uses.map(usesLabel).join(', ')}`;
        card.append(el('p', 'mods-note', usesText));
      }
      body.append(card);
    }
  }

  private renderAdvanced(body: HTMLElement): void {
    const t = TEXT.modsManager.advanced;
    const folderGroup = el('div', 'mods-advanced-group');
    folderGroup.append(
      el('strong', '', t.folderLabel),
      el('p', 'mods-note', this.status?.managedDir ?? ''),
    );

    this.disposeDevFolders();
    const devPanel = createDevFoldersPanel({
      onReloaded: () => {
        this.opts.onReloaded?.();
        void this.refresh();
      },
    });
    this.devFoldersHandle = devPanel;

    const serversGroup = el('div', 'mods-advanced-group');
    serversGroup.append(el('strong', '', t.serversLabel), el('p', 'mods-note', t.serversHint));
    const textarea = el('textarea');
    textarea.value = (this.status?.servers ?? []).join('\n');
    const saveNote = el('span', 'mods-note', '');
    const saveBtn = el('button', '', t.saveServers);
    saveBtn.type = 'button';
    saveBtn.addEventListener('click', () => {
      if (!this.bridge) return;
      const lines = textarea.value
        .split(/\r?\n/)
        .map((s) => s.trim())
        .filter((s) => s !== '');
      void this.bridge.setServers(lines).then((res) => {
        saveNote.textContent = res.ok ? t.serversSaved : (res.reason ?? 'Failed to save allowlist.');
        if (res.ok) void this.refresh();
      });
    });
    const saveRow = el('div', 'mods-launch-status');
    saveRow.append(saveBtn, saveNote);
    serversGroup.append(textarea, saveRow);

    const privacyGroup = el('div', 'mods-advanced-group');
    privacyGroup.append(el('strong', '', 'Privacy'));
    const hideUnnamedLabel = el('label', 'mods-option-field');
    const hideUnnamedToggle = el('input');
    hideUnnamedToggle.type = 'checkbox';
    hideUnnamedToggle.dataset['field'] = 'hide-unnamed-systems';
    hideUnnamedToggle.checked = this.status?.hideUnnamedSystems === true;
    hideUnnamedToggle.addEventListener('change', () => {
      if (!this.bridge?.setHideUnnamedSystems) return;
      void this.bridge.setHideUnnamedSystems(hideUnnamedToggle.checked).then(() => {
        this.opts.onReloaded?.();
        return this.refresh();
      });
    });
    hideUnnamedLabel.append(hideUnnamedToggle, el('span', '', 'Hide unnamed star systems from mods'));
    privacyGroup.append(hideUnnamedLabel);

    let displayGroup: HTMLElement | null = null;
    if (this.status?.platform === 'linux') {
      displayGroup = el('div', 'mods-advanced-group');
      displayGroup.dataset['section'] = 'linux-display';
      displayGroup.append(el('strong', '', t.linuxDisplayLabel));
      const xwaylandLabel = el('label', 'mods-option-field');
      const xwaylandToggle = el('input');
      xwaylandToggle.type = 'checkbox';
      xwaylandToggle.dataset['field'] = 'use-xwayland';
      xwaylandToggle.checked = this.status.useXwayland === true;
      xwaylandToggle.addEventListener('change', () => {
        if (!this.bridge?.setUseXwayland) return;
        void this.bridge.setUseXwayland(xwaylandToggle.checked).then((res) => {
          if (!res.ok) {
            this.statusNote = res.reason ?? 'Failed to save XWayland setting.';
            this.renderLaunchBar();
          }
          return this.refresh();
        });
      });
      xwaylandLabel.append(xwaylandToggle, el('span', '', t.useXwayland));
      displayGroup.append(xwaylandLabel);
    }

    const logGroup = el('div', 'mods-advanced-group');
    const logHead = el('div', 'mods-card-head');
    logHead.append(el('strong', '', t.logLabel));
    const openLogBtn = el('button', '', t.openLog);
    openLogBtn.type = 'button';
    openLogBtn.addEventListener('click', () => {
      if (this.bridge) void this.bridge.openLog();
    });
    logHead.append(openLogBtn);

    const logLines = this.status?.logLines ?? [];
    const logBox = el('pre', 'mods-log-box', logLines.length > 0 ? logLines.join('\n') : t.logEmpty);
    logGroup.append(logHead, logBox);

    if (displayGroup) {
      body.append(folderGroup, devPanel.element, serversGroup, privacyGroup, displayGroup, logGroup);
    } else {
      body.append(folderGroup, devPanel.element, serversGroup, privacyGroup, logGroup);
    }
  }

  private async launch(allowWithoutMods: boolean): Promise<void> {
    if (!this.bridge) return;
    if (!this.clientBinaryPath && this.bridge.pickClient) {
      const picked = await this.bridge.pickClient();
      if (!picked.ok || !picked.path) return;
      this.clientBinaryPath = picked.path;
    }
    this.statusNote = TEXT.modsManager.launch.launching;
    this.renderLaunchBar();
    const res = await this.bridge.launch({
      ...(this.clientBinaryPath ? { clientBinaryPath: this.clientBinaryPath } : {}),
      allowWithoutMods,
    });
    this.statusNote = res.launched ? '' : (res.reason ?? 'Launch failed.');
    await this.refresh();
  }
}
