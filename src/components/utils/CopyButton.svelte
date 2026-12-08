<script lang="ts">
  let { text, label = 'Copy', disabled = false }: { text: string; label?: string; disabled?: boolean } = $props();
  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
      clearTimeout(timer);
      timer = setTimeout(() => (copied = false), 1200);
    } catch {
      // Clipboard can be refused (no focus); nothing useful to show.
    }
  }
</script>

<button class="du-btn small" class:copied onclick={copy} disabled={disabled || !text} title="Copy to clipboard">
  {copied ? 'Copied' : label}
</button>

<style>
  .copied {
    color: #3fb950 !important;
    border-color: #3fb950 !important;
  }
</style>
