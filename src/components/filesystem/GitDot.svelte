<script lang="ts">
  import { gitDecorations, decorationFor, type GitDecoration } from '$lib/stores/gitDecorationStore';
  import { settings } from '$lib/stores/settingsStore';

  /**
   * A small colored dot showing an item's Git state. Folders show the strongest
   * state of anything inside them. Renders nothing when there's nothing to show.
   * The containing view must be watching the item's folder (watchFolder).
   */
  let {
    path,
    name,
    isDir = false,
    corner = false,
  }: { path: string; name: string; isDir?: boolean; corner?: boolean } = $props();

  const FILE_LABELS: Record<GitDecoration, string> = {
    new: 'Git: new file',
    modified: 'Git: modified',
    deleted: 'Git: deleted',
    conflict: 'Git: merge conflict',
  };
  const FOLDER_LABELS: Record<GitDecoration, string> = {
    new: 'Git: new files inside',
    modified: 'Git: changed files inside',
    deleted: 'Git: deleted files inside',
    conflict: 'Git: merge conflict inside',
  };

  let state = $derived(
    $settings.fileShowGitStatus !== false ? decorationFor($gitDecorations, path, name) : undefined
  );
  let label = $derived(state ? (isDir ? FOLDER_LABELS : FILE_LABELS)[state] : '');
</script>

{#if state}
  <span class="git-dot {state}" class:corner title={label} aria-label={label} role="img"></span>
{/if}

<style>
  .git-dot {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    flex-shrink: 0;
    vertical-align: middle;
  }
  .git-dot:not(.corner) {
    margin-left: 6px;
  }
  .git-dot.corner {
    position: absolute;
    top: 0;
    right: 0;
    width: 9px;
    height: 9px;
    /* A ring in the background color keeps it visible on top of thumbnails. */
    box-shadow: 0 0 0 2px var(--bg-main);
    z-index: 3;
  }
  .new {
    background: #3fb950;
  }
  .modified {
    background: #d29922;
  }
  .deleted {
    background: #f85149;
  }
  .conflict {
    background: #f0883e;
  }
</style>
