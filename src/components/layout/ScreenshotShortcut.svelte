<script lang="ts">
  // Ctrl+Alt+S anywhere in the main window: a picture of the tool showing goes into the
  // last Vault note that was open, and a note pops up saying where it went.
  import { tick } from 'svelte';
  import { currentView } from '$lib/stores/viewStore';
  import { EVERYWHERE, registerToolCommands } from '$lib/stores/commandStore';
  import { hideNotice, showNotice } from '$lib/stores/noticeStore';
  import { openNote } from '$lib/stores/vaultStore';
  import { noteName } from '$lib/utils/vaultLinks';
  import { screenshotToVault } from '$lib/services/vaultScreenshotService';

  /** The part of the window the tool fills, leaving out the title bar and the left bar. */
  let { area }: { area: HTMLElement | undefined } = $props();

  let busy = false;

  const frame = () => new Promise<void>((resolve) => requestAnimationFrame(() => resolve()));

  async function take() {
    if (busy || !area) return;
    busy = true;
    try {
      // The last popup shouldn't end up in the picture.
      hideNotice();
      await tick();
      await frame();
      await frame();
      const { note } = await screenshotToVault(area.getBoundingClientRect());
      showNotice({ text: 'Screenshot saved to', about: noteName(note), action: { label: 'Open', run: () => openIt(note) } });
    } catch (e) {
      showNotice({ text: `Screenshot not saved: ${e instanceof Error ? e.message : String(e)}`, failed: true });
    } finally {
      busy = false;
    }
  }

  function onkeydown(e: KeyboardEvent) {
    if (!e.ctrlKey || !e.altKey || e.shiftKey || e.metaKey || e.repeat) return;
    if (e.code !== 'KeyS') return;
    // Before the terminal or an editor sees it.
    e.preventDefault();
    e.stopPropagation();
    take();
  }

  async function openIt(note: string) {
    currentView.set('vault');
    await openNote(note);
  }

  $effect(() =>
    registerToolCommands(EVERYWHERE, [
      { id: 'app:screenshot', title: 'Take a screenshot of this tool', group: 'Vault', keywords: 'picture capture image', shortcut: 'Ctrl+Alt+S', run: take },
    ]),
  );
</script>

<svelte:window onkeydowncapture={onkeydown} />
