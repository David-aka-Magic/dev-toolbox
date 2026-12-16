<script lang="ts">
  import { tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  
  import { isSettingsOpen, settings, settingsSection } from '$lib/stores/settingsStore';
import { currentView } from '$lib/stores/viewStore';
  import { theme, themeOptions } from '$lib/stores/theme';
  import FfmpegSetup from './FfmpegSetup.svelte';
  import TeamServerSettings from './TeamServerSettings.svelte';
  import ThemeBuilder from './ThemeBuilder.svelte';
  import VaultColors from '../vault/VaultColors.svelte';
  import { viewMode, sortConfig } from '$lib/stores/viewModeStore';

  import Modal from '../ui/Modal.svelte';
  import SettingsSidebar, { SETTINGS_SECTIONS } from './SettingsSidebar.svelte';
  import Input from '../ui/forms/Input.svelte';
  import Select from '../ui/forms/Select.svelte';
  import Checkbox from '../ui/forms/Checkbox.svelte';
  import FolderPickerModal from '../editor/FolderPickerModal.svelte';
  import FontPicker from '../ui/forms/FontPicker.svelte';
  import {
    BACKUP_ITEMS,
    autoBusy,
    autoError,
    autoStatus,
    backUpAutomatically,
    backupWhen,
    lastSavedBackup,
    openBackupsFolder,
    pickBackup,
    refreshAutoStatus,
    restoreBackup,
    saveBackup,
    type PickedBackup,
  } from '$lib/services/dataBackup';
  import Range from '../ui/forms/Range.svelte';
  import { NOTE_COLORS, NOTE_COLOR_NAMES, NOTE_SIZES } from '$lib/stores/stickyNoteStore';
  import '../notes/notePaper.css';

  let activeSection = $state('general');
  let scrollContainer: HTMLElement | undefined = $state();
  let isManualScroll = $state(false);
  let cacheSize = $state('Calculating...');
  let isClearingCache = $state(false);
  let showFolderPicker = $state(false);
  let showVaultPicker = $state(false);
  let showBackupsPicker = $state(false);

  // The automatic backups, found again when their folder changes.
  $effect(() => {
    if (!$isSettingsOpen) return;
    void $settings.dataBackupPath;
    refreshAutoStatus();
  });

  function backupSize(bytes: number): string {
    if (bytes < 1024) return `${bytes} B`;
    if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
    return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
  }

  const EVERY_OPTIONS = [
    { value: 'daily', label: 'Every day' },
    { value: 'weekly', label: 'Every week' },
    { value: 'off', label: 'Off' },
  ];

  // Backing up and restoring by hand.
  const allItems = () => Object.fromEntries(BACKUP_ITEMS.map((i) => [i.id, true]));
  let saveChoice = $state<Record<string, boolean>>(allItems());
  let picked = $state<PickedBackup | null>(null);
  let restoreChoice = $state<Record<string, boolean>>({});
  let handBusy = $state<'saving' | 'choosing' | 'restoring' | null>(null);
  let handError = $state('');

  const chosen = (choice: Record<string, boolean>) => BACKUP_ITEMS.map((i) => i.id).filter((id) => choice[id]);

  async function busyWith(what: 'saving' | 'choosing' | 'restoring', work: () => Promise<unknown>) {
    handBusy = what;
    handError = '';
    try {
      await work();
    } catch (e) {
      handError = String(e);
    } finally {
      handBusy = null;
    }
  }

  const saveByHand = () => busyWith('saving', () => saveBackup(chosen(saveChoice)));

  const chooseBackup = () =>
    busyWith('choosing', async () => {
      const backup = await pickBackup();
      if (!backup) return;
      picked = backup;
      restoreChoice = Object.fromEntries(backup.items.map((id) => [id, true]));
    });

  const putBack = () => busyWith('restoring', async () => picked && restoreBackup(picked, chosen(restoreChoice)));

  
  const cursorOptions = [
    { value: 'block', label: 'Block █' },
    { value: 'bar', label: 'Line |' },
    { value: 'underline', label: 'Underline _' }
  ];

  const tabOptions = [
    { value: '2', label: '2 Spaces' },
    { value: '4', label: '4 Spaces' },
    { value: '8', label: '8 Spaces' }
  ];

  const wrapOptions = [
    { value: 'off', label: 'Off' },
    { value: 'on', label: 'On' },
    { value: 'wordWrapColumn', label: 'Word Wrap Column' }
  ];

  const viewModeOptions = [
    { value: 'grid', label: 'Grid' },
    { value: 'list', label: 'List' },
    { value: 'details', label: 'Details' }
  ];

  const sortFieldOptions = [
    { value: 'name', label: 'Name' },
    { value: 'size', label: 'Size' },
    { value: 'modified', label: 'Date Modified' },
    { value: 'type', label: 'Type' }
  ];

  const sortDirectionOptions = [
    { value: 'asc', label: 'Ascending' },
    { value: 'desc', label: 'Descending' }
  ];

  const doubleClickOptions = [
    { value: 'open', label: 'Open (navigate/default app)' },
    { value: 'preview', label: 'Preview in viewer' },
    { value: 'editor', label: 'Open in Editor' }
  ];

  const iconThemeOptions = [
    { value: 'material', label: 'Detailed (icon per file type)' },
    { value: 'minimal', label: 'Minimal (folder / file)' },
    { value: 'none', label: 'None (thumbnails only)' }
  ];
  
  const contentTypeOptions = [
    { value: 'application/json', label: 'JSON (application/json)' },
    { value: 'text/plain', label: 'Plain Text (text/plain)' },
    { value: 'application/x-www-form-urlencoded', label: 'Form URL Encoded' }
  ];

  const ganttZoomOptions = [
    { value: 'days',   label: 'Days' },
    { value: 'weeks',  label: 'Weeks' },
    { value: 'months', label: 'Months' },
  ];

  const noteSizeOptions = Object.entries(NOTE_SIZES).map(([value, { label }]) => ({ value, label }));

  const noteColorOptions = [
    { value: 'rotate', label: 'Go through the colors in turn' },
    ...NOTE_COLORS.map((value, i) => ({ value, label: NOTE_COLOR_NAMES[i] })),
  ];

  const ganttRowHeightOptions = [
    { value: 24, label: 'Compact (24px)' },
    { value: 32, label: 'Normal (32px)' },
    { value: 36, label: 'Comfortable (36px)' },
    { value: 40, label: 'Spacious (40px)' },
  ];

  $effect(() => {
    if ($isSettingsOpen) {
      let startSection = 'general';
      if ($currentView === 'editor')   startSection = 'editor';
      else if ($currentView === 'terminal') startSection = 'terminal';
      else if ($currentView === 'files') startSection = 'files';
      else if ($currentView === 'api')  startSection = 'api';
      else if ($currentView === 'planner') startSection = 'planner';
      else if ($currentView === 'time') startSection = 'time';
      else if ($currentView === 'gantt') startSection = 'gantt';
      else if ($currentView === 'notes') startSection = 'notes';
      else if ($currentView === 'vault') startSection = 'vault';
      
      activeSection = startSection;
      scrollToSection(startSection);
      loadCacheSize();
    }
  });

  // Asked for by name, such as from the command palette. This comes after the effect above,
  // so it has the last word on where Settings opens.
  $effect(() => {
    const requested = $settingsSection;
    if (requested && $isSettingsOpen) {
      $settingsSection = null;
      handleSidebarSelect(requested);
    }
  });

  async function loadCacheSize() {
    try {
      const sizeBytes = await invoke<number>('get_thumbnail_cache_size');
      cacheSize = formatBytes(sizeBytes);
    } catch (err) {
      cacheSize = 'Unknown';
    }
  }

  async function clearThumbnailCache() {
    isClearingCache = true;
    try {
      await invoke('clear_thumbnail_cache');
      cacheSize = '0 B';
    } catch (err) {
      console.error('Failed to clear cache:', err);
      alert('Failed to clear thumbnail cache: ' + err);
    } finally {
      isClearingCache = false;
    }
  }

  function formatBytes(bytes: number): string {
    if (bytes === 0) return '0 B';
    const k = 1024;
    const sizes = ['B', 'KB', 'MB', 'GB'];
    const i = Math.floor(Math.log(bytes) / Math.log(k));
    return parseFloat((bytes / Math.pow(k, i)).toFixed(1)) + ' ' + sizes[i];
  }

  function handleSidebarSelect(id: string) {
    isManualScroll = true;
    activeSection = id;
    scrollToSection(id);
    setTimeout(() => { isManualScroll = false; }, 500);
  }

  async function scrollToSection(id: string) {
    await tick();
    const element = document.getElementById(`section-${id}`);
    if (element && scrollContainer) {
      scrollContainer.scrollTo({ top: element.offsetTop - 16, behavior: 'smooth' });
    }
  }

  function handleScroll() {
    if (isManualScroll || !scrollContainer) return;
    const { scrollTop, scrollHeight, clientHeight } = scrollContainer;

    // The last section may be too short to ever reach the top, so the very end counts as it.
    if (scrollTop + clientHeight >= scrollHeight - 2) {
      activeSection = SETTINGS_SECTIONS[SETTINGS_SECTIONS.length - 1].id;
      return;
    }

    // The section at the top of the view: the last one that starts above this line.
    const line = scrollTop + 100;
    for (const { id } of SETTINGS_SECTIONS) {
      const el = document.getElementById(`section-${id}`);
      if (el && el.offsetTop <= line) activeSection = id;
    }
  }

  function moveNavItem(index: number, direction: -1 | 1) {
    const newIndex = index + direction;
    settings.update(s => {
      if (newIndex < 0 || newIndex >= s.navItems.length) return s;
      const items = [...s.navItems];
      [items[index], items[newIndex]] = [items[newIndex], items[index]];
      return { ...s, navItems: items };
    });
  }

  function toggleNavItem(index: number) {
    settings.update(s => {
      const items = [...s.navItems];
      const visibleCount = items.filter(it => it.visible).length;
      if (items[index].visible && visibleCount <= 1) return s;
      items[index] = { ...items[index], visible: !items[index].visible };
      return { ...s, navItems: items };
    });
  }

  $effect(() => {
    const items = $settings.navItems;
    if (!items) return;
    const current = items.find(it => it.id === $currentView);
    if (!current || !current.visible) {
      const firstVisible = items.find(it => it.visible);
      if (firstVisible) $currentView = firstVisible.id;
    }
  });

  function handleDefaultViewChange(e: Event) {
    const value = (e.target as HTMLSelectElement).value as 'grid' | 'list' | 'details';
    $settings.fileDefaultView = value;
    $viewMode = value;
  }

  function handleDefaultSortFieldChange(e: Event) {
    const value = (e.target as HTMLSelectElement).value as 'name' | 'size' | 'modified' | 'type';
    $settings.fileDefaultSortField = value;
    $sortConfig = { ...$sortConfig, field: value };
  }

  function handleDefaultSortDirectionChange(e: Event) {
    const value = (e.target as HTMLSelectElement).value as 'asc' | 'desc';
    $settings.fileDefaultSortDirection = value;
    $sortConfig = { ...$sortConfig, direction: value };
  }

  function openFolderPicker() {
    showFolderPicker = true;
  }

  function handleFolderSelect(event: CustomEvent<string>) {
    $settings.mediaScreenshotPath = event.detail;
    showFolderPicker = false;
  }

  function close() { $isSettingsOpen = false; }
</script>

{#if showBackupsPicker}
  <FolderPickerModal
    initialPath={$settings.dataBackupPath || $autoStatus?.folder || 'C:\\'}
    on:select={(e) => { $settings.dataBackupPath = e.detail; showBackupsPicker = false; }}
    on:cancel={() => showBackupsPicker = false}
  />
{/if}


{#if showVaultPicker}
  <FolderPickerModal
    initialPath={$settings.vaultPath || 'C:\\'}
    on:select={(e) => { $settings.vaultPath = e.detail; showVaultPicker = false; }}
    on:cancel={() => showVaultPicker = false}
  />
{/if}

{#if showFolderPicker}
  <FolderPickerModal 
    initialPath={$settings.mediaScreenshotPath || 'C:\\'}
    on:select={handleFolderSelect}
    on:cancel={() => showFolderPicker = false}
  />
{/if}

<Modal 
  open={$isSettingsOpen} 
  title="Settings" 
  width="min(980px, 94vw)"
  height="min(760px, 90vh)"
  on:close={close}
>
  <div class="settings-layout">
    
    <div class="sidebar-col">
      <SettingsSidebar 
        {activeSection}
        onSelect={handleSidebarSelect} 
      />
    </div>

    <div 
      class="content-col" 
      bind:this={scrollContainer}
      onscroll={handleScroll}
    >
      <!-- GENERAL -->
      <section id="section-general">
        <div class="section-header">
          <h3>General</h3>
          <p>Customize the look and feel of the toolkit.</p>
        </div>

        <Select 
          label="Color Theme" 
          options={$themeOptions} 
          bind:value={$theme} 
        />

        <FontPicker
          label="Font Family"
          bind:value={$settings.globalFontFamily}
        />

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Window</h4>

        <Checkbox label="Close button (X) minimizes to system tray" bind:checked={$settings.closeToTray} />
        <p class="hint">
          {#if $settings.closeToTray}
            Clicking X hides the window; it keeps running in the tray. Use the tray icon's "Quit" to exit.
          {:else}
            Clicking X quits the app.
          {/if}
        </p>

        <Checkbox label="Play a soft sound with pop-ups" bind:checked={$settings.popupSound} />

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Video and sound</h4>
        <FfmpegSetup />
      </section>

      <hr class="divider" />

      <!-- THEMES -->
      <section id="section-themes">
        <div class="section-header">
          <h3>Themes</h3>
          <p>Make your own color theme. Colors can follow a palette from Dev Utilities.</p>
        </div>
        <ThemeBuilder />
      </section>

      <hr class="divider" />

      <!-- TOOLBAR -->
      <section id="section-toolbar">
        <div class="section-header">
          <h3>Toolbar</h3>
          <p>Customize which tools appear in the navigation bar and their order. You can also hold a button in the bar and drag it up or down.</p>
        </div>

        {#each $settings.navItems as item, i}
          <div class="nav-item-row">
            <div class="nav-item-reorder">
              <button
                class="reorder-btn"
                onclick={() => moveNavItem(i, -1)}
                disabled={i === 0}
                title="Move up"
              >
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5">
                  <polyline points="18 15 12 9 6 15"></polyline>
                </svg>
              </button>
              <button
                class="reorder-btn"
                onclick={() => moveNavItem(i, 1)}
                disabled={i === $settings.navItems.length - 1}
                title="Move down"
              >
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5">
                  <polyline points="6 9 12 15 18 9"></polyline>
                </svg>
              </button>
            </div>
            <span class="nav-item-label">{item.label}</span>
            <label class="toggle" title={item.visible ? 'Hide from toolbar' : 'Show in toolbar'}>
              <input
                type="checkbox"
                checked={item.visible}
                onchange={() => toggleNavItem(i)}
              />
              <span class="toggle-track">
                <span class="toggle-thumb"></span>
              </span>
            </label>
          </div>
        {/each}

        <p class="hint">At least one tool must remain visible.</p>
      </section>

      <hr class="divider" />

      <!-- TERMINAL -->
      <section id="section-terminal">
        <div class="section-header">
          <h3>Terminal</h3>
          <p>Manage your integrated shell environment.</p>
        </div>

        <Input 
          label="Default Shell Path" 
          bind:value={$settings.termShellPath} 
        />

        <div class="row">
          <div class="half">
            <Input type="number" label="Font Size" bind:value={$settings.termFontSize} />
          </div>
          <div class="half">
            <Select label="Cursor Style" options={cursorOptions} bind:value={$settings.termCursorStyle} />
          </div>
        </div>
      </section>
      
      <hr class="divider" />

      <!-- FILE MANAGER -->
      <section id="section-files">
        <div class="section-header">
          <h3>File Manager</h3>
          <p>Control how files and folders are displayed.</p>
        </div>

        <h4 class="subsection-header">Display</h4>
        
        <div class="row">
          <div class="half">
            <div class="form-group">
              <label for="settings-file-default-view">Default View</label>
              <select id="settings-file-default-view" 
                class="select-input"
                value={$settings.fileDefaultView}
                onchange={handleDefaultViewChange}
              >
                {#each viewModeOptions as opt}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            </div>
          </div>
          <div class="half">
            <Select 
              label="Icon Theme" 
              options={iconThemeOptions} 
              bind:value={$settings.fileIconTheme}
            />
          </div>
        </div>

        <div class="row">
          <div class="half">
            <div class="form-group">
              <label for="settings-file-sort-field">Sort By</label>
              <select id="settings-file-sort-field" 
                class="select-input"
                value={$settings.fileDefaultSortField}
                onchange={handleDefaultSortFieldChange}
              >
                {#each sortFieldOptions as opt}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            </div>
          </div>
          <div class="half">
            <div class="form-group">
              <label for="settings-file-sort-direction">Sort Direction</label>
              <select id="settings-file-sort-direction" 
                class="select-input"
                value={$settings.fileDefaultSortDirection}
                onchange={handleDefaultSortDirectionChange}
              >
                {#each sortDirectionOptions as opt}
                  <option value={opt.value}>{opt.label}</option>
                {/each}
              </select>
            </div>
          </div>
        </div>

        <div class="slider-group">
          <label for="settings-file-grid-icon-size" class="slider-label">
            Grid Icon Size
            <span class="slider-value">{$settings.fileGridIconSize}px</span>
          </label>
          <input id="settings-file-grid-icon-size" 
            type="range" 
            min="32" 
            max="128" 
            step="8"
            bind:value={$settings.fileGridIconSize}
            class="slider"
          />
          <div class="slider-range">
            <span>32px</span>
            <span>128px</span>
          </div>
        </div>

        <Checkbox label="Show Hidden Files (like .env and AppData)" bind:checked={$settings.fileShowHidden} />
        <Checkbox label="Show File Extensions" bind:checked={$settings.fileShowExtensions} />
        
        <div class="spacer-sm"></div>

        <h4 class="subsection-header">Behavior</h4>

        <Select 
          label="Double-click Action" 
          options={doubleClickOptions} 
          bind:value={$settings.fileDoubleClickAction}
        />

        <div class="spacer-sm"></div>

        <h4 class="subsection-header">Start Location</h4>
        
        <Checkbox label="Remember last visited path" bind:checked={$settings.fileRememberLastPath} />
        
        {#if !$settings.fileRememberLastPath}
          <div class="indent-group">
            <Input 
              label="Default Start Path" 
              bind:value={$settings.fileDefaultStartPath}
              placeholder="C:\Users\YourName"
            />
          </div>
        {/if}

        <div class="spacer-sm"></div>

        <h4 class="subsection-header">Folder Size Calculation</h4>
        
        <Checkbox label="Show Git status dots" bind:checked={$settings.fileShowGitStatus} />
        <p class="hint">
          In Git repositories, files and folders get a dot: green for new, yellow for modified,
          red for deleted inside, orange for a merge conflict. Folders show what's inside them.
          Opening a file clears its dot; right-click → "Mark Changes as Seen" clears a file or
          a whole folder. A dot comes back when the file changes again.
        </p>

        <Checkbox label="Show folder size" bind:checked={$settings.fileShowFolderSize} />
        
        {#if $settings.fileShowFolderSize}
          <div class="indent-group">
            <div class="slider-group">
              <label for="settings-file-folder-size-threshold" class="slider-label">
                Skip calculation if folder has more than
                <span class="slider-value">{$settings.fileFolderSizeThreshold.toLocaleString()} files</span>
              </label>
              <input id="settings-file-folder-size-threshold" 
                type="range" 
                min="100" 
                max="10000" 
                step="100"
                bind:value={$settings.fileFolderSizeThreshold}
                class="slider"
              />
              <div class="slider-range">
                <span>100</span>
                <span>10,000</span>
              </div>
            </div>
            <p class="hint">Large folders will show "—" instead of calculating size to avoid slowdowns.</p>
          </div>
        {/if}

        <div class="spacer-sm"></div>

        <h4 class="subsection-header">Thumbnails & Previews</h4>

        <div class="slider-group">
          <label for="settings-file-thumbnail-size" class="slider-label">
            Thumbnail Size
            <span class="slider-value">{$settings.fileThumbnailSize}px</span>
          </label>
          <input id="settings-file-thumbnail-size" 
            type="range" 
            min="32" 
            max="128" 
            step="8"
            bind:value={$settings.fileThumbnailSize}
            class="slider"
          />
          <div class="slider-range">
            <span>32px</span>
            <span>128px</span>
          </div>
        </div>

        <div class="row">
          <div class="half">
            <div class="form-group">
              <label for="settings-file-max-concurrent-thumbnails">Max Concurrent Thumbnails</label>
              <input id="settings-file-max-concurrent-thumbnails" 
                type="number" 
                bind:value={$settings.fileMaxConcurrentThumbnails}
                min="1"
                max="20"
                class="number-input"
              />
            </div>
          </div>
          <div class="half">
            <div class="slider-group">
              <label for="settings-file-thumbnail-cache-size" class="slider-label">
                Cache Size Limit
                <span class="slider-value">{$settings.fileThumbnailCacheSize} MB</span>
              </label>
              <input id="settings-file-thumbnail-cache-size" 
                type="range" 
                min="50" 
                max="2000" 
                step="50"
                bind:value={$settings.fileThumbnailCacheSize}
                class="slider"
              />
              <div class="slider-range">
                <span>50 MB</span>
                <span>2 GB</span>
              </div>
            </div>
          </div>
        </div>

        <Checkbox label="Enable video hover preview" bind:checked={$settings.fileEnableVideoPreview} />
        <Checkbox label="Autoplay video previews" bind:checked={$settings.fileVideoAutoplay} />
        <p class="hint">
          Grid view only. Videos on screen play a short, muted clip. Each clip is made once
          and cached.
        </p>

        {#if $settings.fileVideoAutoplay}
          <div class="indent-group">
            <div class="slider-group">
              <label for="settings-file-video-max-playing" class="slider-label">
                Max videos playing at once
                <span class="slider-value">{$settings.fileVideoMaxPlaying}</span>
              </label>
              <input id="settings-file-video-max-playing"
                type="range"
                min="5"
                max="60"
                step="5"
                bind:value={$settings.fileVideoMaxPlaying}
                class="slider"
              />
              <div class="slider-range">
                <span>5</span>
                <span>60</span>
              </div>
            </div>
          </div>
        {/if}

        {#if $settings.fileEnableVideoPreview || $settings.fileVideoAutoplay}
          <div class="indent-group">
            <div class="row">
              <div class="half">
                <div class="slider-group">
                  <label for="settings-file-video-preview-duration" class="slider-label">
                    Preview Duration
                    <span class="slider-value">{$settings.fileVideoPreviewDuration}s</span>
                  </label>
                  <input id="settings-file-video-preview-duration" 
                    type="range" 
                    min="1" 
                    max="10" 
                    step="1"
                    bind:value={$settings.fileVideoPreviewDuration}
                    class="slider"
                  />
                </div>
              </div>
              <div class="half">
                <div class="slider-group">
                  <label for="settings-file-video-preview-resolution" class="slider-label">
                    Preview Resolution
                    <span class="slider-value">{$settings.fileVideoPreviewResolution}px</span>
                  </label>
                  <input id="settings-file-video-preview-resolution" 
                    type="range" 
                    min="80" 
                    max="480" 
                    step="40"
                    bind:value={$settings.fileVideoPreviewResolution}
                    class="slider"
                  />
                </div>
              </div>
            </div>

            <Checkbox label="Use hardware acceleration (GPU)" bind:checked={$settings.fileUseHardwareAccel} />
          </div>
        {/if}

        <div class="spacer-sm"></div>

        <div class="cache-actions">
          <div class="cache-info">
            <span class="cache-label">Thumbnail Cache</span>
            <span class="cache-value">{cacheSize}</span>
          </div>
          <button 
            class="btn-danger"
            onclick={clearThumbnailCache}
            disabled={isClearingCache}
          >
            {isClearingCache ? 'Clearing...' : 'Clear Thumbnail Cache'}
          </button>
        </div>

        <div class="spacer-sm"></div>

        <h4 class="subsection-header">Media Player</h4>

        <div class="form-group">
          <label for="settings-media-screenshot-path">Screenshot Save Path</label>
          <div class="path-input-group">
            <input id="settings-media-screenshot-path" 
              type="text" 
              class="text-input"
              bind:value={$settings.mediaScreenshotPath}
              placeholder="Leave empty to use browser download"
            />
            <button 
              class="browse-btn"
              onclick={openFolderPicker}
              title="Browse for folder"
            >
              📁
            </button>
          </div>
          <p class="hint">Screenshots will be saved to this folder. Leave empty to download via browser.</p>
        </div>

        <div class="slider-group">
          <label for="settings-media-default-volume" class="slider-label">
            Default Volume
            <span class="slider-value">{Math.round($settings.mediaDefaultVolume * 100)}%</span>
          </label>
          <input id="settings-media-default-volume" 
            type="range" 
            min="0" 
            max="1" 
            step="0.05"
            bind:value={$settings.mediaDefaultVolume}
            class="slider"
          />
          <div class="slider-range">
            <span>0%</span>
            <span>100%</span>
          </div>
        </div>
      </section>

      <hr class="divider" />

      <!-- EDITOR -->
      <section id="section-editor">
        <div class="section-header">
          <h3>Editor</h3>
          <p>Settings for code editing and viewing.</p>
        </div>
        
        <div class="row">
          <div class="half">
            <Input 
              type="number" 
              label="Font Size (px)" 
              bind:value={$settings.editorFontSize} 
            />
          </div>
          <div class="half">
            <Select 
              label="Tab Size" 
              options={tabOptions} 
              bind:value={$settings.editorTabSize}
            />
          </div>
        </div>
        
        <Select 
          label="Word Wrap" 
          options={wrapOptions} 
          bind:value={$settings.editorWordWrap}
        />
        
        <Checkbox 
          label="Show Line Numbers" 
          bind:checked={$settings.editorShowLineNumbers} 
        />
        
        <Checkbox 
          label="Auto-Save" 
          bind:checked={$settings.editorAutoSave} 
        />
        
        {#if $settings.editorAutoSave}
          <div class="indent-group">
            <Input 
              type="number" 
              label="Auto-Save Interval (seconds)" 
              bind:value={$settings.editorAutoSaveInterval} 
            />
          </div>
        {/if}
      </section>
        
      <hr class="divider" />
        
      <!-- API TESTER -->
      <section id="section-api">
        <div class="section-header">
          <h3>API Tester</h3>
          <p>Configure HTTP request behavior and defaults.</p>
        </div>
        
        <h4 class="subsection-header">Request Defaults</h4>
        
        <div class="row">
          <div class="half">
            <div class="form-group">
              <label for="settings-api-default-timeout">Default Timeout (ms)</label>
              <input id="settings-api-default-timeout" 
                type="number" 
                class="number-input"
                bind:value={$settings.apiDefaultTimeout}
                min="1000"
                max="300000"
                step="1000"
              />
            </div>
          </div>
          <div class="half">
            <Select 
              label="Default Content-Type" 
              options={contentTypeOptions} 
              bind:value={$settings.apiDefaultContentType}
            />
          </div>
        </div>
        
        <Checkbox 
          label="Follow redirects automatically" 
          bind:checked={$settings.apiFollowRedirects} 
        />
        
        <div class="spacer-sm"></div>
        
        <h4 class="subsection-header">Response Handling</h4>
        
        <Checkbox 
          label="Auto-format JSON responses" 
          bind:checked={$settings.apiAutoFormatJson} 
        />
        
        <div class="spacer-sm"></div>
        
        <h4 class="subsection-header">History</h4>
        
        <Checkbox 
          label="Save requests to history" 
          bind:checked={$settings.apiSaveToHistory} 
        />
        
        {#if $settings.apiSaveToHistory}
          <div class="indent-group">
            <div class="slider-group">
              <label for="settings-api-max-history-items" class="slider-label">
                Maximum history items
                <span class="slider-value">{$settings.apiMaxHistoryItems}</span>
              </label>
              <input id="settings-api-max-history-items" 
                type="range" 
                min="10" 
                max="200" 
                step="10"
                bind:value={$settings.apiMaxHistoryItems}
                class="slider"
              />
              <div class="slider-range">
                <span>10</span>
                <span>200</span>
              </div>
            </div>
          </div>
        {/if}
      </section>

      <hr class="divider" />

      <!-- PLANNER -->
      <section id="section-planner">
        <div class="section-header">
          <h3>Planner</h3>
          <p>Configure notifications and reminders for events and tasks.</p>
        </div>

        <h4 class="subsection-header">Notifications</h4>

        <Checkbox label="Enable desktop notifications" bind:checked={$settings.plannerNotificationsEnabled} />

        <div class="form-group">
          <label for="settings-planner-notify-minutes">Notify before event (minutes)</label>
          <input id="settings-planner-notify-minutes"
            type="number"
            class="number-input"
            bind:value={$settings.plannerNotifyMinutesBefore}
            min="1"
            max="60"
            disabled={!$settings.plannerNotificationsEnabled}
          />
        </div>
      </section>

      <hr class="divider" />

      <!-- TIME TRACKER -->
      <section id="section-time">
        <div class="section-header">
          <h3>Time Tracker</h3>
          <p>What the timer does while it runs.</p>
        </div>

        <div class="form-group">
          <label for="settings-time-idle">Ask about idle time after (minutes, 0 never asks)</label>
          <input id="settings-time-idle" type="number" class="number-input" bind:value={$settings.timeIdleMinutes} min="0" max="240" />
        </div>

        <Checkbox label="Windows notification when a focus time is up" bind:checked={$settings.timeFocusNotifications} />
      </section>

      <hr class="divider" />

      <!-- VAULT -->
      <section id="section-vault">
        <div class="section-header">
          <h3>Vault</h3>
          <p>Where your linked notes are kept.</p>
        </div>

        <div class="form-group">
          <label for="settings-vault-path">Vault folder</label>
          <div class="path-input-group">
            <input id="settings-vault-path"
              type="text"
              class="text-input"
              value={$settings.vaultPath}
              readonly
              placeholder="The Vault folder in Documents"
            />
            <button class="browse-btn" onclick={() => showVaultPicker = true} title="Browse for folder">📁</button>
            {#if $settings.vaultPath}
              <button class="browse-btn" onclick={() => $settings.vaultPath = ''} title="Go back to the Vault folder in Documents">✕</button>
            {/if}
          </div>
          <p class="hint">Changing this opens the folder you pick. Notes already in the old folder stay there.</p>
        </div>

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Text colors</h4>
        <VaultColors />

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Code blocks</h4>
        <Checkbox label="Run commands right away" bind:checked={$settings.vaultRunPressEnter} />
        <p class="hint">
          {#if $settings.vaultRunPressEnter}
            The Run button on a shell, Python or Lua code block runs it in a new terminal tab as soon as you click.
          {:else}
            The Terminal button on a shell, Python or Lua code block sets it up in a new terminal tab and waits for you to press Enter.
          {/if}
        </p>

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Backups</h4>
        <p class="hint">
          Vault notes are backed up with everything else. Choose how often in
          <button class="link-btn" onclick={() => handleSidebarSelect('data')}>Backups</button>.
        </p>
      </section>

      <hr class="divider" />

      <!-- STICKY NOTES -->
      <section id="section-notes">
        <div class="section-header">
          <h3>Sticky Notes</h3>
          <p>Choose how notes look and what new notes start with.</p>
        </div>

        <h4 class="subsection-header">Text</h4>

        <FontPicker label="Font" bind:value={$settings.notesFontFamily} />
        <Range label="Font Size" min={10} max={28} unit="px" bind:value={$settings.notesFontSize} />

        <div class="note-paper note-sample" style:background-color={NOTE_COLORS[0]}>
          <div class="note-paper-text">Call the dentist<br />npm run dev</div>
        </div>
        <p class="hint">Bigger text fits fewer words on a note. A note that ends up too full keeps all its text and shows "more...", and you can scroll it while editing.</p>

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">New Notes</h4>

        <div class="row">
          <div class="half">
            <Select label="Size" options={noteSizeOptions} bind:value={$settings.notesDefaultSize} />
          </div>
          <div class="half">
            <Select label="Color" options={noteColorOptions} bind:value={$settings.notesDefaultColor} />
          </div>
        </div>

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Board</h4>

        <Checkbox label="Tilt notes slightly on the board" bind:checked={$settings.notesTilt} />

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Commands</h4>

        <Checkbox label="Press Enter after sending a command to the terminal" bind:checked={$settings.notesPressEnter} />
        <p class="hint">
          {#if $settings.notesPressEnter}
            Commands open in a new terminal tab and run right away, all lines together.
          {:else}
            Commands open in a new terminal tab and wait for you to press Enter, then all their lines run together.
          {/if}
        </p>
      </section>

      <hr class="divider" />

      <!-- GANTT CHART -->
      <section id="section-gantt">
        <div class="section-header">
          <h3>Gantt Chart</h3>
          <p>Configure default behavior and appearance for the Gantt chart tool.</p>
        </div>

        <h4 class="subsection-header">Defaults</h4>

        <div class="row">
          <div class="half">
            <Select
              label="Default Zoom Level"
              options={ganttZoomOptions}
              bind:value={$settings.ganttDefaultZoom}
            />
          </div>
          <div class="half">
            <div class="form-group">
              <label for="settings-gantt-default-task-duration">Default Task Duration (days)</label>
              <input id="settings-gantt-default-task-duration"
                type="number"
                class="number-input"
                bind:value={$settings.ganttDefaultTaskDuration}
                min="1"
                max="365"
              />
            </div>
          </div>
        </div>

        <div class="form-group">
          <label for="settings-gantt-default-task-color">Default Task Color</label>
          <div class="color-row">
            <input id="settings-gantt-default-task-color" type="color" class="color-swatch-input" bind:value={$settings.ganttDefaultTaskColor} />
            <span class="color-hex">{$settings.ganttDefaultTaskColor}</span>
          </div>
        </div>

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Display</h4>

        <Select
          label="Row Height"
          options={ganttRowHeightOptions}
          bind:value={$settings.ganttRowHeight}
        />

        <Checkbox label="Show progress bars on task bars" bind:checked={$settings.ganttShowProgressBars} />
        <Checkbox label="Show weekends in day view" bind:checked={$settings.ganttShowWeekends} />
        <Checkbox label="Snap to grid when dragging" bind:checked={$settings.ganttSnapToGrid} />
      </section>

      <hr class="divider" />

      <!-- TEAM SERVER -->
      <section id="section-team">
        <div class="section-header">
          <h3>Team Server</h3>
          <p>Signing in to a toolkit-server, to sync between your computers and share projects with friends later.</p>
        </div>
        <TeamServerSettings />
      </section>

      <hr class="divider" />

      <!-- BACKUPS -->
      <section id="section-data">
        <div class="section-header">
          <h3>Backups</h3>
          <p>What's backed up and how often, and putting a backup back.</p>
        </div>

        <h4 class="subsection-header">Automatic backups</h4>
        <Checkbox label="Back up automatically" bind:checked={$settings.dataBackups} />
        <p class="hint">Each is only backed up when it has changed since its last backup.</p>

        <div class="backup-items" class:off={!$settings.dataBackups}>
          {#each BACKUP_ITEMS as item (item.id)}
            <div class="backup-item">
              <div class="backup-item-name">
                <span>{item.label}</span>
                {#if item.detail}<small>{item.detail}</small>{/if}
              </div>
              <select
                class="select-input"
                aria-label={`How often to back up ${item.label}`}
                bind:value={$settings.backupSchedule[item.id]}
                disabled={!$settings.dataBackups}
              >
                {#each EVERY_OPTIONS as option (option.value)}
                  <option value={option.value}>{option.label}</option>
                {/each}
              </select>
              <span class="backup-item-last">
                {#if $autoStatus?.lastByItem[item.id]}
                  Last {backupWhen($autoStatus.lastByItem[item.id])}
                {:else}
                  Not backed up yet
                {/if}
              </span>
            </div>
          {/each}
        </div>

        <div class="form-group">
          <label for="settings-data-backup-days">Keep backups for (days)</label>
          <input id="settings-data-backup-days"
            type="number"
            class="number-input"
            bind:value={$settings.dataBackupDays}
            min="0"
            max="3650"
          />
          <p class="hint">
            Older automatic backups are deleted, but the newest backup of each item is always kept. 0 keeps them all.
            Backups you save yourself are never deleted.
          </p>
        </div>

        <div class="form-group">
          <label for="settings-data-backup-path">Backups folder</label>
          <div class="path-input-group">
            <input id="settings-data-backup-path"
              type="text"
              class="text-input"
              value={$settings.dataBackupPath}
              readonly
              placeholder="The Dev Toolkit Backups folder in Documents"
            />
            <button class="browse-btn" onclick={() => showBackupsPicker = true} title="Browse for folder">📁</button>
            {#if $settings.dataBackupPath}
              <button class="browse-btn" onclick={() => $settings.dataBackupPath = ''} title="Go back to the Dev Toolkit Backups folder in Documents">✕</button>
            {/if}
          </div>
          <p class="hint">
            Not inside the vault. Another drive or a synced folder keeps them safe if this one fails. Older Vault
            backups from before are still in the Vault Backups folder in Documents.
          </p>
        </div>

        <div class="backup-actions">
          <button class="btn-plain" onclick={() => backUpAutomatically(true)} disabled={$autoBusy}>
            {$autoBusy ? 'Backing up…' : 'Back up now'}
          </button>
          <button class="btn-plain" onclick={() => openBackupsFolder().catch((e) => ($autoError = String(e)))}>Open backups folder</button>
        </div>
        {#if $autoError}
          <p class="hint backup-error">The last backup didn't work: {$autoError}</p>
        {:else if $autoStatus?.latest}
          <p class="hint">
            Last backup {backupWhen($autoStatus.latest.made)}, {backupSize($autoStatus.latest.bytes)}.
            {$autoStatus.count} {$autoStatus.count === 1 ? 'backup' : 'backups'} kept.
          </p>
        {:else}
          <p class="hint">No backups yet.</p>
        {/if}

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Save a backup</h4>
        <p class="hint">Save some or all of it to a file of your own, anywhere. Saved passwords stay in Windows Credential Manager and aren't included.</p>
        <div class="backup-checks">
          {#each BACKUP_ITEMS as item (item.id)}
            <Checkbox label={item.label} bind:checked={saveChoice[item.id]} />
          {/each}
        </div>
        <div class="backup-actions">
          <button class="btn-plain" onclick={saveByHand} disabled={!!handBusy || !chosen(saveChoice).length}>
            {handBusy === 'saving' ? 'Saving…' : 'Save a backup…'}
          </button>
        </div>
        {#if $lastSavedBackup && !handError}
          <p class="hint">Saved to {$lastSavedBackup.path}, {backupSize($lastSavedBackup.bytes)}.</p>
        {/if}

        <div class="spacer-sm"></div>
        <h4 class="subsection-header">Restore</h4>
        {#if picked}
          <p class="hint">
            The backup of {backupWhen(picked.made)}. Tick what to put back; the rest is left as it is. Each is put back
            exactly as it was then, so changes made since are lost. A backup of how they are now is made first.
          </p>
          <div class="backup-checks">
            {#each BACKUP_ITEMS.filter((i) => picked?.items.includes(i.id)) as item (item.id)}
              <Checkbox label={item.label} bind:checked={restoreChoice[item.id]} />
            {/each}
          </div>
          {#if restoreChoice.vault}
            <p class="hint">Vault notes made since then are removed, and changed ones go back to how they were.</p>
          {/if}
          <div class="backup-actions">
            <button class="btn-danger" onclick={putBack} disabled={!!handBusy || !chosen(restoreChoice).length}>
              {handBusy === 'restoring' ? 'Restoring…' : 'Put back'}
            </button>
            <button class="btn-plain" onclick={() => (picked = null)} disabled={!!handBusy}>Cancel</button>
          </div>
        {:else}
          <p class="hint">Pick a backup, then choose what to put back from it.</p>
          <div class="backup-actions">
            <button class="btn-plain" onclick={chooseBackup} disabled={!!handBusy}>
              {handBusy === 'choosing' ? 'Opening…' : 'Restore from a backup…'}
            </button>
          </div>
        {/if}
        {#if handError}
          <p class="hint backup-error">{handError}</p>
        {/if}
      </section>

    </div>
  </div>

  <div slot="footer">
    <button class="btn-save" onclick={close}>Done</button>
  </div>
</Modal>

<style>
  .settings-layout { display: flex; margin: -20px; width: calc(100% + 40px); height: calc(100% + 40px); }
  .sidebar-col { width: 190px; background: var(--bg-panel); border-right: 1px solid var(--border); flex-shrink: 0; overflow-y: auto; scrollbar-width: thin; scrollbar-color: var(--border) transparent; }
  .content-col { flex: 1; min-width: 0; padding: 28px 32px; overflow-x: hidden; overflow-y: auto; position: relative; display: flex; flex-direction: column; gap: 10px; }
  .content-col::-webkit-scrollbar { width: 10px; }
  .content-col::-webkit-scrollbar-track { background: transparent; }
  .content-col::-webkit-scrollbar-thumb { background-color: var(--border); border-radius: 5px; border: 2px solid var(--bg-header); }
  .content-col::-webkit-scrollbar-thumb:hover { background-color: var(--text-muted); }
  section { width: 100%; max-width: 720px; margin-bottom: 20px; display: flex; flex-direction: column; flex-shrink: 0; gap: 15px; }
  
  .divider { width: 100%; max-width: 720px; border: 0; border-top: 1px solid var(--border); margin: 16px 0 24px; opacity: 0.5; flex-shrink: 0; }
  
  .spacer-sm { height: 10px; }
  
  .section-header { margin-bottom: 10px; }
  .section-header h3 { margin: 0 0 5px 0; font-size: 1.2rem; font-weight: 600; }
  .section-header p { margin: 0; color: var(--text-muted); font-size: 0.9rem; }
  
  .subsection-header { 
    margin: 10px 0 5px 0; 
    font-size: 0.85rem; 
    font-weight: 600; 
    color: var(--text-muted); 
    text-transform: uppercase; 
    letter-spacing: 0.5px;
  }
  
  .row { display: flex; flex-wrap: wrap; gap: 15px 20px; width: 100%; }
  .half { flex: 1 1 200px; min-width: 0; }
  
  .slider-group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .slider-label {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 0.9rem;
    color: var(--text-main);
  }

  .slider-value {
    font-weight: 600;
    color: var(--border-focus);
    font-family: monospace;
  }

  .slider {
    width: 100%;
    height: 6px;
    border-radius: 3px;
    background: var(--bg-main);
    outline: none;
    -webkit-appearance: none;
    appearance: none;
  }

  .slider::-webkit-slider-thumb {
    -webkit-appearance: none;
    appearance: none;
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--border-focus);
    cursor: pointer;
    border: 2px solid var(--bg-header);
    transition: transform 0.1s;
  }

  .slider::-webkit-slider-thumb:hover {
    transform: scale(1.1);
  }

  .slider::-moz-range-thumb {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    background: var(--border-focus);
    cursor: pointer;
    border: 2px solid var(--bg-header);
  }

  .slider-range {
    display: flex;
    justify-content: space-between;
    font-size: 0.75rem;
    color: var(--text-muted);
  }

  .indent-group {
    margin-left: 24px;
    padding-left: 12px;
    border-left: 2px solid var(--border);
  }

  .hint {
    font-size: 0.8rem;
    color: var(--text-muted);
    margin: 4px 0 0 0;
  }
  
  button { padding: 8px 16px; border-radius: 4px; cursor: pointer; font-weight: 500; border: none; font-size: 0.9rem; }
  .btn-save { background: var(--border-focus); color: var(--accent-text); }

  .note-sample { width: 240px; height: auto; min-height: 90px; }
  .note-sample .note-paper-text { overflow: visible; }

  .form-group { display: flex; flex-direction: column; gap: 8px; width: 100%; }
  .form-group label { font-size: 0.85rem; font-weight: 500; color: var(--text-main); }
  
  .number-input, .select-input, .text-input {
    background: var(--bg-main);
    border: 1px solid var(--border);
    color: var(--text-main);
    padding: 10px;
    border-radius: 4px;
    outline: none;
    font-family: inherit;
    font-size: 0.9rem;
    transition: border-color 0.2s;
    width: 100%;
    box-sizing: border-box;
  }
  
  .number-input:focus, .select-input:focus, .text-input:focus { border-color: var(--border-focus); }
  .select-input { cursor: pointer; }

  .path-input-group {
    display: flex;
    gap: 8px;
  }

  .path-input-group .text-input {
    flex: 1;
  }

  .browse-btn {
    background: var(--bg-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 0 12px;
    cursor: pointer;
    font-size: 16px;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: all 0.2s;
  }

  .browse-btn:hover {
    background: var(--hover-bg);
    border-color: var(--border-focus);
  }

  .cache-actions {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 12px;
    background: var(--bg-main);
    border-radius: 6px;
    border: 1px solid var(--border);
  }

  .cache-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .cache-label {
    font-size: 0.8rem;
    color: var(--text-muted);
  }

  .cache-value {
    font-size: 1rem;
    font-weight: 600;
    color: var(--text-main);
    font-family: monospace;
  }

  .backup-actions { display: flex; gap: 8px; margin-top: 4px; }
  .btn-plain {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    font-size: 0.85rem;
  }
  .btn-plain:hover:not(:disabled) { border-color: var(--border-focus); }
  .btn-plain:disabled { opacity: 0.6; cursor: default; }
  .backup-error { color: #f85149; }
  .link-btn { padding: 0; background: none; border: none; color: var(--border-focus); font-size: inherit; text-decoration: underline; }

  .backup-items { display: flex; flex-direction: column; gap: 6px; margin: 6px 0 14px; }
  .backup-items.off { opacity: 0.6; }
  .backup-item { display: grid; grid-template-columns: 1fr 140px 150px; gap: 12px; align-items: center; }
  .backup-item-name { display: flex; flex-direction: column; min-width: 0; font-size: 0.9rem; }
  .backup-item-name small { color: var(--text-muted); font-size: 0.75rem; }
  .backup-item .select-input { padding: 6px 8px; }
  .backup-item-last { color: var(--text-muted); font-size: 0.78rem; }
  .backup-checks { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px 16px; margin: 8px 0; }

  .btn-danger {
    background: #dc2626;
    color: white;
    padding: 8px 16px;
    border: none;
    border-radius: 4px;
    cursor: pointer;
    font-size: 0.85rem;
    font-weight: 500;
    transition: background 0.2s;
  }

  .btn-danger:hover:not(:disabled) {
    background: #b91c1c;
  }

  .btn-danger:disabled {
    opacity: 0.6;
    cursor: not-allowed;
  }

  /* Toolbar section */
  .nav-item-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    background: var(--bg-main);
    border: 1px solid var(--border);
    border-radius: 6px;
  }

  .nav-item-reorder {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .reorder-btn {
    background: transparent;
    border: 1px solid var(--border);
    border-radius: 3px;
    color: var(--text-muted);
    cursor: pointer;
    padding: 2px 4px;
    display: flex;
    align-items: center;
    justify-content: center;
    transition: all 0.15s;
    line-height: 1;
  }

  .reorder-btn:hover:not(:disabled) {
    background: var(--hover-bg);
    color: var(--text-main);
    border-color: var(--border-focus);
  }

  .reorder-btn:disabled {
    opacity: 0.25;
    cursor: not-allowed;
  }

  .nav-item-label {
    flex: 1;
    font-size: 0.95rem;
    color: var(--text-main);
  }

  /* Toggle switch */
  .toggle {
    display: flex;
    align-items: center;
    cursor: pointer;
    user-select: none;
  }

  .toggle input {
    display: none;
  }

  .toggle-track {
    width: 36px;
    height: 20px;
    background: var(--border);
    border-radius: 10px;
    position: relative;
    transition: background 0.2s;
  }

  .toggle input:checked + .toggle-track {
    background: var(--border-focus);
  }

  .toggle-thumb {
    position: absolute;
    top: 3px;
    left: 3px;
    width: 14px;
    height: 14px;
    background: white;
    border-radius: 50%;
    transition: transform 0.2s;
  }

  .toggle input:checked + .toggle-track .toggle-thumb {
    transform: translateX(16px);
  }

  /* Gantt color input */
  .color-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .color-swatch-input {
    width: 40px;
    height: 34px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: none;
    cursor: pointer;
    padding: 2px;
  }
  .color-hex {
    font-family: monospace;
    font-size: 0.88rem;
    color: var(--text-muted);
  }
</style>