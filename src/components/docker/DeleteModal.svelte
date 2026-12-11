<script lang="ts">
  import Modal from '../ui/Modal.svelte';
  import Checkbox from '../ui/forms/Checkbox.svelte';
  import type { Container } from '$lib/stores/dockerStore';

  let {
    container,
    onclose,
    ondelete,
  }: {
    container: Container | null;
    onclose: () => void;
    ondelete: (container: Container, deleteData: boolean) => void;
  } = $props();

  let deleteData = $state(false);

  const id = $derived(container?.id);
  $effect(() => {
    if (id) deleteData = false;
  });
</script>

<Modal open={!!container} title="Delete {container?.name ?? ''}" width="440px" on:close={onclose}>
  {#if container}
    <div class="body">
      <p>
        {container.state === 'running' ? 'It will be stopped and deleted.' : 'It will be deleted.'}
        {#if container.project}It belongs to the Docker Compose project <b>{container.project}</b>, which makes it again when you start that.{/if}
      </p>
      {#if container.volumes.length || container.database}
        <Checkbox label="Also delete its data" bind:checked={deleteData} />
        <p class="small" class:bad={deleteData}>
          {#if deleteData}
            Everything in it will be gone for good{container.volumes.length ? ` (${container.volumes.join(', ')})` : ''}.
          {:else if container.volumes.length}
            Its data stays in Docker, as {container.volumes.join(' and ')}.
            {#if container.volumes.includes(`${container.name}-data`)}A new one with the same name and version can use it.{/if}
          {:else}
            Its data stays in Docker, but without a name, so it's hard to find again.
          {/if}
        </p>
      {/if}
      <div class="buttons">
        <button onclick={onclose}>Cancel</button>
        <button class="danger" onclick={() => ondelete(container, deleteData)}>{deleteData ? 'Delete with its data' : 'Delete'}</button>
      </div>
    </div>
  {/if}
</Modal>

<style>
  .body { display: flex; flex-direction: column; gap: 12px; font-size: 13px; color: var(--text-main); }
  p { margin: 0; line-height: 1.5; }
  .small { font-size: 12px; color: var(--text-muted); overflow-wrap: anywhere; }
  .small.bad { color: #f87171; }
  .buttons { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  button {
    background: var(--bg-input);
    color: var(--text-main);
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 6px 14px;
    font-size: 13px;
    cursor: pointer;
  }
  button:hover { border-color: var(--border-focus); }
  .danger { background: #dc2626; border-color: #dc2626; color: white; }
  .danger:hover { background: #b91c1c; border-color: #b91c1c; }
</style>
