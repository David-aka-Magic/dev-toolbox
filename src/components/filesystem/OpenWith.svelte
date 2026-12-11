<script lang="ts">
  // Asks which app to open a file or folder in. Opened by setting openWithItem.
  import { invoke } from '@tauri-apps/api/core';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { tick, untrack } from 'svelte';
  import { openWithApps, openWithItem, type App, type OpenWithItem } from '$lib/stores/openWithStore';
  import Modal from '../ui/Modal.svelte';
  import { canOpenInEditor, openInApp, openInFileApp, openWithDefaultApp } from './hooks/useFileActions';

  /** Matches App in src-tauri/src/open_with.rs */
  type Editor = App & { icon: string | null; folders: boolean };
  /** Matches FileApp in src-tauri/src/open_with.rs */
  type FileApp = { id: string; name: string; icon: string | null; is_default: boolean };
  /** One line in the list. */
  type Choice = { id: string; name: string; icon: string | null; note?: string; open: (item: OpenWithItem) => void; remove?: () => void };

  const item = $derived($openWithItem);
  let choices = $state.raw<Choice[]>([]);
  let loading = $state(false);
  /** Whether every app is listed, and not only those for this type of file. */
  let all = $state(false);
  let list = $state<HTMLElement>();

  $effect(() => {
    if (!item) return;
    choices = [];
    all = item.is_dir;
    // Only when it's opened, not when an app is taken off the list.
    untrack(() => load(item, false));
  });

  const fromWindows = (app: FileApp): Choice => ({
    ...app,
    note: app.is_default ? 'Default' : undefined,
    open: app.is_default ? openWithDefaultApp : (opening) => openInFileApp(app, opening),
  });

  const fromEditor = (app: Editor): Choice => ({ id: app.path, name: app.name, icon: app.icon, open: (opening) => openInApp(app, opening) });

  async function addedByHand(): Promise<Choice[]> {
    return Promise.all(
      $openWithApps.added.map(async (app) => ({
        id: app.path,
        name: app.name,
        icon: await invoke<string | null>('app_icon', { path: app.path }).catch(() => null),
        open: (opening: OpenWithItem) => openInApp(app, opening),
        remove: () => {
          openWithApps.remove(app);
          choices = choices.filter((choice) => choice.id !== app.path);
        },
      })),
    );
  }

  const fileApps = (path: string, every: boolean) =>
    invoke<FileApp[]>('find_file_apps', { path, all: every }).then((apps) => apps.map(fromWindows)).catch(() => []);
  const editorApps = (folders: boolean) =>
    invoke<Editor[]>('find_editor_apps').then((apps) => apps.filter((app) => !folders || app.folders).map(fromEditor)).catch(() => []);

  let loads = 0;

  /** Windows knows the apps for a file. It has none for folders, so those get the code editors, like text files do too. */
  async function load(of: OpenWithItem, every: boolean) {
    const run = ++loads;
    loading = true;
    const editable = of.is_dir || (await canOpenInEditor(of));
    const groups = await Promise.all([
      of.is_dir ? [] : fileApps(of.path, false),
      editable ? editorApps(of.is_dir) : [],
      editable || every ? addedByHand() : [],
      every && !of.is_dir ? fileApps(of.path, true) : [],
    ]);
    if (run !== loads) return;
    const seen = new Set<string>();
    const found = groups.flat().filter(({ id }) => !seen.has(id.toLowerCase()) && seen.add(id.toLowerCase()));
    // A type of file that Windows has no apps for.
    if (!found.length && !every && !of.is_dir) return showAll();
    const had = choices.length;
    choices = found;
    loading = false;
    // On the first app, or the first of those that were added, for Enter and Tab.
    await tick();
    list?.querySelectorAll<HTMLElement>('.app')[had]?.focus();
  }

  function showAll() {
    all = true;
    if (item) load(item, true);
  }

  function close() {
    loads++;
    $openWithItem = null;
  }

  function choose(choice: Choice) {
    const opening = item;
    close();
    if (opening) choice.open(opening);
  }

  async function browse() {
    const opening = item;
    const path = await openDialog({ title: 'Choose an app', filters: [{ name: 'Apps', extensions: ['exe'] }] });
    if (typeof path !== 'string' || !opening) return;
    const app = { name: path.split(/[\\/]/).pop()!.replace(/\.exe$/i, ''), path };
    openWithApps.add(app);
    close();
    openInApp(app, opening);
  }

  const focus = (element: HTMLElement) => element.focus();

  // Keeps the keys of the file manager behind it, like Delete, from doing anything.
  function onkeydown(e: KeyboardEvent) {
    if (e.key !== 'Escape') e.stopPropagation();
  }
</script>

{#if item}
  <Modal open title="Open With" width="360px" on:close={close}>
    <div class="body" role="presentation" {onkeydown}>
      <p class="what" title={item.path}>{item.name}</p>
      <div class="list" tabindex="-1" bind:this={list} use:focus aria-busy={loading}>
        {#each choices as choice (choice.id)}
          <div class="line">
            <button class="app" title={choice.name} onclick={() => choose(choice)}>
              {#if choice.icon}
                <img class="icon" src={choice.icon} alt="" />
              {:else}
                <span class="icon letter" aria-hidden="true">{choice.name.slice(0, 1).toUpperCase()}</span>
              {/if}
              <span class="name">{choice.name}</span>
              {#if choice.note}<span class="badge">{choice.note}</span>{/if}
            </button>
            {#if choice.remove}
              <button class="remove" title="Take {choice.name} off this list" aria-label="Take {choice.name} off this list" onclick={choice.remove}>✕</button>
            {/if}
          </div>
        {/each}
        {#if loading}
          <p class="note">Looking for apps…</p>
        {:else if !choices.length}
          <p class="note">No apps were found for this. You can choose one below.</p>
        {/if}
      </div>
      <button class="app other" onclick={all ? browse : showAll}>
        <span class="icon letter" aria-hidden="true">…</span>
        <span class="name">{all ? 'Find an app on this computer' : 'More apps'}</span>
      </button>
    </div>
  </Modal>
{/if}

<style>
  .body { display: flex; flex-direction: column; gap: 10px; }
  .what { margin: 0; overflow: hidden; color: var(--text-muted); font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
  .list { display: flex; flex-direction: column; gap: 2px; max-height: min(330px, 50vh); overflow-y: auto; outline: none; }

  .app {
    display: flex;
    flex: none;
    align-items: center;
    gap: 10px;
    box-sizing: border-box;
    width: 100%;
    padding: 6px 8px;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-main);
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .app:hover { background: var(--hover-bg); }
  .app:focus-visible { outline: 2px solid var(--border-focus); outline-offset: -2px; }
  .other { border-top: 1px solid var(--border); border-radius: 0 0 5px 5px; padding-top: 10px; }

  .icon { box-sizing: border-box; flex: none; width: 26px; height: 26px; object-fit: contain; }
  .letter {
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-input);
    font-size: 12px;
    font-weight: 600;
    line-height: 24px;
    text-align: center;
  }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .badge { flex: none; margin-left: auto; padding: 1px 7px; border-radius: 9px; background: var(--selection); color: var(--text-muted); font-size: 11px; }
  .note { margin: 0; padding: 6px 8px; color: var(--text-muted); font-size: 12px; }

  .line { display: flex; flex: none; align-items: center; }
  .line .app { flex: 1; min-width: 0; }
  .remove { flex: none; width: 26px; height: 26px; padding: 0; border: none; border-radius: 4px; background: transparent; color: var(--text-muted); cursor: pointer; }
  .remove:hover { background: var(--hover-bg); color: var(--text-main); }
</style>
