<script lang="ts">
  import { playlists, type Song } from '$lib/stores/playlistStore';
  import { keyIsTaken } from '$lib/utils/viewerKeys';
  import { isSamePath, normalizePath } from '../filesystem/hooks/fileUtils';
  import AddToPlaylist from './AddToPlaylist.svelte';
  import AudioPlayer, { type Repeat } from './AudioPlayer.svelte';
  import PlaylistPanel from './PlaylistPanel.svelte';

  /** The player, with what comes next: the folder's other songs, or a playlist's. */
  let {
    src,
    path,
    filename,
    folder,
    folderSongs,
    startPlaylist = '',
    convert,
    onshow,
    position = $bindable(''),
    onedit,
  }: {
    src: string;
    path: string;
    filename: string;
    folder: string;
    folderSongs: Song[];
    /** The playlist it was opened from, if any. */
    startPlaylist?: string;
    convert: () => Promise<string>;
    /** Asks for another song to be given to this. */
    onshow: (song: Song) => void;
    /** Where it is in the list, such as "3 of 12". */
    position?: string;
    /** Opens the song in the sound editor. */
    onedit?: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let playlistId = $state(startPlaylist);
  // svelte-ignore state_referenced_locally
  let showList = $state(!!startPlaylist);
  let repeat = $state<Repeat>('off');
  let adding = $state<{ songs: Song[]; suggestedName?: string } | null>(null);

  const playlist = $derived($playlists.find((p) => p.id === playlistId));
  const songs = $derived(playlist ? playlist.songs : folderSongs);

  /** While shuffling, each song's place in the order, given out as songs turn up. */
  let places = $state.raw<Map<string, number> | null>(null);
  const order = $derived.by(() => {
    const given = places;
    if (!given) return songs;
    const place = (song: Song) => {
      const key = normalizePath(song.path);
      if (!given.has(key)) given.set(key, Math.random());
      return given.get(key)!;
    };
    return [...songs].sort((a, b) => place(a) - place(b));
  });

  /** A new random order, with this song first so that all the others are still to come. */
  const shuffleFrom = (first: string) => (places = new Map([[normalizePath(first), -1]]));

  const index = $derived(order.findIndex((song) => isSamePath(song.path, path)));
  /** If the song is taken off the list while it plays, the one that moved into its place is next. */
  let lastIndex = $state(-1);
  $effect(() => {
    if (index >= 0) lastIndex = index;
  });
  $effect(() => {
    const at = songs.findIndex((song) => isSamePath(song.path, path));
    position = at >= 0 && songs.length > 1 ? `${at + 1} of ${songs.length}` : '';
  });

  function neighbor(by: 1 | -1): Song | undefined {
    if (index < 0 && lastIndex < 0) return undefined;
    let at = index >= 0 ? index + by : by > 0 ? lastIndex : lastIndex - 1;
    if (repeat === 'all' && order.length) at = (at + order.length) % order.length;
    const song = order[at];
    return song && !isSamePath(song.path, path) ? song : undefined;
  }
  const previous = $derived(neighbor(-1));
  const next = $derived(neighbor(1));

  /** Whether this song came up by itself, and how many in a row couldn't be played. */
  let automatic = false;
  let failures = 0;

  function go(song: Song | undefined) {
    if (!song) return;
    automatic = false;
    failures = 0;
    onshow(song);
  }

  function onended() {
    if (!next) return;
    automatic = true;
    onshow(next);
  }

  /** One bad file shouldn't stop the music, but a whole list of them should. */
  function onfailed() {
    if (automatic && next && ++failures < order.length) onshow(next);
  }

  function pick(song: Song, from: string) {
    playlistId = from;
    if (places) shuffleFrom(song.path);
    go(song);
  }

  function onkeydown(e: KeyboardEvent) {
    if (e.ctrlKey || e.altKey || e.metaKey || keyIsTaken(e)) return;
    if ((e.target as HTMLElement).matches('select')) return;
    const key = e.key.toLowerCase();
    if (key === 'n') go(next);
    else if (key === 'p') go(previous);
    else return;
    e.preventDefault();
  }
</script>

<svelte:window {onkeydown} />

<AudioPlayer
  {src}
  {filename}
  {convert}
  bind:repeat
  loop={repeat === 'one' || (repeat === 'all' && order.length <= 1)}
  shuffle={!!places}
  onshuffle={() => (places ? (places = null) : shuffleFrom(path))}
  bind:showList
  onprevious={previous && (() => go(previous))}
  onnext={next && (() => go(next))}
  {onended}
  {onfailed}
  onplaying={() => (failures = 0)}
  {onedit}
>
  {#snippet list()}
    <PlaylistPanel
      {folder}
      {folderSongs}
      playingId={playlist?.id ?? ''}
      {path}
      onplay={pick}
      onadd={(songs, suggestedName) => (adding = { songs, suggestedName })}
    />
  {/snippet}
</AudioPlayer>

{#if adding}
  <AddToPlaylist songs={adding.songs} suggestedName={adding.suggestedName} onclose={() => (adding = null)} />
{/if}
