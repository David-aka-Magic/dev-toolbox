<script lang="ts">
  import { settings } from '$lib/stores/settingsStore';
  import { isLightTheme } from '$lib/stores/theme';
  import { fileIcon } from '$lib/utils/fileIcons';

  let {
    name,
    isDir = false,
    open = false,
    size = 16
  }: { name: string; isDir?: boolean; open?: boolean; size?: number } = $props();

  const icon = $derived(fileIcon({ name, isDir, open }, $settings.fileIconTheme, $isLightTheme));
</script>

{#if icon}
  <!-- The icon data comes from the app's own files, not from anything the user opens. -->
  <svg class="file-icon" viewBox={icon.viewBox ?? '0 0 16 16'} width={size} height={size} aria-hidden="true">{@html icon.body}</svg>
{/if}

<style>
  .file-icon { flex: none; display: block; }
</style>
