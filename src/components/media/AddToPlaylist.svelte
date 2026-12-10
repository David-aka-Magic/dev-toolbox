<script lang="ts">
  import { playlists, type Song } from '$lib/stores/playlistStore';
  import { isSamePath } from '../filesystem/hooks/fileUtils';
  import Modal from '../ui/Modal.svelte';

  /** Asks which playlist some songs should go in, or makes a new one for them. */
  let { songs, suggestedName = '', onclose }: { songs: Song[]; suggestedName?: string; onclose: () => void } = $props();

  // svelte-ignore state_referenced_locally
  let name = $state(suggestedName);

  const missingFrom = (has: Song[]) => songs.filter((song) => !has.some((s) => isSamePath(s.path, song.path))).length;

  function addTo(id: string) {
    playlists.add(id, songs);
    onclose();
  }

  function create(e: SubmitEvent) {
    e.preventDefault();
    if (name.trim()) addTo(playlists.create(name));
  }

  function focus(input: HTMLInputElement) {
    input.focus();
    input.select();
  }
</script>

<Modal open title={songs.length === 1 ? 'Add to Playlist' : `Add ${songs.length} Songs to Playlist`} width="380px" on:close={onclose}>
  <div class="body">
    <form onsubmit={create}>
      <input bind:value={name} use:focus placeholder="New playlist name" aria-label="New playlist name" maxlength="80" />
      <button class="create" disabled={!name.trim()}>Create</button>
    </form>
    {#if $playlists.length}
      <div class="list">
        {#each $playlists as playlist (playlist.id)}
          {@const missing = missingFrom(playlist.songs)}
          <button class="playlist" disabled={!missing} onclick={() => addTo(playlist.id)}>
            <span class="name">{playlist.name}</span>
            <span class="note">{missing ? `${playlist.songs.length} song${playlist.songs.length === 1 ? '' : 's'}` : 'Already added'}</span>
          </button>
        {/each}
      </div>
    {/if}
  </div>
</Modal>

<style>
  .body { display: flex; flex-direction: column; gap: 14px; }
  form { display: flex; gap: 8px; }
  input {
    flex: 1; min-width: 0; padding: 7px 10px; border: 1px solid var(--border); border-radius: 4px;
    background: var(--bg-input); color: var(--text-main); font-size: 13px;
  }
  input:focus { outline: none; border-color: var(--border-focus); }
  button { cursor: pointer; font-size: 13px; }
  button:disabled { opacity: 0.5; cursor: default; }
  .create { padding: 7px 14px; border: 1px solid var(--border-focus); border-radius: 4px; background: transparent; color: var(--text-main); }
  .create:hover:not(:disabled), .playlist:hover:not(:disabled) { background: var(--hover-bg); }
  .list { display: flex; flex-direction: column; max-height: 240px; overflow-y: auto; }
  .playlist {
    display: flex; flex: none; justify-content: space-between; gap: 12px; padding: 8px 10px;
    border: none; border-radius: 4px; background: transparent; color: var(--text-main); text-align: left;
  }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .note { flex: none; color: var(--text-muted); font-size: 12px; }
</style>
