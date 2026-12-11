<script lang="ts">
  import { tick } from 'svelte';
  import { playlists, type Song } from '$lib/stores/playlistStore';
  import { settings } from '$lib/stores/settingsStore';
  import { confirmAction } from '$lib/utils/confirmDialog';
  import { getDisplayName, isSamePath } from '../filesystem/hooks/fileUtils';

  /** The list beside the player: the songs in the folder, or in one of the playlists. */
  let {
    folder,
    folderSongs,
    playingId,
    path,
    onplay,
    onadd,
  }: {
    folder: string;
    folderSongs: Song[];
    /** The playlist being played, or '' for the folder. */
    playingId: string;
    /** The song being played. */
    path: string;
    onplay: (song: Song, playlistId: string) => void;
    onadd: (songs: Song[], suggestedName?: string) => void;
  } = $props();

  let list: HTMLOListElement;

  /** The one being looked at, which needn't be the one being played. */
  // svelte-ignore state_referenced_locally
  let shownId = $state(playingId);
  const shown = $derived($playlists.find((p) => p.id === shownId));
  const songs = $derived(shown ? shown.songs : folderSongs);
  const isPlaying = (song: Song) => (shown?.id ?? '') === playingId && isSamePath(song.path, path);

  let renaming = $state(false);
  let newName = $state('');

  function startRenaming() {
    newName = shown?.name ?? '';
    renaming = true;
  }

  function finishRenaming(save: boolean) {
    if (!renaming) return;
    renaming = false;
    if (save && shown) playlists.rename(shown.id, newName);
  }

  function onrenamekey(e: KeyboardEvent) {
    // Not passed on, or Esc would close the whole window.
    e.stopPropagation();
    if (e.key === 'Enter') finishRenaming(true);
    else if (e.key === 'Escape') finishRenaming(false);
  }

  async function remove() {
    if (!shown) return;
    const { id, name } = shown;
    if (await confirmAction(`Delete the playlist "${name}"? The songs themselves are kept.`, { title: 'Delete Playlist', confirm: 'Delete' })) {
      playlists.remove(id);
    }
  }

  function focus(input: HTMLInputElement) {
    input.focus();
    input.select();
  }

  // ── Changing the order by dragging, or with Alt and the arrow keys ───────

  let dragged = $state<number | null>(null);
  let over = $state<number | null>(null);

  function ondrop(e: DragEvent, to: number) {
    e.preventDefault();
    if (shown && dragged !== null) playlists.move(shown.id, dragged, to);
    dragged = over = null;
  }

  async function onrowkey(e: KeyboardEvent, i: number) {
    if (!shown) return;
    let to = i;
    if (e.altKey && e.key === 'ArrowUp') playlists.move(shown.id, i, (to = Math.max(0, i - 1)));
    else if (e.altKey && e.key === 'ArrowDown') playlists.move(shown.id, i, (to = Math.min(songs.length - 1, i + 1)));
    else if (e.key === 'Delete') playlists.removeSong(shown.id, songs[i].path);
    else return;
    e.preventDefault();
    await tick();
    list.querySelectorAll<HTMLElement>('.song')[Math.min(to, songs.length - 1)]?.focus();
  }

  /** Keeps the song being played in view. */
  function follow(row: HTMLElement, playing: boolean) {
    const update = (is: boolean) => {
      if (is) row.scrollIntoView({ block: 'nearest' });
    };
    update(playing);
    return { update };
  }
</script>

