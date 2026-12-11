<script lang="ts">
  import { activeTab, fileTabs } from '$lib/stores/fileTabStore';
  import { pinnedItems, type PinnedItem } from '$lib/stores/pinnedStore';
  import { isSamePath } from './hooks/fileUtils';
  import { openWithDoubleClickAction } from './hooks/useFileActions';
  import FileIcon from '../ui/FileIcon.svelte';

  /**
   * Next to the address bar: the pin button pins or unpins the folder you're in,
   * and the arrow opens a list of everything pinned.
   */
  let open = $state(false);
  let anchor: HTMLDivElement | undefined = $state();
  let menuX = $state(0);
  let menuY = $state(0);

  const currentPath = $derived($activeTab?.path ?? '');
  const pinned = $derived(!!currentPath && $pinnedItems.some((p) => isSamePath(p.path, currentPath)));

  function toggleList() {
    if (!open && anchor) {
      const r = anchor.getBoundingClientRect();
      menuX = Math.max(8, r.right - 280);
      menuY = r.bottom + 4;
    }
    open = !open;
  }

  function folderOf(path: string) {
    const parent = path.split(/[\\/]/).slice(0, -1).join('\\');
    return parent.endsWith(':') ? parent + '\\' : parent;
  }

  function go(pin: PinnedItem) {
    open = false;
    fileTabs.updateActivePath(pin.is_dir ? pin.path : folderOf(pin.path));
  }

  function openFile(pin: PinnedItem) {
    open = false;
    openWithDoubleClickAction({ path: pin.path, name: pin.name, is_dir: false });
  }

  function onWindowDown(e: MouseEvent) {
    if (open && anchor && !anchor.contains(e.target as Node) && !(e.target as HTMLElement).closest('.pinned-menu')) {
      open = false;
    }
  }
</script>

<svelte:window onmousedown={onWindowDown} onkeydown={(e) => { if (open && e.key === 'Escape') open = false; }} />

<div class="pinned-button" bind:this={anchor}>
  <button
    class="pin-toggle"
    class:on={pinned}
    disabled={!currentPath}
    onclick={() => pinnedItems.toggle(currentPath, true)}
    title={pinned ? 'Unpin this folder' : 'Pin this folder'}
    aria-label={pinned ? 'Unpin this folder' : 'Pin this folder'}
    aria-pressed={pinned}
  >
    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
      <line x1="12" y1="17" x2="12" y2="22"></line>
      <path fill={pinned ? 'currentColor' : 'none'} d="M5 17h14v-1.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V6h1a2 2 0 0 0 0-4H8a2 2 0 0 0 0 4h1v4.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24Z"></path>
    </svg>
  </button>
  <button class="list" class:active={open} onclick={toggleList} title="Show pinned folders and files" aria-label="Show pinned folders and files" aria-expanded={open}>
    <svg width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" aria-hidden="true"><polyline points="6 9 12 15 18 9"></polyline></svg>
  </button>
</div>

{#if open}
  <div class="pinned-menu" style="left: {menuX}px; top: {menuY}px;" role="menu">
    <div class="menu-title">Pinned</div>
    {#if $pinnedItems.length === 0}
      <div class="empty">Nothing pinned yet. Click the pin button to pin this folder, or right-click a folder or file and choose Pin to Sidebar.</div>
    {:else}
      {#each $pinnedItems as pin (pin.path)}
        <div class="row">
          <button
            class="item"
            class:here={pin.is_dir && isSamePath(pin.path, currentPath)}
            role="menuitem"
            onclick={() => go(pin)}
            ondblclick={() => !pin.is_dir && openFile(pin)}
            title={pin.is_dir ? pin.path : `${pin.path}\nClick to show in folder, double-click to open`}
          >
            <FileIcon name={pin.name} isDir={pin.is_dir} />
            <span class="text">
              <span class="name">{pin.name}</span>
              <span class="path">{pin.path}</span>
            </span>
          </button>
          <button class="unpin" onclick={() => pinnedItems.unpin(pin.path)} title="Unpin" aria-label="Unpin {pin.name}">✕</button>
        </div>
      {/each}
    {/if}
  </div>
{/if}

<style>
  .pinned-button {
    display: flex;
    gap: 1px;
    background: var(--bg-input);
    border-radius: 4px;
    padding: 2px;
    flex-shrink: 0;
    -webkit-app-region: no-drag;
  }
  .pinned-button button {
    background: transparent;
    border: none;
    color: var(--text-muted);
    height: 18px;
    border-radius: 3px;
    cursor: pointer;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 0;
  }
  .pin-toggle { width: 24px; }
  .list { width: 16px; }
  .pinned-button button:hover:not(:disabled),
  .list.active { background: var(--hover-bg); color: var(--text-main); }
  /* Stays gold on hover too, so it reads as pinned. */
  .pinned-button button.pin-toggle.on { color: #f5b301; }
  .pin-toggle:disabled { opacity: 0.3; cursor: default; }

  .pinned-menu {
    position: fixed;
    z-index: 1000;
    width: 280px;
    max-height: 60vh;
    overflow-y: auto;
    background: var(--bg-panel);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
    padding: 4px;
  }
  .menu-title {
    padding: 6px 8px 4px;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.5px;
    text-transform: uppercase;
    color: var(--text-muted);
  }
  .empty {
    padding: 6px 8px 8px;
    font-size: 12px;
    color: var(--text-muted);
    line-height: 1.4;
  }
  .row { display: flex; align-items: center; border-radius: 4px; }
  .row:hover { background: var(--hover-bg); }
  .item {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    background: transparent;
    border: none;
    color: var(--text-main);
    text-align: left;
    cursor: pointer;
  }
  .item.here .name { color: #3b82f6; }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .name, .path { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .name { font-size: 13px; }
  .path { font-size: 11px; color: var(--text-muted); }
  .unpin {
    flex-shrink: 0;
    background: transparent;
    border: none;
    color: var(--text-muted);
    width: 22px;
    height: 22px;
    margin-right: 4px;
    border-radius: 3px;
    cursor: pointer;
    font-size: 11px;
    visibility: hidden;
  }
  .row:hover .unpin, .unpin:focus-visible { visibility: visible; }
  .unpin:hover { color: var(--text-main); background: var(--bg-input); }
</style>
