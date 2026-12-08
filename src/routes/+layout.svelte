<script lang="ts">
  import "../app.css";
  import { onMount, onDestroy } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
  import { theme } from "$lib/stores/theme";
  import { settings } from "$lib/stores/settingsStore";
  import { startNotificationScheduler, stopNotificationScheduler } from "$lib/services/notificationService";

  onMount(() => {
    theme.subscribe((value) => {
      document.documentElement.setAttribute("data-theme", value);
    });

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

    // Only the main window sends planner reminders; pop-out and media viewer windows
    // load this layout too, and would otherwise send every reminder again.
    if (getCurrentWebviewWindow().label === 'main') startNotificationScheduler();
  });

  onDestroy(() => {
    stopNotificationScheduler();
  });
</script>

<slot />