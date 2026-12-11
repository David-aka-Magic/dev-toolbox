<script lang="ts">
  import { tick } from 'svelte';
  import Modal from '../ui/Modal.svelte';
  import { containerLogs, type Container } from '$lib/stores/dockerStore';

  let { container, onclose }: { container: Container | null; onclose: () => void } = $props();

  let text = $state<string | null>(null);
  let error = $state('');
  let box = $state<HTMLElement>();

  // The list is read anew all the time, so only a different container starts over.
  const id = $derived(container?.id);

  $effect(() => {
    if (!id) return;
    const which = id;
    let closed = false;
    let timer: ReturnType<typeof setTimeout>;
    text = null;
    error = '';

    async function read() {
      try {
        const logs = await containerLogs(which);
        if (closed) return;
        // Stays at the end, unless the user has scrolled up to read something.
        const atEnd = !box || box.scrollHeight - box.scrollTop - box.clientHeight < 30;
        // eslint-disable-next-line no-control-regex
        text = logs.replace(/\x1b\[[0-9;?]*[A-Za-z]/g, '');
        error = '';
        await tick();
        if (atEnd && box) box.scrollTop = box.scrollHeight;
      } catch (e) {
        if (closed) return;
        error = String(e);
      }
      timer = setTimeout(read, 2000);
    }
    read();
    return () => {
      closed = true;
      clearTimeout(timer);
    };
  });
</script>

<Modal open={!!container} title="Logs of {container?.name ?? ''}" width="900px" height="80vh" on:close={onclose}>
  <div class="logs">
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre bind:this={box} tabindex="0">{text === null ? 'Reading…' : text || "It hasn't printed anything."}</pre>
  </div>
</Modal>

<style>
  .logs { height: 100%; display: flex; flex-direction: column; gap: 8px; }
  pre {
    flex: 1;
    min-height: 0;
    margin: 0;
    padding: 10px 12px;
    overflow: auto;
    background: var(--bg-main);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
    outline: none;
  }
  .error { margin: 0; color: #f87171; font-size: 12px; }
</style>