<aside aria-label="Playlist">
  <header>
    {#if renaming}
      <input bind:value={newName} use:focus onkeydown={onrenamekey} onblur={() => finishRenaming(true)} aria-label="Playlist name" maxlength="80" />
    {:else}
      <select value={shown?.id ?? ''} onchange={(e) => (shownId = e.currentTarget.value)} aria-label="Playlist to show">
        <option value="">Folder: {folder}</option>
        {#each $playlists as playlist (playlist.id)}<option value={playlist.id}>{playlist.name}</option>{/each}
      </select>
    {/if}
    {#if shown}
      <button onclick={startRenaming} title="Rename playlist" aria-label="Rename playlist">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M12 20h9" /><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z" /></svg>
      </button>
      <button onclick={remove} title="Delete playlist" aria-label="Delete playlist">
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M3 6h18M8 6V4h8v2M6 6l1 14h10l1-14" /></svg>
      </button>
    {:else}
      <button disabled={!songs.length} onclick={() => onadd(songs, folder)} title="Add all of these to a playlist" aria-label="Add all of these to a playlist">
        <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M3 6h13M3 12h9M3 18h9M18 12v8M14 16h8" /></svg>
      </button>
    {/if}
  </header>

  <ol bind:this={list}>
    {#each songs as song, i (song.path)}
      <li
        class:playing={isPlaying(song)}
        class:above={over === i && dragged !== null && dragged > i}
        class:below={over === i && dragged !== null && dragged < i}
        draggable={!!shown}
        ondragstart={(e) => { dragged = i; e.dataTransfer?.setData('text/plain', song.name); }}
        ondragover={(e) => { if (dragged !== null) { e.preventDefault(); over = i; } }}
        ondrop={(e) => ondrop(e, i)}
        ondragend={() => (dragged = over = null)}
        use:follow={isPlaying(song)}
      >
        <button class="song" onclick={() => onplay(song, shown?.id ?? '')} onkeydown={(e) => onrowkey(e, i)} title={song.path} aria-current={isPlaying(song)}>
          <span class="number">{i + 1}</span>
          <span class="name">{getDisplayName({ name: song.name, is_dir: false }, $settings.fileShowExtensions)}</span>
        </button>
        {#if shown}
          <button class="action" onclick={() => playlists.removeSong(shown.id, song.path)} title="Remove from playlist" aria-label="Remove {song.name} from playlist">✕</button>
        {:else}
          <button class="action" onclick={() => onadd([song])} title="Add to playlist" aria-label="Add {song.name} to a playlist">+</button>
        {/if}
      </li>
    {:else}
      <li class="empty">{shown ? 'No songs yet. Right-click songs in the file explorer and choose Add to Playlist.' : 'No songs to show here.'}</li>
    {/each}
  </ol>
</aside>

<style>
  aside {
    display: flex; flex-direction: column; flex: none; width: min(280px, 45%); min-height: 0;
    border: 1px solid var(--border); border-radius: 6px; background: var(--bg-panel); overflow: hidden;
  }
  header { display: flex; align-items: center; gap: 2px; padding: 6px; border-bottom: 1px solid var(--border); }
  select, input {
    flex: 1; min-width: 0; box-sizing: border-box; height: 28px; padding: 4px 6px; border: 1px solid var(--border);
    border-radius: 4px; background: var(--bg-input); color: var(--text-main); font-size: 12px;
  }
  input:focus { outline: none; border-color: var(--border-focus); }
  button { border: none; background: transparent; color: var(--text-muted); cursor: pointer; }
  button:disabled { opacity: 0.35; cursor: default; }
  header button { display: flex; padding: 6px; border-radius: 4px; }
  header button:hover:not(:disabled), .action:hover { background: var(--hover-bg); color: var(--text-main); }
  ol { flex: 1; min-height: 0; margin: 0; padding: 4px; overflow-y: auto; list-style: none; }
  li { display: flex; align-items: center; border-radius: 4px; border-block: 2px solid transparent; }
  li:hover:not(.empty) { background-color: var(--hover-bg); }
  li.playing .song { color: var(--border-focus); font-weight: 600; }
  li.above { border-top-color: var(--border-focus); }
  li.below { border-bottom-color: var(--border-focus); }
  .song { flex: 1; min-width: 0; display: flex; gap: 8px; padding: 4px 6px; color: var(--text-main); font-size: 12px; text-align: left; }
  .number { flex: none; min-width: 18px; color: var(--text-muted); text-align: right; font-weight: 400; font-variant-numeric: tabular-nums; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .action { flex: none; width: 24px; height: 22px; margin-right: 2px; border-radius: 4px; opacity: 0; }
  li:hover .action, .action:focus-visible { opacity: 1; }
  .empty { padding: 8px; color: var(--text-muted); font-size: 12px; line-height: 1.5; }
</style>
