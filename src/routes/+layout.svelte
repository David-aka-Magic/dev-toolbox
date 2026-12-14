<script lang="ts">
  import "../app.css";
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import "$lib/stores/theme"; // Puts the saved theme on the page.
  import { settings } from "$lib/stores/settingsStore";
  import { startNotificationScheduler, stopNotificationScheduler } from "$lib/services/notificationService";
  import ConfirmDialog from "../components/ui/ConfirmDialog.svelte";
  import { startAutomaticBackups, stopAutomaticBackups } from "$lib/services/dataBackup";

  onMount(() => {
    settings.subscribe((s) => {
      if (s.globalFontFamily) {
        const fontStack = `'${s.globalFontFamily}', 'Segoe UI', sans-serif`;
        document.documentElement.style.setProperty('--font-global', fontStack);
      }
      const root = document.documentElement.style;
      root.setProperty('--note-font', `'${s.notesFontFamily}', var(--font-global)`);
      root.setProperty('--note-font-size', `${s.notesFontSize}px`);
      // Keep Rust-side close-to-tray flag in sync
      invoke('set_close_to_tray', { enabled: s.closeToTray }).catch(() => {});
    });

    // Only the main window sends planner reminders and makes backups; pop-out and media
    // viewer windows load this layout too, and would otherwise do it all again.
    if (getCurrentWebviewWindow().label === 'main') {
      startNotificationScheduler();
      startAutomaticBackups();
    }
  });

  onDestroy(() => {
    stopNotificationScheduler();
    stopAutomaticBackups();
  });
</script>

<!-- Before the page, so it hears keys and clicks first. -->
<ConfirmDialog />

<slot />