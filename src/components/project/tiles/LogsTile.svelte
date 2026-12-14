<script lang="ts">
  // The project's log files. A log that's open in the Log Viewer shows how many errors and
  // warnings it has; the others are only read when they're opened, as they can be huge.
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import Tile from '../Tile.svelte';
  import LinkPicker from '../LinkPicker.svelte';
  import type { TileChrome } from '$lib/projects/projectLayout';
  import { activeProject, folderName, linkToProject, linksOf, mainFolder, unlinkFromProject } from '$lib/stores/projectStore';
  import { openLinked } from '$lib/projects/projectItems';
  import { openLogs } from '$lib/stores/logStore';

  let { tile }: { tile: TileChrome; active: boolean } = $props();

  const samePath = (a: string, b: string) => a.replace(/\//g, '\\').toLowerCase() === b.replace(/\//g, '\\').toLowerCase();

  const items = $derived(
    linksOf($activeProject, 'log').map((link) => ({
      link,
      open: $openLogs.find((l) => l.kind === 'file' && samePath(l.target, link.target)) ?? null,
    })),
  );

  const parentOf = (path: string) => path.replace(/[\\/][^\\/]*$/, '');

  async function choose() {
    const project = $activeProject;
    if (!project) return;
    const picked = await openDialog({ multiple: true, directory: false, defaultPath: mainFolder(project) });
    if (!picked) return;
    for (const path of Array.isArray(picked) ? picked : [picked]) {
      if (!linksOf(project, 'log').some((l) => samePath(l.target, path))) await linkToProject(project.id, 'log', path, folderName(path));
    }
  }
</script>

<Tile title="Logs" icon="logs" count={items.length || null} {...tile}>
  <ul class="pt-list">
    {#each items as { link, open } (link.id)}
      {@const errors = open ? open.counts[5] + open.counts[6] : 0}
      {@const warnings = open ? open.counts[4] : 0}
      <li class="pt-row">
        <button class="pt-open" onclick={() => openLinked('log', link.target)} title="Open {link.target} in the Log Viewer">
          <span class="pt-dot" data-tone={!open ? 'off' : errors ? 'bad' : warnings ? 'busy' : 'good'}></span>
          <span class="pt-text">
            <span class="pt-name"><strong>{folderName(link.target)}</strong></span>
            <span class="pt-detail">
              {#if open}
                <span class:errors={errors > 0}>{errors.toLocaleString()} error{errors === 1 ? '' : 's'}</span> ·
                <span class:warnings={warnings > 0}>{warnings.toLocaleString()} warning{warnings === 1 ? '' : 's'}</span> ·
                {open.lines.toLocaleString()} lines
              {:else}
                {parentOf(link.target)}
              {/if}
            </span>
          </span>
        </button>
        <button class="pt-x" onclick={() => unlinkFromProject(link.id)} aria-label="Unlink it" title="Unlink">×</button>
      </li>
    {:else}
      <li class="pt-empty">No log files linked. Open one in the Log Viewer and use "+ Project", or choose one below.</li>
    {/each}
  </ul>

  {#snippet footer()}
    <div class="foot">
      <LinkPicker kind="log" />
      <button class="pt-btn" onclick={choose}>Choose a file…</button>
    </div>
  {/snippet}
</Tile>

<style>
  .foot {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .errors {
    color: #f87171;
  }
  .warnings {
    color: #fbbf24;
  }
</style>
